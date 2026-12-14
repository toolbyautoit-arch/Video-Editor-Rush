use super::plan::RenderPlan;

pub(super) fn filtergraph(plan: &RenderPlan) -> String {
    let mut chains = Vec::with_capacity(plan.segments.len() * 2 + 1);
    let mut concat = String::new();
    for (index, segment) in plan.segments.iter().enumerate() {
        let duration = segment.out_frame - segment.in_frame;
        let samples = segment.out_sample - segment.in_sample;
        // Normalize SAR during aspect fitting so the input display aspect, not
        // merely its coded dimensions, determines the square-pixel content size.
        chains.push(format!("[{index}:{}]setpts=PTS-STARTPTS,scale=1280:720:force_original_aspect_ratio=decrease:force_divisible_by=2:reset_sar=1,pad=1280:720:(ow-iw)/2:(oh-ih)/2,setsar=1,format=yuv420p,tpad=stop_mode=clone:stop_duration={},fps=30,trim=start_frame={}:end_frame={},setpts=PTS-STARTPTS[v{index}]", segment.video_stream_index, format_duration(segment.out_frame), segment.in_frame, segment.out_frame));
        if let Some(audio_index) = segment.audio_stream_index {
            let offset = segment.audio_offset_samples.unwrap_or(0);
            chains.push(format!("[{index}:{audio_index}]aresample=48000,asetpts=PTS-STARTPTS+({offset})/(48000*TB),aresample=48000:async=1:first_pts=0,atrim=start_sample={}:end_sample={},apad=whole_len={samples},atrim=end_sample={samples},aformat=sample_rates=48000:channel_layouts=stereo,asetpts=PTS-STARTPTS[a{index}]", segment.in_sample, segment.out_sample));
        } else {
            chains.push(format!("anullsrc=r=48000:cl=stereo,atrim=end_sample={samples},asetpts=PTS-STARTPTS[a{index}]"));
        }
        concat.push_str(&format!("[v{index}][a{index}]"));
        debug_assert!(samples == duration * 1600);
    }
    chains.push(format!(
        "{concat}concat=n={}:v=1:a=1[vout][aout]",
        plan.segments.len()
    ));
    chains.join(";")
}

fn format_duration(frames: i64) -> String {
    let whole = frames / 30;
    let remainder = frames % 30;
    format!("{whole}.{:09}", (remainder as i128 * 1_000_000_000 / 30))
}

pub(super) fn preview_graph(plan: &RenderPlan, frame: i64) -> String {
    let graph = filtergraph(plan).replace("[vout]", "[vfull]");
    format!("{graph};[vfull]select=eq(n\\,{frame})[vout];[aout]anullsink")
}
