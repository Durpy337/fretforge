# FretForge importers

The GUI-independent import entry point accepts bytes and an optional filename hint. It selects a reader by its binary version header and returns a validated native project plus structured compatibility information. The local file wrapper bounds reading before parsing. The desktop picker passes successful results through the normal unsaved-changes guard. Saving uses the existing native project path and retains format 2.

## Parser

The adapter uses the legacy byte readers of [guitarpro 0.6.3](https://crates.io/crates/guitarpro/0.6.3), under MIT. The release uses Rust edition 2024 and depends on encoding_rs, fraction, quick-xml, serde, thiserror, twox-hash, and zip. The crate exposes modern readers and writer and MIDI APIs as well. FretForge calls the GP3, GP4, and GP5 byte readers only. [Ruxguitar](https://github.com/agourlay/ruxguitar) is an Apache-2.0 reference player with its own UI and playback stack.

## Conversion

- Legacy string identifiers are one-based and follow the file tuning order, typically high to low. Native indices refer to that same order. Fretted pitch adds the file open pitch, capo, and fret. The native tuning stores effective open pitches and the report records original tunings and capo. The legacy byte reader exposes seven tuning slots. Eight-string conversion is available for decoded data and awaits a file representation that exposes all eight strings.
- Zero-based GM program values map to the existing SoundFont route. Percussion keys use the source note value directly with GM bank 128. Keyboard tracks keep pitch and have no tablature tuning. Proprietary tone presets and mixer automation are reported as substitutions or limitations.
- Beats advance on a measure-local fractional clock. Each onset and end is rounded separately to 480 PPQ. Dotted rhythms and tuplets with integer native ticks are exact. Septuplets generally need rounding. Invalid or overflowing rhythms fail conversion. Native format 2 has no explicit tuplet group; 006-B should assess group metadata and the implications of finer timing.
- Ordinary repeat bars remain written once for expansion by the transport. Alternate endings and advanced directions are reported. Hammer-ons, pull-offs, linked slides, and adjacent ties use stable target note IDs. Bend points from the parser are normalized to semitone units and converted to cents; the parser rounds incoming point heights and can lose microtonal detail. Supported embedded grace notes become timed native notes. Trill details and unsupported markings are retained as inert note metadata.
- Layout, lyrics, chord diagrams, swing playback, explicit capo information in the native tuning schema, and specialized technique rendering remain limited.

## Bounds and fixtures

Input is capped at 2 MiB, with conversion capped at 32 tracks, 4,096 measures, 100,000 notes, eight decoded strings per track, 64 KiB per song metadata field and 4 KiB per marker or track name. The parser reads directly from the finite byte slice and uses checked primitive reads and internal count caps. A prefix check enforces source text, notice, track, and measure limits before the upstream reader. The note limit is checked after parsing. Panic capture contains unwindable parser errors. Only the legacy flat-file dialects are accepted here. Imported content supplies no executable data, external asset paths or network requests.

The GP fixtures in the test suite are generated from original score definitions using the dependency writer. The authored fixtures are CC0-1.0.

## Engraving verification

Original CC0 Engraving Study fixtures exercise six- and seven-string legacy GP4 and GP5 arrangements. The parser's separate shift and legato slide flags map to native transitions on the next note of the same voice and string. Tie targets remain separate from transitions. The parser normalizes raw bend units to semitones and rounds point heights at that stage. The adapter converts the normalized points to cents. Milestone 006-A.1 changes engraving and bend labels while preserving these imported curves and playback. Recovering finer source pitch and timing detail remains 006-B work.

## Legacy articulation repair

The local lead track of the supplied GP3 places fret 9 in embedded grace effects attached to fret 11, including five hammer graces and one bend grace in measures 77–78. Independent PyGuitarPro 0.9.3 decoded the same effect payloads and a duration of 15 native ticks. The pinned Rust parser already exposes those grace frets and durations. The old adapter encoded them as inert metadata, which gave the renderer only the principal 11 and its generic imported-effect question mark.

Grace conversion uses the source duration denominator and creates a native note with a stable GraceNote link. A before-the-beat grace ends at the unchanged principal onset, borrowing time from a preceding rest or single-note event only as needed. An on-beat grace occupies the beginning of the principal beat when the trim is safe. Shortened native events can display tick counts. Chord, multivoice, tied, and unsafe placements remain in the report and as inert metadata.

Destination-bearing hammer and slide flags use the next contiguous beat in the same voice and require an eligible attack on the same string. The GP3 slide bit has no standalone exit direction. An isolated flag keeps its source data and a diagnostic. GP5 entry and exit bits retain their own direction even alongside a connected-slide bit. A tie sustains an adjacent same-voice, same-string note and takes that note's fret. An unresolvable tie remains a separately diagnosed attack using the decoder's pitch.

Run `cargo run --example inspect_import -- FILE TRACK FIRST_MEASURE LAST_MEASURE` for a local trace. Track and written measure numbers are one-based. The trace includes the pinned parser's decoded effects, stable native note IDs and links, native archive round-trip validation, and scheduled notes in expanded playback order. Repair Study fixtures are original CC0-1.0. Reimport projects saved by the older importer from the GP source to recover the repaired grace and slide semantics.
