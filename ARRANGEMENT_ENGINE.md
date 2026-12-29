# Arrangement engine

Practice can create a pitch-preserving arrangement for a melodic track within the audio sequencer's limits. Conversion excludes percussion. Imported MIDI remains a performance score. Track program, channel events, written and sounding timing, note IDs, velocities and links are preserved. A saved arrangement contains an effective tuning and a map from existing note IDs to physical string and fret positions. Missing positions are shown as unresolved pitches and play normally.

## Instrument and capo

String IDs are zero-based and follow stored tuning order, including re-entrant tunings and doubled strings. An effective open pitch equals the nut pitch plus the full capo in semitones. A capo-relative fret adds its fret number to that effective open pitch. The highest usable relative fret is the instrument's fret count minus the capo location. Existing imported tunings already encode their effective sounding opens. No separate transposition is applied to imported concert pitches. The conversion accepts up to 128 strings. Practice offers bass, six-, seven- and eight-string standard and named lowered/drop profiles, plus custom pitch lists.

## Search and constraints

Each note's candidate list includes every string on which its pitch is in range from the effective open pitch to the highest playable fret. A tie chain occupies one compatible position. The engine walks onset order and keeps up to 48 alternatives open across the whole passage, so a position is settled only once the music after it has been seen. It ranks fewer missing notes first, then the total cost for the hand. String reservations carry forward from note to note. A note that only rings on can be picked again at the same fret, but written notes never overlap on a string. A final pass checks expanded sounding playback order, including repeat jumps. Pedal, let-ring and other sounding extensions can conservatively leave more notes unresolved.

Notes that start within 20 ticks count as one chord and are judged together, so their order does not matter. The costs are:

- **Moving:** four frets sit under the hand, and it moves no further than it has to. A move costs more the longer it is along the neck and the less time there is. Rests and open strings give time. Slides make a move almost free.
- **Stretching:** measured as distance along the neck, so four frets near the nut cost more than four higher up. Bass necks count as a third longer. The preferred span is still a cost and not a limit.
- **Fingers:** one finger can bar several strings at a fret. Shapes needing more than four fingers cost heavily but stay possible when nothing else fits.
- **Chords:** skipped strings inside a chord cost a little, and so does changing shape between chords.
- **Techniques:** bends and vibrato avoid open strings, palm-muted notes favor the lower half of the strings, and tapped notes leave the hand where it is.

Authored hammer-on, pull-off, slide and grace links constrain connected positions to the same string when the search can place them. Links whose fingering is missing remain in the source score and appear in the report. The solver adds no technique links to MIDI. An incompatible or out-of-range note has no physical fingering. No note is deleted or shortened. The search is bounded and does not promise the best possible result. Very dense chords can have more unresolved positions than a hand-arranged transcription. The engine does not name fingers or model partial capos, bend reach, picking patterns or an overall difficulty score.

## Practice and saved projects

A pitch-preserving preview projects the track's fingerings for tablature and fretboard. A pitch-changing preview displays the number of changed pitches and examples before opening a derived project. It does not change the score or restart audio. Apply creates a named alternate and marks the project dirty. Open the Practice tuning menu to restore Original, select a saved alternate or launch the editor. Active choices and the preferred Practice configuration are local. The archived arrangement remains portable. The optional clean guitar preset is an explicit sound change and uses the existing mixer update.

Keeping original frets requires a complete source fingering and the same string count. Changing pitch at those positions, or explicitly transposing and rearranging, creates a separate unsaved project using the existing replacement guard. The derived project retains stable note IDs, timing, channel data, other tracks and recording references. Alternatives for the changed track are cleared in the copy because they describe the old pitches. Practice position, loops and bookmarks carry into the copy. Playback starts paused with a new sequence. An attached recording still has the original pitches.

## MIDI readability and measurements

In readable MIDI mode, `src/engraving/rounded.rs` writes a display copy of the part. Each beat gets the simplest division that explains its onsets: eighths, sixteenths, triplets or finer. Attacks within 40 ticks form one chord unless they need the same string. Lengths run to the next attack when the gap is short, and clear gaps become rests. The copy has one voice, so a note held under later ones is written shorter than it sounds. Playback, seek targets, glow, saved notes and export keep the recorded ticks, and the tooltip names them. The Display menu can restore exact tick labels and separate columns. Guitar Pro notation is unaffected.

`tests/fingering_quality.rs` scores results on 14 original passages, project files and generated parts. Run it with `cargo test --release --locked --test fingering_quality -- --ignored --nocapture`, and set `SHOW_TABS=1` to print the tabs. The optimized build arranges a 7,200-note part in about 0.15 seconds. The figures below are from the solver before Milestone 009.

The development debug build assigned a 4,000-note eight-string melody in roughly 39–43 ms. The first locally available melodic track contained 978 notes and took about 39–42 ms per conversion. Six-string E standard assigned 975, while seven-string B standard and Drop A each assigned 978. The source remained unchanged and each generated arrangement passed project validation. All assignment runs outside the audio callback.

Milestone 006-C.1 delivers the foundational Milestone 008 controls for working with instrument profiles, capos, tuning and transposition in Practice. It brings forward Milestone 009's pitch-preserving position enumeration, bounded passage assignment, unresolved-note reports and alternate arrangements. Milestone 009 plans whole passages and takes techniques into account. Composition editing remains future work.

## Import preview

Unified Import Song can preview and save a pitch-preserving alternate for one selected melodic MIDI track. It uses the same target tuning editor and solver as Practice and shows unresolved notes before confirmation. Other selected tracks keep their original view and sound. Practice can add or switch arrangements after import.
