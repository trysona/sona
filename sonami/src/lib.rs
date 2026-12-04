//! Sonami : un blob de chrome liquide pixelisé, sans visage, en niveaux de gris.
//! Bibliothèque pure (aucune interface) : [`Sim`] simule, [`render`] écrit une image RGBA basse
//! résolution, [`KickDetector`] repère les coups de grosse caisse dans le son joué.
//!
//! Toutes les coordonnées sont en pixels de la texture (largeur de la fenêtre / [`PIXEL`]).

#![forbid(unsafe_code)]

mod kick;
mod render;
mod sim;

pub use kick::KickDetector;
pub use render::render;
pub use sim::{zones, Audio, Ball, Input, Rect, Sim};

/// Côté d'un pixel de Sonami, en pixels de l'interface.
pub const PIXEL: f32 = 8.0;

/// Taille de la texture pour une fenêtre donnée (arrondie au-dessus : les pixels restent carrés).
pub fn texture_size(window_width: f32, window_height: f32) -> (usize, usize) {
    let side = |v: f32| (v.max(PIXEL) / PIXEL).ceil() as usize;
    (side(window_width), side(window_height))
}
