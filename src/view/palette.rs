use super::*;
use crate::resonance::Kind;
use cecilia_core::{Fading, Harmonic, SlideKind};
use cecilia_engrave::{
    display::FontKind,
    fonts::fonts,
    symbols::{Icon, palette_icon},
};
use iced::widget::column;
use iced::{Point, Rectangle, Renderer, mouse};

pub(super) struct Glyph(pub(super) &'static [char], pub(super) Color);
impl canvas::Program<Msg> for Glyph {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let f = fonts();
        let kind = FontKind::Music;
        let mut paths = kurbo::BezPath::new();
        let mut x = 0.;
        for &ch in self.0 {
            if let Some(p) = f.glyph_path(kind, ch, x, 0., 24.) {
                paths.extend(p);
            }
            x += f.advance(kind, ch, 24.);
        }
        use kurbo::Shape;
        let rect = paths.bounding_box();
        let k = ((bounds.height - 4.) / rect.height() as f32)
            .min((bounds.width - 2.) / rect.width() as f32)
            .min(1.);
        let c = rect.center();
        frame.translate(
            Point::new(
                bounds.width / 2. - k * c.x as f32,
                bounds.height / 2. - k * c.y as f32,
            ) - Point::ORIGIN,
        );
        frame.scale(k);
        frame.fill(&crate::sheet::path(&paths), self.1);
        vec![frame.into_geometry()]
    }
}

struct AutomationIcon(crate::tempo::Kind, bool);
impl canvas::Program<Msg> for AutomationIcon {
    type State = ();
    fn draw(
        &self,
        _: &(),
        r: &Renderer,
        theme: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let ui = colors(theme);
        let mut f = canvas::Frame::new(r, b.size());
        let volume = self.0 == crate::tempo::Kind::Volume;
        for i in 0..5 {
            let h = if volume {
                5. + 3. * i as f32
            } else {
                5. + 3. * (i as f32 - 2.).abs()
            };
            f.fill_rectangle(
                Point::new(3. + i as f32 * 5., 22. - h),
                iced::Size::new(3., h),
                ui.white,
            );
        }
        if self.1 {
            f.fill_text(canvas::Text {
                content: "M".into(),
                position: Point::new(if volume { 2. } else { 11. }, 0.),
                size: 9.into(),
                font: BOLD,
                color: ui.white,
                ..Default::default()
            });
        }
        vec![f.into_geometry()]
    }
}

fn automation_tools(ui: Ui, a: &App) -> El<'static> {
    use crate::tempo::Kind::{Pan, Volume};
    let mut buttons = row![].spacing(3);
    for (track, kind, tip) in [
        (None, Volume, ui.tr("Insert master volume automation…")),
        (None, Pan, ui.tr("Insert master pan automation…")),
        (
            Some(a.doc.track),
            Volume,
            ui.tr("Insert track volume automation…"),
        ),
        (
            Some(a.doc.track),
            Pan,
            ui.tr("Insert track pan automation…"),
        ),
    ] {
        let score = &a.doc.score;
        let mix = track.map_or(&score.automation, |i| &score.tracks[i].automation);
        let points = if kind == Volume {
            &mix.volume
        } else {
            &mix.pan
        };
        let bg = if points.is_empty() {
            ui.base
        } else {
            ui.active
        };
        buttons = buttons.push(
            tooltip(
                button(
                    canvas(AutomationIcon(kind, track.is_none()))
                        .width(30)
                        .height(24),
                )
                .width(35)
                .height(26)
                .padding([1, 2])
                .style(paint(bg, 4.))
                .on_press(Msg::Automation(kind, track)),
                text(tip).size(12),
                Position::FollowCursor,
            )
            .style(|t| container::background(colors(t).black)),
        );
    }
    buttons.into()
}

struct TieIcon {
    multiple: bool,
    color: Color,
}

impl canvas::Program<Msg> for TieIcon {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let x = bounds.width * 0.5;
        let y = bounds.height * 0.5;
        let stroke = canvas::Stroke::default()
            .with_width(1.3)
            .with_color(self.color);
        let arcs = canvas::Path::new(|p| {
            if self.multiple {
                for dy in [-7., -2., 3.] {
                    p.move_to(Point::new(x - 8., y + dy));
                    p.quadratic_curve_to(Point::new(x, y + dy + 7.), Point::new(x + 8., y + dy));
                }
            } else {
                for cx in [x - 6., x + 5.] {
                    p.move_to(Point::new(cx + 2., y + 1.));
                    p.line_to(Point::new(cx + 2., y - 9.));
                }
                p.move_to(Point::new(x - 6., y + 5.));
                p.quadratic_curve_to(Point::new(x, y + 12.), Point::new(x + 5., y + 5.));
            }
        });
        frame.stroke(&arcs, stroke);
        if !self.multiple {
            for cx in [x - 6., x + 5.] {
                frame.fill(
                    &canvas::Path::circle(Point::new(cx, y + 1.), 2.7),
                    self.color,
                );
            }
        }
        vec![frame.into_geometry()]
    }
}

struct SlideIcon(SlideKind, Color);

impl canvas::Program<Msg> for SlideIcon {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        use SlideKind::*;
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let x = bounds.width * 0.5;
        let y = bounds.height * 0.5 + 1.;
        let dy = if matches!(self.0, IntoFromAbove | OutDown | PickScrapeDown) {
            -2.
        } else {
            2.
        };
        let scale = (bounds.width / 27.).min(1.);
        let connected = matches!(self.0, Legato | Shift);
        let incoming = matches!(self.0, IntoFromAbove | IntoFromBelow);
        let left = scale * if connected || !incoming { -5. } else { -9. };
        let right = scale * if connected || incoming { 5. } else { 9. };
        let mark = canvas::Path::new(|p| {
            p.move_to(Point::new(x + left, y + dy));
            if self.0.is_scrape() {
                for i in 0..6 {
                    let pos = |t: f32, dy2: f32| {
                        Point::new(x + left + (right - left) * t, y + dy * (1. - 2. * t) + dy2)
                    };
                    p.quadratic_curve_to(
                        pos((i as f32 + 0.5) / 6., if i % 2 == 0 { -3. } else { 3. }),
                        pos((i + 1) as f32 / 6., 0.),
                    );
                }
            } else {
                p.line_to(Point::new(x + right, y - dy));
            }
            if self.0 == Legato {
                p.move_to(Point::new(x - 9. * scale, y - 5.));
                p.quadratic_curve_to(Point::new(x, y - 12.), Point::new(x + 9. * scale, y - 5.));
            }
        });
        frame.stroke(
            &mark,
            canvas::Stroke::default()
                .with_color(self.1)
                .with_width(1.35),
        );
        let mut digit = |text: &str, dx| {
            frame.fill_text(canvas::Text {
                content: text.into(),
                position: Point::new(x + dx * scale, y),
                align_x: Center.into(),
                align_y: Center.into(),
                size: (11. * scale).max(9.).into(),
                font: SERIF,
                color: self.1,
                ..Default::default()
            })
        };
        if !incoming {
            digit(if connected { "1" } else { "3" }, -8.5);
        }
        if connected || incoming {
            digit("3", 8.5);
        }
        vec![frame.into_geometry()]
    }
}

struct Arrow(crate::stroke::Gesture, Color);
impl canvas::Program<Msg> for Arrow {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let x = bounds.width / 2.;
        let tip = if self.0.direction == cecilia_core::StrokeDirection::Down {
            3.
        } else {
            bounds.height - 3.
        };
        let step = (bounds.height - 2. * tip) / 8.;
        let point = |dx: f32, n: f32| Point::new(x + dx, tip + step * n);
        let line = canvas::Path::new(|p| {
            p.move_to(point(0., 2.));
            if self.0.arpeggio {
                for i in 2..8 {
                    p.quadratic_curve_to(
                        point(if i % 2 == 0 { 3. } else { -3. }, i as f32 + 0.5),
                        point(0., i as f32 + 1.),
                    );
                }
            } else {
                p.line_to(point(0., 8.));
            }
        });
        frame.stroke(
            &line,
            canvas::Stroke::default().with_color(self.1).with_width(1.4),
        );
        frame.fill(
            &canvas::Path::new(|p| {
                p.move_to(point(0., 0.));
                p.line_to(point(-3., 2.5));
                p.line_to(point(3., 2.5));
                p.close();
            }),
            self.1,
        );
        vec![frame.into_geometry()]
    }
}

impl App {
    fn symbol(&self, ui: Ui, command: &str, label: &str, tool: Option<Tool>) -> El<'static> {
        let mut active = false;
        let mut enabled = false;
        if let (Some(n), Some(t)) = (self.selected.filter(|_| !self.playing), tool) {
            let b = self.doc.beat(n);

            let note = b.note_on_string(n.string);
            enabled = match t {
                Tool::Dynamic(_) => self.sounding_beats().next().is_some(),
                Tool::Dead => note.is_none_or(|n| !n.tie),
                Tool::Natural => note.is_some_and(|n| !n.tie),
                Tool::Vibrato | Tool::WideVibrato => note.is_some_and(|n| !n.dead),
                _ => note.is_some() || matches!(t, Tool::Rest | Tool::Length(_) | Tool::Dots(_)),
            };
            active = match t {
                Tool::Rest => b.is_rest() && !b.effects.dead_slapped && b.effects.golpe.is_none(),
                Tool::Dynamic(d) => self
                    .sounding_beats()
                    .next()
                    .is_some_and(|b| b.dynamic_velocity() == d),
                Tool::Length(d) => b.duration.value.denominator() == d,
                Tool::Dots(d) => b.duration.dots == d,
                Tool::Accent(_) | Tool::Staccato | Tool::Resonance(_) => {
                    let state = self.articulation_state(t);
                    enabled = state.is_some();
                    state == Some(true)
                }
                Tool::Ghost => note.is_some_and(|note| note.ghost),
                Tool::Dead => note.is_some_and(|n| n.dead),
                Tool::Natural => {
                    note.is_some_and(|n| n.effects.harmonic == Some(Harmonic::Natural))
                }
                Tool::Slide(kind) if !t.links_notes() => {
                    let state = self.slide_end_state(kind);
                    enabled = state.is_some();
                    state == Some(true)
                }
                Tool::Slide(_) | Tool::Hammer => note.is_some_and(|n| t.linked(n)),
                Tool::Vibrato | Tool::WideVibrato => note.is_some_and(|note| {
                    note.effects.vibrato && note.effects.wide_vibrato == (t == Tool::WideVibrato)
                }),
                Tool::Pick(dir) => b.effects.pick_stroke == dir,
                Tool::Tap(s) => b.effects.slap == s,
                Tool::LeftTap => note.is_some_and(|note| note.effects.left_hand_tap),
                Tool::Fade(kind) => {
                    let state = self.fade_state(kind);
                    enabled = state.is_some();
                    state == Some(true)
                }
            };
            if self.range_anchor.is_some() && t.links_notes() {
                let state = self
                    .selected_links(t, n.string)
                    .flatten()
                    .reduce(|a, b| a && b);
                enabled = state.is_some();
                active = state == Some(true);
            }
        }
        let bar = &self.doc.score.master_bars[self.bar()];
        use crate::pitch::{self, Action::*};
        let accidental = |action, tip| {
            let sel = self.selected.filter(|_| !self.playing)?;
            let note = self
                .doc
                .beat(sel)
                .note_on_string(sel.string)
                .filter(|n| !n.dead);
            if self.range_anchor.is_none() && note.is_none() {
                return None;
            }
            let active = if let (Set(a), Some(n)) = (action, note) {
                let midi = self.doc.score.tracks[sel.beat.track].pitch_of(n);
                pitch::spelling(midi, bar.key_signature.accidentals, n.alter).1 == a
            } else {
                false
            };
            Some((Msg::Pitch(action), active, tip))
        };
        use crate::stroke::Gesture;
        let stroke = match command {
            "toggle stroke-down" => Some((Gesture::new(true, false), ui.tr("Brush down  ⌘D"))),
            "toggle stroke-up" => Some((Gesture::new(false, false), ui.tr("Brush up  ⌘U"))),
            "toggle arpeggio-down" => Some((Gesture::new(true, true), ui.tr("Arpeggio down  ⇧⌘D"))),
            "toggle arpeggio-up" => Some((Gesture::new(false, true), ui.tr("Arpeggio up  ⇧⌘U"))),
            _ => None,
        };
        let wedge = match command {
            "toggle crescendo" => Some(cecilia_core::Hairpin::Crescendo),
            "toggle decrescendo" => Some(cecilia_core::Hairpin::Decrescendo),
            _ => None,
        };
        use cecilia_core::Ottava;
        let octave = match command {
            "8va" => Some((Ottava::Ottava, ui.tr("8va · Write an octave lower"))),
            "8vb" => Some((Ottava::OttavaBassa, ui.tr("8vb · Write an octave higher"))),
            "15ma" => Some((
                Ottava::Quindicesima,
                ui.tr("15ma · Write two octaves lower"),
            )),
            "15mb" => Some((
                Ottava::QuindicesimaBassa,
                ui.tr("15mb · Write two octaves higher"),
            )),
            _ => None,
        };
        use crate::fingering::Hand;
        let hand = match command {
            "left-finger" => Some((Hand::Left, ui.tr("Left fingering…"))),
            "right-finger" => Some((Hand::Right, ui.tr("Right fingering…"))),
            _ => None,
        };
        let mark = match command {
            "clef" => crate::marks::state(self, &crate::marks::Action::Clef)
                .map(|on| (Msg::Mark(crate::marks::Action::Clef), on, ui.tr("Clef…  K"))),
            _ if hand.is_some() => hand.and_then(|(h, tip)| {
                h.open(self)
                    .map(|ed| (Msg::Fingering(h), !ed.mixed && ed.value.is_some(), tip))
            }),
            _ if octave.is_some() => octave.and_then(|(kind, tip)| {
                self.octave_state(kind)
                    .map(|on| (Msg::Octave(kind), on, tip))
            }),
            "toggle crescendo" | "toggle decrescendo" => self.sounding_beats().next().map(|b| {
                let kind = wedge.unwrap();
                (
                    Msg::Hairpin(kind),
                    b.effects.hairpin == Some(kind),
                    if kind == cecilia_core::Hairpin::Crescendo {
                        ui.tr("Crescendo…")
                    } else {
                        ui.tr("Decrescendo…")
                    },
                )
            }),
            "toggle grace-before" | "toggle grace-on" => {
                self.selected.filter(|_| !self.playing).and_then(|_| {
                    use cecilia_core::GracePlacement::*;
                    let b = self.doc.beat(self.selected_span()?.0);
                    let (kind, tip) = if command == "toggle grace-before" {
                        (Before, ui.tr("Grace note before beat  G"))
                    } else {
                        (On, ui.tr("Grace note on beat  ⌥G"))
                    };
                    (!b.notes.is_empty() || self.range_anchor.is_some()).then_some((
                        Msg::Grace(kind),
                        b.effects.grace == Some(kind),
                        tip,
                    ))
                })
            }
            "feel" => Some((
                Msg::Feel,
                bar.triplet_feel != cecilia_core::TripletFeel::None,
                ui.tr("Triplet feel  ⌘/"),
            )),
            "tuplet" | "ratio" if !self.playing && self.selected.is_some() => {
                let ratio = self.current_tuplet();
                let triplet = ratio == Some(cecilia_core::Tuplet::TRIPLET);
                if command == "tuplet" {
                    Some((Msg::Triplet, triplet, ui.tr("Triplet  /")))
                } else if ratio.is_some() && !triplet {
                    Some((Msg::RemoveTuplet, true, ui.tr("Remove custom tuplet")))
                } else {
                    Some((Msg::Tuplet, false, ui.tr("Custom tuplet…")))
                }
            }
            "timer" => Some((
                Msg::Timer,
                self.timer_target()
                    .is_some_and(|n| self.doc.beat(n).show_timer),
                ui.tr("Timer  @"),
            )),
            "beat-text" => Some((
                Msg::BeatText(None),
                self.selected
                    .is_some_and(|n| self.doc.beat(n).text.is_some()),
                ui.tr("Text  T"),
            )),
            "key" => Some((Msg::KeySignature, false, ui.tr("Key  ⌘K"))),
            "accidental double-flat" => accidental(Set(-2), ui.tr("Double flat  ⌥⌘7")),
            "accidental flat" => accidental(Set(-1), ui.tr("Flat  ⌘7")),
            "accidental natural" => accidental(Set(0), ui.tr("Natural  ⌘8")),
            "accidental sharp" => accidental(Set(1), ui.tr("Sharp  ⌘9")),
            "accidental double-sharp" => accidental(Set(2), ui.tr("Double sharp  ⌥⌘9")),
            "cycle" => accidental(Cycle, ui.tr("Enharmonic spelling  ⌥⌘8")),
            "half-down" => accidental(Semitone(false), ui.tr("Down a semitone  ⌥⇧↓")),
            "half-up" => accidental(Semitone(true), ui.tr("Up a semitone  ⌥⇧↑")),
            "golpe-finger" | "golpe-thumb" | "dead-slapped" => {
                use crate::voices::BodyHit::*;
                use cecilia_core::Golpe::{Finger, Thumb};
                let (hit, title) = match command {
                    "golpe-finger" => (Golpe(Finger), ui.tr("Golpe · Finger")),
                    "golpe-thumb" => (Golpe(Thumb), ui.tr("Golpe · Thumb")),
                    _ => (DeadSlap, ui.tr("Dead slap effect")),
                };
                hit.state(self)
                    .map(|active| (Msg::BodyHit(hit), active, title))
            }
            "toggle fermata" => crate::fermata::Editor::open(self)
                .map(|e| (Msg::Fermata, e.existing, ui.tr("Fermata…  F"))),
            "pedal" => self
                .pedal_target()
                .map(|t| (Msg::SustainPedal, t.remove, t.tip())),
            "wah-open" | "wah-close" => {
                use cecilia_core::Wah;
                let (wah, title) = if command == "wah-open" {
                    (Wah::OPEN, ui.tr("Wah on  ⌥O"))
                } else {
                    (Wah::CLOSED, ui.tr("Wah off  ⌥C"))
                };
                self.wah_state(wah)
                    .map(|active| (Msg::Wah(wah), active, title))
            }
            "whammy" => self.sounding_beats().next().map(|b| {
                (
                    Msg::Whammy,
                    b.effects.tremolo_bar.is_some(),
                    ui.tr("Whammy bar…  ⇧W"),
                )
            }),
            "bar-vibrato" | "bar-vibrato-wide" => self.sounding_beats().next().map(|b| {
                let wide = command == "bar-vibrato-wide";
                (
                    Msg::BarVibrato(wide),
                    b.effects.vibrato && b.effects.wide_vibrato == wide,
                    if wide {
                        ui.tr("Wide bar vibrato  ⌥W")
                    } else {
                        ui.tr("Light bar vibrato  W")
                    },
                )
            }),
            "trill" => crate::ornament::trill_target(self)
                .map(|n| (Msg::Trill, n.effects.trill.is_some(), ui.tr("Trill…  N"))),
            "toggle tremolo" => self.sounding_beats().next().map(|b| {
                (
                    Msg::Tremolo,
                    b.notes.iter().any(|n| n.effects.tremolo_picking.is_some()),
                    ui.tr("Tremolo picking…"),
                )
            }),
            "toggle bend" => self
                .selected
                .filter(|_| !self.playing)
                .and_then(|n| self.doc.beat(n).note_on_string(n.string))
                .filter(|n| !n.dead)
                .map(|q| (Msg::Bend, q.effects.bend.is_some(), ui.tr("Bend…  B"))),
            "tie-beat" => self
                .beat_ties()
                .map(|(tied, _)| (Msg::TieBeat, tied, ui.tr("Tie beat (all voices)  ⇧L"))),
            "toggle tie" => self.selected.filter(|_| !self.playing).and_then(|n| {
                let tied = self
                    .doc
                    .beat(n)
                    .note_on_string(n.string)
                    .is_some_and(|q| q.tie);
                (tied || self.doc.previous_note(n).is_some()).then_some((
                    Msg::Tie,
                    tied,
                    ui.tr("Tie  L"),
                ))
            }),
            "toggle artificial-harmonic" => self
                .selected
                .filter(|_| !self.playing)
                .and_then(|n| self.doc.beat(n).note_on_string(n.string))
                .filter(|n| !n.tie)
                .map(|note| {
                    (
                        Msg::Harmonic,
                        note.effects
                            .harmonic
                            .is_some_and(|h| h != Harmonic::Natural),
                        ui.tr("Artificial harmonic…  ⌥Y"),
                    )
                }),
            "tempo" => Some((
                Msg::InsertTempo,
                !bar.tempo_changes.is_empty(),
                ui.tr("Insert tempo automation…"),
            )),
            "bar-repeat 1" | "bar-repeat 2" => {
                let one = command == "bar-repeat 1";
                let active = self
                    .simile(self.bar())
                    .is_some_and(|m| (m == cecilia_core::Simile::OneBar) == one);
                let tip = match (one, active) {
                    (true, true) => ui.tr("Expand repeat  %"),
                    (false, true) => ui.tr("Expand two-bar repeat  ⌘%"),
                    (true, false) => ui.tr("Repeat previous bar  %"),
                    (false, false) => ui.tr("Repeat two bars  ⌘%"),
                };
                Some((Msg::Simile(if one { 1 } else { 2 }), active, tip))
            }
            "free-time" => Some((Msg::FreeTime, bar.free_time, ui.tr("Free time  |"))),
            "double-bar" => Some((Msg::DoubleBar, bar.double_bar, ui.tr("Double barline"))),
            "repeat-start" => Some((Msg::RepeatStart, bar.repeat_start, ui.tr("Repeat start  ["))),
            "repeat-end" => Some((
                Msg::RepeatEnd,
                bar.repeat_end.is_some(),
                ui.tr("Repeat end  ]"),
            )),
            "direction" => Some((
                Msg::Directions,
                !bar.directions.is_empty(),
                ui.tr("Directions…  D"),
            )),
            "endings" => Some((
                Msg::Endings,
                bar.alternate_endings != 0,
                ui.tr("Rehearsal mark"),
            )),
            _ => stroke.and_then(|(g, tip)| {
                self.technique_target().map(|beat| {
                    (
                        Msg::Stroke(g),
                        crate::stroke::current(beat).is_some_and(|(a, _)| a == g),
                        tip,
                    )
                })
            }),
        };
        let mut action = tool.filter(|_| enabled).map(Msg::Tool);
        let mut mark_tip = None;
        if let Some((message, selected, tip)) = mark {
            action = Some(message);
            mark_tip = Some(tip);
            active = selected;
        }
        if self.drums() && action.as_ref().is_some_and(crate::drums::unsupported) {
            action = None;
            mark_tip = None;
            enabled = false;
        }
        let fg = if action.is_none() {
            ui.muted
        } else if active {
            ui.selected
        } else {
            ui.white
        };
        let symbol = octave.map_or_else(
            || palette_icon(command),
            |(k, _)| Icon::Row(cecilia_engrave::symbols::octave(k)),
        );
        let icon: El = if let Some((hand, _)) = hand {
            super::fingering::icon(hand, fg)
        } else {
            match (tool, stroke, symbol) {
                _ if matches!(command, "toggle tie" | "tie-beat") => canvas(TieIcon {
                    multiple: command == "tie-beat",
                    color: fg,
                })
                .width(Fill)
                .height(Fill)
                .into(),
                _ if command == "free-time" => canvas(Glyph(&['\u{e036}'], fg))
                    .width(Fill)
                    .height(Fill)
                    .into(),
                _ if wedge.is_some() => canvas(Wedge::hairpin(wedge.unwrap(), fg))
                    .width(Fill)
                    .height(Fill)
                    .into(),
                (Some(Tool::Fade(kind)), _, _) => {
                    canvas(Wedge(kind, fg)).width(Fill).height(Fill).into()
                }
                (Some(Tool::Slide(kind)), _, _) => {
                    canvas(SlideIcon(kind, fg)).width(Fill).height(Fill).into()
                }
                (_, Some((g, _)), _) => canvas(Arrow(g, fg)).width(Fill).height(Fill).into(),
                _ if command == "ratio" && active => {
                    let ratio = self.current_tuplet().unwrap();
                    let label = if matches!((ratio.enters, ratio.times), (5..=7, 4) | (9..=13, 8)) {
                        format!("–{}–", ratio.enters)
                    } else {
                        format!("{}:{}", ratio.enters, ratio.times)
                    };
                    text(label)
                        .font(SERIF)
                        .color(fg)
                        .size(11)
                        .width(Fill)
                        .center()
                        .into()
                }
                (_, _, Icon::Row(chars)) => {
                    canvas(Glyph(chars, fg)).width(Fill).height(Fill).into()
                }
                _ => text(label.to_owned())
                    .font(SERIF)
                    .color(fg)
                    .size(if label.len() >= 3 { 10 } else { 13 })
                    .width(Fill)
                    .center()
                    .into(),
            }
        };
        let b = button(container(icon).center(Fill))
            .on_press_maybe(action)
            .width(Fill)
            .height(26)
            .padding(0)
            .style(paint(
                if active && (enabled || mark_tip.is_some()) {
                    ui.active
                } else {
                    ui.base
                },
                4.,
            ));
        if let Some(tip) = mark_tip {
            return tooltip(b, text(tip).size(12), Position::FollowCursor)
                .style(|t| container::background(colors(t).black))
                .into();
        }
        let Some(tool) = tool else { return b.into() };
        let tip = match tool {
            Tool::Rest => ui.tr("Rest  R").into(),
            Tool::Length(1) => ui.tr("Whole note").into(),
            Tool::Length(v) => ui.lang.format("1/{v} note", &[format_args!("{}", v)]),
            Tool::Dynamic(v) => ui.lang.format("Dynamics {v}", &[format_args!("{}", v)]),
            Tool::Dots(1) => ui.tr("Dot").into(),
            Tool::Dots(_) => ui.tr("Double dot").into(),
            Tool::Accent(cecilia_core::Accent::Heavy) => ui.tr("Heavy accent  :").into(),
            Tool::Accent(_) => ui.tr("Accent  ;").into(),
            Tool::Staccato => ui.tr("Staccato  !").into(),
            Tool::Ghost => ui.tr("Ghost note  O").into(),
            Tool::Dead => ui.tr("Dead note  X").into(),
            Tool::Natural => ui.tr("Natural harmonic  Y").into(),
            Tool::Slide(kind) => match kind {
                SlideKind::PickScrapeUp => ui.tr("Pick scrape from bridge to neck"),
                SlideKind::PickScrapeDown => ui.tr("Pick scrape from neck to bridge"),
                SlideKind::Legato => ui.tr("Legato slide  S"),
                SlideKind::Shift => ui.tr("Shift slide  ⌥S"),
                SlideKind::OutDown => ui.tr("Slide out (down)"),
                SlideKind::OutUp => ui.tr("Slide out (up)"),
                SlideKind::IntoFromBelow => ui.tr("Slide in up"),
                SlideKind::IntoFromAbove => ui.tr("Slide in down"),
            }
            .into(),
            Tool::Vibrato => ui.tr("Light vibrato  V").into(),
            Tool::WideVibrato => ui.tr("Wide left-hand vibrato").into(),
            Tool::Hammer => ui.tr("Hammer-on / pull-off  H").into(),
            Tool::Resonance(Kind::Palm) => ui.tr("Palm mute  ⇧P").into(),
            Tool::Resonance(Kind::Ring) => ui.tr("Let ring  I").into(),
            Tool::Tap(s) => format!("{s:?}"),
            Tool::LeftTap => ui.tr("Left-hand tap").into(),
            Tool::Fade(Fading::In) => ui.tr("Fade in").into(),
            Tool::Fade(Fading::Out) => ui.tr("Fade out").into(),
            Tool::Fade(Fading::Swell) => ui.tr("Volume swell").into(),
            Tool::Pick(cecilia_core::StrokeDirection::Down) => ui.tr("Downstroke").into(),
            Tool::Pick(_) => ui.tr("Upstroke").into(),
        };
        tooltip(b, text(tip).size(12), Position::FollowCursor)
            .style(|t| container::background(colors(t).black))
            .into()
    }
    pub(super) fn palette(&self, ui: Ui, w: f32) -> El<'_> {
        use Tool::*;
        let sep = || {
            container(space())
                .width(Fill)
                .height(1)
                .style(move |_| container::background(ui.btn))
        };
        let mut lengths = row![];
        let mut dynamics = row![];
        for d in [1, 2, 4, 8, 16, 32, 64] {
            lengths = lengths.push(self.symbol(ui, &format!("duration {d}"), "", Some(Length(d))));
        }
        for value in crate::dynamics::LEVELS {
            let d = cecilia_core::dynamic_name(value).to_lowercase();
            dynamics =
                dynamics.push(self.symbol(ui, &format!("dynamic {d}"), "", Some(Dynamic(value))));
        }
        let fretted = !self.drums();
        let group = |tools: &[(&str, &str, Option<Tool>)]| {
            let mut r = row![];
            for &(cmd, name, tool) in tools {
                if !fretted
                    && (tool.is_some_and(|t| crate::drums::unsupported(&Msg::Tool(t)))
                        || matches!(
                            cmd,
                            "clef"
                                | "8va"
                                | "8vb"
                                | "15ma"
                                | "15mb"
                                | "toggle tie"
                                | "tie-beat"
                                | "pedal"
                                | "trill"
                                | "whammy"
                                | "bar-vibrato"
                                | "bar-vibrato-wide"
                                | "wah-open"
                                | "wah-close"
                                | "dead-slapped"
                        ))
                {
                    continue;
                }
                if cmd == "meter" {
                    let ts = self.doc.score.master_bars[self.bar()].time_signature;
                    r = r.push(
                        tooltip(
                            button(
                                text(format!("{}/{}", ts.numerator, ts.denominator))
                                    .center()
                                    .width(Fill)
                                    .size(11),
                            )
                            .height(26)
                            .width(Fill)
                            .padding([5, 0])
                            .style(paint(ui.base, 3.))
                            .on_press(Msg::Meter),
                            text(ui.tr("Time signature  ⌘T")).size(12),
                            Position::FollowCursor,
                        )
                        .style(|t| container::background(colors(t).black)),
                    );
                } else {
                    r = r.push(self.symbol(ui, cmd, name, tool));
                }
            }
            r
        };
        let mut voices = row![].spacing(1);
        for (i, tip) in [
            ui.tr("Voice 1  ⌘1"),
            ui.tr("Voice 2  ⌘2"),
            ui.tr("Voice 3  ⌘3"),
            ui.tr("Voice 4  ⌘4"),
        ]
        .into_iter()
        .enumerate()
        {
            let selected = self.doc.active_voice == i;
            voices = voices.push(key(
                (i + 1).to_string(),
                Some(Msg::Voice(i)),
                25.,
                if selected { ui.voices()[i] } else { ui.btn },
                tip,
            ));
        }
        let voices = voices
            .push(key(
                "≡",
                Some(Msg::MultiVoice),
                28.,
                if self.doc.multi_voice {
                    ui.active
                } else {
                    ui.btn
                },
                ui.tr("Multiple voices  ⌘M"),
            ))
            .push(key(
                "↔",
                Some(Msg::Design(crate::design::Action::Toggle)),
                25.,
                if self.design_mode { ui.active } else { ui.btn },
                ui.tr("Design mode · Adjust spacing and bars per line"),
            ));
        let numbered = (self.input_mode() == cecilia_core::Notation::Jianpu).then(|| {
            let n = self.selected.filter(|_| !self.playing);
            let octave = n.map_or(0, |note| self.number_octave(note));
            let register = match octave {
                0 => ui.tr("Middle").into(),
                -1 => ui.tr("Low").into(),
                1 => ui.tr("High").into(),
                i => ui.lang.format("{i:+} octaves", &[format_args!("{:+}", i)]),
            };
            let key_name = self.doc.score.master_bars[self.bar()]
                .key_signature
                .name()
                .trim_end_matches('m');
            let width = (w - 20.).min(198.);
            let mut digits = row![].spacing(1);
            for d in [1, 2, 3, 4, 5, 6, 7, 0] {
                digits = digits.push(key(
                    d.to_string(),
                    n.map(|_| Msg::Digit(d)),
                    (width - 7.) / 8.,
                    ui.btn,
                    if d == 0 {
                        ui.tr("Rest · 0")
                    } else {
                        ui.tr("Scale degree · 1–7")
                    },
                ));
            }
            column![
                row![
                    key(
                        "↓",
                        n.map(|_| Msg::String(1)),
                        24.,
                        ui.btn,
                        ui.tr("Octave down · ↓")
                    ),
                    text(format!("1={key_name}  {register}"))
                        .size(12)
                        .width(Fill)
                        .center(),
                    key(
                        "↑",
                        n.map(|_| Msg::String(-1)),
                        24.,
                        ui.btn,
                        ui.tr("Octave up · ↑")
                    )
                ]
                .align_y(Center)
                .width(width),
                digits
            ]
            .spacing(4)
        });
        let panel = column![
            voices,
            numbered,
            row![
                key(
                    ui.tr("Lyrics"),
                    Some(Msg::Lyrics),
                    53.,
                    ui.btn,
                    ui.tr("Edit lyrics for this track")
                ),
                fretted.then(|| key(
                    ui.tr("Chord"),
                    Some(Msg::Library),
                    53.,
                    ui.btn,
                    ui.tr("Chord library")
                )),
                fretted.then(|| key(
                    "A",
                    Some(Msg::Chord),
                    27.,
                    if self
                        .selected
                        .is_some_and(|n| self.doc.beat(n).chord.is_some())
                    {
                        ui.active
                    } else {
                        ui.btn
                    },
                    ui.tr("Chord diagram  A")
                ))
            ]
            .spacing(6),
            sep(),
            group(&[
                ("clef", "", None),
                ("key", "", None),
                ("meter", "", None),
                ("feel", "♫", None),
                ("free-time", "", None),
                ("double-bar", "", None),
                ("bar-repeat 1", "", None),
                ("bar-repeat 2", "", None),
                ("tempo", "♩=", None)
            ]),
            group(&[
                ("repeat-start", "", None),
                ("endings", "1.", None),
                ("repeat-end", "", None),
                ("direction", "", None),
                ("8va", "", None),
                ("8vb", "", None),
                ("15ma", "", None),
                ("15mb", "", None)
            ]),
            sep(),
            lengths.push(self.symbol(ui, "rest", "", Some(Rest))),
            group(&[
                ("dot", "", Some(Dots(1))),
                ("double-dot", "", Some(Dots(2))),
                ("tuplet", "", None),
                ("ratio", "n:m", None),
                ("toggle tie", "", None),
                ("tie-beat", "", None),
                ("toggle fermata", "", None)
            ]),
            fretted.then(|| group(&[
                ("accidental double-flat", "", None),
                ("accidental flat", "", None),
                ("accidental natural", "", None),
                ("accidental sharp", "", None),
                ("accidental double-sharp", "", None),
                ("cycle", "♭♯", None),
                ("half-down", "↓", None),
                ("half-up", "↑", None)
            ])),
            dynamics,
            group(&[
                ("toggle crescendo", "", None),
                ("toggle decrescendo", "", None)
            ]),
            sep(),
            group(&[
                ("toggle ghost", "", Some(Ghost)),
                (
                    "toggle accent",
                    "",
                    Some(Accent(cecilia_core::Accent::Normal))
                ),
                (
                    "toggle heavy-accent",
                    "",
                    Some(Accent(cecilia_core::Accent::Heavy))
                ),
                ("toggle staccato", "", Some(Staccato)),
                ("", "H/P", Some(Hammer)),
                ("", "ring", Some(Resonance(Kind::Ring))),
                ("", "P.M.", Some(Resonance(Kind::Palm))),
                ("pedal", "Ped.", None)
            ]),
            fretted.then(|| group(&[
                ("toggle dead", "", Some(Dead)),
                ("", "◇", Some(Natural)),
                ("toggle artificial-harmonic", "◆", None),
                ("toggle bend", "↗", None),
                ("toggle vibrato", "", Some(Vibrato)),
                ("toggle vibrato-wide", "", Some(WideVibrato))
            ])),
            fretted.then(|| group(&[
                ("", "", Some(Slide(SlideKind::Legato))),
                ("", "", Some(Slide(SlideKind::Shift))),
                ("", "", Some(Slide(SlideKind::IntoFromBelow))),
                ("", "", Some(Slide(SlideKind::IntoFromAbove))),
                ("", "", Some(Slide(SlideKind::OutUp))),
                ("", "", Some(Slide(SlideKind::OutDown))),
                ("", "", Some(Slide(SlideKind::PickScrapeUp))),
                ("", "", Some(Slide(SlideKind::PickScrapeDown))),
            ])),
            fretted.then(|| group(&[
                ("", "tap", Some(Tap(Slap::Tap))),
                ("", "slap", Some(Tap(Slap::Slap))),
                ("", "pop", Some(Tap(Slap::Pop))),
                ("", "L.H.", Some(LeftTap)),
                ("left-finger", "", None),
                ("right-finger", "", None),
                ("golpe-finger", "Gf", None),
                ("golpe-thumb", "Gt", None),
            ])),
            fretted.then(|| group(&[
                ("toggle stroke-down", "", None),
                ("toggle stroke-up", "", None),
                ("toggle arpeggio-down", "", None),
                ("toggle arpeggio-up", "", None),
                (
                    "toggle pick-down",
                    "",
                    Some(Pick(cecilia_core::StrokeDirection::Down))
                ),
                (
                    "toggle pick-up",
                    "",
                    Some(Pick(cecilia_core::StrokeDirection::Up))
                )
            ])),
            group(&[
                ("toggle grace-before", "", None),
                ("toggle grace-on", "", None),
                ("trill", "tr.", None),
                ("toggle tremolo", "", None),
                ("whammy", "∿", None),
                ("bar-vibrato", "∞", None),
                ("bar-vibrato-wide", "≋", None)
            ]),
            group(&[
                ("", "＜", Some(Fade(Fading::In))),
                ("", "＞", Some(Fade(Fading::Out))),
                ("", "◇", Some(Fade(Fading::Swell))),
                ("wah-open", "o", None),
                ("wah-close", "＋", None),
                ("dead-slapped", "X", None),
                ("timer", "2:51", None),
                ("beat-text", "TXT", None)
            ]),
            sep(),
            super::beaming::tools(ui, self),
            automation_tools(ui, self),
            super::marks::tools(ui, self),
            row![
                key(
                    "‹",
                    Some(Msg::Step(false)),
                    26.,
                    ui.btn,
                    ui.tr("Previous beat")
                ),
                tooltip(
                    text(self.selected.map_or_else(
                        || if self.drums() {
                            ui.tr("Click drum staff").into()
                        } else {
                            ui.tr("Click a fret").into()
                        },
                        |n| {
                            if self.drums() {
                                return self.drum_label(n, ui.lang);
                            }
                            if self.doc.beat(n).effects.dead_slapped {
                                return ui.tr("Dead slap").into();
                            }
                            if self.on_standard() && self.doc.fret(n).is_none() {
                                return ui.lang.format(
                                    "{}  0 Auto",
                                    &[format_args!("{}", self.entry_label(n))],
                                );
                            }
                            ui.lang.format(
                                "String {}  Fret {}",
                                &[
                                    format_args!("{}", n.string + 1),
                                    format_args!(
                                        "{}",
                                        self.doc.beat(n).note_on_string(n.string).map_or(
                                            "—".into(),
                                            |note| if note.dead {
                                                "X".into()
                                            } else {
                                                note.fret.to_string()
                                            }
                                        )
                                    ),
                                ],
                            )
                        }
                    ))
                    .size(12)
                    .color(ui.dim),
                    text(if self.drums() && !self.on_standard() {
                        ui.tr("Drum TAB · ↑↓ Row, MIDI 27–87, ⌘F6 kit")
                    } else if self.drums() {
                        ui.tr("Drums · ↑↓ Drum, digits for articulation, ⌘F6 kit")
                    } else if self.on_standard() {
                        ui.tr("Staff · ↑↓ Pitch, 1–9 string, 0 auto, Tab to switch")
                    } else if self.input_mode() == cecilia_core::Notation::Jianpu {
                        ui.tr("Numbers · 1–7 degree, 0 rest, ↑↓ octave, Tab to switch")
                    } else {
                        ui.tr("TAB · ↑↓ String, digits for fret, Tab to switch")
                    })
                    .size(12),
                    Position::Top
                )
                .style(|t| container::background(colors(t).black)),
                key("›", Some(Msg::Step(true)), 26., ui.btn, ui.tr("Next beat"))
            ]
            .spacing(6)
            .align_y(Center)
        ]
        .align_x(Center)
        .spacing(5);
        slim(container(panel).width(Fill).padding(8))
            .width(w)
            .height(Fill)
            .into()
    }
}

impl App {
    pub(super) fn voice_panel(&self, ui: Ui) -> El<'_> {
        use crate::voices::Operation::*;
        let mut rows = column![
            container(
                row![
                    text(ui.tr("Move / copy / swap voices")).size(13).font(BOLD),
                    space().width(Fill),
                    key(
                        "×",
                        Some(Msg::VoiceTools),
                        23.,
                        ui.dark,
                        ui.tr("Close  Esc")
                    ),
                ]
                .align_y(Center)
            )
            .padding([4, 10])
            .style(move |_| container::background(ui.dark))
        ];
        let mut controls = column![].spacing(9);
        for (op, name) in [
            (Move, ui.tr("Move to voice")),
            (Copy, ui.tr("Copy to voice")),
            (Swap, ui.tr("Swap voices")),
        ] {
            let mut line = row![
                text(name)
                    .font(BOLD)
                    .size(14)
                    .width(78)
                    .align_x(iced::alignment::Horizontal::Right)
            ]
            .spacing(5)
            .align_y(Center);
            for i in 0..4 {
                let action = self.voice_enabled(op, i).then_some(Msg::Transfer(op, i));
                line = line.push(key((i + 1).to_string(), action, 25., ui.btn, name));
            }
            controls = controls.push(line);
        }
        let scope = match self.selected_span() {
            Some((first, last))
                if self.range_anchor.is_some() && first.beat.bar == last.beat.bar =>
            {
                ui.lang.format(
                    "Voice {} · Bar {}, {} beats",
                    &[
                        format_args!("{}", first.beat.voice + 1),
                        format_args!("{}", first.beat.bar + 1),
                        format_args!("{}", last.beat.beat - first.beat.beat + 1),
                    ],
                )
            }
            Some((first, last)) if self.range_anchor.is_some() => ui.lang.format(
                "Voice {} · Bars {}–{}",
                &[
                    format_args!("{}", first.beat.voice + 1),
                    format_args!("{}", first.beat.bar + 1),
                    format_args!("{}", last.beat.bar + 1),
                ],
            ),
            Some((n, _)) => ui.lang.format(
                "Voice {} · Bar {}, beat {}",
                &[
                    format_args!("{}", n.beat.voice + 1),
                    format_args!("{}", n.beat.bar + 1),
                    format_args!("{}", n.beat.beat + 1),
                ],
            ),
            None => ui.tr("Select a note first").to_string(),
        };
        controls = controls.push(text(scope).size(12).color(ui.dim));
        rows = rows.push(container(controls).padding([10, 12]));
        container(rows)
            .width(230)
            .style(move |_| container::Style {
                text_color: Some(ui.white),
                background: Some(ui.base.into()),
                border: border::rounded(8).color(ui.btn).width(1),
                shadow: iced::Shadow {
                    color: Color::from_rgba(0., 0., 0., 0.27),
                    offset: iced::Vector::new(0., 4.),
                    blur_radius: 15.,
                },
                ..Default::default()
            })
            .into()
    }
}

pub(super) struct Wedge(Fading, Color);

impl Wedge {
    pub(super) fn hairpin(kind: cecilia_core::Hairpin, color: Color) -> Self {
        match kind {
            cecilia_core::Hairpin::Crescendo => Self(Fading::In, color),
            cecilia_core::Hairpin::Decrescendo => Self(Fading::Out, color),
        }
    }
}

impl canvas::Program<Msg> for Wedge {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, b.size());
        let mid = b.height / 2.;
        let pad = (b.width * 0.15).min(7.);
        let (tip, end) = match self.0 {
            Fading::In => (pad, b.width - pad),
            Fading::Out => (b.width - pad, pad),
            Fading::Swell => (pad, b.width / 2.),
        };
        let shape = canvas::Path::new(|p| {
            p.move_to(Point::new(end, mid * 0.53));
            p.line_to(Point::new(tip, mid));
            p.line_to(Point::new(end, mid * 1.47));
            if self.0 == Fading::Swell {
                p.line_to(Point::new(b.width - pad, mid));
                p.close();
            }
        });
        frame.stroke(
            &shape,
            canvas::Stroke::default()
                .with_color(self.1)
                .with_width(1.25),
        );
        vec![frame.into_geometry()]
    }
}
