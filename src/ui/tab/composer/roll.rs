//! The piano roll: the same notes as the tablature, drawn by pitch and time.
use std::{collections::BTreeSet, time::Instant};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Key, Painter, Pos2, Rect, Response,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, WidgetType, pos2, vec2,
};
use fretforge::{
    audio::bank::Preset,
    edit::{self, Block, Length, NoteClip, Place, View},
    music::{self, ChordKind, Fingering, Pitch, ScaleKind, Tick, Track, Tuning},
    project::Project,
    transport::State,
};
use uuid::Uuid;

use super::{Command, FretForge, Input, ScoreMark, bar::string_name, closest_row};
use crate::ui::{
    PlaybackSource,
    design::{self, Chrome, Icon, Palette, Type, tooltips},
    tab::toolbar::{self, HIT},
};

/// Width of the Grid button, and of each icon button beside it.
const GRID: f32 = 58.0;
const TOOL: f32 = 28.0;
const KEYS: f32 = GRID + 3.0 * TOOL;
const HEADER: f32 = 28.0;
const LANE: f32 = 70.0;
/// Room for the label on the divider.
const FOOT: f32 = 18.0;
/// Width of a quarter note and height of a semitone at 100% zoom.
const QUARTER: f32 = 104.0;
const ROW: f32 = 17.0;
/// Rows shown past the lowest and highest pitch of the instrument.
const MARGIN: i16 = 3;
const SWITCH: f32 = 176.0;
/// Wheel movement that switches to the next position. One notch of a mouse wheel is 40.
const WHEEL: f32 = 30.0;

const GRIDS: [(u32, &str, &str); 6] = [
    (480, "1/4", "1/4"),
    (240, "1/8", "1/8"),
    (120, "1/16", "1/16"),
    (60, "1/32", "1/32"),
    (160, "1/8 triplet", "1/8T"),
    (80, "1/16 triplet", "1/16T"),
];

/// What the left mouse button does on an empty spot, or on notes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Tool {
    #[default]
    Draw,
    Paint,
    Slice,
    Chord,
}

const TOOLS: [(Tool, &str, &str); 4] = [
    (Tool::Draw, "Draw", "write, move, select"),
    (Tool::Paint, "Paint", "drag a row of notes"),
    (Tool::Slice, "Slice", "click a note to cut it"),
    (Tool::Chord, "Chord", "click the root note"),
];

/// Song version, part, time, pitch and type of a chord.
type Stamp = (u64, View, (Tick, Tick), i16, ChordKind, Option<u32>);

/// Notes of the other parts, in order of their start.
pub(super) struct Ghosts {
    generation: u64,
    track: Uuid,
    /// Start, end, pitch and part.
    pub notes: Vec<(Tick, Tick, i16, Uuid)>,
}

/// State of the roll in one open song.
pub(super) struct Roll {
    pub on: bool,
    /// Selected notes, by their first part.
    pub picked: Vec<Uuid>,
    /// Pitch of the cursor.
    pitch: Option<i16>,
    /// Steps in ticks. Zero follows no grid, which only recorded parts allow.
    pub grid: u32,
    pub tool: Tool,
    /// What the chord tool writes.
    pub chord: ChordKind,
    /// The string that chords start on, where it can hold them.
    pub root_string: Option<u32>,
    /// Wheel movement with Alt held that has not switched a position yet.
    wheel: f32,
    /// The chord under the pointer: what it was found for, and its shape.
    pub preview: Option<(Stamp, Result<Vec<Fingering>, String>)>,
    drag: Option<Drag>,
    /// Notes the held right button has passed over. They go when it is let go.
    sweep: Option<(Pos2, Vec<Uuid>)>,
    blocks: Option<(u64, View, Vec<Block>)>,
    pub ghosts: Option<Ghosts>,
    /// Parts that are left out of the ghost notes.
    pub unseen: BTreeSet<Uuid>,
    /// The top row when last drawn. Other parts can add rows above it.
    high: Option<i16>,
    /// Zoom and scroll position when last drawn, to keep the pointer's place while zooming.
    zoom: f32,
    pub offset: egui::Vec2,
    centered: bool,
    /// Distance the middle button has moved the page since it was last drawn.
    pan: egui::Vec2,
    /// The page was scrolled away from the playhead, so it stops following for now.
    loose: bool,
    /// Pitch last heard while dragging notes.
    pub heard: Option<i16>,
    /// Length of the last resized note, for new notes.
    pub kept: Option<u32>,
    #[cfg(test)]
    pub ruler_y: f32,
    #[cfg(test)]
    pub drawn: Option<(Scale, Rect)>,
}

impl Default for Roll {
    fn default() -> Self {
        Self {
            on: false,
            picked: Vec::new(),
            pitch: None,
            grid: 120,
            tool: Tool::default(),
            chord: ChordKind::default(),
            root_string: None,
            wheel: 0.0,
            preview: None,
            drag: None,
            sweep: None,
            blocks: None,
            ghosts: None,
            unseen: BTreeSet::new(),
            high: None,
            zoom: 0.0,
            offset: egui::Vec2::ZERO,
            centered: false,
            pan: egui::Vec2::ZERO,
            loose: false,
            heard: None,
            kept: None,
            #[cfg(test)]
            ruler_y: 0.0,
            #[cfg(test)]
            drawn: None,
        }
    }
}

impl Roll {
    fn all(&self) -> &[Block] {
        self.blocks
            .as_ref()
            .map_or(&[][..], |(_, _, blocks)| blocks.as_slice())
    }

    /// The selected note, if it is a single one past the end of the song.
    pub fn spare(&self) -> Option<&Block> {
        let [id] = self.picked.as_slice() else {
            return None;
        };
        let block = self.all().iter().find(|block| block.id() == *id)?;
        block.spare.then_some(block)
    }
}

#[derive(Clone, Copy)]
enum Drag {
    Move { note: Uuid, tick: f64, pitch: i16 },
    Size { note: Uuid, tick: f64 },
    Select { tick: f64, y: f32, add: bool },
    Loudness { note: Uuid },
    Paint { from: Tick, pitch: i16 },
}

/// What a drag does so far.
#[derive(Clone, Copy, Default, PartialEq)]
struct Change {
    ticks: i64,
    semitones: i16,
    stretch: i64,
    loudness: i16,
}

/// Which pitch and time each point of the roll stands for.
#[derive(Clone, Copy)]
pub(super) struct Scale {
    origin: Pos2,
    quarter: f32,
    pub row: f32,
    pub high: i16,
}

impl Scale {
    pub fn x(self, tick: f64) -> f32 {
        self.origin.x + (tick / 480.0 * f64::from(self.quarter)) as f32
    }

    fn tick(self, x: f32) -> f64 {
        (f64::from(x - self.origin.x) / f64::from(self.quarter) * 480.0).max(0.0)
    }

    pub fn y(self, pitch: i16) -> f32 {
        self.origin.y + f32::from(self.high - pitch) * self.row
    }

    fn pitch(self, y: f32) -> i16 {
        self.high - ((y - self.origin.y) / self.row).floor() as i16
    }

    fn block(self, block: &Block, change: Change) -> Rect {
        let start = block.start as f64 + change.ticks as f64;
        let end = block.end as f64 + (change.ticks + change.stretch) as f64;
        let left = self.x(start);
        let top = self.y(block.pitch.0 + change.semitones);
        Rect::from_min_max(
            pos2(left + 0.5, top + 0.5),
            pos2((self.x(end) - 0.5).max(left + 4.0), top + self.row - 0.5),
        )
    }
}

fn black(pitch: i16) -> bool {
    matches!(pitch.rem_euclid(12), 1 | 3 | 6 | 8 | 10)
}

fn playable(tuning: &Tuning, pitch: i16) -> bool {
    tuning.open_strings().iter().any(|open| {
        pitch >= open.0 && i32::from(pitch) - i32::from(open.0) <= i32::from(tuning.fret_count())
    })
}

/// Short pages leave out the loudness bars.
pub(super) fn lane_height(area: Rect) -> f32 {
    if area.height() > 230.0 { LANE } else { 0.0 }
}

/// The part of a note that changes its length.
fn edge_of(rect: Rect) -> f32 {
    (rect.width() / 3.0).min(8.0)
}

/// The switch between the two views of a part. Returns whether it was used.
pub(super) fn switch(ui: &mut Ui, on: bool) -> bool {
    let mut roll = on;
    ui.allocate_ui(vec2(SWITCH, HIT), |ui| {
        design::choices(ui, &mut roll, &[(false, "Score"), (true, "Piano roll")]);
    });
    roll != on
}

/// Space for the switch, and for its small version.
pub(super) const SWITCH_WIDTH: f32 = SWITCH + 12.0;
pub(super) const SMALL_WIDTH: f32 = HIT + 8.0;

/// The same switch for narrow windows.
pub(super) fn small_switch(ui: &mut Ui, on: bool) -> bool {
    let painter = ui.painter().clone();
    let button = design::chrome(
        ui,
        "Piano roll",
        vec2(HIT, HIT),
        Some(on),
        Chrome::Icon,
        |response, ink| {
            let center = response.rect.center();
            for (x, y, width) in [(-9.0, -6.0, 8.0), (-2.0, -1.0, 7.0), (2.0, 4.0, 8.0)] {
                painter.rect_filled(
                    Rect::from_min_size(center + vec2(x, y), vec2(width, 3.5)),
                    1.0,
                    ink,
                );
            }
        },
    );
    tooltips::show(
        &button,
        if on {
            "Back to the score"
        } else {
            "Show the piano roll"
        },
    );
    button.clicked()
}

impl FretForge {
    /// Turns the page to the other view and keeps the selection.
    pub(super) fn toggle_roll(&mut self) {
        let Some(view) = self.view() else {
            return;
        };
        let Some(project) = self.session.document.as_ref().map(|doc| &doc.project) else {
            return;
        };
        let composer = &mut self.session.composer;
        composer.close_lists();
        composer.typed = None;
        composer.reveal = true;
        composer.roll.drag = None;
        composer.roll.sweep = None;
        let blocks = edit::blocks(project, view);
        let starts = edit::starts(&project.song);
        let place = |block: &Block| edit::place_at(&starts, block.start);
        if composer.roll.on {
            let picked: Vec<&Block> = blocks
                .iter()
                .filter(|block| !block.spare && composer.roll.picked.contains(&block.id()))
                .collect();
            composer.anchor = None;
            if let (Some(first), Some(last)) = (picked.first(), picked.last()) {
                let range = place(first)..=place(last);
                let inside = blocks.iter().filter(|b| range.contains(&place(b))).count();
                composer.place = place(first);
                // A stretch of time may hold notes that were left out. Those stay unselected.
                if picked.len() > 1 && inside == picked.len() {
                    composer.anchor = Some(place(first));
                    composer.place = place(last);
                }
                composer.unplaced = None;
                match first.position {
                    Some(position) => composer.string = position.string,
                    None if picked.len() == 1 => composer.unplaced = Some(first.id()),
                    None => {}
                }
            }
            composer.roll.picked.clear();
            composer.roll.on = false;
        } else {
            let selected = composer.selected(project, view).map(|note| note.id);
            let (from, to) = composer.range();
            composer.roll.picked = blocks
                .iter()
                .filter(|block| !block.spare)
                .filter(|block| match composer.anchor {
                    Some(_) => (from..=to).contains(&place(block)),
                    None => selected.is_some_and(|id| block.ids.contains(&id)),
                })
                .map(Block::id)
                .collect();
            composer.roll.pitch = composer.selected(project, view).map(|note| note.pitch.0);
            composer.unplaced = None;
            composer.roll.on = true;
            composer.roll.centered = false;
        }
    }

    fn refresh_blocks(&mut self, view: View) {
        let Some(project) = self.session.document.as_ref().map(|doc| &doc.project) else {
            return;
        };
        let generation = self.session.generation;
        let roll = &mut self.session.composer.roll;
        if roll
            .blocks
            .as_ref()
            .is_some_and(|(at, of, _)| (*at, *of) == (generation, view))
        {
            return;
        }
        let blocks = edit::blocks(project, view);
        roll.picked = blocks
            .iter()
            .filter(|block| block.ids.iter().any(|id| roll.picked.contains(id)))
            .map(Block::id)
            .collect();
        roll.blocks = Some((generation, view, blocks));
    }

    /// Collects the notes of the other parts, if they are shown.
    fn refresh_ghosts(&mut self, view: View) {
        let Some(project) = self.session.document.as_ref().map(|doc| &doc.project) else {
            return;
        };
        let generation = self.session.generation;
        let roll = &mut self.session.composer.roll;
        if !self.preferences.tablature.ghosts {
            roll.ghosts = None;
            return;
        }
        if roll
            .ghosts
            .as_ref()
            .is_some_and(|ghosts| (ghosts.generation, ghosts.track) == (generation, view.track))
        {
            return;
        }
        let mut notes: Vec<_> = other_parts(project, view)
            .flat_map(|track| {
                let view = View {
                    track: track.id,
                    arrangement: None,
                };
                // Notes past the end don't count, so other parts don't show them.
                let blocks = edit::blocks(project, view).into_iter();
                blocks
                    .filter(|block| !block.spare)
                    .map(move |block| (block.start, block.end, block.pitch.0, track.id))
            })
            .collect();
        notes.sort_unstable();
        roll.ghosts = Some(Ghosts {
            generation,
            track: view.track,
            notes,
        });
    }

    /// Selects notes and brings the shared cursor along.
    pub(super) fn pick_notes(&mut self, view: View, ids: Vec<Uuid>) {
        self.refresh_blocks(view);
        let Some(project) = self.session.document.as_ref().map(|doc| &doc.project) else {
            return;
        };
        let starts = edit::starts(&project.song);
        let first = self
            .session
            .composer
            .roll
            .blocks
            .iter()
            .flat_map(|(_, _, blocks)| blocks)
            .find(|block| ids.contains(&block.id()))
            .cloned();
        if let Some(first) = first {
            if first.spare {
                // The cursor stays in the song.
                let composer = &mut self.session.composer;
                (composer.anchor, composer.unplaced) = (None, None);
                composer.close_lists();
            } else {
                self.move_cursor(edit::place_at(&starts, first.start), false);
            }
            let composer = &mut self.session.composer;
            composer.roll.pitch = Some(first.pitch.0);
            if let Some(position) = first.position {
                composer.string = position.string;
            }
        }
        self.session.composer.roll.picked = ids;
    }

    pub(super) fn roll(&mut self, ui: &mut Ui, area: Rect, view: View) {
        self.refresh_blocks(view);
        self.refresh_ghosts(view);
        let Some(document) = &self.session.document else {
            return;
        };
        let project = &document.project;
        let (Ok(track), Ok(tuning)) = (view.track(project), view.tuning(project)) else {
            return;
        };
        let recorded = track.performance.is_some();
        let generation = self.session.generation;
        let timeline = self.session.playback.timeline();
        let starts = timeline.starts().to_vec();
        let end = starts.last().copied().unwrap_or(0);
        let composer = &mut self.session.composer;
        composer.place = super::nearest(project, composer.place);
        let roll = &mut composer.roll;
        if roll.grid == 0 && !recorded {
            roll.grid = 120;
        }
        let blocks = roll
            .blocks
            .as_ref()
            .map_or(&[][..], |(_, _, blocks)| blocks.as_slice());

        // The pitches from the lowest string to the last fret, and any note outside them.
        let open = tuning.open_strings();
        let ghosts = roll.ghosts.as_ref().map_or(&[][..], |ghosts| &ghosts.notes);
        let ghosts = || {
            ghosts
                .iter()
                .filter(|(.., part)| !roll.unseen.contains(part))
        };
        let pitches = || {
            let highest = open.iter().map(|p| p.0 + tuning.fret_count() as i16);
            open.iter()
                .map(|pitch| pitch.0)
                .chain(highest)
                .chain(blocks.iter().map(|block| block.pitch.0))
                .chain(ghosts().map(|(_, _, pitch, _)| *pitch))
        };
        let low = (pitches().min().unwrap_or(40) - MARGIN).max(0);
        let high = (pitches().max().unwrap_or(88) + MARGIN).min(127);
        let cursor_pitch = roll
            .pitch
            .get_or_insert_with(|| {
                let middle = (open.iter().map(|pitch| i32::from(pitch.0)).sum::<i32>()
                    / open.len().max(1) as i32) as i16;
                blocks
                    .iter()
                    .find(|block| block.start >= starts[composer.place.measure as usize])
                    .map_or(middle, |block| block.pitch.0)
            })
            .to_owned()
            .clamp(low, high);
        roll.pitch = Some(cursor_pitch);

        let p = Palette::of(ui);
        let zoom = self.preferences.tablature.zoom;
        let lane_height = lane_height(area);
        let notes = Rect::from_min_max(
            area.min + vec2(KEYS, HEADER),
            pos2(area.right(), area.bottom() - lane_height - FOOT),
        );
        let quarter = QUARTER * zoom;
        let row = (ROW * zoom).clamp(12.0, 34.0);
        // The page goes on past the end, and past the last note that is there.
        let last = blocks.iter().map(|block| block.end).max().unwrap_or(0);
        let shown = f64::from(notes.width() / quarter * 480.0) as Tick;
        let long = edit::grown(&project.song, end.max(last) + shown.max(4 * 1920));
        let size = vec2(
            (long[long.len() - 1] as f64 / 480.0 * f64::from(quarter)) as f32,
            row * f32::from(high - low + 1),
        );

        // Where the page opens, follows playback, or keeps the pointer's place while zooming.
        let mut offset = roll.offset;
        let old = roll.offset;
        if roll.zoom > 0.0 && roll.zoom != zoom {
            let at = ui
                .input(|input| input.pointer.hover_pos())
                .filter(|at| notes.contains(*at))
                .map_or(notes.size() / 2.0, |at| at - notes.min);
            offset.x = (offset.x + at.x) * zoom / roll.zoom - at.x;
            let old_row = (ROW * roll.zoom).clamp(12.0, 34.0);
            offset.y = (offset.y + at.y) * row / old_row - at.y;
        }
        roll.zoom = zoom;
        // Rows that come or go above must not move the notes.
        if let Some(old) = roll.high.replace(high) {
            offset.y += f32::from(high - old) * row;
        }
        let cursor = starts[composer.place.measure as usize] + Tick::from(composer.place.offset);
        let cursor_x = (cursor as f64 / 480.0 * f64::from(quarter)) as f32;
        let cursor_y = f32::from(high - cursor_pitch) * row;
        if std::mem::take(&mut composer.reveal) {
            if !roll.centered {
                roll.centered = true;
                offset.y = cursor_y + row / 2.0 - notes.height() / 2.0;
                offset.x = cursor_x - notes.width() * 0.25;
            }
            let (left, top) = (offset.x + 24.0, offset.y + row);
            if cursor_x < left {
                offset.x = cursor_x - 60.0;
            } else if cursor_x > offset.x + notes.width() - 60.0 {
                offset.x = cursor_x - notes.width() * 0.3;
            }
            if cursor_y < top {
                offset.y = cursor_y - row * 2.0;
            } else if cursor_y > offset.y + notes.height() - row * 2.0 {
                offset.y = cursor_y - notes.height() + row * 3.0;
            }
        }
        let now = Instant::now();
        let playback = &mut self.session.playback;
        let playing =
            self.session.source != PlaybackSource::YouTube && playback.state() == State::Playing;
        let head = playing
            .then(|| playback.position(now))
            .flatten()
            .map(|position| position.tick);
        if playing {
            ui.ctx().request_repaint();
        }
        offset -= std::mem::take(&mut roll.pan);
        if let Some(tick) = head {
            let x = (tick / 480.0 * f64::from(quarter)) as f32;
            if (offset.x..=offset.x + notes.width() * 0.9).contains(&x) {
                roll.loose = false;
            } else if !roll.loose && self.preferences.tablature.auto_follow {
                offset.x = x - notes.width() * 0.1;
            }
        } else {
            roll.loose = false;
        }
        offset = offset.max(egui::Vec2::ZERO);

        let mut child = ui.new_child(UiBuilder::new().id_salt("piano_roll").max_rect(notes));
        child.set_clip_rect(notes.intersect(ui.clip_rect()));
        design::overlay_scroll(&mut child);
        let mut scroll = ScrollArea::both()
            .auto_shrink([false, false])
            .scroll_source(egui::scroll_area::ScrollSource {
                drag: false,
                ..Default::default()
            });
        if offset != old {
            scroll = scroll.scroll_offset(offset);
        }
        // With Alt held the wheel switches positions and leaves the page where it is.
        let turned = ui.input_mut(|input| {
            let over = input
                .pointer
                .hover_pos()
                .is_some_and(|at| notes.contains(at));
            if !over || !input.modifiers.alt || input.modifiers.ctrl {
                return 0.0;
            }
            input.smooth_scroll_delta = egui::Vec2::ZERO;
            input.raw_scroll_delta.y
        });
        if turned == 0.0 && !ui.input(|input| input.modifiers.alt) {
            roll.wheel = 0.0;
        }
        roll.wheel += turned;
        let output = scroll.show(&mut child, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(size.max(ui.available_size()), Sense::click_and_drag());
            (rect.min, response)
        });
        let (origin, response) = output.inner;
        // Scrolling by hand during playback lets the user look around.
        roll.loose |= head.is_some() && (output.state.offset.x - offset.x).abs() > 1.0;
        roll.offset = output.state.offset;
        let scale = Scale {
            origin,
            quarter,
            row,
            high,
        };
        let grid = roll.grid;

        // What the pointer is on.
        let pointer = ui.input(|input| input.pointer.interact_pos());
        let hover = response.hover_pos();
        let hit = |at: Pos2| {
            let over = |block: &&Block| scale.block(block, Change::default()).contains(at);
            // Selected notes come first where notes cross.
            blocks
                .iter()
                .filter(over)
                .max_by_key(|block| (roll.picked.contains(&block.id()), block.start))
        };
        let shift = ui.input(|input| input.modifiers.shift);
        let mut act = None;
        let mut painted = None;

        let lane = Rect::from_min_max(
            pos2(notes.left(), notes.bottom()),
            pos2(notes.right(), notes.bottom() + lane_height),
        );
        let lane_response = ui.interact(lane, ui.id().with("roll_loudness"), Sense::drag());
        lane_response
            .widget_info(|| WidgetInfo::labeled(WidgetType::Other, true, "Loudness of the notes"));
        let level_y = |level: f32| lane.bottom() - 3.0 - level / 127.0 * (lane.height() - 10.0);
        let bar_at = |at: Pos2| {
            blocks
                .iter()
                .filter(|block| (scale.x(block.start as f64) + 3.0 - at.x).abs() < 8.0)
                .min_by_key(|block| {
                    let distance = (scale.x(block.start as f64) + 3.0 - at.x).abs();
                    let picked = roll.picked.contains(&block.id());
                    (!picked, distance as i32, 127 - block.velocity)
                })
        };

        let tool = roll.tool;
        let ticks = roll.kept.unwrap_or(composer.length.ticks());
        let held = self.composer.library.held(tuning);
        // Where a new note starts: the grid line before the pointer.
        let slot = |at: Pos2| {
            let tick = (scale.tick(at.x) as Tick).min(long[long.len() - 1] - 1);
            tick - Tick::from(edit::place_at(&long, tick).offset % grid.max(1))
        };
        let cut = |at: Pos2| {
            let tick = scale.tick(at.x) as Tick;
            if grid == 0 {
                tick
            } else {
                edit::snap(&long, tick, grid)
            }
        };
        if tool != Tool::Slice
            && response.drag_started_by(egui::PointerButton::Primary)
            && let Some(at) = ui.input(|input| input.pointer.press_origin())
        {
            let tick = scale.tick(at.x);
            roll.drag = Some(match hit(at) {
                Some(block) => {
                    let rect = scale.block(block, Change::default());
                    if !roll.picked.contains(&block.id()) {
                        act = Some(Act::Pick(vec![block.id()], false));
                    }
                    if at.x > rect.right() - edge_of(rect) {
                        Drag::Size {
                            note: block.id(),
                            tick,
                        }
                    } else {
                        Drag::Move {
                            note: block.id(),
                            tick,
                            pitch: scale.pitch(at.y),
                        }
                    }
                }
                None if tool == Tool::Paint => {
                    let pitch = scale.pitch(at.y);
                    painted = Some(pitch);
                    Drag::Paint {
                        from: slot(at),
                        pitch,
                    }
                }
                None => Drag::Select {
                    tick,
                    y: at.y - origin.y,
                    add: shift,
                },
            });
        }
        if lane_response.drag_started_by(egui::PointerButton::Primary)
            && let Some(at) = ui.input(|input| input.pointer.press_origin())
            && let Some(block) = bar_at(at)
        {
            if !roll.picked.contains(&block.id()) {
                // Notes that start together share a bar, so they change together.
                let beat = blocks.iter().filter(|other| other.start == block.start);
                act = Some(Act::Pick(beat.map(Block::id).collect(), false));
            }
            roll.drag = Some(Drag::Loudness { note: block.id() });
        }
        let picked_now = match &act {
            Some(Act::Pick(ids, _)) => ids.clone(),
            _ => roll.picked.clone(),
        };
        for area in [&response, &lane_response] {
            if area.dragged_by(egui::PointerButton::Middle) {
                roll.pan += area.drag_delta();
                roll.loose |= head.is_some();
                ui.ctx().request_repaint();
            }
        }
        let panning = response.dragged_by(egui::PointerButton::Middle)
            || lane_response.dragged_by(egui::PointerButton::Middle);
        let mut change = Change::default();
        let mut select = None;
        let mut hear = painted.filter(|pitch| playable(tuning, *pitch));
        let mut row_starts = Vec::new();
        if let (Some(drag), Some(at)) = (roll.drag, pointer) {
            let find = |id: Uuid| blocks.iter().find(|block| block.id() == id);
            let snapped = |tick: f64| {
                let tick = tick.round().clamp(0.0, long[long.len() - 1] as f64) as Tick;
                if grid == 0 {
                    tick
                } else {
                    edit::snap(&long, tick, grid)
                }
            };
            match drag {
                Drag::Move { note, tick, pitch } => {
                    if let Some(block) = find(note) {
                        change.semitones = scale.pitch(at.y) - pitch;
                        // Each new pitch is heard once, also on the way back.
                        let sounding = block.pitch.0 + change.semitones;
                        if roll.heard.replace(sounding).unwrap_or(block.pitch.0) != sounding
                            && playable(tuning, sounding)
                        {
                            hear = Some(sounding);
                        }
                        let from = block.written.0;
                        let moved = scale.tick(at.x) - tick;
                        // A small sideways wobble while changing the pitch moves nothing.
                        let pixels = moved as f32 / 480.0 * quarter;
                        if pixels.abs() > 4.0 {
                            change.ticks = snapped(from as f64 + moved) as i64 - from as i64;
                            // The first selected note stops at the start of the song.
                            let first = blocks
                                .iter()
                                .filter(|block| picked_now.contains(&block.id()))
                                .map(|block| block.written.0)
                                .min()
                                .unwrap_or(from);
                            change.ticks = change.ticks.max(-(first as i64));
                        }
                    }
                }
                Drag::Size { note, tick } => {
                    if let Some(block) = find(note) {
                        let from = block.written.1;
                        let moved = scale.tick(at.x) - tick;
                        let to = snapped(from as f64 + moved) as i64;
                        let least = (block.written.1 - block.written.0).min(grid.max(1).into());
                        change.stretch =
                            (to - from as i64).max((block.written.0 + least) as i64 - from as i64);
                    }
                }
                Drag::Select { tick, y, add } => {
                    let from = pos2(scale.x(tick), origin.y + y);
                    let area = Rect::from_two_pos(from, at);
                    let inside = blocks
                        .iter()
                        .filter(|block| scale.block(block, Change::default()).intersects(area))
                        .map(Block::id);
                    let mut ids: Vec<_> = inside.collect();
                    if add {
                        ids.extend(
                            roll.picked
                                .iter()
                                .filter(|id| !ids.contains(id))
                                .copied()
                                .collect::<Vec<_>>(),
                        );
                    }
                    select = Some((area, ids));
                }
                Drag::Paint { from, pitch } => {
                    let to = scale.tick(at.x) as Tick;
                    row_starts = edit::row(blocks, from, to, ticks, Pitch(pitch));
                }
                Drag::Loudness { note } => {
                    if let Some(block) = find(note) {
                        let level = (lane.bottom() - 3.0 - at.y) / (lane.height() - 10.0) * 127.0;
                        change.loudness =
                            level.round().clamp(1.0, 127.0) as i16 - i16::from(block.velocity);
                    }
                }
            }
            if ui.input(|input| input.key_pressed(Key::Escape)) {
                roll.drag = None;
                hear = None;
                row_starts.clear();
                change = Change::default();
                select = None;
            } else if !ui.input(|input| input.pointer.primary_down()) {
                roll.drag = None;
                act = Some(match (drag, select.take()) {
                    (Drag::Select { .. }, Some((_, ids))) => Act::Pick(ids, false),
                    (Drag::Size { note, .. }, _) => {
                        Act::Change(picked_now.clone(), change, Some(note))
                    }
                    (Drag::Paint { pitch, .. }, _) => {
                        Act::Paint(std::mem::take(&mut row_starts), ticks, pitch)
                    }
                    _ => Act::Change(picked_now.clone(), change, None),
                });
            }
        } else {
            roll.drag = None;
        }
        if roll.drag.is_none() {
            roll.heard = None;
        }
        if tool != Tool::Slice
            && response.clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            act = Some(match hit(at) {
                Some(block) if shift => {
                    let mut ids = roll.picked.clone();
                    if let Some(index) = ids.iter().position(|id| *id == block.id()) {
                        ids.remove(index);
                    } else {
                        ids.push(block.id());
                    }
                    Act::Pick(ids, false)
                }
                Some(block) => Act::Pick(vec![block.id()], true),
                None if tool == Tool::Chord => Act::Stamp(slot(at), scale.pitch(at.y)),
                None => Act::Write(slot(at), scale.pitch(at.y)),
            });
        }

        // A quick click can be over, and the pointer gone, within one frame.
        let pressed = |button, clicked: bool| {
            (response.contains_pointer() || clicked)
                && ui.input(|input| input.pointer.button_pressed(button))
        };
        if tool == Tool::Slice
            && pressed(egui::PointerButton::Primary, response.clicked())
            && let Some(at) = pointer
            && let Some(block) = hit(at)
        {
            act = Some(Act::Slice(block.id(), cut(at)));
        }
        if roll.drag.is_none()
            && pressed(egui::PointerButton::Secondary, response.secondary_clicked())
            && let Some(at) = pointer
        {
            roll.sweep = Some((at, Vec::new()));
        }
        if let (Some((last, gone)), Some(at)) = (&mut roll.sweep, pointer) {
            // A fast sweep skips pixels, so the way between two frames counts too.
            let way = at - *last;
            let steps = (way.length() / 4.0).ceil().clamp(1.0, 2000.0) as u32;
            for step in 0..=steps {
                let point = *last + way * (step as f32 / steps as f32);
                if notes.contains(point)
                    && let Some(block) = hit(point)
                    && !gone.contains(&block.id())
                {
                    gone.push(block.id());
                }
            }
            *last = at;
        }
        if ui.input(|input| input.key_pressed(Key::Escape)) {
            roll.sweep = None;
        } else if !ui.input(|input| input.pointer.secondary_down())
            && let Some((_, gone)) = roll.sweep.take()
            && !gone.is_empty()
        {
            act = Some(Act::Erase(gone));
        }
        let swept = |block: &Block| {
            let ids = roll.sweep.as_ref().map(|(_, ids)| ids);
            ids.is_some_and(|ids| ids.contains(&block.id()))
        };

        // Notes from the panel start at the grid line before the pointer.
        let dropping = pointer.filter(|at| notes.contains(*at)).map(slot);
        let dropping = dropping.zip(held);
        if let Some((start, _)) = &dropping
            && !ui.input(|input| input.pointer.primary_down())
        {
            act = Some(Act::Drop(*start));
        }

        #[cfg(test)]
        {
            roll.drawn = Some((scale, lane));
            roll.ruler_y = area.top() + HEADER / 2.0;
        }

        // Painting: rows, lines, notes, cursor, then the fixed edges over them.
        let painter = ui.painter_at(notes.intersect(ui.clip_rect()));
        painter.rect_filled(notes, 0, p.canvas);
        let visible = |pitch: i16| {
            let y = scale.y(pitch);
            y < notes.bottom() && y + row > notes.top()
        };
        let guide = project.song.scale;
        let hovered_pitch = hover.map(|at| scale.pitch(at.y));
        for pitch in (low..=high).filter(|pitch| visible(*pitch)) {
            let rect =
                Rect::from_x_y_ranges(notes.x_range(), scale.y(pitch)..=scale.y(pitch) + row);
            if black(pitch) {
                painter.rect_filled(rect, 0, p.panel);
            }
            if pitch.rem_euclid(12) == 0 || pitch.rem_euclid(12) == 5 {
                painter.hline(
                    rect.x_range(),
                    rect.bottom(),
                    Stroke::new(1.0_f32, p.subtle_divider),
                );
            }
            if !playable(tuning, pitch) {
                painter.rect_filled(rect, 0, p.disabled.gamma_multiply(0.28));
            } else if let Some(degree) = guide.and_then(|scale| scale.degree(Pitch(pitch))) {
                let strength = if degree == 0 { 0.34 } else { 0.18 };
                painter.rect_filled(rect, 0, p.accent.gamma_multiply(strength));
            }
        }
        let last_x = scale.x(end as f64);
        let from = scale.tick(notes.left()) as Tick;
        let first_bar = long
            .partition_point(|start| *start <= from)
            .saturating_sub(1);
        let bars = (first_bar..long.len().saturating_sub(1))
            .take_while(|bar| scale.x(long[*bar] as f64) < notes.right());
        // Bars past the end look like the last measure.
        let count = project.song.measures.len();
        let measure = |bar: usize| &project.song.measures[bar.min(count - 1)];
        let step = if grid == 0 { 120 } else { grid };
        for bar in bars.clone() {
            let beat = measure(bar).meter.beat_ticks().unwrap_or(480);
            let length = long[bar + 1] - long[bar];
            let tight = step as f32 / 480.0 * quarter < 7.0;
            for index in 0..=length / Tick::from(step) {
                let offset = index * Tick::from(step);
                if tight || offset >= length || offset.is_multiple_of(beat.into()) {
                    continue;
                }
                painter.vline(
                    scale.x((long[bar] + offset) as f64),
                    notes.y_range(),
                    Stroke::new(1.0_f32, p.subtle_divider.gamma_multiply(0.7)),
                );
            }
            for index in 0..length.div_ceil(beat.into()) {
                painter.vline(
                    scale.x((long[bar] + index * Tick::from(beat)) as f64),
                    notes.y_range(),
                    Stroke::new(1.0_f32, if index == 0 { p.outline } else { p.divider }),
                );
            }
        }
        if last_x < notes.right() {
            let after = Rect::from_min_max(pos2(last_x.max(notes.left()), notes.top()), notes.max);
            painter.rect_filled(after, 0, p.disabled.gamma_multiply(0.17));
            painter.vline(last_x, notes.y_range(), Stroke::new(2.0_f32, p.outline));
        }
        let shown_change = |block: &Block| {
            if !picked_now.contains(&block.id()) {
                return Change::default();
            }
            let mut change = change;
            // A note that starts in the song ends with it.
            if change.stretch != 0 && block.written.0 < end {
                change.stretch = change.stretch.min(end as i64 - block.written.1 as i64);
            }
            change
        };
        // A note counts when all of it is in the song.
        let outside = |block: &Block, change: Change| {
            let to = block.written.1 as i64 + change.ticks + change.stretch;
            to > end as i64 || (block.spare && change == Change::default())
        };
        let is_picked = |block: &Block| match &select {
            Some((_, ids)) => ids.contains(&block.id()),
            None => picked_now.contains(&block.id()),
        };
        let right = scale.tick(notes.right()) as Tick;
        for (start, to, pitch, _) in ghosts().take_while(|(start, ..)| *start <= right) {
            if *to > from && visible(*pitch) {
                let rect = Rect::from_min_max(
                    pos2(scale.x(*start as f64) + 0.5, scale.y(*pitch) + 1.5),
                    pos2(scale.x(*to as f64) - 0.5, scale.y(*pitch) + row - 1.5),
                );
                painter.rect(
                    rect,
                    3,
                    p.tertiary.gamma_multiply(0.22),
                    Stroke::new(1.0_f32, p.tertiary.gamma_multiply(0.5)),
                    StrokeKind::Inside,
                );
            }
        }
        for front in [false, true] {
            let shown = blocks.iter().filter(|block| !swept(block));
            for block in shown.filter(|block| is_picked(block) == front) {
                let mut moved = shown_change(block);
                if block.grace {
                    (moved.ticks, moved.stretch) = (0, 0);
                }
                let rect = scale.block(block, moved);
                if rect.intersects(notes) {
                    let refused = !playable(tuning, block.pitch.0 + moved.semitones);
                    let look = Look {
                        picked: front,
                        refused,
                        outside: outside(block, moved),
                    };
                    note(&painter, p, rect, block, moved, look);
                }
            }
        }
        if let Some(Drag::Paint { pitch, .. }) = roll.drag {
            for start in &row_starts {
                let mut to = start + Tick::from(ticks);
                if *start < end {
                    to = to.min(end);
                }
                let rect = Rect::from_min_max(
                    pos2(scale.x(*start as f64) + 0.5, scale.y(pitch) + 0.5),
                    pos2(scale.x(to as f64) - 0.5, scale.y(pitch) + row - 0.5),
                );
                let fill = if playable(tuning, pitch) {
                    p.accent
                } else {
                    p.error
                };
                painter.rect_filled(rect, 3, fill.gamma_multiply(0.7));
            }
        }
        // The chord that a click would write, with its frets.
        let stamping = hover.filter(|at| {
            tool == Tool::Chord && roll.drag.is_none() && roll.sweep.is_none() && hit(*at).is_none()
        });
        let mut refused = None;
        if let Some(at) = stamping {
            let (start, pitch) = (slot(at), scale.pitch(at.y));
            let mut to = start + Tick::from(ticks);
            if start < end {
                to = to.min(end);
            }
            let wanted = (
                generation,
                view,
                (start, to),
                pitch,
                roll.chord,
                roll.root_string,
            );
            if roll
                .preview
                .as_ref()
                .is_none_or(|(made, _)| *made != wanted)
            {
                let (root, kind, on) = (Pitch(pitch), roll.chord, roll.root_string);
                let found = edit::chord_shape(project, view, blocks, (start, to), root, kind, on);
                roll.preview = Some((wanted, found.map_err(|error| error.0)));
            }
            let cell = |pitch: i16| {
                Rect::from_min_max(
                    pos2(scale.x(start as f64) + 0.5, scale.y(pitch) + 0.5),
                    pos2(scale.x(to as f64) - 0.5, scale.y(pitch) + row - 0.5),
                )
            };
            match roll.preview.as_ref().map(|(_, found)| found) {
                Some(Ok(shape)) => {
                    for position in shape {
                        let Ok(pitch) = tuning.pitch_at(*position) else {
                            continue;
                        };
                        let rect = cell(pitch.0);
                        painter.rect(
                            rect,
                            3,
                            p.accent.gamma_multiply(0.45),
                            Stroke::new(1.0_f32, p.accent),
                            StrokeKind::Inside,
                        );
                        if rect.width() >= 13.0 {
                            let open = tuning.open_strings()[position.string as usize];
                            let label = if rect.width() >= 58.0 {
                                format!("{} on {open}", position.fret)
                            } else {
                                position.fret.to_string()
                            };
                            painter.with_clip_rect(rect.intersect(notes)).text(
                                rect.left_center() + vec2(5.0, 0.0),
                                Align2::LEFT_CENTER,
                                label,
                                FontId::new((row * 0.7).min(15.0), Type::Button.font().family),
                                p.text,
                            );
                        }
                    }
                }
                Some(Err(reason)) => {
                    painter.rect_filled(cell(pitch), 3, p.error.gamma_multiply(0.5));
                    refused = Some(reason.clone());
                }
                None => {}
            }
        }
        // The stretch they fill can be seen even if the rows are not in view.
        if let Some((start, (notes_held, run))) = &dropping {
            let count = if *run { notes_held.len() as Tick } else { 1 };
            let to = start + Tick::from(ticks) * count;
            let color = if *run && to > end {
                p.warning
            } else {
                p.accent
            };
            let band = notes.with_min_x(scale.x(*start as f64));
            let band = band.with_max_x(scale.x(to as f64).max(band.left() + 2.0));
            painter.rect_filled(band, 0, color.gamma_multiply(0.12));
            painter.vline(band.left(), notes.y_range(), Stroke::new(1.0_f32, color));
        }
        for (index, (start, position)) in dropping
            .iter()
            .flat_map(|(start, (notes, _))| notes.iter().map(move |note| (*start, note)))
            .enumerate()
        {
            let run = dropping.as_ref().is_some_and(|(_, (_, run))| *run);
            let start = start
                + if run {
                    Tick::from(ticks) * index as Tick
                } else {
                    0
                };
            let to = start + Tick::from(ticks);
            if let Ok(pitch) = tuning.pitch_at(*position) {
                let rect = Rect::from_min_max(
                    pos2(scale.x(start as f64) + 0.5, scale.y(pitch.0) + 0.5),
                    pos2(scale.x(to as f64) - 0.5, scale.y(pitch.0) + row - 0.5),
                );
                // A scale has to end with the song.
                let color = if run && to > end { p.warning } else { p.accent };
                let edge = Stroke::new(1.0_f32, color);
                let fill = color.gamma_multiply(0.45);
                painter.rect(rect, 3, fill, edge, StrokeKind::Inside);
            }
        }
        if roll.wheel.abs() >= WHEEL {
            let up = roll.wheel > 0.0;
            roll.wheel = 0.0;
            if let Some(at) = hover {
                act = Some(match hit(at) {
                    Some(block) if !roll.picked.contains(&block.id()) => {
                        Act::Hold(vec![block.id()], up)
                    }
                    None if tool == Tool::Chord => Act::Root(slot(at), scale.pitch(at.y), up),
                    _ => Act::Hold(roll.picked.clone(), up),
                });
            }
        }
        let slicing = hover
            .filter(|_| tool == Tool::Slice && roll.sweep.is_none())
            .and_then(|at| Some((at, hit(at)?)));
        if let Some((at, block)) = slicing {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            let tick = cut(at);
            if tick > block.written.0 && tick < block.written.1 {
                let rect = scale.block(block, Change::default());
                painter.vline(
                    scale.x(tick as f64),
                    rect.top() - 3.0..=rect.bottom() + 3.0,
                    Stroke::new(2.0_f32, p.text),
                );
            }
        }
        if let Some((area, _)) = &select {
            painter.rect(
                *area,
                2,
                p.accent.gamma_multiply(0.14),
                Stroke::new(1.0_f32, p.accent),
                StrokeKind::Inside,
            );
        }
        let cell = Rect::from_min_size(
            pos2(scale.x(cursor as f64), scale.y(cursor_pitch)),
            vec2((ticks as f32 / 480.0 * quarter).max(4.0), row),
        );
        painter.vline(
            cell.left(),
            notes.y_range(),
            Stroke::new(1.0_f32, p.accent.gamma_multiply(0.75)),
        );
        if picked_now.is_empty() && select.is_none() {
            painter.rect_stroke(cell, 3, Stroke::new(1.5_f32, p.accent), StrokeKind::Inside);
        }
        if let Some(tick) = head {
            painter.vline(
                scale.x(tick),
                notes.y_range(),
                Stroke::new(2.0_f32, p.playback),
            );
        }
        let picked: Vec<&Block> = blocks
            .iter()
            .filter(|block| roll.picked.contains(&block.id()))
            .collect();
        let anchor = picked
            .first()
            .map_or(cell, |block| scale.block(block, Change::default()));
        composer.viewport.edit_rect = Some(Rect::from_min_max(
            anchor.min.clamp(notes.min, notes.max),
            anchor.max.clamp(notes.min, notes.max),
        ));

        // The loudness bars.
        if lane_height > 0.0 {
            let painter = ui.painter_at(lane.intersect(ui.clip_rect()));
            painter.rect_filled(lane, 0, p.panel);
            painter.hline(
                lane.x_range(),
                lane.top() + 0.5,
                Stroke::new(1.0_f32, p.outline),
            );
            for bar in bars.clone() {
                painter.vline(
                    scale.x(long[bar] as f64),
                    lane.y_range(),
                    Stroke::new(1.0_f32, p.divider),
                );
            }
            for front in [false, true] {
                let shown = blocks.iter().filter(|block| !swept(block));
                for block in shown.filter(|block| is_picked(block) == front) {
                    let x = scale.x(block.start as f64 + shown_change(block).ticks as f64);
                    if x > lane.right() || x + 7.0 < lane.left() {
                        continue;
                    }
                    let level = (i16::from(block.velocity) + shown_change(block).loudness)
                        .clamp(1, 127) as f32;
                    let bar = Rect::from_min_max(
                        pos2(x + 1.0, level_y(level)),
                        pos2(x + 7.0, lane.bottom() - 3.0),
                    );
                    let ink = match (front, outside(block, shown_change(block))) {
                        (true, _) => p.accent,
                        (_, true) => p.disabled,
                        _ => p.tertiary,
                    };
                    painter.rect_filled(bar, 2, ink);
                }
            }
            let over = lane_response.hover_pos().and_then(bar_at);
            let dragged = match roll.drag {
                Some(Drag::Loudness { note }) => blocks.iter().find(|block| block.id() == note),
                _ => None,
            };
            if let Some(block) = dragged.or(over) {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
                let level = (i16::from(block.velocity) + dragged.map_or(0, |_| change.loudness))
                    .clamp(1, 127);
                let x = scale.x(block.start as f64) + 12.0;
                let galley =
                    painter.layout_no_wrap(level.to_string(), FontId::proportional(12.0), p.text);
                let rect =
                    Rect::from_min_size(pos2(x, lane.top() + 5.0), galley.size() + vec2(8.0, 4.0));
                painter.rect_filled(rect, 3, p.raised);
                painter.galley(rect.min + vec2(4.0, 2.0), galley, p.text);
            }
        }

        // Measure numbers, time signatures and tempo marks.
        let header = Rect::from_min_max(area.min, pos2(area.right(), notes.top()));
        let ruler = Rect::from_min_max(pos2(notes.left(), header.top()), header.max);
        let ruler_response = ui.interact(ruler, ui.id().with("roll_ruler"), Sense::click());
        crate::ui::design::no_sweep(&ruler_response);
        ruler_response.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Other,
                true,
                "Measures. Click to move the cursor.",
            )
        });
        ui.painter().rect_filled(
            Rect::from_min_max(area.min, pos2(area.right(), area.bottom())).intersect(header),
            0,
            p.panel,
        );
        let painter = ui.painter_at(ruler.intersect(ui.clip_rect()));
        let mut marks: Vec<(Rect, ScoreMark)> = Vec::new();
        let mut meter = first_bar.checked_sub(1).map(|bar| measure(bar).meter);
        for bar in bars {
            let x = scale.x(long[bar] as f64);
            painter.vline(x, ruler.y_range(), Stroke::new(1.0_f32, p.outline));
            let mut at = painter
                .text(
                    pos2(x + 6.0, ruler.center().y),
                    Align2::LEFT_CENTER,
                    bar + 1,
                    Type::Button.font(),
                    if bar < count { p.text } else { p.disabled },
                )
                .right()
                + 10.0;
            if bar >= count {
                continue;
            }
            let mut mark = |x: f32, text: String, mark: ScoreMark| {
                let rect = painter.text(
                    pos2(x, ruler.center().y),
                    Align2::LEFT_CENTER,
                    text,
                    FontId::proportional(12.0),
                    p.secondary,
                );
                marks.push((rect.expand2(vec2(4.0, 5.0)), mark));
                rect.right() + 10.0
            };
            let current = project.song.measures[bar].meter;
            if meter != Some(current) {
                let text = format!("{}/{}", current.beats, current.denominator);
                at = mark(at, text, ScoreMark::Meter(bar));
            }
            meter = Some(current);
            let tempos = project.song.tempos.iter();
            for tempo in tempos.filter(|t| (starts[bar]..starts[bar + 1]).contains(&t.tick)) {
                let text = format!("{} BPM", f64::from(tempo.milli_bpm) / 1000.0);
                let x = at.max(scale.x(tempo.tick as f64) + 6.0);
                at = mark(x, text, ScoreMark::Tempo(tempo.tick));
            }
        }
        if let Some(tick) = head {
            painter.vline(
                scale.x(tick),
                ruler.y_range(),
                Stroke::new(2.0_f32, p.playback),
            );
        }
        let over_mark = ruler_response
            .hover_pos()
            .and_then(|at| marks.iter().find(|(rect, _)| rect.contains(at)));
        if let Some((rect, _)) = over_mark {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            painter.rect_stroke(
                *rect,
                3,
                Stroke::new(1.0_f32, p.outline),
                StrokeKind::Inside,
            );
        }
        let past = |at: Pos2| scale.tick(at.x) >= end as f64;
        if over_mark.is_none() && ruler_response.hovered() {
            let mut target = ruler_response.clone();
            if let Some(at) = ruler_response.hover_pos() {
                target.rect = Rect::from_center_size(at, vec2(2.0, HEADER));
                target.interact_rect = target.rect;
            }
            tooltips::show(
                &target,
                if ruler_response.hover_pos().is_some_and(past) {
                    PAST
                } else {
                    "Click to move the cursor\nRight-click to delete a measure"
                },
            );
        }
        if ruler_response.secondary_clicked()
            && let Some(at) = ruler_response
                .interact_pointer_pos()
                .filter(|at| !past(*at))
        {
            let tick = scale.tick(at.x) as Tick;
            act = Some(Act::Menu(edit::place_at(&starts, tick).measure, at));
        }
        if ruler_response.clicked()
            && let Some(at) = ruler_response.interact_pointer_pos()
        {
            act = Some(match over_mark {
                Some((rect, mark)) => Act::Mark(*mark, *rect),
                None => {
                    let tick = (scale.tick(at.x) as Tick).min(end.saturating_sub(1));
                    let place = edit::place_at(&starts, tick);
                    let offset = place.offset - place.offset % grid.max(1);
                    Act::Cursor(Place::new(place.measure, offset))
                }
            });
        }

        // The keys.
        let keys = Rect::from_min_max(
            pos2(area.left(), notes.top()),
            pos2(notes.left(), notes.bottom()),
        );
        let key_response = ui.interact(keys, ui.id().with("roll_keys"), Sense::click());
        crate::ui::design::no_sweep(&key_response);
        key_response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Other, true, "Piano keys. Click one to hear it.")
        });
        let key_pitch = key_response
            .hover_pos()
            .map(|at| scale.pitch(at.y).clamp(low, high));
        let painter = ui.painter_at(keys.intersect(ui.clip_rect()));
        let marked = key_pitch.or(hovered_pitch).unwrap_or(cursor_pitch);
        piano(&painter, p, keys, scale, (low, high), marked, tuning);
        if let Some(pitch) = key_pitch {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            if key_response.clicked() {
                act = Some(Act::Hear(pitch));
            }
        }
        let side = Rect::from_min_max(
            pos2(area.left(), notes.bottom()),
            pos2(notes.left(), notes.bottom() + lane_height),
        );
        if lane_height > 0.0 {
            ui.painter().rect_filled(side, 0, p.panel);
            ui.painter().text(
                pos2(side.right() - 10.0, side.top() + 10.0),
                Align2::RIGHT_TOP,
                "Loudness",
                FontId::proportional(12.0),
                p.secondary,
            );
        }
        ui.painter().vline(
            notes.left(),
            area.top()..=notes.bottom() + lane_height,
            Stroke::new(1.0_f32, p.outline),
        );
        ui.painter()
            .hline(area.x_range(), notes.top(), Stroke::new(1.0_f32, p.outline));

        let summary = picked_summary(&picked, &starts, tuning).unwrap_or_else(|| {
            format!(
                "Cursor at measure {}, {}",
                composer.place.measure + 1,
                Pitch(cursor_pitch)
            )
        });
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Other, true, format!("Piano roll. {summary}"))
        });
        if panning {
            ui.ctx().set_cursor_icon(CursorIcon::AllScroll);
        } else if roll.drag.is_none()
            && roll.sweep.is_none()
            && slicing.is_none()
            && let Some(at) = hover
        {
            match refused.filter(|_| playable(tuning, scale.pitch(at.y))) {
                Some(reason) => {
                    let mut target = response.clone();
                    target.rect = Rect::from_center_size(at, vec2(2.0, row));
                    target.interact_rect = target.rect;
                    ui.ctx().set_cursor_icon(CursorIcon::NotAllowed);
                    tooltips::show(&target, reason);
                }
                None => hover_help(ui, &response, at, hit(at), scale, tuning),
            }
        } else if let Some(Drag::Size { .. }) = roll.drag {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        } else if let Some(Drag::Move { .. }) = roll.drag {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }

        // The grid, tool and note menus sit above the keys.
        let any = !roll.picked.is_empty();
        let corner = Rect::from_min_size(area.min, vec2(GRID, HEADER));
        let mut child = ui.new_child(UiBuilder::new().id_salt("roll_grid").max_rect(corner));
        let mut tidy = false;
        let mut chosen = grid;
        let button = grid_button(&mut child, grid, corner.size());
        toolbar::popup(&button, area, 220.0, "Grid", |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (ticks, name, _) in GRIDS {
                if design::list_row(ui, grid == ticks, name, "", name).clicked() {
                    chosen = ticks;
                    ui.close();
                }
            }
            if recorded && design::list_row(ui, grid == 0, "Off", "", "Off").clicked() {
                chosen = 0;
                ui.close();
            }
            ui.separator();
            if design::list_row(ui, false, "Move to grid", "Q", "Move to grid, Q").clicked() {
                tidy = true;
                ui.close();
            }
            ui.separator();
            let keep = &mut self.preferences.tablature.keep_length;
            let label = "Keep last note length";
            if design::checkbox(ui, keep, label).changed() && !*keep {
                roll.kept = None;
            }
        });
        roll.grid = chosen;
        let mut beside = |name: &str, index: f32| {
            let rect = Rect::from_min_size(
                pos2(corner.right() + index * TOOL, corner.top()),
                vec2(TOOL, HEADER),
            );
            ui.new_child(UiBuilder::new().id_salt(name).max_rect(rect))
        };
        let button = tool_button(&mut beside("roll_tool", 0.0), tool, roll.chord);
        toolbar::popup(&button, area, 290.0, "Tool", |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (option, name, use_for) in TOOLS {
                let label = format!("{name}, {use_for}");
                if design::list_row(ui, tool == option, name, use_for, &label).clicked() {
                    roll.tool = option;
                    // A chord still needs its type.
                    if option != Tool::Chord {
                        ui.close();
                    }
                }
            }
            if roll.tool == Tool::Chord {
                ui.separator();
                ui.label(Type::Secondary.text("Chord type"));
                for kinds in ChordKind::ALL.chunks(4) {
                    let kinds: Vec<_> = kinds.iter().map(|kind| (*kind, kind.name())).collect();
                    if design::choices(ui, &mut roll.chord, &kinds) {
                        ui.close();
                    }
                }
                ui.label(Type::Secondary.text("Root on string (Alt+wheel)"));
                let open = tuning.open_strings();
                let mut order: Vec<u32> = (0..open.len() as u32).collect();
                order.sort_by_key(|string| open[*string as usize]);
                let names = order
                    .iter()
                    .map(|string| (Some(*string), open[*string as usize].to_string()));
                let names: Vec<_> = std::iter::once((None, "Auto".to_owned()))
                    .chain(names)
                    .collect();
                for names in names.chunks(names.len().div_ceil(names.len().div_ceil(8))) {
                    let names: Vec<_> = names.iter().map(|(at, name)| (*at, &**name)).collect();
                    if design::choices(ui, &mut roll.root_string, &names) {
                        ui.close();
                    }
                }
            }
        });
        let button = notes_button(&mut beside("roll_notes", 1.0));
        let mut command = None;
        toolbar::popup(&button, area, 250.0, "Selected notes", |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add_enabled_ui(any, |ui| {
                for (name, key, action) in [
                    ("Duplicate", "Ctrl+B", Command::Duplicate),
                    ("Glue", "", Command::Glue),
                    ("Quick legato", "", Command::Connect),
                ] {
                    let label = format!("{name} {key}");
                    if design::list_row(ui, false, name, key, label.trim()).clicked() {
                        command = Some(action);
                        ui.close();
                    }
                }
            });
            if !any {
                ui.label(Type::Secondary.text("Select some notes first."));
            }
        });
        let button = view_button(&mut beside("roll_view", 2.0));
        let mut wanted = guide;
        toolbar::popup(&button, area, 290.0, "View", |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let shown = &mut self.preferences.tablature.ghosts;
            design::switch_row(ui, shown, "Notes of other parts", "");
            if *shown {
                let mut parts = other_parts(project, view).peekable();
                if parts.peek().is_none() {
                    ui.label(Type::Secondary.text("This song has no other parts with pitches."));
                }
                ui.indent("ghost_parts", |ui| {
                    for part in parts {
                        let mut seen = !roll.unseen.contains(&part.id);
                        ui.push_id(part.id, |ui| {
                            if design::switch_row(ui, &mut seen, &part.name, "").changed() {
                                if seen {
                                    roll.unseen.remove(&part.id);
                                } else {
                                    roll.unseen.insert(part.id);
                                }
                            }
                        });
                    }
                });
            }
            ui.separator();
            ui.label(Type::Secondary.text("Key and scale"));
            let mut root = guide.map(|scale| scale.root);
            let roots: Vec<_> = (0..12).zip(music::Scale::ROOTS).collect();
            for half in roots.chunks(6) {
                let half: Vec<_> = half.iter().map(|(at, name)| (Some(*at), *name)).collect();
                if design::choices(ui, &mut root, &half)
                    && let Some(root) = root
                {
                    let kind = guide.map_or(ScaleKind::Major, |scale| scale.kind);
                    wanted = Some(music::Scale { root, kind });
                }
            }
            ui.add_space(2.0);
            if design::list_row(ui, guide.is_none(), "Off", "", "Scale off").clicked() {
                wanted = None;
            }
            for kind in ScaleKind::ALL {
                let selected = guide.is_some_and(|scale| scale.kind == kind);
                if design::list_row(ui, selected, kind.name(), "", kind.name()).clicked() {
                    let root = guide.map_or(0, |scale| scale.root);
                    wanted = Some(music::Scale { root, kind });
                }
            }
        });
        let near = composer.place;
        let wanted = Some(wanted).filter(|wanted| *wanted != guide);
        let ctx = ui.ctx().clone();
        if response.clicked() || response.drag_started() || lane_response.drag_started() {
            // Typing continues on the notes after a click.
            ctx.memory_mut(|memory| {
                if let Some(id) = memory.focused() {
                    memory.surrender_focus(id);
                }
            });
            self.session.composer.close_lists();
        }
        if tidy {
            self.tidy_notes(&ctx);
        }
        if let Some(scale) = wanted {
            self.edit(&ctx, |history, project, _, _| {
                history.set_scale(project, near, scale)
            });
        }
        if let Some(pitch) = hear {
            self.hear_pitch(Pitch(pitch));
        }
        if let Some(act) = act {
            self.roll_act(&ctx, view, act);
        }
        if let Some(command) = command {
            self.composer_command(&ctx, command);
        }
    }

    fn roll_act(&mut self, ctx: &egui::Context, view: View, act: Act) {
        match act {
            Act::Pick(ids, hear) => {
                let empty = ids.is_empty();
                self.pick_notes(view, ids);
                self.session.composer.reveal = false;
                if hear && !empty {
                    self.hear_selected();
                }
            }
            Act::Write(tick, pitch) => {
                self.write_pitch(ctx, view, tick, pitch, None);
                self.session.composer.reveal = false;
            }
            Act::Change(ids, change, sized) => {
                self.session.composer.roll.picked = ids;
                if change.loudness != 0 {
                    self.change_loudness(ctx, change.loudness);
                } else if change.stretch != 0 {
                    let least = self.session.composer.roll.grid;
                    self.change_notes(ctx, view, |history, project, view, ids| {
                        history.stretch_notes(project, view, ids, change.stretch, least)
                    });
                    self.keep_length(sized);
                } else if change.ticks != 0 || change.semitones != 0 {
                    // The new pitch was already heard on the way.
                    self.change_notes(ctx, view, |history, project, view, ids| {
                        history.shift_notes(project, view, ids, change.ticks, change.semitones)
                    });
                }
                self.session.composer.reveal = false;
            }
            Act::Mark(mark, rect) => {
                self.session.composer.close_lists();
                self.open_mark(mark, Some(rect));
            }
            Act::Cursor(place) => {
                self.move_cursor(place, false);
                self.session.composer.reveal = false;
            }
            Act::Menu(measure, at) => self.session.composer.open_bar_menu(measure, at),
            Act::Paint(starts, ticks, pitch) => {
                let painted = self.edit(ctx, |history, project, view, _| {
                    history.paint(project, view, &starts, ticks, Pitch(pitch))
                });
                if let Some(ids) = painted.filter(|ids| !ids.is_empty()) {
                    self.pick_notes(view, ids);
                }
                self.session.composer.reveal = false;
            }
            Act::Drop(tick) => {
                self.drop_held(ctx, view, Some(tick));
                self.session.composer.reveal = false;
            }
            Act::Stamp(tick, pitch) => {
                self.stamp_chord(ctx, view, tick, pitch);
                self.session.composer.reveal = false;
            }
            Act::Root(tick, pitch, up) => self.move_root(ctx, view, tick, pitch, up),
            Act::Hold(ids, up) => {
                if self.session.composer.roll.picked != ids {
                    self.pick_notes(view, ids);
                }
                self.hold_elsewhere(ctx, view, up);
                self.session.composer.reveal = false;
            }
            Act::Slice(id, tick) => {
                self.reshape(ctx, view, |history, project| {
                    history.slice(project, view, id, tick)
                });
            }
            Act::Erase(ids) => {
                self.edit(ctx, |history, project, view, _| {
                    history.delete_notes(project, view, &ids)
                });
                let picked = &mut self.session.composer.roll.picked;
                picked.retain(|id| !ids.contains(id));
                self.session.composer.close_lists();
                self.session.composer.reveal = false;
            }
            Act::Hear(pitch) => self.hear_pitch(Pitch(pitch)),
        }
        ctx.request_repaint();
    }

    /// New notes get the length of a note that was just resized, if the user wants that.
    fn keep_length(&mut self, sized: Option<Uuid>) {
        if !self.preferences.tablature.keep_length {
            return;
        }
        let composer = &mut self.session.composer;
        let blocks = composer.roll.all().iter();
        let ticks = blocks
            .filter(|block| Some(block.id()) == sized)
            .map(|block| (block.written.1 - block.written.0) as u32)
            .next();
        if let Some(ticks) = ticks {
            composer.roll.kept = Some(ticks);
            // The toolbar shows it too, if it has a button for it.
            if let Some(length) = length_of(ticks) {
                composer.length = length;
            }
        }
    }

    /// Runs an edit on the selected notes and keeps them selected.
    fn change_notes(
        &mut self,
        ctx: &egui::Context,
        view: View,
        change: impl FnOnce(
            &mut edit::History<super::Places>,
            &mut fretforge::project::Project,
            View,
            &[Uuid],
        ) -> Result<(), edit::EditError>,
    ) -> bool {
        let ids = self.session.composer.roll.picked.clone();
        let changed = self
            .edit(ctx, |history, project, view, _| {
                change(history, project, view, &ids)
            })
            .is_some();
        if changed {
            self.pick_notes(view, ids);
        }
        changed
    }

    /// Runs an edit that makes other notes out of some, and selects the result.
    fn reshape(
        &mut self,
        ctx: &egui::Context,
        view: View,
        change: impl FnOnce(
            &mut edit::History<super::Places>,
            &mut fretforge::project::Project,
        ) -> Result<Vec<Uuid>, edit::EditError>,
    ) {
        let ids = self.edit(ctx, |history, project, _, _| change(history, project));
        if let Some(ids) = ids {
            self.pick_notes(view, ids);
        }
        self.session.composer.reveal = false;
    }

    fn shift_notes(&mut self, ctx: &egui::Context, view: View, ticks: i64, semitones: i16) {
        let moved = self.change_notes(ctx, view, |history, project, view, ids| {
            history.shift_notes(project, view, ids, ticks, semitones)
        });
        if moved && semitones != 0 {
            self.hear_selected();
        }
    }

    fn change_loudness(&mut self, ctx: &egui::Context, change: i16) {
        let roll = &self.session.composer.roll;
        let levels: Vec<_> = roll
            .blocks
            .iter()
            .flat_map(|(_, _, blocks)| blocks)
            .filter(|block| roll.picked.contains(&block.id()))
            .map(|block| {
                let level = (i16::from(block.velocity) + change).clamp(1, 127);
                (block.id(), level as u8)
            })
            .collect();
        self.edit(ctx, |history, project, view, _| {
            history.loudness(project, view, &levels)
        });
    }

    fn tidy_notes(&mut self, ctx: &egui::Context) {
        let Some(view) = self.view() else {
            return;
        };
        let grid = self.session.composer.roll.grid;
        if grid == 0 {
            self.say(ctx, "Choose a grid first.");
            return;
        }
        self.change_notes(ctx, view, |history, project, view, ids| {
            history.tidy_notes(project, view, ids, grid)
        });
    }

    /// Writes a note with the toolbar's length, on a given string or the best free one.
    pub(super) fn write_pitch(
        &mut self,
        ctx: &egui::Context,
        view: View,
        tick: Tick,
        pitch: i16,
        position: Option<Fingering>,
    ) -> bool {
        self.refresh_blocks(view);
        let composer = &self.session.composer;
        let same = composer
            .roll
            .blocks
            .iter()
            .flat_map(|(_, _, blocks)| blocks)
            .find(|block| block.pitch.0 == pitch && (block.start..block.end).contains(&tick))
            .map(Block::id);
        if let Some(id) = same.filter(|_| position.is_none()) {
            self.pick_notes(view, vec![id]);
            return true;
        }
        let ticks = composer.roll.kept.unwrap_or(composer.length.ticks());
        let written = self.edit(ctx, |history, project, view, _| {
            history.draw(project, view, tick, ticks, Pitch(pitch), position)
        });
        if let Some(id) = written {
            self.pick_notes(view, vec![id]);
            self.hear_selected();
        }
        written.is_some()
    }

    /// Writes a chord of the chosen type and selects its notes.
    fn stamp_chord(&mut self, ctx: &egui::Context, view: View, tick: Tick, root: i16) {
        let composer = &self.session.composer;
        let (kind, on) = (composer.roll.chord, composer.roll.root_string);
        let ticks = composer.roll.kept.unwrap_or(composer.length.ticks());
        let written = self.edit(ctx, |history, project, view, _| {
            history.stamp(project, view, tick, ticks, (Pitch(root), on), kind)
        });
        if let Some(ids) = written {
            self.pick_notes(view, ids);
            let roll = &self.session.composer.roll;
            let notes = roll.all().iter();
            let pitches: Vec<_> = notes
                .filter(|block| roll.picked.contains(&block.id()))
                .map(|block| block.pitch)
                .collect();
            self.hear_pitches(&pitches);
        }
    }

    /// Starts the next chord on another string.
    fn move_root(&mut self, ctx: &egui::Context, view: View, tick: Tick, root: i16, up: bool) {
        let Some(project) = self.session.document.as_ref().map(|doc| &doc.project) else {
            return;
        };
        let composer = &self.session.composer;
        let roll = &composer.roll;
        let ticks = roll.kept.unwrap_or(composer.length.ticks());
        let end = edit::starts(&project.song).last().copied().unwrap_or(0);
        let mut to = tick + Tick::from(ticks);
        if tick < end {
            to = to.min(end);
        }
        let (span, root, kind) = ((tick, to), Pitch(root), roll.chord);
        let blocks = roll.all();
        let now = edit::chord_shape(project, view, blocks, span, root, kind, roll.root_string);
        let strings = edit::chord_strings(project, view, blocks, span, root, kind);
        let (now, strings) = match (now, strings) {
            (Ok(now), Ok(strings)) => (now, strings),
            (Err(error), _) | (_, Err(error)) => {
                self.say(ctx, error.0);
                return;
            }
        };
        let at = strings
            .iter()
            .position(|string| Some(*string) == now.first().map(|at| at.string));
        let next = at.and_then(|at| {
            if up {
                at.checked_add(1)
            } else {
                at.checked_sub(1)
            }
        });
        match next.and_then(|next| strings.get(next)) {
            Some(string) => self.session.composer.roll.root_string = Some(*string),
            None => {
                let side = if up { "higher" } else { "lower" };
                self.say(
                    ctx,
                    format!("No {side} string can hold this chord from {root}."),
                );
            }
        }
        ctx.request_repaint();
    }

    /// Plays the selected notes at the same pitches elsewhere on the neck.
    fn hold_elsewhere(&mut self, ctx: &egui::Context, view: View, up: bool) {
        if self.session.composer.roll.picked.len() == 1
            && self.session.composer.roll.spare().is_none()
        {
            self.move_note(ctx, view, up);
            self.refresh_blocks(view);
        } else if self.need_notes(ctx) {
            let moved = self.change_notes(ctx, view, |history, project, view, ids| {
                history.move_shape(project, view, ids, up)
            });
            if !moved {
                return;
            }
        }
        // The next chord starts on the same string as the one that was just moved.
        let roll = &mut self.session.composer.roll;
        if roll.tool == Tool::Chord && roll.picked.len() > 1 {
            let notes = roll.blocks.iter().flat_map(|(_, _, blocks)| blocks);
            let root = notes
                .filter(|block| roll.picked.contains(&block.id()))
                .min_by_key(|block| (block.start, block.pitch));
            roll.root_string = root.and_then(|block| block.position).map(|at| at.string);
        }
    }

    /// Writes the fret that was chosen on the fretboard or in the list of positions.
    pub(super) fn write_roll_fret(&mut self, ctx: &egui::Context, position: Fingering) -> bool {
        let Some(view) = self.view() else {
            return false;
        };
        let Some((pitch, tick, same)) = self.session.document.as_ref().and_then(|document| {
            let project = &document.project;
            let composer = &self.session.composer;
            let pitch = view.tuning(project).ok()?.pitch_at(position).ok()?;
            let starts = edit::starts(&project.song);
            let place = composer.place;
            if let Some(block) = composer.roll.spare() {
                let same = block
                    .position
                    .is_some_and(|at| at.string == position.string);
                return Some((pitch, block.start, same.then_some(block.pitch)));
            }
            let tick = starts.get(place.measure as usize)? + Tick::from(place.offset);
            let same = composer.selected(project, view).filter(|note| {
                view.fingering(project, note)
                    .is_some_and(|current| current.string == position.string)
            });
            Some((pitch, tick, same.map(|note| note.pitch)))
        }) else {
            return false;
        };
        self.session.composer.close_lists();
        // Another fret on the string of the selected note changes that note.
        if let Some(old) = same {
            self.shift_notes(ctx, view, 0, pitch.0 - old.0);
            return true;
        }
        self.write_pitch(ctx, view, tick, pitch.0, Some(position))
    }

    /// Commands that work differently on the roll. Returns whether it was one.
    pub(super) fn roll_command(
        &mut self,
        ctx: &egui::Context,
        view: View,
        command: Command,
    ) -> bool {
        let picked = self.session.composer.roll.picked.clone();
        match command {
            Command::Undo | Command::Redo => {
                let undo = command == Command::Undo;
                let applied = self
                    .edit(ctx, |history, project, _, places| {
                        if undo {
                            history.undo(project, places)
                        } else {
                            history.redo(project, places)
                        }
                    })
                    .flatten();
                if let Some(applied) = applied {
                    self.move_cursor(applied.place, false);
                    self.session.composer.roll.picked = picked;
                    self.refresh_blocks(view);
                }
            }
            Command::Length(length) => self.roll_length(ctx, view, length),
            Command::Dotted | Command::Triplet => {
                let mut length = self.shown_length();
                if command == Command::Dotted {
                    length.dotted = !length.dotted;
                    length.triplet = false;
                } else {
                    length.triplet = !length.triplet;
                    length.dotted = false;
                }
                self.roll_length(ctx, view, length);
            }
            Command::Respell => self.say(ctx, "Go back to the score to switch a sharp or flat."),
            Command::Tie => self.say(ctx, "Drag the end of a note to make it longer."),
            Command::Delete | Command::Rest => {
                if !picked.is_empty() {
                    self.edit(ctx, |history, project, view, _| {
                        history.delete_notes(project, view, &picked)
                    });
                    self.session.composer.roll.picked.clear();
                }
            }
            Command::Copy | Command::Cut => {
                let clip = self.edit(ctx, |history, project, view, _| {
                    let clip = NoteClip::copy(project, view, &picked)?;
                    if command == Command::Cut {
                        history.delete_notes(project, view, &picked)?;
                    }
                    Ok(clip)
                });
                if let Some(clip) = clip {
                    self.composer.clip = None;
                    self.composer.notes = Some(clip);
                    ctx.copy_text("FretForge notes".into());
                    if command == Command::Cut {
                        self.session.composer.roll.picked.clear();
                    }
                }
            }
            Command::Paste => self.paste_notes(ctx, view),
            Command::Duplicate => {
                let grid = Tick::from(self.session.composer.roll.grid.max(1));
                self.reshape(ctx, view, |history, project| {
                    let clip = NoteClip::copy(project, view, &picked)?;
                    let after = clip.start + clip.length.div_ceil(grid) * grid;
                    history.duplicate(project, view, after, &clip)
                });
                // Follow the copy, unless it lies past the end, where the cursor can't go.
                let roll = &self.session.composer.roll;
                let first = roll
                    .all()
                    .iter()
                    .find(|block| roll.picked.contains(&block.id()));
                self.session.composer.reveal = first.is_some_and(|block| !block.spare);
            }
            Command::Glue => self.reshape(ctx, view, |history, project| {
                history.glue(project, view, &picked)
            }),
            Command::Connect => {
                self.change_notes(ctx, view, |history, project, view, ids| {
                    history.connect(project, view, ids)
                });
                self.session.composer.reveal = false;
            }
            _ => return false,
        }
        true
    }

    /// Adds copied notes at the cursor and selects them.
    pub(super) fn paste_notes(&mut self, ctx: &egui::Context, view: View) {
        let Some(clip) = self.composer.notes.clone() else {
            self.say(ctx, "Copy or cut some notes first.");
            return;
        };
        let Some(starts) = self
            .session
            .document
            .as_ref()
            .map(|document| edit::starts(&document.project.song))
        else {
            return;
        };
        let place = self.session.composer.range().0;
        let at = starts[place.measure as usize] + Tick::from(place.offset);
        let new = self.edit(ctx, |history, project, view, _| {
            history.paste_notes(project, view, at, &clip)
        });
        if let Some(new) = new {
            let after = (at + clip.length).min(starts.last().unwrap_or(&1) - 1);
            // The cursor goes behind the copy, so pasting again continues there.
            if self.session.composer.roll.on {
                self.pick_notes(view, new.clone());
            }
            self.move_cursor(edit::place_at(&starts, after), false);
            if self.session.composer.roll.on {
                self.session.composer.roll.picked = new;
            }
        }
    }

    fn roll_length(&mut self, ctx: &egui::Context, view: View, length: Length) {
        let fits = self.session.composer.roll.picked.is_empty()
            || self.change_notes(ctx, view, |history, project, view, ids| {
                history.size_notes(project, view, ids, length.ticks())
            });
        if fits {
            self.session.composer.length = length;
            self.session.composer.roll.kept = None;
        }
    }

    /// The length of the selected note, or the one for new notes.
    pub(super) fn shown_length(&self) -> Length {
        self.session.composer.roll_length()
    }

    /// Keys that work differently on the roll.
    pub(super) fn roll_input(&mut self, ctx: &egui::Context, view: View, input: Input) -> bool {
        let Some(starts) = self
            .session
            .document
            .as_ref()
            .map(|document| edit::starts(&document.project.song))
        else {
            return false;
        };
        self.refresh_blocks(view);
        let composer = &mut self.session.composer;
        let step = if composer.roll.grid == 0 {
            30
        } else {
            composer.roll.grid
        };
        let place = composer.place;
        let tick = starts[place.measure as usize] + Tick::from(place.offset);
        match input {
            Input::Row(change) => {
                let pitch = (composer.roll.pitch.unwrap_or(60) - change as i16).clamp(0, 127);
                composer.roll.pitch = Some(pitch);
                self.touch_cursor(view, tick, pitch);
            }
            Input::Beat { forward, extend } => {
                let end = *starts.last().unwrap_or(&1);
                let line = Tick::from(place.offset - place.offset % step);
                let start = starts[place.measure as usize];
                let next = if forward {
                    // The last step of a measure can be shorter than the grid.
                    (start + line + Tick::from(step)).min(starts[place.measure as usize + 1])
                } else if Tick::from(place.offset) > line {
                    start + line
                } else if line > 0 {
                    start + line - Tick::from(step)
                } else if let Some(measure) = place.measure.checked_sub(1) {
                    let length = start - starts[measure as usize];
                    start - 1 - (length - 1) % Tick::from(step)
                } else {
                    0
                };
                let next = if next >= end { tick } else { next };
                let pitch = composer.roll.pitch.unwrap_or(60);
                self.move_cursor(edit::place_at(&starts, next), extend);
                if extend {
                    let (from, to) = self.session.composer.range();
                    let roll = &mut self.session.composer.roll;
                    let place = |block: &Block| edit::place_at(&starts, block.start);
                    roll.picked = roll
                        .blocks
                        .iter()
                        .flat_map(|(_, _, blocks)| blocks)
                        .filter(|block| (from..=to).contains(&place(block)))
                        .map(Block::id)
                        .collect();
                } else {
                    self.touch_cursor(view, next, pitch);
                }
            }
            Input::Pitch(semitones) => {
                if self.need_notes(ctx) {
                    self.shift_notes(ctx, view, 0, semitones);
                }
            }
            Input::Step { forward } => {
                if self.need_notes(ctx) {
                    let step = i64::from(step);
                    self.shift_notes(ctx, view, if forward { step } else { -step }, 0);
                }
            }
            Input::Shift { up } => {
                if composer.roll.picked.is_empty() && composer.roll.tool == Tool::Chord {
                    let pitch = composer.roll.pitch.unwrap_or(60);
                    let old = composer.roll.root_string;
                    self.move_root(ctx, view, tick, pitch, up);
                    let new = self.session.composer.roll.root_string;
                    if let Some(string) = new.filter(|_| new != old) {
                        let name = self.tuning(view).map(|tuning| string_name(&tuning, string));
                        self.say(
                            ctx,
                            format!("Chords start on the {}.", name.unwrap_or_default()),
                        );
                    }
                } else {
                    self.hold_elsewhere(ctx, view, up);
                }
            }
            Input::Write => {
                let pitch = composer.roll.pitch.unwrap_or(60);
                if composer.roll.tool == Tool::Chord {
                    self.stamp_chord(ctx, view, tick, pitch);
                    return true;
                }
                self.write_pitch(ctx, view, tick, pitch, None);
            }
            Input::Tidy => self.tidy_notes(ctx),
            Input::Escape if composer.roll.drag.is_some() || composer.roll.sweep.is_some() => {}
            Input::Escape => {
                composer.roll.picked.clear();
                return false;
            }
            Input::Longer | Input::Shorter => {
                let length = self.shown_length();
                let length = if input == Input::Longer {
                    length.longer()
                } else {
                    length.shorter()
                };
                self.roll_length(ctx, view, length);
            }
            // Frets are typed on the tablature.
            Input::Digit(_) => {}
            _ => return false,
        }
        true
    }

    fn need_notes(&mut self, ctx: &egui::Context) -> bool {
        let any = !self.session.composer.roll.picked.is_empty();
        if !any {
            self.say(ctx, "Select a note first.");
        }
        any
    }

    /// Moves the cursor to a pitch and selects the note there, if any.
    fn touch_cursor(&mut self, view: View, tick: Tick, pitch: i16) {
        let Some(project) = self.session.document.as_ref().map(|doc| &doc.project) else {
            return;
        };
        let composer = &mut self.session.composer;
        let found = composer
            .roll
            .blocks
            .iter()
            .flat_map(|(_, _, blocks)| blocks)
            .find(|block| block.pitch.0 == pitch && (block.start..block.end).contains(&tick));
        composer.anchor = None;
        composer.roll.pitch = Some(pitch);
        composer.reveal = true;
        composer.roll.picked = found.map(Block::id).into_iter().collect();
        if let Some(position) = found.and_then(|block| block.position) {
            composer.string = position.string;
        } else if let Ok(tuning) = view.tuning(project) {
            composer.string = closest_row(tuning, pitch);
        }
        composer.close_lists();
    }
}

impl super::Composer {
    /// The length of the selected note on the roll, or the one for new notes.
    pub(super) fn roll_length(&self) -> Length {
        let [id] = self.roll.picked.as_slice() else {
            return self.length;
        };
        self.roll
            .blocks
            .iter()
            .flat_map(|(_, _, blocks)| blocks)
            .find(|block| block.id() == *id)
            .and_then(|block| length_of((block.written.1 - block.written.0) as u32))
            .unwrap_or(self.length)
    }
}

/// The single note value of a length, if there is one.
fn length_of(ticks: u32) -> Option<Length> {
    Length::from_ticks(ticks).or_else(|| {
        (0..=Length::SHORTEST)
            .map(|value| Length {
                value,
                dotted: false,
                triplet: true,
            })
            .find(|length| length.ticks() == ticks)
    })
}

const PAST: &str = "Past the end of the song\nNotes here stay silent until measures are added.";

enum Act {
    /// Selects notes, and plays a single one that was clicked.
    Pick(Vec<Uuid>, bool),
    Write(Tick, i16),
    /// Changes notes. A resized note is named, because new notes can get its length.
    Change(Vec<Uuid>, Change, Option<Uuid>),
    /// The right button passed over these.
    Erase(Vec<Uuid>),
    /// Writes a row of notes: starts, length and pitch.
    Paint(Vec<Tick>, u32, i16),
    /// Cuts a note in two.
    Slice(Uuid, Tick),
    /// Writes a chord on a root note.
    Stamp(Tick, i16),
    /// Moves the root of the next chord to another string. True means a higher one.
    Root(Tick, i16, bool),
    /// Holds notes elsewhere on the neck.
    Hold(Vec<Uuid>, bool),
    Mark(ScoreMark, Rect),
    Cursor(Place),
    /// Something from the panel was let go here.
    Drop(Tick),
    /// Right-click on a measure.
    Menu(u32, Pos2),
    Hear(i16),
}

fn picked_summary(picked: &[&Block], starts: &[Tick], tuning: &Tuning) -> Option<String> {
    match picked {
        [] => None,
        [block] => {
            let place = if block.spare {
                "past the end of the song".to_owned()
            } else {
                format!(
                    "measure {}",
                    edit::place_at(starts, block.start).measure + 1
                )
            };
            let position = block.position.map_or_else(
                || "no position".to_owned(),
                |at| format!("{}, fret {}", string_name(tuning, at.string), at.fret),
            );
            Some(format!(
                "Selected {}, {place}, {position}, loudness {}",
                block.pitch, block.velocity
            ))
        }
        _ => Some(format!("{} notes selected", picked.len())),
    }
}

fn hover_help(
    ui: &Ui,
    response: &Response,
    at: Pos2,
    over: Option<&Block>,
    scale: Scale,
    tuning: &Tuning,
) {
    let mut target = response.clone();
    let text = if let Some(block) = over {
        let rect = scale.block(block, Change::default());
        ui.ctx()
            .set_cursor_icon(if at.x > rect.right() - edge_of(rect) {
                CursorIcon::ResizeHorizontal
            } else {
                CursorIcon::Grab
            });
        target.rect = rect;
        let text = block.position.map_or_else(
            || format!("{}\nNo position yet", block.pitch),
            |position| {
                format!(
                    "{}, {}, fret {}",
                    block.pitch,
                    string_name(tuning, position.string),
                    position.fret
                )
            },
        );
        if block.spare {
            format!("{text}\n{PAST}\nRight-click to delete")
        } else {
            format!("{text}\nRight-click to delete")
        }
    } else {
        let pitch = scale.pitch(at.y);
        if playable(tuning, pitch) {
            return;
        }
        ui.ctx().set_cursor_icon(CursorIcon::NotAllowed);
        target.rect = Rect::from_center_size(at, vec2(2.0, scale.row));
        format!("{} can't be played on this instrument.", Pitch(pitch))
    };
    target.interact_rect = target.rect;
    tooltips::show(&target, text);
}

struct Look {
    picked: bool,
    refused: bool,
    /// Past the end of the song.
    outside: bool,
}

fn note(painter: &Painter, p: Palette, rect: Rect, block: &Block, change: Change, look: Look) {
    let (fill, ink) = match look {
        Look { refused: true, .. } => (p.error, p.canvas),
        Look { outside: true, .. } => (p.tertiary, p.canvas),
        Look { picked: true, .. } => (p.accent, p.canvas),
        _ => (p.primary, p.on_primary),
    };
    let edge = if look.picked {
        Stroke::new(2.0_f32, p.text)
    } else {
        Stroke::new(1.0_f32, p.canvas)
    };
    painter.rect(rect, CornerRadius::same(3), fill, edge, StrokeKind::Inside);
    if rect.width() < 13.0 {
        return;
    }
    // While the pitch changes, its name says more than the old fret.
    let text = if change.semitones != 0 {
        Pitch(block.pitch.0 + change.semitones).to_string()
    } else {
        block
            .position
            .map_or_else(|| "?".into(), |position| position.fret.to_string())
    };
    let font = FontId::new((rect.height() * 0.74).min(15.0), Type::Button.font().family);
    painter
        .with_clip_rect(rect.intersect(painter.clip_rect()))
        .text(
            rect.left_center() + vec2(5.0, 0.0),
            Align2::LEFT_CENTER,
            text,
            font,
            ink,
        );
}

fn piano(
    painter: &Painter,
    p: Palette,
    keys: Rect,
    scale: Scale,
    (low, high): (i16, i16),
    marked: i16,
    tuning: &Tuning,
) {
    const WHITE: Color32 = Color32::from_rgb(232, 232, 236);
    const BLACK: Color32 = Color32::from_rgb(36, 36, 42);
    painter.rect_filled(keys, 0, WHITE);
    for pitch in low..=high {
        let top = scale.y(pitch);
        if top > keys.bottom() || top + scale.row < keys.top() {
            continue;
        }
        let full = Rect::from_x_y_ranges(keys.x_range(), top..=top + scale.row);
        let line = Stroke::new(1.0_f32, Color32::from_rgb(150, 150, 158));
        if black(pitch) {
            painter.hline(keys.x_range(), full.center().y, line);
            let key = Rect::from_min_max(full.min, pos2(keys.left() + 50.0, full.bottom()));
            painter.rect_filled(key, 2, BLACK);
        } else if matches!(pitch.rem_euclid(12), 0 | 5) {
            painter.hline(keys.x_range(), full.bottom(), line);
        }
        if pitch == marked {
            painter.rect_stroke(
                full.shrink(0.5),
                2,
                Stroke::new(2.0_f32, p.primary),
                StrokeKind::Inside,
            );
        }
        if pitch.rem_euclid(12) == 0 || pitch == marked {
            let ink = if black(pitch) {
                Color32::WHITE
            } else {
                Color32::from_rgb(40, 40, 46)
            };
            let at = if black(pitch) {
                pos2(keys.left() + 44.0, full.center().y)
            } else {
                pos2(keys.right() - 6.0, full.center().y)
            };
            painter.text(
                at,
                Align2::RIGHT_CENTER,
                Pitch(pitch),
                FontId::proportional(11.0),
                ink,
            );
        }
        if !playable(tuning, pitch) {
            painter.rect_filled(full, 0, Color32::from_black_alpha(90));
        }
    }
}

/// The button of the tool menu, with a picture of the current tool.
fn tool_button(ui: &mut Ui, tool: Tool, chord: ChordKind) -> Response {
    let name = TOOLS
        .iter()
        .find(|(option, ..)| *option == tool)
        .map_or("", |(_, name, _)| *name);
    let painter = ui.painter().clone();
    let button = design::chrome(
        ui,
        &format!("Tool {name}"),
        vec2(TOOL, HEADER),
        None,
        Chrome::Icon,
        |response, ink| {
            let center = response.rect.center();
            let part = |x: f32, y: f32, width: f32| {
                let rect = Rect::from_min_size(center + vec2(x, y), vec2(width, 5.0));
                painter.rect_filled(rect, 1.0, ink);
            };
            match tool {
                Tool::Draw => {
                    let line = [center + vec2(-2.5, 2.5), center + vec2(5.0, -5.0)];
                    painter.line_segment(line, Stroke::new(3.5_f32, ink));
                    let tip = [center + vec2(-6.0, 6.0), center + vec2(-3.5, 3.5)];
                    painter.line_segment(tip, Stroke::new(1.6_f32, ink));
                }
                Tool::Paint => {
                    for x in [-8.5, -2.5, 3.5] {
                        part(x, -2.5, 5.0);
                    }
                }
                Tool::Chord => {
                    for y in [-7.5, -2.5, 2.5] {
                        let rect = Rect::from_min_size(center + vec2(-6.0, y), vec2(12.0, 3.5));
                        painter.rect_filled(rect, 1.0, ink);
                    }
                }
                Tool::Slice => {
                    part(-8.0, -2.5, 6.0);
                    part(2.0, -2.5, 6.0);
                    painter.vline(
                        center.x,
                        center.y - 7.0..=center.y + 7.0,
                        Stroke::new(1.6_f32, ink),
                    );
                }
            }
        },
    );
    let kind = if tool == Tool::Chord {
        format!(", {}", chord.name())
    } else {
        String::new()
    };
    tooltips::show(&button, format!("Tool: {name}{kind}"));
    button
}

/// The button of the menu for the selected notes.
fn notes_button(ui: &mut Ui) -> Response {
    let painter = ui.painter().clone();
    let button = design::chrome(
        ui,
        "Selected notes",
        vec2(TOOL, HEADER),
        None,
        Chrome::Icon,
        |response, ink| Icon::More.paint(&painter, response.rect.center(), 16.0, ink),
    );
    tooltips::show(&button, "Duplicate, glue or connect the selected notes");
    button
}

/// The button of the menu for what the page shows, with a picture of an eye.
fn view_button(ui: &mut Ui) -> Response {
    let painter = ui.painter().clone();
    let button = design::chrome(
        ui,
        "View",
        vec2(TOOL, HEADER),
        None,
        Chrome::Icon,
        |response, ink| {
            let center = response.rect.center();
            let stroke = Stroke::new(1.5_f32, ink);
            for side in [-1.0, 1.0] {
                painter.add(egui::epaint::QuadraticBezierShape {
                    points: [
                        center - vec2(8.0, 0.0),
                        center + vec2(0.0, 11.0 * side),
                        center + vec2(8.0, 0.0),
                    ],
                    closed: false,
                    fill: Color32::TRANSPARENT,
                    stroke: stroke.into(),
                });
            }
            painter.circle_filled(center, 2.2, ink);
        },
    );
    tooltips::show(&button, "Show other parts or a scale");
    button
}

/// The parts that can be shown behind another one. The pitches of drums are sounds, not notes.
fn other_parts(project: &Project, view: View) -> impl Iterator<Item = &Track> {
    let tracks = project.song.tracks.iter();
    tracks.filter(move |track| track.id != view.track && Preset::for_track(track, 27).bank != 128)
}

fn grid_button(ui: &mut Ui, grid: u32, size: egui::Vec2) -> Response {
    let (name, short) = GRIDS
        .iter()
        .find(|(ticks, ..)| *ticks == grid)
        .map_or(("off", "Off"), |(_, name, short)| (*name, *short));
    let painter = ui.painter().clone();
    let chevron = Palette::of(ui).secondary;
    let button = design::chrome(
        ui,
        &format!("Grid {name}"),
        size,
        None,
        Chrome::Icon,
        |response, ink| {
            painter.text(
                response.rect.left_center() + vec2(6.0, 0.0),
                Align2::LEFT_CENTER,
                short,
                FontId::new(12.0, Type::Button.font().family),
                ink,
            );
            Icon::Expand.paint(
                &painter,
                response.rect.right_center() - vec2(8.0, 0.0),
                10.0,
                chevron,
            );
        },
    );
    tooltips::show(
        &button,
        format!("Grid: {name}\nNotes start and end on these steps."),
    );
    button
}
