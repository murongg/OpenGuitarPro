use crate::{App, Change, Document};
use cecilia_core::{LyricLine, Track, lyrics};
use iced::widget::text_editor;
use std::collections::BTreeMap;

// GP6+ keeps the original text on each track, including unplaced words and comments.
pub type Verses = BTreeMap<usize, Vec<LyricLine>>;

fn placement(track: &Track, lines: &[LyricLine]) -> Vec<Vec<String>> {
    let mut words: Vec<_> = lines
        .iter()
        .map(|line| (line.start_bar, lyrics::syllables(&line.text).into_iter()))
        .collect();
    let mut placed = Vec::new();
    for (index, bar) in track.bars.iter().enumerate() {
        let Some(voice) = bar.voices.first() else {
            continue;
        };
        for beat in &voice.beats {
            let mut row = Vec::new();
            if lyrics::sings(beat) {
                for (verse, (start, syllables)) in words.iter_mut().enumerate() {
                    if *start as usize <= index
                        && let Some(syl) = syllables.next()
                        && !syl.is_empty()
                    {
                        row.resize(verse, String::new());
                        row.push(syl);
                    }
                }
            }
            placed.push(row);
        }
    }
    placed
}

fn swap_placement(track: &mut Track, placed: &mut [Vec<String>]) {
    let beats = track
        .bars
        .iter_mut()
        .flat_map(|bar| bar.voices.first_mut())
        .flat_map(|v| &mut v.beats);
    for (beat, words) in beats.zip(placed) {
        std::mem::swap(&mut beat.lyrics, words);
    }
}

pub fn distribute(track: &mut Track, lines: &[LyricLine]) {
    swap_placement(track, &mut placement(track, lines));
}

pub fn manual(track: &Track, lines: &[LyricLine]) -> bool {
    let expected = placement(track, lines);
    track
        .bars
        .iter()
        .flat_map(|bar| bar.voices.first())
        .flat_map(|v| &v.beats)
        .zip(expected)
        .any(|(beat, words)| beat.lyrics != words)
}

// A GP file can carry hand-placed syllables that differ from its raw lyric lines.
// The history is linear, so the same beats exist again when this edit is undone.
pub struct LyricEdit {
    track: usize,
    lines: Option<Vec<LyricLine>>,
    placed: Vec<Vec<String>>,
    manual: bool,
}

impl LyricEdit {
    pub fn exchange(&mut self, doc: &mut Document) {
        swap_placement(&mut doc.score.tracks[self.track], &mut self.placed);
        let old = doc.manual_lyrics.remove(&self.track);
        if self.manual {
            doc.manual_lyrics.insert(self.track);
        }
        self.manual = old;
        self.lines = match self.lines.take() {
            Some(lines) => doc.verses.insert(self.track, lines),
            None => doc.verses.remove(&self.track),
        };
    }
}

struct Snapshot {
    row: usize,
    line: LyricLine,
    cursor: text_editor::Cursor,
}

pub struct Editor {
    history: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    pub lines: Vec<LyricLine>,
    pub row: usize,
    pub bars: u32,
    pub show: bool,
    pub content: text_editor::Content,
}

impl Editor {
    pub fn open(doc: &Document) -> Self {
        let mut lines = doc.verses.get(&doc.track).cloned().unwrap_or_default();
        lines.resize(lines.len().max(5), LyricLine::default());
        Self {
            history: vec![],
            redo: vec![],
            row: 0,
            bars: doc.score.master_bars.len() as u32,
            show: doc.show_lyrics,
            content: text_editor::Content::with_text(&lines[0].text),
            lines,
        }
    }
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            row: self.row,
            line: LyricLine {
                start_bar: self.lines[self.row].start_bar,
                text: self.content.text(),
            },
            cursor: self.content.cursor(),
        }
    }

    pub fn remember(&mut self) {
        // Bound memory while typing without mixing draft edits into the score history.
        if self.history.len() == 80 {
            self.history.remove(0);
        }
        self.history.push(self.snapshot());
        self.redo.clear();
    }

    pub fn can_restore(&self, redo: bool) -> bool {
        !(if redo { &self.redo } else { &self.history }).is_empty()
    }

    pub fn restore(&mut self, redo: bool) {
        let Some(snapshot) = (if redo {
            self.redo.pop()
        } else {
            self.history.pop()
        }) else {
            return;
        };
        self.select(snapshot.row);
        let current = self.snapshot();
        if redo {
            self.history.push(current)
        } else {
            self.redo.push(current)
        }
        self.content = text_editor::Content::with_text(&snapshot.line.text);
        self.content.move_to(snapshot.cursor);
        self.lines[self.row] = snapshot.line;
    }

    pub fn select(&mut self, row: usize) {
        if row == self.row {
            return;
        }
        self.lines[self.row].text = self.content.text();
        self.row = row;
        self.content = text_editor::Content::with_text(&self.lines[row].text);
    }
    pub fn commit(&mut self, app: &mut App) {
        self.lines[self.row].text = self.content.text();
        let track = app.doc.track;
        let show_changed = self.show != app.doc.show_lyrics;
        app.doc.show_lyrics = self.show;
        let lines = std::mem::take(&mut self.lines);
        let next = lines.iter().any(|l| !l.text.is_empty()).then_some(lines);
        if app.doc.verses.get(&track) != next.as_ref() {
            app.edit(Change::Lyrics(LyricEdit {
                track,
                placed: placement(
                    &app.doc.score.tracks[track],
                    next.as_deref().unwrap_or_default(),
                ),
                lines: next,
                manual: false,
            }));
        } else if show_changed {
            app.reflow();
        }
    }
}
