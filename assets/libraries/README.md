# FretForge Recorded GM 1.1

The library has two files. `fretforge-recorded-gm.sf2` is 67,347,670 bytes with SHA-256 `b032bb978850516acd18bc83a8cfec62397da84af329479fd6089e49608e44de`. `fretforge-raw-guitar.sf2` is 44,715,490 bytes with SHA-256 `f61f5272a01bcef1b8a223c2483b7f7e47632f8b221429043ee8560337b12c0b` and holds the electric guitar for programs 27 to 30. Keep the adjacent FluidR3 MIT copyright/permission notice and upstream README, and the FreePats CC0 notice with redistributions. The existing original Compact GM remains available independently.

## Proposed local checkpoint storage

Keep all bundled SF2 files as ordinary Git blobs in the initial local checkpoint, alongside their notices and provenance. Cargo embeds the files at build time, so this keeps a checkout buildable offline without a separate asset fetch or Git LFS setup. Version 1.0 of the recorded bank added about 84 MiB to repository history. Version 1.1 adds about 107 MiB more, because Git keeps the old file. Review storage again before distributing the repository or tracking revisions of the bank. The builder's upstream input banks, derived test output, and personal SoundFonts belong outside the checkpoint.

| Extracted upstream file and release | Rights and provenance | Bytes | SHA-256 |
| --- | --- | ---: | --- |
| [FluidR3 GM 3.1](https://github.com/pianobooster/fluid-soundfont/releases/tag/v3.1) | MIT, Frank Wen and contributors listed in the upstream README | 148398306 | `74594e8f4250680adf590507a306655a299935343583256f3b722c48a1bc1cb0` |
| [FSBS Electric Guitar Direct, bridge, 2022-09-11](https://freepats.zenvoid.org/ElectricGuitar/clean-electric-guitar.html) | CC0, unamplified electric guitar, FreePats | 218216346 | `cd0b9d1e239148c3ad29acc43090b463c6d887f7d3cecb05b4b292be84a86fd8` |
| [YR finger bass, 2019-09-30](https://freepats.zenvoid.org/ElectricGuitar/clean-electric-bass.html) | CC0, Yamaha RBX bass recorded by Andrea Biasior, edited by Roberto | 4220300 | `bd1332696f61c0cb254ce7f202fb6b945ff46ccb1dcdd62e345a50bde3afb165` |
| [YR picked bass, 2019-09-30](https://freepats.zenvoid.org/ElectricGuitar/clean-electric-bass.html) | CC0, same recording project, picked articulation | 3527750 | `b16f6666486f42c6c4bde19a62462f0cda8b0f1d0ce72ad8ec51a557118d03ae` |
| [Spanish classical guitar, 2019-06-18](https://freepats.zenvoid.org/Guitar/acoustic-guitar.html) | CC0, recorded by Roberto in 2008 with an AKG P120 | 19822546 | `0d4c08ea8c1c8924b3829084b0c8778f6d6b906f331e44fde51bc159f76b03b9` |

Run `python examples/build_recorded_bank.py <extracted-source-root> assets/libraries/fretforge-recorded-gm.sf2`. Place FluidR3_GM.sf2 in that directory and put the bass, picked bass and classical guitar banks under bass, picked and nylon subdirectories respectively. The builder reduces FluidR3's sample rate and retains its GM and percussion coverage. It substitutes recorded patches for nylon guitar and fingered and picked bass, and leaves out programs 27 to 30.

Run `python examples/build_guitar_bank.py <direct-guitar.sf2> assets/libraries/fretforge-raw-guitar.sf2` for the electric guitar. It keeps the first two takes of each note and picking strength, up to 8 seconds each with a fade. Presets 0 and 1 are the two takes of open notes, 2 and 3 a punchy palm mute, and 4 and 5 a looser, heavier palm mute. The mutes use the same recordings with a closing filter and a faster decay. Notes below B1 use the lowest recording at a lower pitch. The recording has no amplifier, so `src/audio/amp.rs` adds one during playback. Use Python 3.10 or later.

The full FreePats clean and distortion SF2s and the original FluidR3 GM may be imported locally in Settings for comparison. FretForge does not automatically download these. GeneralUser GS 2.0.3 was evaluated for distribution, and its license describes uncertain provenance for portions of its sample set. The standalone FreePats steel-string library has separate GPLv3+ terms with an exception. This bundle uses FluidR3's steel-string program. [GeneralUser GS license](https://github.com/mrbumpy409/GeneralUser-GS/blob/684543d5e5efaef08d02be50dcda8d552478fa60/documentation/LICENSE.txt) · [FreePats steel-string source](https://freepats.zenvoid.org/Guitar/steel-acoustic-guitar.html)

