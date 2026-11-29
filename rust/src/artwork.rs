//! Pochettes (`app/services/artwork.py`) : les CDN encodent la taille dans l'adresse, la même image
//! existe dans d'autres résolutions sans rien recalculer.

use std::sync::LazyLock;

use regex::Regex;

/// Pochettes affichées (écrans Morceau, Album, Artiste) : assez grandes pour rester nettes en plein écran.
pub const DISPLAY_SIZE: u32 = 1000;

static DEEZER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/\d+x\d+(-[0-9a-f]{6}-\d+-\d+-\d+\.(?:jpg|png))$").unwrap());
static APPLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/\d+x\d+bb\.").unwrap());
static YTMUSIC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"=w\d+-h\d+").unwrap());

/// Adresse de la même pochette en `size`×`size` quand le CDN le permet (Deezer, Apple, YouTube Music),
/// sinon l'adresse inchangée.
pub fn resize_url(url: &str, size: u32) -> String {
    let patterns: [(&Regex, String); 3] = [
        (&DEEZER, format!("/{size}x{size}$1")),
        (&APPLE, format!("/{size}x{size}bb.")),
        (&YTMUSIC, format!("=w{size}-h{size}")),
    ];
    for (re, replacement) in patterns {
        if re.is_match(url) {
            return re.replace(url, replacement.as_str()).into_owned();
        }
    }
    url.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tailles_comme_python() {
        // Valeurs lues dans `resize_artwork_url` de Python.
        assert_eq!(resize_url("https://cdn-images.dzcdn.net/images/cover/abc/250x250-000000-80-0-0.jpg", 1000), "https://cdn-images.dzcdn.net/images/cover/abc/1000x1000-000000-80-0-0.jpg");
        assert_eq!(resize_url("https://is1.mzstatic.com/x/100x100bb.jpg", 1000), "https://is1.mzstatic.com/x/1000x1000bb.jpg");
        assert_eq!(resize_url("https://lh3.googleusercontent.com/x=w120-h120-l90-rj", 1000), "https://lh3.googleusercontent.com/x=w1000-h1000-l90-rj");
        assert_eq!(resize_url("https://exemple.fr/pochette.png", 1000), "https://exemple.fr/pochette.png");
    }
}
