//! A single transient draft and isolated still source view, never an editable document.
mod worker;
use super::super::{AMBER, MUTED, TEAL, egui};
use crate::{
    media::Toolchain,
    studio::Studio,
    timeline::{Asset, AssetId, Profile, SourceFrame, SourceRange},
};
use std::path::PathBuf;
use worker::{Identity, Worker};

#[derive(Clone, Eq, PartialEq)]
struct Origin {
    stamp: (u64, u64),
    base: PathBuf,
    profile: Profile,
    id: AssetId,
    asset: Asset,
    range: SourceRange,
}
pub(in crate::ui) struct SourceMonitorState {
    tools: Option<Toolchain>,
    worker: Option<Worker>,
    origin: Option<Origin>,
    desired: Option<Identity>,
    request: u64,
    cursor: String,
    in_bound: String,
    out_bound: String,
    fractional: bool,
    texture: Option<egui::TextureHandle>,
    status: String,
    message: String,
}
impl SourceMonitorState {
    pub fn new(tools: Option<Toolchain>) -> Self {
        Self {
            tools,
            worker: None,
            origin: None,
            desired: None,
            request: 0,
            cursor: "0".into(),
            in_bound: "0".into(),
            out_bound: "0".into(),
            fractional: false,
            texture: None,
            status: "Select a source".into(),
            message: String::new(),
        }
    }
    fn invalidate(&mut self) {
        if let Some(worker) = &self.worker {
            worker.invalidate();
        }
        self.desired = None;
        self.texture = None;
    }
    pub fn sync(&mut self, studio: &Studio, selected: Option<&AssetId>, ctx: &egui::Context) {
        let current = selected.and_then(|id| {
            studio.project.assets.get(id).and_then(|asset| {
                studio.project.source_range(id).ok().map(|range| Origin {
                    stamp: studio.gesture_stamp(),
                    base: studio.base_dir.clone(),
                    profile: studio.project.profile.clone(),
                    id: id.clone(),
                    asset: asset.clone(),
                    range,
                })
            })
        });
        if self.origin != current {
            let same_source = self
                .origin
                .as_ref()
                .zip(current.as_ref())
                .is_some_and(|(a, b)| a.id == b.id);
            self.message = if same_source {
                "Source/document changed: draft reloaded.".into()
            } else {
                String::new()
            };
            self.invalidate();
            self.origin = current;
            self.cursor = "0".into();
            if let Some(origin) = &self.origin {
                self.fractional = origin.range.in_frame.den != 1 || origin.range.out_frame.den != 1;
                self.in_bound = origin.range.in_frame.num.to_string();
                self.out_bound = origin.range.out_frame.num.to_string();
            }
        }
        let Some(origin) = self.origin.clone() else {
            self.status = "Select a source".into();
            return;
        };
        if studio.saving {
            self.invalidate();
            self.status = "Source still paused while saving".into();
            return;
        }
        if origin.asset.video.is_none() {
            self.invalidate();
            self.status = "Audio-only source: no still image".into();
            return;
        }
        let Some(tools) = self.tools.clone() else {
            self.status = "FFmpeg unavailable: no source still".into();
            return;
        };
        let Some(cursor) = self.cursor_value() else {
            self.invalidate();
            self.status = "Enter a valid source cursor".into();
            return;
        };
        let unchanged = self.desired.as_ref().is_some_and(|id| {
            id.stamp == origin.stamp
                && id.base == origin.base
                && id.profile == origin.profile
                && id.asset_id == origin.id
                && id.asset == origin.asset
                && id.cursor == cursor
        });
        if !unchanged {
            self.invalidate();
            self.request = self
                .request
                .checked_add(1)
                .expect("source request lifetime exhausted");
            let identity = Identity {
                stamp: origin.stamp,
                base: origin.base,
                profile: origin.profile,
                asset_id: origin.id,
                asset: origin.asset,
                request: self.request,
                cursor,
            };
            let worker = self
                .worker
                .get_or_insert_with(|| Worker::new(tools.clone()));
            worker.submit(identity.clone());
            self.desired = Some(identity);
            self.status = "Decoding source still...".into();
        }
        if let Some(reply) = self.worker.as_ref().and_then(Worker::take)
            && self.desired.as_ref() == Some(&reply.identity)
        {
            match reply.result {
                Ok(frame) => {
                    self.texture = Some(ctx.load_texture(
                        "source-still-only",
                        egui::ColorImage::from_rgba_unmultiplied(
                            [frame.width as usize, frame.height as usize],
                            &frame.rgba,
                        ),
                        egui::TextureOptions::LINEAR,
                    ));
                    self.status = "Source still (320 x 180); no audio/playback".into();
                }
                Err(error) => {
                    self.texture = None;
                    self.status = format!("Source still error: {error}");
                }
            }
        }
    }
    fn duration(&self) -> Option<i64> {
        self.origin
            .as_ref()
            .and_then(|o| o.asset.duration_at(o.profile.frame_rate).ok())
            .map(|d| d.0)
    }
    fn cursor_value(&self) -> Option<i64> {
        self.cursor
            .parse::<i64>()
            .ok()
            .filter(|c| *c >= 0 && *c < self.duration().unwrap_or(0))
    }
    fn draft(&self) -> Option<SourceRange> {
        if self.fractional {
            return None;
        }
        let start = self.in_bound.parse::<i64>().ok()?;
        let end = self.out_bound.parse::<i64>().ok()?;
        (start >= 0 && start < end && end <= self.duration()?).then_some(SourceRange {
            in_frame: SourceFrame::integer(start),
            out_frame: SourceFrame::integer(end),
        })
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        studio: &mut Studio,
        selected: &AssetId,
        enabled: bool,
    ) {
        self.sync(studio, Some(selected), ui.ctx());
        let Some(origin) = self.origin.clone() else {
            ui.small("Source range unavailable");
            return;
        };
        let duration = self.duration().unwrap_or(0);
        ui.label(
            egui::RichText::new("SOURCE / PROJECT-FRAME GRID")
                .small()
                .color(TEAL),
        );
        ui.small(format!(
            "{}/{} fps; Out exclusive; D={duration}",
            origin.profile.frame_rate.num, origin.profile.frame_rate.den
        ));
        if !self.message.is_empty() {
            ui.colored_label(AMBER, &self.message);
        }
        ui.add_enabled_ui(enabled, |ui| {
            ui.horizontal(|ui| {
                ui.label("Cursor");
                ui.add(
                    egui::TextEdit::singleline(&mut self.cursor)
                        .id_salt("source-cursor")
                        .desired_width(75.0),
                );
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.fractional && self.cursor_value().is_some(),
                        egui::Button::new("Set In"),
                    )
                    .clicked()
                {
                    self.in_bound = self.cursor_value().unwrap().to_string();
                }
                if ui
                    .add_enabled(
                        !self.fractional && self.cursor_value().is_some(),
                        egui::Button::new("Set Out"),
                    )
                    .clicked()
                {
                    self.out_bound = (self.cursor_value().unwrap() + 1).min(duration).to_string();
                }
            });
            if self.fractional {
                ui.small(format!(
                    "In {}/{}; Out {}/{} (exclusive)",
                    origin.range.in_frame.num,
                    origin.range.in_frame.den,
                    origin.range.out_frame.num,
                    origin.range.out_frame.den
                ));
                ui.small("Exact fractional range (read-only).");
                if ui.button("Replace with integer bounds").clicked() {
                    self.fractional = false;
                    self.in_bound = "0".into();
                    self.out_bound = duration.to_string();
                }
            } else {
                ui.horizontal(|ui| {
                    ui.label("In");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.in_bound)
                            .id_salt("source-in")
                            .desired_width(65.0),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Out (exclusive)");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.out_bound)
                            .id_salt("source-out")
                            .desired_width(65.0),
                    );
                });
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.draft().is_some_and(|r| r != origin.range),
                        egui::Button::new("Apply range"),
                    )
                    .clicked()
                    && self.origin.as_ref() == Some(&origin)
                    && studio.gesture_stamp() == origin.stamp
                {
                    studio.set_source_range(selected.clone(), self.draft());
                }
                if ui
                    .add_enabled(
                        studio.project.source_ranges.contains_key(selected),
                        egui::Button::new("Reset range"),
                    )
                    .clicked()
                {
                    studio.set_source_range(selected.clone(), None);
                }
            });
            if !self.fractional && self.draft().is_none() {
                ui.colored_label(AMBER, "Use integers: 0 <= In < Out <= D");
            }
        });
        // Controls can change the cursor or canonical origin in this very frame.
        // Invalidate old pixels before emitting any image shape for that identity.
        self.sync(studio, Some(selected), ui.ctx());
        ui.separator();
        if let Some(texture) = &self.texture {
            let width = ui.available_width().min(320.0);
            ui.add(
                egui::Image::new(texture)
                    .fit_to_exact_size(egui::vec2(width, width * 180.0 / 320.0)),
            );
        } else {
            ui.colored_label(MUTED, "No decoded source image");
        }
        ui.small(&self.status);
    }
}
