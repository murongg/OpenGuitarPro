use crate::clipboard::{Clip, Options};
use crate::{App, Change, Document, Instrument, Msg};
use iced::{Subscription, Task};
use rfd::FileDialog;

pub struct TrackDialog {
    pub new_score: bool,
    pub instrument: Instrument,
    pub name: String,
    pub short_name: String,
    pub color: cecilia_core::Color,
}

pub enum Dialog {
    Picture(Box<crate::picture::Editor>),
    Midi(Box<crate::midi::Editor>),
    Settings(crate::preferences::Page, Option<String>),
    Fermata(crate::fermata::Editor),
    Marks(crate::marks::Editor),
    Commands(Box<crate::commands::Palette>),
    Loading(iced::widget::Id),
    Practice(crate::practice::Settings, Option<&'static str>),
    Simile(crate::simile::Edit),
    BeatText(Box<crate::beat_text::Editor>),
    Scales(crate::scales::Browser),
    AutoPosition(crate::assistant::Scope),
    Resonance(crate::resonance::Editor),
    Hairpin(crate::dynamics::Editor),
    Transpose(crate::transpose::Editor),
    Tuning(Box<crate::tuning::Editor>),
    Ornament(crate::ornament::Editor),
    Stroke(crate::stroke::Editor),
    Tuplet([String; 2]),
    Feel(cecilia_core::TripletFeel),
    Tempo(crate::tempo::Editor),
    Paste(Options),
    Bend(crate::bend::Editor),
    Stylesheet(Box<crate::paper::Editor>),
    Fingering(crate::fingering::Editor),
    Harmonic(crate::harmonics::Editor),
    Length(Option<crate::voices::LengthIssue>),
    Lyrics(Box<crate::lyrics::Editor>),
    Track(TrackDialog),
    TrackMenu(usize),
    Equalizer(usize, crate::Levels),
    TrackInfo(crate::tracks::Info),
    DeleteTrack {
        index: usize,
        focus: usize,
        name: String,
    },
    Chord(Box<crate::chord::Editor>),
    Repeat(u8),
    Endings(u8),
    Directions(crate::directions::Editor),
    Marker {
        title: String,
        letter: String,
        existing: bool,
    },
    Key {
        value: cecilia_core::KeySignature,
        concert: bool,
    },
    Meter {
        value: cecilia_core::TimeSignature,
        through: bool,
    },
}

pub struct Studio {
    pub preferences: crate::preferences::Preferences,
    pub(crate) preferences_path: Option<std::path::PathBuf>,
    pub(crate) saving_drafts: bool,
    command_history: Vec<String>,
    last_strokes: [Option<cecilia_core::StrokeTiming>; 2],
    clipboard: Option<Clip>,
    paste: Options,
    pub dialog: Option<Dialog>,
    pub home: Option<String>,
    pub tabs: Vec<App>,
    pub active: usize,
    pub mixer_scroll: f32,
    pub monitor: Option<cecilia_audio::Player>,
    pub tuning_monitor: bool,
}

impl Studio {
    pub fn new() -> Self {
        Self {
            preferences: Default::default(),
            preferences_path: None,
            saving_drafts: false,
            command_history: vec![],
            last_strokes: [None; 2],
            clipboard: None,
            paste: Options::SPECIAL,
            dialog: None,
            home: None,
            tabs: vec![App::new()],
            active: 0,
            mixer_scroll: 0.,
            monitor: None,
            tuning_monitor: false,
        }
    }
    pub fn current(&self) -> &App {
        &self.tabs[self.active]
    }
    pub fn subscription(&self) -> Subscription<Msg> {
        Subscription::batch([
            iced::time::every(std::time::Duration::from_secs(
                self.preferences.autosave_seconds,
            ))
            .map(|_| Msg::Autosave),
            // Audition runs without the transport clock. Refresh until the last string ends.
            if self.previewing_tuning() {
                iced::time::every(std::time::Duration::from_millis(100)).map(|_| Msg::Tick)
            } else {
                Subscription::none()
            },
            self.current().subscription(match &self.dialog {
                Some(Dialog::Fingering(ed)) => Some(ed.hand),
                _ => None,
            }),
        ])
    }
    pub(crate) fn open_path(&mut self, path: &std::path::Path) {
        if path
            .extension()
            .is_some_and(|ext| crate::MIDI.iter().any(|e| ext.eq_ignore_ascii_case(e)))
        {
            self.stop_monitor();
            let app = &mut self.tabs[self.active];
            app.pause();
            app.end_listen();
            match crate::midi::Editor::open(path, app) {
                Ok(ed) => self.dialog = Some(Dialog::Midi(Box::new(ed))),
                Err(e) => app.status = format!("Cannot open · {e}"),
            }
            return;
        }
        match Document::open(path) {
            Ok(doc) => {
                let copy = !doc.can_update();
                self.add(doc);
                if copy {
                    let status = &mut self.tabs[self.active].status;
                    if !status.is_empty() {
                        status.push_str(" · ")
                    }
                    status.push_str("Protected file. Save a copy. GP7 may omit sounds and layout.");
                }
            }
            Err(e) => self.tabs[self.active].status = format!("Cannot open · {e}"),
        }
    }
    pub fn add(&mut self, doc: Document) {
        self.stop_monitor();
        self.tabs[self.active].end_listen();
        self.tabs[self.active].pause();
        self.active = self.tabs.len();
        let mut tab = App::with_doc(doc);
        self.preferences.initialize(&mut tab);
        self.tabs.push(tab);
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match (&mut self.dialog, &msg) {
            (None, Msg::Settings) => {
                self.dialog = Some(Dialog::Settings(crate::preferences::Page::Appearance, None));
                return Task::none();
            }
            (Some(Dialog::Settings(page, _)), Msg::SettingsPage(next)) => {
                *page = *next;
                return Task::none();
            }
            (Some(Dialog::Settings(page, _)), Msg::Preferences(next)) => {
                let page = *page;
                self.preferences = *next;
                for app in &mut self.tabs {
                    app.fret_ms = next.fret_ms;
                    app.language = next.language;
                }
                let error = self
                    .save_preferences()
                    .err()
                    .map(|e| format!("Settings not saved · {e}"));
                self.dialog = Some(Dialog::Settings(page, error));
                return Task::none();
            }
            (_, Msg::Settings | Msg::SettingsPage(_) | Msg::Preferences(_)) => return Task::none(),
            _ => {}
        }
        if let Msg::OpenPath(path) = msg {
            if self.dialog.is_none() {
                self.home = None;
                self.open_path(&path);
            } else {
                self.tabs[self.active].status = "Close the dialog before opening a score".into();
            }
            return Task::none();
        }
        if let Msg::ZoomFrame(now) = msg {
            return self.tabs[self.active].zoom_frame(now);
        }
        if self.dialog.is_none() {
            if matches!(msg, Msg::Home) {
                if self.home.take().is_none() {
                    let app = &mut self.tabs[self.active];
                    app.pause();
                    app.end_listen();
                    self.home = Some(String::new());
                }
                return Task::none();
            }
            if let Some(search) = &mut self.home {
                match msg {
                    Msg::HomeSearch(query) => *search = query,
                    Msg::Cancel => self.home = None,
                    Msg::New
                    | Msg::Tab(_)
                    | Msg::Open
                    | Msg::ImportMusicXml
                    | Msg::ImportMidi
                    | Msg::Close => {
                        self.home = None;
                        return self.update(msg);
                    }
                    _ => {}
                }
                return Task::none();
            }
        }
        if matches!(msg, Msg::HomeSearch(_)) {
            return Task::none();
        }
        if let Msg::Magnify(point, delta) = msg {
            let a = self.current();
            if self.dialog.is_some() || !a.score_bounds.get().contains(point) || !delta.is_finite()
            {
                return Task::none();
            }
            // High resolution gestures often move by less than one percentage point per event.
            let exact =
                ((f32::from(a.doc.zoom) + a.zoom_remainder) * (1. + delta)).clamp(10., 800.);
            let zoom = exact.round() as u16;
            let task = if zoom != a.doc.zoom {
                self.update(Msg::Zoom(zoom))
            } else {
                Task::none()
            };
            self.tabs[self.active].zoom_remainder = exact - f32::from(zoom);
            return task;
        }
        if let Msg::MixerScroll(y) = msg {
            self.mixer_scroll = y;
            return Task::none();
        }
        if matches!(msg, Msg::Resize) {
            return Task::batch([self.current().reveal_staff(), self.current().reveal_track()]);
        }
        let before = (
            self.active,
            self.current().page,
            self.current().sheet_target(),
        );
        let reposition = matches!(
            msg,
            Msg::Multitrack
                | Msg::Track(_)
                | Msg::StepTrack(_)
                | Msg::GoToBar(_)
                | Msg::NextMarker(_)
                | Msg::Backing(crate::backing::Action::Toggle)
                | Msg::Decoded(..)
                | Msg::Manage(..)
                | Msg::Zoom(_)
                | Msg::ZoomStep(_)
                | Msg::Visibility(_)
                | Msg::Notation(_)
                | Msg::StackNumbers(_)
                | Msg::Diagrams(_)
                | Msg::DiagramSizing(_)
                | Msg::HeaderChord(_)
                | Msg::ScoreView(_)
                | Msg::Design(crate::design::Action::Toggle)
                | Msg::Panel(_)
                | Msg::Instrument(_)
                | Msg::Inspector(_)
                | Msg::ToggleInspector(_)
                | Msg::Page(_)
                | Msg::Cell(..)
                | Msg::Bar(_)
                | Msg::Seek(_)
                | Msg::Timeline(
                    crate::timeline::Action::Resume | crate::timeline::Action::Locate { .. }
                )
                | Msg::Listen(_)
                | Msg::Toggle
                | Msg::FocusInfo(_)
        );
        let picked = matches!(
            msg,
            Msg::Pick(_)
                | Msg::NumberPick(_)
                | Msg::StaffPick(..)
                | Msg::Extend(_)
                | Msg::ResizeSpan(..)
        );
        let track = self.current().doc.track;
        let panel = self.current().panels[1];
        let mut task = self.dispatch(msg);
        let a = self.current();
        if a.panels[1] && (!panel || track != a.doc.track || before.0 != self.active) {
            task = Task::batch([task, a.reveal_track()]);
        }
        if !picked && (reposition || before != (self.active, a.page, a.sheet_target())) {
            Task::batch([task, a.reveal_staff()])
        } else {
            task
        }
    }

    fn dispatch(&mut self, msg: Msg) -> Task<Msg> {
        let app = &mut self.tabs[self.active];
        if !matches!(msg, Msg::Digit(_) | Msg::Tick) && app.drums() {
            app.pending = None;
        }
        // A cancelled job can finish while another tab or another import is active.
        if let Msg::Decoded(id, result) = msg {
            if matches!(&self.dialog,Some(Dialog::Loading(active)) if *active==id) {
                self.dialog = None;
                match result {
                    Ok(import) => app.attach(*import),
                    Err(error) => app.status = error,
                }
            }
            return Task::none();
        }
        if let Some(dialog) = &mut self.dialog {
            match (dialog, msg) {
                (Dialog::Commands(p), Msg::TextInput(action)) => p.input(action),
                (Dialog::Commands(p), Msg::String(delta)) => {
                    p.browse(delta, &self.command_history);
                    return iced::widget::operation::focus("commands");
                }
                (
                    Dialog::Commands(p),
                    action @ (Msg::NextField(_) | Msg::Create | Msg::CommandAt(_)),
                ) => {
                    if let Msg::CommandAt(i) = action {
                        p.cursor = i;
                    }
                    if let Some(next) = p.submit(
                        app,
                        &mut self.command_history,
                        matches!(action, Msg::NextField(_)),
                    ) {
                        self.dialog = None;
                        if let Some(msg) = next {
                            return self.update(msg);
                        }
                    } else {
                        return iced::widget::operation::focus("commands");
                    }
                }
                (Dialog::Settings(..), Msg::Create) => self.dialog = None,
                (Dialog::Settings(..) | Dialog::Practice(_, _), Msg::Tick) => app.tick(),
                (Dialog::Practice(settings, warning), Msg::PracticeSettings(next)) => {
                    *settings = next;
                    *warning = None;
                }
                (Dialog::Practice(settings, warning), Msg::Create) => {
                    match app.apply_practice(*settings) {
                        Ok(()) => self.dialog = None,
                        Err(e) => *warning = Some(e),
                    }
                }
                (Dialog::Simile(_), Msg::Create) => {
                    if let Some(Dialog::Simile(change)) = self.dialog.take() {
                        app.edit(Change::Simile(change));
                    }
                }
                (Dialog::Scales(ed), Msg::Scale(action)) => {
                    if ed.update(app, action) {
                        self.dialog = None;
                    }
                }
                (Dialog::Picture(ed), Msg::PictureDone(result)) if ed.busy => match result {
                    Ok(_) => {
                        app.status = format!("Images exported · {}", ed.folder.display());
                        self.dialog = None;
                    }
                    Err(e) => {
                        ed.busy = false;
                        ed.error = Some(e);
                    }
                },
                (Dialog::Picture(ed), _) if ed.busy => {}
                (Dialog::Picture(ed), Msg::Picture(action)) => ed.update(action),
                (
                    Dialog::Stylesheet(_)
                    | Dialog::Picture(_)
                    | Dialog::TrackInfo(_)
                    | Dialog::Track(_),
                    Msg::NextField(reverse),
                ) => {
                    use iced::widget::operation;
                    return if reverse {
                        operation::focus_previous()
                    } else {
                        operation::focus_next()
                    };
                }
                (Dialog::Picture(ed), Msg::Create) => {
                    ed.busy = true;
                    ed.error = None;
                    let job = ed.clone();
                    return Task::perform(async move { job.export() }, Msg::PictureDone);
                }
                (Dialog::Midi(ed), Msg::Midi(action)) => ed.update(action, app),
                (Dialog::Midi(ed), Msg::Create) => match ed.commit(app) {
                    Ok(doc) => {
                        self.dialog = None;
                        if let Some(doc) = doc {
                            self.add(doc);
                            self.tabs[self.active].saved = None;
                            self.tabs[self.active].revision += 1;
                        }
                    }
                    Err(e) => ed.warning = Some(e),
                },
                (Dialog::AutoPosition(scope), Msg::Scope(action)) => scope.update(action),
                (Dialog::AutoPosition(scope), Msg::Create) => {
                    match crate::positioning::commit(app, scope) {
                        Ok(()) => self.dialog = None,
                        Err(message) => scope.warning = Some(message),
                    }
                }
                (Dialog::Resonance(ed), Msg::Scope(action)) => ed.scope.update(action),
                (Dialog::Resonance(ed), Msg::Resonance(action)) => ed.update(action),
                (Dialog::Resonance(ed), Msg::Create) => match ed.commit(app) {
                    Ok(()) => self.dialog = None,
                    Err(message) => ed.scope.warning = Some(message),
                },
                (Dialog::Hairpin(ed), Msg::TargetDynamic(v)) if ed.accepts(v) => ed.to = Some(v),
                (Dialog::Hairpin(ed), Msg::Create) => {
                    ed.commit(app);
                    self.dialog = None;
                }
                (Dialog::Hairpin(ed), Msg::RemoveHairpin) if ed.existing => {
                    app.edit_beats(|b| b.effects.hairpin = None);
                    self.dialog = None;
                }
                (Dialog::Transpose(ed), Msg::TransposeOptions(opt)) => {
                    ed.options = opt;
                    ed.warning.clear();
                }
                (Dialog::Transpose(ed), Msg::Create) => match ed.options.commit(app) {
                    Ok(()) => self.dialog = None,
                    Err(message) => ed.warning = message,
                },
                (Dialog::Tuning(ed), Msg::Tune(action)) => {
                    let opening = matches!(action, crate::tuning::Action::Manage(_));
                    if ed.update(action, app) {
                        self.dialog = None;
                    } else if opening
                        && ed
                            .library
                            .prompt
                            .is_some_and(|p| p != crate::tuning::Operation::Delete)
                    {
                        return iced::widget::operation::focus("tuning-name");
                    }
                }
                (Dialog::Tuning(ed), Msg::Cancel) if ed.library.prompt.is_some() => {
                    ed.library.prompt = None;
                    ed.warning.clear();
                }
                (Dialog::Tuning(ed), Msg::Create) if ed.library.prompt.is_some() => {
                    ed.update(crate::tuning::Action::Confirm, app);
                }
                (Dialog::Tuning(ed), Msg::Create) => {
                    if ed.update(crate::tuning::Action::Keep, app) {
                        self.dialog = None;
                    }
                }
                (Dialog::Ornament(e), Msg::TrillFret(value)) => {
                    if let Some(f) = &mut e.trill {
                        f.value = value;
                    }
                }
                (Dialog::Ornament(e), Msg::String(step)) => {
                    if let Some(f) = &mut e.trill {
                        f.value = f.step(-step).to_string();
                    }
                }
                (Dialog::Ornament(e), Msg::OrnamentSpeed(value)) if e.speeds().contains(&value) => {
                    e.speed = value
                }
                (Dialog::Ornament(e), action @ (Msg::Create | Msg::RemoveOrnament)) => {
                    let remove = matches!(action, Msg::RemoveOrnament);
                    if (remove && e.existing) || (!remove && e.valid()) {
                        e.commit(app, remove);
                        self.dialog = None;
                    }
                }
                (Dialog::Fermata(e), Msg::HoldKind(k)) => e.mark.kind = k,
                (Dialog::Fermata(e), Msg::HoldPercent(v)) => {
                    e.mark.length = f64::from(v.min(100)) / 100.
                }
                (Dialog::Fermata(e), m @ (Msg::Create | Msg::RemoveFermata)) => {
                    e.commit(app, matches!(m, Msg::RemoveFermata));
                    self.dialog = None;
                }
                (Dialog::Marks(e), m @ (Msg::Create | Msg::Mark(crate::marks::Action::Remove))) => {
                    e.commit(app, !matches!(m, Msg::Create));
                    self.dialog = None;
                }
                (Dialog::Marks(e), Msg::Mark(action)) => e.update(action),
                (Dialog::Stroke(e), Msg::StrokeTicks(t)) => e.ticks = t.clamp(30, e.limit),
                (Dialog::Stroke(e), Msg::StrokeStart(v)) => e.start = v.min(100),
                (Dialog::Stroke(e), Msg::Create) => {
                    self.last_strokes[e.gesture.arpeggio as usize] = Some(e.timing());
                    app.apply_stroke(Some(e));
                    self.dialog = None;
                }
                (Dialog::Stroke(e), Msg::RemoveStroke) if e.existing => {
                    app.apply_stroke(None);
                    self.dialog = None;
                }
                (Dialog::Feel(feel), Msg::SetFeel(value)) => *feel = value,
                (Dialog::Feel(feel), Msg::Create) => {
                    app.set_feel(*feel);
                    self.dialog = None;
                }
                (Dialog::Tuplet(_), Msg::NextField(_)) => {
                    use iced::widget::operation::{focus, is_focused, select_all};
                    return is_focused("enters").then(|first| {
                        let next = if first { "times" } else { "enters" };
                        focus(next).chain(select_all(next))
                    });
                }
                (Dialog::Tuplet(values), Msg::Ratio(i, v))
                    if i < 2 && v.len() <= 3 && v.bytes().all(|c| c.is_ascii_digit()) =>
                {
                    values[i] = v
                }
                (Dialog::Tuplet(values), Msg::Create) => {
                    if let Some(ratio) = crate::rhythm::ratio(values) {
                        app.set_tuplet(Some(ratio));
                        self.dialog = None;
                    }
                }
                (Dialog::Tuplet(_), Msg::RemoveTuplet) => {
                    app.set_tuplet(None);
                    self.dialog = None;
                }
                (Dialog::Tempo(ed), Msg::TempoEdit(action @ crate::tempo::Action::Lane(..))) => {
                    ed.update(action);
                    return ed.focus_curve();
                }
                (Dialog::Tempo(ed), Msg::TempoEdit(action)) => ed.update(action),
                (Dialog::Tempo(ed), Msg::String(dir)) => {
                    ed.update(crate::tempo::Action::Step(dir < 0))
                }
                (Dialog::Tempo(ed), Msg::Delete) => ed.update(crate::tempo::Action::Remove),
                (Dialog::Tempo(ed), action @ (Msg::Create | Msg::ApplyTempo))
                    if ed.valid() && !ed.needs_endpoint() =>
                {
                    ed.commit(app);
                    if matches!(action, Msg::Create) {
                        self.dialog = None;
                    }
                }
                (Dialog::Paste(opt), Msg::PasteOptions(value)) => *opt = value,
                (Dialog::Paste(opt), Msg::Create) => {
                    if let Some(clip) = &self.clipboard {
                        app.status = app.paste_beats(clip, *opt).err().unwrap_or_default().into();
                        if app.status.is_empty() {
                            self.paste = *opt;
                        }
                    }
                    self.dialog = None;
                }
                (Dialog::Length(issue), Msg::Create) => {
                    if let Some(issue) = issue {
                        let part = &app.doc.score.tracks[issue.track];
                        if crate::tracks::editable(part) {
                            app.doc.switch(issue.track);
                            app.doc.active_voice = issue.voice;
                            let n = app.bar_start(issue.bar);
                            app.focus_note(n);
                        }
                    }
                    self.dialog = None;
                }
                (Dialog::BeatText(ed), Msg::TextInput(action)) => ed.input(action),
                (Dialog::BeatText(ed), action @ (Msg::Undo | Msg::Redo)) => {
                    ed.restore(matches!(action, Msg::Redo));
                    return iced::widget::operation::focus("beat-text");
                }
                (Dialog::BeatText(ed), action @ (Msg::Create | Msg::RemoveText)) => {
                    ed.commit(app, matches!(action, Msg::RemoveText));
                    self.dialog = None;
                }
                (Dialog::Lyrics(ed), Msg::LyricInput(action)) => {
                    if action.is_edit() {
                        ed.remember();
                    }
                    ed.content.perform(action);
                }
                (Dialog::Lyrics(ed), action @ (Msg::Undo | Msg::Redo)) => {
                    ed.restore(matches!(action, Msg::Redo));
                    return iced::widget::operation::focus("lyrics");
                }
                (Dialog::Lyrics(ed), Msg::Verse(row @ 0..5)) => {
                    ed.select(row);
                    return iced::widget::operation::focus("lyrics");
                }
                (Dialog::Lyrics(ed), Msg::LyricStart(bar)) if bar < ed.bars => {
                    ed.remember();
                    ed.lines[ed.row].start_bar = bar
                }
                (Dialog::Lyrics(ed), Msg::ShowLyrics(show)) => ed.show = show,
                (Dialog::Lyrics(ed), Msg::Create) => {
                    ed.commit(app);
                    self.dialog = None;
                }
                (Dialog::Bend(ed), Msg::BendEdit(action)) => ed.update(action),
                (Dialog::Bend(ed), action @ (Msg::Create | Msg::RemoveBend)) => {
                    ed.commit(app, matches!(action, Msg::RemoveBend));
                    self.dialog = None;
                }
                (Dialog::Stylesheet(ed), Msg::FingerStyle(next)) => {
                    ed.tab = crate::paper::Tab::Fingers;
                    ed.fingers = next;
                }
                (
                    Dialog::Stylesheet(ed),
                    action @ (Msg::Create | Msg::Paper(crate::paper::Action::Apply)),
                ) => {
                    if ed.commit(app) && matches!(action, Msg::Create) {
                        self.dialog = None;
                    }
                }
                (Dialog::Stylesheet(ed), Msg::Paper(action)) => ed.update(action, app),
                (Dialog::Fingering(ed), Msg::Finger(i)) => ed.select(Some(i)),
                (Dialog::Fingering(ed), Msg::Delete) => ed.select(None),
                (Dialog::Fingering(ed), Msg::Create) => {
                    ed.commit(app);
                    self.dialog = None;
                }
                (Dialog::Harmonic(ed), Msg::SetHarmonic(h)) => ed.value = h,
                (Dialog::Harmonic(ed), action @ (Msg::Create | Msg::RemoveHarmonic)) => {
                    ed.commit(app, matches!(action, Msg::RemoveHarmonic));
                    self.dialog = None;
                }
                (Dialog::Chord(ed), Msg::Diagram(action)) => {
                    if ed.update(action, app) {
                        self.dialog = None;
                    }
                }
                (Dialog::Chord(ed), Msg::Create) => {
                    if ed.commit(app, false) {
                        self.dialog = None;
                    }
                }
                (Dialog::Repeat(times), Msg::Times(n @ 2..=99)) => *times = n,
                (Dialog::Repeat(times), Msg::Create) => {
                    app.notation(|b| b.repeat_end = Some(*times));
                    self.dialog = None;
                }
                (Dialog::Directions(editor), Msg::Direction(sign)) => {
                    editor.toggle(sign, &app.doc.score)
                }
                (Dialog::Directions(editor), Msg::Create) => {
                    app.notation(|b| b.directions.clone_from(&editor.signs));
                    self.dialog = None;
                }
                (Dialog::Endings(mask), Msg::Ending(n @ 1..=8)) => *mask ^= 1 << (n - 1),
                (Dialog::Endings(mask), Msg::Create) => {
                    app.notation(|b| b.alternate_endings = *mask);
                    self.dialog = None;
                }
                (Dialog::Marker { title, .. }, Msg::MarkerText(value)) => *title = value,
                (Dialog::Marker { letter, .. }, Msg::Letter(value)) => *letter = value,
                (Dialog::Marker { .. }, Msg::RemoveMarker) => {
                    app.notation(|b| b.marker = None);
                    self.dialog = None;
                }
                (Dialog::Marker { title, letter, .. }, Msg::Create) => {
                    if !title.trim().is_empty() || !letter.is_empty() {
                        app.notation(|b| {
                            b.marker = Some(cecilia_core::Marker {
                                title: title.trim().into(),
                                letter: letter.clone(),
                                color: b.marker.as_ref().map(|m| m.color).unwrap_or_default(),
                            })
                        });
                        self.dialog = None;
                    }
                }
                (Dialog::Key { value, .. }, Msg::SetKey(k))
                    if (-7..=7).contains(&k.accidentals) =>
                {
                    *value = k
                }
                (Dialog::Key { concert, .. }, Msg::Concert(on)) => *concert = on,
                (Dialog::Key { value, concert }, Msg::Create) => {
                    app.set_key(*value);
                    app.concert(*concert);
                    self.dialog = None;
                }
                (Dialog::Meter { value, .. }, Msg::Signature(m))
                    if (1..=22).contains(&m.numerator)
                        && [1, 2, 4, 8, 16, 32].contains(&m.denominator) =>
                {
                    *value = m
                }
                (Dialog::Meter { through, .. }, Msg::Through(v)) => *through = v,
                (Dialog::Meter { value, through }, Msg::Create) => {
                    app.change_meter(*value, *through);
                    self.dialog = None;
                }
                (Dialog::Equalizer(..), msg @ (Msg::Tick | Msg::Toggle)) => return app.update(msg),
                (Dialog::Equalizer(i, _), Msg::SetEqualizer(mut eq)) => {
                    eq.knobs = eq.knobs.map(|v| v.clamp(-1000, 1000));
                    let mut levels = crate::Levels::from(&app.doc.score.tracks[*i]);
                    if levels.equalizer != eq {
                        levels.equalizer = eq;
                        app.exchange(Change::Mixer(*i, levels));
                    }
                }
                (
                    Dialog::Equalizer(i, original),
                    msg @ (Msg::Create | Msg::Cancel | Msg::Close),
                ) => {
                    // Preview in the live mixer. A single undo restores the whole popup session.
                    if *original != crate::Levels::from(&app.doc.score.tracks[*i]) {
                        let undo = Change::Mixer(*i, *original);
                        if matches!(msg, Msg::Create) {
                            app.record(undo);
                        } else {
                            app.exchange(undo);
                        }
                    }
                    self.dialog = None;
                }
                (Dialog::TrackMenu(i), Msg::Manage(_, action)) => {
                    self.dialog = app.manage(*i, action)
                }
                (Dialog::TrackMenu(_), Msg::Tick) => app.tick(),
                (Dialog::TrackInfo(info), Msg::TrackName(name)) => info.name = name,
                (Dialog::TrackInfo(info), Msg::ShortName(name)) => info.short_name = name,
                (Dialog::TrackInfo(info), Msg::TrackColor(color)) => {
                    info.color = color;
                    info.display = None;
                }
                (Dialog::TrackInfo(info), Msg::Create) if !info.name.trim().is_empty() => {
                    let Some(Dialog::TrackInfo(mut info)) = self.dialog.take() else {
                        unreachable!()
                    };
                    info.name = info.name.trim().into();
                    info.short_name = info.short_name.trim().into();
                    let t = &app.doc.score.tracks[info.index];
                    if info.name != t.name
                        || info.short_name != t.short_name
                        || info.color != t.color
                        || info.display != t.display_color
                    {
                        app.edit(Change::TrackInfo(info));
                    }
                }
                (Dialog::DeleteTrack { index, focus, .. }, Msg::Create) => {
                    app.delete_track(*index, *focus);
                    self.dialog = None;
                }
                (Dialog::Track(dialog), Msg::Choose(i)) => {
                    if dialog.name == self.preferences.language.tr(dialog.instrument.name()) {
                        dialog.name = self.preferences.language.tr(i.name()).into();
                    }
                    dialog.instrument = i;
                }
                (Dialog::Track(dialog), Msg::TrackName(name)) => dialog.name = name,
                (Dialog::Track(dialog), Msg::ShortName(name)) => dialog.short_name = name,
                (Dialog::Track(dialog), Msg::TrackColor(color)) => dialog.color = color,
                (Dialog::Track(dialog), Msg::Create) => {
                    let mut track = dialog.instrument.track();
                    track.color = dialog.color;
                    track.short_name = dialog.short_name.trim().into();
                    if !dialog.name.trim().is_empty() {
                        track.name = dialog.name.trim().into();
                    }
                    if dialog.new_score {
                        self.add(Document::blank(track));
                    } else if let Err(e) = app.doc.prepare_track(&mut track) {
                        app.status = e;
                    } else {
                        crate::tracks::Splice::append(app, track);
                    }
                    self.dialog = None;
                }
                (_, Msg::Cancel | Msg::Close) => self.dialog = None,
                _ => {}
            }
            return Task::none();
        }
        if !matches!(msg, Msg::Listen(_) | Msg::Tick)
            && app.end_listen()
            && matches!(msg, Msg::Cancel)
        {
            return Task::none();
        }
        if app.reject_drum_tool(&msg) {
            return Task::none();
        }
        match msg {
            Msg::ExportPicture(format) => {
                let result = crate::picture::Editor::new(app, format, self.preferences.language);
                app.pause();
                match result {
                    Ok(editor) => {
                        self.dialog = Some(Dialog::Picture(Box::new(editor)));
                        return iced::widget::operation::focus("picture-name");
                    }
                    Err(error) => app.status = error,
                }
            }
            Msg::Picture(_) | Msg::PictureDone(_) => {}
            Msg::Commands(prefix) => {
                app.pause();
                app.pending = None;
                self.dialog = Some(Dialog::Commands(Box::new(crate::commands::Palette::new(
                    prefix,
                    self.preferences.language,
                    app.drums(),
                ))));
                return iced::widget::operation::focus("commands");
            }
            Msg::CommandAt(_) => {}
            Msg::CopyTracks | Msg::CutTracks | Msg::Copy | Msg::Cut => {
                app.pending = None;
                let copied = if matches!(msg, Msg::CopyTracks | Msg::CutTracks) {
                    app.copy_tracks(matches!(msg, Msg::CutTracks))
                } else {
                    app.copy_beats()
                };
                let result = copied.and_then(|clip| {
                    if matches!(msg, Msg::Cut) {
                        app.remove_beats()?;
                    }
                    self.clipboard = Some(clip);
                    Ok(())
                });
                app.status = result.err().unwrap_or_default().into();
            }
            Msg::Paste | Msg::PasteSpecial => {
                app.pending = None;
                app.status.clear();
                if let Some(clip) = &self.clipboard {
                    if matches!(msg, Msg::PasteSpecial) {
                        app.pause();
                        let multi = matches!(clip, Clip::Tracks(..));
                        self.dialog = Some(Dialog::Paste(Options {
                            multi,
                            inline: !multi && self.paste.inline,
                            ..self.paste
                        }));
                    } else if let Err(e) = app.paste_beats(clip, Options::NORMAL) {
                        app.status = e.into();
                    }
                } else {
                    app.status = "Copy or cut first".into();
                }
            }
            Msg::PasteOptions(_) => {}
            Msg::CheckBars => {
                app.pause();
                app.pending = None;
                self.dialog = Some(Dialog::Length(app.doc.first_length_issue()));
            }
            Msg::BeatText(at) => {
                app.pause();
                app.pending = None;
                if let Some(n) = at {
                    if !app.doc.select_staff(n) {
                        return Task::none();
                    }
                    app.focus_note(n);
                } else if app.selected.is_none() {
                    app.step(true);
                }
                if let Some(n) = app.selected.filter(|&n| app.doc.editable(n)) {
                    self.dialog = Some(Dialog::BeatText(Box::new(crate::beat_text::Editor::open(
                        app, n,
                    ))));
                    return iced::widget::operation::focus("beat-text");
                }
                app.status = "Select an editable beat".into();
            }
            Msg::TextInput(_) | Msg::RemoveText => {}
            Msg::Lyrics => {
                app.pause();
                app.pending = None;
                self.dialog = Some(Dialog::Lyrics(Box::new(crate::lyrics::Editor::open(
                    &app.doc,
                ))));
                return iced::widget::operation::focus("lyrics");
            }
            Msg::LyricInput(_) | Msg::Verse(_) | Msg::LyricStart(_) | Msg::ShowLyrics(_) => {}
            Msg::Equalizer(i) => {
                if let Some(t) = app.doc.score.tracks.get(i) {
                    app.pending = None;
                    app.mixing = None;
                    self.dialog = Some(Dialog::Equalizer(i, crate::Levels::from(t)));
                }
            }
            Msg::Practice => {
                app.pending = None;
                self.dialog = Some(Dialog::Practice(app.practice, None));
            }
            Msg::PracticeSettings(_) => {}
            Msg::Tempo | Msg::InsertTempo | Msg::Automation(..) => {
                app.pause();
                app.pending = None;
                let mut ed = crate::tempo::Editor::open(app, matches!(msg, Msg::InsertTempo));
                if let Msg::Automation(kind, track) = msg {
                    ed.update(crate::tempo::Action::Lane(kind, track));
                    ed.insert_here();
                }
                let focus = ed.focus_curve();
                self.dialog = Some(Dialog::Tempo(ed));
                return focus;
            }
            Msg::TempoEdit(_) | Msg::ApplyTempo => {}
            Msg::Whammy | Msg::Bend => {
                app.pause();
                app.pending = None;
                self.dialog = if matches!(msg, Msg::Whammy) {
                    crate::bend::Editor::whammy(app)
                } else {
                    crate::bend::Editor::open(app)
                }
                .map(Dialog::Bend);
                if self.dialog.is_none() {
                    app.status = "Select a pitched note".into();
                }
            }
            Msg::BendEdit(_) | Msg::RemoveBend => {}
            Msg::Stylesheet => {
                app.pause();
                app.pending = None;
                self.dialog = Some(Dialog::Stylesheet(Box::new(crate::paper::Editor::new(
                    &app.doc.score.page,
                    app.doc.score.fingerings,
                ))));
            }
            Msg::FingerStyle(_) | Msg::Paper(_) => {}
            Msg::Fingering(hand) => {
                app.pending = None;
                self.dialog = hand.open(app).map(Dialog::Fingering);
                if self.dialog.is_none() {
                    app.status = "Stop playback and select a note on this string".into();
                }
            }
            Msg::Finger(_) => {}
            Msg::Harmonic => {
                app.pause();
                app.pending = None;
                self.dialog = crate::harmonics::Editor::open(app).map(Dialog::Harmonic);
                if self.dialog.is_none() {
                    app.status = "Select a fretted note without a tie".into();
                }
            }
            Msg::SetHarmonic(_) | Msg::RemoveHarmonic => {}
            Msg::Scales => {
                app.pause();
                app.pending = None;
                self.dialog = Some(Dialog::Scales(crate::scales::Browser::new(
                    &app.instruments,
                )));
            }
            Msg::Scale(_) => {}
            Msg::AutoPosition => {
                app.pause();
                app.pending = None;
                let t = &app.doc.score.tracks[app.doc.track];
                if t.kind == cecilia_core::TrackKind::Fretted {
                    self.dialog = Some(Dialog::AutoPosition(crate::assistant::Scope::new(
                        t.bars.len(),
                        app.playback_span().is_some(),
                    )));
                } else {
                    app.status = "Automatic positioning requires a fretted instrument".into();
                }
            }
            Msg::Scope(_) => {}
            Msg::ResonanceOptions(kind) => {
                app.pending = None;
                self.dialog = crate::resonance::Editor::open(app, kind).map(Dialog::Resonance);
                if self.dialog.is_none() {
                    app.status = "Stop playback and select a beat on a fretted instrument".into();
                }
            }
            Msg::Resonance(_) => {}
            Msg::Hairpin(kind) => {
                app.pending = None;
                self.dialog = crate::dynamics::Editor::open(app, kind).map(Dialog::Hairpin);
            }
            Msg::TargetDynamic(_) | Msg::RemoveHairpin => {}
            Msg::Transpose => {
                app.pause();
                app.pending = None;
                self.dialog = Some(Dialog::Transpose(crate::transpose::Editor::open(app)));
            }
            Msg::TransposeOptions(_) => {}
            Msg::Tuning => {
                app.pause();
                app.pending = None;
                let t = &app.doc.score.tracks[app.doc.track];
                let mut ed = crate::tuning::Editor::new(t);
                if let Some(path) = &self.preferences_path
                    && let Err(err) = ed.library.load(path)
                {
                    ed.warning = err.into();
                }
                self.dialog = Some(Dialog::Tuning(Box::new(ed)));
            }
            Msg::Tune(_) => {}
            Msg::HeaderChord(index) => {
                if let Some(target) = app.doc.chord_target(index, app.selected) {
                    return self.dispatch(Msg::EditChord(target));
                }
            }
            Msg::Chord | Msg::Library | Msg::EditChord(_) => {
                app.pause();
                app.pending = None;
                if let Msg::EditChord(n) = msg {
                    if !app.doc.select_staff(n) {
                        return Task::none();
                    }
                    app.focus_note(n);
                } else if app.selected.is_none() {
                    app.step(true);
                }
                if let Some(n) = app.selected {
                    let library = matches!(msg, Msg::Library);
                    self.dialog = Some(Dialog::Chord(Box::new(crate::chord::Editor::open(
                        app, n, library,
                    ))));
                    if !library {
                        return iced::widget::operation::focus("chord-name")
                            .chain(iced::widget::operation::select_all("chord-name"));
                    }
                }
            }
            Msg::Diagram(_) => {}
            Msg::Simile(count) => {
                app.pause();
                app.pending = None;
                app.status.clear();
                match crate::simile::Edit::prepare(app, count) {
                    Err(e) => app.status = e.into(),
                    Ok(edit) if edit.confirm => self.dialog = Some(Dialog::Simile(edit)),
                    Ok(edit) => app.edit(Change::Simile(edit)),
                }
            }
            Msg::RepeatEnd | Msg::Endings | Msg::Directions | Msg::Marker => {
                app.pause();
                app.pending = None;
                let bar = &app.doc.score.master_bars[app.bar()];
                self.dialog = match msg {
                    Msg::RepeatEnd if bar.repeat_end.is_some() => {
                        app.notation(|b| b.repeat_end = None);
                        None
                    }
                    Msg::RepeatEnd => Some(Dialog::Repeat(2)),
                    Msg::Endings => Some(Dialog::Endings(bar.alternate_endings)),
                    Msg::Directions => {
                        Some(Dialog::Directions(crate::directions::Editor::open(app)))
                    }
                    _ => Some(Dialog::Marker {
                        title: bar.marker.as_ref().map_or_else(
                            || self.preferences.language.tr("Intro").into(),
                            |m| m.title.clone(),
                        ),
                        letter: bar
                            .marker
                            .as_ref()
                            .map(|m| m.letter.clone())
                            .unwrap_or_default(),
                        existing: bar.marker.is_some(),
                    }),
                };
            }
            Msg::Feel => {
                app.pause();
                app.pending = None;
                let bar = app.selected_span().map_or(app.bar(), |(a, _)| a.beat.bar);
                self.dialog = Some(Dialog::Feel(app.doc.score.master_bars[bar].triplet_feel));
            }
            Msg::Fermata => self.dialog = crate::fermata::Editor::open(app).map(Dialog::Fermata),
            Msg::HoldKind(_) | Msg::HoldPercent(_) | Msg::RemoveFermata => {}
            Msg::Mark(action) => {
                app.pending = None;
                self.dialog = crate::marks::open(app, action).map(Dialog::Marks);
            }
            Msg::Trill | Msg::Tremolo => {
                app.pending = None;
                app.status.clear();
                let trill = matches!(msg, Msg::Trill);
                if let Some(ed) = crate::ornament::Editor::open(app, trill) {
                    self.dialog = Some(Dialog::Ornament(ed));
                    if trill {
                        return iced::widget::operation::focus("trill-fret")
                            .chain(iced::widget::operation::select_all("trill-fret"));
                    }
                } else if !app.playing {
                    app.status = "Select a playable note".into();
                }
            }
            Msg::TrillFret(_) | Msg::OrnamentSpeed(_) | Msg::RemoveOrnament => {}
            Msg::Stroke(gesture) => {
                if let Some(beat) = app.technique_target() {
                    let editor = crate::stroke::Editor::new(
                        beat,
                        gesture,
                        self.last_strokes[gesture.arpeggio as usize],
                    );
                    app.pending = None;
                    app.status.clear();
                    self.dialog = Some(Dialog::Stroke(editor));
                } else if !app.playing {
                    app.status = "Select a beat with notes".into();
                }
            }
            Msg::RemoveStroke | Msg::StrokeStart(_) | Msg::StrokeTicks(_) => {}
            Msg::Tuplet if !app.playing && app.selected.is_some() => {
                app.pending = None;
                app.status.clear();
                let ratio = app
                    .current_tuplet()
                    .unwrap_or(cecilia_core::Tuplet::TRIPLET);
                self.dialog = Some(Dialog::Tuplet([
                    ratio.enters.to_string(),
                    ratio.times.to_string(),
                ]));
                return iced::widget::operation::focus("enters")
                    .chain(iced::widget::operation::select_all("enters"));
            }
            Msg::RemoveTuplet if !app.playing => {
                app.pending = None;
                app.status.clear();
                app.set_tuplet(None);
            }
            Msg::Tuplet | Msg::SetFeel(_) | Msg::Ratio(..) | Msg::RemoveTuplet => {}
            Msg::KeySignature => {
                app.pause();
                app.pending = None;
                let bar = app.selected_span().map_or(app.bar(), |(a, _)| a.beat.bar);
                self.dialog = Some(Dialog::Key {
                    value: app.doc.score.master_bars[bar].key_signature,
                    concert: app.doc.concert,
                });
            }
            Msg::SetKey(_) => {}
            Msg::Concert(on) => app.concert(on),
            Msg::Meter => {
                app.pause();
                app.pending = None;
                let value = app.doc.score.master_bars[app.bar()].time_signature;
                self.dialog = Some(Dialog::Meter {
                    value,
                    through: true,
                });
            }
            Msg::Manage(i, action) => self.dialog = app.manage(i.unwrap_or(app.doc.track), action),
            Msg::TrackColor(_) | Msg::Midi(_) => {}
            Msg::New | Msg::AddTrack => {
                app.pause();
                app.pending = None;
                let new_score = matches!(msg, Msg::New);
                let index = if new_score {
                    0
                } else {
                    app.doc.score.tracks.len()
                };
                self.dialog = Some(Dialog::Track(TrackDialog {
                    new_score,
                    instrument: Instrument::Steel,
                    name: self
                        .preferences
                        .language
                        .tr(Instrument::Steel.name())
                        .into(),
                    short_name: String::new(),
                    color: crate::tracks::palette_color(index),
                }));
            }
            Msg::MarkerText(_)
            | Msg::Letter(_)
            | Msg::RemoveMarker
            | Msg::Times(_)
            | Msg::Ending(_)
            | Msg::Direction(_)
            | Msg::Signature(_)
            | Msg::Through(_)
            | Msg::Create
            | Msg::Choose(_)
            | Msg::TrackName(_)
            | Msg::ShortName(_) => {}
            Msg::Cancel => {
                if app.voice_tools {
                    app.voice_tools = false
                } else if app.design_mode {
                    app.design_mode = false
                } else if app.playing {
                    app.clear_selection();
                } else {
                    app.range_anchor = None
                }
            }
            Msg::AddRecording | Msg::LoadRecording(_) => {
                app.pause();
                app.status.clear();
                let path = if let Msg::LoadRecording(path) = msg {
                    path
                } else {
                    let Some(path) = FileDialog::new()
                        .add_filter(
                            self.preferences.language.tr("Audio"),
                            crate::backing::FORMATS,
                        )
                        .pick_file()
                    else {
                        return Task::none();
                    };
                    path
                };
                let id = iced::widget::Id::unique();
                self.dialog = Some(Dialog::Loading(id.clone()));
                return Task::perform(
                    async move { crate::backing::Import::load(&path).map(Box::new) },
                    move |r| Msg::Decoded(id.clone(), r),
                );
            }
            Msg::Open | Msg::ImportMusicXml | Msg::ImportMidi => {
                app.pause();
                let mut dialog = FileDialog::new();
                if matches!(msg, Msg::Open) {
                    dialog = dialog.add_filter(
                        "Guitar Pro / MusicXML / MIDI",
                        &[crate::GUITAR_PRO, crate::MUSICXML, crate::MIDI].concat(),
                    );
                }
                if !matches!(msg, Msg::ImportMidi) {
                    dialog = dialog.add_filter("MusicXML", crate::MUSICXML);
                }
                if !matches!(msg, Msg::ImportMusicXml) {
                    dialog = dialog.add_filter("MIDI", crate::MIDI);
                }
                if let Some(path) = dialog.pick_file() {
                    self.open_path(&path);
                }
            }
            Msg::StepTab(forward) => {
                let count = self.tabs.len();
                if count > 1 {
                    let delta = if forward { 1 } else { count - 1 };
                    return self.update(Msg::Tab((self.active + delta) % count));
                }
            }
            Msg::Tab(i) => {
                app.pause();
                app.pending = None;
                self.active = i;
            }
            Msg::CloseTab(i) => {
                if self.tabs[i].may_close(self.preferences.language) {
                    self.tabs[i].clear_draft();
                    // Iced may draw once more before the exit task runs.
                    if self.tabs.len() == 1 {
                        return iced::exit();
                    }
                    self.tabs.remove(i);
                    if i < self.active || self.active == self.tabs.len() {
                        self.active -= 1
                    }
                }
            }
            Msg::Close => {
                if let Some(i) = self
                    .tabs
                    .iter_mut()
                    .position(|a| !a.may_close(self.preferences.language))
                {
                    self.active = i;
                } else {
                    for a in &mut self.tabs {
                        a.clear_draft()
                    }
                    return iced::exit();
                }
            }
            // During playback +/- control speed, independently of the note-entry preference.
            Msg::Adjust(plus) if !app.playing && self.preferences.reverse_duration => {
                return app.update(Msg::Adjust(!plus));
            }
            _ => return app.update(msg),
        }
        Task::none()
    }
}
