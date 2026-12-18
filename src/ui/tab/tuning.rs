//! Practice tuning configuration and an opt-in visual arrangement preview.
use std::collections::BTreeMap;

use eframe::egui::{self, ComboBox, Context, DragValue, Ui};
use fretforge::{
    arrangement::{self, Conversion, Mode, Target},
    audio::bank::Preset,
    music::{EventKind, InstrumentPreset, Pitch, Song, Track, Tuning, ValidationError},
    project::Arrangement,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
pub(in crate::ui) struct Settings {
    profile: InstrumentPreset,
    strings: String,
    frets: u16,
    capo: u16,
    span: u16,
}

impl Default for Settings {
    fn default() -> Self {
        let mut config = Self {
            profile: InstrumentPreset::Guitar6,
            strings: String::new(),
            frets: 22,
            capo: 0,
            span: 4,
        };
        config.load_preset(0);
        config
    }
}

impl Settings {
    fn suggested_title(&self) -> String {
        let tuning = arrangement::presets(self.profile)
            .iter()
            .find(|preset| pitch_text(&preset.tuning(self.profile), 0) == self.strings)
            .map_or("Custom tuning", |preset| preset.name);
        if self.capo == 0 {
            format!("{} · {tuning}", self.profile.label())
        } else {
            format!("{} · {tuning} · capo {}", self.profile.label(), self.capo)
        }
    }

    fn load_preset(&mut self, i: usize) {
        if let Some(preset) = arrangement::presets(self.profile).get(i) {
            let tuning = preset.tuning(self.profile);
            self.strings = pitch_text(&tuning, 0);
            self.frets = tuning.fret_count();
        }
    }

    fn from_tuning(tuning: &Tuning, capo: u16, profile: InstrumentPreset) -> Self {
        Self {
            profile,
            strings: pitch_text(tuning, capo),
            capo,
            span: 4,
            frets: tuning.fret_count().saturating_add(capo),
        }
    }

    fn target(&self, title: String) -> Result<Target, ValidationError> {
        let strings = self
            .strings
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .map(|s| {
                Pitch::parse(s).ok_or_else(|| {
                    ValidationError(format!(
                        "Enter an open pitch with an octave. Could not read {s:?}."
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

fn pitch_text(tuning: &Tuning, capo: u16) -> String {
    tuning
        .open_strings()
        .iter()
        .map(|pitch| Pitch((i32::from(pitch.0) - i32::from(capo)) as i16).to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Default)]
pub(super) struct Panel {
    dialog: Option<Dialog>,
    projection: Option<((Uuid, Uuid), Track)>,
    pub revision: u64,
}

struct Dialog {
    track: Uuid,
    config: Settings,
    title: String,
    mode: Mode,
    clean_guitar_sound: bool,
    preview: Option<Conversion>,
    error: String,
}

pub(super) struct Apply {
    pub result: Conversion,
    pub clean_guitar_sound: bool,
    pub settings: Settings,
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
    pub fn toolbar(
        &mut self,
        ui: &mut Ui,
        track: &Track,
        arrangements: &[Arrangement],
        choices: &mut BTreeMap<Uuid, Uuid>,
        preferred: Option<&Settings>,
    ) {
        let old = selected(arrangements, choices, track.id).map(|a| a.id);
        let mut choice = old;
        let active = selected(arrangements, choices, track.id);
        if arrangements.iter().any(|a| a.track_id == track.id) {
            ComboBox::from_label("Arrangement")
                .selected_text(active.map_or("Original", |a| a.title.as_str()))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut choice, None, "Original");
                    for a in arrangements.iter().filter(|a| a.track_id == track.id) {
                        ui.selectable_value(&mut choice, Some(a.id), &a.title);
                    }
                });
            if choice != old {
                if let Some(id) = choice {
                    choices.insert(track.id, id);
                } else {
                    choices.remove(&track.id);
                }
                self.dialog = None;
            }
        }
        let active = selected(arrangements, choices, track.id);
        let preview = self
            .dialog
            .as_ref()
            .filter(|d| d.track == track.id)
            .and_then(|d| d.preview.as_ref())
            .filter(|p| p.is_pitch_preserving());
        let visual = preview.map(|c| &c.arrangement).or(active);
        let tuning = visual
            .map(|a| &a.tuning)
            .or(track.instrument.tuning.as_ref());
        let capo = visual.map_or(0, |a| a.capo);
        ui.label(
            visual
                .and_then(|a| a.profile)
                .map_or(track.instrument.name.as_str(), |profile| profile.label()),
        );
        if let Some(tuning) = tuning {
            ui.label(format!(
                "{} strings · {} frets",
                tuning.open_strings().len(),
                tuning.fret_count().saturating_add(capo)
            ))
            .on_hover_text(format!(
                "Open pitches in stored string order\n{}",
                pitch_text(tuning, 0)
            ));
            ui.label(pitch_text(tuning, 0));
            if capo > 0 {
                ui.label(format!("Capo {capo}"));
            }
        }
        if preview.is_some() {
            ui.weak("Preview");
        }
        let percussion = Preset::for_track(track, 27).bank == 128;
        let label = if track.performance.is_some() && active.is_none() {
            "Convert to Guitar Tab"
        } else {
            "Instrument & tuning"
        };
        if ui
            .add_enabled(!percussion, egui::Button::new(label))
            .on_hover_text(if percussion {
                "Select a melodic track to arrange it for guitar or bass."
            } else {
                "Choose a tuning and preview the playable fingerings for this track."
            })
            .clicked()
        {
            let config = if let Some(a) = active {
                Settings::from_tuning(
                    &a.tuning,
                    a.capo,
                    a.profile.unwrap_or(InstrumentPreset::Custom),
                )
            } else if track.performance.is_some() {
                preferred.cloned().unwrap_or_default()
            } else if let Some(tuning) = tuning {
                Settings::from_tuning(tuning, 0, InstrumentPreset::Custom)
            } else {
                preferred.cloned().unwrap_or_default()
            };
            self.dialog = Some(Dialog {
                track: track.id,
                title: config.suggested_title(),
                config,
                mode: Mode::PreservePitch,
                preview: None,
                error: String::new(),
                clean_guitar_sound: false,
            });
        }
    }

    pub fn show(
        &mut self,
        context: &Context,
        song: &Song,
        track: &Track,
        active: Option<&Arrangement>,
    ) -> Option<Apply> {
        if self.dialog.as_ref().is_some_and(|d| d.track != track.id) {
            self.dialog = None;
        }
        let dialog = self.dialog.as_mut()?;
        let mut open = true;
        let mut apply = false;
        let mut cancelled = false;
        let has_frets = track.events.iter().all(|event| match &event.kind {
            EventKind::Chord(notes) => notes.iter().all(|note| {
                active.map_or(note.fingering.is_some(), |a| {
                    a.fingerings.contains_key(&note.id)
                })
            }),
            EventKind::Rest => true,
        }) && (active.is_some() || track.instrument.tuning.is_some());
        egui::Window::new("Track instrument and tuning")
            .open(&mut open)
            .default_width(400.0)
            .scroll([false, true])
            .show(context, |ui| {
                let previous = (dialog.config.clone(), dialog.mode, dialog.title.clone());
                dialog.fields(ui, has_frets);
                if previous != (dialog.config.clone(), dialog.mode, dialog.title.clone()) {
                    dialog.preview = None;
                    dialog.error.clear();
                }
                if ui.button("Preview fingering").clicked() {
                    match dialog
                        .config
                        .target(dialog.title.clone())
                        .and_then(|target| {
                            arrangement::convert(song, track.id, active, target, dialog.mode)
                        }) {
                        Ok(result) => {
                            dialog.preview = Some(result);
                            dialog.error.clear();
                        }
                        Err(error) => {
                            dialog.preview = None;
                            dialog.error = error.to_string();
                        }
                    }
                }
                if !dialog.error.is_empty() {
                    ui.colored_label(ui.visuals().error_fg_color, &dialog.error);
                }
                if let Some(conversion) = &dialog.preview {
                    preview_summary(ui, conversion);
                }
                ui.horizontal(|ui| {
                    let label = if dialog.mode == Mode::PreservePitch {
                        "Save and apply arrangement"
                    } else {
                        "Open derived project"
                    };
                    apply = ui
                        .add_enabled(dialog.preview.is_some(), egui::Button::new(label))
                        .clicked();
                    cancelled = ui.button("Cancel tuning").clicked();
                });
            });
        if apply {
            let dialog = self.dialog.take()?;
            return Some(Apply {
                result: dialog.preview?,
                settings: dialog.config,
                clean_guitar_sound: dialog.clean_guitar_sound,
            });
        }
        if !open || cancelled {
            self.dialog = None;
        }
        None
    }

    pub fn displayed<'a>(
        &'a mut self,
        track: &'a Track,
        active: Option<&Arrangement>,
    ) -> (&'a Track, u64) {
        let preview = self
            .dialog
            .as_ref()
            .filter(|d| d.track == track.id)
            .and_then(|d| d.preview.as_ref())
            .filter(|p| p.is_pitch_preserving());
        let desired = preview.map(|r| &r.arrangement).or(active);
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

impl Dialog {
    fn fields(&mut self, ui: &mut Ui, has_frets: bool) {
        let uses_suggestion = self.title == self.config.suggested_title();
        let before = self.config.profile;
        ComboBox::from_label("Instrument profile")
            .selected_text(before.label())
            .show_ui(ui, |ui| {
                for profile in InstrumentPreset::ALL {
                    ui.selectable_value(&mut self.config.profile, profile, profile.label());
                }
            });
        if before != self.config.profile {
            self.config.load_preset(0);
        }
        let tuning_presets = arrangement::presets(self.config.profile);
        if !tuning_presets.is_empty() {
            let mut preset = None;
            ComboBox::from_label("Tuning preset")
                .selected_text(
                    tuning_presets
                        .iter()
                        .find(|preset| {
                            pitch_text(&preset.tuning(self.config.profile), 0)
                                == self.config.strings
                        })
                        .map_or("Custom pitches", |preset| preset.name),
                )
                .show_ui(ui, |ui| {
                    for (i, tuning) in tuning_presets.iter().enumerate() {
                        if ui.selectable_label(false, tuning.name).clicked() {
                            preset = Some(i);
                        }
                    }
                });
            if let Some(i) = preset {
                self.config.load_preset(i);
            }
        }
        let label = ui.label("Open strings, low to high or custom order");
        ui.text_edit_singleline(&mut self.config.strings)
            .labelled_by(label.id);
        ui.horizontal_wrapped(|ui| {
            ui.add(
                DragValue::new(&mut self.config.frets)
                    .range(0..=240)
                    .prefix("Frets "),
            );
            ui.add(
                DragValue::new(&mut self.config.capo)
                    .range(0..=240)
                    .prefix("Capo "),
            );
            ui.add(
                DragValue::new(&mut self.config.span)
                    .range(1..=24)
                    .prefix("Preferred fret span "),
            );
        });
        if uses_suggestion {
            self.title = self.config.suggested_title();
        }
        let label = ui.label("Arrangement name");
        ui.text_edit_singleline(&mut self.title)
            .labelled_by(label.id);
        ui.radio_value(
            &mut self.mode,
            Mode::PreservePitch,
            "Preserve original pitch",
        );
        ui.add_enabled_ui(has_frets, |ui| {
            ui.radio_value(
                &mut self.mode,
                Mode::PreserveFrets,
                "Preserve original fret positions",
            );
        })
        .response
        .on_hover_text(
            "Requires a physical fingering for each source note and the same string count.",
        );
        let mut semitones = if let Mode::Transpose(n) = self.mode {
            n
        } else {
            0
        };
        ui.horizontal(|ui| {
            if ui
                .radio(
                    matches!(self.mode, Mode::Transpose(_)),
                    "Transpose and rearrange",
                )
                .clicked()
            {
                self.mode = Mode::Transpose(semitones);
            }
            if matches!(self.mode, Mode::Transpose(_)) {
                ui.add(
                    DragValue::new(&mut semitones)
                        .range(-48..=48)
                        .suffix(" semitones"),
                );
                self.mode = Mode::Transpose(semitones);
            }
        });
        ui.checkbox(
            &mut self.clean_guitar_sound,
            "Use clean guitar SoundFont preset",
        )
        .on_hover_text("Changes the playback instrument independently of the fretboard.");
        if self.mode != Mode::PreservePitch {
            ui.label("Opens a separate unsaved score. Changed pitches may differ from attached recordings.");
        }
    }
}

fn preview_summary(ui: &mut Ui, conversion: &Conversion) {
    let a = &conversion.arrangement;
    let report = &conversion.report;
    ui.separator();
    ui.label(format!(
        "{} · {} open pitches · {}",
        a.profile
            .map_or("Custom instrument", InstrumentPreset::label),
        a.tuning.open_strings().len(),
        pitch_text(&a.tuning, 0)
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
        let mut panel = Panel {
            dialog: Some(Dialog {
                track: source.id,
                config: Settings::default(),
                title: "Preview".into(),
                mode: Mode::PreservePitch,
                clean_guitar_sound: false,
                preview: Some(result),
                error: String::new(),
            }),
            ..Panel::default()
        };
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
}
