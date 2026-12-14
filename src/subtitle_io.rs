//! Bounded, pure plain-text SRT and WebVTT codecs. No file or process I/O.
use crate::timeline::{Frame, Rate, SubtitleCue, SubtitleTrack, TextStyle};
use std::fmt::Write as _;

const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_CUES: usize = 4096;
const MAX_CHARS: usize = 8192;
const MAX_LINES: usize = 64;
const MAX_PARSE_WARNINGS: usize = 256;
fn warn(warnings: &mut Vec<String>, message: String) {
    if warnings.len() < MAX_PARSE_WARNINGS - 1 {
        warnings.push(message);
    } else if warnings.len() == MAX_PARSE_WARNINGS - 1 {
        warnings.push("additional subtitle warnings omitted (diagnostic limit 256)".into());
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SubtitleFormat {
    Srt,
    WebVtt,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParsedCue {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SubtitleImport {
    pub cues: Vec<ParsedCue>,
    pub warnings: Vec<String>,
}
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error("subtitle error at cue {cue}, line {line}: {message}")]
pub struct SubtitleError {
    pub cue: usize,
    pub line: usize,
    pub message: String,
}
fn error(cue: usize, line: usize, message: impl Into<String>) -> SubtitleError {
    SubtitleError {
        cue,
        line,
        message: message.into(),
    }
}
fn text_valid(text: &str, cue: usize, line: usize) -> Result<(), SubtitleError> {
    if text.chars().count() > MAX_CHARS || text.split('\n').count() > MAX_LINES {
        return Err(error(cue, line, "text exceeds 8192 scalars or 64 lines"));
    }
    if !text.chars().any(|c| !c.is_whitespace()) {
        return Err(error(cue, line, "cue must contain non-whitespace text"));
    }
    if text.chars().any(|c| c < ' ' && c != '\n' && c != '\t') {
        return Err(error(cue, line, "unsupported control character"));
    }
    Ok(())
}
fn timestamp(
    s: &str,
    format: SubtitleFormat,
    cue: usize,
    line: usize,
) -> Result<u64, SubtitleError> {
    let fail = || error(cue, line, format!("invalid or overflowing timestamp: {s}"));
    let separator = if format == SubtitleFormat::Srt {
        ','
    } else {
        '.'
    };
    let (clock, millis) = s.split_once(separator).ok_or_else(fail)?;
    if millis.len() != 3 || !millis.bytes().all(|c| c.is_ascii_digit()) {
        return Err(fail());
    }
    let parts: Vec<_> = clock.split(':').collect();
    if parts.len() != 3 && !(format == SubtitleFormat::WebVtt && parts.len() == 2) {
        return Err(fail());
    }
    if parts
        .iter()
        .any(|p| p.len() < 2 || !p.bytes().all(|c| c.is_ascii_digit()))
    {
        return Err(fail());
    }
    let n = parts.len();
    if parts[n - 2].len() != 2 || parts[n - 1].len() != 2 {
        return Err(fail());
    }
    let h = if n == 3 {
        parts[0].parse::<u64>().map_err(|_| fail())?
    } else {
        0
    };
    let m = parts[n - 2].parse::<u64>().map_err(|_| fail())?;
    let sec = parts[n - 1].parse::<u64>().map_err(|_| fail())?;
    if m >= 60 || sec >= 60 {
        return Err(fail());
    }
    h.checked_mul(60)
        .and_then(|v| v.checked_add(m))
        .and_then(|v| v.checked_mul(60))
        .and_then(|v| v.checked_add(sec))
        .and_then(|v| v.checked_mul(1000))
        .and_then(|v| v.checked_add(millis.parse::<u64>().ok()?))
        .ok_or_else(fail)
}
fn plain_text(
    raw: &str,
    cue: usize,
    line: usize,
    warnings: &mut Vec<String>,
) -> Result<String, SubtitleError> {
    if raw.contains("{\\") {
        return Err(error(cue, line, "ASS overrides are unsupported"));
    }
    let mut stripped = String::with_capacity(raw.len());
    let mut rest = raw;
    let mut markup = false;
    while let Some(pos) = rest.find('<') {
        stripped.push_str(&rest[..pos]);
        rest = &rest[pos + 1..];
        let end = rest
            .find('>')
            .ok_or_else(|| error(cue, line, "unclosed markup; escape literal < as &lt;"))?;
        let tag = rest[..end].trim();
        let tag = tag.strip_prefix('/').unwrap_or(tag);
        let name = tag
            .split([' ', '\t', '.'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(
            name.as_str(),
            "b" | "i" | "u" | "s" | "font" | "c" | "v" | "lang" | "ruby" | "rt"
        ) {
            return Err(error(cue, line, format!("unsupported markup <{tag}>")));
        }
        markup = true;
        rest = &rest[end + 1..];
    }
    stripped.push_str(rest);
    if markup {
        warn(
            warnings,
            format!("cue {cue}, line {line}: markup stripped; rich formatting is not retained"),
        );
    }
    let mut result = String::with_capacity(stripped.len());
    let mut rest = stripped.as_str();
    let mut entities = false;
    while let Some(pos) = rest.find('&') {
        result.push_str(&rest[..pos]);
        rest = &rest[pos + 1..];
        let Some(end) = rest.as_bytes().iter().take(33).position(|&b| b == b';') else {
            result.push('&');
            continue;
        };
        let entity = &rest[..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            "lrm" => Some('\u{200e}'),
            "rlm" => Some('\u{200f}'),
            _ if entity.starts_with('#') => {
                let value = if let Some(hex) = entity
                    .strip_prefix("#x")
                    .or_else(|| entity.strip_prefix("#X"))
                {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    entity[1..].parse::<u32>().ok()
                };
                let c = value
                    .and_then(char::from_u32)
                    .filter(|&c| c >= ' ' || c == '\n' || c == '\t')
                    .ok_or_else(|| {
                        error(cue, line, "invalid numeric entity or control character")
                    })?;
                Some(c)
            }
            _ => None,
        };
        if let Some(c) = decoded {
            result.push(c);
            rest = &rest[end + 1..];
            entities = true;
        } else {
            result.push('&');
        }
    }
    result.push_str(rest);
    if entities {
        warn(
            warnings,
            format!("cue {cue}, line {line}: entities decoded to plain text"),
        );
    }
    // Enforce the same plain-text subset as export after exactly one entity pass.
    // Do not decode again or reinterpret decoded markup as HTML/CSS/ASS.
    if result.contains("{\\") {
        return Err(error(
            cue,
            line,
            "ASS overrides are unsupported after entity decoding",
        ));
    }
    text_valid(&result, cue, line)?;
    Ok(result)
}

/// Parse a bounded strict UTF-8 plain-text subset. Diagnostics use one-based lines/cues.
pub fn parse(bytes: &[u8], format: SubtitleFormat) -> Result<SubtitleImport, SubtitleError> {
    if bytes.len() > MAX_BYTES {
        return Err(error(0, 1, "input exceeds 4 MiB"));
    }
    let utf8 = std::str::from_utf8(bytes).map_err(|_| error(0, 1, "input is not strict UTF-8"))?;
    let normalized = utf8
        .strip_prefix('\u{feff}')
        .unwrap_or(utf8)
        .replace("\r\n", "\n");
    if normalized.contains('\r') {
        return Err(error(
            0,
            1,
            "bare CR line ending is unsupported; use LF or CRLF",
        ));
    }
    let lines: Vec<_> = normalized.split('\n').collect();
    let mut i = 0;
    let mut import = SubtitleImport::default();
    if format == SubtitleFormat::WebVtt {
        let header = lines.first().copied().unwrap_or("");
        if header != "WEBVTT" && !header.starts_with("WEBVTT ") && !header.starts_with("WEBVTT\t") {
            return Err(error(0, 1, "missing WEBVTT header"));
        }
        if header.contains("-->") {
            return Err(error(
                0,
                1,
                "timing delimiter is not permitted in WEBVTT header",
            ));
        }
        i = 1;
        while i < lines.len() && !lines[i].trim().is_empty() {
            if lines[i].contains("-->") {
                return Err(error(
                    0,
                    i + 1,
                    "missing blank line between WEBVTT header and cues",
                ));
            }
            warn(
                &mut import.warnings,
                format!("line {}: unsupported VTT header metadata ignored", i + 1),
            );
            i += 1;
        }
    }
    let mut total = 0usize;
    while i < lines.len() {
        if lines[i].trim().is_empty() {
            i += 1;
            continue;
        }
        let first = i;
        while i < lines.len() && !lines[i].trim().is_empty() {
            i += 1;
        }
        let block = &lines[first..i];
        if format == SubtitleFormat::WebVtt {
            let head = block[0];
            if head == "NOTE" || head.starts_with("NOTE ") || head.starts_with("NOTE\t") {
                continue;
            }
            if head == "STYLE" || head == "REGION" {
                warn(
                    &mut import.warnings,
                    format!("line {}: unsupported VTT {head} block ignored", first + 1),
                );
                continue;
            }
        }
        let ordinal = import.cues.len() + 1;
        if ordinal > MAX_CUES {
            return Err(error(ordinal, first + 1, "more than 4096 cues"));
        }
        let timing = usize::from(!block[0].contains("-->"));
        if timing == 1
            && format == SubtitleFormat::Srt
            && !block[0].bytes().all(|c| c.is_ascii_digit())
        {
            return Err(error(ordinal, first + 1, "SRT sequence must be numeric"));
        }
        let line = first + timing + 1;
        let time = block
            .get(timing)
            .ok_or_else(|| error(ordinal, line, "missing timing line"))?;
        let (start, end) = time
            .split_once("-->")
            .ok_or_else(|| error(ordinal, line, "missing --> timing delimiter"))?;
        let mut end_parts = end.split_whitespace();
        let end = end_parts
            .next()
            .ok_or_else(|| error(ordinal, line, "missing end timestamp"))?;
        if end_parts.next().is_some() {
            if format == SubtitleFormat::Srt {
                return Err(error(ordinal, line, "SRT timing settings are unsupported"));
            }
            warn(
                &mut import.warnings,
                format!("cue {ordinal}, line {line}: VTT cue settings ignored"),
            );
        }
        let start_ms = timestamp(start.trim(), format, ordinal, line)?;
        let end_ms = timestamp(end, format, ordinal, line)?;
        if end_ms <= start_ms {
            return Err(error(ordinal, line, "end timestamp must be after start"));
        }
        let raw = block[timing + 1..].join("\n");
        let text = plain_text(&raw, ordinal, line + 1, &mut import.warnings)?;
        total = total
            .checked_add(text.len())
            .ok_or_else(|| error(ordinal, line, "text size overflow"))?;
        if total > MAX_BYTES {
            return Err(error(ordinal, line, "aggregate text exceeds 4 MiB"));
        }
        import.cues.push(ParsedCue {
            start_ms,
            end_ms,
            text,
        });
    }
    Ok(import)
}
fn rate_valid(rate: Rate) -> Result<(), SubtitleError> {
    rate.validate().map_err(|e| error(0, 0, e.to_string()))
}
fn frame_at(ms: u64, rate: Rate, cue: usize) -> Result<Frame, SubtitleError> {
    let n = u128::from(ms) * u128::from(rate.num);
    let d = 1000 * u128::from(rate.den);
    let f = n / d + u128::from(n % d != 0);
    i64::try_from(f)
        .map(Frame)
        .map_err(|_| error(cue, 0, "timestamp-to-frame overflow"))
}
/// Convenience conversion. For rate-dependent one-frame expansion diagnostics, use
/// [`to_timeline_with_warnings`]; this frozen signature has no warning return channel.
pub fn to_timeline(
    import: &SubtitleImport,
    rate: Rate,
    id_prefix: &str,
) -> Result<Vec<SubtitleCue>, SubtitleError> {
    to_timeline_with_warnings(import, rate, id_prefix).map(|(cues, _)| cues)
}
/// Returns parse warnings plus explicit warnings for positive sub-frame cues expanded to one frame.
pub fn to_timeline_with_warnings(
    import: &SubtitleImport,
    rate: Rate,
    id_prefix: &str,
) -> Result<(Vec<SubtitleCue>, Vec<String>), SubtitleError> {
    rate_valid(rate)?;
    if id_prefix.trim().is_empty()
        || id_prefix.chars().count() > 123
        || id_prefix.chars().any(char::is_control)
    {
        return Err(error(0, 0, "invalid fresh ID prefix"));
    }
    if import.cues.len() > MAX_CUES {
        return Err(error(0, 0, "more than 4096 cues"));
    }
    let mut result = Vec::with_capacity(import.cues.len());
    if import.warnings.len() > MAX_PARSE_WARNINGS || import.warnings.iter().any(|w| w.len() > 256) {
        return Err(error(0, 0, "import warning diagnostics exceed bounds"));
    }
    let mut warnings = import.warnings.clone();
    let mut total = 0usize;
    for (index, parsed) in import.cues.iter().enumerate() {
        let ordinal = index + 1;
        text_valid(&parsed.text, ordinal, 0)?;
        total = total
            .checked_add(parsed.text.len())
            .ok_or_else(|| error(ordinal, 0, "text size overflow"))?;
        if total > MAX_BYTES {
            return Err(error(ordinal, 0, "aggregate text exceeds 4 MiB"));
        }
        if parsed.end_ms <= parsed.start_ms {
            return Err(error(ordinal, 0, "end timestamp must be after start"));
        }
        let start = frame_at(parsed.start_ms, rate, ordinal)?;
        let mut end = frame_at(parsed.end_ms, rate, ordinal)?;
        if end <= start {
            end = Frame(
                start
                    .0
                    .checked_add(1)
                    .ok_or_else(|| error(ordinal, 0, "one-frame expansion overflow"))?,
            );
            warnings.push(format!(
                "cue {ordinal}: sub-frame interval expanded to 1 frame"
            ));
        }
        result.push(SubtitleCue {
            id: format!("{id_prefix}-{ordinal}"),
            start,
            end,
            text: parsed.text.clone(),
            style: TextStyle::default(),
        });
    }
    result.sort_by_key(|cue| cue.start.0);
    Ok((result, warnings))
}
fn millis_at(frame: Frame, rate: Rate, cue: usize) -> Result<u64, SubtitleError> {
    let f = u128::try_from(frame.0).map_err(|_| error(cue, 0, "negative cue boundary"))?;
    let n = f * 1000 * u128::from(rate.den);
    let d = u128::from(rate.num);
    let ms = n / d + u128::from((n % d) * 2 >= d);
    u64::try_from(ms).map_err(|_| error(cue, 0, "frame-to-millisecond overflow"))
}
fn write_timestamp(output: &mut String, ms: u64, format: SubtitleFormat) {
    let separator = if format == SubtitleFormat::Srt {
        ','
    } else {
        '.'
    };
    let _ = write!(
        output,
        "{:02}:{:02}:{:02}{separator}{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    );
}
/// Export document content, including hidden tracks. Style/flags are intentionally not represented.
pub fn encode(
    track: &SubtitleTrack,
    rate: Rate,
    format: SubtitleFormat,
) -> Result<Vec<u8>, SubtitleError> {
    rate_valid(rate)?;
    if track.cues.len() > MAX_CUES {
        return Err(error(0, 0, "more than 4096 cues"));
    }
    let mut cues: Vec<_> = track.cues.iter().collect();
    cues.sort_by_key(|cue| cue.start.0);
    let mut output = String::new();
    if format == SubtitleFormat::WebVtt {
        output.push_str("WEBVTT\n\n");
    }
    let mut total = 0usize;
    for (index, cue) in cues.into_iter().enumerate() {
        let ordinal = index + 1;
        text_valid(&cue.text, ordinal, 0)?;
        total = total
            .checked_add(cue.text.len())
            .ok_or_else(|| error(ordinal, 0, "text size overflow"))?;
        if total > MAX_BYTES {
            return Err(error(ordinal, 0, "aggregate text exceeds 4 MiB"));
        }
        if cue.text.split('\n').any(|line| line.trim().is_empty()) {
            return Err(error(
                ordinal,
                0,
                "blank payload lines cannot be represented in sidecar blocks",
            ));
        }
        if cue.text.contains("{\\") {
            return Err(error(
                ordinal,
                0,
                "ASS override-like text cannot be represented safely",
            ));
        }
        if cue.end <= cue.start {
            return Err(error(ordinal, 0, "end frame must be after start"));
        }
        let start = millis_at(cue.start, rate, ordinal)?;
        let end = millis_at(cue.end, rate, ordinal)?;
        if end <= start {
            return Err(error(
                ordinal,
                0,
                "cue is shorter than sidecar millisecond precision",
            ));
        }
        if format == SubtitleFormat::Srt {
            let _ = writeln!(output, "{ordinal}");
        }
        write_timestamp(&mut output, start, format);
        output.push_str(" --> ");
        write_timestamp(&mut output, end, format);
        output.push('\n');
        for c in cue.text.chars() {
            match c {
                '&' => output.push_str("&amp;"),
                '<' => output.push_str("&lt;"),
                '>' => output.push_str("&gt;"),
                _ => output.push(c),
            }
        }
        output.push_str("\n\n");
        if output.len() > MAX_BYTES {
            return Err(error(ordinal, 0, "encoded sidecar exceeds 4 MiB"));
        }
    }
    Ok(output.into_bytes())
}
