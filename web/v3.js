/* App Windows (v3) : épingles du menu, image de playlist, pochette en fond, historique dans « À suivre »,
   onglets qui glissent et forme du lecteur. Utilise les fonctions d'app.js au moment de l'appel. */
"use strict";

const calmMotion = () => !!look.game || matchMedia("(prefers-reduced-motion: reduce)").matches;

// ── Épingles : jusqu'à 5 fiches gardées dans le menu (sur ce PC, par compte) ──

const PIN_MAX = 5;
const pinsKey = () => `sona.pins.${account?.id || account?.username || ""}`;
function pinList() { try { return JSON.parse(store.get(pinsKey()) || "[]"); } catch { return []; } }

/** La liste après un clic sur l'épingle, ou null si les 5 places sont prises. */
function pinsToggled(list, pin) {
  if (list.some((p) => p.href === pin.href)) return list.filter((p) => p.href !== pin.href);
  return list.length < PIN_MAX ? [...list, pin] : null;
}

function savePins(list) {
  store.set(pinsKey(), JSON.stringify(list));
  Sidebar.renderLists();
}
const unpin = (href) => savePins(pinList().filter((p) => p.href !== href));

function pinsHtml() {
  const pins = desktop && account ? pinList() : [];
  return pins.length ? `<h2 class="sb-title"><span>Épinglés</span></h2><div class="sb-pl">${pins.map((p) =>
    `<a class="sb-link" href="${esc(p.href)}" data-nav="${esc(p.href.slice(2))}" data-tip="${esc(p.name)}"><img class="thumb ${p.round ? "round" : ""}" src="${esc(big(p.cover, 120))}" alt="" loading="lazy"><span class="sb-label">${esc(p.name)}</span></a>`).join("")}</div>` : "";
}

/** Bouton « Épingler » sur les fiches ; au passage, le nom et l'image d'une épingle sont rafraîchis. */
function pinButton(content) {
  const href = location.hash;
  const actions = $(".hero .actions", content), name = $(".hero h1", content)?.textContent.trim();
  if (!/^#\/(album|dplaylist|playlist|artist|xrelease)\//.test(href) || !actions || !name || $("[data-pin]", actions)) return;
  const art = $(".hero-art", content);
  const pin = { href, name, cover: (art?.matches("img") ? art : $("img", art || content))?.getAttribute("src") || "", round: !!art?.classList.contains("round") };
  const saved = pinList();
  const old = saved.find((p) => p.href === href);
  if (old && (old.name !== pin.name || old.cover !== pin.cover)) savePins(saved.map((p) => (p === old ? pin : p)));
  const button = document.createElement("button");
  button.className = "btn ghost";
  button.dataset.pin = "";
  const paint = () => {
    const on = pinList().some((p) => p.href === href);
    button.setAttribute("aria-pressed", String(on));
    button.innerHTML = `<span class="v3-tack">${icons.tack}</span> ${on ? "Épinglé" : "Épingler"}`;
  };
  button.onclick = () => {
    const next = pinsToggled(pinList(), pin);
    if (!next) return toast(`${PIN_MAX} épingles au maximum : détaches-en une d'abord.`);
    savePins(next);
    paint();
  };
  paint();
  actions.append(button);
}

// ── Image de playlist ────────────────────────────────────────────────────

function coverError(e) {
  toast(e.status === 404 || e.status === 405 ? "Pas encore possible : le serveur de Sona doit être mis à jour." : e.message);
}

/** Choisir un fichier, le recadrer en carré ici, l'envoyer : le serveur le range sur Drivecord. */
function pickPlaylistCover(p) {
  const input = Object.assign(document.createElement("input"), { type: "file", accept: "image/jpeg,image/png,image/webp" });
  input.onchange = async () => {
    const file = input.files[0];
    if (!file) return;
    try {
      const image = await createImageBitmap(file).catch(() => { throw new Error("Cette image est illisible."); });
      const side = Math.min(image.width, image.height);
      const canvas = Object.assign(document.createElement("canvas"), { width: 800, height: 800 });
      canvas.getContext("2d").drawImage(image, (image.width - side) / 2, (image.height - side) / 2, side, side, 0, 0, 800, 800);
      const body = await new Promise((done) => canvas.toBlob(done, "image/jpeg", 0.9));
      toast("Envoi de l'image…");
      await api(`/me/playlists/${p.id}/cover`, { method: "PUT", body, headers: { "Content-Type": "image/jpeg" } });
      toast("Image changée");
      await loadSidebar();
      route();
    } catch (e) { coverError(e); }
  };
  input.click();
}

async function removePlaylistCover(p) {
  try {
    await api(`/me/playlists/${p.id}/cover`, { method: "DELETE" });
    await loadSidebar();
    route();
  } catch (e) { coverError(e); }
}

// ── La pochette de la fiche en fond de page ──────────────────────────────

function pageBackdrop(content) {
  const app = $(".app");
  if (!app || !desktop) return;
  const art = !look.game && /^#\/(album|dplaylist|playlist|artist|xrelease|mix|smart)\//.test(location.hash) && $(".hero-art", content);
  const src = art && (art.matches("img") ? art : $("img", art))?.getAttribute("src");
  if (!src || src === BLANK) {
    pageBackdrop.src = "";
    app.classList.remove("has-backdrop");
    $$(".v3-back", app).forEach((l) => l.remove());
    return;
  }
  if (pageBackdrop.src === src && $(".v3-back", app)) return;
  pageBackdrop.src = src;
  // La nouvelle couche n'arrive qu'une fois ses couleurs prêtes et se fond sur l'ancienne : aucun saut entre deux fiches.
  livingBg.extract(big(src, 250)).then((colors) => {
    if (pageBackdrop.src !== src) return;
    const layer = document.createElement("div");
    layer.className = colors ? "v3-back" : "v3-back blur"; // pochette illisible (pas de CORS) : son image floutée
    layer.setAttribute("aria-hidden", "true");
    layer.style.backgroundImage = colors ? coverMix(colors) : `url(${JSON.stringify(big(src, 250))})`;
    app.append(layer);
    app.classList.add("has-backdrop");
    setTimeout(() => $$(".v3-back", app).slice(0, -1).forEach((l) => l.remove()), 700);
  });
}

/** Les couleurs les plus vives ET différentes de la pochette (parmi ses 16 cases), mêlées en taches. */
function coverMix(colors) {
  const rgbOf = (i) => [...colors.slice(i * 3, i * 3 + 3)];
  const spread = (i) => Math.max(...rgbOf(i)) - Math.min(...rgbOf(i));
  const apart = (i, j) => Math.hypot(...rgbOf(i).map((c, k) => c - rgbOf(j)[k]));
  const order = [...Array(16).keys()].sort((i, j) => spread(j) - spread(i));
  const picked = [];
  // Les cases ternes (bordure blanche ou noire) sont écartées quand la pochette a de la couleur.
  for (const i of order) if (spread(i) >= spread(order[0]) / 3 && picked.every((j) => apart(i, j) > 45)) picked.push(i);
  // Taches entre 24 et 76 % : la couche déborde de l'écran pour pouvoir bouger.
  const color = (k) => rgbOf(picked[k % picked.length]).join(" ");
  const spots = ["24% 24%", "76% 28%", "28% 76%", "74% 72%", "52% 48%"].map((at, k) => `radial-gradient(at ${at}, rgb(${color(k)}), rgb(${color(k)} / 0) 42%)`);
  return [...spots, `linear-gradient(135deg, rgb(${color(0)}), rgb(${color(1)}))`].join(", ");
}

/** Les mêmes couleurs, pour le titre en cours : elles habillent le lecteur compact. */
function barMix(bar, url = "") {
  if (barMix.url === url) return;
  barMix.url = url;
  bar.style.removeProperty("--bar-mix");
  if (!url) return;
  livingBg.extract(big(url, 250)).then((colors) => {
    if (colors && barMix.url === url) bar.style.setProperty("--bar-mix", coverMix(colors));
  });
}

// ── Historique d'écoutes, à côté de la file ──────────────────────────────

let playedCache = [];

const queueSwitch = () => `<div class="q-switch" role="tablist">${[["next", "À suivre"], ["history", "Historique"]].map(([view, label]) =>
  `<button type="button" role="tab" data-qview="${view}" aria-selected="${(state.queueView || "next") === view}">${label}</button>`).join("")}</div>`;

function renderPlayHistory(box) {
  const showing = () => panelBox() === box && panelTab() === "queue" && state.queueView === "history";
  const draw = (message = "") => {
    const scroll = $(".queue", box)?.scrollTop || 0;
    let day = "";
    box.innerHTML = `<div class="queue scroll">${queueSwitch()}${playedCache.map((p, i) => {
      const label = new Date(p.played_at).toLocaleDateString("fr-FR", { weekday: "long", day: "numeric", month: "long" });
      const head = label === day ? "" : `<div class="q-sec">${esc((day = label))}</div>`;
      return `${head}<div class="qrow past" data-h="${i}" role="button" tabindex="0"><img src="${esc(big(p.cover_url, 120))}" alt="" loading="lazy">
        <span class="qmeta"><div class="t">${esc(p.title)}</div><div class="s">${esc(p.artist)}</div></span>
        <span class="qd">${new Date(p.played_at).toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" })}</span></div>`;
    }).join("") || `<p class="q-empty">${esc(message || "Chargement…")}</p>`}</div>`;
    $(".queue", box).scrollTop = scroll;
  };
  draw();
  box.onpointerdown = null;
  box.onclick = (e) => {
    const view = e.target.closest("[data-qview]")?.dataset.qview;
    if (view) { state.queueView = view; return renderQueue(); }
    const row = e.target.closest("[data-h]");
    if (row) playList(playedCache.map(cleanTrack), +row.dataset.h, "Historique");
  };
  api("/plays/recent?limit=100").then((plays) => {
    playedCache = plays.filter((p) => p.source && p.source_id);
    if (showing()) draw("Pas encore d'écoute.");
  }).catch((e) => { if (showing()) draw(e.message); });
}

// ── Onglets Paroles / Crédits / À suivre : la pastille glisse ─────────────

const tabAt = {};

function slideTabs(tabs, panel) {
  if (!tabs || !desktop) return;
  const to = [...tabs.children].findIndex((b) => b.classList.contains("on"));
  if (to < 0) return;
  const from = tabAt[tabs.className] ?? to;
  tabAt[tabs.className] = to;
  tabs.style.setProperty("--tab", to);
  if (from === to || calmMotion()) return;
  const x = (i, wide = 1) => `translateX(${i * 100}%) scaleX(${wide})`;
  tabs.animate([{ transform: x(from) }, { transform: x((from + to) / 2, 1.35), offset: 0.4 }, { transform: x(to) }],
    { duration: 460, easing: "cubic-bezier(0.34, 1.3, 0.5, 1)", pseudoElement: "::before" });
  panel?.animate([{ opacity: 0, transform: `translateX(${to > from ? 28 : -28}px)` }, { opacity: 1, transform: "none" }],
    { duration: 340, easing: "cubic-bezier(0.2, 0.9, 0.3, 1)" });
}

// ── Forme du lecteur ─────────────────────────────────────────────────────

const BAR_SHAPES = [
  ["plein", "Pleine largeur", "Toute la largeur, en bas"],
  ["compact", "Compact", "Une pilule au milieu"],
  ["carte", "Carte", "Grande pochette, en bas à droite"],
];

function barShapeSheet() {
  actionSheet("Forme du lecteur", BAR_SHAPES.map(([id, label, sub]) => ({
    icon: icons.miniPlayer, label, sub, checked: (look.bar || "plein") === id,
    run: () => { setLook({ bar: id }); dispatchEvent(new Event("resize")); },
  })));
}

// ── Mode jeu : tout ce qui bouge ou se calcule en continu s'arrête ───────

function toggleGameMode() {
  setLook({ game: !look.game });
  pageBackdrop($("#content"));
  livingBg.sync();
  toast(look.game ? "Mode jeu : animations coupées" : "Mode jeu désactivé");
}
