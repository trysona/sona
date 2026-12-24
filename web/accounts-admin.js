/* Sona : panneau d'administration et de modération (#/admin), utilisable au téléphone.

   Ce panneau ne protège rien par lui-même : chaque lecture passe par des fonctions
   SQL qui exigent un compte de l'équipe, chaque action par le service sona-accounts
   (rôle relu en base) qui la fait revérifier par la base. Cacher un bouton aux
   modérateurs n'est qu'une commodité. */

"use strict";

const SonaAdmin = (() => {
  const { social, svc } = window.Sona;
  const h = (s) => esc(s);
  const guard = (fn) => async (...a) => { try { return await fn(...a); } catch (e) { toast(e.message); } };
  const date = (iso) => (iso ? new Date(iso).toLocaleString("fr-FR", { dateStyle: "short", timeStyle: "short" }) : "—");
  const TABS = [["dashboard", "Tableau de bord"], ["team", "Équipe"], ["users", "Utilisateurs"], ["reports", "Signalements"], ["appeals", "Contestations"], ["content", "Contenu"], ["community", "Idées et avis"], ["news", "Annonces"], ["rules", "Règles"], ["audit", "Journal"]];
  const STATUS_LABEL = { active: "Actif", quarantined: "Quarantaine", suspended: "Suspendu", banned: "Banni" };
  const ROLE_LABEL = { user: "Utilisateur", moderator: "Modérateur", admin: "Admin" };
  const KIND_LABEL = { warning: "Avertissement", suspension: "Suspension", ban: "Bannissement", quarantine: "Quarantaine" };
  const PROVIDER_LABEL = { email: "E-mail", google: "Google", discord: "Discord", github: "GitHub" };
  const providers = (l) => (l || []).map((p) => h(PROVIDER_LABEL[p] || p)).join(", ") || "—";
  const ALERT_LABEL = { new_report: "Nouveau signalement", new_appeal: "Nouvelle contestation", auto_quarantine: "Quarantaine automatique", signup_spike: "Pic d'inscriptions", signup_burst: "Inscriptions en rafale" };
  const REPORT_STATUS = { open: "Ouvert", in_progress: "En cours", resolved: "Résolu", dismissed: "Rejeté" };
  const AUDIT_LABEL = {
    "sanction.warning": "Avertissement", "sanction.suspension": "Suspension", "sanction.ban": "Bannissement", "sanction.quarantine": "Quarantaine",
    "sanction.auto_quarantine": "Quarantaine automatique", "sanction.lift": "Sanction levée", "profile.reset": "Profil réinitialisé", "role.set": "Rôle modifié",
    "account.delete": "Compte supprimé", "account.delete_self": "Compte supprimé par la personne", "identifier.ban": "Identifiant bloqué", "forbidden_term.add": "Mot interdit ajouté",
    "report.open": "Signalement rouvert ou annoté", "report.in_progress": "Signalement pris en charge", "report.resolved": "Signalement résolu", "report.dismissed": "Signalement rejeté",
    "appeal.accept": "Contestation acceptée", "appeal.reject": "Contestation refusée", "sessions.revoke": "Appareils déconnectés",
    "content.hide": "Playlist masquée", "content.delete": "Playlist supprimée", "idea.status": "Statut d'une idée", "community.hide": "Idée ou avis masqué", "community.restore": "Idée ou avis rétabli", "community.delete": "Idée ou avis supprimé", "session.close": "Session fermée", "session.kick": "Expulsion d'une session", "session.delete_message": "Message supprimé",
  };
  const isAdmin = () => !!account?.is_admin;
  const allowed = (tab) => (tab === "audit" ? isAdmin() : tab === "news" ? isOwner() : true);
  const list = { search: "", role: "", status: "", provider: "", offset: 0 };

  async function view(tab = "dashboard") {
    if (!account?.is_staff) return cpage(empty(icons.lock, "Accès réservé", "Cette page est réservée à l'équipe de Sona."));
    if (!TABS.some(([t]) => t === tab) || !allowed(tab)) tab = "dashboard";
    $("#content").innerHTML = skeleton("Administration");
    const tabs = `<nav class="admin-tabs" aria-label="Sections de l'administration">${TABS.filter(([t]) => allowed(t)).map(([t, l]) => `<a href="#/admin/${t}" class="${t === tab ? "on" : ""}" ${t === tab ? 'aria-current="page"' : ""}>${l}</a>`).join("")}</nav>`;
    const body = await ({ dashboard, team, users, reports, appeals, content, community: () => SonaCommunityAdmin.view(), news, rules, audit }[tab])();
    return cpage(`<h1 class="page-title">Administration</h1>${tabs}<div class="admin set-body">${body}</div>`);
  }

  // ── Tableau de bord ──────────────────────────────────────────────────────

  async function dashboard() {
    const [d, alerts] = await Promise.all([social.rpc("admin_dashboard"), social.table("admin_alerts").select("*").order("created_at", { ascending: false }).limit(8).then((r) => r.data || [])]);
    const days = d.signups_per_day || [];
    const tile = (n, label, href = "", warn = false, status = "") => `<a class="tile stat ${warn && n ? "warn" : ""}" ${href ? `href="${href}"` : ""} ${status ? `data-stat="${status}"` : ""}><b>${n}</b><span>${h(label)}</span></a>`;
    setTimeout(() => $$("[data-stat]").forEach((a) => a.addEventListener("click", () => Object.assign(list, { search: "", role: "", provider: "", status: a.dataset.stat, offset: 0 }))));
    const about = (p = {}) => [REASON_LABEL[p.reason], TYPE_LABEL[p.target_type], p.reports && `${p.reports} signalements`, p.ip, p.signups_last_hour && `${p.signups_last_hour} en une heure`].filter(Boolean).join(" · ");
    const alertHref = { new_report: "#/admin/reports", auto_quarantine: "#/admin/reports", new_appeal: "#/admin/appeals" };
    return `<div class="stat-grid">
        ${tile(d.total_users, "Comptes")}${tile(d.active_24h, "Actifs (24 h)")}${tile(d.active_7d, "Actifs (7 j)")}
        ${tile(d.open_reports, "Signalements en attente", "#/admin/reports", true)}${tile(d.open_appeals, "Contestations", "#/admin/appeals", true)}
        ${tile(d.banned, "Bannis", "#/admin/users", false, "banned")}${tile(d.suspended, "Suspendus", "#/admin/users", false, "suspended")}${tile(d.quarantined, "En quarantaine", "#/admin/users", true, "quarantined")}</div>
      <section class="section"><div class="section-head"><h2>Nouveaux inscrits (14 jours)</h2></div>
        ${barChart(days.map((x) => x.count), days.map((x) => x.day.slice(8)), { highlight: days.length - 1 })}</section>
      <section class="section"><div class="section-head"><h2>Dernières alertes</h2></div><div class="set-group">
        ${alerts.length ? alerts.map((a) => `<a class="set-row" ${alertHref[a.kind] ? `href="${alertHref[a.kind]}"` : ""}><span class="set-text"><b>${h(ALERT_LABEL[a.kind] || a.kind)}</b><small>${h([about(a.payload), date(a.created_at)].filter(Boolean).join(" · "))}</small></span>${alertHref[a.kind] ? icons.right : ""}</a>`).join("") : `<p class="set-row muted">Aucune alerte.</p>`}</div></section>`;
  }

  // ── Équipe : tâches, notes, fichiers et annonces proposées ───────────────

  const TEAM_KIND = { task: "Tâche", note: "Note", file: "Fichier", announcement: "Annonce proposée" };
  let newsDraft = null;

  async function team() {
    const [members, items] = await Promise.all([social.rpc("team_members"), social.rpc("team_list")]);
    const others = members.filter((m) => m.id !== account.id);
    setTimeout(() => bindTeam(items));
    const card = (t) => `<div class="set-row"><span class="set-text"><b>${h(t.title)}${t.done_at ? ' <span class="badge resolved">Fait</span>' : ""}</b>
      <small>${TEAM_KIND[t.kind]} · de @${h(t.from_name)} à @${h(t.to_name)} · ${date(t.created_at)}${t.due_on ? ` · pour le ${new Date(t.due_on).toLocaleDateString("fr-FR")}` : ""}</small>
      ${t.body ? `<small class="quote">${h(t.body)}</small>` : ""}${t.url ? `<small><a href="${h(t.url)}" target="_blank" rel="noopener noreferrer">Ouvrir le lien</a></small>` : ""}</span>
      <span class="pill-row tight">${t.kind === "announcement" && isOwner() && !t.done_at ? `<button class="btn small" data-prepare="${t.id}">Préparer</button>` : ""}
      <button class="btn small ghost" data-done="${t.id}">${t.done_at ? "Rouvrir" : "Fait"}</button><button class="btn small ghost" data-remove="${t.id}">Supprimer</button></span></div>`;
    const form = others.length
      ? `<form class="news-form" id="team-form">
        <label>Pour<select class="field" name="to">${others.map((m) => `<option value="${m.id}">@${h(m.username)} (${ROLE_LABEL[m.role]})</option>`).join("")}</select></label>
        <label>Type<select class="field" name="kind">${Object.entries(TEAM_KIND).map(([v, l]) => `<option value="${v}">${l}</option>`).join("")}</select></label>
        <label>Titre<input class="field" name="title" maxlength="80" required></label>
        <label>Détails<textarea class="field area" name="body" maxlength="1500" rows="4"></textarea></label>
        <label>Lien (Drive, image, maquette…)<input class="field" name="url" type="url" pattern="https://.*" maxlength="500" placeholder="https://"></label>
        <label>Échéance<input class="field" name="due" type="date"></label>
        <div class="pill-row"><button class="btn" type="submit">Envoyer</button></div></form>`
      : `<p class="muted">Personne d'autre dans l'équipe. Donne le rôle Modérateur à ton community manager depuis « Utilisateurs ».</p>`;
    return `${form}<h3 class="set-head">En cours et terminés</h3><div class="set-group">${items.map(card).join("") || `<p class="set-row muted">Rien pour le moment.</p>`}</div>`;
  }

  function bindTeam(items) {
    $("#team-form")?.addEventListener("submit", guard(async (e) => {
      e.preventDefault();
      const f = new FormData(e.target);
      await social.rpc("team_add", { p_to: f.get("to"), p_kind: f.get("kind"), p_title: String(f.get("title")).trim(), p_body: String(f.get("body")).trim(), p_url: String(f.get("url")).trim() || null, p_due: f.get("due") || null });
      toast("Envoyé");
      route();
    }));
    const find = (id) => items.find((t) => t.id === id);
    $$("[data-done]").forEach((b) => (b.onclick = guard(async () => { await social.rpc("team_done", { p_id: b.dataset.done, p_done: !find(b.dataset.done).done_at }); route(); })));
    $$("[data-remove]").forEach((b) => (b.onclick = guard(async () => {
      if (!(await confirmSheet("Supprimer cet élément ?", "Supprimer"))) return;
      await social.rpc("team_delete", { p_id: b.dataset.remove });
      route();
    })));
    $$("[data-prepare]").forEach((b) => (b.onclick = () => { newsDraft = find(b.dataset.prepare); location.hash = "#/admin/news"; }));
  }

  // ── Utilisateurs ─────────────────────────────────────────────────────────

  async function users() {
    const rows = await social.rpc("admin_list_users", { p_search: list.search || null, p_role: list.role || null, p_status: list.status || null, p_provider: list.provider || null, p_limit: 20, p_offset: list.offset });
    const total = rows[0]?.total ?? 0;
    setTimeout(() => bindUsers(total));
    const opt = (cur, items) => items.map(([v, l]) => `<option value="${v}" ${cur === v ? "selected" : ""}>${h(l)}</option>`).join("");
    return `<form class="admin-filters" id="user-filters"><input class="field" name="q" value="${h(list.search)}" placeholder="Pseudo, e-mail ou ID" aria-label="Rechercher un utilisateur" enterkeyhint="search">
        <select class="field small" name="role" aria-label="Rôle">${opt(list.role, [["", "Tous les rôles"], ["user", "Utilisateurs"], ["moderator", "Modérateurs"], ["admin", "Admins"]])}</select>
        <select class="field small" name="status" aria-label="Statut">${opt(list.status, [["", "Tous les statuts"], ["active", "Actifs"], ["quarantined", "Quarantaine"], ["suspended", "Suspendus"], ["banned", "Bannis"]])}</select>
        <select class="field small" name="provider" aria-label="Méthode de connexion">${opt(list.provider, [["", "Toutes méthodes"], ["email", "E-mail"], ["google", "Google"], ["discord", "Discord"], ["github", "GitHub"]])}</select>
        <button class="btn">Chercher</button></form>
      <p class="muted">${total} compte${total > 1 ? "s" : ""}</p>
      <div class="set-group">${rows.map((u) => `<a class="set-row user-row" data-user="${u.id}">${avatar(u.avatar_url, u.username)}<span class="set-text"><b>${h(u.username)} <span class="badge ${u.status}">${STATUS_LABEL[u.status]}</span>${u.role !== "user" ? ` <span class="badge role">${ROLE_LABEL[u.role]}</span>` : ""}</b>
        <small>${h(u.email || "—")} · inscrit le ${date(u.created_at)} · ${providers(u.providers)}</small></span>${icons.right}</a>`).join("") || `<p class="set-row muted">Aucun résultat.</p>`}</div>
      <div class="pill-row center">${list.offset > 0 ? `<button class="btn ghost" data-page="-1">Précédent</button>` : ""}${list.offset + 20 < total ? `<button class="btn ghost" data-page="1">Suivant</button>` : ""}</div>`;
  }

  function bindUsers() {
    $("#user-filters")?.addEventListener("submit", (e) => {
      e.preventDefault();
      const f = new FormData(e.target);
      Object.assign(list, { search: String(f.get("q") || "").trim(), role: f.get("role"), status: f.get("status"), provider: f.get("provider"), offset: 0 });
      route();
    });
    $$("[data-page]").forEach((b) => (b.onclick = () => { list.offset = Math.max(0, list.offset + 20 * +b.dataset.page); route(); }));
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
    const wrap = openSheet(`<div class="user-head">${avatar(p.avatar_url, p.username, "profile-avatar small")}<div class="user-who"><h2 class="sheet-title">${h(p.username)}</h2><small class="muted">${h(d.email || "—")}</small></div></div>
      <dl class="facts"><div><dt>Statut</dt><dd><span class="badge ${p.status}">${STATUS_LABEL[p.status]}</span>${p.status_reason ? ` — ${h(p.status_reason)}` : ""}${p.status_until ? ` jusqu'au ${date(p.status_until)}` : ""}</dd></div>
        <div><dt>Rôle</dt><dd>${ROLE_LABEL[p.role]}</dd></div><div><dt>Connexion</dt><dd>${providers(d.providers)}</dd></div>
        <div><dt>Inscrit</dt><dd>${date(p.created_at)} · vu ${date(p.last_seen_at)}</dd></div>
        <div><dt>Activité</dt><dd>${d.friends} ami(s) · ${d.reports_received} signalement(s) reçu(s) · ${d.reports_made} fait(s)</dd></div></dl>
      <h3 class="set-head">Historique des sanctions</h3>
      <div class="set-group">${d.sanctions.length ? d.sanctions.map((s) => `<div class="set-row"><span class="set-text"><b>${KIND_LABEL[s.kind]}${s.revoked_at ? " (levée)" : ""}</b><small>${date(s.created_at)} — ${h(s.reason)}${s.created_by ? "" : " (automatique)"}</small></span></div>`).join("") : `<p class="set-row muted">Aucune.</p>`}</div>
      <h3 class="set-head">Actions</h3><div class="menu">${target ? items.map((it, i) => `<button class="menu-item ${it.danger ? "danger" : ""}" data-act="${i}"><span class="mi-text"><span class="mi-label">${h(it.label)}</span></span></button>`).join("") : `<p class="muted">Tu ne peux pas agir sur ce compte (rôle égal ou supérieur).</p>`}</div>`, { cls: "admin-sheet set-body" });
    $$("[data-act]", wrap).forEach((b) => (b.onclick = guard(async () => { const done = await items[+b.dataset.act].run(); if (done !== false) { wrap.close(); setTimeout(route, 200); } })));
  }

  function reset(id, fields, force, text) {
    return asked({ title: "Modifier le profil", text, confirm: "Appliquer" }, (a) => act("/admin/reset-profile", { target: id, fields, force, reason: a.reason }));
  }

  function roleSheet(id, current) {
    return asked({ title: "Changer le rôle", confirm: "Appliquer", extra: `<select class="field" name="role" aria-label="Rôle">${["user", "moderator", "admin"].map((r) => `<option value="${r}" ${r === current ? "selected" : ""}>${ROLE_LABEL[r]}</option>`).join("")}</select>` },
      (a) => act("/admin/role", { target: id, role: a.form.get("role"), reason: a.reason }, "Rôle modifié"));
  }

  // ── Signalements ─────────────────────────────────────────────────────────

  const REPORT_FILTER = { status: "todo" };
  const REASON_LABEL = { spam: "Spam", harassment: "Harcèlement", inappropriate: "Contenu inapproprié", impersonation: "Usurpation", other: "Autre" };
  const TYPE_LABEL = { profile: "Profil", playlist: "Playlist", username: "Pseudo", avatar: "Photo", session: "Session", message: "Message", idea: "Idée", idea_comment: "Commentaire d'idée", review: "Avis" };
  const COMMUNITY = ["idea", "idea_comment", "review"];

  async function reports() {
    let q = social.table("reports").select("*, reporter:profiles!reports_reporter_id_fkey(username), target:profiles!reports_target_user_id_fkey(id,username,avatar_url,status), notes:report_notes(id)").order("created_at", { ascending: false }).limit(50);
    if (REPORT_FILTER.status === "todo") q = q.in("status", ["open", "in_progress"]);
    else if (REPORT_FILTER.status) q = q.eq("status", REPORT_FILTER.status);
    const { data, error } = await q;
    if (error) throw new Error(error.message);
    setTimeout(() => bindReports(data));
    return `<div class="segmented small admin-seg">${[["todo", "À traiter"], ["in_progress", "En cours"], ["resolved", "Résolus"], ["dismissed", "Rejetés"], ["", "Tous"]].map(([v, l]) => `<button data-rfilter="${v}" class="${REPORT_FILTER.status === v ? "on" : ""}">${l}</button>`).join("")}</div>
      <div class="set-group">${data.map((r) => `<a class="set-row user-row" data-report="${r.id}"><span class="set-text"><b>${TYPE_LABEL[r.target_type]} · ${REASON_LABEL[r.reason]} <span class="badge ${r.status}">${REPORT_STATUS[r.status]}</span></b>
        <small>${r.target ? `contre @${h(r.target.username)}` : COMMUNITY.includes(r.target_type) ? "contenu anonyme" : "cible supprimée"} · par ${r.reporter ? `@${h(r.reporter.username)}` : "—"} · ${date(r.created_at)}${r.assigned_to ? " · assigné" : ""}</small></span>${icons.right}</a>`).join("") || `<p class="set-row muted">Aucun signalement.</p>`}</div>`;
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
    const { data: notes } = await social.table("report_notes").select("note, created_at").eq("report_id", r.id).order("created_at");
    // Idée, commentaire ou avis : l'auteur d'un contenu anonyme n'est connu que par cette fonction réservée à l'équipe.
    const piece = COMMUNITY.includes(r.target_type) ? await social.rpc("staff_content", { p_kind: r.target_type, p_id: r.target_ref }) : null;
    const t = r.target || (piece?.anonymous ? { id: piece.author_id, username: null } : null);
    const todo = r.status === "open" || r.status === "in_progress";
    // Un message signalé porte « code:numéro » ; une session, son code.
    const [code, messageId] = String(r.target_ref || "").split(":");
    const items = [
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
        <div><dt>Signalé par</dt><dd>${r.reporter ? `@${h(r.reporter.username)}` : "—"}</dd></div><div><dt>Date</dt><dd>${date(r.created_at)}</dd></div>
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
      reportSheet(r);
    });
    $$("[data-ra]", wrap).forEach((b) => (b.onclick = guard(async () => { const done = await items[+b.dataset.ra].run(); if (done !== false) { wrap.close(); setTimeout(route, 200); } })));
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
    setTimeout(() => $$("[data-appeal]").forEach((b) => (b.onclick = guard(async () => {
      const a = data.find((x) => x.id === b.dataset.appeal);
      const accept = b.dataset.accept === "1";
      const ans = await reasonSheet({ title: accept ? "Accepter la contestation" : "Refuser la contestation", text: accept ? "La sanction est levée." : "", confirm: accept ? "Accepter" : "Refuser" });
      if (ans) { await act("/admin/appeal", { appeal: a.id, accept, response: ans.reason }); route(); }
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
    setTimeout(() => {
      bindNews(sent);
      const form = $("#news-form");
      if (!form || !newsDraft) return;
      $('[data-style="simple"]', form)?.click();
      form.elements.title.value = newsDraft.title;
      form.elements.body.value = newsDraft.body;
      newsDraft = null;
    });
    return `<form class="news-form" id="news-form">
        <div class="segmented small" role="group" aria-label="Forme de l'annonce">${NEWS_FORMS.map(([v, l]) => `<button type="button" data-style="${v}" class="${(v === "sonadump") === first ? "on" : ""}" aria-pressed="${(v === "sonadump") === first}">${l}</button>`).join("")}</div>
        <label>Titre<input class="field" name="title" maxlength="80" required value="${first ? h(NEWS_DUMP.title) : ""}"></label>
        <label>Message<textarea class="field area" name="body" maxlength="1500" rows="3">${first ? h(NEWS_DUMP.body) : ""}</textarea></label>
        <label data-link ${first ? "hidden" : ""}>Le bouton « Voir » ouvre<select class="field" name="link">${NEWS_LINKS.map(([v, l]) => `<option value="${v}">${h(l)}</option>`).join("")}</select></label>
        <div class="pill-row"><button type="button" class="btn ghost" data-preview>Aperçu</button><button class="btn" type="submit">Envoyer à tout le monde</button></div>
      </form>
      <p class="muted">Chaque personne la voit une fois par appareil, à l'ouverture de Sona. Seule la plus récente s'affiche.</p>
      <h3 class="set-head">En ligne</h3>
      <div class="set-group">${sent.map((n, i) => `<div class="set-row"><span class="set-text"><b>${h(n.title)}</b><small>${(NEWS_FORMS.find(([v]) => v === n.style) || NEWS_FORMS[0])[1]} · ${date(n.created_at)}${i ? " · remplacée par une plus récente" : ""}</small></span><button class="btn small ghost" data-withdraw="${n.id}">Retirer</button></div>`).join("") || `<p class="set-row muted">Aucune annonce.</p>`}</div>`;
  }

  function bindNews() {
    const form = $("#news-form");
    if (!form) return;
    let style = $("[data-style].on", form).dataset.style;
    const draft = () => ({ title: form.elements.title.value.trim(), body: form.elements.body.value.trim(), style, link: style === "simple" ? form.elements.link.value : "" });
    $$("[data-style]", form).forEach((b) => (b.onclick = () => {
      style = b.dataset.style;
      $$("[data-style]", form).forEach((x) => { x.classList.toggle("on", x === b); x.setAttribute("aria-pressed", x === b); });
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
      await api("/announcements", { method: "POST", body: JSON.stringify(draft()) });
      toast("Annonce envoyée");
      route();
    });
    $$("[data-withdraw]").forEach((b) => (b.onclick = guard(async () => {
      if (!(await confirmSheet("Retirer cette annonce ?", "Retirer"))) return;
      await api(`/announcements/${b.dataset.withdraw}`, { method: "DELETE" });
      route();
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
