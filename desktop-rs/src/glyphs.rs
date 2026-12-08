//! Petites icônes (lecture, pause, suivant, précédent, cœur) pour la barre des
//! tâches et la zone de notification, dessinées en mémoire (port de glyphs.js).

type Poly = Vec<(f32, f32)>;

/// Cœur (courbe classique), centré dans le carré 24 × 24, à l'échelle `k`.
fn heart(k: f32) -> Poly {
    (0..64)
        .map(|i| {
            let t = i as f32 / 64.0 * std::f32::consts::TAU;
            let x = 16.0 * t.sin().powi(3);
            let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
            (12.0 + x * 0.62 * k, 11.8 - y * 0.62 * k - (1.0 - k) * 0.9)
        })
        .collect()
}

fn inside(poly: &Poly, x: f32, y: f32) -> bool {
    let mut hit = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let ((xi, yi), (xj, yj)) = (poly[i], poly[j]);
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            hit = !hit;
        }
        j = i;
    }
    hit
}

/// Image RGBA de `px` × `px` : blanche sur thème sombre, noire sur thème clair.
pub fn glyph(name: &str, px: u32, light: bool) -> Vec<u8> {
    let polys: Vec<Poly> = match name {
        "play" => vec![vec![(8.0, 4.5), (19.5, 12.0), (8.0, 19.5)]],
        "pause" => vec![
            vec![(6.0, 4.5), (10.0, 4.5), (10.0, 19.5), (6.0, 19.5)],
            vec![(14.0, 4.5), (18.0, 4.5), (18.0, 19.5), (14.0, 19.5)],
        ],
        "next" => vec![vec![(3.0, 6.0), (11.5, 12.0), (3.0, 18.0)], vec![(11.5, 6.0), (20.0, 12.0), (11.5, 18.0)]],
        "previous" => vec![vec![(21.0, 6.0), (12.5, 12.0), (21.0, 18.0)], vec![(12.5, 6.0), (4.0, 12.0), (12.5, 18.0)]],
        _ => vec![heart(1.0)],
    };
    // Cœur vide : l'intérieur d'un cœur plus petit est retiré.
    let hole = (name == "heartOutline").then(|| heart(0.66));
    const SS: u32 = 4; // suréchantillonnage : bords lissés
    let mut out = Vec::with_capacity((px * px * 4) as usize);
    for y in 0..px {
        for x in 0..px {
            let mut covered = 0;
            for sy in 0..SS {
                for sx in 0..SS {
                    let u = (x as f32 + (sx as f32 + 0.5) / SS as f32) / px as f32 * 24.0;
                    let v = (y as f32 + (sy as f32 + 0.5) / SS as f32) / px as f32 * 24.0;
                    if polys.iter().any(|p| inside(p, u, v)) && !hole.as_ref().is_some_and(|h| inside(h, u, v)) {
                        covered += 1;
                    }
                }
            }
            let alpha = (covered * 255 + SS * SS / 2) / (SS * SS);
            let c = if light { 0 } else { 255 };
            out.extend_from_slice(&[c, c, c, alpha as u8]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::glyph;

    #[test]
    fn centre_plein_coin_vide() {
        let play = glyph("play", 32, false);
        assert_eq!(play.len(), 32 * 32 * 4);
        assert_eq!(play[(16 * 32 + 16) * 4 + 3], 255);
        assert_eq!(play[3], 0);
        assert_eq!(glyph("heartOutline", 32, false)[(16 * 32 + 16) * 4 + 3], 0);
        assert_eq!(glyph("heart", 32, false)[(16 * 32 + 16) * 4 + 3], 255);
    }
}
