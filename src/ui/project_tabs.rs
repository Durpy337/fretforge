//! One egui tab per runtime project. Dragging changes only the roster order.
use eframe::egui::{
    self, Align, PointerButton, Rect, RichText, Sense, Stroke, TextStyle, TextWrapMode, Ui,
    WidgetInfo, WidgetText, WidgetType, pos2, vec2,
};

use super::{
    FretForge,
    design::{self, Icon, Palette, Type, spacing},
    preferences::Theme,
    projects::{Action, Document},
    sessions::SessionId,
    video,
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
    pub(super) fn tab_strip(&mut self, ui: &mut Ui, frame: &eframe::Frame, height: f32) -> f32 {
        let mut tabs = std::mem::take(&mut self.project_tabs);
        let available = self.project_commands_available();
        let (command, end) = ui
            .add_enabled_ui(available, |ui| {
                tabs.show(
                    ui,
                    self.open_sessions(),
                    self.session.id,
                    self.preferences.theme,
                    height,
                    &self.session.video,
                )
            })
            .inner;
        self.project_tabs = tabs;
        if let Some(command) = command {
            self.run_tab_command(command, ui.ctx(), frame);
            ui.ctx().request_repaint();
        }
        end
    }

    fn run_tab_command(&mut self, command: TabCommand, ctx: &egui::Context, frame: &eframe::Frame) {
        match command {
            TabCommand::Activate(id) => {
                self.project_tabs.revealed = None;
                self.activate_session(id);
            }
            TabCommand::Close(id) => self.request_close_session(id, ctx),
            TabCommand::CloseOthers(id) => self.request_close_others(id, ctx),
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

const GAP: f32 = 3.0;
const ADD_WIDTH: f32 = 30.0;
const LIST_WIDTH: f32 = 34.0;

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
        height: f32,
        video: &video::Panel,
    ) -> (Option<TabCommand>, f32) {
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
        let row = ui.horizontal_centered(|ui| {
            ui.set_height(height);
            ui.spacing_mut().item_spacing.x = 6.0;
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
                                    vec2(width, height),
                                    active == Some(id),
                                    theme,
                                    (index, names[&id]),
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
                                if let Some(action) = tab_context(
                                    &response,
                                    video,
                                    id,
                                    doc,
                                    index,
                                    docs.len(),
                                    names[&id],
                                ) {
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
                                        Stroke::new(3.0_f32, Palette::for_theme(theme).accent),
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
            let paint = ui.painter().clone();
            let add = design::chrome_button(
                ui,
                "New project tab",
                vec2(ADD_WIDTH, 30.0),
                None,
                |r, ink| {
                    Icon::Plus.paint(&paint, r.rect.center(), spacing::ICON, ink);
                },
            );
            design::tooltips::show(&add, "New Song (Ctrl+T)");
            if add.clicked() {
                command = Some(TabCommand::New);
            }
            if overflow {
                let label = format!("Project tabs ({})", docs.len());
                let list =
                    design::chrome_button(ui, &label, vec2(LIST_WIDTH, 30.0), None, |r, ink| {
                        Icon::More.paint(&paint, r.rect.center(), spacing::ICON, ink);
                    });
                design::tooltips::show(&list, label);
                let (popup, height) =
                    below_header(egui::Popup::menu(&list), &list, video, 340.0, 360.0);
                popup.show(|ui| {
                    egui::ScrollArea::vertical()
                        .max_height(height)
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
            ui.cursor().left()
        });
        (command, row.inner)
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
    size: egui::Vec2,
    active: bool,
    theme: Theme,
    position: (usize, TabName<'_>),
) -> (Rect, egui::Response, Option<TabCommand>) {
    let (index, name) = position;
    let (_, rect) = ui.allocate_space(size);
    let close_rect = Rect::from_min_max(pos2(rect.right() - 30.0, rect.top()), rect.right_bottom());
    let body = Rect::from_min_max(rect.min, pos2(close_rect.left(), rect.bottom()));
    let response = ui.interact(
        body,
        ui.id().with(("project_tab", id)),
        Sense::click_and_drag(),
    );
    // A scrolled edge can expose the close glyph without any visible title.
    // Only render and register the action when there is enough identifying text.
    // At fractional DPI a fitted strip can round its trailing edge by half a point.
    let clip = ui.clip_rect();
    let close = (clip.left() <= close_rect.left()
        && close_rect.right() <= clip.right() + 0.5
        && clip.intersects(close_rect)
        && clip.intersect(body).width() >= 48.0)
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
    design::consume_keyboard_activation(&response);
    if let Some(close) = &close {
        close.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                ui.is_enabled(),
                format!("Close tab {}: {}", index + 1, name.full()),
            )
        });
        design::consume_keyboard_activation(close);
    }
    let palette = Palette::for_theme(theme);
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered() || close.as_ref().is_some_and(egui::Response::hovered);
        let fg = if active {
            palette.text
        } else {
            palette.secondary
        };
        let paint = ui.painter().with_clip_rect(rect);
        design::tab_surface(&paint, rect, palette, active, hovered, false);
        let icon = if active { Icon::Sync } else { Icon::Project };
        icon.paint(
            &paint,
            pos2(rect.left() + 13.0, rect.center().y),
            spacing::ICON_SMALL,
            if active { palette.accent } else { fg },
        );
        let right = close_rect.left() - if doc.dirty() { 16.0 } else { 3.0 };
        let origin = rect.left() + 26.0;
        let suffix = name.suffix.map(|number| {
            WidgetText::from(Type::Tab.text(format!(" ({number})"))).into_galley(
                ui,
                Some(TextWrapMode::Extend),
                f32::INFINITY,
                TextStyle::Button,
            )
        });
        let suffix_width = suffix.as_ref().map_or(0.0, |text| text.size().x);
        let galley = WidgetText::from(Type::Tab.text(name.base)).into_galley(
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
            design::dirty_dot(ui, &paint, pos2(close_rect.left() - 7.0, rect.center().y));
        }
        if let Some(close) = &close {
            let close_center = close_rect.center();
            if close.hovered() || close.has_focus() {
                paint.circle_filled(close_center, 10.0, palette.selected);
            }
            if close.has_focus() {
                paint.circle_stroke(
                    close_center,
                    10.0,
                    Stroke::new(spacing::FOCUS, palette.accent),
                );
            }
            Icon::Close.paint(&paint, close_center, spacing::ICON_SMALL, fg);
        }
        if response.has_focus() {
            paint.rect_stroke(
                body.shrink(2.0),
                spacing::TAB_RADIUS,
                Stroke::new(spacing::FOCUS, palette.accent),
                egui::StrokeKind::Inside,
            );
        }
    }
    let command = if close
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
        design::tooltips::show(&close, "Close project tab (Ctrl+W closes the active tab)");
    }
    design::tooltips::show(&response, details(doc, index, name));
    (rect, response, command)
}

fn tab_context(
    response: &egui::Response,
    video: &video::Panel,
    id: SessionId,
    doc: &Document,
    index: usize,
    count: usize,
    name: TabName<'_>,
) -> Option<TabCommand> {
    let (popup, height) = below_header(
        egui::Popup::context_menu(response),
        response,
        video,
        210.0,
        330.0,
    );
    let mut command = None;
    popup.show(|ui| {
        egui::ScrollArea::vertical()
            .max_height(height)
            .show(ui, |ui| {
                ui.set_max_width(210.0);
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
    });
    command
}

fn below_header<'a>(
    popup: egui::Popup<'a>,
    response: &'a egui::Response,
    video: &video::Panel,
    width: f32,
    height: f32,
) -> (egui::Popup<'a>, f32) {
    let ctx = &response.ctx;
    let screen = ctx.content_rect();
    let x = response.rect.left().clamp(
        screen.left(),
        (screen.right() - width - 16.0).max(screen.left()),
    );
    let rect = Rect::from_min_size(
        pos2(x, response.rect.bottom()),
        vec2(width + 16.0, height + 16.0),
    );
    if video.overlapping_dock_top(ctx, rect).is_none() {
        return (popup, height);
    }
    let column = video.clear_menu_column(ctx, rect, screen);
    let bottom = video
        .overlapping_dock_top(ctx, column)
        .unwrap_or(screen.bottom());
    (
        popup
            .anchor(Rect::from_min_size(column.min, egui::Vec2::ZERO))
            .align(egui::RectAlign::BOTTOM_START)
            .align_alternatives(&[])
            .width(width),
        height.min((bottom - column.top() - 16.0).max(24.0)),
    )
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
            design::initialize(&ctx, Theme::Dark, false);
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
                                vec2(160.0, 34.0),
                                false,
                                Theme::Dark,
                                (
                                    0,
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
