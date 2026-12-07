// L'accueil « v3 » de l'application Windows : grand titre, Sonami, mixes en demi-teinte, écoutés récemment.
// Porté de l'app native (desktop-native/ui/home.slint et la bibliothèque sonami/). Le site garde l'accueil classique.
"use strict";

const accueilTitle = (hour) => hour >= 5 && hour < 12 ? "Ce matin." : hour >= 12 && hour < 18 ? "Cet après-midi." : "Ce soir.";

/** Rend le hero, les mixes et les écoutes ; `top` et `bottom` sont le reste de la page, inchangé. */
function accueilV3({ name, mixes, recent, top, bottom }) {
  const hour = new Date().getHours();
  const made = mixes.filter((m) => m.tracks.length).slice(0, 16)
    .map((m) => ({ ...m, href: `#/mix/${encodeURIComponent(m.id)}`, list: register(m.tracks, m.title) }));
  const first = made[0];
  setTimeout(() => accueilBind(made.length, recent));
  return page(`<div class="v3">
    <header class="v3-hero">
      <canvas class="v3-sonami" aria-hidden="true"></canvas>
      <p class="v3-hello">${hour >= 5 && hour < 18 ? "Bonjour" : "Bonsoir"}${name ? `, ${esc(name)}` : ""}</p>
      <h1 class="v3-title">${accueilTitle(hour)}</h1>
      <div class="v3-actions">
        ${first ? `<button type="button" class="v3-solid" data-play="${first.list}">Lecture</button>` : ""}
        <a class="v3-outline" href="#/party">${icons.headphones} Écoute ensemble</a>
        ${canRecognize() ? `<button type="button" class="v3-outline" data-recognize>${icons.wave} Reconnaître un titre</button>` : ""}
      </div>
    </header>
    ${top}
    <section class="v3-section" id="v3-mixes">
      <div class="v3-head"><h2>Tes mixes</h2><button type="button" class="v3-more" data-v3-more>Voir plus</button></div>
      <div class="v3-grid">${made.map((m, i) => mixCard(m, i)).join("")}</div>
    </section>
    ${recent.length ? `<section class="v3-section">
      <div class="v3-head"><h2>Écoutés récemment</h2>${recent.length > 6 ? `<button type="button" class="v3-more" data-v3-more>Voir plus</button>` : ""}</div>
      <div class="v3-recents">${recent.slice(0, 36).map((t, i) => `<button type="button" class="v3-row" data-recent="${i}">
        <img src="${esc(big(t.cover_url, 120))}" alt="" loading="lazy">
        <span><b>${esc(t.title)}</b><small>${esc(t.artist)}</small></span>
        <time>${t.duration_seconds ? fmt(t.duration_seconds) : ""}</time></button>`).join("")}</div>
    </section>` : ""}
    ${bottom}
  </div>`);
}

function mixCard(m, i) {
  const art = `<span class="v3-art"><img src="${esc(big(m.covers[0], 500))}" alt="" loading="lazy"><b>MIX ${i + 1}</b></span>
    <span class="t">${esc(m.title)}</span><span class="s">${esc(m.subtitle || "")}</span>`;
  return m.href
    ? `<a class="v3-mix" href="${esc(m.href)}">${art}<button type="button" class="play-fab" data-play="${m.list}" aria-label="Lire ${esc(m.title)}">${icons.play}</button></a>`
    : `<button type="button" class="v3-mix" data-play="${m.list}" aria-label="Lire ${esc(m.title)}">${art}</button>`;
}

function accueilBind(count, recent) {
  const root = $(".v3");
  if (!root) return;
  $$("[data-v3-more]", root).forEach((b) => (b.onclick = () => {
    b.textContent = b.closest(".v3-section").classList.toggle("all") ? "Voir moins" : "Voir plus";
  }));
  $$("[data-recent]", root).forEach((b) => (b.onclick = () => playList(recent, +b.dataset.recent, "Écoutés récemment")));
  sonamiStart($(".v3-sonami", root));
  accueilMoreMixes(root, count, recent);
}

/** Le serveur ne fabrique que quelques mixes : les suivants sont les radios des artistes les plus écoutés. */
async function accueilMoreMixes(root, count, recent) {
  const seeds = new Map();
  for (const t of recent) {
    const name = (t.artist || "").split(",")[0].trim();
    if (!name || !t.artist_source_id) continue;
    const key = name.toLowerCase();
    if (!seeds.has(key)) seeds.set(key, { name, path: `/artists/${encodeURIComponent(artistSrc(t))}/${encodeURIComponent(t.artist_source_id)}/radio`, cover: t.cover_url, plays: 0 });
    seeds.get(key).plays++;
  }
  const grid = $(".v3-grid", root);
  const wanted = [...seeds.values()].sort((a, b) => b.plays - a.plays).slice(0, Math.max(0, 8 - count));
  const radios = await Promise.all(wanted.map((s) => api(s.path).then((tracks) => ({ s, tracks })).catch(() => null)));
  for (const r of radios) {
    if (!root.isConnected || !r?.tracks?.length) continue;
    const names = [...new Set(r.tracks.map((t) => (t.artist || "").split(",")[0].trim()))].filter((n) => n && n !== r.s.name).slice(0, 3);
    grid.insertAdjacentHTML("beforeend", mixCard({ title: r.s.name, subtitle: names.length ? `${names.join(", ")} et plus` : "Sa radio", covers: [r.s.cover || r.tracks[0].cover_url], list: register(r.tracks, r.s.name) }, grid.children.length));
    const button = grid.lastElementChild;
    button.onclick = () => { const data = registry.get(button.dataset.play); if (data) playList(data.tracks, 0, data.name); };
  }
  const section = $("#v3-mixes", root);
  if (!grid.children.length) section.remove();
  else if (grid.children.length <= 8) $("[data-v3-more]", section)?.remove();
}

// ── Sonami : un blob de chrome liquide pixelisé ─────────────────────────────
// Mêmes réglages que sonami/src/sim.rs et render.rs. Pas repris : le rangement dans les icônes du menu.

const SONAMI_PIXEL = 8;
const SONAMI_RADII = [6.2, 4.4, 3.8, 3.3, 2.9, 2.5, 2.2, 1.9, 1.6];
const SONAMI_BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

const sonamiRect = (w, h, margin, max) => {
  const mx = Math.min(margin, w / 2), my = Math.min(margin, h / 2);
  const width = Math.min(w - 2 * mx, max);
  return { x: w - mx - width, y: my, w: width, h: h - 2 * my };
};

function sonamiSim(width, height) {
  const home = sonamiRect(width, height, 12, 76), roam = sonamiRect(width, height, 3, 96);
  const at = () => [home.x + home.w / 2, home.y + home.h / 2];
  const balls = SONAMI_RADII.map(() => ({ p: at(), v: [0, 0], free: false, age: 0 }));
  const s = { time: 0, since: 10, pulse: 0, bump: 0, waypoint: at(), next: 0 };
  const random = (a, b) => a + Math.random() * (b - a);
  const spring = (b, target, k, zeta, dt) => {
    const c = 2 * zeta * Math.sqrt(k);
    for (let a = 0; a < 2; a++) { b.v[a] += (k * (target[a] - b.p[a]) - c * b.v[a]) * dt; b.p[a] += b.v[a] * dt; }
  };
  const bounce = (b, area) => [[area.x, area.x + area.w], [area.y, area.y + area.h]].forEach(([low, high], a) => {
    if (b.p[a] < low) { b.p[a] = low; b.v[a] = Math.abs(b.v[a]) * 0.5; }
    else if (b.p[a] > high) { b.p[a] = high; b.v[a] = -Math.abs(b.v[a]) * 0.5; }
  });
  const detach = () => {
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
  const radius = (i) => (SONAMI_RADII[i] + s.pulse * (i ? 0.9 : 2.4) + 0.5 * Math.sin(1.6 * s.time + i)) * 0.85 + (i ? 0 : s.bump * 1.6);
  const substep = (dt, playing, calm) => {
    s.time += dt;
    s.since += dt;
    s.pulse = calm || !playing ? 0 : Math.exp(-5.5 * s.since);
    s.bump *= Math.exp(-3 * dt);
    if (!playing && !calm && Math.random() < 0.05 * dt) detach();
    if (s.time >= s.next) {
      s.waypoint = [home.x + Math.random() * home.w, home.y + Math.random() * home.h];
      s.next = s.time + (calm ? 12 : random(3, 7.5));
    }
    const head = balls[0], tremble = calm ? 0 : 0.6;
    spring(head, [s.waypoint[0] + tremble * Math.sin(s.time * 2.3), s.waypoint[1] + tremble * 0.7 * Math.cos(s.time * 3.1)], calm ? 1.2 : 7, 0.75, dt);
    bounce(head, home);
    for (let i = 1; i < balls.length; i++) {
      const drop = balls[i];
      if (!drop.free) {
        const phase = s.time * 1.2 + i * 1.7, sway = calm ? 0 : 0.9;
        spring(drop, [head.p[0] + sway * Math.cos(phase), head.p[1] + sway * Math.sin(phase)], 70 - 3 * i, 0.5, dt);
        bounce(drop, roam);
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
    kick() { s.since = 0; const draw = Math.random(); for (let n = draw < 0.04 ? 3 : draw < 0.15 ? 1 : 0; n > 0; n--) detach(); },
    step(dt, playing, calm) {
      const total = Math.min(Math.max(dt, 0), 0.25), steps = Math.ceil(total * 120);
      for (let i = 0; i < steps; i++) substep(total / steps, playing, calm);
    },
  };
}

/** Métaballes, reflet d'un décor imaginaire, trame ordonnée : écrit l'image dans `data` (RGBA). */
function sonamiRender(sim, data, width, height) {
  data.fill(0);
  const balls = sim.balls.map((b, i) => [b.p[0], b.p[1], Math.max(0, sim.radius(i)) ** 2]);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      let f = 0, fx = 0, fy = 0;
      for (const [bx, by, r2] of balls) {
        const dx = x + 0.5 - bx, dy = y + 0.5 - by, d = dx * dx + dy * dy + 0.5, q = r2 / d;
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

/** Anime le canvas tant qu'il est dans la page. Pulse sur les basses si le son est analysé, sinon à 120 BPM. */
function sonamiStart(canvas) {
  const ctx = canvas?.getContext("2d");
  if (!ctx) return;
  const calm = matchMedia("(prefers-reduced-motion: reduce)");
  let sim, image, last = performance.now(), floor = 0, lastKick = 0;
  const bins = new Uint8Array(256);
  const frame = (now) => {
    if (!canvas.isConnected) return;
    requestAnimationFrame(frame);
    const dt = (now - last) / 1000;
    last = now;
    const width = Math.floor(canvas.clientWidth / SONAMI_PIXEL), height = Math.floor(canvas.clientHeight / SONAMI_PIXEL);
    if (width < 8 || height < 8) return;
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
      image = ctx.createImageData(width, height);
      sim = sonamiSim(width, height);
    }
    const playing = !audio.paused;
    if (playing && !calm.matches) {
      let kicked;
      if (sound.analyser && sound.ctx?.state === "running") {
        sound.analyser.getByteFrequencyData(bins);
        const bass = (bins[0] + bins[1] + bins[2] + bins[3]) / 1020;
        kicked = bass > floor + 0.08 && bass > 0.4 && now - lastKick > 220;
        floor += (bass - floor) * Math.min(dt * 6, 1);
      } else kicked = now - lastKick >= 500;
      if (kicked) { lastKick = now; sim.kick(); }
    }
    sim.step(dt, playing, calm.matches);
    sonamiRender(sim, image.data, width, height);
    ctx.putImageData(image, 0, 0);
  };
  requestAnimationFrame(frame);
}
