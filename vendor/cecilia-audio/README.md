# Cecilia audio 0.51.0

Source from the published crate at [c51535b](https://github.com/kjmcnamara1/cecilia/tree/c51535bc8936d771004bce5f7c520361b3ff7f5a/crates/cecilia-audio), used under the MIT license. Examples are omitted.

OpenGuitarPro shares the performance between selections and indexes voices by note. The built-in plucked-string synth follows per-string bend and vibrato envelopes, restores sustained pitches on seek and splits output at loop boundaries. The optional SoundFont synth does not apply these envelopes. These local API changes are paired with the vendored cecilia-core.

PluckSynth retains phase and decay across legato slides, hammer-ons and pull-offs. Shift slides rearticulate the destination. Slide pitch offsets combine with bends and vibrato in performance time. The optional SoundFont renderer still receives regular MIDI attacks.

The plucked synth mixes by track even on shared MIDI channels. It ramps gains over a render block and gives audible notes priority over muted notes at the 48-voice limit. The optional SoundFont path uses MIDI channel controls only.

PluckSynth scales sustained gain relative to the velocity at attack time. This follows hairpins across ties and on seek without applying the attack gain twice. SoundFont output receives the individual MIDI velocities only.
