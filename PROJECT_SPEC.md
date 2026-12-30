# FretForge project specification

FretForge is a standalone, free and open-source guitar tablature, composition, and practice workstation, licensed under the GNU GPL, version 3 or later. The first public release target is v0.1.0, developed through internal milestones.

## Desktop application

Use stable Rust, egui, and eframe on Windows 10 and 11 first, with platform-independent modules where practical. Core workflows operate offline and require zero accounts, subscriptions, telemetry, or centralized services. Use coordinated dark slate and light palettes, lavender interaction accents, and distinct green playback, blue synchronization and amber marker roles. Share local Inter typography, scalable vector icons, spacing and control styles while keeping tablature metrics and zoom independent. Provide keyboard focus, readable help and reduced motion. See [UI_DESIGN.md](UI_DESIGN.md).

The single-row header combines the FretForge application menu, project tabs, song search, theme and offline Help. The application menu groups New Song, Open Project and Recent, Import Song, Save Project, Save As, Export MIDI, close commands, Settings and Exit. It uses existing shortcuts and document guards. The collapsible icon rail provides Home, Library, Community, Practice, Composer, Mixer, Sync Editor, and Settings. Keep accessible labels and tooltips in both rail modes. Maintain the active song and transport state when switching workspaces. Save application preferences separately from projects.

Open documents have independently reorderable tabs with stable runtime identities, editing state, playback positions and per-project settings. New and confirmed open or import operations add a tab. The shared audio output and optional recording host belong to the active session. Switching sessions stops the outgoing sources and restores the incoming session paused. Native Open focuses an already open file, Save As checks other open paths, and single-tab, bulk and shutdown guards target individual dirty documents. Closing the last tab returns to Home. See [PROJECT_SESSIONS.md](PROJECT_SESSIONS.md) and [UI_DESIGN.md](UI_DESIGN.md).

## Musical model

Keep the model independent of external providers, the GUI, and storage formats. Represent musical pitch independently from physical string and fret positions. Support arbitrary string counts, fret counts, custom tunings, durations, polyphony, tempo maps, time signatures, instruments, measures, rests, and guitar articulations.

Expose guitar and bass performance markings as shared musical data for notation, editing, arrangement, and playback. Support concurrent note markings, explicit transitions and grace-note targets using stable note IDs, and track-wide spans across notes, beats, and measures. Preserve bends and bar modulation as pitch curves and repeated picking as rhythmic subdivisions. Store amplitude tremolo independently. Preserve unsupported import markings as attributed opaque data where practical. PROJECT_FORMAT.md specifies the technique list and validation rules.

## Imports and projects

Use an independent adapter per provider, with local files and direct file URLs alongside potential Ultimate Guitar, GTPTabs, GuitarProTabs, and community repository adapters. Use permitted access and respect authentication and paid access restrictions. Support Guitar Pro formats including GP5 and GPX, MIDI, and MusicXML where practical. Core operation must remain independent of providers.

All score adapters follow [IMPORT_FIDELITY.md](IMPORT_FIDELITY.md) for source semantics, diagnostics and event-level verification. Provider access and source-format conversion are separate responsibilities.

The provisional .ffsong format is a versioned, documented ZIP container with structured JSON and optional authorized assets. Preserve musical content, metadata, tracks, contributor attribution, licensing, mixer settings, tunings, alternative arrangements, recording references, and synchronization markers. Design for portable peer-to-peer sharing. Apply size limits, reject unsafe paths, validate schemas, and never execute project content.

## Practice and sound

Render dark-mode tablature and standard notation in horizontal and multiline layouts with zoom and accessibility settings. Provide a smooth green cursor, measure highlighting, automatic scrolling, click-to-seek, transport controls, variable speed, A-B loops, a metronome, count-in, and per-track volume, pan, mute, and solo.

Milestone 004 adds native SoundFont synthesis through RustySynth and CPAL. Practice defaults to synthesized playback when a usable device and bank are available, with silent preview available as a mode and fallback. The built-in original GM-compatible bank supplies offline instruments, and Settings supports explicitly selected local SF2 banks. Mixer controls persist track volume, pan, mute, solo, and instrument assignments using the existing project fields. Master level and audio-device preferences are local.

Track mixer and routing edits mark their own project dirty when stored values change. Returning those values to the save point clears the track edit. Practice speed, loop boundaries, trainer settings and bookmarks stay local. Duplicate tab labels distinguish open copies without changing the authored title. See [PROJECT_SESSIONS.md](PROJECT_SESSIONS.md).

Milestone 003 delivers native tablature in Practice, including measured multiline wrapping and continuous horizontal scrolling, rhythm and technique visibility, high-contrast notation, and a searchable offline notation guide. Conventional marks and labeled fallbacks share the same symbol vocabulary. Technique spans and note links carry continuation marks at system boundaries. Simplified and hidden notation settings preserve the underlying score.

For example, hammer-on and pull-off links use H and P over a curved connector. The symbols are drawn from FretForge's own vector geometry. [Dorico hammer-on and pull-off notation reference](https://www.steinberg.help/r/dorico-pro/6.2/en/dorico/topics/notation_reference/notation_reference_guitar_techniques/notation_reference_guitar_hammer_on_pull_off_c.html)

Practice interprets the selected track, measures and caches its geometry, and paints the visible score. Zoom and changes to wrapped viewport width preserve an approximate measure anchor. Fingering is mapped from the original string index into rows ordered by open pitch. Unresolved notes display pitch labels beneath the staff and never receive synthesized fret numbers.

Both playback modes follow the tempo map and expanded repeat order, preserving the written score. Explicit pickup measures can be shorter than their nominal meter. The written measure number stays unchanged and Practice labels the opening pickup. Alternate endings show their written pass numbers, and playback visits only the measures applicable to the active repeat pass. Imported advanced directions and swing are preserved as inert written metadata. Silent preview uses a monotonic elapsed-time anchor. Synthesized playback derives position from rendered samples and estimated device presentation timing. The renderer consumes the shared written position for the current playback occurrence.

The format uses 480 ticks per quarter note. Importers accumulate exact rational written rhythms per voice and bar, then round cumulative boundaries to the playback grid. Explicit tuplet groups store their ratio, voice, written values and event references. Practice draws brackets and rhythmic symbols from those fields. Unsupported grouping retains timing and appears in import diagnostics. Full standard notation remains future work.

The original CC0 demo Copper Switchyard (the open CAGED chords and an A minor pentatonic scale) is packaged as a format 2 project and opens from Home through the normal unsaved-project guard.

The audio engine uses separate melodic MIDI channels to keep simultaneous bends independent. It sequences supported techniques and approximates others with gate, velocity, and control changes. SoundFonts vary by bank and the bundled bank lacks technique-specific recordings. Plan articulation-aware samples, richer effects, and plugins. [Audio engine architecture and limits](AUDIO_ENGINE.md)

## Composition and arrangement

Synchronize tablature, notation, and piano-roll editing. Composer has a panel that finds chords and scales by name, shows playable chord shapes for the current tuning, inserts them, and marks scales on the fretboard. It lists the chords of the key at the cursor and names the chord or interval of the selected notes. Chords and scale positions can be dragged onto the score or the piano roll. It steps through scale positions and inserts them as notes. Support note editing, quantization, chords, rests, velocities, techniques, undo/redo, and MIDI import/export. Enable FL Studio MIDI to become playable guitar tablature.

Provide a dedicated articulation toolbar, context menus, and configurable keyboard shortcuts to add, remove, and customize note markings, links, curves, and spans.

Support six-, seven-, eight-, and other string counts with standard, drop, and custom tunings. Keep pitch-preserving fingering conversion, transposition, and retuning distinct. Surface infeasible passages and give users control over alternatives. Preserve pitches and notes unless the user explicitly requests a change. Later optimization should consider fret span, hand motion, string availability, overlapping notes, and chord feasibility.

Preserve techniques and their note references during tuning conversion and optimization. Flag physically impractical results such as a hammer-on, pull-off, or slide mapped across different strings and keep the marking available for user-directed correction.

## Recordings and community

Milestone 008-A.1 supplies the optional Windows WebView2 player in Sync Editor. In 008-A.2 the shared transport selects synthesized, silent, or YouTube playback. Recording mode retains playback across workspaces and uses confirmed player time, rate and state. A project can save, replace or remove a normalized YouTube association and explicitly load it for playback through the official player controls. Loading does not add markers or move the score transport. Offline project management and synthesis remain available without WebView2. See [VIDEO_ENGINE.md](VIDEO_ENGINE.md).

New YouTube associations default to Quick Sync with an explicitly assumed zero offset. The signed offset applies to authored expanded score time and can be adjusted in Practice or Sync Editor while video plays. The user can use a confirmed video timestamp to align the song start or a selected score occurrence. Advanced Sync retains a separate manual marker set for each recording. Choose a written measure, beat, tick and expanded occurrence, then capture fresh confirmed YouTube time or enter it precisely offline. Markers can be edited, removed or used to jump explicitly on both timelines. Native files preserve their identities and validate chronological order and recording duration. Older imported markers stay available for review until their occurrence is confirmed. Milestone 008-B.2 uses two or more validated anchors to map authored expanded score seconds and recording time in both directions. Within coverage, either synchronization mode uses the confirmed video clock to drive the green cursor, beat and measure indicators, and automatic scrolling. The cursor freezes or becomes unavailable when timing is uncertain. Full coverage includes start and terminal score anchors. Practice can seek through the active recording map from a note, rest or empty beat. Two-point Quick Sync correction handles a uniform tempo difference while Advanced Sync preserves independent anchors and a track-selectable tablature preview. [Marker workflow](VIDEO_ENGINE.md#advanced-sync-markers)

Share native projects directly and eventually browse user-configured community repositories without requiring a central service.

Practice offers Automatic Sync for YouTube recordings on Windows. It plays the video once, listens without saving sound, matches it to the score and suggests Advanced Sync markers. The user checks, previews and applies them, and one step undoes them.

Practice offers an Assisted Sync correction mode for paused recordings. A score click selects a written position and leaves playback in place. The user chooses the repeat occurrence if needed, reviews the proposed adjustment, then applies it or cancels. Confirmed points use the existing Quick Sync and Advanced Sync maps. A correction preserves other markers and authored tempo, supports session undo, and marks the project unsaved. [Assisted Sync workflow](VIDEO_ENGINE.md#assisted-sync-in-practice)

Milestone 008-C.3 adds Reference Synth in Practice and Sync Editor. Pause the associated player at a confirmed in-coverage time and explicitly audition the local tracked score at that cue. The app releases the WebView during the audition. Return to recording reopens the cue paused. Reference scope, gain, mute and latency compensation are local preferences. The score, Mixer and synchronization settings keep their saved values. [Reference Synth](VIDEO_ENGINE.md#reference-synth-comparison)

Milestone 008-C.2 adds synchronized recording loops to the existing A–B section in Practice. Boundaries are stored in expanded score ticks with an exclusive B. They map through the current recording synchronization and require coverage and a minimum 1.5 seconds of playback at the fastest selected rate. The trainer shows the supported progression before starting, counts confirmed complete traversals, and supports rests and a visual count-in. Loop and trainer preferences live alongside other personal Practice settings. [Recording practice](VIDEO_ENGINE.md#synchronized-recording-practice)

Recording practice requires the entire mapped loop to fit the selected synchronization map and recording duration. An individual seek within partial Advanced Sync coverage can succeed even when a longer loop reaches beyond its anchors. Actual loop landings depend on YouTube report cadence, keyframes and buffering. [Coverage and verification](HANDOFF.md#008-c2-synchronized-recording-practice)

## Milestone 002 implementation notes

The composition uses 480 integer ticks per quarter note and UUIDs for project, song, track, note, arrangement, and recording identity. Alternative arrangements refer to existing notes. Recording timestamps use independent integer milliseconds.

The desktop supports project creation, native open/save, Save As, close confirmation, and a recent-project list. Project data is available across workspaces. See PROJECT_FORMAT.md for archive layout, data ownership, validation, and limitations.

FretForge retains native window decorations. The pinned eframe version exposes a window-builder hook, and its underlying winit supports native Windows theme selection. The egui viewport API in this version offers no runtime decoration-theme command. The title bar therefore follows the system while the app theme changes the client area.

## Instrument playback refinement

Ship a sampled General MIDI default with a documented asset chain and retain Compact GM for lightweight offline playback. Settings manages the bundled choices and one local custom SF2 at a time, and provides a shared original guitar/bass audition. A track can prefer a library independently of its program. Live preset changes take effect on new attacks, while existing notes finish normally. Returning to Practice during playback resumes following when enabled and keeps the shared transport position.


## Advanced Practice

The shared playback bar is fixed to the bottom while any document is open and remains available across workspaces and in Focus view. Its local timeline follows authored elapsed time in expanded repeat order. The terminal expanded boundary gives authored score duration at 100%. Effective duration divides that value by the selected speed and excludes count-in and loop rests. Unsupported navigation can affect duration. Speed presets span 25% to 200%, with finer numeric adjustment and effective quarter-note tempo shown in the musical position display and its help. The recording timeline displays media time and the player's confirmed supported rates. A recording must be explicitly loaded or restored. The bar exposes volume, mute, practice shortcuts, status and import reports, and Sync Editor continues to show authored score and recording durations separately.

Use **A–B loop and training** to set A and B from the selection or cursor, enter written ticks, or enable **Select on tab** and click two positions or drag across notes and beats. The amber underline shows the written region. **Loop measure**, **Loop section**, and **Loop song** supply complete ranges. B is exclusive. A uses the current or nearest occurrence of the written start. B uses the first occurrence of the measure containing the last included tick at or after A. Any intervening repeat jumps play in expanded order. Selecting the full written range covers all expanded playback. Enabled loops shorter than 8 ms at 100% are rejected.

The trainer works with an enabled synthesized loop. Start or restart initializes the selected speed, target, increment and repetitions. The shared Pause and Play controls suspend and resume. A seek into the middle or a pause mid-pass invalidates that pass for training. Playback of a fresh full pass counts at B. Stop returns to the beginning and preserves the trainer's completed stages. Manual speed changes, changing loop boundaries or toggling the loop cancel training. Editing the trainer's stage settings takes effect on restart. The loop's rest setting applies to the next wrap. At the target, the trainer either continues with that speed or pauses at B after the configured repetitions.

Metronome and count-in settings open from the Practice toolbar. Compound meters such as 6/8 use dotted-quarter pulses, with optional denominator subdivisions. Simple meters use denominator beats and optional half-beat subdivisions. Count-in can precede starting and resuming. Loops have their own count-in before each repeat, shared by every playback source and set to one measure by default. The separate seek option defaults on when a duration is configured and holds the resolved position after a manual score or timeline seek during playback. Synth generates clicks at the destination tempo and meter scaled by playback speed. Silent practice shows a visual seek count. YouTube can show a visual count after a paused cue is confirmed within synchronization coverage. Seeking while paused preserves the paused state.

Practice bookmarks are local and keyed by project UUID. A point bookmark can refer to a selected note UUID or a written tick. A range bookmark captures the active loop. Bookmarks also store a name, notes, speed, and optional track. Note UUIDs follow moved notes and become unavailable when those notes are removed. Numeric positions are validated against score length. Edits that leave a tick in range can change the music at that location. Last track, written position and compatible repeat occurrence, speed, loop, layout, zoom, metronome and count-in settings restore without starting audio. Shared section markers remain directly available from the score.

The optional fretboard at the bottom of Practice and Composer uses the displayed instrument's string order, tuning, and fret count. It draws open strings, chord fingerings, optional upcoming notes, and unresolved-note feedback. It can mirror frets for left-handed players, put the lowest string at the top, number the frets, and show each note's fret or name. A narrow fretboard follows the notes. In Practice it follows Synth, Silent or a synced recording. Focus view hides navigation and advanced controls while retaining the transport and tablature.

| Shortcut | Practice action |
| --- | --- |
| Space | Play or pause |
| Left / Right | Previous or next beat in expanded order |
| Ctrl+Left / Ctrl+Right | Previous or next measure occurrence |
| L | Toggle looping |
| A / B | Set the respective boundary at the current written position |
| M / C | Toggle the synthesized metronome or the current source’s count-in duration |
| Escape | Close the notation guide or exit Focus view |

Practice shortcuts yield to text and numeric editors and project dialogs.

## Guitar Pro import foundation

Import Song accepts local GP3, GP4, GP5, GP6 GPX, and supported GP7 and GP8 ZIP scores. It creates a validated unsaved project through the project replacement guard. Modern scores resolve master bars, staff slots, voices, beats, rhythms and notes using GPIF references. Each explicit staff of a multi-staff GP7 or GP8 track receives its own native track. The compatibility report includes the format version when available, original instrument configuration, conversion warnings, and any skipped embedded recordings or other assets. Recording metadata remains inert. Practice and audio use the usual native project pipeline. See [IMPORTERS.md](IMPORTERS.md) for the compatibility matrix.

## Note-anchored engraving and horizontal following

Tablature resolves linked note UUIDs to measured fret rectangles. Slides draw between fret edges, with a slur marking legato slides. Hammer-ons and pull-offs draw labeled arcs. Ties curve above the upper strings and below the lower ones. Wrapped systems carry continuations on the corresponding strings. Bend arrows rise from the fret to above the strings, and slide-in and slide-out marks sit next to it. Marks that last, such as vibrato, whammy bar and palm mute, are drawn once above the music. Bend labels express whole-tone amounts, and tooltips show cents. Unresolved fingerings can use an auxiliary lane.

Horizontal following projects the current fractional playback tick through cached notation geometry. The default anchor is 25% of the score viewport after fixed string labels. Scrolling clamps at the score edges and jumps to the destination after seeks, repeat jumps, and loop boundaries. Default horizontal following adds no time easing or new clock. Continuous following and its anchor are local display preferences. Manual browsing suspends following, and Resume Following and Practice reentry during playback restore it when enabled. Wrapped following keeps its existing behavior.

## Legacy grace and source-effect display

Supported embedded Guitar Pro grace notes become small timed fret glyphs linked to their principal notes. Native ties remain distinct from hammer and pull links. Unsupported source effects use an **FX** label with original parameters, the conversion reason, and note location in the tooltip. Display preferences can hide FX independently. A pitch preceded by a question mark on the unresolved-note lane indicates missing fingering.

The written tablature derives grace ownership from principal note IDs. It gives graces compact, individually selectable glyphs at 65% scale immediately before the principal, including across sounding barlines. Note clicks still seek to the sounding onset. A cross-bar tie continuation uses a parenthesized fret and a tie arc. Its tooltip identifies the sustain. Written durations drive rhythmic glyphs and voice-specific beams, including compound-meter pulses. A local display setting shows tempo and meter only at changes and system starts. The renderer draws its own quarter-note tempo symbol.

## Local MIDI workflow

Import Song accepts Standard MIDI File type 0 and 1 with a positive metrical PPQ division. The preview identifies the source format, PPQ, tracks, channels, tempo and meter data, and conversion limits. MIDI supplies sounding pitches and note gates. It leaves fretted notes unassigned and shows non-fretted MIDI instruments in a pitch and rhythm view. Imported scores open unsaved in the existing project and practice workflow.

Export MIDI writes a new type 1 file using the expanded score at its authored tempo. The preview shows the track and attack counts and applicable compatibility warnings. Export preserves native save state and rejects existing output paths. See [MIDI conversion and performance export](IMPORTERS.md#standard-midi-files).

## Practice instrument and tuning controls

Practice uses one toolbar for the displayed track, effective tuning, authored mute and solo, practice tools, recording synchronization and view settings. The project tab identifies the song. Tuning details are available on hover. The tuning button opens the Instrument and tuning window, which lists saved arrangements and shows the result of every change at once. For a track without strings, it converts the track to guitar tablature, with six-string E standard as the initial default and local preferences available after use. Named pitch-preserving alternates drive tablature and the fretboard without changing the source or audio clock. Retuning at the old fret positions and explicit transposition create a separate unsaved score. Exact MIDI timing remains available alongside the default readable visual approximation. See [Arrangement engine](ARRANGEMENT_ENGINE.md).

## Unified Import Song

The Home and global Import Song actions open a single preview workflow for local Guitar Pro and Standard MIDI files. Users can choose or drop one file, inspect the score and compatibility details, and select instrument tracks before confirmation. A selected melodic MIDI track can receive a pitch-preserving guitar arrangement. The result opens in Practice as an unsaved native project. Open Project retains the normal .ffsong workflow and save path.

The source registry separates input capabilities from score decoding. Local music files and authorized direct HTTPS links to Guitar Pro and MIDI files use the same validated candidate, preview, track selection and confirmation. Direct retrieval requires an explicit download action and runs on the bounded background worker. Provider candidates and community sources remain unavailable. See [online import policy and limits](ONLINE_IMPORT.md).

Milestones 007-B.1 and 007-B.2 added local Songsterr JSON import. The user had all Songsterr search and import removed on 2026-12-29. Milestone 008 retains authorized YouTube playback and synchronization editing. [Reason](ONLINE_IMPORT.md#songsterr).

Milestone 007-C.1 adds native, explicitly triggered catalog search with independent source capabilities. In 007-C.2, **Find Songs Online** opens a shared search window from Home, Library and Import Song. It supports track-scoped instrument, tuning, string count and difficulty filters, provider and table sorting, track inspection, and explicit source navigation. The cancellable coordinator publishes each provider's results independently and preserves distinct revisions. Search preferences stay local, and catalog operations do not replace the project or alter its transport. Results with an authorized score adapter can open the existing import preview. Milestone 007-C.3 adds GuitarProTabs.org public catalog and tuning collections, distinct arrangements, and individually selected Guitar Pro downloads through the same preview. Import Song accepts GuitarProTabs.org song and arrangement pages. [Catalog contract](ONLINE_IMPORT.md#catalog-search).
