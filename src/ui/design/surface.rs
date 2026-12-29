//! Inexpensive finishes: gradients as a few triangles, and a glint that crosses a button's edge.
use eframe::egui::{
    Color32, Context, Id, Mesh, Painter, Pos2, Rect, Response, Sense, Shape, Ui, WidgetRect,
    collapsing_header::CollapsingState, pos2,
};

use super::{Palette, motion, spacing};

/// Four corner colors, clockwise from the top left.
fn quad(rect: Rect, colors: [Color32; 4]) -> Mesh {
    let mut mesh = Mesh::default();
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    for (corner, color) in corners.into_iter().zip(colors) {
        mesh.colored_vertex(corner, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    mesh
}

/// The header's color, fading toward the middle of the window.
pub(crate) fn paint_header(ui: &Ui, rect: Rect) {
    let p = Palette::of(ui);
    let end = pos2(rect.left() + rect.width() * 0.6, rect.bottom());
    let band = Rect::from_min_max(rect.min, end);
    ui.painter()
        .add(quad(band, [p.bar_glow, p.panel, p.panel, p.bar_glow]));
}

/// The transport's color, rising toward its right edge.
pub(crate) fn paint_dock(ui: &Ui, rect: Rect) {
    let p = Palette::of(ui);
    let start = pos2(rect.left() + rect.width() * 0.4, rect.top());
    let band = Rect::from_min_max(start, rect.max);
    ui.painter()
        .add(quad(band, [p.panel, p.dock_glow, p.dock_glow, p.panel]));
}

/// Page background: a little color in the top right and bottom left.
pub(crate) fn paint_canvas(ui: &Ui, rect: Rect) {
    let p = Palette::of(ui);
    ui.painter().add(quad(
        rect,
        [p.canvas, p.canvas_glow, p.canvas, p.canvas_low],
    ));
}

/// Fills a rounded shape with a horizontal gradient. Vertices follow the rounded outline, so no
/// clipping or texture is needed.
pub(crate) fn gradient(rect: Rect, radius: f32, from: Color32, to: Color32) -> Shape {
    if from == to {
        return Shape::rect_filled(rect, radius, from);
    }
    let shade = |point: Pos2| {
        let share = ((point.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
        from.lerp_to_gamma(to, share)
    };
    let solid = outline(rect.shrink(0.4), radius);
    let feather = outline(rect.expand(0.4), radius + 0.8);
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.center(), shade(rect.center()));
    for (&inner, &outer) in solid.iter().zip(&feather) {
        mesh.colored_vertex(inner, shade(inner));
        // Fading over the last pixel keeps the edge smooth.
        mesh.colored_vertex(outer, Color32::TRANSPARENT);
    }
    let count = solid.len() as u32;
    for index in 0..count {
        let here = index * 2 + 1;
        let next = (index + 1) % count * 2 + 1;
        mesh.add_triangle(0, here, next);
        mesh.add_triangle(here, here + 1, next + 1);
        mesh.add_triangle(here, next + 1, next);
    }
    Shape::mesh(mesh)
}

/// Points around a rounded rectangle, clockwise from the left end of the top edge.
fn outline(rect: Rect, radius: f32) -> Vec<Pos2> {
    const ARC: usize = 6;
    let radius = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let inner = rect.shrink(radius);
    let corners = [
        (inner.left_top(), 0.5),
        (inner.right_top(), 0.75),
        (inner.right_bottom(), 0.0),
        (inner.left_bottom(), 0.25),
    ];
    let mut points = Vec::with_capacity(4 * (ARC + 1));
    for (center, turn) in corners {
        for index in 0..=ARC {
            let angle = std::f32::consts::TAU * (turn + 0.25 * index as f32 / ARC as f32);
            points.push(center + radius * eframe::egui::Vec2::angled(angle));
        }
    }
    points
}

/// Lights a control from below, where the pointer is. The light fades in, follows the pointer and
/// fades out where it left.
pub(super) fn paint_glow(ui: &Ui, response: &Response, radius: f32) {
    let on = response.hovered() || response.is_pointer_button_down_on();
    let time = match (ui.style().animation_time > 0.0, on) {
        (false, _) => 0.0,
        (true, true) => motion::GLOW_IN,
        (true, false) => motion::GLOW_OUT,
    };
    let ctx = ui.ctx();
    let id = response.id.with("glow");
    let level = ctx.animate_bool_with_time(id, on, time);
    let at = id.with("at");
    if let Some(pointer) = response.hover_pos() {
        ctx.data_mut(|data| data.insert_temp(at, pointer.x));
    }
    if level <= 0.0 {
        return;
    }
    let rect = response.rect;
    let x = ctx
        .data(|data| data.get_temp(at))
        .unwrap_or(rect.center().x);
    // Past the rounded corners the light would lie outside the shape.
    let x = x.clamp(rect.left() + radius, rect.right() - radius);
    let pressed = response.is_pointer_button_down_on();
    let strength = level * if pressed { 1.0 } else { 0.9 };
    let hues = Palette::of(ui).hues;
    let light = pos2(x, rect.bottom() - 1.0);
    ui.painter().add(glow(rect, radius, light, hues, strength));
}

/// The color of the light at a distance from its source, from 0 to 1.
fn light_color([near, far]: [Color32; 2], distance: f32, strength: f32) -> Color32 {
    let distance = distance.clamp(0.0, 1.0);
    // A little color stays everywhere, so the whole shape can be seen.
    let alpha = 0.17 + 0.51 * (1.0 - distance).powi(2);
    near.lerp_to_gamma(far, distance)
        .gamma_multiply(alpha * strength)
}

/// A rounded shape lit from `light`, which has to be inside. Rings around the light carry the
/// color, so it needs no texture.
fn glow(rect: Rect, radius: f32, light: Pos2, hues: [Color32; 2], strength: f32) -> Shape {
    const RINGS: u32 = 8;
    let corners = outline(rect.shrink(0.4), radius);
    // Long edges need more points, or the light would stretch along them.
    let mut edge = Vec::new();
    for (index, &from) in corners.iter().enumerate() {
        let to = corners[(index + 1) % corners.len()];
        let steps = ((to - from).length() / 6.0).ceil().max(1.0);
        for step in 0..steps as u32 {
            edge.push(from + (to - from) * (step as f32 / steps));
        }
    }
    let reach = rect.width() * 0.62;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(light, light_color(hues, 0.0, strength));
    for point in &edge {
        for ring in 1..=RINGS {
            let at = light + (*point - light) * (ring as f32 / RINGS as f32);
            let color = light_color(hues, (at - light).length() / reach, strength);
            mesh.colored_vertex(at, color);
        }
        // Fading over the last pixel keeps the edge smooth.
        let out = (*point - rect.center()).normalized() * 0.8;
        mesh.colored_vertex(*point + out, Color32::TRANSPARENT);
    }
    let count = edge.len() as u32;
    let vertex = |spoke: u32, ring: u32| (spoke % count) * (RINGS + 1) + ring;
    for spoke in 0..count {
        mesh.add_triangle(0, vertex(spoke, 1), vertex(spoke + 1, 1));
        for ring in 1..=RINGS {
            let (a, b) = (vertex(spoke, ring), vertex(spoke + 1, ring));
            mesh.add_triangle(a, a + 1, b + 1);
            mesh.add_triangle(a, b + 1, b);
        }
    }
    Shape::mesh(mesh)
}

/// How a control's edge is shaped, for controls that are not a standard button.
#[derive(Clone, Copy)]
enum Edge {
    Hidden,
    Shown { radius: f32, inset: f32 },
}

fn edge_id(id: Id) -> Id {
    id.with("edge_sweep")
}

/// Leaves a control without the glint. It belongs to icon buttons and buttons with a background, so
/// text rows, list options, links, check boxes and switches opt out.
pub(crate) fn no_sweep(response: &Response) {
    if response.hovered() {
        set_edge(response, Edge::Hidden);
    }
}

/// The same as [`no_sweep`] for a control that is used where it is created.
pub(crate) fn flat(response: Response) -> Response {
    no_sweep(&response);
    response
}

pub(crate) fn sweep_radius(response: &Response, radius: f32) {
    if response.hovered() {
        set_edge(response, Edge::Shown { radius, inset: 0.0 });
    }
}

/// For a background drawn `inset` points inside its clickable area.
pub(crate) fn sweep_inset(response: &Response, radius: f32, inset: f32) {
    if response.hovered() {
        set_edge(response, Edge::Shown { radius, inset });
    }
}

fn set_edge(response: &Response, edge: Edge) {
    response
        .ctx
        .data_mut(|data| data.insert_temp(edge_id(response.id), edge));
}

#[derive(Clone, Copy)]
struct Sweep {
    target: Id,
    started: f64,
}

/// Whether a control belongs to a window's title bar: the bar itself, its fold arrow or its X.
/// egui places these itself, so they can't opt out one by one.
fn in_title_bar(ctx: &Context, widget: &WidgetRect) -> bool {
    let window = widget.layer_id.id;
    // Only windows save a folding state under their own id.
    CollapsingState::load(ctx, window.with("collapsing")).is_some()
        && ctx
            .memory(|memory| memory.area_rect(window))
            .is_some_and(|area| {
                // The bar is at least this tall, and window content starts below it.
                widget.interact_rect.top() < area.top() + ctx.style().spacing.interact_size.y
            })
}

/// Runs one glint around the button under the pointer. Called once per frame, after every control
/// has been placed, so ordinary buttons need no extra code. It stops redrawing when it finishes.
pub(crate) fn edge_sweep(ctx: &Context) {
    let state = Id::new("edge_sweep_state");
    let hovered = ctx.viewport(|view| {
        view.interact_widgets
            .hovered
            .iter()
            .filter_map(|id| view.this_pass.widgets.get(*id))
            .find(|widget| {
                // Sliders, text fields and the score also sense drags. Buttons only sense clicks.
                widget.enabled
                    && widget.sense.senses_click()
                    && !widget.sense.contains(Sense::DRAG)
                    && widget.rect.height() <= 64.0
            })
            .copied()
    });
    let Some(widget) = hovered else {
        ctx.data_mut(|data| data.remove::<Sweep>(state));
        return;
    };
    let edge = ctx.data(|data| data.get_temp::<Edge>(edge_id(widget.id)));
    // A section heading that folds has no edge of its own. It shares its id with its saved state.
    if CollapsingState::load(ctx, widget.id).is_some() || in_title_bar(ctx, &widget) {
        return;
    }
    let (radius, inset) = match edge {
        Some(Edge::Hidden) => return,
        Some(Edge::Shown { radius, inset }) => (radius, inset),
        None => (f32::from(spacing::CONTROL_RADIUS), 0.0),
    };
    let now = ctx.input(|input| input.time);
    let sweep = ctx.data_mut(|data| {
        let current = data.get_temp::<Sweep>(state);
        let sweep = current
            .filter(|sweep| sweep.target == widget.id)
            .unwrap_or(Sweep {
                target: widget.id,
                started: now,
            });
        data.insert_temp(state, sweep);
        sweep
    });
    let style = ctx.style();
    let progress = (now - sweep.started) as f32 / motion::EDGE_SWEEP;
    if style.animation_time == 0.0 || progress >= 1.0 {
        return;
    }
    let paint = ctx
        .layer_painter(widget.layer_id)
        .with_clip_rect(widget.interact_rect.expand(1.5));
    let glint = style.visuals.strong_text_color();
    paint_glint(&paint, widget.rect.shrink(inset), radius, progress, glint);
    ctx.request_repaint();
}

fn paint_glint(paint: &Painter, rect: Rect, radius: f32, progress: f32, color: Color32) {
    /// Share of the outline that is lit at once.
    const TAIL: f32 = 0.45;
    const PIECES: usize = 36;
    let points = outline(rect.shrink(0.5), radius);
    let mut lengths = vec![0.0];
    for index in 0..points.len() {
        let next = points[(index + 1) % points.len()];
        lengths.push(lengths[index] + points[index].distance(next));
    }
    let total = lengths[points.len()];
    let at = |share: f32| {
        let along = share.rem_euclid(1.0) * total;
        let index = lengths
            .partition_point(|length| *length <= along)
            .clamp(1, points.len())
            - 1;
        let span = (lengths[index + 1] - lengths[index]).max(f32::EPSILON);
        points[index].lerp(
            points[(index + 1) % points.len()],
            ((along - lengths[index]) / span).clamp(0.0, 1.0),
        )
    };
    // Ease out, and fade away over the last stretch.
    let eased = 1.0 - (1.0 - progress).powi(2);
    let fade = ((1.0 - progress) / 0.3).min(1.0);
    // About two physical pixels wide at any display scale.
    let pixel = 1.0 / paint.pixels_per_point();
    // One ribbon with soft sides, so neighboring pieces leave no seams.
    let mut mesh = Mesh::default();
    let mut rows = 0;
    for piece in 0..=PIECES {
        let strength = piece as f32 / PIECES as f32;
        let share = eased * (1.0 + TAIL) - TAIL * (1.0 - strength);
        if !(0.0..=1.0).contains(&share) {
            continue;
        }
        let along = at(share + 0.002) - at(share - 0.002);
        let side = along.normalized().rot90();
        let lit = color.gamma_multiply(strength * fade);
        for (offset, shade) in [
            (-1.4 * pixel, Color32::TRANSPARENT),
            (-0.6 * pixel, lit),
            (0.6 * pixel, lit),
            (1.4 * pixel, Color32::TRANSPARENT),
        ] {
            mesh.colored_vertex(at(share) + side * offset, shade);
        }
        if rows > 0 {
            let start = (rows - 1) * 4;
            for corner in start..start + 3 {
                mesh.add_triangle(corner, corner + 1, corner + 4);
                mesh.add_triangle(corner + 1, corner + 5, corner + 4);
            }
        }
        rows += 1;
    }
    paint.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::vec2;

    #[test]
    fn the_outline_stays_inside_its_rectangle_and_closes() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(120.0, 32.0));
        for radius in [0.0, 8.0, 100.0] {
            let points = outline(rect, radius);
            assert!(points.iter().all(|p| rect.expand(0.01).contains(*p)));
        }
    }

    #[test]
    fn a_glint_runs_once_and_then_stops_asking_for_frames() {
        let ctx = Context::default();
        crate::ui::design::initialize(&ctx, crate::ui::preferences::Theme::Dark, false);
        let frame = |time: f64| {
            let mut input = eframe::egui::RawInput {
                time: Some(time),
                ..Default::default()
            };
            // Any input event asks for one more frame by itself, so the pointer rests after entering.
            if time < 0.1 {
                input
                    .events
                    .push(eframe::egui::Event::PointerMoved(pos2(20.0, 18.0)));
            }
            let output = ctx.run(input, |ctx| {
                eframe::egui::CentralPanel::default().show(ctx, |ui| {
                    let _ = ui.button("Apply tempo");
                });
                edge_sweep(ctx);
            });
            let glints = output
                .shapes
                .iter()
                .filter(|clipped| matches!(&clipped.shape, Shape::Mesh(mesh) if !mesh.is_empty()))
                .count();
            let delay = output
                .viewport_output
                .values()
                .map(|view| view.repaint_delay)
                .min();
            (glints, delay)
        };
        for step in 0..3 {
            frame(f64::from(step) * 0.001);
        }
        assert!(frame(0.15).0 > 0);
        // Tooltips have their own timing, so look well past them.
        for time in [2.0, 2.1, 2.2] {
            frame(time);
        }
        let (glints, delay) = frame(4.0);
        assert_eq!(glints, 0);
        assert!(delay.is_some_and(|delay| !delay.is_zero()));
    }

    #[test]
    fn window_title_bars_and_their_buttons_have_no_glint() {
        // Finds the control with this label, rests the pointer on it and counts the glints.
        let glints = |target: &str| {
            let ctx = Context::default();
            crate::ui::design::initialize(&ctx, crate::ui::preferences::Theme::Dark, false);
            let mut pointer = pos2(0.0, 0.0);
            let mut count = 0;
            for step in 0..8 {
                let input = eframe::egui::RawInput {
                    time: Some(f64::from(step) * 0.02),
                    events: vec![eframe::egui::Event::PointerMoved(pointer)],
                    ..Default::default()
                };
                let mut button = Rect::NOTHING;
                let mut window = Rect::NOTHING;
                let output = ctx.run(input, |ctx| {
                    let shown = eframe::egui::Window::new("Find Songs Online")
                        .open(&mut true)
                        .default_pos(pos2(40.0, 40.0))
                        .show(ctx, |ui| button = ui.button("Search the catalog").rect);
                    window = shown.expect("the window is open").response.rect;
                    edge_sweep(ctx);
                });
                let bar = ctx.style().spacing.interact_size.y;
                let middle = window.top() + bar / 2.0 + 4.0;
                pointer = match target {
                    "title" => pos2(window.center().x, middle),
                    "close" => pos2(window.right() - bar / 2.0 - 4.0, middle),
                    "fold" => pos2(window.left() + bar / 2.0 + 4.0, middle),
                    _ => button.center(),
                };
                let hovered = ctx.viewport(|view| {
                    let mut hovered = view.interact_widgets.hovered.iter();
                    hovered.any(|id| {
                        let widget = view.this_pass.widgets.get(*id);
                        widget.is_some_and(|widget| widget.sense.senses_click())
                    })
                });
                assert!(step < 5 || hovered, "nothing under the pointer: {target}");
                count += output
                    .shapes
                    .iter()
                    .filter(
                        |clipped| matches!(&clipped.shape, Shape::Mesh(mesh) if !mesh.is_empty()),
                    )
                    .count();
            }
            count
        };
        assert!(glints("button") > 0);
        for part in ["title", "close", "fold"] {
            assert_eq!(glints(part), 0, "{part}");
        }
    }

    #[test]
    fn only_icons_and_filled_buttons_get_the_glint() {
        use crate::ui::design::{Chrome, chrome, list_row, option};
        let glints = |kind: usize| {
            let ctx = Context::default();
            crate::ui::design::initialize(&ctx, crate::ui::preferences::Theme::Dark, false);
            let mut count = 0;
            for time in [0.0, 0.001, 0.002, 0.15] {
                let mut input = eframe::egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                };
                input
                    .events
                    .push(eframe::egui::Event::PointerMoved(pos2(20.0, 18.0)));
                let output = ctx.run(input, |ctx| {
                    eframe::egui::CentralPanel::default().show(ctx, |ui| {
                        let size = vec2(120.0, 32.0);
                        let _ = match kind {
                            0 => chrome(ui, "Icon", size, None, Chrome::Icon, |_, _| {}),
                            1 => chrome(ui, "Filled", size, None, Chrome::Filled, |_, _| {}),
                            2 => chrome(ui, "Logo", size, None, Chrome::Text, |_, _| {}),
                            3 => option(ui, &mut 0, 1, "Another choice"),
                            4 => list_row(ui, false, "Row", "", "Row"),
                            5 => crate::ui::window_chrome::caption_button(
                                ui,
                                "Minimize window",
                                crate::ui::design::Icon::WindowMinimize,
                                32.0,
                                false,
                                crate::ui::design::Palette::of(ui),
                            ),
                            _ => crate::ui::design::flat(ui.checkbox(&mut false, "Check box")),
                        };
                    });
                    edge_sweep(ctx);
                });
                count = output
                    .shapes
                    .iter()
                    .filter(
                        |clipped| matches!(&clipped.shape, Shape::Mesh(mesh) if !mesh.is_empty()),
                    )
                    .count();
            }
            count
        };
        assert!(glints(0) > 0);
        assert!(glints(1) > 0);
        for flat in 2..7 {
            // The window control draws its own icon as one mesh.
            assert_eq!(glints(flat), usize::from(flat == 5), "control {flat}");
        }
    }

    #[test]
    fn the_logo_light_is_strongest_at_the_pointer_and_uses_the_look() {
        use crate::ui::{
            design::look::{Look, Preset},
            preferences::Theme,
        };
        let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(160.0, 32.0));
        for preset in Preset::ALL {
            for theme in [Theme::Dark, Theme::Light] {
                let look = Look {
                    preset,
                    ..Look::default()
                };
                let p = look.palette(theme);
                assert_eq!(p.hues, preset.colors());
                // The name stays readable where the light behind it is strongest.
                for step in 0..=20 {
                    let distance = 9.0 / (rect.width() * 0.62) + step as f32 / 20.0;
                    let light = light_color(p.hues, distance, 1.0);
                    for ground in [p.panel, p.bar_glow] {
                        let contrast = super::super::look::contrast(p.text, ground.blend(light));
                        assert!(contrast > 3.0, "{preset:?} {contrast}");
                    }
                }
            }
        }
        let light = pos2(40.0, 31.0);
        let hues = Preset::Sunset.colors();
        let Shape::Mesh(mesh) = glow(rect, 8.0, light, hues, 1.0) else {
            panic!("not a mesh");
        };
        assert!(mesh.is_valid());
        let brightest = mesh.vertices.iter().max_by_key(|vertex| vertex.color.a());
        assert!(brightest.unwrap().pos.distance(light) < 2.0);
        assert!(
            mesh.vertices
                .iter()
                .all(|v| rect.expand(1.0).contains(v.pos))
        );
    }
}
