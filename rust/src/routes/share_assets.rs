//! Textes de la page publique de partage, extraits tels quels de `app/api/routers/share.py` (feuille de style, script du lecteur d'extraits).

pub const STYLE: &str = r####"
:root { color-scheme: dark; --fg: #f5f5f7; --muted: rgba(245,245,247,.62); --faint: rgba(245,245,247,.38); --fill: rgba(255,255,255,.08); --line: rgba(255,255,255,.09); }
* { box-sizing: border-box; }
html, body { margin: 0; background: #050507; color: var(--fg); font: 16px/1.4 -apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif; -webkit-font-smoothing: antialiased; }
.bg { position: fixed; inset: -20%; background-size: cover; background-position: center; filter: blur(80px) saturate(1.6) brightness(.55); transform: scale(1.1); z-index: 0; }
.bg::after { content: ""; position: absolute; inset: 0; background: linear-gradient(180deg, rgba(0,0,0,.15), rgba(0,0,0,.65)); }
main { position: relative; z-index: 1; max-width: 560px; margin: 0 auto; padding: 48px 16px 40px; display: flex; flex-direction: column; align-items: center; text-align: center; }
.cover { width: min(300px, 78vw); aspect-ratio: 1; border-radius: 14px; object-fit: cover; background: var(--fill); box-shadow: 0 30px 80px rgba(0,0,0,.55), 0 2px 8px rgba(0,0,0,.4); }
.kind { margin-top: 26px; font-size: 12px; font-weight: 700; letter-spacing: .12em; text-transform: uppercase; color: var(--muted); }
h1 { margin: 6px 0 4px; font-size: clamp(26px, 6vw, 34px); line-height: 1.1; letter-spacing: -.02em; font-weight: 800; }
.sub { color: var(--muted); font-size: 17px; }
.play { margin-top: 26px; display: inline-flex; align-items: center; gap: 12px; padding: 0 22px 0 8px; height: 56px; border: 0; border-radius: 999px; background: #fff; color: #000; font: inherit; font-weight: 700; cursor: pointer; }
.play svg { width: 40px; height: 40px; }
.play .ring { transition: stroke-dashoffset .2s linear; }
.play[disabled] { opacity: .5; cursor: default; }
.note { margin-top: 10px; font-size: 13px; color: var(--faint); }
.cta { margin-top: 28px; display: grid; gap: 10px; width: 100%; }
.btn { display: flex; align-items: center; justify-content: center; gap: 10px; height: 50px; border-radius: 14px; background: var(--fill); color: var(--fg); text-decoration: none; font-weight: 600; backdrop-filter: blur(20px); -webkit-backdrop-filter: blur(20px); }
.btn.primary { background: rgba(255,255,255,.92); color: #000; }
.btn:hover { filter: brightness(1.12); }
ol { list-style: none; margin: 30px 0 0; padding: 0; width: 100%; text-align: left; border-top: 1px solid var(--line); }
li { display: grid; grid-template-columns: 28px 1fr auto 36px; align-items: center; gap: 10px; padding: 9px 4px; border-bottom: 1px solid var(--line); }
li .n { color: var(--faint); font-variant-numeric: tabular-nums; text-align: right; font-size: 14px; }
li b { display: block; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
li span { display: block; color: var(--muted); font-size: 14px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
li .d { color: var(--faint); font-size: 13px; font-variant-numeric: tabular-nums; }
li button { width: 34px; height: 34px; border-radius: 50%; border: 0; background: var(--fill); color: var(--fg); cursor: pointer; display: grid; place-items: center; }
li button svg { width: 14px; height: 14px; }
li.on b { color: #fff; } li.on button { background: #fff; color: #000; }
.more { margin-top: 12px; color: var(--faint); font-size: 14px; }
footer { margin-top: 40px; color: var(--faint); font-size: 12.5px; max-width: 420px; }
footer b { color: var(--muted); }
.logo { display: inline-flex; align-items: center; gap: 8px; font-weight: 800; color: var(--muted); letter-spacing: -.01em; margin-bottom: 8px; }
.logo i { width: 22px; height: 22px; border-radius: 6px; background: #000; font-style: normal; display: grid; place-items: center; }
.logo i svg { width: 74%; height: 74%; }
@media (prefers-reduced-motion: reduce) { .play .ring { transition: none; } }
"####;

pub const SCRIPT: &str = r####"
(() => {
  const audio = new Audio();
  audio.preload = "none";
  const main = document.querySelector("[data-main]");
  const ring = main && main.querySelector(".ring");
  const label = main && main.querySelector("[data-label]");
  const rows = [...document.querySelectorAll("li[data-i]")];
  let current = null;
  const PLAY = '<path d="M8 5.5v13l10.5-6.5z" fill="currentColor"/>';
  const PAUSE = '<path d="M7 5h3.5v14H7zM13.5 5H17v14h-3.5z" fill="currentColor"/>';
  const icon = (el, on) => { const s = el && el.querySelector("[data-icon]"); if (s) s.innerHTML = on ? PAUSE : PLAY; };
  function stop() {
    audio.pause();
    rows.forEach((r) => { r.classList.remove("on"); icon(r, false); });
    icon(main, false);
    if (label) label.textContent = main.dataset.idle;
    if (ring) ring.style.strokeDashoffset = 113;
    current = null;
  }
  function play(i) {
    if (current === i && !audio.paused) return stop();
    stop();
    current = i;
    audio.src = location.pathname.replace(/\/$/, "") + "/preview/" + i;
    audio.play().catch(() => { stop(); if (label) label.textContent = "Extrait indisponible"; });
    const row = rows.find((r) => Number(r.dataset.i) === i);
    if (row) { row.classList.add("on"); icon(row, true); }
    icon(main, true);
    if (label) label.textContent = "Extrait en lecture";
  }
  audio.addEventListener("timeupdate", () => {
    if (!ring || !audio.duration) return;
    ring.style.strokeDashoffset = 113 * (1 - audio.currentTime / audio.duration);
  });
  audio.addEventListener("ended", stop);
  audio.addEventListener("error", () => { if (current !== null) { stop(); if (label) label.textContent = "Extrait indisponible"; } });
  if (main) main.addEventListener("click", () => play(Number(main.dataset.i || 0)));
  rows.forEach((r) => r.querySelector("button").addEventListener("click", () => play(Number(r.dataset.i))));
})();
"####;

pub const PLAY_ICON: &str = r####"<svg viewBox="0 0 24 24" aria-hidden="true" data-icon><path d="M8 5.5v13l10.5-6.5z" fill="currentColor"/></svg>"####;

