use super::*;
use crate::backing::Action as Edit;
use cecilia_audio::SYNC_RATE;
use iced::{
    Point, Rectangle, Renderer, Size,
    advanced::mouse,
    widget::{
        Action,
        canvas::{self, Event, Frame, Geometry},
        column,
    },
};

const WAVE: Color = color!(0x7dd6cc);
const LEFT: f32 = 248.;

pub fn panel(ui: Ui, a: &App) -> El<'_> {
    let panel = &a.backing;
    let height = panel.height(a.panels[1]);
    let toggle = key(
        if panel.visible { "⌄" } else { "⌃" },
        Some(Msg::Backing(Edit::Toggle)),
        24.,
        ui.btn,
        ui.tr("Show or hide waveform"),
    );
    let audio = a.doc.score.audio.as_ref();
    let file = audio
        .and_then(|s| s.file.as_deref())
        .and_then(|s| s.rsplit('/').next())
        .unwrap_or(ui.tr("Audio track"));
    let picker = key(
        if audio.is_some() {
            ui.tr("Replace")
        } else {
            ui.tr("Add")
        },
        Some(Msg::AddRecording),
        44.,
        ui.btn,
        ui.tr("Select local audio. Save as .gp to embed"),
    );
    let remove = key(
        "×",
        audio.map(|_| Msg::Backing(Edit::Remove)),
        24.,
        ui.btn,
        ui.tr("Remove audio and sync points. Undo available"),
    );
    let Some(rec) = &panel.recording else {
        return container(
            row![
                toggle,
                text(ui.tr("Audio track")).size(14),
                space().width(Fill),
                text(ui.tr("Drop audio here or choose a file"))
                    .size(13)
                    .color(ui.dim),
                picker,
                space().width(Fill),
                remove
            ]
            .align_y(Center)
            .spacing(10),
        )
        .padding([0, 10])
        .height(height)
        .center_y(height)
        .style(move |_| container::background(ui.dark))
        .into();
    };
    let padding = audio.map_or(0, |s| s.frame_padding);
    let controls: El = if panel.visible {
        let nudge = |by| Msg::Backing(Edit::Padding(padding.saturating_add(by)));
        column![
            row![
                toggle,
                tooltip(
                    container(text(clip(file, 15)).size(12).font(BOLD))
                        .clip(true)
                        .width(Fill)
                        .height(18),
                    text(file).size(12),
                    Position::FollowCursor
                )
                .style(|t| container::background(colors(t).black)),
                picker,
                remove
            ]
            .spacing(5)
            .align_y(Center),
            row![
                text(clock(rec.clip.duration())).size(12).color(WAVE),
                mixer::audio_mix(ui, a)
            ]
            .spacing(8)
            .align_y(Center),
            row![
                key(
                    "−",
                    Some(nudge(-441)),
                    22.,
                    ui.btn,
                    ui.tr("Audio 10 ms earlier")
                ),
                key(
                    format!("{:+.0} ms", padding as f64 * 1000. / SYNC_RATE),
                    Some(Msg::Backing(Edit::Padding(0))),
                    85.,
                    ui.dark,
                    ui.tr("Reset position · ⌘ drag waveform to adjust")
                ),
                key(
                    "+",
                    Some(nudge(441)),
                    22.,
                    ui.btn,
                    ui.tr("Audio 10 ms later")
                ),
                space().width(Fill),
                key(
                    ui.tr("Clear sync"),
                    audio
                        .filter(|s| !s.points.is_empty())
                        .map(|_| Msg::Backing(Edit::Reset)),
                    74.,
                    ui.btn,
                    ui.tr("Clear sync points and restore score tempo")
                )
            ]
            .spacing(3)
            .align_y(Center)
        ]
        .spacing(5)
        .into()
    } else {
        row![
            toggle,
            text(ui.tr("Audio track")).size(12).color(WAVE),
            mixer::audio_mix(ui, a)
        ]
        .align_y(Center)
        .spacing(5)
        .into()
    };
    row![
        container(controls)
            .padding([0, 8])
            .width(LEFT)
            .center_y(height)
            .style(move |_| container::background(ui.base)),
        canvas(Wave(a)).width(Fill).height(height)
    ]
    .height(height)
    .into()
}

struct Wave<'a>(&'a App);
#[derive(Default)]
struct Gesture {
    cursor: Option<Point>,
    command: bool,
    last: Option<mouse::Click>,
    drag: Option<Drag>,
}

#[derive(Clone, Copy)]
enum Drag {
    Padding(f32),
    Anchor(usize, f32, bool),
}

impl Wave<'_> {
    fn window(&self) -> (f64, f64) {
        let duration = self.0.doc.sequence.duration.max(0.01);
        let span = duration.min(30.) / 2f64.powf(f64::from(self.0.backing.zoom));
        let start = ((self.0.display_time() / span).floor() * span).clamp(0., duration - span);
        (start, span)
    }
}

impl canvas::Program<Msg> for Wave<'_> {
    type State = Gesture;
    fn update(
        &self,
        s: &mut Gesture,
        event: &Event,
        b: Rectangle,
        c: mouse::Cursor,
    ) -> Option<Action<Msg>> {
        use iced::mouse::Event::*;
        let (start, span) = self.window();
        let time = |x: f32| start + span * f64::from((x / b.width).clamp(0., 1.));
        let seq = &self.0.doc.sequence;
        let emit = |m| Some(Action::publish(m).and_capture());
        match event {
            Event::Keyboard(iced::keyboard::Event::ModifiersChanged(m)) => s.command = m.command(),
            Event::Mouse(WheelScrolled { delta })
                if self.0.backing.visible && c.is_over(b) && s.drag.is_none() =>
            {
                let step = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / 80.,
                };
                if step != 0. {
                    return emit(Msg::Backing(Edit::Zoom(step)));
                }
            }
            Event::Mouse(CursorMoved { position }) => {
                s.cursor = Some(*position);
                if s.drag.is_some() {
                    return Some(Action::request_redraw().and_capture());
                }
            }
            Event::Mouse(ButtonPressed(mouse::Button::Left)) => {
                let p = s.cursor.or_else(|| c.position())?;
                if !b.contains(p) {
                    return None;
                }
                let x = p.x - b.x;
                if self.0.backing.visible {
                    if s.command {
                        s.drag = Some(Drag::Padding(x));
                        return Some(Action::capture());
                    }
                    if p.y - b.y < 22. {
                        let click = mouse::Click::new(p, mouse::Button::Left, s.last);
                        s.last = Some(click);
                        let idx = seq
                            .bars()
                            .partition_point(|bar| seq.time_at_tick(bar.start) < time(x - 7.));
                        if let Some(bar) = seq.bars().get(idx)
                            && idx > 0
                            && seq.time_at_tick(bar.start) <= time(x + 7.)
                        {
                            let on = seq.anchors.iter().any(|a| a.0 == bar.start);
                            s.drag = Some(Drag::Anchor(
                                idx,
                                x,
                                click.kind() == mouse::click::Kind::Double && on,
                            ));
                            return Some(Action::capture());
                        }
                    }
                }
                return emit(Msg::Seek(time(x)));
            }
            Event::Mouse(ButtonReleased(mouse::Button::Left)) => {
                let drag = s.drag.take()?;
                let x = s.cursor.or_else(|| c.position())?.x - b.x;
                let edit = match drag {
                    Drag::Padding(from) => {
                        let frames = self.0.doc.score.audio.as_ref()?.frame_padding;
                        let offset = ((time(x) - time(from)) * SYNC_RATE).round() as i64;
                        Edit::Padding(frames.saturating_add(offset))
                    }
                    Drag::Anchor(i, from, remove) => {
                        let t = seq.time_at_tick(seq.bars().get(i)?.start);
                        if (x - from).abs() < 2. {
                            if !remove
                                && !s
                                    .last
                                    .is_some_and(|c| c.kind() == mouse::click::Kind::Double)
                            {
                                return emit(Msg::Seek(t));
                            }
                            Edit::Sync(i, (!remove).then_some(t))
                        } else {
                            Edit::Sync(i, Some(t + time(x) - time(from)))
                        }
                    }
                };
                return emit(Msg::Backing(edit));
            }
            Event::Mouse(CursorLeft) | Event::Window(iced::window::Event::Unfocused) => {
                *s = Gesture::default()
            }
            _ => {}
        }
        None
    }
    fn mouse_interaction(&self, s: &Gesture, b: Rectangle, c: mouse::Cursor) -> mouse::Interaction {
        if s.drag.is_some() {
            mouse::Interaction::Grabbing
        } else if c.is_over(b) {
            if s.command {
                mouse::Interaction::Grab
            } else {
                mouse::Interaction::Pointer
            }
        } else {
            mouse::Interaction::default()
        }
    }
    fn draw(
        &self,
        s: &Gesture,
        renderer: &Renderer,
        theme: &Theme,
        b: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let ui = colors(theme);
        let a = self.0;
        let rec = a.backing.recording.as_ref().unwrap();
        let seq = &a.doc.sequence;
        let (start, span) = self.window();
        let x = |t: f64| ((t - start) / span) as f32 * b.width;
        let mut f = Frame::new(renderer, b.size());
        let (top, base) = if a.backing.visible {
            (22., b.height - 16.)
        } else {
            (1., b.height - 1.)
        };
        let rect =
            |f: &mut Frame, x, y, w, h, c| f.fill_rectangle(Point::new(x, y), Size::new(w, h), c);
        rect(&mut f, 0., 0., b.width, b.height, ui.dark);
        rect(&mut f, 0., top, b.width, base - top, ui.desk);
        if let Some((first, last)) = a.selection_times() {
            let l = x(first).max(0.);
            let r = x(last).min(b.width);
            if l < r {
                rect(
                    &mut f,
                    l,
                    top,
                    r - l,
                    base - top,
                    ui.accent.scale_alpha(0.23),
                );
            }
        }
        let cursor = s.cursor.map_or(0., |p| (p.x - b.x).clamp(0., b.width));
        let shift = if let Some(Drag::Padding(from)) = s.drag {
            span * f64::from((cursor - from) / b.width)
        } else {
            0.
        };
        let origin = seq.audio_start.unwrap_or_default() - shift;
        let mid = (base + top) / 2.;
        let buckets = f64::from(rec.clip.rate) / f64::from((rec.clip.rate / 200).max(1));
        let index = |i: usize| (start + origin + span * i as f64 / f64::from(b.width)) * buckets;
        let ink = if a.master_mix().audio == 0. {
            ui.dim
        } else {
            WAVE
        };
        let wave = canvas::Path::new(|p| {
            for i in 0..b.width as usize {
                let l = index(i);
                let r = index(i + 1);
                if r <= 0. || l >= rec.peaks.len() as f64 {
                    continue;
                }
                let slice = &rec.peaks[l as usize..(r.ceil() as usize).min(rec.peaks.len())];
                let (low, high) = slice
                    .iter()
                    .fold((0f32, 0f32), |(lo, hi), v| (lo.min(v.0), hi.max(v.1)));
                let scale = (base - top) * 0.48;
                p.move_to(Point::new(i as f32 + 0.5, mid - high.min(1.) * scale - 0.5));
                p.line_to(Point::new(i as f32 + 0.5, mid - low.max(-1.) * scale + 0.5));
            }
        });
        f.stroke(
            &wave,
            canvas::Stroke::default().with_width(1.).with_color(ink),
        );
        let begin = seq
            .bars()
            .partition_point(|bar| seq.time_at_tick(bar.start) < start);
        let mut last = -60.;
        for (i, bar) in seq.bars().iter().enumerate().skip(begin) {
            let t = seq.time_at_tick(bar.start);
            let px = x(t);
            if px >= b.width {
                break;
            }
            let synced = seq.anchors.iter().any(|p| p.0 == bar.start);
            if px - last < 32. && !synced {
                continue;
            }
            last = px;
            rect(
                &mut f,
                px,
                top,
                1.,
                base - top,
                if synced {
                    ui.white
                } else {
                    Color::from_rgba(1., 1., 1., 0.23)
                },
            );
            if !a.backing.visible {
                continue;
            }
            if i > 0 {
                let marker = canvas::Path::new(|p| {
                    p.move_to(Point::new(px - 5., 12.));
                    p.line_to(Point::new(px + 5., 12.));
                    p.line_to(Point::new(px, 21.));
                    p.close();
                });
                f.fill(&marker, if synced { ui.white } else { ui.btn });
            }
            if px + 92. < b.width
                && (synced || i == 0)
                && seq
                    .bars()
                    .get(i + 1)
                    .is_none_or(|next| x(seq.time_at_tick(next.start)) - px > 96.)
            {
                f.fill_text(canvas::Text {
                    content: format!("{:.1} bpm", seq.bpm_at(bar.start)),
                    position: Point::new(px + 28., 2.),
                    size: 11.into(),
                    color: WAVE,
                    ..Default::default()
                });
            }
            for (label, y, color) in [
                ((bar.bar + 1).to_string(), 2., ui.white),
                (clock(t), base + 1., ui.dim),
            ] {
                f.fill_text(canvas::Text {
                    content: label,
                    position: Point::new(px + 6., y),
                    size: 11.into(),
                    color,
                    ..Default::default()
                });
            }
        }
        let play = x(a.display_time());
        rect(&mut f, play, 0., 2., b.height, ui.accent);
        if matches!(s.drag, Some(Drag::Anchor(..))) {
            rect(&mut f, cursor, 0., 2., b.height, ui.white);
        }
        vec![f.into_geometry()]
    }
}
