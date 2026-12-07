//! Connexion « Se connecter avec Last.fm » (`app/providers/lastfm_auth.py`) : jeton, session
//! signée, profil. Aussi : scrobbling, ♥ et lecture de l'historique pour les imports.

use std::{collections::BTreeMap, time::Duration};

use serde_json::Value;

const PLACEHOLDER_IMAGE: &str = "2a96cbd8b46e442fc41c2b86b821562f";

#[derive(Debug)]
pub struct LastfmError(pub String);

impl std::fmt::Display for LastfmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Signature Last.fm : paramètres triés, clé+valeur concaténées, secret en suffixe, MD5 —
/// `format` et `callback` exclus.
pub fn sign(params: &BTreeMap<String, String>, secret: &str) -> String {
    let payload: String =
        params.iter().filter(|(k, _)| !matches!(k.as_str(), "format" | "callback")).map(|(k, v)| format!("{k}{v}")).collect();
    format!("{:x}", md5::compute(format!("{payload}{secret}")))
}

pub struct LastfmSession {
    pub username: String,
    pub key: String,
}

pub struct LastfmProfile {
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
}

pub struct Lastfm {
    http: reqwest::Client,
    base: String,
    api_key: String,
    secret: String,
}

impl Lastfm {
    pub fn new(base: &str, api_key: &str, secret: &str) -> Self {
        Lastfm {
            http: reqwest::Client::builder().timeout(Duration::from_secs(20)).build().expect("client Last.fm"),
            base: base.to_owned(),
            api_key: api_key.to_owned(),
            secret: secret.to_owned(),
        }
    }

    async fn call(&self, method: &str, params: &[(&str, &str)], signed: bool, post: bool) -> Result<Value, LastfmError> {
        let mut data: BTreeMap<String, String> = BTreeMap::new();
        data.insert("method".into(), method.into());
        data.insert("api_key".into(), self.api_key.clone());
        data.extend(params.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())));
        if signed {
            let sig = sign(&data, &self.secret);
            data.insert("api_sig".into(), sig);
        }
        data.insert("format".into(), "json".into());
        // Pas de contrôle du statut : Last.fm répond ses erreurs en JSON, avec un code 4xx.
        let body: Value = async {
            let request = if post { self.http.post(&self.base).form(&data) } else { self.http.get(&self.base).query(&data) };
            request.send().await?.json().await
        }
            .await
            .map_err(|e: reqwest::Error| LastfmError(format!("Last.fm injoignable : {}", e.without_url())))?;
        if let Some(error) = body.get("error") {
            let message = body.get("message").filter(|m| !m.is_null() && *m != "").unwrap_or(error);
            let message = message.as_str().map_or_else(|| message.to_string(), str::to_owned);
            return Err(LastfmError(format!("Last.fm : {message}")));
        }
        Ok(body)
    }

    pub async fn get_token(&self) -> Result<String, LastfmError> {
        let body = self.call("auth.getToken", &[], true, false).await?;
        match body.get("token").and_then(Value::as_str).filter(|t| !t.is_empty()) {
            Some(t) => Ok(t.to_owned()),
            None => Err(LastfmError("Last.fm : jeton de connexion invalide.".into())),
        }
    }

    pub async fn get_session(&self, token: &str) -> Result<LastfmSession, LastfmError> {
        let body = self.call("auth.getSession", &[("token", token)], true, false).await?;
        let session = body.get("session").unwrap_or(&Value::Null);
        let field = |k: &str| session.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
        match (field("name"), field("key")) {
            (Some(username), Some(key)) => Ok(LastfmSession { username, key }),
            _ => Err(LastfmError("Last.fm : session invalide.".into())),
        }
    }

    /// ♥ (`loved`) ou retrait du ♥ d'un titre sur le profil Last.fm.
    pub async fn love(&self, session_key: &str, title: &str, artist: &str, loved: bool) -> Result<(), LastfmError> {
        let method = if loved { "track.love" } else { "track.unlove" };
        self.call(method, &[("sk", session_key), ("track", title), ("artist", artist)], true, true).await.map(|_| ())
    }

    /// « En train d'écouter » sur le profil Last.fm (s'efface tout seul à la fin du titre ou au scrobble suivant).
    pub async fn update_now_playing(&self, session_key: &str, title: &str, artist: &str, album: Option<&str>, duration: Option<i64>) -> Result<(), LastfmError> {
        let duration = duration.filter(|d| *d != 0).map(|d| d.to_string());
        let mut params = vec![("sk", session_key), ("track", title), ("artist", artist)];
        if let Some(a) = album.filter(|a| !a.is_empty()) {
            params.push(("album", a));
        }
        if let Some(d) = &duration {
            params.push(("duration", d));
        }
        self.call("track.updateNowPlaying", &params, true, true).await.map(|_| ())
    }

    /// Écoutes terminées sur le profil Last.fm, par lots de 50 (le maximum accepté).
    pub async fn scrobble(&self, session_key: &str, plays: &[crate::repo::Play]) -> Result<(), LastfmError> {
        for batch in plays.chunks(50) {
            let mut owned: Vec<(String, String)> = Vec::new();
            for (i, p) in batch.iter().enumerate() {
                owned.push((format!("artist[{i}]"), p.artist.clone()));
                owned.push((format!("track[{i}]"), p.title.clone()));
                owned.push((format!("timestamp[{i}]"), crate::stats::parse_iso(&p.played_at).timestamp().to_string()));
                if let Some(a) = p.album.as_deref().filter(|a| !a.is_empty()) {
                    owned.push((format!("album[{i}]"), a.to_owned()));
                }
                if let Some(d) = p.duration_seconds.filter(|d| *d != 0) {
                    owned.push((format!("duration[{i}]"), d.to_string()));
                }
            }
            let mut params: Vec<(&str, &str)> = vec![("sk", session_key)];
            params.extend(owned.iter().map(|(k, v)| (k.as_str(), v.as_str())));
            self.call("track.scrobble", &params, true, true).await?;
        }
        Ok(())
    }

    /// Une page de l'historique (200 écoutes) à partir de `since` (secondes), et le nombre de pages. Une clé API suffit.
    pub async fn recent_tracks(&self, user: &str, page: i64, since: Option<i64>) -> Result<(Vec<crate::repo::Play>, i64), LastfmError> {
        let (page, since) = (page.to_string(), since.map(|s| s.to_string()));
        let mut params = vec![("user", user), ("limit", "200"), ("page", page.as_str())];
        if let Some(s) = &since {
            params.push(("from", s));
        }
        let body = self.call("user.getrecenttracks", &params, false, false).await?;
        let recent = &body["recenttracks"];
        // Une seule écoute : Last.fm renvoie un objet au lieu d'une liste.
        let tracks = match &recent["track"] {
            Value::Array(a) => a.clone(),
            v @ Value::Object(_) => vec![v.clone()],
            _ => Vec::new(),
        };
        Ok((tracks.iter().filter_map(play_from_json).collect(), number(&recent["@attr"]["totalPages"]).unwrap_or(0)))
    }

    /// Titres aimés du profil, du plus récent au plus ancien : (titre, artiste, date du ♥).
    pub async fn loved_tracks(&self, username: &str) -> Result<Vec<(String, String, Option<i64>)>, LastfmError> {
        const MAX: usize = 2000;
        let mut loved = Vec::new();
        let (mut page, mut total_pages) = (1, 1);
        while page <= total_pages && loved.len() < MAX {
            let current = page.to_string();
            let body = self.call("user.getLovedTracks", &[("user", username), ("limit", "200"), ("page", &current)], false, false).await?;
            let block = &body["lovedtracks"];
            total_pages = number(&block["@attr"]["totalPages"]).unwrap_or(1);
            for item in block["track"].as_array().into_iter().flatten() {
                if let (Some(title), Some(artist)) = (text(&item["name"]), text(&item["artist"])) {
                    loved.push((title, artist, number(&item["date"]["uts"])));
                }
            }
            page += 1;
        }
        loved.truncate(MAX);
        Ok(loved)
    }

    /// Nom et avatar publics ; sans réponse, un profil vide (jamais une erreur).
    pub async fn profile(&self, username: &str) -> LastfmProfile {
        let Ok(body) = self.call("user.getInfo", &[("user", username)], false, false).await else {
            return LastfmProfile { display_name: None, avatar_url: None };
        };
        let user = body.get("user").unwrap_or(&Value::Null);
        let avatar = user
            .get("image")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|i| i.get("#text").and_then(Value::as_str))
            .filter(|u| !u.is_empty() && !u.contains(PLACEHOLDER_IMAGE))
            .last()
            .map(str::to_owned);
        let display_name = user.get("realname").and_then(Value::as_str).map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
        LastfmProfile { display_name, avatar_url: avatar }
    }
}

/// Last.fm met ses nombres entre guillemets.
fn number(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str()?.parse().ok())
}

/// `"x"`, `{"#text": "x"}` ou `{"name": "x"}` selon la méthode.
fn text(v: &Value) -> Option<String> {
    let v = if v.is_object() { v.get("#text").filter(|t| t.as_str().is_some_and(|s| !s.is_empty())).unwrap_or(&v["name"]) } else { v };
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

fn play_from_json(d: &Value) -> Option<crate::repo::Play> {
    if d["@attr"]["nowplaying"] == "true" {
        return None; // en cours d'écoute : pas encore une écoute terminée
    }
    let played_at = chrono::DateTime::from_timestamp(number(&d["date"]["uts"])?, 0)?;
    // L'étoile grise que Last.fm renvoie à la place des pochettes depuis 2019 : autant ne rien stocker.
    let cover = d["image"].as_array().into_iter().flatten().filter_map(|i| i["#text"].as_str()).filter(|u| !u.is_empty() && !u.contains(PLACEHOLDER_IMAGE)).last();
    Some(crate::repo::Play {
        played_at: crate::stats::to_utc_iso(&played_at),
        title: text(&d["name"])?,
        artist: text(&d["artist"])?,
        album: text(&d["album"]),
        cover_url: cover.map(str::to_owned),
        origin: "lastfm".into(),
        source: None,
        source_id: None,
        artist_source_id: None,
        album_source_id: None,
        duration_seconds: None,
        listened_seconds: None,
        lat: None,
        lon: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_comme_python() {
        // Valeur lue dans Python : sign({"method": "auth.getToken", "api_key": "K", "token": "é t", "format": "json", "callback": "x"}, "S")
        let params: BTreeMap<String, String> = [("method", "auth.getToken"), ("api_key", "K"), ("token", "é t"), ("format", "json"), ("callback", "x")]
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .into();
        assert_eq!(sign(&params, "S"), "50b5ee238ba3a91fe5dbcdade77c8899");
    }
}
