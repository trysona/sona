// Sonami : un blob de chrome liquide pixelisé.
// Sur l'accueil elle vit à droite du titre ; ailleurs elle se range dans l'icône du menu de la page ouverte.
"use strict";

const SONAMI_PIXEL = 8;
const SONAMI_RADII = [6.2, 4.4, 3.8, 3.3, 2.9, 2.5, 2.2, 1.9, 1.6];
const SONAMI_BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

/** Boîte de la tête (marge 12, largeur 76) ou des gouttes (3, 96) dans la place libre, collée à droite. */
const sonamiRect = (free, margin, max) => {
  const mx = Math.min(margin, free.w / 2), my = Math.min(margin, free.h / 2);
  const w = Math.min(free.w - 2 * mx, max);
  return { x: free.x + free.w - mx - w, y: free.y + my, w, h: free.h - 2 * my };
};
const sonamiZones = (free) => ({ home: sonamiRect(free, 12, 76), roam: sonamiRect(free, 3, 96) });

function sonamiSim(start) {
  let home = start.home;
  const at = () => [home.x + home.w / 2, home.y + home.h / 2];
  const balls = SONAMI_RADII.map(() => ({ p: at(), v: [0, 0], free: false, age: 0 }));
  const s = { time: 0, since: 10, pulse: 0, bump: 0, scale: 1, waypoint: at(), next: 0, docked: false, returning: false };
  const random = (a, b) => a + Math.random() * (b - a);
  const inside = (area, p) => p[0] >= area.x - 0.01 && p[0] <= area.x + area.w + 0.01 && p[1] >= area.y - 0.01 && p[1] <= area.y + area.h + 0.01;
  const spring = (b, target, k, zeta, dt) => {
    const c = 2 * zeta * Math.sqrt(k);
    for (let a = 0; a < 2; a++) { b.v[a] += (k * (target[a] - b.p[a]) - c * b.v[a]) * dt; b.p[a] += b.v[a] * dt; }
  };
  const bounce = (b, area) => [[area.x, area.x + area.w], [area.y, area.y + area.h]].forEach(([low, high], a) => {
    if (b.p[a] < low) { b.p[a] = low; b.v[a] = Math.abs(b.v[a]) * 0.5; }
    else if (b.p[a] > high) { b.p[a] = high; b.v[a] = -Math.abs(b.v[a]) * 0.5; }
  });
  const detach = (roam) => {
    const attached = balls.slice(1).filter((b) => !b.free);
    if (!attached.length) return;
    const drop = attached[Math.floor(Math.random() * attached.length)];
    const angle = random(0, 2 * Math.PI), speed = random(22, 40), direction = [Math.cos(angle), Math.sin(angle)];
    for (let a = 0; a < 2; a++) { drop.p[a] = balls[0].p[a] + direction[a] * 2.5; drop.v[a] = balls[0].v[a] + direction[a] * speed; }
    drop.free = true;
    drop.age = 0;
    bounce(drop, roam);
    s.bump = Math.max(s.bump, 0.8);
  };
  const radius = (i) => ((SONAMI_RADII[i] + s.pulse * (i ? 0.9 : 2.4) + 0.5 * Math.sin(1.6 * s.time + i)) * 0.85 + (i ? 0 : s.bump * 1.6)) * s.scale;

  /** Rangement, retour, et accueil qui a bougé (défilement) : Sonami suit d'un bloc. */
  const follow = (input) => {
    const docked = !!input.dock;
    if (docked && !s.docked) balls.forEach((b) => (b.free = false));
    if (!docked && s.docked) { s.returning = true; s.next = 0; }
    s.docked = docked;
    const moved = [input.home.x - home.x, input.home.y - home.y];
    if (!docked && !s.returning && (moved[0] || moved[1])) {
      for (const b of balls) { b.p[0] += moved[0]; b.p[1] += moved[1]; }
      s.waypoint = [s.waypoint[0] + moved[0], s.waypoint[1] + moved[1]];
    }
    home = input.home;
    if (!inside(home, s.waypoint)) s.next = 0;
  };

  const substep = (dt, input) => {
    const { playing, calm, dock, roam } = input;
    s.time += dt;
    s.since += dt;
    s.pulse = calm || !playing ? 0 : Math.exp(-5.5 * s.since);
    s.bump *= Math.exp(-3 * dt);
    s.scale += ((s.docked ? 0.36 : 1) - s.scale) * (1 - Math.exp(-4 * dt));
    if (!playing && !calm && !s.docked && !s.returning && Math.random() < 0.05 * dt) detach(roam);
    const head = balls[0];
    if (dock) spring(head, dock, 140, 0.7, dt);
    else {
      if (s.time >= s.next) {
        s.waypoint = [home.x + Math.random() * home.w, home.y + Math.random() * home.h];
        s.next = s.time + (calm ? 12 : random(3, 7.5));
      }
      const tremble = calm ? 0 : 0.6;
      spring(head, [s.waypoint[0] + tremble * Math.sin(s.time * 2.3), s.waypoint[1] + tremble * 0.7 * Math.cos(s.time * 3.1)], s.returning ? 40 : calm ? 1.2 : 7, 0.75, dt);
      if (s.returning) s.returning = !inside(home, head.p);
      else bounce(head, home);
    }
    for (let i = 1; i < balls.length; i++) {
      const drop = balls[i];
      if (!drop.free) {
        const phase = s.time * 1.2 + i * 1.7, sway = calm ? 0 : 0.9 * s.scale;
        spring(drop, [head.p[0] + sway * Math.cos(phase), head.p[1] + sway * Math.sin(phase)], s.docked ? 120 : 70 - 3 * i, 0.5, dt);
        if (!s.docked && !s.returning) bounce(drop, roam);
        continue;
      }
      const phase = i * 2.1, noise = [Math.sin(s.time * 3.1 + phase), Math.cos(s.time * 2.7 + phase * 1.3)];
      const to = [head.p[0] - drop.p[0], head.p[1] - drop.p[1]], length = Math.max(Math.hypot(...to), 1e-4);
      const swirl = [-to[1] / length, to[0] / length];
      for (let a = 0; a < 2; a++) { drop.v[a] += (to[a] * 4.5 - drop.v[a] * 1.6 + swirl[a] * 6 + noise[a] * 5) * dt; drop.p[a] += drop.v[a] * dt; }
      drop.age += dt;
      bounce(drop, roam);
      const gap = Math.hypot(drop.p[0] - head.p[0], drop.p[1] - head.p[1]);
      if ((gap < 2.8 && Math.hypot(...drop.v) < 14) || (gap < 3.5 && drop.age > 3.5) || drop.age > 9) { drop.free = false; s.bump = Math.max(s.bump, 0.5); }
    }
  };

  return {
    balls,
    radius,
    /** Où est le coin de la fenêtre dans le repère de Sonami, et de combien ce repère a déjà sauté (pour le bonnet). */
    origin: [0, 0],
    moved: [0, 0],
    returning: () => s.returning,
    /** Change de repère (page ↔ fenêtre) : tout glisse d'un bloc, sans élan. */
    shift(dx, dy) {
      for (const b of balls) { b.p[0] += dx; b.p[1] += dy; }
      s.waypoint = [s.waypoint[0] + dx, s.waypoint[1] + dy];
      home = { ...home, x: home.x + dx, y: home.y + dy };
      this.moved = [this.moved[0] + dx, this.moved[1] + dy];
    },
    arrived: (dock) => s.docked && Math.hypot(balls[0].p[0] - dock[0], balls[0].p[1] - dock[1]) < 2 && s.scale < 0.51,
    /** `input` : { home, roam, dock, playing, calm, kicks }. */
    step(dt, input) {
      follow(input);
      if (!input.calm) for (let k = Math.min(input.kicks || 0, 4); k > 0; k--) {
        s.since = 0;
        const draw = Math.random();
        if (!s.docked && !s.returning) for (let n = draw < 0.04 ? 3 : draw < 0.15 ? 1 : 0; n > 0; n--) detach(input.roam);
      }
      const total = Math.min(Math.max(dt, 0), 0.25), steps = Math.ceil(total * 120);
      for (let i = 0; i < steps; i++) substep(total / steps, input);
    },
  };
}

/** Métaballes, reflet d'un décor imaginaire, trame ordonnée : écrit l'image dans `data` (RGBA). */
function sonamiRender(sim, data, width, height) {
  data.fill(0);
  const balls = sim.balls.map((b, i) => [b.p[0], b.p[1], Math.max(0, sim.radius(i)) ** 2]);
  // Loin de tous les centres le champ reste sous 1 : inutile de calculer toute la fenêtre.
  const margin = Math.min(Math.sqrt(balls.reduce((n, b) => n + b[2], 0)), 24) + 1;
  const bound = (axis, limit) => [
    Math.max(0, Math.floor(Math.min(...balls.map((b) => b[axis])) - margin)),
    Math.min(limit, Math.ceil(Math.max(...balls.map((b) => b[axis])) + margin)),
  ];
  const [x0, x1] = bound(0, width), [y0, y1] = bound(1, height);
  const flat = new Float64Array(balls.flat()), size = flat.length;
  for (let y = y0; y < y1; y++) {
    for (let x = x0; x < x1; x++) {
      let f = 0, fx = 0, fy = 0;
      for (let i = 0; i < size; i += 3) {
        const dx = x + 0.5 - flat[i], dy = y + 0.5 - flat[i + 1], d = dx * dx + dy * dy + 0.5, q = flat[i + 2] / d;
        f += q;
        fx -= 2 * q * dx / d;
        fy -= 2 * q * dy / d;
      }
      if (f < 1) continue;
      const z = Math.sqrt(Math.max(1 - 1 / f, 0.0025)), k = 6 / (2 * z * f * f);
      const sx = -fx * k, sy = -fy * k, length = Math.hypot(sx, sy, 1);
      const nx = sx / length, ny = sy / length, nz = 1 / length;
      const rx = 2 * nz * nx, ry = 2 * nz * ny, rz = 2 * nz * nz - 1, u = -ry;
      let v = u > 0.12 ? 0.62 + 0.38 * Math.min((u - 0.12) / 0.6, 1) : u > -0.08 ? 0.06 : 0.2 + 0.3 * Math.max(1 - Math.abs(u + 0.55) / 0.25, 0);
      v += 0.1 * Math.sin(rx * 5 + u * 3);
      v += 0.9 * Math.max(-0.45 * rx - 0.55 * ry + 0.7 * rz, 0) ** 28;
      v *= 0.45 + 0.55 * Math.min(z / 0.35, 1);
      const threshold = (SONAMI_BAYER[(y % 4) * 4 + (x % 4)] + 0.5) / 16;
      const g = Math.min(Math.floor(Math.min(Math.max(v, 0), 1) * 5 + threshold), 5) / 5;
      const at = (y * width + x) * 4;
      data[at] = 10 + 236 * g;
      data[at + 1] = 11 + 238 * g;
      data[at + 2] = 14 + 240 * g;
      data[at + 3] = 255;
    }
  }
}

// ── Les kicks du titre joué ─────────────────────────────────────────────────
// Comme l'app native : le même fichier est relu à côté, les instants des coups de grosse caisse sont notés,
// puis rejoués au rythme de la lecture. Le chemin du son n'est pas touché.

/** Instants (s) des kicks d'un signal déjà filtré dans les basses : énergie au-dessus de 1,5 × la dernière seconde. */
function sonamiKickTimes(samples, rate) {
  const hop = 256, size = 1024, span = Math.round(rate / hop), history = [], times = [];
  let previous = 0, last = -1;
  for (let start = 0; start + size <= samples.length; start += hop) {
    let energy = 0;
    for (let i = start; i < start + size; i++) energy += samples[i] * samples[i];
    energy /= size;
    const average = history.reduce((a, b) => a + b, 0) / (history.length || 1);
    const time = (start + size / 2) / rate;
    if (history.length > span / 4 && energy > 5e-5 && energy > 1.5 * average && energy > previous && time - last >= 0.2) {
      times.push(time);
      last = time;
    }
    previous = energy;
    history.push(energy);
    if (history.length > span) history.shift();
  }
  return times;
}

const sonamiBeats = { src: "", times: null, at: 0 };

async function sonamiAnalyse(src) {
  try {
    const url = /\/stream\//.test(src) ? `${src}&live=false` : src;
    const response = await fetch(url);
    if (!response.ok) return;
    const rate = 22050;
    const file = await new OfflineAudioContext(1, 1, rate).decodeAudioData(await response.arrayBuffer());
    const context = new OfflineAudioContext(1, file.length, rate);
    const source = context.createBufferSource();
    source.buffer = file;
    const low = Object.assign(context.createBiquadFilter(), { type: "lowpass" });
    low.frequency.value = 150;
    source.connect(low).connect(context.destination);
    source.start();
    const filtered = await context.startRendering();
    if (sonamiBeats.src === src) sonamiBeats.times = sonamiKickTimes(filtered.getChannelData(0), rate);
  } catch (e) { console.warn("Kicks indisponibles", e); }
}

/** Adresse d'une piste de CD : app Rust (Tauri) ou app Electron, qui servent le disque chacune à sa façon. */
const isCdUrl = (url) => /^(https:\/\/cdaudio\.localhost\/|app:\/\/sona\/__cd\/)/.test(url || "");

/** CD : pas de relecture du titre entier (le lecteur de disque se battrait avec la lecture), seulement les
 *  secondes juste devant la position, en PCM brut (WAV 44,1 kHz stéréo 16 bits, 176 400 octets par seconde). */
async function sonamiFollowCd(src) {
  const rate = 22050;
  let next = -1, start = 0, kept = [], low1 = 0, low2 = 0;
  const a = 1 - Math.exp((-2 * Math.PI * 150) / rate);
  sonamiBeats.times = [];
  while (sonamiBeats.src === src) {
    const now = audio.currentTime;
    if (next < 0 || now > next || next > now + 20) { next = Math.max(0, Math.floor(now)); start = next; kept = []; }
    if (next > now + 8) { await new Promise((r) => setTimeout(r, 500)); continue; }
    const from = next ? 44 + next * 176400 : 0;
    const response = await fetch(src, { headers: { Range: `bytes=${from}-${from + 2 * 176400 + (next ? 0 : 44) - 1}` } }).catch(() => null);
    if (!response?.ok) return;
    const bytes = await response.arrayBuffer();
    const pcm = new Int16Array(bytes, next ? 0 : 44, Math.floor((bytes.byteLength - (next ? 0 : 44)) / 4) * 2);
    if (!pcm.length) return;
    // Mono, un échantillon sur deux, puis deux passe-bas à 150 Hz.
    for (let i = 0; i + 1 < pcm.length; i += 4) {
      low1 += a * ((pcm[i] + pcm[i + 1]) / 65536 - low1);
      low2 += a * (low1 - low2);
      kept.push(low2);
    }
    const found = sonamiKickTimes(kept, rate).map((t) => start + t);
    const last = sonamiBeats.times.at(-1) ?? -1;
    sonamiBeats.times.push(...found.filter((t) => t > last + 0.2 || t < last - 20));
    sonamiBeats.times.sort((x, y) => x - y);
    next += pcm.length / 2 / 44100;
    // On garde une seconde et demie : la moyenne du détecteur en a besoin au bloc suivant.
    const drop = Math.max(0, kept.length - Math.round(1.5 * rate));
    kept = kept.slice(drop);
    start += drop / rate;
  }
}

/** Kicks tombés depuis le dernier appel ; sans analyse (pas encore prête ou impossible), 120 battements par minute. */
function sonamiKicks(now) {
  if (audio.currentSrc !== sonamiBeats.src) {
    Object.assign(sonamiBeats, { src: audio.currentSrc, times: null, at: 0 });
    if (sonamiBeats.src && !isSilence()) (isCdUrl(sonamiBeats.src) ? sonamiFollowCd : sonamiAnalyse)(sonamiBeats.src);
  }
  const from = sonamiBeats.at, to = sonamiBeats.times ? audio.currentTime : now / 1000;
  sonamiBeats.at = to;
  if (to <= from || to - from > 1) return 0;
  if (!sonamiBeats.times) return Math.floor(to * 2) - Math.floor(from * 2);
  return sonamiBeats.times.filter((t) => t > from && t <= to).length;
}

// ── Dans la fenêtre ─────────────────────────────────────────────────────────

let sonamiCanvas = null;

/** Le rythme des dessins, le même pour Sonami et la neige : la fenêtre n'est recomposée qu'une fois pour les deux.
 *  60 images par seconde au plus, même sur un écran 144 ou 240 Hz ; moins à Noël (hiver.js), et rien entre deux images. */
const sonamiClock = { fps: 60, last: 0, queue: [], waiting: false };
function sonamiNext(draw) {
  const clock = sonamiClock;
  clock.queue.push(draw);
  if (clock.waiting) return;
  clock.waiting = true;
  const run = (now) => {
    if (now - clock.last < 1000 / clock.fps - 4) return requestAnimationFrame(run);
    clock.waiting = false;
    clock.last = now;
    const list = clock.queue;
    clock.queue = [];
    for (const one of list) try { one(now); } catch (e) { console.error(e); }
  };
  const pause = clock.fps < 60 ? clock.last + 1000 / clock.fps - 4 - performance.now() : 0;
  if (pause > 1) setTimeout(() => requestAnimationFrame(run), pause);
  else requestAnimationFrame(run);
}

/** Une seule Sonami pour toute l'application. Sur l'accueil, son dessin est posé dans la page : il défile avec elle, sans
 *  calcul, et reste en haut près du titre. Ailleurs, il est posé dans la fenêtre (sous le menu, au-dessus de la page). */
function sonamiStart() {
  const app = $(".app");
  if (!app) return;
  if (sonamiCanvas?.sonamiApp === app) return; // sa boucle tourne déjà, et la remet en place si la page a été refaite
  const canvas = (sonamiCanvas = document.createElement("canvas"));
  canvas.className = "v3-sonami";
  canvas.setAttribute("aria-hidden", "true");
  canvas.sonamiApp = app;
  app.append(canvas);
  const ctx = canvas.getContext("2d");
  const calm = matchMedia("(prefers-reduced-motion: reduce)");
  let sim, image, area, bottom = 0, held, last = performance.now();
  let hero = null, since = 0, measured = -1e9, arrived = 0, inPage = false, corner = [0, 0], shift = 0;
  const hold = (link) => {
    if (held === link) return;
    held?.classList.remove("holds");
    link?.classList.add("holds");
    held = link;
  };
  /** La place libre près du titre, dans le repère de la page : elle ne dépend pas du défilement. */
  const measure = (content) => {
    const view = content.getBoundingClientRect(), box = hero.getBoundingClientRect(), title = $(".v3-title", hero).getBoundingClientRect();
    const left = Math.max(title.right, box.left + 340) + 16;
    // Le dessin commence juste à gauche d'elle (avec de quoi laisser pendre un bonnet), pas au bord de la page.
    shift = Math.max(0, Math.floor((left - view.left) / SONAMI_PIXEL) - 7) * SONAMI_PIXEL;
    const x = -view.left - shift, y = content.scrollTop - view.top;
    corner = [x, -view.top];
    const free = { x: (left + x) / SONAMI_PIXEL, y: (box.top - 30 + y) / SONAMI_PIXEL, w: (box.right - left) / SONAMI_PIXEL, h: (box.height + 38) / SONAMI_PIXEL };
    if (free.w > 12) { area = sonamiZones(free); bottom = free.y + free.h; }
  };
  const moved = (zone, x, y) => ({ ...zone, x: zone.x + x, y: zone.y + y });
  const frame = (now) => {
    if (!app.isConnected) { if (sonamiCanvas === canvas) sonamiCanvas = null; canvas.remove(); return hold(null); }
    // Mode jeu : plus aucun calcul ni dessin, on repasse voir deux fois par seconde.
    if (look.game) {
      canvas.hidden = true;
      hold(null);
      return setTimeout(() => sonamiNext(frame), 500);
    }
    sonamiNext(frame);
    const dt = (now - last) / 1000;
    last = now;
    const content = $("#content"), found = content && $(".v3-hero", content);
    if (found !== hero) { hero = found; since = now; measured = -1e9; }
    const link = hero ? null : $("#sb .sb-scroll .sb-link.active:has(.sb-ico)");
    // La page bouge en arrivant ; ensuite, quelques mesures par seconde suffisent.
    if (hero && (now - since < 1000 || now - measured > 300)) { measured = now; measure(content); }
    const shown = !!area && !!(hero || link) && !isMobile() && !document.body.classList.contains("np-open");
    canvas.hidden = !shown;
    if (!shown) return hold(null);
    sim ||= sonamiSim(area);
    // Dans la page dès qu'elle est à sa place ; dans la fenêtre pour voler vers le menu et en revenir.
    const wanted = !!hero && !sim.returning();
    const scroll = hero ? content.scrollTop : 0;
    if (wanted !== inPage) {
      // Partie de très bas, elle repart de juste au-dessus de la fenêtre.
      if (inPage) sim.shift(-sim.origin[0], -Math.min(sim.origin[1], sim.balls[0].p[1] + 20));
      else if (sim.placed) sim.shift(corner[0] / SONAMI_PIXEL, (corner[1] + scroll) / SONAMI_PIXEL);
      inPage = wanted;
    }
    sim.placed = true;
    const parent = inPage ? content : app;
    if (canvas.parentNode !== parent) parent.append(canvas);
    canvas.classList.toggle("in-page", inPage);
    const ox = corner[0] / SONAMI_PIXEL, oy = (corner[1] + scroll) / SONAMI_PIXEL;
    sim.origin = inPage ? [ox, oy] : [0, 0];
    // Accueil défilé : elle est restée en haut, hors de vue. Rien à calculer.
    if (inPage && oy > bottom + 4) return hold(null);
    const icon = link?.querySelector(".sb-ico").getBoundingClientRect();
    const dock = icon ? [(icon.left + icon.width / 2) / SONAMI_PIXEL, (icon.top + icon.height / 2) / SONAMI_PIXEL] : null;
    const resting = !!dock && sim.arrived(dock);
    arrived = resting ? arrived || now : 0;
    // Le dessin ne couvre que ce qu'il faut : le haut de la page, ou le coin du menu une fois rangée.
    let width = Math.ceil(innerWidth / SONAMI_PIXEL), height = Math.ceil(innerHeight / SONAMI_PIXEL);
    if (inPage) { width = Math.max(1, Math.floor((content.clientWidth - shift) / SONAMI_PIXEL)); height = Math.min(height, Math.ceil(bottom) + 6); }
    else if (resting && now - arrived > 2500) { width = Math.min(width, Math.ceil(dock[0]) + 8); height = Math.min(height, Math.ceil(dock[1]) + 8); }
    const side = inPage ? `${shift}px` : "0px";
    if (canvas.style.left !== side) canvas.style.left = side;
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
      canvas.style.width = `${width * SONAMI_PIXEL}px`;
      canvas.style.height = `${height * SONAMI_PIXEL}px`;
      image = ctx.createImageData(width, height);
    }
    const playing = !audio.paused;
    const kicks = playing ? sonamiKicks(now) : 0;
    const zone = inPage || !hero ? area : { home: moved(area.home, -ox, -oy), roam: moved(area.roam, -ox, -oy) };
    sim.step(dt, { ...zone, dock, playing, calm: calm.matches, kicks });
    hold(resting ? link : null);
    sonamiRender(sim, image.data, width, height);
    ctx.putImageData(image, 0, 0);
  };
  sonamiNext(frame);
}
