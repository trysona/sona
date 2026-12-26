// Test d'interface des clips (navigateur réel, faux serveur) : bouton « Clip », le clip joue avec son propre son
// (image 1080p + son du clip à la place du morceau), image qui suit l'horloge de l'audio (saut, pause), retour au
// morceau, choix qui reste d'un titre à l'autre (le suivant démarre sur son clip), titre sans clip, image ou son du
// clip en panne, téléphone, « Mauvais clip ? ».
//   npm i playwright-core && CHROMIUM_PATH=/chemin/vers/chrome node tests/ui/clips.mjs
// Sort avec un code non nul au moindre échec ou à la moindre erreur JavaScript. Les vidéos de l'essai sont faites
// avec ffmpeg (WebM : le Chromium de Playwright n'a pas H.264) ; sans ffmpeg le test est ignoré en local et refusé en CI.
import { createRequire } from "node:module";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require("playwright")); } catch { ({ chromium } = require("playwright-core")); }
import { startServer } from "./support.mjs";

function wav(sec) {
  const rate = 8000, n = rate * sec, buf = Buffer.alloc(44 + n * 2);
  buf.write("RIFF", 0); buf.writeUInt32LE(36 + n * 2, 4); buf.write("WAVEfmt ", 8); buf.writeUInt32LE(16, 16);
  buf.writeUInt16LE(1, 20); buf.writeUInt16LE(1, 22); buf.writeUInt32LE(rate, 24); buf.writeUInt32LE(rate * 2, 28);
  buf.writeUInt16LE(2, 32); buf.writeUInt16LE(16, 34); buf.write("data", 36); buf.writeUInt32LE(n * 2, 40);
  return buf;
}
let clipFile = null, clipVertical = null;
try {
  const dir = mkdtempSync(join(tmpdir(), "sona-clip-"));
  const file = join(dir, "clip.webm"), vertical = join(dir, "vertical.webm");
  execFileSync("ffmpeg", ["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=duration=14:size=320x180:rate=15", "-c:v", "libvpx", "-b:v", "150k", "-an", file]);
  execFileSync("ffmpeg", ["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=duration=14:size=180x320:rate=15", "-c:v", "libvpx", "-b:v", "150k", "-an", vertical]);
  clipFile = readFileSync(file);
  clipVertical = readFileSync(vertical);
} catch {
  // Sans vidéo lisible, l'appli quitte le clip (c'est voulu) et la suite du test n'a plus rien à examiner.
  if (process.env.CI) { console.error("ffmpeg est requis pour ce test (installé par la CI)"); process.exit(1); }
  console.log("clips : ignoré, ffmpeg absent");
  process.exit(0);
}

const audioBody = wav(40);      // le morceau : 40 s
const clipSound = wav(14);      // le son du clip : 14 s, comme sa vidéo
const mixSound = execFileSync("ffmpeg", ["-v", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=14", "-ac", "2", "-c:a", "flac", "-f", "flac", "-"]);
const uhdFile = join(mkdtempSync(join(tmpdir(), "sona-uhd-")), "2160p.webm");
execFileSync("ffmpeg", ["-v", "error", "-f", "lavfi", "-i", "color=blue:size=3840x2160:rate=1:duration=14", "-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8", "-an", uhdFile]);
const uhdVideo = readFileSync(uhdFile);
const { port, close: closeServer } = startServer();
const track = (i) => ({ source: "deezer", source_id: String(i), title: `Titre ${i}`, artist: "Favé", album: "Double", year: "2024", duration_seconds: 30, cover_url: null,
  artist_source_id: "10", album_source_id: "99", artists: [{ name: "Favé", source_id: "10", role: "main" }] });
const clip = (i) => ({ available: true, video_id: `v${i}`, title: `Favé - Titre ${i} (Clip officiel)`, channel: "Favé", kind: "clip", duration_seconds: 14,
  video_path: `/stream/deezer/${i}/clip.mp4`, audio_path: `/stream/deezer/${i}/clip-audio` });

const calls = [];
const infos = {
  "1": () => clip(1),
  "2": () => ({ available: false, reason: "not_found", notes: ["3 résultats vus", "Favé - Titre 2 (Live) — Favé : version dérivée (live)"] }),
  "3": () => clip(3),
  "4": () => clip(4),   // image introuvable : le son du clip continue
  "5": () => clip(5),   // son introuvable : le morceau reprend
  "6": () => clip(6),   // clip vertical (9:16)
  "7": () => clip(7),   // la première demande d'image ne reçoit jamais de réponse
  "8": () => clip(8),   // l'image se fige en cours de route
  "9": () => ({ ...clip(9), mix: "ready", shift: 3, mix_runs: [[3, 13]], audio_path: "/stream/deezer/9/clip-mix" }),   // le son de Sona est déjà dans le clip
  "11": () => ({ ...clip(11), mix: "none", mix_why: "le morceau ne se retrouve pas dans le son du clip (autre version ?)" }),
  "10": () => mixLater ? ({ ...clip(10), mix: "ready", shift: 2, audio_path: "/stream/deezer/10/clip-mix" }) : ({ ...clip(10), mix: "pending" }),
};
let mixLater = false;
let hungVideo7 = false;
let serveUhd = false;

const errors = [];
const lines = [];
const out = (s) => { lines.push(s); console.log(s); };
const check = (ok, what) => { out(`${what}: ${!!ok}`); if (!ok) errors.push(`échec : ${what}`); };

const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined, args: ["--autoplay-policy=no-user-gesture-required", "--no-sandbox"] });
const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
const page = await ctx.newPage();
page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
page.on("console", (m) => { if (m.type() === "error" && !/Failed to load resource|404|MEDIA_ELEMENT_ERROR|Cannot load/.test(m.text())) errors.push(`console: ${m.text()}`); });
await ctx.addInitScript(() => { window.__mock = { session: true, profile: { id: "u1", username: "t", display_name: "Test", avatar_url: null, bio: null, role: "user", status: "active", onboarding_completed: true, force_username_change: false, force_avatar_change: false, friend_code: "x", created_at: "2026-01-01T00:00:00Z" } }; });
const ranged = (route, body, type) => {
  // Avec des Range, comme le vrai serveur : sans eux le navigateur ne sait pas se déplacer dans le fichier.
  const range = /bytes=(\d+)-(\d*)/.exec(route.request().headers().range || "");
  if (!range) return route.fulfill({ status: 200, contentType: type, headers: { "accept-ranges": "bytes" }, body });
  const from = +range[1], to = range[2] ? Math.min(+range[2], body.length - 1) : body.length - 1;
  return route.fulfill({ status: 206, contentType: type, headers: { "accept-ranges": "bytes", "content-range": `bytes ${from}-${to}/${body.length}` }, body: body.subarray(from, to + 1) });
};
const handler = async (route) => {
  const url = new URL(route.request().url());
  const method = route.request().method();
  if (url.hostname !== "localhost" && url.hostname !== "127.0.0.1") return route.fulfill({ status: 200, body: "" });
  if (url.pathname.startsWith("/web")) return route.continue();
  const clipInfo = url.pathname.match(/^\/tracks\/deezer\/(\d+)\/clip$/);
  if (clipInfo && method === "GET") {
    calls.push(`GET info ${clipInfo[1]}`);
    if (process.env.SLOW_INFO) await new Promise((r) => setTimeout(r, +process.env.SLOW_INFO));   // essai : machine lente
    await route.fulfill({ json: infos[clipInfo[1]]() });
    return void calls.push(`ANSWERED info ${clipInfo[1]}`);
  }
  if (/\/clip\/url$/.test(url.pathname) && method === "POST") {
    const asked = route.request().postDataJSON();
    calls.push(`POST ${url.pathname} ${asked.url}`);
    const n = url.pathname.split("/")[3];
    return route.fulfill({ json: { ...clip(n), video_id: "CUpupWf84Xw", title: "Vald - Désaccordé (Clip officiel)", channel: "Vald" } });
  }
  if (/\/clip\/wrong$/.test(url.pathname) && method === "POST") { calls.push(`POST ${url.pathname}`); return route.fulfill({ json: { available: false } }); }
  const video = url.pathname.match(/^\/stream\/deezer\/(\d+)\/clip\.mp4$/);
  if (video) {
    calls.push(`GET video ${video[1]}`);
    if (video[1] === "4") return route.fulfill({ status: 404, body: "" });
    if (video[1] === "7" && !hungVideo7) { hungVideo7 = true; return; }   // requête perdue : sans réponse, jamais
    if (serveUhd && url.searchParams.get("h") === "2160") return ranged(route, uhdVideo, "video/webm");
    return ranged(route, video[1] === "6" ? clipVertical : clipFile, "video/webm");
  }
  const mixed = url.pathname.match(/^\/stream\/deezer\/(\d+)\/clip-mix$/);
  if (mixed) { calls.push(`GET mix ${mixed[1]}`); return ranged(route, mixSound, "audio/flac"); }
  const sound = url.pathname.match(/^\/stream\/deezer\/(\d+)\/clip-audio$/);
  if (sound) {
    calls.push(`GET sound ${sound[1]}`);
    if (sound[1] === "5") return route.fulfill({ status: 404, body: "" });
    return ranged(route, clipSound, "audio/wav");
  }
  if (url.pathname.startsWith("/stream/")) { calls.push(`GET track ${url.pathname.split("/")[3]}`); return ranged(route, audioBody, "audio/wav"); }
  const json = {
    "/auth/me": { status: "approved", username: "t", display_name: "Test", id: 1, is_owner: true, is_admin: true },
    "/settings": { autoplay: false }, "/health": { version: "x", streaming: "ok" },
  }[url.pathname];
  if (json) return route.fulfill({ json });
  if (/^\/(auth|settings|health|albums|artists|tracks|lyrics|search|me|library|smart|connect|plays|party|friends|stats|home|discover|analysis|radios|uploads|announcements|browse\/)/.test(url.pathname)) return route.fulfill({ status: 404, json: { detail: "nope" } });
  return route.continue();
};
await page.route("**/*", handler);

const tab = () => page.evaluate(() => state.npTab);
const src = () => page.evaluate(() => audio.src);
const onSound = (n) => page.waitForFunction((n) => audio.src.includes(`/stream/deezer/${n}/clip-audio?token=`), n, { timeout: 6000 }).then(() => true, () => false);
// Le morceau vient du serveur, ou de la mémoire s'il a été chargé pendant le titre d'avant (40 s : ni le clip ni son ensemble).
const onTrack = (n) => page.waitForFunction((n) => new RegExp(`/stream/deezer/${n}\\?token=`).test(audio.src)
  || (playsUpcoming() && state.queue[state.index].source_id === String(n) && Math.round(audio.duration) === 40), n, { timeout: 6000 }).then(() => true, () => false);

await page.goto(`http://localhost:${port}/web/#/search`);
await page.waitForSelector(".search-hero", { timeout: 8000 });
await page.evaluate((tracks) => { playList(tracks, 0, "Essai"); openNowPlaying("lyrics"); }, [1, 2, 3, 4, 5, 6].map(track));
await page.waitForSelector("#np.open", { timeout: 5000 });

// 1. le morceau joue d'abord ; le bouton n'apparaît que si le titre a un clip, et rien du clip n'est chargé avant le choix
await page.waitForSelector('#np [data-np="clip"]:not([hidden])', { timeout: 5000 });
check(await onTrack(1), "le morceau joue tant qu'on n'a pas choisi le clip");
check(await tab() === "lyrics", "le lecteur reste sur les paroles");
check(!calls.some((c) => c.startsWith("GET video") || c.startsWith("GET sound")), "ni image ni son de clip chargés avant le choix");
check(await page.$eval('#np [data-np="clip"]', (b) => b.getAttribute("aria-label") === "Clip" && !!b.querySelector("svg")), "bouton Clip : icône et libellé");

// 2. un clic lance le clip : son image ET son son remplacent le morceau, plein écran derrière les commandes
await page.click('#np [data-np="clip"]');
await page.waitForSelector("#np.np-clip-on .np-clip video", { timeout: 4000 });
check(await onSound(1), "le son du clip remplace le morceau");
check(await tab() === "clip", "onglet clip");
check(await page.evaluate(() => store.get("sona.clip") === "1"), "le choix est gardé");
await page.waitForFunction(() => audio.duration > 13 && audio.duration < 15, null, { timeout: 4000 });
check(true, "la durée affichée est celle du clip (14 s), pas du morceau (40 s)");
const geo = await page.$eval(".np-clip", (e) => { const r = e.getBoundingClientRect(); return [r.width, r.height, innerWidth, innerHeight]; });
check(geo[0] === geo[2] && geo[1] === geo[3], `la scène couvre l'écran (${geo.join("x")})`);
check(await page.$eval(".np-art", (e) => getComputedStyle(e).display === "none"), "la pochette cède la place");
check(await page.waitForFunction(() => { const v = document.querySelector(".np-clip video"); return !!v && v.src.includes("/stream/deezer/1/clip.mp4?token=") && v.src.endsWith(`&h=${npClip.autoHeight()}`) && v.muted; }, null, { timeout: 3000 }).then(() => true, () => false), "image muette (le son vient du clip), adresse avec jeton, qualité automatique");
check(await page.evaluate(() => npClip.autoHeight() === 1080 && npClip.QUALITIES.includes(1080)), "automatique : 1080p, qui se charge vite ; la 4K se choisit");
check(await page.$eval("#np-toggle", (b) => b.getBoundingClientRect().bottom <= innerHeight), "les commandes restent à l'écran");
// La pastille blanche des onglets (app Windows) ne reste pas sous « Paroles » quand aucun onglet n'est choisi.
check(await page.$eval("#np .np-tabs", (t) => t.hasAttribute("data-none") && !t.querySelector(".on")), "vue clip : aucun onglet choisi, la pastille se retire");

// 3. l'image suit l'horloge du son du clip, sans décalage
await page.evaluate(() => audio.play());
await page.waitForSelector(".np-clip.live", { timeout: 8000 });
await page.waitForFunction(() => getComputedStyle(document.querySelector(".np-clip-poster")).opacity === "0", null, { timeout: 3000 });
check(true, "la pochette se fond dans l'image");
const gap = () => page.evaluate(() => Math.abs(document.querySelector(".np-clip video").currentTime - audio.currentTime));
await page.waitForTimeout(1500);
check(await page.evaluate(() => npClip.coversBackground()), "le fond animé peut se mettre au repos après le fondu du clip plein écran");
check((await gap()) < 0.5, `image et son ensemble : écart ${(await gap()).toFixed(2)} s`);
check(await page.$eval(".np-clip video", (v) => !v.paused), "la vidéo joue avec l'audio");
await page.evaluate(() => { audio.currentTime = 9; });
await page.waitForFunction(() => Math.abs(document.querySelector(".np-clip video").currentTime - audio.currentTime) < 0.7, null, { timeout: 4000 });
check(true, "saut dans le clip : l'image suit");
await page.evaluate(() => audio.pause());
await page.waitForFunction(() => document.querySelector(".np-clip video").paused, null, { timeout: 2000 });
check(true, "pause de l'audio : la vidéo s'arrête");
// L'image finit son saut après le dernier événement du son (cas d'un vrai clip, plus lent) : seul l'événement de la vidéo la réaffiche.
await page.evaluate(() => { document.querySelector(".np-clip video").currentTime = 2; audio.dispatchEvent(new Event("seeked")); });
check(await page.waitForFunction(() => { const v = document.querySelector(".np-clip video"); return !v.seeking && Math.abs(v.currentTime - audio.currentTime) < 0.5 && !!document.querySelector(".np-clip.live"); }, null, { timeout: 4000 }).then(() => true, () => false), "saut en pause : la nouvelle image s'affiche");
await page.evaluate(() => audio.play());

// 4. les onglets s'ouvrent à côté du clip sans le quitter
for (const [tab, content] of [["credits", ".credits"], ["queue", ".queue"]]) {
  await page.click(`#np .np-tabs [data-np="${tab}"]`);
  await page.waitForSelector(`#np.np-clip-lyr #np-right ${content}`, { timeout: 3000 });
  check(await page.evaluate((tab) => state.npTab === "clip" && !!document.querySelector(".np-clip.live") && document.querySelector(`.np-tabs [data-np="${tab}"]`).classList.contains("on") && getComputedStyle(document.querySelector("#np-right")).visibility === "visible", tab), `onglet « ${tab} » : ouvert à côté du clip, qui continue`);
}
await page.click('#np .np-tabs [data-np="queue"]');
check(await page.waitForFunction(() => !document.querySelector('.np-tabs [data-np="queue"]').classList.contains("on") && state.npTab === "clip", null, { timeout: 3000 }).then(() => true, () => false), "onglet « queue » retouché : refermé, toujours sur le clip");

// quitter la vue du clip pour les paroles seules (depuis la barre de lecture) ne coupe pas le son ; y revenir reprend l'image
await page.evaluate(() => openNowPlaying("lyrics"));
await page.waitForFunction(() => state.npTab === "lyrics", null, { timeout: 3000 });
check(await onSound(1) && await page.evaluate(() => !audio.paused), "les paroles : le son du clip continue");
check(await page.$eval("#np .np-tabs", (t) => !t.hasAttribute("data-none") && !!t.querySelector(".on")), "paroles : un onglet choisi, la pastille est là");
check(!(await page.$(".np-clip")) && await page.waitForFunction(() => !document.querySelector(".np-clip"), null, { timeout: 2000 }).then(() => true, () => false), "la scène est retirée hors de la vue clip");
await page.click('#np [data-np="clip"]');
await page.waitForFunction(() => state.npTab === "clip", null, { timeout: 3000 });
await page.waitForSelector(".np-clip.live", { timeout: 6000 });
check(await onSound(1), "retour sur le clip : même lecture, l'image reprend");

// 4b. format de l'image : « auto » remplit (image 16:9 dans une fenêtre 16:10), le bouton et Z font défiler les formats
await page.evaluate(() => document.activeElement?.blur());
const fit = () => page.$eval(".np-clip", (e) => e.dataset.fit);
const objectFit = () => page.$eval(".np-clip-video", (v) => getComputedStyle(v).objectFit);
check(await fit() === "cover" && await objectFit() === "cover", "format auto : une image 16:9 remplit l'écran");
await page.click('#np [data-np="fit"]');
check(await fit() === "contain" && await objectFit() === "contain", "bouton Format : Adapter");
check(await page.$eval(".np-clip-video", (v) => getComputedStyle(v).backgroundColor === "rgba(0, 0, 0, 0)"), "… les bandes laissent voir le fond flou");
check(await page.evaluate(() => !npClip.coversBackground()), "le fond reste actif sous les bandes visibles");
check(await page.evaluate(() => store.get("sona.clipFit")) === "contain", "le format est gardé");
await page.keyboard.press("z");
check(await fit() === "cover", "Z : Remplir");
await page.keyboard.press("z");
check(await fit() === "fill" && await objectFit() === "fill", "Z : Étirer");
await page.keyboard.press("z");
check(await fit() === "cover" && await page.evaluate(() => store.get("sona.clipFit")) === null, "Z : retour à Auto");
// ambiance : la lumière de l'image (échantillonnée 4 fois par seconde) règle le voile et remplit les bandes
await page.waitForFunction(() => document.querySelector(".np-clip")?.classList.contains("lit"), null, { timeout: 5000 });
check(await page.evaluate(() => { const v = parseFloat(document.querySelector(".np-clip").style.getPropertyValue("--scrim-top")); return v > 0.25 && v <= 0.8; }), "ambiance : le voile suit la clarté de la scène");
check(await page.$eval(".np-clip-video", (v) => v.crossOrigin === "anonymous"), "l'image est lue en CORS (pour échantillonner ses couleurs)");
await page.click('#np [data-np="fit"]');
check(await page.$eval(".np-clip-glow", (c) => getComputedStyle(c).display === "block"), "image adaptée : le halo de couleurs remplit les bandes");
// … et il suit l'image (la vidéo de l'essai fait 15 images par seconde), pas une mise à jour par seconde
const glowDraws = await page.evaluate(async () => {
  let n = 0;
  const real = CanvasRenderingContext2D.prototype.drawImage;
  CanvasRenderingContext2D.prototype.drawImage = function (...a) { if (this.canvas.classList.contains("np-clip-glow")) n++; return real.apply(this, a); };
  await new Promise((r) => setTimeout(r, 1000));
  CanvasRenderingContext2D.prototype.drawImage = real;
  return n;
});
check(glowDraws >= 6, `image adaptée : le halo est redessiné à chaque image (${glowDraws} fois en 1 s)`);
await page.keyboard.press("z"); await page.keyboard.press("z"); await page.keyboard.press("z");
check(await fit() === "cover", "retour à Auto");
await page.evaluate(() => store.set("sona.ambient", "0"));
await page.waitForFunction(() => !document.querySelector(".np-clip").classList.contains("lit"), null, { timeout: 3000 });
check(true, "ambiance coupée dans les réglages : plus d'échantillonnage");
await page.evaluate(() => store.set("sona.ambient", null));
// un clip vertical (9:16) n'est pas rogné en « auto » : on le voit entier
await page.evaluate(() => playAt(5));
check(await onSound(6), "titre 6 : le son du clip vertical joue");
await page.waitForFunction(() => document.querySelector(".np-clip")?.dataset.fit === "contain", null, { timeout: 8000 });
check(true, "clip vertical : l'image est montrée entière (auto → Adapter)");
check(await page.evaluate(() => Math.abs(parseFloat(document.querySelector(".np-clip").style.getPropertyValue("--clip-ar")) - 0.5625) < 0.01), "… la scène connaît sa forme (9:16)");
await page.evaluate(() => playAt(0));
check(await onSound(1), "retour sur le titre 1");
await page.waitForSelector(".np-clip.live", { timeout: 8000 });

// 4c. image dans l'image (le navigateur de l'essai ne l'ouvre pas : on la simule) : le bouton n'existe que si le navigateur sait la faire ;
// ouverte, la scène reste dans la page (la retirer fermerait la fenêtre) et la vidéo continue, même lecteur fermé ou titre qui change
check(await page.$eval('#np [data-np="pip"]', (b) => !b.hidden) === await page.evaluate(() => !!document.pictureInPictureEnabled), "bouton Image dans l'image : présent si le navigateur sait");
await page.evaluate(() => {
  window.__stage = document.querySelector(".np-clip");
  const v = document.querySelector(".np-clip-video");
  Object.defineProperty(document, "pictureInPictureElement", { configurable: true, get: () => v });
  v.dispatchEvent(new Event("enterpictureinpicture"));
});
await page.waitForFunction(() => state.npTab === "lyrics" && document.querySelector(".np-clip.held"), null, { timeout: 3000 });
check(true, "image dans l'image ouverte : le lecteur quitte la vue clip, la scène est gardée, invisible");
await page.evaluate(() => closeNowPlaying());
await page.evaluate(() => renderNowPlaying());
await page.waitForTimeout(1200);
check(await page.evaluate(() => document.querySelector(".np-clip") === window.__stage && window.__stage.isConnected), "la scène n'a pas été retirée de la page par les rendus (la fenêtre flottante reste ouverte)");
check(await page.evaluate(() => { const v = document.querySelector(".np-clip-video"); return !v.paused && Math.abs(v.currentTime - audio.currentTime) < 0.7; }), "la vidéo continue, lecteur fermé, calée sur le son");
await page.evaluate(() => { delete document.pictureInPictureElement; document.querySelector(".np-clip-video").dispatchEvent(new Event("leavepictureinpicture")); });
await page.waitForFunction(() => !document.querySelector(".np-clip"), null, { timeout: 3000 });
check(true, "fenêtre refermée : la scène est retirée");
await page.evaluate(() => openNowPlaying("clip"));
await page.waitForSelector(".np-clip.live", { timeout: 8000 });

// 5. K quitte le clip : le morceau reprend, depuis son début ; K le relance
await page.keyboard.press("k");
check(await onTrack(1), "K quitte le clip : le morceau reprend");
check(await tab() === "lyrics" && await page.evaluate(() => store.get("sona.clip") === null), "le choix est oublié");
await page.waitForFunction(() => audio.duration > 39, null, { timeout: 4000 });
check(true, "durée du morceau retrouvée (40 s)");
await page.keyboard.press("k");
check(await onSound(1) && await page.waitForFunction(() => state.npTab === "clip", null, { timeout: 3000 }).then(() => true, () => false), "K relance le clip");

// 6. titre suivant sans clip : le morceau joue, bouton caché, le choix reste pour la suite
await page.evaluate(() => next());
check(await onTrack(2), "sans clip, le morceau joue normalement");
await page.waitForFunction(() => state.index === 1 && state.npTab === "lyrics", null, { timeout: 6000 });
check(await page.$eval('#np [data-np="clip"]', (b) => b.hidden), "titre sans clip : bouton caché");
check(await page.evaluate(() => store.get("sona.clip") === "1"), "le choix « clip » est conservé pour les titres suivants");
// … et le propriétaire peut savoir pourquoi : la raison donnée par le serveur s'affiche
await page.evaluate(() => { account = { ...account, is_owner: false }; });
check(await page.evaluate(() => npClip.menu(state.queue[state.index]).filter(Boolean).length === 0), "sans droits : rien à expliquer dans le menu");
await page.evaluate(() => { account = { ...account, is_owner: true }; });
check(await page.evaluate(() => npClip.menu(state.queue[state.index]).filter(Boolean).map((i) => i.label).join() === "Pas de clip : pourquoi ?,Choisir le clip (lien YouTube)"), "propriétaire : « Pas de clip : pourquoi ? » dans le menu");
await page.evaluate(() => npClip.menu(state.queue[state.index])[0].run());
await page.waitForSelector(".sheet .sheet-title", { timeout: 3000 });
check(await page.$eval(".sheet", (e) => /Aucun résultat/.test(e.textContent) && /version dérivée \(live\)/.test(e.textContent)), "la feuille donne la raison et les résultats écartés");
await page.keyboard.press("Escape");
await page.waitForFunction(() => !document.querySelector(".sheet-wrap.open"), null, { timeout: 2000 });

// 7. le titre d'après avait été cherché à l'avance : il démarre directement sur son clip, sans passer par le morceau
// (sur une machine lente, la réponse du serveur pour le titre 3 peut ne pas être arrivée : on l'attend, c'est la prémisse du test)
for (let i = 0; i < 100 && !calls.includes("ANSWERED info 3"); i++) await page.waitForTimeout(50);
await page.waitForTimeout(300);
const before = calls.filter((c) => c === "GET track 3").length;
await page.evaluate(() => next());
check(await onSound(3), "le titre suivant démarre sur son clip");
check(calls.filter((c) => c === "GET track 3").length === before, "… sans avoir chargé le morceau");
await page.waitForFunction(() => state.index === 2 && state.npTab === "clip", null, { timeout: 6000 });
check(true, "la vue s'ouvre sur le clip");

// 8. l'image du clip est introuvable : le son du clip continue, avec un message
await page.evaluate(() => next());
check(await onSound(4), "titre 4 : le son du clip joue");
await page.waitForFunction(() => /ne charge pas/.test(document.querySelector(".np-clip-note")?.textContent || ""), null, { timeout: 9000 });
check(await onSound(4) && await page.evaluate(() => !audio.paused), "image introuvable : message, le son du clip continue");

// 9. le son du clip est introuvable : le morceau reprend, au lieu de passer au titre suivant
await page.evaluate(() => next());
check(await onTrack(5), "son du clip introuvable : le morceau de ce titre reprend");
await page.waitForFunction(() => state.index === 4, null, { timeout: 2000 });
check(true, "on reste sur le même titre");
// … et le propriétaire lit ce que le serveur a répondu
await page.waitForFunction(() => npClip.menu(state.queue[state.index]).some((i) => i && /Clip illisible/.test(i.label)), null, { timeout: 4000 });
check(true, "propriétaire : « Clip illisible : pourquoi ? » dans le menu");
await page.waitForTimeout(500);
await page.evaluate(() => npClip.menu(state.queue[state.index])[0].run());
await page.waitForSelector(".sheet .sheet-title", { timeout: 3000 });
check(await page.$eval(".sheet", (e) => /n'a pas pu être lu/.test(e.textContent) && /HTTP 404/.test(e.textContent)), "la feuille donne la réponse du serveur (HTTP 404)");
await page.keyboard.press("Escape");
await page.waitForFunction(() => !document.querySelector(".sheet-wrap.open"), null, { timeout: 2000 });

// 10. menu du titre : mauvais clip (propriétaire)
await page.evaluate(() => { playAt(2); });
check(await onSound(3), "retour sur le titre 3, son du clip");
const labels = await page.evaluate(() => npClip.menu(state.queue[state.index]).filter(Boolean).map((i) => i.label));
check(labels.join("|") === "Quitter le clip|Qualité de l'image|Mode carte|Infos sur le clip|Choisir un autre clip (lien YouTube)|Mauvais clip ?", `menu : ${labels.join(" | ")}`);
// « Ce n'est pas le bon clip » : le propriétaire colle le lien de la bonne vidéo
await page.evaluate(() => npClip.menu(state.queue[state.index]).find((i) => /^Choisir un autre clip/.test(i.label)).run());
await page.waitForSelector('.sheet-wrap.open input[name="url"]', { timeout: 3000 });
await page.fill('.sheet-wrap.open input[name="url"]', "https://www.youtube.com/watch?v=CUpupWf84Xw");
await page.click('.sheet-wrap.open button[type="submit"]');
check(await page.waitForFunction(() => !document.querySelector(".sheet-wrap.open") && /Clip remplacé/.test(document.body.textContent), null, { timeout: 4000 }).then(() => true, () => false), "lien collé : le clip est remplacé");
check(calls.includes("POST /tracks/deezer/3/clip/url https://www.youtube.com/watch?v=CUpupWf84Xw"), "lien collé : le serveur reçoit le lien tel quel");
check(await onSound(3) && await page.evaluate(() => npClip.menu(state.queue[state.index]).some((i) => i && i.label === "Infos sur le clip")), "lien collé : le nouveau clip joue");
await page.evaluate(() => npClip.menu(state.queue[state.index]).find((i) => i.label === "Infos sur le clip").run());
await page.waitForSelector(".sheet-wrap.open [data-clip-open]", { timeout: 3000 });
check(await page.$eval(".sheet-wrap.open:has([data-clip-open])", (w) => /Désaccordé/.test(w.textContent) && /CUpupWf84Xw/.test(w.textContent)), "lien collé : les infos montrent la vidéo choisie");
await page.keyboard.press("Escape");
await page.waitForFunction(() => !document.querySelector(".sheet-wrap.open"), null, { timeout: 2000 });
await page.evaluate(() => npClip.menu(state.queue[state.index]).find((i) => i.label === "Mauvais clip ?").run());
check(await onTrack(3), "« Mauvais clip ? » : le morceau reprend");
check(calls.includes("POST /tracks/deezer/3/clip/wrong"), "… et le serveur est prévenu");

// 11. téléphone : le choix « clip » est repris, la vidéo prend la place de la pochette
await page.setViewportSize({ width: 390, height: 844 });
await page.evaluate(() => { store.set("sona.clip", "1"); playAt(0); openNowPlaying("art"); });
check(await onSound(1), "téléphone : le titre démarre sur son clip");
await page.waitForFunction(() => state.index === 0 && state.npTab === "clip", null, { timeout: 6000 });
await page.waitForSelector("#np.mobile .np-stage .np-clip video", { timeout: 4000 });
check(true, "téléphone : le lecteur s'ouvre sur le clip");
await page.evaluate(() => { playAt(1); openNowPlaying("art"); });
check(await onTrack(2), "téléphone : le titre suivant, sans clip, joue normalement");
await page.waitForFunction(() => state.npTab === "art", null, { timeout: 3000 });
await page.evaluate(() => { playAt(0); openNowPlaying("art"); });
check(await onSound(1) && await page.waitForFunction(() => state.npTab === "clip", null, { timeout: 3000 }).then(() => true, () => false), "téléphone : lecteur déjà ouvert, un titre relancé revient sur son clip");
await page.waitForSelector("#np.mobile .np-stage .np-clip video", { timeout: 4000 });
check(await page.waitForFunction(() => { const v = document.querySelector(".np-clip video"); return !!v && v.src.endsWith("&h=1080"); }, null, { timeout: 3000 }).then(() => true, () => false), "téléphone : 1080p aussi");
const box = await page.$eval(".np-stage .np-clip", (e) => { const r = e.getBoundingClientRect(); return { w: r.width, ratio: r.width / r.height }; });
check(box.w > 300 && Math.abs(box.ratio - 16 / 9) < 0.05, `téléphone : vidéo 16:9 dans la scène (${box.w.toFixed(0)} px)`);
await page.evaluate(() => audio.play());
await page.waitForSelector(".np-clip.live", { timeout: 8000 });
await page.waitForFunction(() => getComputedStyle(document.querySelector(".np-stage .np-art")).opacity === "0", null, { timeout: 3000 });  // fondu de .6 s
check(true, "téléphone : la pochette s'efface derrière l'image");
await page.click('#np.mobile [data-np="clip"]');
check(await onTrack(1), "téléphone : le bouton quitte le clip, le morceau reprend");
await page.waitForFunction(() => state.npTab === "art", null, { timeout: 3000 });
check(await page.evaluate(() => store.get("sona.clip") === null), "téléphone : le choix est oublié");
check(!(await page.$(".np-clip")) && await page.waitForFunction(() => getComputedStyle(document.querySelector(".np-stage .np-art")).opacity === "1", null, { timeout: 3000 }).then(() => true), "téléphone : la pochette est de retour");
await page.click('#np.mobile [data-np="clip"]');
await page.waitForFunction(() => state.npTab === "clip", null, { timeout: 3000 });
check(await onSound(1), "téléphone : le bouton relance le clip");
check(await page.$eval("#np .np-volume", (v) => { const r = v.getBoundingClientRect(); return getComputedStyle(v).display !== "none" && r.width > 100 && r.bottom <= innerHeight; }), "téléphone : le volume reste accessible devant le clip");

// 11 bis. gestes sur le clip (téléphone) : un toucher masque l'interface, un double toucher saute de 10 s, un balayage ne compte pas
await page.evaluate(() => audio.play());
await page.waitForSelector(".np-clip.live", { timeout: 8000 });
const touch = (type, x, y) => page.evaluate(([type, x, y]) => {
  const el = document.elementFromPoint(x, y);
  const t = new Touch({ identifier: 1, target: el, clientX: x, clientY: y });
  el.dispatchEvent(new TouchEvent(type, { bubbles: true, cancelable: true, touches: type === "touchend" ? [] : [t], changedTouches: [t] }));
}, [type, x, y]);
const tap = async (x, y) => { await touch("touchstart", x, y); await touch("touchend", x, y); };
const hidden = () => page.evaluate(() => $("#np").classList.contains("np-idle"));
const centre = await page.$eval(".np-stage .np-clip", (e) => { const r = e.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2, w: r.width }; });
await page.evaluate(() => { audio.currentTime = 12; });
await tap(centre.x - centre.w / 4, centre.y);
await page.waitForTimeout(100);
check(!(await hidden()), "téléphone : un toucher seul attend la fin du délai du double toucher");
await tap(centre.x - centre.w / 4, centre.y);
check(await page.waitForFunction(() => audio.currentTime < 3.5, null, { timeout: 2000 }).then(() => true, () => false), "téléphone : double toucher à gauche = −10 s");
check(!!(await page.waitForSelector(".np-tap-ripple.back", { timeout: 1000 }).then(() => true, () => false)), "téléphone : l'indication −10 s s'affiche");
await page.evaluate(() => { audio.currentTime = 2; });
await tap(centre.x + centre.w / 4, centre.y); await tap(centre.x + centre.w / 4, centre.y);
check(await page.waitForFunction(() => audio.currentTime > 11 && audio.currentTime < 13.6, null, { timeout: 2000 }).then(() => true, () => false), "téléphone : double toucher à droite = +10 s");
check(!!(await page.waitForSelector(".np-tap-ripple.fwd", { timeout: 1000 }).then(() => true, () => false)), "téléphone : l'indication +10 s s'affiche");
await page.evaluate(() => { audio.currentTime = 2; });   // le clip ne dure que 14 s : on l'éloigne de sa fin pour la suite
await page.waitForTimeout(500);
check(!(await hidden()), "téléphone : un double toucher ne masque pas l'interface");
await tap(centre.x, centre.y);
check(await page.waitForFunction(() => $("#np").classList.contains("np-idle"), null, { timeout: 2000 }).then(() => true, () => false), "téléphone : un toucher masque l'interface");
await page.waitForTimeout(300);   // au-delà du court délai où le geste qui vient de masquer ne compte pas comme une relance
await tap(centre.x, centre.y);
await page.waitForTimeout(500);
check(!(await hidden()), "téléphone : un toucher la fait revenir, sans la remasquer aussitôt");
await touch("touchstart", centre.x, centre.y); await touch("touchend", centre.x + 40, centre.y);
await page.waitForTimeout(450);
check(!(await hidden()), "téléphone : un balayage n'est pas un toucher");

// 11 ter. qualité de l'image et infos du clip : l'image se recharge à la hauteur choisie, le son ne bouge pas
await page.evaluate(() => { audio.currentTime = 1; audio.play(); });
await page.waitForSelector(".np-clip.live", { timeout: 8000 });
const audioBefore = await page.evaluate(() => audio.src);
await page.evaluate(() => npClip.setQuality(720));
check(await page.waitForFunction(() => document.querySelector(".np-clip video").src.endsWith("&h=720"), null, { timeout: 3000 }).then(() => true, () => false), "qualité : l'image se recharge en 720p");
check(await page.evaluate((a) => audio.src === a && !audio.paused, audioBefore), "qualité : le son du clip ne change pas en cours de titre");
check(await page.waitForFunction(() => Math.abs(document.querySelector(".np-clip video").currentTime - audio.currentTime) < 1.2, null, { timeout: 5000 }).then(() => true, () => false), "qualité : la nouvelle image se cale sur le son");
check(await page.evaluate(() => store.get("sona.clipQuality") === "720" && npClip.quality() === 720), "qualité : le choix est gardé");
check(await page.waitForFunction(() => npClip.menu(state.queue[state.index]).some((i) => i?.sub?.includes("720p · 320 × 180 reçus")), null, { timeout: 3000 }).then(() => true, () => false), "qualité : le menu distingue la demande de la résolution décodée");
await page.evaluate(() => trackMenu(state.queue[state.index]));
await page.waitForSelector(".sheet-wrap.open .menu-item", { timeout: 3000 });
check(await page.$$eval(".sheet-wrap .mi-label", (l) => l.some((x) => x.textContent === "Qualité de l'image") && l.some((x) => x.textContent === "Infos sur le clip")), "menu : « Qualité de l'image » et « Infos sur le clip »");
await page.evaluate(() => [...document.querySelectorAll(".sheet-wrap .menu-item")].find((b) => b.textContent.includes("Infos sur le clip")).click());
await page.waitForSelector(".sheet-wrap.open [data-clip-open]", { timeout: 3000 });
check(await page.$eval(".sheet-wrap.open:has([data-clip-open])", (w) => /Clip officiel/.test(w.textContent) && /Favé/.test(w.textContent) && /720p/.test(w.textContent)), "infos : type, chaîne et qualité demandée");
await page.keyboard.press("Escape");
await page.waitForFunction(() => !document.querySelector(".sheet-wrap"), null, { timeout: 2000 });
serveUhd = true;
await page.evaluate(() => npClip.setQuality(2160));
check(await page.waitForFunction(() => {
  const v = document.querySelector(".np-clip video");
  return v.readyState >= 2 && v.videoWidth === 3840 && v.videoHeight === 2160;
}, null, { timeout: 6000 }).then(() => true, () => false), "qualité : l'image 2160p est réellement décodée");
check(await page.evaluate((src) => audio.src === src && !audio.paused, audioBefore), "qualité : le passage à la 4K conserve le son");
serveUhd = false;
await page.evaluate(() => npClip.setQuality(0));
check(await page.waitForFunction(() => document.querySelector(".np-clip video").src.endsWith(`&h=${npClip.autoHeight()}`), null, { timeout: 3000 }).then(() => true, () => false), "qualité : « Automatique » revient au 1080p");

// 11 quater. fichiers de la personne (envois, exclus, CD…) : pas de clip, la demande ne part même pas
const ownAsked = [];
await page.route(/\/tracks\/upload\/u1\/clip/, (route) => { ownAsked.push(route.request().url()); return route.fulfill({ json: { available: true, video_id: "own", title: "x", channel: "x", kind: "clip", duration_seconds: 14, video_path: "/stream/upload/u1/clip.mp4", audio_path: "/stream/upload/u1/clip-audio" } }); });
await page.evaluate(() => playList([{ source: "upload", source_id: "u1", title: "Prohibé", artist: "PNL", album: null, year: null, duration_seconds: 200, cover_url: null, artists: [] }], 0, "Essai"));
check(await page.waitForFunction(() => audio.src.includes("/stream/upload/u1?token="), null, { timeout: 6000 }).then(() => true, () => false), "fichier perso : le fichier joue tel quel");
await page.waitForTimeout(600);
check(ownAsked.length === 0 && !(await page.$('#np [data-np="clip"]:not([hidden])')), "fichier perso : aucun clip demandé, pas de bouton Clip");

// 11 quinquies. l'image n'arrive pas (requête sans réponse) alors que le son joue : l'appli la redemande d'elle-même
await page.evaluate(() => playList([{ source: "deezer", source_id: "7", title: "Titre 7", artist: "Favé", album: "Double", year: "2024", duration_seconds: 30, cover_url: null, artists: [] }], 0, "Essai"));
check(await onSound(7), "image perdue : le son du clip joue d'abord");
await page.waitForSelector(".np-clip.live", { timeout: 15000 });
check(calls.filter((c) => c === "GET video 7").length >= 2, "image perdue : la vidéo est redemandée sans rien faire");
check(await page.waitForFunction(() => Math.abs(document.querySelector(".np-clip video").currentTime - audio.currentTime) < 1.5, null, { timeout: 4000 }).then(() => true, () => false), "image perdue : l'image se cale ensuite sur le son");

// 11 quinquies bis. une image qui attend ses données (connexion lente) n'est pas rechargée : ce serait repartir de zéro
await page.evaluate(() => { const v = document.querySelector(".np-clip video"); const at = v.currentTime;
  Object.defineProperty(v, "currentTime", { configurable: true, get: () => at, set: () => {} });
  Object.defineProperty(v, "readyState", { configurable: true, get: () => 2 });
  window.__reloaded = false; v.addEventListener("emptied", () => { window.__reloaded = true; }, { once: true }); });
await page.waitForTimeout(7000);
check(await page.evaluate(() => { const v = document.querySelector(".np-clip video"); const ok = !window.__reloaded; delete v.currentTime; delete v.readyState; return ok; }), "image en attente de données : elle n'est pas rechargée");

// 11 sexies. l'image se fige alors que le son continue : saut, puis nouvelle requête
await page.evaluate(() => playList([{ source: "deezer", source_id: "8", title: "Titre 8", artist: "Favé", album: "Double", year: "2024", duration_seconds: 30, cover_url: null, artists: [] }], 0, "Essai"));
await page.waitForSelector(".np-clip.live", { timeout: 10000 });
await page.waitForFunction(() => document.querySelector(".np-clip video").currentTime > 0.5, null, { timeout: 4000 });
const videos8 = calls.filter((c) => c === "GET video 8").length;
await page.evaluate(() => {
  const v = document.querySelector(".np-clip video");
  const frozenAt = v.currentTime;
  Object.defineProperty(v, "currentTime", { configurable: true, get: () => frozenAt, set: () => {} });   // l'image ne bouge plus, le son si
  v.addEventListener("emptied", () => { delete v.currentTime; window.__unfrozen = true; }, { once: true });
});
check(await page.waitForFunction(() => window.__unfrozen === true, null, { timeout: 9000 }).then(() => true, () => false), "image figée : l'appli recharge la vidéo");
check(await page.waitForFunction(() => { const v = document.querySelector(".np-clip video"); return v.readyState >= 2 && Math.abs(v.currentTime - audio.currentTime) < 1.5; }, null, { timeout: 6000 }).then(() => true, () => false), "image figée : l'image repart à la position du son");
check(calls.filter((c) => c === "GET video 8").length > videos8 && !(await page.evaluate(() => audio.paused)), "image figée : une nouvelle requête, et le son n'a pas été coupé");

// 11 septies. passer du clip au morceau (et inversement) garde l'endroit où on en est, au décalage du clip près
await page.evaluate((tracks) => { playList(tracks, 0, "Essai"); }, [1, 2].map(track));
check(await onSound(1), "reprise : le clip joue");
await page.waitForSelector(".np-clip.live", { timeout: 8000 });
await page.evaluate(() => { audio.currentTime = 6; audio.play(); });
await page.waitForTimeout(300);
await page.evaluate(() => npClip.toggle(false));
check(await onTrack(1), "reprise : le morceau reprend en quittant le clip");
check(await page.waitForFunction(() => audio.currentTime > 5.5 && audio.currentTime < 9, null, { timeout: 4000 }).then(() => true, () => false), "reprise : … là où en était le clip, pas au début");
await page.evaluate(() => { audio.currentTime = 9; });   // (le clip de l'essai dure 14 s : au-delà de 11 s, on repart du début, voulu)
await page.waitForTimeout(200);
await page.evaluate(() => npClip.open());
check(await onSound(1), "reprise : le clip revient");
check(await page.waitForFunction(() => audio.currentTime > 8 && audio.currentTime < 11, null, { timeout: 4000 }).then(() => true, () => false), "reprise : … là où en était le morceau, pas au début");
// avec un décalage de clip (intro de 2 s) : le morceau est 2 s plus loin que le clip
await page.evaluate(() => { npSubs.shift(2); audio.currentTime = 4; });
await page.waitForTimeout(200);
await page.evaluate(() => npClip.toggle(false));
check(await onTrack(1) && await page.waitForFunction(() => audio.currentTime > 5.5 && audio.currentTime < 8.5, null, { timeout: 4000 }).then(() => true, () => false), "reprise : le décalage du clip est pris en compte (clip 4 s → morceau 6 s)");
await page.evaluate(() => { npSubs.shift(0); store.set("sona.clip", "1"); });
check(await page.evaluate(() => !!document.querySelector("#np .np-volume")) , "le réglage du volume existe dans le lecteur");

// 11 octies. le son de Sona dans le clip : le serveur prépare un son qui a la durée du clip ; les paroles se calent toutes seules
const onMix = (n) => page.waitForFunction((n) => audio.src.includes(`/stream/deezer/${n}/clip-mix?token=`), n, { timeout: 6000 }).then(() => true, () => false);
await page.evaluate((tracks) => { state.settings.quality = "lossless"; store.set("sona.clip", "1"); playList(tracks, 0, "Essai"); }, [9, 2].map(track));
check(await onMix(9), "son de Sona : le son mélangé joue à la place de celui de YouTube");
check(await page.waitForFunction(() => new URL(audio.src).searchParams.get("q") === "lossless" && audio.readyState >= 2, null, { timeout: 4000 }).then(() => true, () => false), "son de Sona : le navigateur lit le FLAC à la qualité choisie");
check(await page.evaluate(() => npSubs.offset(state.queue[state.index]) === -3), "son de Sona : les paroles se calent d'elles-mêmes sur l'arrivée du morceau (−3 s)");
await page.evaluate(() => npClip.menu(state.queue[state.index]).find((i) => i && i.label === "Infos sur le clip").run());
await page.waitForSelector(".sheet-wrap.open [data-clip-open]", { timeout: 3000 });
check(await page.$eval(".sheet-wrap.open:has([data-clip-open])", (w) => /son de Sona sur 71 % du clip \(0:03–0:13\)/.test(w.textContent)), "son de Sona : « Infos sur le clip » dit sur quelle part du clip il joue");
await page.keyboard.press("Escape");
await page.waitForFunction(() => !document.querySelector(".sheet-wrap.open"), null, { timeout: 2000 });
const hearing = async (at) => {
  await page.evaluate((at) => { audio.currentTime = at; }, at);
  await page.waitForTimeout(300);
  await page.evaluate(() => npClip.menu(state.queue[state.index]).find((i) => i && i.label === "Infos sur le clip").run());
  await page.waitForSelector(".sheet-wrap.open [data-clip-open]", { timeout: 3000 });
  const text = await page.$eval(".sheet-wrap.open:has([data-clip-open])", (w) => w.textContent);
  await page.keyboard.press("Escape");
  await page.waitForFunction(() => !document.querySelector(".sheet-wrap.open"), null, { timeout: 2000 });
  return /En ce moment\s*([^I]*?)(Voir sur YouTube|Identifiant|$)/.exec(text)?.[1].trim() || text;
};
check((await hearing(5)).startsWith("Sona"), "son de Sona : « En ce moment » dit Sona dans le passage du morceau");
check((await hearing(1)).startsWith("YouTube (hors du morceau)"), "son de Sona : « En ce moment » dit YouTube avant que le morceau commence");
await page.evaluate(() => npClip.menu(state.queue[state.index]).find((i) => i && i.label === "Infos sur le clip").run());
await page.waitForSelector(".sheet-wrap.open [data-clip-open]", { timeout: 3000 });
await page.keyboard.press("Escape");
await page.waitForFunction(() => !document.querySelector(".sheet-wrap.open"), null, { timeout: 2000 });
await page.evaluate(() => { store.set("sona.clipLyrOffset." + trackKey(state.queue[state.index]), "-1.5"); });
check(await page.evaluate(() => npSubs.offset(state.queue[state.index]) === -3), "son de Sona : un réglage fait avant le calage ne l'annule pas");
await page.evaluate(() => npSubs.shift(1.5));
check(await page.evaluate(() => npSubs.offset(state.queue[state.index]) === -1.5), "son de Sona : un réglage à la main passe avant");
check(await page.evaluate(() => npSubs.shift(0) === -3 && npSubs.offset(state.queue[state.index]) === -3), "son de Sona : « À zéro » revient au calage trouvé");
// … il n'est pas prêt au début : le son de YouTube joue, puis on passe au mélange au même endroit
await page.evaluate((tracks) => { playList(tracks, 0, "Essai"); }, [10, 2].map(track));
check(await onSound(10), "son de Sona : pas encore prêt, le son de YouTube joue");
await page.evaluate(() => { audio.currentTime = 2; });
mixLater = true;
check(await page.waitForFunction((n) => audio.src.includes(`/stream/deezer/${n}/clip-mix?token=`), 10, { timeout: 14000 }).then(() => true, () => false), "son de Sona : prêt, on y passe sans que la personne ait rien à faire");
check(await page.waitForFunction(() => audio.currentTime > 6 && audio.currentTime < 14, null, { timeout: 4000 }).then(() => true, () => false), "son de Sona : … à la même position, pas au début");
// … et le propriétaire lit pourquoi, quand le mélange n'a pas eu lieu
await page.evaluate((tracks) => { playList(tracks, 0, "Essai"); }, [11, 2].map(track));
check(await onSound(11), "son de Sona : pas de mélange, le son de YouTube joue");
await page.evaluate(() => npClip.menu(state.queue[state.index]).find((i) => i && i.label === "Infos sur le clip").run());
await page.waitForSelector(".sheet-wrap.open [data-clip-open]", { timeout: 3000 });
check(await page.$eval(".sheet-wrap.open:has([data-clip-open])", (w) => /Son de Sona dans le clip/.test(w.textContent) && /autre version/.test(w.textContent)), "son de Sona : « Infos sur le clip » dit pourquoi le mélange n'a pas eu lieu");
await page.keyboard.press("Escape");
await page.waitForFunction(() => !document.querySelector(".sheet-wrap.open"), null, { timeout: 2000 });
await page.evaluate(() => { store.set("sona.clip", "1"); });

// 12. app Windows (feuilles de style du mode « desktop », dont la pastille des onglets et le fond vivant) : le clip s'y voit aussi
const ctx2 = await browser.newContext({ viewport: { width: 1280, height: 800 } });
await ctx2.addInitScript(() => {
  window.__mock = { session: true, profile: { id: "u1", username: "t", display_name: "Test", avatar_url: null, bio: null, role: "user", status: "active", onboarding_completed: true, force_username_change: false, force_avatar_change: false, friend_code: "x", created_at: "2026-01-01T00:00:00Z" } };
  const known = { openExternal() {}, onDeepLink() {}, server: "", platform: "win32" };
  window.sonaDesktop = new Proxy(known, { get: (o, k) => (k in o ? o[k] : () => Promise.resolve({})) });
});
const win = await ctx2.newPage();
win.on("pageerror", (e) => errors.push(`pageerror (app Windows): ${e.message}`));
await win.route("**/*", handler);
await win.goto(`http://localhost:${port}/web/#/search`);
await win.waitForSelector(".search-hero", { timeout: 8000 });
await win.evaluate((tracks) => { store.set("sona.clip", "1"); playList(tracks, 0, "Essai"); openNowPlaying("lyrics"); }, [1, 2, 3, 4, 5, 6].map(track));
await win.waitForSelector(".np-clip.live", { timeout: 10000 });
check(await win.$eval(".np-clip-video", (v) => { const r = v.getBoundingClientRect(); return r.width > 1000 && r.height > 600; }), "app Windows : l'image du clip remplit l'écran");
// devant un clip, le volume est son icône ; le curseur sort au survol, entier à l'écran
await win.mouse.move(600, 300);
await win.hover("#np .np-volume .vol-icon");
check(await win.waitForFunction(() => { const s = document.querySelector("#np-vol"), r = s.getBoundingClientRect(); return getComputedStyle(s).opacity === "1" && r.width > 100 && r.left >= 0 && r.top >= 0 && r.right <= innerWidth && r.bottom <= innerHeight; }, null, { timeout: 3000 }).then(() => true, () => false), "app Windows : le volume reste accessible devant le clip");
await win.$eval("#np-vol", (i) => { i.value = "0.3"; i.dispatchEvent(new Event("input", { bubbles: true })); });
check(await win.evaluate(() => Math.abs(vol.level - 0.3) < 0.01), "app Windows : le curseur règle le volume pendant le clip");
check(await win.$eval("#np .np-dock .np-sing", (e) => getComputedStyle(e).display === "none"), "app Windows : pas de karaoké devant un clip");
check(await win.evaluate(() => getComputedStyle(document.querySelector("#np .np-tabs"), "::before").opacity === "0"), "app Windows : plus de pastille blanche vide sous « Paroles »");
check(await win.evaluate(() => getComputedStyle(document.querySelector("#np .np-tabs button")).color !== "rgb(0, 0, 0)" || getComputedStyle(document.querySelector("#np .np-tabs"), "::before").opacity === "0"), "app Windows : texte des onglets jamais noir sur fond sombre");
await win.click('#np [data-np="credits"]');
check(await win.waitForFunction(() => getComputedStyle(document.querySelector("#np .np-tabs"), "::before").opacity === "1", null, { timeout: 3000 }).then(() => true, () => false), "app Windows : la pastille revient sur l'onglet choisi");
// Les thèmes liés au titre passent devant les couleurs de l'app Windows (desktop.css et v3.css, chargées après app.css).
for (const [theme, canvas] of [["pnl", "#000"], ["gtavi", "#0d0220"], ["archive", "#0b0b0e"]]) {
  check(await win.evaluate(([theme, canvas]) => {
    const root = document.documentElement, style = getComputedStyle(root);
    root.classList.add(theme);
    const ok = style.getPropertyValue("--canvas").trim() === canvas && style.getPropertyValue("--bg").trim() !== "#0a0a0a";
    root.classList.remove(theme);
    return ok;
  }, [theme, canvas]), `app Windows : le thème ${theme} garde ses couleurs`);
  // Le bouton lecture est un aplat clair : son icône doit rester visible (`--bg` est transparent sous PNL).
  check(await win.evaluate((theme) => {
    const root = document.documentElement;
    root.classList.add(theme);
    const style = getComputedStyle(document.querySelector(".topbar .tbtn.big"));
    const ok = style.color !== "rgba(0, 0, 0, 0)" && style.color !== style.backgroundColor;
    root.classList.remove(theme);
    return ok;
  }, theme), `app Windows : thème ${theme}, l'icône lecture se voit`);
}

// 14. la page Clips et la section « Clips » d'un album : le serveur cherche encore → l'appli redemande
const item = (i) => ({ track: track(i), video_id: `v${i}` });
let homeAsked = 0;
await page.route(/\/clips\/home$/, (route) => { homeAsked++; const items = (homeAsked > 1 ? [1, 3, 6] : [1]).map(item);
  return route.fulfill({ json: { pending: homeAsked > 1 ? 0 : 1, sections: [{ id: "trending", title: "En ce moment sur Sona", items }, { id: "yours", title: "Tes titres en clip", items }, { id: "new", title: "Nouvelles sorties", items: [] }] } }); });
await page.route(/\/clips\/album\/deezer\/99$/, (route) => route.fulfill({ json: { pending: 0, items: [1, 3].map(item) } }));
await page.route(/\/albums\/deezer\/99$/, (route) => route.fulfill({ json: { source: "deezer", source_id: "99", title: "Double", artist: "Favé", artist_source_id: "10", year: "2024", cover_url: null, tracks: [1, 2, 3].map(track) } }));
await page.evaluate(() => { closeNowPlaying(); location.hash = "#/clips"; });
await page.waitForSelector("#clips-page .clip-hero", { timeout: 6000 });
check(await page.waitForFunction(() => document.querySelectorAll('#clips-page .clip-card[data-set="trending"]').length === 3, null, { timeout: 9000 }).then(() => true, () => false), "page Clips : les clips trouvés ensuite apparaissent");
check(await page.$$eval("#clips-page .v3-mix .t", (els) => els.map((e) => e.textContent).join("|")) === "Mix du moment|Mix de tes titres|Clips de Favé", "page Clips : les mixes viennent des rubriques et des artistes");
check(await page.evaluate(() => document.querySelectorAll("#clips-page .clip-slide.on").length === 1 && document.querySelectorAll("#clips-page .clip-rank").length === 3), "page Clips : un clip à la une à la fois, et un classement numéroté");
await page.click("#clips-page .clip-pick:nth-child(2)");
check(await page.evaluate(() => [...document.querySelectorAll("#clips-page .clip-slide")].findIndex((s) => s.classList.contains("on") && !s.inert) === 1), "page Clips : une vignette met son clip à la une");
await page.click('#clips-page .clip-card[data-set="trending"][data-clip="1"]');
check(await onSound(3) && await page.evaluate(() => state.npOpen && state.npTab === "clip" && state.queue.length === 3), "page Clips : un clip se regarde, les suivants s'enchaînent");
await page.evaluate(() => { closeNowPlaying(); location.hash = "#/album/deezer/99"; });
await page.waitForSelector("#album-clips .clip-card", { timeout: 6000 });
check(await page.evaluate(() => document.querySelector("#album-clips").nextElementSibling.id === "album-versions" && document.querySelectorAll("#album-clips .clip-card").length === 2), "album : ses clips en bas, au-dessus des autres versions");
await page.click("#album-clips .more");
check(await onSound(1) && await page.evaluate(() => state.queue.length === 2 && state.npTab === "clip"), "album : « Tout regarder » enchaîne ses clips");

// 15. station publique : il ne reste que la pause
await page.evaluate(() => npClip.toggle(false));
await onTrack(1);
await page.evaluate(() => { station.state = { code: "abc", track: state.queue[state.index] }; stationUi(); openNowPlaying("lyrics"); audio.currentTime = 2; });
await page.waitForTimeout(300);
const shown = () => page.evaluate(() => ['[data-np="prev"]', '[data-np="next"]', '[data-np="toggle"]', ".np-seek-wrap"].map((q) => !!document.querySelector(`#np ${q}`)?.getClientRects().length).join(","));
check(await shown() === "false,false,true,false", "station : ni précédent, ni suivant, ni barre de temps ; la pause reste");
await page.keyboard.press("ArrowRight");
await page.waitForTimeout(300);
check(await page.evaluate(() => audio.currentTime < 4), "station : les flèches n'avancent pas le son");
await page.evaluate(() => { station.state = null; stationUi(); });
check((await shown()).startsWith("true,true,true"), "station quittée : les commandes reviennent");

// 16. l'icône des titres qui ont un clip, et le rayon « Clips » d'un artiste
let asked = null;
await page.route(/\/clips\/which$/, (route) => { asked = route.request().postDataJSON(); return route.fulfill({ json: { pending: 0, ids: asked.items.map((i) => `deezer:${i.source_id}`).filter((id) => id !== "deezer:2") } }); });
await page.route(/\/clips\/artist\/deezer\/10$/, (route) => route.fulfill({ json: { pending: 0, items: [1, 3].map(item) } }));
await page.route(/\/artists\/deezer\/10(\/top-tracks)?$/, (route) => route.fulfill({ json: route.request().url().endsWith("top-tracks")
  ? [1, 2, 3].map(track) : { source: "deezer", source_id: "10", name: "Favé", picture_url: null, fans: 0 } }));
await page.evaluate(() => { closeNowPlaying(); location.hash = "#/artist/deezer/10"; });
await page.waitForSelector("#artist-clips .clip-card", { timeout: 6000 });
check(await page.waitForFunction(() => [...document.querySelectorAll("#content .tr")].map((r) => (r.querySelector(".clip-mark") ? "o" : "-")).join("") === "o-o", null, { timeout: 4000 }).then(() => true, () => false), "liste : l'icône seulement sur les titres qui ont un clip");
check(await page.evaluate(() => document.querySelectorAll("#artist-clips .clip-card").length === 2), "artiste : son rayon de clips");

// 17. file de clips terminée : la suite se choisit parmi les titres qui en ont un
await page.route(/\/djradio\//, (route) => route.fulfill({ json: [track(2), track(6)] }));
// Le clip du dernier titre n'est pas encore connu au lancement : la réponse arrive après la suite proposée par la radio.
await page.route(/\/tracks\/deezer\/12\/clip\?/, async (route) => { await new Promise((r) => setTimeout(r, 800)); await route.fulfill({ json: clip(12) }); });
await page.evaluate((t) => { state.settings.autoplay = true; store.set("sona.clip", "1"); playList([t], 0, "Essai"); }, track(12));
check(await page.waitForFunction(() => state.queue.map((t) => t.source_id).join(",") === "12,6", null, { timeout: 8000 }).then(() => true, () => false), "suite : seul le titre proche qui a un clip est ajouté, même avant que le clip du dernier soit connu");
check(asked.hunt === true, "suite : les clips inconnus sont cherchés");
await page.evaluate(() => { state.settings.autoplay = false; });

// 18. session entre potes : le pilote regarde le clip, l'invité le regarde avec lui sans que ça devienne son choix
await page.evaluate((t) => { closeNowPlaying(); store.set("sona.clip", null); playList([t], 0, "Essai"); }, track(3));
await onTrack(3);
const room = { code: "abc", is_host: false, clip: true, track: null, paused: false, members: [], permissions: {}, reactions: [], messages: [], queue: [], history: [], skip: { votes: 0, needed: 1 } };
await page.evaluate((s) => { party.state = s; npClip.follow(); }, room);
check(await onSound(3) && await page.evaluate(() => store.get("sona.clip") === null), "session : l'invité passe sur le clip, sans retenir ce choix");
await page.evaluate(() => { party.state.clip = false; npClip.follow(); });
check(await onTrack(3), "session : le pilote quitte le clip, l'invité reprend le morceau");
let published = null;
await page.route(/\/party\/abc\/state$/, (route) => { published = route.request().postDataJSON(); return route.fulfill({ json: { code: "ignorée" } }); });
await page.evaluate((s) => { store.set("sona.clip", "1"); party.state = { ...s, is_host: true, clip: false }; party.seq = 0; playAt(0); }, room);
await onSound(3);
await page.evaluate(() => partyPublish(true));
check(published?.clip === true, "session : le pilote annonce qu'il regarde le clip");
await page.evaluate(() => { party.state = null; store.set("sona.clip", null); });

// 19. on quitte la page d'un album avant que ses clips soient demandés : sa zone n'existe plus, rien ne casse
await page.evaluate(async () => { ClipShow.album("deezer", "9", "Parti", null); await new Promise((r) => setTimeout(r, 500)); });

await browser.close();
closeServer();
if (errors.length) { console.error(errors.join("\n")); process.exit(1); }
console.log("clips : ok");
