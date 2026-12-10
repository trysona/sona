//! Reprise de l'app Electron : la session, les épingles et les préférences vivaient dans le localStorage
//! de sa page (`app://sona`), que WebView2 ne lit pas. Les téléchargements hors ligne (cache du navigateur)
//! ne suivent pas : leur liste est laissée de côté.

use std::path::Path;

use rusty_leveldb::{LdbIterator, Options, DB};
use serde_json::{Map, Value};

const PREFIX: &[u8] = b"_app://sona\0";
const LEFT_BEHIND: [&str; 1] = ["sona.offline"];

/// Une chaîne telle que Chromium l'écrit : un octet de format (0 : UTF-16, 1 : Latin-1) puis le texte.
fn text(bytes: &[u8]) -> Option<String> {
    let (format, data) = bytes.split_first()?;
    match format {
        0 => String::from_utf16(&data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).ok(),
        1 => Some(data.iter().map(|&b| b as char).collect()),
        _ => None,
    }
}

/// Le localStorage de l'ancienne appli, lu sur une copie (leveldb écrit en s'ouvrant), aussitôt effacée.
pub fn read(leveldb: &Path) -> Map<String, Value> {
    let copy = std::env::temp_dir().join(format!("sona-reprise-{}", std::process::id()));
    let values = read_copy(leveldb, &copy).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&copy);
    values
}

fn read_copy(leveldb: &Path, copy: &Path) -> Option<Map<String, Value>> {
    std::fs::create_dir_all(copy).ok()?;
    for entry in std::fs::read_dir(leveldb).ok()?.flatten() {
        if entry.file_name() != "LOCK" {
            std::fs::copy(entry.path(), copy.join(entry.file_name())).ok()?;
        }
    }
    let mut db = DB::open(copy, Options { create_if_missing: false, ..Options::default() }).ok()?;
    let mut entries = db.new_iter().ok()?;
    let mut values = Map::new();
    while let Some((key, value)) = entries.next() {
        let Some(name) = key.strip_prefix(PREFIX).and_then(text) else { continue };
        if let Some(value) = text(&value).filter(|_| !LEFT_BEHIND.contains(&name.as_str())) {
            values.insert(name, value.into());
        }
    }
    Some(values)
}

/// Script joué avant la page : remplit ce qui manque, une seule fois.
pub fn script(values: &Map<String, Value>) -> String {
    format!(
        r#"(() => {{
  if (location.host !== "tauri.localhost" || localStorage.getItem("sona.imported")) return;
  for (const [k, v] of Object.entries({})) if (localStorage.getItem(k) === null) localStorage.setItem(k, v);
  localStorage.setItem("sona.imported", "1");
}})();"#,
        Value::Object(values.clone())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reprend_le_stockage_de_l_ancienne_appli() {
        let dir = std::env::temp_dir().join(format!("sona-legacy-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        {
            let mut db = DB::open(&dir, Options::default()).unwrap();
            let latin = |s: &str| [&[1u8], s.as_bytes()].concat();
            let utf16 = |s: &str| std::iter::once(0).chain(s.encode_utf16().flat_map(u16::to_le_bytes)).collect::<Vec<u8>>();
            let key = |origin: &str, name: &str| [origin.as_bytes(), &latin(name)].concat();
            db.put(&key("_app://sona\0", "sb-x-auth-token"), &latin("jeton")).unwrap();
            db.put(&key("_app://sona\0", "sona.pins"), &utf16("Épinglé ♥")).unwrap();
            db.put(&key("_app://sona\0", "sona.offline"), &latin("[1]")).unwrap();
            db.put(&key("_https://ailleurs\0", "autre"), &latin("non")).unwrap();
            db.flush().unwrap();
        }
        let values = read(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(values.len(), 2);
        assert_eq!(values["sb-x-auth-token"], "jeton");
        assert_eq!(values["sona.pins"], "Épinglé ♥");
        assert!(script(&values).contains(r#""sona.pins":"Épinglé ♥""#));
    }

    /// Sur un vrai profil, à la main : `SONA_OLD_STORAGE=<dossier leveldb> cargo test vrai_profil -- --ignored --nocapture`.
    /// N'affiche que les noms des clés, jamais leur contenu.
    #[test]
    #[ignore]
    fn vrai_profil() {
        let values = read(Path::new(&std::env::var("SONA_OLD_STORAGE").expect("SONA_OLD_STORAGE")));
        let mut names: Vec<&String> = values.keys().collect();
        names.sort();
        println!("{} clés : {names:?}", names.len());
        assert!(!values.is_empty());
    }
}
