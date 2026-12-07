//! Tempo, grille de temps et tonalité d'un titre, pour caler l'AutoMix (`app/services/audio_features.py`), calcul pour calcul.
//!
//! Le titre est décodé en mono à 11 025 Hz (ffmpeg). **Tempo** : la fréquence qui revient le plus dans la courbe des attaques,
//! entre 70 et 180 BPM. **Grille** : sa phase donne le premier temps, la grosse caisse et les changements d'accords le premier temps
//! de mesure. **Tonalité** : énergie par note comparée aux profils de Krumhansl-Schmuckler, rendue en code Camelot.

use std::f64::consts::PI;

use rustfft::{FftPlanner, num_complex::Complex};

const SAMPLE_RATE: usize = 11_025;
const MIN_SECONDS: usize = 20;
const ONSET_FFT: usize = 1024;
const ONSET_HOP: usize = 256;
const MIN_BPM: f64 = 70.0;
const MAX_BPM: f64 = 180.0;
/// Tempo habituel (rap, trap, pop, électro) : départage l'octave.
const PRIOR_BPM: f64 = 130.0;
const PRIOR_WIDTH: f64 = 0.4;
const FAST_FROM: f64 = 160.0;
const FAST_PENALTY: f64 = 0.5;
/// (facteur de fréquence, poids) : tempo, croches, triolets, doubles-croches, moitié.
const TEMPO_HARMONICS: [(f64, f64); 5] = [(1.0, 1.0), (2.0, 0.5), (3.0, 0.3), (4.0, 0.3), (0.5, 0.3)];
const BASS_WEIGHT: f64 = 0.6;
const NOTES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const MAJOR: [f64; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
const MINOR: [f64; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];

#[derive(Debug)]
pub struct Tempo {
    pub bpm: f64,
    pub beat_offset: f64,
    pub downbeat: f64,
    pub confidence: f64,
}

#[derive(Debug)]
pub struct Key {
    pub camelot: String,
    pub name: String,
    pub confidence: f64,
}

/// `round(x, n)` de Python.
fn round_to(x: f64, n: usize) -> f64 {
    format!("{x:.n$}").parse().unwrap_or(x)
}

fn max_of(values: &[f64]) -> f64 {
    values.iter().copied().fold(f64::MIN, f64::max)
}

/// Premier indice de la plus grande valeur (`argmax`).
fn argmax(values: &[f64]) -> usize {
    (1..values.len()).fold(0, |best, i| if values[i] > values[best] { i } else { best })
}

fn median(values: &[f64]) -> f64 {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    match v.len() {
        0 => 0.0,
        n if n % 2 == 1 => v[n / 2],
        n => (v[n / 2 - 1] + v[n / 2]) / 2.0,
    }
}

/// Appelle `f` avec le module du spectre de chaque fenêtre (Hann) ; renvoie le nombre de fenêtres.
fn spectrogram(samples: &[f32], size: usize, hop: usize, mut f: impl FnMut(&[f64])) -> usize {
    if samples.len() < size {
        return 0;
    }
    let count = 1 + (samples.len() - size) / hop;
    let window: Vec<f32> = (0..size).map(|n| (0.5 - 0.5 * (2.0 * PI * n as f64 / (size - 1) as f64).cos()) as f32).collect();
    let fft = FftPlanner::<f64>::new().plan_fft_forward(size);
    let mut buffer = vec![Complex::new(0.0, 0.0); size];
    let mut magnitude = vec![0.0; size / 2 + 1];
    for i in 0..count {
        for (slot, (s, w)) in buffer.iter_mut().zip(samples[i * hop..].iter().zip(&window)) {
            *slot = Complex::new(f64::from(s * w), 0.0);
        }
        fft.process(&mut buffer);
        for (m, c) in magnitude.iter_mut().zip(&buffer) {
            *m = c.norm();
        }
        f(&magnitude);
    }
    count
}

/// Cases de fréquence entre `low` et `high` Hz, avec leur note (0 = do).
fn pitched_bins(size: usize, low: f64, high: f64) -> Vec<(usize, usize)> {
    (0..=size / 2)
        .filter_map(|k| {
            let f = k as f64 * SAMPLE_RATE as f64 / size as f64;
            (f >= low && f <= high).then(|| (k, ((12.0 * (f / 440.0).log2() + 9.0).round_ties_even() as i64).rem_euclid(12) as usize))
        })
        .collect()
}

fn chroma_of(magnitude: &[f64], bins: &[(usize, usize)]) -> [f64; 12] {
    let mut out = [0.0; 12];
    for (bin, note) in bins {
        out[*note] += magnitude[*bin];
    }
    out
}

/// (attaques de toute la bande, attaques des basses, images par seconde).
fn onset_curves(samples: &[f32]) -> (Vec<f64>, Vec<f64>, f64) {
    let bin_hz = SAMPLE_RATE as f64 / ONSET_FFT as f64;
    let (top, kick_top) = ((4000.0 / bin_hz) as usize, (160.0 / bin_hz) as usize + 1);
    let (mut full, mut kick, mut previous) = (Vec::new(), Vec::new(), Vec::<f64>::new());
    spectrogram(samples, ONSET_FFT, ONSET_HOP, |mag| {
        let log: Vec<f64> = mag[..top].iter().map(|m| (m * 30.0).ln_1p()).collect();
        if previous.is_empty() {
            previous = log.clone();
        }
        let flux: Vec<f64> = log.iter().zip(&previous).map(|(a, b)| (a - b).max(0.0)).collect();
        full.push(flux.iter().sum());
        kick.push(flux[1..kick_top].iter().sum());
        previous = log;
    });
    (full, kick, SAMPLE_RATE as f64 / ONSET_HOP as f64)
}

/// Retire la moyenne locale (~0,5 s) : ne restent que les attaques.
fn detrend(curve: &[f64], fps: f64) -> Vec<f64> {
    let width = 3.max((fps * 0.5) as usize);
    let mut sums = vec![0.0; curve.len() + 1];
    for (i, v) in curve.iter().enumerate() {
        sums[i + 1] = sums[i] + v;
    }
    let ahead = (width - 1) / 2;
    (0..curve.len())
        .map(|k| {
            // `convolve(mode="same")` : somme des `width` valeurs finissant en `k + ahead`.
            let end = (k + ahead + 1).min(curve.len());
            let begin = (k + ahead + 1).saturating_sub(width);
            (curve[k] - (sums[end] - sums[begin]) / width as f64).max(0.0)
        })
        .collect()
}

/// Composante de la courbe à la fréquence `hz`.
fn fourier(curve: &[f64], hz: f64, fps: f64) -> Complex<f64> {
    curve.iter().enumerate().map(|(i, v)| Complex::from_polar(*v, -2.0 * PI * hz * (i as f64 / fps))).sum()
}

fn centred(values: &[f64]) -> Vec<f64> {
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    values.iter().map(|v| v - mean).collect()
}

fn detect_tempo(samples: &[f32]) -> Option<Tempo> {
    if samples.len() < SAMPLE_RATE * MIN_SECONDS {
        return None;
    }
    let (full, kick, fps) = onset_curves(samples);
    let (full, kick) = (detrend(&full, fps), detrend(&kick, fps));
    if max_of(&full) <= 0.0 {
        return None;
    }
    // Une fenêtre de 2 min au milieu suffit.
    let span = (fps * 120.0) as usize;
    let window = if full.len() > span {
        let begin = (full.len() - span) / 2;
        &full[begin..begin + span]
    } else {
        &full[..]
    };
    let base = centred(window);
    let bpms: Vec<f64> = (0..).map(|i| MIN_BPM + f64::from(i) * 0.25).take_while(|b| *b < MAX_BPM + 0.01).collect();
    // Le tempo ressort aussi à ses multiples et à sa moitié : on additionne ces harmoniques.
    let ranked: Vec<f64> = bpms
        .iter()
        .map(|bpm| {
            let score: f64 = TEMPO_HARMONICS.iter().map(|(factor, weight)| weight * fourier(&base, bpm / 60.0 * factor, fps).norm()).sum();
            let octave = (bpm / PRIOR_BPM).log2() / PRIOR_WIDTH;
            // Au-delà de 160, c'est plus souvent le double d'un 80-90 que la réalité.
            let fast = 1.0 - (1.0 - FAST_PENALTY) * ((bpm - FAST_FROM) / (MAX_BPM - FAST_FROM)).clamp(0.0, 1.0);
            score * (-0.5 * octave * octave).exp() * fast
        })
        .collect();
    let best = argmax(&ranked);
    let bpm = bpms[best];
    let confidence = ((ranked[best] - median(&ranked)) / (ranked[best] + 1e-9)).clamp(0.0, 1.0);

    // La grosse caisse tombe sur les temps, les charleys entre : les basses pèsent le plus dans la phase.
    let period = 60.0 / bpm;
    let (kick_max, full_max) = (max_of(&kick).max(1e-9), max_of(&full).max(1e-9));
    let phase: Vec<f64> = kick.iter().zip(&full).map(|(k, f)| k / kick_max * 2.0 + f / full_max * 0.5).collect();
    let component = fourier(&centred(&phase), bpm / 60.0, fps);
    // Une image d'analyse date de son milieu.
    let centre = ONSET_FFT as f64 / 2.0 / SAMPLE_RATE as f64;
    let beat_offset = ((-component.arg() / (2.0 * PI)).rem_euclid(1.0) * period + centre).rem_euclid(period);

    // Premier temps de mesure : grosse caisse la plus forte (médiane) et changements d'accords.
    let seconds = samples.len() as f64 / SAMPLE_RATE as f64;
    let count = (((seconds - beat_offset) / period) as i64 - 1).max(0) as usize;
    let (mut kicked, mut peaks) = (Vec::new(), Vec::new());
    for beat in 0..count {
        let index = ((beat_offset + beat as f64 * period - centre) * fps).round_ties_even() as i64;
        if index >= 2 && (index as usize) < kick.len().saturating_sub(2) {
            let i = index as usize;
            kicked.push(beat);
            peaks.push(max_of(&kick[i - 2..i + 3]));
        }
    }
    let slot = |values: &[f64], s: usize| kicked.iter().zip(values).filter(|(b, _)| *b % 4 == s).map(|(_, v)| *v).collect::<Vec<f64>>();
    let times: Vec<f64> = kicked.iter().map(|b| beat_offset + *b as f64 * period).collect();
    let change = harmonic_change(samples, &times, period);
    let weights: Vec<f64> = (0..4).map(|s| median(&slot(&peaks, s))).collect();
    let novelty: Vec<f64> = (0..4)
        .map(|s| {
            let v = slot(&change, s);
            if v.is_empty() { 0.0 } else { v.iter().sum::<f64>() / v.len() as f64 }
        })
        .collect();
    let (weight_max, novelty_max) = (max_of(&weights).max(1e-9), max_of(&novelty).max(1e-9));
    let evidence: Vec<f64> = weights.iter().zip(&novelty).map(|(w, n)| w / weight_max + n / novelty_max).collect();
    let downbeat = (beat_offset + argmax(&evidence) as f64 * period).rem_euclid(4.0 * period);
    Some(Tempo { bpm: round_to(bpm, 2), beat_offset: round_to(beat_offset, 3), downbeat: round_to(downbeat, 3), confidence: round_to(confidence, 2) })
}

/// Pour chaque instant, distance entre les notes jouées juste avant et juste après (0 = mêmes notes).
fn harmonic_change(samples: &[f32], times: &[f64], period: f64) -> Vec<f64> {
    let (size, hop) = (2048, 1024);
    let bins = pitched_bins(size, 80.0, 1000.0);
    let mut sums = vec![[0.0; 12]];
    spectrogram(samples, size, hop, |mag| {
        let mut next = *sums.last().expect("somme initiale");
        for (s, c) in next.iter_mut().zip(chroma_of(mag, &bins)) {
            *s += c;
        }
        sums.push(next);
    });
    let frames = sums.len() as i64 - 1;
    if frames == 0 {
        return vec![0.0; times.len()];
    }
    let fps = SAMPLE_RATE as f64 / hop as f64;
    let mean = |begin: f64, end: f64| {
        let i = ((begin * fps).round_ties_even() as i64).clamp(0, frames - 1);
        let j = ((end * fps).round_ties_even() as i64).max(i + 1).clamp(1, frames);
        let length = (j - i).max(1) as f64;
        std::array::from_fn::<f64, 12, _>(|n| (sums[j as usize][n] - sums[i as usize][n]) / length)
    };
    times
        .iter()
        .map(|t| {
            let before = mean(t - 0.9 * period, t - 0.1 * period);
            let after = mean(t + 0.1 * period, t + 0.9 * period);
            let length = |v: &[f64; 12]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
            let norm = length(&before) * length(&after);
            if norm > 0.0 { 1.0 - before.iter().zip(&after).map(|(a, b)| a * b).sum::<f64>() / norm.max(1e-12) } else { 0.0 }
        })
        .collect()
}

/// Code Camelot d'une tonalité (`pitch` : 0 = do).
fn camelot(pitch: usize, minor: bool) -> String {
    let major = if minor { (pitch + 3) % 12 } else { pitch };
    format!("{}{}", ((major * 7) % 12 + 7) % 12 + 1, if minor { 'A' } else { 'B' })
}

/// Notes des basses (38–150 Hz) sur tout le titre, total = 1 : la basse joue la tonique, que le profil seul confond avec sa quinte.
fn bass_chroma(samples: &[f32]) -> [f64; 12] {
    let bins = pitched_bins(16384, 38.0, 150.0);
    let mut total = [0.0; 12];
    spectrogram(samples, 16384, 4096, |mag| {
        for (t, c) in total.iter_mut().zip(chroma_of(mag, &bins)) {
            *t += c;
        }
    });
    let sum = total.iter().sum::<f64>().max(1e-9);
    total.map(|t| t / sum)
}

fn correlation(a: &[f64; 12], b: &[f64; 12]) -> f64 {
    let (ma, mb) = (a.iter().sum::<f64>() / 12.0, b.iter().sum::<f64>() / 12.0);
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for i in 0..12 {
        let (x, y) = (a[i] - ma, b[i] - mb);
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    ab / (aa * bb).sqrt()
}

fn detect_key(samples: &[f32]) -> Option<Key> {
    if samples.len() < SAMPLE_RATE * MIN_SECONDS {
        return None;
    }
    let bins = pitched_bins(4096, 80.0, 1000.0);
    // Chaque image compte pareil, forte ou non.
    let mut profile = [0.0; 12];
    let frames = spectrogram(samples, 4096, 2048, |mag| {
        let chroma = chroma_of(mag, &bins);
        let total = chroma.iter().sum::<f64>().max(1e-9);
        for (p, c) in profile.iter_mut().zip(chroma) {
            *p += c / total;
        }
    });
    if frames < 8 {
        return None;
    }
    for (p, bass) in profile.iter_mut().zip(bass_chroma(samples)) {
        *p = *p / frames as f64 + BASS_WEIGHT * bass;
    }
    let mean = profile.iter().sum::<f64>() / 12.0;
    if (profile.iter().map(|p| (p - mean) * (p - mean)).sum::<f64>() / 12.0).sqrt() < 1e-6 {
        return None;
    }
    let mut best = (-2.0, 0, false);
    let mut scores = Vec::with_capacity(24);
    for (minor, template) in [(false, MAJOR), (true, MINOR)] {
        for tonic in 0..12 {
            let rolled: [f64; 12] = std::array::from_fn(|i| template[(i + 12 - tonic) % 12]);
            let score = correlation(&profile, &rolled);
            scores.push(score);
            if score > best.0 {
                best = (score, tonic, minor);
            }
        }
    }
    scores.sort_by(f64::total_cmp);
    let (score, tonic, minor) = best;
    Some(Key {
        camelot: camelot(tonic, minor),
        name: format!("{} {}", NOTES[tonic], if minor { "minor" } else { "major" }),
        confidence: round_to(((score - scores[scores.len() - 2]) * 4.0 + 0.3).clamp(0.0, 1.0), 2),
    })
}

/// Tempo et tonalité d'échantillons mono à 11 025 Hz.
pub fn analyze(samples: &[f32]) -> (Option<Tempo>, Option<Key>) {
    (detect_tempo(samples), detect_key(samples))
}

pub const DECODE_ARGS: [&str; 9] = ["-t", "600", "-ac", "1", "-ar", "11025", "-f", "f32le", "-"];
pub const MIN_BYTES: usize = 4 * SAMPLE_RATE * MIN_SECONDS;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tempo_et_tonalite_d_un_signal_connu() {
        assert_eq!((camelot(0, false).as_str(), camelot(9, true).as_str()), ("8B", "8A"));
        // 30 s : accord de la mineur (basse La), un coup de grosse caisse toutes les 0,5 s (120 BPM).
        let samples: Vec<f32> = (0..SAMPLE_RATE * 30)
            .map(|i| {
                let t = i as f64 / SAMPLE_RATE as f64;
                let tone = |hz: f64| (2.0 * PI * hz * t).sin();
                let since = t % 0.5;
                (0.12 * (tone(220.0) + tone(261.63) + tone(329.63)) + 0.25 * tone(55.0) + 0.8 * (-since * 40.0).exp() * (2.0 * PI * 60.0 * since).sin()) as f32
            })
            .collect();
        let (tempo, key) = analyze(&samples);
        let (tempo, key) = (tempo.unwrap(), key.unwrap());
        assert!((tempo.bpm - 120.0).abs() <= 0.5, "{tempo:?}");
        assert_eq!(key.camelot, "8A", "{key:?}");
        assert!(analyze(&samples[..SAMPLE_RATE * 10]).0.is_none());
    }
}
