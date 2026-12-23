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
