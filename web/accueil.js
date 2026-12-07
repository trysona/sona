// L'accueil « v3 » de l'application Windows : grand titre, Sonami, mixes en demi-teinte, écoutés récemment.
// Porté de l'app native (desktop-native/ui/home.slint et la bibliothèque sonami/). Le site garde l'accueil classique.
"use strict";

const accueilTitle = (hour) => hour >= 5 && hour < 12 ? "Ce matin." : hour >= 12 && hour < 18 ? "Cet après-midi." : "Ce soir.";

/** Rend le hero, les mixes et les écoutes ; `top` et `bottom` sont le reste de la page, inchangé. */
function accueilV3({ name, mixes, recent, top, bottom }) {
  const hour = new Date().getHours();
  const made = mixes.filter((m) => m.tracks.length).slice(0, 16)
    .map((m) => ({ ...m, href: `#/mix/${encodeURIComponent(m.id)}`, list: register(m.tracks, m.title) }));
  const first = made[0];
  setTimeout(() => accueilBind(made.length, recent));
  return page(`<div class="v3">
    <header class="v3-hero">
      <p class="v3-hello">${hour >= 5 && hour < 18 ? "Bonjour" : "Bonsoir"}${name ? `, ${esc(name)}` : ""}</p>
      <h1 class="v3-title">${accueilTitle(hour)}</h1>
      <div class="v3-actions">
        ${first ? `<button type="button" class="v3-solid" data-play="${first.list}">Lecture</button>` : ""}
        <a class="v3-outline" href="#/party">${icons.headphones} Écoute ensemble</a>
        ${canRecognize() ? `<button type="button" class="v3-outline" data-recognize>${icons.wave} Reconnaître un titre</button>` : ""}
      </div>
    </header>
    ${top}
    <section class="v3-section" id="v3-mixes">
      <div class="v3-head"><h2>Tes mixes</h2><button type="button" class="v3-more" data-v3-more>Voir plus</button></div>
      <div class="v3-grid">${made.map((m, i) => mixCard(m, i)).join("")}</div>
    </section>
    ${recent.length ? `<section class="v3-section">
      <div class="v3-head"><h2>Écoutés récemment</h2>${recent.length > 6 ? `<button type="button" class="v3-more" data-v3-more>Voir plus</button>` : ""}</div>
      <div class="v3-recents">${recent.slice(0, 36).map((t, i) => `<button type="button" class="v3-row" data-recent="${i}">
        <img src="${esc(big(t.cover_url, 120))}" alt="" loading="lazy">
        <span><b>${esc(t.title)}</b><small>${esc(t.artist)}</small></span>
        <time>${t.duration_seconds ? fmt(t.duration_seconds) : ""}</time></button>`).join("")}</div>
    </section>` : ""}
    ${bottom}
  </div>`);
}

function mixCard(m, i) {
  const art = `<span class="v3-art"><img src="${esc(big(m.covers[0], 500))}" alt="" loading="lazy"><b>MIX ${i + 1}</b></span>
    <span class="t">${esc(m.title)}</span><span class="s">${esc(m.subtitle || "")}</span>`;
  return m.href
    ? `<a class="v3-mix" href="${esc(m.href)}">${art}<button type="button" class="play-fab" data-play="${m.list}" aria-label="Lire ${esc(m.title)}">${icons.play}</button></a>`
    : `<button type="button" class="v3-mix" data-play="${m.list}" aria-label="Lire ${esc(m.title)}">${art}</button>`;
}

function accueilBind(count, recent) {
  const root = $(".v3");
  if (!root) return;
  $$("[data-v3-more]", root).forEach((b) => (b.onclick = () => {
    b.textContent = b.closest(".v3-section").classList.toggle("all") ? "Voir moins" : "Voir plus";
  }));
  $$("[data-recent]", root).forEach((b) => (b.onclick = () => playList(recent, +b.dataset.recent, "Écoutés récemment")));
  sonamiStart();
  mixEffects($(".v3-grid", root));
  accueilMoreMixes(root, count, recent);
}

/** Le serveur ne fabrique que quelques mixes : les suivants sont les radios des artistes les plus écoutés. */
async function accueilMoreMixes(root, count, recent) {
  const seeds = new Map();
  for (const t of recent) {
    const name = (t.artist || "").split(",")[0].trim();
    if (!name || !t.artist_source_id) continue;
    const key = name.toLowerCase();
    if (!seeds.has(key)) seeds.set(key, { name, path: `/artists/${encodeURIComponent(artistSrc(t))}/${encodeURIComponent(t.artist_source_id)}/radio`, cover: t.cover_url, plays: 0 });
    seeds.get(key).plays++;
  }
  const grid = $(".v3-grid", root);
  const wanted = [...seeds.values()].sort((a, b) => b.plays - a.plays).slice(0, Math.max(0, 8 - count));
  const radios = await Promise.all(wanted.map((s) => api(s.path).then((tracks) => ({ s, tracks })).catch(() => null)));
  for (const r of radios) {
    if (!root.isConnected || !r?.tracks?.length) continue;
    const names = [...new Set(r.tracks.map((t) => (t.artist || "").split(",")[0].trim()))].filter((n) => n && n !== r.s.name).slice(0, 3);
    grid.insertAdjacentHTML("beforeend", mixCard({ title: r.s.name, subtitle: names.length ? `${names.join(", ")} et plus` : "Sa radio", covers: [r.s.cover || r.tracks[0].cover_url], list: register(r.tracks, r.s.name) }, grid.children.length));
    const button = grid.lastElementChild;
    button.onclick = () => { const data = registry.get(button.dataset.play); if (data) playList(data.tracks, 0, data.name); };
  }
  const section = $("#v3-mixes", root);
  if (!grid.children.length) section.remove();
  else if (grid.children.length <= 8) $("[data-v3-more]", section)?.remove();
}
