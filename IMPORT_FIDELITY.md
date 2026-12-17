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

Distinguish information absent in a format, parser normalization, and conversion errors. For example, ordinary MIDI note events carry pitch and channel rather than authoritative guitar string and fret. Keep the pitch and leave fingering unresolved. Preserve unsupported source effects as attributed, inert metadata where practical. Report the effect, reason, and affected location when available. Use documented substitutions only when the adapter can explain their consequences.

## Event-level checks

Compare the source, decoded events, native project, written positions and playback plan for representative passages. Check track, voice, measure and beat together with the written and sounding onsets and durations. Verify pitch, string, fret, velocity, instrument and tuning. Compare tie and grace relationships, articulation parameters, playback controller values, tempo, meter and repeat order. Assert exact values where the model supports them. Assert explicit tolerances and warning categories where conversion is approximate. Round-trip native serialization. Test that failed imports leave the active project untouched.

For unusually short performed notes, verify the raw duration and dynamic codes and the format's timebase. Compare rendered audio against an original control phrase with the same onset, gate, pitch and authored velocity, plus a control without the ornament. Measure the pre-principal signal and verify the pitch or trajectory with a reference waveform where practical. A valid event schedule alone leaves room for envelope, controller update, and voice-allocation differences. Report signal measurements separately from human listening.

Use original or redistribution-authorized encoded fixtures for parser regressions. Record their provenance and license. Add cases for extended-range instruments, altered tunings, dense chords and multiple voices, before-beat and on-beat graces, grace bends and slides, cross-bar ties, combined techniques, irregular rhythm, tempo and meter changes, repeats, malformed input, and limits as applicable to the format. A decoded-model fixture can supplement encoded input when a source writer cannot generate a case. Use an independent decoder or known byte-level expectations where practical. Keep earlier regressions when adding an adapter.

## Local inspection

Run `cargo run --locked --example inspect_import -- FILE TRACK FIRST_MEASURE LAST_MEASURE [VOICE]` for Guitar Pro. The selections are one-based and the measures refer to the written score. The trace shows decoded legacy beat and effect data, GPIF source object IDs for GPX, native playing and engraving positions, IDs and relationships, expanded attack times and pitch offsets, plus import warnings. It includes grace events whose written owner is in range and whose audio falls immediately outside it. A tie chain schedules under its attacking note's ID. The tool writes a transient native archive to check the round trip. Keep traces, comparison captures and private scores local.

Reference-based formats require object-level checks as well as event checks. Exercise shuffled tables, missing or duplicate objects, shared references, and voice slots that refer to no voice. Test the container and score layers independently with encoded bytes before comparing the musical interpretation.
