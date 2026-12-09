/* CD audio (app Windows) : retrouver l'album d'un disque que MusicBrainz ne connaît pas, ou compléter celui qu'il connaît
   (pochette, invités). Un CD ne porte que les durées de ses pistes : on les compare à celles des albums du catalogue. */

"use strict";

const SonaCd = (() => {
  /** Le CD compte les blancs entre les pistes : quelques secondes d'écart par piste sont normales. */
  const TOLERANCE = 6;
  const MAX_ARTISTS = 12;
  const MAX_CANDIDATES = 6;

  const sum = (list, of) => list.reduce((n, x) => n + (of(x) || 0), 0);

  /** Le même album que le disque : autant de pistes, chacune à quelques secondes près. */
  const sameTracks = (disc, tracks) => tracks.length === disc.length && tracks.every((t, i) => Math.abs((t.duration_seconds || 0) - disc[i].seconds) <= TOLERANCE);

  /** Un album du catalogue qui vaut la peine d'être ouvert : même nombre de pistes, durée totale voisine (quand on la connaît). */
  const plausible = (album, disc) =>
    !!album && (album.track_count == null || album.track_count === disc.length)
    && (!album.duration_seconds || Math.abs(album.duration_seconds - sum(disc, (t) => t.seconds)) <= disc.length * 4);

  /** Ce qu'on retient d'un album trouvé (stocké sur l'appareil) : titres, invités et pochette. */
  const keep = (album) => ({
    album: album.title, artist: album.artist, cover: album.cover_url || null, year: album.year || null,
    source: album.source, source_id: album.source_id, artist_source_id: album.artist_source_id || null,
    tracks: album.tracks.map((t) => ({
      title: t.title, artist: t.artist, artists: t.artists || null, artist_source_id: t.artist_source_id || null,
    })),
  });

  /** Les pistes du disque, complétées par l'album retenu (titres, invités) ; sans album, elles gardent leur numéro. */
  const merge = (disc, found) => disc.map((t, i) => ({ ...t, ...(found?.tracks?.[i] || {}) }));

  const same = (a, b) => String(a || "").normalize("NFKD").replace(/[^a-z0-9]/gi, "").toLowerCase() === String(b || "").normalize("NFKD").replace(/[^a-z0-9]/gi, "").toLowerCase();

  async function verified(api, disc, ref) {
    const album = await api(`/albums/${encodeURIComponent(ref.source)}/${encodeURIComponent(ref.source_id)}`).catch(() => null);
    return album && sameTracks(disc, album.tracks || []) ? keep(album) : null;
  }

  /** Cherche l'album par son nom (ce que MusicBrainz ou l'utilisateur en dit). */
  async function byName(api, disc, query) {
    const found = await api(`/search/albums?q=${encodeURIComponent(query)}&limit=8`).catch(() => []);
    for (const ref of found.filter((a) => plausible(a, disc))) {
      const hit = await verified(api, disc, ref);
      if (hit) return hit;
    }
    return null;
  }

  /** Sans rien d'autre qu'une table de pistes : les albums des artistes que l'utilisateur écoute le plus, à la même durée. */
  async function byListening(api, disc, artists) {
    const picked = new Map();
    let at = 0;
    const work = async () => {
      while (at < Math.min(artists.length, MAX_ARTISTS) && picked.size < MAX_CANDIDATES) {
        const a = artists[at++];
        if (!a?.source || !a?.source_id) continue;
        const r = await api(`/artists/${encodeURIComponent(a.source)}/${encodeURIComponent(a.source_id)}/albums`).catch(() => null);
        for (const album of [...(r?.albums || []), ...(r?.singles || []), ...(r?.other_versions || [])]) {
          // Une pochette sans nombre de pistes ne dit rien : on ne la tente que si rien d'autre ne colle.
          if (album.track_count === disc.length && plausible(album, disc)) picked.set(`${album.source}:${album.source_id}`, album);
        }
      }
    };
    await Promise.all([work(), work(), work()]);
    for (const ref of [...picked.values()].slice(0, MAX_CANDIDATES)) {
      const hit = await verified(api, disc, ref);
      if (hit) return hit;
    }
    return null;
  }

  /** L'album du disque : d'abord par son nom s'il en a un (MusicBrainz), sinon dans l'écoute de l'utilisateur. */
  async function find(api, disc, { name = "", listening = () => Promise.resolve([]) } = {}) {
    if (name) {
      const hit = await byName(api, disc.tracks, name);
      if (hit) return hit;
    }
    if (disc.known) return null; // MusicBrainz avait déjà tout : pas la peine de fouiller l'écoute
    return byListening(api, disc.tracks, await listening().catch(() => []));
  }

  return { sameTracks, plausible, keep, merge, same, find, byName, TOLERANCE };
})();
