# Approved desktop design direction

The approved Practice, synchronization, compact and light references guide the modernization. Milestones 008-D.1-A and 008-D.1-B establish independent project ownership and the visible tab strip. The first header uses document icons, a lavender selection line, a dirty dot and a temporary File menu in one row.

## Layout and visual language

- Use dark slate and charcoal surfaces, a coordinated light theme, and lavender and purple interaction accents. Keep the mint-green musical playhead distinct from the blue editing selection, white recording playhead and amber synchronization markers.
- Put project tabs across the top, with the FretForge brand opening the application menu. Use a collapsible icon sidebar, a fixed bottom transport and a compact Practice toolbar. Give filenames, dirty state and focus accessible text equivalents.
- Maximize practical tablature visibility. Make the recording panel resizable on the right and keep official player controls visible. Preserve existing score rendering, playback and independent notation zoom.
- Bring Quick, Assisted and Advanced Sync into Practice. Preserve the marker table, repeat occurrence selection, timeline preview and exclusive Reference Synth audition. Keep the Sync Editor accessible until the new placement covers its workflows.
- Use rounded controls and consistent icons. Aim for an initial tooltip delay of about 250 ms, with keyboard access to the same help. Use subtle transitions and provide reduced motion.
- Illuminate sounding notes and chords in green, with a 100 ms fade after release. Drive the indication from musical playback timing. Preserve reduced-motion accessibility and readable note details.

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

Use `src/ui/design` when migrating a workspace. The module owns egui styling, semantic colors, type roles, vector icons, dimensions, control treatments and tooltip behavior. Theme switching updates the native client area immediately. Theme and reduced motion are application preferences. The system controls the native Windows title bar.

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
