# FretForge handoff

Current state only. The user's permanent project rules are in [RULES.md](RULES.md). Finished milestones are in [HANDOFF_ARCHIVE.md](HANDOFF_ARCHIVE.md). Search it by milestone ID or topic instead of reading it whole.

## Current state

- Branch `ui-modernization`. The latest pushed commit adds the piano roll follow-ups. `c9f034f` before it completes 010-C (piano roll). `133ae58` before it completes 010-A and 010-B (Composer). `a46f7b2` before it completes 009. `f04c282` before it completes 008-D.4. `6d59a1e` holds 008-D.3-E (guitar sound). `9df7d8b` before it holds the Edge Sweep scope and button outlines, `ba83d8d` holds the Graphite Capsule fret numbers and the thinner, longer Edge Sweep, `5d0de92` holds 008-D.3-C (sync tools) and 008-D.3-D (themes, effects, startup logo), and `ec96ddb` holds 008-D.3-A, B and B2. All are untagged. The private GitHub repository `Durpy337/fretforge` (remote `origin`) is the backup. From 2026-12-27 the user wants approved commits pushed there too.
- `README.md` is the GitHub page. It lists finished and planned features, so update it when either changes.
- FretForge is v0.1.0. It writes native format 2 and reads format 1.
- `master` and `pre-ui-v0.1.0` stay at `e6fac80`. Other tags are `multi-project-v0.1.0` (`4c82b25`), `ui-shell-v0.1.0` (`02a0fc2`), `ui-practice-v0.1.0` (`1303365`) and `ui-recording-v0.1.0` (`5764b33`).
- The pre-UI backup is `C:/RustProjects/FretForge_Backups/Pre-UI/FretForge-PreUI-v0.1.0.exe`.

## Latest executables

- `C:/RustProjects/fretforge/target/ui-menus/FretForge-010-C3.exe` (optimized)
- `C:/RustProjects/fretforge/target/ui-menus/FretForge-010-C3-offline.exe` (optimized, browser disabled)

## Next step

**Milestones 010-A, 010-B and 010-C (piano roll, layout A)** are built, tested, committed and pushed. [COMPOSER.md](COMPOSER.md) holds the design, the code map and the rules for connected data.

- **Code:** `src/edit` holds every editing rule and the undo history, without GUI code. `src/ui/tab/composer.rs` and its folder draw the page.
- **Checks:** formatting, locked check, strict Clippy (debug and release) and tests passed, with and without default features (432 and 418 tests, 12 opt-ins skipped in each). Two tests make thousands of random edits, one of them on the piano roll with written and recorded parts, check that other notes stay as they were, and undo them all.
- **Tried live on Windows 10 at 125%:** all of 010-A's main actions, the techniques row and its menus, grace notes, both boxes opened from the score, the warning before notes are removed, opening the Tempo editor, both themes and a 1000 x 560 window with the folded button.
- **Piano roll, tried live:** both themes, 1400 x 860 and 1000 x 560, writing by click, the grid menu, the fretboard, the refusal message, the playhead, right-click delete and the gray area.
- **Piano roll, not tried live:** middle-button panning, hearing dragged notes, Ctrl and Alt keys, the wide switch label and an imported MIDI guitar part. Automated tests cover the edits behind them.
- **User feedback (2026-12-28):** dragging and loudness work. Requested since: dragged notes are heard at each new pitch, middle-button panning, right-click to delete a measure or a note, tips that are not squeezed, new notes keep the last resized length (option in the Grid menu), and a gray area past the end of the song whose notes do not count (`Track::spare`). All are built and pushed.
- **Piano roll speed:** with 6,400 notes one edit takes about 6 ms, and changing all of them 0.2 to 0.5 s (optimized).
- **Not tried live:** written notes and techniques by ear, dragging a selection, Ctrl and Alt shortcuts and typing in the tempo box (automated tests cover shortcuts and typing), and deleting a synced measure.
- **Behavior to know:** the first length change in a measure with gaps fills those gaps with rests. On a grace note, a bend label and a hammer-on label can touch.

Next: **010-C2**, approved 2026-12-28 in three steps, with a test app after each. Step 1: duplicate (`Ctrl+B`), sweep erase, slice, glue, paint, quick legato. Step 2: ghost notes and scale highlighting. Step 3: chord stamps. Strum and humanize were declined. After it, present a summary of 010-D (standard notation) before any work on it.

**Improv Mode** is a later idea from the user (2026-12-27): highlight notes on the fretboard that fit the chords of a YouTube video. It is in [ROADMAP.md](ROADMAP.md). Research the chord source and present a summary first.

009 (smarter fingerings) is finished and in the archive.

008-D.4 (usability, accessibility and speed) is finished and in the archive.

008-D.3-E (guitar sound) is in the archive. The user has not yet given listening notes. Nylon is liked and FluidR3 steel is "too robotic", so a better steel recording could be looked for later.

A semi-stripped Android version is planned after all major milestones, so effects must stay cheap.

RULES.md still gives 100 ms for the glow fade. The user has since asked for an instant flash and a slow fade (400 ms). RULES.md is the user's file, so ask before editing it.

Ideas set aside from E.4: a loop pre-roll before A, an optional pause, seek and play restart for each pass, and a landing-offset readout in diagnostics.

## Open issues

- **Loop boundary at the end of a video:** YouTube alternates its reported length by up to 1 s. A loop whose B falls inside that range can stop with a message asking to move B earlier.
- **Listening:** musical alignment by ear, live preset-switch crackle and loop seams are unverified. So is audible alignment of the private reproduction, including measures 22 and 255.
- **Platform:** Windows 11 (including Snap Layout hover), Snap keyboard tiling, a missing WebView2 runtime, screen readers and other display scales are unverified.
- **Recording:** native verification of restored video mute is outstanding. Stacked view leaves less score height on short windows.
- **Sessions:** hard-link path aliases are not detected as the same project.
- **Practice limits:** loop sustain reconstruction approximates SoundFont phase. Numeric bookmarks can point to different music after edits.

## Working agreements with the user

- Never remove a feature or add a new one without explicit permission. List anything to be added, moved or removed in the milestone summary.
- Give a summary review of each milestone and get approval before starting it.
- The user wants a simple application. Some features were removed or merged on purpose. Do not restore these without a request: the separate Advanced Sync preview (track, layout, zoom), the Quick Sync score and recording lengths, the exact Quick Sync drift figures, and the Synth trainer's overall repetition count.
- This file carries decisions, open issues and next steps through conversation compression. Record anything of lasting value here.

## Architecture and decisions

- `src/music` owns the written score. `src/project` validates and stores it. Playback never rewrites it.
- `src/audio` compiles and renders events. Its callback owns prebuilt resources and communicates through bounded queues and atomics.
- `src/transport.rs` maps playback time to written positions. `src/ui/audition.rs` owns device lifecycle and clock selection.
- `src/recording` owns synchronization mapping and recording practice. `src/ui/video` owns the player, dock and sync UI. Recording clocks follow confirmed player reports.
- Selecting a sync task never changes the saved synchronization mode. Loading or restoring a recording needs an explicit action.
- The metronome and count-in menu has one layout for Synth, Silent and YouTube. Unsupported controls stay visible but disabled. YouTube keeps its own count-in length and after-seeking setting. The count-in before each loop repeat is one shared setting (`Options::loop_measures`).
- Strings are numbered from the thinnest, so the lowest string has the highest number.
- Mixer and GM settings save in format 2. Practice settings, dock width, device and master volume stay local.

## Render time baseline before 008-D.3-D

Optimized build, 2020 x 1340, 144 Hz, desktop processor and graphics card. Idle draws no frames. Playback takes 1.3 to 1.7 ms of CPU per frame (p95 about 2.2). A test with 4 full-window gradients, 70 button gradients and 3 glows added about 0.1 ms. Playback still uses about 110% of one core because frames requested at full speed wait actively for the display. Requesting them slightly slower gave about 122 fps at 28%, or 60 fps at 11 to 20%. egui subtracts one 60 Hz frame from `request_repaint_after`, so delays up to 16 ms have no effect. Integrated graphics and phones are unmeasured.

## Speed measured for 008-D.4 (2026-12-27)

Same computer, window size and optimized settings, on commit `c591fb3` with the export fix. Scripts and the instrumented source copy are in `target/ui-perf` (`perf.ps1`).

- **Drawing:** demo wrapped 1.2 to 1.7 ms median (p95 about 2.2), horizontal 0.9 to 1.1 ms, steady 144 fps with 0 to 3 late frames in 12 s. A generated 7,200-note song takes 3.4 to 3.7 ms wrapped and 1.0 ms horizontal.
- **Processor, share of one core:** idle under 1% with no frames drawn. Demo playback ranged from 42 to 99% with screen reader support on and pacing active, against 80 to 104% with pacing off. The large song took 108 to 112% wrapped and 50% horizontal. In eight logged wrapped runs `margin` reached 2.5 to 4 ms and the median sleep was 0 to 1.5 ms.
- **After the pacing fix:** in 3 alternating 25 s runs per view, demo playback averaged 67% wrapped and 54% horizontal, against 69% and 74% before. Late frames were unchanged at 10 in total. Single runs vary from 30 to 100%, so read these as rough averages.
- **Startup:** first frame begins about 0.34 s after launch and the window settles by about 0.5 s (nine warm starts). The first start after building took 2.2 s. A start after a reboot is unmeasured.
- **Memory (private / working set):** Home 99 / 78 MB, one song 216 / 302, five 223 / 309, ten 224 / 311. Five checks during about 80 s of repeated playback of the large song stayed at 231 to 234 MB private.
- Unmeasured: slower computers, integrated graphics, 60 Hz displays, YouTube playback and long sessions.
