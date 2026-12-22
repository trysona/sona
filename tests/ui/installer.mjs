// Page de présentation : l'appareil et le navigateur reconnus, et le pas-à-pas qui leur correspond.
//   node tests/ui/installer.mjs
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";

const window = {};
new Function("window", "matchMedia", "navigator", "document", readFileSync(new URL("../../web/installer.js", import.meta.url), "utf8"))(
  window, () => ({ matches: false }), { userAgent: "", maxTouchPoints: 0 }, { addEventListener() {} });
const { detect, guide, TEXT } = window.SonaInstall;
const ua = {
  safari: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1",
  ipad: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Safari/605.1.15",
  chromeIos: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/137.0 Mobile/15E148 Safari/604.1",
  insta: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 Instagram 390.0",
  android: "Mozilla/5.0 (Linux; Android 15; SM-S938B) AppleWebKit/537.36 (KHTML, like Gecko) SamsungBrowser/28.0 Chrome/130.0 Mobile Safari/537.36",
  firetv: "Mozilla/5.0 (Linux; Android 9; AFTMM Build/PS7233; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/108.0 Mobile Safari/537.36",
  androidtv: "Mozilla/5.0 (Linux; Android 12; BRAVIA 4K VH2) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36",
  edge: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/137.0 Safari/537.36 Edg/137.0",
};
assert.deepEqual(detect(ua.safari), { os: "ios", ipad: false, browser: "Safari", inApp: false });
assert.deepEqual(detect(ua.ipad, 5), { os: "ios", ipad: true, browser: "Safari", inApp: false });
assert.equal(detect(ua.ipad, 0).os, "");
assert.equal(detect(ua.chromeIos).browser, "Chrome");
assert.equal(detect(ua.insta).inApp, true);
assert.deepEqual([detect(ua.android).os, detect(ua.android).browser], ["android", "Samsung Internet"]);
assert.deepEqual([detect(ua.edge).os, detect(ua.edge).browser], ["windows", "Edge"]);

const fr = TEXT.fr;
assert.match(guide("ios", detect(ua.safari), fr).steps[0], /en bas de l'écran/);
assert.match(guide("ios", detect(ua.ipad, 5), fr).steps[0], /en haut à droite/);
assert.equal(guide("ios", detect(ua.ipad, 5), fr).title, "Ajouter Sona sur iPad");
assert.match(guide("ios", detect(ua.chromeIos), fr).steps[0], /barre d'adresse/);
assert.deepEqual([guide("ios", detect(ua.insta), fr).copy, guide("ios", detect(ua.insta), fr).steps.length], [true, 0]);
assert.match(guide("android", detect(ua.android), fr).steps[1], /Samsung Internet/);
assert.match(guide("windows", detect(ua.edge), fr).steps[0], /Conserver/);
assert.match(guide("android", detect(ua.edge), fr).note, /téléphone Android/);
assert.deepEqual([detect(ua.firetv).os, detect(ua.androidtv).os], ["tv", "tv"]);
assert.equal(guide("tv", detect(ua.androidtv), fr).note, fr.tv_here);
assert.match(guide("tv", detect(ua.edge), fr).steps[2], /trysona\.fr\/tv\.apk/);
assert.deepEqual(Object.keys(TEXT.en), Object.keys(fr));
console.log("ok  installation : appareils, navigateurs et pas-à-pas");
