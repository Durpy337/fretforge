# FretForge handoff

Current state only. The user's permanent project rules are in [RULES.md](RULES.md). Finished milestones are in [HANDOFF_ARCHIVE.md](HANDOFF_ARCHIVE.md). Search it by milestone ID or topic instead of reading it whole.

## Current state

- Branch `ui-modernization`, HEAD `664c81f882108b7567f44dbe5ea3ef7cb28e8a71` (tag `ui-loop-v0.1.0`, the approved E.4 checkpoint). Nothing has been pushed. The index is empty.
- 008-D.3-A (tint fix, sounding-note glow and note details), 008-D.3-B (loop count-in, practice menus and sliders) and 008-D.3-B2 (the remaining six menus) are implemented and unstaged. They await visual review and commit approval.
- FretForge is v0.1.0. It writes native format 2 and reads format 1.
- `master` and `pre-ui-v0.1.0` stay at `e6fac80`. Other tags are `multi-project-v0.1.0` (`4c82b25`), `ui-shell-v0.1.0` (`02a0fc2`), `ui-practice-v0.1.0` (`1303365`) and `ui-recording-v0.1.0` (`5764b33`).
- The pre-UI backup is `C:/RustProjects/FretForge_Backups/Pre-UI/FretForge-PreUI-v0.1.0.exe`.

## Latest executables

- `C:/RustProjects/fretforge/target/ui-menus/FretForge-008-D.3-menus.exe`
- `C:/RustProjects/fretforge/target/ui-menus/FretForge-008-D.3-menus-offline.exe` (browser disabled)

## Next step

1. The user reviews D.3-A, D.3-B and D.3-B2 and approves a local commit.
2. The user picks sync tool layouts: S1 Quick (A or B), S2 Assisted (A or B), S3 Advanced (A or B), S4 shared parts. Do not redesign them before the choice.
3. The user reviews the 008-D.3-D proposal: frame pacing first, then five themes (Violet, Ocean, Emerald, Sunset, Rose), custom primary color, gradient strength, hover effects and a splash screen. Do not build it before approval.

Drawings and the interactive preview are in `C:/RustProjects/FretForge_UI_Design/Progress/008-D.3-B2`. A semi-stripped Android version is planned after all major milestones, so effects must stay cheap.

RULES.md still gives 100 ms for the glow fade. The user has since asked for an instant flash and a slow fade (400 ms). RULES.md is the user's file, so ask before editing it.

Ideas set aside from E.4: a loop pre-roll before A, an optional pause, seek and play restart for each pass, and a landing-offset readout in diagnostics.

## Open issues

- **Loop boundary at the end of a video:** YouTube alternates its reported length by up to 1 s. A loop whose B falls inside that range can stop with a message asking to move B earlier.
- **Listening:** musical alignment by ear, live preset-switch crackle and loop seams are unverified. So is audible alignment of the private reproduction, including measures 22 and 255.
- **Platform:** Windows 11 (including Snap Layout hover), Snap keyboard tiling, a missing WebView2 runtime, screen readers and other display scales are unverified.
- **Recording:** native verification of restored video mute is outstanding. Stacked view leaves less score height on short windows.
- **Sessions:** hard-link path aliases are not detected as the same project.
- **Visual follow-ups from D.2-C, not confirmed resolved:** leftmost tab visibility in compact overflow, overflow tooltips covering neighbors, and singular or plural wording on Home.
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

## 008-D.3-A Sounding-note glow and note details ready for visual review

Covers steps 1 to 3 of the approved 008-D.3 summary. Step 4 (transitions) has not started.

- **Tint fix:** only the active measure's fret numbers get the current-measure background. Previously every measure in the active row did.
- **Glow:** `src/ui/tab/glow.rs` finds sounding notes from the playback position in Synth, Silent and YouTube. Each note uses its authored length and fades for 400 ms of real time after release, with no fade in. Seek, loop wrap, repeat jump, stop, pause, count-in, loop rest and project switch leave nothing lit. Reduced motion removes the fade. It does not affect playback timing.
- **Note details:** the hover text adds measure and beat, and names the note value. Lengths with no exact value keep their ticks. MIDI estimates are marked with ≈.
- **Placement fix:** note, marking and measure hover text opened at the bottom of the window over the Play button. It now opens at the pointer.

Known behavior: a tied note passes its glow to the continuation glyph. Let ring and instrument decay do not extend the glow. Notes on muted tracks still glow.

Formatting, locked check, strict Clippy and locked builds passed for both configurations. Locked tests passed 336 by default and 322 with `--offline --no-default-features`, with ten opt-ins skipped in each. Reverting the tint fix makes its new test fail. Live checks on Windows 10 at 125% covered all three sources, dark wrapped and light horizontal layouts, 1280 x 720, 1366 x 768 and 2020 x 1340, count-in, reduced motion and the offline build. Glow against audible sound was not judged by ear. Screenshots are in `C:/RustProjects/FretForge_UI_Design/Progress/008-D.3-A`.

## 008-D.3-B Loop count-in, practice menus and sliders ready for visual review

- **Loop end:** YouTube only reacted to reports about 250 ms apart while the playhead kept moving, so it ran past B. The runner now acts on the estimated position and the playhead is clamped at B. Synth and Silent already wrapped on time, and their visual cursor offset is now clamped too.
- **Loop count-in:** at B the playhead returns to A and waits, then counts in. Off, 1, 2 or 4 measures, on at 1 by default, in both the Metronome and Loop menus. YouTube and Silent count visually. Saved `count_loop` settings migrate.
- **Menus and sliders:** shared pieces are in `src/ui/design/controls.rs` and `slider.rs`.

Formatting, locked check, strict Clippy and locked builds passed for both configurations. Locked tests passed 340 by default and 326 with `--offline --no-default-features`, with ten opt-ins skipped in each. Live on Windows 10 at 125%: YouTube counted in on 6 of 6 passes, paused 5 to 15 ms past B, and never drew the playhead in the next measure. The three menus were checked in both themes and layouts, all three sources and all three window sizes. On short windows their last group is reached by scrolling. Not tested: Windows 11, other scales and clicks by ear. YouTube briefly shows Seeking or Buffering between passes.

## 008-D.3-B2 Remaining menus ready for visual review

Built from the chosen layouts 1B, 2A, 3A, 4A, 5A and 6A with every control kept. Checks passed as above, with 340 default and 326 offline tests. All six menus were captured live in dark at 2020 x 1340 and 1280 x 720 and in light at 2020 x 1340. Playback menus now stay open until a click outside.

## Render time baseline

Optimized build, 2020 x 1340, 144 Hz, desktop processor and graphics card. Idle draws no frames. Playback takes 1.3 to 1.7 ms of CPU per frame (p95 about 2.2). A test with 4 full-window gradients, 70 button gradients and 3 glows added about 0.1 ms. Playback still uses about 110% of one core because frames requested at full speed wait actively for the display. Requesting them slightly slower gave about 122 fps at 28%, or 60 fps at 11 to 20%. egui subtracts one 60 Hz frame from `request_repaint_after`, so delays up to 16 ms have no effect. Integrated graphics and phones are unmeasured.
