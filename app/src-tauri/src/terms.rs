//! Die Nutzungsbedingungen und die Zustimmung zu ihnen: beim ersten Start erbeten und wieder, wenn eine neuere
//! Version geänderte Bedingungen oder eine geänderte Datenschutzerklärung mitbringt.
//!
//! Die Zustimmung zu den Bedingungen ist keine Einwilligung in Nutzungszahlen. Danach wird gesondert gefragt
//! ([`crate::usage`]), und ein Nein dort ändert nichts an dem, was die App kann.
//!
//! Solange die Bedingungen oder die Datenschutzerklärung noch eine Lücke (`[[…]]`) haben, sind sie Entwürfe,
//! und niemand wird gebeten, einem Entwurf zuzustimmen.

use std::path::Path;

use serde::Serialize;
use serde_json::{json, Value};
use tauri::State;

use crate::AppState;

const TERMS_DE: &str = include_str!("../../../docs/NUTZUNGSBEDINGUNGEN.md");
const TERMS_EN: &str = include_str!("../../../docs/TERMS.md");

/// Die Fassung von Bedingungen und Datenschutzerklärung, der zugestimmt wird: der Tag ihrer letzten Änderung.
/// Ändert sich einer der beiden Texte in dem, was er sagt, wird dieser Tag neu gesetzt, und alle werden beim
/// nächsten Start noch einmal gefragt. Die Bedingungen nennen ihn oben.
pub const VERSION: &str = "2026-12-12";

const STATE_FILE: &str = "terms.json";

type Res<T> = Result<T, String>;

/// Die Bedingungen, deutsch oder englisch.
pub fn text(german: bool) -> &'static str {
    if german {
        TERMS_DE
    } else {
        TERMS_EN
    }
}

/// Bedingungen und Datenschutzerklärung sind in beiden Sprachen vollständig: Nur dann wird gefragt.
pub fn is_in_force() -> bool {
    [TERMS_DE, TERMS_EN, crate::usage::statement(true), crate::usage::statement(false)]
        .into_iter()
        .all(crate::usage::is_complete)
}

/// Was die Oberfläche zum Fragen braucht.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Asking {
    /// Die Person muss zustimmen, bevor es weitergeht.
    pub due: bool,
    /// Sie hat einer früheren Fassung zugestimmt: Die Texte haben sich seitdem geändert.
    pub change: bool,
    pub version: &'static str,
}

fn read(data_dir: &Path) -> Value {
    std::fs::read_to_string(data_dir.join(STATE_FILE))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

/// Ob jetzt zugestimmt werden muss, je nachdem, ob die Texte gelten.
pub fn asking_when(data_dir: &Path, in_force: bool) -> Asking {
    let agreed = read(data_dir)["agreed"].as_str().map(String::from);
    Asking { due: in_force && agreed.as_deref() != Some(VERSION), change: agreed.is_some(), version: VERSION }
}

/// Die Person hat dieser Fassung zugestimmt, an diesem Tag (`JJJJ-MM-TT`). Steht nur auf diesem Rechner.
pub fn agreed(data_dir: &Path, day: &str) -> Res<()> {
    std::fs::write(data_dir.join(STATE_FILE), json!({ "agreed": VERSION, "on": day }).to_string())
        .map_err(|e| ort_core::tr!("Die Entscheidung ließ sich nicht speichern: {}", e))
}

/// Der heutige Tag (UTC) als `JJJJ-MM-TT`.
pub fn today() -> String {
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    day_of(seconds)
}

/// Der Tag zu Sekunden seit 1970 (Kalender nach Howard Hinnant, „civil_from_days“).
pub fn day_of(seconds: u64) -> String {
    let z = (seconds / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[tauri::command]
pub async fn terms_get(state: State<'_, AppState>) -> Res<Asking> {
    Ok(asking_when(&state.data_dir, is_in_force()))
}

/// Bedingungen und Datenschutzerklärung in der Sprache der Oberfläche, zum Lesen im Dialog.
#[tauri::command]
pub async fn terms_text(lang: String) -> Res<(String, String)> {
    let german = lang != "en";
    Ok((text(german).to_string(), crate::usage::statement(german).to_string()))
}

#[tauri::command]
pub async fn terms_agree(state: State<'_, AppState>) -> Res<Asking> {
    agreed(&state.data_dir, &today())?;
    Ok(asking_when(&state.data_dir, is_in_force()))
}

/// Wer nicht zustimmt, beendet die App.
#[tauri::command]
pub fn app_quit<R: tauri::Runtime>(app: tauri::AppHandle<R>) {
    app.exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agreeing_holds_until_the_texts_change_and_drafts_ask_nobody() {
        let dir = std::env::temp_dir().join(format!("lamella-terms-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(is_in_force(), "Bedingungen und Datenschutzerklärung haben keine Lücke mehr");
        assert_eq!(asking_when(&dir, true), Asking { due: true, change: false, version: VERSION });
        assert!(!asking_when(&dir, false).due, "Einem Entwurf stimmt niemand zu");
        agreed(&dir, "2026-12-11").unwrap();
        assert!(!asking_when(&dir, true).due);
        // Eine ältere Fassung: noch einmal fragen und sagen, dass sich etwas geändert hat.
        std::fs::write(dir.join(STATE_FILE), r#"{"agreed":"2026-01-01","on":"2026-01-01"}"#).unwrap();
        assert_eq!(asking_when(&dir, true), Asking { due: true, change: true, version: VERSION });
        // Die Bedingungen nennen die Fassung, der zugestimmt wird.
        let (year, month, day) = (&VERSION[..4], &VERSION[5..7], &VERSION[8..]);
        assert!(TERMS_DE.contains(&format!("{day}.{month}.{year}")));
        assert_eq!(day_of(0), "1970-01-01");
        assert_eq!(day_of(1_797_206_400), "2026-12-14");
        assert_eq!(day_of(951_782_400), "2000-02-29");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
