// Test d'interface du lecteur plein écran (navigateur réel, faux serveur) : mode immersif (touche H, bouton, double
// clic : tout se cache, revient au moindre mouvement, jamais en pause, titre annoncé au changement de morceau,
// Échap en deux temps), raccourcis (flèches haut/bas = volume, M, N, P) et feuille d'aide « ? ».
//   npm i playwright-core && CHROMIUM_PATH=/chemin/vers/chrome node tests/ui/lecteur.mjs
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

const errors = [];
const ahead = [];   // titres annoncés d'avance au serveur
const out = (s) => console.log(s);
const check = (ok, what) => { out(`${what}: ${!!ok}`); if (!ok) errors.push(`échec : ${what}`); };

const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined, args: ["--autoplay-policy=no-user-gesture-required", "--no-sandbox"] });
const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
const page = await ctx.newPage();
page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
page.on("console", (m) => { if (m.type() === "error" && !/Failed to load resource|404|MEDIA_ELEMENT_ERROR|Cannot load/.test(m.text())) errors.push(`console: ${m.text()}`); });
await ctx.addInitScript(() => { window.__mock = { session: true, profile: { id: "u1", username: "t", display_name: "Test", avatar_url: null, bio: null, role: "user", status: "active", onboarding_completed: true, force_username_change: false, force_avatar_change: false, friend_code: "x", created_at: "2026-01-01T00:00:00Z" } }; });
const ranged = (route, body, type) => {
  const range = /bytes=(\d+)-(\d*)/.exec(route.request().headers().range || "");
  if (!range) return route.fulfill({ status: 200, contentType: type, headers: { "accept-ranges": "bytes" }, body });
  const from = +range[1], to = range[2] ? Math.min(+range[2], body.length - 1) : body.length - 1;
  return route.fulfill({ status: 206, contentType: type, headers: { "accept-ranges": "bytes", "content-range": `bytes ${from}-${to}/${body.length}` }, body: body.subarray(from, to + 1) });
};
await page.route("**/*", async (route) => {
  const url = new URL(route.request().url());
  if (url.hostname !== "localhost" && url.hostname !== "127.0.0.1") return route.fulfill({ status: 200, body: "" });
  if (url.pathname.startsWith("/web")) return route.continue();
  if (url.pathname === "/stream/ahead") { ahead.push(route.request().postDataJSON().tracks.map((t) => t.source_id)); return route.fulfill({ status: 202, body: "" }); }
  if (url.pathname.startsWith("/stream/")) return ranged(route, audioBody, "audio/wav");
  const json = {
    "/auth/me": { status: "approved", username: "t", display_name: "Test", id: 1, is_owner: false, is_admin: false },
    "/settings": { autoplay: false }, "/health": { version: "x", streaming: "ok" },
  }[url.pathname];
  if (json) return route.fulfill({ json });
  if (/^\/(auth|settings|health|albums|artists|tracks|lyrics|search|me|library|smart|connect|plays|party|friends|stats|home|discover|analysis|radios|uploads|announcements|browse\/)/.test(url.pathname)) return route.fulfill({ status: 404, json: { detail: "nope" } });
  return route.continue();
});

const hidden = () => page.evaluate(() => document.querySelector("#np").classList.contains("np-idle"));
const waitHidden = (want, ms = 5000) => page.waitForFunction((want) => document.querySelector("#np").classList.contains("np-idle") === want, want, { timeout: ms }).then(() => true, () => false);

await page.goto(`http://localhost:${port}/web/#/search`);
await page.waitForSelector(".search-hero", { timeout: 8000 });
await page.evaluate((tracks) => { playList(tracks, 0, "Essai"); openNowPlaying("lyrics"); }, [1, 2, 3].map(track));
await page.waitForSelector("#np.open", { timeout: 5000 });
const until = async (fn, ms = 8000) => { for (const end = Date.now() + ms; Date.now() < end;) { if (fn()) return true; await new Promise((r) => setTimeout(r, 50)); } return false; };
check(await until(() => ahead.some((a) => a.join() === "2,3")), "les titres suivants sont annoncés au serveur");
await page.evaluate((t) => { listenAhead([t]); listenAhead([t]); listenAhead([{ ...t, source: "upload" }]); }, track(2));
await page.waitForTimeout(600);
check(ahead.length === 1, "un titre déjà annoncé ne l'est pas deux fois");
await page.waitForFunction(() => !audio.paused && audio.currentTime > 0.3, null, { timeout: 6000 });
await page.evaluate(() => document.activeElement?.blur());   // la recherche garde le focus : les raccourcis l'ignorent alors, comme il se doit

// 1. Sans immersion, un lecteur classique ne cache rien
await page.mouse.move(400, 400);
await page.waitForTimeout(4600);
check(!(await hidden()), "lecteur classique : l'interface reste visible (pas d'immersion, pas de masquage)");

// 2. H : tout se cache tout de suite ; le bouton est allumé ; barre du haut, onglets et commandes à zéro
await page.keyboard.press("h");
check(await waitHidden(true, 1500), "H : l'interface se cache aussitôt");
// Ce qu'on VOIT : titre, barre, boutons (les enfants de .np-ctrl, qui n'a pas de boîte), onglets, barre du haut.
const faded = await page.waitForFunction(() => [".np-top", ".np-tabs", ".np-meta", ".np-progress", ".np-transport"].every((s) => { const e = document.querySelector(s); return !e || getComputedStyle(e).opacity === "0"; }), null, { timeout: 2500 }).then(() => true, () => false);
check(faded, "barre du haut, onglets, titre, barre de lecture et boutons sont effacés");
check(await page.evaluate(() => document.documentElement.classList.contains("np-hush")), "les boutons de la fenêtre s'effacent avec le lecteur");
check(await page.evaluate(() => getComputedStyle(document.querySelector("#np")).cursor === "none"), "le curseur disparaît");

// 3. un mouvement de souris le ramène, puis il se recache après ~3 s
await page.waitForTimeout(250);   // le geste qui a allumé l'immersion ne la défait pas
await page.mouse.move(300, 300); await page.mouse.move(340, 340);
check(await waitHidden(false, 1000), "mouvement de la souris : l'interface revient");
check(await page.$eval('#np [data-np="immersive"]', (b) => b.getAttribute("aria-pressed") === "true" && b.classList.contains("on")), "le bouton Immersif est allumé");
const t0 = Date.now();
check(await waitHidden(true, 6000), "sans mouvement : elle se recache");
const waited = Date.now() - t0;
check(waited > 2000 && waited < 4500, `délai de masquage ~3 s (${waited} ms)`);
// un faux mouvement (curseur qui disparaît : < 4 px) ne la ramène pas
await page.mouse.move(341, 341);
await page.waitForTimeout(250);
check(await hidden(), "un tremblement de moins de 4 px ne ramène rien");

// 4. changement de morceau pendant que tout est caché : le titre s'annonce, l'interface reste cachée
await page.evaluate(() => next());
await page.waitForFunction(() => state.index === 1, null, { timeout: 4000 });
await page.waitForSelector(".np-title-toast.show", { timeout: 3000 });
check((await page.$eval(".np-title-toast b", (e) => e.textContent)) === "Titre 2", "le titre du nouveau morceau s'annonce");
check(await hidden(), "l'interface reste cachée pendant l'annonce");
await page.waitForFunction(() => !document.querySelector(".np-title-toast.show"), null, { timeout: 6000 });
check(true, "l'annonce s'efface d'elle-même");

// 5. pause : l'interface revient et ne se cache jamais
await page.evaluate(() => audio.pause());
check(await waitHidden(false, 1000), "pause : l'interface revient");
await page.waitForTimeout(3600);
check(!(await hidden()), "en pause, elle reste visible");
await page.evaluate(() => audio.play());
check(await waitHidden(true, 6000), "la lecture reprend : elle se recache");

// 6. Échap en deux temps : d'abord l'immersion, puis le lecteur
await page.keyboard.press("Escape");
check(!(await page.evaluate(() => npCinema.immersive())) && await page.evaluate(() => state.npOpen), "Échap : sort de l'immersion, le lecteur reste ouvert");
check(!(await hidden()), "…et l'interface est là");
await page.keyboard.press("Escape");
check(await page.waitForFunction(() => !state.npOpen, null, { timeout: 2000 }).then(() => true, () => false), "Échap encore : le lecteur se ferme");

// 7. raccourcis : volume, muet, suivant, précédent
await page.evaluate(() => { openNowPlaying("lyrics"); setVolume(0.5); });
await page.keyboard.press("ArrowDown");
check(await page.evaluate(() => Math.abs(vol.level - 0.45) < 0.001), "↓ : volume −5 %");
await page.keyboard.press("Shift+ArrowUp");
check(await page.evaluate(() => Math.abs(vol.level - 0.55) < 0.001), "Maj + ↑ : volume +10 %");
await page.keyboard.press("m");
check(await page.evaluate(() => vol.level === 0 && audio.volume === 0), "M : muet");
await page.keyboard.press("m");
check(await page.evaluate(() => Math.abs(vol.level - 0.55) < 0.001), "M encore : le volume d'avant revient");
check(await page.evaluate(() => store.get("sona.level") === "0.55"), "le muet n'écrase pas le volume gardé");
await page.evaluate(() => { audio.currentTime = 0.5; });
await page.keyboard.press("n");
check(await page.waitForFunction(() => state.index === 2, null, { timeout: 3000 }).then(() => true, () => false), "N : titre suivant");
await page.keyboard.press("p");
check(await page.waitForFunction(() => state.index === 1, null, { timeout: 3000 }).then(() => true, () => false), "P : titre précédent");

// 8. double clic sur l'image : immersif ; sur un bouton : rien
await page.dblclick('#np [data-np="like"]');
check(!(await page.evaluate(() => npCinema.immersive())), "double clic sur un bouton : pas d'immersion");
await page.mouse.dblclick(640, 400);
check(await page.waitForFunction(() => npCinema.immersive(), null, { timeout: 1500 }).then(() => true, () => false), "double clic sur l'image : immersion");
await page.keyboard.press("h");
check(!(await page.evaluate(() => npCinema.immersive())), "H : retour");
await page.keyboard.press("Escape");

// 9. aide « ? » : rangée par familles
await page.keyboard.press("?");
await page.waitForSelector(".shortcuts", { timeout: 2000 });
check((await page.$$eval(".shortcuts .sc-group", (e) => e.length)) === 3, "aide : trois familles de raccourcis");
const keys = await page.$$eval(".shortcuts kbd", (e) => e.map((k) => k.textContent));
check(["H", "M", "N / P", "↑ / ↓"].every((k) => keys.includes(k)), "aide : H, M, N / P et ↑ / ↓ y sont");

// 10. réglages « Lecteur plein écran » : reflètent le stockage, le modifient, se réinitialisent
await page.keyboard.press("Escape");
await page.evaluate(() => { closeNowPlaying(); store.set("sona.ambient", "0"); store.set("sona.clipQuality", "480"); location.hash = "#/settings/playback"; });
await page.waitForSelector("#player-settings", { timeout: 6000 });
check(await page.$eval('[data-player="ambient"]', (i) => !i.checked), "réglages : l'ambiance coupée est reflétée");
check(await page.$eval('[data-player-q="480"]', (b) => b.classList.contains("on")), "réglages : la qualité 480p est celle choisie");
await page.click('label:has([data-player="subs"])');
check(await page.evaluate(() => npSubs.mode() === "off"), "réglages : paroles sur le clip coupées");
await page.click('[data-player-fit="cover"]');
check(await page.evaluate(() => store.get("sona.clipFit") === "cover"), "réglages : format de l'image");
await page.click('[data-player-q="720"]');
check(await page.evaluate(() => store.get("sona.clipQuality") === "720"), "réglages : qualité 720p");
await page.click("[data-player-reset]");
check(await page.evaluate(() => ["sona.ambient", "sona.clipSubs", "sona.clipFit", "sona.clipQuality", "sona.clip"].every((k) => store.get(k) === null)), "réglages : « Réinitialiser le lecteur » remet tout par défaut");
check(await page.$$eval("[data-player]", (l) => l.find((i) => i.dataset.player === "ambient").checked && !l.find((i) => i.dataset.player === "clip").checked), "réglages : les interrupteurs reviennent à leur valeur d'origine");

// 11. téléphone : une grande pochette qui n'arrive jamais en entier laisse la petite, au lieu d'une image coupée
{
  const phone = await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });
  const p = await phone.newPage();
  p.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
  await phone.addInitScript(() => { window.__mock = { session: true, profile: { id: "u1", username: "t", display_name: "Test", avatar_url: null, bio: null, role: "user", status: "active", onboarding_completed: true } }; });
  let release;
  const whole = new Promise((r) => (release = r));
  const png = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64");
  await p.route("**/*", async (route) => {
    const url = new URL(route.request().url());
    if (url.hostname === "images.test") { if (url.pathname.includes("1000x1000")) await whole; return route.fulfill({ status: 200, contentType: "image/png", body: png }).catch(() => {}); }
    if (url.hostname !== "localhost" && url.hostname !== "127.0.0.1") return route.fulfill({ status: 200, body: "" });
    if (url.pathname.startsWith("/web")) return route.continue();
    if (url.pathname.startsWith("/stream/")) return ranged(route, audioBody, "audio/wav");
    if (url.pathname === "/auth/me") return route.fulfill({ json: { status: "approved", username: "t", display_name: "Test", id: 1 } });
    return route.fulfill({ status: 404, json: { detail: "rien" } });
  });
  await p.goto(`http://localhost:${port}/web/#/search`);
  await p.waitForSelector(".search-hero", { timeout: 8000 });
  await p.evaluate((t) => { playList([t], 0, "Essai"); openNowPlaying("art"); }, { ...track(1), cover_url: "https://images.test/cover/abc/500x500-000000-80-0-0.jpg" });
  const src = () => p.$eval(".np-art", (i) => i.getAttribute("src"));
  await p.waitForFunction(() => document.querySelector(".np-art")?.naturalWidth > 0, null, { timeout: 5000 });
  await p.waitForTimeout(400);
  check((await src()).includes("/300x300"), "téléphone : la grande pochette n'est pas là, la petite s'affiche");
  release();
  await p.waitForFunction(() => document.querySelector(".np-art").getAttribute("src").includes("/1000x1000"), null, { timeout: 5000 }).catch(() => {});
  check((await src()).includes("/1000x1000"), "téléphone : arrivée en entier, la grande la remplace");
  await p.evaluate(() => renderNowPlaying());
  check((await src()).includes("/1000x1000"), "téléphone : pause ou lecture ne repasse pas par la petite");
  await phone.close();
}

await browser.close();
closeServer();
if (errors.length) { console.error(errors.join("\n")); process.exit(1); }
console.log("lecteur : ok");
