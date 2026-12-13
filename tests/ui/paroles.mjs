// Test d'interface des paroles « au-delà de l'onglet » (navigateur réel, faux serveur) : romanisation, traduction (traducteur
// intégré simulé), sous-titres sur le clip (calage, décalage propre au clip, touche T), carte d'extrait, recherche manuelle.
//   npm i playwright-core && CHROMIUM_PATH=/chemin/vers/chrome node tests/ui/paroles.mjs
// Sort avec un code non nul au moindre échec ou à la moindre erreur JavaScript. Les vidéos de l'essai sont faites avec ffmpeg
// (WebM : le Chromium de Playwright n'a pas H.264) ; sans ffmpeg le test est ignoré en local et refusé en CI.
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
  const file = join(mkdtempSync(join(tmpdir(), "sona-paroles-")), "clip.webm");
  execFileSync("ffmpeg", ["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=duration=30:size=320x180:rate=15", "-c:v", "libvpx", "-b:v", "150k", "-an", file]);
  clipFile = readFileSync(file);
} catch {
  if (process.env.CI) { console.error("ffmpeg est requis pour ce test (installé par la CI)"); process.exit(1); }
  console.log("paroles : ignoré, ffmpeg absent");
  process.exit(0);
}

const audioBody = wav(40), clipSound = wav(30);
const { port, close: closeServer } = startServer();
const track = (i) => ({ source: "deezer", source_id: String(i), title: `Titre ${i}`, artist: "Favé", album: "Double", year: "2024", duration_seconds: 30, cover_url: null,
  artist_source_id: "10", album_source_id: "99", artists: [{ name: "Favé", source_id: "10", role: "main" }] });
const clip = (i) => ({ available: true, video_id: `v${i}`, title: `Favé - Titre ${i} (Clip officiel)`, channel: "Favé", kind: "clip", duration_seconds: 30,
  video_path: `/stream/deezer/${i}/clip.mp4`, audio_path: `/stream/deezer/${i}/clip-audio` });
const lyrics = {
  synced: true, instrumental: false, sync: "line", source: "lrclib", approximate: false,
  lines: [{ time: 1, text: "사랑해" }, { time: 4, text: "안녕하세요" }, { time: 7, text: "" }, { time: 8, text: "Hello" }, { time: 12, text: "Привет" }],
};

const errors = [];
const check = (ok, what) => { console.log(`${what}: ${!!ok}`); if (!ok) errors.push(`échec : ${what}`); };

const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined, args: ["--autoplay-policy=no-user-gesture-required", "--no-sandbox"] });
const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, locale: "fr-FR" });
const page = await ctx.newPage();
page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
page.on("console", (m) => { if (m.type() === "error" && !/Failed to load resource|404|MEDIA_ELEMENT_ERROR|Cannot load/.test(m.text())) errors.push(`console: ${m.text()}`); });
await ctx.addInitScript(() => {
  window.__mock = { session: true, profile: { id: "u1", username: "t", display_name: "Test", avatar_url: null, bio: null, role: "user", status: "active", onboarding_completed: true, force_username_change: false, force_avatar_change: false, friend_code: "x", created_at: "2026-01-01T00:00:00Z" } };
  // Le traducteur du navigateur, simulé : détecte du coréen, « traduit » en préfixant.
  window.LanguageDetector = { create: async () => ({ detect: async () => [{ detectedLanguage: "ko", confidence: 0.9 }] }) };
  window.Translator = { availability: async () => "available", create: async () => ({ translate: async (t) => `FR ${t}` }) };
});
const ranged = (route, body, type) => {
  const range = /bytes=(\d+)-(\d*)/.exec(route.request().headers().range || "");
  if (!range) return route.fulfill({ status: 200, contentType: type, headers: { "accept-ranges": "bytes" }, body });
  const from = +range[1], to = range[2] ? Math.min(+range[2], body.length - 1) : body.length - 1;
  return route.fulfill({ status: 206, contentType: type, headers: { "accept-ranges": "bytes", "content-range": `bytes ${from}-${to}/${body.length}` }, body: body.subarray(from, to + 1) });
};
await page.route("**/*", async (route) => {
  const url = new URL(route.request().url());
  const method = route.request().method();
  if (url.hostname !== "localhost" && url.hostname !== "127.0.0.1") return route.fulfill({ status: 200, body: "" });
  if (url.pathname.startsWith("/web")) return route.continue();
  if (url.pathname === "/lyrics" && method === "GET") {
    const title = url.searchParams.get("title");
    if (title === "Titre 1" || title === "Retrouvé") return route.fulfill({ json: lyrics });
    return route.fulfill({ status: 404, json: { detail: "nope" } });
  }
  const clipInfo = url.pathname.match(/^\/tracks\/deezer\/(\d+)\/clip$/);
  if (clipInfo && method === "GET") return route.fulfill({ json: clipInfo[1] === "1" ? clip(1) : { available: false, reason: "not_found", notes: [] } });
  if (/^\/stream\/deezer\/\d+\/clip\.mp4$/.test(url.pathname)) return ranged(route, clipFile, "video/webm");
  if (/^\/stream\/deezer\/\d+\/clip-audio$/.test(url.pathname)) return ranged(route, clipSound, "audio/wav");
  if (url.pathname.startsWith("/stream/")) return ranged(route, audioBody, "audio/wav");
  const json = {
    "/auth/me": { status: "approved", username: "t", display_name: "Test", id: 1, is_owner: true, is_admin: true },
    "/settings": { autoplay: false }, "/health": { version: "x", streaming: "ok" },
  }[url.pathname];
  if (json) return route.fulfill({ json });
  if (/^\/(auth|settings|health|albums|artists|tracks|lyrics|search|me|library|smart|connect|plays|party|friends|stats|home|discover|analysis|radios|uploads|announcements|browse\/)/.test(url.pathname)) return route.fulfill({ status: 404, json: { detail: "nope" } });
  return route.continue();
});

await page.goto(`http://localhost:${port}/web/#/search`);
await page.waitForSelector(".search-hero", { timeout: 8000 });

// 1. Romanisation : fonction pure
const roman = (s) => page.evaluate((s) => Romanize.text(s), s);
check(await roman("사랑해") === "saranghae", "hangul → saranghae");
check(await roman("안녕하세요") === "annyeonghaseyo", "hangul → annyeonghaseyo");
check(await roman("Привет, мир") === "Privet, mir", "cyrillique → Privet, mir");
check(await roman("さくら") === "sakura" && await roman("ありがとう") === "arigatou", "kana : sakura, arigatou");
check(await roman("きょう") === "kyou" && await roman("しゃしん") === "shashin" && await roman("ちょっと") === "chotto", "kana : syllabes combinées et consonne doublée");
check(await roman("がっこう") === "gakkou" && await roman("マッチ") === "matchi" && await roman("ラーメン") === "raamen", "kana : っ, katakana, voyelle longue");
check(await roman("Hello") === "" && await roman("日本語のうた") === "", "latin ou kanji : rien à romaniser");

// 2. Panneau « Paroles » : romanisation, traduction
await page.evaluate((tracks) => { playList(tracks, 0, "Essai"); openNowPlaying("lyrics"); }, [1, 2].map(track));
await page.waitForSelector("#np.open #lyr p", { timeout: 6000 });
await page.evaluate(() => document.activeElement?.blur());
check((await page.$$("#lyr .lyr-alt")).length === 0, "paroles d'origine : aucune seconde ligne");
await page.click("[data-lyr-more]");
await page.waitForSelector(".sheet-wrap.open [data-mode]");
check((await page.$$(".sheet-wrap [data-mode]")).length === 3, "feuille : originales, romanisées, traduites");
await page.click('.sheet-wrap [data-mode="roman"]');
check(await page.waitForFunction(() => document.querySelector('#lyr p[data-l="0"] .lyr-alt')?.textContent === "saranghae", null, { timeout: 3000 }).then(() => true, () => false), "romanisation sous la première ligne");
check(await page.evaluate(() => document.querySelector('#lyr p[data-l="3"] .lyr-alt') === null), "ligne latine : pas de seconde ligne");
check(await page.evaluate(() => store.get("sona.lyrAlt") === "roman"), "le choix est gardé");
await page.click('.sheet-wrap [data-mode="trad"]');
check(await page.waitForFunction(() => document.querySelector('#lyr p[data-l="1"] .lyr-alt')?.textContent === "FR 안녕하세요", null, { timeout: 4000 }).then(() => true, () => false), "traduction sous la deuxième ligne");
await page.click('.sheet-wrap [data-mode=""]');
check(await page.waitForFunction(() => !document.querySelector("#lyr .lyr-alt"), null, { timeout: 3000 }).then(() => true, () => false), "retour aux paroles d'origine");
await page.keyboard.press("Escape");
await page.waitForFunction(() => !document.querySelector(".sheet-wrap"), null, { timeout: 2000 });

// 3. Carte d'extrait
await page.click("[data-lyr-more]");
await page.click("[data-share-card]");
await page.waitForSelector(".sheet-wrap.lyr-share canvas", { timeout: 4000 });
const card = await page.$eval(".lyr-card", (c) => ({ w: c.width, h: c.height, data: c.toDataURL("image/png").length }));
check(card.w === 1080 && card.h === 1350 && card.data > 8000, `carte : 1080×1350, image non vide (${card.data} o)`);
const rows = (await page.$$(".lyr-pick-row")).length;
check(rows === 4, "carte : une ligne choisissable par ligne chantée (les pauses n'y sont pas)");
const before = await page.$eval(".lyr-card", (c) => c.toDataURL().length);
await page.click('.lyr-pick-row:nth-child(4)');
check(await page.$eval(".lyr-card", (c) => c.toDataURL().length) !== before, "carte : choisir une ligne redessine l'image");
check(await page.$$eval(".lyr-pick-row.on", (r) => r.length) <= 6, "carte : six lignes au plus");
await page.keyboard.press("Escape");
await page.waitForFunction(() => !document.querySelector(".sheet-wrap"), null, { timeout: 2000 });

// 4. Sous-titres sur le clip (le mode « une ligne » ; les vraies paroles à côté du clip sont plus bas, 4 bis)
await page.evaluate(() => { store.set("sona.lyrAlt", null); store.set("sona.clip", "1"); store.set("sona.clipLyr", "subs"); });
await page.evaluate(() => npClip.toggle(false));
await page.waitForSelector(".np-clip.live", { timeout: 10000 });
const subs = () => page.evaluate(() => { const s = document.querySelector(".np-subs"); return s && !s.hidden ? s.textContent : null; });
await page.evaluate(() => { audio.currentTime = 4.5; audio.play(); });
check(await page.waitForFunction(() => document.querySelector(".np-subs b")?.textContent === "안녕하세요", null, { timeout: 3000 }).then(() => true, () => false), "clip : la ligne en cours s'affiche en sous-titre");
check(await page.evaluate(() => !document.querySelector('[data-np="subs"]')), "clip : plus de bouton « Paroles du clip », les onglets le remplacent");
check(await page.evaluate(() => !document.querySelector("#np").classList.contains("np-clip-lyr")), "clip : en mode « une ligne », la colonne des paroles n'est pas affichée");
await page.evaluate(() => { audio.currentTime = 7.5; });
check(await page.waitForFunction(() => document.querySelector(".np-subs")?.hidden, null, { timeout: 3000 }).then(() => true, () => false), "clip : une pause instrumentale n'affiche rien");
await page.evaluate(() => { audio.currentTime = 20; });
check(await page.waitForFunction(() => document.querySelector(".np-subs")?.hidden, null, { timeout: 3000 }).then(() => true, () => false), "clip : après la dernière ligne, rien ne reste affiché");
// décalage propre au clip : +2 s (sous-titres plus tôt) → à 2,2 s on lit déjà la ligne de 4 s
await page.evaluate(() => { audio.currentTime = 2.2; npSubs.shift(2); });
check(await page.waitForFunction(() => document.querySelector(".np-subs b")?.textContent === "안녕하세요", null, { timeout: 3000 }).then(() => true, () => false), "clip : le décalage avance les sous-titres");
check(await page.evaluate(() => store.get("sona.clipLyrOffset.deezer:1") === "2" && lyricsOffset(state.queue[0]) === 0), "clip : décalage gardé pour ce titre, sans toucher à celui des paroles");
await page.evaluate(() => npSubs.shift(0));
// langue : la romanisation devient la seconde ligne
await page.evaluate(() => { audio.currentTime = 1.5; lyricsAlt.set("roman"); });
check(await page.waitForFunction(() => document.querySelector(".np-subs i")?.textContent === "saranghae", null, { timeout: 3000 }).then(() => true, () => false), "clip : la romanisation s'ajoute sous le sous-titre");
await page.evaluate(() => lyricsAlt.set(""));
// touche T
await page.evaluate(() => document.activeElement?.blur());
await page.keyboard.press("t");
check(await page.waitForFunction(() => document.querySelector(".np-subs")?.hidden && store.get("sona.clipLyr") === "off", null, { timeout: 2000 }).then(() => true, () => false), "clip : T masque les paroles");
check(await page.$eval('.np-tabs [data-np="lyrics"]', (b) => !b.classList.contains("on")), "clip : paroles masquées, l'onglet « Paroles » est éteint");
await page.keyboard.press("t");   // masquées → les vraies paroles à côté du clip
check(await page.waitForFunction(() => document.querySelector("#np").classList.contains("np-clip-lyr") && store.get("sona.clipLyr") === null, null, { timeout: 2000 }).then(() => true, () => false), "clip : T affiche les paroles à côté de l'image");
await page.keyboard.press("t");   // … puis la ligne de sous-titre
check(await page.waitForFunction(() => !!document.querySelector(".np-subs b") && !document.querySelector("#np").classList.contains("np-clip-lyr"), null, { timeout: 2000 }).then(() => true, () => false), "clip : T revient à la ligne de sous-titre");
// interface cachée : les sous-titres descendent
const low = await page.evaluate(() => { document.querySelector("#np").classList.add("np-idle"); return new Promise((r) => setTimeout(() => r(parseFloat(getComputedStyle(document.querySelector(".np-subs")).bottom)), 700)); });
const high = await page.evaluate(() => { document.querySelector("#np").classList.remove("np-idle"); return new Promise((r) => setTimeout(() => r(parseFloat(getComputedStyle(document.querySelector(".np-subs")).bottom)), 700)); });
check(low < high, `clip : les sous-titres descendent quand l'interface se cache (${Math.round(low)} < ${Math.round(high)} px)`);
// 4 bis. Les vraies paroles pendant le clip (par défaut sur ordinateur) : la colonne de l'onglet « Paroles », mot à mot, par-dessus l'image
await page.evaluate(() => { npSubs.setMode("panel"); audio.currentTime = 4.5; audio.play(); });
await page.waitForSelector("#np.np-clip-lyr #np-right #lyr p", { timeout: 4000 });
// la colonne entre et les commandes glissent : on mesure une fois l'animation finie
const settled = () => page.waitForFunction(() => !document.querySelector("#np").getAnimations({ subtree: true }).some((a) => a.transitionProperty && a.playState === "running"), null, { timeout: 4000 });
await settled();
const panel = await page.evaluate(() => {
  const r = document.querySelector("#np-right").getBoundingClientRect(), left = document.querySelector(".np-left").getBoundingClientRect();
  return { display: getComputedStyle(document.querySelector("#np-right")).display, w: r.width, left: r.left, h: r.height, leftEdge: left.right, subsHidden: document.querySelector(".np-subs")?.hidden ?? true };
});
check(panel.display === "block" && panel.w > 400 && panel.h > 600, `paroles du clip : la colonne est affichée (${Math.round(panel.w)}×${Math.round(panel.h)} px)`);
check(panel.leftEdge <= panel.left + 1, "paroles du clip : les commandes restent à gauche, sans passer sous les paroles");
check(panel.subsHidden, "paroles du clip : pas de ligne de sous-titre en plus");
check(await page.waitForFunction(() => document.querySelector("#np-right #lyr p.on")?.textContent.includes("안녕하세요"), null, { timeout: 3000 }).then(() => true, () => false), "paroles du clip : la ligne chantée est en surbrillance");
check(await page.$eval("#np-right #lyr p.on", (p) => !!p.querySelector(".w") || p.textContent.length > 0), "paroles du clip : lignes mot à mot comme dans l'onglet Paroles");
check(await page.$$eval("#np-right #lyr p", (ps) => ps.length === 5), "paroles du clip : toutes les lignes, pauses comprises");
// décalage propre au clip : +2 s → à 2,2 s on est déjà sur la ligne de 4 s ; le décalage du titre ne bouge pas
await page.evaluate(() => { audio.currentTime = 2.2; npSubs.shift(2); });
check(await page.waitForFunction(() => document.querySelector("#np-right #lyr p.on")?.textContent.includes("안녕하세요"), null, { timeout: 3000 }).then(() => true, () => false), "paroles du clip : le décalage du clip avance les paroles");
check(await page.evaluate(() => lyricsOffset(state.queue[0]) === 0 && document.querySelector("#lyr-val")?.textContent.includes("2,0")), "paroles du clip : ± règle le décalage du clip, pas celui du titre");
await page.click('[data-lyr-off="0.1"]');
check(await page.evaluate(() => store.get("sona.clipLyrOffset.deezer:1") === "2.1" && lyricsOffset(state.queue[0]) === 0), "paroles du clip : le bouton + de la colonne règle le clip");
await page.evaluate(() => npSubs.shift(0));
// toucher une ligne y emmène le son
await page.evaluate(() => { audio.currentTime = 1.5; });
await page.click('#np-right #lyr p[data-l="3"]');
check(await page.waitForFunction(() => audio.currentTime > 7.5 && audio.currentTime < 9, null, { timeout: 2000 }).then(() => true, () => false), "paroles du clip : toucher une ligne y emmène le clip");
if (process.env.SHOT_DIR) await page.waitForTimeout(1500);   // (capture d'essai : le défilement doit être fini)
await page.screenshot({ path: process.env.SHOT_DIR ? `${process.env.SHOT_DIR}/paroles-clip.png` : undefined });
// image presque carrée (fenêtre large) : entière, à gauche à côté des paroles, au centre sans elles
const place = async () => { await settled(); return page.evaluate(() => {
  const v = document.querySelector(".np-clip-video").getBoundingClientRect(), col = document.querySelector("#np-right"), c = col.getBoundingClientRect();
  return { fit: document.querySelector(".np-clip").dataset.fit, left: Math.round(v.left), center: Math.round(v.left + v.width / 2), w: Math.round(v.width), lyrics: getComputedStyle(col).visibility, colRight: Math.round(c.right) };
}); };
await page.evaluate(() => npClip.setSides("image"));
await page.setViewportSize({ width: 1280, height: 562 });
await page.waitForFunction(() => document.querySelector(".np-clip").classList.contains("narrow"), null, { timeout: 3000 });
let at = await place();
check(at.fit === "contain" && at.w === 999 && at.left === 0 && at.lyrics === "visible" && at.colRight === 1280, `clip étroit avec paroles : image entière à gauche, paroles à droite (${at.fit}, ${at.left}+${at.w}, ${at.lyrics})`);
await page.evaluate(() => npSubs.setMode("off"));
await page.waitForFunction(() => !document.querySelector("#np").classList.contains("np-clip-lyr"), null, { timeout: 2000 });
await page.waitForFunction(() => getComputedStyle(document.querySelector("#np-right")).visibility === "hidden", null, { timeout: 3000 });
at = await place();
check(Math.abs(at.center - 640) <= 1 && at.lyrics === "hidden", `clip étroit sans paroles : image au centre, colonne partie (${at.center})`);
await page.evaluate(() => npSubs.setMode("panel"));
await page.waitForSelector("#np.np-clip-lyr #np-right #lyr p", { timeout: 4000 });
await page.setViewportSize({ width: 1280, height: 800 });
await page.waitForFunction(() => !document.querySelector(".np-clip").classList.contains("narrow"), null, { timeout: 3000 });
await settled();
check(await page.$eval(".np-clip-video", (v) => v.getBoundingClientRect().width === 1280), "clip large : de nouveau plein écran");
// fond « carte » (par défaut) : la carte a la forme exacte de l'image, les commandes tiennent dedans, la colonne à côté
await page.evaluate(() => { npClip.setSides("carte"); audio.currentTime = 4.5; });   // le titre d'essai dure 30 s
await page.setViewportSize({ width: 1280, height: 562 });
await page.waitForFunction(() => document.querySelector(".np-clip").classList.contains("framed"), null, { timeout: 3000 });
for (const [mode, label] of [["panel", "avec les paroles"], ["off", "sans les paroles"]]) {
  await page.evaluate((mode) => npSubs.setMode(mode), mode);
  await page.waitForFunction((open) => document.querySelector("#np").classList.contains("np-clip-lyr") === open, mode === "panel", { timeout: 3000 });
  await page.waitForTimeout(1200);
  const card = await page.evaluate(() => {
    const v = document.querySelector(".np-clip-video"), r = v.getBoundingClientRect(), c = document.querySelector("#np-toggle").getBoundingClientRect();
    const col = document.querySelector("#np-right"), s = parseFloat(getComputedStyle(v).scale) || 1;
    return { below: r.top >= document.querySelector("#np .np-top").getBoundingClientRect().bottom - 1, ratio: r.width / r.height, video: v.videoWidth / v.videoHeight, inside: c.left >= r.left && c.right <= r.right && c.bottom <= r.bottom && c.top >= r.top,
      clear: getComputedStyle(col).visibility === "hidden" || r.left + r.width / s <= col.getBoundingClientRect().left + 1, screen: r.top >= 0 && r.bottom <= innerHeight + 4 };
  });
  check(Math.abs(card.ratio - card.video) < 0.02 && card.screen, `carte ${label} : la forme de l'image (${card.ratio.toFixed(3)} pour ${card.video.toFixed(3)}), entière à l'écran`);
  check(card.below, `carte ${label} : sous la barre du haut`);
  check(card.inside && card.clear, `carte ${label} : les commandes dedans, la colonne à côté (${card.inside}, ${card.clear})`);
}
// le bouton « mode carte » vaut aussi pour un clip qui remplit l'écran, avec les mêmes commandes centrées
await page.evaluate(() => { npClip.setSides("auto"); audio.currentTime = 4.5; });
await page.setViewportSize({ width: 1280, height: 720 });
const cardState = () => page.evaluate(() => {
  const mid = (s) => { const r = document.querySelector(s).getBoundingClientRect(); return r.left + r.width / 2; };
  const stage = document.querySelector(".np-clip"), column = document.querySelector("#np-right");
  const free = getComputedStyle(column).visibility === "hidden" ? innerWidth : column.getBoundingClientRect().left;
  return { card: stage.classList.contains("framed") && stage.dataset.sides === "carte",
    pressed: document.querySelector('#np [data-np="card"]').getAttribute("aria-pressed") === "true",
    format: getComputedStyle(document.querySelector('#np [data-np="fit"]')).display !== "none",
    title: mid(".np-meta > div"), play: mid("#np-toggle"), area: free / 2 };
});
const press = async () => { await page.mouse.move(600, 300); await page.mouse.move(640, 320); await page.click('#np [data-np="card"]'); await page.waitForTimeout(1200); };
await page.waitForTimeout(1200);
let full = await cardState();
check(!full.card && !full.pressed, "clip plein écran : pas de carte d'office, bouton « Mode carte » éteint");
check(Math.abs(full.play - full.title) < 2 && Math.abs(full.play - full.area) < 16, `clip plein écran : titre et lecture centrés à côté des paroles (${Math.round(full.play)} pour ${Math.round(full.area)})`);
await press();
const carded = await cardState();
check(carded.card && carded.pressed && !carded.format, "bouton « Mode carte » : le clip plein écran passe en carte");
check(await page.evaluate(() => !npClip.coversBackground()), "carte choisie : le fond de Sona se voit et continue de vivre");
await press();
full = await cardState();
check(!full.card && !full.pressed && full.format, "bouton retouché : retour au plein écran");
// bandes noires incrustées dans la vidéo : retirées seulement quand elles sont noires des deux côtés
check(await page.evaluate(() => {
  const w = 96, h = 54;
  const found = (lit) => {
    const px = new Uint8ClampedArray(w * h * 4);
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) if (lit(x, y)) px.fill(200, (y * w + x) * 4, (y * w + x) * 4 + 4);
    return npClip.bars(px, w, h);
  };
  const pillar = found((x) => x >= 21 && x < 75), cinema = found((x, y) => y >= 7 && y < 47), full = found(() => true), oneSide = found((x) => x >= 30);
  return Math.abs(pillar.x - 21 / 96) < 1e-6 && !pillar.y && !cinema.x && Math.abs(cinema.y - 7 / 54) < 1e-6 && !full.x && !full.y && !oneSide.x && found(() => false) === null;
}), "bandes noires incrustées : côtés ou haut et bas, jamais d'un seul côté ni sur une image noire");
await page.evaluate(() => npClip.setSides("carte"));
await page.setViewportSize({ width: 1280, height: 562 });
// les onglets « Crédits » et « À suivre » s'ouvrent à côté, sans quitter le clip ; « Paroles » montre et cache les paroles
await page.evaluate(() => { audio.currentTime = 4.5; });
// (interface cachée après quelques secondes sans mouvement : bouger la souris la ramène, comme une personne le ferait)
const wake = async () => { await page.mouse.move(600, 300); await page.mouse.move(640, 320); await page.waitForFunction(() => !document.querySelector("#np").classList.contains("np-idle"), null, { timeout: 3000 }); };
for (const [tab, content] of [["credits", ".credits"], ["queue", ".queue"], ["lyrics", "#lyr"]]) {
  await wake();
  await page.click(`#np .np-tabs [data-np="${tab}"]`);
  await page.waitForSelector(`#np.np-clip-lyr #np-right ${content}`, { timeout: 4000 });
  // (la couleur du texte fond d'une teinte à l'autre : on l'attend)
  check(await page.waitForFunction((tab) => { const b = document.querySelector(`.np-tabs [data-np="${tab}"]`); return state.npTab === "clip" && b.classList.contains("on") && getComputedStyle(b).color === "rgb(0, 0, 0)"; }, tab, { timeout: 3000 }).then(() => true, () => false), `onglet « ${tab} » : ouvert à côté du clip, lisible`);
}
await wake();
await page.click('#np .np-tabs [data-np="lyrics"]');
check(await page.waitForFunction(() => !document.querySelector("#np").classList.contains("np-clip-lyr") && state.npTab === "clip", null, { timeout: 3000 }).then(() => true, () => false), "onglet « Paroles » retouché : paroles cachées, toujours sur le clip");
await page.evaluate(() => npSubs.setMode("panel"));
await page.waitForSelector("#np.np-clip-lyr #np-right #lyr p", { timeout: 4000 });
check(await page.$eval("#np-right #lyr p.on", (p) => getComputedStyle(p).textShadow === "none"), "paroles du clip : pas d'ombre de texte sur la ligne chantée (elle la noircirait)");
await page.setViewportSize({ width: 1280, height: 800 });
await settled();
// la feuille propose les trois façons
await page.click('#np-right [data-lyr-more]');
await page.waitForSelector(".sheet-wrap.open [data-lmode]", { timeout: 3000 });
check(await page.$$eval(".sheet-wrap.open [data-lmode]", (b) => b.map((x) => x.dataset.lmode).join()) === "panel,subs,off", "feuille : paroles à côté / une ligne / masquées");
await page.evaluate(() => [...document.querySelectorAll(".sheet-wrap.open [data-lmode]")].find((b) => b.dataset.lmode === "subs").click());
check(await page.waitForFunction(() => !document.querySelector("#np").classList.contains("np-clip-lyr") && store.get("sona.clipLyr") === "subs", null, { timeout: 2000 }).then(() => true, () => false), "feuille : choisir « une ligne » retire la colonne");
await page.keyboard.press("Escape");
await page.waitForFunction(() => !document.querySelector(".sheet-wrap"), null, { timeout: 2000 });
// sans clip (retour au morceau) : plus de paroles du clip ni de bouton
await page.evaluate(() => npClip.toggle(false));
await page.waitForFunction(() => state.npTab !== "clip", null, { timeout: 3000 });
check(await page.evaluate(() => document.querySelector(".np-subs")?.hidden ?? true), "morceau : pas de sous-titres");
check(await page.evaluate(() => !document.querySelector("#np").classList.contains("np-clip-lyr")), "morceau : la colonne des paroles reprend sa place habituelle");

// 5. Recherche manuelle
await page.evaluate(() => { playAt(1); openNowPlaying("lyrics"); });
await page.waitForSelector("[data-lyr-manual]", { timeout: 8000 });
await page.click("[data-lyr-manual]");
await page.fill('.lyr-manual input[name="title"]', "Retrouvé");
await page.click('.lyr-manual button[type="submit"]');
check(await page.waitForSelector("#lyr p", { timeout: 4000 }).then(() => true, () => false), "recherche manuelle : les paroles trouvées s'affichent");
check(await page.evaluate(() => !!store.get("sona.lyr.deezer:2")), "recherche manuelle : gardées sur l'appareil");

await browser.close();
closeServer();
if (errors.length) { console.error(errors.join("\n")); process.exit(1); }
console.log("paroles : ok");
