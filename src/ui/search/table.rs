//! Cached row presentation and a virtualized result table.
use std::cmp::Ordering;

use eframe::egui::{
    self, Button, CursorIcon, Key, Label, Modifiers, ScrollArea, Sense, TextWrapMode, Ui,
};
use fretforge::{
    import::{
        catalog::{ResultItem, Track},
        providers::ImportAvailability,
    },
    music::Pitch,
};
use serde::{Deserialize, Serialize};

use super::{Action, Search, details_scroll, difficulty_label, instrument_label, local_options};

const UNKNOWN: &str = "Unknown";
const ROW_HEIGHT: f32 = 25.0;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub(super) enum Column {
    Song,
    Artist,
    Website,
    Instrument,
    Tuning,
    Strings,
    Difficulty,
    Import,
}

impl Column {
    const ALL: [Self; 8] = [
        Self::Song,
        Self::Artist,
        Self::Website,
        Self::Instrument,
        Self::Tuning,
        Self::Strings,
        Self::Difficulty,
        Self::Import,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Song => "Song",
            Self::Artist => "Artist",
            Self::Website => "Website",
            Self::Instrument => "Instrument",
            Self::Tuning => "Tuning",
            Self::Strings => "Strings",
            Self::Difficulty => "Difficulty",
            Self::Import => "Import availability",
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(default)]
pub(super) struct TablePrefs {
    visible: [bool; 8],
    widths: [f32; 8],
    sort: Option<Column>,
    descending: bool,
}

impl Default for TablePrefs {
    fn default() -> Self {
        Self {
            visible: [true; 8],
            widths: [186.0, 143.0, 101.0, 125.0, 119.0, 60.0, 111.0, 132.0],
            sort: None,
            descending: false,
        }
    }
}

impl TablePrefs {
    fn columns(&self) -> impl Iterator<Item = Column> + '_ {
        Column::ALL
            .into_iter()
            .filter(|&column| column == Column::Song || self.visible[column as usize])
    }

    fn width(&self, column: Column) -> f32 {
        let width = self.widths[column as usize];
        if width.is_finite() {
            width.clamp(60.0, 420.0)
        } else {
            Self::default().widths[column as usize]
        }
    }

    fn set_sort(&mut self, column: Column) {
        self.descending = self.sort == Some(column) && !self.descending;
        self.sort = Some(column);
    }

    pub fn controls(&mut self, ui: &mut Ui) -> bool {
        ui.menu_button("Columns", |ui| {
            for column in Column::ALL.into_iter().skip(1) {
                crate::ui::design::flat(
                    ui.checkbox(&mut self.visible[column as usize], column.label()),
                );
            }
            if self.sort.is_some() && ui.button("Use provider order").clicked() {
                self.sort = None;
                self.descending = false;
                ui.close();
                return true;
            }
            if ui.button("Restore column sizes and visibility").clicked() {
                self.widths = Self::default().widths;
                self.visible = Self::default().visible;
                ui.close();
            }
            false
        })
        .inner
        .unwrap_or(false)
    }
}

pub(super) struct Row {
    item: ResultItem,
    cells: [Option<String>; 8],
    strings: Option<usize>,
    difficulty: Option<u8>,
}

impl Row {
    pub fn new(item: ResultItem, retrievable: bool) -> Self {
        let track = representative(&item);
        let strings = track.and_then(|track| track.metadata.string_count);
        let difficulty = track.and_then(|track| track.rating).or_else(|| {
            track
                .and_then(|track| track.difficulty)
                .map(|level| match level {
                    fretforge::import::catalog::Difficulty::Easy => 1,
                    fretforge::import::catalog::Difficulty::Intermediate => 3,
                    fretforge::import::catalog::Difficulty::Hard => 6,
                })
        });
        let cells = [
            item.title.clone(),
            item.artist.clone(),
            Some(item.provider_name().into()),
            track
                .and_then(track_instrument)
                .map(str::to_owned)
                .or_else(|| {
                    (!item.instrument_families.is_empty())
                        .then(|| item.instrument_families.join(", "))
                }),
            track.and_then(tuning),
            strings.map(|count| count.to_string()),
            track.and_then(track_difficulty),
            Some(
                import_label(
                    if matches!(
                        item.import,
                        ImportAvailability::LiveScore | ImportAvailability::CheckDownload
                    ) && !retrievable
                    {
                        ImportAvailability::Unavailable
                    } else {
                        item.import
                    },
                )
                .into(),
            ),
        ];
        Self {
            item,
            cells,
            strings,
            difficulty,
        }
    }

    fn cell(&self, column: Column) -> &str {
        self.cells[column as usize].as_deref().unwrap_or(UNKNOWN)
    }
}

fn representative(item: &ResultItem) -> Option<&Track> {
    let tracks = item.tracks.as_ref()?;
    item.default_track
        .filter(|index| item.matching_tracks.contains(index))
        .or_else(|| item.matching_tracks.first().copied())
        .and_then(|index| tracks.get(index))
}

fn import_label(availability: ImportAvailability) -> &'static str {
    match availability {
        ImportAvailability::Unavailable => "Unavailable",
        ImportAvailability::Unknown => UNKNOWN,
        ImportAvailability::LocalFile => "Local file",
        ImportAvailability::LiveScore => "Available",
        ImportAvailability::CheckDownload => "Check download",
    }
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

fn track_difficulty(track: &Track) -> Option<String> {
    match (track.difficulty, track.rating) {
        (Some(level), Some(rating)) => Some(format!("{} ({rating})", difficulty_label(level))),
        (Some(level), None) => Some(difficulty_label(level).into()),
        (None, Some(rating)) => Some(rating.to_string()),
        (None, None) => None,
    }
}

fn cmp_known<T: Ord>(left: Option<&T>, right: Option<&T>, descending: bool) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) if descending => right.cmp(left),
        (Some(left), Some(right)) => left.cmp(right),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        _ => Ordering::Equal,
    }
}

impl Search {
    pub(super) fn sort(&mut self, prefs: &TablePrefs) {
        let Some(column) = prefs.sort else { return };
        let keys: Vec<_> = self
            .rows
            .iter()
            .map(|row| {
                row.cells[column as usize]
                    .as_ref()
                    .map(|s| s.to_lowercase())
            })
            .collect();
        self.order.sort_by(|&left, &right| {
            let result = match column {
                Column::Strings => cmp_known(
                    self.rows[left].strings.as_ref(),
                    self.rows[right].strings.as_ref(),
                    prefs.descending,
                ),
                Column::Difficulty => cmp_known(
                    self.rows[left].difficulty.as_ref(),
                    self.rows[right].difficulty.as_ref(),
                    prefs.descending,
                ),
                _ => cmp_known(keys[left].as_ref(), keys[right].as_ref(), prefs.descending),
            };
            result.then_with(|| left.cmp(&right))
        });
    }

    pub(super) fn table(&mut self, ui: &mut Ui, prefs: &mut TablePrefs, height: f32) {
        let columns: Vec<_> = prefs.columns().collect();
        let mut sort = None;
        let hint =
            "Select to inspect this song. Use the up and down arrows to move between results.";
        let reset_scroll = std::mem::take(&mut self.reset_scroll);
        super::super::design::overlay_scroll(ui);
        let horizontal = ScrollArea::horizontal()
            .id_salt("catalog_columns")
            .max_width(ui.available_width())
            .auto_shrink([false, true]);
        let horizontal = if reset_scroll {
            horizontal.horizontal_scroll_offset(0.0)
        } else {
            horizontal
        };
        horizontal.show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.horizontal(|ui| {
                for column in &columns {
                    let width = prefs.width(*column);
                    let label = if prefs.sort == Some(*column) {
                        format!(
                            "{} {}",
                            column.label(),
                            if prefs.descending { "↓" } else { "↑" }
                        )
                    } else {
                        column.label().into()
                    };
                    if ui
                        .add_sized([width - 7.0, ROW_HEIGHT], Button::new(label).truncate())
                        .on_hover_text(format!("Sort by {}", column.label()))
                        .clicked()
                    {
                        sort = Some(*column);
                    }
                    let (rect, edge) =
                        ui.allocate_exact_size(egui::vec2(7.0, ROW_HEIGHT), Sense::drag());
                    let edge = edge.on_hover_cursor(CursorIcon::ResizeHorizontal);
                    let stroke = ui.style().interact(&edge).fg_stroke;
                    ui.painter().vline(rect.center().x, rect.y_range(), stroke);
                    if edge.dragged() {
                        prefs.widths[*column as usize] =
                            (width + edge.drag_delta().x).clamp(60.0, 420.0);
                    }
                }
            });
            let vertical = ScrollArea::vertical()
                .id_salt("catalog_rows")
                .max_height(height)
                .auto_shrink([false, true]);
            let vertical = if reset_scroll {
                vertical.vertical_scroll_offset(0.0)
            } else {
                vertical
            };
            vertical.show_rows(ui, ROW_HEIGHT, self.order.len(), |ui, rows| {
                let row_stride = ROW_HEIGHT + ui.spacing().item_spacing.y;
                let first_row_y = ui.cursor().min.y - rows.start as f32 * row_stride;
                for index in rows {
                    let row_index = self.order[index];
                    let row = &self.rows[row_index];
                    ui.push_id(row_index, |ui| {
                        ui.horizontal(|ui| {
                            for &column in &columns {
                                let text = row.cell(column);
                                let size = [prefs.width(column), ROW_HEIGHT];
                                if column == Column::Song {
                                    let response = ui
                                        .add_sized(
                                            size,
                                            Button::selectable(
                                                self.selected == Some(row_index),
                                                text,
                                            )
                                            .wrap_mode(TextWrapMode::Truncate),
                                        )
                                        .on_hover_text(format!("{text}\n{hint}"));
                                    crate::ui::design::no_sweep(&response);
                                    if response.clicked() {
                                        self.selected = Some(row_index);
                                    }
                                    if self.focus_row == Some(index) {
                                        response.request_focus();
                                        self.focus_row = None;
                                    } else if response.has_focus() {
                                        let next = ui.input_mut(|input| {
                                            if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                                                index.checked_sub(1)
                                            } else if input
                                                .consume_key(Modifiers::NONE, Key::ArrowDown)
                                            {
                                                Some(index + 1)
                                            } else {
                                                None
                                            }
                                        });
                                        if let Some(next) =
                                            next.filter(|&next| next < self.order.len())
                                        {
                                            self.focus_row = Some(next);
                                            self.selected = Some(self.order[next]);
                                            ui.ctx().request_repaint();
                                        }
                                    }
                                } else {
                                    ui.add_sized(
                                        size,
                                        Label::new(text).truncate().selectable(false),
                                    )
                                    .on_hover_text(text);
                                }
                            }
                        });
                    });
                }
                if let Some(index) = self.focus_row {
                    let target = egui::Rect::from_min_size(
                        egui::pos2(
                            ui.min_rect().left(),
                            first_row_y + index as f32 * row_stride,
                        ),
                        egui::vec2(1.0, ROW_HEIGHT),
                    );
                    ui.scroll_to_rect(target, None);
                }
            });
        });
        if let Some(column) = sort {
            prefs.set_sort(column);
            self.sort(prefs);
        }
    }

    pub(super) fn details(&self, ui: &mut Ui, index: usize) -> Option<Action> {
        let row = self.rows.get(index)?;
        let item = &row.item;
        ui.horizontal_wrapped(|ui| {
            ui.strong(row.cell(Column::Song));
            if item.provider == fretforge::import::sources::SourceId::GuitarProTabs {
                ui.small(format!("File {}", item.source_id));
            }
            if let Some(revision) = &item.revision {
                ui.label(format!("Revision {revision}"));
            } else {
                ui.small("Revision unknown");
            }
            if let Some(downloads) = item.downloads {
                ui.small(format!("{downloads} downloads"));
            }
            if let Some(format) = item.format {
                ui.small(format!("{format:?}").to_uppercase());
            }
            if let Some(recording) = &item.recording {
                ui.small(if recording.available {
                    "Recording available"
                } else {
                    "Recording unavailable"
                });
            }
        });

        let mut command = ui
            .horizontal_wrapped(|ui| {
                crate::ui::browser::open_link_button(
                    ui,
                    item.external_url(item.source_url.as_ref()),
                    "Open Source Page",
                    "Open this public song page in the default browser.",
                );
                if self.coordinator.can_retrieve(item) {
                    let label = if item.import == ImportAvailability::CheckDownload {
                        "Check download and preview…"
                    } else {
                        "Import to preview…"
                    };
                    if ui.button(label).clicked() {
                        return self
                            .coordinator
                            .score_request(item)
                            .map(|request| Action::Retrieve(Box::new(request)));
                    }
                } else {
                    ui.label("Direct import unavailable");
                }
                None
            })
            .inner;
        if command.is_none() {
            command = local_options(ui, Some(item.provider));
        }
        match item.tracks.as_deref() {
            None => {
                ui.small("Individual track details are unknown.");
            }
            Some([]) => {
                ui.small("No instrument tracks listed.");
            }
            Some(tracks) => details_scroll(ui, |ui| {
                if item.provider == fretforge::import::sources::SourceId::GuitarProTabs {
                    ui.small("Parts listed in this tuning collection");
                }
                for (index, track) in tracks.iter().enumerate() {
                    ui.push_id(track.source_index, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let title = track.metadata.name.as_deref().unwrap_or("Unnamed track");
                            ui.strong(format!("{} · {title}", track.source_index + 1));
                            if let Some(instrument) = track_instrument(track) {
                                ui.label(instrument);
                            }
                            if let Some(count) = track.metadata.string_count {
                                ui.label(crate::ui::design::count(count, "string"));
                            }
                            if let Some(tuning) = &track.metadata.tuning {
                                if let Some(name) = track.tuning_name {
                                    ui.label(name);
                                }
                                ui.label(pitches(tuning)).on_hover_text(
                                    "Open-string pitches in native order, lowest string first.",
                                );
                            }
                            if let Some(capo) = track.capo {
                                ui.label(if capo == 0 {
                                    "No capo".to_owned()
                                } else {
                                    format!("Capo {capo}")
                                });
                            }
                            if let Some(difficulty) = track_difficulty(track) {
                                ui.label(difficulty);
                            }
                            if item.matching_tracks.len() < tracks.len()
                                && item.matching_tracks.contains(&index)
                            {
                                ui.small("Matches search");
                            }
                            crate::ui::browser::open_link_button(
                                ui,
                                item.external_url(track.source_url.as_ref()),
                                "Open track",
                                "Open this track on its source website.",
                            );
                        });
                    });
                }
            }),
        }
        command
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::search::tests::{item, track};
    use fretforge::import::sources::SourceId;

    #[test]
    fn table_shows_matching_track_and_unknown_metadata() {
        let mut item = item(SourceId::Songsterr, "42");
        item.tracks = Some(vec![track(0, 6), track(1, 8)]);
        item.default_track = Some(0);
        item.matching_tracks = vec![1];
        let row = Row::new(item, false);
        assert_eq!(row.cell(Column::Strings), "8");
        assert_eq!(row.cell(Column::Artist), UNKNOWN);
        assert_eq!(row.cell(Column::Import), "Unavailable");
        assert_eq!(row.item.tracks.as_ref().unwrap().len(), 2);
    }

    #[test]
    fn numeric_sort_keeps_unknown_last_and_selection_stable() {
        let mut search = Search::default();
        for strings in [Some(12), None, Some(7)] {
            let mut entry = item(SourceId::Songsterr, "1");
            if let Some(strings) = strings {
                entry.tracks = Some(vec![track(0, strings)]);
                entry.matching_tracks.push(0);
            }
            search.rows.push(Row::new(entry, false));
        }
        search.order = vec![0, 1, 2];
        search.selected = Some(0);
        let mut prefs = TablePrefs::default();
        prefs.set_sort(Column::Strings);
        search.sort(&prefs);
        assert_eq!(search.order, [2, 0, 1]);
        prefs.set_sort(Column::Strings);
        search.sort(&prefs);
        assert_eq!(search.order, [0, 2, 1]);
        assert_eq!(search.selected, Some(0));
    }
}
