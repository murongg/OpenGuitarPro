use crate::{App, Msg, Selection};
use std::ops::Range;

#[derive(Default)]
pub struct View {
    // Keep fractional trackpad motion until it adds up to a whole bar.
    offset: Option<f32>,
    height: Option<f32>,
}

#[derive(Debug, Clone, Copy)]
pub enum Origin {
    Bar(usize),
    Start(Selection),
    End(Selection),
}

#[derive(Debug, Clone, Copy)]
pub enum Action {
    Pan {
        start: usize,
        capacity: usize,
        by: f32,
    },
    Scroll(usize),
    Locate {
        track: Option<usize>,
        bar: usize,
        start: usize,
    },
    Resume,
    Height(Option<f32>),
    Select {
        start: usize,
        track: usize,
        from: Origin,
        to: usize,
    },
}

impl View {
    pub fn resume(&mut self) {
        self.offset = None;
    }
    pub fn manual(&self) -> bool {
        self.offset.is_some()
    }
}

impl App {
    pub fn timeline_range(&self, capacity: usize) -> Range<usize> {
        let count = self.doc.score.master_bars.len();
        let visible = capacity.max(1).min(count);
        let start = self
            .timeline
            .offset
            .map_or_else(|| self.bar() / visible * visible, |x| x.round() as usize)
            .min(count - visible);
        start..start + visible
    }

    pub fn tracks_height(&self, h: f32) -> f32 {
        // Keep the score reachable with both instruments open and the mixer fully expanded.
        let available = (h
            - self.instrument_height(h)
            - self.backing.height(self.panels[1])
            - 79.
            - 48.
            - 140.)
            .max(25.);
        self.timeline
            .height
            .unwrap_or(h * 0.22 - 48.)
            .clamp(25., (h * 0.6 - 48.).max(25.))
            .min(self.doc.score.tracks.len() as f32 * 25.)
            .min(available)
    }

    pub fn timeline_action(&mut self, action: Action) {
        let count = self.doc.score.master_bars.len();
        match action {
            Action::Pan {
                start,
                capacity,
                by,
            } => {
                let limit = count.saturating_sub(capacity) as f32;
                let offset = self.timeline.offset.unwrap_or(start as f32).min(limit);
                self.timeline.offset = Some((offset + by).clamp(0., limit));
            }
            Action::Scroll(start) => self.timeline.offset = Some(start.min(count - 1) as f32),
            Action::Locate { track, bar, start } => {
                if bar < count && track.is_none_or(|i| i < self.doc.score.tracks.len()) {
                    let _ = self.update(track.map_or(Msg::Bar(bar), |i| Msg::Cell(i, bar)));
                    // Keep adjacent bars under the pointer for subsequent clicks.
                    if !self.playing {
                        self.timeline.offset = Some(start as f32);
                    }
                }
            }
            Action::Resume => {
                self.timeline.resume();
                self.follow();
            }
            Action::Height(height) => self.timeline.height = height,
            Action::Select {
                start,
                track,
                from,
                to,
            } => {
                if to >= count || track >= self.doc.score.tracks.len() {
                    return;
                }
                if track != self.doc.track {
                    let _ = self.update(Msg::Track(track));
                    if self.doc.track != track {
                        return;
                    }
                }
                match from {
                    Origin::Bar(i) => {
                        let _ = self.update(Msg::SelectBars(i, to));
                    }
                    Origin::Start(anchor) => self.select_to_bar(anchor, to, to >= anchor.beat.bar),
                    Origin::End(anchor) => self.select_to_bar(anchor, to, to > anchor.beat.bar),
                }
                self.timeline.offset = Some(start as f32);
            }
        }
    }
}
