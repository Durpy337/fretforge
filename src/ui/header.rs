//! Single-row desktop header and local application menus.

use eframe::egui::{
    self, Align, Align2, Color32, Frame, Layout, Modal, Rect, Sense, Ui, pos2, vec2,
};

use super::{
    FretForge,
    design::{self, Icon, Palette, Type, spacing},
    preferences::{Theme, Workspace},
    projects::{Action, Transition, recent_label},
    window_chrome::DRAG_RESERVE,
};

const BRAND: f32 = 156.0;
const BUTTON: f32 = 32.0;
const SEARCH: f32 = 110.0;
const GAP: f32 = 4.0;
const MENU_WIDTH: f32 = 278.0;
const MENU_ROW: f32 = 30.0;

pub(super) fn compact(ctx: &egui::Context) -> bool {
    let size = ctx.content_rect().size();
    size.x < 1180.0 || size.y < 700.0
}

#[derive(Clone, Copy)]
enum Menu {
    Application,
    Recent,
    Help,
    Shortcuts,
    About,
}

pub(super) struct Header {
    menu: Option<Menu>,
    first_focus: bool,
    anchor: Rect,
    trigger: egui::Id,
    return_focus: bool,
    opened_frame: u64,
}

impl Default for Header {
    fn default() -> Self {
        Self {
            menu: None,
            first_focus: false,
            anchor: Rect::NOTHING,
            trigger: egui::Id::NULL,
            return_focus: false,
            opened_frame: 0,
        }
    }
}

impl Header {
    pub fn owns_keys(&self) -> bool {
        self.menu.is_some()
    }

    fn open(&mut self, menu: Menu, response: &egui::Response) {
        self.menu = Some(menu);
        self.anchor = response.rect;
        self.trigger = response.id;
        self.first_focus = true;
        self.return_focus = false;
        self.opened_frame = response.ctx.cumulative_frame_nr();
    }

    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    fn restore_menu_focus(&mut self, ctx: &egui::Context) {
        if !self.return_focus {
            return;
        }
        // egui keeps the previous pass's modal layer active until the first
        // pass without the modal has finished registering widgets.
        if ctx.memory(|memory| memory.top_modal_layer().is_none()) {
            ctx.memory_mut(|memory| memory.request_focus(self.trigger));
            self.return_focus = false;
        } else {
            ctx.request_repaint();
        }
    }
}

impl FretForge {
    pub(super) fn header_panel(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if self.project_commands_available() {
            self.header.restore_menu_focus(ctx);
        } else {
            self.header.return_focus = false;
        }
        let compact = compact(ctx);
        let height = if compact { 43.0 } else { 50.0 };
        let search_label = !compact;
        let search_width = if search_label { SEARCH } else { BUTTON };
        let caption_width = self.window.width();
        let right_width = search_width + 2.0 * BUTTON + 2.0 * GAP + caption_width;
        let drag_reserve = if caption_width > 0.0 {
            DRAG_RESERVE + GAP
        } else {
            0.0
        };
        egui::TopBottomPanel::top("toolbar")
            .exact_height(height)
            .frame(
                Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(egui::Margin {
                        left: 8,
                        right: if self.window.active() { 0 } else { 8 },
                        ..egui::Margin::ZERO
                    }),
            )
            .show(ctx, |ui| {
                design::paint_header(ui, ui.clip_rect());
                ui.horizontal(|ui| {
                    ui.set_height(height);
                    ui.spacing_mut().item_spacing.x = GAP;
                    let available = self.project_commands_available();
                    let paint = ui.painter().clone();
                    let p = Palette::of(ui);
                    ui.add_enabled_ui(available, |ui| {
                        let brand = design::chrome(
                            ui,
                            "FretForge application menu",
                            vec2(BRAND, BUTTON),
                            None,
                            design::Chrome::Glow,
                            |r, _| {
                                let mid = r.rect.left_center();
                                design::brand(
                                    &paint,
                                    mid + vec2(16.0, -1.0),
                                    spacing::XL,
                                    p.accent,
                                );
                                paint.text(
                                    mid + vec2(34.0, 0.0),
                                    Align2::LEFT_CENTER,
                                    "FretForge",
                                    Type::Brand.font(),
                                    p.text,
                                );
                                Icon::Expand.paint(
                                    &paint,
                                    r.rect.right_center() - vec2(12.0, 0.0),
                                    spacing::ICON_SMALL,
                                    p.secondary,
                                );
                            },
                        );
                        design::tooltips::show(&brand, "FretForge application menu");
                        if matches!(self.header.menu, Some(Menu::Application | Menu::Recent)) {
                            self.header.anchor = brand.rect;
                        }
                        if brand.clicked() {
                            self.header.open(Menu::Application, &brand);
                        }
                    });

                    let room =
                        (ui.available_width() - right_width - GAP - 9.0 - drag_reserve).max(0.0);
                    let tab_end = ui
                        .allocate_ui_with_layout(
                            vec2(room, height),
                            Layout::left_to_right(Align::BOTTOM),
                            |ui| {
                                ui.set_min_width(room);
                                self.tab_strip(ui, frame, height - 6.0)
                            },
                        )
                        .inner;
                    if drag_reserve > 0.0 {
                        ui.add_space(drag_reserve);
                    }
                    let divider = ui.allocate_space(vec2(5.0, 20.0)).1;
                    let top = ui.max_rect().top();
                    let drag_space =
                        Rect::from_min_max(pos2(tab_end, top), pos2(divider.left(), top + height));
                    ui.painter().vline(
                        divider.center().x,
                        divider.y_range(),
                        (1.0_f32, Palette::of(ui).divider),
                    );

                    ui.add_enabled_ui(available, |ui| {
                        let search = header_button(
                            ui,
                            Icon::Search,
                            "Find songs",
                            search_label,
                            search_width,
                            "Find songs online",
                        );
                        if search.clicked() {
                            self.command = Some(Action::FindSongs);
                        }
                        let (theme, icon, label) = match self.preferences.theme {
                            Theme::Dark => (Theme::Light, Icon::Sun, "Switch to light theme"),
                            Theme::Light => (Theme::Dark, Icon::Moon, "Switch to dark theme"),
                        };
                        if header_button(ui, icon, label, false, BUTTON, label).clicked() {
                            self.preferences.theme = theme;
                            self.preferences.apply_look(ctx);
                            ctx.request_repaint();
                        }
                        let help = header_button(
                            ui,
                            Icon::Help,
                            "Help",
                            false,
                            BUTTON,
                            "Help and keyboard shortcuts",
                        );
                        if matches!(
                            self.header.menu,
                            Some(Menu::Help | Menu::Shortcuts | Menu::About)
                        ) {
                            self.header.anchor = help.rect;
                        }
                        if help.clicked() {
                            self.header.open(Menu::Help, &help);
                        }
                    });
                    let close = ui
                        .add_enabled_ui(available, |ui| {
                            let enabled = available && !self.header.owns_keys();
                            self.window.show(ui, height, drag_space, enabled)
                        })
                        .inner;
                    if close {
                        self.request_transition(Transition::CloseWindow, ctx);
                    }
                });
            });
    }

    pub(super) fn header_menu(&mut self, ctx: &egui::Context) {
        let Some(menu) = self.header.menu else { return };
        if !self.project_commands_available() || self.session.practice.focus() {
            self.header.menu = None;
            return;
        }
        let anchor = self.header.anchor;
        let screen = ctx.content_rect();
        let min = pos2(
            (if matches!(menu, Menu::Application | Menu::Recent) {
                anchor.left()
            } else {
                anchor.right() - MENU_WIDTH - 18.0
            })
            .clamp(
                screen.left() + 4.0,
                (screen.right() - MENU_WIDTH - 18.0).max(screen.left() + 4.0),
            ),
            anchor.bottom() + 6.0,
        );
        let column = self.session.video.clear_menu_column(
            ctx,
            Rect::from_min_max(min, pos2(min.x + MENU_WIDTH + 18.0, screen.bottom())),
            screen,
        );
        let min = column.min;
        let bottom = self
            .session
            .video
            .overlapping_dock_top(ctx, column)
            .unwrap_or(screen.bottom());
        let height = (bottom - min.y - 18.0).max(32.0);
        let id = egui::Id::new("fretforge application dropdown");
        let first = std::mem::take(&mut self.header.first_focus);
        let popup = Modal::new(id)
            .backdrop_color(Color32::TRANSPARENT)
            .area(
                egui::Area::new(id)
                    .kind(egui::UiKind::Modal)
                    .order(egui::Order::Foreground)
                    .fixed_pos(min)
                    .default_height(height)
                    .sense(Sense::hover())
                    .fade_in(false),
            )
            .show(ctx, |ui| {
                ui.set_width(MENU_WIDTH);
                ui.spacing_mut().item_spacing.y = 2.0;
                // Area defaults only apply on the first pass. A ScrollArea also
                // consumes its parent UI's available size, so reset that bound
                // explicitly rather than inheriting the previous menu's height.
                ui.set_max_height(height);
                let mut scroll = egui::ScrollArea::vertical()
                    .max_height(height)
                    .auto_shrink([false, true]);
                if first {
                    scroll = scroll.vertical_scroll_offset(0.0);
                }
                scroll.show(ui, |ui| match menu {
                    Menu::Application => self.application_menu(ui, first),
                    Menu::Recent => self.recent_menu(ui, first),
                    Menu::Help => self.help_menu(ui, first),
                    Menu::About | Menu::Shortcuts => self.help_page(ui, menu, first),
                });
            });
        // One input frame can be laid out more than once when the modal is first sized.
        // The opener owns that frame, including its pointer release.
        if self.header.opened_frame == ctx.cumulative_frame_nr() {
            return;
        }
        if popup.should_close() {
            self.header.menu = None;
            if !popup.backdrop_response.clicked() {
                self.header.return_focus = true;
                ctx.request_repaint();
            }
        } else if ctx.input(|i| {
            // A child HWND can leave egui's cached focus flag false even as a header
            // action is invoked. Dismiss on a new loss of focus, not the cached level.
            i.events.iter().rev().find_map(|event| match event {
                egui::Event::WindowFocused(focused) => Some(*focused),
                _ => None,
            }) == Some(false)
        }) {
            self.header.menu = None;
        }
    }

    fn application_menu(&mut self, ui: &mut Ui, first: bool) {
        let has_project = self.session.id.is_some();
        let multiple = self.tab_order().len() > 1;
        group(ui, "Project");
        self.menu_action(ui, Action::New, Icon::New, true, first);
        self.menu_action(ui, Action::Open, Icon::Open, true, false);
        if !self.preferences.recent_projects.is_empty()
            && menu_row(ui, "Open Recent", Icon::Open, None, false).clicked()
        {
            self.header.menu = Some(Menu::Recent);
            self.header.first_focus = true;
        }
        self.menu_action(ui, Action::Import, Icon::Import, true, false);
        self.menu_action(ui, Action::FindSongs, Icon::Search, true, false);

        ui.separator();
        group(ui, "Save and export");
        self.menu_action(ui, Action::Save, Icon::Save, has_project, false);
        self.menu_action(ui, Action::SaveAs, Icon::Save, has_project, false);
        self.menu_action(ui, Action::ExportMidi, Icon::Forward, has_project, false);

        ui.separator();
        group(ui, "Project management");
        self.menu_action(ui, Action::Close, Icon::Close, has_project, false);
        self.menu_action(ui, Action::CloseOthers, Icon::Close, multiple, false);
        self.menu_action(ui, Action::CloseAll, Icon::Close, has_project, false);

        ui.separator();
        group(ui, "Application");
        if menu_row(ui, "Settings", Icon::Settings, None, false).clicked() {
            self.preferences.workspace = Workspace::Settings;
            self.notice.clear();
            self.header.menu = None;
        }
        self.menu_action(ui, Action::Exit, Icon::Panel, true, false);
    }

    fn recent_menu(&mut self, ui: &mut Ui, first: bool) {
        if menu_row(ui, "Back to application menu", Icon::Back, None, first).clicked() {
            self.header.menu = Some(Menu::Application);
            self.header.first_focus = true;
        }
        ui.separator();
        group(ui, "Recent projects");
        for path in self.preferences.recent_projects.iter().take(12) {
            let response = ui.add(
                egui::Button::new(recent_label(path))
                    .truncate()
                    .frame_when_inactive(false),
            );
            if response.gained_focus() {
                response.scroll_to_me(None);
            }
            design::no_sweep(&response);
            design::tooltips::show(&response, path.display().to_string());
            if response.clicked() {
                self.open_recent = Some((path.clone(), None));
                self.header.menu = None;
            }
        }
    }

    fn menu_action(&mut self, ui: &mut Ui, action: Action, icon: Icon, enabled: bool, first: bool) {
        let shortcut = action
            .shortcut()
            .map(|shortcut| ui.ctx().format_shortcut(&shortcut));
        let item = ui
            .add_enabled_ui(enabled, |ui| {
                menu_row(ui, action.label(), icon, shortcut.as_deref(), first)
            })
            .inner;
        if item.clicked() {
            self.command = Some(action);
            self.header.menu = None;
        }
    }

    fn help_menu(&mut self, ui: &mut Ui, first: bool) {
        if menu_row(ui, "Notation Guide", Icon::Library, None, first).clicked() {
            self.session.video.exit_recording_focus(ui.ctx());
            self.session.practice.open_guide();
            self.header.menu = None;
        }
        if menu_row(ui, "Keyboard shortcuts", Icon::Info, None, false).clicked() {
            self.header.menu = Some(Menu::Shortcuts);
            self.header.first_focus = true;
        }
        if menu_row(ui, "About FretForge", Icon::Help, None, false).clicked() {
            self.header.menu = Some(Menu::About);
            self.header.first_focus = true;
        }
    }

    fn help_page(&mut self, ui: &mut Ui, menu: Menu, first: bool) {
        if menu_row(ui, "Back to Help", Icon::Back, None, first).clicked() {
            self.header.menu = Some(Menu::Help);
            self.header.first_focus = true;
        }
        ui.separator();
        if matches!(menu, Menu::Shortcuts) {
            group(ui, "Keyboard shortcuts");
            for (action, keys) in [
                ("New Song", "Ctrl+N / Ctrl+T"),
                ("Open Project", "Ctrl+O"),
                ("Save / Save As", "Ctrl+S / Ctrl+Shift+S"),
                ("Close Project", "Ctrl+W"),
                ("Next / previous tab", "Ctrl+Tab / Ctrl+Shift+Tab"),
                ("Select tab / last tab", "Ctrl+1–8 / Ctrl+9"),
                ("Play or pause", "Space"),
                ("Toggle loop", "L"),
                ("Set loop A / B", "A / B"),
                ("Metronome / count-in", "M / C"),
                ("Close menu or exit Focus view", "Esc"),
            ] {
                ui.label(format!("{action}  ·  {keys}"));
            }
        } else {
            ui.label(Type::Section.text(format!("FretForge {}", super::version())));
            ui.label("Desktop workstation for guitar tablature and practice.");
            ui.label("Copyright (C) 2026 Durpy337");
            ui.label(
                "Free software under the GNU General Public License, version 3 or later. It comes with no warranty.",
            );
        }
    }
}

fn group(ui: &mut Ui, label: &str) {
    ui.label(Type::Secondary.text(label).color(Palette::of(ui).secondary));
}

fn header_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    text: bool,
    width: f32,
    help: &str,
) -> egui::Response {
    let paint = ui.painter().clone();
    let response = design::chrome_button(ui, label, vec2(width, BUTTON), None, |r, color| {
        let center = if text {
            r.rect.left_center() + vec2(14.0, 0.0)
        } else {
            r.rect.center()
        };
        icon.paint(&paint, center, spacing::ICON, color);
        if text {
            paint.text(
                center + vec2(15.0, 0.0),
                Align2::LEFT_CENTER,
                label,
                Type::Button.font(),
                color,
            );
        }
    });
    design::tooltips::show(&response, help);
    response
}

fn menu_row(
    ui: &mut Ui,
    label: &str,
    icon: Icon,
    shortcut: Option<&str>,
    first: bool,
) -> egui::Response {
    let paint = ui.painter().clone();
    let muted = Palette::of(ui).secondary;
    let response = design::chrome(
        ui,
        label,
        vec2(ui.available_width(), MENU_ROW),
        None,
        design::Chrome::Row,
        |r, color| {
            let center = r.rect.left_center() + vec2(13.0, 0.0);
            icon.paint(&paint, center, spacing::ICON_SMALL, color);
            paint.text(
                center + vec2(16.0, 0.0),
                Align2::LEFT_CENTER,
                label,
                Type::Body.font(),
                color,
            );
            if let Some(shortcut) = shortcut {
                paint.text(
                    r.rect.right_center() - vec2(8.0, 0.0),
                    Align2::RIGHT_CENTER,
                    shortcut,
                    Type::Secondary.font(),
                    muted,
                );
            }
        },
    );
    if first {
        response.request_focus();
    }
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, PointerButton, RawInput};

    fn frame(
        app: &mut FretForge,
        ctx: &egui::Context,
        open: bool,
        focused: bool,
        events: Vec<Event>,
    ) {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 600.0))),
                focused,
                events,
                ..RawInput::default()
            },
            |ctx| {
                if open {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let response = ui.button("Menu test trigger");
                        app.header.open(Menu::Application, &response);
                    });
                }
                app.header_menu(ctx);
            },
        );
    }

    #[test]
    fn cached_foreign_focus_does_not_dismiss_an_invoked_menu() {
        let ctx = egui::Context::default();
        design::initialize(&ctx, Theme::Dark, true);
        let mut app = FretForge::default();
        frame(&mut app, &ctx, true, false, vec![]);
        assert!(app.header.owns_keys());
        frame(&mut app, &ctx, false, false, vec![]);
        assert!(
            app.header.owns_keys(),
            "a cached focus flag is not a dismissal event"
        );
        frame(
            &mut app,
            &ctx,
            false,
            true,
            vec![Event::WindowFocused(true)],
        );
        assert!(app.header.owns_keys());
        frame(
            &mut app,
            &ctx,
            false,
            false,
            vec![Event::WindowFocused(false)],
        );
        assert!(!app.header.owns_keys());
    }

    #[test]
    fn a_later_escape_or_backdrop_click_closes_the_menu() {
        let ctx = egui::Context::default();
        design::initialize(&ctx, Theme::Dark, true);
        let mut app = FretForge::default();
        frame(&mut app, &ctx, true, true, vec![]);
        frame(
            &mut app,
            &ctx,
            false,
            true,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(!app.header.owns_keys());
        frame(&mut app, &ctx, true, true, vec![]);
        frame(&mut app, &ctx, false, true, vec![]);
        let pos = pos2(700.0, 200.0);
        let pointer = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(
            &mut app,
            &ctx,
            false,
            true,
            vec![Event::PointerMoved(pos), pointer(true)],
        );
        assert!(app.header.owns_keys());
        frame(&mut app, &ctx, false, true, vec![pointer(false)]);
        assert!(!app.header.owns_keys());
    }
}
