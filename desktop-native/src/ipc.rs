//! Une seule appli à la fois : un second lancement (par exemple le lien `sona://auth/callback?…` que Windows
//! ouvre après la connexion dans le navigateur) transmet son argument à la première, puis s'en va.

use std::io::Write;

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::windows::named_pipe::ServerOptions;
use tokio::sync::mpsc::UnboundedSender;

fn pipe_name(identity: &str) -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    format!(r"\\.\pipe\{identity}-{user}")
}

/// Premier lancement : écoute les suivants (chaque message : une ligne). `None` : une autre instance tourne déjà.
pub fn listen(identity: &str, messages: UnboundedSender<String>) -> Option<()> {
    let name = pipe_name(identity);
    let mut server = ServerOptions::new().first_pipe_instance(true).create(&name).ok()?;
    tokio::spawn(async move {
        loop {
            if server.connect().await.is_err() {
                break;
            }
            let connected = std::mem::replace(&mut server, match ServerOptions::new().create(&name) {
                Ok(next) => next,
                Err(_) => break,
            });
            let messages = messages.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(connected).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let _ = messages.send(line);
                }
            });
        }
    });
    Some(())
}

/// Second lancement : donne l'argument (ou « show ») à la première instance.
pub fn send(identity: &str, message: &str) -> std::io::Result<()> {
    let mut pipe = std::fs::OpenOptions::new().write(true).open(pipe_name(identity))?;
    writeln!(pipe, "{}", message.replace(['\r', '\n'], " "))
}
