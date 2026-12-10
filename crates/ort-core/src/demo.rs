//! Beispiel-Reviews zum Ausprobieren der App, in verschiedenen Ständen. Alles läuft über den echten
//! Kern: Die eigene Person leitet, erfundene Teammitglieder haben eigene Dateien, bekommen Pakete und
//! schicken Rückmeldungen. Ihre Schlüssel werden danach verworfen; ihre Stimmen bleiben gültig, weil
//! der öffentliche Schlüssel im Log steht.
//!
//! Die Einträge sind erfunden (DOI-Präfix 10.5555 ist für Tests reserviert). Titel, Kriterien und
//! Notizen gibt es auf Deutsch und Englisch; das ist Inhalt, wie ihn sonst die Leitung eintippt, und
//! geht deshalb nicht über die Kataloge. Die Vorlage ist immer `jbi_scoping`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::error::{Error, Result};
use crate::exchange::{create_from_package, export_package, export_return, merge};
use crate::fulltext::Assign;
use crate::retractions::{DoiAnswer, Update};
use crate::service::{ImportSource, PairDecision, StageView};
use crate::{Identity, Review};

/// Die Beispiele in der Reihenfolge, in der die App sie anbietet.
pub const KEYS: [&str; 6] = ["setup", "screening", "pilot", "fulltext", "finished", "team"];

/// Ein Beispiel für die Auswahl in der App.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Demo {
    pub key: &'static str,
    pub title: String,
    pub description: String,
}

/// Deutsch oder Englisch; jede andere Sprache bekommt die deutschen Inhalte.
#[derive(Clone, Copy)]
struct Lang(bool);

impl Lang {
    fn of(code: &str) -> Lang {
        Lang(code == "en")
    }

    fn t(self, de: &'static str, en: &'static str) -> &'static str {
        if self.0 {
            en
        } else {
            de
        }
    }
}

/// Thema eines Beispiels: woraus Titel, Kriterien, Suche und Einträge entstehen.
struct Topic {
    slug: &'static str,
    title: (&'static str, &'static str),
    population: (&'static str, &'static str),
    concept: (&'static str, &'static str),
    context: (&'static str, &'static str),
    wrong_population: (&'static str, &'static str),
    wrong_concept: (&'static str, &'static str),
    query: &'static str,
    keywords: &'static str,
    interventions: [&'static str; 8],
    /// Population und ob sie zu den Kriterien passt.
    populations: [(&'static str, bool); 5],
    outcome: &'static str,
    setting: &'static str,
    journals: [&'static str; 3],
    /// Begriffsverzeichnis des Beispiels; das erste Schlagwort nennt den ersten Begriff.
    terms: &'static [DemoTerm],
}

/// Ein Begriff des Beispiels: Name und Definition je Sprache, Synonyme englisch wie die erfundenen
/// Einträge, Oberbegriff als Stelle in der Liste.
struct DemoTerm {
    name: (&'static str, &'static str),
    synonyms: &'static [&'static str],
    definition: (&'static str, &'static str),
    broader: Option<usize>,
}

const fn term(
    name: (&'static str, &'static str),
    synonyms: &'static [&'static str],
    definition: (&'static str, &'static str),
    broader: Option<usize>,
) -> DemoTerm {
    DemoTerm { name, synonyms, definition, broader }
}

const BACK_PAIN: Topic = Topic {
    slug: "back",
    title: ("Bewegungsprogramme bei Rückenschmerz", "Exercise programmes for low back pain"),
    population: ("Erwachsene mit chronischem Rückenschmerz", "Adults with chronic low back pain"),
    concept: ("Angeleitetes Bewegungsprogramm", "Supervised exercise programme"),
    context: ("Ambulante Versorgung", "Outpatient care"),
    wrong_population: ("Falsche Population", "Wrong population"),
    wrong_concept: ("Kein Bewegungsprogramm", "No exercise programme"),
    query: "(\"low back pain\"[tiab] OR \"Low Back Pain\"[mh]) AND (exercise[tiab] OR training[tiab] OR physiotherapy[tiab])",
    keywords: "low back pain, exercise, training",
    interventions: [
        "pilates programme",
        "core stability training",
        "aquatic exercise programme",
        "yoga course",
        "motor control exercise",
        "walking programme",
        "back school",
        "resistance training",
    ],
    populations: [
        ("adults with chronic low back pain", true),
        ("office workers with chronic low back pain", true),
        ("older adults with chronic low back pain", true),
        ("patients with acute neck pain", false),
        ("healthy volunteers", false),
    ],
    outcome: "pain intensity and disability (Oswestry Disability Index)",
    setting: "outpatient physiotherapy practices",
    journals: ["Journal of Back Rehabilitation", "Musculoskeletal Care Reports", "Physiotherapy Evidence"],
    terms: &[
        term(("Rückenschmerz", "Low back pain"), &["low back pain", "lumbago", "back pain"], ("Schmerz zwischen Rippenbogen und Gesäßfalte; chronisch ab zwölf Wochen.", "Pain between the costal margin and the gluteal fold; chronic after twelve weeks."), None),
        term(("Bewegungsprogramm", "Exercise programme"), &["exercise", "exercise programme*", "training"], ("Geplante, wiederholte körperliche Übungen unter Anleitung, mindestens vier Wochen.", "Planned, repeated physical exercise under supervision, at least four weeks."), None),
        term(("Pilates", "Pilates"), &["pilates"], ("Übungen zur Kräftigung der Rumpfmuskulatur nach Joseph Pilates.", "Exercises strengthening the trunk muscles after Joseph Pilates."), Some(1)),
        term(("Yoga", "Yoga"), &["yoga"], ("Körperübungen mit Atem- und Entspannungsteil.", "Postures combined with breathing and relaxation."), Some(1)),
    ],
};

const MIGRAINE: Topic = Topic {
    slug: "mig",
    title: ("Digitale Interventionen bei Migräne", "Digital interventions for migraine"),
    population: ("Menschen mit Migräne, alle Altersgruppen", "People with migraine, all age groups"),
    concept: ("Digitale Intervention, z. B. App oder Telemedizin", "Digital intervention, e.g. app or telemedicine"),
    context: ("Alle Versorgungsbereiche", "All care settings"),
    wrong_population: ("Falsche Population", "Wrong population"),
    wrong_concept: ("Keine digitale Intervention", "No digital intervention"),
    query: "(migraine[tiab] OR \"Migraine Disorders\"[mh]) AND (app[tiab] OR telemedicine[tiab] OR digital[tiab])",
    keywords: "migraine, app, telemedicine, digital",
    interventions: [
        "smartphone app",
        "web-based cognitive behavioural therapy",
        "wearable biofeedback device",
        "telemedicine consultation",
        "headache diary app",
        "virtual reality relaxation programme",
        "text message reminder service",
        "chatbot-guided self-management programme",
    ],
    populations: [
        ("adults with episodic migraine", true),
        ("adolescents with migraine", true),
        ("adults with chronic migraine", true),
        ("patients with tension-type headache", false),
        ("healthy volunteers", false),
    ],
    outcome: "monthly headache days and acute medication use",
    setting: "specialised headache centres",
    journals: ["Cephalalgia Digital", "Journal of Headache Research", "Digital Health Reports"],
    terms: &[
        term(
            ("Migräne", "Migraine"),
            &["migraine", "migraine disorders"],
            (
                "Primärer Kopfschmerz nach ICHD-3, mit oder ohne Aura.",
                "Primary headache according to ICHD-3, with or without aura.",
            ),
            None,
        ),
        term(
            ("Digitale Intervention", "Digital intervention"),
            &["app", "digital", "digital intervention*", "smartphone app*"],
            (
                "Maßnahme, die Patientinnen und Patienten selbst über ein digitales Gerät nutzen.",
                "Intervention that patients use themselves on a digital device.",
            ),
            None,
        ),
        term(
            ("Telemedizin", "Telemedicine"),
            &["telemedicine", "telehealth"],
            (
                "Versorgung über Distanz mit Video, Telefon oder Nachrichten.",
                "Care at a distance by video, telephone or messages.",
            ),
            Some(1),
        ),
    ],
};

const TRIAGE: Topic = Topic {
    slug: "ed",
    title: ("KI-gestützte Triage in der Notaufnahme", "AI-supported triage in the emergency department"),
    population: ("Patientinnen und Patienten in der Notaufnahme", "Patients presenting to the emergency department"),
    concept: ("KI-System schätzt die Dringlichkeit ein", "AI system estimates urgency"),
    context: ("Notaufnahme im Krankenhaus", "Hospital emergency department"),
    wrong_population: ("Kein Notaufnahme-Setting", "Not an emergency department setting"),
    wrong_concept: ("Kein KI-System zur Triage", "No AI system for triage"),
    query: "(triage[tiab] OR \"Triage\"[mh]) AND (\"machine learning\"[tiab] OR \"artificial intelligence\"[tiab]) AND emergency[tiab]",
    keywords: "triage, emergency department, machine learning",
    interventions: [
        "gradient boosting triage model",
        "deep neural network triage tool",
        "logistic regression risk score",
        "large language model triage assistant",
        "random forest admission model",
        "natural language processing of triage notes",
        "decision support dashboard",
        "automated early warning score",
    ],
    populations: [
        ("adults presenting to an urban emergency department", true),
        ("children presenting to a paediatric emergency department", true),
        ("patients of three tertiary emergency departments", true),
        ("patients of prehospital ambulance services", false),
        ("simulated patient cases", false),
    ],
    outcome: "agreement with nurse triage and prediction of critical care need",
    setting: "hospital emergency departments",
    journals: ["Emergency Medicine AI", "Journal of Acute Care Informatics", "Triage Research"],
    terms: &[
        term(("Triage", "Triage"), &["triage"], ("Einstufung nach Dringlichkeit beim ersten Kontakt.", "Ranking by urgency at first contact."), None),
        term(("Notaufnahme", "Emergency department"), &["emergency department", "emergency room"], ("Abteilung eines Krankenhauses für ungeplante Akutbehandlung.", "Hospital department for unplanned acute care."), None),
        term(("Maschinelles Lernen", "Machine learning"), &["machine learning"], ("Verfahren, die Regeln aus Daten lernen statt sie vorzugeben.", "Methods that learn rules from data instead of being given them."), None),
        term(("Deep Learning", "Deep learning"), &["deep learning", "neural network*"], ("Maschinelles Lernen mit mehrschichtigen neuronalen Netzen.", "Machine learning with multi-layer neural networks."), Some(2)),
    ],
};

const TELECARE: Topic = Topic {
    slug: "tele",
    title: ("Telemedizin in der Pflege", "Telemedicine in nursing care"),
    population: ("Pflegebedürftige ältere Menschen", "Older people in need of care"),
    concept: ("Telemedizinische Anwendung", "Telemedicine application"),
    context: ("Pflegeheim oder häusliche Pflege", "Nursing home or home care"),
    wrong_population: ("Falsche Population", "Wrong population"),
    wrong_concept: ("Keine telemedizinische Anwendung", "No telemedicine application"),
    query: "(telemedicine[tiab] OR telehealth[tiab] OR \"Telemedicine\"[mh]) AND (\"nursing home\"[tiab] OR \"home care\"[tiab])",
    keywords: "telemedicine, nursing home, home care",
    interventions: [
        "video consultation service",
        "remote wound assessment",
        "telemonitoring of vital signs",
        "tele-pharmacy medication review",
        "remote dementia consultation",
        "tablet-based physician rounds",
        "sensor-based fall detection",
        "out-of-hours telehealth hotline",
    ],
    populations: [
        ("nursing home residents", true),
        ("older adults receiving home care", true),
        ("residents with dementia in long-term care", true),
        ("hospital inpatients", false),
        ("nursing students", false),
    ],
    outcome: "hospital transfers and unplanned physician visits",
    setting: "long-term care facilities",
    journals: ["Journal of Telecare", "Geriatric Nursing Technology", "Long-Term Care Research"],
    terms: &[
        term(("Telemedizin", "Telemedicine"), &["telemedicine", "telecare", "telehealth"], ("Versorgung über Distanz mit Video, Telefon oder Sensoren.", "Care at a distance by video, telephone or sensors."), None),
        term(("Pflegeheim", "Nursing home"), &["nursing home*", "care home*"], ("Stationäre Einrichtung der Langzeitpflege.", "Residential long-term care facility."), None),
        term(("Häusliche Pflege", "Home care"), &["home care", "home nursing"], ("Pflege in der eigenen Wohnung durch einen Dienst.", "Care in one's own home by a service."), None),
    ],
};

const TEAM: Topic = Topic {
    slug: "sleep",
    title: ("Zum gemeinsamen Ausprobieren: Schlaf-Apps", "For trying out together: sleep apps"),
    population: ("Erwachsene mit Schlafstörungen", "Adults with insomnia"),
    concept: ("App-gestützte Intervention", "App-based intervention"),
    context: ("Alltag, ohne Klinik", "Everyday life, outside hospital"),
    wrong_population: ("Falsche Population", "Wrong population"),
    wrong_concept: ("Keine App-gestützte Intervention", "No app-based intervention"),
    query: "(insomnia[tiab] OR \"Sleep Initiation and Maintenance Disorders\"[mh]) AND (app[tiab] OR smartphone[tiab] OR digital[tiab])",
    keywords: "insomnia, sleep, app",
    interventions: [
        "digital cognitive behavioural therapy for insomnia",
        "sleep diary app",
        "mindfulness app",
        "wearable sleep tracker with coaching",
        "relaxation audio programme",
        "sleep restriction app",
        "blue light reminder app",
        "chatbot sleep coach",
    ],
    populations: [
        ("adults with chronic insomnia", true),
        ("shift workers with insomnia", true),
        ("older adults with insomnia", true),
        ("children with sleep apnoea", false),
        ("healthy volunteers", false),
    ],
    outcome: "insomnia severity (ISI) and sleep efficiency",
    setting: "participants' homes",
    journals: ["Sleep Technology", "Journal of Digital Sleep Medicine", "Behavioural Sleep Reports"],
    terms: &[
        term(("Insomnie", "Insomnia"), &["insomnia", "sleeplessness"], ("Ein- oder Durchschlafstörung an mindestens drei Nächten pro Woche über drei Monate.", "Difficulty falling or staying asleep on at least three nights a week for three months."), Some(1)),
        term(("Schlaf", "Sleep"), &["sleep"], ("Schlaf und seine Störungen im Allgemeinen.", "Sleep and its disorders in general."), None),
        term(("App", "App"), &["app", "mobile app*", "smartphone app*"], ("Anwendung auf einem Mobiltelefon, die Nutzende selbst bedienen.", "Application on a mobile phone that users operate themselves."), None),
    ],
};

const DIABETES: Topic = Topic {
    slug: "dm",
    title: ("Pilot: Volltext-Screening und Charting", "Pilot: full-text screening and charting"),
    population: ("Erwachsene mit Typ-2-Diabetes", "Adults with type 2 diabetes"),
    concept: ("Digitale Bewegungsförderung", "Digital physical activity promotion"),
    context: ("Primärversorgung und Alltag", "Primary care and everyday life"),
    wrong_population: ("Falsche Population", "Wrong population"),
    wrong_concept: ("Keine digitale Bewegungsförderung", "No digital physical activity promotion"),
    query: "(\"type 2 diabetes\"[tiab] OR \"Diabetes Mellitus, Type 2\"[mh]) AND (\"physical activity\"[tiab] OR exercise[tiab]) AND (app[tiab] OR digital[tiab] OR wearable[tiab])",
    keywords: "type 2 diabetes, physical activity, app",
    interventions: [
        "step counter app with feedback",
        "wearable activity tracker with coaching",
        "video-based home exercise programme",
        "text message activity prompts",
        "gamified walking app",
        "online group exercise class",
        "smartwatch activity reminders",
        "telephone-supported web programme",
    ],
    populations: [
        ("adults with type 2 diabetes", true),
        ("older adults with type 2 diabetes", true),
        ("adults with newly diagnosed type 2 diabetes", true),
        ("adults with type 1 diabetes", false),
        ("pregnant women with gestational diabetes", false),
    ],
    outcome: "daily step count and HbA1c",
    setting: "general practices",
    journals: ["Diabetes and Digital Health", "Journal of Physical Activity in Primary Care", "Lifestyle Medicine Reports"],
    terms: &[
        term(("Typ-2-Diabetes", "Type 2 diabetes"), &["type 2 diabetes", "T2DM", "diabetes mellitus, type 2"], ("Diabetes mit Insulinresistenz und relativem Insulinmangel.", "Diabetes with insulin resistance and relative insulin deficiency."), None),
        term(("Körperliche Aktivität", "Physical activity"), &["physical activity", "exercise", "step count"], ("Jede Bewegung, die den Energieverbrauch über den Ruhewert hebt.", "Any movement that raises energy expenditure above resting level."), None),
        term(("App", "App"), &["app", "mobile app*", "smartphone app*"], ("Anwendung auf einem Mobiltelefon, die Nutzende selbst bedienen.", "Application on a mobile phone that users operate themselves."), None),
        term(("Wearable", "Wearable"), &["wearable*", "activity tracker*", "smartwatch*"], ("Am Körper getragenes Gerät, das Bewegung misst.", "Device worn on the body that measures movement."), Some(2)),
    ],
};

fn topic(key: &str) -> Option<&'static Topic> {
    Some(match key {
        "setup" => &BACK_PAIN,
        "screening" => &MIGRAINE,
        "pilot" => &DIABETES,
        "fulltext" => &TRIAGE,
        "finished" => &TELECARE,
        "team" => &TEAM,
        _ => return None,
    })
}

fn describe(key: &str, lang: Lang) -> &'static str {
    match key {
        "setup" => lang.t(
            "Frisch eingerichtet: Kriterien, zwei Suchen und der Import stehen, mögliche Dubletten warten auf eine Entscheidung. Noch keine Runde geöffnet.",
            "Freshly set up: criteria, two searches and the import are in place, possible duplicates await a decision. No round opened yet.",
        ),
        "screening" => lang.t(
            "Screening läuft: Der Pilot ist abgeschlossen, die Runde Titel/Abstract ist teils bearbeitet. Es gibt Konflikte zu klären und Einträge, die noch eine Stimme brauchen.",
            "Screening in progress: the pilot is closed, the title/abstract round is partly done. There are conflicts to resolve and records that still need a vote.",
        ),
        "pilot" => lang.t(
            "Zum Üben an Volltexten: Titel/Abstract ist abgeschlossen, die Volltexte liegen als mehrseitige PDFs bereit. Die Runde Volltext-Screening ist offen, eine erfundene Person hat schon abgestimmt; du gibst die zweite Stimme und gehst dann selbst weiter bis zum Charting.",
            "For practising on full texts: title/abstract is closed, the full texts are ready as multi-page PDFs. The full-text screening round is open and an invented person has already voted; you cast the second vote and then go on yourself up to charting.",
        ),
        "fulltext" => lang.t(
            "Volltext und Extraktion: Beide Screening-Stationen sind abgeschlossen, die Volltexte liegen als PDF in einem Ordner, das Formular ist bestätigt und die Extraktion halb fertig.",
            "Full text and extraction: both screening stations are closed, the full texts are PDFs in a folder, the form is confirmed and the extraction is half done.",
        ),
        "finished" => lang.t(
            "Abgeschlossen: Alle Stationen sind durchlaufen, das Protokoll ist registriert. Flussdiagramm, Tabelle der Quellen und Methodentext sind vollständig.",
            "Finished: all stations are complete and the protocol is registered. Flow diagram, table of sources and methods text are complete.",
        ),
        _ => lang.t(
            "Zum Zusammenarbeiten: Die Runde Titel/Abstract ist offen und verblindet, eine erfundene Person hat schon alles abgestimmt. Nimm eine echte Person über ihre Identitätsdatei ins Team auf, schick ihr ein Paket und lies ihre Rückgabe ein.",
            "For working together: the title/abstract round is open and blind, an invented person has already voted on everything. Add a real person to the team with their identity file, send them a package and read in their return file.",
        ),
    }
}

/// Die Beispiele mit Titel und Beschreibung in der genannten Sprache.
pub fn list(lang: &str) -> Vec<Demo> {
    let lang = Lang::of(lang);
    KEYS.iter()
        .filter_map(|key| {
            let topic = topic(key)?;
            Some(Demo { key, title: title(topic, lang), description: describe(key, lang).to_string() })
        })
        .collect()
}

fn title(topic: &Topic, lang: Lang) -> String {
    format!("{} {}", lang.t("Beispiel:", "Example:"), lang.t(topic.title.0, topic.title.1))
}

/// Erfundener Eintrag mit der „richtigen“ Entscheidung, damit die Stimmen des Teams zusammenpassen.
struct Study {
    ris: String,
    title: String,
    /// Passt nach Titel und Abstract.
    include: bool,
    /// Passt auch am Volltext.
    include_fulltext: bool,
    /// Kürzel des Ausschlusskriteriums, falls er nicht passt.
    reason: &'static str,
    /// Werte für das Charting-Formular, nach Feldschlüssel.
    values: BTreeMap<&'static str, Value>,
    /// Woraus der Volltext entsteht.
    article: Article,
}

/// Was im erzeugten Volltext steht; dieselben Angaben wie in den Werten für das Formular.
struct Article {
    intervention: &'static str,
    population: &'static str,
    design: &'static str,
    country: &'static str,
    sample: usize,
    weeks: usize,
    year: usize,
    journal: &'static str,
    outcome: &'static str,
    setting: &'static str,
}

const DESIGNS: [(&str, &str, bool); 6] = [
    ("A randomised controlled trial", "randomised controlled trial", true),
    ("A prospective cohort study", "cohort study", true),
    ("A qualitative interview study", "qualitative study", true),
    ("A pilot feasibility study", "feasibility study", true),
    ("An editorial commentary", "editorial", false),
    ("A study protocol", "protocol", false),
];
const AUTHORS: [&str; 12] = [
    "Müller",
    "Nguyen",
    "Okafor",
    "Rossi",
    "Kowalski",
    "Haddad",
    "Johansson",
    "Tanaka",
    "García",
    "Novak",
    "Chen",
    "Silva",
];
const COUNTRIES: [&str; 6] = ["Germany", "Canada", "Australia", "Netherlands", "Japan", "Brazil"];

/// `n` verschiedene Einträge zu einem Thema. Jede Kombination aus Intervention, Population und Design
/// kommt höchstens einmal vor, also sind die Titel eindeutig. Ohne Zufall: Jeder Lauf ergibt dasselbe.
fn studies(topic: &Topic, n: usize) -> Vec<Study> {
    (0..n.min(240))
        .map(|i| {
            let combo = (i * 77 + 13) % 240;
            let intervention = topic.interventions[combo % 8];
            let (population, population_fits) = topic.populations[(combo / 8) % 5];
            let (design, kind, design_fits) = DESIGNS[combo / 40];
            let year = 2015 + (i * 7) % 11;
            let weeks = [8, 12, 24, 52][i % 4];
            let sample = 24 + (i * 37) % 400;
            let country = COUNTRIES[i % COUNTRIES.len()];
            let title = format!("{}{} for {population}: a {kind}", intervention[..1].to_uppercase(), &intervention[1..]);
            let abstract_text = if i % 13 == 5 {
                String::new()
            } else if design_fits {
                format!(
                    "{design} evaluating a {intervention} in {population} ({country}, n = {sample}). Outcomes were {} over {weeks} weeks. The study was conducted in {}.",
                    topic.outcome, topic.setting
                )
            } else {
                format!("{design} on the use of a {intervention} in {population}. No original data are reported.")
            };
            let mut ris = String::from("TY  - JOUR\n");
            for a in 0..1 + i % 3 {
                let initial = (b'A' + ((i * 5 + a * 3) % 20) as u8) as char;
                ris += &format!("AU  - {}, {initial}.\n", AUTHORS[(i * 5 + a * 7) % AUTHORS.len()]);
            }
            ris += &format!("TI  - {title}\nAB  - {abstract_text}\nPY  - {year}\nJO  - {}\n", topic.journals[i % 3]);
            ris += &format!("DO  - 10.5555/{}.{year}.{}\nKW  - {kind}\nER  - \n\n", topic.slug, 1000 + i);
            let include = population_fits && design_fits;
            let reason = match (population_fits, kind) {
                (false, _) => "E1",
                (_, "protocol") => "E4",
                (_, "editorial") => "E3",
                // Erst am Volltext zeigt sich, dass die Intervention nicht zum Concept passt.
                _ => "E2",
            };
            let values = BTreeMap::from([
                ("country", json!(country)),
                ("aim", json!(format!("To evaluate a {intervention} in {population}."))),
                ("design", json!(kind)),
                ("population", json!(population)),
                ("sample_size", json!(sample)),
                ("concept", json!(intervention)),
                ("context", json!(topic.setting)),
                ("key_findings", json!(format!("Improvement in {} after {weeks} weeks.", topic.outcome))),
            ]);
            let article = Article {
                intervention,
                population,
                design,
                country,
                sample,
                weeks,
                year,
                journal: topic.journals[i % 3],
                outcome: topic.outcome,
                setting: topic.setting,
            };
            Study { ris, title, include, include_fulltext: include && i % 4 != 1, reason, values, article }
        })
        .collect()
}

/// Text eines erfundenen Artikels: Abstract, Methoden, Ergebnisse, Diskussion. Was ins Charting-Formular
/// gehört (Land, Design, Population, Stichprobe, Intervention, Setting, Ziel, Befund), steht darin wörtlich.
/// Passt die Quelle erst am Volltext nicht, sagt der Methodenteil warum. Jede Zeile: (Schriftgröße, fett, Text).
fn article_lines(study: &Study, authors: &str, doi: &str) -> Vec<(u8, bool, String)> {
    let a = &study.article;
    let completed = a.sample - a.sample / 9;
    let aim = study.values.get("aim").and_then(Value::as_str).unwrap_or_default();
    let finding = study.values.get("key_findings").and_then(Value::as_str).unwrap_or_default();
    let mut out: Vec<(u8, bool, String)> = Vec::new();
    let mut para = |size: u8, bold: bool, text: &str| {
        for line in wrap(text, if size > 12 { 60 } else { 88 }) {
            out.push((size, bold, line));
        }
        out.push((11, false, String::new()));
    };
    para(9, false, &format!("{} ({}) - doi:{doi}", a.journal, a.year));
    para(16, true, &study.title);
    para(11, false, authors);
    para(12, true, "Abstract");
    para(
        11,
        false,
        &format!(
            "Background: {} are a growing group in {}. Methods: {} in {} (n = {}). Results: {} Conclusions: The {} was acceptable and feasible.",
            capitalise(a.population), a.setting, a.design, a.country, a.sample, finding, a.intervention
        ),
    );
    para(12, true, "1 Introduction");
    para(
        11,
        false,
        &format!(
            "Digital and remote approaches may help {} in {}. Evidence on the {} is limited. Aim: {aim}",
            a.population, a.setting, a.intervention
        ),
    );
    para(12, true, "2 Methods");
    para(11, true, "Design and setting");
    para(
        11,
        false,
        &format!(
            "{} was conducted in {} {} in {} between {} and {}.",
            a.design,
            3 + a.sample % 9,
            a.setting,
            a.country,
            a.year - 2,
            a.year - 1
        ),
    );
    para(11, true, "Participants");
    para(
        11,
        false,
        &format!("We recruited {} {}. Participants were eligible if they were 18 years or older and gave written informed consent.", a.sample, a.population),
    );
    para(11, true, "Intervention");
    if study.include && !study.include_fulltext {
        para(
            11,
            false,
            &format!(
                "The study was planned to test a {}. Because of technical problems the digital component was dropped before recruitment; participants received printed information leaflets and usual care only. No {} was delivered.",
                a.intervention, a.intervention
            ),
        );
    } else {
        para(
            11,
            false,
            &format!(
                "Participants used a {} for {} weeks. Staff contacted them once a month to answer questions.",
                a.intervention, a.weeks
            ),
        );
    }
    para(11, true, "Outcomes");
    para(
        11,
        false,
        &format!("The primary outcomes were {}, measured at baseline and after {} weeks.", a.outcome, a.weeks),
    );
    para(12, true, "3 Results");
    para(
        11,
        false,
        &format!(
            "Of {} participants, {completed} completed the follow-up ({}%). {finding} Adherence was high: participants used the intervention on {} of 7 days per week on average.",
            a.sample, completed * 100 / a.sample.max(1), 3 + a.weeks % 4
        ),
    );
    para(
        11,
        false,
        &format!(
            "Table 1. Participants by group: intervention {} and control {}.",
            a.sample / 2,
            a.sample - a.sample / 2
        ),
    );
    para(12, true, "4 Discussion");
    para(
        11,
        false,
        &format!(
            "This {} adds to the evidence on digital support for {}. Limitations include the follow-up of only {} weeks, self-reported outcomes and a single country ({}).",
            a.design.to_lowercase().trim_start_matches("a ").trim_start_matches("an "), a.population, a.weeks, a.country
        ),
    );
    para(9, false, "Funding: none. This document is invented demo content of Lamella and describes no real study.");
    out
}

fn capitalise(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// Bricht Text an Wortgrenzen auf höchstens `width` Zeichen um.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("eine Zeile");
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            lines.push(word.to_string());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines
}

/// Kleine gültige PDF mit Textebene, so viele Seiten wie nötig. Die DOI steht in den Metadaten, wie Verlage
/// sie eintragen. Text in WinAnsi (Latin-1); was darin fehlt, wird `?`.
fn pdf(title: &str, doi: &str, lines: &[(u8, bool, String)]) -> Vec<u8> {
    let latin = |text: &str| -> Vec<u8> {
        let mut out = Vec::new();
        for c in text.chars() {
            match c {
                '(' | ')' | '\\' => out.extend([b'\\', c as u8]),
                c if (c as u32) < 256 && !c.is_control() => out.push(c as u32 as u8),
                '\u{2013}' | '\u{2014}' => out.push(b'-'),
                _ => out.push(b'?'),
            }
        }
        out
    };
    // Seiten füllen: oben 790, unten 60 pt.
    let mut pages: Vec<Vec<u8>> = Vec::new();
    let mut stream: Vec<u8> = Vec::new();
    let mut y = 790i32;
    for (size, bold, text) in lines {
        let lead = i32::from(*size) + 4;
        if y - lead < 60 {
            pages.push(std::mem::take(&mut stream));
            y = 790;
        }
        y -= lead;
        if text.is_empty() {
            continue;
        }
        stream.extend(format!("BT /{} {size} Tf 60 {y} Td (", if *bold { "F2" } else { "F1" }).into_bytes());
        stream.extend(latin(text));
        stream.extend(b") Tj ET\n");
    }
    pages.push(stream);
    let n = pages.len();
    // Objekte: 1 Katalog, 2 Seiten, 3 Info, 4 und 5 Schriften, dann je Seite Seite und Inhalt.
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 6 + 2 * i)).collect();
    let subject = if doi.is_empty() { String::new() } else { format!(" /Subject (doi:{doi})") };
    let mut objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")).into_bytes(),
        [b"<< /Title (".to_vec(), latin(title), format!("){subject} >>").into_bytes()].concat(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec(),
    ];
    for (i, content) in pages.iter().enumerate() {
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents {} 0 R /Resources << /Font << /F1 4 0 R /F2 5 0 R >> >> >>",
                7 + 2 * i
            )
            .into_bytes(),
        );
        objects.push(
            [
                format!("<< /Length {} >>\nstream\n", content.len()).into_bytes(),
                content.clone(),
                b"\nendstream".to_vec(),
            ]
            .concat(),
        );
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).into_bytes());
        out.extend(body);
        out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).into_bytes());
    for offset in offsets {
        out.extend(format!("{offset:010} 00000 n \n").into_bytes());
    }
    out.extend(
        format!("trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1)
            .into_bytes(),
    );
    out
}

/// Wie weit ein Beispiel läuft.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Stop {
    Setup,
    Team,
    Screening,
    /// Die Runde Volltext-Screening ist offen; die eigene Person gibt die zweite Stimme.
    Fulltext,
    Extraction,
    Finished,
}

/// Das Review der Leitung, die Dateien der erfundenen Personen und die Einträge mit ihrer Wahrheit.
struct Build<'a> {
    owner: &'a Review,
    members: Vec<Review>,
    studies: Vec<Study>,
    lang: Lang,
}

impl Build<'_> {
    fn study(&self, title: &str) -> Option<&Study> {
        self.studies.iter().find(|s| s.title == title)
    }

    /// Die Leitung schickt allen ein frisches Paket.
    fn send(&self) -> Result<()> {
        for member in &self.members {
            merge(member, &export_package(self.owner, &member.me().actor_id)?)?;
        }
        Ok(())
    }

    /// Alle schicken ihre Rückmeldung an die Leitung.
    fn collect(&self) -> Result<()> {
        for member in &self.members {
            merge(self.owner, &export_return(member)?)?;
        }
        Ok(())
    }

    /// Öffnet die nächste Runde einer Station mit den Vorgaben der Vorlage und verteilt sie.
    fn open(&self, station: &str) -> Result<StageView> {
        let stage = self.owner.open_stage(&self.owner.stage_defaults(station)?)?;
        self.send()?;
        Ok(stage)
    }

    /// Eine Person stimmt der Reihe nach ab, höchstens `limit` Einträge. Jede `slip`-te Stimme weicht
    /// von der richtigen Entscheidung ab (0: nie); so entstehen Konflikte in fester Zahl.
    fn vote(&self, member: &Review, stage: &StageView, limit: usize, slip: usize) -> Result<()> {
        let fulltext = stage.reason_required;
        for i in 0..limit {
            let Some(record) = member.next_record(&stage.id)?.record else { break };
            let id = record.id.to_string();
            let study = self.study(&record.title);
            let right = study.is_none_or(|s| if fulltext { s.include_fulltext } else { s.include });
            let slipped = slip > 0 && (i + 1) % slip == 0;
            let note =
                if slipped { self.lang.t("Unsicher, bitte besprechen.", "Not sure, please discuss.") } else { "" };
            if right != slipped {
                member.cast_vote(&stage.id, &id, "include", None, &[], note)?;
            } else {
                let reason = study.map_or("E1", |s| s.reason).to_string();
                let primary = fulltext.then_some(reason.as_str());
                member.cast_vote(&stage.id, &id, "exclude", primary, std::slice::from_ref(&reason), note)?;
            }
        }
        Ok(())
    }

    /// Die Leitung klärt jeden Konflikt mit der richtigen Entscheidung.
    fn resolve(&self, stage: &StageView) -> Result<()> {
        let note = self.lang.t("Im Team besprochen.", "Discussed in the team.");
        for conflict in self.owner.conflicts(&stage.id)? {
            let study = self.study(&conflict.record.title);
            let include = study.is_none_or(|s| if stage.reason_required { s.include_fulltext } else { s.include });
            let id = conflict.record.id.to_string();
            if include {
                self.owner.record_consensus(&stage.id, &id, "include", "discussion", None, &[], note)?;
            } else {
                let reason = study.map_or("E1", |s| s.reason).to_string();
                let reasons = std::slice::from_ref(&reason);
                self.owner.record_consensus(&stage.id, &id, "exclude", "discussion", Some(&reason), reasons, note)?;
            }
        }
        Ok(())
    }

    /// Eine ganze Screening-Runde: alle stimmen ab, die zweite Person weicht ab und zu ab, die Leitung
    /// entblindet, klärt und schließt.
    fn screen(&self, station: &str, slip: usize) -> Result<()> {
        let stage = self.open(station)?;
        let all = stage.n_records as usize;
        self.vote(&self.members[0], &stage, all, 0)?;
        self.vote(&self.members[1], &stage, all, slip)?;
        self.collect()?;
        if stage.blind_active {
            self.owner.unblind_stage(&stage.id)?;
        }
        self.resolve(&stage)?;
        self.owner.close_stage(&stage.id)?;
        Ok(())
    }

    /// Volltexte: ein Ordner mit erzeugten PDFs, alle zugeordnet bis auf einen, der nicht beschaffbar ist.
    fn fulltexts(&self, folder: &Path) -> Result<()> {
        std::fs::create_dir_all(folder)?;
        self.owner.set_fulltext_folder(Some(folder))?;
        let rows = self.owner.fulltext_overview()?.rows;
        let mut assigned = Vec::new();
        for (i, row) in rows.iter().filter(|r| r.needed && r.fulltext.is_none()).enumerate() {
            if i == 3 {
                let reason = self.lang.t(
                    "Fernleihe erfolglos, Autorin antwortet nicht",
                    "Interlibrary loan failed, author did not reply",
                );
                self.owner.set_fulltext_unavailable(&row.record_id, reason)?;
                continue;
            }
            let surname = row.authors.split([',', ';']).next().unwrap_or("Unbekannt").trim().to_string();
            let short: String = row.title.chars().filter(|c| !"/:?*\"<>|".contains(*c)).take(70).collect();
            let name = format!("{surname} - {} - {}.pdf", row.year.unwrap_or(2020), short.trim());
            let lines = match self.study(&row.title) {
                Some(study) => article_lines(study, &row.authors, &row.doi),
                None => vec![(16, true, row.title.clone()), (11, false, row.authors.clone())],
            };
            std::fs::write(folder.join(&name), pdf(&row.title, &row.doi, &lines))?;
            assigned.push(Assign { record_id: row.record_id, path: name });
        }
        if !assigned.is_empty() {
            self.owner.assign_fulltexts(&assigned)?;
        }
        Ok(())
    }

    /// Eine Person füllt das Formular für höchstens `limit` Quellen aus und schließt sie ab.
    fn extract(&self, member: &Review, stage: &StageView, limit: usize) -> Result<()> {
        let view = member.form_stage(&stage.id)?;
        for row in view.rows.iter().take(limit) {
            let record = row.record_id.to_string();
            let extracts = member.form_entry(&stage.id, &record)?.mode == "extract";
            let study = self.study(&row.title);
            for field in view.form.fields.iter().filter(|_| extracts) {
                let value = match study.and_then(|s| s.values.get(field.key.as_str())) {
                    Some(value) => value.clone(),
                    None if !field.required => continue,
                    None => match field.kind.as_str() {
                        "integer" => json!(1),
                        "decimal" => json!("1,5"),
                        "choice" => json!(field.options.first()),
                        "multi_choice" => json!(field.options.iter().take(1).collect::<Vec<_>>()),
                        _ => json!("–"),
                    },
                };
                member.record_form_value(&stage.id, &record, &field.key, &value)?;
            }
            member.complete_form_entry(
                &stage.id,
                &record,
                extracts.then_some(420 + 30 * (row.title.len() as i64 % 9)),
            )?;
        }
        Ok(())
    }
}

/// Das Begriffsverzeichnis eines Beispiels als Änderung für [`Review::change_thesaurus`].
fn thesaurus(topic: &Topic, lang: Lang) -> Value {
    let ids: Vec<String> = topic.terms.iter().map(|_| Uuid::new_v4().to_string()).collect();
    let terms: Vec<Value> = topic
        .terms
        .iter()
        .zip(&ids)
        .map(|(t, id)| {
            json!({
                "id": id, "name": lang.t(t.name.0, t.name.1), "synonyms": t.synonyms,
                "broader": t.broader.map(|b| vec![ids[b].clone()]).unwrap_or_default(),
                "definition": lang.t(t.definition.0, t.definition.1),
            })
        })
        .collect();
    json!({ "terms": terms })
}

fn criteria(topic: &Topic, lang: Lang, change_note: &str, qualitative: bool) -> Value {
    let pick = |pair: (&'static str, &'static str)| lang.t(pair.0, pair.1);
    let original = match (qualitative, lang.0) {
        (false, false) => "Originalarbeit mit eigenen Daten",
        (true, false) => "Originalarbeit mit eigenen Daten, auch qualitativ",
        (false, true) => "Original research with its own data",
        (true, true) => "Original research with its own data, including qualitative work",
    };
    json!({
        "items": [
            {"code": "I1", "element": "population", "kind": "include", "text": pick(topic.population)},
            {"code": "I2", "element": "concept", "kind": "include", "text": pick(topic.concept)},
            {"code": "I3", "element": "context", "kind": "include", "text": pick(topic.context)},
            {"code": "I4", "element": "source_type", "kind": "include", "text": original},
            {"code": "E1", "element": "population", "kind": "exclude", "text": pick(topic.wrong_population)},
            {"code": "E2", "element": "concept", "kind": "exclude", "text": pick(topic.wrong_concept)},
            {"code": "E3", "element": "source_type", "kind": "exclude",
             "text": lang.t("Kein Originalbeitrag", "Not an original contribution"),
             "note": lang.t("Editorials, Kommentare, Übersichtsarbeiten", "Editorials, commentaries, reviews")},
            {"code": "E4", "element": "source_type", "kind": "exclude",
             "text": lang.t("Protokoll ohne Daten", "Protocol without data")},
        ],
        "guidance": lang.t(
            "Im Zweifel bei Titel und Abstract einschließen; entschieden wird am Volltext.",
            "When in doubt, include at title and abstract; the decision is made on the full text.",
        ),
        "include_keywords": topic.keywords,
        "exclude_keywords": "editorial, protocol",
        "change_note": change_note,
    })
}

fn stop_of(key: &str) -> Option<Stop> {
    Some(match key {
        "setup" => Stop::Setup,
        "team" => Stop::Team,
        "screening" => Stop::Screening,
        "pilot" => Stop::Fulltext,
        "fulltext" => Stop::Extraction,
        "finished" => Stop::Finished,
        _ => return None,
    })
}

/// Legt ein Beispiel-Review an und gibt seine ID zurück. Die Datei entsteht in `reviews_dir` als
/// `<id>.ortreview`, erzeugte Volltexte liegen in `files_dir/<id>/volltexte`. `me` leitet das Review.
/// Scheitert etwas, bleibt nichts zurück.
pub fn create(reviews_dir: &Path, files_dir: &Path, me: &Identity, key: &str, lang: &str) -> Result<Uuid> {
    let (Some(topic), Some(stop)) = (topic(key), stop_of(key)) else {
        return Err(Error::NotFound(crate::tr!("Dieses Beispiel gibt es nicht.")));
    };
    let lang = Lang::of(lang);
    std::fs::create_dir_all(reviews_dir)?;
    let tmp = reviews_dir.join(format!("neu-{}.tmp", Uuid::new_v4()));
    let created =
        Review::create_with(&tmp, me.clone(), &title(topic, lang), Some("jbi_scoping")).and_then(|review| review.id());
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
    let files = files_dir.join(id.to_string());
    // Die Dateien der erfundenen Personen liegen nur während des Anlegens neben den Volltexten.
    let team_dir = files_dir.join(format!(".team-{}", Uuid::new_v4()));
    let built = Review::open(&path, me.clone()).and_then(|owner| fill(&owner, topic, stop, lang, &files, &team_dir));
    let _ = std::fs::remove_dir_all(&team_dir);
    if let Err(e) = built {
        cleanup(&path);
        let _ = std::fs::remove_dir_all(&files);
        return Err(e);
    }
    Ok(id)
}

fn fill(owner: &Review, topic: &Topic, stop: Stop, lang: Lang, files: &Path, team_dir: &Path) -> Result<()> {
    // ------------------------------------------------ Team, Kriterien, Suche, Import
    let people = [Identity::generate("Anna Berger")?, Identity::generate("Ben Krüger")?];
    for person in &people {
        owner.set_member(&person.public(), "reviewer")?;
    }
    owner.set_member(&Identity::generate("Dora Lang")?.public(), "viewer")?;
    owner.publish_criteria(&criteria(topic, lang, lang.t("Erste Fassung", "First version"), false))?;
    owner.change_thesaurus(&thesaurus(topic, lang))?;

    let search = |source: &str, platform: &str, hits: i64, extra: Value| -> Result<Uuid> {
        let mut data = json!({
            "source": source, "platform": platform, "origin": "database", "query": topic.query,
            "searched_on": "2026-11-02", "hits": hits,
            "limits": lang.t("ab 2015, Englisch und Deutsch", "from 2015, English and German"),
        });
        for (key, value) in extra.as_object().into_iter().flatten() {
            data[key] = value.clone();
        }
        Ok(owner.publish_search(&data)?.id)
    };
    // Der Pilot bleibt klein: ein paar Volltexte zum Üben, nicht Dutzende.
    let n = if stop == Stop::Fulltext { 24 } else { 48 };
    let studies = studies(topic, n);
    let (first, second) = (&studies[..n * 34 / 48], &studies[n * 30 / 48..]);
    let medline = search("MEDLINE", "PubMed", 31, json!({}))?;
    let note = lang.t("Freitextbegriff ergänzt", "Free-text term added");
    search("MEDLINE", "PubMed", first.len() as i64, json!({"search_id": medline.to_string(), "change_note": note}))?;
    let checked =
        lang.t("Bibliothekarin der Einrichtung, PRESS: ohne Befund", "Institution's librarian, PRESS: no findings");
    owner.review_search(&medline, 2, "2026-11-03", checked, None)?;
    let scopus = search("Scopus", "Elsevier", second.len() as i64, json!({}))?;
    let ris = |list: &[Study]| -> String { list.iter().map(|s| s.ris.as_str()).collect() };
    let from = |id: Uuid| ImportSource { search_id: Some(id), ..ImportSource::default() };
    owner.import_file_with("pubmed_2026-11-02.ris", &ris(first), &from(medline))?;
    owner.import_file_with("scopus_2026-11-02.ris", &ris(second), &from(scopus))?;
    // Handsuche ohne DOI und Jahr: Der exakte Abgleich erkennt die Einträge nicht, sie stehen als
    // mögliche Dubletten an.
    let hand: String = [2, 9].iter().map(|i| format!("TY  - JOUR\nTI  - {}\nER  - \n\n", studies[*i].title)).collect();
    let other = ImportSource {
        source: lang.t("Handsuche", "Hand search").into(),
        origin: "other".into(),
        ..ImportSource::default()
    };
    owner.import_file_with(lang.t("handsuche.ris", "hand_search.ris"), &hand, &other)?;
    if stop == Stop::Setup {
        return Ok(());
    }

    // ------------------------------------------------ Dubletten, Protokoll, Dateien des Teams
    loop {
        let pairs = owner.duplicate_candidates()?.pairs;
        if pairs.is_empty() {
            break;
        }
        let decisions: Vec<PairDecision> = pairs
            .iter()
            .map(|pair| {
                let same = pair.a.title.to_lowercase() == pair.b.title.to_lowercase();
                PairDecision {
                    a: pair.a.id,
                    b: pair.b.id,
                    decision: if same { "duplicate" } else { "distinct" }.into(),
                    keep: same.then_some(pair.keep),
                }
            })
            .collect();
        owner.resolve_duplicates(&decisions)?;
    }
    if stop >= Stop::Extraction {
        let note = lang.t("Erfundene Registrierung des Beispiels", "Invented registration of this example");
        owner.register_protocol("2026-11-04", "OSF", "osf.io/beispiel", note)?;
    }
    std::fs::create_dir_all(team_dir)?;
    let members = people
        .iter()
        .map(|person| {
            let package = export_package(owner, &person.actor_id)?;
            Ok(create_from_package(&team_dir.join(format!("{}.sqlite", person.actor_id)), person.clone(), &package)?.0)
        })
        .collect::<Result<Vec<Review>>>()?;
    let b = Build { owner, members, studies, lang };

    // ------------------------------------------------ Pilot und Titel/Abstract
    b.screen("pilot_title_abstract", 6)?;
    if stop >= Stop::Screening {
        // Nach dem Pilot geschärft; mit registriertem Protokoll ist das eine Abweichung.
        let note = lang.t(
            "Nach dem Pilot: qualitative Studien ausdrücklich eingeschlossen",
            "After the pilot: qualitative studies explicitly included",
        );
        owner.publish_criteria(&criteria(topic, lang, note, true))?;
    }
    if stop == Stop::Team {
        // Eine Person hat alles abgestimmt, die andere noch nichts: Jede Entscheidung braucht eine zweite Stimme.
        let stage = b.open("title_abstract")?;
        b.vote(&b.members[0], &stage, stage.n_records as usize, 0)?;
        return b.collect();
    }
    if stop == Stop::Screening {
        // Entblindet mit offenen Konflikten; ein Teil der Einträge hat erst eine Stimme.
        let stage = b.open("title_abstract")?;
        let all = stage.n_records as usize;
        b.vote(&b.members[0], &stage, all, 0)?;
        b.vote(&b.members[1], &stage, all * 3 / 5, 4)?;
        b.collect()?;
        return owner.unblind_stage(&stage.id);
    }
    b.screen("title_abstract", 5)?;

    // ------------------------------------------------ Volltext, Zitationssuche, Bündeln
    b.fulltexts(&files.join("volltexte"))?;
    if stop == Stop::Fulltext {
        // Eine Person hat alle Volltexte bewertet und liegt ab und zu daneben; die zweite Stimme fehlt.
        let stage = b.open("fulltext")?;
        b.vote(&b.members[0], &stage, stage.n_records as usize, 4)?;
        return b.collect();
    }
    b.screen("fulltext", 5)?;
    owner.publish_search(&json!({
        "source": lang.t("Zitationssuche", "Citation search"), "platform": "", "origin": "citation",
        "query": lang.t("Vorwärts- und Rückwärtssuche zu allen eingeschlossenen Quellen", "Forward and backward search for all included sources"),
        "searched_on": "2026-11-20", "hits": 0,
    }))?;
    let list = owner.sources()?;
    let kinds: Vec<&str> = list.source_types.iter().map(|t| t.key.as_str()).collect();
    if let [first, second, ..] = list.sources.as_slice() {
        let label = lang.t("Hauptstudie mit Begleitpublikation", "Main study with companion paper");
        owner.link_study(None, label, &[first.id, second.id], &first.id)?;
    }
    for (i, source) in owner.sources()?.sources.iter().enumerate() {
        // Die meisten Quellen sind Primärstudien, jede fünfte bekommt die zweite Quellenart der Vorlage.
        let kind = if i % 5 == 4 { kinds.get(1) } else { kinds.first() };
        owner.set_source_type(&[source.id], kind.copied().unwrap_or("Primärstudie"))?;
    }

    // ------------------------------------------------ Charting
    if let Some(starter) = owner.forms()?.starters.first() {
        owner.publish_form(&serde_json::to_value(starter)?)?;
    }
    let pilot = b.open("charting_pilot")?;
    for member in &b.members {
        b.extract(member, &pilot, usize::MAX)?;
    }
    b.collect()?;
    if pilot.blind_active {
        owner.unblind_stage(&pilot.id)?;
    }
    let form = owner.form_stage(&pilot.id)?.form;
    if !form.confirmed {
        owner.confirm_form(&form.id)?;
    }
    owner.close_stage(&pilot.id)?;

    let charting = b.open("charting")?;
    let all = charting.n_records as usize;
    b.extract(&b.members[0], &charting, all)?;
    if stop == Stop::Extraction {
        // Die zweite Person ist erst halb durch; die Stufe bleibt verblindet.
        b.extract(&b.members[1], &charting, all / 2)?;
        return b.collect();
    }
    b.extract(&b.members[1], &charting, all)?;
    b.collect()?;
    if charting.blind_active {
        owner.unblind_stage(&charting.id)?;
    }
    owner.close_stage(&charting.id)?;

    // Prüfung auf Rückzüge: Wie alles im Beispiel ist auch der eine Hinweis erfunden.
    let request = owner.retraction_request("included")?;
    let retracted = request.dois.first().cloned();
    let answers: Vec<DoiAnswer> = request
        .dois
        .iter()
        .map(|doi| DoiAnswer {
            doi: doi.clone(),
            found: true,
            updates: match Some(doi) == retracted.as_ref() {
                true => vec![Update {
                    doi: format!("{doi}.retraction"),
                    kind: "retraction".into(),
                    label: "Retraction".into(),
                    source: "retraction-watch".into(),
                    date: "2026-10-14".into(),
                }],
                false => Vec::new(),
            },
        })
        .collect();
    owner.record_retraction_check("included", &answers)?;
    for row in owner.retractions()?.rows {
        let note = lang.t(
            "Rückzug wegen nicht nachvollziehbarer Daten. Die Quelle bleibt in der Übersicht, ihre Ergebnisse fließen nicht in die Zusammenfassung ein.",
            "Retracted because the data could not be verified. The source stays in the overview; its results are not used in the summary.",
        );
        owner.review_retraction(&row.notice.record_id, &row.notice.notice_doi, "set_aside", note)?;
    }
    Ok(())
}

/// Ordner der erzeugten Volltexte eines Beispiels.
pub fn fulltext_folder(files_dir: &Path, review_id: &Uuid) -> PathBuf {
    files_dir.join(review_id.to_string()).join("volltexte")
}
