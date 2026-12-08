// Quel titre accompagne quel écran de la story (sans navigateur). node tests/ui/sonadump.mjs
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const code = readFileSync(new URL("../../web/sonadump.js", import.meta.url), "utf-8");
const { sdClips, sdClipFor } = vm.runInNewContext(`${code}\n;({ sdClips, sdClipFor })`);

const top = (name, subtitle) => ({ name, subtitle });
const clips = sdClips({
  favourite_track: { title: "Un", artist: "A" },
  // Le préféré revient dans le top (casse différente), un titre sans artiste ne peut pas être cherché.
  top_tracks: [top("un", "a"), top("Deux", "B feat. C"), top("Sans artiste", ""), ...["3", "4", "5", "6", "7"].map((n) => top(n, "D"))],
});
assert.deepEqual(Array.from(clips, (c) => c.title), ["Un", "Deux", "3", "4", "5", "6"]);

assert.equal(sdClipFor("tracks", clips).title, "Un");
assert.equal(sdClipFor("artist", clips, "c").title, "Deux"); // un titre de l'artiste n°1 passe devant le rang
assert.equal(sdClipFor("artist", clips, "Inconnu").title, "Deux");
assert.equal(sdClipFor("streak", clips.slice(0, 2)).title, "Un"); // moins de titres que d'écrans : on boucle
assert.equal(sdClipFor("tracks", []), null);
assert.deepEqual(Array.from(sdClips({ top_tracks: [] })), []);
console.log("sonadump : bande-son OK");
