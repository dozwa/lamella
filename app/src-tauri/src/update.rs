//! Ob es eine neuere Version der App gibt, und das Update aus der App heraus.
//!
//! Die Prüfung ist ein einzelner Abruf einer festen Adresse. Nichts geht mit: keine Version, keine Kennung der
//! Installation, nichts über das System oder die Reviews. Die Adresse ist eine Datei im Repository des Projekts
//! auf GitHub (Branch `updates`, geschrieben von `.github/workflows/updates.yml`, wenn eine Version
//! veröffentlicht wird); ein eigener Server ist nicht beteiligt. Die Antwort ist das `latest.json` der Version
//! in der Form, die Tauris Updater liest: Version, was sich geändert hat, und wo ihre Dateien auf GitHub liegen,
//! mit Signatur.
//!
//! Ob der Antwort geglaubt wird, entscheidet nicht die Prüfung: Installiert wird nur eine Datei, die die
//! Signatur des Schlüssels trägt, dessen öffentliche Hälfte in die App gebaut ist (das prüft der Updater), und
//! nur aus den Releases des Projekts auf GitHub ([`files_are_ours`]). Eine falsche Antwort kann also höchstens
//! nichts anbieten.
//!
//! Die Dev-App (Version mit `-dev`) fragt nicht und aktualisiert sich nie. Nur eine veröffentlichte Version,
//! die mit dem Schlüssel für Updates gebaut wurde, trägt den Updater; ohne ihn zeigt die App die neuere
//! Version und verweist auf die Releases-Seite.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use ort_core::settings::Settings;
use ort_core::tr;
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Runtime, State};

use crate::AppState;

/// Wo die App fragt.
pub const SERVER: &str = "https://raw.githubusercontent.com/dozwa/lamella/updates/latest.json";
/// Wo die Dateien einer Version liegen. Eine Datei von anderswo wird nicht geladen, was auch immer die Antwort sagt.
const FILES: &str = "https://github.com/dozwa/lamella/releases/download/";
/// Adresse eines Probelaufs auf diesem Rechner (Tests, `scripts/update-rehearsal.sh`).
const TRIAL: &str = "ORT_UPDATE_SERVER";
/// Kennung des Menüeintrags „Nach Updates suchen …“.
pub const MENU: &str = "update";

/// Eine längere Antwort wird nicht gelesen: Der Text einer Version ist eine Seite oder zwei.
const LONGEST_ANSWER: u64 = 400_000;
const LONGEST_NOTES: usize = 40_000;
const STATE_FILE: &str = "update.json";

type Res<T> = Result<T, String>;

/// Die Adresse, an der gefragt wird, wenn die App überhaupt fragt. `trial` ist eine Adresse für Tests und
/// Proben; dort gilt nur dieser Rechner. Eine Dev-Version ist keine veröffentlichte und erfährt von keiner.
pub fn server(trial: Option<&str>, version: &str) -> Option<String> {
    match trial.map(str::trim) {
        Some(address) if address.starts_with("http://127.0.0.1:") || address.starts_with("http://localhost:") => {
            Some(address.to_string())
        }
        Some(_) => None,
        None if !version.ends_with("-dev") => Some(SERVER.to_string()),
        None => None,
    }
}

fn trial() -> Option<String> {
    std::env::var(TRIAL).ok()
}

/// Eine Version, die neuer ist als die App, die gefragt hat.
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    /// Was sich geändert hat, wie das Changelog es sagt (Markdown).
    pub notes: String,
    /// Tag der Veröffentlichung, `JJJJ-MM-TT`; leer, wenn die Antwort ihn nicht nennt.
    pub date: String,
    /// Die Version schreibt etwas, das diese nicht mehr liest ([`ort_core::exchange::compatibility`]).
    pub changes_format: bool,
    /// Die Antwort, wie sie kam: Der Updater installiert daraus.
    pub answer: Value,
}

fn version_of(text: &str) -> Option<semver::Version> {
    semver::Version::parse(text.trim().trim_start_matches('v')).ok()
}

/// Liest die Antwort. `None`, wenn die genannte Version nicht neuer ist als `current`.
pub fn read(answer: &str, current: &str) -> Res<Option<Release>> {
    let unreadable = || tr!("Die Antwort auf die Frage nach Updates ließ sich nicht lesen.");
    let json = serde_json::from_str::<Value>(answer.trim_start_matches('\u{feff}')).map_err(|_| unreadable())?;
    let version = json["version"].as_str().and_then(version_of).ok_or_else(unreadable)?;
    if version_of(current).is_none_or(|current| version <= current) {
        return Ok(None);
    }
    let notes = json["notes"].as_str().unwrap_or_default().trim().chars().take(LONGEST_NOTES).collect();
    let date: String = json["pub_date"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(10)
        .filter(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    Ok(Some(Release {
        version: version.to_string(),
        notes,
        date: if date.len() == 10 { date } else { String::new() },
        changes_format: ort_core::exchange::writes_what_we_cannot_read(&json["compatibility"]),
        answer: json,
    }))
}

/// Fragt und gibt die Antwort als Text zurück. Wartet höchstens einige Sekunden.
fn ask(server: &str) -> Res<String> {
    use std::io::Read;
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(6)).build();
    let reply =
        agent.get(server).set("User-Agent", "open-review-tool").set("accept", "application/json").call().map_err(
            |e| match e {
                ureq::Error::Status(code, _) => tr!("GitHub antwortet auf die Frage nach Updates mit {}.", code),
                ureq::Error::Transport(_) => tr!("GitHub ist für die Frage nach Updates nicht erreichbar."),
            },
        )?;
    let mut text = String::new();
    reply
        .into_reader()
        .take(LONGEST_ANSWER + 1)
        .read_to_string(&mut text)
        .map_err(|_| tr!("Die Antwort auf die Frage nach Updates ließ sich nicht lesen."))?;
    if text.len() as u64 > LONGEST_ANSWER {
        return Err(tr!("Die Antwort auf die Frage nach Updates ist zu lang für eine Version."));
    }
    Ok(text)
}

/// Ob jede Datei, die die Antwort nennt, zu den Releases des Projekts auf GitHub gehört. Aus einer Antwort, die
/// einen anderen Ort nennt, lädt der Updater nichts. `trial` ist die Adresse eines Probelaufs (siehe [`server`]):
/// Nur dafür gelten auch Dateien von demselben Server auf diesem Rechner. Ihre Signatur wird geprüft wie jede.
pub fn files_are_ours(answer: &Value, trial: Option<&str>) -> bool {
    let local = trial.and_then(|address| server(Some(address), "")).and_then(|address| {
        let origin = address.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
        (origin.len() > "http://".len()).then(|| format!("{origin}/"))
    });
    let is_ours = |file: &Value| {
        file["url"].as_str().is_some_and(|url| {
            (url.starts_with(FILES) || local.as_deref().is_some_and(|local| url.starts_with(local)))
                && !url.contains("/../")
        })
    };
    answer["platforms"].as_object().is_some_and(|platforms| !platforms.is_empty() && platforms.values().all(is_ours))
}

/// Ob die Antwort eine Datei für diesen Rechner nennt (`darwin-aarch64`, `windows-x86_64`, `linux-x86_64`, auch
/// mit der Art des Installers dahinter). Ohne sie scheiterte „Installieren“ erst nach dem Klick.
pub fn names_this_platform(answer: &Value) -> bool {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    let target = format!("{os}-{}", std::env::consts::ARCH);
    answer["platforms"].as_object().is_some_and(|platforms| {
        platforms
            .keys()
            .any(|key| key == &target || key.strip_prefix(&target).is_some_and(|rest| rest.starts_with('-')))
    })
}

fn kept(data_dir: &Path) -> Value {
    std::fs::read_to_string(data_dir.join(STATE_FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Vermerkt eine Version unter `what` (`told` oder `skipped`) in `update.json` im Datenordner.
fn keep(data_dir: &Path, what: &str, version: &str) {
    let mut json = kept(data_dir);
    if !json.is_object() {
        json = json!({});
    }
    json[what] = json!(version);
    let _ = std::fs::write(data_dir.join(STATE_FILE), json.to_string());
}

/// Zählt, was gerade läuft und von einem Neustart abgebrochen würde (KI-Anfrage, Abgleich, Prüfung bei
/// Crossref). Solange etwas läuft, installiert die App kein Update.
#[derive(Clone, Default)]
pub struct Busy(Arc<AtomicUsize>);

pub struct Running(Arc<AtomicUsize>);

impl Busy {
    /// Etwas beginnt; es endet, wenn der Rückgabewert fällt.
    pub fn start(&self) -> Running {
        self.0.fetch_add(1, Ordering::SeqCst);
        Running(self.0.clone())
    }

    pub fn any(&self) -> bool {
        self.0.load(Ordering::SeqCst) > 0
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Was eine Prüfung gefunden hat.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Found {
    Newer {
        version: String,
        notes: String,
        date: String,
        /// Die App hat diese Version noch nicht von selbst gezeigt.
        is_news: bool,
        /// Diese Kopie kann die Version selbst laden und installieren.
        can_install: bool,
        /// Die Version schreibt Dateien, die ältere Versionen nicht mehr lesen.
        changes_format: bool,
    },
    Newest,
}

/// Ob diese Kopie ein Update selbst laden und installieren kann: Nur eine veröffentlichte Version ist mit dem
/// Updater und dem Schlüssel gebaut, mit dem ihre Dateien signiert sind. Unter Linux ersetzt der Updater nur ein
/// AppImage; ein Paket (.deb) aktualisiert die Paketverwaltung oder man selbst.
pub fn can_update_itself<R: Runtime>(app: &AppHandle<R>) -> bool {
    let is_replaceable = !cfg!(target_os = "linux") || std::env::var_os("APPIMAGE").is_some();
    app.config().plugins.0.contains_key("updater") && is_replaceable
}

fn own_version<R: Runtime>(app: &AppHandle<R>) -> String {
    // Die Entwicklungsbrücke läuft in einer nachgebauten Umgebung, die die Version der App nicht kennt. Sie
    // ist immer ein Entwicklungsstand und fragt deshalb nie nach Updates.
    if cfg!(feature = "bridge") {
        return format!("{}-dev", env!("CARGO_PKG_VERSION").trim_end_matches("-dev"));
    }
    app.package_info().version.to_string()
}

/// Ob diese Version überhaupt nach Updates fragt (die Dev-App nicht).
pub fn asks<R: Runtime>(app: &AppHandle<R>) -> bool {
    server(trial().as_deref(), &own_version(app)).is_some()
}

async fn look<R: Runtime>(app: &AppHandle<R>, state: &AppState) -> Res<Found> {
    let address =
        server(trial().as_deref(), &own_version(app)).ok_or_else(|| tr!("Diese Version sucht nicht nach Updates."))?;
    let current = own_version(app);
    let lang = ort_core::i18n::current();
    let found = tauri::async_runtime::spawn_blocking(move || {
        ort_core::i18n::with(lang, || ask(&address).and_then(|answer| read(&answer, &current)))
    })
    .await
    .map_err(|e| e.to_string())??;
    let found = match found {
        Some(release) => {
            let is_news = kept(&state.data_dir)["told"].as_str() != Some(release.version.as_str());
            if is_news {
                keep(&state.data_dir, "told", &release.version);
            }
            let found = Found::Newer {
                version: release.version.clone(),
                notes: release.notes.clone(),
                date: release.date.clone(),
                is_news,
                can_install: can_update_itself(app)
                    && files_are_ours(&release.answer, trial().as_deref())
                    && names_this_platform(&release.answer),
                changes_format: release.changes_format,
            };
            *state.newer.lock().map_err(|e| e.to_string())? = Some(release);
            found
        }
        None => Found::Newest,
    };
    Ok(found)
}

/// Ob die App nach Updates fragt und ob die Prüfung beim Start eingeschaltet ist, für die Einstellungen.
#[tauri::command]
pub async fn update_asks<R: Runtime>(app: AppHandle<R>) -> Res<bool> {
    Ok(asks(&app))
}

/// Die Prüfung beim Start: nur, wenn sie eingeschaltet ist, und still, wenn sie scheitert. Geladen oder
/// installiert wird dabei nichts. Eine übersprungene Version meldet sie nicht.
#[tauri::command]
pub async fn update_at_start<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>) -> Res<Option<Found>> {
    if !asks(&app) || !Settings::load(&state.data_dir).update_check {
        return Ok(None);
    }
    Ok(look(&app, &state).await.ok().filter(|found| match found {
        Found::Newer { version, .. } => kept(&state.data_dir)["skipped"].as_str() != Some(version.as_str()),
        Found::Newest => true,
    }))
}

/// Die Prüfung auf Wunsch: Sie sagt, was sie gefunden hat oder warum sie nicht fragen konnte.
#[tauri::command]
pub async fn update_check<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>) -> Res<Found> {
    look(&app, &state).await
}

/// Die Person überspringt diese Version: Die Prüfung beim Start sagt dazu nichts mehr, bis eine neuere kommt.
#[tauri::command]
pub async fn update_skip(state: State<'_, AppState>, version: String) -> Res<()> {
    keep(&state.data_dir, "skipped", &version);
    Ok(())
}

/// Wie weit das Laden eines Updates ist: geladene Bytes, von wie vielen, wenn der Server es sagt.
#[derive(Clone, Serialize)]
struct Progress {
    done: u64,
    total: Option<u64>,
    /// Alles ist da; das Update wird installiert.
    is_fetched: bool,
}

/// Lädt die neuere Version, die die letzte Prüfung gefunden hat, aus den Releases des Projekts auf GitHub,
/// installiert sie und startet die App neu. Nur die Person selbst löst das aus. Der Updater installiert eine
/// Datei nur, wenn sie die Signatur des Schlüssels der App trägt, für genau die angekündigte Version.
#[tauri::command]
pub async fn update_install<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>) -> Res<()> {
    use tauri_plugin_updater::UpdaterExt;
    if !can_update_itself(&app) {
        return Err(tr!(
            "Diese Kopie der App kann sich nicht selbst aktualisieren. Die neue Version liegt auf der Releases-Seite."
        ));
    }
    if state.busy.any() {
        return Err(tr!("Gerade läuft noch eine KI-Anfrage, ein Abgleich oder eine Prüfung. Warte, bis sie fertig ist, und installiere dann."));
    }
    let release = state.newer.lock().map_err(|e| e.to_string())?.clone();
    let release = release.ok_or_else(|| tr!("Noch ist keine neuere Version bekannt. Suche zuerst nach Updates."))?;
    if !files_are_ours(&release.answer, trial().as_deref()) {
        return Err(tr!("Die Antwort nennt Dateien, die nicht zu den Releases des Projekts auf GitHub gehören. Es wurde nichts geladen."));
    }
    let failed = |e: tauri_plugin_updater::Error| tr!("Das Update ließ sich nicht installieren: {}", e);
    // Der Updater nimmt die Antwort der Prüfung und fragt selbst nichts, lässt sich aber nur mit einer Adresse bauen.
    let address = server(trial().as_deref(), &own_version(&app))
        .and_then(|address| address.parse::<tauri::Url>().ok())
        .ok_or_else(|| tr!("Diese Version sucht nicht nach Updates."))?;
    let update = app
        .updater_builder()
        .endpoints(vec![address])
        .and_then(|builder| builder.build())
        .and_then(|updater| updater.restore_update(release.answer.clone()))
        .map_err(failed)?
        .ok_or_else(|| tr!("Die gefundene Version ist nicht neuer als diese."))?;
    // Wie weit das Laden ist, für den Dialog: höchstens zehnmal je Sekunde, und einmal, wenn alles da ist.
    let fetched = Arc::new(std::sync::Mutex::new(Progress { done: 0, total: None, is_fetched: false }));
    let (so_far, at_end) = (fetched.clone(), fetched);
    let (progress, finished) = (app.clone(), app.clone());
    let mut told = std::time::Instant::now() - Duration::from_secs(1);
    // In einer eigenen Aufgabe: Bricht sie zusammen, erfährt es der Dialog, statt ewig zu warten.
    let download = tauri::async_runtime::spawn(async move {
        update
            .download_and_install(
                move |chunk, total| {
                    let mut now = so_far.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    now.done += chunk as u64;
                    now.total = total;
                    if told.elapsed() >= Duration::from_millis(100) {
                        told = std::time::Instant::now();
                        let _ = progress.emit("update-progress", now.clone());
                    }
                },
                move || {
                    let mut now = at_end.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    now.is_fetched = true;
                    let _ = finished.emit("update-progress", now.clone());
                },
            )
            .await
    });
    download.await.map_err(|_| tr!("Das Update brach ab, bevor es installiert war."))?.map_err(failed)?;
    // Zwischen Laden und Neustart kann etwas begonnen haben; dann startet die Person selbst neu.
    if state.busy.any() {
        return Err(tr!("Das Update ist installiert. Es gilt nach dem nächsten Start der App."));
    }
    app.restart()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dev_version_never_asks_and_a_trial_stays_on_this_computer() {
        assert_eq!(server(None, "0.4.0").as_deref(), Some(SERVER));
        assert_eq!(server(None, "0.4.0-dev"), None);
        assert_eq!(
            server(Some("http://127.0.0.1:8765/latest.json"), "0.4.0-dev").as_deref(),
            Some("http://127.0.0.1:8765/latest.json")
        );
        assert_eq!(server(Some("https://example.org/latest.json"), "0.4.0"), None);
    }

    #[test]
    fn only_a_newer_version_is_news() {
        let answer = r#"{"version":"0.4.1","notes":" Neu \n","pub_date":"2026-12-20T10:00:00Z","compatibility":{"schema_step":99},"platforms":{}}"#;
        let release = read(answer, "0.4.0").unwrap().expect("0.4.1 ist neuer als 0.4.0");
        assert_eq!(
            (release.version.as_str(), release.notes.as_str(), release.date.as_str()),
            ("0.4.1", "Neu", "2026-12-20")
        );
        assert!(release.changes_format, "ein höherer Schritt des Schemas ändert das Format");
        assert!(!read(&answer.replace("99", "1"), "0.4.0").unwrap().unwrap().changes_format);
        assert!(
            !read(&answer.replace(r#""compatibility":{"schema_step":99},"#, ""), "0.4.0")
                .unwrap()
                .unwrap()
                .changes_format
        );
        assert_eq!(read(answer, "0.4.1").unwrap(), None);
        assert_eq!(read(answer, "0.5.0").unwrap(), None);
        assert!(read(answer, "0.4.1-dev").unwrap().is_some(), "die Dev-Version liegt vor ihrer Version");
        assert!(read("<html>", "0.4.0").is_err());
        assert!(read(r#"{"version":"neu"}"#, "0.4.0").is_err());
    }

    #[test]
    fn files_come_from_the_projects_releases_only() {
        let at = |url: &str| json!({ "platforms": { "darwin-aarch64": { "url": url, "signature": "s" } } });
        assert!(files_are_ours(
            &at("https://github.com/dozwa/lamella/releases/download/v0.4.1/Lamella_0.4.1_aarch64.app.tar.gz"),
            None
        ));
        assert!(!files_are_ours(&at("https://github.com/anders/lamella/releases/download/v0.4.1/x.tar.gz"), None));
        assert!(!files_are_ours(&at("https://github.com/dozwa/lamella/releases/download/../../x/y.tar.gz"), None));
        assert!(!files_are_ours(&at("http://127.0.0.1:8765/x.tar.gz"), None));
        assert!(files_are_ours(&at("http://127.0.0.1:8765/x.tar.gz"), Some("http://127.0.0.1:8765/latest.json")));
        assert!(!files_are_ours(&at("http://127.0.0.1:9999/x.tar.gz"), Some("http://127.0.0.1:8765/latest.json")));
        assert!(
            !files_are_ours(&json!({ "platforms": {} }), None),
            "eine Version ohne Dateien lässt sich nicht installieren"
        );
    }

    #[test]
    fn told_and_skipped_versions_are_kept() {
        let dir = std::env::temp_dir().join(format!("lamella-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        keep(&dir, "told", "0.4.1");
        keep(&dir, "skipped", "0.4.2");
        assert_eq!((kept(&dir)["told"].as_str(), kept(&dir)["skipped"].as_str()), (Some("0.4.1"), Some("0.4.2")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn busy_counts_what_runs() {
        let busy = Busy::default();
        let (first, second) = (busy.start(), busy.start());
        drop(first);
        assert!(busy.any());
        drop(second);
        assert!(!busy.any());
    }

    /// Das Skript des Release-Workflows schreibt `latest.json` aus den Signaturen der Dateien einer Version.
    /// Die Prüfung der App und der Updater müssen beide lesen, was es schreibt.
    #[test]
    fn what_the_release_writes_is_read_by_the_check_and_by_the_updater() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
        let folder = std::env::temp_dir().join(format!("lamella-latest-json-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("signatures")).unwrap();
        for name in [
            "Lamella_0.4.1_aarch64.app.tar.gz",
            "Lamella_0.4.1_x64.app.tar.gz",
            "Lamella_0.4.1_x64-setup.exe",
            "Lamella_0.4.1_x64.AppImage",
            "notizen.txt",
        ] {
            std::fs::write(folder.join("signatures").join(format!("{name}.sig")), format!("Signatur von {name}\n"))
                .unwrap();
        }
        std::fs::write(folder.join("notes.md"), "### Neu\n\n- Etwas „Neues“.\n").unwrap();
        std::fs::write(folder.join("compatibility.json"), ort_core::exchange::compatibility().to_string()).unwrap();
        let out = folder.join("latest.json");
        let ran = std::process::Command::new("python3")
            .arg(root.join("scripts/latest-json.py"))
            .args(["write", "--tag", "v0.4.1", "--signatures"])
            .arg(folder.join("signatures"))
            .arg("--notes")
            .arg(folder.join("notes.md"))
            .arg("--compatibility")
            .arg(folder.join("compatibility.json"))
            .arg("--out")
            .arg(&out)
            .output()
            .expect("python3 führt das Skript aus");
        assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
        let written = std::fs::read_to_string(&out).unwrap();

        let release = read(&written, "0.4.0").unwrap().expect("0.4.1 ist neuer als 0.4.0");
        assert_eq!((release.version.as_str(), release.notes.as_str()), ("0.4.1", "### Neu\n\n- Etwas „Neues“."));
        assert_eq!(release.date.len(), 10, "der Tag der Veröffentlichung");
        assert_eq!(release.answer["compatibility"], ort_core::exchange::compatibility());
        assert!(!release.changes_format, "dieselben Zahlen wie diese Version");
        assert!(files_are_ours(&release.answer, None), "jede Datei liegt dort, wo das Release sie auf GitHub hat");
        let platforms = release.answer["platforms"].as_object().unwrap();
        assert_eq!(
            platforms.keys().map(String::as_str).collect::<Vec<_>>(),
            ["darwin-aarch64", "darwin-x86_64", "linux-x86_64", "windows-x86_64"]
        );
        assert_eq!(platforms["linux-x86_64"]["signature"], "Signatur von Lamella_0.4.1_x64.AppImage");
        assert_eq!(platforms["darwin-x86_64"]["signature"], "Signatur von Lamella_0.4.1_x64.app.tar.gz");
        assert_eq!(platforms["windows-x86_64"]["signature"], "Signatur von Lamella_0.4.1_x64-setup.exe");
        // der Updater liest dieselbe Datei, auch mit dem zusätzlichen Feld `compatibility`
        let remote: tauri_plugin_updater::RemoteRelease =
            serde_json::from_str(&written).expect("der Updater liest latest.json");
        assert_eq!(remote.version.to_string(), "0.4.1");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
