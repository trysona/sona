//! Les fonds animés de « En lecture », portés des shaders du site (`livingBg`) : la palette de la pochette (une
//! grille de 4 × 4 couleurs) déformée par le temps et l'énergie des kicks. Dessinés ici, en Rust, à basse
//! résolution : la fenêtre les étire en douceur, ce sont des fonds flous qui n'ont pas besoin de plus.

use std::sync::Mutex;
use std::time::Instant;

use slint::{Rgba8Pixel, SharedPixelBuffer};

use crate::images::Pixels;

pub type Palette = [[f32; 3]; 16];

/// Les fonds au choix : nom court, nom affiché, largeur du dessin.
pub const KINDS: [(&str, &str, u32); 5] = [("mesh", "Maillage", 128), ("aurora", "Aurore", 160), ("liquid", "Liquide", 112), ("orbs", "Orbes", 160), ("ripples", "Ondes", 160)];

/// La palette du titre qui vient de commencer, en attente d'être prise par la vue « En lecture ».
static NEXT: Mutex<Option<Palette>> = Mutex::new(None);

pub fn announce(palette: Palette) {
    *NEXT.lock().unwrap_or_else(|e| e.into_inner()) = Some(palette);
}

/// 16 couleurs (4 × 4, la rangée du haut d'abord) : la moyenne de chaque case de la pochette, un peu plus vive.
pub fn palette(pixels: &Pixels) -> Palette {
    let mut out = [[0.0; 3]; 16];
    let (w, h) = (pixels.width as usize, pixels.height as usize);
    for cy in 0..4 {
        for cx in 0..4 {
            // Les pixels colorés pèsent plus : une pochette en noir et blanc à touches rouges donne un fond rouge.
            let (mut sum, mut n) = ([0.0f32; 3], 0.0f32);
            for y in (cy * h / 4..(cy + 1) * h / 4).step_by(3) {
                for x in (cx * w / 4..(cx + 1) * w / 4).step_by(3) {
                    let p = &pixels.rgba[(y * w + x) * 4..(y * w + x) * 4 + 4];
                    if p[3] > 128 {
                        let rgb = [f32::from(p[0]) / 255.0, f32::from(p[1]) / 255.0, f32::from(p[2]) / 255.0];
                        let spread = rgb[0].max(rgb[1]).max(rgb[2]) - rgb[0].min(rgb[1]).min(rgb[2]);
                        let weight = 0.1 + spread * spread * 6.0;
                        for c in 0..3 {
                            sum[c] += rgb[c] * weight;
                        }
                        n += weight;
                    }
                }
            }
            let mean = sum.map(|s| s / n.max(1.0));
            let grey = (mean[0] + mean[1] + mean[2]) / 3.0;
            // Saturation x1,45 : le fond doit chanter, même sur une pochette sombre.
            out[cy * 4 + cx] = mean.map(|c| (grey + (c - grey) * 1.6).clamp(0.0, 1.0));
        }
    }
    // Une pochette sombre donne un fond sombre, mais jamais éteint : la luminosité moyenne est ramenée vers 0,42.
    let mean_light = out.iter().map(|c| c[0].max(c[1]).max(c[2])).sum::<f32>() / 16.0;
    let lift = (0.42 / mean_light.max(0.05)).clamp(0.8, 2.2);
    for c in out.iter_mut() {
        *c = c.map(|x| (x * lift).min(1.0));
    }
    out
}

type V3 = [f32; 3];

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn fract(x: f32) -> f32 {
    x - x.floor()
}
fn mix3(a: V3, b: V3, t: f32) -> V3 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}
fn hash(x: f32, y: f32) -> f32 {
    fract((x * 127.1 + y * 311.7).sin() * 43758.5453)
}
fn noise(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (fx, fy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let top = hash(ix, iy) + (hash(ix + 1.0, iy) - hash(ix, iy)) * fx;
    let bottom = hash(ix, iy + 1.0) + (hash(ix + 1.0, iy + 1.0) - hash(ix, iy + 1.0)) * fx;
    top + (bottom - top) * fy
}
fn fbm(mut x: f32, mut y: f32) -> f32 {
    let (mut v, mut amp) = (0.0, 0.5);
    for _ in 0..4 {
        v += amp * noise(x, y);
        x = x * 2.03 + 11.7;
        y = y * 2.03 + 11.7;
        amp *= 0.5;
    }
    v
}

/// La palette lissée entre ses cases (`y` = 0 : le haut de la pochette).
fn pal(p: &Palette, x: f32, y: f32) -> V3 {
    let (gx, gy) = (x.clamp(0.0, 1.0) * 3.0, y.clamp(0.0, 1.0) * 3.0);
    let (ix, iy) = (gx.min(2.999).floor(), gy.min(2.999).floor());
    let (fx, fy) = (gx - ix, gy - iy);
    let (fx, fy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let at = |dx: usize, dy: usize| p[(iy as usize + dy) * 4 + ix as usize + dx];
    mix3(mix3(at(0, 0), at(1, 0), fx), mix3(at(0, 1), at(1, 1), fx), fy)
}

/// Un point de l'image : `(u, v)` vaut (0, 0) en bas à gauche, comme dans les shaders.
fn shade(kind: &str, u: f32, v: f32, t: f32, e: f32, asp: f32, p: &Palette) -> V3 {
    let c = match kind {
        "aurora" => {
            let mut c = pal(p, 0.5, 0.95).map(|x| x * (0.30 - 0.18 * v));
            for i in 0..4 {
                let fi = i as f32;
                let x = u * asp;
                let wave = (x * (1.5 + fi * 0.7) + t * (0.17 + fi * 0.05) + fi * 2.1).sin() * 0.10 + (x * (3.3 + fi) - t * 0.11).sin() * 0.04;
                let d = v - (0.64 - fi * 0.11 + wave + e * 0.04);
                let curtain = (-d * d * (38.0 + fi * 16.0)).exp();
                let rays = 0.6 + 0.4 * noise(x * 16.0 + fi * 7.0, t * 0.14);
                let col = pal(p, fract(0.12 + fi * 0.24 + t * 0.004), 0.22 + fi * 0.12);
                for k in 0..3 {
                    c[k] += col[k] * curtain * rays * (0.6 + 0.6 * e);
                }
            }
            c
        }
        "liquid" => {
            let (qx, qy) = (u * asp * 1.5, v * 1.5);
            let tt = t * 0.055 + e * 0.15;
            let (wx, wy) = (fbm(qx + tt, qy + tt), fbm(qx + 5.2 - tt, qy + 1.3 - tt));
            let rx = fbm(qx + 3.0 * wx + 1.7 + tt * 1.5, qy + 3.0 * wy + 9.2 + tt * 1.5);
            let ry = fbm(qx + 3.0 * wx + 8.3 - tt * 1.2, qy + 3.0 * wy + 2.8 - tt * 1.2);
            let f = fbm(qx + 3.0 * rx, qy + 3.0 * ry);
            let mut c = pal(p, f * 1.15, ((wx * wx + wy * wy).sqrt() * 0.9).clamp(0.0, 1.0));
            c = mix3(c, pal(p, 0.8, f), smooth(0.4, 0.9, (rx * rx + ry * ry).sqrt()) * 0.5);
            let k = 0.30 + 1.25 * f * f + 0.22 * e;
            c.map(|x| (x * k).max(0.0).powf(0.88) * 1.2)
        }
        "orbs" => {
            let (qx, qy) = ((u - 0.5) * asp, v - 0.5);
            let (mut field, mut acc) = (0.0f32, [0.0f32; 3]);
            for i in 0..6 {
                let fi = i as f32;
                let (cx, cy) = ((t * (0.13 + fi * 0.04) + fi * 1.7).sin() * 0.52 * asp, (t * (0.11 + fi * 0.05) + fi * 2.3).cos() * 0.36);
                let rad = 0.12 + 0.04 * (t * 0.3 + fi).sin() + 0.07 * e;
                let d2 = (qx - cx).powi(2) + (qy - cy).powi(2);
                let f = rad * rad / (d2 + 0.002);
                field += f;
                let col = pal(p, fi / 6.0 + 0.06, 0.25 + 0.5 * fract(fi * 0.37));
                for k in 0..3 {
                    acc[k] += f * col[k];
                }
            }
            let blob = acc.map(|x| x / field.max(0.001) * 1.7);
            let bg = pal(p, 0.5, 0.95).map(|x| x * 0.22);
            let m = smooth(0.5, 1.3, field);
            let mixed = mix3(bg, blob, m);
            [mixed[0] + acc[0] * 0.07, mixed[1] + acc[1] * 0.07, mixed[2] + acc[2] * 0.07]
        }
        "ripples" => {
            let (qx, qy) = ((u - 0.5) * asp, v - 0.5);
            let d = (qx * qx + qy * qy).sqrt();
            let (sx, sy) = (0.42 * (t * 0.2).sin() * asp, 0.22 * (t * 0.17).cos());
            let d2 = ((qx - sx).powi(2) + (qy - sy).powi(2)).sqrt();
            let h = (d * 22.0 - t * 1.6 - e * 5.0).sin() * (-d * 2.4).exp() + 0.8 * (d2 * 30.0 - t * 1.1).sin() * 0.5 * (-d2 * 3.0).exp();
            let base = pal(p, u + 0.04 * h, 1.0 - v + 0.04 * h);
            let glow = pal(p, 0.7, 0.3);
            let lit = h.max(0.0).powi(2) * 1.1;
            let k = 1.25 * (0.45 + 0.9 * h * (0.6 + e));
            [base[0] * k + glow[0] * lit, base[1] * k + glow[1] * lit, base[2] * k + glow[2] * lit]
        }
        // « mesh » : le dégradé de la pochette qui ondule.
        _ => {
            let k = 0.07 + 0.05 * e;
            let x = u + k * ((v * 3.1 + t * 0.23).sin() + 0.5 * (u * 5.3 - t * 0.17).sin());
            let y = v + k * ((u * 2.7 - t * 0.19).cos() + 0.5 * (v * 4.1 + t * 0.29).cos());
            pal(p, x, 1.0 - y).map(|c| c * (0.94 + 0.16 * e))
        }
    };
    // Vignette douce, comme le site.
    let vig = smooth(1.25, 0.35, (((u - 0.5) * 1.1).powi(2) + (v - 0.5).powi(2)).sqrt());
    c.map(|x| x * (0.55 + 0.45 * vig))
}

/// Le fond vivant : la palette du titre (en fondu depuis le précédent), le temps, l'énergie.
pub struct Fond {
    from: Option<Palette>,
    to: Option<Palette>,
    fade: f32,
    born: Instant,
    last: Instant,
    energy: f32,
    pub kind: usize,
}

impl Fond {
    pub fn new() -> Fond {
        let kind = std::env::var("SONA_FOND").ok().and_then(|k| KINDS.iter().position(|(key, _, _)| *key == k)).unwrap_or(0);
        Fond { from: None, to: None, fade: 1.0, born: Instant::now(), last: Instant::now() - std::time::Duration::from_secs(1), energy: 0.0, kind }
    }

    /// Une image du fond, ou `None` : trop tôt (30 images par seconde) ou pas encore de palette.
    /// Avec, en second, le dégradé qui fond le bord de la pochette dans le fond (transparent à gauche, le fond à droite).
    pub fn frame(&mut self, pulse: f32) -> Option<(slint::Image, slint::Image)> {
        if let Some(next) = NEXT.lock().unwrap_or_else(|e| e.into_inner()).take() {
            self.from = self.to.or(Some(next));
            self.to = Some(next);
            self.fade = if self.from == self.to { 1.0 } else { 0.0 };
        }
        let to = self.to?;
        let dt = self.last.elapsed();
        if dt.as_millis() < 33 {
            return None;
        }
        self.last = Instant::now();
        self.fade = (self.fade + dt.as_secs_f32() / 1.4).min(1.0);
        self.energy += (pulse - self.energy) * 0.35;
        let from = self.from.unwrap_or(to);
        let k = smooth(0.0, 1.0, self.fade);
        let mut palette = to;
        for i in 0..16 {
            palette[i] = mix3(from[i], to[i], k);
        }
        let (key, _, width) = KINDS[self.kind % KINDS.len()];
        let height = width * 9 / 16;
        let t = self.born.elapsed().as_secs_f32();
        let asp = 16.0 / 9.0;
        let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
        for (i, px) in buffer.make_mut_slice().iter_mut().enumerate() {
            let (x, y) = ((i as u32 % width) as f32, (i as u32 / width) as f32);
            let c = shade(key, (x + 0.5) / width as f32, 1.0 - (y + 0.5) / height as f32, t, self.energy, asp, &palette);
            // Un grain d'un niveau : sans lui, l'agrandissement du dégradé montre ses paliers de 8 bits.
            let grain = (hash(x, y) - 0.5) * 1.6;
            let level = |v: f32| (v * 255.0 + grain).clamp(0.0, 255.0) as u8;
            *px = Rgba8Pixel { r: level(c[0]), g: level(c[1]), b: level(c[2]), a: 255 };
        }
        // Le dégradé du bord de la pochette : le même fond, lu sur la bande où la pochette finit (de 28 à 56 % de la largeur).
        let (fw, fh) = (64u32, 36u32);
        let mut fade = SharedPixelBuffer::<Rgba8Pixel>::new(fw, fh);
        let source = buffer.as_slice();
        for (i, px) in fade.make_mut_slice().iter_mut().enumerate() {
            let (cx, cy) = (i as u32 % fw, i as u32 / fw);
            let s = cx as f32 / (fw - 1) as f32;
            let x = ((0.28 + 0.28 * s) * (width - 1) as f32).round() as usize;
            let y = ((cy as f32 + 0.5) / fh as f32 * (height - 1) as f32).round() as usize;
            let c = source[y * width as usize + x];
            let alpha = s * s * (3.0 - 2.0 * s);
            *px = Rgba8Pixel { r: (f32::from(c.r) * alpha) as u8, g: (f32::from(c.g) * alpha) as u8, b: (f32::from(c.b) * alpha) as u8, a: (alpha * 255.0) as u8 };
        }
        Some((slint::Image::from_rgba8(buffer), slint::Image::from_rgba8(fade)))
    }

    pub fn name(&self) -> &'static str {
        KINDS[self.kind % KINDS.len()].1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_fond_donne_des_couleurs_finies() {
        let palette: Palette = std::array::from_fn(|i| [i as f32 / 16.0, 0.4, 1.0 - i as f32 / 16.0]);
        for (key, _, _) in KINDS {
            for (u, v) in [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (0.2, 0.9)] {
                let c = shade(key, u, v, 12.0, 0.7, 16.0 / 9.0, &palette);
                assert!(c.iter().all(|x| x.is_finite() && *x >= -0.01 && *x < 4.0), "{key} {u} {v} {c:?}");
            }
        }
    }
}
