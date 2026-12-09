/* Lecteur de CD audio. Un programme à part (sona-cd.exe, Rust : même code que l'app Tauri) lit le lecteur ;
   l'app lui parle en HTTP local avec une clé secrète qu'elle est seule à connaître. La page, elle, lit les pistes
   à `app://sona/__cd/audio/E/<début>/<secteurs>` : un WAV servi à la demande, plages d'octets comprises. */

const path = require("node:path");
const fs = require("node:fs");
const { spawn } = require("node:child_process");

const PREFIX = "/__cd/";
let child = null;
let started = null; // Promise<{ port, token }>
let changed = () => {};
let timer = null;

/** Une ligne de la sortie du programme : `{"ready":true,"port":…,"token":…}` ou `{"changed":true}`. */
function parseLine(line) {
  try {
    const message = JSON.parse(line);
    return message && typeof message === "object" ? message : null;
  } catch { return null; }
}

/** L'adresse que la page demande → celle du programme, ou null si ce n'est pas une piste (`audio/E/début/secteurs`). */
function target(port, token, pathname) {
  const rest = decodeURIComponent(pathname).slice(PREFIX.length);
  return /^audio\/[A-Za-z]\/\d+\/\d+$/.test(rest) ? `http://127.0.0.1:${port}/${token}/${rest}` : null;
}

/** Les pistes d'un disque lues par la page : leur chemin devient une adresse `app://`. */
const withUrls = (disc) => ({ ...disc, tracks: (disc.tracks || []).map((t) => ({ ...t, url: `app://sona${PREFIX}${t.url}` })) });

function binary() {
  const { app } = require("electron");
  return app.isPackaged ? path.join(process.resourcesPath, "sona-cd.exe") : path.join(__dirname, "..", "cd", "target", "release", "sona-cd.exe");
}

function start() {
  if (started) return started;
  started = new Promise((resolve, reject) => {
    const exe = binary();
    if (process.platform !== "win32" || !fs.existsSync(exe)) return reject(new Error("Le lecteur de CD n'est pas dans cette version de Sona."));
    const { app } = require("electron");
    const proc = spawn(exe, ["--data", app.getPath("userData")], { stdio: ["pipe", "pipe", "ignore"], windowsHide: true });
    child = proc;
    let pending = "";
    const giveUp = setTimeout(() => { reject(new Error("Le lecteur de CD ne répond pas.")); proc.kill(); }, 10_000);
    proc.stdout.setEncoding("utf8").on("data", (chunk) => {
      pending += chunk;
      for (let i = pending.indexOf("\n"); i >= 0; i = pending.indexOf("\n")) {
        const message = parseLine(pending.slice(0, i));
        pending = pending.slice(i + 1);
        if (message?.ready) { clearTimeout(giveUp); resolve({ port: message.port, token: message.token }); }
        // Plusieurs signaux d'affilée (lecteur et disque) : une seule relecture.
        else if (message?.changed) { clearTimeout(timer); timer = setTimeout(changed, 400); }
      }
    });
    proc.once("error", (e) => { clearTimeout(giveUp); reject(e); });
    proc.once("exit", () => {
      clearTimeout(giveUp);
      if (child === proc) { child = null; started = null; } // la prochaine demande le relance
      reject(new Error("Le lecteur de CD s'est arrêté."));
    });
  });
  started.catch(() => {});
  return started;
}

const base = ({ port, token }) => `http://127.0.0.1:${port}/${token}`;

/** Le disque inséré : pistes et, si `lookup`, titres trouvés chez MusicBrainz. */
async function scan(lookup) {
  const { net } = require("electron");
  const res = await net.fetch(`${base(await start())}/scan?lookup=${lookup ? 1 : 0}`);
  if (!res.ok) throw new Error(`Lecteur de CD indisponible (code ${res.status}).`);
  return withUrls(await res.json());
}

async function eject(drive) {
  const { net } = require("electron");
  const letter = String(drive || "").charAt(0);
  if (!/^[A-Za-z]$/.test(letter)) throw new Error("Lecteur inconnu.");
  const res = await net.fetch(`${base(await start())}/eject/${letter}`, { method: "POST" });
  if (!res.ok) throw new Error((await res.text()) || "Éjection impossible.");
}

/** La plage demandée par la page (`bytes=début-fin`, fin facultative) dans un fichier de `total` octets : [début, fin], ou null
    si elle est hors du fichier. Sans plage : tout le fichier. */
function plan(header, total) {
  const m = /^bytes=(\d+)-(\d*)$/.exec(header || "");
  if (!m) return total > 0 ? [0, total - 1] : null;
  const from = Number(m[1]), to = Math.min(m[2] === "" ? total - 1 : Number(m[2]), total - 1);
  return from < total && from <= to ? [from, to] : null;
}

/** Au plus 384 Ko par demande au programme : le son démarre sans attendre le reste du disque. */
const SLICE = 384 * 1024;

/** Réponse à `app://sona/__cd/…`. Le programme ne rend que des tranches ; la page, elle, doit voir la piste entière
    (sinon elle croit qu'elle dure 2 secondes) : on lui répond avec toute la plage demandée, recollée tranche par tranche. */
async function serve(request) {
  const { net } = require("electron");
  const found = await start().catch(() => null);
  const url = found && target(found.port, found.token, new URL(request.url).pathname);
  if (!url) return new Response("", { status: found ? 404 : 503 });
  const slice = (from, to) => net.fetch(url, { headers: { Range: `bytes=${from}-${to}` } });
  const asked = request.headers.get("range");
  const first = await slice(0, 0); // pour connaître la taille
  const total = Number(/\/(\d+)$/.exec(first.headers.get("content-range") || "")?.[1]);
  if (first.status !== 206 || !total) return new Response("", { status: first.status === 404 ? 404 : 502 });
  const range = plan(asked, total);
  if (!range) return new Response("", { status: 416, headers: { "Content-Range": `bytes */${total}` } });
  const [from, to] = range;
  let at = from;
  let stopped = false;
  const body = new ReadableStream({
    async pull(controller) {
      if (stopped || at > to) return controller.close();
      const res = await slice(at, Math.min(at + SLICE - 1, to));
      if (res.status !== 206) return controller.error(new Error("Lecture du CD interrompue."));
      const data = new Uint8Array(await res.arrayBuffer());
      if (!data.length) return controller.error(new Error("Lecture du CD interrompue."));
      at += data.length;
      controller.enqueue(data);
    },
    cancel() { stopped = true; },
  });
  const headers = { "Content-Type": "audio/wav", "Accept-Ranges": "bytes", "Content-Length": String(to - from + 1) };
  if (!asked) return new Response(body, { status: 200, headers });
  return new Response(body, { status: 206, headers: { ...headers, "Content-Range": `bytes ${from}-${to}/${total}` } });
}

function init({ onChange }) { changed = onChange; }

/** À la fermeture de l'app : on ferme l'entrée du programme, qui s'arrête avec elle. */
function stop() { child?.stdin.end(); child?.kill(); }

module.exports = { init, scan, eject, serve, stop, parseLine, target, withUrls, plan, PREFIX };
