//! Application navigation and its width transition. Workspace selection keeps the active session.

use eframe::egui::{self, Frame, Rect, SidePanel, Stroke, Ui, pos2, vec2};

use super::{
    FretForge,
    design::{self, Icon, Palette, Type, motion, spacing},
    preferences::Workspace,
};

const COMPACT_WIDTH: f32 = 52.0;
const STANDARD_WIDTH: f32 = 66.0;
const EXPANDED_WIDTH: f32 = 192.0;
const ROW_HEIGHT: f32 = 38.0;
const ROW_GAP: f32 = 4.0;
const INSET: f32 = 7.0;

fn transition_id() -> egui::Id {
    egui::Id::new("navigation width changing")
}

pub(super) fn width_changing(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp(transition_id()).unwrap_or(false))
}

pub(super) fn clear_width_change(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<bool>(transition_id()));
}

#[derive(Default)]
pub(super) struct Rail {
    transition: Option<WidthChange>,
}

struct WidthChange {
    from: f32,
    to: f32,
    since: f64,
}

impl WidthChange {
    fn sample(&self, now: f64) -> (f32, bool) {
        let progress = ((now - self.since) / f64::from(motion::SIDEBAR)).clamp(0.0, 1.0) as f32;
        (
            egui::lerp(
                self.from..=self.to,
                egui::emath::easing::cubic_out(progress),
            ),
            progress < 1.0,
        )
    }
}

impl Rail {
    fn width(&mut self, target: f32, now: f64, immediate: bool) -> (f32, bool) {
        let Some(last) = &mut self.transition else {
            self.transition = Some(WidthChange {
                from: target,
                to: target,
                since: now - 1.0,
            });
            return (target, false);
        };
        if immediate {
            *last = WidthChange {
                from: target,
                to: target,
                since: now - 1.0,
            };
            return (target, false);
        }
        if last.to != target {
            *last = WidthChange {
                from: last.sample(now).0,
                to: target,
                since: now,
            };
        }
        last.sample(now)
    }
}

impl FretForge {
    pub(super) fn navigation_panel(&mut self, ctx: &egui::Context) {
        let compact = super::header::compact(ctx);
        let collapsed_width = if compact {
            COMPACT_WIDTH
        } else {
            STANDARD_WIDTH
        };
        let collapsed = self.preferences.sidebar_collapsed;
        let target = if collapsed {
            collapsed_width
        } else {
            EXPANDED_WIDTH
        };
        // A live child window gets its new bounds in one layout pass.
        let immediate = self.preferences.reduced_motion
            || (self.session.video.wants_video() && !self.session.video.is_hidden());
        let (width, moving) = self
            .navigation
            .width(target, ctx.input(|i| i.time), immediate);
        ctx.data_mut(|data| data.insert_temp(transition_id(), moving));
        if moving {
            ctx.request_repaint();
        }
        let scale = ctx.pixels_per_point();
        SidePanel::left("workspaces")
            .exact_width((width * scale).round() / scale)
            .resizable(false)
            .frame(Frame::new().fill(ctx.style().visuals.panel_fill))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = ROW_GAP;
                design::overlay_scroll(ui);
                ui.add_space(spacing::COMPACT);
                padded(ui, |ui| {
                    let label = if collapsed {
                        "Expand sidebar"
                    } else {
                        "Collapse sidebar"
                    };
                    let size = vec2(ui.available_width(), ROW_HEIGHT);
                    let paint = ui.painter().clone();
                    let toggle = design::chrome_button(ui, label, size, None, |r, color| {
                        Icon::Panel.paint(
                            &paint,
                            pos2(
                                r.rect.left() + collapsed_width / 2.0 - INSET,
                                r.rect.center().y,
                            ),
                            spacing::ICON,
                            color,
                        );
                    });
                    if !moving {
                        design::tooltips::show_beside(&toggle, label);
                    }
                    if toggle.clicked() {
                        self.preferences.sidebar_collapsed = !collapsed;
                        ui.ctx().request_repaint();
                    }
                    ui.separator();
                });

                // Keep the entire list scrollable when its natural height exceeds the rail.
                let bottom = Workspace::ALL.len() as f32 * (ROW_HEIGHT + ROW_GAP) + 34.0;
                egui::ScrollArea::vertical()
                    .id_salt("navigation_scroll")
                    .show(ui, |ui| {
                        let available = ui.available_height();
                        let alpha = ((width - collapsed_width - 15.0) / 70.0).clamp(0.0, 1.0);
                        padded(ui, |ui| {
                            for workspace in Workspace::ALL {
                                if workspace == Workspace::Practice {
                                    ui.separator();
                                }
                                if workspace == Workspace::Settings && available > bottom {
                                    ui.add_space(available - bottom);
                                }
                                let selected = workspace == self.preferences.workspace;
                                let p = Palette::of(ui);
                                let size = vec2(ui.available_width(), ROW_HEIGHT);
                                let paint = ui.painter().clone();
                                let response = design::chrome_button(
                                    ui,
                                    workspace.label(),
                                    size,
                                    Some(selected),
                                    |r, color| {
                                        let icon_x = r.rect.left() + collapsed_width / 2.0 - INSET;
                                        workspace.icon().paint(
                                            &paint,
                                            pos2(icon_x, r.rect.center().y),
                                            spacing::ICON_NAV,
                                            color,
                                        );
                                        if selected {
                                            paint.rect_filled(
                                                Rect::from_center_size(
                                                    pos2(
                                                        r.rect.left() - INSET + 1.5,
                                                        r.rect.center().y,
                                                    ),
                                                    vec2(3.0, 20.0),
                                                ),
                                                2,
                                                p.accent,
                                            );
                                        }
                                        if alpha > 0.0 {
                                            paint.with_clip_rect(r.rect.shrink(2.0)).text(
                                                pos2(icon_x + 22.0, r.rect.center().y),
                                                egui::Align2::LEFT_CENTER,
                                                workspace.label(),
                                                Type::Button.font(),
                                                color.gamma_multiply(alpha),
                                            );
                                        }
                                    },
                                );
                                if response.gained_focus() && !response.hovered() {
                                    response.scroll_to_me(None);
                                }
                                if !moving {
                                    design::tooltips::show_beside(&response, workspace.label());
                                }
                                if response.clicked() {
                                    self.preferences.workspace = workspace;
                                    self.notice.clear();
                                }
                            }
                            ui.painter().vline(
                                ui.max_rect().right() + INSET - 0.5,
                                ui.clip_rect().y_range(),
                                Stroke::new(spacing::BORDER, Palette::of(ui).divider),
                            );
                        });
                    });
            });
    }
}

fn padded(ui: &mut Ui, show: impl FnOnce(&mut Ui)) {
    Frame::new()
        .inner_margin(egui::Margin::symmetric(INSET as i8, 0))
        .show(ui, show);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rail_starts_at_saved_width_and_reverses_without_a_jump() {
        let mut rail = Rail::default();
        assert_eq!(rail.width(52.0, 0.0, false), (52.0, false));
        assert_eq!(rail.width(192.0, 1.0, false), (52.0, true));
        let current = rail.width(192.0, 1.1, false).0;
        assert!(current > 122.0 && current < 192.0);
        assert_eq!(rail.width(52.0, 1.1, false), (current, true));
        assert_eq!(rail.width(52.0, 1.31, false), (52.0, false));
        assert_eq!(rail.width(192.0, 1.4, true), (192.0, false));
    }
}
