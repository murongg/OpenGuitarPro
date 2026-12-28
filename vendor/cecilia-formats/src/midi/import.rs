use super::*;

pub struct Part {
    pub name: String,
    pub channel: u8,
    pub program: u8,
    pub drums: bool,
    pub enabled: bool,
    pub options: Option<Options>,
    notes: Vec<RawNote>,
    source: usize,
}

pub struct Import {
    smf: Smf,
    pub parts: Vec<Part>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub grid: DurationValue,
    pub extend: bool,
    pub dotted: bool,
    pub triplets: bool,
    pub voices: bool,
    pub bends: bool,
    pub meter: bool,
    pub key: bool,
    pub tempo: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            grid: DurationValue::Sixteenth,
            extend: true,
            dotted: true,
            triplets: false,
            voices: false,
            bends: true,
            meter: true,
            key: true,
            tempo: true,
        }
    }
}

impl Options {
    fn snap(&self, tick: u64) -> u64 {
        let g = u64::from(self.grid.ticks());
        let snap = |unit| (tick + unit / 2) / unit * unit;
        let normal = snap(g);
        if self.triplets {
            let triplet = snap(g * 2 / 3);
            if triplet.abs_diff(tick) < normal.abs_diff(tick) {
                return triplet;
            }
        }
        normal
    }
}

pub fn read_midi(bytes: &[u8]) -> Result<Score> {
    Import::parse(bytes)?.score(
        &Options {
            grid: DurationValue::ThirtySecond,
            triplets: true,
            extend: false,
            ..Options::default()
        },
        None,
        None,
    )
}

impl Import {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut smf = parse(bytes)?;
        let mut parts = vec![];
        for (source, t) in smf.tracks.iter_mut().enumerate() {
            let mut channels = BTreeMap::<u8, Vec<RawNote>>::new();
            for note in std::mem::take(&mut t.notes) {
                channels.entry(note.channel).or_default().push(note);
            }
            // A format-1 guitar part can isolate bends on a second channel.
            if smf.format == 1 && t.pitch_wheel && channels.len() == 2 && !channels.contains_key(&9)
            {
                let first = *channels.first_key_value().unwrap().0;
                let last = *channels.last_key_value().unwrap().0;
                if t.programs[first as usize].is_some()
                    && t.programs[first as usize] == t.programs[last as usize]
                {
                    let (_, extra) = channels.pop_last().unwrap();
                    channels.get_mut(&first).unwrap().extend(extra);
                }
            }
            for (channel, notes) in channels {
                if parts.len() >= 128 {
                    return Err(err("too many MIDI parts"));
                }
                let name = if t.name.is_empty() {
                    format!("Track {}", parts.len() + 1)
                } else {
                    t.name.clone()
                };
                parts.push(Part {
                    name,
                    channel,
                    program: t.programs[channel as usize].unwrap_or(0),
                    drums: channel == 9,
                    enabled: true,
                    options: None,
                    source,
                    notes,
                });
            }
        }
        if parts.is_empty() {
            return Err(err("no MIDI notes"));
        }
        smf.time_signatures.sort_by_key(|s| s.0);
        smf.keys.sort_by_key(|s| s.0);
        smf.tempos.sort_by_key(|s| s.0);
        Ok(Self { smf, parts })
    }

    /// Preview and commit share quantization, fingering and the same conductor map.
    pub fn score(
        &self,
        opt: &Options,
        only: Option<usize>,
        target: Option<&Score>,
    ) -> Result<Score> {
        let smf = &self.smf;
        let scale = |t: u64| t * u64::from(TICKS_PER_QUARTER) / u64::from(smf.division);
        let mut score = Score {
            tempo: target.map_or(120, |s| s.tempo),
            ..Default::default()
        };
        score.meta.title = smf.title.clone().unwrap_or_default();
        let parts: Vec<_> = self
            .parts
            .iter()
            .enumerate()
            .filter(|(i, p)| only.map_or(p.enabled, |j| *i == j))
            .map(|(_, p)| p)
            .collect();
        if parts.is_empty() {
            return Err(err("no selected tracks"));
        }
        let mut end = scale(smf.end);
        let mut lines = vec![];
        for part in &parts {
            let opt = part.options.as_ref().unwrap_or(opt);
            let grid = u64::from(opt.grid.ticks());
            let mut notes = Vec::with_capacity(part.notes.len());
            for n in &part.notes {
                let start = opt.snap(scale(n.start));
                let stop = opt.snap(scale(n.end));
                let stop = if stop <= start { start + grid } else { stop };
                end = end.max(stop);
                notes.push(Timed {
                    start,
                    end: stop,
                    raw: n,
                    wheel: &smf.tracks[part.source].wheels[n.channel as usize],
                });
            }
            notes.sort_by_key(|n| (n.start, std::cmp::Reverse(n.end)));
            lines.push(notes);
        }
        let mut bar_starts = Vec::new();
        let mut tick = 0;
        while tick < end || target.is_some_and(|s| bar_starts.len() < s.master_bars.len()) {
            let i = bar_starts.len();
            if i >= 10000 || (i + 1) * (parts.len() + target.map_or(0, |s| s.tracks.len())) > 128000
            {
                return Err(err("too many measures or tracks"));
            }
            let mut bar = MasterBar::default();
            if let Some(s) = target {
                if let Some(m) = s.master_bars.get(i).or_else(|| s.master_bars.last()) {
                    bar.time_signature = m.time_signature;
                    bar.key_signature = m.key_signature;
                }
            } else {
                if opt.meter
                    && let Some(j) = smf
                        .time_signatures
                        .partition_point(|(t, _)| scale(*t) <= tick)
                        .checked_sub(1)
                {
                    bar.time_signature = smf.time_signatures[j].1;
                }
                if opt.key
                    && let Some(j) = smf
                        .keys
                        .partition_point(|(t, _)| scale(*t) <= tick)
                        .checked_sub(1)
                {
                    bar.key_signature = smf.keys[j].1;
                }
            }
            bar_starts.push(tick);
            tick += u64::from(bar.ticks());
            score.master_bars.push(bar);
        }
        if opt.tempo && target.is_none() {
            for &(time, bpm) in &smf.tempos {
                let at = scale(time);
                if at >= tick {
                    continue;
                }
                let bar = bar_starts.partition_point(|&s| s <= at) - 1;
                let offset = (at - bar_starts[bar]) as u32;
                if at == 0 {
                    score.tempo = bpm.round().max(1.) as u32;
                    continue;
                }
                let changes = &mut score.master_bars[bar].tempo_changes;
                if changes.last().is_some_and(|p| p.tick == offset) {
                    changes.pop();
                }
                changes.push(TempoChange { tick: offset, bpm });
            }
        }
        let mut budget = 500_000usize;
        for (part, notes) in parts.into_iter().zip(lines) {
            let opt = part.options.as_ref().unwrap_or(opt);
            let program = part.program;
            let kind = if part.drums {
                TrackKind::Drums
            } else if (24..=39).contains(&program) {
                TrackKind::Fretted
            } else {
                TrackKind::Pitched
            };
            let lowest = notes.iter().map(|n| n.raw.key).min().unwrap_or(40);
            let strings = match kind {
                TrackKind::Fretted if program >= 32 => [43, 38, 33, 28]
                    .map(|v: u8| v - 28u8.saturating_sub(lowest))
                    .to_vec(),
                TrackKind::Fretted => cecilia_convert::tuning_for_range(lowest),
                TrackKind::Drums => vec![0; 6],
                _ => vec![],
            };
            let channel = if part.drums {
                9
            } else if part.channel == 9 {
                0
            } else {
                part.channel
            };
            let mut track = Track {
                name: part.name.clone(),
                kind,
                strings,
                fret_count: 24,
                midi: MidiSettings {
                    program,
                    channel,
                    effect_channel: channel,
                    ..Default::default()
                },
                ..Default::default()
            };
            // Notes sharing a start and end form a chord. Independent sustains need
            // their own voice, including when the next attack is in a later measure.
            let mut voices: Vec<Vec<Timed>> = vec![vec![]];
            for n in notes {
                let index = if opt.voices && !part.drums {
                    voices
                        .iter()
                        .position(|v| {
                            v.last().is_none_or(|p| {
                                p.end <= n.start || (p.start, p.end) == (n.start, n.end)
                            })
                        })
                        .unwrap_or(voices.len())
                } else {
                    0
                };
                if index == 4 {
                    return Err(err("more than four simultaneous voices"));
                }
                if index == voices.len() {
                    voices.push(vec![]);
                }
                voices[index].push(n);
            }
            let single_voice = voices.len() == 1;
            for notes in voices {
                let bars = build_bars(
                    &score,
                    &bar_starts,
                    &notes,
                    &track,
                    opt,
                    single_voice,
                    &mut budget,
                )?;
                if track.bars.is_empty() {
                    track.bars = bars;
                } else {
                    for (b, v) in track.bars.iter_mut().zip(bars) {
                        b.voices.extend(v.voices);
                    }
                }
            }
            score.tracks.push(track);
        }
        score.normalize_dynamics();
        Ok(score)
    }
}

#[derive(Clone, Copy)]
struct Timed<'a> {
    start: u64,
    end: u64,
    raw: &'a RawNote,
    wheel: &'a wheel::Wheel,
}

fn build_bars(
    score: &Score,
    bar_starts: &[u64],
    notes: &[Timed],
    track: &Track,
    opt: &Options,
    single_voice: bool,
    budget: &mut usize,
) -> Result<Vec<Bar>> {
    let mut onsets: BTreeMap<u64, Vec<Timed>> = BTreeMap::new();
    for &n in notes {
        let chord = onsets.entry(n.start).or_default();
        // The same pitch struck twice at once (e.g. in two voices) is one note.
        match chord.iter_mut().find(|c| c.raw.key == n.raw.key) {
            Some(c) if c.end < n.end => *c = n,
            Some(_) => {}
            None => chord.push(n),
        }
    }
    let mut bars = vec![
        Bar {
            voices: vec![Voice::default()],
            ..Default::default()
        };
        bar_starts.len()
    ];
    let end = bar_starts.last().unwrap() + u64::from(score.master_bars.last().unwrap().ticks());
    let mut position = 0;
    let mut span = |mut start: u64, stop: u64, chord: &[Timed]| -> Result<()> {
        if chord.len() > 64 {
            return Err(err("too many simultaneous notes"));
        }
        let notes = if chord.is_empty() {
            vec![]
        } else {
            make_notes(track, chord, &mut position)
        };
        if notes.len() != chord.len() {
            return Err(err("notes outside playable range"));
        }
        let mut tie = false;
        while start < stop {
            let i = bar_starts.partition_point(|&t| t <= start) - 1;
            let limit = stop.min(bar_starts.get(i + 1).copied().unwrap_or(end));
            let durations = split_duration((limit - start) as u32, opt.dotted, opt.triplets);
            for duration in durations {
                *budget = budget
                    .checked_sub(1 + notes.len())
                    .ok_or_else(|| err("score too large"))?;
                let mut beat = Beat {
                    duration,
                    notes: notes.clone(),
                    ..Default::default()
                };
                if tie {
                    if track.is_percussion() {
                        beat.notes.clear();
                    } else {
                        for n in &mut beat.notes {
                            n.tie = true;
                        }
                    }
                }
                if opt.bends && track.kind == TrackKind::Fretted && !chord.is_empty() {
                    let mut common = None;
                    let mut shared = true;
                    for (j, (note, n)) in beat.notes.iter_mut().zip(chord).enumerate() {
                        let from = start - n.start;
                        let curve = n.wheel.curve(
                            n.raw,
                            from,
                            from + u64::from(duration.ticks()),
                            n.end - n.start,
                        );
                        if j == 0 {
                            common = curve.clone();
                        } else {
                            shared &= common == curve;
                        }
                        if let Some(c) = curve
                            && c.points.iter().all(|p| p.value >= 0)
                        {
                            note.effects.bend = Some(c);
                        }
                    }
                    // A dip can move the bridge only when all sounding strings agree.
                    if shared
                        && single_voice
                        && let Some(c) = common
                        && c.points.iter().any(|p| p.value < 0)
                    {
                        beat.effects.tremolo_bar = Some(c);
                    }
                }
                bars[i].voices[0].beats.push(beat);
                start += u64::from(duration.ticks());
                tie = true;
            }
            if start != limit {
                return Err(err("unrepresentable rhythm"));
            }
        }
        Ok(())
    };
    let mut t = 0;
    let mut chords = onsets.into_iter().peekable();
    while let Some((onset, chord)) = chords.next() {
        span(t, onset, &[])?;
        let next = chords.peek().map_or(end, |x| x.0);
        let mut stop = chord.iter().map(|c| c.end).max().unwrap().min(next);
        if opt.extend && next - stop <= u64::from(opt.grid.ticks()) {
            stop = next;
        }
        span(onset, stop, &chord)?;
        t = stop;
    }
    span(t, end, &[])?;
    Ok(bars)
}

fn make_notes(track: &Track, chord: &[Timed], position: &mut i32) -> Vec<Note> {
    match track.kind {
        TrackKind::Fretted => {
            let pitches: Vec<u8> = chord.iter().map(|c| c.raw.key).collect();
            cecilia_convert::fret_chord(&pitches, &track.strings, 0, position)
                .into_iter()
                .zip(chord)
                .filter_map(|(p, c)| {
                    p.map(|(s, f)| Note {
                        velocity: c.raw.velocity,
                        ..Note::new(s, f)
                    })
                })
                .collect()
        }
        TrackKind::Drums => chord
            .iter()
            .map(|c| Note {
                velocity: c.raw.velocity,
                ..Note::new(crate::gpif::drum_row(c.raw.key), c.raw.key)
            })
            .collect(),
        _ => chord
            .iter()
            .map(|c| Note {
                velocity: c.raw.velocity,
                ..Note::new(0, c.raw.key)
            })
            .collect(),
    }
}
