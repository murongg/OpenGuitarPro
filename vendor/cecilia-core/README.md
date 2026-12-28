# Cecilia core 0.51.0

Source from the published crate at [c51535b](https://github.com/kjmcnamara1/cecilia/tree/c51535bc8936d771004bce5f7c520361b3ff7f5a/crates/cecilia-core), used under the MIT license.

OpenGuitarPro keeps exact GPIF brush and arpeggio timing in BeatEffects (score.rs) and schedules attacks by string in performance.rs. Drop this patch once upstream carries both values through beat edits and playback.

Grace notes remain separate beats with zero written duration in score.rs. Playback and engraving copies can assign temporary tick lengths. Automatic lyric placement skips grace beats in lyrics.rs.

In performance.rs, trills and tremolo picking split each attack into timed events after stroke offsets and tie merging. Their original beat onset stays available for selection playback.

OpenGuitarPro stores vibrato width per note and beat. Performance keeps pitch envelopes in performed ticks and references them by index across tied notes and repeated attacks.

Performance records the entry and exit glides of each fretted note before merging ties. Linked notes keep separate MIDI events and share a slur identifier so the plucked synth can reuse the sounding string.

PerfTrack computes stereo gains from the written MIDI volume, pan and mute state plus the temporary practice focus level. Pan 64 is the exact center.

Track::available_frets counts playable frets above the capo, assuming 24 physical frets when the neck length is unspecified. Editing and slide playback use this same limit.

Performance stores adjacent hairpins as one dynamic curve per passage and voice. Each attack samples the curve at its performed tick, then applies the accent. Track::previous_velocity skips rests for both editing and engraving.

Ottava::written_offset gives the notation shift in semitones without modifying sounding pitches.

Staff::Jianpu represents numbered notation and carries rhythm alongside a tablature staff. KeySignature::major_name provides the reference key for its movable scale degrees.

Beat.show_timer keeps the timer attached to a beat through score edits. OpenGuitarPro calculates its elapsed time from the first playback occurrence.

MasterBar::joins_beam defines primary beam grouping for the editor and renderer. Beat.invert_stem reverses the automatic stem direction independently of fixed stem choices.

Playback expands nested repeats and alternate endings before following Segno, Coda, Fine and Da Capo. Backward jumps restore the tempo in effect at the destination.

The editor uses the same longest-voice timing as playback to validate tempo events in pickups and free-time bars before recording an edit.

Chord.fingers stores only explicit left-hand finger assignments. It uses the same treble-first indices as Chord.frets. Chord.barre_strings excludes higher stops so they can keep their own fingers.

ChordDisplay defaults to showing all chord components so existing documents retain their appearance.

Chord.omitted records deliberate chord tone omissions separately from the fingering. Zero keeps automatic voicing and manually named diagrams compatible with earlier saves.
