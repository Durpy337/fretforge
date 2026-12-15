//! Original Engraving Study, dedicated to the public domain under CC0-1.0.
use guitarpro as gp;

pub fn engraving_study(major: u8) -> Vec<u8> {
    let mut score = gp::Song {
        name: "Engraving Study".into(),
        tempo: 120,
        channels: (0..64).map(|_| Default::default()).collect(),
        ..Default::default()
    };
    score.channels[0].instrument = 27;
    for i in 0..12 {
        score.measure_headers.push(gp::MeasureHeader {
            number: i + 1,
            repeat_open: i == 2,
            repeat_close: if i == 5 { 1 } else { -1 },
            ..Default::default()
        });
    }
    for count in [6, 7] {
        let mut track = gp::Track {
            name: format!("{count}-string study"),
            fret_count: 24,
            strings: [64, 59, 55, 50, 45, 40, 35][..count]
                .iter()
                .enumerate()
                .map(|(i, &p)| (i as i8 + 1, p))
                .collect(),
            ..Default::default()
        };
        for i in 0..12 {
            let chord = |top, middle, bottom, destination: bool| gp::Beat {
                status: gp::BeatStatus::Normal,
                notes: [(1, top), (2, middle), (3, 7), (count as i8, bottom)]
                    .into_iter()
                    .map(|(string, value)| gp::Note {
                        string,
                        value,
                        velocity: 95,
                        kind: if destination && string == 3 {
                            gp::NoteType::Tie
                        } else {
                            gp::NoteType::Normal
                        },
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            };
            let mut source = chord(7, 15, 3, false);
            source.notes[0]
                .effect
                .slides
                .push(gp::SlideType::LegatoSlideTo);
            source.notes[1]
                .effect
                .slides
                .push(gp::SlideType::ShiftSlideTo);
            source.notes[3].effect.hammer = true;
            let mut target = chord(12, 9, 5, true);
            target.notes[3].effect.hammer = true;
            let mut bend = chord(12, 9, 3, false);
            bend.notes[0].effect.bend = Some(gp::model::legacy::effects::BendEffect {
                points: vec![
                    gp::model::legacy::effects::BendPoint {
                        position: 0,
                        value: 0,
                        vibrato: false,
                    },
                    gp::model::legacy::effects::BendPoint {
                        position: 12,
                        value: 2,
                        vibrato: false,
                    },
                ],
                ..Default::default()
            });
            bend.notes[0].effect.vibrato = true;
            if i == 4 {
                bend.effect.mix_table_change = Some(gp::model::legacy::mix_table::MixTableChange {
                    tempo: Some(gp::model::legacy::mix_table::MixTableItem {
                        value: 150,
                        ..Default::default()
                    }),
                    ..Default::default()
                });
            }
            let tail = chord(5, 7, 3, false);
            track.measures.push(gp::Measure {
                header_index: i,
                voices: vec![gp::Voice {
                    beats: vec![source, target, bend, tail],
                    ..Default::default()
                }],
                ..Default::default()
            });
        }
        score.tracks.push(track);
    }
    score
        .write((major, 0, 0), None)
        .expect("original engraving study serializes")
}
