/* Les pochettes dessinées et animées en direct (stations, classements, genres, mix) : le pendant de `LivingArt.swift`.
   `<canvas data-art="motif" data-hexes="…">` : `Dessins.watch(racine)` les peint, puis n'anime que ceux qu'on voit.
   Rien ne bouge dans un onglet caché, sous le lecteur plein écran, ni avec « Réduire les animations ». */
"use strict";

const Dessins = (() => {
  const FRAME_MS = 1000 / 30, STILL = 4, MAX_SCALE = 2;
  const calm = matchMedia("(prefers-reduced-motion: reduce)");
  const live = new Set();
  let raf = 0, last = 0;

  const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
  const rgba = (c, a) => `rgba(${c[0]},${c[1]},${c[2]},${Math.max(0, Math.min(1, a)).toFixed(3)})`;
  const { sin, cos, abs, PI, floor, min, max, hypot } = Math;

  function linear(g, x0, y0, x1, y1, ...stops) {
    const grad = g.createLinearGradient(x0, y0, x1, y1);
    stops.forEach((c, i) => grad.addColorStop(i / (stops.length - 1), c));
    return grad;
  }
  const disc = (g, x, y, r) => { g.beginPath(); g.arc(x, y, max(0, r), 0, 2 * PI); };

  // Chaque motif reçoit : le contexte, largeur, hauteur, temps (s), et les couleurs [haut, bas, encre, lueur].
  const MOTIFS = {
    /** Faisceaux qui balaient depuis un coin. */
    beams(g, w, h, t, [, , ink, glow]) {
      const ox = -w * 0.08, oy = h * 1.06, reach = hypot(w, h) * 1.4, count = 10;
      const edge = (i) => -PI / 2 * i / count + 0.05 * sin(t * 0.55 + i * 0.9);
      for (let i = 0; i < count; i++) {
        const light = 0.5 + 0.5 * sin(t * 0.8 - i * 0.75), [a, b] = i % 2 ? [glow, ink] : [ink, glow];
        g.beginPath(); g.moveTo(ox, oy);
        for (const angle of [edge(i), edge(i + 1)]) g.lineTo(ox + reach * cos(angle), oy + reach * sin(angle));
        g.fillStyle = linear(g, ox, oy, w, 0, rgba(a, 0.18 + 0.72 * light), rgba(b, 0.06 + 0.4 * light));
        g.fill();
      }
    },
    /** Ondes qui partent du centre. */
    pulse(g, w, h, t, [, , ink, glow]) {
      const x = w / 2, y = h * 0.42, side = min(w, h), count = 7;
      for (let i = 0; i < count; i++) {
        const p = ((i + t * 0.45) % count) / count;
        disc(g, x, y, side * (0.12 + 0.75 * p));
        g.fillStyle = rgba(i % 2 ? glow : ink, 0.22 * (1 - p)); g.fill();
        g.strokeStyle = `rgba(255,255,255,${0.75 * (1 - p)})`; g.lineWidth = side * 0.012; g.stroke();
      }
      disc(g, x, y, side * (0.105 + 0.012 * sin(t * 2.8))); g.fillStyle = "#fff"; g.fill();
    },
    /** Pétales qui respirent. */
    breath(g, w, h, t, [, , ink]) {
      const side = min(w, h), open = 0.5 + 0.5 * sin(t * 0.75);
      for (let i = 0; i < 8; i++) {
        g.beginPath();
        g.ellipse(w / 2, h * 0.42, side * (0.09 + 0.075 * open), side * (0.3 + 0.09 * open), i * PI / 8 + t * 0.06, 0, 2 * PI);
        g.fillStyle = rgba(ink, 0.1); g.fill();
        g.strokeStyle = rgba(ink, 0.85); g.lineWidth = max(1.2, side * 0.009); g.stroke();
      }
    },
    /** Cœurs qui s'éloignent. */
    heart(g, w, h, t, [, , ink]) {
      const side = min(w, h), count = 6;
      for (let i = count - 1; i >= 0; i--) {
        const p = ((i + t * 0.32) % count) / count, half = side * (0.08 + 0.52 * p);
        g.beginPath();
        for (let s = 0; s <= 48; s++) {
          const a = s / 48 * 2 * PI;
          g.lineTo(w / 2 + half * sin(a) ** 3, h * 0.42 - half / 16 * (13 * cos(a) - 5 * cos(2 * a) - 2 * cos(3 * a) - cos(4 * a)));
        }
        g.closePath();
        g.fillStyle = rgba(ink, 0.16 * (1 - p)); g.fill();
        g.strokeStyle = rgba(ink, 0.95 * (1 - p)); g.lineWidth = side * 0.013; g.lineJoin = "round"; g.stroke();
      }
    },
    /** Soleil qui tourne. */
    sun(g, w, h, t, [, , ink]) {
      const x = w / 2, y = h * 0.42, side = min(w, h);
      g.strokeStyle = rgba(ink, 0.9); g.lineWidth = side * 0.028; g.lineCap = "round";
      for (let i = 0; i < 16; i++) {
        const a = i / 16 * 2 * PI + t * 0.16, near = side * 0.21, far = side * (i % 2 ? 0.32 : 0.4) + side * 0.02 * sin(t * 1.6 + i);
        g.beginPath(); g.moveTo(x + near * cos(a), y + near * sin(a)); g.lineTo(x + far * cos(a), y + far * sin(a)); g.stroke();
      }
      disc(g, x, y, side * 0.15); g.fillStyle = rgba(ink, 1); g.fill();
    },
    /** Égaliseur. */
    bars(g, w, h, t, [, , ink, glow]) {
      const count = 9, gap = w / count;
      for (let i = 0; i < count; i++) {
        const tall = h * (0.1 + 0.46 * abs(sin(t * (1.7 + 0.23 * (i % 4)) + i * 0.8))), y = h * 0.42 - tall / 2;
        g.beginPath(); g.roundRect(gap * (i + 0.2), y, gap * 0.6, tall, gap * 0.3);
        g.fillStyle = linear(g, 0, y, 0, y + tall, rgba(ink, 1), rgba(glow, 1)); g.fill();
      }
    },
    /** Lignes d'eau. */
    waves(g, w, h, t, [, , ink]) {
      const count = 9;
      g.lineWidth = max(1.2, min(w, h) * 0.01);
      for (let i = 0; i < count; i++) {
        const depth = i / (count - 1), base = h * (0.14 + 0.62 * depth), swell = h * 0.035 * (0.5 + 0.5 * sin(t * 0.3 + i));
        g.beginPath();
        for (let s = 0; s <= 40; s++) g.lineTo(w * s / 40, base + swell * sin(s / 40 * 7 + t * (0.5 + 0.35 * depth) + i * 0.7));
        g.strokeStyle = rgba(ink, 0.35 + 0.6 * depth); g.stroke();
      }
    },
    /** Route qui défile. */
    road(g, w, h, t, [, bottom, ink, glow]) {
      const horizon = h * 0.44, r = min(w, h) * 0.2, count = 7;
      disc(g, w / 2, horizon - r * 0.15, r); g.fillStyle = rgba(glow, 1); g.fill();
      g.fillStyle = rgba(bottom, 1); g.fillRect(0, horizon, w, h - horizon);
      g.beginPath(); g.moveTo(w * 0.49, horizon); g.lineTo(w * 0.51, horizon); g.lineTo(w * 1.02, h); g.lineTo(-w * 0.02, h);
      g.fillStyle = "rgba(0,0,0,.45)"; g.fill();
      const y = (p) => horizon + (h - horizon) * p * p;
      for (let i = 0; i < count; i++) {
        const near = ((i + t * 1.1) % count) / count, half = w * 0.022 * near, a = y(near), b = y(near + 0.055);
        g.beginPath(); g.moveTo(w / 2 - half * 0.8, a); g.lineTo(w / 2 + half * 0.8, a); g.lineTo(w / 2 + half, b); g.lineTo(w / 2 - half, b);
        g.fillStyle = rgba(ink, 0.35 + 0.65 * near); g.fill();
      }
    },
    /** Braises qui montent. */
    embers(g, w, h, t, [, , ink, glow]) {
      const side = min(w, h), heat = g.createRadialGradient(w / 2, h * 0.98, 0, w / 2, h * 0.98, h * 1.25 * (0.55 + 0.08 * sin(t * 3.1) + 0.05 * sin(t * 7.3)));
      heat.addColorStop(0, rgba(glow, 0.95)); heat.addColorStop(0.5, rgba(ink, 0.35)); heat.addColorStop(1, rgba(ink, 0));
      g.fillStyle = heat; g.fillRect(0, 0, w, h);
      for (let i = 0; i < 34; i++) {
        // Une suite fixe par braise : place, vitesse et taille ne changent pas d'une image à l'autre.
        const seed = i * 12.9898, place = abs(sin(seed) * 43758.5453) % 1, rise = (t * (0.06 + 0.09 * abs(sin(seed * 1.7))) + place * 3) % 1;
        disc(g, w * (0.12 + 0.76 * place) + w * 0.05 * sin(t * 0.9 + seed), h * (1 - rise), side * (0.006 + 0.012 * abs(cos(seed))) * (1 - 0.5 * rise));
        g.fillStyle = rgba(ink, 0.9 * (1 - rise)); g.fill();
      }
    },
    /** Bandes qui glissent sans fin vers la droite pendant qu'une lumière les traverse. */
    stripes(g, w, h, t, [, , ink, glow]) {
      const count = 9, band = w / count, travel = t * 0.16, slid = floor(travel);
      for (let i = -1; i < count; i++) {
        const light = 0.5 + 0.5 * sin(t * 0.9 - (i - slid) * 0.62);
        g.fillStyle = linear(g, 0, 0, 0, h, rgba(ink, 0.06 + 0.54 * light), rgba(glow, 0.03 + 0.4 * light));
        g.fillRect(band * (i + travel - slid), 0, band + 0.5, h);
      }
    },
  };

  /** Un dégradé maillé : neuf couleurs dont les points dérivent, peintes en tout petit (l'agrandissement les fond). */
  const MESH_W = 24, MESH_H = 32;
  function mesh(canvas, g, t, colors) {
    if (canvas.width !== MESH_W) { canvas.width = MESH_W; canvas.height = MESH_H; }
    const wave = (speed, phase, amount) => sin(t * speed + phase) * amount;
    const points = [[0, 0], [0.5 + wave(0.42, 0, 0.18), 0], [1, 0], [0, 0.5 + wave(0.37, 1.2, 0.18)], [0.5 + wave(0.5, 2.1, 0.22), 0.5 + wave(0.44, 0.7, 0.2)],
      [1, 0.5 + wave(0.4, 3.4, 0.18)], [0, 1], [0.5 + wave(0.35, 4.2, 0.18), 1], [1, 1]];
    const image = g.createImageData(MESH_W, MESH_H), px = image.data;
    for (let y = 0, o = 0; y < MESH_H; y++) {
      for (let x = 0; x < MESH_W; x++, o += 4) {
        let r = 0, v = 0, b = 0, sum = 0;
        for (let i = 0; i < 9; i++) {
          const dx = x / (MESH_W - 1) - points[i][0], dy = y / (MESH_H - 1) - points[i][1], weight = Math.exp(-(dx * dx + dy * dy) * 9);
          r += colors[i][0] * weight; v += colors[i][1] * weight; b += colors[i][2] * weight; sum += weight;
        }
        px[o] = r / sum; px[o + 1] = v / sum; px[o + 2] = b / sum; px[o + 3] = 255;
      }
    }
    g.putImageData(image, 0, 0);
  }

  function paint(canvas, t) {
    const g = canvas.getContext("2d"), motif = canvas.dataset.art;
    const colors = (canvas._colors ||= canvas.dataset.hexes.split(",").map(rgb));
    if (motif === "mesh") return mesh(canvas, g, t, colors);
    const scale = min(MAX_SCALE, devicePixelRatio || 1), w = canvas.clientWidth, h = canvas.clientHeight;
    if (!w || !h) return;
    const W = Math.round(w * scale), H = Math.round(h * scale);
    if (canvas.width !== W || canvas.height !== H) { canvas.width = W; canvas.height = H; }
    g.setTransform(scale, 0, 0, scale, 0, 0);
    g.fillStyle = linear(g, 0, 0, w, h, rgba(colors[0], 1), rgba(colors[1], 1));
    g.fillRect(0, 0, w, h);
    MOTIFS[motif]?.(g, w, h, t, colors);
  }

  const resting = () => document.hidden || calm.matches || state.npOpen;
  function tick(now) {
    raf = 0;
    if (!live.size || resting()) return;
    if (now - last >= FRAME_MS - 4) {
      last = now;
      for (const canvas of live) if (canvas.isConnected) paint(canvas, now / 1000 % 36000); else live.delete(canvas);
    }
    raf = requestAnimationFrame(tick);
  }
  /** Reprend l'animation s'il y a de quoi (retour sur l'onglet, lecteur refermé). */
  function wake() { if (!raf && live.size && !resting()) raf = requestAnimationFrame(tick); }

  const sight = new IntersectionObserver((entries) => {
    for (const { target, isIntersecting } of entries) {
      if (!isIntersecting) { live.delete(target); continue; }
      if (!target._painted) { target._painted = true; paint(target, STILL); }
      if (target.dataset.still === undefined && !calm.matches) live.add(target);
    }
    wake();
  }, { rootMargin: "40px" });

  document.addEventListener("visibilitychange", wake);

  return {
    html: (motif, hexes, { still = false } = {}) => `<canvas class="dessin" data-art="${motif}" data-hexes="${hexes.join()}"${still ? " data-still" : ""} aria-hidden="true"></canvas>`,
    watch(root) { root.querySelectorAll("canvas[data-art]").forEach((c) => sight.observe(c)); },
    wake,
    animated: () => live.size,
  };
})();
