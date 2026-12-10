// Le script que l'appli Windows glisse dans exportify.net : se connecter une fois, puis exporter la bonne playlist.
// Fausse page, bâtie comme la vraie (bouton #loginButton, tableau #playlists) ; rien ne sort sur le réseau.
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";

const { chromium } = createRequire(import.meta.url)("playwright-core");
const script = readFileSync(new URL("../../desktop-rs/src/spotify.js", import.meta.url), "utf-8").replace("__PLAYLIST__", "voulue123");

const row = (id) => `<tr><td></td><td><a href="https://open.spotify.com/playlist/${id}">${id}</a></td>
  <td><a href="https://open.spotify.com/user/moi">moi</a></td><td>578</td><td><button onclick="window.exported.push('${id}')">Export</button></td></tr>`;
const fake = (body) => `<!doctype html><body><script>window.exported = []; window.logins = 0;</script>${body}</body>`;

const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined, args: ["--no-sandbox"] });
const page = await browser.newPage();
let html = "";
await page.route("**/*", (route) => route.fulfill({ contentType: "text/html; charset=utf-8", body: html }));
await page.addInitScript(script);

// Connecté : la bonne ligne, une seule fois.
html = fake(`<div id="playlists"><table><tbody>${row("autre999")}${row("voulue123")}</tbody></table></div>`);
await page.goto("https://exportify.net/");
await page.waitForTimeout(1600);
assert.deepEqual(await page.evaluate(() => window.exported), ["voulue123"]);

// Pas connecté : le bouton de connexion est touché une seule fois, même rechargé.
html = fake(`<button id="loginButton" onclick="window.logins++">Get Started</button>`);
await page.goto("https://exportify.net/");
await page.waitForTimeout(5500);
assert.equal(await page.evaluate(() => window.logins), 1);
await page.reload();
await page.waitForTimeout(5500);
assert.equal(await page.evaluate(() => window.logins), 0);

// Playlist absente de la bibliothèque : on le dit, sans rien exporter.
html = fake(`<div id="playlists"><table><tbody>${row("autre999")}</tbody></table></div>`);
await page.goto("https://exportify.net/");
await page.waitForTimeout(900);
assert.match(await page.textContent("#sona-note"), /pas dans ta bibliothèque/);
assert.deepEqual(await page.evaluate(() => window.exported), []);

// Hors d'exportify.net (la connexion Spotify), le script ne touche à rien.
html = fake(`<button id="loginButton" onclick="window.logins++">x</button>`);
await page.goto("https://accounts.spotify.com/");
await page.waitForTimeout(900);
assert.equal(await page.$("#sona-note"), null);

await browser.close();
console.log("spotify : ok");
