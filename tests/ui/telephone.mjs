// Test d'interface du site sur téléphone (navigateur réel, faux serveur) : onglets, accueil, nouveautés, radio, bibliothèque,
// fiches plein cadre, feuille du compte ; l'ordinateur garde ses pages.
//   npm i playwright-core && CHROMIUM_PATH=/chemin/vers/chrome node tests/ui/telephone.mjs
// Sort avec un code non nul au moindre échec ou à la moindre erreur JavaScript.
import { createRequire } from "node:module";
const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require("playwright")); } catch { ({ chromium } = require("playwright-core")); }
import { startServer, routeApi } from "./support.mjs";

const { port, close: closeServer } = startServer();
const errors = [];
const check = (ok, what) => { console.log(`${what}: ${!!ok}`); if (!ok) errors.push(`échec : ${what}`); };

const track = (i) => ({ source: "deezer", source_id: String(i), title: `Titre ${i}`, artist: `Artiste ${i % 5}`, album: `Album ${i}`, year: "2026", duration_seconds: 60, cover_url: `/icons/icon-192.png?${i}`,
  artist_source_id: String(10 + (i % 5)), album_source_id: String(100 + i), artists: [{ name: `Artiste ${i % 5}`, source_id: String(10 + (i % 5)), role: "main" }] });
const tracks = Array.from({ length: 30 }, (_, i) => track(i + 1));
const selection = { source: "deezer", source_id: "1109890291", title: "Top France", artist: "Deezer", track_count: 30, duration_seconds: 1800, cover_url: null, tracks };
const album = { source: "deezer", source_id: "101", title: "Album 1", artist: "Artiste 1", artist_source_id: "11", year: "2026", cover_url: "/icons/icon-512.png", track_count: 3, duration_seconds: 180, tracks: tracks.slice(0, 3) };
const music = {
  "/auth/me": { status: "approved", username: "alice", display_name: "Alice", id: 1 },
  "/plays/recent": tracks.slice(0, 12).map((t, i) => ({ ...t, track: t, played_at: new Date(Date.now() - i * 6e5).toISOString() })),
  "/releases": [{ source: "deezer", source_id: "501", title: "Sortie", artist: "Artiste 1", cover_url: null, kind: "Album" }],
  "/home/mixes": [{ id: "m1", title: "Mix 1", subtitle: "Pour toi", covers: [], tracks: tracks.slice(0, 5) }],
  "/exclusives": { tracks: [] }, "/clips/home": { sections: [] }, "/releases/upcoming": [], "/smart/forgotten": [],
  "/browse/radios": [{ title: "Rap", radios: [{ id: "39021", title: "Rap français", picture_url: "" }] }],
  "/radios/38225/tracks": tracks.slice(10, 20), "/radios/39021/tracks": tracks.slice(20, 30),
  "/me/playlists": [{ id: 5, name: "Ma playlist", covers: [], cover_url: null, track_count: 2, updated_at: "2026-12-01T00:00:00Z", import_status: "done", is_owner: true, can_edit: true }],
  "/albums/deezer/101": album, "/albums/deezer/101/versions": [],
};

const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined, args: ["--autoplay-policy=no-user-gesture-required", "--no-sandbox"] });
async function open(options, hash = "#/home") {
  const ctx = await browser.newContext(options);
  await ctx.addInitScript(() => { window.__mock = { session: true, profile: undefined }; delete window.__mock.profile; });
  const calls = [];
  // Toutes les sélections et radios d'artiste rendent les mêmes titres.
  const any = new Proxy(music, { get: (all, key) => all[key] ?? (/^\/playlists\/deezer\//.test(key) ? selection : /^\/artists\/deezer\/\d+\/radio$/.test(key) ? tracks : undefined) });
  await routeApi(ctx, { music: any, calls });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
  await page.goto(`http://localhost:${port}/web/?source=pwa${hash}`);
  return { ctx, page, calls };
}
const text = (page, sel) => page.locator(sel).first().innerText();
/** La page a fini de glisser. */
const still = async (page) => { await page.waitForTimeout(100); await page.waitForFunction(() => !document.querySelector("#content .page")?.getAnimations().some((a) => a.playState === "running"), null, { timeout: 4000 }); };
const goTo = async (page, hash, sel) => { await page.evaluate((h) => { location.hash = h; }, hash); await page.waitForSelector(sel, { timeout: 6000 }); await still(page); };
const fits = (page) => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth && document.querySelector("#content").scrollWidth <= document.querySelector("#content").clientWidth + 1);

{
  const { ctx, page, calls } = await open({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true });
  await page.waitForSelector(".ph-top");
  await page.waitForSelector(".ph-poster");

  // Onglets : quatre à gauche, la recherche à part, à droite.
  const tabs = await page.$$eval(".tabbar [data-tab]", (all) => all.map((b) => b.dataset.tab));
  check(tabs.join() === "home,new,radio,library,search", `onglets : ${tabs.join(", ")}`);
  check((await text(page, ".page-title")) === "Accueil", "l'accueil porte son nom");
  check(await fits(page), "accueil : rien ne déborde sur le côté");
  check((await page.locator('.ph-poster[href^="#/album/"]').count()) >= 2 && (await page.locator('.ph-poster[data-station="discovery"]').count()) === 1, "« Pour toi » : albums et stations en grandes cartes");

  // Chaque onglet ouvre sa page et s'allume.
  for (const [tab, title] of [["new", "Nouveautés"], ["radio", "Radio"], ["library", "Bibliothèque"]]) {
    await page.click(`.tabbar [data-tab="${tab}"]`);
    await page.waitForFunction((t) => document.querySelector("#content .page-title")?.textContent === t, title, { timeout: 6000 }).catch(() => {});
    await still(page);
    check((await text(page, "#content .page-title")) === title && (await page.locator(`.tabbar [data-tab="${tab}"][aria-current="page"]`).count()) === 1, `onglet ${title}`);
    check(await fits(page), `${title} : rien ne déborde sur le côté`);
  }
  check((await page.locator(".ph-list a").count()) === 8, "bibliothèque : ses huit rubriques");
  check(/Ma playlist/.test(await page.locator("#content").innerText()), "bibliothèque : ajouts récents");

  // Nouveautés : « Titres du moment » glisse, son titre ouvre la page, un titre se lance.
  await goTo(page, "#/new", ".ph-song");
  check(await page.$eval(".ph-songs", (e) => e.scrollWidth > e.clientWidth * 1.5), "« Titres du moment » défile de côté");
  await page.locator(".ph-song").nth(1).locator("span").first().tap();
  await page.waitForTimeout(500);
  check((await page.evaluate(() => state.queue[state.index]?.title)) === "Titre 2", "toucher un titre le lance");
  check(!/deezer/i.test(await page.locator("#content").innerText()), "le nom de la source n'apparaît nulle part");
  const heading = page.locator(".ph-head a", { hasText: "Titres du moment" });
  await heading.scrollIntoViewIfNeeded(); await heading.tap();
  await page.waitForSelector(".ph-hero");
  check((await page.evaluate(() => location.hash)).includes("1109890291"), "toucher « Titres du moment » ouvre la page");

  // Fiche : pochette au centre (le plein cadre est réservé aux applications), sous les boutons du haut, « ⋯ » avec l'épingle ; le retour revient.
  await goTo(page, "#/album/deezer/101", ".ph-hero .ph-art img");
  const hero = await page.$eval(".ph-art", (e) => { const r = e.getBoundingClientRect(); return [r.left, 390 - r.right, r.top - document.querySelector("#mhead").getBoundingClientRect().bottom]; });
  check(hero[0] > 40 && Math.abs(hero[0] - hero[1]) < 1 && hero[2] >= 0 && !(await page.locator(".ph-hero video").count()), `fiche : la pochette est au centre, jamais en plein cadre (${hero.map(Math.round)})`);
  check(await fits(page), "fiche : rien ne déborde sur le côté");
  await page.click('#mhead [data-ph="extras"]');
  await page.waitForSelector(".sheet");
  check(/Épingler dans la bibliothèque/.test(await page.locator(".sheet").innerText()), "fiche : « ⋯ » propose d'épingler");
  await page.locator(".sheet button", { hasText: "Épingler" }).click();
  await goTo(page, "#/library", ".ph-pins a");
  check(/Album 1/.test(await text(page, ".ph-pins")), "l'album épinglé est en haut de la bibliothèque");

  // Radio : une station se lance.
  await goTo(page, "#/radio", ".ph-poster");
  const station = page.locator('[data-station="focus"]').first();
  await station.scrollIntoViewIfNeeded(); await station.tap();
  await page.waitForFunction(() => +state.queue[state.index]?.source_id >= 11, null, { timeout: 5000 }).catch(() => {});
  check(calls.some((c) => c.path === "/radios/38225/tracks") && (await page.evaluate(() => state.queue.length)) > 5, "une station se lance");

  // Ancienne adresse des radios, genre, compte.
  await goTo(page, "#/radios", ".ph-live");
  check((await text(page, ".page-title")) === "Radio", "l'ancienne adresse des radios mène à la nouvelle page");
  await goTo(page, "#/genre/rapfr", ".ph-station");
  check(await fits(page), "genre : rien ne déborde sur le côté");
  await goTo(page, "#/home", ".ph-me");
  await page.click(".ph-me");
  await page.waitForSelector(".ph-account");
  await page.waitForTimeout(350);
  await page.locator(".ph-account a", { hasText: "Réglages" }).click();
  await page.waitForTimeout(500);
  check((await page.evaluate(() => location.hash)) === "#/settings" && !(await page.locator(".ph-account").count()), "compte : une rubrique s'ouvre et referme la feuille");
  await ctx.close();
}

// Ordinateur : ses pages, son menu, rien du téléphone.
{
  const { ctx, page } = await open({ viewport: { width: 1280, height: 800 } });
  await page.waitForSelector(".home-head");
  check((await page.locator(".ph-top, .ph-poster, .ph-hero").count()) === 0 && (await page.locator("#sb").isVisible()), "ordinateur : l'accueil ne change pas");
  await goTo(page, "#/album/deezer/101", ".tracks");
  check((await page.locator(".ph-hero").count()) === 0, "ordinateur : la fiche d'album ne change pas");
  await ctx.close();
}

await browser.close();
closeServer();
if (errors.length) { console.error(errors.join("\n")); process.exit(1); }
console.log("OK");
