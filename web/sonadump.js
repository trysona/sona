/* Sonadump : le récap de l'année en story, avec en fond les extraits de 30 s de tes titres (/stats/preview).
   Sur grand écran (Windows, navigateur large) : deux colonnes et le clavier. Les données viennent de /stats/recap (clé `sonadump`).
   Une nouvelle édition : ajouter une entrée dans RECAP_THEMES, la logique ne change pas.
   Utilise les aides d'app.js (esc, api, big, toast, playTrackFrom, audio, store, icons). */

const RECAP_THEMES = {
  2026: {
    name: "Sonadump26", badge: "26", marquee: "SONADUMP26", tagline: "Ton année musicale, sans filtre.",
    colors: { white: "#f5f5f7", silver: "#d2d1d8", light: "#ababb2", grey: "#8e8e93", dark: "#48484d", darker: "#262626", black: "#000000", ink: "#111111" },
  },
};

const SD_SCREEN_MS = 6500;
const SD_MONTHS = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];

const sdNum = (n) => Number(n).toLocaleString("fr-FR");
const sdSpan = (m) => (m < 60 ? `${m} min` : `${Math.floor(m / 60)} h${m % 60 ? ` ${String(m % 60).padStart(2, "0")}` : ""}`);
const sdDay = (iso) => { const [, m, d] = iso.split("-").map(Number); return `${d === 1 ? "1er" : d} ${SD_MONTHS[m - 1]}`; };
const sdSticker = (text, tilt = -3, tone = "silver") => `<span class="sd-sticker sd-${tone}" style="--tilt:${tilt}deg">${esc(text)}</span>`;
const sdMarquee = (text) => `<div class="sd-marquee" aria-hidden="true"><div>${`<span>${esc(text)} ✦</span>`.repeat(8)}</div></div>`;
const sdFit = (text) => `style="--len:${Math.max(5, ...String(text).split(/\s+/).map((w) => w.length))}"`;
const sdPlural = (n, word) => `${sdNum(n)} ${word}${n > 1 ? "s" : ""}`;

function sdHourTitle(h) {
  if (h >= 22 || h < 5) return "T’es un oiseau de nuit";
  if (h < 12) return "T’es un oiseau du matin";
  if (h < 18) return "T’es un oiseau de l’après-midi";
  return "T’es un oiseau du soir";
}

// Rang du titre joué sur chaque écran (0 = ton n°1, gardé pour la liste et la fin).
const SD_TRACK_OF = { intro: 2, minutes: 2, artist: 1, tracks: 0, hour: 3, streak: 4, pioneer: 1, discoveries: 1, sosie: 4, sonotype: 1, months: 3, friends: 2, share: 0 };

/** Les titres qui peuvent accompagner la story : le préféré puis le top, sans doublon, six au plus. */
function sdClips(r) {
  const seen = new Set();
  const all = [r.favourite_track && { ...r.favourite_track, name: r.favourite_track.title, subtitle: r.favourite_track.artist }, ...r.top_tracks];
  return all.filter(Boolean).map((t) => ({ title: t.name, artist: t.subtitle || "", source: t.source || "", source_id: t.source_id || "" }))
    .filter((t) => { const key = `${t.title}\n${t.artist}`.toLowerCase(); return t.title && t.artist && !seen.has(key) && seen.add(key); }).slice(0, 6);
}

/** Le titre d'un écran. Sur celui de ton artiste n°1 : un titre de cet artiste s'il y en a un. */
function sdClipFor(screen, clips, artist) {
  if (!clips.length) return null;
  const own = screen === "artist" && artist && clips.find((c) => c.artist.toLowerCase().includes(artist.toLowerCase()));
  return own || clips[(SD_TRACK_OF[screen] || 0) % clips.length];
}

/** Lecteur à part : la file d'écoute n'est pas touchée, elle est mise en pause puis reprise. */
function sdSoundtrack(r, chip) {
  const clips = sdClips(r);
  const player = new Audio();
  player.loop = true;
  player.volume = audio.volume;
  const wasPlaying = !audio.paused;
  if (wasPlaying) audio.pause();
  let muted = store.get("sona.sdMute") === "1";
  let current = null, held = false, over = false;
  const lookup = new Map();
  const url = (c) => {
    if (!lookup.has(c)) lookup.set(c, api(`/stats/preview?${new URLSearchParams(c)}`).then((x) => x.url).catch(() => null));
    return lookup.get(c);
  };
  clips.forEach(url);
  const paint = () => {
    chip.hidden = !current?.found;
    if (chip.hidden) return;
    const silent = muted || (player.paused && !held);
    chip.setAttribute("aria-label", silent ? "Activer le son" : "Couper le son");
    chip.setAttribute("aria-pressed", String(muted));
    chip.innerHTML = `${silent ? icons.mute : icons.speaker}<span><b>${esc(current.title)}</b><small>${esc(current.artist)}</small></span>`;
  };
  const resume = () => { if (!muted && !held && current?.found && !document.hidden) player.play().then(paint, paint); };
  const onHidden = () => (document.hidden ? player.pause() : resume());
  document.addEventListener("visibilitychange", onHidden);
  return {
    async show(screen) {
      if (over) return;
      const clip = sdClipFor(screen, clips, r.top_artists[0]?.name);
      if (!clip || clip === current) return resume();
      current = clip;
      const found = await url(clip);
      if (current !== clip) return;
      clip.found = !!found;
      if (found) player.src = found; else player.removeAttribute("src");
      resume();
      paint();
    },
    /** Un geste dans la page : les navigateurs qui bloquaient le son l'acceptent maintenant. */
    unlock: () => { if (player.paused) resume(); },
    toggleMute() {
      muted = !muted && !player.paused;
      store.set("sona.sdMute", muted ? "1" : null);
      if (muted) player.pause(); else resume();
      paint();
    },
    hold(on) { held = on; if (on) player.pause(); else resume(); },
    close(restore = true) {
      over = true;
      current = null;
      chip.hidden = true;
      player.pause();
      player.removeAttribute("src");
      document.removeEventListener("visibilitychange", onHidden);
      if (restore && wasPlaying) audio.play().catch(() => {});
    },
  };
}

function sdCalendar(days) {
  const played = days.map((d) => d.minutes).filter(Boolean).sort((a, b) => a - b);
  const max = played[Math.floor(played.length * 0.9)] || 1;
  // Les 15 dernières semaines, en colonnes de 7 jours (lundi en haut).
  const monday = (new Date(`${days[0].date}T12:00:00Z`).getUTCDay() + 6) % 7;
  const cells = [...Array(monday).fill(null), ...days];
  while (cells.length % 7) cells.push(null);
  const shown = cells.slice(-15 * 7);
  return `<div class="sd-calendar sd-side" role="img" aria-label="Calendrier de tes écoutes des 15 dernières semaines">${shown.map((d, i) => {
    const level = !d || !d.minutes ? 0 : Math.min(4, Math.ceil((d.minutes / max) * 4));
    return `<i class="${d ? `l${level}` : "off"}" style="--d:${Math.floor(i / 7) + (i % 7)}"></i>`;
  }).join("")}</div>`;
}

function sdSosie(sd) {
  const head = sdSticker("Ton sosie musical", -4);
  const x = sd.sosie;
  if (sd.sosie_status === "disabled") {
    return `${head}<h2 class="sd-title sd-small">Active le sosie musical pour trouver quelqu’un qui écoute comme toi</h2>
      <p class="sd-note">Désactivé tant que tu ne le choisis pas. Jamais d’adresse, jamais ton pseudo sans ton accord.</p>
      <button class="sd-btn" data-sd-settings>Activer dans les réglages</button>`;
  }
  if (sd.sosie_status === "not_enough_people") return `${head}<p class="sd-lead">${esc(sd.sosie_message)}</p>`;
  if (sd.sosie_status === "computing") return `${head}<p class="sd-lead">On cherche ton sosie. Reviens un peu plus tard.</p>`;
  if (sd.sosie_status === "no_match" || !x) return `${head}<p class="sd-lead">Personne n’écoute assez comme toi pour l’instant.</p>`;
  const country = !x.area && x.country ? new Intl.DisplayNames(["fr"], { type: "region" }).of(x.country) : "";
  const place = x.area || country;
  const hello = x.state === "friends" ? `<p class="sd-lead">Vous êtes amis : ${esc(x.display_name || "")}</p>`
    : `<button class="sd-btn" data-sd-hello ${x.can_say_hello ? "" : "disabled"}>${x.can_say_hello ? "Lui dire coucou" : "Coucou envoyé"}</button>`;
  return `${head}
    <div class="sd-twins" aria-hidden="true"><i></i><i></i></div>
    <h2 class="sd-title sd-pop">${x.percent} %</h2><p class="sd-lead">de goûts en commun</p>
    <p class="sd-note">Quelqu’un, quelque part, écoute comme toi.</p>
    ${place ? `<div class="sd-card sd-place"><span class="sd-pin" aria-hidden="true"></span><b>${esc(place)}</b><small>Position floue, jamais d’adresse.</small></div>` : ""}
    <div class="sd-actions">${hello}<button class="sd-btn sd-ghost" data-sd-tracks aria-expanded="false">Ses titres</button></div>
    <ul class="sd-shared" hidden aria-label="Artistes que vous écoutez tous les deux">${x.shared_artists.map((a) => `<li class="sd-card">${esc(a)}</li>`).join("")}</ul>`;
}

function sdShareCard(r, sd, theme) {
  const rows = [
    ["Artiste n°1", r.top_artists[0]?.name],
    ["Titre n°1", r.top_tracks[0]?.name],
    ["Minutes", sdNum(r.minutes)],
    ["Sonotype", sd.sonotype?.name],
    ["Sosie", sd.sosie ? `${sd.sosie.percent} % en commun` : null], // jamais son nom ni sa ville
  ];
  return rows.filter(([, v]) => v);
}

/** Les écrans de la story, dans l'ordre ; ceux sans données sont sautés. */
function sdScreens(r, sd, theme) {
  const art = r.top_artists[0];
  const session = sd.longest_session;
  const maxHour = Math.max(1, ...sd.hour_histogram);
  const hours = art && art.minutes >= 60 ? `${sdNum(Math.round(art.minutes / 60))} h` : art ? `${art.minutes} min` : "";
  return [
    { id: "intro", accent: "silver", html: `${sdMarquee(theme.marquee)}
      <h1 class="sd-title sd-giant"><span class="sd-up">Sona</span><span class="sd-block sd-slide-in">Dump</span></h1>
      <span class="sd-badge sd-spin-in sd-side" aria-hidden="true">${theme.badge}</span>
      <p class="sd-lead">${esc(theme.tagline)}</p><button class="sd-btn sd-bounce" data-sd-next>Touche pour lancer →</button>` },
    { id: "minutes", accent: "white", minutes: true, html: `
      <p class="sd-label">Ton temps d’écoute</p>
      <div class="sd-count" aria-hidden="true">0</div><p class="sd-label">minutes</p>
      <p class="sd-phrase" aria-hidden="true"></p><p class="sd-more">ça continue…</p>
      <p class="sd-sr">${esc(`${sdNum(r.minutes)} minutes. ${sd.minutes_ladder.at(-1).phrase}`)}</p>
      <div class="sd-card sd-perday" hidden><b>Ça fait ${sdSpan(sd.minutes_per_day)} par jour.</b>${sd.listeners_percentile ? `<span>Plus que ${sd.listeners_percentile} % des auditeurs Sona.</span>` : ""}</div>` },
    art && { id: "artist", accent: "silver", html: `${sdSticker("Ton n°1", -5)}
      <h2 class="sd-title sd-clamp" ${sdFit(art.name)}>${esc(art.name)}</h2>
      <div class="sd-vinyl sd-side" aria-hidden="true">${art.picture_url || art.cover_url ? `<img src="${esc(art.picture_url || art.cover_url)}" alt="">` : `<b>${esc([...art.name][0] || "")}</b>`}</div>
      <div class="sd-card"><b>${sdPlural(art.plays, "écoute")} · ${hours} ensemble</b></div>` },
    r.top_tracks.length && { id: "tracks", accent: "white", html: `<h2 class="sd-title sd-small">Tes 5 titres</h2>
      <ol class="sd-tracks sd-side">${r.top_tracks.slice(0, 5).map((t, i) => `<li class="sd-card" style="--d:${i}"><span class="sd-rank">${i + 1}</span><span class="sd-track"><b>${esc(t.name)}</b><small>${esc(t.subtitle || "")}</small></span><span class="sd-plays">${sdPlural(t.plays, "écoute")}</span></li>`).join("")}</ol>
      ${r.favourite_track?.source_id ? `<button class="sd-btn" data-sd-play>Écouter ton titre préféré</button>` : ""}` },
    sd.top_hour != null && { id: "hour", accent: "light", html: `<h2 class="sd-title sd-small">${sdHourTitle(sd.top_hour)}</h2>
      ${sdSticker(`Pic : ${sd.top_hour} h`, 4, "white")}
      <div class="sd-chart sd-side"><div class="sd-hours" role="img" aria-label="Tes minutes d’écoute selon l’heure, avec un pic à ${sd.top_hour} heures">${sd.hour_histogram.map((m, h) => `<i class="${h === sd.top_hour ? "peak" : ""}" style="--h:${Math.max(0.03, m / maxHour)};--d:${h}"></i>`).join("")}</div>
      <div class="sd-axis" aria-hidden="true"><span>0 h</span><span>6 h</span><span>12 h</span><span>18 h</span><span>23 h</span></div></div>
      ${session ? `<p class="sd-lead">Ton record : ${sdSpan(session.minutes)} d’affilée le ${sdDay(session.date)}.</p>` : ""}` },
    sd.streak.days >= 3 && { id: "streak", accent: "silver", html: `<div class="sd-title sd-giant">${sd.streak.days}</div>
      <h2 class="sd-title sd-small">jours d’affilée</h2><p class="sd-label">du ${sdDay(sd.streak.start)} au ${sdDay(sd.streak.end)}</p>
      ${sdCalendar(sd.daily_minutes)}` },
    sd.pioneer && { id: "pioneer", accent: "white", html: `<h2 class="sd-title sd-small">T’étais là avant tout le monde.</h2>
      <div class="sd-rise sd-side" aria-hidden="true">${[0.18, 0.26, 0.38, 0.55, 0.76, 1].map((v, i) => `<i style="--h:${v};--d:${i}"></i>`).join("")}</div>
      <p class="sd-lead">Tu écoutais <b>${esc(sd.pioneer.artist)}</b> bien avant que ${sdNum(sd.pioneer.listeners_now)} personnes l’écoutent sur Sona.</p>
      <p class="sd-label">${sdPlural(sd.discovered_count, "découverte")} cette année</p>
      ${sd.pioneer_percentile ? sdSticker(`Top ${sd.pioneer_percentile} % des découvreurs`, 3) : ""}` },
    !sd.pioneer && sd.discovered_count > 0 && { id: "discoveries", accent: "light", html: `${sdSticker("Découvertes", -3)}
      <div class="sd-title sd-giant">${sd.discovered_count}</div><p class="sd-lead">nouveaux artistes cette année</p>
      <ul class="sd-tags sd-side">${r.discoveries.slice(0, 4).map((d, i) => `<li style="--d:${i}">${esc(d.name)}</li>`).join("")}</ul>` },
    sd.sosie_status !== "unavailable" && { id: "sosie", accent: "silver", html: sdSosie(sd) },
    sd.sonotype && { id: "sonotype", accent: "white", html: `${sdSticker("Ton Sonotype", 4)}
      <div class="sd-moon sd-side" aria-hidden="true"><i></i><i></i><i></i><span></span></div>
      <h2 class="sd-title sd-clamp" ${sdFit(sd.sonotype.name)}>${esc(sd.sonotype.name)}</h2><p class="sd-lead">${esc(sd.sonotype.description)}</p>
      <ul class="sd-tags">${sd.sonotype.tags.map((t, i) => `<li style="--d:${i}">${esc(t)}</li>`).join("")}</ul>` },
    sd.monthly_tracks.length && { id: "months", accent: "light", html: `<h2 class="sd-title sd-small">Un titre par mois.</h2>
      <ol class="sd-months sd-side">${sd.monthly_tracks.map((m, i) => `<li class="sd-card" style="--d:${i}"><small>${SD_MONTHS[m.month - 1]}</small><b>${esc(m.title)}</b><span>${esc(m.artist)}</span></li>`).join("")}</ol>` },
    r.friends_rank && { id: "friends", accent: "silver", html: `${sdSticker("Parmi tes amis", -3)}
      <div class="sd-title sd-giant">${r.friends_rank.rank}<sup>${r.friends_rank.rank === 1 ? "er" : "e"}</sup></div><p class="sd-lead">sur ${r.friends_rank.total} au temps d’écoute</p>` },
    { id: "share", accent: "white", stay: true, html: `<div class="sd-card sd-final sd-side"><span class="sd-badge" aria-hidden="true">${theme.badge}</span>
        <h2>Mon ${esc(theme.name)}</h2><dl>${sdShareCard(r, sd, theme).map(([k, v]) => `<div><dt>${k}</dt><dd>${esc(v)}</dd></div>`).join("")}</dl></div>
      <h2 class="sd-title sd-small sd-wide-only">Montre ton année.</h2>
      <div class="sd-actions"><button class="sd-btn" data-sd-share>Partager en story</button><button class="sd-btn sd-ghost" data-sd-save>Enregistrer</button></div>` },
  ].filter(Boolean);
}

/** L'écran des minutes : un seul requestAnimationFrame, palier par palier. Renvoie {duration, stop}. */
function sdLadder(root, ladder, still) {
  const count = root.querySelector(".sd-count");
  const phrase = root.querySelector(".sd-phrase");
  const more = root.querySelector(".sd-more");
  const perDay = root.querySelector(".sd-perday");
  const flash = root.closest(".sd").querySelector(".sd-flash");
  const arrive = (step, last) => {
    const i = step.intensity;
    count.textContent = sdNum(step.minutes);
    phrase.textContent = step.phrase;
    phrase.style.fontSize = `${20 + 18 * i}px`;
    const mix = Math.round(0x8e + (0xff - 0x8e) * i);
    count.style.color = `rgb(${mix},${mix},${mix})`;
    count.style.textShadow = `0 0 ${Math.round(48 * i)}px rgba(255,255,255,${(0.7 * i).toFixed(2)})`;
    more.hidden = last;
    if (last) perDay.hidden = false;
    if (still) return;
    root.classList.toggle("sd-shake1", i >= 0.6 && i < 0.85);
    root.classList.toggle("sd-shake2", i >= 0.85);
    flash.animate([{ opacity: last ? 0.95 : 0.08 + 0.4 * i * i }, { opacity: 0 }], { duration: last ? 700 : 320, easing: "ease-out" });
    phrase.animate([{ transform: "scale(.8)", opacity: 0 }, { transform: "scale(1)", opacity: 1 }], { duration: 260, easing: "cubic-bezier(.2,1.6,.4,1)" });
    try { navigator.vibrate?.(Math.round(12 + 90 * i)); } catch { /* sans vibreur */ }
  };
  if (still) { arrive(ladder.at(-1), true); return { duration: SD_SCREEN_MS, stop: () => {} }; }

  // Montées de 0,5 s (première) à 1,3 s (dernière), puis 0,8 s d'arrêt.
  let at = 0;
  const parts = ladder.map((step, k) => {
    const climb = ladder.length > 1 ? 500 + (800 * k) / (ladder.length - 1) : 1300;
    const part = { step, from: k ? ladder[k - 1].minutes : 0, start: at, climb };
    at += climb + 800;
    return part;
  });
  let frame = 0, began = 0, done = -1;
  const tick = (now) => {
    began ||= now;
    const t = now - began;
    let k = parts.length - 1;
    while (k > 0 && t < parts[k].start) k--;
    const p = parts[k];
    const x = Math.min(1, (t - p.start) / p.climb);
    if (x < 1) {
      count.textContent = sdNum(Math.round(p.from + (p.step.minutes - p.from) * (1 - (1 - x) ** 3)));
      more.hidden = false;
      root.classList.remove("sd-shake1", "sd-shake2");
    } else if (done < k) {
      done = k;
      arrive(p.step, k === parts.length - 1);
    }
    if (done < parts.length - 1) frame = requestAnimationFrame(tick);
    else setTimeout(() => root.classList.remove("sd-shake1", "sd-shake2"), 700);
  };
  frame = requestAnimationFrame(tick);
  return { duration: at + 2500, stop: () => cancelAnimationFrame(frame) };
}

function openSonadump(r) {
  const sd = r.sonadump;
  const theme = RECAP_THEMES[sd.year] || RECAP_THEMES[2026];
  const screens = sdScreens(r, sd, theme);
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const before = document.activeElement;
  const el = document.createElement("div");
  el.className = "sd";
  el.setAttribute("role", "dialog");
  el.setAttribute("aria-modal", "true");
  el.setAttribute("aria-label", theme.name);
  for (const [name, color] of Object.entries(theme.colors)) el.style.setProperty(`--sd-${name}`, color);
  el.innerHTML = `<div class="sd-stage">
      <div class="sd-bars" aria-hidden="true">${screens.map(() => "<i><b></b></i>").join("")}</div>
      <button class="sd-close" aria-label="Fermer le récap">${icons.close}</button>
      <button class="sd-sound" hidden></button>
      <p class="sd-keys" aria-hidden="true"><kbd>←</kbd><kbd>→</kbd> naviguer <kbd>Espace</kbd> pause <kbd>M</kbd> son <kbd>Échap</kbd> fermer</p>
      <button class="sd-tap left" aria-label="Écran précédent"></button><button class="sd-tap right" aria-label="Écran suivant"></button>
      <div class="sd-slide" aria-live="polite"></div></div><div class="sd-flash" aria-hidden="true"></div>`;
  document.body.append(el);
  const slide = el.querySelector(".sd-slide");
  const sound = sdSoundtrack(r, el.querySelector(".sd-sound"));
  let index = 0, timer = 0, ladder = null, deadline = 0, left = 0, keepSilent = false;

  const stop = () => { clearTimeout(timer); ladder?.stop(); ladder = null; };
  const advanceIn = (ms) => { deadline = Date.now() + ms; timer = setTimeout(() => show(index + 1), ms); };
  const togglePause = () => {
    if (screens[index].stay) return;
    if (left) { advanceIn(left); left = 0; }
    else { clearTimeout(timer); left = Math.max(1, deadline - Date.now()); }
    el.querySelector(".sd-bars i.now")?.classList.toggle("paused", !!left);
    sound.hold(!!left);
  };
  const close = () => {
    stop();
    sound.close(!keepSilent);
    document.removeEventListener("keydown", onKey, true);
    removeEventListener("hashchange", close);
    el.classList.add("closing");
    setTimeout(() => el.remove(), 280);
    before?.focus?.();
  };
  const show = (n) => {
    if (n >= screens.length) return close();
    index = Math.max(0, n);
    stop();
    left = 0;
    sound.hold(false);
    const screen = screens[index];
    slide.className = "sd-slide";
    slide.style.setProperty("--sd-accent", `var(--sd-${screen.accent})`);
    slide.innerHTML = `<div class="sd-screen sd-at-${screen.id}">${screen.html}</div>`;
    let duration = SD_SCREEN_MS;
    if (screen.minutes) { ladder = sdLadder(slide.firstElementChild, sd.minutes_ladder, still); duration = ladder.duration; }
    el.querySelectorAll(".sd-bars i").forEach((bar, k) => {
      bar.className = "";
      void bar.offsetWidth;
      bar.className = k < index || (k === index && screen.stay) ? "done" : k === index ? "now" : "";
      if (k === index) bar.style.setProperty("--sd-duration", `${duration}ms`);
    });
    if (!screen.stay) advanceIn(duration);
    sound.show(screen.id);
  };
  const onKey = (e) => {
    // Entrée et Espace sur un bouton de la story gardent leur sens habituel.
    if (e.key === " " && e.target.matches?.(".sd-slide button, .sd-close, .sd-sound")) return e.stopPropagation();
    const move = { Escape: close, ArrowRight: () => show(index + 1), ArrowLeft: () => show(index - 1), " ": togglePause, m: sound.toggleMute, M: sound.toggleMute }[e.key];
    if (!move) return;
    e.preventDefault();
    e.stopPropagation();
    move();
  };
  slide.addEventListener("click", async (e) => {
    const button = e.target.closest("button");
    if (!button) return;
    const has = (name) => button.hasAttribute(name);
    if (has("data-sd-next")) show(index + 1);
    else if (has("data-sd-play")) { keepSilent = true; sound.close(false); playTrackFrom(r.favourite_track); }
    else if (has("data-sd-share")) sdShareImage(r, sd, theme, true);
    else if (has("data-sd-save")) sdShareImage(r, sd, theme, false);
    else if (has("data-sd-settings")) { close(); sessionStorage.setItem("sona.goSosie", "1"); location.hash = "#/settings/privacy"; }
    else if (has("data-sd-tracks")) {
      clearTimeout(timer); // on lit : la story attend
      el.querySelector(".sd-bars i.now")?.classList.add("paused");
      const list = slide.querySelector(".sd-shared");
      list.hidden = !list.hidden;
      button.setAttribute("aria-expanded", String(!list.hidden));
    } else if (has("data-sd-hello")) {
      clearTimeout(timer);
      el.querySelector(".sd-bars i.now")?.classList.add("paused");
      button.disabled = true;
      try {
        const { state } = await api("/stats/sosie/hello", { method: "POST" });
        sd.sosie.state = state;
        sd.sosie.can_say_hello = false;
        button.textContent = state === "friends" ? "Vous êtes amis" : "Coucou envoyé";
      } catch (error) { button.disabled = false; toast(error.message); }
    }
  });
  document.addEventListener("keydown", onKey, true);
  addEventListener("hashchange", close);
  el.querySelector(".sd-close").onclick = close;
  el.querySelector(".sd-sound").onclick = sound.toggleMute;
  el.addEventListener("click", (e) => { if (!e.target.closest(".sd-sound, .sd-close, [data-sd-play]")) sound.unlock(); });
  el.querySelector(".sd-tap.left").onclick = () => show(index - 1);
  el.querySelector(".sd-tap.right").onclick = () => show(index + 1);
  el.querySelector(".sd-close").focus();
  show(0);
}

/** Image 1080×1920 dessinée à la main : aucune image externe (elle bloquerait l'export). Ni nom ni ville du sosie. */
async function sdShareImage(r, sd, theme, share) {
  const W = 1080, H = 1920, c = theme.colors;
  const title = '"Familjen Grotesk", sans-serif', mono = '"IBM Plex Mono", monospace';
  await Promise.all([`700 100px ${title}`, `500 40px ${title}`, `500 30px ${mono}`].map((f) => document.fonts.load(f))).catch(() => {});
  const canvas = document.createElement("canvas");
  canvas.width = W; canvas.height = H;
  const g = canvas.getContext("2d");
  const box = (x, y, w, h, radius, fill) => { g.fillStyle = fill; g.beginPath(); g.roundRect(x, y, w, h, radius); g.fill(); };
  const text = (value, x, y, size, color, weight = 700, family = title, max = W - 200) => {
    g.font = `${weight} ${size}px ${family}`;
    g.fillStyle = color;
    let out = String(value);
    while (g.measureText(out).width > max && out.length > 2) out = `${out.replace(/…$/, "").slice(0, -1)}…`;
    g.fillText(out, x, y);
  };
  box(0, 0, W, H, 0, c.black);
  text("SONA", 80, 270, 230, c.white);
  box(88, 316, 640, 218, 14, c.light);
  box(80, 308, 640, 218, 14, c.silver);
  text("DUMP", 104, 488, 210, c.black);
  g.fillStyle = c.white; g.beginPath(); g.arc(880, 330, 112, 0, Math.PI * 2); g.fill();
  g.textAlign = "center"; text(theme.badge, 880, 372, 124, c.black); g.textAlign = "left";
  box(94, 624, 920, 1130, 34, c.silver);
  box(80, 610, 920, 1130, 34, c.white);
  text(`Mon ${theme.name}`.toUpperCase(), 140, 720, 62, c.ink, 700, title, 800);
  let y = 840;
  for (const [label, value] of sdShareCard(r, sd, theme)) {
    text(label.toUpperCase(), 140, y, 30, c.dark, 500, mono, 800);
    text(value, 140, y + 84, 72, c.ink, 700, title, 800);
    y += 178;
  }
  text("trysona.fr", 80, H - 70, 40, c.light, 500, mono);
  const blob = await new Promise((resolve) => canvas.toBlob(resolve, "image/png"));
  if (!blob) return toast("Impossible de créer l'image");
  const file = new File([blob], `${theme.name.toLowerCase()}.png`, { type: "image/png" });
  if (share) {
    try {
      if (navigator.canShare?.({ files: [file] })) { await navigator.share({ files: [file], title: `Mon ${theme.name}` }); return; }
    } catch (error) { if (error?.name === "AbortError") return; }
  }
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = file.name;
  document.body.append(a); a.click(); a.remove();
  setTimeout(() => URL.revokeObjectURL(a.href), 4000);
  toast("Image enregistrée dans tes téléchargements");
}

/** La grande carte de la page Stats. */
const sdEntry = (info) => `<button class="sd-entry" data-sonadump="${info.offset}" aria-label="Ouvrir ${esc(info.name)}, ton récap de l'année">
  <span class="sd-entry-title">Sona<b>dump</b></span><span class="sd-entry-badge" aria-hidden="true">${String(info.year).slice(2)}</span>
  <span class="sd-entry-sub">Ton année musicale, sans filtre. <i>Découvrir →</i></span></button>`;
