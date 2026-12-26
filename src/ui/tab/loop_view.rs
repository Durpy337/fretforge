//! Written projection of a practice loop and its independently draggable boundaries.
use eframe::egui::{Color32, Pos2, Rect, vec2};
use fretforge::music::Tick;

use super::layout::{Layout, Mode};
use crate::ui::design::Palette;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum Boundary {
    A,
    B,
}

impl Boundary {
    pub fn label(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum Appearance {
    Selected,
    Enabled,
    Suspended,
}

impl Appearance {
    pub(in crate::ui) fn line_color(self, palette: Palette) -> Color32 {
        match self {
            Self::Selected => palette.accent.gamma_multiply(0.65),
            Self::Enabled => palette.accent,
            Self::Suspended => palette.marker,
        }
    }

    pub(super) fn shade(self, palette: Palette) -> Color32 {
        palette.accent.gamma_multiply(match self {
            Self::Selected => 0.12,
            Self::Enabled => 0.19,
            Self::Suspended => 0.08,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Handle {
    pub edge: Boundary,
    pub anchor: Pos2,
    pub center: Pos2,
}

impl Handle {
    pub fn hit_rect(self) -> Rect {
        Rect::from_center_size(self.center, vec2(24.0, 22.0))
    }
}

#[derive(Clone, Copy)]
pub(in crate::ui) struct LoopView {
    pub range: Option<(Tick, Tick)>,
    pub edges: (Option<Tick>, Option<Tick>),
    pub appearance: Appearance,
}

impl LoopView {
    pub fn written(edges: (Option<Tick>, Option<Tick>), appearance: Appearance) -> Self {
        Self {
            range: edges.0.zip(edges.1).filter(|(a, b)| a < b),
            edges,
            appearance,
        }
    }

    pub fn adjusted(mut self, edge: Boundary, tick: Tick, end: Tick) -> Option<Self> {
        let edges = move_boundary(self.edges, edge, tick, end)?;
        self.range = match (self.range, edge) {
            (Some((_, b)), Boundary::A) if self.edges.1.is_none() => {
                (tick < b).then_some((tick, b))
            }
            (Some((a, _)), Boundary::B) if self.edges.0.is_none() => {
                (a < tick).then_some((a, tick))
            }
            _ => edges.0.zip(edges.1),
        };
        self.edges = edges;
        Some(self)
    }

    pub(super) fn handles(
        self,
        layout: &Layout,
        bounds: Rect,
    ) -> impl Iterator<Item = Handle> + '_ {
        [(Boundary::A, self.edges.0), (Boundary::B, self.edges.1)]
            .into_iter()
            .filter_map(move |(edge, tick)| {
                let tick = tick?;
                let lookup = if edge == Boundary::B {
                    tick.saturating_sub(1)
                } else {
                    tick
                };
                let index = layout.measure_at(lookup as f64);
                let measure = layout.measures.get(index)?;
                let system = &layout.systems[measure.system];
                let pos = eframe::egui::pos2(
                    edge_x(layout, index, tick),
                    system.top + system.height - 8.0,
                );
                let left = bounds.left()
                    + if layout.options.mode == Mode::Horizontal {
                        layout.gutter
                    } else {
                        0.0
                    };
                (pos.x >= left - 1.0 && pos.x <= bounds.right() && bounds.y_range().contains(pos.y))
                    .then(|| Handle {
                        edge,
                        anchor: pos,
                        center: label_center(edge, pos, bounds),
                    })
            })
    }
}

pub(in crate::ui) fn move_boundary(
    mut edges: (Option<Tick>, Option<Tick>),
    edge: Boundary,
    tick: Tick,
    end: Tick,
) -> Option<(Option<Tick>, Option<Tick>)> {
    match edge {
        Boundary::A if tick < end && edges.1.is_none_or(|b| tick < b) => edges.0 = Some(tick),
        Boundary::B if tick > 0 && tick <= end && edges.0.is_none_or(|a| tick > a) => {
            edges.1 = Some(tick)
        }
        _ => return None,
    }
    Some(edges)
}

pub(super) fn edge_x(layout: &Layout, index: usize, tick: Tick) -> f32 {
    let measure = &layout.measures[index];
    let start = layout.starts[index];
    let end = layout.starts[index + 1];
    if tick <= start {
        measure.x
    } else if tick >= end {
        measure.x + measure.width
    } else {
        measure.x_at(tick as f64, start, end, 6.0 * layout.metrics.unit)
    }
}

fn label_center(edge: Boundary, anchor: Pos2, bounds: Rect) -> Pos2 {
    let spacing = 14.0;
    let left = bounds.left() + spacing;
    let right = (bounds.right() - spacing).max(left);
    // Reserve room for the other handle even when the two boundaries share a pixel.
    let x = match edge {
        Boundary::A => (anchor.x - spacing).clamp(left, (right - 2.0 * spacing).max(left)),
        Boundary::B => (anchor.x + spacing).clamp((left + 2.0 * spacing).min(right), right),
    };
    Pos2::new(x, anchor.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_loop_handles_have_distinct_hit_targets_at_viewport_edges() {
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 100.0));
        for x in [0.0, 2.0, 200.0, 398.0, 400.0] {
            let anchor = Pos2::new(x, 70.0);
            let make = |edge| Handle {
                edge,
                anchor,
                center: label_center(edge, anchor, bounds),
            };
            let a = make(Boundary::A).hit_rect();
            let b = make(Boundary::B).hit_rect();
            assert!(bounds.contains_rect(a) && bounds.contains_rect(b));
            assert!(!a.intersects(b));
        }
    }

    #[test]
    fn handle_changes_keep_b_exclusive_and_never_invert() {
        let edges = (Some(100), Some(225));
        assert_eq!(
            move_boundary(edges, Boundary::A, 224, 300),
            Some((Some(224), Some(225)))
        );
        assert_eq!(move_boundary(edges, Boundary::A, 225, 300), None);
        assert_eq!(move_boundary(edges, Boundary::B, 100, 300), None);
        assert_eq!(
            move_boundary(edges, Boundary::B, 300, 300),
            Some((Some(100), Some(300)))
        );
        assert_eq!(move_boundary(edges, Boundary::B, 301, 300), None);
    }
}
