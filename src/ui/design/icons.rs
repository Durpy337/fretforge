//! Native strokes on Lucide's 24-unit grid. Shapes carry no app actions.

use std::sync::Arc;

use eframe::egui::{
    Color32, Mesh, Painter, Pos2, Shape, Stroke,
    cache::{ComputerMut, FrameCache},
    epaint::{TessellationOptions, Tessellator},
    pos2, vec2,
};

#[path = "icon_paths.rs"]
mod data;

#[derive(Clone, Copy, Hash)]
pub(crate) enum Icon {
    House,
    Library,
    Community,
    Guitar,
    Composer,
    Mixer,
    Sync,
    Settings,
    New,
    Open,
    Save,
    Import,
    Search,
    Project,
    Play,
    Pause,
    Stop,
    Previous,
    Next,
    Back,
    Forward,
    Speed,
    Volume,
    Mute,
    Loop,
    Training,
    CountIn,
    Sections,
    Bookmark,
    Fretboard,
    Tuning,
    Video,
    Restore,
    Sun,
    Moon,
    Zoom,
    Focus,
    Close,
    WindowMinimize,
    WindowMaximize,
    WindowRestore,
    Plus,
    Expand,
    Collapse,
    Left,
    Right,
    Check,
    Warning,
    Error,
    Info,
    Panel,
    Score,
    More,
    Metronome,
    Help,
    Undo,
    Redo,
    Trash,
    Brand,
}

impl Icon {
    pub fn paint(self, painter: &Painter, center: Pos2, size: f32, color: Color32) {
        self.paint_with_stroke(painter, center, size, color, 1.8);
    }

    pub fn paint_with_stroke(
        self,
        painter: &Painter,
        center: Pos2,
        size: f32,
        color: Color32,
        stroke: f32,
    ) {
        let key = IconMesh {
            icon: self,
            x: center.x.to_bits(),
            y: center.y.to_bits(),
            size: size.to_bits(),
            stroke: stroke.to_bits(),
            scale: painter.pixels_per_point().to_bits(),
            color,
        };
        let mesh = painter.ctx().memory_mut(|memory| {
            memory
                .caches
                .cache::<FrameCache<Arc<Mesh>, Tessellate>>()
                .get(key)
        });
        painter.add(Shape::Mesh(mesh));
    }
}

#[derive(Clone, Copy, Hash)]
struct IconMesh {
    icon: Icon,
    x: u32,
    y: u32,
    size: u32,
    stroke: u32,
    scale: u32,
    color: Color32,
}

#[derive(Default)]
struct Tessellate;

impl ComputerMut<IconMesh, Arc<Mesh>> for Tessellate {
    fn compute(&mut self, key: IconMesh) -> Arc<Mesh> {
        let center = pos2(f32::from_bits(key.x), f32::from_bits(key.y));
        let scale = f32::from_bits(key.size) / 24.0;
        let radius = scale * f32::from_bits(key.stroke) / 2.0;
        let mut mesh = Mesh::default();
        if matches!(key.icon, Icon::Brand) {
            brand_mesh(&mut mesh, center, scale, key.color);
            return Arc::new(mesh);
        }
        let mut tess = Tessellator::new(
            f32::from_bits(key.scale),
            TessellationOptions::default(),
            [1, 1],
            Vec::new(),
        );
        for segment in data::paths(key.icon) {
            let points: Vec<_> = segment
                .iter()
                .map(|&(x, y)| center + vec2(x - 12.0, y - 12.0) * scale)
                .collect();
            round_path(&points, radius, key.color, |shape| {
                tess.tessellate_shape(shape, &mut mesh)
            });
        }
        Arc::new(mesh)
    }
}

/// Split at sharp turns before egui can extend a miter past the artwork.
/// The round cap at the split supplies the SVG-style rounded join.
fn round_path(points: &[Pos2], radius: f32, color: Color32, mut emit: impl FnMut(Shape)) {
    let Some(&first) = points.first() else { return };
    let stroke = Stroke::new(radius * 2.0, color);
    if points.len() == 1 {
        emit(Shape::circle_filled(first, radius, color));
        return;
    }
    let closed = points.first() == points.last();
    let length = points.len() - usize::from(closed);
    if length < 2 {
        emit(Shape::circle_filled(first, radius, color));
        return;
    }
    let points = &points[..length];
    let sharp = |i: usize| {
        let prev = points[(i + length - 1) % length];
        let next = points[(i + 1) % length];
        let incoming = (points[i] - prev).normalized();
        let outgoing = (next - points[i]).normalized();
        incoming.dot(outgoing) < 0.5
    };
    let start = if closed {
        let Some(i) = (0..length).find(|&i| sharp(i)) else {
            emit(Shape::closed_line(points.to_vec(), stroke));
            return;
        };
        i
    } else {
        0
    };
    emit(Shape::circle_filled(points[start], radius, color));
    let mut span = vec![points[start]];
    for step in 1..length + usize::from(closed) {
        let index = (start + step) % length;
        let point = points[index];
        span.push(point);
        let last = step == length - usize::from(!closed);
        if last || sharp(index) {
            emit(Shape::line(
                std::mem::replace(&mut span, vec![point]),
                stroke,
            ));
            if !closed || !last {
                emit(Shape::circle_filled(point, radius, color));
            }
        }
    }
}

/// Outlines of the two letters in the logo.
pub(crate) const BRAND: [[(f32, f32); 6]; 2] = [
    [
        (1.0, 21.0),
        (7.0, 4.0),
        (24.0, 4.0),
        (22.0, 9.0),
        (11.0, 9.0),
        (7.0, 21.0),
    ],
    [
        (9.0, 24.0),
        (13.0, 12.0),
        (22.0, 12.0),
        (20.0, 17.0),
        (16.5, 17.0),
        (14.0, 24.0),
    ],
];

/// Original vector based on the approved slanted double-F concept.
pub(crate) fn brand(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    Icon::Brand.paint(painter, center, size, color);
}

fn brand_mesh(mesh: &mut Mesh, center: Pos2, scale: f32, color: Color32) {
    for shape in BRAND {
        // Each angular F is concave. Use a small indexed mesh to preserve its notch.
        let start = mesh.vertices.len() as u32;
        for (x, y) in shape {
            mesh.colored_vertex(center + vec2(x - 12.0, y - 13.0) * scale, color);
        }
        for [a, b, c] in [[0, 1, 4], [0, 4, 5], [1, 2, 3], [1, 3, 4]] {
            mesh.add_triangle(start + a, start + b, start + c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guitar_join_has_no_spike_at_the_headstock() {
        for scale in [1.0_f32, 1.25, 2.0] {
            let mesh = Tessellate.compute(IconMesh {
                icon: Icon::Guitar,
                x: 12.0_f32.to_bits(),
                y: 12.0_f32.to_bits(),
                size: 24.0_f32.to_bits(),
                stroke: 1.8_f32.to_bits(),
                scale: scale.to_bits(),
                color: Color32::WHITE,
            });
            assert!(!mesh.is_empty());
            for v in &mesh.vertices {
                // Source artwork occupies [2, 22]; allow the stroke and AA feather.
                assert!((0.4..=23.6).contains(&v.pos.x), "{:?}", v.pos);
                assert!((0.4..=23.6).contains(&v.pos.y), "{:?}", v.pos);
            }
        }
    }
}
