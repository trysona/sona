// Extrait de web/app.js, tel quel, les morceaux du lecteur « En lecture » (fond WebGL,
// styles, paroles karaoké) pour que l'app Windows ait exactement le rendu du site.
// Relancer : node assemble.mjs   (écrit vendor.js)
import { readFileSync, writeFileSync } from "node:fs";
const src = readFileSync(new URL("../../web/app.js", import.meta.url), "utf8").split("\n");
const find = (re, from = 0) => { const i = src.findIndex((l, k) => k >= from && re.test(l)); if (i < 0) throw new Error(`introuvable : ${re}`); return i; };
const parts = [
  [/^const \$ = /, /^const store = /],
  [/^const ic = /, /^\/\/ ── Connexion/],
  [/^const big = /, /^\/\*\* Fiche de titre/],
  [/^\/\*\* Mots horodatés d'une ligne : ceux/, /^\/\*\* Vitesse de chant/],
  [/^\/\*\* Vitesse de chant/, /^const LYRICS_SOURCES/],
  [/^const LYRICS_SOURCES/, /^const LYRICS_RANK/],
  [/^\/\*\* Décalage des paroles/, /^\/\/ ── Karaoké/],
  [/^\/\/ ── Fond vivant/, /^\/\/ ── Styles immersifs/],
  [/^\/\/ ── Styles immersifs/, /^function npStyleSheet/],
  [/^\/\*\* Cover Flow/, /^function toggleNpFullscreen/],
  [/^\/\*\* Horloge du style « Ambiance »/, /^function renderNowPlaying\(\)/],
];
let out = "// GÉNÉRÉ par assemble.mjs depuis web/app.js : ne pas modifier à la main.\n";
for (const [a, b] of parts) { const s = find(a), e = find(b, s + 1); out += `\n${src.slice(s, e).join("\n")}\n`; }
writeFileSync(new URL("./vendor.js", import.meta.url), out);
console.log(`vendor.js : ${out.split("\n").length} lignes`);
