use crate::appearance::{Scheme, colors};
use crate::document::ScoreView;
mod settings;
use crate::{App, Instrument, Msg, Studio, Tool};
use cecilia_core::Slap;
use iced::widget::column;
use iced::{
    Center, Color, Element, Fill, Font, Theme, border, color,
    font::{Family, Weight},
    widget::{tooltip::Position, *},
};
mod backing;
mod beaming;
mod bend;
mod chord;
mod dialog;
mod fingering;
mod home;
mod instruments;
mod marks;
mod menu;
mod midi;
mod mixer;
mod palette;
mod paper;
mod picture;
mod practice;
pub(crate) mod rhythm;
mod scales;
mod song;
mod tempo;
mod timeline;
mod tuning;

#[derive(Clone, Copy)]
struct Ui {
    palette: Scheme,
    lang: crate::locale::Language,
}
impl std::ops::Deref for Ui {
    type Target = crate::appearance::Palette;
    fn deref(&self) -> &Self::Target {
        self.palette
    }
}

// Pickers dispatch the original value even when two translations are identical.
#[derive(Clone, PartialEq)]
struct Choice<T> {
    value: T,
    label: String,
}
impl<T> std::fmt::Display for Choice<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

impl Ui {
    fn new(p: crate::preferences::Preferences) -> Self {
        Self {
            palette: p.theme,
            lang: p.language,
        }
    }
    fn tr(self, key: &str) -> &str {
        self.lang.tr(key)
    }
    fn choice<T: ToString>(self, value: T) -> Choice<T> {
        let label = self.tr(&value.to_string()).to_owned();
        Choice { value, label }
    }
}

const ZOOM_IN: &str = if cfg!(target_os = "macos") {
    "Zoom in  ⌘⇧."
} else {
    "Zoom in  Ctrl++"
};
const ZOOM_OUT: &str = if cfg!(target_os = "macos") {
    "Zoom out  ⌘⇧,"
} else {
    "Zoom out  Ctrl+−"
};
const ZOOM_RESET: &str = if cfg!(target_os = "macos") {
    "Reset zoom  ⌘0"
} else {
    "Reset zoom  Ctrl+0"
};
const PAPER: Color = color!(0xf5f5f5);
const BOLD: Font = Font {
    weight: Weight::Bold,
    ..Font::with_name("Helvetica Neue")
};
const SERIF: Font = Font {
    family: Family::Name("Times New Roman"),
    ..BOLD
};
type El<'a> = Element<'a, Msg>;

fn clock(t: f64) -> String {
    format!("{:02}:{:02}", t as u64 / 60, t as u64 % 60)
}

fn score_link(ui: Scheme, state: button::Status) -> button::Style {
    button::Style {
        text_color: if state == button::Status::Hovered {
            ui.tab
        } else {
            Color::BLACK
        },
        ..Default::default()
    }
}

fn paint(bg: Color, r: f32) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let ui = colors(theme);
        use button::Status::*;
        let selected = bg == ui.active;
        let fill = match (selected, status) {
            (true, Hovered) => iced::theme::palette::mix(ui.active, ui.selected, 0.018),
            (true, Pressed) => iced::theme::palette::mix(ui.active, ui.black, 0.15),
            (false, Hovered) => ui.hover,
            (false, Pressed) => ui.dark,
            _ => bg,
        };
        let border = border::rounded(r);
        let border = if selected {
            border.width(1).color(ui.edge)
        } else if bg == ui.btn && r > 0. {
            border.width(1).color(Color::WHITE.scale_alpha(0.08))
        } else {
            border
        };
        button::Style {
            background: Some(fill.into()),
            text_color: if status == Disabled {
                ui.muted
            } else if selected {
                ui.selected
            } else if ui.voices().contains(&fill) {
                ui.black
            } else {
                ui.white
            },
            border,
            ..Default::default()
        }
    }
}

fn key<'a>(
    label: impl Into<String>,
    action: Option<Msg>,
    w: f32,
    bg: Color,
    tip: &'static str,
) -> El<'a> {
    let label = label.into();
    let size = if w <= 32. {
        16.
    } else if label.chars().count() as f32 * 7. > w {
        11.
    } else {
        13.
    };
    let b = button(
        text(label)
            .wrapping(text::Wrapping::None)
            .size(size)
            .center()
            .width(Fill),
    )
    .width(w)
    .height(24)
    .padding([2, 0])
    .style(paint(bg, 4.))
    .on_press_maybe(action);
    tooltip(b, text(tip).size(12), Position::FollowCursor)
        .style(|t| container::background(colors(t).black))
        .into()
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!(
            "{}…",
            s.chars().take(n.saturating_sub(1)).collect::<String>()
        )
    } else {
        s.to_owned()
    }
}

impl Studio {
    pub fn view(&self) -> El<'_> {
        let ui = Ui::new(self.preferences);
        responsive(move |size| {
            let a = self.current();
            let w = size.width;
            let left = (w * 0.159).clamp(178., 231.);
            let right = (w * 0.179).clamp(191., 260.);
            let mut body = row![];
            if a.panels[0] {
                body = body.push(a.palette(ui, left));
            }
            let mut paper = column![];
            if a.design_mode {
                paper = paper.push(a.design_toolbar(ui, w));
            }
            paper = paper.push(responsive(move |viewport| {
                a.score_area(ui, size, viewport.width)
            }));
            if !a.doc.view.uses_design() {
                paper = paper.push(song::footer(ui, a, 1, 1.));
            }
            body = body.push(container(paper).width(Fill).height(Fill).style(move |_| {
                container::Style {
                    background: Some(PAPER.into()),
                    text_color: Some(Color::BLACK),
                    ..Default::default()
                }
            }));
            if a.panels[2] {
                body = body.push(a.inspector(ui, right, self.previewing_tuning()));
            }
            let mut root = column![a.toolbar(ui, w), self.tabbar(ui, w)];
            if a.drums() {
                if a.instruments.drums {
                    root = root.push(instruments::kit(ui, a));
                }
            } else {
                if a.instruments.scale && (a.instruments.fretboard || a.instruments.keyboard) {
                    root = root.push(instruments::scale(ui, &a.instruments));
                }
                if a.instruments.fretboard {
                    root = root.push(instruments::panel(ui, a, false, size.height));
                }
                if a.instruments.keyboard {
                    root = root.push(instruments::panel(ui, a, true, size.height));
                }
            }
            root = root.push(body.height(Fill));
            if a.backing.height(a.panels[1]) > 0. {
                root = root.push(backing::panel(ui, a));
            }
            if !a.status.is_empty() {
                root = root.push(
                    container(text(ui.lang.message(&a.status)).size(13))
                        .padding([4, 10])
                        .width(Fill)
                        .style(move |_| container::background(ui.btn)),
                )
            }
            if a.panels[1] {
                let eq = match &self.dialog {
                    Some(crate::studio::Dialog::Equalizer(i, _)) => Some(*i),
                    _ => None,
                };
                root = root.push(a.mixer(ui, w, size.height, self.mixer_scroll, eq));
            }
            let editor: El = container(root)
                .style(move |_| container::Style {
                    background: Some(ui.base.into()),
                    text_color: Some(ui.white),
                    ..Default::default()
                })
                .into();
            let editor: El = if a.voice_tools {
                let popup = container(opaque(a.voice_panel(ui)))
                    .align_right(Fill)
                    .padding(iced::Padding::new(10.).top(87. + a.instrument_height(size.height)));
                iced::widget::stack![editor, popup].into()
            } else {
                editor
            };
            let mut layers = iced::widget::stack![editor];
            if let Some(search) = &self.home {
                layers = layers.push(opaque(home::view(ui, self, search, size)));
            }
            let editor: El = layers.into();
            if let Some(crate::studio::Dialog::Equalizer(i, _)) = &self.dialog {
                let popup = mixer::equalizer::panel(ui, a, *i, size, self.mixer_scroll);
                iced::widget::stack![editor, opaque(popup)].into()
            } else if let Some(crate::studio::Dialog::TrackMenu(i)) = &self.dialog {
                let popup = mixer::track_menu(ui, a, *i, size.height, self.mixer_scroll);
                iced::widget::stack![editor, opaque(popup)].into()
            } else if let Some(dialog) = &self.dialog {
                iced::widget::stack![editor, opaque(dialog.view(self))].into()
            } else {
                editor
            }
        })
        .into()
    }

    fn tabbar(&self, ui: Ui, w: f32) -> El<'_> {
        let compact = w < 1190.;
        let drums = self.current().drums();
        let menu = |title: &'static str, items: &[&'static str], action: fn(&str) -> Msg| {
            menu::dropdown(
                ui,
                compact,
                title,
                items
                    .iter()
                    .filter(|&&value| !drums || !crate::drums::unsupported(&action(value)))
                    .map(|&value| Choice {
                        value,
                        label: menu::caption(ui, value),
                    })
                    .collect(),
                action,
            )
        };
        let document = menu(
            "File",
            &[
                "New…  ⌘N",
                "Open…  ⌘O",
                "Save  ⌘S",
                "Save as…  ⇧⌘S",
                "Export PDF…  ⇧⌘P",
                #[cfg(target_os = "macos")]
                "Print…  ⌘P",
                "Import MusicXML…",
                "Export MusicXML…",
                "Export compressed MusicXML…",
                "Export MIDI…",
                "Import MIDI…",
                "Export PNG…",
                "Export SVG…",
                "Stylesheet  F7",
                "Settings…  ⌘,",
            ],
            |label| match label {
                "New…  ⌘N" => Msg::New,
                "Open…  ⌘O" => Msg::Open,
                "Save  ⌘S" => Msg::Save,
                "Save as…  ⇧⌘S" => Msg::SaveAs,
                "Export PDF…  ⇧⌘P" => Msg::ExportPdf,
                "Import MusicXML…" => Msg::ImportMusicXml,
                "Export MusicXML…" => Msg::ExportMusicXml(false),
                "Export compressed MusicXML…" => Msg::ExportMusicXml(true),
                "Export MIDI…" => Msg::ExportMidi,
                "Import MIDI…" => Msg::ImportMidi,
                "Export PNG…" => Msg::ExportPicture(crate::picture::Format::Png),
                "Export SVG…" => Msg::ExportPicture(crate::picture::Format::Svg),
                "Stylesheet  F7" => Msg::Stylesheet,
                "Settings…  ⌘," => Msg::Settings,
                _ => Msg::Print,
            },
        )
        .width(if compact { 110 } else { 132 });
        const INSERT_BEAT: &str = if cfg!(target_os = "macos") {
            "Insert beat  ⌃+"
        } else {
            "Insert beat  Ctrl+Ins"
        };
        const DELETE_BEATS: &str = if cfg!(target_os = "macos") {
            "Delete beat  ⌘−"
        } else {
            "Delete beat  Shift+Del"
        };
        const INSERT_BAR: &str = if cfg!(target_os = "macos") {
            "Insert bar  ⌘+"
        } else {
            "Insert bar  Ins"
        };
        const DELETE_BAR: &str = if cfg!(target_os = "macos") {
            "Delete bar  ⌃−"
        } else {
            "Delete bar  Ctrl+Del"
        };
        let edit = menu(
            "Edit",
            &[
                "Undo  ⌘Z",
                "Redo  ⇧⌘Z",
                INSERT_BEAT,
                DELETE_BEATS,
                "Select beat  ⇧↑",
                "Cut  ⌘X",
                "Copy  ⌘C",
                "Copy previous beat  C",
                "Paste  ⌘V",
                "Cut tracks  ⇧⌘X",
                "Copy tracks  ⇧⌘C",
                "Paste special…  ⇧⌘V",
                "Select all  ⌘A",
                "Automation…  F10",
                "Go to bar…",
            ],
            |label| match label {
                "Go to bar…" => Msg::Commands(":"),
                "Undo  ⌘Z" => Msg::Undo,
                "Redo  ⇧⌘Z" => Msg::Redo,
                INSERT_BEAT => Msg::InsertBeat,
                DELETE_BEATS => Msg::DeleteBeats,
                "Select beat  ⇧↑" => Msg::SelectBeat,
                "Cut  ⌘X" => Msg::Cut,
                "Copy  ⌘C" => Msg::Copy,
                "Copy previous beat  C" => Msg::CopyLastBeat,
                "Paste  ⌘V" => Msg::Paste,
                "Cut tracks  ⇧⌘X" => Msg::CutTracks,
                "Copy tracks  ⇧⌘C" => Msg::CopyTracks,
                "Paste special…  ⇧⌘V" => Msg::PasteSpecial,
                "Automation…  F10" => Msg::Tempo,
                _ => Msg::SelectAll,
            },
        )
        .width(if compact { 96 } else { 125 });
        let score = &self.current().doc.score;
        let bars = menu(
            "Bar",
            &[
                INSERT_BAR,
                DELETE_BAR,
                "Key signature…",
                "Time signature…",
                if score.anacrusis {
                    "✓ Pickup bar"
                } else {
                    "Pickup bar"
                },
                if score.master_bars[self.current().bar()].free_time {
                    "✓ Free time  |"
                } else {
                    "Free time  |"
                },
                "Triplet feel…",
                "Double barline",
                "Repeat previous bar  %",
                "Repeat two bars  ⌘%",
                "Repeat start",
                "Rehearsal mark…",
                "Directions…  D",
                "Repeat end…",
                "8va up",
                "8vb down",
                "15ma up",
                "15mb down",
            ],
            |action| match action {
                INSERT_BAR => Msg::InsertBar,
                DELETE_BAR => Msg::DeleteBar,
                "Double barline" => Msg::DoubleBar,
                "Repeat previous bar  %" => Msg::Simile(1),
                "Repeat two bars  ⌘%" => Msg::Simile(2),
                "8va up" => Msg::Octave(cecilia_core::Ottava::Ottava),
                "8vb down" => Msg::Octave(cecilia_core::Ottava::OttavaBassa),
                "15ma up" => Msg::Octave(cecilia_core::Ottava::Quindicesima),
                "15mb down" => Msg::Octave(cecilia_core::Ottava::QuindicesimaBassa),
                "Repeat start" => Msg::RepeatStart,
                "Repeat end…" => Msg::RepeatEnd,
                "Rehearsal mark…" => Msg::Endings,
                "Directions…  D" => Msg::Directions,
                "Pickup bar" | "✓ Pickup bar" => Msg::Pickup,
                "Free time  |" | "✓ Free time  |" => Msg::FreeTime,
                "Triplet feel…" => Msg::Feel,
                "Key signature…" => Msg::KeySignature,
                _ => Msg::Meter,
            },
        );
        let sections = menu::sections(ui, compact, self.current());
        let tools = menu(
            "Tools",
            &[
                "Scales…",
                "Transpose…",
                "Automatic finger positioning…",
                "Let ring options…",
                "Palm mute options…",
                "Check bar duration  F4",
                "Bar Arranger",
                "Adjust rests to fit",
                "Move / swap voices…",
                "Command palette  ⌘E",
                "Expression  ⇧⌘E",
                "Actions  ⌥⌘E",
                "Text…  T",
                "Timer  @",
                "Custom tuplet…",
                "Left fingering…",
                "Right fingering…",
                "Fermata…",
                "Select all  ⌘A",
                "Scale diagram…  ⇧S",
            ],
            |action| match action {
                "Command palette  ⌘E" => Msg::Commands(""),
                "Expression  ⇧⌘E" => Msg::Commands(">"),
                "Actions  ⌥⌘E" => Msg::Commands("@"),
                "Timer  @" => Msg::Timer,
                "Text…  T" => Msg::BeatText(None),
                "Scales…" => Msg::Scales,
                "Scale diagram…  ⇧S" => Msg::Mark(crate::marks::Action::Scale),
                "Transpose…" => Msg::Transpose,
                "Automatic finger positioning…" => Msg::AutoPosition,
                "Bar Arranger" => Msg::ArrangeBars,
                "Fermata…" => Msg::Fermata,
                "Custom tuplet…" => Msg::Tuplet,
                "Check bar duration  F4" => Msg::CheckBars,
                "Adjust rests to fit" => Msg::FitBars,
                "Move / swap voices…" => Msg::VoiceTools,
                "Left fingering…" => Msg::Fingering(crate::fingering::Hand::Left),
                "Right fingering…" => Msg::Fingering(crate::fingering::Hand::Right),
                "Let ring options…" => Msg::ResonanceOptions(crate::resonance::Kind::Ring),
                "Palm mute options…" => Msg::ResonanceOptions(crate::resonance::Kind::Palm),
                _ => Msg::SelectAll,
            },
        )
        .width(if compact { 115 } else { 155 });
        let display = menu(
            "View",
            &[
                "Pages",
                "Page row",
                "Grid",
                "Scroll",
                "Continuous",
                "Single line",
                ZOOM_IN,
                ZOOM_OUT,
                ZOOM_RESET,
                "Design mode",
                "Reset layout",
                "Multitrack  F3",
                if self.current().drums() {
                    "Drum kit  ⌘F6"
                } else {
                    "Fretboard  ⌘F6"
                },
                if self.current().drums() {
                    "Track inspector"
                } else {
                    "Piano keyboard"
                },
                if self.current().backing.visible {
                    "✓ Audio track"
                } else {
                    "Audio track"
                },
                if self.current().bar_errors {
                    "✓ Bar errors"
                } else {
                    "Bar errors"
                },
                "Tool panel",
                "Overview",
                "Inspector",
                "Theme settings…  ⌘,",
            ],
            |action| match action {
                "Pages" => Msg::ScoreView(ScoreView::Page),
                "Page row" => Msg::ScoreView(ScoreView::PageRow),
                "Grid" => Msg::ScoreView(ScoreView::Grid),
                "Scroll" => Msg::ScoreView(ScoreView::PageScroll),
                "Continuous" => Msg::ScoreView(ScoreView::Vertical),
                "Single line" => Msg::ScoreView(ScoreView::Horizontal),
                ZOOM_IN => Msg::ZoomStep(true),
                ZOOM_OUT => Msg::ZoomStep(false),
                ZOOM_RESET => Msg::Zoom(100),
                "Design mode" => Msg::Design(crate::design::Action::Toggle),
                "Reset layout" => Msg::Design(crate::design::Action::Reset),
                "Bar errors" | "✓ Bar errors" => Msg::BarErrors,
                "Track inspector" => Msg::Inspector(true),
                "Drum kit  ⌘F6" | "Fretboard  ⌘F6" => {
                    Msg::Instrument(crate::instruments::Action::Fretboard)
                }
                "Audio track" | "✓ Audio track" => Msg::Backing(crate::backing::Action::Toggle),
                "Piano keyboard" => Msg::Instrument(crate::instruments::Action::Keyboard),
                "Tool panel" => Msg::Panel(0),
                "Overview" => Msg::Panel(1),
                "Inspector" => Msg::Panel(2),
                "Theme settings…  ⌘," => Msg::Settings,
                _ => Msg::Multitrack,
            },
        );
        let tracks = menu(
            "Track",
            &[
                "Add track…  ⌥⌘N",
                "Track info…",
                "Add audio file",
                "Move up",
                "Move down",
                "Duplicate track",
                "Delete track…  ⌥⌘R",
                "Previous track",
                "Next track",
            ],
            |action| {
                use crate::tracks::Action::*;
                Msg::Manage(
                    None,
                    match action {
                        "Add audio file" => return Msg::AddRecording,
                        "Track info…" => Info,
                        "Previous track" => return Msg::StepTrack(false),
                        "Next track" => return Msg::StepTrack(true),
                        "Move up" => Up,
                        "Move down" => Down,
                        "Duplicate track" => Duplicate,
                        "Delete track…  ⌥⌘R" => Delete,
                        _ => return Msg::AddTrack,
                    },
                )
            },
        )
        .width(if compact { 85 } else { 124 });
        use crate::preview::Mode;
        use crate::voices::BodyHit;
        use cecilia_core::Fading;
        use cecilia_core::{Golpe, SlideKind::*};
        let effects = [
            "Pick scrape up",
            "Pick scrape down",
            "Legato slide  S",
            "Shift slide  ⌥S",
            "Slide in from below",
            "Slide in from above",
            "Slide out up",
            "Slide out down",
            "Hammer-on / Pull-off  H",
            "Bend…  B",
            "Whammy bar…  ⇧W",
            "Vibrato  V",
            "Wide vibrato",
            "Finger tap on body",
            "Thumb tap on body",
            "Dead slap",
            "Muted string  X",
            "Sustain pedal",
        ];
        let mut sounds = vec![
            "Play / Pause  Space",
            "Previous beat  ⌥←",
            "Preview beat",
            "Next beat  ⌥→",
            "Loop  F9",
            "Tempo and click…",
            if self.current().monitor_mode == Mode::Off {
                "✓ Preview off"
            } else {
                "Preview off"
            },
            if self.current().monitor_mode == Mode::Note {
                "✓ Preview note"
            } else {
                "Preview note"
            },
            if self.current().monitor_mode == Mode::Chord {
                "✓ Preview chord"
            } else {
                "Preview chord"
            },
            "Fade in",
            "Fade out",
            "Volume swell",
        ];
        let action = |name: &str| match name.trim_start_matches("✓ ") {
            "Pick scrape up" => Msg::Tool(Tool::Slide(PickScrapeUp)),
            "Pick scrape down" => Msg::Tool(Tool::Slide(PickScrapeDown)),
            "Legato slide  S" => Msg::Tool(Tool::Slide(Legato)),
            "Shift slide  ⌥S" => Msg::Tool(Tool::Slide(Shift)),
            "Slide in from below" => Msg::Tool(Tool::Slide(IntoFromBelow)),
            "Slide in from above" => Msg::Tool(Tool::Slide(IntoFromAbove)),
            "Slide out up" => Msg::Tool(Tool::Slide(OutUp)),
            "Slide out down" => Msg::Tool(Tool::Slide(OutDown)),
            "Hammer-on / Pull-off  H" => Msg::Tool(Tool::Hammer),
            "Bend…  B" => Msg::Bend,
            "Whammy bar…  ⇧W" => Msg::Whammy,
            "Vibrato  V" => Msg::Tool(Tool::Vibrato),
            "Wide vibrato" => Msg::Tool(Tool::WideVibrato),
            "Finger tap on body" => Msg::BodyHit(BodyHit::Golpe(Golpe::Finger)),
            "Thumb tap on body" => Msg::BodyHit(BodyHit::Golpe(Golpe::Thumb)),
            "Dead slap" => Msg::BodyHit(BodyHit::DeadSlap),
            "Muted string  X" => Msg::Tool(Tool::Dead),
            "Sustain pedal" => Msg::SustainPedal,
            "Previous beat  ⌥←" => Msg::Listen(Some(false)),
            "Preview beat" => Msg::Listen(None),
            "Next beat  ⌥→" => Msg::Listen(Some(true)),
            "Loop  F9" => Msg::Loop,
            "Tempo and click…" => Msg::Practice,
            "Preview off" => Msg::Monitor(Mode::Off),
            "Preview note" => Msg::Monitor(Mode::Note),
            "Preview chord" => Msg::Monitor(Mode::Chord),
            "Fade in" => Msg::Tool(Tool::Fade(Fading::In)),
            "Fade out" => Msg::Tool(Tool::Fade(Fading::Out)),
            "Volume swell" => Msg::Tool(Tool::Fade(Fading::Swell)),
            _ => Msg::Toggle,
        };
        let combined = w < 950. && !drums;
        let separate = w >= 950. && !drums;
        if combined {
            sounds.extend(effects);
        }
        let sound = menu(if combined { "Audio/FX" } else { "Sound" }, &sounds, action)
            .width(if compact { 102 } else { 130 });
        let mut tabs = row![
            menu::wide(document),
            menu::wide(edit),
            menu::wide(tracks),
            menu::wide(bars),
            menu::wide(sections),
            menu::wide(tools),
            menu::wide(display),
            menu::wide(sound)
        ]
        .spacing(1);
        let effects_width = if compact { 106. } else { 128. };
        if separate {
            tabs = tabs.push(menu::wide(
                menu("Effects", &effects, action).width(effects_width),
            ));
        }
        let used = if compact { 810. } else { 1040. };
        let count =
            (((w - used - if separate { effects_width } else { 0. }) / 146.) as usize).max(1);
        let start = self.active.saturating_sub(count - 1);
        if start > 0 {
            tabs = tabs.push(key(
                "‹",
                Some(Msg::Tab(start - 1)),
                24.,
                ui.btn,
                ui.tr("Previous tab"),
            ))
        }
        for (i, t) in self.tabs.iter().enumerate().skip(start).take(count) {
            let bg = if i == self.active { ui.tab } else { ui.btn };
            let label = format!(
                "{}{}",
                clip(&t.title(ui.lang).replace(['\n', '\r'], " "), 32),
                if t.dirty() { " •" } else { "" }
            );
            tabs = tabs.push(
                row![
                    button(text(label).font(BOLD).size(13).width(Fill).center())
                        .on_press(Msg::Tab(i))
                        .padding([4, 0])
                        .height(25)
                        .clip(true)
                        .style(paint(bg, 0.))
                        .width(Fill),
                    button(text("×").size(14))
                        .width(24)
                        .height(25)
                        .padding(4)
                        .on_press(Msg::CloseTab(i))
                        .style(paint(bg, 0.))
                ]
                .width(Fill),
            );
        }
        if start + count < self.tabs.len() {
            tabs = tabs.push(key(
                "›",
                Some(Msg::Tab(start + count)),
                24.,
                ui.btn,
                ui.tr("Next tab"),
            ))
        }
        tabs.push(key(
            "+",
            Some(Msg::New),
            25.,
            ui.btn,
            ui.tr("New guitar score  ⌘N"),
        ))
        .height(25)
        .into()
    }
}

impl App {
    fn design_toolbar(&self, ui: Ui, w: f32) -> El<'_> {
        use crate::design::Action::*;
        let bar = self.bar();
        let manual = bar > 0 && self.doc.score.design.line_start(bar).is_some();
        let mut tools = row![
            text(
                ui.lang
                    .format("Design mode · Bar {}", &[format_args!("{}", bar + 1)])
            )
            .size(13)
            .font(BOLD),
            key(
                if manual {
                    ui.tr("Join lines")
                } else {
                    ui.tr("Break line")
                },
                (bar > 0).then_some(Msg::Design(Break(bar))),
                72.,
                ui.btn,
                ui.tr("Toggle a line break before this bar")
            ),
            key(
                ui.tr("Reset layout"),
                (!self.doc.score.design.is_empty()).then_some(Msg::Design(Reset)),
                72.,
                ui.btn,
                ui.tr("Restore automatic layout")
            )
        ]
        .align_y(Center)
        .spacing(7);
        if w >= 1210. {
            tools = tools.push(
                text(ui.tr("Drag triangles to resize bars and notes to adjust spacing"))
                    .size(12)
                    .color(ui.dim),
            );
        }
        tools = tools.push(space().width(Fill)).push(key(
            ui.tr("Done"),
            Some(Msg::Design(Toggle)),
            54.,
            ui.active,
            ui.tr("Exit design mode  Esc"),
        ));
        container(tools)
            .padding([4, 10])
            .style(move |_| container::Style {
                background: Some(ui.base.into()),
                text_color: Some(ui.white),
                ..Default::default()
            })
            .into()
    }

    fn score_page(&self, ui: Ui, index: usize, size: iced::Size, width: f32) -> El<'_> {
        let a = self;
        let t = &a.doc.score.tracks[a.doc.track];
        let mut paper = column![song::header(ui, a, size, index + 1)];
        if index == 0 {
            let zoom = a.doc.page_zoom() * a.doc.score.page.spacing.font_factor() as f32;
            if a.doc.diagrams.placement.header()
                && let Some(header) = chord::header(
                    ui,
                    &a.doc.chords,
                    a.doc.diagrams.sizing,
                    a.doc.score.fingerings,
                    zoom,
                )
            {
                paper = paper.push(header);
            }
            paper = paper.push(
                button(
                    text(if t.is_percussion() {
                        "Drum Kit".into()
                    } else {
                        t.tuning_heading().unwrap_or_default()
                    })
                    .font(Font {
                        family: Family::Name("Times New Roman"),
                        ..Font::DEFAULT
                    })
                    .size(12. * zoom),
                )
                .padding([2. * zoom, 26. * zoom])
                .style(move |_, state| score_link(ui.palette, state))
                .on_press(if t.is_percussion() {
                    Msg::Instrument(crate::instruments::Action::Fretboard)
                } else {
                    Msg::Tuning
                }),
            );
        }
        let page = &a.doc.layout.pages[index];
        let scale = a.doc.sheet_scale(width);
        let sheet = iced::widget::stack![
            Element::new(a.sheet(index)),
            canvas(a.sheet(index)).width(Fill).height(Fill)
        ]
        .width(page.width as f32 * scale)
        .height(page.height as f32 * scale);
        let id = if a.page == index {
            "active-sheet"
        } else {
            "score-sheet"
        };
        // A horizontal score can be wider than the heading's viewport.
        let content_width = width.max(page.width as f32 * scale);
        let sheet = container(container(sheet).id(id)).center_x(content_width);
        column![paper.width(width), sheet].into()
    }

    fn score_area(&self, ui: Ui, size: iced::Size, width: f32) -> El<'_> {
        use crate::document::PAGE_GAP as GAP;
        let pages = self.doc.layout.pages.len();
        let zoom = self.doc.page_zoom();
        let cell = if self.doc.view.uses_design() {
            self.doc.paper_width() * zoom
        } else {
            width
        };
        let columns = self.doc.view.columns(pages, width, cell);
        let mut rows = column![].spacing(GAP);
        for start in (0..pages).step_by(columns) {
            let mut line = row![];
            let mut footer = row![].spacing(GAP);
            for index in start..(start + columns).min(pages) {
                if index != start {
                    line = line.push(
                        container(space())
                            .width(GAP)
                            .height(Fill)
                            .style(move |_| container::background(ui.desk)),
                    );
                }
                line = line.push(self.score_page(ui, index, size, cell));
                if self.doc.view.uses_design() {
                    let labels = song::footer(ui, self, index + 1, zoom);
                    footer = footer.push(
                        container(labels)
                            .width(cell)
                            .padding([4. * zoom, 0.])
                            .style(move |_| container::background(PAPER)),
                    );
                }
            }
            rows = rows.push(column![
                container(line.height(iced::Shrink)).style(move |_| container::background(PAPER)),
                footer
            ]);
        }
        let mut area = if self.doc.view.uses_design() {
            let span = columns as f32 * cell + (columns - 1) as f32 * GAP;
            slim(container(rows.width(span)).center_x(width.max(span)))
        } else {
            slim(rows)
        };
        if self.doc.scrolls_x() {
            let bar = scrollable::Scrollbar::new().width(6).scroller_width(6);
            area = area.direction(scrollable::Direction::Both {
                horizontal: bar,
                vertical: bar,
            });
        }
        let area = area.width(Fill).height(Fill).id("parts");
        let mut workspace = iced::widget::stack![
            container(area).style(
                move |_| container::background(if self.doc.view.uses_design() {
                    ui.desk
                } else {
                    PAPER
                })
            ),
            canvas(timeline::WatchScore(self, size.width))
                .width(Fill)
                .height(Fill)
        ];
        if self.timeline.manual() && self.playing {
            workspace = workspace.push(
                container(key(
                    ui.tr("Resume scrolling"),
                    Some(Msg::Timeline(crate::timeline::Action::Resume)),
                    108.,
                    ui.active,
                    ui.tr("Follow playback"),
                ))
                .padding(8),
            );
        }
        workspace.into()
    }

    fn toolbar(&self, ui: Ui, w: f32) -> El<'_> {
        let compact = w < 1120.;
        let last = self.doc.score.master_bars.len() - 1;
        let bar = self.bar();
        let pages = self.doc.layout.pages.len();
        let z = self.doc.zoom;
        let rate = self.doc.fixed_bpm.unwrap_or(self.speed);
        let mut top = row![home::button(ui)]
            .align_y(Center)
            .spacing(if compact { 3 } else { 6 });
        let mut panels = row![].spacing(1);
        for (i, title) in ["Tool panel", "Overview", "Inspector"]
            .into_iter()
            .enumerate()
        {
            let ink = if self.panels[i] {
                ui.selected
            } else {
                ui.white
            };
            let icon = container(
                container(space())
                    .width(if i == 1 { 14. } else { 3. })
                    .height(if i == 1 { 2. } else { 9. })
                    .style(move |_| container::background(ink)),
            )
            .width(18)
            .height(13)
            .padding(2)
            .align_x(if i == 2 { iced::Right } else { iced::Left })
            .align_y(iced::Bottom)
            .style(move |theme| {
                container::bordered_box(theme)
                    .border(border::width(1).color(ink))
                    .background(Color::TRANSPARENT)
            });
            let b = button(icon)
                .height(24)
                .padding([5, if compact { 3 } else { 7 }])
                .on_press(Msg::Panel(i))
                .style(paint(if self.panels[i] { ui.active } else { ui.btn }, 3.));
            panels = panels.push(
                tooltip(
                    b,
                    text(menu::caption(ui, title)).size(12),
                    Position::FollowCursor,
                )
                .style(|t| container::background(colors(t).black)),
            );
        }
        top = top.push(panels);
        if !compact {
            top = top.push(
                row![
                    key(
                        "−",
                        (z > 10).then_some(Msg::ZoomStep(false)),
                        21.,
                        ui.btn,
                        ui.tr(ZOOM_OUT)
                    ),
                    key(
                        format!("{z}%"),
                        Some(Msg::Zoom(100)),
                        47.,
                        ui.btn,
                        ui.tr(ZOOM_RESET)
                    ),
                    key(
                        "+",
                        (z < 800).then_some(Msg::ZoomStep(true)),
                        21.,
                        ui.btn,
                        ui.tr(ZOOM_IN)
                    )
                ]
                .spacing(1),
            );
        }
        let show_modes = w >= 1210.;
        if show_modes {
            top = top.push(self.view_picker(ui));
        }
        top = top
            .push(
                row![
                    key(
                        "↶",
                        (!self.history.is_empty()).then_some(Msg::Undo),
                        29.,
                        ui.btn,
                        ui.tr("Undo  ⌘Z")
                    ),
                    key(
                        "↷",
                        (!self.redo.is_empty()).then_some(Msg::Redo),
                        29.,
                        ui.btn,
                        ui.tr("Redo  ⇧⌘Z")
                    )
                ]
                .spacing(1),
            )
            .push(key(
                ui.tr("Save"),
                Some(Msg::Save),
                if ui.tr("Save").chars().count() > 5 {
                    72.
                } else {
                    42.
                },
                ui.btn,
                ui.tr("Save  ⌘S"),
            ));
        if w >= 1340. {
            top = top.push(key(
                "PDF",
                Some(Msg::ExportPdf),
                36.,
                ui.btn,
                ui.tr("Export visible tracks to PDF  ⇧⌘P"),
            ));
        }
        #[cfg(target_os = "macos")]
        if w >= 1280. {
            top = top.push(
                tooltip(
                    button(canvas(Printer).width(20).height(18))
                        .padding([3, 7])
                        .style(paint(ui.btn, 3.))
                        .on_press(Msg::Print),
                    text(ui.tr("Print visible tracks  ⌘P")).size(12),
                    Position::FollowCursor,
                )
                .style(|t| container::background(colors(t).black)),
            );
        }
        top = top
            .push(space().width(if compact {
                4.
            } else {
                (w * 0.5 - 750.).clamp(8., 110.)
            }))
            .push(
                row![
                    key(
                        "I◀",
                        Some(Msg::Seek(0.)),
                        24.,
                        ui.dark,
                        ui.tr("Go to start")
                    ),
                    key(
                        "◀◀",
                        Some(Msg::Bar(bar.saturating_sub(1))),
                        28.,
                        ui.dark,
                        ui.tr("Previous bar")
                    ),
                    button(
                        text(if self.playing { "Ⅱ" } else { "▶" })
                            .size(16)
                            .center()
                            .width(Fill)
                    )
                    .height(34)
                    .width(34)
                    .padding([6, 0])
                    .style(move |t, s| button::Style {
                        border: border::rounded(17).width(1).color(ui.accent),
                        text_color: ui.accent,
                        ..paint(ui.dark, 17.)(t, s)
                    })
                    .on_press(Msg::Toggle),
                    key(
                        "▶▶",
                        Some(Msg::Bar((bar + 1).min(last))),
                        28.,
                        ui.dark,
                        ui.tr("Next bar")
                    ),
                    key("▶I", Some(Msg::Bar(last)), 24., ui.dark, ui.tr("Last bar"))
                ]
                .align_y(Center),
            )
            .push(self.lcd(ui, if w < 970. { 223. } else { 315. }))
            .push(key(
                "↻",
                Some(Msg::Loop),
                29.,
                if self.looping { ui.active } else { ui.btn },
                if self.playback_span().is_some() {
                    ui.tr("Loop selection  F9")
                } else {
                    ui.tr("Loop entire score  F9")
                },
            ))
            .push(
                row![
                    key(
                        "−",
                        (rate > 10).then_some(Msg::SpeedStep(false)),
                        19.,
                        ui.btn,
                        ui.tr("Slower")
                    ),
                    key(
                        if self.doc.fixed_bpm.is_some() {
                            format!("♩{rate}")
                        } else {
                            format!("{rate}%")
                        },
                        Some(Msg::Practice),
                        47.,
                        if self.practice.mode == crate::practice::Mode::Original {
                            ui.btn
                        } else {
                            ui.active
                        },
                        ui.tr("Tempo and click · ⌘F9 relative speed")
                    ),
                    key(
                        "+",
                        (rate < 300).then_some(Msg::SpeedStep(true)),
                        19.,
                        ui.btn,
                        ui.tr("Faster")
                    )
                ]
                .spacing(1),
            )
            .push(key(
                "⋮",
                Some(Msg::Practice),
                22.,
                ui.btn,
                ui.tr("Set speed, metronome and count-in"),
            ))
            .push(space().width(Fill));
        if w >= 1280. || (compact && w >= 1040.) {
            top = top.push(instruments::buttons(ui, self));
        }
        if self.doc.view.paged() {
            top = top.push(
                row![
                    key(
                        "‹",
                        self.page.checked_sub(1).map(Msg::Page),
                        20.,
                        ui.btn,
                        ui.tr("Previous page")
                    ),
                    text(format!(" {}/{} ", self.page + 1, pages)).size(12),
                    key(
                        "›",
                        (self.page + 1 < pages).then_some(Msg::Page(self.page + 1)),
                        20.,
                        ui.btn,
                        ui.tr("Next page")
                    )
                ]
                .align_y(Center),
            );
        } else if !show_modes {
            top = top.push(self.view_picker(ui));
        }
        container(top)
            .height(54)
            .padding([3, 10])
            .center_y(54)
            .style(move |_| container::background(ui.dark))
            .into()
    }

    fn view_picker(&self, ui: Ui) -> El<'_> {
        pick_list(
            [
                ScoreView::Page,
                ScoreView::PageRow,
                ScoreView::Grid,
                ScoreView::PageScroll,
                ScoreView::Vertical,
                ScoreView::Horizontal,
            ]
            .map(|v| ui.choice(v)),
            Some(ui.choice(self.doc.view)),
            |v| Msg::ScoreView(v.value),
        )
        .text_size(12)
        .width(86)
        .padding([4, 6])
        .style(move |theme, status| pick_list::Style {
            background: ui.btn.into(),
            border: border::rounded(4),
            ..pick_list::default(theme, status)
        })
        .into()
    }

    fn preview_controls(&self, ui: Ui) -> El<'static> {
        use crate::preview::Mode;
        let choice = |name, mode, tip| {
            key(
                name,
                Some(Msg::Monitor(mode)),
                48.,
                if mode == self.monitor_mode {
                    ui.active
                } else {
                    ui.btn
                },
                tip,
            )
        };
        let listen = |direction| (!self.playing).then_some(Msg::Listen(direction));
        column![
            label(ui.tr("Note preview")),
            row![
                choice(
                    ui.tr("Off"),
                    Mode::Off,
                    ui.tr("Mute note entry and navigation")
                ),
                choice(
                    ui.tr("Note only"),
                    Mode::Note,
                    ui.tr("Hear the current string")
                ),
                choice(
                    ui.tr("Chord"),
                    Mode::Chord,
                    ui.tr("Hear the beat in this voice")
                )
            ]
            .spacing(3),
            row![
                key(
                    "‹",
                    listen(Some(false)),
                    31.,
                    ui.btn,
                    ui.tr("Preview previous beat  ⌥←")
                ),
                key(
                    ui.tr("Preview beat"),
                    listen(None),
                    84.,
                    if self.listening.is_some() {
                        ui.active
                    } else {
                        ui.btn
                    },
                    ui.tr("Preview this beat with the current mix. Esc to exit")
                ),
                key(
                    "›",
                    listen(Some(true)),
                    31.,
                    ui.btn,
                    ui.tr("Preview next beat  ⌥→")
                )
            ]
            .spacing(3)
        ]
        .spacing(7)
        .into()
    }

    fn lcd(&self, ui: Ui, width: f32) -> El<'_> {
        let t = &self.doc.score.tracks[self.doc.track];
        let pitch = if self.listening.is_some() {
            ui.tr("Listen").to_owned()
        } else if self.range_anchor.is_some() {
            if self.looping {
                ui.tr("Loop range")
            } else {
                ui.tr("Selection")
            }
            .to_owned()
        } else {
            self.selected
                .map(|n| self.entry_label(n))
                .unwrap_or_default()
        };
        let bar = self.bar();
        let ts = self.doc.score.master_bars[bar].time_signature;
        let total = self.doc.sequence.duration;
        let count = self.doc.count(bar);
        let issues = self.doc.voice_issues(bar, ui.lang);
        let flexible = if self.doc.score.master_bars[bar].free_time {
            ui.tr("Free time")
        } else {
            ui.tr("Pickup")
        };
        let hint = if count.is_none() {
            ui.tr("Use the longest voice across all tracks")
        } else if issues.is_empty() {
            if count.is_some_and(|c| c.ticks == 0) {
                ui.tr("Empty bar")
            } else {
                ui.tr("Complete bar")
            }
        } else {
            &issues
        };
        let counter = tooltip(
            text(count.map_or_else(
                || {
                    let ticks = self.doc.score.played_ticks(bar);
                    let beats = ticks as f64 / cecilia_core::TICKS_PER_QUARTER as f64;
                    if width > 250. {
                        format!("{flexible} {beats:.1}")
                    } else {
                        flexible.to_owned()
                    }
                },
                |c| c.label().replace('/', ":"),
            ))
            .size(if width > 250. { 11 } else { 10 })
            .color(if !issues.is_empty() {
                color!(0xff956d)
            } else {
                color!(0x84e5bb)
            }),
            text(hint.to_owned()).size(12),
            Position::Bottom,
        )
        .style(|t| container::background(colors(t).black));
        let info = row![
            text(format!("{}/{}", bar + 1, self.doc.score.master_bars.len())).size(11),
            space().width(Fill),
            counter,
            space().width(Fill),
            text(if width > 250. {
                format!("{} / {}", clock(self.display_time()), clock(total))
            } else {
                clock(self.display_time())
            })
            .size(11),
            space().width(Fill),
            button(
                text(format!(
                    "♩ = {}",
                    (self.current_tempo() * 10.).round() / 10.
                ))
                .size(11)
            )
            .style(paint(ui.black, 3.))
            .padding([0, 2])
            .on_press(Msg::Tempo),
            button(text(format!("{}/{}", ts.numerator, ts.denominator)).size(11))
                .style(paint(ui.black, 3.))
                .padding([0, 3])
                .on_press(Msg::Meter)
        ]
        .align_y(Center);
        let remaining = self.count_remaining();
        let track = row![
            container(space())
                .width(4)
                .height(20)
                .style(move |_| container::background(mixer::track_color(t))),
            mixer::track_picker(ui, self),
            practice::clock_controls(ui, self),
            rhythm::indicator(ui, self.doc.score.master_bars[bar].triplet_feel),
            text(if remaining > 0 {
                ui.lang
                    .format("Count {remaining}", &[format_args!("{}", remaining)])
            } else {
                pitch
            })
            .size(if self.range_anchor.is_some() || remaining > 0 {
                12
            } else {
                15
            })
        ]
        .spacing(3)
        .align_y(Center);
        container(
            column![
                track,
                info,
                slider(0.0..=total.max(0.01), self.display_time(), Msg::Seek)
                    .step(0.01)
                    .height(7)
                    .style(move |t, s| {
                        let mut style = slider::default(t, s).with_circular_handle(3.);
                        style.rail.backgrounds = (ui.accent.into(), ui.btn.into());
                        style.rail.width = 2.;
                        style
                    })
            ]
            .spacing(1),
        )
        .padding([2, 6])
        .width(width)
        .style(move |_| container::background(ui.black).border(border::rounded(5)))
        .into()
    }

    fn interpretation(&self, ui: Ui, t: &cecilia_core::Track) -> El<'_> {
        let track = self.doc.track;
        let toggle = |name: &'static str, on: bool, change: Msg| {
            row![
                label(name),
                space().width(Fill),
                toggler(on)
                    .on_toggle_maybe((!self.playing).then_some(move |_| change.clone()))
                    .size(18),
                label(ui.tr(if on { "On" } else { "Off" }))
            ]
            .spacing(6)
            .align_y(Center)
        };
        let level = |name: &'static str,
                     value: u8,
                     max: u8,
                     display: String,
                     action: fn(usize, u8) -> Msg| {
            let control: El<'_> = if self.playing {
                progress_bar(0.0..=f32::from(max), f32::from(value))
                    .girth(5)
                    .into()
            } else {
                slider(0..=max, value, move |v| action(track, v))
                    .on_release(Msg::MixEnd)
                    .height(18)
                    .into()
            };
            row![
                label(name),
                control,
                text(display).size(12).width(35).align_x(iced::Right)
            ]
            .spacing(7)
            .align_y(Center)
        };
        use cecilia_core::PlayingStyle::*;
        let choices = [
            (ui.tr("Pick"), Pick),
            (ui.tr("Fingers"), Fingers),
            (ui.tr("Fingerstyle"), Picking),
            (ui.tr("Slap bass"), BassSlap),
        ];
        let current = choices
            .iter()
            .find(|(_, style)| style == &t.playing_style)
            .map(|(name, _)| *name);
        let picker: El<'_> = if self.playing {
            field(current.unwrap_or(ui.tr("Other")))
        } else {
            pick_list(
                choices.each_ref().map(|(name, _)| *name),
                current,
                move |name| {
                    let style = choices
                        .iter()
                        .find(|(label, _)| *label == name)
                        .unwrap()
                        .1
                        .clone();
                    Msg::PlayingStyle(track, style)
                },
            )
            .placeholder(ui.tr("Other (keep original)"))
            .width(Fill)
            .text_size(12)
            .padding([4, 6])
            .style(move |theme, status| pick_list::Style {
                background: ui.btn.into(),
                border: border::rounded(4),
                ..pick_list::default(theme, status)
            })
            .into()
        };
        column![
            heading(ui.tr("Performance")),
            row![label(ui.tr("Style")), picker]
                .spacing(7)
                .align_y(Center),
            level(
                ui.tr("Palm mute"),
                t.palm_intensity,
                100,
                format!("{}%", t.palm_intensity),
                Msg::PalmIntensity
            ),
            level(
                ui.tr("Beat accent"),
                t.auto_accentuation,
                5,
                [
                    ui.tr("Off"),
                    ui.tr("Very soft"),
                    ui.tr("Soft"),
                    ui.tr("Medium"),
                    ui.tr("Strong"),
                    ui.tr("Very strong")
                ][usize::from(t.auto_accentuation.min(5))]
                .into(),
                Msg::Accentuation
            ),
            toggle(
                ui.tr("Auto let ring"),
                t.auto_let_ring,
                Msg::AutoLetRing(!t.auto_let_ring)
            ),
            toggle(
                ui.tr("Auto brush"),
                t.auto_brush,
                Msg::AutoBrush(track, !t.auto_brush)
            ),
            toggle(
                ui.tr("Stringed"),
                !t.piano_mode,
                Msg::Stringed(track, t.piano_mode)
            ),
        ]
        .spacing(9)
        .into()
    }

    fn inspector(&self, ui: Ui, w: f32, previewing: bool) -> El<'_> {
        let a = self.track_info;
        let score = &self.doc.score;
        let t = &score.tracks[self.doc.track];
        let tabs = row![
            button(text(ui.tr("Song")).center().width(Fill).size(13))
                .padding(4)
                .width(Fill)
                .on_press(Msg::Inspector(false))
                .style(paint(if !a { ui.active } else { ui.btn }, 0.)),
            button(text(ui.tr("Track")).center().width(Fill).size(13))
                .padding(4)
                .width(Fill)
                .on_press(Msg::Inspector(true))
                .style(paint(if a { ui.active } else { ui.btn }, 0.))
        ]
        .spacing(1);
        use cecilia_core::Notation::*;
        let mask = crate::notation::flags(t);
        let modes = [
            (Standard, ui.tr("Staff")),
            (Tab, "TAB"),
            (Slash, ui.tr("Slash notation")),
            (Jianpu, ui.tr("Number")),
        ];
        let info = if a {
            let mut staves = row![].spacing(2);
            for (kind, name) in modes {
                if t.is_percussion() && matches!(kind, Slash | Jianpu) {
                    continue;
                }
                let bit = crate::notation::bit(kind);
                let on = mask & bit != 0;
                let action = (mask != bit).then_some(Msg::Notation(kind));
                let toggle = button(text(name).size(12).width(Fill).center())
                    .padding([5, 0])
                    .width(Fill)
                    .on_press_maybe(action)
                    .style(paint(if on { ui.active } else { ui.btn }, 4.));
                staves = staves.push(
                    tooltip(
                        toggle,
                        text(if mask == bit {
                            ui.tr("Keep at least one notation")
                        } else if on {
                            ui.tr("Hide staff")
                        } else {
                            ui.tr("Show staff")
                        })
                        .size(12),
                        Position::FollowCursor,
                    )
                    .style(|t| container::background(colors(t).black)),
                );
            }
            column![
                heading(ui.tr("Track info")),
                button(row![
                    text(clip(&t.name, 20)).width(Fill).size(13),
                    text("…").size(13)
                ])
                .width(Fill)
                .padding(5)
                .style(paint(ui.dark, 5.))
                .on_press(Msg::Manage(None, crate::tracks::Action::Info)),
                heading(ui.tr("Notation")),
                if t.is_percussion() {
                    column![
                        staves,
                        instruments::drum_button(ui, self),
                        label(ui.tr("Drum")),
                        field(
                            &self
                                .selected
                                .map_or_else(|| "—".into(), |n| self.drum_label(n, ui.lang))
                        ),
                        label(ui.tr("↑↓ Row    ←→ Beat")),
                        self.selected.map(|n| {
                            if self.input_mode() == Tab {
                                return column![
                                    label(ui.tr("Enter a MIDI number from 27 to 87")),
                                    label(ui.tr("36 Kick   38 Snare   42 Hi-hat"))
                                ]
                                .spacing(6);
                            }
                            let k = crate::drums::key(n);
                            let options = cecilia_core::drums::LINES
                                [(cecilia_core::drums::position(k) + 1) as usize];
                            let mut list = column![].spacing(2);
                            for (i, &choice) in options.iter().enumerate() {
                                let label =
                                    format!("{}    {}", i + 1, ui.tr(crate::drums::name(choice)));
                                list = list.push(
                                    button(text(label).size(12))
                                        .width(Fill)
                                        .padding([5, 8])
                                        .on_press_maybe(
                                            (!self.playing).then_some(Msg::Digit(i as u8 + 1)),
                                        )
                                        .style(paint(
                                            if choice == k { ui.active } else { ui.btn },
                                            4.,
                                        )),
                                );
                            }
                            list
                        })
                    ]
                    .spacing(9)
                } else {
                    column![
                        staves,
                        (mask & crate::notation::bit(Jianpu) != 0).then(|| checkbox(
                            self.doc.stack_numbers
                        )
                        .label(ui.tr("Show full chords"))
                        .text_size(12)
                        .size(15)
                        .on_toggle(Msg::StackNumbers)),
                        label(ui.tr("Tuning")),
                        row![
                            button(
                                row![
                                    text("⚙").size(14),
                                    text(t.tuning_notes().unwrap_or_default())
                                        .size(13)
                                        .width(Fill)
                                ]
                                .spacing(5)
                                .align_y(Center)
                            )
                            .on_press(Msg::Tuning)
                            .padding(5)
                            .width(Fill)
                            .style(paint(ui.dark, 5.)),
                            key(
                                if previewing { "■" } else { "▶" },
                                (!self.playing && !t.strings.is_empty())
                                    .then_some(Msg::PreviewTuning),
                                28.,
                                if previewing { ui.active } else { ui.btn },
                                ui.tr(if previewing {
                                    "Stop preview"
                                } else {
                                    "Play from the lowest string"
                                })
                            )
                        ]
                        .spacing(2)
                        .align_y(Center),
                        row![
                            label(ui.tr("Frets / Capo")),
                            field(&if t.partial.fret > 0 && t.partial.strings != 0 {
                                format!(
                                    "{} / {}, {}+",
                                    t.fret_count,
                                    t.capo,
                                    t.capo.saturating_add(t.partial.fret)
                                )
                            } else {
                                format!("{} / {}", t.fret_count, t.capo)
                            }),
                        ]
                        .spacing(7)
                        .align_y(Center),
                    ]
                    .spacing(8)
                },
                row![
                    label(ui.tr("Volume")),
                    mixer::fader(ui, t.midi.volume, 127, |v| Msg::Volume(self.doc.track, v))
                ]
                .spacing(8)
                .align_y(Center),
                row![
                    label(ui.tr("Pan")),
                    mixer::fader(ui, t.midi.pan, 127, |v| Msg::Pan(self.doc.track, v))
                ]
                .spacing(8)
                .align_y(Center),
                (!t.is_percussion()).then(|| self.interpretation(ui, t))
            ]
        } else {
            self.info.form(ui).push(
                column![
                    row![heading(ui.tr("Notation")), space().width(Fill), {
                        use crate::chord::Placement::*;
                        pick_list(
                            [Top, Above, Both, Names].map(|v| ui.choice(v)),
                            Some(ui.choice(self.doc.diagrams.placement)),
                            |v| Msg::Diagrams(v.value),
                        )
                        .width(111)
                        .padding([4, 5])
                        .text_size(12)
                    }]
                    .align_y(iced::alignment::Vertical::Bottom),
                    chord::controls(ui, self.doc.diagrams.sizing, self.diagram_controls),
                    row![
                        key(
                            ui.tr("Styles F7"),
                            Some(Msg::Stylesheet),
                            82.,
                            ui.btn,
                            ui.tr("Page format and fingering")
                        ),
                        space().width(Fill),
                        label(ui.tr("Key")),
                        key(
                            score.master_bars[self.bar()].key_signature.name(),
                            Some(Msg::KeySignature),
                            47.,
                            ui.btn,
                            ui.tr("Key  ⌘K")
                        )
                    ]
                    .spacing(4)
                    .align_y(Center),
                    dialog::concert_switch(ui, self.doc.concert),
                    field(&ui.lang.format(
                        "{}   ·   {} bars",
                        &[
                            format_args!("{}",modes
                            .iter()
                            .filter_map(|(k, label)| (mask & crate::notation::bit(*k) != 0)
                                .then_some(*label))
                            .collect::<Vec<_>>()
                            .join(" + ")),
                            format_args!("{}", score.master_bars.len())
                        ]
                    )),
                    text(
                        ui.lang
                            .format("Zoom   {}%", &[format_args!("{}", self.doc.zoom)])
                    )
                    .size(13)
                    .color(ui.dim),
                    slider(10..=800, self.doc.zoom, Msg::Zoom),
                    heading(ui.tr("Playback")),
                    button(row![
                        text(ui.tr("Tempo and metronome")).size(13).width(Fill),
                        text("…").size(13)
                    ])
                    .width(Fill)
                    .padding(5)
                    .style(paint(ui.dark, 5.))
                    .on_press(Msg::Practice),
                    row![
                        key(
                            "50%",
                            Some(Msg::Speed(50)),
                            45.,
                            ui.btn,
                            ui.tr("Half speed")
                        ),
                        key("75%", Some(Msg::Speed(75)), 45., ui.btn, ui.tr("Slow")),
                        key(
                            "100%",
                            Some(Msg::Speed(100)),
                            51.,
                            ui.btn,
                            ui.tr("Original speed")
                        )
                    ]
                    .spacing(3),
                    self.preview_controls(ui),
                    label(ui.tr("Master volume")),
                    mixer::fader(ui, self.master, 100, Msg::Master)
                ]
                .spacing(9),
            )
        };
        column![
            tabs,
            slim(container(info.spacing(9)).width(Fill).padding(10))
                .height(Fill)
                .id("inspector")
        ]
        .width(w)
        .into()
    }
}
fn slim<'a>(content: impl Into<El<'a>>) -> Scrollable<'a, Msg> {
    scrollable(content).direction(scrollable::Direction::Vertical(
        scrollable::Scrollbar::new().width(4).scroller_width(4),
    ))
}
fn heading(s: &str) -> El<'_> {
    container(text(s).font(BOLD).size(17))
        .padding(iced::Padding::new(0.).top(10))
        .into()
}
fn label(s: &str) -> El<'_> {
    text(s)
        .size(13)
        .style(move |t| text::Style {
            color: Some(colors(t).dim),
        })
        .into()
}
fn field(s: &str) -> El<'static> {
    container(text(s.to_owned()).size(13))
        .width(Fill)
        .padding(5)
        .style(move |t| container::background(colors(t).dark).border(border::rounded(5)))
        .into()
}

#[cfg(target_os = "macos")]
struct Printer;

#[cfg(target_os = "macos")]
impl canvas::Program<Msg> for Printer {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &iced::Renderer,
        theme: &Theme,
        bounds: iced::Rectangle,
        _: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let ui = colors(theme);
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let mut rect = |x, y, w, h, color| {
            frame.fill_rectangle(iced::Point::new(x, y), iced::Size::new(w, h), color)
        };
        rect(5., 1., 10., 6., ui.white);
        rect(6., 2., 8., 4., ui.btn);
        rect(2., 6., 16., 7., ui.white);
        rect(15., 7., 1.5, 1.5, ui.btn);
        rect(4., 10., 12., 3., ui.btn);
        rect(5., 11., 10., 5., ui.white);
        vec![frame.into_geometry()]
    }
}

#[test]
fn theme_controls_keep_selection_and_readable_labels_on_hover() {
    use button::Status::*;
    let mut studio = Studio::new();
    for ui in &crate::appearance::THEMES {
        studio.preferences.theme = ui;
        let theme = studio.theme();
        for surface in [ui.black, ui.dark, ui.base, ui.btn, ui.desk, ui.tab] {
            assert!(ui.white.relative_contrast(surface) >= 4.5, "{}", ui.name);
        }
        assert!(ui.dim.relative_contrast(ui.base) >= 4.5);
        assert!(
            score_link(ui, Hovered).text_color.relative_contrast(PAPER) >= 4.5,
            "score link {}",
            ui.id
        );
        for status in [Active, Hovered, Pressed] {
            let selected = paint(ui.active, 4.)(&theme, status);
            let normal = paint(ui.btn, 4.)(&theme, status);
            assert_ne!(selected.background, normal.background);
            for style in [normal, selected] {
                let Some(iced::Background::Color(bg)) = style.background else {
                    panic!()
                };
                assert!(
                    style.text_color.relative_contrast(bg) >= 4.5,
                    "{} {status:?}",
                    ui.id
                );
            }
        }
    }
}

struct ScorePreview<'a>(&'a cecilia_engrave::display::Page);
impl canvas::Program<Msg> for ScorePreview<'_> {
    type State = ();
    fn draw(
        &self,
        _: &(),
        r: &iced::Renderer,
        _: &Theme,
        b: iced::Rectangle,
        _: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(r, b.size());
        let (w, h) = (self.0.width as f32, self.0.height as f32);
        let k = (b.width / w).min(b.height / h);
        frame.translate(iced::Vector::new(
            (b.width - w * k) / 2.,
            (b.height - h * k) / 2.,
        ));
        frame.scale(k);
        frame.fill_rectangle(iced::Point::ORIGIN, iced::Size::new(w, h), Color::WHITE);
        for item in &self.0.items {
            crate::sheet::paint_item(&mut frame, item);
        }
        vec![frame.into_geometry()]
    }
}

#[test]
fn language_pickers_translate_labels_and_return_original_values() {
    use crate::{locale::Language, tempo::Kind};
    for language in Language::all() {
        let ui = Ui::new(crate::preferences::Preferences {
            language,
            ..Default::default()
        });
        for kind in [Kind::Tempo, Kind::Volume, Kind::Pan] {
            let option = ui.choice(kind);
            assert_eq!(option.value, kind);
            assert_eq!(option.label, ui.tr(&kind.to_string()));
        }
        if language == Language::Chinese {
            for key in ["Pinch", "Prebend/Release", Instrument::Steel.name()] {
                assert_ne!(ui.choice(key).label, key);
            }
        }
    }
}
