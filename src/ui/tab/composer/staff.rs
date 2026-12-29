//! Writing on the notation staff: clicking adds a note, and dragging one changes its pitch.
use eframe::egui::{self, Ui};
use fretforge::{
    edit::{self, Length, Place, View},
    music::{Fingering, Pitch, Tick},
    notation::Clef,
};
use uuid::Uuid;

use super::{
    FretForge,
    bar::string_name,
    closest, notes,
    viewport::{StaffAct, StaffPoint},
};

/// The note under the pointer, kept while nothing it depends on changes.
#[derive(Default)]
pub(super) struct StaffNote {
    preview: Option<(Asked, Preview)>,
    /// The last pitch that was played while dragging.
    heard: Option<Pitch>,
}

/// Song, view, place, line or space, length, and the note being moved.
type Asked = (u64, View, Place, i32, Length, Option<Uuid>);

#[derive(Clone)]
struct Preview {
    pitch: Pitch,
    position: Result<Fingering, String>,
}

impl StaffNote {
    pub(super) fn clear(&mut self) {
        self.heard = None;
    }
}

impl FretForge {
    /// Shows the note under the pointer, and writes or moves it once the button is let go.
    pub(super) fn staff_point(
        &mut self,
        ui: &Ui,
        view: View,
        strings: &[usize],
        point: StaffPoint,
    ) {
        let Some((place, moved)) = self.staff_place(view, point) else {
            return;
        };
        let Some(preview) = self.staff_preview(view, place, moved, point.step) else {
            return;
        };
        let ctx = ui.ctx();
        match point.act {
            StaffAct::Write => {
                // A click beside an open box only closes it, as elsewhere on the score.
                let composer = &self.session.composer;
                if composer.pitch.is_some() || composer.mark.is_some() {
                    self.move_cursor(place, false);
                    self.session.composer.reveal = false;
                    return;
                }
                self.write_on_staff(ctx, place, preview.pitch);
                return;
            }
            StaffAct::Move { note, done: true } => {
                self.session.composer.staff.clear();
                self.retune(ctx, view, place, note, preview.pitch);
                return;
            }
            StaffAct::Move { note, .. } => {
                let old = self.pitch_of(view, note);
                let staff = &mut self.session.composer.staff;
                if staff.heard.or(old) != Some(preview.pitch) && preview.position.is_ok() {
                    staff.heard = Some(preview.pitch);
                    self.hear_pitch(preview.pitch);
                }
            }
            StaffAct::Hover => {
                // Parts with recorded timing take no new notes here.
                if self.recorded(view) {
                    return;
                }
            }
        }
        let start = self.session.playback.timeline().starts()[place.measure as usize];
        let tick = start + Tick::from(place.offset);
        let row = |position: &Fingering| {
            let string = strings
                .iter()
                .position(|s| *s == position.string as usize)?;
            Some((string, position.fret))
        };
        let text = match &preview.position {
            Ok(position) => {
                let name = self.tuning(view).map(|t| string_name(&t, position.string));
                let name = name.unwrap_or_default();
                match position.fret {
                    0 => format!("{}  {name}, open", preview.pitch),
                    fret => format!("{}  {name}, fret {fret}", preview.pitch),
                }
            }
            Err(reason) => reason.clone(),
        };
        let found = preview.position.as_ref().ok().and_then(row);
        self.session
            .composer
            .viewport
            .paint_staff_note(ui, point, tick, found, &text);
    }

    /// Where a note is written or stands, and the note if there is one already.
    fn staff_place(&self, view: View, point: StaffPoint) -> Option<(Place, Option<Uuid>)> {
        let project = &self.session.document.as_ref()?.project;
        let track = view.track(project).ok()?;
        if let StaffAct::Move { note, .. } = point.act {
            let event = track
                .events
                .iter()
                .find(|event| notes(event).iter().any(|item| item.id == note))?;
            return Some((Place::new(event.measure, event.offset_ticks), Some(note)));
        }
        let start = *self
            .session
            .playback
            .timeline()
            .starts()
            .get(point.measure)?;
        let target = Place::new(point.measure as u32, point.tick.checked_sub(start)? as u32);
        let step = self.session.composer.length.ticks();
        Some((closest(project, track, target, step), None))
    }

    /// The pitch of a line or space, and where it would be played.
    fn staff_preview(
        &mut self,
        view: View,
        place: Place,
        moved: Option<Uuid>,
        step: i32,
    ) -> Option<Preview> {
        let length = self.session.composer.length;
        let asked = (self.session.generation, view, place, step, length, moved);
        if let Some((known, preview)) = &self.session.composer.staff.preview
            && *known == asked
        {
            return Some(preview.clone());
        }
        let project = &self.session.document.as_ref()?.project;
        let tuning = view.tuning(project).ok()?;
        let degree = Clef::for_tuning(tuning).degree(step);
        let ignore: Vec<Uuid> = moved.into_iter().collect();
        let mut pitch = edit::staff_pitch(project, view, place, degree, &ignore);
        let position = match moved {
            None => {
                edit::staff_position(project, view, place, pitch, length).map_err(|error| error.0)
            }
            Some(note) => {
                let measure = project.song.measures.get(place.measure as usize)?;
                let track = view.track(project).ok()?;
                let old = track
                    .events
                    .iter()
                    .flat_map(notes)
                    .find(|item| item.id == note)?;
                // Back on its own line the note is what it was, with its accidental.
                if measure.key.spell(old.pitch, old.spelling).degree == degree {
                    pitch = old.pitch;
                }
                edit::moved_position(project, view, note, pitch).map_err(|error| error.0)
            }
        };
        let preview = Preview { pitch, position };
        self.session.composer.staff.preview = Some((asked, preview.clone()));
        Some(preview)
    }

    fn pitch_of(&self, view: View, note: Uuid) -> Option<Pitch> {
        let track = view.track(&self.session.document.as_ref()?.project).ok()?;
        let mut all = track.events.iter().flat_map(notes);
        all.find(|item| item.id == note).map(|note| note.pitch)
    }

    fn recorded(&self, view: View) -> bool {
        self.session
            .document
            .as_ref()
            .and_then(|document| view.track(&document.project).ok())
            .is_some_and(|track| track.performance.is_some())
    }

    fn write_on_staff(&mut self, ctx: &egui::Context, place: Place, pitch: Pitch) {
        super::drop_focus(ctx);
        let length = self.session.composer.length;
        let written = self.edit(ctx, |history, project, view, _| {
            history.write_pitch(project, view, place, pitch, length)
        });
        if let Some(note) = written {
            self.select_note(note, place);
            self.hear_selected();
        }
    }

    /// Gives a note and everything tied to it another pitch.
    fn retune(&mut self, ctx: &egui::Context, view: View, place: Place, note: Uuid, to: Pitch) {
        super::drop_focus(ctx);
        let Some(old) = self.pitch_of(view, note) else {
            return;
        };
        if old != to {
            self.edit(ctx, |history, project, view, _| {
                history.shift_notes(project, view, &[note], 0, to.0 - old.0)
            });
        }
        self.select_note(note, place);
    }

    /// Puts the cursor on a note, whatever string it got.
    fn select_note(&mut self, note: Uuid, place: Place) {
        // A message about the edit stays.
        self.move_cursor(place, false);
        let Some(view) = self.view() else {
            return;
        };
        let string = self.session.document.as_ref().and_then(|document| {
            let project = &document.project;
            let track = view.track(project).ok()?;
            let mut all = track.events.iter().flat_map(notes);
            let found = all.find(|item| item.id == note)?;
            view.fingering(project, found).map(|at| at.string)
        });
        let composer = &mut self.session.composer;
        match string {
            Some(string) => composer.string = string,
            None => composer.unplaced = Some(note),
        }
        composer.reveal = false;
    }

    /// Moves the selected notes by semitones, as on the piano roll.
    pub(super) fn shift_pitch(&mut self, ctx: &egui::Context, view: View, semitones: i16) {
        let composer = &self.session.composer;
        let place = composer.place;
        let (from, to) = composer.range();
        let single = self
            .session
            .document
            .as_ref()
            .and_then(|document| composer.selected(&document.project, view))
            .map(|note| note.id);
        let ids: Vec<Uuid> = if composer.anchor.is_some() {
            self.session
                .document
                .as_ref()
                .and_then(|document| view.track(&document.project).ok())
                .into_iter()
                .flat_map(|track| &track.events)
                .filter(|event| {
                    (from..=to).contains(&Place::new(event.measure, event.offset_ticks))
                })
                .flat_map(notes)
                .map(|note| note.id)
                .collect()
        } else {
            single.into_iter().collect()
        };
        if ids.is_empty() {
            self.say(ctx, "Select a note first.");
            return;
        }
        let moved = self.edit(ctx, |history, project, view, _| {
            history.shift_notes(project, view, &ids, 0, semitones)
        });
        if moved.is_none() {
            return;
        }
        if self.session.composer.anchor.is_none()
            && let Some(note) = single
        {
            self.select_note(note, place);
            self.session.composer.reveal = true;
            self.hear_selected();
        }
    }
}
