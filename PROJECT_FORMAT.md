# FretForge song project format

A .ffsong is a ZIP archive with UTF-8 JSON and optional opaque asset bytes. The format identifier is `fretforge.song` and the current format version is the integer `2`. This version is independent of the application release version. The reader accepts both versions 1 and 2. Saving writes version 2.

## Archive contents

| Entry | Required | Authority |
| --- | --- | --- |
| `manifest.json` | Yes | Format identifier, format version, project UUID, writing application version, and optional asset inventory with attribution |
| `song.json` | Yes | Song UUID and metadata, score, tempo map, tracks, instrument profiles, and mixer settings |
| `arrangements.json` | No | Array of alternate tunings and note-to-fingering mappings |
| `recordings.json` | No | Array of recording references, attribution, durations, and independent synchronization maps |
| `assets/<filename>` | No | Opaque bytes for authorized embedded assets listed in the manifest |

A minimal manifest has this shape.

```json
{
  "format": "fretforge.song",
  "format_version": 2,
  "project_id": "254437b8-01d0-4c1c-a766-25ebaf532be6",
  "application_version": "0.1.0",
  "assets": []
}
```

Each asset inventory record has a `name` containing its bare filename and an `attribution` object with `copyright`, `license`, and `source` strings. Embedded bytes must be nonempty and carry a license. Attribution is descriptive and grants no independent authorization to redistribute content.

## Composition and identifiers

All project, song, track, note, arrangement, recording, and repeat-aware sync marker IDs are nonzero UUID strings unique within the project. FretForge generates random version 4 UUIDs. Save As preserves IDs so references still point to the original score entities. Project titles, contributor names and roles, track and instrument names, arrangement titles, and recording titles must be nonblank where present.

- `song.json` stores `id`, `title`, `artist`, `album`, `description`, `contributors` (objects with `name` and `role`), `attribution`, `measures`, `tempos`, and `tracks`. Missing optional strings and arrays default to empty.
- Score time uses **480 ticks per quarter note**. `measures` is a nonempty ordered array. Each measure has a `meter` object with `beats` (1–255) and `denominator` (a power of two from 1 to 128). Meter applies for that measure. Measures may carry a `section`, `repeat_start`, and `repeat_end`. A repeat-end count of at least 2 denotes total passes. Optional `length_ticks` has a positive value less than the nominal meter and supplies the actual written length. Optional `ending_passes` lists one-based passes in strictly increasing order. Consecutive measures with the same passes can share a bracket. Optional `navigation` contains up to 64 inert source instructions of at most 1,024 bytes each. Optional `triplet_feel` preserves the source name as inert metadata. The linear timeline represents written measures before expanding repeats.
- A measure may carry a `key` object with `sharps` (-7 to 7, flats below zero) and an optional `minor` flag. Without one it is in C major. A note may carry `spelling` (-2 to 2), the accidental to write instead of the one the key suggests. Both only affect notation. Older versions open such files and drop these fields when saving.
- A `tempos` item contains an absolute `tick` and an integer `milli_bpm` in the range 1,000–1,000,000. The tempo map starts at tick zero and increases strictly within the written score.
- Each track contains `id`, `name`, `instrument`, optional `mixer`, and `events`. An instrument has a `name`, optional preset key, and optional `tuning`. The mixer stores `volume` (0–100), `pan` (−100 to 100), `muted`, and `solo`. Defaults are volume 100, centered pan, unmuted, and solo off.
- The audio mixer can store General MIDI instrument assignments in the existing preset string as `gm:<bank>:<program>`. Programs are zero-based (0-127). Bank 0 program 27 is clean electric guitar, and bank 128 program 0 is the standard drum kit. Instrument-family preset strings and omitted preset keys still work. The SoundFont, device, master volume, and visual offset are local preferences.
- Each event contains zero-based `measure` and `voice`, measure-relative `offset_ticks`, positive `duration_ticks`, and a `kind`. Event kinds serialize as `"rest"` or `{"chord":[...]}`. Each chord contains at least one note. Separate voices can overlap. Events in the same voice and notes assigned to the same physical string cannot overlap. Events must fit within a measure. Longer sustained notes can use tied notes across measures.
- A note has `id`, integer `pitch` (signed 16-bit semitones above C−1, so middle C is 60), and `velocity` (1–127). Optional `fingering` contains the zero-based `string` and `fret`; fret zero is open. Optional `tie_to` points to a note of the same pitch in the same track and voice beginning at the source note's end. A note can receive at most one incoming tie. Optional `articulations` stores an array of performance markings.
- A tuning contains a nonempty `open_strings` array in instrument order and a `fret_count`. Re-entrant and doubled strings are legal. Open pitch plus the highest fret must fit the pitch range. A stored fingering must resolve to the nominal note pitch. Untuned instruments may carry pitch-only notes.
- Each arrangement contains `id`, `title`, `track_id`, `tuning`, and `fingerings`, an object keyed by original note UUID. Every mapping must reference that track and resolve to the original pitch. Overlaps on the same alternate string are invalid. An omitted mapping leaves the note unassigned in that arrangement, and the original composition always remains intact.

## Written tuplet groups

A track optionally stores `tuplets` as an array. Each item has zero-based `measure` and `voice`, a `ratio` with `actual` and `normal` subdivisions, and `members` in written order. A member holds a written `offset`, `duration` in ticks and `value` with `power` and `dots`. Power 0 is a whole note, power 2 is a quarter note and power 3 is an eighth note. The range -2 through 8 represents longs through 256ths, with up to three dots. Chord membership uses the first note UUID in `note`. A rest uses `null` and its written measure, voice and offset. The first onset and final release define the group bounds.

The reader validates 2 to 64 contiguous members, matching score events, positive durations, cumulative ratio timing and nonoverlapping groups within a voice. Distinct voices can have simultaneous groups. The written member can enclose a shorter sounding event when a grace borrows time. Native event offsets and lengths drive synthesis. Nested groups are outside this schema. An unresolved source group is reported in the import diagnostics.

The optional version 2 additions default to the original interpretation when absent. Readers from before 006-B.3 may drop the new fields on resave, pad partial measures to their nominal meter, or play all endings. Use a current reader when saving projects that contain these extensions.

## Guitar and bass articulations

The authoritative markings live in `song.json`. Each note can carry multiple markings. Each track can carry an optional `articulation_spans` array of objects with `start_tick`, `end_tick`, and `technique`. The range is absolute and half-open within the written score, with positive duration. Spans apply track-wide and may overlap or cross measures. An omitted array is empty. Curves and other markings leave the nominal note pitch available for fingering validation.

| Marking | JSON form and parameters |
| --- | --- |
| Note-to-note techniques | `{"transition":{"technique":"legato_slide","target":"<note UUID>"}}`. Also supports `shift_slide`, `hammer_on`, and `pull_off`. |
| Grace note | `{"grace_note":{"target":"<note UUID>","timing":{"on_beat":false,"borrowed_ticks":15}}}`. The marked note owns its sounding timing, pitch and optional fingering. The target is the principal note or the next ornament in a grace group. The `timing` object is optional. |
| Slide entry and exit | `slide_in` or `slide_out` object with `direction` (`up` or `down`). |
| String bends | `{"string_bend":{"kind":"bend","curve":[{"offset_ticks":0,"cents":0},{"offset_ticks":120,"cents":200}]}}`. Kinds are `bend`, `pre_bend`, and `release`. |
| Whammy bar | `tremolo_bar` object with `kind` (`whammy` or `dive_bomb`) and `curve`. |
| Vibrato | `measured_vibrato` object with `width` (`narrow` or `wide`), `depth_cents`, and `period_ticks`. |
| Tremolo picking | `tremolo_picking` object with `subdivision_ticks`, the time between repeated attacks. |
| Amplitude tremolo | `amplitude_tremolo` object with `period_ticks` and `depth_percent`. |
| Trill | `trill` object with signed `interval_semitones` and `subdivision_ticks`. |
| Harmonic | `harmonic_technique` object with `kind` (`natural`, `artificial`, `pinch`, or `tapped`) and optional positive `touch_fret` position. |
| Picking and scraping | `pick_stroke`, `sweep_picking`, or `pick_scrape` object with `direction` (`up` or `down`). |
| Parameterless markings | Strings `palm_mute`, `tapping`, `dead_note`, `ghost_note`, `let_ring`, `staccato`, `accent`, `rasgueado`, `bass_slap`, and `bass_pop`. |
| Unsupported imported marking | `imported` object with source identifier `source`, original technique identifier `code`, and optional opaque JSON `payload`. |

Track spans support `let_ring`, `palm_mute`, `measured_vibrato`, `tremolo_picking`, `tremolo_bar`, `amplitude_tremolo`, `sweep_picking`, `pick_scrape`, `rasgueado`, and `imported`.

- Transition and grace targets must resolve to a later note in the same track and voice. The source must finish by the target onset. Links may cross measures. Same-string feasibility depends on the fingering and is left to the arrangement workflow.
- Grace `timing.on_beat` identifies an ornament at the beginning of the principal's written beat. `borrowed_ticks` records the number of ticks taken from the principal for on-beat placement or from the preceding event for before-beat placement. It may be zero and cannot exceed the grace event duration. The fields let engraving recover written durations without changing playback. Older format 2 archives may omit the object and retain their existing playback data. In that case, engraving uses the link and only recovers adjacent durations when the conventional rhythm can be inferred. The archive version stays at 2.
- Pitch points use integer cents and integer tick offsets relative to the marking's start. The first offset is zero, offsets then strictly increase, and the final point must fit within the note or span. Interpolation is linear, and the last value holds through the remainder.
- String bends use 0–2,400 cents. A bend starts at zero and rises. A pre-bend starts above zero. A release starts above zero and ends below its starting value. Bar curves allow −4,800 to +4,800 cents and must change pitch. Dive bombs must dip below both their starting and nominal pitch.
- Picking and trill subdivisions are positive and fit within their note or span. A trill interval is nonzero and its second pitch must be in range. Vibrato uses a positive period and a depth of 1–2,400 cents. Amplitude tremolo uses a positive period and a depth of 1–100 percent.
- Imported markings require nonblank source and code strings. The payload is preserved as inert JSON. Import adapters should use this representation when they encounter a technique without a native equivalent.
- Version 1 note forms `slide`, `vibrato`, `hammer_on`, `pull_off`, `{"bend":{"cents":200}}`, and `{"harmonic":{"artificial":false}}` are still accepted and preserved on resave. This retains the information present in the source file. Legacy bend amounts remain limited to 1–2,400 cents. `palm_mute` and `dead_note` retain the same forms in both versions.

## Recordings and markers

A recording has `id`, `title`, `source`, optional `duration` in milliseconds, optional legacy `markers`, optional repeat-aware `sync_markers`, optional `synchronization`, and optional `attribution`. A source is `{"youtube":{"video_id":"abcdefghijk"}}` or `{"local_audio":{"reference":{"embedded":"example.wav"}}}`. An external audio reference uses `{"local_audio":{"reference":{"external":"user-selected description or path"}}}`. The reader preserves external references as text. Embedded references must identify a listed asset.

Each legacy marker has a `position` and a nonnegative integer `timestamp` in recording milliseconds. Positions use `{"measure":{"measure":0}}`, `{"beat":{"measure":0,"beat":2}}`, or `{"note":{"note_id":"…"}}`. Measures and denominator-based beats are zero-indexed. A note position resolves to the note onset. A beat marker must fall within its actual written measure length. Resolved musical ticks and timestamps must both strictly increase within each recording, and timestamps cannot exceed a declared positive duration. Simultaneous anchors can be represented by one marker. YouTube references store an 11-character video ID with ASCII letters, digits, underscores, or hyphens.

The optional `synchronization` object contains `mode` (`quick` or `advanced`) and `quick` settings. For example, `{"mode":"quick","quick":{"offset_ms":-250,"source":"manual"}}`. The signed offset uses integer milliseconds within ±604,800,000. It is added to authored expanded score time. `source` can be `assumed`, `manual`, or `aligned`, indicating how the offset was set. A new association starts at zero with `assumed`. Files without `synchronization` retain Advanced Sync. Switching modes preserves the offset, repeat-aware anchors, and legacy markers. Older readers may ignore these Quick Sync settings and drop them if they save the project.

The optional `quick.drift` object stores `first` and `second` using the same repeat-aware position fields as Advanced Sync, signed integer `offset_delta_ms`, and the `score_timing` fingerprint of measures, repeats and authored tempo changes. With a correction, `offset_ms` is defined at the first point. The second point uses `offset_ms + offset_delta_ms`. The points must be distinct and ordered on the expanded score and imply a positive recording time scale. A changed timing fingerprint retains the fields for review and disables the correction. Earlier format 2 readers can read the project with their single-offset behavior and can drop the correction when saving. Native format 1 reading and format 2 writing remain supported.

Assisted Sync saves its confirmed points as ordinary `sync_markers`, even when `synchronization.mode` is `quick`. One point sets `quick.offset_ms`, and an eligible pair also fills `quick.drift`. Advanced uses the same stored points directly. Revising a point at the same expanded position keeps its marker ID. Drafts and Undo Last Correction are session state. Saving still uses format 2 with the existing fields, and reopening stays offline until the player is loaded explicitly.

A repeat-aware marker looks like `{"id":"24e7a071-6136-40a1-8168-1520dee2e6ee","position":{"measure":3,"offset_ticks":492,"occurrence":1},"timestamp":10800,"description":"Second pass"}`. Membership in the recording's `sync_markers` array identifies the associated recording. The ID is a nonzero project-unique UUID and stays stable across edits and saves. The description is optional, single-line and at most 512 UTF-8 bytes. The position uses a zero-based written measure, a zero-based tick offset within its actual written length, and a zero-based ordinal for appearances of that measure in the expanded playback map. The beat derives from the offset and meter denominator. For example, occurrence 1 selects the second appearance, including repeats with alternate endings. The global expanded tick and occurrence index are resolved from the score on demand. An offset equal to the measure length is valid only on the final expanded occurrence and denotes the terminal playback boundary. A timestamp may be zero and must be an exact nonnegative integer up to 2⁵³ milliseconds. Load and save validate the 4,096-anchor limit and declared duration, and require strictly increasing expanded ticks and times among the anchors of the current structure. The editor additionally checks an available video duration when adding or editing an anchor.

This is an additive format 2 extension. Formats 1 and 2 without these fields open as before. Newly edited anchors also write an optional numeric `score_structure` change detector for meter, measure lengths, written repeats and alternate endings. It excludes authored tempos, notes and mixer settings. A mismatched stamp preserves the marker for review and disables the map. Previously authored repeat-aware anchors without a stamp retain their validated coordinates. Readers before 008-B.1 can ignore the repeat-aware fields and may discard them on resave. The 008-B.1 reader may reject terminal anchors or stale positions it cannot resolve. Legacy markers have no explicit occurrence and retain their original format and validation. They remain review data until a user confirms an occurrence and time in Sync Editor. A note-based legacy anchor keeps its historical event-onset semantics. The manual selector uses written score ticks even when grace notes or articulation scheduling sound at other positions.

## Validation, compatibility, and saving

- Only regular, unencrypted, stored or deflated ZIP entries with the allowed paths are accepted. Names must be unique even when compared case-insensitively. Asset filenames are limited to 128 ASCII letters, digits, dots, underscores, and hyphens, with no leading or trailing dot or Windows device basename. Absolute paths, parent traversal, nested asset directories, inconsistent headers, and overlapping records are rejected.
- Archives are limited to 64 MiB on disk, 128 entries, and 128 MiB expanded. The manifest is limited to 1 MiB, each other JSON entry to 16 MiB, and each asset to 32 MiB. The reader checks declared entry sizes and bounds decompression. It checks the ZIP entry data and rejects malformed JSON or invalid model references.
- Files are read in place. Assets are kept as inert bytes and never extracted, opened, executed, or fetched. The format treats source URLs and external audio references as metadata. Playback and asset decoding require a later implementation.
- Missing optional fields use schema defaults. Unknown JSON fields outside an imported payload may be dropped on resave. Changes to mandatory fields, time units or the interpretation of existing data require a new format version. Unknown versions are rejected.
- Saving validates the model, writes a temporary archive beside the destination, syncs its contents, and publishes it by replacement. The preceding project remains in place if validation or writing fails. Save As delegates replacement confirmation to the native picker for the selected filename. Filesystem durability after abrupt power loss depends on the platform and storage, including directory metadata durability. Concurrent saves to a common path are last-writer-wins.

The original Open String Study fixture in `tests/native_project.rs` demonstrates multiple tracks, a seven-string guitar, meter and tempo changes, an alternate tuning, and recording markers.


## Optional SoundFont library preference

The version 2 instrument preset can carry an optional `library` string. Built-in identifiers are `fretforge-recorded-gm` and `fretforge-compact-gm`. A custom identifier is machine-local and conveys no path or asset. The existing preset program remains authoritative for MIDI bank and program selection. An absent library uses the configured default, and an unavailable library falls back to a bundled program. Readers that ignore unknown fields can still use the original program. No SF2 is fetched or loaded from a project archive.

## Channel performance extension

Format 2 tracks may carry an optional `performance` object with `source_channel` (zero-based 0–15), `source_tracks` (increasing zero-based source track indices), `source_bank` (14-bit bank), and `events` (at most 60,000). Events contain an absolute written `tick` and a `message`. Messages encode `program`, `pitch_wheel`, `pressure`, `control` with `number` and `value`, or `key_pressure` with `key` and `value`. All values are seven bits except the unsigned 14-bit pitch wheel with center 8192. Equal-tick order is significant. Performance ticks are nondecreasing and may include the score end. Notes and ties still describe gates. Pedal extension and channel modulation are derived for sound. The extension carries no SysEx, executable data, or external references.

The field is omitted when absent. Reading existing format 1 and 2 files works as before. Earlier readers can skip the optional field and lose channel data on resave. The bundled Guitar Pro and native scores require no migration.

## Arrangement instrument metadata

Format 2 alternatives can also include a full `capo` fret number (default zero) and an optional `profile` with instrument preset identifiers. The existing `tuning` stores effective sounding open pitches and playable capo-relative fret offsets. Fingerings remain a pitch-preserving map keyed by source note ID. Missing capo and profile values remain valid. Selected alternates and preferred Practice configurations are local preferences. Pitch changes are saved in a separate derived project's score.
