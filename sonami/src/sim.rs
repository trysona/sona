//! La vie de Sonami : une tête qui flâne, huit gouttes qui font sa masse, s'en détachent sur les
//! kicks et reviennent se fondre, et le rangement dans une icône.

use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

// ── Réglages ────────────────────────────────────────────────────────────

/// Nombre de boules : la tête (0) et huit gouttes.
pub const N: usize = 9;
/// Rayons de base, en pixels de texture.
pub const RADII: [f32; N] = [6.2, 4.4, 3.8, 3.3, 2.9, 2.5, 2.2, 1.9, 1.6];
/// Facteur appliqué à tous les rayons.
pub const RADIUS_SCALE: f32 = 0.85;

/// Tête : raideur et amortissement du ressort vers son point de passage.
pub const HEAD_K: f32 = 7.0;
pub const HEAD_ZETA: f32 = 0.75;
/// Délai entre deux points de passage, en secondes.
pub const WAYPOINT_MIN: f32 = 3.0;
pub const WAYPOINT_MAX: f32 = 7.5;
/// Tremblement de la cible.
pub const TREMBLE: f32 = 0.6;

/// Gouttes attachées : raideur `GOUTTE_K - GOUTTE_K_PAS * i`, amortissement, décalage vivant.
pub const DROP_K: f32 = 70.0;
pub const DROP_K_STEP: f32 = 3.0;
pub const DROP_ZETA: f32 = 0.5;
pub const DROP_SWAY: f32 = 0.9;

/// Chances, à chaque temps, de détacher trois gouttes ou une seule.
pub const DETACH_THREE: f32 = 0.04;
pub const DETACH_ONE: f32 = 0.11;
/// En pause : détachements par seconde.
pub const DETACH_PAUSED: f32 = 0.05;
/// Départ d'une goutte : distance à la tête et vitesse.
pub const DETACH_DISTANCE: f32 = 2.5;
pub const DETACH_SPEED_MIN: f32 = 22.0;
pub const DETACH_SPEED_MAX: f32 = 40.0;

/// Goutte libre : rappel, frottement, spirale, bruit, rebond.
pub const FREE_PULL: f32 = 4.5;
pub const FREE_DRAG: f32 = 1.6;
pub const FREE_SWIRL: f32 = 6.0;
pub const FREE_NOISE: f32 = 5.0;
pub const BOUNCE: f32 = 0.5;

/// Recollage.
pub const MERGE_DIST: f32 = 2.8;
pub const MERGE_SPEED: f32 = 14.0;
pub const MERGE_LATE_DIST: f32 = 3.5;
pub const MERGE_LATE_AGE: f32 = 3.5;
pub const MERGE_MAX_AGE: f32 = 9.0;

/// Gonflement de la tête au détachement et à la fusion, et sa décroissance.
pub const BUMP_DETACH: f32 = 0.8;
pub const BUMP_MERGE: f32 = 0.5;
pub const BUMP_DECAY: f32 = 3.0;
pub const BUMP_RADIUS: f32 = 1.6;

/// Pulsation de kick : décroissance, et ce qu'elle ajoute aux rayons.
pub const PULSE_DECAY: f32 = 5.5;
pub const PULSE_HEAD: f32 = 2.4;
pub const PULSE_DROP: f32 = 0.9;
/// Respiration : amplitude et vitesse.
pub const BREATH: f32 = 0.5;
pub const BREATH_SPEED: f32 = 1.6;

/// Tempo sans analyse du son.
pub const METRONOME_BPM: f32 = 120.0;

/// Rangée dans une icône : taille, ressorts.
pub const DOCK_SCALE: f32 = 0.36;
pub const DOCK_HEAD_K: f32 = 140.0;
pub const DOCK_HEAD_ZETA: f32 = 0.7;
pub const DOCK_DROP_K: f32 = 120.0;
/// Vitesse du changement de taille.
const SCALE_RATE: f32 = 4.0;
/// Retour d'une icône vers l'accueil.
const RETURN_K: f32 = 40.0;

/// Réduction des animations : tête très molle, points de passage rares.
const CALM_K: f32 = 1.2;
const CALM_WAYPOINT: f32 = 12.0;

/// Pas de calcul maximal (les pas plus longs sont découpés).
const SUBSTEP: f32 = 1.0 / 120.0;
/// Au-delà (fenêtre longtemps figée), on ne rattrape pas le temps perdu.
const MAX_STEP: f32 = 0.25;

/// Boîte de la tête et boîte des gouttes libres à partir de la place libre de l'accueil.
/// La tête reste à `HEAD_MARGIN` des bords (son rayon visible), les gouttes à `DROP_MARGIN`.
pub fn zones(free: Rect) -> (Rect, Rect) {
    // Le blob entier (masse et pulsation comprises) fait une douzaine de pixels de rayon.
    const HEAD_MARGIN: f32 = 12.0;
    const DROP_MARGIN: f32 = 3.0;
    const HEAD_WIDTH: f32 = 76.0;
    const ROAM_WIDTH: f32 = 96.0;
    // Collée à droite : au-delà de la largeur utile, la place en trop reste au titre.
    let right = |r: Rect, max: f32| if r.w > max { Rect { x: r.x + r.w - max, w: max, ..r } } else { r };
    let roam = right(free.inset(DROP_MARGIN), ROAM_WIDTH);
    let head = right(free.inset(HEAD_MARGIN), HEAD_WIDTH);
    (head, roam)
}

// ── Types ───────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w: w.max(0.0), h: h.max(0.0) }
    }

    /// Rétrécie de `m` de chaque côté ; trop petite, elle se réduit à son axe central.
    pub fn inset(self, m: f32) -> Rect {
        let (mx, my) = (m.min(self.w / 2.0), m.min(self.h / 2.0));
        Rect { x: self.x + mx, y: self.y + my, w: self.w - 2.0 * mx, h: self.h - 2.0 * my }
    }

    pub fn center(&self) -> [f32; 2] {
        [self.x + self.w / 2.0, self.y + self.h / 2.0]
    }

    pub fn contains(&self, p: [f32; 2], slack: f32) -> bool {
        p[0] >= self.x - slack && p[0] <= self.x + self.w + slack && p[1] >= self.y - slack && p[1] <= self.y + self.h + slack
    }
}

/// Ce qu'on entend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audio {
    Paused,
    /// Lecture analysée : nombre de kicks depuis le pas précédent.
    Onsets(u32),
    /// Lecture sans analyse (ou démo) : tempo fixe.
    Metronome,
}

#[derive(Clone, Copy, Debug)]
pub struct Input {
    /// Boîte de la tête sur l'accueil.
    pub home: Rect,
    /// Boîte des gouttes libres.
    pub roam: Rect,
    /// Centre de l'icône où se ranger (relu à chaque image), ou rien : sur l'accueil.
    pub dock: Option<[f32; 2]>,
    pub audio: Audio,
    /// L'utilisateur demande moins d'animations.
    pub reduced_motion: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Ball {
    pub p: [f32; 2],
    pub v: [f32; 2],
    /// Détachée de la masse.
    pub free: bool,
    /// Secondes depuis le détachement.
    pub age: f32,
}

pub struct Sim {
    width: usize,
    height: usize,
    rng: ChaCha8Rng,
    balls: [Ball; N],
    time: f32,
    since_kick: f32,
    pulse: f32,
    bump: f32,
    scale: f32,
    waypoint: [f32; 2],
    next_waypoint: f32,
    metronome: f32,
    home: Rect,
    docked: bool,
    /// Revient d'une icône : pas encore rentrée dans sa boîte.
    returning: bool,
}

fn spring(ball: &mut Ball, target: [f32; 2], k: f32, zeta: f32, dt: f32) {
    let c = 2.0 * zeta * k.sqrt();
    for a in 0..2 {
        ball.v[a] += (k * (target[a] - ball.p[a]) - c * ball.v[a]) * dt;
        ball.p[a] += ball.v[a] * dt;
    }
}

fn bounce(ball: &mut Ball, area: Rect) {
    let limits = [(area.x, area.x + area.w), (area.y, area.y + area.h)];
    for (a, (low, high)) in limits.into_iter().enumerate() {
        if ball.p[a] < low {
            ball.p[a] = low;
            ball.v[a] = ball.v[a].abs() * BOUNCE;
        } else if ball.p[a] > high {
            ball.p[a] = high;
            ball.v[a] = -ball.v[a].abs() * BOUNCE;
        }
    }
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl Sim {
    /// `width` × `height` : la texture. Sonami naît au milieu de `home`.
    pub fn new(seed: u64, width: usize, height: usize, home: Rect) -> Sim {
        let center = home.center();
        let ball = Ball { p: center, ..Ball::default() };
        Sim {
            width: width.max(1),
            height: height.max(1),
            rng: ChaCha8Rng::seed_from_u64(seed),
            balls: [ball; N],
            time: 0.0,
            since_kick: 10.0,
            pulse: 0.0,
            bump: 0.0,
            scale: 1.0,
            waypoint: center,
            next_waypoint: 0.0,
            metronome: 0.0,
            home,
            docked: false,
            returning: false,
        }
    }

    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    /// La fenêtre a changé de taille.
    pub fn resize(&mut self, width: usize, height: usize) {
        self.width = width.max(1);
        self.height = height.max(1);
    }

    pub fn balls(&self) -> &[Ball; N] {
        &self.balls
    }

    pub fn free_drops(&self) -> usize {
        self.balls.iter().skip(1).filter(|b| b.free).count()
    }

    pub fn pulse(&self) -> f32 {
        self.pulse
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Arrivée dans l'icône (c'est le moment de passer celle-ci en noir).
    pub fn settled_in(&self, dock: [f32; 2]) -> bool {
        self.docked && distance(self.balls[0].p, dock) < 2.0 && self.scale < DOCK_SCALE + 0.15
    }

    /// Rayon de la boule `i` à cet instant.
    pub fn radius(&self, i: usize) -> f32 {
        let pulse = self.pulse * if i == 0 { PULSE_HEAD } else { PULSE_DROP };
        let breath = BREATH * (BREATH_SPEED * self.time + i as f32).sin();
        let bump = if i == 0 { self.bump * BUMP_RADIUS } else { 0.0 };
        ((RADII[i] + pulse + breath) * RADIUS_SCALE + bump) * self.scale
    }

    pub fn step(&mut self, dt: f32, input: &Input) {
        let dt = if dt.is_finite() { dt.clamp(0.0, MAX_STEP) } else { 0.0 };
        self.follow(input);
        let mut kicks = match input.audio {
            Audio::Onsets(n) => n.min(4),
            _ => 0,
        };
        let steps = (dt / SUBSTEP).ceil() as usize;
        if steps == 0 {
            return;
        }
        let h = dt / steps as f32;
        for _ in 0..steps {
            if input.audio == Audio::Metronome {
                self.metronome += h;
                let beat = 60.0 / METRONOME_BPM;
                if self.metronome >= beat {
                    self.metronome -= beat;
                    kicks += 1;
                }
            }
            for _ in 0..std::mem::take(&mut kicks) {
                self.kick(input);
            }
            self.substep(h, input);
        }
    }

    /// Changements d'état entre deux images : rangement, retour, et accueil qui a bougé (défilement).
    fn follow(&mut self, input: &Input) {
        let docked = input.dock.is_some();
        if docked && !self.docked {
            // Toutes les gouttes se réabsorbent.
            for drop in self.balls.iter_mut() {
                drop.free = false;
            }
        }
        if !docked && self.docked {
            self.returning = true;
            self.next_waypoint = 0.0;
        }
        self.docked = docked;
        // L'accueil défile : Sonami suit d'un bloc, sans jamais traîner sur les mixes.
        let moved = [input.home.x - self.home.x, input.home.y - self.home.y];
        if !docked && !self.returning && moved != [0.0, 0.0] {
            for ball in self.balls.iter_mut() {
                ball.p[0] += moved[0];
                ball.p[1] += moved[1];
            }
            self.waypoint[0] += moved[0];
            self.waypoint[1] += moved[1];
        }
        if !input.home.contains(self.waypoint, 0.01) {
            self.next_waypoint = 0.0;
        }
        self.home = input.home;
    }

    fn kick(&mut self, input: &Input) {
        if input.reduced_motion {
            return;
        }
        self.since_kick = 0.0;
        if self.docked || self.returning {
            return;
        }
        let draw: f32 = self.rng.gen();
        let count = if draw < DETACH_THREE {
            3
        } else if draw < DETACH_THREE + DETACH_ONE {
            1
        } else {
            0
        };
        for _ in 0..count {
            self.detach(input.roam);
        }
    }

    fn detach(&mut self, roam: Rect) {
        let attached: Vec<usize> = (1..N).filter(|&i| !self.balls[i].free).collect();
        if attached.is_empty() {
            return;
        }
        let i = attached[self.rng.gen_range(0..attached.len())];
        let angle = self.rng.gen_range(0.0..std::f32::consts::TAU);
        let speed = self.rng.gen_range(DETACH_SPEED_MIN..DETACH_SPEED_MAX);
        let direction = [angle.cos(), angle.sin()];
        let head = self.balls[0];
        let drop = &mut self.balls[i];
        for a in 0..2 {
            drop.p[a] = head.p[a] + direction[a] * DETACH_DISTANCE;
            drop.v[a] = head.v[a] + direction[a] * speed;
        }
        drop.free = true;
        drop.age = 0.0;
        bounce(drop, roam);
        self.bump = self.bump.max(BUMP_DETACH);
    }

    fn substep(&mut self, dt: f32, input: &Input) {
        self.time += dt;
        self.since_kick += dt;
        let calm = input.reduced_motion;
        self.pulse = if calm || input.audio == Audio::Paused { 0.0 } else { (-PULSE_DECAY * self.since_kick).exp() };
        self.bump *= (-BUMP_DECAY * dt).exp();
        let wanted = if self.docked { DOCK_SCALE } else { 1.0 };
        self.scale += (wanted - self.scale) * (1.0 - (-SCALE_RATE * dt).exp());

        if input.audio == Audio::Paused && !calm && !self.docked && !self.returning && self.rng.gen::<f32>() < DETACH_PAUSED * dt {
            self.detach(input.roam);
        }
        self.head(dt, input);
        let head = self.balls[0];
        for i in 1..N {
            if self.balls[i].free {
                self.free_drop(i, head, dt, input.roam);
                continue;
            }
            let phase = self.time * 1.2 + i as f32 * 1.7;
            let sway = if calm { 0.0 } else { DROP_SWAY * self.scale };
            let target = [head.p[0] + sway * phase.cos(), head.p[1] + sway * phase.sin()];
            let k = if self.docked { DOCK_DROP_K } else { DROP_K - DROP_K_STEP * i as f32 };
            spring(&mut self.balls[i], target, k, DROP_ZETA, dt);
            if !self.docked && !self.returning {
                bounce(&mut self.balls[i], input.roam);
            }
        }
    }

    fn head(&mut self, dt: f32, input: &Input) {
        if let Some(dock) = input.dock {
            spring(&mut self.balls[0], dock, DOCK_HEAD_K, DOCK_HEAD_ZETA, dt);
            return;
        }
        let calm = input.reduced_motion;
        if self.time >= self.next_waypoint {
            let home = input.home;
            self.waypoint = [home.x + self.rng.gen::<f32>() * home.w, home.y + self.rng.gen::<f32>() * home.h];
            self.next_waypoint = self.time + if calm { CALM_WAYPOINT } else { self.rng.gen_range(WAYPOINT_MIN..WAYPOINT_MAX) };
        }
        let tremble = if calm { 0.0 } else { TREMBLE };
        let target = [self.waypoint[0] + tremble * (self.time * 2.3).sin(), self.waypoint[1] + tremble * 0.7 * (self.time * 3.1).cos()];
        let k = if self.returning {
            RETURN_K
        } else if calm {
            CALM_K
        } else {
            HEAD_K
        };
        spring(&mut self.balls[0], target, k, HEAD_ZETA, dt);
        if self.returning {
            self.returning = !input.home.contains(self.balls[0].p, 0.0);
        } else {
            bounce(&mut self.balls[0], input.home);
        }
    }

    fn free_drop(&mut self, i: usize, head: Ball, dt: f32, roam: Rect) {
        let phase = i as f32 * 2.1;
        let noise = [(self.time * 3.1 + phase).sin(), (self.time * 2.7 + phase * 1.3).cos()];
        let drop = &mut self.balls[i];
        let to_head = [head.p[0] - drop.p[0], head.p[1] - drop.p[1]];
        let length = to_head[0].hypot(to_head[1]).max(1e-4);
        let swirl = [-to_head[1] / length, to_head[0] / length];
        for a in 0..2 {
            let acceleration = to_head[a] * FREE_PULL - drop.v[a] * FREE_DRAG + swirl[a] * FREE_SWIRL + noise[a] * FREE_NOISE;
            drop.v[a] += acceleration * dt;
            drop.p[a] += drop.v[a] * dt;
        }
        drop.age += dt;
        bounce(drop, roam);
        let gap = distance(drop.p, head.p);
        let speed = drop.v[0].hypot(drop.v[1]);
        if (gap < MERGE_DIST && speed < MERGE_SPEED) || (gap < MERGE_LATE_DIST && drop.age > MERGE_LATE_AGE) || drop.age > MERGE_MAX_AGE {
            drop.free = false;
            self.bump = self.bump.max(BUMP_MERGE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(audio: Audio) -> Input {
        let (home, roam) = zones(Rect::new(95.0, 2.0, 104.0, 38.0));
        Input { home, roam, dock: None, audio, reduced_motion: false }
    }

    fn finite(sim: &Sim) -> bool {
        sim.balls().iter().all(|b| b.p.iter().chain(b.v.iter()).all(|v| v.is_finite())) && (0..N).all(|i| sim.radius(i).is_finite())
    }

    #[test]
    fn dix_minutes_sans_nan_ni_sortie() {
        let i = input(Audio::Metronome);
        let mut sim = Sim::new(7, 200, 113, i.home);
        let mut detached = 0;
        for frame in 0..(10 * 60 * 60) {
            let paused = (frame / 900) % 4 == 3;
            let i = if paused { input(Audio::Paused) } else { i };
            sim.step(1.0 / 60.0, &i);
            assert!(finite(&sim), "image {frame}");
            assert!(i.home.contains(sim.balls()[0].p, 0.01), "tête hors boîte, image {frame}");
            assert!(sim.balls().iter().all(|b| i.roam.contains(b.p, 0.01)), "goutte hors boîte, image {frame}");
            assert_eq!(sim.balls().len(), N);
            detached += usize::from(sim.free_drops() > 0);
        }
        assert!(detached > 100, "des gouttes se détachent vraiment");
    }

    #[test]
    fn une_goutte_libre_revient_toujours() {
        let i = input(Audio::Paused);
        let mut sim = Sim::new(3, 200, 113, i.home);
        sim.detach(i.roam);
        assert_eq!(sim.free_drops(), 1);
        let mut quiet = i;
        quiet.reduced_motion = true;
        for _ in 0..((MERGE_MAX_AGE + 0.5) * 60.0) as usize {
            sim.step(1.0 / 60.0, &quiet);
        }
        assert_eq!(sim.free_drops(), 0);
    }

    #[test]
    fn se_range_dans_l_icone_puis_revient() {
        let mut i = input(Audio::Metronome);
        let mut sim = Sim::new(5, 200, 113, i.home);
        let dock = [4.0, 14.0];
        i.dock = Some(dock);
        for _ in 0..180 {
            sim.step(1.0 / 60.0, &i);
        }
        assert!(sim.settled_in(dock));
        assert_eq!(sim.free_drops(), 0);
        assert!((sim.scale() - DOCK_SCALE).abs() < 0.01);
        i.dock = None;
        for _ in 0..360 {
            sim.step(1.0 / 60.0, &i);
        }
        assert!(i.home.contains(sim.balls()[0].p, 0.01));
        assert!(sim.scale() > 0.99);
    }

    #[test]
    fn suit_le_defilement_d_un_bloc() {
        let i = input(Audio::Paused);
        let mut sim = Sim::new(9, 200, 113, i.home);
        sim.step(1.0, &i);
        let before = sim.balls()[0].p;
        let mut scrolled = i;
        scrolled.home.y -= 20.0;
        scrolled.roam.y -= 20.0;
        sim.step(0.0, &scrolled);
        assert!((sim.balls()[0].p[1] - (before[1] - 20.0)).abs() < 1e-3);
    }

    #[test]
    fn sans_animations_ni_kick_ni_goutte() {
        let mut i = input(Audio::Metronome);
        i.reduced_motion = true;
        let mut sim = Sim::new(11, 200, 113, i.home);
        for _ in 0..3600 {
            sim.step(1.0 / 60.0, &i);
            assert_eq!(sim.pulse(), 0.0);
            assert_eq!(sim.free_drops(), 0);
        }
    }

    #[test]
    fn zones_sur_la_reference() {
        let (home, roam) = zones(Rect::new(95.0, 2.0, 102.0, 38.0));
        assert!(roam.x >= 95.0 && roam.x + roam.w <= 197.0);
        assert!(home.x >= roam.x && home.h <= roam.h);
        let (tiny, _) = zones(Rect::new(0.0, 0.0, 4.0, 4.0));
        assert_eq!((tiny.w, tiny.h), (0.0, 0.0));
    }
}
