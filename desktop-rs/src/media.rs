//! Panneau multimédia de Windows (verrouillage, touches du clavier, casque) : Sona le renseigne
//! lui-même. Sinon Windows y affiche le moteur web (« msedgewebview2.exe ») au lieu de Sona.

use serde_json::Value;
use windows::core::HSTRING;
use windows::Foundation::{TimeSpan, TypedEventHandler, Uri};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls, SystemMediaTransportControlsButton,
    SystemMediaTransportControlsButtonPressedEventArgs, SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;

pub struct Media {
    controls: SystemMediaTransportControls,
    /// Ce qui est déjà affiché : on ne redonne pas à Windows ce qui n'a pas changé.
    shown: std::sync::Mutex<String>,
}

fn span(seconds: f64) -> TimeSpan {
    TimeSpan { Duration: (seconds.max(0.0) * 10_000_000.0) as i64 }
}

impl Media {
    /// `on_button` reçoit l'action de la page : toggle, play, pause, next, previous.
    pub fn new(hwnd: HWND, on_button: impl Fn(&'static str) + Send + 'static) -> windows::core::Result<Media> {
        let interop = windows::core::factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        let controls: SystemMediaTransportControls = unsafe { interop.GetForWindow(hwnd)? };
        controls.SetIsEnabled(true)?;
        for set in [
            SystemMediaTransportControls::SetIsPlayEnabled,
            SystemMediaTransportControls::SetIsPauseEnabled,
            SystemMediaTransportControls::SetIsNextEnabled,
            SystemMediaTransportControls::SetIsPreviousEnabled,
        ] {
            set(&controls, true)?;
        }
        controls.ButtonPressed(&TypedEventHandler::new(
            move |_, args: windows::core::Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
                if let Some(args) = args.as_ref() {
                    match args.Button()? {
                        SystemMediaTransportControlsButton::Play => on_button("play"),
                        SystemMediaTransportControlsButton::Pause => on_button("pause"),
                        SystemMediaTransportControlsButton::Next => on_button("next"),
                        SystemMediaTransportControlsButton::Previous => on_button("previous"),
                        _ => {}
                    }
                }
                Ok(())
            },
        ))?;
        Ok(Media { controls, shown: Default::default() })
    }

    /// Nouvel état de lecture (celui envoyé par la page).
    pub fn update(&self, state: &Value) -> windows::core::Result<()> {
        let track = &state["track"];
        let status = match (track.is_object(), state["paused"].as_bool()) {
            (false, _) => MediaPlaybackStatus::Closed,
            (true, Some(false)) => MediaPlaybackStatus::Playing,
            _ => MediaPlaybackStatus::Paused,
        };
        let key = format!("{}|{}|{}|{}", track["title"], track["artist"], track["album"], track["cover_url"]);
        let mut shown = self.shown.lock().unwrap_or_else(|e| e.into_inner());
        if *shown != key {
            *shown = key;
            let updater = self.controls.DisplayUpdater()?;
            if track.is_object() {
                updater.SetType(MediaPlaybackType::Music)?;
                let music = updater.MusicProperties()?;
                music.SetTitle(&HSTRING::from(track["title"].as_str().unwrap_or_default()))?;
                music.SetArtist(&HSTRING::from(track["artist"].as_str().unwrap_or_default()))?;
                music.SetAlbumTitle(&HSTRING::from(track["album"].as_str().unwrap_or_default()))?;
                if let Some(url) = track["cover_url"].as_str().filter(|u| u.starts_with("https://")) {
                    if let Ok(uri) = Uri::CreateUri(&HSTRING::from(url)) {
                        updater.SetThumbnail(&RandomAccessStreamReference::CreateFromUri(&uri)?)?;
                    }
                }
                updater.Update()?;
            } else {
                updater.ClearAll()?;
            }
        }
        self.controls.SetPlaybackStatus(status)?;
        let duration = state["duration"].as_f64().filter(|d| *d > 0.0).or(track["duration_seconds"].as_f64());
        if let (true, Some(duration)) = (track.is_object(), duration) {
            let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
            timeline.SetStartTime(span(0.0))?;
            timeline.SetEndTime(span(duration))?;
            timeline.SetMinSeekTime(span(0.0))?;
            timeline.SetMaxSeekTime(span(duration))?;
            timeline.SetPosition(span(state["position"].as_f64().unwrap_or(0.0).min(duration)))?;
            self.controls.UpdateTimelineProperties(&timeline)?;
        }
        Ok(())
    }
}
