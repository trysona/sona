/* Clips : le clip officiel du titre en cours, dans le lecteur plein écran.

   Choisir le clip, c'est lire LE CLIP : son image (jusqu'à 1080p) et son son (la meilleure piste) remplacent le
   fichier du morceau dans <audio>, qui reste l'horloge de toute l'appli (barre de progression, file, titre suivant,
   écoutes, égaliseur, appareils). Une <video> muette affiche l'image du même clip, calée sur cette horloge sans
   aucun décalage à connaître : les deux viennent de la même vidéo.

   Rien n'est cherché ni chargé tant que le lecteur plein écran est fermé, ni dans un onglet caché, sauf si la
   personne a choisi le clip (`sona.clip`) : les titres suivants se lancent alors sur leur clip quand ils en ont un
   (le titre d'après est cherché à l'avance). Sans clip, le titre se lit normalement.
   Chargé avant app.js : tout ce qui vient de lui (state, audio, api…) n'est lu qu'à l'appel. */

const npClip = (() => {
  const SEEK_DRIFT = 0.35;       // au-delà, on saute à l'image voulue ; en deçà, on rattrape en douceur
  const NUDGE_DRIFT = 0.04;
  const SEEK_EVERY_MS = 600;
  const TICK_MS = 120;
  const LATE_START_S = 12;       // un clip qui arrive plus tard que ça dans le titre ne le remplace plus d'office
  // Le serveur relaie toute la vidéo : le maximum (1080p, le plus haut format lu partout), 480p en économiseur de données.
  const HEIGHT = () => (navigator.connection?.saveData ? 480 : 1080);

  const entries = new Map();     // clé du titre → { info, loading, error, at, failed, retries, videoFailed }
  let stage = null, video = null, poster = null, note = null;
  let key = "", live = false, lastSeek = 0, ticker = 0, bound = false, srcFor = "";
  let engaged = "";              // clé du titre dont le clip joue (image ET son)
  let shown = "";                // clé du titre dont la vue « clip » s'est déjà ouverte d'elle-même

  const trackOf = () => state.queue[state.index];
  const wanted = () => store.get("sona.clip") === "1";
  const entryOf = (t) => (t ? entries.get(trackKey(t)) : null);
  const available = (t) => { const e = entryOf(t); return !!(e?.info?.available && !e.failed); };
  const catalogue = (t) => !!t && ["deezer", "apple", "spotify", "youtube", "soundcloud"].includes(t.source);
  /** Ici, ce téléphone ou cet ordinateur est bien celui qui joue (ni un autre appareil, ni une écoute en groupe). */
  const controls = () => !remoteDevice() && !partyGuest();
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
    const e = entries.get(trackKey(t)) || { info: null, retries: 0 };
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
    if (key === trackKey(t)) settled(t);
  }

  /** Le serveur a répondu pour le titre en cours : s'il a un clip et que la personne les aime, on s'y met. */
  function settled(t) {
    const early = audio.paused ? audio.currentTime < 1 : audio.currentTime < LATE_START_S;
    if (wanted() && engaged !== trackKey(t) && available(t) && controls() && early) engage(t);
    else sync();
  }

  /** Lance la recherche du clip si elle n'a pas eu lieu (jamais pour un titre hors catalogue). */
  function ensure(t) {
    if (!catalogue(t)) return;
    const e = entryOf(t);
    if (!e) return void fetchInfo(t);
    if (e.loading) return;
    if (e.error && Date.now() - e.error > 30000) fetchInfo(t);
  }

  // ── Son : le clip prend la place du fichier du morceau ──────────────────────────────────────────
  /** Adresse du son du clip si c'est lui qui doit jouer pour ce titre, sinon "" (le morceau joue normalement). */
  function sound(t) {
    const e = entryOf(t);
    if (!t || engaged !== trackKey(t) || !e?.info?.available || e.failed) return "";
    // Même hauteur que l'image : le serveur n'extrait qu'une fois pour les deux.
    return `${BASE}${e.info.audio_path}?token=${encodeURIComponent(token)}&h=${HEIGHT()}`;
  }

  /** Appelée au début de chaque lecture : le clip du titre démarre d'emblée s'il est déjà connu (titre d'après cherché à l'avance). */
  function prepare(t) {
    engaged = wanted() && catalogue(t) && available(t) && controls() ? trackKey(t) : "";
  }

  function engage(t) {
    engaged = trackKey(t);
    store.set("sona.clip", "1");
    playAt(state.index);
  }

  function disengage() {
    engaged = "";
    store.set("sona.clip", null);
    playAt(state.index);
  }

  /** Le son du clip ne passe pas (adresse introuvable après les essais de l'appli) : retour au morceau. */
  function fallback() {
    const t = trackOf();
    if (!t || engaged !== trackKey(t)) return false;
    const e = entryOf(t);
    const url = sound(t);
    if (e) e.failed = true;
    engaged = "";
    toast("Le clip n'a pas pu être lu : le morceau reprend");
    if (state.npTab === "clip") state.npTab = isMobile() ? "art" : "lyrics";
    playAt(state.index);
    if (e) probe(url).then((why) => { e.why = why; console.info("[clip] son illisible", trackKey(t), why); });
    return true;
  }

  /** Ce que répond le serveur pour le son du clip (pour comprendre la panne : le propriétaire le lit dans le menu). */
  async function probe(url) {
    try {
      const res = await fetch(url, { headers: { Range: "bytes=0-1" } });
      if (res.ok) return `Le serveur répond (HTTP ${res.status}) mais le navigateur n'a pas pu lire ce son.`;
      let detail = "";
      try { detail = (await res.json()).detail || ""; } catch {}
      return `HTTP ${res.status}${detail ? ` — ${detail}` : ""}`;
    } catch (err) { return `Serveur injoignable : ${err?.message || err}`; }
  }

  // ── Écran ───────────────────────────────────────────────────────────────────────────────────────
  function build() {
    if (stage) return;
    stage = document.createElement("div");
    stage.className = "np-clip";
    stage.innerHTML = `<img class="np-clip-poster" alt=""><video class="np-clip-video" muted playsinline preload="auto" disablepictureinpicture aria-hidden="true"></video>
      <div class="np-clip-scrim" aria-hidden="true"></div><div class="np-clip-note" role="status" aria-live="polite"></div>`;
    video = stage.querySelector("video");
    poster = stage.querySelector(".np-clip-poster");
    note = stage.querySelector(".np-clip-note");
    video.disableRemotePlayback = true;
    video.addEventListener("error", onVideoError);
    video.addEventListener("loadedmetadata", () => tick(true));
    video.addEventListener("canplay", () => tick(true));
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
    if (e.videoFailed) return "L'image du clip ne charge pas — le son continue";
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
      b.hidden = !available(t) || !controls();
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
    attach(t, e);
    tick(true);
  }

  // ── Vidéo ───────────────────────────────────────────────────────────────────────────────────────
  const videoUrl = (e) => `${BASE}${e.info.video_path}?token=${encodeURIComponent(token)}&h=${HEIGHT()}`;

  /** Branche la vidéo sur le clip du titre (une seule fois par clip : un nouveau rendu ne la recharge pas). */
  function attach(t, e) {
    if (!e?.info?.available || e.failed || e.videoFailed || engaged !== trackKey(t)) { resetVideo(); return; }
    const want = `${trackKey(t)}|${e.info.video_id}`;
    if (srcFor === want) return;
    srcFor = want;
    setLive(false);
    video.src = videoUrl(e);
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
    // L'image ne vient pas, mais le son du clip joue : la pochette reste, avec un message.
    e.videoFailed = true;
    resetVideo();
    paint();
  }

  /** Une image de la boucle de synchro : l'image suit l'horloge de l'audio (saut si trop loin, rattrapage de vitesse sinon). */
  function tick(force) {
    if (!video || !stage?.isConnected) return;
    const t = trackOf(), e = entryOf(t);
    if (!state.npOpen) { clearInterval(ticker); ticker = 0; pauseVideo(); return; }  // relancée à la prochaine ouverture
    if (state.npTab !== "clip" || document.hidden || !available(t) || engaged !== trackKey(t) || e.videoFailed) { pauseVideo(); return; }
    // L'image peut mettre un moment à arriver (le serveur la télécharge la première fois) : la pochette reste, avec un message.
    const waiting = video.readyState < 2 && !!video.getAttribute("src");
    const text = noteText(e) || (waiting ? "Chargement du clip…" : "");
    if (note.textContent !== text) note.textContent = text;
    stage.classList.toggle("has-note", !!text);
    if (video.readyState < 1 || !isFinite(video.duration)) { setLive(false); return; }
    const want = audio.currentTime;
    // L'image s'arrête avant le son : la pochette reprend la place, sans image figée.
    if (want > video.duration - 0.4) {
      setLive(false);
      pauseVideo();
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
  /** Appelée après chaque rendu du lecteur : cherche le clip du titre et met la vue en accord avec ce qui joue. */
  function sync() {
    const t = trackOf();
    const np = $("#np");
    if (!np) return;
    build();
    bind();
    const k = t ? trackKey(t) : "";
    if (k !== key) {
      key = k;
      srcFor = "";
      if (video) resetVideo();
    }
    // Quand la personne a choisi les clips, le titre en cours et le suivant sont cherchés sans attendre : le suivant démarre sur le sien.
    if (wanted() && controls()) {
      if (catalogue(t)) ensure(t);
      const next = state.queue[state.index + 1];
      if (catalogue(next)) ensure(next);
    }
    if (!t || !state.npOpen) { paint(); return; }
    ensure(t);
    const e = entryOf(t);
    const known = !!e?.info && !e.loading;
    if (state.npTab === "clip" && (!catalogue(t) || (known && !available(t)))) {
      // Titre sans clip (ou clip illisible) : retour aux paroles ; le prochain titre garde son clip s'il en a un.
      state.npTab = isMobile() ? "art" : "lyrics";
      return renderNowPlaying();
    }
    if (state.npTab === "clip" && engaged !== k && available(t) && controls()) return engage(t);
    if (engaged === k && shown !== k && available(t)) {
      // Le clip joue pour ce titre : la vue s'ouvre dessus, une seule fois (on peut ensuite aller voir les paroles).
      shown = k;
      if (state.npTab !== "clip") { state.npTab = "clip"; return renderNowPlaying(); }
    }
    paint();
    loop();
  }

  /** Lance le clip du titre en cours (image et son) et ouvre sa vue. */
  function open() {
    const t = trackOf();
    if (!available(t) || !controls()) return;
    shown = trackKey(t);
    state.npTab = "clip";
    if (!state.npOpen) return openNowPlaying("clip");  // le rendu relance la lecture sur le clip (voir sync)
    if (engaged !== trackKey(t)) return engage(t);
    renderNowPlaying();
    renderTopbar();
  }

  /** Quitte le clip : le morceau reprend, depuis son début. */
  function leave(mobile) {
    // La vue change AVANT la relecture : sinon le rendu y voit « vue clip sans clip » et le relance.
    if (state.npTab === "clip") state.npTab = mobile ? "art" : "lyrics";
    disengage();
  }

  function toggle(mobile) {
    const t = trackOf();
    if (!t) return;
    if (engaged === trackKey(t) && state.npTab === "clip") leave(mobile);
    else open();
  }

  async function reportWrong(t) {
    try {
      const info = await api(`/tracks/${encodeURIComponent(t.source)}/${encodeURIComponent(t.source_id)}/clip/wrong`, { method: "POST" });
      const was = engaged === trackKey(t);
      entries.set(trackKey(t), { info, retries: 0, at: Date.now() });
      srcFor = "";
      engaged = "";
      toast(info.available ? "Clip écarté : un autre est proposé" : "Clip écarté : pas d'autre clip pour ce titre");
      if (info.available && was) return engage(t);
      if (!info.available && state.npTab === "clip") state.npTab = isMobile() ? "art" : "lyrics";
      if (was) playAt(state.index); else renderNowPlaying();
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
    if (e?.failed) {
      openSheet(`<h2 class="sheet-title">Le clip n'a pas pu être lu</h2>
        <p class="muted">Un clip a été trouvé (${esc(info.title || "")}), mais son son n'est pas arrivé.</p>
        <p class="muted">${esc(e.why || "Vérification en cours : rouvre ce menu dans un instant.")}</p>`);
      return;
    }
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
      return isOwner() && catalogue(t) && e?.info && !e.loading
        ? [{ icon: icon(), label: e.failed ? "Clip illisible : pourquoi ?" : "Pas de clip : pourquoi ?", sub: "Ce que le serveur a répondu pour ce titre", run: () => explain(t) }]
        : [];
    }
    if (!controls()) return [];
    return [
      { icon: icon(), label: engaged === trackKey(t) && state.npTab === "clip" ? "Quitter le clip" : "Voir le clip", run: () => toggle(isMobile()) },
      isOwner() && { icon: icons.flag, label: "Mauvais clip ?", sub: "Ce clip n'est plus jamais proposé pour ce titre", run: () => reportWrong(t) },
    ];
  }

  return {
    sync, toggle, open, menu, icon, layout, sound, prepare, fallback,
    has: (t) => available(t),
  };
})();
