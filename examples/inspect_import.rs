//! Local diagnostic joining source, written, and scheduled score events.
use fretforge::{
    audio::sequence::Sequence,
    engraving::{Notation, grace_link},
    import::{self, Format},
    music::EventKind,
    transport::Timeline,
};
use std::{collections::HashSet, error::Error, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let songsterr = args.first().is_some_and(|arg| arg == "--songsterr-json");
    let [file, track, first, last, voice_args @ ..] = &args[usize::from(songsterr)..] else {
        return Err("usage: cargo run --example inspect_import -- [--songsterr-json] FILE TRACK FIRST_MEASURE LAST_MEASURE [VOICE] (one-based)".into());
    };
    let voice = match voice_args {
        [] => None,
        [value] => Some(
            value
                .parse::<usize>()?
                .checked_sub(1)
                .ok_or("voice must be positive")?,
        ),
        _ => return Err("expected at most one voice filter".into()),
    };
    let include_voice = |index| voice.is_none_or(|voice| voice == index);
    let track: usize = track
        .parse::<usize>()?
        .checked_sub(1)
        .ok_or("track must be positive")?;
    let first: usize = first
        .parse::<usize>()?
        .checked_sub(1)
        .ok_or("measure must be positive")?;
    let last: usize = last.parse()?;
    let path = Path::new(file);
    let (data, imported) = if songsterr {
        let data = import::songsterr::read_input(path)?;
        let imported = import::songsterr::interpret(&data)?;
        (data, imported)
    } else {
        let data = import::read_input(path)?;
        let imported = import::import(&data, path.file_name().and_then(|n| n.to_str()))?;
        (data, imported)
    };
    let song = &imported.project.song;
    let native = song.tracks.get(track).ok_or("track out of range")?;
    if first >= last || last > song.measures.len() {
        return Err("invalid measure range".into());
    }
    let timeline = Timeline::new(song);
    let notation = Notation::new(native, &timeline);
    for (i, t) in imported.report.tracks.iter().enumerate() {
        println!(
            "Track {}: {} source {:?} staff {:?} strings {:?} GM {} bank {:?} capo {}",
            i + 1,
            t.name,
            t.source_id,
            t.staff.map(|staff| staff + 1),
            t.strings,
            t.program,
            t.bank,
            t.capo
        );
    }
    let mut legacy = guitarpro::Song::default();
    match imported.report.format {
        Format::Gp3 => legacy.read_gp3(&data)?,
        Format::Gp4 => legacy.read_gp4(&data)?,
        Format::Gp5 => legacy.read_gp5(&data)?,
        Format::Midi => {
            let midi = imported
                .report
                .midi
                .as_ref()
                .ok_or("missing MIDI diagnostics")?;
            println!(
                "SMF {}, {} PPQ, {} source ticks, {} physical tracks, {} channels, {} rounded boundaries",
                midi.format,
                midi.ppq,
                midi.duration_ticks,
                midi.tracks.len(),
                midi.channel_count,
                midi.rounded_boundaries
            );
            for (i, source) in midi.tracks.iter().enumerate() {
                println!("  Source track {}: {source:?}", i + 1);
            }
            let ids: HashSet<_> = native
                .events
                .iter()
                .filter(|e| {
                    (first..last).contains(&(e.measure as usize))
                        && include_voice(usize::from(e.voice))
                })
                .flat_map(|e| match &e.kind {
                    EventKind::Chord(notes) => notes.as_slice(),
                    EventKind::Rest => &[],
                })
                .map(|n| n.id)
                .collect();
            for note in midi
                .notes
                .iter()
                .filter(|note| note.native_track == track && ids.contains(&note.native))
            {
                println!("  Source gate {note:?}");
            }
            if let Some(performance) = &native.performance {
                for event in performance.events.iter().filter(|event| {
                    (timeline.starts()[first]..timeline.starts()[last]).contains(&event.tick)
                }) {
                    println!("  Native channel event {event:?}");
                }
            }
        }
        Format::Gpx | Format::Gp => println!(
            "GPIF container {:?} version {:?}",
            imported.report.container, imported.report.version
        ),
        Format::SongsterrJson => {
            println!("Songsterr revision schema {:?}", imported.report.version)
        }
    }
    for asset in &imported.report.assets {
        println!("Skipped asset: {asset:?}");
    }
    for recording in &imported.report.recordings {
        println!("Recording metadata: {recording:?}");
    }
    for point in &imported.report.sync_points {
        println!("Recording sync: {point:?}");
    }
    println!(
        "Format {:?}, title {:?}, native timing 480 ticks per quarter",
        imported.report.format, song.title
    );
    for measure in first..last {
        let m = &song.measures[measure];
        let start = timeline.starts()[measure];
        let end = timeline.starts()[measure + 1];
        println!(
            "Written M{} ticks {}..{} meter {:?} partial={:?} repeat start={} passes={:?} endings={:?}",
            measure + 1,
            start,
            end,
            m.meter,
            m.length_ticks,
            m.repeat_start,
            m.repeat_end,
            m.ending_passes
        );
        if !m.navigation.is_empty() || m.triplet_feel.is_some() {
            println!(
                "  Source navigation {:?} triplet feel {:?}",
                m.navigation, m.triplet_feel
            );
        }
        for group in native.tuplets.iter().filter(|group| {
            group.measure as usize == measure && include_voice(usize::from(group.voice))
        }) {
            println!(
                "  V{} tuplet {}:{} written {:?} {:?}",
                group.voice + 1,
                group.ratio.actual,
                group.ratio.normal,
                group.bounds(),
                group.members
            );
        }
        for tempo in song
            .tempos
            .iter()
            .filter(|t| (start..end).contains(&t.tick))
        {
            println!("  tempo {:?}", tempo);
        }
        let Some(decoded) = legacy
            .tracks
            .get(track)
            .and_then(|track| track.measures.get(measure))
        else {
            continue;
        };
        for (voice, part) in decoded.voices.iter().enumerate() {
            if !include_voice(voice) {
                continue;
            }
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
                        "  string {} fret {} {:?} velocity={} hammer={} slides={:?} ghost={} gate={:?}/{:?}/{}",
                        n.string,
                        n.value,
                        n.kind,
                        n.velocity,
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
    for note in &imported.report.note_sources {
        if note.track == track
            && (first..last).contains(&note.measure)
            && include_voice(usize::from(note.voice))
        {
            println!(
                "GPIF M{} V{} beat {} rhythm {} note {} written offset {} duration {} -> {}",
                note.measure + 1,
                note.voice + 1,
                note.beat,
                note.rhythm,
                note.note,
                note.written_offset,
                note.written_duration,
                note.native
            );
            println!(
                "  Source string {:?} fret {:?} MIDI {:?} velocity {:?} slide {:?} tie origin={} destination={} hammer origin={}",
                note.string,
                note.fret,
                note.midi,
                note.velocity,
                note.slide_flags,
                note.tie_out,
                note.tie_in,
                note.hammer_origin
            );
        }
    }
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("inspection.ffsong");
    imported.project.save_new(&path)?;
    let reopened = fretforge::project::Project::load(&path)?;
    assert_eq!(reopened.song, *song);
    let mut selected = HashSet::new();
    for (index, e) in native.events.iter().enumerate() {
        let measure = e.measure as usize;
        if !include_voice(usize::from(e.voice)) {
            continue;
        }
        let written = notation.events[index];
        if (first..last).contains(&measure) {
            println!(
                "Native M{} V{} tick {} offset {} duration {} / written offset {} duration {}",
                measure + 1,
                e.voice + 1,
                timeline.starts()[measure] + u64::from(e.offset_ticks),
                e.offset_ticks,
                e.duration_ticks,
                written.offset,
                written.duration
            );
        }
        if let EventKind::Chord(notes) = &e.kind {
            for n in notes {
                let owner = notation.owner(n.id).map_or(written, |i| notation.events[i]);
                if !(first..last).contains(&measure) && !(first..last).contains(&owner.measure) {
                    continue;
                }
                selected.insert(n.id);
                let native_string = n.fingering.map(|f| f.string + 1);
                println!(
                    "  {} sounding M{}:{} V{} for {} ticks; engraving M{}:{} slot duration {}; string {:?} fret {:?} pitch {} velocity {} tie {:?} grace {:?} {:?}",
                    n.id,
                    measure + 1,
                    e.offset_ticks,
                    e.voice + 1,
                    e.duration_ticks,
                    owner.measure + 1,
                    owner.offset,
                    owner.duration,
                    native_string,
                    n.fingering.map(|f| f.fret),
                    n.pitch.0,
                    n.velocity,
                    n.tie_to,
                    grace_link(n),
                    n.articulations
                );
            }
        }
    }
    println!("{:#?}", imported.report.warnings);
    let seq = Sequence::new(&reopened.song)?;
    for (occurrence, entry) in seq
        .order
        .occurrences()
        .iter()
        .enumerate()
        .filter(|(_, entry)| (first..last).contains(&entry.measure))
    {
        println!(
            "Occurrence {} M{} expanded {}..{} at {:.6}s",
            occurrence + 1,
            entry.measure + 1,
            entry.expanded_start,
            entry.expanded_start + entry.length,
            entry.seconds
        );
    }
    for n in seq
        .notes
        .iter()
        .filter(|n| n.track == track && selected.contains(&n.source_note))
    {
        let (pass, _, on) = seq.order.resolve(&timeline, n.on);
        let (_, _, middle) = seq.order.resolve(&timeline, (n.on + n.off) * 0.5);
        let (_, _, off) = seq.order.resolve(&timeline, n.off);
        let occ = seq.order.occurrences()[pass];
        println!(
            "Scheduled M{} key {} {:.6}..{:.6} id {} occurrence {} expanded ticks {on:.3}..{off:.3} gate ends at {} velocity {} pitch offsets [on, midpoint, off] {:?} cents",
            occ.measure + 1,
            n.key,
            n.on,
            n.off,
            n.source_note,
            pass + 1,
            n.gate_tick,
            n.velocity,
            [on.round(), middle, off.round()].map(|tick| n.modulation_at(tick).0)
        );
    }
    Ok(())
}
