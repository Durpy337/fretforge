//! Original encoded legacy repair study, released under CC0-1.0.
use guitarpro as gp;

pub fn repair_study(version: u8) -> Vec<u8> {
    let mut song = gp::Song {
        name: "Grace and Slide Study".into(),
        tempo: 120,
        channels: (0..64).map(|_| Default::default()).collect(),
        ..Default::default()
    };
    song.channels[0].instrument = 27;
    song.measure_headers = (1..=3)
        .map(|number| gp::MeasureHeader {
            number,
            ..Default::default()
        })
        .collect();
    let mut track = gp::Track {
        name: "Guitar repair study".into(),
        fret_count: 24,
        strings: vec![(1, 64), (2, 59), (3, 55), (4, 50), (5, 45), (6, 40)],
        ..Default::default()
    };
    let note = |string, value| gp::Note {
        string,
        value,
        velocity: 95,
        kind: gp::NoteType::Normal,
        ..Default::default()
    };
    let beat = |note| gp::Beat {
        duration: gp::model::legacy::key_signature::Duration {
            value: 8,
            ..Default::default()
        },
        notes: vec![note],
        status: gp::BeatStatus::Normal,
        ..Default::default()
    };
    let bar = |beats| gp::Measure {
        voices: vec![gp::Voice {
            beats,
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut h = note(5, 9);
    h.effect.hammer = true;
    let mut p = note(5, 11);
    p.effect.hammer = true;
    let mut tie = note(5, 9);
    tie.kind = gp::NoteType::Tie;
    let mut slide = note(5, 7);
    slide.effect.slides.push(gp::SlideType::ShiftSlideTo);
    let mut ghost = note(5, 15);
    ghost.effect.ghost_note = true;
    ghost.effect.slides.push(gp::SlideType::ShiftSlideTo);
    if version == 5 {
        ghost.effect.slides.push(gp::SlideType::OutDownwards);
    }
    let mut cross = note(5, 5);
    cross.effect.slides.push(if version == 5 {
        gp::SlideType::LegatoSlideTo
    } else {
        gp::SlideType::ShiftSlideTo
    });
    if version == 5 {
        cross.effect.slides.push(gp::SlideType::OutUpWards);
    }
    track.measures.push(bar(vec![
        beat(h),
        beat(p),
        beat(note(5, 9)),
        beat(tie.clone()),
        beat(slide),
        beat(ghost),
        beat(note(6, 7)),
        beat(cross),
    ]));
    let mut principal = note(5, 11);
    principal.effect.grace = Some(gp::model::legacy::effects::GraceEffect {
        fret: 9,
        duration: 128,
        transition: gp::GraceEffectTransition::Hammer,
        velocity: 95,
        ..Default::default()
    });
    let mut first = beat(note(5, 7));
    // Leave the first beat at its original duration. Use a rest for the grace
    // slot so the preceding cross-measure slide remains unambiguous.
    first.duration.value = 8;
    let mut rest = beat(note(1, 0));
    rest.status = gp::BeatStatus::Rest;
    rest.notes.clear();
    let mut unrelated_hammer = note(5, 11);
    unrelated_hammer.effect.hammer = true;
    let mut down = note(5, 14);
    down.effect.slides.push(gp::SlideType::ShiftSlideTo);
    let mut into = note(5, 9);
    if version == 5 {
        into.effect.slides.push(gp::SlideType::IntoFromAbove);
    }
    track.measures.push(bar(vec![
        first,
        rest.clone(),
        beat(principal),
        beat(unrelated_hammer),
        rest,
        beat(down),
        beat(into),
        beat(note(5, 9)),
    ]));
    tie.effect.hammer = true;
    track
        .measures
        .push(bar(vec![beat(tie), beat(note(6, 2)), beat(note(5, 11))]));
    song.tracks.push(track);
    if version == 5 {
        let mut other = gp::Track {
            name: "Voice isolation".into(),
            channel_index: 1,
            strings: song.tracks[0].strings.clone(),
            fret_count: 24,
            ..Default::default()
        };
        song.channels[1].instrument = 27;
        let mut first = note(5, 9);
        first.effect.hammer = true;
        other.measures.push(gp::Measure {
            voices: vec![
                gp::Voice {
                    beats: vec![beat(first), beat(note(6, 7))],
                    ..Default::default()
                },
                gp::Voice {
                    beats: vec![beat(note(4, 5)), beat(note(5, 11))],
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        other.measures.extend([bar(vec![]), bar(vec![])]);
        song.tracks.push(other);
    }
    song.write((version, 0, 0), None)
        .expect("original guaranteed encodable score")
}

/// Original study with an explicit off-beat bend, on-beat slide and pull-off.
pub fn grace_study() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut song = gp::Song::default();
    song.read_gp5(&repair_study(5))?;
    let measures = &mut song.tracks[0].measures;
    measures[0].voices[0].beats[7].notes[0]
        .effect
        .slides
        .clear();
    let beats = &mut measures[1].voices[0].beats;
    beats[5].notes[0].effect.slides.clear();
    for (beat, fret, transition, is_on_beat) in [
        (0, 5, gp::GraceEffectTransition::Bend, false),
        (2, 9, gp::GraceEffectTransition::Slide, true),
        (5, 16, gp::GraceEffectTransition::Hammer, true),
    ] {
        beats[beat].notes[0].effect.grace = Some(gp::model::legacy::effects::GraceEffect {
            fret,
            transition,
            is_on_beat,
            duration: 128,
            velocity: 95,
            ..Default::default()
        });
    }
    Ok(song.write((5, 0, 0), None)?)
}
