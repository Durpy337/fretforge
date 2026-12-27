# FretForge handoff

Current state only. The user's permanent project rules are in [RULES.md](RULES.md). Finished milestones are in [HANDOFF_ARCHIVE.md](HANDOFF_ARCHIVE.md). Search it by milestone ID or topic instead of reading it whole.

## Current state

- Branch `ui-modernization`, HEAD `5764b33b176ce2454388429f66e75f1f49bfa437` (tag `ui-recording-v0.1.0`, the approved E.1 to E.3 checkpoint). The index is empty.
- 008-D.2-E.4 (reliable YouTube looping) is implemented and unstaged. It awaits review and commit approval.
- FretForge is v0.1.0. It writes native format 2 and reads format 1.
- `master` and `pre-ui-v0.1.0` stay at `e6fac80`. Other tags are `multi-project-v0.1.0` (`4c82b25`), `ui-shell-v0.1.0` (`02a0fc2`) and `ui-practice-v0.1.0` (`1303365`).
- The pre-UI backup is `C:/RustProjects/FretForge_Backups/Pre-UI/FretForge-PreUI-v0.1.0.exe`.

## Latest executables

- `C:/RustProjects/fretforge/target/ui-loop-reliability/FretForge-008-D.2-E.4.exe`
- `C:/RustProjects/fretforge/target/ui-loop-reliability/FretForge-008-D.2-E.4-offline.exe` (browser disabled)

## Next step

Review and commit E.4. Then give the user a summary review of 008-D.3 (transitions and sounding-note glow) and wait for approval before starting it. See [ROADMAP.md](ROADMAP.md).

Ideas set aside from E.4: a loop pre-roll before A, an optional pause, seek and play restart for each pass, and a landing-offset readout in diagnostics.

## Open issues

- **Loop boundary at the end of a video:** YouTube alternates its reported length by up to 1 s. A loop whose B falls inside that range can stop with a message asking to move B earlier.
- **Green tint on the wrong fret numbers:** `paint.rs` passes the active beat to every measure in the active row, so all fret numbers in that row get the current-measure background. It predates the UI work. Proposed as the first step of 008-D.3.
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
- The metronome and count-in menu has one layout for Synth, Silent and YouTube. Unsupported controls stay visible but disabled. YouTube keeps its own count-in length and after-seeking setting.
- Mixer and GM settings save in format 2. Practice settings, dock width, device and master volume stay local.

## 008-D.2-E.4 Reliable YouTube looping ready for review

**Play from A** had two causes of failure. YouTube revises its reported duration when a fresh cue starts playing (601.000 to 600.061 s in the test video), and any change discarded the active loop. The loop now continues while its mapped A and B are unchanged. Separately, when the player was already at A, the runner skipped the seek without clearing it. The first Playing report then triggered a needless seek that waited for a paused landing. The runner now clears it before Play. Neither cause was in the bridge, which is unchanged.

Unexpected stops now name their cause. **Retry** appears in the loop panel and **Retry loop from A** in the playback status menu. Both restart only on a click, with the usual count-in. There are still no automatic retries.

The same live script ran on both builds on Windows 10 at 125%. E.3 completed 0 of 6 loops from a cold start and 0 of 3 from a cue at A. E.4 completed every requested loop from cold, playing, paused, cued, 60 ms past A and restored starts, and with count-in, trainer and Retry. One 0.25x run was cut short by the script's own timeout and passed 4 of 4 when repeated. No seek in the E.4 runs went unconfirmed.

The 206 ms observation is not a seek landing error. In all 99 measured restarts YouTube reported exactly A while buffering. The first Playing report came about 280 ms after the request and its offset scaled with speed: median 26 ms at 0.25x, 76 ms at 0.5x, 203 ms at 1x (69 samples, 185 to 219 ms) and 238 ms at 1.25x. No timing constants changed. These are player reports for one video, not audio measurements.

After review, the metronome and count-in menu was made consistent across Synth, Silent and YouTube. YouTube previously had a shorter menu. The **Practice synchronization** entry added to the playback source menu in E.3 was removed at the user's request. It opened the same dock as the toolbar's **Sync** button and did nothing visible when the dock was open.

Formatting, locked check, strict Clippy for both builds, locked builds and whitespace checks passed. Locked tests passed 330 by default and 316 with `--offline --no-default-features`, with ten opt-ins skipped in each. The final build repeated the six main live scenarios at 6 of 6 each, and passed 10 of 10 at 1.5x and 2x. A loop too short for 2x and a sync marker past the end of the video both produced a clear message. The stop during playback when YouTube shortens its reported length is covered by unit tests only.

The three count-in menus, loop panel and source menu were checked at 1280 x 720, 1366 x 768 and 2020 x 1340, in dark and light themes and wrapped and horizontal layouts, on both builds at 125% scaling. The loop panel scrolls on the two smaller sizes. 100% scaling was not tested. Screenshots are in `C:/RustProjects/FretForge_UI_Design/Progress/008-D.2-E.4`. Scripts, traces and `landings.txt` are in the ignored `target/ui-loop-reliability/`.
