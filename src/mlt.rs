//! Shotcut-compatible MLT XML for straight cuts on the project frame grid.
mod file;
pub use file::{export_file, export_project};

use crate::timeline::{self, Effects, Project, TrackKind};
use std::collections::BTreeMap;
use std::fmt::Write;
pub fn export_xml(p: &Project) -> Result<String, String> {
    timeline::validate(p).map_err(|e| e.to_string())?;
    if !p.transitions.is_empty() {
        return Err("MLT export does not support clip transitions".into());
    }
    if !p.notes.is_empty() || !p.markers.is_empty() {
        return Err("MLT export does not support notes or markers".into());
    }
    if !p.media_bins.is_empty() || !p.asset_bins.is_empty() {
        return Err("MLT export does not support media bins".into());
    }
    if !p.subtitle_tracks.is_empty() {
        return Err("MLT export does not support subtitle tracks".into());
    }
    let length = p.duration().map_err(|e| e.to_string())?.0;
    if length <= 0 {
        return Err("MLT export does not support an empty timeline".into());
    }
    let last = length - 1;
    let profile = &p.profile;
    let fps = profile.frame_rate;
    let (dar_num, dar_den) = display_aspect(profile.width, profile.height);
    // The project profile uses square pixels and has no explicit colorspace; use Rec. 709.
    let mut xml = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<mlt LC_NUMERIC="C" producer="main_bin">
<profile width="{}" height="{}" frame_rate_num="{}" frame_rate_den="{}" progressive="1" sample_aspect_num="1" sample_aspect_den="1" display_aspect_num="{dar_num}" display_aspect_den="{dar_den}" colorspace="709"/>
"#,
        profile.width, profile.height, fps.num, fps.den
    );
    // Assign safe, deterministic XML IDs by asset, not path or clip instance.
    let mut producers = BTreeMap::new();
    let mut bin = String::from("  <playlist id=\"main_bin\">\n");
    for (i, (id, asset)) in p.assets.iter().enumerate() {
        if asset.still_image {
            return Err(format!(
                "MLT export does not support still images (asset {id})"
            ));
        }
        producers.insert(id.clone(), i);
        let duration = asset.duration_at(fps).map_err(|e| e.to_string())?.0;
        let resource = asset
            .path
            .to_str()
            .ok_or_else(|| format!("Non-UTF-8 resource path for asset {id}"))?
            .replace('\\', "/");
        if resource.chars().any(char::is_control) {
            return Err(format!("Control character in resource path for asset {id}"));
        }
        // avformat uses global stream indices; -1 disables automatic selection.
        let audio_index = asset.audio.as_ref().map_or(-1, |a| a.stream_index as i64);
        let video_index = asset.video.as_ref().map_or(-1, |v| v.stream_index as i64);
        writeln!(
            xml,
            r#"  <producer id="producer{i}" in="0" out="{}">
<property name="length">{duration}</property>
<property name="resource">{}</property>
<property name="mlt_service">avformat-novalidate</property>
<property name="audio_index">{audio_index}</property>
<property name="video_index">{video_index}</property>
</producer>"#,
            duration - 1,
            xml_text(&resource)?
        )
        .unwrap();
        let (start, end) = match p.source_ranges.get(id) {
            Some(range) => source_bounds(range.in_frame, range.out_frame)?,
            None => (0, duration - 1),
        };
        entry(&mut bin, i, start, end);
    }
    xml.push_str(&bin);
    writeln!(
        xml,
        r#"  </playlist>
<producer id="black" in="0" out="{last}">
<property name="length">{length}</property>
<property name="resource">black</property>
<property name="mlt_service">color</property>
</producer>
<playlist id="background">
<entry producer="black" in="0" out="{last}"/>
</playlist>"#
    )
    .unwrap();
    for (i, track) in p.tracks.iter().enumerate() {
        let kind = match track.kind {
            TrackKind::Video => "video",
            TrackKind::Audio => "audio",
        };
        writeln!(
            xml,
            r#"  <playlist id="playlist{i}">
<property name="shotcut:{kind}">1</property>
<property name="shotcut:name">{}</property>"#,
            xml_text(&track.name)?
        )
        .unwrap();
        if track.locked {
            xml.push_str("    <property name=\"shotcut:locked\">1</property>\n");
        }
        write_entries(&mut xml, track, &producers)?;
        xml.push_str("  </playlist>\n");
    }
    writeln!(
        xml,
        r#"  <tractor id="tractor0" in="0" out="{last}">
<property name="shotcut">1</property>
<property name="shotcut:projectAudioChannels">2</property>
<track producer="background"/>"#
    )
    .unwrap();
    for (i, track) in p.tracks.iter().enumerate() {
        let hide_video = track.kind == TrackKind::Audio || track.hidden;
        let hide = match (hide_video, track.muted) {
            (false, false) => "",
            (true, false) => r#" hide="video""#,
            (false, true) => r#" hide="audio""#,
            (true, true) => r#" hide="both""#,
        };
        writeln!(xml, r#"    <track producer="playlist{i}"{hide}/>"#).unwrap();
    }
    // Track zero is the background. These are internal routing services, not clip transitions.
    for (i, track) in p.tracks.iter().enumerate() {
        transition(&mut xml, i + 1, "mix");
        if track.kind == TrackKind::Video {
            transition(&mut xml, i + 1, "qtblend");
        }
    }
    xml.push_str("  </tractor>\n</mlt>\n");
    Ok(xml)
}
fn display_aspect(width: u32, height: u32) -> (u32, u32) {
    let (mut a, mut b) = (width, height);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    (width / a, height / a)
}
fn write_entries(
    xml: &mut String,
    track: &timeline::Track,
    producers: &BTreeMap<timeline::AssetId, usize>,
) -> Result<(), String> {
    // MLT playlists are sequential, but clip storage order is not timeline order.
    let mut clips: Vec<_> = track.clips.iter().collect();
    clips.sort_by_key(|clip| clip.start);
    let mut cursor = 0;
    for clip in clips {
        if clip.effects.audio_muted {
            return Err(format!(
                "MLT export does not support detached audio on clip {}. Save as JSON instead.",
                clip.id
            ));
        }
        let mut neutral = Effects::neutral(clip.effects.length);
        neutral.offset = clip.effects.offset;
        if clip.effects != neutral {
            return Err(format!(
                "MLT export does not support effects on clip {}",
                clip.id
            ));
        }
        if clip.speed.num != clip.speed.den {
            return Err(format!("MLT export requires speed 1 on clip {}", clip.id));
        }
        let (start, end) = source_bounds(clip.in_frame, clip.out_frame)?;
        let gap = clip.start.0 - cursor;
        if gap < 0 {
            return Err(format!(
                "MLT export cannot represent overlapping clip {}",
                clip.id
            ));
        }
        if gap > 0 {
            writeln!(xml, r#"    <blank length="{gap}"/>"#).unwrap();
        }
        entry(xml, producers[&clip.asset_id], start, end);
        cursor = clip.end().map_err(|e| e.to_string())?.0;
    }
    Ok(())
}
fn xml_text(value: &str) -> Result<std::borrow::Cow<'_, str>, String> {
    // XML parsers normalize CR and CRLF to LF, changing the original text.
    if value
        .chars()
        .any(|c| matches!(c, '\0'..='\x08' | '\x0b'..='\x1f' | '\u{fffe}' | '\u{ffff}'))
    {
        return Err("Invalid XML character in resource path or track name".into());
    }
    Ok(quick_xml::escape::escape(value))
}
fn source_bounds(
    start: timeline::SourceFrame,
    end: timeline::SourceFrame,
) -> Result<(i64, i64), String> {
    if start.den != 1 || end.den != 1 {
        return Err("MLT export does not support fractional source frames".into());
    }
    // The project uses half-open intervals; MLT includes the out frame.
    Ok((start.num, end.num - 1))
}
fn entry(xml: &mut String, producer: usize, start: i64, end: i64) {
    writeln!(
        xml,
        r#"    <entry producer="producer{producer}" in="{start}" out="{end}"/>"#
    )
    .unwrap();
}
fn transition(xml: &mut String, track: usize, service: &str) {
    writeln!(
        xml,
        r#"    <transition id="{service}{track}">
<property name="a_track">0</property>
<property name="b_track">{track}</property>
<property name="mlt_service">{service}</property>
<property name="internal_added">237</property>"#
    )
    .unwrap();
    if service == "mix" {
        xml.push_str("      <property name=\"always_active\">1</property>\n");
        xml.push_str("      <property name=\"sum\">1</property>\n");
    }
    xml.push_str("    </transition>\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_aspect_follows_square_pixel_dimensions() {
        assert_eq!(display_aspect(1920, 1080), (16, 9));
        assert_eq!(display_aspect(1080, 1920), (9, 16));
        assert_eq!(display_aspect(640, 480), (4, 3));
    }
}
