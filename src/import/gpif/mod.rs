//! Convert the pinned GPIF schema directly to the native model.
mod events;
mod instrument;
mod modern;
mod technique;
mod xml;

use super::rhythm::{SourceRhythm, Time};

use std::collections::{BTreeMap, HashMap, HashSet};

use guitarpro::io::gpif as gp;

use crate::{
    import::{Format, ImportError, Report, WarningKind as W, malformed},
    music::{Contributor, Key, Measure, Meter, Song, Tempo, Tick},
    project::Project,
};

const MAX_MEASURES: usize = 4096;
const MAX_TRACKS: usize = 32;
const MAX_NOTES: usize = 100_000;
const MAX_OBJECTS: usize = 150_000;
const MAX_VOICES: usize = 16;

pub(super) fn probe(bytes: &[u8]) -> Result<(), ImportError> {
    let (source, extras) = xml::parse(bytes)?;
    version(&source, &extras, Format::Gp)?;
    if source.tracks.tracks.is_empty() || source.master_bars.master_bars.is_empty() {
        return Err(malformed("GPIF contains no tracks or written measures"));
    }
    Ok(())
}

fn version(
    source: &gp::Gpif,
    extras: &xml::Extras,
    format: Format,
) -> Result<(Option<u8>, Option<String>), ImportError> {
    let explicit = source
        .version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let number = explicit.and_then(|v| v.split('.').next()?.parse::<u8>().ok());
    let encoding = extras.encoding.as_deref().and_then(|s| match s.trim() {
        "GP6" => Some(6),
        "GP7" => Some(7),
        "GP8" => Some(8),
        _ => None,
    });
    if number.zip(encoding).is_some_and(|(a, b)| a != b) {
        return Err(malformed(
            "contradictory GPIF version and encoding description",
        ));
    }
    let major = number.or(encoding);
    match format {
        Format::Gp if major.is_none_or(|version| matches!(version, 7 | 8)) => {
            let version = explicit
                .filter(|_| number.is_some())
                .map(str::to_owned)
                .or_else(|| major.map(|version| version.to_string()));
            Ok((major, version))
        }
        Format::Gpx if major.is_none_or(|version| version == 6) => Ok((
            Some(6),
            source.version.clone().or_else(|| source.revision.clone()),
        )),
        _ => Err(ImportError::UnsupportedFormat),
    }
}

pub(super) fn convert(bytes: &[u8], report: &mut Report) -> Result<Project, ImportError> {
    let (source, extras) = xml::parse(bytes)?;
    (report.major_version, report.version) = version(&source, &extras, report.format)?;
    let modern = report.format == Format::Gp;
    let graph = Graph::new(&source, report)?;
    let mut song = Song::blank();
    song.title = fallback(&source.score.title, "Imported Guitar Pro score");
    song.artist = source.score.artist.clone();
    song.album = source.score.album.clone();
    song.attribution.copyright = source.score.copyright.clone();
    song.description = [
        &source.score.sub_title,
        &source.score.instructions,
        &source.score.notices,
    ]
    .into_iter()
    .map(|s| s.trim())
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join("\n");
    let words_and_music = extras.words_and_music.as_deref().unwrap_or_default();
    for (role, name) in [
        ("Lyrics", fallback(&source.score.words, words_and_music)),
        ("Music", fallback(&source.score.music, words_and_music)),
        ("Transcription", source.score.tabber.clone()),
    ] {
        if !name.trim().is_empty() {
            song.contributors.push(Contributor {
                name: name.trim().into(),
                role: role.into(),
            });
        }
    }
    let (measures, starts) = measures(&source, &graph, &extras, report)?;
    if modern {
        modern::report_metadata(&source, &extras, report);
    }
    song.measures = measures;
    song.tempos = tempos(&source, &starts, report)?;
    report.measures = song.measures.len();
    let mut work = events::Work::default();
    for (index, (lane, bars)) in graph.lanes.iter().zip(&graph.track_bars).enumerate() {
        let source_track = graph.tracks[&lane.track];
        let extra = &extras.tracks[&lane.track];
        let (mut track, route) = instrument::track(source_track, extra, *lane, report)?;
        let drum_map = instrument::drum_map(extra)?;
        events::convert_track(
            &mut track,
            events::TrackInput {
                route,
                drum_map: &drum_map,
                index,
                bars,
                graph: &graph,
                extras: &extras,
                starts: &starts,
            },
            &mut work,
            report,
        )?;
        song.tracks.push(track);
    }
    Ok(Project::new(song))
}

fn fallback(value: &str, fallback: &str) -> String {
    if value.trim().is_empty() {
        fallback.into()
    } else {
        value.trim().into()
    }
}

fn reference(kind: &str, id: i32) -> ImportError {
    malformed(format!("unresolved GPIF {kind} reference {id}"))
}

fn ids(text: &str, limit: usize) -> Result<Vec<i32>, ImportError> {
    let mut ids = Vec::new();
    for word in text.split_whitespace() {
        if ids.len() == limit {
            return Err(ImportError::Limit("GPIF references per object"));
        }
        let id = word
            .parse()
            .map_err(|_| malformed("invalid GPIF object reference"))?;
        ids.push(id);
    }
    Ok(ids)
}

fn map<'a, T>(
    kind: &str,
    items: &'a [T],
    id: impl Fn(&T) -> i32,
) -> Result<HashMap<i32, &'a T>, ImportError> {
    if items.len() > MAX_OBJECTS {
        return Err(ImportError::Limit("150,000 GPIF objects per table"));
    }
    let mut indexed = HashMap::new();
    for item in items {
        let id = id(item);
        if id < 0 || indexed.insert(id, item).is_some() {
            return Err(malformed(format!(
                "negative or duplicate GPIF {kind} ID {id}"
            )));
        }
    }
    Ok(indexed)
}

struct Beat<'a> {
    source: &'a gp::Beat,
    rhythm: &'a gp::Rhythm,
    notes: Vec<&'a gp::Note>,
}

struct Graph<'a> {
    lanes: Vec<Lane>,
    tracks: HashMap<i32, &'a gp::Track>,
    track_bars: Vec<Vec<i32>>,
    bars: HashMap<i32, Vec<i32>>,
    voices: HashMap<i32, Vec<i32>>,
    beats: HashMap<i32, Beat<'a>>,
}

#[derive(Clone, Copy)]
struct Lane {
    track: i32,
    staff: usize,
    staff_count: usize,
}

impl<'a> Graph<'a> {
    fn new(source: &'a gp::Gpif, report: &mut Report) -> Result<Self, ImportError> {
        if !(1..=MAX_TRACKS).contains(&source.tracks.tracks.len())
            || !(1..=MAX_MEASURES).contains(&source.master_bars.master_bars.len())
        {
            return Err(ImportError::Limit("1–32 GPIF tracks and 1–4,096 measures"));
        }
        let tracks = map("track", &source.tracks.tracks, |track| track.id)?;
        let mut track_order = ids(&source.master_track.tracks_count, MAX_TRACKS)?;
        if track_order.is_empty() {
            report.warn(
                W::Reference,
                "MasterTrack track IDs are absent. Track table order is used.",
            );
            track_order = source.tracks.tracks.iter().map(|track| track.id).collect();
        }
        if track_order.len() != tracks.len()
            || track_order.iter().collect::<HashSet<_>>().len() != tracks.len()
        {
            return Err(malformed("contradictory GPIF master track list"));
        }
        let mut lanes = Vec::new();
        for id in &track_order {
            let track = tracks.get(id).ok_or_else(|| reference("track", *id))?;
            let staff_count = track
                .staves
                .as_ref()
                .map_or(1, |staves| staves.staves.len().max(1));
            if staff_count > 1 && report.format != Format::Gp {
                return Err(ImportError::InvalidScore(
                    "Multiple staves per GPIF track require a staff-aware importer.".into(),
                ));
            }
            if staff_count + lanes.len() > MAX_TRACKS {
                return Err(ImportError::Limit("32 GPIF track/staff routes"));
            }
            if staff_count > 1 {
                report.warn_at(
                    W::Instrument,
                    "Separate source staves use separate native tracks and mixer routes.",
                    || track.name.clone(),
                );
            }
            lanes.extend((0..staff_count).map(|staff| Lane {
                track: *id,
                staff,
                staff_count,
            }));
        }
        let rhythms = map("rhythm", &source.rhythms.rhythms, |r| r.id)?;
        let notes = map("note", &source.notes.notes, |n| n.id)?;
        let mut budget = 400_000_usize;
        let mut check = |used| {
            budget = budget
                .checked_sub(used)
                .ok_or(ImportError::Limit("400,000 GPIF references"))?;
            Ok::<_, ImportError>(())
        };
        let mut beats = HashMap::new();
        for (id, beat) in map("beat", &source.beats.beats, |beat| beat.id)? {
            let keys = ids(beat.notes.as_deref().unwrap_or_default(), 128)?;
            check(keys.len() + 1)?;
            if keys.iter().collect::<HashSet<_>>().len() != keys.len() {
                return Err(malformed(format!(
                    "duplicate GPIF note reference in beat {id}"
                )));
            }
            let notes = keys
                .iter()
                .map(|id| notes.get(id).copied().ok_or_else(|| reference("note", *id)))
                .collect::<Result<Vec<_>, _>>()?;
            let rhythm_id = beat
                .rhythm
                .as_ref()
                .ok_or_else(|| malformed(format!("GPIF beat {id} has no rhythm")))?
                .r#ref;
            let rhythm = *rhythms
                .get(&rhythm_id)
                .ok_or_else(|| reference("rhythm", rhythm_id))?;
            beats.insert(
                id,
                Beat {
                    source: beat,
                    rhythm,
                    notes,
                },
            );
        }
        let mut voices = HashMap::new();
        for (id, voice) in map("voice", &source.voices.voices, |voice| voice.id)? {
            let keys = ids(&voice.beats, 4096)?;
            check(keys.len())?;
            for key in &keys {
                if !beats.contains_key(key) {
                    return Err(reference("beat", *key));
                }
            }
            voices.insert(id, keys);
        }
        let mut bars = HashMap::new();
        for (id, bar) in map("bar", &source.bars.bars, |bar| bar.id)? {
            let keys = ids(&bar.voices, MAX_VOICES)?;
            check(keys.len())?;
            let mut seen = HashSet::new();
            for key in keys.iter().copied().filter(|&key| key != -1) {
                if !voices.contains_key(&key) {
                    return Err(reference("voice", key));
                }
                if !seen.insert(key) {
                    return Err(malformed(format!("duplicate voice in GPIF bar {id}")));
                }
            }
            if bar
                .simile_mark
                .as_deref()
                .is_some_and(|s| !matches!(s, "" | "None"))
            {
                report.warn_at(
                    W::Navigation,
                    "Simile notation was retained only when explicit beat references are present.",
                    || format!("GPIF bar {id}"),
                );
            }
            bars.insert(id, keys);
        }
        let mut track_bars = vec![Vec::new(); lanes.len()];
        for (index, master) in source.master_bars.master_bars.iter().enumerate() {
            let refs = ids(&master.bars, MAX_TRACKS)?;
            check(refs.len())?;
            if refs.len() != lanes.len() {
                return Err(malformed(format!(
                    "GPIF measure {} bar slots do not match its track/staff routes",
                    index + 1
                )));
            }
            let mut staff_bars = HashSet::new();
            for ((&key, track), lane) in refs.iter().zip(&mut track_bars).zip(&lanes) {
                if key != -1 && !bars.contains_key(&key) {
                    return Err(reference("bar", key));
                }
                if lane.staff_count > 1
                    && key != -1
                    && !bars[&key].iter().all(|voice| *voice == -1)
                    && !staff_bars.insert((lane.track, key))
                {
                    return Err(malformed(format!(
                        "GPIF measure {} assigns the same populated bar to multiple staves of track {}",
                        index + 1,
                        lane.track
                    )));
                }
                track.push(key);
            }
        }
        Ok(Self {
            lanes,
            tracks,
            track_bars,
            bars,
            voices,
            beats,
        })
    }
}

fn measures(
    source: &gp::Gpif,
    graph: &Graph<'_>,
    extras: &xml::Extras,
    report: &mut Report,
) -> Result<(Vec<Measure>, Vec<Tick>), ImportError> {
    let mut starts = vec![0];
    let mut measures = Vec::new();
    for (index, bar) in source.master_bars.master_bars.iter().enumerate() {
        let meter = bar
            .time
            .split_once('/')
            .and_then(|(beats, denom)| {
                Some(Meter {
                    beats: beats.trim().parse().ok()?,
                    denominator: denom.trim().parse().ok()?,
                })
            })
            .filter(|m| m.denominator <= 128 && m.measure_ticks().is_some())
            .ok_or_else(|| malformed(format!("invalid GPIF meter at M{}", index + 1)))?;
        let section = bar
            .section
            .as_ref()
            .and_then(|section| {
                section
                    .text
                    .as_ref()
                    .filter(|s| !s.trim().is_empty())
                    .or(section.letter.as_ref())
            })
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        if section.as_ref().is_some_and(|s| s.len() > 4096) {
            return Err(ImportError::Limit("4 KiB GPIF section name"));
        }
        let repeat_start = bar
            .repeat
            .as_ref()
            .is_some_and(|r| r.start.eq_ignore_ascii_case("true") || r.start == "1");
        let repeat_end = bar
            .repeat
            .as_ref()
            .filter(|r| r.end.eq_ignore_ascii_case("true") || r.end == "1")
            .map(|r| {
                u8::try_from(r.count)
                    .ok()
                    .filter(|&count| count >= 2)
                    .ok_or_else(|| {
                        malformed(format!("invalid GPIF repeat count at M{}", index + 1))
                    })
            })
            .transpose()?;
        let mut ending_passes = Vec::new();
        for pass in bar
            .alternate_endings
            .as_deref()
            .unwrap_or("")
            .split_whitespace()
        {
            if pass == "0"
                && bar
                    .alternate_endings
                    .as_deref()
                    .is_some_and(|value| value.trim() == "0")
            {
                break;
            }
            let pass = pass
                .parse::<u8>()
                .ok()
                .filter(|&pass| pass > 0)
                .ok_or_else(|| malformed(format!("invalid alternate ending at M{}", index + 1)))?;
            if ending_passes.len() == 255 || ending_passes.contains(&pass) {
                return Err(malformed(format!(
                    "duplicate or excessive ending passes at M{}",
                    index + 1
                )));
            }
            ending_passes.push(pass);
        }
        ending_passes.sort_unstable();
        let navigation: Vec<_> = bar
            .directions
            .iter()
            .flat_map(|directions| &directions.signs)
            .map(|direction| match direction {
                gp::Direction::Target(name) => format!("Target {name}"),
                gp::Direction::Jump(name) => format!("Jump {name}"),
                gp::Direction::Other => "Unknown direction".into(),
            })
            .collect();
        if !navigation.is_empty() {
            report.warn_at(
                W::Navigation,
                "GPIF navigation kept as inert source instructions.",
                || format!("M{} · {}", index + 1, navigation.join(", ")),
            );
        }
        if bar.fermatas.is_some() || bar.free_time.is_some() {
            report.warn_at(
                W::Timing,
                "Fermata or free-time performance timing is unsupported.",
                || format!("M{}", index + 1),
            );
        }
        let nominal = meter.measure_ticks().unwrap();
        let triplet_feel = extras
            .triplet_feel
            .get(index)
            .and_then(|feel| feel.as_deref())
            .map(str::trim)
            .filter(|feel| !matches!(*feel, "" | "None" | "NoTripletFeel"))
            .map(str::to_owned);
        if let Some(name) = &triplet_feel {
            report.warn_at(
                W::Timing,
                "GPIF triplet feel is preserved as written metadata.",
                || format!("M{} · {name}", index + 1),
            );
        }
        let length_ticks = if index == 0 && extras.anacrusis {
            pickup_length(graph, nominal, report)?
        } else {
            None
        };
        starts.push(starts.last().unwrap() + Tick::from(length_ticks.unwrap_or(nominal)));
        let key = bar
            .key
            .as_ref()
            .and_then(|key| {
                let minor = key.mode.trim().eq_ignore_ascii_case("minor");
                Key::new(key.accidental_count, minor)
            })
            .unwrap_or_default();
        measures.push(Measure {
            meter,
            key,
            length_ticks,
            repeat_start,
            repeat_end,
            ending_passes,
            navigation,
            triplet_feel,
            section,
        });
    }
    Ok((measures, starts))
}

/// The explicit Anacrusis flag permits shortening. Empty voices and the
/// conventional whole-bar rest placeholder provide no evidence of its length.
fn pickup_length(
    graph: &Graph<'_>,
    nominal: u32,
    report: &mut Report,
) -> Result<Option<u32>, ImportError> {
    let mut longest = 0;
    let mut fractional_boundary = false;
    for bars in &graph.track_bars {
        for voice in graph.bars.get(&bars[0]).into_iter().flatten() {
            let Some(beats) = graph.voices.get(voice) else {
                continue;
            };
            let mut clock = Time::ZERO;
            for id in beats {
                let beat = &graph.beats[id];
                if beat
                    .source
                    .grace_notes
                    .as_deref()
                    .is_some_and(|grace| !matches!(grace, "" | "None"))
                    || (beats.len() == 1
                        && beat.notes.is_empty()
                        && beat.rhythm.note_value == "Whole")
                {
                    continue;
                }
                clock = clock.add(SourceRhythm::gpif(beat.rhythm)?.time())?;
            }
            if clock.ticks() >= longest && clock.ticks() != 0 {
                fractional_boundary =
                    clock.den != 1 || (clock.ticks() == longest && fractional_boundary);
                longest = clock.ticks();
            }
        }
    }
    if longest == 0 || longest >= nominal {
        report.warn_at(W::Timing, "Anacrusis has no verifiable shorter written span. The declared meter supplies its length.", || "M1".into());
        return Ok(None);
    }
    if fractional_boundary {
        report.warn_at(
            W::Timing,
            "Anacrusis endpoint rounded to the nearest native tick.",
            || "M1".into(),
        );
    }
    Ok(Some(longest))
}

fn tempos(
    source: &gp::Gpif,
    starts: &[Tick],
    report: &mut Report,
) -> Result<Vec<Tempo>, ImportError> {
    let mut tempos = BTreeMap::new();
    for automation in source
        .master_track
        .automations
        .iter()
        .flat_map(|a| &a.automations)
    {
        if automation.automation_type != "Tempo" {
            if report.format == Format::Gp && automation.automation_type == "SyncPoint" {
                continue;
            }
            report.warn(W::Metadata, "Non-tempo master automation is unsupported.");
            continue;
        }
        let bar = automation.bar as usize;
        let Some(pair) = starts.get(bar..).and_then(|slice| slice.first_chunk::<2>()) else {
            return Err(malformed(
                "tempo automation references a missing master bar",
            ));
        };
        let position = f64::from(automation.position);
        if !(0.0..=1.0).contains(&position) {
            return Err(malformed("invalid GPIF tempo automation position"));
        }
        let offset = (position * (pair[1] - pair[0]) as f64).round() as Tick;
        let tick = pair[0] + offset;
        let mut values = automation
            .value
            .iter()
            .flat_map(|v| v.items.iter().flat_map(|s| s.split_whitespace()));
        let bpm = values
            .next()
            .and_then(|s| s.parse::<f64>().ok())
            .ok_or_else(|| malformed("invalid GPIF tempo value"))?;
        let unit = values.next().unwrap_or_else(|| {
            report.warn_at(W::Timing, "GPIF tempo has no reference beat unit. The value is interpreted as quarter-note BPM.", || format!("M{}", bar + 1));
            "2"
        });
        let multiplier = match unit {
            "1" => 0.5,
            "2" => 1.0,
            "3" => 1.5,
            "4" => 2.0,
            "5" => 3.0,
            _ => return Err(malformed("unknown GPIF tempo beat unit")),
        };
        let milli_bpm = bpm * multiplier * 1000.0;
        if !(1000.0..=1_000_000.0).contains(&milli_bpm) {
            return Err(malformed("GPIF tempo outside the supported range"));
        }
        if starts.last() == Some(&tick) {
            report.warn(
                W::Timing,
                "Tempo automation at the end of the score has no playback span.",
            );
            continue;
        }
        if tempos.insert(tick, milli_bpm.round() as u32).is_some() {
            report.warn_at(
                W::Timing,
                "Several tempo automations share a native tick. The last value is used.",
                || format!("M{} tick {tick}", bar + 1),
            );
        }
    }
    tempos.entry(0).or_insert_with(|| {
        report.warn(
            W::Timing,
            "No initial GPIF tempo was available. Playback starts at 120 BPM.",
        );
        120_000
    });
    Ok(tempos
        .into_iter()
        .map(|(tick, milli_bpm)| Tempo { tick, milli_bpm })
        .collect())
}
