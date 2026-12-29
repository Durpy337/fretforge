//! Practice tuning configuration and an opt-in visual arrangement preview.
use std::{collections::BTreeMap, sync::LazyLock, time::Duration};

use eframe::egui::{self, Align, DragValue, Layout, ScrollArea, Stroke, Ui, vec2};
use fretforge::{
    arrangement::{self, Conversion, Mode, Target},
    import::workflow::Worker,
    music::{EventKind, InstrumentPreset, Pitch, Song, Track, Tuning, ValidationError},
    project::Arrangement,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::ui::design::{self, Action, Palette, Status, Type, spacing};

/// The narrowest and widest string box. Either is wide enough for a name such as `F#1`.
const STRING_WIDTH: (f32, f32) = (34.0, 42.0);
/// Two columns need at least this much room.
const TWO_COLUMNS: f32 = 560.0;

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
pub(in crate::ui) struct Settings {
    profile: InstrumentPreset,
    /// What each string box holds, which may be half typed.
    #[serde(with = "string_list")]
    strings: Vec<String>,
    frets: u16,
    capo: u16,
    span: u16,
}

/// The preferences keep the open strings as one line of text.
mod string_list {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(strings: &[String], to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&strings.join(" "))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<String>, D::Error> {
        Ok(super::split(&String::deserialize(from)?))
    }
}

fn split(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || c == ',')
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

impl Default for Settings {
    fn default() -> Self {
        let mut config = Self {
            profile: InstrumentPreset::Guitar6,
            strings: Vec::new(),
            frets: 22,
            capo: 0,
            span: 4,
        };
        config.load_preset(0);
        config
    }
}

impl Settings {
    pub(in crate::ui) fn suggested_title(&self) -> String {
        let tuning = self.preset_name().unwrap_or("Custom tuning");
        if self.capo == 0 {
            format!("{} · {tuning}", self.profile.label())
        } else {
            format!("{} · {tuning} · capo {}", self.profile.label(), self.capo)
        }
    }

    fn preset_name(&self) -> Option<&'static str> {
        arrangement::presets(self.profile)
            .iter()
            .find(|preset| pitch_names(&preset.tuning(self.profile), 0) == self.strings)
            .map(|preset| preset.name)
    }

    pub(in crate::ui) fn show(&mut self, ui: &mut Ui) {
        let before = self.profile;
        list(ui, "Instrument", before.label(), |ui| {
            for profile in InstrumentPreset::ALL {
                design::option(ui, &mut self.profile, profile, profile.label());
            }
        });
        if before != self.profile {
            self.load_preset(0);
        }
        let presets = arrangement::presets(self.profile);
        if !presets.is_empty() {
            let current = self.preset_name();
            let mut choice = None;
            list(ui, "Tuning", current.unwrap_or("Custom tuning"), |ui| {
                for (i, preset) in presets.iter().enumerate() {
                    let selected = current == Some(preset.name);
                    if design::flat(ui.selectable_label(selected, preset.name)).clicked() {
                        choice = Some(i);
                    }
                }
            });
            if let Some(i) = choice {
                self.load_preset(i);
            }
        }
        ui.add_space(spacing::XS);
        self.string_boxes(ui);
        ui.add_space(spacing::XS);
        ui.columns(3, |columns| {
            let numbers = [
                (
                    "Frets",
                    "The number of frets on the neck.",
                    &mut self.frets,
                    0..=240,
                ),
                (
                    "Capo",
                    "The fret that holds the capo, or 0 for none.",
                    &mut self.capo,
                    0..=240,
                ),
                (
                    "Hand span",
                    "How many frets your hand should cover without moving, where possible.",
                    &mut self.span,
                    1..=24,
                ),
            ];
            for (ui, (label, help, value, range)) in columns.iter_mut().zip(numbers) {
                let label = ui.label(Type::Body.text(label));
                let size = vec2(ui.available_width(), spacing::COMPACT_CONTROL);
                ui.add_sized(size, DragValue::new(value).range(range))
                    .labelled_by(label.id)
                    .on_hover_text(help);
            }
        });
    }

    /// A box for each open string. A whole tuning pasted into one box fills all of them.
    fn string_boxes(&mut self, ui: &mut Ui) {
        let count = self.strings.len();
        ui.horizontal(|ui| {
            ui.label(Type::Body.text("Open strings, lowest first"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let size = vec2(26.0, spacing::COMPACT_CONTROL);
                for (sign, name, enabled) in [
                    ("+", "Add a low string", count < arrangement::MAX_STRINGS),
                    ("−", "Remove the lowest string", count > 1),
                ] {
                    let button = ui
                        .add_enabled_ui(enabled, |ui| ui.add_sized(size, egui::Button::new(sign)))
                        .inner;
                    button.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, name)
                    });
                    design::tooltips::show(&button, name);
                    if button.clicked() {
                        self.change_count(sign == "+");
                    }
                }
            });
        });
        let count = self.strings.len();
        let mut pasted = None;
        let gap = spacing::XS;
        let room = ui.available_width() + gap;
        // The boxes get a little narrower before they take a second row.
        let width = (room / count.max(1) as f32 - gap).clamp(STRING_WIDTH.0, STRING_WIDTH.1);
        let columns = ((room / (width + gap)).floor() as usize).max(1);
        for (row, names) in self.strings.chunks_mut(columns).enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (column, name) in names.iter_mut().enumerate() {
                    // Strings are counted from the thinnest.
                    let label = format!("String {}", count - row * columns - column);
                    if string_box(ui, name, &label, width) {
                        let names = split(name);
                        if names.len() > 1 {
                            pasted = Some(names);
                        }
                    }
                }
            });
        }
        if let Some(names) = pasted {
            self.strings = names;
            self.recognize();
        }
    }

    /// Add a string a fourth below the lowest one, or take the lowest one away.
    fn change_count(&mut self, add: bool) {
        if add {
            let lowest = self.strings.first().and_then(|name| Pitch::parse(name));
            let pitch = lowest.map_or(Pitch(40), |pitch| Pitch(pitch.0.saturating_sub(5)));
            self.strings.insert(0, pitch.to_string());
        } else if self.strings.len() > 1 {
            self.strings.remove(0);
        }
        self.recognize();
    }

    /// Name the instrument that has these strings, or call it custom.
    fn recognize(&mut self) {
        self.profile = InstrumentPreset::ALL
            .into_iter()
            .find(|&profile| {
                arrangement::presets(profile)
                    .iter()
                    .any(|preset| pitch_names(&preset.tuning(profile), 0) == self.strings)
            })
            .unwrap_or(InstrumentPreset::Custom);
    }

    fn load_preset(&mut self, i: usize) {
        if let Some(preset) = arrangement::presets(self.profile).get(i) {
            let tuning = preset.tuning(self.profile);
            self.strings = pitch_names(&tuning, 0);
            self.frets = tuning.fret_count();
        }
    }

    fn from_tuning(tuning: &Tuning, capo: u16, profile: InstrumentPreset) -> Self {
        let mut settings = Self {
            profile,
            strings: pitch_names(tuning, capo),
            capo,
            span: 4,
            frets: tuning.fret_count().saturating_add(capo),
        };
        if profile == InstrumentPreset::Custom {
            settings.recognize();
        }
        settings
    }

    pub(in crate::ui) fn target(&self, title: String) -> Result<Target, ValidationError> {
        let count = self.strings.len();
        let strings = self
            .strings
            .iter()
            .enumerate()
            .map(|(index, name)| {
                Pitch::parse(name).ok_or_else(|| {
                    ValidationError(format!(
                        "String {} needs a note with its octave, such as E2.",
                        count - index
                    ))
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Target {
            title: title.trim().into(),
            tuning: arrangement::with_capo(&strings, self.frets, self.capo)?,
            capo: self.capo,
            profile: self.profile,
            preferred_span: self.span,
        })
    }
}

/// One open string. A name that cannot be read has a red edge. Returns whether it changed.
fn string_box(ui: &mut Ui, name: &mut String, label: &str, width: f32) -> bool {
    ui.scope(|ui| {
        if Pitch::parse(name).is_none() {
            let error = Stroke::new(1.0_f32, Palette::of(ui).error);
            let visuals = ui.visuals_mut();
            visuals.widgets.inactive.bg_stroke = error;
            visuals.widgets.hovered.bg_stroke = error;
            visuals.selection.stroke = error;
        }
        let field = ui.add_sized(
            vec2(width, spacing::COMPACT_CONTROL),
            design::text_field(name)
                .margin(egui::Margin::symmetric(2, 2))
                .horizontal_align(Align::Center),
        );
        field.widget_info(|| {
            let mut info = egui::WidgetInfo::text_edit(true, &*name, &*name, "");
            info.label = Some(label.to_owned());
            info
        });
        let changed = field.changed();
        field.on_hover_text(format!("{label}. A note and its octave, such as E2."));
        changed
    })
    .inner
}

/// Like [`design::combo`], with lists of equal width below each other.
fn list(ui: &mut Ui, label: &str, selected: &str, options: impl FnOnce(&mut Ui)) {
    design::field_row(ui, label, |ui| {
        egui::ComboBox::from_id_salt(label)
            .selected_text(selected)
            .width((ui.available_width() - 6.0).min(190.0))
            .truncate()
            .show_ui(ui, options)
            .response
    });
}

fn pitch_names(tuning: &Tuning, capo: u16) -> Vec<String> {
    tuning
        .open_strings()
        .iter()
        .map(|pitch| Pitch((i32::from(pitch.0) - i32::from(capo)) as i16).to_string())
        .collect()
}

fn pitch_text(tuning: &Tuning) -> String {
    pitch_names(tuning, 0).join(" ")
}

#[cfg(test)]
#[test]
fn compact_tuning_labels_match_all_effective_open_pitches() {
    use InstrumentPreset::{Bass5, Guitar6, Guitar7, Guitar8};

    assert_eq!(tuning_name(&Guitar6.tuning(false)), "E Standard");
    assert_eq!(tuning_name(&Guitar7.tuning(false)), "B Standard");
    assert_eq!(tuning_name(&Guitar7.tuning(true)), "Drop A");
    assert_eq!(
        tuning_caption(Some(&Guitar8.tuning(false))),
        "F# Standard · 8 strings"
    );
    assert_eq!(tuning_name(&Guitar8.tuning(true)), "Drop E");
    assert_eq!(tuning_name(&Bass5.tuning(false)), "B Standard");

    let drop_d = Guitar6.tuning(true);
    let reversed = Tuning::new(drop_d.open_strings().iter().rev().copied().collect(), 24).unwrap();
    assert_eq!(tuning_name(&reversed), "Drop D");
    let mut custom = drop_d.open_strings().to_vec();
    custom[2] = Pitch(custom[2].0 + 1);
    assert_eq!(tuning_name(&Tuning::new(custom, 22).unwrap()), "Custom");

    let d_standard = arrangement::presets(Guitar6)
        .iter()
        .find(|preset| preset.name == "D standard")
        .unwrap()
        .tuning(Guitar6);
    let capo_two = arrangement::with_capo(d_standard.open_strings(), 24, 2).unwrap();
    assert_eq!(tuning_name(&capo_two), "E Standard");
}

/// Recognize the complete pitch sequence, including its octave and string count.
pub(super) fn tuning_name(tuning: &Tuning) -> &'static str {
    static PRESETS: LazyLock<Vec<(String, Tuning)>> = LazyLock::new(|| {
        InstrumentPreset::ALL
            .into_iter()
            .flat_map(|profile| {
                arrangement::presets(profile).iter().map(move |preset| {
                    let name = preset.name.replace("-sharp", "#").replace("-flat", "b");
                    (
                        name.replace(" standard", " Standard"),
                        preset.tuning(profile),
                    )
                })
            })
            .collect()
    });
    let open = tuning.open_strings();
    PRESETS
        .iter()
        .find_map(|(name, preset)| {
            let candidate = preset.open_strings();
            (open == candidate || open.iter().eq(candidate.iter().rev())).then_some(name.as_str())
        })
        .unwrap_or("Custom")
}

pub(super) fn tuning_caption(tuning: Option<&Tuning>) -> String {
    tuning.map_or_else(
        || "Pitch view".into(),
        |tuning| {
            format!(
                "{} · {}",
                tuning_name(tuning),
                crate::ui::design::count(tuning.open_strings().len(), "string")
            )
        },
    )
}

pub(super) fn tuning_details(
    track: &Track,
    visual: Option<&Arrangement>,
    unresolved: Option<usize>,
) -> String {
    let title = visual
        .and_then(|a| a.profile)
        .map_or(track.instrument.name.as_str(), |p| p.label());
    let mut details = title.to_owned();
    let tuning = visual
        .map(|a| &a.tuning)
        .or(track.instrument.tuning.as_ref());
    if let Some(tuning) = tuning {
        let capo = visual.map_or(0, |a| a.capo);
        details.push_str(&format!(
            "
{} · {} · {}
Open strings: {}",
            tuning_name(tuning),
            crate::ui::design::count(tuning.open_strings().len(), "string"),
            crate::ui::design::count(tuning.fret_count().saturating_add(capo), "fret"),
            pitch_text(tuning)
        ));
        if capo > 0 {
            details.push_str(&format!(
                "
Capo {capo}"
            ));
        }
        if let Some(unresolved) = unresolved.filter(|&count| count > 0) {
            details.push_str(&format!(
                "
{} {} unresolved fingerings",
                crate::ui::design::count(unresolved, "note"),
                if unresolved == 1 { "has" } else { "have" }
            ));
        }
    } else {
        details.push_str(
            "
Pitch and rhythm view",
        );
    }
    if let Some(arrangement) = visual {
        details.push_str(&format!(
            "
Arrangement: {}",
            arrangement.title
        ));
    }
    details
}

#[derive(Default)]
pub(super) struct Panel {
    dialog: Option<Dialog>,
    projection: Option<((Uuid, Uuid), Track)>,
    pub revision: u64,
}

/// What a result was calculated from: the settings, the method, and the state of the song.
type Key = (Settings, Mode, u64, Option<Uuid>);

struct Dialog {
    track: Uuid,
    config: Settings,
    title: String,
    mode: Mode,
    clean_guitar_sound: bool,
    /// The score shows the result once a setting differs from the part's own.
    show_on_score: bool,
    preview: Option<Conversion>,
    error: String,
    /// The last settings that were sent to the worker, whose answer is `preview` or `error`.
    checked: Option<Key>,
    worker: Worker<Result<Conversion, ValidationError>>,
}

pub(super) struct Apply {
    pub result: Conversion,
    pub clean_guitar_sound: bool,
    pub settings: Settings,
}

pub(super) enum Change {
    /// Show another saved arrangement of the track, or the original.
    Select(Option<Uuid>),
    Apply(Box<Apply>),
}

pub(super) fn selected<'a>(
    arrangements: &'a [Arrangement],
    choices: &BTreeMap<Uuid, Uuid>,
    track: Uuid,
) -> Option<&'a Arrangement> {
    let selected = choices.get(&track)?;
    arrangements
        .iter()
        .find(|a| a.id == *selected && a.track_id == track)
}

impl Panel {
    /// Open the window for a track. An open window keeps what was changed in it.
    pub fn open(
        &mut self,
        track: &Track,
        active: Option<&Arrangement>,
        preferred: Option<&Settings>,
    ) {
        if self.dialog.as_ref().is_none_or(|d| d.track != track.id) {
            self.dialog = Some(Dialog::new(track, active, preferred));
        }
    }

    pub fn show(
        &mut self,
        ui: &Ui,
        corner: egui::Pos2,
        project: (&Song, &[Arrangement], u64),
        track: &Track,
        active: Option<&Arrangement>,
        preferred: Option<&Settings>,
    ) -> Option<Change> {
        let (song, arrangements, revision) = project;
        if self.dialog.as_ref().is_some_and(|d| d.track != track.id) {
            self.dialog = None;
        }
        let dialog = self.dialog.as_mut()?;
        dialog.refresh(ui.ctx(), song, active, revision);
        let has_frets = track.events.iter().all(|event| match &event.kind {
            EventKind::Chord(notes) => notes.iter().all(|note| {
                active.map_or(note.fingering.is_some(), |a| {
                    a.fingerings.contains_key(&note.id)
                })
            }),
            EventKind::Rest => true,
        }) && (active.is_some() || track.instrument.tuning.is_some());
        let saved: Vec<_> = arrangements
            .iter()
            .filter(|a| a.track_id == track.id)
            .collect();
        let current = active.map(|a| a.id);
        let mut choice = current;
        let mut open = true;
        let mut command = None;
        // It opens over the score, and may cover the player bar in a low window.
        let area = ui.ctx().content_rect().shrink(spacing::COMPACT);
        egui::Window::new(Type::Section.text("Instrument and tuning"))
            .id(egui::Id::new("track_tuning"))
            .open(&mut open)
            .resizable(false)
            .default_pos(corner)
            .constrain_to(area)
            .show(ui.ctx(), |ui| {
                ui.set_width((area.width() - 40.0).clamp(260.0, 680.0));
                ScrollArea::vertical()
                    .max_height((area.height() - 190.0).max(80.0))
                    .show(ui, |ui| {
                        design::overlay_scroll(ui);
                        if !saved.is_empty() {
                            let label = active.map_or("Original", |a| a.title.as_str());
                            design::group(ui, "", |ui| {
                                design::combo(ui, "Saved arrangements", label, |ui| {
                                    design::option(ui, &mut choice, None, "Original");
                                    for a in &saved {
                                        design::option(ui, &mut choice, Some(a.id), &a.title);
                                    }
                                })
                            });
                        }
                        let before = (dialog.config.clone(), dialog.mode);
                        dialog.fields(ui, has_frets);
                        if before != (dialog.config.clone(), dialog.mode) {
                            dialog.show_on_score = true;
                            // The next frame starts the check.
                            ui.ctx().request_repaint();
                        }
                    });
                command = dialog.footer(ui, current_key(dialog, active, revision));
            });
        if choice != current {
            let next = saved.iter().find(|a| Some(a.id) == choice).copied();
            self.dialog = Some(Dialog::new(track, next, preferred));
            ui.ctx().request_repaint();
            return Some(Change::Select(choice));
        }
        match command {
            Some(true) => {
                let dialog = self.dialog.take()?;
                let mut result = dialog.preview?;
                result.arrangement.title = dialog.title.trim().into();
                Some(Change::Apply(Box::new(Apply {
                    result,
                    settings: dialog.config,
                    clean_guitar_sound: dialog.clean_guitar_sound,
                })))
            }
            Some(false) => {
                self.dialog = None;
                None
            }
            None => {
                if !open {
                    self.dialog = None;
                }
                None
            }
        }
    }

    pub fn preview(&self, track: &Track) -> Option<&Arrangement> {
        self.dialog
            .as_ref()
            .filter(|d| d.track == track.id && d.show_on_score)
            .and_then(|d| d.preview.as_ref())
            .filter(|p| p.is_pitch_preserving())
            .map(|r| &r.arrangement)
    }

    pub fn visual<'a>(
        &'a self,
        track: &Track,
        active: Option<&'a Arrangement>,
    ) -> Option<&'a Arrangement> {
        self.preview(track).or(active)
    }

    pub fn displayed<'a>(
        &'a mut self,
        track: &'a Track,
        active: Option<&Arrangement>,
    ) -> (&'a Track, u64) {
        let desired = self.visual(track, active);
        let key = desired.map(|a| (track.id, a.id));
        if self.projection.as_ref().map(|(key, _)| *key) != key {
            self.projection = desired.map(|a| ((track.id, a.id), a.project_track(track)));
            self.revision = self.revision.wrapping_add(1);
        }
        (
            self.projection
                .as_ref()
                .map_or(track, |(_, projection)| projection),
            self.revision,
        )
    }
}

fn current_key(dialog: &Dialog, active: Option<&Arrangement>, revision: u64) -> Key {
    (
        dialog.config.clone(),
        dialog.mode,
        revision,
        active.map(|a| a.id),
    )
}

impl Dialog {
    fn new(track: &Track, active: Option<&Arrangement>, preferred: Option<&Settings>) -> Self {
        let tuning = track.instrument.tuning.as_ref();
        let config = if let Some(a) = active {
            Settings::from_tuning(
                &a.tuning,
                a.capo,
                a.profile.unwrap_or(InstrumentPreset::Custom),
            )
        } else if let Some(tuning) = tuning.filter(|_| track.performance.is_none()) {
            Settings::from_tuning(tuning, 0, InstrumentPreset::Custom)
        } else {
            preferred.cloned().unwrap_or_default()
        };
        Self {
            track: track.id,
            title: config.suggested_title(),
            config,
            mode: Mode::PreservePitch,
            clean_guitar_sound: false,
            // Without strings of its own, the part has nothing else to show.
            show_on_score: active.is_none() && tuning.is_none(),
            preview: None,
            error: String::new(),
            checked: None,
            worker: Worker::default(),
        }
    }

    /// Keep the result in step with the settings. A long song is worked out in the background, and
    /// changes made meanwhile are picked up when it finishes.
    fn refresh(
        &mut self,
        ctx: &egui::Context,
        song: &Song,
        active: Option<&Arrangement>,
        revision: u64,
    ) {
        let key = current_key(self, active, revision);
        if self
            .checked
            .as_ref()
            .is_some_and(|old| (old.2, old.3) != (key.2, key.3))
        {
            // The song changed, so the old frets may belong to notes that are gone.
            self.preview = None;
        }
        if let Some(result) = self.worker.poll()
            && self.checked.as_ref() == Some(&key)
        {
            ctx.request_repaint();
            match result {
                Ok(Ok(preview)) => {
                    self.preview = Some(preview);
                    self.error.clear();
                }
                Ok(Err(error)) => self.fail(error.to_string()),
                Err(_) => self.fail("The notes could not be checked. Change a setting.".into()),
            }
        }
        if !self.worker.busy() && self.checked.as_ref() != Some(&key) {
            match self.config.target(self.config.suggested_title()) {
                Ok(target) => {
                    let (song, track, mode) = (song.clone(), self.track, self.mode);
                    let active = active.cloned();
                    let started = self.worker.start(move || {
                        arrangement::convert(&song, track, active.as_ref(), target, mode)
                    });
                    if let Err(error) = started {
                        self.fail(error.to_string());
                    }
                }
                Err(error) => self.fail(error.to_string()),
            }
            self.checked = Some(key);
        }
        if self.worker.busy() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }

    fn fail(&mut self, error: String) {
        self.preview = None;
        self.error = error;
    }

    fn fields(&mut self, ui: &mut Ui, has_frets: bool) {
        let uses_suggestion = self.title == self.config.suggested_title();
        if ui.available_width() >= TWO_COLUMNS {
            ui.columns(2, |columns| {
                design::group(&mut columns[0], "Strings and neck", |ui| {
                    self.config.show(ui)
                });
                design::group(&mut columns[1], "What happens to the notes", |ui| {
                    self.method(ui, has_frets);
                });
                self.details(&mut columns[1]);
            });
        } else {
            design::group(ui, "Strings and neck", |ui| self.config.show(ui));
            design::group(ui, "What happens to the notes", |ui| {
                self.method(ui, has_frets);
            });
            self.details(ui);
        }
        if uses_suggestion {
            self.title = self.config.suggested_title();
        }
    }

    fn method(&mut self, ui: &mut Ui, has_frets: bool) {
        let mut semitones = if let Mode::Transpose(n) = self.mode {
            n
        } else {
            0
        };
        let transposes = matches!(self.mode, Mode::Transpose(_));
        for (mode, selected, title, detail) in [
            (
                Mode::PreservePitch,
                self.mode == Mode::PreservePitch,
                "Keep the pitch",
                "Sounds the same, on new frets",
            ),
            (
                Mode::PreserveFrets,
                self.mode == Mode::PreserveFrets,
                "Keep the frets",
                "Same fingering, with a new sound",
            ),
            (
                Mode::Transpose(semitones),
                transposes,
                "Transpose",
                "Move by semitones, on new frets",
            ),
        ] {
            let enabled = mode != Mode::PreserveFrets || has_frets;
            let row = ui
                .add_enabled_ui(enabled, |ui| {
                    design::rich_row(ui, selected, title, |ui, rect| {
                        design::two_lines(ui, rect.shrink2(vec2(12.0, 0.0)), title, detail);
                    })
                })
                .inner;
            if row.clicked() {
                self.mode = mode;
            }
            if mode == Mode::PreserveFrets {
                row.on_disabled_hover_text(
                    "Every note needs a fret first, and the number of strings must stay the same.",
                );
            }
        }
        if transposes && matches!(self.mode, Mode::Transpose(_)) {
            design::field_row(ui, "Semitones", |ui| {
                ui.add_sized(
                    vec2(72.0, spacing::COMPACT_CONTROL),
                    DragValue::new(&mut semitones).range(-48..=48),
                )
            });
            self.mode = Mode::Transpose(semitones);
        }
        ui.add_space(spacing::XS);
        design::checkbox(ui, &mut self.clean_guitar_sound, "Use a clean guitar sound")
            .on_hover_text("Changes how the part sounds. The frets do not depend on it.");
        if self.mode != Mode::PreservePitch {
            ui.label(
                Type::Secondary
                    .text(
                        "Opens as a new, unsaved song. Its pitches may no longer match a recording.",
                    )
                    .color(Palette::of(ui).secondary),
            );
        }
    }

    fn details(&self, ui: &mut Ui) {
        if let Some(conversion) = &self.preview {
            egui::CollapsingHeader::new("Details")
                .id_salt("tuning_details")
                .show(ui, |ui| preview_summary(ui, conversion));
        }
    }

    /// What the settings lead to, in one line.
    fn result(&self, ui: &mut Ui) {
        if !self.error.is_empty() {
            design::badge(ui, Status::Error, &self.error);
        } else if let Some(conversion) = &self.preview {
            let (status, text) = verdict(conversion);
            design::badge(ui, status, &text);
        } else {
            design::badge(ui, Status::Information, "Checking the notes…");
        }
    }

    /// The result, the name and the buttons. Returns whether to save, once a button is pressed.
    fn footer(&mut self, ui: &mut Ui, key: Key) -> Option<bool> {
        ui.separator();
        self.result(ui);
        let ready = !self.title.trim().is_empty()
            && self.preview.is_some()
            && !self.worker.busy()
            && self.checked.as_ref() == Some(&key);
        let label = if self.mode == Mode::PreservePitch {
            "Save and apply"
        } else {
            "Open as new song"
        };
        let mut command = None;
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), spacing::CONTROL),
            Layout::right_to_left(Align::Center),
            |ui| {
                let save = ui
                    .add_enabled_ui(ready, |ui| design::action(ui, label, Action::Primary))
                    .inner;
                if save.clicked() {
                    command = Some(true);
                }
                if design::action(ui, "Cancel", Action::Secondary).clicked() {
                    command = Some(false);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let label = ui.label(Type::Body.text("Name"));
                    ui.add(design::text_field(&mut self.title).desired_width(f32::INFINITY))
                        .labelled_by(label.id);
                });
            },
        );
        command
    }
}

fn verdict(conversion: &Conversion) -> (Status, String) {
    let report = &conversion.report;
    let total = report.assigned + report.unresolved;
    if total == 0 {
        (Status::Information, "This part has no notes yet.".into())
    } else if report.unresolved == 0 {
        let stretch = design::count(report.max_fret_span, "fret");
        (
            Status::Success,
            format!("Every note fits. Widest stretch: {stretch}."),
        )
    } else {
        (
            Status::Warning,
            format!(
                "{} of {} did not get a place on the strings.",
                report.unresolved,
                design::count(total, "note")
            ),
        )
    }
}

fn preview_summary(ui: &mut Ui, conversion: &Conversion) {
    let a = &conversion.arrangement;
    let report = &conversion.report;
    ui.label(format!(
        "{} · {} open pitches · {}",
        a.profile
            .map_or("Custom instrument", InstrumentPreset::label),
        a.tuning.open_strings().len(),
        pitch_text(&a.tuning)
    ));
    ui.label(format!(
        "{} assigned · {} unresolved · {} outside instrument range",
        report.assigned, report.unresolved, report.out_of_range
    ));
    ui.label(format!(
        "{} conflicting onsets · {} technique links to review",
        report.incompatible_passages, report.articulation_conflicts
    ));
    ui.label(format!(
        "Estimated fret span: {} · large position changes: {}",
        report.max_fret_span, report.large_shifts
    ));
    if !report.problem_measures.is_empty() {
        let measures = report
            .problem_measures
            .iter()
            .take(18)
            .map(|i| (i + 1).to_string())
            .collect::<Vec<_>>()
            .join(", ");
        ui.label(format!(
            "Review measures {measures}{}",
            if report.problem_measures.len() > 18 {
                ", …"
            } else {
                ""
            }
        ));
    }
    if conversion.is_pitch_preserving() {
        ui.label("Original pitches and timing are preserved.");
    } else {
        ui.label(format!("{} pitches would change", report.pitch_changes));
        for note in &report.examples {
            ui.small(format!(
                "Measure {} · {} → {}",
                note.measure + 1,
                note.before,
                note.after
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::midi_study;
    use super::*;

    #[test]
    fn preview_projection_can_be_cancelled_or_reselected_without_source_edits()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = fretforge::import::import(&midi_study::quarter_deck(), None)?.project;
        let source = project.song.tracks[0].clone();
        let result = arrangement::convert(
            &project.song,
            source.id,
            None,
            Settings::default().target("Preview".into())?,
            Mode::PreservePitch,
        )?;
        let mut dialog = Dialog::new(&source, None, None);
        dialog.preview = Some(result);
        dialog.show_on_score = false;
        let mut panel = Panel {
            dialog: Some(dialog),
            ..Panel::default()
        };
        // An untouched window leaves the score alone.
        assert_eq!(panel.displayed(&source, None).0.events, source.events);
        panel.dialog.as_mut().unwrap().show_on_score = true;
        let (preview, revision) = panel.displayed(&source, None);
        assert_eq!(
            preview
                .instrument
                .tuning
                .as_ref()
                .unwrap()
                .open_strings()
                .len(),
            6
        );
        assert_ne!(preview.events, source.events);
        let saved = panel.dialog.take().unwrap().preview.unwrap().arrangement;
        let (original, new_revision) = panel.displayed(&source, None);
        assert_eq!(original.events, source.events);
        assert_ne!(revision, new_revision);
        let mut choices = BTreeMap::from([(source.id, saved.id)]);
        project.arrangements.push(saved);
        let (active, _) = panel.displayed(
            &source,
            selected(&project.arrangements, &choices, source.id),
        );
        assert_ne!(active.events, source.events);
        choices.clear();
        assert_eq!(
            panel
                .displayed(
                    &source,
                    selected(&project.arrangements, &choices, source.id)
                )
                .0
                .events,
            source.events
        );
        assert_eq!(project.song.tracks[0], source);
        Ok(())
    }

    #[test]
    fn results_follow_the_settings_without_a_button() -> Result<(), Box<dyn std::error::Error>> {
        let project = fretforge::import::import(&midi_study::quarter_deck(), None)?.project;
        let mut dialog = Dialog::new(&project.song.tracks[0], None, None);
        let ctx = egui::Context::default();
        let settle = |dialog: &mut Dialog, revision| {
            dialog.refresh(&ctx, &project.song, None, revision);
            while dialog.worker.busy() {
                std::thread::sleep(Duration::from_millis(1));
                dialog.refresh(&ctx, &project.song, None, revision);
            }
        };
        settle(&mut dialog, 0);
        let first = dialog.preview.as_ref().ok_or("no result")?.arrangement.id;
        settle(&mut dialog, 0);
        assert_eq!(dialog.preview.as_ref().unwrap().arrangement.id, first);

        // Two changes in a row end with the result of the second.
        dialog.config.change_count(true);
        dialog.refresh(&ctx, &project.song, None, 0);
        dialog.config.change_count(true);
        settle(&mut dialog, 0);
        let tuning = &dialog.preview.as_ref().unwrap().arrangement.tuning;
        assert_eq!(tuning.open_strings().len(), 8);

        dialog.config.strings[0] = "H".into();
        settle(&mut dialog, 0);
        assert!(dialog.preview.is_none());
        assert!(dialog.error.starts_with("String 8 "), "{}", dialog.error);

        // An edit to the song asks again.
        dialog.config = Settings::default();
        settle(&mut dialog, 0);
        let before = dialog.preview.as_ref().unwrap().arrangement.id;
        settle(&mut dialog, 1);
        assert_ne!(dialog.preview.as_ref().unwrap().arrangement.id, before);
        Ok(())
    }

    #[test]
    fn strings_can_be_added_removed_and_recognized() {
        let mut settings = Settings::default();
        settings.change_count(true);
        assert_eq!(settings.strings.len(), 7);
        assert_eq!(settings.profile, InstrumentPreset::Guitar7);
        settings.change_count(false);
        assert_eq!(settings.profile, InstrumentPreset::Guitar6);
        settings.strings[0] = "D2".into();
        assert_eq!(settings.preset_name(), Some("Drop D"));
        for _ in 0..9 {
            settings.change_count(false);
        }
        assert_eq!(settings.strings, ["E4"]);
        let bass = InstrumentPreset::Bass4.tuning(false);
        let settings = Settings::from_tuning(&bass, 0, InstrumentPreset::Custom);
        assert_eq!(settings.profile, InstrumentPreset::Bass4);
    }

    #[test]
    fn preferences_keep_open_strings_as_one_line() -> Result<(), Box<dyn std::error::Error>> {
        let old = r#"{"profile":"custom","strings":"D2, A2 D3","frets":24,"capo":1,"span":5}"#;
        let settings: Settings = serde_json::from_str(old)?;
        assert_eq!(settings.strings, ["D2", "A2", "D3"]);
        assert!(serde_json::to_string(&settings)?.contains(r#""strings":"D2 A2 D3""#));
        Ok(())
    }
}
