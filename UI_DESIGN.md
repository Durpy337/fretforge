# Approved desktop design direction

The approved Practice, synchronization, compact and light references guide the modernization. Milestones 008-D.1-A and 008-D.1-B establish independent project ownership and the visible tab strip. The first header uses document icons, a lavender selection line, a dirty dot and a temporary File menu in one row.

## Layout and visual language

- Use dark slate and charcoal surfaces, a coordinated light theme, and lavender and purple interaction accents. Keep the mint-green musical playhead distinct from the blue editing selection, white recording playhead and amber synchronization markers.
- Put project tabs across the top, with the FretForge brand opening the application menu. Use a collapsible icon sidebar, a fixed bottom transport and a compact Practice toolbar. Give filenames, dirty state and focus accessible text equivalents.
- Maximize practical tablature visibility. Make the recording panel resizable on the right and keep official player controls visible. Preserve existing score rendering, playback and independent notation zoom.
- Bring Quick, Assisted and Advanced Sync into Practice. Preserve the marker table, repeat occurrence selection, timeline preview and exclusive Reference Synth audition. Keep the Sync Editor accessible until the new placement covers its workflows.
- Use rounded controls and consistent icons. Aim for an initial tooltip delay of about 250 ms, with keyboard access to the same help. Use subtle transitions and provide reduced motion.
- Illuminate sounding notes and chords in green at full strength from the first frame, with a slow 400 ms fade after release. Drive the indication from musical playback timing. Preserve reduced-motion accessibility and readable note details.

## Local references

All six files are under `C:\RustProjects\FretForge_UI_Design\Approved\`.

- `FretForge-Practice.png`
- `FretForge-Sync.png`
- `FretForge-Compact.png`
- `FretForge-Light.png`
- `FretForge-Design-Review.md`
- `Lucide-LICENSE.txt`

The review notes describe the mockups' illustrative timing and area estimates. Check actual sizes, accessibility and browser bounds in the native app. Keep the Lucide and applicable Feather notices if adopting their icons in production. The audit and its preservation checklist are in `C:\RustProjects\FretForge_UI_Audit\Documentation\`. The executable has no dependency on these paths.

The 008-D.1-B comparison set is `C:\RustProjects\FretForge_UI_Design\Progress\008-D.1-B\FretForge-008-D.1-B-Screenshots.zip`. It contains eight native PNGs covering selection, dirty state, the context menu, overflow, the close guard, narrow sizing and the light theme. The tab row fits at 1280 × 720 and 125% scaling. The Practice controls beneath it still have the space constraint documented in the audit.

008-D.1-C adds duplicate-name suffixes, displays the close target on a separate line and exposes **Restore player** for recordings parked by a tab switch. The suffix stays visible beside truncated tab titles and is included in accessibility labels.

The six-image native review archive is `C:\RustProjects\FretForge_UI_Design\Progress\008-D.1-C\FretForge-008-D.1-C-Screenshots.zip`. It shows duplicate labels, the dirty indicator, the corrected prompt, the full tooltip and both states of parked player restoration.

## 008-D.2-A design system

Use `src/ui/design` when migrating a workspace. The module owns egui styling, semantic colors, type roles, vector icons, dimensions, control treatments and tooltip behavior. Theme switching updates the native client area immediately. Theme and reduced motion are application preferences. The Windows caption uses these same controls in the application header.

### Colors and contrast

The approved dark canvas, panel, card and raised surfaces are `#151821`, `#1D212D`, `#202533` and `#252A38`. Their light equivalents are `#FAFBFE`, `#FFFFFF`, `#F2F3F8` and `#E9EDF4`. Lavender (`#C2AAFF` / `#7044C8`) indicates interaction and selection. Playback green (`#65EAB1` / `#04764F`), sync blue (`#70B9FF` / `#0E6AC3`) and marker amber (`#FFBF70` / `#A76308`) each retain a distinct musical role. The recording cursor uses white in dark mode and `#19182B` in light mode. The default Practice cursor follows the theme. Previously customized cursor colors are retained.

Use `Palette::of(ui)` to paint workspace details. The approved control border is used for subtle frames. Interactive outlines have a stronger `#7C879C` / `#768199` token for meaningful boundaries. Light warning text uses darker `#8E5304`, leaving the approved amber for marker geometry. Primary buttons use the approved violet with dark ink in the dark theme and white ink in the light theme. Regression tests measure a minimum 4.5:1 for representative ordinary text pairings and 3:1 for active boundaries and score indicators. Use labels, keyboard focus rings and state semantics alongside color.

### Type, icons and controls

- Interface type uses locally bundled Inter 4.1 Regular, Medium, SemiBold and Bold at 12–24 logical pixels. `Type` includes branding, workspace, dialog, section, body, secondary, button, tab, tooltip, numeric and notation roles. Timestamps use egui's fixed-width family. Notation retains its prior proportional family, explicit metrics and independent zoom. Noto Sans JP provides kana and JIS X 0208 kanji, and Noto Music provides monochrome musical symbols. For other scripts egui's existing fallback faces apply. Broad CJK, complex-script shaping and assistive technology coverage require further testing.
- `Icon::paint` uses cached static Lucide 0.468.0 paths on a 24-unit grid. The default 1.8-unit stroke scales with the icon. Paths use rounded caps and native egui joins. Use `icon_button` for a clickable icon with an accessible name, focus indication, disabled treatment and help. The FretForge mark and metronome are original vectors. The existing header, workspace icons and project tabs adopt this API. The prepared transport and practice icons are available for later layout work.
- Use `action` for primary, secondary, ghost and destructive actions. Use `segments` for short sets of exclusive options, `switch` for a setting, `checkbox` for an independent choice and `badge` for labeled status. Text, search and numeric inputs, sliders and dropdowns use native egui widgets and behavior. Use `card`, standard separators and popup frames for shared surfaces. The existing tab row uses `tab_surface` and its existing project-level targeting and accessible unsaved state.
- The spacing scale is 2, 4, 6, 8, 12, 16, 20, 24 and 32 logical pixels. Compact and standard controls target 28 and 32, with 42 for prominent controls. Standard controls use an 8 px radius, tabs 8, navigation 10 and cards/dialogs 12. Keep the proposed standard shell reference dimensions of 50 / 66 / 60 / 78 and compact dimensions of 43 / 52 / 46 / 63 for the header, collapsed navigation, primary toolbar and bottom transport respectively. Those dimensions are for subsequent layout work.
- Native pointer help opens after 250 ms with 400 ms of neighboring-control grace. Shared icon and tab help adds a 75 ms dismissal fade. The native popup fade is about 100 ms. Tab focus can reveal the same icon or tab help. Disabled controls can explain why an action is unavailable. Reduced motion preserves help and removes these fades. Motion tokens reserve 120 ms for hover response, 80 ms for press, 150 ms for selection and 200 ms for a future sidebar. The toggle switch uses the selection duration. Keep the future 100 ms note-release fade separate from audio and recording timing.

### Assets and preview

No new Rust dependencies or runtime font/icon lookups. `assets/ui` contains Inter 4.1 from the official release, Noto Sans JP 2.004 static regular subset for the interface, Noto Music 2.004 Regular, and the notices. The font files are SIL OFL 1.1. Lucide is ISC and its Feather-derived artwork also carries Feather's MIT notice. Include these notices with binary distributions. The app installs fonts once per context. Glyphs use egui's texture atlas and vector icons use static geometry with no SVG parser or textures.

For asset maintenance, take the four Inter faces from `extras/ttf` in the [Inter 4.1 release](https://github.com/rsms/inter/releases/tag/v4.1) and the unmodified Regular face from [Noto Music](https://github.com/google/fonts/tree/main/ofl/notomusic). To refresh the [Noto Sans JP](https://github.com/google/fonts/tree/main/ofl/notosansjp) subset, use Python with FontTools. Instantiate the variable font at `wght=400`, preserve its name records, and subset the mapped characters to U+3000–30FF, U+FF00–FFEF, and JIS X 0208 ideographs in U+3400–9FFF (the latter filtered by Python's `iso2022_jp` codec). Keep the copyright and OFL notices and respect the Reserved Font Name “Source” when updating the subset.

The checked-in icon geometry in `src/ui/design/icon_paths.rs` comes from [Lucide 0.468.0](https://github.com/lucide-icons/lucide/tree/0.468.0/icons). When adding paths, use the upstream 24-unit SVG grid, keep each subpath as a separate polyline, and preserve closure for closed shapes. The existing conversion used FontTools SVG path parsing, six samples per cubic curve, 32 segments for circles and ellipses, and coordinates rounded to two decimal places. Keep the original FretForge brand and metronome geometry and the Lucide and Feather notices. Cargo uses the bundled font files and Rust vectors directly. Asset preparation is only needed when refreshing them.

In the debug build, open **Settings → Open Design System Showcase**. Overview compares the themes and shows colors and tabs. Typography and icons shows the bundled glyphs and icon family. Components lets you exercise native inputs, keyboard focus, disabled states, tooltips and a confirmation. The showcase is available only in debug builds. For isolated debug profiles, set `FRETFORGE_UI_TEST_PROFILE` to an absolute path for a separate preference file.

### Native review

The measured representative minimum text contrast is 5.14:1 for dark and 4.79:1 for light. Meaningful interactive boundaries and score indicator pairs measured at least 3.96:1 for dark and 3.33:1 for light to two decimal places. The relatively small staff lines keep the approved color and the existing higher-contrast notation setting.

The ten full-window review captures are in `C:/RustProjects/FretForge_UI_Design/Progress/008-D.2-A/FretForge-008-D.2-A-Screenshots.zip`. They use the app at 125% Windows scaling. The 1280 × 720 image records the current Practice layout's vertical space constraint. The eventual consolidated controls and toolbar layouts are separate milestones.

## 008-D.2-B application header and navigation

The native window frame surrounds one desktop header. The FretForge wordmark, mark and chevron open one dropdown with Project, Save and export, Project management and Application groups. Menu entries call the existing file and document commands. Open Recent uses the same path and duplicate-file handling as Home. Disabled project actions indicate when a document is required. Closing projects or exiting retains the document-specific dirty checks. Tab navigates menu commands, Enter activates the focused action, and Escape or an outside click dismisses the dropdown. The outside click is consumed by the dropdown. Menus scroll when needed.

The header is 50 logical pixels in the standard layout and 43 in the compact layout. Global Search, Theme and Help reserve space before tabs are sized. Search uses its icon alone in compact mode. Help opens the existing offline notation guide, keyboard shortcuts and application information. Tabs truncate long titles and keep full hover help and accessible dirty labels. The selected tab uses a waveform icon and a lavender top line. Playback state remains in the existing transport. The tab list provides access to sessions outside the strip.

The sidebar stays collapsed by default for new profiles. Saved expanded and collapsed preferences persist. The icon rail is 66 logical pixels in the standard layout and 52 in the compact layout. Expanded width is 192 logical pixels. Settings sits near the foot of the rail when space permits, and the workspace list scrolls independently in short windows. Icons remain the same size and labels fade as the rail changes width. A 200 ms cubic ease-out begins from the current width on reversal. The score keeps its existing wrap during the transition and rewraps once at the settled width. Reduced motion and a visible WebView2 player use a single layout step. All nine destinations remain accessible by keyboard.

Lucide's guitar coordinates match the source SVG. The headstock contains a sharp reversal in a closed path that egui extended with a miter. The shared renderer now rounds sharp joins and caches the native icon meshes by position, scale and color. The original Lucide and Feather notices apply to the additional help icon.

## 008-D.2-C bottom transport

The fixed bar is 75 logical pixels high in the standard layout and 59 in the compact layout. It has one row in both themes and stays available while an open document changes workspace or enters Practice Focus view. Home without a document uses the space for its workspace. Previous, Play or Pause, Stop and Next lead the row, followed by the source selector, authored or recording timeline, musical position, speed, playback options and volume. The compact layout preserves the flexible timeline and opens volume in a popover. Precise time, effective tempo details and command help are available through the existing fast tooltip system.

The timeline uses a native slider for pointer, keyboard and accessibility input. Dragging draws a local preview and release commits a single seek. YouTube distinguishes a pending requested target from its confirmed time. The colored line beneath the rail shows an enabled or retained A–B range when the current timing axis can represent it. Practice retains the full loop, training, metronome and count-in settings. Open **Playback options and status** for five-second seeks, shortcuts to practice controls, import reports, audio and recording messages, and the version.

The FretForge menu opens at natural height when it fits. It recalculates from the anchor and current viewport on every draw, resets scroll on open, and constrains the column above the native recording child only when their bounds intersect. This keeps ordinary workspace and playback panel reservations out of the menu height calculation.

## 008-D.2-D.1 compact Practice toolbar

Practice uses a single 54-point row in the standard layout and a 44-point row in the compact layout. The project tab provides the title and artist. The toolbar keeps the authored track name, compact tuning label and authored Mute and Solo toggles together. Recognized tuning names match the complete effective open-pitch sequence, including octave and string count. Hover for the pitches, physical fret count, capo, active arrangement and any available unresolved-fingering count. The tuning menu restores the original fingering, selects saved alternatives and opens the unchanged preview and conversion dialog. Melodic non-fretted tracks use Pitch view and can convert to guitar tablature. Percussion omits the tuning selector.

The Loop, Metronome and Sections icons open scrollable controls anchored to the toolbar. The label on the bottom divider shows or hides the fretboard. The fretboard takes only the tablature column, and the recording or sync tools keep theirs. Sync provides explicit player loading and restoration, Quick, Assisted and Advanced Sync, recording associations and Reference Synth. These popovers use the space above the native video surface. Assisted alignment displays its instructions while selection is active.

Layout switches between Wrapped and Horizontal. The zoom control retains the 60–200% range, precise entry, Ctrl+wheel and reset to 100%. Focus view can still be closed with Escape. Resume Following appears when manual scrolling has suspended follow. Practice Options contains Display settings, Notation Guide and the tempo editor. The transport's musical-position menu can also open the tempo editor. At narrow widths the track label truncates and Sync uses its icon. Metronome, Sections and Fretboard move into Practice Options when space requires it. Opening a popover or the fretboard window keeps the score viewport in place.

The native comparison at 125% scaling measured 436 physical pixels of score viewport at 1280 × 720 and 1,015 at 2020 × 1340, up from 141 and 685 respectively in 008-D.2-C. At 1280 × 720 the first seven-string Copper Switchyard system fits with default rhythm and articulation display at 100% zoom. The 14 native review images are in `C:/RustProjects/FretForge_UI_Design/Progress/008-D.2-D.1/`. The next Practice milestone refines how users work with loops and other tools, including clearer boundaries and loop duration.

## 008-D.2-D.2 Practice tools and following

The Loop popover separates loop settings and progressive speed training. It shows written positions, repeat passes where needed, the exclusive B boundary, and authored duration from the expanded playback order. Recording loops show their mapped media duration when coverage is available. Duration at the active speed excludes count-in and rest time. Raw ticks and recording pass controls remain in Advanced. Lavender indicates a selection, green an enabled loop, and amber a suspended or unavailable recording loop. The written score shows the applicable fragment of a repeated recording range. The transport takes its range directly from the same resolved loop timing. Drag an A or B handle below the staff to adjust it. Ordinary clicks still seek.

The transport shows trainer repetitions and target speed while the popover is closed. Metronome and count-in share one popover with controls appropriate to the current source. Navigation filters authored sections and personal bookmarks by name or location and indicates the current section. Short section names use badges when the heading has room. The fretboard retains its own window and controls.

Under Practice Options → Display Settings, automatic following, idle resumption and smooth scrolling default on. The idle delay defaults to three seconds and the horizontal anchor to 25%. Wrapped following defaults to **Top row** and uses the current engraving system, including trailing scroll space for the final system. Adjacent wrapped rows move over approximately 180 ms. Seeks, repeat jumps, loop restarts and relevant layout changes reposition immediately. Reduced motion switches immediately. These settings affect only the viewport. The current score or recording position still comes from the existing transport. Resume Following appears when suspended, including in Focus mode.

The native review package at `C:/RustProjects/FretForge_UI_Design/Progress/008-D.2-D.2/` contains 16 original captures. The compact 1280 × 720 view still fits the full seven-string Copper Switchyard system at 125% Windows scaling and 100% notation zoom with optional panels closed. It shows the default rhythm and articulation markings. The other captures show loop editing, training, bookmarks, fretboard, follow preferences, Focus and a loaded recording.

## 008-D.2-D.2.1 Practice visual corrections

The trainer uses the bundled `→` glyph between completed repetitions and target speed. The tooltip expands the repetition count and target, and the current speed remains in the transport. The tuning selector measures its effective label before truncating the track name. It shows standard tuning names and the effective string count, with the arrangement, open pitches, frets and capo in its details. Authored track names retain their original wording.

Practice and Composer draw the same fretboard (`src/ui/tab/neck.rs`). Position dots follow the physical fret numbers after applying the capo offset and mirror with the board. Octaves have double dots. In Practice, filled playback-colored dots sound now and outlined ones come next. **Options** at the right opens above the fretboard. The Options menu only opens upward, because a native video below would cover it. With a recording, the dots follow the synced position. The dots use the timing of the lit numbers (`Spans` and `Glow`). A ring closes around a picked note in 0.16 s. While the tablature column has room for the full toolbar (680 px), the toolbar stays in it and the recording column starts at the top, because the native video covers menus. `Icon::Score` marks the view menu. The neck stays empty where there is none. If the tablature area is too low for a neck, a line of text says so.

Lavender handles and shading mark the loop. An enabled range uses stronger shading and filled handle labels. The suspended range retains an amber baseline. The green measure highlight and cursor identify playback. The cursor paints below the fret-number masks and text so open notes, chord numbers and ornament glyphs remain legible. Each sounding note gets a green outline and soft halo that fade over 100 ms after release. The halo paints below every fret number. Reduced motion removes the fade.

The eight native review captures are under `C:/RustProjects/FretForge_UI_Design/Progress/008-D.2-D.2.1/`. They include the compact seven-string score, dark and light trainer feedback, the initial and left-handed fretboard views, and the effective eight-string tuning tooltip.

## 008-D.2-D.3 integrated title bar

The FretForge menu, project tabs, plus button, blank caption area, Search, Theme, Help and window controls share one row on Windows. Tab sizing reserves the caption controls and an area for dragging. Focus view keeps the window actions in its existing toolbar. Minimize, Maximize or Restore, and Close have accessible names. The Close button uses the same unsaved-project transition as the application menu, and Alt+F4 goes through the native close guard.

The pinned egui/eframe 0.33.3 and Winit 0.30.13 continue managing the window lifecycle, viewport commands and saved geometry. The Windows adapter uses the existing `windows` bindings to extend the client area into the title bar and expose the caption, resize edges and maximize target to Windows. The shell still owns moving, sizing, the system menu and work-area limits. The maximize target returns `HTMAXBUTTON` for Windows 11 Snap Layouts. Windows 10 testing verified the native hit target, right-half Snap by dragging the caption to the desktop edge, and maximize and restore across 125% and 100% monitors. Snap keyboard tiling and Windows 11 hover remain unverified. The existing minimum window size can limit eligible Snap zones. [Microsoft Win32 Snap Layout guidance](https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/ui/apply-snap-layout-menu)

System decorations remain on other platforms and when Windows caption initialization fails. Set `FRETFORGE_SYSTEM_TITLE_BAR=1` before launch to choose the system decorations on Windows. The browser-disabled build uses the same Windows caption. An active recording stays in its existing host through sizing and theme changes. Minimizing parks the last confirmed cue and releases the host. The player can be restored explicitly from Practice after the window is restored.

The eight native review captures are at `C:/RustProjects/FretForge_UI_Design/Progress/008-D.2-D.3/`. They show the compact seven-string score, both themes, three tabs and nine-tab overflow, maximize, the Close hover and dirty confirmation, and an active embedded recording. Future playhead and note illumination work must keep fret numbers readable where they intersect.

## 008-D.2-D.3.1 Header menu and seek count-in

The application menu owns the input frame that opens it, including repeat layout passes in that frame. Later outside clicks, Escape and a new window focus-loss event dismiss it. A cached unfocused state can persist around an embedded child window, so it no longer dismisses an otherwise valid header invocation. Project activation clears the previous menu and its pending focus restoration. Interactive header controls continue to use client hit testing.

Practice → Metronome and count-in has **After seeking during playback**. It defaults on and uses the selected nonzero count-in duration. A tablature seek or committed transport timeline seek while playing holds the new position at its resolved repeat occurrence, and a new seek replaces an unfinished count. Synth uses its audio sample clock and audible clicks. Silent practice holds the score clock and shows the beats in the transport. YouTube shows a visual count only after its paused cue and rate are confirmed. A video timeline position outside synchronization coverage can still be sought without a score-based count-in. Paused seeks stay paused. The existing start, resume and loop count-in choices stay independent, and the new choices are local to each project and playback setting.

## 008-D.2-E.1 Recording dock

The Recording dock begins beneath the full-width Practice toolbar and runs beside the score. Composer uses the same dock without synchronization tools. Its vertical divider changes the player width and score viewport together. The default 400-wide video surface keeps its 16:9 proportions. A narrower workspace stacks the player beneath the score when needed. Both layouts keep the selected notation zoom. Practice without a loaded player uses the full score width.

The compact header shows recording status and offers Sync Editor, panel options, Focus recording and Hide player. The options provide keyboard focus for the official player and a width reset. The bottom transport still owns playback controls. Focus recording keeps the transport and replaces the score with a larger player. Use Return to Practice or Escape to leave recording focus. Practice Focus keeps its existing shell controls. The native player stays within its surface while the divider moves. Practice popovers and editors use the score pane, and header or transport menus move clear of the player.

## 008-D.2-E.2 Quick and Assisted Sync

Automatic, Quick, Assisted and Advanced share a task strip beneath the recording in Practice. Automatic comes first and opens for recordings without any sync. It shows one card at a time: start, listening with a progress bar and Cancel, and the result with Preview and Apply above the measures worth checking. In the responsive stacked layout, the controls sit next to the video when there is room. The task strip stays visible as the controls scroll. Both Sync buttons toggle the same panel. Opening a task changes the view. Activating a mapping or applying an alignment is a separate action that edits the project.

Quick shows signed milliseconds, a slider, exact entry and ±10/100 ms buttons. **Align song start** uses the confirmed video cue. **Align a score position** and optional **Drift correction** expand independently. Assisted shows the confirmed paused cue and score selection, offers explicit passes for repeated measures, and uses amber for the tablature selection. **Preview alignment**, **Apply correction**, **Cancel** and **Undo Last Correction** stay in the dock. Advanced opens the existing editor. Reference Synth comparison is available below the task controls and retains exclusive audio ownership.


## 008-D.2-E.3 Integrated Advanced Sync

The Advanced task shows a selected beat, repeat occurrence, confirmed cue and marker actions above an independently scrollable marker list. Selecting a row moves the score selection. Editing and removal use separate actions. **Precise marker details** holds the exact measure, tick, terminal anchor, timestamp and description. The saved synchronization mode changes through **Use Advanced Sync** or **Use Quick Sync**.

**Select on score** turns on editor gestures on the existing Practice tablature. Blue denotes the selection, amber denotes saved markers, and the recording playhead uses the theme's contrasting color and paints beneath fret text. Outside editing, the score uses the normal mint playhead, click-to-seek and loop gestures. Compact windows keep a smaller visible player where possible. **Park video to edit** pauses it and gives the controls more space until **Show video** restores the paused cue.

The toolbar's Sync button leads to the consolidated dock. **Recording and diagnostics** contains the existing association controls, tempo access and matched-beat trace. The previous Sync Editor workspace preference migrates to Practice.

The marker editor stays usable in Synth and Silent practice. Removing a marker or clearing the list asks for confirmation even when the recording player is unloaded.

## 008-D.3-B Practice menus and sliders

Practice menus group related controls in cards. A setting that is on or off uses a labeled switch at the right edge. A short set of exclusive choices uses a segmented row. Actions use outlined buttons, and lists use full-width rows. The shared pieces are in `src/ui/design/controls.rs`.

Sliders use the timeline's rail and round handle from `src/ui/design/slider.rs`, with the label on the left and an editable value on the right.

At B the playhead returns to A and waits there while the loop counts in. Strings are numbered from the thinnest, so the lowest string has the highest number.

## 008-D.3-B2 Remaining menus

The chosen layouts were 1B, 2A, 3A, 4A, 5A and 6A. Labels sit on the left and controls on the right. On or off settings use switches, choices of two to four use segments, and only the final action in a menu uses the primary color. Settings and Mixer keep a readable width of 720 px while their scroll bars stay at the window edge. Shared helpers (`page`, `tile`, `combo`, `share`, `action_sized`) are in `src/ui/design/controls.rs`. New menus should use them.

## 008-D.3-C Sync tools

The chosen layouts were S1B, S2A, S3A and S4. Steps use `section` with a `Mark` (number or check), values use `fact`, and paired actions use `button_row`, all in `src/ui/design/controls.rs`.

## 008-D.3-D Themes and effects

- `Look` (`src/ui/design/look.rs`) holds the preset, optional custom color and gradient strength, and derives a `Palette` from them. Get colors from `Palette::of(ui)`. `Palette::for_theme` is only the neutral starting point. Violet keeps the original hand-tuned shades. A test checks contrast for every preset, strength and several extreme custom colors.
- Playback, recording, success, warning and error colors never follow the theme.
- `src/ui/design/surface.rs` paints gradients as a few triangles. The header, transport, page corners, cards, primary buttons and selected segments use them.
- Edge Sweep is drawn once per frame for the hovered control, so buttons need no extra code. It covers enabled controls that only sense clicks and are up to 64 px tall. It is reserved for icon buttons and buttons with backgrounds, so the logo, window controls, the title bars of egui windows with their X and fold arrow, the X of song tabs, the piano roll's measure bar and keys, text buttons, list options, links, check boxes and switches use `no_sweep`, `flat` or `Chrome::Text`. Use `sweep_radius` for a different corner radius. It lasts 450 ms and then requests no frames.
- Buttons with a background have a 1 px `outline` edge at rest and an `accent` edge under the pointer. `Chrome::Icon` shows it only while its background is visible, `Chrome::Filled` always shows it, and `Chrome::Row` and `Chrome::Text` never do.
- Fret numbers use the chosen Graphite Capsule style: one width for one and two digits, the same height, and digits centered by their ink. Capsules stay neutral in every theme. Only a sounding note tints them.
- The startup logo (`src/ui/splash.rs`) measures distance from the logo outline, so the glow follows its shape. It runs in a separate click-through window on Windows only and never delays loading.

## 008-D.3-E Sound choice

- A track shows one Sound list: Automatic first with the sound it chose, then five named sounds with play buttons. The list stays open while sounds are tried.
- Technical instrument choices belong under Advanced. Do not show program numbers, libraries or SoundFonts in the simple view.

## Window buttons

The window buttons are as tall as the header, 46 px wide and touch the top and right edge of the window, so the screen corner belongs to the close button. In Focus view they stand in the same corner, outside the page margin.

## 008-D.4 Keyboard, motion and quick mixer

- Tab stops only on controls that do something with the keyboard. `design::focus` skips scroll areas, scroll bars and window backgrounds. Call `focus::keep` for a thin draggable control such as a divider.
- A menu closed from the keyboard returns focus to its button.
- Reduced motion also covers animated scrolling, spinners (`design::busy`) and the text cursor. The playback cursor keeps moving.
- Write counts with `design::count`. Give repeated controls a spoken name that says what they belong to.
- Scrolling content stops short of its scroll bar. Only the score, the sidebar and the search table let the bar float over them (`design::overlay_scroll`).
- Tips for controls stacked in a column open to the right (`tooltips::show_beside`).
- Windows draws the YouTube player over everything else, so tips that would reach into it move beside it (`tooltips::keep_clear`).
- Esc closes the frontmost list or menu first, then the window behind it.
- **Instrument volumes** sits after Sections in the Practice toolbar. It shows a slider for each track and notes muted and solo tracks. It edits the Mixer's stored values and keeps none of its own.

## 010-A Composer

- One toolbar row, built like Practice. Narrow windows move lengths, marks and word buttons into menus. The options menu always lists every command with its key.
- The cursor is a 2 px accent box on one string, with a faint column behind the beat. A selection is a stronger accent band.
- The **logo** has its own hover (`Chrome::Glow`): a light at the bottom edge under the pointer, from the main to the second color of the look (`Palette::hues`). It fades in over 0.25 s and out over 0.5 s, and appears at once with reduced motion. Only the logo has it.
- **Show Fretboard** is a beveled, fully rounded label centered on the divider. The divider curves around it and is the top edge of the player bar while the fretboard is hidden. Neutral outline at rest, accent on hover. It slides for 0.22 s, or not at all with reduced motion.
- On the fretboard, a filled dot is the selected note, an accent outline is another place to play it, and a gray dot is a string in use.
- Edits that cannot be made show a short message at the bottom left of the score for five seconds.

- The **Chords & scales** panel is a card at the right of the score, 296 px wide or 45% of a narrow page. It ends above the fretboard. Hear and Insert stay at its bottom while the rest scrolls. Two lines above them name the selected notes, or the fretboard header does while the fretboard is open. The chords of the key are one row of 40 px buttons, with the Roman numeral under the name. While something is dragged, its name follows the pointer, and an accent band with the frets marks where it goes. Orange means it does not fit. A chosen shape has an accent edge. On the Scales page the arrows and the direction come right after the lists, so they stay in sight above an open fretboard.
- On the fretboard, scale notes are small accent rings and roots are filled. Notes of the song cover them. **Options** at the right above the strings has **Left-handed**, which puts the nut at the right and the lowest string of a diagram too, and **Flip strings**, which puts the lowest string at the top. The switch above them sets **Fret numbers** or **Note names** for the notes.

## 010-B Techniques, tempo and time signature

- The techniques row sits below the Composer toolbar. Buttons light up when the selected note has the technique. When it does not fit, one **Techniques** button in the toolbar replaces it.
- Buttons with an arrow open a panel below them. The Bend panel stays open so size and shape can be set together.
- Tempo and time signature marks get an outline and a tip on hover, in Composer only. Clicking opens a small box beside the mark. While it is open, keys do not edit the score.
- A change that would remove notes says how many and needs **Change anyway**.
- The cursor sits on a grace note with a smaller box.

## 010-C Piano roll

- The roll replaces the score at full height, with keys on the left, measures above and loudness bars below. The corner above the keys holds the grid, the tool, the menu for selected notes and the View menu. The tool button shows a picture of the current tool.
- Notes use the primary color with their fret inside. Selected notes use the accent color with a strong outline. While a note is dragged to another pitch it shows the pitch name, in the error color where the instrument cannot play it.
- Rows of black keys are darker, and pitches the instrument cannot play are gray.
- A small preview of the string and fret of a chord's root follows the pointer where there is room.
- The switch is a two-part control at the right end of the techniques row, or an icon button when there is less room. The tablature layout button is hidden while the roll is shown, because the roll always runs in one line.
- Past the end of the song the grid goes on under a gray tint, with gray measure numbers and gray notes. A strong line marks the end.
- The zoom setting is shared with the tablature. Ctrl+wheel zooms around the pointer.

## 010-D Standard notation

- The score view menu holds two short lists: what the score shows, and wrapped or horizontal layout. Parts without strings show the notation choices disabled, with the reason below.
- The staff shares its columns, barlines, playback line and highlights with the tablature. Its lines are 8.5 px apart at 100% zoom.
- Stems and beams move to the staff, so the rhythm row under the tablature is hidden while a staff is shown. The time signature moves there too.
- Technique marks stay with the tablature. In notation only they stand above or beside the notes.
- Notes, stems and signs use the score's ink color. Sounding notes take the playback color, and selected notes get an accent outline.
- The key signature stands between the clef and the time signature. The clef and the key are one target, so C major can be clicked too.
- The key box lists 15 keys in three rows, from the most flats to the most sharps, with Major and Minor above them.
- Clefs come from the bundled Noto Music font. It has no sharps, rests or bass clef that work here, so `staff.rs` draws those.

## Home and Library

Approved 2026-12-29 as layout A.

- Both use the two-line rows of Find Songs Online (`design::rich_row`, `design::rows`).
- Home has one accent button, Practice, in the card of the song to continue with. The four start cards are outlined and equal. Below 640 logical pixels they stand in two rows.
- Library gives 60% of the width to the list and the rest to the details. Below 640 logical pixels the details go under the list and keep room for their button.
- The list and the details scroll on their own, so the search field always stays in view.
- One press on a row in Library shows its details. A double click or **Open song** opens it. On Home, one press opens the song.
- Times are relative, such as "2 days ago". Songs from before this change have no time until they are opened again.

## Tablature marks in the style of Songsterr

Requested 2026-12-29 and compared with the legend on Songsterr's "How to read a tab" page. All shapes are FretForge's own drawing, in its own colors, with its own fret capsules.

- `Symbol::line` names the marks that last: waves (vibrato, trill), curves (whammy bar, dive) and dashes with a closing bar (palm mute, let ring, harmonics, rasgueado). `join_lines` in `score.rs` makes one line for a chord and for notes that follow each other. A line that goes on in the next row of music repeats its label there.
- These lines stand in rows above the strings, the first row closest to them. Marks that follow each other share a row. With a staff above the tablature they stand between the two.
- Other marks above the strings are drawn once for a chord. The tooltip says how many notes share one.
- A bend rises to above the top string. Its amount stands there, once for each different amount in a chord.
- Tremolo picking crosses the stem. With a staff shown, or on a whole note, it stands above the note.
- Rests stand on the strings, except beside another voice.
- Hammer-on and pull-off arcs keep their H or P, once for a chord. Songsterr has none, but the user finds the letters useful.
- Trills show the second fret small beside the first. Pick scrapes have a wavy path along the string.
- Simplified markings keep their circles, with dashes for marks that last.

## Ties, legato and time signature on the tablature

- A tied note inside a measure has no number. Its place still takes clicks, and hover, selection and the Composer cursor show the fret in brackets.
- Ties curve over the upper half of the strings and under the lower half. Longer arcs are deeper, up to what fits between two strings. Every arc is thin at its ends and thicker in the middle, in the ink color.
- Hammer-on and pull-off arcs run between the middles of two numbers and stand over them. With a number on the string above, or a bend, the arc goes below. With numbers on both sides it stays small, between the two frets.
- The time signature is centered on the strings and up to 3.2 string spaces high. Parts with fewer than three strings keep it in the measure heading.

## Find Songs Online and Import Song

Approved 2026-12-29 as layout A.

- Find Songs Online puts the search field and its accent button first, then the filters. A filter that narrows the results is tinted.
- The list takes 60% of the width and the details panel the rest. Below 640 logical pixels the panel goes under the list. Rows have two lines: the title, then the artist, instruments and tuning.
- Text stays inside the size of the window. Content that is taller or wider makes an egui window grow on every frame.
- Import Song keeps one order in every step: title, content that scrolls, then a fixed row of buttons. Going back is on the left. Cancel and the accent button are on the right.
- `design::chip` shows a short fact in a quiet label. It is never a control. In a wrapped row it moves to the next line whole.
- A track card has a check box and an arrow that opens its details. Rare and technical facts stay folded, and the count of compatibility warnings always shows.

## Instrument and tuning window

- One window, 680 px wide. Strings and neck on the left, what happens to the notes on the right, in one column when it is narrow. The result line, the name and the buttons stay at the bottom while the rest scrolls.
- Changes show on the score at once. Opening the window alone changes nothing there.
- A string box with a name that cannot be read has a red edge, and the result line says which string it is.
