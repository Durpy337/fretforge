//! Piano roll edits: free starts, lengths and pitches.
use super::*;
use crate::music::ChannelPerformance;

/// Start, end and pitch of every note.
pub(super) type Sounds = Vec<(Tick, Tick, i16)>;

impl Desk {
    pub(super) fn blocks(&self) -> Vec<Block> {
        blocks(&self.project, self.view)
    }

    pub(super) fn sounds(&self) -> Sounds {
        let mut sounds: Vec<_> = self
            .blocks()
            .iter()
            .map(|block| (block.written.0, block.written.1, block.pitch.0))
            .collect();
        sounds.sort_unstable();
        sounds
    }

    pub(super) fn spare(&self) -> Sounds {
        let mut spare: Vec<_> = self
            .blocks()
            .iter()
            .filter(|block| block.spare)
            .map(|block| (block.written.0, block.written.1, block.pitch.0))
            .collect();
        spare.sort_unstable();
        spare
    }

    pub(super) fn draw(&mut self, at: Tick, ticks: u32, pitch: i16) -> Result<Uuid> {
        self.history
            .draw(&mut self.project, self.view, at, ticks, Pitch(pitch), None)
    }

    fn shift(&mut self, ids: &[Uuid], ticks: i64, semitones: i16) -> Result<()> {
        self.history
            .shift_notes(&mut self.project, self.view, ids, ticks, semitones)
    }

    fn size(&mut self, id: Uuid, ticks: u32) -> Result<()> {
        self.history
            .size_notes(&mut self.project, self.view, &[id], ticks)
    }

    pub(super) fn check(&self) {
        self.project.validate().unwrap();
        if self.track().performance.is_some() {
            return;
        }
        let mut voices: BTreeMap<(u32, u16), u32> = BTreeMap::new();
        for event in &self.track().events {
            *voices.entry((event.measure, event.voice)).or_default() += event.duration_ticks;
        }
        for ((measure, voice), total) in voices {
            let full = self.project.song.measures[measure as usize].duration_ticks();
            assert_eq!(Some(total), full, "measure {measure}, voice {voice}");
        }
    }
}

#[test]
fn a_moved_note_keeps_its_string_or_gets_a_free_one() {
    let mut desk = Desk::new(2);
    let id = desk.draw(480, 480, 45).unwrap();
    desk.check();
    let string = desk.note(id).fingering.unwrap().string;
    desk.shift(&[id], 0, 3).unwrap();
    assert_eq!(desk.note(id).fingering.unwrap().string, string);
    desk.shift(&[id], 0, 30).unwrap();
    assert_eq!(desk.note(id).pitch, Pitch(78));
    assert!(desk.note(id).fingering.is_some());
    let before = desk.project.clone();
    let error = desk.shift(&[id], 0, 30).unwrap_err().to_string();
    assert!(error.contains("can't be played"), "{error}");
    assert_eq!(desk.project, before);
    assert!(desk.shift(&[id], -960, 0).is_err(), "before the song");
    desk.check();
}

#[test]
fn a_note_over_a_barline_is_tied_and_stays_one_note() {
    let mut desk = Desk::new(3);
    let id = desk.draw(0, 960, 52).unwrap();
    desk.shift(&[id], 1440, 0).unwrap();
    assert_eq!(desk.sounds(), [(1440, 2400, 52)]);
    assert_eq!(desk.blocks()[0].ids.len(), 2);
    assert_eq!(desk.blocks()[0].id(), id, "the first part keeps its name");
    desk.check();
    desk.shift(&[id], 480, 2).unwrap();
    assert_eq!(desk.blocks()[0].ids, [id]);
    assert_eq!(desk.sounds(), [(1920, 2880, 54)]);
    desk.check();
    for _ in 0..3 {
        desk.undo();
    }
    assert!(desk.track().events.is_empty());
}

#[test]
fn notes_ring_under_others_in_a_second_voice() {
    let mut desk = Desk::new(1);
    let bass = desk.draw(0, 1920, 40).unwrap();
    for step in 0..4 {
        desk.draw(step * 480, 480, 64 + step as i16).unwrap();
    }
    desk.check();
    assert_eq!(desk.sounds().len(), 5);
    assert_eq!(
        find_note(desk.track(), bass).unwrap().0.duration_ticks,
        1920
    );
    let voices = |desk: &Desk| {
        let mut voices: Vec<_> = desk.track().events.iter().map(|e| e.voice).collect();
        voices.sort_unstable();
        voices.dedup();
        voices.len()
    };
    assert_eq!(voices(&desk), 2);
    // Without the long note one voice is enough.
    desk.history
        .delete_notes(&mut desk.project, desk.view, &[bass])
        .unwrap();
    desk.check();
    assert_eq!(voices(&desk), 1);
    assert_eq!(desk.sounds().len(), 4);
}

#[test]
fn notes_of_one_length_share_a_chord() {
    let mut desk = Desk::new(1);
    desk.draw(0, 480, 40).unwrap();
    let id = desk.draw(0, 480, 52).unwrap();
    assert_eq!(desk.bar(0)[0], (0, 480, 2));
    desk.size(id, 960).unwrap();
    assert_eq!(desk.sounds(), [(0, 480, 40), (0, 960, 52)]);
    desk.check();
    desk.size(id, 480).unwrap();
    assert_eq!(desk.bar(0)[0], (0, 480, 2));
    desk.check();
}

#[test]
fn triplet_steps_become_written_triplets() {
    let mut desk = Desk::new(1);
    let id = desk.draw(160, 160, 52).unwrap();
    assert_eq!(desk.track().tuplets.len(), 1);
    desk.check();
    desk.shift(&[id], 160, 0).unwrap();
    assert_eq!(desk.sounds(), [(320, 480, 52)]);
    desk.shift(&[id], 160, 0).unwrap();
    desk.size(id, 480).unwrap();
    assert!(desk.track().tuplets.is_empty(), "nothing needs it now");
    desk.check();
    assert!(desk.draw(7, 30, 60).is_err(), "no written position");
}

#[test]
fn links_follow_neighbors_and_end_when_they_part() {
    let mut desk = Desk::new(1);
    let first = desk.write(0, 0, 2, 5, QUARTER);
    let second = desk.write(0, 480, 2, 7, QUARTER);
    desk.apply(Pick::Note(first), Technique::Legato).unwrap();
    desk.shift(&[first, second], 480, 0).unwrap();
    assert!(has(desk.note(first), Technique::Legato));
    desk.shift(&[second], 480, 0).unwrap();
    assert!(!has(desk.note(first), Technique::Legato));
    desk.check();
}

#[test]
fn a_grace_note_travels_with_its_main_note() {
    let mut desk = Desk::new(1);
    desk.write(0, 0, 2, 5, QUARTER);
    let main = desk.write(0, 480, 2, 7, QUARTER);
    desk.grace(main, false).unwrap();
    let grace = desk.blocks().iter().find(|block| block.grace).unwrap().id();
    desk.shift(&[main], 480, 0).unwrap();
    let blocks = desk.blocks();
    let grace = blocks.iter().find(|block| block.id() == grace).unwrap();
    assert_eq!(grace.end, 960);
    assert_eq!(blocks[0].written, (0, 480), "borrowed time came back");
    assert!(desk.shift(&[grace.id()], 480, 0).is_err());
    desk.check();
}

#[test]
fn loudness_reaches_every_tied_part() {
    let mut desk = Desk::new(2);
    let id = desk.draw(1440, 960, 52).unwrap();
    desk.history
        .loudness(&mut desk.project, desk.view, &[(id, 0)])
        .unwrap();
    assert!(
        desk.blocks()[0]
            .ids
            .iter()
            .all(|id| desk.note(*id).velocity == 1)
    );
    desk.check();
}

#[test]
fn copied_notes_are_added_beside_what_is_there() {
    let mut desk = Desk::new(2);
    let a = desk.draw(0, 240, 45).unwrap();
    let b = desk.draw(240, 1920, 52).unwrap();
    let clip = NoteClip::copy(&desk.project, desk.view, &[a, b]).unwrap();
    let new = desk
        .history
        .paste_notes(&mut desk.project, desk.view, 480, &clip)
        .unwrap();
    assert_eq!(new.len(), 2);
    assert_eq!(
        desk.sounds(),
        [
            (0, 240, 45),
            (240, 2160, 52),
            (480, 720, 45),
            (720, 2640, 52)
        ]
    );
    desk.check();
    // What runs past the end is kept beside the score.
    desk.history
        .paste_notes(&mut desk.project, desk.view, 2400, &clip)
        .unwrap();
    assert_eq!(desk.spare(), [(2640, 4560, 52)]);
    desk.check();
}

#[test]
fn notes_past_the_end_wait_silently_for_new_measures() {
    let mut desk = Desk::new(1);
    let inside = desk.draw(960, 480, 45).unwrap();
    desk.apply(Pick::Note(inside), Technique::PalmMute).unwrap();
    let events = desk.track().events.clone();
    let a = desk.draw(1920, 480, 52).unwrap();
    let b = desk.draw(3600, 480, 55).unwrap();
    assert_eq!(desk.track().events, events, "the score stays as it was");
    assert_eq!(desk.spare(), [(1920, 2400, 52), (3600, 4080, 55)]);
    // A note drawn in the song ends with it.
    desk.draw(1800, 480, 60).unwrap();
    assert!(desk.sounds().contains(&(1800, 1920, 60)));
    // Moving past the end keeps the note with its marks, and it comes back the same.
    let before = desk.project.clone();
    desk.shift(&[inside], 720, 2).unwrap();
    assert!(desk.spare().contains(&(1680, 2160, 47)));
    desk.shift(&[inside], -720, -2).unwrap();
    assert_eq!(desk.project, before);
    // Every kind of edit reaches them.
    desk.size(a, 240).unwrap();
    desk.history
        .loudness(&mut desk.project, desk.view, &[(a, 40)])
        .unwrap();
    assert_eq!(desk.spare(), [(1920, 2160, 52), (3600, 4080, 55)]);
    assert!(desk.shift(&[a], 0, 60).is_err(), "not playable");
    desk.check();
    // A new measure takes in what fits, and only that.
    let short = desk.project.clone();
    desk.history
        .add_measure(&mut desk.project, 1, &mut ())
        .unwrap();
    assert_eq!(desk.spare(), [(3600, 4080, 55)]);
    assert_eq!(desk.note(a).velocity, 40);
    assert!(desk.note(a).fingering.is_some());
    desk.check();
    desk.history
        .add_measure(&mut desk.project, 2, &mut ())
        .unwrap();
    assert!(desk.spare().is_empty());
    assert!(desk.sounds().contains(&(3600, 4080, 55)));
    desk.undo();
    desk.undo();
    assert_eq!(desk.project, short);
    // Measures added or deleted elsewhere keep the distance to the end.
    desk.history
        .add_measure(&mut desk.project, 0, &mut ())
        .unwrap();
    assert_eq!(desk.spare(), [(3840, 4080, 52), (5520, 6000, 55)]);
    desk.history
        .delete_notes(&mut desk.project, desk.view, &[b])
        .unwrap();
    assert_eq!(desk.spare(), [(3840, 4080, 52)]);
    desk.check();
}

#[test]
fn projects_keep_notes_past_the_end() {
    let mut desk = Desk::new(1);
    let plain = serde_json::to_string(&desk.project.song).unwrap();
    assert!(!plain.contains("spare"), "older files look the same");
    desk.draw(2400, 480, 52).unwrap();
    let text = serde_json::to_string(&desk.project.song).unwrap();
    let mut song: Song = serde_json::from_str(&text).unwrap();
    assert_eq!(song, desk.project.song);
    song.tracks[0].spare[0].start = i32::MIN;
    assert!(Project::new(song.clone()).validate().is_err());
    song.tracks[0].spare[0].start = -1921;
    assert!(Project::new(song).validate().is_err());
}

fn record(desk: &mut Desk) {
    desk.project.song.tracks[0].performance = Some(ChannelPerformance {
        source_channel: 0,
        source_tracks: vec![0],
        source_bank: 0,
        events: Vec::new(),
    });
}

#[test]
fn recorded_notes_move_freely_and_go_to_the_grid() {
    let mut desk = Desk::new(2);
    record(&mut desk);
    let id = desk.draw(13, 471, 52).unwrap();
    desk.shift(&[id], 1700, 0).unwrap();
    assert_eq!(desk.sounds(), [(1713, 2184, 52)]);
    desk.check();
    let other = desk.draw(497, 460, 45).unwrap();
    desk.history
        .tidy_notes(&mut desk.project, desk.view, &[id, other], 120)
        .unwrap();
    assert_eq!(desk.sounds(), [(480, 960, 45), (1680, 2160, 52)]);
    desk.check();
    assert!(
        desk.track()
            .events
            .iter()
            .all(|event| event.kind != EventKind::Rest)
    );
}

#[test]
fn close_recorded_notes_on_one_string_do_not_overlap_on_the_grid() {
    let mut desk = Desk::new(1);
    record(&mut desk);
    let a = desk.draw(0, 235, 40).unwrap();
    let b = desk.draw(235, 200, 41).unwrap();
    desk.history
        .tidy_notes(&mut desk.project, desk.view, &[a, b], 240)
        .unwrap();
    assert_eq!(desk.sounds(), [(0, 240, 40), (240, 480, 41)]);
    desk.check();
}

/// Random piano roll edits mixed with tab edits. Each one does exactly what was asked and
/// leaves every other note as it sounded.
#[test]
fn random_roll_edits_change_only_what_was_asked() {
    for round in 0..24_u64 {
        let mut state = 0xD1B5_4A32_D192_ED03_u64 ^ (round + 1).wrapping_mul(0x9E37_79B9);
        let mut roll = |limit: u32| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % u64::from(limit)) as u32
        };
        let recorded = round % 3 == 0;
        let mut desk = Desk::new(4);
        if recorded {
            record(&mut desk);
        }
        let arranged = desk.arrange();
        let original = desk.view;
        let start = desk.project.clone();
        let end = 4 * 1920;
        // Notes that start in the song end with it.
        let ends = |from: Tick, to: Tick| {
            if from < end.into() {
                to.min(end.into())
            } else {
                to
            }
        };
        let (mut done, mut moved) = (0, 0);
        for turn in 0..160 {
            desk.view = if roll(4) == 0 { arranged } else { original };
            let view = desk.view;
            let grid = [480, 240, 120, 60, 160, 80][roll(6) as usize];
            let free = recorded && roll(2) == 0;
            let grid = if free { 1 } else { grid };
            let blocks = desk.blocks();
            let mut ids = Vec::new();
            for _ in 0..1 + roll(3) {
                if let Some(block) = blocks.get(roll(blocks.len().max(1) as u32) as usize) {
                    ids.push(block.id());
                }
            }
            let is_chosen = |block: &Block| ids.contains(&block.id());
            let before = desk.project.clone();
            let label = desk.history.undo_label();
            let mut expected: Option<Sounds> = None;
            let expect = |change: &dyn Fn(&Block) -> (Tick, Tick, i16)| {
                let mut all: Sounds = blocks
                    .iter()
                    .map(|block| {
                        if is_chosen(block) {
                            change(block)
                        } else {
                            (block.written.0, block.written.1, block.pitch.0)
                        }
                    })
                    .collect();
                all.sort_unstable();
                all
            };
            let graces = blocks.iter().any(|block| block.grace);
            let result = match roll(15) {
                0..=3 => {
                    let at = u64::from(roll((end + 1920) / grid) * grid);
                    let ticks = grid * (1 + roll(6));
                    let pitch = 40 + roll(40) as i16;
                    let mut all = expect(&|b| (b.written.0, b.written.1, b.pitch.0));
                    all.push((at, ends(at, at + u64::from(ticks)), pitch));
                    all.sort_unstable();
                    expected = Some(all);
                    desk.draw(at, ticks, pitch).map(|_| ())
                }
                4..=6 if !ids.is_empty() => {
                    let ticks = (i64::from(roll(9)) - 4) * i64::from(grid);
                    let up = roll(9) as i16 - 4;
                    expected = Some(expect(&|b| {
                        let at = |tick: Tick| tick.saturating_add_signed(ticks);
                        (at(b.written.0), at(b.written.1), b.pitch.0 + up)
                    }));
                    desk.shift(&ids, ticks, up)
                }
                7 if !ids.is_empty() => {
                    let ticks = grid * (1 + roll(5));
                    expected = Some(expect(&|b| {
                        let to = b.written.0 + u64::from(ticks);
                        (b.written.0, ends(b.written.0, to), b.pitch.0)
                    }));
                    desk.history
                        .size_notes(&mut desk.project, view, &ids, ticks)
                }
                8 if !ids.is_empty() => desk.history.tidy_notes(
                    &mut desk.project,
                    view,
                    &ids,
                    [120, 240, 80][roll(3) as usize],
                ),
                9 if !ids.is_empty() => {
                    let mut all = expect(&|b| (b.written.0, b.written.1, -1));
                    all.retain(|sound| sound.2 != -1);
                    expected = Some(all);
                    desk.history.delete_notes(&mut desk.project, view, &ids)
                }
                10 if !ids.is_empty() => {
                    let at = u64::from(roll(end / grid) * grid);
                    NoteClip::copy(&desk.project, view, &ids).and_then(|clip| {
                        desk.history
                            .paste_notes(&mut desk.project, view, at, &clip)
                            .map(|_| ())
                    })
                }
                11 if !ids.is_empty() => {
                    let block = blocks.iter().find(|block| is_chosen(block)).unwrap();
                    let (from, to) = block.written;
                    let cut = from + u64::from(grid * (1 + roll(3)));
                    let mut all = expect(&|b| (b.written.0, b.written.1, b.pitch.0));
                    all.retain(|sound| *sound != (from, to, block.pitch.0));
                    let same = blocks.iter().filter(|b| b.written == (from, to));
                    if same.filter(|b| b.pitch == block.pitch).count() == 1 {
                        all.extend([(from, cut, block.pitch.0), (cut, to, block.pitch.0)]);
                        all.sort_unstable();
                        expected = Some(all);
                    }
                    let id = block.id();
                    desk.history
                        .slice(&mut desk.project, view, id, cut)
                        .map(|_| ())
                }
                12 if !ids.is_empty() => {
                    let pitch = blocks.iter().find(|block| is_chosen(block)).unwrap().pitch;
                    let same = blocks.iter().filter(|block| block.pitch == pitch);
                    let same: Vec<_> = same.map(Block::id).collect();
                    desk.history
                        .glue(&mut desk.project, view, &same)
                        .map(|_| ())
                }
                13 if !ids.is_empty() => desk.history.connect(&mut desk.project, view, &ids),
                _ if ids.is_empty() => Ok(()),
                _ => match roll(5) {
                    0 if !recorded => {
                        let block = blocks.iter().find(|block| is_chosen(block)).unwrap();
                        desk.grace(*block.ids.last().unwrap(), roll(2) == 0)
                            .map(|_| ())
                    }
                    1 if !recorded => desk
                        .try_write(roll(4), roll(8) * 240, roll(6), roll(12) as u16, EIGHTH)
                        .map(|_| ()),
                    2 => {
                        desk.history
                            .loudness(&mut desk.project, view, &[(ids[0], roll(140) as u8)])
                    }
                    _ => {
                        let technique = TECHNIQUES[roll(TECHNIQUES.len() as u32) as usize];
                        desk.apply(Pick::Note(ids[0]), technique)
                    }
                },
            };
            desk.check();
            match result {
                Err(error) => {
                    // Broken notation is a fault of the edit, never a reason to refuse it.
                    assert!(!error.0.starts_with("Invalid"), "{error}");
                    assert_eq!(desk.project, before, "{error}");
                    assert_eq!(desk.history.undo_label(), label);
                }
                Ok(()) if desk.project != before => {
                    done += 1;
                    // Grace notes move with their main note, so they are checked elsewhere.
                    if let Some(expected) = expected.filter(|_| !graces) {
                        moved += 1;
                        assert_eq!(desk.sounds(), expected, "round {round}, turn {turn}");
                        let lost = desk
                            .blocks()
                            .iter()
                            .filter(|block| block.position.is_none())
                            .count();
                        let had = blocks.iter().filter(|b| b.position.is_none()).count();
                        assert!(
                            lost <= had,
                            "round {round}, turn {turn}: a note lost its string"
                        );
                    }
                }
                Ok(()) => {}
            }
        }
        assert!(
            done > 40 && moved > 5,
            "round {round}: {done} edits, {moved} checked"
        );
        let end = desk.project.clone();
        for _ in 0..done {
            desk.undo();
        }
        assert_eq!(desk.project, start);
        for _ in 0..done {
            desk.redo();
        }
        assert_eq!(desk.project, end);
    }
}

#[test]
#[ignore = "prints timings"]
fn large_part_timings() {
    for recorded in [true, false] {
        let mut desk = Desk::new(400);
        if recorded {
            record(&mut desk);
        }
        let mut length = 0;
        let ids: Vec<Uuid> = (0..6400_u64)
            .map(|index| {
                let id = Uuid::new_v4();
                let at = index * 120;
                length = length.max(at);
                desk.project.song.tracks[0].events.push(Event {
                    measure: (at / 1920) as u32,
                    voice: 0,
                    offset_ticks: (at % 1920) as u32 + if recorded { 7 } else { 0 },
                    duration_ticks: if recorded { 100 } else { 120 },
                    kind: EventKind::Chord(vec![Note {
                        spelling: None,
                        id,
                        pitch: Pitch(45 + (index % 12) as i16),
                        fingering: Some(Fingering {
                            string: 1,
                            fret: (index % 12) as u16,
                        }),
                        velocity: 95,
                        tie_to: None,
                        articulations: Vec::new(),
                    }]),
                });
                id
            })
            .collect();
        desk.project.validate().unwrap();
        let time = |name: &str, desk: &mut Desk, act: &mut dyn FnMut(&mut Desk)| {
            let now = std::time::Instant::now();
            act(desk);
            println!("{recorded} {name}: {:?}", now.elapsed());
        };
        time("one", &mut desk, &mut |desk| {
            desk.shift(&ids[50..51], 0, 1).unwrap()
        });
        time("one later", &mut desk, &mut |desk| {
            desk.shift(&ids[6399..], if recorded { 5 } else { -120 }, 12)
                .unwrap();
        });
        time("all pitch", &mut desk, &mut |desk| {
            desk.shift(&ids, 0, 1).unwrap()
        });
        time("all size", &mut desk, &mut |desk| {
            desk.history
                .size_notes(&mut desk.project, desk.view, &ids[..6399], 60)
                .unwrap();
        });
        time("all tidy", &mut desk, &mut |desk| {
            desk.history
                .tidy_notes(&mut desk.project, desk.view, &ids, 120)
                .unwrap();
        });
        time("blocks", &mut desk, &mut |desk| {
            assert_eq!(desk.blocks().len(), 6400)
        });
        desk.check();
    }
}

#[test]
fn a_note_can_be_dragged_out_of_a_triplet_and_between_its_slots() {
    for (ticks, to) in [(160, 160), (320, 320), (480, 480), (960, 960), (1920, 1920)] {
        for others in [false, true] {
            let mut desk = Desk::new(2);
            let id = desk.draw(0, 160, 52).unwrap();
            if others {
                desk.draw(160, 160, 55).unwrap();
                desk.draw(0, 160, 59).unwrap();
            }
            let before = desk.project.clone();
            for pitch in [0, 5] {
                desk.shift(&[id], ticks, pitch).unwrap();
                assert!(desk.sounds().contains(&(to, to + 160, 52 + pitch)));
                desk.check();
                desk.undo();
                assert_eq!(desk.project, before);
            }
        }
    }
}

#[test]
fn a_dragged_note_takes_a_free_string() {
    let mut desk = Desk::new(1);
    // Both notes start on the same string, one after the other.
    let held = desk.write(0, 0, 2, 5, QUARTER);
    let id = desk.write(0, 480, 2, 7, QUARTER);
    desk.shift(&[id], -480, 0).unwrap();
    let (a, b) = (
        desk.note(held).fingering.unwrap(),
        desk.note(id).fingering.unwrap(),
    );
    assert_eq!((a.string, a.fret), (2, 5), "the other note stays");
    assert_ne!(a.string, b.string);
    desk.check();
}

#[test]
fn dragged_notes_trade_strings_among_themselves() {
    let mut desk = Desk::new(1);
    let bass = desk.write(0, 0, 0, 3, QUARTER);
    let high = desk.write(0, 0, 1, 7, QUARTER);
    let low = desk.write(0, 0, 2, 0, QUARTER);
    // Two semitones down, the open note only fits on the string of the other one.
    desk.shift(&[high, low], 0, -2).unwrap();
    let at = |id| {
        let position = desk.note(id).fingering.unwrap();
        (position.string, position.fret)
    };
    assert_eq!([at(bass), at(high), at(low)], [(0, 3), (2, 0), (1, 3)]);
    desk.check();
}
