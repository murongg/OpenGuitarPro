mod appearance;
mod backing;
mod beaming;
mod beat_text;
mod bend;
mod chord;
mod clipboard;
mod commands;
mod design;
mod directions;
mod drums;
mod dynamics;
mod edit;
mod entry;
mod fermata;
mod fingering;
mod grace;
mod harmonics;
mod instruments;
mod locale;
mod lyrics;
mod marks;
mod midi;
mod notation;
mod ornament;
mod paper;
mod pedal;
mod picture;
mod scales;
mod stroke;
mod studio;
mod tempo;
mod timeline;
mod tracks;
mod transpose;
mod tuning;
use edit::{Change, Levels, Tool};
use studio::Studio;
mod assistant;
mod document;
mod pitch;
mod playback;
mod positioning;
mod practice;
mod preferences;
mod preview;
mod resonance;
mod rhythm;
mod sheet;
mod simile;
mod song;
#[cfg(test)]
mod tests;
mod view;
mod voices;

use cecilia_audio::Player;
use cecilia_core::Notation;
use document::{Document, Instrument, Selection};
use iced::{
    Color, Subscription, Task,
    keyboard::{self, Key, key::Named},
    time::{Duration, Instant},
    widget::canvas,
    window,
};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult};

const CURSOR: Color = Color::from_rgb8(62, 138, 242);

fn main() -> iced::Result {
    // Register before AppKit delivers the launch document, even on a cold start.
    let native = std::cell::RefCell::new(Some(sheet::native_events()));
    iced::application(
        move || (Studio::launch(), native.take().unwrap_or_else(Task::none)),
        Studio::live_update,
        Studio::view,
    )
    .title(|s: &Studio| {
        format!(
            "{} — OpenGuitarPro",
            s.current()
                .title(s.preferences.language)
                .lines()
                .next()
                .unwrap_or_default()
        )
    })
    .theme(Studio::theme)
    .subscription(Studio::subscription)
    .window(window::Settings {
        size: iced::Size::new(1320., 850.),
        min_size: Some(iced::Size::new(860., 620.)),
        exit_on_close_request: false,
        ..Default::default()
    })
    .centered()
    .antialiasing(true)
    .run()
}

#[derive(Debug, Clone)]
enum Msg {
    Settings,
    SettingsPage(preferences::Page),
    Preferences(preferences::Preferences),
    Commands(&'static str),
    CommandAt(usize),
    New,
    AddTrack,
    Manage(Option<usize>, tracks::Action),
    TrackColor(cecilia_core::Color),
    Lyrics,
    LyricInput(iced::widget::text_editor::Action),
    Verse(usize),
    LyricStart(u32),
    ShowLyrics(bool),
    Scales,
    Scale(scales::Action),
    AutoPosition,
    Scope(assistant::Action),
    ResonanceOptions(resonance::Kind),
    Resonance(resonance::Action),
    Hairpin(cecilia_core::Hairpin),
    TargetDynamic(u8),
    RemoveHairpin,
    Transpose,
    TransposeOptions(transpose::Settings),
    Tuning,
    PreviewTuning,
    Tune(tuning::Action),
    Chord,
    Tie,
    TieBeat,
    CopyLastBeat,
    Tempo,
    InsertTempo,
    Automation(tempo::Kind, Option<usize>),
    TempoEdit(tempo::Action),
    ApplyTempo,
    Whammy,
    Bend,
    BendEdit(bend::Action),
    RemoveBend,
    BodyHit(voices::BodyHit),
    Wah(cecilia_core::Wah),
    BarVibrato(bool),
    Mark(marks::Action),
    Fermata,
    HoldKind(cecilia_core::FermataKind),
    HoldPercent(u16),
    RemoveFermata,
    Trill,
    Tremolo,
    TrillFret(String),
    OrnamentSpeed(cecilia_core::DurationValue),
    RemoveOrnament,
    Stylesheet,
    Paper(paper::Action),
    FingerStyle(cecilia_core::FingeringStyle),
    Fingering(fingering::Hand),
    Finger(u8),
    Harmonic,
    SetHarmonic(cecilia_core::Harmonic),
    RemoveHarmonic,
    Library,
    Diagram(chord::Action),
    Choose(Instrument),
    TrackName(String),
    ShortName(String),
    Create,
    Cancel,
    CheckBars,
    ArrangeBars,
    FitBars,
    VoiceTools,
    Transfer(voices::Operation, usize),
    Extend(Selection),
    ResizeSpan(Selection, Selection),
    ExtendStep(bool),
    SelectBeat,
    BarEdge { end: bool, extend: bool },
    ExtendBars(isize),
    SelectAll,
    SelectBars(usize, usize),
    Timeline(timeline::Action),
    Voice(usize),
    MultiVoice,
    Grace(cecilia_core::GracePlacement),
    Triplet,
    Stroke(stroke::Gesture),
    StrokeTicks(u32),
    StrokeStart(u8),
    RemoveStroke,
    Tuplet,
    Ratio(usize, String),
    NextField(bool),
    NumberPick(Selection),
    StackNumbers(bool),
    Diagrams(chord::Placement),
    DiagramSizing(chord::Sizing),
    DiagramControls,
    EditChord(Selection),
    HeaderChord(usize),
    RemoveTuplet,
    Feel,
    SetFeel(cecilia_core::TripletFeel),
    KeySignature,
    SetKey(cecilia_core::KeySignature),
    Concert(bool),
    Notation(cecilia_core::Notation),
    Pitch(pitch::Action),
    Octave(cecilia_core::Ottava),
    Meter,
    Signature(cecilia_core::TimeSignature),
    Through(bool),
    Adjust(bool),
    String(i8),
    Delete,
    Open,
    ImportMusicXml,
    ImportMidi,
    Midi(midi::Action),
    OpenPath(std::path::PathBuf),
    Save,
    SaveAs,
    Autosave,
    DraftsSaved(Option<String>),
    Print,
    ExportPdf,
    ExportPicture(picture::Format),
    Picture(picture::Action),
    PictureDone(Result<usize, String>),
    ExportMusicXml(bool),
    ExportMidi,
    Backing(backing::Action),
    AddRecording,
    LoadRecording(std::path::PathBuf),
    Decoded(iced::widget::Id, Result<Box<backing::Import>, String>),
    Close,
    Pick(Selection),
    StaffPick(Selection, i32),
    Digit(u8),
    Copy,
    CopyTracks,
    CutTracks,
    Cut,
    Paste,
    PasteSpecial,
    PasteOptions(clipboard::Options),
    Undo,
    Toggle,
    Listen(Option<bool>),
    Monitor(preview::Mode),
    Tick,
    Seek(f64),
    Page(usize),
    Design(design::Action),
    BarErrors,
    ScoreView(document::ScoreView),
    Resize,
    Multitrack,
    Instrument(instruments::Action),
    Visibility(usize),
    Track(usize),
    StepTrack(bool),
    Cell(usize, usize),
    Bar(usize),
    Jump(isize),
    GoToBar(usize),
    DoubleBar,
    Pickup,
    FreeTime,
    Simile(usize),
    RepeatStart,
    RepeatEnd,
    Times(u8),
    Endings,
    Directions,
    Direction(Option<cecilia_core::Direction>),
    Ending(u8),
    Marker,
    Letter(String),
    MarkerText(String),
    Beaming(beaming::Action),
    SustainPedal,
    Timer,
    BeatText(Option<Selection>),
    TextInput(iced::widget::text_editor::Action),
    RemoveText,
    RemoveMarker,
    NextMarker(bool),
    InsertBeat,
    DeleteBeats,
    InsertBar,
    DeleteBar,
    Practice,
    PracticeSettings(practice::Settings),
    Relative,
    Countdown,
    Speed(u16),
    SpeedStep(bool),
    Metronome,
    Loop,
    Master(u8),
    MasterPan(i8),
    Equalizer(usize),
    SetEqualizer(cecilia_core::Equalizer),
    MixEnd,
    MixerScroll(f32),
    Focus(i8),
    ResetMute,
    ResetSolo,
    Mute(usize),
    Solo(usize),
    Volume(usize, u8),
    Pan(usize, u8),
    PalmIntensity(usize, u8),
    AutoLetRing(bool),
    PlayingStyle(usize, cecilia_core::PlayingStyle),
    Stringed(usize, bool),
    AutoBrush(usize, bool),
    Accentuation(usize, u8),
    Tool(Tool),
    Redo,
    Info(song::Field, iced::widget::text_editor::Action),
    MoreInfo,
    FocusInfo(song::Field),
    Tab(usize),
    StepTab(bool),
    CloseTab(usize),
    Panel(usize),
    Inspector(bool),
    ToggleInspector(bool),
    Zoom(u16),
    ZoomStep(bool),
    ZoomFrame(Instant),
    Home,
    HomeSearch(String),
    Magnify(iced::Point, f32),
    Step(bool),
}

struct App {
    doc: Document,
    cache: std::cell::RefCell<std::collections::BTreeMap<usize, canvas::Cache>>,
    page: usize,
    selected: Option<Selection>,
    input: Notation,
    empty_line: Option<i32>,
    // A drag can leave one page's canvas and enter another before mouse-up.
    sheet_drag: std::cell::Cell<Option<Selection>>,
    viewport_cursor: std::cell::Cell<Option<iced::Point>>,
    score_bounds: std::cell::Cell<iced::Rectangle>,
    zoom_remainder: f32,
    simile_cursor: Option<usize>,
    range_anchor: Option<Selection>,
    detached_range: Option<(Selection, Selection)>,
    design_mode: bool,
    voice_tools: bool,
    pending: Option<(u8, Instant, usize)>,
    history: Vec<Change>,
    redo: Vec<Change>,
    language: locale::Language,
    fret_ms: u64,
    panels: [bool; 3],
    instruments: instruments::Views,
    backing: backing::Panel,
    timeline: timeline::View,
    track_info: bool,
    diagram_controls: bool,
    info: song::Inspector,
    practice: practice::Settings,
    monitor_mode: preview::Mode,
    listening: Option<std::ops::Range<f64>>,
    last_count: u8,
    flash: Option<(u64, Instant)>,
    looping: bool,
    speed: u16,
    master: u8,
    master_pan: i8,
    focus: i8,
    mixing: Option<(usize, std::mem::Discriminant<Msg>)>,
    draft: document::Draft,
    revision: u64,
    saved: Option<usize>,
    status: String,
    player: Option<Player>,
    bar_errors: bool,
    playing: bool,
    position: f64,
}

const GUITAR_PRO: &[&str] = &["gp3", "gp4", "gp5", "gpx", "gp"];
const MIDI: &[&str] = &["mid", "midi"];
const MUSICXML: &[&str] = &["musicxml", "xml", "mxl"];

fn dropped_file(path: std::path::PathBuf) -> Option<Msg> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if GUITAR_PRO.contains(&ext.as_str())
        || MUSICXML.contains(&ext.as_str())
        || MIDI.contains(&ext.as_str())
    {
        Some(Msg::OpenPath(path))
    } else if backing::FORMATS.contains(&ext.as_str()) {
        Some(Msg::LoadRecording(path))
    } else {
        None
    }
}

impl App {
    fn new() -> Self {
        Self::with_doc(Document::exercise())
    }

    fn with_doc(doc: Document) -> Self {
        let selected = doc.layout.pages.first().and_then(|p| {
            p.hits.iter().find_map(|h| {
                let n = Selection {
                    beat: h.beat,
                    string: doc.first_string(h.beat),
                };
                (h.beat.voice == doc.active_voice
                    && h.beat.bar == 0
                    && h.beat.beat == 0
                    && doc.editable(n)
                    && (doc.fret(n).is_some() || doc.beat(n).notes.is_empty()))
                .then_some(n)
            })
        });
        let (backing, status) = backing::Panel::open(doc.score.audio.as_ref());
        let mut app = Self {
            backing,
            info: song::Inspector::new(&doc.score.meta),
            doc,
            cache: Default::default(),
            page: 0,
            selected,
            input: Notation::Tab,
            empty_line: None,
            sheet_drag: Default::default(),
            viewport_cursor: Default::default(),
            score_bounds: Default::default(),
            zoom_remainder: 0.,
            simile_cursor: None,
            range_anchor: None,
            detached_range: None,
            design_mode: false,
            voice_tools: false,
            pending: None,
            history: vec![],
            redo: vec![],
            language: Default::default(),
            fret_ms: preferences::Preferences::default().fret_ms,
            panels: [true; 3],
            instruments: Default::default(),
            timeline: Default::default(),
            track_info: false,
            diagram_controls: false,
            practice: Default::default(),
            monitor_mode: Default::default(),
            listening: None,
            last_count: 1,
            flash: None,
            looping: false,
            speed: 100,
            master: 100,
            master_pan: 0,
            focus: 0,
            mixing: None,
            draft: Default::default(),
            revision: 0,
            saved: Some(0),
            status,
            player: None,
            bar_errors: true,
            playing: false,
            position: 0.,
        };
        app.sync_number_cursor();
        app
    }

    fn subscription(&self, hand: Option<fingering::Hand>) -> Subscription<Msg> {
        let keys = keyboard::listen()
            .with((hand, self.doc.score.fingerings))
            .filter_map(|((hand, style), e)| {
                let keyboard::Event::KeyPressed {
                    key,
                    modifiers,
                    repeat: false,
                    ..
                } = e
                else {
                    return None;
                };
                if let Some(h) = hand
                    && matches!(key, Key::Character(_))
                {
                    return h.shortcut(&key, modifiers, style);
                }
                shortcut(key, modifiers)
            });
        let clock = if self.playing {
            iced::time::every(Duration::from_millis(16)).map(|_| Msg::Tick)
        } else {
            Subscription::none()
        };
        let frames = if self.doc.motion.is_some() {
            window::frames().map(Msg::ZoomFrame)
        } else {
            Subscription::none()
        };
        Subscription::batch([
            keys,
            frames,
            clock,
            window::resize_events().map(|_| Msg::Resize),
            iced::event::listen_with(|event, _, _| {
                if let iced::Event::Window(window::Event::FileDropped(path)) = event {
                    dropped_file(path)
                } else {
                    None
                }
            }),
            window::close_requests().map(|_| Msg::Close),
        ])
    }

    fn dirty(&self) -> bool {
        self.saved != Some(self.history.len())
    }

    fn may_close(&mut self, lang: locale::Language) -> bool {
        if !self.dirty() {
            return true;
        }
        let result = MessageDialog::new()
            .set_title("OpenGuitarPro")
            .set_description(lang.format(
                "Save changes to “{}”?",
                &[format_args!(
                    "{}",
                    self.doc.filename().unwrap_or_else(|| self.title(lang))
                )],
            ))
            .set_buttons(MessageButtons::YesNoCancelCustom(
                lang.tr("Save").into(),
                lang.tr("Don’t Save").into(),
                lang.tr("Cancel").into(),
            ))
            .show();
        self.confirm_close(result, lang)
    }

    fn confirm_close(&mut self, result: MessageDialogResult, lang: locale::Language) -> bool {
        if result == MessageDialogResult::No
            || result == MessageDialogResult::Custom(lang.tr("Don’t Save").into())
        {
            return true;
        }
        if result == MessageDialogResult::Yes
            || result == MessageDialogResult::Custom(lang.tr("Save").into())
        {
            let _ = self.update(Msg::Save);
            return !self.dirty();
        }
        false
    }

    fn relayout(&mut self) {
        self.doc.switch(self.doc.track);
        self.page = 0;
        self.follow();
        self.cache.get_mut().clear();
    }

    fn timer_target(&self) -> Option<Selection> {
        let n = if let Some(n) = self.selected.filter(|_| !self.playing) {
            n
        } else {
            let beat = self.doc.at_playhead(self.position, self.doc.active_voice)?;
            Selection {
                beat,
                string: self.doc.first_string(beat),
            }
        };
        (self.doc.editable(n) && self.doc.anchor(n.beat) == n.beat && !self.doc.beat(n).empty)
            .then_some(n)
    }

    fn focus_beat(&self) -> Option<cecilia_engrave::display::BeatRef> {
        if self.listening.is_some() {
            return self.doc.cursor(self.display_time());
        }
        if let Some(bar) = self.simile_cursor.filter(|_| !self.playing) {
            return Some(self.bar_start(bar).beat);
        }
        self.selected
            .filter(|_| !self.playing)
            .map(|n| self.doc.anchor(n.beat))
            .or_else(|| self.doc.cursor(self.position))
    }

    fn follow(&mut self) {
        if let Some(beat) = self.focus_beat()
            && let Some(pos) = self.doc.layout.beats.get(&beat)
            && self.page != pos.page
        {
            self.page = pos.page;
        }
    }

    fn seek(&mut self, time: f64) {
        self.timeline.resume();
        self.simile_cursor = None;
        self.position = time;
        if let Some(player) = &self.player {
            player.seek(time)
        }
        self.follow();
    }

    fn title(&self, lang: locale::Language) -> &str {
        let title = self.doc.score.meta.title.trim();
        if title.is_empty() {
            lang.tr("Untitled")
        } else {
            title
        }
    }

    fn bar(&self) -> usize {
        if self.listening.is_some()
            && let Some(loc) = self.doc.sequence.location_at(self.display_time())
        {
            return loc.bar;
        }
        if let Some(bar) = self.simile_cursor.filter(|_| !self.playing) {
            return bar;
        }
        if let Some(n) = self.selected.filter(|_| !self.playing) {
            return n.beat.bar;
        }
        self.doc
            .sequence
            .location_at(self.position)
            .map_or(0, |loc| loc.bar)
    }

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        let tick = matches!(msg, Msg::Tick);
        if !matches!(msg, Msg::Listen(_) | Msg::Tick) {
            self.end_listen();
        }
        if !matches!(msg, Msg::Tick) {
            self.status.clear()
        }
        if !matches!(msg, Msg::Digit(_) | Msg::Tick) {
            self.pending = None
        }
        let fader = matches!(
            msg,
            Msg::Volume(..) | Msg::Pan(..) | Msg::PalmIntensity(..) | Msg::Accentuation(..)
        );
        if !tick && !fader {
            self.mixing = None;
        }
        if self.reject_drum_tool(&msg) {
            return Task::none();
        }
        match msg {
            Msg::Settings
            | Msg::SettingsPage(_)
            | Msg::Preferences(_)
            | Msg::Home
            | Msg::HomeSearch(_)
            | Msg::ZoomFrame(_)
            | Msg::Magnify(..)
            | Msg::CopyTracks
            | Msg::CutTracks
            | Msg::Copy
            | Msg::Cut
            | Msg::Paste
            | Msg::PasteSpecial
            | Msg::PasteOptions(_)
            | Msg::CheckBars
            | Msg::Equalizer(_)
            | Msg::SetEqualizer(_)
            | Msg::Practice
            | Msg::PracticeSettings(_)
            | Msg::Lyrics
            | Msg::LyricInput(_)
            | Msg::Verse(_)
            | Msg::LyricStart(_)
            | Msg::ShowLyrics(_)
            | Msg::Tempo
            | Msg::InsertTempo
            | Msg::Automation(..)
            | Msg::TempoEdit(_)
            | Msg::ApplyTempo
            | Msg::Whammy
            | Msg::Bend
            | Msg::BendEdit(_)
            | Msg::RemoveBend
            | Msg::Mark(_)
            | Msg::Fermata
            | Msg::HoldKind(_)
            | Msg::HoldPercent(_)
            | Msg::RemoveFermata
            | Msg::Trill
            | Msg::Tremolo
            | Msg::TrillFret(_)
            | Msg::OrnamentSpeed(_)
            | Msg::RemoveOrnament
            | Msg::Paper(_)
            | Msg::Stylesheet
            | Msg::FingerStyle(_)
            | Msg::Fingering(_)
            | Msg::Finger(_)
            | Msg::Harmonic
            | Msg::SetHarmonic(_)
            | Msg::RemoveHarmonic
            | Msg::Scales
            | Msg::Scale(_)
            | Msg::AutoPosition
            | Msg::Scope(_)
            | Msg::ResonanceOptions(_)
            | Msg::Resonance(_)
            | Msg::Hairpin(_)
            | Msg::TargetDynamic(_)
            | Msg::RemoveHairpin
            | Msg::Transpose
            | Msg::TransposeOptions(_)
            | Msg::Tuning
            | Msg::Tune(_)
            | Msg::Chord
            | Msg::EditChord(_)
            | Msg::HeaderChord(_)
            | Msg::Library
            | Msg::Diagram(_)
            | Msg::Simile(_)
            | Msg::RepeatEnd
            | Msg::Times(_)
            | Msg::Endings
            | Msg::Directions
            | Msg::Direction(_)
            | Msg::Ending(_)
            | Msg::Marker
            | Msg::Letter(_)
            | Msg::BeatText(_)
            | Msg::Commands(_)
            | Msg::CommandAt(_)
            | Msg::TextInput(_)
            | Msg::RemoveText
            | Msg::MarkerText(_)
            | Msg::RemoveMarker
            | Msg::Stroke(_)
            | Msg::StrokeTicks(_)
            | Msg::StrokeStart(_)
            | Msg::RemoveStroke
            | Msg::Tuplet
            | Msg::Ratio(..)
            | Msg::RemoveTuplet
            | Msg::Feel
            | Msg::SetFeel(_)
            | Msg::KeySignature
            | Msg::SetKey(_)
            | Msg::Concert(_)
            | Msg::Meter
            | Msg::Signature(_)
            | Msg::Through(_)
            | Msg::Choose(_)
            | Msg::Manage(..)
            | Msg::TrackColor(_)
            | Msg::AddTrack
            | Msg::Create
            | Msg::TrackName(_)
            | Msg::ShortName(_)
            | Msg::Cancel
            | Msg::AddRecording
            | Msg::LoadRecording(_)
            | Msg::Decoded(..)
            | Msg::New
            | Msg::Open
            | Msg::ImportMusicXml
            | Msg::ExportPicture(_)
            | Msg::Picture(_)
            | Msg::PictureDone(_)
            | Msg::ImportMidi
            | Msg::Midi(_)
            | Msg::OpenPath(_)
            | Msg::Tab(_)
            | Msg::StepTab(_)
            | Msg::CloseTab(_)
            | Msg::Close => {
                unreachable!("handled by Studio")
            }
            Msg::Triplet
            | Msg::Grace(_)
            | Msg::Pitch(_)
            | Msg::Octave(_)
            | Msg::Digit(_)
            | Msg::Delete
            | Msg::InsertBeat
            | Msg::DeleteBeats
            | Msg::InsertBar
            | Msg::DeleteBar
            | Msg::Tie
            | Msg::TieBeat
            | Msg::CopyLastBeat
            | Msg::Tool(_)
                if self.playing => {}
            Msg::Backing(action) => self.backing_action(action),
            Msg::ExportMusicXml(_) | Msg::ExportMidi => {
                self.pause();
                let (format, ext) = match msg {
                    Msg::ExportMusicXml(compressed) => {
                        ("MusicXML", if compressed { "mxl" } else { "musicxml" })
                    }
                    _ => ("MIDI", "mid"),
                };
                if let Some(mut path) = FileDialog::new()
                    .add_filter(format, &[ext])
                    .set_file_name(format!("Score.{ext}"))
                    .save_file()
                {
                    if path.extension().is_none() {
                        path.set_extension(ext);
                    }
                    let result = if matches!(msg, Msg::ExportMidi) {
                        self.doc.export_midi(&path)
                    } else {
                        self.doc.export_musicxml(&path)
                    };
                    self.status = match result {
                        Ok(()) => format!("{format} exported · {}", path.display()),
                        Err(e) => e,
                    };
                }
            }
            Msg::Print | Msg::ExportPdf => {
                self.pause();
                #[cfg(target_os = "macos")]
                if matches!(msg, Msg::Print) {
                    self.status = self.doc.print().unwrap_or_else(|error| error);
                    return Task::none();
                }
                if let Some(mut path) = FileDialog::new()
                    .add_filter("PDF", &["pdf"])
                    .set_file_name("Score.pdf")
                    .save_file()
                {
                    if path.extension().is_none() {
                        path.set_extension("pdf");
                    }
                    self.status = match self.doc.export_pdf(&path) {
                        Ok(count) => format!("PDF exported · {count} pages · {}", path.display()),
                        Err(e) => e,
                    };
                }
            }
            Msg::Autosave | Msg::DraftsSaved(_) | Msg::PreviewTuning => {}
            Msg::Save | Msg::SaveAs => {
                self.pause();
                let mut path = None;
                if matches!(msg, Msg::SaveAs) || !self.doc.can_update() {
                    let formats = match self.doc.save_extensions() {
                        Ok(formats) => formats,
                        Err(e) => {
                            self.status = format!("Not saved · {e}");
                            return Task::none();
                        }
                    };
                    let default_ext = formats[0];
                    let Some(mut p) = FileDialog::new()
                        .add_filter("Guitar Pro", &formats)
                        .set_file_name(format!("Score-copy.{default_ext}"))
                        .save_file()
                    else {
                        return Task::none();
                    };
                    if p.extension().is_none() {
                        p.set_extension(default_ext);
                    }
                    path = Some(p);
                } else if !self.dirty() {
                    return Task::none();
                }
                match self.save_to(path.as_deref()) {
                    Ok(()) if self.status.is_empty() => {
                        self.status = format!("Saved · {}", self.doc.filename().unwrap_or_default())
                    }
                    Ok(()) => {}
                    Err(e) => self.status = format!("Not saved · {e}"),
                }
            }
            Msg::Cell(i, b) => {
                let _ = self.update(Msg::Track(i));
                let _ = self.update(Msg::Bar(b));
                if !self.playing
                    && self.doc.track == i
                    && self.selected.is_none()
                    && self.simile_cursor.is_none()
                {
                    self.step(true);
                }
            }
            Msg::Monitor(mode) => self.monitor_mode = mode,
            Msg::Listen(direction) => self.listen(direction),
            Msg::Instrument(action) => self.instrument_action(action),
            Msg::Panel(i) => self.panels[i] ^= true,
            Msg::ToggleInspector(track) if self.track_info == track && self.panels[2] => {
                self.panels[2] = false;
            }
            Msg::Inspector(track) | Msg::ToggleInspector(track) => {
                self.panels[2] = true;
                self.track_info = track;
            }
            Msg::Adjust(plus) => {
                if self.playing {
                    self.adjust_speed(plus);
                    return Task::none();
                }
                if let Some(n) = self.selected {
                    let v = self.doc.beat(n).duration.value;
                    let next = if plus { v.shorter() } else { v.longer() };
                    if next != v {
                        return self.update(Msg::Tool(Tool::Length(next.denominator())));
                    }
                }
            }
            Msg::Notation(kind) => self.toggle_notation(kind),
            Msg::Diagrams(mode) => {
                self.doc.diagrams.placement = mode;
                self.relayout();
            }
            Msg::DiagramControls => self.diagram_controls = !self.diagram_controls,
            Msg::DiagramSizing(size) => {
                let style = &mut self.doc.diagrams;
                let reflow = style.placement.inline() && size.beat != style.sizing.beat;
                style.sizing = size;
                if reflow {
                    self.relayout();
                }
            }
            Msg::StackNumbers(show) => {
                self.doc.stack_numbers = show;
                self.relayout();
            }
            Msg::Visibility(i) => {
                if !self.doc.multitrack || i >= self.doc.score.tracks.len() {
                    return Task::none();
                }
                if i == self.doc.track {
                    let next = self.doc.score.tracks.iter().enumerate().find(|(j, t)| {
                        *j != i && !self.doc.hidden_tracks.contains(j) && tracks::editable(t)
                    });
                    let Some((next, _)) = next else {
                        self.status = "Keep at least one editable track".into();
                        return Task::none();
                    };
                    self.doc.hidden_tracks.insert(i);
                    return self.update(Msg::Track(next));
                }
                if !self.doc.hidden_tracks.remove(&i) {
                    self.doc.hidden_tracks.insert(i);
                }
                self.relayout();
            }
            Msg::Resize => unreachable!("handled by Studio"),
            Msg::Design(action) => self.design(action),
            Msg::BarErrors => {
                self.bar_errors = !self.bar_errors;
                self.cache.get_mut().clear();
            }
            Msg::ScoreView(view) => {
                if view != self.doc.view {
                    self.design_mode &= view.uses_design();
                    let rearrange = self.doc.view.paged() && view.paged();
                    self.doc.motion = None;
                    self.doc.view = view;
                    if !rearrange {
                        self.relayout();
                    }
                }
            }
            Msg::ZoomStep(increase) => {
                let z = self.doc.zoom;
                let next = if increase {
                    (z / 10 + 1) * 10
                } else {
                    (z - 1) / 10 * 10
                };
                return self.update(Msg::Zoom(next));
            }
            Msg::Zoom(value) => {
                self.zoom_remainder = 0.;
                let old = self.doc.layout_zoom();
                self.doc.zoom = value.clamp(10, 800);
                if old != self.doc.layout_zoom() {
                    self.relayout();
                }
            }
            Msg::Multitrack => {
                self.doc.multitrack ^= true;
                self.relayout();
            }
            Msg::ArrangeBars => {
                self.pause();
                self.pending = None;
                self.status = match self.arrange_bars() {
                    Ok(true) => "Bars rearranged on the current track",
                    Ok(false) => "No bars to rearrange on this track",
                    Err(message) => message,
                }
                .into();
            }
            Msg::FitBars => {
                self.pause();
                self.status = match self.fit_bars() {
                    Ok(0) => "No rests need adjusting".into(),
                    Ok(n) => self
                        .language
                        .format("Adjusted {n} bars with rests", &[format_args!("{n}")]),
                    Err(e) => e,
                }
            }
            Msg::VoiceTools => {
                self.voice_tools ^= true;
                if self.voice_tools {
                    self.pause();
                    if self.selected.is_none() {
                        self.step(true);
                    }
                }
            }
            Msg::Transfer(op, target) => {
                if let Err(e) = self.transfer_voice(op, target) {
                    self.status = e.into();
                }
            }
            Msg::SelectAll => self.select_bars(self.doc.score.master_bars.len() - 1, 0),
            Msg::SelectBars(from, to) => self.select_bars(from, to),
            Msg::Timeline(action) => self.timeline_action(action),
            Msg::Extend(to) => self.extend_selection(to),
            Msg::ResizeSpan(from, to) => self.select_span(from, to),
            Msg::ExtendStep(forward) => self.extend_step(forward),
            Msg::SelectBeat => {
                if let Some(n) = self.selected.filter(|&n| self.doc.editable(n)) {
                    self.focus_note(n);
                    self.range_anchor = Some(n);
                }
            }
            Msg::BarEdge { end, extend } => self.go_to_edge(self.bar(), end, extend),
            Msg::ExtendBars(delta) => {
                let bar = self
                    .bar()
                    .saturating_add_signed(delta)
                    .min(self.doc.score.master_bars.len() - 1);
                self.go_to_edge(bar, delta > 0, true);
            }
            Msg::Voice(voice) => {
                let location = self
                    .selected
                    .and_then(|n| self.doc.location(n.beat))
                    .and_then(|loc| self.doc.at_voice(loc, voice))
                    .or_else(|| self.doc.at_playhead(self.position, voice));
                if let Some(beat) = location {
                    let n = Selection {
                        beat,
                        string: self.selected.map_or(0, |n| n.string),
                    };
                    if self.doc.editable(n) {
                        self.doc.multi_voice = false;
                        self.focus_note(n);
                    }
                }
            }
            Msg::MultiVoice => {
                self.doc.multi_voice ^= true;
                self.cache.get_mut().clear();
            }
            Msg::Step(forward) if self.simile_cursor.is_some() && !self.playing => {
                return self.update(Msg::Jump(if forward { 1 } else { -1 }));
            }
            Msg::Step(forward) => {
                let line = self
                    .selected
                    .filter(|_| self.on_standard() && !self.drums())
                    .map(|n| self.staff_line(n));
                let oct = self
                    .selected
                    .filter(|_| self.input_mode() == Notation::Jianpu)
                    .map(|n| self.number_octave(n));
                self.step(forward);
                if let (Some(oct), Some(n)) = (oct, self.selected)
                    && self.doc.beat(n).notes.is_empty()
                {
                    self.empty_line = Some(
                        self.doc.score.master_bars[n.beat.bar]
                            .key_signature
                            .numbered_origin()
                            + oct * 7,
                    );
                }
                if let (Some(line), Some(n)) = (line, self.selected)
                    && self.doc.fret(n).is_none()
                {
                    if self.doc.beat(n).notes.is_empty() {
                        self.empty_line = Some(line);
                    } else {
                        self.focus_note(Selection {
                            string: self.doc.first_string(n.beat),
                            ..n
                        });
                    }
                }
            }
            Msg::String(delta) if self.drums() && self.input_mode() == Notation::Tab => {
                if let Some(mut n) = self.selected
                    && let Some(row) = self.doc.tab_row(n).checked_add_signed(delta)
                {
                    n.string = self.doc.tab_string(n.beat, row);
                    if self.doc.editable(n) {
                        self.focus_note(n);
                    }
                }
            }
            Msg::String(delta) if self.drums() => {
                if let Some(n) = self.selected {
                    self.select_drum_line(n, self.staff_line(n) - i32::from(delta));
                }
            }
            Msg::String(delta) if self.input_mode() == Notation::Jianpu => {
                if !self.playing
                    && let Err(e) = self.number_octave_step(delta < 0)
                {
                    self.status = e.into();
                }
            }
            Msg::String(delta) if self.on_standard() => self.move_line(delta),
            Msg::String(delta) => {
                if let Some(mut n) = self.selected {
                    n.string = n.string.saturating_add_signed(delta);
                    if self.doc.editable(n) {
                        self.focus_note(n);
                    }
                }
            }
            Msg::Tie => self.toggle_tie(),
            Msg::TieBeat => self.toggle_beat_ties(),
            Msg::CopyLastBeat => {
                if let Err(e) = self.copy_last_beat() {
                    self.status = e.into();
                }
            }
            Msg::InsertBeat => {
                if let Err(e) = self.insert_beat() {
                    self.status = e.into();
                }
            }
            Msg::Delete if self.range_anchor.is_none() => {
                if let Some(n) = self.selected
                    && self.doc.beat(n).effects.dead_slapped
                {
                    // The cross covers every string. Delete removes it before touching any fret.
                    voices::BodyHit::DeadSlap.toggle(self);
                } else if let Some(n) = self.selected
                    && self.doc.beat(n).notes.is_empty()
                    && let Some(hit) = self.doc.beat(n).effects.golpe
                {
                    voices::BodyHit::Golpe(hit).toggle(self);
                } else if let Some(n) = self.selected
                    && self.doc.fret(n).is_some()
                {
                    let mut beat = self.doc.beat(n).clone();
                    beat.notes.retain(|note| note.string != n.string);
                    if beat.notes.is_empty() {
                        edit::clear_playing_marks(&mut beat);
                    }
                    self.edit(Change::Note(n, Box::new(beat)));
                }
            }
            Msg::DeleteBeats | Msg::Delete => {
                if let Err(e) = self.remove_beats() {
                    self.status = e.into();
                }
            }
            Msg::Pickup | Msg::FreeTime => self.toggle_time(matches!(msg, Msg::Pickup)),
            Msg::DoubleBar => self.notation(|b| b.double_bar ^= true),
            Msg::RepeatStart => self.notation(|b| b.repeat_start ^= true),
            Msg::GoToBar(bar) => {
                if bar < self.doc.score.master_bars.len() {
                    self.jump_to_bar(bar);
                }
            }
            Msg::Jump(delta) => {
                let bar = self
                    .bar()
                    .saturating_add_signed(delta)
                    .min(self.doc.score.master_bars.len() - 1);
                self.jump_to_bar(bar);
            }
            Msg::NextMarker(forward) => {
                let bar = self.bar();
                let mut indices = self
                    .doc
                    .score
                    .master_bars
                    .iter()
                    .enumerate()
                    .filter_map(|(i, b)| b.marker.as_ref().map(|_| i));
                let target = if forward {
                    indices.find(|&i| i > bar)
                } else {
                    indices.rfind(|&i| i < bar)
                };
                if let Some(i) = target {
                    self.jump_to_bar(i);
                }
            }
            Msg::Beaming(action) => self.beaming(action),
            Msg::SustainPedal => self.toggle_pedal(),
            Msg::Timer => {
                if let Some(n) = self.timer_target() {
                    self.edit(Change::Timer(n.beat));
                } else {
                    self.status = "Select a note or rest before adding a timer".into();
                }
            }
            Msg::InsertBar => self.current_bar_edit(true),
            Msg::DeleteBar => self.current_bar_edit(false),
            Msg::Bar(bar) if !self.playing && self.simile(bar).is_some() => self.focus_simile(bar),
            Msg::Bar(bar) => {
                if let Some(t) = self
                    .doc
                    .sequence
                    .time_of(cecilia_audio::Location { bar, tick: 0 })
                {
                    self.clear_selection();
                    self.seek(t);
                } else {
                    // An ending absent from the play order still needs an edit cursor.
                    let n = self.bar_start(bar);
                    if self.doc.editable(n) {
                        self.focus_note(n);
                    }
                }
            }
            Msg::StepTrack(forward) => self.step_track(forward),
            Msg::Track(track) => {
                let t = &self.doc.score.tracks[track];
                if tracks::editable(t) {
                    if track != self.doc.track {
                        self.doc.active_voice = 0;
                    }
                    if self.playing && track != self.doc.track {
                        // Keep the original beat boundaries, never edit the old track from the new one.
                        self.detached_range = self.playback_span();
                        self.selected = None;
                        self.range_anchor = None;
                    } else if !self.playing {
                        self.clear_selection();
                    }
                    self.doc.switch(track);
                    if self.focus != 0 {
                        self.update_mix(None);
                    }
                    self.page = 0;
                    self.follow();
                    self.cache.get_mut().clear();
                }
            }
            Msg::ResetMute | Msg::ResetSolo => {
                let solo = matches!(msg, Msg::ResetSolo);
                let affected: Vec<_> = self
                    .doc
                    .score
                    .tracks
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| if solo { t.solo } else { t.mute })
                    .map(|(i, _)| i)
                    .collect();
                if !affected.is_empty() {
                    self.edit(Change::ResetMonitor { solo, affected });
                }
            }
            Msg::PlayingStyle(i, _) | Msg::Stringed(i, _) => {
                let track = &self.doc.score.tracks[i];
                if !self.playing && !track.is_percussion() {
                    match msg {
                        Msg::PlayingStyle(_, style) if style != track.playing_style => {
                            self.edit(Change::PlayingStyle(i, style))
                        }
                        Msg::Stringed(_, enabled) if enabled == track.piano_mode => {
                            self.edit(Change::PianoMode(i, !enabled))
                        }
                        _ => {}
                    }
                }
            }
            Msg::AutoLetRing(on) => {
                let i = self.doc.track;
                if !self.playing && !self.drums() && self.doc.score.tracks[i].auto_let_ring != on {
                    self.edit(Change::AutoLetRing(i, on));
                }
            }
            Msg::Mute(i)
            | Msg::Solo(i)
            | Msg::Volume(i, _)
            | Msg::Pan(i, _)
            | Msg::AutoBrush(i, _)
            | Msg::Accentuation(i, _)
            | Msg::PalmIntensity(i, _) => {
                if matches!(
                    msg,
                    Msg::PalmIntensity(..) | Msg::AutoBrush(..) | Msg::Accentuation(..)
                ) && (self.playing || self.doc.score.tracks[i].is_percussion())
                {
                    return Task::none();
                }
                let mut level = Levels::from(&self.doc.score.tracks[i]);
                match msg {
                    Msg::Mute(_) => {
                        level.mute ^= true;
                        level.solo = false;
                    }
                    Msg::Solo(_) => {
                        level.solo ^= true;
                        level.mute = false;
                    }
                    Msg::Volume(_, v) => level.volume = v.min(127),
                    Msg::Pan(_, v) => level.pan = v.min(127),
                    Msg::PalmIntensity(_, v) => level.palm_intensity = v.min(100),
                    Msg::AutoBrush(_, v) => level.auto_brush = v,
                    Msg::Accentuation(_, v) => level.auto_accentuation = v.min(5),
                    _ => unreachable!(),
                }
                if level != Levels::from(&self.doc.score.tracks[i]) {
                    let drag = fader.then_some((i, std::mem::discriminant(&msg)));
                    if drag.is_some()
                        && self.mixing == drag
                        && matches!(self.history.last(), Some(Change::Mixer(track,_)) if *track==i)
                    {
                        self.exchange(Change::Mixer(i, level));
                        if matches!(self.history.last(),Some(Change::Mixer(_,original)) if *original==level)
                        {
                            self.history.pop();
                            if !self.dirty() {
                                self.clear_draft()
                            }
                            self.mixing = None;
                        }
                    } else {
                        self.edit(Change::Mixer(i, level));
                        self.mixing = drag;
                    }
                }
            }
            Msg::MixEnd | Msg::MixerScroll(_) => {}
            Msg::Focus(v) => {
                self.focus = v.clamp(-100, 100);
                self.update_mix(None);
            }
            Msg::Info(field, action) => self.edit_info(field, action),
            Msg::MoreInfo => self.info.more ^= true,
            Msg::FocusInfo(field) => {
                self.panels[2] = true;
                self.track_info = false;
                self.info.more |= !matches!(field, song::Field::Title | song::Field::Artist);
                return self.info.focus(field);
            }
            Msg::SpeedStep(up) => self.adjust_speed(up),
            Msg::Speed(v) => self.relative_speed(v),
            Msg::Relative => {
                let mode = if self.practice.mode == practice::Mode::Relative {
                    practice::Mode::Original
                } else {
                    practice::Mode::Relative
                };
                let _ = self.apply_practice(practice::Settings {
                    mode,
                    ..self.practice
                });
            }
            Msg::Countdown | Msg::Metronome | Msg::Loop => {
                match msg {
                    Msg::Countdown => {
                        self.practice.count = if self.practice.count == 0 {
                            self.last_count
                        } else {
                            0
                        }
                    }
                    Msg::Metronome => self.practice.metronome ^= true,
                    _ => self.looping ^= true,
                }
                self.audio_settings();
            }
            Msg::MasterPan(_) | Msg::Master(_) => {
                if let Msg::MasterPan(v) = msg {
                    self.master_pan = v.clamp(-100, 100);
                }
                if let Msg::Master(v) = msg {
                    self.master = v;
                }
                if let Some(p) = &self.player {
                    p.set_mix(self.master_mix());
                }
            }
            Msg::NextField(reverse) => self.cycle_input(reverse),
            Msg::BodyHit(hit) => hit.toggle(self),
            Msg::Wah(wah) => {
                if let Some(remove) = self.wah_state(wah) {
                    self.edit_beats(|b| {
                        if !b.notes.is_empty() {
                            b.effects.wah = (!remove).then_some(wah);
                        }
                    });
                }
            }
            Msg::BarVibrato(wide) => {
                let first = self.sounding_beats().next();
                if let Some(target) = first {
                    let set = !target.effects.vibrato || target.effects.wide_vibrato != wide;
                    self.edit_beats(|beat| {
                        if !beat.notes.is_empty() {
                            beat.effects.vibrato = set;
                            beat.effects.wide_vibrato = set && wide;
                        }
                    });
                }
            }
            Msg::Grace(kind) => self.toggle_grace(kind),
            Msg::Triplet => {
                let triplet = cecilia_core::Tuplet::TRIPLET;
                self.set_tuplet((self.current_tuplet() != Some(triplet)).then_some(triplet));
            }
            Msg::Tool(t @ (Tool::Accent(_) | Tool::Staccato | Tool::Resonance(_))) => {
                self.toggle_articulation(t)
            }
            Msg::Tool(Tool::Fade(kind)) => self.toggle_fade(kind),
            Msg::Tool(Tool::Dynamic(v)) => self.set_dynamic(v),
            Msg::Tool(tool) if self.range_anchor.is_some() && tool.links_notes() => {
                if let Some(n) = self.selected {
                    self.toggle_links(tool, n.string);
                }
            }
            Msg::Tool(t @ Tool::Slide(kind)) if !t.links_notes() => self.toggle_slide_end(kind),
            Msg::Tool(tool) => {
                if let Some(n) = self.selected {
                    let mut beat = self.doc.beat(n).clone();
                    if tool == Tool::Dead && beat.notes.is_empty() && beat.dynamic.is_none() {
                        beat.dynamic = Some(self.doc.entry_velocity(n));
                    }
                    tool.apply(&mut beat, n.string);
                    if beat != *self.doc.beat(n) {
                        self.edit(Change::Note(n, Box::new(beat)));
                    }
                }
            }
            Msg::StaffPick(n, d) => {
                if self.doc.select_staff(n) {
                    self.input = Notation::Standard;
                    self.select_line(n, d);
                }
            }
            Msg::Pick(n) | Msg::NumberPick(n) => {
                if self.doc.select_staff(n) {
                    self.input = if matches!(msg, Msg::NumberPick(_)) {
                        Notation::Jianpu
                    } else {
                        Notation::Tab
                    };
                    self.empty_line = None;
                    self.focus_note(n);
                }
            }
            Msg::Octave(kind) => {
                if let Some(active) = self.octave_state(kind) {
                    let next = if active {
                        cecilia_core::Ottava::None
                    } else {
                        kind
                    };
                    self.edit_beats(|b| {
                        if !b.empty {
                            b.effects.ottava = next
                        }
                    });
                }
            }
            Msg::Pitch(action) => {
                if let Err(e) = self.pitch_edit(action) {
                    self.status = e.into();
                }
            }
            Msg::Digit(d) if self.drums() => self.drum_digit(d),
            Msg::Digit(d) if self.input_mode() == Notation::Jianpu => {
                if let Err(e) = self.enter_number(d) {
                    self.status = e.into();
                }
            }
            Msg::Digit(d) if self.on_standard() => {
                if let Err(e) = self.enter_string(d) {
                    self.status = e.into();
                }
            }
            Msg::Digit(d) => self.digit(d),
            Msg::Redo => {
                if let Some(change) = self.redo.pop() {
                    let old = self.exchange(change);
                    self.history.push(old);
                    if !self.dirty() {
                        self.clear_draft()
                    }
                }
            }
            Msg::Undo => self.undo(),
            Msg::Toggle if self.playing => self.pause(),
            Msg::Toggle => self.play(),
            Msg::Tick => self.tick(),
            Msg::Seek(t) => {
                self.clear_selection();
                self.seek(t);
            }
            Msg::Page(p) => {
                if p >= self.doc.layout.pages.len() {
                    return Task::none();
                }
                self.pause();
                self.clear_selection();
                self.page = p;
                self.cache.get_mut().clear();
                if let Some(system) = self.doc.layout.systems.iter().find(|s| s.page == p)
                    && let Some(time) = self.doc.sequence.time_of(cecilia_audio::Location {
                        bar: system.first_bar,
                        tick: 0,
                    })
                {
                    self.seek(time);
                }
            }
        }
        // A fretboard click can focus and then delete an upper chord tone in one action.
        // Only project the selection onto the visible bass after the edit has used its target.
        if !tick {
            if self.drums() {
                self.sync_drum_cursor();
            } else {
                self.sync_number_cursor();
            }
        }
        Task::none()
    }
}

fn shortcut(key: Key, modifiers: keyboard::Modifiers) -> Option<Msg> {
    use cecilia_core::{Accent, Fading, Slap};
    use keyboard::Modifiers as M;
    match key {
        Key::Named(Named::Tab) if modifiers == M::CTRL || modifiers == M::CTRL | M::SHIFT => {
            Some(Msg::StepTab(!modifiers.shift()))
        }
        Key::Named(k @ (Named::ArrowLeft | Named::ArrowRight))
            if modifiers == M::COMMAND | M::ALT =>
        {
            Some(Msg::NextMarker(k == Named::ArrowRight))
        }
        Key::Named(k) if modifiers == M::COMMAND | M::SHIFT => match k {
            Named::ArrowLeft => Some(Msg::ExtendBars(-1)),
            Named::ArrowRight => Some(Msg::ExtendBars(1)),
            Named::Home => Some(Msg::ExtendBars(isize::MIN)),
            Named::End => Some(Msg::ExtendBars(isize::MAX)),
            _ => None,
        },
        Key::Named(k @ (Named::Home | Named::End))
            if modifiers.is_empty() || modifiers == M::SHIFT =>
        {
            Some(Msg::BarEdge {
                end: k == Named::End,
                extend: modifiers.shift(),
            })
        }
        Key::Named(Named::ArrowUp | Named::ArrowDown) if modifiers == M::SHIFT => {
            Some(Msg::SelectBeat)
        }
        Key::Named(Named::Delete) if modifiers == M::SHIFT => Some(Msg::DeleteBeats),
        Key::Named(Named::Insert) if modifiers == M::CTRL => Some(Msg::InsertBeat),
        Key::Named(Named::Delete) if modifiers == M::CTRL => Some(Msg::DeleteBar),
        Key::Named(Named::Insert) if modifiers.is_empty() => Some(Msg::InsertBar),
        #[cfg(target_os = "macos")]
        Key::Character(c) if modifiers == M::CTRL || modifiers == M::CTRL | M::SHIFT => {
            match c.as_str() {
                "=" | "+" => Some(Msg::InsertBeat),
                "-" if !modifiers.shift() => Some(Msg::DeleteBar),
                _ => None,
            }
        }
        Key::Named(k) if modifiers == keyboard::Modifiers::COMMAND => match k {
            Named::F6 => Some(Msg::Instrument(instruments::Action::Fretboard)),
            Named::F9 => Some(Msg::Relative),
            Named::ArrowUp => Some(Msg::StepTrack(false)),
            Named::ArrowDown => Some(Msg::StepTrack(true)),
            Named::ArrowLeft => Some(Msg::Jump(-1)),
            Named::ArrowRight => Some(Msg::Jump(1)),
            Named::Home => Some(Msg::Jump(isize::MIN)),
            Named::End => Some(Msg::Jump(isize::MAX)),
            _ => None,
        },
        Key::Named(k @ (Named::ArrowUp | Named::ArrowDown))
            if modifiers == keyboard::Modifiers::ALT | keyboard::Modifiers::SHIFT =>
        {
            Some(Msg::Pitch(pitch::Action::Semitone(k == Named::ArrowUp)))
        }
        Key::Character(c)
            if modifiers == keyboard::Modifiers::COMMAND | keyboard::Modifiers::ALT
                && matches!(c.as_str(), "7" | "8" | "9") =>
        {
            Some(Msg::Pitch(match c.as_str() {
                "7" => pitch::Action::Set(-2),
                "9" => pitch::Action::Set(2),
                _ => pitch::Action::Cycle,
            }))
        }
        Key::Character(c) if modifiers.command() => match c.as_str() {
            "g" | "G" if modifiers == M::COMMAND => Some(Msg::Commands(":")),
            "e" | "E" => Some(Msg::Commands(if modifiers.alt() {
                "@"
            } else if modifiers.shift() {
                ">"
            } else {
                ""
            })),
            #[cfg(target_os = "macos")]
            "+" | "=" if !modifiers.alt() && (c.as_str() == "+" || modifiers.shift()) => {
                Some(Msg::InsertBar)
            }
            #[cfg(target_os = "macos")]
            "-" if modifiers == M::COMMAND => Some(Msg::DeleteBeats),
            "=" | "+" if modifiers.alt() => Some(Msg::Marker),
            "$" | "4" if modifiers.shift() || c.as_str() == "$" => {
                Some(Msg::Tool(Tool::Tap(Slap::Pop)))
            }
            "=" | "+" | ">" => Some(Msg::ZoomStep(true)),
            "-" | "<" => Some(Msg::ZoomStep(false)),
            "," if modifiers == M::COMMAND => Some(Msg::Settings),
            "," | "." if modifiers.shift() => Some(Msg::ZoomStep(c.as_str() == ".")),
            "%" if !modifiers.alt() => Some(Msg::Simile(2)),
            "5" if modifiers.shift() && !modifiers.alt() => Some(Msg::Simile(2)),
            "0" => Some(Msg::Zoom(100)),
            "d" | "D" | "u" | "U" if !modifiers.alt() => Some(Msg::Stroke(stroke::Gesture::new(
                matches!(c.as_str(), "d" | "D"),
                modifiers.shift(),
            ))),
            "/" => Some(Msg::Feel),
            "k" => Some(Msg::KeySignature),
            "7" | "8" | "9" if modifiers == keyboard::Modifiers::COMMAND => Some(Msg::Pitch(
                pitch::Action::Set(c.as_bytes()[0] as i8 - b'8' as i8),
            )),
            "1" | "2" | "3" | "4" => Some(Msg::Voice((c.as_bytes()[0] - b'1') as usize)),
            "c" | "C" if modifiers == keyboard::Modifiers::COMMAND | keyboard::Modifiers::SHIFT => {
                Some(Msg::CopyTracks)
            }
            "x" | "X" if modifiers == keyboard::Modifiers::COMMAND | keyboard::Modifiers::SHIFT => {
                Some(Msg::CutTracks)
            }
            "c" if modifiers == keyboard::Modifiers::COMMAND => Some(Msg::Copy),
            "x" if modifiers == keyboard::Modifiers::COMMAND => Some(Msg::Cut),
            "v" | "V" if modifiers.shift() => Some(Msg::PasteSpecial),
            "v" if modifiers == keyboard::Modifiers::COMMAND => Some(Msg::Paste),
            "a" => Some(Msg::SelectAll),
            "t" => Some(Msg::Meter),
            "." => Some(Msg::Tool(Tool::Dots(2))),
            "m" => Some(Msg::MultiVoice),
            "n" if modifiers.alt() => Some(Msg::AddTrack),
            "r" if modifiers.alt() => Some(Msg::Manage(None, tracks::Action::Delete)),
            "n" => Some(Msg::New),
            "o" => Some(Msg::Open),
            "b" | "B" if modifiers == M::COMMAND => Some(Msg::Home),
            "s" | "S" => Some(if modifiers.shift() {
                Msg::SaveAs
            } else {
                Msg::Save
            }),
            "p" | "P" if !modifiers.alt() => Some(if modifiers.shift() {
                Msg::ExportPdf
            } else {
                Msg::Print
            }),
            "z" | "Z" => Some(if modifiers.shift() {
                Msg::Redo
            } else {
                Msg::Undo
            }),
            _ => None,
        },
        Key::Named(k @ (Named::ArrowLeft | Named::ArrowRight))
            if modifiers == keyboard::Modifiers::ALT =>
        {
            Some(Msg::Listen(Some(k == Named::ArrowRight)))
        }
        Key::Named(Named::ArrowLeft | Named::ArrowRight)
            if modifiers == keyboard::Modifiers::SHIFT =>
        {
            Some(Msg::ExtendStep(matches!(
                key,
                Key::Named(Named::ArrowRight)
            )))
        }
        Key::Character(c)
            if modifiers == keyboard::Modifiers::ALT | keyboard::Modifiers::SHIFT
                && c.eq_ignore_ascii_case("l") =>
        {
            Some(Msg::FreeTime)
        }
        Key::Character(c) if modifiers == M::ALT | M::SHIFT && matches!(c.as_str(), "," | "<") => {
            Some(Msg::Tool(Tool::Fade(Fading::Swell)))
        }
        Key::Character(c) if modifiers == keyboard::Modifiers::SHIFT => match c.as_str() {
            "\\" | "|" => Some(Msg::FreeTime),
            "5" | "%" => Some(Msg::Simile(1)),
            "i" | "I" => Some(Msg::Mark(marks::Action::Barre)),
            "r" | "R" => Some(Msg::Mark(marks::Action::Rasgueado)),
            "s" | "S" => Some(Msg::Mark(marks::Action::Scale)),
            "h" | "H" => Some(Msg::Mark(marks::Action::Legato)),
            "w" | "W" => Some(Msg::Whammy),
            ";" | ":" => Some(Msg::Tool(Tool::Accent(Accent::Heavy))),
            "1" | "!" => Some(Msg::Tool(Tool::Staccato)),
            "4" | "$" => Some(Msg::Tool(Tool::Tap(Slap::Slap))),
            "9" | "(" => Some(Msg::Tool(Tool::LeftTap)),
            "0" | ")" => Some(Msg::Tool(Tool::Tap(Slap::Tap))),
            "," | "<" => Some(Msg::Tool(Tool::Fade(Fading::In))),
            "." | ">" => Some(Msg::Tool(Tool::Fade(Fading::Out))),
            "2" | "@" => Some(Msg::Timer),
            "=" | "+" => Some(Msg::Adjust(true)),
            "l" | "L" => Some(Msg::TieBeat),
            "p" | "P" => Some(Msg::Tool(Tool::Resonance(resonance::Kind::Palm))),
            "u" => Some(Msg::Tool(Tool::Pick(cecilia_core::StrokeDirection::Up))),
            "d" => Some(Msg::Tool(Tool::Pick(cecilia_core::StrokeDirection::Down))),
            _ => None,
        },
        Key::Character(c) if modifiers == keyboard::Modifiers::ALT => match c.as_str() {
            "o" => Some(Msg::Wah(cecilia_core::Wah::OPEN)),
            "c" => Some(Msg::Wah(cecilia_core::Wah::CLOSED)),
            "<" => Some(Msg::Tool(Tool::Fade(Fading::Swell))),
            "v" => Some(Msg::Whammy),
            "w" => Some(Msg::BarVibrato(true)),
            "g" => Some(Msg::Grace(cecilia_core::GracePlacement::On)),
            "y" => Some(Msg::Harmonic),
            "s" => Some(Msg::Tool(Tool::Slide(cecilia_core::SlideKind::Shift))),
            _ => None,
        },
        Key::Named(Named::Tab)
            if modifiers.is_empty() || modifiers == keyboard::Modifiers::SHIFT =>
        {
            Some(Msg::NextField(modifiers.shift()))
        }
        _ if !modifiers.is_empty() => None,
        Key::Named(Named::F2) => Some(Msg::Panel(0)),
        Key::Named(Named::F3) => Some(Msg::Multitrack),
        Key::Named(Named::F4) => Some(Msg::CheckBars),
        Key::Named(Named::F5) => Some(Msg::ToggleInspector(false)),
        Key::Named(Named::F6) => Some(Msg::ToggleInspector(true)),
        Key::Named(Named::F7) => Some(Msg::Stylesheet),
        Key::Named(Named::F8) => Some(Msg::Panel(1)),
        Key::Named(Named::F9) => Some(Msg::Loop),
        Key::Named(Named::F10) => Some(Msg::Tempo),
        Key::Named(Named::Escape) => Some(Msg::Cancel),
        Key::Named(Named::Enter) => Some(Msg::Create),
        Key::Named(Named::ArrowUp) => Some(Msg::String(-1)),
        Key::Named(Named::ArrowDown) => Some(Msg::String(1)),
        Key::Named(Named::Backspace | Named::Delete) => Some(Msg::Delete),
        Key::Named(Named::ArrowLeft) => Some(Msg::Step(false)),
        Key::Named(Named::ArrowRight) => Some(Msg::Step(true)),
        Key::Named(Named::Space) => Some(Msg::Toggle),
        Key::Character(c) if c.len() == 1 => match c.as_str() {
            "+" => Some(Msg::Adjust(true)),
            "-" => Some(Msg::Adjust(false)),
            "|" => Some(Msg::FreeTime),
            "%" => Some(Msg::Simile(1)),
            "@" => Some(Msg::Timer),
            "f" => Some(Msg::Fermata),
            "k" => Some(Msg::Mark(marks::Action::Clef)),
            ":" => Some(Msg::Tool(Tool::Accent(Accent::Heavy))),
            ";" => Some(Msg::Tool(Tool::Accent(Accent::Normal))),
            "!" => Some(Msg::Tool(Tool::Staccato)),
            "$" => Some(Msg::Tool(Tool::Tap(Slap::Slap))),
            "(" => Some(Msg::Tool(Tool::LeftTap)),
            ")" => Some(Msg::Tool(Tool::Tap(Slap::Tap))),
            "<" => Some(Msg::Tool(Tool::Fade(Fading::In))),
            ">" => Some(Msg::Tool(Tool::Fade(Fading::Out))),
            "t" => Some(Msg::BeatText(None)),
            "a" => Some(Msg::Chord),
            "n" => Some(Msg::Trill),
            "g" => Some(Msg::Grace(cecilia_core::GracePlacement::Before)),
            "b" => Some(Msg::Bend),
            "l" => Some(Msg::Tie),
            "c" => Some(Msg::CopyLastBeat),
            "[" => Some(Msg::RepeatStart),
            "]" => Some(Msg::RepeatEnd),
            "d" | "D" => Some(Msg::Directions),
            "r" => Some(Msg::Tool(Tool::Rest)),
            "." => Some(Msg::Tool(Tool::Dots(1))),
            "/" => Some(Msg::Triplet),
            "h" => Some(Msg::Tool(Tool::Hammer)),
            "x" => Some(Msg::Tool(Tool::Dead)),
            "y" => Some(Msg::Tool(Tool::Natural)),
            "s" => Some(Msg::Tool(Tool::Slide(cecilia_core::SlideKind::Legato))),
            "i" => Some(Msg::Tool(Tool::Resonance(resonance::Kind::Ring))),
            "w" => Some(Msg::BarVibrato(false)),
            "v" => Some(Msg::Tool(Tool::Vibrato)),
            "o" => Some(Msg::Tool(Tool::Ghost)),
            _ => c.parse().ok().map(Msg::Digit),
        },
        _ => None,
    }
}
