//! Small corrections to egui's keyboard focus.
//!
//! Scroll areas, scroll bars and the backgrounds of menus and windows react to the pointer, so egui also makes them Tab stops.
//! They do nothing with the keyboard and show no outline, so Tab passes over them here. Menus
//! opened from the keyboard hand focus back to where it was when they close.

use eframe::egui::{Context, FocusDirection, Id, Key, Popup, Response, Sense, Vec2};

/// Sliders and drag handles are thinner than this, so they always stay reachable.
const PANEL: Vec2 = Vec2::new(80.0, 48.0);
/// Scroll bars are thinner than any button or value field.
const BAR: f32 = 10.0;
/// Enough for nested scroll areas. A screen with nothing else to focus must not search forever.
const HOPS: u8 = 6;
/// A dialog opened from a menu takes focus within a frame or two and then keeps it.
const RETURN_FRAMES: u8 = 3;

#[derive(Clone, Copy)]
struct State {
    direction: FocusDirection,
    hops: u8,
    popup_open: bool,
    key_used: bool,
    before_popup: Option<Id>,
    returning: Option<(Id, u8)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            direction: FocusDirection::Next,
            hops: 0,
            popup_open: false,
            key_used: false,
            before_popup: None,
            returning: None,
        }
    }
}

/// Keeps a thin draggable control, such as a divider, reachable with Tab.
pub(crate) fn keep(response: &Response) {
    let id = response.id.with("fretforge_focus_keep");
    response.ctx.data_mut(|data| data.insert_temp(id, true));
}

/// Whether egui made this a Tab stop only because it reacts to the pointer.
fn is_scrolling(response: &Response) -> bool {
    // The background of a menu or window shares its name with the layer it creates.
    if response.id == response.layer_id.id.with("move") {
        return true;
    }
    let size = response.rect.size();
    if !response.sense.contains(Sense::DRAG) {
        return false;
    }
    if !response.sense.contains(Sense::CLICK) {
        return size.x >= PANEL.x && size.y >= PANEL.y;
    }
    let id = response.id.with("fretforge_focus_keep");
    size.min_elem() <= BAR
        && size.max_elem() > size.min_elem() * 2.0
        && !response.ctx.data(|data| data.get_temp(id)).unwrap_or(false)
}

/// Whether a popup was open when this frame began. Escape then belongs to the popup, which can
/// already have closed by the time a window behind it looks at the key.
pub(crate) fn popup_was_open(ctx: &Context) -> bool {
    ctx.data(|data| data.get_temp::<State>(Id::new("fretforge_focus")))
        .is_some_and(|state| state.popup_open)
}

/// Call once at the start of each frame, before any control is shown.
pub(crate) fn update(ctx: &Context) {
    let id = Id::new("fretforge_focus");
    let mut state: State = ctx.data(|data| data.get_temp(id)).unwrap_or_default();
    let (tab, key_used) = ctx.input(|input| {
        let tab = input
            .key_pressed(Key::Tab)
            .then_some(if input.modifiers.shift {
                FocusDirection::Previous
            } else {
                FocusDirection::Next
            });
        let used = [Key::Escape, Key::Enter, Key::Space]
            .into_iter()
            .any(|key| input.key_pressed(key));
        (tab, used)
    });
    let focused = ctx.memory(|memory| memory.focused());

    let open = Popup::is_any_open(ctx);
    if state.popup_open && !open && state.key_used {
        state.returning = state.before_popup.map(|id| (id, RETURN_FRAMES));
    }
    if !open {
        state.before_popup = focused;
    }
    state.popup_open = open;
    state.key_used = key_used;

    if open || tab.is_some() {
        state.returning = None;
    }
    if let Some((target, frames)) = state.returning {
        if focused.is_none() {
            if ctx.read_response(target).is_some() {
                ctx.memory_mut(|memory| memory.request_focus(target));
            }
            state.returning = None;
        } else {
            state.returning = frames.checked_sub(1).map(|frames| (target, frames));
            ctx.request_repaint();
        }
    }

    if let Some(direction) = tab {
        state.direction = direction;
        state.hops = HOPS;
        // The focus change shows up in the next frame.
        ctx.request_repaint();
    } else if state.hops > 0
        && focused
            .and_then(|id| ctx.read_response(id))
            .is_some_and(|response| is_scrolling(&response))
    {
        state.hops -= 1;
        ctx.memory_mut(|memory| memory.move_focus(state.direction));
        ctx.request_repaint();
    }
    ctx.data_mut(|data| data.insert_temp(id, state));
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{self, Event, Modifiers, RawInput, pos2, vec2};

    fn key(key: Key, modifiers: Modifiers) -> Vec<Event> {
        vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]
    }

    /// Two scroll areas in a row, then a divider, a slider and a button with a menu.
    fn frame(ctx: &Context, events: Vec<Event>, modifiers: Modifiers) -> Vec<Id> {
        let mut ids = Vec::new();
        let input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                pos2(0.0, 0.0),
                vec2(500.0, 500.0),
            )),
            modifiers,
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            ids.clear();
            update(ctx);
            egui::CentralPanel::default().show(ctx, |ui| {
                ids.push(ui.button("First").id);
                for name in ["one", "two"] {
                    egui::ScrollArea::vertical()
                        .id_salt(name)
                        .max_height(100.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| ui.allocate_space(vec2(100.0, 400.0)));
                }
                let (_, divider) =
                    ui.allocate_exact_size(vec2(300.0, 6.0), Sense::click_and_drag());
                keep(&divider);
                ids.push(divider.id);
                let mut value = 0.5;
                let slider = egui::Slider::new(&mut value, 0.0..=1.0).show_value(false);
                ids.push(ui.add(slider).id);
                let menu = ui.button("Menu");
                ids.push(menu.id);
                Popup::menu(&menu).show(|ui| {
                    if ui.button("Item").clicked() {
                        ui.close();
                    }
                });
            });
        });
        ids
    }

    fn focus(ctx: &Context) -> Option<Id> {
        ctx.memory(|memory| memory.focused())
    }

    fn settle(ctx: &Context) {
        for _ in 0..8 {
            frame(ctx, vec![], Modifiers::NONE);
        }
    }

    #[test]
    fn tab_passes_over_scroll_areas_in_both_directions() {
        let ctx = Context::default();
        settle(&ctx);
        let ids = frame(&ctx, vec![], Modifiers::NONE);
        for expected in &ids {
            frame(&ctx, key(Key::Tab, Modifiers::NONE), Modifiers::NONE);
            settle(&ctx);
            assert_eq!(focus(&ctx), Some(*expected));
        }
        for expected in ids.iter().rev().skip(1) {
            frame(&ctx, key(Key::Tab, Modifiers::SHIFT), Modifiers::SHIFT);
            settle(&ctx);
            assert_eq!(focus(&ctx), Some(*expected));
        }
    }

    #[test]
    fn closing_a_menu_from_the_keyboard_returns_to_its_button() {
        for close in [Key::Escape, Key::Enter] {
            let ctx = Context::default();
            settle(&ctx);
            let menu = frame(&ctx, vec![], Modifiers::NONE)[3];
            ctx.memory_mut(|memory| memory.request_focus(menu));
            settle(&ctx);
            frame(&ctx, key(Key::Enter, Modifiers::NONE), Modifiers::NONE);
            settle(&ctx);
            assert!(Popup::is_any_open(&ctx));
            frame(&ctx, key(Key::Tab, Modifiers::NONE), Modifiers::NONE);
            settle(&ctx);
            assert_ne!(focus(&ctx), Some(menu));
            frame(&ctx, key(close, Modifiers::NONE), Modifiers::NONE);
            settle(&ctx);
            assert!(!Popup::is_any_open(&ctx), "{close:?}");
            assert_eq!(focus(&ctx), Some(menu), "{close:?}");
        }
    }
}
