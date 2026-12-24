/* L'hiver de Sona, les 24 et 25 décembre seulement : neige en pixels sur toute l'app, guirlande, et le bonnet de Sonami,
   avec une vraie physique. Un seul fichier, à charger juste après sonami.js ; en dehors des dates, il ne fait rien.
   Pour essayer avant : ajouter ?hiver à l'adresse. Rien ne tourne en mode jeu, ni fenêtre cachée. */
"use strict";

const HIVER = {
  dates: (d) => d.getMonth() === 11 && (d.getDate() === 24 || d.getDate() === 25),
  actif: (d = new Date()) => /[?&]hiver\b/.test(location.search) || HIVER.dates(d),
  rouge: [[52, 4, 10], [104, 8, 16], [158, 14, 22], [206, 24, 30], [236, 52, 50], [255, 120, 104]],
  fourrure: [[92, 98, 112], [140, 146, 160], [184, 189, 200], [220, 224, 231], [243, 245, 249], [255, 255, 255]],
  neige: [[58, 70, 94], [96, 112, 142], [142, 158, 186], [190, 203, 224], [226, 234, 246], [255, 255, 255]],
};
const hiverHasard = (n) => { const s = Math.sin(n * 127.1 + 311.7) * 43758.5453; return s - Math.floor(s); };
/** Une couleur de la palette, tramée comme le chrome de Sonami. */
const hiverTrame = (palette, x, y, v) => palette[Math.min(5, Math.floor(Math.min(Math.max(v, 0), 1) * 5 + (SONAMI_BAYER[(y & 3) * 4 + (x & 3)] + 0.5) / 16))];

// ── Le bonnet : un tissu accroché à la tête, un pompon lourd au bout ────────

const BONNET = { noeuds: 7, segment: 0.44, pesanteur: 200, chute: 110, raideur: [0, 0, 0.1, 0.034, 0.011, 0.003, 0], penche: -0.2, glissade: 0.66 };
const bonnetNeuf = () => ({ tete: null, vite: [0, 0], haut: 0, vh: 0, angle: BONNET.penche, tour: 0, tasse: 0, glisse: 0, chaine: null, cote: 1 });

/** Avance la physique de `dt` secondes. `tete` : centre du corps ; `coup` : un coup de basse ; `glisse` : 0 posé, 1 sur le visage. */
function bonnetAvance(b, dt, tete, R, { coup = false, glisse = 0 } = {}) {
  if (!b.tete) b.tete = [...tete];
  const vite = [(tete[0] - b.tete[0]) / dt, (tete[1] - b.tete[1]) / dt], dv = [vite[0] - b.vite[0], vite[1] - b.vite[1]];
  const n = Math.max(1, Math.round(dt * 240)), h = dt / n, depuis = b.tete;
  if (coup) { b.vh += 24; b.cote = -b.cote; b.tour += 3.2 * b.cote; }
  if (b.glisse > 0.9 && glisse < 0.5) { b.vh = 62; b.tour += 7; b.glisse = 0; }  // il le renvoie en l'air d'un coup
  for (let i = 1; i <= n; i++) {
    const cx = depuis[0] + (tete[0] - depuis[0]) * (i / n), cy = depuis[1] + (tete[1] - depuis[1]) * (i / n);
    // le bonnet est posé, pas collé : si la tête retombe plus vite que lui, il décolle, puis rebondit
    b.vh += -BONNET.chute * h + Math.max(-60, Math.min(60, dv[1])) / n;
    b.haut += b.vh * h;
    if (b.haut <= 0) { b.haut = 0; if (b.vh < -9) { b.tasse = Math.min(1, -b.vh / 55); b.vh *= -0.34; } else b.vh = Math.max(0, b.vh); }
    if (b.haut > 1.5 * R) { b.haut = 1.5 * R; b.vh = Math.min(0, b.vh); }
    b.tasse *= Math.exp(-9 * h);
    b.glisse += (glisse - b.glisse) * (1 - Math.exp(-7 * h));
    b.tour += (-62 * (b.angle - BONNET.penche + 0.22 * b.glisse) - 4.6 * b.tour) * h - 0.035 * Math.max(-60, Math.min(60, dv[0])) / n;
    b.angle = Math.max(-0.95, Math.min(0.75, b.angle + b.tour * h));
    // le tissu (Verlet) : deux nœuds tenus par le bord, les autres libres, de plus en plus mous
    const cos = Math.cos(b.angle), sin = Math.sin(b.angle), by = cy - b.haut + b.glisse * BONNET.glissade * R, L = BONNET.segment * R;
    const tenu = [[cx + 0.98 * R * sin, by - 0.98 * R * cos], [cx + (1.42 - 0.35 * b.tasse) * R * sin - 0.05 * R * cos, by - (1.42 - 0.35 * b.tasse) * R * cos - 0.05 * R * sin]];
    if (!b.chaine) b.chaine = Array.from({ length: BONNET.noeuds }, (_, k) => { const p = k < 2 ? tenu[k] : [tenu[1][0] + (k - 1) * L * 0.75, tenu[1][1] - L * 0.4 + (k - 2) * L * 0.4]; return { p: [...p], o: [...p] }; });
    const c = b.chaine;
    for (let k = 0; k < c.length; k++) {
      const m = c[k];
      if (k < 2) { m.o = m.p; m.p = tenu[k]; continue; }
      for (let a = 0; a < 2; a++) { const v = (m.p[a] - m.o[a]) * (1 - 1.5 * h); m.o[a] = m.p[a]; m.p[a] += Math.max(-2, Math.min(2, v)) + (a ? BONNET.pesanteur * h * h : 0); }
    }
    for (let tours = 0; tours < 5; tours++) for (let k = 2; k < c.length; k++) {
      const p = c[k - 1].p, q = c[k].p, avant = c[k - 2].p;
      if (BONNET.raideur[k] && !tours) { // le tissu voudrait continuer sa courbe vers la droite
        const d = Math.atan2(p[1] - avant[1], p[0] - avant[0]) + 0.42, f = BONNET.raideur[k];
        q[0] += (p[0] + Math.cos(d) * L - q[0]) * f; q[1] += (p[1] + Math.sin(d) * L - q[1]) * f;
      }
      const dx = q[0] - p[0], dy = q[1] - p[1], l = Math.sqrt(dx * dx + dy * dy) || 1e-4, e = (l - L) / l, part = k === 2 ? 1 : k === c.length - 1 ? 0.4 : 0.5;
      q[0] -= dx * e * part; q[1] -= dy * e * part;
      if (k > 2) { p[0] += dx * e * (1 - part); p[1] += dy * e * (1 - part); }
      if (k > 2) { // il cogne sur la tête, il ne la traverse pas
        const hx = q[0] - cx, hy = q[1] - cy, t = Math.sqrt(hx * hx + hy * hy) || 1e-4, bord = R * (k === c.length - 1 ? 1.26 : 1.12);
        if (t < bord) { q[0] = cx + (hx / t) * bord; q[1] = cy + (hy / t) * bord; }
      }
    }
  }
  b.tete = [...tete];
  b.vite = vite;
}

/** La tête change de repère (de la page à la fenêtre) : le bonnet suit d'un bloc, sans élan. */
function bonnetDeplace(b, dx, dy) {
  if (b.tete) b.tete = [b.tete[0] + dx, b.tete[1] + dy];
  for (const m of b.chaine || []) { m.p = [m.p[0] + dx, m.p[1] + dy]; m.o = [m.o[0] + dx, m.o[1] + dy]; }
}

/** Dessine le bonnet dans une image RGBA, avec la trame de Sonami. (cx, cy) : centre de la tête, R : son rayon. */
function bonnetDessine(b, data, width, height, cx, cy, R) {
  if (!b.chaine) return;
  const cos = Math.cos(b.angle), sin = Math.sin(b.angle), dx = cx - b.tete[0], dy = cy - b.tete[1];
  const hy = cy - b.haut + b.glisse * BONNET.glissade * R, large = 1 + 0.12 * b.tasse;
  const sur = (x, y) => [cx + (x * large * cos - y * sin) * R, hy + (x * large * sin + y * cos) * R];
  const N = b.chaine.map((m) => [m.p[0] + dx, m.p[1] + dy]), tissu = [];
  for (let i = 0; i <= 34; i++) {
    const t = i / 34, f = t * (N.length - 1), k = Math.min(N.length - 2, Math.floor(f)), u = f - k, p = [N[Math.max(0, k - 1)], N[k], N[k + 1], N[Math.min(N.length - 1, k + 2)]];
    const s = (a) => 0.5 * (2 * p[1][a] + (p[2][a] - p[0][a]) * u + (2 * p[0][a] - 5 * p[1][a] + 4 * p[2][a] - p[3][a]) * u * u + (3 * p[1][a] - p[0][a] - 3 * p[2][a] + p[3][a]) * u ** 3);
    tissu.push([s(0), s(1), R * large * (0.12 + 0.6 * (1 - t) ** 1.15), t]);
  }
  const bord = Array.from({ length: 23 }, (_, i) => { const a = (i / 22) * 2 - 1, [x, y] = sur(a * 0.8, -0.8 + 0.17 * (1 - a * a)); return [x, y, R * (0.215 - 0.03 * a * a)]; });
  const bout = N[N.length - 1], pompon = [[bout[0], bout[1], R * 0.3]];
  const tous = [...tissu, ...bord, ...pompon], borne = (a, s) => s * Math.max(...tous.map((o) => s * o[a] + o[2] * 1.2));
  const x0 = Math.max(0, Math.floor(borne(0, -1))), x1 = Math.min(width, Math.ceil(borne(0, 1))), y0 = Math.max(0, Math.floor(borne(1, -1))), y1 = Math.min(height, Math.ceil(borne(1, 1)));
  // Appelé pour chaque pixel : ni objet ni tableau créé, le résultat reste dans `vu`.
  const plat = (liste) => { const f = new Float64Array(liste.length * 4); liste.forEach((o, i) => f.set([o[0], o[1], o[2], o[3] ?? 0], i * 4)); return f; };
  const fTissu = plat(tissu), fBord = plat(bord), fPompon = plat(pompon), vu = { nx: 0, ny: 0, nz: 0, t: 0 };
  const relief = (f, x, y, poil = 0, debut = 0) => {
    let best = 0, at = -1;
    for (let i = debut * 4; i < f.length; i += 4) {
      const ex = x - f[i], ey = y - f[i + 1], r = f[i + 2] * (1 + poil), z2 = r * r - ex * ex - ey * ey;
      if (z2 > best) { best = z2; at = i; }
    }
    if (at < 0) return false;
    const r = f[at + 2] * (1 + poil);
    vu.nx = (x - f[at]) / r; vu.ny = (y - f[at + 1]) / r; vu.nz = Math.sqrt(best) / r; vu.t = f[at + 3];
    return true;
  };
  const peindre = (x, y, palette, v) => { const c = hiverTrame(palette, x, y, v), at = (y * width + x) * 4; data[at] = c[0]; data[at + 1] = c[1]; data[at + 2] = c[2]; data[at + 3] = 255; };
  const grain = (x, y) => (hiverHasard(x * 7.3 + y * 57.7) - 0.5) * 0.24;
  for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) {
    const mx = x + 0.5, my = y + 0.5;
    const poil = grain(x - Math.round(cx), y - Math.round(hy));
    if (relief(fPompon, mx, my, 0.8 * grain(x - Math.round(bout[0]), y - Math.round(bout[1]))) || relief(fBord, mx, my, poil)) {
      peindre(x, y, HIVER.fourrure, 0.5 + 0.5 * (-0.45 * vu.nx - 0.72 * vu.ny + 0.35 * vu.nz) + 0.9 * poil);
      continue;
    }
    // sous le bord, c'est la tête : le tissu s'arrête là (sauf la pointe, qui peut pendre sur le côté)
    const lx = (mx - cx) * cos + (my - hy) * sin, ly = (my - hy) * cos - (mx - cx) * sin;
    if (ly > -0.72 * R && Math.abs(lx) < 0.95 * R) continue;
    if (!relief(fTissu, mx, my, 0, ly > -0.72 * R ? 16 : 0)) continue;
    const { nx, ny, nz, t } = vu;
    const jour = Math.max(0, -0.52 * nx - 0.5 * ny + 0.68 * nz), ombre = relief(fBord, mx, my + R * 0.2) ? 0.24 : 0;
    peindre(x, y, HIVER.rouge, 0.12 + 0.72 * jour + 0.09 * Math.sin(t * 26 + nx * 2.4) - ombre + 0.45 * jour ** 14);
  }
}

// ── Dans l'app ──────────────────────────────────────────────────────────────

const hiver = { en: false, neige: null, decor: null, souris: { x: -999, y: -999, vx: 0, vy: 0, quand: 0 }, kicks: 0, battu: -9, niveau: 0 };
const HIVER_PIXEL = 4;
const LAMPES = ["#ff5246", "#ffd34d", "#5fd38a", "#6fb4ff"];

const HIVER_STYLE = `
canvas.hv-neige { position: fixed; inset: 0 auto auto 0; z-index: 28; image-rendering: pixelated; pointer-events: none; }
html:where(.hiver:not(.pnl, .gtavi, .archive)).desktop { --canvas: #070a12; --bg: #070a12; --bg-elevated: #10151f; --fill: #0f1420; --fill-strong: #1a2130; --hairline: #1f2738; --g-tint: #070a12; --text-2: #94a0b5; --text-3: #6d788d; }
html.hiver :is(.v3-hero, .home-head) { position: relative; isolation: isolate; }
canvas.hv-decor { position: absolute; z-index: -1; image-rendering: pixelated; pointer-events: none; }
html.hiver .v3-art::before { inset: 0; border-radius: 6px; background: var(--hv-neige) repeat-x 0 0 / 256px 20px, linear-gradient(transparent 50%, rgb(0 0 0 / 0.6)); image-rendering: pixelated; }
html.hiver .card:not(.round) .art-wrap::before { content: ""; position: absolute; z-index: 1; inset: 0 0 auto; height: 20px; opacity: 1; background: var(--hv-neige) repeat-x 0 0 / 256px 20px; image-rendering: pixelated; pointer-events: none; }
html.hiver .v3-mix:nth-child(2n) .v3-art::before, html.hiver .card:nth-child(2n) .art-wrap::before { background-position-x: -92px; }
html.hiver .v3-mix:nth-child(3n) .v3-art::before, html.hiver .card:nth-child(3n) .art-wrap::before { background-position-x: -176px; }
html.hiver.desktop .topbar::before { animation-play-state: paused !important; } html.hiver.desktop .v3-back:not(.blur) { animation-play-state: running, paused !important; } /* sans fin et à la cadence de l'écran : elles faisaient tout redessiner sous la neige */
html:where(.hiver:not(.pnl, .gtavi, .archive)).desktop .topbar .lcd .progress .fill { background: repeating-linear-gradient(115deg, #e02a2c 0 6px, #f6f7fa 6px 12px); }`;

/** Une bande de neige posée sur le haut d'une pochette, en pixels, dessinée une seule fois. */
function hiverCorniche() {
  const c = document.createElement("canvas");
  c.width = 64; c.height = 5;
  const g = c.getContext("2d");
  for (let x = 0; x < 64; x++) {
    const a = (x / 64) * Math.PI * 2, h = 2.3 + 0.9 * Math.sin(a * 3 + 1) + 0.8 * Math.sin(a * 7) + (hiverHasard(x) > 0.9 ? 1.4 : 0);
    for (let y = 0; y < h; y++) { g.fillStyle = `rgb(${hiverTrame(HIVER.neige, x, y, 1 - (y / h) * 0.42)})`; g.fillRect(x, y, 1, 1); }
  }
  return `url(${c.toDataURL()})`;
}

/** Le paysage derrière le titre : lune, collines, sapins dont les lampes clignotent, une maison allumée. */
function hiverDecor(hero, temps) {
  let c = hero.querySelector(".hv-decor");
  if (!c) { c = document.createElement("canvas"); c.className = "hv-decor"; c.setAttribute("aria-hidden", "true"); hero.append(c); }
  if (!c.fond || temps - c.mesure > 0.5) {
    c.mesure = temps;
    const contenu = hero.closest("#content, .content") || document.body, cadre = contenu.getBoundingClientRect(), box = hero.getBoundingClientRect();
    const l = Math.ceil(cadre.width / HIVER_PIXEL), h = Math.ceil((box.height + 76) / HIVER_PIXEL);
    if (l < 10 || h < 10) return;
    if (c.width !== l || c.height !== h) {
      c.width = l; c.height = h;
      Object.assign(c.style, { left: `${cadre.left - box.left}px`, top: "-40px", width: `${l * HIVER_PIXEL}px`, height: `${h * HIVER_PIXEL}px` });
      c.fond = null;
    }
    const g = c.getContext("2d");
    if (!c.fond) {
      const im = g.createImageData(l, h), d = im.data, lampes = [], grand = h > 58;
      const NUIT = [[9, 13, 24], [16, 23, 40], [26, 36, 60], [40, 54, 86], [66, 84, 122], [118, 138, 178]], ARBRE = [[8, 16, 22], [12, 28, 32], [18, 44, 44], [28, 64, 58], [70, 104, 110], [176, 198, 222]];
      const mettre = (x, y, col) => { x = Math.round(x); y = Math.round(y); if (x < 0 || y < 0 || x >= l || y >= h) return; const i = (y * l + x) * 4; d[i] = col[0]; d[i + 1] = col[1]; d[i + 2] = col[2]; d[i + 3] = 255; };
      const trame = (x, y) => (SONAMI_BAYER[(y & 3) * 4 + (x & 3)] + 0.5) / 16;
      const loin = (x) => h * 0.7 - (x / l) * h * 0.14 + 3 * Math.sin(x * 0.05) + 2 * Math.sin(x * 0.021 + 2), pres = (x) => h * 0.86 - (x / l) * h * 0.1 + 2.4 * Math.sin(x * 0.034 + 4) + 1.2 * Math.sin(x * 0.09);
      for (let i = 0; i < l * 0.35; i++) mettre(hiverHasard(i) * l, hiverHasard(i + 500) * h * 0.55, NUIT[2 + Math.floor(hiverHasard(i + 90) * 3.5)]);
      if (grand) { const lx = l * 0.93, ly = h * 0.3, lr = 8;
      for (let y = -lr; y <= lr; y++) for (let x = -lr; x <= lr; x++) if (x * x + y * y < lr * lr && (x + 4) ** 2 + (y + 2) ** 2 > 42) mettre(lx + x, ly + y, hiverTrame(HIVER.neige, x + 64, y + 64, 0.86)); }
      const sapin = (x0, base, t, vif) => {
        for (let y = 0; y < t; y++) { const p = y / t, etage = (p * 4) % 1, w = t * 0.4 * (0.12 + 0.62 * p + 0.3 * etage * p); for (let x = -Math.round(w); x <= w; x++) mettre(x0 + x, base - t + y, hiverTrame(ARBRE, x0 + x + 256, y, (etage < 0.26 && x < w * 0.5 ? 0.8 : 0.36) * vif - (x / (w + 1)) * 0.18)); }
        for (let y = 0; y < 2; y++) for (let x = -1; x <= 1; x++) mettre(x0 + x, base + y, [40, 26, 24]);
      };
      const decorer = (x0, base, t) => { for (let n = 0; n < t * 0.7; n++) { const p = 0.2 + 0.75 * hiverHasard(n + x0), w = t * 0.28 * p; lampes.push([Math.round(x0 + (hiverHasard(n * 3 + x0) * 2 - 1) * w), Math.round(base - t + p * t), n % 4]); } };
      const sol = (f, a, b) => { for (let x = 0; x < l; x++) for (let y = Math.round(f(x)); y < h; y++) { const p = (y - f(x)) / (h - f(x)); if ((h - y) / (h * 0.13) < trame(x, y)) continue; mettre(x, y, hiverTrame(NUIT, x, y, a - (a - b) * Math.min(1, p * 2.2) + (y - f(x) < 1.5 ? 0.16 : 0))); } };
      sol(loin, 0.42, 0.16);
      for (let x = 6; x < l; x += 9 + hiverHasard(x) * 16) { if (x > l * 0.34 || hiverHasard(x + 3) > 0.6) sapin(Math.round(x), Math.round(loin(x)) + 2, 9 + Math.round(hiverHasard(x + 1) * 8 * (0.4 + x / l)), 0.62); }
      // la maison, sa fenêtre allumée (pas dans les en-têtes étroits du site : les boutons sont devant)
      const boutons = hero.querySelector(".v3-actions")?.lastElementChild?.getBoundingClientRect().right ?? 0;
      const mx = Math.round(Math.max(l * 0.56, (boutons - cadre.left) / HIVER_PIXEL + 16)), my = Math.round(pres(mx)) + 2;
      if (grand) for (let y = 0; y < 13; y++) for (let x = -10; x <= 10; x++) mettre(mx + x, my - y, hiverTrame(NUIT, mx + x, my - y, 0.12 + (x < 0 ? 0.1 : 0)));
      if (grand) for (let y = 0; y < 9; y++) for (let x = -13 + y; x <= 13 - y; x++) mettre(mx + x, my - 13 - y, hiverTrame(HIVER.neige, mx + x, y + 40, 0.72 - x * 0.012));
      if (grand) for (const fx of [-6, 3]) for (let y = 0; y < 5; y++) for (let x = 0; x < 4; x++) mettre(mx + fx + x, my - 9 + y, x === 2 || y === 2 ? [120, 66, 24] : [255, 200, 96]);
      sol(pres, 0.8, 0.22);
      for (const [p, t] of grand ? [[(mx + 24) / l, 22], [0.8, 32], [0.985, 26]] : [[0.985, 20]]) { const x = Math.round(l * p), b = Math.round(pres(x)) + 2; sapin(x, b, Math.min(t, Math.round(h * 0.45)), 1); decorer(x, b, Math.min(t, Math.round(h * 0.45))); }
      c.fond = im; c.lampes = lampes; c.maison = grand ? [mx + 6, my - 20] : null;
      c.style.opacity = grand ? 1 : 0.6;
      g.putImageData(im, 0, 0);
      // seule la partie qui bouge (lampes, fumée) est redessinée ensuite
      const xs = lampes.map((p) => p[0]), ys = lampes.map((p) => p[1]);
      if (c.maison) { xs.push(c.maison[0] - 3, c.maison[0] + 11); ys.push(c.maison[1] - 17, c.maison[1] + 4); }
      const x0 = Math.max(0, Math.min(...xs) - 2), y0 = Math.max(0, Math.min(...ys) - 2);
      c.vif = [x0, y0, Math.min(l, Math.max(...xs) + 3) - x0, Math.min(h, Math.max(...ys) + 3) - y0];
    }
  }
  const g = c.getContext("2d");
  g.putImageData(c.fond, 0, 0, ...c.vif);
  const tic = Math.floor(temps * 1.6), fort = temps - hiver.battu < 0.14;
  for (const [x, y, n] of c.lampes) { if (!fort && (n + tic) % 4 === 0) continue; g.fillStyle = LAMPES[n]; g.fillRect(x, y, 1, 1); if (fort || (n + tic) % 4 === 2) { g.globalAlpha = 0.28; g.fillRect(x - 1, y - 1, 3, 3); g.globalAlpha = 1; } }
  g.fillStyle = "#66748f"; // la fumée
  if (c.maison) for (let i = 0; i < 7; i++) { const a = (temps * 0.35 + i / 7) % 1; g.globalAlpha = 0.6 * (1 - a); const s = 1 + Math.round(a * 2); g.fillRect(Math.round(c.maison[0] + Math.sin(a * 5 + i) * 2 + a * 5), Math.round(c.maison[1] - a * 16), s, s); }
  g.globalAlpha = 1;
}

const HIVER_TAS = 7;
/** Le tas de neige posé sur le lecteur, en une seule image : les bosses s'affaissent, la souris creuse. */
function hiverTas(g, bande, tas, l, de, a, sx, creuse) {
  if (bande?.width !== l) bande = g.createImageData(l, HIVER_TAS);
  const d = bande.data;
  d.fill(0);
  for (let x = de; x < a; x++) {
    tas[x] += ((tas[Math.max(0, x - 1)] + tas[Math.min(l - 1, x + 1)]) / 2 - tas[x]) * 0.15;
    if (creuse && Math.abs(x - sx) < 5) tas[x] *= 0.41;
    const k = Math.min(HIVER_TAS, Math.round(tas[x] * Math.min(1, (x - de + 1) / 5, (a - x) / 5)));
    for (let y = 0; y < k; y++) { const c = hiverTrame(HIVER.neige, x, y, 0.98 - 0.13 * y), at = ((HIVER_TAS - k + y) * l + x) * 4; d[at] = c[0]; d[at + 1] = c[1]; d[at + 2] = c[2]; d[at + 3] = 255; }
  }
  return bande;
}

/** La neige : elle tombe devant toute l'app, la souris la bouscule, et elle s'entasse sur le lecteur. */
function hiverNeige() {
  const c = document.createElement("canvas"), g = c.getContext("2d");
  c.className = "hv-neige";
  c.setAttribute("aria-hidden", "true");
  const doux = matchMedia("(prefers-reduced-motion: reduce)");
  let flocons = [], tas = [], bande = null, tasse = 0, niveau = 0, bas = null, de = 0, a = 0, avant = 0, regarde = 0, peint = 0, pas = false;
  const neuf = (y) => { const p = Math.random() ** 1.5; return { x: Math.random() * c.width, y, v: 7 + 17 * p, p, f: Math.random() * 6.28, vx: 0, vy: 0 }; };
  const image = (now) => {
    if (!hiver.en) { c.remove(); $$(".hv-decor").forEach((e) => e.remove()); hiver.neige = null; sonamiClock.fps = 60; return; }
    if (typeof look !== "undefined" && look.game) { c.hidden = true; return setTimeout(() => sonamiNext(image), 500); }
    sonamiNext(image);
    if (document.body.classList.contains("np-open")) { c.hidden = true; return; } // le lecteur plein écran cache tout
    const titre = $(".v3-hero .v3-title");
    if (titre && !titre.dataset.hv) {
      titre.dataset.hv = "1";
      titre.textContent = "Joyeux Noël.";
      // le titre garde au moins la largeur des boutons, pour que Sonami ne vienne pas devant dans une petite fenêtre
      const bouton = $(".v3-hero .v3-actions")?.lastElementChild;
      if (bouton) titre.style.minWidth = `${Math.round(bouton.getBoundingClientRect().right - titre.getBoundingClientRect().left)}px`;
    }
    if (hiver.niveau > 1) { // PC à la peine : plus de neige, le décor reste, immobile
      c.hidden = true;
      const h = $(".v3-hero, .home-head");
      if (h && !h.querySelector(".hv-decor")?.fond) hiverDecor(h, now / 1000);
      return;
    }
    // La neige couvre toute la fenêtre, donc chaque image coûte cher : une sur deux, soit 15 par seconde. Elle avance de
    // pixel en pixel, ça ne se voit pas.
    if ((pas = !pas)) return;
    const dt = Math.min(0.1, (now - avant) / 1000), t = now / 1000;
    avant = now;
    const app = $(".app");
    c.hidden = !app;
    if (!app) return;
    if (c.parentNode !== app) app.append(c);
    const l = Math.ceil(innerWidth / HIVER_PIXEL), h = Math.ceil(innerHeight / HIVER_PIXEL);
    if (c.width !== l || c.height !== h || niveau !== hiver.niveau) {
      niveau = hiver.niveau;
      c.width = l; c.height = h;
      c.style.width = `${l * HIVER_PIXEL}px`; c.style.height = `${h * HIVER_PIXEL}px`;
      const n = Math.round(Math.min(170, (l * h) / 520) / (hiver.niveau ? 2 : 1));
      flocons = Array.from({ length: n }, () => neuf(Math.random() * h));
      tas = new Float32Array(l).fill(0);
      regarde = 0;
      tasse = 0;
    }
    if (now > regarde) { // le lecteur est en bas dans l'app Windows : la neige se pose dessus
      regarde = now + 500;
      const b = $(".topbar")?.getBoundingClientRect(), y = b && b.width > innerWidth * 0.6 && b.top > innerHeight / 2 ? Math.round(b.top / HIVER_PIXEL) : null;
      if (y != null) { const rond = Math.min(24, parseFloat(getComputedStyle($(".topbar")).borderTopLeftRadius) || 0) * 0.7; de = Math.ceil((b.left + rond) / HIVER_PIXEL); a = Math.floor((b.right - rond) / HIVER_PIXEL); }
      if (y !== bas) { bas = y; tasse = 0; for (let x = 0; x < l; x++) tas[x] = 1.6 + Math.sin(x * 0.05) + 0.8 * Math.sin(x * 0.17 + 1); }
    }
    const hero = $(".v3-hero, .home-head");
    if (hero && (now > peint || t - hiver.battu < 0.2) && hero.getBoundingClientRect().bottom > 0) { peint = now + 150; hiverDecor(hero, t); }
    g.clearRect(0, 0, l, h);
    const s = hiver.souris, sx = s.x / HIVER_PIXEL, sy = s.y / HIVER_PIXEL, vent = 2.5 + 2.5 * Math.sin(t * 0.21);
    s.vx *= Math.exp(-8 * dt); s.vy *= Math.exp(-8 * dt);
    if (bas != null && a > de) { // le tas, préparé quelques fois par seconde ; les flocons passent devant
      if (now > tasse) { tasse = now + 130; bande = hiverTas(g, bande, tas, l, de, a, sx, sy > bas - 6 && sy < bas + 2); }
      g.putImageData(bande, 0, bas - HIVER_TAS);
    }
    flocons.forEach((f, i) => {
      if (!doux.matches) {
        const dx = f.x - sx, dy = f.y - sy, d = Math.sqrt(dx * dx + dy * dy);
        if (d < 13) { const k = (1 - d / 13) * dt; f.vx += (s.vx * 5 + dx * 26) * k; f.vy += (s.vy * 5 + dy * 26) * k; }
        f.vx *= Math.exp(-2.2 * dt); f.vy *= Math.exp(-2.2 * dt);
        f.x += (vent * (0.4 + f.p) + Math.sin(t * 1.1 + f.f) * 2.4 + f.vx) * dt;
        f.y += (f.v + f.vy) * dt;
        if (f.x < -2) f.x += l + 3; else if (f.x > l + 1) f.x -= l + 3;
        const x = Math.max(0, Math.min(l - 1, Math.floor(f.x)));
        if (bas != null && x >= de && x < a && f.y > bas - tas[x] && f.y < bas + 6) { for (let k = -2; k <= 2; k++) if (tas[x + k] < 4.4) tas[x + k] += 0.3 / (1 + Math.abs(k)); flocons[i] = neuf(-2); return; }
        if (f.y > h) { flocons[i] = neuf(-2); return; }
      }
      g.globalAlpha = 0.3 + 0.42 * f.p;
      g.fillStyle = f.p > 0.5 ? "#f2f6ff" : "#b9c8e4";
      const c2 = f.p > 0.62 ? 2 : 1;
      g.fillRect(Math.round(f.x), Math.round(f.y), c2, c2);
    });
    g.globalAlpha = 1;
  };
  sonamiNext(image);
  return c;
}

{ // Sonami : son rendu et ses kicks d'origine, avec le bonnet par-dessus
  const dessiner = sonamiRender, compter = sonamiKicks;
  // eslint-disable-next-line no-global-assign
  sonamiKicks = (now) => { const n = compter(now); if (n) { hiver.kicks += n; hiver.battu = now / 1000; } return n; };
  let b = null, quand = 0, rayon = 0, chute = null, prochain = 0, repere = null;
  const calmeVoulu = matchMedia("(prefers-reduced-motion: reduce)");
  // eslint-disable-next-line no-global-assign
  sonamiRender = (sim, data, width, height) => {
    if (!hiver.en) return dessiner(sim, data, width, height);
    const now = performance.now(), dt = Math.min(0.05, (now - quand) / 1000) || 0.016, t = now / 1000, [x, y] = sim.balls[0].p;
    quand = now;
    if (repere && repere !== sim.moved) {
      const dx = sim.moved[0] - repere[0], dy = sim.moved[1] - repere[1];
      if (b) bonnetDeplace(b, dx, dy);
      if (chute) chute.p = [chute.p[0] + dx, chute.p[1] + dy];
    }
    repere = sim.moved;
    // le rayon du corps, lissé : seulement les billes restées collées à la tête
    const mesure = Math.sqrt(sim.balls.reduce((n, o, i) => n + (Math.hypot(o.p[0] - x, o.p[1] - y) < 6 ? Math.max(0, sim.radius(i)) ** 2 : 0), 0));
    rayon += (mesure - rayon) * (rayon ? 1 - Math.exp(-9 * dt) : 1);
    // coiffée, elle est un peu plus petite et descend juste assez pour que le bonnet tienne dans la fenêtre
    const mis = Math.max(0, Math.min(1, (rayon - 4.5) / 1.5)), taille = 1 - 0.14 * mis, R = rayon * taille, bas = Math.max(0, 2.6 * R - y + 2) * mis;
    dessiner({ balls: sim.balls.map((o) => ({ p: [o.p[0], o.p[1] + bas] })), radius: (i) => sim.radius(i) * taille }, data, width, height);
    const coup = hiver.kicks > 0;
    hiver.kicks = 0;
    if (mis > 0.5) {
      if (!b || chute) { b = bonnetNeuf(); b.tete = [x, y + bas]; b.haut = 1.5 * R; chute = null; prochain = t + 6; } // il lui tombe dessus
      const s = hiver.souris, mx = s.x / SONAMI_PIXEL + sim.origin[0], my = s.y / SONAMI_PIXEL + sim.origin[1], calme = calmeVoulu.matches;
      if (Math.hypot(mx - x, my - (y + bas - 1.6 * R)) < 1.5 * R && now - s.quand < 60) { // un coup de souris
        b.tour += Math.max(-3, Math.min(3, s.vx * 0.05)); b.vh += Math.min(9, Math.abs(s.vy) * 0.12 + Math.abs(s.vx) * 0.05);
      }
      if (t > prochain + 1.4) prochain = t + 9 + Math.random() * 12;
      bonnetAvance(b, dt, [x, y + bas], R, { coup, glisse: !calme && t > prochain ? 1 : 0 });
      b.R = R;
      bonnetDessine(b, data, width, height, x, y + bas, R);
    } else if (b) { // elle file se ranger dans le menu : le bonnet reste en l'air, puis tombe
      chute ||= { p: [...b.tete], v: [Math.max(-14, Math.min(14, -b.vite[0] * 0.2)), -34] };
      chute.v[1] += 120 * dt; chute.p[0] += chute.v[0] * dt; chute.p[1] += chute.v[1] * dt; b.tour += 9 * dt; b.haut = 0; b.glisse = 0;
      bonnetAvance(b, dt, chute.p, b.R);
      bonnetDessine(b, data, width, height, ...chute.p, b.R);
      if (chute.p[1] > height + 40) { b = null; chute = null; }
    }
  };
}

/** Le PC suit-il ? De temps en temps, on regarde la cadence de l'écran sur vingt images : deux fois de suite sous
 *  40 par seconde, on allège d'un cran (0 : tout ; 1 : moins de flocons, plus lent ; 2 : plus de neige). */
function hiverMesure() {
  let lent = 0;
  const mesurer = () => {
    if (!hiver.en || hiver.niveau > 1) return;
    if (document.hidden || look.game || document.body.classList.contains("np-open")) { lent = 0; return void setTimeout(mesurer, 4000); }
    let n = 0, somme = 0, avant = 0;
    const image = (now) => {
      if (avant) { n++; somme += Math.min(60, now - avant); }
      avant = now;
      if (n < 20) return requestAnimationFrame(image);
      lent = somme / n > 25 ? lent + 1 : 0;
      if (lent > 1) { lent = 0; hiver.niveau++; sonamiClock.fps = 20; }
      setTimeout(mesurer, 4000);
    };
    requestAnimationFrame(image);
  };
  setTimeout(mesurer, 5000);
}

function hiverVeille() {
  const en = HIVER.actif();
  if (en === hiver.en) return;
  hiver.en = en;
  document.documentElement.classList.toggle("hiver", en);
  if (!en) return;
  if (!$("#hv-style")) { const s = document.createElement("style"); s.id = "hv-style"; s.textContent = `html.hiver { --hv-neige: ${hiverCorniche()}; }${HIVER_STYLE}`; document.head.append(s); }
  sonamiClock.fps = 30;
  hiver.neige = hiverNeige();
  hiver.niveau = 0;
  hiverMesure();
}
addEventListener("mousemove", (e) => {
  const s = hiver.souris, now = performance.now(), dt = Math.max(8, now - s.quand) / 1000;
  if (now - s.quand < 200) { s.vx = Math.max(-300, Math.min(300, (e.clientX - s.x) / HIVER_PIXEL / dt)); s.vy = Math.max(-300, Math.min(300, (e.clientY - s.y) / HIVER_PIXEL / dt)); }
  Object.assign(s, { x: e.clientX, y: e.clientY, quand: now });
}, { passive: true });
// `$` vient d'app.js, chargé après : on commence quand la page est prête, puis on surveille minuit.
addEventListener("DOMContentLoaded", () => { hiverVeille(); setInterval(hiverVeille, 30000); });
