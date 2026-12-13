// Une annonce ne s'affiche qu'une fois par appareil, la plus récente d'abord (sans navigateur).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = readFileSync(new URL("../../web/annonces.js", import.meta.url), "utf-8");
const news = new Function(`${source}\nreturn SonaNews;`)();
const list = [{ id: 7 }, { id: 5 }];

assert.equal(news.fresh(list, 0).id, 7);
assert.equal(news.fresh(list, 5).id, 7);
assert.equal(news.fresh(list, 7), null);
// Annonce retirée : on ne ressort pas une plus ancienne déjà passée.
assert.equal(news.fresh([{ id: 5 }], 7), null);
assert.equal(news.fresh([], 0), null);

// Changelog : une ligne sans puce ouvre une rubrique, les puces la remplissent.
assert.deepEqual(news.sections("Clips\n• Mode carte\n\n- Plus de bandes\nEntre potes\n• Soirées"), [{ title: "Clips", items: ["Mode carte", "Plus de bandes"] }, { title: "Entre potes", items: ["Soirées"] }]);
assert.deepEqual(news.sections("• Seule"), [{ title: "", items: ["Seule"] }]);
assert.deepEqual(news.sections(""), []);

console.log("annonces : ok");
