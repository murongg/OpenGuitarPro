//! Track list edits share the same index space as the score, mixer and layout.
use crate::{App, Change, Document, Msg, studio::Dialog};
use cecilia_core::{Color, LyricLine, Track, TrackKind, design::BeatOffset};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Menu,
    Info,
    Up,
    Down,
    Duplicate,
    Delete,
}

pub const PALETTE: [u32; 10] = [
    0xf59479, 0x80bf60, 0x77c9df, 0xe9d67f, 0xbea1df, 0xf07f9f, 0x709aff, 0xf9af50, 0x45c9ab,
    0xb4b8c8,
];

// Assign a real color on creation. GP8 renders a zero RGB triplet as a black timeline.
pub fn palette_color(index: usize) -> Color {
    let [_, r, g, b] = PALETTE[index % PALETTE.len()].to_be_bytes();
    Color { r, g, b }
}

pub fn editable(t: &Track) -> bool {
    t.is_percussion() || t.kind == TrackKind::Fretted && !t.strings.is_empty()
}

pub struct Info {
    pub index: usize,
    pub name: String,
    pub short_name: String,
    pub color: Color,
    pub display: Option<Color>,
}

impl Info {
    pub fn exchange(&mut self, app: &mut App) {
        let t = &mut app.doc.score.tracks[self.index];
        std::mem::swap(&mut t.short_name, &mut self.short_name);
        std::mem::swap(&mut t.name, &mut self.name);
        std::mem::swap(&mut t.color, &mut self.color);
        std::mem::swap(&mut t.display_color, &mut self.display);
        app.relayout();
    }
}

#[derive(Default)]
struct Part {
    track: Track,
    lines: Option<Vec<LyricLine>>,
    offsets: Vec<BeatOffset>,
    manual: bool,
    hidden: bool,
}

pub struct Splice {
    at: usize,
    part: Option<Part>,
    focus: usize,
    bar: usize,
}

impl Document {
    fn remap_tracks(&mut self, map: impl Fn(usize) -> usize) {
        self.verses = std::mem::take(&mut self.verses)
            .into_iter()
            .map(|(i, v)| (map(i), v))
            .collect();
        self.manual_lyrics = self.manual_lyrics.iter().copied().map(&map).collect();
        self.hidden_tracks = self.hidden_tracks.iter().copied().map(&map).collect();
        let offsets = &mut self.score.design.beat_offsets;
        for o in offsets.iter_mut() {
            o.track = map(o.track);
        }
        offsets.sort_by_key(|o| o.track);
    }

    fn remove_target(&self, i: usize) -> Result<usize, &'static str> {
        let score = &self.score;
        let focus = score
            .tracks
            .iter()
            .enumerate()
            .filter(|(j, t)| *j != i && editable(t))
            .min_by_key(|(j, _)| {
                (
                    *j != self.track,
                    self.multitrack && self.hidden_tracks.contains(j),
                    j.abs_diff(i),
                    *j < i,
                )
            })
            .map(|(j, _)| if j > i { j - 1 } else { j })
            .ok_or("Keep at least one editable track")?;
        for (bar, m) in score.master_bars.iter().enumerate() {
            if score.variable_length(bar) && !m.tempo_changes.is_empty() {
                let ticks = score
                    .tracks
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != i)
                    .filter_map(|(_, t)| t.bars.get(bar))
                    .flat_map(|b| &b.voices)
                    .map(|v| v.ticks())
                    .max()
                    .unwrap_or(0);
                if m.tempo_changes
                    .iter()
                    .any(|c| c.tick >= m.flexible_ticks(ticks))
                {
                    return Err("Move or delete the tempo point before deleting this track");
                }
            }
        }
        Ok(focus)
    }
}

impl Splice {
    fn edit(app: &mut App, at: usize, part: Option<Part>, focus: usize) {
        app.edit(Change::Tracks(Box::new(Self {
            at,
            part,
            focus,
            bar: app.bar(),
        })));
    }

    pub fn append(app: &mut App, track: Track) {
        let i = app.doc.score.tracks.len();
        app.edit(Self::insertion(i, track, i, app.bar()));
    }

    pub fn insertion(at: usize, track: Track, focus: usize, bar: usize) -> Change {
        Change::Tracks(Box::new(Self {
            at,
            part: Some(Part {
                track,
                ..Default::default()
            }),
            focus,
            bar,
        }))
    }

    pub fn exchange(&mut self, app: &mut App) {
        app.pause();
        app.sheet_drag.set(None);
        let doc = &mut app.doc;
        let i = self.at;
        let focus = std::mem::replace(&mut self.focus, doc.track);
        if let Some(part) = self.part.take() {
            doc.remap_tracks(|j| if j >= i { j + 1 } else { j });
            doc.score.tracks.insert(i, part.track);
            if let Some(lines) = part.lines {
                doc.verses.insert(i, lines);
            }
            if part.manual {
                doc.manual_lyrics.insert(i);
            }
            if part.hidden {
                doc.hidden_tracks.insert(i);
            }
            let offsets = &mut doc.score.design.beat_offsets;
            let start = offsets.partition_point(|o| o.track < i);
            offsets.splice(start..start, part.offsets);
        } else {
            self.part = Some(Part {
                track: doc.score.tracks.remove(i),
                lines: doc.verses.remove(&i),
                manual: doc.manual_lyrics.remove(&i),
                hidden: doc.hidden_tracks.remove(&i),
                offsets: doc
                    .score
                    .design
                    .beat_offsets
                    .extract_if(.., |o| o.track == i)
                    .collect(),
            });
            doc.remap_tracks(|j| if j > i { j - 1 } else { j });
        }
        // Retire old beat references before either the timers or the cursor see new indices.
        app.clear_selection();
        app.doc.active_voice = 0;
        app.doc.switch(focus);
        app.refresh();
        let _ = app.update(Msg::Cell(focus, self.bar));
    }
}

impl App {
    pub fn step_track(&mut self, forward: bool) {
        let mut tracks = self
            .doc
            .score
            .tracks
            .iter()
            .enumerate()
            .filter_map(|(i, t)| editable(t).then_some(i));
        let target = if forward {
            tracks.find(|&i| i > self.doc.track)
        } else {
            tracks.rfind(|&i| i < self.doc.track)
        };
        let Some(target) = target else { return };
        // Written positions also exist in alternate endings absent from the play order.
        let bar = self.bar();
        let at = self.selected.and_then(|n| self.doc.location(n.beat));
        let _ = self.update(Msg::Track(target));
        if self.playing {
            return;
        }
        if self.simile(bar).is_some() {
            self.focus_simile(bar);
            return;
        }
        let beat = at
            .and_then(|loc| self.doc.at_voice(loc, 0))
            .or_else(|| self.doc.at_playhead(self.position, 0))
            .filter(|b| b.bar == bar)
            .unwrap_or_else(|| self.bar_start(bar).beat);
        let n = crate::document::Selection {
            beat,
            string: self.doc.first_string(beat),
        };
        if self.doc.editable(n) {
            self.focus_note(n)
        }
    }

    pub fn swap_tracks(&mut self, a: usize, b: usize) {
        let swap = |i| {
            if i == a {
                b
            } else if i == b {
                a
            } else {
                i
            }
        };
        self.doc.score.tracks.swap(a, b);
        self.doc.remap_tracks(swap);
        self.doc.track = swap(self.doc.track);
        for s in [&mut self.selected, &mut self.range_anchor]
            .into_iter()
            .flatten()
        {
            s.beat.track = swap(s.beat.track);
        }
        if let Some((first, last)) = &mut self.detached_range {
            first.beat.track = swap(first.beat.track);
            last.beat.track = swap(last.beat.track);
        }
        self.sheet_drag.set(None);
        self.relayout();
        self.refresh();
    }

    pub fn manage(&mut self, i: usize, action: Action) -> Option<Dialog> {
        self.status.clear();
        self.pending = None;
        self.mixing = None;
        let tracks = &self.doc.score.tracks;
        let t = tracks.get(i)?;
        match action {
            Action::Menu => return Some(Dialog::TrackMenu(i)),
            Action::Info => {
                let info = Info {
                    index: i,
                    name: t.name.clone(),
                    short_name: t.short_name.clone(),
                    color: t.color,
                    display: t.display_color,
                };
                self.pause();
                return Some(Dialog::TrackInfo(info));
            }
            Action::Up if i > 0 => self.edit(Change::SwapTracks(i, i - 1)),
            Action::Down if i + 1 < tracks.len() => self.edit(Change::SwapTracks(i, i + 1)),
            Action::Up | Action::Down => {}
            Action::Duplicate if editable(t) => {
                let mut track = t.clone();
                if let Err(e) = self.doc.assign_channel(&mut track) {
                    self.status = e;
                    return None;
                }
                for n in 2.. {
                    track.name = format!("{} ({n})", t.name);
                    if tracks.iter().all(|other| other.name != track.name) {
                        break;
                    }
                }
                let part = Part {
                    track,
                    lines: self.doc.verses.get(&i).cloned(),
                    manual: self.doc.manual_lyrics.contains(&i),
                    offsets: self
                        .doc
                        .score
                        .design
                        .beat_offsets
                        .iter()
                        .copied()
                        .filter(|o| o.track == i)
                        .map(|mut o| {
                            o.track = i + 1;
                            o
                        })
                        .collect(),
                    hidden: false,
                };
                Splice::edit(self, i + 1, Some(part), i + 1);
            }
            Action::Duplicate => self.status = "Only fretted or drum tracks can be copied".into(),
            Action::Delete => match self.doc.remove_target(i) {
                Err(e) => self.status = e.into(),
                Ok(focus) => {
                    let name = t.name.clone();
                    self.pause();
                    return Some(Dialog::DeleteTrack {
                        index: i,
                        focus,
                        name,
                    });
                }
            },
        }
        None
    }

    pub fn delete_track(&mut self, at: usize, focus: usize) {
        Splice::edit(self, at, None, focus);
    }
}
