//! « Lancer avec Windows » : la clé `Run` de l'utilisateur, démarrage discret.

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, ReleaseCapture, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, VK_LEFT, VK_RIGHT, VK_SPACE};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, PostMessageW, PostThreadMessageW, MSG, WM_HOTKEY, WM_NCLBUTTONDOWN, WM_QUIT};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList, TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn command(exe: &str) -> String {
    format!("\"{exe}\" --hidden")
}

pub fn launch_at_login(name: &str, on: bool) -> Result<(), String> {
    let key = windows_registry::CURRENT_USER.create(RUN).map_err(|e| e.message())?;
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        key.set_string(name, command(&exe.display().to_string())).map_err(|e| e.message())
    } else {
        // Déjà absente : rien à retirer.
        let _ = key.remove_value(name);
        Ok(())
    }
}

/// Raccourcis valables partout dans Windows : Ctrl+Alt+Espace, Ctrl+Alt+← et →. Rendus quand on lâche la valeur.
pub struct HotKeys {
    thread: u32,
}

impl HotKeys {
    pub fn start(pressed: impl Fn(&'static str) + Send + 'static) -> Result<HotKeys, String> {
        let (ready, started) = std::sync::mpsc::channel();
        // Windows envoie les raccourcis au fil qui les a demandés : il leur faut le leur.
        std::thread::spawn(move || {
            const KEYS: [(i32, u16, &str); 3] = [(1, VK_SPACE.0, "toggle"), (2, VK_LEFT.0, "previous"), (3, VK_RIGHT.0, "next")];
            let taken = KEYS.iter().all(|(id, key, _)| unsafe { RegisterHotKey(None, *id, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, u32::from(*key)) }.is_ok());
            let _ = ready.send(taken.then(|| unsafe { GetCurrentThreadId() }));
            let mut message = MSG::default();
            while taken && unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
                if message.message == WM_HOTKEY {
                    if let Some((_, _, action)) = KEYS.iter().find(|k| k.0 as usize == message.wParam.0) {
                        pressed(action);
                    }
                }
            }
            for (id, _, _) in KEYS {
                let _ = unsafe { UnregisterHotKey(None, id) };
            }
        });
        match started.recv() {
            Ok(Some(thread)) => Ok(HotKeys { thread }),
            _ => Err("Ces raccourcis sont déjà pris par une autre application.".into()),
        }
    }
}

impl Drop for HotKeys {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

/// Fenêtre sans cadre : Windows déplace ou redimensionne (`code` : 2 le titre, 10 à 17 les bords).
pub fn grab(hwnd: HWND, code: i32) {
    if code != 2 && !(10..=17).contains(&code) {
        return;
    }
    unsafe {
        let _ = ReleaseCapture();
        let _ = PostMessageW(Some(hwnd), WM_NCLBUTTONDOWN, WPARAM(code as usize), LPARAM(0));
    }
}

/// La fenêtre Windows derrière la fenêtre Slint (disponible une fois affichée).
pub fn hwnd(window: &slint::Window) -> Option<HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
        _ => None,
    }
}

/// Le titre se remplit sur l'icône de la barre des tâches (orange en pause).
pub fn taskbar_progress(hwnd: HWND, position: f64, duration: f64, playing: bool) {
    unsafe {
        let Ok(list) = CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_ALL) else { return };
        if duration <= 0.0 {
            let _ = list.SetProgressState(hwnd, TBPF_NOPROGRESS);
            return;
        }
        let _ = list.SetProgressState(hwnd, if playing { TBPF_NORMAL } else { TBPF_PAUSED });
        let _ = list.SetProgressValue(hwnd, (position.clamp(0.0, duration) * 1000.0) as u64, (duration * 1000.0) as u64);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn commande_avec_espaces() {
        let line = super::command(r"C:\Mes apps\Sona.exe");
        assert!(line.starts_with('"') && line.ends_with("Sona.exe\" --hidden"), "{line}");
    }
}
