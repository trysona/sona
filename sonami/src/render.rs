//! Le chrome : métaballes calculées pixel par pixel, reflet d'un décor imaginaire, trame ordonnée.

use crate::sim::{Sim, N};

// ── Réglages ────────────────────────────────────────────────────────────

/// Adoucit le champ au centre d'une boule.
const SOFTEN: f32 = 0.5;
/// Relief : force de la pente dans la normale.
const RELIEF: f32 = 6.0;
/// Niveaux de gris de la trame.
pub const LEVELS: u32 = 6;
/// Couleur du niveau 0 et étendue jusqu'au niveau le plus clair (rouge, vert, bleu).
const DARK: [f32; 3] = [10.0, 11.0, 14.0];
const RANGE: [f32; 3] = [236.0, 238.0, 240.0];
/// Trame de Bayer 4 × 4.
const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// Luminosité (0 à 1) d'un point de la surface, de champ `f` et de gradient (`fx`, `fy`).
fn chrome(f: f32, fx: f32, fy: f32) -> f32 {
    let z = (1.0 - 1.0 / f).max(0.0025).sqrt();
    let s = RELIEF / (2.0 * z * f * f);
    let (x, y) = (-fx * s, -fy * s);
    let length = (x * x + y * y + 1.0).sqrt();
    let (nx, ny, nz) = (x / length, y / length, 1.0 / length);
    let (rx, ry, rz) = (2.0 * nz * nx, 2.0 * nz * ny, 2.0 * nz * nz - 1.0);
    let u = -ry;
    // Ciel clair, ligne d'horizon sombre, sol.
    let mut v = if u > 0.12 {
        0.62 + 0.38 * ((u - 0.12) / 0.6).min(1.0)
    } else if u > -0.08 {
        0.06
    } else {
        0.2 + 0.3 * (1.0 - (u + 0.55).abs() / 0.25).max(0.0)
    };
    v += 0.1 * (rx * 5.0 + u * 3.0).sin();
    v += 0.9 * (-0.45 * rx - 0.55 * ry + 0.7 * rz).max(0.0).powi(28);
    v *= 0.45 + 0.55 * (z / 0.35).min(1.0);
    v.clamp(0.0, 1.0)
}

fn dither(v: f32, x: usize, y: usize) -> [u8; 4] {
    let threshold = (BAYER[y % 4][x % 4] as f32 + 0.5) / 16.0;
    let steps = (LEVELS - 1) as f32;
    let g = (v * steps + threshold).floor().min(steps) / steps;
    let channel = |c: usize| (DARK[c] + RANGE[c] * g).round() as u8;
    [channel(0), channel(1), channel(2), 255]
}

/// Écrit l'image de `sim` (RGBA, taille [`Sim::size`], transparente hors du blob).
/// Un tampon d'une autre taille est seulement effacé.
pub fn render(sim: &Sim, rgba: &mut [u8]) {
    rgba.fill(0);
    let (width, height) = sim.size();
    if rgba.len() != width * height * 4 {
        return;
    }
    let mut balls = [(0.0f32, 0.0f32, 0.0f32); N];
    let mut total = 0.0;
    for (i, slot) in balls.iter_mut().enumerate() {
        let r = sim.radius(i).max(0.0);
        *slot = (sim.balls()[i].p[0], sim.balls()[i].p[1], r * r);
        total += r * r;
    }
    // Hors de cette marge autour de tous les centres, le champ reste sous 1 : rien à calculer.
    let margin = total.sqrt().min(24.0) + 1.0;
    let bound = |pick: fn(&(f32, f32, f32)) -> f32, limit: usize| {
        let low = balls.iter().map(pick).fold(f32::INFINITY, f32::min) - margin;
        let high = balls.iter().map(pick).fold(f32::NEG_INFINITY, f32::max) + margin;
        (low.max(0.0) as usize, (high.ceil().max(0.0) as usize).min(limit))
    };
    let (x0, x1) = bound(|b| b.0, width);
    let (y0, y1) = bound(|b| b.1, height);
    for y in y0..y1 {
        let py = y as f32 + 0.5;
        for x in x0..x1 {
            let px = x as f32 + 0.5;
            let (mut f, mut fx, mut fy) = (0.0f32, 0.0f32, 0.0f32);
            for &(bx, by, r2) in &balls {
                let (dx, dy) = (px - bx, py - by);
                let d = dx * dx + dy * dy + SOFTEN;
                let q = r2 / d;
                f += q;
                fx -= 2.0 * q * dx / d;
                fy -= 2.0 * q * dy / d;
            }
            if f < 1.0 {
                continue;
            }
            let at = (y * width + x) * 4;
            rgba[at..at + 4].copy_from_slice(&dither(chrome(f, fx, fy), x, y));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::{zones, Audio, Input, Rect};

    fn frame(seed: u64, seconds: f32) -> Vec<u8> {
        let (home, roam) = zones(Rect::new(95.0, 2.0, 104.0, 38.0));
        let input = Input { home, roam, dock: None, audio: Audio::Metronome, reduced_motion: false };
        let mut sim = Sim::new(seed, 200, 113, home);
        for _ in 0..(seconds * 60.0) as usize {
            sim.step(1.0 / 60.0, &input);
        }
        let mut rgba = vec![0; 200 * 113 * 4];
        render(&sim, &mut rgba);
        rgba
    }

    /// FNV-1a : assez pour repérer qu'une image a changé.
    fn hash(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
    }

    #[test]
    fn image_monochrome_et_transparente() {
        let rgba = frame(1, 3.0);
        let lit: Vec<&[u8]> = rgba.chunks(4).filter(|p| p[3] != 0).collect();
        assert!(lit.len() > 40 && lit.len() < 200 * 113 / 4, "{} pixels", lit.len());
        // Des gris seulement (le très léger bleuté du réglage compris), six niveaux au plus.
        assert!(lit.iter().all(|p| p[3] == 255 && p[2] >= p[0] && p[2] - p[0] <= 8));
        let levels: std::collections::BTreeSet<u8> = lit.iter().map(|p| p[0]).collect();
        assert!(levels.len() <= LEVELS as usize);
        assert_eq!(rgba[3], 0);
    }

    #[test]
    fn deterministe_et_photo_a_trois_secondes() {
        let now = hash(&frame(42, 3.0));
        assert_eq!(now, hash(&frame(42, 3.0)));
        assert_ne!(now, hash(&frame(43, 3.0)));
        // La photo de référence est créée au premier passage, puis comparée. À effacer si le rendu change exprès.
        // (Les fonctions mathématiques peuvent différer d'un processeur à l'autre : une photo par architecture.)
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/photo-t3-{}.txt", std::env::consts::ARCH));
        match std::fs::read_to_string(&file) {
            Ok(saved) => assert_eq!(saved.trim(), format!("{now:016x}"), "le rendu a changé"),
            Err(_) => {
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(&file, format!("{now:016x}\n")).unwrap();
            }
        }
    }

    #[test]
    fn tampon_de_mauvaise_taille_efface() {
        let sim = Sim::new(1, 20, 20, Rect::new(5.0, 5.0, 5.0, 5.0));
        let mut rgba = vec![9; 16];
        render(&sim, &mut rgba);
        assert!(rgba.iter().all(|&b| b == 0));
    }
}
