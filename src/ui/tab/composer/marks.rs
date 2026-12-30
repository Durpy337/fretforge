//! The tempo, time signature and key signature boxes, opened from their marks on the score.
use eframe::egui::{Context, DragValue, Key, Rect, Ui};
use fretforge::{
    edit::{self, KeyRange, Loss},
    music::{self, Meter, Tick},
};

use super::{FretForge, choices};
use crate::ui::{
    design::{self, Action, Type},
    tab::viewport::ScoreMark,
};

const WIDTH: f32 = 300.0;
const COMMON: [(u8, u8); 4] = [(4, 4), (3, 4), (6, 8), (7, 8)];

pub(super) struct MarkBox {
    /// The mark that was clicked. Without one, the box opens at the cursor.
    anchor: Option<Rect>,
    kind: Kind,
}

enum Kind {
    Tempo {
        tick: Tick,
        text: String,
        shown: bool,
        /// The last measure when only a stretch changes.
        last: u32,
        onward: bool,
    },
    Meter {
        measure: u32,
        meter: Meter,
        other: bool,
        onward: bool,
        /// What would be lost, once that is known.
        loss: Option<Loss>,
    },
    Key {
        measure: u32,
        key: music::Key,
        range: KeyRange,
    },
}

enum Answer {
    Cancel,
    Apply,
    Editor,
}

/// The tempo typed as beats per minute, in thousandths.
fn parse(text: &str) -> Option<u32> {
    let bpm: f64 = text.trim().replace(',', ".").parse().ok()?;
    (1.0..=1000.0)
        .contains(&bpm)
        .then(|| (bpm * 1000.0).round() as u32)
}

impl FretForge {
    pub(super) fn open_mark(&mut self, mark: ScoreMark, anchor: Option<Rect>) {
        let Some(song) = self.session.document.as_ref().map(|doc| &doc.project.song) else {
            return;
        };
        let kind = match mark {
            ScoreMark::Tempo(tick) => {
                let speed = song
                    .tempos
                    .iter()
                    .rfind(|tempo| tempo.tick <= tick)
                    .map_or(120_000, |tempo| tempo.milli_bpm);
                Kind::Tempo {
                    tick,
                    text: (f64::from(speed) / 1000.0).to_string(),
                    shown: false,
                    last: edit::place_at(&edit::starts(song), tick).measure,
                    onward: true,
                }
            }
            ScoreMark::Key(measure) => {
                let Some(bar) = song.measures.get(measure) else {
                    return;
                };
                Kind::Key {
                    measure: measure as u32,
                    key: bar.key,
                    range: KeyRange::NextChange,
                }
            }
            ScoreMark::Meter(measure) => {
                let Some(bar) = song.measures.get(measure) else {
                    return;
                };
                let meter = bar.meter;
                Kind::Meter {
                    measure: measure as u32,
                    meter,
                    other: !COMMON.contains(&(meter.beats, meter.denominator)),
                    onward: true,
                    loss: None,
                }
            }
        };
        self.session.composer.mark = Some(MarkBox { anchor, kind });
    }

    /// The tempo box for the measures `from` to `last`. Several measures change on their own.
    pub(super) fn open_tempo_box(&mut self, from: u32, to: u32) {
        let start = self.session.playback.timeline().starts().get(from as usize);
        let Some(tick) = start.copied() else {
            return;
        };
        self.open_mark(ScoreMark::Tempo(tick), None);
        if let Some(MarkBox {
            kind: Kind::Tempo { last, onward, .. },
            ..
        }) = &mut self.session.composer.mark
        {
            (*last, *onward) = (to, from == to);
        }
    }

    /// Whether a box is open that takes the keyboard.
    pub(in crate::ui) fn composer_box_open(&self) -> bool {
        self.composing() && self.session.composer.mark.is_some()
    }

    pub(super) fn mark_box(&mut self, ctx: &Context, score: Rect) {
        let Some(mut open) = self.session.composer.mark.take() else {
            return;
        };
        let anchor = open
            .anchor
            .or(self.session.composer.viewport.edit_rect)
            .unwrap_or(Rect::from_min_size(score.min, Default::default()));
        let timeline = self.session.playback.timeline();
        let height = match &open.kind {
            Kind::Tempo { onward, .. } => 212.0 + if *onward { 0.0 } else { 34.0 },
            Kind::Meter { .. } => 250.0,
            Kind::Key { .. } => 330.0,
        };
        let answer = choices::panel_below(ctx, score, anchor, (WIDTH, height), |ui| {
            let answer = match &mut open.kind {
                Kind::Tempo {
                    tick,
                    text,
                    shown,
                    last,
                    onward,
                } => {
                    let position = timeline.position(*tick as f64);
                    let from = position.as_ref().map_or(0, |at| at.measure as u32);
                    let count = timeline.starts().len().saturating_sub(1) as u32;
                    let heading = position.map_or_else(
                        || "Tempo".into(),
                        |at| match at.beat {
                            0 => format!("Tempo from measure {}", at.measure + 1),
                            beat => {
                                format!("Tempo from measure {}, beat {}", at.measure + 1, beat + 1)
                            }
                        },
                    );
                    let stretch = (from, count, last, onward);
                    tempo(ui, &heading, text, shown, stretch)
                }
                Kind::Meter {
                    measure,
                    meter,
                    other,
                    onward,
                    loss,
                } => meter_fields(ui, *measure, meter, other, onward, loss),
                Kind::Key {
                    measure,
                    key,
                    range,
                } => key_fields(ui, *measure, key, range),
            };
            if ui.input(|input| input.key_pressed(Key::Escape)) {
                return Some(Answer::Cancel);
            }
            answer
        });
        match answer {
            None => self.session.composer.mark = Some(open),
            Some(Answer::Cancel) => {}
            Some(Answer::Editor) => self.open_tempo_editor(),
            Some(Answer::Apply) => self.apply_mark(ctx, open),
        }
    }

    fn apply_mark(&mut self, ctx: &Context, mut open: MarkBox) {
        match &mut open.kind {
            Kind::Tempo {
                tick,
                text,
                last,
                onward,
                ..
            } => {
                if let Some(speed) = parse(text) {
                    let (tick, last, onward) = (*tick, *last as usize, *onward);
                    self.edit(ctx, |history, project, _, _| {
                        let end = edit::starts(&project.song).get(last + 1).copied();
                        match end.filter(|end| !onward && *end > tick) {
                            Some(end) => history.set_tempo_between(project, (tick, end), speed),
                            None => history.set_tempo(project, tick, speed),
                        }
                    });
                }
            }
            Kind::Key {
                measure,
                key,
                range,
            } => {
                let (measure, key, range) = (*measure, *key, *range);
                self.edit(ctx, |history, project, _, _| {
                    history.set_key(project, measure, key, range)
                });
            }
            Kind::Meter {
                measure,
                meter,
                onward,
                loss,
                ..
            } => {
                let (measure, meter, onward, sure) = (*measure, *meter, *onward, loss.is_some());
                let result = self.edit(ctx, |history, project, _, places| {
                    history.set_meter(project, measure, meter, onward, sure, places)
                });
                if let Some(found) = result.filter(|found| found.any() && !sure) {
                    *loss = Some(found);
                    self.session.composer.mark = Some(open);
                }
            }
        }
    }
}

fn answers(ui: &mut Ui, apply: &str, ready: bool) -> Option<Answer> {
    let mut answer = None;
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        let width = design::share(ui, 2);
        if design::action_sized(ui, "Cancel", Action::Secondary, width).clicked() {
            answer = Some(Answer::Cancel);
        }
        let button = ui.add_enabled_ui(ready, |ui| {
            design::action_sized(ui, apply, Action::Primary, width)
        });
        if button.inner.clicked() {
            answer = Some(Answer::Apply);
        }
    });
    answer
}

fn tempo(
    ui: &mut Ui,
    heading: &str,
    text: &mut String,
    shown: &mut bool,
    (from, count, last, onward): (u32, u32, &mut u32, &mut bool),
) -> Option<Answer> {
    ui.label(Type::Button.text(heading));
    let mut accept = false;
    ui.horizontal(|ui| {
        let label = ui.label("Beats per minute");
        let output = design::text_field(text)
            .desired_width(ui.available_width() - 8.0)
            .show(ui);
        let field = output.response.labelled_by(label.id);
        if !*shown {
            field.request_focus();
            // Typing replaces the old number.
            let mut state = output.state;
            let all = eframe::egui::text::CCursorRange::two(
                eframe::egui::text::CCursor::new(0),
                eframe::egui::text::CCursor::new(text.chars().count()),
            );
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), field.id);
            *shown = true;
        }
        accept = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        if accept && parse(text).is_none() {
            field.request_focus();
        }
    });
    let ready = parse(text).is_some();
    if !ready {
        ui.label(Type::Secondary.text("Type a number from 1 to 1000."));
    }
    let ranges = [(true, "Until next change"), (false, "Only some measures")];
    design::choices(ui, onward, &ranges);
    if !*onward {
        ui.horizontal(|ui| {
            let label = ui.label(format!("From measure {} to the end of", from + 1));
            let mut number = *last + 1;
            ui.add(
                DragValue::new(&mut number)
                    .range(from + 1..=count)
                    .speed(0.1),
            )
            .labelled_by(label.id);
            *last = number - 1;
        });
    }
    let width = ui.available_width();
    if design::wide_button(ui, "Tempo editor\u{2026}", width).clicked() {
        return Some(Answer::Editor);
    }
    let answer = answers(ui, "Apply", ready);
    if accept && ready {
        return Some(Answer::Apply);
    }
    answer
}

fn meter_fields(
    ui: &mut Ui,
    measure: u32,
    meter: &mut Meter,
    other: &mut bool,
    onward: &mut bool,
    loss: &mut Option<Loss>,
) -> Option<Answer> {
    let before = (*meter, *onward);
    let number = measure + 1;
    ui.label(Type::Button.text(format!("Time signature at measure {number}")));
    let mut choice = if *other {
        (0, 0)
    } else {
        (meter.beats, meter.denominator)
    };
    let options = [
        (COMMON[0], "4/4"),
        (COMMON[1], "3/4"),
        (COMMON[2], "6/8"),
        (COMMON[3], "7/8"),
        ((0, 0), "Other"),
    ];
    if design::choices(ui, &mut choice, &options) {
        *other = choice == (0, 0);
        if !*other {
            (meter.beats, meter.denominator) = choice;
        }
    }
    if *other {
        ui.horizontal(|ui| {
            let label = ui.label("Beats");
            ui.add(DragValue::new(&mut meter.beats).range(1..=32).speed(0.1))
                .labelled_by(label.id);
            ui.label("Note value");
            let units = [(2, "2"), (4, "4"), (8, "8"), (16, "16")];
            design::choices(ui, &mut meter.denominator, &units);
        });
    }
    let only = format!("Only measure {number}");
    design::choices(ui, onward, &[(true, "Until next change"), (false, &only)]);
    if before != (*meter, *onward) {
        *loss = None;
    }
    if let Some(loss) = loss {
        ui.label(warning(*loss));
        return answers(ui, "Change anyway", true);
    }
    answers(ui, "Apply", true)
}

/// Keys from the most flats to the most sharps, five in a row.
fn key_fields(
    ui: &mut Ui,
    measure: u32,
    key: &mut music::Key,
    range: &mut KeyRange,
) -> Option<Answer> {
    ui.label(Type::Button.text(format!("Key signature at measure {}", measure + 1)));
    design::choices(ui, &mut key.minor, &[(false, "Major"), (true, "Minor")]);
    let all: Vec<i8> = (-music::Key::MOST..=music::Key::MOST).collect();
    for row in all.chunks(5) {
        let names: Vec<_> = row
            .iter()
            .map(|&sharps| {
                let minor = key.minor;
                (sharps, music::Key { sharps, minor }.tonic())
            })
            .collect();
        let options: Vec<_> = names.iter().map(|(key, name)| (*key, &**name)).collect();
        design::choices(ui, &mut key.sharps, &options);
    }
    ui.label(Type::Secondary.text(summary(*key)));
    let ranges = [
        (KeyRange::NextChange, "Until next change"),
        (KeyRange::WholeSong, "Whole song"),
    ];
    design::choices(ui, range, &ranges);
    answers(ui, "Apply", true)
}

/// Such as "E minor: 1 sharp".
fn summary(key: music::Key) -> String {
    let signs = usize::from(key.sharps.unsigned_abs());
    let signs = match key.sharps {
        0 => "no sharps or flats".into(),
        1.. => design::count(signs, "sharp"),
        _ => design::count(signs, "flat"),
    };
    format!("{}: {signs}", key.title())
}

fn warning(loss: Loss) -> String {
    let mut parts = Vec::new();
    let fits = |count: usize, noun: &str, verb: &str| {
        format!("{} will be {verb}", design::count(count, noun))
    };
    if loss.notes > 0 {
        parts.push(fits(loss.notes, "note", "removed"));
    }
    if loss.shortened > 0 {
        parts.push(fits(loss.shortened, "note", "shortened"));
    }
    if loss.sync_points > 0 {
        parts.push(fits(loss.sync_points, "sync point", "removed"));
    }
    format!(
        "Not everything fits: {}. Undo brings it back.",
        parts.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tempos_and_warnings_read_naturally() {
        assert_eq!(parse(" 92,5 "), Some(92_500));
        assert_eq!(parse("0"), None);
        assert_eq!(parse("fast"), None);
        assert_eq!(parse("NaN"), None);
        assert_eq!(
            warning(Loss {
                notes: 1,
                shortened: 2,
                sync_points: 0
            }),
            "Not everything fits: 1 note will be removed, 2 notes will be shortened. Undo brings it back."
        );
    }
}
