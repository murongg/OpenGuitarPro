//! The palette edits the active score through the same messages as the menus.
use crate::fingering::Hand;
use crate::{App, Msg, Tool, chord, dynamics, instruments, resonance, stroke};
use cecilia_core::{Fading, Slap, StrokeDirection, Wah};
use iced::widget::text_editor::{Action, Content, Motion};

#[derive(Clone, Copy)]
enum Kind {
    Quick(fn() -> Msg),
    Pattern(Step),
    Fingers(Hand),
    Picking,
    Bar,
    Section,
    SelectSection,
    Append,
    Insert,
    Key,
    Meter,
    SelectBars,
    Voice,
    Zoom,
    Dynamic,
    Chord,
}
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Golpe,
    Wah,
    Pick,
    Brush,
    Arpeggio,
    Slap,
}
use Kind::*;
pub struct Entry(pub &'static str, pub &'static str, Kind);
const DRUM_KIT: Entry = Entry(
    "drum-kit",
    "Drum kit  ⌘F6",
    Quick(|| Msg::Instrument(instruments::Action::Fretboard)),
);
const LIST: &[Entry] = &[
    Entry(":", "Go to bar", Bar),
    Entry("$", "Go to section", Section),
    Entry("4/4", "Set time signature", Meter),
    Entry("add-bar", "Append bars", Append),
    Entry("anacrusis", "Toggle anacrusis", Quick(|| Msg::Pickup)),
    Entry("arpeggio", "Arpeggio pattern", Pattern(Step::Arpeggio)),
    Entry("bar-arranger", "Bar Arranger", Quick(|| Msg::ArrangeBars)),
    Entry("scales", "Scale", Quick(|| Msg::Scales)),
    Entry(
        "auto-position",
        "Automatic finger positioning",
        Quick(|| Msg::AutoPosition),
    ),
    Entry("bend", "Edit bend", Quick(|| Msg::Bend)),
    Entry("brush", "Brush pattern", Pattern(Step::Brush)),
    Entry("chord", "Set chord", Chord),
    Entry(
        "dead-note",
        "Toggle dead note",
        Quick(|| Msg::Tool(Tool::Dead)),
    ),
    Entry(
        "dead-slapped",
        "Toggle dead slap",
        Quick(|| Msg::BodyHit(crate::voices::BodyHit::DeadSlap)),
    ),
    Entry("direction", "Edit directions", Quick(|| Msg::Directions)),
    Entry(
        "double-barline",
        "Toggle double barline",
        Quick(|| Msg::DoubleBar),
    ),
    Entry("dynamic", "Set dynamic", Dynamic),
    Entry(
        "fade-in",
        "Toggle fade in",
        Quick(|| Msg::Tool(Tool::Fade(Fading::In))),
    ),
    Entry(
        "fade-out",
        "Toggle fade out",
        Quick(|| Msg::Tool(Tool::Fade(Fading::Out))),
    ),
    Entry("fermata", "Insert fermata", Quick(|| Msg::Fermata)),
    Entry("free-text", "Edit beat text", Quick(|| Msg::BeatText(None))),
    Entry("free-time", "Toggle free time", Quick(|| Msg::FreeTime)),
    Entry(
        "fretboard",
        "Show fretboard",
        Quick(|| Msg::Instrument(instruments::Action::Fretboard)),
    ),
    Entry("golpe", "Golpe pattern", Pattern(Step::Golpe)),
    Entry(
        "hammer-on-pull-off",
        "Hammer-on / pull-off",
        Quick(|| Msg::Tool(Tool::Hammer)),
    ),
    Entry("insert-bars", "Insert bars", Insert),
    Entry("key-signature", "Set key signature", Key),
    Entry(
        "left-hand-fingering",
        "Left-hand pattern",
        Fingers(Hand::Left),
    ),
    Entry(
        "left-hand-tapping",
        "Left-hand tapping",
        Quick(|| Msg::Tool(Tool::LeftTap)),
    ),
    Entry(
        "let-ring",
        "Toggle let ring",
        Quick(|| Msg::Tool(Tool::Resonance(resonance::Kind::Ring))),
    ),
    Entry("lyrics", "Edit lyrics", Quick(|| Msg::Lyrics)),
    Entry("multitrack", "Toggle multitrack", Quick(|| Msg::Multitrack)),
    Entry("multivoice", "Toggle multivoice", Quick(|| Msg::MultiVoice)),
    Entry(
        "palm-mute",
        "Toggle palm mute",
        Quick(|| Msg::Tool(Tool::Resonance(resonance::Kind::Palm))),
    ),
    Entry("pedal", "Toggle sustain pedal", Quick(|| Msg::SustainPedal)),
    Entry("picking", "Auto picking", Picking),
    Entry("pickstroke", "Pickstroke pattern", Pattern(Step::Pick)),
    #[cfg(target_os = "macos")]
    Entry("print", "Print score", Quick(|| Msg::Print)),
    Entry("repeat-close", "End repeat", Quick(|| Msg::RepeatEnd)),
    Entry("repeat-open", "Start repeat", Quick(|| Msg::RepeatStart)),
    Entry("rest", "Set rest", Quick(|| Msg::Tool(Tool::Rest))),
    Entry(
        "right-hand-fingering",
        "Right-hand pattern",
        Fingers(Hand::Right),
    ),
    Entry("select-bars", "Select bar span", SelectBars),
    Entry("select-section", "Select section", SelectSection),
    Entry("slap-pop", "Slap/pop pattern", Pattern(Step::Slap)),
    Entry(
        "tapping",
        "Toggle tapping",
        Quick(|| Msg::Tool(Tool::Tap(Slap::Tap))),
    ),
    Entry("tempo", "Tempo automation", Quick(|| Msg::Tempo)),
    Entry("tie-beat", "Tie beat", Quick(|| Msg::TieBeat)),
    Entry("tie-note", "Tie note", Quick(|| Msg::Tie)),
    Entry("timer", "Toggle timer", Quick(|| Msg::Timer)),
    Entry("transpose", "Transpose selection", Quick(|| Msg::Transpose)),
    Entry("tremolo-bar", "Edit tremolo bar", Quick(|| Msg::Whammy)),
    Entry(
        "tremolo-picking",
        "Toggle tremolo picking",
        Quick(|| Msg::Tremolo),
    ),
    Entry("triplet-feel", "Edit triplet feel", Quick(|| Msg::Feel)),
    Entry("voice", "Change voice", Voice),
    Entry(
        "volume-swell",
        "Toggle volume swell",
        Quick(|| Msg::Tool(Tool::Fade(Fading::Swell))),
    ),
    Entry("wah", "Wah-wah pattern", Pattern(Step::Wah)),
    Entry("zoom", "Set zoom", Zoom),
];

fn dynamic(name: &str) -> Option<u8> {
    dynamics::LEVELS
        .into_iter()
        .find(|v| cecilia_core::dynamic_name(*v).eq_ignore_ascii_case(name))
}

impl Entry {
    pub fn hint(&self) -> &'static str {
        match self.2 {
            Fingers(Hand::Left) => "T 1 2 3 4    0 Clear    - Skip note    Space Skip beat",
            Fingers(Hand::Right) => "p i m a c    - Skip note    Space Skip beat",
            Picking => "Tab switches alternate / economy. Add up for an upstroke.",
            Pattern(Step::Golpe) => "f Finger    t Thumb    Space Clear",
            Pattern(Step::Wah) => "o On    c Off    Space Clear",
            Pattern(Step::Slap) => "s Slap    p Pop    Space Clear",
            Pattern(_) => "d Down    u Up    Space Clear",
            Bar => "Enter bar number",
            Section | SelectSection => "Enter section letter or name",
            Append | Insert => "Enter 1–256 bars",
            Key => "Enter key, e.g. G maj or Bb min",
            Meter => "Enter meter, e.g. 6/8",
            SelectBars => "Enter bars, e.g. 2-4",
            Chord => "Enter chord, e.g. Am7",
            Voice => "Voice 1–4",
            Zoom => "Zoom 10–800%",
            Dynamic => "ppp   pp   p   mp   mf   f   ff   fff",
            Quick(_) => "",
        }
    }
    fn supports_drums(&self) -> bool {
        match self.2 {
            Quick(make) => !crate::drums::unsupported(&make()),
            Pattern(_) | Fingers(_) | Picking | Chord => false,
            _ => true,
        }
    }
    pub fn available(&self, app: &App) -> bool {
        match self.2 {
            Pattern(Step::Golpe) => app.pattern_span(true).is_some(),
            Pattern(_) | Fingers(_) | Picking => app.pattern_span(false).is_some(),
            Dynamic => app.sounding_beats().next().is_some(),
            Chord => !app.drums() && app.selected.is_some(),
            Quick(msg) => {
                let msg = msg();
                if app.drums() && crate::drums::unsupported(&msg) {
                    return false;
                }
                match msg {
                    Msg::Fermata => crate::fermata::Editor::open(app).is_some(),
                    Msg::SustainPedal => app.pedal_target().is_some(),
                    Msg::BodyHit(hit) => hit.state(app).is_some(),
                    Msg::Bend => app.selected.is_some_and(|n| {
                        app.doc
                            .beat(n)
                            .note_on_string(n.string)
                            .is_some_and(|n| !n.dead)
                    }),
                    Msg::Whammy | Msg::Tremolo | Msg::Tool(Tool::Fade(_) | Tool::Resonance(_)) => {
                        app.sounding_beats().next().is_some()
                    }
                    Msg::Tool(_) | Msg::Tie | Msg::TieBeat => app.selected.is_some(),
                    _ => true,
                }
            }
            _ => true,
        }
    }
    fn execute(&self, app: &mut App, arg: &str) -> Result<Option<Msg>, &'static str> {
        let value = arg.trim();
        let bar = |s: &str| {
            s.trim()
                .parse::<usize>()
                .ok()
                .filter(|&i| i > 0 && i <= app.doc.score.master_bars.len())
                .map(|i| i - 1)
                .ok_or("Bar outside score")
        };
        Ok(Some(match self.2 {
            Quick(action) if value.is_empty() => action(),
            Quick(_) => return Err("No arguments allowed"),
            Bar => Msg::GoToBar(bar(value)?),
            Section | SelectSection => {
                let bars = &app.doc.score.master_bars;
                let first = bars
                    .iter()
                    .position(|b| {
                        b.marker.as_ref().is_some_and(|m| {
                            m.letter.eq_ignore_ascii_case(value)
                                || m.title.eq_ignore_ascii_case(value)
                        })
                    })
                    .filter(|_| !value.is_empty())
                    .ok_or("Section not found")?;
                if matches!(self.2, Section) {
                    Msg::GoToBar(first)
                } else {
                    let len = bars[first + 1..]
                        .iter()
                        .take_while(|b| b.marker.is_none())
                        .count();
                    Msg::SelectBars(first, first + len)
                }
            }
            Append | Insert => {
                let count = value
                    .parse()
                    .ok()
                    .filter(|v| (1..=256).contains(v))
                    .ok_or(self.hint())?;
                let at = if matches!(self.2, Append) {
                    app.doc.score.master_bars.len()
                } else {
                    app.bar()
                };
                let from = app.selected.unwrap_or_else(|| app.bar_start(app.bar()));
                let change = app.doc.insert_blank_bars(from, at, count)?;
                app.edit(crate::Change::Bar(Box::new(change)));
                return Ok(None);
            }
            Key => {
                let name = value.replace('♭', "b").replace('♯', "#");
                let (tonic, minor) = match name.split_once(' ') {
                    Some((root, "min")) => (root, true),
                    Some((root, "maj")) => (root, false),
                    Some(_) => return Err(self.hint()),
                    None => (name.strip_suffix('m').unwrap_or(&name), name.ends_with('m')),
                };
                let key = (-7..=7)
                    .map(|accidentals| cecilia_core::KeySignature { accidentals, minor })
                    .find(|k| k.name().trim_end_matches('m') == tonic)
                    .ok_or(self.hint())?;
                app.set_key(key);
                return Ok(None);
            }
            Meter => {
                let (n, d) = value.split_once('/').ok_or(self.hint())?;
                let numerator = n
                    .parse()
                    .ok()
                    .filter(|v| (1..=22).contains(v))
                    .ok_or(self.hint())?;
                let denominator = d
                    .parse()
                    .ok()
                    .filter(|v| [1, 2, 4, 8, 16, 32].contains(v))
                    .ok_or(self.hint())?;
                app.change_meter(
                    cecilia_core::TimeSignature {
                        numerator,
                        denominator,
                    },
                    true,
                );
                return Ok(None);
            }
            SelectBars => {
                let (a, b) = value.split_once('-').unwrap_or((value, value));
                Msg::SelectBars(bar(a)?, bar(b)?)
            }
            Voice => Msg::Voice(
                value
                    .parse::<usize>()
                    .ok()
                    .filter(|v| (1..=4).contains(v))
                    .ok_or(self.hint())?
                    - 1,
            ),
            Zoom => Msg::Zoom(
                value
                    .trim_end_matches('%')
                    .parse()
                    .ok()
                    .filter(|v| (10..=800).contains(v))
                    .ok_or(self.hint())?,
            ),
            Dynamic => Msg::Tool(Tool::Dynamic(dynamic(value).ok_or(self.hint())?)),
            Chord => {
                let f = chord::parse(value).ok_or(self.hint())?;
                let mut ed =
                    chord::Editor::open(app, app.selected.ok_or("Select a beat first")?, false);
                ed.update(chord::Action::Build(f), app);
                if !ed.warning.is_empty() || !ed.commit(app, false) {
                    return Err("Unable to apply chord");
                }
                return Ok(None);
            }
            Fingers(hand) => {
                hand.pattern(app, arg)?;
                return Ok(None);
            }
            Picking => {
                let mode = value.to_ascii_lowercase();
                let (mode, up) = match mode.split_once(' ') {
                    Some((mode, "up")) => (mode, true),
                    Some((mode, "down")) => (mode, false),
                    Some(_) => return Err(self.hint()),
                    None => (mode.as_str(), false),
                };
                let economy = match mode {
                    "alternate" => false,
                    "economy" => true,
                    _ => return Err(self.hint()),
                };
                let (first, last) = app.pattern_span(false).ok_or("Select a note")?;
                app.edit_through(first, last, stroke::picking(economy, up));
                return Ok(None);
            }
            Pattern(kind) => {
                let letters = match kind {
                    Step::Golpe => "ft ",
                    Step::Wah => "oc ",
                    Step::Slap => "sp ",
                    _ => "ud ",
                };
                let pattern = arg.to_ascii_lowercase();
                if pattern.is_empty() || !pattern.chars().all(|c| letters.contains(c)) {
                    return Err(self.hint());
                }
                let (first, last) = app
                    .pattern_span(kind == Step::Golpe)
                    .ok_or("Select a beat first")?;
                let mut steps = pattern.bytes().cycle();
                app.edit_through(first, last, |b| {
                    if b.empty || (kind != Step::Golpe && b.notes.is_empty()) {
                        return;
                    }
                    let c = steps.next().unwrap();
                    match kind {
                        Step::Golpe => {
                            b.effects.golpe = match c {
                                b'f' => Some(cecilia_core::Golpe::Finger),
                                b't' => Some(cecilia_core::Golpe::Thumb),
                                _ => None,
                            }
                        }
                        Step::Wah => {
                            b.effects.wah = match c {
                                b'o' => Some(Wah::OPEN),
                                b'c' => Some(Wah::CLOSED),
                                _ => None,
                            }
                        }
                        Step::Slap => {
                            b.effects.slap = match c {
                                b's' => Slap::Slap,
                                b'p' => Slap::Pop,
                                _ if b.effects.slap == Slap::Tap => Slap::Tap,
                                _ => Slap::None,
                            }
                        }
                        Step::Pick => {
                            b.effects.pick_stroke = match c {
                                b'd' => StrokeDirection::Down,
                                b'u' => StrokeDirection::Up,
                                _ => StrokeDirection::None,
                            }
                        }
                        Step::Brush | Step::Arpeggio => {
                            let arp = kind == Step::Arpeggio;
                            let old = stroke::current(b).filter(|(g, _)| g.arpeggio == arp);
                            if c == b' ' {
                                if old.is_some() {
                                    stroke::set(b, None);
                                }
                            } else {
                                let gesture = stroke::Gesture::new(c == b'd', arp);
                                let timing = old.map_or_else(
                                    || stroke::Editor::new(b, gesture, None).timing(),
                                    |(_, t)| t,
                                );
                                stroke::set(b, Some((gesture, timing)));
                            }
                        }
                    }
                });
                return Ok(None);
            }
        }))
    }
}

#[derive(Default)]
pub struct Palette {
    pub input: Content,
    pub cursor: usize,
    pub error: Option<&'static str>,
    history: usize,
    language: crate::locale::Language,
    drums: bool,
}

// Only the first space separates the command. All subsequent spaces are pattern steps.
fn split(line: &str) -> (&str, &str) {
    let line = line.trim_start();
    if let Some(arg) = line.strip_prefix(':') {
        return (":", arg);
    }
    if let Some(arg) = line.strip_prefix('$') {
        return ("$", arg);
    }
    if line.as_bytes().first().is_some_and(u8::is_ascii_digit) && line.contains('/') {
        return ("4/4", line);
    }
    if let Some(arg) = line.strip_prefix('>') {
        // Uppercase F is a chord. Lowercase f is forte.
        let name = arg.trim();
        let key = if name.ends_with(" maj") || name.ends_with(" min") {
            "key-signature"
        } else if name != "F" && dynamic(name).is_some() {
            "dynamic"
        } else {
            "chord"
        };
        return (key, arg);
    }
    let line = line.trim_start_matches('@').trim_start();
    line.split_once(' ').unwrap_or((line, ""))
}

impl Palette {
    pub fn new(prefix: &str, language: crate::locale::Language, drums: bool) -> Self {
        let mut p = Self {
            language,
            drums,
            ..Self::default()
        };
        p.fill(prefix);
        p
    }
    fn fill(&mut self, value: &str) {
        self.input = Content::with_text(value);
        self.input.perform(Action::Move(Motion::DocumentEnd));
        self.cursor = 0;
        self.error = None;
    }
    pub fn input(&mut self, action: Action) {
        if action.is_edit() {
            self.cursor = 0;
            self.history = 0;
            self.error = None;
        }
        self.input.perform(action);
    }
    pub fn results(&self) -> Vec<&'static Entry> {
        let line = self.input.text();
        if line.trim().is_empty() {
            return vec![];
        }
        let (key, _) = split(&line);
        let q = key.to_lowercase();
        let mut results: Vec<_> = LIST
            .iter()
            .map(|e| {
                if self.drums && e.0 == "fretboard" {
                    &DRUM_KIT
                } else {
                    e
                }
            })
            .filter(|e| {
                if self.drums && !e.supports_drums() {
                    return false;
                }
                if line.starts_with('@') && !matches!(e.2, Quick(_)) {
                    return false;
                }
                q == "?"
                    || e.0.contains(&q)
                    || e.1.to_lowercase().contains(&q)
                    || self.language.tr(e.1).to_lowercase().contains(&q)
                    || (e.0 == "dynamic" && dynamic(key).is_some())
            })
            .collect();
        results.sort_by_key(|e| {
            if e.0 == q || (e.0 == "dynamic" && dynamic(key).is_some()) {
                0
            } else if e.0.starts_with(&q) {
                1
            } else {
                2
            }
        });
        results
    }
    pub fn browse(&mut self, delta: i8, history: &[String]) {
        self.error = None;
        if self.input.text().is_empty() || self.history != 0 {
            self.history = self
                .history
                .saturating_add_signed(-isize::from(delta))
                .min(history.len());
            self.fill(if self.history == 0 {
                ""
            } else {
                &history[history.len() - self.history]
            });
        } else {
            let len = self.results().len();
            if len > 0 {
                self.cursor =
                    (self.cursor as isize + isize::from(delta)).rem_euclid(len as isize) as usize;
            }
        }
    }
    pub fn submit(
        &mut self,
        app: &mut App,
        history: &mut Vec<String>,
        complete: bool,
    ) -> Option<Option<Msg>> {
        let entries = self.results();
        let item = *entries.get(self.cursor)?;
        if !item.available(app) {
            self.error = Some("Unsupported for this track or selection");
            return None;
        }
        let line = self.input.text();
        let (key, arg) = split(&line);
        let shorthand = item.0 == "dynamic" && dynamic(key).is_some();
        if shorthand && !arg.trim().is_empty() {
            self.error = Some(item.hint());
            return None;
        }
        let arg = if shorthand { key } else { arg };
        if complete
            || (!item.0.eq_ignore_ascii_case(key) && !shorthand)
            || (!item.hint().is_empty() && arg.is_empty())
        {
            let suffix = if !item.hint().is_empty() { " " } else { "" };
            self.history = 0;
            if complete && matches!(item.2, Picking) && key.eq_ignore_ascii_case("picking") {
                self.fill(match arg {
                    "alternate" => "picking economy",
                    "alternate up" => "picking economy up",
                    "economy up" => "picking alternate up",
                    _ => "picking alternate",
                });
            } else if matches!(item.2, Meter) {
                self.fill(if arg.is_empty() { "4/4" } else { arg });
            } else {
                self.fill(&format!("{}{suffix}{arg}", item.0));
            }
            return None;
        }
        match item.execute(app, arg) {
            Ok(msg) => {
                history.retain(|old| old != &line);
                if history.len() == 40 {
                    history.remove(0);
                }
                history.push(line);
                Some(msg)
            }
            Err(e) => {
                self.error = Some(e);
                None
            }
        }
    }
}
