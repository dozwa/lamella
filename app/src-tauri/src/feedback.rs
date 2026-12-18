//! Rückmeldung an die Entwicklung: ein Fehler oder ein Wunsch, als E-Mail oder als Issue auf GitHub.
//!
//! Die App sendet nichts selbst und braucht dafür weder Konto noch Schlüssel. Sie baut einen Link mit
//! Betreff und Text und übergibt ihn dem System: `mailto:` öffnet einen Entwurf im Mailprogramm, der Link
//! zu GitHub das ausgefüllte Formular für ein neues Issue im Browser. Abgeschickt wird erst dort, von der
//! Person selbst. Beide Ziele stehen hier fest; die Oberfläche kann keine andere Adresse öffnen lassen.

use ort_core::tr;

/// Postfach der Entwicklung.
const MAIL: &str = "dorian.zwanzig@gmail.com";
/// Formular für ein neues Issue im Repository.
const ISSUES: &str = "https://github.com/dozwa/lamella/issues/new";

/// Das Repository: Hier liegt der Quelltext, und hier lässt sich ein Stern vergeben.
const REPOSITORY: &str = "https://github.com/dozwa/lamella";
/// Wo man der Entwicklung einen Kaffee spendieren kann.
const COFFEE: &str = "https://buymeacoffee.com/dzwanzig";
/// Seiten des Handbuchs im Wiki: der deutsche Name, den die Oberfläche nennt, und der Name der englischen Seite.
/// Die Oberfläche nennt eine Seite, nie eine Adresse.
pub const GUIDE_PAGES: &[(&str, &str)] = &[
    ("Erste-Schritte", "First-steps"),
    ("Lernmodul-Schnelles-Review", "Tutorial-Quick-review"),
    ("Lernmodul-Scoping-Review-zu-zweit", "Tutorial-Scoping-review-for-two"),
    ("Installieren-und-erster-Start", "Installing-and-first-start"),
    ("Ein-Review-einrichten", "Setting-up-a-review"),
    ("Suche-Import-und-Dubletten", "Search-import-and-duplicates"),
    ("Screening", "Screening-records"),
    ("Volltexte", "Full-texts"),
    ("Extraktion-und-Bewertung", "Extraction-and-appraisal"),
    ("Im-Team-arbeiten", "Working-in-a-team"),
    ("KI-einrichten-und-nutzen", "Setting-up-and-using-AI"),
    ("Bericht-Registrierung-und-Reproduktionspaket", "Report-registration-and-reproduction-package"),
    ("Nachweis", "Audit-trail"),
    ("Datenschutz", "Privacy"),
    ("Fragen-und-Fehler", "Questions-and-problems"),
    ("Glossar", "Glossary"),
    ("Kennzahlen-verstehen", "Understanding-the-measures"),
];
/// Startseite des englischen Handbuchs; die deutsche ist die Startseite des Wikis.
const GUIDE_HOME_EN: &str = "User-guide";

/// Die Adresse hinter einem festen Ziel: `coffee`, `star`, `guide` (Startseite des Handbuchs), `guide:<Seite>`,
/// `releases` (wo die Versionen liegen),
/// `privacy` und `terms` (in der Sprache der App). Alles andere hat keine Adresse.
pub fn target(which: &str, lang: &str) -> Option<String> {
    let german = lang == "de";
    Some(match which {
        "coffee" => COFFEE.to_string(),
        "star" => REPOSITORY.to_string(),
        "guide" if german => format!("{REPOSITORY}/wiki"),
        "guide" => format!("{REPOSITORY}/wiki/{GUIDE_HOME_EN}"),
        "releases" => format!("{REPOSITORY}/releases"),
        "privacy" => format!("{REPOSITORY}/blob/main/docs/{}", if german { "DATENSCHUTZ.md" } else { "PRIVACY.md" }),
        "terms" => {
            format!("{REPOSITORY}/blob/main/docs/{}", if german { "NUTZUNGSBEDINGUNGEN.md" } else { "TERMS.md" })
        }
        _ => {
            let page = which.strip_prefix("guide:")?;
            let (de, en) = GUIDE_PAGES.iter().find(|(de, _)| *de == page)?;
            return Some(format!("{REPOSITORY}/wiki/{}", if german { de } else { en }));
        }
    })
}

/// Nach so vielen Starts fragt die App das erste Mal und nach „Später“ wieder.
const ASK_EVERY: u64 = 10;
/// So lange ist Ruhe, wenn die Person etwas gewählt hat.
const QUIET_AFTER_ANSWER: u64 = 40;
const SUPPORT_FILE: &str = "support.json";

/// Zählt einen Start der App und sagt, ob sie jetzt um Unterstützung bitten darf (Kaffee, Rückmeldung, Stern).
/// Der Zähler liegt in `support.json` im Datenordner, nur auf diesem Rechner; gesendet wird nichts.
/// Lässt sich die Datei nicht lesen oder schreiben, wird nie gefragt.
pub fn support_start(data_dir: &std::path::Path) -> bool {
    let path = data_dir.join(SUPPORT_FILE);
    let known: serde_json::Value =
        std::fs::read_to_string(&path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    let starts = known["starts"].as_u64().unwrap_or(0) + 1;
    let next = known["next"].as_u64().unwrap_or(ASK_EVERY);
    let written = std::fs::write(&path, serde_json::json!({ "starts": starts, "next": next }).to_string()).is_ok();
    written && starts >= next
}

/// Die Person hat auf die Bitte geantwortet (`later` oder etwas gewählt): Bis zum nächsten Mal ist Ruhe.
pub fn support_answered(data_dir: &std::path::Path, answer: &str) {
    let path = data_dir.join(SUPPORT_FILE);
    let known: serde_json::Value =
        std::fs::read_to_string(&path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    let starts = known["starts"].as_u64().unwrap_or(0);
    let quiet = if answer == "later" { ASK_EVERY } else { QUIET_AFTER_ANSWER };
    let _ = std::fs::write(&path, serde_json::json!({ "starts": starts, "next": starts + quiet }).to_string());
}

const MAX_TITLE: usize = 200;
/// Der Text reist im Link; GitHub nimmt Links bis etwa 8.000 Zeichen an.
const MAX_BODY: usize = 4000;
const MAX_URL: usize = 8000;

/// Prozentkodierung nach RFC 3986: alles außer Buchstaben, Ziffern und `-._~` wird kodiert.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Der Link für eine Rückmeldung. `channel` ist `email` oder `github`, `kind` ist `bug` oder `feature`.
/// `system` (App- und Systemversion) wird an den Text gehängt.
pub fn link(channel: &str, kind: &str, title: &str, body: &str, system: &str) -> Result<String, String> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let body = body.trim();
    if title.is_empty() {
        return Err(tr!("Der Rückmeldung fehlt ein Titel."));
    }
    if title.chars().count() > MAX_TITLE || body.chars().count() > MAX_BODY {
        return Err(tr!("Die Rückmeldung ist zu lang. Kürze den Text oder schick Einzelheiten nach."));
    }
    let label = match kind {
        "bug" => "bug",
        "feature" => "enhancement",
        _ => return Err(tr!("Unbekannte Art der Rückmeldung.")),
    };
    let body = format!("{body}\n\n---\n{system}");
    let url = match channel {
        // Im Mailprogramm trennen CRLF die Zeilen (RFC 6068).
        "email" => format!(
            "mailto:{MAIL}?subject={}&body={}",
            encode(&format!("[Lamella] {title}")),
            encode(&body.replace('\n', "\r\n"))
        ),
        "github" => format!("{ISSUES}?labels={label}&title={}&body={}", encode(&title), encode(&body)),
        _ => return Err(tr!("Unbekannter Weg für die Rückmeldung.")),
    };
    if url.len() > MAX_URL {
        return Err(tr!("Die Rückmeldung ist zu lang. Kürze den Text oder schick Einzelheiten nach."));
    }
    Ok(url)
}

/// App- und Systemversion, wie sie unter der Rückmeldung stehen.
pub fn system() -> String {
    match crate::system::name() {
        Some(system) => format!("Lamella {} · {system}", env!("CARGO_PKG_VERSION")),
        None => format!("Lamella {}", env!("CARGO_PKG_VERSION")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_fixed_targets_have_an_address() {
        assert_eq!(target("coffee", "de").unwrap(), "https://buymeacoffee.com/dzwanzig");
        assert!(target("privacy", "de").unwrap().ends_with("/docs/DATENSCHUTZ.md"));
        assert!(target("privacy", "en").unwrap().ends_with("/docs/PRIVACY.md"));
        assert!(target("terms", "en").unwrap().ends_with("/docs/TERMS.md"));
        assert_eq!(target("guide:Screening", "de").unwrap(), "https://github.com/dozwa/lamella/wiki/Screening");
        assert!(target("guide:../../evil", "de").is_none());
        assert_eq!(target("guide:Screening", "en").unwrap(), "https://github.com/dozwa/lamella/wiki/Screening-records");
        assert_eq!(target("guide", "en").unwrap(), "https://github.com/dozwa/lamella/wiki/User-guide");
        assert_eq!(target("guide", "de").unwrap(), "https://github.com/dozwa/lamella/wiki");
        assert!(target("https://example.org", "de").is_none());
    }

    #[test]
    fn every_page_a_learning_module_names_is_in_the_handbook() {
        for module in ort_core::learn::list("de") {
            assert!(target(&format!("guide:{}", module.handbook), "en").is_some(), "{}", module.handbook);
        }
        for page in ort_core::learn::handbook_pages() {
            assert!(target(&format!("guide:{page}"), "en").is_some(), "{page}");
        }
    }

    #[test]
    fn support_is_asked_every_tenth_start_and_then_quiet() {
        let dir = std::env::temp_dir().join(format!("lamella-support-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let _ = std::fs::remove_file(dir.join(SUPPORT_FILE));
        let asked: Vec<bool> = (0..10).map(|_| support_start(&dir)).collect();
        assert_eq!(asked.iter().filter(|due| **due).count(), 1);
        assert!(asked[9]);
        // Ohne Antwort fragt der nächste Start wieder, nach „Später“ erst zehn Starts danach.
        assert!(support_start(&dir));
        support_answered(&dir, "later");
        assert!((0..9).all(|_| !support_start(&dir)));
        assert!(support_start(&dir));
        support_answered(&dir, "coffee");
        assert!((0..39).all(|_| !support_start(&dir)));
        assert!(support_start(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn mail_link_carries_subject_and_text() {
        let url =
            link("email", "bug", "  Stimme  geht verloren ", "Zeile 1\nZeile 2 & mehr", "ORT 1 · macOS 15").unwrap();
        assert!(
            url.starts_with("mailto:dorian.zwanzig@gmail.com?subject=%5BLamella%5D%20Stimme%20geht%20verloren&body=")
        );
        assert!(url.contains("Zeile%201%0D%0AZeile%202%20%26%20mehr"));
        assert!(url.ends_with("---%0D%0AORT%201%20%C2%B7%20macOS%2015"));
    }

    #[test]
    fn github_link_opens_the_issue_form_with_a_label() {
        let url = link("github", "feature", "Excel-Export", "Wäre schön?", "ORT 1").unwrap();
        assert!(url.starts_with("https://github.com/dozwa/lamella/issues/new?labels=enhancement&title=Excel-Export&body=W%C3%A4re%20sch%C3%B6n%3F"));
        assert!(link("github", "bug", "x", "y", "z").unwrap().contains("labels=bug&"));
    }

    #[test]
    fn empty_long_and_unknown_are_rejected() {
        assert!(link("email", "bug", "  ", "Text", "").is_err());
        assert!(link("email", "bug", "Titel", &"x".repeat(MAX_BODY + 1), "").is_err());
        assert!(link("github", "bug", "Titel", &"ä".repeat(MAX_BODY), "").is_err());
        assert!(link("fax", "bug", "Titel", "Text", "").is_err());
        assert!(link("email", "lob", "Titel", "Text", "").is_err());
    }
}
