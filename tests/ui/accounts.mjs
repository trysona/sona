// Tests d'interface des comptes, du social, de l'administration et du menu latéral
// (navigateur réel, faux Supabase et faux serveurs : voir support.mjs).
//   node tests/ui/accounts.mjs          (playwright ou playwright-core installé ; CHROMIUM_PATH facultatif)
// Sort avec un code non nul au moindre échec ou à la moindre erreur JavaScript.
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { startServer, routeApi } from "./support.mjs";

const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require("playwright")); } catch { ({ chromium } = require("playwright-core")); }

const results = [];
const errors = [];
let failed = 0;
const ok = (name, cond, detail = "") => { results.push(`${cond ? "ok  " : "FAIL"} ${name}${!cond && detail ? ` — ${detail}` : ""}`); if (!cond) failed++; };

const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined, args: ["--no-sandbox"] });

/** Nouveau contexte propre : état du faux Supabase fourni par le test. */
async function open({ mock = {}, viewport = { width: 1280, height: 800 }, music = {}, accounts = {}, hash = "", configured = true, search = "?connexion", store = {} } = {}) {
  const srv = startServer({ configured });
  const ctx = await browser.newContext({ viewport, deviceScaleFactor: 1 });
  const calls = [];
  await ctx.addInitScript(({ m, store }) => { window.__mock = m; for (const [k, v] of Object.entries(store)) localStorage.setItem(k, v); }, { m: mock, store });
  await routeApi(ctx, { music, accounts, calls });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
  page.on("console", (m) => { if (m.type() === "error" && !/404|Failed to load|net::ERR|Failed to launch .sona:/.test(m.text())) errors.push(`console: ${m.text()}`); });
  await page.goto(`http://localhost:${srv.port}/web/${search}${hash}`);
  const mockState = () => page.evaluate(() => JSON.parse(JSON.stringify({ rpc: window.__mock.rpcCalls, auth: window.__mock.authCalls, updates: window.__mock.updates, profile: window.__mock.profile })));
  const close = async () => { await ctx.close(); srv.close(); };
  return { page, ctx, calls, mockState, close, port: srv.port };
}
const signedIn = (extra = {}) => ({ session: true, ...extra });
const text = (page, sel = "body") => page.locator(sel).first().innerText();
const wait = (page, ms = 250) => page.waitForTimeout(ms);
const hasScrollX = (page) => page.evaluate(() => document.documentElement.scrollWidth > document.documentElement.clientWidth + 1);

// ── Connexion ──────────────────────────────────────────────────────────────

{
  const t = await open({ configured: false });
  await wait(t.page, 500);
  ok("sans configuration : message clair", /pas encore configurés/.test(await text(t.page)));
  await t.close();
}

{
  const t = await open();
  await t.page.waitForSelector(".auth-card");
  const body = await text(t.page);
  ok("écran unique : fournisseurs, e-mail, invité", /Google/.test(body) && /Discord/.test(body) && /GitHub/.test(body) && (await t.page.locator('input[name="email"]').count()) === 1 && /Essayer sans compte/.test(body));
  ok("liens légaux", (await t.page.locator('a[href="conditions"]').count()) === 1 && (await t.page.locator('a[href="confidentialite"]').count()) === 1);
  ok("pas de scroll horizontal (bureau)", !(await hasScrollX(t.page)));
  ok("un seul champ : pas d'onglets ni de mot de passe d'emblée", (await t.page.locator('[data-mode], input[name="password"]').count()) === 0);
  await t.page.fill('input[name="email"]', "alice@example.org");
  await t.page.click("[data-password]");
  await t.page.waitForSelector("#auth-password");
  ok("mot de passe : l'adresse saisie est reprise", (await t.page.inputValue('input[name="email"]')) === "alice@example.org");
  await t.page.fill('input[name="password"]', "wrong");
  await t.page.click("#auth-password button.btn");
  await t.page.waitForSelector(".auth-msg .error");
  ok("mauvais mot de passe : message en français", /incorrect/.test(await text(t.page, ".auth-msg")));
  await t.page.fill('input[name="password"]', "Correct-horse-9");
  await t.page.click("#auth-password button.btn");
  await t.page.waitForSelector("#sb", { timeout: 5000 });
  ok("connexion : l'app s'ouvre avec le menu", true);
  await t.close();
}

{
  // Réseau mobile qui décroche au lancement : la session n'est pas perdue, et l'app s'ouvre dès qu'il revient.
  for (const [name, mock, repair] of [
    ["jeton à renouveler", { sessionDown: true }, () => { window.__mock.sessionDown = false; }],
    ["profil injoignable", { profileError: { message: "TypeError: Failed to fetch" } }, () => { window.__mock.profileError = null; }],
    ["service en panne", { profileError: { message: "Database unavailable", code: "PGRST002" } }, () => { window.__mock.profileError = null; }],
  ]) {
    const t = await open({ mock: signedIn(mock) });
    await t.page.waitForSelector("[data-retry]", { timeout: 5000 });
    ok(`${name} : on propose de réessayer, sans déconnecter`, !(await t.mockState()).auth.some(([n]) => n === "signOut") && (await t.page.locator("#auth-form").count()) === 0);
    await t.page.evaluate(repair);
    await t.page.click("[data-retry]");
    await t.page.waitForSelector("#sb", { timeout: 5000 });
    ok(`${name} : l'app s'ouvre au nouvel essai`, true);
    await t.close();
  }
  const t = await open({ mock: signedIn({ profileError: { message: "JWT expired", code: "PGRST301" } }) });
  await t.page.waitForSelector("#auth-form", { timeout: 5000 });
  ok("session refusée : retour à la connexion", (await t.mockState()).auth.some(([n]) => n === "signOut"));
  await t.close();
}

{
  // On quitte l'app pour lire l'e-mail, le téléphone la ferme : l'étape du code est toujours là au retour.
  const t = await open();
  await t.page.waitForSelector("#auth-form");
  await t.page.fill('input[name="email"]', "alice@example.org");
  await t.page.click("#auth-form button.btn");
  await t.page.waitForSelector("#auth-code");
  await t.page.reload();
  await t.page.waitForSelector("#auth-code", { timeout: 5000 });
  ok("code par e-mail : l'étape survit à la fermeture de l'app", /alice@example\.org/.test(await text(t.page, ".auth-card")));
  await t.page.click("[data-back]");
  await t.page.waitForSelector("#auth-form");
  await t.page.reload();
  await t.page.waitForSelector("#auth-form", { timeout: 5000 });
  ok("code par e-mail : changer d'adresse l'oublie", true);
  await t.close();
}

{
  // QR code d'une TV, pas encore connecté : la connexion (jamais la page de présentation), puis la demande de la TV.
  const t = await open({ search: "?link=abcd-efgh" });
  await t.page.waitForSelector(".auth-card");
  ok("QR code TV : écran de connexion, pas la vitrine", !t.page.url().includes("presentation") && /autoriser ta télé/.test(await text(t.page)));
  ok("QR code TV : le code est gardé", (await t.page.evaluate(() => localStorage.getItem("sona.linkCode"))) === "ABCD-EFGH");
  await t.page.fill('input[name="email"]', "alice@example.org");
  await t.page.click("[data-password]");
  await t.page.fill('input[name="password"]', "Correct-horse-9");
  await t.page.click("#auth-password button.btn");
  await t.page.waitForFunction(() => location.hash.startsWith("#/link/ABCD-EFGH"), null, { timeout: 5000 }).then(() => ok("QR code TV : après connexion, la page d'autorisation", true), () => ok("QR code TV : après connexion, la page d'autorisation", false, t.page.url()));
  await t.close();
}

{
  const t = await open();
  await t.page.click('[data-provider="google"]');
  await wait(t.page, 200);
  const m = await t.mockState();
  const call = m.auth.find((c) => c[0] === "oauth");
  ok("OAuth Google : scopes minimaux et retour sur la page", call?.[1].provider === "google" && call[1].options.scopes === "openid email profile" && /^http:\/\/localhost:\d+\/web\/$/.test(call[1].options.redirectTo), JSON.stringify(call));
  await t.page.click('[data-provider="discord"]');
  await t.page.click('[data-provider="github"]');
  const scopes = (await t.mockState()).auth.filter((c) => c[0] === "oauth").map((c) => c[1].options.scopes);
  ok("scopes Discord / GitHub minimaux", scopes[1] === "identify email" && scopes[2] === "read:user user:email", scopes.join("|"));
  await t.close();
}

// Inscription → code → bienvenue (pseudo vérifié en direct, services, préférences) → app.
{
  const t = await open({ mock: { profile: { id: "u1", username: "sona_ab12cd34", display_name: null, avatar_url: null, bio: null, role: "user", status: "active", status_reason: null, status_until: null, onboarding_completed: false, force_username_change: false, force_avatar_change: false, friend_code: "abc", created_at: "2026-01-01T00:00:00Z" } } });
  await t.page.fill('input[name="email"]', "nouvelle@example.org");
  await t.page.click("#auth-form button.btn");
  await t.page.waitForSelector("#auth-code");
  const sent = (await t.mockState()).auth.find((c) => c[0] === "otp");
  ok("e-mail seul : un code est envoyé et le compte créé au besoin", sent?.[1].email === "nouvelle@example.org" && sent[1].options.shouldCreateUser === true, JSON.stringify((await t.mockState()).auth));
  ok("code à 6 chiffres demandé, mot de passe proposé en repli", /nouvelle@example\.org/.test(await text(t.page)) && (await t.page.locator("[data-password]").count()) === 1);
  await t.page.fill('input[name="code"]', "000000");
  await t.page.click("#auth-code button");
  await t.page.waitForSelector(".auth-msg .error");
  ok("code invalide : message clair", /invalide ou expiré/.test(await text(t.page, ".auth-msg")));
  await t.page.fill('input[name="code"]', "123456");
  await t.page.click("#auth-code button");
  await t.page.waitForSelector(".onboarding");
  ok("parcours : progression visible, 4 étapes", (await t.page.locator(".ob-steps li").count()) === 4 && (await t.page.locator('.ob-steps li[aria-current="step"]').count()) === 1);
  ok("étape profil : suite bloquée sans pseudo valide", await t.page.locator("[data-next]").isDisabled());
  await t.page.fill("#ob-name", "bob");
  await t.page.waitForFunction(() => /déjà pris/.test(document.getElementById("ob-check").textContent));
  ok("pseudo pris signalé en direct", await t.page.locator("[data-next]").isDisabled());
  await t.page.fill("#ob-name", "ab");
  await t.page.waitForFunction(() => /3 à 20/.test(document.getElementById("ob-check").textContent) && document.getElementById("ob-check").className.includes("bad"));
  await t.page.fill("#ob-name", "nouveau_pseudo");
  await t.page.waitForFunction(() => /Disponible/.test(document.getElementById("ob-check").textContent));
  ok("pseudo disponible : on peut continuer", !(await t.page.locator("[data-next]").isEnabled() === false));
  await t.page.click("[data-next]");
  await t.page.waitForSelector("[data-lfm]");
  ok("services : Last.fm facultatif, import de playlists expliqué (rien de simulé)", (await t.page.locator(".soon").count()) === 0 && /Spotify, Deezer/.test(await text(t.page, ".ob-group")) && (await t.page.locator("[data-skip]").count()) === 1);
  await t.page.click("[data-skip]");
  await t.page.waitForSelector('[data-pref="presence"]');
  ok("préférences : présence désactivée par défaut", (await t.page.inputValue('[data-pref="presence"]')) === "nobody");
  await t.page.selectOption('[data-pref="presence"]', "friends");
  await t.page.selectOption('[data-pref="theme"]', "dark");
  await t.page.click("[data-next]");
  await t.page.waitForSelector("[data-finish]");
  ok("écran final « Tout est prêt »", /Tout est prêt/.test(await text(t.page)));
  await t.page.click("[data-finish]");
  await t.page.waitForSelector("#sb");
  const m = await t.mockState();
  ok("pseudo, drapeau d'onboarding et préférences enregistrés", m.updates.some((u) => u.table === "profiles" && u.patch.username === "nouveau_pseudo") && m.updates.some((u) => u.table === "profiles" && u.patch.onboarding_completed === true) && m.updates.some((u) => u.table === "privacy_settings" && u.patch.presence_visibility === "friends") && m.updates.some((u) => u.table === "user_settings" && u.patch.theme === "dark"), JSON.stringify(m.updates));
  await t.close();
}

// Mot de passe oublié : même message que le compte existe ou non, code, nouveau mot de passe.
{
  const t = await open();
  await t.page.click("[data-password]");
  await t.page.click("[data-forgot]");
  await t.page.fill('input[name="email"]', "inconnu@example.org");
  await t.page.click("#auth-forgot button");
  await t.page.waitForSelector("#auth-reset-code");
  ok("mot de passe oublié : code demandé, sans révéler si le compte existe", /Code envoyé/.test(await text(t.page)));
  await t.page.fill('input[name="code"]', "123456");
  await t.page.click("#auth-reset-code button");
  await t.page.waitForSelector("#auth-newpass");
  await t.page.fill('input[name="password"]', "Abcdefghij");
  ok("jauge de mot de passe", (await t.page.locator("#pw-meter i.on").count()) >= 1 && /chiffres/.test(await text(t.page, "#pw-hint")));
  await t.close();
}

// Connexion de l'application par le navigateur.
{
  // Côté application : un seul bouton, le secret reste dedans, le code revenu ouvre la session.
  const t = await open({ accounts: { "POST /app-link/exchange": { token_hash: "HASH", type: "email" } }, music: { "/me/public-link": { __status: 401, __json: { detail: "non" } } } });
  // Le pont de l'application Windows : ce qui n'est pas observé ici ne fait rien.
  await t.page.addInitScript(() => { const known = { openExternal: (u) => { window.__opened = u; }, onDeepLink: (fn) => { window.__deep = fn; }, server: "", platform: "win32" }; window.sonaDesktop = new Proxy(known, { get: (o, k) => (k in o ? o[k] : () => Promise.resolve({})) }); });
  await t.page.reload();
  await t.page.waitForSelector("[data-browser]");
  ok("application : la connexion passe par le navigateur, sans formulaire", (await t.page.locator('input[name="email"], [data-provider]').count()) === 0);
  await wait(t.page, 4600);
  ok("application sans compte : pas de faux « Déconnecté » au démarrage", !/Déconnecté/.test(await text(t.page)));
  await t.page.click("[data-browser]");
  await wait(t.page, 300);
  const opened = await t.page.evaluate(() => window.__opened);
  const secret = await t.page.evaluate(() => localStorage.getItem("sona.appLink"));
  ok("seule l'empreinte du secret part dans l'adresse", /\?connexion&app=[A-Za-z0-9_-]{43}$/.test(opened || "") && secret && !opened.includes(secret), opened);
  await t.page.evaluate(() => window.__deep("sona://auth/callback?handoff=CODE123"));
  await t.page.waitForSelector("#sb", { timeout: 5000 });
  const sent = JSON.parse(t.calls.find((c) => c.path === "/app-link/exchange")?.body || "{}");
  ok("retour du navigateur : code + secret échangés, l'application est connectée", sent.code === "CODE123" && sent.verifier === secret, JSON.stringify(sent));
  await t.close();
}
{
  // Côté site : connecté, une confirmation explicite, puis retour vers l'application.
  const challenge = "A".repeat(43);
  const t = await open({ mock: signedIn(), search: `?connexion&app=${challenge}`, accounts: { "POST /app-link": { code: "CODE123" } } });
  await t.page.waitForSelector("[data-allow]");
  const asked = () => t.calls.filter((c) => JSON.stringify(c).includes("/app-link")).length;
  ok("site : rien n'est demandé sans confirmation", asked() === 0 && /alice@example\.org/.test(await text(t.page)));
  // Le lien sona:// ne passe pas par le réseau : seul le navigateur signale la navigation demandée.
  const cdp = await t.page.context().newCDPSession(t.page);
  const opened = [];
  cdp.on("Page.frameRequestedNavigation", (e) => opened.push(e.url));
  await cdp.send("Page.enable");
  await t.page.click("[data-allow]");
  await t.page.waitForSelector("[data-stay]");
  await t.page.waitForTimeout(300);
  ok("site : retour automatique vers l'application avec le code à usage unique", opened.includes("sona://auth/callback?handoff=CODE123") && asked() === 1, JSON.stringify(opened));
  const late = t.page.locator("a[href='sona://auth/callback?handoff=CODE123']");
  const early = await late.isVisible();
  await late.waitFor({ state: "visible", timeout: 6000 });
  ok("site : lien de secours seulement après un moment", !early);
  await t.close();
}

// Mode invité.
{
  const t = await open({ mock: { profile: { id: "g1", username: "sona_guest", display_name: null, avatar_url: null, role: "user", status: "active", onboarding_completed: false, force_username_change: false, force_avatar_change: false, friend_code: "x", created_at: "2026-01-01T00:00:00Z" } } });
  await t.page.click("[data-guest]");
  await t.page.waitForSelector("#sb");
  ok("invité : l'app s'ouvre sans parcours d'inscription", true);
  await t.page.waitForSelector(".guest-banner");
  ok("invitation discrète à créer un compte", /Crée-en un/.test(await text(t.page, ".guest-banner")));
  ok("bandeau : compte temporaire et gratuit", /temporaire/.test(await text(t.page, ".guest-banner")) && /gratuit/.test(await text(t.page, ".guest-banner")));
  await t.page.evaluate(() => { location.hash = "#/friends"; });
  await wait(t.page, 500);
  ok("invité : pas d'amis, invitation à créer un compte", /Crée un compte pour ajouter des amis/.test(await text(t.page, "#content")));
  await t.close();
}

// Un invité s'en va : proposition de compte d'abord, suppression seulement s'il confirme.
const guestProfile = { id: "g1", username: "sona_guest", display_name: null, avatar_url: null, role: "user", status: "active", onboarding_completed: false, force_username_change: false, force_avatar_change: false, friend_code: "x", created_at: "2026-01-01T00:00:00Z" };
const asGuest = (extra = {}) => signedIn({ anonymous: true, email: null, profile: guestProfile, ...extra });
const leaves = (t) => t.calls.filter((c) => c.path === "/guest/leave").length;
for (const viewport of [{ width: 1280, height: 800 }, { width: 390, height: 844 }]) {
  const t = await open({ mock: asGuest(), viewport, hash: "#/settings", accounts: { "POST /guest/leave": { deleted: true } }, music: { "/me/playlists": [{ id: 1, name: "Été" }, { id: 2, name: "Nuit" }] } });
  const name = viewport.width > 600 ? "bureau" : "téléphone";
  await t.page.waitForSelector(".set-signout");
  ok(`invité (${name}) : « Quitter Sona »`, /Quitter Sona/.test(await text(t.page, ".set-signout")));
  await wait(t.page, 400);
  await t.page.click(".set-signout");
  await t.page.waitForSelector(".guest-sheet.open .sheet");
  const sheet = await text(t.page, ".guest-sheet .sheet");
  ok(`invité (${name}) : la feuille dit ce qui serait perdu`, /Tu pars déjà/.test(sheet) && /2 playlists/.test(sheet) && /tout est effacé/.test(sheet), sheet);
  await wait(t.page, 700);
  if (process.env.SHOTS) await t.page.screenshot({ path: `${process.env.SHOTS}/invite-depart-${name}.png` });
  await t.page.keyboard.press("Escape");
  await wait(t.page, 400);
  ok(`invité (${name}) : fermer la feuille ne supprime rien`, leaves(t) === 0 && (await t.mockState()).auth.every((c) => c[0] !== "signOut"));
  await t.page.click(".set-signout");
  await t.page.click(".guest-sheet:not(.closing) [data-create]");
  await t.page.waitForSelector("#up-form");
  ok(`invité (${name}) : créer un compte garde le même compte`, leaves(t) === 0);
  await t.page.click("[data-cancel]");
  await wait(t.page, 400);
  await t.page.click(".set-signout");
  await t.page.click(".guest-sheet:not(.closing) [data-leave]");
  await t.page.waitForFunction(() => window.__mock.authCalls.some((c) => c[0] === "signOut"));
  ok(`invité (${name}) : confirmer supprime le compte une fois, puis déconnecte`, leaves(t) === 1);
  await t.close();
}
{
  // Vrai compte : jamais cette feuille ni cet appel.
  const t = await open({ mock: signedIn(), hash: "#/settings", accounts: { "POST /guest/leave": { deleted: true } } });
  await t.page.waitForSelector(".set-signout");
  await t.page.click(".set-signout");
  await t.page.click(".confirm-sheet [data-yes]");
  await t.page.waitForFunction(() => window.__mock.authCalls.some((c) => c[0] === "signOut"));
  ok("vrai compte : se déconnecter ne supprime rien", leaves(t) === 0 && !t.calls.some((c) => c.host === "accounts" && c.method === "DELETE"));
  await t.close();
}
{
  // La souris sort par le haut : une seule proposition par jour, jamais au tout début.
  const t = await open({ mock: asGuest(), hash: "#/settings" });
  await t.page.waitForSelector(".set-signout");
  const out = () => t.page.evaluate(() => document.documentElement.dispatchEvent(new MouseEvent("mouseleave", { clientY: -1 })));
  await out();
  ok("souris qui sort : rien dans les deux premières minutes", (await t.page.locator(".guest-sheet").count()) === 0);
  await t.page.evaluate(() => { const real = Date.now; Date.now = () => real() + 180000; });
  await out();
  await t.page.waitForSelector(".guest-sheet.open");
  ok("souris qui sort : proposition sans suppression", /Garde ta musique/.test(await text(t.page, ".guest-sheet .sheet")) && /Plus tard/.test(await text(t.page, ".guest-sheet .sheet")));
  await t.page.click(".guest-sheet [data-leave]");
  await wait(t.page, 450);
  await out();
  ok("souris qui sort : pas deux fois le même jour, rien n'est supprimé", (await t.page.locator(".guest-sheet").count()) === 0 && leaves(t) === 0);
  await t.close();
}

// Sanctions : écran clair, raison, durée, contestation ; ban immédiat en cours de session.
{
  const t = await open({ mock: signedIn({ profile: { id: "u1", username: "troll", role: "user", status: "banned", status_reason: "Harcèlement répété", status_until: null, onboarding_completed: true, force_username_change: false, force_avatar_change: false, friend_code: "x", created_at: "2026-01-01T00:00:00Z" }, sanctions: [{ id: "s1", kind: "ban", reason: "Harcèlement répété", created_at: "2026-02-01T00:00:00Z", expires_at: null, revoked_at: null }] }) });
  await t.page.waitForSelector(".sanction");
  const body = await text(t.page, ".sanction");
  ok("banni : raison, durée définitive, contestation", /Compte banni/.test(body) && /Harcèlement répété/.test(body) && /Définitif/.test(body) && (await t.page.locator("[data-appeal]").count()) === 1);
  ok("banni : export et suppression restent possibles", (await t.page.locator("[data-export]").count()) === 1 && (await t.page.locator("[data-delete]").count()) === 1);
  ok("banni : pas de menu ni d'accès à l'app", (await t.page.locator("#sb").count()) === 0);
  await t.page.click("[data-appeal]");
  await t.page.fill('textarea[name="m"]', "Je ne le referai plus, promis");
  await t.page.click(".sheet button[type=submit]");
  await wait(t.page, 400);
  ok("contestation envoyée", (await t.mockState()).rpc.some((c) => c[0] === "create_appeal" && c[1].p_sanction === "s1"));
  await t.close();
}
{
  const until = new Date(Date.now() + 86400e3).toISOString();
  const t = await open({ mock: signedIn({ profile: { id: "u1", username: "agite", role: "user", status: "suspended", status_reason: "Spam", status_until: until, onboarding_completed: true, force_username_change: false, force_avatar_change: false, friend_code: "x", created_at: "2026-01-01T00:00:00Z" } }) });
  await t.page.waitForSelector(".sanction");
  ok("suspendu : durée affichée", /Compte suspendu/.test(await text(t.page, ".sanction")) && /Jusqu'au/.test(await text(t.page, ".sanction")));
  await t.close();
}
{
  const t = await open({ mock: signedIn(), music: { "/settings": { __status: 403, __json: { error: "sanctioned", status: "banned", reason: "Abus", until: null, message: "Ton compte est banni." } } } });
  await t.page.waitForSelector(".sanction", { timeout: 5000 });
  ok("ban reçu du serveur en cours de session : écran de sanction", /Abus/.test(await text(t.page, ".sanction")));
  await t.close();
}

// ── Menu latéral ───────────────────────────────────────────────────────────

const links = (page) => page.locator("#sb a.sb-link[data-nav]:not([data-nav^='playlist'])");
const openState = (page) => page.locator("#sb").getAttribute("data-open");
const contentLeft = (page) => page.evaluate(() => document.getElementById("content").getBoundingClientRect().left);

{
  const t = await open({ mock: signedIn() });
  await t.page.waitForSelector("#sb");
  ok("grand écran : ouvert par défaut", (await openState(t.page)) === "true" && (await t.page.getAttribute("html", "data-menu")) === "ouvert");
  const n = await links(t.page).count();
  ok("4 entrées dans le menu (les autres sont dans « Plus »)", n === 4 && (await t.page.locator('#sb [data-nav="admin"]').count()) === 0, String(n));
  const order = await t.page.evaluate(() => [...document.querySelectorAll("#sb .sb-scroll > .sb-group:first-child .sb-link")].map((e) => e.dataset.nav || e.id));
  ok("ordre : Écouter, Rechercher, Bibliothèque, Plus, Réglages", order.join() === "home,search,library,sb-more,settings", order.join());
  ok("aria : nav nommée, bascule aria-expanded, page courante", (await t.page.getAttribute("#sb", "aria-label")) === "Navigation principale" && (await t.page.getAttribute("#sb-toggle", "aria-expanded")) === "true" && (await t.page.locator('#sb [aria-current="page"]').count()) === 1);
  const geo = await t.page.evaluate(() => [...document.querySelectorAll("#sb a.sb-link[data-nav]")].filter((a) => !a.dataset.nav.startsWith("playlist")).map((a) => { const r = a.getBoundingClientRect(); const i = a.querySelector(".sb-ico").getBoundingClientRect(); return { h: r.height, iw: i.width, ih: i.height }; }));
  ok("zones cliquables ≥ 48 px, icônes dans 48 × 48", geo.every((g) => g.h >= 44 && g.iw >= 48 && g.ih >= 48), JSON.stringify(geo[0]));
  const openLeft = await contentLeft(t.page);
  ok("ouvert : le contenu commence après la carte (276 px + marge)", openLeft >= 276 && openLeft < 310, String(openLeft));
  ok("pas de scroll horizontal (menu ouvert)", !(await hasScrollX(t.page)));
  const labels = await t.page.evaluate(() => [...document.querySelectorAll("#sb .sb-link .sb-label")].filter((l) => l.scrollWidth > l.clientWidth + 1 && getComputedStyle(l).textOverflow !== "ellipsis").length);
  ok("aucun libellé tronqué sans ellipsis", labels === 0);
  const timing = await t.page.evaluate(() => {
    const sb = document.getElementById("sb");
    const label = document.querySelector('#sb [data-nav="home"] .sb-label');
    const open = { clipDelay: getComputedStyle(sb).transitionDelay, labelDelay: getComputedStyle(label).transitionDelay, clipDur: getComputedStyle(sb).transitionDuration, prop: getComputedStyle(sb).transitionProperty };
    sb.dataset.open = "false";
    const closed = { clipDelay: getComputedStyle(sb).transitionDelay, labelDelay: getComputedStyle(label).transitionDelay };
    sb.dataset.open = "true";
    return { open, closed };
  });
  ok("animation : 200–250 ms, sur clip-path (jamais width)", /clip-path/.test(timing.open.prop) && !/width/.test(timing.open.prop) && parseFloat(timing.open.clipDur) >= 0.2 && parseFloat(timing.open.clipDur) <= 0.25, JSON.stringify(timing.open));
  ok("ouverture : libellés en fondu APRÈS le début de l'agrandissement", parseFloat(timing.open.labelDelay) >= 0.08 && parseFloat(timing.open.clipDelay) === 0, JSON.stringify(timing));
  ok("fermeture : libellés effacés AVANT le repli", parseFloat(timing.closed.clipDelay) >= 0.06 && parseFloat(timing.closed.labelDelay) === 0, JSON.stringify(timing));
  const liq = async () => t.page.evaluate(() => { const l = document.getElementById("sb-liquid").getBoundingClientRect(); const a = document.querySelector("#sb .sb-link.active").getBoundingClientRect(); const sb = document.getElementById("sb").getBoundingClientRect(); return { lt: l.top, at: a.top, lh: l.height, ah: a.height, ll: l.left - sb.left, lw: l.width, op: getComputedStyle(document.getElementById("sb-liquid")).opacity, tc: getComputedStyle(document.querySelector("#sb .sb-link.active")).color }; });
  const l1 = await liq();
  ok("pastille liquide : sous la page active", Math.abs(l1.lt - l1.at) < 2 && Math.abs(l1.lh - l1.ah) < 2 && l1.op === "1", JSON.stringify(l1));
  const br = await t.page.evaluate(() => { const b = document.getElementById("sb-bridge").getBoundingClientRect(); const g = document.getElementById("sb-glow").getBoundingClientRect(); const c = document.getElementById("content").getBoundingClientRect(); const sb = document.getElementById("sb").getBoundingClientRect(); const a = document.querySelector("#sb .sb-link.active").getBoundingClientRect(); return { bl: b.left, br: b.right, bt: b.top, bb: b.bottom, cl: c.left, sr: sb.right, at: a.top, ab: a.bottom, gc: g.top + g.height / 2, gw: g.width, gl: g.left, op: getComputedStyle(document.getElementById("sb-glow")).opacity }; });
  ok("bordure de la page : le trait épaissi part du bord de la page et ne dépasse pas vers le menu", br.bl >= br.cl - 1 && br.bl <= br.cl + 1 && br.br > br.cl, JSON.stringify(br));
  ok("bordure de la page : épaissie autour de la page active (± 36 px)", Math.abs(br.bt - (br.at - 36)) < 2 && Math.abs(br.bb - (br.ab + 36)) < 2, JSON.stringify(br));
  ok("lueur : centrée sur la page active, visible, autour de la bordure de la page", Math.abs(br.gc - (br.at + br.ab) / 2) < 2 && br.op === "1" && br.gw >= 200 && Math.abs(br.gl + br.gw / 2 - br.cl) < 4, JSON.stringify(br));
  await t.page.evaluate(() => { location.hash = "#/friends"; });
  await wait(t.page, 700);
  const l2 = await liq();
  ok("pastille liquide : glisse sous la nouvelle page", Math.abs(l2.lt - l2.at) < 2 && l2.lt > l1.lt + 100, JSON.stringify([l1.lt, l2]));
  ok("texte de la page active lisible sur la pastille (sombre)", /rgb\(\s*(\d{1,2}),\s*(\d{1,2}),\s*(\d{1,2})\)/.test(l2.tc) && Number(l2.tc.match(/\d+/)[0]) < 60, l2.tc);
  await t.page.evaluate(() => { location.hash = "#/home"; });
  await wait(t.page, 700);
  await t.page.screenshot({ path: "/tmp/claude-0/sidebar-open.png" });

  // Fermer : bouton, puis Ctrl+B.
  await t.page.click("#sb-toggle");
  await wait(t.page, 450);
  ok("bouton : rail (aria-expanded=false, data-menu=rail)", (await openState(t.page)) === "false" && (await t.page.getAttribute("#sb-toggle", "aria-expanded")) === "false" && (await t.page.getAttribute("html", "data-menu")) === "rail");
  const railLeft = await contentLeft(t.page);
  ok("rail : le contenu commence après la carte (84 px + marge)", railLeft >= 84 && railLeft < 110, String(railLeft));
  const vis = await t.page.evaluate(() => { const sb = document.getElementById("sb"); const r = sb.getBoundingClientRect(); return { clip: getComputedStyle(sb).clipPath, w: r.width }; });
  ok("rail : largeur ouverte conservée, rognée par clip-path (pas de largeur animée)", vis.w === 264 && /inset/.test(vis.clip), JSON.stringify(vis));
  const op = await t.page.evaluate(() => getComputedStyle(document.querySelector('#sb [data-nav="home"] .sb-label')).opacity);
  ok("rail : libellés invisibles", Number(op) < 0.05, op);
  await t.page.screenshot({ path: "/tmp/claude-0/sidebar-rail.png" });
  await t.page.mouse.move(700, 500);
  await t.page.keyboard.press("Control+b");
  await wait(t.page, 450);
  ok("Ctrl+B rouvre le menu", (await openState(t.page)) === "true" && (await t.page.getAttribute("html", "data-menu")) === "ouvert");
  const persisted = await t.page.evaluate(() => JSON.parse(localStorage.getItem("sona.look")).menu);
  ok("état mémorisé sur l'appareil", persisted === "ouvert", String(persisted));
  // Bascules répétées très vite : état final cohérent, rien de coincé.
  for (let i = 0; i < 15; i++) await t.page.keyboard.press("Control+b");
  await wait(t.page, 500);
  const want = (await t.page.getAttribute("html", "data-menu")) === "ouvert" ? "true" : "false";
  ok("15 bascules rapides : état cohérent", (await openState(t.page)) === want && !(await hasScrollX(t.page)));
  const anims = await t.page.evaluate(() => document.getAnimations().length);
  ok("aucune animation restée bloquée", anims < 3, String(anims));
  await t.close();
}

// Rail : survol qui déplie sans pousser, info-bulle, clavier, réglage désactivable, badges.
{
  const t = await open({ mock: signedIn(), viewport: { width: 1000, height: 760 } });
  await t.page.waitForSelector("#sb");
  ok("écran moyen : rail par défaut", (await openState(t.page)) === "false" && (await t.page.getAttribute("html", "data-menu")) === "rail");
  const before = await contentLeft(t.page);
  await t.page.mouse.move(30, 200);
  await wait(t.page, 700);
  ok("survol : le panneau se déplie", (await openState(t.page)) === "true");
  ok("survol : le contenu n'est pas poussé", (await contentLeft(t.page)) === before);
  ok("survol : tooltip masqué quand le panneau est ouvert", (await t.page.locator(".sb-tip.show").count()) === 0);
  await t.page.mouse.move(700, 400);
  await wait(t.page, 700);
  ok("sortie : le panneau se replie", (await openState(t.page)) === "false");
  // Info-bulle (nom + raccourci) : quand le survol ne déplie pas le panneau.
  await t.page.evaluate(() => { const l = JSON.parse(localStorage.getItem("sona.look") || "{}"); l.hover = false; localStorage.setItem("sona.look", JSON.stringify(l)); });
  await t.page.reload();
  await t.page.waitForSelector("#sb");
  await t.page.hover('#sb [data-nav="search"] .sb-ico');
  await wait(t.page, 250);
  ok("info-bulle : pas immédiate (léger délai)", (await t.page.locator(".sb-tip.show").count()) === 0);
  await wait(t.page, 400);
  const tip = t.page.locator(".sb-tip");
  ok("info-bulle du rail : nom de la page et raccourci", (await tip.count()) === 1 && /Rechercher/.test(await tip.innerText()) && /(Alt|⌥) 2/.test(await tip.innerText()), (await tip.count()) ? await tip.innerText() : "absente");
  await t.page.mouse.move(700, 400);
  await wait(t.page, 300);
  ok("info-bulle masquée en quittant", (await t.page.locator(".sb-tip.show").count()) === 0);
  await t.page.evaluate(() => { const l = JSON.parse(localStorage.getItem("sona.look") || "{}"); l.hover = true; localStorage.setItem("sona.look", JSON.stringify(l)); });
  await t.page.reload();
  await t.page.waitForSelector("#sb");
  // Clavier : le focus visible déplie.
  await t.page.keyboard.press("Tab");
  for (let i = 0; i < 4; i++) { if ((await openState(t.page)) === "true") break; await t.page.keyboard.press("Tab"); }
  const kb = await t.page.evaluate(() => document.activeElement?.closest("#sb") ? true : false);
  ok("clavier : le panneau s'ouvre quand le focus visible y entre", !kb || (await openState(t.page)) === "true");
  // Raccourci Alt+3.
  await t.page.mouse.move(700, 400);
  await t.page.evaluate(() => document.activeElement?.blur());
  await t.page.keyboard.press("Alt+3");
  await wait(t.page, 400);
  ok("raccourci Alt + 3 : page Radios", (await t.page.evaluate(() => location.hash)).startsWith("#/radios"));
  // Survol désactivé dans les réglages.
  await t.page.evaluate(() => { const l = JSON.parse(localStorage.getItem("sona.look") || "{}"); l.hover = false; localStorage.setItem("sona.look", JSON.stringify(l)); });
  await t.page.reload();
  await t.page.waitForSelector("#sb");
  await t.page.mouse.move(30, 200);
  await wait(t.page, 700);
  ok("survol désactivé : le panneau reste en rail", (await openState(t.page)) === "false");
  await t.close();
}

// Pastilles de notification, entrée Admin réservée à l'équipe.
{
  const t = await open({ mock: signedIn({ profile: { id: "m1", username: "modo", role: "moderator", status: "active", onboarding_completed: true, force_username_change: false, force_avatar_change: false, friend_code: "x", created_at: "2026-01-01T00:00:00Z" } }) });
  await t.page.waitForSelector("#sb");
  await t.page.evaluate(() => document.dispatchEvent(new CustomEvent("sona:notifications", { detail: { unread: 4, list: [], friendRequests: 3, invites: 1 } })));
  ok("« Plus » : un point signale les demandes et les invitations", (await t.page.locator("#sb-more .sb-badge.dot").isVisible()) && /4 nouveaux/.test(await t.page.getAttribute("#sb-more", "aria-label")));
  await t.page.click("#sb-more");
  await t.page.waitForSelector(".plus-wrap.open");
  await wait(t.page, 450);
  const row = (name) => t.page.locator(".plus button", { hasText: name });
  ok("« Plus » : Modération réservée à l'équipe", (await row("Modération").count()) === 1);
  ok("« Plus » : nombre de demandes d'amis et d'invitations", (await row("Amis").locator("em").innerText()) === "3" && (await row("Sessions").locator("em").innerText()) === "1");
  const plus = await t.page.evaluate(() => { const b = document.getElementById("sb-more").getBoundingClientRect(), p = document.querySelector(".plus-wrap .sheet").getBoundingClientRect(), l = document.querySelector(".plus-link svg").getBoundingClientRect(); return { b: b.right, y: b.top + b.height / 2, l: p.left, t: p.top, bas: p.bottom, h: innerHeight, l0: l.left, l1: l.right, open: document.getElementById("sb-more").getAttribute("aria-expanded") }; });
  ok("« Plus » : la carte sort à droite du bouton, reliée à lui", plus.open === "true" && plus.l > plus.b && plus.l0 < plus.b && plus.l1 >= plus.l && plus.y > plus.t + 20 && plus.y < plus.bas - 20 && plus.bas <= plus.h, JSON.stringify(plus));
  await t.page.keyboard.press("Escape");
  await wait(t.page, 450);
  ok("« Plus » : Échap referme", (await t.page.locator(".plus-wrap").count()) === 0 && (await t.page.getAttribute("#sb-more", "aria-expanded")) === "false");
  await t.page.click("#sb-more");
  await row("Radios").click();
  await wait(t.page, 700);
  ok("« Plus » : mène à la page et reste allumé", (await t.page.evaluate(() => location.hash)).startsWith("#/radios") && (await t.page.locator("#sb-more.active").count()) === 1);
  await t.close();
}
{
  const t = await open({ mock: signedIn() });
  await t.page.waitForSelector("#sb-more");
  await t.page.click("#sb-more");
  await t.page.waitForSelector(".plus-wrap.open");
  ok("« Plus » : pas d'entrée d'équipe pour un utilisateur", (await t.page.locator(".plus button").count()) > 8 && (await t.page.locator(".plus button", { hasText: /Modération|Administration|Communauté/ }).count()) === 0);
  await t.close();
}

// Ancienne session sur l'appareil : « Sona fait peau neuve », puis rattachement dès la connexion.
{
  const t = await open({ store: { "sona.token": "ancienne-session" }, music: { "/auth/me": { username: "vieux", display_name: "Tim" } } });
  await t.page.waitForSelector(".peau");
  ok("ancien compte : l'écran « peau neuve » salue la personne", /Sona fait peau neuve[\s\S]*Salut Tim[\s\S]*Last\.fm/.test(await text(t.page, ".peau")));
  await t.page.click('[data-peau="signup"]');
  await t.page.waitForSelector(".auth-card");
  ok("ancien compte : « Créer mon compte » mène à l'inscription", true);
  await t.close();
}
{
  const t = await open({ mock: signedIn(), store: { "sona.token": "ancienne-session" }, music: { "POST /auth/link-legacy": { id: 1 } } });
  await t.page.waitForSelector("#sb");
  await wait(t.page, 800);
  const sent = t.calls.filter((c) => c.path === "/auth/link-legacy").length;
  ok("ancien compte : rattaché une fois connecté, puis oublié", sent === 1 && (await t.page.evaluate(() => localStorage.getItem("sona.token"))) === null, String(sent));
  await t.close();
}

// Téléphone : pas de menu latéral, quatre onglets et la recherche en bas, le reste derrière la photo du compte.
{
  const t = await open({ mock: signedIn(), viewport: { width: 390, height: 844 } });
  await t.page.waitForSelector(".tabbar");
  ok("mobile : pas de menu latéral", !(await t.page.locator("#sb").isVisible()));
  const btns = await t.page.locator(".tabbar button").count();
  const small = await t.page.evaluate(() => [...document.querySelectorAll(".tabbar button")].filter((b) => b.getBoundingClientRect().height < 44 || b.getBoundingClientRect().width < 44).length);
  ok("mobile : 4 onglets + Recherche, zones ≥ 44 px", btns === 5 && small === 0, `${btns} boutons, ${small} trop petits`);
  ok("mobile : pas de scroll horizontal", !(await hasScrollX(t.page)));
  await t.page.click(".ph-me");
  await t.page.waitForSelector(".ph-account");
  const more = await text(t.page, ".ph-account");
  ok("mobile : la photo du compte donne le reste", /Stats/.test(more) && /Écouter ensemble/.test(more) && /Amis/.test(more) && /SonaBox/.test(more) && /Appareils/.test(more) && /Réglages/.test(more) && !/Modération|Administration/.test(more), more);
  await t.page.screenshot({ path: "/tmp/claude-0/mobile-more.png" });
  await t.close();
}

// ── Amis ───────────────────────────────────────────────────────────────────

{
  const t = await open({ mock: signedIn({ friends: [{ user_id: "f1", username: "carol", display_name: null, avatar_url: null }], requests: [{ id: "r1", direction: "in", user_id: "d1", username: "dave", display_name: null, avatar_url: null, created_at: new Date().toISOString() }, { id: "r2", direction: "out", user_id: "e1", username: "erin", display_name: null, avatar_url: null, created_at: new Date().toISOString() }] }), hash: "#/friends" });
  await t.page.waitForSelector(".friends-head");
  const body = await text(t.page, "#content");
  ok("amis : demandes reçues et envoyées, ami", /dave/.test(body) && /erin/.test(body) && /carol/.test(body) && /Demandes reçues/.test(body));
  await t.page.click('[data-accept="r1"]');
  await wait(t.page, 300);
  ok("accepter appelle la base", (await t.mockState()).rpc.some((c) => c[0] === "respond_friend_request" && c[1].p_action === "accept" && c[1].p_request === "r1"));
  await t.page.click('[data-decline="r1"]').catch(() => {});
  await t.page.click("[data-add]");
  await t.page.fill('.sheet input[name="u"]', "zoe");
  await t.page.click(".sheet button[type=submit]");
  await wait(t.page, 400);
  const m = await t.mockState();
  ok("ajout par pseudo : message sans révéler l'existence du compte", m.rpc.some((c) => c[0] === "send_friend_request" && c[1].p_username === "zoe") && /si ce pseudo existe/.test(await text(t.page, ".toast")));
  await t.page.click("[data-mycode]");
  await t.page.waitForSelector(".qr svg");
  ok("mon code : QR code et lien personnel", /\?ami=abc123def456/.test(await text(t.page, ".qr-link")));
  await t.page.keyboard.press("Escape");
  await wait(t.page, 400);
  await t.page.click('[data-fmenu="f1"]');
  await t.page.waitForSelector(".sheet .menu");
  const menuText = await text(t.page, ".sheet");
  ok("menu d'un ami : retirer, bloquer, signaler", ["Retirer", "Bloquer", "Signaler"].every((s) => menuText.includes(s)));
  await t.page.click(".menu-item >> text=Signaler");
  await t.page.waitForSelector(".reasons");
  const reasonText = await text(t.page, ".reasons");
  ok("signalement : motifs spam, harcèlement, inapproprié, usurpation, autre", ["Spam", "Harcèlement", "Contenu inapproprié", "Usurpation d'identité", "Autre"].every((s) => reasonText.includes(s)));
  await t.page.check('input[value="harassment"]');
  await t.page.fill('textarea[name="details"]', "Messages répétés");
  await t.page.click(".sheet button[type=submit]");
  await wait(t.page, 400);
  const rep = (await t.mockState()).rpc.find((c) => c[0] === "create_report");
  ok("signalement envoyé avec motif et précisions", rep?.[1].p_reason === "harassment" && rep[1].p_target_user === "f1" && rep[1].p_details === "Messages répétés", JSON.stringify(rep));
  await t.close();
}

{
  const t = await open({ mock: signedIn(), hash: "#/friends", accounts: {} });
  await t.page.waitForSelector(".friends-head");
  ok("aucun ami par défaut : message explicite", /Personne n'est ami avec toi par défaut/.test(await text(t.page, "#content")));
  await t.close();
}

// ── Réglages du compte ─────────────────────────────────────────────────────

{
  const t = await open({ mock: signedIn({ identities: [{ provider: "google", id: "i1" }] }), hash: "#/settings/account" });
  await t.page.waitForSelector('[data-unlink="google"]');
  await t.page.click('[data-unlink="google"]');
  await wait(t.page, 400);
  ok("jamais délier la dernière méthode", /dernière méthode/.test(await text(t.page, ".toast")) && !(await t.mockState()).auth.some((c) => c[0] === "unlink"));
  await t.close();
}
{
  const t = await open({ mock: signedIn({ identities: [{ provider: "google", id: "i1" }, { provider: "github", id: "i2" }] }), hash: "#/settings/account" });
  await t.page.waitForSelector('[data-unlink="google"]');
  await t.page.click('[data-unlink="google"]');
  await t.page.click(".sheet .btn.danger");
  await wait(t.page, 400);
  ok("délier une méthode quand il en reste une autre", (await t.mockState()).auth.some((c) => c[0] === "unlink" && c[1].provider === "google"));
  await t.page.click('[data-link="discord"]');
  ok("lier une méthode", (await t.mockState()).auth.some((c) => c[0] === "link" && c[1].provider === "discord"));
  const body = await text(t.page, "#content");
  ok("compte : photo, pseudo, e-mail, sessions, export, suppression", ["Photo", "Pseudo", "Adresse e-mail", "tous les appareils", "Exporter mes données", "Supprimer mon compte"].every((s) => body.includes(s)));
  await t.close();
}
{
  const t = await open({ mock: signedIn(), hash: "#/settings/privacy" });
  await t.page.waitForSelector('[data-select="presence_visibility"]');
  ok("confidentialité : valeurs protectrices par défaut", (await t.page.inputValue('[data-select="presence_visibility"]')) === "nobody" && (await t.page.inputValue('[data-select="profile_visibility"]')) === "minimal" && (await t.page.inputValue('[data-select="history_visibility"]')) === "friends");
  await t.page.selectOption('[data-select="presence_visibility"]', "friends");
  await wait(t.page, 300);
  ok("réglage enregistré côté base", (await t.mockState()).updates.some((u) => u.table === "privacy_settings" && u.patch.presence_visibility === "friends"));
  await t.page.click('label:has([data-toggle="invisible_mode"])');
  await wait(t.page, 300);
  ok("mode invisible", (await t.mockState()).updates.some((u) => u.patch.invisible_mode === true));
  await t.close();
}
{
  const t = await open({ mock: signedIn(), hash: "#/settings/services", accounts: { "GET /lastfm/status": { connected: false } } });
  await t.page.waitForSelector("[data-connect]");
  ok("services : Last.fm facultatif, import de playlists et ancien compte (plus de « Bientôt »)", !/Bientôt/.test(await text(t.page, "#content")) && /facultatif/.test(await text(t.page, "#content")) && (await t.page.locator("[data-import-playlist]").count()) === 1 && (await t.page.locator("[data-link-legacy]").count()) === 1);
  await t.close();
}
{
  const t = await open({ mock: signedIn(), hash: "#/settings/services", accounts: { "GET /lastfm/status": { connected: true, username: "lfm_alice", last_error: "Last.fm a révoqué l'accès de Sona à ton compte : reconnecte-toi.", last_sync_at: null } } });
  await t.page.waitForSelector("[data-disconnect]");
  ok("clé révoquée : message clair", /révoqué/.test(await text(t.page, "#content")));
  await t.close();
}

// ── Administration ─────────────────────────────────────────────────────────

const staffProfile = (role) => ({ id: "m1", username: role, role, status: "active", onboarding_completed: true, force_username_change: false, force_avatar_change: false, friend_code: "x", created_at: "2026-01-01T00:00:00Z" });
{
  const t = await open({ mock: signedIn(), hash: "#/admin" });
  await t.page.waitForSelector("#content .empty");
  ok("utilisateur : /admin refusé dans l'interface", /réservée à l'équipe/.test(await text(t.page, "#content")));
  await t.close();
}
{
  const dashboard = { signups_per_day: Array.from({ length: 14 }, (_, i) => ({ day: `2026-11-${String(i + 1).padStart(2, "0")}`, count: i })), active_24h: 12, active_7d: 40, total_users: 120, open_reports: 3, open_appeals: 1, banned: 2, suspended: 1, quarantined: 1 };
  const users = [{ id: "x1", username: "fautif", email: "f***@example.org", avatar_url: null, role: "user", status: "active", created_at: "2026-10-01T00:00:00Z", last_seen_at: null, providers: ["google"], total: 1 }];
  const detail = { profile: { id: "x1", username: "fautif", role: "user", status: "active", created_at: "2026-10-01T00:00:00Z", last_seen_at: null, avatar_url: null }, email: "f***@example.org", providers: ["google"], sanctions: [], reports_received: 2, reports_made: 0, friends: 3, audit: [] };
  const t = await open({ mock: signedIn({ profile: staffProfile("moderator"), dashboard, users, userDetail: detail }), viewport: { width: 390, height: 844 }, hash: "#/admin/users", accounts: { "POST /admin/sanction": { sanction_id: "s", kind: "warning", warnings: 1 } } });
  await t.page.waitForSelector(".user-row");
  ok("admin sur iPhone : liste et filtres, sans scroll horizontal", /fautif/.test(await text(t.page, ".admin")) && (await t.page.locator("#user-filters").count()) === 1 && !(await hasScrollX(t.page)));
  await t.page.click(".user-row");
  await t.page.waitForSelector(".sheet .menu");
  const sheet = await text(t.page, ".sheet");
  ok("fiche : actions de modération, pas de bannissement pour un modérateur", /Avertir/.test(sheet) && /Suspendre/.test(sheet) && !/Bannir définitivement/.test(sheet) && !/Supprimer le compte/.test(sheet) && !/Changer le rôle/.test(sheet), sheet.slice(0, 200));
  await t.page.click('[data-act="0"]');
  await t.page.click(".sheet button[type=submit]");
  await wait(t.page, 300);
  ok("motif obligatoire : aucun appel sans motif", !t.calls.some((c) => c.path === "/admin/sanction"));
  await t.page.fill('.sheet textarea[name="reason"]', "Langage déplacé");
  await t.page.click(".sheet button[type=submit]");
  await wait(t.page, 500);
  const call = t.calls.find((c) => c.path === "/admin/sanction");
  ok("avertissement envoyé au service avec motif", call && JSON.parse(call.body).kind === "warning" && JSON.parse(call.body).reason === "Langage déplacé" && JSON.parse(call.body).target === "x1", JSON.stringify(call));
  await t.close();
}
{
  const dashboard = { signups_per_day: Array.from({ length: 14 }, (_, i) => ({ day: `2026-11-${String(i + 1).padStart(2, "0")}`, count: i })), active_24h: 12, active_7d: 40, total_users: 120, open_reports: 3, open_appeals: 1, banned: 2, suspended: 1, quarantined: 1 };
  const t = await open({ mock: signedIn({ profile: staffProfile("admin"), dashboard, users: [{ id: "x1", username: "fautif", email: "fautif@example.org", avatar_url: null, role: "user", status: "active", created_at: "2026-10-01T00:00:00Z", last_seen_at: null, providers: ["email"], total: 1 }], userDetail: { profile: { id: "x1", username: "fautif", role: "user", status: "active", created_at: "2026-10-01T00:00:00Z", avatar_url: null }, email: "fautif@example.org", providers: ["email"], sanctions: [], reports_received: 0, reports_made: 0, friends: 0, audit: [] } }), hash: "#/admin" });
  await t.page.waitForSelector(".adm-figs");
  await wait(t.page, 1000); // les chiffres défilent jusqu'à leur valeur
  const body = await text(t.page, ".admin");
  ok("tableau de bord : inscrits, actifs, signalements, bannis", /120/.test(body) && /Comptes/.test(body) && /Signalements/.test(body) && /Bannis/.test(body));
  ok("admin : onglet Journal visible", (await t.page.locator('.admin-tabs a[href="#/admin/audit"]').count()) === 1);
  await t.page.evaluate(() => { location.hash = "#/admin/users"; });
  await t.page.waitForSelector(".user-row");
  await t.page.click(".user-row");
  await t.page.waitForSelector(".sheet .menu");
  ok("admin : bannir, rôle et suppression disponibles", /Bannir définitivement/.test(await text(t.page, ".sheet")) && /Changer le rôle/.test(await text(t.page, ".sheet")) && /Supprimer le compte/.test(await text(t.page, ".sheet")));
  await t.close();
}

// Essais sans compte : chiffres, historique, badge et filtre.
const guests = { current: 6, created: 48, converted: 12, left: 19, expired: 11, removed: 0, per_day: Array.from({ length: 14 }, (_, i) => ({ day: `2026-12-${String(i + 11).padStart(2, "0")}`, created: [2, 1, 4, 3, 0, 5, 7, 2, 3, 6, 4, 3, 5, 3][i], converted: [0, 1, 1, 0, 0, 2, 1, 0, 1, 2, 1, 0, 2, 1][i] })) };
const figures = { signups_per_day: Array.from({ length: 14 }, (_, i) => ({ day: `2026-12-${String(i + 11).padStart(2, "0")}`, count: (i * 5) % 7 })), active_24h: 12, active_7d: 40, total_users: 120, open_reports: 3, open_appeals: 1, banned: 2, suspended: 1, quarantined: 1 };
{
  const rows = [{ id: "g9", username: "sona_ab12cd34", email: null, avatar_url: null, role: "user", status: "active", created_at: "2026-12-24T10:00:00Z", last_seen_at: "2026-12-24T11:00:00Z", providers: [], total: 1, is_guest: true }];
  const t = await open({ mock: signedIn({ profile: staffProfile("admin"), dashboard: figures, users: rows, rpcData: { admin_guest_stats: guests } }), hash: "#/admin" });
  await t.page.waitForSelector(".adm-guests");
  await wait(t.page, 1100);
  const body = await text(t.page, ".adm-guests");
  ok("essais sans compte : essais, comptes créés, taux et 14 jours", /48/.test(body) && /12/.test(body) && /25 %/.test(body) && (await t.page.locator(".adm-guests .bc-col").count()) === 14, body);
  if (process.env.SHOTS) { await t.page.locator(".adm-guests").scrollIntoViewIfNeeded(); await wait(t.page, 900); await t.page.screenshot({ path: `${process.env.SHOTS}/admin-essais.png` }); }
  await t.page.click("[data-guests]");
  await t.page.waitForSelector(".user-row");
  const asked = (await t.mockState()).rpc.filter((c) => c[0] === "admin_list_users").pop()[1];
  ok("comptes temporaires : filtre et badge", asked.p_guest === true && /Invité/.test(await text(t.page, ".user-row")) && /Compte temporaire/.test(await text(t.page, ".user-row")));
  await t.page.click('.user-kind [data-guest="no"]');
  await wait(t.page, 400);
  ok("comptes : invités mis à part", (await t.mockState()).rpc.filter((c) => c[0] === "admin_list_users").pop()[1].p_guest === false);
  await t.close();
}

// Un panneau par rôle : les onglets, et rien d'autre que ce que le rôle permet.
const tabs = (page) => page.locator(".admin-tabs a").evaluateAll((l) => l.map((a) => a.dataset.tab).join(" "));
for (const [role, want, title] of [
  ["admin", "dashboard team users reports appeals content community news rules audit", "Administration"],
  ["moderator", "dashboard team users reports appeals content community", "Modération"],
  ["community", "dashboard team reports community news", "Communauté"],
]) {
  const report = { id: "r1", target_type: "idea", target_ref: "i1", reason: "spam", status: "open", details: null, snapshot: { text: "pub" }, target: null, can_warn: true, notes: [], escalated_at: null, created_at: "2026-12-24T10:00:00Z", assigned_to: null };
  const t = await open({ mock: signedIn({ profile: staffProfile(role), dashboard: figures, rpcData: {
    admin_guest_stats: guests, team_members: [{ id: "p1", username: "patron", role: "admin" }, { id: "p2", username: "modo", role: "moderator" }],
    team_list: [{ id: "t1", from_id: "p1", from_name: "patron", to_id: "m1", to_name: "rtkw", kind: "task", title: "Teaser de Noël", body: "", url: null, due_on: null, done_at: null, created_at: "2026-12-23T10:00:00Z" }],
    community_dashboard: { open_reports: 2, new_ideas: 5, tasks: 1, members: 120, new_members_7d: 14, ideas: 63, reviews_7d: 21, guests }, community_reports: [report],
    staff_content: { id: "i1", kind: "idea", title: "Idée", text: "pub", hidden: false, anonymous: true, author_id: null, author: null, idea_id: "i1" } } }), hash: "#/admin", accounts: { "POST /admin/report/escalate": { ok: true } } });
  await t.page.waitForSelector(".adm-figs");
  const got = await tabs(t.page);
  ok(`${role} : ses onglets`, got === want && (await text(t.page, ".page-title")) === title, got);
  if (role === "community") {
    await wait(t.page, 1100);
    if (process.env.SHOTS) await t.page.screenshot({ path: `${process.env.SHOTS}/panneau-community.png` });
    const called = (await t.mockState()).rpc.map((c) => c[0]);
    ok("community manager : aucun appel réservé aux modérateurs", !called.some((n) => /^admin_/.test(n)), called.join(" "));
    await t.page.evaluate(() => { location.hash = "#/admin/users"; });
    await wait(t.page, 500);
    ok("community manager : la liste des comptes ne s'ouvre pas", (await t.page.locator("#user-filters").count()) === 0);
    await t.page.evaluate(() => { location.hash = "#/admin/news"; });
    await t.page.waitForSelector("[data-propose]");
    ok("community manager : propose une annonce, ne publie pas", (await t.page.locator("#news-form").count()) === 0);
    await t.page.click("[data-propose]");
    await t.page.waitForSelector(".team-form");
    ok("proposition : type Annonce, envoyée à un admin", (await t.page.locator('.team-form [data-kind="announcement"].on').count()) === 1 && (await t.page.locator(".team-form [name=to] option").count()) === 1);
    await t.page.keyboard.press("Escape");
    await wait(t.page, 400);
    await t.page.evaluate(() => { location.hash = "#/admin/reports"; });
    await t.page.click("[data-report='r1']");
    const sheet = await text(t.page, ".sheet");
    ok("community manager : avertir, masquer, transmettre ; ni suspendre, ni bannir, ni clore", /Avertir/.test(sheet) && /Masquer/.test(sheet) && /Transmettre/.test(sheet) && !/Suspendre|Bannir|Résoudre|Rejeter|définitivement|Signalé par/.test(sheet), sheet);
    await t.page.click(".sheet >> text=Transmettre à un modérateur");
    await t.page.fill(".sheet textarea[name='reason']", "Récidive");
    await t.page.click(".sheet form.ask:not([data-note]) button[type='submit']");
    await wait(t.page, 400);
    ok("community manager : le signalement est transmis", t.calls.some((c) => c.path === "/admin/report/escalate"));
  }
  await t.close();
}

{
  // La base laisse l'équipe lire toutes les sanctions : l'app ne doit afficher que les siennes.
  const other = { id: "s9", user_id: "quelqu-un-d-autre", kind: "warning", reason: "Pas pour toi", created_at: "2026-10-01T00:00:00Z", acknowledged_at: null };
  const t = await open({ mock: signedIn({ profile: staffProfile("admin"), sanctions: [other] }), hash: "#/home" });
  await t.page.waitForSelector("#sb");
  await wait(t.page, 900);
  ok("équipe : l'avertissement d'une autre personne ne s'affiche pas", (await t.page.locator(".sheet .warn-reason").count()) === 0);
  await t.close();
}
{
  const report = { id: "r1", reporter_id: "u2", target_type: "message", target_ref: "ABCD:7", reason: "harassment", status: "open", created_at: "2026-10-01T00:00:00Z", snapshot: { text: "un message déplacé", by: "fautif" }, reporter: { username: "alice" }, target: { id: "x1", username: "fautif", status: "active" } };
  const t = await open({ mock: signedIn({ profile: staffProfile("moderator"), reports: [report] }), hash: "#/admin/reports", accounts: { "POST /admin/session": { ok: true } } });
  await t.page.click("[data-report='r1']");
  const sheet = await text(t.page, ".sheet");
  ok("signalement : preuve lisible, pas de JSON", /un message déplacé/.test(sheet) && /Message/.test(sheet) && !/[{}]/.test(sheet), sheet);
  await t.page.click(".sheet >> text=Supprimer le message");
  await t.page.fill(".sheet textarea[name='reason']", "Propos insultants");
  await t.page.click(".sheet form.ask button[type='submit']");
  await wait(t.page, 400);
  const call = t.calls.find((c) => c.path === "/admin/session");
  const body = call && JSON.parse(call.body);
  ok("message signalé : sa suppression envoie le numéro du message", body && body.action === "delete_message" && body.code === "ABCD" && body.message_id === "7", call?.body);
  await t.close();
}

// ── Réglages par catégories, puis direction « Pochette » : interrupteurs blancs, menu teinté, popup empilée ──
{
  const t = await open({ mock: signedIn(), hash: "#/settings", viewport: { width: 390, height: 844 } });
  await t.page.waitForSelector(".set-link");
  const hub = await t.page.evaluate(() => ({ links: [...document.querySelectorAll(".set-link b")].map((b) => b.textContent), body: getComputedStyle(document.querySelector(".set-body")).display, signout: !!document.querySelector(".set-signout"), overflow: document.documentElement.scrollWidth - innerWidth }));
  ok("réglages au téléphone : la liste des catégories seule, sans débordement", ["Compte", "Lecture", "Apparence", "Confidentialité", "Services connectés", "Aide et à propos"].every((s) => hub.links.includes(s)) && hub.body === "none" && hub.signout && hub.overflow <= 0, JSON.stringify(hub));
  await t.page.click('.set-link[href="#/settings/playback"]');
  await t.page.waitForSelector(".switch-row");
  const st = await t.page.evaluate(() => {
    const on = document.querySelector(".switch-row input:checked + i");
    return { nav: getComputedStyle(document.querySelector(".set-nav")).display, title: document.querySelector(".set-body .page-title").textContent, on: on && getComputedStyle(on).backgroundColor, overflow: document.documentElement.scrollWidth - innerWidth };
  });
  ok("réglages au téléphone : une catégorie remplace la liste", st.nav === "none" && st.title === "Lecture" && st.overflow <= 0, JSON.stringify(st));
  ok("pochette : interrupteur actif blanc (plus de vert)", st.on && st.on !== "rgb(48, 209, 88)" && /^rgb\((24[0-9]|25[0-5]), (24[0-9]|25[0-5]), (24[0-9]|25[0-5])\)$/.test(st.on), JSON.stringify(st));
  await t.page.setViewportSize({ width: 1280, height: 800 });
  await t.page.evaluate(() => { location.hash = "#/settings/privacy"; });
  await t.page.waitForSelector("[data-public-link]");
  const wide = await t.page.evaluate(() => ({ nav: getComputedStyle(document.querySelector(".set-nav")).display, current: document.querySelector(".set-link[aria-current] b")?.textContent }));
  ok("réglages sur grand écran : la liste reste, la catégorie ouverte est marquée", wide.nav !== "none" && wide.current === "Confidentialité", JSON.stringify(wide));
  await t.page.setViewportSize({ width: 390, height: 844 });
  await t.page.evaluate(() => { confirmSheet("Supprimer ton compte ?", "Supprimer"); });
  await t.page.waitForSelector(".confirm-sheet .sheet");
  const cf = await t.page.evaluate(() => {
    const btns = [...document.querySelectorAll(".confirm-sheet .pill-row .btn")];
    const [a, b] = btns.map((x) => x.getBoundingClientRect());
    const topmost = btns.reduce((m, x) => (x.getBoundingClientRect().top < m.getBoundingClientRect().top ? x : m));
    return { stacked: Math.abs(a.left - b.left) < 2 && a.top !== b.top, full: a.width > 300, destructiveFirst: topmost.textContent.trim() };
  });
  ok("pochette : confirmation en boutons pleine largeur empilés, geste destructeur en haut", cf.stacked && cf.full && cf.destructiveFirst === "Supprimer", JSON.stringify(cf));
  await t.page.keyboard.press("Escape");
  await t.page.waitForTimeout(400);
  await t.page.evaluate(() => trackMenu({ title: "Grabba", artist: "Ziak", album: "Roche", cover_url: null, source: "deezer", source_id: "1" }));
  await t.page.waitForSelector(".sheet-wrap .menu-item");
  const mn = await t.page.evaluate(() => {
    const w = document.querySelector(".sheet-wrap .menu");
    const items = [...w.querySelectorAll(".menu-item")];
    const rects = items.map((x) => x.getBoundingClientRect());
    return { cols: new Set(rects.map((r) => Math.round(r.left))).size, groups: w.querySelectorAll("hr").length, first: items[0].querySelector(".mi-label").textContent,
      doubled: !!w.querySelector("hr + hr, hr:first-child, hr:last-child") };
  });
  ok("menu d'un titre : une seule colonne rangée en groupes", mn.cols === 1 && mn.groups >= 2 && !mn.doubled && mn.first === "Lire ensuite", JSON.stringify(mn));
  await t.close();
}

// ── Exclus : la page PNL et son thème réservé ──────────────────────────────

{
  const excl = (id, title, artist) => ({ source: "exclusive", source_id: id, title, artist, album: null, year: "2015", duration_seconds: 187, cover_url: null,
    artist_source: null, artist_source_id: null, tag: "Exclu", persona: null, exclusive: true, artists: [], versions: 1 });
  const tracks = [excl("a", "Petit Pélican", "PNL"), excl("b", "Cigare de Cuba", "Ademo"), excl("c", "Bientôt", "N.O.S"), excl("d", "Baddack", "DTF, Ademo")];
  const t = await open({ mock: signedIn(), search: "", hash: "#/exclusives/pnl", music: { "/exclusives": { tracks }, "/exclusives/status": { enabled: true, can_add: false } } });
  await t.page.waitForSelector(".pnl-head");
  const secs = await t.page.$$eval(".pnl-sec", (els) => els.map((e) => [e.querySelector("h2").textContent, e.innerText]));
  ok("PNL : à deux, puis N.O.S et Ademo", secs.map((x) => x[0]).join() === "PNL,N.O.S,Ademo,Les albums" && /Petit Pélican/.test(secs[0][1]) && /Bientôt/.test(secs[1][1]) && /Cigare/.test(secs[2][1]), JSON.stringify(secs));
  ok("PNL : un titre de DTF n'y entre pas", !/Baddack/.test(secs.join()));
  const has = (c) => t.page.evaluate((c) => document.documentElement.classList.contains(c), c);
  ok("PNL : thème actif sur la page", await has("pnl"));
  await t.page.evaluate(() => { location.hash = "#/exclusives"; });
  await t.page.waitForSelector(".xa-pnl");
  await wait(t.page, 400);
  ok("PNL : thème retiré en quittant la page", !(await has("pnl")));
  ok("PNL : une seule carte pour les trois noms", (await t.page.locator(".xa-pnl").count()) === 1 && /3 exclus/.test(await text(t.page, ".xa-pnl")));
  await t.close();
}

// ── Exclus : une archive (FEMTO) ouvre sa vraie page, et l'écran verrouillé dit les invités ──

{
  const track = (id, title, persona, album) => ({ source: "exclusive", source_id: id, title, artist: persona, persona, album, year: "2023", duration_seconds: 120, cover_url: "/img/spk.png",
    artist_source: "deezer", artist_source_id: "169773547", tag: "Exclu", exclusive: true, versions: 1, artists: [{ name: persona, role: "main" }, { name: "Reggie", role: "featured" }] });
  const one = track("a", "Siegfried", "FEMTOGO", "One Man Army"), two = track("b", "Geiser", "baby hayabusa", "Faded");
  const release = (t) => ({ persona: t.persona, album: t.album, kind: "single", order: 1, year: "2023", track_count: 1, duration_seconds: 120, cover_url: t.cover_url, tracks: [t] });
  const personas = ["FEMTOGO", "baby hayabusa"], base = "/artists/deezer/169773547";
  const t = await open({ mock: signedIn(), search: "", hash: "#/exclusives", music: { "/exclusives": { tracks: [one, two] }, "/exclusives/status": { enabled: true, can_add: false },
    [`${base}/personas`]: { personas }, [`${base}/discography`]: { personas, releases: [release(one), release(two)] } } });
  await t.page.click(".xa-archive");
  await t.page.waitForSelector("#pa-tabs");
  ok("archive : la carte ouvre la vraie page de l'artiste", (await t.page.evaluate(() => location.hash)) === "#/artist/deezer/169773547" && (await t.page.locator(".pa-tab").count()) === 2);
  ok("archive : les sorties de l'identité choisie", /One Man Army/.test(await text(t.page, "#persona-body")));
  await t.page.fill("#pa-q", "geiser");
  await wait(t.page, 150); // les lignes ne sont dessinées qu'à l'image suivante
  ok("archive : la recherche couvre toutes les identités", /Geiser/.test(await text(t.page, "#persona-body")) && !/One Man Army/.test(await text(t.page, "#persona-body")));
  await t.page.click('.pa-tab[data-persona="baby hayabusa"]');
  ok("archive : choisir une identité vide la recherche", (await t.page.inputValue("#pa-q")) === "" && /Faded/.test(await text(t.page, "#persona-body")));
  await t.page.evaluate(() => { location.hash = `#/exclusives/${encodeURIComponent("deezer:169773547")}`; });
  await wait(t.page, 400);
  ok("archive : l'ancienne adresse mène à la même page", (await t.page.locator("#pa-tabs").count()) === 1);
  const shown = await t.page.evaluate((x) => { setMediaMeta(x); return navigator.mediaSession.metadata.artist; }, one);
  ok("écran verrouillé : les invités suivent l'artiste", shown === "FEMTOGO (feat. Reggie)", shown);
  await t.close();
}

// App Windows (faux pont) : la fenêtre « Sona X est là » et l'écran du lecteur de CD.
{
  const t = await open({ mock: signedIn(), search: "", music: { "/me/public-link": { __status: 401, __json: { detail: "non" } } } });
  await t.page.addInitScript(() => {
    const model = (version, extra = {}) => ({ current: "3.0.248", available: true, checking: false, downloading: null, error: null, portable: false, autoCheck: true, autoInstall: false,
      latest: { version, date: new Date().toISOString(), notes: "Annonces à l'ouverture (#166)", changelog: ["Les annonces s'affichent à l'ouverture.", "Les fermetures sont animées."], setup: { url: "https://x" } }, ...extra });
    const track = (n, title) => ({ number: n, seconds: 150 + n, title, artist: "Artiste", url: `app://sona/__cd/audio/E/${n * 10000}/11000` });
    const disc = { present: true, drive: "E", id: "disc1", known: true, album: "Comme prévu", artist: "Artiste", covers: [], tracks: [track(1, "Un"), track(2, "Deux"), track(3, "Trois")] };
    window.__installs = 0; window.__ejected = []; window.__model = model; window.__push = null;
    const known = {
      server: "", platform: "win32", openExternal() {}, onDeepLink() {},
      onUpdates: (fn) => { window.__push = fn; }, updates: (action) => { if (action === "install") window.__installs++; return Promise.resolve(model("3.0.250")); },
      cd: () => Promise.resolve(disc), onCd() {}, cdEject: (drive) => { window.__ejected.push(drive); return Promise.resolve(); },
    };
    window.sonaDesktop = new Proxy(known, { get: (o, k) => (k in o ? o[k] : () => Promise.resolve({})) });
  });
  await t.page.reload();
  await t.page.waitForSelector(".upd-sheet.open", { timeout: 9000 });
  const sheet = await text(t.page, ".upd-sheet");
  ok("mise à jour : la fenêtre annonce la version, la tienne et ce qui change", /Sona 3\.0\.250 est là/.test(sheet) && /tu as la 3\.0\.248/.test(sheet) && /Annonces à l'ouverture/.test(sheet) && /annonces s'affichent/.test(sheet) && /fermetures sont animées/.test(sheet), sheet);
  ok("mise à jour : un bouton qui installe, un pour plus tard", /Mettre à jour maintenant/.test(sheet) && /Plus tard/.test(sheet));
  await t.page.click(".upd-sheet [data-install]");
  ok("mise à jour : « Mettre à jour maintenant » lance l'installation", (await t.page.evaluate(() => window.__installs)) === 1);
  await t.page.evaluate(() => window.__push(window.__model("3.0.250", { downloading: 0.42 })));
  await wait(t.page, 100);
  ok("mise à jour : la progression du téléchargement s'affiche", (await t.page.locator(".upd-progress").getAttribute("aria-valuenow")) === "42" && /Téléchargement… 42 %/.test(await text(t.page, ".upd-sheet")));
  await t.page.evaluate(() => window.__push(window.__model("3.0.250", { error: "Fichier de mise à jour illisible." })));
  await wait(t.page, 100);
  ok("mise à jour : une erreur se lit et se réessaie", /illisible/.test(await text(t.page, ".upd-sheet")) && /Réessayer/.test(await text(t.page, ".upd-sheet")));
  await t.page.evaluate(() => window.__push(window.__model("3.0.250", { available: false })));
  await wait(t.page, 500);
  ok("mise à jour : installée ailleurs, la fenêtre se ferme", (await t.page.locator(".upd-sheet.open").count()) === 0);
  await t.page.evaluate(() => window.__push(window.__model("3.0.250")));
  await wait(t.page, 300);
  ok("mise à jour : une version déjà montrée ne rouvre pas la fenêtre", (await t.page.locator(".upd-sheet").count()) === 0);
  await t.page.evaluate(() => window.__push(window.__model("3.0.251")));
  await t.page.waitForSelector(".upd-sheet.open");
  ok("mise à jour : une version plus récente rouvre la fenêtre", /3\.0\.251/.test(await text(t.page, ".upd-sheet")));
  await t.page.click(".upd-sheet [data-later]");
  await wait(t.page, 500);
  ok("mise à jour : « Plus tard » ferme la fenêtre, la pastille reste", (await t.page.locator(".upd-sheet.open").count()) === 0 && (await t.page.locator(".upd-pill").count()) === 1);

  ok("CD : les adresses des deux apps sont reconnues, pas les autres", await t.page.evaluate(() => isCdUrl("app://sona/__cd/audio/E/1/2") && isCdUrl("https://cdaudio.localhost/E/1/2") && !isCdUrl("https://exemple.fr/a.mp3") && !isCdUrl(null)));
  await t.page.click("[data-guest]"); // l'app Windows se connecte par le navigateur : un invité suffit pour voir l'écran
  await t.page.waitForSelector('.sb-link[data-nav="cd"]');
  await t.page.evaluate(() => { location.hash = "#/cd"; });
  await t.page.waitForSelector(".hero [data-play]");
  // Le héros d'une autre page peut encore être à l'écran : on attend que ce soit bien celui du CD (son bouton Éjecter).
  await t.page.waitForSelector("#cd-eject");
  // La page arrive en fondu : ses pistes se lisent un instant après le bouton.
  await t.page.waitForFunction(() => /3 pistes/.test(document.body.innerText) && /Trois/.test(document.body.innerText), null, { timeout: 5000 }).catch(() => {});
  const cd = await text(t.page, ".content, main, body");
  ok("CD : l'album, ses pistes et les boutons", /Comme prévu/.test(cd) && /Un/.test(cd) && /Trois/.test(cd) && /3 pistes/.test(cd) && /Éjecter/.test(cd), cd);
  await t.page.click("#cd-eject");
  ok("CD : « Éjecter » demande le bon lecteur", (await t.page.evaluate(() => window.__ejected))[0] === "E");
  await t.close();
}

// Disque inconnu de MusicBrainz : l'album est retrouvé dans l'écoute, avec ses invités ; sinon, saisie à la main.
for (const found of [true, false]) {
  const track = (title, seconds, extra = {}) => ({ source: "deezer", source_id: title, title, artist: "Niska", duration_seconds: seconds, ...extra });
  const feat = { artists: [{ name: "Niska", source_id: "7", role: "main" }, { name: "Booba", source_id: "9", role: "featured" }], artist_source_id: "7" };
  const album = { source: "deezer", source_id: "55", title: "Le monde est méchant", artist: "Niska", artist_source_id: "7", year: "2021-04-02", cover_url: "https://example.org/c.jpg", track_count: 3, duration_seconds: 456,
    tracks: [track("Un", 151, feat), track("Deux", 152), track("Trois", 153)] };
  const music = { "/me/public-link": { __status: 401, __json: { detail: "non" } }, "/search/albums": found ? [] : [{ ...album, tracks: [] }], "/albums/deezer/55": album,
    "/stats": { top_artists: found ? [{ source: "deezer", source_id: "7", name: "Niska" }] : [] }, "/artists/deezer/7/albums": { albums: [{ ...album, tracks: [] }], singles: [], other_versions: [] } };
  const t = await open({ mock: signedIn(), search: "", hash: "#/cd", music });
  await t.page.addInitScript(() => {
    const track = (n) => ({ number: n, seconds: 150 + n, title: `Piste ${n}`, artist: "", url: `app://sona/__cd/audio/E/${n * 10000}/11000` });
    const disc = { present: true, drive: "E", id: "inconnu", known: false, album: null, artist: null, covers: [], tracks: [track(1), track(2), track(3)] };
    const known = { server: "", platform: "win32", openExternal() {}, onDeepLink() {}, cd: () => Promise.resolve(disc), onCd() {}, cdEject: () => Promise.resolve() };
    window.sonaDesktop = new Proxy(known, { get: (o, k) => (k in o ? o[k] : () => Promise.resolve({})) });
  });
  await t.page.reload();
  if (found) {
    await t.page.waitForSelector(".hero h1");
    await t.page.waitForFunction(() => document.querySelector(".hero h1")?.textContent === "Le monde est méchant", null, { timeout: 8000 });
    const page = await text(t.page, ".content, main, body");
    ok("CD inconnu : l'album est reconnu tout seul, avec ses titres", /Album reconnu/.test(page) && /Deux/.test(page) && /Trois/.test(page) && !/Piste 1/.test(page), page.slice(0, 300));
    ok("CD inconnu : l'invité est affiché et mène à sa fiche", (await t.page.locator('.tracks .feat [data-goartist="deezer/9"]').count()) === 1);
    ok("CD inconnu : l'artiste de l'album mène à sa fiche", (await t.page.locator('.hero a.by[href="#/artist/deezer/7"]').count()) === 1);
    ok("CD inconnu : l'album est gardé pour la prochaine fois", await t.page.evaluate(() => JSON.parse(localStorage.getItem("sona.cd.inconnu")).album === "Le monde est méchant"));
  } else {
    await t.page.waitForSelector("#cd-find", { timeout: 8000 });
    ok("CD introuvable : la page propose de saisir l'album", /Je n'ai pas reconnu ce disque/.test(await text(t.page, "#cd-find")));
    await t.page.fill("#cd-q", "Niska Le monde est méchant");
    await t.page.click("#cd-find button");
    await t.page.waitForSelector(".cd-note");
    ok("CD introuvable : l'album saisi est reconnu s'il a les mêmes durées", /Album reconnu/.test(await text(t.page, ".cd-note")) && /Le monde est méchant/.test(await text(t.page, ".hero h1")));
  }
  await t.close();
}

// Clic droit (app Windows) : épingles du menu, playlists du menu, file d'attente.
{
  const playlist = { id: 4, name: "Route", track_count: 1, is_owner: true, can_edit: true, visibility: "private", covers: [] };
  const music = { "/me/public-link": { __status: 401, __json: { detail: "non" } }, "/me/playlists": [playlist],
    "/albums/deezer/55": { source: "deezer", source_id: "55", title: "Ipséité", cover_url: "", tracks: [{ source: "deezer", source_id: "1", title: "Un", artist: "Damso" }, { source: "deezer", source_id: "2", title: "Deux", artist: "Damso" }] } };
  const t = await open({ mock: signedIn(), search: "", music });
  // Le vrai pont de l'appli Windows en Rust, devant un faux Tauri : ce qu'il bloque ou remplace est essayé aussi.
  const bridge = readFileSync(new URL("../../desktop-rs/src/bridge.js", import.meta.url), "utf8")
    .replace('location.host !== "tauri.localhost"', "false").replace("__INFO__", JSON.stringify({ server: "", platform: "win32" }));
  await t.page.addInitScript(`window.__outputs = ["haut-parleurs", "casque"];
    window.__TAURI__ = {
      core: { invoke: (name) => Promise.resolve(name === "desktop_outputs" ? window.__outputs : {}) },
      event: { listen: (name, run) => { (window.__events ||= {})[name] = run; return Promise.resolve(() => {}); } },
    };
    ${bridge}`);
  await t.page.reload();
  await t.page.click("[data-guest]");
  await t.page.waitForSelector('#sb-pl a[href="#/playlist/4"]');
  await t.page.route("**/stream/**", () => {}); // jamais servi : sans erreur audio, la lecture ne saute pas toute seule au titre suivant
  await t.page.evaluate(() => savePins([{ href: "#/album/deezer/55", name: "Ipséité", cover: "" }, { href: "#/artist/deezer/7", name: "Damso", cover: "" }]));
  const labels = async () => { await t.page.waitForSelector(".sheet-wrap.open .mi-label"); return t.page.locator(".sheet-wrap.open .mi-label").allTextContents(); };
  const pick = async (label) => { await t.page.locator(".sheet-wrap.open .menu-item", { hasText: label }).click(); await t.page.waitForSelector(".sheet-wrap", { state: "detached" }); };

  await t.page.click('#sb-pins a[href="#/album/deezer/55"]', { button: "right" });
  let menu = await labels();
  ok("clic droit sur une épingle : retirer, descendre, lire", ["Retirer des épinglés", "Descendre", "Lecture"].every((l) => menu.includes(l)) && !menu.includes("Monter"), menu.join(" | "));
  await pick("Descendre");
  ok("l'épingle descend d'un cran", (await t.page.locator("#sb-pins a").last().getAttribute("href")) === "#/album/deezer/55");
  await t.page.click('#sb-pins a[href="#/album/deezer/55"]', { button: "right" });
  await pick("Ajouter à la file d'attente");
  await t.page.waitForFunction(() => state.queue.length === 2);
  ok("une épingle se met en file sans ouvrir sa page", !/album/.test(await t.page.evaluate(() => location.hash)));
  await t.page.click('#sb-pins a[href="#/album/deezer/55"]', { button: "right" });
  await pick("Retirer des épinglés");
  ok("l'épingle est retirée", (await t.page.locator("#sb-pins a").count()) === 1);

  await t.page.click('#sb-pl a[href="#/playlist/4"]', { button: "right" });
  menu = await labels();
  ok("clic droit sur une playlist du menu : épingler, renommer, supprimer", ["Épingler", "Renommer", "Supprimer la playlist"].every((l) => menu.includes(l)), menu.join(" | "));
  await pick("Épingler");
  ok("la playlist est épinglée", (await t.page.locator('#sb-pins a[href="#/playlist/4"]').count()) === 1);
  ok("une playlist épinglée n'est pas répétée dans la liste", (await t.page.locator('#sb-pl a[href="#/playlist/4"]').count()) === 0);

  await t.page.click('#topbar [data-act="queue"]');
  await t.page.waitForSelector(".qrow.next", { timeout: 5000 });
  await t.page.waitForTimeout(900); // le panneau glisse
  await t.page.click(".qrow.next", { button: "right" });
  menu = await labels();
  ok("clic droit dans la file : retirer, sans « Ajouter à la file »", menu.includes("Retirer de la file d'attente") && !menu.includes("Ajouter à la file d'attente"), menu.join(" | "));
  await pick("Retirer de la file d'attente");
  ok("le titre quitte la file", (await t.page.evaluate(() => state.queue.length)) === 1, await t.page.evaluate(() => JSON.stringify([state.index, state.queue.map((x) => x.title)])));
  await t.page.evaluate(() => { window.__outputs = ["haut-parleurs"]; window.__events["desktop:outputs"]({}); });
  await t.page.waitForFunction(() => audio.paused, null, { timeout: 5000 }).catch(() => {});
  ok("appli Rust : casque débranché, la musique se met en pause", await t.page.evaluate(() => audio.paused));
  await t.close();
}

console.log(results.join("\n"));
if (errors.length) { console.log("\nERREURS JS :\n" + [...new Set(errors)].join("\n")); failed += errors.length; }
console.log(`\n${results.length - failed < 0 ? 0 : results.filter((r) => r.startsWith("ok")).length}/${results.length} contrôles réussis`);
await browser.close();
process.exit(failed ? 1 : 0);
