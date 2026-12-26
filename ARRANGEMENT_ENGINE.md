# Arrangement engine

Practice can create a pitch-preserving arrangement for a melodic track within the audio sequencer's limits. Conversion excludes percussion. Imported MIDI remains a performance score. Track program, channel events, written and sounding timing, note IDs, velocities and links are preserved. A saved arrangement contains an effective tuning and a map from existing note IDs to physical string and fret positions. Missing positions are shown as unresolved pitches and play normally.

## Instrument and capo

String IDs are zero-based and follow stored tuning order, including re-entrant tunings and doubled strings. An effective open pitch equals the nut pitch plus the full capo in semitones. A capo-relative fret adds its fret number to that effective open pitch. The highest usable relative fret is the instrument's fret count minus the capo location. Existing imported tunings already encode their effective sounding opens. No separate transposition is applied to imported concert pitches. The conversion accepts up to 128 strings. Practice offers bass, six-, seven- and eight-string standard and named lowered/drop profiles, plus custom pitch lists.

## Search and constraints

Each note's candidate list includes every string on which its pitch is in range from the effective open pitch to the highest playable fret. A tie chain occupies one compatible position. The engine walks onset order and uses a 16-path local beam for up to 12 written attacks within 20 ticks. It ranks fewer missing notes first, then considers active fretted span, movement of the hand center, changes of string and low or open frets. The preferred span is a cost, with wide positions reported rather than treated as a hard reach limit. String reservations carry forward across search batches. A final pass checks expanded sounding playback order, including repeat jumps. Pedal, let-ring and other sounding extensions can conservatively leave more notes unresolved.

Authored hammer-on, pull-off, slide and grace links constrain connected positions to the same string when the search can place them. Links whose fingering is missing remain in the source score and appear in the report. The solver adds no technique links to MIDI. An incompatible or out-of-range note has no physical fingering. No note is deleted or shortened. Search is local and bounded. Very dense chords or long passages requiring lookahead can have more unresolved positions than a hand-arranged transcription. The engine does not model fingers, partial capos, independent bend reach, picking patterns, or a global performance difficulty score.

## Practice and saved projects

A pitch-preserving preview projects the track's fingerings for tablature and fretboard. A pitch-changing preview displays the number of changed pitches and examples before opening a derived project. It does not change the score or restart audio. Apply creates a named alternate and marks the project dirty. Open the Practice tuning menu to restore Original, select a saved alternate or launch the editor. Active choices and the preferred Practice configuration are local. The archived arrangement remains portable. The optional clean guitar preset is an explicit sound change and uses the existing mixer update.

Keeping original frets requires a complete source fingering and the same string count. Changing pitch at those positions, or explicitly transposing and rearranging, creates a separate unsaved project using the existing replacement guard. The derived project retains stable note IDs, timing, channel data, other tracks and recording references. Alternatives for the changed track are cleared in the copy because they describe the old pitches. Practice position, loops and bookmarks carry into the copy. Playback starts paused with a new sequence. An attached recording still has the original pitches.

## MIDI readability and measurements

In readable MIDI mode, distinct overlapping attacks within 20 ticks can share a visual column inside a beat. Near-conventional gates can use a glyph marked ≈. Ambiguous gates display ≈ and keep the exact duration in the tooltip. The Display menu can restore exact tick labels and separate columns. It never quantizes the notes, changes their seek targets or infers tuplets. Guitar Pro notation is unaffected.

The development debug build assigned a 4,000-note eight-string melody in roughly 39–43 ms. The first locally available melodic track contained 978 notes and took about 39–42 ms per conversion. Six-string E standard assigned 975, while seven-string B standard and Drop A each assigned 978. The source remained unchanged and each generated arrangement passed project validation. All assignment runs outside the audio callback.

Milestone 006-C.1 delivers the foundational Milestone 008 controls for working with instrument profiles, capos, tuning and transposition in Practice. It brings forward Milestone 009's pitch-preserving position enumeration, bounded passage assignment, unresolved-note reports and alternate arrangements. Advanced technique-aware optimization and composition editing remain future work.

## Import preview

Unified Import Song can preview and save a pitch-preserving alternate for one selected melodic MIDI track. It uses the same target tuning editor and solver as Practice and shows unresolved notes before confirmation. Other selected tracks keep their original view and sound. Practice can add or switch arrangements after import.
