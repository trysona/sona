// Ce que le site fournit d'habitude (état, <audio>, analyseur…), remplacé par ce que l'app
// Rust envoie : voir `host.set` / `host.tick`. Chargé AVANT vendor.js.
const desktop = {};
const store = {
  get(k) { try { return localStorage.getItem(k); } catch { return null; } },
  set(k, v) { try { v == null ? localStorage.removeItem(k) : localStorage.setItem(k, v); } catch {} },
};
const state = { queue: [], index: 0, npOpen: true, npTab: "lyrics", lyrics: null, lastLyric: -1, scrollLine: -1, lyrFree: false,
  liked: new Set(), shuffle: false, repeat: false, drawer: null, station: null, name: "" };
const look = { lyrAuto: true, lyrBlur: true, lyrOffset: 0 };
const sing = { on: false, ctx: null };
const listeners = {};
// Un faux <audio> : l'horloge vient de Rust (position réelle du lecteur de Windows).
const audio = {
  paused: true, currentTime: 0, duration: 0, seeking: false, readyState: 4, playbackRate: 1, muted: false,
  addEventListener(n, f) { (listeners[n] ||= []).push(f); },
  play() { send({ cmd: "toggle" }); },
};
const fire = (n) => (listeners[n] || []).forEach((f) => f());
// Les basses (kicks) arrivent de Rust ; le reste du spectre est dessiné d'après elles.
const sound = {
  ctx: { state: "running" }, reactiveBg: true, pulse: 0,
  analyser: {
    getByteFrequencyData(bins) {
      const p = sound.pulse, t = performance.now() / 1000;
      for (let i = 0; i < bins.length; i++) {
        const fall = Math.exp(-i / 38);
        const wob = 0.72 + 0.28 * Math.sin(t * (2 + (i % 7) * 0.9) + i);
        bins[i] = Math.min(255, 255 * (0.04 * fall + p * fall * wob));
      }
    },
  },
};
const send = (m) => { try { window.ipc.postMessage(JSON.stringify(m)); } catch { window.__sent = (window.__sent || []).concat([m]); } };
const toast = () => {};
const playAt = (i) => send({ cmd: "playAt", index: i + (state.base || 0) });
const isMobile = () => false;
const panelBox = () => $("#np-right");
const panelTab = () => state.npTab;
const tagHtml = () => "";
const artistHtml = (t) => esc(t.artist);
const albumHtml = (t) => esc(t.album);
const grip = () => `<div class="grip" data-drag aria-hidden="true"></div>`;
