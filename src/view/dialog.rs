use super::*;
use crate::studio::Dialog;
use cecilia_core::TimeSignature;
use iced::widget::column;

impl Dialog {
    pub(super) fn view<'a>(&'a self, studio: &'a Studio) -> El<'a> {
        let ui = Ui::new(studio.preferences);
        let app = studio.current();
        let (title, body, ok) = match self {
            Self::Settings(page, error) => {
                return super::settings::panel(studio.preferences, *page, error.as_deref());
            }
            Self::Picture(ed) => return super::picture::panel(ui, ed),
            Self::Midi(ed) => return super::midi::panel(ui, ed, app.doc.score.tracks.len()),
            Self::Fermata(e) => return super::rhythm::hold(ui, e),
            Self::Marks(e) => return super::marks::view(ui, e),
            Self::Commands(p) => return commands(ui, p, app),
            Self::Loading(_) => {
                return container(
                    container(
                        row![
                            text(ui.tr("Loading audio…")).size(14),
                            key(
                                ui.tr("Cancel"),
                                Some(Msg::Cancel),
                                48.,
                                ui.btn,
                                ui.tr("Cancel  Esc")
                            )
                        ]
                        .align_y(Center)
                        .spacing(24),
                    )
                    .padding(18)
                    .style(move |_| container::background(ui.base)),
                )
                .center(Fill)
                .style(move |_| container::background(Color::from_rgba(0., 0., 0., 0.5)))
                .into();
            }
            Self::Simile(edit) => {
                let start = edit.start + 1;
                let end = edit.start + edit.bars.len();
                let target = if start == end {
                    ui.lang
                        .format("Bar {start}", &[format_args!("{}", start)])
                } else {
                    ui.lang.format(
                        "Bars {start}–{end}",
                        &[format_args!("{}", start), format_args!("{}", end)],
                    )
                };
                let source = if edit.bars[0].simile == Some(cecilia_core::Simile::OneBar) {
                    ui.tr("Preceding bar")
                } else {
                    ui.tr("Previous two bars")
                };
                (
                    ui.tr("Replace existing bars?"),
                    column![
                        text(ui.lang.format(
                            "{target} will repeat {source} on this track.",
                            &[format_args!("{}", target), format_args!("{}", source)]
                        ))
                        .size(15),
                        text(ui.tr("All voices in these bars will be replaced. Undo with ⌘Z."))
                            .size(14)
                            .color(ui.dim),
                    ]
                    .spacing(10)
                    .into(),
                    ui.tr("Replace"),
                )
            }
            Self::Paste(opt) => (
                if opt.multi {
                    ui.tr("Paste special · Multiple tracks")
                } else {
                    ui.tr("Paste special…")
                },
                paste(ui, *opt),
                ui.tr("OK"),
            ),
            Self::Length(issue) => (
                ui.tr("Check bar duration"),
                match issue {
                    Some(e) => column![
                        text(ui.lang.format(
                            "Bar {}    Track {}    Voice {}",
                            &[
                                format_args!("{}", e.bar + 1),
                                format_args!("{}", e.track + 1),
                                format_args!("{}", e.voice + 1)
                            ]
                        ))
                        .size(16),
                        text(ui.lang.format(
                            "Duration {}    {}",
                            &[
                                format_args!(
                                    "{}",
                                    if e.count.ticks < e.count.expected {
                                        ui.tr("Too short")
                                    } else {
                                        ui.tr("Too long")
                                    }
                                ),
                                format_args!("{}", e.count.label())
                            ]
                        ))
                        .color(color!(0xff956d))
                        .size(14)
                    ]
                    .spacing(8)
                    .into(),
                    None => text(ui.tr("All bars are complete.")).size(15).into(),
                },
                ui.tr("OK"),
            ),
            Self::AutoPosition(scope) => {
                let mut body = assistant_scope(ui, scope, None);
                if let Some(warning) = scope.warning {
                    body = body.push(text(ui.tr(warning)).size(13).color(color!(0xff997a)));
                }
                (ui.tr("Automatic finger positioning"), body.into(), ui.tr("OK"))
            }
            Self::Resonance(ed) => (
                match ed.kind {
                    crate::resonance::Kind::Ring => ui.tr("Let ring options"),
                    crate::resonance::Kind::Palm => ui.tr("Palm mute options"),
                },
                resonance(ui, ed),
                ui.tr("OK"),
            ),
            Self::Hairpin(ed) => (
                if ed.kind == cecilia_core::Hairpin::Crescendo {
                    ui.tr("Crescendo")
                } else {
                    ui.tr("Decrescendo")
                },
                hairpin(ui, ed),
                ui.tr("OK"),
            ),
            Self::Practice(settings, warning) => (
                ui.tr("Speed and metronome"),
                super::practice::settings(ui, *settings, *warning, &app.doc.score),
                ui.tr("OK"),
            ),
            Self::Transpose(ed) => (ui.tr("Transpose"), transpose(ui, ed), ui.tr("OK")),
            Self::Scales(ed) => return super::scales::panel(ui, ed),
            Self::Tuning(ed) => return super::tuning::dialog(ui, ed),
            Self::Ornament(ed) => return super::rhythm::ornament(ui, ed),
            Self::Stroke(ed) => return super::rhythm::stroke(ui, ed),
            Self::Tuplet(values) => return super::rhythm::tuplet(ui, values),
            Self::Feel(value) => return super::rhythm::feel(ui, *value),
            Self::Tempo(ed) => return super::tempo::dialog(ui, ed),
            Self::Bend(ed) => return super::bend::dialog(ui, ed),
            Self::Stylesheet(ed) => return super::paper::panel(ui, ed, &app.doc),
            Self::Fingering(ed) => (
                if ed.hand == crate::fingering::Hand::Left {
                    ui.tr("Left fingering")
                } else {
                    ui.tr("Right fingering")
                },
                super::fingering::picker(ui, ed, app.doc.score.fingerings),
                ui.tr("OK"),
            ),
            Self::Harmonic(ed) => (ui.tr("Artificial harmonic"), harmonic(ui, ed), ui.tr("OK")),
            Self::BeatText(ed) => (ui.tr("Text"), beat_text(ui, ed), ui.tr("OK")),
            Self::Lyrics(ed) => (
                ui.tr("Lyrics"),
                lyrics(ui, ed, app.doc.score.page.text.hide_lyrics),
                ui.tr("OK"),
            ),
            Self::Chord(ed) => return super::chord::dialog(ui, ed),
            Self::Equalizer(..) | Self::TrackMenu(_) => {
                unreachable!("track menu is anchored to the mixer")
            }
            Self::TrackInfo(info) => (
                ui.tr("Track info"),
                super::mixer::track_info(ui, info),
                ui.tr("OK"),
            ),
            Self::DeleteTrack { index, name, .. } => (
                ui.tr("Delete track?"),
                column![
                    text(format!("{}. {}", index + 1, clip(name, 36)))
                        .font(BOLD)
                        .size(16),
                    text(ui.tr("All bars, lyrics and mix settings for this track will be removed. Undo with ⌘Z."))
                        .size(14)
                        .color(ui.dim)
                ]
                .spacing(12)
                .into(),
                ui.tr("Delete"),
            ),
            Self::Track(dialog) => (
                if dialog.new_score {
                    ui.tr("New score")
                } else {
                    ui.tr("Add track")
                },
                dialog.content(ui),
                ui.tr("Create"),
            ),
            Self::Repeat(times) => (
                ui.tr("Repeat end"),
                row![
                    label(ui.tr("Play")),
                    pick_list((2..=99u8).collect::<Vec<_>>(), Some(*times), Msg::Times)
                        .width(84)
                        .text_size(14),
                    label(ui.tr("times including first pass"))
                ]
                .spacing(12)
                .align_y(Center)
                .into(),
                ui.tr("OK"),
            ),
            Self::Directions(ed) => (ui.tr("Directions"), directions(ui, ed), ui.tr("OK")),
            Self::Endings(mask) => (ui.tr("Rehearsal mark"), endings(ui, *mask), ui.tr("OK")),
            Self::Marker {
                title,
                letter,
                existing,
            } => (
                ui.tr("Section"),
                marker(ui, title, letter, *existing),
                ui.tr("OK"),
            ),
            Self::Key { value, concert } => (
                ui.tr("Key"),
                signature(ui, *value, *concert),
                ui.tr("OK"),
            ),
            Self::Meter { value, through } => {
                (ui.tr("Time signature"), meter(ui, *value, *through), ui.tr("OK"))
            }
        };
        let panel = container(
            column![
                text(title).font(BOLD).size(19),
                body,
                row![
                    space().width(Fill),
                    key(
                        ui.tr("Cancel"),
                        Some(Msg::Cancel),
                        68.,
                        ui.btn,
                        ui.tr("Cancel  Esc")
                    ),
                    key(
                        ok,
                        Some(Msg::Create),
                        76.,
                        ui.active,
                        if matches!(self, Self::Lyrics(_)) {
                            ui.tr("Confirm  ⌘Return")
                        } else {
                            ui.tr("Confirm  Return")
                        }
                    )
                ]
                .spacing(8)
            ]
            .spacing(20),
        )
        .width(if matches!(self, Self::Endings(_)) {
            204.
        } else if matches!(self, Self::Key { .. }) {
            268.
        } else if matches!(self, Self::Paste(_)) {
            278.
        } else if matches!(self, Self::AutoPosition(_)) {
            376.
        } else if matches!(self, Self::Harmonic(_) | Self::Fingering(_)) {
            340.
        } else {
            468.
        })
        .padding(22)
        .style(move |_| container::Style {
            background: Some(ui.base.into()),
            text_color: Some(ui.white),
            border: border::rounded(10).color(ui.btn).width(1),
            ..Default::default()
        });
        container(panel)
            .center(Fill)
            .style(move |_| container::background(Color::from_rgba(0., 0., 0., 0.5)))
            .into()
    }
}

fn lyrics(ui: Ui, ed: &crate::lyrics::Editor, hidden: bool) -> El<'_> {
    let mut lines = row![label(ui.tr("Lyric line")), space().width(Fill)]
        .align_y(Center)
        .spacing(3);
    for i in 0..5 {
        let bg = if i == ed.row {
            ui.active
        } else if !ed.lines[i].text.is_empty() {
            ui.tab
        } else {
            ui.btn
        };
        lines = lines.push(key(
            (i + 1).to_string(),
            Some(Msg::Verse(i)),
            40.,
            bg,
            ui.tr("Switch verse"),
        ));
    }
    let bar = ed.lines[ed.row].start_bar;
    column![
        lines,
        row![
            label(ui.tr("From bar")),
            space().width(Fill),
            key(
                "−",
                bar.checked_sub(1).map(Msg::LyricStart),
                30.,
                ui.btn,
                ui.tr("Previous bar")
            ),
            text(bar.saturating_add(1)).width(44).center().size(14),
            key(
                "+",
                (bar.saturating_add(1) < ed.bars).then(|| Msg::LyricStart(bar + 1)),
                30.,
                ui.btn,
                ui.tr("Next bar")
            ),
        ]
        .align_y(Center),
        row![
            label(ui.tr("Show")),
            space().width(Fill),
            if hidden {
                text(ui.tr("Hidden by stylesheet (F7)"))
                    .size(13)
                    .color(ui.dim)
                    .into()
            } else {
                El::from(toggler(ed.show).on_toggle(Msg::ShowLyrics).size(20))
            }
        ]
        .align_y(Center),
        row![
            key(
                "↶",
                ed.can_restore(false).then_some(Msg::Undo),
                30.,
                ui.btn,
                ui.tr("Undo  ⌘Z")
            ),
            key(
                "↷",
                ed.can_restore(true).then_some(Msg::Redo),
                30.,
                ui.btn,
                ui.tr("Redo  ⇧⌘Z")
            ),
            space().width(Fill),
            text(ui.tr("First voice · Skip rests")).size(12).color(ui.dim)
        ]
        .align_y(Center)
        .spacing(4),
        text_editor(&ed.content)
            .key_binding(|event| {
                use iced::keyboard::{Key, key::Named};
                if matches!(event.status, text_editor::Status::Focused { .. })
                    && event.modifiers.command()
                {
                    match event.key.as_ref() {
                        Key::Named(Named::Enter) => {
                            return Some(text_editor::Binding::Custom(Msg::Create));
                        }
                        Key::Character("z" | "Z") => {
                            return Some(text_editor::Binding::Custom(
                                if event.modifiers.shift() {
                                    Msg::Redo
                                } else {
                                    Msg::Undo
                                },
                            ));
                        }
                        _ => {}
                    }
                }
                text_editor::Binding::from_key_press(event)
            })
            .id("lyrics")
            .height(156)
            .padding(10)
            .size(16)
            .placeholder(ui.tr("Enter lyrics"))
            .on_action(Msg::LyricInput),
        text(ui.tr("Use spaces to separate notes, extra spaces to skip notes and + to join words. Use - to split syllables. Comments in [ ] are hidden."))
        .size(13)
        .color(ui.dim)
    ]
    .spacing(13)
    .into()
}

fn directions(ui: Ui, ed: &crate::directions::Editor) -> El<'_> {
    use cecilia_core::Direction::*;
    let choice = |d, name: &'static str, w| {
        key(
            name,
            Some(Msg::Direction(Some(d))),
            w,
            if ed.signs.contains(&d) {
                ui.active
            } else {
                ui.btn
            },
            d.label(),
        )
    };
    let jumps = |[plain, fine, coda, double]: [cecilia_core::Direction; 4]| {
        row![
            choice(plain, plain.label(), 78.),
            choice(fine, fine.label(), 82.),
            choice(coda, coda.label(), 90.),
            choice(double, double.label(), 146.)
        ]
        .spacing(8)
    };
    column![
        row![
            text(
                ui.lang
                    .format("Bar {} · Jump target", &[format_args!("{}", ed.bar + 1)])
            )
            .size(14)
            .font(BOLD),
            space().width(Fill),
            key(
                ui.tr("Clear bar"),
                Some(Msg::Direction(None)),
                92.,
                ui.dark,
                ui.tr("Clear all jumps in this bar")
            )
        ]
        .align_y(Center),
        row![
            choice(Segno, "Segno", 72.),
            choice(SegnoSegno, ui.tr("Double segno"), 90.),
            choice(Coda, "Coda", 64.),
            choice(DoubleCoda, ui.tr("Double coda"), 86.),
            choice(Fine, "Fine", 76.)
        ]
        .spacing(8),
        space().height(2),
        text(ui.tr("Return")).size(14).font(BOLD),
        jumps([DaCapo, DaCapoAlFine, DaCapoAlCoda, DaCapoAlDoubleCoda]),
        jumps([DaSegno, DaSegnoAlFine, DaSegnoAlCoda, DaSegnoAlDoubleCoda]),
        jumps([
            DaSegnoSegno,
            DaSegnoSegnoAlFine,
            DaSegnoSegnoAlCoda,
            DaSegnoSegnoAlDoubleCoda
        ]),
        row![
            choice(DaCoda, "To Coda", 168.),
            choice(DaDoubleCoda, "To Double Coda", 244.)
        ]
        .spacing(8),
        container(
            column![
                text(ui.tr("Playback order")).size(12).color(ui.dim),
                text(ui.tr(ed.preview.as_str())).size(14)
            ]
            .spacing(5)
        )
        .width(Fill)
        .padding(12)
        .style(move |_| container::background(ui.dark))
    ]
    .spacing(10)
    .into()
}

fn endings(ui: Ui, mask: u8) -> El<'static> {
    let choice = |i: u8| {
        let active = mask & (1 << (i - 1)) != 0;
        let line = || container(space()).style(move |_| container::background(ui.white));
        let bracket = row![
            line().width(1).height(17),
            column![line().height(1).width(35), text(format!(" {i}.")).size(14)].width(35)
        ];
        row![
            checkbox(active).size(16).on_toggle(move |_| Msg::Ending(i)),
            button(bracket)
                .on_press(Msg::Ending(i))
                .padding(0)
                .style(paint(ui.base, 0.))
        ]
        .spacing(6)
        .align_y(Center)
    };
    let mut rows = column![].spacing(10);
    for i in 1..=4 {
        rows = rows.push(row![choice(i), choice(i + 4)].spacing(22));
    }
    rows.into()
}

fn marker<'a>(ui: Ui, title: &'a str, letter: &str, existing: bool) -> El<'a> {
    let mut presets = row![].spacing(6);
    for name in [
        ui.tr("Intro"),
        ui.tr("Verse"),
        ui.tr("Chorus"),
        ui.tr("Bridge"),
        ui.tr("Solo"),
        ui.tr("Outro"),
    ] {
        presets = presets.push(key(
            name,
            Some(Msg::MarkerText(name.into())),
            65.,
            if title == name { ui.active } else { ui.btn },
            ui.tr("Section name"),
        ));
    }
    let letters = std::iter::once(ui.tr("None").to_owned())
        .chain(('A'..='U').map(|c| c.to_string()))
        .collect::<Vec<_>>();
    let selected = if letter.is_empty() {
        ui.tr("None")
    } else {
        letter
    };
    let mut details = column![
        row![
            column![
                label(ui.tr("Name")),
                text_input(ui.tr("Name"), title)
                    .on_input(Msg::MarkerText)
                    .on_submit(Msg::Create)
                    .size(14)
                    .padding(7)
            ]
            .spacing(6)
            .width(Fill),
            column![
                label(ui.tr("Letter")),
                pick_list(
                    letters,
                    Some(selected.to_owned()),
                    move |value| Msg::Letter(if value == ui.tr("None") {
                        String::new()
                    } else {
                        value
                    })
                )
                .width(76)
                .text_size(14)
                .padding(7)
            ]
            .width(76)
            .spacing(6)
        ]
        .spacing(12),
        presets
    ]
    .spacing(12);
    if existing {
        details = details.push(key(
            ui.tr("Remove"),
            Some(Msg::RemoveMarker),
            65.,
            ui.btn,
            ui.tr("Remove section marker"),
        ));
    } else if title.trim().is_empty() && letter.is_empty() {
        details = details.push(label(ui.tr("Enter a name or choose a letter")));
    }
    details.into()
}

fn meter(ui: Ui, value: TimeSignature, through: bool) -> El<'static> {
    let mut choices = row![].spacing(6);
    for (numerator, denominator) in [(2, 4), (3, 4), (4, 4), (6, 8), (9, 8), (12, 8)] {
        let ts = TimeSignature {
            numerator,
            denominator,
        };
        choices = choices.push(key(
            format!("{numerator}/{denominator}"),
            Some(Msg::Signature(ts)),
            65.,
            if value == ts { ui.active } else { ui.btn },
            ui.tr("Common meters"),
        ));
    }
    let custom = row![
        text(ui.tr("Custom meter")).size(14),
        pick_list(
            (1..=22).collect::<Vec<u8>>(),
            Some(value.numerator),
            move |numerator| Msg::Signature(TimeSignature { numerator, ..value })
        )
        .width(74)
        .text_size(14),
        text("/"),
        pick_list(
            &[1, 2, 4, 8, 16, 32][..],
            Some(value.denominator),
            move |denominator| Msg::Signature(TimeSignature {
                denominator,
                ..value
            })
        )
        .width(74)
        .text_size(14),
    ]
    .spacing(10)
    .align_y(Center);
    column![
        label(ui.tr("Common meters")),
        choices,
        custom,
        checkbox(through)
            .label(ui.tr("Apply up to the next time change"))
            .text_size(14)
            .on_toggle(Msg::Through),
        label(if through {
            ui.tr("All tracks, keep notes")
        } else {
            ui.tr("Only this bar, keep all notes")
        })
    ]
    .spacing(14)
    .into()
}
impl crate::studio::TrackDialog {
    fn content(&self, ui: Ui) -> El<'_> {
        use Instrument::*;
        let mut choices = column![].spacing(3);
        for i in [Steel, Nylon, Electric, Bass, Drums] {
            choices = choices.push(
                button(text(ui.tr(i.name())).size(14))
                    .padding([8, 12])
                    .width(Fill)
                    .style(paint(
                        if i == self.instrument {
                            ui.active
                        } else {
                            ui.dark
                        },
                        4.,
                    ))
                    .on_press(Msg::Choose(i)),
            );
        }
        let track = self.instrument.track();
        let details = column![
            super::mixer::track_names(
                ui,
                &self.name,
                &self.short_name,
                ui.tr(self.instrument.name())
            ),
            label(if track.is_percussion() {
                ui.tr("Drums")
            } else {
                ui.tr("Standard tuning")
            }),
            field(&if track.is_percussion() {
                ui.tr("Standard Kit  ·  MIDI 10").into()
            } else {
                track.tuning_text().unwrap_or_default()
            }),
            text(if track.is_percussion() {
                ui.tr("Drum staff · Kit ⌘F6").into()
            } else {
                ui.lang.format(
                    "{} strings · Staff + TAB",
                    &[format_args!("{}", track.strings.len())],
                )
            })
            .size(13)
            .color(ui.dim)
        ]
        .spacing(10)
        .width(230);
        column![
            row![choices.width(172), details].spacing(22),
            label(ui.tr("Track color")),
            super::mixer::color_picker(ui, self.color)
        ]
        .spacing(10)
        .into()
    }
}

fn harmonic(ui: Ui, ed: &crate::harmonics::Editor) -> El<'_> {
    use crate::harmonics::NODES;
    use cecilia_core::{Harmonic::*, pitch_name};
    let current = match ed.value {
        Pinch => "Pinch",
        Tapped { .. } => "Tap",
        Semi => "Semi",
        _ => "Artificial",
    };
    let fret = ed.fret;
    let kind = pick_list(
        // Imported harmonic types stay visible as the current value.
        ["Artificial", "Tap"].map(|k| ui.choice(k)),
        Some(ui.choice(current)),
        move |kind| {
            Msg::SetHarmonic(match kind.value {
                "Tap" => Tapped {
                    fret: fret.saturating_add(12),
                },
                _ => Artificial { semitones: 12 },
            })
        },
    )
    .width(Fill)
    .text_size(14);
    let mut body =
        column![row![container(label(ui.tr("Harmonic type"))).width(78), kind].align_y(Center)]
            .spacing(10);
    let left = row![
        container(label(ui.tr("Left fingering"))).width(78),
        text(fret).size(14)
    ]
    .align_y(Center);
    if let Artificial { semitones } = ed.value {
        let name = move |s| {
            let interval = match s {
                12 => ui.tr("Octave"),
                19 => ui.tr("Octave + fifth"),
                24 => ui.tr("Two octaves"),
                28 => ui.tr("Two octaves + major third"),
                31 => ui.tr("Two octaves + fifth"),
                34 => ui.tr("Two octaves + minor seventh"),
                36 => ui.tr("Three octaves"),
                _ => ui.tr("Other interval"),
            };
            format!(
                "{}   {interval}",
                pitch_name(ed.pitch.saturating_add(s).min(127))
            )
        };
        let notes = pick_list(
            NODES.map(|(_, s)| name(s)),
            Some(name(semitones)),
            move |selected| {
                let s = NODES
                    .iter()
                    .find(|(_, s)| name(*s) == selected)
                    .map_or(semitones, |(_, s)| *s);
                Msg::SetHarmonic(Artificial { semitones: s })
            },
        )
        .width(Fill)
        .text_size(14);
        body = body
            .push(row![container(label(ui.tr("Sounding note"))).width(78), notes].align_y(Center));
    }
    body = body.push(left);
    if let Some(touch) = ed.touch_fret() {
        let right: El = if matches!(ed.value, Tapped { .. }) {
            pick_list(
                [12, 7, 5, 4].map(|n| fret.saturating_add(n)),
                Some(touch as u8),
                |fret| Msg::SetHarmonic(Tapped { fret }),
            )
            .text_size(14)
            .width(80)
            .into()
        } else {
            text(touch).size(14).into()
        };
        body = body.push(
            row![container(label(ui.tr("Right fingering"))).width(78), right].align_y(Center),
        );
    }
    if ed.existing {
        body = body.push(key(
            ui.tr("Remove"),
            Some(Msg::RemoveHarmonic),
            66.,
            ui.btn,
            ui.tr("Remove harmonic"),
        ));
    }
    body.into()
}

fn paste(ui: Ui, o: crate::clipboard::Options) -> El<'static> {
    use crate::clipboard::Options;
    let toggle = |name: &'static str, value: bool, next: Options| {
        row![
            text(name).size(13).width(Fill).align_x(iced::Right),
            toggler(value)
                .size(17)
                .on_toggle(move |_| Msg::PasteOptions(next)),
            text(ui.tr(if value { "On" } else { "Off" }))
                .size(13)
                .width(40)
        ]
        .spacing(8)
        .align_y(Center)
    };
    let mut body = column![
        text(ui.tr("Mode")).size(15).font(BOLD),
        row![
            text(ui.tr("Copies"))
                .size(13)
                .width(Fill)
                .align_x(iced::Right),
            key(
                "−",
                (o.times > 1).then(|| Msg::PasteOptions(Options {
                    times: o.times - 1,
                    ..o
                })),
                26.,
                ui.btn,
                ui.tr("Fewer copies")
            ),
            container(text(o.times).center().size(14))
                .center(34)
                .height(24)
                .style(|t| container::background(colors(t).black)),
            key(
                "+",
                (o.times < 99).then(|| Msg::PasteOptions(Options {
                    times: o.times + 1,
                    ..o
                })),
                26.,
                ui.btn,
                ui.tr("More copies")
            )
        ]
        .align_y(Center)
        .spacing(4),
        if o.multi {
            El::from(
                text(ui.tr("Insert full bars on all tracks"))
                    .size(13)
                    .color(ui.dim),
            )
        } else {
            El::from(toggle(
                ui.tr("Insert in this bar"),
                o.inline,
                Options {
                    inline: !o.inline,
                    ..o
                },
            ))
        },
        space().height(3),
        text(ui.tr("Paste attributes")).size(15).font(BOLD),
        toggle(
            ui.tr("Chord diagrams"),
            o.chords,
            Options {
                chords: !o.chords,
                ..o
            }
        ),
        toggle(
            ui.tr("Text and timers"),
            o.text,
            Options { text: !o.text, ..o }
        )
    ]
    .spacing(14);
    if o.multi {
        body = body
            .push(toggle(
                ui.tr("Master tempo changes"),
                o.tempo,
                Options {
                    tempo: !o.tempo,
                    ..o
                },
            ))
            .push(toggle(
                ui.tr("Volume and pan automation"),
                o.mix,
                Options { mix: !o.mix, ..o },
            ))
            .push(toggle(
                ui.tr("Section"),
                o.sections,
                Options {
                    sections: !o.sections,
                    ..o
                },
            ));
    }
    body.into()
}

pub(super) fn concert_switch(ui: Ui, on: bool) -> El<'static> {
    row![
        label(ui.tr("Concert pitch")),
        space().width(Fill),
        toggler(on).on_toggle(Msg::Concert).size(18),
        label(ui.tr(if on { "On" } else { "Off" }))
    ]
    .spacing(6)
    .align_y(Center)
    .into()
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Signature(cecilia_core::KeySignature);

impl std::fmt::Display for Signature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0.name())?;
        let n = self.0.accidentals;
        if n != 0 {
            write!(
                f,
                " ({})",
                if n > 0 { "#" } else { "b" }.repeat(n.unsigned_abs() as usize)
            )?;
        }
        Ok(())
    }
}

fn signature(ui: Ui, k: cecilia_core::KeySignature, on: bool) -> El<'static> {
    let mode = |minor, title| {
        key(
            title,
            Some(Msg::SetKey(cecilia_core::KeySignature { minor, ..k })),
            61.,
            if minor == k.minor { ui.active } else { ui.btn },
            title,
        )
    };
    let options = (-7..=7)
        .map(|accidentals| Signature(cecilia_core::KeySignature { accidentals, ..k }))
        .collect::<Vec<_>>();
    column![
        canvas(Signature(k)).width(Fill).height(78),
        concert_switch(ui, on),
        row![
            label(ui.tr("Mode")),
            space().width(Fill),
            mode(true, ui.tr("Minor")),
            mode(false, ui.tr("Major key"))
        ]
        .align_y(Center)
        .spacing(2),
        row![
            label(ui.tr("Note")),
            space().width(Fill),
            pick_list(options, Some(Signature(k)), |s| Msg::SetKey(s.0))
                .width(124)
                .text_size(14)
        ]
        .align_y(Center)
    ]
    .spacing(12)
    .into()
}

impl canvas::Program<Msg> for Signature {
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
        use cecilia_engrave::{display::FontKind, fonts::fonts};
        use iced::Point;
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let n = self.0.accidentals;
        let width = 96. + (n.unsigned_abs() as f32 * 10. - 50.).max(0.);
        frame.translate(iced::Vector::new((bounds.width - width) / 2., 0.));
        for i in 0..5 {
            frame.fill_rectangle(
                Point::new(0., 21. + i as f32 * 9.),
                iced::Size::new(width, 0.8),
                ui.dim,
            );
        }
        let mut glyph = |ch, x, y| {
            if let Some(path) = fonts().glyph_path(FontKind::Music, ch, x, y, 36.) {
                frame.fill(&crate::sheet::path(&path), ui.white);
            }
        };
        glyph('\u{e050}', 6., 48.);
        let (ch, steps) = if n < 0 {
            ('\u{e260}', [4, 7, 3, 6, 2, 5, 1])
        } else {
            ('\u{e262}', [8, 5, 9, 6, 3, 7, 4])
        };
        for (i, step) in steps
            .into_iter()
            .take(n.unsigned_abs() as usize)
            .enumerate()
        {
            glyph(ch, 34. + i as f64 * 10., 57. - f64::from(step) * 4.5);
        }
        vec![frame.into_geometry()]
    }
}

fn beat_text(ui: Ui, ed: &crate::beat_text::Editor) -> El<'_> {
    let b = ed.selected.beat;
    let mut head = row![
        text(ui.lang.format(
            "Track {}    Bar {}    Beat {}    Voice {}",
            &[
                format_args!("{}", b.track + 1),
                format_args!("{}", b.bar + 1),
                format_args!("{}", b.beat + 1),
                format_args!("{}", b.voice + 1)
            ]
        ))
        .size(13)
        .color(ui.dim),
        space().width(Fill)
    ]
    .align_y(Center)
    .height(24);
    if ed.existing {
        head = head.push(key(
            ui.tr("Remove"),
            Some(Msg::RemoveText),
            54.,
            ui.btn,
            ui.tr("Remove beat text"),
        ));
    }
    let input = text_editor(&ed.content)
        .id("beat-text")
        .placeholder(ui.tr("Enter playing instructions or text"))
        .height(110)
        .padding(10)
        .size(16)
        .key_binding(|event| {
            use iced::keyboard::{Key, key::Named};
            use text_editor::{Binding, Status};
            if matches!(event.status, Status::Focused { .. }) {
                match event.key.as_ref() {
                    Key::Named(Named::Enter) if event.modifiers.control() => {
                        return Some(Binding::Enter);
                    }
                    Key::Named(Named::Enter) => return Some(Binding::Custom(Msg::Create)),
                    Key::Named(Named::Escape) => return Some(Binding::Custom(Msg::Cancel)),
                    Key::Character("z" | "Z") if event.modifiers.command() => {
                        return Some(Binding::Custom(if event.modifiers.shift() {
                            Msg::Redo
                        } else {
                            Msg::Undo
                        }));
                    }
                    _ => {}
                }
            }
            Binding::from_key_press(event)
        })
        .on_action(Msg::TextInput);
    column![
        head,
        input,
        label(if ed.empty {
            ui.tr("Ctrl+Return for a new line. Empty beats become rests of equal length.")
        } else {
            ui.tr("Ctrl+Return for a new line, Return to confirm.")
        })
    ]
    .spacing(9)
    .into()
}

fn hairpin(ui: Ui, ed: &crate::dynamics::Editor) -> El<'static> {
    use cecilia_core::dynamic_name;
    let mark = |v| {
        text(dynamic_name(v).to_lowercase())
            .font(SERIF)
            .size(24)
            .center()
            .width(56)
    };
    let mut content = column![row![
        label(ui.tr("Initial dynamics")),
        space().width(Fill),
        label(ui.tr("Target dynamics"))
    ]]
    .spacing(12);
    if let Some((n, to)) = ed.target.zip(ed.to) {
        let mut choices = row![].spacing(4);
        for v in crate::dynamics::LEVELS {
            choices = choices.push(
                button(
                    text(dynamic_name(v).to_lowercase())
                        .font(SERIF)
                        .size(18)
                        .width(Fill)
                        .center(),
                )
                .on_press_maybe(ed.accepts(v).then_some(Msg::TargetDynamic(v)))
                .style(paint(if v == to { ui.active } else { ui.btn }, 4.))
                .width(Fill),
            );
        }
        content = content
            .push(
                row![
                    mark(ed.from),
                    canvas(palette::Wedge::hairpin(ed.kind, ui.white))
                        .width(Fill)
                        .height(36),
                    mark(to)
                ]
                .align_y(Center),
            )
            .push(choices)
            .push(
                text(ui.lang.format(
                    "Target at bar {}, beat {}, until the next change.",
                    &[
                        format_args!("{}", n.beat.bar + 1),
                        format_args!("{}", n.beat.beat + 1),
                    ],
                ))
                .size(13)
                .color(ui.dim),
            );
    } else {
        content = content.push(
            text(if ed.target.is_none() {
                ui.tr("No target note follows. Only the symbol is added.")
            } else {
                ui.tr("Dynamic limit reached. Only the symbol is added.")
            })
            .size(14),
        );
    }
    if ed.existing {
        content = content.push(key(
            ui.tr("Remove mark"),
            Some(Msg::RemoveHairpin),
            88.,
            ui.btn,
            ui.tr("Keep existing dynamics"),
        ));
    }
    content.into()
}

fn assistant_scope(
    ui: Ui,
    ed: &crate::assistant::Scope,
    all: Option<bool>,
) -> iced::widget::Column<'_, Msg> {
    use crate::assistant::Action::*;
    let scope = |selected| Msg::Scope(Selection(selected));
    let selection: El = if ed.has_selection {
        radio(ui.tr("Selected range"), true, Some(ed.selection), scope)
            .size(16)
            .text_size(14)
            .into()
    } else {
        text(ui.tr("○  Selection")).color(ui.dim).size(14).into()
    };
    let field = |i: usize| {
        let value = &ed.bars[i];
        let n = value.parse::<usize>().unwrap_or(0);
        let step = |symbol: &'static str, v: usize| {
            button(text(symbol).size(10).center().width(Fill))
                .width(22)
                .height(14)
                .padding(0)
                .style(paint(ui.btn, 2.))
                .on_press_maybe(
                    (1..=ed.total)
                        .contains(&v)
                        .then(|| Msg::Scope(Bar(i, v.to_string()))),
                )
        };
        row![
            text_input("—", value)
                .size(14)
                .padding(5)
                .width(54)
                .on_input(move |s| Msg::Scope(Bar(i, s)))
                .on_submit(Msg::Create),
            column![
                step("▲", n.saturating_add(1)),
                step("▼", n.saturating_sub(1))
            ]
            .spacing(1)
        ]
        .align_y(Center)
    };
    let mut range = row![
        radio(ui.tr("From bar"), false, Some(ed.selection), scope)
            .size(16)
            .text_size(14),
        field(0),
        text(ui.tr("to")).size(14),
        field(1),
    ]
    .align_y(Center)
    .spacing(8);
    if let Some(all) = all {
        range = range.push(space().width(Fill)).push(
            checkbox(all)
                .label(ui.tr("All voices"))
                .size(16)
                .text_size(14)
                .on_toggle(|v| Msg::Resonance(crate::resonance::Action::All(v))),
        );
    }
    column![text(ui.tr("Range")).font(BOLD).size(15), selection, range].spacing(10)
}

fn resonance(ui: Ui, ed: &crate::resonance::Editor) -> El<'_> {
    use crate::resonance::{Action::*, Kind};
    let mut strings = column![].spacing(2);
    for (i, &(midi, state)) in ed.strings.iter().enumerate() {
        let (icon, bg, name) = match (state, ed.kind) {
            (None, _) => ("−", ui.btn, ui.tr("No change")),
            (Some(false), _) => ("", ui.btn, ui.tr("Remove")),
            (Some(true), Kind::Ring) => ("✓", ui.active, ui.tr("Let ring")),
            (Some(true), Kind::Palm) => ("✓", ui.active, ui.tr("Palm mute")),
        };
        let thickness = 1. + 4. * i as f32 / ed.strings.len().saturating_sub(1).max(1) as f32;
        let content = row![
            text(super::tuning::pitch(midi)).size(14).width(38),
            container(space())
                .height(thickness)
                .width(Fill)
                .style(move |_| container::background(ui.tab)),
            container(text(icon).size(14))
                .center(18)
                .style(move |_| container::Style {
                    background: Some(bg.into()),
                    border: border::rounded(4),
                    ..Default::default()
                }),
            text(name).size(14).width(76)
        ]
        .spacing(9)
        .align_y(Center);
        strings = strings.push(
            button(content)
                .width(Fill)
                .padding([3, 6])
                .style(paint(ui.base, 4.))
                .on_press(Msg::Resonance(Cycle(i))),
        );
    }
    let mut body = assistant_scope(ui, &ed.scope, Some(ed.all))
        .push(text(ui.tr("Strings")).font(BOLD).size(15))
        .push(scrollable(strings).height(iced::Length::Shrink).width(Fill));
    if let Some(warning) = ed.scope.warning {
        body = body.push(text(ui.tr(warning)).size(13).color(color!(0xff997a)));
    }
    body.into()
}

fn transpose(ui: Ui, ed: &crate::transpose::Editor) -> El<'_> {
    use crate::transpose::{Mode::*, Settings};
    let o = ed.options;
    let choice = |title: &'static str, active: bool, next: Settings| {
        key(
            title,
            Some(Msg::TransposeOptions(next)),
            98.,
            if active { ui.active } else { ui.btn },
            title,
        )
    };
    let mut bars = row![
        container(label(ui.tr("Bar range"))).width(85),
        choice(
            ui.tr("All bars"),
            !o.selection,
            Settings {
                selection: false,
                ..o
            }
        )
    ]
    .spacing(3)
    .align_y(Center);
    if let Some(range) = &ed.range {
        bars = bars
            .push(choice(
                ui.tr("Selected range"),
                o.selection,
                Settings {
                    selection: true,
                    ..o
                },
            ))
            .push(text(range).size(12).color(ui.dim));
    }
    let mut body = column![
        bars,
        row![
            container(label(ui.tr("Track"))).width(85),
            choice(
                ui.tr("This track"),
                !o.all,
                Settings {
                    all: false,
                    keys: false,
                    ..o
                }
            ),
            choice(ui.tr("All tracks"), o.all, Settings { all: true, ..o })
        ]
        .spacing(3)
        .align_y(Center),
        rule::horizontal(1),
        row![
            container(label(ui.tr("Method"))).width(85),
            choice(
                ui.tr("Semitone"),
                o.mode == Semitones,
                Settings {
                    mode: Semitones,
                    ..o
                }
            ),
            choice(
                ui.tr("Fixed interval"),
                o.mode == Chromatic,
                Settings {
                    mode: Chromatic,
                    ..o
                }
            ),
            choice(
                ui.tr("Diatonic"),
                o.mode == Diatonic,
                Settings {
                    mode: Diatonic,
                    keys: false,
                    ..o
                }
            )
        ]
        .spacing(3)
        .align_y(Center),
    ]
    .spacing(13);
    if o.mode == Semitones {
        body = body.push(
            row![
                container(label(ui.tr("Semitones"))).width(85),
                key(
                    "−",
                    (o.semitones > -24).then(|| Msg::TransposeOptions(Settings {
                        semitones: o.semitones - 1,
                        ..o
                    })),
                    30.,
                    ui.btn,
                    ui.tr("Lower one semitone")
                ),
                pick_list(
                    (-24i8..=24).collect::<Vec<_>>(),
                    Some(o.semitones),
                    move |semitones| Msg::TransposeOptions(Settings { semitones, ..o })
                )
                .width(74)
                .text_size(14),
                key(
                    "+",
                    (o.semitones < 24).then(|| Msg::TransposeOptions(Settings {
                        semitones: o.semitones + 1,
                        ..o
                    })),
                    30.,
                    ui.btn,
                    ui.tr("Raise one semitone")
                ),
                label(ui.tr("Negative down, positive up"))
            ]
            .spacing(4)
            .align_y(Center),
        );
    } else {
        let mut interval = row![container(label(ui.tr("Interval"))).width(85)]
            .spacing(4)
            .align_y(Center);
        if o.mode == Chromatic {
            interval = interval.push(
                pick_list(
                    Settings::qualities(o.degree)
                        .iter()
                        .map(|&q| ui.choice(q))
                        .collect::<Vec<_>>(),
                    Some(ui.choice(o.quality)),
                    move |q| {
                        Msg::TransposeOptions(Settings {
                            quality: q.value,
                            ..o
                        })
                    },
                )
                .width(64)
                .text_size(14),
            );
        }
        interval = interval
            .push(
                pick_list([1u8, 2, 3, 4, 5, 6, 7], Some(o.degree), move |degree| {
                    let valid = Settings::qualities(degree);
                    let quality = if valid.contains(&o.quality) {
                        o.quality
                    } else {
                        valid[0]
                    };
                    Msg::TransposeOptions(Settings {
                        degree,
                        quality,
                        ..o
                    })
                })
                .width(58)
                .text_size(14),
            )
            .push(label(ui.tr("degree +")))
            .push(
                pick_list([0u8, 1, 2], Some(o.octaves), move |octaves| {
                    Msg::TransposeOptions(Settings { octaves, ..o })
                })
                .width(56)
                .text_size(14),
            )
            .push(label(ui.tr("octaves")));
        body = body.push(interval).push(
            row![
                container(label(ui.tr("Direction"))).width(85),
                choice(ui.tr("Up"), !o.down, Settings { down: false, ..o }),
                choice(ui.tr("Down"), o.down, Settings { down: true, ..o }),
                text(if o.mode == Chromatic {
                    ui.lang
                        .format("{:+} semitones", &[format_args!("{:+}", o.distance())])
                } else {
                    ui.tr("By key signature").into()
                })
                .color(ui.dim)
                .size(13)
            ]
            .spacing(3)
            .align_y(Center),
        );
    }
    let mut keys = checkbox(o.keys)
        .label(ui.tr("Include keys"))
        .size(16)
        .text_size(14);
    if o.all && o.mode != Diatonic {
        keys = keys.on_toggle(move |keys| Msg::TransposeOptions(Settings { keys, ..o }));
    }
    body = body
        .push(rule::horizontal(1))
        .push(
            row![
                checkbox(o.chords)
                    .label(ui.tr("Include chord diagrams"))
                    .size(16)
                    .text_size(14)
                    .on_toggle(move |chords| Msg::TransposeOptions(Settings { chords, ..o })),
                keys
            ]
            .spacing(24),
        )
        .push(
            text(ui.tr("All voices except drums. Select all tracks to change keys."))
                .color(ui.dim)
                .size(13),
        );
    if !ed.warning.is_empty() {
        body = body.push(
            text(ui.lang.message(&ed.warning))
                .size(13)
                .color(color!(0xff956d)),
        );
    }
    body.into()
}

fn commands<'a>(ui: Ui, p: &'a crate::commands::Palette, app: &'a App) -> El<'a> {
    let input = text_editor(&p.input)
        .id("commands")
        .height(36)
        .padding(8)
        .size(15)
        .placeholder(ui.tr("Type a command, ? for list, ↑ ↓ for history"))
        .key_binding(|event| {
            use iced::keyboard::{Key, key::Named};
            use text_editor::{Binding, Status};
            if matches!(event.status, Status::Focused { .. }) {
                let msg = match event.key.as_ref() {
                    Key::Named(Named::Enter) => Msg::Create,
                    Key::Named(Named::Tab) => Msg::NextField(false),
                    Key::Named(Named::Escape) => Msg::Cancel,
                    Key::Named(Named::ArrowUp) => Msg::String(-1),
                    Key::Named(Named::ArrowDown) => Msg::String(1),
                    _ => return Binding::from_key_press(event),
                };
                return Some(Binding::Custom(msg));
            }
            Binding::from_key_press(event)
        })
        .on_action(Msg::TextInput);
    let entries = p.results();
    let mut panel = column![
        row![
            input,
            key("×", Some(Msg::Cancel), 28., ui.btn, ui.tr("Close  Esc"))
        ]
        .align_y(Center)
        .spacing(8)
    ]
    .spacing(4);
    for (i, item) in entries
        .iter()
        .enumerate()
        .skip(p.cursor.saturating_sub(6))
        .take(7)
    {
        let selected = i == p.cursor;
        let row = row![
            text(item.0).font(BOLD).size(14).width(165),
            text(ui.tr(item.1)).size(13),
            space().width(Fill),
            text(if selected { "↵" } else { "" }).size(14)
        ]
        .align_y(Center);
        panel = panel.push(
            button(row)
                .padding([6, 10])
                .on_press_maybe(item.available(app).then_some(Msg::CommandAt(i)))
                .style(paint(if selected { ui.active } else { ui.dark }, 4.)),
        );
    }
    let hint = if p.input.text().is_empty() {
        if app.drums() {
            ui.tr("Type a command, ? for list, ↑ ↓ for history")
        } else {
            ui.tr("? Commands    @ Actions    > Dynamics or chords    : Go to bar")
        }
    } else if let Some(item) = entries.get(p.cursor) {
        if item.hint().is_empty() {
            ui.tr("↑ ↓ Select    Tab Complete    ↵ Confirm")
        } else {
            item.hint()
        }
    } else {
        ui.tr("No matching commands")
    };
    let mut footer = row![
        text(ui.tr(p.error.unwrap_or(hint)))
            .size(13)
            .color(if p.error.is_some() {
                color!(0xff9684)
            } else {
                ui.dim
            }),
        space().width(Fill)
    ]
    .padding([4, 6])
    .align_y(Center);
    if entries.len() > 1 {
        footer = footer
            .push(
                text(format!("{} / {}  ", p.cursor + 1, entries.len()))
                    .size(12)
                    .color(ui.dim),
            )
            .push(key(
                "↑",
                Some(Msg::String(-1)),
                26.,
                ui.btn,
                ui.tr("Previous"),
            ))
            .push(key("↓", Some(Msg::String(1)), 26., ui.btn, ui.tr("Next")));
    }
    let card = container(panel.push(footer))
        .max_width(590)
        .padding(10)
        .style(move |_| container::Style {
            text_color: Some(ui.white),
            background: Some(ui.base.into()),
            border: border::rounded(8).color(ui.btn).width(1),
            ..Default::default()
        });
    let shade = mouse_area(
        container(space())
            .width(Fill)
            .height(Fill)
            .style(move |_| container::background(Color::from_rgba(0., 0., 0., 0.22))),
    )
    .on_press(Msg::Cancel);
    stack![
        shade,
        container(opaque(card))
            .padding(iced::Padding::new(8.).top(83.))
            .center_x(Fill)
    ]
    .into()
}
