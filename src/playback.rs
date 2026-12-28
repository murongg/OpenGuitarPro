use crate::{App, Player, Selection};
use cecilia_audio::Location;

impl App {
    pub fn current_tempo(&self) -> f64 {
        let seq = &self.doc.sequence;
        let mut tick = seq.tick_at_time(self.display_time());
        // A full-bar paste leaves the caret on the left side of the barline.
        if !self.playing
            && self.listening.is_none()
            && let Some(n) = self.selected
            && let Some(loc) = self.doc.location(n.beat)
            && loc.tick >= self.doc.score.played_ticks(loc.bar)
        {
            tick = tick.saturating_sub(1);
        }
        seq.bpm_at(tick)
    }

    fn track_gain(&self, i: usize) -> [f32; 2] {
        let reduction = if i == self.doc.track {
            -self.focus
        } else {
            self.focus
        };
        self.doc.sequence.perf.tracks[i].gains(1. - f32::from(reduction.max(0)) / 100.)
    }

    pub fn track_gains(&self) -> Vec<[f32; 2]> {
        (0..self.doc.sequence.perf.tracks.len())
            .map(|i| self.track_gain(i))
            .collect()
    }

    pub fn update_mix(&self, only: Option<usize>) {
        if self.playing
            && let Some(p) = &self.player
        {
            let range = match only {
                Some(i) => i..i + 1,
                None => 0..self.doc.sequence.perf.tracks.len(),
            };
            p.set_mix(self.master_mix());
            for i in range {
                p.set_track(i, self.track_gain(i));
            }
        }
    }

    pub fn audition(
        &self,
        player: &mut Option<Player>,
        seq: cecilia_audio::Sequence,
    ) -> Result<(), String> {
        self.play_sample(
            player,
            crate::preview::Sample {
                seq: std::sync::Arc::new(seq),
                start: 0.,
                speed: 1.,
            },
            None,
        )
    }

    pub fn play_sample(
        &self,
        player: &mut Option<Player>,
        sample: crate::preview::Sample,
        gains: Option<Vec<[f32; 2]>>,
    ) -> Result<(), String> {
        if player.as_ref().is_some_and(Player::disconnected) {
            *player = None;
        }
        if player.is_none() {
            *player = Some(Player::new(None).map_err(|e| e.to_string())?);
        }
        let p = player.as_ref().unwrap();
        if let Some(levels) = gains {
            p.load_mixed(sample.seq, levels);
        } else {
            p.load(sample.seq);
        }
        // A note audition is isolated from the backing track's solo button.
        p.set_mix(cecilia_audio::Mix {
            midi: 1.,
            ..self.master_mix()
        });
        p.set_speed(sample.speed);
        p.seek(sample.start);
        p.play(false);
        Ok(())
    }

    pub fn master_mix(&self) -> cecilia_audio::Mix {
        let b = &self.backing;
        let recorded = b.recording.is_some();
        let solo = recorded && b.solo;
        let others = self.doc.score.tracks.iter().any(|t| t.solo);
        cecilia_audio::Mix {
            midi: if solo && !others { 0. } else { 1. },
            audio: if !recorded || b.mute || (others && !solo) {
                0.
            } else {
                f32::from(b.volume) / 100. * (1. - f32::from(self.focus.max(0)) / 100.)
            },
            audio_pan: f32::from(b.pan) / 100.,
            master: f32::from(self.master) / 100.,
            metronome: f32::from(self.practice.volume) / 100.,
            balance: f32::from(self.master_pan) / 100.,
        }
    }

    pub fn audio_settings(&self) {
        if let Some(p) = &self.player {
            p.set_practice(self.practice_plan());
            p.set_metronome(self.practice.metronome);
            p.set_loop(self.looping.then(|| {
                self.selection_times()
                    .unwrap_or((0., self.doc.sequence.duration))
            }));
            p.set_mix(self.master_mix());
        }
    }

    pub fn playback_span(&self) -> Option<(Selection, Selection)> {
        self.detached_range
            .or_else(|| self.range_anchor.and_then(|_| self.selected_span()))
    }

    pub fn selection_ticks(&self) -> Option<(Location, Location)> {
        let (first, last) = self.playback_span()?;
        let start = self.doc.location(first.beat)?;
        let mut end = self.doc.location(last.beat)?;
        let beat = self.doc.beat(last);
        // A placeholder has zero length, but other parts still play to the bar line.
        end.tick = if beat.empty {
            self.doc.score.played_ticks(end.bar)
        } else {
            end.tick.saturating_add(beat.ticks())
        };
        Some((start, end))
    }

    pub fn selection_times(&self) -> Option<(f64, f64)> {
        self.selection_onsets()
            .map(|(start, end)| (self.doc.attack_time(start), end))
    }

    // A brush may start before its written beat. Navigation always uses the written boundary.
    pub fn selection_onsets(&self) -> Option<(f64, f64)> {
        let (from, to) = self.selection_ticks()?;
        let (first, last) = self.playback_span()?;
        let from = self.doc.performed(first.beat, from);
        let mut after = last.beat;
        after.beat += 1;
        let to = self.doc.performed(after, to);
        let seq = &self.doc.sequence;
        let mut bars = seq
            .bars()
            .iter()
            .skip_while(|b| !(from.bar..=to.bar).contains(&b.bar));
        let first = bars.next()?;
        let offset = if first.bar == from.bar { from.tick } else { 0 };
        let start = first.start + u64::from(offset.min(first.ticks));
        let mut end = start;
        // Follow written repeats only while the performance stays inside the selection.
        for bar in std::iter::once(first).chain(bars) {
            if !(from.bar..=to.bar).contains(&bar.bar)
                || (bar.start > first.start && bar.bar == from.bar && from.tick > 0)
            {
                break;
            }
            if bar.bar == to.bar && to.tick < bar.ticks {
                end = bar.start + u64::from(to.tick);
                break;
            }
            end = bar.start + u64::from(bar.ticks);
        }
        (end > start).then(|| (seq.time_at_tick(start), seq.time_at_tick(end)))
    }

    pub fn clear_selection(&mut self) {
        if self.selected.is_some() {
            self.cache.get_mut().clear();
        }
        self.simile_cursor = None;
        self.selected = None;
        let reload = self.range_anchor.is_some() || self.detached_range.is_some();
        self.range_anchor = None;
        self.detached_range = None;
        if reload && self.playing {
            self.load_audio();
        }
    }

    pub fn load_audio(&self) {
        if let Some(player) = &self.player {
            let end = self
                .selection_times()
                .map_or(self.doc.sequence.duration, |(_, end)| end);
            player.load_mixed(self.doc.live_until(end), self.track_gains());
            player.set_audio(
                self.backing
                    .recording
                    .as_ref()
                    .map(|r| r.at_rate(player.sample_rate)),
            );
            self.audio_settings();
        }
    }

    pub fn pause(&mut self) {
        if let Some(player) = &self.player {
            player.pause();
        }
        let was_playing = self.playing;
        if was_playing {
            self.cache.get_mut().clear();
        }
        self.playing = false;
        self.detached_range = None;
        if was_playing && self.range_anchor.is_some() {
            if let Some(t) = self.selected.and_then(|s| self.doc.time(s.beat)) {
                self.position = t;
            }
            self.follow();
        }
    }

    pub(crate) fn audio_lost(&mut self) {
        self.player = None;
        self.pause();
        self.status = "Audio disconnected. Reconnect and play again".into();
    }

    pub fn play(&mut self) {
        if self.player.as_ref().is_some_and(Player::disconnected) {
            self.player = None;
        }
        if self.doc.sequence.bars().is_empty() {
            self.status = "No playable bars. Check repeats and directions".into();
            return;
        }
        let range = self.selection_times();
        if self.range_anchor.is_some() && range.is_none() {
            self.status = "Selection cannot play. Check repeats and directions".into();
            return;
        }
        if self.player.is_none() {
            match Player::new(None) {
                Ok(player) => self.player = Some(player),
                Err(e) => {
                    self.status = e.to_string();
                    return;
                }
            }
        }
        if let Some((start, _)) = range {
            self.position = start;
        } else {
            if self.selected.is_some() {
                self.position = self.doc.attack_time(self.position);
            }
            self.selected = None;
            if self.position >= self.doc.sequence.duration - 0.01 {
                self.position = 0.;
            }
        }
        self.speed = self.practice.initial();
        self.load_audio();
        let player = self.player.as_ref().unwrap();
        player.set_speed(self.speed as f64 / 100.);
        player.seek(self.position);
        self.flash = None;
        player.play(self.practice.count > 0);
        self.simile_cursor = None;
        self.cache.get_mut().clear();
        self.timeline.resume();
        self.playing = true;
        self.follow();
    }

    pub fn tick(&mut self) {
        if self.player.as_ref().is_some_and(Player::disconnected) {
            self.audio_lost();
            return;
        }
        if self.playing
            && let Some(player) = &self.player
        {
            self.position = player.position();
            if player.is_playing() {
                self.update_beat();
            } else {
                self.pause();
            }
            self.follow();
        }
    }
}
