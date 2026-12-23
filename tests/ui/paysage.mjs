// Test d'interface du téléphone couché (navigateur réel, faux serveur) : il garde l'interface du téléphone (onglets,
// mini-lecteur), le lecteur tient entier à l'écran avec les commandes à droite, les commandes ne bougent pas quand on
// ouvre les paroles, tourner le téléphone ne redessine rien ; une petite fenêtre d'ordinateur garde l'interface d'ordinateur.
//   npm i playwright-core && CHROMIUM_PATH=/chemin/vers/chrome node tests/ui/paysage.mjs
// Sort avec un code non nul au moindre échec ou à la moindre erreur JavaScript.
import { createRequire } from "node:module";
const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require("playwright")); } catch { ({ chromium } = require("playwright-core")); }
import { startServer, routeApi } from "./support.mjs";

const { port, close: closeServer } = startServer();
const errors = [];
const check = (ok, what) => { console.log(`${what}: ${!!ok}`); if (!ok) errors.push(`échec : ${what}`); };
const track = (i) => ({ source: "deezer", source_id: String(i), title: `Un titre assez long pour passer à la ligne ${i}`, artist: "Favé", album: "Double", year: "2024",
  duration_seconds: 60, cover_url: null, artist_source_id: "10", album_source_id: "99", artists: [{ name: "Favé", source_id: "10", role: "main" }] });
const lyrics = { synced: true, instrumental: false, source: "x", language: "fr", lines: Array.from({ length: 20 }, (_, i) => ({ time: i * 3, text: `Ligne ${i}` })) };

const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined, args: ["--autoplay-policy=no-user-gesture-required", "--no-sandbox"] });

async function open(viewport, phone = true) {
  const ctx = await browser.newContext({ viewport, ...(phone ? { isMobile: true, hasTouch: true } : {}) });
  await ctx.addInitScript(() => { window.__mock = { session: true }; });
  await routeApi(ctx, { music: { "/auth/me": { status: "approved", username: "t", display_name: "Test", id: 1 }, "/lyrics": lyrics } });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
  await page.goto(`http://localhost:${port}/web/?source=pwa#/search`);
  await page.waitForSelector(".search-hero", { timeout: 8000 });
  await page.evaluate((tracks) => playList(tracks, 0, "Essai"), [1, 2, 3].map(track));
  await page.waitForTimeout(500);
  return { ctx, page };
}
const box = (page, sel) => page.evaluate((s) => { const e = document.querySelector(s); if (!e || !e.offsetWidth) return null; const r = e.getBoundingClientRect(); return { x: r.x, y: r.y, r: r.right, b: r.bottom, w: r.width, h: r.height }; }, sel);

for (const [width, height] of [[852, 393], [932, 430], [740, 360], [667, 320]]) {
  const size = `${width}×${height}`;
  const { ctx, page } = await open({ width, height });
  const inside = (r) => r && r.x >= -1 && r.y >= -1 && r.r <= width + 1 && r.b <= height + 1;

  const tabs = await box(page, ".tabbar"), mini = await box(page, ".mp-inner");
  check(inside(tabs) && tabs.h > tabs.w * 2 && tabs.x < 40, `${size} : les onglets sont en colonne à gauche`);
  check(!(await box(page, ".topbar")) && !(await box(page, "#sb")), `${size} : ni barre ni menu d'ordinateur`);
  check(inside(mini) && mini.x >= tabs.r, `${size} : le mini-lecteur est à côté des onglets`);
  check((await box(page, ".search-hero")).x >= tabs.r, `${size} : la page ne passe pas sous les onglets`);
  check(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${size} : rien ne déborde sur le côté`);

  await page.evaluate(() => openNowPlaying("art"));
  await page.waitForTimeout(700);
  const art = await box(page, "#np .np-stage"), play = await box(page, "#np-toggle");
  const parts = await Promise.all([".np-grab", ".np-from", ".np-meta", ".np-progress", ".np-transport", ".np-bottom"].map((s) => box(page, `#np ${s}`)));
  check(inside(art) && parts.every((p) => inside(p) && p.x >= art.r), `${size} : pochette à gauche, toutes les commandes à droite et visibles`);
  check(parts.slice(1).every((p, i) => i === 0 || p.y >= parts[i].b - 1), `${size} : les commandes ne se chevauchent pas`);

  await page.evaluate(() => openNowPlaying("lyrics"));
  await page.waitForSelector("#np-right #lyr p");
  const panel = await box(page, "#np-right"), play2 = await box(page, "#np-toggle");
  check(inside(panel) && panel.h > height * 0.75 && panel.r <= (await box(page, "#np .np-transport")).x, `${size} : les paroles prennent toute la hauteur, à gauche`);
  check(Math.abs(play.y - play2.y) < 2, `${size} : le bouton lecture reste à la même hauteur`);

  await page.evaluate(() => { document.querySelector("#np-right").dataset.garde = "1"; });
  await page.setViewportSize({ width: height, height: width });
  await page.waitForTimeout(300);
  check(await page.evaluate(() => document.querySelector("#np-right")?.dataset.garde === "1" && document.querySelector("#np").classList.contains("mobile")), `${size} : tourner le téléphone ne redessine pas le lecteur`);
  await ctx.close();
}

{
  const { ctx, page } = await open({ width: 900, height: 420 }, false);
  check((await box(page, ".topbar")) && !(await box(page, ".tabbar")), "petite fenêtre d'ordinateur : l'interface d'ordinateur reste");
  await ctx.close();
}

// Debout comme couché : quitter « Appareils » (sans avoir piloté d'appareil) ouvre bien la page suivante.
for (const viewport of [{ width: 390, height: 844 }, { width: 852, height: 393 }]) {
  const { ctx, page } = await open(viewport);
  await page.evaluate(() => { location.hash = "#/devices"; });
  await page.waitForSelector("#devices-root");
  await page.waitForTimeout(100);
  await page.evaluate(() => { location.hash = "#/search"; });
  check(await page.waitForSelector(".search-hero", { timeout: 3000 }).then(() => true, () => false), `${viewport.width}×${viewport.height} : on peut quitter la page Appareils`);
  await ctx.close();
}

// Pages dont l'en-tête porte des boutons : rien ne passe sous « Appareils » et « Réglages », en haut à droite.
for (const viewport of [{ width: 852, height: 393 }, { width: 667, height: 320 }]) {
  const { ctx, page } = await open(viewport);
  for (const [hash, head] of [["#/home", ".home-head"], ["#/friends", ".friends-head"], ["#/party", ".page-title"]]) {
    await page.evaluate((h) => { location.hash = h; }, hash);
    await page.waitForSelector(`#content ${head}`);
    await page.waitForTimeout(150);
    const under = await page.evaluate(() => {
      const tops = [...document.querySelectorAll(".mh-btn")].map((b) => b.getBoundingClientRect());
      return [...document.querySelectorAll("#content :is(button, a, input)")].filter((e) => {
        const r = e.getBoundingClientRect();
        return r.width && tops.some((t) => r.left < t.right && r.right > t.left && r.top < t.bottom && r.bottom > t.top);
      }).map((e) => e.textContent.trim());
    });
    check(!under.length, `${viewport.width}×${viewport.height} ${hash} : rien sous les boutons du haut (${under.join(", ")})`);
  }
  await ctx.close();
}

await browser.close();
closeServer();
if (errors.length) { console.error(errors.join("\n")); process.exit(1); }
console.log("OK");
