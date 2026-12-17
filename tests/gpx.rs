#[path = "fixtures/gpx.rs"]
mod fixture;

use std::sync::Arc;

use fretforge::{
    audio::{
        bank::{BankSet, Library, Preset},
        sequence::Sequence,
        synth::{Command, Renderer, TrackMix},
    },
    engraving::Notation,
    import::{self, Container, Format, ImportError, WarningKind},
    music::{Articulation as A, Event, EventKind, Note, TransitionTechnique as T},
    project::Project,
    transport::Timeline,
};

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

fn chord(event: &Event) -> &[Note] {
    match &event.kind {
        EventKind::Chord(notes) => notes,
        EventKind::Rest => &[],
    }
}

#[test]
fn gpx_variants_resolve_written_order_tunings_and_instruments() -> Result {
    let disk = fixture::bcfs(&fixture::study());
    for (container, data) in [
        (Container::Bcfs, disk.clone()),
        (Container::Bcfz, fixture::bcfz_literals(&disk)),
        (Container::Bcfz, guitarpro::io::gpx::compress_bcfz(&disk)),
    ] {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("harbor.gpx");
        std::fs::write(&file, &data)?;
        assert_eq!(Format::detect(&data)?, Format::Gpx);
        let imported = import::load(&file)?;
        let report = &imported.report;
        assert_eq!(report.container, Some(container));
        assert_eq!(report.version.as_deref(), Some("12024"));
        assert_eq!(
            (
                report.measures,
                report.voices,
                report.notes,
                report.rests,
                report.skipped_files
            ),
            (2, 7, 27, 2, 1)
        );
        assert_eq!(report.note_sources.len(), 27);
        assert_eq!(
            report
                .tracks
                .iter()
                .map(|t| t.source_id)
                .collect::<Vec<_>>(),
            [7, 12, 50, 81, 3, 19].map(Some)
        );
        let song = &imported.project.song;
        assert_eq!(
            (&*song.title, &*song.artist, &*song.album),
            ("Harbor Signal", "FretForge", "Original studies")
        );
        assert_eq!(
            song.contributors
                .iter()
                .map(|c| (&*c.name, &*c.role))
                .collect::<Vec<_>>(),
            [
                ("Ada", "Lyrics"),
                ("Riley", "Music"),
                ("Sam", "Transcription")
            ]
        );
        assert_eq!(
            song.tracks
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            ["Six", "Seven", "Eight", "Bass", "Drums", "Keys"]
        );
        for (index, expected) in [
            vec![42, 47, 52, 57, 61, 66],
            vec![35, 40, 45, 50, 54, 59, 64],
            vec![28, 35, 40, 45, 50, 55, 59, 64],
            vec![28, 33, 38, 43],
        ]
        .into_iter()
        .enumerate()
        {
            let tuning = song.tracks[index].instrument.tuning.as_ref().unwrap();
            assert_eq!(
                tuning
                    .open_strings()
                    .iter()
                    .map(|p| p.0)
                    .collect::<Vec<_>>(),
                expected
            );
            assert_eq!(tuning.fret_count(), 24);
        }
        assert_eq!(
            (song.tracks[0].mixer.volume, song.tracks[0].mixer.pan),
            (70, -50)
        );
        assert_eq!(
            song.tracks[4].instrument.preset.as_deref(),
            Some("gm:128:0")
        );
        assert_eq!(song.tracks[5].instrument.preset.as_deref(), Some("gm:0:0"));
        assert!(
            song.tracks[4..]
                .iter()
                .all(|t| t.instrument.tuning.is_none())
        );
        assert_eq!(
            chord(&song.tracks[4].events[0])
                .iter()
                .map(|n| n.pitch.0)
                .collect::<Vec<_>>(),
            [35, 38]
        );
        assert_eq!(chord(&song.tracks[5].events[0])[0].pitch.0, 60);
        assert_eq!(song.measures[0].section.as_deref(), Some("Harbor"));
        assert_eq!(
            (
                song.measures[1].meter.beats,
                song.measures[1].meter.denominator
            ),
            (6, 8)
        );
        assert!(song.measures[0].repeat_start);
        assert_eq!(song.measures[1].repeat_end, Some(2));
        assert_eq!(
            song.tempos
                .iter()
                .map(|t| (t.tick, t.milli_bpm))
                .collect::<Vec<_>>(),
            [(0, 152_000), (2640, 150_000)]
        );
        for kind in [
            WarningKind::Assets,
            WarningKind::Timing,
            WarningKind::Navigation,
            WarningKind::Instrument,
            WarningKind::Technique,
        ] {
            assert!(report.warnings.iter().any(|w| w.kind == kind), "{kind:?}");
        }
        let native = dir.path().join("harbor.ffsong");
        imported.project.save_new(&native)?;
        assert_eq!(Project::load(&native)?.song, *song);
    }
    Ok(())
}

#[test]
fn gpx_graces_ties_exact_intermediate_timing_and_bend_points_survive_import() -> Result {
    let imported = import::import(&fixture::bcfs(&fixture::study()), None)?;
    let song = &imported.project.song;
    let track = &song.tracks[0];
    let timeline = Timeline::new(song);
    let notation = Notation::new(track, &timeline);
    let note = |source_id| {
        let source = imported
            .report
            .note_sources
            .iter()
            .find(|item| item.note == source_id)
            .unwrap();
        let (index, note) = notation.note(source.native).unwrap();
        (&track.events[index], index, note)
    };
    let (grace, index, hammer) = note(111);
    let (main, _, principal) = note(112);
    assert_eq!(
        (
            grace.offset_ticks,
            grace.duration_ticks,
            hammer.pitch.0,
            hammer.velocity
        ),
        (465, 15, 47, 105)
    );
    assert_eq!(
        (
            main.offset_ticks,
            principal.pitch.0,
            principal.fingering.unwrap().fret
        ),
        (480, 49, 7)
    );
    assert!(hammer.articulations.contains(&A::Transition {
        technique: T::HammerOn,
        target: principal.id
    }));
    assert_eq!(notation.events[index].offset, 465);
    let (_, index, _) = note(110);
    assert_eq!(notation.events[index].duration, 480);
    let (_, _, tie) = note(114);
    assert_eq!(tie.tie_to, Some(note(120).2.id));
    let (event, _, bend) = note(121);
    let (principal, index, _) = note(122);
    assert_eq!(
        (
            event.measure,
            event.offset_ticks,
            event.duration_ticks,
            bend.velocity
        ),
        (1, 240, 15, 92)
    );
    assert_eq!(
        (principal.offset_ticks, principal.duration_ticks),
        (255, 225)
    );
    assert_eq!(
        (
            notation.events[index].offset,
            notation.events[index].duration
        ),
        (240, 240)
    );
    assert!(
        bend.articulations
            .iter()
            .all(|a| !matches!(a, A::Transition { .. }))
    );
    let curve = bend
        .articulations
        .iter()
        .find_map(|a| match a {
            A::StringBend { curve, .. } => Some(curve),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        curve
            .0
            .iter()
            .map(|p| (p.offset_ticks, p.cents))
            .collect::<Vec<_>>(),
        [(0, 0), (8, 50), (15, 200)]
    );
    assert!(note(123).2.articulations.contains(&A::Transition {
        technique: T::LegatoSlide,
        target: note(124).2.id
    }));
    assert!(
        note(123)
            .2
            .articulations
            .iter()
            .any(|a| matches!(a, A::SlideIn { .. }))
    );
    assert_eq!(
        track
            .events
            .iter()
            .filter(|e| e.measure == 1 && e.voice == 1)
            .map(|e| (e.offset_ticks, e.duration_ticks))
            .collect::<Vec<_>>(),
        [
            (0, 137),
            (137, 137),
            (274, 137),
            (411, 138),
            (549, 137),
            (686, 137),
            (823, 137)
        ]
    );
    let sequence = Sequence::new(song)?;
    assert_eq!(
        sequence
            .order
            .occurrences()
            .iter()
            .map(|o| o.measure)
            .collect::<Vec<_>>(),
        [0, 1, 0, 1]
    );
    assert_eq!(
        sequence
            .notes
            .iter()
            .filter(|n| n.source_note == hammer.id && n.key == 47 && n.velocity == 105)
            .count(),
        2
    );
    assert_eq!(
        sequence
            .notes
            .iter()
            .filter(|n| n.source_note == note(120).2.id)
            .count(),
        0
    );
    Ok(())
}

#[test]
fn rejects_malformed_and_unbounded_gpx_before_conversion() {
    let xml = fixture::study();
    for bad in [
        xml.replace("<Title>", "<Artist>"),
        xml.replace("<Notes>111</Notes>", "<Notes>9999</Notes>"),
        xml.replace("<Notes>111</Notes>", "<Notes>111 111</Notes>"),
        xml.replace("id=\"110\"", "id=\"111\""),
        xml.replace("<Note id=\"110\">", "<Note>"),
        xml.replace("<Rhythm ref=\"64\"/>", "<Rhythm ref=\"99\"/>"),
        xml.replace("</GPIF>", ""),
        format!("<!DOCTYPE GPIF [<!ENTITY local 'x'>]>{xml}"),
        xml.replace("Harbor Signal", "&unknown;"),
    ] {
        assert!(matches!(
            import::import(&fixture::bcfs(&bad), None),
            Err(ImportError::Malformed(_))
        ));
    }
    let deep = format!("{}{}{}", "<Extra>".repeat(52), "x", "</Extra>".repeat(52));
    let deep = xml.replace("</GPIF>", &format!("{deep}</GPIF>"));
    assert!(matches!(
        import::import(&fixture::bcfs(&deep), None),
        Err(ImportError::Limit(_))
    ));
    let version = xml.replace(
        "<GPRevision>12024</GPRevision>",
        "<GPVersion>7.0</GPVersion>",
    );
    assert!(matches!(
        import::import(&fixture::bcfs(&version), None),
        Err(ImportError::UnsupportedFormat)
    ));
    let disk = fixture::bcfs(&xml);
    let compressed = fixture::bcfz_literals(&disk);
    let unsafe_path = guitarpro::io::gpx::pack_bcfs("../score.gpif", xml.as_bytes()).unwrap();
    let missing = guitarpro::io::gpx::pack_bcfs("configuration", b"a").unwrap();
    let mut bad_sector = disk.clone();
    bad_sector[4 + 4096 + 0x94..4 + 4096 + 0x98].copy_from_slice(&1_u32.to_le_bytes());
    let mut bad_token = b"BCFZ".to_vec();
    bad_token.extend_from_slice(&8196_u32.to_le_bytes());
    bad_token.resize(48, 0);
    bad_token[8] = 0x80; // Back-reference before the first emitted byte.
    for bad in [
        &b"BCFZ"[..],
        &disk[..9000],
        &compressed[..compressed.len() - 50],
        &unsafe_path,
        &missing,
        &bad_sector,
        &bad_token,
    ] {
        assert!(matches!(
            import::import(bad, None),
            Err(ImportError::Malformed(_))
        ));
    }
    for length in [1_000_000_u32, 17 * 1024 * 1024] {
        let mut oversized = b"BCFZ".to_vec();
        oversized.extend_from_slice(&length.to_le_bytes());
        assert!(matches!(
            import::import(&oversized, None),
            Err(ImportError::Limit(_))
        ));
    }
}

#[test]
fn gpx_tempo_automation_at_bar_end_lands_on_the_next_boundary() -> Result {
    let xml = fixture::study().replace("</Automations>", "<Automation><Type>Tempo</Type><Bar>0</Bar><Position>1</Position><Value>144 2</Value></Automation><Automation><Type>Tempo</Type><Bar>1</Bar><Position>1</Position><Value>100 2</Value></Automation></Automations>");
    let imported = import::import(&fixture::bcfs(&xml), None)?;
    assert_eq!(
        imported
            .project
            .song
            .tempos
            .iter()
            .map(|t| (t.tick, t.milli_bpm))
            .collect::<Vec<_>>(),
        [(0, 152_000), (1920, 144_000), (2640, 150_000)]
    );
    assert!(
        imported
            .report
            .warnings
            .iter()
            .any(|warning| warning.kind == WarningKind::Timing
                && warning.message.contains("end of the score"))
    );
    Ok(())
}

#[test]
fn gpx_eight_string_low_e_drives_the_recorded_bank_at_the_source_pitch() -> Result {
    let mut song = import::import(&fixture::bcfs(&fixture::study()), None)?
        .project
        .song;
    song.tracks = vec![song.tracks.remove(2)];
    let seq = Arc::new(Sequence::new(&song)?);
    assert_eq!((seq.notes[0].key, seq.notes[0].on), (28, 0.0));
    let (banks, warning) = BankSet::load(None, Library::Recorded)?;
    assert!(warning.is_empty());
    let track = &song.tracks[0];
    let mut renderer = Renderer::with_banks(
        seq,
        Arc::new(banks),
        48_000,
        &[TrackMix {
            preset: Preset::for_track(track, 30),
            mixer: (&track.mixer).into(),
        }],
        0.65,
    )?;
    renderer.command(Command::Play {
        seconds: 0.0,
        speed: 1.0,
        revision: 1,
    });
    let mut pcm = Vec::new();
    renderer.render(9400, |left, right| pcm.push((left + right) * 0.5));
    let mid = &pcm[2700..9000];
    let fit = |lag| {
        let a = &mid[..mid.len() - lag];
        let b = &mid[lag..];
        let xy: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
        let power = |x: &[f32]| x.iter().map(|x| x * x).sum::<f32>();
        xy / (power(a) * power(b)).sqrt()
    };
    let lag = (1060..1280)
        .max_by(|&a, &b| fit(a).total_cmp(&fit(b)))
        .unwrap();
    assert!(
        fit(lag) > 0.25 && (48_000.0 / lag as f32 - 41.20).abs() < 1.5,
        "lag {lag}, fit {}",
        fit(lag)
    );
    Ok(())
}

#[test]
fn gpx_cross_bar_and_on_beat_grace_groups_recover_the_written_rhythm() -> Result {
    let xml = fixture::study()
        .replace("10 11 12 13 14", "10 12 13 14")
        .replace("20 21 22 23 24", "11 11 20 21 21 22 23 24")
        .replace("<Tie origin=\"true\"/>", "")
        .replace("<Tie destination=\"true\"/>", "");
    let imported = import::import(&fixture::bcfs(&xml), None)?;
    let song = &imported.project.song;
    let track = &song.tracks[0];
    let notation = Notation::new(track, &Timeline::new(song));
    let report = &imported.report;
    let principal = |source| {
        notation
            .note(
                report
                    .note_sources
                    .iter()
                    .find(|item| item.note == source)
                    .unwrap()
                    .native,
            )
            .unwrap()
            .0
    };
    let first = principal(120);
    let onbeat = principal(122);
    assert_eq!(
        (
            notation.events[principal(114)].duration,
            track.events[principal(114)].duration_ticks
        ),
        (720, 690)
    );
    assert_eq!(
        (
            notation.events[onbeat].offset,
            track.events[onbeat].offset_ticks
        ),
        (240, 270)
    );
    assert_eq!(notation.events[onbeat].duration, 240);
    let before: Vec<_> = report
        .note_sources
        .iter()
        .filter(|item| item.note == 111)
        .map(|item| {
            let (index, _) = notation.note(item.native).unwrap();
            assert_eq!(notation.owner(item.native), Some(first));
            (
                track.events[index].measure,
                track.events[index].offset_ticks,
            )
        })
        .collect();
    assert_eq!(before, [(0, 1890), (0, 1905)]);
    Ok(())
}

#[test]
fn gpx_authored_short_grace_matches_a_recorded_attack_at_its_original_pitch() -> Result {
    let imported = import::import(&fixture::bcfs(&fixture::study()), None)?;
    let source_id = |id| {
        imported
            .report
            .note_sources
            .iter()
            .find(|note| note.note == id)
            .unwrap()
            .native
    };
    let (grace, principal) = (source_id(111), source_id(112));
    let mut song = imported.project.song;
    song.tracks.truncate(1);
    song.tracks[0]
        .events
        .retain(|e| chord(e).iter().any(|n| n.id == grace || n.id == principal));
    let seq = Arc::new(Sequence::new(&song)?);
    for event in &mut song.tracks[0].events {
        if let EventKind::Chord(notes) = &mut event.kind {
            for note in notes {
                note.articulations.clear();
            }
        }
    }
    let control = Arc::new(Sequence::new(&song)?);
    let (banks, warning) = BankSet::load(None, Library::Recorded)?;
    assert!(warning.is_empty());
    let banks = Arc::new(banks);
    let track = &song.tracks[0];
    let mix = [TrackMix {
        preset: Preset::for_track(track, 30),
        mixer: (&track.mixer).into(),
    }];
    let gate = seq.notes.iter().find(|n| n.source_note == grace).unwrap();
    let start = Sequence::sample_at(gate.on, 48_000) as usize;
    let end = Sequence::sample_at(gate.off, 48_000) as usize;
    assert_eq!((gate.key, gate.velocity), (47, 105));
    let play = |sequence| -> std::result::Result<Vec<f32>, String> {
        let mut renderer = Renderer::with_banks(sequence, banks.clone(), 48_000, &mix, 0.65)?;
        renderer.command(Command::Play {
            seconds: 0.0,
            speed: 1.0,
            revision: 1,
        });
        let mut pcm = Vec::with_capacity(end);
        renderer.render(end, |l, r| pcm.push((l + r) * 0.5));
        Ok(pcm)
    };
    let rendered = play(seq)?;
    let picked = play(control)?;
    assert!(rendered[..start].iter().all(|&v| v == 0.0));
    assert!(rendered[start..end].iter().any(|v| v.abs() > 0.001));
    assert_eq!(rendered[start..end], picked[start..end]);
    Ok(())
}
