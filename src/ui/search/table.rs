//! The virtualized result list and the details of the chosen song.
use std::cmp::Ordering;

use eframe::egui::{self, Rect, Sense, Stroke, Ui, vec2};
use fretforge::{
    import::catalog::{ResultItem, Track},
    music::Pitch,
};
use serde::{Deserialize, Serialize};

use super::{Action, Search, instrument_label};
use crate::ui::design::{self, Palette, ROW_HEIGHT, Type, spacing};

const UNKNOWN: &str = "Unknown";
const HEADER_HEIGHT: f32 = 26.0;
const FORMAT_WIDTH: f32 = 64.0;
const DOWNLOADS_WIDTH: f32 = 96.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(super) enum Column {
    Song,
    Format,
    Downloads,
}

impl Column {
    const ALL: [Self; 3] = [Self::Song, Self::Format, Self::Downloads];

    fn label(self) -> &'static str {
        match self {
            Self::Song => "Song",
            Self::Format => "Format",
            Self::Downloads => "Downloads",
        }
    }
}

/// The heading that orders the loaded results. Without one they keep the website's order.
#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Sorting {
    column: Option<Column>,
    descending: bool,
}

impl Sorting {
    /// Each heading goes through its two directions and back to the website's order. Downloads
    /// start with the most.
    fn press(&mut self, column: Column) {
        let first = column == Column::Downloads;
        *self = if self.column != Some(column) {
            Self {
                column: Some(column),
                descending: first,
            }
        } else if self.descending == first {
            Self {
                column: Some(column),
                descending: !first,
            }
        } else {
            Self::default()
        };
    }
}

pub(super) struct Row {
    item: ResultItem,
    retrievable: bool,
    /// Artist, instrument and tuning, as far as the website gives them.
    detail: String,
    format: Option<String>,
}

impl Row {
    pub fn new(item: ResultItem, retrievable: bool) -> Self {
        let track = representative(&item);
        let instrument = track
            .and_then(track_instrument)
            .map(str::to_owned)
            .or_else(|| {
                (!item.instrument_families.is_empty()).then(|| item.instrument_families.join(", "))
            });
        let artist = item.artist.as_deref().unwrap_or("Unknown artist");
        let detail = [Some(artist.to_owned()), instrument, track.and_then(tuning)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
        Self {
            retrievable,
            detail,
            format: item
                .format
                .map(|format| format!("{format:?}").to_uppercase()),
            item,
        }
    }

    fn title(&self) -> &str {
        self.item.title.as_deref().unwrap_or("Untitled")
    }
}

fn representative(item: &ResultItem) -> Option<&Track> {
    let tracks = item.tracks.as_ref()?;
    item.default_track
        .filter(|index| item.matching_tracks.contains(index))
        .or_else(|| item.matching_tracks.first().copied())
        .and_then(|index| tracks.get(index))
}

fn track_instrument(track: &Track) -> Option<&str> {
    track
        .metadata
        .instrument
        .as_deref()
        .or_else(|| track.instrument.map(instrument_label))
}

pub(super) fn pitches(tuning: &[Pitch]) -> String {
    tuning
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}

fn tuning(track: &Track) -> Option<String> {
    track
        .tuning_name
        .map(str::to_owned)
        .or_else(|| track.metadata.tuning.as_deref().map(pitches))
}

/// Writes a count with separators, such as 12,040.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

fn cmp_known<T: Ord>(left: Option<T>, right: Option<T>, descending: bool) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) if descending => right.cmp(&left),
        (Some(left), Some(right)) => left.cmp(&right),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        _ => Ordering::Equal,
    }
}

/// Splits a row into its song, format and downloads areas.
fn cells(rect: Rect) -> [Rect; 3] {
    let inner = rect.shrink2(vec2(spacing::MEDIUM, 0.0));
    let downloads = inner.right() - DOWNLOADS_WIDTH;
    let format = downloads - FORMAT_WIDTH;
    let cell = |left: f32, right: f32| {
        Rect::from_x_y_ranges(left..=(right - spacing::DEFAULT).max(left), inner.y_range())
    };
    [
        cell(inner.left(), format),
        cell(format, downloads),
        cell(downloads, inner.right() + spacing::DEFAULT),
    ]
}

fn focus_ring(ui: &Ui, rect: Rect) {
    ui.painter().rect_stroke(
        rect,
        spacing::SMALL_RADIUS,
        Stroke::new(spacing::FOCUS, Palette::of(ui).accent),
        egui::StrokeKind::Inside,
    );
}

impl Search {
    pub(super) fn sort(&mut self, sorting: Sorting) {
        let Some(column) = sorting.column else {
            self.order.sort_unstable();
            return;
        };
        let down = sorting.descending;
        let titles: Vec<_> = self
            .rows
            .iter()
            .map(|row| row.item.title.as_ref().map(|title| title.to_lowercase()))
            .collect();
        self.order.sort_by(|&left, &right| {
            let (a, b) = (&self.rows[left], &self.rows[right]);
            match column {
                Column::Song => cmp_known(titles[left].as_ref(), titles[right].as_ref(), down),
                Column::Format => cmp_known(a.format.as_ref(), b.format.as_ref(), down),
                Column::Downloads => cmp_known(a.item.downloads, b.item.downloads, down),
            }
            .then_with(|| left.cmp(&right))
        });
    }

    fn headings(&mut self, ui: &mut Ui, sorting: &mut Sorting) {
        let p = Palette::of(ui);
        let size = vec2(ui.available_width(), HEADER_HEIGHT);
        let (rect, area) = ui.allocate_exact_size(size, Sense::hover());
        let mut pressed = None;
        for (column, cell) in Column::ALL.into_iter().zip(cells(rect)) {
            let label = column.label();
            let active = sorting.column == Some(column);
            let response = ui.interact(cell, area.id.with(label), Sense::click());
            response.widget_info(|| {
                let name = format!("Sort by {}", label.to_lowercase());
                egui::WidgetInfo::selected(
                    egui::WidgetType::Button,
                    response.enabled(),
                    active,
                    name,
                )
            });
            design::no_sweep(&response);
            let text = match (active, sorting.descending) {
                (false, _) => label.to_owned(),
                (true, true) => format!("{label} ↓"),
                (true, false) => format!("{label} ↑"),
            };
            let ink = if active || response.hovered() {
                p.text
            } else {
                p.secondary
            };
            design::text_in(ui, cell, Type::Secondary, &text, ink);
            if response.has_focus() {
                focus_ring(ui, cell.expand2(vec2(spacing::SMALL, 0.0)));
            }
            if response
                .on_hover_text("Press again to reverse the order, then to restore the website’s.")
                .clicked()
            {
                pressed = Some(column);
            }
        }
        ui.painter().hline(
            rect.x_range(),
            rect.bottom(),
            Stroke::new(spacing::BORDER, p.subtle_divider),
        );
        if let Some(column) = pressed {
            sorting.press(column);
            self.sort(*sorting);
        }
    }

    fn row(&self, ui: &mut Ui, index: usize) -> egui::Response {
        let row = &self.rows[index];
        let downloads = row.item.downloads.map(grouped);
        let format = row.format.as_deref();
        let mut name = format!("{}, {}", row.title(), row.detail);
        for (value, noun) in [(format, "format"), (downloads.as_deref(), "downloads")] {
            name.push_str(&format!(", {} {noun}", value.unwrap_or("unknown")));
        }
        design::rich_row(ui, self.selected == Some(index), &name, |ui, rect| {
            let p = Palette::of(ui);
            let [song, kind, count] = cells(rect);
            design::two_lines(ui, song, row.title(), &row.detail);
            for (cell, value) in [(kind, format), (count, downloads.as_deref())] {
                let ink = if value.is_some() { p.text } else { p.secondary };
                design::text_in(ui, cell, Type::Secondary, value.unwrap_or(UNKNOWN), ink);
            }
        })
    }

    pub(super) fn table(&mut self, ui: &mut Ui, sorting: &mut Sorting, height: f32) {
        self.headings(ui, sorting);
        let height = (height - HEADER_HEIGHT - ui.spacing().item_spacing.y).max(ROW_HEIGHT);
        let mut focus = self.focus_row.take();
        let reset = std::mem::take(&mut self.reset_scroll);
        let picked = design::rows(
            ui,
            "catalog_rows",
            height,
            self.order.len(),
            &mut focus,
            reset,
            |ui, index| {
                let row = self.order[index];
                ui.push_id(row, |ui| self.row(ui, row)).inner
            },
        );
        self.focus_row = focus;
        if let Some(index) = picked {
            self.selected = Some(self.order[index]);
        }
    }

    pub(super) fn details(&self, ui: &mut Ui, index: usize) -> Option<Action> {
        let row = self.rows.get(index)?;
        let item = &row.item;
        let p = Palette::of(ui);
        ui.label(Type::Section.text(row.title()));
        let artist = item.artist.as_deref().unwrap_or("Unknown artist");
        ui.label(Type::Body.text(artist).color(p.secondary));
        ui.add_space(spacing::SMALL);
        ui.horizontal_wrapped(|ui| {
            design::chip(ui, row.format.as_deref().unwrap_or("Unknown format"));
            design::chip(ui, item.provider_name());
            if let Some(downloads) = item.downloads {
                let noun = if downloads == 1 {
                    "download"
                } else {
                    "downloads"
                };
                design::chip(ui, format!("{} {noun}", grouped(downloads)));
            }
            if let Some(revision) = &item.revision {
                design::chip(ui, format!("Revision {revision}"));
            }
        });
        ui.add_space(spacing::DEFAULT);
        let mut action = None;
        let width = ui.available_width();
        if row.retrievable {
            let button =
                design::action_sized(ui, "Preview and import…", design::Action::Primary, width);
            if button
                .on_hover_text("Download this file and check it before importing.")
                .clicked()
            {
                action = self
                    .coordinator
                    .score_request(item)
                    .map(|request| Action::Retrieve(Box::new(request)));
            }
        } else {
            ui.label(
                Type::Body
                    .text("Direct import unavailable")
                    .color(p.secondary),
            );
        }
        if let Some(link) = item.external_url(item.source_url.as_ref())
            && design::action_sized(ui, "Open web page", design::Action::Secondary, width)
                .on_hover_text("Open this song’s public page in the default browser.")
                .clicked()
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(link.as_str()));
        }
        ui.add_space(spacing::DEFAULT);
        let quiet = |ui: &mut Ui, text: &str| {
            ui.label(Type::Secondary.text(text).color(p.secondary));
        };
        if !item.instrument_families.is_empty() {
            ui.label(Type::Button.text("Instruments"));
            quiet(ui, &item.instrument_families.join(", "));
        }
        match item.tracks.as_deref() {
            None => quiet(ui, "The website does not list each track."),
            Some([]) => quiet(ui, "No instrument tracks listed."),
            Some(tracks) => {
                ui.add_space(spacing::DEFAULT);
                ui.label(Type::Button.text(
                    if item.provider == fretforge::import::sources::SourceId::GuitarProTabs {
                        "Parts in this tuning"
                    } else {
                        "Tracks"
                    },
                ));
                for (index, track) in tracks.iter().enumerate() {
                    ui.push_id(track.source_index, |ui| self.track(ui, item, index, track));
                }
            }
        }
        if item.provider == fretforge::import::sources::SourceId::GuitarProTabs {
            quiet(ui, &format!("File {}", item.source_id));
        }
        action
    }

    fn track(&self, ui: &mut Ui, item: &ResultItem, index: usize, track: &Track) {
        let p = Palette::of(ui);
        ui.add_space(spacing::SMALL);
        let title = track.metadata.name.as_deref().unwrap_or("Unnamed track");
        ui.label(Type::Body.text(format!("{}. {title}", track.source_index + 1)));
        let mut facts = Vec::new();
        facts.extend(track_instrument(track).map(str::to_owned));
        facts.extend(
            track
                .metadata
                .string_count
                .map(|count| design::count(count, "string")),
        );
        facts.extend(track.tuning_name.map(str::to_owned));
        facts.extend(track.metadata.tuning.as_deref().map(pitches));
        facts.extend(track.capo.map(|capo| match capo {
            0 => "No capo".to_owned(),
            capo => format!("Capo {capo}"),
        }));
        let listed = item.tracks.as_ref().map_or(0, Vec::len);
        if item.matching_tracks.len() < listed && item.matching_tracks.contains(&index) {
            facts.push("Matches search".into());
        }
        if !facts.is_empty() {
            ui.label(Type::Secondary.text(facts.join(" · ")).color(p.secondary));
        }
        crate::ui::browser::open_link_button(
            ui,
            item.external_url(track.source_url.as_ref()),
            "Open track",
            "Open this track on its source website.",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::search::tests::{item, track};
    use fretforge::import::sources::SourceId;

    #[test]
    fn a_row_describes_the_matching_track_and_never_invents_data() {
        let mut entry = item(SourceId::GuitarProTabs, "42");
        entry.tracks = Some(vec![track(0, 6), track(1, 8)]);
        entry.tracks.as_mut().unwrap()[1].tuning_name = Some("Drop E");
        entry.default_track = Some(0);
        entry.matching_tracks = vec![1];
        let row = Row::new(entry, false);
        assert_eq!(row.detail, "Unknown artist · Guitar · Drop E");
        assert!(row.format.is_none() && !row.retrievable);

        let mut entry = item(SourceId::GuitarProTabs, "43");
        entry.artist = Some("Cedar Clock".into());
        entry.instrument_families = vec!["Guitar".into(), "Bass".into()];
        assert_eq!(Row::new(entry, true).detail, "Cedar Clock · Guitar, Bass");
        assert_eq!(
            [0, 999, 1_000, 1_234_567].map(grouped),
            ["0", "999", "1,000", "1,234,567"]
        );
    }

    #[test]
    fn a_heading_sorts_both_ways_then_restores_the_website_order() {
        let mut search = Search::default();
        for downloads in [Some(12), None, Some(700)] {
            let mut entry = item(SourceId::GuitarProTabs, "1");
            entry.downloads = downloads;
            search.rows.push(Row::new(entry, false));
        }
        search.order = vec![0, 1, 2];
        search.selected = Some(0);
        let mut sorting = Sorting::default();
        // The most downloads come first, and unknown counts stay last in both directions.
        for expected in [[2, 0, 1], [0, 2, 1], [0, 1, 2]] {
            sorting.press(Column::Downloads);
            search.sort(sorting);
            assert_eq!(search.order, expected);
            assert_eq!(search.selected, Some(0));
        }
        sorting.press(Column::Song);
        assert!(sorting.column == Some(Column::Song) && !sorting.descending);
    }
}
