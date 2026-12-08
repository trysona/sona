//! `cargo run --example sonami_demo` : Sonami seule sur fond noir, à 120 BPM.
//! Clic : la ranger en haut à gauche (comme dans la barre latérale), re-clic : la relâcher.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use sonami::{render, texture_size, zones, Audio, Input, Rect, Sim};

slint::slint! {
    #[edition = "1.19"]
    export component Demo inherits Window {
        title: "Sonami";
        preferred-width: 800px;
        preferred-height: 450px;
        background: black;
        in property <image> frame;
        in property <length> frame-width;
        in property <length> frame-height;
        callback toggle();
        Image {
            x: 0;
            y: 0;
            width: root.frame-width;
            height: root.frame-height;
            source: root.frame;
            image-rendering: pixelated;
        }
        TouchArea { clicked => { root.toggle(); } }
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let window = Demo::new()?;
    let docked = Rc::new(Cell::new(false));
    {
        let docked = docked.clone();
        window.on_toggle(move || docked.set(!docked.get()));
    }
    let sim: Rc<RefCell<Option<Sim>>> = Rc::default();
    let mut last = Instant::now();
    let weak = window.as_weak();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(16), move || {
        let Some(window) = weak.upgrade() else { return };
        let dt = std::mem::replace(&mut last, Instant::now()).elapsed().as_secs_f32();
        let size = window.window().size().to_logical(window.window().scale_factor());
        let (w, h) = texture_size(size.width, size.height);
        // Toute la fenêtre est libre ici.
        let (home, roam) = zones(Rect::new(w as f32 * 0.2, h as f32 * 0.2, w as f32 * 0.6, h as f32 * 0.6));
        let mut slot = sim.borrow_mut();
        let sim = slot.get_or_insert_with(|| Sim::new(1, w, h, home));
        sim.resize(w, h);
        let dock = docked.get().then_some([6.0, 6.0]);
        sim.step(dt, &Input { home, roam, dock, audio: Audio::Metronome, reduced_motion: false });
        let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w as u32, h as u32);
        render(sim, buffer.make_mut_bytes());
        window.set_frame(slint::Image::from_rgba8(buffer));
        window.set_frame_width(w as f32 * sonami::PIXEL);
        window.set_frame_height(h as f32 * sonami::PIXEL);
    });
    window.run()
}
