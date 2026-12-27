/* Sona web : même compte, mêmes playlists, mêmes stats que l'app.
   Connexion par compte Sona (Supabase : e-mail, Google, Discord, GitHub, lien
   magique, clé d'accès) ; les écrans de compte sont dans accounts*.js. Tout
   passe ensuite par l'API du serveur Sona avec le jeton d'accès Supabase. Servi par le serveur lui-même (/web/)
   ou par Vercel : dans ce cas l'API est appelée à l'adresse de la balise
   <meta name="sona-server">.

   Sur ordinateur : barre latérale et lecteur en haut, façon music.apple.com.
   Sur téléphone : la même allure que l'app iOS (onglets en bas, mini-lecteur,
   lecteur plein écran, grands titres), et installable sur l'écran d'accueil
   comme une vraie appli (manifest.webmanifest + sw.js). */

"use strict";

// ── Utilitaires ────────────────────────────────────────────────────────────

const $ = (sel, el = document) => el.querySelector(sel);
const $$ = (sel, el = document) => [...el.querySelectorAll(sel)];
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const fmt = (s) => { s = Math.max(0, Math.floor(s || 0)); return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`; };
const store = {
  get(k) { try { return localStorage.getItem(k); } catch { return null; } },
  set(k, v) { try { v == null ? localStorage.removeItem(k) : localStorage.setItem(k, v); } catch {} },
};
// ── Apparence : couleur, formes, menu (gardés sur cet appareil) ──────────
// ── Thème GTA VI : Vice City, Leonida ─────────────────────────────────────────
// Sur la fiche de Grand Theft Auto VI (artiste, album) et quand un titre de l'album
// joue, tout Sona prend les couleurs du jeu (classe `gtavi` sur <html>, voir app.css).
const GTA_ARTISTS = new Set(["deezer:237278551", "youtube:UCJ97ksybdciBBv7xsFSK6HA"]);
/** « (from GTAVI: The Album) », « [From GTAVI: Original Score] », « Grand Theft Auto VI: The Album »
    — mais pas « GTA VI » de n'importe quel rappeur : il faut les deux-points du titre officiel. */
const GTA_TAG = /(?:\bgtavi|grand theft auto vi)\s*:/i;
const gtaName = (n) => words(n) === " grand theft auto vi ";
const isGtaArtist = (a) => !!a && (GTA_ARTISTS.has(`${a.source}:${a.source_id}`) || gtaName(a.name));
const isGtaAlbum = (a) => !!a && (gtaName(a.artist) || GTA_TAG.test(a.title || "") || GTA_ARTISTS.has(`${a.source}:${a.artist_source_id}`));
const isGtaTrack = (t) => !!t && (gtaName(t.artist) || GTA_ARTISTS.has(`${t.artist_source || t.source}:${t.artist_source_id}`)
  || GTA_TAG.test(t.album || "") || GTA_TAG.test(t.title || "") || (t.artists || []).some((a) => gtaName(a?.name)));
/** `route` : la page affichée est celle de GTA VI ; `pending` : verdict de la page en cours de chargement ; `on` : thème actif. */
const gta = { route: false, pending: false, on: false };
const currentTrackNow = () => { const r = remoteDevice(); return r ? deviceNow(r).track : state.queue[state.index]; };
// ── Thème PNL : Que La Famille ────────────────────────────────────────────────
// Même principe que GTA VI, réservé à PNL, Ademo et N.O.S (classe `pnl` sur <html>).
const PNL_NAMES = { " pnl ": "PNL", " ademo ": "Ademo", " n o s ": "N.O.S", " nos ": "N.O.S" };
/** La section d'un crédit : « Ademo » ou « N.O.S » en solo, « PNL » à deux, null si ce n'est pas eux.
    Seul le premier nom compte : « DTF, Ademo » est un titre de DTF. */
function pnlMember(credit) {
  const names = String(credit || "").split(/,|&|\bfeat\b\.?|\bft\b\.?/i).map((n) => PNL_NAMES[words(n)]);
  if (!names[0]) return null;
  return names.includes("Ademo") && names.includes("N.O.S") ? "PNL" : names[0];
}
const pnl = { route: false, pending: false, on: false };
// La D.A. de PNL, ce sont leurs pochettes : lues chez Deezer comme toutes les pochettes de Sona, rien n'est copié dans le dépôt.
const pnlCover = (hash, size) => `https://cdn-images.dzcdn.net/images/cover/${hash}/${size}x${size}-000000-80-0-0.jpg`;
const PNL_ALBUMS = [ // [identifiant Deezer, titre, année, pochette]
  [9715130, "Que la famille", 2015, "5e78b468cd3f76c74f29262ec450b472"],
  [11524812, "Le monde Chico", 2015, "3c0d34f7576d81c8f269570d9806fb88"],
  [113275592, "Dans la légende", 2016, "3722b6f876813ecf4bdf75443bf02da1"],
  [116180752, "Deux frères", 2019, "6e14fef7ed2c5684a36badd00b693036"],
];
const PNL_ART = PNL_ALBUMS[3][3];
/** Allume ou éteint les thèmes réservés selon la page affichée et le titre en cours (la page l'emporte). */
function syncGta(track) {
  const t = track !== undefined ? track : currentTrackNow();
  // Automatique : le thème se met tout seul (page réservée, ou titre en lecture), il ne se choisit pas.
  const wantPnl = pnl.route || (!gta.route && !!pnlMember(t?.artist));
  const want = !wantPnl && (gta.route || isGtaTrack(t));
  // Un titre d'un artiste à identités (FEMTOGO…) : tout Sona prend l'esprit « archive ».
  document.documentElement.classList.toggle("archive", !!t?.persona && !wantPnl && !want);
  if (want === gta.on && wantPnl === pnl.on) return;
  const arrived = wantPnl && !pnl.on ? "Que la famille" : want && !gta.on ? "Bienvenue à Leonida" : "";
  gta.on = want;
  pnl.on = wantPnl;
  document.documentElement.classList.toggle("gtavi", want);
  document.documentElement.classList.toggle("pnl", wantPnl);
  document.querySelector('meta[name="theme-color"]')?.setAttribute("content", wantPnl ? "#071030" : want ? "#1b0536" : "#08080a");
  applyLook();
  if (arrived) toast(arrived);
}
const ACCENTS = { neutre: ["Neutre", null], ciel: ["Ciel", "#8cc8ff"], menthe: ["Menthe", "#7ee0b0"], rose: ["Rose", "#ff9bb8"], ambre: ["Ambre", "#ffc46b"], violet: ["Violet", "#b9a4ff"] };
const LOOK_DEFAULT = { accent: "neutre", tint: true, shape: "arrondi", menu: null, hover: true, lyrAuto: true, lyrBlur: true, lyrOffset: 0 };
let look = (() => { try { return { ...LOOK_DEFAULT, ...JSON.parse(store.get("sona.look") || "{}") }; } catch { return { ...LOOK_DEFAULT }; } })();
function applyLook() {
  const root = document.documentElement;
  for (const k of ["--accent", "--accent-2", "--accent-soft", "--on-accent"]) root.style.removeProperty(k);
  const c = ACCENTS[look.accent]?.[1];
  if (c) {
    const n = parseInt(c.slice(1), 16);
    root.style.setProperty("--accent", c);
    root.style.setProperty("--accent-2", c);
    root.style.setProperty("--accent-soft", `rgba(${n >> 16}, ${(n >> 8) & 255}, ${n & 255}, 0.16)`);
    root.style.setProperty("--on-accent", "#08090c");
  }
  root.dataset.tint = look.tint ? "on" : "off";
  root.dataset.lyrblur = look.lyrBlur ? "on" : "off";
  root.dataset.shape = look.shape;
  root.dataset.menu = look.menu || (innerWidth >= 1200 ? "ouvert" : "rail");
  root.dataset.bar = look.bar || "plein";
  root.dataset.game = look.game && window.sonaDesktop ? "on" : "off";
  if (typeof Sidebar !== "undefined") Sidebar.applyMode?.();
}
function setLook(patch) {
  look = { ...look, ...patch };
  store.set("sona.look", JSON.stringify(look));
  applyLook();
}
applyLook();
/** Pochette en grand (Deezer : taille dans l'adresse). */
// Image absente ou introuvable : un point transparent, pour garder sa place et son fond sans l'icône « image cassée ».
const BLANK = "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
document.addEventListener("error", (e) => { if (e.target.tagName === "IMG" && e.target.getAttribute("src") !== BLANK) e.target.src = BLANK; }, true);
const big = (url, size = 1000) => (url || "").replace(/\/(\d+)x\1(-\d+-\d+-\d+-\d+)?\.jpg$/, `/${size}x${size}$2.jpg`);
// Titre sans pochette (import Spotify, adresse Deezer au hash vide, image perdue) : on la
// cherche quand il s'affiche, une recherche à la fois, puis on la retient.
let covers = null;
const knownCovers = () => (covers ||= new Map(JSON.parse(store.get("sona.covers") || "[]")));
const coverKey = (title, artist) => `${artist}|${title}`.toLowerCase();
const usableCover = (url) => !!url && !url.includes("/cover//");
function art(t, size) {
  const url = usableCover(t.cover_url) ? t.cover_url : knownCovers().get(coverKey(t.title, t.artist));
  return `src="${esc(url ? big(url, size) : BLANK)}" data-find="${esc(t.title)}" data-by="${esc(t.artist)}" data-size="${size}"`;
}
function coverMatch(tracks, title, artist) {
  const name = (x) => words(splitFeat(x).title);
  return tracks.find((r) => usableCover(r.cover_url) && name(r.title) === name(title) && words(artist).includes(words(r.artist)))?.cover_url || null;
}
const searched = new Map();
let searching = Promise.resolve();
function findCover(title, artist) {
  const key = coverKey(title, artist);
  if (!searched.has(key)) {
    searching = searching.then(async () => {
      const q = `${String(artist).split(",")[0]} ${splitFeat(title).title}`;
      const url = coverMatch((await api(`/search?q=${encodeURIComponent(q)}&limit=10`)).tracks || [], title, artist);
      if (url) { knownCovers().set(key, url); store.set("sona.covers", JSON.stringify([...knownCovers()].slice(-400))); }
      return url;
    }).catch(() => null);
    searched.set(key, searching);
  }
  return searched.get(key);
}
// Le point vide se charge même hors écran : on attend que l'image se voie pour chercher.
const coverSeen = new IntersectionObserver((entries) => entries.forEach(async ({ isIntersecting, target: img }) => {
  if (!isIntersecting || !img.dataset.find) return;
  coverSeen.unobserve(img);
  const { find, by, size } = img.dataset;
  delete img.dataset.find;
  const url = await findCover(find, by);
  if (url) img.src = big(url, +size);
}), { rootMargin: "200px" });
document.addEventListener("load", (e) => {
  const img = e.target;
  if (img.tagName === "IMG" && img.dataset.find && img.getAttribute("src") === BLANK) coverSeen.observe(img);
  if (img.tagName === "IMG" && img.dataset.full) sharpen(img);
}, true);
/** Une grande pochette (`data-full` : sa taille) s'affiche d'abord en petit, puis en grand une fois arrivée en entier :
    chargement coupé en route (réseau, veille), l'iPhone n'en montrait que le haut. La dernière reste prête. */
let sharp = null;
async function sharpen(img) {
  const small = img.getAttribute("src"), url = big(small, +img.dataset.full);
  if (url === small) return;
  if (sharp?.src !== url) {
    const full = Object.assign(new Image(), { src: url });
    try { await full.decode(); } catch { return; }   // la petite reste
    sharp = full;
  }
  if (img.isConnected && img.getAttribute("src") === small) img.src = url;
}
const sharpArt = (t, size) => (sharp && sharp.src === big(t.cover_url, size) ? art(t, size) : `${art(t, 300)} data-full="${size}"`);
const sameTrack = (a, b) => a && b && a.source === b.source && a.source_id === b.source_id;
const trackKey = (t) => `${t.source}:${t.source_id}`;
/** Fiche de titre au format de l'API (playlists, soirée, TV…). */
const cleanTrack = (t) => ({
  source: t.source, source_id: String(t.source_id), title: t.title || t.name || "", artist: t.artist || t.subtitle || "",
  album: t.album || null, year: t.year || null, duration_seconds: t.duration_seconds || null, cover_url: t.cover_url || null,
  artist_source_id: t.artist_source_id || null, album_source_id: t.album_source_id || null,
  ...(t.artists?.length ? { artists: t.artists } : {}), disc_number: t.disc_number || null, track_number: t.track_number || null,
});
/** Texte sans accents ni ponctuation, mots séparés par des espaces : comparer des noms d'artistes. */
const words = (x) => ` ${String(x || "").normalize("NFKD").replace(/[\u0300-\u036f]/g, "").toLowerCase().replace(/[^a-z0-9]+/g, " ").trim()} `;
/** Artistes en featuring pas déjà visibles dans le nom de l'artiste ni dans le titre (« (feat. X) »). */
function featuredOf(t) {
  const seen = words(`${t.artist} ${t.title}`);
  return (t.artists || []).filter((a) => a?.name && !seen.includes(words(a.name)));
}
/** « feat. X, Y » à la suite du nom de l'artiste ; avec `links`, chaque invité ouvre sa fiche. */
function featHtml(t, links = false) {
  const f = featuredOf(t);
  if (!f.length) return "";
  const name = (a) => links ? goArtist(t, a.source_id, a.name) : esc(a.name);
  const [mains, guests] = [f.filter((a) => a.role === "main"), f.filter((a) => a.role !== "main")];
  return withMains("", mains.map(name), " &amp; ") + (guests.length ? ` <span class="feat">(feat. ${guests.map(name).join(", ")})</span>` : "");
}
/** Titre en commun : « Gazo & Tiakola », « Werenoi, Damso & Ninho » ; les invités, eux, restent en « feat. ». */
const withMains = (first, others, and = " & ") => first + others.map((n, i) => (i === others.length - 1 ? and : ", ") + n).join("");
/** Nom d'artiste qui ouvre sa fiche au clic (voir l'écouteur `data-goartist`, plus bas). */
const goArtist = (t, id, name) => id ? `<span class="link" data-goartist="${esc(artistSrc(t))}/${esc(id)}">${esc(name)}</span>` : esc(name);
/** Source de la fiche artiste : celle du titre, sauf pour un exclu (sa source est « exclusive », sa fiche vient de Deezer…). */
const artistSrc = (t) => t.artist_source || t.source;
/** Pastille « Exclu · 2019 » / « Inédit · 2019 » des titres ajoutés à la main. */
const isAlbumTrack = (t) => !!t.exclusive && !t.tag && t.artist_source !== "exclusive"; // « titre d'album » : aucune pastille
const tagHtml = (t) => (t.tag ? ` <span class="tag-exclu">${esc(t.tag)}${t.year ? ` · ${esc(t.year)}` : ""}</span>` : "")
  + (t.exclusive && t.lossless && !isAlbumTrack(t) ? ` <span class="tag-exclu tag-lossless" title="${esc(t.quality || "Sans perte")}">Lossless</span>` : "");
/** « Favé (feat. RnBoi) », chaque nom cliquable. */
const artistHtml = (t) => goArtist(t, t.artist_source_id, t.artist) + featHtml(t, true);
/** Nom de l'album, cliquable quand on connaît son identifiant. */
const albumHtml = (t) => t.album_source_id
  ? `<span class="link" data-goalbum="${esc(t.source)}/${esc(t.album_source_id)}">${esc(t.album)}</span>` : esc(t.album);
const artistsText = (t) => {
  const names = (main) => featuredOf(t).filter((a) => (a.role === "main") === main).map((a) => a.name);
  return withMains(t.artist, names(true)) + (names(false).length ? ` (feat. ${names(false).join(", ")})` : "");
};
/** Un téléphone, debout ou couché (couché, il est plus large que 760 px mais bas et tactile). Même condition que les
    `@media` « téléphone » des feuilles de style ; la disposition couchée est dans paysage.css. */
const phoneScreen = matchMedia("(max-width: 760px), (max-width: 1080px) and (max-height: 500px) and (pointer: coarse)");
const isMobile = () => phoneScreen.matches;
/** Le site sur téléphone (telephone.js), sur le modèle de l'app iPhone. L'application Windows garde le sien. */
const phoneUI = () => isMobile() && !desktop;
const standalone = matchMedia("(display-mode: standalone)").matches || navigator.standalone === true;
const isIOS = /iPhone|iPad|iPod/.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
const haptic = () => { try { navigator.vibrate?.(8); } catch {} };
const plural = (n, word, many = `${word}s`) => `${(n ?? 0).toLocaleString("fr-FR")} ${n > 1 ? many : word}`;
function minutesLabel(m) {
  m = Math.round(m || 0);
  if (m < 60) return `${m} min`;
  const h = Math.floor(m / 60);
  return m % 60 && h < 10 ? `${h} h ${String(m % 60).padStart(2, "0")}` : `${h.toLocaleString("fr-FR")} h`;
}
/** « il y a 5 min » à partir d'une date ISO. */
function since(iso) {
  const t = Date.parse(iso);
  if (!t) return "";
  const s = Math.max(0, (Date.now() - t) / 1000);
  if (s < 60) return "à l'instant";
  if (s < 3600) return `il y a ${Math.round(s / 60)} min`;
  if (s < 86400) return `il y a ${Math.round(s / 3600)} h`;
  if (s < 7 * 86400) return `il y a ${Math.round(s / 86400)} j`;
  return new Date(t).toLocaleDateString("fr-FR", { day: "numeric", month: "short" });
}

// Sona pour Windows (dossier desktop/ du dépôt) : la même page, dans l'app
// d'ordinateur, qui expose `window.sonaDesktop` (télécommande du téléphone,
// mini-lecteur, zone de notification…). Voir « Sona pour Windows » plus bas.
const desktop = window.sonaDesktop || null;
// Page de téléchargement de l'installateur Windows (version « Sona pour Windows » du dépôt).
const WINDOWS_PAGE = "https://github.com/trysona/sona/releases/tag/windows";
if (desktop) {
  document.documentElement.classList.add("desktop", `desktop-${desktop.platform}`);
  const link = document.createElement("link");
  link.rel = "stylesheet";
  link.href = "desktop.css";
  // La v3 (menu plat, lecteur pleine largeur) vient après : elle remplace une partie de desktop.css.
  document.head.append(link, Object.assign(document.createElement("link"), { rel: "stylesheet", href: "v3.css" }));
}

const SERVER = ((desktop && desktop.server) || $('meta[name="sona-server"]')?.content || "").replace(/\/$/, "");
const onServer = !SERVER || location.pathname.startsWith("/web") || (() => { try { return new URL(SERVER).origin === location.origin; } catch { return true; } })();
const BASE = onServer ? "" : SERVER;

/** Jeton d'accès Supabase courant : tenu à jour à chaque renouvellement (le lecteur audio
    l'utilise dans l'adresse du flux, qui ne peut pas porter d'en-tête). */
let token = null;
let account = null;
/** Outils de lecture (mauvaise version, diagnostic, santé) : le propriétaire seul. */
const isOwner = () => !!(account?.is_owner ?? account?.is_admin);
const audio = $("#audio");
const state = {
  queue: [], index: -1, name: "", shuffle: false, repeat: false,
  lyrics: null, lastLyric: -1, listened: 0, lastTick: 0, scrobbled: false, startedAt: null,
  liked: new Set(), likedAlbums: new Set(), likedArtists: new Set(),
  npOpen: false, npTab: "lyrics", clipSide: null, smart: [], playlists: [], settings: null,
  // Radio en cours (station Deezer, radio DJ…) : la file se remplit toute seule.
  station: null,
  // `control` : l'appareil choisi dans « Appareils » pour le piloter.
  connect: { devices: [], session: null, active: null, receivedAt: 0, claim: false, open: false, control: savedControl() },
};

/** L'appareil piloté est oublié après 6 h sans commande : le lendemain, le bouton lecture doit jouer ici. */
function savedControl() {
  try { const c = JSON.parse(store.get("sona.control")); return Date.now() - c.at < 6 * 3600e3 ? c.id : null; } catch { return null; }
}
const rememberControl = (id) => store.set("sona.control", id ? JSON.stringify({ id, at: Date.now() }) : null);

async function api(path, options = {}) {
  // Un CD n'existe que sur ce PC : le serveur ne le connaît pas (écoutes, bibliothèque…).
  if (path !== "/connect/sync" && /"source":"cd"/.test(options.body || "")) throw new Error("Ce titre est sur ton CD, pas sur Sona.");
  // Jeton renouvelé automatiquement par supabase-js : toujours valable ici.
  token = (await Sona.auth.accessToken()) || token;
  const res = await fetch(BASE + path, {
    ...options,
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json", ...(options.headers || {}) },
  });
  // Sans jeton, on n'était pas connecté : rien à déconnecter (appels faits au démarrage de l'app Windows).
  if (res.status === 401) { if (token) signOutLocal(); throw new Error("Session expirée"); }
  if (res.status === 403) {
    // Compte suspendu ou banni PENDANT la session : le serveur le sait à chaque requête.
    const body = await res.clone().json().catch(() => ({}));
    if (body.error === "sanctioned") { SonaUI.sanctionScreen(body); throw new Error("Compte sanctionné"); }
  }
  if (!res.ok) {
    let msg = `Erreur ${res.status}`;
    try { msg = (await res.json()).detail || msg; } catch {}
    const err = new Error(typeof msg === "string" ? msg : `Erreur ${res.status}`);
    err.status = res.status;
    throw err;
  }
  return res.status === 204 ? null : res.json();
}

// Clic sur un nom d'artiste (barre de lecture, lecteur, listes) : sa page, sans lancer le titre.
document.addEventListener("click", (e) => {
  const link = e.target.closest?.("[data-goartist], [data-goalbum]");
  if (!link) return;
  e.stopPropagation();
  e.preventDefault();
  closeNowPlaying();
  location.hash = link.dataset.goalbum ? `#/album/${link.dataset.goalbum}` : `#/artist/${link.dataset.goartist}`;
}, true);

function toast(text, ms = 2200) {
  let el = $(".toast");
  if (!el) { el = document.createElement("div"); el.className = "toast"; document.body.append(el); }
  el.textContent = text;
  el.classList.toggle("long", ms > 2200);
  el.classList.add("show");
  clearTimeout(el._t);
  el._t = setTimeout(() => el.classList.remove("show"), ms);
}

// ── Icônes (dans l'esprit des SF Symbols) ─────────────────────────────────

const ic = (d, vb = "0 0 24 24") => `<svg class="icon" viewBox="${vb}" aria-hidden="true"><path d="${d}"/></svg>`;
const il = (d) => `<svg class="icon line" viewBox="0 0 24 24" aria-hidden="true"><path d="${d}"/></svg>`;
const icons = {
  bulb: il("M9 18h6M10 21.500h4M12 2.500a6.500 6.500 0 0 0-3.800 11.800c.500.400.800 1 .800 1.700h6c0-.700.300-1.300.800-1.700A6.500 6.500 0 0 0 12 2.500z"),
  sonaStar: `<svg class="icon" viewBox="0 0 100 100" aria-hidden="true"><use href="#sona-star"/></svg>`,
  flame: il("M12 22a7 7 0 0 0 7-7c0-5-4-8-6-13-1 3-1 5-3 7-1-1-1.5-2-1.5-3C6.5 8 5 11.5 5 15a7 7 0 0 0 7 7zm0 0a3 3 0 0 0 3-3c0-2-2-3.5-3-5-1 1.5-3 3-3 5a3 3 0 0 0 3 3z"),
  laugh: il("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM7 13h10a5 5 0 0 1-10 0zM8 9.5l1.5-1 1.5 1M13 9.5l1.5-1 1.5 1"),
  loveFace: il("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM8 15c2.5 2.5 5.5 2.5 8 0M8.5 11 6.8 9.3a1.2 1.2 0 0 1 1.7-1.6 1.2 1.2 0 0 1 1.7 1.6zM15.5 11l-1.7-1.7a1.2 1.2 0 0 1 1.7-1.6 1.2 1.2 0 0 1 1.7 1.6z"),
  tear: il("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM8.5 15c2-1.5 5-1.5 7 0M9 9h.01M15 9h.01M17 11.5c1 1.3 1.5 2 1.5 2.8a1.5 1.5 0 0 1-3 0c0-.8.5-1.5 1.5-2.8z"),
  zap: il("M13 2 3 14h9l-1 8 10-12h-9z"),
  thumb: il("M7 10v12M15 5.9 14 10h5.8a2 2 0 0 1 1.9 2.6l-2.3 8A2 2 0 0 1 17.5 22H4a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2h2.8a2 2 0 0 0 1.8-1.1L12 2a3.1 3.1 0 0 1 3 3.9z"),
  hand: il("M18 11V6a2 2 0 0 0-4 0v5M14 10V4a2 2 0 0 0-4 0v6M10 10.5V6a2 2 0 0 0-4 0v8M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.9-6-2.3l-3.6-3.6a2 2 0 0 1 2.8-2.8L7 15"),
  party: il("M4 21 9 9l7 7zM14 8c0-2 1-3 3-3M17 12c1.5-1 3-1 4 0M12 5V3M19 8h.01M21 4h.01M10 3h.01"),
  sun: il("M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"),
  sunrise: il("M12 2v6M8 6l4-4 4 4M4.9 10.9l1.4 1.4M2 18h2M20 18h2M17.7 12.3l1.4-1.4M22 22H2M16 18a4 4 0 0 0-8 0"),
  cloud: il("M17.5 19a4.5 4.5 0 0 0 .4-9A6 6 0 0 0 6.3 8.6 5.2 5.2 0 0 0 7 19z"),
  rain: il("M17.5 15a4.5 4.5 0 0 0 .4-9 6 6 0 0 0-11.6-1.4A5.2 5.2 0 0 0 7 15zM8 19v2M12 18v4M16 19v2"),
  snow: il("M12 2v20M3.3 7l17.4 10M20.7 7 3.3 17M9.5 3.5 12 6l2.5-2.5M9.5 20.5 12 18l2.5 2.5"),
  glasses: il("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM6 9h5v1a2.5 2.5 0 0 1-5 0zM13 9h5v1a2.5 2.5 0 0 1-5 0zM11 9h2M8.5 16c2 1.5 5 1.5 7 0"),
  compass: il("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM16 8l-2 6-6 2 2-6z"),
  palette: il("M12 2a10 10 0 0 0 0 20c1.1 0 1.8-.8 1.8-1.8 0-.5-.2-.9-.5-1.2-.3-.3-.4-.7-.4-1.2 0-1 .8-1.8 1.8-1.8H17a5 5 0 0 0 5-5c0-5-4.5-9-10-9zM7 11.5h.01M9.5 7.5h.01M14.5 7.5h.01M17.5 11h.01"),
  crown: il("M3 7l4 4 5-7 5 7 4-4-2 12H5zM5 22h14"),
  medal: il("M12 9a6 6 0 1 0 0 12 6 6 0 0 0 0-12zM8.5 10 6 2h4l2 5 2-5h4l-2.5 8"),
  clock: il("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM12 6v6l4 2"),
  pin: il("M20 10c0 6-8 12-8 12s-8-6-8-12a8 8 0 0 1 16 0zM12 7a3 3 0 1 0 0 6 3 3 0 0 0 0-6z"),
  link: il("M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7L11.8 5.2M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7"),
  warning: il("M12 3 2 20h20zM12 10v4M12 17h.01"),
  ban: il("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM4.9 4.9l14.2 14.2"),
  expand: il("M8 3H3v5M16 3h5v5M8 21H3v-5M16 21h5v-5"),
  captions: il("M4 5h16a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1zM7 11h3M13 11h4M7 15h5M15 15h2"),
  eyeOff: il("M17.94 17.94A10.07 10.07 0 0 1 12 20c-7 0-11-8-11-8a18.45 18.45 0 0 1 5.06-5.94M9.9 4.24A9.12 9.12 0 0 1 12 4c7 0 11 8 11 8a18.5 18.5 0 0 1-2.16 3.19m-6.72-1.07a3 3 0 1 1-4.24-4.24M1 1l22 22"),
  up: il("M6 15l6-6 6 6"),
  play: ic("M7 4.8v14.4c0 .8.9 1.3 1.6.9l11.2-7.2c.6-.4.6-1.4 0-1.8L8.6 3.9C7.9 3.5 7 4 7 4.8z"),
  pause: ic("M7 4h3.2c.4 0 .8.4.8.8v14.4c0 .4-.4.8-.8.8H7c-.4 0-.8-.4-.8-.8V4.8c0-.4.4-.8.8-.8zm6.8 0H17c.4 0 .8.4.8.8v14.4c0 .4-.4.8-.8.8h-3.2c-.4 0-.8-.4-.8-.8V4.8c0-.4.4-.8.8-.8z"),
  next: ic("M3 6.3v11.4c0 .7.8 1.1 1.4.7l8.1-5.7c.5-.4.5-1.1 0-1.4L4.4 5.6C3.8 5.2 3 5.6 3 6.3zm9.5 0v11.4c0 .7.8 1.1 1.4.7l8.1-5.7c.5-.4.5-1.1 0-1.4l-8.1-5.7c-.6-.4-1.4 0-1.4.7z"),
  prev: ic("M21 17.7V6.3c0-.7-.8-1.1-1.4-.7l-8.1 5.7c-.5.4-.5 1.1 0 1.4l8.1 5.7c.6.4 1.4 0 1.4-.7zm-9.5 0V6.3c0-.7-.8-1.1-1.4-.7L2 11.3c-.5.4-.5 1.1 0 1.4l8.1 5.7c.6.4 1.4 0 1.4-.7z"),
  shuffle: ic("M17.3 4.3a1 1 0 0 1 1.4 0l2.5 2.5a1 1 0 0 1 0 1.4l-2.5 2.5a1 1 0 1 1-1.4-1.4l.8-.8h-1.6c-1.2 0-2.3.6-3 1.6l-3.8 5.6A5.6 5.6 0 0 1 5 18.3H3a1 1 0 1 1 0-2h2c1.2 0 2.3-.6 3-1.6l3.8-5.6a5.6 5.6 0 0 1 4.7-2.6h1.6l-.8-.8a1 1 0 0 1 0-1.4zM3 7.5h2c1.9 0 3.6.9 4.7 2.4l-1.2 1.8-.5-.7a3.6 3.6 0 0 0-3-1.5H3a1 1 0 1 1 0-2zm10.3 7.1 1.2-1.8.5.7c.7 1 1.8 1.6 3 1.6h.1l-.8-.8a1 1 0 1 1 1.4-1.4l2.5 2.5a1 1 0 0 1 0 1.4l-2.5 2.5a1 1 0 1 1-1.4-1.4l.8-.8h-.1a5.6 5.6 0 0 1-4.7-2.5z"),
  repeat: ic("M17.3 2.3a1 1 0 0 1 1.4 0l2.5 2.5a1 1 0 0 1 0 1.4l-2.5 2.5a1 1 0 1 1-1.4-1.4l.8-.8H7a3 3 0 0 0-3 3v1a1 1 0 1 1-2 0v-1a5 5 0 0 1 5-5h11.1l-.8-.8a1 1 0 0 1 0-1.4zM21 11.5a1 1 0 0 1 1 1v1a5 5 0 0 1-5 5H5.9l.8.8a1 1 0 1 1-1.4 1.4l-2.5-2.5a1 1 0 0 1 0-1.4l2.5-2.5a1 1 0 1 1 1.4 1.4l-.8.8H17a3 3 0 0 0 3-3v-1a1 1 0 0 1 1-1z"),
  search: ic("M10.5 3a7.5 7.5 0 0 1 6 12l4.3 4.3a1 1 0 0 1-1.4 1.4L15 16.5A7.5 7.5 0 1 1 10.5 3zm0 2a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11z"),
  listen: ic("M12 2a10 10 0 1 1 0 20 10 10 0 0 1 0-20zm-1.8 6.3c-.5-.3-1.2 0-1.2.7v6c0 .7.7 1 1.2.7l5-3c.5-.3.5-1.1 0-1.4z"),
  browse: ic("M4 3h6a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zm10 0h6a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1h-6a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM4 13h6a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-6a1 1 0 0 1 1-1zm10 0h6a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1h-6a1 1 0 0 1-1-1v-6a1 1 0 0 1 1-1z"),
  disc: ic("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM12 9a3 3 0 1 1 0 6 3 3 0 0 1 0-6z"),
  note: ic("M19 3.2v11.3a3.5 3.5 0 1 1-2-3.2V7.4L10 9v7.5a3.5 3.5 0 1 1-2-3.2V6.2c0-.5.3-.9.8-1l9-2c.6-.1 1.2.3 1.2 1z"),
  list: ic("M4 5h12a1 1 0 1 1 0 2H4a1 1 0 0 1 0-2zm0 6h12a1 1 0 1 1 0 2H4a1 1 0 1 1 0-2zm0 6h7a1 1 0 1 1 0 2H4a1 1 0 1 1 0-2zm15-4.5v4.1a2.4 2.4 0 1 1-1.5-2.2V11c0-.4.3-.8.7-.8l2.5-.6a.8.8 0 0 1 .3 1.5z"),
  heart: ic("M12 20.3c-.3 0-.6-.1-.8-.3C5.3 14.9 2.5 12 2.5 8.5A4.8 4.8 0 0 1 7.3 3.6c1.9 0 3.5 1 4.7 2.6 1.2-1.6 2.8-2.6 4.7-2.6a4.8 4.8 0 0 1 4.8 4.9c0 3.5-2.8 6.4-8.7 11.5-.2.2-.5.3-.8.3zM7.3 5.6A2.8 2.8 0 0 0 4.5 8.5c0 2.5 2.3 5 7.5 9.4 5.2-4.4 7.5-6.9 7.5-9.4a2.8 2.8 0 0 0-2.8-2.9c-1.5 0-2.7 1-3.8 2.8a1 1 0 0 1-1.8 0c-1.1-1.8-2.3-2.8-3.8-2.8z"),
  heartFill: ic("M12 20.3c-.3 0-.6-.1-.8-.3C5.3 14.9 2.5 12 2.5 8.5A4.8 4.8 0 0 1 7.3 3.6c1.9 0 3.5 1 4.7 2.6 1.2-1.6 2.8-2.6 4.7-2.6a4.8 4.8 0 0 1 4.8 4.9c0 3.5-2.8 6.4-8.7 11.5-.2.2-.5.3-.8.3z"),
  quote: ic("M5 3h14a3 3 0 0 1 3 3v9a3 3 0 0 1-3 3h-6.6l-4.8 3.6A1 1 0 0 1 6 20.8V18H5a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3zm2.5 5a1 1 0 1 0 0 2h9a1 1 0 1 0 0-2zm0 4a1 1 0 1 0 0 2h6a1 1 0 1 0 0-2z"),
  queue: ic("M3 5h13a1 1 0 1 1 0 2H3a1 1 0 0 1 0-2zm0 6h13a1 1 0 1 1 0 2H3a1 1 0 1 1 0-2zm0 6h9a1 1 0 1 1 0 2H3a1 1 0 1 1 0-2zm15-2.4v-3.2c0-.6.7-1 1.2-.6l2.4 1.6c.5.3.5 1 0 1.3l-2.4 1.6c-.5.3-1.2-.1-1.2-.7z"),
  down: ic("M5.3 8.8a1 1 0 0 1 1.4 0L12 14l5.3-5.2a1 1 0 1 1 1.4 1.4l-6 6a1 1 0 0 1-1.4 0l-6-6a1 1 0 0 1 0-1.4z"),
  left: ic("M15.2 5.3a1 1 0 0 1 0 1.4L10 12l5.2 5.3a1 1 0 1 1-1.4 1.4l-6-6a1 1 0 0 1 0-1.4l6-6a1 1 0 0 1 1.4 0z"),
  right: ic("M8.8 5.3a1 1 0 0 1 1.4 0l6 6a1 1 0 0 1 0 1.4l-6 6a1 1 0 1 1-1.4-1.4L14 12 8.8 6.7a1 1 0 0 1 0-1.4z"),
  speaker: ic("M11 4.5v15c0 .8-.9 1.2-1.5.7L5.3 16.5H3a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1h2.3l4.2-3.7c.6-.5 1.5-.1 1.5.7zm4.6 2.8a1 1 0 0 1 1.4 0 6.6 6.6 0 0 1 0 9.4 1 1 0 1 1-1.4-1.4 4.6 4.6 0 0 0 0-6.6 1 1 0 0 1 0-1.4z"),
  mute: ic("M11 4.5v15c0 .8-.9 1.2-1.5.7L5.3 16.5H3a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1h2.3l4.2-3.7c.6-.5 1.5-.1 1.5.7zm4.3 4.8a1 1 0 0 1 1.4 0l1.8 1.8 1.8-1.8a1 1 0 0 1 1.4 1.4L19.9 12.5l1.8 1.8a1 1 0 0 1-1.4 1.4l-1.8-1.8-1.8 1.8a1 1 0 0 1-1.4-1.4l1.8-1.8-1.8-1.8a1 1 0 0 1 0-1.4z"),
  sparkles: ic("M10 2c.4 0 .8.3.9.7l1 3.4a5 5 0 0 0 3.3 3.3l3.4 1a1 1 0 0 1 0 1.9l-3.4 1a5 5 0 0 0-3.3 3.3l-1 3.4a1 1 0 0 1-1.9 0l-1-3.4a5 5 0 0 0-3.3-3.3l-3.4-1a1 1 0 0 1 0-1.9l3.4-1A5 5 0 0 0 8.1 6.1l1-3.4c.1-.4.5-.7.9-.7zm8 12c.3 0 .5.2.6.4l.4 1.3c.2.6.6 1 1.2 1.2l1.3.4a.6.6 0 0 1 0 1.2l-1.3.4c-.6.2-1 .6-1.2 1.2l-.4 1.3a.6.6 0 0 1-1.2 0l-.4-1.3c-.2-.6-.6-1-1.2-1.2l-1.3-.4a.6.6 0 0 1 0-1.2l1.3-.4c.6-.2 1-.6 1.2-1.2l.4-1.3c.1-.2.3-.4.6-.4z"),
  plus: ic("M12 4a1 1 0 0 1 1 1v6h6a1 1 0 1 1 0 2h-6v6a1 1 0 1 1-2 0v-6H5a1 1 0 1 1 0-2h6V5a1 1 0 0 1 1-1z"),
  nextUp: ic("M4 6h11a1 1 0 1 1 0 2H4a1 1 0 0 1 0-2zm0 5h11a1 1 0 1 1 0 2H4a1 1 0 1 1 0-2zm0 5h7a1 1 0 1 1 0 2H4a1 1 0 1 1 0-2zm13.5-1.5V12a1 1 0 1 1 2 0v2.5H22a1 1 0 1 1 0 2h-2.5V19a1 1 0 1 1-2 0v-2.5H15a1 1 0 1 1 0-2z"),
  devices: ic("M4 5a2 2 0 0 1 2-2h11a2 2 0 0 1 2 2v2h-2V5H6v9h7v2H3.5a1 1 0 0 1 0-2H4zm11 4a2 2 0 0 1 2-2h3a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-3a2 2 0 0 1-2-2zm2 0v9h3V9zm1.5 7a.8.8 0 1 1 0 1.6.8.8 0 0 1 0-1.6z"),
  phone: ic("M8 2h8a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2zm0 2v16h8V4zm4 13a1 1 0 1 1 0 2 1 1 0 0 1 0-2z"),
  laptop: ic("M5 5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v9H5zm2 0v7h10V5zM2 16h20v1a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2z"),
  mic: ic("M12 2a3.5 3.5 0 0 1 3.5 3.5v6a3.5 3.5 0 0 1-7 0v-6A3.5 3.5 0 0 1 12 2zm0 2a1.5 1.5 0 0 0-1.5 1.5v6a1.5 1.5 0 0 0 3 0v-6A1.5 1.5 0 0 0 12 4zM6 10.5a1 1 0 0 1 1 1 5 5 0 0 0 10 0 1 1 0 1 1 2 0 7 7 0 0 1-6 6.9V21a1 1 0 1 1-2 0v-2.6a7 7 0 0 1-6-6.9 1 1 0 0 1 1-1z"),
  pulse: ic("M3 12h3.2l2.3-6.2c.3-.9 1.6-.9 1.9 0l3.6 11.7 2.2-5c.2-.3.5-.5.9-.5H21a1 1 0 1 1 0 2h-3.1l-2.9 6.4c-.4.8-1.6.8-1.9-.1L9.5 8.9 7.9 13.3c-.1.4-.5.7-.9.7H3a1 1 0 1 1 0-2z"),
  more: ic("M5 10.3a1.7 1.7 0 1 1 0 3.4 1.7 1.7 0 0 1 0-3.4zm7 0a1.7 1.7 0 1 1 0 3.4 1.7 1.7 0 0 1 0-3.4zm7 0a1.7 1.7 0 1 1 0 3.4 1.7 1.7 0 0 1 0-3.4z"),
  gear: ic("M19.14 12.94c.04-.3.06-.61.06-.94 0-.32-.02-.64-.07-.94l2.03-1.58c.18-.14.23-.41.12-.61l-1.92-3.32c-.12-.22-.37-.29-.59-.22l-2.39.96c-.5-.38-1.03-.7-1.62-.94l-.36-2.54c-.04-.24-.24-.41-.48-.41h-3.84c-.24 0-.43.17-.47.41l-.36 2.54c-.59.24-1.13.57-1.62.94l-2.39-.96c-.22-.08-.47 0-.59.22L2.74 8.87c-.12.21-.08.47.12.61l2.03 1.58c-.05.3-.09.63-.09.94s.02.64.07.94l-2.03 1.58c-.18.14-.23.41-.12.61l1.92 3.32c.12.22.37.29.59.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.05.24.24.41.48.41h3.84c.24 0 .44-.17.47-.41l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.08.47 0 .59-.22l1.92-3.32c.12-.22.07-.47-.12-.61l-2.01-1.58zM12 15.6c-1.98 0-3.6-1.62-3.6-3.6s1.62-3.6 3.6-3.6 3.6 1.62 3.6 3.6-1.62 3.6-3.6 3.6z"),
  friends: ic("M16 11c1.66 0 2.99-1.34 2.99-3S17.66 5 16 5c-1.66 0-3 1.34-3 3s1.34 3 3 3zm-8 0c1.66 0 2.99-1.34 2.99-3S9.66 5 8 5C6.34 5 5 6.34 5 8s1.34 3 3 3zm0 2c-2.33 0-7 1.17-7 3.5V19h14v-2.5c0-2.33-4.67-3.5-7-3.5zm8 0c-.29 0-.62.02-.97.05 1.16.84 1.97 1.97 1.97 3.45V19h6v-2.5c0-2.33-4.67-3.5-7-3.5z"),
  stats: ic("M4 13h3a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-6a1 1 0 0 1 1-1zm6.5-9h3a1 1 0 0 1 1 1v15a1 1 0 0 1-1 1h-3a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM17 9h3a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1h-3a1 1 0 0 1-1-1V10a1 1 0 0 1 1-1z"),
  library: ic("M6 2h12a1 1 0 0 1 0 2H6a1 1 0 0 1 0-2zM4 5.5h16a1 1 0 0 1 0 2H4a1 1 0 0 1 0-2zM4.5 9h15A2.5 2.5 0 0 1 22 11.5v8a2.5 2.5 0 0 1-2.5 2.5h-15A2.5 2.5 0 0 1 2 19.5v-8A2.5 2.5 0 0 1 4.5 9z"),
  close: ic("M6.7 5.3 12 10.6l5.3-5.3a1 1 0 1 1 1.4 1.4L13.4 12l5.3 5.3a1 1 0 0 1-1.4 1.4L12 13.4l-5.3 5.3a1 1 0 0 1-1.4-1.4l5.3-5.3-5.3-5.3a1 1 0 0 1 1.4-1.4z"),
  share: ic("M12 2.6a1 1 0 0 1 .7.3l3.5 3.5a1 1 0 1 1-1.4 1.4L13 6v8a1 1 0 1 1-2 0V6L9.2 7.8a1 1 0 1 1-1.4-1.4l3.5-3.5a1 1 0 0 1 .7-.3zM6 10h1.5a1 1 0 1 1 0 2H6v8h12v-8h-1.5a1 1 0 1 1 0-2H18a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2z"),
  radio: ic("M12 10a2 2 0 1 1 0 4 2 2 0 0 1 0-4zM7.8 7.8a1 1 0 0 1 0 1.4 4 4 0 0 0 0 5.6 1 1 0 1 1-1.4 1.4 6 6 0 0 1 0-8.4 1 1 0 0 1 1.4 0zm8.4 0a1 1 0 0 1 1.4 0 6 6 0 0 1 0 8.4 1 1 0 1 1-1.4-1.4 4 4 0 0 0 0-5.6 1 1 0 0 1 0-1.4zM5 5a1 1 0 0 1 0 1.4 8 8 0 0 0 0 11.2A1 1 0 1 1 3.6 19a10 10 0 0 1 0-14A1 1 0 0 1 5 5zm14 0a1 1 0 0 1 1.4 0 10 10 0 0 1 0 14 1 1 0 0 1-1.4-1.4 8 8 0 0 0 0-11.2A1 1 0 0 1 19 5z"),
  calendar: ic("M7 2a1 1 0 0 1 1 1v1h8V3a1 1 0 1 1 2 0v1h1a3 3 0 0 1 3 3v12a3 3 0 0 1-3 3H5a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3h1V3a1 1 0 0 1 1-1zM4 10v9a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-9z"),
  trophy: ic("M7 3h10a1 1 0 0 1 1 1v1h2a1 1 0 0 1 1 1v2a4 4 0 0 1-3.8 4 6 6 0 0 1-4.2 3.9V18h3a1 1 0 1 1 0 2H8a1 1 0 1 1 0-2h3v-2.1A6 6 0 0 1 6.8 12 4 4 0 0 1 3 8V6a1 1 0 0 1 1-1h2V4a1 1 0 0 1 1-1zM5 7v1a2 2 0 0 0 1.1 1.8A6 6 0 0 1 6 9V7zm13 0v2c0 .3 0 .5-.1.8A2 2 0 0 0 19 8V7z"),
  headphones: ic("M12 3a9 9 0 0 1 9 9v5.5a3.5 3.5 0 0 1-3.5 3.5H16a1 1 0 0 1-1-1v-6a1 1 0 0 1 1-1h3v-.9a7 7 0 0 0-14 0v.9h3a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H6.5A3.5 3.5 0 0 1 3 17.5V12a9 9 0 0 1 9-9z"),
  headset: ic("M20 6H4a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h4.6a2 2 0 0 0 1.8-1.1l.4-.9h2.4l.4.9a2 2 0 0 0 1.8 1.1H20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2zm0 10h-4.2l-.6-1.2a2 2 0 0 0-1.8-1.1h-2.8a2 2 0 0 0-1.8 1.1L8.2 16H4V8h16v8z"),
  tv: ic("M4 4h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-7v1h3a1 1 0 1 1 0 2H8a1 1 0 1 1 0-2h3v-1H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zm0 2v10h16V6z"),
  moon: ic("M12.3 2.1a1 1 0 0 1 .3 1.1 7 7 0 0 0 8.2 9.1 1 1 0 0 1 1.2 1.3A10 10 0 1 1 11.2 2a1 1 0 0 1 1.1.1z"),
  flag: ic("M5 2a1 1 0 0 1 1 1v.3C7.2 2.8 8.5 2.5 10 2.9c1.4.4 2.4 1.1 3.6 1.4 1.3.3 2.8.2 4.9-.8A1 1 0 0 1 20 4.4v9.2a1 1 0 0 1-.6.9c-2.6 1.2-4.6 1.4-6.3 1-1.4-.4-2.4-1.1-3.6-1.4-1-.3-2-.2-3.5.4V21a1 1 0 1 1-2 0V3a1 1 0 0 1 1-1z"),
  check: ic("M20.3 5.8a1 1 0 0 1 0 1.4l-10 10a1 1 0 0 1-1.4 0l-5-5a1 1 0 1 1 1.4-1.4l4.3 4.3 9.3-9.3a1 1 0 0 1 1.4 0z"),
  trash: ic("M9 2h6a1 1 0 0 1 1 1v1h4a1 1 0 1 1 0 2h-1l-.9 13.1A3 3 0 0 1 15.1 22H8.9a3 3 0 0 1-3-2.9L5 6H4a1 1 0 0 1 0-2h4V3a1 1 0 0 1 1-1zm-2 4 .9 13a1 1 0 0 0 1 1h6.2a1 1 0 0 0 1-1L17 6z"),
  pencil: ic("M16.6 2.6a2 2 0 0 1 2.8 0l2 2a2 2 0 0 1 0 2.8L9.2 19.6a1 1 0 0 1-.5.3l-5 1.1a1 1 0 0 1-1.2-1.2l1.1-5a1 1 0 0 1 .3-.5zM15 7l-9.1 9.1-.6 2.6 2.6-.6L17 9z"),
  lock: ic("M12 2a5 5 0 0 1 5 5v3h1a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2h1V7a5 5 0 0 1 5-5zm0 2a3 3 0 0 0-3 3v3h6V7a3 3 0 0 0-3-3z"),
  download: ic("M12 3a1 1 0 0 1 1 1v9.6l3.3-3.3a1 1 0 1 1 1.4 1.4l-5 5a1 1 0 0 1-1.4 0l-5-5a1 1 0 1 1 1.4-1.4l3.3 3.3V4a1 1 0 0 1 1-1zM4 18a1 1 0 0 1 1 1v1h14v-1a1 1 0 1 1 2 0v2a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-2a1 1 0 0 1 1-1z"),
  wave: ic("M3 10a1 1 0 0 1 1 1v2a1 1 0 1 1-2 0v-2a1 1 0 0 1 1-1zm4-4a1 1 0 0 1 1 1v10a1 1 0 1 1-2 0V7a1 1 0 0 1 1-1zm4-3a1 1 0 0 1 1 1v16a1 1 0 1 1-2 0V4a1 1 0 0 1 1-1zm4 5a1 1 0 0 1 1 1v6a1 1 0 1 1-2 0V9a1 1 0 0 1 1-1zm4-2a1 1 0 0 1 1 1v10a1 1 0 1 1-2 0V7a1 1 0 0 1 1-1zm4 4a1 1 0 0 1 1 1v2a1 1 0 1 1-2 0v-2a1 1 0 0 1 1-1z"),
  bolt: ic("M13.5 2.2a1 1 0 0 1 .5 1.1L12.8 10H19a1 1 0 0 1 .8 1.6l-8 10a1 1 0 0 1-1.8-.9l1.2-6.7H5a1 1 0 0 1-.8-1.6l8-10a1 1 0 0 1 1.3-.2z"),
  globe: ic("M12 2a10 10 0 1 1 0 20 10 10 0 0 1 0-20zm-2.4 2.3A8 8 0 0 0 4.1 11h3.9c.1-2.5.7-4.8 1.6-6.7zm4.8 0c.9 1.9 1.5 4.2 1.6 6.7h3.9a8 8 0 0 0-5.5-6.7zM12 4.2c-1 1.6-1.9 4-2 6.8h4c-.1-2.8-1-5.2-2-6.8zM4.1 13a8 8 0 0 0 5.5 6.7c-.9-1.9-1.5-4.2-1.6-6.7zm6 0c.1 2.8 1 5.2 2 6.8 1-1.6 1.9-4 2-6.8zm5.9 0c-.1 2.5-.7 4.8-1.6 6.7a8 8 0 0 0 5.5-6.7z"),
  install: ic("M7 3h10a4 4 0 0 1 4 4v10a4 4 0 0 1-4 4H7a4 4 0 0 1-4-4V7a4 4 0 0 1 4-4zm5 4a1 1 0 0 0-1 1v3H8a1 1 0 1 0 0 2h3v3a1 1 0 1 0 2 0v-3h3a1 1 0 1 0 0-2h-3V8a1 1 0 0 0-1-1z"),
  user: ic("M12 2a10 10 0 1 1 0 20 10 10 0 0 1 0-20zm0 4a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7zm0 9c-2.4 0-4.5 1.1-5.7 2.8A8 8 0 0 0 12 20a8 8 0 0 0 5.7-2.2C16.5 16.1 14.4 15 12 15z"),
  expand: ic("M4 4h6v2H6v4H4V4zm10 0h6v6h-2V6h-4V4zM4 14h2v4h4v2H4v-6zm14 0h2v6h-6v-2h4v-4z"),
  // Écran qui brille : le bouton « Style immersif » (le lecteur flottant garde miniPlayer).
  immersive: ic("M4 4h16a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zm0 2v9h16V6zM8 19h8a1 1 0 0 1 0 2H8a1 1 0 0 1 0-2zm4-12.1l1.15 2.45 2.45 1.15-2.45 1.15L12 14.1l-1.15-2.45L8.4 10.5l2.45-1.15z"),
  image: ic("M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zm0 2v9.500l4-4 3.500 3.500 3-3 3.500 3.500V6zm10.500 1.500a1.600 1.600 0 1 1 0 3.200 1.600 1.600 0 0 1 0-3.200z"),
  barShape: ic("M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zm0 2v12h16V6zm2 8h12v2H6z"),
  tack: ic("M16 9V4h1c.55 0 1-.45 1-1s-.45-1-1-1H7c-.55 0-1 .45-1 1s.45 1 1 1h1v5c0 1.66-1.34 3-3 3v2h5.97v7l1 1 1-1v-7H19v-2c-1.66 0-3-1.34-3-3z"),
  gamepad: ic("M7.5 6h9a5.5 5.5 0 0 1 5.4 6.5l-.9 4.6a2.4 2.4 0 0 1-4.1 1.2L14.6 16H9.4l-2.3 2.3A2.4 2.4 0 0 1 3 17.1l-.9-4.6A5.5 5.5 0 0 1 7.5 6zM7 9v2H5v2h2v2h2v-2h2v-2H9V9zm8.5 1a1.2 1.2 0 1 0 0 2.4 1.2 1.2 0 0 0 0-2.4zm2.5 2.5a1.2 1.2 0 1 0 0 2.4 1.2 1.2 0 0 0 0-2.4z"),
  miniPlayer: ic("M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zm0 2v12h16V6zm8 6h6a1 1 0 0 1 1 1v3a1 1 0 0 1-1 1h-6a1 1 0 0 1-1-1v-3a1 1 0 0 1 1-1z"),
  clock: ic("M12 2a10 10 0 1 1 0 20 10 10 0 0 1 0-20zm0 2a8 8 0 1 0 0 16 8 8 0 0 0 0-16zm0 2a1 1 0 0 1 1 1v4.6l3.2 1.9a1 1 0 1 1-1 1.7l-3.7-2.2A1 1 0 0 1 11 12V7a1 1 0 0 1 1-1z"),
  logo: `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5.5 10v4M9.5 6.5v11M13.5 9v6M17.5 11v2" stroke="#fff" stroke-width="2.3" stroke-linecap="round" fill="none"/></svg>`,
};
/** Rien ne joue, ni ici ni sur l'écran où on diffuse (voir diffusion.js). */
const playbackPaused = () => (cast.screen ? castNow().paused : audio.paused);
const bars = () => `<span class="bars ${playbackPaused() ? "paused" : ""}"><i></i><i></i><i></i><i></i></span>`;

// ── Connexion ──────────────────────────────────────────────────────────────

/** Onglet de navigateur sur le site : on n'y écoute plus rien. Restent le compte et le jumelage d'une TV, dont les applis
    ont besoin. L'application ajoutée à l'écran d'accueil et le développement local ne sont pas concernés. */
const webOnly = !(standalone || desktop || ["localhost", "127.0.0.1"].includes(location.hostname));
function viewAppOnly(parts) {
  const code = parts[0] === "party" && /^[A-Za-z]{3,5}$/.test(parts[1] || "") ? parts[1].toUpperCase() : "";
  return page(`<div class="app-only"><h1>Sona s'écoute dans l'application</h1>
    <p>${code ? `Ouvre Sona, va dans Sessions et entre le code <b>${esc(code)}</b>.` : "Sur Windows, Android, iPhone et iPad."}</p>
    <p><a class="btn" href="presentation#installer">Télécharger Sona</a> <a class="btn ghost" href="#/settings/account">Mon compte</a></p></div>`);
}

/** Sona ne s'utilise plus dans un onglet : il faut l'installer (app Windows, ou ajout à l'écran d'accueil).
    Passent quand même : l'app installée et l'app Windows, le développement local, et les liens techniques
    dont les apps ont besoin (retour d'un fournisseur de connexion, lien de confirmation, jumelage d'une TV,
    lien d'ami). Sans page de présentation à cette adresse (serveur de l'API), rien ne change. */
async function webClosed(params) {
  if (standalone || desktop || ["localhost", "127.0.0.1"].includes(location.hostname)) return false;
  // Site d'essai (deploy/essai.sh) : dans un onglet, seulement la marche à suivre pour l'installer à côté du vrai.
  if (location.pathname.startsWith("/essai/")) {
    document.body.innerHTML = `<div class="app-only"><h1>Sona essai</h1><p>Touche ${icons.share} <b>Partager</b>, puis <b>Sur l'écran d'accueil</b>, et ouvre Sona essai depuis son icône.</p>
      <p>Ton Sona habituel ne change pas.</p></div>`;
    return true;
  }
  if (["token", "handoff", "link", "code", "error", "error_code", "ami", "connexion", "party"].some((k) => params.has(k))) return false;
  if (/access_token|type=recovery|type=signup|type=magiclink/.test(location.hash)) return false;
  try {
    const res = await fetch("presentation", { method: "HEAD", cache: "no-store" });
    if (res.ok) { location.replace("presentation"); return true; }
  } catch { /* réseau coupé : on laisse l'app (copie en cache) */ }
  return false;
}

const LINK_TTL_MS = 10 * 60 * 1000; // durée de vie d'un code de TV (app/services/device_login.py)

async function boot() {
  registerServiceWorker();
  const params = new URLSearchParams(location.search);
  if (await webClosed(params)) return;
  if (params.get("party")) store.set("sona.joinParty", params.get("party").toUpperCase());
  // Lien d'invitation privé (à durée limitée) : transmis au serveur au moment de rejoindre.
  if (params.get("invite") && /^[a-f0-9]{16,96}$/i.test(params.get("invite"))) store.set("sona.partyInvite", params.get("invite"));
  // QR code d'une TV : le code survit à la connexion (le temps qu'il reste valable côté serveur).
  if (params.get("link")) {
    store.set("sona.linkCode", params.get("link").toUpperCase());
    store.set("sona.linkAt", String(Date.now()));
  } else if (!(Date.now() - store.get("sona.linkAt") < LINK_TTL_MS)) store.set("sona.linkCode", null);
  SonaSocial.rememberInvite(params);
  // L'application demande à être connectée : le défi survit au passage par un fournisseur.
  if (!desktop && /^[A-Za-z0-9_-]{43}$/.test(params.get("app") || "")) {
    sessionStorage.setItem("sona.app", params.get("app"));
    const clean = new URL(location.href);
    clean.searchParams.delete("app");
    history.replaceState(null, "", clean);
  }
  // Retour de Last.fm (flux web) : le jeton est échangé une fois connecté.
  const lastfmToken = params.get("token");
  if (lastfmToken && store.get("sona.lastfmPending")) store.set("sona.lastfmToken", lastfmToken);
  if (params.has("party") || params.has("invite") || params.has("link") || params.has("ami") || lastfmToken) history.replaceState(null, "", location.pathname + location.hash);

  if (!Sona.auth.init()) return SonaUI.authScreen();
  Sona.onSanction((info) => SonaUI.sanctionScreen(info));
  Sona.auth.onChange((event) => {
    if (event === "TOKEN_REFRESHED" || event === "SIGNED_IN") Sona.auth.session().then((s) => { if (s) token = s.access_token; }).catch(() => {});
    if (event === "PASSWORD_RECOVERY") SonaUI.authScreen({ step: "newpass" });
    // Connexion obtenue (formulaire, lien, fournisseur, clé d'accès) quand l'app n'est pas encore lancée.
    if (event === "SIGNED_IN" && !account && !startApp.running) { SonaUI.cleanUrl(); startApp(); }
    if (event === "SIGNED_OUT" && account) signOutLocal(true);
  });
  // Application Windows : retour d'un fournisseur par lien profond.
  desktop?.onDeepLink?.((url) => Sona.auth.handleDeepLink(url).catch((e) => toast(e.message)));

  await openSession();
}

/** La session gardée sur l'appareil, ou la connexion. Réseau coupé : on réessaie, sans faire croire qu'on est déconnecté. */
async function openSession() {
  let session;
  try { session = await Sona.auth.session(); }
  catch (e) {
    if (offline.meta.length) return startOffline();
    return SonaUI.retryScreen(e.message, openSession);
  }
  if (!session) return (await newLook()) || landing();
  token = session.access_token;
  startApp();
}

/** Quelqu'un qui utilisait Sona avant les comptes (l'ancienne session est encore sur l'appareil) : on lui explique, et
    son ancien compte sera rattaché au nouveau dès la connexion (adoptOldAccount). */
async function newLook() {
  const old = store.get("sona.token");
  if (!old) return false;
  let who = null;
  try {
    const res = await fetch(`${BASE}/auth/me`, { headers: { Authorization: `Bearer ${old}` }, cache: "no-store" });
    if (res.status === 401 || res.status === 403) { store.set("sona.token", null); return false; }
    if (res.ok) who = await res.json();
  } catch { /* serveur injoignable : on explique quand même */ }
  const name = who?.display_name || who?.username || "";
  const root = document.getElementById("root");
  root.innerHTML = `<main class="peau" aria-labelledby="peau-title">
    <svg class="peau-logo" viewBox="0 0 64 64" aria-hidden="true"><use href="#sona-mark"/></svg>
    <h1 id="peau-title">Sona fait peau neuve</h1>
    <p>${name ? `Salut ${esc(name)} ! ` : ""}Sona a maintenant ses propres comptes. Crée le tien : ta bibliothèque, tes playlists, ton historique et ton Last.fm te suivent tout seuls.</p>
    <div><button type="button" class="btn" data-peau="signup">Créer mon compte</button><button type="button" class="btn ghost" data-peau="signin">J'ai déjà un compte</button></div></main>`;
  $$("[data-peau]", root).forEach((b) => (b.onclick = () => SonaUI.authScreen({ mode: b.dataset.peau })));
  return true;
}

/** Une fois connecté (pas en invité) : rattache l'ancien compte de l'appareil, données et Last.fm compris. */
async function adoptOldAccount(acc) {
  const old = store.get("sona.token");
  if (!old || acc.guest) return;
  try {
    await api("/auth/link-legacy", { method: "POST", body: JSON.stringify({ session_token: old }) });
  } catch (e) {
    // Session inconnue ou compte déjà rattaché : inutile de réessayer. Une panne se réessaie au prochain lancement.
    if (/Aucun ancien compte|déjà rattaché|pas été accepté/.test(e.message)) store.set("sona.token", null);
    return;
  }
  store.set("sona.token", null);
  toast("Ton ancien compte est relié : bibliothèque, playlists et Last.fm");
  loadSidebar();
  loadLiked();
  route();
}

/** Pas connecté, sur le site : la page de présentation d'abord (on s'y connecte ou on y crée son compte).
    Directement la connexion pour : l'app installée, l'app Windows, `?connexion` (bouton de la présentation),
    le QR code d'une TV, et un lien de soirée ou d'ami en attente. Sans page de présentation à cette adresse (serveur de l'API,
    test local), on garde la connexion. */
async function landing() {
  const tv = store.get("sona.linkCode");
  const direct = standalone || desktop || tv || new URLSearchParams(location.search).has("connexion") || store.get("sona.joinParty") || store.get("sona.friendCode");
  if (!direct) {
    try {
      const res = await fetch("presentation", { method: "HEAD", cache: "no-store" });
      if (res.ok) { location.replace("presentation"); return; }
    } catch { /* réseau coupé : la connexion */ }
  }
  SonaUI.authScreen({
    mode: store.get("sona.friendCode") ? "signup" : "signin",
    notice: tv ? "Connecte-toi pour autoriser ta télé." : "",
  });
}

/** Sans réseau : la page « Téléchargés », et la lecture de ce qui est sur l'appareil. */
function startOffline() {
  account = { status: "approved", username: "", display_name: "Hors ligne", avatar_url: null };
  document.body.style.overflow = "";
  renderShell();
  bindDrawer();
  location.hash = "#/library/downloads";
  route();
  toast("Hors ligne : tes titres téléchargés restent disponibles");
}

async function startApp() {
  if (startApp.running || SonaUI.linkingApp()) return;
  startApp.running = true;
  try {
    let acc;
    try { acc = await SonaUI.prepare(); }
    catch (e) {
      // Serveur injoignable (pas de réseau) mais des titres téléchargés : on reste dans l'app.
      if (offline.meta.length) return startOffline();
      return SonaUI.retryScreen(e.message, startApp);
    }
    if (!acc) return; // écran de sanction, d'inscription ou de bienvenue déjà affiché
    const appChallenge = !desktop && !acc.guest && sessionStorage.getItem("sona.app");
    if (appChallenge) return SonaUI.appLinkScreen(acc, appChallenge, startApp);
    account = acc;
    token = (await Sona.auth.accessToken().catch(() => null)) || token;
    document.body.style.overflow = "";
    renderShell();
    bindDrawer();
    if (webOnly) return startWebOnly(acc);
    restoreResume();
    startConnect();
    castInit();
    loadSidebar();
    syncPins();
    loadLiked();
    loadSettings();
    route();
    SonaSettings.startNotifications();
    SonaNews.start();
    SonaSettings.enforce(acc.profile);
    SonaSocial.redeemPendingInvite();
    adoptOldAccount(acc);
    forgetHiddenDownloads();
    const lfm = store.get("sona.lastfmToken");
    if (lfm) { store.set("sona.lastfmToken", null); SonaSettings.finishLastfm(lfm); }
    const linkCode = store.get("sona.linkCode");
    if (linkCode) { store.set("sona.linkCode", null); location.hash = `#/link/${encodeURIComponent(linkCode)}`; return; }
    const joinCode = store.get("sona.joinParty");
    if (joinCode) { store.set("sona.joinParty", null); location.hash = `#/party/${joinCode}`; }
    else if (store.get("sona.station")) stationRestore();
    else partyRestore();
  } finally { startApp.running = false; }
}

/** Dans le navigateur : seulement ce qui touche au compte. Ni lecteur, ni appareil Connect, ni session. */
function startWebOnly(acc) {
  document.documentElement.classList.add("web-only");
  SonaSettings.enforce(acc.profile);
  SonaSocial.redeemPendingInvite();
  adoptOldAccount(acc);
  const lfm = store.get("sona.lastfmToken");
  if (lfm) { store.set("sona.lastfmToken", null); SonaSettings.finishLastfm(lfm); }
  const linkCode = store.get("sona.linkCode");
  const joinCode = store.get("sona.joinParty");
  store.set("sona.linkCode", null);
  store.set("sona.joinParty", null);
  if (linkCode) location.hash = `#/link/${encodeURIComponent(linkCode)}`;
  else if (joinCode) location.hash = `#/party/${joinCode}`;
  else route();
}

/** Déconnexion locale : le jeton est déjà invalide ou supprimé. */
function signOutLocal(silent) {
  castEnd({ local: true });
  token = null;
  account = null;
  heardCache = { at: 0, data: null }; // les écoutes proposées sont celles du compte qui part
  Telephone.forget();
  Sona.auth.signOut().catch(() => {});
  audio.pause();
  partyLeave(true);
  stationLeave(true);
  // Sans rechargement (appli installée, Windows), la file, le lecteur et le lien public du compte qui part
  // restaient affichés au suivant.
  Object.assign(state, { queue: [], index: -1, name: "", station: null, lyrics: null });
  Object.assign(state.connect, { devices: [], session: null, active: null, control: null });
  store.set("sona.control", null);
  audio.removeAttribute("src");
  clearTimeout(desk.timer);
  Object.assign(desk, { publicUrl: null, queue: null, lines: null, words: null, last: "" });
  if (desktop) desktop.report({ track: null });
  if (!silent) toast("Déconnecté");
  landing();
}
const signOut = signOutLocal;

function registerServiceWorker() {
  if (location.protocol === "file:" || desktop) return;
  watchForNewVersion();
  if (!("serviceWorker" in navigator)) return;
  navigator.serviceWorker.register("sw.js", { updateViaCache: "none" }).catch(() => {});
}

// ── Nouvelle version du site ─────────────────────────────────────────────
// Une page restée ouverte (onglet, appli sur l'écran d'accueil de l'iPhone,
// reprise telle quelle au lieu d'être rechargée) garderait l'ancien code.
// Toutes les 10 min et à chaque retour sur l'appli, on regarde si app.js ou
// app.css a changé en ligne ; si oui, la page se recharge dès que rien ne
// joue (la file et la position reviennent avec « Reprise »). Jamais pendant
// la lecture, une écoute ensemble ou une saisie. Pas sur Sona pour Windows :
// il a ses propres mises à jour.
let siteVersion = null;
let siteUpdateReady = false;
async function siteFingerprint() {
  try {
    const marks = await Promise.all(["app.js", "app.css"].map(async (file) => {
      const res = await fetch(file, { method: "HEAD", cache: "no-store" });
      if (!res.ok) throw new Error(String(res.status));
      return res.headers.get("etag") || res.headers.get("last-modified") || res.headers.get("content-length") || "";
    }));
    return marks.every(Boolean) ? marks.join("|") : null;
  } catch { return null; }
}
let siteCheckedAt = 0;
async function checkSiteVersion() {
  if (siteUpdateReady || !navigator.onLine) return applySiteUpdate();
  // Retours rapides sur l'onglet : inutile de redemander au serveur à chaque fois.
  if (Date.now() - siteCheckedAt < 120e3) return;
  siteCheckedAt = Date.now();
  const now = await siteFingerprint();
  if (!now) return;
  if (siteVersion == null) { siteVersion = now; return; }
  if (now === siteVersion) return;
  siteUpdateReady = true;
  navigator.serviceWorker?.getRegistration().then((reg) => reg?.update()).catch(() => {});
  applySiteUpdate();
}
function applySiteUpdate() {
  if (!siteUpdateReady) return;
  const typing = document.activeElement?.matches?.("input, textarea, [contenteditable]");
  if (!audio.paused || party.state || typing) return;
  saveResume(true);
  location.reload();
}
function watchForNewVersion() {
  checkSiteVersion();
  setInterval(checkSiteVersion, 10 * 60e3);
  document.addEventListener("visibilitychange", checkSiteVersion);
  window.addEventListener("online", checkSiteVersion);
  audio.addEventListener("ended", () => setTimeout(applySiteUpdate, 1500));
}

// Installation (Android, Chrome, Edge) : l'invite du navigateur, gardée pour
// le bouton « Installer l'appli » de l'accueil et des réglages.
let installPrompt = null;
window.addEventListener("beforeinstallprompt", (e) => {
  e.preventDefault();
  installPrompt = e;
  const banner = $("#install");
  if (banner) banner.innerHTML = installBanner();
});
window.addEventListener("appinstalled", () => { installPrompt = null; $("#install")?.replaceChildren(); toast("Sona est installé"); });

function installBanner() {
  if (standalone || store.get("sona.installDismissed") || !isMobile() || (!installPrompt && !isIOS)) return "";
  return `<div class="install-card"><img src="icons/icon-192.png" alt="">
    <div><div class="t">Installe Sona</div><div class="s">Sur ton écran d'accueil, comme une vraie app.</div></div>
    <button class="btn small" data-install>Installer</button><button class="x" data-install-close aria-label="Plus tard">${icons.close}</button></div>`;
}

async function installApp() {
  if (installPrompt) {
    installPrompt.prompt();
    const choice = await installPrompt.userChoice.catch(() => null);
    if (choice?.outcome === "accepted") installPrompt = null;
    return;
  }
  openSheet(`<h2 class="sheet-title">Installer Sona</h2>
    <ol class="steps">${isIOS
      ? `<li>Ouvre cette page dans <b>Safari</b>.</li><li>Touche ${icons.share} <b>Partager</b>, en bas de l'écran.</li><li>Choisis <b>Sur l'écran d'accueil</b>, puis <b>Ajouter</b>.</li>`
      : `<li>Ouvre le menu du navigateur (⋮).</li><li>Choisis <b>Installer l'appli</b> (ou « Ajouter à l'écran d'accueil »).</li>`}</ol>
    <p class="muted">Sona s'ouvre alors en plein écran, sans la barre du navigateur, avec son icône.</p>`);
}

// ── Coquille ───────────────────────────────────────────────────────────────

// Les onglets de l'app iOS, dans le même ordre (barre du bas sur téléphone).
const TABS = [
  ["home", "Écouter", icons.listen],
  ["library", "Bibliothèque", icons.library],
  ["friends", "Amis", icons.friends],
  ["stats", "Stats", icons.stats],
  ["search", "Rechercher", icons.search],
  ["party", "Sessions", icons.headphones],
  ["radios", "Radios", icons.radio],
  ["clips", "Clips", icons.tv],
  ["ideas", "SonaBox", icons.bulb],
];
function renderShell() {
  const name = account.display_name || account.username;
  $("#root").innerHTML = `<div class="app">
    ${Sidebar.html()}
    <header class="topbar" id="topbar"></header>
    <header class="mhead" id="mhead"></header>
    <main class="content scroll" id="content"></main>
    ${desktop ? `<aside class="drawer" id="drawer" aria-label="Paroles et file d'attente">
      <div class="drawer-head"><div class="drawer-tabs"><button data-dtab="lyrics">Paroles</button><button data-dtab="credits">Crédits</button><button data-dtab="queue">À suivre</button></div>
        <button class="tbtn small" data-dfull title="Lecteur plein écran">${icons.miniPlayer}</button><button class="tbtn small" data-dclose title="Fermer">${icons.close}</button></div>
      <div class="drawer-body" id="drawer-body"></div></aside>` : ""}
    <div class="mp" id="mp"></div>
    <nav class="tabbar" aria-label="Navigation">${Sidebar.tabbarHtml()}</nav>
  </div>
  <section class="np" id="np" aria-label="Lecture en cours"></section>`;
  Sidebar.mount();
  Sidebar.bindTabbar();
  const content = $("#content");
  content.addEventListener("scroll", () => {
    const head = $("#mhead");
    if (!head) return;
    const title = $(".page-title, .hero h1, .ph-title h1, .profile-head h1, .pa-name", content);
    const immersive = title?.closest(".ph-hero");
    const limit = title ? (immersive || title).offsetTop + (immersive || title).offsetHeight - (immersive ? 90 : 50) : 30;
    if (immersive) Telephone.scrolled(content);
    head.classList.toggle("scrolled", content.scrollTop > Math.max(8, limit));
    head.classList.toggle("edge", content.scrollTop > 4);
  }, { passive: true });
  bindPullToRefresh(content);
  bindNowPlayingGestures();
  renderTopbar();
  renderNowPlaying();
  desktopReport(true);
}

const avatar = (url, name, cls = "avatar") => url
  ? `<img class="${cls}" src="${esc(url)}" alt="" loading="lazy">`
  : `<span class="${cls} avatar-fallback">${esc((name || "?")[0].toUpperCase())}</span>`;

async function loadSidebar() {
  const [smart, playlists] = await Promise.all([
    api(`/smart?tz=${encodeURIComponent(tz())}`).catch(() => []),
    api("/me/playlists").catch(() => []),
  ]);
  state.smart = smart;
  state.playlists = playlists;
  renderSidebarLists();
}

async function loadLiked() {
  const [tracks, albums, artists] = await Promise.all(["track", "album", "artist"].map((kind) =>
    api(`/library/${kind}?limit=500`).catch(() => ({ items: [] }))));
  state.liked = new Set((tracks.items || []).map(trackKey));
  state.likedAlbums = new Set((albums.items || []).map(trackKey));
  state.likedArtists = new Set((artists.items || []).map(trackKey));
}

async function loadSettings() {
  state.settings = await api("/settings").catch(() => null);
}

const tz = () => Intl.DateTimeFormat().resolvedOptions().timeZone || "Europe/Paris";

function markNav() { Sidebar.mark(); }

// ── Routes ────────────────────────────────────────────────────────────────
// Comme les onglets de l'app : chaque onglet garde sa pile de pages (album,
// artiste…), un appui sur l'onglet actif revient à sa racine, et le bouton
// retour du haut remonte la pile.

window.addEventListener("hashchange", () => token && account && route());
phoneScreen.addEventListener?.("change", () => { if (account) { renderTopbar(); renderNowPlaying(); route(); } });

const nav = { tab: "home", stacks: {}, titles: {}, scroll: {}, current: null };
let pageCleanup = null;
/** Ce qu'une page doit arrêter en partant (minuteries, son…). */
const onLeave = (fn) => { pageCleanup = fn; };

function selectTab(tab) {
  haptic();
  const stack = nav.stacks[tab] || [`#/${tab}`];
  if (tab === nav.tab) {
    if (stack.length > 1) { nav.stacks[tab] = [stack[0]]; location.hash = stack[0]; }
    else $("#content")?.scrollTo({ top: 0, behavior: "smooth" });
    return;
  }
  nav.tab = tab;
  const target = stack[stack.length - 1];
  if (location.hash === target) route(); else location.hash = target;
}

const go = (hash) => { location.hash = hash; };
function goBack() {
  const stack = nav.stacks[nav.tab] || [];
  go(stack.length > 1 ? stack[stack.length - 2] : `#/${nav.tab}`);
}

// ── Teinte de la page jusqu'à la barre de défilement ─────────────────────
// La teinte de la pochette (.hero-glow) vit dans la page, qui s'arrête avant la
// barre de défilement : une bande unie restait à droite. Sur grand écran, la
// teinte est donc peinte sous tout le panneau (barre comprise) et suit le défilement.
const cg = { el: null, img: null, seen: "" };

function placeContentGlow() {
  const c = $("#content");
  if (!cg.el || !c) return;
  const r = c.getBoundingClientRect();
  Object.assign(cg.el.style, { left: `${r.left}px`, top: `${r.top}px`, width: `${r.width}px`, height: `${r.height}px`, borderRadius: getComputedStyle(c).borderTopLeftRadius });
}

function syncContentGlow(content) {
  const app = $(".app");
  if (!app || isMobile()) { app?.classList.remove("has-cg"); return; }
  if (!cg.el || !cg.el.isConnected) {
    cg.el = document.createElement("div");
    cg.el.className = "content-glow";
    cg.el.setAttribute("aria-hidden", "true");
    cg.el.innerHTML = `<div class="cg-layer"><img alt=""></div>`;
    cg.img = $("img", cg.el);
    app.prepend(cg.el);
    new ResizeObserver(placeContentGlow).observe(content);
    window.addEventListener("resize", placeContentGlow);
    content.addEventListener("scroll", () => cg.el.style.setProperty("--sy", `${content.scrollTop}px`), { passive: true });
  }
  app.classList.add("has-cg");
  const src = $(".hero-glow img", content)?.getAttribute("src") || "";
  if (src !== cg.seen) {
    cg.seen = src;
    cg.el.classList.remove("on");
    if (src) { cg.img.src = src; void cg.el.offsetWidth; cg.el.classList.add("on"); }
  }
  cg.el.style.setProperty("--sy", `${content.scrollTop}px`);
  placeContentGlow();
}

// ── Pochette qui s'envole vers sa page ──────────────────────────────────────
// Un clic sur la pochette d'un album, d'une playlist ou d'un artiste : la
// pochette se détache de sa carte, reste là pendant le chargement, puis
// rejoint sa place sur la page en rebondissant un peu (ressort énergique).
const coverFlight = (() => {
  const reduce = matchMedia("(prefers-reduced-motion: reduce)");
  const ROUTES = /^#\/(album|dplaylist|playlist|artist|mix|smart|xrelease)\//;
  let flight = null;

  const drop = () => {
    if (!flight) return;
    clearTimeout(flight.timer);
    flight.clone.remove();
    flight = null;
  };

  document.addEventListener("click", (e) => {
    if (e.defaultPrevented || e.button || e.metaKey || e.ctrlKey || e.shiftKey || reduce.matches) return;
    const card = e.target.closest("a.card");
    if (!card || phoneUI() || e.target.closest("[data-play]") || !ROUTES.test(card.getAttribute("href") || "")) return;
    const art = card.querySelector(".art-wrap");
    if (!art) return;
    const r = art.getBoundingClientRect();
    if (r.width < 48 || r.bottom < 0 || r.top > innerHeight) return;
    drop();
    const clone = document.createElement("div");
    clone.className = `card flight-clone ${card.classList.contains("round") ? "round" : ""}`;
    clone.innerHTML = `<div class="art-wrap">${art.innerHTML}</div>`;
    $$(".play-fab", clone).forEach((n) => n.remove());
    Object.assign(clone.style, { left: `${r.left}px`, top: `${r.top}px`, width: `${r.width}px` });
    document.body.append(clone);
    // Garde-fou : la page n'arrive jamais (erreur, retour arrière) → la pochette disparaît.
    flight = { clone, from: r, timer: setTimeout(drop, 6000) };
  }, true);

  /** La page est affichée : la pochette part vers sa place. */
  function land() {
    const fl = flight;
    if (!fl) return;
    const target = $("#content .hero-art, #content .profile-avatar");
    const to = target?.getBoundingClientRect();
    if (!target || !to || to.width < 40) return drop();
    flight = null;
    clearTimeout(fl.timer);
    const dx = to.left - fl.from.left, dy = to.top - fl.from.top, k = to.width / fl.from.width;
    target.style.visibility = "hidden";
    target.style.animation = "none";
    // Les coins suivent le trajet : carte arrondie → pochette carrée (page de FEMTOGO), sans saut à l'arrivée.
    const px = (v) => parseFloat(v) || 0;
    const rFrom = px(getComputedStyle(fl.clone.firstElementChild).borderTopLeftRadius);
    const rTo = px(getComputedStyle(target).borderTopLeftRadius) / k;
    fl.clone.firstElementChild.animate([{ borderRadius: `${rFrom}px` }, { borderRadius: `${rTo}px` }],
      { duration: 640, easing: "cubic-bezier(.4, 0, .2, 1)", fill: "forwards" });
    const anim = fl.clone.animate([
      { transform: "translate(0, 0) scale(1) rotate(0deg)", offset: 0 },
      { transform: `translate(${dx * 0.55}px, ${dy * 0.55 - 26}px) scale(${1 + (k - 1) * 0.6}) rotate(-2.2deg)`, offset: 0.38 },
      { transform: `translate(${dx}px, ${dy}px) scale(${k}) rotate(0deg)`, offset: 1 },
    ], { duration: 640, easing: "cubic-bezier(.2, 1.35, .35, 1)", fill: "forwards" });
    const done = () => {
      clearTimeout(backup);
      target.style.visibility = "";
      target.style.animation = "";
      fl.clone.remove();
    };
    // Onglet en arrière-plan : le navigateur suspend les animations ; la pochette ne doit pas rester coincée.
    const backup = setTimeout(done, 1600);
    anim.onfinish = done;
    anim.oncancel = done;
  }
  return { land, cancel: drop, active: () => !!flight };
})();

async function route() {
  const hash = location.hash || "#/home";
  const parts = (hash.replace(/^#\//, "") || "home").split("/").map(decodeURIComponent);
  const content = $("#content");
  if (!content) return;
  const cleanup = pageCleanup;
  pageCleanup = null;
  try { cleanup?.(); } catch (e) { console.warn("page quittée :", e); }   // ne doit jamais empêcher d'ouvrir la page suivante
  // Comme dans l'app : ouvrir une fiche ferme le lecteur plein écran.
  if (state.npOpen) closeNowPlaying();
  $$(".sheet-wrap").forEach((w) => w.close?.());
  if (state.connect.open) closeDevices();
  if (nav.current) nav.scroll[nav.current] = content.scrollTop;
  // Pile de l'onglet : racine, page suivante, ou retour en arrière.
  if (phoneUI() && parts[0] === "radios") return location.replace("#/radio");   // la page des radios est un onglet sur téléphone
  if (phoneUI() && !Telephone.TABS.some(([id]) => id === nav.tab)) nav.tab = "home";
  const isRoot = phoneUI() ? Telephone.isRoot(parts) : TABS.some(([id]) => id === parts[0]);
  let direction = "none";
  if (isRoot) {
    nav.tab = parts[0];
    nav.stacks[nav.tab] = [hash];
  } else {
    const stack = (nav.stacks[nav.tab] ||= [`#/${nav.tab}`]);
    const i = stack.indexOf(hash);
    if (i >= 0) { direction = i < stack.length - 1 ? "back" : "none"; stack.length = i + 1; }
    else { stack.push(hash); direction = "push"; }
  }
  // Une autre page (pas le simple rafraîchissement de celle-ci) : animation d'arrivée.
  const opened = nav.current !== hash;
  nav.current = hash;
  markNav();
  renderHeader(parts, isRoot);
  if (direction !== "back") content.scrollTop = 0;
  const views = {
    home: viewHome, search: () => viewSearch(parts.slice(1).join("/") || ""),
    library: () => viewLibrary(parts[1] || "playlists"), playlists: () => viewLibrary("playlists"),
    album: () => viewAlbum(parts[1], parts[2]), artist: () => viewArtist(parts[1], parts[2]),
    xrelease: () => viewXRelease(parts[1], parts[2], parts[3], parts[4]),
    playlist: () => viewUserPlaylist(parts[1]), dplaylist: () => viewAlbum(parts[1], parts[2], true),
    smart: () => viewSmart(parts[1]), mix: () => viewMix(parts[1]),
    friends: () => SonaSocial.viewFriends(), friend: () => viewFriend(parts[1]), blend: () => viewBlend(parts[1]),
    ideas: () => SonaBox.view(), idea: () => SonaBox.detail(parts[1]),
    stats: viewStats, recent: viewRecent, radios: viewRadios, clips: () => ClipShow.view(), exclusives: () => viewExclusives(parts[1], parts[2]), party: () => viewParty(parts[1]),
    settings: () => settingsRoute(parts[1]), appearance: viewAppearance, link: () => viewLink(parts[1]), admin: () => SonaAdmin.view(parts[1]), s: () => viewShared(parts[1]), health: viewHealth, devices: viewDevices, status: viewStatus,
    ...(desktop ? { iphone: viewIphone } : {}),
    // Pages du téléphone : un lien ouvert sur ordinateur tombe sur l'équivalent.
    radio: viewRadios, genre: viewRadios, ...(phoneUI() ? Telephone.views(parts) : {}),
    ...(desktop?.cd ? { cd: viewCd } : {}),
  };
  const view = webOnly && !["link", "settings"].includes(parts[0]) ? () => viewAppOnly(parts) : views[parts[0]] || viewHome;
  const token_ = (route.seq = (route.seq || 0) + 1);
  // Thème GTA VI : la fiche d'artiste est reconnue tout de suite (son identifiant est dans l'adresse),
  // un album seulement une fois chargé (ses pages disent `gta.pending`).
  gta.pending = parts[0] === "artist" && GTA_ARTISTS.has(`${parts[1]}:${parts[2]}`);
  pnl.pending = parts[0] === "exclusives" && parts[1] === "pnl";
  if ((gta.pending && !gta.route) || (pnl.pending && !pnl.route)) { gta.route = gta.pending; pnl.route = pnl.pending; syncGta(); }
  try {
    const html = await view();
    if (token_ !== route.seq || html == null) return;
    gta.route = gta.pending;
    pnl.route = pnl.pending;
    syncGta();
    content.innerHTML = html;
    const pageEl = $(".page", content);
    if (pageEl && direction !== "none" && isMobile()) pageEl.classList.add(direction === "push" ? "push" : "pop");
    else if (pageEl && opened && !isMobile()) pageEl.classList.add(coverFlight.active() || pageEl.querySelector(".pa") ? "no-enter" : direction === "back" ? "enter-back" : "enter");
    bindPage(content);
    // Mode invité : invitation discrète à créer un compte.
    if (account?.guest && !["settings"].includes(parts[0])) {
      const banner = SonaUI.guestBanner();
      if (banner) { $(".page", content)?.insertAdjacentHTML("afterbegin", banner); SonaUI.bindGuestBanner(content); }
    }
    if (direction === "back" && nav.scroll[hash]) content.scrollTop = nav.scroll[hash];
    syncContentGlow(content);
    coverFlight.land();
  } catch (e) {
    coverFlight.cancel();
    if (token_ !== route.seq) return;
    gta.route = pnl.route = false;
    syncGta();
    content.innerHTML = page(`<div class="empty"><div class="big">${icons.warning}</div><h3>Impossible d'afficher cette page</h3><p>${esc(e.message)}</p></div>`);
  }
  const head = $(".page-title, .hero h1, .ph-title h1, .profile-head h1, .pa-name", content), title = head?.dataset.title || head?.textContent || "";
  if (phoneUI()) Telephone.opened();
  nav.titles[hash] = title;
  if (desktop) { pageBackdrop(content); pinButton(content); }
  $("#mhead .mh-title")?.replaceChildren(document.createTextNode(title));
  content.dispatchEvent(new Event("scroll"));
}

/** Barre du haut sur téléphone : retour, titre (qui apparaît en faisant
    défiler, comme les grands titres d'iOS) et réglages. */
function renderHeader(parts, isRoot) {
  const head = $("#mhead");
  if (!head) return;
  const stack = nav.stacks[nav.tab] || [];
  const prev = stack.length > 1 ? stack[stack.length - 2] : null;
  const tabLabel = TABS.find(([id]) => id === nav.tab)?.[1] || "Retour";
  const backLabel = prev ? (nav.titles[prev] || tabLabel) : tabLabel;
  head.className = `mhead ${phoneUI() && isRoot ? "root" : ""}`;
  head.innerHTML = phoneUI() ? Telephone.headerHtml(parts, isRoot) : `<div class="mh-left">${isRoot ? "" : `<button class="mh-back" data-mh="back">${icons.left}<span>${esc(backLabel.length > 14 ? "Retour" : backLabel)}</span></button>`}</div>
    <div class="mh-title"></div>
    <div class="mh-right">${parts[0] === "devices" ? "" : `<button class="mh-btn ${chosenDevice() ? "on" : ""}" data-mh="devices" aria-label="Appareils">${icons.devices}</button>`}${parts[0] === "settings" ? "" : `<button class="mh-btn" data-mh="settings" aria-label="Réglages">${icons.gear}</button>`}</div>`;
  head.onclick = (e) => {
    const act = e.target.closest("[data-mh]")?.dataset.mh;
    if (act === "back") goBack();
    if (act === "settings") go("#/settings");
    if (act === "devices") go("#/devices");
  };
}

/** Tirer vers le bas en haut d'une page : recharge (comme `.refreshable`). */
function bindPullToRefresh(content) {
  let startY = null, pulled = 0;
  const spinner = document.createElement("div");
  spinner.className = "ptr";
  spinner.innerHTML = `<span></span>`;
  content.before(spinner);
  content.addEventListener("touchstart", (e) => {
    startY = content.scrollTop <= 0 && !e.target.closest(".shelf, .track-grid, .ph-songs, input, .np") ? e.touches[0].clientY : null;
    pulled = 0;
  }, { passive: true });
  content.addEventListener("touchmove", (e) => {
    if (startY == null) return;
    pulled = Math.max(0, e.touches[0].clientY - startY);
    spinner.style.setProperty("--pull", Math.min(1, pulled / 90));
    spinner.classList.toggle("ready", pulled > 90);
  }, { passive: true });
  content.addEventListener("touchend", () => {
    if (startY != null && pulled > 90) { haptic(); spinner.classList.add("spin"); Telephone.stale(); route().finally(() => spinner.classList.remove("spin")); }
    startY = null;
    spinner.style.setProperty("--pull", 0);
    spinner.classList.remove("ready");
  });
}

const page = (inner) => `<div class="page">${inner}</div>`;
const skeleton = (title) => page(`<h1 class="page-title">${esc(title)}</h1>
  <div class="section"><div class="shelf">${Array.from({ length: 5 }, () => '<div><div class="skeleton sk-card"></div><div class="skeleton sk-line"></div></div>').join("")}</div></div>`);

// Données des pages, pour les actions (lecture d'une liste, etc.).
const registry = new Map();
let registrySeq = 0;
function register(tracks, name, ctx = null) {
  const id = `l${++registrySeq}`;
  registry.set(id, { tracks: (tracks || []).filter((t) => t && t.source && t.source_id), name, ctx });
  if (registry.size > 60) registry.delete(registry.keys().next().value);
  return id;
}

// ── Composants ─────────────────────────────────────────────────────────────

function shelf(title, items, { kind = "", more = "" } = {}) {
  if (!items.length) return "";
  return `<section class="section">
    <div class="section-head"><h2>${esc(title)}</h2>
      <div class="shelf-nav">${more}<button data-shelf="-1" aria-label="Précédent">${icons.left}</button><button data-shelf="1" aria-label="Suivant">${icons.right}</button></div></div>
    <div class="shelf ${kind}">${items.join("")}</div></section>`;
}

function card({ href, cover, covers, title, subtitle, round, play, hl = "", badge = "" }) {
  const art = covers && covers.length >= 4
    ? `<div class="mosaic">${covers.slice(0, 4).map((c) => `<img src="${esc(big(c, 300))}" alt="" loading="lazy">`).join("")}</div>`
    : `<img src="${esc(big(cover, 500))}" alt="" loading="lazy">`;
  return `<a class="card ${round ? "round" : ""}" href="${esc(href)}">
    <div class="art-wrap">${art}${badge ? `<span class="card-badge">${esc(badge)}</span>` : ""}${play ? `<button class="play-fab" data-play="${play}" aria-label="Lecture">${icons.play}</button>` : ""}</div>
    <div class="t">${hl ? hlHtml(title, hl) : esc(title)}</div>${subtitle ? `<div class="s">${esc(subtitle)}</div>` : ""}</a>`;
}

function feature({ href, cover, eyebrow, title, subtitle, play }) {
  return `<a class="feature" href="${esc(href)}">
    <div class="bg"><img src="${esc(big(cover, 800))}" alt="" loading="lazy"></div><div class="shade"></div>
    <div class="label"><div class="eyebrow">${esc(eyebrow)}</div><div class="title">${esc(title)}</div><div class="sub">${esc(subtitle || "")}</div></div>
    ${play ? `<button class="play-fab" data-play="${play}" aria-label="Lecture">${icons.play}</button>` : ""}</a>`;
}

function trackTable(tracks, name, { numbers = true, showAlbum = true, ctx = null, discs = false, solo = false, hl = "" } = {}) {
  tracks = (tracks || []).filter((t) => t && t.source && t.source_id);
  const mark = (text) => (hl ? hlHtml(text, hl) : esc(text));
  const list = register(tracks, name, ctx);
  // Résultats de recherche : toucher un titre ne met que lui en lecture (voir playFromSearch).
  if (solo) registry.get(list).solo = true;
  const current = state.queue[state.index];
  // Album en plusieurs disques : un intitulé « Disque N » avant chacun, et la
  // numérotation repart de 1 à chaque disque.
  const multi = discs && discOf(tracks) > 1;
  return `<div class="tracks" data-list="${list}">${tracks.map((t, i) => {
    const on = sameTrack(t, current);
    const liked = state.liked.has(`${t.source}:${t.source_id}`);
    const head = multi && (i === 0 || t.disc_number !== tracks[i - 1].disc_number)
      ? `<div class="disc-head">${icons.disc} Disque ${t.disc_number || 1}</div>` : "";
    const num = multi && t.track_number ? t.track_number : i + 1;
    const sf = t.exclusive ? splitFeat(t.title) : { title: t.title, feat: "" };
    return `${head}<div class="tr ${on ? "current" : ""}" data-i="${i}" role="button" tabindex="0">
      <span class="n">${on ? bars() : `<span>${numbers ? num : ""}</span>`}${icons.play}</span>
      <img ${art(t, 120)} alt="" loading="lazy">
      <span style="min-width:0"><div class="ti">${mark(sf.title)}${tagHtml(t)}</div>
        <div class="ar">${t.artist_source_id ? `<span class="link" data-artist="${esc(artistSrc(t))}/${esc(t.artist_source_id)}">${mark(t.artist)}</span>` : mark(t.artist)}${featHtml(t, true)}${sf.feat ? ` <span class="feat">(feat. ${esc(sf.feat)})</span>` : ""}</div></span>
      <span class="al">${t.exclusive ? esc((!isAlbumTrack(t) && t.year) || "") : showAlbum && t.album ? (t.album_source_id ? `<span class="link" data-album="${esc(t.source)}/${esc(t.album_source_id)}">${esc(t.album)}</span>` : esc(t.album)) : ""}</span>
      <span class="d">${offlineHas(t) ? `<span class="dl-mark" title="Disponible hors ligne">${icons.download}</span>` : ""}${t.duration_seconds ? fmt(t.duration_seconds) : ""}</span>
      <span class="acts">
        <button data-act="next" title="Lire ensuite">${icons.nextUp}</button>
        <button data-act="like" class="${liked ? "liked" : ""}" title="${liked ? "Dans tes favoris" : "Ajouter aux favoris"}">${liked ? icons.heartFill : icons.heart}</button>
        <button data-act="more" title="Plus d'options">${icons.more}</button>
      </span></div>`;
  }).join("")}</div>`;
}

/** Nombre de disques d'une liste de titres (1 si la source ne le dit pas). */
const discOf = (tracks) => Math.max(1, ...tracks.map((t) => t.disc_number || 1));

function trackGrid(tracks, name, { solo = false } = {}) {
  tracks = (tracks || []).filter((t) => t && t.source && t.source_id);
  const list = register(tracks, name);
  if (solo) registry.get(list).solo = true;
  const current = state.queue[state.index];
  return `<div class="track-grid" data-list="${list}">${tracks.map((t, i) => `
    <button class="mini ${sameTrack(t, current) ? "current" : ""}" data-i="${i}">
      <img src="${esc(big(t.cover_url, 120))}" alt="" loading="lazy">
      <span style="min-width:0"><div class="t">${esc(t.title)}${tagHtml(t)}</div><div class="s">${esc(t.artist)}${featHtml(t)}</div></span>
      <span></span></button>`).join("")}</div>`;
}

function hero(options) {
  if (phoneUI()) return Telephone.hero(options);
  const { cover, covers, kind, title, by, byHref, byHtml, info, list, round, extra = "" } = options;
  const art = covers && covers.length >= 4 && !cover
    ? `<div class="hero-art mosaic">${covers.slice(0, 4).map((c) => `<img src="${esc(big(c, 300))}" alt="">`).join("")}</div>`
    : `<img class="hero-art ${round ? "round" : ""}" src="${esc(big(cover || covers?.[0], 600))}" alt="">`;
  return `<div class="hero">
    <div class="hero-glow"><img src="${esc(big(cover || covers?.[0], 300))}" alt=""></div>
    ${art}
    <div class="hero-text"><div class="kind">${esc(kind)}</div><h1>${esc(title)}</h1>
      ${byHtml ? `<div class="by">${byHtml}</div>` : by ? (byHref ? `<a class="by link" href="${esc(byHref)}">${esc(by)}</a>` : `<div class="by">${esc(by)}</div>`) : ""}
      ${info ? `<div class="info">${esc(info)}</div>` : ""}
      ${list || extra ? `<div class="actions">${list ? `<button class="btn" data-play="${list}">${icons.play} Lecture</button>
        <button class="btn ghost" data-shuffle="${list}">${icons.shuffle} Aléatoire</button>` : ""}${extra}</div>` : ""}
    </div></div>`;
}

// L'API et les réactions gardent l'emoji comme donnée (les apps le lisent) ; le web montre l'icône.
const EMOJI_ICONS = { "🔥": "flame", "😂": "laugh", "😍": "loveFace", "🥹": "tear", "🤯": "zap", "👏": "thumb", "🙌": "hand", "🎉": "party", "💃": "note", "🎤": "mic", "❤️": "heartFill", "💘": "heartFill", "🔁": "repeat", "🌙": "moon", "🧭": "compass", "🎨": "palette", "🌅": "sunrise", "🎧": "headphones", "🌧️": "rain", "❄️": "snow", "☀️": "sun", "😎": "glasses", "☁️": "cloud" };
const emo = (e) => icons[EMOJI_ICONS[e]] || esc(e);
const empty = (icon, title, text) => `<div class="empty"><div class="big">${icon}</div><h3>${esc(title)}</h3><p>${esc(text)}</p></div>`;

function bindPage(root) {
  if (!root) return; // la page a changé avant la fin d'un affichage : plus rien à brancher
  if (phoneUI()) Telephone.wire(root);
  // Page ouverte : ses premiers titres sont les plus probables.
  const first = $("[data-play]", root)?.dataset.play || $("[data-list]", root)?.dataset.list;
  if (first) listenAhead(registry.get(first)?.tracks.slice(0, 2), 900);
  $$(".rc", root).forEach((el) => radioSight.observe(el));
  $$("[data-shelf]", root).forEach((b) => (b.onclick = () => {
    const el = b.closest(".section").querySelector(".shelf, .track-grid");
    el.scrollBy({ left: el.clientWidth * Number(b.dataset.shelf) * 0.9, behavior: "smooth" });
  }));
  $$("[data-play]", root).forEach((b) => (b.onclick = (e) => {
    e.preventDefault(); e.stopPropagation();
    const data = registry.get(b.dataset.play);
    if (data?.tracks.length) playList(data.tracks, 0, data.name);
  }));
  $$("[data-shuffle]", root).forEach((b) => (b.onclick = () => {
    const data = registry.get(b.dataset.shuffle);
    if (data?.tracks.length) { state.shuffle = true; playList(shuffled(data.tracks), 0, data.name); renderTopbar(); }
  }));
  $$("[data-list]", root).forEach((listEl) => {
    const data = registry.get(listEl.dataset.list);
    ClipShow.mark(listEl, data.tracks);
    listEl.addEventListener("click", (e) => {
      const artist = e.target.closest("[data-artist]");
      if (artist) { e.stopPropagation(); location.hash = `#/artist/${artist.dataset.artist}`; return; }
      const album = e.target.closest("[data-album]");
      if (album) { e.stopPropagation(); location.hash = `#/album/${album.dataset.album}`; return; }
      const row = e.target.closest("[data-i]");
      if (!row || !data) return;
      const track = data.tracks[+row.dataset.i];
      const act = e.target.closest("[data-act]");
      if (act?.dataset.act === "like") { e.stopPropagation(); toggleLike(track, act); return; }
      if (act?.dataset.act === "next") { e.stopPropagation(); playNext(track); return; }
      if (act?.dataset.act === "more") { e.stopPropagation(); trackMenu(track, data.ctx, +row.dataset.i); return; }
      haptic();
      if (data.solo) playFromSearch(track); else playList(data.tracks, +row.dataset.i, data.name);
    });
    // Appui long (téléphone) ou clic droit (ordinateur) : le menu du titre.
    listEl.addEventListener("contextmenu", (e) => {
      const row = e.target.closest("[data-i]");
      if (!row || !data) return;
      e.preventDefault();
      haptic();
      trackMenu(data.tracks[+row.dataset.i], data.ctx, +row.dataset.i);
    });
    listEl.addEventListener("keydown", (e) => {
      if (e.key === "Enter" && e.target.dataset.i && data) {
        if (data.solo) playFromSearch(data.tracks[+e.target.dataset.i]); else playList(data.tracks, +e.target.dataset.i, data.name);
      }
    });
  });
}

// ── Pages ─────────────────────────────────────────────────────────────────

function greeting() {
  const h = new Date().getHours();
  return h < 5 ? "Bonne nuit" : h < 12 ? "Bonjour" : h < 18 ? "Bon après-midi" : "Bonsoir";
}

const playsToTracks = (plays, limit = 24) => {
  const seen = new Set();
  return plays.filter((p) => p.source && p.source_id && !seen.has(trackKey(p)) && seen.add(trackKey(p))).slice(0, limit);
};

function tile({ href, icon, title, subtitle, tone = "", data = "" }) {
  return `<a class="tile ${tone}" ${href ? `href="${esc(href)}"` : 'role="button" tabindex="0"'} ${data}>
    <span class="tile-icon">${icon}</span><span class="tile-text"><span class="t">${esc(title)}</span><span class="s">${esc(subtitle)}</span></span>${icons.right}</a>`;
}

async function viewHome() {
  $("#content").innerHTML = skeleton("Écouter");
  const [mixes, recent, releases, playlists, liveParties, exclusivesAll, dump] = await Promise.all([
    api("/home/mixes").catch(() => []),
    api("/plays/recent?limit=80").catch(() => []),
    api("/releases").catch(() => []),
    api("/me/playlists").catch(() => state.playlists),
    api("/party/active").catch(() => []),
    api("/exclusives").then((r) => r.tracks).catch(() => []),
    api(`/stats/sonadump?tz=${encodeURIComponent(tz())}`).catch(() => null),
  ]);
  const lists = { recent: playsToTracks(recent).slice(0, 20), excl: exclusivesAll.slice(0, 20) };
  const mine = playlists.filter((p) => p.import_status !== "importing").slice(0, 20);
  const name = (account.display_name || account.username || "").split(" ")[0];
  const parties = liveParties.filter((p) => !p.joined);
  const songs = (key) => lists[key].map((t, i) => `<button type="button" class="song-card" data-song="${key}:${i}">
    <img src="${esc(big(t.cover_url, 300))}" alt=""><b>${esc(t.title)}</b><span>${esc(t.artist)}</span></button>`);
  const rows = [
    shelf("Pour toi", mixes.filter((m) => m.tracks.length).map((m) => feature({
      href: `#/mix/${encodeURIComponent(m.id)}`, cover: m.covers[0], eyebrow: "Mix Sona", title: m.title, subtitle: m.subtitle,
      play: register(m.tracks, m.title),
    })), { kind: "large" }),
    shelf("Écoutés récemment", songs("recent"), { more: `<a class="more" href="#/recent">Tout voir</a>` }),
    // Compte tout neuf : ni favoris ni playlists, l'accueil garde son message de bienvenue.
    shelf("Tes playlists", mine.length || state.liked.size ? [favoritesCard(state.liked.size), ...mine.map((p) => card({
      href: `#/playlist/${p.id}`, cover: p.cover_url || (p.covers || [])[0], covers: p.cover_url ? null : p.covers, title: p.name, subtitle: plural(p.track_count, "titre"),
    }))] : []),
    shelf("Nouvelles sorties", releases.map((r) => card({
      href: `#/album/${r.source}/${r.source_id}`, cover: r.cover_url, title: r.title, subtitle: `${r.artist} · ${r.kind}`,
    }))),
    exclusivesPoster(exclusivesAll) + shelf("Derniers exclus", songs("excl"), { more: `<a class="more" href="#/exclusives">Tout voir</a>` }),
  ];
  // Les exclus tout de suite après les mix : ils ne sont nulle part ailleurs.
  rows.splice(2, 0, rows.pop());
  const quiet = rows.every((r) => !r);
  rows.splice(4, 0, SonaBox.homeBlock());
  setTimeout(() => {
    $("[data-sonadump]")?.addEventListener("click", (e) => openRecap("year", Number(e.currentTarget.dataset.sonadump)));
    $("[data-install]")?.addEventListener("click", installApp);
    $("[data-install-close]")?.addEventListener("click", () => { store.set("sona.installDismissed", "1"); $("#install").replaceChildren(); });
    $("[data-recognize]")?.addEventListener("click", (e) => { e.preventDefault(); recognizeSheet(); });
    $("[data-car-open]")?.addEventListener("click", Voiture.open);
    $$("[data-song]").forEach((b) => (b.onclick = () => {
      const [key, i] = b.dataset.song.split(":");
      playList(lists[key], +i, key === "recent" ? "Écoutés récemment" : "Exclus");
    }));
  });
  const lives = `${party.state ? `<a class="live-pill" href="#/party">${bars()} Écoute ensemble en cours · ${esc(party.state.code)}</a>` : ""}
    ${parties.map((p) => `<a class="live-pill" href="#/party/${esc(p.code)}">${icons.headphones} ${esc(p.host_name || "Un ami")} écoute en groupe — rejoindre</a>`).join("")}`;
  // La carte du Sonadump reste sur l'accueil en saison (décembre et janvier) ; le reste de l'année il vit dans Stats.
  const season = dump?.available && (dump.offset === 0 || new Date().getMonth() === 0);
  const banners = `<div id="install">${installBanner()}</div><div id="resume">${resumeCard()}</div>${lives}${season ? sdEntry(dump) : ""}`;
  // L'application Windows a l'accueil v3 (accueil.js) : ses mixes et ses écoutes, puis les mêmes autres rangées.
  if (desktop) return accueilV3({ name, mixes, recent: playsToTracks(recent, 36), top: banners, bottom: rows.slice(2).join("") });
  // Accueil « Classique » (v2.5) : des rangées, rien à apprendre.
  return page(`<header class="home-head"><h1 class="page-title">${greeting()}${name ? `, ${esc(name)}` : ""}</h1>
      <div class="home-actions"><a class="btn ghost" href="#/party">${icons.headphones} Écoute ensemble</a>
        ${canRecognize() ? `<button class="btn ghost" data-recognize>${icons.wave} Reconnaître un titre</button>` : ""}
        ${desktop ? "" : `<button class="btn ghost" data-car-open>${Voiture.icon()} Mode voiture</button>`}</div></header>
    ${banners}
    ${quiet ? empty(icons.note, "Rien encore ici", "Lance une radio ou cherche un titre : ton historique et tes mix apparaîtront ici.") : ""}
    ${rows.join("")}`);
}

/** Gros « pixels » blancs, en trois calques qui respirent à tour de rôle (trois animations par cover,
 * pas une par carré). Le tirage dépend de la radio : chaque cover garde son propre motif. */
function radioPixels(id) {
  let seed = [...String(id)].reduce((n, c) => (n * 31 + c.charCodeAt(0)) >>> 0, 7) || 1;
  const rand = () => { seed ^= seed << 13; seed >>>= 0; seed ^= seed >>> 17; seed ^= seed << 5; seed >>>= 0; return seed / 4294967296; };
  const layers = ["", "", ""];
  for (let y = 0; y < 5; y++) {
    for (let x = 0; x < 5; x++) {
      if (rand() < 0.3) continue;
      layers[Math.floor(rand() * 3)] += `<rect x="${x + 0.04}" y="${y + 0.04}" width=".92" height=".92" rx=".07" fill-opacity="${(0.05 + rand() * rand() * 0.5).toFixed(2)}"/>`;
    }
  }
  return layers.map((rects) => `<svg class="rc-px" viewBox="0 0 5 5" aria-hidden="true">${rects}</svg>`).join("");
}

/** Le titre en grand ; la taille suit le mot le plus long pour qu'aucun ne déborde. */
function radioArt(r) {
  const words = r.title.split(/\s+/);
  const size = Math.min(21, 112 / Math.max(...words.map((w) => w.length))).toFixed(1);
  return `${radioPixels(r.id)}<span class="rc-title" style="font-size:${size}cqw" aria-hidden="true">${words.map(esc).join("<br>")}</span>
    <img class="rc-star" src="${esc(`${SERVER}/radios/${encodeURIComponent(r.id)}/cover`)}" alt="" loading="lazy" onerror="this.remove()">
    <svg class="rc-logo" viewBox="0 0 64 64" aria-hidden="true"><use href="#sona-mark"/></svg>`;
}

/** Comme YouTube : un squelette, dessiné seulement quand la cover approche de l'écran ; et seules les
 * covers visibles s'animent (47 en même temps faisaient ramer la page des radios). */
const radioSight = new IntersectionObserver((entries) => entries.forEach(({ target, isIntersecting }) => {
  if (isIntersecting && target.classList.contains("skeleton")) {
    target.innerHTML = radioArt({ id: target.dataset.rc, title: target.dataset.title });
    target.classList.remove("skeleton");
  }
  target.classList.toggle("live", isIntersecting);
  if (!target.isConnected) radioSight.unobserve(target);
}), { rootMargin: "120px" });

const radioCard = (r) => `<a class="card radio-card" href="#" data-radio="${esc(r.id)}" data-title="${esc(r.title)}">
  <div class="art-wrap"><span class="rc skeleton" data-rc="${esc(r.id)}" data-title="${esc(r.title)}"></span><span class="play-fab">${icons.play}</span></div>
  <div class="t">${esc(r.title)}</div><div class="s">Radio</div></a>`;

let radioCache = null;
const radioGroups = async () => (radioCache ||= await api("/browse/radios"));

async function startRadio(id, title) {
  toast(`Radio « ${title} »…`);
  try {
    await playStation(title, () => api(`/radios/${encodeURIComponent(id)}/tracks`));
  } catch (e) { toast(e.message); }
}

async function viewRadios() {
  $("#content").innerHTML = skeleton("Radios");
  const groups = await radioGroups();
  setTimeout(() => $$("[data-radio]").forEach((b) => (b.onclick = (e) => { e.preventDefault(); startRadio(b.dataset.radio, b.dataset.title); })));
  return page(`<h1 class="page-title">Radios</h1><p class="page-sub">Une station par univers : elle ne s'arrête jamais.</p>
    ${groups.map((g) => shelf(g.title, g.radios.map(radioCard))).join("")}`);
}

// ── Exclus ───────────────────────────────────────────────────────────────

/** Les exclus rangés par artiste. Un artiste à identités (FEMTOGO…) s'affiche « FEMTO (archives) » avec le sceau SPK. */
function exclusiveGroups(tracks) {
  const groups = new Map();
  for (const t of tracks) {
    const key = pnlMember(t.artist) ? "pnl" : t.artist_source_id ? `${t.artist_source}:${t.artist_source_id}` : `n:${fold(t.artist)}`;
    if (!groups.has(key)) groups.set(key, { key, source: t.artist_source, id: t.artist_source_id, names: new Map(), tracks: [] });
    const g = groups.get(key);
    g.tracks.push(t);
    g.names.set(t.artist, (g.names.get(t.artist) || 0) + 1);
  }
  return [...groups.values()].map((g) => {
    const isPnl = g.key === "pnl";
    const archive = !isPnl && g.tracks.some((t) => t.persona);
    // Le nom le plus fréquent : chez un artiste à identités, chaque titre porte le nom de son identité.
    const name = [...g.names.entries()].sort((a, b) => b[1] - a[1])[0][0];
    return {
      ...g, name, archive, pnl: isPnl, label: isPnl ? "PNL" : archive ? ARCHIVE_NAME : name,
      tracks: g.tracks.sort((a, b) => (a.persona || "").localeCompare(b.persona || "", "fr") || (a.album || "").localeCompare(b.album || "", "fr")
        || (a.track_number || 0) - (b.track_number || 0) || a.title.localeCompare(b.title, "fr")),
    };
  });
}
const SPK_LOGO = "img/spk.png";
// shortcut: tout artiste à identités s'appelle « FEMTO » et prend le sceau SPK (un seul existe) ; donner un nom et une image par artiste dès qu'un deuxième arrive.
const ARCHIVE_NAME = "FEMTO";
// shortcut: image de profil posée dans web/img, pas de champ serveur ; en ajouter un si d'autres artistes en veulent une.
const ARTIST_IMAGE = { "exclusive:zecki": "img/zecki.jpg", "deezer:252768072": "img/saif.jpg", "deezer:270946182": "img/pato.jpg", "deezer:348116081": "img/chems.jpg", "exclusive:strano": "img/strano.jpg", "deezer:9197980": "img/damso.jpg", "deezer:162070292": "img/kerchak.jpg", "deezer:5542343": "img/ninho.jpg", "deezer:121672292": "img/werenoi.jpg", "exclusive:enk2": "img/enk2.jpg", "deezer:7668530": "img/ziak.jpg", "deezer:2957": "img/zed.jpg", "deezer:135429392": "img/blk140.jpg" };
const ARTIST_NOTE = { "exclusive:zecki": "Exclu spécial Sona · Prod, écriture : tout fait en solo" };
const artistImage = (g) => ARTIST_IMAGE[g.key] || g.tracks[0].cover_url;

/** Artiste d'une plateforme (Saïf, Pato, Chems…) : sa vraie page, où ses exclus sont en haut ; les autres ont leur fiche d'exclus. */
const exclusiveHref = (g) => (!g.pnl && g.id && (g.source === "deezer" || g.archive) ? `#/artist/${esc(g.source)}/${esc(g.id)}` : `#/exclusives/${encodeURIComponent(g.key)}`);
const exclusiveCard = (g, privacy) => `<a class="xa ${g.archive ? "xa-archive" : g.pnl ? "xa-pnl" : ""}" href="${exclusiveHref(g)}">
      <div class="xa-pic"><img src="${esc(g.pnl ? pnlCover(PNL_ART, 500) : g.archive ? SPK_LOGO : artistImage(g))}" alt="" loading="lazy"></div>
      <div class="xa-name">${esc(g.label)}${g.archive ? `<small>(archives)</small>` : ""}</div>
      <div class="xa-count">${exclusiveCount(g.tracks)}${isPrivateArtist(g, privacy) ? ` · ${icons.lock} Privé` : ""}</div></a>`;

/** Les exclus dans « Écouter » : une affiche (tout lire, tout voir), puis les artistes qui en ont le plus. */
function exclusivesPoster(tracks) {
  if (!tracks.length) return "";
  const covers = [...new Set(tracks.map((t) => t.cover_url).filter(Boolean))].slice(0, 10);
  const wall = covers.length ? Array.from({ length: 18 }, (_, i) => `<img src="${esc(big(covers[(i + Math.floor(i / 6)) % covers.length], 300))}" alt="" loading="lazy">`).join("") : "";
  const s = tracks.length > 1 ? "s" : "";
  const artists = exclusiveGroups([...tracks]).sort((a, b) => b.tracks.length - a.tracks.length).slice(0, 12);
  return `<section class="section xh-section"><div class="xh"><div class="xh-wall" aria-hidden="true">${wall}</div>
      <div class="xh-text"><small>${icons.sparkles} Seulement sur Sona</small><h2>Exclus</h2><p>${tracks.length} titre${s} inédit${s}, introuvable${s} ailleurs</p>
        <div><button class="btn" data-play="${register(tracks, "Exclus")}">${icons.play} Tout lire</button><a class="btn ghost" href="#/exclusives">Tout voir</a></div></div></div>
    <div class="shelf xh-artists">${artists.map((g) => exclusiveCard(g)).join("")}</div></section>`;
}

async function viewExclusives(artistKey, album) {
  $("#content").innerHTML = skeleton("Exclus");
  const [{ tracks, album_tracks: albumTracks = [] }, status, privacy] = await Promise.all([api("/exclusives"), api("/exclusives/status").catch(() => ({})), artistPrivacy()]);
  // Un artiste dont les titres sont tous rangés dans des albums a sa place ici aussi.
  const artists = exclusiveGroups([...tracks, ...albumTracks]);
  // La carte PNL est toujours là, même avant le premier titre.
  if (!artists.some((g) => g.pnl)) artists.push({ key: "pnl", pnl: true, name: "PNL", label: "PNL", tracks: [] });
  const sel = artistKey ? artists.find((g) => g.key === artistKey) : null;
  // Une archive (FEMTO) a une seule page : la vraie, avec ses identités et ses sorties.
  if (sel?.archive && sel.id && !album) return viewPersonaArtist(sel.source, sel.id, { source: sel.source, source_id: sel.id, name: ARCHIVE_NAME });
  if (sel) setTimeout(() => bindPrivacy(sel, privacy));
  if (sel) return sel.pnl ? viewPnl(sel) : album ? viewExclusivesRelease(sel, album) : viewExclusivesArtist(sel, privacy);
  setTimeout(() => $("[data-excl-add]")?.addEventListener("click", () => exclusiveSheet()));
  const playAll = tracks.length ? register(tracks, "Exclus") : "";
  const ui = { q: "", sort: "az" };
  // Artiste d'une plateforme (Saïf, Pato, Chems…) : sa vraie page, où ses exclus sont en haut ; les autres ont leur fiche d'exclus.
  const cardHtml = (g) => exclusiveCard(g, privacy);
  const draw = () => {
    const q = fold(ui.q);
    const shown = artists.filter((g) => !q || fold(g.name).includes(q) || fold(g.label).includes(q))
      .sort(ui.sort === "count" ? (a, b) => b.tracks.length - a.tracks.length || a.label.localeCompare(b.label, "fr") : (a, b) => a.label.localeCompare(b.label, "fr"));
    const host = $("#xa-list");
    if (!host) return;
    host.innerHTML = shown.length ? shown.map(cardHtml).join("") : empty(icons.sparkles, "Aucun artiste", "Aucun artiste ne correspond à cette recherche.");
    $("#xr-count").textContent = plural(shown.length, "artiste");
  };
  setTimeout(() => {
    $("#xr-q")?.addEventListener("input", (e) => { ui.q = e.target.value; draw(); });
    $$("[data-xr-sort]").forEach((b) => (b.onclick = () => {
      ui.sort = b.dataset.xrSort;
      $$("[data-xr-sort]").forEach((x) => x.classList.toggle("on", x === b));
      draw();
    }));
    draw();
  });
  return page(`<h1 class="page-title">Exclus</h1>
    <p class="page-sub">Des titres inédits, introuvables ailleurs : choisis un artiste pour voir ses exclus.</p>
    <div class="pill-row tight">${tracks.length ? `<button class="btn" data-play="${playAll}">${icons.play} Tout lire</button>` : ""}
      ${status.can_add ? `<button class="btn ghost" data-excl-add>${icons.plus} Ajouter un exclu</button>` : ""}</div>
    ${privacy?.artists.length ? `<p class="muted">Les artistes privés ne se voient que par toi et les comptes que tu as choisis.</p>` : ""}
    ${artists.length ? `<div class="xr-bar"><input class="field" id="xr-q" type="search" placeholder="Chercher un artiste…" autocomplete="off">
        <div class="xr-sort"><button class="on" data-xr-sort="az">A–Z</button><button data-xr-sort="count">Plus d'exclus</button></div><span class="muted" id="xr-count"></span></div>
      <div class="xa-grid" id="xa-list"></div>`
      : empty(icons.sparkles, "Aucun exclu pour le moment", status.can_add ? "Ajoute ton premier titre inédit avec le bouton ci-dessus." : "Les titres inédits ajoutés par l'admin apparaîtront ici.")}
    ${status.enabled === false ? `<p class="muted">Stockage non configuré : renseigne DISCORD_STORAGE_WEBHOOK sur le serveur.</p>` : ""}`);
}

/** « 3 exclus », « 4 titres » (rangés dans un album, sans étiquette), ou les deux. */
function exclusiveCount(tracks) {
  const albums = tracks.filter(isAlbumTrack).length, own = tracks.length - albums;
  return [own && plural(own, "exclu"), albums && plural(albums, "titre")].filter(Boolean).join(" · ") || plural(0, "exclu");
}

// ── Artistes privés : le propriétaire choisit qui les voit. Le serveur filtre tout ; ici, seulement le réglage. ──

const artistPrivacy = () => (isOwner() ? api("/exclusives/privacy").catch(() => null) : null);
const privacyOf = (g, privacy) => privacy?.artists.find((a) => a.source === g.source && a.source_id === g.id);
const isPrivateArtist = (g, privacy) => !!privacyOf(g, privacy);
const privacyButton = (g, privacy) => (privacy && g.id && !g.pnl ? `<button class="btn ghost" data-artist-privacy>${icons.lock} ${isPrivateArtist(g, privacy) ? "Privé" : "Qui peut voir"}</button>` : "");
const bindPrivacy = (g, privacy) => $("[data-artist-privacy]")?.addEventListener("click", () => privacySheet(g, privacyOf(g, privacy)));

function privacySheet(g, current) {
  const allowed = new Map((current?.accounts || []).map((a) => [a.uid, a.name]));
  let found = [], seq = 0, timer = 0;
  const wrap = openSheet(`<h2 class="sheet-title">Qui peut voir ${esc(g.label)} ?</h2>
    <label class="switch-row card-row"><span><b>Artiste privé</b><small>Son profil et ses sons n'existent que pour toi et les comptes choisis</small></span><input type="checkbox" data-private ${current ? "checked" : ""}><i></i></label>
    ${g.source === "exclusive" ? "" : `<p class="muted small-note">Sa page ${g.source === "deezer" ? "Deezer" : "d'origine"} reste visible : seuls les sons ajoutés ici sont cachés.</p>`}
    <div data-who><h3 class="set-head">Comptes autorisés</h3><div class="set-group" data-allowed></div>
      <input class="field" type="search" data-find placeholder="Ajouter un compte par pseudo" autocomplete="off" aria-label="Chercher un compte"><div class="set-group" data-found></div></div>
    <div class="pill-row"><button type="button" class="btn ghost" data-cancel>Annuler</button><button type="button" class="btn" data-save>Enregistrer</button></div>`, { cls: "privacy-sheet" });
  const box = $("[data-private]", wrap), input = $("[data-find]", wrap);
  const row = (uid, name, label, action) => `<div class="set-row"><span class="set-text"><b>@${esc(name)}</b></span><button type="button" class="btn small ghost" data-${action}="${esc(uid)}" aria-label="${label} @${esc(name)}">${label}</button></div>`;
  const draw = () => {
    $("[data-who]", wrap).hidden = !box.checked;
    $("[data-allowed]", wrap).innerHTML = [...allowed].map(([uid, name]) => row(uid, name, "Retirer", "drop")).join("") || `<p class="set-row muted">Personne d'autre que toi.</p>`;
    $("[data-found]", wrap).innerHTML = found.filter((u) => !allowed.has(u.id)).map((u) => row(u.id, u.username, "Ajouter", "pick")).join("");
  };
  box.onchange = draw;
  input.oninput = () => {
    clearTimeout(timer);
    const q = input.value.trim().replace(/^@/, ""), mine = ++seq;
    if (q.length < 2) { found = []; return draw(); }
    timer = setTimeout(async () => {
      try {
        const list = await Sona.social.rpc("admin_list_users", { p_search: q, p_limit: 8 });
        if (mine !== seq) return;
        found = (list || []).filter((u) => !u.is_guest && u.id !== account.id); // un compte temporaire disparaît
        draw();
      } catch (e) { toast(e.message); }
    }, 250);
  };
  wrap.addEventListener("click", (e) => {
    const pick = e.target.closest("[data-pick]"), drop = e.target.closest("[data-drop]");
    if (pick) allowed.set(pick.dataset.pick, found.find((u) => u.id === pick.dataset.pick)?.username || "");
    if (drop) allowed.delete(drop.dataset.drop);
    if (pick || drop) draw();
  });
  $("[data-cancel]", wrap).onclick = () => wrap.close();
  $("[data-save]", wrap).onclick = async (e) => {
    e.target.disabled = true;
    try {
      await api(`/exclusives/privacy/${encodeURIComponent(g.source)}/${encodeURIComponent(g.id)}`, { method: "PUT", body: JSON.stringify({ private: box.checked, accounts: [...allowed].map(([uid, name]) => ({ uid, name })) }) });
      wrap.close();
      toast(!box.checked ? `${g.label} est visible de tous` : allowed.size ? `${g.label} : toi et ${plural(allowed.size, "compte")}` : `${g.label} : toi seulement`);
      route();
    } catch (err) { toast(err.message); e.target.disabled = false; }
  };
  draw();
}

/** Les sons téléchargés d'un artiste devenu privé sont effacés de l'appareil dès qu'il revient en ligne. */
async function forgetHiddenDownloads() {
  if (!offline.meta.some((t) => t.source === "exclusive")) return;
  let list;
  try { list = await api("/exclusives"); } catch { return; }
  if (!list.album_tracks) return; // serveur pas encore à jour : on ne sait pas
  const known = new Set([...list.tracks, ...list.album_tracks].map((t) => t.source_id));
  for (const t of offline.meta.filter((m) => m.source === "exclusive" && !known.has(m.source_id))) await offlineRemove(t);
}

/** La page de PNL : les titres à deux, puis les deux frères côte à côte, N.O.S à gauche et Ademo à droite
 * comme sur la pochette de « Deux frères » (selon le nom d'artiste du titre). */
function viewPnl(g) {
  const all = g.tracks.length ? register(g.tracks, "PNL") : "";
  const section = (name, side) => {
    const list = g.tracks.filter((t) => pnlMember(t.artist) === name);
    return `<section class="section pnl-sec pnl-${side}"><div class="section-head"><h2>${name}</h2><span class="muted">${plural(list.length, "titre")}</span></div>
      ${list.length ? trackTable(list, name, { showAlbum: false, numbers: false }) : `<p class="muted">Rien ici pour le moment.</p>`}</section>`;
  };
  return page(`<header class="pnl-head"><a class="pnl-back" href="#/exclusives">Exclus</a>
      <img class="pnl-art" src="${pnlCover(PNL_ART, 1000)}" alt="Pochette de Deux frères">
      <h1 class="page-title">PNL</h1>
      <small>${plural(g.tracks.length, "exclu")}</small>
      ${all ? `<div class="pill-row tight"><button class="btn" data-play="${all}">${icons.play} Lecture</button><button class="btn ghost" data-shuffle="${all}">${icons.shuffle} Aléatoire</button></div>` : ""}
    </header>${section("PNL", "duo")}<div class="pnl-brothers">${section("N.O.S", "nos")}${section("Ademo", "ademo")}</div>
    <section class="section pnl-sec"><div class="section-head"><h2>Les albums</h2></div><div class="pnl-albums">${PNL_ALBUMS.map(([id, title, year, art]) =>
      `<a href="#/album/deezer/${id}"><img src="${pnlCover(art, 500)}" alt="" loading="lazy"><b>${title}</b><small>${year}</small></a>`).join("")}</div></section>`);
}

/** Les exclus d'un artiste : triés (identité, album, numéro), avec une recherche. */
function viewExclusivesArtist(g, privacy) {
  const sections = (list) => {
    const by = new Map();
    for (const t of list) {
      const k = `${t.persona || ""}\u0000${t.album || ""}`;
      if (!by.has(k)) by.set(k, { persona: t.persona || "", album: t.album || "", tracks: [] });
      by.get(k).tracks.push(t);
    }
    return [...by.values()];
  };
  const draw = (q) => {
    const f = fold(q);
    const list = f ? g.tracks.filter((t) => fold(`${t.title} ${t.album || ""} ${t.persona || ""} ${t.artist}`).includes(f)) : g.tracks;
    const host = $("#xd-list");
    if (!host) return;
    $("#xd-count").textContent = `${plural(list.length, "exclu")}`;
    const groups = g.archive ? sections(list) : [{ persona: "", album: "", tracks: list }];
    host.innerHTML = list.length ? groups.map((s) => {
      const title = [s.persona, splitFeat(s.album).title].filter(Boolean).join(" · ") || "Titres";
      const table = trackTable(s.tracks, g.label, { showAlbum: false, numbers: !g.archive });
      return g.archive
        ? `<section class="pa-sec"><div class="pa-sec-h"><b>${esc(title)}</b><span>${plural(s.tracks.length, "titre")}</span></div>${table}</section>`
        : `<section class="section"><div class="section-head"><h2>Titres</h2></div>${table}</section>`;
    }).join("") : `<p class="pa-empty">Aucun exclu ne correspond à « ${esc(q)} ».</p>`;
    bindPage(host);
  };
  setTimeout(() => { $("#xd-q")?.addEventListener("input", (e) => draw(e.target.value)); draw(""); });
  const all = register(g.tracks, g.label);
  const actions = `<div class="pa-actions"><button class="btn" data-play="${all}">${icons.play} Lecture</button><button class="btn ghost" data-shuffle="${all}">${icons.shuffle} Aléatoire</button>
    ${g.id && g.source !== "exclusive" ? `<a class="btn ghost" href="#/artist/${esc(g.source)}/${esc(g.id)}">Voir la page</a>` : ""}${privacyButton(g, privacy)}</div>`;
  const search = `<div class="xd-bar"><input class="field" id="xd-q" type="search" placeholder="Chercher un titre, un album…" autocomplete="off"><span class="pa-line" id="xd-count"></span></div>`;
  if (g.archive) {
    return page(`<div class="pa pa-release">
      <div class="pa-crumb"><a href="#/exclusives">Exclus</a><i>/</i><b>${esc(g.label)}</b></div>
      <header class="pa-box pa-rel-head"><img class="pa-logo" src="${SPK_LOGO}" alt="">
        <div class="pa-rel-text"><div class="pa-label">Exclus · archives</div>
          <h1 class="pa-name">${esc(g.label)}</h1><p class="pa-line">(archives) — ${plural(g.tracks.length, "exclu")}</p>${actions}</div></header>
      ${search}<div id="xd-list"></div></div>`);
  }
  const minutes = g.tracks.reduce((s, t) => s + (t.duration_seconds || 0), 0) / 60;
  const releases = [...new Set(g.tracks.map((t) => t.album).filter(Boolean))].map((name) => {
    const list = g.tracks.filter((t) => t.album === name);
    return card({
      href: `#/exclusives/${encodeURIComponent(g.key)}/${encodeURIComponent(name)}`, cover: list[0].cover_url, title: name,
      subtitle: [list[0].year, list.length > 1 ? "Album" : "Single"].filter(Boolean).join(" · "), play: register(list, name),
    });
  });
  return page(hero({
    cover: artistImage(g), kind: "Artiste", title: g.label, round: true, by: ARTIST_NOTE[g.key],
    info: [plural(g.tracks.length, "titre"), minutesLabel(minutes)].join(" · "), list: all, extra: privacyButton(g, privacy),
  }) + (g.tracks.length > 5 ? search : `<span id="xd-count" hidden></span>`) + `<div id="xd-list"></div>` + shelf("Discographie", releases));
}

/** Un single ou un album d'un artiste qui n'a que des exclus. */
function viewExclusivesRelease(g, album) {
  const tracks = g.tracks.filter((t) => t.album === album);
  if (!tracks.length) throw new Error("Cette sortie n'existe pas (ou plus).");
  const minutes = tracks.reduce((s, t) => s + (t.duration_seconds || 0), 0) / 60;
  return page(hero({
    cover: tracks[0].cover_url, kind: tracks.length > 1 ? "Album" : "Single", title: album,
    by: g.label, byHref: `#/exclusives/${encodeURIComponent(g.key)}`,
    info: [tracks[0].year, plural(tracks.length, "titre"), minutesLabel(minutes)].filter(Boolean).join(" · "), list: register(tracks, album),
  }) + trackTable(tracks, album, { showAlbum: false }));
}

/** Formulaire admin : ajoute un exclu (fichier, titre, artiste, année, type) ou modifie `existing`. */
function exclusiveSheet(existing = null) {
  const pick = { source: existing?.artist_source || null, id: existing?.artist_source_id || null };
  const wrap = openSheet(`<h2 class="sheet-title">${existing ? "Modifier l'exclu" : "Ajouter un exclu"}</h2>
    <div class="excl-form">
      ${existing ? "" : `<label class="excl-label">Fichier audio<input class="field" type="file" id="ex-file" accept="audio/*,.flac,.m4a,.mp3,.wav,.opus,.ogg"></label>`}
      <label class="excl-label">Titre<input class="field" id="ex-title" value="${esc(existing?.title || "")}" autocomplete="off"></label>
      <label class="excl-label">Artiste
        <input class="field" id="ex-artist" value="${esc(existing?.artist || "")}" placeholder="Cherche l'artiste…" autocomplete="off">
      </label>
      <div class="excl-results" id="ex-results"></div>
      <p class="muted" id="ex-linked"></p>
      <div class="excl-row">
        <label class="excl-label">Année<input class="field" id="ex-year" inputmode="numeric" maxlength="4" value="${esc(existing?.year || new Date().getFullYear())}"></label>
        <label class="excl-label">Type<select class="field" id="ex-kind"><option value="exclu">Exclu</option><option value="inedit" ${existing?.tag === "Inédit" ? "selected" : ""}>Inédit (jamais sorti)</option><option value="titre" ${existing && isAlbumTrack(existing) ? "selected" : ""}>Titre d'album (sans étiquette)</option></select></label>
      </div>
      <div class="excl-row">
        <label class="excl-label">Album (nom exact)<input class="field" id="ex-album" value="${esc(existing?.album || "")}" autocomplete="off"></label>
        <label class="excl-label">N° de piste<input class="field" id="ex-number" inputmode="numeric" maxlength="3" value="${esc(existing?.track_number || "")}"></label>
      </div>
      <label class="excl-label">Pochette (facultatif)<input class="field" type="file" id="ex-cover" accept="image/jpeg,image/png,image/webp"></label>
      ${existing ? `<div class="excl-versions"><div class="excl-label">Qualités disponibles</div><div id="ex-versions"><p class="muted">Chargement…</p></div>
        <label class="excl-label">Ajouter une version (ex. le FLAC)<input class="field" type="file" id="ex-version" accept="audio/*,.flac,.m4a,.mp3,.wav,.opus,.ogg"></label></div>` : ""}
      <div class="pill-row"><button class="btn ghost" data-no>Annuler</button><button class="btn" id="ex-save">${existing ? "Enregistrer" : "Ajouter"}</button></div>
    </div>`, { cls: "excl-sheet" });
  const linked = () => { $("#ex-linked", wrap).textContent = pick.id ? "Rattaché à la fiche de l'artiste : l'exclu s'affichera sur sa page." : "Choisis l'artiste dans la liste pour l'afficher sur sa page."; };
  linked();
  const place = () => ({ kind: $("#ex-kind", wrap).value, album: $("#ex-album", wrap).value.trim(), track_number: parseInt($("#ex-number", wrap).value, 10) || null });
  const before = place();
  let timer;
  $("#ex-artist", wrap).oninput = (e) => {
    pick.source = pick.id = null;
    linked();
    clearTimeout(timer);
    const q = e.target.value.trim();
    if (q.length < 2) { $("#ex-results", wrap).innerHTML = ""; return; }
    timer = setTimeout(async () => {
      const found = await api(`/search/artists?q=${encodeURIComponent(q)}&limit=5`).catch(() => []);
      $("#ex-results", wrap).innerHTML = found.map((a, i) => `<button class="excl-result" data-i="${i}"><img src="${esc(big(a.picture_url, 80))}" alt=""><span>${esc(a.name)}</span></button>`).join("");
      $$(".excl-result", wrap).forEach((b) => (b.onclick = () => {
        const a = found[+b.dataset.i];
        $("#ex-artist", wrap).value = a.name;
        pick.source = a.source; pick.id = a.source_id;
        $("#ex-results", wrap).innerHTML = "";
        linked();
      }));
    }, 250);
  };
  $("[data-no]", wrap).onclick = () => wrap.close();
  if (existing) {
    const draw = async () => {
      const { versions } = await api(`/exclusives/${existing.source_id}/versions`).catch(() => ({ versions: [] }));
      $("#ex-versions", wrap).innerHTML = versions.map((v) => `<div class="excl-ver"><span>${esc(v.label)}${v.lossless ? ` <span class="tag-exclu tag-lossless">Lossless</span>` : ""}<small>${(v.size / 1048576).toFixed(1)} Mo${v.main ? " · fichier d'origine" : ""}</small></span>${v.main ? "" : `<button class="btn ghost small" data-delver="${esc(v.id)}">Retirer</button>`}</div>`).join("");
      $$("[data-delver]", wrap).forEach((b) => (b.onclick = async () => {
        b.disabled = true;
        try { await api(`/exclusives/${existing.source_id}/versions/${b.dataset.delver}`, { method: "DELETE" }); exclVersion.delete(existing.source_id); draw(); } catch (err) { toast(err.message); b.disabled = false; }
      }));
    };
    draw();
    $("#ex-version", wrap).onchange = async (e) => {
      const file = e.target.files[0];
      if (!file) return;
      $("#ex-versions", wrap).insertAdjacentHTML("beforeend", `<p class="muted" id="ex-sending">Envoi de ${esc(file.name)} vers Drivecord…</p>`);
      try {
        await api(`/exclusives/${existing.source_id}/versions?filename=${encodeURIComponent(file.name)}`, { method: "POST", body: file, headers: { "Content-Type": file.type || "application/octet-stream" } });
        toast("Version ajoutée");
      } catch (err) { toast(err.message); }
      e.target.value = "";
      draw();
    };
  }
  $("#ex-save", wrap).onclick = async (e) => {
    const btn = e.currentTarget;
    const title = $("#ex-title", wrap).value.trim();
    const artist = $("#ex-artist", wrap).value.trim();
    const file = $("#ex-file", wrap)?.files[0];
    const cover = $("#ex-cover", wrap).files[0];
    if (!title || !artist) return toast("Titre et artiste obligatoires");
    if (!existing && !file) return toast("Choisis un fichier audio");
    const now = place();
    if (now.kind === "titre" && !(pick.id && now.album && now.track_number)) return toast("Un titre d'album demande l'artiste (choisi dans la liste), l'album et le numéro de piste");
    btn.disabled = true;
    btn.textContent = existing ? "Enregistrement…" : "Envoi vers Drivecord…";
    try {
      const fields = { title, artist, year: $("#ex-year", wrap).value.trim() };
      let id = existing?.source_id;
      if (existing) {
        // Type, album et numéro : seulement s'ils ont changé (un titre venu d'une playlist ne les porte pas tous).
        const changed = Object.fromEntries(Object.entries(now).filter(([k, v]) => v !== before[k]).map(([k, v]) => [k, v || null]));
        await api(`/exclusives/${id}`, { method: "PATCH", body: JSON.stringify({ ...fields, ...changed, artist_source: pick.source, artist_source_id: pick.id }) });
      } else {
        const q = new URLSearchParams({ ...fields, kind: now.kind, filename: file.name });
        if (now.album) q.set("album", now.album);
        if (now.track_number) q.set("track_number", now.track_number);
        if (pick.id) { q.set("artist_source", pick.source); q.set("artist_source_id", pick.id); }
        const made = await api(`/exclusives?${q}`, { method: "POST", body: file, headers: { "Content-Type": file.type || "application/octet-stream" } });
        id = made.source_id;
      }
      if (cover) await api(`/exclusives/${id}/cover`, { method: "POST", body: cover, headers: { "Content-Type": cover.type } });
      toast(existing ? "Exclu modifié" : "Exclu ajouté");
      wrap.close();
      route();
    } catch (err) {
      toast(err.message);
      btn.disabled = false;
      btn.textContent = existing ? "Enregistrer" : "Ajouter";
    }
  };
}

const exclVersionLabel = (t) => (exclVersion.has(t.source_id) ? "Choisie : " : "Automatique selon tes réglages · ") + (t.quality || "");

/** Choix de la version d'un exclu (FLAC, MP3…) ; relance la lecture à la même seconde si c'est le titre en cours. */
async function exclusiveQualitySheet(t) {
  const { versions } = await api(`/exclusives/${encodeURIComponent(t.source_id)}/versions`);
  const chosen = exclVersion.get(t.source_id);
  actionSheet("Qualité", [
    { label: "Automatique", sub: "Selon Réglages › Qualité audio", checked: !chosen, run: () => switchVersion(t, null) },
    ...versions.map((v) => ({ label: v.label, sub: `${v.lossless ? "Sans perte · " : ""}${(v.size / 1048576).toFixed(1)} Mo`, checked: chosen === v.id, run: () => switchVersion(t, v.id) })),
  ]);
}

function switchVersion(t, id) {
  id ? exclVersion.set(t.source_id, id) : exclVersion.delete(t.source_id);
  const current = state.queue[state.index];
  if (!current || !sameTrack(current, t)) return toast("Qualité mémorisée pour ce titre");
  const at = audio.currentTime;
  const wasPlaying = !audio.paused;
  audio.src = playUrl(t);
  audio.addEventListener("loadedmetadata", () => { audio.currentTime = at; if (wasPlaying) audio.play().catch(() => {}); }, { once: true });
  toast("Qualité changée");
}

async function deleteExclusive(t) {
  if (!(await confirmSheet(`Supprimer « ${t.title} » ? Le fichier sera aussi effacé de Discord.`, "Supprimer"))) return;
  await api(`/exclusives/${t.source_id}`, { method: "DELETE" });
  toast("Exclu supprimé");
  route();
}

// ── Recherche ────────────────────────────────────────────────────────────
// Saisie avec suggestions (↑ ↓ Entrée), filtres Tout / Titres / Artistes /
// Albums / Ta bibliothèque, mots cherchés en surbrillance, titres de ta
// bibliothèque et playlists qui correspondent, « Afficher plus de titres ».
const SEARCH_FILTERS = [["all", "Tout"], ["songs", "Titres"], ["artists", "Artistes"], ["albums", "Albums"], ["library", "Tes écoutes"]];
const SEARCH_PAGE = 24;
const searchUI = { filter: "all", data: null, abort: null, suggestAbort: null, suggestions: [], selected: -1 };
const RECENTS_KEY = "sona.searches";
const recentSearches = () => { try { return JSON.parse(store.get(RECENTS_KEY) || "[]"); } catch { return []; } };
const saveRecents = (list) => { store.set(RECENTS_KEY, JSON.stringify(list.slice(0, 10))); pushPref("searches"); };

/** Texte échappé, mots cherchés en surbrillance (sans tenir compte des accents ni de la casse). */
function hlHtml(text, q) {
  const raw = String(text ?? "");
  const words = fold(q).split(/\s+/).filter((w) => w.length >= 2);
  if (!words.length) return esc(raw);
  const chars = [...raw];
  const flat = chars.map((ch) => (ch.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase() || ch).charAt(0)).join("");
  const on = new Array(chars.length).fill(false);
  for (const word of words) {
    for (let at = flat.indexOf(word); at >= 0; at = flat.indexOf(word, at + word.length)) {
      for (let j = at; j < at + word.length; j++) on[j] = true;
    }
  }
  let out = "", run = "", marked = false;
  const flush = () => { if (run) out += marked ? `<mark>${esc(run)}</mark>` : esc(run); run = ""; };
  chars.forEach((ch, i) => { if (on[i] !== marked) { flush(); marked = on[i]; } run += ch; });
  flush();
  return out;
}

let heardCache = { at: 0, data: null };
/** Ce que tu écoutes (gardé 5 min) : `often`, tes écoutes récentes de la plus répétée à la moins
 * répétée ; `all`, les mêmes suivies de ta bibliothèque. De quoi chercher dedans à chaque touche. */
async function heard() {
  if (heardCache.data && Date.now() - heardCache.at < (heardCache.data.all.length ? 300000 : 20000)) return heardCache.data;
  const [plays, lib] = await Promise.all([
    api("/plays/recent?limit=200").catch(() => []),
    likedTracks(500).catch(() => []),
  ]);
  const count = new Map();
  for (const p of plays) if (p.source && p.source_id) count.set(trackKey(p), (count.get(trackKey(p)) || 0) + 1);
  const often = playsToTracks(plays, 200).sort((a, b) => count.get(trackKey(b)) - count.get(trackKey(a)));
  const data = { often, all: playsToTracks([...often, ...lib.filter(Boolean)], 700) };
  heardCache = { at: Date.now(), data };
  return data;
}

const matching = (tracks, q) => {
  const words = fold(q).split(/\s+/).filter(Boolean);
  return tracks.filter((t) => { const text = fold(`${t.title} ${t.artist} ${t.album || ""}`); return words.every((w) => text.includes(w)); });
};

async function libraryMatches(q) {
  const words = fold(q).split(/\s+/).filter(Boolean);
  const tracks = matching((await heard()).all, q);
  const playlists = (state.playlists || []).filter((p) => words.every((w) => fold(p.name).includes(w)));
  return { tracks: tracks.slice(0, 30), playlists: playlists.slice(0, 12) };
}

/** Page de recherche sans saisie : des titres à lancer d'un toucher, choisis d'après tes écoutes. */
async function drawDiscover(box, seq) {
  box.innerHTML = `${phoneUI() ? Telephone.genreGrid() : ""}<div id="sx-for-you"></div><div id="sx-often"></div><div id="sx-artists"></div><div id="sx-radios"></div>`;
  if (phoneUI()) Telephone.wire(box);
  const fill = (id, html) => {
    const el = $(`#${id}`, box);
    if (seq !== runSearch.seq || !el || !html) return;
    el.innerHTML = html;
    bindPage(el);
  };
  const section = (title, hint, inner) => `<section class="section"><div class="section-head"><h2>${title}</h2><span class="sx-hint">${hint}</span></div>${inner}</section>`;
  heard().then(({ often }) => {
    if (!often.length) return fill("sx-often", `<p class="muted sx-empty">Écoute quelques titres : des propositions à ton goût apparaîtront ici.</p>`);
    fill("sx-often", section("Tu les écoutes souvent", "Touche pour lancer", trackGrid(often.slice(0, 8), "Tes habitudes", { solo: true })));
    const artists = [...new Map(often.filter((t) => t.artist_source_id).map((t) => [t.artist_source_id, t])).values()].slice(0, 12);
    fill("sx-artists", shelf("Tes artistes", artists.map((t) => card({ href: `#/artist/${artistSrc(t)}/${t.artist_source_id}`, cover: t.cover_url, title: t.artist.split(",")[0], round: true })), { kind: "round" }));
  });
  api("/home/mixes").catch(() => []).then((mixes) => {
    const mix = ["discoveries", "daily"].map((id) => mixes.find((m) => m.id === id)).find((m) => m?.tracks.length);
    if (mix) fill("sx-for-you", section("D'après tes écoutes", esc(mix.subtitle || ""), trackGrid(mix.tracks.slice(0, 8), mix.title, { solo: true })));
  });
  radioGroups().catch(() => []).then((groups) => {
    fill("sx-radios", shelf("Radios", groups.map((g) => g.radios[0]).filter(Boolean).map(radioCard), { more: `<a class="more" href="#/radios">Tout voir</a>` }));
    $$("#sx-radios [data-radio]", box).forEach((b) => (b.onclick = (e) => { e.preventDefault(); startRadio(b.dataset.radio, b.dataset.title); }));
  });
}

async function viewSearch(q) {
  searchUI.filter = "all";
  const html = page(`${phoneUI() ? Telephone.top("Recherche") : `<h1 class="page-title">Rechercher</h1>`}
    <div class="search-box">
      <label class="search-hero">${icons.search}<input id="q" type="search" placeholder="Que veux-tu écouter ?" value="${esc(q)}" autocomplete="off" enterkeyhint="search" role="combobox" aria-expanded="false" aria-controls="sugg" aria-autocomplete="list">
        <button class="search-clear ${q ? "" : "hidden"}" type="button" id="q-clear" aria-label="Effacer la recherche">${icons.close}</button></label>
      <div class="sugg hidden" id="sugg" role="listbox"></div>
    </div>
    <div id="recents-box"></div>
    <div id="results"></div>`);
  searchUI.suggestions = [];
  setTimeout(() => {
    const input = $("#q");
    if (!input) return;
    if (!isMobile() || q) {
      input.focus();
      input.setSelectionRange(input.value.length, input.value.length);
    }
    const clear = $("#q-clear");
    let searchTimer, suggestTimer;
    const syncChrome = () => { clear.classList.toggle("hidden", !input.value); drawRecents(); };

    input.oninput = () => {
      syncChrome();
      clearTimeout(searchTimer);
      clearTimeout(suggestTimer);
      const value = input.value.trim();
      searchTimer = setTimeout(() => runSearch(value), 350);
      suggestTimer = setTimeout(() => showSuggestions(value), 140);
    };
    input.onfocus = () => showSuggestions(input.value.trim());
    input.onkeydown = (e) => {
      const open = !$("#sugg").classList.contains("hidden");
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        if (!open || !searchUI.suggestions.length) return;
        e.preventDefault();
        // Positions 0 (aucune) à n : la flèche fait le tour, la saisie reste modifiable.
        const slots = searchUI.suggestions.length + 1;
        const pos = (searchUI.selected + 1 + (e.key === "ArrowDown" ? 1 : -1) + slots) % slots;
        searchUI.selected = pos - 1;
        paintSuggestions();
      } else if (e.key === "Enter") {
        const picked = searchUI.suggestions[searchUI.selected];
        clearTimeout(searchTimer);
        if (open && picked) return pickSuggestion(picked);
        hideSuggestions();
        input.blur();
        runSearch(input.value.trim());
      } else if (e.key === "Escape") {
        if (open) { e.stopPropagation(); hideSuggestions(); }
        else if (input.value) { e.stopPropagation(); input.value = ""; syncChrome(); runSearch(""); }
      }
    };
    clear.onclick = () => { input.value = ""; syncChrome(); input.focus(); runSearch(""); showSuggestions(""); };
    // Clic ailleurs : la liste se referme (un clic dans la liste passe avant, par mousedown).
    const away = (e) => { if (!e.target.closest(".search-box")) hideSuggestions(); };
    document.addEventListener("pointerdown", away);
    onLeave(() => document.removeEventListener("pointerdown", away));
    $("#sugg").addEventListener("pointerdown", (e) => {
      const row = e.target.closest("[data-sg]");
      if (!row) return;
      e.preventDefault();
      pickSuggestion(searchUI.suggestions[+row.dataset.sg]);
    });
    syncChrome();
    runSearch(q);
  });
  return html;
}

function drawRecents() {
  const box = $("#recents-box");
  if (!box) return;
  const recents = recentSearches();
  const typed = ($("#q")?.value || "").trim();
  if (!recents.length || typed) { box.innerHTML = ""; return; }
  box.innerHTML = `<div class="recents"><div class="recents-head"><b>Recherches récentes</b><button class="link-btn" data-clear-recents>Effacer</button></div>
    <div class="chips">${recents.map((r, i) => `<span class="chip recent"><button data-recent="${i}">${esc(r)}</button><button class="x" data-recent-del="${i}" aria-label="Retirer « ${esc(r)} »">${icons.close}</button></span>`).join("")}</div></div>`;
  box.onclick = (e) => {
    const del = e.target.closest("[data-recent-del]");
    if (del) { saveRecents(recents.filter((_, i) => i !== +del.dataset.recentDel)); return drawRecents(); }
    if (e.target.closest("[data-clear-recents]")) { saveRecents([]); return drawRecents(); }
    const pick = e.target.closest("[data-recent]");
    if (pick) { const input = $("#q"); input.value = recents[+pick.dataset.recent]; drawRecents(); $("#q-clear")?.classList.remove("hidden"); runSearch(input.value); }
  };
}

async function showSuggestions(q) {
  const box = $("#sugg");
  if (!box) return;
  searchUI.suggestAbort?.abort();
  const ctrl = (searchUI.suggestAbort = new AbortController());
  if (!q) { searchUI.suggestions = []; return hideSuggestions(); }
  const recents = recentSearches().filter((r) => fold(r).includes(fold(q)) && fold(r) !== fold(q)).slice(0, 2)
    .map((text) => ({ kind: "recent", text }));
  const [mine, remote] = q.length < 2 ? [[], []] : await Promise.all([
    heard().then((h) => matching(h.all, q).slice(0, 3)),
    api(`/search/suggest?q=${encodeURIComponent(q)}&limit=8`, { signal: ctrl.signal }).catch(() => []),
  ]);
  if (ctrl.signal.aborted || !$("#sugg")) return;
  // La saisie a changé pendant l'attente : cette liste est périmée.
  if (($("#q")?.value || "").trim() !== q) return;
  const known = new Set(mine.map(trackKey));
  searchUI.suggestions = [
    ...mine.map((t) => ({ kind: "track", mine: true, track: t, text: t.title, subtitle: t.artist, picture_url: t.cover_url })),
    ...recents,
    ...remote.filter((r) => r.kind !== "track" || !known.has(trackKey(r))),
  ];
  searchUI.selected = -1;
  paintSuggestions();
}

function paintSuggestions() {
  const box = $("#sugg"), input = $("#q");
  if (!box || !input) return;
  const list = searchUI.suggestions;
  const q = input.value.trim();
  if (!list.length) return hideSuggestions();
  box.innerHTML = list.map((s, i) => {
    const thumb = s.kind === "recent" ? `<span class="sg-ic">${icons.search}</span>`
      : `<img class="${s.kind === "artist" ? "round" : ""}" src="${esc(big(s.picture_url || "", 80))}" alt="" loading="lazy">`;
    const sub = s.kind === "recent" ? "Recherche récente" : s.kind === "artist" ? "Artiste" : `${s.mine ? "Tu l'écoutes" : "Titre"} · ${esc(s.subtitle || "")}`;
    return `<button class="sg ${i === searchUI.selected ? "on" : ""}" data-sg="${i}" data-kind="${s.kind}" role="option" aria-selected="${i === searchUI.selected}">${thumb}
      <span class="sg-text"><b>${hlHtml(s.text, q)}</b><small>${sub}</small></span></button>`;
  }).join("");
  box.classList.remove("hidden");
  input.setAttribute("aria-expanded", "true");
}

function hideSuggestions() {
  $("#sugg")?.classList.add("hidden");
  $("#q")?.setAttribute("aria-expanded", "false");
  searchUI.selected = -1;
}

function pickSuggestion(s) {
  if (!s) return;
  const input = $("#q");
  hideSuggestions();
  input.blur();
  if (s.kind === "artist") { go(`#/artist/${s.source}/${s.source_id}`); return; }
  if (s.kind === "track") {
    haptic();
    playFromSearch(s.track || { source: s.source, source_id: s.source_id, title: s.text, artist: s.subtitle || "", cover_url: s.picture_url, artist_source_id: s.artist_source_id });
    return;
  }
  input.value = s.text;
  $("#q-clear")?.classList.remove("hidden");
  drawRecents();
  runSearch(input.value.trim());
}

const looksLikeLink = (q) => /^https?:\/\/|(deezer|spotify|apple|youtube|youtu\.be|music\.)\S*\//i.test(q);

const searchSkeleton = () => `<div class="search-skel">${Array.from({ length: 7 }, () => `<div class="sk-row"><span class="skeleton sk-thumb"></span><span class="sk-lines"><span class="skeleton sk-line"></span><span class="skeleton sk-line short"></span></span></div>`).join("")}</div>`;

async function runSearch(q) {
  const box = $("#results");
  if (!box) return;
  history.replaceState(null, "", q ? `#/search/${encodeURIComponent(q)}` : "#/search");
  nav.stacks.search = [location.hash];
  nav.current = location.hash;
  const seq = (runSearch.seq = (runSearch.seq || 0) + 1);
  searchUI.abort?.abort();
  const ctrl = (searchUI.abort = new AbortController());
  const opts = { signal: ctrl.signal };
  box.classList.remove("refreshing");
  // Une nouvelle recherche garde les résultats précédents à l'écran (estompés) au lieu de les
  // remplacer par un squelette : plus de clignotement à chaque pause de frappe.
  const keep = !!(q && searchUI.data && box.querySelector(".top-result, .shelf, .grid, .tracks"));
  if (!keep) searchUI.data = null;
  if (!q) return drawDiscover(box, seq);
  if (looksLikeLink(q)) {
    box.innerHTML = `<p class="muted">Ouverture du lien…</p>`;
    try {
      const got = await api("/resolve", { method: "POST", body: JSON.stringify({ text: q }), ...opts });
      if (seq !== runSearch.seq) return;
      if (got.kind === "track" && got.track) { playFromSearch(got.track); box.innerHTML = trackTable([got.track], "Lien", { solo: true }); bindPage(box); }
      else if (got.kind === "album" && got.album) go(`#/album/${got.album.source}/${got.album.source_id}`);
      else if (got.kind === "playlist" && got.album) go(`#/dplaylist/${got.album.source}/${got.album.source_id}`);
      else if (got.kind === "artist" && got.artist) go(`#/artist/${got.artist.source}/${got.artist.source_id}`);
      return;
    } catch (e) {
      if (seq === runSearch.seq && e.name !== "AbortError") box.innerHTML = empty(icons.link, "Lien non reconnu", e.message);
      return;
    }
  }
  if (keep) box.classList.add("refreshing"); else box.innerHTML = searchSkeleton();
  const [songs, artists, albums, lib, special] = await Promise.all([
    api(`/search?q=${encodeURIComponent(q)}&limit=${SEARCH_PAGE}`, opts).then((r) => r.tracks).catch(() => []),
    api(`/search/artists?q=${encodeURIComponent(q)}&limit=12`, opts).catch(() => []),
    api(`/search/albums?q=${encodeURIComponent(q)}&limit=12`, opts).catch(() => []),
    libraryMatches(q).catch(() => ({ tracks: [], playlists: [] })),
    exclusiveMatches(q),
  ]);
  if (seq !== runSearch.seq || !$("#results")) return;
  if (songs.length || artists.length || albums.length) {
    saveRecents([q, ...recentSearches().filter((r) => r.toLowerCase() !== q.toLowerCase())]);
  }
  searchUI.data = { q, songs, artists, albums, lib, special, more: songs.length >= SEARCH_PAGE };
  drawResults(box);
}

function drawResults(box) {
  box.classList.remove("refreshing");
  const { q, songs, artists, albums, lib, special = [] } = searchUI.data;
  const libCount = lib.tracks.length + lib.playlists.length;
  const counts = { songs: songs.length, artists: artists.length, albums: albums.length, library: libCount };
  if (!songs.length && !artists.length && !albums.length && !libCount && !special.length) {
    box.innerHTML = empty(icons.search, "Aucun résultat", `Rien trouvé pour « ${q} ». Vérifie l'orthographe, essaie un seul mot, ou colle un lien Spotify, Deezer, Apple Music ou YouTube.`);
    return;
  }
  if (!counts[searchUI.filter] && searchUI.filter !== "all") searchUI.filter = "all";
  const f = searchUI.filter;
  const name = `Recherche « ${q} »`;
  const artistCard = (a) => card({ href: `#/artist/${a.source}/${a.source_id}`, cover: a.picture_url, title: a.name, subtitle: a.fans ? `${a.fans.toLocaleString("fr-FR")} fans` : "Artiste", round: true, hl: q });
  const albumCard = (a) => card({ href: `#/album/${a.source}/${a.source_id}`, cover: a.cover_url, title: a.title, subtitle: [a.artist, a.year?.slice(0, 4)].filter(Boolean).join(" · "), hl: q });
  const playlistCard = (p) => card({ href: `#/playlist/${p.id}`, cover: p.cover_url || (p.covers || [])[0], covers: p.cover_url ? null : p.covers, title: p.name, subtitle: plural(p.track_count, "titre"), hl: q });
  const chips = `<div class="chips search-filters" role="tablist">${SEARCH_FILTERS.filter(([k]) => k === "all" || counts[k]).map(([k, label]) =>
    `<button class="chip ${f === k ? "on" : ""}" role="tab" aria-selected="${f === k}" data-sf="${k}">${label}${k !== "all" ? ` <small>${counts[k]}</small>` : ""}</button>`).join("")}</div>`;
  const section = (title, inner, more = "") => `<section class="section"><div class="section-head"><h2>${esc(title)}</h2>${more}</div>${inner}</section>`;
  const seeAll = (key) => `<button class="link-btn" data-sf="${key}">Tout voir</button>`;
  const songOpts = { solo: true, hl: q };
  let body = "";
  if (f === "all") {
    // L'artiste en grande carte seulement si la saisie est son nom (connu, ou celui du premier titre),
    // ou le début / une faute de frappe de son nom quand le premier titre est de lui. Sinon, le premier
    // titre : « music sounds better with you » ne mène plus à un petit artiste de même nom, ni
    // « daft punk one more time » à la fiche de Daft Punk.
    const fold = (x) => words(x).replace(/ /g, "");
    const a0 = artists[0], nm = a0 ? fold(a0.name) : "", wanted = fold(q);
    const ofFirst = !!(a0 && songs[0] && fold(songs[0].artist.split(",")[0]) === nm);
    const top = a0 && ((nm === wanted && ((a0.fans || 0) >= 20000 || ofFirst)) || (ofFirst && wanted.length <= nm.length)) ? a0 : null;
    // Un album cherché par son nom, quand aucun titre ne le porte aussi (« la melo est gangx »).
    const named = (x) => !!x && wanted.length >= 4 && fold(x.title).startsWith(wanted);
    const disc = !top && named(albums[0]) && !named(songs[0]) ? albums[0] : null;
    const topHtml = top
      ? `<a class="top-card" href="#/artist/${top.source}/${top.source_id}"><img class="round" src="${esc(top.picture_url || "")}" alt=""><div class="t">${hlHtml(top.name, q)}</div><div class="s">Artiste</div></a>`
      : disc ? `<a class="top-card" href="#/album/${disc.source}/${disc.source_id}"><img src="${esc(big(disc.cover_url, 300))}" alt=""><div class="t">${hlHtml(disc.title, q)}</div><div class="s">Album · ${esc(disc.artist)}</div></a>`
      : songs[0] ? `<button class="top-card" data-top><img src="${esc(big(songs[0].cover_url, 300))}" alt=""><div class="t">${hlHtml(songs[0].title, q)}</div><div class="s">Titre · ${esc(songs[0].artist)}</div></button>` : "";
    body = (songs.length ? section("Meilleur résultat", `<div class="top-result">${topHtml}<div>${trackTable(songs.slice(0, 5), name, { numbers: false, showAlbum: false, ...songOpts })}</div></div>`) : "")
      + (special.length ? section("Exclus", trackTable(special, "Exclus", { numbers: false, showAlbum: false, ...songOpts })) : "")
      + (libCount ? section("Dans tes écoutes", (lib.tracks.length ? trackTable(lib.tracks.slice(0, 4), "Tes écoutes", { numbers: false, showAlbum: false, ...songOpts }) : "")
        + (lib.playlists.length ? `<div class="shelf">${lib.playlists.slice(0, 6).map(playlistCard).join("")}</div>` : ""), seeAll("library")) : "")
      + shelf("Artistes", artists.map(artistCard), { kind: "round" })
      + shelf("Albums", albums.map(albumCard))
      + (songs.length > 5 ? section("Titres", trackTable(songs.slice(5), name, songOpts), seeAll("songs")) : "");
  } else if (f === "songs") {
    body = section("Titres", trackTable(songs, name, songOpts))
      + (searchUI.data.more ? `<div class="more-row"><button class="btn ghost" data-more-songs>Afficher plus de titres</button></div>` : "");
  } else if (f === "artists") {
    body = section("Artistes", `<div class="grid round-grid">${artists.map(artistCard).join("")}</div>`);
  } else if (f === "albums") {
    body = section("Albums", `<div class="grid">${albums.map(albumCard).join("")}</div>`);
  } else if (f === "library") {
    body = (lib.tracks.length ? section("Titres", trackTable(lib.tracks, "Tes écoutes", songOpts)) : "")
      + (lib.playlists.length ? section("Playlists", `<div class="grid">${lib.playlists.map(playlistCard).join("")}</div>`) : "");
  }
  box.innerHTML = chips + body;
  $$("[data-sf]", box).forEach((b) => (b.onclick = () => { searchUI.filter = b.dataset.sf; drawResults(box); }));
  const topButton = $("[data-top]", box);
  if (topButton) topButton.onclick = () => playFromSearch(songs[0]);
  const more = $("[data-more-songs]", box);
  if (more) more.onclick = async () => {
    more.disabled = true;
    more.textContent = "Chargement…";
    const got = await api(`/search?q=${encodeURIComponent(q)}&offset=${songs.length}&limit=${SEARCH_PAGE}`).then((r) => r.tracks).catch(() => []);
    if (searchUI.data?.q !== q) return;
    const known = new Set(songs.map(trackKey));
    const fresh = got.filter((t) => !known.has(trackKey(t)));
    searchUI.data.songs = [...songs, ...fresh];
    searchUI.data.more = fresh.length > 0 && got.length >= SEARCH_PAGE;
    drawResults(box);
  };
  bindPage(box);
}

function likeButton(kind, source, id, set) {
  const on = set.has(`${source}:${id}`);
  return `<button class="btn ghost icon-only ${on ? "on" : ""}" data-like-kind="${kind}" data-src="${esc(source)}" data-id="${esc(id)}" title="${on ? "Dans ta bibliothèque" : "Ajouter à la bibliothèque"}">${on ? icons.heartFill : icons.heart}</button>`;
}

function bindLikeButtons(root = document) {
  $$("[data-like-kind]", root).forEach((b) => (b.onclick = async () => {
    const { likeKind: kind, src, id } = b.dataset;
    const set = kind === "album" ? state.likedAlbums : state.likedArtists;
    const key = `${src}:${id}`;
    const on = set.has(key);
    try {
      if (on) await api(`/library/${kind}/${encodeURIComponent(src)}/${encodeURIComponent(id)}`, { method: "DELETE" });
      else await api(`/library/${kind}`, { method: "POST", body: JSON.stringify({ source: src, source_id: id }) });
      on ? set.delete(key) : set.add(key);
      b.classList.toggle("on", !on);
      b.innerHTML = on ? icons.heart : icons.heartFill;
      haptic();
      toast(on ? "Retiré de ta bibliothèque" : "Ajouté à ta bibliothèque");
    } catch (e) { toast(e.message); }
  }));
}

const fold = (text) => String(text || "").normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase();

/** Barre « Rechercher dans … » au-dessus d'une liste de titres (et « Ajouter des morceaux » pour une playlist modifiable). */
function pageSearchBar({ show, noun, canAdd }) {
  if (!show && !canAdd) return "";
  return `<div class="page-search">
    ${show ? `<label class="page-find">${icons.search}<input id="pl-find" type="search" placeholder="Rechercher dans ${esc(noun)}" autocomplete="off" aria-label="Rechercher dans ${esc(noun)}"></label>` : ""}
    ${canAdd ? `<button class="btn" id="pl-add">${icons.plus} Ajouter des morceaux</button>` : ""}</div>`;
}

/** Filtre la liste affichée au fil de la frappe ; garde le lien titre ↔ entrée de playlist (retirer, déplacer). */
function bindPageSearch({ tracks, name, opts, noun, addTo }) {
  if (addTo) $("#pl-add")?.addEventListener("click", () => addSongsSheet(addTo, tracks));
  const input = $("#pl-find"), box = $("#pl-tracks");
  if (!input || !box) return;
  let timer = 0, last = "";
  input.addEventListener("input", () => {
    clearTimeout(timer);
    timer = setTimeout(() => {
      const raw = input.value.trim(), q = fold(raw);
      if (q === last) return;
      last = q;
      const idx = tracks.map((_, i) => i).filter((i) => !q || fold(`${tracks[i].title} ${tracks[i].artist} ${tracks[i].album || ""}`).includes(q));
      const shownOpts = opts.ctx?.entries ? { ...opts, ctx: { ...opts.ctx, entries: idx.map((i) => opts.ctx.entries[i]) } } : opts;
      box.innerHTML = idx.length
        ? trackTable(idx.map((i) => tracks[i]), name, shownOpts)
        : empty(icons.search, "Aucun titre", `Rien dans ${noun} pour « ${raw} ».`);
      bindPage(box);
    }, 120);
  });
}

/** Les exclus qui correspondent à une saisie : la recherche du catalogue ne les connaît pas. Liste gardée 5 minutes. */
async function exclusiveMatches(q) {
  const wanted = words(q).split(" ").filter(Boolean);
  if (!wanted.length) return [];
  const cache = exclusiveMatches.cache;
  if (!cache || Date.now() - cache.at > 300000) {
    const list = api("/exclusives").then((r) => r.tracks || []);
    exclusiveMatches.cache = { at: Date.now(), list };
    list.catch(() => { exclusiveMatches.cache = null; });
  }
  const tracks = await exclusiveMatches.cache.list.catch(() => []);
  return tracks.filter((t) => {
    const line = words(`${t.title} ${t.artist} ${t.album || ""} ${t.persona || ""}`);
    return wanted.every((w) => line.includes(` ${w}`)); // début d'un mot
  }).slice(0, 8);
}

/** Feuille « Ajouter des morceaux » : on cherche, on touche +, le titre entre dans la playlist. */
function addSongsSheet(p, existing = []) {
  const have = new Set(existing.map(trackKey));
  const wrap = openSheet(`<h2 class="sheet-title">Ajouter à « ${esc(p.name)} »</h2>
    <input class="field" id="as-q" type="search" placeholder="Titre, artiste, album…" autocomplete="off" aria-label="Rechercher un morceau">
    <div class="as-results" id="as-results"><p class="muted">Tape le nom d'un morceau.</p></div>`,
  { cls: "add-songs-sheet", onClose: () => location.hash === `#/playlist/${p.id}` && route() });
  const input = $("#as-q", wrap), box = $("#as-results", wrap);
  let current = [], seq = 0, timer = 0;
  const draw = () => {
    box.innerHTML = current.length ? current.map((t, i) => {
      const done = have.has(trackKey(t));
      return `<div class="as-row"><img src="${esc(big(t.cover_url, 120))}" alt="" loading="lazy">
        <div class="as-text"><b>${esc(t.title)}</b><small>${esc([t.artist, t.album].filter(Boolean).join(" · "))}</small></div>
        <button class="btn ghost icon-only ${done ? "on" : ""}" data-i="${i}" aria-label="${done ? "Déjà ajouté" : "Ajouter"}">${done ? icons.check : icons.plus}</button></div>`;
    }).join("") : `<p class="muted">Aucun résultat.</p>`;
  };
  box.onclick = async (e) => {
    const b = e.target.closest("[data-i]");
    if (!b) return;
    const t = current[+b.dataset.i];
    if (!t || have.has(trackKey(t))) return;
    try {
      await api(`/me/playlists/${p.id}/tracks`, { method: "POST", body: JSON.stringify({ tracks: [cleanTrack(t)] }) });
      have.add(trackKey(t));
      haptic();
      b.classList.add("on");
      b.innerHTML = icons.check;
    } catch (err) { toast(err.message); }
  };
  input.oninput = () => {
    clearTimeout(timer);
    const q = input.value.trim();
    if (!q) { current = []; box.innerHTML = `<p class="muted">Tape le nom d'un morceau.</p>`; return; }
    timer = setTimeout(async () => {
      const mine = ++seq;
      box.innerHTML = `<div class="loading-row"><span class="spinner"></span></div>`;
      const [special, found] = await Promise.all([
        exclusiveMatches(q),
        api(`/search?q=${encodeURIComponent(q)}&limit=20`).then((r) => r.tracks).catch(() => []),
      ]);
      if (mine !== seq) return;
      // Les exclus d'abord : ils n'existent nulle part ailleurs.
      const known = new Set(special.map(trackKey));
      current = [...special, ...found.filter((t) => t?.source && t?.source_id && !known.has(trackKey(t)))];
      draw();
    }, 300);
  };
  setTimeout(() => input.focus(), 350);
}

async function viewAlbum(source, id, isPlaylist = false) {
  $("#content").innerHTML = skeleton("");
  const album = await api(`/${isPlaylist ? "playlists" : "albums"}/${encodeURIComponent(source)}/${encodeURIComponent(id)}`);
  gta.pending = !isPlaylist && isGtaAlbum(album);
  pnl.pending = !isPlaylist && !!pnlMember(album.artist);
  const tracks = (album.tracks || []).map((t) => isPlaylist ? t : ({ ...t, cover_url: t.cover_url || album.cover_url, album: t.album || album.title, album_source_id: t.album_source_id || album.source_id }));
  const total = tracks.reduce((s, t) => s + (t.duration_seconds || 0), 0);
  const curated = isPlaylist && phoneUI() && Catalogue.title(id), name = curated || album.title;   // nos sélections portent le nom de leur vignette
  const list = register(tracks, name);
  const tableOpts = { showAlbum: isPlaylist, discs: !isPlaylist };
  setTimeout(() => {
    bindPageSearch({ tracks, name: album.title, opts: tableOpts, noun: isPlaylist ? "cette playlist" : "cet album" });
    bindLikeButtons();
    $("[data-addall]")?.addEventListener("click", () => addToPlaylistSheet(tracks));
    $("[data-dlall]")?.addEventListener("click", () => offlineDownloadAll(tracks));
    $("[data-share-album]")?.addEventListener("click", () => sonaShareSheet({ kind: "album", source: album.source, id: album.source_id, title: album.title, subtitle: album.artist, cover_url: album.cover_url }));
    if (!isPlaylist) ClipShow.album(source, id, album.title, $("#album-clips"));
    // « Autres versions » (deluxe, remasterisé…) en bas de l'album, comme Apple Music.
    if (!isPlaylist) api(`/albums/${encodeURIComponent(source)}/${encodeURIComponent(id)}/versions`).then((versions) => {
      const box = $("#album-versions");
      if (!box || !versions?.length) return;
      box.innerHTML = shelf("Autres versions", versions.map((a) => card({ href: `#/album/${a.source}/${a.source_id}`, cover: a.cover_url, title: a.title, subtitle: [a.year?.slice(0, 4), a.track_count ? plural(a.track_count, "titre") : ""].filter(Boolean).join(" · ") })));
      bindPage(box);
    }).catch(() => {});
  });
  return page(hero({
    cover: album.cover_url, kind: isPlaylist ? "Playlist" : "Album", title: name, by: curated ? "Sona" : album.artist,
    living: isPlaylist ? Telephone.livingOf(id, tracks) : { motion: ["albums", source, id] },
    // Album en commun : chaque nom mène à sa page.
    byHtml: album.artists?.length > 1 ? withMains("", album.artists.slice(0, -1).map((a) => goArtist(album, a.source_id, a.name)), ", ").slice(2) + " &amp; " + goArtist(album, album.artists.at(-1).source_id, album.artists.at(-1).name) : "",
    byHref: album.artist_source_id && !isPlaylist ? `#/artist/${album.source}/${album.artist_source_id}` : "",
    info: [album.year?.slice(0, 4), plural(tracks.length, "titre"), !isPlaylist && discOf(tracks) > 1 ? `${discOf(tracks)} disques` : "", total ? minutesLabel(total / 60) : ""].filter(Boolean).join(" · "), list,
    extra: (isPlaylist ? "" : likeButton("album", album.source, album.source_id, state.likedAlbums))
      + `<button class="btn ghost icon-only" data-addall title="Ajouter à une playlist">${icons.plus}</button>`
      + (offline.supported && !isPlaylist ? `<button class="btn ghost icon-only" data-dlall title="Télécharger l'album pour l'écoute hors ligne">${icons.download}</button>` : "")
      + (isPlaylist ? "" : `<button class="btn ghost icon-only" data-share-album title="Partager l'album">${icons.share}</button>`),
  }) + pageSearchBar({ show: tracks.length > 5, noun: isPlaylist ? "cette playlist" : "cet album" })
    + `<div id="pl-tracks">${trackTable(tracks, album.title, tableOpts)}</div><div id="album-clips"></div><div id="album-versions"></div>`);
}

const KIND_LABEL = { album: "Album", ep: "EP", single: "Single" };
const personaKey = (source, id) => `sona.persona.${source}:${id}`;
const releaseHref = (source, id, r) => `#/xrelease/${encodeURIComponent(source)}/${encodeURIComponent(id)}/${encodeURIComponent(r.persona)}/${encodeURIComponent(r.album)}`;

// « Titre (feat. X) » : le feat se lit à part, sous le titre, comme sur une pochette.
const FEAT_RE = /\s*[(\[]\s*(?:feat|ft)\.?\s+([^)\]]+)[)\]]/i;
function splitFeat(title) {
  const m = String(title || "").match(FEAT_RE);
  return m ? { title: String(title).replace(FEAT_RE, "").trim(), feat: m[1].trim() } : { title: String(title || ""), feat: "" };
}

/** Les titres qui existent chez plusieurs identités (par nom, sans le feat) : « Aussi chez … ». */
function sharedIndex(disco) {
  const map = new Map();
  for (const r of disco.releases) for (const t of r.tracks) {
    const key = fold(splitFeat(t.title).title);
    if (!map.has(key)) map.set(key, []);
    map.get(key).push({ persona: r.persona, release: r, track: t });
  }
  return map;
}
const elsewhere = (index, track, persona) => (index.get(fold(splitFeat(track.title).title)) || []).filter((x) => x.persona !== persona);
const two = (n) => String(n).padStart(2, "0");

/** Page d'un artiste à identités, dans l'esprit d'une archive : sobre, en mono, des filets fins et un seul accent.
 * On choisit l'identité à écouter (FEMTOGO, baby hayabusa, reggie petrucci…), puis ses sorties. Seule la fiche
 * de cet artiste est faite ainsi. */
async function viewPersonaArtist(source, id, artist) {
  const disco = await api(`/artists/${encodeURIComponent(source)}/${encodeURIComponent(id)}/discography`);
  const personas = disco.personas;
  if (!personas.length) throw new Error("Cette archive est vide pour l'instant.");
  const shared = sharedIndex(disco);
  const key = personaKey(source, id);
  let current = personas.includes(store.get(key)) ? store.get(key) : personas[0];
  const releasesOf = (name) => disco.releases.filter((r) => r.persona === name);
  const tracksOf = (name) => releasesOf(name).flatMap((r) => r.tracks);
  const seconds = (name) => tracksOf(name).reduce((s, t) => s + (t.duration_seconds || 0), 0);

  const label = () => `Artiste · ${plural(personas.length, "identité")} · ${plural(disco.releases.length, "sortie")}`;
  const subline = () => [plural(releasesOf(current).length, "sortie"), plural(tracksOf(current).length, "titre"), seconds(current) ? minutesLabel(seconds(current) / 60) : ""].filter(Boolean).join(" · ");
  const tabs = () => personas.map((name) => `<button class="pa-tab ${name === current ? "on" : ""}" role="tab" aria-selected="${name === current}" data-persona="${esc(name)}">
      <span class="pa-tab-name">${esc(name)}</span><span class="pa-tab-count">${releasesOf(name).length} · ${tracksOf(name).length}</span></button>`).join("");

  // Une sortie = une ligne : numéro, pochette (en gris, elle reprend ses couleurs au survol), titre, type, durée.
  const relRow = (r, i) => {
    const { title, feat } = splitFeat(r.album);
    return `<a class="card pa-row" href="${releaseHref(source, id, r)}"><span class="pa-n">${two(i + 1)}</span>
      <div class="art-wrap"><img src="${esc(r.cover_url)}" alt="" loading="lazy"></div>
      <span class="pa-r-main"><b>${esc(title)}</b>${feat ? `<small>feat. ${esc(feat)}</small>` : ""}</span>
      <span class="pa-r-kind">${esc(KIND_LABEL[r.kind] || "Album")}</span>
      <span class="pa-r-count">${plural(r.track_count, "titre")}</span>
      <span class="pa-r-dur">${r.duration_seconds ? fmt(r.duration_seconds) : ""}</span>
      <button class="pa-play" data-play="${register(r.tracks, r.album)}" aria-label="Lecture">${icons.play}</button></a>`;
  };
  const section = (title, rs) => (rs.length
    ? `<section class="pa-sec"><div class="pa-sec-h"><b>${esc(title)}</b><span>${plural(rs.length, "sortie")}</span></div><div class="pa-list">${rs.map(relRow).join("")}</div></section>` : "");
  const sharedSection = () => {
    const rows = tracksOf(current).map((t) => ({ t, others: elsewhere(shared, t, current) })).filter((x) => x.others.length);
    if (!rows.length) return "";
    return `<section class="pa-sec"><div class="pa-sec-h"><b>Aussi chez les autres identités</b><span>le même morceau, sous un autre nom</span></div>
      <div class="pa-list">${rows.map(({ t, others }) => {
        const sf = splitFeat(t.title);
        return `<div class="pa-shared-row"><span class="pa-r-main"><b>${esc(sf.title)}</b><small>${sf.feat ? `feat. ${esc(sf.feat)} · ` : ""}${esc(t.artist)}</small></span>
          ${others.map((o) => `<button class="pa-jump" data-persona="${esc(o.persona)}">${esc(o.persona)}<span> · ${esc(splitFeat(o.release.album).title)}</span></button>`).join("")}</div>`;
      }).join("")}</div></section>`;
  };
  /** Recherche dans toute l'archive, toutes identités confondues. */
  const found = (q) => {
    const list = disco.releases.flatMap((r) => r.tracks).filter((t) => fold(`${t.title} ${t.album || ""} ${t.artist}`).includes(fold(q)));
    return list.length ? trackTable(list, artist.name, { numbers: false }) : `<p class="pa-empty">Rien dans l'archive pour « ${esc(q)} ».</p>`;
  };
  let query = "";
  const body = () => {
    if (query) return found(query);
    const rs = releasesOf(current);
    if (!rs.length) return `<p class="pa-empty">Aucune sortie de ${esc(current)} pour l'instant.</p>`;
    return section("Albums", rs.filter((r) => r.kind === "album" || !KIND_LABEL[r.kind]))
      + section("EP", rs.filter((r) => r.kind === "ep"))
      + section("Singles", rs.filter((r) => r.kind === "single")) + sharedSection();
  };

  setTimeout(() => {
    const root = $("#pa");
    if (!root) return;
    const draw = (animate) => {
      store.set(key, current);
      $("#pa-tabs").innerHTML = tabs();
      $("#pa-sub").textContent = subline();
      $("#pa-who").textContent = current;
      const bodyEl = $("#persona-body");
      bodyEl.classList.remove("pa-in"); void bodyEl.offsetWidth;
      bodyEl.innerHTML = body();
      if (animate) bodyEl.classList.add("pa-in");
      const list = tracksOf(current).length ? register(tracksOf(current), current) : "";
      $$("[data-play], [data-shuffle]", $("#pa-actions")).forEach((b) => { if (b.dataset.play !== undefined) b.dataset.play = list; if (b.dataset.shuffle !== undefined) b.dataset.shuffle = list; });
      bindPage(bodyEl);
    };
    $("#pa-q").addEventListener("input", (e) => { query = e.target.value.trim(); draw(false); });
    const choose = (name) => { if (name && (name !== current || query) && personas.includes(name)) { current = name; query = $("#pa-q").value = ""; draw(true); $(`[data-persona="${CSS.escape(name)}"]`, $("#pa-tabs"))?.focus(); } };
    $("#pa-tabs").onclick = (e) => choose(e.target.closest("[data-persona]")?.dataset.persona);
    $("#pa-tabs").onkeydown = (e) => {
      if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
      e.preventDefault();
      choose(personas[(personas.indexOf(current) + (e.key === "ArrowRight" ? 1 : personas.length - 1)) % personas.length]);
    };
    $("#persona-body").addEventListener("click", (e) => { const j = e.target.closest(".pa-jump"); if (j) { choose(j.dataset.persona); root.scrollIntoView({ behavior: "smooth", block: "start" }); } });
    bindPage($("#persona-body"));
  });

  const first = tracksOf(current);
  return page(`<div class="pa" id="pa">
    <div class="pa-crumb"><a href="#/exclusives">Exclus</a><i>/</i><b>${esc(artist.name)}</b></div>
    <header class="pa-box pa-rel-head"><img class="pa-logo" src="${SPK_LOGO}" alt=""><div class="pa-rel-text">
      <div class="pa-label">${esc(label())}</div>
      <h1 class="pa-name">${esc(artist.name)}</h1>
      <p class="pa-line">(archives)</p>
      <p class="pa-line">sous le nom de <b id="pa-who">${esc(current)}</b> — <span id="pa-sub">${esc(subline())}</span></p>
      <div class="pa-actions" id="pa-actions">
        ${first.length ? `<button class="btn" data-play="${register(first, current)}">${icons.play} Lecture</button><button class="btn ghost" data-shuffle="${register(first, current)}">${icons.shuffle} Aléatoire</button>` : ""}
        ${likeButton("artist", artist.source, artist.source_id, state.likedArtists)}
      </div>
    </div></header>
    <nav class="pa-tabs" id="pa-tabs" role="tablist" aria-label="Identité à écouter">${tabs()}</nav>
    <div class="xd-bar"><input class="field" id="pa-q" type="search" placeholder="Chercher un titre, un album…" autocomplete="off"></div>
    <div id="persona-body">${body()}</div></div>`);
}

/** Un album, un EP ou un single d'un artiste à identités : feat lisible, et renvois vers les autres identités. */
async function viewXRelease(source, id, persona, album) {
  $("#content").innerHTML = skeleton("");
  const base = `/artists/${encodeURIComponent(source)}/${encodeURIComponent(id)}`;
  const disco = await api(`${base}/discography`);
  const artist = { name: ARCHIVE_NAME };
  const rel = disco.releases.find((r) => r.persona === persona && r.album === album);
  if (!rel) throw new Error("Cette sortie n'existe pas (ou plus).");
  store.set(personaKey(source, id), persona); // la page de l'artiste s'ouvrira sur cette identité
  const shared = sharedIndex(disco);
  const list = register(rel.tracks, rel.album);
  const { title, feat } = splitFeat(rel.album);
  const alsoRows = rel.tracks.map((t) => ({ t, others: elsewhere(shared, t, persona) })).filter((x) => x.others.length);
  setTimeout(() => $("[data-addall]")?.addEventListener("click", () => addToPlaylistSheet(rel.tracks)));
  const also = alsoRows.length ? `<section class="pa-sec"><div class="pa-sec-h"><b>Ce morceau existe aussi</b><span>sous un autre nom</span></div><div class="pa-list">
    ${alsoRows.map(({ t, others }) => `<div class="pa-shared-row"><span class="pa-r-main"><b>${esc(splitFeat(t.title).title)}</b></span>
      ${others.map((o) => `<a class="pa-jump" href="${releaseHref(source, id, o.release)}">${esc(o.persona)}<span> · ${esc(splitFeat(o.release.album).title)}</span></a>`).join("")}</div>`).join("")}</div></section>` : "";
  const artistHref = `#/artist/${source}/${id}`;
  return page(`<div class="pa pa-release">
    <div class="pa-crumb"><a href="${artistHref}">Archive</a><i>/</i><a href="${artistHref}">${esc(artist.name || persona)}</a><i>/</i><b>${esc(title)}</b></div>
    <header class="pa-box pa-rel-head">
      <img class="hero-art" src="${esc(rel.cover_url)}" alt="">
      <div class="pa-rel-text">
        <div class="pa-label">${esc(KIND_LABEL[rel.kind] || "Album")} · <a href="${artistHref}">${esc(persona)}</a></div>
        <h1 class="pa-name">${esc(title)}</h1>
        <p class="pa-line">${[feat ? `feat. <b>${esc(feat)}</b>` : "", rel.year ? esc(rel.year) : "", plural(rel.track_count, "titre"), rel.duration_seconds ? minutesLabel(rel.duration_seconds / 60) : ""].filter(Boolean).join(" · ")}</p>
        <div class="pa-actions"><button class="btn" data-play="${list}">${icons.play} Lecture</button><button class="btn ghost" data-shuffle="${list}">${icons.shuffle} Aléatoire</button>
          <button class="btn ghost icon-only" data-addall title="Ajouter à une playlist">${icons.plus}</button></div>
      </div>
    </header>
    <div class="pa-thead"><span>#</span><span>Titre</span><span>Durée</span></div>
    ${trackTable(rel.tracks, rel.album, { showAlbum: false })}${also}</div>`);
}

/** Profil d'un artiste qui n'existe que dans les exclus (source « exclusive ») : rien à demander à une plateforme. */
async function viewExclusiveProfile(id) {
  const [{ tracks, album_tracks: albumTracks = [] }, privacy] = await Promise.all([api("/exclusives"), artistPrivacy()]);
  const g = exclusiveGroups([...tracks, ...albumTracks]).find((x) => x.tracks.some((t) => t.artist_source === "exclusive" && t.artist_source_id === id));
  if (!g) throw new Error("Cet artiste n'a pas d'exclu (ou plus).");
  if (g.archive) return viewPersonaArtist("exclusive", id, { source: "exclusive", source_id: id, name: ARCHIVE_NAME });
  setTimeout(() => bindPrivacy(g, privacy));
  return g.pnl ? viewPnl(g) : viewExclusivesArtist(g, privacy);
}

async function viewArtist(source, id) {
  $("#content").innerHTML = skeleton("");
  if (source === "exclusive") return viewExclusiveProfile(id);
  const base = `/artists/${encodeURIComponent(source)}/${encodeURIComponent(id)}`;
  // Artiste à identités (ex. FEMTOGO) : une archive. Sa page est sa discographie, bâtie sur ses fichiers,
  // sans rien demander à Deezer (ni photo, ni titres, ni albums, ni artistes proches).
  const pers = await api(`${base}/personas`).catch(() => ({ personas: [] }));
  if (pers.personas?.length) return viewPersonaArtist(source, id, { source, source_id: id, name: ARCHIVE_NAME });
  const [artist, top, albums, related] = await Promise.all([
    api(base), api(`${base}/top-tracks`).catch(() => []),
    api(`${base}/albums`).catch(() => ({ albums: [], singles: [] })), api(`${base}/related`).catch(() => []),
  ]);
  // Exclus de l'artiste (ajoutés à la main) : tout en haut de sa page, avec l'année et le tag.
  const [{ tracks: exclusives, album_tracks: inAlbums = [] }, privacy] = await Promise.all([api(`${base}/exclusives?name=${encodeURIComponent(artist.name)}`).catch(() => ({ tracks: [] })), artistPrivacy()]);
  const added = { source, id, label: artist.name };
  const list = register(top, artist.name);
  gta.pending = isGtaArtist(artist);
  pnl.pending = !!pnlMember(artist.name);
  // Discographie : filtre (tout / albums / singles) et tri (récent / ancien / A-Z).
  const disco = { filter: "all", sort: "recent" };
  const year = (a) => a.year || "0";
  const sorted = (items) => [...items].sort(disco.sort === "az" ? (x, y) => x.title.localeCompare(y.title, "fr")
    : disco.sort === "old" ? (x, y) => year(x).localeCompare(year(y)) : (x, y) => year(y).localeCompare(year(x)));
  const albumCard = (a) => card({ href: `#/album/${a.source}/${a.source_id}`, cover: a.cover_url, title: a.title, subtitle: a.year?.slice(0, 4) });
  const discoHtml = () => {
    const f = disco.filter;
    const chips = (name, options, current) => `<div class="chips">${options.map(([k, label]) => `<button class="chip ${k === current ? "on" : ""}" data-disco-${name}="${k}">${label}</button>`).join("")}</div>`;
    const hasMany = (albums.albums?.length || 0) + (albums.singles?.length || 0) > 3;
    return (hasMany ? `<div class="disco-controls">${chips("filter", [["all", "Tout"], ["albums", "Albums"], ["singles", "Singles et EP"]], f)}${chips("sort", [["recent", "Récents"], ["old", "Anciens"], ["az", "A → Z"]], disco.sort)}</div>` : "")
      + (f !== "singles" ? shelf("Albums", sorted(albums.albums || []).map(albumCard)) : "")
      + (f !== "albums" ? shelf("Singles et EP", sorted(albums.singles || []).map(albumCard)) : "")
      + (f === "all" ? shelf("Autres versions", sorted(albums.other_versions || []).map(albumCard)) : "");
  };
  setTimeout(() => {
    bindLikeButtons();
    bindPrivacy(added, privacy);
    $("[data-artist-radio]")?.addEventListener("click", () => playStation(`Radio ${artist.name}`, () => api(`${base}/radio`)).catch((e) => toast(e.message)));
    const redraw = () => { const box = $("#artist-disco"); if (box) { box.innerHTML = discoHtml(); bindDisco(); } };
    const bindDisco = () => {
      $$("[data-disco-filter]").forEach((b) => (b.onclick = () => { disco.filter = b.dataset.discoFilter; redraw(); }));
      $$("[data-disco-sort]").forEach((b) => (b.onclick = () => { disco.sort = b.dataset.discoSort; redraw(); }));
      bindPage($("#artist-disco"));
    };
    bindDisco();
    ClipShow.artist(source, id, artist.name, $("#artist-clips"));
    // Biographie (Wikipédia) : arrivent après la page, sans la retarder.
    api(`${base}/bio`).then((bio) => {
      const box = $("#artist-bio");
      if (!box || !bio?.text) return;
      box.innerHTML = `<section class="section"><div class="section-head"><h2>À propos</h2></div>
        <div class="bio"><p class="bio-text clamp">${esc(bio.text)}</p>
        <div class="bio-foot"><button class="link-btn" data-bio-more>Lire la suite</button>${bio.url ? `<a class="bio-src" href="${esc(bio.url)}" target="_blank" rel="noopener">${esc(bio.source || "Source")}</a>` : ""}</div></div></section>`;
      $("[data-bio-more]", box).onclick = (e) => { const p = $(".bio-text", box); p.classList.toggle("clamp"); e.target.textContent = p.classList.contains("clamp") ? "Lire la suite" : "Réduire"; };
    }).catch(() => {});
  });
  return page(hero({
    cover: artist.picture_url, kind: "Artiste", title: artist.name, round: true, living: { motion: ["artists", source, id] },
    info: artist.fans ? `${artist.fans.toLocaleString("fr-FR")} fans` : "", list: top.length ? list : "",
    extra: `<button class="btn ghost" data-artist-radio>${icons.radio} Radio</button>` + likeButton("artist", artist.source, artist.source_id, state.likedArtists) + (exclusives.length || inAlbums.length ? privacyButton(added, privacy) : ""),
  }) + (exclusives.length ? `<section class="section exclusives"><div class="section-head"><h2>Exclus</h2></div>${trackTable(exclusives, `Exclus · ${artist.name}`, { showAlbum: false, numbers: false })}</section>` : "")
    + (inAlbums.length ? `<section class="section exclusives"><div class="section-head"><h2>Dans ses albums, sur Sona</h2></div>${trackTable(inAlbums, `Albums · ${artist.name}`, { numbers: false })}</section>` : "")
    + (top.length ? `<section class="section"><div class="section-head"><h2>Titres populaires</h2></div>${trackTable(top.slice(0, 10), artist.name)}</section>` : "")
    + `<div id="artist-clips"></div><div id="artist-disco">${discoHtml()}</div><div id="artist-bio"></div>`
    + shelf("Artistes similaires", related.map((a) => card({ href: `#/artist/${a.source}/${a.source_id}`, cover: a.picture_url, title: a.name, round: true })), { kind: "round" }));
}

const VISIBILITY = {
  private: ["Privée", "Toi seul la vois", icons.lock],
  friends: ["Partagée", "Tes amis la voient sur ton profil", icons.friends],
  collaborative: ["Collaborative", "Tes amis peuvent y ajouter des titres", icons.globe],
};

async function viewUserPlaylist(id) {
  if (id === FAVORITES.id) return viewFavorites();
  $("#content").innerHTML = skeleton("");
  const p = await api(`/me/playlists/${encodeURIComponent(id)}`).catch((e) => {
    // Import finalement impossible : le serveur a retiré la playlist vide et dit pourquoi.
    if (state.importing !== id) throw e;
    state.importing = null;
    toast(e.message, 9000);
    loadSidebar();
    go("#/library/playlists");
    return null;
  });
  if (!p) return null;
  const entries = p.entries || [];
  const tracks = entries.map((e) => e.track || e);
  const total = tracks.reduce((s, t) => s + (t.duration_seconds || 0), 0);
  const ctx = { playlist: p, entries };
  const importing = p.import_status === "importing";
  if (importing || state.importing === id) state.importing = importing ? id : null;
  if (importing) {
    const timer = setTimeout(() => location.hash === `#/playlist/${id}` && route(), 2500);
    onLeave(() => clearTimeout(timer));
  }
  const canAdd = !!p.can_edit && p.is_owner !== false && !importing;
  setTimeout(() => {
    bindPageSearch({ tracks, name: p.name, opts: { ctx }, noun: "cette playlist", addTo: canAdd ? p : null });
    $("[data-pl-menu]")?.addEventListener("click", () => playlistMenu(p));
    const art = desktop && p.is_owner && $(".hero-art");
    if (art) {
      art.classList.add("pickable");
      art.title = "Choisir une image";
      art.onclick = () => pickPlaylistCover(p);
    }
    $("[data-import-report]")?.addEventListener("click", () => importReport(p));
    $("[data-pl-full]")?.addEventListener("click", () => completeSpotify(p));
    if (state.completeSpotify === p.id && !importing) {
      state.completeSpotify = null;
      if (cappedSpotify(p)) completeSpotify(p);
    }
  });
  const synced = p.origin_url && p.synced_at && SOURCE_NAMES[p.origin] ? `Synchronisée avec ${SOURCE_NAMES[p.origin]} ${since(p.synced_at)}` : "";
  const progress = importing ? `<div class="import-progress"><div class="bar"><i style="width:${p.import_total ? Math.round((100 * p.import_done) / p.import_total) : 4}%"></i></div>
    <span>${p.import_total ? `Rapprochement des titres… ${p.import_done} / ${p.import_total}` : "Lecture de la playlist…"}</span></div>` : "";
  const vis = VISIBILITY[p.visibility] || VISIBILITY.private;
  return page(hero({
    cover: p.cover_url, covers: p.covers, kind: p.is_owner ? `Playlist · ${vis[0]}` : `Playlist de ${p.owner_name || "un ami"}`, title: p.name,
    by: p.description || "",
    info: [plural(tracks.length, "titre"), total ? minutesLabel(total / 60) : "", synced].filter(Boolean).join(" · "),
    list: tracks.length ? register(tracks, p.name, ctx) : "",
    extra: `<button class="btn ghost icon-only" data-pl-menu title="Options">${icons.more}</button>`,
  }) + progress + importBanner(p)
    + (cappedSpotify(p) ? `<p class="muted">Spotify ne donne que 100 titres par lien.</p><div class="pill-row"><button class="btn" data-pl-full>Récupérer tous les titres</button></div>`
      : p.import_error ? `<p class="${p.import_status === "failed" ? "error-text" : "muted"}">${esc(p.import_error)}</p>` : "")
    + pageSearchBar({ show: tracks.length > 5, noun: "cette playlist", canAdd })
    + `<div id="pl-tracks">${tracks.length ? trackTable(tracks, p.name, { ctx }) : empty(icons.note, "Playlist vide", "Ajoute des titres avec « Ajouter des morceaux », le bouton … d'un titre, ou depuis le lecteur.")}</div>`);
}

function playlistMenu(p) {
  actionSheet(p.name, playlistItems(p));
}

/** Les actions sur une playlist : le bouton « … » de sa page et le clic droit. */
function playlistItems(p) {
  const items = [];
  if (p.can_edit && p.is_owner !== false) {
    items.push({ icon: icons.pencil, label: "Renommer", run: async () => {
      const name = await askText({ title: "Renommer la playlist", value: p.name, confirm: "Renommer" });
      if (!name) return;
      await api(`/me/playlists/${p.id}`, { method: "PATCH", body: JSON.stringify({ name }) });
      savePins(pinList().map((pin) => (pin.href === `#/playlist/${p.id}` ? { ...pin, name } : pin)));
      loadSidebar(); route();
    } });
  }
  if (desktop && p.is_owner) {
    items.push({ icon: icons.image, label: "Choisir une image", sub: "Rangée sur Drivecord", run: () => pickPlaylistCover(p) });
    if (p.custom_cover) items.push({ icon: icons.close, label: "Retirer mon image", run: () => removePlaylistCover(p) });
  }
  if (p.is_owner) {
    items.push({ icon: VISIBILITY[p.visibility]?.[2] || icons.lock, label: `Visibilité : ${VISIBILITY[p.visibility]?.[0] || "Privée"}`, run: () => actionSheet("Qui peut la voir ?",
      Object.entries(VISIBILITY).map(([key, [label, sub, icon]]) => ({ icon, label, sub, checked: key === p.visibility, run: async () => {
        await api(`/me/playlists/${p.id}`, { method: "PATCH", body: JSON.stringify({ visibility: key }) });
        toast(`Playlist ${label.toLowerCase()}`); loadSidebar(); route();
      } }))) });
    if (p.origin_url && p.import_status !== "importing") items.push({ icon: icons.repeat, label: `Resynchroniser avec ${sourceName(p.origin)}`, sub: "Ajoute les titres apparus depuis (se fait aussi chaque jour)", run: async () => {
      try { await api(`/me/playlists/${p.id}/sync`, { method: "POST" }); toast("Resynchronisation lancée"); route(); } catch (e) { toast(e.message); }
    } });
    if (p.origin && p.import_status === "done") items.push({ icon: icons.check, label: "Rapport d'import", sub: "Trouvés, à vérifier, introuvables", run: () => importReport(p) });
  }
  if (p.track_count) items.push({ icon: icons.share, label: "Partager un lien…", sub: "Page publique : titres et extraits de 30 s", run: () => sonaShareSheet({ kind: "playlist", source: "sona", id: p.id, title: p.name, subtitle: plural(p.track_count, "titre"), cover_url: p.cover_url || (p.covers || [])[0] }) });
  if (p.is_owner) {
    items.push({ icon: icons.trash, label: "Supprimer la playlist", danger: true, run: async () => {
      if (!(await confirmSheet(`Supprimer « ${p.name} » ?`, "Supprimer"))) return;
      await api(`/me/playlists/${p.id}`, { method: "DELETE" });
      unpin(`#/playlist/${p.id}`);
      toast("Playlist supprimée"); loadSidebar();
      // Supprimée depuis le menu de gauche : la page ouverte reste, sauf si c'était la sienne.
      if (location.hash === `#/playlist/${p.id}`) go("#/library/playlists"); else route();
    } });
  }
  return items;
}

async function viewSmart(id) {
  $("#content").innerHTML = skeleton("");
  const [tracks, lists] = await Promise.all([
    api(`/smart/${encodeURIComponent(id)}?tz=${encodeURIComponent(tz())}`),
    state.smart.length ? state.smart : api(`/smart?tz=${encodeURIComponent(tz())}`).catch(() => []),
  ]);
  const meta = lists.find((s) => s.id === id) || { title: "Playlist intelligente", subtitle: "" };
  return page(hero({ cover: tracks[0]?.cover_url, kind: "Playlist intelligente", title: meta.title, info: meta.subtitle, list: register(tracks, meta.title), living: Telephone.livingOf(id, tracks) })
    + (tracks.length ? trackTable(tracks, meta.title) : empty(icons.sparkles, "Rien pour l'instant", "Cette playlist se remplit toute seule avec tes écoutes.")));
}

async function viewMix(id) {
  $("#content").innerHTML = skeleton("");
  const mix = (await api("/home/mixes")).find((m) => m.id === id);
  if (!mix) return page(empty(icons.note, "Mix introuvable", "Il a peut-être été renouvelé."));
  return page(hero({ cover: mix.covers[0], kind: "Mix Sona", title: mix.title, info: mix.subtitle, list: register(mix.tracks, mix.title), living: { mesh: Catalogue.mesh(id) } })
    + trackTable(mix.tracks, mix.title));
}

const LIB_KINDS = [["playlists", "Playlists", "list"], ["albums", "Albums", "disc"], ["artists", "Artistes", "mic"], ["files", "Mes fichiers", "share"], ["downloads", "Téléchargés", "download"]];

// « Titres favoris » : la playlist automatique des cœurs, toujours en tête des playlists.
// La pochette bat : dans le menu et les épingles, sa version fixe (thumb).
const FAVORITES = { id: "favoris", name: "Titres favoris", cover_url: "img/favoris.svg", thumb: "img/favoris-mini.svg" };
const favoritesCard = (count) => card({ href: `#/playlist/${FAVORITES.id}`, cover: FAVORITES.cover_url, title: FAVORITES.name, subtitle: plural(count, "titre") });

/** Les titres aimés en fiches de titre. Le serveur renvoie des entrées de bibliothèque (ni `artist` ni `album`) : à lire par ici. */
const likedTracks = async (limit) => ((await api(`/library/track?limit=${limit}`)).items || []).map((i) => {
  if (i.track) return i.track;
  const [artist, ...album] = String(i.subtitle || "").split(" • ");   // « Artiste • Album »
  return { source: i.source, source_id: i.source_id, title: i.title, artist, album: album.join(" • ") || null, cover_url: i.cover_url };
}).filter((t) => t.source_id);

/** Les titres aimés, du serveur. Un échec remonte : il ne doit pas éteindre les cœurs déjà affichés. */
async function favoriteTracks() {
  const tracks = await likedTracks(500);
  state.liked = new Set(tracks.map(trackKey));
  return tracks;
}

async function viewFavorites() {
  $("#content").innerHTML = skeleton("");
  const tracks = await favoriteTracks();
  const total = tracks.reduce((s, t) => s + (t.duration_seconds || 0), 0);
  const noun = "tes favoris";
  setTimeout(() => bindPageSearch({ tracks, name: FAVORITES.name, opts: {}, noun }));
  return page(hero({
    cover: FAVORITES.cover_url, kind: "Playlist automatique", title: FAVORITES.name,
    info: [plural(tracks.length, "titre"), total ? minutesLabel(total / 60) : ""].filter(Boolean).join(" · "),
    list: tracks.length ? register(tracks, FAVORITES.name) : "",
  }) + pageSearchBar({ show: tracks.length > 5, noun })
    + `<div id="pl-tracks">${tracks.length ? trackTable(tracks, FAVORITES.name) : empty(icons.heart, "Aucun favori pour l'instant", "Touche le cœur d'un titre : il arrive ici tout seul.")}</div>`);
}

/** « Mes fichiers » : ses propres audios, vérifiés par le serveur, écoutables par soi seul. */
async function myFiles() {
  const data = await api("/uploads");
  const tracks = data.tracks;
  const list = register(tracks, "Mes fichiers");
  const mb = (b) => b >= 1073741824 ? `${+(b / 1073741824).toFixed(1)} Go`.replace(".", ",") : `${(b / 1048576).toFixed(b < 10485760 ? 1 : 0).replace(".", ",")} Mo`;
  setTimeout(() => {
    const input = $("#up-input");
    $("[data-upload]")?.addEventListener("click", () => input.click());
    input?.addEventListener("change", () => sendFiles([...input.files], data.max_file_bytes));
  });
  return `<p class="page-sub">${plural(tracks.length, "fichier")} · ${mb(data.used_bytes)} sur ${mb(data.quota_bytes)} · toi seul peux les écouter</p>
    <div class="pill-row"><button class="btn" data-upload>${icons.plus} Ajouter des fichiers</button>
      ${tracks.length ? `<button class="btn ghost" data-play="${list}">${icons.play} Lecture</button><button class="btn ghost" data-shuffle="${list}">${icons.shuffle} Aléatoire</button>` : ""}</div>
    <input type="file" id="up-input" accept=".mp3,.m4a,.flac,.wav,.ogg,audio/*" multiple hidden>
    <p class="muted" id="up-status" role="status"></p>
    ${tracks.length ? trackTable(tracks, "Mes fichiers", { showAlbum: true }) : empty(icons.note, "Aucun fichier", "Ajoute tes MP3, M4A, FLAC, WAV ou OGG (100 Mo par fichier) : ils rejoignent ta bibliothèque et tes playlists.")}`;
}

/** Envoi un par un ; chaque refus dit pourquoi, sans arrêter les suivants. */
async function sendFiles(files, maxBytes) {
  const refused = [];
  let sent = 0;
  for (const [i, file] of files.entries()) {
    const status = $("#up-status");
    if (status) status.textContent = `Envoi et vérification ${i + 1}/${files.length} : ${file.name}`;
    try {
      if (file.size > maxBytes) throw new Error("Fichier trop lourd (100 Mo maximum).");
      await api(`/uploads?filename=${encodeURIComponent(file.name.slice(-250))}`, { method: "POST", headers: { "Content-Type": "application/octet-stream" }, body: file });
      sent++;
    } catch (e) { refused.push(`${file.name} : ${e.message}`); }
  }
  heardCache = { at: 0, data: null };
  await route();
  const status = $("#up-status");
  if (status && refused.length) status.textContent = refused.join(" · ");
  if (sent) toast(`${plural(sent, "fichier")} ajouté${sent > 1 ? "s" : ""}`);
}

async function deleteUpload(t) {
  if (!(await confirmSheet(`Supprimer « ${t.title} » ? Le fichier sera effacé du serveur, de tes playlists et de ta bibliothèque.`, "Supprimer"))) return;
  try {
    await api(`/uploads/${encodeURIComponent(t.source_id)}`, { method: "DELETE" });
    state.liked.delete(trackKey(t));
    heardCache = { at: 0, data: null };
    toast("Fichier supprimé");
    route();
  } catch (e) { toast(e.message); }
}

async function viewLibrary(kind) {
  if (!LIB_KINDS.some(([k]) => k === kind)) kind = "playlists";
  const title = phoneUI() ? Telephone.LIB[kind] : "Bibliothèque";   // sur téléphone, chaque rubrique est une page
  const seg = phoneUI() ? "" : `<nav class="segmented lib-tabs" aria-label="Bibliothèque">${LIB_KINDS.map(([k, label, icon]) => `<a href="#/library/${k}" ${k === kind ? 'class="on" aria-current="page"' : ""}>${icons[icon]}${label}</a>`).join("")}</nav>`;
  $("#content").innerHTML = page(`<h1 class="page-title">${title}</h1>${seg}<div class="loading-row"><span class="spinner"></span></div>`);
  // Sur téléphone les onglets défilent : celui de la page doit se voir.
  const showTab = () => $(".lib-tabs .on")?.scrollIntoView({ inline: "center", block: "nearest" });
  setTimeout(showTab, 400);
  let body = "";
  if (kind === "playlists") {
    const [playlists, smart, favorites] = await Promise.all([api("/me/playlists").catch(() => []), api(`/smart?tz=${encodeURIComponent(tz())}`).catch(() => []),
      favoriteTracks().then((t) => t.length, () => state.liked.size)]);
    state.playlists = playlists;
    state.smart = smart;
    renderSidebarLists();
    if (playlists.some((p) => p.import_status === "importing")) {
      const timer = setTimeout(() => location.hash.startsWith("#/library") && route(), 2500);
      onLeave(() => clearTimeout(timer));
    }
    setTimeout(() => {
      $("[data-new-pl]")?.addEventListener("click", () => newPlaylist());
      $("[data-import-pl]")?.addEventListener("click", importPlaylist);
    });
    body = `<div class="pill-row"><button class="btn" data-new-pl>${icons.plus} Nouvelle</button><button class="btn ghost" data-import-pl>${icons.download} Importer</button></div>
      ${shelf("Faites pour toi", smart.map((s) => card({ href: `#/smart/${s.id}`, covers: s.covers, cover: s.covers[0], title: s.title, subtitle: plural(s.count, "titre") })))}
      <section class="section"><div class="section-head"><h2>Tes playlists</h2></div>
      <div class="grid">${favoritesCard(favorites)}${playlists.map((p) => {
        const importing = p.import_status === "importing";
        return card({
          href: `#/playlist/${p.id}`, cover: p.cover_url || (p.covers || [])[0], covers: p.cover_url ? null : p.covers, title: p.name,
          subtitle: importing ? `Import… ${p.import_done}/${p.import_total ?? "?"}` : p.import_status === "failed" ? "Import impossible" : `${plural(p.track_count, "titre")}${p.is_owner === false ? ` · ${p.owner_name}` : ""}`,
        });
      }).join("")}</div>
      ${playlists.length ? "" : `<p class="muted">Crée ta première playlist, ou importe-en une depuis Spotify, Apple Music, Deezer, YouTube ou SoundCloud.</p>`}</section>`;
  } else if (kind === "files") {
    body = await myFiles();
  } else if (kind === "downloads") {
    const tracks = offline.meta;
    const list = register(tracks, "Téléchargés");
    let usage = "";
    try { const e = await navigator.storage?.estimate?.(); if (e?.usage) usage = ` · ${(e.usage / 1048576).toFixed(0)} Mo utilisés`; } catch {}
    setTimeout(() => $("[data-dl-clear]")?.addEventListener("click", async () => { await offlineClear(); toast("Téléchargements supprimés"); route(); }));
    body = tracks.length ? `<p class="page-sub">${plural(tracks.length, "titre")}${usage}</p><div class="pill-row"><button class="btn" data-play="${list}">${icons.play} Lecture</button><button class="btn ghost" data-shuffle="${list}">${icons.shuffle} Aléatoire</button><button class="btn ghost" data-dl-clear>${icons.trash} Tout supprimer</button></div>${trackTable(tracks, "Téléchargés")}`
      : empty(icons.download, "Aucun titre téléchargé", offline.supported ? "Dans le menu « ⋯ » d'un titre, ou avec le bouton de l'album : « Télécharger pour l'écoute hors ligne »." : "Le hors ligne n'est pas disponible dans ce navigateur.");
  } else {
    const k = kind === "albums" ? "album" : "artist";
    const data = await api(`/library/${k}?limit=500`).catch(() => ({ items: [] }));
    const items = data.items || [];
    (k === "album" ? state.likedAlbums = new Set(items.map(trackKey)) : state.likedArtists = new Set(items.map(trackKey)));
    body = items.length ? `<div class="grid ${k === "artist" ? "round-grid" : ""}">${items.map((i) => card({
      href: `#/${k}/${i.source}/${i.source_id}`, cover: i.cover_url, title: i.title, subtitle: i.subtitle || "", round: k === "artist",
    })).join("")}</div>` : empty(k === "album" ? icons.disc : icons.mic, "Rien ici pour l'instant", `Ajoute ${k === "album" ? "un album" : "un artiste"} avec le cœur de sa fiche.`);
  }
  return page(`<h1 class="page-title">${title}</h1>${seg}${body}`);
}

async function newPlaylist(tracks = []) {
  const name = await askText({ title: "Nouvelle playlist", placeholder: "Nom de la playlist", confirm: "Créer" });
  if (!name) return null;
  try {
    const created = await api("/me/playlists", { method: "POST", body: JSON.stringify({ name, tracks: tracks.map(cleanTrack) }) });
    toast(tracks.length ? `Ajouté à « ${name} »` : "Playlist créée");
    loadSidebar();
    if (!tracks.length) go(`#/playlist/${created.id}`);
    return created;
  } catch (e) { toast(e.message); return null; }
}

async function importPlaylist() {
  const picked = await askText({
    file: ".csv", fileLabel: "Choisir le fichier .csv",
    title: "Importer une playlist", placeholder: "Lien Spotify, Apple Music, Deezer, YouTube ou SoundCloud", confirm: "Importer",
    hint: "Colle le lien de partage d'une playlist publique (ou des likes d'un profil SoundCloud) : Sona retrouve chaque titre, te dit ce qui est à vérifier, et la resynchronise chaque jour. Playlist Spotify de plus de 100 titres : exporte-la sur exportify.net et choisis le fichier.",
    link: ["https://exportify.net", "Ouvrir Exportify"],
  });
  if (!picked) return;
  // La réponse arrive une fois la playlist lue chez sa source : rien n'est créé si elle ne s'ouvre pas.
  toast("Lecture de la playlist…", 15000);
  try {
    const body = typeof picked === "string" ? { url: picked.trim() }
      : { url: await picked.text(), name: picked.name.replace(/\.csv$/i, "").replace(/_/g, " ") };
    const created = await api("/me/playlists/import", { method: "POST", body: JSON.stringify(body) });
    toast("Import lancé");
    state.completeSpotify = created.id; // appli Windows : s'il en manque, la suite se fait toute seule
    go(`#/playlist/${created.id}`);
  } catch (e) { toast(e.message, 9000); }
}

/** La playlist Spotify dont le lien n'a donné que les 100 premiers titres (appli Windows seulement). */
const cappedSpotify = (p) => !!desktop?.spotifyExport && p.is_owner && p.origin === "spotify" && p.import_status === "done"
  && /premiers titres/.test(p.import_error || "") && /playlist\/[A-Za-z0-9]+/.test(p.origin_url || "");

/** Exportify, dans sa fenêtre, donne le fichier complet : le reste s'ajoute à la même playlist. */
async function completeSpotify(p) {
  try {
    const csv = await desktop.spotifyExport(p.origin_url.match(/playlist\/([A-Za-z0-9]+)/)[1]);
    if (!csv) return;
    await api("/me/playlists/import", { method: "POST", body: JSON.stringify({ url: csv, playlist_id: p.id }) });
    if (location.hash === `#/playlist/${p.id}`) route(); else go(`#/playlist/${p.id}`);
  } catch (e) { toast(e.message || String(e)); }
}

// ── Rapport d'import (trouvés, à vérifier, introuvables) ──────────────────
const SOURCE_NAMES = { deezer: "Deezer", spotify: "Spotify", apple: "Apple Music", youtube: "YouTube", soundcloud: "SoundCloud" };
const sourceName = (s) => SOURCE_NAMES[s] || s || "";
const IMPORT_FILTERS = [["uncertain", "À vérifier"], ["missing", "Introuvables"], ["found", "Trouvés"]];

/** Bandeau d'une playlist importée : ce qu'il reste à vérifier, et la dernière resynchro. */
function importBanner(p) {
  if (!p.origin || p.import_status !== "done") return "";
  const uncertain = p.import_uncertain || 0, missing = p.import_missing || 0, added = p.import_added || 0;
  if (!uncertain && !missing && !added) return "";
  const title = uncertain ? plural(uncertain, "titre à vérifier", "titres à vérifier")
    : missing ? plural(missing, "titre introuvable", "titres introuvables") : plural(added, "nouveau titre", "nouveaux titres");
  const parts = [];
  if (uncertain && missing) parts.push(plural(missing, "introuvable"));
  if (added && (uncertain || missing)) parts.push(`+${added} à la dernière synchro`);
  parts.push(uncertain || missing ? "Vérifie et corrige en un clic" : "Ajoutés depuis la playlist d'origine");
  return `<button class="import-banner" data-import-report>${icons.check}<span><b>${esc(title)}</b><small>${esc(parts.join(" · "))}</small></span>${icons.right}</button>`;
}

async function importReport(p, filter) {
  let report;
  try { report = await api(`/me/playlists/${p.id}/import`); } catch (e) { return toast(e.message); }
  filter = filter || (report.counts.uncertain ? "uncertain" : report.counts.missing ? "missing" : "found");
  const wrap = openSheet(`<h2 class="sheet-title">Rapport d'import</h2><p class="muted">${esc(p.name)}</p><div class="imp-tiles"></div><div class="imp-list"></div>`, {
    cls: "import-sheet", onClose: () => location.hash === `#/playlist/${p.id}` && route(),
  });
  const paint = () => {
    $(".imp-tiles", wrap).innerHTML = IMPORT_FILTERS.map(([key, label]) => `<button class="imp-tile ${key === filter ? "on" : ""}" data-imp-filter="${key}"><b>${report.counts[key] || 0}</b><span>${label}</span></button>`).join("");
    const items = report.items.filter((i) => i.status === filter);
    $(".imp-list", wrap).innerHTML = items.length ? items.map((i) => {
      const m = i.matched, o = i.original;
      const moved = m && (m.title !== o.title || m.artist !== o.artist);
      return `<div class="imp-row" data-imp-item="${i.id}">
        <img src="${esc(big((m || o).cover_url, 120))}" alt="" onerror="this.style.visibility='hidden'">
        <div class="imp-text"><b>${esc(o.title)}</b><span>${esc(o.artist)} · ${esc(sourceName(o.source))}</span>
          ${moved ? `<span class="imp-to">↳ ${esc(m.title)} — ${esc(m.artist)}</span>` : ""}
          ${i.reason ? `<small>${esc(i.reason)}</small>` : ""}</div>
        <div class="imp-actions">
          ${m && i.status !== "found" ? `<button class="tbtn small" data-imp-act="accept" title="C'est le bon titre">${icons.check}</button>` : ""}
          <button class="btn ghost small" data-imp-act="fix">Corriger</button>
          ${i.entry_id ? `<button class="tbtn small" data-imp-act="remove" title="Retirer de la playlist">${icons.trash}</button>` : ""}
        </div></div>`;
    }).join("") : `<p class="muted imp-empty">${filter === "found" ? "Aucun titre." : "Rien à corriger ici : tout est en ordre."}</p>`;
  };
  const applyItem = (updated) => {
    const index = report.items.findIndex((i) => i.id === updated.id);
    if (index < 0) return;
    const before = report.items[index].status;
    report.items[index] = updated;
    if (before !== updated.status) { report.counts[before] -= 1; report.counts[updated.status] = (report.counts[updated.status] || 0) + 1; }
    paint();
  };
  wrap.addEventListener("click", async (e) => {
    const tile = e.target.closest("[data-imp-filter]");
    if (tile) { filter = tile.dataset.impFilter; return paint(); }
    const btn = e.target.closest("[data-imp-act]");
    if (!btn) return;
    const item = report.items.find((i) => i.id === Number(btn.closest("[data-imp-item]").dataset.impItem));
    if (btn.dataset.impAct === "fix") return importFix(p, item, applyItem);
    btn.disabled = true;
    try { applyItem(await fixImport(p.id, item.id, { action: btn.dataset.impAct })); toast(btn.dataset.impAct === "accept" ? "Validé" : "Retiré de la playlist"); }
    catch (err) { toast(err.message); btn.disabled = false; }
  });
  paint();
}

const fixImport = (pid, itemId, body) => api(`/me/playlists/${pid}/import/${itemId}`, { method: "POST", body: JSON.stringify(body) });

/** Corriger un titre : en chercher un autre au catalogue, ou coller un lien YouTube / SoundCloud. */
function importFix(p, item, onFixed) {
  const o = item.original;
  const wrap = openSheet(`<h2 class="sheet-title">Corriger le titre</h2>
    <p class="muted">${esc(o.title)} — ${esc(o.artist)} · ${esc(sourceName(o.source))}${item.reason ? `<br>${esc(item.reason)}` : ""}</p>
    <form class="imp-search"><input class="field" name="q" value="${esc(`${o.artist} ${o.title}`)}" placeholder="Titre, artiste" autocomplete="off"><button class="btn small">${icons.search}</button></form>
    <div class="imp-results"><div class="loading-row"><span class="spinner"></span></div></div>
    <h3 class="set-head">Ou coller un lien YouTube / SoundCloud</h3>
    <form class="imp-link"><input class="field" name="url" placeholder="https://youtu.be/… ou https://soundcloud.com/…" autocomplete="off"><button class="btn small">Utiliser</button></form>
    <p class="muted small-note">Le titre se lira depuis cet audio-là.</p>`, { cls: "import-sheet" });
  let results = [];
  const done = (updated) => { onFixed(updated); wrap.querySelector(".sheet-backdrop").click(); toast("Titre corrigé"); };
  const search = async (q) => {
    const box = $(".imp-results", wrap);
    box.innerHTML = `<div class="loading-row"><span class="spinner"></span></div>`;
    results = ((await api(`/search?q=${encodeURIComponent(q)}`).catch(() => ({ tracks: [] }))).tracks || []).slice(0, 8);
    box.innerHTML = results.length ? results.map((t, k) => `<button class="imp-pick" data-pick="${k}"><img src="${esc(big(t.cover_url, 120))}" alt=""><span><b>${esc(t.title)}</b><small>${esc(t.artist)}${t.album ? ` · ${esc(t.album)}` : ""}</small></span><em>${t.duration_seconds ? fmt(t.duration_seconds) : ""}</em></button>`).join("")
      : `<p class="muted">Aucun résultat.</p>`;
  };
  $(".imp-search", wrap).onsubmit = (e) => { e.preventDefault(); search(e.target.q.value.trim()); };
  $(".imp-results", wrap).onclick = async (e) => {
    const pick = e.target.closest("[data-pick]");
    if (!pick) return;
    try { done(await fixImport(p.id, item.id, { action: "replace", track: cleanTrack(results[Number(pick.dataset.pick)]) })); } catch (err) { toast(err.message); }
  };
  $(".imp-link", wrap).onsubmit = async (e) => {
    e.preventDefault();
    const url = e.target.url.value.trim();
    if (!url) return;
    try { done(await fixImport(p.id, item.id, { action: "link", url })); } catch (err) { toast(err.message); }
  };
  search(`${o.artist} ${o.title}`);
}

// ── Santé de la lecture (admin) ───────────────────────────────────────────

const STATES = {
  ok: ["Tout fonctionne", "La musique se lance normalement.", "ok"],
  degraded: ["Lecture perturbée", "Certains titres ne se lancent pas.", "warn"],
  down: ["Lecture en panne", "Les titres ne se lancent plus.", "bad"],
};

function ago(seconds) {
  if (seconds == null) return "jamais";
  if (seconds < 90) return "à l'instant";
  if (seconds < 3600) return `il y a ${Math.round(seconds / 60)} min`;
  if (seconds < 86400) return `il y a ${Math.round(seconds / 3600)} h`;
  return `il y a ${Math.round(seconds / 86400)} j`;
}

async function viewHealth() {
  $("#content").innerHTML = skeleton("Santé de la lecture");
  const data = await api("/admin/streaming");
  const h = data.health;
  const [title, sub, tone] = STATES[h.state] || STATES.ok;
  const update = data.ytdlp.last_update;
  const cookies = data.cookies;
  const cookieState = !cookies.present ? ["Aucun fichier", "bad"] : cookies.logged_in === false ? ["Déconnectés (expirés)", "bad"]
    : cookies.logged_in ? ["Connectés", "ok"] : ["Pas encore vérifiés", "warn"];
  setTimeout(bindHealth);
  return page(`<h1 class="page-title">État de la lecture</h1>
    <p class="page-sub">Sona surveille la lecture et se répare tout seul quand il peut. Ici, de quoi réparer le reste sans toucher au serveur.</p>
    <div class="health-hero ${tone}"><span class="dot"></span><div><div class="t">${title}</div>
      <div class="s">${esc(h.advice || sub)}</div>
      <div class="meta">${h.recent_ok} titre(s) lancé(s) · ${h.recent_failures} échec(s) sur la dernière demi-heure · dernier titre lancé ${ago(h.last_success_seconds)}</div></div></div>
    <div class="health-grid">
      <section class="health-card">
        <div class="k">Cookies YouTube</div><div class="v"><span class="pill-state ${cookieState[1]}">${cookieState[0]}</span></div>
        <p>${cookies.updated_at ? `Envoyés ${ago(Date.now() / 1000 - cookies.updated_at)}.` : ""} YouTube les demande pour ne pas prendre le serveur pour un robot. Ils expirent de temps en temps.</p>
        <details><summary>Comment les exporter</summary><ol>
          <li>Ouvre une fenêtre de <b>navigation privée</b> et connecte-toi sur youtube.com.</li>
          <li>Avec l'extension « Get cookies.txt LOCALLY », exporte les cookies <b>de ce site uniquement</b>.</li>
          <li><b>Ferme la fenêtre privée</b> tout de suite (sinon Google change les cookies et l'export meurt).</li>
          <li>Envoie le fichier ici.</li></ol></details>
        <label class="btn" style="cursor:pointer">${icons.plus} Envoyer cookies.txt<input type="file" id="cookie-file" accept=".txt,text/plain" hidden></label>
      </section>
      <section class="health-card">
        <div class="k">yt-dlp</div><div class="v">${esc(data.ytdlp.version || "?")}</div>
        <p>${update ? `${esc(update.message)} <span class="muted">(${ago(Date.now() / 1000 - update.checked_at)})</span>` : "Mise à jour automatique chaque nuit à 4 h, avec essai de lecture et retour à l'ancienne version si la nouvelle casse quelque chose."}</p>
        <div style="display:flex;gap:10px;flex-wrap:wrap">
          <button class="btn" id="ytdlp-update">Mettre à jour</button>
          <button class="btn ghost" id="selftest">Essai de lecture</button>
        </div>
      </section>
    </div>
    <p class="health-result" id="health-result"></p>`);
}

function bindHealth() {
  const result = (text, bad) => { const el = $("#health-result"); if (el) { el.textContent = text; el.classList.toggle("bad", !!bad); } };
  $("#cookie-file")?.addEventListener("change", async (e) => {
    const file = e.target.files[0];
    if (!file) return;
    result("Envoi et vérification auprès de YouTube…");
    try {
      const got = await api("/admin/youtube-cookies", { method: "POST", body: JSON.stringify({ content: await file.text() }) });
      result(got.message, got.logged_in === false);
      setTimeout(route, 1500);
    } catch (err) { result(err.message, true); }
  });
  $("#selftest")?.addEventListener("click", async () => {
    result("Essai de lecture d'une vidéo YouTube…");
    try {
      const got = await api("/admin/streaming/selftest", { method: "POST" });
      result(got.ok ? `YouTube répond (${got.message}).` : got.message, !got.ok);
    } catch (err) { result(err.message, true); }
  });
  $("#ytdlp-update")?.addEventListener("click", async () => {
    try { result((await api("/admin/ytdlp/update", { method: "POST" })).message); } catch (err) { result(err.message, true); }
  });
}

// ── Lecture ───────────────────────────────────────────────────────────────

function shuffled(list) {
  const a = [...list];
  for (let i = a.length - 1; i > 0; i--) { const j = Math.floor(Math.random() * (i + 1)); [a[i], a[j]] = [a[j], a[i]]; }
  return a;
}

function playList(tracks, index, name, { keepStation = false } = {}) {
  let queue = [...tracks];
  if (!queue.length) return;
  // Invité d'une écoute ensemble : un titre touché se propose à la session
  // (ou on quitte la session pour l'écouter seul).
  // Station publique : choisir un titre à soi, c'est la quitter.
  if (station.state?.track) stationLeave();
  if (partyGuest()) {
    const t = queue[index] || queue[0];
    return actionSheet(t.title, [
      { icon: icons.headphones, label: "Proposer à la session", sub: "La plus votée passe après le titre en cours", run: () => partyPropose(t) },
      party.state.is_host
        ? { icon: icons.play, label: "Piloter depuis cet appareil et l'écouter", run: async () => { await partyTake(); playList(tracks, index, name, { keepStation }); } }
        : { icon: icons.play, label: "Quitter la session et l'écouter", run: async () => { await partyLeave(); playList(tracks, index, name, { keepStation }); } },
    ]);
  }
  if (state.shuffle) {
    const first = queue.splice(index, 1)[0];
    queue = [first, ...shuffled(queue)];
    index = 0;
  }
  if (!keepStation) state.station = null;
  state.queue = queue;
  state.name = name || "";
  playAt(index);
}

/** Un titre lancé depuis une recherche : il joue seul, et la suite est ta file
 * perso (comme Apple Music) — un mélange de tes titres aimés et de morceaux qui
 * vont bien avec lui — au lieu des autres résultats de la recherche. */
let personalSeq = 0;
async function playFromSearch(track) {
  if (!track) return;
  state.shuffle = false;
  playList([track], 0, "Ta file perso");
  if (partyGuest()) return;
  const mine = ++personalSeq;
  // Si le titre se termine (ou échoue) avant que la file soit prête, extendQueue l'attend.
  const pending = personalMix(track).catch(() => []);
  state.personalPending = pending;
  const mix = await pending;
  if (state.personalPending === pending) state.personalPending = null;
  // Le titre a changé (ou la file a été modifiée) pendant la préparation : on ne touche à rien.
  if (mine !== personalSeq || state.queue.length !== 1 || !sameTrack(state.queue[0], track)) return;
  if (!mix.length) return;
  state.queue.push(...mix);
  if (panelTab() === "queue") renderQueue();
}

/** Ta file perso : tes titres aimés (mélangés) en alternance avec des morceaux proches du titre choisi. */
async function personalMix(seed, size = 24) {
  const [liked, similar] = await Promise.all([
    likedTracks(500).catch(() => []),
    djLoader(seed)().catch(() => []),
  ]);
  const pool = (list) => shuffled(list.filter((t) => t?.source && t?.source_id && !sameTrack(t, seed)));
  const mine = pool(liked), near = pool(similar);
  const out = [], seen = new Set([trackKey(seed)]);
  for (let i = 0; out.length < size && (i < mine.length || i < near.length); i++) {
    for (const t of [mine[i], near[i]]) {
      if (t && !seen.has(trackKey(t)) && out.length < size) { seen.add(trackKey(t)); out.push(t); }
    }
  }
  return out;
}

/** Radio (station Deezer, radio DJ, radio d'artiste…) : la file se recharge
    d'elle-même quand elle se vide. */
async function playStation(name, loader) {
  if (station.state?.track) stationLeave();
  if (partyGuest()) return toast("Tu es dans une écoute ensemble : c'est l'hôte qui choisit la musique");
  const tracks = await loader();
  if (!tracks?.length) throw new Error("Rien à jouer pour cette radio.");
  state.shuffle = false;
  playList(tracks, 0, name, { keepStation: true });
  state.station = { name, loader };
}

/** « Si tu aimes ce titre » : des artistes proches, jamais écoutés. */
async function startDiscoverRadio(t) {
  toast(`Découvertes autour de ${t.artist}…`);
  const loader = () => api(`/discover/radio/${encodeURIComponent(artistSrc(t))}/${encodeURIComponent(t.artist_source_id)}?artist=${encodeURIComponent(t.artist)}`);
  try { await playStation(`Si tu aimes ${t.artist}`, loader); }
  catch (e) { toast(e.message === "Rien à jouer pour cette radio." ? "Tu connais déjà tous les artistes proches !" : e.message); }
}

/** Radio DJ à partir d'un titre : des morceaux qui s'enchaînent bien avec lui. */
function djLoader(seed) {
  return () => {
    const exclude = state.queue.slice(-150).map((t) => t.source_id).join(",");
    const q = new URLSearchParams({ title: seed.title, artist: seed.artist, exclude });
    return api(`/djradio/${encodeURIComponent(seed.source)}/${encodeURIComponent(seed.source_id)}?${q}`);
  };
}

/** File terminée : la radio continue, ou la lecture automatique (réglage
    de l'app) enchaîne sur des titres similaires. */
async function extendQueue() {
  const last = state.queue[state.queue.length - 1];
  // Invité d'une écoute ensemble : c'est l'hôte qui choisit la suite.
  if (!last || partyGuest()) return false;
  // File perso en préparation (titre lancé depuis une recherche) : on l'attend d'abord.
  if (state.personalPending) {
    const before = state.queue.length;
    await state.personalPending;
    if (state.queue.length > before) return true;
  }
  let loader = state.station?.loader;
  if (!loader && state.settings?.autoplay !== false) loader = djLoader(last);
  if (!loader) return false;
  const queue = state.queue;
  const unheard = (list) => list.filter((t) => !state.queue.some((q) => sameTrack(q, t)));
  try {
    let fresh = unheard(await loader());
    if (fresh.length && npClip.expected()) fresh = await ClipShow.near(fresh);
    // Une autre file a été lancée entre-temps, ou un envoi parallèle a déjà ajouté les mêmes titres.
    if (state.queue !== queue) return false;
    fresh = unheard(fresh);
    if (!fresh.length) return false;
    state.queue.push(...fresh);
    if (!state.station) state.name = state.name || "Lecture automatique";
    if (panelTab() === "queue") renderQueue();
    return true;
  } catch { return false; }
}

function playNext(track) {
  if (state.index < 0) return playList([track], 0, "");
  state.queue.splice(state.index + 1, 0, track);
  listenAhead([track]);
  toast(`« ${track.title} » sera lu ensuite`);
  if (panelTab() === "queue") renderQueue();
}

function addToQueue(track) {
  if (state.index < 0) return playList([track], 0, "");
  state.queue.push(track);
  toast(`« ${track.title} » ajouté à la file`);
  if (panelTab() === "queue") renderQueue();
}

// ── Écoute hors ligne ────────────────────────────────────────────────────
// Les titres téléchargés sont gardés dans le stockage du navigateur (ou de
// l'app Windows) : lisibles sans réseau, et la page « Téléchargés » s'ouvre
// toute seule quand le serveur est injoignable.

/** Version d'un exclu choisie à la main dans le menu « Qualité » (sinon, selon les réglages). */
const exclVersion = new Map();
const streamUrl = (t) => t.local_url || `${BASE}/stream/${encodeURIComponent(t.source)}/${encodeURIComponent(t.source_id)}?token=${encodeURIComponent(token)}`
  + `&quality=${encodeURIComponent(state.settings?.quality || "best")}`
  + (t.exclusive && exclVersion.has(t.source_id) ? `&version=${encodeURIComponent(exclVersion.get(t.source_id))}` : "");
/** Ce que lit <audio> pour ce titre : le son de son clip si la personne l'a choisi, sinon le morceau. (Les téléchargements, eux, gardent `streamUrl`.) */
const playUrl = (t) => npClip.sound(t) || streamUrl(t);
const OFFLINE_CACHE = "sona-offline-v1";
const offline = {
  supported: "caches" in window,
  meta: (() => { try { const v = JSON.parse(store.get("sona.offline")); return Array.isArray(v) ? v : []; } catch { return []; } })(),
  busy: new Set(), url: null,
};
const offlineKey = (t) => `https://offline.sona.local/${encodeURIComponent(t.source)}/${encodeURIComponent(t.source_id)}`;
const offlineHas = (t) => offline.supported && offline.meta.some((m) => sameTrack(m, t));
const offlineSave = () => store.set("sona.offline", offline.meta.length ? JSON.stringify(offline.meta) : null);

async function offlineUrl(t) {
  try {
    const hit = await (await caches.open(OFFLINE_CACHE)).match(offlineKey(t));
    if (!hit) return null;
    if (offline.url) URL.revokeObjectURL(offline.url);
    offline.url = URL.createObjectURL(await hit.blob());
    return offline.url;
  } catch { return null; }
}

async function offlineDownload(t) {
  if (!offline.supported) return toast("Le hors ligne n'est pas disponible ici");
  const key = trackKey(t);
  if (offlineHas(t) || offline.busy.has(key)) return;
  offline.busy.add(key);
  toast(`Téléchargement de « ${t.title} »…`);
  try {
    navigator.storage?.persist?.();
    // `live=false` : le fichier vérifié et complet, pas le relais direct de YouTube.
    const url = `${streamUrl(t)}&live=false`;
    const res = await fetch(url);
    if (!res.ok) throw new Error(await explainPlaybackError(url));
    const blob = await res.blob();
    if (blob.size < 20000) throw new Error("fichier audio incomplet");
    const cache = await caches.open(OFFLINE_CACHE);
    await cache.put(offlineKey(t), new Response(blob, { headers: { "Content-Type": blob.type || "audio/mpeg" } }));
    offline.meta.push(cleanTrack(t));
    offlineSave();
    toast(`« ${t.title} » disponible hors ligne`);
  } catch (e) {
    toast(`Téléchargement impossible : ${e.message}`);
  } finally {
    offline.busy.delete(key);
    if (location.hash.startsWith("#/library/downloads")) route();
  }
}

/** App Windows : le titre en vrai fichier dans Musique\Sona (le fichier téléchargé, ou le complet s'il ne l'est pas encore). */
async function saveToPc(t) {
  if (!desktop?.saveTrack) return;
  toast(`Enregistrement de « ${t.title} »…`);
  try {
    let blob = null;
    try { const hit = await (await caches.open(OFFLINE_CACHE)).match(offlineKey(t)); if (hit) blob = await hit.blob(); } catch {}
    if (!blob) {
      const url = `${streamUrl(t)}&live=false`;
      const res = await fetch(url);
      if (!res.ok) throw new Error(await explainPlaybackError(url));
      blob = await res.blob();
    }
    if (blob.size < 20000) throw new Error("fichier audio incomplet");
    await desktop.saveTrack(`${t.artist} - ${t.title}`, blob.type, await blob.arrayBuffer());
    toast("Enregistré dans Musique\\Sona");
  } catch (e) {
    toast(`Enregistrement impossible : ${e.message}`);
  }
}

async function offlineRemove(t) {
  try { await (await caches.open(OFFLINE_CACHE)).delete(offlineKey(t)); } catch {}
  offline.meta = offline.meta.filter((m) => !sameTrack(m, t));
  offlineSave();
}

async function offlineClear() {
  try { await caches.delete(OFFLINE_CACHE); } catch {}
  offline.meta = [];
  offlineSave();
}

/** Plusieurs titres à la suite (un album), un à la fois pour ne pas saturer le serveur. */
async function offlineDownloadAll(tracks) {
  for (const t of tracks) if (!offlineHas(t)) await offlineDownload(t);
}

/** Annonce au serveur les titres que la personne va sans doute lancer (suite de la file, haut de la page, titre survolé ou touché) :
    il cherche leur adresse d'avance, sans rien télécharger, et le son démarre aussitôt. */
const ahead = { asked: new Map(), waiting: [], timer: 0 };
const AHEAD_AGAIN_MS = 20 * 60 * 1000;
function listenAhead(tracks, delay = 300) {
  if (!token) return;
  const now = Date.now();
  const fresh = (tracks || []).filter((t) => t && t.source_id && !t.local_url && !["local", "upload"].includes(t.source) && !offlineHas(t)
    && !(now - (ahead.asked.get(trackKey(t)) || 0) < AHEAD_AGAIN_MS));
  if (!fresh.length) return;
  fresh.forEach((t) => ahead.asked.set(trackKey(t), now));
  if (ahead.asked.size > 300) ahead.asked.delete(ahead.asked.keys().next().value);
  // Le dernier annoncé est le plus pressé : il passe devant.
  ahead.waiting = [...fresh, ...ahead.waiting].slice(0, 5);
  clearTimeout(ahead.timer);
  ahead.timer = setTimeout(() => {
    const body = { tracks: ahead.waiting.map((t) => ({ source: t.source, source_id: t.source_id })) };
    ahead.waiting = [];
    api(`/stream/ahead?quality=${encodeURIComponent(state.settings?.quality || "best")}`, { method: "POST", body: JSON.stringify(body) }).catch(() => {});
  }, delay);
}

/** Le titre suivant, chargé en entier pendant l'écoute : il s'enchaîne sans réseau. Écran verrouillé ou app en arrière-plan,
    le téléphone endort la page dès que le son s'arrête, donc avant qu'un nouveau flux ait eu le temps d'arriver. */
const upcoming = { key: "", url: null, ctrl: null, played: null, failed: new Map() };
const READY_MAX_BYTES = 150 * 1024 * 1024;
const upcomingKey = (t) => [trackKey(t), state.settings?.quality || "best", exclVersion.get(t.source_id) || ""].join("|");

function dropUpcoming() {
  upcoming.ctrl?.abort();
  if (upcoming.url) URL.revokeObjectURL(upcoming.url);
  Object.assign(upcoming, { key: "", url: null, ctrl: null });
}

/** Le titre prêt à partir s'il s'agit bien de celui-ci. Son adresse reste valable tant qu'il est en lecture. */
function takeUpcoming(t) {
  const url = !npClip.sound(t) && upcoming.key === upcomingKey(t) ? upcoming.url : null;
  if (url) Object.assign(upcoming, { key: "", url: null, ctrl: null });
  if (upcoming.played) { const old = upcoming.played; setTimeout(() => URL.revokeObjectURL(old), 0); }
  upcoming.played = url;
  return url;
}
/** Ce que lit <audio> est un titre chargé d'avance (et non un téléchargement hors ligne). */
const playsUpcoming = () => !!upcoming.played && audio.src === upcoming.played;

/** En arrière-plan, Supabase ne renouvelle plus le jeton du compte : au bout d'une heure, les flux suivants seraient refusés. */
let tokenAt = Date.now();
async function keepToken() {
  tokenAt = Date.now();
  token = (await Sona.auth.accessToken().catch(() => null)) || token;
}

/** Appelé pendant la lecture : charge le suivant dès que le titre en cours a pris assez d'avance. */
async function loadUpcoming() {
  if (token && Date.now() - tokenAt > 60000) keepToken();
  const t = state.repeat || cast.screen || sleep.endOfTrack || partyGuest() ? null : state.queue[state.index + 1];
  if (!t || !t.source_id || t.local_url || t.source === "local" || npClip.sound(t) || navigator.connection?.saveData) return;
  const key = upcomingKey(t);
  if (upcoming.key === key || Date.now() - (upcoming.failed.get(key) || 0) < 60000) return;
  const { buffered, currentTime, duration } = audio;
  const end = buffered.length ? buffered.end(buffered.length - 1) : 0;
  if (currentTime < 4 || (currentTime < 30 && end < duration - 1 && end - currentTime < 25)) return;
  dropUpcoming();
  const ctrl = new AbortController();
  Object.assign(upcoming, { key, ctrl });
  try {
    let blob = null;
    if (offlineHas(t)) blob = await (await (await caches.open(OFFLINE_CACHE)).match(offlineKey(t)))?.blob();
    if (!blob) {
      // `live=false` : le fichier vérifié et complet, que le serveur prépare pendant ce temps.
      const res = await fetch(`${streamUrl(t)}&live=false`, { signal: ctrl.signal });
      const size = +res.headers.get("Content-Length") || 0;
      if (!res.ok || size > READY_MAX_BYTES) throw new Error("titre suivant pas prêt");
      blob = await res.blob();
      if (blob.size < 20000 || (size && blob.size !== size)) throw new Error("fichier audio incomplet");
    }
    if (upcoming.ctrl === ctrl) upcoming.url = URL.createObjectURL(blob);
  } catch {
    if (upcoming.ctrl !== ctrl) return;
    upcoming.failed.set(key, Date.now());
    if (upcoming.failed.size > 50) upcoming.failed.delete(upcoming.failed.keys().next().value);
    dropUpcoming();
  }
}

/** Le titre d'une ligne, ou le premier de la liste d'un bouton « Lecture ». */
function trackUnder(el) {
  const row = el?.closest?.("[data-list] [data-i]");
  if (row) return registry.get(row.closest("[data-list]").dataset.list)?.tracks[+row.dataset.i];
  const button = el?.closest?.("[data-play]");
  return button && registry.get(button.dataset.play)?.tracks[0];
}
{
  let hover = 0;
  document.addEventListener("pointerover", (e) => {
    if (e.pointerType !== "mouse") return;
    clearTimeout(hover);
    const t = trackUnder(e.target);
    if (t) hover = setTimeout(() => listenAhead([t], 0), 120);
  });
  document.addEventListener("pointerdown", (e) => { const t = trackUnder(e.target); if (t) listenAhead([t], 0); }, { passive: true });
}

/** Le titre en cours change : écoute, paroles et repères repartent de zéro. */
function setTrack(index) {
  state.index = index;
  Object.assign(state, { listened: 0, lastTick: 0, scrobbled: false, lyrics: null, lastLyric: -1, startedAt: new Date().toISOString() });
}

/** Titre changé sur l'écran où on diffuse : le même affichage qu'un titre lancé ici, sans le son. */
function trackChanged(index, position = 0) {
  setTrack(index);
  showTrack(index, position);
}

/** Tout ce qui montre ou annonce le titre en cours. */
function showTrack(index, position) {
  const t = state.queue[index];
  reportNowPlaying(t, position);
  setMediaMeta(t);
  document.title = `${t.title} · ${artistsText(t)}`;
  renderTopbar();
  renderNowPlaying();
  // Tiroir ouvert (PC) : son onglet reste le même et passe au nouveau titre.
  if (!state.npOpen && state.drawer) renderDrawer();
  refreshCurrentMarks();
  loadLyrics(t);
  loadFeats(t);
  loadMoments(t);
  singTrackChanged(t);
  // Dernier titre de la file : la suite est préparée pendant l'écoute.
  if (index >= state.queue.length - 2) extendQueue();
}

function playAt(index, { position = 0 } = {}) {
  const t = state.queue[index];
  if (!t) { audio.pause(); return; }
  if (castTakes()) { castPlayAt(index, { position }); return; }
  npClip.prepare(t);
  audioRetry.count = 0;
  audioRetry.pausedAt = 0;
  setTrack(index);
  // Suivre une session ou une station n'est pas un transfert : mes autres appareils continuent.
  state.connect.claim = !partyGuest();
  const seekTo = () => {
    if (position <= 1) return;
    const seek = () => { audio.currentTime = position; audio.removeEventListener("loadedmetadata", seek); };
    audio.addEventListener("loadedmetadata", seek);
  };
  const ready = takeUpcoming(t);
  if (ready) {
    audio.src = ready;
    seekTo();
  } else if (offlineHas(t) && !npClip.sound(t)) {
    // Titre téléchargé : lu depuis le stockage de l'appareil, sans réseau. Le
    // silence tient la place le temps de le relire (quelques millisecondes).
    audio.src = SILENCE;
    offlineUrl(t).then((url) => {
      if (state.index !== index || !sameTrack(state.queue[index], t)) { if (url) URL.revokeObjectURL(url); return; }
      audio.src = url || streamUrl(t);
      seekTo();
      audio.play().catch(() => {});
    });
  } else {
    audio.src = playUrl(t);
    seekTo();
  }
  remotePlay();
  showTrack(index, position);
  // Les suivants : un peu plus tard, le titre lancé garde la priorité.
  setTimeout(() => { if (state.index === index) listenAhead(state.queue.slice(index + 1, index + 4)); }, 4000);
  partyNotify();
}

/** « En train d'écouter » pour les amis et sur Last.fm. */
function reportNowPlaying(t, position = 0) {
  api("/plays/now", {
    method: "POST",
    body: JSON.stringify({
      title: t.title, artist: t.artist, album: t.album, duration_seconds: t.duration_seconds, source: t.source, source_id: t.source_id,
      cover_url: t.cover_url, artist_source_id: t.artist_source_id, album_source_id: t.album_source_id, position_seconds: position || 0,
    }),
  }).catch(() => {});
}

/** `auto` : fin naturelle (`true`, « répéter » s'applique) ou titre illisible (`"error"`, on passe vraiment). */
async function next(auto = false, here = false) {
  // Invité d'une écoute ensemble : c'est l'hôte qui enchaîne.
  if (partyGuest()) return auto ? undefined : partyIntercept("next");
  if (!auto && here !== true && remoteDevice()) return sendCommand(remoteDevice().id, "next");
  if (state.repeat && auto === true) {
    // Chaque nouvelle écoute en boucle compte (statistiques, Last.fm).
    Object.assign(state, { listened: 0, lastTick: 0, scrobbled: false, startedAt: new Date().toISOString() });
    audio.currentTime = 0; audio.play(); return;
  }
  if (state.index + 1 >= state.queue.length) await extendQueue();
  if (state.index + 1 < state.queue.length) playAt(state.index + 1);
  else if (auto) { audio.pause(); renderTopbar(); }
}

function prev(here = false) {
  if (partyIntercept("prev")) return;
  if (here !== true && remoteDevice()) return sendCommand(remoteDevice().id, "previous");
  if (audio.currentTime > 3 || state.index <= 0) audio.currentTime = 0;
  else playAt(state.index - 1);
}

/** Pause assez longue pour que la connexion au flux soit morte (le serveur a pu
    renouveler l'adresse du titre entre-temps). */
const STALE_PAUSE_MS = 3 * 60 * 1000;
const audioRetry = { count: 0, pausedAt: 0, failed: 0 };

/** Recharge le titre en cours au même endroit (nouvelle connexion au serveur). */
function reloadAudio(position, play) {
  const t = state.queue[state.index];
  if (!t || !audio.src || isSilence() || (audio.src.startsWith("blob:") && !playsUpcoming())) return false;
  audio.addEventListener("loadedmetadata", () => { if (position > 1) audio.currentTime = position; }, { once: true });
  audio.src = playUrl(t);
  if (play) audio.play().catch(() => {});
  return true;
}

/** Lecture après une pause : si elle a duré, on repart d'une connexion neuve
    plutôt que d'attendre l'erreur « titre introuvable » d'un flux périmé. */
function resumePlayback() {
  state.connect.claim = !partyGuest();
  const stale = !playsUpcoming() && audioRetry.pausedAt && Date.now() - audioRetry.pausedAt > STALE_PAUSE_MS && audio.currentTime > 1;
  if (stale && reloadAudio(audio.currentTime, true)) return;
  audio.play().catch(() => {});
}
audio.addEventListener("pause", () => { audioRetry.pausedAt = Date.now(); });
audio.addEventListener("playing", () => { audioRetry.count = 0; audioRetry.pausedAt = 0; audioRetry.failed = 0; });

function toggle() {
  if (partyIntercept("toggle")) return;
  const remote = remoteDevice();
  // « lecture » ou « pause » explicite (pas « bascule ») : plusieurs appuis
  // rapprochés ne s'annulent pas.
  if (remote) return sendCommand(remote.id, deviceNow(remote).paused ? "play" : "pause");
  if (!audio.src) return state.connect.session ? resumeHere() : null;
  if (audio.paused) resumePlayback(); else audio.pause();
}

async function toggleLike(t, button) {
  const key = `${t.source}:${t.source_id}`;
  const liked = state.liked.has(key);
  try {
    if (liked) {
      await api(`/library/track/${encodeURIComponent(t.source)}/${encodeURIComponent(t.source_id)}`, { method: "DELETE" });
      state.liked.delete(key);
      toast("Retiré de tes favoris");
    } else {
      await api("/library/track", { method: "POST", body: JSON.stringify({ source: t.source, source_id: t.source_id }) });
      state.liked.add(key);
      toast("Ajouté à tes favoris");
    }
  } catch (e) { toast(e.message); return; }
  if (button) { button.classList.toggle("liked", !liked); button.innerHTML = !liked ? icons.heartFill : icons.heart; }
  if (sameTrack(t, state.queue[state.index])) { renderTopbar(); renderNowPlaying(); startConnect.now?.(); }
}

function refreshCurrentMarks() {
  const current = state.queue[state.index];
  $$("[data-list]").forEach((listEl) => {
    const data = registry.get(listEl.dataset.list);
    if (!data) return;
    $$("[data-i]", listEl).forEach((row) => {
      const on = sameTrack(data.tracks[+row.dataset.i], current);
      row.classList.toggle("current", on);
      const n = $(".n", row);
      if (n) n.innerHTML = on ? bars() + icons.play : `<span>${+row.dataset.i + 1}</span>${icons.play}`;
    });
  });
}

/** Aléatoire : la suite de la file est mélangée, puis remise dans l'ordre si on le coupe. */
function setShuffle(on) {
  state.shuffle = on;
  if (party.state || station.state) return; // la file vient de la session
  const rest = state.queue.slice(state.index + 1);
  if (on) state.unshuffled = [...state.queue];
  const before = state.unshuffled || [];
  const ordered = on ? shuffled(rest) : [...before.filter((t) => rest.includes(t)), ...rest.filter((t) => !before.includes(t))];
  state.queue = [...state.queue.slice(0, state.index + 1), ...ordered];
  if (state.drawer) renderDrawer();
}

/** Aléatoire / répéter : sur l'appareil piloté quand le lecteur sert de télécommande. */
function toggleOption(option) {
  const remote = remoteDevice();
  if (remote) return sendCommand(remote.id, option);
  if (option === "shuffle") setShuffle(!state.shuffle);
  else state[option] = !state[option];
  renderTopbar();
  startConnect.now?.();
}

// ── Lecteur du haut ───────────────────────────────────────────────────────

function renderTopbar() {
  const bar = $("#topbar");
  if (!bar) return;
  const remote = remoteDevice();
  const rnow = deviceNow(remote);
  const t = remote ? rnow.track : state.queue[state.index];
  syncGta(t);
  const liked = t && state.liked.has(`${t.source}:${t.source_id}`);
  const playingIcon = remote ? (rnow.paused ? icons.play : icons.pause) : audio.paused ? icons.play : icons.pause;
  const volumeShown = remote ? (state.connect.pendingVolume ?? remote.volume ?? 1) : vol.level;
  bar.innerHTML = `
    <div class="transport">
      <button class="tbtn small ${(remote ? remote.shuffle : state.shuffle) ? "on" : ""}" data-act="shuffle" title="Aléatoire">${icons.shuffle}</button>
      <button class="tbtn" data-act="prev" title="Précédent">${icons.prev}</button>
      <button class="tbtn big" data-act="toggle" title="Lecture/Pause (espace)">${playingIcon}</button>
      <button class="tbtn" data-act="next" title="Suivant">${icons.next}</button>
      <button class="tbtn small ${(remote ? remote.repeat && remote.repeat !== "off" : state.repeat) ? "on" : ""}" data-act="repeat" title="Répéter le titre">${icons.repeat}</button>
    </div>
    ${grip()}
    ${t ? `<div class="lcd ${remote ? "remote" : ""}"><img class="art" data-act="${remote ? "devices" : "open"}" ${art(t, desktop ? 600 : 120)} alt="">
      <div class="meta" data-act="${remote ? "devices" : "open"}"><div class="t">${esc(t.title)}</div>
        <div class="a">${remote ? `<span class="on-device">${kindIcon(remote.kind)} Sur ${esc(remote.name)}</span>` : `${artistHtml(t)}${t.album ? ` — ${albumHtml(t)}` : ""}`}</div></div>
      <div class="progress" data-act="seek"><div class="fill" id="lcd-fill"></div></div>
      <span class="tm cur" id="lcd-cur">0:00</span><span class="tm rem" id="lcd-rem">-0:00</span></div>`
      : `<div class="lcd idle"><span>${icons.note}Rien à l'écoute</span></div>`}
    ${grip()}
    <div class="right-tools">
      ${desktop ? `<button class="tbtn small opt-1 ${desk.mini ? "on" : ""}" data-act="mini" title="Mini-lecteur">${icons.miniPlayer}</button>
      <button class="tbtn small" data-act="shape" title="Forme du lecteur">${icons.barShape}</button>` : ""}
      <button class="tbtn small ${remote || otherDevices().length ? "on" : ""}" data-act="devices" title="Relais : tes appareils">${icons.devices}</button>
      ${t ? `<button class="tbtn small ${liked ? "on" : ""}" data-act="like" title="Bibliothèque">${liked ? icons.heartFill : icons.heart}</button>` : ""}
      <button class="tbtn small opt-2 ${panelTab() === "lyrics" ? "on" : ""}" data-act="lyrics" title="Paroles">${icons.quote}</button>
      <button class="tbtn small opt-2 ${panelTab() === "queue" ? "on" : ""}" data-act="queue" title="À suivre">${icons.queue}</button>
      <button class="tbtn small more-tools" data-act="tools" title="Plus">${icons.more}</button>
      <div class="volume" title="${remote ? `Volume de ${esc(remote.name)}` : `Volume : ${volLabel(volumeShown)} — molette pour régler finement`}"><button class="vol-icon" data-act="volume" title="Volume et préréglages">${volIcon(volumeShown)}</button><input type="range" class="slider" id="vol" min="0" max="1" step="0.005" value="${volumeShown}" style="--p:${volumeShown * 100}%" aria-label="Volume">${remote ? "" : `<span class="vol-pct" id="vol-pct">${volLabel(volumeShown)}</span>`}</div>
    </div>`;
  // La pochette en cours, très floue, teinte la barre (voir `.topbar::before`).
  bar.style.setProperty("--bar-cover", t?.cover_url ? `url("${big(t.cover_url, 120)}")` : "none");
  if (desktop) barMix(bar, t?.cover_url);
  bar.onclick = (e) => {
    const act = e.target.closest("[data-act]")?.dataset.act;
    if (!act) return;
    if (act === "devices") return toggleDevices();
    if (act === "volume") return remoteDevice() ? null : volumeSheet();
    if (act === "tools") return toolsSheet();
    if (act === "shape") return barShapeSheet();
    if (act === "mini") return desktop?.set("mini", !desk.mini);
    if (act === "toggle") toggle();
    if (act === "prev") prev();
    if (act === "next") next();
    if (act === "shuffle" || act === "repeat") toggleOption(act);
    if (act === "like" && t) toggleLike(t);
    if (act === "open") openNowPlaying(state.npTab);
    if (act === "lyrics" && remoteDevice()) { devFollow.tab = "lyrics"; return go("#/devices"); }
    if (act === "queue" && remoteDevice()) return go("#/devices");
    if (act === "lyrics") return drawerMode() ? toggleDrawer("lyrics") : openNowPlaying("lyrics", true);
    if (act === "queue") return drawerMode() ? toggleDrawer("queue") : openNowPlaying("queue", true);
    if (act === "seek" && remote && t?.duration_seconds) {
      const rect = e.target.closest(".progress").getBoundingClientRect();
      sendCommand(remote.id, "seek", { position: ((e.clientX - rect.left) / rect.width) * t.duration_seconds });
    } else if (act === "seek" && audio.duration) {
      const rect = e.target.closest(".progress").getBoundingClientRect();
      audio.currentTime = ((e.clientX - rect.left) / rect.width) * audio.duration;
    }
  };
  const volInput = $("#vol");
  if (volInput) {
    volInput.oninput = () => {
      volInput.style.setProperty("--p", `${volInput.value * 100}%`);
      if (remoteDevice()) { state.connect.pendingVolume = +volInput.value; return; }
      setVolume(+volInput.value);
    };
    // Volume de l'appareil distant (iPhone) : envoyé au relâchement.
    volInput.onchange = () => {
      const target = remoteDevice();
      if (!target) return;
      sendCommand(target.id, "volume", { volume: +volInput.value });
      setTimeout(() => { state.connect.pendingVolume = null; }, 6000);
    };
    if (!remoteDevice()) bindVolumeWheel(volInput.closest(".volume"));
  }
  renderMini();
  updateProgress();
  desktopReport();
}

/** Mini-lecteur du téléphone, posé au-dessus des onglets (comme dans l'app). */
/** Mini-lecteur du téléphone : glisser vers la gauche / la droite change de titre,
 * vers le haut ouvre le lecteur (comme un tiroir). Rien pour un appareil distant. */
function bindMiniGestures(mp) {
  if (mp._gestures) return;
  mp._gestures = true;
  let g = null;
  const inner = () => mp.firstElementChild;
  mp.addEventListener("touchstart", (e) => {
    if (remoteDevice() || e.target.closest("[data-mp=toggle], [data-mp=next]")) { g = null; return; }
    const t = e.touches[0];
    g = { x: t.clientX, y: t.clientY, axis: null, dx: 0 };
  }, { passive: true });
  mp.addEventListener("touchmove", (e) => {
    if (!g) return;
    const t = e.touches[0];
    const dx = t.clientX - g.x, dy = t.clientY - g.y;
    if (!g.axis && Math.hypot(dx, dy) > 8) g.axis = Math.abs(dx) > Math.abs(dy) ? "x" : "y";
    if (g.axis === "x" && inner()) {
      g.dx = dx;
      inner().style.transition = "none";
      inner().style.transform = `translateX(${dx * 0.55}px)`;
      inner().style.opacity = String(1 - Math.min(0.5, Math.abs(dx) / 320));
    }
  }, { passive: true });
  const finish = (e) => {
    if (!g) return;
    const t = e.changedTouches?.[0];
    const dy = t ? t.clientY - g.y : 0;
    const { axis, dx } = g;
    g = null;
    if (inner()) { inner().style.transition = ""; inner().style.transform = ""; inner().style.opacity = ""; }
    if (axis === "x" && Math.abs(dx) > 70) { mp._swiped = Date.now(); haptic(); dx < 0 ? next() : prev(); }
    else if (axis === "y" && dy < -36) { mp._swiped = Date.now(); haptic(); openNowPlaying("art"); }
  };
  mp.addEventListener("touchend", finish, { passive: true });
  mp.addEventListener("touchcancel", () => { g = null; if (inner()) { inner().style.transition = ""; inner().style.transform = ""; inner().style.opacity = ""; } }, { passive: true });
}

function renderMini() {
  const mp = $("#mp");
  if (!mp) return;
  const remote = remoteDevice();
  const rnow = deviceNow(remote);
  const t = remote ? rnow.track : state.queue[state.index];
  document.body.classList.toggle("has-mini", !!t);
  syncGta(t);
  if (!t) { mp.innerHTML = ""; return; }
  const paused = remote ? rnow.paused : audio.paused;
  mp.innerHTML = `<div class="mp-inner" data-mp="open" style="--mp-cover:url('${esc(big(t.cover_url, 120))}')">
    <img ${art(t, 120)} alt="">
    <div class="mp-meta"><div class="t">${esc(t.title)}</div>
      <div class="a">${remote ? `<span class="on-device">${kindIcon(remote.kind)} Sur ${esc(remote.name)}</span>` : station.state?.track ? `${icons.radio} En direct · ${esc(station.state.name)}` : party.state ? `${icons.headphones} ${party.state.is_host ? "Ta session" : `Avec ${esc(party.state.host_name || "l'hôte")}`} · ${artistHtml(t)}` : artistHtml(t)}</div></div>
    <button class="mp-btn" data-mp="toggle" aria-label="Lecture/Pause">${paused ? icons.play : icons.pause}</button>
    <button class="mp-btn" data-mp="next" aria-label="Suivant">${icons.next}</button>
    <div class="mp-progress"><div class="fill" id="mp-fill"></div></div></div>`;
  bindMiniGestures(mp);
  mp.onclick = (e) => {
    if (Date.now() - (mp._swiped || 0) < 450) return; // un glissé n'est pas un appui
    const act = e.target.closest("[data-mp]")?.dataset.mp;
    if (act === "toggle") { e.stopPropagation(); haptic(); toggle(); }
    else if (act === "next") { e.stopPropagation(); haptic(); next(); }
    else if (act === "open") remote ? (chosenDevice() ? go("#/devices") : toggleDevices()) : openNowPlaying("art");
  };
}

function updateProgress() {
  const remote = remoteDevice();
  updateDevicesProgress();
  if (remote) {
    const rnow = deviceNow(remote);
    const dur = rnow.track?.duration_seconds || 0;
    const pctRemote = dur ? `${Math.min(100, (rnow.position / dur) * 100)}%` : "0%";
    const fill = $("#lcd-fill");
    if (fill) fill.style.width = pctRemote;
    const mini = $("#mp-fill");
    if (mini) mini.style.width = pctRemote;
    const rc = $("#lcd-cur"), rr = $("#lcd-rem");
    if (rc) rc.textContent = fmt(rnow.position || 0);
    if (rr) rr.textContent = `-${fmt(Math.max(0, dur - (rnow.position || 0)))}`;
    return;
  }
  const t = state.queue[state.index];
  const dur = audio.duration && isFinite(audio.duration) ? audio.duration : t?.duration_seconds || 0;
  const pct = dur ? Math.min(100, (audio.currentTime / dur) * 100) : 0;
  const fill = $("#lcd-fill");
  if (fill) fill.style.width = `${pct}%`;
  const mini = $("#mp-fill");
  if (mini) mini.style.width = `${pct}%`;
  const seek = $("#np-seek");
  if (seek && !seek._dragging) { seek.value = pct * 10; seek.style.setProperty("--p", `${pct}%`); }
  const cur = $("#np-cur"), rem = $("#np-rem");
  if (cur) cur.textContent = fmt(audio.currentTime);
  if (rem) rem.textContent = `-${fmt(Math.max(0, dur - audio.currentTime))}`;
  const lc = $("#lcd-cur"), lr = $("#lcd-rem");
  if (lc) lc.textContent = fmt(audio.currentTime);
  if (lr) lr.textContent = `-${fmt(Math.max(0, dur - audio.currentTime))}`;
}

// ── Lecteur plein écran ───────────────────────────────────────────────────
// Ordinateur : pochette à gauche, paroles ou file à droite. Téléphone : comme
// l'app — la pochette en grand, que les paroles ou la file remplacent, et on
// le ferme en le faisant glisser vers le bas.

// ── Tiroir « Paroles / À suivre » (PC, comme Cider) ────────────────────
// Sur ordinateur, paroles et file s'ouvrent dans un tiroir à droite de la
// page (on continue de naviguer) ; le lecteur plein écran reste à un clic
// sur la pochette du haut.

const drawerMode = () => !!desktop && !isMobile();

/** Où s'affichent paroles et file : le lecteur plein écran, sinon le tiroir. */
const panelBox = () => (state.npOpen ? $("#np-right") : state.drawer ? $("#drawer-body") : null);
// Devant un clip (npTab « clip »), les crédits ou la file s'ouvrent à côté de l'image sans le quitter (state.clipSide).
const panelTab = () => (state.npOpen ? (state.npTab === "clip" && !isMobile() && state.clipSide) || state.npTab : state.drawer || null);
/** Les paroles sont à l'écran : dans leur onglet, ou par-dessus le clip (ordinateur, voir npSubs.panel). */
const lyricsShown = () => panelTab() === "lyrics" || (state.npOpen && state.npTab === "clip" && npSubs.panel());

function toggleDrawer(tab) {
  state.drawer = !tab || state.drawer === tab ? null : tab;
  store.set("sona.drawer", state.drawer);
  renderDrawer();
  renderTopbar();
}

function renderDrawer() {
  const el = $("#drawer");
  document.documentElement.classList.toggle("drawer-open", !!state.drawer && !!el);
  if (!el) return;
  if (!state.drawer) return;
  $$("[data-dtab]", el).forEach((b) => b.classList.toggle("on", b.dataset.dtab === state.drawer));
  slideTabs($(".drawer-tabs", el), $("#drawer-body"));
  state.lastLyric = -1;
  if (!state.queue[state.index]) $("#drawer-body").innerHTML = `<p class="drawer-empty">Rien en lecture.</p>`;
  else if (state.drawer === "queue") renderQueue();
  else if (state.drawer === "credits") renderCredits();
  else { renderLyrics(); syncLyrics(true); }
}

function bindDrawer() {
  const el = $("#drawer");
  if (!el) return;
  el.onclick = (e) => {
    const tab = e.target.closest("[data-dtab]")?.dataset.dtab;
    if (tab) { state.drawer = tab; store.set("sona.drawer", tab); renderDrawer(); renderTopbar(); }
    if (e.target.closest("[data-dclose]")) toggleDrawer(null);
    if (e.target.closest("[data-dfull]")) { const tab2 = state.drawer; toggleDrawer(null); openNowPlaying(tab2 || "lyrics"); }
  };
  state.drawer = store.get("sona.drawer") || null;
  renderDrawer();
}

function openNowPlaying(tab, toggleIfSame) {
  if (!state.queue[state.index]) return;
  if (cast.screen) return go("#/devices"); // la télécommande de l'écran, avec les paroles et la file
  if (tab === "art" && !isMobile()) tab = state.npTab === "art" ? "lyrics" : state.npTab;
  if (toggleIfSame && state.npOpen && state.npTab === tab) return closeNowPlaying();
  state.npTab = tab || state.npTab;
  state.npOpen = true;
  renderNowPlaying();
  $("#np").classList.add("open");
  document.body.classList.add("np-open");
  renderTopbar();
  livingBg.sync();
}

function closeNowPlaying() {
  state.npOpen = false;
  npCinema.off();
  npClip.closed();
  npSubs.sync();
  if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
  const np = $("#np");
  if (np) { np.classList.remove("open"); np.style.transform = ""; }
  document.body.classList.remove("np-open");
  Dessins.wake();
  renderTopbar();
  if (state.drawer) renderDrawer();
}

// ── Fond vivant du lecteur plein écran ───────────────────────────────────
// Un dégradé maillé dessiné en WebGL aux couleurs de la pochette (grille
// 4 × 4 : la composition est gardée — le ciel en haut, le sujet au centre),
// qui ondule lentement et bat avec les basses quand le son passe par
// l'analyseur (réglage « Fond qui bat au son », ou égaliseur, visualiseur…).
// Sobre : 60 images/s au plus, dessiné au tiers de la résolution (c'est flou
// de toute façon), arrêté lecteur fermé, en pause ou onglet caché, et
// immobile avec « Réduire les animations ». Sans WebGL, ou si la pochette ne
// se lit pas (CORS), la pochette floue d'avant reste en place.
const livingBg = (() => {
  const reduce = matchMedia("(prefers-reduced-motion: reduce)");
  const bins = new Uint8Array(256);
  let main = null, canvas = null, palette = null, mini = null;
  let raf = 0, lastFrame = 0, fadeStart = 0, key = "", energy = 0;
  let shown = "", kickUntil = 0, drawn = 0, time = 0, flow = 0;

  const VERT = "attribute vec2 p; varying vec2 uv; void main() { uv = p * .5 + .5; gl_Position = vec4(p, 0., 1.); }";
  // Tout ce que partagent les fonds : la palette de la pochette (grille 4 × 4 de
  // couleurs, deux textures en fondu d'un titre à l'autre), le temps, l'énergie des
  // basses, la taille de l'image, et quelques fonctions de bruit.
  const PRELUDE = `
    #ifdef GL_FRAGMENT_PRECISION_HIGH
    precision highp float;
    #else
    precision mediump float;
    #endif
    varying vec2 uv;
    uniform sampler2D a, b;
    uniform float t, flow, energy, mixv;
    uniform vec2 res;
    // Grille 4 × 4 lissée : interpolation douce entre cases (le filtrage
    // linéaire de la texture fait le reste).
    vec3 grid(sampler2D s, vec2 p) {
      vec2 g = clamp(p, 0., 1.) * 3.;
      vec2 i = floor(min(g, vec2(2.999)));
      vec2 f = g - i;
      f = f * f * (3. - 2. * f);
      return texture2D(s, (i + f + .5) / 4.).rgb;
    }
    // Couleur de la pochette à un endroit de la grille (en haut : y = 0).
    vec3 pal(vec2 p) { return mix(grid(b, p), grid(a, p), mixv); }
    // Sans sinus : après quelques minutes, l'ancien hasard perdait sa précision et dessinait des blocs.
    float hash(vec2 p) { vec3 q = fract(vec3(mod(p, 289.).xyx) * .1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
    float noise(vec2 p) {
      vec2 i = floor(p), f = fract(p);
      f = f * f * (3. - 2. * f);
      return mix(mix(hash(i), hash(i + vec2(1., 0.)), f.x), mix(hash(i + vec2(0., 1.)), hash(i + vec2(1., 1.)), f.x), f.y);
    }
    float fbm(vec2 p) {
      float v = 0., amp = .5;
      for (int i = 0; i < 4; i++) { v += amp * noise(p); p = p * 2.03 + 11.7; amp *= .5; }
      return v;
    }
    // Vignette douce et grain imperceptible (pas de bandes dans les dégradés sombres).
    vec4 finish(vec3 c) {
      float v = smoothstep(1.25, .35, length((uv - .5) * vec2(1.1, 1.)));
      c *= .55 + .45 * v;
      float n = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453);
      return vec4(c + (n - .5) / 128., 1.);
    }`;

  // Les fonds au choix (menu « Style immersif »). `div` : on dessine à 1/div de la
  // résolution de l'écran — les fonds flous n'ont pas besoin de plus, les étoiles si.
  const SHADERS = {
    // Maillage : le dégradé aux couleurs de la pochette, qui ondule (le fond historique).
    mesh: { div: 3, src: `
      void main() {
        vec2 p = uv;
        float k = .07 + .05 * energy;
        p += k * vec2(sin(p.y * 3.1 + t * .23) + .5 * sin(p.x * 5.3 - t * .17),
                      cos(p.x * 2.7 - t * .19) + .5 * cos(p.y * 4.1 + t * .29));
        p.y = 1. - p.y;
        gl_FragColor = finish(pal(p) * (.94 + .16 * energy));
      }` },
    // Aurore : des rideaux de lumière qui ondulent, striés à la verticale, qui s'embrasent sur les basses.
    aurora: { div: 2, src: `
      void main() {
        vec2 p = uv;
        float asp = res.x / res.y;
        vec3 c = pal(vec2(.5, .95)) * (.30 - .18 * p.y);
        for (int i = 0; i < 4; i++) {
          float fi = float(i);
          float x = p.x * asp;
          float wave = sin(x * (1.5 + fi * .7) + t * (.17 + fi * .05) + fi * 2.1) * .10
                     + sin(x * (3.3 + fi) - t * .11) * .04;
          float d = p.y - (.64 - fi * .11 + wave + energy * .04);
          float curtain = exp(-d * d * (38. + fi * 16.));
          float rays = .6 + .4 * noise(vec2(x * 16. + fi * 7., t * .14));
          vec3 col = pal(vec2(fract(.12 + fi * .24 + t * .004), .22 + fi * .12));
          c += col * curtain * rays * (.6 + .6 * energy);
        }
        gl_FragColor = finish(c);
      }` },
    // Liquide : un bruit déformé sur lui-même, comme de l'encre dans l'eau. Quatre couleurs prises aux
    // quatre coins de la pochette : sans elles, tout vire à la teinte dominante.
    liquid: { div: 3, src: `
      void main() {
        float asp = res.x / res.y;
        vec2 q = vec2(uv.x * asp, uv.y) * 1.35;
        float tt = flow * .045;
        vec2 w = vec2(fbm(q + vec2(0., tt)), fbm(q + vec2(5.2, 1.3) - tt));
        vec2 r = vec2(fbm(q + 2.6 * w + vec2(1.7, 9.2) + tt * 1.4), fbm(q + 2.6 * w + vec2(8.3, 2.8) - tt));
        float f = fbm(q + 2.8 * r);
        vec3 c = mix(pal(vec2(.1, .1)), pal(vec2(.9, .2)), smoothstep(.3, .66, f));
        c = mix(c, pal(vec2(.15, .9)), smoothstep(.4, .72, w.x));
        c = mix(c, pal(vec2(.85, .85)), smoothstep(.46, .76, r.y));
        // Les plis : de l'ombre dans les creux, un fil de lumière sur les crêtes.
        c *= .42 + 1.15 * smoothstep(.22, .8, f);
        c += pow(1. - abs(sin((f + r.x) * 8.)), 7.) * .09 * (1. + energy);
        gl_FragColor = finish(c * (1.08 + .18 * energy));
      }` },
    // Orbes : de grosses bulles de lumière qui dérivent et se recouvrent ; elles gonflent sur les basses.
    orbs: { div: 2, src: `
      void main() {
        float asp = res.x / res.y;
        vec2 q = (uv - .5) * vec2(asp, 1.);
        vec3 c = pal(vec2(.5, .95)) * .2;
        for (int i = 0; i < 7; i++) {
          float fi = float(i);
          vec2 o = vec2(sin(t * (.09 + fi * .021) + fi * 1.9) * .40 * asp, cos(t * (.07 + fi * .026) + fi * 2.7) * .34);
          float rad = .17 + .07 * hash(vec2(fi, 3.)) + .05 * energy + .015 * sin(t * .4 + fi);
          float d = length(q - o) / rad;
          vec3 col = pal(vec2(fract(fi * .31 + .08), fract(fi * .57 + .1)));
          // Cœur plein, bord fondu, halo, et un reflet en haut à gauche.
          c = mix(c, col * 1.3, smoothstep(1.3, .45, d) * .78);
          c += col * exp(-d * d * .9) * .13;
          c += vec3(smoothstep(.6, 0., length(q - o - rad * vec2(-.33, .33)) / rad) * .09);
        }
        gl_FragColor = finish(c);
      }` },
    // Ondes : des cercles qui partent du centre et d'une seconde source qui se promène ; les basses les poussent.
    ripples: { div: 2, src: `
      void main() {
        float asp = res.x / res.y;
        vec2 q = (uv - .5) * vec2(asp, 1.);
        float d = length(q);
        vec2 s2 = vec2(.42 * sin(t * .2) * asp, .22 * cos(t * .17));
        float d2 = length(q - s2);
        float h = sin(d * 20. - flow * 1.7) * exp(-d * 1.7) + .5 * sin(d2 * 27. - flow * 1.2) * exp(-d2 * 2.6);
        // Les creux restent colorés : ils tombaient au noir et trouaient le milieu de l'écran.
        vec3 base = pal(vec2(uv.x, 1. - uv.y) + .05 * h);
        vec3 c = base * (.82 + .34 * h) + pal(vec2(.2, .15)) * pow(max(h, 0.), 3.) * (.45 + .5 * energy);
        gl_FragColor = finish(c);
      }` },
    // Étoiles : trois plans de poussière qui défilent et scintillent devant une nébuleuse, plus vite sur les basses.
    stars: { div: 1, src: `
      void main() {
        float asp = res.x / res.y;
        vec2 p = vec2(uv.x * asp, uv.y);
        vec3 c = pal(vec2(.5, .9 - .5 * uv.y)) * .2;
        float neb = fbm(p * 1.7 + vec2(t * .012, 0.));
        c += pal(vec2(neb, uv.y)) * smoothstep(.4, .82, neb) * .42;
        for (int l = 0; l < 3; l++) {
          float fl = float(l);
          float s = 9. + fl * 11.;
          vec2 g = p * s + vec2(flow * (.12 + .11 * fl), fl * 7.3);
          vec2 cell = floor(g);
          vec2 f = fract(g) - .5;
          float h = hash(cell + fl * 17.);
          vec2 off = (vec2(hash(cell + 3.1), hash(cell + 7.7)) - .5) * .6;
          float dd = length(f - off);
          float lit = step(.68, h) * (.6 + .4 * sin(t * (1. + h * 3.) + h * 40.));
          float glow = smoothstep(.075 - .012 * fl, 0., dd) + exp(-dd * (12. + 3. * fl)) * (.5 - .12 * fl);
          c += glow * lit * mix(vec3(1.), pal(vec2(h, .4 + h * .3)), .55) * (1. + .8 * energy);
        }
        gl_FragColor = finish(c);
      }` },
  };
  const npShaderKey = () => (typeof npShader === "function" ? npShader() : "mesh");

  /** Un moteur de dessin sur un canevas : le lecteur en a un, les aperçus du menu un autre. */
  function engine(target) {
    const gl = target.getContext("webgl", { alpha: false, antialias: false, depth: false, powerPreference: "low-power" });
    if (!gl) return null;
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    const texture = () => {
      const tex = gl.createTexture();
      gl.bindTexture(gl.TEXTURE_2D, tex);
      for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
      return tex;
    };
    let texA = texture(), texB = texture();
    const upload = (tex, rgb) => {
      gl.bindTexture(gl.TEXTURE_2D, tex);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB, 4, 4, 0, gl.RGB, gl.UNSIGNED_BYTE, rgb);
    };
    const compile = (name) => {
      const shader = (type, src) => { const s = gl.createShader(type); gl.shaderSource(s, src); gl.compileShader(s); return s; };
      const prog = gl.createProgram();
      gl.bindAttribLocation(prog, 0, "p");
      gl.attachShader(prog, shader(gl.VERTEX_SHADER, VERT));
      gl.attachShader(prog, shader(gl.FRAGMENT_SHADER, PRELUDE + SHADERS[name].src));
      gl.linkProgram(prog);
      if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) return null;
      const loc = {};
      for (const u of ["a", "b", "t", "flow", "energy", "mixv", "res"]) loc[u] = gl.getUniformLocation(prog, u);
      return { prog, loc };
    };
    const programs = {};
    /** Compilé au premier usage ; un fond que la carte graphique refuse retombe sur le maillage. */
    const program = (name) => {
      if (!SHADERS[name]) name = "mesh";
      programs[name] ||= compile(name) || { failed: true };
      if (!programs[name].failed) return programs[name];
      return name === "mesh" ? null : program("mesh");
    };
    return {
      /** Nouvelle pochette : l'ancienne palette reste pour le fondu (sauf au premier affichage). */
      colors(rgb, first) {
        [texA, texB] = [texB, texA];
        upload(texA, rgb);
        if (first) upload(texB, rgb);
      },
      draw(name, w, h, { t, flow, energy = 0, mixv = 1 }) {
        const entry = program(name);
        if (!entry) return false;
        if (target.width !== w || target.height !== h) { target.width = w; target.height = h; }
        gl.viewport(0, 0, w, h);
        gl.useProgram(entry.prog);
        const { loc } = entry;
        gl.uniform1i(loc.a, 0);
        gl.uniform1i(loc.b, 1);
        gl.uniform1f(loc.t, t);
        gl.uniform1f(loc.flow, flow);
        gl.uniform1f(loc.energy, energy);
        gl.uniform1f(loc.mixv, mixv);
        gl.uniform2f(loc.res, w, h);
        gl.activeTexture(gl.TEXTURE0);
        gl.bindTexture(gl.TEXTURE_2D, texA);
        gl.activeTexture(gl.TEXTURE1);
        gl.bindTexture(gl.TEXTURE_2D, texB);
        gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
        return true;
      },
    };
  }

  function init() {
    canvas = document.createElement("canvas");
    canvas.className = "np-gl";
    canvas.setAttribute("aria-hidden", "true");
    main = engine(canvas);
    if (!main) return false;
    canvas.addEventListener("webglcontextlost", (e) => {
      e.preventDefault(); stop(); canvas.remove(); main = null; canvas = null; key = ""; palette = null;
    });
    return true;
  }

  /** Teinte de la pochette (`--np-tint`, « r, g, b ») : sa couleur la plus vive,
   * éclaircie pour briller sur fond sombre (halo, spectre, lueur des paroles). */
  function setTint(colors) {
    const np = $("#np");
    if (!np) return;
    if (!colors) { np.style.removeProperty("--np-tint"); return; }
    let best = -1, rgbBest = [255, 255, 255];
    for (let i = 0; i < 16; i++) {
      const [r, g, b] = [colors[i * 3], colors[i * 3 + 1], colors[i * 3 + 2]];
      const mx = Math.max(r, g, b), mn = Math.min(r, g, b);
      const score = mx ? ((mx - mn) / mx) * mx : 0;
      if (score > best) { best = score; rgbBest = [r, g, b]; }
    }
    const peak = Math.max(...rgbBest, 1), k = 235 / peak;
    np.style.setProperty("--np-tint", rgbBest.map((c) => Math.min(255, Math.round(c * k))).join(", "));
  }
  /** 16 couleurs de la pochette (4 × 4, ligne du haut d'abord), ravivées et
   * assombries juste ce qu'il faut pour le texte blanc ; null si illisible. */
  function extract(url) {
    return new Promise((resolve) => {
      const img = new Image();
      img.crossOrigin = "anonymous";
      img.onload = () => {
        try {
          const c = document.createElement("canvas");
          c.width = c.height = 32;
          const g = c.getContext("2d", { willReadFrequently: true });
          g.drawImage(img, 0, 0, 32, 32);
          resolve(paletteOf(g));
        } catch { resolve(null); } // pochette sans CORS : image illisible
      };
      img.onerror = () => resolve(null);
      img.src = url;
    });
  }
  function hsv(r, g, b) {
    r /= 255; g /= 255; b /= 255;
    const max = Math.max(r, g, b), d = max - Math.min(r, g, b);
    const h = d === 0 ? 0 : max === r ? ((g - b) / d + 6) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
    return [h / 6, max ? d / max : 0, max];
  }
  function rgb(h, s, v) {
    const f = (n) => { const k = (n + h * 6) % 6; return Math.round(255 * (v - v * s * Math.max(0, Math.min(k, 4 - k, 1)))); };
    return [f(5), f(3), f(1)];
  }

  /** La grille 4 × 4 des couleurs d'une image de 32 × 32 : ravivées, ni trop sombres (`floor`) ni assez claires pour
      gêner le texte blanc. */
  function paletteOf(g, floor = 0.14, boost = 1.2) {
    const px = g.getImageData(0, 0, 32, 32).data;
    const cells = [];
    for (let row = 0; row < 4; row++) for (let col = 0; col < 4; col++) {
      let r = 0, gr = 0, b = 0;
      for (let y = row * 8; y < row * 8 + 8; y++) for (let x = col * 8; x < col * 8 + 8; x++) {
        const i = (y * 32 + x) * 4;
        r += px[i]; gr += px[i + 1]; b += px[i + 2];
      }
      cells.push(hsv(r / 64, gr / 64, b / 64));
    }
    const vivid = cells.reduce((m, c) => (c[1] * c[2] > m[1] * m[2] ? c : m));
    const out = new Uint8Array(48);
    cells.forEach(([h, s, v], i) => {
      // Case grise : teintée par la couleur vive de l'image.
      if (s < 0.25 && vivid[1] > 0.35) { h = vivid[0]; s = Math.max(s, vivid[1] * 0.45); }
      out.set(rgb(h, Math.min(1, s * boost), Math.min(0.66, Math.max(floor, v))), i * 3);
    });
    return out;
  }

  // Clip en carte : le fond prend les couleurs de l'image en direct, en glissant de l'une à l'autre.
  let filmed = null, scratch = null, filmedAt = 0;
  function follow(video, now) {
    if (now - filmedAt < 90 || video.readyState < 2) return;
    filmedAt = now;
    scratch ??= Object.assign(document.createElement("canvas"), { width: 32, height: 32 }).getContext("2d", { willReadFrequently: true });
    let next;
    try { scratch.drawImage(video, 0, 0, 32, 32); next = paletteOf(scratch, 0.3, 1.5); } catch { return; }   // image sans CORS
    // Les quatre couleurs les plus vives de l'image, une par quart : le fond n'est pas un reflet de ses zones noires.
    const chroma = (i) => Math.max(next[i * 3], next[i * 3 + 1], next[i * 3 + 2]) * 1.3 - Math.min(next[i * 3], next[i * 3 + 1], next[i * 3 + 2]);
    const best = [...Array(16).keys()].sort((x, y) => chroma(y) - chroma(x));
    filmed ??= Float32Array.from(palette);
    for (let i = 0; i < 48; i++) {
      const cell = (i / 3) | 0, quarter = (cell >= 8 ? 2 : 0) + (cell % 4 >= 2 ? 1 : 0);
      filmed[i] += (next[best[quarter * 2] * 3 + (i % 3)] - filmed[i]) * 0.2;
    }
    main.colors(Uint8Array.from(filmed), true);
  }

  // La carte d'un clip bat avec la musique sans que le son passe par l'égaliseur : on en écoute une copie, en lecture
  // seule (le son lui-même n'est pas touché). Seulement là où le navigateur sait la donner (Chrome, Edge, l'appli Windows).
  let tap = null, tapped = "", floor = 0, beat = 0;
  function copy() {
    if (sound.ctx || !audio.captureStream || !navigator.userActivation?.hasBeenActive) return null;
    try {
      if (!tap) {
        const ctx = new AudioContext();
        tap = { ctx, analyser: ctx.createAnalyser() };
        tap.analyser.fftSize = 512;
        tap.analyser.smoothingTimeConstant = 0.6;
      }
      if (tap.ctx.state === "suspended") tap.ctx.resume();
      if (tapped !== audio.currentSrc && audio.readyState >= 3) {   // autre titre, autre flux : on rebranche
        tapped = audio.currentSrc;
        tap.node?.disconnect();
        tap.node = tap.ctx.createMediaStreamSource(audio.captureStream());
        tap.node.connect(tap.analyser);
      }
    } catch { /* flux non copiable (autre origine) : le fond suit seulement l'image */ }
    return tap?.node ? tap.analyser : null;
  }

  function measure(card) {
    let target = 0, low = 0;
    const analyser = sound.ctx ? (sound.ctx.state === "running" ? sound.analyser : null) : card ? copy() : null;
    if (analyser && !audio.paused) {
      analyser.getByteFrequencyData(bins);
      const bass = (bins[1] + bins[2] + bins[3] + bins[4]) / (4 * 255);
      low = bass;
      target = Math.min(1, Math.max(0, (bass - 0.35) * 1.8));
    }
    // Le coup de grosse caisse : ce qui dépasse le niveau moyen du moment, qui retombe vite.
    floor += (low - floor) * 0.03;
    beat = Math.max(Math.min(1, Math.max(0, (low - floor) * 6)), beat * 0.86);
    // Attaque rapide, retombée lente : un battement, pas un clignotement.
    energy += (target - energy) * (target > energy ? 0.35 : 0.06);
  }

  function draw(now) {
    const still = reduce.matches;
    const clip = npClip.card();
    if (!still) measure(clip);
    // Une horloge à elle : une pause ne fait pas sauter l'image, et les basses accélèrent le mouvement
    // sans jamais le faire reculer.
    const dt = Math.min(0.05, Math.max(0, (now - drawn) / 1000));
    drawn = now;
    if (!still) { time += dt; flow += dt * (1 + 2.2 * energy); }
    if (clip) follow(clip, now);
    else if (filmed) { filmed = null; main.colors(palette, true); }
    npClip.beat(still ? 0 : beat);   // la carte et son halo battent avec la musique
    const name = clip && shown === "mesh" ? "liquid" : shown;   // devant un clip en carte : de l'encre aux couleurs de l'image
    const div = SHADERS[name]?.div || 3;
    main.draw(name, Math.max(64, Math.ceil(canvas.clientWidth / div)), Math.max(64, Math.ceil(canvas.clientHeight / div)),
      { t: time, flow, energy: still ? 0 : clip ? Math.max(energy, beat) : energy, mixv: still ? 1 : Math.min(1, (now - fadeStart) / 1200) });
  }

  const live = () => main && canvas?.isConnected && SHADERS[shown] && palette;
  const running = () => live() && state.npOpen && !document.hidden && !reduce.matches && !npClip.coversBackground()
    && (!audio.paused || performance.now() - fadeStart < 1300 || performance.now() < kickUntil);
  function frame(now) {
    raf = 0;
    if (!running()) return;
    // 60 à 75 images/s au plus, même sur un écran 144 Hz.
    if (now - lastFrame >= 13) { lastFrame = now; draw(now); }
    raf = requestAnimationFrame(frame);
  }
  function kick() {
    if (!live()) return;
    if (reduce.matches) return draw(performance.now());
    if (!raf) raf = requestAnimationFrame(frame);
  }
  function stop() { if (raf) cancelAnimationFrame(raf); raf = 0; }
  /** Une image au moins, même en pause : lecteur rouvert, fond changé, fenêtre redimensionnée. */
  function refresh() { kickUntil = Math.max(kickUntil, performance.now() + 150); kick(); }

  /** Lecteur plein écran (re)dessiné, titre changé, lecture reprise. */
  function sync() {
    const bg = $("#np .np-bg");
    const t = state.queue[state.index];
    if (!bg || !t || !state.npOpen || look.game) return stop();
    if (!main && !init()) return;
    if (canvas.parentNode !== bg) bg.append(canvas);
    // Le fond choisi dans le menu « Style immersif » ; « none » : la pochette floue seule.
    const want = npShaderKey();
    $("#np").dataset.shader = want;
    if (want !== shown) { shown = want; kickUntil = performance.now() + 1500; }
    const url = t.cover_url ? big(t.cover_url, 300) : "";
    if (url !== key) {
      key = url;
      if (!url) palette = null;
      else extract(url).then((colors) => {
        if (key !== url || !main) return;
        setTint(colors);
        if (colors) {
          main.colors(colors, !palette);
          fadeStart = performance.now();
        }
        palette = colors;
        canvas.classList.toggle("on", !!colors && npShaderKey() !== "none");
        kick();
      });
    }
    canvas.classList.toggle("on", !!palette && want !== "none");
    if (want === "none") return stop();
    refresh();
  }

  /** Aperçus du menu : le même dessin en petit, aux couleurs du titre en cours. */
  function preview(targets, t) {
    if (!palette) return;
    if (!mini) {
      const small = document.createElement("canvas");
      const draws = engine(small);
      if (!draws) return;
      small.addEventListener("webglcontextlost", () => (mini = null));
      mini = { canvas: small, draws, colors: null };
    }
    if (mini.colors !== palette) { mini.draws.colors(palette, true); mini.colors = palette; }
    for (const target of targets) {
      if (mini.draws.draw(target.dataset.preview, target.width, target.height, { t, flow: t })) target.getContext("2d").drawImage(mini.canvas, 0, 0);
    }
  }

  document.addEventListener("visibilitychange", () => { if (!document.hidden) kick(); });
  addEventListener("resize", refresh);
  reduce.addEventListener?.("change", kick);
  return { sync, extract, preview, refresh };
})();

// ── Styles immersifs : réservés à l'app Sona pour Windows ───────────────────
// Le site web garde le lecteur « classique » ; la feuille de choix y montre les
// styles verrouillés et renvoie vers le téléchargement de l'app.
const NP_STYLES = [
  ["classic", "Classique", "Pochette à gauche, paroles ou file à droite."],
  ["sonoma", "Sonoma", "Pochette plein cadre à gauche, commandes en verre."],
  ["solarium", "Solarium", "Une pochette ronde qui tourne dans son halo de lumière."],
  ["vinyl", "Vinyle", "Un disque noir qui tourne, la pochette en étiquette."],
  ["spectrum", "Spectrum Deck", "Le spectre du son qui danse en bas de l'écran."],
  ["centered", "Paroles centrées", "Les paroles en grand au centre, commandes en bas."],
  ["un", "Un", "Une seule ligne à la fois, immense, au milieu de l'écran."],
  ["oneclassic", "One Classic", "Pochette en vignette, paroles pleine largeur."],
  ["cinema", "Cinéma", "Pochette panoramique, titre géant en bas à gauche."],
  ["poster", "Affiche", "Le titre en lettres géantes derrière la pochette."],
  ["flow", "Cover Flow", "Les pochettes de ta file en 3D, celle qui joue au centre."],
  ["ambient", "Ambiance", "Une grande horloge et ton fond animé. Écran de veille."],
  ["minimal", "Minimaliste", "La pochette, le titre et la barre de lecture."],
];
// Fonds animés (shaders WebGL, voir livingBg) : tous aux couleurs de la pochette.
const NP_SHADERS = [
  ["mesh", "Maillage", "Le dégradé de la pochette qui ondule."],
  ["aurora", "Aurore", "Des rideaux de lumière qui ondulent."],
  ["liquid", "Liquide", "De l'encre qui se mélange, sans fin."],
  ["orbs", "Orbes", "Des gouttes de lumière qui fusionnent."],
  ["ripples", "Ondes", "Des cercles qui battent avec les basses."],
  ["stars", "Étoiles", "De la poussière d'étoiles qui défile."],
  ["none", "Aucun", "La pochette floue, sans animation."],
];
const npStyle = () => {
  // Un clip prend tout l'écran : pas de disposition immersive par-dessus.
  if (!desktop || npClip.layout()) return "classic";
  const saved = store.get("sona.npStyle");
  return NP_STYLES.some(([k]) => k === saved) ? saved : "classic";
};
function npShader() {
  if (!desktop) return "mesh";
  const saved = store.get("sona.npShader");
  return NP_SHADERS.some(([k]) => k === saved) ? saved : "mesh";
}
const npCinemaOn = () => store.get("sona.npCinema") !== "0";

function npStyleSheet() {
  const locked = !desktop;
  const t = state.queue[state.index];
  const card = (kind, free, [key, name, hint]) => `
    <button class="np-card" data-np-${kind}="${key}" data-hint="${esc(hint)}" aria-pressed="false">
      <span class="np-view">${kind === "style" || key === "none"
        ? `<span class="np-mini np-mini-${key}" aria-hidden="true"><i class="bg"></i>${kind === "style" ? `<i class="a"></i><i class="b"></i><i class="c"></i><i class="d"></i>` : ""}</span>`
        : `<span class="np-mini" aria-hidden="true"><i class="bg"></i></span><canvas width="288" height="180" data-preview="${key}" aria-hidden="true"></canvas>`}
        <span class="np-check">${icons.check}</span></span>
      <span class="np-name">${esc(name)}${locked && key !== free ? `<small>App Windows</small>` : ""}</span>
    </button>`;
  const wrap = openSheet(`
    <header class="np-panel-head"><h2 class="sheet-title">Style immersif</h2><button class="tbtn" data-np-close aria-label="Fermer">${icons.close}</button></header>
    <div class="segmented" role="tablist">
      <button role="tab" data-np-pane="style">Disposition <kbd>V</kbd></button>
      <button role="tab" data-np-pane="shader">Fond animé <kbd>B</kbd></button>
    </div>
    <div class="np-panel-scroll">
      ${locked ? `<p class="np-style-pitch"><b>Disponible dans l'app Sona pour Windows.</b> Treize dispositions plein écran et sept fonds animés en temps réel qui prennent les couleurs de ta pochette et battent avec la musique.
        <a class="btn" href="${WINDOWS_PAGE}" target="_blank" rel="noopener">${icons.download} Télécharger Sona</a></p>` : ""}
      <div class="np-grid ${locked ? "locked" : ""}" data-pane="style">${NP_STYLES.map((s) => card("style", "classic", s)).join("")}</div>
      <div class="np-grid np-grid-bg ${locked ? "locked" : ""}" data-pane="shader">${NP_SHADERS.map((s) => card("shader", "mesh", s)).join("")}</div>
    </div>
    <footer class="np-panel-foot">
      <p class="np-hint"></p>
      ${locked ? "" : `${toggleRow("np-cinema", "Mode cinéma", "Les commandes s'effacent quand la souris ne bouge plus.", npCinemaOn())}
      ${toggleRow("np-reactive", "Fond qui bat au son", "Le fond animé suit les basses.", sound.reactiveBg)}`}
    </footer>`, { cls: "np-style-sheet" });
  // La pochette et sa teinte habillent les aperçus.
  const tint = $("#np")?.style.getPropertyValue("--np-tint");
  if (tint) wrap.style.setProperty("--np-tint", tint);
  if (t?.cover_url) wrap.style.setProperty("--np-cover", `url("${big(t.cover_url, 300).replace(/"/g, "%22")}")`);

  let pane = store.get("sona.npPane") === "shader" ? "shader" : "style";
  const picked = () => $(`[data-np-${pane}="${pane === "style" ? npStyle() : npShader()}"]`, wrap);
  const hint = (card) => { $(".np-hint", wrap).textContent = card?.dataset.hint || ""; };
  const paint = () => {
    $$("[data-np-pane]", wrap).forEach((b) => { b.classList.toggle("on", b.dataset.npPane === pane); b.setAttribute("aria-selected", b.dataset.npPane === pane); });
    $$("[data-pane]", wrap).forEach((g) => (g.hidden = g.dataset.pane !== pane));
    $$(".np-card", wrap).forEach((b) => {
      const on = b.dataset.npStyle ? b.dataset.npStyle === npStyle() : b.dataset.npShader === npShader();
      b.classList.toggle("on", on);
      b.setAttribute("aria-pressed", on);
    });
    hint(picked());
  };
  wrap.paint = paint;
  paint();

  wrap.addEventListener("pointerover", (e) => { const c = e.target.closest(".np-card"); if (c) hint(c); });
  wrap.addEventListener("focusin", (e) => { const c = e.target.closest(".np-card"); if (c) hint(c); });
  $(".np-panel-scroll", wrap).addEventListener("pointerleave", () => hint(picked()));
  wrap.addEventListener("click", (e) => {
    if (e.target.closest("[data-np-close]")) return wrap.close();
    const tab = e.target.closest("[data-np-pane]")?.dataset.npPane;
    if (tab) {
      pane = tab;
      store.set("sona.npPane", tab);
      $(".np-panel-scroll", wrap).scrollTop = 0;
      return paint();
    }
    const layout = e.target.closest("[data-np-style]")?.dataset.npStyle;
    const shader = e.target.closest("[data-np-shader]")?.dataset.npShader;
    if (!layout && !shader) return;
    if (locked) { if ((layout && layout !== "classic") || (shader && shader !== "mesh")) toast("Réservé à l'app Sona pour Windows"); return; }
    if (layout) store.set("sona.npStyle", layout);
    else store.set("sona.npShader", shader);
    paint();
    renderNowPlaying();
  });
  if (!locked) {
    $('[data-setting="np-cinema"]', wrap).onchange = (e) => { store.set("sona.npCinema", e.target.checked ? null : "0"); npCinema.sync(); };
    $('[data-setting="np-reactive"]', wrap).onchange = (e) => setReactiveBg(e.target.checked);
  }
  // Les fonds s'animent dans leur vignette tant que l'onglet est affiché.
  const previews = $$("[data-preview]", wrap);
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  let last = 0;
  const animate = (now) => {
    if (wrap._closed || !wrap.isConnected) return;
    if (pane === "shader" && now - last > 32) { last = now; livingBg.preview(previews, still ? 6 : now / 1000); }
    requestAnimationFrame(animate);
  };
  requestAnimationFrame(animate);
}

/** Cover Flow : les pochettes de la file autour de celle qui joue (touche une voisine : on y saute). */
function npFlowHtml() {
  const items = [];
  for (let d = -3; d <= 3; d++) {
    const q = state.queue[state.index + d];
    if (!q) continue;
    items.push(`<button class="flow-item" data-flow="${state.index + d}" style="--d:${d};--a:${Math.abs(d)}" aria-label="${esc(q.title)}"><img src="${esc(big(q.cover_url, 500))}" alt=""></button>`);
  }
  return `<div class="np-flow">${items.join("")}</div>`;
}

function toggleNpFullscreen() {
  try {
    if (document.fullscreenElement) document.exitFullscreen();
    else document.documentElement.requestFullscreen?.();
  } catch { /* plein écran refusé : le lecteur reste en fenêtre */ }
}

function cycleNpStyle() {
  const keys = NP_STYLES.map(([k]) => k);
  const next = keys[(keys.indexOf(npStyle()) + 1) % keys.length];
  store.set("sona.npStyle", next);
  renderNowPlaying();
  $(".np-style-sheet")?.paint?.();
  toast(`Style : ${NP_STYLES.find(([k]) => k === next)[1]}`);
}

function cycleNpShader() {
  const keys = NP_SHADERS.map(([k]) => k);
  const next = keys[(keys.indexOf(npShader()) + 1) % keys.length];
  store.set("sona.npShader", next);
  renderNowPlaying();
  $(".np-style-sheet")?.paint?.();
  toast(`Fond : ${NP_SHADERS.find(([k]) => k === next)[1]}`);
}

/** Horloge du style « Ambiance » : l'heure, à la minute près. */
const npAmbient = (() => {
  const paint = () => {
    const el = $("#np-clock");
    if (el) el.textContent = new Date().toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
  };
  setInterval(() => { if (state.npOpen && npStyle() === "ambient") paint(); }, 1000);
  return { sync: paint };
})();

/** Spectre du son (style « Spectrum Deck ») : des barres dessinées d'après l'analyseur audio. */
const npSpectrum = (() => {
  const bins = new Uint8Array(256);
  let raf = 0;
  let peaks = [];
  function frame() {
    raf = 0;
    const canvas = $("#np .np-spectrum");
    if (!canvas || !state.npOpen || npStyle() !== "spectrum") return;
    const ratio = Math.min(devicePixelRatio || 1, 2);
    const w = canvas.clientWidth, h = canvas.clientHeight;
    if (canvas.width !== Math.round(w * ratio)) { canvas.width = Math.round(w * ratio); canvas.height = Math.round(h * ratio); }
    const g = canvas.getContext("2d");
    g.setTransform(ratio, 0, 0, ratio, 0, 0);
    g.clearRect(0, 0, w, h);
    const live = sound.analyser && sound.ctx?.state === "running" && !audio.paused;
    if (live) sound.analyser.getByteFrequencyData(bins); else bins.fill(0);
    const count = Math.max(24, Math.floor(w / 18));
    const gap = 6, bar = (w - gap * (count - 1)) / count;
    const tint = getComputedStyle($("#np")).getPropertyValue("--np-tint").trim() || "255, 255, 255";
    const grad = g.createLinearGradient(0, h, 0, 0);
    grad.addColorStop(0, `rgba(${tint}, .7)`);
    grad.addColorStop(1, `rgba(${tint}, 0)`);
    if (peaks.length !== count) peaks = new Array(count).fill(0);
    for (let i = 0; i < count; i++) {
      // Basses au centre, aigus vers les bords (comme un spectre miroir).
      const k = Math.abs(i - (count - 1) / 2) / ((count - 1) / 2);
      const level = bins[Math.min(120, Math.floor(k * 110))] / 255;
      const height = Math.max(4, Math.pow(level, 1.4) * h * 0.95);
      g.fillStyle = grad;
      g.beginPath();
      g.roundRect(i * (bar + gap), h - height, bar, height, bar / 2);
      g.fill();
      // Pic : un trait qui monte avec la barre et retombe doucement.
      peaks[i] = Math.max(height, peaks[i] - h * 0.006);
      g.fillStyle = `rgba(${tint}, .9)`;
      g.fillRect(i * (bar + gap), h - peaks[i] - 5, bar, 2);
    }
    if (live || bins.some((v) => v)) raf = requestAnimationFrame(frame);
    else raf = setTimeout(() => { raf = 0; kick(); }, 400);
  }
  function kick() {
    if (raf) return;
    if (npStyle() === "spectrum" && state.npOpen && !look.game) raf = requestAnimationFrame(frame);
  }
  audio.addEventListener("play", kick);
  return { sync: kick };
})();

function renderNowPlaying() {
  renderNowPlayingView();
  livingBg.sync();
  npSpectrum.sync();
  npCinema.sync();
  npSubs.sync();
  npAmbient.sync();
  npClip.sync();
}

function renderNowPlayingView() {
  const np = $("#np");
  if (!np) return;
  const t = state.queue[state.index];
  if (!t) { np.innerHTML = ""; return; }
  if (isMobile()) return renderNowPlayingMobile(np, t);
  if (state.npTab === "art") state.npTab = "lyrics";
  const liked = state.liked.has(`${t.source}:${t.source_id}`);
  np.classList.toggle("paused", audio.paused);
  np.classList.remove("mobile");
  const style = npStyle();
  for (const [key] of NP_STYLES) np.classList.toggle(`np-s-${key}`, key === style);
  setNpHtml(np, `
    <div class="np-bg"><img ${art(t, 300)} alt=""></div>
    <canvas class="np-spectrum" aria-hidden="true"></canvas>
    ${style === "flow" ? npFlowHtml() : ""}
    <div class="np-clock" id="np-clock"></div>
    <div class="np-top">
      <button class="tbtn" data-np="close" title="Fermer (Échap)">${icons.down}</button>${grip()}
      <div class="np-tabs"><button class="${state.npTab === "lyrics" ? "on" : ""}" data-np="lyrics">Paroles</button><button class="${state.npTab === "credits" ? "on" : ""}" data-np="credits">Crédits</button><button class="${state.npTab === "queue" ? "on" : ""}" data-np="queue">À suivre</button></div>${grip()}
      <div class="np-top-right"><button class="tbtn ${state.npTab === "clip" ? "on" : ""}" data-np="clip" title="Clip (K)" aria-label="Clip" hidden>${npClip.icon()}</button><button class="tbtn" data-np="fit" title="Format de l'image (Z)" aria-label="Format de l'image" hidden>${npClip.fitIcon()}</button><button class="tbtn" data-np="card" title="Mode carte" aria-label="Mode carte" aria-pressed="false" hidden>${npClip.cardIcon()}</button><button class="tbtn" data-np="pip" title="Image dans l'image (I)" aria-label="Image dans l'image" aria-pressed="false" hidden>${npClip.pipIcon()}</button><button class="tbtn ${npCinema.immersive() ? "on" : ""}" data-np="immersive" title="Mode immersif (H)" aria-label="Mode immersif" aria-pressed="${npCinema.immersive()}">${icons.eyeOff}</button><button class="tbtn" data-np="fullscreen" title="Plein écran (F)" aria-label="Plein écran">${icons.expand}</button><button class="tbtn" data-np="style" title="Style immersif (V)">${icons.immersive}</button><button class="tbtn" data-np="more" title="Plus d'options">${icons.more}</button><button class="tbtn" data-np="devices" title="Relais">${icons.devices}</button></div>
    </div>
    <div class="np-body">
      <div class="np-left">
        <img class="np-art" ${art(t, 1000)} alt="">
        <div class="np-ctrl">
        <div class="np-meta"><div style="min-width:0"><div class="t">${esc(t.title)}${tagHtml(t)}</div>
          <div class="a">${artistHtml(t)}${t.album ? ` · ${albumHtml(t)}` : ""}</div>${SonaVis.chip(t)}</div>
          <button class="tbtn ${liked ? "on" : ""}" data-np="like" title="Bibliothèque">${liked ? icons.heartFill : icons.heart}</button></div>
        <div class="np-progress"><div class="np-seek-wrap"><input type="range" class="slider" id="np-seek" min="0" max="1000" value="0" aria-label="Position"><div class="moments" id="np-moments"></div></div>
          <div class="np-times"><span id="np-cur">0:00</span><span id="np-rem">-0:00</span></div></div>
        <div class="np-transport">
          <button class="tbtn small ${state.shuffle ? "on" : ""}" data-np="shuffle" aria-label="Aléatoire" title="Aléatoire">${icons.shuffle}</button>
          <button class="tbtn" data-np="prev" aria-label="Précédent" title="Précédent">${icons.prev}</button>
          <button class="tbtn big" data-np="toggle" id="np-toggle" aria-label="Lecture/Pause">${audio.paused ? icons.play : icons.pause}</button>
          <button class="tbtn" data-np="next" aria-label="Suivant" title="Suivant">${icons.next}</button>
          <button class="tbtn small ${state.repeat ? "on" : ""}" data-np="repeat" aria-label="Répéter" title="Répéter">${icons.repeat}</button>
        </div>
        <div class="np-dock">${npVolumeRow()}<div class="np-sing" id="np-sing"></div></div>
        </div>
      </div>
      <div class="np-right" id="np-right"></div>
    </div>`);
  bindNowPlaying(np, t);
  bindNpVolume(np);
  slideTabs($(".np-tabs", np), $("#np-right"));
  // Lecteur plein écran fermé : sa colonne de droite n'est pas affichée, et
  // panelBox() viserait alors le tiroir (qui a son propre onglet).
  if (state.npOpen) { if (panelTab() === "queue") renderQueue(); else if (panelTab() === "credits") renderCredits(); else if (state.npTab !== "clip" || npSubs.panel()) renderLyrics(); }
  renderSing();
  renderMoments();
  updateProgress();
}

function renderNowPlayingMobile(np, t) {
  const liked = state.liked.has(`${t.source}:${t.source_id}`);
  const view = ["lyrics", "queue"].includes(state.npTab) ? state.npTab : "art";
  np.classList.toggle("paused", audio.paused);
  np.classList.add("mobile");
  const singOpen = !!state.npSing;
  np.innerHTML = `
    <div class="np-bg"><img ${art(t, 300)} alt=""></div>
    <div class="np-m view-${view}">
      <div class="np-grab" data-np="close" aria-label="Fermer"><span></span></div>
      ${view === "art" ? `<div class="np-from"><span>Lecture depuis</span><b>${esc(state.station ? `${state.station.name} · radio` : state.name || "ta file d'attente")}</b></div>` : ""}
      ${view === "art"
        ? `<div class="np-stage" data-np-swipe><img class="np-art" ${sharpArt(t, 1000)} alt=""></div>`
        : `<div class="np-mini-head"><img ${art(t, 200)} alt="" data-np="art">
            <div class="np-meta-s"><div class="t">${esc(t.title)}</div><div class="a">${artistHtml(t)}</div></div>
            <button class="tbtn ${liked ? "on" : ""}" data-np="like" aria-label="J'aime">${liked ? icons.heartFill : icons.heart}</button>
            <button class="tbtn" data-np="more" aria-label="Plus d'options">${icons.more}</button></div>
          <div class="np-stage np-panel" id="np-right"></div>`}
      ${view === "art" ? `<div class="np-meta"><div style="min-width:0"><div class="t">${esc(t.title)}${tagHtml(t)}</div>
          <div class="a">${artistHtml(t)}${t.album ? ` · ${albumHtml(t)}` : ""}</div>${SonaVis.chip(t)}</div>
          <button class="tbtn ${liked ? "on" : ""}" data-np="like" aria-label="J'aime">${liked ? icons.heartFill : icons.heart}</button>
          <button class="tbtn" data-np="more" aria-label="Plus d'options">${icons.more}</button></div>` : ""}
      <div class="np-progress"><div class="np-seek-wrap"><input type="range" class="slider" id="np-seek" min="0" max="1000" value="0" aria-label="Position"><div class="moments" id="np-moments"></div></div>
        <div class="np-times"><span id="np-cur">0:00</span><span id="np-rem">-0:00</span></div></div>
      <div class="np-transport">
        <button class="tbtn small ${state.shuffle ? "on" : ""}" data-np="shuffle" aria-label="Aléatoire">${icons.shuffle}</button>
        <button class="tbtn" data-np="prev" aria-label="Précédent">${icons.prev}</button>
        <button class="tbtn big" data-np="toggle" id="np-toggle" aria-label="Lecture/Pause">${audio.paused ? icons.play : icons.pause}</button>
        <button class="tbtn" data-np="next" aria-label="Suivant">${icons.next}</button>
        <button class="tbtn small ${state.repeat ? "on" : ""}" data-np="repeat" aria-label="Répéter">${icons.repeat}</button>
      </div>
      ${isIOS ? "" : npVolumeRow()}
      <div class="np-sing ${singOpen ? "" : "hidden"}" id="np-sing"></div>
      <div class="np-bottom">
        <button class="tbtn ${view === "lyrics" ? "on" : ""}" data-np="lyrics" aria-label="Paroles">${icons.quote}</button>
        <button class="tbtn ${sing.on || singOpen ? "on" : ""}" data-np="sing-panel" aria-label="Karaoké">${icons.mic}</button>
        <button class="tbtn ${otherDevices().length || cast.screen ? "on" : ""}" data-np="devices" aria-label="Appareils">${icons.devices}</button>
        <button class="tbtn ${view === "queue" ? "on" : ""}" data-np="queue" aria-label="À suivre">${icons.queue}</button>
        <button class="tbtn ${state.npTab === "clip" ? "on" : ""}" data-np="clip" aria-label="Clip" hidden>${npClip.icon()}</button>
      </div>
    </div>`;
  bindNowPlaying(np, t);
  bindNpVolume(np);
  if (state.npOpen) { if (view === "queue") renderQueue(); else if (view === "lyrics") renderLyrics(); }
  renderSing();
  renderMoments();
  updateProgress();
}

function bindNowPlaying(np, t) {
  np.onclick = (e) => {
    const flow = e.target.closest("[data-flow]");
    if (flow) { playAt(+flow.dataset.flow); return; }
    const act = e.target.closest("[data-np]")?.dataset.np;
    if (!act) return;
    const mobile = isMobile();
    if (act === "close") closeNowPlaying();
    if (act === "devices") { e.stopPropagation(); toggleDevices(); }
    if (act === "style") { e.stopPropagation(); npStyleSheet(); }
    if (act === "fullscreen") { e.stopPropagation(); toggleNpFullscreen(); }
    if (act === "immersive") { e.stopPropagation(); npCinema.toggle(); }
    if (act === "fit") { e.stopPropagation(); npClip.cycleFit(); }
    if (act === "card") { e.stopPropagation(); npClip.toggleCard(); }
    if (act === "pip") { e.stopPropagation(); npClip.togglePip(); }
    if (act === "clip") { e.stopPropagation(); npClip.toggle(mobile); }
    if (act === "lyrics" || act === "queue" || act === "credits") {
      if (!mobile && state.npTab === "clip") return npSubs.side(act);
      state.npTab = mobile && state.npTab === act ? "art" : act;
      renderNowPlaying(); renderTopbar();
    }
    if (act === "art") { state.npTab = "art"; renderNowPlaying(); }
    if (act === "sing-panel") { state.npSing = !state.npSing; $("#np-sing")?.classList.toggle("hidden", !state.npSing); e.target.closest("button").classList.toggle("on", state.npSing || sing.on); }
    if (act === "toggle") { haptic(); toggle(); }
    if (act === "prev") prev();
    if (act === "next") next();
    if (act === "shuffle") { setShuffle(!state.shuffle); renderNowPlaying(); renderTopbar(); }
    if (act === "repeat") { state.repeat = !state.repeat; renderNowPlaying(); renderTopbar(); }
    if (act === "like") { haptic(); toggleLike(t); }
    if (act === "reviews") { e.stopPropagation(); SonaVis.open(t); }
    if (act === "more") { e.stopPropagation(); trackMenu(t, { nowPlaying: true }); }
    if (act === "artist") { closeNowPlaying(); go(`#/artist/${artistSrc(t)}/${t.artist_source_id}`); }
  };
  const seek = $("#np-seek", np);
  seek.oninput = () => { seek._dragging = true; seek.style.setProperty("--p", `${seek.value / 10}%`); };
  seek.onchange = () => {
    const dur = audio.duration && isFinite(audio.duration) ? audio.duration : t.duration_seconds || 0;
    if (dur) audio.currentTime = (seek.value / 1000) * dur;
    seek._dragging = false;
  };
}

/** Glisser le lecteur vers le bas le ferme ; sur la pochette, glisser à
    gauche ou à droite change de titre (comme le mini-lecteur de l'app). */
function bindNowPlayingGestures() {
  const np = $("#np");
  if (!np || np._gestures) return;
  np._gestures = true;
  let start = null;
  np.addEventListener("touchstart", (e) => {
    if (!isMobile() || !state.npOpen) return;
    const target = e.target;
    if (target.closest("input, .np-panel, .np-sing, .devices-pop")) { start = null; return; }
    const touch = e.touches[0];
    start = { x: touch.clientX, y: touch.clientY, t: Date.now(), swipe: !!target.closest("[data-np-swipe]"), axis: null };
  }, { passive: true });
  np.addEventListener("touchmove", (e) => {
    if (!start) return;
    const touch = e.touches[0];
    const dx = touch.clientX - start.x, dy = touch.clientY - start.y;
    if (!start.axis && Math.hypot(dx, dy) > 8) start.axis = Math.abs(dy) > Math.abs(dx) ? "y" : "x";
    if (start.axis === "y" && dy > 0) {
      np.style.transition = "none";
      np.style.transform = `translateY(${dy}px)`;
    } else if (start.axis === "x" && start.swipe) {
      const art = $(".np-art", np);
      if (art) art.style.transform = `translateX(${dx * 0.6}px) rotate(${dx / 40}deg)`;
    }
  }, { passive: true });
  np.addEventListener("touchend", (e) => {
    if (!start) return;
    const touch = e.changedTouches[0];
    const dx = touch.clientX - start.x, dy = touch.clientY - start.y;
    const fast = (Date.now() - start.t) < 250;
    np.style.transition = "";
    if (start.axis === "y") {
      if (dy > 140 || (fast && dy > 50)) closeNowPlaying();
      else np.style.transform = "";
    } else if (start.axis === "x" && start.swipe) {
      const art = $(".np-art", np);
      if (art) art.style.transform = "";
      if (Math.abs(dx) > 80) { haptic(); dx < 0 ? next() : prev(); }
    }
    start = null;
  });
}

function renderQueue() {
  const box = panelBox();
  // Seulement dans l'onglet « À suivre » : jamais par-dessus les paroles ou les crédits.
  if (!box || panelTab() !== "queue") return;
  if (desktop && state.queueView === "history") return renderPlayHistory(box);
  const all = state.queue.map((t, i) => ({ t, i }));
  const cur = state.queue[state.index];
  const past = all.slice(Math.max(0, state.index - 3), state.index);
  const upcoming = all.slice(state.index + 1, state.index + 81);
  const label = state.station ? `${state.station.name} · radio` : state.name;
  const dots = `<svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="5.5" cy="4" r="1.3"/><circle cx="10.5" cy="4" r="1.3"/><circle cx="5.5" cy="8" r="1.3"/><circle cx="10.5" cy="8" r="1.3"/><circle cx="5.5" cy="12" r="1.3"/><circle cx="10.5" cy="12" r="1.3"/></svg>`;
  const row = ({ t, i }, kind) => `<div class="qrow ${kind}" data-q="${i}" role="button">
      <img ${art(t, 120)} alt="" draggable="false" loading="lazy"><span class="qmeta"><div class="t">${esc(t.title)}</div><div class="s">${esc(t.artist)}</div></span>
      <span class="qd">${kind === "now" ? bars()
        : kind === "next" ? `<button class="q-up" data-qup="${i}" title="Lire ensuite" aria-label="Lire ensuite">${icons.nextUp}</button><button class="q-x" data-qx="${i}" title="Retirer" aria-label="Retirer">${icons.close}</button><span class="q-grip" data-qgrip title="Glisser pour déplacer" aria-label="Déplacer">${dots}</span>` : ""}</span></div>`;
  const ending = state.index >= state.queue.length - 1
    ? `<p class="q-end">${icons.sparkles}<span>${state.station || state.settings?.autoplay !== false ? "La suite arrive toute seule (lecture automatique)." : "Rien après ce morceau."}</span></p>` : "";
  box.innerHTML = `<div class="queue scroll">${desktop ? queueSwitch() : ""}
    <div class="q-head"><div><h3>À suivre</h3>${label ? `<p>${esc(label)}</p>` : ""}</div>${upcoming.length ? `<button class="q-clear" data-qclear>Vider</button>` : ""}</div>
    ${past.length ? `<div class="q-sec">Déjà écoutés</div>${past.map((r) => row(r, "past")).join("")}` : ""}
    ${cur ? `<div class="q-sec">En lecture</div>${row({ t: cur, i: state.index }, "now")}` : ""}
    <div class="q-sec">À suivre${upcoming.length ? ` · ${upcoming.length}` : ""}</div>
    ${upcoming.length ? upcoming.map((r) => row(r, "next")).join("") : `<p class="q-empty">Rien en attente.</p>`}
    ${ending}</div>`;
  box.onclick = (e) => {
    if (box._dragged && Date.now() - box._dragged < 300) return;
    const view = e.target.closest("[data-qview]")?.dataset.qview;
    if (view) { state.queueView = view; return renderQueue(); }
    const x = e.target.closest("[data-qx]");
    if (x) { e.stopPropagation(); state.queue.splice(+x.dataset.qx, 1); renderQueue(); startConnect.now?.(); return; }
    const up = e.target.closest("[data-qup]");
    if (up) {
      e.stopPropagation();
      const [item] = state.queue.splice(+up.dataset.qup, 1);
      state.queue.splice(state.index + 1, 0, item);
      toast("Lu ensuite");
      renderQueue(); startConnect.now?.(); return;
    }
    if (e.target.closest("[data-qgrip]")) return;
    if (e.target.closest("[data-qclear]")) { state.queue.length = state.index + 1; state.station = null; renderQueue(); startConnect.now?.(); return; }
    const rowEl = e.target.closest("[data-q]");
    if (rowEl) playAt(+rowEl.dataset.q);
  };
  box.onpointerdown = (e) => {
    const grip = e.target.closest("[data-qgrip]");
    if (grip) { e.preventDefault(); queueDrag(e, grip.closest(".qrow"), box); }
  };
  $(".qrow.now", box)?.scrollIntoView({ block: "center" });
}

/** Réordonner la file en glissant la poignée : seules les lignes « à suivre »
 * bougent ; les autres s'écartent au passage, et la file n'est modifiée qu'au
 * relâchement. */
function queueDrag(e, rowEl, box) {
  const rows = [...box.querySelectorAll(".qrow.next")];
  const fromPos = rows.indexOf(rowEl);
  if (fromPos < 0) return;
  const order = rows.map((r) => +r.dataset.q);
  const rects = rows.map((r) => r.getBoundingClientRect());
  const step = rects.length > 1 ? rects[1].top - rects[0].top : rects[0].height;
  const startY = e.clientY;
  let toPos = fromPos;
  rowEl.classList.add("drag");
  rows.forEach((r) => { if (r !== rowEl) r.style.transition = "transform .2s cubic-bezier(.2,.8,.2,1)"; });
  const move = (ev) => {
    const dy = ev.clientY - startY;
    rowEl.style.transform = `translateY(${dy}px)`;
    const centre = rects[fromPos].top + rects[fromPos].height / 2 + dy;
    toPos = 0;
    rects.forEach((r, k) => { if (centre > r.top + r.height / 2) toPos = k; });
    rows.forEach((r, k) => {
      if (k === fromPos) return;
      const shift = fromPos < toPos && k > fromPos && k <= toPos ? -step : fromPos > toPos && k < fromPos && k >= toPos ? step : 0;
      r.style.transform = shift ? `translateY(${shift}px)` : "";
    });
  };
  const up = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    window.removeEventListener("pointercancel", up);
    box._dragged = Date.now();
    if (toPos !== fromPos) {
      const [item] = state.queue.splice(order[fromPos], 1);
      state.queue.splice(order[toPos], 0, item);
      startConnect.now?.();
    }
    renderQueue();
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", up);
  window.addEventListener("pointercancel", up);
}

/** Mots horodatés d'une ligne : ceux de la source quand elle les donne
 * (paroles mot par mot), sinon une estimation — chaque mot reçoit une part de
 * la ligne selon sa longueur, sans s'étirer sur une longue pause. */
function timedWordsRaw(line, next, pace = 0.085) {
  const start = line.time ?? 0;
  if (line.words?.length) {
    return line.words.map((w, i) => {
      const following = w.end ?? (i + 1 < line.words.length ? line.words[i + 1].time : Math.min(next ?? w.time + 1, w.time + 1.2));
      // Fin devinée (pas donnée par la source) et longue pause derrière : on
      // plafonne à une durée de chant plausible. Une fin donnée est respectée,
      // sinon une note tenue serait raccourcie.
      const sung = 0.5 + 0.12 * w.text.trim().length;
      const end = w.end == null && following - w.time > 1.5 ? Math.min(following, w.time + sung) : following;
      const dur = Math.max(w.time + 0.05, end) - w.time;
      // Note tenue (« frontièèères ») : animée lettre par lettre.
      return { start: w.time, end: w.time + dur, text: w.text, held: dur >= 0.9 && [...w.text.trim()].length >= 3 };
    });
  }
  const tokens = (line.text || "").split(/\s+/).filter(Boolean);
  if (!tokens.length) return [];
  const natural = tokens.reduce((s, x) => s + x.length, 0) * pace + 0.4;
  const duration = Math.max(0.6, Math.min(natural, (next ?? start + natural) - start - 0.15));
  // Un mot qui finit une proposition (virgule, point…) garde un temps de plus :
  // la voix y respire avant de repartir.
  const weights = tokens.map((x) => x.length + 2 + (/[,.;:!?…)]$/.test(x) ? 2 : 0));
  const total = weights.reduce((a, b) => a + b, 0);
  let cursor = start;
  return tokens.map((tok, i) => {
    const len = (duration * weights[i]) / total;
    const w = { start: cursor, end: cursor + len, text: i + 1 < tokens.length ? `${tok} ` : tok };
    cursor += len;
    return w;
  });
}

/** Mots horodatés d'une ligne, chœurs repérés : tout ce qui est entre
 * parenthèses (« (ouais) ») est un « back » (`back: true`, sans parenthèses),
 * affiché en petit sous la ligne et allumé quand il est chanté, et non collé
 * à la fin de la ligne. Une ligne faite seulement de backs reste telle quelle. */
function timedWords(line, next, pace) {
  const words = timedWordsRaw(line, next, pace);
  let depth = 0;
  words.forEach((w) => {
    const opens = (w.text.match(/\(/g) || []).length, closes = (w.text.match(/\)/g) || []).length;
    w.back = depth > 0 || opens > 0;
    depth = Math.max(0, depth + opens - closes);
  });
  if (!words.some((w) => w.back) || words.every((w) => w.back)) { words.forEach((w) => { w.back = false; }); return words; }
  words.forEach((w) => {
    if (!w.back) return;
    w.text = w.text.replace(/[()]/g, "").replace(/[,;.]+(?=\s*$)/, "");
    w.held = w.held && [...w.text.trim()].length >= 3;
  });
  return words;
}

/** Vitesse de chant du titre (secondes par lettre), tirée de ses propres
 * lignes : celles qui s'enchaînent sans pause (rap, couplets serrés) disent à
 * quelle vitesse la voix va vraiment. On prend la plus rapide du tiers le plus
 * serré, plutôt qu'une vitesse unique pour tous les titres. */
function lyricsPace(lines) {
  const ratios = [];
  lines.forEach((l, i) => {
    const n = nextLyricTime(lines, i);
    const chars = (l.text || "").length;
    if (l.time == null || n == null || chars < 12) return;
    const gap = n - l.time;
    if (gap >= 1 && gap <= 9) ratios.push((gap - 0.25) / chars);
  });
  if (ratios.length < 4) return 0.085;
  ratios.sort((a, b) => a - b);
  return Math.max(0.05, Math.min(0.16, ratios[Math.floor(ratios.length * 0.3)]));
}

/** Mot tenu : une boîte par lettre (l'espace de fin reste hors des lettres). */
const heldLetters = (text) => [...text.trimEnd()].map((c) => `<span class="ch">${esc(c)}</span>`).join("");

const nextLyricTime =(lines, i) => lines.slice(i + 1).find((l) => l.time != null)?.time ?? null;
const LYRICS_SOURCES = { lrclib: "LRCLIB", netease: "NetEase", musixmatch: "Musixmatch" };
function lyricsSourceLabel(ly) {
  if (!ly?.source) return "";
  const name = LYRICS_SOURCES[ly.source] || ly.source;
  return `Paroles : ${name}${ly.sync === "word" ? " · mot par mot" : ly.sync === "line" ? " · ligne par ligne" : ""}${ly.approximate ? " · synchro approximative, règle-la avec + / −" : ""}`;
}

const LYRICS_RANK = { word: 2, line: 1 };
/** Précision des paroles : mot par mot > ligne par ligne > synchro
 * approximative (autre version du titre) > texte brut. */
const lyricsRank = (ly) => (ly ? (ly.approximate ? 0.5 : LYRICS_RANK[ly.sync] || 0) : 0);
/** Durée à chercher pour les paroles : celle du clip quand il joue et qu'il est monté autrement que le morceau
    (paroles de sa version, pas de l'album). */
const lyricsDuration = (t) => npClip.ownDuration(t) || t.duration_seconds;
const lyricsKey = (t) => (npClip.ownDuration(t) ? `${trackKey(t)}@clip` : trackKey(t));
const lyricsQuery = (t) => {
  const q = new URLSearchParams({ title: t.title, artist: t.artist });
  if (t.album) q.set("album", t.album);
  const d = lyricsDuration(t);
  if (d) q.set("duration", d);
  return q;
};

// Paroles déjà vues : en mémoire (tout de suite) et dans le navigateur (d'une
// séance à l'autre), pour qu'un titre déjà écouté affiche ses paroles sans
// attendre le réseau. Les titres suivants de la file sont préchargés.
const lyricsMem = new Map();
const lyricsInflight = new Map();
const LYR_CACHE_MAX = 12, LYR_CACHE_BYTES = 120000;
function lyricsCacheGet(t) {
  const k = lyricsKey(t);
  if (lyricsMem.has(k)) return lyricsMem.get(k);
  try {
    const raw = store.get(`sona.lyr.${k}`);
    const ly = raw ? JSON.parse(raw) : null;
    if (ly?.lines?.length) { lyricsMem.set(k, ly); return ly; }
  } catch {}
  return null;
}
function lyricsCachePut(t, ly) {
  if (!ly?.lines?.length) return;
  const k = lyricsKey(t);
  lyricsMem.delete(k);
  lyricsMem.set(k, ly);
  while (lyricsMem.size > 60) lyricsMem.delete(lyricsMem.keys().next().value);
  try {
    const raw = JSON.stringify(ly);
    if (raw.length > LYR_CACHE_BYTES) return;
    const index = JSON.parse(store.get("sona.lyr.index") || "[]").filter((x) => x !== k);
    index.push(k);
    while (index.length > LYR_CACHE_MAX) store.set(`sona.lyr.${index.shift()}`, null);
    store.set(`sona.lyr.${k}`, raw);
    store.set("sona.lyr.index", JSON.stringify(index));
  } catch {}
}
/** Une seule requête par titre, partagée entre l'affichage et le préchargement. */
function lyricsRequest(t) {
  const k = lyricsKey(t);
  if (!lyricsInflight.has(k)) {
    lyricsInflight.set(k, api(`/lyrics?${lyricsQuery(t)}`)
      .then((ly) => { lyricsCachePut(t, ly); return ly; })
      .finally(() => lyricsInflight.delete(k)));
  }
  return lyricsInflight.get(k);
}
// Préchauffage : le serveur cherche tout de suite les paroles des prochains
// titres de la file (une seule requête, en arrière-plan) ; les deux suivants
// sont en plus rapatriés ici, pour qu'ils s'affichent sans aucune attente.
const lyricsWarmed = new Set();
function warmLyrics(tracks) {
  const fresh = tracks.filter((t) => t && t.title && t.artist && !lyricsWarmed.has(trackKey(t)) && !lyricsCacheGet(t));
  if (!fresh.length) return;
  fresh.forEach((t) => lyricsWarmed.add(trackKey(t)));
  if (lyricsWarmed.size > 400) lyricsWarmed.clear();
  const tracks8 = fresh.slice(0, 8).map((t) => ({ title: t.title, artist: t.artist, album: t.album || null, duration: t.duration_seconds || null }));
  api("/lyrics/prefetch", { method: "POST", body: JSON.stringify({ tracks: tracks8 }) }).catch(() => {});
}
function prefetchLyrics() {
  const next = state.queue.slice(state.index + 1, state.index + 6);
  warmLyrics(next);
  for (const t of next.slice(0, 2)) {
    if (t && !lyricsCacheGet(t) && !lyricsInflight.has(trackKey(t))) lyricsRequest(t).catch(() => {});
  }
}

/** Paroles du titre en cours. Rien à relancer à la main : le serveur
 * recherche de nouveau les paroles absentes et en cherche de meilleures en
 * arrière-plan ; ici, une erreur (réseau, source injoignable) est
 * réessayée sans rien demander. Un titre déjà vu s'affiche aussitôt. */
async function loadLyrics(t) {
  let lyrics = lyricsCacheGet(t);
  // La suite de la file se prépare tout de suite, pendant que celui-ci se charge.
  warmLyrics(state.queue.slice(state.index + 1, state.index + 6));
  if (lyrics) {
    applyLyrics(lyrics);
  } else {
    // « Pas de paroles » (404) : le serveur réessaiera de lui-même ; un
    // service injoignable ou lent (502, réseau) mérite de nouvelles tentatives.
    for (const wait of [0, 1500, 4000, 12000]) {
      if (wait) await new Promise((r) => setTimeout(r, wait));
      if (!sameTrack(t, state.queue[state.index])) return;
      try { lyrics = await lyricsRequest(t); break; } catch (e) { if (e.status === 404) break; }
    }
    if (!sameTrack(t, state.queue[state.index])) return;
    applyLyrics(lyrics);
  }
  prefetchLyrics();
  if (lyrics && !lyrics.instrumental && (lyrics.sync !== "word" || lyrics.approximate)) {
    // Le serveur finit sa recherche en arrière-plan (mot par mot, par
    // exemple) : on revérifie tôt, puis plus tard.
    for (const delay of [3000, 10000, 30000]) {
      await new Promise((r) => setTimeout(r, delay));
      if (!sameTrack(t, state.queue[state.index])) return;
      const better = await api(`/lyrics?${lyricsQuery(t)}`).catch(() => null);
      if (better && lyricsRank(better) > lyricsRank(state.lyrics)) {
        lyricsCachePut(t, better);
        if (sameTrack(t, state.queue[state.index])) applyLyrics(better);
        return;
      }
    }
  }
}

function applyLyrics(lyrics) {
  const lines = lyrics?.lines || [];
  const synced = !!lyrics?.synced;
  const pace = synced ? lyricsPace(lines) : 0.085;
  if (synced) lines.forEach((l, i) => { if (l.text) l.timed = timedWords(l, nextLyricTime(lines, i), pace); });
  state.lyrics = {
    lines, synced, instrumental: !!lyrics?.instrumental,
    sync: lyrics?.sync || (synced ? "line" : "none"), source: lyrics?.source || null,
    approximate: !!lyrics?.approximate,
  };
  state.lastLyric = -1;
  if (lyricsShown()) renderLyrics();
  npSubs.sync();
}

// ── Crédits et artistes en featuring ─────────────────────────────────────

const creditsCache = new Map();

/** Crédits d'un titre (mis en cache). `full` : avec label, compositeurs, producteurs… (plus lent). */
async function loadCredits(t, full = false) {
  const key = `${trackKey(t)}${full ? ":full" : ""}`;
  if (!creditsCache.has(key)) {
    creditsCache.set(key, api(`/tracks/${encodeURIComponent(t.source)}/${encodeURIComponent(t.source_id)}/credits${full ? "" : "?details=false"}`)
      .catch(() => { creditsCache.delete(key); return null; }));
  }
  return creditsCache.get(key);
}

/** Écran verrouillé et centre de contrôle : titre, artiste avec ses invités, pochette. Une fiche neuve à chaque fois :
    changer seulement `artist` dans l'ancienne ne met pas à jour l'écran verrouillé de l'iPhone. */
function setMediaMeta(t) {
  if (!("mediaSession" in navigator)) return;
  navigator.mediaSession.metadata = new MediaMetadata({
    title: t.title, artist: artistsText(t), album: t.album || "",
    artwork: t.cover_url ? [{ src: big(t.cover_url, 512), sizes: "512x512", type: "image/jpeg" }] : [],
  });
}

/** Les résultats de recherche ne donnent que l'artiste principal : à chaque lecture, on va chercher les invités. */
async function loadFeats(t) {
  if (t.artists?.length || !["deezer", "spotify"].includes(t.source)) return;
  const data = await loadCredits(t);
  if (!data?.artists?.length) return;
  t.artists = data.artists;
  if (!sameTrack(t, state.queue[state.index]) || !featuredOf(t).length) return;
  renderTopbar();
  if (state.npOpen) renderNowPlaying();
  setMediaMeta(t);
  document.title = `${t.title} · ${artistsText(t)}`;
}

const MONTHS = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];
function dateLabel(d) {
  const m = /^(\d{4})(?:-(\d{2})(?:-(\d{2}))?)?$/.exec(d || "");
  if (!m) return d || "";
  return [m[3] && +m[3], m[2] && MONTHS[+m[2] - 1], m[1]].filter(Boolean).join(" ");
}

function creditsHTML(t, d) {
  const row = (label, value) => value ? `<div class="cr"><span class="cl">${esc(label)}</span><span class="cv">${value}</span></div>` : "";
  const artistLink = (a) => a.source_id ? `<button class="link" data-credit-artist="${esc(artistSrc(t))}/${esc(a.source_id)}">${esc(a.name)}</button>` : esc(a.name);
  // Compositeurs, producteurs… : un clic lance une recherche sur leur nom.
  const nameLink = (n) => `<button class="link" data-credit-search="${esc(n)}">${esc(n)}</button>`;
  const artists = d?.artists?.length ? d.artists : [{ name: t.artist, source_id: t.artist_source_id, role: "main" }];
  const main = artists.filter((a) => a.role !== "featured"), feats = artists.filter((a) => a.role === "featured");
  const written = d?.credits || [];
  const disc = d?.disc_number && d?.track_number ? `Disque ${d.disc_number} · piste ${d.track_number}` : "";
  const rows = [
    row(main.length > 1 ? "Artistes" : "Artiste", main.map(artistLink).join(", ")),
    row("Featuring", feats.map(artistLink).join(", ")),
    ...written.map((c) => row(c.role, c.names.map(nameLink).join(", "))),
    row("Album", [t.album && esc(t.album), disc && esc(disc)].filter(Boolean).join(" · ")),
    row("Label", esc(d?.label || "")),
    row("Sortie", esc(dateLabel(d?.release_date))),
    row("Genres", (d?.genres || []).map(esc).join(", ")),
    row("Durée", d?.duration_seconds ? fmt(d.duration_seconds) : ""),
    row("ISRC", esc(d?.isrc || "")),
  ].join("");
  return `<h3 class="cr-title">${esc(t.title)}</h3>${rows}${written.length ? "" : `<p class="cr-none">Compositeurs et producteurs : pas encore connus pour ce titre.</p>`}`;
}

function bindCredits(root) {
  $$("[data-credit-search]", root).forEach((b) => (b.onclick = () => {
    root.closest(".sheet-wrap")?.close?.();
    closeNowPlaying();
    go(`#/search/${encodeURIComponent(b.dataset.creditSearch)}`);
  }));
  $$("[data-credit-artist]", root).forEach((b) => (b.onclick = () => {
    root.closest(".sheet-wrap")?.close?.();
    closeNowPlaying();
    go(`#/artist/${b.dataset.creditArtist}`);
  }));
}

/** Onglet « Crédits » du tiroir et du lecteur (titre en cours). */
async function renderCredits() {
  const t = state.queue[state.index];
  if (!t || !panelBox() || panelTab() !== "credits") return;
  panelBox().innerHTML = `<div class="credits"><p class="none">Chargement des crédits…</p></div>`;
  const data = await loadCredits(t, true);
  const box = panelBox();
  if (!box || panelTab() !== "credits" || !sameTrack(t, state.queue[state.index])) return;
  box.innerHTML = `<div class="credits">${creditsHTML(t, data)}</div>`;
  bindCredits(box);
}

/** Crédits de n'importe quel titre, dans une feuille (menu « ⋯ »). */
async function creditsSheet(t) {
  const wrap = openSheet(`<div class="credits light"><p class="none">Chargement des crédits…</p></div>`);
  const data = await loadCredits(t, true);
  const body = $(".credits", wrap);
  if (!body) return;
  body.innerHTML = creditsHTML(t, data);
  bindCredits(body);
}

/** Décalage des paroles d'un titre, en secondes (positif : paroles plus tôt) — gardé par titre sur cet appareil. */
const lyricsOffset = (t) => Number(store.get(`sona.lyrOffset.${trackKey(t)}`)) || 0;
function setLyricsOffset(t, value) {
  const v = Math.round(Math.max(-10, Math.min(10, value)) * 10) / 10;
  store.set(`sona.lyrOffset.${trackKey(t)}`, v ? String(v) : null);
  pushPref("lyr_offsets");
}
const shownOffset = (t) => (npSubs.panel() ? npSubs.offset(t) : lyricsOffset(t));
const offsetLabel = (v) => `${v > 0 ? "+" : v < 0 ? "−" : ""}${Math.abs(v).toFixed(1).replace(".", ",")} s`;

function renderLyrics() {
  const box = panelBox();
  // Seulement dans l'onglet « Paroles » (ou par-dessus le clip) : jamais par-dessus les crédits ou la file.
  if (!box || !lyricsShown()) return;
  const ly = state.lyrics;
  if (!ly) { box.innerHTML = `<div class="lyrics"><p class="none">Chargement des paroles…</p></div>`; return; }
  const cur = state.queue[state.index];
  if (!ly.lines.length) {
    box.innerHTML = `<div class="lyrics"><p class="none">${ly.instrumental ? `${icons.note} Instrumental` : "Pas encore de paroles pour ce titre."}</p>${ly.instrumental ? "" : `<p class="lyr-later">Sona les recherche de nouveau d'elle-même, régulièrement.</p><button class="chip" data-lyr-manual>Chercher avec un autre titre…</button>`}</div>`;
    const manual = $("[data-lyr-manual]", box);
    if (manual) manual.onclick = () => lyricsManualSheet();
    return;
  }
  const tools = cur ? `<div class="lyr-tools">${ly.synced ? `<span class="lyr-off" title="Paroles décalées ? Avance ou retarde-les">
      <button data-lyr-off="-0.1" aria-label="Retarder les paroles">−</button>
      <span class="lyr-val" id="lyr-val">${offsetLabel(shownOffset(cur))}</span><button data-lyr-off="0.1" aria-label="Avancer les paroles">+</button></span>` : ""}
      <button data-lyr-more title="Traduction, romanisation, partage" aria-label="Affichage des paroles et partage">${icons.more}</button></div>` : "";
  // Ligne en cours remplie mot par mot (un <span> par mot) ; pause
  // instrumentale (ligne vide) : trois points qui s'allument.
  const line = (l, i) => {
    if (ly.synced && !l.text) return `<p data-l="${i}" class="gap" aria-hidden="true"><i style="--k:0"></i><i style="--k:1"></i><i style="--k:2"></i></p>`;
    if (ly.synced && l.timed?.length) {
      const word = (w, k) => `<span class="w${w.held ? " held" : ""}" data-k="${k}"${w.held ? ` style="--m:${(0.022 * [...w.text.trim()].length).toFixed(2)}"` : ""}>${w.held ? heldLetters(w.text) : esc(w.text)}</span>${w.held ? esc(w.text.slice(w.text.trimEnd().length)) : ""}`;
      const main = l.timed.map((w, k) => (w.back ? "" : word(w, k))).join("");
      const backs = l.timed.map((w, k) => (w.back ? word(w, k) : "")).join("");
      return `<p data-l="${i}">${main}${backs ? `<span class="bk">${backs}</span>` : ""}</p>`;
    }
    return `<p data-l="${i}">${l.text ? esc(l.text) : icons.note}</p>`;
  };
  const foot = `<div class="lyr-foot">${esc(lyricsSourceLabel(ly))}</div>`;
  box.innerHTML = `${tools}<div class="lyrics ${ly.synced ? "" : "plain"}" id="lyr">${ly.lines.map(line).join("")}${foot}</div>`;
  state.lyrFree = false;
  state.scrollLine = -1;
  cancelAnimationFrame(lyrScroll.raf);
  // Apparition en cascade des premières lignes (Apple Musique) : --i règle le délai.
  $$("#lyr p", box).forEach((p, i) => p.style.setProperty("--i", Math.min(i, 14)));
  if (ly.synced) {
    // Défilement libre : dès que le doigt (ou la molette) touche les paroles,
    // le flou part et la vue ne bouge plus toute seule, même quand la ligne
    // change. Quand l'utilisateur lâche et que l'élan s'arrête, tout revient
    // et la vue se recentre en douceur.
    const lyr = $("#lyr", box);
    let touching = false, timer = 0;
    const hold = () => { state.lyrFree = true; cancelAnimationFrame(lyrScroll.raf); lyricsWaveCancel(lyr); lyr.classList.add("free"); clearTimeout(timer); };
    const release = () => {
      clearTimeout(timer);
      timer = setTimeout(() => { state.lyrFree = false; lyr.classList.remove("free"); syncLyrics(true, true); }, 1600);
    };
    lyr.addEventListener("touchstart", () => { touching = true; hold(); }, { passive: true });
    lyr.addEventListener("touchend", () => { touching = false; release(); }, { passive: true });
    lyr.addEventListener("touchcancel", () => { touching = false; release(); }, { passive: true });
    lyr.addEventListener("wheel", () => { hold(); release(); }, { passive: true });
    lyr.addEventListener("scroll", () => { if (state.lyrFree && !touching) release(); }, { passive: true });
    $$("[data-l]", box).forEach((p) => (p.onclick = () => {
      const time = ly.lines[+p.dataset.l].time;
      if (time != null && !partyGuest()) { audio.currentTime = Math.max(0, time - lyricsOffset(cur)); if (audio.paused) audio.play(); }
    }));
    // Décalage fin : 0,1 s par appui, et en continu (de plus en plus vite) en
    // restant appuyé.
    $$("[data-lyr-off]", box).forEach((b) => {
      const step = () => {
        // Par-dessus un clip, c'est le décalage du clip (il a parfois une intro) qui bouge : le titre, lui, ne change pas.
        if (npSubs.panel()) npSubs.shift(Number(b.dataset.lyrOff)); else setLyricsOffset(cur, lyricsOffset(cur) + Number(b.dataset.lyrOff));
        const val = $("#lyr-val", box);
        if (val) val.textContent = offsetLabel(shownOffset(cur));
        syncLyrics(true);
      };
      let timer = 0, repeat = 0;
      const stop = () => { clearTimeout(timer); clearInterval(repeat); };
      b.onpointerdown = (e) => {
        e.preventDefault();
        step(); stop();
        timer = setTimeout(() => { repeat = setInterval(step, 90); }, 450);
      };
      b.onpointerup = b.onpointerleave = b.onpointercancel = stop;
      b.onclick = (e) => { if (e.detail === 0) step(); }; // clavier
    });
  }
  $("[data-lyr-more]", box).onclick = () => lyricsSheet();
  lyricsAlt.paint(box);
  state.lastLyric = -1;
  syncLyrics(true);
}

// Remplissage mot par mot de la ligne en cours, à chaque image (60 i/s au
// plus, et rien quand la page est cachée : le navigateur suspend alors
// requestAnimationFrame). S'arrête en pause ou paroles fermées ; `syncLyrics`
// le relance à la reprise.
let lyricsRaf = 0;
const clamp01 = (x) => Math.max(0, Math.min(1, x));

// Horloge unique des paroles (ligne active ET mots). `audio.currentTime`
// n'avance que par paliers (10 à 250 ms selon le navigateur) : entre deux
// paliers on l'extrapole avec l'horloge haute résolution, pour un remplissage
// fluide et exactement calé sur la musique. `LYRICS_LEAD` compense l'avance du
// ressenti sur le son ; le décalage réglé pour le titre s'ajoute.
const LYRICS_LEAD = 0.08;
const reduceLyricsMotion = matchMedia("(prefers-reduced-motion: reduce)");
const lyricsClockState = { ct: -1, at: 0, est: 0, perf: 0, val: 0 };
function lyricsClock() {
  const s = lyricsClockState;
  const perf = performance.now();
  if (perf - s.perf < 2) return s.val; // déjà calculée pour cette image
  const ct = audio.currentTime;
  if (ct !== s.ct) { s.ct = ct; s.at = perf; }
  const rate = audio.playbackRate || 1;
  // Pause, saut ou tampon vide : l'horloge suit `currentTime` sans extrapoler.
  const frozen = audio.paused || audio.seeking || audio.readyState < 3;
  const raw = ct + (frozen ? 0 : Math.min(0.3, (perf - s.at) / 1000) * rate);
  const dt = Math.min(0.2, (perf - s.perf) / 1000);
  s.perf = perf;
  // Estimation lissée : elle avance à la vitesse de lecture et se recale
  // doucement sur la mesure, au lieu de sauter à chaque palier de
  // `currentTime` (ni avance, ni retard qui oscille). Un vrai saut (> 0,4 s)
  // la recale d'un coup.
  if (frozen || Math.abs(raw - s.est - dt * rate) > 0.4) s.est = raw;
  else s.est += dt * rate + (raw - s.est - dt * rate) * 0.25;
  const cur = state.queue[state.index];
  s.val = s.est + LYRICS_LEAD + lyricsLatency() + (cur ? lyricsOffset(cur) + npSubs.panelOffset(cur) : 0);
  return s.val;
}

/** Retard propre à l'appareil : le décalage global réglé dans Apparence (casque
 * Bluetooth, enceinte…) et, quand le navigateur le connaît, la latence de sortie audio. */
const lyricsLatency = () => (Number(look.lyrOffset) || 0) + Math.min(0.4, Number(sing.ctx?.outputLatency) || 0);

// Défilement automatique : un mouvement amorti de ~0,6 s, qui repart de là où il
// est (le `smooth` natif, lui, saccade et redémarre à chaque ligne). Il part un
// peu AVANT la ligne chantée (LYRICS_SCROLL_LEAD) pour arriver pile quand elle
// commence, comme dans Apple Musique. Il s'arrête dès que l'utilisateur touche.
const LYRICS_SCROLL_LEAD = 0.28;
const lyrScroll = { raf: 0 };
const lyrWaveOK = typeof CSS !== "undefined" && !!CSS.supports && CSS.supports("translate", "0 0") && typeof Element.prototype.animate === "function";
/** Défilement doux d'un seul bloc : secours (navigateur ancien) et grands sauts. */
function lyricsScrollAnimate(box, top) {
  const from = box.scrollTop, delta = top - from;
  if (Math.abs(delta) < 1) return;
  const dur = Math.max(520, Math.min(980, 420 + Math.abs(delta) * 0.5));
  const t0 = performance.now();
  const step = (now) => {
    const p = clamp01((now - t0) / dur);
    box.scrollTop = from + delta * (1 - Math.pow(1 - p, 4));
    lyrScroll.raf = p < 1 ? requestAnimationFrame(step) : 0;
  };
  lyrScroll.raf = requestAnimationFrame(step);
}
const lyricsWaveCancel = (box) => box.getAnimations({ subtree: true }).forEach((a) => { if (a.id === "lyr-wave") a.cancel(); });
/** Changement de ligne : le défilement est fait d'un coup, puis chaque ligne visible
 * revient à sa place en glissant (technique « FLIP »), les lignes du dessous un peu
 * après celles du dessus : une vague, comme dans Apple Musique. Si une vague est déjà
 * en cours, chaque ligne repart de sa position du moment : aucun à-coup. */
function lyricsWave(box, top, delta, anchor) {
  const h = box.clientHeight, before = box.scrollTop;
  const live = [];
  box.querySelectorAll("p").forEach((p, i) => {
    const y = p.offsetTop - before;
    if (y + p.offsetHeight < -h * 0.35 || y > h * 1.35) return; // hors écran : pas animée
    live.push([p, i, parseFloat((getComputedStyle(p).translate || "").split(" ")[1]) || 0]);
  });
  lyricsWaveCancel(box);
  box.scrollTop = top;
  const a = Number.isInteger(anchor) ? anchor : state.lastLyric;
  for (const [p, i, current] of live) {
    const delay = i > a ? Math.min(i - a, 6) * 34 : 0;
    const anim = p.animate([{ translate: `0 ${current + delta}px` }, { translate: "0 0" }],
      { duration: 820, delay, easing: "cubic-bezier(.22, .9, .26, 1)", fill: "backwards" });
    anim.id = "lyr-wave";
  }
}
function lyricsScrollTo(box, top, instant, anchor) {
  cancelAnimationFrame(lyrScroll.raf);
  lyrScroll.raf = 0;
  top = Math.max(0, Math.min(box.scrollHeight - box.clientHeight, top));
  const delta = top - box.scrollTop;
  if (instant || reduceLyricsMotion.matches) { lyricsWaveCancel(box); box.scrollTop = top; return; }
  if (Math.abs(delta) < 1) return;
  if (!lyrWaveOK || Math.abs(delta) > box.clientHeight * 1.1) { lyricsWaveCancel(box); lyricsScrollAnimate(box, top); return; }
  lyricsWave(box, top, delta, anchor);
}
/** Position de défilement qui place la ligne `el` à ~36 % de la hauteur (une
 * ligne très longue est alignée plus haut pour qu'elle tienne). */
const lyricsScrollTarget = (box, el) => el.offsetTop - box.clientHeight * (el.offsetHeight > box.clientHeight * 0.4 ? 0.16 : 0.36);
function lyricsFollow(box, index, instant) {
  if (state.lyrFree || !look.lyrAuto) return;
  state.scrollLine = index;
  const el = box.querySelector(`[data-l="${index}"]`) || box.querySelector("p");
  if (el) lyricsScrollTo(box, lyricsScrollTarget(box, el), instant, index);
}

// Deux recherches par image (ligne active et prochaine ligne à centrer). Les paroles sont
// remplacées d'un bloc par applyLyrics. Conserver les indices d'origine des lignes horodatées.
const lyricTimelines = new WeakMap();
function lyricsActiveIndex(lines, now) {
  let timeline = lyricTimelines.get(lines);
  if (!timeline) {
    timeline = [];
    let at = -Infinity;
    for (let i = 0; i < lines.length; i++) {
      if (lines[i].time == null) continue;
      // Comme le parcours linéaire, ne jamais franchir une ligne encore à venir.
      at = Math.max(at, lines[i].time);
      timeline.push({ at, i });
    }
    lyricTimelines.set(lines, timeline);
  }
  let lo = 0, hi = timeline.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (timeline[mid].at <= now) lo = mid + 1; else hi = mid;
  }
  return lo ? timeline[lo - 1].i : -1;
}

function lyricsFrame() {
  lyricsRaf = 0;
  const ly = state.lyrics;
  if (!lyricsShown() || !ly?.synced || audio.paused) return;
  const box = panelBox()?.querySelector("#lyr");
  if (!box) return;
  lyricsRaf = requestAnimationFrame(lyricsFrame);
  const now = lyricsClock();
  // Le changement de ligne suit la même horloge que les mots (60 i/s, pas
  // seulement aux ~4 `timeupdate` par seconde).
  if (lyricsActiveIndex(ly.lines, now) !== state.lastLyric) syncLyrics();
  // Le défilement, lui, part un peu avant : il arrive quand la ligne commence.
  if (!state.lyrFree && look.lyrAuto) {
    const ahead = lyricsActiveIndex(ly.lines, now + LYRICS_SCROLL_LEAD);
    if (ahead >= 0 && ahead !== state.scrollLine) lyricsFollow(box, ahead, false);
  }
  const i = state.lastLyric;
  const line = ly.lines[i];
  const p = line ? box.querySelector(`[data-l="${i}"]`) : null;
  if (p && line.timed?.length) {
    // Les mots dans l'ordre du chant (les backs sont rangés à part dans le DOM).
    if (!p._w) { p._w = []; p.querySelectorAll("[data-k]").forEach((el) => { p._w[+el.dataset.k] = el; }); }
    const spans = p._w;
    line.timed.forEach((w, k) => {
      const s = spans[k];
      if (!s) return;
      const progress = clamp01((now - w.start) / (w.end - w.start));
      const changed = s._progress !== progress;
      if (changed) {
        s._progress = progress;
        s.style.setProperty("--p", progress.toFixed(3));
      }
      if (w.held && changed) {
        // Les lettres s'allument l'une après l'autre sur toute la note et
        // se soulèvent à tour de rôle, comme une vague portée par la voix.
        // Un seul balayage continu sur tout le mot : la lettre j se remplit
        // pendant que le front passe.
        const n = s.children.length;
        for (let j = 0; j < n; j++) s.children[j].style.setProperty("--p", clamp01(progress * n - j).toFixed(3));
      }
      if (reduceLyricsMotion.matches) return;
      // Un mot tenu longtemps grossit et s'illumine (--e), puis retombe en
      // douceur une fois fini. Rien ne rebondit.
      const dur = w.end - w.start;
      const rise = clamp01((now - w.start) / Math.min(0.35, dur * 0.6));
      const fall = now > w.end ? clamp01(1 - (now - w.end) / 0.4) : 1;
      const g = rise * rise * (3 - 2 * rise) * fall;
      const emphasis = g * clamp01((dur - 0.5) / 0.6);
      if (s._emphasis !== emphasis) {
        s._emphasis = emphasis;
        s.style.setProperty("--e", emphasis.toFixed(3));
      }
    });
  } else if (p?.classList.contains("gap")) {
    const end = nextLyricTime(ly.lines, i) ?? line.time + 4;
    p.style.setProperty("--p", clamp01((now - line.time) / Math.max(0.1, end - line.time)).toFixed(3));
  }
}

// `smooth` : recentrage animé même quand `force` (reprise après un défilement
// libre de l'utilisateur).
function syncLyrics(force, smooth) {
  if (!lyricsShown() || !state.lyrics?.synced) return;
  if (!lyricsRaf && !audio.paused) lyricsRaf = requestAnimationFrame(lyricsFrame);
  const lines = state.lyrics.lines;
  const active = lyricsActiveIndex(lines, lyricsClock());
  if (active === state.lastLyric && !force) return;
  state.lastLyric = active;
  const box = panelBox()?.querySelector("#lyr");
  if (!box) return;
  $$("p", box).forEach((p, i) => {
    p.classList.toggle("on", i === active);
    p.classList.toggle("near", Math.abs(i - active) === 1);
    const distance = String(Math.min(4, Math.abs(i - Math.max(active, 0))));
    if (p.dataset.d !== distance) p.dataset.d = distance;
  });
  // Pas de recentrage tant que l'utilisateur fait défiler les paroles ; et si le
  // défilement est déjà parti vers cette ligne (anticipation), on ne le relance pas.
  if (force || state.scrollLine !== active) lyricsFollow(box, Math.max(0, active), !!force && !smooth);
}

// ── Karaoké (voix / instru séparées par IA sur le serveur) ───────────────
// Même principe que l'app : les deux pistes jouent ensemble, calées, et le
// curseur « Voix » ne règle que le volume de la voix (0 % : instru seule ;
// 100 % : titre normal, le mode se coupe). Elles passent par le Web Audio
// du navigateur, décodées en entier : aucun décalage possible entre elles.
// La balise <audio> continue de jouer le titre, muette, et sert d'horloge :
// progression, paroles, fin du titre, Relais marchent comme avant.
// En attendant que la séparation soit prête, le titre joue normalement.

const sing = {
  on: false,
  level: Math.min(0.95, Math.max(0, +(store.get("sona.vocal") ?? 0) || 0)),
  track: null, gen: 0, status: "", quality: null,
  ctx: null, buffers: null, playing: null, dragging: false,
};

const singShownLevel = () => (sing.on ? sing.level : 1);
// Courbe au carré, comme l'app : 50 % ≈ voix 12 dB plus bas.
const vocalGainOf = (level) => level * level;

function setSing(on, render = true) {
  if (on === sing.on) return;
  sing.on = on;
  if (on) {
    // Créé pendant le clic : le navigateur n'autorise le son qu'après un geste.
    if (!sing.ctx) { try { sing.ctx = new (window.AudioContext || window.webkitAudioContext)(); } catch {} }
    sing.ctx?.resume?.();
    const t = state.queue[state.index];
    if (t) startSing(t);
  } else {
    stopSing();
  }
  if (render) renderSing();
}

/** Curseur « Voix ». `render: false` pendant le glissé (redessiner le
 * curseur sous le doigt casserait le geste). */
function setVocalLevel(value, render = true) {
  const v = Math.min(1, Math.max(0, value));
  if (v >= 0.99) { setSing(false, render); return; }
  sing.level = v;
  store.set("sona.vocal", String(v));
  if (!sing.on) setSing(true, render);
  if (sing.playing) sing.playing.vocals.gain.setTargetAtTime(vocalGainOf(v), sing.ctx.currentTime, 0.03);
  if (render) renderSing();
}

function singTrackChanged(t) {
  if (!sing.on) return;
  startSing(t);
}

function stopSing() {
  // Titres « à venir » demandés au serveur : plus utiles.
  if (sing.on === false && sing.track) api("/karaoke/prepare", { method: "POST", body: JSON.stringify({ tracks: [] }) }).catch(() => {});
  sing.gen++;
  stopStems();
  sing.buffers = null;
  sing.quality = null;
  sing.status = "";
  audio.muted = false;
}

function startSing(t) {
  stopSing();
  sing.track = t;
  const gen = sing.gen;
  followSeparation(t, gen);
  // Titres suivants : séparés d'avance par le serveur.
  const upcoming = state.queue.slice(state.index + 1, state.index + 4).map((x) => ({ source: x.source, source_id: x.source_id }));
  if (upcoming.length) api("/karaoke/prepare", { method: "POST", body: JSON.stringify({ tracks: upcoming }) }).catch(() => {});
}

const karaokePath = (t) => `/karaoke/${encodeURIComponent(t.source)}/${encodeURIComponent(t.source_id)}`;

/** Suit la séparation : pistes rapides dès qu'elles sont prêtes, puis les
 * fines quand la seconde passe est finie. */
async function followSeparation(t, gen) {
  let requested = false;
  let withoutRefine = 0;
  while (sing.gen === gen) {
    let st = null;
    try {
      st = requested ? await api(karaokePath(t)) : await api(karaokePath(t), { method: "POST" });
      requested = true;
    } catch (e) {
      // Refus définitif (fichier perso, compte invité, trop de demandes) : dit une fois, sans réessayer en boucle.
      if ([400, 403, 404, 429].includes(e.status) && sing.gen === gen) { sing.status = e.message; renderSing(); return; }
    }
    if (sing.gen !== gen) return;
    if (st?.status === "ready") {
      const quality = st.quality || "hq";
      if (sing.quality === "hq") return;
      if (sing.quality === quality) {
        if (st.refining) {
          withoutRefine = 0;
          sing.status = st.refining.status === "running" ? `Affinage de la séparation… ${Math.round((st.refining.progress || 0) * 100)} %` : "";
        } else if (++withoutRefine >= 3) { sing.status = ""; renderSing(); return; }
      } else {
        if (!sing.quality) { sing.status = "Chargement des pistes…"; renderSing(); }
        const ok = await loadStems(t, quality, gen);
        if (sing.gen !== gen) return;
        if (!ok) { if (!sing.quality) sing.status = "Pistes séparées illisibles"; renderSing(); return; }
        sing.status = "";
        if (quality === "hq") { renderSing(); return; }
      }
    } else if (st?.status === "failed") {
      if (!sing.quality) sing.status = "Séparation impossible pour ce titre";
      renderSing();
      return;
    } else if (st?.status === "running") {
      sing.status = `Séparation en cours… ${Math.round((st.progress || 0) * 100)} %`;
    } else if (st?.status === "queued") {
      sing.status = st.ahead ? `Séparation en attente (${st.ahead} avant)` : "Séparation en cours…";
    } else if (st?.status === "absent") {
      requested = false;
    }
    renderSing();
    await new Promise((r) => setTimeout(r, sing.quality ? 8000 : 4000));
  }
}

async function loadStems(t, quality, gen) {
  if (!sing.ctx) { try { sing.ctx = new (window.AudioContext || window.webkitAudioContext)(); } catch { return false; } }
  try {
    const [vocals, instrumental] = await Promise.all(["vocals", "instrumental"].map(async (stem) => {
      const res = await fetch(`${BASE}/stream/${encodeURIComponent(t.source)}/${encodeURIComponent(t.source_id)}/karaoke/${stem}?quality=${quality}`, {
        headers: { Authorization: `Bearer ${token}` },
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      return sing.ctx.decodeAudioData(await res.arrayBuffer());
    }));
    if (sing.gen !== gen || !sameTrack(t, state.queue[state.index])) return false;
    sing.buffers = { vocals, instrumental };
    sing.quality = quality;
    audio.muted = true;
    startStems(0.08);
    return true;
  } catch {
    return false;
  }
}

/** (Re)lance les deux pistes calées sur la position de la balise <audio>.
 * `fade` : montée du son (s), pour une bascule sans clic. */
function startStems(fade = 0.02) {
  const previous = sing.playing;
  sing.playing = null;
  if (!sing.buffers || !sing.ctx || audio.paused) { stopNodes(previous); return; }
  const ctx = sing.ctx;
  ctx.resume?.();
  const at = ctx.currentTime + 0.05;
  const offset = audio.currentTime + 0.05;
  if (offset >= sing.buffers.instrumental.duration) { stopNodes(previous); return; }
  const master = ctx.createGain();
  master.gain.setValueAtTime(0, at);
  master.gain.linearRampToValueAtTime(audio.volume, at + fade);
  master.connect(ctx.destination);
  const vocalsGain = ctx.createGain();
  vocalsGain.gain.value = vocalGainOf(sing.level);
  vocalsGain.connect(master);
  const sources = ["instrumental", "vocals"].map((stem) => {
    const src = ctx.createBufferSource();
    src.buffer = sing.buffers[stem];
    src.connect(stem === "vocals" ? vocalsGain : master);
    src.start(at, offset);
    return src;
  });
  // L'ancienne lecture s'efface pendant que la nouvelle monte.
  if (previous) {
    previous.master.gain.setValueAtTime(previous.master.gain.value, at);
    previous.master.gain.linearRampToValueAtTime(0, at + fade);
    previous.sources.forEach((src) => { try { src.stop(at + fade + 0.02); } catch {} });
  }
  sing.playing = { sources, master, vocals: vocalsGain, at, offset };
}

function stopNodes(playing) {
  if (!playing) return;
  playing.sources.forEach((src) => { try { src.stop(); } catch {} });
  try { playing.master.disconnect(); } catch {}
}

function stopStems() {
  stopNodes(sing.playing);
  sing.playing = null;
}

/** Les pistes dérivent-elles de la balise <audio> (horloges différentes) ? */
function checkStemsDrift() {
  const p = sing.playing;
  if (!p || audio.paused) return;
  const now = sing.ctx.currentTime;
  if (now < p.at) return;
  const expected = p.offset + (now - p.at);
  if (Math.abs(expected - audio.currentTime) > 0.08) startStems();
}

function renderSing() {
  const box = $("#np-sing");
  if (!box) return;
  if (sing.dragging && $("#np-voice", box)) {
    // Glissé en cours : seulement l'état, pas le curseur.
    const status = $(".np-sing-status", box);
    if (status) status.textContent = sing.status;
    return;
  }
  // Ordinateur : tant que le karaoké est coupé, une simple pastille ; le panneau (curseur, préréglages) apparaît à l'activation.
  const compact = !isMobile() && !sing.on;
  box.classList.toggle("compact", compact);
  if (compact) {
    box.innerHTML = `<button class="np-chip" data-sing="toggle" title="Chante : voix séparée par IA">${icons.mic}<span>Karaoké</span></button>`;
    $("[data-sing=toggle]", box).onclick = () => setSing(true);
    return;
  }
  const level = singShownLevel();
  const pct = Math.round(level * 100);
  const hint = sing.on && !sing.quality && !sing.status ? "Voix normale en attendant la séparation" : "";
  box.innerHTML = `
    <button class="tbtn ${sing.on ? "on" : ""}" data-sing="toggle" title="Chante : voix séparée par IA">${icons.mic}</button>
    <div class="np-sing-body">
      <div class="np-sing-head"><span>Voix</span><span>${pct} %</span></div>
      <input type="range" class="slider" id="np-voice" min="0" max="100" value="${pct}" style="--p:${pct}%" aria-label="Volume de la voix">
      <div class="np-sing-presets">
        ${[["Instru", 0], ["En fond", 0.35], ["Normal", 1]].map(([label, v]) =>
          `<button class="${Math.abs(level - v) < 0.03 ? "on" : ""}" data-preset="${v}">${label}</button>`).join("")}
        ${sing.on ? `<button class="clear" data-sing="clear" title="Vider la file d'attente de séparation du serveur">Vider la file</button>` : ""}
      </div>
      <div class="np-sing-status">${esc(sing.status || hint)}</div>
    </div>`;
  $$("[data-preset]", box).forEach((b) => (b.onclick = () => setVocalLevel(+b.dataset.preset)));
  const clear = $("[data-sing=clear]", box);
  if (clear) clear.onclick = async () => {
    try {
      const res = await api("/karaoke/queue", { method: "DELETE" });
      toast(res.removed ? `File de séparation vidée (${res.removed})` : "La file de séparation était déjà vide");
    } catch (e) { toast(e.message); }
  };
  $("[data-sing=toggle]", box).onclick = () => setSing(!sing.on);
  const slider = $("#np-voice", box);
  slider.oninput = () => {
    slider.style.setProperty("--p", `${slider.value}%`);
    $(".np-sing-head span:last-child", box).textContent = `${slider.value} %`;
    setVocalLevel(+slider.value / 100, false);
    $("[data-sing=toggle]", box).classList.toggle("on", sing.on);
  };
  slider.onpointerdown = () => { sing.dragging = true; };
  slider.onchange = () => { sing.dragging = false; renderSing(); };
}

audio.addEventListener("play", () => { if (sing.buffers) startStems(0.05); });
// Fond vivant du lecteur : il s'arrête en pause, repart avec la musique.
audio.addEventListener("play", () => livingBg.sync());
audio.addEventListener("pause", stopStems);
audio.addEventListener("seeked", () => { if (sing.buffers) startStems(0.03); });
audio.addEventListener("timeupdate", checkStemsDrift);
audio.addEventListener("volumechange", () => {
  if (sing.playing) sing.playing.master.gain.setTargetAtTime(audio.volume, sing.ctx.currentTime, 0.02);
});

// ── Volume : réglage fin, préréglages, mode vocal ────────────────────────
// Le curseur suit l'oreille : volume réel = position², d'où beaucoup de
// finesse dans les volumes bas (en vocal, la nuit). Préréglages modifiables,
// et sur PC le « mode vocal » : quand une app (Discord…) prend le micro,
// Sona passe sur « En vocal », puis revient au volume d'avant.

const VOL_PRESETS = [
  { id: "voc", label: "En vocal", level: 0.3 },
  { id: "calme", label: "Calme", level: 0.5 },
  { id: "normal", label: "Normal", level: 0.75 },
  { id: "fort", label: "Fort", level: 1 },
];

const vol = {
  level: (() => {
    const saved = Number(store.get("sona.level"));
    if (store.get("sona.level") != null && Number.isFinite(saved)) return Math.max(0, Math.min(1, saved));
    // Ancien réglage (volume réel) : même volume entendu.
    return Math.sqrt(Math.max(0, Math.min(1, +(store.get("sona.volume") ?? 1))));
  })(),
  presets: (() => {
    try {
      const saved = JSON.parse(store.get("sona.volPresets") || "null");
      if (Array.isArray(saved)) return VOL_PRESETS.map((p) => ({ ...p, level: saved.find((s) => s.id === p.id)?.level ?? p.level }));
    } catch {}
    return VOL_PRESETS.map((p) => ({ ...p }));
  })(),
  voice: { active: false, before: null, apps: [] },
};

const volGain = (level = vol.level) => Math.round(level * level * 10000) / 10000;
const volLabel = (level) => `${Math.round(level * 100)} %`;
const volIcon = () => icons.speaker;

/** Nouveau volume (0 à 1, position du curseur) : appliqué, affiché, retenu. */
function setVolume(level, { save = true } = {}) {
  vol.level = Math.max(0, Math.min(1, Math.round(level * 1000) / 1000));
  audio.volume = volGain();
  if (save) store.set("sona.level", String(vol.level));
  for (const input of $$("#vol, #np-vol, #vs-range")) {
    if (input.id === "vol" && remoteDevice()) continue;
    input.value = input.id === "vs-range" ? vol.level * 100 : vol.level;
    input.style.setProperty("--p", `${vol.level * 100}%`);
  }
  $$(remoteDevice() ? "#np-vol-pct, #vs-out" : "#vol-pct, #np-vol-pct, #vs-out").forEach((el) => (el.textContent = volLabel(vol.level)));
  $$("[data-vpreset]").forEach((b) => b.classList.toggle("on", Math.abs(presetLevel(b.dataset.vpreset) - vol.level) < 0.005));
  startConnect.now?.();
}

/** Muet / son rétabli (touche M) : le volume d'avant revient, sans toucher au réglage gardé. */
function toggleMute() {
  if (remoteDevice()) return;
  if (vol.level > 0) { vol.muteFrom = vol.level; setVolume(0, { save: false }); toast("Muet"); }
  else { setVolume(vol.muteFrom || 0.75, { save: false }); toast(`Volume · ${volLabel(vol.level)}`); }
}

/** Flèches haut et bas : 5 % par appui, 10 % avec Maj. */
function nudgeVolume(direction, wide) {
  if (remoteDevice()) return;
  setVolume(vol.level + direction * (wide ? 0.1 : 0.05));
  toast(`Volume · ${volLabel(vol.level)}`);
}

const presetLevel = (id) => vol.presets.find((p) => p.id === id)?.level ?? 1;

function applyPreset(id) {
  const preset = vol.presets.find((p) => p.id === id);
  if (!preset) return;
  setVolume(preset.level);
  toast(`Volume « ${preset.label} » · ${volLabel(preset.level)}`);
}

/** Préréglage suivant (raccourci, Stream Deck) : du plus bas au plus fort, puis on recommence. */
function nextPreset() {
  const sorted = [...vol.presets].sort((a, b) => a.level - b.level);
  const nextOne = sorted.find((p) => p.level > vol.level + 0.005) || sorted[0];
  applyPreset(nextOne.id);
  return nextOne;
}

/** Molette sur le curseur : 1 % par cran, 5 % avec Maj ; flèches pareil. */
function bindVolumeWheel(el) {
  if (!el || el.dataset.wheel) return;
  el.dataset.wheel = "1";
  el.addEventListener("wheel", (e) => {
    if (remoteDevice()) return;
    e.preventDefault();
    const step = e.shiftKey ? 0.05 : 0.01;
    setVolume(vol.level + (e.deltaY < 0 || e.deltaX < 0 ? step : -step));
  }, { passive: false });
  const input = $("input", el);
  if (input) input.addEventListener("keydown", (e) => {
    const step = e.shiftKey ? 0.05 : 0.01;
    if (["ArrowUp", "ArrowRight"].includes(e.key)) { e.preventDefault(); setVolume(vol.level + step); }
    if (["ArrowDown", "ArrowLeft"].includes(e.key)) { e.preventDefault(); setVolume(vol.level - step); }
  });
}

/** Fenêtre étroite : les boutons de la barre qui n'y tiennent plus. */
function toolsSheet() {
  const hidden = (sel) => { const b = $(`#topbar [data-act="${sel}"]`); return b && getComputedStyle(b).display === "none"; };
  actionSheet("", [
    hidden("lyrics") && { icon: icons.quote, label: "Paroles", run: () => openNowPlaying("lyrics", true) },
    hidden("queue") && { icon: icons.queue, label: "À suivre", run: () => openNowPlaying("queue", true) },
    hidden("mini") && { icon: icons.miniPlayer, label: "Mini-lecteur", checked: desk.mini, run: () => desktop?.set("mini", !desk.mini) },
    { icon: icons.speaker, label: "Volume et préréglages", sub: volLabel(vol.level), run: volumeSheet },
  ]);
}

/** Ligne de volume du lecteur plein écran. */
function npVolumeRow() {
  return `<div class="np-volume"><button class="tbtn small vol-icon" data-np-vol-sheet title="Volume et préréglages">${volIcon(vol.level)}</button>
    <input type="range" class="slider" id="np-vol" min="0" max="1" step="0.005" value="${vol.level}" style="--p:${vol.level * 100}%" aria-label="Volume">
    <span class="vol-pct" id="np-vol-pct">${volLabel(vol.level)}</span></div>`;
}

function bindNpVolume(np) {
  const input = $("#np-vol", np);
  if (!input) return;
  input.oninput = () => setVolume(+input.value);
  bindVolumeWheel(input.closest(".np-volume"));
  $("[data-np-vol-sheet]", np)?.addEventListener("click", (e) => { e.stopPropagation(); volumeSheet(); });
}

/** Feuille « Volume » : réglage au pour cent près, préréglages, mode vocal. */
async function volumeSheet() {
  const deskSettings = desktop ? await desktop.settings().catch(() => null) : null;
  const wrap = openSheet(`<h2 class="sheet-title">Volume</h2>
    <div class="vs-main">
      <button class="vs-step" data-vstep="-1" aria-label="Moins fort">−</button>
      <input type="range" class="slider" id="vs-range" min="0" max="100" step="0.5" value="${vol.level * 100}" style="--p:${vol.level * 100}%" aria-label="Volume">
      <button class="vs-step" data-vstep="1" aria-label="Plus fort">+</button>
      <output id="vs-out">${volLabel(vol.level)}</output>
    </div>
    <p class="muted vs-hint">Molette ou flèches : 1 % par cran (5 % avec Maj). Le curseur est plus fin dans les volumes bas.</p>
    <h3 class="set-head">Préréglages</h3>
    <div class="vs-presets">${vol.presets.map((p) => `<div class="vs-preset">
      <button class="vs-apply ${Math.abs(p.level - vol.level) < 0.005 ? "on" : ""}" data-vpreset="${p.id}"><b>${esc(p.label)}</b><small data-vplevel="${p.id}">${volLabel(p.level)}</small></button>
      <button class="vs-save" data-vsave="${p.id}" title="Enregistrer le volume actuel pour « ${esc(p.label)} »">${icons.pencil}</button></div>`).join("")}</div>
    <p class="muted vs-hint">${icons.pencil} enregistre le volume actuel dans le préréglage.</p>
    ${deskSettings ? `<div class="set-group">${toggleRow("vs-voice", "Mode vocal automatique",
      "Quand Discord (ou une autre app) utilise ton micro, Sona passe sur « En vocal », puis revient au volume d'avant à la fin de l'appel.", deskSettings.micWatch !== false)}</div>
      ${vol.voice.active ? `<p class="muted vs-hint">${icons.headphones} En vocal en ce moment${vol.voice.apps.length ? ` (${esc(vol.voice.apps.join(", "))})` : ""}.</p>` : ""}` : ""}`);
  const range = $("#vs-range", wrap);
  range.oninput = () => setVolume(+range.value / 100);
  bindVolumeWheel($(".vs-main", wrap));
  $$("[data-vstep]", wrap).forEach((b) => (b.onclick = () => setVolume(vol.level + 0.01 * +b.dataset.vstep)));
  $$("[data-vpreset]", wrap).forEach((b) => (b.onclick = () => { haptic(); applyPreset(b.dataset.vpreset); }));
  $$("[data-vsave]", wrap).forEach((b) => (b.onclick = () => {
    const preset = vol.presets.find((p) => p.id === b.dataset.vsave);
    preset.level = vol.level;
    store.set("sona.volPresets", JSON.stringify(vol.presets.map(({ id, level }) => ({ id, level }))));
    $(`[data-vplevel="${preset.id}"]`, wrap).textContent = volLabel(preset.level);
    setVolume(vol.level);
    toast(`« ${preset.label} » : ${volLabel(preset.level)}`);
  }));
  const voice = $('[data-setting="vs-voice"]', wrap);
  if (voice) voice.onchange = () => desktop.set("micWatch", voice.checked).catch((e) => { voice.checked = !voice.checked; toast(e.message); });
}

/** Micro pris ou rendu par une autre app (PC) : mode vocal. */
function micChanged({ inUse, apps }) {
  vol.voice.apps = apps || [];
  if (inUse && !vol.voice.active) {
    const level = presetLevel("voc");
    vol.voice = { active: true, before: vol.level, apps: vol.voice.apps };
    if (vol.level > level) {
      setVolume(level, { save: false });
      toast(`En vocal${apps?.length ? ` sur ${apps[0]}` : ""} : volume baissé à ${volLabel(level)}`);
    }
  } else if (!inUse && vol.voice.active) {
    const before = vol.voice.before;
    vol.voice = { active: false, before: null, apps: [] };
    if (before != null && before > vol.level) {
      setVolume(before);
      toast(`Fin du vocal : volume rétabli à ${volLabel(before)}`);
    }
  }
}

// ── Reconnaître un titre ─────────────────────────────────────────────────
// Le micro écoute 8 s, le serveur identifie l'extrait (service de Shazam)
// et le retrouve dans Sona ; il est rangé dans la playlist « Entendu dehors ».

/** Téléphones : pas sur Windows (ni l'app, ni le navigateur). */
function canRecognize() {
  return !/Windows/.test(navigator.userAgent) && !!navigator.mediaDevices?.getUserMedia && !!window.MediaRecorder;
}

async function recognizeSheet() {
  let stream;
  try { stream = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false } }); }
  catch { return toast("Autorise le micro pour reconnaître un titre"); }
  const wasPlaying = !audio.paused;
  if (wasPlaying) audio.pause();  // sinon Sona se reconnaît elle-même
  let cancelled = false;
  const wrap = openSheet(`<h2 class="sheet-title">Reconnaître un titre</h2><div class="rec" id="rec">
      <div class="rec-pulse"><span>${icons.wave}</span></div><b id="rec-msg">J'écoute… 8 s</b><small class="muted">Approche-toi de la musique.</small></div>`,
    { onClose: () => { cancelled = true; stream.getTracks().forEach((t) => t.stop()); } });
  const box = $("#rec", wrap);
  const chunks = [];
  const recorder = new MediaRecorder(stream);
  recorder.ondataavailable = (e) => e.data.size && chunks.push(e.data);
  recorder.start();
  for (let left = 7; left >= 0 && !cancelled; left--) {
    await new Promise((r) => setTimeout(r, 1000));
    const msg = $("#rec-msg", wrap);
    if (msg) msg.textContent = `J'écoute… ${left} s`;
  }
  const done = new Promise((r) => (recorder.onstop = r));
  recorder.stop();
  await done;
  stream.getTracks().forEach((t) => t.stop());
  if (cancelled) return;
  box.innerHTML = `<span class="spinner"></span><b>Recherche du titre…</b>`;
  try {
    const blob = new Blob(chunks, { type: recorder.mimeType || "audio/webm" });
    const res = await fetch(`${BASE}/recognize`, { method: "POST", headers: { Authorization: `Bearer ${token}`, "Content-Type": blob.type }, body: blob });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(data.detail || `Erreur ${res.status}`);
    if (!data.found) {
      box.innerHTML = `<b>Titre non reconnu</b><small class="muted">Rapproche-toi de la musique et réessaie.</small><button class="btn" data-rec-again>Réessayer</button>`;
    } else {
      const f = data.found, t = data.track;
      box.innerHTML = `<img class="rec-art" src="${esc(f.cover_url || t?.cover_url || "")}" alt=""><b class="rec-title">${esc(f.title)}</b><span class="muted">${esc(f.artist)}</span>
        ${t ? `<button class="btn" data-rec-play>${icons.play} Écouter dans Sona</button><small class="muted" id="rec-saved"></small>` : `<small class="muted">Introuvable dans le catalogue de Sona.</small>`}`;
      if (t) {
        $("[data-rec-play]", box).onclick = () => { wrap.close(); playList([t], 0, "Entendu dehors"); };
        saveHeard(t).then((ok) => { const el = $("#rec-saved", box); if (el && ok) el.textContent = "Ajouté à « Entendu dehors »"; });
      }
    }
  } catch (e) {
    box.innerHTML = `<b>Reconnaissance impossible</b><small class="muted">${esc(e.message)}</small><button class="btn" data-rec-again>Réessayer</button>`;
  }
  $("[data-rec-again]", box)?.addEventListener("click", () => { wrap.close(); recognizeSheet(); });
}

/** Range un titre reconnu dans la playlist « Entendu dehors » (créée au besoin). */
async function saveHeard(t) {
  try {
    const lists = await api("/me/playlists");
    const pl = lists.find((p) => p.name === "Entendu dehors");
    if (pl) await api(`/me/playlists/${pl.id}/tracks`, { method: "POST", body: JSON.stringify({ tracks: [cleanTrack(t)] }) });
    else await api("/me/playlists", { method: "POST", body: JSON.stringify({ name: "Entendu dehors", tracks: [cleanTrack(t)] }) });
    return true;
  } catch { return false; }
}

// ── Son : égaliseur, volume égalisé, fondu, reprise ─────────────────────
// Sur ordinateur (site, Sona pour Windows). Pas sur iPhone : le traitement
// audio du navigateur y coupe le son écran verrouillé — l'app iPhone a
// tout cela, en natif.

const EQ_BANDS = [60, 250, 1000, 4000, 12000];
const EQ_LABELS = ["60", "250", "1k", "4k", "12k"];
const EQ_PRESETS = [
  ["Normal", [0, 0, 0, 0, 0]], ["Basses", [6, 3, 0, 0, 1]], ["Grosses basses", [9, 5, -1, 0, 2]], ["Voix", [-2, -1, 3, 4, 1]],
  ["Soirée", [5, 2, -1, 2, 4]], ["Voiture", [4, 1, 0, 2, 3]], ["Casque", [3, 1, 0, 1, 2]], ["Aigus", [0, 0, 0, 3, 6]], ["Doux", [2, 1, 0, -2, -3]],
];
const TARGET_LOUDNESS = -10; // LUFS, comme l'app iPhone

const sound = {
  eq: (() => { try { const v = JSON.parse(store.get("sona.eq")); return Array.isArray(v) && v.length === 5 ? v.map(Number) : [0, 0, 0, 0, 0]; } catch { return [0, 0, 0, 0, 0]; } })(),
  normalize: store.get("sona.normalize") === "1",
  fade: Number(store.get("sona.fade")) || 0,
  // « Fond qui bat au son » : le fond du lecteur suit les basses analysées.
  reactiveBg: store.get("sona.reactiveBg") === "1",
  visual: false, // visualiseur ouvert (il lit le son analysé)
  ctx: null, filters: [], level: null, fader: null, analyser: null,
  loudness: new Map(), fadingOut: false, trackKey: "",
};
const soundAvailable = !isIOS;

function soundWanted() {
  return soundAvailable && (sound.eq.some((g) => Math.abs(g) > 0.05) || sound.normalize || sound.fade > 0 || sound.reactiveBg);
}

/** Branche le lecteur sur l'égaliseur (une fois, à la première option activée). */
function ensureSound() {
  if (sound.ctx || !soundWanted()) return sound.ctx;
  try {
    const ctx = new (window.AudioContext || window.webkitAudioContext)();
    // Le flux doit être lu « en CORS » pour passer par l'égaliseur : le
    // titre en cours est rechargé à la même seconde.
    if (audio.crossOrigin !== "anonymous") {
      audio.crossOrigin = "anonymous";
      if (audio.src && !isSilence()) {
        const position = audio.currentTime, playing = !audio.paused, src = audio.src;
        audio.src = src;
        audio.addEventListener("loadedmetadata", () => { audio.currentTime = position; if (playing) audio.play().catch(() => {}); }, { once: true });
      }
    }
    const input = ctx.createMediaElementSource(audio);
    sound.filters = EQ_BANDS.map((freq, i) => {
      const f = ctx.createBiquadFilter();
      f.type = i === 0 ? "lowshelf" : i === EQ_BANDS.length - 1 ? "highshelf" : "peaking";
      f.frequency.value = freq;
      f.Q.value = 1;
      f.gain.value = sound.eq[i];
      return f;
    });
    sound.level = ctx.createGain();
    sound.fader = ctx.createGain();
    sound.analyser = ctx.createAnalyser();
    sound.analyser.fftSize = 512;
    sound.analyser.smoothingTimeConstant = 0.78;
    [input, ...sound.filters, sound.level, sound.fader, sound.analyser, ctx.destination].reduce((a, b) => (a.connect(b), b));
    sound.ctx = ctx;
    audio.addEventListener("play", () => { if (ctx.state === "suspended") ctx.resume(); });
    if (!audio.paused) ctx.resume();
    soundTrackChanged();
  } catch (e) { console.warn("Égaliseur indisponible", e); }
  return sound.ctx;
}

function setEq(gains) {
  sound.eq = gains.map((g) => Math.max(-12, Math.min(12, Number(g) || 0)));
  store.set("sona.eq", JSON.stringify(sound.eq));
  ensureSound();
  sound.filters.forEach((f, i) => f.gain.setTargetAtTime(sound.eq[i], sound.ctx.currentTime, 0.05));
}

function setNormalize(on) {
  sound.normalize = !!on;
  store.set("sona.normalize", on ? "1" : null);
  ensureSound();
  soundTrackChanged();
}

function setReactiveBg(on) {
  sound.reactiveBg = !!on;
  store.set("sona.reactiveBg", on ? "1" : null);
  ensureSound();
}

function setFade(seconds) {
  sound.fade = Math.max(0, Math.min(12, Number(seconds) || 0));
  store.set("sona.fade", sound.fade ? String(sound.fade) : null);
  ensureSound();
}

/** Nouveau titre : sonie (volume égalisé) et fondu d'entrée. */
async function soundTrackChanged() {
  const t = state.queue[state.index];
  if (!sound.ctx || !t || isSilence()) return;
  const key = trackKey(t);
  const now = sound.ctx.currentTime;
  if (key !== sound.trackKey) {
    sound.trackKey = key;
    sound.fadingOut = false;
    sound.fader.gain.cancelScheduledValues(now);
    if (sound.fade > 0 && audio.currentTime < 1) {
      sound.fader.gain.setValueAtTime(0, now);
      sound.fader.gain.linearRampToValueAtTime(1, now + Math.min(sound.fade, 6));
    } else sound.fader.gain.setValueAtTime(1, now);
  }
  let gain = 1;
  if (sound.normalize) {
    if (!sound.loudness.has(key)) {
      sound.loudness.set(key, null);
      const found = await api(`/analysis/${encodeURIComponent(t.source)}/${encodeURIComponent(t.source_id)}`).catch(() => null);
      if (found?.loudness != null) sound.loudness.set(key, found.loudness);
      else sound.loudness.delete(key); // pas encore analysé : on redemandera
    }
    const loudness = sound.loudness.get(key);
    if (loudness != null) gain = Math.min(1, Math.pow(10, (TARGET_LOUDNESS - loudness) / 20));
  }
  if (sound.trackKey === key) sound.level.gain.setTargetAtTime(gain, sound.ctx.currentTime, 0.3);
}

/** Fondu de sortie : les dernières secondes du titre. */
function soundTick() {
  if (!sound.ctx || !(sound.fade > 0) || isSilence()) return;
  const dur = audio.duration && isFinite(audio.duration) ? audio.duration : 0;
  if (!dur) return;
  const remaining = dur - audio.currentTime;
  const now = sound.ctx.currentTime;
  if (!sound.fadingOut && remaining > 0.2 && remaining <= sound.fade && !state.repeat) {
    sound.fadingOut = true;
    sound.fader.gain.cancelScheduledValues(now);
    sound.fader.gain.setValueAtTime(sound.fader.gain.value, now);
    sound.fader.gain.linearRampToValueAtTime(0.0001, now + remaining);
  } else if (sound.fadingOut && remaining > sound.fade + 0.5) {
    // Retour en arrière : le son revient.
    sound.fadingOut = false;
    sound.fader.gain.cancelScheduledValues(now);
    sound.fader.gain.setTargetAtTime(1, now, 0.1);
  }
}

audio.addEventListener("loadedmetadata", () => soundTrackChanged());
audio.addEventListener("timeupdate", soundTick);
// Options activées à une visite précédente : le lecteur passe par
// l'égaliseur dès le premier titre (lecture « en CORS » d'emblée).
if (soundWanted()) audio.crossOrigin = "anonymous";
document.addEventListener("pointerdown", () => ensureSound(), { once: true });

/** Feuille « Son » : égaliseur, volume égalisé, fondu. */
function soundSheet() {
  if (!soundAvailable) return toast("Sur iPhone, ces réglages sont dans l'app Sona");
  const wrap = openSheet(`<h2 class="sheet-title">Son</h2>
    <div class="eq-presets">${EQ_PRESETS.map(([name, gains]) => `<button class="chip" data-eq-preset="${esc(name)}">${esc(name)}</button>`).join("")}</div>
    <div class="eq-bands">${EQ_BANDS.map((_, i) => `<label class="eq-band"><span class="eq-val" id="eq-val-${i}"></span>
      <input type="range" min="-12" max="12" step="1" value="${sound.eq[i]}" data-eq="${i}" aria-label="${EQ_LABELS[i]} Hz"><b>${EQ_LABELS[i]}</b></label>`).join("")}</div>
    <div class="set-group">
      ${toggleRow("snd-normalize", "Volume égalisé", "Tous les titres au même niveau sonore.", sound.normalize)}
      ${toggleRow("snd-reactive", "Fond qui bat au son", "Le fond du lecteur plein écran suit les basses.", sound.reactiveBg)}
      <label class="set-row"><span class="set-text"><b>Fondu entre les titres</b><small>Le titre s'efface en douceur, le suivant arrive en fondu.</small></span>
        <select class="field small" data-fade>${[0, 2, 4, 6, 8, 10, 12].map((v) => `<option value="${v}" ${sound.fade === v ? "selected" : ""}>${v ? `${v} s` : "Aucun"}</option>`).join("")}</select></label>
    </div>`, { cls: "sound-sheet" });
  const paint = () => {
    $$("[data-eq]", wrap).forEach((input) => {
      const i = Number(input.dataset.eq);
      input.value = sound.eq[i];
      $(`#eq-val-${i}`, wrap).textContent = `${sound.eq[i] > 0 ? "+" : ""}${sound.eq[i]}`;
    });
    $$("[data-eq-preset]", wrap).forEach((b) => b.classList.toggle("on", JSON.stringify(EQ_PRESETS.find(([n]) => n === b.dataset.eqPreset)[1]) === JSON.stringify(sound.eq)));
  };
  wrap.addEventListener("input", (e) => {
    if (!e.target.matches("[data-eq]")) return;
    const gains = [...sound.eq];
    gains[Number(e.target.dataset.eq)] = Number(e.target.value);
    setEq(gains);
    paint();
  });
  $$("[data-eq-preset]", wrap).forEach((b) => (b.onclick = () => { setEq(EQ_PRESETS.find(([n]) => n === b.dataset.eqPreset)[1]); paint(); }));
  $('[data-setting="snd-normalize"]', wrap).onchange = (e) => setNormalize(e.target.checked);
  $('[data-setting="snd-reactive"]', wrap).onchange = (e) => setReactiveBg(e.target.checked);
  $("[data-fade]", wrap).onchange = (e) => setFade(e.target.value);
  paint();
}

// Reprise : la file, le titre et la seconde, d'une visite à l'autre.
let resumeSavedAt = 0;
function saveResume(force = false) {
  if (!state.queue.length || state.index < 0 || isSilence() || partyGuest()) return;
  if (!force && Date.now() - resumeSavedAt < 5000) return;
  resumeSavedAt = Date.now();
  const start = Math.max(0, state.index - 20);
  store.set("sona.resume", JSON.stringify({
    queue: state.queue.slice(start, start + 150).map(cleanTrack), index: state.index - start, who: account?.username || null,
    position: Math.floor(cast.screen ? castNow().position : audio.currentTime || 0), name: state.name || "", at: Date.now(),
  }));
}
audio.addEventListener("timeupdate", () => saveResume());
audio.addEventListener("pause", () => saveResume(true));
window.addEventListener("pagehide", () => saveResume(true));

/** Au démarrage : le dernier titre, en pause, prêt à repartir où on l'avait laissé. */
function restoreResume() {
  if (state.queue.length) return;
  let saved = null;
  try { saved = JSON.parse(store.get("sona.resume")); } catch {}
  if (!saved?.queue?.length || Date.now() - (saved.at || 0) > 14 * 86400e3) return;
  if (saved.who && saved.who !== account?.username) return; // la file d'un autre compte de cet appareil
  if (saved.queue.some((x) => x.source === "cd")) return; // le disque a pu changer depuis
  const t = saved.queue[saved.index];
  if (!t) return;
  state.queue = saved.queue;
  state.index = saved.index;
  state.name = saved.name || "";
  audio.preload = "metadata";
  audio.src = streamUrl(t);
  if (saved.position > 1) audio.addEventListener("loadedmetadata", () => { audio.currentTime = saved.position; }, { once: true });
  setMediaMeta(t);
  renderTopbar();
  if (state.drawer) renderDrawer(); // ouvert avant la reprise, il disait « Rien en lecture »
  loadLyrics(t);
  loadFeats(t);
}

// ── Casque débranché : pause (Sona pour Windows) ─────────────────────────

/** Une sortie audio disparaît pendant la lecture (casque, enceinte) : pause. */
function watchHeadphones() {
  if (!navigator.mediaDevices?.enumerateDevices) return;
  const outputs = async () => (await navigator.mediaDevices.enumerateDevices())
    .filter((d) => d.kind === "audiooutput" && d.deviceId !== "default" && d.deviceId !== "communications").length;
  let count = null;
  outputs().then((n) => { count = n; }).catch(() => {});
  navigator.mediaDevices.addEventListener("devicechange", async () => {
    const n = await outputs().catch(() => count);
    const lost = count != null && n < count;
    count = n;
    if (!lost || audio.paused || isSilence()) return;
    const s = await desktop.settings().catch(() => null);
    if (s && s.pauseOnHeadphones === false) return;
    audio.pause();
    toast("Sortie audio débranchée : pause");
  });
}

// ── Relais ─────────────────────────────────────────────────────────
// Un seul lecteur pour tous tes appareils : reprendre ici ce qui jouait sur
// l'iPhone, piloter l'iPhone depuis le PC, envoyer la musique de l'un à
// l'autre (voir app/services/connect.py côté serveur).

const deviceId = store.get("sona.device") || (() => {
  const id = `web-${Math.random().toString(36).slice(2, 12)}`;
  store.set("sona.device", id);
  return id;
})();

function deviceName() {
  if (desktop) return desk.name || desktop.deviceName;
  const ua = navigator.userAgent;
  const browser = /Edg\//.test(ua) ? "Edge" : /OPR\//.test(ua) ? "Opera" : /Firefox\//.test(ua) ? "Firefox" : /Chrome\//.test(ua) ? "Chrome" : /Safari\//.test(ua) ? "Safari" : "Navigateur";
  const os = /Mac OS X/.test(ua) && !/iPhone|iPad/.test(ua) ? "Mac" : /Windows/.test(ua) ? "PC" : /Android/.test(ua) ? "Android" : /iPhone|iPad/.test(ua) ? "iPhone" : /Linux/.test(ua) ? "Linux" : "";
  return os ? `${browser} · ${os}` : browser;
}

const otherDevices = () => state.connect.devices.filter((d) => !d.is_me);

/** L'appareil choisi dans « Appareils » s'il est allumé (pas celui-ci) ; pendant une diffusion, c'est l'écran. */
function chosenDevice() {
  if (cast.screen) return castDevice();
  const id = state.connect.control;
  return (id && state.connect.devices.find((d) => d.id === id && !d.is_me)) || null;
}

/** L'appareil piloté par le lecteur quand rien ne joue ici : celui choisi
    dans « Appareils », sinon celui de la dernière lecture du compte — qu'il
    joue ou soit en pause : lecture, suivant… le pilotent à distance. */
function remoteDevice() {
  if (cast.screen) return castDevice();
  if (audio.src && !audio.paused) return null;
  const chosen = chosenDevice();
  if (chosen) return chosen;
  const { session, devices } = state.connect;
  if (!session || session.device_id === deviceId) return null;
  return devices.find((d) => d.id === session.device_id && !d.is_me) || null;
}

function remotePosition() {
  const session = state.connect.session;
  if (!session) return 0;
  const drift = session.paused || session.buffering ? 0 : (Date.now() - state.connect.receivedAt) / 1000;
  return session.position + drift;
}

/** Ce que joue un autre appareil : titre, pause, position (qui avance). */
function deviceNow(d) {
  if (!d) return { track: null, paused: true, position: 0 };
  if (d.id === CAST_ID) return castNow();
  const session = state.connect.session;
  if (session && session.device_id === d.id) return { track: session.track, paused: !!session.paused, position: remotePosition() };
  const drift = d.playing && !d.buffering ? (Date.now() - state.connect.receivedAt) / 1000 : 0;
  const dur = d.track?.duration_seconds || 0;
  const position = (d.position || 0) + drift;
  return { track: d.track || null, paused: !d.playing, position: dur ? Math.min(position, dur) : position };
}

/** Choisit l'appareil à piloter (null : plus aucun). Gardé d'une visite à l'autre. */
function setControl(id) {
  if (cast.screen) castEnd(); // un seul lecteur à la fois
  state.connect.control = id || null;
  rememberControl(id);
  renderTopbar();
}

/** Icône d'un appareil Sona Connect : téléphone, casque VR (Meta Quest) ou ordinateur. */
const kindIcon = (kind) => (kind === "iphone" ? icons.phone : kind === "quest" ? icons.headset : kind === "tv" ? icons.tv : icons.laptop);

function localState() {
  if (!state.queue.length || state.index < 0) return null;
  const start = Math.max(0, state.index - 20);
  // Début de la fenêtre envoyée : « play_index » s'y rapporte.
  state.connect.windowStart = start;
  const queue = state.queue.slice(start, start + 150).map((t) => ({
    source: t.source, source_id: t.source_id, title: t.title, artist: t.artist, album: t.album || null,
    duration_seconds: t.duration_seconds ? Math.round(t.duration_seconds) : null, cover_url: t.source === "cd" ? null : t.cover_url || null,
    artist_source_id: t.artist_source_id || null, album_source_id: t.album_source_id || null,
  }));
  const t = state.queue[state.index];
  return {
    queue, index: state.index - start, position: audio.currentTime || 0, paused: audio.paused,
    buffering: !audio.paused && audio.readyState < 3, volume: vol.level, name: state.name || null,
    shuffle: state.shuffle, repeat: state.repeat ? "one" : "off", liked: t ? state.liked.has(trackKey(t)) : null,
    // Le clip joue ici : la position envoyée est celle du clip, pas celle du morceau.
    clip: (t && npClip.height(t)) || null,
  };
}

async function connectSync(wait = 0) {
  const claim = state.connect.claim && !audio.paused;
  if (claim) state.connect.claim = false;
  let data;
  try {
    data = await api("/connect/sync", {
      method: "POST",
      body: JSON.stringify({ device_id: deviceId, name: deviceName(), kind: desktop ? "desktop" : "web", state: localState(), claim, wait }),
      // Une requête figée (réseau qui change, veille) bloquerait l'écoute des commandes.
      signal: AbortSignal.timeout((wait + 15) * 1000),
    });
  } catch (e) {
    if (claim) state.connect.claim = true; // la demande n'est pas partie : elle repartira
    // Pour la page « État ».
    Object.assign(state.connect, { lastError: e.message || "Serveur injoignable", lastErrorAt: Date.now() });
    return false;
  }
  state.connect.lastOk = Date.now();
  const wasRemote = remoteDevice()?.id;
  // Lecture/pause demandée à l'instant : on garde l'état voulu le temps que
  // l'autre appareil le confirme (une réponse partie avant ne l'annule pas).
  const expected = state.connect.expected;
  if (expected) {
    const dev = data.devices.find((d) => d.id === expected.target);
    const confirmed = dev ? dev.playing === !expected.paused : data.session?.paused === expected.paused;
    if (Date.now() > expected.until || confirmed) state.connect.expected = null;
    else {
      if (data.session?.device_id === expected.target) data.session.paused = expected.paused;
      if (dev) dev.playing = !expected.paused;
    }
  }
  Object.assign(state.connect, { devices: data.devices, session: data.session, active: data.active_device_id, receivedAt: Date.now() });
  showLoginRequests(data.login_requests || []);
  for (const command of data.commands || []) runCommand(command);
  // Pas de rafraîchissement pendant qu'on fait glisser un curseur de volume.
  const dragging = document.activeElement?.matches?.('#vol, input[data-dc="volume"], input[data-dev-vol]') && state.connect.pointerDown;
  if (!dragging && (wasRemote !== remoteDevice()?.id || remoteDevice())) renderTopbar();
  const resume = $("#resume");
  if (resume) {
    const html = resumeCard();
    if (resume.innerHTML !== html) resume.innerHTML = html;
  }
  if (state.connect.open && !dragging) renderDevices();
  if (!dragging) renderDevicesPage();
  return true;
}

// Un appareil posé sur le même réseau (casque Meta Quest, TV…) demande l'accès à ton
// compte : on te le propose ici, un appui sur « Autoriser » remplace le QR code.
const shownLoginRequests = new Set();
function showLoginRequests(list) {
  const req = list.find((r) => !shownLoginRequests.has(r.user_code));
  if (!req || $("[data-login-req]")) return;
  shownLoginRequests.add(req.user_code);
  const answer = async (path, done) => {
    try { await api(path, { method: "POST", body: JSON.stringify({ user_code: req.user_code }) }); toast(done); }
    catch (e) { toast(e.message || "Impossible pour le moment."); }
  };
  const wrap = openSheet(`<div data-login-req>
    <h2 class="sheet-title">${esc(req.name)} veut se connecter</h2>
    <p class="muted">Un appareil sur ton réseau demande l'accès à ton compte Sona. Le code affiché sur son écran doit être <b>${esc(req.user_code)}</b>. Si tu ne reconnais pas l'appareil, refuse.</p>
    <div class="pill-row"><button class="btn ghost" data-no>Refuser</button><button class="btn" data-yes>Autoriser</button></div></div>`);
  $("[data-yes]", wrap).onclick = async () => { wrap.close(); await answer("/auth/device/approve", `${req.name} est connecté à ton compte`); };
  $("[data-no]", wrap).onclick = async () => { wrap.close(); await answer("/auth/device/deny", "Connexion refusée"); };
}

function startConnect() {
  // Une seule boucle par page : se reconnecter en ajoutait une à chaque fois (requêtes et écouteurs en double).
  if (startConnect.now) return;
  document.addEventListener("pointerdown", () => { state.connect.pointerDown = true; });
  document.addEventListener("pointerup", () => { state.connect.pointerDown = false; });
  // Connexion qui attend les nouvelles : le serveur répond dès qu'une
  // commande arrive ou que la lecture change sur un autre appareil.
  (async function listen() {
    // Même onglet en arrière-plan : une commande de l'iPhone doit arriver
    // tout de suite (une seule requête ouverte, rien de coûteux).
    for (;;) {
      if (!account) { await new Promise((r) => setTimeout(r, 3000)); continue; } // déconnecté : on attend
      const ok = await connectSync(25);
      if (ok === false) await new Promise((r) => setTimeout(r, 3000));
    }
  })();
  // Changement ici : prévenir tout de suite les autres appareils.
  let pending;
  const report = () => { clearTimeout(pending); pending = setTimeout(() => connectSync(0), 150); };
  document.addEventListener("visibilitychange", () => !document.hidden && report());
  audio.addEventListener("play", report);
  // Lecture lancée ici : on ne pilote plus un autre appareil.
  audio.addEventListener("play", () => { if (state.connect.control) setControl(null); });
  audio.addEventListener("pause", report);
  audio.addEventListener("seeked", report);
  // Le son s'arrête pour charger, puis repart : sinon les autres faisaient défiler le temps dans le vide.
  audio.addEventListener("waiting", report);
  audio.addEventListener("playing", report);
  // Page fermée en pleine lecture : le serveur la retire tout de suite (`keepalive` : la requête part quand même).
  window.addEventListener("pagehide", () => {
    if (!account || audio.paused) return;
    fetch(BASE + "/connect/sync", {
      method: "POST", keepalive: true,
      headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
      body: JSON.stringify({ device_id: deviceId, name: deviceName(), bye: true }),
    }).catch(() => {});
  });
  startConnect.now = report;
  document.addEventListener("sona-clip-engaged", report);
  setInterval(() => remoteDevice() && updateProgress(), 500);
}

/** Lecture demandée à distance : le navigateur peut la bloquer tant que la
    page n'a pas été touchée — un clic n'importe où la lance alors. */
function remotePlay() {
  audio.play().catch((e) => {
    // Seul le refus du navigateur (pas de geste sur la page) mérite ce message :
    // un titre qui change pendant le démarrage (AbortError) ou un flux qui ne
    // se charge pas (NotSupportedError, traité par l'événement « error ») ne
    // demandent rien à l'utilisateur.
    if (e?.name !== "NotAllowedError") return;
    toast(isMobile() ? "Touche l'écran pour lancer la lecture" : "Clique sur la page Sona pour autoriser la lecture à distance");
    document.addEventListener("click", () => audio.play().catch(() => {}), { once: true });
  });
}

/** Commande « lecture » d'un autre appareil : même reprise rafraîchie qu'un clic ici. */
function remotePlayResume() {
  state.connect.claim = !partyGuest();
  const stale = !playsUpcoming() && audioRetry.pausedAt && Date.now() - audioRetry.pausedAt > STALE_PAUSE_MS && audio.currentTime > 1;
  if (stale && reloadAudio(audio.currentTime, false)) return remotePlay();
  remotePlay();
}

/** Station ou session suivie : la pause (ou la reprise) demandée à distance doit tenir, sinon le direct relance aussitôt. */
function holdLive(held) {
  if (!partyGuest()) return;
  if (station.state?.track) { station.localPause = held; renderStation(); }
  else { party.localPause = held; renderParty(); }
}

/** Un autre appareil envoie sa musique ici : on quitte d'abord le direct suivi, qui reprendrait la main. */
function leaveLive() {
  if (station.state?.track) stationLeave();
  else if (partyGuest()) partyLeave(!!party.state.is_host); // second appareil de l'hôte : la session reste ouverte
}

function runCommand(c) {
  // On diffuse sur un écran : c'est lui que l'autre appareil pilote.
  if (cast.screen && ["play", "pause", "toggle", "next", "previous", "seek", "volume", "shuffle", "repeat", "like"].includes(c.action)) return castCommand(c.action, c);
  switch (c.action) {
    case "play": holdLive(false); if (audio.src) remotePlayResume(); break;
    case "pause": state.connect.claim = false; holdLive(true); if (!audio.paused) { audio.pause(); if (c.from) toast(`Lecture passée sur ${c.from}`); } break;
    case "toggle": if (audio.src) { holdLive(!audio.paused); audio.paused ? remotePlayResume() : audio.pause(); } break;
    // Toujours ici : un PC en pause qui en pilote un autre ne fait pas suivre la commande.
    case "next": next(false, true); break;
    case "previous": prev(true); break;
    case "seek": if (c.position != null) audio.currentTime = c.position; break;
    case "volume": if (c.volume != null) setVolume(c.volume); break;
    case "transfer": leaveLive(); playFrom(c.queue, c.index, c.position, c.name); flight("in", c.queue?.[c.index || 0], c.from, { open: true }); if (c.from) toast(`Musique reprise ici depuis ${c.from}`); break;
    // Télécommande complète (« Appareils » sur le téléphone).
    case "shuffle": setShuffle(!state.shuffle); renderTopbar(); startConnect.now?.(); break;
    case "repeat": state.repeat = !state.repeat; renderTopbar(); startConnect.now?.(); break;
    case "like": if (state.queue[state.index]) toggleLike(state.queue[state.index]).then(() => startConnect.now?.()); break;
    // Le téléphone lance ou quitte le clip du titre en cours.
    case "clip": npClip.remote(c.on !== false); break;
    case "play_tracks":
      if (c.queue?.length) { leaveLive(); playList(c.queue, c.index || 0, c.name || ""); flight("in", c.queue[c.index || 0], c.from, { open: true }); if (c.from) toast(`Lancé depuis ${c.from}`); }
      break;
    case "play_index": {
      const i = (state.connect.windowStart || 0) + (c.index ?? -1);
      if (c.index != null && state.queue[i]) playAt(i);
      break;
    }
  }
}

/** Un titre part vers un autre appareil (`out`) ou arrive ici (`in`) : la pochette décolle ou atterrit, avec sa traînée et ses ondes. */
function flight(kind, track, name, opts = {}) {
  if (!track || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  $(".flight")?.remove();
  const src = esc(big(track.cover_url, 400));
  const sparks = [-60, -35, -15, 0, 20, 40, 65].map((dx, i) => `<i class="fl-spark" style="--dx:${dx}px;--d:${(i * 0.13).toFixed(2)}"></i>`).join("");
  const el = document.createElement("div");
  el.className = `flight ${kind}`;
  el.innerHTML = `<div class="fl-rocket"><i class="fl-flame"></i>${sparks}<img class="fl-art" src="${src}" alt=""></div>
    ${[0, 1, 2].map((i) => `<i class="fl-ring" style="--i:${i}"></i>`).join("")}
    <span class="fl-badge">${esc(kind === "out" ? `Envoyé sur ${name}` : name ? `Reprise ici depuis ${name}` : "Reprise ici")}</span>`;
  document.body.append(el);
  haptic();
  setTimeout(() => el.remove(), kind === "in" ? 3600 : 3300);
  // Un titre envoyé ici : le lecteur s'ouvre en grand quand la pochette touche (après les 0,6 s de charge de l'autre appareil).
  if (kind === "in" && opts.open) setTimeout(() => { if (!state.npOpen && state.queue[state.index]) openNowPlaying(state.npTab || "art"); }, 1300);
}

/** Reprend une file à une position donnée (transfert, reprise). */
function playFrom(queue, index, position, name) {
  if (!queue?.length) return;
  state.queue = queue;
  state.name = name || "";
  if (castTakes()) return playAt(Math.min(index || 0, queue.length - 1), { position: position || 0 });
  playAt(Math.min(index || 0, queue.length - 1));
  if (position > 1) {
    const seek = () => { audio.currentTime = position; audio.removeEventListener("loadedmetadata", seek); };
    audio.addEventListener("loadedmetadata", seek);
  }
}

function resumeHere() {
  const session = state.connect.session;
  if (!session) return;
  flight("in", session.track, session.device_name);
  playFrom(session.queue, session.index, remotePosition(), session.name);
}

async function sendCommand(target, action, extra = {}) {
  if (target === CAST_ID) return castCommand(action, extra);
  // Réponse immédiate à l'écran, confirmée par le serveur juste après.
  const session = state.connect.session;
  const dev = state.connect.devices.find((d) => d.id === target);
  if (target === state.connect.control) rememberControl(target);
  if (action === "seek" && session?.device_id === target) {
    session.position = extra.position;
    state.connect.receivedAt = Date.now();
    updateProgress();
  }
  if (dev && (action === "shuffle" || action === "repeat")) {
    // La page « Appareils » a déjà basculé sa propre copie avant d'appeler.
    if (!extra.shown) {
      if (action === "shuffle") dev.shuffle = !dev.shuffle;
      else dev.repeat = dev.repeat && dev.repeat !== "off" ? "off" : "one";
    }
    renderTopbar();
  }
  delete extra.shown;
  if ((action === "toggle" || action === "play" || action === "pause") && (dev || session?.device_id === target)) {
    const now = deviceNow(dev || { id: target });
    const paused = action === "toggle" ? !now.paused : action === "pause";
    if (session?.device_id === target) { session.position = remotePosition(); session.paused = paused; }
    if (dev) { dev.position = now.position; dev.playing = !paused; }
    state.connect.receivedAt = Date.now();
    state.connect.expected = { target, paused, until: Date.now() + 4000 };
    renderTopbar();
    if (state.connect.open) renderDevices();
    renderDevicesPage();
  }
  try {
    await api("/connect/command", { method: "POST", body: JSON.stringify({ device_id: deviceId, target, action, ...extra }) });
    setTimeout(() => startConnect.now?.(), 700);
    return true;
  } catch (e) { toast(e.message); return false; }
}

/** « Écouter sur… » : la musique part sur cet appareil, à la même seconde. */
async function listenOn(device) {
  if (device.is_me) {
    if (cast.screen) { castEnd({ here: true }); closeDevices(); return; }
    if (remoteDevice() || (state.connect.session && !audio.src)) resumeHere();
    closeDevices();
    return;
  }
  if (await sendHere(device)) closeDevices();
}

async function sendHere(device) {
  // Depuis l'écran : sa file part telle quelle (la diffusion s'arrête quand l'autre appareil est choisi).
  if (cast.screen) { await playOnDevice(device, state.queue, state.index, state.name); return !cast.screen; }
  if (!audio.paused && state.queue[state.index]?.source === "cd") { toast("Un CD ne se lit que sur ce PC"); return false; }
  await connectSync(); // position à jour avant l'envoi
  // Refusé (appareil parti, rien à envoyer) : le message d'erreur est déjà affiché.
  const sent = state.queue[state.index] || state.connect.session?.track;
  if (!(await sendCommand(device.id, "transfer"))) return false;
  flight("out", sent, device.name);
  expectHandoff(device, `Musique envoyée sur ${device.name}`);
  return true;
}

/** L'autre appareil confirme en jouant ; sans réponse, la musique reste ici et on le dit. */
function expectHandoff(device, done) {
  toast(`Envoi sur ${device.name}…`);
  // Un titre peut mettre plus de dix secondes à démarrer : on regarde toutes les 2 s, 20 s au plus.
  let tries = 10;
  const check = async () => {
    await connectSync();
    if (state.connect.session?.device_id === device.id) {
      if (!audio.paused && !partyGuest()) audio.pause();   // l'autre joue : ici on se tait, même si sa commande s'est perdue
      toast(done);
    }
    else if (--tries) setTimeout(check, 2000);
    else toast(`${device.name} ne répond pas`);
  };
  setTimeout(check, 2000);
}

function resumeCard() {
  const session = state.connect.session;
  if (!session || session.device_id === deviceId || (audio.src && !audio.paused) || session.age_seconds > 6 * 3600) return "";
  const t = session.track;
  const playing = !session.paused;
  return `<button class="resume" onclick="resumeHere()">
    <img src="${esc(big(t.cover_url, 200))}" alt="">
    <span class="resume-text"><span class="eyebrow">${playing ? `En lecture sur ${esc(session.device_name)}` : `Reprendre depuis ${esc(session.device_name)}`}</span>
      <span class="t">${esc(t.title)}</span><span class="s">${esc(t.artist)} · ${fmt(remotePosition())}</span></span>
    <span class="resume-cta">${icons.play} Écouter ici</span></button>`;
}

function toggleDevices() {
  state.connect.open ? closeDevices() : openDevices();
}

function openDevices() {
  state.connect.open = true;
  renderDevices();
  startConnect.now?.();
  setTimeout(() => document.addEventListener("click", outsideDevices), 0);
}

function closeDevices() {
  state.connect.open = false;
  for (const el of $$(".devices-pop:not(.closing), body > .pop-neck:not(.closing)")) {
    el.classList.add("closing");
    setTimeout(() => el.remove(), 220);
  }
  document.removeEventListener("click", outsideDevices);
}

function outsideDevices(e) {
  if (!e.target.closest(".devices-pop") && !e.target.closest('[data-act="devices"], [data-np="devices"], [data-mp]')) closeDevices();
}

function renderDevices() {
  let pop = $(".devices-pop:not(.closing)");
  if (!pop) { pop = document.createElement("div"); pop.className = "devices-pop"; document.body.append(pop); }
  pop.classList.toggle("as-sheet", isMobile());
  const devices = state.connect.devices.length ? state.connect.devices : [{ id: deviceId, name: deviceName(), kind: desktop ? "desktop" : "web", is_me: true }];
  const remote = remoteDevice();
  const session = state.connect.session;
  const rnow = deviceNow(remote);
  pop.innerHTML = `<div class="dp-head">Relais</div>
    ${remote && rnow.track ? `<div class="dp-remote">
      <img src="${esc(big(rnow.track.cover_url, 120))}" alt="">
      <div style="min-width:0"><div class="t">${esc(rnow.track.title)}</div><div class="s">${esc(rnow.track.artist)}</div></div>
      <div class="dp-ctl"><button data-dc="previous">${icons.prev}</button><button data-dc="toggle">${rnow.paused ? icons.play : icons.pause}</button><button data-dc="next">${icons.next}</button></div>
      <input type="range" class="slider" data-dc="volume" min="0" max="1" step="0.05" value="${remote.volume ?? 1}" style="--p:${(remote.volume ?? 1) * 100}%" aria-label="Volume à distance">
    </div>` : ""}
    ${devices.map((d) => `<button class="dp-device ${d.playing ? "playing" : ""}" data-device="${esc(d.id)}">
      <span class="dp-icon">${kindIcon(d.kind)}</span>
      <span style="min-width:0"><span class="n">${d.is_me ? (isMobile() ? "Ce téléphone" : "Cet ordinateur") : esc(d.name)}</span>
        <span class="st">${d.playing ? `${bars()} ${esc(d.track?.title || "En lecture")}` : d.is_me ? esc(d.name) : "Connecté"}</span></span>
      <span class="go">${d.is_me ? (remote || (session && !audio.src) ? "Écouter ici" : "") : "Écouter dessus"}</span></button>`).join("")}
    ${devices.length < 2 ? `<p class="dp-hint">Ouvre Sona sur ton iPhone (ou un autre ordinateur) : il apparaîtra ici.</p>` : ""}
    <a class="dp-device" href="#/devices" data-dp-all><span class="dp-icon">${icons.devices}</span><span style="min-width:0"><span class="n">Mes appareils</span>
      <span class="st">Tes PC enregistrés, à piloter d'un appui</span></span><span class="go">${icons.right}</span></a>
    <button class="dp-device" data-cast><span class="dp-icon">${icons.tv}</span><span style="min-width:0"><span class="n">TV ou PS5</span>
      <span class="st">${cast.screen ? `Diffusion sur ${esc(cast.screen.name)}` : "Via l'appli YouTube de l'écran"}</span></span><span class="go">${cast.screen ? "Télécommande" : "Choisir"}</span></button>`;
  $("[data-cast]", pop).onclick = () => { closeDevices(); openCast(); };
  $("[data-dp-all]", pop).onclick = () => closeDevices();
  $$("[data-device]", pop).forEach((b) => (b.onclick = () => listenOn(devices.find((d) => d.id === b.dataset.device))));
  $$("button[data-dc]", pop).forEach((b) => (b.onclick = () => {
    if (!remote) return;
    const action = b.dataset.dc === "toggle" ? (deviceNow(remote).paused ? "play" : "pause") : b.dataset.dc;
    sendCommand(remote.id, action);
  }));
  const vol = $('input[data-dc="volume"]', pop);
  if (vol) vol.onchange = () => { vol.style.setProperty("--p", `${vol.value * 100}%`); sendCommand(remote.id, "volume", { volume: +vol.value }); };
  placeDevices(pop);
}

// Le plein écran a son propre bouton, et la barre compacte cache le sien : on
// s'accroche alors à la barre elle-même.
function placeDevices(pop) {
  const visible = (selector) => $$(selector).find((e) => e.offsetWidth);
  const button = state.npOpen ? visible('[data-np="devices"]') : visible('.right-tools [data-act="devices"]') || visible("#topbar");
  let neck = $("body > .pop-neck:not(.closing)");
  const popped = !isMobile() && !!button;
  pop.classList.toggle("popped", popped);
  if (!popped) { pop.removeAttribute("style"); neck?.remove(); return; }
  if (!neck) { neck = popNeck(); document.body.append(neck); }
  popFrom(pop, button.getBoundingClientRect(), neck);
}

// ── Appareils : tes PC enregistrés, pilotés d'un appui ───────────────────
// Enregistrés sur le compte (pas sur ce téléphone) : ils restent dans la
// liste même éteints ; allumés, un appui suffit pour les piloter, d'ici ou
// de n'importe où (via Relais, sans QR code ni même Wi-Fi commun).

const devs = { saved: [], loaded: false, busy: false, queue: null };

async function viewDevices() {
  devs.saved = await api("/connect/saved").catch(() => devs.saved);
  devs.loaded = true;
  startConnect.now?.();
  setTimeout(() => bindDevicesPage());
  return page(`<h1 class="page-title">Appareils</h1>
    <p class="page-sub">Tes PC restent ici, même éteints. Touche-en un pour le piloter, d'où que tu sois.</p>
    <div id="devices-root">${devicesBody()}</div>`);
}

/** Les appareils enregistrés, avec ce qu'ils jouent s'ils sont allumés. */
function devicesList() {
  const live = state.connect.devices;
  const known = state.connect.receivedAt > 0;
  const saved = devs.saved.map((sv) => {
    const l = live.find((d) => d.id === sv.id && !d.is_me);
    // Le nom enregistré (éventuellement renommé) passe avant celui de l'appareil.
    return l ? { ...sv, ...l, name: sv.name, saved: true, online: true } : { ...sv, saved: true, online: known ? false : sv.online, playing: known ? false : sv.playing };
  });
  const ids = new Set(saved.map((d) => d.id));
  const others = live.filter((d) => !d.is_me && !ids.has(d.id)).map((d) => ({ ...d, online: true }));
  return { saved, others };
}

const deviceIcon = (d) => (kindIcon(d.kind));

function deviceStatus(d) {
  if (!d.online) {
    const seen = d.seen_seconds != null ? ` · vu ${since(new Date(Date.now() - d.seen_seconds * 1000).toISOString())}` : "";
    return `Éteint${seen}`;
  }
  const now = deviceNow(d);
  if (now.track && !now.paused) return `<span class="bars"><i></i><i></i><i></i></span> ${esc(now.track.title)}`;
  if (now.track) return `En pause · ${esc(now.track.title)}`;
  return "Allumé · rien en lecture";
}

function deviceRow(d) {
  const chosen = state.connect.control === d.id && d.online;
  return `<div class="dev-row ${d.online ? "" : "off"} ${chosen ? "chosen" : ""}" data-dev-pick="${esc(d.id)}" role="button" tabindex="0">
    <span class="dev-icon">${deviceIcon(d)}</span>
    <span class="dev-text"><b>${esc(d.name)}</b><small>${deviceStatus(d)}</small></span>
    ${d.saved
      ? `${chosen ? `<span class="dev-tag">${icons.check} Piloté</span>` : d.online ? `<span class="dev-go">Piloter</span>` : ""}
         <button class="dev-more" data-dev-menu="${esc(d.id)}" aria-label="Options de ${esc(d.name)}">${icons.more}</button>`
      : `<button class="btn small" data-dev-save="${esc(d.id)}">${icons.plus} Ajouter</button>`}
  </div>`;
}

/** Télécommande de l'appareil choisi : pochette, commandes, volume. */
function deviceRemote(d) {
  const now = deviceNow(d);
  const t = now.track;
  const session = state.connect.session;
  const onScreen = d.id === CAST_ID;
  const sendable = !onScreen && session && session.device_id !== d.id && session.track;
  const volume = state.connect.pendingVolume ?? d.volume ?? 1;
  return `<div class="dev-remote">
    <div class="dev-remote-head"><span class="dev-badge">${deviceIcon(d)} ${esc(d.name)}</span>
      <button class="dev-stop" data-dev-stop>${onScreen ? "Arrêter la diffusion" : "Ne plus piloter"}</button></div>
    ${t ? `<div class="dev-now"><img class="dev-art ${now.paused ? "paused" : ""}" src="${esc(big(t.cover_url, 600))}" alt="">
        <div class="dev-meta"><b>${esc(t.title)}</b><span>${esc(t.artist)}</span></div>
        <div class="dev-progress" data-dev-seek><div class="fill" id="dev-fill"></div></div>
        <div class="dev-times"><span id="dev-cur">${fmt(now.position)}</span><span id="dev-rem">-${fmt(Math.max(0, (t.duration_seconds || 0) - now.position))}</span></div></div>`
      : `<div class="dev-idle">${icons.note}<b>Rien en lecture sur ${esc(d.name)}</b><small>${onScreen ? "Lance un titre dans Sona : il partira sur l'écran." : "Envoie-lui ta musique, ou lance un titre sur le PC."}</small></div>`}
    <div class="dev-ctl">
      <button data-dev-cmd="previous" aria-label="Précédent" ${t ? "" : "disabled"}>${icons.prev}</button>
      <button class="big" data-dev-cmd="toggle" aria-label="Lecture/Pause" ${t ? "" : "disabled"}>${now.paused ? icons.play : icons.pause}</button>
      <button data-dev-cmd="next" aria-label="Suivant" ${t ? "" : "disabled"}>${icons.next}</button>
    </div>
    ${t ? deviceOptions(d) : ""}
    <label class="dev-vol">${icons.speaker}<input type="range" class="slider" data-dev-vol min="0" max="1" step="0.02" value="${volume}" style="--p:${volume * 100}%" aria-label="Volume de ${esc(d.name)}"></label>
    <div class="pill-row center">
      ${t ? `<button class="btn ghost" data-dev-here>${isMobile() ? icons.phone : icons.laptop} Écouter ici</button>` : ""}
      ${sendable ? `<button class="btn" data-dev-send>Envoyer « ${esc(session.track.title)} » sur ${esc(d.name)}</button>` : ""}
    </div>
    ${t ? `<div id="dev-follow"></div>` : ""}
    ${t ? deviceUpNext(d) : ""}
  </div>`;
}

/** Paroles et clip de l'appareil piloté, calés sur sa position. Le bloc est gardé d'un rendu à l'autre : la vidéo ne repart pas. */
const devFollow = { el: null, tab: store.get("sona.devFollow") === "clip" ? "clip" : "lyrics", lyKey: "", ly: null, active: -2, clipKey: "", clip: null };

function devFollowEl() {
  if (devFollow.el) return devFollow.el;
  const el = document.createElement("div");
  el.className = "dev-follow";
  el.innerHTML = `<div class="df-tabs"><button data-df="lyrics">Paroles</button><button data-df="clip">Clip</button></div>
    <div class="df-lyrics"></div>
    <div class="df-clip"><video muted playsinline preload="auto"></video><p class="df-note"></p></div>`;
  el.onclick = (e) => {
    const b = e.target.closest("[data-df]");
    if (!b) return;
    devFollow.tab = b.dataset.df;
    store.set("sona.devFollow", devFollow.tab);
    updateDevFollow();
  };
  return (devFollow.el = el);
}

function updateDevFollow() {
  const slot = $("#dev-follow");
  const dev = chosenDevice();
  const now = deviceNow(dev);
  const t = now.track;
  if (!slot || !t) return;
  const el = devFollowEl();
  if (el.parentNode !== slot) slot.append(el);
  // Le clip passe tout seul devant quand il joue sur l'appareil (et s'efface quand il s'arrête) ; les paroles, c'est au choix.
  const clipOn = !!dev?.clip;
  if (devFollow.clipOn !== clipOn) {
    devFollow.clipOn = clipOn;
    if (clipOn) devFollow.tab = "clip"; else if (devFollow.tab === "clip") devFollow.tab = "lyrics";
  }
  now.clip = clipOn ? dev.clip : 0;
  if (clipOn && devFollow.tab !== "clip") devFollowInfo(t, now.clip);
  const tab = devFollow.tab;
  $$("[data-df]", el).forEach((b) => b.classList.toggle("on", b.dataset.df === tab));
  $(".df-lyrics", el).hidden = tab !== "lyrics";
  $(".df-clip", el).hidden = tab !== "clip";
  if (tab === "lyrics") { $("video", el).pause(); devFollowLyrics($(".df-lyrics", el), t, now); }
  else devFollowClip(el, t, now);
}

function devFollowLyrics(box, t, now) {
  const key = trackKey(t);
  if (devFollow.lyKey !== key) {
    devFollow.lyKey = key;
    devFollow.ly = null;
    devFollow.active = -2;
    box.innerHTML = `<p class="none">Chargement des paroles…</p>`;
    const show = (ly) => {
      if (devFollow.lyKey !== key) return;
      devFollow.ly = ly?.lines?.length ? ly : { lines: [], instrumental: !!ly?.instrumental };
      const l = devFollow.ly;
      box.innerHTML = l.lines.length
        ? l.lines.map((x) => `<p>${x.text ? esc(x.text) : icons.note}</p>`).join("") + `<div class="lyr-foot">${esc(lyricsSourceLabel(l))}</div>`
        : `<p class="none">${l.instrumental ? "Instrumental" : "Pas de paroles pour ce titre."}</p>`;
      box.scrollTop = 0;
    };
    const cached = lyricsCacheGet(t);
    if (cached) show(cached); else lyricsRequest(t).then(show).catch(() => show(null));
  }
  const ly = devFollow.ly;
  if (!ly?.synced || !ly.lines.length) return;
  // Le clip joue : sa position est celle du clip, les paroles se calent en retirant le décalage du morceau dans le clip.
  const shift = now.clip && devFollow.infoKey?.startsWith(`${trackKey(t)}|`) && devFollow.clip?.mix === "ready" && Number.isFinite(devFollow.clip.shift) ? devFollow.clip.shift : 0;
  const i = lyricsActiveIndex(ly.lines, now.position - shift + LYRICS_LEAD + lyricsLatency() + lyricsOffset(t));
  if (i === devFollow.active) return;
  devFollow.active = i;
  const lines = $$("p", box);
  lines.forEach((p, k) => p.classList.toggle("on", k === i));
  const p = lines[i];
  if (p) box.scrollTo({ top: p.offsetTop - box.clientHeight / 2 + p.clientHeight / 2, behavior: "smooth" });
}

/** Fiche du clip du titre (adresses, décalage du morceau dans le clip) : une seule demande par titre et par hauteur. */
function devFollowInfo(t, height) {
  const key = `${trackKey(t)}|${height}`;
  if (devFollow.infoKey === key) return;
  devFollow.infoKey = key;
  devFollow.clip = null;
  api(`/tracks/${encodeURIComponent(t.source)}/${encodeURIComponent(t.source_id)}/clip?h=${height}&q=${encodeURIComponent(state.settings?.quality || "best")}`).then((info) => {
    if (devFollow.infoKey !== key) return;
    devFollow.clip = info;
    // Le son mélangé se prépare pendant que le clip joue : on redemande jusqu'à ce qu'il soit prêt (le décalage des paroles en dépend).
    if (info?.mix === "pending" && (devFollow.polls = (devFollow.polls || 0) + 1) < 8) setTimeout(() => { if (devFollow.infoKey === key) { devFollow.infoKey = ""; devFollowInfo(t, height); } }, 5000);
  }).catch(() => { if (devFollow.infoKey === key) devFollow.infoKey = ""; });
}

function devFollowClip(el, t, now) {
  const wrap = $(".df-clip", el), video = $("video", wrap), note = $(".df-note", wrap);
  // Même hauteur que sur l'appareil : le fichier est déjà prêt sur le serveur, rien à attendre.
  const height = now.clip || 720;
  const key = `${trackKey(t)}|${height}`;
  if (devFollow.clipKey !== key) {
    devFollow.clipKey = key;
    devFollow.videoKey = "";
    video.pause();
    video.src = "";
    note.textContent = "Recherche du clip…";
    devFollow.polls = 0;
  }
  devFollowInfo(t, height);
  const info = devFollow.infoKey === key ? devFollow.clip : null;
  if (info && !info.available) note.textContent = "Pas de clip pour ce titre";
  else if (info && devFollow.videoKey !== key) {
    devFollow.videoKey = key;
    note.textContent = "";
    video.src = `${BASE}${info.video_path}?token=${encodeURIComponent(token)}&h=${height}`;
    video.load();
  }
  if (!info?.available || video.readyState < 1) return;
  // Le clip joue sur l'appareil : sa position est déjà celle du clip. Sinon il joue le morceau, et le clip peut commencer plus tôt ou plus tard (intro).
  const want = Math.max(0, now.clip ? now.position : now.position - npSubs.offset(t));
  const drift = video.currentTime - want;
  if (Math.abs(drift) > 0.5 || (now.paused && Math.abs(drift) > 0.15)) video.currentTime = want;
  if (now.paused || document.hidden) video.pause(); else if (video.paused) video.play().catch(() => {});
}

/** J'aime, aléatoire, répéter — tels que l'appareil les donne (absents s'il ne les donne pas). */
function deviceOptions(d) {
  const opts = [
    d.shuffle != null && `<button class="${d.shuffle ? "on" : ""}" data-dev-opt="shuffle" aria-label="Aléatoire">${icons.shuffle}</button>`,
    d.liked != null && `<button class="${d.liked ? "on" : ""}" data-dev-opt="like" aria-label="J'aime">${d.liked ? icons.heartFill : icons.heart}</button>`,
    d.repeat != null && `<button class="${d.repeat !== "off" ? "on" : ""}" data-dev-opt="repeat" aria-label="Répéter">${icons.repeat}</button>`,
  ].filter(Boolean);
  return opts.length ? `<div class="dev-opts">${opts.join("")}</div>` : "";
}

/** « À suivre » sur l'appareil : sa file, un appui lance le titre dessus. */
function deviceUpNext(d) {
  if (d.id === CAST_ID) return upNextHtml(d, { queue: state.queue, index: state.index, name: state.name });
  const q = devs.queue;
  const key = `${d.id}:${trackKey(deviceNow(d).track || {})}`;
  if (!q || q.key !== key) {
    if (!devs.queueLoading || devs.queueLoading !== key) {
      devs.queueLoading = key;
      api(`/connect/devices/${encodeURIComponent(d.id)}/queue`)
        .then((data) => { devs.queue = { key, data }; })
        .catch(() => { devs.queue = { key, data: null }; })
        .finally(() => { devs.queueLoading = null; renderDevicesPage(); });
    }
    return q?.data ? upNextHtml(d, q.data) : "";
  }
  return q.data ? upNextHtml(d, q.data) : "";
}

function upNextHtml(d, data) {
  const next = (data.queue || []).map((t, i) => ({ t, i })).slice(data.index + 1, data.index + 9);
  if (!next.length) return "";
  return `<div class="dev-next"><h4>À suivre sur ${esc(d.name)}${data.name ? ` · ${esc(data.name)}` : ""}</h4>
    ${next.map(({ t, i }) => `<button class="dev-next-row" data-dev-index="${i}">
      <img src="${esc(big(t.cover_url, 120))}" alt="" loading="lazy"><span><b>${esc(t.title)}</b><small>${esc(t.artist)}</small></span></button>`).join("")}</div>`;
}

/** Options d'un appareil enregistré : le renommer, l'oublier. */
function deviceMenu(id) {
  const d = devs.saved.find((x) => x.id === id);
  if (!d) return;
  const wrap = openSheet(`<h2 class="sheet-title">${esc(d.name)}</h2>
    <form class="ask" id="dev-rename">
      <input class="field" name="name" maxlength="40" value="${esc(d.renamed ? d.name : "")}" placeholder="${esc(d.name)}" aria-label="Nom de l'appareil">
      <p class="muted">Laisse vide pour reprendre le nom donné par l'appareil.</p>
      <div class="pill-row"><button type="button" class="btn ghost" data-cancel>Annuler</button><button class="btn" type="submit">Renommer</button></div>
    </form>
    <button class="btn ghost danger wide" data-forget>${icons.trash} Oublier cet appareil</button>`);
  const form = $("#dev-rename", wrap);
  $("[data-cancel]", wrap).onclick = () => wrap.close();
  form.onsubmit = async (e) => {
    e.preventDefault();
    try {
      const item = await api(`/connect/saved/${encodeURIComponent(id)}`, { method: "PATCH", body: JSON.stringify({ name: form.name.value.trim() }) });
      devs.saved = devs.saved.map((x) => (x.id === id ? item : x));
      wrap.close();
      renderDevicesPage();
    } catch (err) { toast(err.message); }
  };
  $("[data-forget]", wrap).onclick = async () => {
    wrap.close();
    if (!(await confirmSheet(`Oublier ${d.name} ? Il ne reviendra pas tout seul : tu pourras l'ajouter de nouveau quand il sera allumé.`, "Oublier"))) return;
    await api(`/connect/saved/${encodeURIComponent(id)}`, { method: "DELETE" }).catch((err) => toast(err.message));
    devs.saved = devs.saved.filter((x) => x.id !== id);
    if (state.connect.control === id) setControl(null);
    renderDevicesPage();
  };
}

function devicesBody() {
  const { saved, others } = devicesList();
  const chosen = chosenDevice();
  const hint = `<p class="dev-hint">${icons.laptop}<span>Ouvre <b>Sona pour Windows</b> sur ton PC, connecté avec ce compte : il s'ajoute ici tout seul et y reste, même éteint. Les autres appareils (navigateur, iPhone) s'ajoutent avec <b>Ajouter</b>.</span></p>`;
  return `${chosen ? deviceRemote(chosen) : ""}
    <h3 class="set-head">Mes appareils</h3>
    ${saved.length ? `<div class="dev-list">${saved.map(deviceRow).join("")}</div>` : `<div class="dev-empty">Aucun appareil enregistré pour l'instant.</div>`}
    ${others.length ? `<h3 class="set-head">Allumés en ce moment</h3><div class="dev-list">${others.map(deviceRow).join("")}</div>` : ""}
    ${saved.length && !others.length ? "" : hint}`;
}

function renderDevicesPage() {
  const root = $("#devices-root");
  if (!root) return;
  if (document.activeElement?.matches?.("input[data-dev-vol]") && state.connect.pointerDown) return;
  const html = devicesBody();
  if (root._html === html) return;
  root._html = html;
  root.innerHTML = html;
  updateDevicesProgress();
}

function updateDevicesProgress() {
  updateDevFollow();
  const fill = $("#dev-fill");
  if (!fill) return;
  const now = deviceNow(chosenDevice());
  const dur = now.track?.duration_seconds || 0;
  fill.style.width = dur ? `${Math.min(100, (now.position / dur) * 100)}%` : "0%";
  const cur = $("#dev-cur"), rem = $("#dev-rem");
  if (cur) cur.textContent = fmt(now.position);
  if (rem) rem.textContent = `-${fmt(Math.max(0, dur - now.position))}`;
}

/** Choisit un appareil allumé : la télécommande s'affiche en haut. */
function pickDevice(id) {
  const { saved, others } = devicesList();
  const d = [...saved, ...others].find((x) => x.id === id);
  if (!d) return;
  if (!d.online) return toast(`${d.name} est éteint : ouvre Sona dessus pour le piloter.`);
  haptic();
  // Il joue déjà : un seul lecteur à la fois, la musique d'ici s'arrête.
  if (d.playing && audio.src && !audio.paused) audio.pause();
  setControl(d.id);
  renderDevicesPage();
  $("#content")?.scrollTo({ top: 0, behavior: "smooth" });
}

function bindDevicesPage() {
  const root = $("#devices-root");
  if (!root) return;
  updateDevicesProgress();
  const timer = setInterval(updateDevicesProgress, 500);
  onLeave(() => { clearInterval(timer); if (devFollow.el) $("video", devFollow.el)?.pause(); });
  root.onclick = async (e) => {
    const el = (sel) => e.target.closest(sel);
    if (el("[data-dev-save]")) {
      e.stopPropagation();
      const b = el("[data-dev-save]");
      b.disabled = true;
      try {
        const item = await api("/connect/saved", { method: "POST", body: JSON.stringify({ device_id: b.dataset.devSave }) });
        devs.saved = [...devs.saved.filter((x) => x.id !== item.id), item];
        toast(`${item.name} ajouté à tes appareils`);
      } catch (err) { toast(err.message); b.disabled = false; }
      return renderDevicesPage();
    }
    if (el("[data-dev-menu]")) {
      e.stopPropagation();
      return deviceMenu(el("[data-dev-menu]").dataset.devMenu);
    }
    if (el("[data-dev-stop]")) { setControl(null); return renderDevicesPage(); }
    const target = chosenDevice();
    if (el("[data-dev-cmd]") && target) {
      haptic();
      const cmd = el("[data-dev-cmd]").dataset.devCmd;
      return sendCommand(target.id, cmd === "toggle" ? (deviceNow(target).paused ? "play" : "pause") : cmd);
    }
    if (el("[data-dev-opt]") && target) {
      haptic();
      const opt = el("[data-dev-opt]").dataset.devOpt;
      // Réponse immédiate à l'écran ; l'appareil confirme à son prochain relevé.
      if (opt === "shuffle") { target.shuffle = !target.shuffle; devs.queue = null; }
      if (opt === "like") target.liked = !target.liked;
      if (opt === "repeat") target.repeat = target.repeat === "off" ? "one" : "off";
      renderDevicesPage();
      return sendCommand(target.id, opt, { shown: true });
    }
    if (el("[data-dev-index]") && target) {
      haptic();
      const index = Number(el("[data-dev-index]").dataset.devIndex);
      devs.queue = null;
      return sendCommand(target.id, "play_index", { index });
    }
    if (el("[data-dev-seek]") && target) {
      const dur = deviceNow(target).track?.duration_seconds;
      if (!dur) return;
      const rect = el("[data-dev-seek]").getBoundingClientRect();
      return sendCommand(target.id, "seek", { position: ((e.clientX - rect.left) / rect.width) * dur });
    }
    if (el("[data-dev-here]") && target) {
      if (cast.screen) return castEnd({ here: true });
      const now = deviceNow(target);
      setControl(null);
      if (state.connect.session?.device_id === target.id) resumeHere();
      else if (now.track) {
        // Sa file entière, pas seulement le titre en cours. La pause lui arrive quand la musique joue ici.
        const q = await api(`/connect/devices/${encodeURIComponent(target.id)}/queue`).catch(() => null);
        if (q?.queue?.length) playFrom(q.queue, q.index, now.position, q.name);
        else playFrom([now.track], 0, now.position, "");
      }
      return toast(`Musique reprise ici depuis ${target.name}`);
    }
    if (el("[data-dev-send]") && target) return sendHere(target);
    const row = el("[data-dev-pick]");
    if (row) pickDevice(row.dataset.devPick);
  };
  root.onkeydown = (e) => {
    const row = e.target.closest("[data-dev-pick]");
    if (row && (e.key === "Enter" || e.key === " ")) { e.preventDefault(); pickDevice(row.dataset.devPick); }
  };
  root.oninput = (e) => {
    if (!e.target.matches("[data-dev-vol]")) return;
    e.target.style.setProperty("--p", `${e.target.value * 100}%`);
    state.connect.pendingVolume = +e.target.value;
  };
  root.onchange = (e) => {
    const target = chosenDevice();
    if (!e.target.matches("[data-dev-vol]") || !target) return;
    sendCommand(target.id, "volume", { volume: +e.target.value });
    setTimeout(() => { state.connect.pendingVolume = null; }, 6000);
  };
}

// ── État de Sona : ce qui marche, et sinon pourquoi ───────────────────────

async function viewStatus() {
  setTimeout(() => {
    // Un relevé tout de suite (celui en cours peut attendre 25 s une nouveauté).
    startConnect.now?.();
    refreshStatus();
    setTimeout(refreshStatus, 1200);
    const timer = setInterval(refreshStatus, 5000);
    onLeave(() => clearInterval(timer));
  });
  return page(`<h1 class="page-title">État de Sona</h1>
    <p class="page-sub">Chaque élément en vert marche ; sinon, la raison est juste en dessous.</p>
    <div id="status-root"><p class="muted">Vérification…</p></div>`);
}

const statusRow = (level, title, detail = "") => `<div class="set-row st-row"><span class="st-dot ${level}" aria-label="${{ ok: "OK", warn: "Attention", bad: "Problème", off: "Inactif" }[level]}"></span>
  <span class="set-text"><b>${esc(title)}</b>${detail ? `<small>${esc(detail)}</small>` : ""}</span></div>`;

const agoText = (ms) => (ms < 5000 ? "à l'instant" : since(new Date(Date.now() - ms).toISOString()));

async function refreshStatus() {
  if (!$("#status-root")) return;
  const [health, saved, ds] = await Promise.all([
    api("/health").catch((e) => ({ error: e.message || "Injoignable" })),
    api("/connect/saved").catch(() => null),
    desktop?.status ? desktop.status().catch(() => null) : null,
  ]);
  const root = $("#status-root");
  if (!root) return;
  const c = state.connect;
  const groups = [];

  groups.push(["Sona", [
    health.error ? statusRow("bad", "Serveur Sona", `Injoignable : ${health.error}`) : statusRow("ok", "Serveur Sona", `En ligne · version ${health.version || "?"}`),
    !health.error && ({
      ok: statusRow("ok", "Lecture", "Tout fonctionne"),
      degraded: statusRow("warn", "Lecture", "Perturbée : certains titres peuvent mettre du temps à se lancer"),
      down: statusRow("bad", "Lecture", "En panne côté serveur"),
    }[health.streaming] || statusRow("off", "Lecture", "État inconnu")),
    statusRow("ok", "Compte", `Connecté : ${account.display_name || account.username}`),
  ]]);

  const others = otherDevices();
  const chosen = chosenDevice();
  const fresh = c.lastOk && Date.now() - c.lastOk < 45000;
  groups.push(["Relais", [
    fresh ? statusRow("ok", "Synchronisation", `À jour (${agoText(Date.now() - c.lastOk)})`)
      : c.lastError ? statusRow("bad", "Synchronisation", `${c.lastError} (${agoText(Date.now() - c.lastErrorAt)})`)
      : statusRow("warn", "Synchronisation", "En attente du serveur…"),
    others.length ? statusRow("ok", "Appareils allumés", others.map((d) => d.name).join(", ")) : statusRow("off", "Appareils allumés", "Aucun autre appareil Sona ouvert en ce moment"),
    saved ? statusRow(saved.length ? "ok" : "off", "Appareils enregistrés", saved.length
      ? `${plural(saved.length, "appareil")} · ${saved.filter((d) => others.some((o) => o.id === d.id)).length} allumé(s)` : "Aucun pour l'instant") : "",
    c.control ? (chosen ? statusRow("ok", "Appareil piloté", `Tu pilotes ${chosen.name}`)
      : statusRow("warn", "Appareil piloté", `${(saved || []).find((d) => d.id === c.control)?.name || "L'appareil choisi"} est éteint : ouvre Sona dessus`)) : "",
  ]]);

  if (ds) {
    const u = ds.updates || {};
    const r = ds.remote || {};
    const d = ds.discord || {};
    groups.push([`Sona pour ${desktop.platform === "darwin" ? "Mac" : "Windows"}`, [
      u.available && u.latest ? statusRow("warn", "Version", `${ds.version} · la ${u.latest.version} est disponible (Réglages → Mises à jour)`)
        : u.error ? statusRow("warn", "Version", `${ds.version} · vérification impossible : ${u.error}`)
        : statusRow("ok", "Version", `${ds.version} · à jour`),
      ds.streamDeck ? statusRow("ok", "Stream Deck", `Plugin connecté ${agoText(Date.now() - ds.streamDeck.since)}`)
        : !r.enabled ? statusRow("off", "Stream Deck", "Désactivé dans les réglages")
        : !r.running ? statusRow("bad", "Stream Deck", r.error || "Sona n'a pas pu ouvrir le lien avec le plugin")
        : statusRow("off", "Stream Deck", "Plugin non connecté : installe-le (version Windows, fichier .streamDeckPlugin) et ouvre le logiciel Stream Deck"),
      !d.wanted ? statusRow("off", "Statut Discord", "Désactivé")
        : d.connected ? statusRow("ok", "Statut Discord", "Connecté : « Écoute Sona » sur ton profil")
        : statusRow("warn", "Statut Discord", d.error || "Connexion à Discord…"),
      ds.shortcuts?.refused?.length ? statusRow("warn", "Raccourcis clavier", `${plural(ds.shortcuts.refused.length, "raccourci déjà pris", "raccourcis déjà pris")} par une autre app`)
        : statusRow(ds.shortcuts?.count ? "ok" : "off", "Raccourcis clavier", ds.shortcuts?.count ? plural(ds.shortcuts.count, "raccourci actif", "raccourcis actifs") : "Aucun"),
      ds.iphone?.available ? statusRow("ok", "Sona sur l'iPhone", ds.iphone.devices ? plural(ds.iphone.devices, "iPhone vu", "iPhone vus") : "Aucun iPhone branché ou sur le Wi-Fi")
        : statusRow("warn", "Sona sur l'iPhone", "Module iPhone absent de cette version"),
    ]]);
  }
  root.innerHTML = groups.map(([title, rows]) => `<h3 class="set-head">${esc(title)}</h3><div class="set-group">${rows.filter(Boolean).join("")}</div>`).join("");
}

// ── Feuilles et menus (comme les feuilles d'iOS) ─────────────────────────
// Téléphone : la feuille monte du bas et se ferme en glissant ; ordinateur :
// une fenêtre au centre.

function openSheet(html, { cls = "", onClose } = {}) {
  const wrap = document.createElement("div");
  // Tous les menus ouverts depuis Sessions partagent le même habillage.
  wrap.className = `sheet-wrap ${cls}${location.hash.startsWith("#/party") ? " ss" : ""}`;
  wrap.innerHTML = `<div class="sheet-backdrop"></div><div class="sheet" role="dialog" aria-modal="true"><div class="sheet-grab"><span></span></div><div class="sheet-body">${html}</div></div>`;
  document.body.append(wrap);
  requestAnimationFrame(() => wrap.classList.add("open"));
  const sheet = $(".sheet", wrap);
  const close = () => {
    if (wrap._closed) return;
    wrap._closed = true;
    wrap.classList.remove("open");
    wrap.classList.add("closing");
    document.removeEventListener("keydown", onKey);
    setTimeout(() => wrap.remove(), 320);
    onClose?.();
  };
  const onKey = (e) => { if (e.key === "Escape") { e.stopPropagation(); close(); } };
  document.addEventListener("keydown", onKey);
  $(".sheet-backdrop", wrap).onclick = close;
  // Glisser la feuille vers le bas la ferme.
  let startY = null;
  sheet.addEventListener("touchstart", (e) => {
    const body = $(".sheet-body", sheet);
    startY = (e.target.closest(".sheet-grab") || body.scrollTop <= 0) && !e.target.closest("input, textarea") ? e.touches[0].clientY : null;
  }, { passive: true });
  sheet.addEventListener("touchmove", (e) => {
    if (startY == null) return;
    const dy = e.touches[0].clientY - startY;
    if (dy > 0) { sheet.style.transition = "none"; sheet.style.transform = `translateY(${dy}px)`; }
  }, { passive: true });
  sheet.addEventListener("touchend", (e) => {
    if (startY == null) return;
    const dy = e.changedTouches[0].clientY - startY;
    sheet.style.transition = "";
    sheet.style.transform = "";
    if (dy > 110) close();
    startY = null;
  });
  wrap.close = close;
  return wrap;
}

// Ordinateur : un menu sort du bouton qui l'a demandé. Sa place est retenue au clic,
// la barre pouvant se redessiner avant que le menu arrive.
let press = null;
for (const type of ["click", "contextmenu"]) addEventListener(type, (e) => {
  // Un choix qui ouvre un sous-menu : celui-ci sort du même bouton.
  if (e.target.closest(".sheet-wrap.drop")) { if (press) press.at = Date.now(); return; }
  const button = type === "click" && e.target.closest("button, a, [role=button]");
  const shown = button && ((button.closest(".sb") && button.querySelector(".sb-ico")) || button); // menu replié : seule l'icône se voit
  const rect = shown ? shown.getBoundingClientRect() : e.clientX || e.clientY ? new DOMRect(e.clientX, e.clientY) : null;
  press = rect && !e.target.closest(".sheet-wrap") ? { rect, at: Date.now() } : null;
}, true);

function popNeck() {
  const neck = document.createElement("div");
  neck.className = "pop-neck";
  return neck;
}

// Le contour du bouton et sa languette : une seule forme, ouverte du côté du panneau.
// Repère local : le bouton en haut (0 → bh), le bord du panneau en H.
function neckSvg(width, bh, H, L, R, c, w) {
  const f = 9, k = 4, r = Math.min(9, bh / 2), a = c - w / 2, b = c + w / 2;
  const flareIn = `M${a - f} ${H + .5}Q${a} ${H + .5} ${a} ${H - f}`;
  const flareOut = `V${H - f}Q${b} ${H + .5} ${b + f} ${H + .5}`;
  const line = `${flareIn}V${bh + k}Q${a} ${bh - .5} ${a - k} ${bh - .5}H${L + r}Q${L + .5} ${bh - .5} ${L + .5} ${bh - r}V${r}Q${L + .5} .5 ${L + r} .5`
    + `H${R - r}Q${R - .5} .5 ${R - .5} ${r}V${bh - r}Q${R - .5} ${bh - .5} ${R - r} ${bh - .5}H${b + k}Q${b} ${bh - .5} ${b} ${bh + k}${flareOut}`;
  return `<svg width="${width}" height="${H + 2}" aria-hidden="true">
    <rect class="chip" x="${L + .5}" y=".5" width="${R - L - 1}" height="${bh - 1}" rx="${r}"/>
    <path class="f" d="${flareIn}V${bh - .5}H${b}${flareOut}V${H + 2}H${a - f}Z"/><path class="l" d="${line}"/></svg>`;
}

// Le panneau s'ouvre du côté où il y a la place, sans quitter la fenêtre, d'un seul tenant
// avec un petit bouton (pas avec une ligne entière ni un clic droit).
function popFrom(panel, a, neck) {
  const tab = a.width > 0 && a.width <= 300;
  const pad = tab ? 3 : 0, gap = tab ? 14 : 8;
  const up = a.top > innerHeight / 2;
  panel.classList.toggle("from-below", up);
  const top = a.top - pad, bottom = a.bottom + pad;
  const width = panel.offsetWidth;
  const center = a.left + a.width / 2;
  const wanted = !a.width ? a.left : !tab ? a.right - width : center > innerWidth / 2 ? center + 56 - width : center - 56;
  const left = Math.max(6, Math.min(wanted, innerWidth - width - 6));
  // Clic droit : le menu part du curseur et remonte dans la fenêtre plutôt que d'être rogné.
  if (!a.width) {
    Object.assign(panel.style, { left: `${left}px`, right: "auto", bottom: "auto", maxHeight: `${innerHeight - 12}px` });
    panel.style.top = `${Math.max(6, Math.min(a.top, innerHeight - panel.offsetHeight - 6))}px`;
    neck.hidden = true;
    return;
  }
  Object.assign(panel.style, {
    left: `${left}px`, right: "auto",
    top: up ? "auto" : `${bottom + gap}px`, bottom: up ? `${innerHeight - top + gap}px` : "auto",
    maxHeight: `${(up ? top : innerHeight - bottom) - gap - 10}px`,
  });
  neck.hidden = !tab;
  neck.classList.toggle("up", up);
  if (!tab) return;
  const bh = bottom - top, H = bh + gap;
  const w = Math.max(18, Math.min(36, a.width + 2 * pad - 26));
  const x = Math.min(a.left - pad, center - w / 2 - 9) - 1;
  const span = Math.max(a.right + pad, center + w / 2 + 9) + 1 - x;
  Object.assign(neck.style, { left: `${x}px`, top: `${up ? top - gap - 2 : top}px` });
  neck.innerHTML = neckSvg(span, bh, H, a.left - pad - x, a.right + pad - x, center - x, w);
}

/** Menu d'actions : [{ icon, label, sub, run, danger, checked }]. */
/** `"|"` dans la liste sépare deux groupes ; un groupe resté vide ne laisse pas de trait en double. */
function actionSheet(title, items, { header = "", cls = "" } = {}) {
  const list = items.filter(Boolean).filter((item, i, all) => item !== "|"
    || (i > 0 && all[i - 1] !== "|" && all.slice(i + 1).some((next) => next !== "|")));
  const wrap = openSheet(`${header || (title ? `<h2 class="sheet-title">${esc(title)}</h2>` : "")}
    <div class="menu">${list.map((item, i) => item === "|" ? "<hr>" : `<button class="menu-item ${item.danger ? "danger" : ""}" data-mi="${i}">
      <span class="mi-icon">${item.icon || ""}</span><span class="mi-text"><span class="mi-label">${esc(item.label)}</span>${item.sub ? `<span class="mi-sub">${esc(item.sub)}</span>` : ""}</span>
      ${item.checked ? `<span class="mi-check">${icons.check}</span>` : ""}</button>`).join("")}</div>`, { cls });
  if (!isMobile() && press && Date.now() - press.at < 4000) {
    const neck = popNeck();
    wrap.classList.add("drop");
    wrap.append(neck);
    popFrom($(".sheet", wrap), press.rect, neck);
    addEventListener("resize", wrap.close, { once: true });
  }
  $$("[data-mi]", wrap).forEach((b) => (b.onclick = async () => {
    haptic();
    wrap.close();
    try { await list[+b.dataset.mi].run?.(); } catch (e) { toast(e.message); }
  }));
  return wrap;
}

/** `file` : propose aussi de choisir un fichier ; la promesse rend alors le `File`. */
function askText({ title, placeholder = "", value = "", confirm = "OK", hint = "", file = "", fileLabel = "", link = null, numeric = false }) {
  return new Promise((resolve) => {
    let done = false;
    const finish = (v) => { if (done) return; done = true; resolve(v); wrap.close(); };
    const wrap = openSheet(`<h2 class="sheet-title">${esc(title)}</h2>
      ${hint ? `<p class="muted">${esc(hint)}</p>` : ""}
      <form class="ask"><input class="field" name="v" value="${esc(value)}" placeholder="${esc(placeholder)}" autocomplete="off"${numeric ? ' inputmode="numeric"' : ""} required>
      ${file ? `<div class="pill-row"><label class="btn ghost">${esc(fileLabel)}<input type="file" accept="${esc(file)}" hidden></label>${link ? `<a class="btn ghost" href="${esc(link[0])}" target="_blank" rel="noopener">${esc(link[1])}</a>` : ""}</div>` : ""}
      <div class="pill-row"><button type="button" class="btn ghost" data-cancel>Annuler</button><button class="btn" type="submit">${esc(confirm)}</button></div></form>`,
      { onClose: () => { if (!done) { done = true; resolve(null); } } });
    const input = $("input", wrap);
    setTimeout(() => { input.focus(); input.select(); }, 250);
    $("form", wrap).onsubmit = (e) => { e.preventDefault(); finish(input.value.trim() || null); };
    if (file) $("input[type=file]", wrap).onchange = (e) => finish(e.target.files[0] || null);
    $("[data-cancel]", wrap).onclick = () => finish(null);
  });
}

function confirmSheet(text, confirm = "Confirmer") {
  return new Promise((resolve) => {
    let done = false;
    const wrap = openSheet(`<h2 class="sheet-title">${esc(text)}</h2>
      <div class="pill-row"><button class="btn ghost" data-no>Annuler</button><button class="btn danger" data-yes>${esc(confirm)}</button></div>`,
      { cls: "confirm-sheet", onClose: () => { if (!done) { done = true; resolve(false); } } });
    $("[data-yes]", wrap).onclick = () => { done = true; resolve(true); wrap.close(); };
    $("[data-no]", wrap).onclick = () => { done = true; resolve(false); wrap.close(); };
  });
}

// ── Menu d'un titre ──────────────────────────────────────────────────────

/** `queued` : la place du titre quand on le prend dans la file d'attente. */
function trackMenu(t, ctx = null, index = -1, queued = -1) {
  if (!t) return;
  const liked = state.liked.has(trackKey(t));
  const playing = sameTrack(t, state.queue[state.index]);
  const waiting = queued > state.index;
  // Déjà dans la file : on le déplace ou on le retire, sans en faire une copie.
  const requeue = (next) => {
    const i = state.queue.indexOf(t);
    if (i <= state.index) return;
    state.queue.splice(i, 1);
    if (next) state.queue.splice(state.index + 1, 0, t);
    renderQueue(); startConnect.now?.();
  };
  const entry = ctx?.entries?.[index];
  const header = `<div class="menu-head"><img src="${esc(big(t.cover_url, 200))}" alt=""><div style="min-width:0"><div class="t">${esc(t.title)}</div><div class="s">${esc([t.artist, t.album].filter(Boolean).join(" · "))}</div></div></div>`;
  actionSheet("", [
    !playing && { icon: icons.nextUp, label: "Lire ensuite", run: () => (waiting ? requeue(true) : playNext(t)) },
    !playing && !waiting && { icon: icons.queue, label: "Ajouter à la file d'attente", run: () => addToQueue(t) },
    waiting && { icon: icons.close, label: "Retirer de la file d'attente", run: () => requeue(false) },
    { icon: icons.plus, label: "Ajouter à une playlist…", run: () => addToPlaylistSheet([t]) },
    { icon: liked ? icons.heartFill : icons.heart, label: liked ? "Retirer des favoris" : "Ajouter aux favoris", run: () => toggleLike(t) },
    "|",
    t.artist_source_id && { icon: icons.user, label: "Aller à l'artiste", run: () => { closeNowPlaying(); go(`#/artist/${artistSrc(t)}/${t.artist_source_id}`); } },
    t.album_source_id && { icon: icons.note, label: "Aller à l'album", run: () => { closeNowPlaying(); go(`#/album/${t.source}/${t.album_source_id}`); } },
    t.artist_source_id && { icon: icons.sparkles, label: "Si tu aimes ce titre…", sub: "Une radio d'artistes proches que tu n'as jamais écoutés", run: () => startDiscoverRadio(t) },
    { icon: icons.quote, label: "Crédits du titre", run: () => creditsSheet(t) },
    SonaVis.can(t) && { icon: icons.sonaStar, label: "Sonavis : noter ce titre", sub: "Étoiles et avis de la communauté", run: () => SonaVis.open(t) },
    "|",
    playing && { icon: icons.sparkles, label: "Réagir à cet instant", sub: "Tes amis verront ta réaction à ce moment du titre", run: () => addMoment(t) },
    playing && { icon: icons.moon, label: sleep.until ? `Minuteur : ${sleepLabel()}` : "Minuteur de sommeil", run: sleepMenu },
    playing && !desktop && { icon: Voiture.icon(), label: "Mode voiture", sub: "De très gros boutons, l'écran reste allumé", run: Voiture.open },
    playing && { icon: icons.tv, label: "Diffuser sur la TV ou la PS5", run: openCast },
    party.state && { icon: icons.headphones, label: party.state.is_host ? "Jouer ensuite dans la session" : "Proposer à la session", run: () => partyPropose(t) },
    ...otherDevices().filter((d) => d.kind !== "iphone" || d.id === state.connect.control).map((d) => ({
      icon: kindIcon(d.kind), label: `Écouter sur ${d.name}`,
      run: () => playOnDevice(d, ctx?.tracks?.length ? ctx.tracks : [t], ctx?.tracks?.length ? Math.max(0, index) : 0, ctx?.name),
    })),
    "|",
    offline.supported && { icon: icons.download, label: offlineHas(t) ? "Supprimer le téléchargement" : "Télécharger pour l'écoute hors ligne",
      run: () => (offlineHas(t) ? offlineRemove(t).then(() => toast("Téléchargement supprimé")) : offlineDownload(t)) },
    desktop?.saveTrack && { icon: icons.download, label: "Enregistrer sur le PC", sub: "Fichier dans Musique\\Sona", run: () => saveToPc(t) },
    { icon: icons.share, label: "Partager un lien Sona…", sub: "Page publique : pochette et extraits de 30 s", run: () => sonaShareSheet({ kind: "track", source: t.source, id: t.source_id, title: t.title, subtitle: t.artist, cover_url: t.cover_url }) },
    { icon: icons.globe, label: "Copier le lien de la plateforme", run: () => shareTrack(t) },
    "|",
    t.exclusive && t.versions > 1 && { icon: icons.wave, label: "Qualité", sub: exclVersionLabel(t), run: () => exclusiveQualitySheet(t) },
    t.exclusive && t.versions === 1 && t.quality && { icon: icons.wave, label: "Qualité", sub: t.quality },
    ...(playing ? npClip.menu(t) : []),
    ...(playing ? npSubs.menu(t) : []),
    playing && isOwner() && t.source !== "upload" && { icon: icons.flag, label: "Mauvaise version ?", sub: "Clip, live, remix… : une autre source est cherchée", run: () => reportWrongVersion(t) },
    isOwner() && { icon: icons.pulse, label: "Diagnostic de lecture", sub: "Ce que le serveur trouve pour ce titre, et pourquoi il l'écarte", run: () => diagnoseTrack(t) },
    "|",
    t.exclusive && account?.is_admin && { icon: icons.sparkles, label: "Modifier l'exclu", run: () => exclusiveSheet(t) },
    entry && ctx.playlist?.can_edit && { icon: icons.trash, label: "Retirer de cette playlist", danger: true, run: async () => {
      await api(`/me/playlists/${ctx.playlist.id}/tracks/${entry.entry_id}`, { method: "DELETE" });
      toast("Retiré de la playlist"); route();
    } },
    t.source === "upload" && { icon: icons.trash, label: "Supprimer ce fichier", danger: true, run: () => deleteUpload(t) },
    t.exclusive && account?.is_admin && { icon: icons.trash, label: "Supprimer l'exclu", danger: true, run: () => deleteExclusive(t) },
  ], { header });
}

/** Lance des titres sur un autre appareil (Relais) et le pilote. */
async function playOnDevice(d, tracks, index = 0, name = "") {
  // 150 titres au plus : une fenêtre autour du titre choisi (au-delà du 150ᵉ, un autre se lançait).
  const first = Math.max(0, Math.min(index - 20, tracks.length - 150));
  const queue = tracks.slice(first, first + 150).map(cleanTrack);
  try {
    await api("/connect/command", { method: "POST", body: JSON.stringify({
      device_id: deviceId, target: d.id, action: "play_tracks", queue, index: Math.min(index - first, queue.length - 1), name: name || null,
    }) });
    setControl(d.id);
    flight("out", queue[Math.min(index - first, queue.length - 1)], d.name);
    expectHandoff(d, `Lecture sur ${d.name}`);
    setTimeout(() => startConnect.now?.(), 700);
  } catch (e) { toast(e.message); }
}

/** Lien d'écoute d'un titre : sa page Deezer ou YouTube Music, sinon une recherche. */
function trackLink(t) {
  if (t.source === "deezer" && /^\d+$/.test(String(t.source_id))) return `https://www.deezer.com/track/${t.source_id}`;
  if (["youtube", "ytmusic"].includes(t.source) && t.source_id) return `https://music.youtube.com/watch?v=${encodeURIComponent(t.source_id)}`;
  return `https://music.youtube.com/search?q=${encodeURIComponent(`${t.artist} ${t.title}`)}`;
}

const shareText = (t) => `${t.title} — ${t.artist}\n${trackLink(t)}`;

async function shareTrack(t) {
  const text = shareText(t);
  try {
    if (navigator.share && !desktop) await navigator.share({ title: t.title, text: `${t.title} — ${t.artist} (via Sona)`, url: trackLink(t) });
    else { await navigator.clipboard.writeText(text); toast("Lien copié"); }
  } catch {}
}

// ── Liens de partage (page publique : pochette et extraits de 30 s) ───────
const SHARE_VALIDITY = [[null, "Sans limite"], [24, "24 h"], [168, "7 jours"], [720, "30 jours"]];
const SHARE_KINDS = { track: "Titre", album: "Album", playlist: "Playlist" };

/** « Partager » : un lien vers une page publique en lecture seule — jamais
 * le titre complet (Sona est privé) ; les membres l'ouvrent dans Sona. */
function sonaShareSheet(target) {
  let validity = null;
  const wrap = openSheet(`<h2 class="sheet-title">Partager</h2>
    <div class="share-card"><img src="${esc(big(target.cover_url, 200))}" alt="" onerror="this.style.visibility='hidden'">
      <div><small>${esc(SHARE_KINDS[target.kind] || "")}</small><b>${esc(target.title)}</b><span>${esc(target.subtitle || "")}</span></div></div>
    <h3 class="set-head">Validité du lien</h3>
    <div class="chips share-validity">${SHARE_VALIDITY.map(([h, label]) => `<button class="chip ${h === null ? "on" : ""}" data-validity="${h ?? ""}">${label}</button>`).join("")}</div>
    <div class="share-result"><button class="btn wide" data-share-create>${icons.share} Créer le lien</button></div>
    <p class="muted small-note">Sans compte Sona, on voit la pochette et des extraits officiels de 30 s, jamais le titre complet. Les membres l'ouvrent dans l'app, sur le site ou dans Telegram. Révocable à tout moment dans Réglages › Liens de partage.</p>`, { cls: "share-sheet" });
  const result = $(".share-result", wrap);
  const reset = () => { result.innerHTML = `<button class="btn wide" data-share-create>${icons.share} Créer le lien</button>`; };
  $(".share-validity", wrap).onclick = (e) => {
    const chip = e.target.closest("[data-validity]");
    if (!chip) return;
    validity = chip.dataset.validity ? Number(chip.dataset.validity) : null;
    $$("[data-validity]", wrap).forEach((c) => c.classList.toggle("on", c === chip));
    reset();
  };
  result.onclick = async (e) => {
    if (e.target.closest("[data-share-create]")) {
      e.target.closest("button").disabled = true;
      try {
        const link = await api("/me/shares", { method: "POST", body: JSON.stringify({ kind: target.kind, source: target.source, id: String(target.id), expires_in_hours: validity }) });
        result.innerHTML = `<div class="share-url" data-share-url>${esc(link.url)}</div>
          <div class="pill-row"><button class="btn" data-share-copy>${icons.check} Copier</button>${navigator.share && !desktop ? `<button class="btn ghost" data-share-native>${icons.share} Partager</button>` : ""}<a class="btn ghost" href="${esc(link.url)}" target="_blank" rel="noopener">Voir la page</a></div>`;
        result.dataset.url = link.url;
      } catch (err) { toast(err.message); reset(); }
      return;
    }
    const url = result.dataset.url;
    if (e.target.closest("[data-share-copy]")) { try { await navigator.clipboard.writeText(url); haptic(); toast("Lien copié"); } catch { toast(url); } }
    if (e.target.closest("[data-share-native]")) { try { await navigator.share({ title: target.title, text: `${target.title}${target.subtitle ? ` — ${target.subtitle}` : ""}`, url }); } catch {} }
  };
}

/** Réglages › Liens de partage : les liens actifs, leurs vues, la révocation. */
async function shareLinksSheet() {
  const links = await api("/me/shares").catch((e) => { toast(e.message); return null; });
  if (!links) return;
  const row = (l) => `<div class="share-row" data-token="${esc(l.token)}"><img src="${esc(big(l.cover_url, 120))}" alt="" onerror="this.style.visibility='hidden'">
    <div><b>${esc(l.title)}</b><span>${esc([SHARE_KINDS[l.kind], plural(l.views, "vue"), !l.active ? "expiré" : l.expires_at ? `jusqu'au ${new Date(l.expires_at).toLocaleDateString("fr-FR")}` : ""].filter(Boolean).join(" · "))}</span></div>
    <button class="tbtn small" data-share-copy-row title="Copier le lien">${icons.check}</button><button class="tbtn small" data-share-revoke title="Révoquer">${icons.trash}</button></div>`;
  const wrap = openSheet(`<h2 class="sheet-title">Liens de partage</h2>
    <div class="share-list">${links.length ? links.map(row).join("") : `<p class="muted">Aucun lien. Partage un titre, un album ou une playlist depuis son menu « ⋯ ».</p>`}</div>`);
  $(".share-list", wrap).onclick = async (e) => {
    const rowEl = e.target.closest("[data-token]");
    if (!rowEl) return;
    const link = links.find((l) => l.token === rowEl.dataset.token);
    if (e.target.closest("[data-share-copy-row]")) { try { await navigator.clipboard.writeText(link.url); toast("Lien copié"); } catch { toast(link.url); } }
    if (e.target.closest("[data-share-revoke]")) {
      if (!(await confirmSheet(`Révoquer le lien de « ${link.title} » ? La page publique disparaîtra.`, "Révoquer"))) return;
      try { await api(`/me/shares/${link.token}`, { method: "DELETE" }); rowEl.remove(); toast("Lien révoqué"); } catch (err) { toast(err.message); }
    }
  };
}

/** Lien de partage reçu (« Ouvrir dans Sona ») : l'album s'ouvre, un titre
 * ou une playlist s'affiche avec ses titres. */
async function viewShared(token) {
  $("#content").innerHTML = skeleton("");
  const shared = await api(`/shares/${encodeURIComponent(token)}`);
  if (shared.kind === "album") { go(`#/album/${shared.source}/${shared.id}`); return null; }
  const list = register(shared.tracks, shared.title);
  setTimeout(() => $("[data-addall-shared]")?.addEventListener("click", () => addToPlaylistSheet(shared.tracks)));
  return page(hero({
    cover: shared.cover_url, kind: `${SHARE_KINDS[shared.kind] || ""} partagé${shared.kind === "playlist" ? "e" : ""}`, title: shared.title,
    by: shared.subtitle || "", info: plural(shared.tracks.length, "titre"), list,
    extra: `<button class="btn ghost icon-only" data-addall-shared title="Ajouter à une playlist">${icons.plus}</button>`,
  }) + trackTable(shared.tracks, shared.title, { showAlbum: true }));
}

async function addToPlaylistSheet(tracks) {
  tracks = tracks.filter((t) => t?.source && t?.source_id);
  if (!tracks.length) return;
  const playlists = (await api("/me/playlists").catch(() => state.playlists)).filter((p) => p.can_edit !== false && p.import_status !== "importing");
  const wrap = openSheet(`<h2 class="sheet-title">Ajouter à une playlist</h2>
    <p class="muted">${tracks.length > 1 ? plural(tracks.length, "titre") : `« ${esc(tracks[0].title)} »`}</p>
    <div class="menu">
      <button class="menu-item" data-new><span class="mi-icon">${icons.plus}</span><span class="mi-text"><span class="mi-label">Nouvelle playlist</span></span></button>
      ${playlists.map((p) => `<button class="menu-item" data-pl="${p.id}"><img class="mi-thumb" src="${esc(p.cover_url || (p.covers || [])[0] || "icons/icon-192.png")}" alt="">
        <span class="mi-text"><span class="mi-label">${esc(p.name)}</span><span class="mi-sub">${plural(p.track_count, "titre")}${p.is_owner === false ? ` · de ${esc(p.owner_name || "un ami")}` : ""}</span></span></button>`).join("")}
    </div>`);
  $("[data-new]", wrap).onclick = () => { wrap.close(); newPlaylist(tracks); };
  $$("[data-pl]", wrap).forEach((b) => (b.onclick = async () => {
    wrap.close();
    try {
      const got = await api(`/me/playlists/${b.dataset.pl}/tracks`, { method: "POST", body: JSON.stringify({ tracks: tracks.map(cleanTrack) }) });
      haptic();
      toast(`Ajouté à « ${got.name} »`);
      loadSidebar();
    } catch (e) { toast(e.message); }
  }));
}

async function reportWrongVersion(t) {
  try {
    await api(`/stream/${encodeURIComponent(t.source)}/${encodeURIComponent(t.source_id)}/wrong-version`, { method: "POST" });
    toast("Source écartée : on relance avec une autre");
    if (sameTrack(t, state.queue[state.index])) playAt(state.index);
  } catch (e) { toast(e.message); }
}

/** « Diagnostic de lecture » (admin) : le serveur relance la préparation du
 * titre et raconte chaque source essayée — de quoi comprendre un titre qui ne
 * se lance pas sans lire les journaux du serveur. */
async function diagnoseTrack(t) {
  const wrap = openSheet(`<h2 class="sheet-title">Diagnostic de lecture</h2>
    <p class="muted">« ${esc(t.title)} » — ${esc(t.artist)}</p>
    <div data-diag></div>`);
  const box = $("[data-diag]", wrap);
  const path = `/admin/diagnose/${encodeURIComponent(t.source)}/${encodeURIComponent(t.source_id)}`;
  const dur = (d) => (d ? fmt(d) : "?");
  const row = (title, sub) => `<div class="set-row"><span class="set-text"><b>${title}</b><small>${sub}</small></span></div>`;
  const run = async () => {
    box.innerHTML = `<p class="muted">Le serveur cherche et télécharge le titre… (jusqu'à une minute)</p>`;
    let r;
    try { r = await api(path, { method: "POST" }); } catch (e) { box.innerHTML = `<p class="muted">${esc(e.message)}</p>`; return; }
    if (!r.tried) { box.innerHTML = `<p><span class="pill-state">Prêt</span></p><p class="muted">${esc(r.message)}</p>`; return; }
    const ref = r.track;
    box.innerHTML = `
      <p><span class="pill-state ${r.ready ? "" : "bad"}">${r.ready ? "Prêt" : "Échec"}</span> ${r.ready ? "" : esc(r.result)}</p>
      ${ref ? `<p class="muted">Référence : ${esc(ref.title)} — ${esc(ref.artist)}${ref.album ? ` · ${esc(ref.album)}` : ""} · ${dur(ref.duration_seconds)} · ${ref.preview ? "extrait officiel disponible" : "pas d'extrait officiel"}</p>` : ""}
      ${r.excluded ? `<p class="muted">${plural(r.excluded, "source")} écartée${r.excluded > 1 ? "s" : ""} avec « Mauvaise version ? » pour ce titre.</p>
        <div class="pill-row"><button class="btn small" data-unreject>Réautoriser et réessayer</button></div>` : ""}
      <h3 class="set-head">Choisir une source à la main</h3>
      <p class="muted">Aucune bonne version ? Colle un lien YouTube ou SoundCloud : il sera essayé en premier, et comparé à l'extrait officiel avant d'être accepté.</p>
      <input class="field" data-use-url type="url" inputmode="url" placeholder="https://soundcloud.com/… ou https://youtu.be/…" autocomplete="off">
      <div class="pill-row"><button class="btn small" data-use-source>Essayer ce lien</button></div>
      <h3 class="set-head">Sources essayées</h3>
      <div class="set-group">${r.tried.length ? r.tried.map((c) => row(
        `${esc(c.title)} <small>· ${esc(c.platform)} · ${dur(c.duration_seconds)}</small>`,
        `${esc(c.artist)} — ${esc(c.outcome || "?")}`)).join("") : row("Aucune", "Aucun résultat n'a passé le tri ci-dessous")}</div>
      <h3 class="set-head">Résultats des recherches</h3>
      <div class="set-group">${r.found.length ? r.found.map((c) => row(
        `${esc(c.title)} <small>· ${esc(c.platform)} · ${dur(c.duration_seconds)} · score ${c.score}</small>`,
        `${esc(c.artist)} — ${c.rejected ? `écarté : ${esc(c.rejected)}` : "acceptable"}`)).join("") : row("Aucun résultat", "YouTube et SoundCloud n'ont rien renvoyé")}</div>`;
    const useBtn = $("[data-use-source]", box), useUrl = $("[data-use-url]", box);
    useBtn.onclick = async () => {
      const url = useUrl.value.trim();
      if (!url) return useUrl.focus();
      useBtn.disabled = true;
      try { await api(`${path}/use-source`, { method: "POST", body: JSON.stringify({ url }) }); } catch (e) { toast(e.message); useBtn.disabled = false; return; }
      run();
    };
    const unreject = $("[data-unreject]", box);
    if (unreject) unreject.onclick = async () => {
      unreject.disabled = true;
      try { await api(`${path}/unreject`, { method: "POST" }); } catch (e) { toast(e.message); unreject.disabled = false; return; }
      run();
    };
  };
  run();
}

// ── Moments : réactions posées à un instant du titre ──────────────────────

const moments = { list: [], shown: new Set(), track: null };

async function loadMoments(t) {
  moments.list = [];
  moments.shown = new Set();
  moments.track = t;
  renderMoments();
  const got = await api(`/moments/${encodeURIComponent(t.source)}/${encodeURIComponent(t.source_id)}`).catch(() => []);
  if (!sameTrack(t, state.queue[state.index])) return;
  moments.list = got;
  renderMoments();
}

function renderMoments() {
  const box = $("#np-moments");
  const t = state.queue[state.index];
  if (!box || !t) return;
  const dur = audio.duration && isFinite(audio.duration) ? audio.duration : t.duration_seconds || 0;
  box.innerHTML = dur ? moments.list.map((m) => `<span class="moment" style="left:${Math.min(100, (m.position / dur) * 100)}%" title="${esc(`${m.name} : ${m.text || "réaction"}`)}">${emo(m.emoji)}</span>`).join("") : "";
}

/** Passage sur la réaction d'un ami : elle s'affiche un instant. */
function checkMoments() {
  const now = audio.currentTime;
  for (const m of moments.list) {
    if (m.is_me || moments.shown.has(m.id) || now < m.position || now > m.position + 2) continue;
    moments.shown.add(m.id);
    floatReaction(m.emoji, `${m.name}${m.text ? ` : ${m.text}` : ""}`);
  }
}

function floatReaction(emoji, label = "") {
  const el = document.createElement("div");
  el.className = "float-reaction";
  el.innerHTML = `<span class="e">${emo(emoji)}</span>${label ? `<span class="l">${esc(label)}</span>` : ""}`;
  el.style.left = `${20 + Math.random() * 60}%`;
  document.body.append(el);
  setTimeout(() => el.remove(), 3200);
}

const MOMENT_EMOJIS = ["🔥", "😍", "🥹", "💃", "🤯", "😂", "🎤", "👏"];

function addMoment(t) {
  const position = Math.round(audio.currentTime * 10) / 10;
  const wrap = openSheet(`<h2 class="sheet-title">Réagis à ${fmt(position)}</h2>
    <p class="muted">Tes amis verront ta réaction à cet instant de « ${esc(t.title)} ».</p>
    <div class="emoji-row">${MOMENT_EMOJIS.map((e) => `<button data-emoji="${e}" aria-label="${e}">${emo(e)}</button>`).join("")}</div>
    <input class="field" id="moment-text" maxlength="80" placeholder="Un petit mot (facultatif)">
    <div class="pill-row"><button class="btn" data-publish disabled>Publier</button></div>`);
  let emoji = null;
  $$("[data-emoji]", wrap).forEach((b) => (b.onclick = () => {
    emoji = b.dataset.emoji;
    $$("[data-emoji]", wrap).forEach((x) => x.classList.toggle("on", x === b));
    $("[data-publish]", wrap).disabled = false;
  }));
  $("[data-publish]", wrap).onclick = async () => {
    try {
      await api(`/moments/${encodeURIComponent(t.source)}/${encodeURIComponent(t.source_id)}`, {
        method: "POST", body: JSON.stringify({ position, emoji, text: $("#moment-text", wrap).value.trim() || null }),
      });
      wrap.close();
      floatReaction(emoji);
      loadMoments(t);
    } catch (e) { toast(e.message); }
  };
}

// ── Minuteur de sommeil ──────────────────────────────────────────────────

const sleep = { until: null, endOfTrack: false, timer: null };
const sleepLabel = () => sleep.endOfTrack ? "fin du titre" : `${Math.max(1, Math.round((sleep.until - Date.now()) / 60000))} min`;

function setSleep(minutes) {
  clearTimeout(sleep.timer);
  sleep.until = null;
  sleep.endOfTrack = false;
  if (minutes === "track") { sleep.endOfTrack = true; sleep.until = Infinity; toast("Pause à la fin du titre"); return; }
  if (!minutes) { toast("Minuteur arrêté"); return; }
  sleep.until = Date.now() + minutes * 60000;
  sleep.timer = setTimeout(() => { if (cast.screen) castCommand("pause"); audio.pause(); sleep.until = null; toast("Bonne nuit"); }, minutes * 60000);
  toast(`Pause dans ${minutes} min`);
}

function sleepMenu() {
  actionSheet("Minuteur de sommeil", [
    ...[15, 30, 45, 60].map((m) => ({ icon: icons.clock, label: `${m} minutes`, run: () => setSleep(m) })),
    { icon: icons.note, label: "Fin du titre", run: () => setSleep("track") },
    sleep.until && { icon: icons.close, label: "Arrêter le minuteur", danger: true, run: () => setSleep(0) },
  ]);
}

// ── Amis ─────────────────────────────────────────────────────────────────

const playTrackFrom = (t) => t && t.source && t.source_id ? playList([t], 0, "") : toast("Titre introuvable");

async function viewFriend(id) {
  $("#content").innerHTML = skeleton("");
  // Ses goûts, écoutes et playlists viennent du serveur musique, qui ne répond que pour un ami accepté
  // dont les réglages de confidentialité l'autorisent. Sinon : seulement ce que son profil laisse voir.
  let f;
  try { f = await api(`/friends/${encodeURIComponent(id)}`); } catch { return SonaSocial.viewProfileOnly(id); }
  setTimeout(() => $("[data-pmenu]")?.addEventListener("click", () => SonaSocial.profileMenu(String(id), f.username)));
  const name = f.display_name || f.username;
  const recent = f.recent.filter((p) => p.source && p.source_id);
  const tops = f.top_tracks.filter((t) => t.source && t.source_id).map((t) => ({ source: t.source, source_id: t.source_id, title: t.name, artist: t.subtitle || "", cover_url: t.cover_url }));
  setTimeout(() => $("[data-fnow]")?.addEventListener("click", () => playTrackFrom(f.now_playing.track)));
  return page(`<div class="profile-head">
      <div class="hero-glow"><img src="${esc(f.avatar_url || f.now_playing?.track.cover_url || "")}" alt=""></div>
      ${avatar(f.avatar_url, name, "profile-avatar")}
      <h1>${esc(name)}</h1><div class="muted">@${esc(f.username)}</div>
      ${f.compatibility != null ? `<div class="compat-big"><b>${f.compatibility} %</b> d'affinité musicale</div>` : `<div class="muted">Pas encore assez d'écoutes pour comparer.</div>`}
      <div class="pill-row center"><a class="btn" href="#/blend/${f.account_id ?? id}">${icons.sparkles} Blend</a><button class="btn ghost" data-pmenu>${icons.more}</button></div>
    </div>
    ${f.now_playing ? `<button class="now-card" data-fnow><img src="${esc(big(f.now_playing.track.cover_url, 200))}" alt="">
      <span><span class="eyebrow">${bars()} En train d'écouter</span><span class="t">${esc(f.now_playing.track.title)}</span><span class="s">${esc(f.now_playing.track.artist)}</span></span>${icons.play}</button>` : ""}
    ${f.shared_artists.length ? `<section class="section"><div class="section-head"><h2>Vos goûts en commun</h2></div><div class="chips">${f.shared_artists.map((a) => `<span class="chip">${esc(a)}</span>`).join("")}</div></section>` : ""}
    ${shelf("Ses artistes du mois", f.top_artists.map((a) => card({ href: a.source && a.source_id ? `#/artist/${a.source}/${a.source_id}` : `#/search/${encodeURIComponent(a.name)}`, cover: a.cover_url, title: a.name, subtitle: plural(a.plays, "écoute"), round: true })), { kind: "round" })}
    ${tops.length ? `<section class="section"><div class="section-head"><h2>Ses titres du mois</h2></div>${trackTable(tops, `Titres de ${name}`, { showAlbum: false })}</section>` : ""}
    ${shelf("Ses playlists", f.playlists.map((p) => card({ href: `#/playlist/${p.id}`, cover: p.cover_url || (p.covers || [])[0], covers: p.cover_url ? null : p.covers, title: p.name, subtitle: plural(p.track_count, "titre") })))}
    ${recent.length ? `<section class="section"><div class="section-head"><h2>Écoutes récentes</h2></div>${trackTable(recent, `Écoutes de ${name}`, { numbers: false })}</section>` : ""}`);
}

async function viewBlend(id) {
  $("#content").innerHTML = skeleton("");
  const b = await api(`/friends/${encodeURIComponent(id)}/blend`);
  const list = register(b.tracks, b.title);
  return page(`<div class="blend-head">
      <div class="blend-avatars">${avatar(account.avatar_url, account.display_name || account.username, "profile-avatar")}${avatar(b.friend_avatar_url, b.friend_name, "profile-avatar")}</div>
      <div class="kind">Blend</div><h1 class="page-title">${esc(b.title)}</h1>
      <p class="page-sub">${b.compatibility != null ? `${b.compatibility} % d'affinité · ` : ""}${plural(b.shared_tracks, "titre")} en commun. Une playlist mélangée chaque jour, rien que pour vous deux.</p>
      <div class="pill-row center"><button class="btn" data-play="${list}">${icons.play} Lecture</button><button class="btn ghost" data-shuffle="${list}">${icons.shuffle} Aléatoire</button></div></div>
    ${b.shared_artists.length ? `<div class="chips center">${b.shared_artists.map((a) => `<span class="chip">${esc(a)}</span>`).join("")}</div>` : ""}
    ${b.tracks.length ? trackTable(b.tracks, b.title) : empty(icons.sparkles, "Pas encore de blend", "Écoutez encore un peu de musique tous les deux.")}`);
}

// ── Stats ────────────────────────────────────────────────────────────────

const PERIODS = [["day", "Jour"], ["week", "Semaine"], ["month", "Mois"], ["year", "Année"], ["all", "Tout"]];
const statsView = { period: store.get("sona.statsPeriod") || "week", offset: 0 };

function barChart(values, labels, { highlight = -1, unit = "" } = {}) {
  const max = Math.max(1, ...values);
  return `<div class="bars-chart">${values.map((v, i) => `<div class="bc-col ${i === highlight ? "hi" : ""}" title="${esc(labels[i])} : ${v}${unit}">
    <div class="bc-bar" style="height:${Math.max(2, (v / max) * 100)}%"></div><span class="bc-l">${esc(labels[i])}</span></div>`).join("")}</div>`;
}

function rankRows(items, kind) {
  return `<div class="rank">${items.map((it, i) => {
    const href = kind === "artist" && it.source && it.source_id ? `#/artist/${it.source}/${it.source_id}`
      : kind === "album" && it.source && it.source_id ? `#/album/${it.source}/${it.source_id}` : "";
    const pic = kind === "artist" ? (it.picture_url || it.cover_url) : it.cover_url;
    const tag = href ? "a" : kind === "track" && it.source_id ? "button" : "div";
    return `<${tag} class="rank-row" ${href ? `href="${href}"` : ""} ${tag === "button" ? `data-rank-play="${i}"` : ""}>
      <span class="rk">${i + 1}</span><img class="${kind === "artist" ? "round" : ""}" src="${esc(big(pic, 120) || "icons/icon-192.png")}" alt="" loading="lazy">
      <span class="rt"><span class="t">${esc(it.name)}</span>${it.subtitle ? `<span class="s">${esc(it.subtitle)}</span>` : ""}</span>
      <span class="rv">${plural(it.plays, "écoute")}<small>${minutesLabel(it.minutes)}</small></span></${tag}>`;
  }).join("")}</div>`;
}

async function viewStats() {
  const { period, offset } = statsView;
  const seg = `<div class="segmented">${PERIODS.map(([k, label]) => `<button data-period="${k}" class="${k === period ? "on" : ""}">${label}</button>`).join("")}</div>`;
  $("#content").innerHTML = page(`<h1 class="page-title">Stats</h1>${seg}<div class="loading-row"><span class="spinner"></span></div>`);
  bindStatsControls();
  const [r, live, dump] = await Promise.all([
    api(`/stats?period=${period}&offset=${offset}&tz=${encodeURIComponent(tz())}`),
    api(`/stats/live?tz=${encodeURIComponent(tz())}`).catch(() => null),
    api(`/stats/sonadump?tz=${encodeURIComponent(tz())}`).catch(() => null), // serveur pas à jour : pas de carte
  ]);
  const delta = r.previous_plays ? Math.round(((r.plays - r.previous_plays) / r.previous_plays) * 100) : null;
  const hourLabels = Array.from({ length: 24 }, (_, h) => (h % 6 === 0 ? `${h}h` : ""));
  const weekLabels = ["L", "M", "M", "J", "V", "S", "D"];
  setTimeout(() => {
    bindStatsControls();
    $$("[data-rank-play]").forEach((b) => (b.onclick = () => {
      const tracks = r.top_tracks.filter((t) => t.source_id).map((t) => ({ source: t.source, source_id: t.source_id, title: t.name, artist: t.subtitle || "", cover_url: t.cover_url }));
      const it = r.top_tracks[+b.dataset.rankPlay];
      playList(tracks, Math.max(0, tracks.findIndex((t) => t.source_id === it.source_id)), `Top titres · ${r.label}`);
    }));
    $$("[data-recap]").forEach((b) => (b.onclick = () => openRecap(b.dataset.recap, -1)));
    $("[data-sonadump]")?.addEventListener("click", (e) => openRecap("year", Number(e.currentTarget.dataset.sonadump)));
    $("[data-import-history]")?.addEventListener("click", importLastfmHistory);
  });
  const nowPlaying = live?.now_playing;
  return page(`<h1 class="page-title">Stats</h1>${seg}
    ${dump?.available ? sdEntry(dump) : ""}
    <div class="period-nav">${period === "all" ? "" : `<button data-offset="-1" aria-label="Période précédente">${icons.left}</button>`}
      <span>${esc(r.label)}</span>${period !== "all" && offset < 0 ? `<button data-offset="1" aria-label="Période suivante">${icons.right}</button>` : "<i></i>"}</div>
    ${r.plays ? `
    <div class="stat-hero"><div class="eyebrow">Temps d'écoute</div><div class="big-num">${minutesLabel(r.minutes)}</div>
      <div class="s">${plural(r.plays, "écoute")}${delta != null && period !== "all" ? ` · <span class="${delta >= 0 ? "up" : "down"}">${delta >= 0 ? "+" : ""}${delta} %</span> vs la période précédente` : ""}</div></div>
    <div class="stat-grid">
      <div class="stat"><b>${r.artists}</b><span>artistes</span></div><div class="stat"><b>${r.tracks}</b><span>titres</span></div>
      <div class="stat"><b>${r.albums}</b><span>albums</span></div><div class="stat"><b>${r.streak_days}</b><span>jours d'affilée</span></div>
    </div>
    ${r.timeline.length > 1 ? `<section class="section"><div class="section-head"><h2>Au fil du temps</h2></div>${barChart(r.timeline.map((b) => b.minutes), r.timeline.map((b) => b.label), { unit: " min" })}</section>` : ""}
    ${r.top_artists.length ? `<section class="section"><div class="section-head"><h2>Top artistes</h2></div>${rankRows(r.top_artists.slice(0, 10), "artist")}</section>` : ""}
    ${r.top_tracks.length ? `<section class="section"><div class="section-head"><h2>Top titres</h2></div>${rankRows(r.top_tracks.slice(0, 10), "track")}</section>` : ""}
    ${r.top_albums.length ? `<section class="section"><div class="section-head"><h2>Top albums</h2></div>${rankRows(r.top_albums.slice(0, 6), "album")}</section>` : ""}
    <section class="section"><div class="section-head"><h2>Tes habitudes</h2></div>
      ${r.top_hour != null ? `<p class="muted">Surtout vers ${r.top_hour} h${r.top_weekday ? `, et le ${esc(r.top_weekday)} plus que les autres jours` : ""}.</p>` : ""}
      <div class="habits">${barChart(r.hours, hourLabels, { highlight: r.top_hour ?? -1 })}${barChart(r.weekdays, weekLabels)}</div></section>
    ${r.discoveries.length ? `<section class="section"><div class="section-head"><h2>Découvertes</h2></div><p class="muted">Artistes écoutés pour la première fois sur cette période.</p>
      ${shelfInner(r.discoveries.map((a) => card({ href: a.source && a.source_id ? `#/artist/${a.source}/${a.source_id}` : `#/search/${encodeURIComponent(a.name)}`, cover: a.picture_url || a.cover_url, title: a.name, subtitle: plural(a.plays, "écoute"), round: true })), "round")}</section>` : ""}`
    : empty(icons.stats, "Aucune écoute sur cette période", "Écoute un peu de musique : tes stats se remplissent toutes seules.")}
    <section class="section"><div class="section-head"><h2>Récaps</h2></div>
      <div class="tiles">
        ${tile({ icon: icons.sparkles, title: "Ta semaine", subtitle: "Le récap de la semaine dernière", tone: "violet", data: 'data-recap="week"' })}
        ${tile({ icon: icons.calendar, title: "Ton mois", subtitle: "Le récap du mois dernier", tone: "blue", data: 'data-recap="month"' })}
        ${dump?.available ? "" : tile({ icon: icons.trophy, title: "Ton année", subtitle: "Le récap de l'année dernière", tone: "orange", data: 'data-recap="year"' })}
      </div></section>
    ${live ? `<section class="section"><div class="section-head"><h2>En direct</h2><a class="more" href="#/recent">Écoutes récentes</a></div>
      <div class="live-card">
        ${nowPlaying ? `<div class="lc-now"><img src="${esc(big(nowPlaying.cover_url, 120))}" alt=""><span><span class="eyebrow">${bars()} En cours</span><b>${esc(nowPlaying.title)}</b><small>${esc(nowPlaying.artist)}</small></span></div>` : ""}
        <div class="lc-row"><span>Aujourd'hui</span><b>${minutesLabel(live.today_minutes)} · ${plural(live.today_plays, "écoute")}</b></div>
        <div class="lc-row"><span>Last.fm</span><b>${live.lastfm.connected ? (live.lastfm.enabled ? `Scrobbling actif${live.lastfm.scrobbled_at ? ` · dernier ${since(live.lastfm.scrobbled_at)}` : ""}` : "Scrobbling coupé (réglages)") : "Non connecté"}</b></div>
        ${live.lastfm.error ? `<div class="lc-row bad"><span>Erreur Last.fm</span><b>${esc(live.lastfm.error)}</b></div>` : ""}
        <button class="btn ghost" data-import-history>${icons.download} Importer mon historique Last.fm</button>
        <p class="muted" id="import-status"></p>
      </div></section>` : ""}`);
}

const shelfInner = (items, kind = "") => `<div class="shelf ${kind}">${items.join("")}</div>`;

function bindStatsControls() {
  $$("[data-period]").forEach((b) => (b.onclick = () => {
    statsView.period = b.dataset.period; statsView.offset = 0; store.set("sona.statsPeriod", statsView.period); route();
  }));
  $$("[data-offset]").forEach((b) => (b.onclick = () => { statsView.offset = Math.min(0, statsView.offset + Number(b.dataset.offset)); route(); }));
}

async function importLastfmHistory() {
  const line = $("#import-status");
  try {
    let st = await api("/stats/import/lastfm", { method: "POST" });
    while (st.running && $("#import-status")) {
      $("#import-status").textContent = `Import en cours… ${plural(st.imported, "écoute")} ajoutée${st.imported > 1 ? "s" : ""}`;
      await new Promise((r) => setTimeout(r, 2000));
      st = await api("/stats/import/lastfm");
    }
    if ($("#import-status")) $("#import-status").textContent = st.error ? st.error : `Import terminé : ${plural(st.imported, "écoute")} ajoutée${st.imported > 1 ? "s" : ""}.`;
  } catch (e) { if (line) line.textContent = e.message; }
}

async function viewRecent() {
  $("#content").innerHTML = skeleton("Écoutes récentes");
  const plays = await api("/plays/recent?limit=200");
  const groups = [];
  for (const p of plays) {
    const day = new Date(p.played_at).toLocaleDateString("fr-FR", { weekday: "long", day: "numeric", month: "long" });
    if (groups.at(-1)?.day !== day) groups.push({ day, plays: [] });
    groups.at(-1).plays.push(p);
  }
  return page(`<h1 class="page-title">Écoutes récentes</h1><p class="page-sub">Tout ce que tu as écouté, ici et dans l'app.</p>
    ${groups.map((g) => `<section class="section"><div class="section-head"><h2>${esc(g.day[0].toUpperCase() + g.day.slice(1))}</h2></div>
      ${trackTable(g.plays.filter((p) => p.source && p.source_id), "Écoutes récentes", { numbers: false })}</section>`).join("") || empty(icons.headphones, "Pas encore d'écoute", "Lance un titre : il apparaîtra ici.")}`);
}

// ── Récap en story (façon Wrapped) ───────────────────────────────────────

async function openRecap(period, offset) {
  let r;
  try { r = await api(`/stats/recap?period=${period}&offset=${offset}&tz=${encodeURIComponent(tz())}`); }
  catch (e) { return toast(e.message); }
  if (!r.plays) return toast("Pas d'écoute sur cette période.");
  if (period === "year" && r.sonadump) return openSonadump(r);
  const what = { week: "ta semaine", month: "ton mois", year: "ton année" }[period];
  const art = r.top_artists[0];
  const slides = [
    `<div class="eyebrow">Récap</div><h2>${esc(r.label)}</h2><p>Voici ${what} en musique.</p>`,
    `<div class="eyebrow">Temps d'écoute</div><div class="huge">${minutesLabel(r.minutes)}</div><p>${plural(r.plays, "écoute")}, ${plural(r.artists, "artiste")}, ${plural(r.tracks, "titre")}.</p>
      ${r.previous_minutes ? `<p class="muted">${r.minutes >= r.previous_minutes ? "Plus" : "Moins"} que la période d'avant (${minutesLabel(r.previous_minutes)}).</p>` : ""}`,
    art && `<div class="eyebrow">Ton artiste n°1</div><img class="rc-art round" src="${esc(art.picture_url || art.cover_url || "")}" alt=""><h2>${esc(art.name)}</h2><p>${plural(art.plays, "écoute")} · ${minutesLabel(art.minutes)}</p>`,
    r.top_artists.length > 1 && `<div class="eyebrow">Tes artistes</div><ol class="rc-list">${r.top_artists.map((a) => `<li><img class="round" src="${esc(a.picture_url || a.cover_url || "")}" alt=""><span>${esc(a.name)}</span></li>`).join("")}</ol>`,
    r.top_tracks.length && `<div class="eyebrow">Tes titres</div><ol class="rc-list">${r.top_tracks.map((t) => `<li><img src="${esc(big(t.cover_url, 120) || "")}" alt=""><span>${esc(t.name)}<small>${esc(t.subtitle || "")}</small></span></li>`).join("")}</ol>
      ${r.favourite_track ? `<button class="btn" data-rc-play>${icons.play} Écouter ton titre préféré</button>` : ""}`,
    r.personality && `<div class="eyebrow">Ta personnalité d'écoute</div><div class="huge">${emo(r.personality.emoji)}</div><h2>${esc(r.personality.title)}</h2><p>${esc(r.personality.description)}</p>`,
    r.biggest_day && `<div class="eyebrow">Ton plus gros jour</div><h2>${esc(r.biggest_day.label)}</h2><p>${minutesLabel(r.biggest_day.minutes)} de musique ce jour-là.</p>`,
    r.discovered_count && `<div class="eyebrow">Découvertes</div><div class="huge">${r.discovered_count}</div><p>nouveaux artistes, dont ${r.discoveries.slice(0, 3).map((d) => esc(d.name)).join(", ")}.</p>`,
    r.friends_rank && `<div class="eyebrow">Parmi tes amis</div><div class="huge">${r.friends_rank.rank === 1 ? "1er" : `${r.friends_rank.rank}e`}</div><p>sur ${r.friends_rank.total} au temps d'écoute.</p>`,
    `<div class="eyebrow">C'est tout pour ${what}</div><h2>À la prochaine</h2><button class="btn" data-rc-share>${icons.share} Partager mon récap</button>${r.first_track ? `<p class="muted">Ton premier son : ${esc(r.first_track.title)} — ${esc(r.first_track.artist)}</p>` : ""}`,
  ].filter(Boolean);
  const cover = r.top_artists[0]?.picture_url || r.top_tracks[0]?.cover_url || "";
  const el = document.createElement("div");
  el.className = "recap";
  el.innerHTML = `<div class="recap-bg"><img src="${esc(cover)}" alt=""></div>
    <div class="recap-bars">${slides.map(() => "<i><b></b></i>").join("")}</div>
    <button class="recap-close" aria-label="Fermer">${icons.close}</button>
    <div class="recap-slide"></div><div class="recap-tap left"></div><div class="recap-tap right"></div>`;
  document.body.append(el);
  let i = 0, timer = null;
  const show = (n) => {
    i = n;
    if (i >= slides.length) return close();
    if (i < 0) i = 0;
    const slide = $(".recap-slide", el);
    slide.innerHTML = slides[i];
    slide.classList.remove("in"); void slide.offsetWidth; slide.classList.add("in");
    $$(".recap-bars i", el).forEach((b, k) => b.className = k < i ? "done" : k === i ? "now" : "");
    $("[data-rc-play]", el)?.addEventListener("click", (e) => { e.stopPropagation(); playTrackFrom(r.favourite_track); });
    $("[data-rc-share]", el)?.addEventListener("click", (e) => { e.stopPropagation(); shareRecapImage(r); });
    clearTimeout(timer);
    timer = setTimeout(() => show(i + 1), 6500);
  };
  const close = () => { clearTimeout(timer); el.classList.add("out"); setTimeout(() => el.remove(), 300); document.removeEventListener("keydown", onKey); };
  const onKey = (e) => { if (e.key === "Escape") close(); if (e.key === "ArrowRight") show(i + 1); if (e.key === "ArrowLeft") show(i - 1); };
  document.addEventListener("keydown", onKey);
  $(".recap-close", el).onclick = close;
  $(".recap-tap.left", el).onclick = () => show(i - 1);
  $(".recap-tap.right", el).onclick = () => show(i + 1);
  show(0);
}

/** Récap en image (1080×1920, pour une story) : dessinée à la main, sans pochettes (une image d'un autre site « salirait » le canvas et bloquerait l'export). */
async function shareRecapImage(r) {
  const W = 1080, H = 1920;
  const canvas = document.createElement("canvas");
  canvas.width = W; canvas.height = H;
  const g = canvas.getContext("2d");
  const accent = getComputedStyle(document.documentElement).getPropertyValue("--accent").trim() || "#fa2d48";
  const bg = g.createLinearGradient(0, 0, W, H);
  bg.addColorStop(0, "#1b1030"); bg.addColorStop(0.55, "#2a0f2e"); bg.addColorStop(1, "#0b0b12");
  g.fillStyle = bg; g.fillRect(0, 0, W, H);
  const glow = g.createRadialGradient(W * 0.8, H * 0.12, 20, W * 0.8, H * 0.12, 700);
  glow.addColorStop(0, `${accent}66`); glow.addColorStop(1, "transparent");
  g.fillStyle = glow; g.fillRect(0, 0, W, H);
  const font = '"Segoe UI", system-ui, -apple-system, sans-serif';
  const text = (str, x, y, size, weight = 600, color = "#fff", max = W - 160) => {
    g.font = `${weight} ${size}px ${font}`; g.fillStyle = color;
    let out = String(str);
    while (g.measureText(out).width > max && out.length > 1) out = out.slice(0, -2);
    g.fillText(out === String(str) ? out : `${out}…`, x, y);
  };
  text("SONA · RÉCAP", 80, 150, 38, 700, accent);
  text(r.label, 80, 250, 84, 800);
  text("Temps d'écoute", 80, 420, 40, 500, "#ffffffaa");
  text(minutesLabel(r.minutes), 80, 560, 150, 800);
  text(`${plural(r.plays, "écoute")} · ${plural(r.artists, "artiste")} · ${plural(r.tracks, "titre")}`, 80, 640, 38, 500, "#ffffffaa");
  let y = 800;
  if (r.top_artists?.length) {
    text("Tes artistes", 80, y, 40, 700, accent); y += 70;
    r.top_artists.slice(0, 3).forEach((a, i) => { text(`${i + 1}  ${a.name}`, 80, y, 58, 700); y += 84; });
    y += 40;
  }
  if (r.top_tracks?.length) {
    text("Tes titres", 80, y, 40, 700, accent); y += 70;
    r.top_tracks.slice(0, 5).forEach((t, i) => { text(`${i + 1}  ${t.name}`, 80, y, 50, 600); text(t.subtitle || "", 150, y + 46, 32, 400, "#ffffff99"); y += 112; });
  }
  if (r.personality) text(r.personality.title, 80, H - 150, 54, 700);
  text("Fait avec Sona", 80, H - 80, 32, 500, "#ffffff77");
  const blob = await new Promise((resolve) => canvas.toBlob(resolve, "image/png"));
  if (!blob) return toast("Impossible de créer l'image");
  const file = new File([blob], "sona-recap.png", { type: "image/png" });
  try {
    if (navigator.canShare?.({ files: [file] })) { await navigator.share({ files: [file], title: `Mon récap Sona : ${r.label}` }); return; }
  } catch (e) { if (e?.name === "AbortError") return; }
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob); a.download = "sona-recap.png";
  document.body.append(a); a.click(); a.remove();
  setTimeout(() => URL.revokeObjectURL(a.href), 4000);
  toast("Image enregistrée dans tes téléchargements");
}

// ── Écoute ensemble ──────────────────────────────────────────────────────
// La lecture appartient au serveur : le « pilote » (l'appareil de l'hôte) lui envoie ce qu'il joue et la suite de sa
// file ; les autres calent leur lecteur dessus. Quand le serveur change de titre (vote, commande, hôte absent), `seq`
// monte et le pilote suit. Quitter la page ne fait pas sortir de la session. Les stations publiques : station.js.

const party = {
  state: null, gen: 0, sent: null, seq: -1, armed: false, resync: false, takenDuring: null, skippedFor: null,
  lastReaction: 0, lastMessage: 0, lastCommand: 0, ownReactions: 0, localPause: false,
  tab: "queue", unread: 0, timer: null, renderedVersion: null,
};
/** Station publique en cours d'écoute (voir station.js). */
const station = { state: null, gen: 0, localPause: false, timer: null, rendered: null, catalog: null, lastReaction: 0, ownReactions: 0 };
const PARTY_EMOJIS = ["🔥", "❤️", "😂", "🙌", "💃", "🎉"];
const partyPilot = () => !!party.state?.is_host && (!party.state.device || party.state.device === deviceId);
/** Vrai quand ce lecteur suit quelqu'un d'autre : station publique, invité, ou second appareil de l'hôte. */
const partyGuest = () => !!station.state?.track || (!!party.state && !partyPilot());
/** Ce que la session me laisse faire (mêmes règles que le serveur). */
function partyMay(right) {
  const s = party.state;
  if (!s) return false;
  if (s.is_host || (right !== "add_tracks" && (s.open_controls || s.host_away))) return true;
  const level = s.permissions?.[right] || (right === "add_tracks" ? "everyone" : "moderators");
  return level === "everyone" || (level === "moderators" && s.role === "moderator");
}
const liveHeld = () => (station.state ? station.localPause : party.localPause);

// ── Synchro commune ──
// Horloge du serveur : la plus grande différence vue (la réponse qui a le moins traîné) parmi les dernières.
// `lead` : le temps que ce lecteur perd à sauter, visé d'avance la fois suivante. `arriving` : à recaler dès que le son sort.
// `blocked` : le navigateur refuse de lancer le son sans un toucher.
const live = { offsets: [], seekedAt: 0, lead: 0, arriving: false, measuring: false, blocked: false };
function liveSample(serverTime) {
  live.offsets.push(serverTime - Date.now() / 1000);
  if (live.offsets.length > 8) live.offsets.shift();
}
const liveNow = () => Date.now() / 1000 + Math.max(...live.offsets);
/** Où en est le titre de `s` maintenant. */
const liveTarget = (s) => s.position + (s.paused ? 0 : Math.max(0, liveNow() - s.server_time));
const liveState = () => station.state || party.state;

function livePlay() {
  audio.play().then(() => { live.blocked = false; }).catch((e) => {
    if (e.name !== "NotAllowedError") return;
    live.blocked = live.arriving = true;
    liveTickPage();
  });
}

function liveSeek(s) {
  live.seekedAt = Date.now();
  live.measuring = true;
  audio.playbackRate = 1;
  audio.currentTime = liveTarget(s) + live.lead;
}

/** Cale le lecteur sur un titre en direct. Petit écart : on ralentit ou accélère un peu ; au-delà : on saute. */
function liveFollow(s, held, name) {
  const target = liveTarget(s);
  if (!sameTrack(s.track, state.queue[state.index])) {
    state.station = null;
    state.queue = [s.track];
    state.name = name;
    live.arriving = true;
    live.measuring = false;
    playAt(0, { position: target + live.lead });
    if (s.paused || held) audio.pause(); else livePlay();
    return;
  }
  if (isSilence()) return;
  if (s.paused || held) {
    if (!audio.paused) audio.pause();
    if (s.paused && audio.readyState >= 2 && Math.abs(audio.currentTime - target) > 0.2) audio.currentTime = target;
    return;
  }
  const dur = audio.duration && isFinite(audio.duration) ? audio.duration : 0;
  // Fin du titre chez soi avant les autres : on attend le suivant, sans boucler.
  if (audio.ended || (dur && target >= dur - 0.5)) return;
  if (audio.paused) livePlay();
  if (audio.readyState < 2 || audio.paused) return;  // encore en chargement
  const drift = audio.currentTime - target;
  const off = Math.abs(drift);
  if (off > 1.5) { if (Date.now() - live.seekedAt > 4000) liveSeek(s); return; }
  audio.playbackRate = off > 0.12 || (audio.playbackRate !== 1 && off > 0.04) ? 1 - Math.max(-0.05, Math.min(0.05, drift / 8)) : 1;
}

// Un titre qui vient de charger a pris du retard : on le rattrape aussitôt.
audio.addEventListener("playing", () => {
  if (isSilence()) return;
  live.blocked = false;
  const s = liveState();
  if (!live.arriving || !partyGuest() || !s?.track) return;
  live.arriving = false;
  if (Math.abs(liveTarget(s) - audio.currentTime) > 0.5) liveSeek(s);
});
// Ce que le saut a coûté, visé d'avance la prochaine fois (borné : un gros trou n'est pas une habitude).
audio.addEventListener("seeked", () => {
  const s = liveState();
  if (!live.measuring || !partyGuest() || !s?.track) return;
  live.measuring = false;
  const late = liveTarget(s) - audio.currentTime;
  if (Math.abs(late) < 4) live.lead = Math.max(0, Math.min(2, live.lead + late * 0.7));
});
const partyPath = (suffix = "") => `/party/${encodeURIComponent(party.state.code)}${suffix}`;

// Lecture lancée sans geste de l'utilisateur (suivre l'hôte) : sur iPhone,
// le lecteur doit d'abord avoir joué une fois pendant un appui.
const SILENCE = "data:audio/wav;base64,UklGRiQAAABXQVZFZm10IBAAAAABAAEARKwAAIhYAQACABAAZGF0YQAAAAA=";
let audioUnlocked = false;
audio.addEventListener("play", () => { audioUnlocked = true; });
function unlockAudio() {
  if (audioUnlocked) return;
  if (!audio.src) { audio.src = SILENCE; audio.play().catch(() => {}); return; }
  if (audio.paused) audio.play().then(() => audio.pause()).catch(() => {});
}
const isSilence = () => audio.src.startsWith("data:");

async function partyEnter(fresh) {
  stationLeave();
  party.gen++;
  live.offsets = [];
  liveSample(fresh.server_time);
  Object.assign(party, {
    state: fresh, sent: null, takenDuring: null, skippedFor: null, localPause: false, unread: 0, loadingSince: 0,
    // Session neuve : ce lecteur fait foi. Retour dans une session : c'est le serveur.
    seq: fresh.is_host && !fresh.track ? fresh.seq : -1, armed: !audio.paused, resync: false,
    lastReaction: Math.max(0, ...fresh.reactions.map((r) => r.id)),
    lastMessage: Math.max(0, ...(fresh.messages || []).map((m) => m.id)),
    lastCommand: Math.max(0, ...(fresh.commands || []).map((c) => c.id)),
  });
  store.set("sona.party", fresh.code);
  partyLoop(party.gen);
  clearInterval(party.timer);
  // Chaque seconde : l'invité se recale, le pilote envoie ce qui a changé.
  party.timer = setInterval(partyClock, 1000);
  if (!partyPilot()) partyFollow(); else if (party.seq < 0) partyApply(fresh); else partyPublish(true);
  renderParty();
}

function partyStop(message) {
  if (!party.state) return;
  party.gen++;
  clearInterval(party.timer);
  party.state = null;
  audio.playbackRate = 1;
  store.set("sona.party", null);
  if (message) toast(message);
  npClip.follow();
  renderParty();
}

async function partyLeave(silent = false) {
  if (!party.state) return;
  const path = partyPath("/leave");
  partyStop();
  if (!silent) api(path, { method: "POST" }).catch(() => {});
}

/** Relit l'état en continu : le serveur ne répond que quand quelque chose
    change (titre, pause, message…), au plus tard après 20 s. */
async function partyLoop(gen) {
  while (party.state && gen === party.gen) {
    const sent = Date.now();
    try {
      const fresh = await api(partyPath(`?since=${party.state.version}&wait=20`));
      if (gen !== party.gen) return;
      partyHandle(fresh, Date.now() - sent);
    } catch (e) {
      if (gen !== party.gen) return;
      if (e.status === 404) return partyStop("La session d'écoute est terminée.");
      if (e.status === 403) return partyStop("Tu ne fais plus partie de la session.");
      await new Promise((r) => setTimeout(r, 2500));
    }
  }
}

/** Nouvel état reçu (lecture, ou réponse à une action). */
function partyHandle(fresh) {
  if (!party.state || fresh.code !== party.state.code || fresh.server_time < party.state.server_time) return;
  const wasHost = party.state.is_host, wasPilot = partyPilot();
  party.state = fresh;
  liveSample(fresh.server_time);
  if (fresh.is_host && !wasHost) toast("Tu es maintenant l'hôte de la session");
  if (!fresh.is_host && wasHost) toast(`${fresh.host_name || "Quelqu'un"} est maintenant l'hôte`);
  for (const r of fresh.reactions.filter((x) => x.id > party.lastReaction)) {
    if (party.ownReactions > 0 && r.by === myName()) { party.ownReactions--; continue; }
    if (r.age < 8) floatReaction(r.emoji, r.by);
  }
  party.lastReaction = Math.max(party.lastReaction, ...fresh.reactions.map((r) => r.id));
  const messages = (fresh.messages || []).filter((m) => m.id > party.lastMessage && !m.mine);
  party.lastMessage = Math.max(party.lastMessage, ...(fresh.messages || []).map((m) => m.id));
  if (messages.length) {
    const onChat = location.hash.startsWith("#/party") && party.tab === "chat";
    if (!onChat) { party.unread += messages.length; const m = messages.at(-1); toast(`${m.by} : ${m.text.slice(0, 80)}`); }
  }
  if (!partyPilot()) partyFollow();
  else {
    // La main vient d'arriver ici : on part de ce que joue la session, et la file se complète.
    if (!wasPilot) { party.seq = -1; audio.playbackRate = 1; partyApply(fresh); extendQueue(); }
    else if (fresh.seq > party.seq) partyApply(fresh);
    partyHostDuties();
  }
  renderParty();
}

const myName = () => account?.display_name || account?.username || "";

function partyClock() {
  if (!party.state) return;
  if (partyPilot()) { partyPublish(false); partyTakeProposals(); }
  else partyFollow();
  partyTick();
}

// ── Pilote ──

let publishTimer = null;
/** Le pilote a changé quelque chose (titre, pause, saut) : prévenir tout de suite. */
function partyNotify() {
  if (!partyPilot()) return;
  clearTimeout(publishTimer);
  publishTimer = setTimeout(() => partyPublish(false), 150);
}
// `armed` : le titre en cours a vraiment démarré. Avant ça, un lecteur « en pause » est un lecteur qui charge
// (ou une lecture bloquée par le navigateur) : l'annoncer mettait tout le monde en pause à chaque titre.
audio.addEventListener("loadstart", () => { party.armed = false; party.loadingSince = Date.now(); });
audio.addEventListener("playing", () => {
  party.armed = true;
  if (party.resync && partyPilot()) {
    party.resync = false;
    const target = liveTarget(party.state);
    if (Math.abs(audio.currentTime - target) > 1.5) audio.currentTime = target;
  }
});
["play", "playing", "pause", "seeked"].forEach((ev) => audio.addEventListener(ev, partyNotify));

/** Le serveur a changé la lecture (ou on revient dans la session) : le pilote suit. */
function partyApply(s) {
  party.seq = s.seq;
  if (!s.track) return;
  const target = liveTarget(s);
  party.sent = { id: trackKey(s.track), paused: s.paused, position: target, at: Date.now(), next: null };
  if (!sameTrack(s.track, state.queue[state.index])) {
    let i = state.queue.findIndex((q, n) => n > state.index && sameTrack(q, s.track));
    if (i < 0) i = state.queue.findIndex((q) => sameTrack(q, s.track));
    if (i < 0) { i = state.index + 1; state.queue.splice(i, 0, s.track); }
    party.armed = false;
    party.resync = !s.paused;
    playAt(i, { position: target });
    if (s.paused) audio.pause();
    return;
  }
  if (Math.abs(audio.currentTime - target) > 1.5) audio.currentTime = target;
  if (s.paused) audio.pause(); else livePlay();
}

async function partyPublish(force, take = false) {
  if (!party.state || !(partyPilot() || take) || isSilence() || party.seq < 0) return;
  const t = state.queue[state.index] || null;
  const id = t ? trackKey(t) : null;
  // Titre qui charge encore : on l'annonce quand il démarre, sinon les invités le commencent avant l'hôte puis
  // reviennent au début. Au bout de 8 s on l'annonce quand même.
  if (!force && t && !party.armed && (party.sent?.id === id || Date.now() - party.loadingSince < 8000)) return;
  const paused = audio.paused && party.armed;
  const clip = npClip.active();
  const position = audio.currentTime || 0;
  const upcoming = state.queue.slice(state.index + 1, state.index + 31);
  const next = upcoming.map(trackKey).join();
  let changed = force || !party.sent || party.sent.id !== id || party.sent.paused !== paused || party.sent.next !== next || party.sent.clip !== clip;
  if (!changed && !paused) changed = Math.abs(party.sent.position + (Date.now() - party.sent.at) / 1000 - position) > 0.4;
  if (!changed) return;
  party.sent = { id, paused, position, at: Date.now(), next, clip };
  try {
    // La durée réelle du fichier (le catalogue se trompe parfois), et l'heure à laquelle la position a été lue.
    const track = t && { ...cleanTrack(t), ...(party.armed && isFinite(audio.duration) && { duration_seconds: Math.round(audio.duration) }) };
    partyHandle(await api(partyPath("/state"), { method: "POST", body: JSON.stringify({ track, position, paused, clip, upcoming: upcoming.map(cleanTrack), seq: party.seq, device: deviceId, take, at: liveNow() }) }));
  } catch { party.sent = null; }
}

/** Second appareil de l'hôte : reprendre la main ici. */
async function partyTake() {
  const s = party.state;
  if (!s?.is_host) return;
  party.seq = s.seq;
  if (s.track && !sameTrack(s.track, state.queue[state.index])) liveFollow(s, false, "Écoute ensemble");
  party.localPause = false;
  await partyPublish(true, true);
  extendQueue();
}

/** Commandes des invités (contrôle partagé) et vote pour passer le titre. */
function partyHostDuties() {
  const s = party.state;
  for (const c of (s.commands || []).filter((x) => x.id > party.lastCommand)) {
    party.lastCommand = c.id;
    if (c.action === "pause" && !audio.paused) { audio.pause(); toast(`${c.by} a mis en pause`); }
    else if (c.action === "play" && audio.paused && audio.src) { audio.play().catch(() => {}); toast(`${c.by} a relancé la lecture`); }
    else if (c.action === "next") { toast(`${c.by} a passé le titre`); next(); }
    else if (c.action === "previous") { toast(`${c.by} est revenu au titre précédent`); prev(); }
  }
  const key = s.track ? trackKey(s.track) : null;
  if (key && s.skip && s.skip.votes >= s.skip.needed && party.skippedFor !== key && sameTrack(s.track, state.queue[state.index])) {
    party.skippedFor = key;
    toast("Titre passé à la demande des invités");
    next();
  }
  partyTakeProposals();
}

/** La proposition la plus votée passe juste après le titre en cours : tout
    de suite si rien d'autre n'est prévu, sinon dans les 25 dernières
    secondes (le temps que les votes s'accumulent). Une seule par titre. */
let takingProposal = false;
async function partyTakeProposals() {
  const s = party.state;
  const top = s?.queue?.[0];
  const playing = state.queue[state.index];
  if (!partyPilot() || !top || !playing || takingProposal) return;
  const dur = audio.duration && isFinite(audio.duration) ? audio.duration : playing.duration_seconds || 0;
  const endingSoon = dur > 0 && dur - audio.currentTime < 25;
  const nothingNext = state.index >= state.queue.length - 1;
  if (!(nothingNext || (endingSoon && party.takenDuring !== trackKey(playing)))) return;
  takingProposal = true;
  party.takenDuring = trackKey(playing);
  state.queue.splice(state.index + 1, 0, top.track);
  if (panelTab() === "queue") renderQueue();
  try { partyHandle(await api(partyPath("/queue/consume"), { method: "POST", body: JSON.stringify({ ids: [top.id] }) })); }
  catch {} finally { takingProposal = false; }
}

/** Hôte : jouer une proposition tout de suite. */
async function partyPlayNow(item) {
  state.queue.splice(state.index + 1, 0, item.track);
  next();
  try { partyHandle(await api(partyPath("/queue/consume"), { method: "POST", body: JSON.stringify({ ids: [item.id] }) })); } catch {}
}

// ── Invité ──

function partyFollow() {
  const s = party.state;
  if (!s?.track || partyPilot()) return;
  liveFollow(s, party.localPause, "Écoute ensemble");
  npClip.follow();
}

/** Invité : pause/lecture chez soi seulement (la session ou la station continue). */
function partyToggleLocal() {
  if (station.state?.track) return stationToggle();
  // Son bloqué par le navigateur (retour après rechargement) : ce toucher le lance, sans mettre en pause.
  if (!party.localPause && audio.paused && !party.state.paused) { unlockAudio(); return livePlay(); }
  party.localPause = !party.localPause;
  if (party.localPause) audio.pause();
  else { unlockAudio(); partyFollow(); toast("De retour en synchro"); }
  renderParty();
}

async function partyCommand(action) {
  try { partyHandle(await api(partyPath("/command"), { method: "POST", body: JSON.stringify({ action }) })); haptic(); }
  catch (e) { toast(e.message); }
}

async function partyPropose(t) {
  if (!party.state) return;
  if (partyPilot()) return playNext(t);
  try {
    partyHandle(await api(partyPath("/queue"), { method: "POST", body: JSON.stringify({ track: cleanTrack(t) }) }));
    toast("Proposé à la session");
  } catch (e) { toast(e.message); }
}

/** Transport de l'invité (mini-lecteur, lecteur, touches) : rien ne doit le
    désynchroniser. Renvoie vrai si l'action a été prise en charge ici. */
function partyIntercept(action) {
  if (!partyGuest()) return false;
  if (action === "toggle") { partyToggleLocal(); return true; }
  if (station.state?.track) { toast("En direct : on ne passe pas tout seul. Vote pour passer !"); return true; }
  if (partyMay("change_track")) { partyCommand(action === "prev" ? "previous" : action); return true; }
  toast("C'est l'hôte qui choisit la musique : propose un titre ou vote pour passer");
  return true;
}

/** Après un rechargement de la page : retour dans la session en cours. */
async function partyRestore() {
  const code = store.get("sona.party");
  if (!code || party.state || station.state) return;
  try { await partyEnter(await api(`/party/${encodeURIComponent(code)}/join`, { method: "POST" })); toast("De retour dans l'écoute ensemble"); }
  catch (e) {
    // Réseau coupé ou serveur qui redémarre : la session est sûrement toujours là.
    if (e.status === 404 || e.status === 403) store.set("sona.party", null); else setTimeout(partyRestore, 5000);
  }
}

// Retour au premier plan ou réseau retrouvé : l'attente en cours est peut-être morte, on en relance une.
for (const [target, event] of [[document, "visibilitychange"], [window, "online"]]) target.addEventListener(event, () => {
  if (document.hidden) return;
  if (party.state) partyLoop(++party.gen);
  if (station.state) stationLoop(++station.gen);
});

/** Menu « Proposer un titre » de l'écoute ensemble : recherche (exclus compris) et, sans saisie, des idées à un
 * toucher : suggestions proches du titre en cours, exclus, tes likes, écoutés récemment, playlists. La feuille reste
 * ouverte : on peut proposer plusieurs titres d'affilée (✓ = déjà dans la file ou vient de passer). */
function partyPicker() {
  const host = party.state?.is_host;
  const TABS = [["suggest", "Pour la session"], ["exclus", "Exclus"], ["likes", "Tes likes"], ["recent", "Récents"], ["playlists", "Playlists"]];
  const wrap = openSheet(`<h2 class="sheet-title">${host ? "Ajouter un titre" : "Proposer un titre"}</h2>
    <input class="field" id="pp-q" type="search" placeholder="Titre, artiste, exclu…" autocomplete="off">
    <div class="pp-tabs" id="pp-tabs">${TABS.map(([k, l]) => `<button data-pp="${k}">${l}</button>`).join("")}</div>
    <p class="muted pp-limit" id="pp-limit"></p><div class="menu pp-list" id="pp-list"></div>`, { cls: "tall pp" });
  const input = $("#pp-q", wrap), list = $("#pp-list", wrap);
  const ui = { tab: "suggest", rows: [], playlist: null };
  const cache = {};
  const load = (key, fn) => (cache[key] ||= fn().catch(() => []));
  const exclusives = () => load("exclus", async () => (await api("/exclusives")).tracks);
  const added = new Set();
  const taken = (t) => added.has(trackKey(t)) || party.state?.queue.some((q) => sameTrack(q.track, t)) || (party.state?.history || []).slice(0, 5).some((h) => sameTrack(h, t));
  const limit = () => {
    const s = party.state;
    if (!s || s.is_host) return "";
    const mine = s.queue.filter((q) => q.mine).length;
    return `${mine}/${s.per_user} propositions en attente`;
  };
  const row = (t, i) => `<button class="menu-item pp-row ${taken(t) ? "done" : ""}" data-i="${i}"><img class="mi-thumb" src="${esc(big(t.cover_url, 120))}" alt="">
    <span class="mi-text"><span class="mi-label">${esc(t.title)}${t.exclusive ? ` <span class="tag-exclu">Exclu</span>` : ""}</span><span class="mi-sub">${esc(t.artist)}</span></span>
    <span class="pp-add">${taken(t) ? icons.check : icons.plus}</span></button>`;
  const empty_ = (text) => `<p class="muted pp-empty">${esc(text)}</p>`;
  const paint = (items, { heads = false, note = "" } = {}) => {
    ui.rows = items;
    $("#pp-limit", wrap).textContent = limit();
    let last = "";
    list.innerHTML = (items.length ? items.map((t, i) => {
      const head = heads && t.artist !== last ? `<div class="pp-head">${esc(last = t.artist)}</div>` : "";
      return head + row(t, i);
    }).join("") : empty_(note || "Rien à proposer ici pour le moment.")) ;
  };
  const sortedExclusives = async () => [...await exclusives()].sort((a, b) => a.artist.localeCompare(b.artist, "fr") || a.title.localeCompare(b.title, "fr"));
  const show = async () => {
    $$("[data-pp]", wrap).forEach((b) => b.classList.toggle("on", !input.value.trim() && b.dataset.pp === ui.tab));
    list.innerHTML = empty_("Chargement…");
    const tab = ui.tab;
    let items = [];
    if (tab === "suggest") {
      const cur = party.state?.track;
      const [near, ex, likes] = await Promise.all([cur ? load(`near:${cur.source_id}`, () => djLoader(cur)()) : [], exclusives(),
        load("likes", () => likedTracks(200))]);
      const pick = (l, n) => shuffled(l.filter((t) => t?.source && !sameTrack(t, cur))).slice(0, n);
      const seen = new Set();
      items = [...pick(near, 10), ...pick(ex, 4), ...pick(likes, 6)].filter((t) => !seen.has(trackKey(t)) && seen.add(trackKey(t)));
      paint(items, { note: "Lance un titre pour avoir des idées proches de lui." });
    } else if (tab === "exclus") paint(await sortedExclusives(), { heads: true, note: "Aucun exclu pour le moment." });
    else if (tab === "likes") paint(await load("likes", () => likedTracks(200)), { note: "Tu n'as encore aimé aucun titre." });
    else if (tab === "recent") paint(playsToTracks(await load("recent", () => api("/plays/recent?limit=80")), 40), { note: "Rien d'écouté récemment." });
    else if (tab === "playlists") {
      if (ui.playlist) {
        const pl = await load(`pl:${ui.playlist.id}`, () => api(`/me/playlists/${ui.playlist.id}`));
        paint((pl.entries || []).map((e) => e.track), { note: "Playlist vide." });
        list.insertAdjacentHTML("afterbegin", `<button class="menu-item pp-back" data-back>${icons.left} ${esc(ui.playlist.name)}</button>`);
      } else {
        const pls = await load("playlists", () => api("/me/playlists"));
        ui.rows = [];
        list.innerHTML = pls.length ? pls.map((p, i) => `<button class="menu-item" data-pl="${i}"><img class="mi-thumb" src="${esc(big(p.cover_url || p.covers?.[0], 120))}" alt="">
          <span class="mi-text"><span class="mi-label">${esc(p.name)}</span><span class="mi-sub">${plural(p.track_count, "titre")}</span></span></button>`).join("") : empty_("Aucune playlist.");
        $$("[data-pl]", list).forEach((b) => (b.onclick = () => { ui.playlist = pls[+b.dataset.pl]; show(); }));
      }
    }
    $("[data-back]", list)?.addEventListener("click", () => { ui.playlist = null; show(); });
  };
  const search = async () => {
    const q = input.value.trim();
    if (q.length < 2) return show();
    $$("[data-pp]", wrap).forEach((b) => b.classList.remove("on"));
    const f = fold(q);
    const [ex, found] = await Promise.all([exclusives(), api(`/search?q=${encodeURIComponent(q)}&limit=15`).then((r) => r.tracks).catch(() => [])]);
    if (input.value.trim() !== q) return; // une saisie plus récente a pris le relais
    const mine = ex.filter((t) => fold(`${t.title} ${t.artist} ${t.album || ""} ${t.persona || ""}`).includes(f)).slice(0, 8);
    const seen = new Set(mine.map(trackKey));
    paint([...mine, ...found.filter((t) => !seen.has(trackKey(t)))], { note: "Aucun résultat." });
  };
  let timer;
  input.oninput = () => { clearTimeout(timer); timer = setTimeout(search, 250); };
  $$("[data-pp]", wrap).forEach((b) => (b.onclick = () => { input.value = ""; ui.tab = b.dataset.pp; ui.playlist = null; show(); }));
  list.onclick = async (e) => {
    const b = e.target.closest("[data-i]");
    const t = b && ui.rows[+b.dataset.i];
    if (!t || taken(t)) return;
    await partyPropose(t);
    if (host) added.add(trackKey(t)); // l'hôte ajoute à sa propre file : pas de proposition à relire
    if (b.isConnected) { b.classList.toggle("done", taken(t)); $(".pp-add", b).innerHTML = taken(t) ? icons.check : icons.plus; $("#pp-limit", wrap).textContent = limit(); }
  };
  setTimeout(() => input.focus(), 250);
  show();
}

// ── Réglages ─────────────────────────────────────────────────────────────

const toggleRow = (key, title, sub, on) => `<label class="switch-row"><span><b>${esc(title)}</b>${sub ? `<small>${esc(sub)}</small>` : ""}</span>
  <input type="checkbox" data-setting="${key}" ${on ? "checked" : ""}><i></i></label>`;
// Une ligne sans adresse ouvre une feuille : c'est un bouton, atteignable au clavier.
const linkRow = (attrs, icon, title, sub = "") => `<a class="set-row" ${attrs}${attrs.includes("href=") ? "" : ' role="button" tabindex="0"'}><span class="mi-icon">${icon}</span><span class="set-text"><b>${esc(title)}</b>${sub ? `<small>${esc(sub)}</small>` : ""}</span>${icons.right}</a>`;

function viewAppearance() {
  const chip = (attr, val, label, on) => `<button class="chip${on ? " on" : ""}" data-${attr}="${val}">${label}</button>`;
  const accents = Object.entries(ACCENTS).map(([id, [name, c]]) => `<button class="look-sw${look.accent === id ? " on" : ""}" data-accent="${id}" style="--c:${c || "#f2f5fb"}" aria-label="${esc(name)}"><span>${esc(name)}</span></button>`).join("");
  setTimeout(bindAppearance);
  return settingsShell("appearance", `<h2 class="page-title">Apparence</h2>
    <p class="page-sub">Choisis la couleur et les formes de Sona. Les changements sont immédiats et restent sur cet appareil.</p>
    <div class="look-preview" aria-hidden="true"><i></i><span><b>Aperçu</b><small>La couleur et les formes choisies</small></span><em>${icons.play}</em></div>
    <h3 class="set-head">Couleur</h3><div class="look-accents">${accents}</div>
    <h3 class="set-head">Interface</h3><div class="set-group">
      <label class="switch-row"><span><b>Teinte de la pochette</b><small>Les pages d'album, de playlist et d'artiste prennent la couleur de leur pochette.</small></span><input type="checkbox" data-look-tint ${look.tint ? "checked" : ""}><i></i></label>
      <div class="set-row look-seg"><span class="set-text"><b>Formes</b><small>Les coins des cartes, des panneaux et des boutons.</small></span><span class="chips">${chip("shape", "arrondi", "Arrondies", look.shape === "arrondi")}${chip("shape", "net", "Nettes", look.shape === "net")}</span></div>
      <div class="set-row look-seg look-wide-only"><span class="set-text"><b>Menu</b><small>Rail d'icônes ou panneau ouvert, retenu sur cet appareil (Ctrl/⌘ + B). Auto : ouvert sur grand écran.</small></span><span class="chips">${chip("menu", "auto", "Auto", !look.menu)}${chip("menu", "rail", "Rail", look.menu === "rail")}${chip("menu", "ouvert", "Ouvert", look.menu === "ouvert")}</span></div>
      <label class="switch-row look-wide-only"><span><b>Déplier au survol</b><small>Menu en rail : passer la souris dessus le déplie par-dessus la page, sans la décaler.</small></span><input type="checkbox" data-look-hover ${look.hover !== false ? "checked" : ""}><i></i></label>
    </div>
    <h3 class="set-head">Paroles</h3><div class="set-group">
      <label class="switch-row"><span><b>Défilement automatique</b><small>Les paroles suivent le titre et se recentrent toutes seules.</small></span><input type="checkbox" data-look-lyrauto ${look.lyrAuto ? "checked" : ""}><i></i></label>
      <label class="switch-row"><span><b>Flou des lignes voisines</b><small>Estompe les lignes qui ne sont pas chantées.</small></span><input type="checkbox" data-look-lyrblur ${look.lyrBlur ? "checked" : ""}><i></i></label>
      <div class="set-row look-seg"><span class="set-text"><b>Décalage global</b><small>Casque Bluetooth ou enceinte en retard ? Avance ou retarde les paroles sur cet appareil.</small></span>
        <span class="lyr-step"><button data-lyr-global="-0.05" aria-label="Retarder les paroles">−</button><output id="lyr-global">${offsetLabel(Number(look.lyrOffset) || 0)}</output><button data-lyr-global="0.05" aria-label="Avancer les paroles">+</button></span></div>
    </div>
    <button class="btn ghost" data-look-reset style="margin-top:28px">Réinitialiser l'apparence</button>`);
}

function bindAppearance() {
  const root = $(".page");
  if (!root) return;
  const mark = () => {
    $$("[data-accent]", root).forEach((b) => b.classList.toggle("on", b.dataset.accent === look.accent));
    $$("[data-shape]", root).forEach((b) => b.classList.toggle("on", b.dataset.shape === look.shape));
    $$("[data-menu]", root).forEach((b) => b.classList.toggle("on", b.dataset.menu === (look.menu || "auto")));
    const hov = $("[data-look-hover]", root);
    if (hov) hov.checked = look.hover !== false;
    const tint = $("[data-look-tint]", root);
    if (tint) tint.checked = look.tint;
    const auto = $("[data-look-lyrauto]", root), blur = $("[data-look-lyrblur]", root), glob = $("#lyr-global", root);
    if (auto) auto.checked = look.lyrAuto;
    if (blur) blur.checked = look.lyrBlur;
    if (glob) glob.textContent = offsetLabel(Number(look.lyrOffset) || 0);
  };
  root.addEventListener("click", (e) => {
    const b = e.target.closest("[data-accent], [data-shape], [data-menu], [data-look-reset]");
    // `<html>` porte aussi data-shape et data-menu : sans ce test, un clic sur n'importe quel
    // interrupteur de la page remontait jusque-là et lui remettait son ancienne valeur.
    if (!b || !root.contains(b)) return;
    haptic();
    if (b.dataset.lookReset !== undefined) setLook({ ...LOOK_DEFAULT });
    else if (b.dataset.accent) setLook({ accent: b.dataset.accent });
    else if (b.dataset.shape) setLook({ shape: b.dataset.shape });
    else if (b.dataset.menu) setLook({ menu: b.dataset.menu === "auto" ? null : b.dataset.menu });
    mark();
  });
  $("[data-look-tint]", root)?.addEventListener("change", (e) => setLook({ tint: e.target.checked }));
  $("[data-look-hover]", root)?.addEventListener("change", (e) => setLook({ hover: e.target.checked }));
  $("[data-look-lyrauto]", root)?.addEventListener("change", (e) => setLook({ lyrAuto: e.target.checked }));
  $("[data-look-lyrblur]", root)?.addEventListener("change", (e) => setLook({ lyrBlur: e.target.checked }));
  // Décalage global des paroles : 0,05 s par appui, borné à ±1,5 s.
  $$("[data-lyr-global]", root).forEach((b) => (b.onclick = () => {
    const v = Math.round(Math.max(-1.5, Math.min(1.5, (Number(look.lyrOffset) || 0) + Number(b.dataset.lyrGlobal))) * 100) / 100;
    setLook({ lyrOffset: v });
    mark();
  }));
}

/* Réglages : une liste de catégories et celle qui est ouverte. Sur grand écran, les deux côte à côte ;
   au téléphone, la liste (#/settings) puis la catégorie. */

/** [identifiant, adresse, icône, titre, résumé] de chaque catégorie. */
function settingsSections() {
  return [
    ["account", "#/settings/account", icons.user, "Compte", account.guest ? "Crée-en un pour garder tes données" : "Profil, connexion, données"],
    ["playback", "#/settings/playback", icons.speaker, "Lecture", "Enchaînement, qualité, son"],
    ["appearance", "#/appearance", icons.sparkles, "Apparence", "Couleur, formes, menu, paroles"],
    ["privacy", "#/settings/privacy", icons.lock, "Confidentialité", "Qui voit quoi, sosie, liens publics"],
    ["services", "#/settings/services", icons.share, "Services connectés", "Last.fm, import de playlists"],
    desktop && ["computer", "#/settings/computer", icons.laptop, desktop.platform === "darwin" ? "Ce Mac" : "Ce PC", "Démarrage, pauses, raccourcis"],
    desktop && ["iphone", "#/iphone", icons.phone, "Sona sur l'iPhone", "Installer et renouveler l'app"],
    desktop && ["updates", "#/settings/updates", icons.download, "Mises à jour", "Sona pour Windows et iPhone"],
    ["app", "#/settings/app", icons.pulse, "Aide et à propos", "Appareils, état, version"],
  ].filter(Boolean);
}

function settingsShell(current, inner, { hub = false } = {}) {
  const name = account.display_name || account.username;
  return page(`<div class="set-layout${hub ? " hub" : ""}">
    <nav class="set-nav" aria-label="Catégories des réglages">
      <h1 class="set-nav-title">Réglages</h1>
      <a class="set-account" href="#/settings/account">${avatar(account.avatar_url, name, "profile-avatar small")}<span><b>${esc(name)}</b><small>${account.guest ? "Compte temporaire" : `@${esc(account.username)}`}</small></span></a>
      <div class="set-links">${settingsSections().map(([id, href, icon, title, sub]) => `<a class="set-link" href="${href}"${id === current ? ' aria-current="page"' : ""}>${icon}<span><b>${esc(title)}</b><small>${esc(sub)}</small></span>${icons.right}</a>`).join("")}</div>
      <button class="set-signout" data-signout>${account.guest ? "Quitter Sona" : "Se déconnecter"}</button>
    </nav>
    <div class="set-body">${inner}</div></div>`);
}

const settingsLoading = (current, title) => { $("#content").innerHTML = settingsShell(current, `<h2 class="page-title">${esc(title)}</h2><div class="loading-row"><span class="spinner"></span></div>`); };

const setGroup = (title, rows, attrs = "") => `${title ? `<h3 class="set-head">${esc(title)}</h3>` : ""}<div class="set-group" ${attrs}>${rows}</div>`;

function settingsRoute(sub) {
  if (sub === "account") return SonaSettings.viewAccount();
  if (sub === "privacy") return SonaSettings.viewPrivacy();
  if (sub === "services") return SonaSettings.viewServices();
  if (sub === "computer" && desktop) return viewComputerSettings();
  if (sub === "updates" && desktop) return viewUpdateSettings();
  if (sub === "app") return viewAboutSettings();
  return viewPlaybackSettings(!sub);
}

/** Aussi la page d'accueil des réglages (`hub`) : au téléphone, on n'y voit que la liste. */
async function viewPlaybackSettings(hub = false) {
  if (!hub) settingsLoading("playback", "Lecture");
  const settings = await api("/settings").catch(() => state.settings);
  state.settings = settings;
  setTimeout(bindSettings);
  const quality = { lossless: "Lossless (tes fichiers et exclus)", standard: "Standard (débit réduit)" }[settings?.quality] || "Meilleure disponible";
  const rows = `${settings ? toggleRow("autoplay", "Lecture automatique", "Quand la file se termine, des titres proches continuent.", settings.autoplay) : `<p class="set-row muted">Réglages du serveur indisponibles. Réessaie dans un instant.</p>`}
    ${settings ? linkRow("data-quality", icons.wave, "Qualité audio", quality) : ""}
    ${soundAvailable ? linkRow("data-sound", icons.wave, "Son", "Égaliseur, volume égalisé, fondu entre les titres") : ""}`;
  setTimeout(bindPlayerSettings);
  return settingsShell("playback", `<h2 class="page-title">Lecture</h2>${setGroup("", rows)}${playerSettingsHtml()}`, { hub });
}

// ── Réglages du lecteur plein écran (gardés sur cet appareil) ──────────────
const PLAYER_KEYS = ["sona.npCinema", "sona.ambient", "sona.clipSubs", "sona.clipLyr", "sona.clipFit", "sona.clipSides", "sona.clipQuality", "sona.clip", "sona.lyrAlt"];
function playerSettingsHtml() {
  const chip = (attr, val, label, on) => `<button class="chip${on ? " on" : ""}" data-${attr}="${val}" aria-pressed="${on}">${label}</button>`;
  const fit = npClip.fit(), q = npClip.quality();
  const row = (key, title, sub, on) => `<label class="switch-row"><span><b>${esc(title)}</b><small>${esc(sub)}</small></span><input type="checkbox" data-player="${key}" ${on ? "checked" : ""}><i></i></label>`;
  return `<h3 class="set-head">Lecteur plein écran</h3><div class="set-group" id="player-settings">
    ${row("clip", "Clip d'office", "Quand un titre a un clip, il se lance à la place de la pochette.", store.get("sona.clip") === "1")}
    ${row("subs", "Paroles sur le clip", "Les paroles s'affichent à côté de l'image, mot à mot (une ligne en sous-titre sur téléphone). Touche T pour changer de façon.", npSubs.on())}
    ${row("ambient", "Ambiance lumineuse", "Un halo de la couleur du clip derrière l'image. Ordinateur seulement ; coupé en économie de données.", store.get("sona.ambient") !== "0")}
    ${row("cinema", "Mode cinéma", "Les commandes s'effacent après 4 s sans mouvement devant un clip ou un style immersif.", npCinemaOn())}
    <div class="set-row look-seg"><span class="set-text"><b>Format de l'image</b><small>Touche Z dans le lecteur.</small></span><span class="chips">${npClip.fits.map(([k, label]) => chip("player-fit", k, label, fit === k)).join("")}</span></div>
    <div class="set-row look-seg"><span class="set-text"><b>Mode carte</b><small>Le clip posé sur le fond animé. « Automatique » : quand l'image ne remplit pas l'écran. Ordinateur seulement.</small></span><span class="chips">${npClip.sidesList.map(([k, label]) => chip("player-sides", k, label, npClip.sides() === k)).join("")}</span></div>
    <div class="set-row look-seg"><span class="set-text"><b>Qualité de l'image</b><small>En automatique, Sona choisit la meilleure résolution disponible, jusqu'au 1080p (480p en économiseur de données) ; la 4K se choisit ici. Le menu du clip indique la résolution reçue.</small></span><span class="chips">${chip("player-q", "0", "Auto", !q)}${npClip.QUALITIES.map((h) => chip("player-q", h, `${h}p`, q === h)).join("")}</span></div>
  </div><button class="btn ghost" data-player-reset style="margin-top:18px">Réinitialiser le lecteur</button>`;
}

function bindPlayerSettings() {
  const root = $("#player-settings");
  if (!root) return;
  const page = root.parentNode;
  const mark = () => {
    $$("[data-player-fit]", page).forEach((b) => { const on = b.dataset.playerFit === npClip.fit(); b.classList.toggle("on", on); b.setAttribute("aria-pressed", on); });
    $$("[data-player-sides]", page).forEach((b) => { const on = b.dataset.playerSides === npClip.sides(); b.classList.toggle("on", on); b.setAttribute("aria-pressed", on); });
    $$("[data-player-q]", page).forEach((b) => { const on = Number(b.dataset.playerQ) === npClip.quality(); b.classList.toggle("on", on); b.setAttribute("aria-pressed", on); });
  };
  const apply = () => { npCinema.sync(); npSubs.refresh(); npClip.sync(); if (state.npOpen) renderNowPlaying(); };
  $$("[data-player]", root).forEach((input) => (input.onchange = () => {
    const on = input.checked;
    const key = input.dataset.player;
    if (key === "clip") store.set("sona.clip", on ? "1" : null);
    else if (key === "subs") { store.set("sona.clipSubs", null); store.set("sona.clipLyr", on ? null : "off"); }
    else if (key === "ambient") store.set("sona.ambient", on ? null : "0");
    else if (key === "cinema") store.set("sona.npCinema", on ? null : "0");
    apply();
  }));
  page.addEventListener("click", (e) => {
    const f = e.target.closest("[data-player-fit]"), q = e.target.closest("[data-player-q]"), sd = e.target.closest("[data-player-sides]");
    if (f) { store.set("sona.clipFit", f.dataset.playerFit === "auto" ? null : f.dataset.playerFit); npClip.sync(); mark(); }
    else if (sd) { npClip.setSides(sd.dataset.playerSides); mark(); }
    else if (q) { npClip.setQuality(Number(q.dataset.playerQ)); mark(); }
    else if (e.target.closest("[data-player-reset]")) {
      PLAYER_KEYS.forEach((k) => store.set(k, null));
      $$("[data-player]", root).forEach((i) => { const k = i.dataset.player; i.checked = k !== "clip"; });
      toast("Lecteur réinitialisé");
      apply(); mark();
    }
  });
}

/** Ajouté à Confidentialité : sosie, ce qui est public, historique de navigation. */
async function privacyExtras() {
  const settings = await api("/settings").catch(() => state.settings);
  state.settings = settings;
  return `${settings && !account.guest && settings.sosie_enabled !== undefined ? `<h3 class="set-head" id="sosie">Sosie musical</h3><div class="set-group">
      ${toggleRow("sosie_enabled", "Trouver mon sosie musical", "Compare tes goûts avec ceux des personnes qui ont aussi activé l’option.", settings.sosie_enabled)}
      ${toggleRow("sosie_show_location", "Montrer ma zone", "La grande ville la plus proche, jamais ton adresse, et seulement à ton sosie s’il a aussi activé l’option.", settings.sosie_show_location)}
    </div>` : ""}
    ${setGroup("Partage public", `${linkRow("data-public-link", icons.globe, "Page « J'écoute » publique", "Un lien qui montre en direct ce que tu écoutes")}
      ${linkRow("data-share-links", icons.share, "Liens de partage", "Tes liens publics, leurs vues ; les révoquer")}`)}
    ${setGroup("Sur Sona", linkRow("data-clear-history", icons.clock, "Effacer l'historique de navigation", "Les fiches consultées récemment"))}`;
}

function viewComputerSettings() {
  setTimeout(() => { bindSettings(); renderDesktopSettings(); });
  return settingsShell("computer", `<h2 class="page-title">${desktop.platform === "darwin" ? "Ce Mac" : "Ce PC"}</h2><div id="desk-settings"><div class="loading-row"><span class="spinner"></span></div></div>`);
}

function viewUpdateSettings() {
  setTimeout(() => { bindSettings(); renderUpdates(); });
  return settingsShell("updates", `<h2 class="page-title">Mises à jour</h2>${setGroup("", `<p class="set-row muted">Chargement…</p>`, 'id="desk-updates"')}`);
}

async function viewAboutSettings() {
  settingsLoading("app", "Aide et à propos");
  const health = await fetch(`${BASE}/health`).then((r) => r.json()).catch(() => null);
  setTimeout(bindSettings);
  const install = desktop ? "" : `<a class="set-row" href="${WINDOWS_PAGE}" target="_blank" rel="noopener"><span class="set-text"><b>Installer Sona pour Windows</b><small>L'app d'ordinateur : télécommande, raccourcis, Discord</small></span>${icons.right}</a>
    ${standalone ? `<div class="set-row"><span class="set-text"><b>Sona est installé</b><small>Ouvert depuis l'écran d'accueil</small></span></div>`
      : linkRow("data-install-app", icons.install, "Installer Sona sur l'écran d'accueil", isIOS ? "Partager → Sur l'écran d'accueil" : "Comme une vraie app, en plein écran")}`;
  return settingsShell("app", `<h2 class="page-title">Aide et à propos</h2>
    ${setGroup("", `${install}
      ${linkRow('href="#/devices"', icons.devices, "Appareils", "Tes PC enregistrés, à piloter d'un appui")}
      ${linkRow('href="#/status"', icons.pulse, "État de Sona", "Serveur, Relais, télécommande, Stream Deck…")}
      ${linkRow('href="#/recent"', icons.clock, "Écoutes récentes", "Tout ce que tu as écouté")}`)}
    ${account.is_team ? setGroup("Équipe", `${linkRow('href="#/admin"', icons.lock, ...(account.is_admin ? ["Administration", "Tout le panneau"] : account.is_staff ? ["Modération", "Signalements, utilisateurs, sanctions"] : ["Communauté", "Idées, avis, signalements, annonces"]))}
      ${(account.is_owner ?? account.is_admin) ? linkRow('href="#/health"', icons.pulse, "Santé de la lecture", "Cookies YouTube, yt-dlp") : ""}`) : ""}
    ${setGroup("Serveur", `<div class="set-row"><span class="set-text"><b>Version</b><small>${esc(health?.version || "inconnue")}</small></span></div>
      <div class="set-row"><span class="set-text"><b>Lecture</b><small>${esc({ ok: "Tout fonctionne", degraded: "Perturbée", down: "En panne" }[health?.streaming] || "État inconnu")}</small></span></div>`)}`);
}

function bindSettings() {
  if (sessionStorage.getItem("sona.goSosie") && $("#sosie")) { // arrivé depuis le Sonadump
    sessionStorage.removeItem("sona.goSosie");
    $("#sosie").scrollIntoView({ block: "start" });
  }
  $$("[data-setting]").forEach((input) => (input.onchange = async () => {
    const key = input.dataset.setting;
    const on = input.checked;
    haptic();
    try {
      if (["autoplay", "sosie_enabled", "sosie_show_location"].includes(key)) state.settings = await api("/settings", { method: "PUT", body: JSON.stringify({ [key]: on }) });
    } catch (e) { input.checked = !on; toast(e.message); }
  }));
  const act = (selector, run) => $(selector)?.addEventListener("click", run);
  act("[data-quality]", () => actionSheet("Qualité audio", [["lossless", "Lossless (tes fichiers et exclus)"], ["best", "Meilleure disponible"], ["standard", "Standard (débit réduit)"]].map(([q, label]) => ({
    label, checked: state.settings?.quality === q, run: async () => { state.settings = await api("/settings", { method: "PUT", body: JSON.stringify({ quality: q }) }); route(); },
  }))));
  act("[data-clear-history]", async () => {
    if (!(await confirmSheet("Effacer l'historique de navigation ?", "Effacer"))) return;
    await api("/history", { method: "DELETE" }).then(() => toast("Historique effacé")).catch((e) => toast(e.message));
  });
  act("[data-install-app]", installApp);
  act("[data-sound]", soundSheet);
  act("[data-public-link]", publicLinkSheet);
  act("[data-share-links]", shareLinksSheet);
}

document.addEventListener("keydown", (e) => {
  if ((e.key !== "Enter" && e.key !== " ") || !e.target.matches?.("a.set-row[role=button]")) return;
  e.preventDefault();
  e.stopPropagation(); // sinon Espace met aussi la lecture en pause
  e.target.click();
}, true);

// La liste des réglages reste à l'écran d'une catégorie à l'autre : son bouton est écouté une fois pour toutes.
document.addEventListener("click", async (e) => {
  if (!e.target.closest(".set-signout")) return;
  if (Sona.auth.isGuest()) return SonaUI.guestSheet({ leaving: true });
  if (!(await confirmSheet("Se déconnecter de Sona ?", "Se déconnecter"))) return;
  await Sona.auth.signOut();
  signOutLocal(true);
});

// ── Page publique « J'écoute » ───────────────────────────────────────────

const publicUrl = (token) => `${SERVER || location.origin}/p/${token}`;

async function publicLinkSheet() {
  const { token } = await api("/me/public-link");
  const share = (url) => navigator.share
    ? navigator.share({ title: "J'écoute sur Sona", url }).catch(() => {})
    : navigator.clipboard?.writeText(url).then(() => toast("Lien copié"));
  if (!token) {
    if (!(await confirmSheet("Créer ta page « J'écoute » ? Toute personne qui a le lien verra ce que tu écoutes, en direct (à mettre sur ton profil Discord, Instagram…).", "Créer le lien"))) return;
    const created = await api("/me/public-link", { method: "POST" });
    desk.publicUrl = publicUrl(created.token);
    toast("Lien créé");
    return publicLinkSheet();
  }
  const url = publicUrl(token);
  actionSheet("Page « J'écoute »", [
    { icon: icons.share, label: "Partager le lien", sub: url.replace(/^https?:\/\//, ""), run: () => share(url) },
    { icon: icons.globe, label: "Ouvrir la page", run: () => window.open(url, "_blank", "noopener") },
    { icon: icons.repeat, label: "Changer de lien", sub: "L'ancien ne marchera plus", run: async () => {
      const created = await api("/me/public-link", { method: "POST" });
      desk.publicUrl = publicUrl(created.token);
      toast("Nouveau lien créé");
      publicLinkSheet();
    } },
    { icon: icons.trash, label: "Supprimer la page", danger: true, run: async () => {
      await api("/me/public-link", { method: "DELETE" });
      desk.publicUrl = null;
      toast("Page supprimée");
    } },
  ], { header: `<h2 class="sheet-title">Page « J'écoute »</h2><p class="muted">Ce que tu écoutes en direct, sinon ta dernière écoute. Rien n'apparaît quand « Partager mon écoute » est coupé.</p>` });
}

// ── Événements audio ─────────────────────────────────────────────────────

audio.volume = volGain();
const syncPlayState = () => {
  $$('[data-act="toggle"]').forEach((b) => (b.innerHTML = playbackPaused() ? icons.play : icons.pause));
  const npToggle = $("#np-toggle");
  if (npToggle) npToggle.innerHTML = playbackPaused() ? icons.play : icons.pause;
  $("#np")?.classList.toggle("paused", playbackPaused());
  $$(".bars").forEach((b) => b.classList.toggle("paused", playbackPaused()));
  $$('[data-mp="toggle"]').forEach((b) => (b.innerHTML = playbackPaused() ? icons.play : icons.pause));
  if ("mediaSession" in navigator) navigator.mediaSession.playbackState = playbackPaused() ? "paused" : "playing";
};
audio.addEventListener("play", syncPlayState);
audio.addEventListener("pause", syncPlayState);
// En pause : plus « en train d'écouter » pour les amis ; reprise : de nouveau.
let presenceTimer = null;
audio.addEventListener("pause", () => {
  clearTimeout(presenceTimer);
  presenceTimer = setTimeout(() => { if (audio.paused && account && !cast.screen) api("/plays/now", { method: "DELETE" }).catch(() => {}); }, 3000);
});
audio.addEventListener("play", () => {
  clearTimeout(presenceTimer);
  const t = state.queue[state.index];
  if (t && audio.currentTime > 2) reportNowPlaying(t, audio.currentTime);
});
audio.addEventListener("loadedmetadata", renderMoments);
audio.addEventListener("ended", () => {
  if (isSilence()) return;
  if (sleep.endOfTrack) { setSleep(0); toast("Bonne nuit"); return; }
  // Fin du dernier titre d'une soirée : on reste sur le verdict, sans enchaîner.
  if (station.state?.soiree && sameTrack(state.queue[state.index], station.state.soiree.last)) return;
  next(true);
});
/** Pourquoi un titre ne se lance pas : on relit la réponse du serveur (une ligne de flux) au lieu d'un message générique. */
async function explainPlaybackError(src) {
  if (isCdUrl(src)) return "Le CD n'est plus dans le lecteur, ou la piste est illisible";
  if (!navigator.onLine) return "Pas de connexion à internet";
  try {
    const res = await fetch(src, { headers: { Range: "bytes=0-0" } });
    if (res.ok || res.status === 206) return "Ce titre ne se lance pas";
    let detail = "";
    try { detail = (await res.json()).detail || ""; } catch {}
    if (res.status === 401) return "Session expirée : reconnecte-toi";
    if (res.status === 404) return detail && typeof detail === "string" ? detail : "Titre introuvable chez la source";
    if (res.status === 429) return "Trop de demandes : réessaie dans un instant";
    if (res.status >= 500) return detail && typeof detail === "string" ? detail : "YouTube ne répond pas pour ce titre pour le moment";
    return detail && typeof detail === "string" ? detail : "Ce titre ne se lance pas";
  } catch { return "Le serveur Sona est injoignable"; }
}

audio.addEventListener("error", async () => {
  if (!audio.src || isSilence()) return;
  // Flux coupé (longue pause, adresse renouvelée, coupure passagère) : on recharge
  // le titre au même endroit, deux fois au plus, avant d'afficher une erreur ou
  // de passer au suivant.
  const current = state.queue[state.index];
  const guest = partyGuest();
  if (current && (!audio.src.startsWith("blob:") || playsUpcoming()) && audioRetry.count < (guest ? 5 : 2)) {
    audioRetry.count++;
    const at = audio.currentTime, playing = guest || !audio.paused;
    await Promise.all([new Promise((r) => setTimeout(r, (guest ? 2000 : 600) * audioRetry.count)), token && keepToken()]);
    if (state.queue[state.index] !== current) return; // le titre a changé entre-temps
    reloadAudio(at, playing);
    return;
  }
  // Le son du clip ne vient pas : le morceau lui-même reprend, plutôt que de passer au titre suivant.
  if (npClip.fallback()) return;
  const reason = await explainPlaybackError(audio.src);
  if (partyGuest()) return toast(`${reason} — ${station.state ? "la station" : "l'hôte"} continue`);
  // Trois titres d'affilée illisibles : le problème n'est pas le titre, on s'arrête au lieu de vider la file.
  if (++audioRetry.failed >= 3) { audioRetry.failed = 0; return toast(`${reason} — lecture arrêtée`); }
  toast(`${reason} — passage au suivant`);
  setTimeout(() => next("error"), 1200);
});
/** Compte l'écoute (statistiques, Last.fm) une fois le titre assez entendu, ici ou sur l'écran où on diffuse. */
function countListen(t, dur) {
  // Même règle que l'app : écoute comptée à la moitié du titre ou à 4 min.
  if (t && !state.scrobbled && dur > 30 && state.listened >= Math.min(dur / 2, 240)) {
    state.scrobbled = true;
    api("/plays", {
      method: "POST",
      body: JSON.stringify({ plays: [{
        title: t.title, artist: t.artist, album: t.album, source: t.source, source_id: t.source_id,
        artist_source_id: t.artist_source_id, album_source_id: t.album_source_id, cover_url: t.cover_url,
        duration_seconds: Math.round(dur), listened_seconds: Math.round(state.listened), played_at: state.startedAt,
      }] }),
    }).catch(() => {});
  }
}
audio.addEventListener("timeupdate", () => {
  updateProgress();
  const t = state.queue[state.index];
  const dur = audio.duration && isFinite(audio.duration) ? audio.duration : t?.duration_seconds || 0;
  const delta = audio.currentTime - state.lastTick;
  state.lastTick = audio.currentTime;
  if (!audio.paused && delta > 0 && delta < 1.5) state.listened += delta;
  countListen(t, dur);
  if (!audio.paused) loadUpcoming();
  syncLyrics(false);
  checkMoments();
  // Position pour l'écran verrouillé (barre de progression du téléphone).
  if ("mediaSession" in navigator && navigator.mediaSession.setPositionState && dur && isFinite(dur)) {
    try { navigator.mediaSession.setPositionState({ duration: dur, position: Math.min(dur, audio.currentTime), playbackRate: 1 }); } catch {}
  }
});

if ("mediaSession" in navigator) {
  const handlers = {
    play: () => (cast.screen ? castCommand("play") : partyGuest() ? liveHeld() && partyToggleLocal() : resumePlayback()),
    pause: () => (cast.screen ? castCommand("pause") : partyGuest() ? !liveHeld() && partyToggleLocal() : audio.pause()),
    nexttrack: () => next(), previoustrack: () => prev(),
    seekto: (d) => { if (cast.screen) castCommand("seek", { position: d.seekTime }); else if (!partyGuest()) audio.currentTime = d.seekTime; },
    // Pas d'avance ni de recul de 10 s : l'iPhone les montrerait à la place de « précédent » et « suivant ».
    seekbackward: null, seekforward: null,
  };
  for (const [action, handler] of Object.entries(handlers)) {
    try { navigator.mediaSession.setActionHandler(action, handler); } catch {}
  }
}

document.addEventListener("keydown", (e) => {
  if (e.target.matches("input, textarea, select")) return;
  // Bouton atteint au clavier : Espace l'active, comme partout (au clic de souris, Espace reste lecture / pause).
  if (e.code === "Space" && e.target.matches("button:focus-visible, a:focus-visible, [role=button]:focus-visible, summary:focus-visible")) return;
  if (e.code === "Space") { e.preventDefault(); toggle(); }
  else if (e.key === "Escape" && $(".sheet-wrap")) return;
  else if (e.key === "Escape" && state.npOpen) { if (npCinema.immersive()) npCinema.toggle(false); else closeNowPlaying(); }
  else if (e.key === "ArrowRight" && (e.metaKey || e.ctrlKey)) next();
  else if (e.key === "ArrowLeft" && (e.metaKey || e.ctrlKey)) prev();
  else if (e.key === "ArrowRight" && audio.src) { if (!partyGuest()) audio.currentTime += 10; }
  else if (e.key === "ArrowLeft" && audio.src) { if (!partyGuest()) audio.currentTime -= 10; }
  else if (e.key.toLowerCase() === "l" && audio.src && !e.ctrlKey && !e.metaKey) openNowPlaying("lyrics", true);
  else if (e.key.toLowerCase() === "q" && audio.src && !station.state?.track && !e.ctrlKey && !e.metaKey) (drawerMode() ? toggleDrawer("queue") : openNowPlaying("queue", true));
  else if (e.key.toLowerCase() === "c" && audio.src && !e.ctrlKey && !e.metaKey) (drawerMode() ? toggleDrawer("credits") : openNowPlaying("credits", true));
  else if (e.key.toLowerCase() === "v" && state.npOpen && desktop && !e.ctrlKey && !e.metaKey) cycleNpStyle();
  else if (e.key.toLowerCase() === "b" && state.npOpen && desktop && !e.ctrlKey && !e.metaKey) cycleNpShader();
  else if (e.key.toLowerCase() === "f" && state.npOpen && !e.ctrlKey && !e.metaKey) toggleNpFullscreen();
  else if (e.key.toLowerCase() === "k" && state.npOpen && npClip.has(state.queue[state.index]) && !e.ctrlKey && !e.metaKey) npClip.toggle(isMobile());
  else if (e.key.toLowerCase() === "z" && state.npOpen && npClip.layout() && !e.ctrlKey && !e.metaKey && !e.altKey) npClip.cycleFit();
  else if (e.key.toLowerCase() === "t" && state.npOpen && npSubs.layout() && npSubs.usable() && !e.ctrlKey && !e.metaKey && !e.altKey) npSubs.toggle();
  else if (e.key.toLowerCase() === "i" && state.npOpen && npClip.layout() && !e.ctrlKey && !e.metaKey && !e.altKey) npClip.togglePip();
  else if (e.key.toLowerCase() === "h" && state.npOpen && !e.ctrlKey && !e.metaKey && !e.altKey) npCinema.toggle();
  else if (e.key.toLowerCase() === "m" && audio.src && !e.ctrlKey && !e.metaKey && !e.altKey) toggleMute();
  else if (e.key.toLowerCase() === "n" && audio.src && !e.ctrlKey && !e.metaKey && !e.altKey) next();
  else if (e.key.toLowerCase() === "p" && audio.src && !e.ctrlKey && !e.metaKey && !e.altKey) prev();
  else if ((e.key === "ArrowUp" || e.key === "ArrowDown") && state.npOpen && !e.ctrlKey && !e.metaKey && !e.altKey) { e.preventDefault(); nudgeVolume(e.key === "ArrowUp" ? 1 : -1, e.shiftKey); }
  else if (e.key === "/") { e.preventDefault(); location.hash = "#/search"; setTimeout(() => $("#q")?.focus(), 150); }
  else if (e.key === "?") keyboardHelpSheet();
});

/** Aide « ? » : les raccourcis clavier, par famille (deux colonnes quand la fenêtre est large). */
function keyboardHelpSheet() {
  if ($(".sheet-wrap")) return;
  const columns = [
    [["Lecture", [
      ["Espace", "Lecture / pause"], ["→ / ←", "Avancer / reculer de 10 s"], ["N / P", "Titre suivant / précédent"], ["Ctrl + → / ←", "Titre suivant / précédent"],
      ["↑ / ↓", "Volume, lecteur ouvert (Maj : par 10)"], ["M", "Muet"],
    ]], ["Partout", [["/", "Rechercher"], ["?", "Cette aide"]]]],
    [["Lecteur plein écran", [
      ["L", "Paroles"], ["C", "Crédits"], ["Q", "À suivre"], ["K", "Clip du titre (s'il en a un)"], ["Z", "Format de l'image du clip"], ["I", "Image dans l'image (clip)"], ["T", "Sous-titres sur le clip"], ["H", "Mode immersif : tout se cache"],
      ["F", "Plein écran"], ["V", "Style immersif (app Windows)"], ["B", "Fond animé (app Windows)"], ["Échap", "Quitter l'immersion, puis fermer"],
    ]]],
  ];
  const group = ([name, rows]) => `<h3 class="sc-group">${esc(name)}</h3>${rows.map(([k, d]) => `<div class="sc"><kbd>${esc(k)}</kbd><span>${esc(d)}</span></div>`).join("")}`;
  openSheet(`<h2 class="sheet-title">Raccourcis clavier</h2><div class="shortcuts">${columns.map((col) => `<div class="sc-col">${col.map(group).join("")}</div>`).join("")}</div>`, { cls: "sc-sheet" });
}

// ── Sona pour Windows ─────────────────────────────────────────────────────
// La même page dans l'app d'ordinateur (dossier desktop/) : barre de titre
// et fond en verre (desktop.css), état de lecture envoyé à l'app (zone de
// notification, aperçu de la barre des tâches, mini-lecteur, télécommande
// du téléphone) et commandes reçues en retour. Rien de tout ça sur le web.

/** Poignée pour déplacer la fenêtre : un élément vide, à côté des boutons et
    jamais autour. Sous Windows, une zone « drag » avale les clics de tout ce
    qu'elle contient, même marqué « no-drag ». */
function grip() {
  return desktop ? `<div class="grip" aria-hidden="true"></div>` : "";
}

const desk = { clients: [], mini: false, name: "", last: "", pos: 0, at: 0, timer: null, cover: null, slot: 0 };

function desktopInit() {
  if (!desktop) return;
  // Fond vivant (la pochette en cours, floue) et boutons de fenêtre : hors de
  // #root, pour rester en place de l'écran de connexion à l'app.
  const ambient = document.createElement("div");
  ambient.className = "ambient";
  ambient.setAttribute("aria-hidden", "true");
  ambient.innerHTML = `<img alt=""><img alt=""><i class="blob b1"></i><i class="blob b2"></i><i class="blob b3"></i>`;
  const controls = document.createElement("div");
  controls.className = "wctl";
  controls.innerHTML = `<button data-w="minimize" title="Réduire"><svg viewBox="0 0 10 10"><path d="M1 5.5h8"/></svg></button>
    <button data-w="maximize" title="Agrandir"><svg viewBox="0 0 10 10"><rect x="1.5" y="1.5" width="7" height="7" rx="1"/></svg></button>
    <button data-w="close" class="close" title="Fermer"><svg viewBox="0 0 10 10"><path d="M1.5 1.5l7 7M8.5 1.5l-7 7"/></svg></button>`;
  const strip = document.createElement("div");
  strip.className = "drag-top";
  document.body.prepend(ambient);
  document.body.append(strip, controls);
  controls.onclick = (e) => {
    const action = e.target.closest("[data-w]")?.dataset.w;
    if (action) desktop.window[action]();
  };
  desktop.onMic?.(micChanged);
  // Page « J'écoute » du compte : bouton « Écouter avec moi » du statut Discord.
  setTimeout(() => api("/me/public-link").then(({ token }) => { desk.publicUrl = token ? publicUrl(token) : null; desktopReport(true); }).catch(() => {}), 4000);
  desktop.onWindow(({ maximized, focused }) => {
    document.documentElement.classList.toggle("maximized", maximized);
    document.documentElement.classList.toggle("blurred", !focused);
    $('[data-w="maximize"]', controls).innerHTML = maximized
      ? `<svg viewBox="0 0 10 10"><rect x="1.5" y="3" width="5.5" height="5.5" rx="1"/><path d="M3 3V2.4c0-.5.4-.9.9-.9h3.7c.5 0 .9.4.9.9v3.7c0 .5-.4.9-.9.9H7"/></svg>`
      : `<svg viewBox="0 0 10 10"><rect x="1.5" y="1.5" width="7" height="7" rx="1"/></svg>`;
    $('[data-w="maximize"]', controls).title = maximized ? "Restaurer" : "Agrandir";
  });
  desktop.onCommand(async (c) => {
    try { desktop.reply(c.id, await desktopCommand(c)); } catch (e) { desktop.reply(c.id, null, e.message || "Erreur"); }
  });
  desktop.onAuthDone(({ authorized }) => retryPendingLogin(!authorized));
  desktop.onRemoteClients?.(() => { if ($("#desk-settings")) renderDesktopSettings(); });
  watchHeadphones();
  desktop.onMini((on) => { desk.mini = on; if (account) renderTopbar(); if ($("#desk-settings")) renderDesktopSettings(); });
  desktop.settings().then((s) => { desk.mini = s.mini; desk.name = s.deviceNameShown; }).catch(() => {});
  for (const ev of ["play", "pause", "seeked", "volumechange", "loadedmetadata"]) audio.addEventListener(ev, () => desktopReport());
  // Filet de sécurité : file modifiée, paroles chargées, lecture sur un autre appareil…
  setInterval(() => desktopReport(), 1000);
}

/** Ce que joue Sona (ici, ou l'appareil Relais piloté depuis le PC). */
function desktopSnapshot() {
  const remote = remoteDevice();
  const rnow = deviceNow(remote);
  const t = remote ? rnow.track : state.queue[state.index];
  // Les autres appareils Relais : le Stream Deck peut les piloter.
  const devices = otherDevices().map((d) => {
    const n = deviceNow(d);
    return { id: d.id, name: d.name, kind: d.kind, playing: !n.paused, track: n.track ? cleanTrack(n.track) : null,
      position: Math.round(n.position), volume: d.volume ?? null, shuffle: d.shuffle ?? null, repeat: d.repeat ?? null, liked: d.liked ?? null };
  });
  if (!t) return { track: null, volume: vol.level, shuffle: state.shuffle, repeat: state.repeat, devices };
  const ly = !remote && sameTrack(t, state.queue[state.index]) ? state.lyrics : null;
  return {
    track: cleanTrack(t),
    paused: remote ? rnow.paused : audio.paused,
    position: remote ? rnow.position : audio.currentTime || 0,
    duration: remote ? t.duration_seconds || 0 : (audio.duration && isFinite(audio.duration) ? audio.duration : t.duration_seconds || 0),
    volume: remote ? remote.volume ?? 1 : vol.level,
    shuffle: state.shuffle, repeat: state.repeat,
    liked: state.liked.has(trackKey(t)),
    remoteDevice: remote ? remote.name : null,
    devices,
    index: remote ? -1 : state.index,
    queueName: remote ? "" : state.station ? `${state.station.name} · radio` : state.name || "",
    // Boutons du statut Discord : « Écouter avec moi » (page J'écoute) et le titre.
    links: { listen: desk.publicUrl || null, track: trackLink(t) },
    queue: desktopQueue(remote),
    // Paroles pour la surimpression et la télécommande : mots horodatés
    // ([début, fin, texte]) et décalage réglé pour ce titre.
    lyrics: ly ? {
      synced: ly.synced, instrumental: ly.instrumental, offset: lyricsOffset(t),
      lines: ly.lines,
    } : null,
  };
}

// La file peut être modifiée en place. Vérifier les champs envoyés avant de refaire les 55 fiches.
function desktopQueue(remote) {
  const start = Math.max(0, state.index - 15);
  const end = remote ? start : Math.min(state.queue.length, state.index + 40);
  const prev = desk.queue;
  if (prev?.length === end - start && prev.every((p, k) => {
    const q = state.queue[start + k];
    return p.i === start + k && p.title === q.title && p.artist === q.artist && p.cover_url === (q.cover_url || null);
  })) return prev;
  return state.queue.slice(start, end).map((q, k) => ({ i: start + k, title: q.title, artist: q.artist, cover_url: q.cover_url || null }));
}

/** Envoie l'état à l'app s'il a changé (ou si la position a sauté). */
function desktopReport(force) {
  if (!desktop || !account) return;
  clearTimeout(desk.timer);
  desk.timer = setTimeout(() => {
    const snap = desktopSnapshot();
    const { position = 0, lyrics, queue, ...rest } = snap;
    const sig = JSON.stringify([rest, lyrics?.offset, lyrics?.synced, lyrics?.instrumental]);
    const expected = desk.pos + (!snap.track || snap.paused ? 0 : (Date.now() - desk.at) / 1000);
    updateAmbient(snap.track);
    if (!force && sig === desk.last && queue === desk.queue && lyrics?.lines === desk.lines && Math.abs(position - expected) < 1.5) return;
    // Transmettre les mots uniquement lors d'un envoi réel, et ne les convertir qu'une fois par chanson.
    if (lyrics && desk.lines !== lyrics.lines) {
      desk.words = lyrics.lines.map((l) => ({
        time: l.time ?? null, text: l.text || "",
        words: l.timed?.length ? l.timed.map((w) => [Math.round(w.start * 100) / 100, Math.round(w.end * 100) / 100, w.text]) : undefined,
      }));
    }
    Object.assign(desk, { last: sig, queue, lines: lyrics?.lines, pos: position, at: Date.now() });
    if (lyrics) lyrics.lines = desk.words; else desk.words = null;
    desktop.report(snap);
  }, force ? 0 : 60);
}

/** Fond de la fenêtre : la pochette en cours, floue, en fondu. */
function updateAmbient(t) {
  const url = t?.cover_url ? big(t.cover_url, 300) : "";
  if (url === desk.cover) return;
  desk.cover = url;
  const imgs = $$(".ambient img");
  if (imgs.length < 2) return;
  document.documentElement.classList.toggle("has-art", !!url);
  if (!url) { imgs.forEach((i) => i.classList.remove("on")); return; }
  const next = imgs[desk.slot = 1 - desk.slot];
  const prev = imgs[1 - desk.slot];
  next.onload = () => { if (desk.cover === url) { next.classList.add("on"); prev.classList.remove("on"); } };
  next.src = url;
}

/** Commande de la télécommande, du mini-lecteur ou de la barre des tâches. */
/** Commande pour un autre appareil Relais (touche Stream Deck réglée sur l'iPhone…). */
async function deviceCommand(c) {
  const d = state.connect.devices.find((x) => x.id === c.target && !x.is_me);
  if (!d) throw new Error("Cet appareil n'est pas allumé.");
  const action = c.action === "toggle" ? (deviceNow(d).paused ? "play" : "pause") : c.action;
  if (!["play", "pause", "next", "previous", "seek", "volume", "shuffle", "repeat", "like"].includes(action)) throw new Error("Action inconnue");
  const extra = {};
  if (Number.isFinite(c.position)) extra.position = c.position;
  if (Number.isFinite(c.volume)) extra.volume = Math.max(0, Math.min(1, c.volume));
  await api("/connect/command", { method: "POST", body: JSON.stringify({ device_id: deviceId, target: d.id, action, ...extra }) });
  setTimeout(() => startConnect.now?.(), 500);
  return true;
}

async function desktopCommand(c) {
  if (c.target) return deviceCommand(c);
  const remote = remoteDevice();
  const t = remote ? deviceNow(remote).track : state.queue[state.index];
  const paused = remote ? deviceNow(remote).paused : audio.paused;
  const track = c.track && c.track.source && c.track.source_id ? cleanTrack(c.track) : null;
  let result = true;
  switch (c.action) {
    case "toggle": toggle(); break;
    case "play": if (paused) toggle(); break;
    case "pause": if (!paused) toggle(); break;
    case "next": await next(); break;
    case "previous": prev(); break;
    case "seek":
      if (!Number.isFinite(c.position)) break;
      if (remote) sendCommand(remote.id, "seek", { position: c.position });
      else if (audio.src) audio.currentTime = c.position;
      break;
    case "volume": {
      if (!Number.isFinite(c.volume)) break;
      const v = Math.max(0, Math.min(1, c.volume));
      if (remote) { sendCommand(remote.id, "volume", { volume: v }); renderTopbar(); }
      else setVolume(v);
      break;
    }
    case "like": if (t) await toggleLike(t); break;
    case "volumePreset": {
      const preset = c.preset && c.preset !== "next" ? vol.presets.find((p) => p.id === c.preset) : nextPreset();
      if (!preset) throw new Error("Préréglage inconnu");
      if (c.preset && c.preset !== "next") applyPreset(preset.id);
      result = { preset: preset.id, label: preset.label, level: preset.level };
      break;
    }
    case "shuffle":
    case "repeat": toggleOption(c.action); break;
    case "playIndex": if (!remote && state.queue[c.index]) playAt(c.index); break;
    case "removeIndex":
      if (!remote && c.index > state.index && c.index < state.queue.length) {
        state.queue.splice(c.index, 1);
        if (panelTab() === "queue") renderQueue();
      }
      break;
    case "search": {
      const q = String(c.query || "").trim();
      result = q ? ((await api(`/search?q=${encodeURIComponent(q)}&limit=25`)).tracks || []).map(cleanTrack) : [];
      break;
    }
    case "playTrack": if (track) playList([track], 0, ""); break;
    case "playNext": if (track) playNext(track); break;
    case "addToQueue": if (track) addToQueue(track); break;
    // Touches Stream Deck.
    case "playlists":
      result = ((await api("/me/playlists").catch(() => state.playlists)) || [])
        .filter((p) => (c.all || p.can_edit !== false) && p.import_status !== "importing")
        .map((p) => ({ id: String(p.id), name: p.name, cover: p.cover_url || (p.covers || [])[0] || null }));
      break;
    case "playPlaylist": {
      if (!c.playlist) throw new Error("Choisis la playlist (réglage de la touche)");
      const p = await api(`/me/playlists/${encodeURIComponent(c.playlist)}`);
      const tracks = (p.entries || []).map((e) => e.track || e).filter((x) => x?.source && x?.source_id);
      if (!tracks.length) throw new Error("Playlist vide");
      if (remote) await playOnDevice(remote, tracks, 0, p.name);
      else playList(tracks, 0, p.name);
      result = { name: p.name, count: tracks.length };
      break;
    }
    case "shareTrack":
      if (!t) throw new Error("Rien en lecture");
      result = { text: shareText(t) };
      toast("Lien du titre copié : colle-le où tu veux");
      break;
    case "addToPlaylist": {
      if (!t) throw new Error("Rien en lecture");
      if (!c.playlist) throw new Error("Choisis la playlist (réglage de la touche)");
      await api(`/me/playlists/${encodeURIComponent(c.playlist)}/tracks`, { method: "POST", body: JSON.stringify({ tracks: [cleanTrack(t)] }) });
      toast(`« ${t.title} » ajouté à la playlist`);
      break;
    }
    default: throw new Error("Action inconnue");
  }
  desktopReport(true);
  return result;
}

async function renderDesktopSettings() {
  const box = $("#desk-settings");
  if (!box) return;
  const s = await desktop.settings().catch(() => null);
  if (!s || !$("#desk-settings")) return;
  desk.name = s.deviceNameShown;
  const win = desktop.platform === "win32";
  box.innerHTML = [
    setGroup("Fenêtre et démarrage", `${toggleRow("desk-launchAtLogin", "Lancer avec Windows", "Sona démarre discrètement, prêt à recevoir la musique de l'iPhone.", s.launchAtLogin)}
      ${toggleRow("desk-closeToTray", "Continuer en arrière-plan", "Fermer la fenêtre ne coupe pas la musique : Sona reste près de l'horloge.", s.closeToTray)}
      ${toggleRow("desk-mini", "Mini-lecteur", "Une petite fenêtre toujours au premier plan.", s.mini)}
      ${win ? toggleRow("desk-taskbarProgress", "Progression dans la barre des tâches", "L'icône se remplit au fil du titre.", s.taskbarProgress) : ""}
      ${win ? toggleRow("desk-coverWallpaper", "Fond d'écran pochette", "Le fond d'écran devient la pochette en cours, floue, puis redevient le tien.", s.coverWallpaper) : ""}`),
    setGroup("Automatismes", `${toggleRow("desk-pauseOnHeadphones", "Pause quand le casque est débranché", "", s.pauseOnHeadphones)}
      ${toggleRow("desk-pauseOnLock", "Pause quand le PC se verrouille", "Aussi en veille. La musique repart ensuite.", s.pauseOnLock)}
      ${win ? toggleRow("desk-micWatch", "Mode vocal", "Pendant un appel, la musique passe sur ton préréglage « En vocal ».", s.micWatch !== false) : ""}
      ${win ? toggleRow("desk-gameMode", "Mode jeu", "Jeu en plein écran : plus de notifications.", s.gameMode) : ""}`),
    setGroup("Commandes", `${linkRow("data-desk-volume", icons.speaker, "Volume et préréglages", `${volLabel(vol.level)} · ${vol.presets.map((p) => p.label).join(", ")}`)}
      ${linkRow("data-desk-shortcuts", icons.bolt, "Raccourcis clavier", shortcutsSummary(s))}
      ${toggleRow("desk-remoteEnabled", "Plugin Stream Deck", "Les boutons du Stream Deck pilotent la lecture.", s.remoteEnabled)}`),
    setGroup("Partage", `${toggleRow("desk-discordEnabled", "Statut Discord", "Le titre en cours sur ton profil, même s'il joue sur l'iPhone.", s.discordEnabled)}
      ${s.discordEnabled ? linkRow("data-desk-discord", icons.globe, "Connexion à Discord", discordStatusText(s)) : ""}
      ${linkRow("data-desk-name", icons.laptop, "Nom de ce PC", `« ${s.deviceNameShown} », tel que l'iPhone le voit`)}`),
    setGroup("Avancé", linkRow("data-desk-server", icons.globe, "Serveur Sona", s.serverUrl || SERVER || "Par défaut")),
  ].join("");
  for (const key of ["mini", "closeToTray", "launchAtLogin", "remoteEnabled", "discordEnabled", "pauseOnLock", "pauseOnHeadphones", "gameMode", "micWatch", "coverWallpaper", "taskbarProgress"]) {
    const input = $(`[data-setting="desk-${key}"]`, box);
    if (!input) continue;
    input.onchange = () => {
      haptic();
      desktop.set(key, input.checked)
        .then(() => key === "discordEnabled" && setTimeout(renderDesktopSettings, 1500))
        .catch((e) => { input.checked = !input.checked; toast(e.message); });
    };
  }
  $("[data-desk-volume]", box)?.addEventListener("click", volumeSheet);
  $("[data-desk-discord]", box)?.addEventListener("click", async () => {
    const id = await askText({ title: "Application Discord", value: s.discordClientId, placeholder: "Application de Sona", confirm: "Enregistrer",
      hint: "Rien à faire : Sona utilise sa propre application Discord. Laisse vide, sauf pour afficher le statut avec ta propre application (son Application ID, sur discord.com/developers). Discord doit être ouvert sur ce PC, avec « Partager mon activité » activé." });
    if (id == null) return;
    await desktop.set("discordClientId", id).catch((e) => toast(deskErr(e)));
    setTimeout(renderDesktopSettings, 900);
  });
  $("[data-desk-shortcuts]", box).onclick = () => shortcutsSheet();
  $("[data-desk-name]", box).onclick = async () => {
    const name = await askText({ title: "Nom dans Relais", value: s.deviceName || s.deviceNameShown, placeholder: "PC du salon", confirm: "Enregistrer", hint: "C'est le nom que tu verras sur l'iPhone pour envoyer la musique sur ce PC." });
    if (name == null) return;
    await desktop.set("deviceName", name);
    desk.name = (await desktop.settings()).deviceNameShown;
    startConnect.now?.();
    renderDesktopSettings();
  };
  $("[data-desk-server]", box).onclick = async () => {
    const url = await askText({ title: "Serveur Sona", value: s.serverUrl || SERVER, placeholder: "https://…", confirm: "Enregistrer", hint: "Laisse l'adresse par défaut sauf si ton serveur Sona a changé d'adresse. Sona redémarre." });
    if (url == null) return;
    try { await desktop.set("serverUrl", url === SERVER ? "" : url); } catch (e) { toast(e.message); }
  };
}

function discordStatusText(s) {
  if (s.discord?.connected) return s.discordClientId ? "Connecté (ta propre application)" : "Connecté à Discord";
  return s.discord?.error || "Connexion à Discord…";
}

// ── Raccourcis clavier globaux (app Windows) ─────────────────────────────

const KEY_NAMES = { ArrowRight: "Right", ArrowLeft: "Left", ArrowUp: "Up", ArrowDown: "Down", " ": "Space", "+": "Plus" };

/** Combinaison appuyée → raccourci au format d'Electron (avec Ctrl, Alt ou Maj). */
function acceleratorFrom(e) {
  if (["Control", "Shift", "Alt", "Meta", "AltGraph"].includes(e.key)) return null;
  const code = /^Key([A-Z])$/.exec(e.code)?.[1] || /^Digit(\d)$/.exec(e.code)?.[1];
  const key = code || KEY_NAMES[e.key] || (e.key.length === 1 ? e.key.toUpperCase() : e.key);
  if (!/^(F\d{1,2}|[A-Z0-9]|Right|Left|Up|Down|Space|Plus|Home|End|PageUp|PageDown|Insert|Delete|[,./;'`=\-])$/.test(key)) return null;
  const mods = [e.ctrlKey && "CommandOrControl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"].filter(Boolean);
  return mods.length ? [...mods, key].join("+") : null;
}

const prettyAccel = (a) => a.replace("CommandOrControl", "Ctrl").replace("Super", "Win").replace("Shift", "Maj")
  .replace(/\+Right$/, "+→").replace(/\+Left$/, "+←").replace(/\+Up$/, "+↑").replace(/\+Down$/, "+↓").replace(/\+Space$/, "+Espace");

function shortcutsSummary(s) {
  const n = Object.keys(s.shortcuts || {}).length;
  if (s.shortcutsRefused?.length) return `${plural(s.shortcutsRefused.length, "raccourci déjà pris", "raccourcis déjà pris")} par une autre app`;
  return n ? plural(n, "raccourci actif", "raccourcis actifs") : "Contrôler Sona depuis n'importe quelle app";
}

async function shortcutsSheet() {
  const s = await desktop.settings();
  const map = { ...(s.shortcuts || {}) };
  let refused = s.shortcutsRefused || [];
  let capture = null;
  const onKey = (e) => {
    if (!capture) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") { capture = null; return paint(); }
    const accelerator = acceleratorFrom(e);
    if (!accelerator) return;
    for (const [id, acc] of Object.entries(map)) if (acc === accelerator) delete map[id];
    map[capture] = accelerator;
    capture = null;
    save();
  };
  document.addEventListener("keydown", onKey, true);
  const wrap = openSheet(`<h2 class="sheet-title">Raccourcis clavier</h2>
    <p class="muted">Ils marchent même quand Sona est en arrière-plan. Touche un bouton, puis appuie sur la combinaison (avec Ctrl, Alt ou Maj). Les touches multimédia du clavier marchent déjà sans rien régler.</p>
    <div class="set-group" id="sc-list"></div>`, { onClose: () => { document.removeEventListener("keydown", onKey, true); renderDesktopSettings(); } });
  const list = $("#sc-list", wrap);
  function paint() {
    list.innerHTML = Object.entries(s.shortcutActions || {}).map(([id, label]) => `<div class="set-row sc-row">
      <span class="set-text"><b>${esc(label)}</b>${refused.includes(id) ? `<small class="sc-bad">Déjà pris par une autre app : choisis-en un autre</small>` : ""}</span>
      <button class="btn ghost small ${capture === id ? "capturing" : ""}" data-sc="${id}">${capture === id ? "Appuie sur la combinaison…" : map[id] ? esc(prettyAccel(map[id])) : "Définir"}</button>
      ${map[id] ? `<button class="dev-more" data-sc-clear="${id}" aria-label="Retirer">${icons.close}</button>` : ""}</div>`).join("");
  }
  async function save() {
    try { refused = (await desktop.set("shortcuts", map)) || []; } catch (e) { toast(deskErr(e)); }
    paint();
  }
  list.onclick = (e) => {
    const clear = e.target.closest("[data-sc-clear]")?.dataset.scClear;
    if (clear) { delete map[clear]; capture = null; return save(); }
    const id = e.target.closest("[data-sc]")?.dataset.sc;
    if (id) { capture = capture === id ? null : id; paint(); }
  };
  paint();
}

// ── Sona sur l'iPhone (app Windows) ──────────────────────────────────────
// Comme CordLauncher : Sona s'installe sur l'iPhone depuis le PC, signée
// avec le compte Apple de l'utilisateur, par câble ou en Wi-Fi, puis elle est
// renouvelée avant d'expirer et mise à jour toute seule (mode automatique).
// Le travail est fait par l'app (desktop/src/iphone.js + sona-iphone).

const iph = { state: null, target: null, twoFactorSheet: null, cleanup: null };
const deskErr = (e) => String(e?.message || e || "Erreur").replace(/^Error invoking remote method '[^']+': (Error: )?/, "");
const PHASES = {
  account: "Connexion au compte Apple", downloading: "Téléchargement de Sona", preparing: "Préparation (compte, appareil)",
  signing: "Signature avec ton compte Apple", installing: "Envoi sur l'iPhone", done: "Terminé",
};

function iphoneInit() {
  if (!desktop?.onIphone) return;
  desktop.onIphone((model) => { iph.state = model; iphoneChanged(); });
  desktop.iphoneState().then((model) => { iph.state = model; iphoneChanged(); }).catch(() => {});
  desktop.onOpen((hash) => { if (account) location.hash = hash; });
  desktop.onUpdates((model) => { renderUpdates(model); updatePill(model); SonaUpdate.sync(model); });
  desktop.updates?.("state").then((model) => { updatePill(model); SonaUpdate.sync(model); }).catch(() => {});
}

/** Rafraîchit ce qui dépend de l'état iPhone : pastille, page ouverte, fenêtre de code. */
function iphoneChanged() {
  const m = iph.state;
  if (!m) return;
  const badge = $("#iph-badge");
  if (badge) {
    const n = (m.apps || []).filter((a) => iphoneUpdate(a) || iphoneHealth(a) !== "ok").length;
    badge.textContent = n ? String(n) : "";
  }
  if (location.hash.startsWith("#/iphone") && $("#iphone-root")) $("#iphone-root").innerHTML = iphoneBody();
  if ($("#desk-updates")) renderUpdates();
  iphoneTwoFactor();
}

const iphoneUpdate = (a) => {
  const latest = iph.state?.latest;
  if (!latest || !a.version) return null;
  const pa = latest.version.split(".").map(Number), pb = a.version.split(".").map(Number);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) if ((pa[i] || 0) !== (pb[i] || 0)) return (pa[i] || 0) > (pb[i] || 0) ? latest : null;
  return null;
};
const iphoneDays = (a) => (a.expiresAt == null ? null : (a.expiresAt - Date.now()) / 86_400_000);
function iphoneHealth(a) {
  const d = iphoneDays(a);
  if (d == null) return "ok";
  return d <= 0 ? "expired" : d <= 1 ? "urgent" : d <= 2 ? "soon" : "ok";
}
function leftLabel(a) {
  const d = iphoneDays(a);
  if (d == null) return "";
  if (d <= 0) return "Expirée";
  if (d < 1) return `${Math.max(1, Math.round(d * 24))} h`;
  return `${Math.floor(d)} j`;
}

async function viewIphone() {
  if (!iph.state) iph.state = await desktop.iphoneState().catch(() => null);
  setTimeout(() => {
    desktop.iphone("refresh").catch(() => {});
    if (!iph.state?.latest) desktop.iphone("check").catch(() => {});
    bindIphone();
  });
  return settingsShell("iphone", `<h2 class="page-title">Sona sur l'iPhone</h2>
    <p class="page-sub">Installée depuis ce PC avec ton compte Apple, puis renouvelée toute seule, par câble ou en Wi-Fi.</p>
    <div id="iphone-root">${iphoneBody()}</div>`);
}

// ── CD audio (app Windows) ───────────────────────────────────────────────
// L'app lit le disque (secteurs bruts) et sert chaque piste à la page (`url`) ; MusicBrainz donne les titres quand il
// connaît le disque. web/cd.js retrouve l'album dans le catalogue (pochette, invités) et le garde sur cet appareil.

const cdKept = (d) => { try { return JSON.parse(store.get(`sona.cd.${d.id}`)); } catch { return null; } };
const cdSearching = new Set(); // disques dont l'album se cherche en ce moment
const cdMissed = new Set(); // disques sans album trouvé, pour cette session
const cdAsking = new Set(); // disques dont l'utilisateur veut donner l'album lui-même
/** Pochette d'un disque sans image : un CD, tracé en vecteur. */
const CD_ART = `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200"><rect width="200" height="200" fill="#1c1c1e"/><circle cx="100" cy="100" r="86" fill="#2a2a2d"/><circle cx="100" cy="100" r="60" fill="none" stroke="#3a3a3e" stroke-width="1.5"/><circle cx="100" cy="100" r="42" fill="none" stroke="#3a3a3e" stroke-width="1.5"/><circle cx="100" cy="100" r="26" fill="#1c1c1e"/><circle cx="100" cy="100" r="9" fill="#0b0b0c"/></svg>`)}`;

/** Le disque tel que la page le montre : l'album retenu (nom, pochette, invités) par-dessus ce que le lecteur a lu. */
function cdInfo(d) {
  const kept = d.id ? cdKept(d) : null;
  if (!kept) return d;
  return { ...d, album: kept.album, artist: kept.artist, year: kept.year, covers: [kept.cover, ...(d.covers || [])].filter(Boolean), kept, tracks: SonaCd.merge(d.tracks, kept) };
}

function cdTracks(d) {
  const cover = (d.covers || [])[0] || "";
  return (d.tracks || []).map((t) => ({
    source: "cd", source_id: `${d.id || d.drive}:${t.number}`, title: t.title, artist: t.artist || d.artist || "", album: d.album || "CD audio",
    cover_url: cover, duration_seconds: t.seconds, track_number: t.number, local_url: t.url,
    // Invités et fiche de l'artiste : repris du catalogue, comme sur la page d'un album.
    ...(t.artists?.length ? { artists: t.artists } : {}),
    ...(t.artist_source_id ? { artist_source_id: t.artist_source_id, artist_source: d.kept?.source || "deezer" } : {}),
  }));
}

/** Les artistes que l'utilisateur écoute le plus : le disque qu'il insère est très probablement de l'un d'eux. */
const cdListening = () => api(`/stats?period=all&offset=0&tz=${encodeURIComponent(tz())}`).then((r) => r.top_artists || []);

const cdKeep = (d, hit) => store.set(`sona.cd.${d.id}`, JSON.stringify(hit));

/** Cherche l'album en arrière-plan (une seule fois par disque et par session), puis redessine la page. */
function cdAuto(d) {
  if (!d.id || cdSearching.has(d.id) || cdMissed.has(d.id) || cdKept(d)) return;
  cdSearching.add(d.id);
  SonaCd.find(api, d, { name: d.known ? `${d.artist} ${d.album}` : "", listening: cdListening })
    .then((hit) => { if (hit) cdKeep(d, hit); else cdMissed.add(d.id); })
    .catch(() => cdMissed.add(d.id))
    .finally(() => { cdSearching.delete(d.id); if (location.hash.startsWith("#/cd")) route(); });
}

async function cdRefresh() {
  const d = await desktop.cd(false).catch(() => null);
  state.cd = d?.present ? d : null;
  Sidebar.renderCd();
  if (location.hash.startsWith("#/cd")) route();
}

/** La ligne sous le titre : où en est la reconnaissance de l'album, et quoi faire si elle a échoué. */
function cdNote(d) {
  if (cdSearching.has(d.id)) return `<p class="cd-note"><span class="spinner"></span>Je cherche l'album dans tes artistes…</p>`;
  if (d.kept) return `<p class="cd-note">Album reconnu <button class="cd-link" id="cd-forget">Pas le bon album ?</button></p>`;
  if (d.known && !cdAsking.has(d.id)) return `<p class="cd-note">Reconnu par MusicBrainz <button class="cd-link" id="cd-forget">Pas le bon album ?</button></p>`;
  return `<form class="cd-find" id="cd-find"><label for="cd-q">${d.known ? "Quel est cet album ?" : "Je n'ai pas reconnu ce disque. Quel est-il ?"}</label>
    <div class="cd-find-row"><input id="cd-q" type="search" placeholder="Artiste et album" autocomplete="off"><button class="btn" type="submit">Chercher</button></div></form>`;
}

async function viewCd() {
  const read = await desktop.cd(true).catch(() => null);
  const d = read?.present ? cdInfo(read) : read;
  state.cd = d?.present ? d : null;
  Sidebar.renderCd();
  if (!state.cd) return page(`<h1 class="page-title">CD</h1>${empty(icons.disc, "Aucun CD dans le lecteur", "Insère un CD audio : il apparaît ici tout seul.")}`);
  if (!d.kept && !cdAsking.has(d.id)) cdAuto(d);
  const tracks = cdTracks(d);
  const total = tracks.reduce((n, t) => n + (t.duration_seconds || 0), 0);
  const name = d.album || "CD audio";
  const list = register(tracks, name);
  setTimeout(() => {
    $("#cd-find")?.addEventListener("submit", async (e) => {
      e.preventDefault();
      const q = $("#cd-q").value.trim();
      if (!q) return;
      const button = $("#cd-find button");
      button.disabled = true;
      try {
        const hit = await SonaCd.byName(api, d.tracks, q);
        if (hit) { cdKeep(d, hit); cdAsking.delete(d.id); return route(); }
        toast("Aucun album de ce nom n'a les mêmes pistes que ce disque.");
      } catch (err) { toast(err.message); }
      button.disabled = false;
    });
    $("#cd-forget")?.addEventListener("click", () => { store.set(`sona.cd.${d.id}`, null); cdAsking.add(d.id); cdMissed.add(d.id); route(); });
    $("#cd-eject")?.addEventListener("click", () => desktop.cdEject(d.drive).catch((e) => toast(String(e))));
  });
  const artistId = d.kept?.artist_source_id;
  return page(hero({
    cover: d.covers?.[0] || CD_ART, kind: "CD audio", title: name, by: d.artist || "",
    byHref: artistId ? `#/artist/${d.kept.source}/${artistId}` : "",
    info: [d.year?.slice(0, 4), plural(tracks.length, "piste"), minutesLabel(Math.round(total / 60))].filter(Boolean).join(" · "), list,
    extra: `<button class="btn ghost" id="cd-eject">Éjecter</button>`,
  }) + cdNote(d) + trackTable(tracks, name, { showAlbum: false }));
}

function iphoneTargetDevice(m) {
  const reachable = (m.devices || []).filter((d) => d.connection !== "offline");
  if (iph.target && (m.devices || []).some((d) => d.udid === iph.target)) return (m.devices || []).find((d) => d.udid === iph.target);
  const withApp = reachable.find((d) => (m.apps || []).some((a) => a.udid === d.udid));
  return withApp || reachable.find((d) => d.trusted) || reachable[0] || (m.devices || [])[0] || null;
}

function iphoneBody() {
  const m = iph.state;
  if (!m) return `<div class="loading-row"><span class="spinner"></span></div>`;
  if (!m.available) {
    return setGroup("", `<div class="set-row"><span class="set-text"><b>Module iPhone absent</b><small>Cette version de Sona a été fabriquée sans lui. Installe la dernière version de Sona pour Windows.</small></span></div>`);
  }
  const device = iphoneTargetDevice(m);
  const installed = device ? (m.apps || []).find((a) => a.udid === device.udid) : (m.apps || [])[0];
  const profile = (m.status?.profiles || []).find((p) => p.active);
  const ready = !!profile && (profile.connected || profile.remembered);
  const reachable = device && device.trusted && device.connection !== "offline";
  const upd = installed && iphoneUpdate(installed);
  const health = installed ? iphoneHealth(installed) : "ok";
  const busy = m.busy;
  const progress = m.progress;
  const pct = progress && progress.progress >= 0 ? Math.round(progress.progress * 100) : null;

  const disabled = busy || !reachable || !ready ? "disabled" : "";
  const action = !installed ? `<button class="btn" data-iph="install" ${disabled}>${icons.download} Installer Sona${m.latest ? ` ${esc(m.latest.version)}` : ""}</button>`
    : upd ? `<button class="btn" data-iph="update" ${disabled}>${icons.download} Mettre à jour vers ${esc(upd.version)}</button>`
    : `<button class="btn ${health === "ok" ? "ghost" : ""}" data-iph="renew" ${disabled || (!installed.ipa ? "disabled" : "")}>${icons.repeat} Renouveler</button>`;
  const why = busy ? "" : !ready ? "Connecte d'abord ton compte Apple, juste en dessous."
    : !device ? "Branche ton iPhone à ce PC avec un câble."
    : device.connection === "offline" ? `${esc(device.name || "L'iPhone")} n'est ni branché ni sur le même Wi-Fi que ce PC.`
    : !device.trusted ? "Déverrouille l'iPhone et touche « Se fier à cet ordinateur »." : "";

  const until = installed?.expiresAt ? new Date(installed.expiresAt).toLocaleDateString("fr-FR", { weekday: "long", day: "numeric", month: "long" }) : "";
  const status = !installed ? "Pas encore installée"
    : health === "expired" ? "Expirée : renouvelle-la pour l'ouvrir à nouveau"
    : until ? `${health === "ok" ? "Valable" : "À renouveler : valable"} jusqu'au ${until} (${leftLabel(installed)})` : "Suivie par Sona";

  const hero = `<div class="iph-status">
    <img src="icons/icon-192.png" alt="">
    <div class="iph-status-text">
      <b>Sona ${esc(installed?.version || m.latest?.version || "")}${device?.name ? ` · ${esc(device.name)}` : ""}</b>
      <p class="iph-state is-${installed ? health : "none"}">${status}</p>
      ${busy ? `<div class="iph-progress" role="status"><div class="iph-progress-head"><b>${esc(PHASES[progress?.phase] || busy)}</b><span>${pct != null ? `${pct} %` : ""}</span></div>
        <div class="iph-bar ${pct == null ? "indeterminate" : ""}"><i style="width:${pct ?? 30}%"></i></div></div>`
        : `<div class="iph-actions">${action}</div>${why ? `<p class="iph-why">${why}</p>` : ""}`}
      ${m.error && !busy ? `<p class="iph-error" role="alert">${esc(m.error)}</p>` : ""}
    </div></div>`;

  const devices = (m.devices || []).map((d) => {
    const conn = { usb: "Câble", wifi: "Wi-Fi", offline: "Hors de portée" }[d.connection] || d.connection;
    const app = (m.apps || []).find((a) => a.udid === d.udid);
    const on = device && d.udid === device.udid;
    return `<div class="set-row iph-device">
      <button class="iph-pick" data-iph-device="${esc(d.udid)}" aria-pressed="${on}"><span class="iph-radio" aria-hidden="true"></span><span class="set-text"><b>${esc(d.name || "iPhone")}</b>
        <small>${[d.iosVersion && `iOS ${esc(d.iosVersion)}`, esc(conn), !d.trusted && d.connection === "usb" && "touche « Se fier » sur l'iPhone", app?.version && `Sona ${esc(app.version)}`].filter(Boolean).join(" · ")}</small></span></button>
      ${d.connection === "usb" && d.trusted ? `<label class="switch-row iph-wifi" title="Renouveler et mettre à jour sans câble, sur le même Wi-Fi"><span>Wi-Fi</span><input type="checkbox" data-iph-wifi="${esc(d.udid)}" ${d.wifi ? "checked" : ""}><i></i></label>` : ""}
    </div>`;
  }).join("");

  const profiles = (m.status?.profiles || []).map((p) => `<div class="set-row">
      <span class="set-text"><b>${esc(p.email)}</b><small>${[p.active && "Signe Sona", p.pausedFor && `En pause ${Math.ceil(p.pausedFor / 60)} min (Apple)`, p.connected ? "Connecté" : p.remembered ? "Mot de passe mémorisé" : "À reconnecter"].filter(Boolean).join(" · ")}</small></span>
      ${p.active ? "" : `<button class="btn ghost small" data-iph-switch="${esc(p.email)}">Utiliser</button>`}
      ${!p.connected && !p.remembered ? `<button class="btn ghost small" data-iph-login="${esc(p.email)}">Se connecter</button>` : ""}
      <button class="btn ghost small" data-iph-forget="${esc(p.email)}">Oublier</button>
    </div>`).join("");

  const row = (act, title, sub, icon = icons.right) => `<button class="set-row" data-iph="${act}"><span class="set-text"><b>${title}</b><small>${sub}</small></span>${icon}</button>`;
  const phone = setGroup("Ton iPhone", `${devices || `<div class="set-row"><span class="set-text"><b>${m.devicesError ? esc(m.devicesError) : "Aucun iPhone branché"}</b>
        <small>Branche-le avec un câble, déverrouille-le et touche « Se fier ».</small></span></div>`}
      ${row("refresh", m.scanning ? "Recherche en cours…" : "Chercher à nouveau", "Après avoir branché ou déverrouillé l'iPhone", icons.repeat)}`);
  const apple = setGroup("Compte Apple", `${profiles || `<div class="set-row"><span class="set-text"><small>Un compte gratuit suffit. Le mot de passe reste sur ce PC, dans le coffre de Windows.</small></span></div>`}
      ${row("add-account", profiles ? "Ajouter un compte" : "Connecter mon compte Apple", "Un code à 6 chiffres arrive sur tes appareils", icons.plus)}`);
  const auto = setGroup("Automatique", `${toggleRow("iph-auto", "Mettre à jour et renouveler tout seul", "Dès que l'iPhone est branché ou sur le même Wi-Fi. Sinon, un rappel la veille de l'expiration.", m.auto)}
      ${row("check", m.checking ? "Recherche…" : "Rechercher une mise à jour", `${m.latest ? `Dernière version : ${esc(m.latest.version)}` : "Dernière version inconnue"}${m.lastCheck ? ` · vérifié ${esc(since(new Date(m.lastCheck).toISOString()))}` : ""}`, icons.repeat)}`);
  const help = `<h3 class="set-head">Dépannage</h3>${iphoneGuide(m, { device, ready, installed })}
    <div class="set-group">
      ${installed ? row("install", "Réinstaller la dernière version", "Par-dessus celle qui est sur l'iPhone") : ""}
      ${row("ipaFile", "Installer un fichier .ipa", "Une version précise de Sona")}
      ${row("saveIpa", "Enregistrer l'app (.ipa)", "Dans Téléchargements")}
      ${row("resetDevice", "Réinitialiser l'appareil Apple", "Si Apple refuse les connexions : il redemandera un code")}
      ${row("logs", "Ouvrir le journal", "Le détail de la dernière installation")}
      ${installed ? row("forgetApp", "Ne plus suivre cet iPhone", "Sona reste installée mais n'est plus renouvelée") : ""}
    </div>`;
  // Sans compte Apple, c'est lui qu'il faut en premier.
  return hero + (ready ? phone + apple : apple + phone) + auto + help;
}

// Installateurs d'Apple (les mêmes liens qu'AltStore et Sideloadly).
const ITUNES_EXE = "https://www.apple.com/itunes/download/win64";
const ICLOUD_EXE = "https://updates.cdn-apple.com/2020/windows/001-39935-20200911-1A70AA56-F448-11EA-8CC0-99D41950005E/iCloudSetup.exe";

/** Guide d'installation : une étape se coche toute seule quand Sona peut le constater. */
function iphoneGuide(m, { device, ready, installed }) {
  const link = (href, label) => `<a class="btn ghost small" href="${href}" target="_blank" rel="noopener">${icons.download} ${label}</a>`;
  const steps = [
    [!m.devicesError && !m.scanning, "Le pilote d'Apple",
      "Il permet à Windows de parler à l'iPhone. « Appareils Apple » ou iTunes déjà installé suffit. Sinon, télécharge iTunes, lance le fichier .exe puis redémarre le PC.",
      link(ITUNES_EXE, "Télécharger iTunes (.exe)")],
    [m.icloud, "iCloud pour Windows (secours)",
      "Il aide quand Apple refuse la connexion. Prends le .exe d'Apple, pas la version du Microsoft Store (désinstalle-la d'abord si tu l'as). Ouvre-le une fois, sans forcément t'y connecter.",
      link(ICLOUD_EXE, "Télécharger iCloud (.exe)")],
    [!!device?.trusted && device.connection !== "offline", "Brancher l'iPhone",
      "Câble directement sur le PC, iPhone déverrouillé. Touche <b>Se fier</b> et tape ton code."],
    [ready, "Ton compte Apple", "Un compte gratuit suffit. Un code à 6 chiffres arrive sur tes appareils.",
      `<button class="btn ghost small" data-iph="add-account">${icons.plus} Connecter mon compte</button>`],
    [!!installed, "Installer Sona", "Le bouton en haut de la page. Laisse l'iPhone branché jusqu'à la fin."],
    [false, "Autoriser Sona sur l'iPhone",
      "<b>Réglages › Général › VPN et gestion de l'appareil</b> › ton identifiant › <b>Faire confiance</b>. Puis <b>Réglages › Confidentialité et sécurité › Mode développeur</b> : active-le, l'iPhone redémarre."],
  ];
  return `<details class="iph-guide" ${iph.guideOpen ?? !installed ? "open" : ""}>
    <summary>Guide d'installation</summary>
    <ol class="steps">${steps.map(([done, title, text, action]) => `<li class="${done ? "done" : ""}"><b>${title}</b><br>${text}${action && !done ? `<br>${action}` : ""}</li>`).join("")}</ol>
    <button class="btn ghost small" data-iph="refresh">${icons.repeat} Vérifier à nouveau</button>
    <h4>Ça bloque ?</h4>
    <ul class="steps">
      <li><b>iPhone introuvable</b> : essaie un autre câble et un autre port du PC (sans hub), puis redémarre le PC.</li>
      <li><b>Apple refuse la connexion</b> : installe iCloud (étape 2), puis menu ⋯ › « Réinitialiser l'appareil Apple ». N'enchaîne pas les essais, Apple bloquerait un moment.</li>
      <li><b>Maximum de certificats</b> : révoque-les depuis l'outil qui les a créés (AltStore, Sideloadly…).</li>
    </ul>
    <p class="iph-note muted">Compte Apple gratuit : l'app est valable 7 jours (Sona la renouvelle) et 3 apps au plus par iPhone.</p>
  </details>`;
}

function bindIphone() {
  const root = $("#iphone-root");
  if (!root || root._bound) return;
  root._bound = true;
  const run = async (name, args, done) => {
    try { await desktop.iphone(name, args); if (done) toast(done); } catch (e) { toast(deskErr(e)); }
  };
  root.addEventListener("click", async (e) => {
    const target = (sel) => e.target.closest(sel);
    const device = iphoneTargetDevice(iph.state || {});
    const udid = device?.udid;
    if (target(".iph-wifi")) return;
    // La page se redessine à chaque nouvelle : on retient si le guide est ouvert.
    if (target(".iph-guide > summary")) { iph.guideOpen = !target(".iph-guide").open; return; }
    const act = target("[data-iph]")?.dataset.iph;
    if (act === "refresh") return run("refresh");
    if (act === "check") return run("check");
    if (act === "saveIpa") return run("saveIpa", {}, "App enregistrée dans Téléchargements");
    if (act === "install") return run("install", { udid });
    if (act === "update") return run("update", { udid });
    if (act === "renew") return run("renew", { udid });
    if (act === "add-account") return appleLoginSheet();
    if (act === "ipaFile") { const file = await desktop.iphonePick(); if (file) run("installFile", { udid, file }); return; }
    if (act === "resetDevice") { if (await confirmSheet("Réinitialiser l'appareil présenté à Apple ?", "Réinitialiser")) run("resetDevice", {}, "Appareil Apple réinitialisé"); return; }
    if (act === "logs") return desktop.iphoneLogs().then((ok) => !ok && toast("Rien dans le journal pour l'instant"));
    if (act === "forgetApp") { if (await confirmSheet("Ne plus renouveler Sona sur cet iPhone ?", "Ne plus suivre")) run("forgetApp", { udid }); return; }
    const dev = target("[data-iph-device]");
    if (dev) { iph.target = dev.dataset.iphDevice; iphoneChanged(); return; }
    const sw = target("[data-iph-switch]");
    if (sw) return run("switch", { email: sw.dataset.iphSwitch }, "Compte Apple changé");
    const login = target("[data-iph-login]");
    if (login) return appleLoginSheet(login.dataset.iphLogin);
    const forget = target("[data-iph-forget]");
    if (forget && (await confirmSheet(`Oublier ${forget.dataset.iphForget} sur ce PC ?`, "Oublier"))) return run("forget", { email: forget.dataset.iphForget });
  });
  root.addEventListener("change", (e) => {
    const wifi = e.target.closest("[data-iph-wifi]");
    if (wifi) return run("setWifi", { udid: wifi.dataset.iphWifi, enabled: wifi.checked }, wifi.checked ? "Wi-Fi activé : plus besoin du câble sur le même réseau" : "Wi-Fi coupé");
    if (e.target.matches('[data-setting="iph-auto"]')) run("setAuto", { auto: e.target.checked });
  });
}

/** Connexion d'un compte Apple (la 2FA arrive ensuite dans sa propre fenêtre). */
function appleLoginSheet(email = "") {
  const wrap = openSheet(`<h2 class="sheet-title">Compte Apple</h2>
    <p class="muted">Sona signe l'app avec ton identifiant Apple, comme Sideloadly ou AltStore. Le mot de passe ne quitte pas ce PC.</p>
    <form class="ask" id="apple-form">
      <input class="field" name="email" type="email" placeholder="Identifiant Apple" value="${esc(email)}" autocomplete="username" required>
      <input class="field" name="password" type="password" placeholder="Mot de passe" autocomplete="current-password" required>
      <label class="switch-row flat"><span><b>Mémoriser sur ce PC</b><small>Dans le coffre de Windows : Sona renouvelle l'app chaque semaine sans rien te redemander.</small></span><input type="checkbox" name="remember" checked><i></i></label>
      <p class="iph-error" id="apple-error" hidden></p>
      <div class="pill-row"><button type="button" class="btn ghost" data-cancel>Annuler</button><button class="btn" type="submit">Se connecter</button></div>
    </form>`);
  const form = $("#apple-form", wrap);
  setTimeout(() => $(email ? "[name=password]" : "[name=email]", form)?.focus(), 250);
  $("[data-cancel]", wrap).onclick = () => wrap.close();
  form.onsubmit = async (e) => {
    e.preventDefault();
    const button = $("button[type=submit]", form);
    button.disabled = true;
    button.textContent = "Connexion…";
    $("#apple-error", wrap).hidden = true;
    try {
      await desktop.iphone("login", { email: form.email.value.trim(), password: form.password.value, remember: form.remember.checked });
      wrap.close();
      toast("Compte Apple connecté");
    } catch (err) {
      const box = $("#apple-error", wrap);
      if (box) { box.textContent = deskErr(err); box.hidden = false; }
      button.disabled = false;
      button.textContent = "Se connecter";
    }
  };
}

/** Code de vérification Apple : la fenêtre s'ouvre quand le module le demande. */
function iphoneTwoFactor() {
  const tf = iph.state?.twoFactor;
  if (!tf) { iph.twoFactorSheet?.close(); iph.twoFactorSheet = null; return; }
  if (iph.twoFactorSheet) return;
  const numbers = tf.numbers || tf.trustedPhoneNumbers || [];
  const wrap = openSheet(`<h2 class="sheet-title">Code de vérification Apple</h2>
    <p class="muted">Apple vient d'envoyer un code à tes appareils pour ${esc(tf.email || "ton compte")}. Saisis-le ici.</p>
    <form class="ask" id="tf-form">
      <input class="field tf-code" name="code" inputmode="numeric" pattern="[0-9]{6}" maxlength="6" placeholder="000000" autocomplete="one-time-code" required>
      ${tf.lastError ? `<p class="iph-error">${esc(tf.lastError)}</p>` : ""}
      <div class="pill-row"><button type="button" class="btn ghost" data-tf="resend">Renvoyer</button>
        ${numbers.length ? `<button type="button" class="btn ghost" data-tf="sms">Par SMS</button>` : ""}
        <button type="button" class="btn ghost" data-tf="abort">Annuler</button><button class="btn" type="submit">Valider</button></div>
    </form>`, { onClose: () => { if (iph.twoFactorSheet === wrap) { iph.twoFactorSheet = null; if (iph.state?.twoFactor) desktop.iphone("twoFactor", { response: "Abort" }).catch(() => {}); } } });
  iph.twoFactorSheet = wrap;
  const form = $("#tf-form", wrap);
  setTimeout(() => form.code.focus(), 250);
  form.code.oninput = () => { form.code.value = form.code.value.replace(/\D/g, "").slice(0, 6); if (form.code.value.length === 6) form.requestSubmit(); };
  const respond = (response) => desktop.iphone("twoFactor", { response }).catch((e) => toast(deskErr(e)));
  form.onsubmit = (e) => { e.preventDefault(); if (form.code.value.length === 6) { $("button[type=submit]", form).textContent = "Vérification…"; respond({ SubmitCode: form.code.value }); } };
  $('[data-tf="resend"]', wrap).onclick = () => respond("ResendCode");
  $('[data-tf="abort"]', wrap).onclick = () => { iph.twoFactorSheet = null; respond("Abort"); wrap.close(); };
  $('[data-tf="sms"]', wrap)?.addEventListener("click", () => actionSheet("Recevoir le code par SMS", numbers.map((n) => ({
    icon: icons.phone, label: n.numberWithDialCode || `••• ${n.lastTwoDigits}`, run: () => respond({ SendSms: n.id }),
  }))));
}

// ── Mises à jour (app Windows et Sona sur l'iPhone) ──────────────────────

let updatesState = null;

async function renderUpdates(model) {
  const box = $("#desk-updates");
  if (!box || !desktop?.updates) return;
  if (model) updatesState = model;
  if (!updatesState) updatesState = await desktop.updates("state").catch(() => null);
  const u = updatesState;
  if (!u || !$("#desk-updates")) return;
  const m = iph.state;
  const iphoneApp = (m?.apps || [])[0];
  const iphoneUpd = iphoneApp && iphoneUpdate(iphoneApp);
  const winLine = u.downloading != null ? `Téléchargement… ${Math.round(u.downloading * 100)} %`
    : u.available ? `Sona ${esc(u.latest.version)} est disponible (tu as la ${esc(u.current)})`
    : u.checking ? "Recherche…"
    : `Version ${esc(u.current)}${u.lastCheck ? ` · à jour, vérifié ${esc(since(new Date(u.lastCheck).toISOString()))}` : ""}`;
  box.innerHTML = `<div class="set-row"><span class="mi-icon">${icons.laptop}</span><span class="set-text"><b>Sona pour Windows</b><small>${winLine}</small></span>
      ${u.available && u.downloading == null ? `<button class="btn small" data-upd="install">${u.portable ? "Télécharger" : "Mettre à jour"}</button>` : ""}</div>
    <a class="set-row" href="#/iphone"><span class="mi-icon">${icons.phone}</span><span class="set-text"><b>Sona sur l'iPhone</b><small>${
      !m?.available ? "Module iPhone absent de cette version"
      : iphoneApp ? `${esc(iphoneApp.version || "?")} sur ${esc(iphoneApp.deviceName || "l'iPhone")}${iphoneUpd ? ` · ${esc(iphoneUpd.version)} disponible` : " · à jour"}${iphoneApp.expiresAt ? ` · expire ${esc(new Date(iphoneApp.expiresAt).toLocaleDateString("fr-FR", { day: "numeric", month: "short" }))}` : ""}`
      : m?.latest ? `Pas encore installée · dernière version ${esc(m.latest.version)}` : "Pas encore installée"}</small></span>${icons.right}</a>
    ${toggleRow("upd-check", "Rechercher automatiquement", "Au démarrage, au réveil du PC, puis toutes les 2 minutes : une nouvelle version s'affiche presque dès sa publication.", u.autoCheck)}
    ${u.portable ? "" : toggleRow("upd-install", "Installer sans demander", "Sona se met à jour tout seul et redémarre (la musique reprend où elle en était sur l'iPhone si tu changes d'appareil).", u.autoInstall)}
    <div class="set-row"><span class="set-text">${u.error ? `<small class="iph-error">${esc(u.error)}</small>` : `<small>Les nouvelles versions arrivent à chaque mise à jour de Sona.</small>`}</span>
      <button class="btn ghost small" data-upd="check" ${u.checking || m?.checking ? "disabled" : ""}>Rechercher</button></div>`;
  $('[data-upd="install"]', box)?.addEventListener("click", () => desktop.updates("install").catch((e) => toast(deskErr(e))));
  $('[data-upd="check"]', box).onclick = async () => {
    const [win] = await Promise.all([desktop.updates("check").catch((e) => ({ error: deskErr(e) })), desktop.iphone("check").catch(() => null)]);
    if (win?.error) toast(win.error);
    else if (!win?.available) toast("Sona est à jour");
  };
  $('[data-setting="upd-check"]', box).onchange = (e) => desktop.updates("updatesCheck", e.target.checked);
  $('[data-setting="upd-install"]', box)?.addEventListener("change", (e) => desktop.updates("updatesInstall", e.target.checked));
}

/** Nouvelle version de l'app Windows : une pastille qu'on voit, plutôt qu'au fond des Réglages. */
function updatePill(u) {
  let pill = $(".upd-pill");
  if (!u?.available) return pill?.remove();
  if (!pill) { pill = document.createElement("button"); pill.className = "upd-pill"; document.body.append(pill); }
  pill.disabled = u.downloading != null;
  pill.textContent = u.downloading != null ? `Mise à jour… ${Math.round(u.downloading * 100)} %`
    : `Sona ${u.latest.version} est là · ${u.portable ? "Télécharger" : "Mettre à jour"}`;
  pill.onclick = () => desktop.updates("install").catch((e) => toast(deskErr(e)));
}

desktopInit();
iphoneInit();
if (desktop?.cd) { desktop.onCd(cdRefresh); cdRefresh(); }

boot();

window.resumeHere = resumeHere;

// ── Connecter un appareil (QR code d'une TV) ───────────────────────────────

/** Page ouverte par le QR code affiché sur la TV : on vérifie le code, puis on autorise (ou refuse). */
async function viewLink(code) {
  const wanted = (code || "").toUpperCase();
  let info = null;
  let error = "";
  try { info = await api(`/auth/device/${encodeURIComponent(wanted)}`); }
  catch (e) { error = e.message || "Code inconnu ou expiré."; }
  if (!info) {
    return page(`<h1 class="page-title">Connecter un appareil</h1>
      <p class="page-sub">${esc(error)}</p><p class="muted">Relance la connexion sur l'appareil pour obtenir un nouveau QR code.</p>`);
  }
  setTimeout(() => {
    const msg = $("#link-msg");
    const answer = async (path, done) => {
      $$("#link-ok, #link-no").forEach((b) => (b.disabled = true));
      try {
        await api(path, { method: "POST", body: JSON.stringify({ user_code: info.user_code }) });
        $("#link-actions")?.remove();
        if (msg) msg.textContent = done;
      } catch (e) {
        $$("#link-ok, #link-no").forEach((b) => (b.disabled = false));
        if (msg) msg.textContent = e.message || "Impossible pour le moment.";
      }
    };
    $("#link-ok")?.addEventListener("click", () => answer("/auth/device/approve", `${info.name} est connecté à ton compte. Tu peux fermer cette page.`));
    $("#link-no")?.addEventListener("click", () => answer("/auth/device/deny", "Connexion refusée."));
  });
  return page(`<h1 class="page-title">Connecter un appareil</h1>
    <p class="page-sub">« ${esc(info.name)} » demande l'accès à ton compte Sona.</p>
    <p class="page-sub">Le code affiché sur l'écran doit être <b>${esc(info.user_code)}</b>. Si ce n'est pas le cas, refuse.</p>
    <div class="actions" id="link-actions"><button class="btn" id="link-ok">Autoriser</button><button class="btn ghost" id="link-no">Refuser</button></div>
    <p class="muted" id="link-msg"></p>`);
}
