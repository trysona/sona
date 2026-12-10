// Sessions (navigateur réel, faux serveur) : le salon, la salle, ce qui doit survivre à une mise à jour (message en
// cours de frappe), les boutons selon les droits, et la bascule du lecteur de l'appli.
//   CHROMIUM_PATH=/chemin/vers/chrome node tests/ui/salons.mjs
import { createRequire } from "node:module";
const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require("playwright")); } catch { ({ chromium } = require("playwright-core")); }
import { startServer, routeApi } from "./support.mjs";

const { port, close } = startServer();
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined, args: ["--no-sandbox"] });
const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
await ctx.addInitScript(() => {
  window.__mock = { session: true, profile: { id: "u1", username: "t", display_name: "Test", avatar_url: null, bio: null, role: "user", status: "active", onboarding_completed: true, force_username_change: false, force_avatar_change: false, friend_code: "x", created_at: "2026-01-01T00:00:00Z" } };
  const known = { server: "", platform: "win32", openExternal: () => {}, onDeepLink: () => {} };
  window.sonaDesktop = new Proxy(known, { get: (o, k) => (k in o ? o[k] : () => Promise.resolve({})) });
});
await routeApi(ctx, { music: { "/auth/me": { status: "approved", username: "t", display_name: "Test", id: 1 } } });

const page = await ctx.newPage();
const errors = [];
page.on("pageerror", (e) => errors.push(e.message));
const check = (what, ok) => { if (!ok) throw new Error(what); console.log(`ok  ${what}`); };

await page.goto(`http://localhost:${port}/web/#/party`);
await page.waitForSelector(".lobby [data-party-create]");
await page.fill(".lobby-join input", "ab");
await page.press(".lobby-join input", "Enter");
check("un code trop court ne part pas", page.url().endsWith("#/party"));

// Une salle posée à la main : le faux serveur n'a pas à tenir une session.
await page.evaluate(() => {
  window.snap = (patch) => ({ code: "ABCDE", is_host: false, role: "listener", host_name: "Léa", host_away: false, open_controls: false, access: "friends",
    permissions: { add_tracks: "everyone", change_track: "moderators", pause: "moderators" }, members: [{ id: 2, name: "Léa", is_host: true }, { id: 1, name: "Test", is_me: true }],
    track: null, paused: true, position: 0, server_time: Date.now() / 1000, queue: [], reactions: [], messages: [], history: [], skip: { votes: 0, needed: 1, voted: false }, chat_enabled: true, per_user: 5, version: 1, ...patch });
  liveSample(Date.now() / 1000);
  party.state = snap({ track: { source: "deezer", source_id: "1", title: "Titre", artist: "Favé", duration_seconds: 180, cover_url: null } });
  party.tab = "chat";
  renderParty();
});
check("la salle remplace le salon", await page.isVisible(".room .rh-code") && !(await page.isVisible(".lobby")));
check("auditeur sans droits : pas de commandes de lecture", (await page.locator(".rs-transport button").count()) === 0);

await page.fill("#room-msg", "en train d'écrire");
await page.evaluate(() => { party.state = snap({ ...party.state, version: 2, messages: [{ id: 1, by: "Léa", text: "salut", mine: false }], permissions: { pause: "everyone", change_track: "everyone" } }); renderParty(); });
check("une mise à jour garde le message en cours", (await page.inputValue("#room-msg")) === "en train d'écrire" && (await page.evaluate(() => document.activeElement.id)) === "room-msg");
check("droits ouverts à tous : les commandes apparaissent", (await page.locator(".rs-transport button").count()) === 3);

await page.evaluate(() => { party.state.paused = false; live.blocked = true; audio.pause(); partyTick(); });
check("son refusé par le navigateur : un bouton le propose", await page.isVisible("[data-unblock]"));

for (const shape of ["compact", "plein"]) {
  await page.evaluate((id) => switchBar(id), shape);
  await page.waitForFunction((id) => document.documentElement.dataset.bar === id && !document.documentElement.classList.contains("bar-morph"), shape, { timeout: 5000 });
}
check("le lecteur change de forme et l'animation se termine", true);
// Soirée d'écoute : compte à rebours sans brider le lecteur, puis notes sur les titres passés seulement.
await page.evaluate(() => { party.state = null; location.hash = "#/party/publiques"; });
await page.waitForSelector(".session-tabs");
await page.evaluate(() => {
  const root = document.querySelector("#content");
  root.innerHTML = '<div id="station-root"></div>';
  window.evening = (soiree, patch) => ({ code: "HRD", name: "Ziak · hard", track: null, position: 0, server_time: Date.now() / 1000, listeners: 2, members: [], reactions: [], messages: [], history: [],
    choices: [], skip: { votes: 0, needed: 2, voted: false }, can_participate: true, is_staff: false, version: 1,
    soiree: { artist: "Ziak", title: "hard", cover: "", opens: Date.now() / 1000 + 3700, starts_in: 3700, tracks: [{ title: "CATWALK", duration_seconds: 201 }], ...soiree }, ...patch });
  Object.assign(station, { state: evening({ state: "avant" }), at: Date.now(), tab: "album" });
  renderStation();
});
check("avant l'heure : compte à rebours, lecteur libre", (await page.locator(".countdown b").count()) === 4 && !(await page.evaluate(() => partyGuest())));
check("avant l'heure : rien à noter", (await page.locator(".soiree-tracks .stars").count()) === 0);
await page.evaluate(() => {
  station.state = evening({ state: "finie", tracks: [{ key: "deezer:1", title: "CATWALK", played: true, average: 4.5, count: 2, mine: 4 }, { key: "deezer:2", title: "KARTEL", played: true, average: 5, count: 1 }] });
  renderStation();
});
check("à la fin : le mieux noté en tête", (await page.locator(".podium li b").first().textContent()) === "KARTEL");
check("à la fin : sa note reste affichée", (await page.locator('[data-rate="deezer:1"].on').count()) === 4);
await page.evaluate(() => { station.state = null; });
check(`aucune erreur JavaScript ${errors.join(" | ")}`, !errors.length);
await browser.close();
close();
