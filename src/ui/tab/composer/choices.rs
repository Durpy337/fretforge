//! Lists of positions: next to a clicked note, and for a pitch typed by name.
use eframe::egui::{self, Area, Color32, Context, Frame, Id, Key, Order, Pos2, Rect, Ui, vec2};
use fretforge::{
    edit::{self, Choice, View},
    music::{Fingering, Pitch, Tuning},
};
use uuid::Uuid;

use super::{FretForge, bar::string_name};
use crate::ui::design::{self, Palette, Type};

const WIDTH: f32 = 236.0;

#[derive(Default)]
pub(super) struct PitchBox {
    text: String,
    shown: bool,
}

/// What a row of the list offers.
struct Offer {
    /// The pitch, where the rows differ in it.
    pitch: Option<Pitch>,
    choice: Choice,
    current: bool,
    suggested: bool,
}

impl FretForge {
    pub(super) fn composer_lists(&mut self, ctx: &Context, score: Rect, view: View) {
        if self.session.composer.mark.is_some() {
            self.mark_box(ctx, score);
            return;
        }
        let Some(anchor) = self.session.composer.viewport.edit_rect else {
            return;
        };
        if self.session.composer.pitch.is_some() {
            self.pitch_box(ctx, score, anchor, view);
        } else if self.session.composer.menu {
            self.position_menu(ctx, score, anchor, view);
        }
    }

    /// The selected note with every position that plays it.
    fn offers(&self, view: View) -> Option<(Uuid, Pitch, Vec<Offer>)> {
        let project = &self.session.document.as_ref()?.project;
        let note = self.session.composer.selected(project, view)?;
        let current = view.fingering(project, note);
        let choices = edit::free_choices(project, view, note.id).ok()?;
        let suggested = if current.is_none() {
            let event = edit::event_at(view.track(project).ok()?, self.session.composer.place)?;
            edit::suggest(
                project,
                view,
                self.session.composer.place,
                event.duration_ticks,
                &choices,
                &[note.id],
            )
        } else {
            None
        };
        let offers = choices
            .into_iter()
            .map(|choice| Offer {
                pitch: None,
                current: Some(choice.position) == current,
                suggested: Some(choice.position) == suggested,
                choice,
            })
            .collect();
        Some((note.id, note.pitch, offers))
    }

    fn position_menu(&mut self, ctx: &Context, score: Rect, anchor: Rect, view: View) {
        let Some((note, pitch, offers)) = self.offers(view) else {
            self.session.composer.menu = false;
            return;
        };
        // A single position leaves nothing to choose.
        if offers.len() < 2 && offers.iter().all(|offer| offer.current) {
            self.session.composer.menu = false;
            return;
        }
        let Some(tuning) = self.tuning(view) else {
            return;
        };
        let picked = panel(ctx, score, anchor, offers.len(), |ui| {
            if offers.is_empty() {
                ui.label(format!("{pitch} can't be played on this instrument."));
                return None;
            }
            ui.label(Type::Button.text(format!("{pitch} can be played on")));
            rows(ui, &tuning, &offers)
        });
        if let Some(position) = picked {
            self.refinger(ctx, note, position);
        }
    }

    pub(super) fn tuning(&self, view: View) -> Option<Tuning> {
        view.tuning(&self.session.document.as_ref()?.project)
            .ok()
            .cloned()
    }

    fn pitch_box(&mut self, ctx: &Context, score: Rect, anchor: Rect, view: View) {
        let Some(tuning) = self.tuning(view) else {
            return;
        };
        let Some(mut entry) = self.session.composer.pitch.take() else {
            return;
        };
        let composer = &self.session.composer;
        let pitch = Pitch::parse(&entry.text);
        let fret = Fret::parse(&entry.text);
        let mut offers = Vec::new();
        if let Some(fret) = &fret
            && let Some(project) = self.session.document.as_ref().map(|doc| &doc.project)
        {
            // Frets are written as on the keys, so a note on the same string is replaced.
            let current = composer.string;
            offers = fret
                .positions(&tuning, current)
                .into_iter()
                .filter_map(|position| {
                    Some(Offer {
                        pitch: Some(view.tuning(project).ok()?.pitch_at(position).ok()?),
                        choice: Choice {
                            position,
                            busy: false,
                        },
                        current: false,
                        suggested: false,
                    })
                })
                .collect();
            if let Some(first) = offers.first_mut() {
                first.suggested = true;
            }
        }
        if let Some(pitch) = pitch
            && let Some(project) = self.session.document.as_ref().map(|doc| &doc.project)
        {
            let ticks = view
                .track(project)
                .ok()
                .and_then(|track| edit::event_at(track, composer.place))
                .filter(|event| !super::notes(event).is_empty())
                .map_or(composer.length.ticks(), |event| event.duration_ticks);
            let choices =
                edit::choices(project, view, composer.place, ticks, pitch, &[]).unwrap_or_default();
            let best = edit::suggest(project, view, composer.place, ticks, &choices, &[]);
            offers = choices
                .into_iter()
                .map(|choice| Offer {
                    pitch: None,
                    current: false,
                    suggested: Some(choice.position) == best,
                    choice,
                })
                .collect();
            offers.sort_by_key(|offer| (!offer.suggested, offer.choice.busy));
        }
        let mut close = false;
        let picked = panel(ctx, score, anchor, offers.len() + 1, |ui| {
            ui.label(Type::Button.text("Note or fret"));
            let field = ui.add(
                design::text_field(&mut entry.text)
                    .hint_text("E3, or 4 A for fret 4 on A")
                    .desired_width(f32::INFINITY),
            );
            if !entry.shown {
                field.request_focus();
                entry.shown = true;
            }
            let accept = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            if ui.input(|input| input.key_pressed(Key::Escape)) {
                close = true;
            }
            if pitch.is_none() && fret.is_none() {
                if !entry.text.trim().is_empty() {
                    ui.label(Type::Secondary.text("Type a note such as E3, or a fret such as 4."));
                }
                if accept {
                    field.request_focus();
                }
                return None;
            }
            if offers.is_empty() {
                ui.label(Type::Secondary.text(if fret.is_some() {
                    "This instrument has no such fret or string."
                } else {
                    "This instrument can't play that note."
                }));
                return None;
            }
            let picked = rows(ui, &tuning, &offers);
            if accept {
                let best = offers.iter().find(|offer| offer.suggested);
                return best.map(|offer| offer.choice.position);
            }
            picked
        });
        if let Some(position) = picked {
            self.write_fret(ctx, position);
        } else if !close {
            // Clicking the score closes the box by moving the cursor.
            self.session.composer.pitch = Some(entry);
        }
    }
}

/// A fret, with the string if it was named: "4", "4 A" or "4 E2".
struct Fret {
    fret: u16,
    string: String,
}

impl Fret {
    fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let digits = text
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(text.len());
        Some(Self {
            fret: text[..digits].parse().ok()?,
            string: text[digits..].trim().to_uppercase(),
        })
    }

    /// The matching positions: the string of the cursor first, then from the highest string.
    fn positions(&self, tuning: &Tuning, current: u32) -> Vec<Fingering> {
        if self.fret > tuning.fret_count() {
            return Vec::new();
        }
        let open = tuning.open_strings();
        let named = |string: u32| {
            let name = open[string as usize].to_string().to_uppercase();
            let letter = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-');
            self.string.is_empty() || self.string == name || self.string == letter
        };
        let mut strings: Vec<u32> = (0..open.len() as u32).filter(|s| named(*s)).collect();
        strings.sort_by_key(|string| {
            let pitch = open[*string as usize];
            (*string != current, std::cmp::Reverse(pitch))
        });
        let fret = self.fret;
        strings
            .into_iter()
            .map(|string| Fingering { string, fret })
            .collect()
    }
}

fn rows(ui: &mut Ui, tuning: &Tuning, offers: &[Offer]) -> Option<Fingering> {
    let mut picked = None;
    ui.spacing_mut().item_spacing.y = 2.0;
    for offer in offers {
        let Fingering { string, fret } = offer.choice.position;
        let name = string_name(tuning, string);
        let title = if fret == 0 {
            format!("{name}, open")
        } else {
            format!("{name}, fret {fret}")
        };
        let detail = if offer.choice.busy {
            "In use"
        } else if offer.current {
            "Current"
        } else if offer.suggested {
            "Suggested"
        } else {
            ""
        };
        let detail = match offer.pitch {
            Some(pitch) => pitch.to_string(),
            None => detail.to_owned(),
        };
        let label = format!("{title} {detail}");
        let row = ui.add_enabled_ui(!offer.choice.busy, |ui| {
            design::list_row(
                ui,
                offer.current || offer.suggested,
                &title,
                &detail,
                label.trim(),
            )
        });
        if row.inner.clicked() && !offer.current {
            picked = Some(offer.choice.position);
        }
    }
    picked
}

/// A small panel beside the cursor that never covers the note itself.
fn panel<R>(
    ctx: &Context,
    score: Rect,
    anchor: Rect,
    lines: usize,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let height = 66.0 + lines as f32 * 34.0;
    let right = anchor.right() + 12.0;
    let x = if right + WIDTH + 24.0 <= score.right() {
        right
    } else {
        anchor.left() - 12.0 - WIDTH - 24.0
    };
    let y = (anchor.top() - 10.0)
        .min(score.bottom() - height)
        .max(score.top());
    framed(ctx, Pos2::new(x.max(score.left()), y), WIDTH, add)
}

/// A small panel below a mark on the score.
pub(super) fn panel_below<R>(
    ctx: &Context,
    score: Rect,
    anchor: Rect,
    (width, height): (f32, f32),
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let x = anchor
        .left()
        .min(score.right() - width - 24.0)
        .max(score.left());
    let y = (anchor.bottom() + 6.0)
        .min(score.bottom() - height)
        .max(score.top());
    framed(ctx, Pos2::new(x, y), width, add)
}

fn framed<R>(ctx: &Context, at: Pos2, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    Area::new(Id::new("composer_positions"))
        .order(Order::Foreground)
        .fixed_pos(at)
        .constrain(true)
        .show(ctx, |ui| {
            let p = Palette::of(ui);
            Frame::popup(ui.style())
                .fill(p.panel)
                .shadow(egui::Shadow {
                    offset: [0, 5],
                    blur: 14,
                    spread: 0,
                    color: Color32::from_black_alpha(110),
                })
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing = vec2(8.0, 7.0);
                    add(ui)
                })
                .inner
        })
        .inner
}
