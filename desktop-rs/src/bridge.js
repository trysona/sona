/* Pont `window.sonaDesktop`, à l'identique de desktop/src/preload.js : web/ ne change pas.
   Prototype : ce qui n'est pas encore porté répond « rien ». */
(() => {
  if (location.host !== "tauri.localhost") return;
  const info = __INFO__;
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const on = (channel) => (callback) => {
    const unlisten = listen(channel, (e) => callback(e.payload));
    return () => unlisten.then((stop) => stop());
  };
  const never = () => () => {};
  const nothing = async () => null;

  window.sonaDesktop = {
    ...info,
    report: (state) => invoke("desktop_state", { state }),
    reply: () => {},
    onCommand: on("desktop:command"),
    onWindow: on("desktop:window"),
    onDeepLink: on("desktop:deeplink"),
    window: {
      minimize: () => invoke("desktop_window", { action: "minimize" }),
      maximize: () => invoke("desktop_window", { action: "maximize" }),
      close: () => invoke("desktop_window", { action: "close" }),
    },
    openExternal: (url) => invoke("desktop_external", { url }),
    settings: async () => ({ mini: false, version: info.version, deviceName: "", deviceNameShown: info.deviceName, serverUrl: "", shortcuts: {}, shortcutActions: {}, shortcutsRefused: [] }),
    set: async () => true,
    openAuth: () => {},
    iphone: nothing,
    iphoneState: nothing,
    iphonePick: nothing,
    iphoneLogs: nothing,
    updates: nothing,
    onAuthDone: never,
    onRemoteClients: never,
    onMic: never,
    onMini: never,
    onGameMode: never,
    onTheme: never,
    onIphone: never,
    onUpdates: never,
    onOpen: never,
  };
})();
