//! Appels au serveur Sona (mêmes routes que la page web) et modèles reçus.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

const INDEX: &str = include_str!("../../web/index.html");

/// Une valeur `<meta name="…" content="…">` de web/index.html (adresses publiques du serveur).
fn meta(name: &str) -> String {
    INDEX
        .split_once(&format!("name=\"{name}\""))
        .and_then(|(_, rest)| rest.split_once("content=\""))
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(value, _)| value.trim().trim_end_matches('/').to_string())
        .unwrap_or_default()
}

pub struct Config {
    pub server: String,
    pub supabase_url: String,
    pub supabase_key: String,
    pub accounts: String,
    pub site: String,
}

pub fn config() -> &'static Config {
    static CONFIG: OnceLock<Config> = OnceLock::new();
    CONFIG.get_or_init(|| Config {
        server: meta("sona-server"),
        supabase_url: meta("sona-supabase-url"),
        supabase_key: meta("sona-supabase-key"),
        accounts: meta("sona-accounts"),
        site: Some(meta("sona-site")).filter(|s| !s.is_empty()).unwrap_or_else(|| "https://www.trysona.fr".into()),
    })
}

pub fn http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(concat!("Sona-Windows/", env!("CARGO_PKG_VERSION")))
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .expect("client HTTP")
    })
}

#[derive(Deserialize, Serialize, Clone, Debug, Default, PartialEq)]
pub struct Track {
    // L'historique contient des écoutes sans source (import Last.fm) : `null` ne doit pas faire perdre la liste.
    #[serde(default, deserialize_with = "or_empty")]
    pub source: String,
    #[serde(default, deserialize_with = "or_empty")]
    pub source_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub duration_seconds: Option<i64>,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub artist_source_id: Option<String>,
    #[serde(default)]
    pub album_source_id: Option<String>,
}

fn or_empty<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

impl Track {
    pub fn key(&self) -> String {
        format!("{}:{}", self.source, self.source_id)
    }
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct Mix {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub covers: Vec<String>,
    #[serde(default)]
    pub tracks: Vec<Track>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct Release {
    pub source: String,
    pub source_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub cover_url: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct Playlist {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub track_count: Option<i64>,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub covers: Option<Vec<String>>,
    #[serde(default)]
    pub import_status: Option<String>,
}

/// Tout ce que montre l'accueil : gardé tel quel sur le disque pour s'afficher au lancement avant le réseau.
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct Home {
    #[serde(default)]
    pub mixes: Vec<Mix>,
    #[serde(default)]
    pub recent: Vec<Track>,
    #[serde(default)]
    pub releases: Vec<Release>,
    #[serde(default)]
    pub playlists: Vec<Playlist>,
}

#[derive(Debug)]
pub enum ApiError {
    /// Le jeton n'est plus accepté : il faut le renouveler (ou se reconnecter).
    Unauthorized,
    /// Le serveur a répondu non : code, et son explication quand il en donne une.
    Refused(u16, String),
    Other(String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Unauthorized => write!(f, "Session expirée"),
            ApiError::Refused(_, m) | ApiError::Other(m) => write!(f, "{m}"),
        }
    }
}

pub async fn get<T: serde::de::DeserializeOwned>(path: &str, token: &str) -> Result<T, ApiError> {
    let response = http()
        .get(format!("{}{path}", config().server))
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| ApiError::Other(format!("Serveur injoignable : {e}")))?;
    let response = accepted(response).await?;
    response.json().await.map_err(|e| ApiError::Other(format!("Réponse illisible : {e}")))
}

/// Un envoi (écoute, « en train d'écouter », j'aime). La réponse n'est pas lue.
pub async fn send(method: reqwest::Method, path: &str, token: &str, body: Option<serde_json::Value>) -> Result<(), ApiError> {
    request(method, path, token, body).await.map(drop)
}

/// Une création : le serveur rend ce qu'il a fait.
pub async fn create(path: &str, token: &str, body: serde_json::Value) -> Result<serde_json::Value, ApiError> {
    let response = request(reqwest::Method::POST, path, token, Some(body)).await?;
    response.json().await.map_err(|e| ApiError::Other(format!("Réponse illisible : {e}")))
}

async fn request(method: reqwest::Method, path: &str, token: &str, body: Option<serde_json::Value>) -> Result<reqwest::Response, ApiError> {
    let mut request = http().request(method, format!("{}{path}", config().server)).bearer_auth(token);
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request.send().await.map_err(|e| ApiError::Other(format!("Serveur injoignable : {e}")))?;
    accepted(response).await
}

async fn accepted(response: reqwest::Response) -> Result<reqwest::Response, ApiError> {
    let code = response.status().as_u16();
    match code {
        401 => Err(ApiError::Unauthorized),
        _ if response.status().is_success() => Ok(response),
        _ => Err(ApiError::Refused(code, explanation(code, &response.bytes().await.unwrap_or_default()))),
    }
}

/// Le champ `detail` du serveur, sinon le code.
fn explanation(code: u16, body: &[u8]) -> String {
    serde_json::from_slice::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v["detail"].as_str().map(|d| d.chars().take(200).collect()))
        .unwrap_or_else(|| format!("Erreur {code}"))
}

/// Tous les titres aimés (clés `source:id`), page par page.
pub async fn liked_keys(token: &str) -> Result<std::collections::HashSet<String>, ApiError> {
    const PAGE: usize = 500;
    let mut keys = std::collections::HashSet::new();
    // shortcut: 20 pages (10 000 titres), à relever si un compte les dépasse.
    for page in 0..20 {
        let body: serde_json::Value = get(&format!("/library/track?limit={PAGE}&offset={}", page * PAGE), token).await?;
        if add_keys(&mut keys, &body) < PAGE {
            break;
        }
    }
    Ok(keys)
}

/// Ajoute les clés d'une page de la bibliothèque ; rend le nombre de lignes de la page.
fn add_keys(keys: &mut std::collections::HashSet<String>, body: &serde_json::Value) -> usize {
    let items = body["items"].as_array().map(Vec::as_slice).unwrap_or_default();
    keys.extend(items.iter().filter_map(|i| Some(format!("{}:{}", i["source"].as_str()?, i["source_id"].as_str()?))));
    items.len()
}

#[cfg(test)]
mod answer_tests {
    use super::*;

    #[test]
    fn explication_et_titres_aimes() {
        assert_eq!(explanation(429, br#"{"detail":"Trop de demandes."}"#), "Trop de demandes.");
        assert_eq!(explanation(502, b"<html>"), "Erreur 502");
        let mut keys = std::collections::HashSet::new();
        let page = serde_json::json!({ "items": [{ "source": "d", "source_id": "1" }, { "source": "d" }] });
        assert_eq!(add_keys(&mut keys, &page), 2);
        assert!(keys.contains("d:1") && keys.len() == 1);
    }
}

/// Qui parle : le champ `sub` du jeton (lu, pas vérifié — c'est le serveur qui vérifie).
pub fn subject(token: &str) -> Option<String> {
    use base64::Engine;
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let claims: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    claims["sub"].as_str().filter(|s| s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).map(str::to_string)
}

/// Le prénom (ou le pseudo) du compte, pour la salutation.
pub async fn first_name(token: &str) -> Option<String> {
    let id = subject(token)?;
    let rows: serde_json::Value = http()
        .get(format!("{}/rest/v1/profiles?select=display_name,username&id=eq.{id}", config().supabase_url))
        .header("apikey", &config().supabase_key)
        .bearer_auth(token)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    pick_name(&rows[0])
}

fn pick_name(profile: &serde_json::Value) -> Option<String> {
    ["display_name", "username"]
        .iter()
        .filter_map(|k| profile[*k].as_str())
        .filter_map(|s| s.split_whitespace().next())
        .map(|s| s.chars().take(30).collect())
        .next()
}

/// L'accueil : les cinq appels en parallèle, chacun toléré en échec (comme la page web).
/// `kept` : l'accueil déjà là, gardé pour les parties que le serveur ne rend pas cette fois.
pub async fn home(token: &str, kept: &Home) -> Result<Home, ApiError> {
    let (mixes, recent, releases, playlists) = tokio::join!(
        get::<Vec<Mix>>("/home/mixes", token),
        get::<Vec<Track>>("/plays/recent?limit=80", token),
        get::<Vec<Release>>("/releases", token),
        get::<Vec<Playlist>>("/me/playlists", token),
    );
    let refused = matches!(mixes, Err(ApiError::Unauthorized))
        || matches!(recent, Err(ApiError::Unauthorized))
        || matches!(releases, Err(ApiError::Unauthorized))
        || matches!(playlists, Err(ApiError::Unauthorized));
    if refused {
        return Err(ApiError::Unauthorized);
    }
    if let (Err(e), true) = (&mixes, recent.is_err() && releases.is_err() && playlists.is_err()) {
        return Err(ApiError::Other(e.to_string()));
    }
    // Les mixes d'artistes sont ajoutés ensuite : ceux d'avant ne sont repris que si le serveur n'en rend aucun.
    let mut mixes = mixes.unwrap_or_else(|_| kept.mixes.clone());
    let recent = recent.unwrap_or_else(|_| kept.recent.clone());
    let room = crate::home::MIXES_MAX.saturating_sub(mixes.len());
    mixes.extend(artist_mixes(token, crate::home::mix_seeds(&recent, room)).await);
    Ok(Home {
        mixes,
        recent,
        releases: releases.unwrap_or_else(|_| kept.releases.clone()),
        playlists: playlists.unwrap_or_else(|_| kept.playlists.clone()),
    })
}

/// Le serveur ne fabrique que trois mixes : les autres sont les radios de tes artistes du moment.
async fn artist_mixes(token: &str, seeds: Vec<crate::home::Seed>) -> Vec<Mix> {
    let mut calls = tokio::task::JoinSet::new();
    for (i, seed) in seeds.into_iter().enumerate() {
        let token = token.to_string();
        calls.spawn(async move {
            let path = format!("/artists/{}/{}/radio", encode(&seed.source), encode(&seed.artist_id));
            let tracks = get::<Vec<Track>>(&path, &token).await.unwrap_or_default();
            (i, crate::home::artist_mix(seed, tracks))
        });
    }
    let mut found = Vec::new();
    while let Some(done) = calls.join_next().await {
        if let Ok((i, Some(mix))) = done {
            found.push((i, mix));
        }
    }
    found.sort_by_key(|(i, _)| *i);
    found.into_iter().map(|(_, mix)| mix).collect()
}

/// Un texte placé dans une adresse.
pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// Adresse d'écoute d'un titre (le jeton est dans l'adresse : le lecteur ne peut pas porter d'en-tête).
pub fn stream_url(track: &Track, token: &str) -> String {
    format!("{}/stream/{}/{}?token={}&quality=best", config().server, encode(&track.source), encode(&track.source_id), encode(token))
}

/// Pochette en taille voulue (adresses Deezer `…/1000x1000-….jpg`).
pub fn cover_size(url: &str, size: u32) -> String {
    let Some((base, name)) = url.rsplit_once('/') else { return url.into() };
    let Some((dims, rest)) = name.split_once(['-', '.']) else { return url.into() };
    let square = dims.split_once('x').is_some_and(|(a, b)| a == b && a.parse::<u32>().is_ok());
    if square && name.ends_with(".jpg") {
        format!("{base}/{size}x{size}{}{rest}", &name[dims.len()..dims.len() + 1])
    } else {
        url.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adresses_publiques_lues_dans_la_page() {
        let c = config();
        assert!(c.server.starts_with("https://"), "{}", c.server);
        assert!(c.supabase_url.contains("supabase"));
        assert!(c.supabase_key.len() > 20);
        assert!(c.accounts.starts_with("https://"));
    }

    #[test]
    fn adresse_d_ecoute_et_pochette() {
        let t = Track { source: "deezer".into(), source_id: "a b/1".into(), ..Default::default() };
        let url = stream_url(&t, "jeton+1");
        assert!(url.contains("/stream/deezer/a%20b%2F1?token=jeton%2B1&quality=best"), "{url}");
        assert_eq!(cover_size("https://d/x/1000x1000-000000-80-0-0.jpg", 300), "https://d/x/300x300-000000-80-0-0.jpg");
        assert_eq!(cover_size("https://d/x/a.png", 300), "https://d/x/a.png");
    }

    #[test]
    fn ecoute_sans_source_ne_perd_pas_l_historique() {
        let plays: Vec<Track> = serde_json::from_str(r#"[{"source":null,"source_id":null,"title":"a"},{"source":"deezer","source_id":"1"}]"#).unwrap();
        assert_eq!((plays.len(), plays[0].source.as_str(), plays[1].source.as_str()), (2, "", "deezer"));
    }

    #[test]
    fn nom_du_compte() {
        // En-tête.{"sub":"ab-12"}.signature
        assert_eq!(subject("x.eyJzdWIiOiJhYi0xMiJ9.y").as_deref(), Some("ab-12"));
        assert!(subject("pas un jeton").is_none());
        assert_eq!(pick_name(&serde_json::json!({ "display_name": "", "username": "lea" })).as_deref(), Some("lea"));
        assert_eq!(pick_name(&serde_json::json!({ "display_name": "Léa Martin" })).as_deref(), Some("Léa"));
    }

    #[test]
    fn accueil_tolere_les_champs_manquants() {
        let home: Home = serde_json::from_str(r#"{"mixes":[{"id":"m","tracks":[{"source":"d","source_id":"1","extra":1}]}]}"#).unwrap();
        assert_eq!(home.mixes[0].tracks[0].source_id, "1");
        assert!(home.recent.is_empty());
    }
}
