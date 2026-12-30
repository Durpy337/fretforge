# Roadmap

Internal milestones build toward the first public release. v0.1.0 is the first release. Later milestone scopes are provisional.

| Milestone | Scope |
| --- | --- |
| 001 | Desktop shell, nine workspaces, local preferences, in-memory New Song, and initial musical types with tuning validation. |
| 002 | Complete. Validated score, detailed guitar and bass articulations, instrument presets, arrangements, recording references and sync maps, documented .ffsong save/open, New Song setup, and recent projects. |
| 003 | Complete. Native tablature, responsive layout and zoom, articulation display and guide, interactive Practice, silent tempo-aware transport, and an original demo. |
| 004 | Complete. Native multitrack SoundFont playback, repeat expansion, independent melodic modulation, shared audio transport, mixer controls, and device and bank settings. |
| 005 | Advanced Practice. Shared transport and speed controls, A–B loops, metronome, count-in, progressive speed training, local bookmarks and preferences, and a synchronized fretboard. Human listening follow-up is tracked in the handoff. |
| 006-A | Guitar Pro legacy import foundation and native local entry point. |
| 006-A.1 | Note-anchored tablature engraving and continuous horizontal playback following for imported and native scores. |
| 006-A.2 | Legacy grace-note fidelity, bounded legato and slide links, and source-effect diagnostics. |
| 006-A.3 | Principal-owned grace engraving, written rhythm and ties, event-level importer fidelity standards, and short-ornament audio fidelity. |
| 006-B.1 | Guitar Pro 6 GPX, bounded BCFS/BCFZ decoding, and reusable GPIF conversion. |
| 006-B.2 | Guitar Pro 7 and 8 ZIP import, shared GPIF conversion, independent staff routes, inert embedded audio diagnostics and cross-format verification. |
| 006-B.3 | Explicit written tuplets, GPIF pickups, alternate repeat endings, inert navigation and swing metadata, and bend and grace fidelity. |
| 006-C | Implemented. Standard MIDI File type 0 and 1 PPQ import and type 1 performance export. Event tests verify timing, tempo, meter, channel state, percussion and round trips. SMPTE and independent type 2 sequences produce compatibility errors. |
| 006-C.1 | Implemented. Basic MIDI-to-tab arranging, pitch-preserving alternates, Practice tuning and capo controls, explicit pitch-changing derived scores, and readable MIDI rhythm. |
| 006-D | Implemented. Unified local import with metadata and compatibility preview, track selection, optional MIDI guitar conversion, and a provider capability registry. |
| 007-A | Implemented. Direct HTTPS score retrieval with address validation, the existing preview, and the native project workflow. |
| 007-B.1 | Offline Songsterr JSON interpretation. Removed on 2026-12-29 at the user's request. |
| 007-B.2 | Desktop import of local Songsterr JSON. Removed on 2026-12-29 at the user's request. |
| 007-C.1 | Native catalog coordinator, normalized results and independent provider capabilities. Its Songsterr search was removed on 2026-12-29. |
| 007-C.2 | Implemented. Shared desktop search, sortable results and track inspection, source navigation, local imports and a capability-checked route to the shared import preview. |
| 007-C.3 | Implemented. GuitarProTabs.org public search, exact tuning collections and selected Guitar Pro downloads. |
| 007-D | Evaluate documented access for alternate providers and community project sources. |
| 008 | Authorized YouTube playback, an optional reusable Windows browser surface, and synchronization editing. Instrument profiles, tunings, capo, retuning and explicit transposition were delivered early in 006-C.1. |
| 008-A.1 | Optional Windows WebView2 child host, saved YouTube associations and official embedded playback in Sync Editor. |
| 008-A.2 | Implemented. Shared synthesized, silent and YouTube transport source selection, bidirectional controls, confirmed recording time, and a compact resizable player with pause-on-hide and retained position. |
| 008-B.1 | Implemented. Manual Sync Editor, repeat-aware anchors, confirmed timestamp capture, marker validation and native persistence. |
| 008-B.2 | Implemented. Repeat-aware bidirectional timing, bounded synchronization coverage and a recording-driven tablature cursor with automatic following. |
| 008-B.2.1 | Quick Sync defaults for new videos, preserved advanced marker projects, replacement confirmation, and search focus improvements. |
| 008-C.1 | Authored and effective score durations, two-point Quick Sync correction, tablature-driven seeking, and an interactive Advanced Sync preview. |
| 008-C.1.1-A | Investigate gradual recording drift, verify the clock-to-cursor path, and fix coverage-edge timing. Capture matched recording observations and score anchors if the reported drift persists. |
| 008-C.1.1-B | Local trace and matched-beat capture, Windows reproduction on the affected score, tempo-map verification, continuous adjacent-bar rendering and Practice navigation. Review the audible landmarks near M22 and M255 before closing the synchronization investigation. |
| 008-C.1 Assisted Sync | Preview and apply repeat-aware recording corrections directly from Practice using the existing synchronization models, with per-session undo. |
| 008-C.2 | Implemented synchronized A–B loops, supported-rate speed training, rests, visual count-in, and player-confirmed interruption recovery. Advertisement timing remains uncertain with the documented player state. |
| 008-C.3 | Reference Synth comparison with mapped local event scheduling, selected-track or full-arrangement audition, and independent volume, mute and latency compensation. The YouTube and synth auditions are exclusive. Revisit simultaneous monitoring only if a supported policy-compatible method is established. |
| Pre-UI checkpoint | Completed at `e6fac80` with annotated local tag `pre-ui-v0.1.0` and separate `ui-modernization` branch. |
| 008-D.0 | Desktop audit completed and first design direction approved. See UI_DESIGN.md and HANDOFF.md for references and preservation checks. Prioritize small-window score visibility, accurate availability text, accessible synchronization controls and keyboard parity. Other DPI settings and assistive technology need further testing. |
| 008-D.1-A | Independent runtime project sessions, paused activation, one active playback owner, scoped controls, and per-document save and close guards. Existing file actions retain their current workflow. See PROJECT_SESSIONS.md. |
| 008-D.1-B | Visible project tabs with confirmed open and import, saved and dirty indicators, drag ordering, keyboard navigation, overflow and per-document save and close protection. See PROJECT_SESSIONS.md for behavior and verification. |
| 008-D.1-C | Project and local settings audit, reversible tracking for track mixer and routing edits, duplicate tab labels, plain close-confirmation text and explicit paused recording restoration from Practice. |
| 008-D.2-A | Shared dark and light themes, offline fonts, vector icons, reusable controls, tooltip timing, reduced motion and native debug showcase. See UI_DESIGN.md. |
| 008-D.2-B | FretForge application dropdown menu, compact header and responsive project tabs, global Search, Theme and Help, and the animated navigation rail. |
| 008-D.2-C | One fixed bottom transport for score and recording sources, with an interactive timeline and responsive controls. The FretForge menu uses the visible viewport to size its command list. |
| 008-D.2-D.1 | Compact one-row Practice toolbar, relocated practice controls and more visible tablature. |
| 008-D.2-D.2 | Ready for visual review. Practice has draggable A/B boundaries, loop duration, trainer progress, refined metronome and fretboard controls, and bookmark filtering. Wrapped tablature follows the active system at the top by default, with local preferences for idle resumption and motion. |
| 008-D.2-D.2.1 | Ready for visual review. Corrected trainer glyph coverage, floating fretboard sizing and inlays, effective tuning labels, lavender loop boundaries, and fret readability under the playhead. |
| 008-D.2-D.3 | Ready for visual review. The Windows caption shares the FretForge header. Native right-half Snap, mixed-DPI maximize and close protection passed on Windows 10. The maximize target is wired for Windows 11 Snap Layouts. Windows 11 hover and Snap keyboard tiling remain unverified. |
| 008-D.2-D.3.1 | Completed for checkpoint review. The menu distinguishes the opening input frame, cached focus and real focus loss. Practice supports opt-out count-in after committed seeks during playback, with visual counts for Silent and confirmed YouTube cues. |
| 008-D.2-E.1 | Resizable right-hand recording dock in Practice with local width, responsive stacking, recording focus and explicit restoration. |
| 008-D.2-E.2 | Quick and Assisted Sync in the Practice recording dock. Shared offset, optional drift correction, repeat-aware Assisted preview and undo, and access to the existing Advanced editor. |
| 008-D.2-E.3 | Integrated Advanced Sync, repeat-aware marker management, recording associations and diagnostics into Practice. The full tablature supports selection, Alt-click seeking and throttled scrubbing. Retired the standalone Sync Editor and migrated its workspace preference to Practice. |
| 008-D.2-E.4 | Fixed both causes of inconsistent YouTube **Play from A**, added specific stop messages with an explicit Retry, and measured the 206 ms observation as reported playback progress after an exact cue. |
| Docked fretboard | Built 2026-12-29. Practice has the fretboard of Composer at the bottom of the page, in place of the floating window. |
| Catalog and import layout | Built 2026-12-29: Find Songs Online with a side panel and Downloads, and the new Import Song window. Home and Library were rebuilt in the same style the same day. Mutopia Project was considered as another catalog and skipped by the user on 2026-12-29. |
| 008-D.3-A | Completed in local commit `ec96ddb`. Sounding notes and chords glow green at once with a 400 ms release fade and reduced-motion support. Note details show measure, beat, pitch, string, fret, note value and articulation. |
| 008-D.3-B | Completed in local commit `ec96ddb`. Loops stop at B and share a count-in before each repeat. Metronome, Loop and Sections menus, sliders and string numbers are updated.|
| 008-D.3-B2 | Completed in local commit `ec96ddb`. Practice options, playback menus, Mixer, Settings, the tempo editor and New Song use the chosen layouts. |
| 008-D.3-C | Ready for review. Quick, Assisted and Advanced Sync use the chosen layouts. |
| 008-D.3-D | Ready for review. Five color themes, a custom primary color, gradient strength, Edge Sweep hover, beveled fret numbers, a startup logo and steadier frame pacing. Render times are not measured yet. |
| 008-D.3-E | Completed in a local commit. Raw electric guitar recording with a built-in amplifier, full-length palm mutes, automatic sounds and a short sound list. |
| 008-D.4 | Ease of use and accessibility are complete, with a quick mixer in the Practice toolbar. Performance is measured, and the fixes from it are complete. |
| 009 | Advanced arrangement optimization. Whole-passage planning, timed hand movement, chord shapes and technique rules are complete. Physical candidate positions, bounded search, unresolved-note reports and saved alternate selection were delivered early in 006-C.1. |
| 010 | 010-A (writing and editing tablature, with undo and redo), 010-B (techniques, tempo and time signature in the same undo history) and 010-C (piano roll) are built. 010-C2 (more piano roll tools: faster writing, other parts, scales and chord stamps) is built too. 010-D (standard notation) is built: reading the staff, readable rhythm for recorded MIDI, key signatures and writing on the staff. 010-E (chord and scale libraries) is built: the Chords & scales panel, scale positions, chords in the key with names for chords and intervals, and drag and drop. Dragging saved phrases waits, because it needs a place to store them. Editing repeats, alternate endings and section names is in no stage yet. [COMPOSER.md](COMPOSER.md) lists the remaining stages. Synchronized composition editing, standard notation, articulation editing, undo/redo, and explicit retuning and transposition. The Practice and Sync Editor tempo utility was delivered during 008-C.1.1-B. Integrate tempo editing with the Composer and its undo history. Keep recording corrections and anchors separate from authored tempo edits. |
| Release branches and nightly builds | Approved 2026-12-29. Steps 1 and 2 are built: `develop` (renamed from `ui-modernization`) is the default branch for daily work, `main` holds solid releases only, and [nightly.yml](.github/workflows/nightly.yml) builds `develop` each night when it has changed. The .exe has its own icon and version details. Step 3, release 0.1.0, was approved 2026-12-29: [release.yml](.github/workflows/release.yml) builds `main` and puts the full and no-YouTube apps on a draft release, with the notes in `docs/releases`. Release 0.2.0 was published 2026-12-30. Each later release needs the user's go-ahead. New features raise the middle number and fix-only releases raise the last. 1.0 needs the user's go-ahead for a release candidate. |
| Public release | Confirm first-release scope, validate Windows 10 and 11, and prepare distribution and documentation. The license is GPL 3 or later (chosen 2026-12-29). |

Later extensions include richer engraving, playability optimization, articulation-aware samples, amp effects, and audio plugins.

For Composer (010), plan music theory tools for keys, intervals, and harmony, plus searchable chord and scale libraries. Generate playable chord voicings for the selected instrument, tuning, capo, and fret range. Support dragging chords, scale patterns, and musical phrases into the composition with undo and redo.

Later idea, requested by the user on 2026-12-27 and not yet approved for building: **Improv Mode.** The user provides a YouTube link, and the fretboard highlights notes that fit the chord being played, so they can improvise along. It would build on the Composer fretboard, video synchronization, and the 010-E chord and scale tools. The embedded YouTube player gives the app no audio to analyze, so the chords would probably come from a synchronized tab or an entered chord chart. Research the chord source and present a summary before any design or code.

**Automatic synchronization** is built (2026-12-30, layout A approved by the user): the matching engine in `src/recording/align` and the **Automatic** tab in Practice Sync, which listens while the video plays. [VIDEO_ENGINE.md](VIDEO_ENGINE.md) describes it. Matching the user's own audio files is left out, because FretForge cannot play them yet. A test on 2026-12-29 (Windows 10 build 19045, below the build 20348 that Microsoft lists) heard the player through process loopback. It has to target the main WebView2 process or its audio process, because targeting FretForge itself gave silence. Other programs were not heard, and a paused or muted video was silent. Ads and other computers are untested. YouTube's policies forbid separating, offering or storing its audio and do not clearly cover measuring it, so the user decided on that risk and accepted it on 2026-12-30. Never download or save the audio. Accuracy is the hard part, so it would suggest sync points for the user to check. Present a summary before designing the screens.

  The engine matches ringing notes and struck notes, then places whole measures at a steady pace. `cargo run --release --example measure_alignment` measures it on synthesized recordings with a drifting tempo. In the long pieces half of the measures are within about 10 ms and 90% within about 50 ms, also with other keys, any volume, distortion, noise and wrong notes. Around sections that were cut or repeated it loses up to four measures. It marks most of them for checking, but a section that was played twice can match its first playing without a mark. Known weak spots: scores of two or three measures. A long passage whose notes are barely recognizable, such as heavy distortion, keeps its place since 2026-12-30, but its measures can stay marked for checking. Since 2026-12-30 it also keeps recordings that follow a click on their even line. Seven real studio recordings with their tabs, chosen by the user, reached 76–100% sure measures. Every tab was also matched against the six other recordings: two songs in the same key and tempo reached 38%, all others at most 17%. The app refuses below 45%. Very short scores can match a wrong song.

  On one real six-minute song heard through the player, guitars and bass were matched separately and agreed within 100 ms on four fifths of the measures. Of 135 points it was sure about 75. The sound kept a constant distance to the clock of the player, with about 3 ms of jitter, so one offset turns heard times into video times. The capture can lose sound without reporting it: one listen lost three seconds. The listener has to compare the packet timestamps with the received frames and fill what is missing. The user watched the result against the video and says it follows well (2026-12-30).

MusicXML, authorized provider adapters and native library expansion remain planned work. Preserve imported technique metadata and explicit tuplet information when those features are defined. Local recording playback, per-recording sync, embedded recording activation and official YouTube playback remain part of the later authorized recording workflow.

Plan automatic alignment research using appropriately supplied local recordings. Keep user review and manual corrections available when the recording and arrangement differ.

### 007-C catalog results and desktop workflow

The source registry declares catalog search, result metadata, direct file retrieval, structured score retrieval, recording metadata and external navigation independently. GuitarProTabs.org supports catalog search, metadata from search, external links, and checking and retrieving an individually selected public arrangement. Direct HTTPS file retrieval continues through its separate source.

| Result field | Contents |
| --- | --- |
| `provider`, `source_id` | Required provider identity and provider-scoped result ID |
| `title`, `artist`, `arrangement_author`, `revision` | Optional descriptive fields |
| `tracks`, `matching_tracks` | Track names, instruments, exact tunings, string counts, difficulty and revision track links where supplied. Matches retain their original track indices. |
| `views`, `favorites`, `format`, `duration_ms` | Optional popularity counters, source score format and duration |
| `source_url`, `recording`, `import` | Optional source link and recording metadata with a separate import availability state |

The desktop table displays Song, Artist, Instrument, Tuning, Strings, Website, Difficulty and Import availability. Select a song to inspect its tracks. Search submission, provider-specific pagination and retry, cancellation and opening a source link are explicit actions. When an installed adapter can retrieve the selected result, the existing candidate and confirmation workflow handles track selection and project replacement. Metadata-only results offer source navigation and compatible local imports.

007-C.3 adds the GuitarProTabs.org public web catalog adapter. The public pages expose specific tuning collections and individual file links. A future provider should document its access route, supported metadata and retrieval limits independently before enabling access. See [online import](ONLINE_IMPORT.md#guitarprotabsorg).

Extend catalog results with authored tempo, tempo-change count, score duration, and arrangement information when the provider supplies them. Keep unavailable fields unknown.

### Post-YouTube project tabs and desktop modernization

Each project tab retains its own playback position, tuning, selected track, mixer settings, recording synchronization, practice preferences, undo history and unsaved state. By default only one project actively plays audio or video. The application menu, compact toolbar, workspaces, themes and motion are planned for 008-D.2 and 008-D.3. Verify tab switching, accessibility, usability and performance in 008-D.4.

### Milestone 003 articulation display

- Conventional signs and labeled fallbacks work in both themes. Dedicated technique and rhythm lanes leave room around fret numbers and neighboring notation.
- Note links and spans continue across measures and line breaks.
- Hover explanations and the searchable offline guide cover the shared symbol vocabulary.
- Simplified and hidden marking modes preserve source data, including unsupported imported markings.


### Milestone 004.1 instrument refinement

Sampled GM playback, optional local SF2, per-track library routing, an original audition, attack-boundary preset transitions, and Practice reentry following are implemented. A future optional retro FM collection may evaluate open OPL2/OPL3 implementations, including Nuked OPL3 under LGPL-2.1 terms, for integration and redistribution compatibility. Use original patches and music. [Nuked OPL3 upstream](https://github.com/nukeykt/Nuked-OPL3)
