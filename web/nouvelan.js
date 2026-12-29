/* Le nouvel an de Sona, du 31 décembre au 1er janvier : le compte à rebours à la place du titre, les dix dernières secondes en
   grand sur toute l'app, puis le feu d'artifice en pixels, calé sur la musique. Sonami porte un chapeau de fête qui saute
   comme un bouchon. À charger juste après hiver.js, dont il reprend la physique du bonnet et la trame.
   Pour essayer avant : ajouter ?nouvelan à l'adresse, minuit tombe vingt secondes plus tard. Rien ne tourne en mode jeu. */
"use strict";

const FETE = {
  essai: /[?&]nouvelan\b/.test(location.search) ? Date.now() + 20000 : 0,
  actif: (d = new Date()) => !!FETE.essai || (d.getMonth() === 11 && d.getDate() === 31) || (d.getMonth() === 0 && d.getDate() === 1),
  /** Secondes avant minuit (négatif : la nouvelle année a commencé) et l'année qui arrive ou qui vient d'arriver. */
  reste(maintenant = new Date()) {
    const an = maintenant.getFullYear() + (maintenant.getMonth() === 11 ? 1 : 0);
    return { s: ((FETE.essai || new Date(an, 0, 1).getTime()) - maintenant.getTime()) / 1000, an };
  },
  or: [[58, 34, 6], [112, 70, 12], [170, 112, 22], [222, 160, 42], [250, 206, 92], [255, 240, 186]],
  nuit: [[8, 10, 20], [14, 18, 36], [22, 28, 54], [36, 44, 78], [66, 78, 120], [120, 134, 178]],
  feux: [["#fff4c8", "#ffd35c", "#d8901e"], ["#ffffff", "#c9d6ff", "#6b86e8"], ["#ffe1dc", "#ff6a5a", "#b81e28"], ["#e6ffe9", "#5fe08e", "#1f8a56"], ["#ffffff", "#d6d9e2", "#8a8f9e"]],
};
const fete = { en: false, fusees: [], eclats: [], tire: 0, battu: -9, bouchon: false, minuit: 0 };
const FETE_PIXEL = 4;

const FETE_STYLE = `
canvas.na-feux { position: fixed; inset: 0 auto auto 0; z-index: 28; image-rendering: pixelated; pointer-events: none; }
canvas.na-feux.devant { z-index: 5000; }
html.nouvelan :is(.v3-hero, .home-head) { position: relative; isolation: isolate; }
canvas.na-ville { position: absolute; z-index: -1; image-rendering: pixelated; pointer-events: none; }
html.nouvelan .v3-hero .v3-title { font-variant-numeric: tabular-nums; }
html:where(.nouvelan:not(.pnl, .gtavi, .archive)).desktop { --canvas: #07080f; --bg: #07080f; --bg-elevated: #11131c; --fill: #10121b; --fill-strong: #1c1f2b; --hairline: #222635; --g-tint: #07080f; }
html:where(.nouvelan:not(.pnl, .gtavi, .archive)).desktop .topbar .lcd .progress .fill { background: linear-gradient(90deg, #aa7016, #fad05c); }`;

// ── La ville derrière le titre ──────────────────────────────────────────────

function feteVille(hero, temps) {
  let c = hero.querySelector(".na-ville");
  if (!c) { c = document.createElement("canvas"); c.className = "na-ville"; c.setAttribute("aria-hidden", "true"); hero.append(c); }
  const cadre = (hero.closest("#content, .content") || document.body).getBoundingClientRect(), box = hero.getBoundingClientRect();
  const l = Math.ceil(cadre.width / FETE_PIXEL), h = Math.ceil((box.height + 76) / FETE_PIXEL), grand = h > 58;
  if (l < 10 || h < 10) return;
  if (c.width !== l || c.height !== h) {
    c.width = l; c.height = h; c.fond = null;
    Object.assign(c.style, { left: `${cadre.left - box.left}px`, top: "-40px", width: `${l * FETE_PIXEL}px`, height: `${h * FETE_PIXEL}px`, opacity: grand ? 1 : 0.55 });
  }
  const g = c.getContext("2d");
  if (!c.fond) {
    const im = g.createImageData(l, h), d = im.data, lampes = [], sol = Math.round(h * 0.86);
    const mettre = (x, y, col) => { x = Math.round(x); y = Math.round(y); if (x < 0 || y < 0 || x >= l || y >= h) return; const i = (y * l + x) * 4; d[i] = col[0]; d[i + 1] = col[1]; d[i + 2] = col[2]; d[i + 3] = 255; };
    for (let i = 0; i < l * 0.3; i++) mettre(hiverHasard(i) * l, hiverHasard(i + 500) * h * 0.55, FETE.nuit[2 + Math.floor(hiverHasard(i + 90) * 3)]);
    const rang = (graine, clair, bas, haut) => {
      for (let x = -4, n = graine; x < l; n++) {
        const w = 8 + Math.floor(hiverHasard(n) * 12), t = Math.round(h * (bas + haut * hiverHasard(n + 40)) * (0.55 + 0.45 * Math.min(1, x / l + 0.25)));
        for (let y = 0; y < t; y++) for (let i = 0; i < w; i++) mettre(x + i, sol - y, hiverTrame(FETE.nuit, x + i + 64, y, clair + (i < 1 ? 0.18 : 0) + (y > t - 2 ? 0.2 : 0) - 0.12 * (i / w)));
        if (clair > 0.2) for (let y = 3; y < t - 3; y += 3) for (let i = 2; i < w - 2; i += 3) { const v = hiverHasard(n * 31 + y * 7 + i); if (v > 0.62) { if (v > 0.93) lampes.push([x + i, sol - y]); mettre(x + i, sol - y, v > 0.8 ? [246, 196, 92] : [150, 108, 54]); } }
        x += w + (hiverHasard(n + 9) > 0.7 ? 3 : 0);
      }
    };
    rang(3, 0.14, 0.18, 0.34);
    if (grand) { // la tour Eiffel
      const x0 = Math.round(l * 0.93), t = Math.round(h * 0.66);
      for (let y = 0; y < t; y++) {
        const p = y / t, w = 1 + 11 * (1 - p) ** 2.6, plein = p > 0.55 || (p > 0.2 && p < 0.25) || (p > 0.42 && p < 0.46);
        for (let i = -Math.round(w); i <= w; i++) if (plein || Math.abs(i) > w * 0.52 - 0.6 || (y + i) % 3 === 0 && p > 0.22) { mettre(x0 + i, sol - y, hiverTrame(FETE.or, x0 + i, y, 0.46 - i / 40)); if (p > 0.24 && hiverHasard(y * 13 + i) > 0.8) lampes.push([x0 + i, sol - y, 1]); }
      }
      c.phare = [x0, sol - t];
    } else c.phare = null;
    rang(70, 0.24, 0.08, 0.2);
    for (let y = sol; y < h; y++) for (let x = 0; x < l; x++) if ((h - y) / (h - sol) >= (SONAMI_BAYER[(y & 3) * 4 + (x & 3)] + 0.5) / 16) mettre(x, y, hiverTrame(FETE.nuit, x, y, 0.16));
    c.fond = im; c.lampes = lampes;
  }
  g.putImageData(c.fond, 0, 0);
  const fort = temps - fete.battu < 0.14, tic = Math.floor(temps * 5);
  c.lampes.forEach(([x, y, tour], i) => { if (tour ? hiverHasard(i * 3 + tic) > 0.55 : fort || hiverHasard(i + Math.floor(temps * 0.4)) > 0.5) { g.fillStyle = tour ? "#fffbe6" : "#ffe9a8"; g.fillRect(x, y, 1, 1); } });
  if (c.phare) { // le faisceau
    const a = temps * 0.7; g.fillStyle = "#ffe9a8";
    for (let r = 3; r < 70; r++) { g.globalAlpha = 0.5 * (1 - r / 70); g.fillRect(Math.round(c.phare[0] - Math.cos(a) * r), Math.round(c.phare[1] - Math.abs(Math.sin(a)) * r * 0.28), 1, 1); }
    g.globalAlpha = 1;
  }
}

// ── Le feu d'artifice et les dix dernières secondes ─────────────────────────

const CHIFFRES = ["01110100011001110101110011000101110", "00100011000010000100001000010001110", "01110100010000100010001000100011111", "11111000100010000010000011000101110", "00010001100101010010111110001000010", "11111100001111000001000011000101110", "00110010001000011110100011000101110", "11111000010001000100010000100001000", "01110100011000101110100011000101110", "01110100011000101111000010001001100"];

function feteFusee(x, haut, bas) {
  const t = 0.55 + Math.random() * 0.25;
  fete.fusees.push({ x: x + (Math.random() - 0.5) * 8, y: bas, haut, vy: (haut - bas) / t, vx: (Math.random() - 0.5) * 6, vie: t, c: FETE.feux[Math.floor(Math.random() * FETE.feux.length)], genre: Math.random() });
}

function feteEclate(f) {
  const n = 46 + Math.floor(Math.random() * 26), force = 26 + Math.random() * 20;
  for (let i = 0; i < n; i++) {
    const a = (i / n) * 6.283, v = f.genre < 0.3 ? force : f.genre < 0.5 ? force * (0.55 + 0.45 * Math.abs(Math.sin(a * 2.5))) : force * Math.sqrt(Math.random());
    fete.eclats.push({ x: f.x, y: f.y, vx: Math.cos(a) * v, vy: Math.sin(a) * v, age: 0, vie: 0.9 + Math.random() * (f.genre > 0.75 ? 1.3 : 0.6), c: f.c, lourd: f.genre > 0.75 ? 26 : 13 });
  }
  if (fete.eclats.length > 900) fete.eclats.splice(0, fete.eclats.length - 900);
}

function feteCiel() {
  const c = document.createElement("canvas"), g = c.getContext("2d"), doux = matchMedia("(prefers-reduced-motion: reduce)");
  c.className = "na-feux";
  c.setAttribute("aria-hidden", "true");
  let avant = 0, peint = 0, vu = -9, sale = false, passe = null;
  const ecrire = (texte, l, h, frappe, clair) => {
    const cases = texte.length * 6 - 1, k = Math.max(2, Math.floor(Math.min((l * 0.86) / cases, (h * 0.5) / 7) * (1 + 0.18 * frappe))), x0 = Math.round((l - cases * k) / 2), y0 = Math.round((h - 7 * k) / 2);
    [...texte].forEach((s, n) => { for (let i = 0; i < 35; i++) if (CHIFFRES[+s][i] === "1") for (let y = 0; y < k; y++) for (let x = 0; x < k; x++) {
      const X = x0 + (n * 6 + (i % 5)) * k + x, Y = y0 + Math.floor(i / 5) * k + y, p = (Y - y0) / (7 * k);
      g.fillStyle = `rgb(${hiverTrame(clair ? FETE.or : HIVER.neige, X, Y, p < 0.46 ? 0.98 - 0.5 * p : p < 0.56 ? 0.3 : 0.5 + 0.55 * (p - 0.5))})`;
      g.fillRect(X, Y, 1, 1);
    } });
  };
  const image = (now) => {
    if (!fete.en) { c.remove(); $$(".na-ville").forEach((e) => e.remove()); return; }
    if (typeof look !== "undefined" && look.game) { c.hidden = true; return setTimeout(() => requestAnimationFrame(image), 500); }
    requestAnimationFrame(image);
    const { s, an } = FETE.reste(), titre = $(".v3-hero .v3-title");
    if (titre) {
      const r = Math.max(0, Math.ceil(s)), deux = (n) => String(n).padStart(2, "0");
      const mot = s <= 0 ? "Bonne année." : `${r >= 3600 ? `${Math.floor(r / 3600)}:` : ""}${r >= 3600 ? deux(Math.floor(r / 60) % 60) : Math.floor(r / 60)}:${deux(r % 60)}`;
      if (titre.textContent !== mot) {
        titre.textContent = mot;
        // le compte à rebours est court : le titre garde la largeur des boutons, pour que Sonami ne vienne pas devant
        const bouton = $(".v3-hero .v3-actions")?.lastElementChild;
        titre.style.minWidth = bouton ? `${Math.round(bouton.getBoundingClientRect().right - titre.getBoundingClientRect().left)}px` : "";
      }
      const bonsoir = $(".v3-hero .v3-hello");
      if (bonsoir) { bonsoir.dataset.na ||= bonsoir.textContent; const avantTitre = s > 0 ? `${an} dans` : bonsoir.dataset.na; if (bonsoir.textContent !== avantTitre) bonsoir.textContent = avantTitre; }
    }
    // Sur téléphone et dans le navigateur, l'accueil n'a pas de grand décor : c'est son titre qui compte.
    const simple = !titre && /^#\/home\b/.test(location.hash || "#/home") && $("#content .ph-top .page-title, #content .home-head .page-title");
    if (simple) {
      const r = Math.max(0, Math.ceil(s)), deux = (n) => String(n).padStart(2, "0"), heures = Math.floor(r / 3600);
      const mot = s <= 0 ? "Bonne année." : `${an} dans ${heures ? `${heures}:${deux(Math.floor(r / 60) % 60)}` : Math.floor(r / 60)}:${deux(r % 60)}`;
      if (simple.textContent !== mot) { simple.textContent = mot; Object.assign(simple.style, { fontVariantNumeric: "tabular-nums", whiteSpace: "nowrap", fontSize: simple.closest(".ph-top") ? "min(30px, calc(11vw - 15px))" : "" }); }
    }
    const p = passe != null && passe > 0 && s <= 0; // minuit vient de sonner, l'app ouverte
    if (p) { fete.minuit = now; fete.bouchon = true; }
    passe = s;
    if (now - avant < 30) return;
    const dt = Math.min(0.1, (now - avant) / 1000), t = now / 1000, app = $(".app");
    avant = now;
    c.hidden = !app;
    if (!app) return;
    if (c.parentNode !== app) app.append(c);
    const l = Math.ceil(innerWidth / FETE_PIXEL), h = Math.ceil(innerHeight / FETE_PIXEL);
    if (c.width !== l || c.height !== h) { c.width = l; c.height = h; c.style.width = `${l * FETE_PIXEL}px`; c.style.height = `${h * FETE_PIXEL}px`; }
    const hero = $(".v3-hero, .home-head"), box = hero?.getBoundingClientRect();
    if (hero && box.bottom > 0 && (now > peint || t - fete.battu < 0.2)) { peint = now + 180; feteVille(hero, t); }
    const depuis = fete.minuit ? (now - fete.minuit) / 1000 : 1e9, compte = s > 0 && s <= 10, bouquet = depuis < 40;
    c.classList.toggle("devant", compte || depuis < 14);
    if (!doux.matches) {
      if (bouquet) { if (now > fete.tire) { fete.tire = now + (depuis < 12 ? 130 : 330) + Math.random() * 200; feteFusee(l * (0.08 + 0.84 * Math.random()), h * (0.1 + 0.42 * Math.random()), h); } }
      else if (hero && box.bottom > 80 && innerWidth > 760 && !document.body.classList.contains("np-open")) { // le reste du temps, seulement au-dessus de la ville, sur les basses
        const bas = (box.bottom - 30) / FETE_PIXEL, g0 = box.left / FETE_PIXEL, w = box.width / FETE_PIXEL, coup = fete.battu !== vu;
        if ((coup && now > fete.tire) || now > fete.tire + 5000) { fete.tire = now + 700; feteFusee(g0 + w * (0.45 + 0.5 * Math.random()), bas * (0.18 + 0.4 * Math.random()), bas); }
      }
      vu = fete.battu;
    }
    if (!fete.fusees.length && !fete.eclats.length && !compte && depuis > 8) { if (sale) { g.clearRect(0, 0, l, h); sale = false; } return; }
    sale = true;
    g.clearRect(0, 0, l, h);
    if (compte || depuis < 6) { g.globalAlpha = compte ? 0.62 * Math.min(1, 10 - s) : 0.62 * Math.max(0, 1 - depuis / 6); g.fillStyle = "#05060c"; g.fillRect(0, 0, l, h); g.globalAlpha = 1; }
    if (depuis < 0.12) { g.fillStyle = "#fff"; g.fillRect(0, 0, l, h); }
    fete.fusees = fete.fusees.filter((f) => {
      f.vie -= dt; f.y += f.vy * dt; f.x += f.vx * dt;
      for (let k = 0; k < 6; k++) { g.globalAlpha = 0.9 - k * 0.14; g.fillStyle = f.c[k < 2 ? 0 : 1]; g.fillRect(Math.round(f.x - f.vx * k * 0.01), Math.round(f.y - f.vy * k * 0.012), 1, 1); }
      if (f.vie > 0) return true;
      feteEclate(f);
      return false;
    });
    const petit = bouquet ? 1 : 0.72;
    fete.eclats = fete.eclats.filter((e) => {
      e.age += dt;
      e.vx *= Math.exp(-1.9 * dt); e.vy = e.vy * Math.exp(-1.9 * dt) + e.lourd * dt;
      e.x += e.vx * petit * dt; e.y += e.vy * petit * dt;
      const u = e.age / e.vie;
      if (u >= 1) return false;
      if (u > 0.6 && Math.random() < 0.35) return true; // il scintille avant de s'éteindre
      g.globalAlpha = u < 0.6 ? 1 : 1 - (u - 0.6) * 1.8;
      g.fillStyle = e.c[u < 0.22 ? 0 : u < 0.62 ? 1 : 2];
      const x = Math.round(e.x), y = Math.round(e.y), z = u < 0.35 ? 2 : 1;
      g.fillRect(x, y, z, z);
      g.globalAlpha *= 0.4;
      g.fillRect(Math.round(e.x - e.vx * 0.05), Math.round(e.y - e.vy * 0.05), 1, 1);
      return true;
    });
    g.globalAlpha = 1;
    if (compte) ecrire(String(Math.ceil(s)), l, h, Math.exp(-6 * (Math.ceil(s) - s)), false);
    else if (depuis < 6) { g.globalAlpha = Math.min(1, (6 - depuis) / 0.8); ecrire(String(an), l, h, Math.exp(-4 * depuis), true); g.globalAlpha = 1; }
  };
  requestAnimationFrame(image);
}

// ── Le chapeau de fête ──────────────────────────────────────────────────────

/** Un cône rayé, son pompon de papier et l'élastique, avec la trame de Sonami ; `b` vient de la physique du bonnet. */
function chapeauDessine(b, data, width, height, cx, cy, R) {
  const cos = Math.cos(b.angle), sin = Math.sin(b.angle), hy = cy - b.haut + b.glisse * BONNET.glissade * R, H = 1.75 * (1 - 0.28 * b.tasse), L = 0.66 * (1 + 0.16 * b.tasse);
  const bout = b.chaine ? Math.max(-0.3, Math.min(0.3, (b.chaine.at(-1).p[0] - b.tete[0]) / R * 0.12)) : 0, r = Math.ceil(3.1 * R);
  for (let y = Math.max(0, Math.floor(hy - r)); y < Math.min(height, Math.ceil(hy + r)); y++) for (let x = Math.max(0, Math.floor(cx - r)); x < Math.min(width, Math.ceil(cx + r)); x++) {
    const dx = (x + 0.5 - cx) / R, dy = (y + 0.5 - hy) / R, u = dx * cos + dy * sin, v = -(dy * cos - dx * sin) - 0.72 + 0.12 * (1 - Math.min(1, (u / L) ** 2)); // v : hauteur au-dessus du bord
    const at = (y * width + x) * 4, p = v / H, w = L * (1 - p), axe = u - bout * p * p;
    let col = null;
    const px = u - bout, py = v - H - 0.04, d = Math.hypot(px, py), a = Math.atan2(py, px);
    if (d < 0.36 * (0.62 + 0.38 * Math.abs(Math.cos(a * 4 + b.angle * 6)))) col = hiverTrame(HIVER.fourrure, x, y, 0.95 - d + 0.3 * py - 0.2 * px);
    else if (p > 0 && p < 1 && Math.abs(axe) < w) {
      const n = axe / w, jour = 0.72 - 0.42 * n - 0.25 * n * n, raie = (p * 5 + n * 0.55 + 10) % 2 < 1;
      col = hiverTrame(raie ? FETE.or : HIVER.neige, x, y, (raie ? 0.12 : 0) + jour - (raie ? 0 : 0.05));
    } else if (p > -0.1 && p <= 0 && Math.abs(u) < L * 1.1) col = hiverTrame(FETE.or, x, y, 0.92 - 0.5 * Math.abs(u));
    if (col) { data[at] = col[0]; data[at + 1] = col[1]; data[at + 2] = col[2]; data[at + 3] = 255; }
  }
}

{
  const dessiner = sonamiRender, compter = sonamiKicks;
  let b = null, quand = 0, rayon = 0, coups = 0, prochain = 0;
  // eslint-disable-next-line no-global-assign
  sonamiKicks = (now) => { const n = compter(now); if (n) { coups += n; fete.battu = now / 1000; } return n; };
  // eslint-disable-next-line no-global-assign
  sonamiRender = (sim, data, width, height) => {
    if (!fete.en) return dessiner(sim, data, width, height);
    const now = performance.now(), dt = Math.min(0.05, (now - quand) / 1000) || 0.016, [x, y] = sim.balls[0].p;
    quand = now;
    const mesure = Math.sqrt(sim.balls.reduce((n, o, i) => n + (Math.hypot(o.p[0] - x, o.p[1] - y) < 6 ? Math.max(0, sim.radius(i)) ** 2 : 0), 0));
    rayon += (mesure - rayon) * (rayon ? 1 - Math.exp(-9 * dt) : 1);
    const mis = Math.max(0, Math.min(1, (rayon - 4.5) / 1.5)), taille = 1 - 0.12 * mis, R = rayon * taille, bas = Math.max(0, 2.9 * R - y + 1) * mis;
    dessiner({ balls: sim.balls.map((o) => ({ p: [o.p[0], o.p[1] + bas] })), radius: (i) => sim.radius(i) * taille }, data, width, height);
    if (mis <= 0.5) { b = null; coups = 0; return; }
    if (!b) { b = bonnetNeuf(); b.tete = [x, y + bas]; b.haut = 1.5 * R; prochain = 8; }
    const coup = coups > 0;
    prochain -= coups;
    coups = 0;
    if (fete.bouchon || prochain <= 0) { b.vh = 60; b.tour += (Math.random() - 0.5) * 16; fete.bouchon = false; prochain = 8 + Math.floor(Math.random() * 9); } // le chapeau saute comme un bouchon
    bonnetAvance(b, dt, [x, y + bas], R, { coup });
    chapeauDessine(b, data, width, height, x, y + bas, R);
  };
}

function feteVeille() {
  const en = FETE.actif();
  if (en === fete.en) return;
  fete.en = en;
  document.documentElement.classList.toggle("nouvelan", en);
  if (!en) return;
  if (!$("#na-style")) { const s = document.createElement("style"); s.id = "na-style"; s.textContent = FETE_STYLE; document.head.append(s); }
  feteCiel();
}
addEventListener("DOMContentLoaded", () => { feteVeille(); setInterval(feteVeille, 30000); });
