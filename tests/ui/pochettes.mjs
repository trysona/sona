// Pochette manquante : on ne reprend que celle du même titre et du même artiste (sans navigateur).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = readFileSync(new URL("../../web/app.js", import.meta.url), "utf-8").replaceAll("\r\n", "\n");
const grab = (pattern) => source.match(pattern)[0];
const coverMatch = new Function([
  grab(/^const words = .*$/m), grab(/^const FEAT_RE = .*$/m), grab(/^function splitFeat\(title\) \{\n[\s\S]*?\n\}$/m),
  grab(/^const usableCover = .*$/m), grab(/^function coverMatch\([\s\S]*?\n\}$/m), "return coverMatch;",
].join("\n"))();

const result = (title, artist, cover_url) => ({ title, artist, cover_url });
const found = [
  result("Filtré", "Timal", "https://x/images/cover//120x120.jpg"), // adresse vide : ignorée
  result("Filtré", "Quelqu'un d'autre", "autre"),
  result("Filtré (feat. Gazo)", "Timal", "bonne"),
];
assert.equal(coverMatch(found, "Filtré", "Timal (feat. Gazo)"), "bonne");
assert.equal(coverMatch(found, "filtre", "Timal, Gazo"), "bonne");
assert.equal(coverMatch(found, "Autre titre", "Timal"), null);
assert.equal(coverMatch([], "Filtré", "Timal"), null);

console.log("pochettes : ok");
