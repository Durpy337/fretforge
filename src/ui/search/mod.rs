//! Shared, project-independent desktop catalog window.
mod table;

use std::time::Duration;

use eframe::egui::{self, ComboBox, Context, Key, Modifiers, ScrollArea, TextEdit, Ui};
use fretforge::{
    arrangement,
    import::{
        catalog::{self, Coordinator, Event, Generation, Instrument, Order, Query, ScoreRequest},
        sources::SourceId,
    },
    music::{InstrumentPreset, Pitch},
};
use serde::{Deserialize, Serialize};

use table::{Row, TablePrefs, pitches};

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Preferences {
    provider: Option<String>,
    instrument: Option<Instrument>,
    tuning: TuningFilter,
    custom_tuning: String,
    strings: Option<usize>,
    difficulty: Option<catalog::Difficulty>,
    order: Order,
    table: TablePrefs,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
enum TuningFilter {
    #[default]
    Any,
    Preset(InstrumentPreset, usize),
    Custom,
}

const PROFILES: [InstrumentPreset; 5] = [
    InstrumentPreset::Guitar6,
    InstrumentPreset::Guitar7,
    InstrumentPreset::Guitar8,
    InstrumentPreset::Bass4,
    InstrumentPreset::Bass5,
];

impl TuningFilter {
    fn preset(self) -> Option<(&'static arrangement::TuningPreset, InstrumentPreset)> {
        match self {
            Self::Preset(profile, index) => {
                Some((arrangement::presets(profile).get(index)?, profile))
            }
            _ => None,
        }
    }

    fn label(self) -> String {
        if let Some((preset, profile)) = self.preset() {
            return format!("{} · {}", preset.name, profile.label());
        }
        match self {
            Self::Custom => "Custom tuning".into(),
            _ => "Any tuning".into(),
        }
    }
}

impl Preferences {
    fn query(&self, pattern: &str) -> Result<Query, catalog::Error> {
        let tuning = if let Some((preset, profile)) = self.tuning.preset() {
            Some(preset.tuning(profile).open_strings().to_vec())
        } else if self.tuning == TuningFilter::Custom {
            Some(parse_tuning(&self.custom_tuning)?)
        } else {
            None
        };
        let query = Query {
            pattern: pattern.trim().into(),
            instrument: self.instrument,
            tuning,
            string_count: self.strings,
            difficulty: self.difficulty,
            order: self.order,
            page_size: 25,
        };
        query.validate()?;
        Ok(query)
    }

    fn sources(&self, coordinator: &Coordinator) -> Vec<SourceId> {
        let available: Vec<_> = coordinator.available().collect();
        if let Some(id) = available
            .iter()
            .find(|id| Some(id.capability().key) == self.provider.as_deref())
        {
            vec![*id]
        } else {
            available
        }
    }

    fn clear_filters(&mut self) {
        self.provider = None;
        self.instrument = None;
        self.tuning = TuningFilter::Any;
        self.custom_tuning.clear();
        self.strings = None;
        self.difficulty = None;
        self.order = Order::Popularity;
    }

    fn filters(&mut self, ui: &mut Ui, coordinator: &Coordinator) {
        ui.horizontal_wrapped(|ui| {
            let provider = coordinator.available().find(|id| {
                Some(id.capability().key) == self.provider.as_deref()
            });
            let website = provider.map_or("All websites", |id| id.capability().name);
            let response = ComboBox::from_id_salt("catalog_provider")
                .selected_text(website)
                .show_ui(ui, |ui| {
                    crate::ui::design::option(ui, &mut self.provider, None, "All websites");
                    for id in coordinator.available() {
                        let source = id.capability();
                        crate::ui::design::option(ui, &mut self.provider, Some(source.key.into()), source.name);
                    }
                })
                .response.on_hover_text("Catalog provider");
            name_combo(&response, "Website", website);
            let instruments = [Instrument::Guitar, Instrument::Bass, Instrument::Drums, Instrument::Other];
            let instrument = self.instrument.map_or("Any instrument", instrument_label);
            let response = ComboBox::from_id_salt("catalog_instrument")
                .selected_text(instrument)
                .show_ui(ui, |ui| {
                    crate::ui::design::option(ui, &mut self.instrument, None, "Any instrument");
                    for instrument in instruments {
                        crate::ui::design::option(ui, &mut self.instrument, Some(instrument), instrument_label(instrument));
                    }
                })
                .response.on_hover_text("Instrument filter");
            name_combo(&response, "Instrument", instrument);
            let tuning = self.tuning.label();
            let response = ComboBox::from_id_salt("catalog_tuning").selected_text(&tuning)
                .width(185.0).height(310.0).show_ui(ui, |ui| {
                crate::ui::design::option(ui, &mut self.tuning, TuningFilter::Any, "Any tuning");
                crate::ui::design::option(ui, &mut self.tuning, TuningFilter::Custom, "Custom tuning");
                for profile in PROFILES {
                    if self.strings.is_some_and(|count| profile.tuning(false).open_strings().len() != count) {
                        continue;
                    }
                    ui.separator();
                    ui.strong(profile.label());
                    for (index, preset) in arrangement::presets(profile).iter().enumerate() {
                        crate::ui::design::option(ui, &mut self.tuning, TuningFilter::Preset(profile, index), preset.name)
                            .on_hover_text(pitches(preset.tuning(profile).open_strings()));
                    }
                }
            }).response.on_hover_text("Exact open-string pitches, lowest string first");
            name_combo(&response, "Tuning", &tuning);
            let strings = self.strings.map_or_else(|| "Any strings".into(), |n| crate::ui::design::count(n, "string"));
            let response = ComboBox::from_id_salt("catalog_strings")
                .selected_text(&strings)
                .height(270.0).show_ui(ui, |ui| {
                    crate::ui::design::option(ui, &mut self.strings, None, "Any strings");
                    let common_counts = [4, 5, 6, 7, 8];
                    for strings in common_counts.into_iter().chain((1..=128).filter(|count| !common_counts.contains(count))) {
                        crate::ui::design::option(ui, &mut self.strings, Some(strings), crate::ui::design::count(strings, "string"));
                    }
                })
                .response.on_hover_text("String count filter");
            name_combo(&response, "Strings", &strings);
            let difficulty = self.difficulty.map_or("Any difficulty", difficulty_label);
            let response = ComboBox::from_id_salt("catalog_difficulty")
                .selected_text(difficulty)
                .show_ui(ui, |ui| {
                    crate::ui::design::option(ui, &mut self.difficulty, None, "Any difficulty");
                    for difficulty in [catalog::Difficulty::Easy, catalog::Difficulty::Intermediate, catalog::Difficulty::Hard] {
                        crate::ui::design::option(ui, &mut self.difficulty, Some(difficulty), difficulty_label(difficulty));
                    }
                })
                .response.on_hover_text("Track difficulty filter");
            name_combo(&response, "Difficulty", difficulty);
            let order = match self.order { Order::Popularity => "Popularity", Order::LatestRevision => "Latest revision" };
            let response = ComboBox::from_id_salt("catalog_order")
                .selected_text(format!("Provider order · {order}"))
                .show_ui(ui, |ui| {
                    crate::ui::design::option(ui, &mut self.order, Order::Popularity, "Popularity");
                    crate::ui::design::option(ui, &mut self.order, Order::LatestRevision, "Latest revision");
                })
                .response.on_hover_text("Order for providers that support this option. GuitarProTabs.org uses its published order. Click a table heading to sort loaded results.");
            name_combo(&response, "Provider order", order);
            if ui.button("Clear filters").clicked() {
                self.clear_filters();
            }
        });
        if self.tuning == TuningFilter::Custom {
            ui.horizontal_wrapped(|ui| {
                let label = ui.label("Open strings, lowest first");
                ui.add(
                    TextEdit::singleline(&mut self.custom_tuning)
                        .char_limit(768)
                        .desired_width((ui.available_width() - 4.0).clamp(100.0, 290.0))
                        .hint_text("E2 A2 D3 G3 B3 E4"),
                )
                .labelled_by(label.id)
                .on_hover_text(
                    "Enter note names with octaves or MIDI numbers separated by spaces or commas.",
                );
            });
        }
    }
}

fn name_combo(response: &egui::Response, name: &str, value: &str) {
    response.widget_info(|| {
        let mut info =
            egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, response.enabled(), name);
        info.current_text_value = Some(value.into());
        info
    });
}

fn parse_tuning(value: &str) -> Result<Vec<Pitch>, catalog::Error> {
    value
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|token| !token.is_empty())
        .map(|token| {
            Pitch::parse(token)
                .or_else(|| token.parse::<i16>().ok().map(Pitch))
                .ok_or(catalog::Error::Query("Enter tuning pitches like E2 or 40."))
        })
        .collect()
}

fn instrument_label(instrument: Instrument) -> &'static str {
    match instrument {
        Instrument::Guitar => "Guitar",
        Instrument::Bass => "Bass",
        Instrument::Drums => "Drums",
        Instrument::Other => "Other instruments",
    }
}

fn difficulty_label(difficulty: catalog::Difficulty) -> &'static str {
    match difficulty {
        catalog::Difficulty::Easy => "Easy",
        catalog::Difficulty::Intermediate => "Intermediate",
        catalog::Difficulty::Hard => "Hard",
    }
}

pub(super) enum Action {
    Local(SourceId),
    Retrieve(Box<ScoreRequest>),
}

enum ProviderState {
    Queued,
    Searching,
    Ready { more: bool },
    Failed { error: catalog::Error, retry: bool },
}

struct ProviderRow {
    source: SourceId,
    state: ProviderState,
}

#[derive(Default)]
pub(super) struct Search {
    open: bool,
    focus_query: bool,
    pattern: String,
    submitted_query: Option<(Query, Vec<SourceId>)>,
    coordinator: Coordinator,
    generation: Option<Generation>,
    providers: Vec<ProviderRow>,
    rows: Vec<Row>,
    order: Vec<usize>,
    selected: Option<usize>,
    focus_row: Option<usize>,
    reset_scroll: bool,
    input_error: Option<catalog::Error>,
    cancelled: bool,
    completed: bool,
}

impl Search {
    pub fn with_coordinator(coordinator: Coordinator) -> Self {
        Self {
            coordinator,
            ..Self::default()
        }
    }

    pub fn open(&mut self) {
        self.open = true;
        self.focus_query = true;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn close(&mut self) {
        self.open = false;
        if self.generation.is_some() && self.coordinator.busy() {
            self.cancel();
        }
    }

    fn cancel(&mut self) {
        self.coordinator.cancel();
        self.generation = None;
        self.cancelled = true;
        self.providers.clear();
    }

    fn submit(&mut self, prefs: &Preferences) {
        let sources = prefs.sources(&self.coordinator);
        let result = prefs.query(&self.pattern).and_then(|query| {
            let generation = self.coordinator.start(query.clone(), &sources)?;
            self.submitted_query = Some((query, sources.clone()));
            Ok(generation)
        });
        match result {
            Ok(generation) => {
                self.input_error = None;
                self.generation = Some(generation);
                self.cancelled = false;
                self.completed = false;
                self.providers = sources
                    .into_iter()
                    .map(|source| ProviderRow {
                        source,
                        state: ProviderState::Queued,
                    })
                    .collect();
                self.rows.clear();
                self.order.clear();
                self.selected = None;
                self.focus_row = None;
                self.reset_scroll = true;
            }
            Err(error) => self.input_error = Some(error),
        }
    }

    fn update(&mut self, ctx: &Context, prefs: &TablePrefs) {
        let first_new_row = self.rows.len();
        while let Some(event) = self.coordinator.poll_event() {
            self.accept_event(event);
        }
        if first_new_row != self.rows.len() {
            self.order.extend(first_new_row..self.rows.len());
            self.sort(prefs);
        }
        if self.coordinator.busy() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn accept_event(&mut self, event: Event) {
        let (generation, source, state) = match event {
            Event::Searching(generation, source) => (generation, source, ProviderState::Searching),
            Event::Completed(generation, outcome) if Some(generation) == self.generation => {
                let state = match outcome.result {
                    Ok(page) => {
                        self.rows.extend(page.items.into_iter().map(|item| {
                            let retrievable = self.coordinator.can_retrieve(&item);
                            Row::new(item, retrievable)
                        }));
                        ProviderState::Ready {
                            more: page.next.is_some(),
                        }
                    }
                    Err(error) => {
                        let retry = !matches!(
                            error,
                            catalog::Error::Unavailable | catalog::Error::Query(_)
                        );
                        ProviderState::Failed { error, retry }
                    }
                };
                (generation, outcome.provider, state)
            }
            Event::Finished(generation) if Some(generation) == self.generation => {
                self.completed = true;
                return;
            }
            _ => return,
        };
        if Some(generation) == self.generation
            && let Some(provider) = self
                .providers
                .iter_mut()
                .find(|provider| provider.source == source)
        {
            provider.state = state;
        }
    }

    fn provider_controls(&mut self, ui: &mut Ui) {
        let Some(generation) = self.generation else {
            return;
        };
        for row in &mut self.providers {
            ui.horizontal_wrapped(|ui| {
                ui.strong(row.source.capability().name);
                let idle = !self.coordinator.busy();
                let queued = match &row.state {
                    ProviderState::Queued => {
                        ui.label("Queued");
                        false
                    }
                    ProviderState::Searching => {
                        crate::ui::design::busy(ui);
                        ui.label("Searching…");
                        false
                    }
                    ProviderState::Ready { more: true } => {
                        ui.add_enabled(idle, egui::Button::new("Load more"))
                            .on_hover_text("Fetch this provider’s next page.")
                            .clicked()
                            && self.coordinator.next_for(generation, row.source)
                    }
                    ProviderState::Ready { more: false } => {
                        ui.small("End of results");
                        false
                    }
                    ProviderState::Failed { error, retry } => {
                        ui.colored_label(ui.visuals().error_fg_color, error.to_string());
                        *retry
                            && ui.add_enabled(idle, egui::Button::new("Retry")).clicked()
                            && self.coordinator.retry_for(generation, row.source)
                    }
                };
                if queued {
                    row.state = ProviderState::Queued;
                    ui.ctx().request_repaint();
                }
            });
        }
    }

    pub fn show(&mut self, ctx: &Context, prefs: &mut Preferences) -> Option<Action> {
        self.update(ctx, &prefs.table);
        if !self.open {
            return None;
        }
        if !super::design::focus::popup_was_open(ctx)
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            ctx.memory_mut(|memory| memory.surrender_focus(egui::Id::new("catalog_query")));
            self.close();
            return None;
        }
        let region = ctx.content_rect().shrink(8.0);
        let width = (region.width() - 24.0).max(1.0);
        let mut open = self.open;
        let result = egui::Window::new("Find Songs Online")
            .id(egui::Id::new("catalog_search_window"))
            .open(&mut open)
            .default_size([width.min(1050.0), region.height().min(620.0)])
            .min_width(width.min(430.0))
            .max_width(width)
            .min_height(region.height().min(280.0))
            .constrain_to(region)
            .vscroll(true)
            .show(ctx, |ui| {
                ui.set_max_width(ui.available_width().min(width));
                self.content(ui, prefs)
            })
            .and_then(|response| response.inner)
            .flatten();
        if result.is_some() || !open {
            ctx.memory_mut(|memory| memory.surrender_focus(egui::Id::new("catalog_query")));
            self.close();
        }
        result
    }

    fn content(&mut self, ui: &mut Ui, prefs: &mut Preferences) -> Option<Action> {
        let mut submit = false;
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("Song or artist");
            let edit = ui
                .add(
                    super::design::search(&mut self.pattern, "Search song titles or artists")
                        .id(egui::Id::new("catalog_query"))
                        .return_key(None)
                        .char_limit(250)
                        .desired_width((ui.available_width() - 158.0).clamp(120.0, 490.0)),
                )
                .labelled_by(label.id);
            if std::mem::take(&mut self.focus_query) {
                edit.request_focus();
            }
            submit = edit.has_focus()
                && ui.input_mut(|input| {
                    let mut pressed = false;
                    input.events.retain(|event| {
                        if let egui::Event::Key {
                            key: Key::Enter,
                            pressed: true,
                            repeat,
                            modifiers,
                            ..
                        } = event
                            && modifiers.matches_exact(Modifiers::NONE)
                        {
                            pressed |= !repeat;
                            return false;
                        }
                        true
                    });
                    pressed
                });
            submit |= ui
                .button("Search")
                .on_hover_text("Search the selected website. An empty query lists popular songs.")
                .clicked();
            if self.generation.is_some()
                && self.coordinator.busy()
                && ui.button("Cancel search").clicked()
            {
                self.cancel();
            }
        });
        if submit {
            self.submit(prefs);
            ui.ctx().request_repaint();
        }
        prefs.filters(ui, &self.coordinator);
        if let Some((query, sources)) = &self.submitted_query
            && (prefs.query(&self.pattern).as_ref().ok() != Some(query)
                || prefs.sources(&self.coordinator) != *sources)
        {
            ui.small("Press Search to apply your changes.");
        }
        if let Some(error) = &self.input_error {
            ui.colored_label(ui.visuals().error_fg_color, error.to_string());
        }
        self.provider_controls(ui);
        if self.cancelled {
            ui.label("Search cancelled.");
        }
        if self.rows.is_empty() {
            if self.completed
                && self
                    .providers
                    .iter()
                    .any(|row| matches!(row.state, ProviderState::Ready { .. }))
            {
                ui.label("No results match these filters on the loaded pages.");
            }
            return local_options(ui, None);
        }

        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            let count = self.rows.len();
            ui.label(format!(
                "{count} {}",
                if count == 1 { "result" } else { "results" }
            ));
            if prefs.table.controls(ui) {
                self.order.sort_unstable();
            }
        });
        let remaining = ui.clip_rect().bottom() - ui.cursor().min.y;
        let details_space = if self.selected.is_some() { 185.0 } else { 12.0 };
        let height = (remaining - details_space).clamp(104.0, 420.0);
        self.table(ui, &mut prefs.table, height);
        if let Some(selected) = self.selected {
            ui.separator();
            action = self.details(ui, selected);
        }
        action
    }
}

fn local_options(ui: &mut Ui, source: Option<SourceId>) -> Option<Action> {
    ui.horizontal_wrapped(|ui| {
        if ui.button("Import a local music file…").clicked() {
            return Some(Action::Local(SourceId::LocalMusic));
        }
        if source == Some(SourceId::Songsterr)
            && ui.button("Import local Songsterr JSON…").clicked()
        {
            return Some(Action::Local(SourceId::Songsterr));
        }
        None
    })
    .inner
}

fn details_scroll(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    ScrollArea::vertical()
        .id_salt("catalog_track_details")
        .max_height(155.0)
        .auto_shrink([false, true])
        .show(ui, add_contents);
}

#[cfg(test)]
pub(super) mod tests;
