//! Sonami dans la fenêtre : lit la mise en page à chaque image, fait vivre la simulation, donne l'image.

use std::time::{Duration, Instant};

use slint::{ComponentHandle, SharedPixelBuffer};
use sonami::{render, texture_size, zones, Audio, Input, Rect, Sim, PIXEL};

use crate::beat::Beats;
use crate::MainWindow;

/// 60 images par seconde, ou 30 sur demande (`SONA_30FPS`) et sur Android.
pub fn frame_time() -> Duration {
    let slow = cfg!(target_os = "android") || std::env::var_os("SONA_30FPS").is_some();
    Duration::from_micros(if slow { 33_333 } else { 16_667 })
}

/// Windows demande-t-il de réduire les animations (Accessibilité › Effets d'animation) ?
pub fn reduced_motion() -> bool {
    windows::UI::ViewManagement::UISettings::new().and_then(|s| s.AnimationsEnabled()).is_ok_and(|enabled| !enabled)
}

pub struct Pet {
    sim: Option<Sim>,
    beats: Beats,
    handle: tokio::runtime::Handle,
    last: Instant,
    reduced: bool,
    checked: Instant,
    /// Dernière boîte connue de l'accueil (hors de l'accueil, la mise en page ne la donne plus).
    area: Option<(Rect, Rect)>,
}

impl Pet {
    pub fn new(beats: Beats, handle: tokio::runtime::Handle) -> Pet {
        Pet { sim: None, beats, handle, last: Instant::now(), reduced: reduced_motion(), checked: Instant::now(), area: None }
    }

    /// `position` : où en est la lecture, en secondes.
    pub fn tick(&mut self, ui: &MainWindow, playing: bool, position: f64) {
        let dt = std::mem::replace(&mut self.last, Instant::now()).elapsed().as_secs_f32();
        // Relevés même en pause d'affichage : à la reprise, pas de rafale de vieux kicks.
        let kicks = self.beats.take(position);
        let tab = ui.get_tab();
        let docked = !tab.is_empty();
        let shown = ui.get_logged_in() && !ui.get_mobile() && (docked || ui.get_page() == "home") && !ui.get_big() && ui.window().is_visible() && !ui.window().is_minimized();
        if ui.get_sonami_visible() != shown {
            ui.set_sonami_visible(shown);
        }
        if !shown {
            return; // en pause
        }
        if playing {
            self.beats.wake(&self.handle);
        }
        if self.checked.elapsed() > Duration::from_secs(2) {
            self.reduced = reduced_motion();
            self.checked = Instant::now();
        }
        let size = ui.window().size().to_logical(ui.window().scale_factor());
        let (width, height) = texture_size(size.width, size.height);
        if !docked {
            let free = Rect::new(
                ui.get_free_left() / PIXEL,
                ui.get_free_top() / PIXEL,
                (ui.get_free_right() - ui.get_free_left()) / PIXEL,
                (ui.get_free_bottom() - ui.get_free_top()) / PIXEL,
            );
            if free.w > 1.0 && free.h > 1.0 {
                self.area = Some(zones(free));
            }
        }
        let Some((home, roam)) = self.area else { return };
        let dock = docked.then(|| [ui.get_dock_x() / PIXEL, ui.get_dock_y() / PIXEL]);
        let audio = match (playing, kicks) {
            (false, _) => Audio::Paused,
            (true, Some(count)) => Audio::Onsets(count),
            (true, None) => Audio::Metronome,
        };
        let sim = self.sim.get_or_insert_with(|| {
            let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
            Sim::new(seed, width, height, home)
        });
        sim.resize(width, height);
        sim.step(dt, &Input { home, roam, dock, audio, reduced_motion: self.reduced });
        let mut buffer = SharedPixelBuffer::<slint::Rgba8Pixel>::new(width as u32, height as u32);
        render(sim, buffer.make_mut_bytes());
        ui.set_sonami(slint::Image::from_rgba8(buffer));
        ui.set_sonami_width(width as f32 * PIXEL);
        ui.set_sonami_height(height as f32 * PIXEL);
        let arrived = dock.is_some_and(|d| sim.settled_in(d));
        if ui.get_sonami_arrived() != arrived {
            ui.set_sonami_arrived(arrived);
        }
    }
}
