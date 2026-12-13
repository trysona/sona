/* La vitrine des clips : la page Clips (#/clips), le rayon « Clips » d'un album ou d'un artiste, l'icône à côté des
   titres qui ont un clip, et la suite d'une file de clips. Le serveur répond tout de suite avec les clips qu'il connaît et
   cherche les autres en arrière-plan : on redemande tant qu'il en reste. */

"use strict";

const ClipShow = (() => {
  const POLL_MS = 4000, POLL_MAX = 30, TURN_MS = 8000;
  const CATALOG = ["deezer", "apple", "spotify", "youtube", "soundcloud"];
  const thumb = (id) => `https://i.ytimg.com/vi/${encodeURIComponent(id)}/hq720.jpg`;
  const image = (id, attrs = "") => `<img data-yt src="${thumb(id)}" alt="" ${attrs}>`;
  const mainArtist = (t) => String(t.artist || "").split(",")[0].trim();
  const idOf = (t) => `${t.source}:${t.source_id}`;
  const which = (tracks, hunt = false) => api("/clips/which", { method: "POST",
    body: JSON.stringify({ items: tracks.map((t) => ({ source: t.source, source_id: String(t.source_id) })), hunt }) });

  /** Des clips à la suite, en commençant par celui choisi. */
  function watch(items, index, name) {
    if (!items.length) return;
    const tracks = items.map((i) => i.track);
    if (station.state?.track) stationLeave();
    if (partyGuest()) return playList(tracks, index, name); // en session : ça propose le titre
    store.set("sona.clip", "1");
    state.npTab = "clip";
    playList(tracks, index, name);
    openNowPlaying("clip");
  }

  /** Les titres d'une rubrique à l'autre, sans doublon de vidéo. */
  const unique = (items) => [...new Map(items.map((i) => [i.video_id, i])).values()];

  const names = (items, but = "") => {
    const all = [...new Set(items.map((i) => mainArtist(i.track)))].filter((n) => n && n !== but);
    return all.slice(0, 3).join(", ") + (all.length > 3 ? " et plus" : "");
  };

  /** Les mixes de la page : tout mélangé, chaque rubrique, puis les artistes qui ont au moins trois clips. */
  function mixes(sections) {
    const all = unique(sections.flatMap((s) => s.items));
    const by = new Map();
    for (const it of all) {
      const artist = mainArtist(it.track);
      if (artist) by.set(artist, [...(by.get(artist) || []), it]);
    }
    const artists = [...by].filter(([, list]) => list.length >= 3).sort((a, b) => b[1].length - a[1].length);
    const faces = new Set();
    return [
      { name: "Mix du moment", items: all },
      ...sections.filter((s) => s.id !== "trending").map((s) => ({ name: s.id === "new" ? "Mix nouveautés" : "Mix de tes titres", items: s.items })),
      ...artists.map(([artist, items]) => ({ name: `Clips de ${artist}`, items, artist })),
    ].filter((m) => m.items.length >= 3).slice(0, 8).map((m) => {
      // Chaque mix montre une image que les précédents n'ont pas prise.
      const face = (m.items.find((i) => !faces.has(i.video_id)) || m.items[0]).video_id;
      faces.add(face);
      return { ...m, face, sub: names(m.items, m.artist) || plural(m.items.length, "clip") };
    });
  }

  const card = (it, set, i, ranked) => `<button type="button" class="clip-card${ranked ? " ranked" : ""}" data-set="${set}" data-clip="${i}">
    ${ranked ? `<i class="clip-rank" aria-hidden="true">${i + 1}</i>` : ""}<span class="clip-body">
    <span class="clip-thumb">${image(it.video_id, 'loading="lazy"')}${icons.play}</span>
    <span class="t">${esc(it.track.title)}</span><span class="s">${esc(it.track.artist)}</span></span></button>`;

  const arrows = () => `<button type="button" data-shelf="-1" aria-label="Précédent">${icons.left}</button><button type="button" data-shelf="1" aria-label="Suivant">${icons.right}</button>`;

  /** Un rayon de clips ; « Tout regarder » dès qu'il y en a deux. */
  const rail = (title, set, items, ranked = false) => (items.length ? `<section class="section"><div class="section-head"><h2>${esc(title)}</h2>
    <div class="shelf-nav">${items.length > 1 ? `<button type="button" class="more" data-set="${set}">Tout regarder</button>` : ""}${arrows()}</div></div>
    <div class="shelf clips">${items.map((it, i) => card(it, set, i, ranked)).join("")}</div></section>` : "");

  /** Affiche `html` et branche ses clips ; `sets` : nom → [liste, nom de la file, mélanger ?]. */
  function paint(box, html, sets) {
    box.innerHTML = html;
    bindPage(box);
    // Une image absente chez YouTube revient en 120 px de large : on prend la petite.
    $$("img[data-yt]", box).forEach((img) => {
      const fallback = () => { if (img.src.includes("hq720")) img.src = img.src.replace("hq720", "mqdefault"); };
      img.onerror = fallback;
      img.onload = () => { if (img.naturalWidth <= 120) fallback(); };
    });
    $$("[data-set]", box).forEach((b) => (b.onclick = () => {
      const [items, name, mix] = sets[b.dataset.set];
      watch(mix ? shuffled(items) : items, mix ? 0 : Number(b.dataset.clip || 0), name);
    }));
  }

  /** Redemande `url` tant que des recherches sont en cours ; `draw` n'est rappelé que si quelque chose a changé. */
  async function follow(url, box, draw, tries = 0, seen = "") {
    let res;
    try { res = await api(url); }
    catch (e) { if (!tries && box.isConnected) draw(null, e); return; }
    if (!box.isConnected) return;
    const now = JSON.stringify([(res.sections || [res]).map((s) => s.items.map((i) => i.video_id)), !!res.pending]);
    if (now !== seen) draw(res);
    if (res.pending && tries < POLL_MAX) setTimeout(() => box.isConnected && follow(url, box, draw, tries + 1, now), POLL_MS);
  }

  /** Le rayon de clips d'un album ou d'un artiste ; rien tant qu'il n'y en a aucun. */
  function shelfOf(url, box, title, name) {
    if (!box) return;   // la page a déjà été quittée
    follow(url, box, (res) => {
      if (!res?.items.length) return;
      paint(box, rail(title(res.items.length), "all", res.items), { all: [res.items, name] });
      // Des clips viennent d'être trouvés : les icônes des listes de la page les rattrapent.
      $$("#content [data-list]").forEach((l) => mark(l, registry.get(l.dataset.list)?.tracks || []));
    });
  }
  const album = (source, id, name, box) =>
    shelfOf(`/clips/album/${encodeURIComponent(source)}/${encodeURIComponent(id)}`, box, (n) => (n > 1 ? "Clips de l'album" : "Clip"), name);
  const artist = (source, id, name, box) =>
    shelfOf(`/clips/artist/${encodeURIComponent(source)}/${encodeURIComponent(id)}`, box, () => "Clips", `Clips de ${name}`);

  /** L'icône à côté des titres d'une liste dont le clip est déjà connu. */
  async function mark(list, tracks) {
    const asked = tracks.map((t, i) => [t, i]).filter(([t, i]) => CATALOG.includes(t.source) && !list.querySelector(`[data-i="${i}"] .clip-mark`)).slice(0, 60);
    if (!asked.length) return;
    let yes;
    try { yes = new Set((await which(asked.map(([t]) => t))).ids); } catch { return; } // l'icône n'est qu'un repère
    for (const [t, i] of asked) {
      if (yes.has(idOf(t))) list.querySelector(`[data-i="${i}"] :is(.ti, .t)`)?.insertAdjacentHTML("beforeend", `<span class="clip-mark" title="Ce titre a un clip">${icons.tv}</span>`);
    }
  }

  /** File de clips terminée : parmi ces titres proches, ceux qui ont un clip (cherchés au besoin) ; tous si aucun. */
  async function near(tracks) {
    const list = tracks.filter((t) => CATALOG.includes(t.source)).slice(0, 12);
    let ids = [];
    for (let tries = 0; list.length && tries < 4; tries++) {
      let res;
      try { res = await which(list, true); } catch { break; }
      ids = res.ids;
      if (ids.length >= 3 || !res.pending) break;
      await new Promise((done) => setTimeout(done, POLL_MS));
    }
    const found = list.filter((t) => ids.includes(idOf(t)));
    return found.length ? found : tracks;
  }

  /** Le bandeau : les clips à la une défilent ; la souris ou le clavier dessus les arrête. */
  function turn(box) {
    const slides = $$(".clip-slide", box), picks = $$(".clip-pick", box), stage = $(".clip-stage", box);
    let at = 0;
    const show = (n) => {
      at = n;
      slides.forEach((s, i) => { s.classList.toggle("on", i === n); s.inert = i !== n; });
      picks.forEach((p, i) => { p.classList.toggle("on", i === n); p.setAttribute("aria-pressed", String(i === n)); });
    };
    picks.forEach((p, i) => (p.onclick = () => show(i)));
    if (slides.length < 2 || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const timer = setInterval(() => {
      if (!stage.isConnected) return clearInterval(timer);
      if (!document.hidden && !stage.matches(":hover, :focus-within")) show((at + 1) % slides.length);
    }, TURN_MS);
  }

  const LABELS = { trending: "En ce moment sur Sona", yours: "Tu l'écoutes", new: "Nouveauté" };

  function home(box, res, error) {
    if (!res) { box.innerHTML = `<p class="muted">Les clips ne se chargent pas : ${esc(error.message)}</p>`; return; }
    const sections = res.sections.filter((s) => s.items.length);
    const all = unique(sections.flatMap((s) => s.items));
    if (!all.length) {
      box.innerHTML = `<p class="muted">${res.pending ? "Recherche des clips… la première fois prend une petite minute." : "Écoute quelques titres : leurs clips apparaîtront ici."}</p>`;
      return;
    }
    // À la une : le premier clip de chaque rubrique, puis de quoi en avoir cinq.
    const faces = unique([...sections.map((s) => s.items[0]), ...all]).slice(0, 5);
    const label = (it) => LABELS[sections.find((s) => s.items[0].video_id === it.video_id)?.id] || "À regarder";
    const tiles = mixes(sections), sets = { hero: [faces, "Clips à la une"], every: [all, "Tous les clips"], random: [all, "Clips en aléatoire", true] };
    tiles.forEach((m, n) => (sets[`mix${n}`] = [m.items, m.name, true]));
    sections.forEach((s) => (sets[s.id] = [s.items, s.title]));
    paint(box, `<div class="v3-actions">
        <button type="button" class="v3-solid" data-set="every">${icons.play} Tout regarder</button>
        <button type="button" class="v3-outline" data-set="random">${icons.shuffle} Aléatoire</button></div>
      <div class="clip-stage"><div class="clip-hero">${faces.map((it, i) => `<div class="clip-slide${i ? "" : " on"}"${i ? " inert" : ""}>
          ${image(it.video_id)}<span><small>${label(it)}</small><b>${esc(it.track.title)}</b><i>${esc(it.track.artist)}</i>
          <button type="button" class="v3-solid" data-set="hero" data-clip="${i}">${icons.play} Regarder</button></span></div>`).join("")}</div>
        ${faces.length > 1 ? `<div class="clip-picks">${faces.map((it, i) => `<button type="button" class="clip-pick${i ? "" : " on"}" aria-pressed="${!i}" aria-label="Mettre ${esc(it.track.title)} à la une">${image(it.video_id, 'loading="lazy"')}</button>`).join("")}</div>` : ""}</div>
      ${tiles.length ? `<section class="v3-section all"><div class="v3-head"><h2>Tes mixes de clips</h2></div>
        <div class="v3-grid">${tiles.map((m, n) => `<button type="button" class="v3-mix" data-set="mix${n}" aria-label="Regarder ${esc(m.name)}">
          <span class="v3-art">${image(m.face, 'loading="lazy"')}<b>MIX ${n + 1}</b></span><span class="t">${esc(m.name)}</span><span class="s">${esc(m.sub)}</span>
          <span class="play-fab" aria-hidden="true">${icons.play}</span></button>`).join("")}</div></section>` : ""}
      ${sections.map((s) => rail(s.title, s.id, s.items, s.id === "trending" && s.items.length > 2)).join("")}
      ${res.pending ? `<p class="muted" role="status">Recherche d'autres clips…</p>` : ""}`, sets);
    turn(box);
    mixEffects($(".v3-grid", box));
  }

  function view() {
    setTimeout(() => {
      const box = $("#clips-page");
      if (box) follow("/clips/home", box, (res, error) => home(box, res, error));
    });
    return page(`<div class="v3 clips-v3"><h1 class="v3-title">Clips.</h1><div id="clips-page"><p class="muted">Chargement des clips…</p></div></div>`);
  }

  return { view, album, artist, watch, mixes, mark, near };
})();
