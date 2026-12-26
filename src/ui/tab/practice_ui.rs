//! Shared controls and labels for local and recording practice.
use eframe::egui::{self, Ui};
use fretforge::{
    audio::{practice::Trainer, repeats::PlaybackMap},
    music::Tick,
    transport::Timeline,
};

use crate::ui::design::{self, Type};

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

pub(in crate::ui) fn loop_summary(
    ui: &mut Ui,
    a: &str,
    b: &str,
    authored: Option<f64>,
    media: Option<f64>,
    speed: f64,
) {
    design::card(ui, |ui| {
        ui.label(Type::Body.text(format!("Start A   {a}")));
        ui.label(Type::Body.text(format!("End B     {b}")));
        if let Some(authored) = authored {
            let base = media.unwrap_or(authored);
            ui.small(if let Some(media) = media {
                format!(
                    "{} authored · {} recording",
                    duration(authored),
                    duration(media)
                )
            } else {
                format!("{} authored", duration(authored))
            });
            if let Some(seconds) = effective_duration(base, speed)
                && (speed - 1.0).abs() > 1e-6
            {
                ui.small(format!(
                    "{} at {:.0}% speed",
                    duration(seconds),
                    speed * 100.0
                ));
            }
        }
    });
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
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::DragValue::new(&mut setup.start_percent)
                .range(25..=200)
                .prefix("Starting speed ")
                .suffix("%"),
        );
        ui.add(
            egui::DragValue::new(&mut setup.target_percent)
                .range(setup.start_percent..=200)
                .prefix("Target speed ")
                .suffix("%"),
        );
    });
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::DragValue::new(&mut setup.increment)
                .range(1..=175)
                .prefix("Speed increment ")
                .suffix("%"),
        );
        ui.add(
            egui::DragValue::new(&mut setup.repetitions)
                .range(1..=100)
                .prefix("Repetitions per stage "),
        );
    });
    design::checkbox(ui, &mut setup.stop_at_target, "Stop at target");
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
    fn effective_duration_scales_only_the_score_or_media_interval() {
        assert_eq!(effective_duration(6.25, 0.25), Some(25.0));
        assert_eq!(effective_duration(6.25, 1.0), Some(6.25));
        assert_eq!(effective_duration(6.25, 2.0), Some(3.125));
        assert_eq!(effective_duration(6.25, 0.0), None);
        assert_eq!(duration(61.25), "1:01.250");
    }
}
