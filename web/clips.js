/* Clips : le clip officiel du titre en cours, dans le lecteur plein écran.

   Le son reste celui de la personne (FLAC compris, égaliseur, fondu, karaoké…) : le clip est une vidéo MUETTE
   asservie à l'horloge de <audio>. Le serveur dit de combien le décaler (intro, scène d'ouverture : `offset`,
   calculé en comparant les empreintes du morceau et de la piste son du clip — voir app/services/clips.py).
   Quand il ne peut pas le savoir (clip remonté), la personne règle à la main, titre par titre.

   Rien n'est cherché ni chargé tant que le lecteur plein écran est fermé, ni dans un onglet caché. Un clic sur
   « Clip » est un choix qui reste (`sona.clip`) : les titres suivants s'ouvrent sur leur clip quand ils en ont un.
   Chargé avant app.js : tout ce qui vient de lui (state, audio, api…) n'est lu qu'à l'appel. */

const npClip = (() => {
  const POLL_MS = 3000;          // le calage se fait en arrière-plan : on redemande
  const POLL_MAX = 15;
  const GIVE_UP_MS = 45000;      // calage jamais prêt : on lit quand même, à régler à la main
  const SEEK_DRIFT = 0.35;       // au-delà, on saute à l'image voulue ; en deçà, on rattrape en douceur
  const NUDGE_DRIFT = 0.04;
  const SEEK_EVERY_MS = 600;
  const TICK_MS = 120;
  // Le serveur relaie toute la vidéo : l'économiseur de données, puis le téléphone (écran étroit), en demandent moins.
  const HEIGHT = () => (navigator.connection?.saveData ? 360 : isMobile() ? 480 : 720);

  const entries = new Map();     // clé du titre → { info, loading, error, polls, since, failed, retries, tune }
  let stage = null, video = null, poster = null, note = null, tuneBar = null;
  let key = "", live = false, lastSeek = 0, ticker = 0, pollTimer = 0, bound = false, srcFor = "";

  const trackOf = () => state.queue[state.index];
  const wanted = () => store.get("sona.clip") === "1";
  const userOffset = (t) => Number(store.get(`sona.clipOffset.${trackKey(t)}`)) || 0;
  const setUserOffset = (t, value) => {
    const v = Math.round(Math.max(-60, Math.min(60, value)) * 10) / 10;
    store.set(`sona.clipOffset.${trackKey(t)}`, v ? String(v) : null);
  };
  const entryOf = (t) => (t ? entries.get(trackKey(t)) : null);
  const available = (t) => { const e = entryOf(t); return !!(e?.info?.available && !e.failed); };
  const catalogue = (t) => !!t && ["deezer", "apple", "spotify", "youtube", "soundcloud"].includes(t.source);
  /** La vue « clip » est celle qu'on affiche (le clip existe, ou on attend encore la réponse du serveur). */
  const layout = () => {
    const t = trackOf();
    if (!state.npOpen || state.npTab !== "clip" || !t || !catalogue(t)) return false;
    const e = entryOf(t);
    return !e?.info || available(t);
  };
  const icon = () => il("M3 7a3 3 0 0 1 3-3h12a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3zM10 9.2v5.6l4.8-2.8z");

  // ── Réseau ──────────────────────────────────────────────────────────────────────────────────────
  async function fetchInfo(t) {
    const e = entries.get(trackKey(t)) || { info: null, polls: 0, since: Date.now(), retries: 0 };
    entries.set(trackKey(t), e);
    if (entries.size > 300) entries.delete(entries.keys().next().value);
    if (e.loading) return;
    e.loading = true;
    try {
      e.info = await api(`/tracks/${encodeURIComponent(t.source)}/${encodeURIComponent(t.source_id)}/clip`);
      e.error = 0;
    } catch (err) {
      // Refus ou panne : pas de clip pour l'instant, on réessaiera plus tard (pas de boucle serrée).
      e.error = Date.now();
      e.info = e.info || { available: false, reason: "request_failed", notes: [String(err?.message || err)] };
    } finally { e.loading = false; e.at = Date.now(); }
    if (key === trackKey(t)) settled(t, e);
  }

  /** Le serveur a répondu pour le titre en cours : on planifie la suite et on met l'écran à jour. */
  function settled(t, e) {
    clearTimeout(pollTimer);
    if (e.info?.available && e.info.sync === "pending" && state.npOpen && e.polls < POLL_MAX) {
      e.polls++;
      pollTimer = setTimeout(() => { if (key === trackKey(t) && state.npOpen) fetchInfo(t); }, POLL_MS);
    }
    // Pas seulement repeindre : c'est ici qu'on sait si le titre a un clip, donc s'il faut s'ouvrir dessus ou revenir aux paroles.
    sync();
  }

  /** Lance la recherche du clip si elle n'a pas eu lieu (jamais pour un titre hors catalogue). */
  function ensure(t) {
    if (!catalogue(t)) return;
    const e = entryOf(t);
    if (!e) return void fetchInfo(t);
    if (e.loading) return;
    if (e.error && Date.now() - e.error > 30000) return void fetchInfo(t);
    // Calage resté « en attente » pendant que le lecteur était fermé : le serveur a pu le terminer depuis.
    if (e.info?.available && e.info.sync === "pending" && Date.now() - (e.at || 0) > 60000) {
      e.polls = 0;
      e.since = Date.now();
      fetchInfo(t);
    }
  }

  // ── Écran ───────────────────────────────────────────────────────────────────────────────────────
  function build() {
    if (stage) return;
    stage = document.createElement("div");
    stage.className = "np-clip";
    stage.innerHTML = `<img class="np-clip-poster" alt=""><video class="np-clip-video" muted playsinline preload="auto" disablepictureinpicture aria-hidden="true"></video>
      <div class="np-clip-scrim" aria-hidden="true"></div><div class="np-clip-note" role="status" aria-live="polite"></div>
      <div class="np-clip-tune" hidden></div>`;
    video = stage.querySelector("video");
    poster = stage.querySelector(".np-clip-poster");
    note = stage.querySelector(".np-clip-note");
    tuneBar = stage.querySelector(".np-clip-tune");
    video.disableRemotePlayback = true;
    video.addEventListener("error", onVideoError);
    video.addEventListener("loadedmetadata", () => tick(true));
    video.addEventListener("canplay", () => tick(true));
    tuneBar.addEventListener("click", (e) => {
      const b = e.target.closest("[data-off]");
      if (!b) return;
      e.stopPropagation();
      const t = trackOf();
      if (!t) return;
      setUserOffset(t, b.dataset.off === "0" ? 0 : userOffset(t) + Number(b.dataset.off));
      paintTune();
      tick(true);
    });
  }

  function bind() {
    if (bound) return;
    bound = true;
    // `waiting` : l'audio charge, l'image attend avec lui plutôt que de prendre de l'avance.
    for (const ev of ["play", "pause", "seeked", "ratechange", "waiting", "playing", "stalled"]) audio.addEventListener(ev, () => tick(true));
    document.addEventListener("visibilitychange", () => { if (document.hidden) pauseVideo(); else tick(true); });
  }

  /** Place la scène : plein écran derrière les commandes (ordinateur), ou à la place de la pochette (téléphone). */
  function mount() {
    const np = $("#np");
    if (!np) return;
    const host = np.classList.contains("mobile") ? $(".np-stage", np) : np;
    if (!host) return;
    if (host === np) { const bg = $(".np-bg", np); if (stage.parentNode !== np || stage.previousElementSibling !== bg) bg?.after(stage); }
    else if (stage.parentNode !== host) host.append(stage);
  }

  function unmount() {
    stage?.remove();
    pauseVideo();
    setLive(false);
  }

  function setLive(on) {
    if (on === live) return;
    live = on;
    $("#np")?.classList.toggle("np-clip-live", on);
    stage?.classList.toggle("live", on);
  }

  const noteText = (e) => {
    if (!e?.info) return "Recherche du clip…";
    if (e.failed) return "Le clip ne peut pas être lu";
    if (!e.info.available) return "Pas de clip pour ce titre";
    if (e.info.sync === "pending" && Date.now() - e.since < GIVE_UP_MS) return "Calage du clip sur le morceau…";
    return "";
  };

  /** Met l'écran en accord avec l'état du clip (appelé à chaque changement, sans toucher à la lecture). */
  function paint() {
    const np = $("#np");
    if (!np || !stage) return;
    const t = trackOf();
    const on = layout();
    // Les boutons « Clip » (onglet du lecteur, barre du téléphone) n'existent que pour un titre qui en a un.
    $$('[data-np="clip"]', np).forEach((b) => {
      b.hidden = !available(t);
      b.classList.toggle("on", state.npTab === "clip");
      b.setAttribute("aria-pressed", String(state.npTab === "clip"));
    });
    np.classList.toggle("np-clip-on", !!on);
    if (!on) { unmount(); return; }
    mount();
    const cover = t.cover_url ? big(t.cover_url, 600) : "";
    if (poster.dataset.src !== cover) { poster.dataset.src = cover; if (cover) poster.src = cover; else poster.removeAttribute("src"); }
    const e = entryOf(t);
    note.textContent = noteText(e);
    stage.classList.toggle("has-note", !!note.textContent);
    paintTune();
    attach(t, e);
    tick(true);
  }

  function paintTune() {
    const t = trackOf(), e = entryOf(t);
    const manual = !!e?.info?.available && (e.info.sync === "unknown" || (e.info.sync === "pending" && Date.now() - e.since >= GIVE_UP_MS));
    const open = manual || !!e?.tune;
    tuneBar.hidden = !open;
    if (!open) return;
    tuneBar.innerHTML = `<span class="np-clip-tune-label">${manual ? "Calage automatique impossible — règle le clip à la main" : "Calage du clip"}</span>
      <span class="np-clip-tune-row"><button data-off="-1" aria-label="Retarder le clip d'une seconde">−1 s</button><button data-off="-0.1" aria-label="Retarder le clip">−</button>
      <b>${offsetLabel(userOffset(t))}</b>
      <button data-off="0.1" aria-label="Avancer le clip">+</button><button data-off="1" aria-label="Avancer le clip d'une seconde">+1 s</button>
      <button data-off="0" aria-label="Remettre le calage à zéro">↺</button></span>`;
  }

  // ── Vidéo ───────────────────────────────────────────────────────────────────────────────────────
  function clipUrl(t, e) {
    return `${BASE}${e.info.path}?token=${encodeURIComponent(token)}&h=${HEIGHT()}`;
  }

  /** Branche la vidéo sur le clip du titre (une seule fois par clip : un nouveau rendu ne la recharge pas). */
  function attach(t, e) {
    if (!e?.info?.available || e.failed) { resetVideo(); return; }
    const want = `${trackKey(t)}|${e.info.video_id}`;
    if (srcFor === want) return;
    srcFor = want;
    setLive(false);
    video.src = clipUrl(t, e);
    video.load();
  }

  function resetVideo() {
    srcFor = "";
    setLive(false);
    if (!video) return;
    video.pause();
    video.removeAttribute("src");
    video.load();
  }

  function pauseVideo() { if (video && !video.paused) video.pause(); }

  function onVideoError() {
    const t = trackOf(), e = entryOf(t);
    if (!e || !srcFor) return;
    // Jeton ou adresse expirés en cours de route : une nouvelle adresse, deux fois au plus.
    if ((e.retries || 0) < 2) {
      e.retries = (e.retries || 0) + 1;
      srcFor = "";
      fetchInfo(t).then(() => paint());
      return;
    }
    e.failed = true;
    resetVideo();
    toast("Le clip n'a pas pu être chargé");
    if (state.npTab === "clip") { state.npTab = "lyrics"; renderNowPlaying(); } else paint();
  }

  /** Où doit être le clip, d'après l'horloge de l'audio, ou null tant qu'on ne le sait pas. */
  function wantedTime(t, e) {
    if (!e?.info?.available) return null;
    const pending = e.info.sync === "pending" && Date.now() - e.since < GIVE_UP_MS;
    if (pending) return null;
    const base = e.info.sync === "ready" ? e.info.offset || 0 : 0;
    return audio.currentTime + base + userOffset(t);
  }

  /** Une image de la boucle de synchro : le clip suit l'audio (saut si trop loin, rattrapage de vitesse sinon). */
  function tick(force) {
    if (!video || !stage?.isConnected) return;
    const t = trackOf(), e = entryOf(t);
    if (!state.npOpen) { clearInterval(ticker); ticker = 0; pauseVideo(); return; }  // relancée à la prochaine ouverture
    if (state.npTab !== "clip" || document.hidden || !available(t)) { pauseVideo(); return; }
    const want = wantedTime(t, e);
    if (want === null || video.readyState < 1 || !isFinite(video.duration)) { setLive(false); return; }
    const duration = video.duration;
    // Avant le début du clip ou après sa fin : la pochette reprend la place, sans image figée.
    if (want < 0 || want > duration - 0.4) {
      setLive(false);
      pauseVideo();
      if (want < 0 && video.currentTime > 0.05) video.currentTime = 0;
      return;
    }
    const rate = audio.playbackRate || 1;
    const drift = video.currentTime - want;
    const now = performance.now();
    if (Math.abs(drift) >= SEEK_DRIFT || (force && Math.abs(drift) > 0.12 && audio.paused)) {
      if (force || now - lastSeek > SEEK_EVERY_MS) { lastSeek = now; video.currentTime = want; }
    } else if (!audio.paused && Math.abs(drift) > NUDGE_DRIFT) {
      video.playbackRate = Math.min(1.12, Math.max(0.88, rate * (1 - drift * 0.7)));
    } else if (video.playbackRate !== rate) video.playbackRate = rate;
    if (audio.paused || audio.readyState < 3 || isSilence()) pauseVideo();
    else if (video.paused && video.readyState >= 2) video.play().catch(() => {});
    setLive(video.readyState >= 2 && !video.seeking);
  }

  function loop() {
    if (!ticker) ticker = setInterval(() => tick(false), TICK_MS);
  }

  // ── Interface publique ──────────────────────────────────────────────────────────────────────────
  /** Appelée après chaque rendu du lecteur : cherche le clip du titre, bascule dessus si la personne l'aime. */
  function sync() {
    const t = trackOf();
    const np = $("#np");
    if (!np) return;
    build();
    bind();
    const k = t ? trackKey(t) : "";
    if (k !== key) {
      key = k;
      clearTimeout(pollTimer);
      srcFor = "";
      if (video) resetVideo();
    }
    if (!t || !state.npOpen) { paint(); return; }
    ensure(t);
    const e = entryOf(t);
    const known = !!e?.info && !e.loading;
    if (state.npTab === "clip" && (!catalogue(t) || (known && !available(t)))) {
      // Titre sans clip : retour aux paroles (le choix « clip » reste pour le titre suivant).
      state.npTab = "lyrics";
      return renderNowPlaying();
    }
    if (state.npTab !== "clip" && wanted() && available(t)) {
      state.npTab = "clip";
      return renderNowPlaying();
    }
    paint();
    loop();
    // Le titre d'après : sa recherche est faite avant qu'on y arrive.
    if (state.npTab === "clip") { const next = state.queue[state.index + 1]; if (catalogue(next)) ensure(next); }
  }

  function open() {
    const t = trackOf();
    if (!available(t)) return;
    store.set("sona.clip", "1");
    if (state.npOpen) { state.npTab = "clip"; renderNowPlaying(); renderTopbar(); }
    else openNowPlaying("clip");
  }

  /** Quitte le clip pour une autre vue (paroles, crédits, file) : le choix est repris, le prochain titre ne s'ouvre plus dessus. */
  function leave() {
    if (store.get("sona.clip") === "1") store.set("sona.clip", null);
  }

  function toggle(mobile) {
    if (state.npTab === "clip") { leave(); state.npTab = mobile ? "art" : "lyrics"; renderNowPlaying(); renderTopbar(); }
    else open();
  }

  function tune() {
    const e = entryOf(trackOf());
    if (!e?.info?.available) return;
    e.tune = !e.tune;
    if (state.npTab !== "clip") open(); else paintTune();
  }

  async function reportWrong(t) {
    try {
      const info = await api(`/tracks/${encodeURIComponent(t.source)}/${encodeURIComponent(t.source_id)}/clip/wrong`, { method: "POST" });
      entries.set(trackKey(t), { info, polls: 0, since: Date.now(), retries: 0 });
      srcFor = "";
      toast(info.available ? "Clip écarté : un autre est proposé" : "Clip écarté : pas d'autre clip pour ce titre");
      if (!info.available && state.npTab === "clip") state.npTab = "lyrics";
      renderNowPlaying();
    } catch (err) { toast(err.message); }
  }

  /** Pour le propriétaire : pourquoi ce titre n'a pas de clip (réponse du serveur), sans lire les journaux. */
  function explain(t) {
    const e = entryOf(t);
    const reasons = {
      search_failed: "La recherche sur YouTube Music a échoué (réessayée dans une minute).",
      not_found: "Aucun résultat de YouTube Music n'a été retenu comme clip officiel de ce titre.",
      request_failed: "Le serveur n'a pas répondu à la demande de clip.",
    };
    const info = e?.info || {};
    const notes = (info.notes || []).map((n) => `<li>${esc(n)}</li>`).join("");
    console.info("[clip]", trackKey(t), info);
    openSheet(`<h2 class="sheet-title">Pas de clip pour ce titre</h2>
      <p class="muted">${esc(reasons[info.reason] || "Le serveur n'a pas trouvé de clip.")}</p>${notes ? `<ul class="muted">${notes}</ul>` : ""}`);
  }

  /** Lignes du menu d'un titre (⋯), pour le titre en cours seulement. */
  function menu(t) {
    if (!sameTrack(t, trackOf())) return [];
    if (!available(t)) {
      const e = entryOf(t);
      return isOwner() && catalogue(t) && e?.info && !e.info.available && !e.loading
        ? [{ icon: icon(), label: "Pas de clip : pourquoi ?", sub: "Ce que le serveur a trouvé pour ce titre", run: () => explain(t) }]
        : [];
    }
    return [
      { icon: icon(), label: state.npTab === "clip" ? "Quitter le clip" : "Voir le clip", run: () => toggle(isMobile()) },
      { icon: icons.sliders || icons.wave, label: "Régler le calage du clip", sub: "Décale l'image par rapport au son, pour ce titre", run: tune },
      isOwner() && { icon: icons.flag, label: "Mauvais clip ?", sub: "Ce clip n'est plus jamais proposé pour ce titre", run: () => reportWrong(t) },
    ];
  }

  return {
    sync, toggle, open, leave, tune, menu, icon,
    layout,
    has: (t) => available(t),
  };
})();
