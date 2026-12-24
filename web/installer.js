// Page de présentation : tout bouton « installer » télécharge tout de suite et ouvre le pas-à-pas de l'appareil et du
// navigateur reconnus. Textes en français et en anglais (les autres langues voient l'anglais).
"use strict";
(() => {
  // Ouverte depuis l'icône de l'écran d'accueil (anciens iOS : c'est la page ajoutée qui s'ouvre) : droit à l'appli.
  if (matchMedia("(display-mode: standalone)").matches || navigator.standalone === true) return location.replace("/?source=pwa");

  /** Appareil et navigateur d'après la signature du navigateur. */
  function detect(ua, touches = 0) {
    const ios = /iPhone|iPad|iPod/.test(ua) || (/Macintosh/.test(ua) && touches > 1);
    // Une télé se présente comme Android : on la reconnaît à son nom (Fire TV : « AFT… », Sony : « BRAVIA »).
    const tv = /GoogleTV|Android TV|Android[^)]*(\bTV\b|BRAVIA|\bAFT[A-Z0-9]+\b|Chromecast)/.test(ua);
    const os = ios ? "ios" : tv ? "tv" : /Android/.test(ua) ? "android" : /Windows/.test(ua) ? "windows" : "";
    // Navigateur intégré à une autre appli : ni installation ni ajout à l'écran d'accueil.
    const inApp = /FBAN|FBAV|Instagram|Snapchat|TikTok|musical_ly|BytedanceWebview|Line\/|Twitter|LinkedInApp|GSA\/|; wv\)/.test(ua) || (ios && !/Safari\//.test(ua));
    const browser = /EdgiOS|EdgA|Edg\//.test(ua) ? "Edge" : /SamsungBrowser/.test(ua) ? "Samsung Internet" : /OPiOS|OPT\/|OPR\//.test(ua) ? "Opera"
      : /FxiOS|Firefox/.test(ua) ? "Firefox" : /CriOS|Chrome\//.test(ua) ? "Chrome" : "Safari";
    return { os, ipad: ios && !/iPhone|iPod/.test(ua), browser, inApp };
  }

  const TEXT = {
    fr: {
      close: "Fermer", again: "Relancer le téléchargement", copy: "Copier le lien", copied: "Lien copié", started: "Le téléchargement démarre.",
      win_title: "Installer Sona sur Windows", and_title: "Installer Sona sur Android", ios_title: "Ajouter Sona sur {device}",
      win_elsewhere: "Ce fichier s'installe sur un PC Windows.", and_elsewhere: "Ce fichier s'installe sur un téléphone Android : ouvre trysona.fr dessus.",
      ios_elsewhere: "Sur ton iPhone ou ton iPad, ouvre trysona.fr dans Safari, puis :",
      inapp: "Tu es dans le navigateur d'une autre appli, qui ne permet pas l'installation. Ouvre trysona.fr dans {browser} (menu ··· puis « Ouvrir dans le navigateur », ou copie le lien).",
      win_dl: { Edge: "Le fichier apparaît en haut à droite d'Edge. S'il est retenu, ouvre ··· puis « Conserver ».", Chrome: "Le fichier apparaît derrière l'icône des téléchargements, en haut à droite de Chrome.", Firefox: "Le fichier apparaît derrière la flèche des téléchargements, en haut à droite de Firefox.", other: "Le fichier arrive dans ton dossier Téléchargements." },
      win: ["Ouvre le fichier Sona-Setup.", "Si Windows affiche « Windows a protégé votre ordinateur », clique « Informations complémentaires » puis « Exécuter quand même ».", "Laisse l'installation se terminer : Sona s'ouvre.", "Connecte-toi : ton navigateur s'ouvre pour confirmer, puis revient à Sona. Les mises à jour se font ensuite toutes seules."],
      and: ["Ouvre le fichier Sona-android.apk depuis la notification de téléchargement (ou le dossier Téléchargements).", "Si Android bloque l'installation, touche « Paramètres », autorise {browser}, puis reviens en arrière.", "Touche « Installer ». Si Play Protect demande une confirmation, c'est parce que Sona ne vient pas du Play Store.", "Si Android affiche « Application non installée », désinstalle l'ancienne version de Sona, puis recommence.", "Ouvre Sona et connecte-toi."],
      share: { Safari: "Touche Partager, le carré avec une flèche vers le haut, en bas de l'écran (sur iOS 26, il peut être dans le menu ···).", SafariPad: "Touche Partager, le carré avec une flèche vers le haut, en haut à droite.", Chrome: "Touche Partager, à droite de la barre d'adresse.", Edge: "Touche le menu ··· en bas, puis « Partager ».", Firefox: "Touche le menu ☰, puis « Partager ».", other: "Ouvre le menu de {browser}, puis « Partager »." },
      tv_title: "Installer Sona sur Android TV", tv_here: "Le téléchargement démarre.", tv_elsewhere: "Sur la télé, avec la télécommande (Android TV, Google TV ou Fire TV) :", guide: "Guide complet", apk: "Télécharger l'APK",
      tv: ["Installe l'application gratuite Downloader depuis le Play Store de la télé (ou l'Appstore Amazon).", "Autorise-la à installer des applications : réglage « Sources inconnues » (sur Fire TV, dans « Options pour les développeurs »).", "Dans Downloader, saisis trysona.fr/tv.apk, puis choisis « Installer ».", "Ouvre Sona, puis touche « Autoriser » sur ton téléphone (même Wi-Fi) ou scanne le QR code."],
      ios: ["Descends dans la liste et choisis « Sur l'écran d'accueil » (sinon « Plus » ou « Modifier les actions »).", "Laisse « Ouvrir comme app web » activé si on te le propose, puis touche « Ajouter ».", "Ouvre Sona depuis la nouvelle icône, pas depuis le navigateur.", "Connecte-toi avec ton mot de passe ou le code à 6 chiffres reçu par e-mail."],
    },
    en: {
      close: "Close", again: "Download again", copy: "Copy link", copied: "Link copied", started: "Your download is starting.",
      win_title: "Install Sona on Windows", and_title: "Install Sona on Android", ios_title: "Add Sona to your {device}",
      win_elsewhere: "This file installs on a Windows PC.", and_elsewhere: "This file installs on an Android phone: open trysona.fr on it.",
      ios_elsewhere: "On your iPhone or iPad, open trysona.fr in Safari, then:",
      inapp: "You are in another app's built-in browser, which cannot install. Open trysona.fr in {browser} (··· menu, then “Open in browser”, or copy the link).",
      win_dl: { Edge: "The file shows at the top right of Edge. If it is held back, open ··· then “Keep”.", Chrome: "The file is behind the downloads icon at the top right of Chrome.", Firefox: "The file is behind the downloads arrow at the top right of Firefox.", other: "The file lands in your Downloads folder." },
      win: ["Open the Sona-Setup file.", "If Windows says “Windows protected your PC”, click “More info” then “Run anyway”.", "Let the installation finish: Sona opens.", "Sign in: your browser opens to confirm, then returns to Sona. Updates then install by themselves."],
      and: ["Open Sona-android.apk from the download notification (or the Downloads folder).", "If Android blocks it, tap “Settings”, allow {browser}, then go back.", "Tap “Install”. Play Protect may ask to confirm because Sona does not come from the Play Store.", "If Android says “App not installed”, uninstall the old version of Sona, then try again.", "Open Sona and sign in."],
      share: { Safari: "Tap Share, the square with an upward arrow, at the bottom (on iOS 26 it may be inside the ··· menu).", SafariPad: "Tap Share, the square with an upward arrow, at the top right.", Chrome: "Tap Share, on the right of the address bar.", Edge: "Tap the ··· menu at the bottom, then “Share”.", Firefox: "Tap the ☰ menu, then “Share”.", other: "Open the {browser} menu, then “Share”." },
      tv_title: "Install Sona on Android TV", tv_here: "Your download is starting.", tv_elsewhere: "On the TV, with the remote (Android TV, Google TV or Fire TV):", guide: "Full guide", apk: "Download the APK",
      tv: ["Install the free Downloader app from the TV's Play Store (or the Amazon Appstore).", "Allow it to install apps: the “Unknown sources” setting (on Fire TV, under “Developer options”).", "In Downloader, type trysona.fr/tv.apk, then choose “Install”.", "Open Sona, then tap “Autoriser” (Allow) on your phone (same Wi-Fi) or scan the QR code."],
      ios: ["Scroll the list and choose “Add to Home Screen” (otherwise “More” or “Edit Actions”).", "Leave “Open as Web App” on if offered, then tap “Add”.", "Open Sona from the new icon, not from the browser.", "Sign in with your password or the 6-digit code sent by email."],
    },
  };

  /** Titre, remarque et étapes pour le fichier demandé (`windows`, `android`, `tv` ou `ios`) sur l'appareil `d`. */
  function guide(target, d, t) {
    const put = (s) => s.replace("{browser}", d.browser).replace("{device}", d.os === "ios" && d.ipad ? "iPad" : "iPhone");
    const here = d.os === target;
    const out = { title: put(t[`${{ windows: "win", android: "and", tv: "tv", ios: "ios" }[target]}_title`]), note: "", steps: [], copy: false };
    if (target === "tv") {
      out.note = here ? t.tv_here : t.tv_elsewhere;
      out.steps = t.tv;
    } else if (target === "ios") {
      if (here && d.inApp) return { ...out, note: t.inapp.replace("{browser}", "Safari"), copy: true };
      out.note = here ? "" : t.ios_elsewhere;
      const share = !here ? t.share.Safari : t.share[d.browser === "Safari" && d.ipad ? "SafariPad" : d.browser] || t.share.other;
      out.steps = [share, ...t.ios].map(put);
    } else if (target === "android") {
      if (here && d.inApp) return { ...out, note: t.inapp.replace("{browser}", "Chrome"), copy: true };
      out.note = here ? t.started : t.and_elsewhere;
      out.steps = t.and.map(put);
    } else {
      out.note = here ? t.started : t.win_elsewhere;
      out.steps = [t.win_dl[d.browser] || t.win_dl.other, ...t.win];
    }
    return out;
  }
  window.SonaInstall = { detect, guide, TEXT };

  const device = detect(navigator.userAgent, navigator.maxTouchPoints);
  const WINDOWS = 'a[href$="/releases/tag/windows"]', ANDROID = 'a[href$="/Sona-android.apk"]', TV = 'a[href$="/Sona-TV.apk"]';

  function show(target, href) {
    const t = TEXT[document.documentElement.lang === "fr" ? "fr" : "en"];
    const g = guide(target, device, t);
    const box = document.createElement("dialog");
    box.className = "tuto";
    box.innerHTML = '<h2></h2><p></p><ol></ol><div class="tuto-end"></div>';
    box.querySelector("h2").textContent = g.title;
    box.querySelector("p").textContent = g.note;
    box.querySelector("p").hidden = !g.note;
    for (const step of g.steps) box.querySelector("ol").appendChild(document.createElement("li")).textContent = step;
    const end = box.querySelector(".tuto-end");
    const button = (label, cls, run) => { const b = end.appendChild(document.createElement("button")); b.type = "button"; b.className = cls; b.textContent = label; b.onclick = () => run(b); };
    if (g.copy) button(t.copy, "btn", (b) => navigator.clipboard?.writeText("https://trysona.fr/").then(() => (b.textContent = t.copied)));
    else if (href) { const a = end.appendChild(document.createElement("a")); a.className = "btn line"; a.href = href; a.textContent = target === "tv" && device.os !== "tv" ? t.apk : t.again; a.dataset.again = ""; }
    if (target === "tv") { const a = end.appendChild(document.createElement("a")); a.className = "btn line"; a.href = "/tv"; a.textContent = t.guide; }
    button(t.close, g.copy ? "btn line" : "btn", () => box.close());
    box.onclose = () => box.remove();
    document.body.appendChild(box);
    box.showModal();
  }

  document.addEventListener("click", (e) => {
    const link = e.target.closest?.("a");
    if (!link || link.hasAttribute("data-again")) return;
    // « Télécharger » de l'en-tête et grand bouton : le fichier du système reconnu, sans détour.
    if (link.matches("[data-get], [data-cta]") && device.os) {
      if (device.os === "ios") { e.preventDefault(); return show("ios"); }
      if (link.matches("[data-get]")) { e.preventDefault(); return document.querySelector(`.os ${{ windows: WINDOWS, android: ANDROID, tv: "[data-tv]" }[device.os]}`).click(); }
    }
    if (link.matches("[data-install]")) { e.preventDefault(); return show("ios"); }
    // La carte « Android TV » : le pas-à-pas d'abord (le fichier s'installe sur la télé, pas sur cet appareil).
    if (link.matches("[data-tv]")) { e.preventDefault(); return show("tv", document.querySelector("footer " + TV)?.href); }
    // Navigateur d'une autre appli : le téléchargement échouerait, on explique d'abord.
    const target = link.matches(WINDOWS) ? "windows" : link.matches(ANDROID) ? "android" : link.matches(TV) ? "tv" : "";
    if (!target) return;
    if (target === "android" && device.os === "android" && device.inApp) e.preventDefault();
    show(target, link.href);
  });
})();
