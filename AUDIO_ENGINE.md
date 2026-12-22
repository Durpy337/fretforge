# FretForge audio engine

Milestone 004 adds synthesized multitrack playback and retains a selectable silent preview. FretForge v0.1.0 reads native format versions 1 and 2 and writes version 2.

## Playback pipeline

1. `audio::repeats::PlaybackMap` expands written measure order into bounded occurrences. It records written and expanded ticks, written tempo offsets, and cumulative elapsed seconds for each occurrence.
2. `audio::sequence::Sequence` compiles score events into scheduled attacks and releases. It resolves ties, articulation timing, concurrent voices and tracks, and indexes active notes for seeking. Note-offs sort before note-ons at the same position.
3. `audio::synth::Renderer` owns one RustySynth instance per track. Each instance shares the immutable bank. Per-track gain, stereo balance, mute, and solo are applied after synthesis. Six-millisecond gain smoothing handles mixer changes. The master output uses a soft knee above 0.8 and remains within the output range.
4. `audio::device` selects the CPAL device and builds the stream. On Windows this uses the default WASAPI backend. It supports PCM float and signed or unsigned integer formats, mono downmix, stereo, and front left/right mapping with surplus channels silent.
5. The project session owns one selected playback source across workspaces. Synthesized playback uses `transport::Transport` and sample-derived positions published by the device callback. Silent practice uses the same score transport and repeat and tempo rules with a monotonic elapsed-time anchor. YouTube playback uses its independent [recording clock](VIDEO_ENGINE.md#shared-controls-and-recording-clock).

## Threads and ownership

The UI session starts a named setup thread on project replacement or explicit audio reconfiguration. That thread validates the score, prepares and bounds the sequence, parses or loads the SF2, initializes the synthesizers, and negotiates a CPAL stream. An already open stream stays alive when switching workspaces or using silent preview. A stale setup result is dropped if its session is replaced.

The CPAL callback owns the mixer and all mutable synthesizer state. It uses stack buffers of 64 frames for mixing and preallocated RustySynth voices. It reads at most 256 small commands from a bounded rtrb SPSC queue per callback and publishes position and diagnostics with atomics. Disk, network, parsing, synth construction, UI calls, and logging stay off this callback. The UI owns the stream handle and drops it on replacement or shutdown.

The engine advances from an absolute anchor plus a counted number of samples. Event times are derived from absolute score ticks. Speed changes establish a new anchor at the current sample position while retaining event order and active voices. Speed applies to musical event timing and controller phases. Sample pitch and device sample rate stay fixed.

The visual playhead estimates presentation time from CPAL's output timestamp and a sample counter. The estimate is bounded by the rendered samples. The visual offset in Audio Settings compensates for remaining device latency. Positive offsets move the cursor ahead. Device or callback failure falls back to silent preview at the last available position. The diagnostics show the opened configuration, observed callback frame count, estimated device delay, active scheduled voices, peak level, voice steals, limited samples, stream errors, and xruns when CPAL reports them. A requested buffer is distinct from the observed callback size.

## Reference Synth scheduling

The reference audition reuses the expanded playback order, tempo map, paired attacks and releases, controller lanes, and articulation compilation. The setup worker remaps note boundaries into absolute recording seconds. Quick Sync supplies an offset or affine fit. Advanced Sync supplies its validated piecewise anchors. Assisted Sync uses those same mappings. Events are clipped to the intersection of the map, the score and the known recording duration. An audition beginning within a sustained note uses the existing quieter sustain reconstruction.

The renderer reads its event clock from device samples since the captured cue. Each articulation query inverts the current segment to recover the expanded score tick. An anchor boundary can change the rate of a bend or vibrato without adding any attack, seek or change in instrument pitch. Event times stay absolute, so rounding to the nearest output sample has a half-sample bound and does not accumulate. A 48 kHz stream has a 10.417 µs scheduling quantization bound before device and sample-envelope latency.

The exclusive audition uses the captured video rate once to convert media seconds to device frames. A signed compensation of `c` output seconds moves the initial media coordinate to `cue − c × rate`. The saved map and export timing stay intact. The synth starts with its usual gain ramp. Returning requests a gain ramp to zero and allows 45 ms before releasing the local stream and reopening the player. The setup never creates a competing playback clock while the recording is active. There is no continuous clock correction or recovery threshold in this workflow.

The callback uses its existing bounded commands and synth allocations. The selected-track mode applies a temporary track filter with the track's Mixer volume, pan, mute and preset. Full arrangement uses existing Mixer solo and mute semantics. Track and Mixer changes send bounded updates. Output settings such as the device and library configuration are picked up on the next audition. The normal score transport stays parked. Device failure or invalidation releases the output, and another audition requires an explicit action and a fresh player cue.

The ten-minute deterministic study measured 5.208 µs median and 10.417 µs p95 and maximum scheduling error at 48 kHz. The largest change in quantization error from first to last attack was 10.417 µs. PCM tests at 44.1 and 48 kHz verified attacks on the intended sample and relocation during the next requested render block. The 48 kHz release renderer benchmark used 4,500 blocks of 256 frames. The reference measured 0.0133 ms median, 0.0270 ms p95, and 0.0409 ms maximum against a 5.333 ms buffer budget. Those measures describe the internal schedule and renderer. Audible timing depends on the recording, confirmed cue, device and instrument envelope.

## Recording practice timing

Recording loops share the expanded musical range resolver and trainer settings with synthesized practice. A fresh browser observation confirms each recording pass. A monotonic timer manages rests, visual count-in and recovery timeouts. The existing eight-millisecond synthesized loop minimum is specific to the audio renderer. Recording practice uses a 1.5-second minimum at its fastest rate. Audible metronome and count-in remain available in synthesized playback. Entering Reference Synth releases the recording practice session, keeps its local boundaries, and returns to a paused recording cue. [Recording practice](VIDEO_ENGINE.md#synchronized-recording-practice)

## Score behavior and limits

- Repeat ends specify total passes. Explicit starts can nest. An unpaired repeat end starts at score entry or after the preceding completed top-level repeat. At a repeat jump, the target measure resumes with its written tempo. Alternate endings filter written measures by repeat pass. Skipped bars add no elapsed playback time. Unsupported navigation signs remain inert. A seek inside the current written measure keeps its occurrence. A seek to another written measure selects the nearest occurrence on the expanded clock.
- Expansion is capped at 100,000 measure occurrences, 300,000 scheduled attacks and one million controller points. Voice processing is capped at 32 tracks and 15 independent melodic channels per track. Loading an over-budget repeat uses written-order silent preview and reports the limit. The score remains intact.
- The expanded terminal boundary gives authored playback duration at 100%. Each occurrence contributes its actual written span under the authored tempo map. Compensated summation limits floating-point accumulation across repeated bars. Audio scheduling, silent transport, synchronization and progress use that boundary. The effective running time divides it by playback speed. Count-in, loop rests and natural output tails are separate. Unsupported navigation can change the duration relative to source playback.
- Each melodic note has a separate MIDI channel, including overlapping notes of the same pitch. Note-off messages identify the scheduled note, so an old note-off cannot stop a replacement voice. When channels are exhausted, the oldest sounding channel is reused. Melodic channels each have a ±48-semitone pitch-bend range. Drum kits use MIDI channel 10 and allow different keys together. Reattacking an identical drum key replaces that key's earlier attack.
- Pause, stop, seek, and instrument changes clear affected voices and stale controllers. Seek and resume reconstruct the newest sustained melodic voices at the target, with a fresh, quieter attack and the controller phase evaluated at that position. Drum hits that began before a seek stay skipped. SoundFont envelope and sample phase are approximations on sustain reconstruction. Natural end allows a short release tail.
- Tied adjacent notes sustain across an expanded pass without a second attack. Let ring extends gates up to two quarter notes or the next relevant attack. Staccato shortens gates and accents raise velocity. Tremolo picking reattacks at the explicit subdivision. Amplitude tremolo uses expression, while bends, releases, vibrato, and whammy bar curves use pitch modulation. Grace notes use their sounding timing. Slides use short pitch ramps and may soften the target attack. Hammer-ons and pull-offs use quieter attacks, palm mute and dead notes use shorter gates, and harmonics use an octave-bright approximation. Specialized attack samples, trills, pick scrapes, sweep picking, and other detailed technique audio are pending. All original technique data remains in the score.
- The composer uses 480 ticks per quarter note. The scheduler retains irregular integer durations without quantizing them to conventional note values. Imports round exact cumulative rhythm boundaries once. The maximum boundary error is half a tick, or 0.52 ms at 120 BPM. Tuplet metadata drives engraving and the integer event grid drives playback. Rendering actual audio for recorded media, sample time stretching, plugins, effects chains, and advanced amplification remain future work.

## SoundFont provision

The bundled fallback **FretForge Compact GM 1.0** is an original offline SF2 bank by FretForge contributors. Its single-layer PCM samples come from the repository generator. It exposes all 128 GM program slots plus a standard drum kit, with shared sample families and distinct primary guitar and bass voicings. It has intentionally basic timbres. Under Audio Settings, choose a local SF2 and apply the change to use a more detailed bank. Projects can carry a registered library preference. Archive contents cannot open a bank, access a path, or open a device.

The loader limits SF2 files to 128 MiB, checks RIFF and table sizes, and validates instrument region and sample ranges before building a stream. A missed or invalid saved custom bank falls back to the bundled bank and reports the error. SF3, proprietary banks, and external patch dependencies are outside scope.

The author of GeneralUser GS 2.0.3 permits software use of the complete bank but documents unresolved provenance for some included samples. FretForge bundles its own bank instead. [GeneralUser GS upstream license notice](https://raw.githubusercontent.com/mrbumpy409/GeneralUser-GS/684543d5e5efaef08d02be50dcda8d552478fa60/documentation/LICENSE.txt)

Program indexing is zero-based throughout. Program 0 is acoustic grand piano, 24 nylon guitar, 25 steel acoustic, 27 clean electric, 29 overdrive, 30 distortion, 33 fingered bass, and 34 picked bass. UI or reference lists that number instruments 1–128 must subtract one. MIDI drum bank 128 program 0 is the standard kit. Unrecognized/missing selected bank presets use RustySynth's fallback.

## Verification and measurements

- Deterministic tests cover score timing, repeat mappings and limits, voice scheduling and overload, controller isolation, seek/resume and cleanup, mixing, protection, SF2 validation, PCM types, and fallback. Run `cargo test` for the default suite.
- On an Intel Core i9 desktop on Windows 10, release-mode offline rendering of 3,000 Copper Switchyard buffers at 48 kHz stereo f32 and 256 frames measured **0.027 ms mean, 0.044 ms p95, 0.061 ms maximum**, versus a **5.333 ms** buffer duration. The run covers about 16 seconds of score time with three instrument tracks and overlapping notes. It measures renderer CPU time without device I/O or graphical rendering.
- The Windows device probe drove the Logitech PRO X playback endpoint through WASAPI at **48 kHz, eight channels, f32**. It observed 480-frame callbacks, a **31.2 ms** output-delay estimate, PCM peak **0.114**, and zero reported stream errors in the three-second probe. This verifies digital output to the device. Human listening and hardware loopback latency measurement were outside the available verification.
- The native UI smoke test exercised synthesized and silent modes, forward and backward seeking, volume/pan and mute/solo, preset changes, the written 12-to-9 repeat at 2×, workspace switching, visual-offset persistence, and closing while playing. Debug-build Practice `App::update` CPU time across **323 playing updates** measured **1.614 ms p50** and **1.893 ms p95**. This excludes GPU work and display presentation.
- Reproduce the offline measurement with `cargo test --release --test audio measure_demo_buffers -- --ignored --nocapture`. The explicit Windows endpoint probe is `cargo test --test audio windows_device_probe -- --ignored --nocapture`.


## Milestone 004.1 library routing and audition

The previous GM indexing already selected the intended guitar patches. Their periodic PCM and similar decay envelopes gave the synthetic, keyboard-like timbre. The preferred offline default is now the 83.83 MiB FretForge Recorded GM derivative, with Compact GM as the lightweight fallback. It uses zero-based GM program indices. On bank 0, nylon, steel, clean, muted, overdriven, distorted, fingered bass and picked bass are 24, 25, 27, 28, 29, 30, 33 and 34 respectively. Piano is 0. Drum kits use bank 128. Full source versions, attribution, licenses and hashes are in [the asset manifest](assets/libraries/README.md).

Settings registers up to one custom SF2 in addition to the embedded libraries. A valid explicitly selected single-preset library can serve that preset even when its original program differs. Otherwise routing tries the track preference, configured default and bundled fallbacks using exact patch matching. The external SF2 size limit is 448 MiB. The audition uses an independent output stream while Settings is open and plays the same original phrase through different presets. A device can reject a concurrent stream, in which case Settings shows the error.

The old Mixer preset change reset active synth voices. Cutting a sustained waveform at an arbitrary sample creates a discontinuity and is a plausible source of the reported clicks. Live changes now update routing only. Existing voices keep their original programmed patch and controllers through note-off and release. The latest selection applies at the next attack. A track has a bounded set of preallocated synth layers with up to 15 independent melodic channels per loaded library; percussion still shares a channel. Mixer ramps smooth gain and pan changes. All bank parsing and synth allocation occur outside the callback, and changes leave the stream and transport running. Seek, stop and pause still clear old voices. A synth channel can be exhausted during dense overlaps, and sound still reflects the limitations of SF2 envelopes and pitch-shifted samples.

On Windows 10 with an Intel Core i9 desktop, an optimized offline Copper Switchyard benchmark ran 3,000 stereo buffers of 256 frames at 48 kHz (5.333 ms per buffer). Compact loaded in 0.4 ms and processed buffers at 0.028 ms mean, 0.047 ms p95 and 0.116 ms max. Recorded plus Compact loaded in 66.8 ms and took 0.084 ms mean, 0.116 ms p95 and 0.208 ms max. These CPU measurements exclude device scheduling. The sustained PCM regression compares samples directly under 1,200 live route changes. Fundamental checks on recorded clean and distorted A1 and B1 matched the expected pitches within 1.9 Hz.


The 004.1 native smoke run used WASAPI, Logitech PRO X, 48 kHz, eight f32 channels and 480-frame callbacks. It observed a moving cursor, advancing playback through the Mixer controls, zero reported stream errors or xruns at those checks, and automatic Practice following after manual browsing and workspace reentry. The separate audition smoke reached the native endpoint. Thirty-one instrumented Practice updates took 1.723 ms median and 2.194 ms p95 CPU time. Human listening verification of the new bank and switching behavior remains open.

One configured custom SF2 is prepared even when the current score has no custom tracks, so choosing it during playback can remain a routing-only change. The bundled recordings share a decoded bank between overlapping streams. Full-size optional packs are user-managed, and only one custom pack can be active at a time.

## Milestone 005 practice scheduling

Practice stores A and B as written ticks and resolves them to a half-open range on the expanded playback map before sending a small command to the renderer. The current or nearest occurrence anchors A. B maps to the first following occurrence of the measure containing the last included written tick. A full-score loop uses the entire expanded timeline. A seek past B plays outside the loop until the next Play command or loop selection. An enabled loop selected during playback enters at A if the current position is outside the range.

The renderer splits its existing render blocks at B and skips events at that boundary. It fades down the final four milliseconds, resets old voices and controllers, and uses the bounded seek index to reconstruct sustained melodic notes at A. Attacks exactly at A follow the ordinary event cursor. The next pass carries the previous boundary's sample-rounding residual, including at trainer speed changes. Loops must last at least 8 ms on the unscaled score clock. Sustain phase at the destination uses the existing SoundFont reconstruction approximation.

The click is an original 18 ms decaying sine pulse. Accents and regular clicks have distinct frequencies. The renderer calculates upcoming pulses from the expanded occurrence, written meter grid, and tempo map. Count-in holds the musical position and schedules clicks at the destination tempo, scaled by speed. Click level is independent of track mute and solo, and passes through master gain and protection. Rest and count-in frames are generated by the device callback, with countdown and training status published through the existing clock snapshot. Silent preview supports the same loop region and optional rest using its existing monotonic clock.

The trainer changes speed only at completed eligible loop boundaries. A seek or pause inside the region invalidates the interrupted pass. Stop never awards a repetition. A fresh complete pass starts at A. Stage progress persists across pause and stop during the session. Boundary or manual speed changes cancel the trainer. All practice commands and callback state are fixed-size. Loop reset uses preallocated synth layers, with no stream restart, disk I/O, or bank load.

Use the opt-in release renderer benchmark with `cargo test --release --test audio measure_practice_buffers -- --ignored --nocapture`. Use `cargo test --test audio windows_practice_device_probe -- --ignored --nocapture` for WASAPI count-in, loop and trainer clock publication, PCM output, diagnostics, and stop cleanup.

The Milestone 005 release benchmark used Copper Switchyard with Recorded GM, three tracks, metronome subdivisions, count-in, loop rest, and speed training. On Windows 10 and an Intel Core i9 desktop, 3,000 stereo f32 buffers of 256 frames at 48 kHz took **0.033 ms mean, 0.080 ms p95, and 0.138 ms maximum** CPU time against a 5.333 ms buffer duration. It recorded four loop wraps, PCM peak 0.230, and zero limited samples. The benchmark includes both playing and waiting buffers and excludes device scheduling and the UI.

The separate WASAPI practice probe used the Logitech PRO X endpoint at 48 kHz, eight f32 channels and 480-frame callbacks. It saw a 31.8 ms estimated device delay, peak PCM 0.176, five completed loops, zero reported errors or xruns, and no active scheduled voices after Stop. The probe verified digital output and clock state. Human listening for loop seams and live preset-switch crackle remains pending.

## Written grace-note engraving

The `GraceNote` link and optional borrowing metadata inform the tablature's written positions. Synthesis uses native sounding onsets and durations. Scheduled attacks carry their originating note UUID for inspection. The synth and inspector evaluate the same modulation curves, so a grace bend uses the explicit pitch curve once. A tied continuation extends the original attack in playback order. Neither engraving nor the inspector adds a playback clock.

## Short grace-note synthesis

The recorded GM 30 preset has about 1.3 ms of volume-envelope delay and a roughly 1 ms nominal attack. Recorded sample content adds its own transient. At 152 BPM a 15-tick grace has a 12.34 ms gate at normal speed. The original PCM comparison showed a key 59 contribution before key 61, with the old generic velocity factor reducing velocity 95 to 72. This cost 4.8 dB in the pre-principal window across the tested speeds. With the factor removed, graces use their authored velocity and other explicit dynamic markings still apply. The existing softer attack on the destination of a hammer, pull-off, or legato slide is retained.

Pitch curves on graces up to a sixty-fourth note use the existing eight-frame RustySynth block while the affected voice is active. The regular mixer quantum is 64 frames. At 48 kHz, the nominal curve update interval goes from 1.33 ms to 0.17 ms during those ornaments. A release uses the pitch at its exact score endpoint. Note boundaries still come from the sample clock, with up to seven buffered synthesis frames before a new command reaches generated audio. No instruments, envelopes, score durations, or following onsets changed.

The original CC0 Short Ornament Study uses recorded programs 27 and 30. At 48 kHz the GM 30 hammer produced the following measurements with master gain 65%. The signal span is the first-to-last sample above −60 dBFS before the principal. It is a measurement threshold. The release can overlap the principal, and audibility depends on the listener and mix.

| Speed | 15-tick gate | Signal span after correction | Before / after grace RMS |
| --- | ---: | ---: | ---: |
| 25% | 49.33 ms | 47.81 ms | −38.96 / −34.14 dBFS |
| 50% | 24.67 ms | 23.19 ms | −43.14 / −38.32 dBFS |
| 75% | 16.44 ms | 14.85 ms | −47.60 / −42.78 dBFS |
| 100% | 12.33 ms | 10.77 ms | −49.95 / −45.14 dBFS |
| 200% | 6.17 ms | 4.58 ms | −51.06 / −46.25 dBFS |

The corrected hammer waveform matches the picked key-59 control before the principal. A local autocorrelation check measured roughly 247.4 Hz in the 25% reference, compared with 246.9 Hz for MIDI 59. At 100%, the corrected GM 30 bend and slide waveforms correlated at 0.999 and 0.998 with the reference warped by the intended trajectory. The no-grace control had zero PCM in the same pre-principal window. The new tests cover 44.1, 48, and 96 kHz, varied callback sizes, pitch trajectories, repeat expansion, seeking, looping, and a speed change during a grace.

Run `cargo run --locked --example inspect_grace_audio -- target/grace-audio/corrected` to generate the original phrase and report at 25%, 50%, 75%, 100%, and 200%. The output includes WAVs with and without grace and the measured RMS, signal span and pitch-fit correlations. This experiment covers isolated recorded patches. The 12 ms grace remains brief in a full mix. Human listening to the corrected playback is pending.

## Pickups, endings and articulation fidelity

The playback map uses actual written measure lengths. The pickup metronome starts with an accent, with clicks clipped to the written span. Count-in uses full nominal bars at the destination meter and tempo. Seeking keeps the current occurrence when possible and otherwise chooses the nearest played occurrence. A–B resolution remains occurrence-aware. Repeat expansion bounds total visits and diagnoses incompatible scopes and pass lists.

Legacy bend decoding now maps a quarter-tone step to 50 cents. GPIF held pre-bends remain at their authored height. The engine retains independent melodic channels and eight-frame updates during short grace curves. Grouped legacy graces use individual authored velocities within the shared sounding slot.

Milestone 006-B.3 opt-in runs on Windows 10 processed 3,000 release buffers of 256 frames at 48 kHz. The demo averaged 0.028 ms with 0.046 ms p95 and 0.081 ms maximum. The recorded practice case averaged 0.032 ms with 0.078 ms p95 and 0.122 ms maximum, four loop wraps and zero limited samples. The bank comparison reported p95 of 0.046 ms for Compact GM and 0.118 ms for Recorded GM. The viewport benchmark measured 0.370 ms median and 0.453 ms p95 across 300 cached debug updates.

Both explicit WASAPI probes used an eight-channel 48 kHz f32 Logitech PRO X endpoint with 480-frame callbacks and about 31 ms estimated delay. PCM peaks were 0.093 and 0.176. The practice probe completed five loops with zero reported errors or xruns. These measurements cover offline render CPU time and digital device output. Human listening was outside the verification.

## MIDI channel performance

Score compilation keeps note gate, pedal-extended release and expanded onset independently. The MIDI importer retains channel messages on its logical track. The sequencer projects wheel, sensitivity RPN 0, expression and sustain onto the existing expanded tick axis. A compiled lane is shared across that track's scheduled notes. The callback uses binary searches over immutable controller points and does not parse, allocate, or access files for MIDI. It applies the resulting pitch once through each melodic voice's existing pitch wheel and expression controls. Seek and practice loop rebuilds reconstruct pitch and gain from the destination tick. Pedal holds terminate at score end and at written discontinuities when appropriate.

The default is ±2 semitones and the renderer clips to its existing ±48-semitone range. Sustain extends the scheduled sounding gate without modifying the written note or exported MIDI gate. Program changes and other unsupported native controllers are retained for export. Native synthesized voices keep their instrument throughout a live mixer preset change. The eight-frame grace path, SoundFont selection and sample clock remain in use.

The encoded MIDI PCM test measures the recorded low F-sharp at 46.25 Hz, then an authored +600-cent bend at 65.41 Hz. At both 100% and 200% playback the bent output matches the expected spectral peak and remains present after the written gate while the pedal is down. One release run compiled the note plan in 5–53 µs and generated 24,000 frames in 0.60–0.75 ms at 48 kHz. The worst observed callback was 45.3 µs with 120-, 240- and 400-frame blocks. These are offline measurements on the development machine. Human listening is separate.

## Source switching

Selecting a recording pauses the local score transport and releases the device output, including pending output setup and instrument audition. Its position is retained. Returning to synthesized or silent playback disposes of the video before preparing paused local output. Video and browser messages stay on the desktop thread and do not enter the real-time audio callback. The recording clock is projected through the validated marker map for the same tablature paint and follow logic. The existing score tempo and repeat map provide coordinates. The projection leaves local audio at its parked position. Video error, buffering and completion do not start local playback. [Timing and coverage](VIDEO_ENGINE.md#bidirectional-timing-and-coverage).

Legacy tempo events and modern GPIF step points become authored `Song.tempos` entries. `Timeline` integrates the written tempo once, and `PlaybackMap` projects the written intervals into expanded order, including restoring the opening tempo when a repeat reenters a passage. The scheduled synth attacks, silent transport, Quick Sync and Advanced Sync were compared against the same independently authored tempo-step exercise. Recording-specific offsets, scaling and Advanced anchors stay on the recording side of that interface.

## Practice arrangement playback

Pitch-preserving fingering previews and saved alternate selections only invalidate visual geometry. The audio sequence keeps the original tie, controller and fret-dependent articulation context. The fingering solver uses an offline copy of the scheduled gates and expanded sounding releases to prevent string reuse on overlapping notes. An explicit SoundFont change goes through live mixer state. Pitch-changing retuning and transposition open a derived project, dropping old voices and preparing a new sequence at the captured practice position.
