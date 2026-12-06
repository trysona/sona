//! Le CD dans l'application : arrivée et retrait du disque, page « CD », éjection, et ce qui reste permis pour
//! ses pistes (historique et « j'aime » seulement pour une piste retrouvée avec certitude dans le catalogue).

use std::sync::Arc;
use std::time::Duration;

use slint::{ComponentHandle, ModelRc, VecModel};

use crate::api::{self, Track};
use crate::cdinfo::{self, Cd};
use crate::{cd, history, images, lists, lock, mmss, notify, pixels_to_image, player, row, send, MainWindow, Row, Shared, Ui};

impl Shared {
    /// Le titre tel que le serveur le connaît : lui-même, ou pour une piste de CD celui retrouvé avec certitude.
    pub fn known(&self, track: &Track) -> Option<Track> {
        if track.source != cd::SOURCE {
            return Some(track.clone());
        }
        lock(&self.cd).matches.get(&track.key()).cloned().flatten()
    }

    pub fn is_liked(&self, track: &Track) -> bool {
        self.known(track).is_some_and(|t| lock(&self.liked).contains(&t.key()))
    }
}

fn changed(window: &slint::Weak<MainWindow>) {
    let _ = window.upgrade_in_event_loop(|ui| ui.invoke_cd_changed());
}

/// Regarde les lecteurs au lancement, puis seulement quand Windows annonce un changement.
pub fn start(window: slint::Weak<MainWindow>, shared: Arc<Shared>, handle: &tokio::runtime::Handle) {
    let wake = shared.cd_wake.clone();
    cd::watch(move || wake.notify_one());
    shared.cd_wake.notify_one();
    let runtime = handle.clone();
    handle.spawn(async move {
        loop {
            shared.cd_wake.notified().await;
            // Windows envoie parfois plusieurs messages pour un seul geste.
            tokio::time::sleep(Duration::from_millis(500)).await;
            let Ok(found) = tokio::task::spawn_blocking(cd::scan).await else { continue };
            let inserted = found.is_some();
            {
                let mut state = lock(&shared.cd);
                if state.disc == found {
                    continue;
                }
                *state = Cd::new(found);
            }
            changed(&window);
            if inserted {
                search(&window, &shared, &runtime);
            }
        }
    });
}

/// Demande les titres puis la pochette du disque inséré (aussi « Réessayer »).
pub fn search(window: &slint::Weak<MainWindow>, shared: &Arc<Shared>, handle: &tokio::runtime::Handle) {
    let disc = {
        let mut state = lock(&shared.cd);
        let Some(disc) = state.disc.clone().filter(|_| !state.searching) else { return };
        state.searching = true;
        state.status = "Recherche des titres sur MusicBrainz…".into();
        disc
    };
    changed(window);
    let (window, shared) = (window.clone(), shared.clone());
    handle.spawn(async move {
        let result = cdinfo::lookup(&shared.dir, &disc).await;
        let covers = {
            let mut state = lock(&shared.cd);
            if state.disc.as_ref() != Some(&disc) {
                return;
            }
            state.searching = false;
            state.status = match result {
                Ok(Some(album)) => {
                    let status = if album.exact { "" } else { "Ce pressage n'est pas répertorié : titres d'un disque identique en apparence." };
                    state.album = Some(album);
                    // Nouveaux titres : les pistes non retrouvées avec les anciens seront recherchées de nouveau.
                    state.matches.retain(|_, found| found.is_some());
                    status.into()
                }
                Ok(None) => "Disque inconnu de MusicBrainz.".into(),
                Err(e) => format!("Titres indisponibles : {e}"),
            };
            state.album.as_ref().map(|a| a.covers.clone()).unwrap_or_default()
        };
        changed(&window);
        for url in covers {
            if images::load(shared.dir.clone(), url.clone()).await.is_none() {
                continue;
            }
            {
                let mut state = lock(&shared.cd);
                if state.disc.as_ref() != Some(&disc) {
                    return;
                }
                state.cover = Some(url);
            }
            return changed(&window);
        }
    });
}

/// La page « CD » (fil de l'interface).
pub fn show(ui: &MainWindow, shared: &Arc<Shared>) {
    let (tracks, album, status, cover, retry) = {
        let state = lock(&shared.cd);
        let retry = !state.searching && state.album.as_ref().is_none_or(|a| !a.exact);
        (state.tracks(), state.album.clone(), state.status.clone(), state.cover.clone(), retry)
    };
    let total: i64 = tracks.iter().filter_map(|t| t.duration_seconds).sum();
    let count = format!("{} pistes · {}", tracks.len(), mmss(total as f64));
    ui.set_list_title(album.as_ref().map_or_else(|| "CD audio".into(), |a| a.title.clone()).into());
    ui.set_list_subtitle(album.map_or_else(|| count.clone(), |a| format!("{} · {count}", a.artist)).into());
    ui.set_list_status(status.into());
    ui.set_cd_retry(retry);
    ui.set_rows(ModelRc::new(VecModel::from(tracks.iter().map(row).collect::<Vec<Row>>())));
    ui.set_list_tint(slint::Color::from_argb_u8(0, 0, 0, 0));
    ui.set_list_cover(pixels_to_image(cdinfo::blank_cover()));
    *lock(&shared.view) = tracks;
    let Some(url) = cover else { return };
    // La pochette est déjà sur le disque : elle remplace le dessin aussitôt décodée.
    let (window, shared, ticket) = (ui.as_weak(), shared.clone(), shared.ticket.load(std::sync::atomic::Ordering::SeqCst));
    shared.runtime.clone().spawn(async move {
        let Some(pixels) = images::load(shared.dir.clone(), url).await else { return };
        let _ = window.upgrade_in_event_loop(move |ui| {
            if shared.ticket.load(std::sync::atomic::Ordering::SeqCst) == ticket {
                ui.set_list_tint(images::tint(&pixels));
                ui.set_list_cover(pixels_to_image(pixels));
            }
        });
    });
}

fn on_page(shared: &Shared) -> bool {
    matches!(*lock(&shared.listed), Some(lists::Request::Cd))
}

impl Ui {
    /// Retire de la file les pistes qui ne sont plus dans le lecteur (`present`). `true` : celle qui jouait en
    /// faisait partie, la lecture est arrêtée.
    fn drop_cd(&self, present: &[Track], player: &player::Player) -> bool {
        let stopped = lock(&self.shared.queue).keep(|t| t.source != cd::SOURCE || present.iter().any(|p| p.source_id == t.source_id));
        if !stopped {
            return false;
        }
        player.stop();
        self.shared.song.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if lock(&self.shared.listening).take().is_some() {
            send(&self.shared, &self.handle, reqwest::Method::DELETE, "/plays/now".into(), None);
        }
        self.load_lyrics(None);
        if let Some(ui) = self.window.upgrade() {
            ui.set_lyrics_status("".into());
            ui.set_now_title("".into());
            ui.set_now_artist("".into());
            ui.set_now_cover(Default::default());
            ui.set_now_art(Default::default());
            ui.set_big(false);
        }
        true
    }

    /// Le disque, ses titres ou sa pochette ont changé.
    pub fn cd_changed(&self, player: &player::Player) {
        let Some(ui) = self.window.upgrade() else { return };
        let tracks = lock(&self.shared.cd).tracks();
        ui.set_has_disc(!tracks.is_empty());
        if self.drop_cd(&tracks, player) {
            notify(&self.window, "CD retiré : lecture arrêtée.");
        }
        let current = {
            let mut queue = lock(&self.shared.queue);
            queue.refresh(&tracks);
            queue.current().filter(|t| t.source == cd::SOURCE).cloned()
        };
        self.show_queue();
        if let Some(track) = current {
            ui.set_now_title(track.title.as_str().into());
            ui.set_now_artist(track.artist.as_str().into());
            if let Err(e) = player.describe(&track.title, &track.artist, track.album.as_deref().unwrap_or_default(), track.cover_url.as_deref()) {
                eprintln!("panneau multimédia : {e}");
            }
            self.cd_art(&track);
            self.identify(&track);
        }
        if on_page(&self.shared) && ui.get_page() == "list" {
            if tracks.is_empty() {
                ui.set_tab("".into());
                ui.invoke_navigate("home".into());
            } else {
                show(&ui, &self.shared);
            }
        }
        self.shared.changed.notify_one();
    }

    /// Pochette du lecteur et de la vue « En lecture » pour une piste de CD.
    pub fn cd_art(&self, track: &Track) {
        let Some(ui) = self.window.upgrade() else { return };
        let Some(url) = track.cover_url.clone() else {
            ui.set_now_cover(pixels_to_image(cdinfo::blank_cover()));
            ui.set_now_art(pixels_to_image(cdinfo::blank_cover()));
            return;
        };
        let (window, shared, key) = (self.window.clone(), self.shared.clone(), track.key());
        self.handle.spawn(async move {
            let cover = images::load(shared.dir.clone(), url.clone()).await;
            let art = images::big(shared.dir.clone(), url.clone()).await;
            if let Some(bytes) = images::bytes(&shared.dir, &url).await {
                crate::immersive::set_cover(key.clone(), bytes);
            }
            if let Some((pixels, _)) = &art {
                crate::fond::announce(crate::fond::palette(pixels));
            }
            let _ = window.upgrade_in_event_loop(move |ui| {
                if lock(&shared.queue).current().map(Track::key) != Some(key) {
                    return;
                }
                ui.set_now_tint(cover.as_ref().map(images::tint).unwrap_or_else(|| slint::Color::from_argb_u8(0, 0, 0, 0)));
                ui.set_now_cover(cover.map(pixels_to_image).unwrap_or_default());
                ui.set_now_art(art.as_ref().map(|a| pixels_to_image(a.0.clone())).unwrap_or_default());
            });
        });
    }

    /// Cherche la piste dans le catalogue : c'est ce qui ouvre l'historique, « j'aime » et les paroles.
    pub fn identify(&self, track: &Track) {
        let key = track.key();
        {
            let mut state = lock(&self.shared.cd);
            if state.album.is_none() || state.matches.contains_key(&key) {
                return;
            }
            state.matches.insert(key.clone(), None);
        }
        let (window, shared, handle, track) = (self.window.clone(), self.shared.clone(), self.handle.clone(), track.clone());
        self.handle.spawn(async move {
            let query = api::encode(&format!("{} {}", track.artist, track.title));
            let answer = match shared.token().await {
                Some(token) => api::get::<serde_json::Value>(&format!("/search?q={query}&limit=20"), &token).await.ok(),
                None => None,
            };
            // Pas de réponse : on redemandera à la prochaine écoute.
            let Some(answer) = answer else {
                lock(&shared.cd).matches.remove(&key);
                return;
            };
            let Some(found) = cdinfo::certain(&track, lists::tracks_in(&answer["tracks"])) else { return };
            match lock(&shared.cd).matches.get_mut(&key) {
                Some(slot) => *slot = Some(found.clone()),
                // Le disque a changé entre-temps.
                None => return,
            }
            let _ = window.upgrade_in_event_loop(move |ui| {
                if lock(&shared.queue).current().map(Track::key) != Some(key) {
                    return;
                }
                let ui = Ui { window: ui.as_weak(), shared, handle };
                let started = {
                    let mut listening = lock(&ui.shared.listening);
                    listening.is_none().then(|| listening.insert(history::Listening::new(found.clone())).now_playing())
                };
                if let Some(body) = started {
                    send(&ui.shared, &ui.handle, reqwest::Method::POST, "/plays/now".into(), Some(body));
                }
                ui.load_lyrics(Some(found));
                ui.show_queue();
                ui.shared.changed.notify_one();
            });
        });
    }

    pub fn eject(&self, player: &player::Player) {
        let Some(drive) = lock(&self.shared.cd).disc.as_ref().map(|d| d.drive) else { return };
        // On lâche le disque avant de le sortir.
        if self.drop_cd(&[], player) {
            self.show_queue();
            self.shared.changed.notify_one();
        }
        let (window, wake) = (self.window.clone(), self.shared.cd_wake.clone());
        self.handle.spawn_blocking(move || {
            if let Err(e) = cd::eject(drive) {
                notify(&window, format!("Impossible d'éjecter : {}", e.message()));
            }
            wake.notify_one();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    fn until(player: &player::Player, seconds: u64, done: impl Fn(&player::State) -> bool) -> Option<player::State> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(seconds) {
            let state = player.state();
            if done(&state) {
                return Some(state);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    /// Avec un CD audio dans le lecteur, son coupé : `cargo test vrai_lecteur -- --ignored --nocapture`.
    /// `SONA_EJECT=1` : éjecte le disque pendant la lecture, à la fin.
    #[test]
    #[ignore = "demande un lecteur et un disque"]
    fn vrai_lecteur() {
        let disc = cd::scan().expect("aucun CD audio");
        let tracks: Vec<_> = disc.audio().cloned().collect();
        println!("lecteur {}: {} pistes audio sur {}, id {:?}", disc.drive, tracks.len(), disc.sections.len(), cdinfo::disc_id(&disc).map(|d| d.0));

        let dir = std::env::temp_dir().join(format!("sona-cd-essai-{}", std::process::id()));
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let mut state = Cd::new(Some(disc.clone()));
        match runtime.block_on(cdinfo::lookup(&dir, &disc)) {
            Ok(Some(album)) => {
                println!("{} — {} (exact : {})", album.title, album.artist, album.exact);
                for url in &album.covers {
                    let found = runtime.block_on(images::load(dir.clone(), url.clone())).is_some();
                    println!("pochette {url} : {found}");
                    if found {
                        break;
                    }
                }
                state.album = Some(album);
            }
            other => println!("titres : {other:?}"),
        }
        for t in state.tracks() {
            println!("  {} — {} ({} s)", t.title, t.artist, t.duration_seconds.unwrap_or(0));
        }

        let (ended, failed) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (e, f) = (ended.clone(), failed.clone());
        let player = player::Player::new(
            move || {
                e.fetch_add(1, Ordering::SeqCst);
            },
            move |message| {
                println!("échec annoncé par Windows : {message}");
                f.fetch_add(1, Ordering::SeqCst);
            },
            |_| {},
        )
        .unwrap();
        player.set_volume(0.0);
        let play = |i: usize| {
            let start = Instant::now();
            player.play(&cd::url(disc.drive, &tracks[i]), "Essai CD", "Sona", "CD", None).unwrap();
            let s = until(&player, 40, |s| s.playing && s.position > 1.0).expect("la lecture ne démarre pas");
            println!("piste {} : joue au bout de {:.1} s, durée {:.1} s (attendue {:.1})", i + 1, start.elapsed().as_secs_f64() - s.position, s.duration, tracks[i].sectors as f64 / 75.0);
            assert!((s.duration - tracks[i].sectors as f64 / 75.0).abs() < 1.0);
        };
        play(0);
        let length = tracks[0].sectors as f64 / 75.0;
        for target in [length * 0.7, 10.0, length * 0.4] {
            let start = Instant::now();
            player.seek(target);
            let s = until(&player, 30, |s| s.playing && s.position > target + 1.0 && s.position < target + 8.0).expect("le déplacement ne reprend pas");
            println!("déplacement à {target:.0} s : repris à {:.1} s après {:.1} s", s.position, start.elapsed().as_secs_f64());
        }
        // Fin de la piste : Windows l'annonce, la suivante part (ce que fait la file de Sona).
        player.seek(length - 4.0);
        let start = Instant::now();
        while ended.load(Ordering::SeqCst) == 0 && start.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(ended.load(Ordering::SeqCst), 1, "fin de piste non annoncée");
        println!("fin de la piste 1 annoncée après {:.1} s", start.elapsed().as_secs_f64());
        play(1);
        play(tracks.len() - 1);
        let last = tracks[tracks.len() - 1].sectors as f64 / 75.0;
        player.seek(last - 4.0);
        until(&player, 30, |_| ended.load(Ordering::SeqCst) == 2).expect("fin du disque non annoncée");
        println!("dernière piste lue jusqu'au bout");
        assert_eq!(failed.load(Ordering::SeqCst), 0);

        if std::env::var_os("SONA_EJECT").is_some() {
            let told = Arc::new(AtomicUsize::new(0));
            let t = told.clone();
            cd::watch(move || {
                t.fetch_add(1, Ordering::SeqCst);
            });
            std::thread::sleep(Duration::from_secs(1));
            play(2);
            cd::eject(disc.drive).expect("éjection refusée");
            let start = Instant::now();
            while told.load(Ordering::SeqCst) == 0 && start.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(100));
            }
            println!("retrait annoncé par Windows : {} message(s) après {:.1} s", told.load(Ordering::SeqCst), start.elapsed().as_secs_f64());
            std::thread::sleep(Duration::from_secs(3));
            println!("lecteur après retrait : {:?}, échecs : {}, disque vu : {}", player.state(), failed.load(Ordering::SeqCst), cd::scan().is_some());
            player.stop();
            assert!(told.load(Ordering::SeqCst) > 0, "aucun message de retrait");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
