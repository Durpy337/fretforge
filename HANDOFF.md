# FretForge handoff

Current state only. The user's permanent project rules are in [RULES.md](RULES.md). Finished milestones are in [HANDOFF_ARCHIVE.md](HANDOFF_ARCHIVE.md). Search it by milestone ID or topic instead of reading it whole.

## Current state

- Branch `ui-modernization`. The latest local commit holds the Graphite Capsule fret numbers and the thinner, longer Edge Sweep. `5d0de92` before it holds 008-D.3-C (sync tools) and 008-D.3-D (themes, effects, startup logo), and `ec96ddb` holds 008-D.3-A, B and B2. All are untagged and nothing has been pushed.
- FretForge is v0.1.0. It writes native format 2 and reads format 1.
- `master` and `pre-ui-v0.1.0` stay at `e6fac80`. Other tags are `multi-project-v0.1.0` (`4c82b25`), `ui-shell-v0.1.0` (`02a0fc2`), `ui-practice-v0.1.0` (`1303365`) and `ui-recording-v0.1.0` (`5764b33`).
- The pre-UI backup is `C:/RustProjects/FretForge_Backups/Pre-UI/FretForge-PreUI-v0.1.0.exe`.

## Latest executables

- `C:/RustProjects/fretforge/target/ui-menus/FretForge-008-D.3-capsules.exe`
- `C:/RustProjects/fretforge/target/ui-menus/FretForge-008-D.3-capsules-offline.exe` (browser disabled)

## Next step

Noted by the user on 2026-12-27 and not started. Do these in order, after a summary and approval.

1. **Edge Sweep scope:** keep it only for icon buttons and buttons with backgrounds. Remove it from other buttons, including the FretForge logo.
2. **Outlines:** give filled buttons that have no outline, such as the Home row in the expanded sidebar, a 1 px outline like **Set A** in the loop menu (neutral border). On hover they should look like **Set B** (accent border). Provide side-by-side screenshots of the options so the user can compare and choose.
3. **Guitar sound (after 1 and 2):** redesign the synth for a more realistic guitar while keeping desktop processing light. Research whether https://freepats.zenvoid.org/ElectricGuitar/clean-electric-guitar.html is feasible, including its license, size and format. Consider a built-in amp for an overdriven tone, and a clean tone that sounds like an acoustic guitar.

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

## 008-D.3-C and 008-D.3-D committed locally

- **Sync tools (C):** layouts S1B, S2A, S3A and S4 with every control kept. The S4 drawing showed 1 ms nudges that the app does not have, so they were not added.
- **Themes (D):** `src/ui/design/look.rs`, saved in preferences. Older files load as Violet with soft gradients. Emerald and other green colors sit close to playback green.
- **Effects (D):** `src/ui/design/surface.rs`. Edge Sweep is the chosen hover effect.
- **Startup logo (D):** `src/ui/splash.rs` and `splash/windows.rs`. It sets per-monitor DPI awareness before winit does, because creating a window first would leave the main window blurry. It reads the saved theme from eframe's storage file, which is why `ron` is now a direct dependency (the version eframe already used).
- **Frame pacing (D):** `src/ui/pace.rs` measures the display interval, then sleeps through most of the wait. The user asked to skip render-time measurements in this step, so its effect is unmeasured.

Formatting, locked check, strict Clippy and locked builds passed for both configurations. Locked tests passed 353 by default and 339 with `--offline --no-default-features`, with ten opt-ins skipped in each. Live on Windows 10 at 125%: all five themes, custom color and reset, bold and off gradients, light and dark, wrapped and horizontal, 1280 x 720 and 2020 x 1340, the logo in two themes and with reduced motion, Edge Sweep on buttons, icons and swatches, and Assisted Sync from selection through preview, apply and undo with a loaded video. Not tested live: 1366 x 768, reduced motion for Edge Sweep, the offline build beyond startup, Windows 11, other scales and a second display. Screenshots are in `C:/RustProjects/FretForge_UI_Design/Progress/008-D.3-C` and `008-D.3-D`.

## Render time baseline before 008-D.3-D

Optimized build, 2020 x 1340, 144 Hz, desktop processor and graphics card. Idle draws no frames. Playback takes 1.3 to 1.7 ms of CPU per frame (p95 about 2.2). A test with 4 full-window gradients, 70 button gradients and 3 glows added about 0.1 ms. Playback still uses about 110% of one core because frames requested at full speed wait actively for the display. Requesting them slightly slower gave about 122 fps at 28%, or 60 fps at 11 to 20%. egui subtracts one 60 Hz frame from `request_repaint_after`, so delays up to 16 ms have no effect. Integrated graphics and phones are unmeasured.
