// Nouvel an : le compte à rebours sur l'accueil (ordinateur et téléphone), les dix dernières secondes, minuit, et rien les autres jours.
//   node tests/ui/nouvelan.mjs          (CHROMIUM_PATH facultatif)
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { routeApi, startServer } from "./support.mjs";

const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require("playwright")); } catch { ({ chromium } = require("playwright-core")); }
const { port, close } = startServer();
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined, args: ["--no-sandbox"] });
const tracks = Array.from({ length: 12 }, (_, i) => ({ source: "deezer", source_id: String(i), title: `Titre ${i}`, artist: "Artiste", cover_url: "/icons/icon-192.png", duration_seconds: 200 }));
const shot = (page, name) => process.env.SHOTS && page.screenshot({ path: `${process.env.SHOTS}/${name}.png` });
const errors = [];

async function open(date, phone, desktop = false) {
  const ctx = await browser.newContext(phone ? { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true } : { viewport: { width: 1280, height: 800 } });
  await ctx.addInitScript((app) => {
    window.__mock = { session: true };
    if (app) window.sonaDesktop = new Proxy({ openExternal() {}, onDeepLink() {}, server: "", platform: "win32" }, { get: (o, k) => (k in o ? o[k] : () => Promise.resolve({})) });
  }, desktop);
  await routeApi(ctx, { music: { "/me": { id: 1, username: "t", display_name: "Test" }, "/plays/recent": tracks, "/releases": tracks.map((t) => ({ ...t, kind: "album" })), "/home/mixes": [{ id: "m1", title: "Mix 1", covers: [], tracks }] } });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(e.message));
  await page.clock.install({ time: new Date(date) });
  await page.goto(`http://localhost:${port}/web/?source=pwa#/home`);
  return { page, ctx };
}
const title = "#content .v3-title, #content .ph-top .page-title, #content .home-head .page-title";

for (const [name, phone, desktop] of [["windows", false, true], ["navigateur", false, false], ["telephone", true, false]]) {
  const { page, ctx } = await open("2026-12-31T23:59:30", phone, desktop);
  await page.waitForFunction((sel) => /^(2027 dans )?0:[0-5]\d$/.test(document.querySelector(sel)?.textContent || ""), title, { timeout: 10000 });
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${name} : rien ne déborde`);
  await shot(page, `${name}-compte`);
  await page.clock.fastForward(24000);
  await page.waitForSelector("canvas.na-feux.devant", { timeout: 8000 });
  await shot(page, `${name}-dix`);
  await page.waitForFunction((sel) => document.querySelector(sel)?.textContent === "Bonne année.", title, { timeout: 15000 });
  await page.waitForTimeout(2500);
  await shot(page, `${name}-minuit`);
  assert.ok(await page.evaluate(() => fete.eclats.length + fete.fusees.length > 0), `${name} : le feu d'artifice part`);
  // Le feu ne prend jamais un toucher à l'app.
  assert.equal(await page.$eval("canvas.na-feux", (c) => getComputedStyle(c).pointerEvents), "none");
  await page.evaluate(() => { location.hash = "#/search"; });
  await page.waitForFunction(() => !/dans|année/.test(document.querySelector("#content h1")?.textContent || ""));
  await ctx.close();
}
{ // Le compte le plus long tient à côté du bouton du compte, même sur un petit téléphone.
  const { page, ctx } = await open("2026-12-31T10:00:00", true);
  await page.setViewportSize({ width: 320, height: 640 });
  await page.waitForFunction((sel) => /^2027 dans 1[34]:/.test(document.querySelector(sel)?.textContent || ""), title, { timeout: 10000 });
  const libre = await page.$eval(title, (h) => { h.style.fontFamily = "DejaVu Sans, sans-serif"; const r = document.createRange(); r.selectNodeContents(h); const t = r.getBoundingClientRect(); return h.nextElementSibling.getBoundingClientRect().left - t.right; });
  if (process.env.VOIR) console.log("place", libre); assert.ok(libre > 4, `place à droite du compte : ${libre}`);
  await ctx.close();
}
for (const date of ["2026-12-30T22:00:00", "2027-01-02T10:00:00"]) {
  const { page, ctx } = await open(date, true);
  await page.waitForSelector(".ph-top");
  await page.waitForTimeout(500);
  assert.equal(await page.$eval(title, (h) => h.textContent), "Accueil");
  assert.equal(await page.$("canvas.na-feux"), null);
  await ctx.close();
}
assert.deepEqual(errors, []);
await browser.close();
close();
console.log("nouvel an : ok");
