//! Peaking filters and low/high shelves for the built-in, mono-per-voice synth.
use cecilia_core::Equalizer;

#[derive(Default)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    fn new(db: f32, hz: f32, q: f32, shelf: f32, rate: f32) -> Self {
        let amp = 10f32.powf(db / 40.);
        let (sin, cos) = (std::f32::consts::TAU * (hz / rate).min(0.45)).sin_cos();
        // RBJ audio EQ cookbook, shelf slope 1. Pre-normalize once per change.
        let [b0, b1, b2, a0, a1, a2] = if shelf == 0. {
            let alpha = sin / (2. * q);
            [
                1. + alpha * amp,
                -2. * cos,
                1. - alpha * amp,
                1. + alpha / amp,
                -2. * cos,
                1. - alpha / amp,
            ]
        } else {
            let p = amp + 1.;
            let m = amp - 1.;
            let beta = (2. * amp).sqrt() * sin;
            let u = p + shelf * m * cos;
            let v = p - shelf * m * cos;
            [
                amp * (u + beta),
                -2. * amp * (shelf * m + p * cos),
                amp * (u - beta),
                v + beta,
                2. * (shelf * m - p * cos),
                v - beta,
            ]
        };
        Self {
            b: [b0 / a0, b1 / a0, b2 / a0],
            a: [a1 / a0, a2 / a0],
            z: [0.; 2],
        }
    }
    fn sample(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

#[derive(Default)]
struct Bank {
    filters: [Biquad; 5],
    len: usize,
}
impl Bank {
    fn new(eq: Equalizer, rate: f32) -> Self {
        let mut bank = Self::default();
        if eq.enabled {
            for (i, hz, q, shelf) in [
                (0, 120., 1., -1.),
                (1, eq.value(2), 1., 0.),
                (4, eq.value(5), eq.value(3), 0.),
                (6, eq.value(7), 1., 0.),
                (8, 6000., 1., 1.),
            ] {
                if eq.knobs[i] != 0 {
                    bank.filters[bank.len] = Biquad::new(eq.value(i), hz, q, shelf, rate);
                    bank.len += 1;
                }
            }
        }
        bank
    }
    fn sample(&mut self, mut x: f32) -> f32 {
        for f in &mut self.filters[..self.len] {
            x = f.sample(x);
        }
        x
    }
}

// Crossfade complete filter banks instead of interpolating poles on a held note.
const FADE: u16 = 128;
#[derive(Default)]
pub(crate) struct Filter {
    settings: Option<Equalizer>,
    current: Bank,
    prior: Bank,
    remaining: u16,
}
impl Filter {
    pub fn set(&mut self, eq: Equalizer, rate: f32) {
        if self.settings == Some(eq) || self.remaining != 0 {
            return;
        }
        self.prior = std::mem::replace(&mut self.current, Bank::new(eq, rate));
        if self.settings.replace(eq).is_some() {
            self.remaining = FADE;
        }
    }
    pub fn sample(&mut self, x: f32) -> f32 {
        let y = self.current.sample(x);
        if self.remaining == 0 {
            return y;
        }
        let old = self.prior.sample(x);
        self.remaining -= 1;
        y + (old - y) * (self.remaining as f32 / FADE as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_bands_boost_and_cut_their_own_range() {
        for rate in [44100., 48000., 96000.] {
            for (index, hz) in [(0, 30.), (1, 250.), (4, 1000.), (6, 4000.), (8, 16000.)] {
                for gain in [-500, 500] {
                    let mut filter = Filter::default();
                    let mut settings = Equalizer {
                        enabled: true,
                        ..Default::default()
                    };
                    settings.knobs[index] = gain;
                    filter.set(settings, rate);
                    let mut power = [0.; 2];
                    for i in 0..24000 {
                        let x = (std::f32::consts::TAU * hz * i as f32 / rate).sin();
                        let y = filter.sample(x);
                        if i >= 12000 {
                            power[0] += x * x;
                            power[1] += y * y;
                        }
                    }
                    let db = 10. * (power[1] / power[0]).log10();
                    assert!(
                        (db - settings.value(index)).abs() < 0.8,
                        "{rate} {hz} {gain} {db}"
                    );
                }
            }
        }
    }
    #[test]
    fn bypass_flat_and_extreme_settings_stay_finite() {
        for rate in [8000., 22050., 44100., 192000.] {
            let mut f = Filter::default();
            for gain in [1000, -1000, 0] {
                f.set(
                    Equalizer {
                        enabled: true,
                        knobs: [gain; 9],
                    },
                    rate,
                );
                for i in 0..16000 {
                    let x = if i % 137 == 0 { 0.5 } else { 0. };
                    let y = f.sample(x);
                    assert!(y.is_finite());
                    if gain == 0 && i > 512 {
                        assert_eq!(x, y);
                    }
                }
            }
        }
    }
}
