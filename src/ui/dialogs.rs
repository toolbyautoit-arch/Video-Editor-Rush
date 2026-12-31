use super::{DesktopApp, actions::Intent, egui};
use crate::{
    render::timeline::{
        ExportOptions, ExportPreset, ExportResolution, ExportSettings, export_source_candidates,
    },
    subtitle_io::SubtitleFormat,
    timeline::{AssetId, Profile, Rate},
};
use std::path::{Path, PathBuf};

/// Present generated Windows drive defaults only when ordinary spelling is equivalent.
/// Never apply this to typed input. Ambiguous verbatim spellings remain exact.
pub(super) fn generated_path_text(path: &Path) -> String {
    let text = path.to_string_lossy();
    #[cfg(windows)]
    if let Some(local) = text.strip_prefix(r"\\?\") {
        let bytes = local.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'\\'
            && ordinary_drive_components(&local[3..])
        {
            return local.to_owned();
        }
    }
    text.into_owned()
}

/// Lexical only: do not canonicalize or inspect the filesystem on the UI thread.
#[cfg(windows)]
fn ordinary_drive_components(tail: &str) -> bool {
    // Root and one trailing separator are equivalent; empty inner components are not.
    if tail.is_empty() {
        return true;
    }
    let tail = tail.strip_suffix('\\').unwrap_or(tail);
    tail.split('\\').all(|component| {
        if component.is_empty()
            || component.ends_with(['.', ' '])
            || component.chars().any(|c| {
                c.is_control() || matches!(c, '/' | ':' | '<' | '>' | '"' | '|' | '?' | '*')
            })
        {
            return false;
        }
        // DOS devices remain reserved with an extension, case-insensitively.
        let stem = component
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end_matches(' ')
            .to_ascii_uppercase();
        let numbered_device = stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|number| {
                matches!(
                    number,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            });
        !numbered_device
            && !matches!(
                stem.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            )
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PathKind {
    Open,
    Import,
    Save,
    Mlt,
    Export,
    Base,
}
impl PathKind {
    fn title(self) -> &'static str {
        match self {
            Self::Open => "Open project",
            Self::Import => "Import media",
            Self::Save => "Save project as",
            Self::Mlt => "Export Shotcut XML",
            Self::Export => "Export video",
            Self::Base => "Workspace folder",
        }
    }

    fn path_error(self, path: &Path) -> Option<&'static str> {
        let is_mlt = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mlt"));
        match self {
            _ if !path.is_absolute() => Some("An absolute path is required."),
            Self::Mlt if !is_mlt => Some("Choose a .mlt file for Shotcut XML."),
            Self::Save if is_mlt => {
                Some("Save as writes JSON. Use Export Shotcut XML for .mlt files.")
            }
            Self::Open if is_mlt => Some("Open supports JSON projects only."),
            _ => None,
        }
    }
}
pub(super) enum Dialog {
    RemoveTrackConfirm(Box<super::track_context::TrackRemovalDraft>),
    Markers(Box<super::markers::MarkerDraft>),
    SubtitleFind(Box<super::subtitle_find::SubtitleFindDraft>),
    ChapterExport(Box<super::chapter_export::ChapterExportDraft>),
    MissingSearch(Box<super::media_bin::missing_search::MissingSearchDraft>),
    Relink(Box<super::media_bin::relink::RelinkDraft>),
    ConfiguredExport {
        path: String,
        settings: ExportSettings,
        resolution: Option<ExportResolution>,
        candidates: Vec<AssetId>,
        stamp: (u64, u64),
    },
    Path {
        kind: PathKind,
        path: String,
        after: Option<Intent>,
        options: ExportOptions,
    },
    Crossfade {
        clip: String,
        duration: i64,
    },
    Subtitles {
        export: bool,
        track: String,
        format: SubtitleFormat,
        path: String,
    },
    Confirm(Intent),
    Profile(Profile),
    Help,
}
pub(super) const PANEL: egui::Color32 = egui::Color32::from_rgb(27, 30, 38);
pub(super) const TEAL: egui::Color32 = egui::Color32::from_rgb(88, 223, 205);
pub(super) const AMBER: egui::Color32 = egui::Color32::from_rgb(255, 186, 105);
pub(super) fn studio_controls(ui: &mut egui::Ui) {
    let slider = (ui.available_width() - 145.0).clamp(58.0, 215.0);
    let spacing = ui.spacing_mut();
    spacing.item_spacing = egui::vec2(6.0, 5.0);
    spacing.button_padding = egui::vec2(7.0, 4.0);
    spacing.slider_width = slider;
    let visuals = ui.visuals_mut();
    visuals.selection.bg_fill = egui::Color32::from_rgb(31, 78, 79);
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, TEAL);
    visuals.hyperlink_color = TEAL;
    visuals.extreme_bg_color = egui::Color32::from_rgb(17, 19, 25);
}
pub(super) fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(text).size(11.5).strong().color(TEAL));
        ui.add(egui::Separator::default().horizontal());
    });
}
pub(super) fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text).strong().color(PANEL))
        .fill(TEAL)
        .min_size(egui::vec2(90.0, 26.0))
}
impl DesktopApp {
    pub(super) fn open_path_dialog(&mut self, kind: PathKind, after: Option<Intent>) {
        let name = match kind {
            PathKind::Save => "project.json",
            PathKind::Mlt => "timeline.mlt",
            PathKind::Export => "export.mp4",
            _ => "",
        };
        let path = if kind == PathKind::Base {
            self.studio.base_dir.clone()
        } else {
            self.studio.base_dir.join(name)
        };
        if kind == PathKind::Export {
            self.export_ui.open();
            let candidates = export_source_candidates(&self.studio.project);
            let resolution = match candidates.as_slice() {
                [] => Some(ExportResolution::Project),
                [id] => Some(ExportResolution::Source(id.clone())),
                _ => None,
            };
            self.dialog = Some(Dialog::ConfiguredExport {
                path: generated_path_text(&path),
                settings: self.export_ui.last_settings.clone(),
                resolution,
                candidates,
                stamp: self.studio.gesture_stamp(),
            });
            return;
        }
        self.dialog = Some(Dialog::Path {
            kind,
            path: generated_path_text(&path),
            after,
            options: self.studio.export_options.clone(),
        });
    }
    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut keep = true;
        let mut replacement = None;
        egui::Modal::new(egui::Id::new("editor-modal")).frame(egui::Frame::window(&ctx.style()).fill(PANEL).inner_margin(14).corner_radius(9)).show(ctx,|ui| {
            let width = match &dialog {
Dialog::Confirm(_) | Dialog::Crossfade{..} => 430.0,
Dialog::Path{..} | Dialog::Subtitles{..} => 520.0,
_ => 600.0,
};
ui.set_width((ctx.content_rect().width()-48.0).clamp(160.0,width));
studio_controls(ui);
let scroll = matches!(&dialog, Dialog::Help | Dialog::Profile(_) | Dialog::Path{..} | Dialog::Subtitles{..} | Dialog::Crossfade{..} | Dialog::Confirm(_));
let mut content = |ui: &mut egui::Ui| {
            match &mut dialog {
                Dialog::RemoveTrackConfirm(draft) => {
keep = if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
false
} else {
self.track_removal_modal(ui, draft)
};
}
Dialog::Markers(draft) => { keep = self.markers_modal(ui, draft); }
                Dialog::SubtitleFind(draft) => {
                    // Find alone gives Escape precedence over same-batch activation.
                    keep = if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
                        false
                    } else {
                        self.subtitle_find_modal(ui, draft)
                    };
                }
                Dialog::ChapterExport(draft) => {
                    // Dismiss before callbacks, including an armed Export release.
                    keep = if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
                        false
                    } else {
                        self.chapter_export_modal(ui, draft)
                    };
                }
                Dialog::MissingSearch(draft) => { keep = self.missing_search_modal(ui, draft); }
                Dialog::Relink(draft) => { keep = self.relink_modal(ui, draft); }
                Dialog::ConfiguredExport { path, settings, resolution, candidates, stamp } => {
                    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) { keep = false; }
                    else { match self.configured_export_modal(ui, path, settings, resolution, candidates, *stamp) {
                        super::export_settings::ExportDialogAction::Keep => {},
                        super::export_settings::ExportDialogAction::Close => keep = false,
                        super::export_settings::ExportDialogAction::Profile => {
                            replacement = Some(Dialog::Profile(self.studio.project.profile.clone())); keep = false;
                        }
                    } }
                }
                Dialog::Path{kind,path,after,options}=>{
                    ui.heading(kind.title());
                    section(ui,"Full path");
                    let response=ui.add(egui::TextEdit::singleline(path).desired_width(f32::INFINITY).hint_text("C:\\workspace\\file"));
                    if response.gained_focus(){response.scroll_to_me(None);}
                    ui.small("Paste or type an absolute path. Paths with spaces need no quotes.");
                    if *kind == PathKind::Mlt {
                        ui.small("Export cuts only to a .mlt file in the current workspace. Projects with effects, titles or markers are rejected. Save as JSON to keep all edits.");
                    }
                    if matches!(kind, PathKind::Save | PathKind::Mlt | PathKind::Export) {
                        ui.colored_label(AMBER,"Choose a new file. Existing files are never overwritten.");
                    }
                    if *kind==PathKind::Import { ui.small("Outside media is copied into the workspace; existing files are never replaced. Copying and probing run in the background."); }
                    if *kind==PathKind::Export {
                        ui.separator();
                        egui::ComboBox::from_label("Format").selected_text(match options.preset { ExportPreset::H264Mp4=>"H.264 · MP4",ExportPreset::HevcMp4=>"HEVC · MP4",ExportPreset::Vp9Webm=>"VP9 · WebM" }).show_ui(ui,|ui| {
                            if ui.selectable_label(matches!(options.preset,ExportPreset::H264Mp4),"H.264 · MP4").clicked(){options.preset=ExportPreset::H264Mp4;}
                            if ui.selectable_label(matches!(options.preset,ExportPreset::HevcMp4),"HEVC · MP4").clicked(){options.preset=ExportPreset::HevcMp4;}
                            if ui.selectable_label(matches!(options.preset,ExportPreset::Vp9Webm),"VP9 · WebM").clicked(){options.preset=ExportPreset::Vp9Webm;}
                        });
                        ui.add(egui::Slider::new(&mut options.crf,0..=51).text("CRF · lower = better"));
                        ui.add(egui::Slider::new(&mut options.audio_bitrate_kbps,32..=512).text("Audio kb/s"));
                        let p=&self.studio.project.profile;
                        ui.label(format!("{} × {} · {}/{} fps · stereo 48 kHz",p.width,p.height,p.frame_rate.num,p.frame_rate.den));
                        let settings = ExportSettings::from(options.clone());
                        ui.strong(format!("Selected video encoder: {}", super::export_settings::encoder_label(&settings)));
                        ui.small("Video encoding and timeline filters run on the CPU with these presets.");
                    }
                    let error = kind.path_error(Path::new(path.as_str()));
                    if let Some(message) = error {
                        ui.colored_label(AMBER, message);
                    }
                    let enabled = error.is_none() && match kind {
                        PathKind::Import => self.import_enabled(),
                        PathKind::Save | PathKind::Open => !self.studio.saving,
                        PathKind::Mlt => !self.studio.saving && self.total() > 0,
                        PathKind::Export => self.tools_available && !self.studio.exporting && self.total() > 0,
                        PathKind::Base => self.studio.project.assets.is_empty(),
                    };
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Cancel").clicked(){keep=false;}
                        if ui.add_enabled(enabled,primary(kind.title())).clicked(){
                            let p=PathBuf::from(path.as_str());
                            match kind {
                                PathKind::Open=>{self.request_intent(Intent::Open(p),ctx); replacement=self.dialog.take();},
                                PathKind::Import=>{if self.studio.import_external(p){self.show_bin=true;self.bin_tab=super::BinTab::Media;self.search.clear();}},
                                PathKind::Save=>{self.studio.save(p); if self.studio.saving {self.pending_save=after.take();}},
                                PathKind::Mlt => { self.studio.export_mlt(p); },
                                PathKind::Export=>{
                                    self.studio.export_options=options.clone();
                                    self.submit_video_export(p, options.clone().into(), ExportResolution::Project);
                                },
                                PathKind::Base=>self.studio.set_base_dir(p),
                            }
                            keep=false;
                        }
                    });
                }
                Dialog::Crossfade { clip, duration } => {
ui.heading("Add crossfade");
ui.label("Selected clip → next touching clip on the same unlocked track.");
ui.colored_label(AMBER, "Right clip and same-track suffix shift earlier; other tracks and captions do not move.");
ui.horizontal_wrapped(|ui| { ui.label("Duration f"); ui.add(egui::DragValue::new(duration).range(2..=i64::MAX)); });
ui.small("Picture and linked audio use a linear crossfade. Select the seam later to resize or restore the cut.");
let valid = self.can_add_crossfade() && self.studio.selected.as_ref().is_some_and(|s| s.clip == *clip);
ui.horizontal_wrapped(|ui| {
if ui.button("Cancel").clicked() { keep = false; }
if ui.add_enabled(valid, primary("Create crossfade")).clicked() {
self.studio.add_crossfade(crate::timeline::Frame(*duration)); keep = false;
}
});
}
Dialog::Subtitles { export, track, format, path } => {
ui.heading(if *export { "Export subtitles" } else { "Import subtitles" });
let target = self.studio.project.subtitle_tracks.iter().find(|t| t.id == *track);
ui.label(format!("Track: {}", target.map(|t| t.name.as_str()).unwrap_or("removed")));
ui.horizontal_wrapped(|ui| { ui.selectable_value(format, SubtitleFormat::Srt, "SRT"); ui.selectable_value(format, SubtitleFormat::WebVtt, "WebVTT"); });
section(ui,"Full path");
ui.add(egui::TextEdit::singleline(path).desired_width(f32::INFINITY));
ui.small("UTF-8 sidecar. Import/export runs in the background; source files are never replaced.");
if *export { ui.colored_label(AMBER, "Choose a new file. Sidecars preserve plain text/timing, not style."); }
else { ui.small("Imported captions are added to this track as one undoable change. Warnings appear in status."); }
let valid = !path.trim().is_empty() && PathBuf::from(path.as_str()).is_absolute() && !self.studio.saving && target.is_some_and(|t| *export || !t.locked);
ui.horizontal_wrapped(|ui| {
if ui.button("Cancel").clicked() { keep = false; }
if ui.add_enabled(valid, primary(if *export { "Export sidecar" } else { "Import sidecar" })).clicked() {
if *export { self.studio.export_subtitles(PathBuf::from(path.as_str()), *format, track.clone()); }
else { self.studio.import_subtitles(PathBuf::from(path.as_str()), *format, track.clone()); }
keep = false;
}
});
}
Dialog::Confirm(intent)=>{
                    ui.heading("Save changes before continuing?");
                    ui.label("This project has unsaved edits. Discarding cannot be undone.");
                    if self.studio.saving {ui.spinner();ui.label("Saving…");}
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Cancel").clicked(){keep=false;}
                        if ui.add_enabled(!self.studio.saving,egui::Button::new(egui::RichText::new("Discard changes").color(AMBER))).clicked(){self.perform_intent(intent.clone(),ctx);keep=false;}
                        if ui.add_enabled(!self.studio.saving,primary("Save as…")).clicked(){
                            self.open_path_dialog(PathKind::Save,Some(intent.clone()));replacement=self.dialog.take();keep=false;
                        }
                    });
                }
                Dialog::Profile(profile)=>{
                    ui.heading("Project profile");section(ui,"CANVAS & TIMING");
                    let populated=!crate::timeline::profile_can_change_frame_rate(&self.studio.project);
                    ui.horizontal_wrapped(|ui| {
                        for (label,w,h) in [("720p",1280,720),("1080p",1920,1080),("Portrait",1080,1920),("Square",1080,1080)] {
                            if ui.selectable_label(profile.width==w && profile.height==h,label).clicked(){profile.width=w;profile.height=h;}
                        }
                    });
                    egui::Grid::new("profile-grid").num_columns(2).show(ui,|ui| {
                        ui.label("Width");ui.add(egui::DragValue::new(&mut profile.width).range(16..=4096).speed(2));ui.end_row();
                        ui.label("Height");ui.add(egui::DragValue::new(&mut profile.height).range(16..=4096).speed(2));ui.end_row();
                        ui.label("Frame rate");ui.add_enabled_ui(!populated,|ui| {
                            egui::ComboBox::from_id_salt("profile-fps").selected_text(format!("{}/{} fps",profile.frame_rate.num,profile.frame_rate.den)).show_ui(ui,|ui| {
                                for (label,n,d) in [("23.976",24000,1001),("24",24,1),("25",25,1),("29.97",30000,1001),("30",30,1),("50",50,1),("59.94",60000,1001),("60",60,1)] {
                                    if ui.selectable_label(profile.frame_rate.num==n&&profile.frame_rate.den==d,label).clicked(){profile.frame_rate=Rate{num:n,den:d};}
                                }
                            });
                        });ui.end_row();
                    });
                    if populated {ui.colored_label(AMBER,"Frame rate is locked by clips, captions, markers, transitions or source ranges.");}
                    if self.source_profile_controls(ui) { keep=false; }
                    ui.small("Even dimensions, 16–4096 px. Audio: 48 kHz stereo.");
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Cancel").clicked(){keep=false;}
                        if ui.add_enabled(profile.width.is_multiple_of(2)&&profile.height.is_multiple_of(2)&&!self.studio.saving,primary("Apply profile")).clicked(){self.studio.set_profile(profile.clone());keep=false;}
                    });
                }
                Dialog::Help=>{
                    ui.heading("Keyboard & capabilities");section(ui,"SHORTCUTS");
                    ui.label("Ctrl+N / O / I / S    New / Open / Import / Save as");
                    ui.label("Ctrl+Z / Y    Undo / Redo     Ctrl+X / C / V    Clip clipboard");
                    ui.label("Ctrl+click toggles clips on one track. Shift+click selects a range.");
                    ui.label("Paste inserts the selected clips together in timeline order, skipping gaps.");
                    ui.label("Space    Play / Pause     S    Split     F    Center playhead");
                    ui.label("← / →    One frame     Home / End    First / Last frame");
                    ui.label("Delete, X or Shift+Delete    Ripple delete selected media on this track");
                    ui.label("Ctrl+X also closes the gap. Use Lift on one clip to leave a gap.");
                    section(ui,"TIMELINE");ui.label("Follow playhead pages during playback; manual timeline scrolling suspends follow.");
                    ui.label("Drag a clip to move; drag its edges to trim. One release = one edit.");
                    ui.label("Snapping uses real clip edges, markers and the playhead. Gaps are preserved.");
                    section(ui,"ANALYSIS & PLAYBACK");ui.label("Analysis uses bounded decoded source-audio envelopes and sampled accepted display-frame histograms/luma/RGB. It is pre-effects audio and display-domain SDR approximation, not HDR/IRE or original-YUV measurement. Hidden analysis does not schedule work.");
                    ui.label("Select a crossfade seam before a clip body to resize or restore its cut. Captions have independent rows; edit text/start/end/style and Apply once. Caption dragging is not enabled.");
                    ui.label("Audio output is reported by the playback engine; playback can fall back to video only.");
                    if let Some(error)=&self.tool_error {ui.colored_label(AMBER,error);}
                    if ui.button("Done").clicked(){keep=false;}
                }
            }
};
if scroll {
egui::ScrollArea::vertical().id_salt("dialog-form").max_height((ctx.content_rect().height()-56.0).max(80.0)).show(ui,content);
} else {content(ui);}
});
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            keep = false;
        }
        self.dialog = if replacement.is_some() {
            replacement
        } else if keep {
            Some(dialog)
        } else {
            None
        };
    }
}
