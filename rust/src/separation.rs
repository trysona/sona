//! Séparation voix / instru par IA, pour le karaoké (`app/services/separation.py`) : modèles MDX-Net d'Ultimate Vocal Remover (ONNX).
//! Lancée dans un processus à part (`sona separate …`), en priorité basse : le calcul prend une à quelques minutes, et le tuer
//! l'interrompt proprement. Il écrit sa progression sur la sortie standard (« progress 0.42 »).
//!
//! Découpage fidèle à UVR : morceaux d'environ 6 s qui se chevauchent, spectrogramme (STFT), le modèle en extrait une piste, retour au
//! son. L'autre piste est le reste : voix + instru redonne exactement le titre.

use std::{
    f64::consts::PI,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
};

use ort::{session::Session, value::TensorRef};
use rustfft::{Fft, FftPlanner, num_complex::Complex};

const SAMPLE_RATE: usize = 44_100;
/// Titre plus long (mix d'une heure…) : trop de mémoire et de calcul pour un karaoké.
const MAX_SECONDS: usize = 15 * 60;
const HOP: usize = 1024;
/// Recouvrement des morceaux : UVR prend 25 %, 10 % donne un écart inaudible pour 17 % de calcul en moins.
const OVERLAP: f64 = 0.1;

/// Réglages d'un modèle, tels que publiés par UVR.
pub struct ModelSpec {
    pub file: &'static str,
    n_fft: usize,
    dim_f: usize,
    dim_t: usize,
    compensate: f32,
    /// Ce que le modèle sort est l'instru (sinon la voix).
    primary_is_instrumental: bool,
    /// Taille du fichier : un téléchargement coupé n'est jamais pris pour un modèle valide.
    pub size: u64,
}

pub const MODEL_URL: &str = "https://github.com/TRvlvr/model_repo/releases/download/all_public_uvr_models/";

/// « fast » : prêt vite. « hq » : la meilleure instru des modèles ONNX, passe ensuite en arrière-plan.
pub fn model(quality: &str) -> Option<&'static ModelSpec> {
    const FAST: ModelSpec = ModelSpec { file: "UVR_MDXNET_9482.onnx", n_fft: 6144, dim_f: 2048, dim_t: 256, compensate: 1.035, primary_is_instrumental: false, size: 29_704_436 };
    const HQ: ModelSpec = ModelSpec { file: "UVR-MDX-NET-Inst_HQ_4.onnx", n_fft: 5120, dim_f: 2560, dim_t: 256, compensate: 1.019, primary_is_instrumental: true, size: 59_074_342 };
    match quality {
        "fast" => Some(&FAST),
        "hq" => Some(&HQ),
        _ => None,
    }
}

/// Stéréo : un vecteur par canal.
type Wave = [Vec<f32>; 2];

fn decode(ffmpeg: &str, path: &Path) -> Result<Wave, String> {
    let out = Command::new(ffmpeg)
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(path)
        .args(["-vn", "-f", "f32le", "-acodec", "pcm_f32le", "-ac", "2", "-ar", "44100", "-t", &(MAX_SECONDS + 1).to_string(), "pipe:1"])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Lecture ou écriture audio impossible ({e})"))?;
    if !out.status.success() {
        let log = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Lecture ou écriture audio impossible ({})", log.trim().lines().last().unwrap_or("ffmpeg").chars().take(120).collect::<String>()));
    }
    let values = out.stdout.len() / 4;
    if values < SAMPLE_RATE * 2 {
        return Err("Audio vide ou trop court.".into());
    }
    if values >= SAMPLE_RATE * 2 * MAX_SECONDS {
        return Err("Titre trop long pour la séparation.".into());
    }
    let mut wave: Wave = [Vec::with_capacity(values / 2), Vec::with_capacity(values / 2)];
    for frame in out.stdout.chunks_exact(8) {
        for c in 0..2 {
            wave[c].push(f32::from_le_bytes([frame[4 * c], frame[4 * c + 1], frame[4 * c + 2], frame[4 * c + 3]]));
        }
    }
    Ok(wave)
}

/// AAC (m4a) lisible par iOS et le navigateur ; index au début pour démarrer sans tout télécharger.
fn encode(ffmpeg: &str, wave: &Wave, dest: &Path) -> Result<(), String> {
    let failed = |e: String| format!("Lecture ou écriture audio impossible ({e})");
    let mut data = Vec::with_capacity(wave[0].len() * 8);
    for (l, r) in wave[0].iter().zip(&wave[1]) {
        data.extend_from_slice(&l.clamp(-1.0, 1.0).to_le_bytes());
        data.extend_from_slice(&r.clamp(-1.0, 1.0).to_le_bytes());
    }
    let tmp = PathBuf::from(format!("{}.part", dest.display()));
    let mut child = Command::new(ffmpeg)
        .args(["-nostdin", "-v", "error", "-y", "-f", "f32le", "-ar", "44100", "-ac", "2", "-i", "pipe:0", "-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart", "-f", "mp4"])
        .arg(&tmp)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| failed(e.to_string()))?;
    child.stdin.take().expect("entrée de ffmpeg").write_all(&data).map_err(|e| failed(e.to_string()))?;
    if !child.wait().map_err(|e| failed(e.to_string()))?.success() {
        return Err(failed("ffmpeg".into()));
    }
    std::fs::rename(&tmp, dest).map_err(|e| failed(e.to_string()))
}

/// STFT / iSTFT identiques à `torch.stft(center=True)` d'UVR (Hann périodique, bords en miroir) : le modèle a appris sur ce
/// spectrogramme exactement.
struct Stft {
    n_fft: usize,
    dim_f: usize,
    window: Vec<f32>,
    forward: Arc<dyn Fft<f64>>,
    inverse: Arc<dyn Fft<f64>>,
}

impl Stft {
    fn new(n_fft: usize, dim_f: usize) -> Self {
        let window = (0..n_fft).map(|i| (0.5 - 0.5 * (2.0 * PI * i as f64 / n_fft as f64).cos()) as f32).collect();
        let mut planner = FftPlanner::new();
        Stft { n_fft, dim_f, window, forward: planner.plan_fft_forward(n_fft), inverse: planner.plan_fft_inverse(n_fft) }
    }

    /// (2, n) → (4, dim_f, trames) à plat : réel puis imaginaire de chaque canal. Renvoie aussi le nombre de trames.
    fn forward(&self, chunk: &Wave) -> (Vec<f32>, usize) {
        let pad = self.n_fft / 2;
        let n = chunk[0].len();
        let frames = (n + 2 * pad - self.n_fft) / HOP + 1;
        let mut out = vec![0.0f32; 4 * self.dim_f * frames];
        let mut buffer = vec![Complex::new(0.0, 0.0); self.n_fft];
        for (channel, samples) in chunk.iter().enumerate() {
            let padded: Vec<f32> = (1..=pad).rev().map(|i| samples[i]).chain(samples.iter().copied()).chain((1..=pad).map(|i| samples[n - 1 - i])).collect();
            for t in 0..frames {
                for (slot, (s, w)) in buffer.iter_mut().zip(padded[t * HOP..].iter().zip(&self.window)) {
                    *slot = Complex::new(f64::from(s * w), 0.0);
                }
                self.forward.process(&mut buffer);
                for (f, bin) in buffer.iter().take(self.dim_f).enumerate() {
                    out[(2 * channel * self.dim_f + f) * frames + t] = bin.re as f32;
                    out[((2 * channel + 1) * self.dim_f + f) * frames + t] = bin.im as f32;
                }
            }
        }
        (out, frames)
    }

    /// (4, dim_f, trames) → (2, length), par addition-recouvrement.
    fn inverse(&self, spec: &[f32], frames: usize, length: usize) -> Wave {
        let total = self.n_fft + HOP * (frames - 1);
        let mut norm = vec![0.0f32; total];
        for t in 0..frames {
            for (n, w) in norm[t * HOP..t * HOP + self.n_fft].iter_mut().zip(&self.window) {
                *n += w * w;
            }
        }
        let mut buffer = vec![Complex::new(0.0, 0.0); self.n_fft];
        std::array::from_fn(|channel| {
            let mut out = vec![0.0f32; total];
            for t in 0..frames {
                buffer.fill(Complex::new(0.0, 0.0));
                for f in 0..self.dim_f.min(self.n_fft / 2 + 1) {
                    let bin = Complex::new(f64::from(spec[(2 * channel * self.dim_f + f) * frames + t]), f64::from(spec[((2 * channel + 1) * self.dim_f + f) * frames + t]));
                    buffer[f] = bin;
                    // Signal réel : la seconde moitié est le conjugué de la première.
                    if f > 0 && f < self.n_fft / 2 {
                        buffer[self.n_fft - f] = bin.conj();
                    }
                }
                // Comme `irfft` : composantes continue et de Nyquist purement réelles.
                buffer[0].im = 0.0;
                buffer[self.n_fft / 2].im = 0.0;
                self.inverse.process(&mut buffer);
                for (o, (v, w)) in out[t * HOP..].iter_mut().zip(buffer.iter().zip(&self.window)) {
                    *o += (v.re / self.n_fft as f64 * f64::from(*w)) as f32;
                }
            }
            let pad = self.n_fft / 2;
            (pad..pad + length).map(|i| out[i] / norm[i].max(1e-8)).collect()
        })
    }
}

/// `np.hanning(n)` (symétrique).
fn hanning(n: usize) -> Vec<f32> {
    if n == 1 {
        return vec![1.0];
    }
    (0..n).map(|i| (0.5 - 0.5 * (2.0 * PI * i as f64 / (n - 1) as f64).cos()) as f32).collect()
}

/// La bibliothèque ONNX Runtime : `ORT_DYLIB_PATH`, sinon celle installée par pip dans le `.venv` du projet.
pub fn onnx_library(root: &Path) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("ORT_DYLIB_PATH").filter(|p| !p.is_empty()) {
        return Some(path.into());
    }
    let venv = root.join(".venv");
    let pythons = std::fs::read_dir(venv.join("lib")).into_iter().flatten().filter_map(Result::ok).map(|e| e.path().join("site-packages"));
    std::iter::once(venv.join("Lib/site-packages")).chain(pythons).find_map(|site| {
        std::fs::read_dir(site.join("onnxruntime/capi")).ok()?.filter_map(Result::ok).map(|e| e.path()).find(|p| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n == "onnxruntime.dll" || n.starts_with("libonnxruntime.so"))
        })
    })
}

/// Dans le processus de calcul : le serveur lui a passé le chemin dans `ORT_DYLIB_PATH`.
fn environment() -> Result<ort::environment::Environment, String> {
    let path = std::env::var_os("ORT_DYLIB_PATH").filter(|p| !p.is_empty()).ok_or("ONNX Runtime introuvable (pip install onnxruntime, ou ORT_DYLIB_PATH).")?;
    ort::init_from(PathBuf::from(path)).map_err(|e| format!("ONNX Runtime inutilisable : {e}"))?.build().map_err(|e| format!("ONNX Runtime inutilisable : {e}"))
}

/// (voix, instru) à partir du mix, comme `MDXSeparator.demix` d'UVR.
fn separate(mix: &Wave, spec: &ModelSpec, model_path: &Path, threads: usize, progress: &mut dyn FnMut(f64)) -> Result<(Wave, Wave), String> {
    let failed = |e: ort::Error| format!("Modèle de séparation inutilisable : {e}");
    let environment = environment()?;
    let mut session = Session::builder(&environment)
        .map_err(failed)?
        .with_intra_threads(threads)
        .map_err(|e| failed(e.into()))?
        .with_inter_threads(1)
        .map_err(|e| failed(e.into()))?
        .commit_from_file(model_path)
        .map_err(failed)?;
    let stft = Stft::new(spec.n_fft, spec.dim_f);
    // Le modèle attend un signal qui ne sature pas : ramené sous 0,9 au besoin, remis à l'échelle à la fin.
    let peak = mix.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs()));
    let scale = if peak > 0.9 { 0.9 / peak } else { 1.0 };
    let trim = spec.n_fft / 2;
    let chunk = HOP * (spec.dim_t - 1);
    let gen_size = chunk - 2 * trim;
    let n = mix[0].len();
    let pad = gen_size + trim - (n % gen_size);
    let length = trim + n + pad;
    let mixture: Wave = std::array::from_fn(|c| std::iter::repeat_n(0.0, trim).chain(mix[c].iter().map(|v| v * scale)).chain(std::iter::repeat_n(0.0, pad)).collect());
    let step = ((1.0 - OVERLAP) * chunk as f64) as usize;
    let mut result: Wave = [vec![0.0; length], vec![0.0; length]];
    let mut divider = vec![0.0f32; length];
    let starts: Vec<usize> = (0..length).step_by(step).collect();
    for (index, start) in starts.iter().enumerate() {
        let end = (start + chunk).min(length);
        let part: Wave = std::array::from_fn(|c| mixture[c][*start..end].iter().copied().chain(std::iter::repeat_n(0.0, chunk - (end - start))).collect());
        let (mut x, frames) = stft.forward(&part);
        // Comme UVR : les 3 premières bandes (grave extrême) à zéro.
        for channel in 0..4 {
            let at = channel * spec.dim_f * frames;
            x[at..at + 3 * frames].fill(0.0);
        }
        let outputs = session.run(ort::inputs!["input" => TensorRef::from_array_view(([1usize, 4, spec.dim_f, frames], &x[..])).map_err(failed)?]).map_err(failed)?;
        let (_, y) = outputs[0].try_extract_tensor::<f32>().map_err(failed)?;
        let wave = stft.inverse(y, frames, chunk);
        let window = hanning(end - start);
        for (i, w) in window.iter().enumerate() {
            for c in 0..2 {
                result[c][start + i] += wave[c][i] * w;
            }
            divider[start + i] += w;
        }
        progress((index + 1) as f64 / starts.len() as f64);
    }
    let primary: Wave = std::array::from_fn(|c| (trim..trim + n).map(|i| result[c][i] / divider[i].max(1e-8) * spec.compensate / scale).collect());
    let rest: Wave = std::array::from_fn(|c| mix[c].iter().zip(&primary[c]).map(|(m, p)| m - p).collect());
    Ok(if spec.primary_is_instrumental { (rest, primary) } else { (primary, rest) })
}

/// `sona separate <audio> <voix> <instru> <modèle> <qualité> <ffmpeg> <fils>` : le processus de calcul. Code de sortie 0 ou 1 ; en cas
/// d'échec, une ligne « erreur … » sur la sortie d'erreur.
pub fn command(args: &[String]) -> i32 {
    let run = || -> Result<(), String> {
        let [audio, vocals, instrumental, model_path, quality, ffmpeg, threads] = args else { return Err("arguments manquants".into()) };
        let spec = model(quality).ok_or("modèle inconnu")?;
        let mix = decode(ffmpeg, Path::new(audio))?;
        println!("progress 0.000");
        let (v, i) = separate(&mix, spec, Path::new(model_path), threads.parse().unwrap_or(2), &mut |f| println!("progress {f:.3}"))?;
        encode(ffmpeg, &v, Path::new(vocals))?;
        encode(ffmpeg, &i, Path::new(instrumental))
    };
    match run() {
        Ok(()) => {
            println!("done");
            0
        }
        Err(e) => {
            eprintln!("erreur {e}");
            1
        }
    }
}

/// Détourage U²-Net (covers des radios) : image 320×320 `rgb24` → masque 0–255 de même taille.
fn mask(rgb: &[u8], model_path: &Path) -> Result<Vec<u8>, String> {
    let environment = environment()?;
    run_mask(&environment, rgb, model_path).map_err(|e| e.to_string())
}

fn run_mask(environment: &ort::environment::Environment, rgb: &[u8], model_path: &Path) -> Result<Vec<u8>, ort::Error> {
    const SIDE: usize = crate::radio_covers::SIDE;
    let mut session = Session::builder(environment)?.commit_from_file(model_path)?;
    let max = f32::from(rgb.iter().copied().max().unwrap_or(0).max(1));
    let (mean, deviation) = ([0.485f32, 0.456, 0.406], [0.229f32, 0.224, 0.225]);
    let mut data = vec![0.0f32; 3 * SIDE * SIDE];
    for (i, pixel) in rgb.chunks_exact(3).enumerate() {
        for c in 0..3 {
            data[c * SIDE * SIDE + i] = (f32::from(pixel[c]) / max - mean[c]) / deviation[c];
        }
    }
    let name = session.inputs()[0].name().to_owned();
    let outputs = session.run(ort::inputs![name => TensorRef::from_array_view(([1usize, 3, SIDE, SIDE], &data[..]))?])?;
    let (_, values) = outputs[0].try_extract_tensor::<f32>()?;
    let values = &values[..SIDE * SIDE];
    let low = values.iter().fold(f32::INFINITY, |m, v| m.min(*v));
    let span = (values.iter().fold(f32::NEG_INFINITY, |m, v| m.max(*v)) - low).max(1e-6);
    Ok(values.iter().map(|v| ((v - low) / span * 255.0) as u8).collect())
}

/// `sona mask <modèle>` : l'image sur l'entrée, le masque sur la sortie.
pub fn mask_command(args: &[String]) -> i32 {
    let run = || -> Result<(), String> {
        let [model_path] = args else { return Err("arguments manquants".into()) };
        let mut rgb = vec![0u8; 3 * crate::radio_covers::SIDE * crate::radio_covers::SIDE];
        std::io::Read::read_exact(&mut std::io::stdin(), &mut rgb).map_err(|e| e.to_string())?;
        let out = mask(&rgb, Path::new(model_path))?;
        std::io::stdout().write_all(&out).map_err(|e| e.to_string())
    };
    run().map_or_else(|e| { eprintln!("erreur {e}"); 1 }, |()| 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bibliotheque_du_venv() {
        let root = tempfile::tempdir().unwrap();
        assert!(std::env::var_os("ORT_DYLIB_PATH").is_some() || onnx_library(root.path()).is_none());
        // Disposition Linux de pip : lib/pythonX.Y/site-packages.
        let capi = root.path().join(".venv/lib/python3.12/site-packages/onnxruntime/capi");
        std::fs::create_dir_all(&capi).unwrap();
        std::fs::write(capi.join("libonnxruntime.so.1.24.1"), b"").unwrap();
        if std::env::var_os("ORT_DYLIB_PATH").is_none() {
            assert_eq!(onnx_library(root.path()), Some(capi.join("libonnxruntime.so.1.24.1")));
        }
    }

    #[test]
    fn spectrogramme_aller_retour() {
        for (n_fft, dim_f) in [(6144, 3073), (5120, 2561)] {
            let stft = Stft::new(n_fft, dim_f);
            let chunk: Wave = std::array::from_fn(|c| (0..HOP * 20).map(|i| ((i * (c + 3)) as f32 * 0.01).sin() * 0.5).collect());
            let (spec, frames) = stft.forward(&chunk);
            assert_eq!((frames, spec.len()), (21, 4 * dim_f * 21));
            let back = stft.inverse(&spec, frames, HOP * 20);
            let worst = (0..2).flat_map(|c| back[c].iter().zip(&chunk[c]).map(|(a, b)| (a - b).abs())).fold(0.0f32, f32::max);
            assert!(worst < 1e-5, "écart {worst}");
        }
        assert_eq!(hanning(3), [0.0, 1.0, 0.0]);
    }

    /// Comparaison avec Python : `SONA_SEPARATE=<audio>|<modèle>|<qualité>|<dossier> cargo test live_separation -- --ignored --nocapture`.
    #[test]
    #[ignore = "modèle ONNX"]
    fn live_separation() {
        let spec = std::env::var("SONA_SEPARATE").expect("SONA_SEPARATE");
        let [audio, model_path, quality, out]: [&str; 4] = spec.split('|').collect::<Vec<_>>().try_into().expect("4 champs");
        let mix = decode("ffmpeg", Path::new(audio)).unwrap();
        let started = std::time::Instant::now();
        let (v, i) = separate(&mix, model(quality).unwrap(), Path::new(model_path), 4, &mut |_| ()).unwrap();
        println!("SECONDS {:.1}", started.elapsed().as_secs_f64());
        for (name, wave) in [("vocals", v), ("instrumental", i)] {
            let data: Vec<u8> = wave[0].iter().zip(&wave[1]).flat_map(|(l, r)| [l.to_le_bytes(), r.to_le_bytes()].concat()).collect();
            std::fs::write(Path::new(out).join(format!("rs_{quality}_{name}.f32")), data).unwrap();
        }
    }
}
