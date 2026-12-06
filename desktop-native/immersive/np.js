// Le lecteur « En lecture » : la disposition du site (np-s-*), pilotée par l'app Rust.
const npEl = () => $("#np");

function renderNowPlaying() {
  renderNowPlayingView();
  livingBg.sync();
  npSpectrum.sync();
  npCinema.sync();
  npAmbient.sync();
}

function renderNowPlayingView() {
  const np = npEl();
  const t = state.queue[state.index];
  if (!t) { np.innerHTML = ""; return; }
  const liked = state.liked.has(trackKey(t));
  np.classList.toggle("paused", audio.paused);
  const style = npStyle();
  for (const [key] of NP_STYLES) np.classList.toggle(`np-s-${key}`, key === style);
  np.innerHTML = `
    <div class="np-bg"><img src="${esc(t.cover_url)}" alt=""></div>
    <canvas class="np-spectrum" aria-hidden="true"></canvas>
    ${style === "flow" ? npFlowHtml() : ""}
    <div class="np-clock" id="np-clock"></div>
    <div class="np-top">
      <button class="tbtn" data-np="close" title="Fermer (Échap)">${icons.down}</button>${grip()}
      <div class="np-tabs"><button class="${state.npTab === "lyrics" ? "on" : ""}" data-np="lyrics">Paroles</button><button class="${state.npTab === "queue" ? "on" : ""}" data-np="queue">À suivre</button></div>${grip()}
      <div class="np-top-right"><button class="tbtn" data-np="style" title="Style immersif (V)">${icons.immersive}</button></div>
      <div class="wctl"><button data-np="win-min" aria-label="Réduire"><svg viewBox="0 0 12 12"><path d="M2 6h8"/></svg></button><button data-np="win-max" aria-label="Agrandir"><svg viewBox="0 0 12 12"><rect x="2.5" y="2.5" width="7" height="7"/></svg></button><button data-np="win-close" aria-label="Fermer la fenêtre" class="x"><svg viewBox="0 0 12 12"><path d="M2.5 2.5l7 7M9.5 2.5l-7 7"/></svg></button></div>
    </div>
    <div class="np-body">
      <div class="np-left">
        <img class="np-art" src="${esc(t.cover_url)}" alt="">
        <div class="np-ctrl">
        <div class="np-meta"><div style="min-width:0"><div class="t">${esc(t.title)}</div>
          <div class="a">${artistHtml(t)}${t.album ? ` · ${albumHtml(t)}` : ""}</div></div>
          <button class="tbtn ${liked ? "on" : ""}" data-np="like" title="Bibliothèque">${liked ? icons.heartFill : icons.heart}</button></div>
        <div class="np-progress"><div class="np-seek-wrap"><input type="range" class="slider" id="np-seek" min="0" max="1000" value="0" aria-label="Position"></div>
          <div class="np-times"><span id="np-cur">0:00</span><span id="np-rem">-0:00</span></div></div>
        <div class="np-transport">
          <button class="tbtn small ${state.shuffle ? "on" : ""}" data-np="shuffle">${icons.shuffle}</button>
          <button class="tbtn" data-np="prev">${icons.prev}</button>
          <button class="tbtn big" data-np="toggle" id="np-toggle">${audio.paused ? icons.play : icons.pause}</button>
          <button class="tbtn" data-np="next">${icons.next}</button>
          <button class="tbtn small ${state.repeat ? "on" : ""}" data-np="repeat">${icons.repeat}</button>
        </div>
        <div class="np-dock"><div class="np-volume"><span class="tbtn small vol-icon">${icons.speaker}</span>
          <input type="range" class="slider" id="np-vol" min="0" max="1" step="0.005" value="${host.volume}" style="--p:${host.volume * 100}%" aria-label="Volume"></div></div>
        </div>
      </div>
      <div class="np-right" id="np-right"></div>
    </div>`;
  bindNowPlaying(np, t);
  if (state.npTab === "queue") renderQueue(); else renderLyrics();
  updateProgress();
}

function renderQueue() {
  const box = panelBox();
  if (!box || state.npTab !== "queue") return;
  const row = (t, i, kind) => `<div class="qrow ${kind}" data-q="${i}" role="button"><img src="${esc(t.cover_url)}" alt="" draggable="false">
    <span class="qmeta"><div class="t">${esc(t.title)}</div><div class="s">${esc(t.artist)}</div></span><span class="qd">${kind === "now" ? bars() : ""}</span></div>`;
  const past = state.queue.slice(Math.max(0, state.index - 3), state.index), upcoming = state.queue.slice(state.index + 1, state.index + 81);
  box.innerHTML = `<div class="queue scroll"><div class="q-head"><div><h3>À suivre</h3></div></div>
    ${past.length ? `<div class="q-sec">Déjà écoutés</div>${past.map((t, k) => row(t, state.index - past.length + k, "past")).join("")}` : ""}
    <div class="q-sec">En lecture</div>${row(state.queue[state.index], state.index, "now")}
    <div class="q-sec">À suivre${upcoming.length ? ` · ${upcoming.length}` : ""}</div>
    ${upcoming.length ? upcoming.map((t, k) => row(t, state.index + 1 + k, "next")).join("") : `<p class="q-empty">Rien en attente.</p>`}</div>`;
  box.onclick = (e) => { const r = e.target.closest("[data-q]"); if (r) playAt(+r.dataset.q); };
  $(".qrow.now", box)?.scrollIntoView({ block: "center" });
}

function updateProgress() {
  const dur = audio.duration || 0;
  const pct = dur ? Math.min(100, (audio.currentTime / dur) * 100) : 0;
  const seek = $("#np-seek");
  if (seek && !seek._dragging) { seek.value = pct * 10; seek.style.setProperty("--p", `${pct}%`); }
  const cur = $("#np-cur"), rem = $("#np-rem");
  if (cur) cur.textContent = fmt(audio.currentTime);
  if (rem) rem.textContent = `-${fmt(Math.max(0, dur - audio.currentTime))}`;
}

function bindNowPlaying(np, t) {
  np.onclick = (e) => {
    const flow = e.target.closest("[data-flow]");
    if (flow) return playAt(+flow.dataset.flow);
    const act = e.target.closest("[data-np]")?.dataset.np;
    if (!act) return;
    if (act === "lyrics" || act === "queue") { state.npTab = act; renderNowPlaying(); }
    else if (act === "style") { e.stopPropagation(); styleSheet(); }
    else if (act === "like") send({ cmd: "like" });
    else send({ cmd: act });
  };
  np.onpointerdown = (e) => { if (e.button === 0 && e.target.closest("[data-drag], .np-top") && !e.target.closest("button, input")) send({ cmd: "drag" }); };
  const seek = $("#np-seek", np);
  seek.oninput = () => { seek._dragging = true; seek.style.setProperty("--p", `${seek.value / 10}%`); };
  seek.onchange = () => { seek._dragging = false; send({ cmd: "seek", fraction: seek.value / 1000 }); };
  const vol = $("#np-vol", np);
  vol.oninput = () => { host.volume = +vol.value; vol.style.setProperty("--p", `${vol.value * 100}%`); send({ cmd: "volume", value: +vol.value }); };
}

/** Choix de la disposition et du fond (les mêmes listes que le site). */
function styleSheet() {
  $(".np-sheet")?.remove();
  const sheet = document.createElement("div");
  sheet.className = "np-sheet";
  const opt = (kind, [key, name, hint], on) => `<button class="np-style-opt ${on ? "on" : ""}" data-${kind}="${key}"><span class="np-${kind === "style" ? "style" : "shader"}-thumb np-${kind === "style" ? "style" : "shader"}-thumb-${key}"><i></i><i></i><i></i></span><span class="np-style-text"><b>${esc(name)}</b><small>${esc(hint)}</small></span></button>`;
  sheet.innerHTML = `<div class="np-sheet-in"><h2 class="sheet-title">Style immersif</h2>
    <h3 class="np-sec">Disposition <small>V pour changer</small></h3><div class="np-styles">${NP_STYLES.map((s) => opt("style", s, s[0] === npStyle())).join("")}</div>
    <h3 class="np-sec">Fond animé <small>B pour changer</small></h3><div class="np-styles np-shaders">${NP_SHADERS.map((s) => opt("shader", s, s[0] === npShader())).join("")}</div></div>`;
  sheet.onclick = (e) => {
    const layout = e.target.closest("[data-style]")?.dataset.style, shader = e.target.closest("[data-shader]")?.dataset.shader;
    if (!layout && !shader) { if (e.target === sheet) sheet.remove(); return; }
    if (layout) store.set("sona.npStyle", layout); else store.set("sona.npShader", shader);
    sheet.remove(); renderNowPlaying(); styleSheet();
  };
  document.body.append(sheet);
  const tint = npEl().style.getPropertyValue("--np-tint");
  if (tint) sheet.style.setProperty("--np-tint", tint);
}

const cycle = (list, get, key) => { const keys = list.map(([k]) => k); store.set(key, keys[(keys.indexOf(get()) + 1) % keys.length]); renderNowPlaying(); };
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") { if ($(".np-sheet")) $(".np-sheet").remove(); else send({ cmd: "close" }); }
  else if (e.key === "v" || e.key === "V") cycle(NP_STYLES, npStyle, "sona.npStyle");
  else if (e.key === "b" || e.key === "B") cycle(NP_SHADERS, npShader, "sona.npShader");
  else if (e.key === " ") { e.preventDefault(); send({ cmd: "toggle" }); }
});

// ── Ce que Rust envoie ──────────────────────────────────────────────────────
const host = {
  volume: 1,
  /** Titre, file, paroles, boutons : tout l'état qui change rarement. */
  set(s) {
    state.base = s.base || 0;
    state.queue = s.queue; state.index = s.index - state.base;
    const now = state.queue[state.index];
    state.liked = new Set(s.liked && now ? [trackKey(now)] : []);
    state.shuffle = s.shuffle; state.repeat = s.repeat;
    host.volume = s.volume;
    audio.paused = !s.playing; audio.duration = s.duration; audio.currentTime = s.position;
    if (s.lyrics === null) { state.lyrics = null; state.lastLyric = -1; }
    else if (s.lyrics) applyLyrics(s.lyrics);
    renderNowPlaying();
  },
  /** La pochette du titre en cours, lisible d'ici (pour en tirer les couleurs du fond). */
  cover(url) {
    const t = state.queue[state.index];
    if (t) { t.cover_url = url; renderNowPlaying(); }
  },
  /** Position, pause et kick : environ quinze fois par seconde. */
  tick(position, playing, pulse) {
    const was = audio.paused;
    audio.currentTime = position; audio.paused = !playing; sound.pulse = pulse;
    if (was !== audio.paused) {
      npEl().classList.toggle("paused", audio.paused);
      const b = $("#np-toggle"); if (b) b.innerHTML = audio.paused ? icons.play : icons.pause;
      fire(audio.paused ? "pause" : "play");
      livingBg.sync(); syncLyrics(true);
    }
    updateProgress();
    if (!audio.paused) syncLyrics();
  },
};
document.documentElement.classList.add("desktop");
document.body.classList.add("np-open");
send({ cmd: "ready" });

function applyLyrics(lyrics) {
  const lines = lyrics?.lines || [];
  const synced = !!lyrics?.synced;
  const pace = synced ? lyricsPace(lines) : 0.085;
  if (synced) lines.forEach((l, i) => { if (l.text) l.timed = timedWords(l, nextLyricTime(lines, i), pace); });
  state.lyrics = {
    lines, synced, instrumental: !!lyrics?.instrumental,
    sync: lyrics?.sync || (synced ? "line" : "none"), source: lyrics?.source || null,
    approximate: !!lyrics?.approximate,
  };
  state.lastLyric = -1;
  if (panelTab() === "lyrics" && $("#np-right")) renderLyrics();
}
