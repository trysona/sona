/* Pont `window.sonaDesktop`, à l'identique de desktop/src/preload.js : web/ ne change pas. */
(() => {
  // Seulement pour la page de l'app, jamais pour une page d'Internet.
  if (location.host !== "tauri.localhost") return;
  const info = __INFO__;
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const on = (channel) => (callback) => {
    const unlisten = listen(channel, (e) => callback(e.payload));
    return () => unlisten.then((stop) => stop());
  };

  window.sonaDesktop = {
    ...info,
    report: (state) => invoke("desktop_state", { state }),
    reply: (id, result, error) => invoke("desktop_reply", { id, result: result ?? null, error: error ?? null }),
    onCommand: on("desktop:command"),
    onAuthDone: on("desktop:auth-done"),
    onRemoteClients: on("desktop:remote-clients"),
    onWindow: on("desktop:window"),
    onMic: on("desktop:mic"),
    onMini: on("desktop:mini"),
    onGameMode: on("desktop:gamemode"),
    onTheme: on("desktop:theme"),
    window: {
      minimize: () => invoke("desktop_window", { action: "minimize" }),
      maximize: () => invoke("desktop_window", { action: "maximize" }),
      close: () => invoke("desktop_window", { action: "close" }),
      invite: (text) => invoke("desktop_window", { action: "invite", text }),
    },
    settings: () => invoke("desktop_settings"),
    set: (key, value) => invoke("desktop_set", { key, value }),
    status: () => invoke("desktop_status"),
    openAuth: (url) => invoke("desktop_auth", { url }),
      spotifyExport: (id) => invoke("desktop_spotify_export", { id }),
    iphone: (name, args) => invoke("desktop_iphone", { name, args: args ?? null }),
    iphoneState: () => invoke("desktop_iphone_state"),
    iphonePick: () => invoke("desktop_iphone_pick"),
    iphoneLogs: () => invoke("desktop_iphone_logs"),
    onIphone: on("desktop:iphone"),
    updates: (action, value) => invoke("desktop_updates", { action, value: value ?? null }),
    onUpdates: on("desktop:updates"),
    onOpen: on("desktop:open"),
    onDeepLink: on("desktop:deeplink"),
    saveTrack: (name, mime, bytes) => invoke("desktop_save_track", new Uint8Array(bytes), {
      headers: { "x-name": encodeURIComponent(name), "x-mime": encodeURIComponent(mime || "") },
    }),
    openExternal: (url) => invoke("desktop_external", { url }),
    cd: (lookup) => invoke("desktop_cd", { lookup: !!lookup }),
    cdEject: (drive) => invoke("desktop_cd_eject", { drive }),
    onCd: on("desktop:cd"),
  };

  // Ce que l'app Electron faisait côté fenêtre : F11, outils de développement,
  // pas de menu contextuel ni de recherche / impression du navigateur.
  addEventListener("keydown", (e) => {
    const key = e.key.toLowerCase();
    if (e.key === "F11") { e.preventDefault(); invoke("desktop_window", { action: "fullscreen" }); }
    else if (e.ctrlKey && e.shiftKey && key === "i") { e.preventDefault(); invoke("desktop_window", { action: "devtools" }); }
    else if (e.ctrlKey && (key === "f" || key === "p" || key === "g")) e.preventDefault();
  });
  // Branché après les scripts de la page : posé avant eux, il leur cachait le clic droit
  // (ils laissent de côté un clic déjà annulé).
  addEventListener("DOMContentLoaded", () => addEventListener("contextmenu", (e) => e.preventDefault()));

  // « Casque débranché : pause » : WebView2 ne montre à la page qu'une sortie anonyme.
  // Elle lit la liste de Windows, et apprend ses changements comme d'habitude.
  const media = navigator.mediaDevices;
  if (media) {
    media.enumerateDevices = async () => (await invoke("desktop_outputs")).map((deviceId) => ({ kind: "audiooutput", deviceId, label: "" }));
    listen("desktop:outputs", () => media.dispatchEvent(new Event("devicechange")));
  }
})();
