//! Les kicks du titre que Sona joue, et d'aucun autre son du PC. Le lecteur de Windows ne donne pas ses
//! échantillons : le même fichier est donc relu et décodé à côté (symphonia, en Rust), les instants des kicks
//! sont notés, puis rejoués au rythme de la position de lecture. Rien n'est gardé sur le disque.

use std::io::Cursor;
use std::sync::{Arc, Mutex};

use sonami::KickDetector;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Le détecteur voit un kick quand sa fenêtre d'analyse l'a reçu : on l'avance d'autant.
const LATENCY: f64 = 0.02;
/// Pas de l'analyse, en échantillons : la précision des instants notés.
const STEP: usize = 512;
/// Un saut de position plus grand n'est pas de la lecture (déplacement dans le titre).
const JUMP: f64 = 1.0;

/// Instants (en secondes) des kicks d'un fichier audio. `None` : format que Sona ne sait pas décoder ici.
pub fn kicks_of(bytes: Vec<u8>) -> Option<Vec<f64>> {
    let source = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut format = symphonia::default::get_probe()
        .format(&Hint::new(), source, &FormatOptions::default(), &MetadataOptions::default())
        .ok()?
        .format;
    let track = format.default_track()?;
    let id = track.id;
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).ok()?;
    let mut detector: Option<(KickDetector, u32)> = None;
    let (mut mono, mut read, mut kicks) = (Vec::new(), 0u64, Vec::new());
    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(Error::DecodeError(_)) => continue,
            Err(_) => break,
        };
        let spec = *decoded.spec();
        let channels = spec.channels.count().max(1);
        let mut buffer = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buffer.copy_interleaved_ref(decoded);
        let (detector, rate) = detector.get_or_insert_with(|| (KickDetector::new(spec.rate), spec.rate.max(1)));
        mono.extend(buffer.samples().chunks(channels).map(|frame| frame.iter().sum::<f32>() / channels as f32));
        let whole = mono.len() / STEP * STEP;
        for chunk in mono[..whole].chunks(STEP) {
            read += chunk.len() as u64;
            if detector.push(chunk) > 0 {
                kicks.push((read as f64 / *rate as f64 - LATENCY).max(0.0));
            }
        }
        mono.drain(..whole);
    }
    detector.map(|_| kicks)
}

#[derive(Default)]
struct Analysis {
    /// Change à chaque titre : l'analyse d'un titre quitté est jetée.
    ticket: u64,
    kicks: Option<Vec<f64>>,
    /// Le titre à analyser, tant que personne n'a demandé ses kicks.
    pending: Option<String>,
    /// Position au dernier relevé.
    position: f64,
}

/// Combien de kicks sont tombés entre deux positions de lecture.
fn between(kicks: &[f64], from: f64, to: f64) -> u32 {
    if to <= from || to - from > JUMP {
        return 0;
    }
    (kicks.partition_point(|&k| k <= to) - kicks.partition_point(|&k| k <= from)) as u32
}

#[derive(Clone, Default)]
pub struct Beats {
    analysis: Arc<Mutex<Analysis>>,
}

impl Beats {
    fn lock(&self) -> std::sync::MutexGuard<'_, Analysis> {
        self.analysis.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Un nouveau titre commence. Rien n'est téléchargé tant que `wake` n'est pas appelé.
    pub fn load(&self, url: String) {
        let mut analysis = self.lock();
        *analysis = Analysis { ticket: analysis.ticket + 1, pending: Some(url), ..Analysis::default() };
    }

    /// Sonami est à l'écran et la musique joue : l'analyse du titre part, une seule fois.
    pub fn wake(&self, handle: &tokio::runtime::Handle) {
        let (url, ticket) = {
            let mut analysis = self.lock();
            let Some(url) = analysis.pending.take() else { return };
            (url, analysis.ticket)
        };
        let beats = self.clone();
        // Un CD se relit petit à petit : les kicks arrivent au fur et à mesure, en avance sur la lecture.
        if url.starts_with("cd:") {
            handle.spawn_blocking(move || beats.follow_disc(&url, ticket));
            return;
        }
        handle.spawn(async move {
            let Some(bytes) = fetch(&url).await else { return };
            if beats.lock().ticket != ticket {
                return;
            }
            let Ok(Some(kicks)) = tokio::task::spawn_blocking(move || kicks_of(bytes)).await else { return };
            let mut analysis = beats.lock();
            if analysis.ticket == ticket {
                analysis.kicks = Some(kicks);
            }
        });
    }

    fn follow_disc(&self, url: &str, ticket: u64) {
        let (mut detector, mut mono, mut read) = (KickDetector::new(44_100), Vec::<f32>::new(), 0u64);
        self.lock().kicks = Some(Vec::new());
        crate::cd::read_pcm(url, |pcm| {
            // Des paires gauche/droite de 16 bits, ramenées à un seul canal.
            mono.extend(pcm.chunks_exact(4).map(|f| (f32::from(i16::from_le_bytes([f[0], f[1]])) + f32::from(i16::from_le_bytes([f[2], f[3]]))) / 65_536.0));
            let whole = mono.len() / STEP * STEP;
            let mut found = Vec::new();
            for chunk in mono[..whole].chunks(STEP) {
                read += chunk.len() as u64;
                if detector.push(chunk) > 0 {
                    found.push((read as f64 / 44_100.0 - LATENCY).max(0.0));
                }
            }
            mono.drain(..whole);
            let mut analysis = self.lock();
            if analysis.ticket != ticket {
                return false;
            }
            analysis.kicks.get_or_insert_with(Vec::new).extend(found);
            true
        });
    }

    /// L'éclat du dernier kick (1 à l'instant, puis retombe en une demi-seconde) ; ne consomme rien.
    pub fn pulse(&self, position: f64) -> f32 {
        let analysis = self.lock();
        let Some(kicks) = analysis.kicks.as_ref() else { return 0.0 };
        match kicks.partition_point(|&k| k <= position).checked_sub(1) {
            Some(i) => (-((position - kicks[i]) as f32) * 5.5).exp(),
            None => 0.0,
        }
    }

    /// Kicks tombés depuis le dernier appel. `None` : pas (encore) d'analyse, Sonami suit un tempo fixe.
    pub fn take(&self, position: f64) -> Option<u32> {
        let mut analysis = self.lock();
        let from = std::mem::replace(&mut analysis.position, position);
        analysis.kicks.as_ref().map(|kicks| between(kicks, from, position))
    }
}

/// Le fichier du titre : depuis le serveur (version complète), ou depuis le disque pour les essais.
async fn fetch(url: &str) -> Option<Vec<u8>> {
    if let Some(path) = url.strip_prefix("file:///") {
        return tokio::fs::read(path).await.ok();
    }
    let separator = if url.contains('?') { '&' } else { '?' };
    let response = crate::api::http()
        .get(format!("{url}{separator}live=false"))
        .timeout(std::time::Duration::from_secs(120))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    response.bytes().await.ok().map(|b| b.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un WAV mono 16 bits : une grosse caisse à 120 BPM pendant `seconds`.
    pub fn drum_wav(seconds: f32) -> Vec<u8> {
        let rate = 44_100u32;
        let samples: Vec<i16> = (0..(seconds * rate as f32) as usize)
            .map(|i| {
                let t = i as f32 / rate as f32;
                (26_000.0 * (std::f32::consts::TAU * 60.0 * t).sin() * (-25.0 * (t % 0.5)).exp()) as i16
            })
            .collect();
        let data = (samples.len() * 2) as u32;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        for value in [16u32] {
            wav.extend_from_slice(&value.to_le_bytes());
        }
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data.to_le_bytes());
        wav.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
        wav
    }

    #[test]
    fn instants_des_kicks_d_un_fichier() {
        let kicks = kicks_of(drum_wav(8.0)).unwrap();
        assert!((13..=16).contains(&kicks.len()), "{kicks:?}");
        // Calés sur la grille de la demi-seconde.
        assert!(kicks.iter().all(|k| ((k + 0.25) % 0.5 - 0.25).abs() < 0.08), "{kicks:?}");
        assert!(kicks_of(b"pas un son".to_vec()).is_none());
    }

    #[test]
    fn seulement_ce_qui_vient_d_etre_joue() {
        let kicks = [0.5, 1.0, 1.5, 2.0];
        assert_eq!(between(&kicks, 0.4, 0.5), 1);
        assert_eq!(between(&kicks, 0.5, 0.6), 0);
        assert_eq!(between(&kicks, 0.9, 1.6), 2);
        assert_eq!(between(&kicks, 0.0, 30.0), 0); // déplacement : pas de rafale
        assert_eq!(between(&kicks, 1.6, 0.2), 0);
    }
}
