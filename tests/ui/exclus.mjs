// Page des exclus : artistes dont les titres sont rangés dans des albums, et artistes privés (réglage du propriétaire).
//   node tests/ui/exclus.mjs          (CHROMIUM_PATH facultatif)
import { createRequire } from "node:module";
import { startServer, routeApi } from "./support.mjs";

const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require("playwright")); } catch { ({ chromium } = require("playwright-core")); }

let failed = 0, total = 0;
const ok = (name, cond, detail = "") => { total++; if (!cond) { failed++; console.log(`FAIL ${name} — ${detail}`); } else console.log(`ok   ${name}`); };
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined, args: ["--no-sandbox"] });
const track = (id, title, artist, source, sid, extra = {}) => ({ source: "exclusive", source_id: id, title, artist, album: null, year: null, duration_seconds: 180, cover_url: null, artist_source: source, artist_source_id: sid, tag: "Exclu", exclusive: true, artists: [], quality: "MP3", lossless: false, versions: 1, ...extra });
const tracks = [track("z1", "Chambre noire", "Zecki", "exclusive", "zecki", { tag: null, album: "Disque" }), track("s1", "Libre", "Strano", "exclusive", "strano")];
const albumTracks = [track("a1", "Pression", "Ziak", "deezer", "9", { tag: null, album: "Essonne", track_number: 3 }), track("a2", "Détour", "Ziak", "deezer", "9", { tag: null, album: "Essonne", track_number: 5 })];

async function open(role, { viewport = { width: 1280, height: 800 }, hash = "#/exclusives", store = {}, list = tracks } = {}) {
  const srv = startServer();
  const ctx = await browser.newContext({ viewport });
  const errors = [], puts = [], calls = [];
  await ctx.addInitScript(({ role, store }) => {
    window.__mock = { session: true, profile: { id: "u1", username: "patron", role, status: "active", onboarding_completed: true, friend_code: "x", created_at: "2026-01-01T00:00:00Z" },
      users: [{ id: "00000000-0000-4000-8000-000000000002", username: "alice", is_guest: false }, { id: "u1", username: "patron" }] };
    for (const [k, v] of Object.entries(store)) if (!localStorage.getItem(k)) localStorage.setItem(k, v);
  }, { role, store });
  await routeApi(ctx, { calls, music: {
    "/exclusives": { tracks: list, album_tracks: albumTracks }, "/exclusives/status": { enabled: true, can_add: role === "admin" },
    "/exclusives/privacy": role === "admin" ? { artists: [{ source: "exclusive", source_id: "zecki", private: true, accounts: [] }] } : { __status: 403, __json: { detail: "non" } },
    "/artists/deezer/9": { source: "deezer", source_id: "9", name: "Ziak", picture_url: null }, "/artists/deezer/9/personas": { personas: [] },
    "/artists/deezer/9/exclusives": { tracks: [], album_tracks: albumTracks }, "/artists/deezer/9/top-tracks": [], "/artists/deezer/9/related": [], "/artists/deezer/9/albums": { albums: [], singles: [] },
  } });
  await ctx.route("**/exclusives/privacy/**", (r) => { puts.push({ path: new URL(r.request().url()).pathname, body: r.request().postDataJSON() }); return r.fulfill({ json: { private: true, accounts: 1 } }); });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto(`http://localhost:${srv.port}/web/?connexion${hash}`);
  return { page, errors, puts, calls, close: async () => { await ctx.close(); srv.close(); } };
}
const shot = (page, name) => process.env.SHOTS && page.screenshot({ path: `${process.env.SHOTS}/${name}.png` });

{
  const t = await open("user", { list: [tracks[1]] });
  await t.page.waitForSelector(".xa");
  const cards = await t.page.locator(".xa").allInnerTexts();
  const ziak = cards.find((c) => /Ziak/.test(c));
  ok("un artiste dont les titres sont dans un album est sur la page", !!ziak && /2 titres/.test(ziak), cards.join(" | "));
  ok("pas de réglage pour un compte ordinaire", !t.calls.some((c) => c.path === "/exclusives/privacy"));
  await t.page.locator(".xa", { hasText: "Ziak" }).click();
  await t.page.waitForSelector(".section.exclusives");
  // `innerText` ignore les lignes pas encore dessinées (content-visibility) : on attend la première.
  await t.page.waitForFunction(() => /Pression/.test(document.querySelector(".section.exclusives")?.innerText || ""), null, { timeout: 5000 }).catch(() => {});
  const body = await t.page.locator(".section.exclusives").innerText();
  ok("tous ses titres s'ouvrent depuis sa page", /Pression/.test(body) && /Détour/.test(body), body);
  ok("aucune erreur", !t.errors.length, t.errors.join(" / "));
  await t.close();
}
for (const [name, viewport] of [["bureau", { width: 1280, height: 800 }], ["telephone", { width: 390, height: 844 }]]) {
  const t = await open("admin", { viewport });
  await t.page.waitForSelector(".xa");
  ok(`propriétaire (${name}) : l'artiste privé est marqué`, /Privé/.test(await t.page.locator(".xa", { hasText: "Zecki" }).innerText()) && !/Privé/.test(await t.page.locator(".xa", { hasText: "Strano" }).innerText()));
  await t.page.locator(".xa", { hasText: "Zecki" }).click();
  // Téléphone : le bouton est rangé derrière « ⋯ », en haut à droite.
  if (name === "telephone") { await t.page.click('#mhead [data-ph="extras"]'); await t.page.locator(".sheet button", { hasText: /Privé|Qui peut voir/ }).click(); }
  else await t.page.click("[data-artist-privacy]");
  await t.page.waitForSelector(".privacy-sheet.open");
  ok(`propriétaire (${name}) : par défaut, personne d'autre`, (await t.page.locator("[data-private]").isChecked()) && /Personne d'autre que toi/.test(await t.page.locator("[data-allowed]").innerText()));
  await t.page.fill("[data-find]", "ali");
  await t.page.waitForSelector("[data-pick]");
  ok(`propriétaire (${name}) : on ne se propose pas soi-même`, (await t.page.locator("[data-pick]").count()) === 1);
  await t.page.click("[data-pick]");
  await t.page.waitForTimeout(500);
  await shot(t.page, `artiste-prive-${name}`);
  await t.page.click("[data-save]");
  await t.page.waitForFunction(() => !document.querySelector(".privacy-sheet"));
  ok(`propriétaire (${name}) : le choix est envoyé`, JSON.stringify(t.puts) === JSON.stringify([{ path: "/exclusives/privacy/exclusive/zecki", body: { private: true, accounts: [{ uid: "00000000-0000-4000-8000-000000000002", name: "alice" }] } }]), JSON.stringify(t.puts));
  ok(`aucune erreur (${name})`, !t.errors.length, t.errors.join(" / "));
  await t.close();
}
{
  // Un son téléchargé avant que l'artiste ne devienne privé disparaît de l'appareil ; les autres restent.
  const t = await open("user", { list: [tracks[1]], store: { "sona.offline": JSON.stringify([tracks[0], tracks[1], { source: "deezer", source_id: "1", title: "Grabba", artist: "Ziak" }]) } });
  await t.page.waitForFunction(() => JSON.parse(localStorage.getItem("sona.offline")).length === 2, null, { timeout: 5000 }).catch(() => {});
  const left = await t.page.evaluate(() => JSON.parse(localStorage.getItem("sona.offline")).map((x) => x.source_id).join(" "));
  ok("téléchargements : le son devenu privé est effacé", left === "s1 1", left);
  await t.close();
}
await browser.close();
console.log(`\n${total - failed}/${total} réussis`);
process.exit(failed ? 1 : 0);
