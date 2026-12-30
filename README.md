# FretForge

FretForge is a desktop app for reading, playing and practicing guitar and bass tablature. It is written in Rust and works offline, with no account, subscription or telemetry.

![Practice page with standard notation, tablature and a fretboard showing the current chord](docs/images/practice.png)

**Status:** in development. Version 0.2.0 is the newest release: [download it here](https://github.com/Durpy337/fretforge/releases/latest). FretForge is developed and tested on Windows 10. Windows 11 is a target but has not been verified.

- [Features](#features)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Planned features](#planned-features)
- [Build from source](#build-from-source)
- [Documentation](#documentation)
- [Licenses](#licenses)

## Features

### Tablature

- Wrapped and horizontal layouts, with zoom from 60% to 200%.
- Any number of strings, with standard, drop and custom tunings and capo.
- Ties, bends, slides, hammer-ons, pull-offs, vibrato, palm mutes, harmonics, grace notes and other techniques. Markings can be full, simplified or hidden.
- Rhythm notation, tuplets, repeats, alternate endings, and tempo and meter changes.
- Standard notation above the tablature, or on its own, for guitar and bass parts, with key signatures.
- A moving playback cursor, automatic scrolling, and sounding notes that light up.
- Click anywhere in the score to play from there. Hover over a note for its pitch, string, fret and length.
- A searchable notation guide.

### Composer

![Composer with the Chords and scales panel open beside the tablature](docs/images/chords.png)

- Write and edit tablature with the keyboard or mouse, with undo and redo.
- Note lengths from whole to 32nd, dotted notes, triplets, rests and ties. Measures always stay full.
- Cut, copy and paste, and add or delete measures.
- Type a note name to get suggested positions, type a fret and string such as `4 A`, or move a note to another string at the same pitch.
- A fretboard you can show or hide, for writing and moving notes, with left-handed and flipped views, and fret numbers or note names.
- Techniques: hammer-ons, pull-offs, slides, bends, vibrato, palm mutes, let ring, dead notes, harmonics, grace notes, whammy bar and more, from a toolbar row or single keys.
- Click a tempo, time signature or key signature on the score to change it. A tempo can apply to only some measures. `J` switches a note between its sharp and flat name.
- **Write on the staff:** click a line or space to add a note, and drag it up or down to change its pitch. The app picks the string and fret.
- **Piano roll** for the same part: click to write, drag to move or resize, set loudness, follow a grid, let notes ring under others, and keep spare notes past the end of the song. It also edits the rhythm of imported MIDI guitar and bass parts. Tools stamp playable chords, paint rows of notes, slice, glue, duplicate and connect them. Alt and the mouse wheel switch a note or chord to other strings. Other parts can be shown behind the notes, and a key and scale can be highlighted.
- **Chords and scales:** look up a chord or scale by name, see playable chord shapes for your tuning, hear them and insert them. The panel lists the chords of your key, and names the chord or interval of the notes you select. Drag a chord or scale position onto the score or piano roll to write it there. Scales are marked on the fretboard, one position at a time or on the whole neck, and a position can be inserted as notes.

![Piano roll showing chords, with fret numbers on the notes](docs/images/piano-roll.png)

![A minor pentatonic marked on the fretboard below the score](docs/images/scales.png)

### Practice

![One measure set to repeat, with the loop and training menu open](docs/images/loop.png)

- Playback speed from 25% to 200%.
- A–B loops with draggable ends, a count-in before each repeat and an optional rest.
- A speed trainer that raises the tempo as you repeat a loop.
- Metronome with subdivisions, and count-in.
- Song sections and personal bookmarks.
- A fretboard below the score that also follows synced YouTube videos, with left-handed and flipped views, upcoming notes, and fret numbers or note names.
- **Instrument volumes** in the toolbar, linked to the full Mixer.
- Focus view, which hides everything except the score.
- Tuning and capo changes that keep the pitches, or a separate retuned copy when you want different pitches.
- Automatic fingerings that plan whole passages, so the hand stays in position and chords and techniques stay playable.

### Sound

- Multitrack playback with recorded instruments, included with the app.
- Clean, overdriven and distorted electric guitars played through a built-in amplifier, with full-length palm mutes.
- Sounds chosen automatically for each track, or picked from a short list you can preview.
- Mixer with volume, pan, mute and solo for each track.
- Support for your own SoundFont (SF2) files.
- A choice of audio device, sample rate and buffer size.

### Import and export

| Format | Support |
| --- | --- |
| Guitar Pro 3, 4 and 5 | Import |
| Guitar Pro 6 (GPX) | Import |
| Guitar Pro 7 and 8 (GP) | Import |
| Standard MIDI | Import types 0 and 1, export type 1 |
| FretForge (.ffsong) | Open and save |

- A preview before each import shows the tracks, the song details and anything that could not be converted exactly.
- Every melodic part of a MIDI file becomes playable tablature when you import it, in a tuning that fits. Drums keep their own view.
- Hand-played MIDI is written in ordinary note lengths that are easy to read. Playback keeps the recorded timing.
- **Find Songs Online** searches GuitarProTabs.org and imports the file you choose.
- Guitar Pro and MIDI files can also be imported from a direct web link.

### Play along with YouTube

These features need Windows, the Microsoft WebView2 runtime and an internet connection.

- Watch a video in the official YouTube player beside the tablature.
- **Automatic Sync** plays the video once, listens to it and matches it to the tab. You check, preview and apply the result. No sound is saved.
- **Quick Sync** lines up a song with one offset and an optional drift correction.
- **Assisted Sync** previews a correction at a point you choose, with undo.
- **Advanced Sync** uses markers for recordings whose tempo changes.
- Loops, speed training and count-in also work with the video.
- Compare the video with FretForge's own instruments through the Reference Synth.

### Projects

![Home page with the last song, ways to start a song, and recent songs](docs/images/home.png)

- Several songs open at once in tabs. Each keeps its own position, track, tuning, mixer and unsaved changes, and only one plays at a time.
- New Song setup with instrument, tuning, tempo and time signature.
- A tempo editor, with a remove button for each tempo change.
- A Library of your songs with search, sorting and details, and a Home page to continue where you left off.
- A warning before unsaved work is closed.
- A demo song, *Copper Switchyard*, with the open C, A, G, E and D chords and the A minor pentatonic scale.

### Appearance and accessibility

![The Practice page in the Ocean, Emerald, Sunset and Rose themes, dark and light](docs/images/themes.png)

- Dark and light modes, five color themes, a custom main color and adjustable gradients.
- Keyboard access to the main controls with a visible focus outline, and names for screen readers. Screen readers have not been tested yet.
- Reduced motion and high-contrast notation settings.

## Keyboard shortcuts

| Action | Keys |
| --- | --- |
| New song | Ctrl+N or Ctrl+T |
| Open project | Ctrl+O |
| Save / Save as | Ctrl+S / Ctrl+Shift+S |
| Close project | Ctrl+W |
| Next / previous tab | Ctrl+Tab / Ctrl+Shift+Tab |
| Go to tab 1–8 / last tab | Ctrl+1–8 / Ctrl+9 |
| Play or pause | Space |
| Turn loop on or off | L |
| Set loop start / end | A / B (in Composer, B adds a bend) |
| Metronome / count-in | M / C |
| Close a menu or leave Focus view | Esc |

## Planned features

None of these are available yet, and plans may change. [ROADMAP.md](ROADMAP.md) has the details.

**Next**

- Testing on Windows 11.

**Composer tools**

- Save phrases and drag them into a song.

**Later ideas**

- MusicXML support.
- Community song collections and more song sources.
- Playback of local audio recordings, and automatic sync with them.
- More instrument recordings, amplifier effects and audio plugins.
- Improv Mode: highlight fretboard notes that fit the chords of a YouTube video while you play along.
- Download counts in online search.
- An optional retro FM sound collection.
- A lighter Android version, after the main milestones.

## Build from source

The `develop` branch has the newest work. `main` is for finished releases.

You need [Rust](https://www.rust-lang.org/tools/install) 1.89 or newer. On Windows, you also need the Microsoft C++ Build Tools.

```powershell
git clone https://github.com/Durpy337/fretforge.git
cd fretforge
cargo run --release
```

To build without the YouTube player:

```powershell
cargo run --release --no-default-features
```

To run the tests:

```powershell
cargo test
```

The code is written with other platforms in mind, but only Windows has been tested.

## Documentation

- [Roadmap](ROADMAP.md) and [changelog](CHANGELOG.md)
- [Project file format](PROJECT_FORMAT.md)
- [Importers](IMPORTERS.md) and [online import](ONLINE_IMPORT.md)
- [Audio](AUDIO_ENGINE.md), [arranging](ARRANGEMENT_ENGINE.md) and [video](VIDEO_ENGINE.md)
- [Interface design](UI_DESIGN.md)

## Licenses

FretForge is free software under the [GNU General Public License](LICENSE), version 3 or later. You can use, change and share it. If you share a changed version, its source has to be available under the same license. It comes with no warranty. The songs you write are yours.

Copyright (C) 2026 Durpy337.

The sounds, fonts, icons and code libraries in FretForge keep their own licenses, listed in [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt). The recorded instruments come from FluidR3 (MIT) and FreePats (CC0). See [the sound library notes](assets/libraries/README.md) for sources.

FretForge is not affiliated with Guitar Pro, GuitarProTabs.org or YouTube.
