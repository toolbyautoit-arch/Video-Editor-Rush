//! Transition-only path: each overlap is one premultiplied track-local layer.
use super::{effects, graph::samples};
use crate::{
    render::RenderError,
    timeline::{Clip, Project, Rate, Track},
};
use std::collections::BTreeMap;
pub(super) fn gain(
    project: &Project,
    clip: &Clip,
    rate: Rate,
) -> Result<Option<String>, RenderError> {
    let mut gains = Vec::new();
    let local = samples(clip.start.0, rate)?;
    for t in &project.transitions {
        if t.left_clip != clip.id && t.right_clip != clip.id {
            continue;
        }
        let w = project
            .transition_window(&t.id)
            .map_err(|e| RenderError::Invalid(e.to_string()))?;
        let a = samples(w.start.0, rate)?;
        let b = samples(w.end.0, rate)?;
        let u = format!("clip((n+{local}-{a})/{},0,1)", b - a - 1);
        gains.push(if t.left_clip == clip.id {
            format!("(1-({u}))")
        } else {
            format!("({u})")
        });
    }
    Ok((!gains.is_empty()).then(|| gains.join("*")))
}
pub(super) fn compose(
    parts: &mut Vec<String>,
    project: &Project,
    track: &Track,
    clips: &[(usize, &Clip)],
    layer: &mut usize,
) -> Result<(), RenderError> {
    let p = &project.profile;
    let rate = p.frame_rate;
    let fps = format!("{}/{}", rate.num, rate.den);
    let mut branches = BTreeMap::new();
    for &(index, clip) in clips {
        let d = clip
            .duration()
            .map_err(|e| RenderError::Invalid(e.to_string()))?
            .0;
        let c = effects::clock(&clip.effects, &format!("round(t*({fps}))"));
        let (x, y) = if clip.effects.enabled {
            (
                effects::scalar(&clip.effects.x, &c),
                effects::scalar(&clip.effects.y, &c),
            )
        } else {
            ("0".into(), "0".into())
        };
        parts.push(format!("color=c=black@0:s={}x{}:r={fps},format=rgba,trim=end_frame={d},settb={}/{},setpts=N[clear{index}]",p.width,p.height,rate.den,rate.num));
        parts.push(format!("[clear{index}][fx{index}]overlay=x='(main_w-overlay_w)/2+({x})':y='(main_h-overlay_h)/2+({y})':eval=frame:eof_action=pass:repeatlast=0:format=auto[canvas{index}]"));
        let incident = project
            .transitions
            .iter()
            .filter(|t| t.left_clip == clip.id || t.right_clip == clip.id)
            .collect::<Vec<_>>();
        let labels = (0..=incident.len())
            .map(|n| format!("[piece{index}_{n}]"))
            .collect::<String>();
        parts.push(format!(
            "[canvas{index}]split={}{labels}",
            incident.len() + 1
        ));
        let mut enable = format!(
            "gte(round(t*({fps})),{})*lt(round(t*({fps})),{})",
            clip.start.0,
            clip.end()
                .map_err(|e| RenderError::Invalid(e.to_string()))?
                .0
        );
        for (n, t) in incident.into_iter().enumerate() {
            let w = project
                .transition_window(&t.id)
                .map_err(|e| RenderError::Invalid(e.to_string()))?;
            enable.push_str(&format!(
                "*(1-gte(round(t*({fps})),{})*lt(round(t*({fps})),{}))",
                w.start.0, w.end.0
            ));
            branches.insert(
                (t.id.clone(), clip.id.clone()),
                format!("piece{index}_{}", n + 1),
            );
        }
        parts.push(format!(
            "[piece{index}_0]setpts=N+{}[exclusive{index}]",
            clip.start.0
        ));
        parts.push(format!("[base{}][exclusive{index}]overlay=eof_action=pass:repeatlast=0:format=auto:enable='{enable}'[base{}]",*layer,*layer+1));
        *layer += 1;
    }
    for (n, t) in project
        .transitions
        .iter()
        .enumerate()
        .filter(|(_, t)| track.clips.iter().any(|c| c.id == t.left_clip))
    {
        let w = project
            .transition_window(&t.id)
            .map_err(|e| RenderError::Invalid(e.to_string()))?;
        let d = w.end.0 - w.start.0;
        for (side, id) in [("l", &t.left_clip), ("r", &t.right_clip)] {
            let (_, clip) = clips
                .iter()
                .find(|(_, c)| &c.id == id)
                .expect("validated transition reference");
            let input = &branches[&(t.id.clone(), id.clone())];
            let begin = w.start.0 - clip.start.0;
            parts.push(format!("[{input}]trim=start_frame={begin}:end_frame={},settb={}/{},setpts=N,format=gbrap,premultiply=inplace=1[blend{n}{side}]",begin+d,rate.den,rate.num));
        }
        parts.push(format!("[blend{n}l][blend{n}r]blend=all_expr='A*(1-clip((N-1)/{},0,1))+B*clip((N-1)/{},0,1)',unpremultiply=inplace=1,format=rgba,settb={}/{},setpts=N+{}[transition{n}]",d-1,d-1,rate.den,rate.num,w.start.0));
        parts.push(format!("[base{}][transition{n}]overlay=eof_action=pass:repeatlast=0:format=auto:enable='gte(round(t*({fps})),{})*lt(round(t*({fps})),{})'[base{}]",*layer,w.start.0,w.end.0,*layer+1));
        *layer += 1;
    }
    Ok(())
}
