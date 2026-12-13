/* Paroles, au-delà de l'onglet « Paroles » :
   - romanisation (hangul, cyrillique, kana sans kanji) : calculée ici, sans réseau ;
   - traduction : par le traducteur intégré du navigateur (API `Translator`), donc sur l'appareil : le texte ne part nulle part ;
   - sous-titres sur le clip : la ligne en cours, calée sur le son du clip (qui n'a pas la même chronologie que le titre :
     un décalage propre au clip est gardé par titre) ;
   - carte d'extrait à partager (image faite ici, avec la pochette) ;
   - recherche manuelle quand aucune parole n'est trouvée.
   Chargé avant app.js : tout ce qui vient de lui (state, audio, store, openSheet…) n'est lu qu'à l'appel. */

// ── Romanisation ─────────────────────────────────────────────────────────────────────────────────
const Romanize = (() => {
  // Hangul : romanisation révisée, syllabe par syllabe (sans les assimilations entre syllabes : approximatif, lisible).
  const L = ["g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p", "h"];
  const V = ["a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we", "wi", "yu", "eu", "ui", "i"];
  const T = ["", "k", "k", "ks", "n", "nj", "nh", "t", "l", "lk", "lm", "lb", "ls", "lt", "lp", "lh", "m", "p", "ps", "t", "t", "ng", "t", "t", "k", "t", "p", "t"];
  const hangul = (c) => { const n = c.charCodeAt(0) - 0xac00; return L[Math.floor(n / 588)] + V[Math.floor((n % 588) / 28)] + T[n % 28]; };

  const CYR = { а: "a", б: "b", в: "v", г: "g", д: "d", е: "e", ё: "yo", ж: "zh", з: "z", и: "i", й: "y", к: "k", л: "l", м: "m", н: "n", о: "o", п: "p", р: "r",
    с: "s", т: "t", у: "u", ф: "f", х: "kh", ц: "ts", ч: "ch", ш: "sh", щ: "shch", ъ: "", ы: "y", ь: "", э: "e", ю: "yu", я: "ya", і: "i", ї: "yi", є: "ye", ґ: "g", ў: "u" };

  // Kana (hiragana ; les katakana y sont ramenés), Hepburn.
  const KANA = {};
  "あa いi うu えe おo かka きki くku けke こko さsa しshi すsu せse そso たta ちchi つtsu てte とto なna にni ぬnu ねne のno はha ひhi ふfu へhe ほho まma みmi むmu めme もmo やya ゆyu よyo らra りri るru れre ろro わwa をo んn がga ぎgi ぐgu げge ごgo ざza じji ずzu ぜze ぞzo だda ぢji づzu でde どdo ばba びbi ぶbu べbe ぼbo ぱpa ぴpi ぷpu ぺpe ぽpo ぁa ぃi ぅu ぇe ぉo ゔvu"
    .split(" ").forEach((p) => { KANA[p[0]] = p.slice(1); });
  const SMALL = { ゃ: "ya", ゅ: "yu", ょ: "yo" };
  const toHira = (c) => { const n = c.charCodeAt(0); return n >= 0x30a1 && n <= 0x30f6 ? String.fromCharCode(n - 0x60) : c; };
  const kana = (chars, i, out) => {
    const c = chars[i];
    if (c === "っ") return { skip: 1, double: true };
    if (c === "ー") { const v = /[aeiou]$/.exec(out)?.[0]; return { skip: 1, text: v || "" }; }
    const base = KANA[c];
    if (base == null) return null;
    const small = SMALL[chars[i + 1]];
    if (small && /i$/.test(base) && c !== "い") {
      const head = base === "shi" ? "sh" : base === "chi" ? "ch" : base === "ji" ? "j" : base.slice(0, -1);
      return { skip: 2, text: head + (["sh", "ch", "j"].includes(head) ? small.slice(1) : small) };
    }
    return { skip: 1, text: base };
  };
  const HAN = /[㐀-䶿一-鿿]/;

  /** Texte romanisé, ou « » quand la ligne n'a rien à romaniser (ou mélange des kanji, qu'on ne sait pas lire). */
  function text(line) {
    if (HAN.test(line)) return "";
    const chars = [...line].map(toHira);
    let out = "", double = false, changed = false;
    for (let i = 0; i < chars.length; i++) {
      const c = chars[i];
      const code = c.charCodeAt(0);
      let piece = null, skip = 1;
      if (code >= 0xac00 && code <= 0xd7a3) piece = hangul(c);
      else if (CYR[c.toLowerCase()] != null) { piece = CYR[c.toLowerCase()]; if (c !== c.toLowerCase()) piece = piece.charAt(0).toUpperCase() + piece.slice(1); }
      else if (code >= 0x3041 && code <= 0x30ff) {
        const k = kana(chars, i, out);
        if (k) { skip = k.skip; if (k.double) { double = true; piece = ""; } else piece = k.text; }
      }
      if (piece == null) { out += c; double = false; continue; }
      changed = true;
      if (double && piece) { out += piece.startsWith("ch") ? `t${piece}` : /^[a-z]/.test(piece) && !/^[aeiou]/.test(piece) ? piece[0] + piece : piece; double = false; } else out += piece;
      i += skip - 1;
    }
    return changed ? out.replace(/\s+/g, " ").trim() : "";
  }

  /** Une ligne par entrée (« » quand rien à romaniser). */
  const lines = (list) => list.map((l) => (l.text ? text(l.text) : ""));
  /** La romanisation vaut la peine : au moins 40 % des lignes qui ont du texte en ont une. */
  const applies = (list) => { const t = list.filter((l) => l.text); return t.length > 0 && lines(t).filter(Boolean).length >= t.length * 0.4; };
  return { text, lines, applies };
})();

// ── Traduction et romanisation affichées avec les paroles ────────────────────────────────────────────
const lyricsAlt = (() => {
  const cache = new Map();                     // clé du titre → { roman, trad: { lang, list } }
  const KEY = "sona.lyrAlt";
  const mode = () => store.get(KEY) || "";
  const targetLang = () => (navigator.language || "fr").split("-")[0].toLowerCase();
  const canTranslate = () => "Translator" in self && "LanguageDetector" in self;
  const entry = (t) => { const k = trackKey(t); if (!cache.has(k)) cache.set(k, {}); if (cache.size > 40) cache.delete(cache.keys().next().value); return cache.get(k); };
  let pending = null;

  function set(value, { silent = false } = {}) {
    store.set(KEY, value || null);
    if (!silent) refresh();
  }

  /** Tableau d'un texte par ligne (« » = rien), ou null tant qu'il n'est pas prêt. */
  function current(t, ly) {
    const m = mode();
    if (!m || !ly?.lines?.length) return null;
    const e = entry(t);
    if (m === "roman") return (e.roman ||= Romanize.lines(ly.lines));
    if (m === "trad" && e.trad?.lang === targetLang()) return e.trad.list;
    if (m === "trad") translate(t, ly);
    return null;
  }

  async function translate(t, ly) {
    if (pending === trackKey(t)) return;
    pending = trackKey(t);
    try {
      const target = targetLang();
      const sample = ly.lines.map((l) => l.text).filter(Boolean).slice(0, 12).join("\n");
      const detector = await LanguageDetector.create();
      const best = (await detector.detect(sample))[0];
      const source = best?.detectedLanguage?.split("-")[0];
      if (!source || source === "und") throw new Error("La langue de ces paroles n'est pas reconnue.");
      if (source === target) { entry(t).trad = { lang: target, list: ly.lines.map(() => "") }; toast("Ces paroles sont déjà dans ta langue"); return; }
      const dispo = await Translator.availability({ sourceLanguage: source, targetLanguage: target });
      if (dispo === "unavailable") throw new Error(`Le navigateur ne sait pas traduire du ${source} vers le ${target}.`);
      if (dispo !== "available") toast("Téléchargement du traducteur du navigateur…");
      const translator = await Translator.create({ sourceLanguage: source, targetLanguage: target });
      const list = [];
      for (const l of ly.lines) {
        list.push(l.text ? await translator.translate(l.text).catch(() => "") : "");
        if (!sameTrack(t, state.queue[state.index])) return;     // le titre a changé : on abandonne
      }
      entry(t).trad = { lang: target, list };
      refresh();
    } catch (e) {
      toast(e?.message || "Traduction impossible");
      set("", { silent: true });
      refresh();
    } finally { pending = null; }
  }

  /** Ajoute la seconde ligne sous chaque ligne des paroles (panneau « Paroles »). */
  function paint(box) {
    $$(".lyr-alt", box).forEach((el) => el.remove());
    const t = state.queue[state.index];
    const list = t ? current(t, state.lyrics) : null;
    if (!list) return;
    $$("#lyr [data-l]", box).forEach((p) => {
      const a = list[+p.dataset.l];
      if (a) p.insertAdjacentHTML("beforeend", `<small class="lyr-alt">${esc(a)}</small>`);
    });
  }

  function refresh() {
    if (typeof panelBox === "function" && panelBox()?.querySelector("#lyr")) paint(panelBox());
    npSubs.refresh();
  }

  return { mode, set, current, paint, canTranslate, refresh };
})();

// ── Sous-titres sur le clip ───────────────────────────────────────────────────────────────────────
const npSubs = (() => {
  const SHOW_MAX = 9;                   // une ligne reste affichée 9 s au plus : au-delà, c'est un long passage instrumental
  const STEP = 0.5;
  // Trois façons de lire les paroles pendant un clip : « panel » = les vraies paroles (mot à mot, ligne qui défile) à droite de
  // l'image, comme dans l'onglet Paroles (ordinateur) ; « subs » = une seule ligne en sous-titre (téléphone, ou au choix) ; « off ».
  const MODES = ["panel", "subs", "off"];
  const mode = () => {
    const m = store.get("sona.clipLyr");
    const v = MODES.includes(m) ? m : store.get("sona.clipSubs") === "0" ? "off" : "panel";   // (ancien réglage : sous-titres masqués)
    return v === "panel" && isMobile() ? "subs" : v;                                          // pas la place sur un téléphone
  };
  const on = () => mode() !== "off";
  const offKey = (t) => `sona.clipLyrOffset.${trackKey(t)}`;
  // Le calage que le serveur trouve en retrouvant le morceau dans le son du clip. Réglé à la main, le décalage gagne, mais
  // seulement sur le calage où il a été fait (« valeur|calage ») : un « ± » touché avant que le serveur ait trouvé l'intro
  // du clip ne doit pas l'annuler à chaque écoute.
  const autoOffset = (t) => (typeof npClip !== "undefined" ? npClip.autoOffset(t) : 0);
  const offset = (t) => {
    const [value, base] = String(store.get(offKey(t)) || "").split("|").map(Number);
    const auto = autoOffset(t);
    return value && (base || 0) === auto ? value : auto;
  };
  const cur = () => state.queue[state.index];
  const usable = () => !!state.lyrics?.lines?.length;
  const layout = () => state.npOpen && npClip.layout();
  /** Crédits ou file d'attente demandés à côté du clip (ordinateur) : ils prennent la colonne à la place des paroles. */
  const aside = () => (layout() && !isMobile() ? state.clipSide : null);
  /** Les vraies paroles sont affichées par-dessus le clip. */
  const panel = () => layout() && mode() === "panel" && usable() && !aside();
  /** Décalage du clip, à ajouter à l'horloge des paroles quand elles sont affichées par-dessus (voir lyricsClock). */
  const panelOffset = (t) => (panel() ? offset(t) : 0);
  let el = null, timer = 0, shown = "";

  const host = () => { const np = $("#np"); return np?.classList.contains("mobile") ? $(".np-clip", np) : np; };

  function ensure() {
    const h = host();
    if (!h) return null;
    if (!el) {
      el = document.createElement("div");
      el.className = "np-subs";
      el.setAttribute("aria-live", "off");           // le lecteur d'écran lit déjà les paroles ; ici, c'est de l'image
      el.hidden = true;
    }
    if (el.parentNode !== h) h.append(el);
    return el;
  }

  function paint() {
    const box = ensure();
    const t = cur();
    if (!box || !t) return;
    const ly = state.lyrics;
    let line = null, i = -1;
    if (layout() && mode() === "subs" && state.lyrics?.synced && !document.hidden) {
      const now = lyricsClock() - lyricsOffset(t) + offset(t);
      i = lyricsActiveIndex(ly.lines, now);
      const l = ly.lines[i];
      const until = Math.min(nextLyricTime(ly.lines, i) ?? Infinity, (l?.time ?? 0) + SHOW_MAX);
      if (l?.text && now <= until) line = l;
    }
    const alt = line ? lyricsAlt.current(t, ly)?.[i] || "" : "";
    const key = line ? `${i}|${alt}` : "";
    if (key === shown) return;
    shown = key;
    box.hidden = !line;
    if (!line) { box.textContent = ""; return; }
    box.innerHTML = `<b></b>${alt ? "<i></i>" : ""}`;
    box.firstChild.textContent = line.text;
    if (alt) box.lastChild.textContent = alt;
  }

  /** Boucle légère (7 fois par seconde) : seulement devant un clip qui joue, onglet visible. */
  function run() {
    const want = layout() && mode() === "subs" && state.lyrics?.synced && !audio.paused && !document.hidden;
    if (want && !timer) timer = setInterval(paint, 140);
    else if (!want && timer) { clearInterval(timer); timer = 0; }
    paint();
  }

  /** La colonne à côté du clip, et l'onglet allumé qui va avec. */
  function column() {
    const np = $("#np");
    if (!np) return;
    const was = np.classList.contains("np-clip-lyr");
    const open = aside() || (panel() ? "lyrics" : null);
    np.classList.toggle("np-clip-lyr", !!open);
    if (layout() && !isMobile()) {
      const tabs = $(".np-tabs", np);
      $$(".np-tabs [data-np]", np).forEach((b) => b.classList.toggle("on", b.dataset.np === open));
      slideTabs(tabs);
    }
    // Les paroles apparaissent par-dessus le clip (ou en repartent) : on les dessine / on rend la colonne à l'onglet courant.
    if (panel() && !$("#np-right #lyr")) renderLyrics();
    else if (panel() && !was) syncLyrics(true);
  }

  const sync = () => { column(); run(); };
  const refresh = () => { shown = "\u0000"; sync(); };

  const MODE_TEXT = { panel: "Paroles : affichées à côté du clip", subs: "Paroles : une ligne en sous-titre", off: "Paroles : masquées" };

  function setMode(m) {
    if (!MODES.includes(m)) return;
    state.clipSide = null;
    store.set("sona.clipLyr", m === "panel" ? null : m);
    store.set("sona.clipSubs", null);
    toast(MODE_TEXT[mode()]);
    refresh();
  }

  /** Onglets du lecteur devant un clip. Retoucher celui qui est ouvert le referme (Crédits, À suivre : retour aux
      paroles si elles étaient affichées). */
  function side(tab) {
    if (tab === "lyrics") {
      const open = panel();
      state.clipSide = null;
      if (open) return setMode("off");
      if (mode() !== "panel") setMode("panel");
      else refresh();
      if (!usable()) toast("Pas de paroles pour ce titre");
      return;
    }
    state.clipSide = state.clipSide === tab ? null : tab;
    refresh();
    if (state.clipSide === "queue") renderQueue();
    else if (state.clipSide === "credits") renderCredits();
  }

  /** Touche T : paroles → sous-titre → masquées → paroles (sans la première sur téléphone). */
  function toggle() {
    const order = isMobile() ? ["subs", "off"] : MODES;
    setMode(order[(order.indexOf(mode()) + 1) % order.length]);
  }

  function shift(delta) {
    const t = cur();
    if (!t) return 0;
    const v = delta === 0 ? 0 : Math.round(Math.max(-60, Math.min(60, offset(t) + delta)) * 10) / 10;
    const auto = autoOffset(t);
    store.set(offKey(t), delta && v ? (auto ? `${v}|${auto}` : String(v)) : null);
    const label = $("#np-right #lyr-val");   // le réglage « ± » de la colonne des paroles sur le clip
    if (label && panel()) label.textContent = offsetText(v);
    refresh();
    return delta ? v : auto;
  }

  let bound = false;
  function bind() {
    if (bound) return;
    bound = true;
    for (const ev of ["play", "pause", "seeked", "loadedmetadata"]) audio.addEventListener(ev, run);
    document.addEventListener("visibilitychange", run);
  }

  const MODE_LABEL = { panel: "Paroles à côté du clip", subs: "Une ligne en sous-titre", off: "Masquées" };
  return { sync: () => { bind(); sync(); }, refresh, toggle, side, setMode, mode, shift, on, offset, panelOffset, panel, usable, layout, STEP, MODE_LABEL,
    menu: (t) => (layout() && usable() && sameTrack(t, cur()) ? [{ icon: icons.quote, label: "Paroles du clip", sub: `${MODE_LABEL[mode()]} · décalage, langue`, run: () => lyricsSheet() }] : []) };
})();

// ── Feuille « Paroles : affichage » ───────────────────────────────────────────────────────────────────
const offsetText = (v) => `${v > 0 ? "+" : v < 0 ? "−" : ""}${Math.abs(v).toFixed(1).replace(".", ",")} s`;

function lyricsSheet() {
  const t = state.queue[state.index];
  const ly = state.lyrics;
  if (!t || !ly?.lines?.length) { toast("Pas de paroles pour ce titre"); return; }
  const roman = Romanize.applies(ly.lines), trad = lyricsAlt.canTranslate();
  const clip = npSubs.layout() && npSubs.usable();
  const clipModes = (isMobile() ? ["subs", "off"] : ["panel", "subs", "off"]);
  const modes = [["", "Originales"], roman && ["roman", "Romanisées"], trad && ["trad", "Traduites"]].filter(Boolean);
  const wrap = openSheet(`<h2 class="sheet-title">Paroles</h2>
    <h3 class="set-head">Affichage</h3>
    <div class="chips" data-modes>${modes.map(([m, label]) => `<button class="chip ${lyricsAlt.mode() === m ? "on" : ""}" data-mode="${m}">${label}</button>`).join("")}</div>
    <p class="muted small-note">${trad ? "La traduction est faite par ton navigateur, sur l'appareil : les paroles ne sont envoyées nulle part." : "Traduction : disponible dans les navigateurs récents qui traduisent sur l'appareil (Chrome, Edge)."}${roman ? "" : " La romanisation s'applique aux paroles en hangul, cyrillique ou kana."}</p>
    ${clip ? `<h3 class="set-head">Paroles pendant le clip</h3>
      <div class="chips" data-subs>${clipModes.map((m) => `<button class="chip ${npSubs.mode() === m ? "on" : ""}" data-lmode="${m}">${npSubs.MODE_LABEL[m]}</button>`).join("")}</div>
      <p class="muted small-note">Les paroles suivent le titre, le clip peut avoir une intro : cale-les ici (gardé pour ce titre).</p>
      <div class="chips" data-shift><button class="chip" data-shift="-1" aria-label="Retarder les paroles">− 0,5 s</button><span class="chip on" id="subs-val" aria-live="polite">${offsetText(npSubs.offset(t))}</span><button class="chip" data-shift="1" aria-label="Avancer les paroles">+ 0,5 s</button><button class="chip" data-shift="0">À zéro</button></div>` : ""}
    <h3 class="set-head">Partager</h3>
    <div class="chips"><button class="chip" data-share-card>Carte d'un extrait…</button></div>`);
  wrap.addEventListener("click", (e) => {
    const m = e.target.closest("[data-mode]");
    if (m) {
      lyricsAlt.set(m.dataset.mode);
      $$("[data-mode]", wrap).forEach((b) => b.classList.toggle("on", b === m));
      return;
    }
    const s = e.target.closest("[data-lmode]");
    if (s) { npSubs.setMode(s.dataset.lmode); $$("[data-lmode]", wrap).forEach((b) => b.classList.toggle("on", b === s)); return; }
    const d = e.target.closest("[data-shift]");
    if (d && d.dataset.shift !== undefined && d.tagName === "BUTTON") {
      const v = npSubs.shift(+d.dataset.shift * npSubs.STEP);
      $("#subs-val", wrap).textContent = offsetText(v);
      return;
    }
    if (e.target.closest("[data-share-card]")) { wrap.close?.(); setTimeout(() => lyricsShareSheet(), 340); }
  });
}

// ── Carte d'un extrait à partager ─────────────────────────────────────────────────────────────────────
const LyricsCard = (() => {
  const W = 1080, H = 1350;

  function loadCover(url) {
    return new Promise((resolve) => {
      if (!url) return resolve(null);
      const img = new Image();
      img.crossOrigin = "anonymous";                 // sans en-tête CORS le canevas serait « sali » : on s'en passe, sans pochette
      img.onload = () => resolve(img);
      img.onerror = () => resolve(null);
      img.src = url;
    });
  }

  /** Couleur moyenne de la pochette (ou une teinte tirée du titre quand on ne peut pas la lire). */
  function tint(img, seed) {
    try {
      const c = document.createElement("canvas");
      c.width = c.height = 8;
      const x = c.getContext("2d", { willReadFrequently: true });
      x.drawImage(img, 0, 0, 8, 8);
      const d = x.getImageData(0, 0, 8, 8).data;
      let r = 0, g = 0, b = 0;
      for (let i = 0; i < d.length; i += 4) { r += d[i]; g += d[i + 1]; b += d[i + 2]; }
      const n = d.length / 4;
      return [r / n, g / n, b / n];
    } catch {
      let h = 0;
      for (const ch of seed) h = (h * 31 + ch.charCodeAt(0)) % 360;
      return [90 + (h % 90), 70 + ((h * 3) % 80), 120 + ((h * 7) % 100)];
    }
  }

  function wrapText(ctx, text, maxWidth) {
    const out = [];
    for (const para of text.split("\n")) {
      let line = "";
      for (const word of para.split(/\s+/).filter(Boolean)) {
        const test = line ? `${line} ${word}` : word;
        if (ctx.measureText(test).width > maxWidth && line) { out.push(line); line = word; } else line = test;
      }
      out.push(line);
    }
    return out;
  }

  /** Dessine la carte sur `canvas` (1080 × 1350). `cover` peut être null. */
  function draw(canvas, t, text, cover) {
    canvas.width = W; canvas.height = H;
    const ctx = canvas.getContext("2d");
    const [r, g, b] = tint(cover || new Image(), trackKey(t));
    const dark = (k) => `rgb(${Math.round(r * k)},${Math.round(g * k)},${Math.round(b * k)})`;
    const bg = ctx.createLinearGradient(0, 0, W * 0.4, H);
    bg.addColorStop(0, dark(0.8)); bg.addColorStop(1, dark(0.22));
    ctx.fillStyle = bg; ctx.fillRect(0, 0, W, H);
    const font = getComputedStyle(document.body).fontFamily || "system-ui, sans-serif";
    // Pochette
    const S = 168, px = 90, py = 96;
    ctx.save();
    ctx.beginPath(); ctx.roundRect(px, py, S, S, 26); ctx.clip();
    if (cover) ctx.drawImage(cover, px, py, S, S); else { ctx.fillStyle = dark(0.5); ctx.fillRect(px, py, S, S); }
    ctx.restore();
    ctx.fillStyle = "#fff"; ctx.textBaseline = "alphabetic";
    ctx.font = `700 44px ${font}`; ctx.fillText(fit(ctx, t.title, 700), px + S + 40, py + 78);
    ctx.fillStyle = "rgba(255,255,255,.72)"; ctx.font = `500 34px ${font}`; ctx.fillText(fit(ctx, artistsText(t), 700), px + S + 40, py + 128);
    // Extrait : la plus grande taille qui tient dans le cadre
    const box = { x: px, y: 380, w: W - 2 * px, h: 700 };
    let size = 92, lines = [];
    for (; size >= 40; size -= 4) {
      ctx.font = `700 ${size}px ${font}`;
      lines = wrapText(ctx, text, box.w);
      if (lines.length * size * 1.22 <= box.h) break;
    }
    ctx.fillStyle = "#fff";
    const total = lines.length * size * 1.22;
    let y = box.y + (box.h - total) / 2 + size;
    for (const l of lines) { ctx.fillText(l, box.x, y); y += size * 1.22; }
    // Signature
    ctx.fillStyle = "rgba(255,255,255,.6)"; ctx.font = `600 32px ${font}`;
    ctx.fillText("Sona · trysona.fr", px, H - 90);
    return canvas;
  }

  function fit(ctx, text, max) {
    if (ctx.measureText(text).width <= max) return text;
    let s = text;
    while (s.length > 1 && ctx.measureText(`${s}…`).width > max) s = s.slice(0, -1);
    return `${s}…`;
  }

  return { draw, loadCover, W, H };
})();

async function lyricsShareSheet() {
  const t = state.queue[state.index];
  const ly = state.lyrics;
  if (!t || !ly?.lines?.length) { toast("Pas de paroles à partager"); return; }
  const rows = ly.lines.map((l, i) => ({ i, text: l.text })).filter((r) => r.text);
  const now = ly.synced ? lyricsActiveIndex(ly.lines, lyricsClock()) : -1;
  const first = Math.max(0, rows.findIndex((r) => r.i >= now));
  const picked = new Set(rows.slice(first, first + 3).map((r) => r.i));
  const MAX = 6;
  const cover = await LyricsCard.loadCover(t.cover_url ? big(t.cover_url, 300) : "");
  const wrap = openSheet(`<h2 class="sheet-title">Partager un extrait</h2>
    <canvas class="lyr-card" aria-label="Aperçu de la carte"></canvas>
    <p class="muted small-note">Choisis jusqu'à ${MAX} lignes. L'image est faite sur cet appareil.</p>
    <div class="lyr-pick" role="group" aria-label="Lignes à inclure">${rows.map((r) => `<button class="lyr-pick-row ${picked.has(r.i) ? "on" : ""}" data-pick="${r.i}" aria-pressed="${picked.has(r.i)}">${esc(r.text)}</button>`).join("")}</div>
    <div class="share-result"><button class="btn wide" data-card-share>${icons.share} Partager</button><button class="btn wide ghost" data-card-save>${icons.download} Enregistrer l'image</button></div>`, { cls: "lyr-share" });
  const canvas = $(".lyr-card", wrap);
  const text = () => rows.filter((r) => picked.has(r.i)).map((r) => r.text).join("\n");
  const redraw = () => LyricsCard.draw(canvas, t, text() || "…", cover);
  redraw();
  wrap.addEventListener("click", async (e) => {
    const row = e.target.closest("[data-pick]");
    if (row) {
      const i = +row.dataset.pick;
      if (picked.has(i)) { if (picked.size > 1) picked.delete(i); }
      else if (picked.size < MAX) picked.add(i);
      else { toast(`${MAX} lignes au plus`); return; }
      $$("[data-pick]", wrap).forEach((b) => { const on = picked.has(+b.dataset.pick); b.classList.toggle("on", on); b.setAttribute("aria-pressed", String(on)); });
      redraw();
      return;
    }
    const share = e.target.closest("[data-card-share]"), save = e.target.closest("[data-card-save]");
    if (!share && !save) return;
    const blob = await new Promise((res) => canvas.toBlob(res, "image/png"));
    if (!blob) { toast("Image impossible à créer"); return; }
    const name = `${t.artist} - ${t.title}.png`.replace(/[\\/:*?"<>|]/g, "");
    const file = new File([blob], name, { type: "image/png" });
    if (share && navigator.canShare?.({ files: [file] })) {
      try { await navigator.share({ files: [file], title: t.title }); } catch { /* annulé */ }
      return;
    }
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob); a.download = name; document.body.append(a); a.click(); a.remove();
    setTimeout(() => URL.revokeObjectURL(a.href), 4000);
    toast("Image enregistrée");
  });
}

// ── Recherche manuelle ────────────────────────────────────────────────────────────────────────────────
function lyricsManualSheet() {
  const t = state.queue[state.index];
  if (!t) return;
  const wrap = openSheet(`<h2 class="sheet-title">Chercher les paroles</h2>
    <p class="muted">Essaie avec le titre ou l'artiste tels qu'ils sont écrits ailleurs (sans « feat. », sans « Remix »…).</p>
    <form class="lyr-manual"><label>Titre<input name="title" value="${esc(t.title)}" autocomplete="off"></label>
    <label>Artiste<input name="artist" value="${esc(t.artist)}" autocomplete="off"></label>
    <button class="btn wide" type="submit">Chercher</button><p class="muted small-note" role="status" id="lyr-manual-msg"></p></form>`);
  const form = $("form", wrap);
  form.onsubmit = async (e) => {
    e.preventDefault();
    const msg = $("#lyr-manual-msg", wrap);
    const q = new URLSearchParams({ title: form.title.value.trim(), artist: form.artist.value.trim() });
    if (!q.get("title")) return;
    msg.textContent = "Recherche…";
    try {
      const ly = await api(`/lyrics?${q}`);
      if (!ly?.lines?.length) { msg.textContent = ly?.instrumental ? "Ce titre est instrumental." : "Rien trouvé."; return; }
      if (!sameTrack(t, state.queue[state.index])) { wrap.close?.(); return; }
      lyricsCachePut(t, ly);
      applyLyrics(ly);
      wrap.close?.();
      toast("Paroles trouvées");
    } catch (err) { msg.textContent = err.status === 404 ? "Rien trouvé." : "Recherche impossible pour le moment."; }
  };
  setTimeout(() => form.title.select(), 200);
}
