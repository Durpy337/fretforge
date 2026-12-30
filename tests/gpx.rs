#[path = "fixtures/gpx.rs"]
mod fixture;
#[path = "fixtures/gp_modern.rs"]
mod modern;
#[path = "fixtures/timing.rs"]
mod timing;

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

#[test]
fn encoded_pickup_and_multi_measure_endings_preserve_playback_order() -> Result {
    let zip = modern::archive(
        &[
            ("VERSION", b"7.0"),
            (modern::SCORE, timing::STUDY.as_bytes()),
        ],
        zip::CompressionMethod::Deflated,
    );
    let gpx = timing::STUDY.replace("<GPVersion>7.5.0</GPVersion>", "<GPVersion>6</GPVersion>");
    let gp8 = timing::STUDY.replace(
        "<GPVersion>7.5.0</GPVersion>",
        "<GPVersion>8.1.3</GPVersion><Encoding><EncodingDescription>GP8</EncodingDescription></Encoding>",
    );
    let zip8 = modern::archive(
        &[("VERSION", b"7.0"), (modern::SCORE, gp8.as_bytes())],
        zip::CompressionMethod::Stored,
    );
    for bytes in [zip, zip8, fixture::bcfs(&gpx)] {
        let imported = import::import(&bytes, None)?;
        let song = &imported.project.song;
        let timeline = Timeline::new(song);
        assert_eq!(timeline.starts(), [0, 480, 2400, 4320, 6240, 7680, 9120]);
        assert_eq!(
            (song.measures[0].length_ticks, song.measures[0].meter.beats),
            (Some(480), 4)
        );
        assert_eq!(song.tempos[1].tick, 480);
        assert_eq!(song.measures[5].navigation, ["Jump DaCapo", "Target Fine"]);
        let seq = Sequence::new(song)?;
        let order = &seq.order;
        let playback: Vec<_> = order.occurrences().iter().map(|occ| occ.measure).collect();
        assert_eq!(playback, [0, 1, 2, 3, 1, 2, 3, 1, 4, 5]);
        let occurrence = &order.occurrences()[5];
        assert_eq!(
            order.seek(
                &timeline,
                occurrence.written_start,
                occurrence.seconds + 0.05
            ),
            occurrence.seconds
        );
        let phrase = order
            .practice_range(&timeline, 2400, 7680, occurrence.seconds)
            .unwrap();
        assert_eq!(
            (phrase.start, phrase.end),
            (occurrence.seconds, order.occurrences()[9].seconds)
        );
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("timing.ffsong");
        imported.project.save_new(&path)?;
        assert_eq!(Project::load(&path)?, imported.project);
    }
    let nominal = timing::STUDY.replace("<Anacrusis/>", "");
    let bytes = modern::archive(
        &[(modern::SCORE, nominal.as_bytes())],
        zip::CompressionMethod::Stored,
    );
    assert_eq!(
        import::import(&bytes, None)?.project.song.measures[0].length_ticks,
        None
    );
    Ok(())
}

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
        assert_eq!(song.measures[1].ending_passes, [1]);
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
    check_graces_ties_and_bends(&imported)
}

fn check_graces_ties_and_bends(imported: &import::Imported) -> Result {
    let song = &imported.project.song;
    let track = &song.tracks[0];
    let timeline = Timeline::new(song);
    let notation = Notation::new(track, &timeline);
    assert_eq!(
        track
            .tuplets
            .iter()
            .map(|group| (
                group.voice,
                group.ratio.actual,
                group.ratio.normal,
                group.bounds()
            ))
            .collect::<Vec<_>>(),
        [(0, 3, 2, Some((720, 1200))), (1, 7, 4, Some((0, 960)))]
    );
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
        [0, 1, 0]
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
fn gpif_quintuplet_rest_and_dots_round_trip() -> Result {
    let score = fixture::study()
        .replace("34 34 34 34 34 34 34", "34 34 34 34 34")
        .replace("num=\"7\" den=\"4\"", "num=\"5\" den=\"4\"")
        .replace("<Notes>134</Notes>", "<Notes/>");
    let project = import::import(&modern::gp8(&score), None)?.project;
    let quint = &project.song.tracks[0].tuplets[1];
    assert_eq!(
        (quint.ratio.actual, quint.ratio.normal, quint.bounds()),
        (5, 4, Some((0, 960)))
    );
    assert!(
        quint
            .members
            .iter()
            .all(|member| member.note.is_none() && member.duration == 192)
    );
    assert!(
        project.song.tracks[0]
            .events
            .iter()
            .any(|event| event.duration_ticks == 720)
    );
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("tuplets.ffsong");
    project.save_new(&path)?;
    assert_eq!(Project::load(&path)?, project);
    let mut bad = project;
    bad.song.tracks[0].tuplets[1].members[1].offset += 1;
    assert!(bad.validate().is_err());
    Ok(())
}

#[test]
fn gpif_flat_prebend_holds_its_authored_pitch_and_swing_is_inert() -> Result {
    let xml = fixture::study()
        .replace(
            r#"<Property name="PalmMuted"><Enable/></Property>"#,
            r#"<Property name="Bended"><Enable/></Property><Property name="BendOriginValue"><Float>25</Float></Property><Property name="BendDestinationValue"><Float>25</Float></Property>"#,
        )
        .replace("</Time><Section>", "</Time><TripletFeel>Triplet8th</TripletFeel><Section>");
    let imported = import::import(&modern::gp8(&xml), None)?;
    let song = &imported.project.song;
    assert_eq!(song.measures[0].triplet_feel.as_deref(), Some("Triplet8th"));
    let note = &chord(&song.tracks[0].events[0])[0];
    assert!(note.articulations.iter().any(|mark| matches!(mark,
        A::StringBend { kind: fretforge::music::BendKind::PreBend, curve } if curve.0.iter().all(|point| point.cents == 50)
    )));
    let seq = Sequence::new(song)?;
    let scheduled = seq
        .notes
        .iter()
        .find(|plan| plan.source_note == note.id)
        .unwrap();
    let other = seq
        .notes
        .iter()
        .find(|plan| plan.track == 0 && plan.source_note != note.id && plan.on == scheduled.on)
        .unwrap();
    assert_eq!(scheduled.modulation_at(0.0).0, 50.0);
    assert_eq!(scheduled.modulation_at(240.0).0, 50.0);
    assert_ne!(other.modulation_at(0.0).0, 50.0);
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
    let imported = import::import(&fixture::bcfs(&fixture::study()), None)?;
    check_low_e_audio(imported.project.song, 2)
}

fn check_low_e_audio(mut song: fretforge::music::Song, track: usize) -> Result {
    song.tracks = vec![song.tracks.remove(track)];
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
    check_short_grace_audio(import::import(&fixture::bcfs(&fixture::study()), None)?)
}

#[test]
fn gp8_short_grace_pcm_and_extended_string_pitch_are_preserved() -> Result {
    let data = modern::gp8(&fixture::study());
    let imported = import::import(&data, None)?;
    check_low_e_audio(imported.project.song.clone(), 2)?;
    check_short_grace_audio(imported)
}

fn check_short_grace_audio(imported: import::Imported) -> Result {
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
    song.tracks[0].tuplets.clear();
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
    assert_eq!((gate.key, gate.velocity), (47, 105));
    let play = |sequence, speed, end| -> std::result::Result<Vec<f32>, String> {
        let mut renderer = Renderer::with_banks(sequence, banks.clone(), 48_000, &mix, 0.65)?;
        renderer.command(Command::Play {
            seconds: 0.0,
            speed,
            revision: 1,
        });
        let mut pcm = Vec::with_capacity(end);
        renderer.render(end, |l, r| pcm.push((l + r) * 0.5));
        Ok(pcm)
    };
    for speed in [0.25, 1.0, 2.0] {
        let start = Sequence::sample_at(gate.on / speed, 48_000) as usize;
        let end = Sequence::sample_at(gate.off / speed, 48_000) as usize;
        let rendered = play(seq.clone(), speed, end)?;
        let picked = play(control.clone(), speed, end)?;
        assert!(
            rendered[..start.saturating_sub(1)]
                .iter()
                .all(|&v| v == 0.0)
        );
        assert!(rendered[start..end].iter().any(|v| v.abs() > 0.001));
        assert_eq!(rendered[start..end], picked[start..end]);
    }
    Ok(())
}

#[test]
fn modern_zip_profiles_preserve_common_gpif_content_and_report_assets() -> Result {
    let study = fixture::study();
    let legacy_container = import::import(&fixture::bcfs(&study), None)?;
    for (major, version, data) in [
        (
            7,
            "7.5.0",
            include_bytes!("fixtures/harbor-gp7.gp").to_vec(),
        ),
        (8, "8.1.3", modern::gp8(&study)),
    ] {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("harbor.gp");
        std::fs::write(&file, &data)?;
        assert_eq!(Format::detect(&data)?, Format::Gp);
        let imported = import::load(&file)?;
        check_graces_ties_and_bends(&imported)?;
        let report = &imported.report;
        assert_eq!(report.container, Some(Container::Zip));
        assert_eq!(report.major_version, Some(major));
        assert_eq!(report.version.as_deref(), Some(version));
        assert_eq!((report.notes, report.rests, report.voices), (27, 2, 7));
        assert_eq!(report.tracks[0].program, 30);
        assert_eq!(report.tracks[0].bank, Some(1));
        assert!(report.warnings.iter().any(|warning| {
            warning
                .examples
                .iter()
                .any(|example| example.contains("SustainPedal"))
        }));
        let legacy = &legacy_container.project.song;
        let song = &imported.project.song;
        assert_eq!(song.measures, legacy.measures);
        assert_eq!(song.tempos, legacy.tempos);
        assert_eq!(song.tracks.len(), legacy.tracks.len());
        let notes = |track: &fretforge::music::Track| {
            let mut result = Vec::new();
            for event in &track.events {
                result.push((
                    event.measure,
                    event.voice,
                    event.offset_ticks,
                    event.duration_ticks,
                    chord(event)
                        .iter()
                        .map(|n| (n.pitch, n.fingering, n.velocity))
                        .collect::<Vec<_>>(),
                ));
            }
            result
        };
        for (track, other) in song.tracks.iter().zip(&legacy.tracks) {
            assert_eq!(track.instrument.tuning, other.instrument.tuning);
            assert_eq!(track.instrument.preset, other.instrument.preset);
            assert_eq!(track.mixer, other.mixer);
            assert_eq!(notes(track), notes(other));
        }
        let performance = |song| {
            Sequence::new(song)
                .unwrap()
                .notes
                .iter()
                .map(|note| (note.track, note.key, note.velocity, note.on, note.off))
                .collect::<Vec<_>>()
        };
        assert_eq!(performance(song), performance(legacy));
        let native = dir.path().join("study.ffsong");
        imported.project.save_new(&native)?;
        assert_eq!(Project::load(&native)?, imported.project);
        assert!(imported.project.recordings.is_empty() && imported.project.assets.is_empty());
        assert_eq!(report.assets.len(), usize::from(major == 8));
        if major == 8 {
            assert_eq!(report.assets[0].path, modern::AUDIO);
            assert!(report.assets[0].audio);
            let point = &report.sync_points[0];
            assert_eq!(
                (point.measure, point.occurrence, point.frame, point.position),
                (1, 1, 44100, 0.25)
            );
            assert_eq!(point.modified_tempo, Some(150.0));
            assert_eq!(report.recordings[0].frame_padding, Some(200));
        }
    }
    Ok(())
}

#[test]
fn independent_alpha_tab_gp8_preserves_actual_low_notes_and_keyboard() -> Result {
    let data = include_bytes!("fixtures/breakwater-gp8.gp");
    let imported = import::import(data, Some("breakwater.gp"))?;
    assert_eq!(imported.report.version.as_deref(), Some("8.1.3"));
    assert_eq!(imported.report.assets.len(), 3);
    let song = &imported.project.song;
    assert_eq!(song.title, "Breakwater Test");
    let track = &song.tracks[0];
    let tuning = track.instrument.tuning.as_ref().unwrap();
    assert_eq!(
        tuning
            .open_strings()
            .iter()
            .map(|p| p.0)
            .collect::<Vec<_>>(),
        [28, 35, 40, 45, 50, 55, 59, 64]
    );
    assert_eq!(
        chord(&track.events[0])
            .iter()
            .map(|n| (
                n.pitch.0,
                n.fingering.unwrap().string,
                n.fingering.unwrap().fret
            ))
            .collect::<Vec<_>>(),
        [(28, 0, 0), (37, 1, 2)]
    );
    let keys = &song.tracks[1];
    assert!(keys.instrument.tuning.is_none());
    assert_eq!(chord(&keys.events[0])[0].pitch.0, 60);
    assert!(
        keys.events
            .iter()
            .flat_map(chord)
            .all(|n| n.fingering.is_none())
    );
    assert_eq!(song.tempos[0].milli_bpm, 152_000);
    assert_eq!(song.measures[1].meter.denominator, 8);
    Ok(())
}

#[test]
fn modern_taps_slaps_and_pops_map_to_native_marks() -> Result {
    let score = fixture::study()
        .replace(
            r#"<Note id="132"><Properties>"#,
            r#"<Note id="132"><Properties><Property name="LeftHandTapped"><Enable/></Property><Property name="Tapped"><Enable/></Property>"#,
        )
        .replace(
            r#"<Beat id="32">"#,
            r#"<Beat id="32"><Properties><Property name="Slapped"><Enable/></Property></Properties>"#,
        )
        .replace(
            r#"<Beat id="31">"#,
            r#"<Beat id="31"><Properties><Property name="Popped"><Enable/></Property></Properties>"#,
        );
    let imported = import::import(&modern::gp8(&score), None)?;
    let bass = &chord(&imported.project.song.tracks[3].events[0])[0];
    assert_eq!(bass.articulations, [A::Tapping, A::BassSlap]);
    let eight = &chord(&imported.project.song.tracks[2].events[0])[0];
    assert_eq!(eight.articulations, [A::BassPop]);
    Ok(())
}

#[test]
fn modern_staves_follow_master_bar_slots_and_preserve_independent_voices() -> Result {
    let xml = fixture::study().replace(
        "<Name>Keys</Name><Instrument ref=\"Keys\"/>",
        "<Name>Keys</Name><Staves><Staff/><Staff/></Staves><Instrument ref=\"Keys\"/>",
    )
    .replace("108 103 104 105 106 107", "108 103 104 105 106 107 99")
    .replace("109 -1 -1 -1 -1 -1", "109 -1 -1 -1 -1 -1 -1")
    .replace("<Bars>\n<Bar", "<Bars>\n<Bar id=\"99\"><Voices>-1 99</Voices></Bar><Bar")
    .replace("</Voices><Beats>", "<Voice id=\"99\"><Beats>37</Beats></Voice></Voices><Beats><Beat id=\"37\"><Rhythm ref=\"60\"/><Notes>139</Notes></Beat>")
    .replace("</Notes><Rhythms>", "<Note id=\"139\"><Properties><Property name=\"Midi\"><Number>48</Number></Property></Properties></Note></Notes><Rhythms>");
    let imported = import::import(&modern::gp7(&xml), None)?;
    let tracks = &imported.project.song.tracks;
    assert_eq!(tracks.len(), 7);
    assert_eq!(
        (&*tracks[5].name, &*tracks[6].name),
        ("Keys (staff 1)", "Keys (staff 2)")
    );
    assert_eq!(
        (
            chord(&tracks[5].events[0])[0].pitch.0,
            chord(&tracks[6].events[0])[0].pitch.0
        ),
        (60, 48)
    );
    assert_eq!(
        (tracks[5].events[0].voice, tracks[6].events[0].voice),
        (0, 1)
    );
    assert_eq!(imported.report.tracks[6].staff, Some(1));
    assert!(
        import::import(
            &modern::gp7(&xml.replace("106 107 99", "106 107 107")),
            None
        )
        .is_err()
    );
    assert!(
        import::import(
            &modern::gp7(&xml.replace("106 107 99", "106 107 100")),
            None
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn modern_detection_checks_container_and_version_evidence() -> Result {
    use zip::CompressionMethod::Stored;
    let xml = fixture::study();
    let unknown = modern::archive(
        &[("VERSION", b"7.0"), (modern::SCORE, xml.as_bytes())],
        Stored,
    );
    let imported = import::import(&unknown, Some("unversioned.gp"))?;
    assert_eq!(imported.report.major_version, None);
    assert_eq!(imported.report.version, None);
    assert!(Format::detect(&modern::archive(&[("VERSION", b"7.0")], Stored)).is_err());
    assert!(
        Format::detect(&modern::archive(
            &[(modern::SCORE, b"<unrelated/>")],
            Stored
        ))
        .is_err()
    );
    assert!(import::import(&modern::gp7(&xml)[..96], None).is_err());
    let conflict = modern::study(&xml, "8.1.3", 7);
    assert!(
        import::import(
            &modern::archive(&[(modern::SCORE, conflict.as_bytes())], Stored),
            None
        )
        .is_err()
    );
    let future = modern::study(&xml, "9.0", 9);
    assert!(matches!(
        import::import(
            &modern::archive(&[(modern::SCORE, future.as_bytes())], Stored),
            None
        ),
        Err(ImportError::UnsupportedFormat)
    ));
    Ok(())
}

#[test]
fn a_long_score_passes_the_size_limits() {
    let xml = fixture::study();
    let filler = "<Extra>note</Extra>\n".repeat(400_000);
    let long = xml.replace("</GPIF>", &format!("{filler}</GPIF>"));
    assert!(long.len() > 7 * 1024 * 1024);
    let long = modern::archive(
        &[(modern::SCORE, long.as_bytes())],
        zip::CompressionMethod::Deflated,
    );
    let import = import::import(&long, None).unwrap();
    assert_eq!(import.project.song.title, "Harbor Signal");
}

#[test]
fn modern_zip_rejects_unsafe_entries_size_and_corrupt_score_data() {
    use zip::CompressionMethod::{Deflated, Stored};
    let xml = fixture::study();
    let score = (modern::SCORE, xml.as_bytes());
    for path in [
        "../score.gpif",
        "Content/../../f",
        "Content\\score.gpif",
        "CONTENT/SCORE.GPIF",
        "C:/tune",
        "/Content/note",
    ] {
        let data = modern::archive(&[score, (path, b"opaque")], Stored);
        assert!(import::import(&data, None).is_err(), "{path}");
    }
    let placeholder = "Content/score.back";
    let mut duplicate = modern::archive(&[score, (placeholder, b"duplicate")], Stored);
    let offsets: Vec<_> = duplicate
        .windows(placeholder.len())
        .enumerate()
        .filter(|(_, p)| *p == placeholder.as_bytes())
        .map(|(i, _)| i)
        .collect();
    assert_eq!(offsets.len(), 2);
    for i in offsets {
        duplicate[i..i + placeholder.len()].copy_from_slice(modern::SCORE.as_bytes());
    }
    assert!(import::import(&duplicate, None).is_err());
    let huge = vec![0; 5 * 1024 * 1024];
    for (name, method) in [
        (modern::SCORE, Deflated),
        ("Content/Assets/silent.wav", Deflated),
    ] {
        let entries = if name == modern::SCORE {
            vec![(name, huge.as_slice())]
        } else {
            vec![score, (name, huge.as_slice())]
        };
        assert!(matches!(
            import::import(&modern::archive(&entries, method), None),
            Err(ImportError::Limit(_))
        ));
    }
    // Below the ratio limit, so only the size of the score can refuse it.
    let line: Vec<_> = (0..4000_u32).map(|i| (i * i % 251) as u8).collect();
    let long = line.repeat(101 * 1024 * 1024 / line.len() + 1);
    assert!(matches!(
        import::import(&modern::archive(&[(modern::SCORE, &long)], Deflated), None),
        Err(ImportError::Limit("100 MiB Guitar Pro score"))
    ));
    let names: Vec<_> = (0..256).map(|i| format!("extra/{i}")).collect();
    let entries: Vec<_> = std::iter::once(score)
        .chain(names.iter().map(|name| (name.as_str(), b"".as_slice())))
        .collect();
    assert!(matches!(
        import::import(&modern::archive(&entries, Stored), None),
        Err(ImportError::Limit(_))
    ));
    let mut crc = modern::archive(&[score], Stored);
    let title = b"Harbor Signal";
    let at = crc.windows(title.len()).position(|s| s == title).unwrap();
    crc[at] = b'Z';
    assert!(import::import(&crc, None).is_err());
    let dtd = format!("<!DOCTYPE GPIF [<!ENTITY marker 'blocked'>]>{xml}");
    assert!(
        import::import(
            &modern::archive(&[(modern::SCORE, dtd.as_bytes())], Stored),
            None
        )
        .is_err()
    );
}

#[test]
fn gpif_key_signatures_reach_every_measure() -> Result {
    use fretforge::music::Key;
    let xml = fixture::study()
        .replace(
            "<MasterBar><Time>4/4</Time>",
            "<MasterBar><Key><AccidentalCount>-2</AccidentalCount><Mode>Minor</Mode></Key><Time>4/4</Time>",
        )
        .replace(
            "<MasterBar><Time>6/8</Time>",
            "<MasterBar><Key><AccidentalCount>99</AccidentalCount><Mode>Major</Mode></Key><Time>6/8</Time>",
        );
    let song = import::import(&modern::gp8(&xml), None)?.project.song;
    let sharps = -2;
    assert_eq!(
        song.measures[0].key,
        Key {
            sharps,
            minor: true
        }
    );
    assert_eq!(song.measures[1].key, Key::default(), "not a real key");
    Ok(())
}
