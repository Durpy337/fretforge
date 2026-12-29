//! The Library page: every remembered song with the details of the chosen one.

use std::path::{Path, PathBuf};

use eframe::egui::{self, ComboBox, Id, ScrollArea, Ui, vec2};

use super::{Order, Songs, State};
use crate::ui::{
    FretForge,
    design::{self, Icon, Palette, Type, spacing},
    preferences::{Preferences, Workspace},
    projects::{Action, recent_label},
};

/// Room for "11 months ago".
pub(super) const DATE_WIDTH: f32 = 104.0;

enum Command {
    Open(PathBuf),
    #[cfg(windows)]
    Reveal(PathBuf),
    Remove(PathBuf),
    Find,
}

impl Songs {
    /// The songs that contain every word of the search, in the chosen order.
    pub(super) fn listed(&self, prefs: &Preferences) -> Vec<PathBuf> {
        let query = self.query.to_lowercase();
        let words: Vec<_> = query.split_whitespace().collect();
        let mut list: Vec<_> = prefs
            .recent_projects
            .iter()
            .filter(|path| {
                let file = recent_label(path).to_lowercase();
                let facts = self.facts(path).map_or("", |facts| &facts.words);
                words
                    .iter()
                    .all(|word| file.contains(word) || facts.contains(word))
            })
            .cloned()
            .collect();
        // Songs without an artist come last.
        let artist = |path: &Path| {
            let facts = self.facts(path);
            let artist = facts.map_or_else(String::new, |facts| facts.artist.to_lowercase());
            (artist.is_empty(), artist)
        };
        match prefs.song_order {
            Order::LastOpened => {}
            Order::Title => list.sort_by_cached_key(|path| self.title(path).to_lowercase()),
            Order::Artist => {
                list.sort_by_cached_key(|path| (artist(path), self.title(path).to_lowercase()));
            }
        }
        list
    }

    fn controls(&mut self, ui: &mut Ui, order: &mut Order, narrow: bool) -> Option<Command> {
        let mut command = None;
        let gap = ui.spacing().item_spacing.x;
        let (sort, find) = (168.0, 150.0);
        let field = |this: &mut Self, ui: &mut Ui, width: f32| {
            let edit = ui.add(
                design::search(&mut this.query, "Search your songs")
                    .id(Id::new("library_query"))
                    .char_limit(250)
                    .margin(egui::Margin::symmetric(10, 4))
                    .min_size(vec2(0.0, spacing::CONTROL))
                    // The width leaves out the margins.
                    .desired_width((width - 22.0).max(80.0)),
            );
            let text = this.query.clone();
            edit.widget_info(|| {
                let kind = egui::WidgetType::TextEdit;
                let mut info = egui::WidgetInfo::labeled(kind, edit.enabled(), "Search your songs");
                info.current_text_value = Some(text.clone());
                info
            });
            if edit.changed() {
                this.reset_scroll = true;
            }
        };
        if narrow {
            let width = ui.available_width();
            field(self, ui, width);
        }
        ui.horizontal(|ui| {
            if !narrow {
                let width = ui.available_width() - sort - find - 2.0 * gap;
                field(self, ui, width);
            }
            let previous = *order;
            let sorted = format!("Sort: {}", order.label().to_lowercase());
            let combo = ComboBox::from_id_salt("library_order")
                .selected_text(&sorted)
                .width(sort)
                .show_ui(ui, |ui| {
                    for option in Order::ALL {
                        design::option(ui, order, option, option.label());
                    }
                })
                .response;
            combo.widget_info(|| {
                let kind = egui::WidgetType::ComboBox;
                egui::WidgetInfo::labeled(kind, combo.enabled(), &sorted)
            });
            if *order != previous {
                self.reset_scroll = true;
            }
            let label = Action::FindSongs.label();
            let button = design::action_sized(ui, label, design::Action::Secondary, find);
            design::tooltips::show(&button, Action::FindSongs.tooltip());
            if button.clicked() {
                command = Some(Command::Find);
            }
        });
        command
    }

    fn list(
        &mut self,
        ui: &mut Ui,
        prefs: &Preferences,
        list: &[PathBuf],
        height: f32,
    ) -> Option<Command> {
        let mut command = None;
        let mut focus = self.focus_row.take();
        let reset = std::mem::take(&mut self.reset_scroll);
        let picked = design::rows(
            ui,
            "library_rows",
            height,
            list.len(),
            &mut focus,
            reset,
            |ui, index| {
                let path = &list[index];
                let selected = self.selected.as_ref() == Some(path);
                let row = ui
                    .push_id(path, |ui| self.row(ui, prefs, path, selected, None))
                    .inner;
                if row.double_clicked() {
                    command = Some(Command::Open(path.clone()));
                }
                row
            },
        );
        self.focus_row = focus;
        if let Some(index) = picked {
            self.selected = Some(list[index].clone());
        }
        command
    }

    /// Title and details on the left, and when it was last opened on the right.
    pub(super) fn row(
        &self,
        ui: &mut Ui,
        prefs: &Preferences,
        path: &Path,
        selected: bool,
        icon: Option<Icon>,
    ) -> egui::Response {
        let (title, detail, opened) = (self.title(path), self.detail(path), prefs.opened(path));
        let broken = self.broken(path);
        let mut name = title.clone();
        for more in [&detail, &opened]
            .into_iter()
            .filter(|text| !text.is_empty())
        {
            name.push_str(", ");
            name.push_str(more);
        }
        let response = design::rich_row(ui, selected, &name, |ui, rect| {
            let p = Palette::of(ui);
            let mut text = rect.shrink2(vec2(spacing::MEDIUM, 0.0));
            if let Some(icon) = icon {
                let center = text.left_center() + vec2(spacing::ICON / 2.0, 0.0);
                icon.paint(ui.painter(), center, spacing::ICON, p.secondary);
                text.min.x += spacing::ICON + spacing::MEDIUM;
            }
            let mut date = text;
            date.min.x = date.max.x - DATE_WIDTH;
            text.max.x = date.min.x - spacing::DEFAULT;
            design::two_lines(ui, text, &title, &detail);
            if broken {
                let center = date.right_center() - vec2(spacing::ICON / 2.0, 0.0);
                Icon::Warning.paint(ui.painter(), center, spacing::ICON, p.warning);
            } else {
                ui.painter().text(
                    date.right_center(),
                    egui::Align2::RIGHT_CENTER,
                    &opened,
                    Type::Secondary.font(),
                    p.secondary,
                );
            }
        });
        design::tooltips::show(&response, path.display().to_string());
        response
    }

    fn details(&self, ui: &mut Ui, path: &Path) -> Option<Command> {
        let mut command = None;
        let p = Palette::of(ui);
        let quiet = |ui: &mut Ui, text: &str| {
            ui.label(Type::Secondary.text(text).color(p.secondary));
        };
        ui.label(Type::Section.text(self.title(path)));
        let facts = self.facts(path);
        if let Some(facts) = facts {
            let by = [&facts.artist, &facts.album]
                .into_iter()
                .filter(|text| !text.is_empty())
                .cloned()
                .collect::<Vec<_>>()
                .join(" · ");
            if !by.is_empty() {
                ui.label(Type::Body.text(by).color(p.secondary));
            }
            ui.add_space(spacing::SMALL);
            ui.horizontal_wrapped(|ui| {
                for chip in facts.chips() {
                    design::chip(ui, chip);
                }
            });
        }
        match self.entries.get(path).map(|entry| &entry.state) {
            Some(State::Missing) => {
                ui.label(
                    "The file is not where it was. Put it back, or open it from its new place.",
                );
            }
            Some(State::Unreadable(error)) => {
                ui.label(error);
            }
            _ => {}
        }
        ui.add_space(spacing::DEFAULT);
        let width = ui.available_width();
        if !self.broken(path)
            && design::action_sized(ui, "Open song", design::Action::Primary, width).clicked()
        {
            command = Some(Command::Open(path.to_owned()));
        }
        if let Some(facts) = facts {
            if !facts.description.is_empty() {
                ui.add_space(spacing::DEFAULT);
                ui.label(Type::Body.text(&facts.description));
            }
            ui.add_space(spacing::DEFAULT);
            ui.label(Type::Button.text("Tracks"));
            if facts.parts.is_empty() {
                quiet(ui, "No instrument tracks");
            }
            for part in &facts.parts {
                ui.label(Type::Body.text(&part.name));
                if let Some(tuning) = &part.tuning {
                    quiet(ui, tuning);
                }
            }
            if facts.recordings > 0 {
                ui.add_space(spacing::DEFAULT);
                quiet(ui, &design::count(facts.recordings, "associated recording"));
            }
            if !facts.contributors.is_empty() {
                ui.add_space(spacing::DEFAULT);
                ui.label(Type::Button.text("Contributors"));
                for (role, name) in &facts.contributors {
                    quiet(ui, &format!("{role} · {name}"));
                }
            }
        }
        ui.add_space(spacing::DEFAULT);
        ui.label(Type::Button.text("File"));
        quiet(ui, &path.display().to_string());
        ui.add_space(spacing::SMALL);
        // Side by side where both labels fit, otherwise one below the other.
        let stacked = ui.available_width() < 270.0;
        let width = if stacked { width } else { 0.0 };
        let mut buttons = |ui: &mut Ui| {
            let quiet = design::Action::Secondary;
            #[cfg(windows)]
            if !self.missing(path)
                && design::action_sized(ui, "Show in folder", quiet, width).clicked()
            {
                command = Some(Command::Reveal(path.to_owned()));
            }
            if design::action_sized(ui, "Remove from list", quiet, width)
                .on_hover_text("Your file stays where it is.")
                .clicked()
            {
                command = Some(Command::Remove(path.to_owned()));
            }
        };
        if stacked {
            buttons(ui);
        } else {
            ui.horizontal(buttons);
        }
        command
    }
}

impl FretForge {
    pub(in crate::ui) fn library(&mut self, ui: &mut Ui) {
        let prefs = &mut self.preferences;
        self.songs.update(ui.ctx(), Workspace::Library, prefs);
        let narrow = ui.available_width() < 640.0;
        let mut command = self.songs.controls(ui, &mut prefs.song_order, narrow);
        ui.add_space(spacing::DEFAULT);

        let list = self.songs.listed(prefs);
        if list.is_empty() {
            let text = if prefs.recent_projects.is_empty() {
                "No songs yet. Songs that you open or save appear here."
            } else {
                "No song matches your search."
            };
            ui.label(Type::Body.text(text).color(Palette::of(ui).secondary));
        } else {
            let shown = self.songs.selected.as_ref();
            if shown.is_none_or(|path| !list.contains(path)) {
                self.songs.selected = Some(list[0].clone());
            }
            let size = ui.available_size();
            let gap = spacing::LARGE;
            let (left, right) = if narrow {
                // The details keep room for their button, and the list for one song.
                let top = (size.y - gap - 212.0)
                    .min((size.y - gap) * 0.5)
                    .max(design::ROW_HEIGHT);
                (vec2(size.x, top), vec2(size.x, size.y - gap - top))
            } else {
                let width = ((size.x - gap) * 0.6).floor();
                (vec2(width, size.y), vec2(size.x - gap - width, size.y))
            };
            let origin = ui.cursor().min;
            let place = |min: egui::Pos2, size: egui::Vec2| {
                let rect = egui::Rect::from_min_size(min, size.max(vec2(1.0, 1.0)));
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min))
            };
            let picked = ui
                .scope_builder(place(origin, left), |ui| {
                    self.songs.list(ui, prefs, &list, left.y)
                })
                .inner;
            command = command.or(picked);
            let corner = if narrow {
                origin + vec2(0.0, left.y + gap)
            } else {
                origin + vec2(left.x + gap, 0.0)
            };
            let panel = ui
                .scope_builder(place(corner, right), |ui| self.panel(ui, right.y))
                .inner;
            command = command.or(panel);
        }

        match command {
            Some(Command::Open(path)) => self.open_recent = Some((path, None)),
            #[cfg(windows)]
            Some(Command::Reveal(path)) => {
                if let Err(error) = crate::ui::project_tabs::reveal(&path) {
                    self.notice = format!("Could not open File Explorer: {error}");
                }
            }
            Some(Command::Remove(path)) => {
                self.notice = format!(
                    "Removed {} from the list. Its file is still on this computer.",
                    self.songs.title(&path)
                );
                self.preferences.forget(&path);
                self.songs.selected = None;
            }
            Some(Command::Find) => self.command = Some(Action::FindSongs),
            None => {}
        }
    }

    fn panel(&self, ui: &mut Ui, height: f32) -> Option<Command> {
        let path = self.songs.selected.as_ref()?;
        let p = Palette::of(ui);
        egui::Frame::new()
            .fill(p.card)
            .stroke(egui::Stroke::new(spacing::BORDER, p.subtle_divider))
            .corner_radius(spacing::CARD_RADIUS)
            .inner_margin(spacing::LARGE)
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt(("library_details", path))
                    .max_height((height - 2.0 * spacing::LARGE - 2.0).max(1.0))
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.songs.details(ui, path))
                    .inner
            })
            .inner
    }
}
