/* App Windows (v3) : épingles du menu, image de playlist, pochette en fond, historique dans « À suivre »,
   onglets qui glissent et forme du lecteur. Utilise les fonctions d'app.js au moment de l'appel. */
"use strict";

const calmMotion = () => !!look.game || matchMedia("(prefers-reduced-motion: reduce)").matches;

// ── Épingles : jusqu'à 5 fiches gardées dans le menu (par compte, partagées entre les appareils) ──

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
  pushPref("pins");
}

// Ce qui est personnel suit le compte : même liste sur le web, le PC et l'iPhone (épingles, recherches récentes, dernière
// annonce vue, décalage des paroles par titre). Une valeur JSON par clé côté serveur, la dernière écriture gagne ;
// `max` : on garde la plus grande (un compteur ne recule pas).
// Format commun d'une épingle : { kind, source, id, title, cover, round, href } ; l'iPhone n'envoie pas de href, on le reconstruit.
function pinToSync(p) {
  const m = /^#\/playlist\/(\d+)$/.exec(p.href) || /^#\/(album|artist)\/([^/]+)\/(.+)$/.exec(p.href);
  const [kind, source, id] = !m ? ["other", "", p.href] : m.length === 2 ? ["playlist", "user", m[1]] : [m[1], m[2], m[3]];
  return { kind, source, id, title: p.name, cover: p.cover || null, round: !!p.round, href: p.href };
}

function pinFromSync(s) {
  const href = s.href || (s.kind === "playlist" ? `#/playlist/${s.id}` : s.kind === "album" || s.kind === "artist" ? `#/${s.kind}/${s.source}/${s.id}` : "");
  return href ? { href, name: s.title || "", cover: s.cover || "", round: s.round ?? s.kind === "artist" } : null;
}

const LYR_OFFSET = "sona.lyrOffset.";
const PREFS = {
  pins: { get: () => pinList().map(pinToSync), set: (v) => { store.set(pinsKey(), JSON.stringify(v.map(pinFromSync).filter(Boolean))); Sidebar.renderLists(); } },
  searches: { get: () => recentSearches(), set: (v) => store.set(RECENTS_KEY, JSON.stringify(v.slice(0, 10))) },
  news_seen: { max: true, get: () => Number(store.get("sona.newsSeen")) || 0, set: (v) => store.set("sona.newsSeen", String(v)) },
  lyr_offsets: {
    get: () => Object.fromEntries(Object.keys(localStorage).filter((k) => k.startsWith(LYR_OFFSET)).map((k) => [k.slice(LYR_OFFSET.length), Number(localStorage.getItem(k)) || 0]).filter(([, v]) => v)),
    set: (v) => {
      for (const k of Object.keys(localStorage)) if (k.startsWith(LYR_OFFSET)) store.set(k, null);
      for (const [k, n] of Object.entries(v)) store.set(LYR_OFFSET + k, String(n));
    },
  },
};
const prefScope = () => `sona.prefs.${account?.id || account?.username || ""}`;
const prefAt = (k) => `${prefScope()}.${k}.at`;
const prefDirty = (k) => `${prefScope()}.${k}.dirty`;
const sameJson = (a, b) => JSON.stringify(a) === JSON.stringify(b);

async function pushPref(key) {
  if (!account || webOnly) return;
  store.set(prefDirty(key), "1");
  try {
    const done = await api(`/prefs/${key}`, { method: "PUT", body: JSON.stringify({ value: PREFS[key].get() }) });
    store.set(prefAt(key), String(done.updated_at));
    store.set(prefDirty(key), null);
  } catch { /* hors ligne : renvoyé à la prochaine synchro */ }
}

/** Reprend ce que le compte a de plus récent, renvoie ce qui n'était pas parti. Une seule requête pour toutes les clés. */
let prefsPulled = Promise.resolve();
function syncPins() {
  if (!account || webOnly) return prefsPulled;
  return (prefsPulled = (async () => {
    let remote;
    try { remote = (await api("/prefs")).prefs || {}; } catch { return; }  // hors ligne
    for (const [key, spec] of Object.entries(PREFS)) {
      const server = remote[key], local = spec.get(), dirty = !!store.get(prefDirty(key));
      if (spec.max) {
        const best = Math.max(local, server?.value || 0);
        if (best !== local) spec.set(best);
        if (best !== (server?.value || 0)) pushPref(key);
      } else if (server && server.updated_at > (Number(store.get(prefAt(key))) || 0) && !dirty) {
        if (!sameJson(server.value, local)) spec.set(server.value);
        store.set(prefAt(key), String(server.updated_at));
      } else if (dirty || (!server && (Array.isArray(local) ? local.length : Object.keys(local).length))) pushPref(key);
    }
  })());
}
document.addEventListener("visibilitychange", () => { if (!document.hidden) syncPins(); });
const unpin = (href) => savePins(pinList().filter((p) => p.href !== href));

function pinsHtml() {
  const pins = desktop && account ? pinList() : [];
  return pins.length ? `<h2 class="sb-title"><span>Épinglés</span></h2><div class="sb-pl">${pins.map((p) =>
    `<a class="sb-link" href="${esc(p.href)}" data-nav="${esc(p.href.slice(2))}" data-tip="${esc(p.name)}"><img class="thumb ${p.round ? "round" : ""}" src="${esc(p.cover === FAVORITES.cover_url ? FAVORITES.thumb : big(p.cover, 120))}" alt="" loading="lazy"><span class="sb-label">${esc(p.name)}</span></a>`).join("")}</div>` : "";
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

// ── Clic droit : fiches (épingles, playlists, cartes), file d'attente et lecteur ──

const FICHE = /^#\/(album|dplaylist|playlist|artist|xrelease)\//;

/** Les titres d'une fiche, pour la lire sans l'ouvrir. */
async function ficheTracks(href) {
  const [kind, source, id, persona, album] = href.slice(2).split("/").map(decodeURIComponent);
  const path = `${encodeURIComponent(source)}/${encodeURIComponent(id ?? "")}`;
  if (kind === "playlist") return source === FAVORITES.id ? favoriteTracks() : ((await api(`/me/playlists/${encodeURIComponent(source)}`)).entries || []).map((e) => e.track || e);
  if (kind === "dplaylist") return (await api(`/playlists/${path}`)).tracks || [];
  if (kind === "album") {
    const a = await api(`/albums/${path}`);
    return (a.tracks || []).map((t) => ({ ...t, cover_url: t.cover_url || a.cover_url, album: t.album || a.title, album_source_id: t.album_source_id || a.source_id }));
  }
  if (kind === "xrelease") return (await api(`/artists/${path}/discography`)).releases.find((r) => r.persona === persona && r.album === album)?.tracks || [];
  if (source === "exclusive") return (await api("/exclusives")).tracks.filter((t) => t.artist_source === "exclusive" && t.artist_source_id === id);
  // Artiste à identités : sa page est bâtie sur ses fichiers, pas sur les titres populaires d'une plateforme.
  const { personas } = await api(`/artists/${path}/personas`).catch(() => ({}));
  if (personas?.length) return (await api(`/artists/${path}/discography`)).releases.flatMap((r) => r.tracks);
  return api(`/artists/${path}/top-tracks`);
}

function queueAll(tracks, next) {
  if (state.index < 0) return playList(tracks, 0, "");
  state.queue.splice(next ? state.index + 1 : state.queue.length, 0, ...tracks);
  toast(`${plural(tracks.length, "titre")} ${next ? "à lire ensuite" : "ajouté(s) à la file"}`);
  renderQueue();
  startConnect.now?.();
}

function movePin(href, step) {
  const list = pinList();
  const i = list.findIndex((p) => p.href === href);
  if (i < 0 || !list[i + step]) return;
  [list[i], list[i + step]] = [list[i + step], list[i]];
  savePins(list);
}

function ficheMenu(link) {
  const href = link.getAttribute("href");
  const [kind, source, id] = href.slice(2).split("/").map(decodeURIComponent);
  const img = $("img", link);
  const name = (link.dataset.tip || $(".sb-label, .t, .title", link)?.textContent || link.textContent).trim();
  const cover = source === FAVORITES.id ? FAVORITES.cover_url : img?.getAttribute("src") || "";
  const pins = pinList();
  const at = pins.findIndex((p) => p.href === href);
  const inPins = !!link.closest("#sb-pins");
  const playlist = kind === "playlist" && (state.playlists || []).find((p) => String(p.id) === source);
  const withTracks = (fn) => async () => {
    const tracks = (await ficheTracks(href)).filter((t) => t?.source && t?.source_id);
    return tracks.length ? fn(tracks) : toast("Aucun titre à lire ici.");
  };
  actionSheet(name, [
    { icon: icons.play, label: "Lecture", run: withTracks((t) => playList(t, 0, name)) },
    { icon: icons.shuffle, label: "Lecture aléatoire", run: withTracks((t) => { state.shuffle = true; playList(shuffled(t), 0, name); renderTopbar(); }) },
    { icon: icons.nextUp, label: "Lire ensuite", run: withTracks((t) => queueAll(t, true)) },
    { icon: icons.queue, label: "Ajouter à la file d'attente", run: withTracks((t) => queueAll(t, false)) },
    { icon: icons.plus, label: "Ajouter à une playlist…", run: withTracks(addToPlaylistSheet) },
    "|",
    desktop && account && name && { icon: icons.tack, label: at < 0 ? "Épingler" : "Retirer des épinglés", run: () => {
      const next = pinsToggled(pinList(), { href, name, cover, round: !!(link.classList.contains("round") || img?.classList.contains("round")) });
      if (!next) return toast(`${PIN_MAX} épingles au maximum : détaches-en une d'abord.`);
      savePins(next);
      const button = location.hash === href && $("[data-pin]");
      if (button) { button.remove(); pinButton($("#content")); }
    } },
    inPins && at > 0 && { icon: icons.up, label: "Monter", run: () => movePin(href, -1) },
    inPins && at < pins.length - 1 && { icon: icons.down, label: "Descendre", run: () => movePin(href, 1) },
    kind === "album" && { icon: icons.share, label: "Partager un lien…", run: () => sonaShareSheet({ kind: "album", source, id, title: name, cover_url: cover }) },
    "|",
    ...(playlist ? playlistItems(playlist) : []),
  ]);
}

addEventListener("contextmenu", (e) => {
  if (e.defaultPrevented || e.target.closest("input, textarea, .sheet-wrap")) return;
  const row = e.target.closest(".qrow");
  const link = e.target.closest('a[href^="#/"]');
  if (row?.dataset.q) trackMenu(state.queue[+row.dataset.q], null, -1, +row.dataset.q);
  else if (row?.dataset.h) trackMenu(cleanTrack(playedCache[+row.dataset.h]));
  else if (e.target.closest("#topbar .lcd:not(.idle):not(.remote)")) trackMenu(state.queue[state.index]);
  else if (link && FICHE.test(link.getAttribute("href"))) ficheMenu(link);
  else return;
  e.preventDefault();
});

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
  if (!tabs) return;
  const to = [...tabs.children].findIndex((b) => b.classList.contains("on"));
  // Aucun onglet choisi (vue « Clip » : son bouton est ailleurs) : la pastille blanche se retire au lieu de
  // rester sous le premier onglet, dont le texte est blanc.
  tabs.toggleAttribute("data-none", to < 0);
  if (!desktop || to < 0) return;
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
    // Le menu se ferme d'abord, sinon il est pris dans l'animation.
    run: () => setTimeout(() => switchBar(id), 220),
  })));
}

/** Change la forme du lecteur : le navigateur anime chaque morceau de son ancienne place à la nouvelle (voir v3.css). */
function switchBar(id) {
  if ((look.bar || "plein") === id) return;
  const apply = () => { setLook({ bar: id }); dispatchEvent(new Event("resize")); };
  if (!document.startViewTransition || look.game || matchMedia("(prefers-reduced-motion: reduce)").matches) return apply();
  const root = document.documentElement;
  root.classList.add("bar-morph");
  document.startViewTransition(apply).finished.finally(() => root.classList.remove("bar-morph"));
}

// ── Mode jeu : tout ce qui bouge ou se calcule en continu s'arrête ───────

function toggleGameMode() {
  setLook({ game: !look.game });
  pageBackdrop($("#content"));
  livingBg.sync();
  toast(look.game ? "Mode jeu : animations coupées" : "Mode jeu désactivé");
}
