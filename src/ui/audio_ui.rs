//! Audio settings and persistent per-track mixer controls.
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Instant,
};

use eframe::egui::{self, ComboBox, Slider, Ui};
use fretforge::{
    audio::{
        bank::{self, GUITARS, Library, LibraryInfo, Preset},
        device::{self, DeviceChoice, Settings},
        preview,
    },
    music::Track,
    transport::State,
};

use super::{FretForge, audition::Audition, preferences::Workspace};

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
        if workspace != Workspace::Settings {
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

    pub(super) fn release_preview(&mut self) {
        self.preview = Audition::default();
        self.preview_armed = false;
        self.preview_settings = None;
    }

    fn audition(&mut self, draft: &Settings) {
        let mut settings = draft.clone();
        settings.silent = false;
        let song = preview::comparison(
            Preset {
                bank: 0,
                program: self.preview_program.unwrap_or(27),
            },
            self.preview_library
                .and_then(|library| settings.library_key(library)),
        );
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

        ui.heading("Audio");
        ui.horizontal_wrapped(|ui| {
            let selected = match &draft.device {
                None => "System default",
                Some(id) => panel
                    .devices
                    .iter()
                    .find(|device| &device.id == id)
                    .map_or("Unavailable device", |device| &device.name),
            };
            let previous = draft.device.clone();
            ComboBox::from_label("Output device")
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut draft.device, None, "System default");
                    for device in &panel.devices {
                        ui.selectable_value(
                            &mut draft.device,
                            Some(device.id.clone()),
                            &device.name,
                        );
                    }
                });
            if draft.device != previous {
                panel.rates = device::rates(draft.device.as_deref());
            }
            if ui.button("Refresh Devices").clicked() {
                panel.draft = Some(draft.clone());
                panel.refresh_devices();
                panel.draft = None;
            }
        });
        if !panel.error.is_empty() {
            ui.label(&panel.error);
        }
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_label("Sample rate")
                .selected_text(
                    draft
                        .rate
                        .map_or_else(|| "Device default".into(), |rate| format!("{rate} Hz")),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut draft.rate, None, "Device default");
                    for &rate in &panel.rates {
                        ui.selectable_value(&mut draft.rate, Some(rate), format!("{rate} Hz"));
                    }
                });
            ComboBox::from_label("Requested buffer")
                .selected_text(draft.buffer.map_or_else(
                    || "Device default".into(),
                    |frames| format!("{frames} frames"),
                ))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut draft.buffer, None, "Device default");
                    for frames in [64, 128, 256, 512, 1024, 2048] {
                        ui.selectable_value(
                            &mut draft.buffer,
                            Some(frames),
                            format!("{frames} frames"),
                        );
                    }
                })
                .response
                .on_hover_text("The device can select a different effective buffer size.");
        });
        ui.separator();
        ui.heading("Instrument Libraries");
        ui.collapsing("FretForge Recorded GM 1.0", |ui| {
            ui.label(format!("{:.1} MiB · General MIDI instruments, variations and drum kits · MIT / CC0", bank::RECORDED.len() as f64 / 1048576.0));
            ui.label("FluidR3 GM with FreePats recorded electric guitars, classical guitar, and electric bass.");
            ui.hyperlink_to("FluidR3 source and license", "https://github.com/pianobooster/fluid-soundfont");
            ui.hyperlink_to("Full-size FreePats clean guitar", "https://freepats.zenvoid.org/ElectricGuitar/clean-electric-guitar.html");
            ui.hyperlink_to("Full-size FreePats distorted guitar", "https://freepats.zenvoid.org/ElectricGuitar/distorted-electric-guitar.html");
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
        ui.horizontal_wrapped(|ui| {
            if ui.button("Import SoundFont").clicked() {
                panel.choose_bank = true;
            }
            if ui
                .add_enabled(
                    draft.bank.is_some(),
                    egui::Button::new("Remove Custom Library"),
                )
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
            let mut selected = draft.preferred_library();
            let before = selected;
            ComboBox::from_label("Default library")
                .selected_text(selected.label())
                .show_ui(ui, |ui| {
                    for library in Library::ALL {
                        if (library != Library::Custom || draft.bank.is_some())
                            && ui
                                .selectable_value(&mut selected, library, library.label())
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
            ComboBox::from_label("Default guitar")
                .selected_text(guitar)
                .show_ui(ui, |ui| {
                    for (name, program) in GUITARS {
                        if ui
                            .selectable_value(&mut draft.default_guitar, *program, *name)
                            .clicked()
                        {
                            ui.close();
                        }
                    }
                });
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
        ui.horizontal_wrapped(|ui| {
            let mut program = panel.preview_program.unwrap_or(27);
            let name = GUITARS
                .iter()
                .copied()
                .chain([("Fingered bass", 33), ("Picked bass", 34)])
                .find(|(_, value)| *value == program)
                .map_or("Clean electric", |(name, _)| name);
            ComboBox::from_label("Audition preset")
                .selected_text(name)
                .show_ui(ui, |ui| {
                    for (name, value) in GUITARS
                        .iter()
                        .copied()
                        .chain([("Fingered bass", 33), ("Picked bass", 34)])
                    {
                        if ui.selectable_value(&mut program, value, name).clicked() {
                            ui.close();
                        }
                    }
                });
            panel.preview_program = Some(program);
            ComboBox::from_label("Audition library")
                .selected_text(
                    panel
                        .preview_library
                        .map_or("Default library", Library::label),
                )
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_value(&mut panel.preview_library, None, "Default library")
                        .clicked()
                    {
                        ui.close();
                    }
                    for library in Library::ALL {
                        if (library != Library::Custom || draft.bank.is_some())
                            && ui
                                .selectable_value(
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
            if ui
                .add_enabled(can_audition, egui::Button::new("Audition Instrument"))
                .on_disabled_hover_text(
                    "Choose Synthesized playback or Silent practice to audition an instrument.",
                )
                .clicked()
            {
                self.session.playback.pause(Instant::now());
                panel.audition(&draft);
            }
            if ui.button("Stop Audition").clicked() {
                panel.preview_armed = false;
                panel.preview.stop();
            }
        });
        if panel.preview_armed {
            ui.label("Preparing instrument audition…");
        } else if panel.preview.state() == State::Playing {
            ui.label("Audition playing");
        }
        if !panel.preview_error.is_empty() {
            ui.label(&panel.preview_error);
        }
        if ui
            .add(
                Slider::new(&mut draft.master, 0..=100)
                    .suffix("%")
                    .text("Master volume"),
            )
            .changed()
        {
            self.preferences.audio.master = draft.master;
            self.session.playback.set_master(draft.master);
        }
        ui.add(
            Slider::new(&mut draft.visual_offset_ms, -500..=500)
                .suffix(" ms")
                .text("Visual cursor offset"),
        )
        .on_hover_text("Positive offsets move the cursor ahead of estimated audio presentation.");
        if ui.button("Apply Audio Settings").clicked() {
            draft.normalize();
            self.preferences.audio = draft.clone();
            self.session.playback.reconfigure(
                draft.clone(),
                self.session.document.as_ref().map(|doc| &doc.project.song),
            );
        }
        panel.draft = Some(draft);
        diagnostics(ui, &self.session.playback);
    }

    pub(super) fn mix_workspace(&mut self, ui: &mut Ui) {
        ui.label("Track levels, mute, solo and instrument routing are saved with the project. Master volume is local.");
        if ui
            .add(
                Slider::new(&mut self.preferences.audio.master, 0..=100)
                    .suffix("%")
                    .text("Master volume"),
            )
            .changed()
        {
            self.session
                .playback
                .set_master(self.preferences.audio.master);
        }
        diagnostics(ui, &self.session.playback);
        let Some(document) = &mut self.session.document else {
            ui.label("Open a project to mix its tracks.");
            return;
        };
        if document.project.song.tracks.is_empty() {
            ui.label("This project has no instrument tracks.");
        }
        for (index, track) in document.project.song.tracks.iter_mut().enumerate() {
            ui.push_id(track.id, |ui| {
                ui.separator();
                ui.strong(&track.name);
                ui.label(&track.instrument.name);
                let before = super::projects::TrackSettings::read(track);
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        Slider::new(&mut track.mixer.volume, 0..=100)
                            .suffix("%")
                            .text("Volume"),
                    );
                    ui.add(Slider::new(&mut track.mixer.pan, -100..=100).text("Pan"));
                    mix_buttons(ui, track);
                });
                preset_row(ui, track, self.preferences.audio.default_guitar);
                library_row(ui, track, &self.preferences.audio);
                if document
                    .changes
                    .record_track(&mut document.revision, track, before)
                {
                    self.session.playback.mix_track(index, track);
                }
            });
        }
    }
}

pub(super) fn mix_buttons(ui: &mut Ui, track: &mut Track) {
    ui.checkbox(&mut track.mixer.muted, "Mute")
        .on_hover_text("Mute this track in the saved project.");
    ui.checkbox(&mut track.mixer.solo, "Solo")
        .on_hover_text("Solo this track in the saved project.");
}

fn preset_row(ui: &mut Ui, track: &mut Track, guitar: u8) {
    let mut preset = Preset::for_track(track, guitar);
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
    ui.horizontal_wrapped(|ui| {
        ComboBox::from_label("Instrument preset")
            .selected_text(name)
            .show_ui(ui, |ui| {
                if ui.button("Use track default").clicked() {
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
                    if ui
                        .selectable_value(&mut preset, Preset { bank, program }, label)
                        .clicked()
                    {
                        explicit = true;
                        ui.close();
                    }
                }
            });
        ui.add(
            egui::DragValue::new(&mut preset.program)
                .range(0..=127)
                .prefix("GM program "),
        )
        .on_hover_text(
            "Zero-based: acoustic grand piano is program 0. On a drum track, this selects a kit.",
        );
    });
    apply_preset_choice(track, preset, automatic, explicit || preset != previous);
}

fn apply_preset_choice(track: &mut Track, preset: Preset, automatic: bool, explicit: bool) {
    if automatic
        && track
            .instrument
            .preset
            .as_deref()
            .is_some_and(|key| key.starts_with("gm:"))
    {
        track.instrument.preset = None;
    } else if explicit && !automatic {
        track.instrument.preset = Some(preset.project_key());
    }
}

fn library_row(ui: &mut Ui, track: &mut Track, settings: &Settings) {
    let label = match track.instrument.library.as_deref() {
        None => "Default library",
        Some(key) => settings
            .resolve_library(Some(key))
            .map_or("Unavailable library", Library::label),
    };
    ComboBox::from_label("Track library")
        .selected_text(label)
        .show_ui(ui, |ui| {
            if ui
                .selectable_value(&mut track.instrument.library, None, "Default library")
                .clicked()
            {
                ui.close();
            }
            for library in Library::ALL {
                if let Some(key) = settings.library_key(library)
                    && (library != Library::Custom || settings.bank.is_some())
                    && ui
                        .selectable_value(&mut track.instrument.library, Some(key), library.label())
                        .clicked()
                {
                    ui.close();
                }
            }
        });
}

fn diagnostics(ui: &mut Ui, audition: &Audition) {
    if audition.pending_setup() {
        ui.label("Preparing audio output…");
    }
    if !audition.status().is_empty() {
        ui.label(audition.status());
    }
    if let Some(output) = audition.output() {
        let d = output.diagnostics();
        ui.label(format!(
            "{} · {} · {} Hz · {} channels · {}",
            output.backend,
            output.device,
            output.config.sample_rate,
            output.config.channels,
            output.format
        ));
        if d.frames > 0 {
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
        }
    } else if !audition.pending_setup() {
        ui.label("Silent preview is available. Open a project to initialize output.");
    }
}
