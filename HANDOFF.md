# FretForge handoff

Current state only. Finished milestones are in [HANDOFF_ARCHIVE.md](HANDOFF_ARCHIVE.md). Search it by milestone ID or topic instead of reading it whole.

## Current state

- Branch `ui-modernization`, HEAD `1303365552ed5039bf8d09551a3346970ff33978` (tag `ui-practice-v0.1.0`). The index is empty.
- 008-D.2-E.1 to E.3 (recording dock, Quick and Assisted Sync, integrated Advanced Sync) are implemented and unstaged. They await E.3 visual review and checkpoint approval.
- FretForge is v0.1.0. It writes native format 2 and reads format 1.
- `master` and `pre-ui-v0.1.0` stay at `e6fac80`. Other tags are `multi-project-v0.1.0` (`4c82b25`) and `ui-shell-v0.1.0` (`02a0fc2`).
- The pre-UI backup is `C:/RustProjects/FretForge_Backups/Pre-UI/FretForge-PreUI-v0.1.0.exe`.

## Latest executables

- `C:/RustProjects/fretforge/target/ui-advanced-sync/FretForge-008-D.2-E.3.exe`
- `C:/RustProjects/fretforge/target/ui-advanced-sync/FretForge-008-D.2-E.3-offline.exe` (browser disabled)

## Next step

Get approval for the E.1 to E.3 checkpoint, then start 008-D.2-E.4 with the first two open issues below. 008-D.3 (transitions and sounding-note glow) follows. See [ROADMAP.md](ROADMAP.md).

## Open issues

- **Play from A (E.4):** inconsistent in live YouTube trials during D.2. The player revised its reported duration on a freshly restored cue, so the app invalidated the active run. Separately, a warm start briefly moved past A and left the corrective seek unconfirmed. The bridge and recording timing algorithms were not changed in D.2.
- **206 ms seek landing (E.4):** one live loop restart requested 6.000 s after an 8.024 s report and confirmed 6.206 s about 274 ms later. This is a single sample.
- **Listening:** musical alignment by ear, live preset-switch crackle and loop seams are unverified. So is audible alignment of the private reproduction, including measures 22 and 255.
- **Platform:** Windows 11 (including Snap Layout hover), Snap keyboard tiling, a missing WebView2 runtime, screen readers and other display scales are unverified.
- **Recording:** native verification of restored video mute is outstanding. Stacked view leaves less score height on short windows.
- **Sessions:** hard-link path aliases are not detected as the same project.
- **Visual follow-ups from D.2-C, not confirmed resolved:** leftmost tab visibility in compact overflow, overflow tooltips covering neighbors, and singular or plural wording on Home.
- **Practice limits:** loop sustain reconstruction approximates SoundFont phase. Numeric bookmarks can point to different music after edits.

## Architecture and decisions

- `src/music` owns the written score. `src/project` validates and stores it. Playback never rewrites it.
- `src/audio` compiles and renders events. Its callback owns prebuilt resources and communicates through bounded queues and atomics.
- `src/transport.rs` maps playback time to written positions. `src/ui/audition.rs` owns device lifecycle and clock selection.
- `src/recording` owns synchronization mapping and recording practice. `src/ui/video` owns the player, dock and sync UI. Recording clocks follow confirmed player reports.
- Selecting a sync task never changes the saved synchronization mode. Loading or restoring a recording needs an explicit action.
- Mixer and GM settings save in format 2. Practice settings, dock width, device and master volume stay local.

## 008-D.2-E.3 Integrated Advanced Sync ready for visual review

The branch remains `ui-modernization` at `1303365552ed5039bf8d09551a3346970ff33978`, with E.1 and E.2 preserved. The Practice dock now includes the shared Advanced marker editor, repeat-aware positions, exact cue entry, imported-marker review and the existing seek and throttled scrub handling on the full tablature. **Recording and diagnostics** provides association management, tempo access and matched-beat tracing. Reference Synth stays in the dock. The standalone Sync Editor entry moved into Practice and the legacy workspace preference migrates on read. Selecting a task leaves the saved synchronization mode unchanged.

The recovered Windows 10 run used 125% scaling at 2020 × 1340, 1366 × 768 and 1280 × 720. It covered both themes, wrapped and horizontal layouts, marker editing, canceling removal and clear-all, project switching, paused restoration, and native save and reopen. Wrapped Alt-click landed at 5.298 s and the final wrapped scrub at 6.122 s. Ordinary Practice click-to-seek resumed at 10.013 s, which was also the confirmed paused cue retained by parking and showing the video. The saved project preserved Measure 9, Beat 1, Pass 2 at the edited 26.250 s cue. The final compact horizontal smoke confirmed Alt-click at 9.645 s. Its scrub requested 10.107 s, first acknowledged 10.051 s and settled at 10.107 s paused. These are player observations for the test recording. Musical alignment by ear remains unverified.

Recovery fixed idle WebView cleanup clearing removal and clear-all confirmations during Synth or Silent practice. Browser-disabled smoke verified reopening both saved markers, creating and confirming removal of a terminal marker, adding and removing a recording association while retaining the original markers, and starting normal score playback. Deterministic tests cover pending-seek capture protection, repeat ordering, marker IDs and round-trips, independent project edits, legacy workspace migration, following across barlines and repeat jumps, and leaving preview gestures in both layouts.

Formatting, locked check, strict Clippy, locked builds and Git whitespace checks passed on the final source. Locked tests passed 326 by default and 313 with `--offline --no-default-features`, with ten opt-ins skipped in each. Verified executables are in `C:/RustProjects/fretforge/target/ui-advanced-sync/` as `FretForge-008-D.2-E.3.exe` and `FretForge-008-D.2-E.3-offline.exe`. The [review ZIP](C:/RustProjects/FretForge_UI_Design/Progress/008-D.2-E.3/FretForge-008-D.2-E.3-Screenshots.zip) contains eight original native PNGs and is 2,874,738 bytes. The captures predate the offline confirmation fix and exercise the unaffected loaded and parked player paths.

Compact layouts keep the controls independently scrollable. **Park video to edit** gives the marker editor more space. Windows 11 and human listening remain outside this smoke test. **Play from A** and the prior 206 ms seek discrepancy remain assigned to E.4. FretForge remains v0.1.0 with native format 2 writing and format 1 reading. The index is empty and `master`, the existing tags and the pre-UI backup are unchanged. Await E.3 visual review.
