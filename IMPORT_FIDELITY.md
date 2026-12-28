# Import fidelity

An importer is ready when it can explain and verify the musical events it produces. Apply this standard to every local format adapter and to community or authorized online providers that supply scores. A provider handles access and provenance. The format adapter interprets the source and returns a validated FretForge project and compatibility report.

## Adapter documentation

Record the format dialects and versions accepted, the parser dependency and pinned version (or the in-tree reader), and any normalization or losses before conversion. Document the following for each dialect.

| Area | Required details |
| --- | --- |
| Timing | Source unit, origin, rounding, written onsets and durations, performed gates, tempo and meter, and measure-boundary preservation |
| Pitch and instrument | Pitch units and origin, string numbering and tuning order, fret and capo conventions, instrument programs and percussion mapping |
| Note relationships | Source semantics and matching rules for ties, grace notes, hammer-ons, pull-offs, connected slides, one-sided slides, and other articulations |
| Score structure | Voice mapping, pickups, repeats and endings, navigation, tuplet ratios and grouping, and any unavailable data |
| Compatibility | Unsupported features, approximations, diagnostics, resource limits, validation, and the fixtures used to verify the adapter |

Use each format's own semantics. Keep written and sounding timing explicit when they differ. Preserve distinct events, stable references, source pitches and authoritative fingerings. Real ties must have compatible pitches and context. Grace notes remain ornaments of their principal notes. Connected slides require source evidence and a validated destination. Store repeat structure once so the transport expands it once. Keep rendering decisions independent of source timing and scheduling.

Distinguish information absent in a format, parser normalization, and conversion errors. For example, ordinary MIDI note events carry pitch and channel rather than authoritative guitar string and fret. Keep the pitch. The MIDI importer leaves fingering unresolved, and the import workflow then calculates positions for every melodic part (requested 2026-12-28). Preserve unsupported source effects as attributed, inert metadata where practical. Report the effect, reason, and affected location when available. Use documented substitutions only when the adapter can explain their consequences.

## Event-level checks

Compare the source, decoded events, native project, written positions and playback plan for representative passages. Check track, voice, measure and beat together with the written and sounding onsets and durations. Verify pitch, string, fret, velocity, instrument and tuning. Compare tie and grace relationships, articulation parameters, playback controller values, tempo, meter and repeat order. Assert exact values where the model supports them. Assert explicit tolerances and warning categories where conversion is approximate. Round-trip native serialization. Test that failed imports leave the active project untouched.

For unusually short performed notes, verify the raw duration and dynamic codes and the format's timebase. Compare rendered audio against an original control phrase with the same onset, gate, pitch and authored velocity, plus a control without the ornament. Measure the pre-principal signal and verify the pitch or trajectory with a reference waveform where practical. A valid event schedule alone leaves room for envelope, controller update, and voice-allocation differences. Report signal measurements separately from human listening.

Use original or redistribution-authorized encoded fixtures for parser regressions. Record their provenance and license. Add cases for extended-range instruments, altered tunings, dense chords and multiple voices, before-beat and on-beat graces, grace bends and slides, cross-bar ties, combined techniques, irregular rhythm, tempo and meter changes, repeats, malformed input, and limits as applicable to the format. A decoded-model fixture can supplement encoded input when a source writer cannot generate a case. Use an independent decoder or known byte-level expectations where practical. Keep earlier regressions when adding an adapter.

## Local inspection

Run `cargo run --locked --example inspect_import -- FILE TRACK FIRST_MEASURE LAST_MEASURE [VOICE]` for Guitar Pro or Standard MIDI Files. The selections are one-based and the measures refer to the written score. The trace shows decoded legacy beat and effect data, GPIF beat, rhythm and note IDs for GPX and ZIP scores, raw note fields, staff and instrument source identifiers, native playing and engraving positions, relationships, expanded attacks and pitch offsets, and warnings. It includes grace events whose written owner is in range and whose audio falls immediately outside it. A tie chain schedules under its attacking note's ID. The tool writes a transient native archive to check the round trip. Keep traces, comparison captures and private scores local.

Reference-based formats require object-level checks as well as event checks. Exercise shuffled tables, missing or duplicate objects, shared references, and voice slots that refer to no voice. Test the container and score layers independently with encoded bytes before comparing the musical interpretation.

Compare common musical features across encoded dialects by normalizing identity and units. Use authored open pitch with fret and string where the source numbering differs, and normalize tempo units and written and sounding timebases before comparing timelines. Keep fixtures for features specific to a dialect and independently encoded examples. Record editor or exporter versions and distinguish a real format archive produced by a third-party writer from an export tested in the original editor. Compare staff assignments, concert versus displayed pitch, capo application and authored initial sound before comparing audio. Inspect embedded media and synchronization through inert metadata and preserve only the supported musical events in the native project.

Compare exact source ratios and cumulative boundaries before rounding. Identify each reliable tuplet's voice, written span, nominal values and complete event membership, including rests. Diagnose ambiguous grouping. Validate pickups against explicit source intent and voice timelines. Verify pass-dependent endings by comparing expanded order while retaining each written measure. Preserve unsupported navigation and swing as inert metadata. Confirm bend units against an independent reference or byte-level fixture and document any precision lost at the parser boundary.

## MIDI event comparisons

Record the actual SMF type, PPQ, physical tracks, channel and port assumptions. Test absolute source ticks, velocity-zero release, FIFO overlap, channel-wide scope, raw gate versus pedal-extended release, and keyboard/drum pitch without guitar fingering. Compare native and serialized channel state, the bend-range RPN and off-grid timing. The source trace includes the raw attack and release ticks, velocities, and the stable UUID of the first native tied segment. Report unavailable timing, tuning and fingering information explicitly. Do not reproduce arbitrary SysEx on playback or export.

For export checks, compare normalized scheduled events and conductor data against the reimported performance. Include an actual native edit before exporting, and test independent bend allocation, tempo restoration, and capacity failure. Keep DAW observations distinct from offline render and parser verification. [MIDI fixture and adapter rules](IMPORTERS.md#standard-midi-files).

## Calculated fingerings and readable rhythm

Always compare MIDI pitch, note IDs, timing, control events and articulation links against the original score before and after a pitch-preserving arrangement. Derived physical positions are optional and are identified as calculated. The MIDI visual grouping can use closely spaced columns and tentative rhythm glyphs. Exact tick tooltips and playback refer to the original event timing. Test any pitch-changing option as a separate derived score.

## Candidate selection regression

Direct HTTPS retrieval and local reads share the candidate, decoder and conversion rules. Compare normalized native musical graphs for identical encoded inputs. Cover timings, repeated measures and endings, tuplets, string and fret information, articulation references and MIDI controller data. Ignore independently generated UUID values while preserving their relationships. A filename hint or MIME type must never override content validation. Test provider-specific access and provenance separately from musical conversion. Use a [controlled transport or isolated fixture server](ONLINE_IMPORT.md) and keep private URLs and credentials out of traces and native attribution.

Validate the complete candidate before preview and the selected project before replacement. Remove tracks as units and preserve the shared time map and remaining note IDs, ties and effects. A selected MIDI channel retains all contributing physical-track controller state. Source diagnostics keep original locations after selection. Test cancellation and failed decoding before replacement, and perform pitch-preserving MIDI arrangement through the shared solver.

## Songsterr revisions

Compare the source whole-note fraction and authored written rhythm to cumulative native boundaries and the scheduled event gate. Songsterr fractions already include tuplet scaling. Check the high-string-first source index and effective capo before assigning concert pitch. For drum parts, the source fret field can carry a MIDI percussion key. Explicit MIDI pitch takes precedence over a conflicting inferred fingering. Verify sounding-versus-written grace placement, bend curve units, same-string link adjacency, repeat passes and part/revision identity. Keep unresolved source metadata in compatibility warnings and retain supported inert effect details where possible. Synthetic tests must use the actual revision and bundle JSON fields without retrieving private or copyrighted scores.
