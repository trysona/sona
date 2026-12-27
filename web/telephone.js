/* Le site sur téléphone, comme l'app iPhone : Accueil, Nouveautés, Radio, Bibliothèque et Recherche en bas ; amis, stats,
   appareils et réglages derrière la photo du compte ; pochettes plein cadre et animées en haut des fiches.
   L'ordinateur et l'application Windows n'utilisent rien d'ici (voir `phoneUI` dans app.js).
   Données : catalogue.js. Dessins animés : dessins.js. Styles : telephone.css.
   Chargé avant app.js : tout ce qui vient de lui (state, api, icons…) n'est lu qu'à l'appel. */
"use strict";

const Telephone = (() => {
  const solid = (body) => `<svg class="icon" viewBox="0 0 24 24" aria-hidden="true">${body}</svg>`;
  const ICONS = {
    home: solid('<path d="M10.700 3.200a2 2 0 0 1 2.600 0l7.700 6.600c.700.600.300 1.700-.600 1.700H19.500v7a1.500 1.500 0 0 1-1.500 1.500h-3.300v-5.300a1 1 0 0 0-1-1h-3.400a1 1 0 0 0-1 1V20H6a1.500 1.500 0 0 1-1.500-1.500v-7H3.600c-.900 0-1.300-1.100-.600-1.700z"/>'),
    fresh: solid('<rect x="3.500" y="3.500" width="7.700" height="7.700" rx="1.700"/><rect x="12.800" y="3.500" width="7.700" height="7.700" rx="1.700"/><rect x="3.500" y="12.800" width="7.700" height="7.700" rx="1.700"/><rect x="12.800" y="12.800" width="7.700" height="7.700" rx="1.700"/>'),
    library: solid('<path d="M7.300 2.500h9.400a.8.8 0 0 1 0 1.600H7.300a.8.8 0 0 1 0-1.600zM5.700 5.300h12.600a.8.8 0 0 1 0 1.600H5.700a.8.8 0 0 1 0-1.600z"/><path fill-rule="evenodd" d="M6.200 8.200h11.600A2.200 2.200 0 0 1 20 10.400v8.900a2.200 2.200 0 0 1-2.200 2.200H6.200A2.200 2.200 0 0 1 4 19.300v-8.900a2.200 2.200 0 0 1 2.200-2.200zm9.200 2.300-4.900 1a.8.8 0 0 0-.7.8v3.600a2 2 0 1 0 1.300 1.900v-3.600l3.700-.8v1.700a2 2 0 1 0 1.300 1.900v-5.700a.6.6 0 0 0-.7-.8z"/>'),
  };
  ICONS.bell = solid('<path d="M12 2.500a1.300 1.300 0 0 1 1.300 1.300v.500a6 6 0 0 1 4.700 5.900v3.900l1.600 2.500c.400.700-.100 1.500-.900 1.500H5.300c-.800 0-1.300-.800-.900-1.500L6 14.100v-3.900a6 6 0 0 1 4.700-5.900v-.500A1.300 1.300 0 0 1 12 2.500zM9.500 19.300h5a2.500 2.500 0 0 1-5 0z"/>');
  /** Les onglets du bas ; la recherche a son propre bouton rond. */
  const TABS = [["home", "Accueil", "home"], ["new", "Nouveautés", "fresh"], ["radio", "Radio", "radio"], ["library", "Bibliothèque", "library"], ["search", "Recherche", "search"]];
  const LIB = { playlists: "Playlists", artists: "Artistes", albums: "Albums", files: "Mes fichiers", downloads: "Téléchargements" };
  const MARK = `<svg class="ph-mark" viewBox="0 0 64 64" aria-hidden="true"><use href="#sona-mark"/></svg>`;
  const calm = matchMedia("(prefers-reduced-motion: reduce)");
  const enc = encodeURIComponent;
  const mainArtist = (t) => String(t.artist || "").split(",")[0].trim();

  // ── Données gardées le temps de la visite ────────────────────────────────

  const cache = new Map();       // clé → { at, data }
  const pending = new Map();     // clé → promesse en cours
  const FRESH_MS = 10 * 60e3, WAIT_MS = 500;
  const kept = (key) => cache.get(key)?.data;
  const isFresh = (key, age = FRESH_MS) => cache.has(key) && Date.now() - cache.get(key).at < age;
  let era = 0;                   // change avec le compte : une réponse d'avant n'est plus gardée

  function load(key, get) {
    if (pending.has(key)) return pending.get(key);
    const born = era;
    const run = Promise.resolve().then(get).then((data) => {
      if (born === era) cache.set(key, { at: Date.now(), data });
      return data;
    }).finally(() => { if (pending.get(key) === run) pending.delete(key); });
    pending.set(key, run);
    return run;
  }
  /** Déjà là : tout de suite. Un peu vieux : une demi-seconde pour avoir mieux, puis ce qu'on a. */
  async function get(key, from, age) {
    if (isFresh(key, age)) return kept(key);
    const run = load(key, from);
    if (!cache.has(key)) return run;
    return Promise.race([run.catch(() => kept(key)), new Promise((done) => setTimeout(() => done(kept(key)), WAIT_MS))]);
  }
  /** Tirer pour recharger : tout ce qui est gardé est à redemander, mais reste affiché en attendant. */
  const stale = () => { for (const entry of cache.values()) entry.at = 0; };
  /** Déconnexion : rien ne passe au compte suivant. */
  const forget = () => { era++; cache.clear(); pending.clear(); slots.clear(); stations.clear(); };

  const selection = (id) => get(`sel:${id}`, () => api(`/playlists/deezer/${enc(id)}`), 3 * FRESH_MS);
  const plays = () => get("plays", () => api("/plays/recent?limit=80"), 60e3);
  const releases = () => get("releases", () => api("/releases"));

  /** Les albums de ces titres, sans doublon, dans l'ordre. `one` : pas plus d'un par artiste. */
  function albumsOf(tracks, { limit = 16, one = false, without = [] } = {}) {
    const seen = new Set(without), artists = new Set(), out = [];
    for (const t of tracks || []) {
      const key = `${t.source}:${t.album_source_id}`;
      if (!t.album_source_id || t.source === "exclusive" || seen.has(key)) continue;
      seen.add(key);
      if (one && artists.has(fold(t.artist))) continue;
      artists.add(fold(t.artist));
      out.push({ source: t.source, source_id: t.album_source_id, title: t.album || t.title, artist: t.artist, cover_url: t.cover_url });
      if (out.length === limit) break;
    }
    return out;
  }
  function artistsOf(tracks) {
    const seen = new Map();
    for (const t of tracks || []) {
      const key = `${artistSrc(t)}:${t.artist_source_id}`;
      if (t.artist_source_id && !seen.has(key)) seen.set(key, { source: artistSrc(t), source_id: String(t.artist_source_id), name: mainArtist(t), cover_url: t.cover_url });
    }
    return [...seen.values()];
  }
  const recentTracks = () => playsToTracks(kept("plays") || [], 80);
  /** Tes artistes du moment, là où la radio d'artiste existe. */
  const favourites = () => artistsOf([...recentTracks(), ...(kept("liked") || [])]).filter((a) => a.source === "deezer");
  const released = (tracks) => tracks.filter((t) => t.released !== false);

  // ── Morceaux de page ─────────────────────────────────────────────────────

  const top = (title, more = "") => {
    const name = account.display_name || account.username || "Moi";
    return `<header class="ph-top"><h1 class="page-title">${esc(title)}</h1>${more}
      <button type="button" class="ph-me" data-ph="account" aria-label="Compte, amis, stats et réglages">${avatar(account.avatar_url, name)}<i class="tb-dot" hidden></i></button></header>`;
  };
  const headHtml = (title, href) => `<div class="section-head ph-head">${href ? `<a href="${esc(href)}"><h2>${esc(title)}</h2>${icons.right}</a>` : `<h2>${esc(title)}</h2>`}</div>`;
  const row = (title, items, { href = "", kind = "", head = "", attrs = "" } = {}) => (items.length
    ? `<section class="section">${head || headHtml(title, href)}<div class="shelf ${kind}" ${attrs}>${items.join("")}</div></section>` : "");
  const albumCard = (a) => card({ href: `#/album/${enc(a.source)}/${enc(a.source_id)}`, cover: a.cover_url, title: a.title, subtitle: a.artist });
  const albumRow = (title, albums, opts) => row(title, albums.map(albumCard), opts);
  const ghosts = () => `<div class="shelf ph-ghosts" aria-hidden="true">${'<div><div class="skeleton sk-card"></div><div class="skeleton sk-line"></div></div>'.repeat(3)}</div>`;

  /** Les titres quatre par quatre, à faire glisser de côté. */
  function songs(tracks, name) {
    const list = register(tracks, name), current = state.queue[state.index];
    return `<div class="ph-songs" data-list="${list}">${registry.get(list).tracks.map((t, i) => `<div class="ph-song ${sameTrack(t, current) ? "current" : ""}" data-i="${i}" role="button" tabindex="0">
      <img ${art(t, 120)} alt="" loading="lazy"><span><b class="t">${esc(t.title)}${tagHtml(t)}</b><small>${esc(t.artist)}${featHtml(t)}</small></span>
      <button type="button" data-act="more" aria-label="Plus d'options">${icons.more}</button></div>`).join("")}</div>`;
  }

  // Une rangée qui se remplit toute seule : gardée si on l'a déjà, sinon demandée en approchant (`now` : tout de suite).
  const slots = new Map();
  function slot(key, from, draw, { now = false, head = "", age } = {}) {
    slots.set(key, { from, draw, now, age });
    const inner = cache.has(key) ? draw(kept(key)) : head ? `<section class="section">${head}${ghosts()}</section>` : "";
    return `<div class="ph-slot" data-slot="${esc(key)}">${inner}</div>`;
  }
  async function fill(el) {
    const key = el.dataset.slot, s = slots.get(key);
    if (!s || isFresh(key, s.age)) return;
    const before = cache.has(key) ? JSON.stringify(kept(key)) : null;
    let data;
    try { data = await load(key, s.from); }
    catch { if (before === null && el.isConnected) el.replaceChildren(); return; }   // redemandé à la prochaine visite
    if (!el.isConnected || JSON.stringify(data) === before) return;
    el.innerHTML = s.draw(data);
    bindPage(el);
  }
  // L'avance se compte depuis la zone qui défile : mesurée sur l'écran, elle ne servirait à rien.
  const near = { root: null, seen: null };
  function watchNear(el) {
    const root = $("#content");
    if (near.root !== root) {
      near.seen?.disconnect();
      near.root = root;
      near.seen = new IntersectionObserver((entries, seen) => entries.forEach(({ target, isIntersecting }) => {
        if (!isIntersecting) return;
        seen.unobserve(target);
        if (target.dataset.slot !== undefined) fill(target); else fillSelection(target);
      }), { root, rootMargin: "500px 300px", scrollMargin: "0px 300px" });
    }
    near.seen.observe(el);
  }

  // ── Stations ─────────────────────────────────────────────────────────────

  const stations = new Map();
  let starting = "";
  function known(s) { stations.set(s.id, s); return s.id; }
  const artistStation = (a) => ({ id: `artist-${a.source}-${a.source_id}`, title: a.name, cover: a.cover_url, overline: "Station de radio", source: { artist: a } });
  const radioStation = (r) => ({ id: `radio-${r.id}`, title: r.title, source: { radio: r.id } });

  /** Un nouveau tirage, demandé aussi chaque fois que la file s'épuise. */
  async function draw({ radio, selection: id, artist, mine }) {
    if (radio) return api(`/radios/${enc(radio)}/tracks`);
    if (id) return shuffled(released((await selection(id)).tracks || []));
    if (artist) return api(`/artists/${enc(artist.source)}/${enc(artist.source_id)}/radio`);
    if (!kept("plays")) await plays().catch(() => {});
    const seed = shuffled(favourites().slice(0, 8))[0];
    if (!seed) throw new Error("Écoute d'abord quelques titres : cette station part de tes goûts.");
    return api(mine ? `/artists/${enc(seed.source)}/${enc(seed.source_id)}/radio` : `/discover/radio/${enc(seed.source)}/${enc(seed.source_id)}?artist=${enc(seed.name)}`);
  }
  async function start(id) {
    const s = stations.get(id);
    if (!s || starting) return;
    starting = id;
    haptic();
    const veil = (on) => $$("[data-station]").forEach((b) => b.classList.toggle("busy", on && b.dataset.station === id));
    veil(true);
    try { await playStation(s.title, () => draw(s.source)); } catch (e) { toast(e.message); }
    starting = "";
    veil(false);
  }

  // ── Vignettes et grandes cartes ──────────────────────────────────────────

  const stationArt = (s) => (s.cover ? `<img class="ph-blur" src="${esc(big(s.cover, 120))}" alt="" loading="lazy"><img class="ph-face" src="${esc(big(s.cover, 300))}" alt="" loading="lazy">` : Dessins.html(s.motif, s.hexes));
  const stationTile = (s) => `<button type="button" class="card ph-tile" data-station="${esc(known(s))}" aria-label="Lancer la station ${esc(s.title)}">
    <span class="art-wrap">${stationArt(s)}${MARK}</span><span class="t">${esc(s.title)}</span><span class="s">Station de radio</span></button>`;

  const posterText = (over, title, sub) => `<span class="ph-poster-text"><small>${esc(over)}</small><b>${esc(title)}</b>${sub ? `<i>${esc(sub)}</i>` : ""}</span>`;
  const stationPoster = (s, over = s.overline) => `<button type="button" class="ph-poster" data-station="${esc(known(s))}">${stationArt(s)}${MARK}${posterText(over, s.title, s.tagline)}</button>`;
  /** La pochette, prolongée vers le bas dans ses couleurs ; animée quand l'album a une vidéo. */
  const albumPoster = (a, over) => `<a class="ph-poster" href="#/album/${enc(a.source)}/${enc(a.source_id)}"${motionAttr("albums", a.source, a.source_id)}>
    <img class="ph-blur" src="${esc(big(a.cover_url, 120))}" alt=""><img class="ph-cover" src="${esc(big(a.cover_url, 600))}" alt="">${posterText(over, a.title, a.artist)}</a>`;
  const mixNames = (m) => { const all = [...new Set(m.tracks.map(mainArtist))].filter(Boolean); return all.slice(0, 6).join(", ") + (all.length > 6 ? " et plus" : ""); };
  const mixPoster = (m) => `<a class="ph-poster ph-mix" href="#/mix/${enc(m.id)}" aria-label="${esc(m.title)}">${Dessins.html("mesh", Catalogue.mesh(m.id))}${MARK}<b>${esc(m.title)}</b><i>${esc(mixNames(m))}</i></a>`;

  const chartTile = (c) => `<a class="card ph-tile" href="#/dplaylist/deezer/${c.id}"><span class="art-wrap ph-chart">${Dessins.html("stripes", c.hexes)}${MARK}
    <b>${esc(c.badge)}</b><b>${esc(c.name)}</b><i class="${c.footer.length > 4 ? "" : "year"}">${esc(c.footer)}</i></span>
    <span class="t">${esc(c.title)}</span><span class="s">${c.badge === "Top 100" ? "Classement" : "Playlist"}</span></a>`;

  /** Une sélection : la pochette d'un de ses titres, son nom posé dessus. Chargée quand la vignette approche. */
  const selectionInner = (s) => {
    const album = kept(`sel:${s.id}`), cover = album && Catalogue.cover(album);
    return `<span class="art-wrap ph-sel">${cover ? `<img src="${esc(big(cover, 500))}" alt="" loading="lazy">` : ""}<b>${esc(s.title)}</b>${MARK}</span>
      <span class="t">${esc(s.title)}</span><span class="s">${album?.track_count ? plural(album.track_count, "titre") : "Playlist"}</span>`;
  };
  const selectionTile = (s) => `<a class="card ph-tile" href="#/dplaylist/deezer/${s.id}" data-sel="${s.id}" data-title="${esc(s.title)}">${selectionInner(s)}</a>`;
  async function fillSelection(el) {
    try { await selection(el.dataset.sel); } catch { return; }
    if (el.isConnected) el.innerHTML = selectionInner({ id: el.dataset.sel, title: el.dataset.title });
  }

  const wide = (f) => slot(`wide:${f.id}`, () => selection(f.id), (album) => {
    const names = [...new Set((album?.tracks || []).map((t) => t.artist))].slice(0, 4), cover = album?.tracks?.[0]?.cover_url || album?.cover_url;
    return `<a class="ph-wide" href="#/dplaylist/deezer/${f.id}"><small>${esc(f.overline)}</small><b>${esc(f.title)}</b><i>${esc(f.subtitle)}</i>
      <span class="ph-wide-art">${cover ? `<img src="${esc(big(cover, 1000))}" alt=""><img src="${esc(big(cover, 200))}" alt="">` : ""}<u>${names.length ? `Avec ${esc(names.join(", "))}…` : ""}</u></span></a>`;
  }, { now: true, age: 3 * FRESH_MS });

  const genreRow = (id, title) => { const g = Catalogue.genre(id); return row(title || g.title, g.selections.map(selectionTile), { href: `#/genre/${id}` }); };
  /** Les genres en tuiles de couleur ; figées : douze dessins animés à la fois videraient la batterie pour rien. */
  const genreGrid = () => `<section class="section">${headHtml("Parcourir")}<div class="ph-genres">${Catalogue.genres.map((g) => `<a href="#/genre/${g.id}">${Dessins.html(g.motif, g.hexes, { still: true })}<b>${esc(g.title)}</b></a>`).join("")}</div></section>`;

  function yearCard(dump) {
    const own = dump?.available;
    return `<section class="section"><button type="button" class="ph-year" data-ph="year"${own ? ` data-offset="${dump.offset}"` : ""}>${Dessins.html("mesh", Catalogue.mesh("year"))}
      <span><b>${own ? "Ton année" : "Le meilleur de l'année"}</b>${MARK}</span><strong>${esc(String(own ? dump.year : Catalogue.bestOfYear.year))}</strong>
      <i>${own ? "Tes titres, tes artistes et tes minutes : ton bilan est prêt." : esc(Catalogue.bestOfYear.title)}</i></button></section>`;
  }

  // ── Accueil ──────────────────────────────────────────────────────────────

  const waiting = (title) => { if (!$("#content .page-title") || $("#content .page-title").textContent !== title) $("#content").innerHTML = page(`${top(title)}<section class="section">${ghosts()}</section><section class="section">${ghosts()}</section>`); };

  /** Les albums que passe la radio de l'artiste, sans les siens. */
  const fansRow = (a) => {
    const title = `Les fans de ${a.name} écoutent`, href = `#/artist/${enc(a.source)}/${enc(a.source_id)}`;
    return slot(`fans:${a.source_id}`, () => api(`/artists/${enc(a.source)}/${enc(a.source_id)}/radio`),
      (tracks) => albumRow(title, albumsOf(tracks.filter((t) => String(t.artist_source_id) !== a.source_id)), { href }), { head: headHtml(title, href) });
  };
  const similarHead = (a) => `<div class="section-head ph-head ph-similar"><a href="#/album/${enc(a.source)}/${enc(a.source_id)}"><img src="${esc(big(a.cover_url, 120))}" alt="">
    <span><small>Dans le même genre que</small><h2>${esc(a.title)}</h2></span>${icons.right}</a></div>`;

  async function viewHome() {
    if (!kept("plays")) waiting("Accueil");
    await plays().catch(() => {});
    if (!kept("liked")) load("liked", () => likedTracks(24)).catch(() => {});
    const recents = recentTracks(), albums = albumsOf(recents, { limit: 20 }), artists = favourites(), fans = artists.slice(0, 3);
    const seed = albums[0] && recents.find((t) => t.source === albums[0].source && t.album_source_id === albums[0].source_id);
    const parties = `<div class="ph-parties">${party.state ? `<a class="live-pill" href="#/party">${bars()} Écoute ensemble en cours · ${esc(party.state.code)}</a>` : ""}${
      slot("parties", () => api("/party/active"), (list) => list.filter((p) => !p.joined).map((p) => `<a class="live-pill" href="#/party/${esc(p.code)}">${icons.headphones} ${esc(p.host_name || "Un ami")} écoute en groupe : rejoindre</a>`).join(""), { now: true, age: 30e3 })}</div>`;
    return page(`${top("Accueil")}<div id="install">${installBanner()}</div><div id="resume">${resumeCard()}</div>${parties}
      <section class="section ph-first">${headHtml("Pour toi")}<div class="shelf ph-posters">
        ${albums[0] ? albumPoster(albums[0], "Écouter à nouveau") : ""}${stationPoster(Catalogue.discovery)}${stationPoster(Catalogue.moodAt(new Date().getHours()), "Humeur du moment")}
        ${slot("releases", () => api("/releases"), (list) => (list[0] ? albumPoster(list[0], "Nouveauté") : ""), { now: true })}
        ${stationPoster(Catalogue.mine)}${albums[1] ? albumPoster(albums[1], "Écouter à nouveau") : ""}</div></section>
      ${albumRow("Écoutés récemment", albums, { href: "#/recent" })}
      ${slot("releases:row", releases, (list) => albumRow("Nouveautés de tes artistes", list), { now: true })}
      ${slot("exclus", () => api("/exclusives").then((r) => r.tracks), exclusRow, { now: true })}
      ${slot("forgotten", () => api(`/smart/forgotten?tz=${enc(tz())}`), (list) => albumRow("À réécouter", albumsOf(list), { href: "#/smart/forgotten" }))}
      ${fans[0] ? fansRow(fans[0]) : ""}
      ${row("Tes stations", [Catalogue.mine, Catalogue.discovery, ...artists.slice(0, 8).map(artistStation)].map(stationTile))}
      ${seed ? slot(`similar:${albums[0].source_id}`, () => api(`/djradio/${enc(seed.source)}/${enc(seed.source_id)}?${new URLSearchParams({ title: seed.title, artist: seed.artist, exclude: seed.source_id })}`),
        (list) => albumRow("", albumsOf(list, { without: [`${albums[0].source}:${albums[0].source_id}`] }), { head: similarHead(albums[0]) }), { head: similarHead(albums[0]) }) : ""}
      ${row("Selon ton humeur", Catalogue.moods.map(stationTile))}
      ${slot("mixes", () => api("/home/mixes"), (list) => row("Tes playlists sur mesure", list.filter((m) => m.tracks.length).map(mixPoster), { kind: "ph-posters" }))}
      ${slot("playlists", () => api("/me/playlists"), playlistRow, { age: 60e3 })}
      ${slot("dump", () => api(`/stats/sonadump?tz=${enc(tz())}`).catch(() => ({})), yearCard)}
      ${fans[1] ? fansRow(fans[1]) : ""}
      ${slot("clips", () => api("/clips/home"), clipRow)}
      ${slot("soon", () => api("/releases/upcoming"), soonRow)}
      ${genreRow("rapfr")}
      ${fans[2] ? fansRow(fans[2]) : ""}
      ${genreRow("sport", "S'entraîner")}${genreRow("fete", "Faire la fête")}
      ${row("Tes artistes", artists.slice(0, 20).map((a) => card({ href: `#/artist/${enc(a.source)}/${enc(a.source_id)}`, cover: a.cover_url, title: a.name, round: true })), { kind: "round", href: "#/library/artists" })}
      ${slot("liked", () => likedTracks(24), (list) => (list.length ? `<section class="section">${headHtml("Tes titres", "#/playlist/favoris")}${songs(list, "Titres favoris")}</section>` : ""), { age: 60e3 })}`);
  }

  function exclusRow(tracks) {
    if (!tracks.length) return "";
    const last = tracks.slice(0, 20);
    return exclusivesPoster(tracks) + row("Derniers exclus", last.map((t, i) => `<button type="button" class="song-card" data-i="${i}"><img src="${esc(big(t.cover_url, 300))}" alt="" loading="lazy"><b class="t">${esc(t.title)}</b><span>${esc(t.artist)}</span></button>`),
      { href: "#/exclusives", attrs: `data-list="${register(last, "Exclus")}"` });
  }
  const playlistCard = (p) => card({ href: `#/playlist/${p.id}`, cover: p.cover_url || (p.covers || [])[0], covers: p.cover_url ? null : p.covers, title: p.name, subtitle: plural(p.track_count, "titre") });
  const playlistRow = (list) => {
    const mine = list.filter((p) => p.import_status !== "importing").slice(0, 20);
    return mine.length || state.liked.size ? row("Tes playlists", [favoritesCard(state.liked.size), ...mine.map(playlistCard)], { href: "#/library/playlists" }) : "";
  };
  /** Tes titres en clip d'abord, puis les nouvelles sorties, puis ce qui tourne sur Sona. */
  let clips = [];
  function clipRow(home) {
    clips = ["yours", "new", "trending"].map((id) => home.sections?.find((s) => s.id === id)?.items || []).find((items) => items.length)?.slice(0, 12) || [];
    return row("Clips", clips.map((it, i) => `<button type="button" class="clip-card" data-ph="clip" data-clip="${i}"><span class="clip-body"><span class="clip-thumb"><img src="https://i.ytimg.com/vi/${enc(it.video_id)}/hq720.jpg" alt="" loading="lazy">${icons.play}</span>
      <span class="t">${esc(it.track.title)}</span><span class="s">${esc(it.track.artist)}</span></span></button>`), { href: "#/clips", kind: "clips" });
  }
  const soonRow = (list) => row("Bientôt", list.filter((a) => a.release_at || a.release_date).map((a) => card({ href: `#/album/${enc(a.source)}/${enc(a.source_id)}`, cover: a.cover_url, title: a.title, subtitle: a.artist,
    badge: new Date(a.release_at || a.release_date).toLocaleDateString("fr-FR", { weekday: "short", day: "numeric", month: "short" }) })));

  // ── Nouveautés, Radio, genres ────────────────────────────────────────────

  function viewNew() {
    const { topFrance, friday, actuRap } = Catalogue;
    const sel = (s, title, inner) => slot(`new:${s.id}`, () => selection(s.id), (album) => (album?.tracks?.length ? inner(album.tracks, title, `#/dplaylist/deezer/${s.id}`) : ""), { head: headHtml(title), now: s === topFrance, age: 3 * FRESH_MS });
    const albumsIn = (tracks, title, href) => albumRow(title, albumsOf(tracks, { limit: 24, one: true }), { href });
    return page(`${top("Nouveautés")}<div class="shelf ph-wides">${Catalogue.features.map(wide).join("")}</div>
      ${row("Les meilleurs titres", Catalogue.charts.map(chartTile))}
      ${sel(topFrance, "Titres du moment", (tracks, title, href) => `<section class="section">${headHtml(title, href)}${songs(tracks.slice(0, 24), title)}</section>`)}
      ${sel(friday, "Nouveautés de la semaine", albumsIn)}
      ${slot("releases:new", releases, (list) => albumRow("Chez tes artistes", list), { now: true })}
      ${sel(actuRap, "Sorties récentes en rap", albumsIn)}
      ${genreGrid()}`);
  }

  async function viewRadio() {
    if (!kept("plays")) { waiting("Radio"); await plays().catch(() => {}); }
    const artists = favourites().slice(0, 12).map(artistStation);
    return page(`${top("Radio")}<div class="shelf ph-posters">${stationPoster(Catalogue.mine, "Rien que pour toi")}${stationPoster(Catalogue.discovery)}${Catalogue.moods.slice(0, 4).map((s) => stationPoster(s)).join("")}</div>
      <a class="ph-live" href="#/party"><span>${bars()}</span><span><b>En direct, à plusieurs</b><small>Le même son au même moment, et on vote pour la suite.</small></span>${icons.right}</a>
      ${row("Les stations de tes artistes", artists.map(stationTile))}
      ${row("Selon ton humeur", Catalogue.moods.map(stationTile))}
      ${row("Par genre", Catalogue.genres.map((g) => stationTile(g.station)))}
      ${slot("radios", radioGroups, (groups) => groups.map((g) => row(g.title, g.radios.map((r) => { known(radioStation(r)); return radioCard(r).replace('href="#"', `href="#" data-station="radio-${esc(r.id)}"`); }))).join(""))}`);
  }

  function viewGenre(id) {
    const g = Catalogue.genre(id);
    if (!g) return page(empty(icons.radio, "Genre introuvable", "Il n'existe plus."));
    const main = g.selections[0], href = `#/dplaylist/deezer/${main.id}`;
    return page(`<h1 class="page-title">${esc(g.title)}</h1>
      <button type="button" class="ph-station" data-station="${known(g.station)}" aria-label="Lancer la station ${esc(g.title)}">${Dessins.html(g.motif, g.hexes)}${MARK}<span><small>Station de radio</small><b>${esc(g.title)}</b></span><i>${icons.play}</i></button>
      ${row("Playlists", g.selections.map(selectionTile))}
      ${slot(`genre:${id}`, () => selection(main.id), (album) => (album?.tracks?.length ? `<section class="section">${headHtml("Titres du moment", href)}${songs(album.tracks.slice(0, 24), g.title)}</section>
        ${albumRow("Albums et singles", albumsOf(album.tracks, { limit: 24, one: true }))}` : ""), { head: headHtml("Titres du moment", href), now: true, age: 3 * FRESH_MS })}`);
  }

  // ── Bibliothèque ─────────────────────────────────────────────────────────

  function viewLibrary() {
    const pins = pinList(), rows = [["library/playlists", "Playlists", icons.list], ["library/artists", "Artistes", icons.mic], ["library/albums", "Albums", icons.disc], ["playlist/favoris", "Titres favoris", icons.heart],
      ["clips", "Clips", icons.tv], ["exclusives", "Exclus", icons.sparkles], ["library/files", "Mes fichiers", icons.share], ["library/downloads", "Téléchargements", icons.download]];
    return page(`${top("Bibliothèque", `<button type="button" class="ph-dots" data-ph="library" aria-label="Nouvelle playlist, importer">${icons.more}</button>`)}
      ${pins.length ? `<div class="ph-pins">${pins.map((p) => `<a href="${esc(p.href)}"><img class="${p.round ? "round" : ""}" src="${esc(big(p.href === `#/playlist/${FAVORITES.id}` ? FAVORITES.thumb : p.cover, 300))}" alt=""><span>${esc(p.name)}</span></a>`).join("")}</div>` : ""}
      <nav class="ph-list" aria-label="Rubriques">${rows.map(([href, label, icon]) => `<a href="#/${href}">${icon}<span>${label}</span>${icons.right}</a>`).join("")}</nav>
      ${slot("added", added, (items) => (items.length ? `<section class="section">${headHtml("Ajouts récents")}<div class="grid">${items.map((i) => card(i)).join("")}</div></section>` : ""), { now: true, age: 30e3 })}`);
  }
  /** Albums, artistes et playlists ajoutés en dernier, mélangés par date. */
  async function added() {
    const [albums, artists, playlists] = await Promise.all([api("/library/album?limit=20").catch(() => ({})), api("/library/artist?limit=20").catch(() => ({})), api("/me/playlists").catch(() => [])]);
    const all = [
      ...(albums.items || []).map((i) => ({ at: i.added_at, href: `#/album/${enc(i.source)}/${enc(i.source_id)}`, cover: i.cover_url, title: i.title, subtitle: i.subtitle || "Album" })),
      ...(artists.items || []).map((i) => ({ at: i.added_at, href: `#/artist/${enc(i.source)}/${enc(i.source_id)}`, cover: i.cover_url, title: i.title, subtitle: "Artiste", round: true })),
      ...playlists.map((p) => ({ at: p.updated_at || p.created_at, href: `#/playlist/${p.id}`, cover: p.cover_url || (p.covers || [])[0], covers: p.cover_url ? null : p.covers, title: p.name, subtitle: "Playlist" })),
    ];
    return all.sort((a, b) => String(b.at || "").localeCompare(String(a.at || ""))).slice(0, 20);
  }

  // ── Fiches : la pochette plein cadre ─────────────────────────────────────

  // Vidéo d'une pochette ou d'un artiste : le navigateur doit lire le format d'Apple (tous les iPhone).
  const plays_hls = !!document.createElement("video").canPlayType("application/vnd.apple.mpegurl");
  const motionAttr = (kind, source, id) => (plays_hls && !calm.matches && source && source !== "exclusive" && id ? ` data-motion="${kind}/${enc(source)}/${enc(id)}"` : "");

  /** `living` : ce qui bouge en haut de la page : `{ chart }`, `{ slides }` (pochettes en fondu), `{ mesh }` ou `{ motion: [kind, source, id] }`. */
  function hero({ cover, covers, kind, title, by, byHref, byHtml, info, list, round, extra = "", living = {} }) {
    const { chart, mesh, motion } = living, slides = living.slides || [];
    const image = (url, cls = "") => `<img class="${cls}" src="${esc(big(url, 1000))}" alt="">`;
    const media = chart ? Dessins.html("stripes", chart.hexes) : mesh ? Dessins.html("mesh", mesh)
      : slides.length > 1 ? `<div class="ph-slides" data-slides>${slides.map((u, i) => image(u, i ? "" : "on")).join("")}</div>`
        : !cover && covers?.length >= 4 ? `<div class="ph-mosaic">${covers.slice(0, 4).map((u) => image(u)).join("")}</div>` : cover || covers?.[0] ? image(cover || covers[0], "drift") : `<div class="ph-none">${icons.note}</div>`;
    const size = title.length > 34 ? "small" : title.length > 18 ? "mid" : "";
    const name = chart ? `<h1 class="ph-chart-title" data-title="${esc(title)}"><small>${esc(chart.badge)}</small>${esc(chart.name)}<i class="${chart.footer.length > 4 ? "" : "year"}">${esc(chart.footer)}</i></h1>` : `<h1 class="${size}">${esc(title)}</h1>`;
    const line = [round ? "" : kind, info].filter(Boolean).join(" · ");
    return `<div class="ph-hero"><div class="ph-media" aria-hidden="true"${motion ? motionAttr(...motion) : ""}>${media}</div>
      <div class="ph-title">${name}${byHtml ? `<div class="by">${byHtml}</div>` : by ? (byHref ? `<a class="by" href="${esc(byHref)}">${esc(by)}</a>` : `<div class="by">${esc(by)}</div>`) : ""}${line ? `<div class="info">${esc(line)}</div>` : ""}</div></div>
      ${list ? `<div class="ph-actions"><button class="btn" data-play="${list}">${icons.play} Lecture</button><button class="btn ghost" data-shuffle="${list}">${icons.shuffle} Aléatoire</button></div>` : ""}
      <div class="ph-extra" hidden>${extra}</div>`;
  }
  /** Ce qui bouge en haut d'une playlist : un classement, ou les pochettes de ses titres. */
  function livingOf(id, tracks) {
    const chart = Catalogue.chart(id);
    if (chart) return { chart };
    return { slides: [...new Set(tracks.slice(0, 16).map((t) => t.cover_url).filter(Boolean))].slice(0, 6) };
  }

  const heroTitle = () => { const h1 = $(".ph-hero h1"); return (h1?.dataset.title || h1?.textContent || "").trim(); };
  /** L'épingle d'une fiche, dans son menu. */
  function pinItem() {
    const href = location.hash, name = heroTitle();
    if (!FICHE.test(href) || !name) return null;
    const on = pinList().some((p) => p.href === href);
    return { icon: icons.tack, label: on ? "Détacher de la bibliothèque" : "Épingler dans la bibliothèque", run: () => {
      const next = pinsToggled(pinList(), { href, name, cover: $(".ph-hero img")?.getAttribute("src") || "", round: href.startsWith("#/artist/") });
      if (!next) return toast(`${PIN_MAX} épingles au maximum : détaches-en une d'abord.`);
      savePins(next);
      toast(on ? "Détaché" : "Épinglé dans ta bibliothèque");
    } };
  }
  const extras = () => $$("#content .ph-extra > *");
  function openExtras() {
    const list = extras(), options = list.find((b) => b.matches("[data-pl-menu]"));
    if (options) return options.click();
    actionSheet(heroTitle(), [pinItem(), ...list.map((b) => ({ icon: $("svg", b)?.outerHTML || "", label: b.title || b.textContent.trim(), run: () => b.click() }))]);
  }

  /** En haut de la page ouverte : le retour en rond, et « ⋯ » quand la fiche a des options. */
  const headerHtml = (parts, isRoot) => `<div class="mh-left">${isRoot ? "" : `<button class="mh-btn" data-mh="back" aria-label="Retour">${icons.left}</button>`}</div><div class="mh-title"></div>
    <div class="mh-right">${!isRoot && parts[0] !== "devices" && chosenDevice() ? `<button class="mh-btn on" data-mh="devices" aria-label="Appareils">${icons.devices}</button>` : ""}<button class="mh-btn" data-ph="extras" aria-label="Plus d'options" hidden>${icons.more}</button></div>`;

  /** La page vient de s'afficher. */
  function opened() {
    const more = $('#mhead [data-ph="extras"]');
    if (more) more.hidden = !$("#content .ph-hero") || (!extras().length && !pinItem());
    paintBadge();
  }

  // ── Ce qui bouge ─────────────────────────────────────────────────────────

  const resting = () => document.hidden || state.npOpen;
  function slide(box) {
    if (calm.matches) return;
    const images = [...box.children];
    let at = 0;
    const timer = setInterval(() => {
      if (!box.isConnected) return clearInterval(timer);
      if (resting()) return;
      const next = (at + 1) % images.length;
      if (!images[next].complete || !images[next].naturalWidth) return;
      images.forEach((img, i) => { img.classList.toggle("was", i === at); img.classList.toggle("on", i === next); });
      at = next;
    }, 6000);
  }

  /** La vidéo d'une pochette : cherchée une fois, montrée seulement pendant qu'on regarde la carte. */
  const watched = new IntersectionObserver((entries) => entries.forEach(({ target, intersectionRatio }) => {
    const on = intersectionRatio >= 0.6;
    if (on === !!target._watched) return;
    target._watched = on;
    if (on) showMotion(target); else { $("video", target)?.remove(); }
  }), { threshold: [0, 0.6] });
  async function showMotion(el) {
    const path = el.dataset.motion;
    let found;
    try { found = await get(`motion:${path}`, () => api(`/${path}/motion`).catch((e) => { if (e.status === 404) return {}; throw e; }), 6 * FRESH_MS); } catch { return; }
    const src = found.tall || found.square;
    if (!src || !el._watched || !el.isConnected || $("video", el)) return;
    const video = Object.assign(document.createElement("video"), { muted: true, loop: true, playsInline: true, autoplay: true, src });
    video.setAttribute("playsinline", ""); video.setAttribute("muted", "");
    video.addEventListener("playing", () => video.classList.add("on"), { once: true });
    const after = $(".ph-cover, .ph-media > *", el);
    if (after) after.after(video); else el.prepend(video);
    video.play().catch(() => {});   // économie d'énergie : la pochette fixe reste
  }

  /** Branche ce qui vient d'être écrit dans la page (appelé par `bindPage`). */
  function wire(root) {
    Dessins.watch(root);
    $$("[data-slot]", root).forEach((el) => { const s = slots.get(el.dataset.slot); if (s && !isFresh(el.dataset.slot, s.age)) { if (s.now) fill(el); else watchNear(el); } });
    $$("[data-sel]", root).forEach((el) => { if (!kept(`sel:${el.dataset.sel}`)) watchNear(el); });
    $$("[data-slides]", root).forEach(slide);
    $$("[data-motion]", root).forEach((el) => watched.observe(el));
  }
  /** La pochette plein cadre défile moins vite que la page et s'éteint en partant. */
  function scrolled(content) {
    const media = $(".ph-media", content);
    if (!media) return;
    const y = Math.max(0, content.scrollTop), tall = media.offsetHeight || 1;
    if (y > tall * 1.2 && media._y > tall) return;
    media._y = y;
    media.style.transform = `translate3d(0, ${(y * 0.4).toFixed(1)}px, 0)`;
    media.style.opacity = String(Math.max(0.3, 1 - y / (tall * 0.9)));
  }

  // ── Compte ───────────────────────────────────────────────────────────────

  const counts = { friendRequests: 0, invites: 0, unread: 0 };
  function paintBadge() { const n = counts.friendRequests + counts.invites + counts.unread; $$(".ph-me .tb-dot").forEach((d) => { d.hidden = !n; }); }
  document.addEventListener("sona:notifications", (e) => { for (const k in counts) counts[k] = e.detail[k] || 0; paintBadge(); });

  function accountSheet() {
    haptic();
    const name = account.display_name || account.username || "Moi";
    const pill = (n) => (n ? `<em>${n > 9 ? "9+" : n}</em>` : "");
    const link = (href, label, icon, n) => `<a href="#/${href}">${icon}<span>${label}</span>${pill(n)}${icons.right}</a>`;
    const act = (id, label, icon, n) => `<button type="button" data-ph="${id}">${icon}<span>${label}</span>${pill(n)}</button>`;
    openSheet(`<div class="ph-account"><h2 class="ph-account-title">Compte</h2>
      <div class="ph-group"><button type="button" class="ph-who" data-ph="profile">${avatar(account.avatar_url, name)}<span><b>${esc(name)}</b><small>${account.guest ? "Compte temporaire" : account.username ? `@${esc(account.username)}` : ""}</small></span>${icons.right}</button>
        ${account.guest ? "" : act("notifications", "Notifications", ICONS.bell, counts.unread)}</div>
      <div class="ph-group">${link("friends", "Amis", icons.friends, counts.friendRequests)}${link("stats", "Stats et récaps", icons.stats)}${link("recent", "Écoutes récentes", icons.clock)}</div>
      <div class="ph-group">${link("party", "Écouter ensemble", icons.headphones, counts.invites)}${canRecognize() ? act("recognize", "Reconnaître un titre", icons.wave) : ""}${act("car", "Mode voiture", Voiture.icon())}${link("devices", "Appareils", icons.devices)}</div>
      <div class="ph-group">${link("ideas", "SonaBox", icons.bulb)}${account.is_team ? link("admin", account.is_admin ? "Administration" : account.is_staff ? "Modération" : "Communauté", icons.lock) : ""}${link("settings", "Réglages", icons.gear)}</div></div>`, { cls: "ph-sheet" });
  }

  function libraryMenu() {
    actionSheet("Bibliothèque", [{ icon: icons.plus, label: "Nouvelle playlist", run: () => newPlaylist() }, { icon: icons.download, label: "Importer une playlist", sub: "Spotify, Apple Music, Deezer, YouTube, SoundCloud", run: importPlaylist }]);
  }

  const ACTIONS = {
    account: accountSheet, extras: openExtras, library: libraryMenu, profile: () => Sidebar.profileMenu(), notifications: () => SonaSettings.notificationsSheet(),
    recognize: () => recognizeSheet(), car: () => Voiture.open(),
    clip: (b) => ClipShow.watch(clips, Number(b.dataset.clip), "Clips"),
    year: (b) => (b.dataset.offset === undefined ? go(`#/dplaylist/deezer/${Catalogue.bestOfYear.id}`) : openRecap("year", Number(b.dataset.offset))),
  };
  document.addEventListener("click", (e) => {
    // Bandeau « Installe Sona » de l'accueil (l'ordinateur branche le sien, voir `viewHome` dans app.js).
    const install = phoneUI() && e.target.closest("#install [data-install], #install [data-install-close]");
    if (install) {
      if (install.matches("[data-install]")) return installApp();
      store.set("sona.installDismissed", "1");
      return $("#install").replaceChildren();
    }
    const b = e.target.closest("[data-ph], [data-station]");
    if (!b) return;
    if (b.dataset.station) { e.preventDefault(); start(b.dataset.station); return; }
    if (b.closest(".sheet-wrap")) b.closest(".sheet-wrap").close();
    ACTIONS[b.dataset.ph]?.(b);
  });

  return {
    TABS, LIB, ICONS, top, hero, livingOf, genreGrid, headerHtml, opened, wire, scrolled, stale, forget, pinItem,
    isRoot: (parts) => TABS.some(([id]) => id === parts[0]) && !(parts[0] === "library" && parts[1]),
    views: (parts) => ({ home: viewHome, new: viewNew, radio: viewRadio, genre: () => viewGenre(parts[1]), ...(parts[0] === "library" && !parts[1] ? { library: viewLibrary } : {}) }),
  };
})();
