//! Unscharfe Dubletten: Kandidaten als Projektion über die Einträge, Entscheidungen je Paar im Log.
//!
//! Der exakte Abgleich beim Import (`import::dedup_key`) bleibt. Er übersieht denselben Artikel, wenn
//! eine Quelle die DOI liefert und die andere nicht, oder wenn Titel leicht abweichen. Solche Paare
//! schlägt [`candidates`] vor; die Leitung entscheidet sie mit `DuplicatesResolved`, sichere auch
//! gesammelt. Kandidaten stehen nicht im Log, nur die Entscheidungen und die Regeln (`DuplicateRulesSet`).
//!
//! Das Verfahren folgt dem Stand der Werkzeuge für Systematic Reviews, vor allem ASySD (Hair et al. 2023,
//! BMC Biology 21:189): Paare aus Blöcken (gleicher Titel, Erstautor, DOI, PMID, Jahr mit erster Seite,
//! Nachbarn nach Titel), je Feld eine Ähnlichkeit (Jaro-Winkler für Titel, Zeitschrift und Namen; gleich oder
//! nicht für Band, Heft, erste Seite, DOI, PMID; gemeinsame Wörter für das Abstract), zwei Schwellen
//! (Vorschlag und sicher) und Einwände, die ein Paar immer zur Prüfung schicken: verschiedene DOI oder PMID,
//! verschiedener Band oder erste Seite, ein Erratum, Kommentar oder Protokoll auf nur einer Seite. Sicher ist
//! ein Paar erst, wenn Titel und Autoren passen und ein weiteres Feld es bestätigt (DOI oder PMID gleich, zwei
//! von Band, Heft, Seite, Abstract oder Zeitschrift mit gleichem Jahr). Fälschlich entfernte Einträge wiegen
//! schwerer als übersehene Dubletten (McKeown & Mir 2021; Bateup et al. 2026); die Voreinstellung ist deshalb
//! vorsichtig.
//!
//! Wer schon vor dem Import in einer anderen Anwendung (etwa Zotero) Dubletten entfernt hat, vermerkt
//! Anwendung und Anzahl mit `ExternalDuplicatesRecorded` ([`externals`]). Diese Einträge hat die App nie
//! gesehen; sie zählen im Bericht zu den identifizierten und zu den entfernten.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::event::Event;
use crate::projection::order_key;
use crate::tr;

/// Kürzere normalisierte Titel („Editorial“) sagen nichts über Gleichheit.
const MIN_TITLE: usize = 10;
/// So viele Nachbarn in der Sortierung nach Titel werden verglichen.
const WINDOW: usize = 3;
/// Bis zu dieser Zahl von Einträgen mit demselben Erstautor wird jedes Paar verglichen, darüber nur
/// Nachbarn in der Sortierung nach Titel. Sonst wächst der Aufwand bei häufigen Namen quadratisch.
const FULL_GROUP: usize = 300;
const GROUP_WINDOW: usize = 10;

/// Entscheidungen über Paare, aus `DuplicatesResolved` berechnet.
#[derive(Clone, Debug, Default)]
pub struct Resolutions {
    /// Entfernter Eintrag → Eintrag, der an seiner Stelle bleibt.
    pub removed: BTreeMap<Uuid, Uuid>,
    /// Paare (kleinere ID zuerst), die ausdrücklich keine Dubletten sind.
    pub distinct: BTreeSet<(Uuid, Uuid)>,
    /// Als Dublette entschiedene Paare, nach ihrer letzten Entscheidung: gesammelt als sicher bestätigt
    /// (`bulk` im Ereignis) oder einzeln. Für den Methodentext (#55).
    pub n_bulk: usize,
    pub n_single: usize,
}

/// Vermerk über Dubletten, die vor dem Import in einer anderen Anwendung entfernt wurden.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct External {
    pub id: Uuid,
    pub tool: String,
    pub removed: i64,
    pub note: String,
    /// Zeitpunkt des letzten Vermerks.
    pub at: String,
}

/// Die geltenden Vermerke in der Reihenfolge, in der sie zuerst angelegt wurden. Je `entry` gilt der
/// letzte Vermerk in der Ordnung über Personen hinweg; die Anzahl 0 nimmt ihn zurück.
pub fn externals(events: &[Event]) -> Vec<External> {
    let mut sorted: Vec<&Event> = events.iter().filter(|e| e.event_type == "ExternalDuplicatesRecorded").collect();
    sorted.sort_by(|a, b| order_key(a).cmp(&order_key(b)));
    let mut out: Vec<External> = Vec::new();
    for e in sorted {
        let text = |key: &str| e.payload.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        let Ok(id) = Uuid::parse_str(&text("entry")) else { continue };
        let entry = External {
            id,
            tool: text("tool"),
            removed: e.payload.get("removed").and_then(Value::as_i64).unwrap_or(0),
            note: text("note"),
            at: e.occurred_at.clone(),
        };
        match out.iter_mut().find(|x| x.id == id) {
            Some(found) => *found = entry,
            None => out.push(entry),
        }
    }
    out.retain(|x| x.removed > 0);
    out
}

fn pair_key(a: Uuid, b: Uuid) -> (Uuid, Uuid) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

impl Resolutions {
    /// Je Paar gilt die letzte Entscheidung in der Ordnung über Personen hinweg.
    pub fn build(events: &[Event]) -> Resolutions {
        let mut sorted: Vec<&Event> = events.iter().filter(|e| e.event_type == "DuplicatesResolved").collect();
        sorted.sort_by(|a, b| order_key(a).cmp(&order_key(b)));
        // Paar → behaltener Eintrag bei Dublette, sonst `None`; und ob gesammelt bestätigt
        let mut decisions: BTreeMap<(Uuid, Uuid), (Option<Uuid>, bool)> = BTreeMap::new();
        let id = |pair: &Value, key: &str| pair.get(key).and_then(Value::as_str).and_then(|s| Uuid::parse_str(s).ok());
        for e in sorted {
            let bulk = e.payload.get("bulk").and_then(Value::as_bool).unwrap_or(false);
            for pair in e.payload.get("pairs").and_then(Value::as_array).into_iter().flatten() {
                let (Some(a), Some(b)) = (id(pair, "a"), id(pair, "b")) else { continue };
                let keep = match pair.get("decision").and_then(Value::as_str) {
                    Some("duplicate") => id(pair, "keep").filter(|k| *k == a || *k == b),
                    _ => None,
                };
                decisions.insert(pair_key(a, b), (keep, bulk));
            }
        }
        let mut out = Resolutions::default();
        for ((a, b), (keep, bulk)) in decisions {
            match keep {
                None => {
                    out.distinct.insert((a, b));
                }
                Some(keep) => {
                    match bulk {
                        true => out.n_bulk += 1,
                        false => out.n_single += 1,
                    }
                    let loser = if keep == a { b } else { a };
                    // Kein Kreis: Der behaltene Eintrag darf nicht selbst auf den entfernten zurückführen.
                    if out.kept(&keep) != loser {
                        out.removed.insert(loser, keep);
                    }
                }
            }
        }
        out
    }

    pub fn is_removed(&self, id: &Uuid) -> bool {
        self.removed.contains_key(id)
    }

    /// Eintrag, der am Ende der Kette bleibt; der Eintrag selbst, wenn er nicht entfernt ist.
    pub fn kept(&self, id: &Uuid) -> Uuid {
        let mut current = *id;
        for _ in 0..=self.removed.len() {
            match self.removed.get(&current) {
                Some(next) => current = *next,
                None => break,
            }
        }
        current
    }

    /// Ergebnisse je Eintrag, auf die behaltenen Einträge übertragen: Ein entfernter Eintrag gibt sein
    /// Ergebnis an den Eintrag, der bleibt, wenn dieser selbst keines hat; sein eigenes geht immer vor.
    /// Haben mehrere entfernte Einträge eines, gilt das des ersten nach ID. Ohne diese Übertragung ginge ein
    /// Einschluss verloren, wenn die Dublette erst nach der Entscheidung erkannt wurde.
    pub fn carry_to_kept<T>(&self, results: BTreeMap<Uuid, T>) -> BTreeMap<Uuid, T> {
        let (own, removed): (BTreeMap<Uuid, T>, BTreeMap<Uuid, T>) =
            results.into_iter().partition(|(id, _)| !self.is_removed(id));
        let mut out = own;
        for (id, value) in removed {
            out.entry(self.kept(&id)).or_insert(value);
        }
        out
    }
}

/// Ein Eintrag, wie der Abgleich ihn braucht: die bibliografischen Felder, Band, Heft und Seiten aus den
/// Rohdaten des Imports.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DupRecord {
    pub id: Uuid,
    pub title: String,
    pub authors: String,
    pub year: Option<i64>,
    pub journal: String,
    pub abstract_text: String,
    pub doi: String,
    pub pmid: String,
    pub volume: String,
    pub issue: String,
    /// Erste Seite oder Artikelnummer.
    pub pages: String,
    pub duplicate_of: Option<Uuid>,
}

impl DupRecord {
    /// Band, Heft und erste Seite aus den Rohdaten von RIS (`VL`, `IS`, `SP`), PubMed (`VI`, `IP`, `PG`) und
    /// BibTeX (`volume`, `number`/`issue`, `pages`).
    pub fn with_raw(mut self, raw: &Value) -> DupRecord {
        let get = |keys: &[&str]| {
            keys.iter()
                .find_map(|k| match raw.get(*k) {
                    Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
                    Some(Value::Array(list)) => {
                        list.iter().find_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from))
                    }
                    _ => None,
                })
                .unwrap_or_default()
        };
        self.volume = plain_number(&get(&["VL", "VI", "volume"]));
        self.issue = plain_number(&get(&["IS", "IP", "number", "issue"]));
        self.pages = first_page(&get(&["SP", "PG", "pages"]));
        self
    }
}

/// Nur Buchstaben und Ziffern, kleingeschrieben: „Vol. 12“ und „12“ bleiben verschieden, „12 “ und „12“ nicht.
fn plain_number(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).filter(|c| c.is_alphanumeric()).take(20).collect()
}

/// Die erste Seite aus „356-357“, „356–7“, „e1234“ oder „356“.
fn first_page(text: &str) -> String {
    let first = text.split(['-', '–', '—', ',']).next().unwrap_or_default();
    plain_number(first)
}

/// Felder, die der Abgleich vergleichen kann, außer Titel, Jahr, DOI und PMID, die immer zählen.
pub const FIELDS: [&str; 6] = ["authors", "journal", "volume", "issue", "pages", "abstract"];
/// Voreinstellungen der Regeln; „custom“ heißt eigene Werte.
pub const PRESETS: [&str; 4] = ["careful", "standard", "thorough", "custom"];
/// Version des Verfahrens; eine andere Rechnung bekommt eine neue Nummer. 2 (Dezember 2026): Initialen nach
/// dem Nachnamen („Müller AB“) gelten nicht mehr als Nachname; der exakte Abgleich beim Import vergleicht den
/// ganzen Titel und die erste Autorin.
pub const RULES_VERSION: i64 = 2;

/// Die Regeln, nach denen Paare vorgeschlagen und als sicher eingestuft werden. Ähnlichkeiten sind Prozent
/// (Jaro-Winkler für Titel, Zeitschrift und Namen, Anteil gemeinsamer Wörter für das Abstract).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rules {
    pub preset: String,
    pub version: i64,
    /// Ab dieser Titelähnlichkeit wird ein Paar vorgeschlagen, wenn ein weiteres Feld passt.
    pub title_suggest: i64,
    /// Ab dieser Titelähnlichkeit kann ein Paar sicher sein.
    pub title_safe: i64,
    /// So ähnlich müssen die Autorenlisten sein, damit sie für ein Paar sprechen.
    pub author_min: i64,
    /// So viele Jahre dürfen zwei Einträge auseinanderliegen.
    pub year_tolerance: i64,
    /// Welche der [`FIELDS`] verglichen werden.
    pub fields: Vec<String>,
}

impl Default for Rules {
    fn default() -> Self {
        Rules::preset("standard").expect("bekannte Voreinstellung")
    }
}

impl Rules {
    /// Die Werte einer Voreinstellung. „standard“ folgt ASySD (Hair et al. 2023): Vorschlag ab 85 % Titel mit
    /// passenden Autoren, sicher ab 95 % mit einem bestätigenden Feld; „careful“ schlägt weniger und strenger
    /// vor, „thorough“ mehr.
    pub fn preset(name: &str) -> Option<Rules> {
        let (title_suggest, title_safe, author_min) = match name {
            // abgestimmt an den Datensätzen von ASySD (#53, `docs/pruefung.md`): „sicher“ ab 95 % ist der
            // Knick (darunter mehr falsche, darüber nur weniger gefundene Paare), Vorschläge ab 85 %;
            // „vorsichtig“ legt weniger vor und lässt bei „sicher“ Abstand, „gründlich“ findet etwas mehr
            "careful" => (90, 97, 75),
            "standard" => (85, 95, 75),
            "thorough" => (75, 95, 65),
            _ => return None,
        };
        Some(Rules {
            preset: name.to_string(),
            version: RULES_VERSION,
            title_suggest,
            title_safe,
            author_min,
            year_tolerance: 1,
            fields: FIELDS.iter().map(|f| f.to_string()).collect(),
        })
    }

    pub fn uses(&self, field: &str) -> bool {
        self.fields.iter().any(|f| f == field)
    }

    /// Ob die Werte zueinander passen; die Grenzen prüft auch der Katalog.
    pub fn check(&self) -> std::result::Result<(), String> {
        if !PRESETS.contains(&self.preset.as_str()) {
            return Err(tr!("Unbekannte Voreinstellung für Dubletten."));
        }
        if !(50..=100).contains(&self.title_suggest) || !(50..=100).contains(&self.title_safe) {
            return Err(tr!("Die Titelähnlichkeit liegt zwischen 50 und 100 %."));
        }
        if self.title_safe < self.title_suggest {
            return Err(tr!("Sicher kann ein Paar erst ab der Schwelle für Vorschläge sein."));
        }
        if !(0..=100).contains(&self.author_min) || !(0..=5).contains(&self.year_tolerance) {
            return Err(tr!("Autorenähnlichkeit 0 bis 100 %, Abstand der Jahre 0 bis 5."));
        }
        if self.fields.iter().any(|f| !FIELDS.contains(&f.as_str())) {
            return Err(tr!("Unbekanntes Feld für den Dublettenabgleich."));
        }
        Ok(())
    }

    fn from_payload(p: &Value) -> Option<Rules> {
        let rules: Rules = serde_json::from_value(p.clone()).ok()?;
        rules.check().ok().map(|_| rules)
    }
}

/// Die geltenden Regeln: das letzte `DuplicateRulesSet` in der Ordnung über Personen hinweg, sonst die
/// Voreinstellung „standard“.
pub fn rules(events: &[Event]) -> (Rules, bool) {
    let mut sorted: Vec<&Event> = events.iter().filter(|e| e.event_type == "DuplicateRulesSet").collect();
    sorted.sort_by(|a, b| order_key(a).cmp(&order_key(b)));
    match sorted.last().and_then(|e| Rules::from_payload(&e.payload)) {
        Some(rules) => (rules, true),
        None => (Rules::default(), false),
    }
}

/// Name eines Feldes für Menschen.
pub fn field_label(field: &str) -> String {
    match field {
        "title" => tr!("Titel"),
        "year" => tr!("Jahr"),
        "doi" => "DOI".into(),
        "pmid" => "PMID".into(),
        "authors" => tr!("Autoren"),
        "journal" => tr!("Zeitschrift"),
        "volume" => tr!("Band"),
        "issue" => tr!("Heft"),
        "pages" => tr!("erste Seite"),
        "abstract" => tr!("Abstract"),
        other => other.to_string(),
    }
}

/// Satz im Methodentext: wie Vorschläge berechnet wurden (PRISMA-S Punkt 16).
pub fn methods_text(rules: &Rules, resolutions: &Resolutions) -> String {
    let preset = match rules.preset.as_str() {
        "careful" => tr!("vorsichtig"),
        "thorough" => tr!("gründlich"),
        "custom" => tr!("eigene Werte"),
        _ => tr!("Standard"),
    };
    let fields: Vec<String> = ["title", "year", "doi", "pmid"]
        .into_iter()
        .chain(FIELDS.into_iter().filter(|f| rules.uses(f)))
        .map(field_label)
        .collect();
    tr!(
        "Die Vorschläge berechnete die App über mehrere Felder ({}) nach dem Vorbild von ASySD (Verfahren Version {}, Einstellung „{}“): Vorgeschlagen wurden Paare ab {} % Titelähnlichkeit (Jaro-Winkler), wenn ein weiteres Feld dafür sprach, etwa Autoren ab {} %; als sicher galten Paare ab {} % Titelähnlichkeit mit passenden Autoren, die ein weiteres Feld bestätigte und gegen die nichts sprach (verschiedene DOI, PMID, Band oder erste Seite, Erratum oder Kommentar, verschiedene Jahre eines Cochrane-Reviews). Jahre durften höchstens {} auseinanderliegen. Über jedes Paar entschied die Leitung. ",
        fields.join(", "),
        rules.version,
        preset,
        rules.title_suggest,
        rules.author_min,
        rules.title_safe,
        rules.year_tolerance
    ) + &match (resolutions.n_bulk, resolutions.n_single, resolutions.distinct.len()) {
        (0, 0, 0) => String::new(),
        (bulk, single, distinct) => tr!(
            "Als Dubletten entschiedene Paare: {} (gesammelt als sicher bestätigt: {}, einzeln: {}); als verschieden entschieden: {}. ",
            bulk + single,
            bulk,
            single,
            distinct
        ),
    }
}

/// Wie sicher ein Paar ist.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Ein Feld spricht dagegen oder nichts bestätigt den Titel: einzeln prüfen.
    Check,
    /// Titel, Autoren und ein bestätigendes Feld passen, nichts spricht dagegen.
    Safe,
}

/// Was ein Feld zu einem Paar sagt. `score` fehlt, wenn ein Eintrag das Feld nicht hat.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FieldMatch {
    pub field: &'static str,
    pub score: Option<i64>,
    /// Das Feld spricht gegen eine Dublette.
    pub against: bool,
}

/// Mögliches Dublettenpaar; `a` hat die kleinere ID.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Candidate {
    pub a: Uuid,
    pub b: Uuid,
    /// Ähnlichkeit der normalisierten Titel in ganzen Prozent.
    pub similarity: i64,
    pub level: Level,
    pub fields: Vec<FieldMatch>,
}

impl Candidate {
    /// Wie viel für das Paar spricht: je Feld (außer dem Titel) +1, wenn es passt (gleich, bei Autoren,
    /// Zeitschrift und Abstract ab 80 %), −2, wenn es dagegen spricht. Ordnet die Paare zum Prüfen (#52).
    pub fn evidence(&self) -> i64 {
        self.fields
            .iter()
            .filter(|f| f.field != "title")
            .map(|f| match (f.against, f.score) {
                (true, _) => -2,
                (false, Some(s)) if s >= 80 => 1,
                _ => 0,
            })
            .sum()
    }
}

/// Titel in Kleinbuchstaben, nur Buchstaben und Ziffern.
pub fn normalize_title(title: &str) -> Vec<char> {
    title.chars().flat_map(char::to_lowercase).filter(|c| c.is_alphanumeric()).collect()
}

/// Nachname des ersten Autors, normalisiert. Versteht „Nachname, Vorname“ und „Vorname Nachname“.
pub fn first_author(authors: &str) -> String {
    surnames(authors).into_iter().next().unwrap_or_default()
}

/// Ob eine Angabe nur Initialen sind: ein bis drei Großbuchstaben, mit oder ohne Punkt und Bindestrich.
fn initials(token: &str) -> bool {
    let letters: Vec<char> = token.chars().filter(|c| !matches!(c, '.' | '-')).collect();
    (1..=3).contains(&letters.len()) && letters.iter().all(|c| c.is_uppercase())
}

/// Die Nachnamen einer Autorenliste („Müller, Anna; Schmidt, Ben“, „Anna Müller; Ben Schmidt“ oder
/// „Müller A; Schmidt B“).
fn surnames(authors: &str) -> Vec<String> {
    authors
        .split(';')
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(|one| {
            let tokens: Vec<&str> = one.split_whitespace().collect();
            let surname = match (one.split_once(','), tokens.split_last()) {
                (Some((surname, _)), _) => surname.to_string(),
                // „Smith J“, „Jones AB“, „van der Berg C.“: Am Ende stehen Initialen, davor der Nachname.
                (None, Some((last, before))) if !before.is_empty() && initials(last) => before.join(" "),
                (None, Some((last, _))) => last.to_string(),
                (None, None) => String::new(),
            };
            surname.chars().flat_map(char::to_lowercase).filter(|c| c.is_alphanumeric()).collect::<String>()
        })
        .filter(|s| !s.is_empty() && s != "anonymous")
        .collect()
}

/// Ähnlichkeit zweier Zeichenfolgen in ganzen Prozent: Anteil der Zeichen, die nach dem
/// Levenshtein-Abstand übereinstimmen. `None`, wenn sie unter `min_percent` liegt; dann bricht die
/// Rechnung früh ab.
pub fn similarity(a: &[char], b: &[char], min_percent: i64) -> Option<i64> {
    let longest = a.len().max(b.len());
    if longest == 0 {
        return None;
    }
    let allowed = longest * (100 - min_percent.clamp(0, 100)) as usize / 100;
    if a.len().abs_diff(b.len()) > allowed {
        return None;
    }
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        current[0] = i + 1;
        let mut row_min = current[0];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            current[j + 1] = (previous[j] + cost).min(previous[j + 1] + 1).min(current[j] + 1);
            row_min = row_min.min(current[j + 1]);
        }
        if row_min > allowed {
            return None;
        }
        std::mem::swap(&mut previous, &mut current);
    }
    let distance = previous[b.len()];
    (distance <= allowed).then(|| ((longest - distance) * 100 / longest) as i64)
}

/// Jaro-Winkler-Ähnlichkeit in ganzen Prozent (Präfix bis 4 Zeichen, Faktor 0,1), wie ASySD sie für jedes
/// Feld nutzt. Gerechnet in ganzen Zahlen über einen gemeinsamen Nenner, damit jeder Rechner gleich rundet.
pub fn jaro_winkler(a: &[char], b: &[char]) -> i64 {
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    if a == b {
        return 100;
    }
    let reach = (a.len().max(b.len()) / 2).saturating_sub(1);
    let mut b_used = vec![false; b.len()];
    let mut a_hits = Vec::new();
    for (i, ca) in a.iter().enumerate() {
        let from = i.saturating_sub(reach);
        let to = (i + reach + 1).min(b.len());
        for j in from..to {
            if !b_used[j] && b[j] == *ca {
                b_used[j] = true;
                a_hits.push(*ca);
                break;
            }
        }
    }
    let m = a_hits.len() as u128;
    if m == 0 {
        return 0;
    }
    let b_hits: Vec<char> = b.iter().zip(&b_used).filter(|(_, used)| **used).map(|(c, _)| *c).collect();
    let t = (a_hits.iter().zip(&b_hits).filter(|(x, y)| x != y).count() / 2) as u128;
    let (la, lb) = (a.len() as u128, b.len() as u128);
    // jaro = (m/la + m/lb + (m-t)/m) / 3, als Bruch mit Nenner 3·la·lb·m
    let den = 3 * la * lb * m;
    let jaro = m * lb * m + m * la * m + (m - t) * la * lb;
    let prefix = a.iter().zip(b).take(4).take_while(|(x, y)| x == y).count() as u128;
    // jw = jaro + prefix·0,1·(1 − jaro) = (10·jaro + prefix·(den − jaro)) / (10·den)
    let jw = 10 * jaro + prefix * (den - jaro);
    (jw * 100 / (10 * den)) as i64
}

/// Wie ähnlich zwei Autorenlisten sind: der Anteil der Namen der kürzeren Liste (höchstens die ersten fünf),
/// die in der anderen vorkommen (Jaro-Winkler ab 90 %); ein anderer Erstautor halbiert den Wert.
fn authors_score(a: &[String], b: &[String]) -> Option<i64> {
    if a.is_empty() || b.is_empty() {
        return None;
    }
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let short: Vec<Vec<char>> = short.iter().take(5).map(|s| s.chars().collect()).collect();
    let long: Vec<Vec<char>> = long.iter().take(8).map(|s| s.chars().collect()).collect();
    let hits = short.iter().filter(|s| long.iter().any(|l| jaro_winkler(s, l) >= 90)).count();
    let mut score = (hits * 100 / short.len()) as i64;
    let first = |list: &[String]| list[0].chars().collect::<Vec<_>>();
    if jaro_winkler(&first(a), &first(b)) < 90 {
        score /= 2;
    }
    Some(score)
}

/// Anteil gemeinsamer Wörter (ab drei Zeichen) zweier Abstracts in Prozent (Jaccard).
fn abstract_score(a: &BTreeSet<String>, b: &BTreeSet<String>) -> Option<i64> {
    if a.len() < 5 || b.len() < 5 {
        return None;
    }
    let shared = a.intersection(b).count();
    Some((shared * 100 / (a.len() + b.len() - shared)) as i64)
}

/// Wörter, die einen Eintrag als etwas anderes als einen Artikel ausweisen.
const MARKERS: [&str; 12] = [
    "erratum",
    "corrigendum",
    "correction",
    "retraction",
    "retracted",
    "comment",
    "reply",
    "response",
    "editorial",
    "protocol",
    "preprint",
    "abstract",
];

fn markers(title: &str) -> BTreeSet<&'static str> {
    let lower = title.to_lowercase();
    let words: BTreeSet<&str> = lower.split(|c: char| !c.is_alphanumeric()).collect();
    MARKERS.iter().copied().filter(|m| words.contains(m)).collect()
}

struct Entry<'a> {
    rec: &'a DupRecord,
    title: Vec<char>,
    authors: Vec<String>,
    journal: Vec<char>,
    words: BTreeSet<String>,
    /// Ziffern des Titels. „Teil 1“ und „Teil 2“ sind sich ähnlich, aber nicht dasselbe.
    digits: Vec<char>,
    markers: BTreeSet<&'static str>,
}

fn years_close(a: Option<i64>, b: Option<i64>, tolerance: i64) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (a - b).abs() <= tolerance,
        _ => true,
    }
}

/// Ein Review aus der Cochrane Library: DOI unter 10.1002/14651858 oder „Cochrane“ im Namen der Zeitschrift.
fn is_cochrane(r: &DupRecord) -> bool {
    r.doi.starts_with("10.1002/14651858") || r.journal.to_lowercase().contains("cochrane")
}

/// Bewertet ein Paar nach den Regeln. `None`: kein Vorschlag.
fn judge(x: &Entry, y: &Entry, rules: &Rules) -> Option<(i64, Level, Vec<FieldMatch>)> {
    if !years_close(x.rec.year, y.rec.year, rules.year_tolerance) || x.digits != y.digits {
        return None;
    }
    let title = jaro_winkler(&x.title, &y.title);
    let filled = |a: &str, b: &str| !a.is_empty() && !b.is_empty();
    let same = |a: &str, b: &str| filled(a, b).then(|| if a == b { 100 } else { 0 });
    let doi = same(&x.rec.doi, &y.rec.doi);
    let pmid = same(&x.rec.pmid, &y.rec.pmid);
    let id_equal = doi == Some(100) || pmid == Some(100);
    let id_differs = doi == Some(0) || pmid == Some(0);
    let use_field = |f: &str| rules.uses(f);
    let authors = use_field("authors").then(|| authors_score(&x.authors, &y.authors)).flatten();
    let journal = (use_field("journal") && !x.journal.is_empty() && !y.journal.is_empty())
        .then(|| jaro_winkler(&x.journal, &y.journal));
    let volume = use_field("volume").then(|| same(&x.rec.volume, &y.rec.volume)).flatten();
    let issue = use_field("issue").then(|| same(&x.rec.issue, &y.rec.issue)).flatten();
    let pages = use_field("pages").then(|| same(&x.rec.pages, &y.rec.pages)).flatten();
    let abstract_ = use_field("abstract").then(|| abstract_score(&x.words, &y.words)).flatten();
    let years = match (x.rec.year, y.rec.year) {
        (Some(a), Some(b)) => Some(if a == b { 100 } else { 0 }),
        _ => None,
    };

    // Ein Titel ähnlich genug, und ein weiteres Feld spricht dafür.
    let supported = authors.is_some_and(|s| s >= rules.author_min)
        || abstract_.is_some_and(|s| s >= 80)
        || journal.is_some_and(|s| s >= 80)
        || id_equal
        || (title >= rules.title_safe && years == Some(100))
        // derselbe Titel, und kein Feld widerspricht (etwa ein Eintrag aus der Handsuche ohne weitere Angaben)
        || (x.title == y.title && !authors.is_some_and(|s| s < rules.author_min));
    if title < rules.title_suggest || !supported {
        return None;
    }
    // Verschiedene Kennungen sprechen gegen eine Dublette; vorgeschlagen wird das Paar dann nur bei sehr
    // ähnlichem Titel und passenden Autoren, zur Prüfung.
    if id_differs && !(title >= rules.title_safe && authors.is_some_and(|s| s >= rules.author_min)) {
        return None;
    }
    let pages_differ = volume == Some(0) || pages == Some(0);
    let marked = x.markers != y.markers;
    // Ein Cochrane-Review behält bei jeder Aktualisierung Titel, Autoren und Nummer; ein anderes Jahr heißt
    // meist eine andere Version (#54).
    let versions = years == Some(0) && (is_cochrane(x.rec) || is_cochrane(y.rec));
    let confirmed = id_equal
        || [volume, issue, pages].iter().filter(|s| **s == Some(100)).count() >= 2
        || abstract_.is_some_and(|s| s >= 90)
        || (journal.is_some_and(|s| s >= 90) && years == Some(100));
    let safe = !id_differs
        && !versions
        && !pages_differ
        && !marked
        && title >= rules.title_safe
        && authors.is_some_and(|s| s >= rules.author_min)
        && confirmed;

    let field = |name: &'static str, score: Option<i64>, against: bool| FieldMatch { field: name, score, against };
    let mut fields = vec![
        field("title", Some(title), false),
        field("year", years, years == Some(0)),
        field("doi", doi, doi == Some(0)),
        field("pmid", pmid, pmid == Some(0)),
    ];
    for (name, score, against) in [
        ("authors", authors, authors.is_some_and(|s| s < rules.author_min)),
        ("journal", journal, false),
        ("volume", volume, volume == Some(0)),
        ("issue", issue, false),
        ("pages", pages, pages == Some(0)),
        ("abstract", abstract_, false),
    ] {
        if rules.uses(name) {
            fields.push(field(name, score, against));
        }
    }
    if marked {
        fields.push(field("type", None, true));
    }
    Some((title, if safe { Level::Safe } else { Level::Check }, fields))
}

/// Kandidaten unter den Einträgen, die weder exakt noch entschieden Dublette sind. Paare, die als
/// „keine Dublette“ entschieden sind, fehlen. Sortiert: sichere zuerst, dann nach [`Candidate::evidence`], dann
/// nach Titelähnlichkeit.
///
/// Verglichen werden nur Paare aus Blöcken: gleicher normalisierter Titel, gleicher Erstautor, gleiche
/// DOI oder PMID, gleiches Jahr mit gleicher erster Seite, und Nachbarn in der Sortierung nach Titel
/// (vorwärts und rückwärts gelesen).
pub fn candidates(records: &[DupRecord], resolutions: &Resolutions, rules: &Rules) -> Vec<Candidate> {
    let entries: Vec<Entry> = records
        .iter()
        .filter(|r| r.duplicate_of.is_none() && !resolutions.is_removed(&r.id))
        .map(|rec| {
            let title = normalize_title(&rec.title);
            let digits = title.iter().copied().filter(char::is_ascii_digit).collect();
            let words = if rules.uses("abstract") {
                rec.abstract_text
                    .to_lowercase()
                    .split(|c: char| !c.is_alphanumeric())
                    .filter(|w| w.chars().count() >= 3)
                    .map(String::from)
                    .collect()
            } else {
                BTreeSet::new()
            };
            Entry {
                rec,
                title,
                authors: surnames(&rec.authors),
                journal: normalize_title(&rec.journal),
                words,
                digits,
                markers: markers(&rec.title),
            }
        })
        .filter(|e| e.title.len() >= MIN_TITLE)
        .collect();

    let mut pairs: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut add = |i: usize, j: usize| {
        if i != j {
            pairs.insert((i.min(j), i.max(j)));
        }
    };
    // Blöcke nach einem Schlüssel; große Blöcke nur als Nachbarn in der Sortierung nach Titel.
    let mut block = |key: &dyn Fn(&Entry) -> Option<String>| {
        let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, e) in entries.iter().enumerate() {
            if let Some(k) = key(e).filter(|k| !k.is_empty()) {
                groups.entry(k).or_default().push(i);
            }
        }
        for mut group in groups.into_values() {
            let reach = if group.len() > FULL_GROUP {
                group.sort_by(|x, y| entries[*x].title.cmp(&entries[*y].title));
                GROUP_WINDOW
            } else {
                group.len()
            };
            for (n, i) in group.iter().enumerate() {
                for j in group.iter().skip(n + 1).take(reach) {
                    add(*i, *j);
                }
            }
        }
    };
    block(&|e| Some(e.title.iter().collect()));
    block(&|e| e.authors.first().cloned());
    block(&|e| Some(e.rec.doi.clone()));
    block(&|e| Some(e.rec.pmid.clone()));
    block(&|e| (!e.rec.pages.is_empty()).then(|| format!("{:?}|{}", e.rec.year, e.rec.pages)));
    let mut forward: Vec<usize> = (0..entries.len()).collect();
    forward.sort_by(|x, y| entries[*x].title.cmp(&entries[*y].title));
    let mut backward: Vec<usize> = (0..entries.len()).collect();
    backward.sort_by(|x, y| entries[*x].title.iter().rev().cmp(entries[*y].title.iter().rev()));
    for order in [forward, backward] {
        for (n, i) in order.iter().enumerate() {
            for j in order.iter().skip(n + 1).take(WINDOW) {
                add(*i, *j);
            }
        }
    }

    let mut out: Vec<Candidate> = Vec::new();
    for (i, j) in pairs {
        let (x, y) = (&entries[i], &entries[j]);
        let pair = pair_key(x.rec.id, y.rec.id);
        if resolutions.distinct.contains(&pair) {
            continue;
        }
        if let Some((similarity, level, fields)) = judge(x, y, rules) {
            out.push(Candidate { a: pair.0, b: pair.1, similarity, level, fields });
        }
    }
    // Sichere zuerst, dann was die Felder am meisten stützen: In den Datensätzen von ASySD ordnet das die
    // Paare zum Prüfen weit besser als die Titelähnlichkeit allein (AUC 0,946–0,998 gegen 0,32–0,96).
    out.sort_by(|x, y| {
        y.level
            .cmp(&x.level)
            .then(y.evidence().cmp(&x.evidence()))
            .then(y.similarity.cmp(&x.similarity))
            .then(x.a.cmp(&y.a))
            .then(x.b.cmp(&y.b))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: u128, title: &str, authors: &str, year: Option<i64>, doi: &str) -> DupRecord {
        DupRecord {
            id: Uuid::from_u128(n),
            title: title.into(),
            authors: authors.into(),
            year,
            doi: doi.into(),
            ..Default::default()
        }
    }

    fn find(keys: &[DupRecord], resolutions: &Resolutions) -> Vec<Candidate> {
        candidates(keys, resolutions, &Rules::default())
    }

    fn chars(s: &str) -> Vec<char> {
        normalize_title(s)
    }

    #[test]
    fn similarity_is_the_share_of_matching_characters() {
        assert_eq!(similarity(&chars("abcdefghij"), &chars("abcdefghij"), 80), Some(100));
        assert_eq!(similarity(&chars("abcdefghij"), &chars("abcdefghix"), 80), Some(90));
        assert_eq!(similarity(&chars("abcdefghij"), &chars("abcdefgh"), 80), Some(80));
        assert_eq!(similarity(&chars("abcdefghij"), &chars("zzzzzzzzzz"), 80), None);
        assert_eq!(similarity(&chars("abcdefghij"), &chars("abc"), 80), None);
        assert_eq!(similarity(&[], &[], 80), None);
    }

    #[test]
    fn first_author_reads_both_name_orders() {
        assert_eq!(first_author("Müller, Anna; Schmidt, Ben"), "müller");
        assert_eq!(first_author("Anna Müller; Ben Schmidt"), "müller");
        assert_eq!(first_author("van der Berg, C."), "vanderberg");
        assert_eq!(first_author(""), "");
        // Vancouver-Schreibweise: Nachname, dann Initialen
        assert_eq!(first_author("Smith J; Jones AB"), "smith");
        assert_eq!(first_author("van der Berg C."), "vanderberg");
        assert_eq!(first_author("Lindqvist P-O"), "lindqvist");
        assert_eq!(surnames("Garcia M; Okafor N"), surnames("Garcia, Maria; Okafor, Ngozi"));
        assert_ne!(surnames("Garcia M; Okafor N"), surnames("Zhang M; Li N"));
    }

    #[test]
    fn same_article_with_and_without_doi_is_a_candidate() {
        let keys = [
            key(1, "Migraine treatment in adults: a trial", "Lee, K.", Some(2020), "10.1/x"),
            key(2, "Migraine Treatment in Adults - A Trial.", "Lee, Kim", Some(2021), ""),
            key(3, "Migraine treatment in adults: a trial", "Lee, K.", Some(2020), "10.1/other"),
            key(4, "Something entirely different about sleep", "Lee, K.", Some(2020), ""),
        ];
        let found = find(&keys, &Resolutions::default());
        let pairs: Vec<(u128, u128, Level)> = found.iter().map(|c| (c.a.as_u128(), c.b.as_u128(), c.level)).collect();
        // 2 passt zu beiden; 1 und 3 haben verschiedene DOIs und gehen nur zur Prüfung. Sicher ist keines:
        // Außer Titel und Autor bestätigt nichts.
        assert_eq!(pairs.len(), 3);
        assert!(pairs.iter().all(|p| p.2 == Level::Check));
        let differ = found.iter().find(|c| (c.a.as_u128(), c.b.as_u128()) == (1, 3)).unwrap();
        assert!(differ.fields.iter().any(|f| f.field == "doi" && f.against));
    }

    #[test]
    fn similar_titles_need_the_same_author_or_a_near_match() {
        let keys = [
            key(1, "Effects of yoga on chronic low back pain in adults", "Chen, L.", Some(2019), ""),
            key(2, "Effect of yoga on chronic low back pain in older adults", "Chen, L.", Some(2019), ""),
            key(3, "Effect of yoga on chronic low back pain in older adults", "Okafor, N.", Some(2015), ""),
            key(4, "Effects of yoga on chronic low back pain in adults.", "", Some(2019), ""),
        ];
        let found = find(&keys, &Resolutions::default());
        let pairs: BTreeSet<(u128, u128)> = found.iter().map(|c| (c.a.as_u128(), c.b.as_u128())).collect();
        // 1–2: gleicher Erstautor und ähnlich; 1–4: gleicher Titel; 2–4: sehr ähnlich im selben Jahr;
        // 3: vier Jahre später.
        assert_eq!(pairs, BTreeSet::from([(1, 2), (1, 4), (2, 4)]));
        assert!(found.iter().find(|c| c.b.as_u128() == 2).unwrap().similarity < 100);
    }

    #[test]
    fn titles_that_differ_in_a_number_are_not_candidates() {
        let keys = [
            key(1, "Guideline for migraine prophylaxis: part 1 of the series", "Roy, S.", Some(2020), ""),
            key(2, "Guideline for migraine prophylaxis: part 2 of the series", "Roy, S.", Some(2020), ""),
        ];
        assert!(find(&keys, &Resolutions::default()).is_empty());
    }

    #[test]
    fn short_titles_and_resolved_records_are_left_out() {
        let mut exact = key(3, "A long enough title about headache", "A, B", Some(2020), "");
        exact.duplicate_of = Some(Uuid::from_u128(1));
        let keys = [
            key(1, "A long enough title about headache", "A, B", Some(2020), ""),
            key(2, "A long enough title about headache", "A, B", Some(2020), ""),
            exact,
            key(4, "Editorial", "", Some(2020), ""),
            key(5, "Editorial", "", Some(2020), ""),
        ];
        assert_eq!(find(&keys, &Resolutions::default()).len(), 1);
        let mut resolutions = Resolutions::default();
        resolutions.distinct.insert((Uuid::from_u128(1), Uuid::from_u128(2)));
        assert!(find(&keys, &resolutions).is_empty());
        let mut resolutions = Resolutions::default();
        resolutions.removed.insert(Uuid::from_u128(2), Uuid::from_u128(1));
        assert!(find(&keys, &resolutions).is_empty());
    }

    #[test]
    fn jaro_winkler_gives_the_textbook_values() {
        let jw = |a: &str, b: &str| jaro_winkler(&a.chars().collect::<Vec<_>>(), &b.chars().collect::<Vec<_>>());
        assert_eq!(jw("martha", "marhta"), 96);
        assert_eq!(jw("dwayne", "duane"), 84);
        assert_eq!(jw("dixon", "dicksonx"), 81);
        assert_eq!(jw("abc", "abc"), 100);
        assert_eq!(jw("abc", "xyz"), 0);
        assert_eq!(jw("", "abc"), 0);
    }

    fn full(n: u128, title: &str, doi: &str, pages: &str, volume: &str) -> DupRecord {
        DupRecord {
            id: Uuid::from_u128(n),
            title: title.into(),
            authors: "Garcia, M.; Okafor, N.; Lindqvist, P.".into(),
            year: Some(2021),
            journal: "Journal of Headache and Pain".into(),
            abstract_text: "Background: migraine in children is common. Methods: we randomised forty schools.".into(),
            doi: doi.into(),
            volume: volume.into(),
            pages: pages.into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_pair_is_safe_only_when_a_further_field_confirms_and_nothing_objects() {
        let title = "School-based migraine education for children: a cluster randomised trial";
        let keys = [full(1, title, "10.1/a", "112", "22"), full(2, title, "", "112", "22")];
        let found = find(&keys, &Resolutions::default());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].level, Level::Safe);
        // eine andere erste Seite spricht dagegen: nur noch zur Prüfung
        let keys = [full(1, title, "10.1/a", "112", "22"), full(2, title, "", "350", "22")];
        let found = find(&keys, &Resolutions::default());
        assert_eq!(found[0].level, Level::Check);
        assert!(found[0].fields.iter().any(|f| f.field == "pages" && f.against));
        // ein Erratum auf nur einer Seite ebenso
        let keys = [full(1, title, "", "112", "22"), full(2, &format!("Erratum: {title}"), "", "112", "22")];
        assert!(find(&keys, &Resolutions::default()).iter().all(|c| c.level == Level::Check));
    }

    #[test]
    fn the_rules_decide_what_is_compared_and_how_strict() {
        let title = "School-based migraine education for children: a cluster randomised trial";
        let keys = [full(1, title, "", "112", "22"), full(2, title, "", "112", "22")];
        let mut rules = Rules::default();
        assert_eq!(candidates(&keys, &Resolutions::default(), &rules)[0].level, Level::Safe);
        // ohne Band, Seiten, Abstract und Zeitschrift bestätigt nichts mehr
        rules.fields = vec!["authors".into(), "issue".into()];
        let found = candidates(&keys, &Resolutions::default(), &rules);
        assert_eq!(found[0].level, Level::Check);
        assert!(found[0].fields.iter().all(|f| f.field != "abstract"));
        // Schwellen und Felder werden geprüft
        assert!(Rules { title_safe: 80, ..Rules::default() }.check().is_err());
        assert!(Rules { fields: vec!["colour".into()], ..Rules::default() }.check().is_err());
        assert!(Rules { preset: "custom".into(), title_suggest: 70, ..Rules::default() }.check().is_ok());
        assert_eq!(Rules::preset("careful").unwrap().title_safe, 97);
    }

    #[test]
    fn volume_issue_and_first_page_come_from_every_format() {
        let ris = DupRecord::default().with_raw(&serde_json::json!({"VL": "22", "IS": "3", "SP": "112"}));
        let nbib = DupRecord::default().with_raw(&serde_json::json!({"VI": "22", "IP": "3", "PG": "112-9"}));
        let bib =
            DupRecord::default().with_raw(&serde_json::json!({"volume": "22", "number": "3", "pages": "112--119"}));
        for r in [ris, nbib, bib] {
            assert_eq!((r.volume.as_str(), r.issue.as_str(), r.pages.as_str()), ("22", "3", "112"));
        }
    }

    #[test]
    fn versions_of_a_cochrane_review_are_never_safe() {
        let version = |n: u128, year: i64| DupRecord {
            id: Uuid::from_u128(n),
            title: "Air versus oxygen for resuscitation of infants at birth".into(),
            authors: "Tan, A.; Schulze, A.; O'Donnell, C. P.; Davis, P. G.".into(),
            year: Some(year),
            journal: "Cochrane Database of Systematic Reviews".into(),
            doi: "10.1002/14651858.cd002273".into(),
            pages: "2273".into(),
            ..Default::default()
        };
        let found = find(&[version(1, 2004), version(2, 2005)], &Resolutions::default());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].level, Level::Check);
        assert_eq!(find(&[version(1, 2005), version(2, 2005)], &Resolutions::default())[0].level, Level::Safe);
    }

    #[test]
    fn chains_end_at_the_kept_record_and_never_loop() {
        let id = Uuid::from_u128;
        let mut resolutions = Resolutions::default();
        resolutions.removed.insert(id(1), id(2));
        resolutions.removed.insert(id(2), id(3));
        assert_eq!(resolutions.kept(&id(1)), id(3));
        assert_eq!(resolutions.kept(&id(3)), id(3));
        resolutions.removed.insert(id(3), id(1));
        // Ein Kreis kann über `build` nicht entstehen; `kept` hält trotzdem an.
        let _ = resolutions.kept(&id(1));
    }
}
