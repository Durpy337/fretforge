//! Local diagnostic for written (not repeat-expanded) legacy Guitar Pro measures.
use fretforge::{
    audio::sequence::Sequence,
    import::{self, Format, MAX_INPUT_BYTES},
    music::EventKind,
    transport::Timeline,
};
use std::io::Read;
use std::{error::Error, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [file, track, first, last] = args.as_slice() else {
        return Err("usage: cargo run --example inspect_import -- FILE TRACK FIRST_MEASURE LAST_MEASURE (one-based)".into());
    };
    let track: usize = track
        .parse::<usize>()?
        .checked_sub(1)
        .ok_or("track must be positive")?;
    let first: usize = first
        .parse::<usize>()?
        .checked_sub(1)
        .ok_or("measure must be positive")?;
    let last: usize = last.parse()?;
    let mut data = Vec::new();
    std::fs::File::open(file)?
        .take(MAX_INPUT_BYTES as u64 + 1)
        .read_to_end(&mut data)?;
    let imported = import::import(&data, Path::new(file).file_name().and_then(|n| n.to_str()))?;
    let mut source = guitarpro::Song::default();
    match imported.report.format {
        Format::Gp3 => source.read_gp3(&data)?,
        Format::Gp4 => source.read_gp4(&data)?,
        Format::Gp5 => source.read_gp5(&data)?,
    }
    for (i, t) in source.tracks.iter().enumerate() {
        println!("Track {}: {} {:?}", i + 1, t.name, t.strings);
    }
    let src = source.tracks.get(track).ok_or("track out of range")?;
    if first >= last || last > src.measures.len() {
        return Err("invalid measure range".into());
    }
    let song = &imported.project.song;
    let timeline = Timeline::new(song);
    let native = &song.tracks[track];
    for (measure, bar) in src.measures.iter().enumerate().take(last).skip(first) {
        for (voice, part) in bar.voices.iter().enumerate() {
            for (beat, b) in part.beats.iter().enumerate() {
                println!(
                    "Decoded M{} V{} beat {} start {:?} {:?} duration {:?}",
                    measure + 1,
                    voice + 1,
                    beat + 1,
                    b.start,
                    b.status,
                    b.duration
                );
                for n in &b.notes {
                    println!(
                        "  string {} fret {} {:?} hammer={} slides={:?} ghost={} gate={:?}/{:?}/{}",
                        n.string,
                        n.value,
                        n.kind,
                        n.effect.hammer,
                        n.effect.slides,
                        n.effect.ghost_note,
                        n.duration,
                        n.tuplet,
                        n.duration_percent
                    );
                    if let Some(grace) = &n.effect.grace {
                        println!("    embedded grace {grace:?}");
                    }
                }
            }
        }
    }
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("inspection.ffsong");
    imported.project.save_new(&path)?;
    let reopened = fretforge::project::Project::load(&path)?;
    assert_eq!(reopened.song, *song);
    for e in &native.events {
        let measure = e.measure as usize;
        if (first..last).contains(&measure) {
            println!(
                "Native M{} V{} tick {} offset {} duration {}",
                measure + 1,
                e.voice + 1,
                timeline.starts()[measure] + u64::from(e.offset_ticks),
                e.offset_ticks,
                e.duration_ticks
            );
            if let EventKind::Chord(notes) = &e.kind {
                for n in notes {
                    println!(
                        "  {} {:?} pitch {} tie {:?} {:?}",
                        n.id, n.fingering, n.pitch.0, n.tie_to, n.articulations
                    );
                }
            }
        }
    }
    let seq = Sequence::new(&reopened.song)?;
    let order = seq.order.occurrences();
    for (index, occ) in order.iter().enumerate() {
        if !(first..last).contains(&occ.measure) {
            continue;
        }
        let end = order
            .get(index + 1)
            .map_or(seq.order.end(), |next| next.seconds);
        for n in seq
            .notes
            .iter()
            .filter(|n| n.track == track && (occ.seconds..end).contains(&n.on))
        {
            println!(
                "Scheduled M{} key {} {:.6}..{:.6}",
                occ.measure + 1,
                n.key,
                n.on,
                n.off
            );
        }
    }
    println!("{:#?}", imported.report.warnings);
    Ok(())
}
