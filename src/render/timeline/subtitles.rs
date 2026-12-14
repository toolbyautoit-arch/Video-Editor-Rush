use super::resources::{RenderResources, filter_option_literal};
use crate::{
    render::RenderError,
    timeline::{Project, TextAnchor, TextFont},
};
use std::path::PathBuf;
fn font() -> Result<PathBuf, RenderError> {
    // Finite trusted system-font policy; do not accept document font paths.
    #[cfg(windows)]
    let candidates = [PathBuf::from("C:/Windows/Fonts/arial.ttf")];
    #[cfg(not(windows))]
    let candidates = [PathBuf::from(
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    )];
    candidates.into_iter().find(|p| p.is_file()).ok_or_else(|| {
        RenderError::Invalid(
            "required Sans subtitle font is unavailable; install the supported system font".into(),
        )
    })
}
/// Frozen filter options refer to the same plan-owned text/font resources for
/// every range; seeking never allocates replacement cue files.
#[derive(Clone, Debug)]
pub(super) struct Caption {
    filter: String,
    start: i64,
    end: i64,
}
pub(super) fn prepare(
    project: &Project,
    resources: &RenderResources,
) -> Result<Vec<Caption>, RenderError> {
    let mut captions = Vec::new();
    let mut selected_font = None;
    for track in project.subtitle_tracks.iter().filter(|t| !t.hidden) {
        let mut cues = track.cues.iter().collect::<Vec<_>>();
        cues.sort_by_key(|c| (c.start, &c.id));
        for cue in cues {
            let s = &cue.style;
            match s.font {
                TextFont::Sans => {}
            }
            let font = match &selected_font {
                Some(path) => path,
                None => selected_font.insert(font()?),
            };
            let text = resources.write("cue", &cue.text)?;
            let color = |c: [u8; 4]| format!("0x{:02x}{:02x}{:02x}{:02x}", c[0], c[1], c[2], c[3]);
            let y = match s.anchor {
                TextAnchor::BottomCenter => format!("h-{}-text_h", s.margin),
                TextAnchor::Center => "(h-text_h)/2".into(),
                TextAnchor::TopCenter => s.margin.to_string(),
            };
            captions.push(Caption {
                filter: format!("drawtext=fontfile={}:textfile={}:expansion=none:reload=0:fontsize={}:fontcolor={}:bordercolor={}:borderw={}:x=(w-text_w)/2:y={y}",filter_option_literal(font)?,filter_option_literal(&text)?,s.font_size,color(s.color),color(s.outline_color),s.outline_width),
                start: cue.start.0,
                end: cue.end.0,
            });
        }
    }
    Ok(captions)
}
pub(super) fn append(
    parts: &mut Vec<String>,
    input: &str,
    captions: &[Caption],
    start: i64,
) -> String {
    let mut current = input.to_owned();
    let clock = if start == 0 {
        "n".into()
    } else {
        format!("(n+{start})")
    };
    for (index, cue) in captions.iter().enumerate() {
        let output = format!("caption{index}");
        parts.push(format!(
            "[{current}]{}:enable='gte({clock},{})*lt({clock},{})'[{output}]",
            cue.filter, cue.start, cue.end
        ));
        current = output;
    }
    current
}
