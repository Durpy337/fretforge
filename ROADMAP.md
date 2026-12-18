# Roadmap

Internal milestones build toward the first public release, v0.1.0. Later milestone scopes are provisional.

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
| 006-D | Import interface, integration, and verification. |
| 008 | Instrument and tuning workflows. Practice profiles, tunings, capo, retuning and explicit transposition were delivered early in 006-C.1. |
| 009 | Advanced arrangement optimization. Physical candidate positions, bounded search, unresolved-note reports and saved alternate selection were delivered early in 006-C.1. |
| 010 | Synchronized composition editing, standard notation, articulation editing, undo/redo, and explicit retuning and transposition. |
| 007 | Integrate local recordings, per-recording sync maps, and official YouTube playback. Add decentralized browsing and permitted provider adapters as practical. |
| Public release | Confirm first-release scope, choose an open-source license, validate Windows 10 and 11, and prepare distribution and documentation. |

Later extensions include richer engraving, playability optimization, articulation-aware samples, amp effects, and audio plugins.

MusicXML, the provider interface and native library expansion remain planned work. Preserve imported technique metadata and explicit tuplet information when those features are defined. Embedded recording activation and repeat-aware synchronization need the later authorized recording workflow.

### Milestone 003 articulation display

- Conventional signs and labeled fallbacks work in both themes. Dedicated technique and rhythm lanes leave room around fret numbers and neighboring notation.
- Note links and spans continue across measures and line breaks.
- Hover explanations and the searchable offline guide cover the shared symbol vocabulary.
- Simplified and hidden marking modes preserve source data, including unsupported imported markings.


### Milestone 004.1 instrument refinement

Sampled GM playback, optional local SF2, per-track library routing, an original audition, attack-boundary preset transitions, and Practice reentry following are implemented. A future optional retro FM collection may evaluate open OPL2/OPL3 implementations, including Nuked OPL3 under LGPL-2.1 terms, for integration and redistribution compatibility. Use original patches and music. [Nuked OPL3 upstream](https://github.com/nukeykt/Nuked-OPL3)
