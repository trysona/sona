/* Sona : menu latéral « Rail ↔ Panneau » et barre de navigation mobile.
   Styles : sidebar.css. Variante retenue : B « Flottante » (docs/sidebar-variants/).

   - État ouvert / fermé mémorisé PAR APPAREIL (réglage `look.menu`, ouvert par défaut
     seulement sur grand écran) ; Ctrl/Cmd + B pour basculer.
   - Option « survol pour déplier » : fermé, le panneau passe par-dessus le contenu
     (sans le pousser) ; désactivable dans Réglages › Apparence.
   - Bascule animée sans toucher à la largeur : voir sidebar.css. Le contenu change de
     place d'un coup, puis glisse depuis son ancienne position (FLIP, transform seul).
   Utilise les fonctions d'app.js (icons, esc, state, account…) au moment de l'appel. */

"use strict";

const Sidebar = (() => {
  const WIDE = 1200;
  const mac = /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);
  const mod = mac ? "⌘" : "Ctrl";
  const alt = mac ? "⌥" : "Alt";

  /** Icônes de la barre : trait arrondi et remplissage translucide (`.t`), plus dense sur la page ouverte. */
  const art = (body) => `<svg class="icon duo" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;
  const HOUSE = art('<path class="t" d="M10 3.700a3.300 3.300 0 0 1 4 0l5 3.900a3.300 3.300 0 0 1 1.250 2.600v6.300a4 4 0 0 1-4 4h-8.500a4 4 0 0 1-4-4v-6.300A3.300 3.300 0 0 1 5 7.600z"/><path d="M8.700 13.200v2.300M12 11.200v6.300M15.300 13.200v2.300"/>');
  const LENS = art('<circle class="t" cx="10.800" cy="10.800" r="7.300"/><path d="M18.700 18.700l2 2M7.600 10.800a3.200 3.200 0 0 1 3.200-3.200"/>');
  const STACK = art('<rect class="t" x="3.500" y="9.300" width="17" height="11.200" rx="3.600"/><path d="M5.800 6.300h12.400M8.300 3.300h7.400"/>');
  const GRID = art('<rect class="t" x="3.500" y="3.500" width="7" height="7" rx="2.300"/><rect class="t" x="3.500" y="13.500" width="7" height="7" rx="2.300"/><rect class="t" x="13.500" y="13.500" width="7" height="7" rx="2.300"/><path d="M17 3.800v6.400M13.800 7h6.400"/>');
  const SWITCHES = art('<rect class="t" x="2.900" y="3.900" width="18.200" height="7" rx="3.500"/><rect class="t" x="2.900" y="13.300" width="18.200" height="7" rx="3.500"/><circle class="k" cx="17.300" cy="7.400" r="1.500"/><circle class="k" cx="6.700" cy="16.800" r="1.500"/>');

  /** Entrées principales. `key` : Alt + chiffre (1 à 7). */
  const MAIN = [
    ["Découvrir", [
      { id: "home", label: "Écouter", icon: "listen", art: HOUSE, key: 1 },
      { id: "search", label: "Rechercher", icon: "search", art: LENS, key: 2 },
    ]],
    ["Ma musique", [
      { id: "library", label: "Bibliothèque", icon: "library", art: STACK, key: 4 },
      // Une entrée fixe : la section « Playlists » est cachée quand le menu est replié.
      { id: "playlist/favoris", label: "Titres favoris", icon: "heartFill" },
    ]],
  ];
  /** Fonctions secondaires : regroupées dans « Plus », juste au-dessus des réglages. */
  const SECONDARY = [
    { id: "radios", label: "Radios", icon: "radio", key: 3 },
    { id: "clips", label: "Clips", icon: "tv" },
    { id: "stats", label: "Stats", icon: "stats", key: 5 },
    { id: "friends", label: "Amis", icon: "friends", key: 6, badge: "friendRequests" },
    { id: "party", label: "Sessions", icon: "headphones", key: 7, badge: "invites" },
    { id: "ideas", label: "SonaBox", icon: "bulb" },
  ];
  const SETTINGS = { id: "settings", label: "Réglages", icon: "gear", art: SWITCHES };
  const FAV = "playlist/favoris";
  /** L'entrée de l'équipe porte le nom du panneau de chacun ; rien pour les autres. */
  const staff = () => account?.is_team ? [{ id: "admin", label: account.is_admin ? "Administration" : account.is_staff ? "Modération" : "Communauté", icon: "lock" }] : [];
  /** Un CD dans le lecteur (app Windows seulement) : une entrée de plus sous « Ma musique ». */
  const CD = { id: "cd", label: "CD", icon: "disc" };

  const root = () => document.getElementById("sb");
  const h = (s) => esc(s);

  const s = { hover: false, focus: false, timer: null, counts: { friendRequests: 0, invites: 0, unread: 0 } };

  // ── État ─────────────────────────────────────────────────────────────────

  /** « ouvert » ou « rail » : choix de la personne, sinon selon la largeur de l'écran. */
  const mode = () => (look.menu === "ouvert" || look.menu === "rail" ? look.menu : innerWidth >= WIDE ? "ouvert" : "rail");
  const pinned = () => mode() === "ouvert";
  const hoverEnabled = () => look.hover !== false;

  function applyMode() {
    document.documentElement.dataset.menu = mode();
    paintOpen();
  }

  function paintOpen() {
    const el = root();
    if (!el) return;
    const open = pinned() || s.hover || s.focus;
    el.dataset.open = String(open);
    el.dataset.pinned = pinned() ? "open" : "closed";
    const btn = document.getElementById("sb-toggle");
    if (btn) {
      btn.setAttribute("aria-expanded", String(pinned()));
      btn.setAttribute("aria-label", pinned() ? "Réduire le menu" : "Garder le menu ouvert");
      const label = btn.querySelector(".sb-label");
      if (label) label.textContent = pinned() ? "Réduire le menu" : "Garder ouvert";
    }
    if (open) hideTip();
  }

  /** Bascule épinglé ouvert / fermé, avec glissement du contenu. */
  function toggle() {
    const targets = [document.getElementById("content"), !desktop && document.getElementById("topbar")].filter(Boolean);
    const before = targets.map((t) => t.getBoundingClientRect().left);
    s.hover = false;
    s.focus = false;
    setLook({ menu: pinned() ? "rail" : "ouvert" });
    applyMode();
    const settle = () => window.dispatchEvent(new Event("resize")); // recale ce qui suit la position du contenu (halo)
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return settle();
    const anims = targets.map((t, i) => {
      const dx = before[i] - t.getBoundingClientRect().left;
      if (!dx) return null;
      // Le lecteur du haut est centré par une transformation : on la garde pendant le glissement.
      const from = t.id === "topbar" ? `translateX(calc(-50% + ${dx}px))` : `translateX(${dx}px)`;
      const to = t.id === "topbar" ? "translateX(-50%)" : "none";
      return t.animate([{ transform: from }, { transform: to }], { duration: 230, easing: "cubic-bezier(0.32, 0.72, 0, 1)" });
    }).filter(Boolean);
    Promise.all(anims.map((a) => a.finished.catch(() => {}))).then(settle);
    // Bascules enchaînées : une animation annulée ne doit pas laisser le halo mal placé.
    clearTimeout(toggle.settleTimer);
    toggle.settleTimer = setTimeout(settle, 300);
  }

  // ── Survol et clavier ────────────────────────────────────────────────────

  function bindHover(el) {
    el.addEventListener("pointerenter", (e) => {
      if (e.pointerType !== "mouse" || pinned() || !hoverEnabled()) return;
      clearTimeout(s.timer);
      s.timer = setTimeout(() => { s.hover = true; paintOpen(); }, 120);
    });
    el.addEventListener("pointerleave", (e) => {
      if (e.pointerType !== "mouse") return;
      clearTimeout(s.timer);
      s.timer = setTimeout(() => { s.hover = false; paintOpen(); }, 160);
    });
    // Navigation au clavier : le panneau s'ouvre tant que le focus (visible) y est.
    el.addEventListener("focusin", (e) => {
      if (pinned() || !hoverEnabled() || !e.target.matches?.(":focus-visible")) return;
      s.focus = true;
      paintOpen();
    });
    el.addEventListener("focusout", (e) => {
      if (el.contains(e.relatedTarget)) return;
      s.focus = false;
      paintOpen();
    });
  }

  // ── Info-bulle du rail ───────────────────────────────────────────────────

  let tip = null;
  let tipTimer = null;
  function showTip(link) {
    clearTimeout(tipTimer);
    tipTimer = setTimeout(() => {
      const el = root();
      if (!el || el.dataset.open === "true" || isMobile()) return;
      tip ||= Object.assign(document.createElement("div"), { className: "sb-tip", role: "tooltip" });
      const key = link.dataset.key ? `<kbd>${alt} ${link.dataset.key}</kbd>` : "";
      tip.innerHTML = `<span>${h(link.dataset.tip || "")}</span>${key}`;
      if (!tip.isConnected) document.body.append(tip);
      const r = link.getBoundingClientRect();
      tip.style.left = `${r.right + 10}px`;
      tip.style.top = `${r.top + r.height / 2 - tip.offsetHeight / 2}px`;
      requestAnimationFrame(() => tip?.classList.add("show"));
    }, 380);
  }
  function hideTip() {
    clearTimeout(tipTimer);
    if (tip) tip.classList.remove("show");
  }

  // ── Rendu ────────────────────────────────────────────────────────────────

  const badgeHtml = (kind) => `<span class="sb-badge" data-badge="${kind}" hidden></span>`;

  function linkHtml(it) {
    const href = it.href || `#/${it.id}`;
    return `<a class="sb-link" href="${href}" data-nav="${it.id}" data-tip="${h(it.label)}" ${it.key ? `data-key="${it.key}"` : ""}>
      <span class="sb-ico">${it.art || icons[it.icon]}${it.badge ? badgeHtml(it.badge) : ""}</span><span class="sb-label">${h(it.label)}</span></a>`;
  }

  const entries = () => MAIN.flatMap(([, items], i) => [...items, ...(i === 1 && state.cd?.present ? [CD] : [])]);

  /** Sections du menu (panneau et tiroir mobile), avec les entrées qui vont et viennent. */
  function groups(cls = "") {
    return MAIN.map(([title, items], i) => {
      const list = [...items, ...(i === 1 && state.cd?.present ? [CD] : [])];
      return `<div class="${cls}" role="group" aria-label="${h(title)}"><h2 class="sb-title"><span>${h(title)}</span></h2>${list.map(linkHtml).join("")}</div>`;
    }).join("");
  }

  /** Les playlists ; `rest` : sans celles déjà épinglées juste au-dessus. */
  function playlistsHtml(rest = false) {
    const pinnedHere = new Set(rest && desktop ? pinList().map((p) => p.href) : []);
    const all = state.playlists || [], list = all.filter((p) => !pinnedHere.has(`#/playlist/${p.id}`)).slice(0, 40);
    if (all.length && !list.length) return "";
    return list.length
      ? list.map((p) => `<a class="sb-link" href="#/playlist/${p.id}" data-nav="playlist/${p.id}"><img class="thumb" src="${h(p.cover_url || (p.covers || [])[0] || "")}" alt="" loading="lazy"><span class="sb-label">${h(p.name)}</span></a>`).join("")
      : `<p class="sb-empty">Aucune playlist pour l'instant</p>`;
  }

  function profileHtml() {
    const name = account.display_name || account.username || "Moi";
    const status = account.guest ? "Compte temporaire" : account.is_admin ? "Administrateur" : account.is_staff ? "Modérateur" : account.is_team ? "Community manager" : account.username ? `@${account.username}` : "";
    return `<button class="sb-profile" id="sb-profile" type="button" aria-haspopup="menu" data-tip="${h(name)}">
        <span class="sb-ico">${avatar(account.avatar_url, name)}<span class="sb-badge dot" data-badge="unread" hidden></span></span>
        <span class="sb-name"><b>${h(name)}</b><small>${h(status)}</small></span></button>`;
  }

  /** HTML à insérer dans la grille de l'app (espace réservé + menu fixe). */
  function html() {
    return `<div class="sb-spacer" aria-hidden="true"></div>
    <nav class="sb" id="sb" aria-label="Navigation principale" data-open="false">
      <div class="sb-face" aria-hidden="true"></div>
      <div class="sb-liquid" id="sb-liquid" aria-hidden="true"><i></i></div>
      <div class="sb-top"><a class="sb-logo" href="#/home" aria-label="Sona, accueil"><span class="sb-brand"><svg viewBox="0 0 64 64" aria-hidden="true"><use href="#sona-mark"/></svg><span class="sb-word" aria-hidden="true">ona</span></span></a>
        <button class="sb-toggle" id="sb-toggle" type="button" aria-expanded="false" aria-controls="sb-scroll" data-tip="Menu" data-key="">
        <svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zm0 2v12h3.5V6zm5.500 0v12H19V6z"/></svg><span class="sb-label" hidden>Réduire le menu</span></button></div>
      <div class="sb-scroll" id="sb-scroll">
        <div class="sb-group" role="group" aria-label="Menu">
          ${entries().filter((it) => it.id !== FAV).map(linkHtml).join("")}
          <button class="sb-link" id="sb-more" type="button" aria-haspopup="dialog" aria-expanded="false" data-tip="Plus"><span class="sb-ico">${GRID}<span class="sb-badge dot" data-badge="secondary" hidden></span></span><span class="sb-label">Plus</span></button>
          ${linkHtml(SETTINGS)}
        </div>
        <hr class="sb-sep">
        <div class="sb-group" role="group" aria-label="Favoris">${linkHtml(entries().find((it) => it.id === FAV))}</div>
        <div class="sb-group sb-pins" id="sb-pins" role="group" aria-label="Épinglés">${pinsHtml()}</div>
        <div class="sb-group sb-pl-wrap" role="group" aria-label="Playlists"><div class="sb-pl" id="sb-pl">${playlistsHtml(true)}</div></div>
      </div>
      <div class="sb-foot">
        ${profileHtml()}
      </div>
    </nav>
    <div class="sb-bridge" id="sb-bridge" aria-hidden="true"><u></u><svg id="sb-blob" width="44" height="100%" preserveAspectRatio="none" aria-hidden="true"><path/></svg></div>
    <div class="sb-glow" id="sb-glow" aria-hidden="true"></div>`;
  }

  /** Après insertion : branche les événements. */
  function mount() {
    const el = root();
    if (!el) return;
    applyMode();
    bindHover(el);
    document.getElementById("sb-toggle").addEventListener("click", toggle);
    document.getElementById("sb-more").addEventListener("click", moreMenu);
    document.getElementById("sb-profile").addEventListener("click", profileMenu);
    el.addEventListener("pointerover", (e) => { const l = e.target.closest("[data-tip]"); if (l) showTip(l); });
    el.addEventListener("pointerout", hideTip);
    el.addEventListener("focusin", (e) => { const l = e.target.closest("[data-tip]"); if (l && e.target.matches(":focus-visible")) showTip(l); });
    el.addEventListener("focusout", hideTip);
    el.addEventListener("click", hideTip);
    el.addEventListener("contextmenu", hideTip);
    el.addEventListener("scroll", () => { hideTip(); placeLiquid(false); }, true);
    liquid.top = null;
    mark();
    paintBadges();
  }

  /** Page courante : `aria-current`, état actif, liste de playlists à jour. */
  function mark() {
    const links = [...document.querySelectorAll("[data-nav]")];
    const matches = (a, path) => path === a.dataset.nav || path.startsWith(`${a.dataset.nav}/`) || (a.dataset.nav === "admin" && path.startsWith("admin"));
    const hash = location.hash.replace(/^#\//, "") || "home";
    // Fiche (album, artiste…) sans entrée au menu : on garde allumée la rubrique d'où l'on vient.
    // Les réglages n'appartiennent à aucune rubrique : rien d'allumé, plutôt que la page précédente.
    const aside = /^(appearance|devices|status|health|sound|iphone)(\/|$)/.test(hash);
    // Page rangée dans « Plus » : c'est le bouton « Plus » qui s'allume.
    const inside = (path) => [...SECONDARY.map((it) => it.id), "admin", "exclusives", "devices", "recent"].some((id) => path === id || path.startsWith(`${id}/`));
    const listed = links.some((a) => matches(a, hash) && a.closest("#sb"));
    const inMore = !listed && (inside(hash) || (!aside && inside(nav?.tab || "")));
    const current = links.some((a) => matches(a, hash)) ? hash : aside || inMore ? "" : nav?.tab || "home";
    links.forEach((a) => {
      const on = matches(a, current);
      a.classList.toggle("active", on);
      if (on) a.setAttribute("aria-current", current === hash ? "page" : "true"); else a.removeAttribute("aria-current");
    });
    document.getElementById("sb-more")?.classList.toggle("active", inMore);
    // Barre du bas : « Plus » s'allume quand la page courante n'est pas l'un des 4 onglets.
    const tab = nav?.tab;
    document.querySelectorAll(".tabbar [data-tab]").forEach((b) => { if (b.dataset.tab === tab) b.setAttribute("aria-current", "page"); else b.removeAttribute("aria-current"); });
    const more = document.querySelector(".tabbar [data-more]");
    if (more) more.classList.toggle("active", !BAR.some(([id]) => id === tab));
    placeLiquid(true);
  }

  // ── Pastille « liquide » : la bordure de la page (côté menu) s'épaissit à sa hauteur, SANS rien dépasser, avec une lueur qui s'éteint avec la distance ──

  const liquid = { top: null, bottom: null };

  /** Dessine d'un seul tenant le col qui sort de la pastille et le trait de la bordure de la page (aucune couture).
   *  Repère : x = 44 est le bord gauche de la page ; la pastille finit à x ≈ 20 ; le col démarre dans la pastille (x = 10). */
  function blob(H) {
    const svg = document.getElementById("sb-blob");
    if (!svg) return;
    const cy = H / 2, hn = 13, X = 44, fh = 38;   // fh : demi-hauteur du trait au contact de la page (il s'arrête pile au bord, rien n'entre dans la page)
    svg.setAttribute("viewBox", `0 0 ${X} ${H}`);
    svg.firstElementChild.setAttribute("d",
      `M10 ${cy - hn} H26 C${X - 6} ${cy - hn} ${X} ${cy - hn - 6} ${X} ${cy - fh} V${cy + fh} C${X} ${cy + hn + 6} ${X - 6} ${cy + hn} 26 ${cy + hn} H10 Z`);
  }

  /** Place la pastille sous la page active. `animate` : étirement (le bord avant file, l'autre suit) puis petit rebond vers la droite. */
  function placeLiquid(animate = true) {
    const sb = root();
    const el = document.getElementById("sb-liquid");
    const bump = document.getElementById("sb-bridge");
    const glow = document.getElementById("sb-glow");
    if (!sb || !el || !bump || !glow || isMobile()) return;
    const link = sb.querySelector(".sb-link.active:not(.sb-toggle), .sb-profile.active");
    const box = sb.getBoundingClientRect();
    let r = link?.getBoundingClientRect();
    // Lien rangé dans la liste qui défile : caché s'il sort de la zone visible.
    const scroller = link?.closest(".sb-scroll")?.getBoundingClientRect();
    // (à moitié sorti aussi : la pastille, posée par-dessus, recouvrirait « Plus » ou le logo)
    if (r && scroller && (r.top < scroller.top - 2 || r.bottom > scroller.bottom + 2)) r = null;
    const parts = [el, bump, glow];
    if (!r || !r.height) { parts.forEach((n) => (n.style.opacity = "0")); sb.dataset.liquid = "off"; return; }
    sb.dataset.liquid = "on";
    const SWELL = 36;     // le trait épaissi de la bordure dépasse la pastille de 36 px en haut et en bas (il s'effile)
    const HALO = 120;     // demi-hauteur de la lueur
    const top = r.top - box.top;
    const bottom = box.bottom - r.bottom;
    const first = liquid.top == null || el.style.opacity !== "1";
    const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
    const set = () => {
      el.style.top = `${top}px`;
      el.style.bottom = `${bottom}px`;
      // Trait épaissi et lueur sont posés sur la bordure de la page : coordonnées de la fenêtre.
      bump.style.top = `${r.top - SWELL}px`;
      bump.style.bottom = `${innerHeight - r.bottom - SWELL}px`;
      blob(r.height + SWELL * 2);
      glow.style.top = `${r.top + r.height / 2 - HALO}px`;
    };
    if (first || !animate || reduce) {
      parts.forEach((n) => (n.style.transition = "none"));
      set();
      parts.forEach((n) => (n.style.opacity = "1"));
      void el.offsetHeight;
      parts.forEach((n) => (n.style.transition = ""));
    } else if (top !== liquid.top) {
      // Descendre : le bord du bas part le premier, celui du haut le rattrape (et inversement) : ça s'étire comme du liquide.
      const down = top > liquid.top;
      const lead = "180ms cubic-bezier(0.3, 0.9, 0.4, 1)";
      const trail = "420ms cubic-bezier(0.34, 1.45, 0.5, 1)";
      const move = `top ${down ? trail : lead}, bottom ${down ? lead : trail}`;
      el.style.transition = `${move}, width var(--sb-dur) var(--sb-ease), opacity 150ms`;
      bump.style.transition = `${move}, left var(--sb-dur) var(--sb-ease), opacity 150ms`;
      glow.style.transition = `top 420ms cubic-bezier(0.34, 1.2, 0.5, 1), left var(--sb-dur) var(--sb-ease), opacity 150ms`;
      set();
      // À l'arrivée : le trait de la bordure s'épaissit un peu plus, et la lueur s'enfle puis retombe.
      // le chemin se creuse de la pastille vers la page
      document.getElementById("sb-blob")?.animate([{ clipPath: "inset(-200px 100% -200px 0)" }, { clipPath: "inset(-200px 0 -200px 0)" }], { duration: 420, easing: "cubic-bezier(0.32, 0.72, 0, 1)", delay: 60, fill: "backwards" });
      glow.animate([{ transform: "scale(1)", opacity: 1 }, { transform: "scale(1.18)", opacity: 1, offset: 0.45 }, { transform: "scale(1)", opacity: 1 }], { duration: 560, easing: "ease-out", delay: 120 });
      clearTimeout(placeLiquid.t);
      placeLiquid.t = setTimeout(() => parts.forEach((n) => (n.style.transition = "")), 640);
    }
    liquid.top = top;
    liquid.bottom = bottom;
  }

  /** Un disque arrive ou part : l'entrée « CD » apparaît ou disparaît sans refaire tout le menu. */
  function renderCd() {
    document.querySelectorAll('.sb-link[data-nav="cd"]').forEach((a) => a.remove());
    if (!state.cd?.present) return mark();
    document.querySelectorAll('.sb-link[data-nav="library"]').forEach((a) => a.insertAdjacentHTML("afterend", linkHtml(CD)));
    mark();
  }

  function renderLists() {
    const pl = document.getElementById("sb-pl");
    if (pl) pl.innerHTML = playlistsHtml(true);
    const pins = document.getElementById("sb-pins");
    if (pins) pins.innerHTML = pinsHtml();
    mark();
  }

  function renderAccount() {
    const p = document.getElementById("sb-profile");
    if (p && account) { p.outerHTML = profileHtml(); document.getElementById("sb-profile")?.addEventListener("click", profileMenu); paintBadges(); }
  }

  // ── Pastilles ────────────────────────────────────────────────────────────

  function paintBadges() {
    document.querySelectorAll("[data-badge]").forEach((b) => {
      const n = b.dataset.badge === "secondary" ? s.counts.friendRequests + s.counts.invites : s.counts[b.dataset.badge] || 0;
      b.hidden = n <= 0;
      if (!b.classList.contains("dot")) b.textContent = n > 9 ? "9+" : String(n);
      const link = b.closest("a, button");
      if (link && !link.dataset.baseLabel) link.dataset.baseLabel = link.querySelector(".sb-label")?.textContent || "";
      if (link && link.dataset.baseLabel) link.setAttribute("aria-label", n > 0 ? `${link.dataset.baseLabel}, ${n} nouveau${n > 1 ? "x" : ""}` : link.dataset.baseLabel);
    });
    // Barre mobile : pastille sur Amis, point sur Plus.
    const friends = document.querySelector('.tabbar [data-tab="friends"] .tb-dot');
    if (friends) friends.hidden = !(s.counts.friendRequests > 0);
    const more = document.querySelector(".tabbar [data-more] .tb-dot");
    if (more) more.hidden = !(s.counts.invites > 0 || s.counts.unread > 0);
  }

  document.addEventListener("sona:notifications", (e) => {
    Object.assign(s.counts, { friendRequests: e.detail.friendRequests, invites: e.detail.invites, unread: e.detail.unread });
    paintBadges();
  });

  // ── Menus ────────────────────────────────────────────────────────────────

  /** Le contour du bouton et le raccord vers la carte, d'un seul trait. Repère : le bouton de (0, 0) à (w, h), le bord de la carte en X. */
  function linkSvg(w, h, X) {
    const c = h / 2, n = 9, k = 4, f = 9, r = c - n - k, R = w - 0.5, B = h - 0.5, P = X + 0.5;
    const top = `A${k} ${k} 0 0 1 ${R} ${c - n - k}`, end = `H${P - f}A${f} ${f} 0 0 1 ${P} ${c + n + f}`;
    const start = `${P} ${c - n - f}A${f} ${f} 0 0 1 ${P - f} ${c - n}H${R + k}${top}`;
    const back = `A${k} ${k} 0 0 1 ${R + k} ${c + n}${end}`;
    return `<svg width="${X + 3}" height="${h + 2}" aria-hidden="true"><path class="f" d="M${X + 2} ${c - n - f}L${start}V${c + n + k}${back}H${X + 2}Z"/>
      <path class="l" d="M${start}V${r + 0.5}A${r} ${r} 0 0 0 ${R - r} .5H${r + 0.5}A${r} ${r} 0 0 0 .5 ${r + 0.5}V${B - r}A${r} ${r} 0 0 0 ${r + 0.5} ${B}H${R - r}A${r} ${r} 0 0 0 ${R} ${B - r}V${c + n + k}${back}"/></svg>`;
  }

  /** « Plus » : les fonctions secondaires, dans un panneau qui sort à droite de la barre. Le bouton reste entouré tant qu'il est ouvert. */
  function moreMenu() {
    const hash = location.hash.replace(/^#\//, "") || "home";
    const row = (label, icon, run, { n = 0, id = "", on } = {}) => ({ label, icon, run, n, on, here: !!id && (hash === id || hash.startsWith(`${id}/`)) });
    const to = (id, label, icon, n = 0) => row(label, icons[icon], () => go(`#/${id}`), { id, n });
    const by = (id) => { const it = SECONDARY.find((x) => x.id === id); return to(it.id, it.label, it.icon, it.badge ? s.counts[it.badge] : 0); };
    const sections = [
      ["Découvrir", [by("radios"), by("clips"), to("exclusives", "Exclus", "sparkles"), to("recent", "Écoutes récentes", "clock")]],
      ["Ensemble", [by("friends"), by("party"), by("ideas")]],
      ["Toi", [by("stats"), to("devices", "Appareils", "devices"), to("appearance", "Apparence", "palette"),
        desktop ? to("iphone", "Sona sur iPhone", "phone") : row("Sona pour Windows", icons.download, () => window.open(WINDOWS_PAGE, "_blank", "noopener")),
        desktop && row("Mode jeu", icons.gamepad, toggleGameMode, { on: !!look.game }),
        ...staff().map((it) => to(it.id, it.label, it.icon)), isOwner() && to("health", "Santé de la lecture", "pulse")]],
    ].map(([title, list]) => [title, list.filter(Boolean)]);
    const all = sections.flatMap(([, list]) => list);
    let i = 0;
    const button = document.getElementById("sb-more");
    const wrap = openSheet(`<div class="plus">${sections.map(([title, list]) => `<section role="group" aria-label="${h(title)}"><h3>${h(title)}</h3><div>${list.map((t) =>
      `<button type="button" data-plus="${i++}"${t.here ? ' aria-current="page"' : ""}${t.on == null ? "" : ` aria-pressed="${t.on}"`}>${t.icon}<span>${h(t.label)}</span>${t.n > 0 ? `<em>${t.n > 9 ? "9+" : t.n}</em>` : t.on == null ? "" : '<i class="plus-switch"></i>'}</button>`).join("")}</div></section>`).join("")}</div>`,
    { cls: "plus-wrap", onClose: () => { button?.setAttribute("aria-expanded", "false"); removeEventListener("resize", wrap.close); } });
    const panel = wrap.querySelector(".sheet");
    panel.setAttribute("aria-label", "Plus");
    button?.setAttribute("aria-expanded", "true");
    // Menu déplié au survol : il se replie tout de suite, le panneau se pose contre la barre.
    clearTimeout(s.timer);
    s.hover = false;
    s.focus = false;
    paintOpen();
    const face = pinned() ? button : button.querySelector(".sb-ico"); // barre repliée : seule l'icône se voit
    const from = button.getBoundingClientRect(), box = root().getBoundingClientRect();
    const rail = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--sb-rail")) || 72;
    const edge = box.left + (pinned() ? box.width : rail);
    const height = panel.offsetHeight, y = Math.round(from.top), bh = button.offsetHeight;
    const left = Math.round(edge + 10);
    panel.style.left = `${left}px`;
    // La carte part de la hauteur du bouton ; le raccord arrive sur son bord droit, jamais dans un coin arrondi.
    panel.style.top = `${Math.round(Math.max(12, Math.min(y - 24, innerHeight - height - 12)))}px`;
    const x = Math.round(button.getBoundingClientRect().left);
    const link = Object.assign(document.createElement("div"), { className: "plus-link" });
    Object.assign(link.style, { left: `${x}px`, top: `${y}px` });
    const visible = face.offsetWidth;
    link.innerHTML = linkSvg(visible, bh, left - x);
    wrap.append(link);
    addEventListener("resize", wrap.close, { once: true });
    wrap.querySelectorAll("[data-plus]").forEach((b) => (b.onclick = () => { wrap.close(); all[+b.dataset.plus].run(); }));
  }

  function profileMenu() {
    const n = s.counts.unread;
    actionSheet(account.display_name || account.username || "Compte", [
      { icon: icons.user, label: "Compte", sub: account.guest ? "Créer ton compte" : "Pseudo, photo, connexion", run: () => go("#/settings/account") },
      !account.guest && { icon: icons.lock, label: "Confidentialité", run: () => go("#/settings/privacy") },
      !account.guest && { icon: icons.friends, label: n ? `Notifications (${n})` : "Notifications", run: () => SonaSettings.notificationsSheet() },
      { icon: icons.gear, label: "Réglages", run: () => go("#/settings") },
      { icon: icons.close, label: account.guest ? "Quitter Sona" : "Se déconnecter", danger: true, run: async () => { if (Sona.auth.isGuest()) return SonaUI.guestSheet({ leaving: true }); await Sona.auth.signOut(); signOutLocal(true); } },
    ]);
  }

  // ── Mobile : barre du bas (4 boutons larges + Plus) et tiroir « Plus » ────

  const BAR = [["home", "Écouter", "listen"], ["search", "Rechercher", "search"], ["library", "Bibliothèque", "library"], ["friends", "Amis", "friends"]];

  function tabbarHtml() {
    return `${BAR.map(([id, label, icon]) => `<button type="button" data-tab="${id}" aria-label="${h(label)}">${icons[icon]}<span>${h(label)}</span>${id === "friends" ? '<i class="tb-dot" hidden></i>' : ""}</button>`).join("")}
      <button type="button" data-more aria-haspopup="dialog" aria-label="Plus">${icons.more}<span>Plus</span><i class="tb-dot" hidden></i></button>`;
  }

  function bindTabbar() {
    document.querySelectorAll(".tabbar [data-tab]").forEach((b) => (b.onclick = () => selectTab(b.dataset.tab)));
    document.querySelector(".tabbar [data-more]")?.addEventListener("click", moreSheet);
  }

  /** Tiroir mobile : le même contenu que le panneau (sections, playlists, profil). */
  function moreSheet() {
    const name = account.display_name || account.username || "Moi";
    const wrap = openSheet(`<div class="more-sheet">
      <button class="more-profile sb-link" data-sheet-profile style="height:auto">${avatar(account.avatar_url, name)}<span class="sb-label"><b>${h(name)}</b><br><small style="color:var(--text-3)">${account.guest ? "Compte temporaire" : account.username ? `@${h(account.username)}` : ""}</small></span></button>
      ${groups()}
      <h2 class="sb-title"><span>Plus</span></h2>
      ${[...SECONDARY, ...staff(), { id: "exclusives", label: "Exclus", icon: "sparkles" }, { id: "devices", label: "Appareils", icon: "devices" }, { id: "recent", label: "Écoutes récentes", icon: "clock" }, { id: "settings", label: "Réglages", icon: "gear" }].map(linkHtml).join("")}
      <h2 class="sb-title"><span>Playlists</span></h2><div class="sb-pl">${playlistsHtml()}</div></div>`);
    wrap.querySelectorAll("[data-key]").forEach((a) => a.removeAttribute("data-key"));
    wrap.querySelectorAll("a[data-nav]").forEach((a) => a.addEventListener("click", () => wrap.close()));
    wrap.querySelector("[data-sheet-profile]")?.addEventListener("click", () => { wrap.close(); profileMenu(); });
    document.querySelectorAll(".more-sheet .sb-badge").forEach((b) => { const n = s.counts[b.dataset.badge] || 0; b.hidden = n <= 0; b.textContent = n > 9 ? "9+" : String(n); });
    mark();
  }

  // ── Clavier : Ctrl/Cmd + B, Alt + 1…7 ────────────────────────────────────

  document.addEventListener("keydown", (e) => {
    if (!root() || isMobile()) return;
    if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.code === "KeyB") { e.preventDefault(); toggle(); return; }
    if (e.altKey && !e.ctrlKey && !e.metaKey && /^Digit[1-7]$/.test(e.code)) {
      const n = Number(e.code.slice(5));
      const item = [...MAIN.flatMap(([, items]) => items), ...SECONDARY].find((it) => it.key === n);
      if (item) { e.preventDefault(); go(`#/${item.id}`); }
    }
  });

  // Largeur d'écran : sans choix explicite, le menu suit (ouvert ≥ 1200 px, rail en dessous).
  let lastWide = innerWidth >= WIDE;
  addEventListener("resize", () => {
    const wide = innerWidth >= WIDE;
    if (wide !== lastWide) { lastWide = wide; if (root()) applyMode(); }
    hideTip();
    placeLiquid(false);
  });
  // phoneScreen vient d'app.js, chargé après ce fichier.
  addEventListener("DOMContentLoaded", () => phoneScreen.addEventListener?.("change", () => { if (root()) applyMode(); }));

  return { html, mount, mark, placeLiquid, renderLists, renderCd, renderAccount, tabbarHtml, bindTabbar, toggle, moreSheet, applyMode, BAR };
})();

// Noms attendus par app.js et par les réglages.
function renderSidebarLists() { Sidebar.renderLists(); }
function renderSidebarAccount() { Sidebar.renderAccount(); }
