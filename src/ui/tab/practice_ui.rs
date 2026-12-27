//! Shared controls and labels for local and recording practice.
use eframe::egui::{self, Ui};
use fretforge::{
    audio::{practice::Trainer, repeats::PlaybackMap},
    music::{Song, Tick},
    transport::Timeline,
};

use super::loop_view::Boundary;
use crate::ui::design::{self, Palette, Type, spacing};

pub(in crate::ui) fn boundary_label(
    timeline: &Timeline,
    order: Option<&PlaybackMap>,
    tick: Option<Tick>,
    exclusive: bool,
) -> String {
    let Some(tick) = tick else {
        return "Not set".into();
    };
    let end = order.map_or_else(|| timeline.end(), PlaybackMap::expanded_end_tick);
    if tick == end {
        return "Song end".into();
    }
    if let Some(order) = order {
        let point = tick.saturating_sub(Tick::from(exclusive));
        let occurrences = order.occurrences();
        let index = occurrences
            .partition_point(|bar| bar.expanded_start <= point)
            .saturating_sub(1);
        if let Some(bar) = occurrences.get(index) {
            let offset = tick.saturating_sub(bar.expanded_start);
            let passes = order.occurrences_for_measure(bar.measure);
            let pass = passes.partition_point(|&other| other < index) + 1;
            let mut label = if exclusive && offset == bar.length {
                format!("Measure {} end", bar.measure + 1)
            } else {
                written_label(timeline, bar.written_start + offset)
            };
            if passes.len() > 1 {
                label.push_str(&format!(" · pass {pass}/{}", passes.len()));
            }
            return label;
        }
    }
    written_label(timeline, tick)
}

pub(in crate::ui) fn written_label(timeline: &Timeline, tick: Tick) -> String {
    timeline.position(tick as f64).map_or_else(
        || "Unavailable".into(),
        |pos| format!("Measure {} · Beat {}", pos.measure + 1, pos.beat + 1),
    )
}

/// Guitarists count from the highest string, so the lowest string has the highest number.
/// `index` is the stored position, counted from the lowest string.
pub(in crate::ui) fn string_number(strings: usize, index: usize) -> usize {
    strings.saturating_sub(index).max(1)
}

/// Lengths of the selected range. `media` is present for a synchronized recording.
pub(in crate::ui) struct Lengths {
    pub authored: Option<f64>,
    pub media: Option<f64>,
    pub speed: f64,
}

/// Shows both boundaries side by side and returns the one the user asked to set.
pub(in crate::ui) fn loop_range(
    ui: &mut Ui,
    a: &str,
    b: &str,
    lengths: &Lengths,
) -> Option<Boundary> {
    let mut set = None;
    ui.columns(2, |columns| {
        for (ui, (edge, title, place)) in columns
            .iter_mut()
            .zip([(Boundary::A, "Start A", a), (Boundary::B, "End B", b)])
        {
            ui.label(Type::Secondary.text(title).color(Palette::of(ui).secondary));
            ui.add(egui::Label::new(Type::Button.text(place)).wrap())
                .on_hover_text(place);
            let label = format!("Set {}", edge.label());
            if design::wide_button(ui, &label, ui.available_width())
                .on_hover_text("Uses the selected note, or the playhead when nothing is selected.")
                .clicked()
            {
                set = Some(edge);
            }
        }
    });
    if let Some(authored) = lengths.authored {
        let mut text = lengths.media.map_or_else(
            || format!("{} authored", duration(authored)),
            |media| {
                format!(
                    "{} authored · {} recording",
                    duration(authored),
                    duration(media)
                )
            },
        );
        let speed = lengths.speed;
        if let Some(seconds) = effective_duration(lengths.media.unwrap_or(authored), speed)
            && (speed - 1.0).abs() > 1e-6
        {
            text.push_str(&format!(
                " · {} at {:.0}% speed",
                duration(seconds),
                speed * 100.0
            ));
        }
        ui.small(text);
    }
    set
}

pub(in crate::ui) enum Pick {
    /// Selection on the score was just turned on, so the popover should make room for it.
    OnTab,
    Measure,
    Song,
    Clear,
    Range(Tick, Tick),
}

/// The quick ways to choose a loop, shared by local and recording practice.
pub(in crate::ui) fn loop_picker(
    ui: &mut Ui,
    song: &Song,
    timeline: &Timeline,
    selecting: &mut bool,
) -> Option<Pick> {
    let mut pick = None;
    let half = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
    ui.horizontal(|ui| {
        let select = ui
            .add_sized(
                [half, spacing::COMPACT_CONTROL],
                egui::Button::new(Type::Button.text("Select on tab")).selected(*selecting),
            )
            .on_hover_text(
                "Drag across the tab, or click A and then B. Turn off to seek normally.",
            );
        let on = *selecting;
        select.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, "Select on tab")
        });
        if select.clicked() {
            *selecting = !*selecting;
            if *selecting {
                pick = Some(Pick::OnTab);
            }
        }
        if design::wide_button(ui, "Clear", half).clicked() {
            pick = Some(Pick::Clear);
        }
    });
    ui.horizontal(|ui| {
        if design::wide_button(ui, "Loop measure", half).clicked() {
            pick = Some(Pick::Measure);
        }
        if design::wide_button(ui, "Loop song", half).clicked() {
            pick = Some(Pick::Song);
        }
    });
    ui.collapsing("Loop section", |ui| {
        let starts = timeline.starts();
        let mut sections = song
            .measures
            .iter()
            .enumerate()
            .filter_map(|(i, m)| Some((i, m.section.as_deref()?)))
            .peekable();
        if sections.peek().is_none() {
            ui.weak("This song has no sections.");
        }
        while let Some((i, name)) = sections.next() {
            let label = format!("{name} · M{}", i + 1);
            let end = sections
                .peek()
                .map_or(timeline.end(), |(next, _)| starts[*next]);
            if design::list_row(ui, false, name, &format!("M{}", i + 1), &label).clicked() {
                pick = Some(Pick::Range(starts[i], end));
            }
        }
    });
    pick
}

/// The count-in before each repeat. Every source and both menus edit this one value.
pub(in crate::ui) fn repeat_count(ui: &mut Ui, measures: &mut u8) -> bool {
    ui.label(Type::Body.text("Count-in before each repeat"));
    design::choices(ui, measures, &MEASURES)
}

pub(in crate::ui) const MEASURES: [(u8, &str); 4] = [
    (0, "Off"),
    (1, "1 measure"),
    (2, "2 measures"),
    (4, "4 measures"),
];

pub(in crate::ui) fn rest_field<N: egui::emath::Numeric>(ui: &mut Ui, rest: &mut N) -> bool {
    design::field_row(ui, "Rest between repetitions", |ui| {
        ui.add(
            egui::DragValue::new(rest)
                .range(0.0..=30.0)
                .speed(0.1)
                .suffix(" s"),
        )
    })
    .changed()
}

pub(in crate::ui) fn effective_duration(seconds: f64, speed: f64) -> Option<f64> {
    (seconds.is_finite() && seconds >= 0.0 && speed.is_finite() && speed > 0.0)
        .then(|| seconds / speed)
}

fn duration(seconds: f64) -> String {
    if seconds < 60.0 {
        format!("{seconds:.3} s")
    } else {
        let ms = (seconds * 1000.0).round() as u64;
        format!("{}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
    }
}

pub(in crate::ui) fn trainer_fields(ui: &mut Ui, setup: &mut Trainer) {
    let floor = setup.start_percent;
    for (label, value, range, suffix) in [
        ("Starting speed", &mut setup.start_percent, 25..=200, "%"),
        ("Target speed", &mut setup.target_percent, floor..=200, "%"),
        ("Speed increment", &mut setup.increment, 1..=175, "%"),
        ("Repetitions per stage", &mut setup.repetitions, 1..=100, ""),
    ] {
        design::field_row(ui, label, |ui| {
            ui.add(egui::DragValue::new(value).range(range).suffix(suffix))
        });
    }
    design::switch_row(
        ui,
        &mut setup.stop_at_target,
        "Stop at target",
        "Stop playback after the last repetition at the target speed.",
    );
}

pub(in crate::ui) fn advanced_tick(
    ui: &mut Ui,
    name: &str,
    tick: &mut Option<Tick>,
    range: std::ops::RangeInclusive<Tick>,
) {
    ui.horizontal(|ui| {
        if let Some(value) = tick {
            ui.add(
                egui::DragValue::new(value)
                    .range(range)
                    .prefix(format!("{name} tick ")),
            );
        } else if ui.button(format!("Set {name} tick")).clicked() && !range.is_empty() {
            *tick = Some(*range.start());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lowest_string_has_the_highest_number() {
        assert_eq!(string_number(7, 0), 7);
        assert_eq!(string_number(7, 6), 1);
        assert_eq!(string_number(6, 0), 6);
        assert_eq!(string_number(4, 0), 4);
    }

    #[test]
    fn effective_duration_scales_only_the_score_or_media_interval() {
        assert_eq!(effective_duration(6.25, 0.25), Some(25.0));
        assert_eq!(effective_duration(6.25, 1.0), Some(6.25));
        assert_eq!(effective_duration(6.25, 2.0), Some(3.125));
        assert_eq!(effective_duration(6.25, 0.0), None);
        assert_eq!(duration(61.25), "1:01.250");
    }
}
