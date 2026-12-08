// Panneau Relais : il s'ouvre du côté où il y a la place (sans navigateur).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = readFileSync(new URL("../../web/app.js", import.meta.url), "utf-8").replaceAll("\r\n", "\n");
const body = source.match(/\nfunction placeDevices\(pop\) \{\n[\s\S]*?\n\}\n/)[0];

function place({ button, bar, npOpen = false, mobile = false }) {
  const found = { '.right-tools [data-act="devices"]': button, "#topbar": bar, '[data-np="devices"]': button };
  const $$ = (selector) => (found[selector] ? [{ offsetWidth: 40, getBoundingClientRect: () => found[selector] }] : []);
  const pop = { style: {}, offsetWidth: 340 };
  new Function("$$", "state", "isMobile", "innerWidth", "innerHeight", "pop", `${body}\nplaceDevices(pop);`)($$, { npOpen }, () => mobile, 1280, 720, pop);
  return pop.style;
}

// Lecteur en bas : au-dessus du bouton.
assert.deepEqual(place({ button: { top: 670, bottom: 710, right: 1000 } }), { top: "auto", bottom: "58px", maxHeight: "650px", right: "272px" });
// Bouton en haut (plein écran) : dessous.
assert.equal(place({ button: { top: 20, bottom: 60, right: 1100 }, npOpen: true }).top, "68px");
// Bouton caché (barre compacte) : accroché à la barre.
assert.equal(place({ bar: { top: 640, bottom: 700, right: 1000 } }).bottom, "88px");
// Bouton à gauche : le panneau reste dans la fenêtre.
assert.equal(place({ button: { top: 670, bottom: 710, right: 200 } }).right, "928px");
// Téléphone : la feuille du bas, sans position imposée.
assert.equal(place({ button: { top: 670, bottom: 710, right: 200 }, mobile: true }).bottom, "");

console.log("relais : ok");
