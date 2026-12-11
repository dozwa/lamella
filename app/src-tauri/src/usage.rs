//! Das Lebenszeichen beim Start, nur mit Einwilligung: Der Hersteller erfährt, dass eine Installation von
//! Lamella in Gebrauch ist, mit Version und Art des Systems, sonst nichts.
//!
//! Gesendet wird genau die Nachricht aus [`message`], an den Nutzungsdienst des Herstellers (das Repository
//! `cowriting-server`, eine Instanz je Produkt; er nimmt dieselbe Nachricht wie QuesKats Editor an). Die
//! Nummer der Installation ist eine Zufallszahl, erzeugt, wenn die Person einwilligt, und gelöscht, wenn sie
//! die Einwilligung zurücknimmt; sie ist aus nichts über die Person oder den Rechner abgeleitet. Einwilligung
//! und Nummer stehen in `usage.json` im Datenordner, nie in einem Review oder Paket.
//!
//! Unterwegs ist die Nachricht versiegelt ([`seal`]): verschlüsselt für einen öffentlichen Schlüssel des
//! Dienstes, so dass auch der Proxy vor dem Server (Cloudflare) sie nicht lesen kann. Das verbirgt nicht, dass
//! gesendet wurde, wann und von welcher Internetadresse.
//!
//! Die App fragt nicht und sendet nicht, solange keine Adresse ([`SERVER`]) und kein Schlüssel ([`KEY`])
//! eingetragen sind oder die Datenschutzerklärung noch Lücken (`[[…]]`) hat, und eine Dev-Version nie.

use std::path::Path;
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use crypto_box::aead::OsRng;
use crypto_box::PublicKey;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tauri::State;

use crate::AppState;

/// Wohin das Lebenszeichen geht. Leer: Die App fragt nicht und sendet nichts.
pub const SERVER: &str = "https://usage-lamella.dorianzwanzig.de/usage";

/// Ein öffentlicher Schlüssel des Dienstes und sein Name in einer versiegelten Nachricht.
pub struct Key {
    /// Die ersten 16 Hex-Ziffern des SHA-256 des öffentlichen Schlüssels.
    pub id: &'static str,
    /// Die 32 Bytes des Schlüssels in Base64, wie `usage-server keygen` sie ausgibt.
    pub public: &'static str,
}

/// Der Schlüssel, für den diese Version versiegelt. Ein neuer kommt mit einer neuen Version; der Dienst öffnet
/// weiter Nachrichten für den alten, solange ältere Versionen senden.
pub const KEY: Key = Key { id: "4d0389abb837cb21", public: "lFW10ffxc5D69T9EwuPQk8Ci0JiAKH2+AEtQ6Qx3Jx0=" };

/// Adresse eines Probelaufs auf diesem Rechner; dort gilt nur `127.0.0.1` oder `localhost`.
const TRIAL: &str = "ORT_USAGE_SERVER";
/// Öffentlicher Schlüssel für den Probelauf (Base64), nur zusammen mit [`TRIAL`].
const TRIAL_KEY: &str = "ORT_USAGE_KEY";

/// Die Größen, auf die eine Nachricht vor dem Versiegeln mit Leerzeichen aufgefüllt wird: Ihre Länge sagt so wenig.
const SIZES: [usize; 4] = [512, 1024, 2048, 4096];

const STATE_FILE: &str = "usage.json";
const STATEMENT_DE: &str = include_str!("../../../docs/DATENSCHUTZ.md");
const STATEMENT_EN: &str = include_str!("../../../docs/PRIVACY.md");

type Res<T> = Result<T, String>;

/// Eine Erklärung mit einer noch offenen Stelle (`[[…]]`) ist ein Entwurf: Niemand wird gebeten, ihr zuzustimmen.
pub fn is_complete(statement: &str) -> bool {
    !statement.contains("[[")
}

/// Wohin gesendet wird und mit welchem Schlüssel, wenn überhaupt. `trial` und `trial_key` sind Adresse und
/// Schlüssel eines Probelaufs auf diesem Rechner.
pub fn target(trial: Option<&str>, trial_key: Option<&str>, version: &str) -> Option<(String, PublicKey)> {
    match trial.map(str::trim) {
        Some(address) if address.starts_with("http://127.0.0.1:") || address.starts_with("http://localhost:") => {
            Some((address.to_string(), public_key(trial_key.unwrap_or(KEY.public))?))
        }
        Some(_) => None,
        None if !version.ends_with("-dev")
            && !SERVER.is_empty()
            && !KEY.id.is_empty()
            && is_complete(STATEMENT_DE)
            && is_complete(STATEMENT_EN) =>
        {
            Some((SERVER.to_string(), public_key(KEY.public)?))
        }
        None => None,
    }
}

fn target_here() -> Option<(String, PublicKey)> {
    let trial = std::env::var(TRIAL).ok();
    let trial_key = std::env::var(TRIAL_KEY).ok();
    target(trial.as_deref(), trial_key.as_deref(), env!("CARGO_PKG_VERSION"))
}

fn public_key(base64: &str) -> Option<PublicKey> {
    let bytes = BASE64.decode(base64.trim()).ok()?;
    PublicKey::from_slice(&bytes).ok()
}

/// Der Name eines öffentlichen Schlüssels in einer versiegelten Nachricht.
pub fn key_id(public: &PublicKey) -> String {
    Sha256::digest(public.as_bytes()).iter().take(8).map(|byte| format!("{byte:02x}")).collect()
}

/// Die Art des Systems, etwa „macos aarch64“ oder „windows x86_64“: keine Version, kein Name des Rechners.
pub fn system() -> String {
    format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
}

/// Das Lebenszeichen, genau so, wie es gesendet wird.
pub fn message(installation: &str, version: &str, system: &str) -> Value {
    json!({ "kind": "start", "installation": installation, "version": version, "system": system })
}

/// Versiegelt eine Nachricht für einen öffentlichen Schlüssel (Sealed Box wie in libsodium: X25519,
/// XSalsa20-Poly1305). Eine Nachricht, die länger ist als die größte feste Größe, wird nicht versiegelt.
pub fn seal(message: &Value, public: &PublicKey) -> Res<Value> {
    let mut filled = message.to_string().into_bytes();
    let size = SIZES.into_iter().find(|size| filled.len() <= *size).ok_or("Die Nachricht ist zu lang.")?;
    filled.resize(size, b' ');
    let sealed = public.seal(&mut OsRng, &filled).map_err(|_| "Die Nachricht ließ sich nicht versiegeln.")?;
    Ok(json!({ "v": 1, "key": key_id(public), "sealed": BASE64.encode(sealed) }))
}

fn read(data_dir: &Path) -> Value {
    std::fs::read_to_string(data_dir.join(STATE_FILE))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

/// Ob die Person schon gefragt wurde; dann fragt kein Dialog mehr.
pub fn was_asked(data_dir: &Path) -> bool {
    read(data_dir)["asked"] == json!(true)
}

/// Die Nummer der Installation, solange die Einwilligung besteht.
pub fn installation(data_dir: &Path) -> Option<String> {
    read(data_dir)["installation"].as_str().filter(|id| !id.is_empty()).map(String::from)
}

/// Was die Person entschieden hat, gilt ab jetzt. Ein Ja erzeugt die Nummer, wenn es keine gibt; ein Nein
/// löscht sie. Gibt zurück, ob die Einwilligung damit neu besteht.
pub fn decide(data_dir: &Path, agree: bool, new_id: &dyn Fn() -> String) -> Res<bool> {
    let before = installation(data_dir);
    let installation = if agree { Some(before.clone().unwrap_or_else(new_id)) } else { None };
    let mut state = json!({ "asked": true });
    if let Some(id) = &installation {
        state["installation"] = json!(id);
    }
    std::fs::write(data_dir.join(STATE_FILE), state.to_string())
        .map_err(|e| ort_core::tr!("Die Entscheidung ließ sich nicht speichern: {}", e))?;
    Ok(agree && before.is_none())
}

/// Eine neue Nummer der Installation: 32 zufällige Hex-Ziffern.
fn new_installation() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// Gibt die Nachricht versiegelt an den Dienst. Wartet höchstens einige Sekunden.
pub fn send(server: &str, key: &PublicKey, message: &Value) -> Res<()> {
    let sealed = seal(message, key)?;
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(4)).build();
    agent
        .post(server)
        .set("User-Agent", "open-review-tool")
        .set("Content-Type", "application/json")
        .send_string(&sealed.to_string())
        .map(|_| ())
        .map_err(|e| match e {
            ureq::Error::Status(code, _) => format!("Der Dienst antwortet mit {code}."),
            ureq::Error::Transport(_) => "Der Dienst ist nicht erreichbar.".to_string(),
        })
}

/// Sendet das Lebenszeichen im Hintergrund, wenn eingewilligt ist und es einen Dienst gibt. Ein Fehler bleibt
/// still: Nichts wird aufbewahrt oder später nachgeholt.
pub fn ping(data_dir: &Path) {
    let (Some(installation), Some((server, key))) = (installation(data_dir), target_here()) else { return };
    let message = message(&installation, env!("CARGO_PKG_VERSION"), &system());
    std::thread::spawn(move || {
        let _ = send(&server, &key, &message);
    });
}

/// Was die Einstellungen und die Frage auf der Übersicht zeigen.
#[derive(Serialize)]
pub struct Usage {
    /// Diese Version kann senden: Es gibt einen Dienst, und die Erklärung ist vollständig.
    pub offered: bool,
    pub asked: bool,
    pub agreed: bool,
    /// Die Nummer der Installation; leer ohne Einwilligung.
    pub installation: String,
    /// Die Nachricht, wie sie gesendet würde (ohne Einwilligung mit einer Beispielnummer).
    pub message: String,
}

fn usage(data_dir: &Path) -> Usage {
    let installation = installation(data_dir);
    let shown = installation.clone().unwrap_or_else(|| "0".repeat(32));
    let message = message(&shown, env!("CARGO_PKG_VERSION"), &system());
    Usage {
        offered: target_here().is_some(),
        asked: was_asked(data_dir),
        agreed: installation.is_some(),
        installation: installation.unwrap_or_default(),
        message: serde_json::to_string_pretty(&message).unwrap_or_default(),
    }
}

#[tauri::command]
pub async fn usage_get(state: State<'_, AppState>) -> Res<Usage> {
    Ok(usage(&state.data_dir))
}

/// Ja oder Nein zum Lebenszeichen. Ein neues Ja sendet gleich für diesen Start.
#[tauri::command]
pub async fn usage_decide(state: State<'_, AppState>, agree: bool) -> Res<Usage> {
    if decide(&state.data_dir, agree, &new_installation)? {
        ping(&state.data_dir);
    }
    Ok(usage(&state.data_dir))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crypto_box::SecretKey;

    fn dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("lamella-usage-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn only_a_released_version_sends_and_trials_stay_on_this_computer() {
        // Eine veröffentlichte Version sendet an den Dienst des Herstellers, eine Dev-Version nie.
        let (server, key) = target(None, None, "0.5.4").expect("Dienst, Schlüssel und Erklärung sind vollständig");
        assert_eq!(server, SERVER);
        assert!(server.starts_with("https://"));
        // Der Name des eingebauten Schlüssels ist der, den der Dienst für ihn kennt.
        assert_eq!(key_id(&key), KEY.id);
        assert!(target(None, None, "0.5.4-dev").is_none());
        // Ein Probelauf nur auf diesem Rechner, und nur mit einem Schlüssel.
        let public = BASE64.encode(SecretKey::generate(&mut OsRng).public_key().as_bytes());
        assert!(target(Some("http://127.0.0.1:8788/usage"), Some(&public), "0.5.4-dev").is_some());
        assert!(target(Some("https://usage.example.org/usage"), Some(&public), "0.5.4").is_none());
        assert!(target(Some("http://127.0.0.1:8788/usage"), Some("kein Schlüssel"), "0.5.4").is_none());
        assert!(!is_complete("Gespeichert für [[Speicherdauer]]."));
    }

    #[test]
    fn the_message_is_what_the_service_takes_and_nothing_more() {
        let message = message("0123456789abcdef0123456789abcdef", "0.5.4", "macos aarch64");
        let fields = message.as_object().unwrap();
        let mut names: Vec<&str> = fields.keys().map(String::as_str).collect();
        names.sort();
        assert_eq!(names, ["installation", "kind", "system", "version"]);
        assert_eq!(message["kind"], "start");
        // Wie der Dienst die Art des Systems prüft: Buchstaben, Ziffern, Leerzeichen, - und _, höchstens 40.
        let system = system();
        assert!(
            system.len() <= 40 && system.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        );
        let id = new_installation();
        assert_eq!(id.len(), 32);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn a_sealed_message_opens_only_with_the_services_key_and_has_a_fixed_size() {
        let secret = SecretKey::generate(&mut OsRng);
        let message = message("0123456789abcdef0123456789abcdef", "0.5.4", "macos aarch64");
        let sealed = seal(&message, &secret.public_key()).unwrap();
        assert_eq!(sealed.as_object().unwrap().len(), 3);
        assert_eq!(sealed["v"], 1);
        assert_eq!(sealed["key"], key_id(&secret.public_key()));
        let bytes = BASE64.decode(sealed["sealed"].as_str().unwrap()).unwrap();
        assert_eq!(bytes.len(), 512 + 32 + 16);
        let opened = secret.unseal(&bytes).unwrap();
        let text = String::from_utf8(opened).unwrap();
        assert_eq!(serde_json::from_str::<Value>(text.trim_end()).unwrap(), message);
        assert!(SecretKey::generate(&mut OsRng).unseal(&bytes).is_err());
    }

    /// Gegen einen Dienst auf diesem Rechner (`ORT_USAGE_SERVER`, `ORT_USAGE_KEY`), etwa `usage-server serve`:
    /// `cargo test -p open-review-tool usage -- --ignored`.
    #[test]
    #[ignore]
    fn a_trial_service_takes_the_message() {
        let (server, key) = target_here().expect("ORT_USAGE_SERVER und ORT_USAGE_KEY fehlen");
        send(&server, &key, &message("probe0123456789abcdef0123456789ab", env!("CARGO_PKG_VERSION"), &system()))
            .unwrap();
    }

    #[test]
    fn a_consent_makes_the_number_and_taking_it_back_deletes_it() {
        let dir = dir("consent");
        assert!(!was_asked(&dir));
        assert_eq!(installation(&dir), None);
        assert!(!decide(&dir, false, &|| "zufall-1".into()).unwrap());
        assert!(was_asked(&dir));
        assert_eq!(installation(&dir), None);
        assert!(decide(&dir, true, &|| "zufall-1".into()).unwrap());
        assert_eq!(installation(&dir).as_deref(), Some("zufall-1"));
        // Ein zweites Ja behält die Nummer und sendet nicht noch einmal.
        assert!(!decide(&dir, true, &|| "zufall-2".into()).unwrap());
        assert_eq!(installation(&dir).as_deref(), Some("zufall-1"));
        assert!(!decide(&dir, false, &|| "zufall-3".into()).unwrap());
        assert_eq!(installation(&dir), None);
        assert!(decide(&dir, true, &|| "zufall-4".into()).unwrap());
        assert_eq!(installation(&dir).as_deref(), Some("zufall-4"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
