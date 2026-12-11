// Test d'interface des clips (navigateur réel, faux serveur) : bouton « Clip », vidéo muette calée sur l'audio
// (décalage du serveur, saut, pause, avant/après le clip), calage manuel, choix qui reste d'un titre à l'autre,
// titre sans clip, calage qui se termine en arrière-plan, téléphone, « Mauvais clip ? ».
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
let clipFile = null;
try {
  const file = join(mkdtempSync(join(tmpdir(), "sona-clip-")), "clip.webm");
  execFileSync("ffmpeg", ["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=duration=14:size=320x180:rate=15", "-c:v", "libvpx", "-b:v", "150k", "-an", file]);
  clipFile = readFileSync(file);
} catch {
  // Sans vidéo lisible, l'appli quitte le clip (c'est voulu) et la suite du test n'a plus rien à examiner.
  if (process.env.CI) { console.error("ffmpeg est requis pour ce test (installé par la CI)"); process.exit(1); }
  console.log("clips : ignoré, ffmpeg absent");
  process.exit(0);
}

const audioBody = wav(40);
const { port, close: closeServer } = startServer();
const track = (i) => ({ source: "deezer", source_id: String(i), title: `Titre ${i}`, artist: "Favé", album: "Double", year: "2024", duration_seconds: 30, cover_url: null,
  artist_source_id: "10", album_source_id: "99", artists: [{ name: "Favé", source_id: "10", role: "main" }] });
const clip = (i, extra = {}) => ({ available: true, video_id: `v${i}`, title: `Favé - Titre ${i} (Clip officiel)`, channel: "Favé", kind: "clip", duration_seconds: 14,
  sync: "ready", offset: 2, path: `/stream/deezer/${i}/clip.mp4`, ...extra });

const calls = [];
let pendingAsks = 0;
const infos = {
  "1": () => clip(1),
  "2": () => ({ available: false, reason: "not_found", notes: ["3 résultats vus", "Favé - Titre 2 (Live) — Favé : version dérivée (live)"] }),
  "3": () => (++pendingAsks < 2 ? clip(3, { sync: "pending", offset: null }) : clip(3, { offset: 1 })),
  "4": () => clip(4, { sync: "unknown", offset: null }),
};

const errors = [];
const lines = [];
const out = (s) => { lines.push(s); console.log(s); };
const check = (ok, what) => { out(`${what}: ${!!ok}`); if (!ok) errors.push(`échec : ${what}`); };

const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined, args: ["--autoplay-policy=no-user-gesture-required", "--no-sandbox"] });
const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
const page = await ctx.newPage();
page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
page.on("console", (m) => { if (m.type() === "error" && !/Failed to load resource|404/.test(m.text())) errors.push(`console: ${m.text()}`); });
await ctx.addInitScript(() => { window.__mock = { session: true, profile: { id: "u1", username: "t", display_name: "Test", avatar_url: null, bio: null, role: "user", status: "active", onboarding_completed: true, force_username_change: false, force_avatar_change: false, friend_code: "x", created_at: "2026-01-01T00:00:00Z" } }; });
await page.route("**/*", async (route) => {
  const url = new URL(route.request().url());
  const method = route.request().method();
  if (url.hostname !== "localhost" && url.hostname !== "127.0.0.1") return route.fulfill({ status: 200, body: "" });
  if (url.pathname.startsWith("/web")) return route.continue();
  const clipInfo = url.pathname.match(/^\/tracks\/deezer\/(\d+)\/clip$/);
  if (clipInfo && method === "GET") { calls.push(`GET info ${clipInfo[1]}`); return route.fulfill({ json: infos[clipInfo[1]]() }); }
  if (/\/clip\/wrong$/.test(url.pathname) && method === "POST") { calls.push(`POST ${url.pathname}`); return route.fulfill({ json: { available: false } }); }
  const video = url.pathname.match(/^\/stream\/deezer\/(\d+)\/clip\.mp4$/);
  if (video) {
    calls.push(`GET video ${video[1]}`);
    if (!clipFile) return route.fulfill({ status: 404, body: "" });
    const range = /bytes=(\d+)-(\d*)/.exec(route.request().headers().range || "");
    if (!range) return route.fulfill({ status: 200, contentType: "video/webm", headers: { "accept-ranges": "bytes" }, body: clipFile });
    const from = +range[1], to = range[2] ? Math.min(+range[2], clipFile.length - 1) : clipFile.length - 1;
    return route.fulfill({ status: 206, contentType: "video/webm", headers: { "accept-ranges": "bytes", "content-range": `bytes ${from}-${to}/${clipFile.length}` }, body: clipFile.subarray(from, to + 1) });
  }
  if (url.pathname.startsWith("/stream/")) {
    // Avec des Range, comme le vrai serveur : sans eux le navigateur ne sait pas se déplacer dans le son.
    const body = audioBody, range = /bytes=(\d+)-(\d*)/.exec(route.request().headers().range || "");
    if (!range) return route.fulfill({ status: 200, contentType: "audio/wav", headers: { "accept-ranges": "bytes" }, body });
    const from = +range[1], to = range[2] ? Math.min(+range[2], body.length - 1) : body.length - 1;
    return route.fulfill({ status: 206, contentType: "audio/wav", headers: { "accept-ranges": "bytes", "content-range": `bytes ${from}-${to}/${body.length}` }, body: body.subarray(from, to + 1) });
  }
  const json = {
    "/auth/me": { status: "approved", username: "t", display_name: "Test", id: 1, is_owner: true, is_admin: true },
    "/settings": { autoplay: false }, "/health": { version: "x", streaming: "ok" },
  }[url.pathname];
  if (json) return route.fulfill({ json });
  if (/^\/(auth|settings|health|albums|artists|tracks|lyrics|search|me|library|smart|connect|plays|party|friends|stats|home|discover|analysis|radios|uploads|announcements|browse\/)/.test(url.pathname)) return route.fulfill({ status: 404, json: { detail: "nope" } });
  return route.continue();
});

const live = () => page.$eval(".np-clip", (e) => e.classList.contains("live")).catch(() => false);
const tab = () => page.evaluate(() => state.npTab);

await page.goto(`http://localhost:${port}/web/#/search`);
await page.waitForSelector(".search-hero", { timeout: 8000 });
await page.evaluate((tracks) => { playList(tracks, 0, "Essai"); openNowPlaying("lyrics"); }, [1, 2, 3, 4].map(track));
await page.waitForSelector("#np.open", { timeout: 5000 });

// 1. le bouton n'apparaît que quand le titre a un clip, et rien n'est lu avant le choix
await page.waitForSelector('#np [data-np="clip"]:not([hidden])', { timeout: 5000 });
check(await tab() === "lyrics", "le lecteur reste sur les paroles tant qu'on n'a pas choisi le clip");
check(!calls.some((c) => c.startsWith("GET video")), "aucune vidéo chargée avant le choix");
check(await page.$eval('#np [data-np="clip"]', (b) => b.getAttribute("aria-label") === "Clip" && !!b.querySelector("svg")), "bouton Clip : icône et libellé");

// 2. un clic ouvre le clip, plein écran derrière les commandes
await page.click('#np [data-np="clip"]');
await page.waitForSelector("#np.np-clip-on .np-clip video", { timeout: 4000 });
check(await tab() === "clip", "onglet clip");
check(await page.evaluate(() => store.get("sona.clip") === "1"), "le choix est gardé");
const geo = await page.$eval(".np-clip", (e) => { const r = e.getBoundingClientRect(); return [r.width, r.height, innerWidth, innerHeight]; });
check(geo[0] === geo[2] && geo[1] === geo[3], `la scène couvre l'écran (${geo.join("x")})`);
check(await page.$eval(".np-art", (e) => getComputedStyle(e).display === "none"), "la pochette cède la place");
// sans ffmpeg le fichier servi n'est pas une vidéo : l'élément peut être recréé après une erreur, on attend donc l'état voulu au lieu de le lire une fois
check(await page.waitForFunction(() => { const v = document.querySelector(".np-clip video"); return !!v && v.src.includes("/stream/deezer/1/clip.mp4?token=") && v.src.endsWith("&h=720") && v.muted; }, null, { timeout: 3000 }).then(() => true, () => false), "vidéo muette, adresse avec jeton, 720p sur ordinateur");
check(await page.$eval("#np-toggle", (b) => b.getBoundingClientRect().bottom <= innerHeight), "les commandes restent à l'écran");

if (clipFile) {
  // 3. l'image suit l'audio, décalée de 2 s
  await page.evaluate(() => audio.play());
  await page.waitForSelector(".np-clip.live", { timeout: 8000 });
  await page.waitForFunction(() => getComputedStyle(document.querySelector(".np-clip-poster")).opacity === "0", null, { timeout: 3000 });
  check(true, "la pochette se fond dans l'image");
  const gap = () => page.evaluate(() => Math.abs(document.querySelector(".np-clip video").currentTime - (audio.currentTime + 2)));
  await page.waitForTimeout(1500);
  check((await gap()) < 0.6, `calage serveur (+2 s) : écart ${(await gap()).toFixed(2)} s`);
  check(await page.$eval(".np-clip video", (v) => !v.paused), "la vidéo joue avec l'audio");
  await page.evaluate(() => { audio.currentTime = 7; });
  await page.waitForFunction(() => Math.abs(document.querySelector(".np-clip video").currentTime - (audio.currentTime + 2)) < 0.7, null, { timeout: 4000 });
  check(true, "saut dans le morceau : l'image suit");
  await page.evaluate(() => audio.pause());
  await page.waitForFunction(() => document.querySelector(".np-clip video").paused, null, { timeout: 2000 });
  check(true, "pause de l'audio : la vidéo s'arrête");
  await page.evaluate(() => { audio.currentTime = 12.5; });
  await page.waitForFunction(() => !document.querySelector(".np-clip").classList.contains("live"), null, { timeout: 3000 });
  check(true, "après la fin du clip, la pochette reprend la place");
  await page.evaluate(() => { audio.currentTime = 3; audio.play(); });
  await page.waitForSelector(".np-clip.live", { timeout: 4000 });
}

// 4. calage à la main, retenu titre par titre
await page.evaluate(() => npClip.tune());
await page.waitForSelector(".np-clip-tune:not([hidden])");
await page.click('.np-clip-tune [data-off="1"]');
await page.click('.np-clip-tune [data-off="0.1"]');
check(await page.evaluate(() => store.get("sona.clipOffset.deezer:1") === "1.1"), "calage manuel retenu (+1,1 s)");
check(await page.$eval(".np-clip-tune b", (b) => /\+1,1/.test(b.textContent)), "valeur affichée");
await page.click('.np-clip-tune [data-off="0"]');
check(await page.evaluate(() => store.get("sona.clipOffset.deezer:1") === null), "remise à zéro");
await page.evaluate(() => npClip.tune());

// 5. K : quitter puis revenir
await page.keyboard.press("k");
check(await tab() === "lyrics" && await page.evaluate(() => store.get("sona.clip") === null), "K quitte le clip et oublie le choix");
check(!(await page.$(".np-clip")), "la scène est retirée");
await page.keyboard.press("k");
await page.waitForFunction(() => state.npTab === "clip", null, { timeout: 3000 });
check(true, "K rouvre le clip");

// 6. titre suivant sans clip : retour aux paroles, bouton caché, le choix reste pour la suite
await page.evaluate(() => next());
await page.waitForFunction(() => state.index === 1 && state.npTab === "lyrics", null, { timeout: 6000 });
check(await page.$eval('#np [data-np="clip"]', (b) => b.hidden), "titre sans clip : bouton caché");
check(await page.evaluate(() => store.get("sona.clip") === "1"), "le choix « clip » est conservé pour les titres suivants");
// … et le propriétaire peut savoir pourquoi : la raison donnée par le serveur s'affiche
check(await page.evaluate(() => npClip.menu(state.queue[state.index]).filter(Boolean).length === 0), "sans droits : rien à expliquer dans le menu");
await page.evaluate(() => { account = { ...account, is_owner: true }; });
check(await page.evaluate(() => npClip.menu(state.queue[state.index]).map((i) => i.label).join() === "Pas de clip : pourquoi ?"), "propriétaire : « Pas de clip : pourquoi ? » dans le menu");
await page.evaluate(() => npClip.menu(state.queue[state.index])[0].run());
await page.waitForSelector(".sheet .sheet-title", { timeout: 3000 });
check(await page.$eval(".sheet", (e) => /Aucun résultat/.test(e.textContent) && /version dérivée \(live\)/.test(e.textContent)), "la feuille donne la raison et les résultats écartés");
await page.keyboard.press("Escape");
await page.waitForFunction(() => !document.querySelector(".sheet-wrap.open"), null, { timeout: 2000 });

// 7. titre dont le calage se termine en arrière-plan : ouvert tout seul, en attente puis lu
await page.evaluate(() => next());
await page.waitForFunction(() => state.index === 2 && state.npTab === "clip", null, { timeout: 6000 });
check(await page.$eval(".np-clip", (e) => e.classList.contains("has-note") && !e.classList.contains("live")), "calage en cours : pochette et message");
check(await page.$eval(".np-clip-note", (e) => /Calage/.test(e.textContent)), "message « Calage du clip… »");
await page.waitForFunction(() => document.querySelector(".np-clip") && !document.querySelector(".np-clip").classList.contains("has-note"), null, { timeout: 9000 });
check(calls.filter((c) => c === "GET info 3").length >= 2, "le serveur est redemandé jusqu'au calage");
if (clipFile) {
  await page.evaluate(() => audio.play());
  await page.waitForSelector(".np-clip.live", { timeout: 6000 });
  check(true, "le clip se lance dès que le calage est prêt");
}

// 8. calage automatique impossible : réglage manuel proposé d'emblée
await page.evaluate(() => next());
await page.waitForFunction(() => state.index === 3 && state.npTab === "clip", null, { timeout: 6000 });
await page.waitForSelector(".np-clip-tune:not([hidden])", { timeout: 4000 });
check(await page.$eval(".np-clip-tune-label", (e) => /impossible/.test(e.textContent)), "calage automatique impossible : réglage à la main proposé");

// 9. menu du titre : régler le calage, mauvais clip (propriétaire)
await page.evaluate(() => { account = { ...account, is_owner: true }; });
const labels = await page.evaluate(() => npClip.menu(state.queue[state.index]).filter(Boolean).map((i) => i.label));
check(labels.join("|") === "Quitter le clip|Régler le calage du clip|Mauvais clip ?", `menu : ${labels.join(" | ")}`);
await page.evaluate(() => npClip.menu(state.queue[state.index]).find((i) => i.label === "Mauvais clip ?").run());
await page.waitForFunction(() => state.npTab === "lyrics", null, { timeout: 4000 });
check(calls.includes("POST /tracks/deezer/4/clip/wrong"), "« Mauvais clip ? » prévient le serveur et quitte le clip");

// 10. téléphone : le choix « clip » est repris, la vidéo prend la place de la pochette
await page.setViewportSize({ width: 390, height: 844 });
check(await page.evaluate(() => store.get("sona.clip") === "1"), "le choix « clip » est toujours là");
await page.evaluate(() => { playAt(0); openNowPlaying("art"); });
await page.waitForFunction(() => state.index === 0 && state.npTab === "clip", null, { timeout: 6000 });
await page.waitForSelector("#np.mobile .np-stage .np-clip video", { timeout: 4000 });
check(true, "téléphone : le lecteur s'ouvre sur le clip");
check(await page.waitForFunction(() => { const v = document.querySelector(".np-clip video"); return !!v && v.src.endsWith("&h=480"); }, null, { timeout: 3000 }).then(() => true, () => false), "téléphone : 480p (moitié moins de données)");
const box = await page.$eval(".np-stage .np-clip", (e) => { const r = e.getBoundingClientRect(); return { w: r.width, ratio: r.width / r.height }; });
check(box.w > 300 && Math.abs(box.ratio - 16 / 9) < 0.05, `téléphone : vidéo 16:9 dans la scène (${box.w.toFixed(0)} px)`);
if (clipFile) {
  await page.evaluate(() => audio.play());
  await page.waitForSelector(".np-clip.live", { timeout: 8000 });
  await page.waitForFunction(() => getComputedStyle(document.querySelector(".np-stage .np-art")).opacity === "0", null, { timeout: 3000 });  // fondu de .6 s
  check(true, "téléphone : la pochette s'efface derrière l'image");
}
await page.click('#np.mobile [data-np="clip"]');
await page.waitForFunction(() => state.npTab === "art", null, { timeout: 3000 });
check(await page.evaluate(() => store.get("sona.clip") === null), "téléphone : le bouton quitte le clip");
check(!(await page.$(".np-clip")) && await page.waitForFunction(() => getComputedStyle(document.querySelector(".np-stage .np-art")).opacity === "1", null, { timeout: 3000 }).then(() => true), "téléphone : la pochette est de retour");
await page.click('#np.mobile [data-np="clip"]');
await page.waitForFunction(() => state.npTab === "clip", null, { timeout: 3000 });
check(true, "téléphone : le bouton rouvre le clip");

await browser.close();
closeServer();
if (errors.length) { console.error(errors.join("\n")); process.exit(1); }
console.log("clips : ok");
