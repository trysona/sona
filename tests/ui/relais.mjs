// Menus et Relais sortent de leur bouton, du côté où il y a la place (sans navigateur).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = readFileSync(new URL("../../web/app.js", import.meta.url), "utf-8").replaceAll("\r\n", "\n");
const grab = (name) => source.match(new RegExp(`\\nfunction ${name}\\([\\s\\S]*?\\n\\}\\n`))[0];
const body = grab("neckSvg") + grab("popFrom");

function place(a) {
  const panel = { style: {}, offsetWidth: 320, classList: { toggle: (_, on) => (panel.fromBelow = on) } };
  const neck = { style: {}, hidden: false, classList: { toggle: (_, on) => (neck.up = on) } };
  const rect = { ...a, width: a.right - a.left };
  new Function("innerWidth", "innerHeight", "panel", "rect", "neck", `${body}\npopFrom(panel, rect, neck);`)(1280, 720, panel, rect, neck);
  return { ...panel.style, fromBelow: panel.fromBelow, neck };
}

// Bouton en bas à droite (lecteur) : au-dessus, avec la languette sous le panneau.
const bas = place({ left: 960, right: 1000, top: 670, bottom: 710 });
assert.deepEqual([bas.bottom, bas.top, bas.left, bas.maxHeight], ["67px", "auto", "716px", "643px"]);
assert.deepEqual([bas.neck.hidden, bas.neck.up, bas.neck.style.left, bas.neck.style.top], [false, true, "956px", "651px"]);
// Bouton en haut (plein écran) : dessous.
assert.equal(place({ left: 1060, right: 1100, top: 20, bottom: 60 }).top, "77px");
// Le panneau se déroule depuis le côté de son bouton.
assert.equal(bas.fromBelow, true);
assert.equal(place({ left: 1060, right: 1100, top: 20, bottom: 60 }).fromBelow, false);
// Bouton au bord : le panneau et sa languette restent dans la fenêtre.
const bord = place({ left: 0, right: 40, top: 670, bottom: 710 });
assert.deepEqual([bord.left, bord.neck.style.left], ["6px", "-4px"]);
// Ligne entière ou clic droit : pas de languette.
assert.equal(place({ left: 300, right: 900, top: 200, bottom: 250 }).neck.hidden, true);
assert.deepEqual([place({ left: 400, right: 400, top: 200, bottom: 200 }).left, place({ left: 1270, right: 1270, top: 200, bottom: 200 }).left], ["400px", "954px"]);

// Une seule forme : le contour part du panneau, fait le tour du bouton et y revient, sans trait entre les deux.
const trace = bas.neck.innerHTML.match(/class="l" d="([^"]+)"/)[1];
assert.ok(trace.startsWith("M") && !trace.includes("Z") && !trace.includes("NaN"));

console.log("relais : ok");
