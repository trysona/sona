/* Sona : stations publiques (« 100 % PNL »). Le serveur tient l'horloge : tout le monde entend le même moment du même
   titre. Pas de pause commune, pas de saut individuel : on vote. La synchro (liveFollow…) est dans app.js. */

"use strict";

const STATION_EMOJIS = ["🔥", "❤️", "😂", "🙌", "💃", "🎉"];
const stationPath = (suffix = "", code = station.state.code) => `/stations/${encodeURIComponent(code)}${suffix}`;

async function stationEnter(code) {
  const fresh = await api(stationPath("", code));
  if (party.state) partyStop();
  station.gen++;
  live.offsets = [];
  liveSample(fresh.server_time);
  Object.assign(station, { state: fresh, localPause: false, rendered: null, catalog: null, ownReactions: 0, lastReaction: Math.max(0, ...fresh.reactions.map((r) => r.id)) });
  store.set("sona.station", code);
  clearInterval(station.timer);
  station.timer = setInterval(stationClock, 1000);
  stationLoop(station.gen);
  stationFollow();
}

/** `silent` : le jeton n'est plus bon, rien à dire au serveur. */
function stationLeave(silent = false) {
  if (!station.state) return;
  const path = stationPath("/leave");
  station.gen++;
  clearInterval(station.timer);
  station.state = null;
  audio.playbackRate = 1;
  audio.pause();
  store.set("sona.station", null);
  if (!silent) api(path, { method: "POST" }).catch(() => {});
  renderStation();
}

async function stationRestore() {
  const code = store.get("sona.station");
  if (!code || station.state) return;
  try { await stationEnter(code); renderMini(); }
  catch (e) { if (e.status === 404) store.set("sona.station", null); else setTimeout(stationRestore, 5000); }
}

async function stationLoop(gen) {
  while (station.state && gen === station.gen) {
    try {
      const fresh = await api(stationPath(`?since=${station.state.version}&wait=20`));
      if (gen !== station.gen) return;
      stationHandle(fresh);
    } catch {
      if (gen !== station.gen) return;
      await new Promise((r) => setTimeout(r, 2500));
    }
  }
}

function stationHandle(fresh) {
  if (!station.state || fresh.code !== station.state.code || fresh.server_time < station.state.server_time) return;
  station.state = fresh;
  liveSample(fresh.server_time);
  for (const r of fresh.reactions.filter((x) => x.id > station.lastReaction)) {
    if (station.ownReactions > 0 && r.by === myName()) { station.ownReactions--; continue; }
    if (r.age < 8) floatReaction(r.emoji, r.by);
  }
  station.lastReaction = Math.max(station.lastReaction, ...fresh.reactions.map((r) => r.id));
  stationFollow();
  renderStation();
}

function stationFollow() {
  const s = station.state;
  if (s?.track) liveFollow(s, station.localPause, s.name);
}

function stationClock() {
  stationFollow();
  stationTick();
}

/** Couper le son chez soi : la station continue, on revient au direct. */
function stationToggle() {
  station.localPause = !station.localPause;
  if (station.localPause) audio.pause(); else { unlockAudio(); stationFollow(); }
  station.rendered = null;
  renderStation();
}

async function stationPost(suffix, body, method = "POST") {
  try { stationHandle(await api(stationPath(suffix), { method, body: body ? JSON.stringify(body) : undefined })); haptic(); }
  catch (e) { toast(e.message); }
}

// ── Pages ──

async function viewStations() {
  const list = await api("/stations").catch(() => null);
  return page(`<h1 class="page-title">Sessions</h1>${sessionTabs("public")}
    <p class="page-sub">Des stations ouvertes à tous, en direct 24 h/24. On n'y passe pas les titres tout seul : on vote.</p>
    ${list ? list.map((x) => `<a class="station-card" href="#/party/${esc(x.code.toLowerCase())}">
        <img src="${esc(x.track ? big(x.track.cover_url, 200) : "icons/icon-192.png")}" alt="">
        <span class="pt"><b>${esc(x.name)}</b><small>${x.track ? `${esc(x.track.title)} · ${esc(x.track.artist)}` : "Ouverture du répertoire…"}</small>
          <small>${bars()} En direct · ${plural(x.listeners, "auditeur")}${x.catalog_size ? ` · ${plural(x.catalog_size, "titre")}` : ""}</small></span>
        <span class="btn small">${station.state?.code === x.code ? "Ouvrir" : "Écouter"}</span></a>`).join("")
      : `<p class="muted">Les stations sont injoignables pour le moment.</p>`}`);
}

async function viewStation(code) {
  if (station.state?.code !== code) {
    if (party.state && !(await confirmSheet(party.state.is_host && party.state.members.length > 1 ? "Rejoindre la station termine ta session pour tout le monde." : "Quitter ta session pour écouter la station ?", "Rejoindre la station"))) { go("#/party"); return null; }
    if (party.state) await partyLeave();
    unlockAudio();
    try { await stationEnter(code); } catch (e) { toast(e.message); go("#/party/publiques"); return null; }
  }
  station.rendered = null;
  onLeave(() => { station.rendered = null; });
  setTimeout(renderStation);
  return page(`<h1 class="page-title">${esc(station.state.name)}</h1>${sessionTabs("public")}<div id="station-root"></div>`);
}

function stationChoice(c, s, wildcard) {
  return `<button class="station-choice ${c.voted ? "on" : ""} ${wildcard ? "wildcard" : ""}" data-vote="${esc(c.key)}" aria-pressed="${c.voted}" ${s.next || !s.can_participate ? "disabled" : ""}>
    <img src="${esc(big(c.track.cover_url, 120))}" alt=""><span class="pt"><b>${esc(c.track.title)}</b><small>${wildcard ? "Titre au choix" : esc(c.track.album || c.track.artist)}</small></span><span class="n">${icons.up} ${c.votes}</span></button>`;
}

function renderStation() {
  renderMini();
  const root = $("#station-root");
  if (!root) return;
  const s = station.state;
  if (!s) { root.innerHTML = `<p class="muted">Tu n'écoutes plus la station. <a href="#/party/publiques">Revenir aux stations</a></p>`; return; }
  const key = `${s.version}|${station.localPause}`;
  if (station.rendered === key) return;
  station.rendered = key;
  const draft = $("#station-msg", root)?.value || "";
  const hadFocus = document.activeElement?.id === "station-msg";
  const oldList = $(".chat-list", root);
  const atBottom = !oldList || oldList.scrollHeight - oldList.scrollTop - oldList.clientHeight < 40;
  const scroll = oldList?.scrollTop;
  const t = s.track;
  root.innerHTML = !t ? `<p class="muted party-wait">Le répertoire se charge, la station démarre dans un instant…</p>` : `
    <div class="party-now">
      <img src="${esc(big(t.cover_url, 300))}" alt="">
      <div class="pn-text"><span class="eyebrow">${bars()} En direct · ${plural(s.listeners, "auditeur")}</span><b>${esc(t.title)}</b><span class="muted">${esc(t.artist)}</span>${SonaVis.chip(t)}</div>
      <div class="pn-progress"><i id="station-progress"></i></div>
      <div class="pn-actions">
        <button class="btn ghost small ${station.localPause ? "on" : ""}" data-local>${station.localPause ? `${icons.play} Revenir au direct` : `${icons.pause} Couper chez moi`}</button>
        <button class="btn ghost small ${s.skip.voted ? "on" : ""}" data-skip aria-pressed="${s.skip.voted}" ${s.can_participate ? "" : "disabled"}>${icons.next} Passer ce titre ? ${s.skip.votes}/${s.skip.needed}</button>
      </div></div>
    <div class="emoji-row">${STATION_EMOJIS.map((e) => `<button data-react="${e}" aria-label="${e}">${emo(e)}</button>`).join("")}</div>
    <section class="section"><div class="section-head"><h2>Le prochain titre</h2><span class="muted" id="station-closes"></span></div>
      ${s.next ? `<p class="muted">Choisi : <b>${esc(s.next.title)}</b></p>` : ""}
      <div class="station-choices">${s.choices.map((c) => stationChoice(c, s)).join("")}${s.wildcard ? stationChoice(s.wildcard, s, true) : ""}</div>
      ${s.can_participate ? `<button class="btn ghost small" data-pick ${s.next ? "disabled" : ""}>${icons.plus} Choisir un autre titre</button>` : `<p class="muted">Crée un compte pour voter et discuter.</p>`}
      <details class="station-rules"><summary>Les règles du vote</summary><ul>
        <li>Passer : plus de la moitié des auditeurs, deux voix au minimum, pas avant 20 secondes. Seul, on ne passe pas.</li>
        <li>Suivant : une voix chacun. Égalité ou aucune voix : tirage au sort entre les trois.</li>
        <li>Titre au choix : il passe seulement avec deux voix au moins et plus que chacun des trois.</li>
        <li>Le vote ferme 10 secondes avant la fin.</li></ul></details></section>
    <section class="section"><div class="section-head"><h2>Discussion</h2></div>
      <div class="chat-list">${s.messages.map((m, i) => `<div class="msg ${m.mine ? "mine" : ""}">${m.mine ? "" : avatar(m.avatar_url, m.by)}
          <div class="bubble">${m.mine ? "" : `<b>${esc(m.by)}</b>`}${esc(m.text)}</div>
          ${m.mine && !s.is_staff ? "" : `<button class="msg-flag" data-msg-act="${i}" aria-label="Signaler ou supprimer ce message">${icons.flag}</button>`}</div>`).join("") || `<p class="muted">Pas encore de message. Lance la discussion !</p>`}</div>
      <form class="chat-form" ${s.can_participate ? "" : "hidden"}><input class="field" id="station-msg" maxlength="300" placeholder="Écris un message…" aria-label="Message" autocomplete="off" enterkeyhint="send"><button class="btn" type="submit">Envoyer</button></form></section>
    <section class="section"><div class="section-head"><h2>Déjà passés</h2></div>${s.history.length ? trackTable(s.history.slice(0, 8), s.name, { numbers: false }) : `<p class="muted">Rien encore.</p>`}</section>
    <button class="btn ghost danger" data-station-leave>Quitter la station</button>`;
  const input = $("#station-msg", root);
  if (input) { input.value = draft; if (hadFocus) input.focus(); }
  const list = $(".chat-list", root);
  if (list) list.scrollTop = atBottom ? list.scrollHeight : scroll;
  bindPage(root);
  bindStation(root, s);
  stationTick();
}

function bindStation(root, s) {
  const on = (sel, fn) => $$(sel, root).forEach((el) => (el.onclick = () => fn(el)));
  on("[data-local]", stationToggle);
  on("[data-skip]", () => stationPost("/skip"));
  on("[data-vote]", (b) => stationPost("/vote", { key: b.dataset.vote }));
  on("[data-react]", (b) => { floatReaction(b.dataset.react); station.ownReactions++; stationPost("/react", { emoji: b.dataset.react }); });
  on("[data-sv]", () => SonaVis.open(s.track));
  on("[data-pick]", stationPicker);
  on("[data-station-leave]", () => { stationLeave(); go("#/party/publiques"); });
  on("[data-msg-act]", (b) => {
    const m = s.messages[Number(b.dataset.msgAct)];
    actionSheet("Message", [
      !m.mine && { icon: icons.flag, label: "Signaler ce message", danger: true, run: () => SonaParty.reportMessage(s, m, m.id) },
      s.is_staff && { icon: icons.trash, label: "Supprimer le message", danger: true, run: () => stationPost(`/chat/${m.id}`, null, "DELETE") },
      s.is_staff && !m.mine && { icon: icons.mic, label: `Couper le chat de ${m.by}`, sub: "Et retirer ses messages", danger: true, run: () => stationPost("/mute", { member_id: m.user_id, muted: true }) },
    ]);
  });
  const form = $(".chat-form", root);
  if (form) form.onsubmit = async (e) => {
    e.preventDefault();
    const input = $("#station-msg", root);
    const text = input.value.trim();
    if (!text) return;
    input.value = "";
    await stationPost("/chat", { text });
    $("#station-msg")?.focus();
  };
}

/** Le « titre au choix » : tout le répertoire de la station, filtrable. */
async function stationPicker() {
  try { station.catalog = await api(stationPath("/catalog")); } catch (e) { return toast(e.message); }
  const wrap = openSheet(`<h2 class="sheet-title">Choisir un titre</h2><p class="muted small-note">Il faut au moins deux voix, et plus que chacune des trois propositions.</p>
    <input class="field" type="search" placeholder="Chercher dans le répertoire…" aria-label="Chercher un titre" data-q><div class="station-choices station-pick"></div>`);
  const fold = (v) => v.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
  const list = $(".station-pick", wrap);
  const render = () => {
    const q = fold($("[data-q]", wrap).value);
    list.innerHTML = station.catalog.filter((c) => fold(`${c.track.title} ${c.track.album || ""}`).includes(q))
      .map((c) => `<button class="station-choice" data-pick-key="${esc(c.key)}"><img src="${esc(big(c.track.cover_url, 80))}" alt="" loading="lazy"><span class="pt"><b>${esc(c.track.title)}</b><small>${esc(c.track.album || c.track.artist)}</small></span></button>`).join("") || `<p class="muted">Aucun titre.</p>`;
    $$("[data-pick-key]", list).forEach((b) => (b.onclick = () => { wrap.close(); stationPost("/vote", { key: b.dataset.pickKey }); }));
  };
  $("[data-q]", wrap).oninput = render;
  render();
}

function stationTick() {
  const s = station.state;
  if (!s?.track) return;
  const bar = $("#station-progress");
  const dur = s.track.duration_seconds || 210;
  if (bar) bar.style.width = `${Math.min(100, (liveTarget(s) / dur) * 100)}%`;
  const closes = $("#station-closes");
  if (closes) {
    const left = Math.max(0, Math.round(s.closes_in - (liveTarget(s) - s.position)));
    closes.textContent = s.next || !left ? "Vote fermé" : `Vote ouvert encore ${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}`;
  }
}
