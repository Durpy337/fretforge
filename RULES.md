# FretForge — Standing Project Instructions

These instructions combine the user's explicit project requirements with the development practices agreed upon throughout FretForge's development. Treat the permanent rules separately from future feature requirements. Consult the current repository documentation and handoff before starting a milestone.

## 1. Core project requirements

- FretForge must remain a free, open-source, standalone desktop application.
- Rust must remain the primary programming language.
- Continue using the existing native egui/eframe architecture unless a major technical limitation justifies reconsidering it.
- Windows 10 and Windows 11 are the primary target platforms.
- Core functionality must work offline without requiring an account, subscription or internet connection.
- Online services should supplement the application rather than become mandatory dependencies.
- Users should be able to create, save and share native `.ffsong` project files independently of FretForge's website or any third-party service.
- Prioritize ease of use for beginners while retaining advanced functionality for experienced musicians.
- Avoid unnecessarily complicated workflows when a simpler solution provides the same functionality.
- Maintain FretForge's own visual identity.

## 2. Development workflow

- Develop the application through clearly defined, numbered milestones.
- Break larger milestones into smaller sub-milestones where appropriate.
- Avoid attempting too many unrelated features in one implementation request.
- Consider the user's five-hour and weekly usage allowances when determining the scope of a milestone.
- Provide implementation prompts that can be copied directly into the coding agent in RustRover.
- Perform relevant research before implementing complicated new features.
- Investigate existing open-source libraries and reference implementations before reinventing established solutions.
- Explain noteworthy dependencies, implementation decisions and limitations.
- Do not implement unrelated features without approval.
- Do not unnecessarily repeat completed work, audits or research.
- Fix confirmed regressions before building additional functionality on top of them.
- Preserve all existing working functionality during subsequent implementations.
- Do not advance past a milestone requiring visual review or user testing until that review has taken place.
- If the user reports a bug, investigate the underlying cause rather than applying an arbitrary workaround.

## 3. Documentation and continuity

The repository's documentation must remain current throughout development.

| File | Purpose |
|---|---|
| `AGENTS.md` | Standing instructions for coding agents |
| `HANDOFF.md` | Current development status and continuation instructions |
| `PROJECT_SPEC.md` | Application requirements and architecture |
| `ROADMAP.md` | Planned and completed milestones |
| `CHANGELOG.md` | Development history |
| `PROJECT_FORMAT.md` | Native project format and compatibility |
| `UI_DESIGN.md` | Approved design system and interface requirements |
| `PROJECT_SESSIONS.md` | Multiple-project architecture |
| `AUDIO_ENGINE.md` | Audio synthesis and playback architecture |
| `VIDEO_ENGINE.md` | YouTube integration and synchronization |
| `ARRANGEMENT_ENGINE.md` | Fingering and tuning conversion |
| `IMPORTERS.md` | Supported import formats |
| `IMPORT_FIDELITY.md` | Musical conversion accuracy requirements |
| `ONLINE_IMPORT.md` | Online provider architecture |

### Mandatory handoff practices

- Read `AGENTS.md` and `HANDOFF.md` before beginning implementation.
- Update `HANDOFF.md` regularly, including during unfinished milestones.
- Document completed work, pending work, known defects and verification results.
- Record the next recommended stage.
- If a usage limit interrupts development, continue from the existing source code and handoff.
- Do not blindly restart an interrupted milestone.
- The actual repository and current documentation take precedence over historical conversation summaries.
- Ensure another coding agent can continue the project without needing the original conversation.

## 4. Git and backup rules

- Create checkpoints after significant, verified milestones.
- Create checkpoints before undertaking major architectural changes or UI overhauls.
- Inspect the working tree and staging area before modifying files.
- Preserve inherited, uncommitted work from earlier milestones.
- Prepare an exact file list and proposed commit message before committing.
- Obtain explicit user approval before staging, committing or creating checkpoint tags.
- Use annotated local tags for major checkpoints where appropriate.
- Do not push changes to a remote repository without permission.
- Do not merge development branches automatically.
- Do not rewrite existing Git history or remove previous checkpoints.
- Do not modify or overwrite approved executable backups.
- Verify backup checksums when appropriate.
- Do not include private music, personal projects, credentials, diagnostic traces, temporary files, screenshots, build artifacts or custom SoundFonts in Git.
- Retain all required third-party copyright and license notices.

### Existing protected checkpoints

| Tag | Purpose |
|---|---|
| `pre-ui-v0.1.0` | Original functional application before modernization |
| `multi-project-v0.1.0` | Independent project sessions and tabs |
| `ui-shell-v0.1.0` | Modern design system and application shell |
| `ui-practice-v0.1.0` | Modernized Practice interface |

The `master` branch remains the pre-modernization baseline. At the time of this handoff, UI development takes place on `ui-modernization`. Confirm the current branch and new checkpoints before working.

## 5. Verification and quality assurance

Each applicable milestone should include:

- Rust formatting verification.
- `cargo check --locked`.
- Strict Clippy verification with warnings denied.
- `cargo test --locked`.
- `cargo build --locked`.
- `git diff --check`.
- Browser-disabled testing where applicable.
- Targeted Windows native application smoke testing.
- Relevant regression tests for repaired bugs.

### Testing rules

- Do not claim that a test passed if it was not performed.
- Distinguish automated verification from human listening and manual visual verification.
- Report skipped and optional tests accurately.
- Reuse previous verification results only when they remain applicable to the current source code.
- Do not perform expensive, repetitive full-application audits for small changes.
- Use original musical fixtures and authorized local files for regression testing.
- Preserve the user's private test files without modification.
- Test both dark and light themes when modifying visual components.
- Test both horizontal and wrapped tablature layouts.
- Test six-string, seven-string and other supported instrument configurations where relevant.

### Standard UI test resolutions

- 1280 × 720
- 1366 × 768
- 2020 × 1340

Windows scaling should also be considered, particularly 100% and 125%.

## 6. UI design rules

The approved FretForge design should remain the visual reference for future development.

### General appearance

- Use the approved slate and lavender color scheme.
- Retain a green or mint playback indicator.
- Support both dark and light themes.
- Use consistent typography, rounded controls, spacing and iconography.
- Avoid unnecessary text, duplicate headings and oversized controls.
- Use recognizable icons instead of text-heavy buttons where appropriate.
- Provide tooltips explaining icon functionality.
- Make animations smooth, responsive and restrained.
- Respect the user's reduced-motion setting.
- Preserve keyboard navigation and visible keyboard focus.
- Do not sacrifice musical readability for aesthetics.
- Prioritize usable tablature space over decorative interface elements.

### Animation and timing preferences

| Interaction | Agreed target |
|---|---:|
| Initial tooltip delay | 250 ms |
| Tooltip fade-in | Approximately 100 ms |
| Tooltip fade-out | Approximately 75 ms |
| Sidebar transition | Approximately 200 ms |
| Sounding-note glow fade-out | **100 ms / 0.1 seconds** |

The actual approved palette and component definitions in `UI_DESIGN.md` take precedence over illustrative colors or mockups.

## 7. Application shell and navigation

- Maintain a collapsible left-hand navigation rail.
- Start collapsed for new profiles while respecting saved preferences.
- Use distinct workspaces rather than placing every feature in one confusing interface.
- Consolidate related controls into compact menus and submenus.
- Place file-related commands inside the FretForge logo dropdown, referred to as the **FF menu**.
- Keep Search, Theme and Help accessible.
- Integrate minimize, maximize and close into the main application header.
- Retain standard Windows dragging, resizing, snapping and keyboard window controls.
- Provide an ordinary system title-bar fallback.
- Avoid unnecessary duplication of transport controls.
- Keep shared playback controls in the fixed bottom transport bar.
- Preserve existing project-close and unsaved-change confirmation behavior.

## 8. Multiple independent projects

- Support multiple songs in one application instance through project tabs.
- Each tab must have independent project state.
- Preserve each project's playback position, selected track, viewport and practice preferences.
- Support tab reordering through dragging.
- Support middle-click closing, context menus and keyboard navigation.
- Clearly indicate unsaved changes.
- Allow users to cancel closing a modified project.
- Bulk-close cancellation must preserve the open tabs.
- Opening an already-open file should focus its existing tab rather than create an unnecessary duplicate.
- Closing the last project should return the application to Home.
- Only one project should own active playback resources at a time.
- Switching projects must safely pause or park outgoing playback.
- Returning to a project should restore its previous position while paused.
- Parked YouTube recordings should have an obvious Restore player action.
- Prevent asynchronous callbacks from affecting the wrong project.

### Saved versus local changes

| Setting | Persistence |
|---|---|
| Authored notes and tempo | Project |
| Tuning and capo | Project |
| Saved arrangements | Project |
| Track instrument, volume, pan, mute and solo | Project |
| YouTube association and sync markers | Project |
| Playback speed | Local practice preference |
| A–B loops and training | Local practice preference |
| Bookmarks and metronome settings | Local practice preference |
| Layout and notation zoom | Local practice preference |
| Theme and master volume | Application preference |

Practice preferences should not unnecessarily mark a project as modified.

## 9. Tablature rendering and practice rules

- Musical notation must remain readable and accurately represented.
- Display fret numbers on their proper strings and musical positions.
- Preserve written measure boundaries and rhythmic structure.
- Slides should visually connect their associated notes.
- Grace notes should render smaller than principal notes.
- Distinguish ties, hammer-ons, pull-offs, bends, vibrato and other techniques.
- Avoid overlapping articulation labels.
- Avoid inventing a generic technique when the source specifies a particular one.
- Unresolved fingerings should remain identifiable rather than silently disappear.
- Unsupported effects should have meaningful diagnostics.
- Maintain smooth playback following.
- The green playhead must follow the authoritative playback clock.
- Visual smoothing must never introduce accumulating timing drift.
- Users should be able to click anywhere in the tablature to seek, including rests and empty beats.
- Clicking notes should provide access to their measure and musical-position information.
- Tablature should have an accurate authored duration rather than an estimated duration.

### Horizontal layout

The playhead should generally remain near the left portion of the visible score, with approximately 25% of the available score width as the default anchor.

Scrolling should reveal upcoming notes smoothly rather than repeatedly snapping between screen-sized sections.

### Wrapped layout

- Automatically place the currently playing staff row toward the top of the viewport.
- Keep upcoming rows visible so the musician can prepare for the next passage.
- Avoid waiting until the playhead reaches the final visible row before scrolling.
- Resume following automatically unless the user deliberately disables it or temporarily inspects another position.
- Entering Focus mode should not require a separate manual Resume Following action.

### Sounding-note animation

The requested effect is a glow on the individual note or notes currently sounding.

- Highlight all relevant notes in a chord.
- Fade the glow out over **0.1 seconds (100 milliseconds)** after release.
- Keep fret numbers readable throughout the animation.
- Clear stale visual effects after seeking, stopping, looping or switching projects.
- Respect reduced motion.
- Do not interfere with playback timing.

## 10. Practice tools

Retain and improve the existing:

- A–B looping.
- Progressive speed training.
- Metronome.
- Count-in.
- Sections.
- Personal bookmarks.
- Interactive fretboard.
- Track mute and solo.
- Playback speed adjustment.
- Focus mode.
- Tuning conversion.
- Tempo editing.

Group related tools behind compact icons and menus rather than permanent rows of controls.

Count-in should also work when clicking another position in the tablature during active playback, when configured to do so. Paused seeking should remain paused.

## 11. Audio and synthesis

- Use a convincing recorded guitar and bass instrument library rather than keyboard-like procedural tones.
- Preserve the existing recorded GM and Compact GM options.
- Allow custom SoundFont selection.
- Keep instrument presets and mixer controls available.
- Preserve pitch when adjusting practice playback speed.
- Avoid crackling and stuck notes during instrument changes, seeking, pausing and stopping.
- Live preset changes should not abruptly cut existing sustained voices.
- Maintain responsive playback across workspace changes within the same project.
- Keep audio processing efficient.
- Do not block the real-time audio callback with file loading, network requests or heavy interface operations.
- Preserve accurate articulation playback, including short grace notes and pitch bends.
- Do not arbitrarily alter authored note velocities or durations to compensate for rendering limitations.

## 12. Guitar tunings and arrangement conversion

Seven-string guitar support remains one of the primary requirements.

- Support six-, seven- and eight-string guitars, bass guitars and custom string counts.
- Support standard, drop and other custom tunings.
- Allow tuning changes directly from Practice.
- Support converting imported MIDI into playable guitar tablature.
- Preserve concert pitch by default when converting between tunings.
- Consider realistic fret spans, string availability, hand movement and chord feasibility.
- Preserve meaningful relationships between articulations and linked notes.
- Respect physical instrument limitations.
- Flag notes that cannot reasonably be played in the selected tuning.
- Do not discard unplayable notes from the underlying musical score.
- Clearly distinguish pitch-preserving conversion from transposition.
- Preserve the original arrangement and allow users to return to it.
- Save alternate arrangements independently.
- The fretboard and tablature must use the same selected fingering arrangement.

## 13. Online importing and search architecture

- Provide a unified Import Song interface.
- Allow users to choose among different supported sources.
- Each provider should have its own isolated, replaceable adapter.
- Provider-specific parsing and retrieval logic should be easy to maintain without rewriting the entire application.
- Avoid dependence on external downloader websites or third-party conversion services.
- Keep local Guitar Pro, MIDI and native project importing functional independently of online providers.
- Songsterr should remain an optional source rather than a requirement for using FretForge.
- Retain the existing Songsterr JSON interpreter and metadata handoff for authorized user-provided data.
- Respect access restrictions and applicable service requirements when developing live integrations.
- Use authorized sources and user-provided musical material.
- Handle failed requests gracefully.
- Online searches must not interrupt local playback.
- Preserve the shared import preview, compatibility report and track selection workflow.

### Search results

The search interface should provide a sortable table containing relevant information such as:

- Song name.
- Artist.
- Tuning.
- String count.
- Available arrangements.
- Source website.
- Download count, where the provider makes it available.
- Import availability.

The user's preference is to replace the Difficulty column with Downloads where practical. Do not invent download counts or other unavailable metadata.

## 14. Musical import fidelity

Different file formats and providers encode musical data differently. Each importer needs its own fidelity verification.

- Preserve authored tempo and meter changes.
- Preserve repeats and alternate endings.
- Preserve pickups and tuplets.
- Preserve exact sounding and written timing as far as the native format permits.
- Preserve grace-note placement, duration, pitch and velocity.
- Preserve chords, rests, ties, instruments and custom tunings.
- Do not infer slides or techniques across unrelated intervening notes.
- Do not silently apply undocumented timing corrections.
- Report conversion limitations honestly.
- Preserve unsupported source effects as inert metadata when appropriate.
- Verify importers against original fixtures and appropriate independent decoders.
- Continue supporting previously implemented Guitar Pro and MIDI formats.
- Maintain native project format compatibility unless a deliberate version change becomes necessary.

## 15. YouTube integration

- Allow users to associate a YouTube video with a song manually.
- Save the association inside the native project.
- Allow users to load recordings directly in the application.
- Use the official visible YouTube player.
- Do not require users to switch to an external browser for normal practice.
- Retain official playback controls and respect platform restrictions.
- Pause or suspend synchronization appropriately during buffering, unavailable playback or interruptions.
- Do not allow advertisements or unrelated video interruptions to incorrectly advance the musical playhead.
- Keep the recording and score transport coordinated.
- Pausing the video should pause the musical playhead.
- Seeking through the tablature should seek to the corresponding recording position when synchronization coverage exists.
- Allow the video dock to be resized.
- Remember the preferred dock size.
- Provide compact, park, hide and restore actions.
- Offline project opening must not automatically contact YouTube.

The application should preserve synthesized and silent practice even when WebView2 or internet access is unavailable.

## 16. Synchronization rules

Synchronization must remain intuitive enough for ordinary musicians.

### Quick Sync

- Provide a simple signed timing-offset adjustment.
- Default to zero offset for newly associated recordings.
- Allow precise numeric adjustments.
- Support optional two-point drift correction.
- Avoid requiring users to create multiple markers for a straightforward timing offset.

### Assisted Sync

- Allow the user to pause a recording at a recognizable beat.
- Allow selection of the matching position directly on the tablature.
- Preview the proposed correction.
- Support applying, canceling and undoing corrections.
- Preserve unrelated synchronization markers.

### Advanced Sync

Use Advanced Sync for recordings whose timing varies throughout the performance.

- Support multiple repeat-aware markers.
- Keep precise marker editing available.
- Distinguish score selection from the current recording position.
- Use a blue selection indicator, amber saved markers and a thin contrasting recording playhead.
- Ordinary left-click selects a position while editing.
- Alt + left-click seeks the recording.
- Dragging the recording playhead scrubs the recording.
- Maintain normal click-to-seek outside editing mode.
- Allow terminal score anchors and partial synchronization coverage.
- Do not fabricate synchronization beyond valid coverage.
- Keep marker management within the integrated Practice recording dock.
- Preserve offline marker editing.

**Do not assume that all recordings follow a constant BPM.** Human performances may accelerate or slow down, and different arrangements can contain structural differences. Fix these through appropriate synchronization mapping, rather than arbitrarily stretching the entire musical score.

### Reference Synth

The user requested comparison between synthesized playback and the actual recording to make synchronization easier.

The existing implementation provides exclusive Reference Synth comparison. Simultaneous monitoring remains a desired feature subject to technical and service-policy validation. Do not remove the existing comparison workflow.

## 17. Future Composer requirements

These features belong to their scheduled future milestones, rather than the current UI development stage.

- Create original songs using tablature.
- Support standard musical notation.
- Provide a piano-roll editor.
- Allow MIDI compositions from software such as FL Studio to be converted into guitar tablature.
- Include undo and redo.
- Support articulation editing.
- Keep score editing and playback synchronized.
- Provide a guitar scale reference library.
- Provide a chord shape library.
- Generate chord shapes appropriate to the selected tuning and string count.
- Allow users to drag and drop chord shapes directly into their compositions.
- Consider capo position, physical fingering limitations and musical context.
- Research music theory implementation and existing open-source approaches thoroughly before beginning this milestone.
- Preserve the user's ability to create and save entirely original songs without relying on an external platform.

## 18. Communication and implementation reports

At the end of each milestone, provide:

- A concise summary of implemented functionality.
- Verification results and test counts.
- Known limitations and unresolved defects.
- Relevant changed files and dependencies.
- The executable location.
- Screenshot archive location when visual changes were made.
- Current Git branch and commit.
- Working tree and staging status.
- The next recommended milestone.

Avoid vague claims that everything works perfectly. Report unexpected behavior and decisions made without explicit user guidance so the user can review them.

---

**Standing development principle:** FretForge already has a substantial working architecture. The goal is to refine and expand it incrementally, not replace existing systems simply because another implementation approach might be preferable.

The handoff document contains the current implementation status, while these instructions define how future development should proceed.
