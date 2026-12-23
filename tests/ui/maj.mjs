// « Sona X est là » : quand la fenêtre s'ouvre, ce qu'elle dit, et le message GitHub dont elle vient (sans navigateur).
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";

const require = createRequire(import.meta.url);
const { parseMessage } = require("../../.github/scripts/changelog.cjs");
const source = readFileSync(new URL("../../web/maj.js", import.meta.url), "utf-8");
const update = new Function(`${source}\nreturn SonaUpdate;`)();

// Une fois par version : celle qu'on a déjà vue, ou aucune mise à jour, n'ouvre rien.
const latest = { version: "3.0.250", notes: "Titre", changelog: ["Un", "Deux"] };
assert.equal(update.wanted({ available: true, latest }, null), true);
assert.equal(update.wanted({ available: true, latest }, "3.0.249"), true);
assert.equal(update.wanted({ available: true, latest }, "3.0.250"), false);
assert.equal(update.wanted({ available: false, latest }, null), false);
assert.equal(update.wanted({ available: true, latest: null }, null), false);

// Sans puces, le titre sert de seule ligne ; sans rien, rien.
assert.deepEqual(update.changes(latest), ["Un", "Deux"]);
assert.deepEqual(update.changes({ notes: "Titre" }), ["Titre"]);
assert.deepEqual(update.changes({}), []);

// Un message de fusion devient un titre et des puces ; les lignes recollées, les signatures retirées.
const message = `Playlists : synchro iPhone (#164)

- iPhone : les playlists importées se mettent à jour à
  l'ouverture de l'app ; rien n'est vidé.
- Apple Music : la pochette carrée.
* Spotify : import du fichier CSV.

Co-authored-by: Claude Sonnet 5.5 <noreply@anthropic.com>
🤖 Generated with [Claude Code](https://claude.com/claude-code)`;
assert.deepEqual(parseMessage(message), {
  notes: "Playlists : synchro iPhone (#164)",
  changelog: ["iPhone : les playlists importées se mettent à jour à l'ouverture de l'app ; rien n'est vidé.", "Apple Music : la pochette carrée.", "Spotify : import du fichier CSV."],
});
// Un titre seul (pull request, fusion sans détail) : pas de puces.
assert.deepEqual(parseMessage("Réglages (#165)\n\nCo-Authored-By: Claude <x@y.z>\nClaude-Session: https://exemple.fr/x"), { notes: "Réglages (#165)", changelog: [] });
assert.deepEqual(parseMessage(undefined), { notes: "", changelog: [] });
// Jamais plus de 12 puces de 240 caractères.
const long = parseMessage(`T\n\n${Array.from({ length: 20 }, (_, i) => `- ${"x".repeat(300)}${i}`).join("\n")}`);
assert.equal(long.changelog.length, 12);
assert.ok(long.changelog.every((t) => t.length <= 240));

console.log("maj : ok");
