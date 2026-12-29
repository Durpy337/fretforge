use std::{fs::File, io::Write};

use fretforge::{
    music::{
        Articulation, ArticulationSpan, BarKind, BendKind, Direction, Event, EventKind,
        HarmonicKind, ImportedArticulation, Instrument, Mixer, Note, Pitch, PitchCurve, PitchPoint,
        Song, SpanTechnique, Track, TransitionTechnique, VibratoSpec, VibratoWidth,
    },
    project::{FORMAT_VERSION, Project},
};
use serde_json::json;
use uuid::Uuid;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn curve(points: &[(u64, i16)]) -> PitchCurve {
    PitchCurve(
        points
            .iter()
            .map(|&(offset_ticks, cents)| PitchPoint {
                offset_ticks,
                cents,
            })
            .collect(),
    )
}

fn notes(event: &mut Event) -> &mut Vec<Note> {
    match &mut event.kind {
        EventKind::Chord(notes) => notes,
        EventKind::Rest => panic!("fixture event must contain notes"),
    }
}

fn study() -> (Project, Uuid) {
    let mut song = Song::blank();
    song.measures.push(song.measures[0].clone());
    let first = Uuid::new_v4();
    let target = Uuid::new_v4();
    song.tracks.push(Track {
        id: Uuid::new_v4(),
        name: "Articulation study".into(),
        instrument: Instrument {
            sound: None,
            library: None,
            name: "Guitar".into(),
            preset: None,
            tuning: None,
        },
        mixer: Mixer::default(),
        events: [(first, 0, 1680, 60), (target, 1, 0, 62)]
            .into_iter()
            .map(|(id, measure, offset_ticks, pitch)| Event {
                measure,
                offset_ticks,
                voice: 0,
                duration_ticks: 240,
                kind: EventKind::Chord(vec![Note {
                    spelling: None,
                    id,
                    pitch: Pitch(pitch),
                    fingering: None,
                    velocity: 90,
                    tie_to: None,
                    articulations: Vec::new(),
                }]),
            })
            .collect(),
        articulation_spans: Vec::new(),
        spare: Vec::new(),
        tuplets: Vec::new(),
        performance: None,
    });
    (Project::new(song), target)
}

fn opaque() -> ImportedArticulation {
    ImportedArticulation {
        source: "example-importer".into(),
        code: "custom-effect".into(),
        payload: json!({
            "source_flags": [1, 9], "parameters": { "intensity": 0.75, "variant": null }
        }),
    }
}

#[test]
fn native_round_trip_preserves_note_articulations_transitions_and_spans() -> TestResult {
    let (mut project, target) = study();
    let track = &mut project.song.tracks[0];
    let first = notes(&mut track.events[0]);
    first[0].articulations = vec![
        Articulation::Transition {
            technique: TransitionTechnique::LegatoSlide,
            target,
        },
        Articulation::SlideIn {
            direction: Direction::Up,
        },
        Articulation::SlideOut {
            direction: Direction::Down,
        },
        Articulation::TremoloPicking {
            subdivision_ticks: 60,
        },
        Articulation::StringBend {
            kind: BendKind::Bend,
            curve: curve(&[(0, 0), (100, 200), (240, 0)]),
        },
        Articulation::MeasuredVibrato(VibratoSpec {
            width: VibratoWidth::Narrow,
            depth_cents: 25,
            period_ticks: 96,
        }),
        Articulation::Accent,
        Articulation::PalmMute,
        Articulation::Imported(opaque()),
    ];
    notes(&mut track.events[1])[0].articulations = vec![
        Articulation::StringBend {
            kind: BendKind::PreBend,
            curve: curve(&[(0, 200)]),
        },
        Articulation::StringBend {
            kind: BendKind::Release,
            curve: curve(&[(0, 200), (160, 0)]),
        },
        Articulation::HarmonicTechnique {
            kind: HarmonicKind::Pinch,
            touch_fret: Some(19),
        },
        Articulation::Trill {
            interval_semitones: 2,
            subdivision_ticks: 60,
        },
        Articulation::PickStroke {
            direction: Direction::Down,
        },
        Articulation::TremoloBar {
            kind: BarKind::Whammy,
            curve: curve(&[(0, 0), (200, 150)]),
        },
        Articulation::AmplitudeTremolo {
            period_ticks: 96,
            depth_percent: 50,
        },
    ];
    track.articulation_spans = vec![
        ArticulationSpan {
            start_tick: 1440,
            end_tick: 2400,
            technique: SpanTechnique::TremoloBar {
                kind: BarKind::DiveBomb,
                curve: curve(&[(0, 0), (480, -1800), (960, 0)]),
            },
        },
        ArticulationSpan {
            start_tick: 1680,
            end_tick: 2160,
            technique: SpanTechnique::LetRing,
        },
        ArticulationSpan {
            start_tick: 1680,
            end_tick: 2160,
            technique: SpanTechnique::Imported(opaque()),
        },
    ];

    let directory = tempfile::tempdir()?;
    let path = directory.path().join("articulations.ffsong");
    project.save(&path)?;
    let mut archive = ZipArchive::new(File::open(&path)?)?;
    let manifest: serde_json::Value = serde_json::from_reader(archive.by_name("manifest.json")?)?;
    assert_eq!(manifest["format_version"], FORMAT_VERSION);
    assert_eq!(Project::load(&path)?, project);
    Ok(())
}

#[test]
fn version_one_articulations_open_and_survive_resave() -> TestResult {
    let (mut original, _) = study();
    notes(&mut original.song.tracks[0].events[0])[0].articulations = vec![
        Articulation::Bend { cents: 150 },
        Articulation::Slide,
        Articulation::Vibrato,
        Articulation::HammerOn,
        Articulation::PullOff,
        Articulation::PalmMute,
        Articulation::Harmonic { artificial: false },
        Articulation::DeadNote,
    ];
    let mut song = serde_json::to_value(&original.song)?;
    // A literal v1 articulation list and no track span field, as written by Milestone 002.
    song["tracks"][0]["events"][0]["kind"]["chord"][0]["articulations"] = json!([
        { "bend": { "cents": 150 } }, "slide", "vibrato", "hammer_on", "pull_off",
        "palm_mute", { "harmonic": { "artificial": false } }, "dead_note"
    ]);
    let directory = tempfile::tempdir()?;
    let old_path = directory.path().join("legacy.ffsong");
    let updated_path = directory.path().join("updated.ffsong");
    let mut zip = ZipWriter::new(File::create(&old_path)?);
    zip.start_file("manifest.json", SimpleFileOptions::default())?;
    zip.write_all(&serde_json::to_vec(&json!({
        "format": "fretforge.song", "format_version": 1,
        "project_id": original.id, "application_version": "0.1.0"
    }))?)?;
    zip.start_file("song.json", SimpleFileOptions::default())?;
    serde_json::to_writer(&mut zip, &song)?;
    zip.finish()?;
    let reopened = Project::load(&old_path)?;
    assert_eq!(reopened, original);
    reopened.save(&updated_path)?;
    assert_eq!(Project::load(&updated_path)?, original);
    Ok(())
}

#[test]
fn rejects_invalid_curves_rhythms_and_parameters() {
    for articulation in [
        Articulation::StringBend {
            kind: BendKind::Bend,
            curve: curve(&[]),
        },
        Articulation::StringBend {
            kind: BendKind::Bend,
            curve: curve(&[(1, 0), (80, 100)]),
        },
        Articulation::StringBend {
            kind: BendKind::Bend,
            curve: curve(&[(0, 0), (80, 100), (80, 200)]),
        },
        Articulation::StringBend {
            kind: BendKind::Bend,
            curve: curve(&[(0, 0), (241, 100)]),
        },
        Articulation::StringBend {
            kind: BendKind::Bend,
            curve: curve(&[(0, 0), (80, 2401)]),
        },
        Articulation::StringBend {
            kind: BendKind::PreBend,
            curve: curve(&[(0, 0), (80, 100)]),
        },
        Articulation::StringBend {
            kind: BendKind::Release,
            curve: curve(&[(0, 100), (80, 200)]),
        },
        Articulation::TremoloBar {
            kind: BarKind::DiveBomb,
            curve: curve(&[(0, 0), (80, 100)]),
        },
        Articulation::TremoloPicking {
            subdivision_ticks: 0,
        },
        Articulation::TremoloPicking {
            subdivision_ticks: 241,
        },
        Articulation::Trill {
            interval_semitones: 0,
            subdivision_ticks: 60,
        },
        Articulation::AmplitudeTremolo {
            period_ticks: 240,
            depth_percent: 101,
        },
        Articulation::MeasuredVibrato(VibratoSpec {
            width: VibratoWidth::Wide,
            period_ticks: 0,
            depth_cents: 60,
        }),
        Articulation::HarmonicTechnique {
            kind: HarmonicKind::Tapped,
            touch_fret: Some(0),
        },
        Articulation::Imported(ImportedArticulation {
            source: " ".into(),
            ..opaque()
        }),
    ] {
        let (mut project, _) = study();
        notes(&mut project.song.tracks[0].events[0])[0]
            .articulations
            .push(articulation.clone());
        assert!(project.validate().is_err(), "accepted {articulation:?}");
    }
}

#[test]
fn rejects_invalid_links_and_spans_and_accepts_cross_measure_links() -> TestResult {
    let (mut project, target) = study();
    let events = &mut project.song.tracks[0].events;
    let source = notes(&mut events[0])[0].id;
    notes(&mut events[0])[0]
        .articulations
        .push(Articulation::GraceNote {
            target,
            timing: None,
        });
    project.validate()?;
    notes(&mut project.song.tracks[0].events[1])[0]
        .articulations
        .push(Articulation::Transition {
            technique: TransitionTechnique::PullOff,
            target: source,
        });
    assert!(project.validate().is_err());
    notes(&mut project.song.tracks[0].events[1])[0]
        .articulations
        .clear();

    project.song.tracks[0].events[1].voice = 1;
    assert!(project.validate().is_err());
    project.song.tracks[0].events[1].voice = 0;
    let mut other = project.song.tracks[0].clone();
    other.id = Uuid::new_v4();
    other.events.remove(0);
    project.song.tracks[0].events.remove(1);
    project.song.tracks.push(other);
    assert!(project.validate().is_err());
    project.song.tracks.pop();
    assert!(project.validate().is_err());

    let (mut project, _) = study();
    for (start_tick, end_tick, subdivision_ticks) in [(0, 3841, 60), (10, 10, 1), (1680, 2160, 481)]
    {
        project.song.tracks[0].articulation_spans = vec![ArticulationSpan {
            start_tick,
            end_tick,
            technique: SpanTechnique::TremoloPicking { subdivision_ticks },
        }];
        assert!(project.validate().is_err());
    }
    Ok(())
}
