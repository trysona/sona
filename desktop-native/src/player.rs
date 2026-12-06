//! Lecture : le lecteur multimédia de Windows (Media Foundation). Il streame, cherche et décode lui-même
//! (mp3, aac, flac…), et donne à Windows le panneau multimédia et les touches du clavier avec le nom de Sona.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use windows::core::{Interface, HSTRING};
use windows::Foundation::{TimeSpan, TypedEventHandler, Uri};
use windows::Media::Core::MediaSource;
use windows::Media::Playback::{MediaPlaybackItem, MediaPlaybackState, MediaPlayer, MediaPlayerFailedEventArgs};
use windows::Media::MediaPlaybackType;
use windows::Storage::Streams::RandomAccessStreamReference;

pub struct Player {
    player: MediaPlayer,
    /// Le titre chargé, pour corriger son nom quand il arrive après coup (CD).
    item: RefCell<Option<MediaPlaybackItem>>,
    /// Faux après `stop` : l'échec que Windows annonce encore pour le titre lâché (CD retiré) ne s'affiche pas.
    wanted: Arc<AtomicBool>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
}

fn seconds(span: TimeSpan) -> f64 {
    span.Duration as f64 / 10_000_000.0
}

impl Player {
    /// `on_ended` : le titre est fini. `on_failed` : il n'a pas pu être lu. `on_button` : suivant / précédent
    /// demandés par Windows (touches multimédia, panneau).
    pub fn new(
        on_ended: impl Fn() + Send + 'static,
        on_failed: impl Fn(String) + Send + 'static,
        on_button: impl Fn(&'static str) + Send + Sync + Clone + 'static,
    ) -> windows::core::Result<Player> {
        let player = MediaPlayer::new()?;
        player.SetAutoPlay(true)?;
        player.MediaEnded(&TypedEventHandler::new(move |_, _| {
            on_ended();
            Ok(())
        }))?;
        let wanted = Arc::new(AtomicBool::new(false));
        let asked = wanted.clone();
        player.MediaFailed(&TypedEventHandler::new(move |_, args: windows::core::Ref<MediaPlayerFailedEventArgs>| {
            if !asked.load(Ordering::SeqCst) {
                return Ok(());
            }
            let message = args.as_ref().and_then(|a| a.ErrorMessage().ok()).map(|m| m.to_string()).unwrap_or_default();
            on_failed(message);
            Ok(())
        }))?;
        let commands = player.CommandManager()?;
        let next = on_button.clone();
        commands.NextReceived(&TypedEventHandler::new(move |_, args: windows::core::Ref<windows::Media::Playback::MediaPlaybackCommandManagerNextReceivedEventArgs>| {
            if let Some(args) = args.as_ref() {
                args.SetHandled(true)?;
            }
            next("next");
            Ok(())
        }))?;
        commands.PreviousReceived(&TypedEventHandler::new(move |_, args: windows::core::Ref<windows::Media::Playback::MediaPlaybackCommandManagerPreviousReceivedEventArgs>| {
            if let Some(args) = args.as_ref() {
                args.SetHandled(true)?;
            }
            on_button("previous");
            Ok(())
        }))?;
        Ok(Player { player, item: Default::default(), wanted })
    }

    pub fn play(&self, url: &str, title: &str, artist: &str, album: &str, cover_url: Option<&str>) -> windows::core::Result<()> {
        // Une piste de CD n'a pas d'adresse : Windows la lit dans un flux écrit par Sona.
        let source = match crate::cd::source(url) {
            Some(source) => source?,
            None => MediaSource::CreateFromUri(&Uri::CreateUri(&HSTRING::from(url))?)?,
        };
        let item = MediaPlaybackItem::Create(&source)?;
        *self.item.borrow_mut() = Some(item.clone());
        self.describe(title, artist, album, cover_url)?;
        self.wanted.store(true, Ordering::SeqCst);
        self.player.SetSource(&item.cast::<windows::Media::Playback::IMediaPlaybackSource>()?)?;
        self.player.Play()
    }

    /// Ce que le panneau multimédia de Windows affiche du titre chargé.
    pub fn describe(&self, title: &str, artist: &str, album: &str, cover_url: Option<&str>) -> windows::core::Result<()> {
        let item = self.item.borrow();
        let Some(item) = item.as_ref() else { return Ok(()) };
        let props = item.GetDisplayProperties()?;
        props.SetType(MediaPlaybackType::Music)?;
        let music = props.MusicProperties()?;
        music.SetTitle(&HSTRING::from(title))?;
        music.SetArtist(&HSTRING::from(artist))?;
        music.SetAlbumTitle(&HSTRING::from(album))?;
        if let Some(cover) = cover_url.filter(|c| c.starts_with("https://")) {
            props.SetThumbnail(&RandomAccessStreamReference::CreateFromUri(&Uri::CreateUri(&HSTRING::from(cover))?)?)?;
        }
        item.ApplyDisplayProperties(&props)
    }

    pub fn toggle(&self) {
        let session = self.player.PlaybackSession();
        let playing = session.and_then(|s| s.PlaybackState()).is_ok_and(|s| s == MediaPlaybackState::Playing || s == MediaPlaybackState::Opening || s == MediaPlaybackState::Buffering);
        let _ = if playing { self.player.Pause() } else { self.player.Play() };
    }

    /// Plus rien de chargé : « lecture » ne relance pas l'ancien titre.
    pub fn stop(&self) {
        self.wanted.store(false, Ordering::SeqCst);
        self.item.borrow_mut().take();
        let _ = self.player.Pause();
        let _ = self.player.SetSource(None::<&windows::Media::Playback::IMediaPlaybackSource>);
    }

    pub fn pause(&self) {
        let _ = self.player.Pause();
    }

    pub fn resume(&self) {
        let _ = self.player.Play();
    }

    pub fn seek(&self, position: f64) {
        if let Ok(session) = self.player.PlaybackSession() {
            let _ = session.SetPosition(TimeSpan { Duration: (position.max(0.0) * 10_000_000.0) as i64 });
        }
    }

    pub fn set_volume(&self, volume: f64) {
        let _ = self.player.SetVolume(volume.clamp(0.0, 1.0));
    }

    pub fn state(&self) -> State {
        let Ok(session) = self.player.PlaybackSession() else { return State::default() };
        let playing = session.PlaybackState().is_ok_and(|s| s == MediaPlaybackState::Playing || s == MediaPlaybackState::Buffering || s == MediaPlaybackState::Opening);
        State {
            playing,
            position: session.Position().map(seconds).unwrap_or(0.0),
            duration: session.NaturalDuration().map(seconds).unwrap_or(0.0),
        }
    }
}

/// Windows range le lecteur sous le nom de Sona (et son icône) plutôt que sous celui de l'exécutable.
pub fn set_app_id(id: &str) {
    unsafe {
        let _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(id));
    }
}
