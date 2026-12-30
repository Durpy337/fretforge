# FretForge handoff

Current state only. The user's permanent project rules are in [RULES.md](RULES.md). Finished milestones are in [HANDOFF_ARCHIVE.md](HANDOFF_ARCHIVE.md). Search it by milestone ID or topic instead of reading it whole.

## Current state

- Work happens on `develop` (renamed from `ui-modernization` on 2026-12-29), the default branch. `main` holds solid releases and only changes when the user approves one.
- `README.md` is the GitHub page. Its screenshots are in `docs/images` and show only the demo song and original studies. It lists finished and planned features, so update it when either changes.
- FretForge 0.1.0 was released on 2026-12-29 (`v0.1.0`). 0.2.0 was released on 2026-12-30 (`v0.2.0`). `develop` is v0.3.0. It writes native format 2 and reads format 1.
- `master` and `pre-ui-v0.1.0` stay at `e6fac80`. Other tags are `multi-project-v0.1.0` (`4c82b25`), `ui-shell-v0.1.0` (`02a0fc2`), `ui-practice-v0.1.0` (`1303365`) and `ui-recording-v0.1.0` (`5764b33`).
- The pre-UI backup is `C:/RustProjects/FretForge_Backups/Pre-UI/FretForge-PreUI-v0.1.0.exe`.

## Latest executables

- `C:/RustProjects/fretforge/target/ui-menus/FretForge-0.2.0-K.exe` (optimized)
- `C:/RustProjects/fretforge/target/ui-menus/FretForge-0.2.0-K-offline.exe` (optimized, browser disabled)

## Next step

**0.2.0, committed and pushed to `develop` (2026-12-29):** tempo for only some measures, the BPM button in Composer, the YouTube player beside the score in Composer, the keyboard returning from the player, the horizontal scroll bar above the fretboard label (`Viewport::foot`), and note names on the fretboards (`Turn::names`).

**Also on `develop` (2026-12-30):** a YouTube link field in the source menu, **Change video** there and on the video panel, remove buttons in the tempo editor, a fix for its growing window, 100 MiB Guitar Pro scores.

**Milestones 010-A, 010-B and 010-C (piano roll, layout A)** are built, tested, committed and pushed. [COMPOSER.md](COMPOSER.md) holds the design, the code map and the rules for connected data.

- **Code:** `src/edit` holds every editing rule and the undo history, without GUI code. `src/ui/tab/composer.rs` and its folder draw the page.
- **Behavior to know:** the first length change in a measure with gaps fills those gaps with rests. On a grace note, a bend label and a hammer-on label can touch.

**010-E is complete and pushed.** Details are in the archive and [COMPOSER.md](COMPOSER.md). Mutopia is skipped. Do not offer it again. RULES.md section 13 still mentions the Songsterr JSON importer. Only the user changes that file.

**Automatic synchronization (built and pushed 2026-12-30):** engine `src/recording/align`, sync points `src/recording/suggestion.rs`, Windows sound `src/ui/video/capture.rs`, tab `src/ui/video/automatic.rs`. The design is in [VIDEO_ENGINE.md](VIDEO_ENGINE.md), results and limits in [ROADMAP.md](ROADMAP.md). A full live run matched the copy the user approved. Seven real songs match. `align/steady.rs` keeps click recordings even. A real advertisement and other computers are untested.

**License (approved 2026-12-29):** GPL 3 or later, in `LICENSE`. `licenses/build_notices.py` writes `THIRD_PARTY_NOTICES.txt`. Run it after changing a dependency; the nightly build fails if the file is out of date.

**This repository is public since 2026-12-29.** Use the no-reply address set in this checkout, and keep personal details, song names and hardware out of the files.

**Making a release (needs the user's go-ahead each time):** write `docs/releases/<version>.md`, date the version in CHANGELOG.md, fast-forward `main` to `develop`, run [release.yml](.github/workflows/release.yml) on `main`, check both zips on the draft, publish it, then raise the version on `develop`.

**Release setup (approved 2026-12-29):** steps 1 and 2 are built: branches, the .exe icon and version details (`build.rs`, `assets/icon`), and nightly builds ([nightly.yml](.github/workflows/nightly.yml)). The build puts one zip on the `nightly` release and moves the `nightly` tag. A nightly build shows its date and commit in About. Step 3, release 0.1.0, was approved the same day. The plan is in [ROADMAP.md](ROADMAP.md).

**Improv Mode** is a later idea from the user (2026-12-27): highlight notes on the fretboard that fit the chords of a YouTube video. It is in [ROADMAP.md](ROADMAP.md). Research the chord source and present a summary first.

009 and 008-D.4 are finished and in the archive.

008-D.3-E (guitar sound) is in the archive. The user has not yet given listening notes. Nylon is liked and FluidR3 steel is "too robotic", so a better steel recording could be looked for later.

A semi-stripped Android version is planned after all major milestones, so effects must stay cheap.

RULES.md still gives 100 ms for the glow fade. The user has since asked for an instant flash and a slow fade (400 ms). RULES.md is the user's file, so ask before editing it.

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
