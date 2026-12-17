//! Standard-Thesauri herunterladen oder aus einer Datei einlesen, im Hintergrund.
//!
//! Die Adressen stehen im Kern (`ort_core::vocab::downloads`), es wird nur gelesen und nichts über die
//! Person gesendet. Die Datei landet zuerst als `<schlüssel>.download` im Ordner `thesauri/` des
//! Datenordners, wird vom Kern in einen Index gelesen und danach gelöscht. Den Stand fragt die Oberfläche
//! mit `thesaurus_progress` ab; `thesaurus_cancel` bricht ab, bevor der nächste Block gelesen wird.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use ort_core::tr;
use ort_core::vocab::{self, IndexInfo, LoadOptions};
use serde::Serialize;

/// Stand eines Auftrags.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Progress {
    /// `download`, `load`, `done`, `error` oder `cancelled`.
    pub phase: String,
    /// Beim Herunterladen Bytes, beim Einlesen Datensätze oder Tripel.
    pub done: u64,
    /// Bytes insgesamt, soweit der Server sie nennt; sonst 0.
    pub total: u64,
    pub error: String,
}

struct Job {
    progress: Progress,
    cancel: Arc<AtomicBool>,
}

static JOBS: LazyLock<Mutex<HashMap<String, Job>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join("thesauri")
}

fn set(key: &str, phase: &str, done: u64, total: u64) {
    if let Some(job) = JOBS.lock().unwrap().get_mut(key) {
        job.progress = Progress { phase: phase.into(), done, total, error: String::new() };
    }
}

fn finish(key: &str, result: Result<IndexInfo, String>) {
    if let Some(job) = JOBS.lock().unwrap().get_mut(key) {
        let cancelled = job.cancel.load(Ordering::Relaxed);
        job.progress = match result {
            Ok(_) => Progress { phase: "done".into(), ..Progress::default() },
            Err(_) if cancelled => Progress { phase: "cancelled".into(), ..Progress::default() },
            Err(error) => Progress { phase: "error".into(), error, ..Progress::default() },
        };
    }
}

/// Startet einen Auftrag, wenn für den Schlüssel keiner läuft.
fn start(
    key: &str,
    work: impl FnOnce(Arc<AtomicBool>) -> Result<IndexInfo, String> + Send + 'static,
) -> Result<(), String> {
    vocab::check_key(key).map_err(|e| e.to_string())?;
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut jobs = JOBS.lock().unwrap();
        if jobs.get(key).is_some_and(|j| matches!(j.progress.phase.as_str(), "download" | "load")) {
            return Err(tr!("Dieser Thesaurus wird gerade schon geladen."));
        }
        let progress = Progress { phase: "download".into(), ..Progress::default() };
        jobs.insert(key.to_string(), Job { progress, cancel: cancel.clone() });
    }
    let key = key.to_string();
    std::thread::spawn(move || {
        // Bricht das Lesen einer Datei ab (ein Fehler im Leser), endet der Auftrag als Fehler. Sonst bliebe er
        // „wird geladen“, und der Thesaurus ließe sich bis zum Neustart nicht noch einmal laden.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(cancel)))
            .unwrap_or_else(|_| Err(tr!("Die Datei ließ sich nicht lesen: Der Leser brach ab.")));
        finish(&key, result);
    });
    Ok(())
}

pub fn progress(key: &str) -> Option<Progress> {
    JOBS.lock().unwrap().get(key).map(|j| j.progress.clone())
}

pub fn all() -> HashMap<String, Progress> {
    JOBS.lock().unwrap().iter().map(|(k, j)| (k.clone(), j.progress.clone())).collect()
}

pub fn cancel(key: &str) {
    if let Some(job) = JOBS.lock().unwrap().get(key) {
        job.cancel.store(true, Ordering::Relaxed);
    }
}

fn read_into(file: &Path, dir: &Path, options: LoadOptions, cancel: &AtomicBool) -> Result<IndexInfo, String> {
    let key = options.key.clone();
    set(&key, "load", 0, 0);
    vocab::load(file, dir, &options, &mut |n| {
        set(&key, "load", n, 0);
        !cancel.load(Ordering::Relaxed)
    })
    .map_err(|e| e.to_string())
}

/// Lädt einen Thesaurus des Katalogs herunter und liest ihn ein.
pub fn download(data_dir: &Path, key: &str, languages: Vec<String>) -> Result<(), String> {
    let entry = vocab::catalog()
        .into_iter()
        .find(|e| e.key == key && e.download)
        .ok_or_else(|| tr!("Diesen Thesaurus lädt die App nicht selbst herunter; wähle eine Datei."))?;
    let dir = dir(data_dir);
    let key = key.to_string();
    start(&key.clone(), move |cancel| {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let file = dir.join(format!("{key}.download"));
        let mut error = tr!("Keine Adresse für diesen Thesaurus.");
        for (url, edition) in vocab::downloads(&key) {
            match fetch(&url, &file, &key, &cancel) {
                Ok(()) => {
                    let options = LoadOptions {
                        key: key.clone(),
                        vocabulary: key.clone(),
                        name: entry.name.to_string(),
                        edition,
                        origin: url,
                        languages,
                    };
                    let result = read_into(&file, &dir, options, &cancel);
                    let _ = std::fs::remove_file(&file);
                    return result;
                }
                // Die nächste Fassung gibt es noch nicht: die vorige versuchen.
                Err(Fetch::Missing) => continue,
                Err(Fetch::Failed(e)) => {
                    error = e;
                    break;
                }
            }
        }
        let _ = std::fs::remove_file(&file);
        Err(error)
    })
}

/// Liest eine gewählte Datei ein: für einen Eintrag des Katalogs (etwa GEMET) oder als eigener Thesaurus.
pub fn load_file(
    data_dir: &Path,
    key: Option<String>,
    name: &str,
    path: &str,
    languages: Vec<String>,
) -> Result<String, String> {
    let file = PathBuf::from(path);
    let fallback = file.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let (key, vocabulary, name) = match key.filter(|k| !k.is_empty()) {
        Some(key) => {
            let entry = vocab::catalog()
                .into_iter()
                .find(|e| e.key == key)
                .ok_or_else(|| tr!("Diesen Thesaurus kennt die App nicht."))?;
            (key, entry.key.to_string(), entry.name.to_string())
        }
        None => {
            let name = if name.trim().is_empty() { fallback } else { name.trim().to_string() };
            (vocab::file_key(&name), name.clone(), name)
        }
    };
    let dir = dir(data_dir);
    let options =
        LoadOptions { key: key.clone(), vocabulary, name, edition: String::new(), origin: String::new(), languages };
    start(&key, move |cancel| read_into(&file, &dir, options, &cancel))?;
    Ok(key)
}

enum Fetch {
    Missing,
    Failed(String),
}

fn fetch(url: &str, file: &Path, key: &str, cancel: &AtomicBool) -> Result<(), Fetch> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(30))
        .timeout_read(Duration::from_secs(120))
        .redirects(5)
        .build();
    let response = match agent.get(url).set("User-Agent", "open-review-tool").call() {
        Ok(r) => r,
        Err(ureq::Error::Status(404 | 410, _)) => return Err(Fetch::Missing),
        Err(ureq::Error::Status(code, _)) => {
            return Err(Fetch::Failed(tr!("Der Server meldet einen Fehler ({}).", code)))
        }
        Err(ureq::Error::Transport(e)) => return Err(Fetch::Failed(tr!("Der Server antwortet nicht: {}", e))),
    };
    // Eine Fassung, die es noch nicht gibt, leitet die NLM auf eine Fehlerseite um, die mit 200 kommt.
    // Die Thesauri sind nie HTML: eine solche Antwort zählt wie eine fehlende Datei.
    if response.content_type().eq_ignore_ascii_case("text/html") {
        return Err(Fetch::Missing);
    }
    let total: u64 = response.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let failed = |e: std::io::Error| Fetch::Failed(tr!("Herunterladen fehlgeschlagen: {}", e));
    let mut reader = response.into_reader();
    let mut out = File::create(file).map_err(failed)?;
    let mut buf = vec![0u8; 1 << 16];
    let mut done: u64 = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Fetch::Failed(tr!("Das Einlesen wurde abgebrochen.")));
        }
        let n = reader.read(&mut buf).map_err(failed)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(failed)?;
        done += n as u64;
        set(key, "download", done, total);
    }
    out.flush().map_err(failed)?;
    Ok(())
}
