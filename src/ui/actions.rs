use super::{DesktopApp, Dialog, egui, geometry::shortcuts_allowed};
use crate::timeline::{Edit, Frame, Marker};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT_SUBTITLE_SPLIT: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub(super) enum Intent {
    New,
    Open(PathBuf),
    Close,
}

impl DesktopApp {
    pub(super) fn request_intent(&mut self, intent: Intent, ctx: &egui::Context) {
        self.cancel_timeline_gestures();
        if self.studio.saving {
            self.studio.status =
                "Wait for the current save to finish before replacing this document.".into();
        } else if self.studio.dirty {
            self.dialog = Some(Dialog::Confirm(intent));
        } else {
            self.perform_intent(intent, ctx);
        }
    }
    pub(super) fn perform_intent(&mut self, intent: Intent, ctx: &egui::Context) {
        self.cancel_timeline_gestures();
        match intent {
            Intent::New => {
                self.studio.new_project();
                self.timeline_document_epoch = self.studio.gesture_stamp().0;
                self.reset_timeline_view_ui(ctx);
            }
            Intent::Open(path) => self.studio.open(path),
            Intent::Close => {
                self.close_allowed = true;
                self.studio.stop_playback();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
    pub(super) fn finish_pending_save(&mut self, ctx: &egui::Context) {
        if self.pending_save.is_some() && !self.studio.saving {
            let intent = self.pending_save.take().expect("checked");
            if !self.studio.dirty {
                self.perform_intent(intent, ctx);
            }
            // A failed save never discards the project or closes the window.
        }
    }
    pub(super) fn drop_rejection(&self) -> Option<&'static str> {
        if self.dialog.is_some() || self.pending_save.is_some() {
            Some("close the dialog before dropping files")
        } else if self.studio.saving {
            Some("wait for the project save to finish")
        } else {
            None
        }
    }
    pub(super) fn handle_drops(&mut self, ctx: &egui::Context) {
        let files = ctx.input(|i| i.raw.dropped_files.clone());
        if files.is_empty() {
            return;
        }
        let reject = |app: &mut Self, reason: &str| {
            let message = format!("Drop rejected: {reason}");
            app.studio.status = message.clone();
            app.drop_notice = Some(message);
        };
        if let Some(reason) = self.drop_rejection() {
            reject(self, reason);
            return;
        }
        if files.iter().any(|f| f.path.is_none()) {
            reject(self, "only local file paths are supported");
            return;
        }
        let mut paths: Vec<_> = files.into_iter().filter_map(|f| f.path).collect();
        paths.sort();
        paths.dedup();
        let json = paths
            .iter()
            .filter(|p| {
                p.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            })
            .count();
        if json > 0 {
            if paths.len() != 1 {
                reject(
                    self,
                    "mixed project/media or multiple-project batch; drop one project separately",
                );
                return;
            }
            self.drop_notice = None;
            self.request_intent(Intent::Open(paths.remove(0)), ctx);
            return;
        }
        if !self.tools_available {
            reject(self, "FFmpeg/ffprobe unavailable; see tool diagnostics");
            return;
        }
        let mut admitted = 0;
        let count = paths.len();
        for path in paths {
            if self.studio.import_external(path) {
                admitted += 1;
            }
        }
        if admitted > 0 {
            self.show_bin = true;
            self.bin_tab = super::BinTab::Media;
            self.search.clear();
        }
        let message = format!(
            "Drop: {admitted} import(s) queued; {} rejected/not queued (duplicate, queue full or unavailable).",
            count - admitted
        );
        self.studio.status = message.clone();
        self.drop_notice = Some(message);
    }
    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        self.guard_caption_gestures(ctx);
        // Replay owned Escape in native order with pointer events, not before a release.
        if self.timeline.caption_capture
            && ctx.input(|i| {
                i.raw.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key {
                            key: egui::Key::Escape,
                            pressed: true,
                            ..
                        }
                    )
                })
            })
        {
            return;
        }
        if !shortcuts_allowed(
            ctx.wants_keyboard_input(),
            self.dialog.is_some() || self.pending_save.is_some(),
        ) {
            return;
        }
        let native_clipboard = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_)
                )
            })
        });
        let command = ctx.input(|i| i.modifiers.command);
        if command {
            let key = |k| ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, k));
            if key(egui::Key::N) {
                self.request_intent(Intent::New, ctx);
            } else if key(egui::Key::O) {
                self.open_path_dialog(super::dialogs::PathKind::Open, None);
            } else if key(egui::Key::I) && self.import_enabled() {
                self.open_path_dialog(super::dialogs::PathKind::Import, None);
            } else if key(egui::Key::S) && !self.studio.saving {
                self.open_path_dialog(super::dialogs::PathKind::Save, None);
            } else if key(egui::Key::Z) && !self.studio.saving {
                self.cancel_timeline_gestures();
                if ctx.input(|i| i.modifiers.shift) {
                    self.studio.redo();
                } else {
                    self.studio.undo();
                }
            } else if key(egui::Key::Y) && !self.studio.saving {
                self.cancel_timeline_gestures();
                self.studio.redo();
            } else if key(egui::Key::X) && !native_clipboard && self.selected_unlocked() {
                self.studio.cut();
            } else if key(egui::Key::C) && !native_clipboard {
                self.studio.copy();
            } else if key(egui::Key::V)
                && !native_clipboard
                && self.studio.can_paste()
                && !self.studio.saving
            {
                self.studio.paste();
            }
        } else {
            let key = |k| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
            let exact_key = |k, expected| {
                ctx.input_mut(|i| {
                    let exact = i.events.iter().any(|event| {
                        matches!(event,
                    egui::Event::Key { key, pressed: true, modifiers, .. }
                        if *key == k && modifiers.matches_exact(expected))
                    });
                    exact && i.consume_key(expected, k)
                })
            };
            if key(egui::Key::Escape) {
                self.cancel_timeline_gestures();
            } else if key(egui::Key::Space) && self.total() > 0 {
                self.studio.toggle_playback();
            } else if key(egui::Key::S) {
                if let Some((track, cue)) = self.studio.selected_subtitle() {
                    if !track.locked && !self.studio.saving {
                        let id = cue.id.clone();
                        let right_id = loop {
                            let candidate = format!(
                                "ui-subtitle-split-{}",
                                NEXT_SUBTITLE_SPLIT.fetch_add(1, Ordering::Relaxed)
                            );
                            if self
                                .studio
                                .project
                                .subtitle_tracks
                                .iter()
                                .all(|t| t.cues.iter().all(|c| c.id != candidate))
                            {
                                break candidate;
                            }
                        };
                        self.studio.edit(Edit::SplitSubtitle {
                            cue: id,
                            at: Frame(self.studio.playhead),
                            right_id,
                        });
                    }
                } else if self.selected_unlocked() {
                    self.studio.split_selected();
                }
            } else if exact_key(egui::Key::Delete, egui::Modifiers::SHIFT)
                || (ctx.input(|i| {
                    i.events.iter().any(|event| {
                        matches!(
                            event,
                            egui::Event::Key {
                                key: egui::Key::X,
                                pressed: true,
                                repeat: false,
                                modifiers,
                                ..
                            } if *modifiers == egui::Modifiers::NONE
                        )
                    })
                }) && exact_key(egui::Key::X, egui::Modifiers::NONE))
            {
                if self.studio.extra_selection().is_none() && self.selected_unlocked() {
                    self.studio.delete_selected(true);
                }
            } else if !self.timeline.caption_capture
                && self.timeline.drag.is_none()
                && self.timeline.caption_drag.is_none()
                && !ctx.input(|i| i.pointer.any_down())
                && !egui::DragAndDrop::has_any_payload(ctx)
                && exact_key(egui::Key::F, egui::Modifiers::NONE)
            {
                self.center_playhead_ui();
            } else if key(egui::Key::Delete) {
                if let Some((track, cue)) = self.studio.selected_subtitle() {
                    if !track.locked && !self.studio.saving {
                        self.studio.edit(Edit::RemoveSubtitle {
                            cue: cue.id.clone(),
                        });
                    }
                } else if self.studio.selected_transition().is_some() && !self.studio.saving {
                    self.studio.remove_crossfade();
                } else if self.selected_unlocked() {
                    self.studio.delete_selected(false);
                }
            } else if key(egui::Key::ArrowLeft) {
                self.seek_ui(self.studio.playhead.saturating_sub(1));
            } else if key(egui::Key::ArrowRight) {
                self.seek_ui(self.studio.playhead.saturating_add(1));
            } else if key(egui::Key::Home) {
                self.seek_ui(0);
            } else if key(egui::Key::End) {
                self.seek_ui(self.total().saturating_sub(1).max(0));
            }
        }
        // egui emits clipboard events rather than key presses on some native platforms.
        let events = ctx.input(|i| i.events.clone());
        for event in events {
            match event {
                egui::Event::Copy => self.studio.copy(),
                egui::Event::Cut if self.selected_unlocked() => self.studio.cut(),
                egui::Event::Paste(_) if self.studio.can_paste() && !self.studio.saving => {
                    self.studio.paste()
                }
                _ => {}
            }
        }
    }
    pub(super) fn add_marker(&mut self, ctx: &egui::Context) {
        if !self.marker_ui_available(ctx) {
            return;
        }
        self.studio.edit(Edit::AddMarker {
            marker: Marker {
                at: Frame(self.studio.playhead),
                label: format!("Marker {}", self.studio.project.markers.len() + 1),
            },
        });
    }
}
