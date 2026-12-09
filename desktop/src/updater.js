/* Mises à jour de Sona pour Windows (comme celles de CordLauncher).

   Chaque fusion sur master publie la version « windows » du dépôt avec un
   `latest.json` : numéro de version, installateur et son empreinte SHA-256.
   L'app le lit au démarrage, au retour sur la fenêtre puis toutes les 2 minutes :

   - « Rechercher automatiquement » (par défaut) : prévient une fois par
     version (notification + Réglages) ;
   - « Installer sans demander » : télécharge, vérifie l'empreinte, lance
     l'installateur en silence et Sona redémarre à jour.

   Version portable : pas d'installateur à relancer, on ouvre la page de
   téléchargement. */

const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const { spawn } = require("node:child_process");
const { app, net, shell } = require("electron");
const settings = require("./settings");
const { compareVersions } = require("./iphone");

const MANIFEST_URL = "https://github.com/trysona/sona/releases/download/windows/latest.json";
const RELEASE_PAGE = "https://github.com/trysona/sona/releases/tag/windows";
const EVERY = 120_000;
const AGAIN = 30_000; // au retour sur le PC ou sur la fenêtre : pas plus souvent que ça

const portable = !!process.env.PORTABLE_EXECUTABLE_FILE;

const model = {
  current: app.getVersion(),
  latest: null,        // { version, notes, date, setup: { url, sha256, size } }
  available: false,
  checking: false,
  lastCheck: null,
  downloading: null,   // 0 → 1
  error: null,
  portable,
};

let push = () => {};
let notify = () => {};
let beforeInstall = () => {};

function update(values) {
  Object.assign(model, values);
  push({ ...model, autoCheck: settings.get("updatesCheck") !== false, autoInstall: !!settings.get("updatesInstall") });
}

async function check({ manual = false } = {}) {
  if (model.checking) return model;
  update({ checking: true, error: null });
  try {
    const res = await net.fetch(`${MANIFEST_URL}?t=${Date.now()}`, { cache: "no-store" });
    if (!res.ok) throw new Error(res.status === 404 ? "Aucune version publiée pour l'instant." : `Serveur de mises à jour indisponible (code ${res.status}).`);
    const latest = await res.json();
    if (!latest?.version || !latest.setup?.url) throw new Error("Fichier de mise à jour illisible.");
    const available = compareVersions(latest.version, model.current) > 0;
    update({ latest, available, lastCheck: Date.now() });
    if (available) {
      if (!manual && settings.get("updatesInstall") && !portable) {
        install().catch(() => {});
      } else if (settings.get("updatesAnnounced") !== latest.version) {
        settings.set("updatesAnnounced", latest.version);
        notify(`Sona ${latest.version} est disponible`, latest.notes || (portable ? "Télécharge la nouvelle version portable depuis Réglages › Sona pour Windows." : "Réglages › Sona pour Windows › Mettre à jour (une minute, Sona redémarre)."));
      }
    }
  } catch (e) {
    const message = /^net::|fetch failed/i.test(e.message) ? "Impossible de joindre GitHub : vérifie ta connexion Internet, puis réessaie." : e.message;
    update({ error: manual ? message : null, lastCheck: Date.now() });
  } finally {
    update({ checking: false });
  }
  return model;
}

/** Télécharge l'installateur, vérifie son empreinte, l'exécute en silence et quitte. */
async function install() {
  if (portable) { shell.openExternal(RELEASE_PAGE); return; }
  if (model.downloading != null) return;
  // La version connue a pu être remplacée depuis la dernière recherche : on relit avant de télécharger (sinon 404).
  await check({ manual: true });
  if (model.downloading != null) return;
  const latest = model.latest;
  if (!latest?.setup?.url || !/^https:\/\//.test(latest.setup.url)) throw new Error("Aucune mise à jour à installer.");
  const dest = path.join(app.getPath("temp"), "Sona", `Sona-Setup-${latest.version}.exe`);
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  update({ downloading: 0, error: null });
  try {
    const res = await net.fetch(latest.setup.url);
    if (!res.ok || !res.body) throw new Error(`Téléchargement impossible (code ${res.status}).`);
    const total = Number(res.headers.get("content-length")) || latest.setup.size || 0;
    const hash = crypto.createHash("sha256");
    // Écriture par promesses : disque plein = message d'erreur (un flux le laissait planter ou bloquer l'app).
    const out = await fs.promises.open(dest, "w");
    let received = 0;
    let last = 0;
    try {
      for await (const chunk of res.body) {
        hash.update(chunk);
        received += chunk.length;
        await out.writeFile(chunk);
        if (total && Date.now() - last > 150) { last = Date.now(); update({ downloading: received / total }); }
      }
    } finally {
      await out.close();
    }
    const digest = hash.digest("hex");
    if (!latest.setup.sha256 || digest.toLowerCase() !== String(latest.setup.sha256).toLowerCase()) {
      fs.rmSync(dest, { force: true });
      throw new Error("Le fichier téléchargé ne correspond pas à la version publiée : mise à jour annulée.");
    }
    update({ downloading: 1 });
    // L'installateur ferme l'ancienne version, s'installe au même endroit
    // et relance Sona (`--force-run`).
    spawn(dest, ["/S", "--force-run"], { detached: true, stdio: "ignore", windowsHide: true }).unref();
    beforeInstall();
    setTimeout(() => app.quit(), 300);
  } catch (e) {
    update({ downloading: null, error: e.message });
    throw e;
  }
}

/** Réveil du PC, fenêtre rouverte : on revérifie si la dernière recherche date un peu. */
function maybeCheck() {
  if (!app.isPackaged || settings.get("updatesCheck") === false) return;
  if (!model.lastCheck || Date.now() - model.lastCheck > AGAIN) check();
}

function setOption(key, value) {
  settings.set(key, !!value);
  update({});
}

function init({ onState, onNotify, onBeforeInstall }) {
  push = onState;
  notify = onNotify;
  beforeInstall = onBeforeInstall;
  if (!app.isPackaged) return;
  setTimeout(() => settings.get("updatesCheck") !== false && check(), 5_000);
  setInterval(() => settings.get("updatesCheck") !== false && check(), EVERY);
}

const snapshot = () => ({ ...model, autoCheck: settings.get("updatesCheck") !== false, autoInstall: !!settings.get("updatesInstall") });

module.exports = { init, check, maybeCheck, install, setOption, snapshot, RELEASE_PAGE };
