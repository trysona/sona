/* Annonces à l'ouverture de Sona : la plus récente, une seule fois par appareil. Le propriétaire les écrit dans
   Administration > Annonces ; le serveur refuse tous les autres. Trois formes : une feuille, le changelog à rubriques
   (styles .chg-), ou le grand écran Sonadump (styles .sdn-), tous dans sonadump.css. */

"use strict";

const SonaNews = (() => {
  const SEEN = "sona.newsSeen";
  let busy = false, checkedAt = 0, started = false;

  /** L'annonce à montrer : la plus récente (les numéros ne font que monter), si cet appareil ne l'a pas vue. */
  const fresh = (list, seen) => (list?.[0] && list[0].id > seen ? list[0] : null);

  async function check() {
    if (busy || Date.now() - checkedAt < 15 * 60000) return;
    // Jamais par-dessus un autre écran (menu, récap, lecteur en grand, connexion) : on repassera.
    if (document.querySelector(".sheet-wrap, .sd, .recap, .np.open, .auth")) return;
    busy = true;
    try {
      await prefsPulled;  // la dernière annonce vue sur un autre appareil d'abord
      const news = fresh(await api("/announcements"), Number(store.get(SEEN)) || 0);
      checkedAt = Date.now();
      if (news) { show(news); store.set(SEEN, String(news.id)); pushPref("news_seen"); }
    } catch { /* hors ligne ou serveur pas à jour : au prochain retour sur l'app */ }
    finally { busy = false; }
  }

  function start() {
    if (!started) document.addEventListener("visibilitychange", () => { if (!document.hidden) check(); });
    started = true;
    setTimeout(check, 700); // la page d'accueil d'abord
  }

  const show = (news) => (news.style === "sonadump" ? dump(news) : news.style === "changelog" ? changelog(news) : sheet(news));

  /** Le texte d'un changelog : une ligne sans puce ouvre une rubrique, les lignes « • … » (ou « - … ») la remplissent. */
  function sections(body) {
    const out = [];
    for (const line of String(body || "").split("\n").map((l) => l.trim()).filter(Boolean)) {
      const item = line.match(/^[•*-]\s+(.*)$/);
      if (!item) { out.push({ title: line, items: [] }); continue; }
      if (!out.length) out.push({ title: "", items: [] });
      out[out.length - 1].items.push(item[1]);
    }
    return out;
  }

  function changelog(news) {
    const wrap = openSheet(`<header class="chg-head"><p class="chg-kicker">Changelog</p><h2 class="sheet-title">${esc(news.title)}</h2></header>
      <div class="chg-body">${sections(news.body).map((s, n) => `<section class="chg-sec" style="--n:${n}">${s.title ? `<h3><span aria-hidden="true">${String(n + 1).padStart(2, "0")}</span>${esc(s.title)}</h3>` : ""}<ul>${s.items.map((i) => `<li>${esc(i)}</li>`).join("")}</ul></section>`).join("")}</div>
      <div class="pill-row"><button class="btn" data-later>C'est noté</button></div>`, { cls: "news-sheet chg-sheet tall" });
    $("[data-later]", wrap).onclick = () => wrap.close();
  }

  function sheet(news) {
    const wrap = openSheet(`<h2 class="sheet-title">${esc(news.title)}</h2>${news.body ? `<p class="news-body">${esc(news.body)}</p>` : ""}
      <div class="pill-row">${news.link ? `<button class="btn ghost" data-later>Plus tard</button><button class="btn" data-go>Voir</button>` : `<button class="btn" data-later>C'est noté</button>`}</div>`, { cls: "news-sheet" });
    $("[data-later]", wrap).onclick = () => wrap.close();
    $("[data-go]", wrap)?.addEventListener("click", () => { wrap.close(); location.hash = news.link; });
  }

  // ── Le grand écran Sonadump ────────────────────────────────────────────

  /** Cinq pochettes en mosaïque : les titres de l'année, devinables mais pas dévoilés. */
  async function mosaics(canvases) {
    // Avant les vraies pochettes (ou sans écoutes) : une mosaïque grise propre à chaque carte.
    canvases.forEach((c) => {
      const g = c.getContext("2d", { willReadFrequently: true }); // 9 × 9 : le processeur suffit, sans surprise d'affichage
      for (let i = 0; i < 81; i++) { const v = 40 + Math.floor(Math.random() * 150); g.fillStyle = `rgb(${v},${v},${v})`; g.fillRect(i % 9, Math.floor(i / 9), 1, 1); }
    });
    const stats = await api(`/stats?period=year&offset=0&tz=${encodeURIComponent(tz())}`).catch(() => null);
    (stats?.top_tracks || []).filter((t) => t.cover_url).slice(0, canvases.length).forEach((t, n) => {
      const img = new Image();
      img.onload = () => canvases[n].getContext("2d").drawImage(img, 0, 0, 9, 9);
      img.src = big(t.cover_url, 120);
    });
  }

  function dump(news) {
    const theme = RECAP_THEMES[2026];
    const before = document.activeElement;
    const el = document.createElement("div");
    el.className = "sd sdn";
    el.setAttribute("role", "dialog");
    el.setAttribute("aria-modal", "true");
    el.setAttribute("aria-label", `${theme.name} : ${news.title}`);
    for (const [name, color] of Object.entries(theme.colors)) el.style.setProperty(`--sd-${name}`, color);
    const band = (side) => `<div class="sdn-band ${side}" aria-hidden="true"><div>${`<span>${theme.marquee} ✦</span>`.repeat(12)}</div></div>`;
    el.innerHTML = `${band("top")}
      <button class="sd-close" aria-label="Fermer">${icons.close}</button>
      <div class="sdn-stage">
        <div class="sdn-fan" aria-hidden="true">${[-2, -1, 0, 1, 2].map((i) => `<canvas width="9" height="9" style="--i:${i}"></canvas>`).join("")}</div>
        <h2 class="sdn-title"><span>Sonadump</span><b>26</b></h2>
        ${sdSticker(news.title, -3)}
        ${news.body ? `<p class="sdn-lead">${esc(news.body)}</p>` : ""}
        <div class="sd-actions"><button class="sd-btn" data-go>Découvrir mon Sonadump</button><button class="sd-btn sd-ghost" data-later>Plus tard</button></div>
      </div>
      ${band("bottom")}<div class="sdn-flash" aria-hidden="true"></div>`;
    document.body.append(el);
    mosaics($$("canvas", el));

    const close = () => {
      if (el.classList.contains("closing")) return;
      document.removeEventListener("keydown", onKey, true);
      el.classList.add("closing");
      setTimeout(() => el.remove(), 380);
      before?.focus?.();
    };
    // En capture : les raccourcis du lecteur (espace, flèches) ne doivent pas agir derrière.
    const onKey = (e) => {
      e.stopPropagation();
      if (e.key === "Escape") close();
      if (e.key !== "Tab") return; // Entrée et espace activent le bouton, comme d'habitude
      const buttons = $$("button", el);
      buttons[(buttons.indexOf(document.activeElement) + (e.shiftKey ? -1 : 1) + buttons.length) % buttons.length].focus();
      e.preventDefault();
    };
    document.addEventListener("keydown", onKey, true);
    $(".sd-close", el).onclick = close;
    $("[data-later]", el).onclick = close;
    $("[data-go]", el).onclick = async () => {
      const info = await api(`/stats/sonadump?tz=${encodeURIComponent(tz())}`).catch(() => null);
      close();
      if (info?.available) openRecap("year", info.offset);
      else location.hash = "#/stats";
    };
    $("[data-go]", el).focus({ preventScroll: true });
  }

  return { start, check, show, fresh, sections };
})();
