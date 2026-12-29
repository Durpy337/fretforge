//! The Home page: the song to continue with, ways to start one, and recent songs.

use std::path::PathBuf;

use eframe::egui::{Rect, Response, Sense, Stroke, StrokeKind, Ui, WidgetInfo, WidgetType, vec2};

use super::Facts;
use crate::ui::{
    FretForge,
    design::{self, Icon, Palette, Type, spacing},
    preferences::Workspace,
    projects::Action,
};

const RECENT: usize = 5;
const START_HEIGHT: f32 = 92.0;

/// A way to start a song, with a short explanation.
fn start_card(ui: &mut Ui, icon: Icon, title: &str, detail: &str, width: f32) -> Response {
    let p = Palette::of(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(width, START_HEIGHT), Sense::click());
    response.widget_info(|| {
        let name = format!("{title}, {detail}");
        WidgetInfo::labeled(WidgetType::Button, response.enabled(), name)
    });
    design::sweep_radius(&response, f32::from(spacing::CARD_RADIUS));
    if ui.is_rect_visible(rect) {
        let edge = if response.has_focus() {
            Stroke::new(spacing::FOCUS, p.accent)
        } else if response.hovered() {
            Stroke::new(spacing::BORDER, p.accent)
        } else {
            Stroke::new(spacing::BORDER, p.outline)
        };
        let radius = spacing::CARD_RADIUS;
        ui.painter()
            .rect(rect, radius, p.card, edge, StrokeKind::Inside);
        let inner = rect.shrink(14.0);
        let center = inner.min + vec2(1.0, 1.0) * spacing::ICON_NAV / 2.0;
        icon.paint(ui.painter(), center, spacing::ICON_NAV, p.accent);
        let line = |bottom: f32| {
            let max = inner.max - vec2(0.0, bottom);
            Rect::from_min_max(eframe::egui::pos2(inner.left(), max.y - 18.0), max)
        };
        design::text_in(ui, line(18.0), Type::Button, title, p.text);
        design::text_in(ui, line(0.0), Type::Secondary, detail, p.secondary);
    }
    response
}

impl FretForge {
    pub(in crate::ui) fn home(&mut self, ui: &mut Ui) {
        self.songs
            .update(ui.ctx(), Workspace::Home, &self.preferences);
        let shown = self.continue_card(ui);

        ui.add_space(spacing::DEFAULT);
        ui.label(Type::Section.text("Start a song"));
        ui.add_space(spacing::SMALL);
        let starts = [
            (Action::New, Icon::New, "Write from scratch"),
            (Action::Import, Icon::Import, "Guitar Pro or MIDI"),
            (Action::FindSongs, Icon::Search, "Search for tabs"),
            (Action::Open, Icon::Open, "From this computer"),
        ];
        let columns = if ui.available_width() < 640.0 { 2 } else { 4 };
        for row in starts.chunks(columns) {
            let width = design::share(ui, columns);
            ui.horizontal(|ui| {
                for &(action, icon, detail) in row {
                    let card = start_card(ui, icon, action.label(), detail, width);
                    design::tooltips::show(&card, action.tooltip());
                    if card.clicked() {
                        self.command = Some(action);
                    }
                }
            });
        }

        ui.add_space(spacing::LARGE);
        ui.horizontal(|ui| {
            ui.label(Type::Section.text("Recent songs"));
            let all = design::action(ui, "Show all in Library", design::Action::Ghost);
            if all.clicked() {
                self.preferences.workspace = Workspace::Library;
            }
        });
        let recent: Vec<_> = self
            .preferences
            .recent_projects
            .iter()
            .filter(|path| Some(*path) != shown.as_ref())
            .take(RECENT)
            .cloned()
            .collect();
        if recent.is_empty() {
            let text = "Songs that you open or save appear here.";
            ui.label(Type::Body.text(text).color(Palette::of(ui).secondary));
        }
        for path in recent {
            let row = ui
                .push_id(&path, |ui| {
                    let icon = Some(Icon::Project);
                    self.songs.row(ui, &self.preferences, &path, false, icon)
                })
                .inner;
            if row.clicked() {
                self.open_recent = Some((path, None));
            }
        }

        ui.add_space(spacing::LARGE);
        ui.label(Type::Section.text("Practice piece"));
        let detail = "Original demo for seven-string guitar, six-string rhythm guitar and bass";
        let name = "Open Original Demo, Copper Switchyard";
        let demo = design::rich_row(ui, false, name, |ui, rect| {
            let mut text = rect.shrink2(vec2(spacing::MEDIUM, 0.0));
            let center = text.left_center() + vec2(spacing::ICON / 2.0, 0.0);
            Icon::Guitar.paint(
                ui.painter(),
                center,
                spacing::ICON,
                Palette::of(ui).secondary,
            );
            text.min.x += spacing::ICON + spacing::MEDIUM;
            design::two_lines(ui, text, "Copper Switchyard", detail);
        });
        if demo.clicked() {
            self.open_demo = true;
        }
    }

    /// The open song, or else the last one. Returns its file.
    fn continue_card(&mut self, ui: &mut Ui) -> Option<PathBuf> {
        let open = self.session.document.as_ref();
        let path = match open {
            Some(document) => document.path.clone(),
            // A song that cannot be opened now is only in the list below.
            None => {
                let recent = &self.preferences.recent_projects;
                let path = recent.iter().find(|path| !self.songs.broken(path));
                Some(path?.clone())
            }
        };
        let current = open.map(|document| Facts::of(&document.project));
        let is_open = current.is_some();
        let facts = current
            .as_ref()
            .or_else(|| self.songs.facts(path.as_deref()?));
        let title = facts
            .map(|facts| facts.title.clone())
            .filter(|title| !title.is_empty())
            .or_else(|| path.as_deref().map(|path| self.songs.title(path)))
            .unwrap_or_else(|| "Untitled song".into());
        let detail = facts.map(Facts::detail).unwrap_or_default();
        let chips = facts.map(Facts::chips).unwrap_or_default();

        let mut page = None;
        design::card(ui, |ui| {
            let p = Palette::of(ui);
            let narrow = ui.available_width() < 560.0;
            let buttons = 108.0;
            let gap = ui.spacing().item_spacing.x;
            let choose = |ui: &mut Ui, page: &mut Option<Workspace>| {
                for (label, kind, target) in [
                    ("Practice", design::Action::Primary, Workspace::Practice),
                    ("Compose", design::Action::Secondary, Workspace::Composer),
                ] {
                    if design::action_sized(ui, label, kind, buttons).clicked() {
                        *page = Some(target);
                    }
                }
            };
            let about = |ui: &mut Ui| {
                let label = if is_open { "Open now" } else { "Continue" };
                ui.label(Type::Secondary.text(label).color(p.secondary));
                ui.add(eframe::egui::Label::new(Type::Dialog.text(&title)).truncate());
                ui.label(Type::Body.text(&detail).color(p.secondary));
                ui.add_space(spacing::SMALL);
                ui.horizontal_wrapped(|ui| {
                    for chip in chips {
                        design::chip(ui, chip);
                    }
                });
            };
            if narrow {
                about(ui);
                ui.add_space(spacing::DEFAULT);
                ui.horizontal(|ui| choose(ui, &mut page));
            } else {
                ui.horizontal(|ui| {
                    let width = ui.available_width() - 2.0 * (buttons + gap);
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        about(ui);
                    });
                    choose(ui, &mut page);
                });
            }
        });
        if let Some(page) = page {
            if is_open {
                self.preferences.workspace = page;
            } else if let Some(path) = path.clone() {
                self.open_recent = Some((path, Some(page)));
            }
        }
        path
    }
}
