//! L'icône près de l'horloge : la fenêtre fermée, la musique continue.

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

pub enum Action {
    Open,
    Toggle,
    Next,
    Previous,
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
    tooltip: String,
}

const ITEMS: [(&str, &str); 4] = [("open", "Ouvrir Sona"), ("toggle", "Lecture / pause"), ("next", "Suivant"), ("previous", "Précédent")];

fn picture() -> Option<Icon> {
    let image = image::load_from_memory(include_bytes!("../../web/icons/icon-192.png")).ok()?;
    let image = image.resize_exact(32, 32, image::imageops::FilterType::Lanczos3).to_rgba8();
    Icon::from_rgba(image.into_raw(), 32, 32).ok()
}

impl Tray {
    pub fn new() -> Option<Tray> {
        let menu = Menu::new();
        for (id, label) in ITEMS {
            menu.append(&MenuItem::with_id(id, label, true, None)).ok()?;
        }
        menu.append(&PredefinedMenuItem::separator()).ok()?;
        menu.append(&MenuItem::with_id("quit", "Quitter Sona", true, None)).ok()?;
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("Sona")
            .with_icon(picture()?)
            .build()
            .ok()?;
        Some(Tray { icon, tooltip: "Sona".into() })
    }

    pub fn set_tooltip(&mut self, text: &str) {
        let text: String = text.chars().take(120).collect();
        if text != self.tooltip {
            let _ = self.icon.set_tooltip(Some(&text));
            self.tooltip = text;
        }
    }

    /// Ce qui a été demandé depuis le dernier appel.
    pub fn actions(&self) -> Vec<Action> {
        let mut found = Vec::new();
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            found.push(match event.id().as_ref() {
                "open" => Action::Open,
                "toggle" => Action::Toggle,
                "next" => Action::Next,
                "previous" => Action::Previous,
                "quit" => Action::Quit,
                _ => continue,
            });
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                found.push(Action::Open);
            }
        }
        found
    }
}
