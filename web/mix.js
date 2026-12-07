// Le survol des mixes : la pochette en noir et blanc éclate en petits carrés qui s'écartent depuis la souris et
// découvrent la couleur ; la carte s'incline avec le curseur. En repartant, les carrés se recollent.
"use strict";

const MIX_TILES = 14;      // carrés par côté
const MIX_BLEED = 36;      // place autour de la pochette pour les carrés qui sortent (px)
const MIX_SPREAD = 46;     // distance parcourue par un carré (px)
const MIX_OPEN = 0.42;     // durée de l'envol d'un carré (s)
const MIX_WAVE = 0.28;     // retard du carré le plus loin de la souris (s)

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
  for (let y = 0; y < MIX_TILES; y++) for (let x = 0; x < MIX_TILES; x++) tiles.push({ x, y, t: 0, wait: 0, turn: Math.random() * 2 - 1, reach: 0.5 + Math.random() });
  s = { canvas, ctx: canvas.getContext("2d"), gray: mixGray(img, size, ratio), tiles, size, ratio, open: false, origin: [0.5, 0.5], last: 0, running: false };
  mixStates.set(art, s);
  return s;
}

function mixDraw(art, s) {
  const { ctx, size, ratio, gray, origin } = s;
  const step = size / MIX_TILES, source = gray.width / MIX_TILES;
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.clearRect(0, 0, s.canvas.width, s.canvas.height);
  for (const tile of s.tiles) {
    const p = 1 - (1 - tile.t) ** 3;
    if (p > 0.999) continue;
    const cx = (tile.x + 0.5) * step, cy = (tile.y + 0.5) * step;
    const dx = cx - origin[0] * size, dy = cy - origin[1] * size, far = Math.hypot(dx, dy) || 1;
    const push = p * MIX_SPREAD * tile.reach;
    const side = (step + (p ? 0 : 0.6)) * (1 - p * 0.75);
    ctx.setTransform(ratio, 0, 0, ratio, (MIX_BLEED + cx + (dx / far) * push) * ratio, (MIX_BLEED + cy + (dy / far) * push) * ratio);
    ctx.rotate(p * tile.turn * 1.4);
    ctx.globalAlpha = 1 - p;
    ctx.drawImage(gray, tile.x * source, tile.y * source, source, source, -side / 2, -side / 2, side, side);
  }
  ctx.globalAlpha = 1;
}

function mixRun(art, s) {
  if (s.running) return;
  s.running = true;
  s.last = performance.now();
  const frame = (now) => {
    const dt = Math.min((now - s.last) / 1000, 0.05);
    s.last = now;
    let moving = false;
    for (const tile of s.tiles) {
      const target = s.open ? 1 : 0;
      if (tile.t === target) continue;
      moving = true;
      if (tile.wait > 0) { tile.wait -= dt; continue; }
      tile.t = s.open ? Math.min(1, tile.t + dt / MIX_OPEN) : Math.max(0, tile.t - dt / MIX_OPEN);
    }
    mixDraw(art, s);
    if (moving && art.isConnected) return requestAnimationFrame(frame);
    s.running = false;
    // Recollée : on rend la main à la pochette CSS.
    if (!s.open) { art.classList.remove("live"); s.canvas.remove(); mixStates.delete(art); }
  };
  mixDraw(art, s);
  art.classList.add("live");
  requestAnimationFrame(frame);
}

function mixToggle(art, open, event) {
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const s = open ? mixState(art) : mixStates.get(art);
  if (!s || s.open === open) return;
  const box = art.getBoundingClientRect();
  s.origin = event?.clientX ? [(event.clientX - box.left) / box.width, (event.clientY - box.top) / box.height] : [0.5, 0.5];
  s.open = open;
  for (const tile of s.tiles) {
    const far = Math.hypot((tile.x + 0.5) / MIX_TILES - s.origin[0], (tile.y + 0.5) / MIX_TILES - s.origin[1]);
    // À l'ouverture l'onde part de la souris ; au retour les carrés les plus loin reviennent d'abord.
    tile.wait = Math.max(0, open ? far : 1 - far) * MIX_WAVE;
  }
  mixRun(art, s);
}

/** Branche l'effet sur la grille (les mixes ajoutés plus tard en profitent aussi). */
function mixEffects(grid) {
  if (!grid) return;
  const card = (e) => e.target.closest(".v3-mix");
  const inside = (e, el) => e.relatedTarget && el.contains(e.relatedTarget);
  const enter = (e) => { const el = card(e); if (el && !inside(e, el)) mixToggle($(".v3-art", el), true, e); };
  const leave = (e) => { const el = card(e); if (el && !inside(e, el)) { el.style.removeProperty("--rx"); el.style.removeProperty("--ry"); mixToggle($(".v3-art", el), false, e); } };
  grid.addEventListener("pointerover", enter);
  grid.addEventListener("pointerout", leave);
  grid.addEventListener("focusin", enter);
  grid.addEventListener("focusout", leave);
  grid.addEventListener("pointermove", (e) => {
    const el = card(e);
    if (!el) return;
    const box = $(".v3-art", el).getBoundingClientRect();
    const x = Math.min(Math.max((e.clientX - box.left) / box.width, 0), 1) - 0.5;
    const y = Math.min(Math.max((e.clientY - box.top) / box.height, 0), 1) - 0.5;
    el.style.setProperty("--ry", `${(x * 16).toFixed(1)}deg`);
    el.style.setProperty("--rx", `${(-y * 16).toFixed(1)}deg`);
  });
}
