/* SonaBox (la boîte à idées) et Sonavis (notes et avis des titres).

   Tout passe par des fonctions SQL de Supabase (migration 20261209000100) qui revérifient qui appelle :
   ce fichier n'est que l'affichage. Il utilise les fonctions d'app.js (openSheet, esc, go…) au moment de l'appel. */

"use strict";

// ── Étoiles (la marque Sona découpée dans une étoile : #sona-star) ─────────

const SonaStars = (() => {
  /** Un mot par demi-étoile, de 0 à 5. */
  const WORDS = ["À fuir", "Pas pour moi", "Pas pour moi", "Bof", "Bof", "Correct", "Correct", "Très bon", "Très bon", "Excellent", "Chef-d'œuvre"];
  const tone = (v) => Math.min(5, Math.max(1, Math.ceil(v)));
  const num = (v) => Number(v).toLocaleString("fr-FR", { maximumFractionDigits: 1 });
  const fill = (v, i) => Math.round(Math.max(0, Math.min(1, v - i)) * 100);
  const svg = (cls = "") => `<svg${cls ? ` class="${cls}"` : ""} viewBox="0 0 100 100" aria-hidden="true"><use href="#sona-star"/></svg>`;
  const five = (v) => [0, 1, 2, 3, 4].map((i) => `<i class="st" style="--i:${i};--f:${fill(v, i)}%">${svg()}${svg("on")}</i>`).join("");

  /** Étoiles à lire. */
  const show = (v, cls = "") => `<span class="stars tone-${tone(v)} ${cls}" role="img" aria-label="${num(v)} sur 5">${five(v)}</span>`;

  /** Choix d'une note : un vrai curseur (clavier, lecteur d'écran) sous des étoiles qu'on touche. `null` : pas encore notée. */
  const picker = (value) => `<div class="rate">
      <div class="rate-stars">
        <input type="range" min="0" max="5" step="0.5" value="${value ?? 0}" aria-label="Ta note sur 5, par demi-étoile">
        <span class="stars big" aria-hidden="true">${five(value ?? 0)}</span>
        <span class="burst" aria-hidden="true">${Array.from({ length: 10 }, (_, i) => `<b style="--a:${i * 36}deg">${svg()}</b>`).join("")}</span>
      </div>
      <div class="rate-line"><span class="rate-word" aria-hidden="true"></span><button type="button" class="rate-zero">0 étoile</button></div>
    </div>`;

  function bind(root, initial, onChange) {
    const input = $("input", root), box = $(".rate-stars > .stars", root), word = $(".rate-word", root);
    let value = initial;
    const paint = (v) => {
      box.className = `stars big tone-${tone(v ?? 0)}`;
      $$(".st", box).forEach((s, i) => s.style.setProperty("--f", `${fill(v ?? 0, i)}%`));
      root.dataset.tone = v == null ? "" : tone(v);
      word.innerHTML = v == null ? "Touche une étoile pour noter" : `<b>${num(v)}</b> ${esc(WORDS[v * 2])}`;
      input.setAttribute("aria-valuetext", v == null ? "Pas encore de note" : `${num(v)} sur 5, ${WORDS[v * 2]}`);
    };
    // La réaction dépend de la note : secousse en bas de l'échelle, gerbe d'étoiles à 5.
    const react = (v) => {
      root.classList.remove("fx-1", "fx-2", "fx-3", "fx-4", "fx-5");
      if (calmMotion()) return;
      void root.offsetWidth; // relance l'animation
      root.classList.add(`fx-${v === 5 ? 5 : Math.min(4, tone(v))}`);
    };
    const choose = (v) => {
      const changed = v !== value;
      value = v;
      input.value = v;
      paint(v);
      if (!changed) return;
      react(v);
      haptic();
      onChange(v);
    };
    const at = (x) => $$(".st", box).reduce((v, s, i) => {
      const r = s.getBoundingClientRect();
      return x > r.left ? i + (x > r.left + r.width / 2 ? 1 : 0.5) : v;
    }, 0);
    let dragging = false;
    box.addEventListener("pointerdown", (e) => { dragging = true; box.setPointerCapture?.(e.pointerId); paint(at(e.clientX)); });
    box.addEventListener("pointermove", (e) => { if (dragging || e.pointerType === "mouse") paint(at(e.clientX)); });
    box.addEventListener("pointerup", (e) => { if (dragging) { dragging = false; choose(at(e.clientX)); } });
    box.addEventListener("pointercancel", () => { dragging = false; paint(value); });
    box.addEventListener("pointerleave", () => { if (!dragging) paint(value); });
    input.addEventListener("input", () => choose(Number(input.value)));
    // Le curseur est déjà à 0 : sans ceci, « 0 » ne se choisirait pas au clavier.
    input.addEventListener("keydown", (e) => { if (value == null && ["Home", "ArrowLeft", "ArrowDown"].includes(e.key)) { e.preventDefault(); choose(0); } });
    $(".rate-zero", root).onclick = () => choose(0);
    paint(value);
  }

  return { show, picker, bind, tone, num, svg };
})();

// ── Sonavis : notes et avis d'un titre ────────────────────────────────────

const SonaVis = (() => {
  const { social, auth } = window.Sona;
  const { show, picker, bind, tone, num, svg } = SonaStars;

  /** Les fichiers envoyés et les CD ne sont qu'à soi : pas d'avis public dessus. */
  const can = (t) => !!(t && t.source && t.source_id && !["upload", "cd"].includes(t.source));

  const cache = new Map(); // titre → { at, data }
  const chipInner = (d) => `${svg()}${d?.count ? `<b>${num(d.average)}</b><span>${d.count} avis</span>` : "<span>Noter ce titre</span>"}`;
  const chipTone = (d) => (d?.count ? `tone-${tone(d.average)}` : "");

  function remember(key, data) {
    cache.set(key, { at: Date.now(), data });
    $$(`[data-sv="${CSS.escape(key)}"]`).forEach((b) => { b.className = `sv-chip ${chipTone(data)}`; b.innerHTML = chipInner(data); });
  }

  /** Pastille du lecteur « En lecture » : la moyenne du titre, ou l'invitation à noter. */
  function chip(t) {
    if (!can(t)) return "";
    const key = trackKey(t);
    const hit = cache.get(key);
    if (state.npOpen && (!hit || Date.now() - hit.at > 300000)) {
      cache.set(key, { at: Date.now(), data: hit?.data });
      social.rpc("reviews_for", { p_track: key, p_limit: 1 }).then((d) => d && remember(key, d)).catch(() => {});
    }
    return `<button type="button" class="sv-chip ${chipTone(hit?.data)}" data-np="reviews" data-sv="${esc(key)}">${chipInner(hit?.data)}</button>`;
  }

  const nameOf = (a) => a?.display_name || (a?.username ? `@${a.username}` : "Quelqu'un");

  function summaryHtml(d) {
    if (!d.count) return `<div class="sv-summary empty-score">${show(0, "big")}<p>Pas encore de note. À toi de commencer.</p></div>`;
    return `<div class="sv-summary">
      <div class="sv-score tone-${tone(d.average)}"><b>${num(d.average)}</b>${show(d.average)}<span>${d.count} avis</span></div>
      <ul class="sv-histo">${[5, 4, 3, 2, 1].map((n) => `<li aria-label="${n} étoile${n > 1 ? "s" : ""} : ${d.histogram[n]} avis">
        <span aria-hidden="true">${n}</span><span class="sv-bar tone-${n}" aria-hidden="true"><i style="width:${Math.round((100 * d.histogram[n]) / d.count)}%"></i></span><span aria-hidden="true">${d.histogram[n]}</span></li>`).join("")}</ul></div>`;
  }

  function itemHtml(r) {
    return `<li class="sv-item">
      <div class="sv-who">${avatar(r.author?.avatar_url, r.author?.username)}<span><b>${esc(nameOf(r.author))}</b><small>${since(r.updated_at)}</small></span>
        ${account.is_team ? `<button type="button" class="link-btn" data-mod="${esc(r.id)}">Modérer</button>` : ""}
        ${auth.isGuest() ? "" : `<button type="button" class="link-btn" data-flag="${esc(r.id)}">Signaler</button>`}</div>
      ${show(r.rating, "small")}
      ${r.body ? `<p>${esc(r.body)}</p>` : ""}</li>`;
  }

  function open(t) {
    const key = trackKey(t);
    const wrap = openSheet(`<div class="sv">
      <div class="sv-head"><img src="${esc(big(t.cover_url, 200))}" alt=""><div>
        <p class="sv-brand">${svg()} Sonavis</p><h2 class="sheet-title">${esc(t.title)}</h2><p class="muted">${esc(t.artist)}</p></div></div>
      <div data-summary><p class="muted">Chargement…</p></div><div data-mine></div><div data-others></div></div>`, { cls: "tall sv-sheet" });
    const part = (name) => $(`[data-${name}]`, wrap);
    let sort = "recent", items = [];

    async function load({ more = false, form = false } = {}) {
      const d = await social.rpc("reviews_for", { p_track: key, p_sort: sort, p_limit: 20, p_offset: more ? items.length : 0 });
      items = more ? items.concat(d.items) : d.items;
      remember(key, d);
      part("summary").innerHTML = summaryHtml(d);
      if (form) drawForm(d.mine);
      drawList(d.others);
    }

    function drawForm(mine) {
      const box = part("mine");
      if (auth.isGuest()) {
        box.innerHTML = `<p class="sv-note">Tu écoutes sans compte : tu peux lire les avis. <a href="#/settings/account">Crée un compte</a> pour noter.</p>`;
        return;
      }
      let rating = mine ? Number(mine.rating) : null;
      box.innerHTML = `<form class="sv-form"><h3 class="set-head">${mine ? "Ton avis" : "Ta note"}</h3>
        ${mine?.hidden ? `<p class="sv-note">Ton avis a été masqué par la modération : les autres ne le voient plus.</p>` : ""}
        ${picker(rating)}
        <textarea class="field area" name="body" rows="3" maxlength="1000" aria-label="Ton commentaire (facultatif)" ${mine ? "" : "disabled"}
          placeholder="${mine ? "Un commentaire, si tu veux" : "Choisis d'abord les étoiles"}">${esc(mine?.body || "")}</textarea>
        <p class="muted small-note">Le commentaire est facultatif. Ton avis est public, signé de ton pseudo.</p>
        <div class="pill-row">${mine ? `<button type="button" class="btn ghost danger" data-delete>Supprimer</button>` : ""}<button class="btn" type="submit" ${mine ? "" : "disabled"}>${mine ? "Mettre à jour" : "Publier"}</button></div></form>`;
      const form = $("form", box), text = form.elements.body, submit = $("button[type=submit]", form);
      bind($(".rate", form), rating, (v) => {
        rating = v;
        text.disabled = submit.disabled = false;
        text.placeholder = "Un commentaire, si tu veux";
      });
      form.onsubmit = async (e) => {
        e.preventDefault();
        if (rating == null) return;
        submit.disabled = true;
        try {
          await social.rpc("review_save", { p_track: key, p_title: t.title || "", p_artist: t.artist || "", p_cover: t.cover_url || null, p_rating: rating, p_body: text.value.trim() || null });
          toast(mine ? "Avis mis à jour" : "Avis publié");
          await load({ form: true });
        } catch (err) { toast(err.message); submit.disabled = false; }
      };
      $("[data-delete]", form)?.addEventListener("click", async () => {
        if (!(await confirmSheet("Supprimer ton avis ?", "Supprimer"))) return;
        try { await social.rpc("review_delete", { p_track: key }); toast("Avis supprimé"); await load({ form: true }); }
        catch (err) { toast(err.message); }
      });
    }

    function drawList(total) {
      const box = part("others");
      box.innerHTML = total ? `<div class="sv-list-head"><h3 class="set-head">Les avis</h3>
          <select class="field small" aria-label="Trier les avis">${[["recent", "Récents"], ["best", "Mieux notés"], ["worst", "Moins bien notés"]].map(([v, l]) => `<option value="${v}" ${v === sort ? "selected" : ""}>${l}</option>`).join("")}</select></div>
        <ul class="sv-list">${items.map(itemHtml).join("")}</ul>
        ${items.length < total ? `<button type="button" class="btn ghost" data-more>Voir plus</button>` : ""}` : "";
      if (!total) return;
      $("select", box).onchange = (e) => { sort = e.target.value; load().catch((err) => toast(err.message)); };
      $("[data-more]", box)?.addEventListener("click", () => load({ more: true }).catch((err) => toast(err.message)));
      $$("[data-flag]", box).forEach((b) => (b.onclick = () => SonaSettings.reportSheet({
        title: "Signaler cet avis",
        send: (reason, details) => social.rpc("content_report", { p_kind: "review", p_id: b.dataset.flag, p_reason: reason, p_details: details || null }),
      })));
      $$("[data-mod]", box).forEach((b) => (b.onclick = () => actionSheet("Modérer cet avis",
        SonaCommunityAdmin.actions({ kind: "review", id: b.dataset.mod }).map((a) => ({ ...a, run: async () => { if ((await a.run()) !== false) await load(); } })))));
    }

    load({ form: true }).catch((e) => { part("summary").innerHTML = `<p class="sv-note">${esc(e.message)}</p>`; });
  }

  return { can, chip, open };
})();

// ── SonaBox : la boîte à idées ────────────────────────────────────────────

const SonaBox = (() => {
  const { social, auth } = window.Sona;
  const CATEGORIES = [["app", "Application"], ["playback", "Écoute"], ["social", "Amis et sessions"], ["catalog", "Musique et catalogue"], ["design", "Design"], ["other", "Autre"]];
  const STATUSES = { new: "Nouvelle", review: "À l'étude", planned: "Prévue", done: "Faite", refused: "Refusée" };
  const SORTS = [["top", "Populaires"], ["new", "Récentes"], ["discussed", "Discutées"]];
  const filter = { sort: "top", category: "", status: "", mine: false, search: "" };
  const category = (id) => CATEGORIES.find(([v]) => v === id)?.[1] || "";
  const statusLabel = (s) => STATUSES[s] || "Mise à jour";
  const who = (x) => (x.anonymous ? (x.mine ? "Anonyme (toi)" : "Anonyme") : x.author?.display_name || `@${x.author?.username || "?"}`);
  const plural2 = (n) => `${n} commentaire${n > 1 ? "s" : ""}`;
  const options = (list, current) => list.map(([v, l]) => `<option value="${v}" ${v === current ? "selected" : ""}>${esc(l)}</option>`).join("");

  const list = (offset = 0, limit = 20) => social.rpc("ideas_list", {
    p_sort: filter.sort, p_category: filter.category || null, p_status: filter.status || null,
    p_search: filter.search || null, p_mine: filter.mine, p_limit: limit, p_offset: offset,
  });

  const voteButton = (i) => `<button type="button" class="sbx-vote ${i.voted ? "on" : ""}" data-vote="${esc(i.id)}" aria-pressed="${!!i.voted}" aria-label="Voter pour « ${esc(i.title)} », ${i.votes} vote${i.votes > 1 ? "s" : ""}">
    <svg class="icon line" viewBox="0 0 24 24" aria-hidden="true"><path d="M6 14l6-6 6 6"/></svg><b>${i.votes}</b></button>`;

  const badge = (i) => `<span class="sbx-status s-${esc(i.status)}">${statusLabel(i.status)}</span>`;

  const card = (i) => `<li class="sbx-card">${voteButton(i)}
    <a class="sbx-main" href="#/idea/${esc(i.id)}">
      <span class="sbx-top">${i.status === "new" ? "" : badge(i)}<span>${esc(category(i.category))}</span>${i.hidden ? `<span class="sbx-status s-refused">Masquée</span>` : ""}</span>
      <b>${esc(i.title)}</b>${i.body ? `<span class="sbx-text">${esc(i.body)}</span>` : ""}
      <small>${esc(who(i))} · ${since(i.created_at)} · ${plural2(i.comments)}${i.official ? " · l'équipe a répondu" : ""}</small></a></li>`;

  /** Un vote en plus ou en moins, sur tous les boutons d'une page. */
  function bindVotes(root) {
    root.addEventListener("click", async (e) => {
      const b = e.target.closest("[data-vote]");
      if (!b) return;
      if (auth.isGuest()) return toast("Crée un compte pour voter.");
      const on = b.getAttribute("aria-pressed") !== "true";
      b.disabled = true;
      try {
        const n = await social.rpc("idea_vote", { p_id: b.dataset.vote, p_on: on });
        b.classList.toggle("on", on);
        b.setAttribute("aria-pressed", String(on));
        $("b", b).textContent = n;
        b.setAttribute("aria-label", b.getAttribute("aria-label").replace(/\d+ votes?$/, `${n} vote${n > 1 ? "s" : ""}`));
        haptic();
      } catch (err) { toast(err.message); }
      b.disabled = false;
    });
  }

  /** « Signé » ou « anonyme », redemandé à chaque envoi. */
  const identity = (anonymous) => `<fieldset class="sbx-who"><legend>Publier</legend>
      <label><input type="radio" name="who" value="signed" ${anonymous ? "" : "checked"}><span><b>Signé</b><small>@${esc(account.username)} est affiché</small></span></label>
      <label><input type="radio" name="who" value="anon" ${anonymous ? "checked" : ""}><span><b>Anonyme</b><small>Ton nom n'est jamais montré aux autres</small></span></label></fieldset>
    <p class="muted small-note">En anonyme, Sona garde quand même qui a écrit : l'équipe peut agir sur le compte en cas d'abus.</p>`;

  function form(idea = null) {
    if (auth.isGuest()) return toast("Crée un compte pour proposer une idée.");
    const current = idea?.category || "app";
    const wrap = openSheet(`<h2 class="sheet-title">${idea ? "Modifier ton idée" : "Proposer une idée"}</h2>
      <form class="ask sbx-form">
        <label>Ton idée en une phrase<input class="field" name="title" minlength="4" maxlength="80" required autocomplete="off" value="${esc(idea?.title || "")}"></label>
        <fieldset class="sbx-cats"><legend>Catégorie</legend>${CATEGORIES.map(([v, l]) => `<label><input type="radio" name="category" value="${v}" ${v === current ? "checked" : ""}><span>${l}</span></label>`).join("")}</fieldset>
        <label>Détail (facultatif)<textarea class="field area" name="body" rows="5" maxlength="2000">${esc(idea?.body || "")}</textarea></label>
        ${identity(!!idea?.anonymous)}
        <div class="pill-row"><button type="button" class="btn ghost" data-cancel>Annuler</button><button class="btn" type="submit">${idea ? "Enregistrer" : "Envoyer"}</button></div></form>`, { cls: "tall sbx-sheet" });
    $("[data-cancel]", wrap).onclick = () => wrap.close();
    $("form", wrap).onsubmit = async (e) => {
      e.preventDefault();
      const f = new FormData(e.target), submit = $("button[type=submit]", e.target);
      submit.disabled = true;
      try {
        const id = await social.rpc("idea_save", { p_id: idea?.id || null, p_title: f.get("title"), p_body: f.get("body"), p_category: f.get("category"), p_anonymous: f.get("who") === "anon" });
        wrap.close();
        toast(idea ? "Idée mise à jour" : "Merci, ton idée est dans la SonaBox");
        if (idea) route(); else go(`#/idea/${id}`);
      } catch (err) { toast(err.message); submit.disabled = false; }
    };
  }

  const nothing = () => `<li class="sbx-none">${filter.search || filter.category || filter.status || filter.mine ? "Aucune idée ne correspond." : "La boîte est vide : la première idée sera la tienne."}</li>`;

  async function view() {
    $("#content").innerHTML = skeleton("SonaBox");
    const first = await list();
    setTimeout(() => bindList(first));
    return page(`<div class="sbx">
      <header class="sbx-head"><div><h1 class="page-title">SonaBox</h1><p class="muted">La boîte à idées de Sona : propose, vote, discute.</p></div>
        <button type="button" class="btn" data-new>${icons.plus} Proposer une idée</button></header>
      ${auth.isGuest() ? `<p class="sv-note">Tu écoutes sans compte : tu peux lire. <a href="#/settings/account">Crée un compte</a> pour proposer, voter et commenter.</p>` : ""}
      <div class="segmented small" role="group" aria-label="Trier les idées">${SORTS.map(([v, l]) => `<button type="button" data-sort="${v}" class="${v === filter.sort ? "on" : ""}" aria-pressed="${v === filter.sort}">${l}</button>`).join("")}</div>
      <div class="sbx-filters">
        <input class="field" type="search" data-search placeholder="Chercher une idée" aria-label="Chercher une idée" maxlength="80" value="${esc(filter.search)}">
        <select class="field small" data-category aria-label="Catégorie">${options([["", "Toutes les catégories"], ...CATEGORIES], filter.category)}</select>
        <select class="field small" data-status aria-label="Statut">${options([["", "Tous les statuts"], ...Object.entries(STATUSES)], filter.status)}</select>
        <button type="button" class="chip ${filter.mine ? "on" : ""}" data-mine aria-pressed="${filter.mine}">Mes idées</button></div>
      <ul class="sbx-list">${first.items.map(card).join("") || nothing()}</ul>
      <button type="button" class="btn ghost sbx-more" data-more ${first.items.length < first.total ? "" : "hidden"}>Voir plus</button></div>`);
  }

  function bindList(first) {
    const root = $(".sbx");
    if (!root) return;
    const ul = $(".sbx-list", root), more = $("[data-more]", root);
    let shown = first.items.length, seq = 0, timer = null;
    const refresh = async (add = false) => {
      const mine = ++seq;
      try {
        const d = await list(add ? shown : 0);
        if (mine !== seq) return;
        if (add) ul.insertAdjacentHTML("beforeend", d.items.map(card).join(""));
        else ul.innerHTML = d.items.map(card).join("") || nothing();
        shown = (add ? shown : 0) + d.items.length;
        more.hidden = !d.items.length || shown >= d.total;
      } catch (e) { toast(e.message); }
    };
    bindVotes(root);
    $("[data-new]", root).onclick = () => form();
    more.onclick = () => refresh(true);
    $$("[data-sort]", root).forEach((b) => (b.onclick = () => {
      filter.sort = b.dataset.sort;
      $$("[data-sort]", root).forEach((x) => { x.classList.toggle("on", x === b); x.setAttribute("aria-pressed", String(x === b)); });
      refresh();
    }));
    $("[data-category]", root).onchange = (e) => { filter.category = e.target.value; refresh(); };
    $("[data-status]", root).onchange = (e) => { filter.status = e.target.value; refresh(); };
    $("[data-mine]", root).onclick = (e) => {
      filter.mine = !filter.mine;
      e.currentTarget.classList.toggle("on", filter.mine);
      e.currentTarget.setAttribute("aria-pressed", String(filter.mine));
      refresh();
    };
    $("[data-search]", root).oninput = (e) => { clearTimeout(timer); timer = setTimeout(() => { filter.search = e.target.value.trim(); refresh(); }, 300); };
  }

  const commentHtml = (c) => `<li class="sbx-comment">
    <div class="sv-who">${c.anonymous ? `<span class="avatar avatar-fallback">?</span>` : avatar(c.author?.avatar_url, c.author?.username)}
      <span><b>${esc(who(c))}${c.op ? ` <em>auteur de l'idée</em>` : ""}</b><small>${since(c.created_at)}${c.hidden ? " · masqué par la modération" : ""}</small></span>
      ${c.mine ? `<button type="button" class="link-btn" data-cdel="${esc(c.id)}">Supprimer</button>` : ""}
      ${!c.mine && account.is_team ? `<button type="button" class="link-btn" data-cmod="${esc(c.id)}" data-hidden="${c.hidden ? 1 : ""}">Modérer</button>` : ""}
      ${!c.mine && !auth.isGuest() ? `<button type="button" class="link-btn" data-cflag="${esc(c.id)}">Signaler</button>` : ""}</div>
    <p>${esc(c.body)}</p></li>`;

  async function detail(id) {
    $("#content").innerHTML = skeleton("SonaBox");
    const i = await social.rpc("idea_get", { p_id: id });
    if (!i) return page(empty(icons.bulb, "Idée introuvable", "Elle a peut-être été supprimée."));
    setTimeout(() => bindDetail(i));
    return page(`<div class="sbx sbx-detail" data-idea="${esc(i.id)}">
      <a class="sbx-back" href="#/ideas">${icons.left} SonaBox</a>
      <div class="sbx-title">${voteButton(i)}<div>
        <span class="sbx-top">${badge(i)}<span>${esc(category(i.category))}</span>${i.hidden ? `<span class="sbx-status s-refused">Masquée par la modération</span>` : ""}</span>
        <h1 class="page-title">${esc(i.title)}</h1>
        <small class="muted">${esc(who(i))} · ${since(i.created_at)}</small></div></div>
      ${i.body ? `<p class="sbx-body">${esc(i.body)}</p>` : ""}
      ${i.official ? `<aside class="sbx-official"><h2><svg viewBox="0 0 64 64" aria-hidden="true"><use href="#sona-mark"/></svg> Réponse de l'équipe Sona</h2><p>${esc(i.official)}</p><small>${since(i.official_at)}</small></aside>` : ""}
      <div class="pill-row">
        ${i.mine ? `<button type="button" class="btn ghost small" data-edit>Modifier</button><button type="button" class="btn ghost small danger" data-del>Supprimer</button>` : ""}
        ${!i.mine && !auth.isGuest() ? `<button type="button" class="btn ghost small" data-flag>Signaler</button>` : ""}</div>
      ${account.is_team ? `<form class="sbx-staff"><h2>Équipe</h2>
        <label>Statut<select class="field" name="status">${options(Object.entries(STATUSES), i.status)}</select></label>
        <label>Réponse officielle (facultative)<textarea class="field area" name="official" rows="3" maxlength="1000">${esc(i.official || "")}</textarea></label>
        <p class="muted small-note">La personne qui a proposé l'idée est prévenue.</p>
        <div class="pill-row"><button type="button" class="btn ghost small" data-moderate>Modérer…</button><button class="btn small" type="submit">Enregistrer</button></div></form>` : ""}
      <section class="sbx-thread" aria-label="Commentaires"><h2>${plural2(i.thread.length)}</h2>
        <ul>${i.thread.map(commentHtml).join("")}</ul>
        ${auth.isGuest() ? `<p class="sv-note"><a href="#/settings/account">Crée un compte</a> pour commenter.</p>` : `<form class="sbx-reply">
          <textarea class="field area" name="body" rows="3" maxlength="1000" required placeholder="Ajouter un commentaire" aria-label="Ton commentaire"></textarea>
          ${identity(i.mine && i.anonymous)}
          <div class="pill-row"><button class="btn" type="submit">Commenter</button></div></form>`}</section></div>`);
  }

  function bindDetail(i) {
    const root = $(`[data-idea="${CSS.escape(i.id)}"]`);
    if (!root) return;
    const guard = (fn) => async (...a) => { try { await fn(...a); } catch (e) { toast(e.message); } };
    const flag = (kind, id, title) => SonaSettings.reportSheet({ title, send: (reason, details) => social.rpc("content_report", { p_kind: kind, p_id: id, p_reason: reason, p_details: details || null }) });
    const moderate = (piece, title, after) => actionSheet(title, SonaCommunityAdmin.actions({ ...piece, here: true })
      .map((a) => ({ ...a, run: async () => { if ((await a.run()) !== false) after(a); } })));
    bindVotes(root);
    $("[data-edit]", root)?.addEventListener("click", () => form(i));
    $("[data-del]", root)?.addEventListener("click", guard(async () => {
      if (!(await confirmSheet("Supprimer ton idée, ses votes et ses commentaires ?", "Supprimer"))) return;
      await social.rpc("idea_delete", { p_id: i.id });
      toast("Idée supprimée");
      go("#/ideas");
    }));
    $("[data-flag]", root)?.addEventListener("click", () => flag("idea", i.id, "Signaler cette idée"));
    $("[data-moderate]", root)?.addEventListener("click", () => moderate({ kind: "idea", id: i.id, hidden: i.hidden }, "Modérer cette idée", (a) => (a.deletes ? go("#/ideas") : route())));
    $(".sbx-staff", root)?.addEventListener("submit", guard(async (e) => {
      e.preventDefault();
      const f = new FormData(e.target);
      await social.rpc("staff_idea_status", { p_id: i.id, p_status: f.get("status"), p_official: f.get("official") });
      toast("Enregistré");
      route();
    }));
    $(".sbx-reply", root)?.addEventListener("submit", guard(async (e) => {
      e.preventDefault();
      const f = new FormData(e.target), submit = $("button[type=submit]", e.target);
      submit.disabled = true;
      try { await social.rpc("idea_comment", { p_idea: i.id, p_body: f.get("body"), p_anonymous: f.get("who") === "anon" }); }
      catch (err) { submit.disabled = false; throw err; }
      route();
    }));
    $$("[data-cdel]", root).forEach((b) => (b.onclick = guard(async () => {
      if (!(await confirmSheet("Supprimer ton commentaire ?", "Supprimer"))) return;
      await social.rpc("idea_comment_delete", { p_id: b.dataset.cdel });
      route();
    })));
    $$("[data-cflag]", root).forEach((b) => (b.onclick = () => flag("idea_comment", b.dataset.cflag, "Signaler ce commentaire")));
    $$("[data-cmod]", root).forEach((b) => (b.onclick = () => moderate({ kind: "idea_comment", id: b.dataset.cmod, hidden: !!b.dataset.hidden }, "Modérer ce commentaire", () => route())));
  }

  /** Bloc de l'accueil : les idées les plus soutenues. Absent tant que le serveur ne sait pas répondre. */
  function homeBlock() {
    setTimeout(fillHome);
    return `<section class="section sbx sbx-home" id="sbx-home" hidden>
      <div class="section-head"><h2>SonaBox</h2><a class="more" href="#/ideas">Toutes les idées</a></div>
      <div class="sbx-invite"><span class="sbx-invite-star">${SonaStars.svg()}</span><p><b>Une idée pour Sona ?</b><span>Propose-la et vote pour celles des autres.</span></p>
        <button type="button" class="btn small" data-new>Proposer</button></div>
      <ul class="sbx-list"></ul></section>`;
  }

  async function fillHome() {
    const root = $("#sbx-home");
    if (!root) return;
    let top;
    try { top = await social.rpc("ideas_list", { p_sort: "top", p_limit: 3 }); } catch { return; }
    if (!top?.items || !root.isConnected) return;
    $(".sbx-list", root).innerHTML = top.items.map(card).join("");
    bindVotes(root);
    $("[data-new]", root).onclick = () => form();
    root.hidden = false;
  }

  return { view, detail, homeBlock, form, statusLabel, category };
})();

// ── Administration : idées à trier, contenus masqués, derniers avis ──────

const SonaCommunityAdmin = (() => {
  const { social } = window.Sona;
  const KINDS = { idea: "Idée", idea_comment: "Commentaire", review: "Avis" };
  const VIEWS = [["triage", "Idées à trier"], ["reviews", "Derniers avis"], ["hidden", "Masqués"]];
  let current = "triage";

  /** Actions sur une idée, un commentaire ou un avis ; chacune renvoie `false` si l'on renonce. */
  function actions(piece) {
    const act = (action, label, danger = false) => ({
      label, danger, deletes: action === "delete",
      run: async () => {
        const answer = await SonaAdmin.reasonSheet({ title: label, confirm: label, danger });
        if (!answer) return false;
        await social.rpc("staff_content_action", { p_kind: piece.kind, p_id: piece.id, p_action: action, p_reason: answer.reason });
        toast("C'est fait");
      },
    });
    return [
      piece.idea_id && !piece.here && { label: "Voir l'idée", run: () => go(`#/idea/${piece.idea_id}`) },
      piece.hidden ? act("restore", "Rétablir") : act("hide", "Masquer"),
      account.is_staff && act("delete", "Supprimer définitivement", true),
    ].filter(Boolean);
  }

  async function view() {
    const rows = await social.rpc("staff_community", { p_view: current });
    setTimeout(() => {
      $$("[data-cview]").forEach((b) => (b.onclick = () => { current = b.dataset.cview; route(); }));
      $$("[data-piece]").forEach((b) => (b.onclick = () => {
        const piece = rows[+b.dataset.piece];
        actionSheet(KINDS[piece.kind], actions(piece).map((a) => ({ ...a, run: async () => { if ((await a.run()) !== false) route(); } })));
      }));
    });
    const row = (x, i) => (current === "triage"
      ? `<a class="set-row" href="#/idea/${esc(x.id)}"><span class="set-text"><b>${esc(x.title)}</b><small>${x.votes} vote${x.votes > 1 ? "s" : ""} · ${esc(SonaBox.category(x.category))} · ${since(x.created_at)}</small></span>${icons.right}</a>`
      : `<button type="button" class="set-row" data-piece="${i}"><span class="set-text"><b>${KINDS[x.kind]}${x.title ? ` · ${esc(x.title)}` : ""}${x.rating != null ? ` · ${SonaStars.num(x.rating)}/5` : ""}</b>
          <small>${esc(x.anonymous ? "Anonyme" : `@${x.author?.username || "?"}`)}</small>${x.text ? `<small class="quote">${esc(x.text)}</small>` : ""}</span>${icons.right}</button>`);
    return `<div class="segmented small admin-seg">${VIEWS.map(([v, l]) => `<button type="button" data-cview="${v}" class="${v === current ? "on" : ""}" aria-pressed="${v === current}">${l}</button>`).join("")}</div>
      <p class="muted">Le statut et la réponse officielle se posent sur la fiche de l'idée. Les signalements sont dans l'onglet Signalements.</p>
      <div class="set-group">${rows.map(row).join("") || `<p class="set-row muted">Rien ici.</p>`}</div>`;
  }

  return { view, actions };
})();
