# FretForge handoff

Current state only. The user's permanent project rules are in [RULES.md](RULES.md). Finished milestones are in [HANDOFF_ARCHIVE.md](HANDOFF_ARCHIVE.md). Search it by milestone ID or topic instead of reading it whole.

## Current state

- Branch `ui-modernization`. The latest local commit removes the glint from the window buttons. `6d59a1e` before it holds 008-D.3-E (guitar sound). `9df7d8b` before it holds the Edge Sweep scope and button outlines, `ba83d8d` holds the Graphite Capsule fret numbers and the thinner, longer Edge Sweep, `5d0de92` holds 008-D.3-C (sync tools) and 008-D.3-D (themes, effects, startup logo), and `ec96ddb` holds 008-D.3-A, B and B2. All are untagged and nothing has been pushed.
- FretForge is v0.1.0. It writes native format 2 and reads format 1.
- `master` and `pre-ui-v0.1.0` stay at `e6fac80`. Other tags are `multi-project-v0.1.0` (`4c82b25`), `ui-shell-v0.1.0` (`02a0fc2`), `ui-practice-v0.1.0` (`1303365`) and `ui-recording-v0.1.0` (`5764b33`).
- The pre-UI backup is `C:/RustProjects/FretForge_Backups/Pre-UI/FretForge-PreUI-v0.1.0.exe`.

## Latest executables

- `C:/RustProjects/fretforge/target/ui-menus/FretForge-008-D.3-window-buttons.exe`
- `C:/RustProjects/fretforge/target/ui-menus/FretForge-008-D.3-guitar-offline.exe` (browser disabled)

## Next step

The minimize, maximize and close buttons no longer have the Edge Sweep glint, at the user's request. This is in the latest local commit.

**008-D.3-E guitar sound** is implemented and committed locally in `6d59a1e`, approved by the user. Nothing is pushed. Ask the user which milestone comes next and give a summary review before starting it.

- **Recording:** FreePats FSBS Direct (CC0), in `assets/libraries/fretforge-raw-guitar.sf2`, built by `examples/build_guitar_bank.py`. The recorded GM bank lost programs 27 to 30. Both total 23 MiB more than before.
- **Engine:** `src/audio/amp.rs` holds the amp. `Electric` in `synth.rs` plays the raw guitar for programs 27 to 30 of the Recorded library only. Compact and custom SoundFonts behave as before. A new tone starts with the next note, so ringing notes do not change.
- **Palm mutes:** the user picked B (Chug) for clean, overdrive and distortion, and C (Heavy) for distortion on a seven-string. The rule is seven or more strings with distortion. `ScheduledNote::mute` carries the full length. Other instruments keep the short, soft imitation.
- **Sound choice:** `Instrument::sound` holds the user's pick and `preset` stays what the song says. `Settings::sound` decides what plays. Automatic turns steel (25) into nylon (24) and jazz (26) into clean (27), only in the Recorded library.
- **User's taste:** nylon is liked, FluidR3 steel is "too robotic". A better steel recording could be looked for later.
- **Checked:** formatting, locked check, strict Clippy, builds, and tests (359 default, 345 offline, ten opt-ins skipped in each). Optimized 45-second renders of two songs took 2 to 3% of one core at 48 kHz with 256-frame blocks (0.9 to 1.8% before), with no limiting or dropped notes. Mixer and Settings were driven live on Windows 10. The user has not yet given listening notes on the in-app sound. The open Advanced section in Settings was checked by its control list, not by screenshot.

Also outstanding: measure render times again against the baseline below. The user postponed this.

A semi-stripped Android version is planned after all major milestones, so effects must stay cheap.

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

## Render time baseline before 008-D.3-D

Optimized build, 2020 x 1340, 144 Hz, desktop processor and graphics card. Idle draws no frames. Playback takes 1.3 to 1.7 ms of CPU per frame (p95 about 2.2). A test with 4 full-window gradients, 70 button gradients and 3 glows added about 0.1 ms. Playback still uses about 110% of one core because frames requested at full speed wait actively for the display. Requesting them slightly slower gave about 122 fps at 28%, or 60 fps at 11 to 20%. egui subtracts one 60 Hz frame from `request_repaint_after`, so delays up to 16 ms have no effect. Integrated graphics and phones are unmeasured.
