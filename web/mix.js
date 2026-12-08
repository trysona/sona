// Le survol des mixes : sous la souris, les petits carrés de la pochette en noir et blanc s'écartent et découvrent
// la couleur ; ils suivent le curseur et se recollent derrière lui. La carte s'incline vers la souris.
"use strict";

const MIX_TILES = 18;      // carrés par côté
const MIX_BLEED = 36;      // place autour de la pochette pour les carrés qui sortent (px)
const MIX_RADIUS = 0.36;   // rayon d'action de la souris, en fraction de la pochette
const MIX_PUSH = 30;       // distance parcourue par un carré tout près de la souris (px)
const MIX_EASE = 14;       // vivacité : plus grand, plus nerveux

const mixStates = new WeakMap();

/** La pochette telle qu'on la voit au repos (noir et blanc + trame), dessinée une fois pour la découper. */
function mixGray(img, size, ratio) {
  const gray = document.createElement("canvas");
  gray.width = gray.height = Math.round(size * ratio);
  const g = gray.getContext("2d");
  g.scale(ratio, ratio);
  const side = Math.min(img.naturalWidth, img.naturalHeight);
  g.filter = "grayscale(1) contrast(1.25) brightness(1.05)";
  g.drawImage(img, (img.naturalWidth - side) / 2, (img.naturalHeight - side) / 2, side, side, 0, 0, size, size);
  g.filter = "none";
  g.fillStyle = "rgb(10 10 10 / 0.42)";
  for (let y = 2.5; y < size; y += 5) for (let x = 2.5; x < size; x += 5) { g.beginPath(); g.arc(x, y, 1.3, 0, 7); g.fill(); }
  return gray;
}

function mixState(art) {
  let s = mixStates.get(art);
  if (s) return s;
  const img = $("img", art);
  const size = art.clientWidth;
  if (!img?.complete || !img.naturalWidth || !size) return null;
  const ratio = Math.min(devicePixelRatio || 1, 2), full = size + 2 * MIX_BLEED;
  const canvas = document.createElement("canvas");
  canvas.className = "v3-burst";
  canvas.setAttribute("aria-hidden", "true");
  canvas.width = canvas.height = Math.round(full * ratio);
  canvas.style.width = canvas.style.height = `${full}px`;
  img.after(canvas);
  const tiles = [];
  for (let y = 0; y < MIX_TILES; y++) for (let x = 0; x < MIX_TILES; x++) tiles.push({ x, y, t: 0, dx: 0, dy: 0, turn: Math.random() * 2 - 1, reach: 0.6 + Math.random() * 0.8 });
  s = { canvas, ctx: canvas.getContext("2d"), gray: mixGray(img, size, ratio), tiles, size, ratio, mouse: null, last: 0, running: false };
  mixStates.set(art, s);
  return s;
}

function mixDraw(s) {
  const { ctx, size, ratio, gray } = s;
  const step = size / MIX_TILES, source = gray.width / MIX_TILES;
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.clearRect(0, 0, s.canvas.width, s.canvas.height);
  // Les carrés au repos d'abord, ceux qui s'écartent par-dessus.
  for (const tile of [...s.tiles].sort((a, b) => a.t - b.t)) {
    const p = tile.t, push = p * MIX_PUSH * tile.reach;
    const side = p < 0.01 ? step + 0.6 : step * (1 - p * 0.7);
    ctx.setTransform(ratio, 0, 0, ratio, (MIX_BLEED + (tile.x + 0.5) * step + tile.dx * push) * ratio, (MIX_BLEED + (tile.y + 0.5) * step + tile.dy * push) * ratio);
    ctx.rotate(p * tile.turn * 1.1);
    ctx.globalAlpha = 1 - p * 0.75;
    ctx.drawImage(gray, tile.x * source, tile.y * source, source, source, -side / 2, -side / 2, side, side);
  }
  ctx.globalAlpha = 1;
}

/** Chaque carré vise un écartement selon sa distance à la souris, et le rejoint en douceur. */
function mixRun(art, s) {
  if (s.running) return;
  s.running = true;
  s.last = performance.now();
  const frame = (now) => {
    const ease = 1 - Math.exp(-MIX_EASE * Math.min((now - s.last) / 1000, 0.05));
    s.last = now;
    let moving = false;
    for (const tile of s.tiles) {
      let target = 0;
      if (s.mouse) {
        const dx = (tile.x + 0.5) / MIX_TILES - s.mouse[0], dy = (tile.y + 0.5) / MIX_TILES - s.mouse[1], far = Math.hypot(dx, dy) || 0.001;
        target = Math.min(1, Math.max(0, 1 - far / MIX_RADIUS) * 1.8);
        if (target) { tile.dx = dx / far; tile.dy = dy / far; }
      }
      if (Math.abs(target - tile.t) < 0.004) { tile.t = target; continue; }
      tile.t += (target - tile.t) * ease;
      moving = true;
    }
    mixDraw(s);
    // Au repos sous une souris immobile, on s'arrête : le prochain mouvement relance.
    if (moving && art.isConnected) return requestAnimationFrame(frame);
    s.running = false;
    // Recollée et souris partie : on rend la main à la pochette CSS.
    if (!s.mouse) { art.classList.remove("live"); s.canvas.remove(); mixStates.delete(art); }
  };
  mixDraw(s);
  art.classList.add("live");
  requestAnimationFrame(frame);
}

/** `event` : la position de la souris (au clavier : le centre) ; `null` : elle est partie. */
function mixPoint(art, event) {
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const s = event ? mixState(art) : mixStates.get(art);
  if (!s) return;
  if (event) {
    const box = art.getBoundingClientRect();
    s.mouse = event.clientX === undefined ? [0.5, 0.5] : [(event.clientX - box.left) / box.width, (event.clientY - box.top) / box.height];
  } else s.mouse = null;
  mixRun(art, s);
}

/** Branche l'effet sur la grille (les mixes ajoutés plus tard en profitent aussi). */
function mixEffects(grid) {
  if (!grid) return;
  const card = (e) => !look.game && e.target.closest(".v3-mix"); // mode jeu : les carrés ne bougent plus
  const inside = (e, el) => e.relatedTarget && el.contains(e.relatedTarget);
  const enter = (e) => { const el = card(e); if (el && !inside(e, el)) mixPoint($(".v3-art", el), e); };
  const leave = (e) => { const el = card(e); if (el && !inside(e, el)) { el.style.removeProperty("--rx"); el.style.removeProperty("--ry"); mixPoint($(".v3-art", el), null); } };
  grid.addEventListener("pointerover", enter);
  grid.addEventListener("pointerout", leave);
  grid.addEventListener("focusin", enter);
  grid.addEventListener("focusout", leave);
  grid.addEventListener("pointermove", (e) => {
    const el = card(e);
    if (!el) return;
    mixPoint($(".v3-art", el), e);
    const box = $(".v3-art", el).getBoundingClientRect();
    const x = Math.min(Math.max((e.clientX - box.left) / box.width, 0), 1) - 0.5;
    const y = Math.min(Math.max((e.clientY - box.top) / box.height, 0), 1) - 0.5;
    el.style.setProperty("--ry", `${(x * 16).toFixed(1)}deg`);
    el.style.setProperty("--rx", `${(-y * 16).toFixed(1)}deg`);
  });
}

/** Les autres cartes (playlists, albums) s'inclinent aussi vers la souris ; v3.css lit --rx et --ry. */
document.addEventListener("pointermove", (e) => {
  const art = e.target.closest?.(".card .art-wrap");
  if (!art || look.game) return;
  const box = art.getBoundingClientRect();
  art.style.setProperty("--ry", `${(((e.clientX - box.left) / box.width - 0.5) * 12).toFixed(1)}deg`);
  art.style.setProperty("--rx", `${((0.5 - (e.clientY - box.top) / box.height) * 12).toFixed(1)}deg`);
}, { passive: true });
