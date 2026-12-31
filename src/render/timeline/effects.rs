//! Expressions are generated exclusively from validated integer model values.
use crate::{
    render::RenderError,
    timeline::{Effects, Interpolation, Scalar},
};

pub(super) fn scalar(s: &Scalar, clock: &str) -> String {
    if s.keys.is_empty() {
        return s.value.to_string();
    }
    let last = s.keys.last().expect("nonempty");
    let mut expression = last.value.to_string();
    for pair in s.keys.windows(2).rev() {
        let a = &pair[0];
        let b = &pair[1];
        let value = match a.interpolation {
            Interpolation::Hold => a.value.to_string(),
            Interpolation::Linear => format!(
                "({}+trunc(({}-{})*(({clock})-{})/{}))",
                a.value,
                b.value,
                a.value,
                a.at.0,
                b.at.0 - a.at.0
            ),
        };
        expression = format!("if(lt(({clock}),{}),{value},{expression})", b.at.0);
    }
    format!(
        "if(lt(({clock}),{}),{},{expression})",
        s.keys[0].at.0, s.value
    )
}
pub(super) fn clock(e: &Effects, local: &str) -> String {
    format!("clip({}+({local}),0,{})", e.offset.0, e.length.0)
}
pub(super) fn envelope(e: &Effects, clock: &str) -> String {
    let mut factors = Vec::new();
    if e.fade_in.0 > 0 {
        factors.push(format!("clip(({clock})/{},0,1)", e.fade_in.0));
    }
    if e.fade_out.0 > 0 {
        factors.push(format!(
            "clip(({}-({clock}))/{},0,1)",
            e.length.0, e.fade_out.0
        ));
    }
    if factors.is_empty() {
        "1".into()
    } else {
        factors.join("*")
    }
}
pub(super) fn nonneutral(s: &Scalar, value: i32) -> bool {
    s.value != value || s.keys.iter().any(|k| k.value != value)
}
pub(super) fn visual(e: &Effects) -> bool {
    nonneutral(&e.opacity, 1_000_000)
        || nonneutral(&e.x, 0)
        || nonneutral(&e.y, 0)
        || nonneutral(&e.scale, 1_000_000)
        || nonneutral(&e.rotation, 0)
        || nonneutral(&e.brightness, 0)
        || nonneutral(&e.contrast, 1_000_000)
        || nonneutral(&e.saturation, 1_000_000)
        || e.crop.left != 0
        || e.crop.right != 0
        || e.crop.top != 0
        || e.crop.bottom != 0
        || e.grayscale
        || e.sepia
        || e.blur != 0
        || e.sharpen != 0
}
pub(crate) fn scale_fits(width: u32, height: u32, scale: u64, rotation: &Scalar) -> bool {
    let w = (u64::from(width) * scale).div_ceil(1_000_000);
    let h = (u64::from(height) * scale).div_ceil(1_000_000);
    w <= 8192 && h <= 8192 && (w * w + h * h <= 8192 * 8192 || !nonneutral(rotation, 0))
}
pub(super) fn validate(e: &Effects, width: u32, height: u32) -> Result<(), RenderError> {
    if !e.enabled {
        return Ok(());
    }
    let scale = e
        .scale
        .keys
        .iter()
        .map(|k| k.value)
        .chain([e.scale.value])
        .max()
        .unwrap_or(1_000_000) as u64;
    if !scale_fits(width, height, scale, &e.rotation) {
        return Err(RenderError::Invalid(
            "transformed layer exceeds 8192-pixel resource bound".into(),
        ));
    }
    if !e.scale.keys.is_empty() && nonneutral(&e.rotation, 0) {
        return Err(RenderError::Invalid("animated scale combined with rotation is unsupported; use separate clips or constant scale".into()));
    }
    Ok(())
}
/// Build a bounded filter chain. Color processing preserves source alpha separately.
pub(super) fn video(
    parts: &mut Vec<String>,
    input: &str,
    output: &str,
    e: &Effects,
    canvas: (u32, u32),
    fps: &str,
    index: usize,
) {
    video_at(parts, input, output, e, canvas, fps, (index, 0));
}
/// `first` is the retained original clip-local frame, not an effects offset or
/// absolute timeline position. Each filter's n/N/t restarts after range trim.
pub(super) fn video_at(
    parts: &mut Vec<String>,
    input: &str,
    output: &str,
    e: &Effects,
    canvas: (u32, u32),
    fps: &str,
    origin: (usize, i64),
) {
    let (index, first) = origin;
    let original = |local: &str| {
        if first == 0 {
            local.to_owned()
        } else {
            format!("{first}+({local})")
        }
    };
    let (width, height) = canvas;
    let mut filters = Vec::new();
    if e.enabled && (e.crop.left | e.crop.top | e.crop.right | e.crop.bottom) != 0 {
        filters.push(format!(
            "crop=iw-{}-{}:ih-{}-{}:{}:{}:exact=1",
            e.crop.left, e.crop.right, e.crop.top, e.crop.bottom, e.crop.left, e.crop.top
        ));
    }
    filters.push(format!(
        "scale={width}:{height}:force_original_aspect_ratio=decrease:reset_sar=1"
    ));
    filters.push("format=rgba".into());
    if !e.enabled {
        parts.push(format!("[{input}]{}[{output}]", filters.join(",")));
        return;
    }
    let cn = clock(e, &original("n"));
    let ct = clock(e, &original(&format!("round(t*({fps}))")));
    if nonneutral(&e.scale, 1_000_000) {
        let s = scalar(&e.scale, &cn);
        filters.push(format!(
            "scale=w='max(1,round(iw*({s})/1000000))':h='max(1,round(ih*({s})/1000000))':eval=frame"
        ));
    }
    if nonneutral(&e.rotation, 0) {
        let r = scalar(&e.rotation, &ct);
        filters.push(format!(
            "rotate=angle='({r})*PI/180000':ow='ceil(hypot(iw,ih))':oh=ow:c=none"
        ));
    }
    let color = nonneutral(&e.brightness, 0)
        || nonneutral(&e.contrast, 1_000_000)
        || nonneutral(&e.saturation, 1_000_000)
        || e.grayscale
        || e.sepia
        || e.blur > 0
        || e.sharpen > 0;
    if color {
        // A second scale can otherwise negotiate a format without alpha on
        // the split, making alphaextract fail when Zoom and Color are combined.
        if nonneutral(&e.scale, 1_000_000) && !nonneutral(&e.rotation, 0) {
            filters.push("format=rgba".into());
        }
        parts.push(format!(
            "[{input}]{},split=2[c{index}][m{index}]",
            filters.join(",")
        ));
        parts.push(format!("[m{index}]alphaextract[mask{index}]"));
        let cc = clock(e, &original("N"));
        let brightness = scalar(&e.brightness, &cc);
        let contrast = scalar(&e.contrast, &cc);
        let saturation = if e.grayscale {
            "0".into()
        } else {
            scalar(&e.saturation, &cc)
        };
        let component = |channel: &str| {
            format!(
                "clip(((0.2126*r(X,Y)+0.7152*g(X,Y)+0.0722*b(X,Y))+({saturation})/1000000*({channel}(X,Y)-(0.2126*r(X,Y)+0.7152*g(X,Y)+0.0722*b(X,Y)))-127.5)*({contrast})/1000000+127.5+255*({brightness})/1000000,0,255)"
            )
        };
        let mut c = vec![format!(
            "geq=r='{}':g='{}':b='{}'",
            component("r"),
            component("g"),
            component("b")
        )];
        if e.sepia {
            c.push("colorchannelmixer=.393:.769:.189:0:.349:.686:.168:0:.272:.534:.131".into());
        }
        if e.blur > 0 {
            c.push(format!("gblur=sigma={:.6}", f64::from(e.blur) / 2.0));
        }
        if e.sharpen > 0 {
            c.push(format!("unsharp=5:5:{:.6}", f64::from(e.sharpen) / 1000.0));
        }
        c.push("format=rgb24".into());
        parts.push(format!("[c{index}]{}[col{index}]", c.join(",")));
        parts.push(format!(
            "[col{index}][mask{index}]alphamerge[merged{index}]"
        ));
        filters.clear();
    }
    let current = if color {
        format!("merged{index}")
    } else {
        input.to_string()
    };
    if nonneutral(&e.opacity, 1_000_000) || e.fade_in.0 > 0 || e.fade_out.0 > 0 {
        if e.opacity.keys.is_empty() && e.fade_in.0 == 0 && e.fade_out.0 == 0 {
            filters.push(format!(
                "colorchannelmixer=aa={:.6}",
                f64::from(e.opacity.value) / 1_000_000.0
            ));
        } else {
            let c = clock(e, &original("N"));
            let alpha = format!("({})/1000000*({})", scalar(&e.opacity, &c), envelope(e, &c));
            filters.push(format!(
                "geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='alpha(X,Y)*({alpha})'"
            ));
        }
    }
    if filters.is_empty() {
        filters.push("null".into());
    }
    parts.push(format!("[{current}]{}[{output}]", filters.join(",")));
}
