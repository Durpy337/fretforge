# Original modern Guitar Pro fixtures

The original notation in these fixtures is dedicated to the public domain under CC0-1.0. The scores contain no transcriptions of commercial music or proprietary samples. [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/)

| Fixture | GPIF version | Provenance |
| --- | --- | --- |
| `harbor-gp7.gp` | 7.5.0, GP7 encoding | Original Harbor Signal score encoded with `fixtures/gp_modern.rs` and the shared GPIF study in `fixtures/gpx.rs`. GP7 fields include staff properties, sounds, MIDI connections and drum-kit articulation IDs. The score is Deflated in a ZIP. |
| `breakwater-gp8.gp` | 8.1.3, GP8 encoding | Original Breakwater Test score exported directly by alphaTab 1.9.0 using its Guitar Pro exporter. The exporter writes a ZIP with the score and three binary display files. |
| Harbor GP8 generated in tests | 8.1.3, GP8 encoding | Original Harbor Signal GPIF with an asset reference, backing track, and SyncPoint automation. Its Stored ZIP includes an opaque test payload under the embedded audio path so the test can verify score-only parsing. |

The Breakwater source below can be loaded with alphaTab's `AlphaTexImporter.initFromString` and exported with `Gp7Exporter.export`. alphaTab's exporter writes GP8 8.1.3 in its GPIF and 7.0 in its ZIP VERSION. [alphaTab exporter](https://github.com/CoderLine/alphaTab/blob/develop/packages/alphatab/src/exporter/Gp7Exporter.ts)

```text
\title "Breakwater Test"
\artist "FretForge"
\tempo 152
\track "Eight-string study" \staff {tabs} \tuning E4 B3 G3 D3 A2 E2 B1 E1 \instrument 27
. :4 (0.8 2.7) 3.8 r 2.6 |
\ts 6 8 :8 2.5 3.5 5.5 3.5 2.5 r
\track "Keys" \staff {score} \instrument 0
:4 C4 E4 G4 r | :8 C4 D4 E4 F4 G4 r
```

The opening eight-string chord sounds MIDI 28 and 37. The first keyboard note sounds MIDI 60. The written meters are 4/4 and 6/8 at 152 BPM. The Rust test asserts both string and fret positions for the guitar and verifies that the keyboard uses pitch-only notes. Breakwater also checks that a file can declare GP8 when its ZIP VERSION is 7.0.
