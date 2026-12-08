//! Repère les coups de grosse caisse dans le son réellement joué : énergie de la bande 20–150 Hz,
//! comparée à sa moyenne de la dernière seconde.

use std::collections::VecDeque;
use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

// ── Réglages ────────────────────────────────────────────────────────────

/// Taille de l'analyse et avance entre deux analyses, en échantillons.
const WINDOW: usize = 2048;
const HOP: usize = 512;
/// Bande des kicks, en hertz.
pub const BAND_LOW: f32 = 20.0;
pub const BAND_HIGH: f32 = 150.0;
/// Un kick dépasse la moyenne d'au moins ce facteur.
pub const THRESHOLD: f32 = 1.5;
/// Durée de la moyenne, en secondes.
pub const MEMORY: f32 = 1.0;
/// Écart minimal entre deux kicks, en secondes.
const REFRACTORY: f32 = 0.2;
/// En dessous (amplitude moyenne dans la bande), c'est du silence.
const FLOOR: f32 = 0.01;

pub struct KickDetector {
    fft: Arc<dyn Fft<f32>>,
    rate: f32,
    samples: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    history: VecDeque<f32>,
    previous: f32,
    since: f32,
}

impl KickDetector {
    /// `sample_rate` : échantillons par seconde du son fourni (mono).
    pub fn new(sample_rate: u32) -> KickDetector {
        KickDetector {
            fft: FftPlanner::new().plan_fft_forward(WINDOW),
            rate: sample_rate.max(8_000) as f32,
            samples: Vec::with_capacity(WINDOW * 2),
            spectrum: vec![Complex::new(0.0, 0.0); WINDOW],
            history: VecDeque::new(),
            previous: 0.0,
            since: REFRACTORY,
        }
    }

    /// Ajoute des échantillons mono ; renvoie le nombre de kicks qu'ils contiennent.
    pub fn push(&mut self, mono: &[f32]) -> u32 {
        let mut kicks = 0;
        for &sample in mono {
            self.samples.push(if sample.is_finite() { sample } else { 0.0 });
            if self.samples.len() == WINDOW {
                kicks += u32::from(self.analyse());
                self.samples.drain(..HOP);
            }
        }
        kicks
    }

    fn analyse(&mut self) -> bool {
        for (i, (out, &s)) in self.spectrum.iter_mut().zip(&self.samples).enumerate() {
            let hann = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / WINDOW as f32).cos();
            *out = Complex::new(s * hann, 0.0);
        }
        self.fft.process(&mut self.spectrum);
        let bin = self.rate / WINDOW as f32;
        let first = (BAND_LOW / bin).ceil().max(1.0) as usize;
        let last = ((BAND_HIGH / bin).floor() as usize).clamp(first, WINDOW / 2);
        let energy: f32 = self.spectrum[first..=last].iter().map(|c| c.norm_sqr()).sum();

        let hop = HOP as f32 / self.rate;
        self.since += hop;
        let average = self.history.iter().sum::<f32>() / self.history.len().max(1) as f32;
        // Une sinusoïde d'amplitude A donne environ (A·WINDOW/4)² dans sa raie.
        let silence = (FLOOR * WINDOW as f32 / 4.0).powi(2);
        let enough_history = self.history.len() as f32 * hop > 0.25;
        let kick = enough_history && energy > silence && energy > THRESHOLD * average && energy > self.previous && self.since >= REFRACTORY;
        if kick {
            self.since = 0.0;
        }
        self.previous = energy;
        self.history.push_back(energy);
        while self.history.len() as f32 * hop > MEMORY {
            self.history.pop_front();
        }
        kick
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn tone(seconds: f32, shape: impl Fn(f32) -> f32) -> Vec<f32> {
        (0..(seconds * RATE as f32) as usize).map(|i| shape(i as f32 / RATE as f32)).collect()
    }

    fn sine(f: f32, t: f32) -> f32 {
        (std::f32::consts::TAU * f * t).sin()
    }

    #[test]
    fn un_kick_par_temps() {
        // Grosse caisse à 120 BPM : un son de 60 Hz qui s'éteint vite, deux fois par seconde.
        let song = tone(8.0, |t| 0.8 * sine(60.0, t) * (-25.0 * (t % 0.5)).exp());
        let kicks = KickDetector::new(RATE).push(&song);
        assert!((13..=16).contains(&kicks), "{kicks}");
    }

    #[test]
    fn ni_silence_ni_note_tenue_ni_aigus() {
        let mut detector = KickDetector::new(RATE);
        assert_eq!(detector.push(&tone(3.0, |_| 0.0)), 0);
        let held = KickDetector::new(RATE).push(&tone(5.0, |t| 0.5 * sine(60.0, t)));
        assert!(held <= 1, "{held}");
        let highs = tone(5.0, |t| 0.8 * sine(4000.0, t) * (-25.0 * (t % 0.5)).exp());
        assert_eq!(KickDetector::new(RATE).push(&highs), 0);
    }
}
