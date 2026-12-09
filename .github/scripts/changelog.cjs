// Le message de la fusion qui publie une version Windows → ce que l'app affiche dans « Sona X est là ».
// `notes` : la première ligne ; `changelog` : les puces (une puce coupée sur plusieurs lignes est recollée).
// Utilisé par windows.yml et windows-rust.yml pour écrire latest.json ; testé par tests/ui/maj.mjs.

function parseMessage(message) {
  const [first = "", ...rest] = String(message || "").replace(/\r/g, "").split("\n");
  const items = [];
  for (const line of rest) {
    const text = line.trim();
    if (!text || /^(co-authored-by|signed-off-by):/i.test(text) || text.startsWith("🤖")) continue;
    const bullet = line.match(/^[-*•]\s+(.*)$/);
    if (bullet) items.push(bullet[1].trim());
    else if (/^\s/.test(line) && items.length) items[items.length - 1] += ` ${text}`;
    else items.push(text);
  }
  return { notes: first.trim().slice(0, 300), changelog: items.slice(0, 12).map((t) => t.slice(0, 240)) };
}

module.exports = { parseMessage };
