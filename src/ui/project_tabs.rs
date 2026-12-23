//! One egui tab per runtime project. Dragging changes only the roster order.
use eframe::egui::{
    self, Align, Color32, CornerRadius, PointerButton, Rect, RichText, Sense, Stroke, TextStyle,
    TextWrapMode, Ui, WidgetInfo, WidgetText, WidgetType, pos2, vec2,
};

use super::{
    FretForge,
    preferences::Theme,
    projects::{Action, Document},
    sessions::SessionId,
};

#[derive(Default)]
pub(super) struct Tabs {
    revealed: Option<SessionId>,
    viewport_width: Option<f32>,
    dragging: Option<SessionId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabCommand {
    Activate(SessionId),
    Close(SessionId),
    CloseOthers(SessionId),
    CloseRight(SessionId),
    CloseAll,
    Save(SessionId, bool),
    CopyPath(SessionId),
    #[cfg(windows)]
    RevealFile(SessionId),
    Move(SessionId, usize),
    New,
}

impl FretForge {
    pub(super) fn project_header(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let mut tabs = std::mem::take(&mut self.project_tabs);
        let mut command = None;
        let available = self.project_commands_available();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(RichText::new("FretForge").strong().size(20.0));
            ui.add_enabled_ui(available, |ui| {
                ui.menu_button("File", |ui| {
                    for action in Action::TOOLBAR {
                        if ui
                            .button(action.label())
                            .on_hover_text(action.tooltip())
                            .clicked()
                        {
                            self.command = Some(action);
                            ui.close();
                        }
                    }
                });
            });
            ui.separator();
            ui.add_enabled_ui(available, |ui| {
                command = tabs.show(
                    ui,
                    self.open_sessions(),
                    self.session.id,
                    self.preferences.theme,
                );
            });
        });
        self.project_tabs = tabs;
        if let Some(command) = command {
            self.run_tab_command(command, ui.ctx(), frame);
            ui.ctx().request_repaint();
        }
    }

    fn run_tab_command(&mut self, command: TabCommand, ctx: &egui::Context, frame: &eframe::Frame) {
        match command {
            TabCommand::Activate(id) => {
                self.project_tabs.revealed = None;
                self.activate_session(id);
            }
            TabCommand::Close(id) => self.request_close_session(id, ctx),
            TabCommand::CloseOthers(id) => {
                let ids = self
                    .tab_order()
                    .iter()
                    .copied()
                    .filter(|&other| other != id)
                    .collect();
                self.request_close_tabs(ids, ctx);
            }
            TabCommand::CloseRight(id) => {
                let ids = self
                    .tab_order()
                    .iter()
                    .copied()
                    .skip_while(|&other| other != id)
                    .skip(1)
                    .collect();
                self.request_close_tabs(ids, ctx);
            }
            TabCommand::CloseAll => self.request_close_tabs(self.tab_order().to_vec(), ctx),
            TabCommand::Save(id, save_as) => {
                self.save_project(Some(id), save_as, frame);
            }
            TabCommand::CopyPath(id) => {
                if let Some(path) = self
                    .session(id)
                    .and_then(|s| s.document.as_ref())
                    .and_then(|d| d.path.as_ref())
                {
                    ctx.copy_text(path.display().to_string());
                }
            }
            #[cfg(windows)]
            TabCommand::RevealFile(id) => {
                if let Some(path) = self
                    .session(id)
                    .and_then(|s| s.document.as_ref())
                    .and_then(|d| d.path.as_ref())
                {
                    let mut select = std::ffi::OsString::from("/select,");
                    select.push(path);
                    if let Err(error) = std::process::Command::new("explorer.exe")
                        .arg(select)
                        .spawn()
                    {
                        self.notice = format!("Could not open File Explorer: {error}");
                    }
                }
            }
            TabCommand::Move(id, boundary) => self.reorder_tab(id, boundary),
            TabCommand::New => self.command = Some(Action::New),
        }
    }
}

const TAB_HEIGHT: f32 = 34.0;
const GAP: f32 = 3.0;
const ADD_WIDTH: f32 = 30.0;
const LIST_WIDTH: f32 = 86.0;

fn tab_width(title: &str) -> f32 {
    (80.0 + title.chars().take(24).count() as f32 * 8.0).clamp(138.0, 228.0)
}

fn strip_width(widths: &[f32]) -> f32 {
    widths.iter().sum::<f32>() + GAP * widths.len().saturating_sub(1) as f32
}

impl Tabs {
    pub(super) fn cancel_drag(&mut self) {
        self.dragging = None;
    }

    fn show<'a>(
        &mut self,
        ui: &mut Ui,
        docs: impl Iterator<Item = (SessionId, &'a Document)>,
        active: Option<SessionId>,
        theme: Theme,
    ) -> Option<TabCommand> {
        let docs: Vec<_> = docs.collect();
        let names = tab_names(&docs);
        let widths: Vec<_> = docs
            .iter()
            .map(|(id, _)| tab_width(&names[id].full()))
            .collect();
        let width = strip_width(&widths);
        let room = (ui.available_width() - ADD_WIDTH - 6.0).max(0.0);
        let overflow = width > room;
        let limit = if overflow {
            (room - LIST_WIDTH - 6.0).max(24.0)
        } else {
            width
        };
        let reveal = self.revealed != active || (overflow && self.viewport_width != Some(limit));
        self.revealed = active;
        self.viewport_width = Some(limit);
        let cancel = !ui.is_enabled()
            || ui.input(|i| !i.focused)
            || (self.dragging.is_some()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)));
        if cancel && self.dragging.take().is_some() {
            ui.ctx().stop_dragging();
        }
        let mut command = None;
        ui.horizontal(|ui| {
            if !docs.is_empty() {
                egui::ScrollArea::horizontal()
                    .id_salt("project_tab_scroll")
                    .max_width(limit)
                    .animated(false)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .scroll_source(egui::scroll_area::ScrollSource {
                        drag: false,
                        ..Default::default()
                    })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = GAP;
                            let mut centers = Vec::with_capacity(docs.len());
                            let mut strip = Rect::NOTHING;
                            let mut released = false;
                            for (index, (&(id, doc), &width)) in
                                docs.iter().zip(&widths).enumerate()
                            {
                                let (rect, response, action) = show_tab(
                                    ui,
                                    id,
                                    doc,
                                    width,
                                    active == Some(id),
                                    theme,
                                    (index, docs.len(), names[&id]),
                                );
                                strip = strip.union(rect);
                                centers.push(rect.center().x);
                                if reveal && active == Some(id) && overflow {
                                    response.scroll_to_me(Some(Align::Center));
                                }
                                if response.drag_started_by(PointerButton::Primary) && !cancel {
                                    self.dragging = Some(id);
                                }
                                released |= self.dragging == Some(id)
                                    && response.drag_stopped_by(PointerButton::Primary);
                                if let Some(action) = action {
                                    command = Some(action);
                                }
                            }
                            if let Some(id) = self.dragging {
                                let clip = ui.clip_rect().intersect(strip.expand2(vec2(1.0, 1.0)));
                                if let Some(mouse) = ui.input(|i| i.pointer.interact_pos())
                                    && clip.expand(10.0).contains(mouse)
                                {
                                    let boundary = centers.partition_point(|&x| x < mouse.x);
                                    let edge = match boundary {
                                        0 => strip.left(),
                                        n if n == centers.len() => strip.right(),
                                        n => {
                                            (centers[n - 1] + widths[n - 1] / 2.0 + centers[n]
                                                - widths[n] / 2.0)
                                                / 2.0
                                        }
                                    };
                                    ui.painter().line_segment(
                                        [
                                            pos2(edge, strip.top() + 3.0),
                                            pos2(edge, strip.bottom() - 3.0),
                                        ],
                                        Stroke::new(3.0_f32, tab_colors(theme).accent),
                                    );
                                    if released {
                                        command = Some(TabCommand::Move(id, boundary));
                                    } else if overflow {
                                        let delta = if mouse.x > clip.right() - 16.0 {
                                            -12.0
                                        } else if mouse.x < clip.left() + 16.0 {
                                            12.0
                                        } else {
                                            0.0
                                        };
                                        if delta != 0.0 {
                                            ui.scroll_with_delta(vec2(delta, 0.0));
                                            ui.ctx().request_repaint();
                                        }
                                    }
                                }
                                if released || !ui.input(|i| i.pointer.primary_down()) {
                                    self.dragging = None;
                                }
                            }
                        });
                    });
            }
            let add = ui.add_sized([ADD_WIDTH, 28.0], egui::Button::new("+"));
            add.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), "New project tab")
            });
            if add.on_hover_text("New Song (Ctrl+T)").clicked() {
                command = Some(TabCommand::New);
            }
            if overflow {
                ui.menu_button(format!("Tabs · {}", docs.len()), |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(360.0)
                        .show(ui, |ui| {
                            ui.set_max_width(340.0);
                            for (index, &(id, doc)) in docs.iter().enumerate() {
                                let label = format!(
                                    "{}  {}{}",
                                    index + 1,
                                    names[&id].full(),
                                    if doc.dirty() { "  •" } else { "" }
                                );
                                let item = ui.add(
                                    egui::Button::selectable(active == Some(id), label).truncate(),
                                );
                                item.widget_info(|| {
                                    WidgetInfo::selected(
                                        WidgetType::SelectableLabel,
                                        ui.is_enabled(),
                                        active == Some(id),
                                        accessible_title(doc, index, names[&id]),
                                    )
                                });
                                if item
                                    .on_hover_text(details(doc, index, names[&id]))
                                    .clicked()
                                {
                                    command = Some(TabCommand::Activate(id));
                                    ui.close();
                                }
                            }
                        });
                });
            }
        });
        command
    }
}

struct TabColors {
    accent: Color32,
    active: Color32,
    inactive: Color32,
    hover: Color32,
    title: Color32,
    muted: Color32,
    divider: Color32,
}

fn tab_colors(theme: Theme) -> TabColors {
    match theme {
        Theme::Dark => TabColors {
            accent: Color32::from_rgb(186, 157, 255),
            active: Color32::from_rgb(48, 43, 62),
            inactive: Color32::from_rgb(30, 34, 37),
            hover: Color32::from_rgb(57, 54, 68),
            title: Color32::from_rgb(252, 248, 255),
            muted: Color32::from_rgb(200, 200, 213),
            divider: Color32::from_rgb(65, 68, 77),
        },
        Theme::Light => TabColors {
            accent: Color32::from_rgb(106, 63, 187),
            active: Color32::from_rgb(240, 232, 255),
            inactive: Color32::from_rgb(233, 238, 235),
            hover: Color32::from_rgb(230, 219, 246),
            title: Color32::from_rgb(38, 24, 61),
            muted: Color32::from_rgb(67, 70, 78),
            divider: Color32::from_rgb(180, 184, 187),
        },
    }
}

fn title(doc: &Document) -> &str {
    if doc.project.song.title.trim().is_empty() {
        "Untitled"
    } else {
        &doc.project.song.title
    }
}

#[derive(Clone, Copy)]
struct TabName<'a> {
    base: &'a str,
    suffix: Option<usize>,
}

impl TabName<'_> {
    fn full(&self) -> std::borrow::Cow<'_, str> {
        match self.suffix {
            Some(number) => format!("{} ({number})", self.base).into(),
            None => self.base.into(),
        }
    }
}

// Assign labels in opening order, independent of selection and drag order.
// Reserve every authored title, including literal titles like "Demo (2)".
fn tab_names<'a>(
    docs: &[(SessionId, &'a Document)],
) -> std::collections::BTreeMap<SessionId, TabName<'a>> {
    let mut opening = docs.to_vec();
    opening.sort_unstable_by_key(|&(id, _)| id);
    let reserved: std::collections::HashSet<_> =
        opening.iter().map(|(_, doc)| title(doc)).collect();
    let mut next = std::collections::HashMap::new();
    opening
        .into_iter()
        .map(|(id, doc)| {
            let base = title(doc);
            let number = next.entry(base).or_insert(1);
            let suffix = if *number == 1 {
                *number += 1;
                None
            } else {
                while reserved.contains(format!("{base} ({number})").as_str()) {
                    *number += 1;
                }
                let suffix = *number;
                *number += 1;
                Some(suffix)
            };
            (id, TabName { base, suffix })
        })
        .collect()
}

impl FretForge {
    pub(super) fn tab_display_name(&self, id: SessionId) -> Option<String> {
        let docs: Vec<_> = self.open_sessions().collect();
        Some(tab_names(&docs).get(&id)?.full().into_owned())
    }
}

fn accessible_title(doc: &Document, index: usize, name: TabName<'_>) -> String {
    let dirty = if doc.dirty() { ", unsaved changes" } else { "" };
    format!("Tab {}: {}{dirty}", index + 1, name.full())
}

fn details(doc: &Document, index: usize, name: TabName<'_>) -> String {
    let mut tooltip = format!("Tab {} - {}", index + 1, name.full());
    if !doc.project.song.artist.is_empty() {
        tooltip.push_str(&format!("\n{}", doc.project.song.artist));
    }
    if let Some(path) = &doc.path {
        tooltip.push_str(&format!(
            "\n{}\n{}",
            super::projects::recent_label(path),
            path.display()
        ));
    } else if let Some(source) = doc.import_source {
        tooltip.push_str(&format!("\nImported from {source}"));
    }
    tooltip.push_str(if doc.dirty() {
        "\nUnsaved changes"
    } else if doc.path.is_none() {
        "\nBuilt-in demo"
    } else {
        "\nSaved"
    });
    tooltip
}

fn show_tab(
    ui: &mut Ui,
    id: SessionId,
    doc: &Document,
    width: f32,
    active: bool,
    theme: Theme,
    position: (usize, usize, TabName<'_>),
) -> (Rect, egui::Response, Option<TabCommand>) {
    let (index, count, name) = position;
    let (_, rect) = ui.allocate_space(vec2(width, TAB_HEIGHT));
    let close_rect = Rect::from_min_max(pos2(rect.right() - 30.0, rect.top()), rect.right_bottom());
    let body = Rect::from_min_max(rect.min, pos2(close_rect.left(), rect.bottom()));
    let response = ui.interact(
        body,
        ui.id().with(("project_tab", id)),
        Sense::click_and_drag(),
    );
    // A scrolled edge can expose the close glyph without any visible title.
    // Only render and register the action when there is enough identifying text.
    let close = (ui.clip_rect().contains_rect(close_rect)
        && ui.clip_rect().intersect(body).width() >= 48.0)
        .then(|| {
            ui.interact(
                close_rect,
                ui.id().with(("project_tab_close", id)),
                Sense::click(),
            )
        });
    response.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::SelectableLabel,
            ui.is_enabled(),
            active,
            accessible_title(doc, index, name),
        )
    });
    if let Some(close) = &close {
        close.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                ui.is_enabled(),
                format!("Close tab {}: {}", index + 1, name.full()),
            )
        });
    }
    let colors = tab_colors(theme);
    if ui.is_rect_visible(rect) {
        let bg = if response.hovered() || close.as_ref().is_some_and(egui::Response::hovered) {
            colors.hover
        } else if active {
            colors.active
        } else {
            colors.inactive
        };
        let fg = if active { colors.title } else { colors.muted };
        let paint = ui.painter().with_clip_rect(rect);
        let corners = CornerRadius {
            nw: 7,
            ne: 7,
            sw: 0,
            se: 0,
        };
        paint.rect_filled(rect, corners, bg);
        if active {
            paint.line_segment(
                [
                    rect.left_top() + vec2(7.0, 1.0),
                    rect.right_top() + vec2(-7.0, 1.0),
                ],
                Stroke::new(2.0_f32, colors.accent),
            );
        } else {
            paint.line_segment(
                [
                    rect.right_top() + vec2(-0.5, 7.0),
                    rect.right_bottom() - vec2(0.5, 4.0),
                ],
                Stroke::new(1.0_f32, colors.divider),
            );
        }
        let icon = pos2(rect.left() + 13.0, rect.center().y);
        let music = Stroke::new(1.3_f32, if active { colors.accent } else { fg });
        paint.circle_filled(icon + vec2(-2.0, 4.0), 2.4, music.color);
        paint.line_segment([icon + vec2(0.0, 4.0), icon + vec2(0.0, -6.0)], music);
        paint.line_segment([icon + vec2(0.0, -6.0), icon + vec2(5.0, -4.0)], music);
        let right = close_rect.left() - if doc.dirty() { 16.0 } else { 3.0 };
        let origin = rect.left() + 26.0;
        let suffix = name.suffix.map(|number| {
            WidgetText::from(format!(" ({number})")).into_galley(
                ui,
                Some(TextWrapMode::Extend),
                f32::INFINITY,
                TextStyle::Button,
            )
        });
        let suffix_width = suffix.as_ref().map_or(0.0, |text| text.size().x);
        let galley = WidgetText::from(name.base).into_galley(
            ui,
            Some(TextWrapMode::Truncate),
            (right - origin - suffix_width).max(1.0),
            TextStyle::Button,
        );
        let suffix_x = origin + galley.size().x;
        paint.galley(
            pos2(origin, rect.center().y - galley.size().y / 2.0),
            galley,
            fg,
        );
        if let Some(suffix) = suffix {
            let y = rect.center().y - suffix.size().y / 2.0;
            paint.galley(pos2(suffix_x, y), suffix, fg);
        }
        if doc.dirty() {
            paint.circle_filled(
                pos2(close_rect.left() - 7.0, rect.center().y),
                3.2,
                colors.accent,
            );
        }
        if let Some(close) = &close {
            let close_center = close_rect.center();
            if close.hovered() || close.has_focus() {
                paint.circle_filled(close_center, 10.0, colors.divider);
            }
            for diagonal in [-1.0, 1.0] {
                let delta = vec2(3.5, 3.5 * diagonal);
                paint.line_segment(
                    [close_center - delta, close_center + delta],
                    Stroke::new(1.4_f32, fg),
                );
            }
        }
        if response.has_focus() {
            paint.rect_stroke(
                body.shrink(2.0),
                corners,
                Stroke::new(1.0_f32, colors.accent),
                egui::StrokeKind::Inside,
            );
        }
    }
    let mut command = if close
        .as_ref()
        .is_some_and(|close| close.clicked() || close.clicked_by(PointerButton::Middle))
        || (ui.clip_rect().intersect(body).width() >= 48.0
            && response.clicked_by(PointerButton::Middle))
    {
        Some(TabCommand::Close(id))
    } else if response.clicked() {
        Some(TabCommand::Activate(id))
    } else {
        None
    };
    if let Some(close) = close {
        close.on_hover_text("Close project tab (Ctrl+W closes the active tab)");
    }
    response.context_menu(|ui| {
        ui.add(egui::Label::new(RichText::new(name.full()).strong()).truncate())
            .on_hover_text(name.full());
        ui.separator();
        for (label, enabled, action) in [
            ("Save", true, TabCommand::Save(id, false)),
            ("Save As", true, TabCommand::Save(id, true)),
            ("Close", true, TabCommand::Close(id)),
            ("Close Other Tabs", count > 1, TabCommand::CloseOthers(id)),
            (
                "Close Tabs to the Right",
                index + 1 < count,
                TabCommand::CloseRight(id),
            ),
            ("Close All Tabs", true, TabCommand::CloseAll),
            (
                "Copy File Path",
                doc.path.is_some(),
                TabCommand::CopyPath(id),
            ),
            #[cfg(windows)]
            (
                "Show in File Explorer",
                doc.path.is_some(),
                TabCommand::RevealFile(id),
            ),
        ] {
            if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                command = Some(action);
                ui.close();
            }
        }
    });
    let response = response.on_hover_text(details(doc, index, name));
    (rect, response, command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fretforge::{music::Song, project::Project};

    #[test]
    fn duplicate_labels_follow_opening_order_and_reserve_authored_suffixes() {
        let mut app = FretForge::default();
        let title = "L'été d'Álvaro — Δοκιμή";
        let mut add = |title: &str| {
            let mut song = Song::blank();
            song.title = title.into();
            app.insert_session(Document::new(Project::new(song)))
        };
        let first = add(title);
        let second = add(title);
        let literal = add(&format!("{title} (2)"));
        app.activate_session(second);
        app.reorder_tab(second, 0);
        assert_eq!(app.tab_display_name(first).as_deref(), Some(title));
        assert_eq!(
            app.tab_display_name(second).unwrap(),
            format!("{title} (3)")
        );
        assert_eq!(
            app.tab_display_name(literal).unwrap(),
            format!("{title} (2)")
        );
        assert_eq!(app.project().unwrap().song.title, title);
        let doc = app.session(second).unwrap().document.as_ref().unwrap();
        let mut safe = Document::new(doc.project.clone());
        safe.import_source = Some("Direct Music File URL");
        safe.project.song.attribution.source = "https://example.com/a?token=private".into();
        let tooltip = details(
            &safe,
            0,
            TabName {
                base: title,
                suffix: Some(3),
            },
        );
        assert!(tooltip.contains("Imported from Direct Music File URL"));
        assert!(!tooltip.contains("token"));
    }

    #[test]
    fn long_and_duplicate_titles_fit_a_single_overflow_strip() {
        let long = "A very long original song title that cannot fit in a small tab";
        assert_eq!(tab_width(long), 228.0);
        assert!(tab_width("A") >= 138.0);
        for count in [1, 2, 5, 10, 20] {
            let extent = strip_width(&vec![tab_width(long); count]);
            assert_eq!(extent, 228.0 * count as f32 + GAP * (count - 1) as f32);
        }
        let mut song = Song::blank();
        song.title = long.into();
        let document = Document::new(Project::new(song));
        let name = TabName {
            base: long,
            suffix: None,
        };
        assert!(accessible_title(&document, 0, name).contains("unsaved changes"));
        assert_ne!(details(&document, 0, name), details(&document, 1, name));
    }

    #[test]
    fn middle_click_and_close_button_target_without_activating() {
        let mut app = FretForge::default();
        let id = app.insert_session(Document::new(Project::new(Song::blank())));
        let doc = app.session(id).unwrap().document.as_ref().unwrap();
        for (button, close_button, expected) in [
            (PointerButton::Middle, false, TabCommand::Close(id)),
            (PointerButton::Primary, true, TabCommand::Close(id)),
            (PointerButton::Primary, false, TabCommand::Activate(id)),
        ] {
            let ctx = egui::Context::default();
            let mut rect = Rect::NOTHING;
            let mut command = None;
            let mut frame = |events| {
                let _ = ctx.run(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let (r, _, action) = show_tab(
                                ui,
                                id,
                                doc,
                                160.0,
                                false,
                                Theme::Dark,
                                (
                                    0,
                                    1,
                                    TabName {
                                        base: title(doc),
                                        suffix: None,
                                    },
                                ),
                            );
                            rect = r;
                            command = action;
                        });
                    },
                );
                (rect, command)
            };
            let rect = frame(vec![]).0;
            let pos = if close_button {
                pos2(rect.right() - 15.0, rect.center().y)
            } else {
                rect.center()
            };
            let change = |pressed| egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(vec![egui::Event::PointerMoved(pos)]);
            assert!(frame(vec![change(true)]).1.is_none());
            assert_eq!(frame(vec![change(false)]).1, Some(expected));
        }
    }
}
