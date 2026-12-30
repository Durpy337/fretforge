# Changelog

## 0.3.0 (unreleased)

No changes yet.

## 0.2.0 (2026-12-30)

- **Automatic sync:** the new **Automatic** tab in Practice **Sync** plays the YouTube video once, listens to it and matches it to the tab. The result shows which measures to check, marked amber on the tab. Preview it before you apply it, and undo it with one button. No sound is saved. It is the first tab for recordings without any sync. Songs recorded to a click keep their even tempo through quiet intros, unclear passages and fading endings.
- **Change video:** a button on the video panel and in the playback source menu puts another YouTube video in place of the current one. When a song has several videos, the last one added or chosen now opens with it.
- The tempo can change for only some measures. **Only some measures** in the tempo box sets the last one, and the tempo from before continues after it. Selected measures are filled in.
- Composer shows the tempo at the cursor next to **Chords & scales**. Click it to change it. Right-click a measure and choose **Tempo at measure** for the same box.
- Both fretboards can show note names, such as B3, instead of fret numbers. Choose **Fret numbers** or **Note names** in the fretboard's **Options**. In Practice this replaces **Pitch labels**.
- In Composer, the YouTube player sits beside the score with a movable divider, as in Practice. Narrow windows keep it at the bottom. **Chords & scales** opens below the video when there is room.
- **Add a recording** in the playback source menu works. It opens a field for a YouTube link, then adds the video to the song and switches to it.
- Each change in the tempo editor's list has its own remove button.
- Fixed: long Guitar Pro 6, 7 and 8 songs with many tracks were refused. Their score can now be 100 MB instead of 4 MB, and the message names the limit that was passed.
- Fixed: at display scales such as 125%, the tempo editor kept growing wider.
- Fixed: in the horizontal layout, the scroll bar runs above the fretboard label instead of behind it.
- Fixed: hints of the buttons around the YouTube player opened behind the video.
- Fixed: after a click in the YouTube player, FretForge did not get the keyboard back when you clicked in the app again.

## 0.1.0 (2026-12-29)

### License

- FretForge is free software under the GNU General Public License, version 3 or later. About names it.
- `THIRD_PARTY_NOTICES.txt` holds the licenses of the sounds, fonts, icons and code libraries, and comes with each download.

### Window

- FretForge has its own icon on the .exe file and in the taskbar, and the file shows its name and version in Windows.
- Nightly builds show their date and commit next to the version in About.
- The minimize, maximize and close buttons fill the corner of the window. With the window maximized, moving the pointer into the top right corner reaches the close button. Focus view does the same.
- Their highlight stops above the line below the header.

### Chords and scales

- **Chords & scales** opens a panel beside the score in Composer, from the button next to the piano roll switch or the options menu.
- Type a name such as `Am7`, `F# sus4` or `A minor pentatonic`, or pick the root and type from lists.
- A chord shows its notes and several playable shapes along the neck, for the tuning of your part. **Hear** plays it, and **Insert** writes it at the cursor in place of the notes there. It is one step for undo, and works on the score and the piano roll.
- A scale shows its notes, plays from its root up, and is marked on the Composer fretboard with the roots filled in.
- Step through the positions of a scale along the neck, in any tuning, or show the whole neck. **Insert** writes a position as notes going up, down, or up and back, in the current note length. It is one step for undo.
- **Chords in the key:** the Chords page lists the chords of the key at the cursor, with their Roman numerals. Pressing one plays it and shows its shapes. Minor keys also list the major chord on the fifth note, such as E in A minor.
- **Chord names and intervals:** the panel names the chord that the selected notes make, such as `Am7/G`, or the distance between two notes, such as a perfect fifth. On the score it also names the notes at the cursor. With the fretboard open, the name is in its header.
- **Drag and drop:** drag a chord shape, a chord of the key, or a scale position from the panel onto the score or the piano roll. A preview shows where the notes go, and turns orange if a scale needs more measures. Letting go writes them as one step for undo, and Esc cancels.
- Seven more chord types: 6, minor 6, 9, minor 9, major 9, 7sus4 and half-diminished. The Chord tool of the piano roll has them too.

### Fretboard

- The Practice fretboard is at the bottom of the page, like in Composer, with the same **Show Fretboard** label. It replaces the floating window and the toolbar button.
- It belongs to the tablature. A YouTube recording or the sync tools keep their own area beside or below it.
- **Options** above the strings turns the fretboard. **Left-handed** puts the nut at the right, and also mirrors the chord and scale diagrams. **Flip strings** puts the lowest string at the top. Practice and Composer share both.
- The Practice fretboard follows a synced YouTube video, with upcoming notes, repeats and loops. Where the video is not synced, the neck stays empty.
- Every pick shows a short ring on the Practice fretboard, also when a note repeats, and old notes fade out like the numbers of the tablature. Very short notes and notes held over a barline are no longer missed.
- The view menu has a sheet music icon. With a YouTube video in a wide window, the toolbar ends beside the video, so its menus open under their buttons.
- In Practice, Options also has upcoming notes, fret labels, pitch labels and height.
- All of these choices are remembered.

### Instrument and tuning

- The tuning button opens one **Instrument and tuning** window. It replaces the small menu and the separate window.
- Results update by themselves, on the score too, so there is no **Preview fingering** button. One line says whether every note fits, and **Details** has the rest.
- Each open string has its own box. **+** and **−** add or remove a low string, and a whole tuning can be pasted into one box.
- Keep the pitch, keep the frets, or transpose, each with a short explanation.
- The window opens in Composer too. The old menu could not open it there.
- Undo in Composer works past a tuning that was saved in the meantime.
- Saved arrangements are in a list at the top of the window.
- A part with a known tuning shows its instrument and tuning by name instead of Custom instrument.
- Import Song uses the same fields when it arranges a track for guitar.

### Sidebar

- Removed the **Arrange** page. It only listed tracks and saved arrangements. The tuning button in Practice and Composer changes the tuning and holds the saved arrangements, and the Library panel lists the tracks.

### Toolbar

- The tuning button says "6 strings" instead of "6 str", and has more room in Composer.
- The Composer options button is no longer cut off at the smallest window size.

### Home and Library

- **Home** starts with the open song, or the last one, with **Practice** and **Compose** buttons. Below it are four ways to start a song, your recent songs, and the practice piece.
- **Library** lists your songs with title, artist, tracks, tuning and when each was last opened. Search them, or sort by last opened, title or artist. A side panel shows the details of the chosen song.
- **Show in folder** opens the song's folder. **Remove from list** takes a song off the list and leaves its file alone.
- Songs whose file is missing or damaged stay in the list with a warning until you remove them.
- The list remembers 200 songs instead of 12. Open Recent in the app menu still shows the last 12.
- A song opened from Home or Library is shown in Practice at once.
- The details of the current song moved from Home to the Library panel. Closing a song is in the app menu and on its tab.

### Tablature

- Tied notes look like printed tablature. The fret is written once, and an arc on each string leads to every place where the note goes on. A tie into a new measure shows the fret in brackets once. Point at a tied note, or select it, to see its fret.
- During playback the written fret stays lit until the last tied note ends.
- Hammer-ons and pull-offs have a wide arc from number to number, with a clear H or P. In a chord the letter is written once, and the lowest string has its arc below.
- Markings follow the style of Songsterr. A chord shows a marking once, not once for every string.
- The whammy bar is a line that follows the pitch, with the amount above it. Vibrato and trills are one wave above the music, as long as the note.
- Palm mute, let ring, harmonics and rasgueado show their name once, then dashes up to a closing bar.
- Bends have an arrow that rises over the strings to the amount, and comes back down for a release.
- Tremolo picking is one to three strokes through the stem.
- Ties of a chord curve up on the upper strings and down on the lower ones.
- Rests stand on the strings, in the shapes of printed music. Half notes have a short stem and whole notes have none.
- The time signature stands large on the strings at the start and wherever it changes. In Composer, click it to change it.

### Online import

- **Find Songs Online** has a new layout: one large search field, a readable list, and a side panel with the chosen song's details, tracks and one **Preview and import** button.
- Results show their download count and can be sorted by it.
- **Import Song** shows the title, the key facts and the tracks first. File details, contributors and compatibility warnings fold open below. The button names how many tracks it imports.
- The import source list no longer shows websites that do not work yet.
- Removed the difficulty and string count filters, the provider order menu, and the column menu and column resizing. The first three had no use without Songsterr.
- Removed Songsterr from Find Songs Online and Import Song, with its JSON import. Its rules do not allow tools to fetch tabs, so its results could not be imported. Projects imported earlier still open, and Guitar Pro or MIDI files downloaded from any website still import.

### MIDI import

- Every melodic part of a MIDI file now arrives as tablature with frets, whatever instrument it was made for. No setting is needed, and each part keeps its own sound. Drums keep their own view.
- The tuning follows the lowest notes: standard first, then lower tunings, then a guitar or bass with more strings.
- MIDI parts show the name of their instrument, such as Marimba, instead of a program number.
- Notes that run a little into the next one, as in many exported files, can now share a string. Their recorded timing stays exact.
- Recorded MIDI is now written in ordinary note lengths, on the tablature and on the staff. Notes played nearly together share one place, a note just before a barline moves to its beat, and gaps get rests. Playback, saving and export keep the recorded timing. Turn off **Readable MIDI rhythm** in the display options to see the exact timing.

### Milestone 010-D — Standard notation

- A staff with standard notation can stand above the tablature, or replace it, in Practice and in Composer. Choose **Tablature**, **Tablature and notation** or **Notation only** in the score view menu, beside the zoom.
- Notes on the staff light up during playback. Click one to play from it, or to select it in Composer.
- Guitar parts use a treble clef and bass parts a bass clef, both with the small 8 that means they sound an octave lower.
- In **Composer**, the switch **Tab** is now called **Score**.
- The note box (N) also takes frets. Type `4` for fret 4 on the cursor's string, or `4 A` for fret 4 on the A string.
- On the piano roll, hold **Alt** and turn the mouse wheel to play the same notes on other strings. This works for a chord before you write it, and for notes that are there already. Alt+Up/Down does it from the keyboard.
- Write on the staff in Composer. Click a line or space to add a note, and drag a note up or down to change its pitch. The app picks the string and fret and shows them before you click.
- **Ctrl+Up/Down** moves notes by a semitone in the score too, and **Ctrl+Shift+Up/Down** by an octave. Use it to write a sharp or flat.
- Key signatures. In Composer, click the clef or the key on the staff, or choose **Key signature** in the options menu. Pick a major or minor key, from that measure to the next change or for the whole song.
- The key decides whether a note is written as a sharp or a flat, and only notes outside the key get a sign. Note details use the same names.
- **Switch sharp or flat** (J) writes a selected note under its other name, such as D♭ for C♯. The sound and the fret stay the same.
- Keys are read from Guitar Pro and MIDI files, and written to exported MIDI files. Import a file again to get its key.
- The Tool menu can keep the root of new chords on one string.
- The light that runs around buttons on hover no longer appears on the measure bar of the piano roll, on the X of a song tab, or on the title bar of windows such as Find Songs Online and their X.

### Milestone 010-C2 — More piano roll tools

- **Paint** writes a row of notes while you drag, and **Slice** cuts a note in two. Choose a tool with the button beside the grid.
- **Chord** writes a whole chord when you click its root. Choose from 12 types, and the app picks a playable shape for your tuning.
- **Duplicate** (Ctrl+B) repeats the selected notes right after themselves.
- **Glue** joins notes of the same pitch, and **Quick legato** stretches notes to the next one.
- Hold the right mouse button and sweep over notes to delete them.
- The new **View** menu (the eye above the piano keys) shows the notes of other parts behind yours, and shades the rows of a key and scale. The scale is saved with the song.
- Fixed: moving a note out of a triplet no longer fails with "Invalid tuplet".
- Notes that are moved together now trade strings among themselves when one of them would find none free.

### Milestone 010-C — Piano roll

- **Composer** can show a part as a piano roll. Switch between **Score** and **Piano roll** at the end of the techniques row, or in the options menu.
- Click to write a note, drag it to move it, and drag its right edge to change its length. Drag over an empty area to select several notes.
- Right-click a note to delete it.
- New notes keep the length of the last note you resized. Turn this off with **Keep last note length** in the Grid menu.
- The grid goes on in gray past the end of the song. Notes there are saved but stay silent until measures are added for them.
- A dragged note is heard at each new pitch. Drag with the middle mouse button to move around.
- Each note shows its fret. Notes keep their string when they can, and pitches the instrument cannot play are shaded.
- Bars under the notes set how loud each one is.
- Notes follow a grid from 1/4 to 1/32, with triplets. **Move to grid** (Q) tidies the selected notes.
- Notes can ring under other notes.
- Right-click a measure on the score, or its number on the piano roll, to delete it. Undo brings it back with its notes.
- Imported MIDI guitar and bass parts can now have their rhythm edited, on the piano roll.
- Tips no longer squeeze long text into the width of the previous tip.
- Tab and piano roll share the selection, techniques, copy and paste, and undo.

### Milestone 010-B — Techniques, tempo and time signature

- A techniques row in **Composer** adds hammer-ons, pull-offs, slides, bends, vibrato, palm mutes, let ring, dead notes and harmonics. **More** holds ghost notes, accents, staccato, tremolo picking, tapping, grace notes, dips and dive bombs. Choosing a technique again removes it.
- Most techniques have a key, such as H, S, B, V and P. In Composer, B now adds a bend instead of setting the loop end. Practice keeps its keys.
- Narrow windows fold the row into one **Techniques** button.
- Click a tempo or time signature on the score to change it, or use the options menu.
- A time signature can change one measure or every measure until the next change. FretForge asks before removing notes that no longer fit.
- A new song opens in Composer instead of Home.
- Techniques, tempo and time signature join undo and redo. So do changes made in the Tempo editor, also from Practice.

### Milestone 010-A — Write and edit tabs

- **Composer** writes and edits tablature. Move with the arrow keys or click, then type a fret.
- Notes can be whole to 32nd, dotted or triplet, with rests and ties. Measures always stay full, and an edit that does not fit shows a short message.
- Undo and redo every edit, separately for each open song.
- Select with Shift and the arrow keys or by dragging, then cut, copy, paste or delete.
- Add and delete measures. Loops, bookmarks, tempos and sync points move with the music, and FretForge asks before deleting a synced measure.
- **Add note** takes a name such as E3 and suggests where to play it.
- Move a note to another string at the same pitch, from a menu beside it or with Alt+Up and Alt+Down.
- **Show Fretboard** opens a fretboard below the score. It shows every place the selected note can be played, and clicking a fret writes or moves a note.
- A new note is heard as it is written, and Space plays from the cursor.
- Imported MIDI performances allow new pitches, positions and deleting. Their rhythm is edited on the piano roll.

### Milestone 009 — Smarter fingerings

- Automatic fingerings look at the whole passage, so the hand stays in position and moves when the music gives it time.
- Chords are checked for real stretch distances, barre shapes and the number of fingers.
- Palm-muted notes favor the low strings, and bends avoid open strings.
- Ringing notes can be picked again on the same string, so fewer notes are left without a position.
- Guitar Pro fingerings and saved arrangements do not change.

### Milestone 008-D.4 — Usability and accessibility

- **Instrument volumes** in the Practice toolbar has a volume slider for each instrument. It changes the same levels as the Mixer.
- Tab moves only between controls. It no longer stops on scroll areas, scroll bars and menu backgrounds.
- Closing a menu from the keyboard returns to the button that opened it.
- Screen readers hear which track each Mixer control belongs to, and the beat unit in New Song has a name. The player divider in stacked view shows keyboard focus.
- Reduced motion also stops animated scrolling, busy spinners and the blinking text cursor.
- With Bold gradients, status text on cards keeps its full contrast.
- Counts read correctly, such as "1 track" instead of "1 tracks".
- Esc closes Find Songs Online. If a list is open in it, Esc closes the list first.
- Sidebar tips open to the right, so they no longer cover the next icon.
- Scroll bars sit beside cards, menus and dialogs instead of on top of them.
- Playback goes back to saving processor time after a few late frames, instead of staying busy until it stops.
- Fixed optimized (release) builds, which failed to compile.

### Milestone 008-D.3-E — Guitar sound

- Clean, overdriven and distorted electric guitars now use a raw guitar recording played through a built-in amplifier and speaker.
- Palm mutes on those guitars last their full written length and stay strong. Distorted guitars with seven or more strings use a heavier mute.
- Repeated notes alternate between two recordings.
- Tracks choose their sound automatically from the song. Acoustic tracks use the nylon-string recording and jazz guitar tracks use the clean electric.
- **Sound** in the Mixer offers Automatic, Clean, Overdrive, Distortion, Nylon acoustic and Bass, each with a play button. Settings has the same play buttons under Sounds.
- The General MIDI instrument, library and SoundFont controls are kept and now fold under Advanced. Steel-string acoustic is available there.
- An instrument chosen in an earlier version is treated as the song's own instrument.

### Milestone 008-D.3-D — Color themes, Edge Sweep and startup logo

- Settings has five color themes (Violet, Ocean, Emerald, Sunset and Rose), a custom primary color, and gradient strength (Off, Soft or Bold). Each works in dark and light. Shades adjust so text stays readable, and playback, recording and warning colors never change.
- A glint runs once around the edge of an icon button or a button with a background when the pointer enters it. The logo, text buttons, list options and the minimize, maximize and close buttons do not have it. Reduced motion turns it off.
- Buttons with a background have a 1 px neutral outline that takes the accent color under the pointer.
- Fret numbers sit on neutral graphite capsules. One and two digits share the same size and are centered.
- On Windows, the logo appears while FretForge loads. A glow grows from its outline with the loading steps, then the logo fades as the window opens. Reduced motion shows it without animation.
- Continuous drawing now sleeps between frames instead of waiting actively for the display.

### Milestone 008-D.3-C — Sync tools

- Redesigned Quick Sync as numbered steps, Assisted Sync as a checklist, and Advanced Sync with the new marker first and saved markers below. Every control is kept.
- Reference Synth and the recording diagnostics now fold away in matching cards.

### Milestone 008-D.3-B2 — Remaining menus

- Redesigned Practice options, the playback menus, Mixer, Settings, the tempo editor and New Song to match the new Metronome, Loop and Sections menus. Every control is kept.
- Practice options now has Notation, Following and Cursor tabs. Playback speed is a grid of buttons, and playback options use switches.
- Mixer gives each track its own card. The audio diagnostics are folded into one line.
- Playback menus stay open until you click outside them, so a precise speed can be typed.
- **Apply Audio Settings** now sits below the Audio output and Instrument libraries cards, because it applies both.

### Milestone 008-D.3-B — Loop count-in, practice menus and sliders

- A–B loops now stop at B in every playback source. The playhead no longer runs into the next measure.
- Loops count in before each repeat. The setting is shared by Synth, Silent and YouTube, defaults to one measure, and offers Off, 1, 2 or 4. It replaces **Before each loop repetition**. A rest, when set, comes first.
- Redesigned the Metronome, A–B loop and training, and Sections and personal bookmarks menus with grouped cards, switches and labeled buttons. Selecting a bookmark goes to it, and **Edit** opens its details.
- Sliders now share the look of the playback timeline.
- Note details, New Song and tuning number strings from the thinnest, so the lowest string on a seven-string is String 7.

### Milestone 008-D.3-A — Sounding-note glow and note details

- Sounding notes and chords glow green in Synth, Silent and YouTube playback at full strength at once, then fade over 400 ms after release. Reduced motion removes the fade.
- Note hover details now include the measure, beat and note value.
- Fixed the current-measure tint appearing behind fret numbers in every measure of the active row.
- Fixed score hover details opening at the bottom of the window instead of beside the pointer.

### Milestone 008-D.2-E.4 — Reliable YouTube looping

- Fixed **Play from A** canceling itself when YouTube revised the video length without affecting the loop.
- Fixed **Play from A** stalling when the recording was already cued at A.
- Unexpected loop stops now explain the cause and offer an explicit **Retry** in the loop panel and playback status menu.
- The metronome and count-in menu now shows the same controls for Synth, Silent and YouTube. Controls that need Synth are disabled elsewhere.
- Removed the redundant **Practice synchronization** entry from the playback source menu. Use **Sync** in the Practice toolbar.

### Milestone 008-D.2-E.3 — Integrated Advanced Sync and marker management

- Moved Advanced Sync and its marker editor into the Practice recording dock. Precise timestamps, editing and removal confirmations work with the player unloaded or WebView2 disabled.
- Added selection, Alt-click seeking, and throttled recording-playhead scrubbing to the full Practice score while editing.
- Added a paused video parking action for compact editing. Consolidated recording associations, tempo access and diagnostics in Practice, and migrated the former Sync Editor workspace preference.

### Milestone 008-D.2-E.2 — Quick and Assisted Sync

- Added a scrollable synchronization panel to the Practice recording dock with Quick, Assisted and Advanced task tabs.
- Brought signed millisecond offset entry, nudges, start and score-position alignment, and optional two-point drift correction into Practice.
- Integrated Assisted selection, repeat occurrence, preview, apply, cancel and undo. Advanced still opens the full Sync Editor.

### Milestone 008-D.2-E.1 — Resizable Recording Dock

- Moved the Practice player beside the score with a resizable right-hand dock and a stacked layout for narrower workspaces.
- Added a recording-focused view, a shortcut to Sync Editor, and panel controls for resizing, keyboard focus and hiding at a confirmed paused cue.
- Kept the same native player and synchronization mapping during layout changes. The preferred width is a local setting, and loading or restoring YouTube still requires an explicit action.

### Milestone 008-D.2-D.3.1 — Header and Practice interaction corrections

- Prevented the FretForge menu from treating its opening input or a cached unfocused flag as dismissal.
- Added a per-project **After seeking during playback** count-in option for tablature and committed timeline seeks. Synth counts on the audio clock, Silent uses a visual count, and YouTube waits for a confirmed paused cue before starting its visual count.

### Milestone 008-D.2-D.3 — Integrated Windows title bar

- Integrated the Windows caption into the application header and kept minimize, maximize/restore and guarded Close accessible in Practice Focus view.
- Preserved native window moving, edge resizing, the system menu and saved window bounds. Added a system-decorations fallback and the native maximize hit target for Snap Layouts.
- Minimizing parks the confirmed YouTube cue for explicit player restoration.

### Milestone 008-D.2-D.2.1 — Practice visual corrections

- Corrected the trainer progress arrow and added effective tuning and string count to the tuning selector while preserving track names.
- Made the floating fretboard open at its content height and added mirrored fret inlays and open-note diamonds.
- Distinguished loop ranges with lavender shading and larger A/B hit targets. Fret numbers now paint above the playback cursor.

### Milestone 008-D.2-D.2 — Practice tools and interaction refinement

- Added authored and mapped loop durations, occurrence-aware A/B handles and a transport range based on the active loop. Trainer progress remains visible with the popover closed.
- Refined metronome, count-in, sections, bookmarks and fretboard controls. Added search and current-section badges.
- Added timed automatic resumption, a top-row wrapped follow mode, and reduced-motion support for viewport scrolling in Practice and Focus.

### Milestone 008-D.2-D.1 — Compact Practice toolbar

- Replaced the permanent title and settings rows with one toolbar for track, tuning, mute and solo, practice tools, Sync, layout, zoom and Focus view.
- Kept loop and training, clicks, bookmarks and display preferences in anchored popovers. Added a floating fretboard and access to authored tempo from Practice Options and the transport.

### Milestone 008-D.2-C — Bottom playback transport and application menu sizing

- Moved shared playback into one fixed bottom row with source, repeat-aware navigation, an interactive timeline, loop indicators, speed, volume and status.
- Sized the FretForge menu from its anchor to the current viewport edge. It opens at the top of its command list and scrolls when the available height requires it.

### Milestone 008-D.2-B — Application header and navigation sidebar

- Replaced the temporary File button with a grouped FretForge application menu. Added header access to song search, theme switching, and offline Help alongside the responsive project tab strip.
- Added the collapsed navigation rail, persistent expanded mode, keyboard focus and reduced-motion support. Rounded vector joins remove the guitar headstock artifact.

### Milestone 008-D.2-A — Visual design system

- Added reusable dark and light palettes, bundled Inter and fallback fonts, Lucide-style vector icons, typography, spacing, controls and fast tooltips.
- Adopted the foundation in the existing desktop shell, project tabs, Settings, menus, dialogs and score colors. Added a local reduced-motion preference and a debug component showcase.

### Milestone 008-D.1-C — Project state and tab refinements

- Distinguished authored mixer and instrument routing changes from local Practice settings. No-op track edits stay clean, and reverting them to the saved settings clears the track edit.
- Added duplicate title suffixes across tabs and close targets, with accessible names and source-safe tooltips. Replaced question-mark delimiters in the close prompt.
- Added explicit paused restoration in Practice for recordings parked on a tab switch. Restore retains the last confirmed cue, supported rate and video level settings.

### Milestone 008-D.1-B — Visible project tabs

- Open confirmed projects and imports in separate tabs. Focus duplicate native paths and keep existing edits when opening another song.
- Added keyboard switching, drag ordering, overflow selection, targeted Save As and guarded single and group close actions.
- Preserved independent Practice and recording state with paused session activation and one playback owner.

### Milestone 008-D.1-A — Independent project sessions

- Added independent document and playback state with stable runtime identities. Internal activation parks audio and recording, preserves project state and isolates pending operations.
- Added per-document save and close targets, collision checks and a multi-document shutdown guard. The existing desktop file workflow remains available. Recorded the approved design references for the upcoming tab bar.

### Milestone 008-D.0 — Desktop UI audit

- Documented all nine workspaces with native Windows screenshots, an interaction inventory and regression checklist. Recorded small-window Practice clipping and outdated Arrange guidance for later correction.
- Prepared project tab ownership recommendations and visual requirements for review. The application and project formats are unchanged.

### Milestone 008-C.2 — Synchronized recording practice

- Added repeat-aware A–B ranges for visible YouTube playback using Quick, Assisted or Advanced Sync. The existing tablature selection works in wrapped and horizontal layouts.
- Added supported-rate speed training, repetition progress, optional rests and visual count-in. Practice advances from confirmed player reports, suspends on timing loss, and yields to manual commands and Reference Synth comparison.
- Kept loop and training preferences local. Reopening a project leaves the player unloaded and training idle.
- Recorded pre-UI verification, including YouTube loop precision and coverage limits, the 1.5-second minimum at the fastest rate, and the outstanding native horizontal drag and human listening checks.

### Milestone 008-C.3 — Reference Synth comparison

- Added an explicit local comparison audition at a confirmed recording cue in Practice and Sync Editor. Return to the official player at the same cue with playback paused.
- Schedule existing synth events on the active Quick or Advanced Sync map, preserving expanded repeats, articulation timing and authored pitches. Reference scope, gain, mute and latency compensation use local settings.

### Advanced Sync preview playhead

- Added a thin white recording playhead alongside the blue score selection and amber saved markers. Ordinary clicks still select, Alt-click seeks, and dragging the white cursor scrubs with throttled intermediate requests and a final release seek.
- Preserve repeat occurrence and playback state while seeking. The preview shows when the recording leaves validated coverage, and scrub gestures leave saved markers untouched.

### Assisted Sync in Practice

- Added selection-only alignment with a distinct amber score indicator, repeat occurrence selection, a confirmed-time preview, and Apply, Cancel and Undo Last Correction.
- Reuse Quick Sync for offset and uniform drift, and Advanced Sync for additional points. Keep confirmed markers and the authored tempo in the existing project format.

### Milestone 008-C.1.1-B — Recording timing trace

- Added an opt-in local synchronization trace linking browser samples and bounded delivery latency to the projected score and painted playhead.
- Added seek request and confirmation records and a Sync Editor action for logging a listener-matched score beat and confirmed video time.
- Made local tracing discoverable in Settings and included the calculated beat, signed alignment differences and adjacent Advanced anchors in matched-beat captures.
- Fixed fractional-millisecond downbeat seeks landing just before the selected bar and eliminated the cursor jump between adjacent bars on the same wrapped staff.
- Restored visibility of Practice panels in YouTube mode and enabled synchronized section and bookmark navigation within coverage.
- Verified encoded tempo steps across legacy and modern Guitar Pro, repeat expansion, local playback and both synchronization maps. Documented the missing tempo events in the reproduction source and the remaining audible landmark checks.
- Added an authored tempo editor to Practice and Sync Editor. Applying changes refreshes score duration, local playback, notation and recording maps while preserving recording markers.

### Milestone 008-C.1.1-A — Recording drift investigation

- Fixed delayed appearance and disappearance of the recording cursor at synchronization coverage edges. Coverage checks and the cursor now use the same fresh recording time estimate.
- Added deterministic timing and viewport regressions for long playback, delayed player reports, repeat boundaries and auto-follow.

### Milestone 008-C.1 — Sync accuracy and score seeking

- Display authored score duration and recording duration separately. Use the expanded terminal boundary for progress and distinguish the effective duration at the selected speed.
- Add optional two-point drift correction to Quick Sync. Keep signed single-offset alignment as the default and retain separate Advanced Sync anchors.
- Seek from engraved note positions, rests and empty beats in Practice. Recording mode uses the synchronized occurrence and keeps the cursor on confirmed video time.
- Add an interactive, track-selectable tablature preview for reviewing and editing Advanced Sync marker positions.

### Milestone 008-B.2.1 — Quick Sync

- Added a signed Quick Sync offset as the default for new video associations, with fine adjustment, confirmed-time alignment, and a compact Practice menu. Existing Advanced Sync projects retain their markers and mode.
- Confirm replacement when synchronization work exists, then load the new association paused at zero offset.
- Kept search query focus after Enter, suppressed repeated submissions from holding Enter, and returned keyboard focus to the app before disposing a focused video child.

### Milestone 008-B.2

- Added a bidirectional map between expanded, tempo-aware score timing and video timestamps, with partial and full coverage and terminal anchors.
- Connected confirmed YouTube time to the Practice cursor, beat highlighting and automatic following. Out-of-range and invalid maps report their status. Structural edits flag stamped anchors for review.

### Milestone 008-B.1

- Added manual synchronization markers in Sync Editor, including exact written ticks, repeat occurrences, confirmed YouTube timestamps, fine adjustments, edit, jump and clear confirmation.
- Stored repeat-aware anchors per recording in native format 2. Older imported markers remain available for review. Synchronized playback remains scheduled for 008-B.2.

### Milestone 008-A.2

- Defaulted the embedded player to 480 × 270 CSS pixels. Added a resizable divider with double-click reset, a compact playback mode, and locally saved dimensions.
- Added pause-on-hide and an explicit Show player action that restores the same loaded video and position. Clarified playback-mode names and the Milestone 008-B synchronization boundary.
- Added one shared playback source selector for synthesized, silent, and YouTube playback. The video stays docked when switching workspaces and releases before local output resumes.
- Added bidirectional YouTube playback controls, acknowledged seek, reported speed choices, volume and mute, and a recording clock independent of the score. Recording controls work without creating synchronization markers.

### Milestone 008-A.1

- Added an optional native Windows WebView2 child player in Sync Editor using the official YouTube IFrame API. It opens on request and leaves offline projects and synthesis available without the runtime.
- Added saved YouTube association controls, playback status, runtime guidance and native disposal on workspace and project changes. Video playback has its own controls and does not use score synchronization yet.

### Milestone 007-C.3

- Added GuitarProTabs.org catalog search, published exact tuning collections and distinct file results alongside Songsterr. Arrangement-level instrument labels stay separate from track tuning evidence.
- Added a GuitarProTabs.org Import Song source for song and tab pages. A selected arrangement can enter the existing download, preview, compatibility, track-selection and alternate guitar arrangement workflow.
- Restricted provider requests to public HTTPS pages and the selected arrangement's advertised same-origin download. The normal Guitar Pro importers validate file bytes.

### Songsterr local browser metadata

- Added a bounded, explicitly selected browser metadata sidecar for local Songsterr JSON imports. The existing preview, track selection and project replacement guard handle the resulting candidate.
- Preserved inert YouTube references and supported explicit synchronization when the score confirms the song and revision. Isolated URL recognition, metadata, JSON validation, recording conversion and browser actions.
- Reviewed optional WebView2 hosting for future authorized playback and provider handoffs. Offline imports require no browser runtime or conversion service. Songsterr live score retrieval remains unavailable.

### Milestone 007-C.2

- Added Find Songs Online to Home, Library and Import Song with a shared resizable desktop window, filters, sortable results, track details and explicit source links.
- Added provider-specific page and retry controls, incremental results, stable selection across pages and revision-aware deduplication. Column settings and catalog filters are local preferences.
- Added capability-checked retrieval through the existing preview and local-import choices for catalog-only results. Songsterr remains metadata-only for online access.

### Milestone 007-C.1

- Added native catalog search infrastructure and a Songsterr adapter for the documented public metadata endpoint. Search entries carry independent import availability and keep unknown score and recording fields absent.
- Added per-track tuning, instrument, difficulty and string-count filtering, original track and revision links, provider-specific pagination, manual retry, generation-based cancellation and temporary in-memory caching.
- Added synthetic response, transport and coordinator regressions, including sample-clock and PCM comparison while a catalog operation is pending.

### Milestone 004

- Added native multitrack RustySynth and CPAL playback, an original bundled GM-compatible SoundFont, and local custom SF2 selection.
- Expanded written repeats onto a shared playback clock. Added tempo-based speed, sample-derived cursor timing, and sustained-note reconstruction on seek.
- Added independent melodic bend channels, initial articulation processing, track and master mixer controls, and audio device preferences and diagnostics.
- Kept project format 2 and added reproducible tests and measurements for offline rendering and the Windows audio endpoint.

### Milestone 005

- Added a shared playback bar for Practice, Composer, Arrange, and Mixer. It includes expanded progress and seeking, measure navigation, 25–200% speed, estimated timing and effective tempo, volume, and practice toggles.
- Added written-score A–B selection with an exclusive end, repeat-occurrence mapping, optional loop rest, and progressive speed training.
- Added synthesized metronome clicks, compound-meter subdivisions, and configurable sample-timed count-in.
- Added section navigation, local per-project preferences and bookmarks, distraction-free Practice, and a resizable, reversible fretboard driven by stored fingerings.
- Added offline timing and voice cleanup tests, local storage and shortcut tests, and opt-in practice renderer and WASAPI probes. The recorded GM bank and live preset routing remain in use.

### Milestone 003

- Added native tablature from the active project with wrapped and horizontal layouts, cached measured geometry, rhythm indicators, technique symbols, and cross-system continuations.
- Added Practice track selection, an offline notation guide, display and contrast preferences, click-to-seek, and tempo-aware silent playback with optional scroll following.
- Bundled the original format 2 Copper Switchyard demo with seven-string lead guitar, six-string rhythm guitar, and four-string bass.
- Added native geometry and transport tests, including cumulative tick rounding and a dense 54,000-note score.

### Milestone 002

- Expanded guitar and bass articulation data with note-to-note links, track spans, pitch curves, rhythmic subdivisions, and preservation of unsupported imported markings. Native format version 2 preserves these fields and continues to open version 1 projects.

- Added a validated score model, instrument and tuning presets, mixer data, pitch-preserving arrangements, recording references, and sync markers.
- Implemented the versioned .ffsong ZIP format with portable metadata, bounded archive loading, and crash-resistant saving.
- Added New Song setup, native Open and Save dialogs, Save As, keyboard shortcuts, unsaved-changes protection, and recent projects.
- Wired existing workspaces to live project data and added original test fixtures for validation and full project round trips.

### Milestone 001

- Added the native desktop shell with global actions, a status bar, and nine navigable workspaces.
- Added charcoal and light themes, a collapsible icon sidebar, and local persistence for appearance and workspace preferences.
- Added in-memory blank song creation and explicit status messages for upcoming import, open, and save features.
- Established the GUI-independent musical model with pitches, fingerings, instruments, tracks, measures, and note or rest events. Added tests for arbitrary string counts and tuning and fingering bounds.
- Documented the project specification, roadmap, and development rules.


## Milestone 004.1

- Made the FluidR3/FreePats recorded GM library the default, retained Compact GM, and added per-track library selection, local SoundFont inspection and an original instrument audition.
- Kept sustained voices in their original program during live changes and routed new attacks to the latest selection. Added offline continuity, routing, extended-range pitch and instrument comparison checks.
- Restored automatic Practice following during workspace reentry and displayed-track changes when enabled.
- Preserved application version 0.1.0 and native project format version 2.


### Milestone 006-A

- Added a local GP3, GP4, and GP5 import adapter and a compatibility report in the desktop import action.
- Added original generated fixtures for legacy byte parsing, pitch and fingering conversion, validation, and native round trips.

### Milestone 006-A.1

- Anchored slides, ties, hammer-ons and pull-offs to the measured fret glyphs, with continuation marks across wrapped systems.
- Placed slide-ins, slide-outs, bends and vibrato next to their fret numbers. Bend labels use whole-tone amounts and tooltips retain cent values.
- Added continuous horizontal following with a locally saved 25% playhead anchor, an adjustable 10–50% range, and a threshold-scrolling fallback.

### Milestone 006-A.2

- Imported supported embedded grace frets and their hammer, pull, slide or bend transitions as native notes.
- Bounded outgoing links to the next contiguous beat in the same voice, retained standalone entry and exit flags, and kept tie targets separate.
- Replaced ambiguous source-effect question marks with optional FX indicators and location-aware diagnostics.
- Added a local import inspection example and encoded regression fixtures.

### Milestone 006-A.3

- Grouped smaller grace notes with their principal fret numbers, including when a grace sounds on the other side of a barline. Grace notes remain individually clickable at their audible onsets.
- Display explicit grace bends, slides and legato transitions using a single marking per source effect. Added parenthesized cross-bar tie continuations and kept separate effects visible.
- Recovered written durations for newly imported graces, improved beaming in compound meters, and added an optional change-only tempo and meter display.
- Added importer fidelity standards, a voice filter and joined source, engraving and playback data to the local inspector, and original grace regression fixtures.
- Preserved authored grace-note velocity and increased the pitch update cadence for short ornament bends and slides. Added an offline WAV comparison with a no-grace control.

### Milestone 006-B.1

- Added GP6 GPX import through the existing native picker, with bounded BCFS and BCFZ decoding and a GPIF reference adapter.
- Preserved GPIF track and voice order, tuning, rhythmic timing, ties, supported grace notes and guitar techniques. Added diagnostics for substitutions, unsupported timing and embedded files.
- Extended the local inspector with GPIF object IDs and added original encoded GPX, tablature geometry and offline synthesis regression tests.

### Milestone 006-B.2

- Added local GP7 and GP8 ZIP imports, GPIF-based version detection and bounded archive validation. The picker identifies supported scores by content.
- Preserved modern staff and voice order, authored starting sound, supported percussion maps, concert pitch and authoritative fretted positions. Additional staves use separate native tracks.
- Added inert embedded recording and synchronization diagnostics, with warnings for unsupported automation, proprietary patches and timing approximations.
- Extended the local inspector and added original encoded GP7 and GP8 fixtures, cross-format event comparisons, native round trips and offline short-grace and extended-range PCM checks.

### Milestone 006-B.3

- Added written tuplet groups, exact cumulative rhythm conversion and tablature brackets with authored note values.
- Added explicit GPIF pickup lengths and alternate-ending playback and engraving.
- Preserved unsupported navigation and swing as written metadata. Corrected legacy bend units, retained held GPIF pre-bends and imported compatible legacy grace chords.
- Extended the import report, local inspector and encoded timing regressions. Native format 2 remains writable and format 1 remains readable.

### Milestone 006-C — MIDI import and export

- Added type 0 and 1 PPQ MIDI import with bounded strict parsing, channel-aware note pairing, normalized General MIDI instruments, tempo and meter maps, and off-grid timing diagnostics.
- Added channel performance lanes for MIDI pitch wheel, bend range, expression and sustain. Additional controller and patch data remains available for MIDI export. The native archive still writes version 2 and reads version 1.
- Added a type 1 export preview and save dialog. Export expands repeats and endings at score tempo and isolates note-specific modulation on available channels.
- Added readable pitch and rhythm for non-fretted MIDI tracks, an extended local source trace, and an independently encoded original DAW study.

### Milestone 006-C.1 — MIDI tablature and Practice tuning

- Added a bounded fingering solver for melodic MIDI and existing fretted tracks, with support for sustained and strummed notes, authored links, extended-range instruments and full capos.
- Added an instrument and tuning window in Practice with playable-position previews, saved alternatives, source restoration and a separate derived-project workflow for pitch changes.
- Added approximate MIDI rhythm and near-chord grouping for display, with exact timing available, and verified tuning changes against an original fixture and a private real-world import.

### Milestone 006-D — Unified Import Song

- Added one local import workflow with file browsing, drag and drop, metadata preview, track selection and copyable compatibility details.
- Kept imports separate from the active project until confirmation. Added a bounded background worker and retained the unsaved-project replacement guard.
- Added optional pitch-preserving MIDI guitar arrangement during preview and a source registry with disabled planned providers.

### Milestone 007-A — Online retrieval foundation

- Added explicit direct HTTPS downloads for supported Guitar Pro and MIDI files in Import Song, with progress, cancellation, track selection, and safe source attribution.
- Added bounded retrieval, public-address validation at connection time, same-origin redirects, certificate verification and controlled network regression tests.
- Kept provider and community URL retrieval unavailable. Recognized provider links offer the local file workflow.

### Milestone 007-B.1 — Offline Songsterr revision JSON

- Added a bounded native Rust interpreter for locally supplied Songsterr revision JSON and multi-track bundles, with compatibility diagnostics and no added dependencies.
- Preserved source tuning, fingering, concert pitch, cumulative rational timing, tuplets, repeats, grace ornaments and supported articulations in native projects.
- Added explicit offline conversion and inspection commands and an original synthetic regression score. Documented future provider capabilities and recording metadata limits.

### Milestone 007-B.2 — Desktop Songsterr import

- Added local Songsterr JSON browsing and drag-and-drop with preview, track selection and the existing unsaved-project guard.
- Added offline song, track and revision link recognition, normalized source metadata and recording status.
- Reviewed public catalog search, OAuth MCP and in-product export. Live score retrieval awaits a verified authorized contract.
- Recorded post-YouTube project tabs, desktop redesign, themes and accessibility testing in the roadmap.
