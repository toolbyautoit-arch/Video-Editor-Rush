//! Pure, bounded YouTube chapter text; no filesystem or process I/O.
use crate::timeline;

const MAX_BYTES: usize = 5000;
const TIMESTAMP_LIMIT: i128 = 360000;

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum YoutubeError {
    #[error("invalid chapter project: {0}")]
    Project(#[from] timeline::Error),
    #[error("chapter export requires positive project duration")]
    Duration,
    #[error("chapter text export requires at least three markers; found {found}")]
    MarkerCount { found: usize },
    #[error("chapter marker at original index {index}, frame {frame}: {reason}")]
    Marker {
        index: usize,
        frame: i64,
        reason: &'static str,
    },
    #[error("chapter text arithmetic overflow")]
    Arithmetic,
    #[error("chapter text output exceeds 5000 UTF-8 bytes")]
    OutputLimit,
    #[error("unable to allocate chapter text output")]
    Allocation,
}

struct Start<'a> {
    index: usize,
    marker: &'a timeline::Marker,
    seconds: u32,
}

impl Start<'_> {
    fn error(&self, reason: &'static str) -> YoutubeError {
        YoutubeError::Marker {
            index: self.index,
            frame: self.marker.at.0,
            reason,
        }
    }
}

/// Encode every point marker, or reject the entire list without changing the project.
/// Timestamps are floored, while the minimum final interval uses the exact duration.
pub fn encode_youtube(project: &timeline::Project) -> Result<Vec<u8>, YoutubeError> {
    // Canonical limits and unrelated project errors precede export-only restrictions.
    timeline::validate(project)?;
    let duration = project.duration()?.0;
    if duration <= 0 {
        return Err(YoutubeError::Duration);
    }
    if project.markers.len() < 3 {
        return Err(YoutubeError::MarkerCount {
            found: project.markers.len(),
        });
    }

    let mut starts = Vec::new();
    starts
        .try_reserve_exact(project.markers.len())
        .map_err(|_| YoutubeError::Allocation)?;
    starts.extend(
        project
            .markers
            .iter()
            .enumerate()
            .map(|(index, marker)| Start {
                index,
                marker,
                seconds: 0,
            }),
    );
    // Indexed borrowed references preserve caller order and labels; unstable sort allocates no scratch.
    starts.sort_unstable_by_key(|start| (start.marker.at, start.index));
    for (position, start) in starts.iter().enumerate() {
        if position > 0 && starts[position - 1].marker.at == start.marker.at {
            return Err(start.error("duplicate_start"));
        }
        if start.marker.at.0 >= duration {
            return Err(start.error("outside_duration"));
        }
    }
    if starts[0].marker.at.0 != 0 {
        return Err(starts[0].error("first_start"));
    }

    let numerator = i128::from(project.profile.frame_rate.num);
    let denominator = i128::from(project.profile.frame_rate.den);
    // Every timestamp is checked before any gap or title, and before narrowing.
    // Canonical nonnegative frames/positive FPS make integer division floor exactly.
    for start in &mut starts {
        let seconds = i128::from(start.marker.at.0)
            .checked_mul(denominator)
            .and_then(|ticks| ticks.checked_div(numerator))
            .ok_or(YoutubeError::Arithmetic)?;
        if seconds >= TIMESTAMP_LIMIT {
            return Err(start.error("timestamp_limit"));
        }
        start.seconds = u32::try_from(seconds).map_err(|_| YoutubeError::Arithmetic)?;
    }
    // This complete pass intentionally precedes ALL exact interval checks.
    for pair in starts.windows(2) {
        let gap = pair[1]
            .seconds
            .checked_sub(pair[0].seconds)
            .ok_or(YoutubeError::Arithmetic)?;
        if gap < 10 {
            return Err(pair[1].error("emitted_gap"));
        }
    }
    let minimum = 10_i128
        .checked_mul(numerator)
        .ok_or(YoutubeError::Arithmetic)?;
    for (position, start) in starts.iter().enumerate() {
        let end = starts
            .get(position + 1)
            .map_or(duration, |next| next.marker.at.0);
        let interval = i128::from(end)
            .checked_sub(i128::from(start.marker.at.0))
            .and_then(|frames| frames.checked_mul(denominator))
            .ok_or(YoutubeError::Arithmetic)?;
        if interval < minimum {
            return Err(start.error("short_interval"));
        }
    }

    // Validate every title before sizing or writing any output. Never repair/escape labels.
    for start in &starts {
        let label = &start.marker.label;
        if label.is_empty() {
            return Err(start.error("blank_title"));
        }
        if label.chars().next().is_some_and(char::is_whitespace)
            || label.chars().next_back().is_some_and(char::is_whitespace)
        {
            return Err(start.error("edge_whitespace"));
        }
        for scalar in label.chars() {
            if scalar.is_control() || matches!(scalar, '\u{2028}' | '\u{2029}') {
                return Err(start.error("title_control"));
            }
            if matches!(scalar, '<' | '>') {
                return Err(start.error("title_angle"));
            }
        }
    }

    // Complete UTF-8 budget includes timestamp, space and final LF on every line.
    // Preflight rejects oversized lists before the output allocation or any writes.
    let mut total = 0usize;
    for start in &starts {
        let overhead = if start.seconds < 3600 { 7 } else { 10 };
        total = total
            .checked_add(start.marker.label.len())
            .and_then(|size| size.checked_add(overhead))
            .filter(|&size| size <= MAX_BYTES)
            .ok_or(YoutubeError::OutputLimit)?;
    }
    let mut output = BoundedOutput(Vec::new());
    for start in &starts {
        let (stamp, length) = timestamp(start.seconds)?;
        output.push(&stamp[..length])?;
        output.push(start.marker.label.as_bytes())?;
        output.push(b"\n")?;
    }
    debug_assert_eq!(output.0.len(), total);
    Ok(output.0)
}

/// No intermediate formatting allocation: at most eight ASCII timestamp bytes and a space.
fn timestamp(seconds: u32) -> Result<([u8; 9], usize), YoutubeError> {
    let [mt, mu] = two_digits((seconds / 60) % 60)?;
    let [st, su] = two_digits(seconds % 60)?;
    if seconds < 3600 {
        Ok(([mt, mu, b':', st, su, b' ', 0, 0, 0], 6))
    } else {
        let [ht, hu] = two_digits(seconds / 3600)?;
        Ok(([ht, hu, b':', mt, mu, b':', st, su, b' '], 9))
    }
}

fn two_digits(value: u32) -> Result<[u8; 2], YoutubeError> {
    if value > 99 {
        return Err(YoutubeError::Arithmetic);
    }
    let tens = u8::try_from(value / 10).map_err(|_| YoutubeError::Arithmetic)?;
    let ones = u8::try_from(value % 10).map_err(|_| YoutubeError::Arithmetic)?;
    Ok([b'0' + tens, b'0' + ones])
}

/// Logical writes and reserve requests never exceed the list-only 5000-byte cap.
/// Geometric growth avoids one reserve per tiny write; the allocator may round capacity up.
struct BoundedOutput(Vec<u8>);

impl BoundedOutput {
    fn push(&mut self, bytes: &[u8]) -> Result<(), YoutubeError> {
        let needed = self
            .0
            .len()
            .checked_add(bytes.len())
            .filter(|&size| size <= MAX_BYTES)
            .ok_or(YoutubeError::OutputLimit)?;
        if needed > self.0.capacity() {
            // Here capacity < needed <= MAX_BYTES, so doubling cannot overflow usize.
            let doubled = self
                .0
                .capacity()
                .checked_mul(2)
                .ok_or(YoutubeError::Arithmetic)?;
            let target = needed.max(doubled.max(64)).min(MAX_BYTES);
            let additional = target
                .checked_sub(self.0.len())
                .ok_or(YoutubeError::Arithmetic)?;
            self.0
                .try_reserve_exact(additional)
                .map_err(|_| YoutubeError::Allocation)?;
        }
        // Capacity was obtained fallibly above; this cannot trigger another allocation.
        self.0.extend_from_slice(bytes);
        Ok(())
    }
}
