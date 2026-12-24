// Test d'interface de la diffusion sur un écran (navigateur réel, faux serveur, faux écran) : association, départ à la même
// seconde, commandes, suivi de l'écran, file synchronisée, rechargement, écran fermé, retour ici, téléphone.
//   npm i playwright-core && CHROMIUM_PATH=/chemin/vers/chrome node tests/ui/diffusion.mjs   (CAPTURES=dossier : images)
// Sort avec un code non nul au moindre échec ou à la moindre erreur JavaScript.
import { createRequire } from "node:module";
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
const audioBody = wav(60);
const { port, close: closeServer } = startServer();
const track = (i) => ({ source: "deezer", source_id: String(i), title: `Titre ${i}`, artist: "Favé", album: "Double", year: "2024", duration_seconds: 60, cover_url: null,
  artist_source_id: "10", album_source_id: "99", artists: [{ name: "Favé", source_id: "10", role: "main" }] });
const album = { source: "deezer", source_id: "99", title: "Double", artist: "Favé", artist_source_id: "10", year: "2024", cover_url: null, track_count: 6, duration_seconds: 360, tracks: [1, 2, 3, 4, 5, 6].map(track) };

const errors = [];
const check = (ok, what) => { console.log(`${what}: ${!!ok}`); if (!ok) errors.push(`échec : ${what}`); };

// Le faux écran, tel que le serveur le raconte.
const tv = { screens: [], queue: [], at: 0, state: "idle", pos: 0, since: 0, volume: 40, open: true, ad: false, calls: [], failPlay: "", foreign: false };
const tvPos = () => tv.pos + (tv.state === "playing" && !tv.ad ? (Date.now() - tv.since) / 1000 : 0);
const setPos = (p) => { tv.pos = p; tv.since = Date.now(); };
const tvState = () => {
  const t = tv.foreign ? null : tv.queue[tv.at];
  return { connected: tv.open, state: tv.ad ? "buffering" : tv.state, position: Math.min(60, tvPos()), duration: t ? 60 : 0, video_id: tv.foreign ? "zzzzzzzzzzz" : t ? `video${t.source_id}` : null,
    track: t ? { source: t.source, source_id: t.source_id } : null, volume: tv.volume, screen: tv.open, ad: tv.ad, ad_skippable: tv.ad, next: !!t && tv.at + 1 < tv.queue.length };
};
function tvRoute(method, path, body) {
  if (path === "/tv") return { json: tv.screens };
  if (path === "/tv/pair") {
    tv.calls.push(["pair", body.code]);
    if (body.code !== "123456789012") return { status: 400, json: { detail: "Code refusé par YouTube : vérifie-le." } };
    tv.screens = [{ screen_id: "ps5", name: "PS5 du salon", linked_at: "2026-12-24" }];
    return { json: { screen_id: "ps5", name: "PS5 du salon" } };
  }
  const what = path.split("/")[3];
  if (what === "state") return { json: tvState() };
  tv.calls.push([what || method, body?.action || body?.tracks?.map((t) => t.source_id).join(), body?.position ?? body?.seconds ?? body?.volume]);
  if (what === "play") {
    if (tv.failPlay || !tv.open) return { status: 502, json: { detail: tv.failPlay || "L'écran ne répond pas : ouvre l'appli YouTube sur la TV / PS5." } };
    Object.assign(tv, { queue: body.tracks, at: 0, state: "playing", foreign: false }); setPos(body.position || 0);
  } else if (what === "queue") tv.queue = [...tv.queue.slice(0, tv.at + 1), ...body.tracks];
  else if (what === "control") {
    const a = body.action;
    if (a === "pause") { setPos(tvPos()); tv.state = "paused"; }
    if (a === "play") { setPos(tvPos()); tv.state = "playing"; }
    if (a === "seek") setPos(body.seconds);
    if (a === "volume") tv.volume = body.volume;
    if (a === "next") { tv.at++; setPos(0); }
    if (a === "skip_ad") { tv.ad = false; tv.since = Date.now(); }
    if (a === "stop") Object.assign(tv, { queue: [], at: 0, state: "idle" });
  }
  return { json: { ok: true } };
}

const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined, args: ["--autoplay-policy=no-user-gesture-required", "--no-sandbox"] });
async function open(viewport, mobile = false) {
  const ctx = await browser.newContext({ viewport, ...(mobile ? { hasTouch: true, isMobile: true } : {}) });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`pageerror: ${e.message} ${(e.stack || "").split("\n")[1] || ""}`));
  page.on("console", (m) => { if (m.type() === "error" && !/Failed to load resource|404|MEDIA_ELEMENT_ERROR|Cannot load/.test(m.text())) errors.push(`console: ${m.text()}`); });
  await ctx.addInitScript(() => { window.__mock = { session: true, profile: { id: "u1", username: "t", display_name: "Test", avatar_url: null, bio: null, role: "user", status: "active", onboarding_completed: true, force_username_change: false, force_avatar_change: false, friend_code: "abc", created_at: "2026-01-01T00:00:00Z" } }; });
  await page.route("**/*", async (route) => {
    const req = route.request(), url = new URL(req.url());
    if (url.hostname !== "localhost") return route.fulfill({ status: 200, body: "" });
    if (url.pathname.startsWith("/web")) return route.continue();
    if (url.pathname === "/tv" || url.pathname.startsWith("/tv/")) return route.fulfill(tvRoute(req.method(), url.pathname, req.postDataJSON()));
    if (url.pathname.startsWith("/stream/")) {
      const range = /bytes=(\d+)-(\d*)/.exec(req.headers().range || "");
      const from = range ? +range[1] : 0, to = range?.[2] ? +range[2] : audioBody.length - 1;
      return route.fulfill({ status: range ? 206 : 200, contentType: "audio/wav", headers: { "accept-ranges": "bytes", ...(range ? { "content-range": `bytes ${from}-${to}/${audioBody.length}` } : {}) }, body: audioBody.subarray(from, to + 1) });
    }
    const json = {
      "/auth/me": { status: "approved", username: "t", display_name: "Test", id: 1 }, "/settings": { autoplay: false }, "/health": { version: "x", streaming: "ok" },
      "/albums/deezer/99": album, "/connect/saved": [],
      "/lyrics": { synced: true, instrumental: false, lines: [{ time: 0, text: "Ligne un" }, { time: 30, text: "Ligne deux" }] },
    }[url.pathname];
    if (json) return route.fulfill({ json });
    if (req.resourceType() === "fetch") return route.fulfill({ status: 404, json: { detail: "rien" } });
    return route.continue();
  });
  return page;
}
const last = (what) => tv.calls.filter((c) => c[0] === what).at(-1);
const until = async (fn, ms = 6000) => { for (const end = Date.now() + ms; Date.now() < end; await new Promise((r) => setTimeout(r, 50))) if (await fn()) return true; return false; };
const shot = (page, name) => process.env.CAPTURES && page.screenshot({ path: `${process.env.CAPTURES}/${name}.png` });

const page = await open({ width: 1280, height: 800 });
await page.goto(`http://localhost:${port}/web/#/album/deezer/99`);
await page.waitForSelector(".tracks .tr");
await page.click(".tracks .tr[data-i='0']");
await page.waitForFunction(() => !audio.paused && audio.readyState >= 2);
await page.evaluate(() => { audio.currentTime = 20; });

// Association : code refusé, corrigé sur place, puis accepté.
await page.evaluate(() => openCast());
await page.click("[data-pair]");
await page.fill(".ask input", "1111 2222 3333");
await page.click(".ask [type=submit]");
await page.waitForSelector(".sheet-wrap.open:not(.closing) .muted:has-text('Code refusé')");
check(await page.inputValue(".sheet-wrap:not(.closing) .ask input") === "1111 2222 3333", "code refusé : la saisie se rouvre avec le code tapé");
await page.fill(".sheet-wrap:not(.closing) .ask input", "1234 5678 9012");
await page.click(".sheet-wrap:not(.closing) .ask [type=submit]");
await page.waitForSelector("[data-screen=ps5]");

// Écran fermé : on le dit, et la musique continue ici.
tv.open = false;
await page.click("[data-screen=ps5]");
await page.waitForSelector(".toast.show:has-text('ne répond pas')");
check(await page.evaluate(() => !cast.screen && !audio.paused), "écran fermé : la musique continue ici");
tv.open = true;

// Départ à la même seconde, avec la suite.
await page.click("[data-screen=ps5]");
await page.waitForSelector("#cast-remote");
check(last("play")[1] === "1,2,3,4,5,6" && last("play")[2] >= 20 && last("play")[2] < 40, "la musique passe sur l'écran à la même seconde, avec la suite");
check(await page.evaluate(() => audio.paused), "le son s'arrête ici");
check(await until(() => page.evaluate(() => document.querySelector("[data-cr-status]")?.textContent === "Lecture")), "la télécommande dit « Lecture »");
await shot(page, "feuille-ordinateur");

// Pause puis lecture depuis la même touche (elle restait figée après un premier appui).
await page.click('[data-cr="toggle"]');
check(await until(() => tv.state === "paused"), "pause");
await page.click('[data-cr="toggle"]');
check(await until(() => tv.state === "playing"), "lecture, avec la même touche");
await page.evaluate(() => { const v = document.querySelector("#cr-vol"); v.value = 70; v.dispatchEvent(new Event("input", { bubbles: true })); v.dispatchEvent(new Event("change", { bubbles: true })); });
check(await until(() => tv.volume === 70), "volume de l'écran");
tv.ad = true;
await page.waitForSelector('[data-cr="skip_ad"]:visible');
await page.click('[data-cr="skip_ad"]');
check(await until(() => !tv.ad), "publicité passée");
await page.keyboard.press("Escape");

// La barre pilote l'écran.
check(await page.$eval(".lcd .meta .a", (e) => /Sur PS5 du salon/.test(e.textContent)), "la barre dit où ça joue");
await page.click('#topbar [data-act="next"]');
check(await until(() => tv.at === 1) && last("control")[1] === "next", "suivant : l'écran enchaîne sans recharger");
check(await until(() => page.evaluate(() => state.index === 1 && !cast.waiting)), "le titre affiché suit");
setPos(12);
await until(() => page.evaluate(() => castNow().position > 11));
await page.click('#topbar [data-act="prev"]');
check(await until(() => last("control")[1] === "seek" && last("control")[2] === 0), "précédent après 3 s : retour au début");

// L'écran avance tout seul, puis la file change.
tv.at = 2; setPos(0);
check(await until(() => page.evaluate(() => state.index === 2)), "l'écran avance : Sona suit");
await page.evaluate((t) => playNext(t), track(42));
check(await until(() => last("queue")?.[1] === "42,4,5,6"), "« lire ensuite » arrive sur l'écran");

// Un titre lancé dans Sona part sur l'écran, pas ici.
await page.evaluate(() => { location.hash = "#/album/deezer/99"; });
await page.waitForSelector(".tracks .tr[data-i='4']");
await page.click(".tracks .tr[data-i='4']");
check(await until(() => last("play")[1] === "5,6") && await page.evaluate(() => audio.paused), "un titre lancé part sur l'écran, rien ne joue ici");

// Quelqu'un lance autre chose sur la TV, puis lecture : la musique revient.
await until(() => page.evaluate(() => !cast.waiting));
setPos(25); await until(() => page.evaluate(() => cast.from >= 25));
tv.foreign = true;
check(await until(() => page.evaluate(() => castStatus() === "Autre vidéo")), "autre vidéo sur l'écran : signalée");
await page.click('#topbar [data-act="toggle"]');
check(await until(() => !tv.foreign && last("play")[1] === "5,6" && last("play")[2] >= 25), "lecture : le titre reprend où il en était");

// Page « Appareils » : télécommande complète, paroles calées sur l'écran.
await page.evaluate(() => { location.hash = "#/devices"; });
await page.waitForSelector(".dev-remote .df-lyrics p");
check(await page.$eval(".dev-remote", (e) => /PS5 du salon/.test(e.textContent) && /Arrêter la diffusion/.test(e.textContent)), "page Appareils : télécommande de l'écran");
setPos(40);
check(await until(() => page.evaluate(() => document.querySelector(".df-lyrics p.on")?.textContent === "Ligne deux")), "paroles calées sur l'écran");
await shot(page, "appareils-ordinateur");

// Rechargement : la télécommande revient, rien n'est renvoyé à l'écran.
const plays = tv.calls.filter((c) => c[0] === "play").length;
await page.reload();
check(await until(() => page.evaluate(() => typeof cast !== "undefined" && cast.screen?.screen_id === "ps5" && castNow().position >= 40)), "rechargement : la diffusion est reprise");
check(tv.calls.filter((c) => c[0] === "play").length === plays && await page.evaluate(() => audio.paused), "rechargement : la lecture n'est pas relancée");

// Fin d'un titre avec « répéter ».
await page.evaluate(() => castCommand("repeat"));
check(await until(() => last("queue")?.[1] === ""), "répéter : l'écran n'enchaîne plus");
setPos(56);
await until(() => page.evaluate(() => cast.ending));
tv.state = "ended"; setPos(60);
check(await until(() => tv.state === "playing" && last("play")[1] === "5"), "répéter : le titre repart");
await page.evaluate(() => castCommand("repeat"));

// Écran éteint en route.
tv.open = false;
check(await until(() => page.evaluate(() => castStatus() === "Écran fermé")), "écran éteint : signalé");
tv.open = true;
await page.evaluate(() => castPoll());

// « Écouter ici » : même titre, même seconde, écran arrêté.
setPos(33); tv.state = "playing";
await until(() => page.evaluate(() => castOurs() && castNow().position >= 33));
await page.evaluate(() => openCast());
await page.click('[data-cr="here"]');
check(await until(() => page.evaluate(() => !cast.screen && !audio.paused && audio.currentTime >= 33)), "écouter ici : même titre, même seconde");
check(last("control")[1] === "stop", "écouter ici : l'écran s'arrête");

// Fin de la diffusion sans reprendre ici : le lecteur est prêt sur le bon titre.
await page.evaluate(() => castStart({ screen_id: "ps5", name: "PS5 du salon" }));
await until(() => page.evaluate(() => castOurs()));
await page.evaluate(() => castCommand("next"));
await until(() => page.evaluate(() => castOurs() && !cast.waiting));
await page.evaluate(() => castEnd());
check(await page.evaluate(() => audio.paused && audio.src.includes(`/${state.queue[state.index].source_id}?`)), "diffusion arrêtée : prêt ici sur le bon titre");

// Musique lancée ici pendant une diffusion (autre chemin que la file) : un seul lecteur.
await page.evaluate(() => castStart({ screen_id: "ps5", name: "PS5 du salon" }));
await until(() => page.evaluate(() => castOurs()));
await page.evaluate(() => audio.play());
check(await until(() => page.evaluate(() => !cast.screen)) && last("control")[1] === "stop", "musique jouée ici : la diffusion s'arrête");

// Téléphone.
Object.assign(tv, { queue: [], at: 0, state: "idle" });
const phone = await open({ width: 390, height: 844 }, true);
await phone.goto(`http://localhost:${port}/web/#/album/deezer/99`);
await phone.waitForSelector(".tracks .tr, .tr");
await phone.evaluate((list) => { playList(list, 0, "Double"); }, album.tracks);
await phone.waitForFunction(() => !audio.paused);
await phone.evaluate(() => castStart({ screen_id: "ps5", name: "PS5 du salon" }));
await until(() => phone.evaluate(() => castOurs() && !cast.waiting));
check(await phone.$eval("#mp .a", (e) => /Sur PS5 du salon/.test(e.textContent)), "téléphone : le mini-lecteur dit où ça joue");
await phone.click('#mp [data-mp="toggle"]');
check(await until(() => tv.state === "paused"), "téléphone : pause depuis le mini-lecteur");
await phone.evaluate(() => openCast());
await phone.waitForSelector("#cast-remote");
await phone.waitForTimeout(500);
check(await phone.evaluate(() => document.querySelector(".sheet").scrollWidth <= innerWidth), "téléphone : la feuille tient dans l'écran");
await shot(phone, "feuille-telephone");

await browser.close();
closeServer();
if (errors.length) { console.error(errors.join("\n")); process.exit(1); }
console.log("diffusion : ok");
