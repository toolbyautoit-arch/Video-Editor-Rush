//! Pure, bounded FFmetadata chapter sidecars; no filesystem or process I/O.
use crate::timeline;

mod youtube;
pub use youtube::{YoutubeError, encode_youtube};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ChapterFormat {
    #[default]
    Ffmetadata,
    YoutubeText,
}

impl ChapterFormat {
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Ffmetadata => "ffmetadata",
            Self::YoutubeText => "txt",
        }
    }
}

const MAX_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("invalid chapter project: {0}")]
    Project(#[from] timeline::Error),
    #[error("chapter export requires positive project duration")]
    Duration,
    #[error("chapter export requires at least one marker")]
    NoMarkers,
    #[error("frame rate {num}/{den} exceeds positive signed-32-bit FFmetadata components")]
    Rate { num: u32, den: u32 },
    #[error("chapter marker at original index {index}, frame {frame}: {message}")]
    Marker {
        index: usize,
        frame: i64,
        message: &'static str,
    },
    #[error("chapter output exceeds 4 MiB")]
    OutputLimit,
    #[error("unable to allocate chapter output")]
    Allocation,
}

/// Encode exact half-open frame intervals using the inverse reduced project FPS.
///
/// Domain validation runs first. Export-only title/interval restrictions do not
/// change canonical markers, their vector order, or the project duration.
/// A nonzero first start leaves the preceding time unchaptered.
pub fn encode(project: &timeline::Project) -> Result<Vec<u8>, Error> {
    timeline::validate(project)?;
    let duration = project.duration()?.0;
    if duration <= 0 {
        return Err(Error::Duration);
    }
    if project.markers.is_empty() {
        return Err(Error::NoMarkers);
    }
    let rate = project.profile.frame_rate;
    // Canonical validation has already required positive, reduced components.
    if rate.num > i32::MAX as u32 || rate.den > i32::MAX as u32 {
        return Err(Error::Rate {
            num: rate.num,
            den: rate.den,
        });
    }

    let mut markers = Vec::new();
    markers
        .try_reserve_exact(project.markers.len())
        .map_err(|_| Error::Allocation)?;
    markers.extend(project.markers.iter().enumerate());
    // The index makes equal-frame ordering deterministic, without cloning labels
    // or allocating sort scratch space or modifying caller data.
    markers.sort_unstable_by_key(|&(index, marker)| (marker.at, index));
    for (position, &(index, marker)) in markers.iter().enumerate() {
        let fail = |message| Error::Marker {
            index,
            frame: marker.at.0,
            message,
        };
        if position > 0 && markers[position - 1].1.at == marker.at {
            return Err(fail("duplicate start makes a nonpositive chapter interval"));
        }
        if marker.at.0 >= duration {
            return Err(fail("start must be before project duration"));
        }
    }

    let mut out = Vec::new();
    append(&mut out, b";FFMETADATA1\n")?;
    for (position, &(index, marker)) in markers.iter().enumerate() {
        let start = marker.at.0;
        let end = markers
            .get(position + 1)
            .map_or(duration, |&(_, next)| next.at.0);
        if end <= start {
            return Err(Error::Marker {
                index,
                frame: start,
                message: "nonpositive chapter interval",
            });
        }
        append(&mut out, b"[CHAPTER]\nTIMEBASE=")?;
        number(&mut out, u64::from(rate.den))?;
        append(&mut out, b"/")?;
        number(&mut out, u64::from(rate.num))?;
        append(&mut out, b"\nSTART=")?;
        // Full domain validation and the interval checks guarantee nonnegative
        // signed-64-bit ticks; no rescaling, subtraction or float conversion.
        number(&mut out, start as u64)?;
        append(&mut out, b"\nEND=")?;
        number(&mut out, end as u64)?;
        append(&mut out, b"\ntitle=")?;
        title(&mut out, index, marker)?;
        append(&mut out, b"\n")?;
    }
    Ok(out)
}

fn title(out: &mut Vec<u8>, index: usize, marker: &timeline::Marker) -> Result<(), Error> {
    let fail = |message| Error::Marker {
        index,
        frame: marker.at.0,
        message,
    };
    let mut chars = marker.label.chars();
    let Some(first) = chars.next() else {
        return Err(fail("title must not be blank"));
    };
    let last = marker.label.chars().next_back().unwrap_or(first);
    if first.is_whitespace() || last.is_whitespace() {
        return Err(fail("title must not start or end with Unicode whitespace"));
    }
    // Export-only conservative policy for the required LF-terminated format:
    // the targeted consumer can interpret an escaped terminal slash as a line
    // continuation. This does not assert universal unrepresentability.
    if last == '\\' {
        return Err(fail(
            "terminal literal backslash is unsupported in an LF-terminated title",
        ));
    }
    for scalar in std::iter::once(first).chain(chars) {
        if scalar.is_control() || matches!(scalar, '\u{2028}' | '\u{2029}') {
            return Err(fail("title contains a control character or line separator"));
        }
        // Exactly one scalar pass: emitted escape prefixes are never reescaped.
        if matches!(scalar, '\\' | '=' | ';' | '#') {
            append(out, &[b'\\', scalar as u8])?;
        } else {
            let mut utf8 = [0; 4];
            append(out, scalar.encode_utf8(&mut utf8).as_bytes())?;
        }
    }
    Ok(())
}

fn number(out: &mut Vec<u8>, mut value: u64) -> Result<(), Error> {
    // A fixed stack buffer accommodates every u64 without temporary Strings.
    let mut digits = [0; 20];
    let mut start = digits.len();
    loop {
        start -= 1;
        digits[start] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    append(out, &digits[start..])
}

fn append(out: &mut Vec<u8>, bytes: &[u8]) -> Result<(), Error> {
    let required = out
        .len()
        .checked_add(bytes.len())
        .ok_or(Error::OutputLimit)?;
    if required > MAX_BYTES {
        return Err(Error::OutputLimit);
    }
    if required > out.capacity() {
        // Geometric growth avoids per-scalar allocation while keeping requested
        // output capacity bounded. Check the byte cap before reserving or writing.
        let capacity = out
            .capacity()
            .max(128)
            .checked_mul(2)
            .unwrap_or(MAX_BYTES)
            .min(MAX_BYTES)
            .max(required);
        out.try_reserve_exact(capacity - out.len())
            .map_err(|_| Error::Allocation)?;
    }
    out.extend_from_slice(bytes);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_append_exact_4_mib_then_next_byte() {
        let mut out = vec![b'x'; MAX_BYTES - 1];
        append(&mut out, b"x").unwrap();
        assert_eq!(out.len(), MAX_BYTES);
        assert!(
            append(&mut out, b"x").is_err(),
            "first byte beyond 4 MiB must fail"
        );
        assert_eq!(out.len(), MAX_BYTES);
    }

    #[test]
    fn bounded_append_counts_escaped_and_multibyte_utf8_bytes() {
        let mut out = vec![b'x'; MAX_BYTES - 6];
        append(&mut out, b"\\=").unwrap();
        append(&mut out, "🦀".as_bytes()).unwrap();
        assert_eq!(out.len(), MAX_BYTES);
        assert!(append(&mut out, b"\n").is_err());
        assert_eq!(&out[MAX_BYTES - 6..], "\\=🦀".as_bytes());
    }

    #[test]
    fn bounded_append_rejects_complete_utf8_or_escape_before_growth() {
        for (remaining, bytes) in [(3, "🦀".as_bytes()), (1, b"\\=".as_slice())] {
            let mut out = vec![b'x'; MAX_BYTES - remaining];
            let before = out.len();
            let capacity = out.capacity();
            assert!(append(&mut out, bytes).is_err());
            assert_eq!(out.len(), before);
            assert_eq!(out.capacity(), capacity);
            assert!(out.iter().all(|&byte| byte == b'x'));
        }
    }
}
