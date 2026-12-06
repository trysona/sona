// Essai dans un navigateur : node serve.mjs → http://localhost:5199/mock.html
import { createServer } from "node:http"; import { readFileSync, existsSync } from "node:fs";
const here = new URL(".", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1"), web = here + "../../web/";
const types = { html: "text/html", css: "text/css", js: "text/javascript", jpg: "image/jpeg", woff2: "font/woff2" };
createServer((req, res) => {
  const name = decodeURIComponent(req.url.split("?")[0]).slice(1);
  const file = [here + name, web + name].find((f) => name && existsSync(f));
  if (!file) { res.writeHead(404).end(); return; }
  res.writeHead(200, { "content-type": types[name.split(".").pop()] || "application/octet-stream", "access-control-allow-origin": "*" }).end(readFileSync(file));
}).listen(5199);
