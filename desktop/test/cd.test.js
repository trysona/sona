const test = require("node:test");
const assert = require("node:assert/strict");
const { parseLine, target, withUrls } = require("../src/cd");

test("la première ligne du programme CD donne le port et la clé", () => {
  assert.deepEqual(parseLine('{"ready":true,"port":51234,"token":"abc"}'), { ready: true, port: 51234, token: "abc" });
  assert.deepEqual(parseLine('{"changed":true}'), { changed: true });
  assert.equal(parseLine("pas du json"), null);
  assert.equal(parseLine("42"), null);
});

test("la page ne peut demander que des pistes", () => {
  assert.equal(target(5000, "cle", "/__cd/audio/E/1234/99"), "http://127.0.0.1:5000/cle/audio/E/1234/99");
  for (const bad of ["/__cd/scan", "/__cd/eject/E", "/__cd/audio/E/1/2/../../scan", "/__cd/audio%2FE%2F1%2F2%2Fx", "/__cd/audio/EE/1/2", "/__cd/audio/E/a/2"]) {
    assert.equal(target(5000, "cle", bad), null, bad);
  }
});

test("les pistes d'un disque deviennent des adresses de la page", () => {
  const disc = withUrls({ present: true, tracks: [{ number: 1, url: "audio/E/0/15000" }] });
  assert.equal(disc.tracks[0].url, "app://sona/__cd/audio/E/0/15000");
  assert.deepEqual(withUrls({ present: false }), { present: false, tracks: [] });
});
