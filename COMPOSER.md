# Composer design (Milestone 010)

Status: 010-A, 010-B and 010-C are built. The user approved layouts A and C combined, the rounded label and always-full measures. 010-D is built. 010-E is built.

## Stages

- **010-A:** write and edit tablature, with undo and redo.
- **010-B:** techniques, tempo and time signature editing in the same undo history.
- **010-C:** piano roll.
- **010-C2:** more piano roll tools, approved 2026-12-28 in three steps. All three are built: faster writing, ghost notes and scales, and chord stamps. Strum and humanize were declined.
- **010-D:** standard notation, layout A, approved 2026-12-28. Step 1: reading (built). Step 2: key signatures (built). Step 3: writing on the staff (built).
- **010-E:** chord and scale libraries, and theory tools. Layout A (side panel, with scales on the fretboard), approved 2026-12-29. Step 1: chord and scale panel (built). Step 2: scale positions, inserted as notes (built). Step 3: chords in the key, naming selected notes, and intervals (built). Step 4: drag and drop onto the score and piano roll (built). Dragging saved phrases waits, because it needs a place to store them.

Each stage needs its own approval.

## Research

| Source | What it shows |
| --- | --- |
| [Guitar Pro 8 shortcuts](https://www.guitar-pro.com/docs/gp8/appendix/shortcuts) | Arrows move between beats and strings. `R` is rest, `L` tie, `.` dot, `/` triplet, `Ins` inserts a bar and `Alt+Up/Down` are Move Up and Move Down. `+` makes notes shorter and `-` longer. Its shortcuts cannot be changed. |
| [MuseScore tablature handbook](https://handbook.musescore.org/idiomatic-notation/guitar/entering-and-editing-tablature-notation) | A box marks the active string and digits enter frets. `Ctrl+Up/Down` or dragging moves a note to a neighboring string at the same pitch, only if that string is free and can play it. |
| [TuxGuitar](https://github.com/helge17/tuxguitar) | Open source editor in Java under the LGPL. Useful for comparing behavior. No code will be copied. |
| [rust-music-theory](https://docs.rs/crate/rust-music-theory/latest) | Chords, scales and intervals, listed as MIT. A candidate for 010-E. |
| [music-notation](https://www.dsebastien.net/music-notation-library/) | Finds chord voicings from notes for any tuning, listed as MIT. A reference for 010-E, where the FretForge solver could judge the shapes. |

Licenses come from the project pages or search listings. Check the license files before adding any dependency. 010-A needs no new dependency.

## 010-A behavior

- **Cursor:** marks one string at one beat. Left and Right move by beat, Up and Down by string.
- **Fret typing:** digits write a note at the cursor with the chosen length. A second digit typed quickly makes a two-digit fret. The cursor stays, so a chord is built by moving to another string. Frets beyond the instrument are refused with a message.
- **Lengths:** whole to 32nd, dotted and triplet. The length applies to the next note, or to the selection.
- **Full measures:** rests fill the empty space, so a measure is never too short or too long. A longer note replaces what follows it in the measure. A note that would cross the barline is refused with a message.
- **Measures:** insert, delete and append. Right-clicking a measure on the score, or in the measure bar of the piano roll, also offers to delete it (requested 2026-12-28). Undo brings it back.
- **Selection:** Shift with arrows, or drag. Delete, copy, cut and paste work on it.
- **Suggested positions:** `N` opens a box for a note or a fret. `4` is fret 4 on the cursor's string, `4 A` names the string, and `12 E2` tells two E strings apart (requested 2026-12-28). The choices are ranked by the fingering solver, using the notes around the cursor.
- **Fingering fix:** `Alt+Up/Down` moves a note to the next string at the same pitch, and a menu lists every possible position. A string that is in use is shown as unavailable.
- **Undo and redo:** `Ctrl+Z` and `Ctrl+Y`, one step per action, separate for each open song.
- **Sound:** a new note is heard when it is written. Space plays from the cursor.

- **Fretboard:** hidden or shown by a beveled **Show Fretboard** / **Hide Fretboard** label in the middle of the bottom divider. The divider curves around the label. While hidden, the divider is the top edge of the player bar, so the score loses no space. Shown, the divider and label rise with the fretboard. The choice is remembered. Clicking a fret writes that note at the cursor. Dots show where the selected note can be played, clicking one moves it, and a string in use is dimmed. While hidden, the same choices open in a menu beside the note. Reduced motion turns off the sliding.

Practice stays read-only. Saving keeps using the existing save commands, and imported source files are never written.

## 010-E behavior

- **Name:** the panel is called **Chords & scales**, because Library already is the page with songs.
- **Search:** understands symbols and words, with or without a root. A name that is both a chord and a scale, such as `A minor`, stays on the open page. `src/music/names.rs` reads and writes names.
- **Note names:** each note of a chord or scale gets its own letter. A black key as root gets the name that needs fewer sharps and flats, so B♭ major but F♯ minor.
- **Shapes:** `shapes` in `src/arrangement/shapes.rs` lists, for each place of the root up to fret 14, the easiest shape with open strings and the easiest one that can be moved. The root is always the lowest note.
- **Insert:** replaces the notes that start at the cursor, with the length of the notes there or the chosen length. On the piano roll, notes that sound from before keep their strings, and a shape that needs one of them is refused.
- **Chords in the key:** `Key::chords` gives the three-note chord on each note of the key signature at the cursor. A minor key also gets the major chord on its fifth note, because songs use it so often. A root that belongs to the key is written like there, so D♭ major has G♭ and not F♯.
- **Chord names:** `Named::find` in `src/music/harmony.rs` compares the notes with every chord type. Octaves don't matter, and a chord of four or more notes may lack its fifth. If two names fit, a complete chord wins, then the one with the lowest note as root. Another lowest note is written after a slash.
- **What is named:** the selection, or the notes at the cursor on the score. Dead notes and the rest of a tied note don't count. Two pitches give an interval, and more give a chord. The panel shows it above its buttons, or the fretboard header does while the fretboard is open, because the panel is short then.
- **Drag and drop:** shape tiles, chords of the key, the fret range and the scale diagram can be dragged. A drop does the same as Insert at that place. The score takes the closest beat and the length of the notes there. The piano roll takes the grid line before the pointer, and only the time counts, because the shape sets the pitches. `Library::held` says what is being dragged.
- **Scale positions:** `scale_positions` in `src/arrangement/scales.rs` finds them for any tuning. There is one for each scale note on the lowest string. Of two notes a semitone apart only the lower one counts, because the other gives nearly the same pattern. In standard tuning this gives the five known patterns for major, minor and pentatonic scales. Each position rises without leaving a note out, and the one that starts on the root is chosen first.
- **Inserting a position:** writes single notes from the cursor on, up, down, or up and back with the top note once, in the length the toolbar shows. It replaces the notes that start in that stretch and is one step for undo. Notes that cross a barline are tied, and triplets are written as groups where they fit. If the song is too short, nothing is written and a message says how many measures are missing. In the tab the cursor moves behind the new notes. On the piano roll they are selected.
- **Hear:** needs the Synth and stopped playback, like every note preview.
- **Fretboard:** a scale is marked while its page of the panel is open, one position at a time or on the whole neck. A narrow fretboard scrolls to the position. While the fretboard is hidden, the panel shows a diagram.
- **Turning the neck (requested 2026-12-29):** `Preferences::neck` holds **Left-handed** and **Flip strings** for the Composer and Practice fretboards. Diagrams follow Left-handed. Every new neck drawing has to follow it. It also holds the choice between fret numbers and note names (`Turn::names`), which took the place of Pitch labels in Practice. Notes of the song are drawn over it. Clicking a fret writes a note as before.

## 010-B behavior

Built with layout A, approved on 2026-12-27: a techniques row below the toolbar, folding into one Techniques button in narrow windows. Drawing: `target/ui-menus/proposals/composer-techniques.html`.

- **Techniques:** hammer-on and pull-off (`H`), slides (`S`, picked `Shift+S`, in and out), bends (`B`), vibrato (`V`, wide `Shift+V`), palm mute (`P`), let ring (`I`), dead note (`X`), harmonics (`Y` for natural, others in the menu), ghost (`O`), accent (`;`), staccato (`!`), grace notes (`G`), and tremolo picking, tapping, dip and dive bomb from the menu.
- **Rules:** a technique applies to the selected note or selection, and the same action removes it. Hammer-on or pull-off follows from the next note on the same string, and flips if a pitch change reverses it. With no such note, a message says so.
- **Grace notes:** take a 32nd note of time from the note before, or from the main note when played on the beat. Removing one gives the time back. The cursor moves to the new note so a fret can be typed at once. A hammer-on or slide written earlier keeps pointing at the main note.
- **Tempo:** click the mark on the score, the BPM button in the techniques row, a measure's right-click menu or the options menu. The change applies until the next one or, with **Only some measures**, up to a chosen measure, after which the earlier tempo continues (`History::set_tempo_between`). A selection fills in its measures. The full Tempo editor stays, with a remove button on each change, and its changes join the same undo history, also when it is opened from Practice.
- **Time signature:** applies to all tracks, for one measure or until the next change. Longer measures get rests. Shorter ones remove notes that no longer fit, after a warning.
- **`B`** means Bend in Composer. It still sets the loop end in Practice.
- **YouTube player:** it uses Practice's column (`composer_video`, `Placement::with_tools`) without the synchronization tools and the view with only the recording. The toolbar runs beside it when 720 points are left, and above it otherwise. The chord and scale panel goes below the video when 330 points are free there.
- **New songs** open in Composer, at the user's request (2026-12-27). Opening a saved project keeps the current page.
- **Sound:** tapping is shown but does not change the sound.
- **Left out:** trill, pick strokes, slap, pop, sweeps, scrapes, rasgueado and volume tremolo. They can be imported and shown.
- **In no stage yet:** editing repeats, alternate endings and section names.

## 010-C behavior

Built with layout A, approved on 2026-12-27 with overlapping notes and without piano and drum parts. Drawing: `target/ui-menus/proposals/composer-piano-roll.html`.

- **Switch:** Score and Piano roll, at the right end of the techniques row. When there is too little width it becomes one icon button. The options menu always has the switch too, and very narrow windows only show it there while the tab is open.
- **One song, two views:** tab and roll share the notes, cursor, selection, techniques, copy and paste, and undo history. A selection on the roll that skips notes in between does not become a stretch in the tab, so nothing extra is selected.
- **Mouse:** click an empty spot to write a note. Right-click a note to delete it. Drag a note to move it, drag its right edge to change its length, drag from an empty spot to select. Shift+click adds or removes a note. Clicking a piano key plays it. Escape cancels a drag. A dragged note is heard at each new pitch while the song is stopped. Dragging with the middle button pans the page. During playback, a page that was moved away from the playhead stays there until the playhead comes back into view.
- **Note length:** a new note has the toolbar's length, or the length of the last note that was resized with the mouse. Choosing a length in the toolbar goes first again. **Keep last note length** in the Grid menu turns this off (requested 2026-12-28, on by default).
- **Past the end:** the grid goes on in gray after the last measure, like FL Studio (requested 2026-12-28). Notes there are saved with the song but are not in the score, the tab, playback or MIDI export. A note counts only if all of it is inside the song. A note drawn or stretched from inside the song stops at the end, and a note moved over the end turns gray as a whole. Adding a measure at the end takes in the notes that then fit. Techniques can be added once a note is in the song. The cursor stays in the song.
- **Keys:** `Ctrl+Up/Down` moves the selection by a semitone, `Ctrl+Shift+Up/Down` by an octave, `Alt+Left/Right` by one grid step. `Enter` writes a note at the cursor. `Q` moves the selection to the grid. Fret digits stay in the tab view.
- **Tools (010-C2, step 1):** the button beside the grid switches between Draw, Paint, Slice and Chord. Paint writes a row of notes of the current length at one pitch while dragging, and leaves out places that are taken. Slice cuts a note at the grid line nearest to the click. Marks for the whole note go to both halves, and a slide or hammer-on out of the note goes to the second one.
- **Strings of moved notes:** a moved note keeps its string if it can, or else takes a free one. Notes moved together may trade strings (`trade` in `roll.rs`). Notes that were not moved never change their string, so a move is refused if they leave no place.
- **Chord tool (010-C2, step 3):** a click writes a chord of the chosen type, with the clicked note as its lowest. The pointer shows the shape with its frets first. `src/arrangement/shapes.rs` finds it for any tuning: four fingers, one of which can lie across the lowest fret, within four frets, at most one muted string inside, and as many strings as reasonable. Low frets and shapes without awkward stretches win. Chords with four notes may leave out the fifth. Notes that already sound keep their strings, and a chord without a playable shape is refused.
- **Where notes are played (requested 2026-12-28):** `Alt` and the mouse wheel over the roll switch between the ways to play the same pitches. With the Chord tool on an empty spot it moves the root to another string before the chord is written, and the next chords keep that string. Over a note it moves that note, or the selected notes, to the next position. Up means higher strings and lower frets. `Alt+Up/Down` does the same for a selection. The Tool menu lists the strings under **Root on string**, with Auto as the default. `holds` in `shapes.rs` finds the positions and `History::move_shape` applies them.
- **Sweep erase:** with the right button held, every note the pointer passes is deleted. It is one step for undo, and Escape cancels it.
- **Selected notes menu:** Duplicate (`Ctrl+B`) copies the notes right after themselves, at the next grid line. Glue joins selected notes of one pitch, also over gaps, unless an unselected note of that pitch lies between them. Quick legato ends each note where the next selected one starts. A single note reaches to the next note of the part.
- **View menu (010-C2, step 2):** the eye beside the other menus. A switch shows the notes of other parts, with one switch for each part. They can't be clicked, drums are left out, and rows are added when another part goes lower or higher. The main switch is a saved preference. The choice of parts lasts while the song is open.
- **Key and scale:** 12 keys and 13 scales. The rows of the scale are tinted, the root more strongly. It is stored in `Song::scale`, is one step for undo, and never limits what can be written or changes how the song sounds.
- **Grid:** 1/4 to 1/32 and triplets. Off is offered only for imported MIDI parts.
- **Loudness:** bars below the notes, from 1 to 127. Short pages leave them out.
- **Frets:** each note shows its fret. A moved note keeps its string when it can, otherwise the fingering solver picks a free position. Pitches the instrument cannot play are shaded and refused with a message.
- **Imported MIDI:** notes can be moved, resized and added with their recorded timing. Recorded pitch-wheel and pedal data stays where it is.
- **Written parts:** measures stay full. A note that crosses a barline, or has a length that no single note has, becomes tied notes, which the roll treats as one. Notes of one start and length share a chord.
- **Overlapping notes:** a note that sounds together with notes of another start or length goes to a second voice, and nothing is replaced. A voice that is no longer needed goes away.
- **Copy and paste:** pasting on the roll adds notes beside what is there. Pasting in the tab still replaces the stretch it covers, unless the notes were copied on the roll.
- **Not included:** piano and drum parts, turning an imported MIDI part into a written one, showing other parts behind the notes, drawing bend curves, and recording from a MIDI keyboard. Loudness has no keys yet.

Research: [FL Studio](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/pianoroll.htm), [REAPER](https://www.cockos.com/wiki/index.php/Note_Creation_and_Editing) and [Ableton Live](https://www.ableton.com/en/live-manual/12/editing-midi-notes-and-velocities/) all use a snapping grid and a loudness lane below the notes. This comes from search results, not from testing the programs.

## 010-D behavior

Built with layout A, approved on 2026-12-28. Drawing: `target/ui-menus/proposals/standard-notation.html`.

- **Choice:** Tablature (default), Tablature and notation, or Notation only. It is one saved preference for Practice and Composer. Drums and parts without strings keep their present view.
- **Clefs:** treble with an 8 for guitars, plain treble for high instruments, bass with an 8 for basses. `Clef::for_tuning` decides from the tuning.
- **Accidentals:** written against the key of the measure. A sign lasts for its measure, and a tied note repeats none. Double sharps and double flats are never chosen.
- **Key signatures:** `Measure::key` holds the key of every measure, like its meter, so added and deleted measures need no special care. A change shows the new key. Naturals only appear when C major or A minor takes over. A change at the start of a line is not announced at the end of the line before.
- **Changing a key:** click the clef or the key on the staff, or use the options menu. It covers the measures up to the next change, or the whole song. It never moves a note, and it is separate from the piano roll's key and scale.
- **Single notes:** `J` switches between sharp and flat (`Note::spelling`). Tied notes switch together. Moving a note to another pitch lets the key decide again. Notes such as D have one name, and a message says so.
- **Voices:** with two voices the first has its stems up and the others down.
- **Lengths:** recorded MIDI is shown in rounded lengths (`src/engraving/rounded.rs`), in one voice. Playback and the saved song keep the exact one.
- **Editing:** clicking a note on the staff selects it, and frets can be typed as usual. In notation only, an empty spot selects a beat but no string.
- **Writing on the staff:** pointing at a line or space shows the note, its string and its fret. A click writes it with the current length and selects it. It joins a chord that starts there. A new note follows the key, or an accidental before it in the measure.
- **Changing the pitch:** drag a note head up or down, or press `Ctrl+Up/Down` for a semitone and `Ctrl+Shift+Up/Down` for an octave. Dragging sideways still selects. A pitch without a free string is refused with a message, and so are recorded parts. Code: `src/edit/staff.rs`, `src/ui/tab/composer/staff.rs`.
- **Horizontal layout:** the clef is at the start of the song and scrolls away with it.
- **Left out:** printing, MusicXML, piano and drum staffs, lyrics.

## How it fits the code

- `src/music/key.rs` is the key itself. `src/notation.rs` names pitches and chooses clefs, key signs and accidentals. `src/ui/tab/staff.rs` places and paints the staff from the columns, beams and tuplets of `layout.rs`.

- `src/edit/` holds the rules without GUI code. `rhythm.rs` keeps measures full, `notes.rs` writes, moves and deletes, `clip.rs` copies and pastes, `technique.rs` and `grace.rs` add playing techniques, `roll.rs` moves notes freely for the piano roll, `reshape.rs` paints, cuts, joins and connects them, `measures.rs` changes time signatures and moves connected data, `keys.rs` changes keys and spellings, and `history.rs` holds undo and redo. Every edit runs `Project::validate` and is taken back if it fails.
- An undo step stores only what changed. The history keeps at most 500 steps.
- `Track::spare` holds the notes past the end, counted from the end of the song, so measures added or deleted earlier keep them in place. Files without such notes are the same as before. Older versions open files with them, but drop them when saving. There are no new dependencies.
- `src/ui/tab/composer.rs` owns the cursor, selection and keys of each open song. `bar.rs` is the toolbar, `neck.rs` editing on the fretboard (its drawing, label and options are in `src/ui/tab/neck.rs`, shared with Practice), `techniques.rs` the techniques row and menus, `marks.rs` the tempo, time signature and key boxes, `roll.rs` the piano roll, `choices.rs` the position lists and `sound.rs` the note that is heard while writing.
- The page uses the Practice score view through `Viewport::edit`. Practice never sets it, so it stays read-only.
- `Audition::retime_later` follows an edit at once and prepares its sound 0.45 s after the last edit, or when playback starts.
- `Places` in `practice_controls.rs` holds the loop, bookmarks and recording loop that move with the measures.

## Rules for connected data

- **Saved arrangements:** they store string and fret by note ID, and the pitch must match. Changing a pitch or deleting a note removes that entry in the same undo step.
- **Fingering fixes:** they change the view being edited, either the original track or the chosen arrangement, and leave the other alone.
- **Ties, slides and hammer-ons:** deleting a note removes links that point to it.
- **Video sync, loops and bookmarks:** adding or removing measures moves everything after them. Sync points store the measure structure they were made with, so they need to be moved with the music, with a warning if a synced measure is deleted.
- **Imported MIDI:** its notes do not sit on a grid. 010-A allows fingering fixes, new pitches and deleting there. Their rhythm is edited on the piano roll only.
