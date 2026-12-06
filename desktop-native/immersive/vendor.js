// GÉNÉRÉ par assemble.mjs depuis web/app.js : ne pas modifier à la main.

const $ = (sel, el = document) => el.querySelector(sel);
const $$ = (sel, el = document) => [...el.querySelectorAll(sel)];
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const fmt = (s) => { s = Math.max(0, Math.floor(s || 0)); return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`; };

const ic = (d, vb = "0 0 24 24") => `<svg class="icon" viewBox="${vb}" aria-hidden="true"><path d="${d}"/></svg>`;
const il = (d) => `<svg class="icon line" viewBox="0 0 24 24" aria-hidden="true"><path d="${d}"/></svg>`;
const icons = {
  flame: il("M12 22a7 7 0 0 0 7-7c0-5-4-8-6-13-1 3-1 5-3 7-1-1-1.5-2-1.5-3C6.5 8 5 11.5 5 15a7 7 0 0 0 7 7zm0 0a3 3 0 0 0 3-3c0-2-2-3.5-3-5-1 1.5-3 3-3 5a3 3 0 0 0 3 3z"),
  laugh: il("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM7 13h10a5 5 0 0 1-10 0zM8 9.5l1.5-1 1.5 1M13 9.5l1.5-1 1.5 1"),
  loveFace: il("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM8 15c2.5 2.5 5.5 2.5 8 0M8.5 11 6.8 9.3a1.2 1.2 0 0 1 1.7-1.6 1.2 1.2 0 0 1 1.7 1.6zM15.5 11l-1.7-1.7a1.2 1.2 0 0 1 1.7-1.6 1.2 1.2 0 0 1 1.7 1.6z"),
  tear: il("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM8.5 15c2-1.5 5-1.5 7 0M9 9h.01M15 9h.01M17 11.5c1 1.3 1.5 2 1.5 2.8a1.5 1.5 0 0 1-3 0c0-.8.5-1.5 1.5-2.8z"),
  zap: il("M13 2 3 14h9l-1 8 10-12h-9z"),
  thumb: il("M7 10v12M15 5.9 14 10h5.8a2 2 0 0 1 1.9 2.6l-2.3 8A2 2 0 0 1 17.5 22H4a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2h2.8a2 2 0 0 0 1.8-1.1L12 2a3.1 3.1 0 0 1 3 3.9z"),
  hand: il("M18 11V6a2 2 0 0 0-4 0v5M14 10V4a2 2 0 0 0-4 0v6M10 10.5V6a2 2 0 0 0-4 0v8M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.9-6-2.3l-3.6-3.6a2 2 0 0 1 2.8-2.8L7 15"),
  party: il("M4 21 9 9l7 7zM14 8c0-2 1-3 3-3M17 12c1.5-1 3-1 4 0M12 5V3M19 8h.01M21 4h.01M10 3h.01"),
  sun: il("M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"),
  sunrise: il("M12 2v6M8 6l4-4 4 4M4.9 10.9l1.4 1.4M2 18h2M20 18h2M17.7 12.3l1.4-1.4M22 22H2M16 18a4 4 0 0 0-8 0"),
  cloud: il("M17.5 19a4.5 4.5 0 0 0 .4-9A6 6 0 0 0 6.3 8.6 5.2 5.2 0 0 0 7 19z"),
  rain: il("M17.5 15a4.5 4.5 0 0 0 .4-9 6 6 0 0 0-11.6-1.4A5.2 5.2 0 0 0 7 15zM8 19v2M12 18v4M16 19v2"),
  snow: il("M12 2v20M3.3 7l17.4 10M20.7 7 3.3 17M9.5 3.5 12 6l2.5-2.5M9.5 20.5 12 18l2.5 2.5"),
  glasses: il("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM6 9h5v1a2.5 2.5 0 0 1-5 0zM13 9h5v1a2.5 2.5 0 0 1-5 0zM11 9h2M8.5 16c2 1.5 5 1.5 7 0"),
  compass: il("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM16 8l-2 6-6 2 2-6z"),
  palette: il("M12 2a10 10 0 0 0 0 20c1.1 0 1.8-.8 1.8-1.8 0-.5-.2-.9-.5-1.2-.3-.3-.4-.7-.4-1.2 0-1 .8-1.8 1.8-1.8H17a5 5 0 0 0 5-5c0-5-4.5-9-10-9zM7 11.5h.01M9.5 7.5h.01M14.5 7.5h.01M17.5 11h.01"),
  crown: il("M3 7l4 4 5-7 5 7 4-4-2 12H5zM5 22h14"),
  medal: il("M12 9a6 6 0 1 0 0 12 6 6 0 0 0 0-12zM8.5 10 6 2h4l2 5 2-5h4l-2.5 8"),
  clock: il("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM12 6v6l4 2"),
  pin: il("M20 10c0 6-8 12-8 12s-8-6-8-12a8 8 0 0 1 16 0zM12 7a3 3 0 1 0 0 6 3 3 0 0 0 0-6z"),
  link: il("M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7L11.8 5.2M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7"),
  warning: il("M12 3 2 20h20zM12 10v4M12 17h.01"),
  ban: il("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM4.9 4.9l14.2 14.2"),
  expand: il("M8 3H3v5M16 3h5v5M8 21H3v-5M16 21h5v-5"),
  up: il("M6 15l6-6 6 6"),
  play: ic("M7 4.8v14.4c0 .8.9 1.3 1.6.9l11.2-7.2c.6-.4.6-1.4 0-1.8L8.6 3.9C7.9 3.5 7 4 7 4.8z"),
  pause: ic("M7 4h3.2c.4 0 .8.4.8.8v14.4c0 .4-.4.8-.8.8H7c-.4 0-.8-.4-.8-.8V4.8c0-.4.4-.8.8-.8zm6.8 0H17c.4 0 .8.4.8.8v14.4c0 .4-.4.8-.8.8h-3.2c-.4 0-.8-.4-.8-.8V4.8c0-.4.4-.8.8-.8z"),
  next: ic("M3 6.3v11.4c0 .7.8 1.1 1.4.7l8.1-5.7c.5-.4.5-1.1 0-1.4L4.4 5.6C3.8 5.2 3 5.6 3 6.3zm9.5 0v11.4c0 .7.8 1.1 1.4.7l8.1-5.7c.5-.4.5-1.1 0-1.4l-8.1-5.7c-.6-.4-1.4 0-1.4.7z"),
  prev: ic("M21 17.7V6.3c0-.7-.8-1.1-1.4-.7l-8.1 5.7c-.5.4-.5 1.1 0 1.4l8.1 5.7c.6.4 1.4 0 1.4-.7zm-9.5 0V6.3c0-.7-.8-1.1-1.4-.7L2 11.3c-.5.4-.5 1.1 0 1.4l8.1 5.7c.6.4 1.4 0 1.4-.7z"),
  shuffle: ic("M17.3 4.3a1 1 0 0 1 1.4 0l2.5 2.5a1 1 0 0 1 0 1.4l-2.5 2.5a1 1 0 1 1-1.4-1.4l.8-.8h-1.6c-1.2 0-2.3.6-3 1.6l-3.8 5.6A5.6 5.6 0 0 1 5 18.3H3a1 1 0 1 1 0-2h2c1.2 0 2.3-.6 3-1.6l3.8-5.6a5.6 5.6 0 0 1 4.7-2.6h1.6l-.8-.8a1 1 0 0 1 0-1.4zM3 7.5h2c1.9 0 3.6.9 4.7 2.4l-1.2 1.8-.5-.7a3.6 3.6 0 0 0-3-1.5H3a1 1 0 1 1 0-2zm10.3 7.1 1.2-1.8.5.7c.7 1 1.8 1.6 3 1.6h.1l-.8-.8a1 1 0 1 1 1.4-1.4l2.5 2.5a1 1 0 0 1 0 1.4l-2.5 2.5a1 1 0 1 1-1.4-1.4l.8-.8h-.1a5.6 5.6 0 0 1-4.7-2.5z"),
  repeat: ic("M17.3 2.3a1 1 0 0 1 1.4 0l2.5 2.5a1 1 0 0 1 0 1.4l-2.5 2.5a1 1 0 1 1-1.4-1.4l.8-.8H7a3 3 0 0 0-3 3v1a1 1 0 1 1-2 0v-1a5 5 0 0 1 5-5h11.1l-.8-.8a1 1 0 0 1 0-1.4zM21 11.5a1 1 0 0 1 1 1v1a5 5 0 0 1-5 5H5.9l.8.8a1 1 0 1 1-1.4 1.4l-2.5-2.5a1 1 0 0 1 0-1.4l2.5-2.5a1 1 0 1 1 1.4 1.4l-.8.8H17a3 3 0 0 0 3-3v-1a1 1 0 0 1 1-1z"),
  search: ic("M10.5 3a7.5 7.5 0 0 1 6 12l4.3 4.3a1 1 0 0 1-1.4 1.4L15 16.5A7.5 7.5 0 1 1 10.5 3zm0 2a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11z"),
  listen: ic("M12 2a10 10 0 1 1 0 20 10 10 0 0 1 0-20zm-1.8 6.3c-.5-.3-1.2 0-1.2.7v6c0 .7.7 1 1.2.7l5-3c.5-.3.5-1.1 0-1.4z"),
  browse: ic("M4 3h6a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zm10 0h6a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1h-6a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM4 13h6a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-6a1 1 0 0 1 1-1zm10 0h6a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1h-6a1 1 0 0 1-1-1v-6a1 1 0 0 1 1-1z"),
  disc: ic("M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM12 9a3 3 0 1 1 0 6 3 3 0 0 1 0-6z"),
  note: ic("M19 3.2v11.3a3.5 3.5 0 1 1-2-3.2V7.4L10 9v7.5a3.5 3.5 0 1 1-2-3.2V6.2c0-.5.3-.9.8-1l9-2c.6-.1 1.2.3 1.2 1z"),
  list: ic("M4 5h12a1 1 0 1 1 0 2H4a1 1 0 0 1 0-2zm0 6h12a1 1 0 1 1 0 2H4a1 1 0 1 1 0-2zm0 6h7a1 1 0 1 1 0 2H4a1 1 0 1 1 0-2zm15-4.5v4.1a2.4 2.4 0 1 1-1.5-2.2V11c0-.4.3-.8.7-.8l2.5-.6a.8.8 0 0 1 .3 1.5z"),
  heart: ic("M12 20.3c-.3 0-.6-.1-.8-.3C5.3 14.9 2.5 12 2.5 8.5A4.8 4.8 0 0 1 7.3 3.6c1.9 0 3.5 1 4.7 2.6 1.2-1.6 2.8-2.6 4.7-2.6a4.8 4.8 0 0 1 4.8 4.9c0 3.5-2.8 6.4-8.7 11.5-.2.2-.5.3-.8.3zM7.3 5.6A2.8 2.8 0 0 0 4.5 8.5c0 2.5 2.3 5 7.5 9.4 5.2-4.4 7.5-6.9 7.5-9.4a2.8 2.8 0 0 0-2.8-2.9c-1.5 0-2.7 1-3.8 2.8a1 1 0 0 1-1.8 0c-1.1-1.8-2.3-2.8-3.8-2.8z"),
  heartFill: ic("M12 20.3c-.3 0-.6-.1-.8-.3C5.3 14.9 2.5 12 2.5 8.5A4.8 4.8 0 0 1 7.3 3.6c1.9 0 3.5 1 4.7 2.6 1.2-1.6 2.8-2.6 4.7-2.6a4.8 4.8 0 0 1 4.8 4.9c0 3.5-2.8 6.4-8.7 11.5-.2.2-.5.3-.8.3z"),
  quote: ic("M5 3h14a3 3 0 0 1 3 3v9a3 3 0 0 1-3 3h-6.6l-4.8 3.6A1 1 0 0 1 6 20.8V18H5a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3zm2.5 5a1 1 0 1 0 0 2h9a1 1 0 1 0 0-2zm0 4a1 1 0 1 0 0 2h6a1 1 0 1 0 0-2z"),
  queue: ic("M3 5h13a1 1 0 1 1 0 2H3a1 1 0 0 1 0-2zm0 6h13a1 1 0 1 1 0 2H3a1 1 0 1 1 0-2zm0 6h9a1 1 0 1 1 0 2H3a1 1 0 1 1 0-2zm15-2.4v-3.2c0-.6.7-1 1.2-.6l2.4 1.6c.5.3.5 1 0 1.3l-2.4 1.6c-.5.3-1.2-.1-1.2-.7z"),
  down: ic("M5.3 8.8a1 1 0 0 1 1.4 0L12 14l5.3-5.2a1 1 0 1 1 1.4 1.4l-6 6a1 1 0 0 1-1.4 0l-6-6a1 1 0 0 1 0-1.4z"),
  left: ic("M15.2 5.3a1 1 0 0 1 0 1.4L10 12l5.2 5.3a1 1 0 1 1-1.4 1.4l-6-6a1 1 0 0 1 0-1.4l6-6a1 1 0 0 1 1.4 0z"),
  right: ic("M8.8 5.3a1 1 0 0 1 1.4 0l6 6a1 1 0 0 1 0 1.4l-6 6a1 1 0 1 1-1.4-1.4L14 12 8.8 6.7a1 1 0 0 1 0-1.4z"),
  speaker: ic("M11 4.5v15c0 .8-.9 1.2-1.5.7L5.3 16.5H3a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1h2.3l4.2-3.7c.6-.5 1.5-.1 1.5.7zm4.6 2.8a1 1 0 0 1 1.4 0 6.6 6.6 0 0 1 0 9.4 1 1 0 1 1-1.4-1.4 4.6 4.6 0 0 0 0-6.6 1 1 0 0 1 0-1.4z"),
  sparkles: ic("M10 2c.4 0 .8.3.9.7l1 3.4a5 5 0 0 0 3.3 3.3l3.4 1a1 1 0 0 1 0 1.9l-3.4 1a5 5 0 0 0-3.3 3.3l-1 3.4a1 1 0 0 1-1.9 0l-1-3.4a5 5 0 0 0-3.3-3.3l-3.4-1a1 1 0 0 1 0-1.9l3.4-1A5 5 0 0 0 8.1 6.1l1-3.4c.1-.4.5-.7.9-.7zm8 12c.3 0 .5.2.6.4l.4 1.3c.2.6.6 1 1.2 1.2l1.3.4a.6.6 0 0 1 0 1.2l-1.3.4c-.6.2-1 .6-1.2 1.2l-.4 1.3a.6.6 0 0 1-1.2 0l-.4-1.3c-.2-.6-.6-1-1.2-1.2l-1.3-.4a.6.6 0 0 1 0-1.2l1.3-.4c.6-.2 1-.6 1.2-1.2l.4-1.3c.1-.2.3-.4.6-.4z"),
  plus: ic("M12 4a1 1 0 0 1 1 1v6h6a1 1 0 1 1 0 2h-6v6a1 1 0 1 1-2 0v-6H5a1 1 0 1 1 0-2h6V5a1 1 0 0 1 1-1z"),
  nextUp: ic("M4 6h11a1 1 0 1 1 0 2H4a1 1 0 0 1 0-2zm0 5h11a1 1 0 1 1 0 2H4a1 1 0 1 1 0-2zm0 5h7a1 1 0 1 1 0 2H4a1 1 0 1 1 0-2zm13.5-1.5V12a1 1 0 1 1 2 0v2.5H22a1 1 0 1 1 0 2h-2.5V19a1 1 0 1 1-2 0v-2.5H15a1 1 0 1 1 0-2z"),
  devices: ic("M4 5a2 2 0 0 1 2-2h11a2 2 0 0 1 2 2v2h-2V5H6v9h7v2H3.5a1 1 0 0 1 0-2H4zm11 4a2 2 0 0 1 2-2h3a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-3a2 2 0 0 1-2-2zm2 0v9h3V9zm1.5 7a.8.8 0 1 1 0 1.6.8.8 0 0 1 0-1.6z"),
  phone: ic("M8 2h8a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2zm0 2v16h8V4zm4 13a1 1 0 1 1 0 2 1 1 0 0 1 0-2z"),
  laptop: ic("M5 5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v9H5zm2 0v7h10V5zM2 16h20v1a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2z"),
  mic: ic("M12 2a3.5 3.5 0 0 1 3.5 3.5v6a3.5 3.5 0 0 1-7 0v-6A3.5 3.5 0 0 1 12 2zm0 2a1.5 1.5 0 0 0-1.5 1.5v6a1.5 1.5 0 0 0 3 0v-6A1.5 1.5 0 0 0 12 4zM6 10.5a1 1 0 0 1 1 1 5 5 0 0 0 10 0 1 1 0 1 1 2 0 7 7 0 0 1-6 6.9V21a1 1 0 1 1-2 0v-2.6a7 7 0 0 1-6-6.9 1 1 0 0 1 1-1z"),
  pulse: ic("M3 12h3.2l2.3-6.2c.3-.9 1.6-.9 1.9 0l3.6 11.7 2.2-5c.2-.3.5-.5.9-.5H21a1 1 0 1 1 0 2h-3.1l-2.9 6.4c-.4.8-1.6.8-1.9-.1L9.5 8.9 7.9 13.3c-.1.4-.5.7-.9.7H3a1 1 0 1 1 0-2z"),
  more: ic("M5 10.3a1.7 1.7 0 1 1 0 3.4 1.7 1.7 0 0 1 0-3.4zm7 0a1.7 1.7 0 1 1 0 3.4 1.7 1.7 0 0 1 0-3.4zm7 0a1.7 1.7 0 1 1 0 3.4 1.7 1.7 0 0 1 0-3.4z"),
  gear: ic("M19.14 12.94c.04-.3.06-.61.06-.94 0-.32-.02-.64-.07-.94l2.03-1.58c.18-.14.23-.41.12-.61l-1.92-3.32c-.12-.22-.37-.29-.59-.22l-2.39.96c-.5-.38-1.03-.7-1.62-.94l-.36-2.54c-.04-.24-.24-.41-.48-.41h-3.84c-.24 0-.43.17-.47.41l-.36 2.54c-.59.24-1.13.57-1.62.94l-2.39-.96c-.22-.08-.47 0-.59.22L2.74 8.87c-.12.21-.08.47.12.61l2.03 1.58c-.05.3-.09.63-.09.94s.02.64.07.94l-2.03 1.58c-.18.14-.23.41-.12.61l1.92 3.32c.12.22.37.29.59.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.05.24.24.41.48.41h3.84c.24 0 .44-.17.47-.41l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.08.47 0 .59-.22l1.92-3.32c.12-.22.07-.47-.12-.61l-2.01-1.58zM12 15.6c-1.98 0-3.6-1.62-3.6-3.6s1.62-3.6 3.6-3.6 3.6 1.62 3.6 3.6-1.62 3.6-3.6 3.6z"),
  friends: ic("M16 11c1.66 0 2.99-1.34 2.99-3S17.66 5 16 5c-1.66 0-3 1.34-3 3s1.34 3 3 3zm-8 0c1.66 0 2.99-1.34 2.99-3S9.66 5 8 5C6.34 5 5 6.34 5 8s1.34 3 3 3zm0 2c-2.33 0-7 1.17-7 3.5V19h14v-2.5c0-2.33-4.67-3.5-7-3.5zm8 0c-.29 0-.62.02-.97.05 1.16.84 1.97 1.97 1.97 3.45V19h6v-2.5c0-2.33-4.67-3.5-7-3.5z"),
  stats: ic("M4 13h3a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-6a1 1 0 0 1 1-1zm6.5-9h3a1 1 0 0 1 1 1v15a1 1 0 0 1-1 1h-3a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM17 9h3a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1h-3a1 1 0 0 1-1-1V10a1 1 0 0 1 1-1z"),
  library: ic("M6 2h12a1 1 0 0 1 0 2H6a1 1 0 0 1 0-2zM4 5.5h16a1 1 0 0 1 0 2H4a1 1 0 0 1 0-2zM4.5 9h15A2.5 2.5 0 0 1 22 11.5v8a2.5 2.5 0 0 1-2.5 2.5h-15A2.5 2.5 0 0 1 2 19.5v-8A2.5 2.5 0 0 1 4.5 9z"),
  close: ic("M6.7 5.3 12 10.6l5.3-5.3a1 1 0 1 1 1.4 1.4L13.4 12l5.3 5.3a1 1 0 0 1-1.4 1.4L12 13.4l-5.3 5.3a1 1 0 0 1-1.4-1.4l5.3-5.3-5.3-5.3a1 1 0 0 1 1.4-1.4z"),
  share: ic("M12 2.6a1 1 0 0 1 .7.3l3.5 3.5a1 1 0 1 1-1.4 1.4L13 6v8a1 1 0 1 1-2 0V6L9.2 7.8a1 1 0 1 1-1.4-1.4l3.5-3.5a1 1 0 0 1 .7-.3zM6 10h1.5a1 1 0 1 1 0 2H6v8h12v-8h-1.5a1 1 0 1 1 0-2H18a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2z"),
  radio: ic("M12 10a2 2 0 1 1 0 4 2 2 0 0 1 0-4zM7.8 7.8a1 1 0 0 1 0 1.4 4 4 0 0 0 0 5.6 1 1 0 1 1-1.4 1.4 6 6 0 0 1 0-8.4 1 1 0 0 1 1.4 0zm8.4 0a1 1 0 0 1 1.4 0 6 6 0 0 1 0 8.4 1 1 0 1 1-1.4-1.4 4 4 0 0 0 0-5.6 1 1 0 0 1 0-1.4zM5 5a1 1 0 0 1 0 1.4 8 8 0 0 0 0 11.2A1 1 0 1 1 3.6 19a10 10 0 0 1 0-14A1 1 0 0 1 5 5zm14 0a1 1 0 0 1 1.4 0 10 10 0 0 1 0 14 1 1 0 0 1-1.4-1.4 8 8 0 0 0 0-11.2A1 1 0 0 1 19 5z"),
  calendar: ic("M7 2a1 1 0 0 1 1 1v1h8V3a1 1 0 1 1 2 0v1h1a3 3 0 0 1 3 3v12a3 3 0 0 1-3 3H5a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3h1V3a1 1 0 0 1 1-1zM4 10v9a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-9z"),
  trophy: ic("M7 3h10a1 1 0 0 1 1 1v1h2a1 1 0 0 1 1 1v2a4 4 0 0 1-3.8 4 6 6 0 0 1-4.2 3.9V18h3a1 1 0 1 1 0 2H8a1 1 0 1 1 0-2h3v-2.1A6 6 0 0 1 6.8 12 4 4 0 0 1 3 8V6a1 1 0 0 1 1-1h2V4a1 1 0 0 1 1-1zM5 7v1a2 2 0 0 0 1.1 1.8A6 6 0 0 1 6 9V7zm13 0v2c0 .3 0 .5-.1.8A2 2 0 0 0 19 8V7z"),
  headphones: ic("M12 3a9 9 0 0 1 9 9v5.5a3.5 3.5 0 0 1-3.5 3.5H16a1 1 0 0 1-1-1v-6a1 1 0 0 1 1-1h3v-.9a7 7 0 0 0-14 0v.9h3a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H6.5A3.5 3.5 0 0 1 3 17.5V12a9 9 0 0 1 9-9z"),
  headset: ic("M20 6H4a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h4.6a2 2 0 0 0 1.8-1.1l.4-.9h2.4l.4.9a2 2 0 0 0 1.8 1.1H20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2zm0 10h-4.2l-.6-1.2a2 2 0 0 0-1.8-1.1h-2.8a2 2 0 0 0-1.8 1.1L8.2 16H4V8h16v8z"),
  tv: ic("M4 4h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-7v1h3a1 1 0 1 1 0 2H8a1 1 0 1 1 0-2h3v-1H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zm0 2v10h16V6z"),
  moon: ic("M12.3 2.1a1 1 0 0 1 .3 1.1 7 7 0 0 0 8.2 9.1 1 1 0 0 1 1.2 1.3A10 10 0 1 1 11.2 2a1 1 0 0 1 1.1.1z"),
  flag: ic("M5 2a1 1 0 0 1 1 1v.3C7.2 2.8 8.5 2.5 10 2.9c1.4.4 2.4 1.1 3.6 1.4 1.3.3 2.8.2 4.9-.8A1 1 0 0 1 20 4.4v9.2a1 1 0 0 1-.6.9c-2.6 1.2-4.6 1.4-6.3 1-1.4-.4-2.4-1.1-3.6-1.4-1-.3-2-.2-3.5.4V21a1 1 0 1 1-2 0V3a1 1 0 0 1 1-1z"),
  check: ic("M20.3 5.8a1 1 0 0 1 0 1.4l-10 10a1 1 0 0 1-1.4 0l-5-5a1 1 0 1 1 1.4-1.4l4.3 4.3 9.3-9.3a1 1 0 0 1 1.4 0z"),
  trash: ic("M9 2h6a1 1 0 0 1 1 1v1h4a1 1 0 1 1 0 2h-1l-.9 13.1A3 3 0 0 1 15.1 22H8.9a3 3 0 0 1-3-2.9L5 6H4a1 1 0 0 1 0-2h4V3a1 1 0 0 1 1-1zm-2 4 .9 13a1 1 0 0 0 1 1h6.2a1 1 0 0 0 1-1L17 6z"),
  pencil: ic("M16.6 2.6a2 2 0 0 1 2.8 0l2 2a2 2 0 0 1 0 2.8L9.2 19.6a1 1 0 0 1-.5.3l-5 1.1a1 1 0 0 1-1.2-1.2l1.1-5a1 1 0 0 1 .3-.5zM15 7l-9.1 9.1-.6 2.6 2.6-.6L17 9z"),
  lock: ic("M12 2a5 5 0 0 1 5 5v3h1a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2h1V7a5 5 0 0 1 5-5zm0 2a3 3 0 0 0-3 3v3h6V7a3 3 0 0 0-3-3z"),
  download: ic("M12 3a1 1 0 0 1 1 1v9.6l3.3-3.3a1 1 0 1 1 1.4 1.4l-5 5a1 1 0 0 1-1.4 0l-5-5a1 1 0 1 1 1.4-1.4l3.3 3.3V4a1 1 0 0 1 1-1zM4 18a1 1 0 0 1 1 1v1h14v-1a1 1 0 1 1 2 0v2a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-2a1 1 0 0 1 1-1z"),
  wave: ic("M3 10a1 1 0 0 1 1 1v2a1 1 0 1 1-2 0v-2a1 1 0 0 1 1-1zm4-4a1 1 0 0 1 1 1v10a1 1 0 1 1-2 0V7a1 1 0 0 1 1-1zm4-3a1 1 0 0 1 1 1v16a1 1 0 1 1-2 0V4a1 1 0 0 1 1-1zm4 5a1 1 0 0 1 1 1v6a1 1 0 1 1-2 0V9a1 1 0 0 1 1-1zm4-2a1 1 0 0 1 1 1v10a1 1 0 1 1-2 0V7a1 1 0 0 1 1-1zm4 4a1 1 0 0 1 1 1v2a1 1 0 1 1-2 0v-2a1 1 0 0 1 1-1z"),
  bolt: ic("M13.5 2.2a1 1 0 0 1 .5 1.1L12.8 10H19a1 1 0 0 1 .8 1.6l-8 10a1 1 0 0 1-1.8-.9l1.2-6.7H5a1 1 0 0 1-.8-1.6l8-10a1 1 0 0 1 1.3-.2z"),
  globe: ic("M12 2a10 10 0 1 1 0 20 10 10 0 0 1 0-20zm-2.4 2.3A8 8 0 0 0 4.1 11h3.9c.1-2.5.7-4.8 1.6-6.7zm4.8 0c.9 1.9 1.5 4.2 1.6 6.7h3.9a8 8 0 0 0-5.5-6.7zM12 4.2c-1 1.6-1.9 4-2 6.8h4c-.1-2.8-1-5.2-2-6.8zM4.1 13a8 8 0 0 0 5.5 6.7c-.9-1.9-1.5-4.2-1.6-6.7zm6 0c.1 2.8 1 5.2 2 6.8 1-1.6 1.9-4 2-6.8zm5.9 0c-.1 2.5-.7 4.8-1.6 6.7a8 8 0 0 0 5.5-6.7z"),
  install: ic("M7 3h10a4 4 0 0 1 4 4v10a4 4 0 0 1-4 4H7a4 4 0 0 1-4-4V7a4 4 0 0 1 4-4zm5 4a1 1 0 0 0-1 1v3H8a1 1 0 1 0 0 2h3v3a1 1 0 1 0 2 0v-3h3a1 1 0 1 0 0-2h-3V8a1 1 0 0 0-1-1z"),
  user: ic("M12 2a10 10 0 1 1 0 20 10 10 0 0 1 0-20zm0 4a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7zm0 9c-2.4 0-4.5 1.1-5.7 2.8A8 8 0 0 0 12 20a8 8 0 0 0 5.7-2.2C16.5 16.1 14.4 15 12 15z"),
  expand: ic("M4 4h6v2H6v4H4V4zm10 0h6v6h-2V6h-4V4zM4 14h2v4h4v2H4v-6zm14 0h2v6h-6v-2h4v-4z"),
  // Écran qui brille : le bouton « Style immersif » (le lecteur flottant garde miniPlayer).
  immersive: ic("M4 4h16a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zm0 2v9h16V6zM8 19h8a1 1 0 0 1 0 2H8a1 1 0 0 1 0-2zm4-12.1l1.15 2.45 2.45 1.15-2.45 1.15L12 14.1l-1.15-2.45L8.4 10.5l2.45-1.15z"),
  miniPlayer: ic("M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zm0 2v12h16V6zm8 6h6a1 1 0 0 1 1 1v3a1 1 0 0 1-1 1h-6a1 1 0 0 1-1-1v-3a1 1 0 0 1 1-1z"),
  clock: ic("M12 2a10 10 0 1 1 0 20 10 10 0 0 1 0-20zm0 2a8 8 0 1 0 0 16 8 8 0 0 0 0-16zm0 2a1 1 0 0 1 1 1v4.6l3.2 1.9a1 1 0 1 1-1 1.7l-3.7-2.2A1 1 0 0 1 11 12V7a1 1 0 0 1 1-1z"),
  logo: `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5.5 10v4M9.5 6.5v11M13.5 9v6M17.5 11v2" stroke="#fff" stroke-width="2.3" stroke-linecap="round" fill="none"/></svg>`,
};
const bars = () => `<span class="bars ${audio.paused ? "paused" : ""}"><i></i><i></i><i></i><i></i></span>`;


const big = (url, size = 1000) => (url || "").replace(/\/(\d+)x\1(-\d+-\d+-\d+-\d+)?\.jpg$/, `/${size}x${size}$2.jpg`);
const sameTrack = (a, b) => a && b && a.source === b.source && a.source_id === b.source_id;
const trackKey = (t) => `${t.source}:${t.source_id}`;

/** Mots horodatés d'une ligne : ceux de la source quand elle les donne
 * (paroles mot par mot), sinon une estimation — chaque mot reçoit une part de
 * la ligne selon sa longueur, sans s'étirer sur une longue pause. */
function timedWordsRaw(line, next, pace = 0.085) {
  const start = line.time ?? 0;
  if (line.words?.length) {
    return line.words.map((w, i) => {
      const following = w.end ?? (i + 1 < line.words.length ? line.words[i + 1].time : Math.min(next ?? w.time + 1, w.time + 1.2));
      // Fin devinée (pas donnée par la source) et longue pause derrière : on
      // plafonne à une durée de chant plausible. Une fin donnée est respectée,
      // sinon une note tenue serait raccourcie.
      const sung = 0.5 + 0.12 * w.text.trim().length;
      const end = w.end == null && following - w.time > 1.5 ? Math.min(following, w.time + sung) : following;
      const dur = Math.max(w.time + 0.05, end) - w.time;
      // Note tenue (« frontièèères ») : animée lettre par lettre.
      return { start: w.time, end: w.time + dur, text: w.text, held: dur >= 0.9 && [...w.text.trim()].length >= 3 };
    });
  }
  const tokens = (line.text || "").split(/\s+/).filter(Boolean);
  if (!tokens.length) return [];
  const natural = tokens.reduce((s, x) => s + x.length, 0) * pace + 0.4;
  const duration = Math.max(0.6, Math.min(natural, (next ?? start + natural) - start - 0.15));
  // Un mot qui finit une proposition (virgule, point…) garde un temps de plus :
  // la voix y respire avant de repartir.
  const weights = tokens.map((x) => x.length + 2 + (/[,.;:!?…)]$/.test(x) ? 2 : 0));
  const total = weights.reduce((a, b) => a + b, 0);
  let cursor = start;
  return tokens.map((tok, i) => {
    const len = (duration * weights[i]) / total;
    const w = { start: cursor, end: cursor + len, text: i + 1 < tokens.length ? `${tok} ` : tok };
    cursor += len;
    return w;
  });
}

/** Mots horodatés d'une ligne, chœurs repérés : tout ce qui est entre
 * parenthèses (« (ouais) ») est un « back » (`back: true`, sans parenthèses),
 * affiché en petit sous la ligne et allumé quand il est chanté, et non collé
 * à la fin de la ligne. Une ligne faite seulement de backs reste telle quelle. */
function timedWords(line, next, pace) {
  const words = timedWordsRaw(line, next, pace);
  let depth = 0;
  words.forEach((w) => {
    const opens = (w.text.match(/\(/g) || []).length, closes = (w.text.match(/\)/g) || []).length;
    w.back = depth > 0 || opens > 0;
    depth = Math.max(0, depth + opens - closes);
  });
  if (!words.some((w) => w.back) || words.every((w) => w.back)) { words.forEach((w) => { w.back = false; }); return words; }
  words.forEach((w) => {
    if (!w.back) return;
    w.text = w.text.replace(/[()]/g, "").replace(/[,;.]+(?=\s*$)/, "");
    w.held = w.held && [...w.text.trim()].length >= 3;
  });
  return words;
}


/** Vitesse de chant du titre (secondes par lettre), tirée de ses propres
 * lignes : celles qui s'enchaînent sans pause (rap, couplets serrés) disent à
 * quelle vitesse la voix va vraiment. On prend la plus rapide du tiers le plus
 * serré, plutôt qu'une vitesse unique pour tous les titres. */
function lyricsPace(lines) {
  const ratios = [];
  lines.forEach((l, i) => {
    const n = nextLyricTime(lines, i);
    const chars = (l.text || "").length;
    if (l.time == null || n == null || chars < 12) return;
    const gap = n - l.time;
    if (gap >= 1 && gap <= 9) ratios.push((gap - 0.25) / chars);
  });
  if (ratios.length < 4) return 0.085;
  ratios.sort((a, b) => a - b);
  return Math.max(0.05, Math.min(0.16, ratios[Math.floor(ratios.length * 0.3)]));
}

/** Mot tenu : une boîte par lettre (l'espace de fin reste hors des lettres). */
const heldLetters = (text) => [...text.trimEnd()].map((c) => `<span class="ch">${esc(c)}</span>`).join("");

const nextLyricTime =(lines, i) => lines.slice(i + 1).find((l) => l.time != null)?.time ?? null;

const LYRICS_SOURCES = { lrclib: "LRCLIB", netease: "NetEase", musixmatch: "Musixmatch" };
function lyricsSourceLabel(ly) {
  if (!ly?.source) return "";
  const name = LYRICS_SOURCES[ly.source] || ly.source;
  return `Paroles : ${name}${ly.sync === "word" ? " · mot par mot" : ly.sync === "line" ? " · ligne par ligne" : ""}${ly.approximate ? " · synchro approximative, règle-la avec + / −" : ""}`;
}


/** Décalage des paroles d'un titre, en secondes (positif : paroles plus tôt) — gardé par titre sur cet appareil. */
const lyricsOffset = (t) => Number(store.get(`sona.lyrOffset.${trackKey(t)}`)) || 0;
function setLyricsOffset(t, value) {
  const v = Math.round(Math.max(-10, Math.min(10, value)) * 10) / 10;
  store.set(`sona.lyrOffset.${trackKey(t)}`, v ? String(v) : null);
}
const offsetLabel = (v) => `${v > 0 ? "+" : v < 0 ? "−" : ""}${Math.abs(v).toFixed(1).replace(".", ",")} s`;

function renderLyrics() {
  const box = panelBox();
  // Seulement dans l'onglet « Paroles » : jamais par-dessus les crédits ou la file.
  if (!box || panelTab() !== "lyrics") return;
  const ly = state.lyrics;
  if (!ly) { box.innerHTML = `<div class="lyrics"><p class="none">Chargement des paroles…</p></div>`; return; }
  const cur = state.queue[state.index];
  if (!ly.lines.length) {
    box.innerHTML = `<div class="lyrics"><p class="none">${ly.instrumental ? `${icons.note} Instrumental` : "Pas encore de paroles pour ce titre."}</p>${ly.instrumental ? "" : `<p class="lyr-later">Sona les recherche de nouveau d'elle-même, régulièrement.</p>`}</div>`;
    return;
  }
  const tools = ly.synced && cur ? `<div class="lyr-tools" title="Paroles décalées ? Avance ou retarde-les">
      <button data-lyr-off="-0.1" aria-label="Retarder les paroles">−</button>
      <span class="lyr-val" id="lyr-val">${offsetLabel(lyricsOffset(cur))}</span><button data-lyr-off="0.1" aria-label="Avancer les paroles">+</button></div>` : "";
  // Ligne en cours remplie mot par mot (un <span> par mot) ; pause
  // instrumentale (ligne vide) : trois points qui s'allument.
  const line = (l, i) => {
    if (ly.synced && !l.text) return `<p data-l="${i}" class="gap" aria-hidden="true"><i style="--k:0"></i><i style="--k:1"></i><i style="--k:2"></i></p>`;
    if (ly.synced && l.timed?.length) {
      const word = (w, k) => `<span class="w${w.held ? " held" : ""}" data-k="${k}"${w.held ? ` style="--m:${(0.022 * [...w.text.trim()].length).toFixed(2)}"` : ""}>${w.held ? heldLetters(w.text) : esc(w.text)}</span>${w.held ? esc(w.text.slice(w.text.trimEnd().length)) : ""}`;
      const main = l.timed.map((w, k) => (w.back ? "" : word(w, k))).join("");
      const backs = l.timed.map((w, k) => (w.back ? word(w, k) : "")).join("");
      return `<p data-l="${i}">${main}${backs ? `<span class="bk">${backs}</span>` : ""}</p>`;
    }
    return `<p data-l="${i}">${l.text ? esc(l.text) : icons.note}</p>`;
  };
  const foot = `<div class="lyr-foot">${esc(lyricsSourceLabel(ly))}</div>`;
  box.innerHTML = `${tools}<div class="lyrics ${ly.synced ? "" : "plain"}" id="lyr">${ly.lines.map(line).join("")}${foot}</div>`;
  state.lyrFree = false;
  state.scrollLine = -1;
  cancelAnimationFrame(lyrScroll.raf);
  // Apparition en cascade des premières lignes (Apple Musique) : --i règle le délai.
  $$("#lyr p", box).forEach((p, i) => p.style.setProperty("--i", Math.min(i, 14)));
  if (ly.synced) {
    // Défilement libre : dès que le doigt (ou la molette) touche les paroles,
    // le flou part et la vue ne bouge plus toute seule, même quand la ligne
    // change. Quand l'utilisateur lâche et que l'élan s'arrête, tout revient
    // et la vue se recentre en douceur.
    const lyr = $("#lyr", box);
    let touching = false, timer = 0;
    const hold = () => { state.lyrFree = true; cancelAnimationFrame(lyrScroll.raf); lyricsWaveCancel(lyr); lyr.classList.add("free"); clearTimeout(timer); };
    const release = () => {
      clearTimeout(timer);
      timer = setTimeout(() => { state.lyrFree = false; lyr.classList.remove("free"); syncLyrics(true, true); }, 1600);
    };
    lyr.addEventListener("touchstart", () => { touching = true; hold(); }, { passive: true });
    lyr.addEventListener("touchend", () => { touching = false; release(); }, { passive: true });
    lyr.addEventListener("touchcancel", () => { touching = false; release(); }, { passive: true });
    lyr.addEventListener("wheel", () => { hold(); release(); }, { passive: true });
    lyr.addEventListener("scroll", () => { if (state.lyrFree && !touching) release(); }, { passive: true });
    $$("[data-l]", box).forEach((p) => (p.onclick = () => {
      const time = ly.lines[+p.dataset.l].time;
      if (time != null) { audio.currentTime = Math.max(0, time - lyricsOffset(cur)); if (audio.paused) audio.play(); }
    }));
    // Décalage fin : 0,1 s par appui, et en continu (de plus en plus vite) en
    // restant appuyé.
    $$("[data-lyr-off]", box).forEach((b) => {
      const step = () => {
        setLyricsOffset(cur, lyricsOffset(cur) + Number(b.dataset.lyrOff));
        const val = $("#lyr-val", box);
        if (val) val.textContent = offsetLabel(lyricsOffset(cur));
        syncLyrics(true);
      };
      let timer = 0, repeat = 0;
      const stop = () => { clearTimeout(timer); clearInterval(repeat); };
      b.onpointerdown = (e) => {
        e.preventDefault();
        step(); stop();
        timer = setTimeout(() => { repeat = setInterval(step, 90); }, 450);
      };
      b.onpointerup = b.onpointerleave = b.onpointercancel = stop;
      b.onclick = (e) => { if (e.detail === 0) step(); }; // clavier
    });
  }
  state.lastLyric = -1;
  syncLyrics(true);
}

// Remplissage mot par mot de la ligne en cours, à chaque image (60 i/s au
// plus, et rien quand la page est cachée : le navigateur suspend alors
// requestAnimationFrame). S'arrête en pause ou paroles fermées ; `syncLyrics`
// le relance à la reprise.
let lyricsRaf = 0;
const clamp01 = (x) => Math.max(0, Math.min(1, x));

// Horloge unique des paroles (ligne active ET mots). `audio.currentTime`
// n'avance que par paliers (10 à 250 ms selon le navigateur) : entre deux
// paliers on l'extrapole avec l'horloge haute résolution, pour un remplissage
// fluide et exactement calé sur la musique. `LYRICS_LEAD` compense l'avance du
// ressenti sur le son ; le décalage réglé pour le titre s'ajoute.
const LYRICS_LEAD = 0.08;
const reduceLyricsMotion = matchMedia("(prefers-reduced-motion: reduce)");
const lyricsClockState = { ct: -1, at: 0, est: 0, perf: 0, val: 0 };
function lyricsClock() {
  const s = lyricsClockState;
  const perf = performance.now();
  if (perf - s.perf < 2) return s.val; // déjà calculée pour cette image
  const ct = audio.currentTime;
  if (ct !== s.ct) { s.ct = ct; s.at = perf; }
  const rate = audio.playbackRate || 1;
  // Pause, saut ou tampon vide : l'horloge suit `currentTime` sans extrapoler.
  const frozen = audio.paused || audio.seeking || audio.readyState < 3;
  const raw = ct + (frozen ? 0 : Math.min(0.3, (perf - s.at) / 1000) * rate);
  const dt = Math.min(0.2, (perf - s.perf) / 1000);
  s.perf = perf;
  // Estimation lissée : elle avance à la vitesse de lecture et se recale
  // doucement sur la mesure, au lieu de sauter à chaque palier de
  // `currentTime` (ni avance, ni retard qui oscille). Un vrai saut (> 0,4 s)
  // la recale d'un coup.
  if (frozen || Math.abs(raw - s.est - dt * rate) > 0.4) s.est = raw;
  else s.est += dt * rate + (raw - s.est - dt * rate) * 0.25;
  const cur = state.queue[state.index];
  s.val = s.est + LYRICS_LEAD + lyricsLatency() + (cur ? lyricsOffset(cur) : 0);
  return s.val;
}

/** Retard propre à l'appareil : le décalage global réglé dans Apparence (casque
 * Bluetooth, enceinte…) et, quand le navigateur le connaît, la latence de sortie audio. */
const lyricsLatency = () => (Number(look.lyrOffset) || 0) + Math.min(0.4, Number(sing.ctx?.outputLatency) || 0);

// Défilement automatique : un mouvement amorti de ~0,6 s, qui repart de là où il
// est (le `smooth` natif, lui, saccade et redémarre à chaque ligne). Il part un
// peu AVANT la ligne chantée (LYRICS_SCROLL_LEAD) pour arriver pile quand elle
// commence, comme dans Apple Musique. Il s'arrête dès que l'utilisateur touche.
const LYRICS_SCROLL_LEAD = 0.28;
const lyrScroll = { raf: 0 };
const lyrWaveOK = typeof CSS !== "undefined" && !!CSS.supports && CSS.supports("translate", "0 0") && typeof Element.prototype.animate === "function";
/** Défilement doux d'un seul bloc : secours (navigateur ancien) et grands sauts. */
function lyricsScrollAnimate(box, top) {
  const from = box.scrollTop, delta = top - from;
  if (Math.abs(delta) < 1) return;
  const dur = Math.max(520, Math.min(980, 420 + Math.abs(delta) * 0.5));
  const t0 = performance.now();
  const step = (now) => {
    const p = clamp01((now - t0) / dur);
    box.scrollTop = from + delta * (1 - Math.pow(1 - p, 4));
    lyrScroll.raf = p < 1 ? requestAnimationFrame(step) : 0;
  };
  lyrScroll.raf = requestAnimationFrame(step);
}
const lyricsWaveCancel = (box) => box.querySelectorAll("p").forEach((p) => p.getAnimations().forEach((a) => { if (a.id === "lyr-wave") a.cancel(); }));
/** Changement de ligne : le défilement est fait d'un coup, puis chaque ligne visible
 * revient à sa place en glissant (technique « FLIP »), les lignes du dessous un peu
 * après celles du dessus : une vague, comme dans Apple Musique. Si une vague est déjà
 * en cours, chaque ligne repart de sa position du moment : aucun à-coup. */
function lyricsWave(box, top, delta, anchor) {
  const h = box.clientHeight, before = box.scrollTop;
  const live = [];
  box.querySelectorAll("p").forEach((p, i) => {
    const y = p.offsetTop - before;
    if (y + p.offsetHeight < -h * 0.35 || y > h * 1.35) return; // hors écran : pas animée
    live.push([p, i, parseFloat((getComputedStyle(p).translate || "").split(" ")[1]) || 0]);
  });
  lyricsWaveCancel(box);
  box.scrollTop = top;
  const a = Number.isInteger(anchor) ? anchor : state.lastLyric;
  for (const [p, i, current] of live) {
    const delay = i > a ? Math.min(i - a, 6) * 34 : 0;
    const anim = p.animate([{ translate: `0 ${current + delta}px` }, { translate: "0 0" }],
      { duration: 820, delay, easing: "cubic-bezier(.22, .9, .26, 1)", fill: "backwards" });
    anim.id = "lyr-wave";
  }
}
function lyricsScrollTo(box, top, instant, anchor) {
  cancelAnimationFrame(lyrScroll.raf);
  lyrScroll.raf = 0;
  top = Math.max(0, Math.min(box.scrollHeight - box.clientHeight, top));
  const delta = top - box.scrollTop;
  if (instant || reduceLyricsMotion.matches) { lyricsWaveCancel(box); box.scrollTop = top; return; }
  if (Math.abs(delta) < 1) return;
  if (!lyrWaveOK || Math.abs(delta) > box.clientHeight * 1.1) { lyricsWaveCancel(box); lyricsScrollAnimate(box, top); return; }
  lyricsWave(box, top, delta, anchor);
}
/** Position de défilement qui place la ligne `el` à ~36 % de la hauteur (une
 * ligne très longue est alignée plus haut pour qu'elle tienne). */
const lyricsScrollTarget = (box, el) => el.offsetTop - box.clientHeight * (el.offsetHeight > box.clientHeight * 0.4 ? 0.16 : 0.36);
function lyricsFollow(box, index, instant) {
  if (state.lyrFree || !look.lyrAuto) return;
  state.scrollLine = index;
  const el = box.querySelector(`[data-l="${index}"]`) || box.querySelector("p");
  if (el) lyricsScrollTo(box, lyricsScrollTarget(box, el), instant, index);
}

function lyricsActiveIndex(lines, now) {
  let active = -1;
  for (let i = 0; i < lines.length; i++) { if (lines[i].time != null && lines[i].time <= now) active = i; else if (lines[i].time > now) break; }
  return active;
}

function lyricsFrame() {
  lyricsRaf = 0;
  const ly = state.lyrics;
  if (panelTab() !== "lyrics" || !ly?.synced || audio.paused) return;
  const box = panelBox()?.querySelector("#lyr");
  if (!box) return;
  lyricsRaf = requestAnimationFrame(lyricsFrame);
  const now = lyricsClock();
  // Le changement de ligne suit la même horloge que les mots (60 i/s, pas
  // seulement aux ~4 `timeupdate` par seconde).
  if (lyricsActiveIndex(ly.lines, now) !== state.lastLyric) syncLyrics();
  // Le défilement, lui, part un peu avant : il arrive quand la ligne commence.
  if (!state.lyrFree && look.lyrAuto) {
    const ahead = lyricsActiveIndex(ly.lines, now + LYRICS_SCROLL_LEAD);
    if (ahead >= 0 && ahead !== state.scrollLine) lyricsFollow(box, ahead, false);
  }
  const i = state.lastLyric;
  const line = ly.lines[i];
  const p = line ? box.querySelector(`[data-l="${i}"]`) : null;
  if (p && line.timed?.length) {
    // Les mots dans l'ordre du chant (les backs sont rangés à part dans le DOM).
    if (!p._w) { p._w = []; p.querySelectorAll("[data-k]").forEach((el) => { p._w[+el.dataset.k] = el; }); }
    const spans = p._w;
    line.timed.forEach((w, k) => {
      const s = spans[k];
      if (!s) return;
      s.style.setProperty("--p", clamp01((now - w.start) / (w.end - w.start)).toFixed(3));
      if (w.held) {
        // Les lettres s'allument l'une après l'autre sur toute la note et
        // se soulèvent à tour de rôle, comme une vague portée par la voix.
        // Un seul balayage continu sur tout le mot : la lettre j se remplit
        // pendant que le front passe.
        const n = s.children.length, P = clamp01((now - w.start) / (w.end - w.start));
        for (let j = 0; j < n; j++) s.children[j].style.setProperty("--p", clamp01(P * n - j).toFixed(3));
      }
      if (reduceLyricsMotion.matches) return;
      // Un mot tenu longtemps grossit et s'illumine (--e), puis retombe en
      // douceur une fois fini. Rien ne rebondit.
      const dur = w.end - w.start;
      const rise = clamp01((now - w.start) / Math.min(0.35, dur * 0.6));
      const fall = now > w.end ? clamp01(1 - (now - w.end) / 0.4) : 1;
      const g = rise * rise * (3 - 2 * rise) * fall;
      s.style.setProperty("--e", (g * clamp01((dur - 0.5) / 0.6)).toFixed(3));
    });
  } else if (p?.classList.contains("gap")) {
    const end = nextLyricTime(ly.lines, i) ?? line.time + 4;
    p.style.setProperty("--p", clamp01((now - line.time) / Math.max(0.1, end - line.time)).toFixed(3));
  }
}

// `smooth` : recentrage animé même quand `force` (reprise après un défilement
// libre de l'utilisateur).
function syncLyrics(force, smooth) {
  if (panelTab() !== "lyrics" || !state.lyrics?.synced) return;
  if (!lyricsRaf && !audio.paused) lyricsRaf = requestAnimationFrame(lyricsFrame);
  const lines = state.lyrics.lines;
  const active = lyricsActiveIndex(lines, lyricsClock());
  if (active === state.lastLyric && !force) return;
  state.lastLyric = active;
  const box = panelBox()?.querySelector("#lyr");
  if (!box) return;
  $$("p", box).forEach((p, i) => {
    p.classList.toggle("on", i === active);
    p.classList.toggle("near", Math.abs(i - active) === 1);
    p.dataset.d = String(Math.min(4, Math.abs(i - Math.max(active, 0))));
  });
  // Pas de recentrage tant que l'utilisateur fait défiler les paroles ; et si le
  // défilement est déjà parti vers cette ligne (anticipation), on ne le relance pas.
  if (force || state.scrollLine !== active) lyricsFollow(box, Math.max(0, active), !!force && !smooth);
}


// ── Fond vivant du lecteur plein écran ───────────────────────────────────
// Un dégradé maillé dessiné en WebGL aux couleurs de la pochette (grille
// 4 × 4 : la composition est gardée — le ciel en haut, le sujet au centre),
// qui ondule lentement et bat avec les basses quand le son passe par
// l'analyseur (réglage « Fond qui bat au son », ou égaliseur, visualiseur…).
// Sobre : 60 images/s au plus, dessiné au tiers de la résolution (c'est flou
// de toute façon), arrêté lecteur fermé, en pause ou onglet caché, et
// immobile avec « Réduire les animations ». Sans WebGL, ou si la pochette ne
// se lit pas (CORS), la pochette floue d'avant reste en place.
const livingBg = (() => {
  const reduce = matchMedia("(prefers-reduced-motion: reduce)");
  const bins = new Uint8Array(256);
  let gl = null, canvas = null, texA = null, texB = null;
  let raf = 0, lastFrame = 0, fadeStart = 0, key = "", energy = 0;
  let hasColors = false, kickUntil = 0;
  const born = performance.now();

  const VERT = "attribute vec2 p; varying vec2 uv; void main() { uv = p * .5 + .5; gl_Position = vec4(p, 0., 1.); }";
  // Tout ce que partagent les fonds : la palette de la pochette (grille 4 × 4 de
  // couleurs, deux textures en fondu d'un titre à l'autre), le temps, l'énergie des
  // basses, la taille de l'image, et quelques fonctions de bruit.
  const PRELUDE = `
    #ifdef GL_FRAGMENT_PRECISION_HIGH
    precision highp float;
    #else
    precision mediump float;
    #endif
    varying vec2 uv;
    uniform sampler2D a, b;
    uniform float t, energy, mixv;
    uniform vec2 res;
    // Grille 4 × 4 lissée : interpolation douce entre cases (le filtrage
    // linéaire de la texture fait le reste).
    vec3 grid(sampler2D s, vec2 p) {
      vec2 g = clamp(p, 0., 1.) * 3.;
      vec2 i = floor(min(g, vec2(2.999)));
      vec2 f = g - i;
      f = f * f * (3. - 2. * f);
      return texture2D(s, (i + f + .5) / 4.).rgb;
    }
    // Couleur de la pochette à un endroit de la grille (en haut : y = 0).
    vec3 pal(vec2 p) { return mix(grid(b, p), grid(a, p), mixv); }
    float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
    float noise(vec2 p) {
      vec2 i = floor(p), f = fract(p);
      f = f * f * (3. - 2. * f);
      return mix(mix(hash(i), hash(i + vec2(1., 0.)), f.x), mix(hash(i + vec2(0., 1.)), hash(i + vec2(1., 1.)), f.x), f.y);
    }
    float fbm(vec2 p) {
      float v = 0., amp = .5;
      for (int i = 0; i < 4; i++) { v += amp * noise(p); p = p * 2.03 + 11.7; amp *= .5; }
      return v;
    }
    // Vignette douce et grain imperceptible (pas de bandes dans les dégradés sombres).
    vec4 finish(vec3 c) {
      float v = smoothstep(1.25, .35, length((uv - .5) * vec2(1.1, 1.)));
      c *= .55 + .45 * v;
      float n = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453);
      return vec4(c + (n - .5) / 128., 1.);
    }`;

  // Les fonds au choix (menu « Style immersif »). `div` : on dessine à 1/div de la
  // résolution de l'écran — les fonds flous n'ont pas besoin de plus, les étoiles si.
  const SHADERS = {
    // Maillage : le dégradé aux couleurs de la pochette, qui ondule (le fond historique).
    mesh: { div: 3, src: `
      void main() {
        vec2 p = uv;
        float k = .07 + .05 * energy;
        p += k * vec2(sin(p.y * 3.1 + t * .23) + .5 * sin(p.x * 5.3 - t * .17),
                      cos(p.x * 2.7 - t * .19) + .5 * cos(p.y * 4.1 + t * .29));
        p.y = 1. - p.y;
        gl_FragColor = finish(pal(p) * (.94 + .16 * energy));
      }` },
    // Aurore : des rideaux de lumière qui ondulent, striés à la verticale, qui s'embrasent sur les basses.
    aurora: { div: 2, src: `
      void main() {
        vec2 p = uv;
        float asp = res.x / res.y;
        vec3 c = pal(vec2(.5, .95)) * (.30 - .18 * p.y);
        for (int i = 0; i < 4; i++) {
          float fi = float(i);
          float x = p.x * asp;
          float wave = sin(x * (1.5 + fi * .7) + t * (.17 + fi * .05) + fi * 2.1) * .10
                     + sin(x * (3.3 + fi) - t * .11) * .04;
          float d = p.y - (.64 - fi * .11 + wave + energy * .04);
          float curtain = exp(-d * d * (38. + fi * 16.));
          float rays = .6 + .4 * noise(vec2(x * 16. + fi * 7., t * .14));
          vec3 col = pal(vec2(fract(.12 + fi * .24 + t * .004), .22 + fi * .12));
          c += col * curtain * rays * (.6 + .6 * energy);
        }
        gl_FragColor = finish(c);
      }` },
    // Liquide : un bruit déformé sur lui-même, comme de l'encre dans l'eau.
    liquid: { div: 3, src: `
      void main() {
        float asp = res.x / res.y;
        vec2 q = vec2(uv.x * asp, uv.y) * 1.5;
        float tt = t * .055 + energy * .15;
        vec2 w = vec2(fbm(q + tt), fbm(q + vec2(5.2, 1.3) - tt));
        vec2 r = vec2(fbm(q + 3. * w + vec2(1.7, 9.2) + tt * 1.5), fbm(q + 3. * w + vec2(8.3, 2.8) - tt * 1.2));
        float f = fbm(q + 3. * r);
        vec3 c = pal(vec2(f * 1.15, clamp(length(w) * .9, 0., 1.)));
        c = mix(c, pal(vec2(.8, f)), smoothstep(.4, .9, length(r)) * .5);
        c *= .30 + 1.25 * f * f + .22 * energy;
        gl_FragColor = finish(pow(c, vec3(.88)) * 1.2);
      }` },
    // Orbes : de grosses gouttes de lumière fusionnent en dérivant ; elles gonflent sur les basses.
    orbs: { div: 2, src: `
      void main() {
        float asp = res.x / res.y;
        vec2 q = (uv - .5) * vec2(asp, 1.);
        float field = 0.;
        vec3 acc = vec3(0.);
        for (int i = 0; i < 6; i++) {
          float fi = float(i);
          vec2 c0 = vec2(sin(t * (.13 + fi * .04) + fi * 1.7) * .52 * asp, cos(t * (.11 + fi * .05) + fi * 2.3) * .36);
          float rad = .12 + .04 * sin(t * .3 + fi) + .07 * energy;
          float d = length(q - c0);
          float f = rad * rad / (d * d + .002);
          field += f;
          acc += f * pal(vec2(fi / 6. + .06, .25 + .5 * fract(fi * .37)));
        }
        vec3 blob = acc / max(field, .001) * 1.7;
        float m = smoothstep(.5, 1.3, field);
        vec3 bg = pal(vec2(.5, .95)) * .22;
        vec3 c = mix(bg, blob, m) + acc * .07;
        gl_FragColor = finish(c);
      }` },
    // Ondes : des cercles qui partent du centre, un battement à chaque basse, et une seconde source qui se promène.
    ripples: { div: 2, src: `
      void main() {
        float asp = res.x / res.y;
        vec2 q = (uv - .5) * vec2(asp, 1.);
        float d = length(q);
        vec2 s2 = vec2(.42 * sin(t * .2) * asp, .22 * cos(t * .17));
        float d2 = length(q - s2);
        float h = sin(d * 22. - t * 1.6 - energy * 5.) * exp(-d * 2.4)
                + .8 * sin(d2 * 30. - t * 1.1) * .5 * exp(-d2 * 3.);
        vec3 base = pal(vec2(uv.x, 1. - uv.y) + .04 * h);
        vec3 c = base * 1.25 * (.45 + .9 * h * (.6 + energy)) + pal(vec2(.7, .3)) * pow(max(h, 0.), 2.) * 1.1;
        gl_FragColor = finish(c);
      }` },
    // Étoiles : trois plans de poussière d'étoiles qui défilent et scintillent, plus vite sur les basses.
    stars: { div: 1, src: `
      void main() {
        float asp = res.x / res.y;
        vec2 p = vec2(uv.x * asp, uv.y);
        vec3 c = pal(vec2(.5, .9 - .5 * uv.y)) * .32;
        for (int l = 0; l < 3; l++) {
          float fl = float(l);
          float s = 16. + fl * 13.;
          vec2 g = p * s + vec2(t * (.35 + .22 * fl) * (1. + energy * 1.5), fl * 7.3);
          vec2 cell = floor(g);
          vec2 f = fract(g) - .5;
          float h = hash(cell + fl * 17.);
          vec2 off = (vec2(hash(cell + 3.1), hash(cell + 7.7)) - .5) * .7;
          float dd = length(f - off);
          float tw = .55 + .45 * sin(t * (1. + h * 3.) + h * 40.);
          float star = smoothstep(.10 + .04 * fl, .0, dd) * step(.62, h) * tw;
          c += star * mix(vec3(1.), pal(vec2(h, .4 + h * .3)), .6) * (1.1 + energy);
        }
        gl_FragColor = finish(c);
      }` },
  };
  const programs = {};
  let current = "";
  const npShaderKey = () => (typeof npShader === "function" ? npShader() : "mesh");

  function compile(key) {
    const shader = (type, src) => { const s = gl.createShader(type); gl.shaderSource(s, src); gl.compileShader(s); return s; };
    const prog = gl.createProgram();
    gl.bindAttribLocation(prog, 0, "p");
    gl.attachShader(prog, shader(gl.VERTEX_SHADER, VERT));
    gl.attachShader(prog, shader(gl.FRAGMENT_SHADER, PRELUDE + SHADERS[key].src));
    gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) return null;
    const loc = {};
    for (const name of ["a", "b", "t", "energy", "mixv", "res"]) loc[name] = gl.getUniformLocation(prog, name);
    return { prog, loc };
  }

  /** Active le fond choisi (compilé au premier usage). Un fond que la carte graphique refuse retombe sur le maillage. */
  function useShader(key) {
    if (!SHADERS[key]) key = "mesh";
    if (!programs[key]) programs[key] = compile(key) || { failed: true };
    if (programs[key].failed) {
      if (key === "mesh") return false;
      return useShader("mesh");
    }
    const entry = programs[key];
    gl.useProgram(entry.prog);
    gl.uniform1i(entry.loc.a, 0);
    gl.uniform1i(entry.loc.b, 1);
    current = key;
    return true;
  }

  function init() {
    canvas = document.createElement("canvas");
    canvas.className = "np-gl";
    canvas.setAttribute("aria-hidden", "true");
    gl = canvas.getContext("webgl", { alpha: false, antialias: false, depth: false, powerPreference: "low-power" });
    if (!gl) return false;
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    if (!useShader(npShaderKey())) { gl = null; return false; }
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    const texture = () => {
      const tex = gl.createTexture();
      gl.bindTexture(gl.TEXTURE_2D, tex);
      for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
      return tex;
    };
    texA = texture();
    texB = texture();
    canvas.addEventListener("webglcontextlost", (e) => {
      e.preventDefault(); stop(); canvas.remove(); gl = null; canvas = null; key = ""; hasColors = false;
      for (const k of Object.keys(programs)) delete programs[k];
      current = "";
    });
    return true;
  }

  function upload(tex, rgb) {
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB, 4, 4, 0, gl.RGB, gl.UNSIGNED_BYTE, rgb);
  }

  /** Teinte de la pochette (`--np-tint`, « r, g, b ») : sa couleur la plus vive,
   * éclaircie pour briller sur fond sombre (halo, spectre, lueur des paroles). */
  function setTint(colors) {
    const np = $("#np");
    if (!np) return;
    if (!colors) { np.style.removeProperty("--np-tint"); return; }
    let best = -1, rgbBest = [255, 255, 255];
    for (let i = 0; i < 16; i++) {
      const [r, g, b] = [colors[i * 3], colors[i * 3 + 1], colors[i * 3 + 2]];
      const mx = Math.max(r, g, b), mn = Math.min(r, g, b);
      const score = mx ? ((mx - mn) / mx) * mx : 0;
      if (score > best) { best = score; rgbBest = [r, g, b]; }
    }
    const peak = Math.max(...rgbBest, 1), k = 235 / peak;
    np.style.setProperty("--np-tint", rgbBest.map((c) => Math.min(255, Math.round(c * k))).join(", "));
  }
  /** 16 couleurs de la pochette (4 × 4, ligne du haut d'abord), ravivées et
   * assombries juste ce qu'il faut pour le texte blanc ; null si illisible. */
  function extract(url) {
    return new Promise((resolve) => {
      const img = new Image();
      img.crossOrigin = "anonymous";
      img.onload = () => {
        try {
          const c = document.createElement("canvas");
          c.width = c.height = 32;
          const g = c.getContext("2d", { willReadFrequently: true });
          g.drawImage(img, 0, 0, 32, 32);
          const px = g.getImageData(0, 0, 32, 32).data;
          const cells = [];
          for (let row = 0; row < 4; row++) for (let col = 0; col < 4; col++) {
            let r = 0, gr = 0, b = 0;
            for (let y = row * 8; y < row * 8 + 8; y++) for (let x = col * 8; x < col * 8 + 8; x++) {
              const i = (y * 32 + x) * 4;
              r += px[i]; gr += px[i + 1]; b += px[i + 2];
            }
            cells.push(hsv(r / 64, gr / 64, b / 64));
          }
          const vivid = cells.reduce((m, c) => (c[1] * c[2] > m[1] * m[2] ? c : m));
          const out = new Uint8Array(48);
          cells.forEach(([h, s, v], i) => {
            // Case grise : teintée par la couleur vive de la pochette.
            if (s < 0.25 && vivid[1] > 0.35) { h = vivid[0]; s = Math.max(s, vivid[1] * 0.45); }
            out.set(rgb(h, Math.min(1, s * 1.2), Math.min(0.66, Math.max(0.14, v))), i * 3);
          });
          resolve(out);
        } catch { resolve(null); } // pochette sans CORS : image illisible
      };
      img.onerror = () => resolve(null);
      img.src = url;
    });
  }
  function hsv(r, g, b) {
    r /= 255; g /= 255; b /= 255;
    const max = Math.max(r, g, b), d = max - Math.min(r, g, b);
    const h = d === 0 ? 0 : max === r ? ((g - b) / d + 6) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
    return [h / 6, max ? d / max : 0, max];
  }
  function rgb(h, s, v) {
    const f = (n) => { const k = (n + h * 6) % 6; return Math.round(255 * (v - v * s * Math.max(0, Math.min(k, 4 - k, 1)))); };
    return [f(5), f(3), f(1)];
  }

  function measure() {
    let target = 0;
    if (sound.analyser && sound.ctx?.state === "running" && !audio.paused) {
      sound.analyser.getByteFrequencyData(bins);
      const bass = (bins[1] + bins[2] + bins[3] + bins[4]) / (4 * 255);
      target = Math.min(1, Math.max(0, (bass - 0.35) * 1.8));
    }
    // Attaque rapide, retombée lente : un battement, pas un clignotement.
    energy += (target - energy) * (target > energy ? 0.35 : 0.06);
  }

  function draw(now) {
    const div = SHADERS[current]?.div || 3;
    const w = Math.max(64, Math.ceil(canvas.clientWidth / div));
    const h = Math.max(64, Math.ceil(canvas.clientHeight / div));
    if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; gl.viewport(0, 0, w, h); }
    const still = reduce.matches;
    if (!still) measure();
    const { loc } = programs[current];
    gl.uniform1f(loc.t, still ? 0 : (now - born) / 1000);
    gl.uniform1f(loc.energy, still ? 0 : energy);
    gl.uniform1f(loc.mixv, still ? 1 : Math.min(1, (now - fadeStart) / 1200));
    gl.uniform2f(loc.res, w, h);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, texA);
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, texB);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
  }

  const running = () => gl && canvas?.isConnected && state.npOpen && !document.hidden && !reduce.matches
    && (!audio.paused || performance.now() - fadeStart < 1300 || performance.now() < kickUntil);
  function frame(now) {
    raf = 0;
    if (!running()) return;
    // 60 images/s au plus, même sur un écran 120 / 144 Hz.
    if (now - lastFrame >= 15.5) { lastFrame = now; draw(now); }
    raf = requestAnimationFrame(frame);
  }
  function kick() {
    if (!gl || !canvas?.isConnected) return;
    if (reduce.matches) return draw(performance.now());
    if (!raf) raf = requestAnimationFrame(frame);
  }
  function stop() { if (raf) cancelAnimationFrame(raf); raf = 0; }

  /** Lecteur plein écran (re)dessiné, titre changé, lecture reprise. */
  function sync() {
    const bg = $("#np .np-bg");
    const t = state.queue[state.index];
    if (!bg || !t || !state.npOpen) return stop();
    if (!gl && !init()) return;
    if (canvas.parentNode !== bg) bg.append(canvas);
    // Le fond choisi dans le menu « Style immersif » ; « none » : la pochette floue seule.
    const want = npShaderKey();
    $("#np").dataset.shader = want;
    if (want === "none") { canvas.classList.remove("on"); stop(); return; }
    if (want !== current) {
      if (!useShader(want)) return;
      kickUntil = performance.now() + 1500;
    }
    if (hasColors) canvas.classList.add("on");
    const url = t.cover_url ? big(t.cover_url, 300) : "";
    if (url !== key) {
      key = url;
      if (!url) { hasColors = false; canvas.classList.remove("on"); return; }
      extract(url).then((colors) => {
        if (key !== url || !gl) return;
        setTint(colors);
        if (!colors) { hasColors = false; canvas.classList.remove("on"); return; }
        const first = !canvas.classList.contains("on");
        [texA, texB] = [texB, texA];
        upload(texA, colors);
        if (first) upload(texB, colors);
        fadeStart = performance.now();
        hasColors = true;
        if (npShaderKey() !== "none") canvas.classList.add("on");
        kick();
      });
    }
    kick();
  }

  document.addEventListener("visibilitychange", () => { if (!document.hidden) kick(); });
  reduce.addEventListener?.("change", kick);
  return { sync };
})();


// ── Styles immersifs : réservés à l'app Sona pour Windows ───────────────────
// Le site web garde le lecteur « classique » ; la feuille de choix y montre les
// styles verrouillés et renvoie vers le téléchargement de l'app.
const NP_STYLES = [
  ["classic", "Classique", "Pochette à gauche, paroles ou file à droite."],
  ["sonoma", "Sonoma", "Pochette plein cadre à gauche, commandes en verre."],
  ["solarium", "Solarium", "Une pochette ronde qui tourne dans son halo de lumière."],
  ["vinyl", "Vinyle", "Un disque noir qui tourne, la pochette en étiquette."],
  ["spectrum", "Spectrum Deck", "Le spectre du son qui danse en bas de l'écran."],
  ["centered", "Paroles centrées", "Les paroles en grand au centre, commandes en bas."],
  ["un", "Un", "Une seule ligne à la fois, immense, au milieu de l'écran."],
  ["oneclassic", "One Classic", "Pochette en vignette, paroles pleine largeur."],
  ["cinema", "Cinéma", "Pochette panoramique, titre géant en bas à gauche."],
  ["poster", "Affiche", "Le titre en lettres géantes derrière la pochette."],
  ["flow", "Cover Flow", "Les pochettes de ta file en 3D, celle qui joue au centre."],
  ["ambient", "Ambiance", "Une grande horloge et ton fond animé. Écran de veille."],
  ["minimal", "Minimaliste", "La pochette, le titre et la barre de lecture."],
];
// Fonds animés (shaders WebGL, voir livingBg) : tous aux couleurs de la pochette.
const NP_SHADERS = [
  ["mesh", "Maillage", "Le dégradé de la pochette qui ondule."],
  ["aurora", "Aurore", "Des rideaux de lumière qui ondulent."],
  ["liquid", "Liquide", "De l'encre qui se mélange, sans fin."],
  ["orbs", "Orbes", "Des gouttes de lumière qui fusionnent."],
  ["ripples", "Ondes", "Des cercles qui battent avec les basses."],
  ["stars", "Étoiles", "De la poussière d'étoiles qui défile."],
  ["none", "Aucun", "La pochette floue, sans animation."],
];
const npStyle = () => {
  if (!desktop) return "classic";
  const saved = store.get("sona.npStyle");
  return NP_STYLES.some(([k]) => k === saved) ? saved : "classic";
};
function npShader() {
  if (!desktop) return "mesh";
  const saved = store.get("sona.npShader");
  return NP_SHADERS.some(([k]) => k === saved) ? saved : "mesh";
}
const npCinemaOn = () => store.get("sona.npCinema") !== "0";


/** Cover Flow : les pochettes de la file autour de celle qui joue (touche une voisine : on y saute). */
function npFlowHtml() {
  const items = [];
  for (let d = -3; d <= 3; d++) {
    const q = state.queue[state.index + d];
    if (!q) continue;
    items.push(`<button class="flow-item" data-flow="${state.index + d}" style="--d:${d};--a:${Math.abs(d)}" aria-label="${esc(q.title)}"><img src="${esc(big(q.cover_url, 500))}" alt=""></button>`);
  }
  return `<div class="np-flow">${items.join("")}</div>`;
}


/** Horloge du style « Ambiance » : l'heure, à la minute près. */
const npAmbient = (() => {
  const paint = () => {
    const el = $("#np-clock");
    if (el) el.textContent = new Date().toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
  };
  setInterval(() => { if (state.npOpen && npStyle() === "ambient") paint(); }, 1000);
  return { sync: paint };
})();

/** Mode cinéma : quelques secondes sans bouger la souris et les commandes
 * s'effacent (le curseur aussi) ; le moindre mouvement les ramène. Seulement
 * dans les styles immersifs, et seulement pendant la lecture. */
const npCinema = (() => {
  const IDLE_MS = 4000;
  let timer = 0;
  const arm = () => {
    clearTimeout(timer);
    const np = $("#np");
    if (!np) return;
    np.classList.remove("np-idle");
    if (!state.npOpen || npStyle() === "classic" || audio.paused || !npCinemaOn()) return;
    timer = setTimeout(() => { if (state.npOpen && !audio.paused && !$(".sheet-wrap, .devices-pop")) np.classList.add("np-idle"); }, IDLE_MS);
  };
  ["mousemove", "mousedown", "keydown", "wheel", "touchstart"].forEach((ev) => document.addEventListener(ev, arm, { passive: true }));
  audio.addEventListener("play", arm);
  audio.addEventListener("pause", arm);
  return { sync: arm };
})();

/** Spectre du son (style « Spectrum Deck ») : des barres dessinées d'après l'analyseur audio. */
const npSpectrum = (() => {
  const bins = new Uint8Array(256);
  let raf = 0;
  let peaks = [];
  function frame() {
    raf = 0;
    const canvas = $("#np .np-spectrum");
    if (!canvas || !state.npOpen || npStyle() !== "spectrum") return;
    const ratio = Math.min(devicePixelRatio || 1, 2);
    const w = canvas.clientWidth, h = canvas.clientHeight;
    if (canvas.width !== Math.round(w * ratio)) { canvas.width = Math.round(w * ratio); canvas.height = Math.round(h * ratio); }
    const g = canvas.getContext("2d");
    g.setTransform(ratio, 0, 0, ratio, 0, 0);
    g.clearRect(0, 0, w, h);
    const live = sound.analyser && sound.ctx?.state === "running" && !audio.paused;
    if (live) sound.analyser.getByteFrequencyData(bins); else bins.fill(0);
    const count = Math.max(24, Math.floor(w / 18));
    const gap = 6, bar = (w - gap * (count - 1)) / count;
    const tint = getComputedStyle($("#np")).getPropertyValue("--np-tint").trim() || "255, 255, 255";
    const grad = g.createLinearGradient(0, h, 0, 0);
    grad.addColorStop(0, `rgba(${tint}, .7)`);
    grad.addColorStop(1, `rgba(${tint}, 0)`);
    if (peaks.length !== count) peaks = new Array(count).fill(0);
    for (let i = 0; i < count; i++) {
      // Basses au centre, aigus vers les bords (comme un spectre miroir).
      const k = Math.abs(i - (count - 1) / 2) / ((count - 1) / 2);
      const level = bins[Math.min(120, Math.floor(k * 110))] / 255;
      const height = Math.max(4, Math.pow(level, 1.4) * h * 0.95);
      g.fillStyle = grad;
      g.beginPath();
      g.roundRect(i * (bar + gap), h - height, bar, height, bar / 2);
      g.fill();
      // Pic : un trait qui monte avec la barre et retombe doucement.
      peaks[i] = Math.max(height, peaks[i] - h * 0.006);
      g.fillStyle = `rgba(${tint}, .9)`;
      g.fillRect(i * (bar + gap), h - peaks[i] - 5, bar, 2);
    }
    if (live || bins.some((v) => v)) raf = requestAnimationFrame(frame);
    else raf = setTimeout(() => { raf = 0; kick(); }, 400);
  }
  function kick() {
    if (raf) return;
    if (npStyle() === "spectrum" && state.npOpen) raf = requestAnimationFrame(frame);
  }
  audio.addEventListener("play", kick);
  return { sync: kick };
})();

