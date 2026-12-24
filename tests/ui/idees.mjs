// SonaBox (boîte à idées) et Sonavis (notes des titres) dans un navigateur réel (faux Supabase : support.mjs).
//   node tests/ui/idees.mjs      (CHROMIUM_PATH facultatif ; SHOTS=dossier pour garder des captures)
import { createRequire } from "node:module";
import { startServer, routeApi } from "./support.mjs";

const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require("playwright")); } catch { ({ chromium } = require("playwright-core")); }

const results = [];
const errors = [];
let failed = 0;
const ok = (name, cond, detail = "") => { results.push(`${cond ? "ok  " : "FAIL"} ${name}${!cond && detail ? ` — ${detail}` : ""}`); if (!cond) failed++; };

const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined, args: ["--no-sandbox"] });

const track = { source: "deezer", source_id: "42", title: "Au DD", artist: "PNL", album: "Deux frères", cover_url: null, duration_seconds: 200 };
const bob = { username: "bob", display_name: "Bob", avatar_url: null };
const idea = (id, extra = {}) => ({
  id, title: `Idée ${id}`, body: "Un détail", category: "app", anonymous: false, author: bob, mine: false, status: "new",
  official: null, official_at: null, hidden: false, created_at: "2026-12-01T10:00:00Z", updated_at: "2026-12-01T10:00:00Z",
  votes: 3, voted: false, comments: 1, ...extra,
});
const ideas = [
  idea("a", { title: "Mode nuit <img src=x onerror=window.__xss=1>", status: "planned", official: "On y travaille.", official_at: "2026-12-02T10:00:00Z", votes: 12, voted: true }),
  idea("b", { title: "Minuteur de sommeil plus fin", anonymous: true, author: null, category: "playback", votes: 7 }),
  idea("c", { title: "Playlists à plusieurs en direct", status: "done", category: "social" }),
];
const reviews = {
  average: 4.2, count: 12, histogram: { 1: 0, 2: 1, 3: 1, 4: 4, 5: 6 }, mine: null, others: 2,
  items: [
    { id: "r1", rating: 4.5, body: "Un classique <b>absolu</b>.", hidden: false, mine: false, author: bob, created_at: "2026-12-01T10:00:00Z", updated_at: "2026-12-01T10:00:00Z" },
    { id: "r2", rating: 1.5, body: null, hidden: false, mine: false, author: { username: "carl" }, created_at: "2026-12-01T10:00:00Z", updated_at: "2026-12-01T10:00:00Z" },
  ],
};
const data = (extra = {}) => ({
  ideas_list: { total: 3, items: ideas }, reviews_for: reviews, idea_vote: 8, idea_save: "new-id",
  idea_get: { ...ideas[1], thread: [{ id: "k1", body: "Oui !", anonymous: true, author: null, mine: false, op: true, hidden: false, created_at: "2026-12-01T10:00:00Z" }] },
  staff_community: [{ id: "r1", kind: "review", title: "Au DD", text: "bof", rating: 1, hidden: true, anonymous: false, author: bob }],
  ...extra,
});
const profile = (role) => ({ id: "u1", username: "alice", display_name: null, avatar_url: null, bio: null, role, status: "active", status_reason: null, status_until: null, onboarding_completed: true, force_username_change: false, force_avatar_change: false, friend_code: "abc", created_at: "2026-01-01T00:00:00Z" });

async function open({ mock = {}, viewport = { width: 1280, height: 860 }, hash = "", reducedMotion = "no-preference" } = {}) {
  const srv = startServer();
  const ctx = await browser.newContext({ viewport, reducedMotion });
  const resume = JSON.stringify({ queue: [track], index: 0, who: "alice", position: 0, name: "", at: Date.now() });
  await ctx.addInitScript(({ m, resume }) => { window.__mock = m; localStorage.setItem("sona.resume", resume); }, { m: { session: true, rpcData: data(), ...mock }, resume });
  await routeApi(ctx, {});
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
  page.on("console", (m) => { if (m.type() === "error" && !/404|Failed to load|net::ERR|Failed to launch .sona:/.test(m.text())) errors.push(`console: ${m.text()}`); });
  await page.goto(`http://localhost:${srv.port}/web/${hash}`);
  const calls = (name) => page.evaluate((n) => window.__mock.rpcCalls.filter((c) => c[0] === n).map((c) => c[1]), name);
  const shot = async (file) => { if (process.env.SHOTS) { await page.waitForTimeout(900); await page.screenshot({ path: `${process.env.SHOTS}/${file}.png` }); } };
  return { page, calls, shot, close: async () => { await ctx.close(); srv.close(); } };
}
const wait = (page, ms = 250) => page.waitForTimeout(ms);
const hasScrollX = (page) => page.evaluate(() => document.documentElement.scrollWidth > document.documentElement.clientWidth + 1);
const openReviews = async (page) => {
  await page.waitForFunction(() => typeof state !== "undefined" && state.queue.length > 0);
  await page.evaluate(() => SonaVis.open(state.queue[state.index]));
  await page.waitForSelector(".sv-form, .sv-note");
};

// ── Accueil, menu, liste ────────────────────────────────────────────────────
{
  const t = await open();
  await t.page.waitForSelector("#sbx-home:not([hidden]) .sbx-card");
  ok("accueil : le bloc SonaBox montre des idées", (await t.page.locator("#sbx-home .sbx-card").count()) === 3);
  await t.page.locator("#sbx-home").scrollIntoViewIfNeeded();
  await t.shot("accueil");
  await t.page.click("#sb-more");
  ok("menu « Plus » : entrée SonaBox", (await t.page.locator(".plus button", { hasText: "SonaBox" }).count()) === 1);
  await t.page.locator(".plus button", { hasText: "SonaBox" }).click();
  await t.page.waitForSelector(".sbx-filters");
  const body = await t.page.locator("#content").innerText();
  ok("liste : statut, anonyme, réponse de l'équipe", /Prévue/.test(body) && /Anonyme/.test(body) && /l'équipe a répondu/.test(body), body.slice(0, 300));
  ok("liste : le texte des gens est échappé", (await t.page.evaluate(() => !window.__xss)) && (await t.page.locator(".sbx-card img").count()) === 0);
  await t.shot("sonabox");
  await t.page.click('[data-sort="new"]');
  await t.page.selectOption("[data-category]", "playback");
  await t.page.selectOption("[data-status]", "planned");
  await t.page.click("[data-mine]");
  await t.page.fill("[data-search]", "nuit");
  await wait(t.page, 600);
  const last = (await t.calls("ideas_list")).at(-1);
  ok("tri et filtres envoyés au serveur", last.p_sort === "new" && last.p_category === "playback" && last.p_status === "planned" && last.p_mine === true && last.p_search === "nuit", JSON.stringify(last));
  await t.page.click('.sbx-list [data-vote="b"]');
  await wait(t.page);
  ok("vote : envoyé et compté", (await t.calls("idea_vote"))[0]?.p_on === true && (await t.page.locator('[data-vote="b"] b').innerText()) === "8");

  await t.page.click("[data-new]");
  await t.page.waitForSelector(".sbx-form");
  ok("formulaire : signé par défaut, mention sur l'anonymat", (await t.page.isChecked('.sbx-form input[value="signed"]')) && /Sona garde quand même/.test(await t.page.locator(".sbx-sheet").innerText()));
  await t.page.fill('.sbx-form [name="title"]', "Un égaliseur");
  await t.page.fill('.sbx-form [name="body"]', "Par titre.");
  await t.page.click(".sbx-cats >> text=Écoute");
  await t.page.click(".sbx-who >> text=Anonyme");
  await t.shot("sonabox-formulaire");
  await t.page.click('.sbx-form button[type="submit"]');
  await wait(t.page, 400);
  const saved = (await t.calls("idea_save"))[0];
  ok("envoi anonyme", saved?.p_anonymous === true && saved.p_category === "playback" && saved.p_title === "Un égaliseur" && saved.p_id === null, JSON.stringify(saved));
  await t.close();
}

// ── Fiche d'une idée, vue par l'équipe ──────────────────────────────────────
{
  const t = await open({ hash: "#/idea/b", mock: { profile: profile("admin") } });
  await t.page.waitForSelector(".sbx-staff");
  ok("fiche : commentaire anonyme de l'auteur, sans nom", /Anonyme[\s\S]*auteur de l'idée/.test(await t.page.locator(".sbx-thread").innerText()));
  await t.page.selectOption('.sbx-staff [name="status"]', "done");
  await t.page.fill('.sbx-staff [name="official"]', "C'est fait.");
  await t.page.click('.sbx-staff button[type="submit"]');
  await wait(t.page, 400);
  const status = (await t.calls("staff_idea_status"))[0];
  ok("équipe : statut et réponse officielle", status?.p_status === "done" && status.p_official === "C'est fait.", JSON.stringify(status));
  await t.page.waitForSelector(".sbx-reply");
  await t.page.fill('.sbx-reply [name="body"]', "Merci");
  await t.page.click('.sbx-reply button[type="submit"]');
  await wait(t.page, 400);
  ok("commentaire envoyé, signé", (await t.calls("idea_comment"))[0]?.p_anonymous === false);
  await t.page.waitForSelector("[data-cflag]");
  await t.shot("sonabox-fiche");
  await t.page.click("[data-cflag]");
  await t.page.click('.sheet-wrap form button[type="submit"]');
  await wait(t.page);
  ok("signalement d'un commentaire", (await t.calls("content_report"))[0]?.p_kind === "idea_comment");
  await t.page.evaluate(() => { location.hash = "#/admin/community"; });
  await t.page.waitForSelector('[data-cview="hidden"]');
  await t.page.click('[data-cview="hidden"]');
  await t.page.waitForSelector("[data-piece]");
  await t.page.click("[data-piece]");
  await t.page.click("text=Rétablir");
  await t.page.fill('.admin-sheet [name="reason"]', "Faux positif");
  await t.page.click('.admin-sheet button[type="submit"]');
  await wait(t.page, 400);
  const action = (await t.calls("staff_content_action"))[0];
  ok("modération : rétablir avec un motif", action?.p_action === "restore" && action.p_kind === "review" && action.p_reason === "Faux positif", JSON.stringify(action));
  await t.close();
}

// ── Sonavis : lecteur, clavier, souris ──────────────────────────────────────
{
  const t = await open();
  await t.page.waitForFunction(() => typeof state !== "undefined" && state.queue.length > 0);
  await t.page.evaluate(() => openNowPlaying("lyrics"));
  await t.page.waitForSelector("#np .sv-chip b");
  ok("lecteur : la moyenne du titre", /4,2/.test(await t.page.locator("#np .sv-chip").first().innerText()));
  await t.shot("lecteur");
  await t.page.locator("#np .sv-chip").first().click();
  await t.page.waitForSelector(".sv-form");
  const area = t.page.locator('.sv-form [name="body"]'), submit = t.page.locator('.sv-form button[type="submit"]');
  ok("pas de commentaire sans note", (await area.isDisabled()) && (await submit.isDisabled()));
  ok("répartition et avis échappés", (await t.page.locator(".sv-histo li").count()) === 5 && /<b>absolu<\/b>/.test(await t.page.locator(".sv-list").innerText()));
  await t.shot("sonavis-vide");
  const slider = t.page.getByRole("slider", { name: /Ta note/ });
  await slider.focus();
  await t.page.keyboard.press("End");
  await wait(t.page, 100);
  ok("clavier : 5 étoiles, avec la gerbe", (await t.page.locator(".rate.fx-5").count()) === 1);
  await t.page.waitForTimeout(450);
  if (process.env.SHOTS) await t.page.screenshot({ path: `${process.env.SHOTS}/sonavis-5.png` });
  await t.page.keyboard.press("ArrowLeft");
  ok("clavier : la demi-étoile se lit", (await slider.getAttribute("aria-valuetext")) === "4,5 sur 5, Excellent", await slider.getAttribute("aria-valuetext"));
  ok("la note débloque le commentaire", !(await area.isDisabled()) && !(await submit.isDisabled()));
  const third = await t.page.locator(".rate-stars .st").nth(2).boundingBox();
  await t.page.mouse.click(third.x + third.width * 0.25, third.y + third.height / 2);
  ok("souris : moitié gauche = demi-étoile", (await slider.inputValue()) === "2.5" && (await t.page.locator(".rate-stars > .stars.tone-3").count()) === 1);
  await area.fill("Pas mal.");
  await t.shot("sonavis-note");
  await submit.click();
  await wait(t.page, 400);
  const review = (await t.calls("review_save"))[0];
  ok("avis publié", review?.p_rating === 2.5 && review.p_body === "Pas mal." && review.p_track === "deezer:42", JSON.stringify(review));
  await t.page.locator("[data-flag]").first().click();
  await t.page.locator('.sheet-wrap form.ask button[type="submit"]').click();
  await wait(t.page);
  ok("signalement d'un avis", (await t.calls("content_report"))[0]?.p_id === "r1");
  await t.close();
}

{
  const t = await open({ reducedMotion: "reduce" });
  await openReviews(t.page);
  await t.page.getByRole("slider", { name: /Ta note/ }).focus();
  await t.page.keyboard.press("Home");
  ok("clavier : 0 étoile se choisit", /^0 sur 5/.test(await t.page.getByRole("slider", { name: /Ta note/ }).getAttribute("aria-valuetext")) && !(await t.page.locator('.sv-form button[type="submit"]').isDisabled()));
  await t.page.keyboard.press("End");
  ok("mouvement réduit : aucune animation", (await t.page.locator('[class*="fx-"]').count()) === 0);
  ok("menu du titre : entrée Sonavis", await t.page.evaluate(() => { document.querySelector(".sheet-wrap")?.close(); trackMenu(state.queue[0]); return document.body.innerText.includes("Sonavis"); }));
  await t.close();
}

// ── Invité, mobile, serveur pas à jour ──────────────────────────────────────
{
  const t = await open({ mock: { anonymous: true, email: null }, viewport: { width: 390, height: 780 }, hash: "#/ideas" });
  await t.page.waitForSelector(".sbx-card");
  ok("invité : il lit, on le lui dit", /Crée un compte/.test(await t.page.locator("#content").innerText()));
  ok("mobile : pas de défilement horizontal (liste)", !(await hasScrollX(t.page)));
  await t.shot("mobile-sonabox");
  await openReviews(t.page);
  ok("invité : pas de formulaire de note", (await t.page.locator(".sv-form").count()) === 0 && (await t.page.locator(".sv-item").count()) === 2);
  await t.close();
}

{
  const t = await open({ viewport: { width: 390, height: 780 } });
  await t.page.waitForFunction(() => typeof state !== "undefined" && state.queue.length > 0);
  await t.page.evaluate(() => openNowPlaying("art"));
  await t.page.waitForSelector("#np .sv-chip b");
  await t.shot("mobile-lecteur");
  await openReviews(t.page);
  await t.page.locator(".rate-stars .st").nth(3).click();
  ok("mobile : les cinq étoiles tiennent dans la feuille", await t.page.evaluate(() => { const r = document.querySelector(".rate-stars .stars").getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth; }));
  await t.shot("mobile-sonavis");
  await t.page.locator(".sv-item").last().scrollIntoViewIfNeeded();
  await t.shot("mobile-sonavis-avis");
  await t.close();
}

{
  const t = await open({ mock: { rpcData: {} } });
  await t.page.waitForSelector("#sbx-home", { state: "attached" });
  await wait(t.page, 600);
  ok("base pas encore migrée : le bloc d'accueil reste caché", await t.page.locator("#sbx-home").isHidden());
  await t.close();
}

await browser.close();
console.log(results.join("\n"));
if (errors.length) console.log(`\nErreurs JavaScript :\n${errors.join("\n")}`);
console.log(`\n${results.length - failed}/${results.length} réussis`);
process.exit(failed || errors.length ? 1 : 0);
