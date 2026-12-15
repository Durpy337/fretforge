# FretForge handoff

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

`cargo test --locked` reconfirmed 67 default tests passing after Milestone 006-A.2. The working tree contains the complete application baseline and has no prior Git commit. The proposed initial local commit includes code, tests, examples, documentation, the original demo, and the two final embedded SoundFonts with their notices. Both SoundFont hashes matched their recorded manifests. Personal music, diagnostic captures, build output, caches, and credentials are excluded. The checkpoint awaits approval before staging or committing.
