//! Das technische Protokoll der App: was benutzt wurde, wie lange es dauerte und was fehlschlug, in
//! `diagnostics.log` im Datenordner, damit sich ein Fehler finden lässt. Es verlässt den Computer nie von
//! selbst; wer einen Fehler meldet, kann die letzten Minuten anhängen und sieht sie vorher. Abschaltbar in
//! den Einstellungen (`Settings::diagnostics`); ausgeschaltet schreibt es nichts.
//!
//! Was darin stehen darf, entscheidet dieses Modul, nicht wer eine Zeile schreibt: Jede Meldung geht durch
//! [`scrubbed`], das Pfade, Dateinamen, Adressen, E-Mail-Adressen, alles in Anführungszeichen und alles, was
//! wie ein Schlüssel aussieht, herausnimmt, dazu den Namen des Benutzerkontos und den Namen der Person.
//! Inhalte von Reviews (Titel, Abstracts, Kriterien, Notizen) kommen nie hinein: Die Oberfläche meldet nur
//! Namen von Befehlen und Seiten, Dauer und Fehlermeldungen. Übernommen aus QuesKat (`diagnostics.rs`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use tauri::State;

use crate::AppState;

/// Die Datei wird auf ihre neuere Hälfte gekürzt, wenn sie größer wird.
const LARGEST: u64 = 400_000;
/// Die längste Meldung einer Zeile.
const LONGEST: usize = 300;
/// So viele Einträge nimmt die App von der Oberfläche auf einmal.
const MOST_AT_ONCE: usize = 60;
pub const FILE: &str = "diagnostics.log";

type Res<T> = Result<T, String>;

pub struct Diagnostics {
    file: PathBuf,
    on: AtomicBool,
    /// Wörter, die überall herausgenommen werden: das Benutzerkonto, die Ordner des Heimatverzeichnisses, der Name der Person.
    private: Mutex<Vec<String>>,
    writing: Mutex<()>,
}

/// Was die Oberfläche gesehen hat: ein Befehl und wie er ausging, eine gezeigte Seite oder ein eigener Fehler.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Seen {
    /// „call“, „view“ oder „error“.
    pub kind: String,
    pub name: String,
    pub ok: bool,
    /// Der längste von `count` Aufrufen, in Millisekunden.
    pub ms: u64,
    pub count: u32,
    pub message: String,
}

impl Default for Seen {
    fn default() -> Self {
        Seen { kind: String::new(), name: String::new(), ok: true, ms: 0, count: 1, message: String::new() }
    }
}

/// Ein Name, den die App vergeben hat (Befehl, Seite): Buchstaben, Ziffern und wenige Zeichen, sonst nichts.
pub fn name_only(text: &str) -> String {
    text.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':' | '.')).take(60).collect()
}

/// Der Name einer Seite: eine Art, ein Doppelpunkt, Buchstaben.
fn is_view(name: &str) -> bool {
    name.len() <= 40
        && name.split_once(':').is_some_and(|(kind, what)| {
            !kind.is_empty()
                && kind.chars().all(|c| c.is_ascii_lowercase())
                && !what.is_empty()
                && what.chars().all(|c| c.is_ascii_alphabetic())
        })
}

/// Zeitpunkt als `JJJJ-MM-TTThh:mm:ssZ`; so geschrieben, vergleichen sich Zeilen als Text.
pub fn iso_utc(at: SystemTime) -> String {
    let seconds = at.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let of_day = seconds % 86_400;
    format!("{}T{:02}:{:02}:{:02}Z", crate::terms::day_of(seconds), of_day / 3600, of_day % 3600 / 60, of_day % 60)
}

impl Diagnostics {
    pub fn at(file: PathBuf, on: bool) -> Diagnostics {
        let mut private = Vec::new();
        for variable in ["HOME", "USERPROFILE"] {
            if let Ok(home) = std::env::var(variable) {
                private.extend(parts_of(&home));
            }
        }
        for variable in ["USER", "USERNAME"] {
            private.extend(std::env::var(variable).ok());
        }
        let log =
            Diagnostics { file, on: AtomicBool::new(on), private: Mutex::new(Vec::new()), writing: Mutex::new(()) };
        log.keep_private(private);
        log
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Ein- oder ausgeschaltet. Aus schreibt nichts; was schon da ist, bleibt, bis es gelöscht wird.
    pub fn set_on(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
    }

    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    /// Wörter, die in keiner Zeile erscheinen, welche Meldung sie auch trägt.
    pub fn keep_private(&self, words: Vec<String>) {
        let Ok(mut private) = self.private.lock() else { return };
        for word in words {
            let word = word.trim().to_string();
            if word.chars().count() >= 3 && !private.contains(&word) {
                private.push(word);
            }
        }
        // die längsten zuerst, damit ein Name vor einem Wort in ihm herausgenommen wird
        private.sort_by_key(|word| std::cmp::Reverse(word.len()));
    }

    /// Eine Zeile: wann, welche Art, und eine Meldung, aus der alles Private herausgenommen ist.
    pub fn note(&self, kind: &str, message: &str) {
        self.note_at(SystemTime::now(), kind, message);
    }

    pub fn note_at(&self, at: SystemTime, kind: &str, message: &str) {
        if !self.is_on() {
            return;
        }
        let private = self.private.lock().map(|p| p.clone()).unwrap_or_default();
        self.write(&format!("{} {} {}\n", iso_utc(at), name_only(kind), scrubbed(message, &private)));
    }

    /// Eine Zeile aus Wörtern, die die App selbst gewählt hat (Zahlen, eigene Namen): wie sie ist.
    pub fn note_plain(&self, kind: &str, message: &str) {
        if self.is_on() {
            self.write(&format!(
                "{} {} {}\n",
                iso_utc(SystemTime::now()),
                name_only(kind),
                message.replace(['\n', '\r'], " ")
            ));
        }
    }

    /// Was die Oberfläche gesehen hat. Ihr wird der Wortlaut nicht geglaubt: Arten und Namen werden auf das
    /// gekürzt, was sie sein können, und eine Fehlermeldung geht durch denselben Filter wie jede andere.
    pub fn note_seen(&self, seen: &[Seen]) {
        for entry in seen.iter().take(MOST_AT_ONCE) {
            let name = name_only(&entry.name);
            match entry.kind.as_str() {
                "call" if !name.is_empty() => {
                    let times = if entry.count > 1 { format!(" ×{}", entry.count) } else { String::new() };
                    // Nur der erste Absatz: Dahinter zitiert eine Meldung, was die KI geantwortet hat, und
                    // darin steht, was sie über einen Eintrag des Reviews sagt.
                    let first = entry.message.trim().split("\n\n").next().unwrap_or_default();
                    let said = if entry.ok || first.is_empty() { String::new() } else { format!(": {first}") };
                    let outcome = if entry.ok { "ok" } else { "failed" };
                    self.note("call", &format!("{name} {outcome}{times} {}ms{said}", entry.ms));
                }
                // eine Seite heißt wie in den Nutzungszahlen („tab:screening“); alles andere könnte ein Titel sein
                "view" if is_view(&entry.name) => self.note_plain("view", &entry.name),
                "error" => self.note("error", &format!("window: {}", entry.message)),
                _ => {}
            }
        }
    }

    /// Die Zeilen der letzten Minuten, die älteste zuerst.
    pub fn recent(&self, minutes: u64) -> String {
        self.recent_at(SystemTime::now(), minutes)
    }

    pub fn recent_at(&self, now: SystemTime, minutes: u64) -> String {
        let from = iso_utc(now.checked_sub(Duration::from_secs(minutes * 60)).unwrap_or(UNIX_EPOCH));
        let _writing = self.writing.lock();
        let all = std::fs::read_to_string(&self.file).unwrap_or_default();
        all.lines()
            .filter(|line| line.split(' ').next().is_some_and(|time| time >= from.as_str()))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Löscht das Protokoll.
    pub fn clear(&self) -> Res<()> {
        let _writing = self.writing.lock();
        match std::fs::remove_file(&self.file) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(ort_core::tr!("Das Protokoll ließ sich nicht löschen: {}", e)),
        }
    }

    /// Eine Datei zum Anhängen an eine Fehlermeldung: was die App ist und die letzten Minuten des Protokolls.
    pub fn report(&self, about: &str, minutes: u64) -> String {
        let log = self.recent(minutes);
        format!(
            "Lamella: file for a bug report\n{about}\n\n--- Technical log, last {minutes} minutes ---\n{}\n",
            if log.is_empty() { "(nothing was recorded)" } else { &log }
        )
    }

    fn write(&self, line: &str) {
        use std::io::Write;
        let _writing = self.writing.lock();
        // ein Protokoll, das sich nicht schreiben lässt, hält nichts auf
        if let Some(folder) = self.file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if std::fs::metadata(&self.file).is_ok_and(|file| file.len() > LARGEST) {
            if let Ok(all) = std::fs::read_to_string(&self.file) {
                let mut from = all.len() / 2;
                while !all.is_char_boundary(from) {
                    from += 1;
                }
                let newer = all[from..].split_once('\n').map_or("", |(_, rest)| rest);
                let _ = std::fs::write(&self.file, newer);
            }
        }
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&self.file) {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

/// Die Ordner und der Dateiname eines Pfades, jeder als Wort.
fn parts_of(path: &str) -> Vec<String> {
    path.split(['/', '\\']).map(str::to_string).filter(|part| !part.is_empty() && !part.ends_with(':')).collect()
}

/// Eine Meldung, aus der alles herausgenommen ist, was sagen könnte, wer die Person ist, woran sie arbeitet
/// oder wie man in etwas von ihr hineinkommt. Was bleibt, sagt, was schiefging.
pub fn scrubbed(message: &str, private: &[String]) -> String {
    let mut text = message.replace(['\n', '\r', '\t'], " ");
    for word in private {
        text = text.replace(word.as_str(), "<private>");
    }
    let text = without_quoted(&text);
    let mut out = String::new();
    for token in text.split(' ').filter(|token| !token.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(kind_of(token).unwrap_or(token));
    }
    if out.chars().count() > LONGEST {
        out = out.chars().take(LONGEST).collect::<String>() + "…";
    }
    out
}

/// Was zwischen Anführungszeichen steht, sind Worte von jemandem (ein Titel, ein Name, ein Wert): Es fällt weg.
fn without_quoted(text: &str) -> String {
    let closing = |open: char| match open {
        '"' => Some('"'),
        '`' => Some('`'),
        '“' | '„' => Some('”'),
        '«' => Some('»'),
        '»' => Some('«'),
        _ => None,
    };
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match closing(c) {
            Some(close) => {
                // „…“ schließt mit beiden Zeichen
                for inner in chars.by_ref() {
                    if inner == close || (c == '„' && inner == '“') {
                        break;
                    }
                }
                out.push_str("<quoted>");
            }
            None => out.push(c),
        }
    }
    out
}

/// Wodurch ein Wort ersetzt wird, wenn es zu dem gehört, was nie geschrieben wird.
fn kind_of(token: &str) -> Option<&'static str> {
    let core = token.trim_matches(|c: char| {
        matches!(c, '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';' | ':' | '.' | '\'' | '!' | '?' | '<' | '>' | '=')
    });
    if core.is_empty() || core == "private" || core == "quoted" {
        return None;
    }
    let lower = core.to_lowercase();
    if core.contains('@') {
        return Some("<mail>");
    }
    if core.contains("://") {
        return Some("<address>");
    }
    if core.contains('/') || core.contains('\\') || core.starts_with('~') {
        return Some("<path>");
    }
    const FILES: [&str; 26] = [
        ".ris",
        ".nbib",
        ".bib",
        ".txt",
        ".csv",
        ".tsv",
        ".json",
        ".xml",
        ".pdf",
        ".md",
        ".docx",
        ".xlsx",
        ".svg",
        ".png",
        ".log",
        ".sqlite",
        ".ortreview",
        ".ortpkg",
        ".ortvotes",
        ".ortid",
        ".ortkey",
        ".ortpub",
        ".ortx",
        ".tst",
        ".zip",
        ".enw",
    ];
    if FILES.iter().any(|ending| lower.ends_with(ending) && lower.len() > ending.len()) {
        return Some("<file>");
    }
    // eine Adresse ohne Schema: ein Rechner mit Port, eine Zahlenadresse, ein Name aus drei Teilen
    let host = core
        .rsplit_once(':')
        .filter(|(_, port)| !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()))
        .map_or(core, |(host, _)| host);
    let labels: Vec<&str> = host.split('.').collect();
    let is_named = labels.len() >= 3
        && labels.iter().all(|label| !label.is_empty() && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    if is_named || (host != core && host != "localhost" && labels.len() >= 2) {
        return Some("<address>");
    }
    // ein Schlüssel: lang, Buchstaben mit Ziffern gemischt; oder einer, der sagt, was er ist
    let is_keylike = core.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '='))
        && core.chars().any(|c| c.is_ascii_digit())
        && core.chars().any(|c| c.is_ascii_alphabetic());
    if (core.len() >= 20 && is_keylike)
        || lower.starts_with("sk-")
        || lower.starts_with("key-")
        || lower.starts_with("ghp_")
    {
        return Some("<secret>");
    }
    None
}

/// Die Oberfläche meldet, was sie gesehen hat. Der Name der Person zählt ab jetzt zu dem, was nie erscheint.
#[tauri::command]
pub async fn diagnostics_seen(state: State<'_, AppState>, seen: Vec<Seen>) -> Res<()> {
    if let Some(me) = state.me.lock().map_err(|e| e.to_string())?.as_ref() {
        state.diagnostics.keep_private(me.name.split_whitespace().map(String::from).chain([me.name.clone()]).collect());
    }
    state.diagnostics.note_seen(&seen);
    Ok(())
}

/// Die letzten Minuten des Protokolls, zum Lesen und, wenn die Person will, zum Anhängen an eine Fehlermeldung.
#[tauri::command]
pub async fn diagnostics_recent(state: State<'_, AppState>, minutes: u64) -> Res<String> {
    Ok(state.diagnostics.recent(minutes.clamp(1, 120)))
}

#[tauri::command]
pub async fn diagnostics_clear(state: State<'_, AppState>) -> Res<()> {
    state.diagnostics.clear()
}

/// Schreibt die letzten Minuten in eine Datei, die die Person gewählt hat, zum Anhängen an eine E-Mail.
#[tauri::command]
pub async fn diagnostics_save(state: State<'_, AppState>, path: String, minutes: u64) -> Res<()> {
    let about = format!("Lamella {}, {} {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    std::fs::write(&path, state.diagnostics.report(&about, minutes.clamp(1, 120)))
        .map_err(|e| ort_core::tr!("Die Datei ließ sich nicht schreiben: {}", e))?;
    state.diagnostics.note_plain("report", "file written");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lamella-diagnostics-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn what_could_name_someone_or_open_something_never_reaches_the_log() {
        let private = vec!["Erika Musterfrau".to_string(), "erika".to_string()];
        let said = scrubbed(
            "Datei /Users/erika/Reviews/kopfschmerz.ris nicht lesbar für Erika Musterfrau (erika@uni.de), \
             Titel „Kopfschmerz bei Kindern“ an http://10.0.0.5:11434/v1 mit sk-abc123 und Schlüssel \
             a1b2c3d4e5f6a7b8c9d0e1f2, Datei treffer.ris, Rechner ki.uni-beispiel.de:8080",
            &private,
        );
        for gone in [
            "erika",
            "Erika",
            "Musterfrau",
            "kopfschmerz",
            "Kopfschmerz",
            "uni.de",
            "10.0.0.5",
            "sk-abc",
            "a1b2c3",
            "treffer",
            "uni-beispiel",
        ] {
            assert!(!said.contains(gone), "{gone} steht noch in: {said}");
        }
        for kept in ["<path>", "<private>", "<mail>", "<quoted>", "<address>", "<secret>", "<file>", "nicht lesbar"] {
            assert!(said.contains(kept), "{kept} fehlt in: {said}");
        }
        assert!(scrubbed(&"x ".repeat(400), &[]).chars().count() <= LONGEST + 1);
    }

    #[test]
    fn the_log_writes_only_when_on_keeps_the_last_minutes_and_can_be_deleted() {
        let dir = dir("onoff");
        let log = Diagnostics::at(dir.join(FILE), false);
        log.note("start", "Lamella");
        assert!(!log.file().exists(), "ausgeschaltet schreibt es nichts");
        log.set_on(true);
        let long_ago = SystemTime::now() - Duration::from_secs(3 * 3600);
        log.note_at(long_ago, "call", "alt");
        log.note_seen(&[
            Seen { kind: "call".into(), name: "vote_cast".into(), ok: true, ms: 12, count: 3, message: String::new() },
            Seen {
                kind: "call".into(),
                name: "records_import".into(),
                ok: false,
                ms: 40,
                count: 1,
                message: "Datei „a.ris“ kaputt".into(),
            },
            Seen {
                kind: "call".into(),
                name: "ai_suggest".into(),
                ok: false,
                message: "In der Antwort steht keine Entscheidung.\n\nDie Studie untersucht Migräne bei Kindern".into(),
                ..Seen::default()
            },
            Seen { kind: "view".into(), name: "tab:screening".into(), ..Seen::default() },
            Seen { kind: "view".into(), name: "Mein Review über Kopfschmerz".into(), ..Seen::default() },
            Seen { kind: "error".into(), message: "TypeError: x is undefined".into(), ..Seen::default() },
        ]);
        let recent = log.recent(30);
        assert!(!recent.contains("alt"));
        assert!(recent.contains("call vote_cast ok ×3 12ms"), "{recent}");
        assert!(recent.contains("call records_import failed 40ms: Datei <quoted> kaputt"), "{recent}");
        assert!(recent.contains("call ai_suggest failed 0ms: In der Antwort steht keine Entscheidung."), "{recent}");
        assert!(!recent.contains("Migräne"), "was die KI geantwortet hat, steht nicht im Protokoll");
        assert!(recent.contains("view tab:screening"));
        assert!(
            !recent.contains("Kopfschmerz") && !recent.contains("Mein"),
            "eine Seite, die keine ist, wird nicht geschrieben"
        );
        assert!(recent.contains("error window: TypeError"));
        assert!(log.report("Lamella 0.5.5", 30).contains("--- Technical log, last 30 minutes ---"));
        log.clear().unwrap();
        assert!(!log.file().exists());
        log.clear().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn times_are_written_so_that_they_compare_as_text() {
        assert_eq!(iso_utc(UNIX_EPOCH + Duration::from_secs(1_797_206_400 + 3723)), "2026-12-14T01:02:03Z");
    }
}
