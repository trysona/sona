// Noël dans l'app Windows : Sonami reste en haut de l'accueil quand on défile, et rien ne dessine plus de 30 fois par seconde.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { routeApi, startServer } from "./support.mjs";

const { chromium } = createRequire(import.meta.url)("playwright-core");
const { port, close } = startServer();
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined, args: ["--no-sandbox"] });
const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
await ctx.addInitScript(() => {
  window.__mock = { session: true };
  const known = { openExternal() {}, onDeepLink() {}, server: "", platform: "win32" };
  window.sonaDesktop = new Proxy(known, { get: (o, k) => (k in o ? o[k] : () => Promise.resolve({})) });
  window.__dessins = 0;
  const put = CanvasRenderingContext2D.prototype.putImageData;
  CanvasRenderingContext2D.prototype.putImageData = function (...a) { if (this.canvas.className.includes("v3-sonami")) window.__dessins++; return put.apply(this, a); };
});
const tracks = Array.from({ length: 30 }, (_, i) => ({ source: "deezer", source_id: String(i), title: `Titre ${i}`, artist: "Artiste", cover_url: "/icons/icon-192.png", duration_seconds: 200 }));
await routeApi(ctx, { music: {
  "/me": { id: 1, username: "t", display_name: "Test" },
  "/home/mixes": [1, 2, 3].map((i) => ({ id: `m${i}`, title: `Mix ${i}`, covers: ["/icons/icon-192.png"], tracks })),
  "/plays/recent": tracks, "/releases": tracks.map((t) => ({ ...t, kind: "album" })),
} });
const page = await ctx.newPage();
const errors = [];
page.on("pageerror", (e) => errors.push(e.message));
await page.goto(`http://localhost:${port}/web/?hiver#/home`);
await page.waitForSelector("#content > canvas.v3-sonami.in-page", { timeout: 10000 });
await page.waitForSelector("canvas.hv-neige");

const top = () => page.$eval("canvas.v3-sonami", (c) => Math.round(c.getBoundingClientRect().top));
assert.equal(await top(), 0);
const before = await page.evaluate(() => window.__dessins);
await page.waitForTimeout(2000);
const drawn = (await page.evaluate(() => window.__dessins)) - before;
assert.ok(drawn > 0 && drawn <= 72, `${drawn} dessins en 2 s`);

// On défile : elle part avec le haut de la page, et ne se dessine plus une fois hors de vue.
await page.$eval("#content", (c) => { c.scrollTop = 500; });
assert.equal(await top(), -(await page.$eval("#content", (c) => c.scrollTop)));
await page.waitForTimeout(300);
const hidden = await page.evaluate(() => window.__dessins);
await page.waitForTimeout(500);
assert.equal(await page.evaluate(() => window.__dessins), hidden);

// Ailleurs, elle se range dans le menu ; de retour sur l'accueil, elle reprend sa place.
await page.evaluate(() => { location.hash = "#/search"; });
await page.waitForSelector("#sb .sb-link.holds", { state: "attached", timeout: 8000 });
assert.equal(await page.$$eval("canvas.v3-sonami", (all) => all.length), 1);
await page.evaluate(() => { location.hash = "#/home"; });
await page.waitForSelector("#content > canvas.v3-sonami.in-page", { timeout: 10000 });
assert.equal(await page.$$eval("canvas.v3-sonami", (all) => all.length), 1);

// Le fond des albums apparaît toujours, mais ne dérive plus.
assert.deepEqual(await page.evaluate(() => { const d = document.createElement("div"); d.className = "v3-back"; document.querySelector(".app").append(d); const s = getComputedStyle(d).animationPlayState; d.remove(); return s; }), "running, paused");

// PC à la peine : la neige s'arrête d'elle-même, l'accueil garde son décor et Sonami.
await page.evaluate(() => { const vrai = requestAnimationFrame; window.requestAnimationFrame = (f) => setTimeout(() => vrai(f), 40); });
await page.waitForFunction(() => hiver.niveau === 2 && document.querySelector("canvas.hv-neige").hidden, null, { timeout: 40000 });
assert.ok(await page.$(".v3-hero .hv-decor"));
assert.equal(await page.$eval("canvas.v3-sonami", (c) => c.hidden), false);
assert.deepEqual(errors, []);

await browser.close();
close();
console.log("hiver : ok");
