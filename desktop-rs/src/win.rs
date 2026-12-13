//! Ce qui parle directement à Windows : boutons de la barre des tâches, liste de
//! raccourcis, verrouillage et veille, mode jeu, micro utilisé, fond d'écran.
//! L'app Electron passait par des scripts PowerShell ; ici, les mêmes appels en direct.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Storage::EnhancedStorage::PKEY_Title;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL, CLSCTX_INPROC_SERVER};
use windows::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    DefSubclassProc, DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW, ITaskbarList3,
    SHQueryUserNotificationState, SetCurrentProcessExplicitAppUserModelID, SetWindowSubclass, ShellLink, TaskbarList,
    THBF_DISABLED, THBF_ENABLED, THB_FLAGS, THB_ICON, THB_TOOLTIP, THUMBBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIcon, DestroyIcon, SystemParametersInfoW, HICON, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER,
    WM_COMMAND, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE,
};

pub enum Event {
    /// Verrouillage ou mise en veille.
    Away,
    /// Déverrouillage.
    Back,
    /// Sortie de veille.
    Resumed,
    /// Bouton de l'aperçu de la barre des tâches (rang dans la liste).
    Thumb(usize),
}

static EVENTS: OnceLock<Box<dyn Fn(Event) + Send + Sync>> = OnceLock::new();

pub fn set_app_id(id: &str) {
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(id));
    }
}

unsafe extern "system" fn subclass(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    let event = match msg {
        // THBN_CLICKED (0x1800) dans le mot haut.
        WM_COMMAND if (wparam.0 >> 16) & 0xffff == 0x1800 => Some(Event::Thumb(wparam.0 & 0xffff)),
        WM_WTSSESSION_CHANGE if wparam.0 == 7 => Some(Event::Away),
        WM_WTSSESSION_CHANGE if wparam.0 == 8 => Some(Event::Back),
        WM_POWERBROADCAST if wparam.0 == 4 => Some(Event::Away),
        WM_POWERBROADCAST if wparam.0 == 0x12 => Some(Event::Resumed),
        _ => None,
    };
    if let (Some(event), Some(handler)) = (event, EVENTS.get()) {
        handler(event);
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// Écoute les messages de la fenêtre principale (à appeler depuis son fil).
pub fn watch_window(hwnd: HWND, handler: impl Fn(Event) + Send + Sync + 'static) {
    let _ = EVENTS.set(Box::new(handler));
    unsafe {
        let _ = SetWindowSubclass(hwnd, Some(subclass), 1, 0);
        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
    }
}

fn icon(rgba: &[u8], px: u32) -> Option<HICON> {
    let bgra: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    // Masque tout à zéro : la transparence vient du canal alpha.
    let mask = vec![0u8; (px.div_ceil(16) * 2 * px) as usize];
    unsafe { CreateIcon(None, px as i32, px as i32, 1, 32, mask.as_ptr(), bgra.as_ptr()).ok() }
}

pub struct ThumbButton {
    pub tooltip: &'static str,
    pub glyph: &'static str,
    pub enabled: bool,
}

static THUMBS_ADDED: AtomicBool = AtomicBool::new(false);

/// Pose ou met à jour les boutons de l'aperçu de la barre des tâches (fil de l'interface).
pub fn thumb_buttons(hwnd: HWND, buttons: &[ThumbButton], light: bool) {
    unsafe {
        let Ok(list) = CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_ALL) else { return };
        if list.HrInit().is_err() {
            return;
        }
        let icons: Vec<HICON> =
            buttons.iter().filter_map(|b| icon(&crate::glyphs::glyph(b.glyph, 32, light), 32)).collect();
        if icons.len() != buttons.len() {
            return;
        }
        let native: Vec<THUMBBUTTON> = buttons
            .iter()
            .zip(&icons)
            .enumerate()
            .map(|(i, (b, icon))| {
                let mut tip = [0u16; 260];
                for (slot, c) in tip.iter_mut().zip(b.tooltip.encode_utf16().take(259)) {
                    *slot = c;
                }
                THUMBBUTTON {
                    dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                    iId: i as u32,
                    hIcon: *icon,
                    szTip: tip,
                    dwFlags: if b.enabled { THBF_ENABLED } else { THBF_DISABLED },
                    ..Default::default()
                }
            })
            .collect();
        if THUMBS_ADDED.load(Ordering::SeqCst) {
            let _ = list.ThumbBarUpdateButtons(hwnd, &native);
        } else if list.ThumbBarAddButtons(hwnd, &native).is_ok() {
            THUMBS_ADDED.store(true, Ordering::SeqCst);
        }
        for icon in icons {
            let _ = DestroyIcon(icon);
        }
    }
}

/// Windows recrée le bouton de la barre des tâches d'une fenêtre qui revient.
pub fn thumb_buttons_lost() {
    THUMBS_ADDED.store(false, Ordering::SeqCst);
}

/// Clic droit sur Sona dans la barre des tâches : raccourcis (`--sona-action=…`).
pub fn jump_list(app_id: &str, exe: &Path, tasks: &[(&str, &str)]) -> windows::core::Result<()> {
    unsafe {
        let list: ICustomDestinationList = CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        list.SetAppID(&HSTRING::from(app_id))?;
        let mut slots = 0u32;
        let _removed: IObjectArray = list.BeginList(&mut slots)?;
        let collection: IObjectCollection = CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        let exe = HSTRING::from(exe.as_os_str());
        for (action, title) in tasks {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&exe)?;
            link.SetArguments(&HSTRING::from(format!("--sona-action={action}")))?;
            link.SetIconLocation(&exe, 0)?;
            link.SetDescription(&HSTRING::from(*title))?;
            let store: IPropertyStore = link.cast()?;
            store.SetValue(&PKEY_Title, &PROPVARIANT::from(*title))?;
            store.Commit()?;
            collection.AddObject(&link)?;
        }
        list.AddUserTasks(&collection.cast::<IObjectArray>()?)?;
        list.CommitList()
    }
}

/// Un jeu ou une app en plein écran : le même signal que Windows utilise pour
/// couper ses propres notifications (2 plein écran, 3 jeu Direct3D, 4 présentation, 7 app du Store).
pub fn fullscreen_busy() -> bool {
    unsafe { SHQueryUserNotificationState().is_ok_and(|s| matches!(s.0, 2 | 3 | 4 | 7)) }
}

/// Nom lisible d'une app d'après sa clé du registre « microphone ».
/// Sona lui-même (karaoké, commandes vocales) ne compte pas.
fn mic_app_name(key: &str) -> Option<String> {
    let name = if key.contains('#') {
        key.rsplit('#').next().unwrap_or_default()
    } else {
        key.split('_').next().and_then(|p| p.rsplit('.').next()).unwrap_or_default()
    };
    let name = match name.len().checked_sub(4).and_then(|at| name.split_at_checked(at)) {
        Some((stem, ext)) if ext.eq_ignore_ascii_case(".exe") => stem,
        _ => name,
    };
    let ours = ["sona", "powershell", "msedgewebview2"].iter().any(|s| name.eq_ignore_ascii_case(s));
    (!name.is_empty() && !ours).then(|| name.to_string())
}

fn mic_walk(key: &windows_registry::Key, name: &str, apps: &mut Vec<String>) {
    if key.get_u64("LastUsedTimeStart").is_ok() && key.get_u64("LastUsedTimeStop").is_ok_and(|v| v == 0) {
        if let Some(app) = mic_app_name(name) {
            if !apps.contains(&app) {
                apps.push(app);
            }
        }
    }
    let Ok(names) = key.keys() else { return };
    for child in names {
        if let Ok(sub) = key.open(&child) {
            mic_walk(&sub, &child, apps);
        }
    }
}

/// Notifications de branchement. Le rappel COM se contente de lever un drapeau :
/// le fil de surveillance regroupe les événements et vérifie ensuite les sorties actives.
pub mod outputs {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use windows::core::{implement, Result, PCWSTR};
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::Media::Audio::{
        EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl,
        MMDeviceEnumerator, DEVICE_STATE,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};

    #[implement(IMMNotificationClient)]
    struct Listener(Arc<AtomicBool>);

    impl IMMNotificationClient_Impl for Listener_Impl {
        fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
            self.0.store(true, Ordering::Relaxed);
            Ok(())
        }
        fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
            self.0.store(true, Ordering::Relaxed);
            Ok(())
        }
        fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
            self.0.store(true, Ordering::Relaxed);
            Ok(())
        }
        fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> { Ok(()) }
        fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> { Ok(()) }
    }

    struct Com;
    impl Drop for Com {
        fn drop(&mut self) { unsafe { CoUninitialize() } }
    }

    pub struct Watch {
        devices: IMMDeviceEnumerator,
        listener: IMMNotificationClient,
        dirty: Arc<AtomicBool>,
        _com: Com, // doit être libéré après les deux interfaces
    }

    impl Watch {
        pub fn new() -> Result<Self> {
            unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
                let com = Com;
                let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let dirty = Arc::new(AtomicBool::new(false));
                let listener = Listener(dirty.clone()).into();
                devices.RegisterEndpointNotificationCallback(&listener)?;
                Ok(Self { devices, listener, dirty, _com: com })
            }
        }

        pub fn changed(&self) -> bool {
            self.dirty.swap(false, Ordering::Relaxed)
        }
    }

    impl Drop for Watch {
        fn drop(&mut self) {
            unsafe { let _ = self.devices.UnregisterEndpointNotificationCallback(&self.listener); }
        }
    }

    #[test]
    fn les_notifications_audio_sont_regroupees() {
        let dirty = Arc::new(AtomicBool::new(false));
        let listener: IMMNotificationClient = Listener(dirty.clone()).into();
        unsafe {
            listener.OnDeviceAdded(windows::core::w!("test")).unwrap();
            listener.OnDeviceRemoved(windows::core::w!("test")).unwrap();
        }
        assert!(dirty.swap(false, Ordering::Relaxed));
        assert!(!dirty.load(Ordering::Relaxed));
    }
}

/// Les sorties audio actives (identifiants Windows). Sous WebView2 la page n'en voit qu'une, anonyme :
/// sans cette liste, un casque débranché passe inaperçu.
pub fn audio_outputs() -> Vec<String> {
    use windows::Win32::Media::Audio::{eRender, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE};
    use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_MULTITHREADED};
    let list = || -> windows::core::Result<Vec<String>> {
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let active = all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            let mut out = Vec::new();
            for i in 0..active.GetCount()? {
                let id = active.Item(i)?.GetId()?;
                out.push(id.to_string().unwrap_or_default());
                CoTaskMemFree(Some(id.0 as *const _));
            }
            Ok(out)
        }
    };
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let out = list().unwrap_or_default();
        if init.is_ok() {
            CoUninitialize();
        }
        out
    }
}

/// Apps qui se servent du micro en ce moment (l'icône près de l'horloge).
pub fn mic_apps() -> Vec<String> {
    let mut apps = Vec::new();
    let path = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
    if let Ok(root) = windows_registry::CURRENT_USER.open(path) {
        mic_walk(&root, "", &mut apps);
    }
    apps
}

pub fn current_wallpaper() -> String {
    windows_registry::CURRENT_USER.open(r"Control Panel\Desktop").and_then(|k| k.get_string("WallPaper")).unwrap_or_default()
}

pub fn set_wallpaper(file: &str) {
    let mut wide: Vec<u16> = file.encode_utf16().chain([0]).collect();
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(PCWSTR(wide.as_mut_ptr()).0 as *mut _),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::mic_app_name;

    #[test]
    fn noms_des_apps_au_micro() {
        assert_eq!(mic_app_name("C:#Users#moi#AppData#Local#Discord#app-1.0.9#Discord.exe").as_deref(), Some("Discord"));
        assert_eq!(mic_app_name("Microsoft.SkypeApp_kzf8qxf38zg5c").as_deref(), Some("SkypeApp"));
        assert_eq!(mic_app_name("C:#Programmes#Sona#Sona.exe"), None);
        assert_eq!(mic_app_name(""), None);
    }
}
