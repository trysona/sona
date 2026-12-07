// « Télécharger » sur Windows : le clic lance l'installateur, sans passer par la page GitHub.
// Le nom du fichier porte la version : on demande à GitHub la plus récente au moment du clic.
(() => {
  const PAGE = "https://github.com/trysona/sona/releases/tag/windows";
  const API = "https://api.github.com/repos/trysona/sona/releases/tags/windows";
  const version = (a) => a.name.match(/^Sona-Setup-([\d.]+)\.exe$/)?.[1];
  document.addEventListener("click", async (e) => {
    const link = e.target.closest?.(`a[href="${PAGE}"]`);
    if (!link) return;
    e.preventDefault();
    try {
      const { assets } = await (await fetch(API)).json();
      const setup = assets.filter(version).sort((a, b) => version(b).localeCompare(version(a), undefined, { numeric: true }))[0];
      location.href = setup.browser_download_url;
    } catch {
      location.href = PAGE; // GitHub injoignable ou quota atteint : la page reste le recours.
    }
  });
})();
