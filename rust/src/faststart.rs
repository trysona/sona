//! Index d'un fichier MP4 (`moov`) placé avant le son : le lecteur démarre sur la première réponse du serveur, au lieu
//! d'aller lire la fin du fichier puis de revenir au début.

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
    time::{Duration, SystemTime},
};

/// Un index plus gros que ça n'est pas celui d'un morceau.
const MAX_INDEX: u64 = 32 * 1024 * 1024;
/// Un titre servi depuis moins longtemps est peut-être en cours d'écoute : on n'y touche pas.
const IDLE: Duration = Duration::from_secs(3 * 3600);
const CONTAINERS: [&[u8; 4]; 4] = [b"trak", b"mdia", b"minf", b"stbl"];

/// Type, position et taille des boîtes de premier niveau.
fn boxes(f: &mut File) -> io::Result<Vec<([u8; 4], u64, u64)>> {
    let len = f.metadata()?.len();
    let (mut at, mut out) = (0, Vec::new());
    while at + 8 <= len {
        let mut head = [0u8; 16];
        f.seek(SeekFrom::Start(at))?;
        f.read_exact(&mut head[..8])?;
        let size = match u32::from_be_bytes(head[..4].try_into().unwrap()) {
            0 => len - at,
            1 => {
                f.read_exact(&mut head[8..])?;
                u64::from_be_bytes(head[8..].try_into().unwrap())
            }
            n => n as u64,
        };
        if size < 8 || size > len - at {
            return Err(io::ErrorKind::InvalidData.into());
        }
        out.push((head[4..8].try_into().unwrap(), at, size));
        at += size;
    }
    Ok(out)
}

/// Décale les positions (`stco`, `co64`) contenues dans les boîtes de `data`. `None` : contenu inattendu.
fn shift(data: &mut [u8], by: u64) -> Option<()> {
    let mut at = 0;
    while at + 8 <= data.len() {
        let size = u32::from_be_bytes(data[at..at + 4].try_into().ok()?) as usize;
        if size < 8 || size > data.len() - at {
            return None;
        }
        let kind: [u8; 4] = data[at + 4..at + 8].try_into().ok()?;
        let body = &mut data[at + 8..at + size];
        match &kind {
            b"stco" | b"co64" => {
                let width = if &kind == b"stco" { 4 } else { 8 };
                let count = u32::from_be_bytes(body.get(4..8)?.try_into().ok()?) as usize;
                for entry in body.get_mut(8..8 + count.checked_mul(width)?)?.chunks_exact_mut(width) {
                    if width == 4 {
                        let moved = u32::try_from(u32::from_be_bytes((&*entry).try_into().ok()?) as u64 + by).ok()?;
                        entry.copy_from_slice(&moved.to_be_bytes());
                    } else {
                        let moved = u64::from_be_bytes((&*entry).try_into().ok()?).checked_add(by)?;
                        entry.copy_from_slice(&moved.to_be_bytes());
                    }
                }
            }
            k if CONTAINERS.contains(&k) => shift(body, by)?,
            _ => {}
        }
        at += size;
    }
    Some(())
}

/// Réécrit `path` si son index est après le son. `Ok(false)` : rien à faire (déjà bon, ou autre format). La date du fichier
/// (celle de la dernière écoute) est gardée.
pub fn optimize(path: &Path) -> io::Result<bool> {
    let mut f = File::open(path)?;
    let mut kind = [0u8; 8];
    if f.read_exact(&mut kind).is_err() || &kind[4..] != b"ftyp" {
        return Ok(false);
    }
    let list = boxes(&mut f)?;
    let find = |name: &[u8; 4]| list.iter().find(|b| &b.0 == name).copied();
    let (Some((_, moov, size)), Some((_, mdat, _)), Some((_, _, ftyp))) = (find(b"moov"), find(b"mdat"), find(b"ftyp")) else { return Ok(false) };
    // Fichier en fragments (`moof`) : ses positions ne sont pas dans l'index.
    if moov < mdat || size > MAX_INDEX || find(b"moof").is_some() {
        return Ok(false);
    }
    let mut index = vec![0; size as usize];
    f.seek(SeekFrom::Start(moov))?;
    f.read_exact(&mut index)?;
    if index[..4] == 1u32.to_be_bytes() || index[..4] == [0; 4] || shift(&mut index[8..], size).is_none() {
        return Ok(false);
    }

    let meta = f.metadata()?;
    let mut out = tempfile::Builder::new().prefix(".index-").tempfile_in(path.parent().unwrap_or(Path::new(".")))?;
    let mut copy = |from: u64, to: u64, out: &mut tempfile::NamedTempFile| -> io::Result<()> {
        f.seek(SeekFrom::Start(from))?;
        let copied = io::copy(&mut (&mut f).take(to - from), out)?;
        if copied == to - from { Ok(()) } else { Err(io::ErrorKind::UnexpectedEof.into()) }
    };
    copy(0, ftyp, &mut out)?;
    out.write_all(&index)?;
    copy(ftyp, moov, &mut out)?;
    copy(moov + size, meta.len(), &mut out)?;
    out.as_file().set_permissions(meta.permissions())?;
    if let Ok(at) = meta.modified() {
        out.as_file().set_modified(at)?;
    }
    out.persist(path).map_err(|e| e.error)?;
    Ok(true)
}

/// Les fichiers gardés avant cette version, un par un, sans se presser. Renvoie le nombre de fichiers réécrits.
pub fn optimize_all(directory: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(directory) else { return 0 };
    let mut done = 0;
    for path in entries.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "m4a")) {
        let idle = path.metadata().and_then(|m| m.modified()).is_ok_and(|at| SystemTime::now().duration_since(at).is_ok_and(|d| d > IDLE));
        if !idle {
            continue;
        }
        match optimize(&path) {
            Ok(true) => {
                done += 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            Ok(false) => {}
            Err(e) => tracing::debug!("Index de {} laissé tel quel : {e}", path.display()),
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
    }

    /// Fichier minimal : `ftyp`, le son, puis l'index qui pointe dessus.
    fn sample(audio_first: bool) -> Vec<u8> {
        let ftyp = boxed(b"ftyp", b"M4A \0\0\0\0");
        let mdat = boxed(b"mdat", b"0123456789");
        let index = |at: u32| {
            let stco = boxed(b"stco", &[[0, 0, 0, 0], 2u32.to_be_bytes(), at.to_be_bytes(), (at + 5).to_be_bytes()].concat());
            boxed(b"moov", &boxed(b"trak", &boxed(b"mdia", &boxed(b"minf", &boxed(b"stbl", &stco)))))
        };
        let audio = ftyp.len() as u32 + 8;
        if audio_first {
            [ftyp, mdat, index(audio)].concat()
        } else {
            let size = index(0).len() as u32;
            [ftyp, index(audio + size), mdat].concat()
        }
    }

    #[test]
    fn index_deplace_au_debut() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.m4a");
        std::fs::write(&path, sample(true)).unwrap();
        let old = SystemTime::now() - Duration::from_secs(9 * 3600);
        File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
        assert_eq!(optimize_all(dir.path()), 1);
        assert_eq!(std::fs::read(&path).unwrap(), sample(false));
        // La date de dernière écoute reste, et une seconde passe ne change rien.
        assert!(path.metadata().unwrap().modified().unwrap().duration_since(old).unwrap_or_default() < Duration::from_secs(2));
        assert!(!optimize(&path).unwrap());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn fichiers_laisses_tels_quels() {
        let dir = tempfile::tempdir().unwrap();
        let recent = dir.path().join("recent.m4a");
        std::fs::write(&recent, sample(true)).unwrap();
        assert_eq!(optimize_all(dir.path()), 0, "écouté à l'instant");
        for (name, bytes) in [("b.mp3", b"ID3 pas un mp4".to_vec()), ("vide.m4a", Vec::new()), ("coupe.m4a", sample(true)[..40].to_vec())] {
            let path = dir.path().join(name);
            std::fs::write(&path, &bytes).unwrap();
            assert!(!optimize(&path).unwrap_or(false), "{name}");
            assert_eq!(std::fs::read(&path).unwrap(), bytes, "{name}");
        }
    }
}
