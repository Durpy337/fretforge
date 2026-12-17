//! Offline WAV and signal comparisons from an original CC0 test phrase.
#[path = "../tests/fixtures/grace_audio.rs"]
mod grace_audio;

use std::{
    collections::HashMap,
    error::Error,
    fs,
    io::{self, BufWriter, Write},
    path::Path,
    sync::Arc,
};

use fretforge::audio::{
    bank::{BankSet, Library, Preset},
    sequence::Sequence,
    synth::{Command, Renderer, TrackMix},
};
use grace_audio::{GRACE_TICK, Ornament, PRINCIPAL, phrase, pitch_fit};

const RATE: u32 = 48_000;

fn main() -> Result<(), Box<dyn Error>> {
    let directory = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "target/grace-audio".into());
    let directory = Path::new(&directory);
    fs::create_dir_all(directory)?;
    let (banks, warning) = BankSet::load(None, Library::Recorded)?;
    if !warning.is_empty() {
        return Err(warning.into());
    }
    let banks = Arc::new(banks);
    println!(
        "program,ornament,speed,gate_ms,signal_span_60dbfs_ms,grace_rms_dbfs,principal_rms_dbfs,grace_to_principal_db,static_fit,trajectory_fit"
    );
    for program in [27, 30] {
        let mut reference = HashMap::new();
        for (ornament, label) in [
            (Ornament::Picked, "picked"),
            (Ornament::Hammer, "hammer"),
            (Ornament::Bend, "bend"),
            (Ornament::Slide, "slide"),
            (Ornament::Absent, "no-grace"),
        ] {
            let song = phrase(ornament);
            let mix = [TrackMix {
                mixer: (&song.tracks[0].mixer).into(),
                preset: Preset { bank: 0, program },
            }];
            let seq = Arc::new(Sequence::new(&song)?);
            let principal = seq
                .notes
                .iter()
                .find(|n| n.source_note == PRINCIPAL)
                .ok_or("missing principal")?;
            for (percent, speed) in [(25, 0.25), (50, 0.50), (75, 0.75), (100, 1.0), (200, 2.0)] {
                let sample = |seconds| Sequence::sample_at(seconds / speed, RATE) as usize;
                let mut engine =
                    Renderer::with_banks(seq.clone(), banks.clone(), RATE, &mix, 0.65)?;
                engine.command(Command::Play {
                    seconds: 0.0,
                    speed,
                    revision: 1,
                });
                let frames = sample(seq.order.end()) + RATE as usize / 4;
                let mut pcm = Vec::with_capacity(frames);
                engine.render(frames, |l, r| pcm.push((l + r) * 0.5));
                let end = sample(principal.on);
                let start = sample(seq.timeline.seconds_at(f64::from(GRACE_TICK)));
                let gate = &pcm[start..end];
                let above_floor = gate
                    .iter()
                    .position(|x| x.abs() >= 0.001)
                    .zip(gate.iter().rposition(|x| x.abs() >= 0.001));
                let signal_span = above_floor.map_or(0, |(first, last)| last + 1 - first);
                let principal_db = rms_db(&pcm[end..end + RATE as usize / 50]);
                let grace_db = rms_db(gate);
                let ms = |samples| samples as f64 * 1000.0 / f64::from(RATE);
                if matches!(ornament, Ornament::Picked) {
                    reference.insert(percent, gate.to_vec());
                }
                let reference_gate = &reference[&percent];
                let steady = pitch_fit(gate, reference_gate, |_| 0.0);
                let moving = pitch_fit(gate, reference_gate, |fraction| match ornament {
                    Ornament::Bend => 200.0 * fraction,
                    Ornament::Slide => 200.0 * (fraction * 3.0 - 2.0).max(0.0),
                    _ => 0.0,
                });
                println!(
                    "{program},{label},{percent},{:.3},{:.3},{grace_db:.2},{principal_db:.2},{:.2},{steady:.4},{moving:.4}",
                    ms(gate.len()),
                    ms(signal_span),
                    grace_db - principal_db
                );
                wav(
                    &directory.join(format!("gm{program}-{label}-{percent}.wav")),
                    &pcm,
                )?;
            }
        }
    }
    Ok(())
}

fn rms_db(samples: &[f32]) -> f64 {
    let mean =
        samples.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>() / samples.len().max(1) as f64;
    10.0 * mean.log10()
}

fn wav(path: &Path, samples: &[f32]) -> io::Result<()> {
    let mut out = BufWriter::new(fs::File::create(path)?);
    let size = (samples.len() as u32) * 2;
    out.write_all(b"RIFF")?;
    out.write_all(&(size + 36).to_le_bytes())?;
    out.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0")?;
    out.write_all(&RATE.to_le_bytes())?;
    out.write_all(&(2 * RATE).to_le_bytes())?;
    out.write_all(b"\x02\0\x10\0data")?;
    out.write_all(&size.to_le_bytes())?;
    for &sample in samples {
        out.write_all(&((sample.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes())?;
    }
    out.flush()
}
