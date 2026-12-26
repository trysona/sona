//! Détection d'un lien musical dans un texte libre (`app/providers/link_detect.py`). Les liens courts
//! (`deezer.page.link`…) se suivent par une requête.

use std::sync::LazyLock;

use regex::{Regex, RegexBuilder};

#[derive(Debug, PartialEq, Eq)]
pub struct DetectedLink {
    /// deezer | spotify | apple | youtube | soundcloud
    pub source: &'static str,
    /// track | album | artist | playlist | likes (SoundCloud)
    pub kind: String,
    /// Identifiant ; pour Apple, celui du titre ou de l'album ; pour SoundCloud, l'adresse canonique.
    pub reference: String,
}

fn re(pattern: &str) -> Regex {
    RegexBuilder::new(pattern).case_insensitive(true).build().expect("regex de lien")
}

static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://\S+").unwrap());
static DEEZER: LazyLock<Regex> = LazyLock::new(|| re(r"deezer\.com/(?:[a-z]{2}/)?(track|album|artist|playlist)/(\d+)"));
static SPOTIFY: LazyLock<Regex> = LazyLock::new(|| re(r"(?:open|play)\.spotify\.com/(?:intl-[a-z]{2}/)?(?:embed/)?(?:user/[^/\s]+/)?(track|album|artist|playlist)/([A-Za-z0-9]+)"));
static SPOTIFY_URI: LazyLock<Regex> = LazyLock::new(|| re(r"\bspotify:(?:user:[^:\s]+:)?(track|album|artist|playlist):([A-Za-z0-9]+)"));
static APPLE: LazyLock<Regex> = LazyLock::new(|| re(r"music\.apple\.com/([a-z]{2})/(album|artist|playlist)/[^/?]+/([A-Za-z0-9.]+)"));
static APPLE_TRACK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[?&]i=(\d+)").unwrap());
static YT_WATCH: LazyLock<Regex> = LazyLock::new(|| re(r"(?:music\.)?youtube\.com/watch\?[^ ]*\bv=([A-Za-z0-9_-]{6,})"));
static YT_SHORT: LazyLock<Regex> = LazyLock::new(|| re(r"youtu\.be/([A-Za-z0-9_-]{6,})"));
static YT_PLAYLIST: LazyLock<Regex> = LazyLock::new(|| re(r"(?:music\.)?youtube\.com/playlist\?[^ ]*\blist=([A-Za-z0-9_-]+)"));
static SOUNDCLOUD: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?:www\.|m\.)?soundcloud\.com/([A-Za-z0-9_-]+)(?:/(sets)/([A-Za-z0-9_-]+)|/(likes)\b|/([A-Za-z0-9_-]+))?"));

/// Pages du site, pas des comptes.
const SOUNDCLOUD_RESERVED: [&str; 18] = [
    "discover", "search", "you", "stream", "charts", "upload", "settings", "pages", "mobile", "jobs", "terms-of-use", "imprint", "people",
    "tags", "stations", "messages", "notifications", "signin",
];
/// Pages d'un compte qui ne sont pas des titres.
const SOUNDCLOUD_PAGES: [&str; 8] = ["tracks", "albums", "reposts", "followers", "following", "popular-tracks", "comments", "spotlight"];

/// Seuls ces sites sont suivis : sinon un lien piégé ferait contacter n'importe quelle adresse au serveur.
pub const SHORT_HOSTS: [&str; 3] = ["deezer.page.link", "link.deezer.com", "on.soundcloud.com"];

/// Adresse finale d'un lien court, après ses redirections.
pub async fn follow(url: &str) -> Option<String> {
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(10)).build().ok()?;
    Some(client.head(url).send().await.ok()?.url().to_string())
}

fn host_of(url: &str) -> String {
    url.split("//").nth(1).and_then(|r| r.split(['/', '?', '#', ':']).next()).unwrap_or("").to_lowercase()
}

/// `parse`, en suivant d'abord un lien court d'un site connu.
pub async fn expand(url: &str) -> Option<DetectedLink> {
    match parse(url) {
        Some(found) => Some(found),
        None if SHORT_HOSTS.contains(&host_of(url).as_str()) => parse(&follow(url).await?),
        None => None,
    }
}

/// Adresses de l'appli Spotify (`spotify:playlist:…`) écrites comme des liens du site.
pub fn spotify_uris_to_links(text: &str) -> std::borrow::Cow<'_, str> {
    SPOTIFY_URI.replace_all(text, |c: &regex::Captures| format!("https://open.spotify.com/{}/{}", c[1].to_lowercase(), &c[2]))
}

pub fn extract_first_url(text: &str) -> Option<&str> {
    URL.find(text).map(|m| m.as_str())
}

fn link(source: &'static str, kind: &str, reference: &str) -> Option<DetectedLink> {
    Some(DetectedLink { source, kind: kind.to_owned(), reference: reference.to_owned() })
}

pub fn parse(url: &str) -> Option<DetectedLink> {
    if let Some(m) = DEEZER.captures(url) {
        return link("deezer", &m[1].to_lowercase(), &m[2]);
    }
    if let Some(m) = SPOTIFY.captures(url) {
        return link("spotify", &m[1].to_lowercase(), &m[2]);
    }
    if let Some(m) = APPLE.captures(url) {
        // Un lien de morceau Apple Music est un lien d'album avec ?i=<id du titre>.
        return match APPLE_TRACK.captures(url) {
            Some(i) => link("apple", "track", &i[1]),
            None => link("apple", &m[2].to_lowercase(), &m[3]),
        };
    }
    if let Some(m) = YT_PLAYLIST.captures(url) {
        return link("youtube", "playlist", &m[1]);
    }
    if let Some(m) = YT_WATCH.captures(url) {
        return link("youtube", "track", &m[1]);
    }
    if let Some(m) = YT_SHORT.captures(url) {
        return link("youtube", "track", &m[1]);
    }
    parse_soundcloud(url)
}

fn parse_soundcloud(url: &str) -> Option<DetectedLink> {
    let m = SOUNDCLOUD.captures(url)?;
    let user = &m[1];
    if SOUNDCLOUD_RESERVED.contains(&user.to_lowercase().as_str()) {
        return None;
    }
    let group = |i: usize| m.get(i).map(|g| g.as_str());
    // Adresse d'API (« api.soundcloud.com/tracks/123 »).
    if user.to_lowercase() == "tracks" && group(5).is_some_and(|g| !g.is_empty() && g.bytes().all(|b| b.is_ascii_digit())) {
        return link("soundcloud", "track", &format!("https://api.soundcloud.com/tracks/{}", &m[5]));
    }
    if group(2).is_some() {
        return link("soundcloud", "playlist", &format!("https://soundcloud.com/{user}/sets/{}", &m[3]));
    }
    if group(4).is_some() {
        return link("soundcloud", "likes", &format!("https://soundcloud.com/{user}/likes"));
    }
    match group(5) {
        Some(track) if !SOUNDCLOUD_PAGES.contains(&track.to_lowercase().as_str()) => link("soundcloud", "track", &format!("https://soundcloud.com/{user}/{track}")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Résultats lus dans `link_detect._parse` de Python.
    #[test]
    fn detection_comme_python() {
        let cases = [
            ("https://www.deezer.com/fr/track/123", Some(("deezer", "track", "123"))),
            ("https://deezer.com/en/album/9", Some(("deezer", "album", "9"))),
            ("https://open.spotify.com/intl-fr/track/AbC123?si=x", Some(("spotify", "track", "AbC123"))),
            ("https://open.spotify.com/playlist/37i9dQ", Some(("spotify", "playlist", "37i9dQ"))),
            ("https://open.spotify.com/user/moi/playlist/37i9dQ?si=x", Some(("spotify", "playlist", "37i9dQ"))),
            ("https://open.spotify.com/embed/playlist/37i9dQ", Some(("spotify", "playlist", "37i9dQ"))),
            ("https://music.apple.com/fr/album/foo/123?i=456", Some(("apple", "track", "456"))),
            ("https://music.apple.com/us/artist/x/789", Some(("apple", "artist", "789"))),
            ("https://music.apple.com/fr/playlist/mix/pl.u-abc", Some(("apple", "playlist", "pl.u"))),
            ("https://www.youtube.com/watch?v=abcdefg&list=x", Some(("youtube", "track", "abcdefg"))),
            ("https://music.youtube.com/watch?v=abcdefg", Some(("youtube", "track", "abcdefg"))),
            ("https://youtu.be/abcdefg", Some(("youtube", "track", "abcdefg"))),
            ("https://www.youtube.com/playlist?list=PLxyz", Some(("youtube", "playlist", "PLxyz"))),
            ("https://soundcloud.com/user/track", Some(("soundcloud", "track", "https://soundcloud.com/user/track"))),
            ("https://soundcloud.com/user/sets/mix", Some(("soundcloud", "playlist", "https://soundcloud.com/user/sets/mix"))),
            ("https://soundcloud.com/user/likes", Some(("soundcloud", "likes", "https://soundcloud.com/user/likes"))),
            ("https://soundcloud.com/discover", None),
            ("https://soundcloud.com/user/tracks", None),
            ("https://api.soundcloud.com/tracks/123", Some(("soundcloud", "track", "https://api.soundcloud.com/tracks/123"))),
            ("https://example.com/x", None),
            ("https://www.DEEZER.com/Track/77", Some(("deezer", "track", "77"))),
        ];
        for (url, want) in cases {
            let got = parse(url).map(|l| (l.source, l.kind, l.reference));
            assert_eq!(got, want.map(|(s, k, r)| (s, k.to_owned(), r.to_owned())), "{url}");
        }
        assert_eq!(extract_first_url("regarde https://www.deezer.com/track/55 stp"), Some("https://www.deezer.com/track/55"));
        assert_eq!(extract_first_url("rien"), None);
    }
}
