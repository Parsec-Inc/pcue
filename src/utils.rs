use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

use anyhow::{Context, Result};

use crate::constants::{CONFIG_FILE, HISTORY_FILE, NO_AUTOSTART_FILE, LOG_FILE};
use crate::platform;

/// Roda `work` numa thread; o resultado, se houver, chega pelo canal.
pub fn in_background<T: Send + 'static>(work: impl FnOnce() -> Option<T> + Send + 'static) -> std::sync::mpsc::Receiver<T> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if let Some(value) = work() {
            let _ = sender.send(value);
        }
    });
    receiver
}

/// Itens produzidos numa thread; ela para quando isto é descartado.
pub struct Feed<T> {
    pub items: mpsc::Receiver<T>,
    done: Arc<AtomicBool>,
}

impl<T> Drop for Feed<T> {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Relaxed);
    }
}

/// Roda `work` numa thread com o canal da feed e o aviso de parada.
pub fn feed<T: Send + 'static>(work: impl FnOnce(mpsc::Sender<T>, Arc<AtomicBool>) + Send + 'static) -> Feed<T> {
    let (sender, items) = mpsc::channel();
    let done = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&done);
    std::thread::spawn(move || work(sender, flag));
    Feed { items, done }
}

/// Aspas simples POSIX para um argumento (sem aspas se não precisar).
pub fn shell_quote(arg: &str) -> String {
    let safe = !arg.is_empty() && arg.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:,+@%".contains(c));
    if safe { arg.to_string() } else { format!("'{}'", arg.replace('\'', r"'\''")) }
}

pub use crate::platform::{notify, runtime_dir};

/// Diretório home do usuário.
pub fn home_dir() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .context("variável HOME não definida")
}

/// Grava via arquivo temporário + rename, sem leitor ver arquivo pela metade.
pub fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

/// Lê um JSON; ausente ou inválido vira `None`.
pub fn read_json<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Troca o `~` inicial pelo home.
pub fn expand_home(path: &str) -> Result<PathBuf> {
    match path.strip_prefix("~/") {
        Some(rest) => Ok(home_dir()?.join(rest)),
        None if path == "~" => home_dir(),
        None => Ok(PathBuf::from(path)),
    }
}

/// Arquivo de configuração da tool.
pub fn config_path() -> Result<PathBuf> {
    Ok(platform::config_dir()?.join(CONFIG_FILE))
}

/// Arquivo de log das execuções no login.
pub fn log_path() -> Result<PathBuf> {
    Ok(platform::state_dir()?.join(LOG_FILE))
}

/// Marca de que o usuário tirou o pcue do autostart.
pub fn no_autostart_path() -> Result<PathBuf> {
    Ok(platform::state_dir()?.join(NO_AUTOSTART_FILE))
}

/// Liga ou desliga o registro automático do autostart.
pub fn set_autostart_opt_out(opted_out: bool) -> Result<()> {
    let path = no_autostart_path()?;
    if opted_out {
        std::fs::create_dir_all(platform::state_dir()?)?;
        std::fs::write(&path, "")?;
    } else if path.exists() {
        std::fs::remove_file(&path)?;
    }
    Ok(())
}

/// Histórico de execuções das rotinas.
pub fn history_path() -> Result<PathBuf> {
    Ok(platform::state_dir()?.join(HISTORY_FILE))
}

/// Data e hora local no formato do log e do histórico.
pub fn timestamp() -> String {
    jiff::Zoned::now().strftime("%Y-%m-%d %H:%M:%S").to_string()
}

/// Escreve no stderr e anexa ao arquivo de log.
pub fn log(msg: &str) {
    let stamp = timestamp();
    eprintln!("{msg}");
    let Ok(path) = log_path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(format!("[{stamp}] {msg}\n").as_bytes());
    }
}
