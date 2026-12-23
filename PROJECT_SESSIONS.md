# Desktop project sessions

## Ownership

The desktop shell can hold zero or more documents. A runtime `SessionId` combines an application-instance nonce and an opening sequence. The nonce also prevents egui from applying persisted widget state from a previous launch to an unrelated project. It is independent of song UUID, title and filename. `ProjectManager` stores inactive sessions in opening order. The active session has a separate field so UI code can borrow individual components together. Sessions move between slots without cloning or reloading their project data.

Each session owns its document, stable ID, authored edit revision, path, dirty flag, import report, Practice view, local audition state, selected recording, synchronization editor and tempo draft. Mixer state, recordings, attribution and markers remain in the authored project. Selected track, alternate fingering, viewport, scroll and follow state, focus, fretboard, loop, training settings, bookmarks, clock position and repeat occurrence are local. The session parks its workspace and display settings when inactive. Future Composer selections, viewports and edit history belong here. The edit revision tracks document mutations. The existing timing generation separately tracks timing-map changes for caches and capture validity.

Theme, sidebar, master gain, audio device settings, library defaults, recent projects, catalog and application dialogs remain shared. Personal preferences are captured in the session and autosaved locally. Saved projects use the canonical path for new preference entries. The previous UUID-based preferences remain readable as a fallback. Two copies with one UUID can keep separate live state and acquire separate local preference entries. Fresh unsaved songs start with their own settings. Derived scores explicitly receive compatible settings from their source.

## Activation and playback

Before a switch, the shell parks the outgoing transport at its confirmed position, drops the stream and command queue, cancels active training and count-in, and preserves the configured practice ranges. It closes settings audition and exclusive Reference Synth output. The incoming score is prepared after activation and remains paused. The score and settings audition setup worker has one pending slot per purpose. CPU preparation runs off the UI thread. CPAL stream attachment happens only when the current owner accepts the prepared result. A canceled worker can finish CPU work and discard its result without opening hardware. The audio callback path is unchanged.

Built-in SoundFonts are parsed once per process and shared immutably. Inactive sessions retain the transport timeline and view caches but hold no open stream or prepared synthesis sequence. A configured custom SoundFont may be reloaded at device preparation. CPU-side setup can clone the active song for the worker. Lazy preparation and the bounded pending slots keep ordinary switches from building an unbounded queue. Reconfiguration uses the current device and shared master settings. Workspace navigation in the same session keeps playback continuous.

There is one live browser runtime owner. Parking releases the WebView, cancels pending restoration and recording practice execution, and saves the last confirmed cue and rate. Browser completion handlers use weak references to the discarded host and uniquely identified player messages. Retaining the runtime across swaps also preserves its in-flight creation guard. The session keeps its selected association, draft positions, persisted synchronization settings and undo of an applied Assisted correction. Pending Assisted proposals need a fresh capture. An explicit load can restore the saved cue and remains subject to the official player's seek precision and readiness. Opening or activating a document does not issue a recording request.

## Background and UI isolation

- Local parsing, direct URLs, catalog provider retrieval, sidecars and import/tuning previews use the unified import worker. An activation cancels the replacement candidate, and a draining worker cannot deliver a mutation to another session. Catalog searching and its cache remain app-wide. Selecting a catalog score starts a fresh import operation.
- MIDI export captures a score snapshot on the UI thread. Activation discards an unconfirmed export, just as it cancels unconfirmed document replacement. Native file pickers and save operations are synchronous. The close or save decision names its own target ID.
- Shared tuning controls retain their draft inside the originating Practice session. Reference setup validates the runtime owner, timing generation and recording. Changing projects revokes its output and pending result.
- The Practice canvas, workspace controls and transport use the runtime ID in their egui namespace. Tempo, tuning and guide windows also have project-specific IDs. Project activation clears focus, popups and incomplete drags. Cached score geometry and previously measured positions can be reused on return. The WebView and player dock are shared facilities with per-session recording state.

## Files and shutdown

### Modification tracking and storage

An existing native file starts clean. New, imported and derived projects start unsaved. The tracker belongs to the document's runtime ID. Track volume, pan, mute, solo, preset and library record their original values when first edited. Returning those stored values to the save point clears the track edit. Other authored edits advance the document revision and remain dirty until saved. Save and Save As reset the tracker only after a successful write. The tracker compares small fields on an edit and avoids full-score comparison, serialization and hashing during UI frames.

| Storage | Settings |
|---|---|
| Native project | Song title and artist, track names and instrument definitions, explicit presets and track library routing, track volume, pan, mute and solo, tuning and capo, saved alternate arrangements, tempo, meter, notes and articulations, recording associations, Quick Sync offsets and corrections, Advanced Sync markers and applied Assisted Sync edits. Pitch-changing retuning and transposition create a separate unsaved score. |
| Per-project local preferences | Viewed track, selection of an existing alternate, speed, A–B boundaries, loop and trainer settings, metronome and count-in, bookmarks, layout, zoom and last score position. These are captured separately from the archive. |
| Application preferences | Master volume, audio device, default SoundFont and guitar program, theme, sidebar, window and video dock sizes, display defaults, preferred tuning setup and Reference Synth settings. |
| Temporary session state | Playback source, running loop and trainer, instrument audition, scroll, focus, fretboard visibility and handedness, editor drafts, and parked video cue, rate, volume and mute. |

Track selection and toggling an existing alternate are local view choices. Saving an alternate and setting a Mixer preset are authored edits. Choosing an explicit preset stores it even when its sound matches the inferred default. The Settings audition changes only its preview. Mute and solo in Practice edit the same authored mix as Mixer.

Existing Open routes look up a canonical path before reading or prompting. An existing session becomes active, including when the current session is dirty. Save and Save As target a specific ID, reject open-path collisions before writing and update title/path state only after success. Canonicalization covers ordinary Windows casing and symlink or directory aliases. Independent hard links are a known path identity limitation.

Close resolves the selected session's guard. Closing an inactive session leaves the active one alone. Closing the active session selects another paused session or returns to the empty shell. On application close, the shell prompts for each dirty document. A Discard response is deferred until the window closes, so canceling a later prompt keeps those sessions and their edits. A successful Save persists immediately. A canceled picker or failed save leaves the prompt open and preserves the affected document.

## Visible project tabs

The top row includes the FretForge application menu, the tab strip and plus button, and global search, theme and Help. The strip reserves space for the global actions and uses overflow for offscreen sessions. The selected tab has a waveform icon and a lavender top accent. The dirty dot remains independent of selection. Accessibility labels report both states. Hover recovers the full title, artist, native filename and path. Unsaved imports show a source name without the source URL. Duplicate titles receive display-only numbers in opening order in tabs, overflow, context menus and close prompts. Switching or reordering preserves those labels. Closing a duplicate can recalculate the remaining labels. A literal authored title such as `Song (2)` is reserved when numbering duplicates.

New Song, native Open, recent projects, the demo, confirmed imports and derived scores open independent tabs. A duplicate native path focuses its existing tab. Canceled or failed operations leave the roster as it was. Import previews remain modal and keep their existing cancellation behavior. The active project follows the tab's workspace and Practice state. Focus view continues to hide the header and supports tab navigation by keyboard.

Drag a tab title horizontally to reorder. The strip shows the insertion boundary, scrolls near its edges and commits the new order on release. Escape cancels a drag. Stable session IDs keep the active document and playback source attached to the correct tab when its position changes. The overflow menu lists all documents and reveals a selected tab. The plus button stays reachable.

| Shortcut | Action |
|---|---|
| Ctrl+T or Ctrl+N | Open New Song |
| Ctrl+O | Open a native project |
| Ctrl+W | Close the active tab |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab, with wraparound |
| Ctrl+1 through Ctrl+8 / Ctrl+9 | Tab by visible order / last tab |
| Ctrl+S / Ctrl+Shift+S | Save / Save As for the active document |

Tab shortcuts are suppressed during text entry and modal operations. WebView2 retains keyboard ownership when its official player has focus. The existing file and practice shortcuts use the same active project scope.

The close button and middle click target their own tab. The right-click menu can save or close an inactive document through its runtime ID, close others, close tabs to the right, or close all. Native paths can be copied and opened in File Explorer on Windows. Bulk closes collect a decision for each dirty target before removing any tab. Cancel preserves every tab, with successful saves retained. Closing the active tab selects its surviving right neighbor or the nearest surviving tab to the left. Closing the last tab returns to Home.

MIDI export labels the target and keeps an owner ID alongside the prepared bytes. Switching cancels the export dialog and any work waiting to replace the current editor context. An inactive tab close keeps the current session in place. A dirty-close prompt can remain above a visible recording. If a prompt would cover the player, the recording is parked using the existing visibility rule.

Inactive sessions hold musical and view data in memory, with no project count limit. Profile large imported arrangements before introducing cache eviction. Release inactive geometry and undo caches before considering anything that would affect unsaved work. Runtime IDs, browser objects and editing state do not change the native archive version.

## Session foundation verification

The deterministic session tests alternate between two demo copies 200 times, checking position, layout, focus, tuning via selected track, loop configuration, synchronization offset, mixer and dirty state. Other tests exercise same-UUID files, failed saves, guarded closes, pending import cancellation, player cue retention, late browser callback ownership and egui ID isolation.

Debug-build measurements over 200 warm activations per roster on the Windows test machine follow. These measurements cover session state transfer. First-time preparation, device attachment, browser startup, painting and working-set growth require separate measurements.

| Open demo projects | Median | p95 |
|---:|---:|---:|
| 1, already active | Below timer resolution | 0.1 µs |
| 5 | 4.6 µs | 6.4 µs |
| 10 | 5.5 µs | 8.2 µs |

The 008-D.1-A native tests drove the then-existing single-project controls in an isolated profile. Recording clock and callback coverage used deterministic tests. The practice renderer took 0.094 ms at p95 for 256 frames at 48 kHz, and the reference renderer took 0.0275 ms at p95 in its separate fixture.

## Visible tab verification

Native smoke tests used the built-in demo and original Harbor and Breakwater Guitar Pro fixtures. The tab bar switched and reordered by mouse, kept an inactive import dirty through a canceled close, opened the overflow menu with twenty projects, handled middle-click close and returned to Home after a guarded bulk close. The 1280 × 720 screenshot at 125% scaling keeps the selected tab visible after resizing. The existing Practice controls still crowd the score at that size. See the eight full-window screenshots in `C:\RustProjects\FretForge_UI_Design\Progress\008-D.1-B\`.

The live recording test used the original repeated metronome score and a public embedded recording. On switch to the demo tab, reports from the old player stopped. The demo played synthesis and parked when the recording tab was activated again. That activation did not load a player. After explicit loading, the official player confirmed the parked 2.172 s cue, then accepted deliberate Play and Pause. Leaving an active Reference Synth audition stopped it and did not resume the demo tab. Browser and audio state were observed programmatically. Human listening and acoustic overlap were outside the measurement.

A separate live test switched away with a recording loop active and then with the recording trainer running. On return the trainer remained stopped and the player remained unloaded. The loop handoff check did not measure a completed loop pass. Another test requested a seek to 6.500 s and switched tabs immediately. The player was able to confirm that seek before its reports stopped, so the native run did not establish a still-pending seek at switch time. Existing deterministic runner and late-callback tests cover event ordering.

Ten warm native clicks between the demo and Harbor showed the target document's compatibility status in the Windows Automation tree after 14–42 ms, about 30 ms median. The samples are measured from pointer release and include automation polling. They are a proxy for the updated app frame. They do not isolate GPU presentation, cold geometry generation or device startup.

Process memory was sampled after the native windows settled. The first roster included the demo and a small original Guitar Pro fixture. The large cases used generated 7,200-note MIDI scores. Both banks were shared across sessions.

| Native state | Private MiB | Working set MiB |
|---|---:|---:|
| One demo | 185.1 | 262.8 |
| Five small projects | 197.3 | 294.4 |
| Ten small projects | 199.8 | 296.5 |
| Twenty small projects | 204.8 | 300.5 |
| After small projects closed | 200.6 | 295.3 |
| One large score | 210.0 | 305.3 |
| Five large scores | 234.6 | 330.0 |
| After large scores closed | 211.5 | 303.0 |

These are point samples from one run. Process memory includes the renderer, allocator and shared SoundFonts. A retained working set does not measure live project allocations. Long-duration allocation growth and cold activation were outside the profiling run.

## Project state and restoration verification

008-D.1-C passed 280 default tests and 267 browser-disabled offline tests. The rerun WASAPI probe counted five loops without reported errors or underruns. The other selected audio opt-in measurements are from 008-D.1-B. Native Windows testing opened three equal-title original copies and showed that changing local speed and loop settings left them clean. Only the project edited in Mixer became dirty. Reopening the saved file retained the GM program, mute and solo. The close prompt and tooltip correctly displayed a title with apostrophes, accented Latin text and Greek.

Native WebView2 testing confirmed **Restore player** in Practice and no automatic request on tab return. After clicking it, the public metronome recording returned to the confirmed 6.500 s cue at 0.75× and 38% volume. The app stayed out of playback until another user Play action. Mute restoration is covered by saved-state and command tests. The native smoke measured volume and rate. The separate browser-disabled build confirmed synthesis and tab switching without the optional host.
