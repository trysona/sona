/* Sona : panneau d'administration et de modération (#/admin), utilisable au téléphone.

   Ce panneau ne protège rien par lui-même : chaque lecture passe par des fonctions
   SQL qui exigent le bon rôle dans l'équipe, chaque action par le service sona-accounts
   (rôle relu en base) qui la fait revérifier par la base. Cacher un bouton ou un
   onglet n'est qu'une commodité. */

"use strict";

const SonaAdmin = (() => {
  const { social, svc } = window.Sona;
  const h = (s) => esc(s);
  const guard = (fn) => async (...a) => { try { return await fn(...a); } catch (e) { toast(e.message); } };
  const date = (iso) => (iso ? new Date(iso).toLocaleString("fr-FR", { dateStyle: "short", timeStyle: "short" }) : "—");
  const TABS = [["dashboard", "Tableau de bord"], ["team", "Équipe"], ["users", "Utilisateurs"], ["reports", "Signalements"], ["appeals", "Contestations"], ["content", "Contenu"], ["community", "Idées et avis"], ["news", "Annonces"], ["rules", "Règles"], ["audit", "Journal"]];
  const STATUS_LABEL = { active: "Actif", quarantined: "Quarantaine", suspended: "Suspendu", banned: "Banni" };
  const ROLE_LABEL = { user: "Utilisateur", community: "Community manager", moderator: "Modérateur", admin: "Admin" };
  const KIND_LABEL = { warning: "Avertissement", suspension: "Suspension", ban: "Bannissement", quarantine: "Quarantaine" };
  const PROVIDER_LABEL = { email: "E-mail", google: "Google", discord: "Discord", github: "GitHub" };
  const providers = (l) => (l || []).map((p) => h(PROVIDER_LABEL[p] || p)).join(", ") || "—";
  const ALERT_LABEL = { new_report: "Nouveau signalement", new_appeal: "Nouvelle contestation", auto_quarantine: "Quarantaine automatique", report_escalated: "Signalement transmis", signup_spike: "Pic d'inscriptions", signup_burst: "Inscriptions en rafale" };
  const REPORT_STATUS = { open: "Ouvert", in_progress: "En cours", resolved: "Résolu", dismissed: "Rejeté" };
  const AUDIT_LABEL = {
    "sanction.warning": "Avertissement", "sanction.suspension": "Suspension", "sanction.ban": "Bannissement", "sanction.quarantine": "Quarantaine",
    "sanction.auto_quarantine": "Quarantaine automatique", "sanction.lift": "Sanction levée", "profile.reset": "Profil réinitialisé", "role.set": "Rôle modifié",
    "account.delete": "Compte supprimé", "account.delete_self": "Compte supprimé par la personne", "identifier.ban": "Identifiant bloqué", "forbidden_term.add": "Mot interdit ajouté",
    "report.escalate": "Signalement transmis à un modérateur", "report.open": "Signalement rouvert ou annoté", "report.in_progress": "Signalement pris en charge", "report.resolved": "Signalement résolu", "report.dismissed": "Signalement rejeté",
    "appeal.accept": "Contestation acceptée", "appeal.reject": "Contestation refusée", "sessions.revoke": "Appareils déconnectés",
    "content.hide": "Playlist masquée", "content.delete": "Playlist supprimée", "idea.status": "Statut d'une idée", "community.hide": "Idée ou avis masqué", "community.restore": "Idée ou avis rétabli", "community.delete": "Idée ou avis supprimé", "session.close": "Session fermée", "session.kick": "Expulsion d'une session", "session.delete_message": "Message supprimé",
  };
  const isAdmin = () => !!account?.is_admin;
  /** Community manager : dans l'équipe, sans les droits d'un modérateur. */
  const isCommunity = () => !!account?.is_team && !account.is_staff;
  const COMMUNITY_TABS = ["dashboard", "team", "news", "community", "reports"];
  const ADMIN_TABS = ["rules", "audit"];
  const allowed = (tab) => (isCommunity() ? COMMUNITY_TABS.includes(tab) : tab === "news" ? isOwner() : isAdmin() || !ADMIN_TABS.includes(tab));
  const panelTitle = () => (isAdmin() ? "Administration" : isCommunity() ? "Communauté" : "Modération");
  const list = { search: "", role: "", status: "", provider: "", guest: "no", offset: 0 };

  // ── Mouvement : une pastille qui glisse, des lignes qui arrivent ou s'en vont ──

  const OUT = "cubic-bezier(.16, 1, .3, 1)";
  const still = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
  const num = (n) => Number(n || 0).toLocaleString("fr-FR");
  const BOXES = [".admin-tabs", ".admin-seg"];
  const pending = {};       // ce qui attend, affiché sur les onglets une fois connu
  const counted = new Map(); // derniers chiffres affichés : le compteur repart de là
  let gen = 0;
  let replay = false;       // un filtre a changé : la liste rejoue son entrée
  let hold = null;          // défilement à garder après une action
  let arrived = null;       // élément d'équipe qu'on vient d'envoyer

  /** Où se trouve la pastille, même en plein mouvement. */
  function pillAt(box) {
    const pill = box && $(":scope > .glide", box);
    if (!pill) return null;
    const css = getComputedStyle(pill);
    const m = new DOMMatrix(css.transform === "none" ? "" : css.transform);
    return { x: pill.offsetLeft + m.e, y: pill.offsetTop + m.f, w: parseFloat(css.width) };
  }

  /** Pose la pastille sous le choix actif ; `from` : d'où elle part. */
  function glide(box, from = pillAt(box)) {
    const on = box && $(":scope > .on", box);
    if (!on?.offsetWidth) return;
    let pill = $(":scope > .glide", box);
    if (!pill) {
      pill = Object.assign(document.createElement("i"), { className: "glide" });
      pill.setAttribute("aria-hidden", "true");
      box.prepend(pill);
      box.classList.add("glides");
      // Largeur ou police qui change : la pastille suit.
      new ResizeObserver(() => place(box, pill)).observe(box);
    }
    place(box, pill);
    pill.getAnimations().forEach((a) => a.cancel());
    const left = on.offsetLeft - (box.clientWidth - on.offsetWidth) / 2;
    box.scrollTo({ left, behavior: from && !still() ? "smooth" : "auto" });
    if (from && !still()) pill.animate([{ transform: `translate(${from.x - on.offsetLeft}px, ${from.y - on.offsetTop}px)`, width: `${from.w}px` }, { transform: "none", width: `${on.offsetWidth}px` }], { duration: 420, easing: OUT });
  }
  function place(box, pill) {
    const on = $(":scope > .on", box);
    if (on) Object.assign(pill.style, { left: `${on.offsetLeft}px`, top: `${on.offsetTop}px`, width: `${on.offsetWidth}px`, height: `${on.offsetHeight}px` });
  }

  /** Une ligne traitée se replie avant que la liste ne soit redessinée. */
  async function leave(row) {
    if (!row || still()) return;
    const height = `${row.offsetHeight}px`;
    Object.assign(row.style, { overflow: "hidden", minHeight: "0", pointerEvents: "none" });
    await row.animate([{ height, opacity: 1 }, { height, opacity: 0, offset: .35 }, { height: "0px", paddingBlock: "0px", opacity: 0 }], { duration: 380, easing: OUT, fill: "forwards" }).finished.catch(() => {});
  }

  function countUp(el) {
    const to = +el.dataset.count;
    const from = counted.get(el.dataset.key) ?? 0;
    counted.set(el.dataset.key, to);
    if (from === to || still()) return;
    const start = performance.now();
    const step = (now) => {
      const t = Math.min(1, Math.max(0, (now - start) / 750));
      el.textContent = num(Math.round(from + (to - from) * (1 - (1 - t) ** 4)));
      if (t < 1 && el.isConnected) requestAnimationFrame(step);
    };
    step(start);
  }
  const count = (n, key) => `<b data-count="${+n || 0}" data-key="${key}">${num(n)}</b>`;

  /** Redessine la section sans remonter en haut de la page. */
  function refresh() {
    hold = $("#content")?.scrollTop ?? null;
    return route();
  }

  /** Bouton occupé le temps d'un envoi : pas de double envoi. */
  async function busy(button, label, run) {
    const text = button.textContent;
    button.disabled = true;
    button.textContent = label;
    try { return await run(); } finally { button.disabled = false; button.textContent = text; }
  }

  const tabsHtml = (tab, kept) => `<nav class="admin-tabs${kept ? " kept" : ""}" aria-label="Sections de l'administration">${TABS.filter(([t]) => allowed(t)).map(([t, l]) => `<a href="#/admin/${t}" data-tab="${t}" class="${t === tab ? "on" : ""}" ${t === tab ? 'aria-current="page"' : ""}>${l}${pending[t] ? ` <span class="tab-n">${pending[t]}</span>` : ""}</a>`).join("")}</nav>`;
  const LOADING = `<div class="adm-loading" aria-hidden="true">${`<div class="skeleton"></div>`.repeat(4)}</div>`;
  const frame = (tab, body, kept) => cpage(`<h1 class="page-title">${panelTitle()}</h1><p class="page-sub">Ton rôle : ${ROLE_LABEL[account.role] || h(account.role)}</p>${tabsHtml(tab, kept)}<div class="admin set-body" ${kept ? "" : 'aria-busy="true"'}>${body}</div>`);

  async function view(tab = "dashboard") {
    if (!account?.is_team) return cpage(empty(icons.lock, "Accès réservé", "Cette page est réservée à l'équipe de Sona."));
    if (!TABS.some(([t]) => t === tab) || !allowed(tab)) tab = "dashboard";
    const mine = ++gen;
    const root = $("#content");
    const keep = hold;
    hold = null;
    const nav = $(".admin-tabs", root);
    const current = $(".on", nav || undefined)?.dataset.tab;
    const fresh = !nav || current !== tab || replay;
    replay = false;
    if (!nav) {
      root.innerHTML = frame(tab, LOADING, false);
      glide($(".admin-tabs", root), null);
    } else if (current !== tab) {
      // Le menu reste en place : la pastille part tout de suite, la section se charge dessous.
      $$("a", nav).forEach((a) => {
        a.classList.toggle("on", a.dataset.tab === tab);
        if (a.dataset.tab === tab) a.setAttribute("aria-current", "page"); else a.removeAttribute("aria-current");
      });
      glide(nav);
      const old = $(".admin", root);
      if (old) { old.innerHTML = LOADING; old.setAttribute("aria-busy", "true"); }
    } else if (keep != null) root.scrollTop = keep;
    const body = await ({ dashboard: isCommunity() ? communityDashboard : dashboard, team, users, reports, appeals, content, community: () => SonaCommunityAdmin.view(), news: isOwner() ? news : proposals, rules, audit }[tab])();
    if (mine !== gen) return null;
    const trail = BOXES.map((sel) => { const box = $(sel, root); return box && { pill: pillAt(box), scroll: box.scrollLeft, focus: box.contains(document.activeElement) }; });
    // Juste avant le prochain affichage, la page étant en place.
    requestAnimationFrame(() => { if (mine === gen) settle(trail, fresh, keep); });
    return frame(tab, body, true);
  }

  function settle(trail, fresh, keep) {
    const root = $("#content");
    const body = root && $(".admin", root);
    if (!body) return;
    body.classList.toggle("fresh", fresh);
    BOXES.forEach((sel, i) => {
      const box = $(sel, root);
      if (!box) return;
      if (trail[i]) box.scrollLeft = trail[i].scroll;
      glide(box, trail[i]?.pill ?? null);
      if (trail[i]?.focus) $(":scope > .on", box)?.focus({ preventScroll: true });
    });
    // Filtres : le choix se voit dès l'appui, sans attendre la réponse.
    const seg = $(".admin-seg", root);
    if (seg) {
      $$("button", seg).forEach((b) => b.setAttribute("aria-pressed", b.classList.contains("on")));
      seg.addEventListener("click", (e) => { const b = e.target.closest("button"); if (b) { replay = true; choose(seg, b); } }, true);
    }
    $$("[data-count]", body).forEach(countUp);
    if (keep != null) root.scrollTop = keep;
    const row = arrived && $(`[data-item="${arrived}"]`, body);
    arrived = null;
    if (row && !still()) row.animate([{ height: "0px", minHeight: "0px", paddingBlock: "0px", opacity: 0, overflow: "hidden" }, { height: `${row.offsetHeight}px`, opacity: 1, overflow: "hidden" }], { duration: 520, easing: OUT });
  }

  function choose(seg, button) {
    $$(":scope > button", seg).forEach((x) => { x.classList.toggle("on", x === button); x.setAttribute("aria-pressed", x === button); });
    glide(seg);
  }

  // ── Tableau de bord ──────────────────────────────────────────────────────

  async function dashboard() {
    const [d, g, alerts] = await Promise.all([social.rpc("admin_dashboard"), social.rpc("admin_guest_stats").catch(() => null), social.table("admin_alerts").select("*").order("created_at", { ascending: false }).limit(8).then((r) => r.data || [])]);
    const days = d.signups_per_day || [];
    const total = days.reduce((n, x) => n + (+x.count || 0), 0);
    Object.assign(pending, { reports: d.open_reports, appeals: d.open_appeals });
    const attr = (href, status) => `href="${href}" ${status ? `data-stat="${status}"` : ""}`;
    // Ce qui attend une décision est en blanc plein ; le reste n'est que des chiffres.
    const todo = (n, label, href, status) => `<a class="adm-todo ${n ? "hot" : ""}" ${attr(href, status)}>${count(n, label)}<span>${label}</span></a>`;
    const fig = (n, label, href, status) => (href ? `<a ${attr(href, status)}>${count(n, label)}<span>${label}</span></a>` : `<div>${count(n, label)}<span>${label}</span></div>`);
    setTimeout(() => $$("[data-stat]").forEach((a) => a.addEventListener("click", () => Object.assign(list, { search: "", role: "", provider: "", guest: "", status: a.dataset.stat, offset: 0 }))));
    const about = (p = {}) => [REASON_LABEL[p.reason], TYPE_LABEL[p.target_type], p.reports && `${p.reports} signalements`, p.ip, p.signups_last_hour && `${p.signups_last_hour} en une heure`].filter(Boolean).join(" · ");
    const alertHref = { new_report: "#/admin/reports", auto_quarantine: "#/admin/reports", new_appeal: "#/admin/appeals", report_escalated: "#/admin/reports" };
    const alert = (a) => {
      const inner = `<span class="set-text"><b>${h(ALERT_LABEL[a.kind] || a.kind)}</b><small>${h([about(a.payload), date(a.created_at)].filter(Boolean).join(" · "))}</small></span>`;
      return alertHref[a.kind] ? `<a class="set-row" href="${alertHref[a.kind]}">${inner}${icons.right}</a>` : `<div class="set-row">${inner}</div>`;
    };
    return `<h2 class="sr">À traiter</h2><div class="adm-todos">${todo(d.open_reports, "Signalements", "#/admin/reports")}${todo(d.open_appeals, "Contestations", "#/admin/appeals")}${todo(d.quarantined, "Quarantaine", "#/admin/users", "quarantined")}</div>
      <h2 class="sr">Comptes</h2><div class="adm-figs">${fig(d.total_users, "Comptes")}${fig(d.active_24h, "Actifs 24 h")}${fig(d.active_7d, "Actifs 7 j")}${fig(d.banned, "Bannis", "#/admin/users", "banned")}${fig(d.suspended, "Suspendus", "#/admin/users", "suspended")}</div>
      <section class="section"><div class="section-head"><h2>Nouveaux inscrits</h2><span class="muted">${num(total)} en 14 jours</span></div>
        ${barChart(days.map((x) => x.count), days.map((x) => x.day.slice(8)), { highlight: days.length - 1 })}</section>
      ${g ? guestSection(g) : ""}
      <section class="section"><div class="section-head"><h2>Dernières alertes</h2></div><div class="set-group">
        ${alerts.map(alert).join("") || `<p class="set-row muted">Aucune alerte.</p>`}</div></section>`;
  }

  /** Le community manager voit la vie de la communauté, pas les sanctions ni les comptes. */
  async function communityDashboard() {
    const [d, items] = await Promise.all([social.rpc("community_dashboard"), social.rpc("team_list")]);
    Object.assign(pending, { reports: d.open_reports, community: d.new_ideas, team: d.tasks });
    const todo = (n, label, href) => `<a class="adm-todo ${n ? "hot" : ""}" href="${href}">${count(n, label)}<span>${label}</span></a>`;
    const fig = (n, label) => `<div>${count(n, label)}<span>${label}</span></div>`;
    const mine = items.filter((t) => t.to_id === account.id && !t.done_at).slice(0, 5);
    return `<h2 class="sr">À traiter</h2><div class="adm-todos">${todo(d.new_ideas, "Idées à trier", "#/admin/community")}${todo(d.open_reports, "Signalements", "#/admin/reports")}${todo(d.tasks, "Pour toi", "#/admin/team")}</div>
      <h2 class="sr">Communauté</h2><div class="adm-figs four">${fig(d.members, "Comptes")}${fig(d.new_members_7d, "Nouveaux, 7 j")}${fig(d.ideas, "Idées")}${fig(d.reviews_7d, "Avis, 7 j")}</div>
      ${mine.length ? `<section class="section"><div class="section-head"><h2>Tes tâches</h2></div><div class="set-group">${mine.map((t) => `<a class="set-row" href="#/admin/team"><span class="set-text"><b>${h(t.title)}</b><small>${TEAM_KIND[t.kind]} de @${h(t.from_name)} ${dueBadge(t)}</small></span>${icons.right}</a>`).join("")}</div></section>` : ""}
      ${guestSection(d.guests)}`;
  }

  /** Qui a essayé Sona sans compte, et combien sont restés. Compteurs anonymes : ils survivent aux comptes supprimés. */
  function guestSection(g) {
    const rate = g.created ? Math.min(100, Math.round((g.converted / g.created) * 100)) : 0;
    const fig = (n, label) => `<div>${count(n, label)}<span>${label}</span></div>`;
    const days = g.per_day || [];
    const max = Math.max(1, ...days.flatMap((x) => [x.created, x.converted]));
    const height = (n) => (n ? Math.max(4, (n / max) * 100) : 0);
    const says = (x) => `${shortDate(`${x.day}T12:00`)} : ${x.created} essai${x.created > 1 ? "s" : ""}, ${x.converted} compte${x.converted > 1 ? "s" : ""} créé${x.converted > 1 ? "s" : ""}`;
    setTimeout(() => $("[data-guests]")?.addEventListener("click", () => Object.assign(list, { search: "", role: "", provider: "", status: "", guest: "yes", offset: 0 })));
    return `<section class="section adm-guests"><div class="section-head"><h2>Essais sans compte</h2>${allowed("users") ? `<a class="muted" href="#/admin/users" data-guests>${num(g.current)} en ce moment</a>` : `<span class="muted">${num(g.current)} en ce moment</span>`}</div>
        <div class="adm-figs">${fig(g.created, "Ont essayé")}${fig(g.converted, "Compte créé")}<div><b>${rate} %</b><span>Sont restés</span></div>${fig(g.left, "Partis")}${fig(g.expired, "Expirés (24 h)")}</div>
        ${g.removed ? `<p class="muted">${num(g.removed)} supprimé${g.removed > 1 ? "s" : ""} autrement.</p>` : ""}
        <p class="adm-key"><span><i></i>Essais</span><span><i class="hi"></i>Comptes créés</span><span>14 derniers jours</span></p>
        <div class="bars-chart duo" role="img" aria-label="${h(days.filter((x) => x.created || x.converted).map(says).join(" ; ") || "Aucun essai en 14 jours")}">${days.map((x) => `<div class="bc-col" title="${h(says(x))}"><div class="bc-pair"><div class="bc-bar" style="height:${height(x.created)}%"></div><div class="bc-bar hi" style="height:${height(x.converted)}%"></div></div><span class="bc-l">${x.day.slice(8)}</span></div>`).join("")}</div></section>`;
  }

  // ── Équipe : tâches, notes, fichiers et annonces proposées ───────────────

  const TEAM_KIND = { task: "Tâche", note: "Note", file: "Fichier", announcement: "Annonce proposée" };
  let newsDraft = null;

  const shortDate = (iso) => new Date(iso).toLocaleDateString("fr-FR", { day: "numeric", month: "short" });

  function dueBadge(t) {
    if (!t.due_on || t.done_at) return "";
    const today = new Date().toLocaleDateString("sv"); // AAAA-MM-JJ, à l'heure d'ici
    const day = shortDate(`${t.due_on}T12:00`);
    return t.due_on < today ? `<span class="badge banned">En retard, ${day}</span>` : t.due_on === today ? `<span class="badge open">Aujourd'hui</span>` : `<span class="badge">Pour le ${day}</span>`;
  }

  async function team() {
    const [members, items] = await Promise.all([social.rpc("team_members"), social.rpc("team_list")]);
    const others = members.filter((m) => m.id !== account.id);
    setTimeout(() => bindTeam(items, others));
    const open = items.filter((t) => !t.done_at);
    const done = items.filter((t) => t.done_at);
    pending.team = open.filter((t) => t.to_id === account.id).length;
    const who = (t) => (t.to_id === account.id ? `de @${h(t.from_name)}` : t.from_id === account.id ? `à @${h(t.to_name)}` : `de @${h(t.from_name)} à @${h(t.to_name)}`);
    // La base n'accepte « fait » que du destinataire et « supprimer » que de l'auteur (ou d'un admin).
    const tick = (t) => {
      const box = `<svg viewBox="0 0 28 28" aria-hidden="true"><circle cx="14" cy="14" r="12.5"/><path d="M8.500 14.500l3.800 3.800 7.400-8"/></svg>`;
      return isAdmin() || t.to_id === account.id
        ? `<button type="button" class="tick" data-done="${t.id}" aria-pressed="${!!t.done_at}" aria-label="${t.done_at ? "Rouvrir" : "Marquer comme fait"} : ${h(t.title)}">${box}</button>`
        : `<span class="tick" role="img" aria-label="${t.done_at ? "Fait" : "En attente"}">${box}</span>`;
    };
    const card = (t) => `<div class="set-row team-row ${t.done_at ? "done" : ""}" data-item="${t.id}">${tick(t)}<div class="set-text"><b>${h(t.title)}</b>
      <small>${TEAM_KIND[t.kind]} ${who(t)} · ${shortDate(t.created_at)} ${dueBadge(t)}</small>
      ${t.body ? `<p>${h(t.body)}</p>` : ""}
      ${t.url || (t.kind === "announcement" && isOwner() && !t.done_at) ? `<div class="pill-row">${t.url ? `<a class="btn small ghost" href="${h(t.url)}" target="_blank" rel="noopener noreferrer">${icons.link} Ouvrir le lien</a>` : ""}${t.kind === "announcement" && isOwner() && !t.done_at ? `<button class="btn small" data-prepare="${t.id}">Préparer l'annonce</button>` : ""}</div>` : ""}</div>
      ${isAdmin() || t.from_id === account.id ? `<button type="button" class="row-del" data-remove="${t.id}" aria-label="Supprimer : ${h(t.title)}">${icons.trash}</button>` : ""}</div>`;
    return `<div class="section-head team-head"><h2>En cours</h2>${others.length ? `<button type="button" class="btn" data-compose>${icons.plus} Envoyer</button>` : ""}</div>
      ${others.length ? "" : `<p class="muted">Personne d'autre dans l'équipe. Un admin donne les rôles depuis « Utilisateurs ».</p>`}
      <div class="set-group">${open.map(card).join("") || `<p class="set-row muted">Tout est fait.</p>`}</div>
      ${done.length ? `<h3 class="set-head">Terminés</h3><div class="set-group">${done.map(card).join("")}</div>` : ""}`;
  }

  function composeSheet(others, kind = "task") {
    const kinds = { ...TEAM_KIND, announcement: "Annonce" };
    const wrap = openSheet(`<h2 class="sheet-title">Envoyer à l'équipe</h2><form class="team-form">
        <div class="segmented small admin-seg" role="group" aria-label="Type">${Object.entries(kinds).map(([v, l]) => `<button type="button" data-kind="${v}" class="${v === kind ? "on" : ""}" aria-pressed="${v === kind}">${l}</button>`).join("")}</div>
        <label>Pour<select class="field" name="to">${others.map((m) => `<option value="${m.id}">@${h(m.username)} (${ROLE_LABEL[m.role]})</option>`).join("")}</select></label>
        <label>Titre<input class="field" name="title" maxlength="80" required></label>
        <label>Détails<textarea class="field area" name="body" maxlength="1500" rows="3"></textarea></label>
        <label>Lien (Drive, image, maquette…)<input class="field" name="url" type="url" pattern="https://.*" maxlength="500" placeholder="https://"></label>
        <label>Échéance<input class="field" name="due" type="date"></label>
        <div class="pill-row"><button type="button" class="btn ghost" data-cancel>Annuler</button><button class="btn" type="submit">Envoyer</button></div></form>`, { cls: "admin-sheet" });
    const seg = $(".admin-seg", wrap);
    glide(seg, null);
    $$("button", seg).forEach((b) => (b.onclick = () => choose(seg, b)));
    $("[data-cancel]", wrap).onclick = () => wrap.close();
    $("form", wrap).onsubmit = guard(async (e) => {
      e.preventDefault();
      const f = new FormData(e.target);
      await busy($("[type=submit]", wrap), "Envoi…", async () => {
        arrived = await social.rpc("team_add", { p_to: f.get("to"), p_kind: $(".on", seg).dataset.kind, p_title: String(f.get("title")).trim(), p_body: String(f.get("body")).trim(), p_url: String(f.get("url")).trim() || null, p_due: f.get("due") || null });
      });
      toast("Envoyé");
      wrap.close();
      route();
    });
  }

  function bindTeam(items, others) {
    const find = (id) => items.find((t) => t.id === id);
    const rowOf = (b) => b.closest(".team-row");
    $("[data-compose]")?.addEventListener("click", () => composeSheet(others));
    $$("[data-done]").forEach((b) => (b.onclick = guard(async () => {
      const done = !find(b.dataset.done).done_at;
      const row = rowOf(b);
      const mark = (on) => { row.classList.toggle("done", on); b.setAttribute("aria-pressed", on); };
      b.disabled = true;
      haptic();
      mark(done);
      try {
        // La coche a le temps de se dessiner, même si la réponse est immédiate.
        await Promise.all([social.rpc("team_done", { p_id: b.dataset.done, p_done: done }), new Promise((ok) => setTimeout(ok, still() ? 0 : 420))]);
      } catch (e) { mark(!done); b.disabled = false; throw e; }
      await leave(row);
      if (row.isConnected) refresh();
    })));
    $$("[data-remove]").forEach((b) => (b.onclick = guard(async () => {
      if (!(await confirmSheet("Supprimer cet élément ?", "Supprimer"))) return;
      await social.rpc("team_delete", { p_id: b.dataset.remove });
      await leave(rowOf(b));
      if (b.isConnected) refresh();
    })));
    $$("[data-prepare]").forEach((b) => (b.onclick = () => { newsDraft = find(b.dataset.prepare); location.hash = "#/admin/news"; }));
  }

  // ── Utilisateurs ─────────────────────────────────────────────────────────

  async function users() {
    const args = { p_search: list.search || null, p_role: list.role || null, p_status: list.status || null, p_provider: list.provider || null, p_limit: 20, p_offset: list.offset };
    const rows = await social.rpc("admin_list_users", { ...args, p_guest: { yes: true, no: false }[list.guest] ?? null })
      .catch((e) => { if (e.original?.code === "PGRST202") return social.rpc("admin_list_users", args); throw e; }); // base pas encore à jour : liste sans ce tri
    const total = rows[0]?.total ?? 0;
    setTimeout(() => bindUsers(total));
    const opt = (cur, items) => items.map(([v, l]) => `<option value="${v}" ${cur === v ? "selected" : ""}>${h(l)}</option>`).join("");
    return `<form class="admin-filters" id="user-filters"><input class="field" name="q" value="${h(list.search)}" placeholder="Pseudo, e-mail ou ID" aria-label="Rechercher un utilisateur" enterkeyhint="search">
        <select class="field small" name="role" aria-label="Rôle">${opt(list.role, [["", "Tous les rôles"], ["user", "Utilisateurs"], ["community", "Community managers"], ["moderator", "Modérateurs"], ["admin", "Admins"]])}</select>
        <select class="field small" name="status" aria-label="Statut">${opt(list.status, [["", "Tous les statuts"], ["active", "Actifs"], ["quarantined", "Quarantaine"], ["suspended", "Suspendus"], ["banned", "Bannis"]])}</select>
        <select class="field small" name="provider" aria-label="Méthode de connexion">${opt(list.provider, [["", "Toutes méthodes"], ["email", "E-mail"], ["google", "Google"], ["discord", "Discord"], ["github", "GitHub"]])}</select>
        <button class="btn">Chercher</button></form>
      <div class="segmented small admin-seg user-kind" role="group" aria-label="Type de compte">${[["no", "Comptes"], ["yes", "Temporaires"], ["", "Tous"]].map(([v, l]) => `<button type="button" data-guest="${v}" class="${list.guest === v ? "on" : ""}">${l}</button>`).join("")}</div>
      <p class="muted">${num(total)} compte${total > 1 ? "s" : ""}${list.guest === "yes" ? ` temporaire${total > 1 ? "s" : ""}. Supprimés au départ, ou après 24 h sans activité.` : ""}</p>
      <div class="set-group">${rows.map((u) => `<button type="button" class="set-row user-row" data-user="${u.id}">${avatar(u.avatar_url, u.username)}<span class="set-text"><b>${h(u.username)} ${u.is_guest ? `<span class="badge guest-tag">Invité</span>${u.status === "active" ? "" : " "}` : ""}${u.is_guest && u.status === "active" ? "" : `<span class="badge ${u.status}">${STATUS_LABEL[u.status]}</span>`}${u.role !== "user" ? ` <span class="badge role">${ROLE_LABEL[u.role]}</span>` : ""}</b>
        <small>${u.is_guest ? `Compte temporaire · arrivé le ${date(u.created_at)} · vu ${date(u.last_seen_at)}` : `${h(u.email || "—")} · inscrit le ${date(u.created_at)} · ${providers(u.providers)}`}</small></span>${icons.right}</button>`).join("") || `<p class="set-row muted">Aucun résultat.</p>`}</div>
      <div class="pill-row center">${list.offset > 0 ? `<button class="btn ghost" data-page="-1">Précédent</button>` : ""}${list.offset + 20 < total ? `<button class="btn ghost" data-page="1">Suivant</button>` : ""}</div>`;
  }

  function bindUsers() {
    $("#user-filters")?.addEventListener("submit", (e) => {
      e.preventDefault();
      const f = new FormData(e.target);
      Object.assign(list, { search: String(f.get("q") || "").trim(), role: f.get("role"), status: f.get("status"), provider: f.get("provider"), offset: 0 });
      replay = true;
      route();
    });
    $$(".user-kind [data-guest]").forEach((b) => (b.onclick = () => { Object.assign(list, { guest: b.dataset.guest, offset: 0 }); route(); }));
    $$("[data-page]").forEach((b) => (b.onclick = () => { list.offset = Math.max(0, list.offset + 20 * +b.dataset.page); replay = true; route(); }));
    $$("[data-user]").forEach((r) => (r.onclick = guard(() => userSheet(r.dataset.user))));
  }

  /** Demande un motif (obligatoire) avant toute action sensible. */
  function reasonSheet({ title, text = "", confirm = "Confirmer", danger = false, extra = "", onOpen }) {
    return new Promise((resolve) => {
      let done = false;
      const wrap = openSheet(`<h2 class="sheet-title">${h(title)}</h2>${text ? `<p class="muted">${h(text)}</p>` : ""}
        <form class="ask">${extra}<textarea class="field area" name="reason" rows="3" maxlength="1000" placeholder="Motif (obligatoire, visible dans le journal)" aria-label="Motif" required></textarea>
        <div class="pill-row"><button type="button" class="btn ghost" data-cancel>Annuler</button><button class="btn ${danger ? "danger" : ""}" type="submit">${h(confirm)}</button></div></form>`,
        { cls: "admin-sheet", onClose: () => { if (!done) { done = true; resolve(null); } } });
      onOpen?.(wrap);
      $("[data-cancel]", wrap).onclick = () => wrap.close();
      $("form", wrap).onsubmit = (e) => {
        e.preventDefault();
        const f = new FormData(e.target);
        const reason = String(f.get("reason") || "").trim();
        if (reason.length < 3) { toast("Un motif est obligatoire."); return; }
        done = true;
        resolve({ reason, form: f });
        wrap.close();
      };
    });
  }

  const DURATIONS = [["3600", "1 heure"], ["86400", "24 heures"], ["604800", "7 jours"], ["2592000", "30 jours"], ["custom", "Durée personnalisée…"]];

  async function act(path, body, ok = "C'est fait") {
    await svc(path, { method: "POST", body });
    toast(ok);
  }

  /** Demande le motif puis agit ; `false` si l'on renonce (la fiche reste alors ouverte). */
  async function asked(options, run) {
    const a = await reasonSheet(options);
    if (!a) return false;
    await run(a);
  }

  async function sanction(target, kind, report) {
    const labels = { warning: "Avertir", suspension: "Suspendre", ban: "Bannir définitivement", quarantine: "Mettre en quarantaine" };
    // Un modérateur ne suspend pas plus de 7 jours (la base le refuse).
    const durations = DURATIONS.filter(([v]) => isAdmin() || v === "custom" || +v <= 604800);
    const extra = kind === "suspension" ? `<select class="field" name="duration" aria-label="Durée">${durations.map(([v, l]) => `<option value="${v}">${l}</option>`).join("")}</select><input class="field" name="hours" type="number" min="1" max="${isAdmin() ? 8760 : 168}" placeholder="Heures (durée personnalisée)" hidden>` : "";
    // « Durée personnalisée » : le champ des heures n'apparaît qu'à ce choix.
    const onOpen = (wrap) => {
      const select = $("select[name=duration]", wrap);
      if (select) select.onchange = () => { const hours = $("input[name=hours]", wrap); hours.hidden = select.value !== "custom"; if (!hours.hidden) hours.focus(); };
    };
    const answer = await reasonSheet({ title: labels[kind], text: { warning: "Le message sera affiché dans l'app de la personne.", suspension: "La personne est déconnectée immédiatement.", ban: "Définitif : son e-mail et ses identifiants OAuth sont retenus pour empêcher de recréer un compte.", quarantine: "Invisible des autres en attendant ta décision." }[kind], confirm: labels[kind], danger: kind === "ban", extra, onOpen });
    if (!answer) return false;
    let seconds;
    if (kind === "suspension") {
      const d = String(answer.form.get("duration"));
      seconds = d === "custom" ? Math.round(Number(answer.form.get("hours")) * 3600) : Number(d);
      if (!seconds || seconds < 60) { toast("Durée invalide."); return false; }
    }
    await act("/admin/sanction", { target, kind, reason: answer.reason, duration_seconds: seconds, report_id: report || null }, "Sanction appliquée");
    return true;
  }

  async function userSheet(id) {
    const d = await social.rpc("admin_user_detail", { p_user: id });
    const p = d.profile;
    const live = ["banned", "suspended", "quarantined"].includes(p.status);
    const target = p.role === "user" || (isAdmin() && p.role !== "admin");
    const items = [
      { label: "Avertir", run: () => sanction(id, "warning") },
      { label: "Suspendre…", run: () => sanction(id, "suspension") },
      isAdmin() && { label: "Bannir définitivement", danger: true, run: () => sanction(id, "ban") },
      { label: "Mettre en quarantaine", run: () => sanction(id, "quarantine") },
      live && (isAdmin() || p.status !== "banned") && { label: "Lever la sanction en cours", run: () => asked({ title: "Lever la sanction", confirm: "Lever" }, (a) => act("/admin/lift", { target: id, reason: a.reason })) },
      { label: "Forcer le changement de pseudo", run: () => reset(id, ["username"], true, "Le pseudo est remplacé ; la personne doit en choisir un nouveau.") },
      { label: "Forcer le changement de photo", run: () => reset(id, ["avatar"], true, "La photo est retirée ; la personne doit en choisir une autre.") },
      { label: "Réinitialiser pseudo, photo et bio", run: () => reset(id, ["username", "avatar", "bio"], false, "Remplace le pseudo, efface la photo et la bio.") },
      { label: "Déconnecter de tous les appareils", run: () => asked({ title: "Déconnecter de tous les appareils", confirm: "Déconnecter" }, (a) => act("/admin/revoke-sessions", { target: id, reason: a.reason })) },
      isAdmin() && p.role !== "admin" && { label: "Changer le rôle…", run: () => roleSheet(id, p.role) },
      isAdmin() && p.role !== "admin" && { label: "Supprimer le compte et ses données", danger: true, run: () => asked({ title: "Supprimer le compte", text: "Irréversible : profil, amitiés, bibliothèque, playlists et historique sont effacés.", confirm: "Supprimer", danger: true }, (a) => act("/admin/delete-user", { target: id, reason: a.reason }, "Compte supprimé")) },
    ].filter(Boolean);
    const wrap = openSheet(`<div class="user-head">${avatar(p.avatar_url, p.username, "profile-avatar small")}<div class="user-who"><h2 class="sheet-title">${h(p.username)}</h2><small class="muted">${d.is_guest ? "Compte temporaire, sans adresse e-mail" : h(d.email || "—")}</small></div></div>
      <dl class="facts"><div><dt>Statut</dt><dd><span class="badge ${p.status}">${STATUS_LABEL[p.status]}</span>${p.status_reason ? ` — ${h(p.status_reason)}` : ""}${p.status_until ? ` jusqu'au ${date(p.status_until)}` : ""}</dd></div>
        <div><dt>Rôle</dt><dd>${ROLE_LABEL[p.role]}</dd></div><div><dt>Connexion</dt><dd>${providers(d.providers)}</dd></div>
        <div><dt>Inscrit</dt><dd>${date(p.created_at)} · vu ${date(p.last_seen_at)}</dd></div>
        <div><dt>Activité</dt><dd>${d.friends} ami(s) · ${d.reports_received} signalement(s) reçu(s) · ${d.reports_made} fait(s)</dd></div></dl>
      <h3 class="set-head">Historique des sanctions</h3>
      <div class="set-group">${d.sanctions.length ? d.sanctions.map((s) => `<div class="set-row"><span class="set-text"><b>${KIND_LABEL[s.kind]}${s.revoked_at ? " (levée)" : ""}</b><small>${date(s.created_at)} — ${h(s.reason)}${s.created_by ? "" : " (automatique)"}</small></span></div>`).join("") : `<p class="set-row muted">Aucune.</p>`}</div>
      <h3 class="set-head">Actions</h3><div class="menu">${target ? items.map((it, i) => `<button class="menu-item ${it.danger ? "danger" : ""}" data-act="${i}"><span class="mi-text"><span class="mi-label">${h(it.label)}</span></span></button>`).join("") : `<p class="muted">Tu ne peux pas agir sur ce compte (rôle égal ou supérieur).</p>`}</div>`, { cls: "admin-sheet set-body" });
    $$("[data-act]", wrap).forEach((b) => (b.onclick = guard(async () => { const done = await items[+b.dataset.act].run(); if (done !== false) { wrap.close(); setTimeout(refresh, 200); } })));
  }

  function reset(id, fields, force, text) {
    return asked({ title: "Modifier le profil", text, confirm: "Appliquer" }, (a) => act("/admin/reset-profile", { target: id, fields, force, reason: a.reason }));
  }

  function roleSheet(id, current) {
    return asked({ title: "Changer le rôle", text: "Community manager : idées, avis, signalements et annonces à proposer. Modérateur : comptes et sanctions en plus. Admin : tout.", confirm: "Appliquer", extra: `<select class="field" name="role" aria-label="Rôle">${["user", "community", "moderator", "admin"].map((r) => `<option value="${r}" ${r === current ? "selected" : ""}>${ROLE_LABEL[r]}</option>`).join("")}</select>` },
      (a) => act("/admin/role", { target: id, role: a.form.get("role"), reason: a.reason }, "Rôle modifié"));
  }

  // ── Signalements ─────────────────────────────────────────────────────────

  const REPORT_FILTER = { status: "todo" };
  const REASON_LABEL = { spam: "Spam", harassment: "Harcèlement", inappropriate: "Contenu inapproprié", impersonation: "Usurpation", other: "Autre" };
  const TYPE_LABEL = { profile: "Profil", playlist: "Playlist", username: "Pseudo", avatar: "Photo", session: "Session", message: "Message", idea: "Idée", idea_comment: "Commentaire d'idée", review: "Avis" };
  const COMMUNITY = ["idea", "idea_comment", "review"];

  async function reports() {
    if (isCommunity()) return communityReports();
    let q = social.table("reports").select("*, reporter:profiles!reports_reporter_id_fkey(username), target:profiles!reports_target_user_id_fkey(id,username,avatar_url,status), notes:report_notes(id)").order("created_at", { ascending: false }).limit(50);
    if (REPORT_FILTER.status === "todo") q = q.in("status", ["open", "in_progress"]);
    else if (REPORT_FILTER.status) q = q.eq("status", REPORT_FILTER.status);
    const { data, error } = await q;
    if (error) throw new Error(error.message);
    if (REPORT_FILTER.status === "todo") pending.reports = data.length;
    setTimeout(() => bindReports(data));
    return `<div class="segmented small admin-seg">${[["todo", "À traiter"], ["in_progress", "En cours"], ["resolved", "Résolus"], ["dismissed", "Rejetés"], ["", "Tous"]].map(([v, l]) => `<button data-rfilter="${v}" class="${REPORT_FILTER.status === v ? "on" : ""}">${l}</button>`).join("")}</div>
      <div class="set-group">${data.map((r) => `<button type="button" class="set-row user-row" data-report="${r.id}"><span class="set-text"><b>${TYPE_LABEL[r.target_type]} · ${REASON_LABEL[r.reason]} <span class="badge ${r.status}">${REPORT_STATUS[r.status]}</span></b>
        <small>${r.target ? `contre @${h(r.target.username)}` : COMMUNITY.includes(r.target_type) ? "contenu anonyme" : "cible supprimée"} · par ${r.reporter ? `@${h(r.reporter.username)}` : "—"} · ${date(r.created_at)}${r.assigned_to ? " · assigné" : ""}${r.escalated_at ? " · transmis par le community manager" : ""}</small></span>${icons.right}</button>`).join("") || `<p class="set-row muted">Aucun signalement.</p>`}</div>`;
  }

  /** Community manager : la base ne dit ni qui a signalé, ni qui a écrit un contenu anonyme. */
  async function communityReports() {
    const data = await social.rpc("community_reports", { p_status: REPORT_FILTER.status });
    if (REPORT_FILTER.status === "todo") pending.reports = data.length;
    setTimeout(() => bindReports(data));
    return `<div class="segmented small admin-seg">${[["todo", "À traiter"], ["resolved", "Résolus"], ["dismissed", "Rejetés"], ["", "Tous"]].map(([v, l]) => `<button data-rfilter="${v}" class="${REPORT_FILTER.status === v ? "on" : ""}">${l}</button>`).join("")}</div>
      <div class="set-group">${data.map((r) => `<button type="button" class="set-row user-row" data-report="${r.id}"><span class="set-text"><b>${TYPE_LABEL[r.target_type]} · ${REASON_LABEL[r.reason]} <span class="badge ${r.status}">${REPORT_STATUS[r.status]}</span></b>
        <small>${r.target ? `contre @${h(r.target.username)}` : COMMUNITY.includes(r.target_type) ? "contenu anonyme" : "cible supprimée"} · ${date(r.created_at)}${r.escalated_at ? " · transmis à un modérateur" : ""}</small></span>${icons.right}</button>`).join("") || `<p class="set-row muted">Aucun signalement.</p>`}</div>`;
  }

  function bindReports(data) {
    $$("[data-rfilter]").forEach((b) => (b.onclick = () => { REPORT_FILTER.status = b.dataset.rfilter; route(); }));
    $$("[data-report]").forEach((r) => (r.onclick = guard(async () => reportSheet(data.find((x) => x.id === r.dataset.report)))));
  }

  const PROOF_LABEL = { username: "Pseudo", display_name: "Nom affiché", name: "Nom", bio: "Bio", text: "Message", rating: "Note", by: "Auteur", session: "Session", title: "Titre", description: "Description", avatar_url: "Photo" };

  /** La copie conservée au moment du signalement, en clair. Seules les vraies adresses https deviennent des images. */
  function proof(snapshot) {
    const rows = Object.entries(snapshot || {}).filter(([, v]) => v !== null && v !== "");
    if (!rows.length) return "";
    const value = (k, v) => (k === "avatar_url" && /^https:\/\//.test(String(v)) ? `<img class="proof-img" src="${h(String(v))}" alt="Photo signalée" referrerpolicy="no-referrer">` : h(typeof v === "object" ? JSON.stringify(v) : String(v)));
    return `<h3 class="set-head">Contenu signalé</h3><dl class="facts proof">${rows.map(([k, v]) => `<div><dt>${h(PROOF_LABEL[k] || k)}</dt><dd>${value(k, v)}</dd></div>`).join("")}</dl>`;
  }

  async function reportSheet(r) {
    const cm = isCommunity();
    const { data: notes } = cm ? { data: r.notes } : await social.table("report_notes").select("note, created_at").eq("report_id", r.id).order("created_at");
    // Idée, commentaire ou avis : l'auteur d'un contenu anonyme n'est connu que par cette fonction réservée à l'équipe.
    const piece = COMMUNITY.includes(r.target_type) ? await social.rpc("staff_content", { p_kind: r.target_type, p_id: r.target_ref }) : null;
    const t = r.target || (piece?.anonymous ? { id: piece.author_id, username: null } : null);
    const todo = r.status === "open" || r.status === "in_progress";
    // Un message signalé porte « code:numéro » ; une session, son code.
    const [code, messageId] = String(r.target_ref || "").split(":");
    const items = cm ? [
      r.status === "open" && { label: "Prendre en charge", run: () => update(r.id, "in_progress", account.id) },
      todo && r.can_warn && { label: "Avertir", run: () => asked({ title: "Avertir", text: "Le message sera affiché dans l'app de la personne. Le signalement est clos.", confirm: "Avertir" }, (a) => act("/admin/report/warn", { report: r.id, reason: a.reason }, "Avertissement envoyé")) },
      t && r.target_type === "playlist" && r.target_ref && { label: "Masquer la playlist", run: () => contentAction("hide", t.id, r.target_ref) },
      ...(piece ? SonaCommunityAdmin.actions(piece) : []),
      todo && !r.escalated_at && { label: "Transmettre à un modérateur", run: () => asked({ title: "Transmettre à un modérateur", text: "Pour suspendre, bannir, clore sans suite, ou si tu as un doute.", confirm: "Transmettre" }, (a) => act("/admin/report/escalate", { report: r.id, reason: a.reason }, "Transmis")) },
    ].filter(Boolean) : [
      todo && r.assigned_to !== account.id && { label: "Prendre en charge", run: () => update(r.id, "in_progress", account.id) },
      t && r.target_type !== "playlist" && { label: "Avertir", run: () => sanction(t.id, "warning", r.id) },
      t && r.target_type !== "playlist" && { label: "Suspendre…", run: () => sanction(t.id, "suspension", r.id) },
      t && r.target_type !== "playlist" && isAdmin() && { label: "Bannir", danger: true, run: () => sanction(t.id, "ban", r.id) },
      t && r.target_type === "playlist" && r.target_ref && { label: "Masquer la playlist", run: () => contentAction("hide", t.id, r.target_ref) },
      t && r.target_type === "playlist" && r.target_ref && { label: "Supprimer la playlist", danger: true, run: () => contentAction("delete", t.id, r.target_ref) },
      t && ["username", "avatar"].includes(r.target_type) && { label: r.target_type === "username" ? "Forcer un nouveau pseudo" : "Forcer une nouvelle photo", run: () => reset(t.id, [r.target_type === "username" ? "username" : "avatar"], true, "") },
      r.target_type === "message" && messageId && { label: "Supprimer le message", danger: true, run: () => sessionAction(code, "delete_message", null, messageId) },
      ["session", "message"].includes(r.target_type) && code && { label: "Fermer la session", danger: true, run: () => sessionAction(code, "close") },
      todo && { label: "Résoudre sans sanction", run: () => update(r.id, "resolved") },
      todo && { label: "Rejeter", run: () => update(r.id, "dismissed") },
      !todo && { label: "Rouvrir", run: () => update(r.id, "open") },
      t?.username && { label: "Voir le compte", run: () => userSheet(t.id) },
      ...(piece ? SonaCommunityAdmin.actions(piece) : []),
    ].filter(Boolean);
    const wrap = openSheet(`<h2 class="sheet-title">${TYPE_LABEL[r.target_type]} · ${REASON_LABEL[r.reason]}</h2>
      <p><span class="badge ${r.status}">${REPORT_STATUS[r.status]}</span></p>
      <dl class="facts"><div><dt>Cible</dt><dd>${t ? (t.username ? `@${h(t.username)} (${STATUS_LABEL[t.status]})` : "Auteur anonyme") : "supprimée"}${piece ? (piece.hidden ? " · contenu masqué" : "") : r.target_ref ? ` · réf. ${h(r.target_ref)}` : ""}</dd></div>
        ${cm ? "" : `<div><dt>Signalé par</dt><dd>${r.reporter ? `@${h(r.reporter.username)}` : "—"}</dd></div>`}${r.escalated_at ? `<div><dt>Transmis</dt><dd>${date(r.escalated_at)}</dd></div>` : ""}<div><dt>Date</dt><dd>${date(r.created_at)}</dd></div>
        ${r.details ? `<div><dt>Précisions</dt><dd>${h(r.details)}</dd></div>` : ""}${r.resolution ? `<div><dt>Résolution</dt><dd>${h(r.resolution.replace(/^sanction:(\w+)$/, (_, k) => KIND_LABEL[k] || k))}</dd></div>` : ""}</dl>${proof(r.snapshot)}
      <h3 class="set-head">Notes internes</h3><div class="set-group">${(notes || []).map((n) => `<div class="set-row"><span class="set-text"><b>${h(n.note)}</b><small>${date(n.created_at)}</small></span></div>`).join("") || `<p class="set-row muted">Aucune note.</p>`}</div>
      <form class="ask" data-note><input class="field" name="n" placeholder="Ajouter une note interne" maxlength="2000"><button class="btn small">Ajouter</button></form>
      <h3 class="set-head">Actions</h3><p class="muted set-note">La personne qui a signalé est prévenue à la clôture.</p><div class="menu">${items.map((it, i) => `<button class="menu-item ${it.danger ? "danger" : ""}" data-ra="${i}"><span class="mi-text"><span class="mi-label">${h(it.label)}</span></span></button>`).join("")}</div>`, { cls: "admin-sheet set-body" });
    $("[data-note]", wrap).onsubmit = guard(async (e) => {
      e.preventDefault();
      const n = String(new FormData(e.target).get("n") || "").trim();
      if (!n) return;
      await act("/admin/report", { report: r.id, status: r.status, note: n }, "Note ajoutée");
      wrap.close();
      if (cm) r.notes.push({ note: n, created_at: new Date().toISOString() });
      reportSheet(r);
    });
    $$("[data-ra]", wrap).forEach((b) => (b.onclick = guard(async () => { const done = await items[+b.dataset.ra].run(); if (done !== false) { wrap.close(); setTimeout(refresh, 200); } })));
  }

  async function update(report, status, assign) {
    let resolution;
    if (["resolved", "dismissed"].includes(status)) { const a = await reasonSheet({ title: status === "resolved" ? "Résoudre" : "Rejeter", text: "Une phrase pour le journal.", confirm: "Valider" }); if (!a) return false; resolution = a.reason; }
    await act("/admin/report", { report, status, assign_to: assign || null, resolution }, "Signalement mis à jour");
  }

  // ── Contestations ────────────────────────────────────────────────────────

  async function appeals() {
    const { data, error } = await social.table("appeals").select("*, user:profiles!appeals_user_id_fkey(username), sanction:sanctions!appeals_sanction_id_fkey(kind, reason, created_at)").eq("status", "open").order("created_at");
    if (error) throw new Error(error.message);
    pending.appeals = data.length;
    setTimeout(() => $$("[data-appeal]").forEach((b) => (b.onclick = guard(async () => {
      const a = data.find((x) => x.id === b.dataset.appeal);
      const accept = b.dataset.accept === "1";
      const ans = await reasonSheet({ title: accept ? "Accepter la contestation" : "Refuser la contestation", text: accept ? "La sanction est levée." : "", confirm: accept ? "Accepter" : "Refuser" });
      if (ans) { await act("/admin/appeal", { appeal: a.id, accept, response: ans.reason }); await leave(b.closest(".set-row")); refresh(); }
    }))));
    return `<div class="set-group">${data.map((a) => `<div class="set-row appeal"><span class="set-text"><b>@${h(a.user?.username || "?")} — ${KIND_LABEL[a.sanction?.kind] || ""}</b>
        <small>Sanction : ${h(a.sanction?.reason || "")}</small><small class="quote">« ${h(a.message)} »</small></span>
        <span class="pill-row tight"><button class="btn small" data-appeal="${a.id}" data-accept="1">Accepter</button><button class="btn small ghost" data-appeal="${a.id}" data-accept="0">Refuser</button></span></div>`).join("") || `<p class="set-row muted">Aucune contestation en attente.</p>`}</div>`;
  }

  // ── Contenu et sessions ──────────────────────────────────────────────────

  async function contentAction(action, owner, ref) {
    const a = await reasonSheet({ title: action === "hide" ? "Masquer la playlist" : "Supprimer la playlist", confirm: action === "hide" ? "Masquer" : "Supprimer", danger: action === "delete" });
    if (!a) return false;
    await act("/admin/content", { action, kind: "playlist", owner, ref: String(ref), reason: a.reason });
  }

  function sessionAction(code, action, user, messageId) {
    if (action === "kick" && !user) { toast("Indique l'identifiant à expulser."); return false; }
    if (action === "delete_message" && !messageId) { toast("Indique le numéro du message."); return false; }
    const title = { close: "Fermer la session", kick: "Expulser de la session", delete_message: "Supprimer le message" }[action];
    return asked({ title, confirm: "Valider", danger: true }, (a) => act("/admin/session", { code, action, user: user || null, message_id: messageId ? String(messageId) : null, reason: a.reason }));
  }

  async function content() {
    setTimeout(() => {
      $("#content-form")?.addEventListener("submit", guard(async (e) => {
        e.preventDefault();
        const f = new FormData(e.target);
        await contentAction(String(f.get("action")), String(f.get("owner")).trim(), String(f.get("ref")).trim());
      }));
      $("#session-form")?.addEventListener("submit", guard(async (e) => {
        e.preventDefault();
        const f = new FormData(e.target);
        await sessionAction(String(f.get("code")).trim().toUpperCase(), String(f.get("action")), String(f.get("user") || "").trim() || null, String(f.get("message") || "").trim());
      }));
    });
    return `<section class="section"><div class="section-head"><h2>Playlist publique</h2></div>
        <form class="admin-filters" id="content-form"><input class="field" name="owner" placeholder="Identifiant du propriétaire" required><input class="field" name="ref" placeholder="Numéro de la playlist" required>
        <select class="field small" name="action"><option value="hide">Masquer</option><option value="delete">Supprimer</option></select><button class="btn">Appliquer</button></form>
        <p class="muted">Un profil se masque en le mettant en quarantaine depuis la fiche de l'utilisateur.</p></section>
      <section class="section"><div class="section-head"><h2>Session d'écoute</h2></div>
        <form class="admin-filters" id="session-form"><input class="field" name="code" placeholder="Code de la session" required maxlength="16">
        <input class="field" name="user" placeholder="Identifiant à expulser"><input class="field small" name="message" inputmode="numeric" placeholder="N° du message"><select class="field small" name="action"><option value="close">Fermer</option><option value="kick">Expulser</option><option value="delete_message">Supprimer un message</option></select><button class="btn">Appliquer</button></form></section>`;
  }

  // ── Annonces à l'ouverture de l'app ──────────────────────────────────────

  const NEWS_FORMS = [["simple", "Simple"], ["changelog", "Changelog"], ["sonadump", "Sonadump 26"]];
  const CHANGELOG_HINT = "Une rubrique par ligne, puis ses nouveautés avec une puce :\nClips\n• Mode carte\n• Plus de bandes noires";
  const NEWS_DUMP = { title: "Il est là", body: "Tes titres, tes artistes, tes minutes : ton année en musique est prête." };
  const NEWS_LINKS = [["", "Rien (juste le message)"], ["#/stats", "Les stats"], ["#/exclusives", "Les exclus"], ["#/friends", "Les amis"], ["#/library", "La bibliothèque"], ["#/settings", "Les réglages"]];

  async function news() {
    const sent = await api("/announcements");
    // La toute première annonce proposée est celle du Sonadump.
    const first = !sent.length;
    const start = first ? "sonadump" : "simple";
    setTimeout(() => {
      bindNews(sent);
      const form = $("#news-form");
      glide($(".segmented", form || undefined), null);
      if (!form || !newsDraft) return;
      $('[data-style="simple"]', form)?.click();
      form.elements.title.value = newsDraft.title;
      form.elements.body.value = newsDraft.body;
      newsDraft = null;
    });
    return `<form class="news-form" id="news-form">
        <div class="segmented small" role="group" aria-label="Forme de l'annonce">${NEWS_FORMS.map(([v, l]) => `<button type="button" data-style="${v}" class="${v === start ? "on" : ""}" aria-pressed="${v === start}">${l}</button>`).join("")}</div>
        <label>Titre<input class="field" name="title" maxlength="80" required value="${first ? h(NEWS_DUMP.title) : ""}"></label>
        <label>Message<textarea class="field area" name="body" maxlength="1500" rows="3">${first ? h(NEWS_DUMP.body) : ""}</textarea></label>
        <label data-link ${first ? "hidden" : ""}>Le bouton « Voir » ouvre<select class="field" name="link">${NEWS_LINKS.map(([v, l]) => `<option value="${v}">${h(l)}</option>`).join("")}</select></label>
        <div class="pill-row"><button type="button" class="btn ghost" data-preview>Aperçu</button><button class="btn" type="submit">Envoyer à tout le monde</button></div>
      </form>
      <p class="muted">Chaque personne la voit une fois par appareil, à l'ouverture de Sona. Seule la plus récente s'affiche.</p>
      <h3 class="set-head">En ligne</h3>
      <div class="set-group">${sent.map((n, i) => `<div class="set-row"><span class="set-text"><b>${h(n.title)}</b><small>${(NEWS_FORMS.find(([v]) => v === n.style) || NEWS_FORMS[0])[1]} · ${date(n.created_at)}${i ? " · remplacée par une plus récente" : ""}</small></span><button class="btn small ghost" data-withdraw="${n.id}">Retirer</button></div>`).join("") || `<p class="set-row muted">Aucune annonce.</p>`}</div>`;
  }

  /** Sans le droit de publier : proposer une annonce au propriétaire, et suivre ses propositions. */
  async function proposals() {
    const [members, items] = await Promise.all([social.rpc("team_members"), social.rpc("team_list")]);
    const admins = members.filter((m) => m.role === "admin" && m.id !== account.id);
    const mine = items.filter((t) => t.kind === "announcement" && t.from_id === account.id);
    setTimeout(() => $("[data-propose]")?.addEventListener("click", () => composeSheet(admins, "announcement")));
    return `<div class="section-head team-head"><h2>Tes propositions</h2>${admins.length ? `<button type="button" class="btn" data-propose>${icons.plus} Proposer</button>` : ""}</div>
      <p class="muted">Tu proposes, un admin relit et publie.</p>
      <div class="set-group">${mine.map((t) => `<div class="set-row"><span class="set-text"><b>${h(t.title)} <span class="badge">${t.done_at ? "Traitée" : "En attente"}</span></b><small>à @${h(t.to_name)} · ${shortDate(t.created_at)}</small>${t.body ? `<small class="quote">${h(t.body)}</small>` : ""}</span></div>`).join("") || `<p class="set-row muted">Aucune proposition pour le moment.</p>`}</div>`;
  }

  function bindNews() {
    const form = $("#news-form");
    if (!form) return;
    let style = $("[data-style].on", form).dataset.style;
    const draft = () => ({ title: form.elements.title.value.trim(), body: form.elements.body.value.trim(), style, link: style === "simple" ? form.elements.link.value : "" });
    $$("[data-style]", form).forEach((b) => (b.onclick = () => {
      style = b.dataset.style;
      choose(b.parentElement, b);
      $("[data-link]", form).hidden = style !== "simple";
      form.elements.body.rows = style === "changelog" ? 12 : 3;
      form.elements.body.placeholder = style === "changelog" ? CHANGELOG_HINT : "";
      // Le texte proposé suit la forme, sans écraser ce qui a été écrit.
      for (const key of ["title", "body"]) {
        const field = form.elements[key];
        if (style === "sonadump" && !field.value) field.value = NEWS_DUMP[key];
        else if (style !== "sonadump" && field.value === NEWS_DUMP[key]) field.value = "";
      }
    }));
    $("[data-preview]", form).onclick = () => {
      if (!draft().title) return form.reportValidity();
      SonaNews.show(draft());
    };
    form.onsubmit = guard(async (e) => {
      e.preventDefault();
      if (!draft().title) return toast("Un titre est obligatoire.");
      if (!(await confirmSheet("Envoyer cette annonce à tout le monde ?", "Envoyer"))) return;
      await busy($("[type=submit]", form), "Envoi…", () => api("/announcements", { method: "POST", body: JSON.stringify(draft()) }));
      toast("Annonce envoyée");
      route();
    });
    $$("[data-withdraw]").forEach((b) => (b.onclick = guard(async () => {
      if (!(await confirmSheet("Retirer cette annonce ?", "Retirer"))) return;
      await api(`/announcements/${b.dataset.withdraw}`, { method: "DELETE" });
      await leave(b.closest(".set-row"));
      refresh();
    })));
  }

  // ── Règles : mots interdits, identifiants bannis ─────────────────────────

  async function rules() {
    if (!isAdmin()) return `<p class="muted">Réservé aux administrateurs.</p>`;
    setTimeout(() => {
      $("#term-form")?.addEventListener("submit", guard(async (e) => { e.preventDefault(); const f = new FormData(e.target); await act("/admin/forbidden-term", { term: String(f.get("term")), kind: String(f.get("kind")) }, "Ajouté"); e.target.reset(); }));
      $("#ban-form")?.addEventListener("submit", guard(async (e) => {
        e.preventDefault();
        const f = new FormData(e.target);
        const a = await reasonSheet({ title: "Bloquer cet identifiant", confirm: "Bloquer", danger: true });
        if (!a) return;
        const hours = Number(f.get("hours"));
        await act("/admin/ban-identifier", { kind: String(f.get("kind")), value: String(f.get("value")).trim(), reason: a.reason, duration_seconds: hours > 0 ? Math.round(hours * 3600) : null }, "Bloqué");
        e.target.reset();
      }));
    });
    return `<section class="section"><div class="section-head"><h2>Pseudos et mots interdits</h2></div>
        <form class="admin-filters" id="term-form"><input class="field" name="term" placeholder="Mot ou pseudo" required minlength="3" maxlength="40"><select class="field small" name="kind"><option value="offensive">Mot offensant (contenu dans un pseudo)</option><option value="reserved">Pseudo réservé (exact)</option></select><button class="btn">Ajouter</button></form>
        <p class="muted">Comparé sans accents, majuscules ni séparateurs, « leet speak » défait. Évite les termes courts qui se cachent dans des prénoms.</p></section>
      <section class="section"><div class="section-head"><h2>Empêcher une inscription</h2></div>
        <form class="admin-filters" id="ban-form"><select class="field small" name="kind"><option value="email">Adresse e-mail</option><option value="email_domain">Domaine d'e-mail</option><option value="ip">Adresse ou plage IP (ex. 192.0.2.0/24)</option></select>
        <input class="field" name="value" placeholder="Valeur" required maxlength="200"><input class="field small" name="hours" type="number" min="0" placeholder="Heures (IP)" aria-label="Durée en heures pour une IP, vide : illimité"><button class="btn">Bloquer</button></form>
        <p class="muted">Un bannissement ajoute automatiquement l'e-mail et les identifiants OAuth du compte (hachés). Les domaines d'e-mails jetables courants sont déjà bloqués.</p></section>
      <section class="section"><div class="section-head"><h2>Durées de conservation</h2></div><div class="set-group">
        <div class="set-row"><span class="set-text"><b>Journal d'audit</b><small>12 mois, puis supprimé automatiquement</small></span></div>
        <div class="set-row"><span class="set-text"><b>Signalements clos · contestations traitées</b><small>6 mois · 12 mois</small></span></div>
        <div class="set-row"><span class="set-text"><b>Événements d'inscription (IP)</b><small>30 jours</small></span></div></div></section>`;
  }

  // ── Journal d'audit ──────────────────────────────────────────────────────

  async function audit() {
    const { data, error } = await social.table("audit_log").select("*").order("at", { ascending: false }).limit(100);
    if (error) throw new Error(error.message);
    const ids = [...new Set(data.flatMap((a) => [a.actor_id, a.target_user_id]).filter(Boolean))];
    const found = ids.length ? (await social.table("profiles").select("id,username").in("id", ids)).data || [] : [];
    const names = new Map(found.map((p) => [p.id, p.username]));
    const who = (id) => (names.has(id) ? `@${h(names.get(id))}` : h(id.slice(0, 8)));
    return `<p class="muted">Non modifiable, non supprimable. Conservation : 12 mois.</p><div class="set-group">${data.map((a) => `<div class="set-row audit"><span class="set-text"><b>${h(AUDIT_LABEL[a.action] || a.action)}</b><small>${date(a.at)} · par ${a.actor_id ? who(a.actor_id) : "le système"}${a.actor_role ? ` (${h(ROLE_LABEL[a.actor_role] || a.actor_role)})` : ""}${a.target_user_id ? ` · sur ${who(a.target_user_id)}` : ""}</small>${a.reason ? `<small class="quote">${h(a.reason)}</small>` : ""}</span></div>`).join("") || `<p class="set-row muted">Vide.</p>`}</div>`;
  }

  return { view, sanction, userSheet, reasonSheet };
})();
