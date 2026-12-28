//! Practice settings are per tab. Only the playback copy can have a fixed tempo.
use crate::{App, Instant};
use cecilia_audio::{CountIn, Practice, Trainer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Original,
    Relative,
    Fixed,
    Progressive,
}

impl Mode {
    pub fn supported(self, score: &cecilia_core::Score) -> bool {
        self != Self::Fixed || score.audio.is_none()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub mode: Mode,
    pub relative: u16,
    pub bpm: u16,
    pub start: u16,
    pub end: u16,
    pub step: u16,
    pub repetitions: u16,
    pub metronome: bool,
    pub visual: bool,
    pub volume: u8,
    pub count: u8,
    pub between: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Original,
            relative: 75,
            bpm: 120,
            start: 60,
            end: 100,
            step: 5,
            repetitions: 1,
            metronome: false,
            visual: false,
            volume: 70,
            count: 0,
            between: false,
        }
    }
}

impl Settings {
    pub fn initial(self) -> u16 {
        match self.mode {
            Mode::Original | Mode::Fixed => 100,
            Mode::Relative => self.relative,
            Mode::Progressive => self.start,
        }
    }

    fn validate(self) -> Result<(), &'static str> {
        let rate = 10..=300;
        match self.mode {
            Mode::Relative if !rate.contains(&self.relative) => {
                Err("Relative speed must be 10–300%")
            }
            Mode::Fixed if !rate.contains(&self.bpm) => Err("Fixed tempo must be 10–300 BPM"),
            Mode::Progressive
                if !rate.contains(&self.start)
                    || !rate.contains(&self.end)
                    || self.start >= self.end =>
            {
                Err("Start below the target, both 10–300%")
            }
            Mode::Progressive
                if !(1..=99).contains(&self.repetitions) || !(1..=290).contains(&self.step) =>
            {
                Err("Increase 1–290 points every 1–99 loops")
            }
            _ if self.count > 4 || self.volume > 100 => {
                Err("Count-in up to 4 bars, volume up to 100%")
            }
            _ => Ok(()),
        }
    }
}

impl App {
    pub fn apply_practice(&mut self, mut settings: Settings) -> Result<(), &'static str> {
        settings.validate()?;
        let fixed = (settings.mode == Mode::Fixed).then_some(settings.bpm);
        if !settings.mode.supported(&self.doc.score) {
            return Err("Fixed speed unavailable with synced audio");
        }
        let rebuild = self.doc.fixed_bpm != fixed;
        if rebuild {
            // Preserve the performed tick, including the occurrence of a repeated bar.
            let tick = self.doc.sequence.tick_at_time(self.position);
            self.doc.fixed_bpm = fixed;
            self.doc.rebuild();
            self.position = self.doc.sequence.time_at_tick(tick);
            self.cache.get_mut().clear();
            self.follow();
        }
        let old = self.practice;
        // A partially typed value on another tab must not replace a working shortcut.
        if settings.mode != Mode::Relative {
            settings.relative = old.relative;
        }
        if settings.mode != Mode::Fixed {
            settings.bpm = old.bpm;
        }
        if settings.mode != Mode::Progressive {
            settings.start = old.start;
            settings.end = old.end;
            settings.step = old.step;
            settings.repetitions = old.repetitions;
        }
        if settings.count > 0 {
            self.last_count = settings.count;
        }
        self.practice = settings;
        let restart = old.mode != settings.mode
            || old.initial() != settings.initial()
            || old.end != settings.end;
        if !self.playing || restart {
            self.speed = settings.initial();
        }
        if self.playing
            && let Some(p) = &self.player
        {
            if restart {
                p.set_speed(self.speed as f64 / 100.);
            }
            if rebuild {
                self.load_audio();
                p.seek(self.position);
            } else {
                self.audio_settings();
            }
        }
        Ok(())
    }

    pub fn adjust_speed(&mut self, plus: bool) {
        let step = |v: u16| {
            if plus {
                (v + 5).min(300)
            } else {
                v.saturating_sub(5).max(10)
            }
        };
        if self.practice.mode == Mode::Fixed {
            let _ = self.apply_practice(Settings {
                bpm: step(self.practice.bpm),
                ..self.practice
            });
        } else {
            self.relative_speed(step(self.speed));
        }
    }

    pub fn relative_speed(&mut self, percent: u16) {
        let settings = if percent == 100 {
            Settings {
                mode: Mode::Original,
                ..self.practice
            }
        } else {
            Settings {
                mode: Mode::Relative,
                relative: percent.clamp(10, 300),
                ..self.practice
            }
        };
        let _ = self.apply_practice(settings);
    }

    fn count_at(&self, time: f64) -> Option<CountIn> {
        if self.practice.count == 0 {
            return None;
        }
        let seq = &self.doc.sequence;
        let loc = seq.location_at(time)?;
        let ts = self.doc.score.master_bars[loc.bar].time_signature;
        let tick = seq.tick_at_time(time);
        let bpm = seq.bpm_at(tick);
        Some(CountIn {
            beats_per_bar: ts.numerator.max(1),
            bars: self.practice.count,
            beat_seconds: 240. / (bpm * f64::from(ts.denominator.max(1))),
        })
    }

    pub fn practice_plan(&self) -> Practice {
        let opt = self.practice;
        let range = self.selection_times();
        Practice {
            trainer: (opt.mode == Mode::Progressive).then_some(Trainer {
                step: f64::from(opt.step) / 100.,
                target: f64::from(opt.end) / 100.,
            }),
            repetitions: opt.repetitions,
            count_in: self.count_at(range.map_or(self.position, |r| r.0)),
            loop_count: if opt.between {
                self.count_at(range.map_or(0., |r| r.0))
            } else {
                None
            },
        }
    }

    pub fn count_remaining(&self) -> u16 {
        if self.playing {
            self.player.as_ref().map_or(0, |p| p.remaining_beats())
        } else {
            0
        }
    }

    pub fn beat_light(&self) -> Option<bool> {
        let (pulse, at) = self.flash?;
        (self.playing
            && self.practice.visual
            && (self.practice.metronome || self.count_remaining() > 0)
            && pulse > 0
            && at.elapsed().as_millis() < 95)
            .then_some(pulse & 1 == 1)
    }

    pub fn update_beat(&mut self) {
        if let Some(player) = &self.player {
            if self.practice.mode == Mode::Progressive {
                self.speed = (player.speed() * 100.).round() as u16;
            }
            let pulse = player.pulse();
            if self.flash.is_none_or(|(last, _)| last != pulse) {
                self.flash = Some((pulse, Instant::now()));
            }
        }
    }
}
