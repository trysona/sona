/* Clips : le clip officiel du titre en cours, dans le lecteur plein écran.

   Choisir le clip, c'est lire LE CLIP : son image (jusqu'à la 4K) et son son (la meilleure piste) remplacent le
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
  // Chien de garde de l'image : le son du clip joue, mais l'image n'arrive pas (requête perdue, serveur qui extrait encore),
  // ou s'arrête (connexion coupée en cours de route) → on la redemande, à l'endroit où en est le son.
  const LOAD_TIMEOUT_MS = 7000;  // l'image n'a rien affiché au bout de ce temps : nouvelle requête
  const FREEZE_MS = 2500;        // l'image n'avance plus alors que le son joue
  const STARVED_MS = 15000;      // plus aucune donnée reçue depuis ce temps, image arrêtée : la connexion est perdue
  const MAX_RELOADS = 5;         // au-delà, on arrête (le son continue, avec un message)
  const TICK_MS = 120;
  const LATE_START_S = 12;       // un clip qui arrive plus tard que ça dans le titre ne le remplace plus d'office
  // Le serveur relaie toute la vidéo. Jusqu'à 1080p, il privilégie le H.264 ; 1440p et 2160p sont en VP9 ou AV1 :
  // proposés si le navigateur le lit. « Automatique » s'arrête au 1080p, 480p en économiseur de données : quand YouTube refuse
  // le relais, le serveur télécharge tout le fichier avant d'en envoyer le début, et en 4K c'est des centaines de Mo.
  const vp9 = !!document.createElement("video").canPlayType('video/webm; codecs="vp9"');
  const QUALITIES = vp9 ? [360, 480, 720, 1080, 1440, 2160] : [360, 480, 720, 1080];
  const quality = () => { const q = Number(store.get("sona.clipQuality")); return QUALITIES.includes(q) ? q : 0; };   // 0 : automatique
  const autoHeight = () => (navigator.connection?.saveData ? 480 : 1080);
  const HEIGHT = () => quality() || autoHeight();

  const entries = new Map();     // clé du titre → { info, loading, error, at, failed, retries, videoFailed }
  let stage = null, video = null, poster = null, note = null;
  let opaque = false, releaseTimer = 0;
  let key = "", live = false, lastSeek = 0, ticker = 0, bound = false, srcFor = "";
  let loadedAt = 0, lastRecover = 0, reloads = 0, frozen = { t: -1, at: 0, tries: 0 };
  // Ambiance : la lumière de l'image (voir sample).
  const AMBIENT_MS = 250;        // la clarté de la scène (voile des textes) : 4 mesures par seconde suffisent, elles lisent des pixels
  const GLOW_MS = 33;            // le halo flou, lui, suit l'image (30 par seconde au plus) : il se dessine sans rien lire
  let glow = null, glowCtx = null, sampler = null, samplerCtx = null, glowRunning = false;
  let lastSample = 0, ambientBlocked = false, lowPower = false, dataAt = 0;
  const scrim = { top: 0.6, mid: 0.33, end: 0.9 };
  let engaged = "";              // clé du titre dont le clip joue (image ET son)
  /** Le clip passe devant (ou s'efface) : les autres appareils le savent tout de suite (`clip` dans l'état envoyé). */
  function setEngaged(key) {
    if (key === engaged) return;
    engaged = key;
    document.dispatchEvent(new Event("sona-clip-engaged"));
  }
  let shown = "";                // clé du titre dont la vue « clip » s'est déjà ouverte d'elle-même

  const trackOf = () => state.queue[state.index];
  /** Invité d'une écoute entre potes dont le pilote regarde le clip : on le regarde avec lui. */
  const together = () => !station.state && !!party.state?.clip && partyGuest();
  const wanted = () => together() || store.get("sona.clip") === "1";
  // Les fiches « prêt » et « en préparation » sont propres à la qualité audio demandée.
  const entryOf = (t) => {
    const e = t && entries.get(trackKey(t));
    return e?.quality === listening() ? e : null;
  };
  const available = (t) => { const e = entryOf(t); return !!(e?.info?.available && !e.failed); };
  // Pas de clip pour les fichiers de la personne (envois, exclus, CD, musique locale) : voulu.
  const catalogue = (t) => !!t && ["deezer", "apple", "spotify", "youtube", "soundcloud"].includes(t.source);
  // `h` : le serveur prépare déjà cette hauteur-là.
  /** La qualité d’écoute réglée (celle du mode Sona) : le son mélangé du clip part du même fichier. */
  const listening = () => encodeURIComponent(state.settings?.quality || "best");
  const infoPath = (t) => `/tracks/${encodeURIComponent(t.source)}/${encodeURIComponent(t.source_id)}/clip?h=${HEIGHT()}&q=${listening()}`;
  /** Ici, ce téléphone ou cet ordinateur est bien celui qui joue (ni un autre appareil, ni une écoute en groupe). */
  const controls = () => !remoteDevice() && !partyGuest();
  /** Le clip peut jouer ici : les commandes sont à moi, ou je suis le pilote d'une session. */
  const may = () => controls() || together();
  /** La vue « clip » est celle qu'on affiche (le clip existe, ou on attend encore la réponse du serveur). */
  const layout = () => {
    const t = trackOf();
    if (!state.npOpen || state.npTab !== "clip" || !t || !catalogue(t)) return false;
    const e = entryOf(t);
    return !e?.info || available(t);
  };
  // Format de l'image : « auto » remplit l'écran sauf quand l'image est trop différente (clip vertical, ultra-large, 4:3).
  const FITS = [
    ["auto", "Auto", "Remplit l'écran, sauf si l'image est très différente de l'écran"],
    ["contain", "Adapter", "L'image entière, avec des bandes sur les côtés"],
    ["cover", "Remplir", "Plein écran, les bords sont rognés"],
    ["fill", "Étirer", "Déformé pour remplir l'écran"],
  ];
  const FIT_AUTO_MAX = 1.3;      // rapport maximal entre l'écran et l'image pour remplir sans trop rogner
  const FIT_AUTO_NARROW = 1.25;  // … plus sévère quand l'image est plus étroite que l'écran : un clip presque carré se voit entier
  const ambientOn = () => store.get("sona.ambient") !== "0" && !ambientBlocked && !lowPower && !navigator.connection?.saveData && !isMobile();
  const fitSetting = () => { const f = store.get("sona.clipFit"); return FITS.some(([k]) => k === f) ? f : "auto"; };
  const pipOn = () => !!video && document.pictureInPictureElement === video;
  // Pas sur téléphone : la disposition y est refaite à chaque rendu, ce qui retirerait la vidéo de la page (et fermerait la fenêtre).
  const pipOK = () => !!document.pictureInPictureEnabled && !isIOS && !isMobile();
  const icon = () => il("M3 7a3 3 0 0 1 3-3h12a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3zM10 9.2v5.6l4.8-2.8z");
  const fitIcon = () => il("M4 8V5h3M20 8V5h-3M4 16v3h3M20 16v3h-3M9 10h6v4H9z");
  const cardIcon = () => il("M3 6a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM7 8h10v8H7z");
  const pipIcon = () => il("M3 6a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v6M3 6v10a2 2 0 0 0 2 2h6M13 14h8v6h-8z");

  // ── Réseau ──────────────────────────────────────────────────────────────────────────────────────
  async function fetchInfo(t) {
    const e = entryOf(t) || { info: null, quality: listening(), retries: 0 };
    entries.set(trackKey(t), e);
    if (entries.size > 300) entries.delete(entries.keys().next().value);
    if (e.loading) return;
    e.loading = true;
    try {
      e.info = await api(infoPath(t));
      e.error = 0;
    } catch (err) {
      // Refus ou panne : pas de clip pour l'instant, on réessaiera plus tard (pas de boucle serrée).
      e.error = Date.now();
      e.info = e.info || { available: false, reason: "request_failed", notes: [String(err?.message || err)] };
    } finally { e.loading = false; e.at = Date.now(); }
    if (key === trackKey(t) && e === entryOf(t)) settled(t);
  }

  /** Durée du clip quand c'est lui qui joue et qu'il est monté autrement que le morceau (`own_version`), sinon 0 :
      ses paroles sont alors celles de sa version. */
  const ownDuration = (t) => {
    const e = t && entryOf(t);
    return engaged === trackKey(t) && e?.info?.own_version ? Math.round(e.info.duration_seconds || 0) : 0;
  };

  /** Le serveur a répondu pour le titre en cours : s'il a un clip et que la personne les aime, on s'y met. */
  function settled(t) {
    const early = together() || (audio.paused ? audio.currentTime < 1 : audio.currentTime < LATE_START_S);
    if (wanted() && engaged !== trackKey(t) && available(t) && may() && early) engage(t);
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
    // Même hauteur que l'image : le serveur n'extrait qu'une fois pour les deux. Fixée au premier appel : changer la qualité
    // en cours de titre ne relance pas le son (seule l'image est rechargée), le titre suivant prend la nouvelle.
    e.audioH ??= HEIGHT();
    e.soundPath = e.info.audio_path;
    return `${BASE}${e.info.audio_path}?token=${encodeURIComponent(token)}&h=${e.audioH}&q=${listening()}`;
  }

  /** Appelée au début de chaque lecture : le clip du titre démarre d'emblée s'il est déjà connu (titre d'après cherché à l'avance). */
  function prepare(t) {
    setEngaged(wanted() && catalogue(t) && available(t) && may() ? trackKey(t) : "");
    if (engaged) watchMix(t);
  }

  // ── Son de Sona dans le clip ────────────────────────────────────────────────────────────────────
  // Le serveur prépare (quelques dizaines de secondes) un son qui garde celui de YouTube là où le clip a autre chose
  // (intro, sketch, fin) et met le son de Sona là où c'est le morceau. Même durée que le son de YouTube : quand il est prêt,
  // on y passe en gardant la position. `mix` : « ready », « none » (le morceau ne se retrouve pas dans le clip), « pending ».
  const MIX_POLL_MS = 8000, MIX_POLLS = 45;
  const mixDone = (e) => e.info?.mix === "ready" || e.info?.mix === "none";

  function watchMix(t) {
    const e = entryOf(t);
    if (!e?.info?.available || e.mixTimer || mixDone(e) || (e.mixPolls || 0) >= MIX_POLLS) return;
    e.mixTimer = setTimeout(async () => {
      e.mixTimer = 0;
      e.mixPolls = (e.mixPolls || 0) + 1;
      if (engaged !== trackKey(t) || e !== entryOf(t)) return;
      await fetchInfo(t);
      swapSound(t);
      watchMix(t);
    }, MIX_POLL_MS);
  }

  /** Le son mélangé est prêt alors que le clip joue avec le son de YouTube : même instant, autre fichier. */
  function swapSound(t) {
    const e = entryOf(t);
    if (engaged !== trackKey(t) || !e?.soundPath || !e.info?.audio_path || e.soundPath === e.info.audio_path || audio.paused) return;
    playAt(state.index, { position: audio.currentTime });
  }

  /** Décalage des paroles à appliquer tout seul dans le clip : le morceau y arrive `shift` secondes plus tard (intro). */
  const autoOffset = (t) => {
    const e = entryOf(t);
    return e?.info?.mix === "ready" && Number.isFinite(e.info.shift) ? -e.info.shift : 0;
  };

  /** Le clip et le morceau ne commencent pas au même instant (intro du clip) : le décalage réglé pour les paroles du clip
      (`npSubs.offset`, + = les paroles arrivent plus tôt dans le clip) dit de combien. Passer de l'un à l'autre garde l'endroit où on en est. */
  const clipShift = (t) => (typeof npSubs !== "undefined" ? npSubs.offset(t) : 0);

  /** Où reprendre dans le nouveau son, quand on passe du morceau au clip (`toClip`) ou du clip au morceau. 0 si on arrive à la fin. */
  function resumeAt(t, toClip) {
    const now = audio.currentTime;
    if (!(now > 1) || isSilence()) return 0;
    const at = Math.max(0, toClip ? now - clipShift(t) : now + clipShift(t));
    const length = toClip ? entryOf(t)?.info?.duration_seconds : t.duration_seconds;
    return length && at > length - 3 ? 0 : at;
  }

  function engage(t) {
    const position = resumeAt(t, true);
    setEngaged(trackKey(t));
    if (controls()) store.set("sona.clip", "1");   // suivre une session n'est pas un choix à retenir
    playAt(state.index, { position });
    watchMix(t);
  }

  function disengage() {
    const t = trackOf();
    const position = t ? resumeAt(t, false) : 0;
    setEngaged("");
    store.set("sona.clip", null);
    playAt(state.index, { position });
  }

  /** Le son du clip ne passe pas (adresse introuvable après les essais de l'appli) : retour au morceau. */
  function fallback() {
    const t = trackOf();
    if (!t || engaged !== trackKey(t)) return false;
    const e = entryOf(t);
    const url = sound(t);
    if (e) e.failed = true;
    setEngaged("");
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
    stage.innerHTML = `<canvas class="np-clip-glow" width="48" height="27" aria-hidden="true"></canvas><img class="np-clip-poster" alt=""><video class="np-clip-video" muted playsinline preload="auto" aria-hidden="true"></video>
      <div class="np-clip-scrim" aria-hidden="true"></div><div class="np-clip-note" role="status" aria-live="polite"></div>`;
    glow = stage.querySelector(".np-clip-glow");
    glowCtx = glow.getContext("2d");
    sampler = document.createElement("canvas");   // hors page : 32 × 18 pixels lus pour mesurer la clarté de la scène
    sampler.width = 32; sampler.height = 18;
    samplerCtx = sampler.getContext("2d", { willReadFrequently: true });
    video = stage.querySelector("video");
    // Lue « en CORS » pour que le navigateur laisse échantillonner ses couleurs (le serveur répond déjà aux deux) ; sinon, voir onVideoError.
    video.crossOrigin = "anonymous";
    poster = stage.querySelector(".np-clip-poster");
    note = stage.querySelector(".np-clip-note");
    video.disableRemotePlayback = true;
    video.disablePictureInPicture = !pipOK();
    video.addEventListener("error", onVideoError);
    // Arrêter le shader uniquement après le fondu, quand la vidéo couvre réellement tout le fond.
    video.addEventListener("transitionend", (event) => {
      if (event.propertyName === "opacity") opaque = live && getComputedStyle(video).opacity === "1";
    });
    video.addEventListener("loadedmetadata", () => { applyFit(); tick(true); });
    video.addEventListener("progress", () => { dataAt = performance.now(); });
    video.addEventListener("enterpictureinpicture", () => {
      // L'image est partie dans la fenêtre flottante : la vue du lecteur n'a plus de clip à montrer.
      if (state.npTab === "clip") state.npTab = "lyrics";
      renderNowPlaying();
    });
    video.addEventListener("leavepictureinpicture", () => { paint(); tick(true); });
    video.addEventListener("canplay", () => tick(true));
  }

  function bind() {
    if (bound) return;
    bound = true;
    // `waiting` : l'audio charge, l'image attend avec lui plutôt que de prendre de l'avance.
    for (const ev of ["play", "pause", "seeked", "ratechange", "waiting", "playing", "stalled"]) audio.addEventListener(ev, () => { tick(true); loop(); });
    // Le mélange peut être devenu disponible pendant la pause, après le dernier contrôle.
    audio.addEventListener("playing", () => { const t = trackOf(); if (t && entryOf(t)?.info?.mix === "ready") swapSound(t); });
    document.addEventListener("visibilitychange", () => { if (document.hidden && !pipOn()) pauseVideo(); else tick(true); loop(); });
    addEventListener("resize", () => applyFit());
    // Batterie faible (et pas branchée) : plus d'ambiance, l'image seule.
    navigator.getBattery?.().then((b) => {
      const update = () => { lowPower = !b.charging && b.level < 0.2; };
      update();
      b.addEventListener("chargingchange", update);
      b.addEventListener("levelchange", update);
    }).catch(() => {});
    // Chrome propose lui-même l'image dans l'image quand on quitte l'onglet pendant la lecture, si la page sait la faire.
    try { navigator.mediaSession.setActionHandler("enterpictureinpicture", () => { if (live && pipOK()) togglePip(); }); } catch { /* action inconnue de ce navigateur */ }
  }

  /** Place la scène : plein écran derrière les commandes (ordinateur), ou à la place de la pochette (téléphone). */
  function mount() {
    const np = $("#np");
    if (!np) return;
    stage.classList.remove("held");
    const host = np.classList.contains("mobile") ? $(".np-stage", np) : np;
    if (!host) return;
    if (host === np) { const bg = $(".np-bg", np); if (stage.parentNode !== np || stage.previousElementSibling !== bg) bg?.after(stage); }
    else if (stage.parentNode !== host) host.append(stage);
  }

  function unmount() {
    stage?.classList.remove("held");
    stage?.remove();
    closed();
    setLive(false);
  }

  function closed() {
    if (pipOn()) return;
    clearInterval(ticker);
    ticker = 0;
    pauseVideo();
    // Laisser un retour immédiat au clip, puis libérer le décodeur et le tampon vidéo, sans toucher au son.
    if (srcFor && !releaseTimer) releaseTimer = setTimeout(() => {
      releaseTimer = 0;
      if (!layout() && !pipOn()) resetVideo();
    }, 15000);
  }

  /** Image dans l'image : la scène reste là où elle est (la déplacer fermerait la fenêtre flottante), mais invisible. */
  function hold() { stage.classList.add("held"); livingBg.refresh(); }

  function coversBackground() {
    return opaque && live && stage.dataset.fit !== "contain" && !stage.classList.contains("held") && !isMobile();
  }

  /** La scène à ne pas retirer de la page quand le lecteur se redessine (voir setNpHtml). */
  const kept = (np) => (pipOn() && stage?.parentNode === np ? stage : null);

  function setLive(on) {
    if (on === live) return;
    live = on;
    if (!on && opaque) { opaque = false; if (state.npOpen) livingBg.refresh(); }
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
    // Image dans l'image : les boutons n'existent que devant un clip, et seulement là où le navigateur sait le faire.
    $$('[data-np="fit"]', np).forEach((b) => { b.hidden = !on; });
    $$('[data-np="card"]', np).forEach((b) => { b.hidden = !on || isMobile(); });
    $$('[data-np="pip"]', np).forEach((b) => { b.hidden = !on || !pipOK(); b.classList.toggle("on", pipOn()); b.setAttribute("aria-pressed", String(pipOn())); });
    np.classList.toggle("np-clip-on", !!on);
    paintCard(np);
    npSubs.sync();   // le bouton et les sous-titres suivent le clip (il peut arriver après le rendu du lecteur)
    const e0 = entryOf(t);
    // Le clip n'est plus celui qui joue (titre sans clip, clip quitté) : l'image dans l'image n'a plus rien à montrer.
    if (pipOn() && e0?.info && !e0.loading && !(available(t) && engaged === trackKey(t))) document.exitPictureInPicture().catch(() => {});
    if (!on && !pipOn()) { unmount(); return; }
    if (on) mount(); else hold();
    const cover = t.cover_url ? big(t.cover_url, 600) : "";
    if (poster.dataset.src !== cover) { poster.dataset.src = cover; if (cover) poster.src = cover; else poster.removeAttribute("src"); }
    const e = entryOf(t);
    note.textContent = noteText(e);
    stage.classList.toggle("has-note", !!note.textContent);
    attach(t, e);
    tick(true);
    loop();
  }

  // ── Vidéo ───────────────────────────────────────────────────────────────────────────────────────
  const videoUrl = (e, height) => `${BASE}${e.info.video_path}?token=${encodeURIComponent(token)}&h=${height}`;

  /** Branche la vidéo sur le clip du titre (une seule fois par clip : un nouveau rendu ne la recharge pas). */
  function attach(t, e) {
    if (!e?.info?.available || e.failed || e.videoFailed || engaged !== trackKey(t)) { resetVideo(); return; }
    if (!layout() && !pipOn()) return;
    clearTimeout(releaseTimer);
    releaseTimer = 0;
    const height = e.compat && HEIGHT() > 1080 ? 1080 : HEIGHT();
    const want = `${trackKey(t)}|${e.info.video_id}|${height}`;
    if (srcFor === want) return;
    srcFor = want;
    setLive(false);
    loadedAt = performance.now();
    reloads = 0;
    frozen = { t: -1, at: loadedAt, tries: 0 };
    video.src = videoUrl(e, height);
    video.load();
    loop();
  }

  /** Redemande l'image au serveur (la position se recale ensuite sur le son, dans tick). Après trop d'essais, le son continue seul. */
  function reloadVideo(e, why) {
    if (reloads >= MAX_RELOADS) {
      console.info("[clip] image abandonnée", why);
      e.videoFailed = true;
      resetVideo();
      paint();
      return;
    }
    reloads++;
    console.info("[clip] image redemandée", why, reloads);
    loadedAt = performance.now();
    frozen = { t: -1, at: loadedAt, tries: frozen.tries };
    setLive(false);
    video.load();
  }

  function resetVideo() {
    clearTimeout(releaseTimer);
    releaseTimer = 0;
    clearInterval(ticker);
    ticker = 0;
    srcFor = "";
    setLive(false);
    if (!video?.hasAttribute("src")) return;
    video.pause();
    video.removeAttribute("src");
    video.load();
  }

  // Mode carte : le clip posé sur le fond de Sona. « Automatique » ne le fait que quand l'image ne remplit pas l'écran ;
  // sans carte, une image en réduit est prolongée jusqu'aux bords par ses propres couleurs.
  const SIDES = [["auto", "Automatique"], ["carte", "Carte"], ["image", "Sans carte"]];
  const sidesSetting = () => { const v = store.get("sona.clipSides"); return v === "carte" || v === "image" ? v : "auto"; };
  function setSides(v) {
    store.set("sona.clipSides", v === "carte" || v === "image" ? v : null);
    applyFit();
    toast(`Clip : ${SIDES.find(([k]) => k === sidesSetting())[1]}`);
  }
  /** En carte à l'écran (ou demandée, tant que l'image n'est pas arrivée) ? */
  const isCard = () => (video?.videoWidth ? carded() : sidesSetting() === "carte");
  const toggleCard = () => setSides(isCard() ? "image" : "carte");
  function paintCard(np) {
    if (!np) return;
    const on = np.classList.contains("np-clip-on") && isCard();
    $$('[data-np="card"]', np).forEach((b) => { b.classList.toggle("on", on); b.setAttribute("aria-pressed", String(on)); });
    np.classList.toggle("np-card-forced", on && sidesSetting() === "carte");   // carte choisie : le format n'y change rien
  }

  /** La carte épouse l'image : sa taille suit la forme du clip et la place libre, avec ou sans la colonne à côté
      (clips.css choisit laquelle des deux). */
  function frameCard(vr) {
    const W = stage.clientWidth, H = stage.clientHeight, m = Math.round(Math.min(W, H) * 0.04);
    const column = $("#np-right")?.offsetWidth || 0;
    const np = $("#np");
    // La barre du haut (onglets, boutons) reste au-dessus de la carte (offset* : son glissement quand elle se cache ne compte pas).
    const bar = $("#np .np-top"), top = Math.max(m, bar ? bar.offsetTop + bar.offsetHeight + 8 : 0);
    for (const [name, free] of [["card", W], ["card-side", W - column]]) {
      const w = Math.max(0, Math.min(free - 2 * m, (H - top - m) * vr)), h = w / vr, y = top + (H - top - m - h) / 2;
      // b : ce qui reste sous la carte. Posées sur #np, les commandes (hors de la scène) les lisent aussi.
      for (const [k, v] of Object.entries({ x: (free - w) / 2, y, w, h, b: H - y - h })) np.style.setProperty(`--${name}-${k}`, `${Math.round(v)}px`);
    }
  }

  // Bandes noires incrustées dans la vidéo elle-même (clip carré, vertical ou « cinéma » livré en 16:9) : on ne montre que
  // la vraie image. Une bande n'est retirée que si elle est noire des deux côtés sur la réunion de toutes les
  // images vues : une scène sombre ne fait jamais rogner davantage.
  const BARS_W = 96, BARS_H = 54, BARS_FRAMES = 12, NO_BARS = { x: 0, y: 0 };
  let barsCtx = null, barsKey = "", barsSeen = null, barsFrames = 0, crop = NO_BARS;
  const cropNow = () => (barsKey === engaged ? crop : NO_BARS);

  /** Étendue de ce qui n'est pas noir dans une image (pixels RGBA), ou null si tout est noir. */
  function litBox(px, w, h) {
    let l = w, r = -1, t = h, b = -1;
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
      const i = (y * w + x) * 4;
      if (Math.max(px[i], px[i + 1], px[i + 2]) < 24) continue;
      l = Math.min(l, x); r = Math.max(r, x); t = Math.min(t, y); b = Math.max(b, y);
    }
    return r < 0 ? null : { l, r, t, b };
  }

  /** Part à retirer de chaque côté : à gauche et à droite (x), ou en haut et en bas (y), un seul des deux (le recadrage de
      la vidéo n'en sait pas faire plus). Au-delà des bornes, ce n'est pas une bande mais une image très sombre. */
  function barsOf(box, w, h) {
    const cut = (a, b, size, max) => { const v = Math.min(a, size - 1 - b) / size; return v >= 0.03 && v <= max ? v : 0; };
    const x = cut(box.l, box.r, w, 0.36), y = cut(box.t, box.b, h, 0.3);
    return x >= y ? { x, y: 0 } : { x: 0, y };
  }

  function findBars() {
    if (barsKey !== engaged) { barsKey = engaged; barsSeen = null; barsFrames = 0; crop = NO_BARS; }
    barsCtx ||= Object.assign(document.createElement("canvas"), { width: BARS_W, height: BARS_H }).getContext("2d", { willReadFrequently: true });
    barsCtx.drawImage(video, 0, 0, BARS_W, BARS_H);
    const box = litBox(barsCtx.getImageData(0, 0, BARS_W, BARS_H).data, BARS_W, BARS_H);
    if (!box) return;
    const s = barsSeen || box;
    barsSeen = { l: Math.min(s.l, box.l), r: Math.max(s.r, box.r), t: Math.min(s.t, box.t), b: Math.max(s.b, box.b) };
    if (++barsFrames < BARS_FRAMES) return;
    const next = barsOf(barsSeen, BARS_W, BARS_H);
    if (next.x === crop.x && next.y === crop.y) return;
    crop = next;
    applyFit();
  }

  /** Format de l'image. En « auto », on remplit l'écran sauf si l'image est trop différente de lui (vertical, ultra-large, 4:3) :
      on la montre alors entière. Un clip dont l'image est volontairement renversée ou tournée reste tel que le clip l'a voulu. */
  function applyFit() {
    if (!stage || !video) return;
    let f = fitSetting();
    const vr = video.videoWidth / video.videoHeight, cr = stage.clientWidth / stage.clientHeight;
    if (f === "auto") f = vr > 0 && cr > 0 && (cr / vr > FIT_AUTO_NARROW || vr / cr > FIT_AUTO_MAX) ? "contain" : "cover";
    // Ordinateur : « framed » quand l'image ne couvre pas la scène (en réduit, ou mise en carte) ; « narrow » quand ses
    // bandes sont sur les côtés. Une vidéo à bandes noires incrustées sur les côtés compte comme une image étroite.
    const found = isMobile() ? NO_BARS : cropNow();
    const pillar = found.x > 0 && (fitSetting() === "auto" || fitSetting() === "contain") && vr * (1 - 2 * found.x) < cr * 0.98;
    const reduced = pillar || (f === "contain" && vr > 0 && cr > 0 && Math.abs(vr / cr - 1) > 0.02);
    const side = sidesSetting(), asCard = !isMobile() && vr > 0 && cr > 0 && (side === "carte" || (side === "auto" && reduced));
    const framed = asCard || (!isMobile() && reduced);
    // La carte retire aussi les bandes du haut et du bas ; hors carte, seules celles des côtés (le « cinéma » reste).
    const bars = asCard ? found : pillar ? { x: found.x, y: 0 } : NO_BARS;
    const shown = vr * (1 - 2 * bars.x) / (1 - 2 * bars.y);
    // En carte ou en réduit, le fond de Sona (et le halo) se voient : ils doivent vivre.
    if (framed) f = "contain";
    if (stage.dataset.fit !== f && f === "contain") livingBg.refresh();
    stage.dataset.fit = f;
    stage.classList.toggle("framed", framed);
    stage.classList.toggle("narrow", framed && shown < cr);
    stage.dataset.sides = asCard ? "carte" : "image";
    paintCard($("#np"));
    if (vr > 0) stage.style.setProperty("--clip-w", `${Math.round(stage.clientHeight * shown)}px`);
    stage.classList.toggle("cropped", !!(bars.x || bars.y));
    if (framed) frameCard(shown);
    startGlow();
    // Téléphone : la scène prend la forme de l'image (un clip vertical est plus haut), entre 9:16 et 21:9.
    if (vr > 0) stage.style.setProperty("--clip-ar", Math.min(2.4, Math.max(0.5625, vr)).toFixed(4));
  }

  function cycleFit() {
    const keys = FITS.map(([k]) => k);
    const next = keys[(keys.indexOf(fitSetting()) + 1) % keys.length];
    store.set("sona.clipFit", next === "auto" ? null : next);
    applyFit();
    toast(`Image : ${FITS.find(([k]) => k === next)[1]}`);
  }

  /** Image dans l'image : la vidéo (muette) flotte au-dessus des autres fenêtres ; le son reste celui de l'appli. */
  async function togglePip() {
    if (!video || !pipOK()) return;
    try {
      if (pipOn()) await document.exitPictureInPicture();
      else if (video.readyState < 1) toast("L'image du clip n'est pas encore prête");
      else await video.requestPictureInPicture();
    } catch { toast("L'image dans l'image n'est pas disponible ici"); }
  }

  /** La lumière de l'image : 32 × 18 pixels de la vidéo, 4 fois par seconde. Elle sert à deux choses : le halo flou
      qui remplit les bandes quand l'image est adaptée, et la force du voile derrière les textes (plus fort sur une
      scène claire, plus léger sur une scène sombre). Rien n'est lu si l'ambiance est coupée, l'onglet caché ou
      la vidéo à l'arrêt, et tout s'éteint si le navigateur refuse de lire les pixels. */
  function sample(now) {
    if (now - lastSample < AMBIENT_MS) return;
    lastSample = now;
    if (!ambientOn() || video.readyState < 2 || !samplerCtx) { stage.classList.remove("lit"); return; }
    if (video.paused && stage.classList.contains("lit")) return;
    try {
      samplerCtx.drawImage(video, 0, 0, 32, 18);
      const px = samplerCtx.getImageData(0, 0, 32, 18).data;
      const luma = (from, to) => {
        let sum = 0, n = 0;
        for (let i = from * 32 * 4; i < to * 32 * 4; i += 4) { sum += 0.2126 * px[i] + 0.7152 * px[i + 1] + 0.0722 * px[i + 2]; n++; }
        return sum / n / 255;
      };
      const top = luma(0, 4), bottom = luma(9, 18);
      // Lissé : le voile ne doit pas clignoter d'une scène à l'autre.
      const ease = (cur, goal) => cur + (goal - cur) * 0.4;
      scrim.top = ease(scrim.top, Math.min(0.8, 0.28 + top * 0.6));
      scrim.mid = ease(scrim.mid, Math.min(0.55, 0.22 + bottom * 0.35));
      scrim.end = ease(scrim.end, Math.min(0.94, 0.62 + bottom * 0.4));
      stage.style.setProperty("--scrim-top", scrim.top.toFixed(2));
      stage.style.setProperty("--scrim-mid", scrim.mid.toFixed(2));
      stage.style.setProperty("--scrim-end", scrim.end.toFixed(2));
      stage.classList.add("lit");
      if (!isMobile()) findBars();
      startGlow();
    } catch {
      // Image « tainted » (le serveur n'envoie pas les en-têtes CORS) : on renonce à l'ambiance, le reste marche.
      ambientBlocked = true;
      stage.classList.remove("lit");
    }
  }

  const carded = () => stage.classList.contains("framed") && stage.dataset.sides === "carte";
  /** La vidéo montrée en carte, quand l'ambiance est permise : le fond de Sona en prend les couleurs. */
  const card = () => (live && stage && carded() && ambientOn() ? video : null);
  /** L'énergie des basses (0 à 1), pour la carte et son halo (clips.css). */
  const beat = (energy) => stage?.style.setProperty("--beat", energy.toFixed(3));
  const glowShown = () => !!stage && stage.classList.contains("lit") && stage.dataset.fit === "contain" && video.readyState >= 2 && ambientOn();
  const glowWanted = () => glowShown() && !video.paused && !document.hidden;

  /** Le halo : l'image en tout petit, que le navigateur étire et floute (clips.css). En « image prolongée », chaque
      côté reprend le bord de l'image qu'il touche. */
  function drawGlow() {
    try {
      const { videoWidth: vw, videoHeight: vh } = video, { width: w, height: h } = glow;
      if (!stage.classList.contains("framed") || carded()) {
        const c = carded() ? cropNow() : NO_BARS;   // le halo d'une carte ne reprend pas les bandes noires
        return glowCtx.drawImage(video, vw * c.x, vh * c.y, vw * (1 - 2 * c.x), vh * (1 - 2 * c.y), 0, 0, w, h);
      }
      if (stage.classList.contains("narrow")) {
        // les bords de la vraie image : à l'intérieur des bandes noires quand la vidéo en a (petite marge de sécurité)
        const band = Math.ceil(vw * 0.04), skip = stage.classList.contains("cropped") ? Math.ceil(vw * (cropNow().x + 0.012)) : 0;
        glowCtx.drawImage(video, skip, 0, band, vh, 0, 0, w / 2, h);
        glowCtx.drawImage(video, vw - skip - band, 0, band, vh, w / 2, 0, w / 2, h);
      } else {
        const band = Math.ceil(vh * 0.04);
        glowCtx.drawImage(video, 0, 0, vw, band, 0, 0, w, h / 2);
        glowCtx.drawImage(video, 0, vh - band, vw, band, 0, h / 2, w, h / 2);
      }
    } catch { /* image non dessinable : on garde la précédente */ }
  }

  /** Le halo suit chaque image de la vidéo (au plus GLOW_MS) tant qu'elle joue ; en pause, il garde la dernière. */
  function startGlow() {
    if (!glowShown()) return;
    drawGlow();   // tout de suite : le halo apparaît déjà à la bonne couleur, même en pause
    if (glowRunning || !glowWanted()) return;
    glowRunning = true;
    let last = 0;
    const request = () => (video.requestVideoFrameCallback ? video.requestVideoFrameCallback(frame) : requestAnimationFrame(frame));
    const frame = (now) => {
      if (!glowWanted()) { glowRunning = false; return; }
      if (now - last >= GLOW_MS) { last = now; drawGlow(); }
      request();
    };
    request();
  }

  function pauseVideo() { if (video && !video.paused) video.pause(); }

  function onVideoError() {
    const t = trackOf(), e = entryOf(t);
    if (!e || !srcFor) return;
    // Certains appareils lisent le VP9 mais pas l'AV1. Réessayer en H.264 si le décodeur refuse cette piste.
    if (HEIGHT() > 1080 && !e.compat && (video.error?.code === 3 || (video.error?.code === 4 && !video.crossOrigin))) {
      e.compat = true;
      attach(t, e);
      return;
    }
    // Le serveur n'a pas répondu en CORS (proxy, ancienne version) : l'image se lit sans, l'ambiance de couleurs s'éteint.
    if (video.crossOrigin) {
      video.removeAttribute("crossorigin");
      ambientBlocked = true;
      stage.classList.remove("lit");
      srcFor = "";
      paint();
      return;
    }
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
    const pip = pipOn();
    if (!state.npOpen && !pip) { clearInterval(ticker); ticker = 0; pauseVideo(); return; }  // relancée à la prochaine ouverture
    if ((state.npTab !== "clip" && !pip) || (document.hidden && !pip) || !available(t) || engaged !== trackKey(t) || e.videoFailed) { pauseVideo(); return; }
    // L'image peut mettre un moment à arriver (le serveur la télécharge la première fois) : la pochette reste, avec un message.
    const waiting = video.readyState < 2 && !!video.getAttribute("src");
    const text = noteText(e) || (waiting ? "Chargement du clip…" : "");
    if (!note) return;
    if (note.textContent !== text) note.textContent = text;
    stage.classList.toggle("has-note", !!text);
    const now = performance.now();
    const sounding = !audio.paused && audio.readyState >= 3 && !isSilence();
    // L'image n'arrive pas alors que le son joue : on la redemande plutôt que de laisser la personne passer au titre suivant et revenir.
    // Un premier téléchargement peut prendre plus de 40 s. Espacer les essais après la première relance.
    const timeout = reloads ? 30000 : LOAD_TIMEOUT_MS;
    if (waiting && sounding && !pipOn() && now - loadedAt > timeout) return reloadVideo(e, "chargement trop long");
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
    // Image figée : le son avance, l'image non. D'abord un saut à la bonne position, puis une nouvelle requête. Une image qui
    // attend ses données (connexion lente) n'est pas figée : recharger jetterait tout ce qui est déjà arrivé.
    const starved = video.readyState < 3;
    if (sounding && !video.paused && !video.seeking) {
      if (video.currentTime !== frozen.t) frozen = { t: video.currentTime, at: now, tries: now - lastRecover > 20000 ? 0 : frozen.tries };
      else if (starved ? now - frozen.at > STARVED_MS && now - dataAt > STARVED_MS : now - frozen.at > FREEZE_MS) {
        frozen.at = lastRecover = now;
        frozen.tries++;
        if (frozen.tries === 1) { video.currentTime = want; }
        else return reloadVideo(e, "image figée");
      }
    } else frozen = { t: -1, at: now, tries: frozen.tries };
    if (Math.abs(drift) >= SEEK_DRIFT || (force && Math.abs(drift) > 0.12 && audio.paused)) {
      // Pendant un chargement, chaque saut repart de zéro : on les espace.
      if (force || (!video.seeking && now - lastSeek > (starved ? 8000 : SEEK_EVERY_MS))) { lastSeek = now; video.currentTime = want; }
    } else if (!audio.paused && Math.abs(drift) > NUDGE_DRIFT) {
      video.playbackRate = Math.min(1.12, Math.max(0.88, rate * (1 - drift * 0.7)));
    } else if (video.playbackRate !== rate) video.playbackRate = rate;
    if (audio.paused || audio.readyState < 3 || isSilence()) pauseVideo();
    else if (video.paused && video.readyState >= 2) video.play().catch(() => {});
    setLive(video.readyState >= 2 && !video.seeking);
    if (stage.classList.contains("held") || !live) return;
    sample(now);
  }

  function loop() {
    const active = srcFor && !audio.paused && (pipOn() || (!document.hidden && layout()));
    if (active && !ticker) ticker = setInterval(() => tick(false), TICK_MS);
    else if (!active && ticker) { clearInterval(ticker); ticker = 0; }
  }

  // ── Interface publique ──────────────────────────────────────────────────────────────────────────
  /** Appelée après chaque rendu du lecteur : cherche le clip du titre et met la vue en accord avec ce qui joue. */
  function sync() {
    const t = trackOf();
    const np = $("#np");
    if (!np) return;
    if (!stage && !state.npOpen && !wanted()) return;
    build();
    bind();
    const k = t ? trackKey(t) : "";
    if (k !== key) {
      key = k;
      shown = "";
      srcFor = "";
      if (video) resetVideo();
    }
    // Quand la personne a choisi les clips, le titre en cours et le suivant sont cherchés sans attendre : le suivant démarre sur le sien.
    if (wanted() && may()) {
      if (catalogue(t)) ensure(t);
      const next = state.queue[state.index + 1];
      if (catalogue(next)) ensure(next);
    }
    if (!t || (!state.npOpen && !pipOn())) { paint(); return; }
    ensure(t);
    const e = entryOf(t);
    const known = !!e?.info && !e.loading;
    if (state.npTab === "clip" && (!catalogue(t) || (known && !available(t)))) {
      // Titre sans clip (ou clip illisible) : retour aux paroles ; le prochain titre garde son clip s'il en a un.
      state.npTab = isMobile() ? "art" : "lyrics";
      return renderNowPlaying();
    }
    if (state.npTab === "clip" && engaged !== k && available(t) && may()) return engage(t);
    if (engaged === k && (shown !== k || (isMobile() && state.npTab === "art")) && available(t)) {
      // Le clip joue pour ce titre : la vue s'ouvre dessus, une seule fois (on peut ensuite aller voir les paroles). Sur
      // téléphone, il est à la place de la pochette : revenir à elle, c'est revenir à lui.
      shown = k;
      if (state.npTab !== "clip") { state.npTab = "clip"; return renderNowPlaying(); }
    }
    paint();
  }

  let followed = false;   // le clip vient de la session, pas d'un choix fait ici
  /** Session entre potes : le pilote est passé sur le clip (ou l'a quitté), l'invité suit. */
  function follow() {
    const t = trackOf();
    if (together()) {
      if (!t || !catalogue(t)) return;
      ensure(t);
      if (!available(t) || engaged === trackKey(t)) return;
      if (!followed) toast("Vous regardez le clip ensemble");
      followed = true;
      engage(t);
      if (party.state.paused || party.localPause) audio.pause();
    } else if (followed) {
      followed = false;
      if (state.npTab === "clip") state.npTab = isMobile() ? "art" : "lyrics";
      if (!t || engaged !== trackKey(t)) return;
      const position = resumeAt(t, false);
      setEngaged("");
      playAt(state.index, { position });
    }
  }

  /** Le titre en cours s'écoute en clip, ou va l'être si le serveur en trouve un (sa réponse n'est pas forcément arrivée). */
  const expected = () => { const t = trackOf(); return wanted() && may() && catalogue(t) && entryOf(t)?.info?.available !== false; };

  /** Le clip du titre en cours est celui qu'on entend. */
  const active = () => !!engaged && !!trackOf() && engaged === trackKey(trackOf());

  /** Lance le clip du titre en cours (image et son) et ouvre sa vue. */
  function open() {
    const t = trackOf();
    if (!available(t) || !controls()) return;
    if (pipOn()) document.exitPictureInPicture().catch(() => {});   // le clip revient dans la page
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

  /** Commande d'un autre appareil (le téléphone) : lancer ou quitter le clip du titre en cours. */
  async function remote(on) {
    const t = trackOf();
    if (!t || !catalogue(t)) return;
    if (!on) { if (engaged === trackKey(t)) leave(isMobile()); return; }
    if (engaged === trackKey(t)) return;
    ensure(t);
    // Le serveur cherche le clip (quelques secondes la première fois) : on attend sa réponse avant d'ouvrir.
    for (let i = 0; i < 40 && !available(t) && entryOf(t)?.info?.available !== false; i++) await new Promise((r) => setTimeout(r, 500));
    if (trackOf() && trackKey(trackOf()) === trackKey(t)) {
      if (available(t)) open(); else toast("Pas de clip pour ce titre");
    }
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
      entries.set(trackKey(t), { info, quality: listening(), retries: 0, at: Date.now() });
      srcFor = "";
      setEngaged("");
      toast(info.available ? "Clip écarté : un autre est proposé" : "Clip écarté : pas d'autre clip pour ce titre");
      if (info.available && was) return engage(t);
      if (!info.available && state.npTab === "clip") state.npTab = isMobile() ? "art" : "lyrics";
      if (was) playAt(state.index); else renderNowPlaying();
    } catch (err) { toast(err.message); }
  }

  /** Pour le propriétaire : « ce n'est pas le bon clip » → il donne le lien de la vidéo YouTube qu'il veut. */
  function urlSheet(t) {
    const wrap = openSheet(`<h2 class="sheet-title">Choisir le clip</h2>
      <p class="muted">Colle le lien de la vidéo YouTube de ce titre (youtube.com, youtu.be, music.youtube.com…). Elle devient le clip de « ${esc(t.title)} ».</p>
      <form class="lyr-manual"><label>Lien YouTube<input name="url" type="url" inputmode="url" placeholder="https://www.youtube.com/watch?v=…" autocomplete="off" spellcheck="false" required></label>
      <button class="btn wide" type="submit">Utiliser ce clip</button><p class="muted small-note" role="status" id="clip-url-msg"></p></form>`);
    const form = $("form", wrap);
    form.onsubmit = async (ev) => {
      ev.preventDefault();
      const msg = $("#clip-url-msg", wrap);
      const url = form.url.value.trim();
      if (!url) return;
      msg.textContent = "Vérification de la vidéo…";
      try {
        const info = await api(`/tracks/${encodeURIComponent(t.source)}/${encodeURIComponent(t.source_id)}/clip/url`, {
          method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ url }),
        });
        wrap.close?.();
        applyChosen(t, info);
      } catch (err) { msg.textContent = err.message || "Ce lien ne marche pas."; }
    };
    setTimeout(() => form.url.focus(), 200);
  }

  /** Le serveur a retenu un nouveau clip pour ce titre (choisi à la main) : il remplace l'ancien, et se lance s'il était regardé. */
  function applyChosen(t, info) {
    const was = engaged === trackKey(t);
    entries.set(trackKey(t), { info, quality: listening(), retries: 0, at: Date.now() });
    srcFor = "";
    setEngaged("");
    toast("Clip remplacé");
    if (!sameTrack(t, trackOf())) return;
    if (was || state.npTab === "clip" || wanted()) return engage(t);
    renderNowPlaying();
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

  function setQuality(q) {
    store.set("sona.clipQuality", q ? String(q) : null);
    const t = trackOf(), e = entryOf(t);
    if (e) { e.compat = false; e.videoFailed = false; e.retries = 0; attach(t, e); }
  }

  const received = () => video?.videoHeight && srcFor ? `${video.videoWidth} × ${video.videoHeight} reçus` : "";

  function qualitySheet() {
    actionSheet("Qualité de l'image", [0, ...QUALITIES.slice().reverse()].map((q) => ({
      icon: icon(), label: q ? `${q}p` : "Automatique",
      sub: q === quality() && received() ? received() : q ? (q > 1080 ? "VP9 ou AV1" : "") : `Jusqu'à ${autoHeight()}p`,
      checked: quality() === q,
      run: () => { setQuality(q); toast(q ? `Image demandée en ${q}p` : "Qualité automatique"); },
    })));
  }

  const KINDS = { clip: "Clip officiel", live: "Version live", visualizer: "Visualizer", lyrics: "Vidéo de paroles", audio: "Audio officiel" };
  /** Où en est le mélange son de Sona / son de YouTube (voir plus haut), dit sans détour. */
  const mixText = (i) => i.mix === "ready" ? `actif : le morceau arrive à ${fmt(Math.max(0, Math.round(i.shift)))}, son de Sona ${coverText(i)}`
    : i.mix === "pending" ? "en préparation (le son de YouTube joue en attendant)"
    : i.mix === "none" ? `non : ${i.mix_why || "inconnu"}`
    : "pas encore demandé";

  const coverText = (i) => {
    const runs = i.mix_runs || [], covered = runs.reduce((n, [a, b]) => n + (b - a), 0);
    return !runs.length || !i.duration_seconds ? "" : `sur ${Math.min(100, Math.round((covered / i.duration_seconds) * 100))} % du clip (${runs.map(([a, b]) => `${fmt(a)}–${fmt(b)}`).join(", ")})`;
  };

  /** Ce qu'on entend à cet instant, pour ne pas avoir à le deviner à l'oreille. */
  function hearing(t, i) {
    if (engaged !== trackKey(t)) return "";
    if (!audio.src.includes("/clip-mix")) return "YouTube (le clip entier)";
    return (i.mix_runs || []).some(([a, b]) => audio.currentTime >= a && audio.currentTime < b) ? "Sona" : "YouTube (hors du morceau)";
  }

  function infoSheet(t) {
    const i = entryOf(t)?.info;
    if (!i?.available) return;
    const row = (k, v) => v ? `<div class="cr"><span class="cl">${esc(k)}</span><span class="cv">${v}</span></div>` : "";
    const res = video?.videoWidth ? `${video.videoWidth} × ${video.videoHeight}` : "";
    const wrap = openSheet(`<h2 class="sheet-title">Infos sur le clip</h2><div class="credits light">
      ${row("Titre de la vidéo", esc(i.title))}${row("Chaîne", esc(i.channel))}${row("Type", esc(KINDS[i.kind] || i.kind || ""))}
      ${row("Durée", i.duration_seconds ? esc(fmt(i.duration_seconds)) : "")}${row("Image reçue", esc(res))}${row("Qualité demandée", esc(quality() ? `${quality()}p` : "automatique"))}
      ${row("Identifiant", esc(i.video_id))}${row("Son de Sona dans le clip", esc(mixText(i)))}${row("En ce moment", esc(hearing(t, i)))}</div>
      <div class="share-result"><button class="btn wide" data-clip-open>Voir sur YouTube</button></div>`);
    $("[data-clip-open]", wrap).onclick = () => window.open(`https://www.youtube.com/watch?v=${encodeURIComponent(i.video_id)}`, "_blank", "noopener");
  }

  function menu(t) {
    if (!sameTrack(t, trackOf())) return [];
    if (!available(t)) {
      const e = entryOf(t);
      return isOwner() && catalogue(t) && e?.info && !e.loading
        ? [
          { icon: icon(), label: e.failed ? "Clip illisible : pourquoi ?" : "Pas de clip : pourquoi ?", sub: "Ce que le serveur a répondu pour ce titre", run: () => explain(t) },
          { icon: icons.link || icon(), label: "Choisir le clip (lien YouTube)", sub: "Coller l'adresse de la bonne vidéo", run: () => urlSheet(t) },
        ]
        : [];
    }
    if (!controls()) return [];
    return [
      { icon: icon(), label: engaged === trackKey(t) && state.npTab === "clip" ? "Quitter le clip" : "Voir le clip", run: () => toggle(isMobile()) },
      { icon: icons.sliders || icon(), label: "Qualité de l'image", sub: [quality() ? `${quality()}p` : "Automatique", received()].filter(Boolean).join(" · "), run: qualitySheet },
      !isMobile() && { icon: cardIcon(), label: "Mode carte", sub: isCard() ? "Activé" : "Désactivé", run: toggleCard },
      { icon: icons.sparkles, label: "Infos sur le clip", run: () => infoSheet(t) },
      isOwner() && { icon: icons.link || icon(), label: "Choisir un autre clip (lien YouTube)", sub: "Coller l'adresse de la bonne vidéo", run: () => urlSheet(t) },
      isOwner() && { icon: icons.flag, label: "Mauvais clip ?", sub: "Ce clip n'est plus jamais proposé pour ce titre", run: () => reportWrong(t) },
    ];
  }

  return {
    sync, follow, active, expected, closed, coversBackground, toggle, open, menu, icon, fitIcon, pipIcon, layout, sound, prepare, fallback, cycleFit, togglePip, kept, autoOffset,
    has: (t) => available(t), ownDuration, remote,
    /** Hauteur d'image du clip qui joue pour ce titre, 0 sinon : les autres appareils demandent le même fichier (déjà prêt). */
    height: (t) => { const e = t && engaged === trackKey(t) && entryOf(t); return e?.info?.available ? (e.compat && HEIGHT() > 1080 ? 1080 : HEIGHT()) : 0; }, quality, QUALITIES, autoHeight, setQuality, pip: pipOn, fits: FITS, fit: fitSetting, sidesList: SIDES, sides: sidesSetting, setSides, toggleCard, cardIcon, card, beat,
    bars: (px, w, h) => { const box = litBox(px, w, h); return box && barsOf(box, w, h); },
  };
})();
