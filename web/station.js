/* Sona : les écrans des sessions (entre potes et stations publiques) et la vie d'une station. Sur une station, le serveur
   tient l'horloge : pas de pause commune ni de saut individuel, on vote. La synchro (liveFollow…) et le pilotage de
   l'écoute entre potes sont dans app.js. */

"use strict";

const stationPath = (suffix = "", code = station.state.code) => `/stations/${encodeURIComponent(code)}${suffix}`;

async function stationEnter(code) {
  const fresh = await api(stationPath("", code));
  if (party.state) partyStop();
  station.gen++;
  live.offsets = [];
  liveSample(fresh.server_time);
  Object.assign(station, { state: fresh, at: Date.now(), localPause: false, tab: fresh.soiree ? "album" : "vote", catalog: null, ownReactions: 0, lastReaction: Math.max(0, ...fresh.reactions.map((r) => r.id)) });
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
  const playing = !!station.state.track;
  station.gen++;
  clearInterval(station.timer);
  station.state = null;
  stationUi();
  audio.playbackRate = 1;
  if (playing) audio.pause();
  store.set("sona.station", null);
  if (!silent) api(path, { method: "POST" }).catch(() => {});
  renderStation();
}

async function stationRestore() {
  const code = store.get("sona.station");
  // Une salle ouverte par l'adresse passe avant la reprise : les deux se marcheraient dessus.
  if (!code || station.state || /^#\/party\/[a-z]{3}$/i.test(location.hash)) return;
  try { await stationEnter(code); renderMini(); }
  catch (e) { if (e.status === 404) store.set("sona.station", null); else setTimeout(stationRestore, 5000); }
}

async function stationLoop(gen) {
  while (station.state && gen === station.gen) {
    try {
      const fresh = await api(stationPath(`?since=${station.state.version}&wait=20`));
      if (gen !== station.gen) return;
      stationHandle(fresh);
    } catch (e) {
      if (gen !== station.gen) return;
      if (e.status === 404) { stationLeave(true); toast("Cette salle n'existe plus"); return; }
      await new Promise((r) => setTimeout(r, 2500));
    }
  }
}

function stationHandle(fresh) {
  if (!station.state || fresh.code !== station.state.code || fresh.server_time < station.state.server_time) return;
  station.state = fresh;
  station.at = Date.now();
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
  stationUi();
  if (s?.track) liveFollow(s, station.localPause, s.name);
}

/** En direct, seule la pause existe : la feuille de style retire le reste (`.on-station`), et le clip n'a pas d'horloge commune. */
function stationUi() {
  const on = !!station.state?.track;
  document.documentElement.classList.toggle("on-station", on);
  if (on && state.npTab === "clip") state.npTab = isMobile() ? "art" : "lyrics";
}

function stationClock() {
  stationFollow();
  stationTick();
}

/** Couper le son chez soi : la station continue, on revient au direct. */
function stationToggle() {
  // Son bloqué par le navigateur : ce toucher le lance.
  if (!station.localPause && audio.paused) { unlockAudio(); return livePlay(); }
  station.localPause = !station.localPause;
  if (station.localPause) audio.pause(); else { unlockAudio(); stationFollow(); }
  renderStation();
}

async function stationPost(suffix, body, method = "POST") {
  try { stationHandle(await api(stationPath(suffix), { method, body: body ? JSON.stringify(body) : undefined })); haptic(); }
  catch (e) { toast(e.message); }
}

// ── Les salles : ce que les deux écrans partagent ──

/** Les deux parties de l'écran « Sessions ». */
const sessionTabs = (on) => `<h1 class="page-title">Sessions</h1><nav class="segmented session-tabs" aria-label="Type de sessions"><a href="#/party" class="${on === "friends" ? "on" : ""}">Entre potes</a><a href="#/party/publiques" class="${on === "public" ? "on" : ""}">Publiques</a></nav>`;

/** Remplace une zone seulement quand `key` change : rien ne clignote et un clic en cours n'est pas perdu. Les actions
    posées dans `bind` relisent l'état au moment du clic, la zone pouvant dater. */
function paint(el, key, html, bind) {
  if (!el || el._key === key) return;
  el._key = key;
  el.innerHTML = typeof html === "function" ? html() : html;
  bind?.(el);
}
const paintHtml = (el, html, bind) => paint(el, html, html, bind);
const onAll = (root, selector, run) => $$(selector, root).forEach((el) => (el.onclick = () => run(el)));

/** La charpente d'une salle, construite une fois : en-tête, scène (le titre en cours), côté (onglets et discussion). */
function roomShell(root, id) {
  if (root.dataset.room !== id) {
    root.dataset.room = id;
    root.innerHTML = `<div class="room-wrap"><div class="room">
      <header class="room-head"></header>
      <div class="room-stage">
        <div class="rs-now"></div>
        <div class="rs-live"><div class="rs-bar"><i></i></div>
          <div class="rs-times"><span class="rs-pos">0:00</span><span class="rs-status" role="status"></span><span class="rs-dur">0:00</span></div>
          <button class="btn rs-unblock" data-unblock hidden>${icons.play} Toucher pour entendre</button></div>
        <div class="rs-actions"></div>
        <div class="emoji-row">${PARTY_EMOJIS.map((e) => `<button data-react="${e}" aria-label="Réagir ${e}">${emo(e)}</button>`).join("")}</div>
      </div>
      <div class="room-side">
        <div class="segmented room-tabs" role="tablist"></div>
        <div class="room-panel"></div>
        <form class="chat-form" hidden><input class="field" id="room-msg" maxlength="300" placeholder="Écris un message…" aria-label="Message" autocomplete="off" enterkeyhint="send"><button class="btn small" type="submit">Envoyer</button></form>
      </div></div></div>`;
    $("[data-unblock]", root).onclick = (e) => { e.currentTarget.hidden = true; live.blocked = false; unlockAudio(); livePlay(); };
  }
  return Object.fromEntries(["head", "stage", "now", "live", "actions", "react", "tabs", "panel", "form"].map((k) =>
    [k, $({ head: ".room-head", stage: ".room-stage", now: ".rs-now", live: ".rs-live", actions: ".rs-actions", react: ".emoji-row", tabs: ".room-tabs", panel: ".room-panel", form: ".chat-form" }[k], root)]));
}

function roomNow(zone, t, extra, empty, bind) {
  paintHtml(zone.now, t ? `<img src="${esc(big(t.cover_url, 600))}" alt=""><div class="rs-text"><h2>${esc(t.title)}</h2><p>${esc(artistsText(t))}</p>${extra || ""}</div>`
    : `<p class="rs-empty">${empty}</p>`, bind);
  zone.live.hidden = zone.react.hidden = !t;
}

function roomTabs(zone, tabs, current, pick) {
  paintHtml(zone.tabs, tabs.map(([k, label]) => `<button role="tab" aria-selected="${current === k}" data-tab="${k}" class="${current === k ? "on" : ""}">${label}</button>`).join(""),
    (el) => onAll(el, "[data-tab]", (b) => pick(b.dataset.tab)));
}

/** La discussion reste en bas quand on y était ; remonter pour relire n'est pas annulé par un nouveau message. */
function roomChat(panel, messages, canFlag, bindFlags) {
  const list = $(".chat-list", panel);
  const stick = !list || list.scrollHeight - list.scrollTop - list.clientHeight < 40;
  const top = list?.scrollTop;
  const html = `<div class="chat-list">${messages.map((m, i) => `<div class="msg ${m.mine ? "mine" : ""}">${m.mine ? "" : avatar(m.avatar_url, m.by)}
      <div class="bubble">${m.mine ? "" : `<b>${esc(m.by)}</b>`}${esc(m.text)}</div>
      ${canFlag(m) ? `<button class="msg-flag" data-msg-act="${i}" aria-label="Signaler ou supprimer ce message">${icons.flag}</button>` : ""}</div>`).join("")
    || `<p class="muted">Pas encore de message. Lance la discussion !</p>`}</div>`;
  if (panel._key === html) return;
  paintHtml(panel, html, bindFlags);
  const now = $(".chat-list", panel);
  now.scrollTop = stick ? now.scrollHeight : top;
}

function roomHistory(panel, tracks, name) {
  paint(panel, `history:${tracks.map(trackKey).join()}`, () => (tracks.length ? trackTable(tracks, name, { numbers: false, showAlbum: false }) : `<p class="muted">Les titres déjà joués apparaîtront ici.</p>`), bindPage);
}

function roomForm(zone, send) {
  zone.form.onsubmit = async (e) => {
    e.preventDefault();
    const input = $("#room-msg", zone.form);
    const text = input.value.trim();
    if (!text) return;
    input.value = "";
    // Refusé (trop vite, terme interdit) : le texte revient au lieu de se perdre.
    if (!(await send(text)) && !input.value) input.value = text;
    input.focus();
  };
}

/** Chaque seconde, sans rien redessiner : avancement et état de la synchro. */
function roomTick(s, { guest, held, who }) {
  const root = $(".room");
  if (!root || !s?.track) return;
  const same = sameTrack(s.track, state.queue[state.index]);
  const dur = s.track.duration_seconds || (same && isFinite(audio.duration) ? audio.duration : 0);
  const at = dur ? Math.min(dur, liveTarget(s)) : liveTarget(s);
  $(".rs-bar i", root).style.width = dur ? `${(at / dur) * 100}%` : "0";
  $(".rs-pos", root).textContent = fmt(at);
  $(".rs-dur", root).textContent = dur ? fmt(dur) : "";
  const stopped = s.paused || held;
  const ok = !guest || (same && !audio.paused && Math.abs(audio.currentTime - liveTarget(s)) <= 1.5);
  const status = $(".rs-status", root);
  status.className = `rs-status ${!stopped && ok ? "ok" : ""}`;
  status.textContent = held ? "En pause chez toi" : s.paused ? "En pause" : !guest ? "En direct" : ok ? `Calé sur ${who}` : "On te recale…";
  $("[data-unblock]", root).hidden = !(live.blocked && !stopped && audio.paused);
}

/** Le navigateur vient de refuser le son : le bouton apparaît tout de suite. */
function liveTickPage() {
  if (station.state) stationTick(); else partyTick();
  renderMini();
}

// ── Entre potes ──

async function viewParty(code) {
  if (code === "publiques") return viewStations();
  if (code?.length === 3) return viewStation(code.toUpperCase());
  if (code && party.state?.code !== code.toUpperCase()) {
    try {
      // Invitation privée (lien à durée limitée) : le serveur la vérifie ; elle ne sert qu'une fois ici.
      const invite = store.get("sona.partyInvite");
      store.set("sona.partyInvite", null);
      const fresh = await api(`/party/${encodeURIComponent(code.toUpperCase())}/join`, { method: "POST", body: JSON.stringify(invite ? { invite } : {}) });
      if (party.state) partyStop();
      await partyEnter(fresh);
    } catch (e) { toast(e.message); }
  }
  let active = party.state ? [] : await api("/party/active").catch(() => []);
  party.active = active;
  // La liste des amis en session reste à jour tant qu'on est sur l'écran.
  const timer = setInterval(async () => {
    if (party.state || document.hidden) return;
    active = await api("/party/active").catch(() => active);
    party.active = active;
    renderParty();
  }, 8000);
  onLeave(() => clearInterval(timer));
  setTimeout(renderParty);
  return page(`<div id="party-root"></div>`);
}

function renderLobby(root) {
  delete root.dataset.room;
  // La charpente du salon ne se redessine pas : le code en train d'être tapé reste.
  if (!$(".lobby", root)) {
    root.innerHTML = `${sessionTabs("friends")}<div class="lobby">
      <p class="lobby-pitch">Le même son, au même moment, chacun chez soi.</p>
      <div class="lobby-start"><button class="btn big" data-party-create>${icons.plus} Lancer une session</button>
        <form class="lobby-join"><input class="field" name="code" maxlength="5" placeholder="CODE" aria-label="Code de la session" autocomplete="off" autocapitalize="characters" spellcheck="false"><button class="btn big ghost" type="submit">Rejoindre</button></form></div>
      <div class="lobby-friends"></div>
      <div class="soiree-slot"></div>
      <p class="muted lobby-how">Tu lances, tu choisis la musique. Tes amis proposent des titres, votent, discutent et réagissent. Tu peux leur ouvrir les commandes ou passer la main.</p></div>`;
    $("[data-party-create]", root).onclick = async () => {
      unlockAudio();
      try { await partyEnter(await api("/party", { method: "POST" })); } catch (e) { toast(e.message); }
    };
    soireeSlot($(".soiree-slot", root));
    $(".lobby-join", root).onsubmit = (e) => {
      e.preventDefault();
      const code = e.target.elements.code.value.toUpperCase().replace(/[^A-Z]/g, "");
      if (code.length !== 5) return toast("Le code d'une session fait 5 lettres");
      unlockAudio();
      go(`#/party/${code}`);
    };
  }
  const friends = (party.active || []).filter((p) => !p.joined);
  paintHtml($(".lobby-friends", root), friends.length ? `<h2>En ce moment chez tes amis</h2>${friends.map((p) => `<button class="live-row" data-party-code="${esc(p.code)}">
      ${p.track?.cover_url ? `<img src="${esc(big(p.track.cover_url, 120))}" alt="">` : avatar(p.host_avatar_url, p.host_name || "?")}
      <span class="pt"><b>${esc(p.host_name || "Un ami")}</b><small>${p.track ? `${esc(p.track.title)} · ${esc(p.track.artist)}` : "Rien ne joue encore"}</small></span>
      <span class="live-count">${icons.headphones} ${p.members}</span><span class="btn small">Rejoindre</span></button>`).join("")}` : "",
    (el) => onAll(el, "[data-party-code]", (b) => { unlockAudio(); go(`#/party/${b.dataset.partyCode}`); }));
}

const partyPost = async (path, body, method = "POST") => {
  try { partyHandle(await api(partyPath(path), { method, body: body ? JSON.stringify(body) : undefined })); return true; }
  catch (e) { toast(e.message); return false; }
};

function renderParty() {
  renderMini();
  const root = $("#party-root");
  if (!root) return;
  const s = party.state;
  if (!s) return renderLobby(root);
  const zone = roomShell(root, s.code);
  const host = s.is_host, pilot = partyPilot();
  const chatting = party.tab === "chat";
  if (chatting) party.unread = 0;

  const access = { friends: "amis seulement", invite: "sur invitation", link: "ouverte avec le code" }[s.access];
  const sub = [plural(s.members.length, "personne"), access, s.locked && "verrouillée"].filter(Boolean).join(" · ");
  paintHtml(zone.head, `<div class="rh-title"><h1>${host ? "Ta session" : `Session de ${esc(s.host_name || "un ami")}`}</h1><p class="muted">${sub}</p></div>
    <div class="rh-actions"><button class="rh-code" data-party-copy title="Copier le code" aria-label="Copier le code ${esc(s.code)}">${esc(s.code)}</button>
      <button class="btn small" data-party-share>${icons.share} Inviter</button>
      ${host && SonaParty.supported(s) ? `<button class="btn ghost small" data-party-settings aria-label="Réglages">${icons.gear}</button>` : ""}
      <button class="btn ghost small danger" data-party-leave>${host ? "Terminer" : "Quitter"}</button></div>`, (el) => {
    onAll(el, "[data-party-copy]", () => navigator.clipboard?.writeText(party.state.code).then(() => toast("Code copié")).catch(() => toast(party.state.code)));
    onAll(el, "[data-party-share]", () => partyInviteSheet(party.state));
    onAll(el, "[data-party-settings]", () => SonaParty.settingsSheet(party.state));
    onAll(el, "[data-party-leave]", partyAskLeave);
  });

  roomNow(zone, s.track, "", host ? "Lance un titre (recherche, playlist, radio…) : il démarre chez tout le monde." : `En attente du premier titre de ${esc(s.host_name || "l'hôte")}…`);

  const control = (action, icon, label, cls = "") => `<button class="rs-btn ${cls}" data-pc="${action}" aria-label="${label}" title="${label}">${icon}</button>`;
  const transport = [partyMay("change_track") && control("previous", icons.prev, "Titre précédent"),
    partyMay("pause") && control(s.paused ? "play" : "pause", s.paused ? icons.play : icons.pause, s.paused ? "Lecture pour tous" : "Pause pour tous", "main"),
    partyMay("change_track") && control("next", icons.next, "Titre suivant")].filter(Boolean).join("");
  const note = host && !pilot ? "Ta session est pilotée par un autre appareil."
    : !host && s.host_away ? `${esc(s.host_name || "L'hôte")} n'est plus là : la musique continue et chacun peut mettre en pause ou passer.`
    : host && s.skip?.votes ? `${plural(s.skip.votes, "vote")} pour passer, il en faut ${s.skip.needed}.` : "";
  paintHtml(zone.actions, !s.track ? "" : `${transport ? `<div class="rs-transport">${transport}</div>` : ""}
    <div class="rs-mine">${pilot ? "" : `<button class="btn ghost small ${party.localPause ? "on" : ""}" data-local>${party.localPause ? `${icons.play} Reprendre chez moi` : `${icons.pause} Pause chez moi`}</button>`}
      ${host ? "" : `<button class="btn ghost small ${s.skip?.voted ? "on" : ""}" data-skip aria-pressed="${!!s.skip?.voted}">${icons.next} Passer ? ${s.skip ? `${s.skip.votes}/${s.skip.needed}` : ""}</button>`}
      ${host && !pilot ? `<button class="btn small" data-take>Piloter depuis celui-ci</button>` : ""}</div>
    ${note ? `<p class="muted rs-note">${note}</p>` : ""}`, (el) => {
    onAll(el, "[data-pc]", (b) => {
      haptic();
      const action = b.dataset.pc;
      if (!partyPilot()) return partyCommand(action);
      if (action === "next") next(); else if (action === "previous") prev(); else if (action === "play") resumePlayback(); else audio.pause();
    });
    onAll(el, "[data-local]", partyToggleLocal);
    onAll(el, "[data-take]", partyTake);
    onAll(el, "[data-skip]", () => { haptic(); partyPost("/skip"); });
  });

  onAll(zone.react, "[data-react]", (b) => { haptic(); floatReaction(b.dataset.react); party.ownReactions++; partyPost("/react", { emoji: b.dataset.react }); });

  const count = (n) => (n ? ` <i class="tab-n">${n}</i>` : "");
  roomTabs(zone, [["queue", `À suivre${count(s.queue.length)}`], ["chat", `Discussion${count(party.unread)}`], ["people", `Personnes${count(s.members.length)}`], ["history", "Passés"]], party.tab,
    (tab) => { party.tab = tab; renderParty(); });

  zone.form.hidden = !chatting || s.chat_enabled === false || s.can_chat === false;
  roomForm(zone, (text) => partyPost("/chat", { text }));
  zone.panel.dataset.tab = party.tab;
  if (chatting) {
    roomChat(zone.panel, s.messages || [], (m) => !m.mine, (el) => onAll(el, "[data-msg-act]", (b) => {
      const i = Number(b.dataset.msgAct), now = party.state, m = now.messages[i];
      actionSheet("Message", [
        { icon: icons.flag, label: "Signaler ce message", danger: true, run: () => SonaParty.reportMessage(now, m, i) },
        (now.is_host || now.role === "moderator") && { icon: icons.trash, label: "Supprimer le message", danger: true, run: () => SonaParty.deleteMessage(now, m, i) },
      ]);
    }));
  } else if (party.tab === "history") roomHistory(zone.panel, s.history || [], "Écoute ensemble");
  else if (party.tab === "people") partyPeople(zone.panel, s);
  else partyQueue(zone.panel, s);
  partyTick();
}

function partyQueue(panel, s) {
  const add = partyMay("add_tracks");
  paintHtml(panel, `${add ? `<button class="btn small" data-party-add>${icons.plus} ${s.is_host ? "Ajouter un titre" : "Proposer un titre"}</button>` : `<p class="muted">L'hôte n'a pas ouvert l'ajout de titres.</p>`}
    ${s.queue.length ? `<div class="party-queue">${s.queue.map((q) => `<div class="pq"><img src="${esc(big(q.track.cover_url, 120))}" alt=""><span class="pt"><b>${esc(q.track.title)}</b><small>${esc(q.track.artist)} · par ${esc(q.by)}</small></span>
      <span class="pq-acts">${s.is_host ? `<button class="vote" data-playnow="${q.id}" aria-label="Jouer maintenant" title="Jouer maintenant">${icons.play}</button>` : ""}
        <button class="vote ${q.voted ? "on" : ""}" data-vote="${q.id}" aria-pressed="${q.voted}" aria-label="Voter (${q.votes})">${icons.up} ${q.votes}</button>
        ${s.is_host || q.mine ? `<button class="vote" data-unpropose="${q.id}" aria-label="Retirer" title="Retirer">${icons.close}</button>` : ""}</span></div>`).join("")}</div>`
      : `<p class="muted">Aucune proposition. ${s.is_host ? "Tes amis peuvent en faire depuis leur téléphone." : "La plus votée passe après le titre en cours."}</p>`}`, (el) => {
    onAll(el, "[data-party-add]", () => partyPicker());
    onAll(el, "[data-vote]", (b) => { haptic(); partyPost(`/queue/${b.dataset.vote}/vote`); });
    onAll(el, "[data-unpropose]", (b) => partyPost(`/queue/${b.dataset.unpropose}`, null, "DELETE"));
    onAll(el, "[data-playnow]", (b) => { const item = party.state.queue.find((q) => String(q.id) === b.dataset.playnow); if (item) partyPlayNow(item); });
  });
}

function partyPeople(panel, s) {
  const role = (m) => (m.is_host ? "Hôte" : m.role === "moderator" ? "Modérateur" : "");
  paintHtml(panel, `<div class="people">${s.members.map((m) => `<button class="person ${m.away ? "away" : ""}" data-member="${m.id ?? ""}" ${m.is_me ? "disabled" : ""}>${avatar(m.avatar_url, m.name)}
      <span class="pt"><b>${esc(m.name)}${m.is_me ? " (toi)" : ""}</b><small>${[role(m), m.away && "absent pour le moment", m.muted && "chat coupé"].filter(Boolean).join(" · ") || "À l'écoute"}</small></span>
      ${m.is_host ? icons.crown : m.is_me ? "" : icons.more}</button>`).join("")}</div>
    ${s.is_host ? `<label class="switch-row card-row"><span><b>Les invités contrôlent la lecture</b><small>Pause, reprise et titre suivant pour tout le monde</small></span><input type="checkbox" data-open ${s.open_controls ? "checked" : ""}><i></i></label>` : ""}`, (el) => {
    $("[data-open]", el)?.addEventListener("change", (e) => partyPost("/settings", { open_controls: e.target.checked }));
    onAll(el, "[data-member]", (b) => {
      const now = party.state, m = now.members.find((x) => String(x.id) === b.dataset.member);
      if (!m || m.is_me || m.id == null) return;
      // Serveur à jour : rôles, expulsion, bannissement, signalement. Sinon : l'ancien menu de l'hôte.
      if (SonaParty.supported(now) || !now.is_host) return SonaParty.memberSheet(now, m);
      actionSheet(m.name, [
        { icon: icons.crown, label: "Lui passer la main", sub: "Il ou elle choisira la musique", run: () => partyPost("/transfer", { member_id: m.id }) },
        { icon: icons.close, label: "Retirer de la session", danger: true, run: async () => { if (await confirmSheet(`Retirer ${m.name} de la session ?`, "Retirer")) partyPost("/kick", { member_id: m.id }); } },
      ]);
    });
  });
}

function partyAskLeave() {
  const s = party.state;
  const others = s.members.filter((m) => !m.is_me);
  if (!s.is_host || !others.length) return partyLeave();
  const heir = others.find((m) => !m.away) || others[0];
  actionSheet("Quitter la session", [
    { icon: icons.crown, label: `Partir et laisser la main à ${heir.name}`, sub: "La session continue", run: async () => {
      try { await api(partyPath("/transfer"), { method: "POST", body: JSON.stringify({ member_id: heir.id }) }); partyLeave(); } catch (e) { toast(e.message); }
    } },
    { icon: icons.close, label: "Terminer pour tout le monde", danger: true, run: () => partyLeave() },
  ]);
}

// Adresse publique : dans l'application, location.origin n'est pas partageable.
function partyShareLink(code) {
  const url = `https://trysona.fr/?party=${code}`;
  navigator.share ? navigator.share({ text: `Écoute avec moi sur Sona ! Code : ${code}`, url }).catch(() => {}) : navigator.clipboard?.writeText(url).then(() => toast("Lien copié"));
}

/** « Inviter » : les amis, qui reçoivent l'invitation dans leur application ; sinon le lien. */
function partyInviteSheet(s) {
  if (!s.is_host && s.role !== "moderator") return partyShareLink(s.code);
  const wrap = openSheet(`<h2 class="sheet-title">Inviter</h2><div class="invite-list" data-friends><p class="muted">Chargement de tes amis…</p></div>
    <div class="pill-row"><button class="btn ghost" data-link>${icons.share} Partager le lien</button></div>`);
  $("[data-link]", wrap).onclick = () => partyShareLink(s.code);
  const list = $("[data-friends]", wrap);
  api("/friends").then((friends) => {
    list.innerHTML = friends.map((f) => `<button class="invite-row" data-id="${f.account_id}">${avatar(f.avatar_url, f.display_name || f.username)}<b>${esc(f.display_name || f.username)}</b><span class="invite-do">Inviter</span></button>`).join("") || `<p class="muted">Aucun ami pour l'instant : ajoute-en depuis l'onglet Amis.</p>`;
    $$("[data-id]", list).forEach((b) => (b.onclick = async () => {
      try {
        await api(`/party/${encodeURIComponent(s.code)}/invite-friend`, { method: "POST", body: JSON.stringify({ account_id: Number(b.dataset.id) }) });
        $(".invite-do", b).textContent = "Invité ✓";
        b.disabled = true;
      } catch (e) { toast(e.message); }
    }));
  }).catch((e) => (list.innerHTML = `<p class="muted">${esc(e.message)}</p>`));
}

// Invitations reçues : un bandeau sur toutes les pages, tant qu'elles sont valables.
// shortcut: relecture toutes les 5 s, passer à une attente longue si le serveur peine.
async function partyInvitesPoll() {
  if (!account) return;
  let invites;
  try { invites = await api("/party/invites"); } catch { return; }
  const invite = invites.find((i) => i.code !== party.state?.code);
  let bar = document.querySelector(".party-invite");
  if (bar && bar.dataset.code !== invite?.code) { bar.remove(); bar = null; }
  if (!invite || bar) return;
  bar = document.body.appendChild(document.createElement("div"));
  bar.className = "party-invite";
  bar.dataset.code = invite.code;
  bar.setAttribute("role", "alertdialog");
  bar.innerHTML = `${avatar(invite.avatar_url, invite.from)}<span class="pt"><b>${esc(invite.from)}</b><small>t'invite à écouter ensemble</small></span>
    <button class="btn small" data-yes>Rejoindre</button><button class="btn ghost small" data-no aria-label="Ignorer">${icons.close}</button>`;
  // Sona réduit ou derrière une autre fenêtre : Windows prévient aussi.
  if (!document.hasFocus()) desktop?.window.invite?.(`${invite.from} t'invite à écouter ensemble.`)?.catch(() => {});
  $("[data-yes]", bar).onclick = () => { bar.remove(); go(`#/party/${invite.code}`); };
  $("[data-no]", bar).onclick = async () => {
    try { await api(`/party/${invite.code}/decline`, { method: "POST" }); bar.remove(); } catch (e) { toast(e.message); }
  };
}
setInterval(partyInvitesPoll, 5000);

function partyTick() {
  const s = party.state;
  if (s) roomTick(s, { guest: !partyPilot(), held: !partyPilot() && party.localPause, who: s.host_name || "l'hôte" });
}

// ── Stations publiques ──

async function viewStations() {
  const [list, soirees] = await Promise.all([api("/stations").catch(() => null), api("/soirees").catch(() => [])]);
  setTimeout(() => onAll($("#content"), "[data-soiree-new]", () => soireeForm()));
  return page(`${sessionTabs("public")}
    ${soirees.map(soireeCard).join("")}
    ${account?.is_admin ? `<button class="btn ghost small" data-soiree-new>${icons.plus} Programmer une soirée</button>` : ""}
    <h2 class="sessions-h">Stations en direct</h2>
    <p class="lobby-pitch">Ouvertes à tous, 24 h/24. On n'y passe pas les titres tout seul&nbsp;: on vote.</p>
    ${list ? `<div class="station-cards">${list.map((x) => `<a class="station-card" href="#/party/${esc(x.code.toLowerCase())}">
        <img src="${esc(x.track ? big(x.track.cover_url, 500) : "icons/icon-192.png")}" alt="">
        <span class="on-air">En direct</span>
        <span class="pt"><b>${esc(x.name)}</b><small>${x.track ? `${esc(x.track.title)} · ${esc(x.track.artist)}` : "Ouverture du répertoire…"}</small>
          <small class="live-count">${icons.headphones} ${plural(x.listeners, "auditeur")} · ${plural(x.catalog_size, "titre")}</small></span></a>`).join("")}</div>`
      : `<p class="muted">Les stations sont injoignables pour le moment.</p>`}`);
}

// ── Soirées d'écoute : un album, à l'heure dite, pour tout le monde ──

const soireeDate = (opens) => new Date(opens * 1000).toLocaleString("fr-FR", { weekday: "long", day: "numeric", month: "long", hour: "2-digit", minute: "2-digit" });
const countParts = (left) => [[Math.floor(left / 86400), "jours"], [Math.floor((left % 86400) / 3600), "heures"], [Math.floor((left % 3600) / 60), "min"], [Math.floor(left % 60), "s"]];
/** « 49 jours et 3 heures » : les deux plus grandes unités qui restent. */
const countIn = (left) => countParts(left).filter(([n]) => n > 0).slice(0, 2).map(([n, u]) => `${n} ${n > 1 ? u : u.replace(/(jour|heure)s$/, "$1")}`).join(" et ") || "un instant";
const countdown = (left) => `<div class="countdown" role="timer">${countParts(left).map(([n, unit]) => `<span><b>${n}</b><small>${unit}</small></span>`).join("")}</div>`;

function soireeCard(e) {
  const when = { avant: soireeDate(e.opens), attente: "L'album arrive…", direct: "En ce moment", finie: "Terminée, le classement est là" }[e.state];
  const action = { avant: "Entrer dans la salle", attente: "Entrer", direct: "Rejoindre l'écoute", finie: "Voir le verdict" }[e.state];
  return `<a class="soiree-card" href="#/party/${esc(e.code.toLowerCase())}" style="--soiree:url('${esc(e.cover)}')">
    <img src="${esc(e.cover)}" alt="Pochette de ${esc(e.title)}">
    <span class="pt"><small class="soiree-kicker">Soirée d'écoute</small><b>${esc(e.artist)} · ${esc(e.title)}</b><small>${esc(when)}</small>
      ${e.state === "avant" ? `<small>Dans ${countIn(e.starts_in)}</small>` : ""}
      <span class="btn small">${action}</span></span></a>`;
}

async function soireeSlot(slot) {
  const list = await api("/soirees").catch(() => []);
  slot.innerHTML = list.map(soireeCard).join("");
}

const stars = (k, mine) => `<span class="stars" role="group" aria-label="Ta note">${[1, 2, 3, 4, 5].map((n) =>
  `<button data-rate="${esc(k)}" data-score="${n}" class="${mine >= n ? "on" : ""}" aria-pressed="${mine === n}" aria-label="${n} sur 5">★</button>`).join("")}</span>`;
const bindStars = (el) => onAll(el, "[data-rate]", (b) => {
  const now = station.state.soiree.tracks.find((x) => x.key === b.dataset.rate);
  const score = Number(b.dataset.score);
  stationPost("/rate", { key: b.dataset.rate, score: now?.mine === score ? 0 : score });
});

/** Les titres notés, du mieux au moins bien (à égalité : le plus de votants). */
const soireeRanking = (tracks) => tracks.filter((x) => x.average).sort((a, b) => b.average - a.average || b.count - a.count);

// ── Programmer (administration) ──

/** La date au format attendu par un champ `datetime-local` (heure de l'appareil). */
const localInput = (unix) => new Date((unix - new Date(unix * 1000).getTimezoneOffset() * 60) * 1000).toISOString().slice(0, 16);

/** Sans `code` : nouvelle soirée. Avec : nouvel horaire. */
function soireeForm(code, current) {
  const wrap = openSheet(`<h2 class="sheet-title">${code ? "Changer la date" : "Programmer une soirée"}</h2>
    <form class="soiree-form">
      ${code ? "" : `<label>Artiste<input class="field" name="artist" required maxlength="100" placeholder="Son nom exact"></label>
      <label>Album<input class="field" name="title" required maxlength="150" placeholder="Titre de l'album, sorti ou à venir"></label>`}
      <label>Date et heure<input class="field" type="datetime-local" name="opens" required value="${localInput(current || Date.now() / 1000 + 86400)}"></label>
      ${code ? `<p class="muted small-note">La soirée repart de zéro : les notes sont effacées.</p>` : ""}
      <button class="btn" type="submit">${code ? "Enregistrer" : "Programmer"}</button>
    </form>`);
  $("form", wrap).onsubmit = async (e) => {
    e.preventDefault();
    const f = e.target.elements;
    const opens = new Date(f.opens.value).getTime() / 1000;
    const done = code ? await soireeAdmin(code, "PATCH", { opens }) : await soireeAdmin("", "POST", { artist: f.artist.value, title: f.title.value, opens });
    if (done) wrap.close();
  };
}

async function soireeAdmin(code, method, body) {
  try {
    await api(`/soirees${code ? `/${encodeURIComponent(code)}` : ""}`, { method, body: body ? JSON.stringify(body) : undefined });
    toast("C'est fait");
    if (location.hash === "#/party/publiques") route();
    return true;
  } catch (e) { toast(e.message); return false; }
}

function soireeManage() {
  const { code, soiree: e } = station.state;
  actionSheet("Gérer la soirée", [
    (e.state === "avant" || e.state === "finie") && { icon: icons.play, label: e.state === "finie" ? "La rejouer maintenant" : "Lancer maintenant", sub: "Pour tout le monde dans la salle", run: () => soireeAdmin(code, "PATCH", { opens: Date.now() / 1000 }) },
    { icon: icons.calendar, label: "Changer la date et l'heure", run: () => soireeForm(code, e.opens) },
    (e.state === "direct" || e.state === "attente") && { icon: icons.close, label: "Arrêter la soirée", sub: "Le classement reste affiché", danger: true, run: async () => { if (await confirmSheet("Arrêter la soirée pour tout le monde ?", "Arrêter")) soireeAdmin(code, "PATCH", { stop: true }); } },
    { icon: icons.trash, label: "Supprimer la soirée", danger: true, run: async () => {
      if (!(await confirmSheet("Supprimer cette soirée ? La salle et ses notes disparaissent.", "Supprimer"))) return;
      stationLeave();
      if (await soireeAdmin(code, "DELETE")) go("#/party/publiques");
    } },
  ]);
}

function soireeShare({ soiree: e }) {
  const url = "https://trysona.fr/";
  const best = soireeRanking(e.tracks).slice(0, 3);
  const text = e.state === "finie" && best.length ? `${e.artist} · ${e.title}, notre podium : ${best.map((x, i) => `${i + 1}. ${x.title} (${x.average}/5)`).join(", ")}`
    : `Soirée d'écoute ${e.artist} · ${e.title} sur Sona, ${soireeDate(e.opens)}`;
  navigator.share ? navigator.share({ text, url }).catch(() => {}) : navigator.clipboard?.writeText(`${text} ${url}`).then(() => toast("Copié")).catch(() => toast(url));
}

function renderSoiree(root, s) {
  const e = s.soiree, t = s.track, zone = roomShell(root, s.code);
  const current = e.tracks.find((x) => x.playing);
  const label = { avant: `Ouverture ${soireeDate(e.opens)}`, attente: "C'est l'heure : on attend l'album", direct: "En direct", finie: "Terminée" }[e.state];
  paintHtml(zone.head, `<div class="rh-title"><h1>${esc(e.artist)} · ${esc(e.title)}</h1><p class="muted">${esc(label)} · ${plural(s.listeners, "personne")} dans la salle</p></div>
    <div class="rh-actions">${s.is_staff ? `<button class="btn small" data-soiree-manage>${icons.gear} Gérer</button>` : ""}<button class="btn ghost small" data-soiree-share>${icons.share} Partager</button><a class="btn ghost small" href="#/party/publiques">Sessions</a><button class="btn ghost small danger" data-station-leave>Quitter</button></div>`, (el) => {
    onAll(el, "[data-soiree-share]", () => soireeShare(station.state));
    onAll(el, "[data-soiree-manage]", soireeManage);
    onAll(el, "[data-station-leave]", () => { stationLeave(); go("#/party/publiques"); });
  });

  if (t) roomNow(zone, t, "", "");
  else {
    const best = soireeRanking(e.tracks).slice(0, 3);
    const album = s.history[0]?.album_source_id;
    paint(zone.now, `soiree:${e.state}:${e.opens}:${e.tracks.length}:${e.cover}:${best.map((x) => x.key + x.average).join()}`, () => `<img src="${esc(e.cover)}" alt="Pochette de ${esc(e.title)}"><div class="rs-text">${
      e.state === "avant" ? `${countdown(e.starts_in)}<p class="muted">${plural(e.tracks.length, "titre")}, dans l'ordre, tous en même temps.</p>`
      : e.state === "attente" ? `<h2>L'album arrive…</h2><p class="muted">Il démarre tout seul dès qu'il est disponible.</p>`
      : `<h2>Le verdict</h2>${best.length ? `<ol class="podium">${best.map((x) => `<li><b>${esc(x.title)}</b><span>${x.average}/5</span></li>`).join("")}</ol>` : `<p class="muted">Personne n'a noté de titre.</p>`}
        ${album ? `<a class="btn small" href="#/album/deezer/${esc(album)}">${icons.play} Réécouter l'album</a>` : ""}`}</div>`);
    zone.live.hidden = true;
    zone.react.hidden = false;
  }

  paintHtml(zone.actions, !t || !current ? "" : `<div class="rs-rate"><small class="muted">Ta note pour ce titre${current.average ? ` · la salle : ${current.average}/5` : ""}</small>${s.can_participate ? stars(current.key, current.mine) : `<p class="muted">Crée un compte pour noter.</p>`}</div>
    <div class="rs-mine"><button class="btn ghost small ${station.localPause ? "on" : ""}" data-local>${station.localPause ? `${icons.play} Revenir au direct` : `${icons.pause} Couper chez moi`}</button></div>`, (el) => {
    onAll(el, "[data-local]", stationToggle);
    bindStars(el);
  });

  onAll(zone.react, "[data-react]", (b) => { floatReaction(b.dataset.react); station.ownReactions++; stationPost("/react", { emoji: b.dataset.react }); });
  roomTabs(zone, [["album", "L'album"], ["chat", "Discussion"], ["people", `Dans la salle <i class="tab-n">${s.listeners}</i>`]], station.tab, (tab) => { station.tab = tab; renderStation(); });
  stationChatForm(zone, s);
  zone.panel.dataset.tab = station.tab;
  if (station.tab === "chat") stationChat(zone.panel, s);
  else if (station.tab === "people") paintHtml(zone.panel, `<div class="people">${s.members.map((m) => `<div class="person">${avatar(m.avatar_url, m.name)}<span class="pt"><b>${esc(m.name)}${m.is_me ? " (toi)" : ""}</b></span></div>`).join("")}</div>`);
  else paintHtml(zone.panel, `<ol class="soiree-tracks">${e.tracks.map((x, i) => `<li class="${x.playing ? "playing" : ""} ${x.played ? "" : "later"}"><span class="n">${i + 1}</span>
      <span class="pt"><b>${esc(x.title)}</b><small>${x.average ? `${x.average}/5 · ${plural(x.count, "note")}` : x.playing ? "En train de passer" : x.duration_seconds ? fmt(x.duration_seconds) : ""}</small></span>
      ${x.played && s.can_participate ? stars(x.key, x.mine) : ""}</li>`).join("")}</ol>`, bindStars);
  stationTick();
}

function stationChatForm(zone, s) {
  zone.form.hidden = station.tab !== "chat" || !s.can_participate;
  roomForm(zone, async (text) => {
    try { stationHandle(await api(stationPath("/chat"), { method: "POST", body: JSON.stringify({ text }) })); return true; }
    catch (e) { toast(e.message); return false; }
  });
}

function stationChat(panel, s) {
  roomChat(panel, s.messages, (m) => !m.mine || s.is_staff, (el) => onAll(el, "[data-msg-act]", (b) => {
    const now = station.state, m = now.messages[Number(b.dataset.msgAct)];
    actionSheet("Message", [
      !m.mine && { icon: icons.flag, label: "Signaler ce message", danger: true, run: () => SonaParty.reportMessage(now, m, m.id) },
      now.is_staff && { icon: icons.trash, label: "Supprimer le message", danger: true, run: () => stationPost(`/chat/${m.id}`, null, "DELETE") },
      now.is_staff && !m.mine && { icon: icons.mic, label: `Couper le chat de ${m.by}`, sub: "Et retirer ses messages", danger: true, run: () => stationPost("/mute", { member_id: m.user_id, muted: true }) },
    ]);
  }));
}

async function viewStation(code) {
  if (station.state?.code !== code) {
    if (party.state && !(await confirmSheet(party.state.is_host && party.state.members.length > 1 ? "Rejoindre la station termine ta session pour tout le monde." : "Quitter ta session pour écouter la station ?", "Rejoindre la station"))) { go("#/party"); return null; }
    if (party.state) await partyLeave();
    unlockAudio();
    try { await stationEnter(code); } catch (e) { toast(e.message); go("#/party/publiques"); return null; }
  }
  setTimeout(renderStation);
  return page(`<div id="station-root"></div>`);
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
  if (!s) { delete root.dataset.room; root.innerHTML = `<p class="muted">Tu n'écoutes plus la station. <a href="#/party/publiques">Revenir aux stations</a></p>`; return; }
  if (s.soiree) return renderSoiree(root, s);
  const zone = roomShell(root, s.code);
  const t = s.track;

  paintHtml(zone.head, `<div class="rh-title"><h1>${esc(s.name)}</h1><p class="muted">En direct · ${plural(s.listeners, "auditeur")}</p></div>
    <div class="rh-actions"><a class="btn ghost small" href="#/party/publiques">Les stations</a><button class="btn ghost small danger" data-station-leave>Quitter</button></div>`,
    (el) => onAll(el, "[data-station-leave]", () => { stationLeave(); go("#/party/publiques"); }));

  roomNow(zone, t, t ? SonaVis.chip(t) : "", "Le répertoire se charge, la station démarre dans un instant…",
    (el) => onAll(el, "[data-sv]", () => SonaVis.open(station.state.track)));

  paintHtml(zone.actions, !t ? "" : `<div class="rs-mine">
      <button class="btn ghost small ${station.localPause ? "on" : ""}" data-local>${station.localPause ? `${icons.play} Revenir au direct` : `${icons.pause} Couper chez moi`}</button>
      <button class="btn ghost small ${s.skip.voted ? "on" : ""}" data-skip aria-pressed="${s.skip.voted}" ${s.can_participate ? "" : "disabled"}>${icons.next} Passer ? ${s.skip.votes}/${s.skip.needed}</button></div>`, (el) => {
    onAll(el, "[data-local]", stationToggle);
    onAll(el, "[data-skip]", () => stationPost("/skip"));
  });

  onAll(zone.react, "[data-react]", (b) => { floatReaction(b.dataset.react); station.ownReactions++; stationPost("/react", { emoji: b.dataset.react }); });

  roomTabs(zone, [["vote", "Prochain titre"], ["chat", "Discussion"], ["history", "Passés"]], station.tab, (tab) => { station.tab = tab; renderStation(); });

  stationChatForm(zone, s);
  zone.panel.dataset.tab = station.tab;
  if (station.tab === "chat") {
    stationChat(zone.panel, s);
  } else if (station.tab === "history") roomHistory(zone.panel, s.history.slice(0, 12), s.name);
  else {
    paintHtml(zone.panel, `<p class="muted station-closes" id="station-closes"></p>
      ${s.next ? `<p>Choisi : <b>${esc(s.next.title)}</b></p>` : ""}
      <div class="station-choices">${s.choices.map((c) => stationChoice(c, s)).join("")}${s.wildcard ? stationChoice(s.wildcard, s, true) : ""}</div>
      ${s.can_participate ? `<button class="btn ghost small" data-pick ${s.next ? "disabled" : ""}>${icons.plus} Choisir un autre titre</button>` : `<p class="muted">Crée un compte pour voter et discuter.</p>`}
      <details class="station-rules"><summary>Les règles du vote</summary><ul>
        <li>Passer : plus de la moitié des auditeurs, deux voix au minimum, pas avant 20 secondes. Seul, on ne passe pas.</li>
        <li>Suivant : une voix chacun. Égalité ou aucune voix : tirage au sort entre les trois.</li>
        <li>Titre au choix : il passe seulement avec deux voix au moins et plus que chacun des trois.</li>
        <li>Le vote ferme 10 secondes avant la fin.</li></ul></details>`, (el) => {
      onAll(el, "[data-vote]", (b) => stationPost("/vote", { key: b.dataset.vote }));
      onAll(el, "[data-pick]", stationPicker);
    });
  }
  stationTick();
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
  const count = $(".countdown");
  if (count && s?.soiree) {
    const parts = countParts(Math.max(0, s.soiree.starts_in - (Date.now() - station.at) / 1000));
    $$("b", count).forEach((el, i) => (el.textContent = parts[i][0]));
  }
  if (!s?.track) return;
  roomTick(s, { guest: true, held: station.localPause, who: s.soiree ? "la salle" : "la station" });
  const closes = $("#station-closes");
  if (closes) {
    const left = Math.max(0, Math.round(s.closes_in - (liveTarget(s) - s.position)));
    closes.textContent = s.next || !left ? "Vote fermé" : `Vote ouvert encore ${fmt(left)}`;
  }
}
