//! GP7/8 GPIF metadata that has no playback role.
use std::collections::HashMap;

use guitarpro::io::gpif as gp;

use super::xml;
use crate::import::{RecordingSource, Report, SyncPoint, WarningKind as W};

pub(super) fn report_metadata(source: &gp::Gpif, extras: &xml::Extras, report: &mut Report) {
    for (bar, feel) in extras.triplet_feel.iter().enumerate() {
        if let Some(feel) = feel
            .as_deref()
            .filter(|feel| !matches!(*feel, "" | "None" | "NoTripletFeel"))
        {
            report.warn_at(
                W::Timing,
                "Swing or triplet feel is reported without changing timing.",
                || format!("M{}: {feel}", bar + 1),
            );
        }
    }
    for bar in &extras.linear_tempos {
        report.warn_at(
            W::Timing,
            "Linear tempo ramps use their authored points as step changes.",
            || format!("M{}", i64::from(*bar) + 1),
        );
    }
    if let Some(backing) = &extras.backing_track
        && (backing.asset_id.is_some()
            || backing
                .source
                .as_deref()
                .is_some_and(|source| !matches!(source, "" | "None")))
    {
        report.recordings.push(RecordingSource {
            source: backing.source.clone(),
            asset_id: backing.asset_id.clone(),
            frame_padding: backing.frame_padding,
        });
    }
    for track in extras.audio_tracks.iter().flat_map(|audio| &audio.tracks) {
        report.recordings.push(RecordingSource {
            source: None,
            asset_id: track.asset_id.clone(),
            frame_padding: None,
        });
    }
    if !report.recordings.is_empty() {
        report.warn(
            W::Assets,
            "Recording sources and synchronization are inert import diagnostics.",
        );
    }
    let mut paths = HashMap::new();
    for asset in &extras.assets {
        if let Some(id) = asset.id.as_deref() {
            paths
                .entry(id)
                .and_modify(|path| *path = None)
                .or_insert(asset.path.as_deref());
        }
    }
    let mut missing = Vec::new();
    for id in report
        .recordings
        .iter()
        .filter_map(|recording| recording.asset_id.as_deref())
    {
        let asset = paths
            .get(id)
            .copied()
            .flatten()
            .and_then(|path| report.assets.iter_mut().find(|asset| asset.path == path));
        if let Some(asset) = asset {
            asset.audio = true;
        } else {
            missing.push(id.to_owned());
        }
    }
    for id in missing {
        report.warn_at(
            W::Assets,
            "Embedded recording asset reference is missing or ambiguous.",
            || format!("asset {id}"),
        );
    }
    for automation in source
        .master_track
        .automations
        .iter()
        .flat_map(|a| &a.automations)
        .filter(|a| a.automation_type == "SyncPoint")
    {
        let point = automation.value.as_ref().and_then(|value| {
            let measure = usize::try_from(value.bar_index.unwrap_or(automation.bar)).ok()?;
            if measure >= source.master_bars.master_bars.len()
                || !(0.0..=1.0).contains(&automation.position)
            {
                return None;
            }
            Some(SyncPoint {
                measure,
                position: automation.position,
                occurrence: u32::try_from(value.bar_occurrence.unwrap_or_default()).ok()?,
                frame: value.frame_offset?,
                original_tempo: value.original_tempo.filter(|v| v.is_finite() && *v > 0.0),
                modified_tempo: value.modified_tempo.filter(|v| v.is_finite() && *v > 0.0),
            })
        });
        if let Some(point) = point {
            report.sync_points.push(point);
        } else {
            report.warn_at(
                W::Assets,
                "Invalid recording synchronization point was ignored.",
                || format!("master bar {}", i64::from(automation.bar) + 1),
            );
        }
    }
}
