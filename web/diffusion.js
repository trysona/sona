/* Diffusion sur un écran : l'appli YouTube de la TV ou de la PS5 joue la musique, Sona sert de télécommande.
   Le serveur parle à l'écran (services/tv_cast.py, rust/src/tv_cast.rs) ; ici on tient la télécommande :
   - tant qu'un écran est choisi, un titre lancé dans Sona part dessus au lieu de jouer ici (comme dans l'app iOS) ;
   - l'écran est vu par le reste de l'interface comme un appareil Relais (`castDevice`) : barre, mini-lecteur, page
     « Appareils » et raccourcis le pilotent sans rien avoir à savoir de plus ;
   - la file de Sona fait foi : ses changements sont envoyés à l'écran, et on suit l'écran quand il avance tout seul ;
   - un seul lecteur à la fois : de la musique lancée ici arrête la diffusion.
   Chargé avant app.js : tout ce qui vient de lui (state, audio, api…) n'est lu qu'à l'appel. */

const CAST_ID = "ecran-youtube";
const CAST = {
  poll: 1500, sending: 800, away: 6000, hidden: 10000,
  start: 15000,          // une vidéo qui n'a pas démarré au bout de ce temps : on le dit
  hold: 5000,            // réponse immédiate gardée à l'écran le temps que la TV la confirme
  giveUp: 10 * 60000,    // YouTube fermé sur l'écran depuis aussi longtemps : la diffusion est finie
  remember: 12 * 3600e3, // au-delà, un rechargement ne reprend plus la diffusion
  tracks: 200,
};

const cast = {
  screen: null, st: null, at: 0, timer: null, run: 0, seq: 0,
  busy: false,      // demande de lecture partie, réponse attendue
  waiting: false,   // l'écran n'a pas encore commencé le titre demandé
  deadline: 0, leaving: "",
  from: 0,          // dernière position connue du titre en cours : là où il reprendra
  hold: null, sig: "", ending: false, endSeen: 0, misses: 0, awaySince: 0, note: "", savedAt: 0,
  dragging: false, drawn: "", box: null, bound: false,
};

const castable = (t) => t && t.source !== "cd";
/** La suite envoyée à l'écran. « Répéter » : rien, pour qu'il s'arrête à la fin du titre et qu'on le relance. */
const castUpcoming = () => (state.repeat ? [] : state.queue.slice(state.index + 1, state.index + CAST.tracks).filter(castable));
const castSig = () => castUpcoming().map(trackKey).join();
const castPath = (what) => `/tv/${encodeURIComponent(cast.screen.screen_id)}/${what}`;
/** L'écran joue bien le titre en cours de Sona. */
const castOurs = () => !!cast.st?.track && sameTrack(cast.st.track, state.queue[state.index]);

/** Ce que joue l'écran, dans la forme de `deviceNow` : titre, pause, position (qui avance). */
function castNow() {
  const t = state.queue[state.index] || null;
  if (!t) return { track: null, paused: true, position: 0 };
  if (cast.waiting) return { track: t, paused: false, position: cast.from };
  if (!castOurs()) return { track: t, paused: true, position: cast.from };
  const { st, hold } = cast;
  const track = { ...t, duration_seconds: st.duration || t.duration_seconds };
  const paused = hold?.paused ?? !["playing", "buffering"].includes(st.state);
  const moving = !paused && !st.ad && st.state !== "buffering";
  const base = hold ? { position: hold.position, at: hold.at } : { position: st.position, at: cast.at };
  const position = base.position + (moving ? (Date.now() - base.at) / 1000 : 0);
  return { track, paused, position: track.duration_seconds ? Math.min(position, track.duration_seconds) : position };
}

/** L'écran, vu comme un appareil Relais. */
function castDevice() {
  if (!cast.screen) return null;
  const t = state.queue[state.index];
  return {
    id: CAST_ID, kind: "tv", name: cast.screen.name, online: true, playing: !castNow().paused,
    volume: cast.st?.volume == null ? null : cast.st.volume / 100,
    shuffle: state.shuffle, repeat: state.repeat ? "one" : "off", liked: t ? state.liked.has(trackKey(t)) : null,
  };
}

/** Un titre lancé maintenant part-il sur l'écran ? Pas en session ni en station : on y suit la musique de quelqu'un. */
const castTakes = () => !!cast.screen && !party.state && !partyGuest();

function castStatus() {
  const { st } = cast;
  if (cast.waiting) return "Envoi…";
  if (cast.misses >= 3) return "Reconnexion…";
  if (st?.screen === false) return "Écran fermé";
  if (!st) return "Connexion…";
  if (st.ad) return "Publicité";
  if (!castOurs()) return st.video_id ? "Autre vidéo" : "En attente";
  return castNow().paused ? "Pause" : st.state === "buffering" ? "Chargement…" : "Lecture";
}

/** Une phrase quand quelque chose cloche, avec quoi faire. */
function castNote() {
  const { st } = cast;
  if (cast.waiting) return "";
  if (cast.misses >= 3) return "Sona ne répond plus : nouvel essai automatique.";
  if (st?.screen === false) return "Ouvre l'appli YouTube sur l'écran, puis appuie sur lecture.";
  if (cast.note) return cast.note;
  if (!state.queue[state.index]) return "Lance un titre dans Sona : il partira sur l'écran.";
  if (st?.video_id && !castOurs()) return "L'écran lit une autre vidéo. Appuie sur lecture pour reprendre ta musique.";
  return "";
}

// ── Lecture ──────────────────────────────────────────────────────────────

/** Lance un titre de la file sur l'écran. Rend `true`, ou le message d'erreur. */
async function castPlayAt(index, { position = 0 } = {}) {
  const t = state.queue[index];
  if (!t || !cast.screen) return false;
  if (!castable(t)) { toast("Un CD ne se lit que sur ce PC"); return "cd"; }
  const seq = ++cast.seq;
  const changed = index !== state.index || !castOurs();
  Object.assign(cast, { busy: true, waiting: true, from: position, hold: null, note: "", leaving: "", ending: false, endSeen: 0 });
  if (changed) trackChanged(index, position); else state.index = index;
  cast.sig = castSig();
  castPaint();
  try {
    await api(castPath("play"), { method: "POST", body: JSON.stringify({ tracks: [t, ...castUpcoming()].map(cleanTrack), position: Math.floor(position) }) });
  } catch (e) {
    if (seq !== cast.seq) return true; // un autre titre a été lancé entre-temps
    Object.assign(cast, { busy: false, waiting: false, note: e.message });
    toast(e.message);
    castPaint();
    castPoll();
    return e.message;
  }
  if (seq !== cast.seq) return true;
  Object.assign(cast, { busy: false, deadline: Date.now() + CAST.start });
  castPoll();
  return true;
}

async function castControl(action, extra = {}) {
  if (!cast.screen) return;
  try { await api(castPath("control"), { method: "POST", body: JSON.stringify({ action, ...extra }) }); }
  catch (e) { cast.hold = null; toast(e.message); }
  setTimeout(castPoll, 500);
}

/** Commandes de la barre, du mini-lecteur, de la page « Appareils », du clavier, d'un autre appareil. */
async function castCommand(action, extra = {}) {
  const now = castNow();
  const st = cast.st;
  if (action === "toggle") action = now.paused ? "play" : "pause";
  switch (action) {
    case "play":
      if (cast.waiting) return true;
      // L'écran s'est arrêté, a été rouvert ou lit autre chose : on lui renvoie le titre, là où il en était.
      if (!castOurs() || !["paused", "playing", "buffering"].includes(st.state)) { await castPlayAt(state.index, { position: now.position }); return true; }
      // falls through
    case "pause":
      if (action === "pause" && now.paused) return true;
      cast.hold = { paused: action === "pause", position: now.position, at: Date.now(), until: Date.now() + CAST.hold };
      castPaint();
      await castControl(action);
      return true;
    case "next":
      if (castOurs() && st.next && !cast.waiting && cast.sig === castSig() && state.queue[state.index + 1]) {
        // Déjà dans la file de l'écran : il enchaîne sans recharger.
        cast.leaving = trackKey(state.queue[state.index]);
        Object.assign(cast, { waiting: true, deadline: Date.now() + CAST.start, from: 0, hold: null, ending: false });
        trackChanged(state.index + 1);
        cast.sig = castSig();
        castPaint();
        await castControl("next");
        return true;
      }
      if (state.index + 1 >= state.queue.length) await extendQueue();
      if (state.queue[state.index + 1]) await castPlayAt(state.index + 1);
      else toast("C'était le dernier titre de la file");
      return true;
    case "previous":
      if (now.position > 3 || state.index <= 0) return castCommand("seek", { position: 0 });
      await castPlayAt(state.index - 1);
      return true;
    case "play_index":
      if (state.queue[extra.index]) await castPlayAt(extra.index);
      return true;
    case "seek":
      if (!Number.isFinite(extra.position)) return false;
      if (!castOurs()) { cast.from = extra.position; castPaint(); return true; }
      cast.hold = { paused: now.paused, position: extra.position, at: Date.now(), until: Date.now() + CAST.hold };
      castPaint();
      await castControl("seek", { seconds: Math.max(0, extra.position) });
      return true;
    case "volume": {
      if (!Number.isFinite(extra.volume)) return false;
      const volume = Math.round(Math.max(0, Math.min(1, extra.volume)) * 100);
      if (st) st.volume = volume;
      await castControl("volume", { volume });
      return true;
    }
    case "shuffle": setShuffle(!state.shuffle); break;
    case "repeat": state.repeat = !state.repeat; break;
    case "like": if (state.queue[state.index]) await toggleLike(state.queue[state.index]); break;
    default: return false;
  }
  castPaint();
  castPoll(); // la file a pu changer : elle part au prochain relevé
  return true;
}

// ── Suivi de l'écran ─────────────────────────────────────────────────────

async function castPoll() {
  clearTimeout(cast.timer);
  if (!cast.screen) return;
  const run = ++cast.run, seq = cast.seq;
  let st = null;
  try { st = await api(castPath("state")); }
  catch (e) {
    if (run !== cast.run) return;
    if (/associe-le/.test(e.message)) { castEnd({ stop: false }); return toast("Cet écran n'est plus associé"); }
    cast.misses++;
  }
  if (run !== cast.run || !cast.screen) return;
  // Un relevé parti avant une nouvelle demande de lecture parle encore de l'ancien titre.
  if (st && seq === cast.seq) { cast.misses = 0; castApply(st); }
  if (!cast.screen || run !== cast.run) return;
  castPaint();
  const away = cast.misses >= 3 || cast.st?.screen === false;
  cast.timer = setTimeout(castPoll, document.hidden ? CAST.hidden : cast.waiting ? CAST.sending : away ? CAST.away : CAST.poll);
}

function castApply(st) {
  const before = castNow(), wasOurs = castOurs(), last = cast.st, elapsed = (Date.now() - cast.at) / 1000;
  const duration = before.track?.duration_seconds || 0;
  Object.assign(cast, { st, at: Date.now() });
  if (cast.busy) return;

  if (st.screen === false) {
    cast.awaySince ||= Date.now();
    if (Date.now() - cast.awaySince > CAST.giveUp) { toast(`Diffusion terminée : ${cast.screen.name} est fermé`); return castEnd({ stop: false }); }
  } else cast.awaySince = 0;

  if (cast.waiting) {
    const arrived = st.track && trackKey(st.track) !== cast.leaving;
    if (arrived) Object.assign(cast, { waiting: false, note: "" });
    else if (Date.now() < cast.deadline) return;
    else {
      cast.waiting = false;
      if (st.screen !== false && !st.track) cast.note = "La vidéo ne démarre pas sur l'écran : essaie le titre suivant, ou relance la lecture.";
    }
  }
  const { hold } = cast;
  if (hold) {
    const said = (st.state === "paused") === hold.paused && Math.abs(st.position - (hold.position + (hold.paused ? 0 : (Date.now() - hold.at) / 1000))) < 3;
    if (said || Date.now() > hold.until) cast.hold = null;
  }

  // Fin naturelle : retenue dans les dernières secondes, car l'écran peut annoncer la suite (ou plus rien) entre deux relevés.
  if (wasOurs && !before.paused && duration && before.position > duration - 6) cast.ending = true;
  if (castOurs()) {
    if (st.position > 0) cast.from = st.position;
    if (cast.ending && st.state !== "ended" && st.duration && st.position < st.duration - 10) cast.ending = false;
    if (st.state === "playing" || st.state === "paused") cast.note = "";
    const heard = st.position - (last?.position ?? st.position);
    if (wasOurs && heard > 0) { state.listened += Math.min(heard, elapsed + 1); countListen(state.queue[state.index], st.duration); }
    // Le dernier titre reste affiché, « terminé » : deux relevés d'affilée, l'état passe aussi par là entre deux vidéos.
    cast.endSeen = cast.ending && st.state === "ended" && !st.next ? cast.endSeen + 1 : 0;
    if (cast.endSeen >= 2) return castFinished();
  } else if (st.track) {
    // L'écran a avancé tout seul dans sa file (ou quelqu'un a pris la télécommande de la TV) : on le suit.
    if (cast.ending && state.repeat) return castFinished();
    const at = (from) => state.queue.findIndex((t, i) => i >= from && sameTrack(t, st.track));
    const index = at(state.index + 1) >= 0 ? at(state.index + 1) : at(0);
    if (index >= 0) {
      const synced = cast.sig === castSig(), bedtime = cast.ending && sleep.endOfTrack;
      Object.assign(cast, { from: st.position, hold: null, ending: false, note: "" });
      trackChanged(index, st.position);
      if (synced) cast.sig = castSig();
      if (bedtime) { setSleep(0); castControl("pause"); toast("Bonne nuit"); }
    }
  } else if (cast.ending && st.screen !== false) {
    if (++cast.endSeen >= 2) return castFinished();
  }

  // La file de Sona a changé (ajout, retrait, ordre, titres trouvés par la radio) : l'écran reçoit la nouvelle suite.
  if (st.track && castSig() !== cast.sig) castSync();
  if (Date.now() - cast.savedAt > 30000) castRemember();
  saveResume();
}

async function castSync() {
  const sig = castSig();
  cast.sig = sig;
  try { await api(castPath("queue"), { method: "PUT", body: JSON.stringify({ tracks: castUpcoming().map(cleanTrack) }) }); }
  catch { if (cast.sig === sig) cast.sig = "?"; } // on réessaie au prochain relevé
}

/** Le titre est fini et l'écran n'a pas de suite : « répéter », la file rallongée depuis, ou la lecture automatique. */
async function castFinished() {
  Object.assign(cast, { ending: false, endSeen: 0, from: 0 });
  if (sleep.endOfTrack) { setSleep(0); castControl("pause"); return toast("Bonne nuit"); }
  if (state.repeat) return castPlayAt(state.index);
  // Un titre introuvable sur YouTube ne bloque pas la file ; trois d'affilée, le problème est ailleurs.
  for (let tries = 0; tries < 3; tries++) {
    if (state.index + 1 >= state.queue.length) await extendQueue();
    if (!cast.screen || !state.queue[state.index + 1]) return;
    const done = await castPlayAt(state.index + 1);
    if (done === true || !/introuvable/i.test(String(done))) return;
  }
}

// ── Commencer, finir, reprendre ──────────────────────────────────────────

function castRemember() {
  cast.savedAt = Date.now();
  store.set("sona.cast", cast.screen ? JSON.stringify({ id: cast.screen.screen_id, who: account?.username || null, at: Date.now() }) : null);
}

function castAttach(screen) {
  clearTimeout(cast.timer);
  Object.assign(cast, {
    screen, st: null, at: Date.now(), busy: false, waiting: false, hold: null, note: "", from: 0, sig: "", ending: false, endSeen: 0, misses: 0, awaySince: 0, drawn: "",
  });
  cast.run++;
  cast.seq++;
}

/** La musique passe sur l'écran, à la même seconde. Elle ne s'arrête ici qu'une fois l'écran d'accord. */
async function castStart(screen) {
  if (party.state || partyGuest()) { toast("Quitte d'abord l'écoute ensemble ou la station"); return false; }
  const position = cast.screen ? castNow().position : audio.currentTime || 0;
  const before = cast.screen;
  if (state.connect.control) { state.connect.control = null; rememberControl(null); }
  castAttach(screen);
  if (state.npOpen) closeNowPlaying();
  if (state.queue[state.index]) {
    const done = await castPlayAt(state.index, { position });
    if (cast.screen !== screen) return false;
    if (done !== true) {
      castAttach(before);
      if (before) castPoll(); else { renderTopbar(); syncPlayState(); }
      return false;
    }
    audio.pause();
  } else castPoll();
  if (before && before.screen_id !== screen.screen_id) api(`/tv/${encodeURIComponent(before.screen_id)}/control`, { method: "POST", body: JSON.stringify({ action: "stop" }) }).catch(() => {});
  castRemember();
  castPaint();
  return true;
}

/** Fin de la diffusion. `here` : la musique continue ici ; `local` : elle joue déjà ici, on n'y touche pas. */
function castEnd({ stop = true, here = false, local = false } = {}) {
  const { screen } = cast;
  if (!screen) return;
  const { position } = castNow();
  if (stop) api(castPath("control"), { method: "POST", body: JSON.stringify({ action: "stop" }) }).catch(() => {});
  castAttach(null);
  castRemember();
  const t = state.queue[state.index];
  if (here && t) playAt(state.index, { position });
  else if (!local && t) {
    // Le lecteur d'ici en était resté au titre d'avant la diffusion : prêt à reprendre où l'écran s'est arrêté.
    audio.preload = "metadata";
    audio.src = playUrl(t);
    if (position > 1) audio.addEventListener("loadedmetadata", () => { audio.currentTime = position; }, { once: true });
  }
  if (cast.box?.isConnected) cast.box.closest(".sheet-wrap")?.close();
  renderTopbar();
  syncPlayState();
  renderDevicesPage();
}

/** Au démarrage : la diffusion continue sans la page, on reprend la télécommande. */
async function castInit() {
  if (!cast.bound) {
    cast.bound = true;
    // Un seul lecteur à la fois (le silence qui débloque le son ne compte pas).
    audio.addEventListener("play", () => { if (cast.screen && !cast.busy && !isSilence()) castEnd({ local: true }); });
    document.addEventListener("visibilitychange", () => { if (!document.hidden) castPoll(); });
    window.addEventListener("online", castPoll);
    document.addEventListener("pointerup", () => { setTimeout(() => { cast.dragging = false; }); });
  }
  let saved = null;
  try { saved = JSON.parse(store.get("sona.cast")); } catch {}
  if (!saved || cast.screen) return;
  if (Date.now() - saved.at > CAST.remember || saved.who !== (account?.username || null)) return store.set("sona.cast", null);
  // Réseau pas encore là (réveil du téléphone) : quelques essais.
  for (let tries = 0; tries < 4; tries++) {
    try {
      const screen = (await api("/tv")).find((s) => s.screen_id === saved.id);
      const st = screen && await api(`/tv/${encodeURIComponent(saved.id)}/state`);
      if (cast.screen || !audio.paused) return;
      // Plus rien de Sona à l'écran : la diffusion est finie, la musique rejoue ici.
      if (!st?.track || st.screen === false || party.state || partyGuest()) return store.set("sona.cast", null);
      castAttach(screen);
      cast.from = audio.currentTime || resumePosition();
      cast.sig = "?"; // la file a pu changer pendant l'absence : elle repart au premier relevé
      castApply(st);
      castPaint();
      return castPoll();
    } catch { await new Promise((r) => setTimeout(r, 2000 * (tries + 1))); }
  }
}

const resumePosition = () => { try { return JSON.parse(store.get("sona.resume"))?.position || 0; } catch { return 0; } };

// ── Affichage ────────────────────────────────────────────────────────────

/** Barre, mini-lecteur, page « Appareils » et feuille : refaits seulement quand quelque chose a changé. */
function castPaint() {
  if (!cast.screen) return;
  const now = castNow(), d = castDevice();
  const drawn = JSON.stringify([d, now.track && trackKey(now.track), Math.round(now.track?.duration_seconds || 0)]);
  if (drawn !== cast.drawn && !cast.dragging && !state.connect.pointerDown) {
    cast.drawn = drawn;
    renderTopbar();
    syncPlayState();
    if (state.connect.open) renderDevices();
    renderDevicesPage();
  } else updateProgress();
  castPaintSheet();
}

function castPaintSheet() {
  const box = cast.box;
  if (!box?.isConnected || !cast.screen) return;
  const now = castNow(), t = now.track, st = cast.st, dur = t?.duration_seconds || 0;
  const set = (sel, text) => { const el = $(sel, box); if (el.textContent !== text) el.textContent = text; };
  const show = (sel, on) => { $(sel, box).hidden = !on; };
  set("[data-cr-status]", castStatus());
  const note = castNote();
  set("[data-cr-note]", note);
  show("[data-cr-note]", note);
  show("[data-cr-now]", t);
  show("[data-cr-ctl]", t);
  show("[data-cr-time]", t && dur);
  if (t) {
    set("[data-cr-title]", t.title);
    set("[data-cr-artist]", t.artist);
    const img = $("[data-cr-now] img", box), src = big(t.cover_url, 120);
    if (img.dataset.src !== src) { img.dataset.src = src; img.src = src; }
  }
  const toggle = $('[data-cr="toggle"]', box), icon = now.paused ? "play" : "pause";
  if (toggle.dataset.icon !== icon) { toggle.dataset.icon = icon; toggle.innerHTML = icons[icon]; toggle.setAttribute("aria-label", now.paused ? "Lecture" : "Pause"); }
  const slide = (el, value, max) => {
    if (cast.dragging) return;
    el.max = max; el.value = value;
    el.style.setProperty("--p", `${max ? (value / max) * 100 : 0}%`);
  };
  if (dur) {
    slide($("#cr-seek", box), now.position, dur);
    if (!cast.dragging) { set("[data-cr-cur]", fmt(now.position)); set("[data-cr-rem]", `-${fmt(Math.max(0, dur - now.position))}`); }
  }
  show("[data-cr-ad]", st?.ad && st.ad_skippable);
  show("[data-cr-volume]", st?.volume != null);
  if (st?.volume != null) slide($("#cr-vol", box), st.volume, 100);
  show('[data-cr="here"]', t);
  show('[data-cr="page"]', t);
}

const castRemoteHtml = () => `<div class="cast-remote" id="cast-remote">
  <div class="cr-head">${icons.tv} <b>${esc(cast.screen.name)}</b><span class="muted" data-cr-status role="status"></span></div>
  <div class="cr-now" data-cr-now><img alt=""><span><b data-cr-title></b><small data-cr-artist></small></span></div>
  <p class="cr-note" data-cr-note role="status"></p>
  <div class="cr-time" data-cr-time><input type="range" class="slider" id="cr-seek" min="0" step="1" aria-label="Position dans le titre"><span data-cr-cur></span><span data-cr-rem></span></div>
  <div class="dp-ctl" data-cr-ctl><button data-cr="previous" aria-label="Précédent">${icons.prev}</button><button data-cr="toggle"></button><button data-cr="next" aria-label="Suivant">${icons.next}</button></div>
  <button class="btn small" data-cr="skip_ad" data-cr-ad>Passer la publicité</button>
  <div class="np-volume" data-cr-volume>${icons.speaker}<input type="range" class="slider" id="cr-vol" min="0" max="100" aria-label="Volume de l'écran"></div>
  <div class="cr-actions"><button class="btn ghost" data-cr="page">Paroles et file</button><button class="btn ghost" data-cr="here">Écouter ici</button><button class="btn ghost danger" data-cr="stop">Arrêter la diffusion</button></div>
</div>`;

function bindCastRemote(wrap) {
  const box = (cast.box = $("#cast-remote", wrap));
  if (!box) return;
  box.onclick = (e) => {
    const action = e.target.closest("[data-cr]")?.dataset.cr;
    if (!action) return;
    haptic();
    if (action === "stop") { castEnd(); toast("Diffusion arrêtée"); }
    else if (action === "here") castEnd({ here: true });
    else if (action === "page") { wrap.close(); go("#/devices"); }
    else if (action === "skip_ad") castControl("skip_ad");
    else castCommand(action);
  };
  box.addEventListener("pointerdown", (e) => { if (e.target.matches("input")) cast.dragging = true; });
  box.oninput = (e) => {
    const el = e.target;
    el.style.setProperty("--p", `${(el.value / el.max) * 100}%`);
    if (el.id === "cr-seek") $("[data-cr-cur]", box).textContent = fmt(+el.value);
  };
  box.onchange = (e) => {
    cast.dragging = false;
    if (e.target.id === "cr-seek") castCommand("seek", { position: +e.target.value });
    else castCommand("volume", { volume: e.target.value / 100 });
  };
  const tick = setInterval(() => (box.isConnected ? castPaintSheet() : clearInterval(tick)), 500);
  castPaintSheet();
}

/** La feuille : la télécommande si on diffuse, les écrans associés, et l'association d'un nouveau. */
async function openCast() {
  let screens = [], failed = "";
  try { screens = await api("/tv"); } catch (e) { failed = e.message || "Serveur injoignable"; }
  const on = (sc) => cast.screen?.screen_id === sc.screen_id;
  const wrap = openSheet(`<h2 class="sheet-title">Diffuser sur un écran</h2>
    ${cast.screen ? castRemoteHtml() : `<p class="muted">L'appli YouTube de ta TV ou de ta PS5 joue la musique, Sona sert de télécommande. ${screens.length ? "Ouvre YouTube sur l'écran, puis choisis-le ici." : "Associe l'écran une fois avec le code qu'il affiche."}</p>`}
    ${failed ? `<p class="cr-note">Tes écrans n'ont pas pu être chargés : ${esc(failed)}</p>` : ""}
    ${screens.length ? `<div class="dev-list cast-list">${screens.map((sc) => `<div class="dev-row ${on(sc) ? "chosen" : ""}" data-screen="${esc(sc.screen_id)}" role="button" tabindex="0">
      <span class="dev-icon">${icons.tv}</span>
      <span class="dev-text"><b>${esc(sc.name || "Écran")}</b><small>${on(sc) ? "En cours de diffusion" : "Appuie pour y envoyer la musique"}</small></span>
      <span></span><button class="dev-more" data-unpair="${esc(sc.screen_id)}" aria-label="Oublier ${esc(sc.name || "cet écran")}">${icons.trash}</button></div>`).join("")}</div>` : ""}
    <div class="menu"><button class="menu-item" data-pair><span class="mi-icon">${icons.plus}</span><span class="mi-text"><span class="mi-label">Associer un écran</span></span></button></div>`);
  const pick = async (row) => {
    const screen = screens.find((x) => x.screen_id === row.dataset.screen);
    if (!screen || on(screen) || wrap._picking) return;
    wrap._picking = true;
    const small = $("small", row), text = small.textContent;
    small.textContent = "Envoi…";
    row.classList.add("busy");
    const done = await castStart(screen);
    wrap._picking = false;
    if (!done) { small.textContent = text; row.classList.remove("busy"); return; }
    if (wrap._closed) return;
    wrap.close();
    openCast();
  };
  $$("[data-screen]", wrap).forEach((row) => {
    row.onclick = (e) => { if (!e.target.closest("[data-unpair]")) pick(row); };
    row.onkeydown = (e) => { if (e.target === row && (e.key === "Enter" || e.key === " ")) { e.preventDefault(); pick(row); } };
  });
  $$("[data-unpair]", wrap).forEach((b) => (b.onclick = async () => {
    const screen = screens.find((x) => x.screen_id === b.dataset.unpair);
    wrap.close();
    if (await confirmSheet(`Oublier ${screen.name || "cet écran"} ? Il faudra un nouveau code pour l'associer.`, "Oublier")) {
      if (on(screen)) castEnd();
      await api(`/tv/${encodeURIComponent(screen.screen_id)}`, { method: "DELETE" }).catch((e) => toast(e.message));
    }
    openCast();
  }));
  $("[data-pair]", wrap).onclick = () => { wrap.close(); castPair(); };
  bindCastRemote(wrap);
}

/** Association par code : une erreur rouvre la saisie avec le code tapé, pour le corriger. */
async function castPair(value = "", error = "") {
  const code = await askText({
    title: "Associer un écran", placeholder: "Code affiché sur la TV", confirm: "Associer", value, numeric: true,
    hint: error || "Sur la TV ou la PS5 : YouTube → Paramètres → Associer avec un code TV. Recopie ici le code affiché.",
  });
  if (!code) return;
  const digits = code.replace(/\D/g, "");
  if (digits.length < 8) return castPair(code, "Code incomplet : recopie tout le code affiché sur la TV.");
  try {
    const got = await api("/tv/pair", { method: "POST", body: JSON.stringify({ code: digits }) });
    toast(`${got.name} associé`);
    openCast();
  } catch (e) { castPair(code, e.message); }
}
