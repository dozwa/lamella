//! Lernmodule: ein Übungsreview, das man selbst durchführt, mit Schritten, die sich abhaken.
//!
//! Ein Übungsreview ist ein echtes Review mit erfundenen Einträgen ([`crate::invented`]). [`start`] legt es
//! mit der Vorlage an, aber nicht eingerichtet: Kriterien, Suche, Import, Screening und alles Weitere tut
//! die lernende Person selbst. Die Dateien dafür (Treffer als RIS, Suchstring, Volltexte) liegen im
//! Übungsordner `files_dir/<id>`.
//!
//! Dass ein Review ein Übungsreview ist, steht nur auf diesem Rechner (`meta`-Schlüssel `lesson`), nie im
//! Log oder in einem Paket. Die Schritte sind eine Projektion: [`Review::lesson_view`] berechnet bei jedem
//! Aufruf aus dem Stand des Reviews, was erledigt ist. Nur was im Log keine Spur hinterlässt (Bericht
//! gespeichert, Vergleich mit der Referenz angesehen), merkt sich der Merkzettel neben der Kennzeichnung.
//!
//! Die Referenzentscheidungen ([`Review::lesson_feedback`]) stehen im Programm und verlassen es nie. Der
//! Vergleich mit der Referenz zeigt nur die eigenen Stimmen, und erst, wenn alle abgegeben sind.
//!
//! Das zweite Modul braucht eine zweite Person. Entweder ist sie echt (Varianten `lead` und `member`, zwei
//! Rechner, Dateien wie in jedem Review), oder das Programm spielt sie: Der Übungspartner hat einen eigenen
//! Schlüssel und eine eigene Review-Datei unter `files_dir/.partner-<id>`, liest das Paket, das die lernende
//! Person für ihn gespeichert hat, entscheidet nach der Referenz mit geplanten Abweichungen und schreibt eine
//! Rückgabe ([`Review::partner_answer`]). Auch er spricht nur über Dateien mit dem Review.
//!
//! Texte der Schritte liegen je Sprache in `learn/<code>/<modul>.json` mit gleicher Struktur. Was ins Log
//! geht (Titel, Kriterien), ist Inhalt in der Sprache, in der das Modul begonnen wurde, und geht deshalb
//! nicht über die Kataloge.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::error::{Error, Result};
use crate::exchange::{create_from_package, identity_file, merge};
use crate::invented::{self, article_lines, pdf, term, Lang, Study, Topic};
use crate::service::StageView;
use crate::{i18n, sealed, tr, Identity, Review};

/// Die Module in der Reihenfolge, in der die App sie anbietet.
pub const KEYS: [&str; 2] = ["quick", "scoping"];

/// DOI-Präfix der Einträge des Moduls zu zweit: An ihm erkennt die App beim eingeladenen Mitglied, dass
/// ein eingelesenes Paket zu einem Übungsreview gehört.
const SCOPING_DOI: &str = "10.5555/lern2.";

/// Schlüssel der Kennzeichnung in `meta`.
const META_KEY: &str = "lesson";

/// Was unter dem Schlüssel steht, wenn ein Lernmodul beendet wurde.
const ENDED: &str = "{\"ended\":true}";

/// Die Texte einer Sprache, in der Reihenfolge von [`KEYS`].
macro_rules! language {
    ($code:literal) => {
        (
            $code,
            [
                include_str!(concat!("../learn/", $code, "/quick.json")),
                include_str!(concat!("../learn/", $code, "/scoping.json")),
            ],
        )
    };
}

/// Texte je Sprache. Die erste Fassung ist die deutsche; sie gilt auch für Sprachen ohne eigene.
const TEXTS: [(&str, [&str; 2]); 2] = [language!("de"), language!("en")];

// ---------------------------------------------------------------------------------------------- Texte

#[derive(Clone, Debug, Deserialize)]
struct Texts {
    key: String,
    title: String,
    minutes: u32,
    summary: String,
    goals: Vec<String>,
    /// Titel des Übungsreviews; steht im Log.
    review_title: String,
    /// Namen der Übungsdateien, nach Platzhalter.
    files: BTreeMap<String, String>,
    variants: Vec<VariantText>,
    chapters: Vec<ChapterText>,
    steps: BTreeMap<String, StepText>,
    /// Name des Übungspartners; steht in seiner Identitätsdatei.
    #[serde(default)]
    partner_name: String,
    /// Begründung der gekürzten Vorlage; steht im Log und damit im Methodentext.
    #[serde(default)]
    change_note: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct VariantText {
    pub key: String,
    pub title: String,
    pub description: String,
    /// Diese Art beginnt nicht mit einem eigenen Review, sondern mit dem Paket der Leitung.
    #[serde(default)]
    pub joins: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct ChapterText {
    id: String,
    title: String,
    /// Vertiefung: Das Modul gilt auch ohne dieses Kapitel als geschafft.
    #[serde(default)]
    optional: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct StepText {
    title: String,
    /// Was zu tun ist, ein Absatz je Eintrag. `{Platzhalter}` nennen Dateien des Übungsordners.
    text: Vec<String>,
    /// Wozu der Schritt dient.
    why: String,
    /// Absätze, die nur bei einer Art gelten, das Modul zu machen (Schlüssel der Variante); sie folgen
    /// auf `text`.
    #[serde(default)]
    only: BTreeMap<String, Vec<String>>,
}

fn texts(key: &str, lang: &str) -> Option<Texts> {
    let at = KEYS.iter().position(|k| *k == key)?;
    let files = TEXTS.iter().find(|(code, _)| *code == lang).unwrap_or(&TEXTS[0]).1;
    serde_json::from_str(files[at]).ok()
}

/// Setzt die Dateinamen des Übungsordners in einen Text ein.
fn filled(text: &str, files: &BTreeMap<String, String>) -> String {
    files.iter().fold(text.to_string(), |out, (key, name)| out.replace(&format!("{{{key}}}"), name))
}

// ---------------------------------------------------------------------------------------------- Inhalte

const OFFICE: Topic = Topic {
    slug: "lern1",
    title: ("Bewegungspausen im Büro", "Active breaks at the office"),
    population: ("Erwachsene mit Büroarbeit", "Adults in office work"),
    concept: ("Angeleitete Bewegungspause am Arbeitsplatz", "Guided active break at the workplace"),
    context: ("Erschienen 2015 oder später", "Published in 2015 or later"),
    wrong_population: ("Falsche Population", "Wrong population"),
    wrong_concept: ("Keine Bewegungspause", "No active break"),
    query: "(\"office workers\"[tiab] OR \"sedentary work\"[tiab]) AND (\"active break*\"[tiab] OR \"exercise break*\"[tiab] OR stretching[tiab])",
    keywords: "office, active break, sedentary",
    interventions: [
        "stretching break programme",
        "desk yoga routine",
        "walking meeting scheme",
        "standing desk prompt app",
        "stair climbing challenge",
        "micro-break exercise video",
        "lunchtime walking group",
        "posture reminder wearable",
    ],
    populations: [
        ("office workers with sedentary jobs", true),
        ("call centre staff", true),
        ("university administrative staff", true),
        ("school children", false),
        ("professional athletes", false),
    ],
    outcome: "sitting time and musculoskeletal complaints",
    setting: "office workplaces",
    journals: ["Journal of Workplace Health", "Occupational Activity Reports", "Ergonomics and Movement"],
    terms: &[term(
        ("Bewegungspause", "Active break"),
        &["active break*", "exercise break*", "micro-break*"],
        ("Kurze, geplante Unterbrechung der Arbeit im Sitzen mit Bewegung.", "Short, planned interruption of seated work with movement."),
        None,
    )],
};

const CARE: Topic = Topic {
    slug: "lern2",
    title: ("Peer-Unterstützung für pflegende Angehörige", "Peer support for family caregivers"),
    population: (
        "Angehörige, die einen Menschen mit Demenz zu Hause pflegen",
        "Family members caring for a person with dementia at home",
    ),
    concept: (
        "Unterstützung durch andere pflegende Angehörige (Peer-Unterstützung)",
        "Support by other family caregivers (peer support)",
    ),
    context: ("Häusliche Pflege, erschienen 2015 oder später", "Care at home, published in 2015 or later"),
    wrong_population: ("Keine pflegenden Angehörigen", "Not family caregivers"),
    wrong_concept: ("Keine Peer-Unterstützung", "No peer support"),
    query: "(caregiver*[tiab] OR carer*[tiab]) AND dementia[tiab] AND (\"peer support\"[tiab] OR \"peer mentor*\"[tiab] OR befriending[tiab])",
    keywords: "caregiver, carer, peer, dementia",
    interventions: [
        "peer support group",
        "telephone befriending service",
        "online peer forum",
        "peer mentoring programme",
        "carer café",
        "video-based peer group",
        "buddy scheme",
        "peer-led education course",
    ],
    populations: [
        ("family caregivers of people with dementia", true),
        ("spouses caring for a partner with dementia", true),
        ("adult children caring for a parent with dementia", true),
        ("nursing home staff", false),
        ("nursing students", false),
    ],
    outcome: "caregiver burden and perceived social support",
    setting: "home care settings",
    journals: ["Journal of Dementia Care Research", "Caregiving and Community", "Ageing and Family Health"],
    terms: &[term(
        ("Peer-Unterstützung", "Peer support"),
        &["peer support", "peer mentor*", "befriending"],
        (
            "Unterstützung durch Menschen in derselben Lage, hier durch andere pflegende Angehörige.",
            "Support by people in the same situation, here by other family caregivers.",
        ),
        None,
    )],
};

/// Einträge des schnellen Reviews: drei passen, einer scheitert erst am Volltext, acht passen nicht.
const QUICK: [usize; 12] = [0, 1, 2, 3, 4, 6, 7, 8, 12, 15, 24, 27];

/// Einträge des Scoping Reviews zu zweit: fünf passen, zwei scheitern erst am Volltext, siebzehn passen
/// nicht (Population, kein Originalbeitrag, Protokoll).
const SCOPING: [usize; 24] =
    [60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 71, 72, 73, 74, 77, 78, 79, 80, 81, 90, 93, 105, 108, 111];

/// Stationen der JBI-Vorlage, die das Modul zu zweit weglässt, damit es in einer Sitzung zu schaffen ist.
const SCOPING_DROPPED: [&str; 4] = ["citation_search", "bundling", "charting_pilot", "retractions"];

/// Was ein Modul festlegt: Vorlage, Thema, Einträge und wie sie auf die beiden Trefferdateien verteilt sind.
struct Content {
    template: &'static str,
    topic: &'static Topic,
    indices: &'static [usize],
    /// Die erste Datei nimmt die ersten `first` Einträge, die zweite beginnt bei `second`.
    first: usize,
    second: usize,
    /// Einträge (Stellen in `indices`), die die Handsuche nur mit dem Titel noch einmal bringt: mögliche
    /// Dubletten, die von Hand zu entscheiden sind.
    hand: &'static [usize],
    /// Stationen der Vorlage, die das Modul weglässt, und die Größe der Pilot-Stichprobe.
    dropped: &'static [&'static str],
    pilot: Option<i64>,
    /// Seite des Handbuchs zu diesem Modul.
    handbook: &'static str,
    steps: &'static [StepDef],
    /// Schritte des eingeladenen Mitglieds (Variante `member`).
    member_steps: &'static [StepDef],
}

fn content(key: &str) -> Option<Content> {
    Some(match key {
        "quick" => Content {
            template: "state_of_the_art",
            topic: &OFFICE,
            indices: &QUICK,
            first: 8,
            second: 6,
            hand: &[],
            dropped: &[],
            pilot: None,
            handbook: "Lernmodul-Schnelles-Review",
            steps: &QUICK_STEPS,
            member_steps: &[],
        },
        "scoping" => Content {
            template: "jbi_scoping",
            topic: &CARE,
            indices: &SCOPING,
            first: 16,
            second: 12,
            hand: &[3],
            dropped: &SCOPING_DROPPED,
            pilot: Some(12),
            handbook: "Lernmodul-Scoping-Review-zu-zweit",
            steps: &SCOPING_STEPS,
            member_steps: &MEMBER_STEPS,
        },
        _ => return None,
    })
}

impl Content {
    fn studies(&self) -> Vec<Study> {
        self.indices.iter().map(|i| invented::study(self.topic, *i)).collect()
    }

    /// Die Schritte für eine Art, das Modul zu machen.
    fn steps_for(&self, variant: &str) -> &'static [StepDef] {
        if variant == "member" {
            self.member_steps
        } else {
            self.steps
        }
    }

    fn all_steps(&self) -> impl Iterator<Item = &'static StepDef> {
        self.steps.iter().chain(self.member_steps)
    }
}

/// Kriterien eines Moduls als Entwurf für den Editor. Die Elemente folgen dem Schema der Vorlage.
fn criteria(content: &Content, lang: Lang) -> Value {
    let topic = content.topic;
    let pick = |pair: (&'static str, &'static str)| lang.t(pair.0, pair.1);
    // „State of the Art“ kennt Feld, Zeitraum und Quellenart; die übrigen Vorlagen PCC.
    let (population, concept, context) = match content.template {
        "state_of_the_art" => ("field", "field", "timeframe"),
        _ => ("population", "concept", "context"),
    };
    // Schlagwörter als Listen und jede Notiz als Text: So nimmt der Editor der Oberfläche den Entwurf.
    let words =
        |list: &str| list.split(',').map(str::trim).filter(|w| !w.is_empty()).map(String::from).collect::<Vec<_>>();
    json!({
        "items": [
            {"code": "I1", "element": population, "kind": "include", "text": pick(topic.population), "note": ""},
            {"code": "I2", "element": concept, "kind": "include", "text": pick(topic.concept), "note": ""},
            {"code": "I3", "element": context, "kind": "include", "text": pick(topic.context), "note": ""},
            {"code": "I4", "element": "source_type", "kind": "include", "note": "",
             "text": lang.t("Originalarbeit mit eigenen Daten", "Original research with its own data")},
            {"code": "E1", "element": population, "kind": "exclude", "text": pick(topic.wrong_population), "note": ""},
            {"code": "E2", "element": concept, "kind": "exclude", "text": pick(topic.wrong_concept), "note": ""},
            {"code": "E3", "element": "source_type", "kind": "exclude",
             "text": lang.t("Kein Originalbeitrag", "Not an original contribution"),
             "note": lang.t("Editorials, Kommentare, Übersichtsarbeiten", "Editorials, commentaries, reviews")},
            {"code": "E4", "element": "source_type", "kind": "exclude", "note": "",
             "text": lang.t("Protokoll ohne Daten", "Protocol without data")},
        ],
        "guidance": lang.t(
            "Im Zweifel bei Titel und Abstract einschließen; entschieden wird am Volltext.",
            "When in doubt, include at title and abstract; the decision is made on the full text.",
        ),
        "include_keywords": words(topic.keywords),
        "exclude_keywords": words("editorial, protocol"),
        "change_note": lang.t("Erste Fassung", "First version"),
    })
}

/// Dateiname eines erzeugten Volltexts: „Nachname - Jahr - Titel.pdf“.
fn pdf_name(study: &Study) -> String {
    let surname = study.authors.split(',').next().unwrap_or("Unbekannt").trim();
    let short: String = study.title.chars().filter(|c| !"/:?*\"<>|".contains(*c)).take(70).collect();
    format!("{surname} - {} - {}.pdf", study.year, short.trim())
}

/// Schreibt die Übungsdateien: zwei Trefferdateien, die sich überschneiden, den Suchstring und zu jedem
/// Eintrag einen Volltext. Zu jedem, damit der Ordner nicht verrät, welche Einträge passen.
fn write_files(folder: &Path, content: &Content, names: &BTreeMap<String, String>) -> Result<()> {
    let name = |key: &str| names.get(key).cloned().unwrap_or_else(|| key.to_string());
    let studies = content.studies();
    let ris = |list: &[Study]| -> String { list.iter().map(|s| s.ris.as_str()).collect() };
    std::fs::create_dir_all(folder)?;
    std::fs::write(folder.join(name("hits_a")), ris(&studies[..content.first]))?;
    std::fs::write(folder.join(name("hits_b")), ris(&studies[content.second..]))?;
    std::fs::write(folder.join(name("query")), format!("{}\n", content.topic.query))?;
    if !content.hand.is_empty() {
        // Ohne DOI und Jahr: Der exakte Abgleich erkennt den Eintrag nicht, er steht als mögliche Dublette an.
        let hand: String =
            content.hand.iter().map(|i| format!("TY  - JOUR\nTI  - {}\nER  - \n\n", studies[*i].title)).collect();
        std::fs::write(folder.join(name("hits_c")), hand)?;
    }
    write_fulltexts(folder, content, names)
}

/// Schreibt zu jedem Eintrag des Moduls einen Volltext in den Ordner der Volltexte. Die Dateien sind auf
/// jedem Rechner dieselben, also passt die Prüfsumme auch beim eingeladenen Mitglied.
fn write_fulltexts(folder: &Path, content: &Content, names: &BTreeMap<String, String>) -> Result<()> {
    let studies = content.studies();
    let fulltexts = folder.join(names.get("fulltexts").map_or("fulltexts", String::as_str));
    std::fs::create_dir_all(&fulltexts)?;
    for study in &studies {
        let lines = article_lines(study, &study.authors, &study.doi);
        std::fs::write(fulltexts.join(pdf_name(study)), pdf(&study.title, &study.doi, &lines))?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------- Schritte

/// Was die Schritte prüfen; alles aus dem Stand des Reviews und dem Merkzettel.
#[derive(Default)]
struct Facts {
    criteria: bool,
    searches: usize,
    imports: usize,
    records: usize,
    forms: usize,
    fulltext_needed: i64,
    fulltext_settled: i64,
    /// Ob auf diesem Rechner ein Ordner mit Volltexten verknüpft ist.
    fulltext_folder: bool,
    /// Andere Mitglieder, die abstimmen dürfen.
    partners: usize,
    /// Mögliche Dubletten, über die noch nicht entschieden ist.
    duplicates_open: usize,
    stages: Vec<StageFact>,
    noted: BTreeSet<String>,
}

/// Eine Runde mit dem eigenen Stand darin.
struct StageFact {
    id: Uuid,
    station: String,
    form: bool,
    closed: bool,
    /// Eigene Stimmen oder fertige Quellen, und wie viele von der eigenen Person gebraucht werden.
    mine_done: usize,
    mine_total: usize,
    /// Die Stufe verbirgt fremde Stimmen noch.
    blind: bool,
    /// Zu jedem Eintrag liegt auch die Arbeit einer anderen Person vor.
    returned: bool,
    /// Offene Konflikte oder Abweichungen; solange die Stufe verblindet ist, 0.
    open: usize,
}

impl Facts {
    /// Die letzte Runde einer Station.
    fn stage(&self, station: &str) -> Option<&StageFact> {
        self.stages.iter().rfind(|s| s.station == station)
    }

    fn opened(&self, station: &str) -> bool {
        self.stage(station).is_some()
    }

    /// Alles, was die Runde von der eigenen Person braucht, ist getan.
    fn worked(&self, station: &str) -> bool {
        self.stage(station).is_some_and(|s| s.mine_total > 0 && s.mine_done >= s.mine_total)
    }

    fn closed(&self, station: &str) -> bool {
        self.stage(station).is_some_and(|s| s.closed)
    }

    /// Die Rückgabe der zweiten Person ist eingelesen.
    fn returned(&self, station: &str) -> bool {
        self.stage(station).is_some_and(|s| s.returned)
    }

    /// Die Stufe ist entblindet (oder war nie verblindet).
    fn unblinded(&self, station: &str) -> bool {
        self.stage(station).is_some_and(|s| !s.blind)
    }

    /// Entblindet, alles da und nichts mehr offen.
    fn settled(&self, station: &str) -> bool {
        self.stage(station).is_some_and(|s| !s.blind && s.returned && s.open == 0)
    }
}

/// Wann ein Schritt erledigt ist.
enum Check {
    /// Aus dem Stand des Reviews.
    State(fn(&Facts) -> bool),
    /// Eine Handlung ohne Spur im Log; gemerkt wird sie, sobald die Bedingung gilt.
    Action(&'static str, fn(&Facts) -> bool),
}

/// Wo ein Schritt in der App geschieht.
#[derive(Clone, Copy)]
enum Where {
    Tab(&'static str),
    /// Die Runde der Station; solange es keine gibt, der Reiter „Ablauf“.
    Station(&'static str),
    /// Der Vergleich mit der Referenz zur Stufe der Station.
    Feedback(&'static str),
}

struct StepDef {
    id: &'static str,
    chapter: &'static str,
    check: Check,
    place: Where,
    /// Seite des Handbuchs (deutscher Name, wie in `GUIDE_PAGES`); leer: die Seite des Moduls.
    handbook: &'static str,
    /// Eintrag der Leitlinie der Vorlage; leer: keiner.
    guidance: &'static str,
}

const fn step(
    id: &'static str,
    chapter: &'static str,
    check: Check,
    place: Where,
    handbook: &'static str,
    guidance: &'static str,
) -> StepDef {
    StepDef { id, chapter, check, place, handbook, guidance }
}

const QUICK_STEPS: [StepDef; 15] = [
    step(
        "criteria",
        "setup",
        Check::State(|f| f.criteria),
        Where::Tab("criteria"),
        "Ein-Review-einrichten",
        "question",
    ),
    step(
        "search",
        "setup",
        Check::State(|f| f.searches >= 2),
        Where::Tab("search"),
        "Suche-Import-und-Dubletten",
        "search",
    ),
    step(
        "import",
        "setup",
        Check::State(|f| f.imports >= 2 && f.records == QUICK.len()),
        Where::Tab("imports"),
        "Suche-Import-und-Dubletten",
        "",
    ),
    step(
        "open_title_abstract",
        "screening",
        Check::State(|f| f.opened("title_abstract")),
        Where::Tab("overview"),
        "Screening",
        "selection",
    ),
    step(
        "vote_title_abstract",
        "screening",
        Check::State(|f| f.worked("title_abstract")),
        Where::Station("title_abstract"),
        "Screening",
        "selection",
    ),
    step(
        "feedback_title_abstract",
        "screening",
        Check::Action("feedback", |f| f.worked("title_abstract")),
        Where::Feedback("title_abstract"),
        "",
        "",
    ),
    step(
        "close_title_abstract",
        "screening",
        Check::State(|f| f.closed("title_abstract")),
        Where::Station("title_abstract"),
        "Screening",
        "",
    ),
    step(
        "fulltexts",
        "fulltext",
        Check::State(|f| {
            f.closed("title_abstract") && f.fulltext_needed > 0 && f.fulltext_settled >= f.fulltext_needed
        }),
        Where::Tab("fulltext"),
        "Volltexte",
        "",
    ),
    step(
        "vote_fulltext",
        "fulltext",
        Check::State(|f| f.worked("fulltext")),
        Where::Station("fulltext"),
        "Volltexte",
        "selection",
    ),
    step(
        "close_fulltext",
        "fulltext",
        Check::State(|f| f.closed("fulltext")),
        Where::Station("fulltext"),
        "Screening",
        "",
    ),
    step(
        "form",
        "analysis",
        Check::State(|f| f.forms > 0),
        Where::Tab("forms"),
        "Extraktion-und-Bewertung",
        "analysis",
    ),
    step(
        "fill",
        "analysis",
        Check::State(|f| f.worked("analysis")),
        Where::Station("analysis"),
        "Extraktion-und-Bewertung",
        "analysis",
    ),
    step(
        "close_analysis",
        "analysis",
        Check::State(|f| f.closed("analysis")),
        Where::Station("analysis"),
        "Extraktion-und-Bewertung",
        "",
    ),
    step(
        "report",
        "report",
        Check::Action("report", |f| f.closed("analysis")),
        Where::Tab("report"),
        "Bericht-Registrierung-und-Reproduktionspaket",
        "reflexivity",
    ),
    step("verify", "report", Check::Action("verify", |f| f.criteria), Where::Tab("proof"), "Nachweis", ""),
];

/// Scoping Review zu zweit, als Leitung. Die Kapitel `team` bis `screening` sind der Kern, `deep` ist die
/// Vertiefung.
const SCOPING_STEPS: [StepDef; 23] = [
    step("criteria", "team", Check::State(|f| f.criteria), Where::Tab("criteria"), "Ein-Review-einrichten", "protocol"),
    step("member", "team", Check::State(|f| f.partners > 0), Where::Tab("members"), "Im-Team-arbeiten", "reviewers"),
    step(
        "search",
        "records",
        Check::State(|f| f.searches >= 2),
        Where::Tab("search"),
        "Suche-Import-und-Dubletten",
        "search",
    ),
    step(
        "import",
        "records",
        Check::State(|f| f.imports >= 3 && f.records >= SCOPING.len()),
        Where::Tab("imports"),
        "Suche-Import-und-Dubletten",
        "selection_steps",
    ),
    step(
        "duplicates",
        "records",
        Check::State(|f| f.imports >= 3 && f.duplicates_open == 0),
        Where::Tab("imports"),
        "Suche-Import-und-Dubletten",
        "",
    ),
    step(
        "open_pilot",
        "pilot",
        Check::State(|f| f.opened("pilot_title_abstract")),
        Where::Tab("overview"),
        "Screening",
        "pilot",
    ),
    step(
        "package_pilot",
        "pilot",
        Check::Action("package", |f| f.opened("pilot_title_abstract")),
        Where::Tab("exchange"),
        "Im-Team-arbeiten",
        "",
    ),
    step(
        "vote_pilot",
        "pilot",
        Check::State(|f| f.worked("pilot_title_abstract")),
        Where::Station("pilot_title_abstract"),
        "Screening",
        "pilot",
    ),
    step(
        "return_pilot",
        "pilot",
        Check::State(|f| f.returned("pilot_title_abstract")),
        Where::Tab("exchange"),
        "Im-Team-arbeiten",
        "",
    ),
    step(
        "unblind_pilot",
        "pilot",
        Check::State(|f| f.returned("pilot_title_abstract") && f.unblinded("pilot_title_abstract")),
        Where::Station("pilot_title_abstract"),
        "Screening",
        "disagreement",
    ),
    step(
        "compare_pilot",
        "pilot",
        Check::Action("feedback", |f| f.worked("pilot_title_abstract")),
        Where::Feedback("pilot_title_abstract"),
        "",
        "",
    ),
    step(
        "close_pilot",
        "pilot",
        Check::State(|f| f.closed("pilot_title_abstract")),
        Where::Station("pilot_title_abstract"),
        "Kennzahlen-verstehen",
        "pilot",
    ),
    step(
        "open_title_abstract",
        "screening",
        Check::State(|f| f.opened("title_abstract")),
        Where::Tab("overview"),
        "Screening",
        "selection_steps",
    ),
    step(
        "package_title_abstract",
        "screening",
        Check::Action("package", |f| f.opened("title_abstract")),
        Where::Tab("exchange"),
        "Im-Team-arbeiten",
        "",
    ),
    step(
        "vote_title_abstract",
        "screening",
        Check::State(|f| f.worked("title_abstract")),
        Where::Station("title_abstract"),
        "Screening",
        "selection_steps",
    ),
    step(
        "return_title_abstract",
        "screening",
        Check::State(|f| f.returned("title_abstract") && f.unblinded("title_abstract")),
        Where::Station("title_abstract"),
        "Im-Team-arbeiten",
        "",
    ),
    step(
        "conflicts_title_abstract",
        "screening",
        Check::State(|f| f.settled("title_abstract")),
        Where::Station("title_abstract"),
        "Screening",
        "disagreement",
    ),
    step(
        "close_title_abstract",
        "screening",
        Check::State(|f| f.closed("title_abstract")),
        Where::Station("title_abstract"),
        "Screening",
        "",
    ),
    step(
        "fulltexts",
        "deep",
        Check::State(|f| {
            f.closed("title_abstract") && f.fulltext_needed > 0 && f.fulltext_settled >= f.fulltext_needed
        }),
        Where::Tab("fulltext"),
        "Volltexte",
        "fulltext",
    ),
    step(
        "fulltext",
        "deep",
        Check::State(|f| f.closed("fulltext")),
        Where::Station("fulltext"),
        "Volltexte",
        "fulltext",
    ),
    step("form", "deep", Check::State(|f| f.forms > 0), Where::Tab("forms"), "Extraktion-und-Bewertung", "extraction"),
    step(
        "charting",
        "deep",
        Check::State(|f| f.closed("charting")),
        Where::Station("charting"),
        "Extraktion-und-Bewertung",
        "extraction",
    ),
    step(
        "report",
        "deep",
        Check::Action("report", |f| f.closed("fulltext")),
        Where::Tab("report"),
        "Bericht-Registrierung-und-Reproduktionspaket",
        "reporting",
    ),
];

/// Schritte der Leitung, in denen sie auf die Rückgabe der zweiten Person wartet: Dort bietet das Panel an,
/// den Übungspartner antworten zu lassen.
const PARTNER_STEPS: [&str; 4] = ["return_pilot", "return_title_abstract", "fulltext", "charting"];

/// Scoping Review zu zweit, als eingeladenes Mitglied. Das Review kommt mit dem Paket der Leitung; der
/// erste Schritt ist deshalb immer schon getan.
const MEMBER_STEPS: [StepDef; 12] = [
    step("m_join", "team", Check::State(|_| true), Where::Tab("overview"), "Im-Team-arbeiten", ""),
    step(
        "m_vote_pilot",
        "pilot",
        Check::State(|f| f.worked("pilot_title_abstract")),
        Where::Station("pilot_title_abstract"),
        "Screening",
        "pilot",
    ),
    step(
        "m_return_pilot",
        "pilot",
        Check::Action("return", |f| f.worked("pilot_title_abstract")),
        Where::Tab("exchange"),
        "Im-Team-arbeiten",
        "",
    ),
    step(
        "m_unblind_pilot",
        "pilot",
        Check::State(|f| f.worked("pilot_title_abstract") && f.unblinded("pilot_title_abstract")),
        Where::Station("pilot_title_abstract"),
        "Im-Team-arbeiten",
        "disagreement",
    ),
    step(
        "m_compare_pilot",
        "pilot",
        Check::Action("feedback", |f| f.worked("pilot_title_abstract")),
        Where::Feedback("pilot_title_abstract"),
        "",
        "",
    ),
    step(
        "m_vote_title_abstract",
        "screening",
        Check::State(|f| f.worked("title_abstract")),
        Where::Station("title_abstract"),
        "Screening",
        "selection_steps",
    ),
    step(
        "m_return_title_abstract",
        "screening",
        Check::Action("return", |f| f.worked("title_abstract")),
        Where::Tab("exchange"),
        "Im-Team-arbeiten",
        "",
    ),
    step(
        "m_closed_title_abstract",
        "screening",
        Check::State(|f| f.closed("title_abstract")),
        Where::Station("title_abstract"),
        "Screening",
        "disagreement",
    ),
    step("m_fulltexts", "deep", Check::State(|f| f.fulltext_folder), Where::Tab("fulltext"), "Volltexte", "fulltext"),
    step(
        "m_fulltext",
        "deep",
        Check::State(|f| f.worked("fulltext")),
        Where::Station("fulltext"),
        "Volltexte",
        "fulltext",
    ),
    step(
        "m_charting",
        "deep",
        Check::State(|f| f.worked("charting")),
        Where::Station("charting"),
        "Extraktion-und-Bewertung",
        "extraction",
    ),
    step(
        "m_return_charting",
        "deep",
        Check::Action("return", |f| f.worked("charting")),
        Where::Tab("exchange"),
        "Im-Team-arbeiten",
        "",
    ),
];

// ---------------------------------------------------------------------------------------------- Ansichten

/// Ein Modul für die Auswahl in der App.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Module {
    pub key: String,
    pub title: String,
    pub minutes: u32,
    pub summary: String,
    pub goals: Vec<String>,
    /// Wie man das Modul machen kann, etwa allein oder zu zweit.
    pub variants: Vec<VariantText>,
    /// Schlüssel der Vorlage, auf der das Übungsreview beruht.
    pub template: &'static str,
    /// Seite des Handbuchs zum Modul.
    pub handbook: &'static str,
}

/// Was [`start`] angelegt hat.
#[derive(Clone, Debug, Serialize)]
pub struct Started {
    pub id: Uuid,
    /// Ordner mit den Übungsdateien.
    pub folder: PathBuf,
}

/// Kennzeichnung und Merkzettel eines Übungsreviews; nur auf diesem Rechner.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lesson {
    pub key: String,
    pub variant: String,
    /// Sprache, in der das Modul begonnen wurde: Titel, Kriterien und Dateinamen sind in ihr.
    pub lang: String,
    /// Schritte, die sich nicht aus dem Log ergeben und als erledigt gemerkt sind.
    pub noted: BTreeSet<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Chapter {
    pub id: String,
    pub title: String,
    /// Vertiefung: gehört nicht zu dem, was das Modul verlangt.
    pub optional: bool,
}

/// Wo ein Schritt geschieht: ein Bereich des Reviews, eine Stufe oder der Vergleich mit der Referenz zu einer Stufe.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Place {
    /// `tab`, `stage`, `form` oder `feedback`.
    pub kind: &'static str,
    pub tab: Option<&'static str>,
    pub stage_id: Option<Uuid>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Step {
    pub id: &'static str,
    pub chapter: &'static str,
    pub title: String,
    pub text: Vec<String>,
    pub why: String,
    pub done: bool,
    pub place: Place,
    /// Seite des Handbuchs (deutscher Name).
    pub handbook: &'static str,
    /// Eintrag der Leitlinie, wenn es einen gibt.
    pub guidance: Option<&'static str>,
    /// In diesem Schritt antwortet der Übungspartner, wenn es einen gibt.
    pub partner: bool,
}

/// Stufe, zu der es den Vergleich mit der Referenz gibt.
#[derive(Clone, Debug, Serialize)]
pub struct FeedbackRef {
    pub stage_id: Uuid,
    pub name: String,
    /// Ob alle eigenen Stimmen abgegeben sind.
    pub ready: bool,
}

/// Das Lernmodul eines Übungsreviews mit dem Stand jedes Schritts.
#[derive(Clone, Debug, Serialize)]
pub struct LessonView {
    pub key: String,
    pub variant: String,
    pub title: String,
    /// Ordner mit den Übungsdateien auf diesem Rechner.
    pub folder: String,
    pub handbook: &'static str,
    pub chapters: Vec<Chapter>,
    pub steps: Vec<Step>,
    /// Der erste Schritt, der noch offen ist.
    pub current: Option<&'static str>,
    pub done: usize,
    pub total: usize,
    /// Alle Schritte außerhalb der Vertiefung sind getan.
    pub complete: bool,
    /// Ob es zu diesem Übungsreview einen Übungspartner gibt ([`Review::partner_answer`]).
    pub partner: bool,
    /// Kriterien als Vorschlag für den Editor, solange noch keine veröffentlicht sind.
    pub criteria_draft: Option<Value>,
    pub feedback: Vec<FeedbackRef>,
}

/// Eine eigene Stimme gegen die Referenz.
#[derive(Clone, Debug, Serialize)]
pub struct FeedbackRow {
    pub record_id: Uuid,
    pub title: String,
    /// Die eigene Entscheidung: `include`, `exclude` oder `maybe`.
    pub mine: String,
    /// Die Referenz: `include` oder `exclude`.
    pub reference: &'static str,
    pub agrees: bool,
    /// Kürzel und Text des Ausschlusskriteriums der Referenz; leer bei einem Einschluss.
    pub code: String,
    pub criterion: String,
    pub why: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Feedback {
    pub stage_id: Uuid,
    pub stage: String,
    /// Erst wenn alle eigenen Stimmen abgegeben sind, gibt es Zeilen.
    pub ready: bool,
    pub agree: usize,
    pub rows: Vec<FeedbackRow>,
}

// ---------------------------------------------------------------------------------------------- Anlegen

/// Die Module mit Titel und Beschreibung in der genannten Sprache.
pub fn list(lang: &str) -> Vec<Module> {
    KEYS.iter()
        .filter_map(|key| {
            let (t, c) = (texts(key, lang)?, content(key)?);
            Some(Module {
                key: t.key,
                title: t.title,
                minutes: t.minutes,
                summary: t.summary,
                goals: t.goals,
                variants: t.variants,
                template: c.template,
                handbook: c.handbook,
            })
        })
        .collect()
}

/// Jede Seite des Handbuchs, die ein Modul oder einer seiner Schritte nennt (deutsche Namen).
pub fn handbook_pages() -> BTreeSet<&'static str> {
    let contents = KEYS.iter().filter_map(|key| content(key));
    contents.flat_map(|c| c.all_steps().map(|s| s.handbook).chain([c.handbook])).filter(|p| !p.is_empty()).collect()
}

/// Ordner der Übungsdateien eines Übungsreviews.
pub fn folder(files_dir: &Path, review_id: &Uuid) -> PathBuf {
    files_dir.join(review_id.to_string())
}

/// Ordner des Übungspartners: sein Schlüssel und seine Review-Datei. Er liegt neben dem Übungsordner und
/// nicht darin, damit die lernende Person ihn nicht für eine Übungsdatei hält.
pub fn partner_folder(files_dir: &Path, review_id: &Uuid) -> PathBuf {
    files_dir.join(format!(".partner-{review_id}"))
}

const PARTNER_KEY: &str = "identitaet.json";
const PARTNER_REVIEW: &str = "review.ortreview";

/// Legt den Übungspartner an: Schlüssel im eigenen Ordner, Identitätsdatei im Übungsordner.
fn create_partner(files_dir: &Path, review_id: &Uuid, texts: &Texts) -> Result<()> {
    let partner = Identity::generate(&texts.partner_name)?;
    let dir = partner_folder(files_dir, review_id);
    std::fs::create_dir_all(&dir)?;
    let key = json!({
        "actor_id": partner.actor_id, "name": partner.name, "secret": hex::encode(partner.secret_bytes()),
    });
    std::fs::write(dir.join(PARTNER_KEY), serde_json::to_string(&key)?)?;
    let name = texts.files.get("partner").map_or("partner.ortid", String::as_str);
    std::fs::write(folder(files_dir, review_id).join(name), identity_file(&partner.public())?)?;
    Ok(())
}

fn partner(files_dir: &Path, review_id: &Uuid) -> Option<Identity> {
    let text = std::fs::read_to_string(partner_folder(files_dir, review_id).join(PARTNER_KEY)).ok()?;
    let key: Value = serde_json::from_str(&text).ok()?;
    let actor = key["actor_id"].as_str().and_then(|id| Uuid::parse_str(id).ok())?;
    let secret = hex::decode(key["secret"].as_str()?).ok()?;
    Identity::from_secret(actor, key["name"].as_str()?, &secret).ok()
}

/// Was der Übungspartner getan hat.
#[derive(Clone, Debug, Serialize)]
pub struct PartnerAnswer {
    /// Die Rückgabe-Datei im Übungsordner.
    pub file: PathBuf,
    pub name: String,
    /// Neue Stimmen und neu ausgefüllte Quellen in dieser Antwort.
    pub votes: usize,
    pub sources: usize,
}

/// Legt das Übungsreview eines Moduls an: die Datei in `reviews_dir` als `<id>.ortreview`, die
/// Übungsdateien in `files_dir/<id>`. `me` leitet das Review. Eingerichtet wird nichts; das ist der
/// erste Schritt des Moduls. Scheitert etwas, bleibt nichts zurück.
pub fn start(
    reviews_dir: &Path,
    files_dir: &Path,
    me: &Identity,
    key: &str,
    variant: &str,
    lang: &str,
) -> Result<Started> {
    let lang = if lang == "en" { "en" } else { "de" };
    let (Some(content), Some(texts)) = (content(key), texts(key, lang)) else {
        return Err(Error::NotFound(tr!("Dieses Lernmodul gibt es nicht.")));
    };
    let Some(chosen) = texts.variants.iter().find(|v| v.key == variant) else {
        return Err(Error::Invalid(tr!("Diese Art, das Lernmodul zu machen, gibt es nicht.")));
    };
    if chosen.joins {
        return Err(Error::Invalid(tr!(
            "Als eingeladenes Mitglied legst du kein Review an: Das Lernmodul beginnt mit dem Paket der Leitung."
        )));
    }
    std::fs::create_dir_all(reviews_dir)?;
    let tmp = reviews_dir.join(format!("neu-{}.tmp", Uuid::new_v4()));
    let created = Review::create_with(&tmp, me.clone(), &texts.review_title, Some(content.template))
        .and_then(|review| review.id());
    let cleanup = |path: &Path| {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    };
    let id = match created {
        Ok(id) => id,
        Err(e) => {
            cleanup(&tmp);
            return Err(e);
        }
    };
    let path = reviews_dir.join(format!("{id}.ortreview"));
    std::fs::rename(&tmp, &path)?;
    cleanup(&tmp);
    let files = folder(files_dir, &id);
    let lesson = Lesson { key: key.into(), variant: variant.into(), lang: lang.into(), noted: BTreeSet::new() };
    let built = Review::open(&path, me.clone()).and_then(|review| {
        shorten(&review, &content, &texts.change_note)?;
        write_files(&files, &content, &texts.files)?;
        if variant == "alone" && !content.member_steps.is_empty() {
            create_partner(files_dir, &id, &texts)?;
        }
        review.set_lesson(&lesson)
    });
    if let Err(e) = built {
        cleanup(&path);
        let _ = std::fs::remove_dir_all(&files);
        let _ = std::fs::remove_dir_all(partner_folder(files_dir, &id));
        return Err(e);
    }
    Ok(Started { id, folder: files })
}

/// Kürzt die Vorlage für das Modul: ohne die Stationen, die es weglässt, und mit kleinerem Pilot. Das ist
/// eine neue Version des Ablaufs mit Begründung, wie die Leitung sie auch im Einrichtungsassistenten
/// veröffentlicht; der Methodentext nennt sie.
fn shorten(review: &Review, content: &Content, change_note: &str) -> Result<()> {
    if content.dropped.is_empty() && content.pilot.is_none() {
        return Ok(());
    }
    let mut template = review.workflow()?.template;
    template.stations.retain(|s| !content.dropped.contains(&s.key.as_str()));
    for station in template.stations.iter_mut().filter(|s| s.kind == "screening") {
        if let (Some(input), Some(size)) = (station.input.as_mut(), content.pilot) {
            if input.scope == "sample" {
                input.sample_size = Some(size);
            }
        }
    }
    review.publish_workflow(&serde_json::to_value(&template)?, change_note)?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------- Im Review

/// Ob die Station am Volltext entscheidet.
fn at_fulltext(stage: &StageView) -> bool {
    stage.reason_required || stage.station.as_deref() == Some("fulltext")
}

/// Die Referenz zu einem Eintrag: Entscheidung, Kürzel des Kriteriums und ein Satz dazu.
fn reference(study: &Study, fulltext: bool, lang: Lang) -> (&'static str, &'static str, String) {
    let include = if fulltext { study.include_fulltext } else { study.include };
    if include {
        let why = match fulltext {
            true => lang.t(
                "Der Volltext bestätigt Population und Intervention, und die Arbeit berichtet eigene Daten.",
                "The full text confirms population and intervention, and the paper reports its own data.",
            ),
            false => lang.t(
                "Population und Thema passen, und es ist eine Originalarbeit.",
                "Population and topic fit, and it is original research.",
            ),
        };
        return ("include", "", why.to_string());
    }
    // Wer nach Titel und Abstract passt und am Volltext scheitert, scheitert am Thema.
    let code = if study.include { "E2" } else { study.reason };
    let why = match code {
        "E1" => format!(
            "{} {}.",
            lang.t(
                "Untersucht wurde nicht die gesuchte Population, sondern:",
                "The participants were not the population sought but:"
            ),
            study.article.population
        ),
        "E3" => lang
            .t(
                "Die Arbeit ist ein Editorial und berichtet keine eigenen Daten.",
                "The paper is an editorial and reports no data of its own.",
            )
            .to_string(),
        "E4" => lang
            .t("Ein Studienprotokoll berichtet noch keine Daten.", "A study protocol does not report data yet.")
            .to_string(),
        _ => lang
            .t(
                "Im Methodenteil steht, dass die Intervention nicht stattfand; die Teilnehmenden bekamen nur Informationsblätter.",
                "The methods section says the intervention was not delivered; participants only received leaflets.",
            )
            .to_string(),
    };
    ("exclude", code, why)
}

impl Review {
    /// Kennzeichnung dieses Reviews als Übungsreview; `None` bei jedem anderen.
    pub fn lesson(&self) -> Result<Option<Lesson>> {
        let stored = self.store.meta(META_KEY)?.unwrap_or_default();
        Ok(serde_json::from_str::<Lesson>(&stored).ok().filter(|l| !l.key.is_empty() && content(&l.key).is_some()))
    }

    fn set_lesson(&self, lesson: &Lesson) -> Result<()> {
        self.store.set_meta(META_KEY, &serde_json::to_string(lesson)?)
    }

    /// Beendet das Lernmodul: Das Review bleibt, wie es ist, die Schritte verschwinden. Gemerkt wird, dass
    /// es beendet ist, damit [`Review::adopt_lesson`] es beim nächsten Paket nicht wieder beginnt.
    pub fn end_lesson(&self) -> Result<()> {
        self.store.set_meta(META_KEY, ENDED)
    }

    /// Beim eingeladenen Mitglied: Kennzeichnet ein Review, das mit dem Paket der Leitung kam, als
    /// Übungsreview des Moduls zu zweit und schreibt die Volltexte in den Übungsordner. Erkannt wird es an
    /// der Vorlage, an der eigenen Rolle und daran, dass jede DOI das Präfix des Moduls trägt. Gibt zurück,
    /// ob das Review dadurch zum Übungsreview wurde; bei jedem anderen Review geschieht nichts.
    pub fn adopt_lesson(&self, files_dir: &Path) -> Result<bool> {
        if self.store.meta(META_KEY)?.is_some_and(|stored| !stored.is_empty()) {
            return Ok(false);
        }
        let (Some(content), Some(texts)) = (content("scoping"), texts("scoping", i18n::current())) else {
            return Ok(false);
        };
        let state = self.state()?;
        let leads = state.role_of(&self.me.actor_id).is_none_or(|role| role == "owner");
        if leads || self.workflow()?.template.key != content.template {
            return Ok(false);
        }
        let records = self.records(None, true)?;
        let ours = records.iter().filter(|r| r.doi.starts_with(SCOPING_DOI)).count();
        let foreign = records.iter().any(|r| !r.doi.is_empty() && !r.doi.starts_with(SCOPING_DOI));
        if foreign || ours < SCOPING.len() {
            return Ok(false);
        }
        write_fulltexts(&folder(files_dir, &self.id()?), &content, &texts.files)?;
        let lang = if i18n::current() == "en" { "en" } else { "de" };
        self.set_lesson(&Lesson {
            key: "scoping".into(),
            variant: "member".into(),
            lang: lang.into(),
            noted: BTreeSet::new(),
        })?;
        Ok(true)
    }

    /// Der Übungspartner antwortet: Er liest das Paket, das die lernende Person für ihn gespeichert hat, in
    /// seine eigene Review-Datei, entscheidet in jeder offenen Stufe nach der Referenz (im Pilot weicht er
    /// einmal ab, danach bei jedem fünften Eintrag, am Volltext bei jedem vierten; im Formular trägt er bei
    /// jeder dritten Quelle eine andere Zahl ein) und schreibt seine Rückgabe in den Übungsordner. Einlesen
    /// muss die lernende Person sie selbst, wie von einer echten zweiten Person.
    pub fn partner_answer(&self, files_dir: &Path, package: &Path) -> Result<PartnerAnswer> {
        let (lesson, content) = self.lesson_or_refuse()?;
        let id = self.id()?;
        let (Some(partner), Some(texts)) = (partner(files_dir, &id), texts(&lesson.key, &lesson.lang)) else {
            return Err(Error::NotFound(tr!("Zu diesem Übungsreview gibt es keinen Übungspartner.")));
        };
        let bundle = sealed::read_file(package, &partner)?;
        if bundle.review_id != id {
            return Err(Error::Invalid(tr!("Dieses Paket gehört zu einem anderen Review.")));
        }
        let path = partner_folder(files_dir, &id).join(PARTNER_REVIEW);
        let theirs = if path.exists() {
            let theirs = Review::open(&path, partner.clone())?;
            merge(&theirs, &bundle)?;
            theirs
        } else {
            create_from_package(&path, partner.clone(), &bundle)?.0
        };
        let studies = content.studies();
        let lang = Lang::of(&lesson.lang);
        let (mut votes, mut sources) = (0, 0);
        for stage in theirs.detail()?.stages.iter().filter(|s| !s.closed) {
            if stage.form_id.is_some() {
                let done = |review: &Review| -> Result<usize> {
                    Ok(review.form_stage(&stage.id)?.rows.iter().filter(|r| r.mine == "completed").count())
                };
                let before = done(&theirs)?;
                if before == 0 {
                    invented::extract(&theirs, stage, &studies, usize::MAX, 3)?;
                }
                sources += done(&theirs)? - before;
            } else {
                let before = theirs.stage_detail(&stage.id)?.progress;
                let slip = match (stage.station.as_deref(), stage.reason_required) {
                    (Some("pilot_title_abstract"), _) => 7,
                    (_, true) => 4,
                    _ => 5,
                };
                invented::vote(&theirs, stage, &studies, before.total, slip, lang)?;
                votes += theirs.stage_detail(&stage.id)?.progress.done - before.done;
            }
        }
        let returns = theirs.sealed_returns()?;
        let Some(mine) = returns.iter().find(|file| file.actor_id == self.me.actor_id) else {
            return Err(Error::Invalid(tr!(
                "Der Übungspartner antwortet nur der Person, die das Übungsreview leitet."
            )));
        };
        let stem = texts.files.get("answer").map_or("answer", String::as_str);
        let out = folder(files_dir, &id);
        std::fs::create_dir_all(&out)?;
        let (mut n, mut name) = (1, format!("{stem}-1.ortvotes"));
        while out.join(&name).exists() {
            n += 1;
            name = format!("{stem}-{n}.ortvotes");
        }
        std::fs::write(out.join(&name), &mine.text)?;
        Ok(PartnerAnswer { file: out.join(&name), name, votes, sources })
    }

    fn lesson_or_refuse(&self) -> Result<(Lesson, Content)> {
        let lesson = self.lesson()?.ok_or_else(|| Error::Invalid(tr!("Dieses Review ist kein Übungsreview.")))?;
        let content = content(&lesson.key).ok_or_else(|| Error::NotFound(tr!("Dieses Lernmodul gibt es nicht.")))?;
        Ok((lesson, content))
    }

    fn lesson_facts(&self, lesson: &Lesson) -> Result<Facts> {
        let detail = self.detail()?;
        let mut stages = Vec::new();
        for stage in &detail.stages {
            let (mine_done, mine_total) = match stage.form_id {
                Some(_) => {
                    let rows = self.form_stage(&stage.id)?.rows;
                    let mine = rows.iter().filter(|r| !matches!(r.mine, "other" | "locked"));
                    (rows.iter().filter(|r| r.mine == "completed").count(), mine.count())
                }
                None => {
                    let progress = self.stage_detail(&stage.id)?.progress;
                    (progress.done, progress.total)
                }
            };
            let blind = stage.blind_active;
            let (returned, open) = match stage.form_id {
                Some(_) => {
                    let rows = self.form_stage(&stage.id)?.rows;
                    // Den Stand des Abgleichs gibt es erst nach dem Entblinden.
                    let status = |r: &crate::forms::FormRow| r.status.unwrap_or("open");
                    let waiting = rows.iter().filter(|r| matches!(status(r), "open" | "extracted")).count();
                    let differing = rows.iter().filter(|r| matches!(status(r), "conflict" | "incomplete")).count();
                    (!rows.is_empty() && waiting == 0, differing)
                }
                None => {
                    let votes = self.stage_state(&stage.id)?.votes;
                    let others = votes.keys().filter(|(_, actor)| *actor != self.me.actor_id).count();
                    let open = if blind { 0 } else { self.conflicts(&stage.id)?.len() };
                    (stage.n_records > 0 && others as i64 >= stage.n_records, open)
                }
            };
            stages.push(StageFact {
                id: stage.id,
                station: stage.station.clone().unwrap_or_default(),
                form: stage.form_id.is_some(),
                closed: stage.closed,
                mine_done,
                mine_total,
                blind,
                returned,
                open,
            });
        }
        let fulltexts = self.fulltext_overview()?;
        let state = self.state()?;
        let writes = |role: &str| crate::service::WRITE_ROLES.contains(&role);
        let partners =
            state.members.iter().filter(|(actor, m)| **actor != self.me.actor_id && writes(m.role.as_str())).count();
        // Dubletten entscheidet die Leitung; nur ihr Modul fragt danach.
        let leads = state.role_of(&self.me.actor_id).is_some_and(|role| crate::service::MANAGE_ROLES.contains(&role));
        let duplicates_open =
            if leads && lesson.key == "scoping" { self.duplicate_candidates()?.pairs.len() } else { 0 };
        Ok(Facts {
            criteria: detail.criteria.version > 0,
            searches: self.searches()?.len(),
            imports: detail.imports.len(),
            records: self.records(None, false)?.len(),
            forms: self.forms()?.forms.len(),
            fulltext_needed: fulltexts.needed,
            fulltext_settled: fulltexts.retrieved + fulltexts.unavailable,
            fulltext_folder: fulltexts.folder.is_some() && fulltexts.folder_found,
            partners,
            duplicates_open,
            stages,
            noted: lesson.noted.clone(),
        })
    }

    /// Das Lernmodul dieses Reviews mit dem Stand jedes Schritts; `None`, wenn es kein Übungsreview ist.
    /// Die Texte kommen in der Sprache der App, die Dateinamen in der Sprache, in der begonnen wurde.
    pub fn lesson_view(&self, files_dir: &Path) -> Result<Option<LessonView>> {
        let Some(lesson) = self.lesson()? else { return Ok(None) };
        let (Some(content), Some(shown), Some(begun)) =
            (content(&lesson.key), texts(&lesson.key, i18n::current()), texts(&lesson.key, &lesson.lang))
        else {
            return Ok(None);
        };
        let facts = self.lesson_facts(&lesson)?;
        let id = self.id()?;
        let has_partner = partner_folder(files_dir, &id).join(PARTNER_KEY).exists();
        let paragraphs = |text: &StepText| -> Vec<String> {
            let only = text.only.get(&lesson.variant).into_iter().flatten();
            text.text.iter().chain(only).map(|p| filled(p, &begun.files)).collect()
        };
        let steps: Vec<Step> = content
            .steps_for(&lesson.variant)
            .iter()
            .map(|def| {
                let text = shown.steps.get(def.id);
                let done = match &def.check {
                    Check::State(holds) => holds(&facts),
                    Check::Action(..) => facts.noted.contains(def.id),
                };
                Step {
                    id: def.id,
                    chapter: def.chapter,
                    title: text.map(|t| t.title.clone()).unwrap_or_default(),
                    text: text.map(&paragraphs).unwrap_or_default(),
                    why: text.map(|t| t.why.clone()).unwrap_or_default(),
                    done,
                    place: place(def.place, &facts),
                    handbook: if def.handbook.is_empty() { content.handbook } else { def.handbook },
                    guidance: (!def.guidance.is_empty()).then_some(def.guidance),
                    partner: has_partner && PARTNER_STEPS.contains(&def.id),
                }
            })
            .collect();
        let feedback = detail_feedback(&self.detail()?.stages, &facts);
        let optional: BTreeSet<&str> = shown.chapters.iter().filter(|c| c.optional).map(|c| c.id.as_str()).collect();
        let complete = steps.iter().filter(|s| !optional.contains(s.chapter)).all(|s| s.done);
        Ok(Some(LessonView {
            complete,
            partner: has_partner,
            key: lesson.key.clone(),
            variant: lesson.variant.clone(),
            title: shown.title,
            folder: folder(files_dir, &id).to_string_lossy().into_owned(),
            handbook: content.handbook,
            // Ein Kapitel ohne Schritte für diesen Weg (das eingeladene Mitglied sucht und importiert nicht)
            // erscheint nicht.
            chapters: shown
                .chapters
                .iter()
                .filter(|c| steps.iter().any(|s| s.chapter == c.id))
                .map(|c| Chapter { id: c.id.clone(), title: c.title.clone(), optional: c.optional })
                .collect(),
            current: steps.iter().find(|s| !s.done).map(|s| s.id),
            done: steps.iter().filter(|s| s.done).count(),
            total: steps.len(),
            steps,
            criteria_draft: (!facts.criteria && lesson.variant != "member")
                .then(|| criteria(&content, Lang::of(&lesson.lang))),
            feedback,
        }))
    }

    /// Merkt eine Handlung, die im Log keine Spur hinterlässt (`feedback`, `report`, `verify`): Der erste
    /// offene Schritt, der auf sie wartet und dessen Bedingung gilt, ist danach erledigt. Gibt zurück, ob
    /// sich etwas geändert hat. In einem Review, das kein Übungsreview ist, geschieht nichts.
    pub fn note_lesson(&self, action: &str) -> Result<bool> {
        let Some(mut lesson) = self.lesson()? else { return Ok(false) };
        let Some(content) = content(&lesson.key) else { return Ok(false) };
        let facts = self.lesson_facts(&lesson)?;
        let waiting = content.steps_for(&lesson.variant).iter().find(|def| match &def.check {
            Check::Action(name, holds) => *name == action && !facts.noted.contains(def.id) && holds(&facts),
            Check::State(_) => false,
        });
        let Some(def) = waiting else { return Ok(false) };
        lesson.noted.insert(def.id.to_string());
        self.set_lesson(&lesson)?;
        Ok(true)
    }

    /// Die eigenen Stimmen einer Screening-Runde gegen die Referenz des Moduls. Zeilen gibt es erst, wenn
    /// alle eigenen Stimmen abgegeben sind; fremde Stimmen kommen nie vor, auch nicht in einer
    /// entblindeten Runde.
    pub fn lesson_feedback(&self, stage_id: &Uuid) -> Result<Feedback> {
        let (lesson, content) = self.lesson_or_refuse()?;
        let detail = self.stage_detail(stage_id)?;
        if detail.stage.form_id.is_some() {
            return Err(Error::Invalid(tr!("Den Vergleich mit der Referenz gibt es nur zu Screening-Stufen.")));
        }
        let ready = detail.progress.total > 0 && detail.progress.done >= detail.progress.total;
        let mut out =
            Feedback { stage_id: *stage_id, stage: detail.stage.name.clone(), ready, agree: 0, rows: Vec::new() };
        if !ready {
            return Ok(out);
        }
        let lang = Lang::of(i18n::current());
        let fulltext = at_fulltext(&detail.stage);
        let studies = content.studies();
        let criteria = criteria(&content, Lang::of(&lesson.lang));
        let criterion = |code: &str| -> String {
            let items = criteria["items"].as_array().into_iter().flatten();
            let mut found = items.filter(|i| i["code"] == code).filter_map(|i| i["text"].as_str());
            found.next().unwrap_or_default().to_string()
        };
        let records: BTreeMap<String, _> =
            self.records(None, true)?.into_iter().map(|r| (r.id.to_string(), r)).collect();
        let stage = self.stage_state(stage_id)?;
        for ((record_id, actor), vote) in &stage.votes {
            if *actor != self.me.actor_id {
                continue;
            }
            let Some(record) = records.get(record_id) else { continue };
            let found = studies.iter().find(|s| s.doi.eq_ignore_ascii_case(&record.doi));
            let Some(study) = found.or_else(|| invented::find(&studies, &record.title)) else { continue };
            let (decision, code, why) = reference(study, fulltext, lang);
            let agrees = vote.decision == decision;
            out.agree += usize::from(agrees);
            out.rows.push(FeedbackRow {
                record_id: record.id,
                title: record.title.clone(),
                mine: vote.decision.clone(),
                reference: decision,
                agrees,
                code: code.to_string(),
                criterion: criterion(code),
                why,
            });
        }
        // Abweichungen zuerst, dann nach Titel.
        out.rows.sort_by(|a, b| (a.agrees, &a.title).cmp(&(b.agrees, &b.title)));
        Ok(out)
    }
}

fn place(at: Where, facts: &Facts) -> Place {
    let tab = |tab| Place { kind: "tab", tab: Some(tab), stage_id: None };
    match at {
        Where::Tab(name) => tab(name),
        Where::Station(station) => match facts.stage(station) {
            Some(s) => Place { kind: if s.form { "form" } else { "stage" }, tab: None, stage_id: Some(s.id) },
            None => tab("overview"),
        },
        Where::Feedback(station) => match facts.stage(station) {
            Some(s) => Place { kind: "feedback", tab: None, stage_id: Some(s.id) },
            None => tab("overview"),
        },
    }
}

/// Die Screening-Stufen, zu denen es den Vergleich mit der Referenz gibt.
fn detail_feedback(stages: &[StageView], facts: &Facts) -> Vec<FeedbackRef> {
    stages
        .iter()
        .filter(|s| s.form_id.is_none())
        .map(|s| FeedbackRef {
            stage_id: s.id,
            name: s.name.clone(),
            ready: facts.stages.iter().any(|f| f.id == s.id && f.mine_total > 0 && f.mine_done >= f.mine_total),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_step_has_its_texts_in_both_languages() {
        for key in KEYS {
            let content = content(key).expect("Inhalt");
            let (de, en) = (texts(key, "de").expect("deutsch"), texts(key, "en").expect("englisch"));
            assert_eq!(de.key, key);
            assert_eq!(en.key, key);
            assert_eq!(de.files.keys().collect::<Vec<_>>(), en.files.keys().collect::<Vec<_>>(), "{key}: Dateien");
            assert_eq!(
                de.variants.iter().map(|v| &v.key).collect::<Vec<_>>(),
                en.variants.iter().map(|v| &v.key).collect::<Vec<_>>(),
                "{key}: Varianten"
            );
            for t in [&de, &en] {
                let chapters: Vec<&str> = t.chapters.iter().map(|c| c.id.as_str()).collect();
                let ids: BTreeSet<&str> = content.all_steps().map(|s| s.id).collect();
                assert_eq!(ids.len(), content.all_steps().count(), "{key}: Schritt doppelt");
                for def in content.all_steps() {
                    let step = t.steps.get(def.id).unwrap_or_else(|| panic!("{key}: Text zu {} fehlt", def.id));
                    assert!(!step.title.is_empty() && !step.text.is_empty() && !step.why.is_empty(), "{}", def.id);
                    assert!(chapters.contains(&def.chapter), "{key}: Kapitel {} fehlt", def.chapter);
                    for variant in step.only.keys() {
                        assert!(t.variants.iter().any(|v| &v.key == variant), "{key}/{}: Variante {variant}", def.id);
                    }
                    for paragraph in step.text.iter().chain(step.only.values().flatten()) {
                        let rest = filled(paragraph, &t.files);
                        assert!(!rest.contains('{'), "{key}/{}: unbekannter Platzhalter in „{rest}“", def.id);
                    }
                }
                assert_eq!(t.steps.len(), content.all_steps().count(), "{key}: Text ohne Schritt");
                assert!(t.chapters.iter().any(|c| !c.optional), "{key}: nur Vertiefung");
            }
        }
    }

    #[test]
    fn every_step_points_to_a_guideline_entry_of_its_template() {
        for key in KEYS {
            let content = content(key).expect("Inhalt");
            let guideline = crate::guidance::guideline(content.template).expect("Leitlinie");
            for def in content.all_steps().filter(|d| !d.guidance.is_empty()) {
                assert!(guideline.entries.iter().any(|e| e.id == def.guidance), "{key}/{}: {}", def.id, def.guidance);
            }
        }
    }

    #[test]
    fn the_quick_review_has_the_planned_mix_of_records() {
        let studies = content("quick").expect("Inhalt").studies();
        assert_eq!(studies.len(), 12);
        assert_eq!(studies.iter().filter(|s| s.include).count(), 4);
        assert_eq!(studies.iter().filter(|s| s.include_fulltext).count(), 3);
        assert!(studies.iter().all(|s| s.doi.starts_with("10.5555/lern1.")));
        let names: BTreeSet<String> = studies.iter().map(pdf_name).collect();
        assert_eq!(names.len(), 12, "Dateinamen der Volltexte sind eindeutig");
    }

    #[test]
    fn the_scoping_review_has_the_planned_mix_of_records() {
        let studies = content("scoping").expect("Inhalt").studies();
        assert_eq!(studies.len(), 24);
        assert_eq!(studies.iter().filter(|s| s.include).count(), 7);
        assert_eq!(studies.iter().filter(|s| s.include_fulltext).count(), 5);
        for (reason, n) in [("E1", 7), ("E3", 5), ("E4", 5)] {
            assert_eq!(studies.iter().filter(|s| !s.include && s.reason == reason).count(), n, "{reason}");
        }
        assert!(studies.iter().all(|s| s.doi.starts_with(SCOPING_DOI)));
        let names: BTreeSet<String> = studies.iter().map(pdf_name).collect();
        assert_eq!(names.len(), 24, "Dateinamen der Volltexte sind eindeutig");
        let titles: BTreeSet<&str> = studies.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles.len(), 24, "Titel sind eindeutig");
    }
}
