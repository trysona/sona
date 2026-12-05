//! « Lancer avec Windows » : la clé `Run` de l'utilisateur, démarrage discret.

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

#[cfg(test)]
mod tests {
    #[test]
    fn commande_avec_espaces() {
        let line = super::command(r"C:\Mes apps\Sona.exe");
        assert!(line.starts_with('"') && line.ends_with("Sona.exe\" --hidden"), "{line}");
    }
}
