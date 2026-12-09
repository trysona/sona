// Reconnaissance d'un CD par ses durées (sans navigateur) : le bon album est retrouvé, pas un autre au même nombre de pistes.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = readFileSync(new URL("../../web/cd.js", import.meta.url), "utf-8");
const cd = new Function(`${source}\nreturn SonaCd;`)();

const disc = [147, 183, 190].map((seconds, i) => ({ number: i + 1, seconds, url: `audio/E/${i}/1` }));
const track = (title, seconds, extra = {}) => ({ title, artist: "Niska", duration_seconds: seconds, ...extra });
const album = (id, tracks, extra = {}) => ({ source: "deezer", source_id: id, title: `Album ${id}`, artist: "Niska", artist_source_id: "7", year: "2021-04-02", cover_url: "c.jpg", track_count: tracks.length, tracks, ...extra });

// Mêmes pistes à quelques secondes près : oui. Même nombre de pistes mais d'autres durées, ou une piste en trop : non.
assert.equal(cd.sameTracks(disc, [track("a", 150), track("b", 180), track("c", 190)]), true);
assert.equal(cd.sameTracks(disc, [track("a", 150), track("b", 180), track("c", 260)]), false);
assert.equal(cd.sameTracks(disc, [track("a", 147), track("b", 183)]), false);

// Un album ne vaut d'être ouvert que s'il a autant de pistes et une durée voisine.
assert.equal(cd.plausible({ track_count: 3, duration_seconds: 520 }, disc), true);
assert.equal(cd.plausible({ track_count: 17, duration_seconds: 520 }, disc), false);
assert.equal(cd.plausible({ track_count: 3, duration_seconds: 900 }, disc), false);
assert.equal(cd.plausible({ track_count: null }, disc), true);

// Ce qui est retenu garde les invités ; fusionné au disque, il donne titres et invités sans toucher aux durées.
const good = album("good", [track("Un", 147, { artists: [{ name: "Niska", source_id: "7", role: "main" }, { name: "Booba", source_id: "9", role: "featured" }], artist_source_id: "7" }), track("Deux", 184), track("Trois", 190)]);
const kept = cd.keep(good);
assert.equal(kept.tracks[0].artists[1].name, "Booba");
const merged = cd.merge(disc, kept);
assert.deepEqual([merged[0].title, merged[0].seconds, merged[0].artists.length, merged[1].title], ["Un", 147, 2, "Deux"]);
assert.deepEqual(cd.merge(disc, null).map((t) => t.seconds), [147, 183, 190]);

// api factice : on note ce qui est demandé.
const fake = (routes) => { const calls = []; const api = async (path) => { calls.push(path); const hit = Object.entries(routes).find(([k]) => path.startsWith(k)); if (!hit) throw new Error(`404 ${path}`); return hit[1]; }; return { api, calls }; };

// Par le nom : le premier résultat aux bonnes durées gagne, les autres ne sont pas ouverts.
{
  const decoy = album("decoy", [track("x", 100), track("y", 100), track("z", 100)]);
  const { api, calls } = fake({ "/search/albums": [decoy, good, album("later", [])], "/albums/deezer/decoy": decoy, "/albums/deezer/good": good });
  const hit = await cd.byName(api, disc, "Niska");
  assert.equal(hit.source_id, "good");
  assert.ok(!calls.some((c) => c.includes("later")));
}

// Par l'écoute : seuls les albums à trois pistes des artistes écoutés sont ouverts.
{
  const other = album("other", [track("x", 100), track("y", 100), track("z", 100)]);
  const wide = album("wide", Array.from({ length: 12 }, (_, i) => track(`t${i}`, 150)));
  const { api, calls } = fake({
    "/artists/deezer/7/albums": { albums: [wide, other], singles: [], other_versions: [good] },
    "/albums/deezer/other": other, "/albums/deezer/good": good, "/albums/deezer/wide": wide,
  });
  const hit = await cd.find(api, { tracks: disc, known: false }, { listening: async () => [{ source: "deezer", source_id: "7" }, { name: "sans fiche" }] });
  assert.equal(hit.source_id, "good");
  assert.ok(!calls.some((c) => c.includes("/albums/deezer/wide")), "un album de 12 pistes n'est jamais ouvert");
}

// Un disque que MusicBrainz connaît n'est pas cherché dans l'écoute ; un disque inconnu sans écoute ne donne rien.
{
  const { api, calls } = fake({ "/search/albums": [] });
  assert.equal(await cd.find(api, { tracks: disc, known: true }, { name: "Niska Album", listening: async () => { throw new Error("ne devrait pas être appelé"); } }), null);
  assert.equal(calls.length, 1);
  assert.equal(await cd.find(fake({}).api, { tracks: disc, known: false }, { listening: async () => [] }), null);
  assert.equal(await cd.find(fake({}).api, { tracks: disc, known: false }, { listening: async () => { throw new Error("stats"); } }), null);
}

console.log("cd : ok");
