# FretForge Recorded GM 1.0

The bundled SF2 is 87,902,576 bytes. Its SHA-256 is `e9f670889c054af009e7b491ca1cac19e86fa8dc81ecd997bbd20c31adfbed97`. Keep the adjacent FluidR3 MIT copyright/permission notice and upstream README, and the FreePats CC0 notice with redistributions. The existing original Compact GM remains available independently.

## Proposed local checkpoint storage

Keep both final bundled SF2 files as ordinary Git blobs in the initial local checkpoint, alongside their notices and provenance. Cargo embeds both files at build time, so this keeps a checkout buildable offline without a separate asset fetch or Git LFS setup. The recorded bank adds about 84 MiB to repository history. Review storage again before distributing the repository or tracking revisions of the bank. The builder's upstream input banks, derived test output, and personal SoundFonts belong outside the checkpoint.

| Extracted upstream file and release | Rights and provenance | Bytes | SHA-256 |
| --- | --- | ---: | --- |
| [FluidR3 GM 3.1](https://github.com/pianobooster/fluid-soundfont/releases/tag/v3.1) | MIT, Frank Wen and contributors listed in the upstream README | 148398306 | `74594e8f4250680adf590507a306655a299935343583256f3b722c48a1bc1cb0` |
| [FSBS clean #1 bridge small, 2026-08-07](https://freepats.zenvoid.org/ElectricGuitar/clean-electric-guitar.html) | CC0, recorded Fender guitar and amplifier, FreePats | 10854982 | `a58803acd8640a06a0a1a277a16ff4cd2610d9eab5fd6793741db4730c12f594` |
| [FSBS distortion #2 bridge, 2022-09-11](https://freepats.zenvoid.org/ElectricGuitar/distorted-electric-guitar.html) | CC0, recorded Fender guitar, amp and effects, FreePats | 392689320 | `2859f619d97de590fe94bf57102b741eacefd2782de22a88b7e26a4de512d488` |
| [YR finger bass, 2019-09-30](https://freepats.zenvoid.org/ElectricGuitar/clean-electric-bass.html) | CC0, Yamaha RBX bass recorded by Andrea Biasior, edited by Roberto | 4220300 | `bd1332696f61c0cb254ce7f202fb6b945ff46ccb1dcdd62e345a50bde3afb165` |
| [YR picked bass, 2019-09-30](https://freepats.zenvoid.org/ElectricGuitar/clean-electric-bass.html) | CC0, same recording project, picked articulation | 3527750 | `b16f6666486f42c6c4bde19a62462f0cda8b0f1d0ce72ad8ec51a557118d03ae` |
| [Spanish classical guitar, 2019-06-18](https://freepats.zenvoid.org/Guitar/acoustic-guitar.html) | CC0, recorded by Roberto in 2008 with an AKG P120 | 19822546 | `0d4c08ea8c1c8924b3829084b0c8778f6d6b906f331e44fde51bc159f76b03b9` |

Run `python examples/build_recorded_bank.py <extracted-source-root> assets/libraries/fretforge-recorded-gm.sf2`. Place FluidR3_GM.sf2 in that directory and put the five FreePats banks under clean, dist, bass, picked and nylon subdirectories respectively. The builder reduces FluidR3's sample rate and retains its GM and percussion coverage. It substitutes recorded patches for nylon guitar, clean and derived muted guitar, overdrive and distortion, and fingered and picked bass. The compact overdrive and distortion use different recorded strike layers and reduced mono regions. A1 and B1 use pitch-shifted low recorded regions where original instrument coverage ends above those notes. This preserves the target pitch with fewer distinct low-note samples.

The full FreePats clean and distortion SF2s and the original FluidR3 GM may be imported locally in Settings for comparison. FretForge does not automatically download these. GeneralUser GS 2.0.3 was evaluated for distribution, and its license describes uncertain provenance for portions of its sample set. The standalone FreePats steel-string library has separate GPLv3+ terms with an exception. This bundle uses FluidR3's steel-string program. [GeneralUser GS license](https://github.com/mrbumpy409/GeneralUser-GS/blob/684543d5e5efaef08d02be50dcda8d552478fa60/documentation/LICENSE.txt) · [FreePats steel-string source](https://freepats.zenvoid.org/Guitar/steel-acoustic-guitar.html)

