//! Shared, project-independent desktop catalog window.
mod table;

use std::time::Duration;

use eframe::egui::{
    self, ComboBox, Context, Key, Modifiers, Rect, ScrollArea, Sense, Stroke, TextEdit, Ui,
    UiBuilder, vec2,
};
use fretforge::{
    arrangement,
    import::{
        catalog::{self, Coordinator, Event, Generation, Instrument, Query, ScoreRequest},
        sources::SourceId,
    },
    music::{InstrumentPreset, Pitch},
};
use serde::{Deserialize, Serialize};

use super::design::{self, Action as Kind, Palette, Type, spacing};
use table::{Row, Sorting, pitches};

/// The narrowest window that still shows the list beside the details.
const SIDE_BY_SIDE: f32 = 640.0;

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(super) struct Preferences {
    provider: Option<String>,
    instrument: Option<Instrument>,
    tuning: TuningFilter,
    custom_tuning: String,
    sorting: Sorting,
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
            page_size: 25,
            ..Query::default()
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
    }

    fn filtered(&self) -> bool {
        self.provider.is_some() || self.instrument.is_some() || self.tuning != TuningFilter::Any
    }

    fn filters(&mut self, ui: &mut Ui, coordinator: &Coordinator) {
        ui.horizontal_wrapped(|ui| {
            let provider = coordinator
                .available()
                .find(|id| Some(id.capability().key) == self.provider.as_deref());
            let website = provider.map_or("All websites", |id| id.capability().name);
            filter(
                ui,
                "Website",
                website,
                provider.is_some(),
                "Website to search",
                |ui| {
                    design::option(ui, &mut self.provider, None, "All websites");
                    for id in coordinator.available() {
                        let source = id.capability();
                        design::option(
                            ui,
                            &mut self.provider,
                            Some(source.key.into()),
                            source.name,
                        );
                    }
                },
            );
            let instrument = self.instrument.map_or("Any instrument", instrument_label);
            filter(
                ui,
                "Instrument",
                instrument,
                self.instrument.is_some(),
                "Instrument filter",
                |ui| {
                    design::option(ui, &mut self.instrument, None, "Any instrument");
                    for instrument in [
                        Instrument::Guitar,
                        Instrument::Bass,
                        Instrument::Drums,
                        Instrument::Other,
                    ] {
                        design::option(
                            ui,
                            &mut self.instrument,
                            Some(instrument),
                            instrument_label(instrument),
                        );
                    }
                },
            );
            let tuning = self.tuning.label();
            filter(
                ui,
                "Tuning",
                &tuning,
                self.tuning != TuningFilter::Any,
                "Exact open-string pitches, lowest string first",
                |ui| {
                    design::option(ui, &mut self.tuning, TuningFilter::Any, "Any tuning");
                    design::option(ui, &mut self.tuning, TuningFilter::Custom, "Custom tuning");
                    for profile in PROFILES {
                        ui.separator();
                        ui.strong(profile.label());
                        for (index, preset) in arrangement::presets(profile).iter().enumerate() {
                            design::option(
                                ui,
                                &mut self.tuning,
                                TuningFilter::Preset(profile, index),
                                preset.name,
                            )
                            .on_hover_text(pitches(preset.tuning(profile).open_strings()));
                        }
                    }
                },
            );
            if self.filtered() && design::action(ui, "Clear filters", Kind::Ghost).clicked() {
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

/// One filter list. It is tinted while it narrows the results.
fn filter(
    ui: &mut Ui,
    name: &str,
    value: &str,
    active: bool,
    help: &str,
    options: impl FnOnce(&mut Ui),
) {
    ui.scope(|ui| {
        if active {
            let p = Palette::of(ui);
            let state = &mut ui.visuals_mut().widgets.inactive;
            state.weak_bg_fill = p.selected;
            state.bg_stroke.color = p.accent;
        }
        let response = ComboBox::from_id_salt(("catalog filter", name))
            .selected_text(value)
            .width(130.0)
            .height(310.0)
            .show_ui(ui, |ui| {
                // The tint belongs to the closed list only.
                ui.reset_style();
                ui.set_min_width(170.0);
                options(ui);
            })
            .response
            .on_hover_text(help);
        response.widget_info(|| {
            let mut info =
                egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, response.enabled(), name);
            info.current_text_value = Some(value.into());
            info
        });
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

    fn update(&mut self, ctx: &Context, sorting: Sorting) {
        let first_new_row = self.rows.len();
        while let Some(event) = self.coordinator.poll_event() {
            self.accept_event(event);
        }
        if first_new_row != self.rows.len() {
            self.order.extend(first_new_row..self.rows.len());
            self.sort(sorting);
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

    /// Progress, errors and the next page of each searched website.
    fn provider_controls(&mut self, ui: &mut Ui, centered: bool) {
        let Some(generation) = self.generation else {
            return;
        };
        let several = self.providers.len() > 1;
        for row in &mut self.providers {
            let content = |ui: &mut Ui| {
                if several {
                    ui.label(Type::Button.text(row.source.capability().name));
                }
                let quiet = Palette::of(ui).secondary;
                let idle = !self.coordinator.busy();
                let queued = match &row.state {
                    ProviderState::Queued => {
                        ui.label(Type::Body.text("Queued").color(quiet));
                        false
                    }
                    ProviderState::Searching => {
                        design::busy(ui);
                        ui.label(Type::Body.text("Searching…").color(quiet));
                        false
                    }
                    ProviderState::Ready { more: true } => {
                        ui.add_enabled(idle, egui::Button::new("Load more"))
                            .on_hover_text("Fetch this website’s next page.")
                            .clicked()
                            && self.coordinator.next_for(generation, row.source)
                    }
                    ProviderState::Ready { more: false } => {
                        ui.label(Type::Secondary.text("End of results").color(quiet));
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
            };
            if centered {
                ui.vertical_centered(content);
            } else {
                ui.horizontal_wrapped(content);
            }
        }
    }

    pub fn show(&mut self, ctx: &Context, prefs: &mut Preferences) -> Option<Action> {
        self.update(ctx, prefs.sorting);
        if !self.open {
            return None;
        }
        if !design::focus::popup_was_open(ctx)
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            ctx.memory_mut(|memory| memory.surrender_focus(egui::Id::new("catalog_query")));
            self.close();
            return None;
        }
        let region = ctx.content_rect().shrink(8.0);
        let width = (region.width() - 24.0).max(1.0);
        // The title bar and the margins come on top of the size given to the window.
        let chrome = 88.0;
        let tallest = (region.height() - chrome).max(1.0);
        let size = vec2(width.min(1050.0), tallest.min(620.0));
        let mut open = self.open;
        let result = egui::Window::new(Type::Section.text("Find Songs Online"))
            .id(egui::Id::new("catalog_search_window"))
            .open(&mut open)
            .default_size(size)
            .default_pos(region.center() - (size + vec2(24.0, chrome)) / 2.0)
            .min_width(width.min(430.0))
            .max_size([width, tallest])
            .min_height(tallest.min(300.0))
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
        ui.add_space(spacing::SMALL);
        ui.horizontal(|ui| {
            let busy = self.generation.is_some() && self.coordinator.busy();
            let button = 96.0;
            let gap = ui.spacing().item_spacing.x;
            let buttons = (button + gap) * if busy { 2.0 } else { 1.0 };
            let edit = ui.add(
                design::search(&mut self.pattern, "Song title or artist")
                    .id(egui::Id::new("catalog_query"))
                    .return_key(None)
                    .char_limit(250)
                    .margin(egui::Margin::symmetric(10, 4))
                    .min_size(vec2(0.0, spacing::CONTROL))
                    // The width leaves out the margins. A row wider than the window would widen it.
                    .desired_width((ui.available_width() - buttons - 22.0).max(120.0)),
            );
            let text = self.pattern.clone();
            edit.widget_info(|| {
                let mut info = egui::WidgetInfo::labeled(
                    egui::WidgetType::TextEdit,
                    edit.enabled(),
                    "Song or artist",
                );
                info.current_text_value = Some(text.clone());
                info
            });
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
            submit |= design::action_sized(ui, "Search", Kind::Primary, button)
                .on_hover_text(
                    "Search the selected website. A tuning works without a title or artist.",
                )
                .clicked();
            if busy && design::action_sized(ui, "Cancel", Kind::Secondary, button).clicked() {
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
        ui.add_space(spacing::SMALL);
        // Content taller than the window would make it grow, so this errs on the small side.
        let footer = spacing::CONTROL + spacing::DEFAULT * 4.0;
        let height = (ui.clip_rect().bottom() - ui.cursor().min.y - footer).max(170.0);
        let size = vec2(ui.available_width(), height);
        let (body, _) = ui.allocate_exact_size(size, Sense::hover());
        let mut action = if self.rows.is_empty() {
            self.empty(&mut ui.new_child(UiBuilder::new().max_rect(body)));
            None
        } else {
            self.results(ui, body, prefs)
        };
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(
                Type::Body
                    .text("Already have a file?")
                    .color(Palette::of(ui).secondary),
            );
            if ui.button("Import a local music file…").clicked() {
                action = Some(Action::Local(SourceId::LocalMusic));
            }
        });
        action
    }

    /// The list and the details of the chosen song, side by side when there is room.
    fn results(&mut self, ui: &mut Ui, body: Rect, prefs: &mut Preferences) -> Option<Action> {
        let gap = spacing::MEDIUM;
        let (list, details) = if body.width() >= SIDE_BY_SIDE {
            let left = (body.width() * 0.6).floor();
            (
                Rect::from_min_size(body.min, vec2(left, body.height())),
                Rect::from_min_max(body.min + vec2(left + gap, 0.0), body.max),
            )
        } else {
            let top = (body.height() * 0.5).floor();
            (
                Rect::from_min_size(body.min, vec2(body.width(), top)),
                Rect::from_min_max(body.min + vec2(0.0, top + gap), body.max),
            )
        };
        let mut left = ui.new_child(UiBuilder::new().id_salt("song list").max_rect(list));
        left.set_clip_rect(list.expand(2.0).intersect(ui.clip_rect()));
        let footer = spacing::CONTROL + spacing::DEFAULT;
        let height = left.available_height() - footer * self.providers.len().max(1) as f32;
        self.table(&mut left, &mut prefs.sorting, height);
        left.horizontal_wrapped(|ui| {
            ui.label(
                Type::Body
                    .text(design::count(self.rows.len(), "result"))
                    .color(Palette::of(ui).secondary),
            );
            self.provider_controls(ui, false);
            self.cancelled_note(ui);
        });

        let p = Palette::of(ui);
        ui.painter().rect(
            details,
            spacing::CONTROL_RADIUS,
            p.card,
            Stroke::new(spacing::BORDER, p.subtle_divider),
            egui::StrokeKind::Inside,
        );
        let inner = details.shrink(spacing::LARGE.min(details.height() / 8.0));
        let mut right = ui.new_child(UiBuilder::new().id_salt("song details").max_rect(inner));
        right.set_clip_rect(inner.expand(2.0).intersect(ui.clip_rect()));
        match self.selected {
            Some(selected) => {
                ScrollArea::vertical()
                    .id_salt(("catalog details", selected))
                    .auto_shrink([false, false])
                    .show(&mut right, |ui| self.details(ui, selected))
                    .inner
            }
            None => {
                message(
                    &mut right,
                    "Select a song",
                    "Its file details and tracks appear here.",
                );
                None
            }
        }
    }

    fn cancelled_note(&self, ui: &mut Ui) {
        if self.cancelled {
            ui.label(
                Type::Body
                    .text("Search cancelled.")
                    .color(Palette::of(ui).secondary),
            );
        }
    }

    /// What fills the window while there are no songs to list.
    fn empty(&mut self, ui: &mut Ui) {
        let ready = |row: &ProviderRow| matches!(row.state, ProviderState::Ready { .. });
        if self.completed && self.providers.iter().any(ready) {
            message(
                ui,
                "No results",
                "No songs match these filters on the loaded pages.",
            );
        } else if self.cancelled {
            message(ui, "Search cancelled", "Press Search to try again.");
        } else if self.generation.is_none() {
            message(
                ui,
                "Find a song",
                "Enter a title or an artist, or choose a tuning. Then press Search.",
            );
        } else {
            message(ui, "", "");
        }
        self.provider_controls(ui, true);
    }
}

fn message(ui: &mut Ui, title: &str, text: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.3).min(110.0));
        if !title.is_empty() {
            ui.label(Type::Section.text(title));
            ui.label(Type::Body.text(text).color(Palette::of(ui).secondary));
        }
        ui.add_space(spacing::DEFAULT);
    });
}

#[cfg(test)]
pub(super) mod tests;
