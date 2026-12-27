//! Audio settings and persistent per-track mixer controls.
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Instant,
};

use eframe::egui::{self, ComboBox, Ui};
use fretforge::{
    audio::{
        bank::{self, GUITARS, Library, LibraryInfo, Preset, SOUNDS},
        device::{self, DeviceChoice, Settings},
        preview,
    },
    music::Track,
    transport::State,
};

use super::{
    FretForge,
    audition::Audition,
    design::{self, Icon, Type, Unit, slider},
    preferences::Workspace,
};

#[derive(Default)]
pub(super) struct AudioPanel {
    draft: Option<Settings>,
    devices: Vec<DeviceChoice>,
    rates: Vec<u32>,
    error: String,
    choose_bank: bool,
    inspection: Option<Receiver<Result<LibraryInfo, String>>>,
    custom_info: Option<Result<LibraryInfo, String>>,
    preview: Audition,
    preview_settings: Option<Settings>,
    preview_program: Option<u8>,
    preview_library: Option<Library>,
    preview_armed: bool,
    preview_error: String,
    /// The program that is playing or about to play.
    previewing: Option<u8>,
}

impl AudioPanel {
    pub fn pick_soundfont(&mut self, frame: &eframe::Frame) {
        if std::mem::take(&mut self.choose_bank)
            && let Some(path) = rfd::FileDialog::new()
                .set_parent(frame)
                .set_title("Choose a SoundFont")
                .add_filter("SoundFont", &["sf2"])
                .pick_file()
            && let Some(draft) = &mut self.draft
        {
            if draft.bank.as_ref() != Some(&path) {
                draft.custom_id = Some(uuid::Uuid::new_v4());
            }
            draft.bank = Some(path.clone());
            self.inspect_path(path);
        }
    }

    fn inspect_path(&mut self, path: PathBuf) {
        self.custom_info = None;
        self.inspection = None;
        let (sender, receiver) = mpsc::sync_channel(1);
        match std::thread::Builder::new()
            .name("fretforge-sf2-inspect".into())
            .spawn(move || {
                let _ = sender.send(bank::inspect(&path));
            }) {
            Ok(_) => self.inspection = Some(receiver),
            Err(error) => self.custom_info = Some(Err(error.to_string())),
        }
    }

    pub fn update(&mut self, ctx: &egui::Context, workspace: Workspace) {
        if let Some(receiver) = &self.inspection {
            match receiver.try_recv() {
                Ok(result) => {
                    self.custom_info = Some(result);
                    self.inspection = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.custom_info = Some(Err("SoundFont inspection stopped.".into()));
                    self.inspection = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if !matches!(workspace, Workspace::Settings | Workspace::Mixer) {
            if self.preview_settings.take().is_some() {
                self.preview = Audition::default();
                self.preview_armed = false;
            }
            return;
        }
        if self.preview_settings.is_some() {
            let now = Instant::now();
            self.preview.update(now);
            if self.preview_armed && !self.preview.pending_setup() {
                self.preview_armed = false;
                if self.preview.synthesized() {
                    self.preview.play(now);
                } else {
                    self.preview_error = self.preview.status().into();
                }
            }
        }
        if self.inspection.is_some()
            || self.preview.pending_setup()
            || self.preview.state() == State::Playing
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(35));
        }
    }

    pub(super) fn stop_preview(&mut self) {
        self.preview_armed = false;
        self.preview.stop();
    }

    /// The sound being tried now, if any.
    fn trying(&self) -> Option<u8> {
        self.previewing
            .filter(|_| self.preview_armed || self.preview.state() == State::Playing)
    }

    /// Starts a sound, or stops it when it is already playing.
    fn toggle(&mut self, settings: &Settings, program: u8) {
        if self.trying() == Some(program) {
            self.stop_preview();
        } else {
            self.audition(settings, program, None);
        }
    }

    pub(super) fn release_preview(&mut self) {
        self.preview = Audition::default();
        self.preview_armed = false;
        self.preview_settings = None;
    }

    fn audition(&mut self, draft: &Settings, program: u8, library: Option<Library>) {
        let mut settings = draft.clone();
        settings.silent = false;
        let song = preview::comparison(
            Preset { bank: 0, program },
            library.and_then(|library| settings.library_key(library)),
        );
        self.previewing = Some(program);
        self.preview_error.clear();
        self.preview.stop();
        if self.preview_settings.as_ref() != Some(&settings) || !self.preview.synthesized() {
            self.preview.set_preview_song(&song, settings.clone());
            self.preview_settings = Some(settings);
            self.preview_armed = true;
        } else if let Some(track) = song.tracks.first() {
            self.preview.mix_track(0, track);
            self.preview.play(Instant::now());
        }
    }

    fn refresh_devices(&mut self) {
        match device::devices() {
            Ok(devices) => {
                self.devices = devices;
                self.error.clear();
            }
            Err(error) => {
                self.devices.clear();
                self.error = error;
            }
        }
        self.rates = device::rates(
            self.draft
                .as_ref()
                .and_then(|draft| draft.device.as_deref()),
        );
    }
}

impl FretForge {
    pub(super) fn audio_settings(&mut self, ui: &mut Ui) {
        let can_audition = self.session.source != super::PlaybackSource::YouTube;
        let panel = &mut self.audio_panel;
        if panel.draft.is_none() {
            panel.draft = Some(self.preferences.audio.clone());
            if let Some(path) = self.preferences.audio.bank.clone() {
                panel.inspect_path(path);
            }
            panel.refresh_devices();
        }
        let Some(mut draft) = panel.draft.take() else {
            return;
        };
        draft.master = self.preferences.audio.master;
        draft.silent = self.session.local_source == super::PlaybackSource::Silent;

        design::group(ui, "Audio output", |ui| {
            let selected = match &draft.device {
                None => "System default",
                Some(id) => panel
                    .devices
                    .iter()
                    .find(|device| &device.id == id)
                    .map_or("Unavailable device", |device| &device.name),
            };
            let previous = draft.device.clone();
            design::combo(ui, "Output device", selected, |ui| {
                crate::ui::design::option(ui, &mut draft.device, None, "System default");
                for device in &panel.devices {
                    crate::ui::design::option(
                        ui,
                        &mut draft.device,
                        Some(device.id.clone()),
                        &device.name,
                    );
                }
            })
            .on_hover_text(selected);
            if draft.device != previous {
                panel.rates = device::rates(draft.device.as_deref());
            }
            let width = ui.available_width();
            if design::wide_button(ui, "Refresh Devices", width).clicked() {
                panel.draft = Some(draft.clone());
                panel.refresh_devices();
                panel.draft = None;
            }
            if !panel.error.is_empty() {
                ui.label(&panel.error);
            }
            let rate = draft
                .rate
                .map_or_else(|| "Device default".into(), |rate| format!("{rate} Hz"));
            design::combo(ui, "Sample rate", rate, |ui| {
                crate::ui::design::option(ui, &mut draft.rate, None, "Device default");
                for &rate in &panel.rates {
                    crate::ui::design::option(
                        ui,
                        &mut draft.rate,
                        Some(rate),
                        format!("{rate} Hz"),
                    );
                }
            });
            let buffer = draft.buffer.map_or_else(
                || "Device default".into(),
                |frames| format!("{frames} frames"),
            );
            design::combo(ui, "Requested buffer", buffer, |ui| {
                crate::ui::design::option(ui, &mut draft.buffer, None, "Device default");
                for frames in [64, 128, 256, 512, 1024, 2048] {
                    crate::ui::design::option(
                        ui,
                        &mut draft.buffer,
                        Some(frames),
                        format!("{frames} frames"),
                    );
                }
            })
            .on_hover_text("The device can select a different effective buffer size.");
            if slider(
                ui,
                "Master volume",
                &mut draft.master,
                0..=100,
                Unit::Percent,
            )
            .changed()
            {
                self.preferences.audio.master = draft.master;
                self.session.playback.set_master(draft.master);
            }
            slider(
                ui,
                "Visual cursor offset",
                &mut draft.visual_offset_ms,
                -500..=500,
                Unit::Milliseconds,
            )
            .on_hover_text(
                "Positive offsets move the cursor ahead of estimated audio presentation.",
            );
        });
        let mut play = None;
        design::group(ui, "Sounds", |ui| {
            ui.label("FretForge picks a sound for every track from its song. Try the sounds here, or change one track in the Mixer.");
            for &(name, program) in SOUNDS {
                design::field_row(ui, name, |ui| {
                    play_button(
                        ui,
                        name,
                        panel.trying() == Some(program),
                        can_audition,
                        || {
                            play = Some(program);
                        },
                    )
                });
            }
            preview_status(ui, panel);
        });
        if let Some(program) = play {
            self.session.playback.pause(Instant::now());
            panel.toggle(&draft, program);
        }
        egui::CollapsingHeader::new("Advanced sound options")
            .id_salt("advanced_sounds")
            .show_unindented(ui, |ui| {
        design::group(ui, "Instrument libraries", |ui| {
            ui.collapsing("FretForge Recorded GM 1.1", |ui| {
                ui.label(format!(
                    "{:.1} MiB · General MIDI instruments, variations and drum kits · MIT / CC0",
                    (bank::RECORDED.len() + bank::RAW_GUITAR.len()) as f64 / 1048576.0
                ));
                ui.label("FluidR3 GM with FreePats recordings of a raw electric guitar, classical guitar and electric bass. The electric guitar plays through a built-in amplifier.");
                for (name, url) in [
                    ("FluidR3 source and license", "https://github.com/pianobooster/fluid-soundfont"),
                    ("Full-size FreePats electric guitars", "https://freepats.zenvoid.org/ElectricGuitar/clean-electric-guitar.html"),
                    ("Full-size FreePats distorted guitar", "https://freepats.zenvoid.org/ElectricGuitar/distorted-electric-guitar.html"),
                ] {
                    crate::ui::design::flat(ui.hyperlink_to(name, url));
                }
            });
            ui.collapsing("FretForge Compact GM 1.0", |ui| {
                ui.label(format!(
                    "{:.0} KiB · 128 GM programs and standard percussion · CC0",
                    bank::COMPACT_BYTES as f64 / 1024.0
                ));
                ui.label("Original generated PCM from the FretForge repository.");
            });
            if let Some(path) = &draft.bank {
                ui.horizontal_wrapped(|ui| {
                    ui.label(path.file_name().unwrap_or_default().to_string_lossy())
                        .on_hover_text(path.display().to_string());
                    if !path.is_file() {
                        ui.label("Unavailable");
                    }
                });
            }
            if panel.inspection.is_some() {
                ui.label("Reading SoundFont presets…");
            }
            if let Some(result) = &panel.custom_info {
                match result {
                    Ok(info) => {
                        ui.collapsing(
                            format!(
                                "{} · {} presets · {:.1} MiB",
                                info.name,
                                info.presets.len(),
                                info.bytes as f64 / 1048576.0
                            ),
                            |ui| {
                                ui.label(
                                    "Imported local SF2. Licensing follows its original distribution.",
                                );
                                egui::ScrollArea::vertical()
                                    .id_salt("custom_preset_list")
                                    .max_height(160.0)
                                    .show_rows(
                                        ui,
                                        ui.text_style_height(&egui::TextStyle::Body),
                                        info.presets.len(),
                                        |ui, range| {
                                            for preset in &info.presets[range] {
                                                ui.label(preset);
                                            }
                                        },
                                    );
                            },
                        );
                    }
                    Err(error) => {
                        ui.label(error);
                    }
                }
            }
            let mut selected = draft.preferred_library();
            let before = selected;
            design::combo(ui, "Default library", selected.label(), |ui| {
                for library in Library::ALL {
                    if (library != Library::Custom || draft.bank.is_some())
                        && crate::ui::design::option(ui, &mut selected, library, library.label())
                            .clicked()
                    {
                        ui.close();
                    }
                }
            });
            if selected != before {
                draft.default_library = Some(selected);
            }
            let guitar = GUITARS
                .iter()
                .find(|(_, program)| *program == draft.default_guitar)
                .map_or("Other GM preset", |(name, _)| *name);
            design::combo(ui, "Default guitar", guitar, |ui| {
                for (name, program) in GUITARS {
                    if crate::ui::design::option(ui, &mut draft.default_guitar, *program, *name)
                        .clicked()
                    {
                        ui.close();
                    }
                }
            });
            for track in self
                .session
                .document
                .iter()
                .flat_map(|doc| &doc.project.song.tracks)
            {
                if let Some(ref key) = track.instrument.library
                    && draft.resolve_library(Some(key)).is_none()
                {
                    ui.label(format!(
                        "{} · library unavailable, using fallback",
                        track.name
                    ));
                }
            }
            ui.horizontal(|ui| {
                let width = design::share(ui, 2);
                if design::wide_button(ui, "Import SoundFont", width).clicked() {
                    panel.choose_bank = true;
                }
                if ui
                    .add_enabled_ui(draft.bank.is_some(), |ui| {
                        design::wide_button(ui, "Remove Custom Library", width)
                    })
                    .inner
                    .clicked()
                {
                    draft.bank = None;
                    draft.custom_id = None;
                    panel.inspection = None;
                    panel.custom_info = None;
                    if draft.default_library == Some(Library::Custom) {
                        draft.default_library = Some(Library::Recorded);
                    }
                }
            });
        });
        design::group(ui, "Try a sound", |ui| {
            let sounds = || {
                GUITARS
                    .iter()
                    .copied()
                    .chain([("Fingered bass", 33), ("Picked bass", 34)])
            };
            let mut program = panel.preview_program.unwrap_or(27);
            let name = sounds()
                .find(|(_, value)| *value == program)
                .map_or("Clean electric", |(name, _)| name);
            design::combo(ui, "Audition preset", name, |ui| {
                for (name, value) in sounds() {
                    if crate::ui::design::option(ui, &mut program, value, name).clicked() {
                        ui.close();
                    }
                }
            });
            panel.preview_program = Some(program);
            let library = panel
                .preview_library
                .map_or("Default library", Library::label);
            design::combo(ui, "Audition library", library, |ui| {
                if crate::ui::design::option(
                    ui,
                    &mut panel.preview_library,
                    None,
                    "Default library",
                )
                .clicked()
                {
                    ui.close();
                }
                for library in Library::ALL {
                    if (library != Library::Custom || draft.bank.is_some())
                        && crate::ui::design::option(
                            ui,
                            &mut panel.preview_library,
                            Some(library),
                            library.label(),
                        )
                        .clicked()
                    {
                        ui.close();
                    }
                }
            });
            ui.horizontal(|ui| {
                let width = design::share(ui, 2);
                if ui
                    .add_enabled_ui(can_audition, |ui| {
                        design::wide_button(ui, "Audition Instrument", width)
                    })
                    .inner
                    .on_disabled_hover_text(
                        "Choose Synthesized playback or Silent practice to audition an instrument.",
                    )
                    .clicked()
                {
                    self.session.playback.pause(Instant::now());
                    let library = panel.preview_library;
                    panel.audition(&draft, program, library);
                }
                if design::wide_button(ui, "Stop Audition", width).clicked() {
                    panel.stop_preview();
                }
            });
            preview_status(ui, panel);
        });
            });
        ui.add_space(design::spacing::XS);
        let width = ui.available_width();
        if design::action_sized(ui, "Apply Audio Settings", design::Action::Primary, width)
            .on_hover_text("Use the audio output and instrument library settings above.")
            .clicked()
        {
            draft.normalize();
            self.preferences.audio = draft.clone();
            self.session.playback.reconfigure(
                draft.clone(),
                self.session.document.as_ref().map(|doc| &doc.project.song),
            );
        }
        panel.draft = Some(draft);
    }

    pub(super) fn mix_workspace(&mut self, ui: &mut Ui) {
        let can_audition = self.session.source != super::PlaybackSource::YouTube;
        let trying = self.audio_panel.trying();
        let mut play = None;
        design::group(ui, "Master", |ui| {
            if slider(
                ui,
                "Master volume",
                &mut self.preferences.audio.master,
                0..=100,
                Unit::Percent,
            )
            .changed()
            {
                self.session
                    .playback
                    .set_master(self.preferences.audio.master);
            }
            ui.small("Saved on this computer. Track settings below are saved with the project.");
        });
        if let Some(document) = &mut self.session.document {
            if document.project.song.tracks.is_empty() {
                ui.label("This project has no instrument tracks.");
            }
            for (index, track) in document.project.song.tracks.iter_mut().enumerate() {
                let before = super::projects::TrackSettings::read(track);
                ui.push_id(track.id, |ui| {
                    design::group(ui, "", |ui| {
                        let settings = &self.preferences.audio;
                        track_strip(ui, track, settings, trying, can_audition, &mut play);
                    });
                });
                if document
                    .changes
                    .record_track(&mut document.revision, track, before)
                {
                    self.session.playback.mix_track(index, track);
                }
            }
        } else {
            ui.label("Open a project to mix its tracks.");
        }
        if let Some(program) = play {
            self.session.playback.pause(Instant::now());
            self.audio_panel.toggle(&self.preferences.audio, program);
        }
        if !self.audio_panel.preview_error.is_empty() {
            ui.label(&self.audio_panel.preview_error);
        }
        design::group(ui, "", |ui| diagnostics(ui, &self.session.playback));
    }
}

fn preview_status(ui: &mut Ui, panel: &AudioPanel) {
    if panel.preview_armed {
        ui.label("Preparing the sound…");
    }
    if !panel.preview_error.is_empty() {
        ui.label(&panel.preview_error);
    }
}

/// Plays a short phrase with one sound, or stops it.
fn play_button(
    ui: &mut Ui,
    name: &str,
    playing: bool,
    enabled: bool,
    mut pressed: impl FnMut(),
) -> egui::Response {
    let (icon, label) = if playing {
        (Icon::Stop, format!("Stop {name}"))
    } else {
        (Icon::Play, format!("Play {name}"))
    };
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            design::icon_button(ui, icon, &label, &label, 32.0, None)
        })
        .inner
        .on_disabled_hover_text("Choose Synthesized playback or Silent practice to try sounds.");
    if response.clicked() {
        pressed();
    }
    response
}

/// A plain name for a sound, or None for the less common General MIDI instruments.
fn sound_name(preset: Preset) -> Option<&'static str> {
    if preset.bank == 128 {
        return Some("Drums");
    }
    SOUNDS
        .iter()
        .chain(GUITARS)
        .chain(&[("Picked bass", 34), ("Acoustic grand piano", 0)])
        .find(|(_, program)| *program == preset.program)
        .map(|(name, _)| *name)
}

/// Automatic, or one of a few sounds. Each has a play button.
fn sound_row(
    ui: &mut Ui,
    track: &mut Track,
    settings: &Settings,
    trying: Option<u8>,
    can_audition: bool,
    play: &mut Option<u8>,
) {
    let current = settings.sound(track);
    let name = sound_name(current).unwrap_or("Song instrument");
    let picked = Preset::picked(track);
    let selected = if picked.is_some() {
        name.to_owned()
    } else {
        format!("Automatic · {name}")
    };
    design::field_row(ui, "Sound", |ui| {
        ComboBox::from_id_salt("Track sound")
            .selected_text(selected)
            .width(ui.available_width().min(240.0))
            .truncate()
            .height(400.0)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                if design::flat(ui.selectable_label(picked.is_none(), "Automatic")).clicked() {
                    track.instrument.sound = None;
                    ui.close();
                }
                for &(name, program) in SOUNDS {
                    let preset = Preset { bank: 0, program };
                    let size = egui::vec2(ui.available_width(), design::spacing::COMPACT_CONTROL);
                    let row = egui::Layout::right_to_left(egui::Align::Center);
                    ui.allocate_ui_with_layout(size, row, |ui| {
                        play_button(ui, name, trying == Some(program), can_audition, || {
                            *play = Some(program);
                        });
                        let choice = egui::Layout::top_down_justified(egui::Align::Min);
                        ui.with_layout(choice, |ui| {
                            let label = ui.selectable_label(picked == Some(preset), name);
                            if design::flat(label).clicked() {
                                track.instrument.sound = Some(preset.project_key());
                                ui.close();
                            }
                        });
                    });
                }
            })
            .response
    });
}

/// One track's name, mute and solo, levels and sound.
fn track_strip(
    ui: &mut Ui,
    track: &mut Track,
    settings: &Settings,
    trying: Option<u8>,
    can_audition: bool,
    play: &mut Option<u8>,
) {
    ui.horizontal(|ui| {
        let size = egui::vec2(32.0, design::spacing::COMPACT_CONTROL);
        let names = (ui.available_width() - 2.0 * (size.x + design::spacing::DEFAULT)).max(40.0);
        ui.allocate_ui_with_layout(
            egui::vec2(names, size.y),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(names);
                ui.add(egui::Label::new(Type::Section.text(&track.name)).truncate());
                ui.add(egui::Label::new(Type::Secondary.text(&track.instrument.name)).truncate());
            },
        );
        for (glyph, name, value) in [
            ("M", "Mute", &mut track.mixer.muted),
            ("S", "Solo", &mut track.mixer.solo),
        ] {
            let response = design::tile(ui, *value, glyph, name, size);
            design::tooltips::show(
                &response,
                format!("{name} this track in the saved project."),
            );
            if response.clicked() {
                *value = !*value;
            }
        }
    });
    let levels = |ui: &mut Ui, track: &mut Track, pan: bool| {
        if pan {
            slider(ui, "Pan", &mut track.mixer.pan, -100..=100, Unit::None);
        } else {
            let volume = &mut track.mixer.volume;
            slider(ui, "Volume", volume, 0..=100, Unit::Percent);
        }
    };
    if ui.available_width() < 520.0 {
        levels(ui, track, false);
        levels(ui, track, true);
    } else {
        let gap = std::mem::replace(&mut ui.spacing_mut().item_spacing.x, design::spacing::XL);
        ui.columns(2, |columns| {
            for column in columns.iter_mut() {
                column.spacing_mut().item_spacing.x = gap;
            }
            levels(&mut columns[0], track, false);
            levels(&mut columns[1], track, true);
        });
        ui.spacing_mut().item_spacing.x = gap;
    }
    sound_row(ui, track, settings, trying, can_audition, play);
    egui::CollapsingHeader::new("Advanced")
        .id_salt("track_sound")
        .show(ui, |ui| {
            preset_row(ui, track, settings);
            library_row(ui, track, settings);
        });
}

fn preset_row(ui: &mut Ui, track: &mut Track, settings: &Settings) {
    let mut preset = settings.sound(track);
    let previous = preset;
    let name = if preset.bank == 128 {
        "Drum kit"
    } else if preset.program == 0 {
        "Acoustic grand piano"
    } else if preset.program == 33 {
        "Fingered bass"
    } else if preset.program == 34 {
        "Picked bass"
    } else {
        GUITARS
            .iter()
            .find(|(_, program)| *program == preset.program)
            .map_or("General MIDI", |(name, _)| *name)
    };
    let mut automatic = false;
    let mut explicit = false;
    design::field_row(ui, "Instrument", |ui| {
        ui.add(
            egui::DragValue::new(&mut preset.program)
                .range(0..=127)
                .prefix("GM program "),
        )
        .on_hover_text(
            "General MIDI program, counted from zero: acoustic grand piano is program 0. On a drum track, this selects a kit.",
        );
        let width = ui.available_width().min(190.0);
        ComboBox::from_id_salt("Instrument preset")
            .selected_text(name)
            .width(width)
            .truncate()
            .show_ui(ui, |ui| {
                if ui.button("Automatic").clicked() {
                    automatic = true;
                    ui.close();
                }
                for (label, bank, program) in
                    GUITARS.iter().map(|&(name, prog)| (name, 0, prog)).chain([
                        ("Fingered bass", 0, 33),
                        ("Picked bass", 0, 34),
                        ("Acoustic grand piano", 0, 0),
                        ("Standard percussion", 128, 0),
                    ])
                {
                    if crate::ui::design::option(ui, &mut preset, Preset { bank, program }, label)
                        .clicked()
                    {
                        explicit = true;
                        ui.close();
                    }
                }
            })
            .response
    });
    apply_preset_choice(track, preset, automatic, explicit || preset != previous);
}

fn apply_preset_choice(track: &mut Track, preset: Preset, automatic: bool, explicit: bool) {
    if automatic {
        track.instrument.sound = None;
    } else if explicit && !automatic {
        track.instrument.sound = Some(preset.project_key());
    }
}

fn library_row(ui: &mut Ui, track: &mut Track, settings: &Settings) {
    let label = match track.instrument.library.as_deref() {
        None => "Default library",
        Some(key) => settings
            .resolve_library(Some(key))
            .map_or("Unavailable library", Library::label),
    };
    design::combo(ui, "Library", label, |ui| {
        if crate::ui::design::option(ui, &mut track.instrument.library, None, "Default library")
            .clicked()
        {
            ui.close();
        }
        for library in Library::ALL {
            if let Some(key) = settings.library_key(library)
                && (library != Library::Custom || settings.bank.is_some())
                && crate::ui::design::option(
                    ui,
                    &mut track.instrument.library,
                    Some(key),
                    library.label(),
                )
                .clicked()
            {
                ui.close();
            }
        }
    });
}

/// Output status, with the technical figures folded away.
pub(super) fn diagnostics(ui: &mut Ui, audition: &Audition) {
    if audition.pending_setup() {
        ui.label("Preparing audio output…");
    }
    if !audition.status().is_empty() {
        ui.label(audition.status());
    }
    let Some(output) = audition.output() else {
        if !audition.pending_setup() {
            ui.label("Silent preview is available. Open a project to initialize output.");
        }
        return;
    };
    let d = output.diagnostics();
    let summary = match (d.errors, d.latency_ms) {
        (0, Some(delay)) => format!("Audio diagnostics · {delay:.0} ms delay · no errors"),
        (0, None) => "Audio diagnostics · no errors".into(),
        (1, _) => "Audio diagnostics · 1 stream error".into(),
        (count, _) => format!("Audio diagnostics · {count} stream errors"),
    };
    egui::CollapsingHeader::new(summary)
        .id_salt("audio_diagnostics")
        .show(ui, |ui| {
            ui.label(format!(
                "{} · {} · {} Hz · {} channels · {}",
                output.backend,
                output.device,
                output.config.sample_rate,
                output.config.channels,
                output.format
            ));
            if d.frames == 0 {
                return;
            }
            let (occurrence, tick) = audition.occurrence(Instant::now());
            ui.label(format!(
                "Buffer {:?} · {} frames in last callback · {} scheduled voices · peak {:.0}%",
                output.config.buffer_size,
                d.frames,
                d.voices,
                d.peak * 100.0
            ));
            ui.label(format!(
                "Estimated output delay {:.1} ms · occurrence {} · expanded tick {:.0}",
                d.latency_ms.unwrap_or_default(),
                occurrence + 1,
                tick
            ));
            ui.label(format!(
                "{} stolen voices · {} peak-protected samples · {} stream errors · {} reported xruns · {} route changes",
                d.steals, d.limited, d.errors, d.xruns, d.reroutes
            ));
        });
}
