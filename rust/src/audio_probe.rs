//! Lecture des fichiers audio : codec, qualité, durée, pochette intégrée (`app/services/local_library.py`, `exclusives.probe`).
//! `mutagen` côté Python, `lofty` ici.

use std::path::Path;

use lofty::{file::TaggedFileExt, mp4::Mp4Codec, prelude::*, probe::Probe};

/// extension → (nom du codec, sans perte ?)
pub const FORMATS: [(&str, &str, bool); 11] = [
    (".flac", "FLAC", true),
    (".alac", "ALAC", true),
    (".wav", "WAV", true),
    (".aif", "AIFF", true),
    (".aiff", "AIFF", true),
    (".wv", "WavPack", true),
    (".ape", "APE", true),
    (".m4a", "AAC", false), // ALAC ou AAC : tranché à la lecture des infos
    (".mp3", "MP3", false),
    (".ogg", "Vorbis", false),
    (".opus", "Opus", false),
];

pub fn media_type(suffix: &str) -> Option<&'static str> {
    Some(match suffix {
        ".flac" => "audio/flac",
        ".alac" | ".m4a" => "audio/mp4",
        ".wav" => "audio/wav",
        ".aif" | ".aiff" => "audio/aiff",
        ".wv" => "audio/x-wavpack",
        ".ape" => "audio/x-ape",
        ".mp3" => "audio/mpeg",
        ".ogg" | ".opus" => "audio/ogg",
        _ => return None,
    })
}

/// `Path(nom).suffix.lower()` : l'extension avec son point, ni en tête ni en queue de nom.
pub fn suffix_of(filename: &str) -> String {
    let name = filename.rsplit(['/', '\\']).next().unwrap_or("");
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => name[i..].to_lowercase(),
        _ => String::new(),
    }
}

#[derive(Default, Clone)]
pub struct Quality {
    pub codec: Option<String>,
    pub lossless: i64,
    pub bitrate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
}

#[derive(Default)]
pub struct Probed {
    /// `round(durée)`.
    pub duration: Option<i64>,
    pub quality: Quality,
    pub cover: Option<(Vec<u8>, String)>,
}

pub fn suffix_of_path(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).map(|e| format!(".{}", e.to_lowercase())).unwrap_or_default()
}

/// Codec, qualité (`None` si l'extension n'est pas un format audio connu).
pub fn quality_of(tagged: &lofty::file::TaggedFile, suffix: &str, path: &Path) -> Option<Quality> {
    let props = tagged.properties();
    let (_, codec, lossless) = FORMATS.iter().find(|(s, ..)| *s == suffix)?;
    let (mut codec, mut lossless) = ((*codec).to_owned(), *lossless);
    if suffix == ".m4a" {
        // ALAC ou AAC : les deux vivent dans un .m4a.
        let alac = std::fs::File::open(path)
            .ok()
            .and_then(|mut f| <lofty::mp4::Mp4File as lofty::file::AudioFile>::read_from(&mut f, lofty::config::ParseOptions::new()).ok())
            .is_some_and(|m| matches!(m.properties().codec(), Some(Mp4Codec::ALAC)));
        (codec, lossless) = if alac { ("ALAC".into(), true) } else { ("AAC".into(), false) };
    }
    Some(Quality {
        codec: Some(codec),
        lossless: i64::from(lossless),
        bitrate: props.audio_bitrate().filter(|b| *b != 0).map(|b| i64::from(b) * 1000),
        sample_rate: props.sample_rate().map(i64::from),
        bit_depth: props.bit_depth().filter(|d| *d != 0).map(i64::from),
    })
}

/// Pochette intégrée : comme `local_library.cover`, seulement FLAC, MP3 et M4A.
pub fn cover_of(tagged: &lofty::file::TaggedFile, suffix: &str) -> Option<(Vec<u8>, String)> {
    if !matches!(suffix, ".flac" | ".mp3" | ".m4a") {
        return None;
    }
    tagged.tags().iter().flat_map(|t| t.pictures()).next().map(|p| {
        let mime = match suffix {
            ".m4a" => if p.data().starts_with(b"\x89PNG") { "image/png".to_owned() } else { "image/jpeg".to_owned() },
            _ => p.mime_type().map(|m| m.as_str().to_owned()).filter(|m| !m.is_empty()).unwrap_or_else(|| "image/jpeg".into()),
        };
        (p.data().to_vec(), mime)
    })
}

/// Durée, qualité et pochette intégrée ; un fichier illisible ou sans étiquettes reste utilisable (valeurs vides).
pub fn probe(path: &Path) -> Probed {
    let suffix = suffix_of_path(path);
    let Ok(tagged) = Probe::open(path).and_then(|p| p.read()) else { return Probed::default() };
    let seconds = tagged.properties().duration().as_secs_f64();
    let duration = (seconds > 0.0).then(|| seconds.round_ties_even() as i64);
    Probed { duration, quality: quality_of(&tagged, &suffix, path).unwrap_or_default(), cover: cover_of(&tagged, &suffix) }
}
