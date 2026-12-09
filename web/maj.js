/* Nouvelle version de Sona pour Windows : une grande fenêtre avec ce qui change. Le texte vient de GitHub : le message
   de la fusion qui a publié la version, recopié dans latest.json (notes = le titre, changelog = les puces).
   Une fois par version et par appareil ; la pastille et Réglages > Mises à jour restent pour y revenir. */

"use strict";

const SonaUpdate = (() => {
  const SEEN = "sona.updateSeen";
  let sheet = null, last = null, ready = false, waiting = false;

  /** À ouvrir ? Une version disponible que cet appareil n'a pas encore vue. */
  const wanted = (u, seen) => !!(u?.available && u.latest?.version && u.latest.version !== seen);

  /** Ce qui change : les puces du message de la version, à défaut son titre. */
  const changes = (latest) => (latest?.changelog?.length ? latest.changelog : latest?.notes ? [latest.notes] : []);

  function body(u) {
    const v = u.latest;
    const list = changes(v);
    const when = v.date ? since(v.date) : "";
    const pct = Math.round((u.downloading || 0) * 100);
    return `<div class="upd-head"><span class="upd-icon">${icons.download}</span>
        <div><h2 class="sheet-title">Sona ${esc(v.version)} est là</h2>
        <p class="upd-sub">${when ? `Publiée ${/^\d/.test(when) ? "le " : ""}${esc(when)} · ` : ""}tu as la ${esc(u.current)}</p></div></div>
      ${v.changelog?.length && v.notes ? `<p class="upd-lead">${esc(v.notes)}</p>` : ""}
      ${list.length ? `<ul class="upd-list">${list.map((t) => `<li>${esc(t)}</li>`).join("")}</ul>` : ""}
      ${u.downloading != null
        ? `<div class="upd-progress" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${pct}"><i style="width:${pct}%"></i></div>
           <p class="upd-sub">${pct < 100 ? `Téléchargement… ${pct} %` : "Installation : Sona redémarre dans un instant."}</p>`
        : `${u.error ? `<p class="upd-error" role="alert">${esc(u.error)}</p>` : ""}
           <div class="pill-row"><button class="btn ghost" data-later>Plus tard</button>
           <button class="btn" data-install>${u.error ? "Réessayer" : u.portable ? "Télécharger" : "Mettre à jour maintenant"}</button></div>`}`;
  }

  function bind() {
    $("[data-later]", sheet)?.addEventListener("click", () => sheet.close());
    // Une erreur d'installation arrive aussi par l'état (affichée dans la fenêtre) : rien de plus à dire ici.
    $("[data-install]", sheet)?.addEventListener("click", () => desktop.updates("install").catch(() => {}));
  }

  /** À chaque état reçu de l'app (toutes les 2 minutes, et à chaque étape du téléchargement). */
  function sync(u) {
    last = u;
    // Au démarrage, la page d'accueil se pose d'abord : ouvrir une page ferme toute feuille déjà ouverte.
    if (!ready) {
      if (!waiting) { waiting = true; setTimeout(() => { ready = true; sync(last); }, 1500); }
      return;
    }
    if (sheet && !sheet.isConnected) sheet = null;
    if (sheet) {
      if (!u?.available) return sheet.close(); // déjà installée, ou version retirée
      $(".sheet-body", sheet).innerHTML = body(u);
      return bind();
    }
    if (!wanted(u, store.get(SEEN))) return;
    // Jamais par-dessus un autre écran (menu, récap, connexion) : au prochain état.
    if (document.querySelector(".sheet-wrap, .sd, .recap, .auth")) return;
    store.set(SEEN, u.latest.version);
    sheet = openSheet(body(u), { cls: "upd-sheet", onClose: () => { sheet = null; } });
    bind();
  }

  return { sync, wanted, changes };
})();
