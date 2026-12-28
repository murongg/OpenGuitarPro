//! The listening cursor and audio stream never replace an edit or transport selection.
use crate::{App, Msg, Studio, instruments};
use cecilia_audio::Sequence;
use cecilia_core::{Bar, Beat, MasterBar, Score, Track, Voice};
use std::{ops::Range, sync::Arc};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    Off,
    #[default]
    Note,
    Chord,
}

pub struct Sample {
    pub seq: Arc<Sequence>,
    pub start: f64,
    pub speed: f64,
}

pub fn isolated(track: &Track, beats: Vec<Beat>, tempo: u32, numerator: u8) -> Sequence {
    let mut bar = MasterBar::default();
    bar.time_signature.numerator = numerator;
    let part = Track {
        kind: track.kind,
        strings: track.strings.clone(),
        capo: track.capo,
        partial: track.partial,
        midi: track.midi,
        equalizer: track.equalizer,
        palm_intensity: track.palm_intensity,
        auto_brush: track.auto_brush,
        piano_mode: track.piano_mode,
        playing_style: track.playing_style.clone(),
        bars: vec![Bar {
            voices: vec![Voice { beats }],
            ..Default::default()
        }],
        ..Default::default()
    };
    Sequence::build(
        &Score {
            tempo,
            master_bars: vec![bar],
            tracks: vec![part],
            ..Default::default()
        },
        &Default::default(),
    )
}

impl App {
    pub fn display_time(&self) -> f64 {
        self.listening
            .as_ref()
            .map_or(self.position, |s| s.start + 1e-8)
    }

    pub fn end_listen(&mut self) -> bool {
        if self.listening.take().is_none() {
            return false;
        }
        self.follow();
        true
    }

    pub fn edit_sample(&self, moving_between_beats: bool) -> Option<Sequence> {
        if self.playing
            || self.monitor_mode == Mode::Off
            || (self.drums() && self.pending.is_some())
        {
            return None;
        }
        let n = self.selected?;
        let track = &self.doc.score.tracks[n.beat.track];
        if self.doc.sequence.perf.tracks[n.beat.track].muted {
            return None;
        }
        let beat = self.doc.beat(n);
        if beat.effects.dead_slapped && beat.effects.golpe.is_none() {
            return None;
        }
        // Horizontal navigation keeps the TAB string for entry even if the tune changes strings.
        let string = if moving_between_beats && beat.note_on_string(n.string).is_none() {
            beat.notes
                .iter()
                .filter(|q| !q.dead)
                .map(|q| q.string)
                .min()
                .unwrap_or(n.string)
        } else {
            n.string
        };
        // The isolated audition always begins at tick zero. Keep the original beat's accent.
        let boost = if track.auto_accentuation == 0 || beat.effects.grace.is_some() {
            0
        } else {
            let score = &self.doc.score;
            track.accentuation_at(
                &score.master_bars[n.beat.bar],
                score.played_ticks(n.beat.bar),
                self.doc.location(n.beat)?.tick,
            )
        };
        let notes = beat
            .notes
            .iter()
            .filter(|q| !q.dead && (self.monitor_mode == Mode::Chord || q.string == string))
            .map(|q| {
                let mut played =
                    cecilia_core::Note::new(q.string, crate::harmonics::sounding_fret(q));
                played.velocity = beat
                    .dynamic
                    .unwrap_or(q.velocity)
                    .saturating_add(boost)
                    .min(127);
                played.effects.palm_mute = q.effects.palm_mute;
                played.effects.bend.clone_from(&q.effects.bend);
                played.effects.left_hand_tap = q.effects.left_hand_tap;
                played
            })
            .collect::<Vec<_>>();
        if notes.is_empty() && beat.effects.golpe.is_none() {
            return None;
        }
        let mut beat = Beat {
            notes,
            dynamic: beat
                .effects
                .golpe
                .map(|_| beat.dynamic_velocity().saturating_add(boost).min(127)),
            effects: cecilia_core::BeatEffects {
                tremolo_bar: beat.effects.tremolo_bar.clone(),
                slap: beat.effects.slap,
                golpe: beat.effects.golpe,
                dead_slapped: beat.effects.dead_slapped,
                pick_stroke: beat.effects.pick_stroke,
                stroke: beat.effects.stroke,
                stroke_timing: beat.effects.stroke_timing,
                ..Default::default()
            },
            ..Default::default()
        };
        if let Some(timing) = &mut beat.effects.stroke_timing {
            // The preview has no preceding beat from which to borrow time.
            timing.start = 100;
        }
        Some(isolated(track, vec![beat], 120, 1))
    }

    fn beat_at(&self, time: f64) -> Option<Range<f64>> {
        let doc = &self.doc;
        let seq = &doc.sequence;
        let tick = seq.tick_at_time(time);
        let bar = seq.bars().get(
            seq.bars()
                .partition_point(|b| b.start <= tick)
                .checked_sub(1)?,
        )?;
        let from;
        let mut to = bar.ticks;
        if let Some(b) = doc.instrument_beat(time) {
            from = doc.performed(b, doc.location(b)?).tick;
            let mut after = b;
            after.beat += 1;
            to = doc
                .performed(after, doc.location(after)?)
                .tick
                .min(bar.ticks);
        } else {
            // The unwritten tail of an incomplete voice can still contain other tracks.
            let part = self.doc.score.tracks[doc.track].bars.get(bar.bar)?;
            from = part
                .voices
                .get(doc.active_voice)
                .map_or(0, |v| v.ticks().min(bar.ticks));
        }
        let at = |n| seq.time_at_tick(bar.start + u64::from(n));
        (from < to).then(|| at(from)..at(to))
    }

    pub fn listen(&mut self, direction: Option<bool>) {
        if self.playing {
            return;
        }
        let selection = self.selection_onsets();
        if self.playback_span().is_some() && selection.is_none() {
            self.status = "No beat to preview".into();
            return;
        }
        let (start, end) = selection.unwrap_or((0., self.doc.sequence.duration));
        // Time-to-tick conversion rounds down. Probe just inside the desired beat.
        let edge = 1e-8;
        let prior = self.listening.take().or_else(|| {
            if selection.is_some() {
                None
            } else {
                self.beat_at(self.position + edge)
            }
        });
        let target = match (direction, prior) {
            (Some(true), Some(r)) => r.end + edge,
            (Some(false), Some(r)) => r.start - edge,
            (None, Some(r)) => r.start + edge,
            (Some(false), None) => end - edge,
            _ => start + edge,
        };
        let time = if target >= end && self.looping {
            start + edge
        } else if target < start && self.looping {
            end - edge
        } else {
            target
        };
        if (start..end).contains(&time)
            && let Some(span) = self.beat_at(time)
        {
            self.listening = Some(span.start.max(start)..span.end.min(end));
        }
        if self.listening.is_none() {
            self.status = "End of preview range".into();
        }
        self.timeline.resume();
        self.follow();
    }

    pub fn step_sample(&self) -> Option<Sample> {
        let span = self.listening.as_ref()?;
        let start = self.doc.attack_time(span.start);
        let seq = self.doc.playback_slice(start, span.end);
        Some(Sample {
            seq,
            start,
            speed: f64::from(self.speed) / 100.,
        })
    }
}

impl Studio {
    pub fn previewing_tuning(&self) -> bool {
        self.tuning_monitor
            && self
                .monitor
                .as_ref()
                .is_some_and(|p| p.is_playing() && !p.disconnected())
    }

    pub fn stop_monitor(&mut self) {
        self.tuning_monitor = false;
        if let Some(p) = &self.monitor
            && p.is_playing()
        {
            p.pause();
        }
    }

    // Only the native event loop opens an output stream. Model updates can run headlessly.
    pub fn live_update(&mut self, msg: Msg) -> iced::Task<Msg> {
        match msg {
            Msg::Autosave => return self.autosave(),
            Msg::DraftsSaved(err) => {
                self.saving_drafts = false;
                if let Some(e) = err {
                    self.tabs[self.active].status = format!("Recovery save failed · {e}")
                }
                return iced::Task::none();
            }
            _ => {}
        }
        if matches!(msg, Msg::Zoom(_) | Msg::ZoomStep(_) | Msg::Magnify(..))
            && self.current().doc.view.uses_design()
            && self.dialog.is_none()
            && self.home.is_none()
        {
            let precise = matches!(msg, Msg::Magnify(..));
            let old = self.current().doc.zoom;
            let shown = self.current().doc.page_zoom();
            // Frame updates move the viewport. Revealing the caret would jump back to the selection.
            let _ = self.update(msg);
            let doc = &mut self.tabs[self.active].doc;
            if doc.zoom != old {
                if !self.preferences.smooth_zoom {
                    doc.motion = None;
                    return self
                        .current()
                        .scroll_zoom(shown, self.current().doc.page_zoom());
                }
                doc.motion = Some(crate::sheet::Zoom::new(shown, precise, doc.motion));
            }
            return iced::Task::none();
        }
        if matches!(
            msg,
            Msg::Tick | Msg::Resize | Msg::MixerScroll(_) | Msg::Magnify(..) | Msg::ZoomFrame(_)
        ) {
            return self.update(msg);
        }
        use instruments::Action::{Drum, Fret, Key};
        let active = self.dialog.is_none() && !self.current().playing;
        let tuning = active
            && self.home.is_none()
            && matches!(msg, Msg::PreviewTuning)
            && !self.previewing_tuning();
        let step = active && matches!(msg, Msg::Listen(_));
        let moving_between_beats = matches!(msg, Msg::Step(_));
        let edit = active
            && matches!(
                msg,
                Msg::Digit(_)
                    | Msg::BodyHit(crate::voices::BodyHit::Golpe(_))
                    | Msg::Pick(_)
                    | Msg::NumberPick(_)
                    | Msg::StaffPick(..)
                    | Msg::String(_)
                    | Msg::Step(_)
                    | Msg::Pitch(_)
                    | Msg::Instrument(Fret(..) | Key(_) | Drum(_))
            );
        self.stop_monitor();
        let task = self.update(msg);
        let a = &mut self.tabs[self.active];
        let track = &a.doc.score.tracks[a.doc.track];
        let result = if tuning
            && track.kind == cecilia_core::TrackKind::Fretted
            && !track.strings.is_empty()
        {
            let seq = crate::tuning::Editor::new(track).preview(track, None);
            self.tuning_monitor = true;
            a.audition(&mut self.monitor, seq)
        } else if step && let Some(sample) = a.step_sample() {
            a.play_sample(&mut self.monitor, sample, Some(a.track_gains()))
        } else if edit
            && a.status.is_empty()
            && let Some(seq) = a.edit_sample(moving_between_beats)
        {
            a.audition(&mut self.monitor, seq)
        } else {
            Ok(())
        };
        if let Err(error) = result {
            a.status = format!("Preview failed · {error}");
        }
        task
    }
}
