// Injecté dans la fenêtre Exportify : se connecter si besoin, puis exporter la playlist demandée.
(() => {
  if (location.hostname !== "exportify.net") return; // la page de connexion de Spotify reste intacte
  const id = "__PLAYLIST__";
  let note, waited = 0;
  const say = (text) => {
    if (!note) {
      note = document.body.appendChild(document.createElement("p"));
      note.id = "sona-note";
      note.style.cssText = "position:fixed;left:0;right:0;bottom:0;margin:0;padding:14px;background:#111;color:#fff;text-align:center;z-index:9999";
    }
    note.textContent = text;
  };
  const timer = setInterval(() => {
    if (!document.body) return;
    const link = [...document.querySelectorAll("#playlists a")].find((a) => new URL(a.href).pathname === `/playlist/${id}`);
    if (link) {
      clearInterval(timer);
      say("Sona récupère ta playlist, cette fenêtre se fermera toute seule.");
      link.closest("tr").querySelector("button").click();
      return;
    }
    if (document.querySelector("#playlists tr")) return say("Cette playlist n'est pas dans ta bibliothèque Spotify : ajoute-la dans Spotify, puis recommence.");
    say("Connecte-toi à Spotify si on te le demande : Sona s'occupe du reste.");
    const login = document.getElementById("loginButton");
    // Attendre un peu : au retour de Spotify, le bouton reste affiché le temps que la session s'ouvre.
    if (login?.offsetParent && ++waited === 8 && !sessionStorage.sonaLogin) {
      sessionStorage.sonaLogin = "1"; // une seule fois : pas de boucle si la connexion échoue
      login.click();
    }
  }, 500);
})();
