/* Lecteur plein écran : immersion (tout se cache, il ne reste que l'image), raccourcis, gestes.

   `npCinema` remplace l'ancien mode cinéma d'app.js, avec la même interface (`sync`) :
   - mode cinéma (réglage « Mode cinéma ») : dans les styles immersifs et devant un clip, les commandes s'effacent
     après 4 s sans mouvement ;
   - mode immersif (touche H, bouton, double clic sur l'image) : tout s'efface, barre du haut, titre, commandes,
     curseur et boutons de la fenêtre, après 3 s de lecture (tout de suite quand on l'allume), et revient au moindre
     mouvement de souris, appui sur une touche ou toucher. Jamais en pause. Sur ordinateur il passe aussi la page en
     plein écran (API Fullscreen) ; sans cette API (iPhone) seule l'interface se cache.
   Chargé avant app.js : tout ce qui vient de lui (state, audio, npStyle…) n'est lu qu'à l'appel. */

const npCinema = (() => {
  const IDLE_MS = 4000;
  const IMMERSIVE_MS = 3000;
  const MOVE_PX = 4;          // un curseur qui disparaît peut déclencher un faux mouvement : en deçà, rien ne revient
  const TITLE_MS = 4200;
  const root = document.documentElement;
  let immersive = false, enteredFs = false, timer = 0, bound = false;
  let lastX = -1, lastY = -1, quietUntil = 0;
  let titleKey = "", titleUntil = 0, titleTimer = 0;

  const np = () => $("#np");
  const hidden = () => !!np()?.classList.contains("np-idle");
  const cinemaApplies = () => npCinemaOn() && (npStyle() !== "classic" || npClip.layout());
  /** L'interface peut se cacher : lecteur ouvert, en lecture, en mode immersif ou cinéma. Jamais en pause. */
  const applies = () => state.npOpen && !audio.paused && (immersive || cinemaApplies());
  const busy = () => !!$(".sheet-wrap, .devices-pop");

  function show() {
    clearTimeout(timer);
    np()?.classList.remove("np-idle");
    root.classList.remove("np-hush");
  }

  function hide() {
    clearTimeout(timer);
    np()?.classList.add("np-idle");
    root.classList.add("np-hush");
  }

  /** `reveal: false` (reprise après un changement de titre) : une interface déjà cachée le reste. */
  function arm(reveal = true) {
    // Le geste qui vient d'allumer l'immersion (touche H, double clic) ne doit pas la défaire aussitôt.
    if (reveal && performance.now() < quietUntil) return;
    clearTimeout(timer);
    if (reveal || !applies()) show();
    if (!applies() || hidden()) return;
    timer = setTimeout(() => { if (applies() && !busy()) hide(); }, immersive ? IMMERSIVE_MS : IDLE_MS);
  }

  // ── Plein écran ───────────────────────────────────────────────────────────────────────────────
  function enterFs() {
    if (document.fullscreenElement || !document.fullscreenEnabled || isIOS) return;
    root.requestFullscreen?.().then(() => { enteredFs = true; }).catch(() => { /* refusé : on reste en fenêtre */ });
  }

  function exitFs() {
    if (enteredFs && document.fullscreenElement) document.exitFullscreen().catch(() => {});
    enteredFs = false;
  }

  /** Échap (ou le système) sort du plein écran que le mode immersif avait demandé : l'interface revient avec lui. */
  function onFullscreen() {
    if (document.fullscreenElement || !enteredFs) return;
    enteredFs = false;
    if (immersive) toggle(false);
  }

  // ── Mode immersif ─────────────────────────────────────────────────────────────────────────────
  function paintButton() {
    $$('[data-np="immersive"]').forEach((b) => {
      b.classList.toggle("on", immersive);
      b.setAttribute("aria-pressed", String(immersive));
    });
  }

  function toggle(force) {
    const want = typeof force === "boolean" ? force : !immersive;
    if (want === immersive || (want && !state.npOpen)) return;
    immersive = want;
    paintButton();
    if (immersive) {
      enterFs();
      if (audio.paused) toast("Mode immersif : l'interface se masquera à la lecture");
      else if (!store.get("sona.immersiveHint")) { store.set("sona.immersiveHint", "1"); toast(isMobile() ? "Mode immersif · touche l'écran pour revenir" : "Mode immersif · bouge la souris ou appuie sur H pour revenir"); }
      arm();
      if (applies()) hide();
      quietUntil = performance.now() + 120;
    } else {
      exitFs();
      arm();
    }
  }

  /** Lecteur fermé : on sort de l'immersion (le plein écran, lui, est quitté par closeNowPlaying). */
  function off() {
    if (immersive) { immersive = false; paintButton(); }
    enteredFs = false;
    show();
  }

  // ── Titre qui s'affiche brièvement quand le morceau change pendant que tout est caché ────────────
  function titleToast(t) {
    titleUntil = Date.now() + TITLE_MS;
    paintTitle(t);
    clearTimeout(titleTimer);
    titleTimer = setTimeout(() => $(".np-title-toast")?.classList.remove("show"), TITLE_MS);
  }

  function paintTitle(t) {
    const host = np();
    if (!host || !t) return;
    let el = $(".np-title-toast", host);
    if (!el) {
      el = document.createElement("div");
      el.className = "np-title-toast";
      el.setAttribute("role", "status");
      el.setAttribute("aria-live", "polite");
      el.innerHTML = `<img alt=""><span><b></b><i></i></span>`;
      host.append(el);
    }
    const img = $("img", el);
    const cover = t.cover_url ? big(t.cover_url, 200) : "";
    if (img.dataset.src !== cover) { img.dataset.src = cover; if (cover) img.src = cover; else img.removeAttribute("src"); }
    $("b", el).textContent = t.title;
    $("i", el).textContent = artistsText(t);
    requestAnimationFrame(() => el.classList.add("show"));
  }

  // ── Double clic sur l'image : immersif ──────────────────────────────────────────────────────────
  function onDblClick(e) {
    if (!state.npOpen || !e.target.closest("#np")) return;
    if (e.target.closest("#np.mobile .np-clip")) return;   // sur mobile, le double toucher saute de 10 s
    if (e.target.closest("button, input, a, select, .np-right, .np-panel, .np-sing, .np-top, .np-ctrl, .np-tabs, .np-bottom, .sheet-wrap, .devices-pop")) return;
    getSelection()?.removeAllRanges();
    toggle();
  }

  // ── Gestes sur le clip (mobile) : un toucher masque/affiche l'interface, un double toucher saute de 10 s ──
  const TAP_MS = 280, TAP_PX = 10, SKIP_S = 10;
  let down = null, lastTap = null, tapTimer = 0;

  function skip(dir, stage) {
    const dur = audio.duration;
    if (!isFinite(dur) || !dur || partyGuest()) return;
    audio.currentTime = Math.max(0, Math.min(dur - 0.5, audio.currentTime + dir * SKIP_S));
    const r = document.createElement("div");
    r.className = `np-tap-ripple ${dir < 0 ? "back" : "fwd"}`;
    r.textContent = dir < 0 ? `−${SKIP_S} s` : `+${SKIP_S} s`;
    r.addEventListener("animationend", () => r.remove());
    stage.append(r);
  }

  function onTap(wasHidden) {
    if (wasHidden) return;                                  // le toucher vient de ramener l'interface
    if (immersive) hide(); else toggle(true);
  }

  function bindTouch() {
    document.addEventListener("touchstart", (e) => {
      const stage = e.target.closest?.("#np.mobile .np-clip");
      down = stage && e.touches.length === 1 && state.npOpen
        ? { x: e.touches[0].clientX, y: e.touches[0].clientY, t: Date.now(), stage, wasHidden: hidden() } : null;
    }, { passive: true });
    document.addEventListener("touchend", (e) => {
      if (!down) return;
      const d = down; down = null;
      const t = e.changedTouches[0];
      if (Date.now() - d.t > TAP_MS || Math.hypot(t.clientX - d.x, t.clientY - d.y) > TAP_PX) { lastTap = null; return; }
      const side = t.clientX < d.stage.getBoundingClientRect().left + d.stage.clientWidth / 2 ? -1 : 1;
      if (lastTap && Date.now() - lastTap.t < TAP_MS && Math.hypot(t.clientX - lastTap.x, t.clientY - lastTap.y) < 60) {
        clearTimeout(tapTimer);
        lastTap = null;
        skip(side, d.stage);
        return;
      }
      lastTap = { t: Date.now(), x: t.clientX, y: t.clientY };
      clearTimeout(tapTimer);
      tapTimer = setTimeout(() => { lastTap = null; if (state.npOpen) onTap(d.wasHidden); }, TAP_MS);
    }, { passive: true });
    document.addEventListener("touchcancel", () => { down = null; }, { passive: true });
  }

  function bind() {
    if (bound) return;
    bindTouch();
    bound = true;
    document.addEventListener("mousemove", (e) => {
      if (hidden() && Math.hypot(e.clientX - lastX, e.clientY - lastY) < MOVE_PX) return;
      lastX = e.clientX; lastY = e.clientY;
      arm();
    }, { passive: true });
    for (const ev of ["mousedown", "wheel", "keydown", "touchstart"]) document.addEventListener(ev, () => arm(), { passive: true });
    audio.addEventListener("play", () => arm(false));
    // Un `pause` fugitif (le son change de fichier à chaque titre) ne doit pas ramener l'interface : seule une vraie pause le fait.
    audio.addEventListener("pause", () => setTimeout(() => { if (audio.paused) arm(); }, 300));
    document.addEventListener("fullscreenchange", onFullscreen);
    document.addEventListener("dblclick", onDblClick);
  }

  /** Appelée après chaque rendu du lecteur : le titre qui change s'annonce si l'interface est cachée. */
  function sync() {
    bind();
    const t = state.queue[state.index];
    const key = t ? trackKey(t) : "";
    if (key !== titleKey) {
      titleKey = key;
      if (t && state.npOpen && (immersive || hidden())) titleToast(t);
    } else if (t && Date.now() < titleUntil) paintTitle(t);   // le rendu a refait la page : le titre revient
    paintButton();
    arm(false);
  }

  return { sync, toggle, off, immersive: () => immersive, hidden };
})();

/** Remplace le contenu du lecteur plein écran — sauf la scène du clip pendant l'image dans l'image : la retirer de la
    page fermerait la fenêtre flottante. Le fond (premier élément) reste derrière elle, tout le reste vient après. */
function setNpHtml(np, html) {
  const keep = npClip.kept(np);
  if (!keep) { np.innerHTML = html; return; }
  const template = document.createElement("template");
  template.innerHTML = html;
  for (const child of [...np.children]) if (child !== keep) child.remove();
  const nodes = [...template.content.childNodes];
  const first = nodes.findIndex((n) => n.nodeType === 1);
  nodes.forEach((n, i) => (i <= first ? np.insertBefore(n, keep) : np.append(n)));
}
