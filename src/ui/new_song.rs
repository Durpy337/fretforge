use eframe::egui::{self, ComboBox, DragValue, RichText, Ui};
use fretforge::{
    music::{
        Contributor, Instrument, InstrumentPreset, Meter, Mixer, Pitch, Song, Track, Tuning,
        ValidationError,
    },
    project::Project,
    recording::Recording,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MAX_FORM_STRINGS: usize = 128;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
enum TuningPreset {
    #[default]
    Standard,
    Drop,
    Custom,
}

impl TuningPreset {
    fn label(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::Drop => "Drop",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct InstrumentConfiguration {
    preset: InstrumentPreset,
    tuning_preset: TuningPreset,
    frets: u16,
    pitches: Vec<String>,
}

impl Default for InstrumentConfiguration {
    fn default() -> Self {
        Self::from_preset(InstrumentPreset::default())
    }
}

impl InstrumentConfiguration {
    fn from_preset(preset: InstrumentPreset) -> Self {
        let tuning = preset.tuning(false);
        Self {
            preset,
            tuning_preset: if preset == InstrumentPreset::Custom {
                TuningPreset::Custom
            } else {
                TuningPreset::Standard
            },
            frets: tuning.fret_count(),
            pitches: tuning
                .open_strings()
                .iter()
                .map(ToString::to_string)
                .collect(),
        }
    }

    fn show(&mut self, ui: &mut Ui) {
        let old = self.preset;
        ComboBox::from_label("Primary instrument")
            .selected_text(self.preset.label())
            .show_ui(ui, |ui| {
                for preset in InstrumentPreset::ALL {
                    ui.selectable_value(&mut self.preset, preset, preset.label());
                }
            });
        if self.preset != old {
            *self = Self::from_preset(self.preset);
        }

        let old = self.tuning_preset;
        ComboBox::from_label("Tuning preset")
            .selected_text(old.label())
            .show_ui(ui, |ui| {
                for preset in [
                    TuningPreset::Standard,
                    TuningPreset::Drop,
                    TuningPreset::Custom,
                ] {
                    ui.selectable_value(&mut self.tuning_preset, preset, preset.label());
                }
            });
        if self.tuning_preset != old && self.tuning_preset != TuningPreset::Custom {
            self.pitches = self
                .preset
                .tuning(self.tuning_preset == TuningPreset::Drop)
                .open_strings()
                .iter()
                .map(ToString::to_string)
                .collect();
        }

        let mut strings = self.pitches.len();
        ui.horizontal(|ui| {
            ui.label("Strings");
            ui.add(DragValue::new(&mut strings).range(1..=MAX_FORM_STRINGS))
                .on_hover_text("Changing the string count selects a custom tuning.");
            ui.label("Frets");
            ui.add(DragValue::new(&mut self.frets))
                .on_hover_text("Highest playable fret. Fret zero is an open string.");
        });
        if strings != self.pitches.len() {
            self.tuning_preset = TuningPreset::Custom;
            self.pitches.resize(strings, "E4".into());
        }

        ui.label("Open strings from low to high");
        ui.horizontal_wrapped(|ui| {
            for (index, pitch) in self.pitches.iter_mut().enumerate() {
                let changed = ui.vertical(|ui| {
                    let label = ui.label(format!("String {}", index + 1));
                    ui.add(egui::TextEdit::singleline(pitch).desired_width(50.0))
                        .labelled_by(label.id)
                        .on_hover_text("Enter a pitch with an octave, such as E2 or Bb3. Editing selects a custom tuning.")
                        .changed()
                }).inner;
                if changed {
                    self.tuning_preset = TuningPreset::Custom;
                }
            }
        });
    }

    fn instrument(&self) -> Result<Instrument, ValidationError> {
        let pitches = self
            .pitches
            .iter()
            .enumerate()
            .map(|(index, value)| {
                Pitch::parse(value).ok_or_else(|| {
                    ValidationError(format!(
                        "Enter a pitch with an octave for string {}.",
                        index + 1
                    ))
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let tuning =
            Tuning::new(pitches, self.frets).map_err(|error| ValidationError(error.to_string()))?;
        Ok(Instrument {
            library: None,
            name: self.preset.label().into(),
            preset: Some(self.preset.key().into()),
            tuning: Some(tuning),
        })
    }
}

pub(super) struct NewSong {
    title: String,
    artist: String,
    contributor: String,
    bpm: u16,
    meter: Meter,
    youtube: String,
    pub(super) instrument: InstrumentConfiguration,
    error: Option<String>,
}

pub(super) enum FormResult {
    Pending,
    Cancel,
    Created(Box<Project>),
}

impl NewSong {
    pub fn new(instrument: InstrumentConfiguration) -> Self {
        Self {
            title: String::new(),
            artist: String::new(),
            contributor: String::new(),
            bpm: 120,
            meter: Meter {
                beats: 4,
                denominator: 4,
            },
            youtube: String::new(),
            instrument,
            error: None,
        }
    }

    pub fn show(&mut self, context: &egui::Context) -> FormResult {
        let response = egui::Modal::new(egui::Id::new("new_song")).show(context, |ui| {
            ui.set_width(455.0);
            ui.heading("New Song");
            egui::ScrollArea::vertical()
                .max_height((context.content_rect().height() - 180.0).max(150.0))
                .show(ui, |ui| {
                    egui::Grid::new("song_fields")
                        .num_columns(2)
                        .spacing([16.0, 8.0])
                        .show(ui, |ui| {
                            field(ui, "Title", &mut self.title, "Required");
                            field(ui, "Artist", &mut self.artist, "Optional");
                            field(
                                ui,
                                "Created or transcribed by",
                                &mut self.contributor,
                                "Optional",
                            );
                            ui.label("Initial BPM");
                            ui.add(DragValue::new(&mut self.bpm).range(1..=1000))
                                .on_hover_text("Quarter-note beats per minute.");
                            ui.end_row();
                            ui.label("Time signature");
                            ui.horizontal(|ui| {
                                ui.add(DragValue::new(&mut self.meter.beats).range(1..=u8::MAX))
                                    .on_hover_text("Beats per measure.");
                                ui.label("/");
                                ComboBox::from_id_salt("meter_denominator")
                                    .selected_text(self.meter.denominator.to_string())
                                    .show_ui(ui, |ui| {
                                        for denominator in [1, 2, 4, 8, 16, 32, 64, 128] {
                                            ui.selectable_value(
                                                &mut self.meter.denominator,
                                                denominator,
                                                denominator.to_string(),
                                            );
                                        }
                                    });
                            });
                            ui.end_row();
                            field(
                                ui,
                                "YouTube URL",
                                &mut self.youtube,
                                "Optional video link or ID",
                            );
                        });
                    ui.separator();
                    self.instrument.show(ui);
                });
            if let Some(error) = &self.error {
                ui.label(RichText::new(error).color(ui.visuals().error_fg_color));
            }
            ui.horizontal(|ui| {
                if ui.button("Create Song").clicked() {
                    match self.create() {
                        Ok(project) => return FormResult::Created(Box::new(project)),
                        Err(error) => self.error = Some(error.to_string()),
                    }
                }
                if ui.button("Cancel").clicked() {
                    return FormResult::Cancel;
                }
                FormResult::Pending
            })
            .inner
        });
        match response.inner {
            FormResult::Pending
                if response.is_top_modal
                    && !response.any_popup_open
                    && context.input_mut(|input| {
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                    }) =>
            {
                FormResult::Cancel
            }
            result => result,
        }
    }

    fn create(&self) -> Result<Project, ValidationError> {
        let instrument = self.instrument.instrument()?;
        let mut song = Song::blank();
        song.title = self.title.trim().into();
        song.artist = self.artist.trim().into();
        if !self.contributor.trim().is_empty() {
            song.contributors.push(Contributor {
                name: self.contributor.trim().into(),
                role: "Creator / transcriber".into(),
            });
        }
        song.measures[0].meter = self.meter;
        song.tempos[0].milli_bpm = u32::from(self.bpm) * 1000;
        song.tracks.push(Track {
            id: Uuid::new_v4(),
            name: instrument.name.clone(),
            instrument,
            mixer: Mixer::default(),
            events: Vec::new(),
            articulation_spans: Vec::new(),
            tuplets: Vec::new(),
            performance: None,
        });
        let mut project = Project::new(song);
        if !self.youtube.trim().is_empty() {
            project.recordings.push(Recording::youtube(
                "YouTube recording".into(),
                &self.youtube,
            )?);
        }
        project.validate()?;
        Ok(project)
    }
}

fn field(ui: &mut Ui, label: &str, value: &mut String, hint: &str) {
    let label = ui.label(label);
    ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(240.0),
    )
    .labelled_by(label.id);
    ui.end_row();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_creates_valid_project_and_rejects_bad_tuning_or_link() -> Result<(), ValidationError> {
        let mut form = NewSong::new(InstrumentConfiguration::from_preset(
            InstrumentPreset::Guitar7,
        ));
        assert!(form.create().is_err());
        form.title = "Original Study".into();
        form.artist = "FretForge".into();
        form.contributor = "Example Author".into();
        form.youtube = "https://youtu.be/abcdefghijk".into();
        let project = form.create()?;
        assert_eq!(project.song.title, "Original Study");
        assert_eq!(
            project.song.tracks[0]
                .instrument
                .tuning
                .as_ref()
                .map(|tuning| tuning.open_strings().len()),
            Some(7)
        );
        assert_eq!(project.recordings.len(), 1);
        form.youtube = "https://example.test/watch?v=abcdefghijk".into();
        assert!(form.create().is_err());
        form.youtube.clear();
        form.instrument.pitches[0] = "bad pitch".into();
        assert!(form.create().is_err());
        Ok(())
    }
}
