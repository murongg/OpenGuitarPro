use crate::{App, Change};
use cecilia_core::{
    Beat,
    DurationValue::{self, *},
    Note, Score, Trill,
};

pub struct Frets {
    pub main: u8,
    pub value: String,
    pub max: u8,
}

impl Frets {
    pub fn step(&self, by: i8) -> u8 {
        self.value
            .parse::<u8>()
            .unwrap_or(self.main)
            .saturating_add_signed(by)
            .min(self.max)
    }
    fn auxiliary(&self) -> Option<u8> {
        self.value
            .parse()
            .ok()
            .filter(|&v| v != self.main && v <= self.max)
    }
}

pub struct Editor {
    pub trill: Option<Frets>,
    pub speed: DurationValue,
    pub existing: bool,
}

pub fn trill_target(app: &App) -> Option<&Note> {
    let s = app
        .selected
        .filter(|&n| !app.playing && app.doc.editable(n))?;
    app.doc
        .beat(s)
        .note_on_string(s.string)
        .filter(|n| !n.dead && !n.tie)
}

// Only inherit a beat-wide value. Imported GP5 chords may use independent picking per string.
pub fn picking(b: &Beat) -> Option<DurationValue> {
    let speed = b.notes.first()?.effects.tremolo_picking?;
    b.notes
        .iter()
        .all(|n| n.effects.tremolo_picking == Some(speed))
        .then_some(speed)
}

impl Editor {
    pub fn open(app: &App, trill: bool) -> Option<Self> {
        if trill {
            let n = trill_target(app)?;
            let t = &app.doc.score.tracks[app.doc.track];
            let max = t.available_frets();
            let old = n.effects.trill;
            let i = n.string as usize;
            let main = t.partial.sounding(i, n.fret);
            let above = main.saturating_add(2).min(max);
            let target = if above == main {
                main.saturating_sub(2)
            } else {
                above
            };
            let default = t.partial.tab(i, target).unwrap_or(0);
            Some(Self {
                trill: Some(Frets {
                    main: n.fret,
                    max,
                    value: old.map_or(default, |v| v.fret).to_string(),
                }),
                speed: old.map_or(Sixteenth, |v| v.speed),
                existing: old.is_some(),
            })
        } else {
            let mut notes = app.sounding_beats().flat_map(|q| &q.notes).peekable();
            notes.peek()?;
            let old = notes.find_map(|n| n.effects.tremolo_picking);
            Some(Self {
                trill: None,
                speed: old.unwrap_or(Eighth),
                existing: old.is_some(),
            })
        }
    }

    pub fn speeds(&self) -> [DurationValue; 3] {
        if self.trill.is_some() {
            [SixtyFourth, ThirtySecond, Sixteenth]
        } else {
            [ThirtySecond, Sixteenth, Eighth]
        }
    }

    pub fn valid(&self) -> bool {
        self.trill.as_ref().is_none_or(|f| f.auxiliary().is_some())
    }

    pub fn commit(&self, app: &mut App, remove: bool) {
        if let Some(f) = &self.trill {
            let Some(s) = app.selected else { return };
            let mut b = app.doc.beat(s).clone();
            let Some(n) = b.notes.iter_mut().find(|n| n.string == s.string) else {
                return;
            };
            n.effects.trill = if remove {
                None
            } else {
                let Some(fret) = f.auxiliary() else { return };
                Some(Trill {
                    fret,
                    speed: self.speed,
                })
            };
            if b != *app.doc.beat(s) {
                app.edit(Change::Note(s, Box::new(b)));
            }
        } else {
            app.edit_beats(|b| {
                for n in &mut b.notes {
                    n.effects.tremolo_picking = (!remove).then_some(self.speed);
                }
            });
        }
    }
}

pub fn preserved(score: &Score, saved: &Score) -> bool {
    use cecilia_core::SlideKind::*;
    // GP5 and GPIF may enumerate the same incoming/outgoing pair in different orders.
    let slides = [
        Legato,
        Shift,
        IntoFromAbove,
        IntoFromBelow,
        OutUp,
        OutDown,
        PickScrapeUp,
        PickScrapeDown,
    ];
    // GPIF stores tremolo on the beat, GP5 on each string. Compare by string, not chord order.
    let marked = |s: &Score| {
        let mut values = vec![];
        for (t, track) in s.tracks.iter().enumerate() {
            for (i, bar) in track.bars.iter().enumerate() {
                for (v, voice) in bar.voices.iter().enumerate() {
                    for (j, b) in voice.beats.iter().filter(|q| !q.empty).enumerate() {
                        for n in &b.notes {
                            let fx = &n.effects;
                            if fx.trill.is_some()
                                || fx.tremolo_picking.is_some()
                                || fx.vibrato
                                || b.effects.vibrato
                                || fx.palm_mute
                                || fx.left_hand_tap
                                || b.effects.slap != cecilia_core::Slap::None
                                || fx.let_ring
                                || fx.hammer_pull
                                || !fx.slides.is_empty()
                            {
                                values.push((
                                    (t, i, v, j, n.string),
                                    (fx.hammer_pull, fx.palm_mute, fx.let_ring),
                                    (fx.left_hand_tap, b.effects.slap),
                                    slides.map(|kind| fx.slides.contains(&kind)),
                                    fx.trill,
                                    fx.tremolo_picking,
                                    fx.vibrato.then_some(fx.wide_vibrato),
                                    b.effects.vibrato.then_some(b.effects.wide_vibrato),
                                ));
                            }
                        }
                    }
                }
            }
        }
        values.sort_by_key(|v| v.0);
        values
    };
    marked(score) == marked(saved)
}

pub fn engrave(
    layout: &mut cecilia_engrave::Layout,
    id: cecilia_engrave::display::BeatRef,
    b: &Beat,
    sp: f64,
) {
    use cecilia_engrave::{
        StaffPos,
        display::{Align, Color, FontKind, VoiceSpan},
        fonts::fonts,
    };
    let Some(pos) = layout.beats.get(&id) else {
        return;
    };
    let page = &mut layout.pages[pos.page];
    let start = page.items.len();
    for staff in &pos.staves {
        match staff {
            StaffPos::Lines { .. } => {
                let ch = '\u{e566}';
                let size = 3.7 * sp;
                let bounds = fonts().bbox(FontKind::Music, ch, size);
                page.glyph(ch, (pos.head - bounds.center().x, pos.top), size);
            }
            StaffPos::Strings { ys, .. } => {
                for n in &b.notes {
                    let Some(t) = n.effects.trill else { continue };
                    let Some(&y) = ys.get(n.string as usize) else {
                        continue;
                    };
                    let label = format!("({})", t.fret);
                    let left = pos.head + if n.fret >= 10 { 1.15 * sp } else { 0.68 * sp };
                    let w = fonts().text_width(FontKind::Text, &label, 1.25 * sp);
                    let scale = ((pos.x + pos.width - left) / w).clamp(0.68, 1.);
                    let size = 1.25 * sp * scale;
                    page.rect(
                        kurbo::Rect::new(left, y - 0.1 * sp, left + w * scale, y + 0.1 * sp),
                        Color::WHITE,
                    );
                    page.text(
                        FontKind::Text,
                        label,
                        (left, y + size * 0.35),
                        size,
                        Align::Left,
                    );
                }
            }
        }
    }
    page.voice_spans.push(VoiceSpan {
        track: id.track,
        voice: id.voice,
        start,
        end: page.items.len(),
    });
}
