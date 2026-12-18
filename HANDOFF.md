# FretForge handoff

## Milestone 006-C completed

Development started from clean master at 5bc5922. The baseline locked test suite passed all 99 default tests. Stage A added midly 0.5.3 (Unlicense), bounded type 0/1 PPQ decoding, source track/channel diagnostics and cumulative 480 PPQ conversion. Type 2, SMPTE, and non-default ports fail with a compatibility error. Note gates are retained across native ties, with optional channel automation for wheel, RPN 0, expression and sustain. Patch changes and other non-synthesized channel data are available for export. No format bump or migration was needed.

Stage B added type 1 export from the expanded native playback plan, keeping note gates independent of sustain. The exporter writes score-tempo conductor and instrument tracks, samples independent guitar effects on isolated melodic channels, and rejects unsupported allocations and conflicting automation rather than corrupting voicing. Targeted tests compared Quarter Deck's edited native events after export and reimport and verified repeated GPX performance and bend conversion. Guitar Pro remains supported through GP8.

Stage C added the MIDI picker filter, compatibility report, pitch and rhythm view for non-fretted instruments, and an Export MIDI preview with a no-clobber save dialog. Native automated UI smoke on Windows imported the independently encoded CC0 Quarter Deck study, exported it, verified the input hash and unsaved state, then exercised view layout, speed, loop, trainer, workspace and mixer, metronome, count-in, percussion pitches, and native save and reopen. The isolated UI harness ran the application UI with temporary preferences. FL Studio 2026 opened a FretForge MIDI export and displayed the three parts and the Dock/Bridge markers. FL Studio-to-FretForge export-back has not been verified. No human listening was performed. Local outputs are in target/midi-smoke.

The recorded PCM spectrum test measured 46.25 Hz unbent and 65.41 Hz with the authored +600-cent wheel bend at 100% and 200%. In one release run the note plan compiled in 5–53 µs and produced 24,000 frames in 0.60–0.75 ms at 48 kHz. The maximum tested callback took 45.3 µs. See AUDIO_ENGINE.md and IMPORTERS.md for timing tolerances, format limits, and controller treatment.

Final verification passed cargo fmt, cargo check --locked, cargo clippy --all-targets --locked -- -D warnings, cargo test --locked, and cargo build --locked. All 108 default tests and all seven opt-in tests passed. The opt-ins used the available FreePats SF2 and Windows WASAPI endpoint. The 256-frame practice benchmark measured 0.105 ms p95 at 48 kHz. The viewport measured 0.451 ms p95. Both device probes reported zero errors. The final native smoke also rejected a truncated MIDI input while preserving the active native project.

The Windows executable is C:/RustProjects/fretforge/target/debug/fretforge.exe. The original fixture and local diagnostic captures are under target/midi-smoke. Milestone 006-D is the unified import workflow and broader end-to-end QA, including a DAW export-back check and compatibility-report polish.

## Guitar Pro importer foundation complete through 006-B.3

Local imports cover GP3, GP4, GP5, GP6 BCFS and BCFZ, and supported GP7 and GP8 ZIP profiles. The 006-B.2 checkpoint is the parent of the advanced notation checkpoint. The native app still writes format 2 and reads format 1.

Ambiguous and secondary tuplet groups produce diagnostics. Swing and advanced jumps remain inert score metadata. Guitar Pro backing audio and sync points stay in the import report, and proprietary sounds use the existing instrument substitutes. The pinned decoder still quantizes legacy bend points. Exports from the Guitar Pro 7 and 8 applications, native Windows 11 UI, and human listening remain unverified. [Importer compatibility matrix](IMPORTERS.md)

Milestone 006-B.3 began on `master` at `24d4904` with the completed 006-B.2 changes in the working tree. Initial locked check and the baseline suite passed with 90 tests and seven opt-in tests ignored. Playback, Practice, bookmarks and recording positions retain the 480 PPQ grid. Both adapters now use checked reduced fractions and round cumulative boundaries once. Each rounded boundary differs by at most half a tick, or about 0.52 ms at 120 BPM. Written measure anchors reset the conversion each bar.

Stage A adds optional format 2 track tuplets with validated written ranges, member values, voice, exact ratios, chord note UUIDs and rest positions. Both layout modes draw compact brackets and use the original values for stems, dots and beams. Incomplete groups and secondary GPIF tuplets are diagnosed without fabricating bracket boundaries. Targeted locked checks passed including 15 GPIF/ZIP tests, seven legacy tests, five transport tests and the existing UI geometry test extended with both tuplet layouts.

Stage B passed locked check plus targeted library, audio, GPIF and transport tests. The original encoded Beacon Timing Study exercises a quarter-note pickup in 4/4, tempo realignment, two measures assigned to passes 1 and 2, a pass-3 ending in 6/8, seeking, looping and native round trips. Native tests cover nested repeat counters and count-in against a shortened opening measure. The metronome accents the first sounded beat of the pickup and count-in uses the nominal meter. Notation retains written numbering and has a separate ending bracket lane. Unsupported jump and target instructions remain inert on their written measure.

Stage C corrects the imported legacy bend scale to 50 cents per decoded quarter-tone step and uses the GP3 dip's available raw level. Guitar Pro 4.06 documentation, independent readers and the encoded half-step regression agree on the scale. The pinned decoder still reduces regular legacy point positions to twelfths of a gate and values to quarter tones. The adapter reports that loss. GPIF now keeps a held pre-bend when the source specifies a fixed bend height. Legacy single-voice grace chords with matching onsets and gates retain each string's authored velocity. GPIF groups may cross a barline between complete ornaments. Unsafe mixed gates, unresolved ties and pre-roll before tick zero retain diagnostics. Swing is saved as inert written metadata. Locked check and 17 GPIF, eight legacy and eight default recorded-audio tests passed. The engine still uses eight-frame updates for short grace curves.

Stage D passed `cargo fmt`, `cargo check --locked`, strict locked Clippy, `cargo test --locked` with **99 default tests**, and `cargo build --locked`. All seven opt-in tests passed separately, including the two WASAPI probes, the FreePats SoundFont import, cached viewport timing and three optimized render benchmarks. The recorded practice benchmark measured 0.078 ms p95 against a 5.333 ms buffer. The viewport benchmark measured 0.453 ms p95 across 300 debug updates. WASAPI reported about 31 ms estimated delay and zero stream errors in both probes. This is automated UI, offline PCM and digital output verification. Human listening remains open. [Audio measurements](AUDIO_ENGINE.md#pickups-endings-and-articulation-fidelity)

Checkpoint verification reran `cargo test --locked` from a fresh build and passed all 99 default tests. All seven opt-in tests also passed, using the available local FreePats SoundFont and Windows audio endpoint.

Windows 10 smoke tests used the application UI with scratch preferences. The Beacon GP7 fixture went through the native picker, rendered the triplet, pickup and ending brackets, played the expanded measure order, looped, used metronome and count-in, changed speed, exercised mute and solo, and round-tripped through a native save. The GP6 BCFZ and GP5 picker paths also passed. The supplied private GP3 opened and played, and its lead guitar advanced across ten sampled horizontal positions at 50%. Its M77–78 trace retained six MIDI 59 grace attacks leading to MIDI 61. Beacon GPX and GP7/8 share the expected normalized timings in the regression suite. AlphaTab 1.9.0 independently agreed on the one-active-voice Beacon pickup variant, triplet and ending masks. The full fixture's extra whole-bar rest placeholder is excluded from FretForge's pickup calculation.

The v0.1.0 executable is `C:/RustProjects/fretforge/target/timing-fidelity/debug/fretforge.exe`. Screenshots, traces and scratch projects are under the ignored `target/timing-fidelity` directory. Native format 2 is retained through optional fields and version 1 still reads. Older apps can drop the new fields on resave. Reimport legacy sources to regenerate corrected bend curves. Milestone 006-C should establish audited MIDI timebase, tempo, meter, channel and percussion conversion with source-to-native event fixtures and preserve unavailable fingerings as unresolved.

## Milestone 006-B.2 complete

The starting checkout was clean on `master` at `24d4904` and `cargo test --locked` passed all 82 baseline tests. FretForge reuses the pinned guitarpro 0.6.3 GPIF types, quick-xml 0.42.0, and the existing zip 9.9.0 dependency. A separate bounded ZIP reader inventories entries and opens only the score. GPIF markers identify verified GP7 7.5.0 and GP8 8.1.3 profiles, and unknown modern versions remain labeled as such. No dependencies were added. The executable is `C:/RustProjects/fretforge/target/modern-gp/debug/fretforge.exe`. Application v0.1.0 reads native formats 1 and 2 and saves 2.

GP7 and GP8 share GP6 event conversion. The modern extensions preserve explicit staff slots, initial sound, GM source banks, drum articulation maps, authored concert pitch and existing grace, tie and slide semantics. Each distinct staff has its own native track and mixer route. The adapter recognizes the modern left-hand tap, slap and pop representations. Recording descriptors and sync points are import report data. An early Breakwater run showed that its alphaTab exporter had added guitar display fingering to a keyboard staff. The adapter now preserves the keyboard's pitches as non-fretted notes.

Final Windows verification passed `cargo fmt`, `cargo check --locked`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked` (90 passed, seven opt-in tests ignored), and `cargo build --locked`. Encoded tests compare legacy, GPX and ZIP events, check native round trips and archive rejection, and verify short-grace PCM at 25%, 100% and 200% and the eight-string E1 fundamental. Local alphaTab 1.9.0 compared both Harbor ZIP profiles and independently exported Breakwater. See [IMPORTERS.md](IMPORTERS.md) and the [fixture provenance](tests/fixtures/MODERN_GP.md).

Native Windows 10 UI automation used an isolated harness with the application UI and scratch preferences. The file picker opened GP7, both GP8 fixture types, GP3, GP4, GP5 and BCFZ GP6. The smoke exercised six-, seven- and eight-string views, wrapped and horizontal notation, synthesized playback controls, 50% speed, a measure loop, mute and solo, and saving and reopening a native project. The GP8 report displayed audio and sync metadata. Rejection of a truncated ZIP left the score active. Four screenshots, three source-to-native event traces and local alphaTab comparisons are under `target/modern-gp`. Human listening, subjective scrolling and engraving review, Guitar Pro application exports and Windows 11 were outside this verification.

The local 006-B.2 checkpoint is `ea59add123b5830bdb7bda71ec5bff91543492bb`. The isolated snapshot passed all 90 default tests with `cargo test --locked`. Milestone 006-B.3 follows this checkpoint with the timing and notation work described above. GP8 asset playback and repeat-aware recording synchronization depend on the later recording milestones.

## Completed milestones

- 001 delivered the native egui/eframe desktop shell, preferences, and workspaces.
- 002 delivered the score model, project management, format 2 articulation data, and backward-compatible format 1 reading.
- 003 delivered the native tablature viewer, score geometry cache, Practice controls, silent transport, and original Copper Switchyard demo.
- 004 delivered synthesized playback, repeat expansion, independent note channels, a functional mixer, and native device and SoundFont settings.
- 004.1 established Recorded GM as the preferred bundled library and kept active voices stable during live route changes.
- 005 added shared playback controls and expanded timeline, A–B loops, metronome, count-in, progressive speed training, personal bookmarks and preferences, and the Practice fretboard.

Application version is **0.1.0**. The application reads native project formats **1 and 2** and saves **2**.

## Architecture and decisions

- `src/music` owns the written composition. `src/project` validates and reads/writes the ZIP project. Playback never rewrites the written score or opens a bank from project assets.
- `src/audio` maps expanded occurrences, compiles performance events, mixes RustySynth parts, and writes to CPAL. The callback owns its prebuilt resources. Commands and diagnostics cross the boundary through bounded queues and atomics.
- `src/transport.rs` maps playback time to written measures and ticks. `src/ui/audition.rs` owns device lifecycle and clock selection. `src/ui/tab` consumes musical positions and retains its geometry cache across ordinary playback updates.
- Each track has a synth with 15 individually bendable melodic channels or a shared drum channel. Mixer and GM settings save in existing format 2 fields. Device, buffer, custom SF2 path, and master volume stay in local preferences.
- Recorded GM is the default bundled SoundFont. Compact GM is the original CC0 fallback. User-supplied SF2 banks remain optional.
- Practice resolves written loop ticks on the expanded playback map. The callback owns loop wraps, click generation, count-in, and training transitions. UI workspaces share the session transport. Per-project practice preferences live in local eframe storage keyed by project UUID.

## Verification and remaining work

Milestone 005 passed `cargo fmt`, `cargo check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (57 default tests), and `cargo build` on Windows 10. Offline tests cover 1,000 loop passes, the original live preset-switch sustain regression, and local state restoration. The native Copper Switchyard smoke runs exercised synthesized playback, count-in, metronome, mouse-drag A–B selection, single-measure and multi-measure loops, tempo transitions, training, workspace navigation, six- and seven-string fretboards, bookmarks, and cross-session persistence. They confirmed live preset controls during playback, automatic following on Practice reentry after manual browsing, and clean shutdown from active playback. WASAPI digital output and renderer benchmark details are in [AUDIO_ENGINE.md](AUDIO_ENGINE.md).

Human listening for live preset-switch crackle and loop seams remains open. The user has confirmed that the recorded guitar instruments sound appropriate. Windows 11 smoke testing also remains open. The fretboard follows written note spans, and loop sustain reconstruction retains the SoundFont phase approximation. Numeric bookmarks can point to different musical material after edits that keep the old tick in range.

The import roadmap proceeds through 006-A to 006-D. Composition editing is Milestone 010.


## Milestone 004.1 update

The preferred default is Recorded GM 1.0, with Compact GM retained and one optional local custom bank registered alongside the bundled choices. The per-track preference is an optional format 2 field and stores a stable ID with no paths. Workers parse banks and prepare synth layers. Existing voices keep their original layer and patch until they release, with route changes applied to future attacks. The audition has its own transport and stream. Practice reentry resumes following when enabled. Asset provenance, checksums, and notices are in [assets/libraries/README.md](assets/libraries/README.md).

Remaining audio work includes pitch-shift artifacts at the bottom of recorded guitar coverage, technique-specific samples, and evaluation of a future retro FM collection.


Milestone 004.1 passed fmt, check, strict Clippy, all 44 default tests, and build. The opt-in upstream FreePats import and optimized buffer comparison also passed. Native WASAPI verification exercised playback, Mixer preset controls, Practice reentry, and audition. Human listening remains pending.

## Milestone 006-A progress

Selected the MIT-licensed guitarpro 0.6.3 release after inspecting the legacy parsing API and source conventions. FretForge uses the legacy byte readers, with a separate adapter and compatibility report. Ruxguitar is an Apache-2.0 reference application and is outside the dependency graph. The legacy conversion and native picker are implemented.

The local import entry point now creates an unsaved native project through the existing replacement guard. The adapter converts legacy score data, reports lossy mappings, and validates the result before it reaches the UI. See [IMPORTERS.md](IMPORTERS.md). Milestone 006-B is modern Guitar Pro and notation fidelity. Composition editing is scheduled for Milestone 010.

Verification on Windows passed formatting, check, strict Clippy, all 61 default tests, and build. Native UI automation selected the original GP5 fixture through the picker, checked the seven-string tablature, started synthesized playback, changed speed, set a measure loop, toggled mute and solo, saved a native project, reopened it, and exited cleanly. Original generated fixtures cover GP3, GP4, GP 5.00 and GP 5.10. A separate decoded-model test covers eight-string conversion, bass, percussion, voices, ties, septuplet rounding, repeats, and offline synthesis.

For 006-B, prioritize modern eight-string files, precise pitch curves, explicit tuplet groups, alternate endings, timed grace notes, and cross-measure technique spans. Some legacy parser fields are normalized before conversion. Review format-specific losses before promising notation round trips.

## Milestone 006-A.1

The importer had usable slide and tie references. The tablature layout had reduced those references to onset ticks, placed links above the staff, and drawn their ends at column centers. Layout now caches fret rectangles for both linked note UUIDs. Slides, slurs and ties render between fret edges. Local bend, vibrato and one-sided slide geometry uses the same measured fret placement. Existing native pitch data and the legacy conversion method were preserved.

The horizontal viewport now puts the audio-derived fractional playhead at a locally configurable anchor. It uses the same interpolation for the cursor and viewport, with continuous interpolation across barlines. The default path has no easing delay and retains fractional canvas positions. Relocations, manual suspension, and workspace reentry use the existing Practice transport and preferences. No audio engine or native format changes were required.

All 65 default tests passed, including the 61 existing tests. Formatting, check, strict Clippy, and build passed using an alternate Cargo output directory because the normal debug executable was open. Windows native UI automation used the original six- and seven-string Engraving Study fixture. Captures showed the anchored markings in wrapped and horizontal layouts. Successive score positions were observed at 25%, 100%, and 200%, with the cursor at the same screen coordinate in all three horizontal captures. The smoke run also verified the 120-to-150 BPM passage, repeat and loop relocation, horizontal manual suspension, and Practice reentry. These observations cover the tested song and display configuration.

The opt-in CPU-only measurement used 300 cached horizontal viewport updates in the Windows debug build, with 0.352 ms median and 0.519 ms p95. It excludes GPU work and device scheduling. Reproduce with `cargo test --bin fretforge measure_horizontal_tab_updates -- --ignored --nocapture`.

Dense passages can visually shorten connectors where they pass behind intervening fret glyphs. Notes with unresolved fingerings can still use an auxiliary lane. The upstream legacy parser's bend-point quantization remains a fidelity limit for 006-B.

## Milestone 006-A.2

Fresh local inspection of the supplied GP3 found the reported lead-guitar fret 9s as embedded grace notes on principal fret 11. Both installed guitarpro 0.6.3 and independent PyGuitarPro 0.9.3 exposed the grace fields. The adapter now creates timed grace notes where safe, preserves the principal onsets for the supplied before-beat ornaments, and borrows from the preceding event when needed. No parser dependency or native version changes were needed.

The M13 fret 7 to ghost fret 15 link on string 5 is encoded. The old importer linked the second GP3 slide flag forward to the next appearance of that string past the string-6 attack. The repaired importer preserves the first link and reports the ambiguous second flag. GP5 standalone slide exits remain independent. The FX badge shows source details, and ghost frets use a single pair of parentheses. Reimport previously saved conversions to recover the new semantics.

Verification passed `cargo fmt`, `cargo check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` with 67 default tests, and `cargo build`. PyGuitarPro also independently checked the encoded GP3 and GP5 regression fixtures. The Windows smoke executable `target/debug/examples/repair_smoke.exe` (v0.1.0 source, isolated preferences) freshly imported the supplied file and reproduced the lead track in wrapped and horizontal views, including M13 and M77–78. Synthesized playback ran in the native UI, and the saved-project sequence trace confirmed MIDI keys 59 and 61. This was device/UI and schedule verification without a human listening assessment.

The updated application is `target/import-repair/debug/fretforge.exe`. Local diagnostic artifacts are in `target/repair-lead-trace.txt` and `target/repair-slide-trace.txt`. Grace-only columns use ornament glyphs. Where borrowing from a previous beat yields a conventional written duration, the notation restores that duration while playback and note tooltips retain the timed values. Complex grace placement still produces an FX diagnostic.

## Local checkpoint review

Local commit `f9ed71464e16fce1792d6cb7105581fae5bb173e` is the approved 006-A.2 baseline. `cargo test --locked` reconfirmed 67 default tests at that checkpoint. The commit includes the code, tests, docs, original demo, and both SoundFonts with their notices. The SoundFont hashes matched their manifests. Personal music, diagnostic captures, and build output remain local.

## Milestone 006-A.3

Stage A recovered the interrupted engraving and timing work on top of `f9ed714`. Independent PyGuitarPro 0.9.3 and the pinned Rust decoder verified the Tony Iommi lead track in the supplied GP3 at written measures 75–84. The leading M78 grace sounds at native tick 148785 and belongs to the principal at tick 148800. The old layout used sounding ticks as engraving columns, and a generic grace arc crossed the `Full` label for the explicit M78 beat 4 bend. The native and source comparison shows one bend, no independent hammer-on, and a scheduled pitch offset of 0, 100 and 200 cents at the start, middle and end of the grace. All 17 scheduled attack keys and onset/end times in M76–78 match the pre-milestone trace. Written measure numbers still use the original sequence. The supplied Songsterr excerpt differs in subdivision and tie placement, and its arrangement cannot be assumed to match the GP3.

Stage B groups grace notes at 65% font size with their principal UUID, including when the audible onset precedes the written barline. Individual hitboxes seek to the sounding tick. Written rhythm restores borrowed time for new imports using optional format 2 grace metadata. Ties keep their arcs and parenthesized cross-bar continuations. Articulation spacing follows measured glyphs and keeps genuinely independent H/P arcs and bend labels separate. Beams use written voice durations and meter pulses. Tempo and meter can display at changes and system starts. Targeted tests span encoded GP5 and native grace groups, simultaneous notes and multiple voices, barlines, both layouts, ties, and rhythms.

Stage C added [IMPORT_FIDELITY.md](IMPORT_FIDELITY.md) and upgraded `inspect_import` with one-based voice filtering, linked decoded and native data, engraving ownership, expanded attacks and sampled pitch modulation. The same written interpretation serves the diagnostic and the UI. This remains an offline tool. The original private source and all diagnostic artifacts stay outside Git.

Stage D passed `cargo fmt`, `cargo check --locked`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked` with 71 default tests, and `cargo build --locked`. The cached horizontal renderer benchmark measured 300 debug viewport updates at 0.366 ms median and 0.449 ms p95 CPU time. It excludes GPU work and audio-device timing. A Windows native smoke executable compiled from the same UI and library sources used isolated preferences, freshly imported the supplied GP3, checked wrapped and horizontal views and light theme, exercised synthesized playback, and closed cleanly. Nine sampled horizontal origins advanced during playback. This was UI and schedule verification without human listening. Captures and traces are under `target/grace-smoke/`. The application executable is `C:/RustProjects/fretforge/target/grace-engraving/debug/fretforge.exe`.

Legacy complex grace conversions still report FX when timing cannot be recovered safely. Existing 006-A.2 `.ffsong` projects render the new grace groups on open. Reimport when exact written borrowing metadata is needed or when a project was saved before the 006-A.2 grace repair. Native format 2 and format 1 reading remain supported.

### Short grace-note audio supplement

The user hears the grace at 25% but cannot distinguish it at 100%. Raw GP3 payloads on Tony Iommi's GM 30 track were read locally with PyGuitarPro 0.9.3. Hammer graces use bytes `[9, 6, 0, 3]` and the explicit bends use `[9, 6, 0, 2]`. The duration code 0 decodes to denominator 128, giving 30 of PyGuitarPro's 960 quarter-note ticks and 15 of FretForge's 480 ticks. The encoded dynamic byte 6 decodes to velocity 95, and the graces sound before the beat. There is no separate hammer-on on the bend.

The offline recorded-GM control matched the fret-9 hammer against a picked attack at the same pitch. The old grace velocity multiplier reduced 95 to 72 and attenuated the GM 30 signal by 4.8 dB. The correction preserves note velocity and keeps principal legato softening. Short bend and slide pitch updates use the eight-frame synthesis block while an ornament curve is active, with the end pitch sent at release. Original gate lengths and following note onsets are preserved. At 100% the grace now contributes 10.77 ms above −60 dBFS before the principal and matches the reference key-59 waveform. The bend and slide fit the intended pitch trajectories. At 25% the same grace contributes 47.81 ms above that threshold. Detailed measurements are in [AUDIO_ENGINE.md](AUDIO_ENGINE.md#short-grace-note-synthesis).

`cargo fmt`, `cargo check --locked`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked` (74 default tests), and `cargo build --locked` passed. The original CC0 study generated local baseline and corrected WAVs under `target/grace-audio/`. No audio from the user's score was exported. A native project that already contains timed graces needs no reimport for this synthesis fix. The user confirmed 25% playback before this change. Human listening of the correction at normal speed is pending.

## Milestone 006-B.1

All 74 default tests passed before GPX edits. The installed guitarpro 0.6.3 exposes the typed GPIF XML model. Its GPX reader is permissive about truncated bit tokens and allocates from declared container lengths. Its convenience conversion projects modern data through the legacy model and loses references and bend precision. The implementation uses the typed GPIF model behind bounded container and XML validation, with a separate source-to-native converter.

The BCFS and BCFZ readers, typed GPIF conversion, document picker, and modern trace path are implemented. The original Harbor Signal study covers six instruments, shuffled GPIF reference tables, multiple voices, tempo and meter changes, repeated measures, a before-beat hammer, on-beat bend and slide, cross-bar ties, and fractional rhythm. The adapter preserves source pitches and authored grace velocity. It reports ambiguous transitions and unsupported techniques as FX. `quick-xml` 0.42.0 is a direct dependency at the version already locked for guitarpro. No native format or application version changed.

Verification passed `cargo fmt`, `cargo check --locked`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked` (82 default tests) and `cargo build --locked`. Tests include three container encodings, malformed input rejection, exact written and sounding events, compact native grace geometry, a recorded low E fundamental and PCM matching for an imported short grace. AlphaTab 1.9.0 decoded both original containers locally. Its comparisons and differences are recorded in [IMPORTERS.md](IMPORTERS.md).

Windows smoke runs used the native UI in an isolated executable compiled from the same app code. They imported BCFS and BCFZ in the file picker, switched between six- and eight-string tracks, checked wrapped and horizontal notation, observed moving horizontal positions at 50% speed, and exercised synthesized playback, loop, mixer, fretboard, count-in, metronome toggle, and native save/reopen. Legacy GP3, GP4 and GP5 opened through the picker. A truncated GPX error left the legacy score active. The captures were inspected for grouped graces and ties. This verification combines UI automation, screenshot inspection and offline PCM. Human listening was outside these runs.

The Windows executable for both milestones is `C:/RustProjects/fretforge/target/gpx/debug/fretforge.exe`. Local traces and captures are under `target/gpx-smoke/`. Milestone 006-B.2 covers GP7/8 ZIP handling and dialect extensions. Milestone 006-B.3 covers explicit tuplet grouping, pickup lengths, alternate endings, and finer timing and notation. Multi-staff source tracks, proprietary effects, and certain ornament placements have documented limitations.
