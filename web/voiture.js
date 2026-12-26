/* Mode voiture (`CarMode.swift`) : un écran à très gros boutons par-dessus toute l'appli, qui reste allumé. Rien à viser :
   un glissement à gauche ou à droite change aussi de titre. Le téléphone peut être posé à l'horizontale.
   Chargé avant app.js : tout ce qui vient de lui (state, audio, icons…) n'est lu qu'à l'appel. */
"use strict";

const Voiture = (() => {
  let root = null, lock = null, timer = 0, shown = "";
  const carIcon = () => il("M4 13l1.800-5.200A2.500 2.500 0 0 1 8.200 6h7.600a2.500 2.500 0 0 1 2.400 1.800L20 13M4 13h16a1 1 0 0 1 1 1v4H3v-4a1 1 0 0 1 1-1zM5 18v2M19 18v2M7 15.500h.500M16.500 15.500h.500");

  /** L'écran ne s'éteint pas en route ; le système reprend la main quand la page passe au second plan. */
  async function keepAwake() {
    if (!root || document.visibilityState !== "visible") return;
    try { lock = await navigator.wakeLock?.request("screen"); } catch { lock = null; }
    if (!root) release();
  }
  function release() { lock?.release().catch(() => {}); lock = null; }

  const now = () => {
    const remote = remoteDevice();
    if (remote) { const d = deviceNow(remote); return { t: d.track, paused: d.paused, at: d.position, dur: d.track?.duration_seconds || 0 }; }
    const t = state.queue[state.index];
    return { t, paused: audio.paused, at: audio.currentTime || 0, dur: isFinite(audio.duration) && audio.duration ? audio.duration : t?.duration_seconds || 0 };
  };

  function paint() {
    if (!root) return;
    const { t, paused, at, dur } = now();
    const key = t ? trackKey(t) : "";
    if (key !== shown || !root.dataset.ready) {
      shown = key;
      root.dataset.ready = "1";
      root.classList.toggle("empty", !t);
      const cover = t?.cover_url ? big(t.cover_url, 1000) : "";
      $$("img", root).forEach((img) => { img.hidden = !cover; if (cover) img.src = cover; });
      $(".car-title", root).textContent = t ? t.title : "Rien en lecture";
      $(".car-artist", root).textContent = t ? artistsText(t) : "Appuie sur lecture : ton mix du jour démarre.";
      $$("[data-car=prev], [data-car=next], [data-car=like], [data-car=shuffle]", root).forEach((b) => (b.disabled = !t));
    }
    const after = !remoteDevice() && t && state.queue[state.index + 1];
    $(".car-next", root).textContent = after ? `Ensuite : ${after.title}` : "";
    const liked = !!t && state.liked.has(key);
    set("like", liked, `${liked ? icons.heartFill : icons.heart}<span>${liked ? "Aimé" : "J'aime"}</span>`);
    set("shuffle", !!(remoteDevice() ? remoteDevice().shuffle : state.shuffle), `${icons.shuffle}<span>Aléatoire</span>`);
    set("play", false, paused ? icons.play : icons.pause);
    $('[data-car="play"]', root).setAttribute("aria-label", paused ? "Lecture" : "Pause");
    $(".car-bar i", root).style.transform = `scaleX(${dur ? Math.min(1, at / dur) : 0})`;
    const [from, to] = $$(".car-times span", root);
    from.textContent = fmt(at); to.textContent = fmt(dur);
  }

  function set(name, on, html) {
    const b = $(`[data-car="${name}"]`, root);
    b.classList.toggle("on", on);
    if (b.dataset.html !== html) { b.dataset.html = html; b.innerHTML = html; }
  }

  /** Rien en cours : le premier mix du jour. L'appel part du doigt, le son démarre donc aussi sur iPhone. */
  async function start() {
    try {
      const mix = (await api("/home/mixes")).find((m) => m.tracks.length);
      if (mix) playList(mix.tracks, 0, mix.title); else toast("Cherche un titre pour commencer.");
    } catch (e) { toast(e.message); }
  }

  async function act(name) {
    navigator.vibrate?.(12);
    const { t } = now();
    if (name === "close") return close();
    if (name === "play") { if (t) toggle(); else await start(); }
    else if (name === "next") await next();
    else if (name === "prev") prev();
    else if (name === "like" && t) await toggleLike(t);
    else if (name === "shuffle") toggleOption("shuffle");
    paint();
  }

  function open() {
    if (root) return;
    root = document.createElement("div");
    root.className = "car";
    root.tabIndex = -1;
    root.setAttribute("role", "dialog");
    root.setAttribute("aria-label", "Mode voiture");
    root.innerHTML = `<img class="car-back" alt="" hidden>
      <div class="car-page">
        <div class="car-art"><div><img alt="" hidden>${icons.note}</div></div>
        <div class="car-side">
          <header><button data-car="close" aria-label="Fermer">${icons.down}</button><b>${carIcon()} Mode voiture</b><i></i></header>
          <div class="car-text"><h1 class="car-title"></h1><p class="car-artist"></p><p class="car-next"></p></div>
          <div class="car-bar"><i></i></div><div class="car-times"><span></span><span></span></div>
          <div class="car-main"><button data-car="prev" aria-label="Titre précédent">${icons.prev}</button><button data-car="play"></button><button data-car="next" aria-label="Titre suivant">${icons.next}</button></div>
          <div class="car-extra"><button data-car="like"></button><button data-car="shuffle"></button></div>
        </div>
      </div>`;
    root.addEventListener("click", (e) => { const b = e.target.closest("[data-car]"); if (b && !b.disabled) act(b.dataset.car); });
    let from = null;
    root.addEventListener("pointerdown", (e) => (from = { x: e.clientX, y: e.clientY }));
    root.addEventListener("pointerup", (e) => {
      if (!from) return;
      const x = e.clientX - from.x, y = e.clientY - from.y;
      from = null;
      if (Math.abs(x) > 80 && Math.abs(x) > 2 * Math.abs(y) && now().t) act(x < 0 ? "next" : "prev");
      else if (y > 140 && y > 2 * Math.abs(x)) close();
    });
    shown = "";
    document.body.append(root);
    document.addEventListener("visibilitychange", keepAwake);
    document.addEventListener("keydown", onKey, true);
    paint();
    timer = setInterval(paint, 300);
    keepAwake();
    root.focus({ preventScroll: true });
  }

  function onKey(e) { if (e.key === "Escape") { e.stopPropagation(); close(); } }

  function close() {
    if (!root) return;
    clearInterval(timer);
    document.removeEventListener("visibilitychange", keepAwake);
    document.removeEventListener("keydown", onKey, true);
    release();
    const old = root;
    root = null;
    old.classList.add("out");
    setTimeout(() => old.remove(), 220);
  }

  return { open, close, icon: carIcon };
})();
