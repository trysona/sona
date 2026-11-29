// SPDX-License-Identifier: GPL-3.0-or-later
//
// Empreinte sonore au format de Shazam. Repris de SongRec 0.8.3 (https://github.com/marin-m/SongRec), Copyright (C) Marin M. et les
// contributeurs de SongRec, GPL-3.0-or-later : `core/fingerprinting/{algorithm,signature_format,communication}.rs`.
// Modifié pour Sona le 29/11/2026 : seul le calcul de l'empreinte est gardé (ni décodage audio, ni interface), la fenêtre de Hann est
// calculée au lieu d'être tabulée, la FFT passe par `rustfft`.

//! « Reconnaître un titre » : l'empreinte (les pics du spectrogramme) est calculée ici, Shazam n'en reçoit qu'elle, jamais le son.

use std::{f64::consts::PI, time::Duration};

use base64::Engine;
use rustfft::{FftPlanner, num_complex::Complex};
use serde_json::{Value, json};

/// Échantillons d'une seconde : tout est calculé en mono 16 kHz.
const RATE: u32 = 16_000;
const WINDOW: usize = 12 * RATE as usize;
const DATA_URI_PREFIX: &str = "data:audio/vnd.shazam.sig;base64,";
const USER_AGENT: &str = "Dalvik/2.1.0 (Linux; U; Android 6.0.1; SM-G920F Build/MMB29K)";

struct Peak {
    fft_pass: u32,
    magnitude: u16,
    bin: u16,
}

/// Pics par bande : 250–520, 520–1450, 1450–3500 et 3500–5500 Hz.
type Bands = [Vec<Peak>; 4];

fn peaks(samples: &[i16]) -> Bands {
    let hann: Vec<f32> = (1..=2048).map(|i| (0.5 - 0.5 * (2.0 * PI * f64::from(i) / 2049.0).cos()) as f32).collect();
    let fft = FftPlanner::<f32>::new().plan_fft_forward(2048);
    let mut buffer = vec![Complex::new(0.0f32, 0.0); 2048];
    // Tampons circulaires : 2048 échantillons, puis 256 spectres (bruts et étalés).
    let mut ring = [0i16; 2048];
    let mut outputs = vec![[0.0f32; 1025]; 256];
    let mut spread = vec![[0.0f32; 1025]; 256];
    let mut bands = Bands::default();

    for (pass, chunk) in samples.chunks_exact(128).enumerate() {
        let at = pass % 256;
        let start = (pass * 128) & 2047;
        ring[start..start + 128].copy_from_slice(chunk);
        let oldest = (start + 128) & 2047;
        for (i, (slot, w)) in buffer.iter_mut().zip(&hann).enumerate() {
            *slot = Complex::new(f32::from(ring[(i + oldest) & 2047]) * w, 0.0);
        }
        fft.process(&mut buffer);
        for (out, c) in outputs[at].iter_mut().zip(&buffer) {
            *out = ((c.re * c.re + c.im * c.im) / (1 << 17) as f32).max(1e-10);
        }

        // Étalement des pics en fréquence, puis dans le temps.
        let mut now = outputs[at];
        for p in 0..=1022 {
            now[p] = now[p].max(now[p + 1]).max(now[p + 2]);
        }
        spread[at] = now;
        for former in [1usize, 3, 6] {
            for (old, new) in spread[(at + 256 - former) % 256].iter_mut().zip(&now) {
                *old = old.max(*new);
            }
        }

        let done = pass as u32 + 1;
        if done >= 46 {
            // Après ce tour, l'index d'écriture vaut `at + 1`.
            recognize_peaks(&outputs[(at + 1 + 256 - 46) % 256], &spread, (at + 1) % 256, done - 46, &mut bands);
        }
    }
    bands
}

fn recognize_peaks(fft: &[f32; 1025], spread: &[[f32; 1025]], index: usize, fft_pass: u32, bands: &mut Bands) {
    let at = |offset: i32| &spread[((index as i32 + offset) & 255) as usize];
    let reference = at(-49);
    for bin in 10..=1014usize {
        let value = fft[bin];
        if value < 1.0 / 64.0 || value < reference[bin - 1] {
            continue;
        }
        // Maximum local en fréquence…
        let mut max = [-10i32, -7, -4, -3, 1, 2, 5, 8].iter().fold(0.0f32, |m, o| m.max(reference[(bin as i32 + o) as usize]));
        if value <= max {
            continue;
        }
        // …et dans le temps.
        for offset in [-53, -45, 165, 172, 179, 186, 193, 200, 214, 221, 228, 235, 242, 249] {
            max = max.max(at(offset)[bin - 1]);
        }
        if value <= max {
            continue;
        }
        let level = |v: f32| v.ln().max(1.0 / 64.0) * 1477.3 + 6144.0;
        let (magnitude, before, after) = (level(value), level(fft[bin - 1]), level(fft[bin + 1]));
        let variation = magnitude * 2.0 - before - after;
        let corrected = ((bin as i32 * 64) + ((after - before) * 32.0 / variation) as i32) as u16;
        let hz = f32::from(corrected) * (RATE as f32 / 2.0 / 1024.0 / 64.0);
        let band = match hz as i32 {
            250..=519 => 0,
            520..=1449 => 1,
            1450..=3499 => 2,
            3500..=5500 => 3,
            _ => continue,
        };
        bands[band].push(Peak { fft_pass, magnitude: magnitude as u16, bin: corrected });
    }
}

/// Format binaire : en-tête de 48 octets (somme CRC-32 de tout ce qui suit les 8 premiers), puis une liste de pics par bande.
fn encode(bands: &Bands, number_samples: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let word = |out: &mut Vec<u8>, v: u32| out.extend_from_slice(&v.to_le_bytes());
    for v in [0xcafe_2580, 0, 0, 0x9411_9c00, 0, 0, 0, 3 << 27, 0, 0, number_samples + (RATE as f32 * 0.24) as u32, (15 << 19) + 0x40000, 0x4000_0000, 0] {
        word(&mut out, v);
    }
    for (band, list) in bands.iter().enumerate().filter(|(_, l)| !l.is_empty()) {
        let mut data = Vec::new();
        let mut pass = 0u32;
        for p in list {
            if p.fft_pass - pass >= 255 {
                data.push(0xff);
                data.extend_from_slice(&p.fft_pass.to_le_bytes());
                pass = p.fft_pass;
            }
            data.push((p.fft_pass - pass) as u8);
            data.extend_from_slice(&p.magnitude.to_le_bytes());
            data.extend_from_slice(&p.bin.to_le_bytes());
            pass = p.fft_pass;
        }
        word(&mut out, 0x6003_0040 + band as u32);
        word(&mut out, data.len() as u32);
        out.extend_from_slice(&data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let size = (out.len() - 48) as u32;
    out[8..12].copy_from_slice(&size.to_le_bytes());
    out[52..56].copy_from_slice(&size.to_le_bytes());
    let crc = crc32fast::hash(&out[8..]);
    out[4..8].copy_from_slice(&crc.to_le_bytes());
    out
}

/// Empreinte d'un extrait en mono 16 kHz, 12 s au plus (complété de silence : sinon la fin n'est pas lue).
fn signature(samples: &[i16]) -> (String, u32) {
    let mut samples = samples[..samples.len().min(WINDOW)].to_vec();
    samples.resize(WINDOW, 0);
    let uri = format!("{DATA_URI_PREFIX}{}", base64::engine::general_purpose::STANDARD.encode(encode(&peaks(&samples), WINDOW as u32)));
    (uri, WINDOW as u32 * 1000 / RATE)
}

fn uuid() -> String {
    let h = format!("{:032x}", rand::random::<u128>());
    format!("{}-{}-4{}-a{}-{}", &h[..8], &h[8..12], &h[13..16], &h[17..20], &h[20..])
}

/// La réponse de Shazam pour cet extrait (mono 16 kHz).
pub async fn recognize(http: &reqwest::Client, samples: Vec<i16>) -> Result<Value, String> {
    let (uri, sample_ms) = tokio::task::spawn_blocking(move || signature(&samples)).await.map_err(|e| e.to_string())?;
    let now = chrono::Utc::now().timestamp_millis();
    let url = format!(
        "https://amp.shazam.com/discovery/v5/en/US/android/-/tag/{}/{}?sync=true&webv3=true&sampling=true&connected=&shazamapiversion=v3&sharehub=true&video=v3",
        uuid().to_uppercase(),
        uuid()
    );
    // Position fixe, comme SongRec : le service l'exige, la vraie n'est jamais envoyée.
    let body = json!({
        "geolocation": {"altitude": 300, "latitude": 45, "longitude": 2},
        "signature": {"samplems": sample_ms, "timestamp": now, "uri": uri},
        "timestamp": now,
        "timezone": "Europe/Paris",
    });
    let resp = http
        .post(url)
        .header("user-agent", USER_AGENT)
        .header("content-language", "en_US")
        .timeout(Duration::from_secs(25))
        .json(&body)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.without_url().to_string())?;
    resp.json().await.map_err(|e| e.without_url().to_string())
}

/// Le titre reconnu, ou None.
pub fn parse(result: &Value) -> Option<Value> {
    let track = &result["track"];
    let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    let (title, artist) = (text(&track["title"])?, text(&track["subtitle"])?);
    let album = track["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["metadata"].as_array().into_iter().flatten())
        .filter(|m| matches!(m["title"].as_str(), Some("Album" | "Albums")))
        .filter_map(|m| text(&m["text"]))
        .next_back();
    Some(json!({"title": title, "artist": artist, "album": album, "cover_url": track["images"]["coverart"]}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empreinte_bien_formee() {
        // Une note qui change toutes les 0,25 s : des pics dans les bandes.
        let samples: Vec<i16> = (0..3 * RATE).map(|i| (f64::sin(2.0 * PI * f64::from(300 + (i / 4000) * 331 % 4000) * f64::from(i) / f64::from(RATE)) * 12000.0) as i16).collect();
        let (uri, ms) = signature(&samples);
        let data = base64::engine::general_purpose::STANDARD.decode(&uri[DATA_URI_PREFIX.len()..]).unwrap();
        let u32_at = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
        assert_eq!((ms, u32_at(0), u32_at(12)), (12_000, 0xcafe_2580, 0x9411_9c00));
        assert_eq!(u32_at(4), crc32fast::hash(&data[8..]));
        assert_eq!(u32_at(8) as usize, data.len() - 48);
        assert!(data.len() > 100 && data.len() % 4 == 0);
        assert_eq!(parse(&json!({})), None);
        let found = parse(&json!({"track": {"title": "t", "subtitle": "a", "sections": [{"metadata": [{"title": "Album", "text": "al"}]}]}})).unwrap();
        assert_eq!(found, json!({"title": "t", "artist": "a", "album": "al", "cover_url": null}));
    }

    /// Comparaison avec `shazamio_core` : `SONA_PCM=<s16le mono 16 kHz> cargo test live_signature -- --ignored --nocapture`.
    #[test]
    #[ignore = "fichier audio"]
    fn live_signature() {
        let raw = std::fs::read(std::env::var("SONA_PCM").expect("SONA_PCM")).unwrap();
        let samples: Vec<i16> = raw.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        println!("URI {}", signature(&samples).0);
    }
}
