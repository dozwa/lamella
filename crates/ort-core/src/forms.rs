//! Formulare: Felder mit Versionen, Werte je Person und Quelle, Abgleich je Feld.
//!
//! Ein Formular (`FormVersionPublished`) hat einen Zweck (`charting` oder `appraisal`) und Versionen
//! mit Feldern. `FormConfirmed` hält fest, dass die Leitung eine Version nach dem Pilot bestätigt hat;
//! danach braucht jede Änderung eine Begründung. Ein Feld behält seinen Typ über alle Versionen.
//!
//! Eine Formular-Stufe weist den Haupteintrag jeder eingeschlossenen Quelle zu. Jeder Wert ist ein
//! `FormValueRecorded` in der Kette der Stufe und damit verblindbar; es gilt der neueste Wert je
//! Person, Quelle und Feld. `FormEntryCompleted` meldet eine Quelle als fertig, erst dann geht sie in
//! den Abgleich. `FormConsensusRecorded` legt nach dem Entblinden den geklärten Wert eines Feldes fest.
//!
//! Zwei Arten zu arbeiten, je nach Auswahlregel der Stufe:
//! - `unanimous` (doppelt): Ab `min_reviewers` fertigen Personen wird je Feld verglichen. Verschiedene
//!   Werte sind eine Abweichung, bis ein geklärter Wert vorliegt.
//! - `single_verified` (einfach mit Prüfung): Wer zuerst abschließt, extrahiert. Eine zweite Person
//!   prüft, korrigiert über geklärte Werte und schließt als Prüfung ab.
//!
//! Gilt eine neuere Formularversion mit weiteren Pflichtfeldern, ist eine fertige Quelle
//! „nachzutragen“, bis die Felder gefüllt sind. Alles hier ist eine Projektion über das Log.

use std::collections::{BTreeMap, BTreeSet};

use rand::seq::index::sample;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::error::{conflict, forbidden, invalid, not_found, Result};
use crate::event::Event;
use crate::extraction::{AiUse, EntryAi, ExtractionInfo};
use crate::projection::{order_key, StageState};
use crate::service::{csv_field, require, stage_view, MemberView, RecordItem, Review, StageView};
use crate::service::{MANAGE_ROLES, ROLES, WRITE_ROLES};
use crate::sources::Studies;
use crate::thesaurus::TextHits;
use crate::tr;
use crate::workflow::{CheckResult, GateResult, SchemaElement, Station, Workflow};

pub const FORM_TYPES: [&str; 2] = ["FormVersionPublished", "FormConfirmed"];
pub const FIELD_TYPES: [&str; 7] = ["text", "integer", "decimal", "choice", "multi_choice", "quote", "finding"];

/// Glaubwürdigkeit eines Befunds nach JBI (Meta-Aggregation): eindeutig, glaubwürdig, nicht gestützt. Im
/// Wert stehen diese Schlüssel, angezeigt werden sie übersetzt; in Tabellen als U, C und NS.
pub const CREDIBILITY: [&str; 3] = ["unequivocal", "credible", "unsupported"];

/// Teile eines Befunds (Feldtyp `finding`): der Befund in den Worten der Autorinnen und Autoren, das
/// Belegzitat (Illustration), die Seite und die Glaubwürdigkeit.
pub const FINDING_PARTS: [&str; 4] = ["finding", "illustration", "page", "credibility"];

/// Kürzel der Glaubwürdigkeit in Tabellen, wie bei JBI üblich.
pub fn credibility_code(key: &str) -> &'static str {
    match key {
        "unequivocal" => "U",
        "credible" => "C",
        "unsupported" => "NS",
        _ => "",
    }
}
pub const PURPOSES: [&str; 2] = ["charting", "appraisal"];
/// Höchstzahl der Felder eines Formulars und der Auswahlwerte eines Feldes.
pub const MAX_FIELDS: usize = 200;
/// Längster Wert eines Feldes in Zeichen.
pub const MAX_VALUE: usize = 20_000;
/// Stichprobe einer Formular-Stufe je Quellenart, wenn die Vorlage nichts nennt.
pub const PILOT_PER_TYPE: i64 = 2;
/// Höchstzahl der Einträge einer wiederholbaren Gruppe je Quelle und Person.
pub const MAX_INSTANCES: i64 = 50;
/// Längste Bezeichnung eines Eintrags einer wiederholbaren Gruppe.
pub const MAX_INSTANCE_LABEL: usize = 200;

type Check = std::result::Result<(), String>;

// ---------------------------------------------------------------- Felder und Werte

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
    /// Einer aus [`FIELD_TYPES`].
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub required: bool,
    /// Überschrift, unter der das Feld im Formular steht.
    #[serde(default)]
    pub group: String,
    /// Wie das Feld ausgewertet werden soll (Analyseplan).
    #[serde(default)]
    pub analysis: String,
    /// Auswahlwerte bei `choice` und `multi_choice`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// Die Felder dieses Abschnitts gibt es je Quelle mehrmals (Arm, Zeitpunkt, Endpunkt). Das erste Feld
    /// des Abschnitts ist die Bezeichnung des Eintrags; über sie werden die Einträge verschiedener
    /// Personen einander zugeordnet.
    #[serde(default, skip_serializing_if = "is_false")]
    pub repeat: bool,
    /// Bei Bewertungen: Das Feld ist das Urteil einer Domäne (`domain`) oder das Gesamturteil (`overall`).
    /// Nur bei `choice`; die Auswahlwerte stehen in der Reihenfolge von geringem zu hohem Risiko.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub judgement: String,
    /// Auswahlwerte eines Urteils, die kein Risiko einstufen (unklar, keine Angabe, nicht zutreffend).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unrated: Vec<String>,
    /// Die Bezeichnungen dieses wiederholbaren Abschnitts sind Primärstudien (Umbrella Review): Aus ihnen
    /// entsteht die Matrix der Überschneidungen. Nur beim ersten Feld eines wiederholbaren Abschnitts.
    #[serde(default, skip_serializing_if = "is_false")]
    pub overlap: bool,
}

/// Arten eines Urteils, siehe [`Field::judgement`].
pub const JUDGEMENTS: [&str; 2] = ["domain", "overall"];

fn is_false(value: &bool) -> bool {
    !*value
}

impl Field {
    fn has_options(&self) -> bool {
        matches!(self.kind.as_str(), "choice" | "multi_choice")
    }

    /// Stufe eines Urteils: 0 für den geringsten Wert, aufsteigend; `None` für unbewertete Werte und
    /// Felder ohne Urteil.
    pub fn level(&self, value: &str) -> Option<usize> {
        if self.judgement.is_empty() || self.unrated.iter().any(|u| u == value) {
            return None;
        }
        self.options.iter().filter(|o| !self.unrated.contains(o)).position(|o| o == value)
    }

    /// Zahl der Stufen eines Urteils ohne die unbewerteten Werte.
    pub fn levels(&self) -> usize {
        self.options.iter().filter(|o| !self.unrated.contains(o)).count()
    }
}

/// Ein wiederholbarer Abschnitt: Kennung ist der Schlüssel seines ersten Feldes, der Bezeichnung.
#[derive(Clone, Debug)]
pub struct Section<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub fields: Vec<&'a Field>,
}

/// Die wiederholbaren Abschnitte eines Formulars, in der Reihenfolge der Felder.
pub fn sections(fields: &[Field]) -> Vec<Section<'_>> {
    let mut out: Vec<Section> = Vec::new();
    for f in fields.iter().filter(|f| f.repeat) {
        match out.last_mut() {
            Some(last) if last.name == f.group => last.fields.push(f),
            _ => out.push(Section { id: &f.key, name: &f.group, fields: vec![f] }),
        }
    }
    out
}

/// Der wiederholbare Abschnitt, zu dem ein Feld gehört.
pub fn section_of<'a>(fields: &'a [Field], key: &str) -> Option<Section<'a>> {
    sections(fields).into_iter().find(|s| s.fields.iter().any(|f| f.key == key))
}

/// Vergleichsform einer Bezeichnung: gefaltet, ohne Groß- und Kleinschreibung und Akzente.
pub fn instance_key(label: &str) -> String {
    crate::thesaurus::label_key(label).unwrap_or_else(|| label.trim().to_lowercase())
}

/// Startformular einer Vorlage oder ein mitgeliefertes Instrument der Bewertung.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Starter {
    /// Schlüssel eines mitgelieferten Instruments; leer bei Startformularen einer Vorlage.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    pub purpose: String,
    pub name: String,
    /// Woher das Gerüst stammt und wo das Original steht (Signalfragen, Entscheidungsregeln).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    pub fields: Vec<Field>,
}

/// Schlüssel eines Feldes: Kleinbuchstaben, Ziffern und Unterstrich, höchstens 40 Zeichen.
pub fn valid_key(key: &str) -> bool {
    (1..=40).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub fn check_fields(fields: &[Field]) -> Check {
    if fields.is_empty() || fields.len() > MAX_FIELDS {
        return Err(tr!("Ein Formular hat 1 bis {} Felder.", MAX_FIELDS));
    }
    let mut keys = BTreeSet::new();
    for f in fields {
        if !valid_key(&f.key) {
            return Err(tr!("Der Schlüssel „{}“ braucht 1 bis 40 Kleinbuchstaben, Ziffern oder Unterstriche.", f.key));
        }
        if !keys.insert(f.key.as_str()) {
            return Err(tr!("Der Schlüssel „{}“ kommt mehrfach vor.", f.key));
        }
        if f.label.trim().is_empty() {
            return Err(tr!("Dem Feld „{}“ fehlt der Name.", f.key));
        }
        if !FIELD_TYPES.contains(&f.kind.as_str()) {
            return Err(tr!("Feld „{}“: unbekannter Typ „{}“.", f.label, f.kind));
        }
        if f.has_options() {
            let distinct: BTreeSet<&str> = f.options.iter().map(|o| o.trim()).collect();
            if f.options.is_empty() || f.options.len() > MAX_FIELDS {
                return Err(tr!("Feld „{}“: Eine Auswahl braucht 1 bis {} Werte.", f.label, MAX_FIELDS));
            }
            if distinct.len() != f.options.len() || distinct.contains("") {
                return Err(tr!("Feld „{}“: Die Auswahlwerte müssen verschieden und nicht leer sein.", f.label));
            }
        }
        check_judgement(f)?;
    }
    check_sections(fields)?;
    if fields.iter().any(|f| f.overlap && !f.repeat) {
        return Err(tr!("Primärstudien markiert nur das erste Feld eines wiederholbaren Abschnitts."));
    }
    if fields.iter().filter(|f| f.overlap).count() > 1 {
        return Err(tr!("Ein Formular hat höchstens einen Abschnitt mit Primärstudien."));
    }
    // Ein Gesamturteil je Formular, in wiederholbaren Abschnitten eines je Eintrag.
    let overall = |list: Vec<&Field>| list.iter().filter(|f| f.judgement == "overall").count() <= 1;
    if !overall(fields.iter().filter(|f| !f.repeat).collect())
        || !sections(fields).into_iter().all(|s| overall(s.fields))
    {
        return Err(tr!("Ein Formular hat höchstens ein Gesamturteil, ein wiederholbarer Abschnitt eines je Eintrag."));
    }
    Ok(())
}

fn check_judgement(f: &Field) -> Check {
    if f.judgement.is_empty() {
        return match f.unrated.is_empty() {
            true => Ok(()),
            false => Err(tr!("Feld „{}“: Unbewertete Werte gibt es nur bei einem Urteil.", f.label)),
        };
    }
    if !JUDGEMENTS.contains(&f.judgement.as_str()) {
        return Err(tr!("Feld „{}“: unbekannte Art des Urteils „{}“.", f.label, f.judgement));
    }
    if f.kind != "choice" {
        return Err(tr!("Feld „{}“: Ein Urteil ist eine Auswahl mit genau einem Wert.", f.label));
    }
    if f.unrated.iter().any(|u| !f.options.contains(u)) {
        return Err(tr!("Feld „{}“: Unbewertete Werte müssen Auswahlwerte sein.", f.label));
    }
    if f.levels() < 2 {
        return Err(tr!("Feld „{}“: Ein Urteil braucht mindestens zwei Stufen.", f.label));
    }
    Ok(())
}

/// Regeln wiederholbarer Abschnitte: unter einer Überschrift, zusammenhängend, alle Felder des Abschnitts
/// gleich, das erste Feld ist die Bezeichnung (Text, Pflicht).
fn check_sections(fields: &[Field]) -> Check {
    for (index, f) in fields.iter().enumerate() {
        let first = index == 0 || fields[index - 1].group != f.group;
        if !first && fields[index - 1].repeat != f.repeat {
            return Err(tr!("Im Abschnitt „{}“ sind alle Felder wiederholbar oder keines.", f.group));
        }
        if !f.repeat {
            continue;
        }
        if f.group.trim().is_empty() {
            return Err(tr!("Das wiederholbare Feld „{}“ braucht einen Abschnitt.", f.label));
        }
        if first && fields[..index].iter().any(|g| g.group == f.group) {
            return Err(tr!("Die Felder des wiederholbaren Abschnitts „{}“ stehen zusammen.", f.group));
        }
        if f.overlap && !first {
            return Err(tr!(
                "Feld „{}“: Primärstudien markiert nur das erste Feld eines wiederholbaren Abschnitts.",
                f.label
            ));
        }
        if first && !(f.kind == "text" && f.required) {
            return Err(tr!(
                "Das erste Feld des wiederholbaren Abschnitts „{}“ ist die Bezeichnung des Eintrags: ein Textfeld mit Pflicht.",
                f.group
            ));
        }
    }
    Ok(())
}

pub fn check_starter(starter: &Starter) -> Check {
    if !PURPOSES.contains(&starter.purpose.as_str()) {
        return Err(tr!("Formular „{}“: unbekannter Zweck „{}“.", starter.name, starter.purpose));
    }
    if starter.name.trim().is_empty() {
        return Err(tr!("Einem Formular der Vorlage fehlt der Name."));
    }
    check_fields(&starter.fields)
}

/// Form eines Wertes ohne Blick aufs Formular: leer, Text, ganze Zahl oder Liste von Texten.
pub fn check_shape(value: &Value) -> Check {
    let short = |s: &str| s.chars().count() <= MAX_VALUE;
    match value {
        // Ein Befund: Texte, Seite als ganze Zahl, Glaubwürdigkeit als Schlüssel.
        Value::Object(parts) if parts.keys().all(|k| FINDING_PARTS.contains(&k.as_str())) => {
            let fine = parts.iter().all(|(k, v)| match (k.as_str(), v) {
                (_, Value::Null) => true,
                ("page", Value::Number(n)) => n.as_i64().is_some_and(|n| n >= 1),
                ("credibility", Value::String(s)) => CREDIBILITY.contains(&s.as_str()),
                ("finding" | "illustration", Value::String(s)) => short(s),
                _ => false,
            });
            match fine {
                true => Ok(()),
                false => Err(tr!("Ein Befund hat Text, Belegzitat, Seite und eine bekannte Glaubwürdigkeit.")),
            }
        }
        Value::Null => Ok(()),
        Value::String(s) if short(s) => Ok(()),
        Value::String(_) => Err(tr!("Ein Wert hat höchstens {} Zeichen.", MAX_VALUE)),
        Value::Number(n) if n.is_i64() => Ok(()),
        Value::Array(items) if items.len() <= MAX_FIELDS && items.iter().all(|i| i.as_str().is_some_and(short)) => {
            Ok(())
        }
        _ => Err(tr!("Ein Wert ist leer, ein Text, eine ganze Zahl oder eine Liste von Texten.")),
    }
}

/// Dezimalzahl als Text: Ziffern, höchstens ein Komma oder Punkt, Vorzeichen erlaubt.
fn is_decimal(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let mut parts = digits.splitn(2, [',', '.']);
    let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    parts.next().is_some_and(all_digits) && parts.next().is_none_or(all_digits)
}

/// Ob ein Wert zum Feld passt. Leer passt immer; Pflichtfelder prüft erst der Abschluss.
pub fn check_value(field: &Field, value: &Value) -> Check {
    check_shape(value)?;
    let label = &field.label;
    match (field.kind.as_str(), value) {
        (_, Value::Null) => Ok(()),
        ("text" | "quote", Value::String(_)) => Ok(()),
        ("finding", Value::Object(parts))
            if parts.get("finding").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty()) =>
        {
            Ok(())
        }
        ("finding", _) => Err(tr!("Feld „{}“ erwartet einen Befund mit Text.", label)),
        ("integer", Value::Number(_)) => Ok(()),
        ("integer", _) => Err(tr!("Feld „{}“ erwartet eine ganze Zahl.", label)),
        ("decimal", Value::String(s)) if is_decimal(s) => Ok(()),
        ("decimal", _) => Err(tr!("Feld „{}“ erwartet eine Zahl wie 12,5.", label)),
        ("choice", Value::String(s)) if field.options.contains(s) => Ok(()),
        ("choice", _) => Err(tr!("Feld „{}“: Der Wert steht nicht in der Auswahl.", label)),
        ("multi_choice", Value::Array(items)) => {
            let known = items.iter().all(|i| i.as_str().is_some_and(|s| field.options.iter().any(|o| o == s)));
            match known {
                true => Ok(()),
                false => Err(tr!("Feld „{}“: Ein Wert steht nicht in der Auswahl.", label)),
            }
        }
        _ => Err(tr!("Feld „{}“: Der Wert passt nicht zum Typ des Feldes.", label)),
    }
}

/// Einheitliche Form zum Speichern und Vergleichen: Text ohne Rand, Listen sortiert und ohne
/// Doppelte, Leeres als `null`.
pub fn normal(value: &Value) -> Value {
    match value {
        // Befund: Texte ohne Rand, leere Teile weg; ohne Befundtext ist der Wert leer.
        Value::Object(parts) => {
            let kept: serde_json::Map<String, Value> = parts
                .iter()
                .filter_map(|(k, v)| match normal(v) {
                    Value::Null => None,
                    v => Some((k.clone(), v)),
                })
                .collect();
            match kept.contains_key("finding") {
                true => Value::Object(kept),
                false => Value::Null,
            }
        }
        Value::String(s) if s.trim().is_empty() => Value::Null,
        Value::String(s) => Value::String(s.trim().to_string()),
        Value::Array(items) => {
            let set: BTreeSet<&str> = items.iter().filter_map(Value::as_str).filter(|s| !s.is_empty()).collect();
            match set.is_empty() {
                true => Value::Null,
                false => json!(set),
            }
        }
        other => other.clone(),
    }
}

/// Wert als Text für Tabelle und Export.
pub fn show(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(items) => items.iter().map(show).collect::<Vec<_>>().join("; "),
        Value::Object(parts) => {
            let text = |k: &str| parts.get(k).and_then(Value::as_str).unwrap_or_default();
            let mut out = text("finding").to_string();
            // Ein Zitat, das schon Anführungszeichen trägt, bekommt keine zweiten.
            let quote = text("illustration").trim().trim_matches(|c| "\"'„“”‚‘’«»".contains(c)).trim();
            if !quote.is_empty() {
                out.push_str(&format!(" „{quote}“"));
            }
            if let Some(page) = parts.get("page").and_then(Value::as_i64) {
                out.push_str(&tr!(" (S. {})", page));
            }
            let code = credibility_code(text("credibility"));
            if !code.is_empty() {
                out.push_str(&format!(" [{code}]"));
            }
            out
        }
        other => other.to_string(),
    }
}

/// Stelle im Volltext, aus der ein Wert stammt: `{page}` und optional `highlight` (ID einer Markierung).
pub fn check_source(source: &Value) -> Check {
    let Some(map) = source.as_object() else {
        return Err(tr!("Die Quelle eines Wertes nennt Seite und Markierung."));
    };
    if !map.get("page").and_then(Value::as_i64).is_some_and(|p| p >= 1) {
        return Err(tr!("Die Quelle eines Wertes nennt keine gültige Seite."));
    }
    match map.get("highlight") {
        None | Some(Value::Null) => {}
        Some(Value::String(id)) if Uuid::parse_str(id).is_ok() => {}
        Some(_) => return Err(tr!("Die Quelle eines Wertes nennt keine gültige Markierung.")),
    }
    if map.keys().any(|k| k != "page" && k != "highlight") {
        return Err(tr!("Die Quelle eines Wertes nennt nur Seite und Markierung."));
    }
    Ok(())
}

/// Platz eines Wertes als Text: Schlüssel, bei Einträgen wiederholbarer Abschnitte mit `#nummer`.
pub fn valid_slot(slot: &str) -> bool {
    match slot.split_once('#') {
        None => valid_key(slot),
        Some((key, n)) => valid_key(key) && n.parse::<i64>().is_ok_and(|n| (1..=MAX_INSTANCES).contains(&n)),
    }
}

/// Feld und Nummer eines Platzes; ohne `#` die Nummer 0.
pub fn split_slot(slot: &str) -> (&str, i64) {
    match slot.split_once('#') {
        Some((key, n)) => (key, n.parse().unwrap_or(0)),
        None => (slot, 0),
    }
}

/// Ob der Index eines Wertes zum Feld passt: 0 bei gewöhnlichen Feldern, 1 bis [`MAX_INSTANCES`] bei
/// wiederholbaren.
pub fn check_index(field: &Field, index: i64) -> Check {
    match (field.repeat, index) {
        (false, 0) => Ok(()),
        (false, _) => Err(tr!("Feld „{}“ ist nicht wiederholbar.", field.label)),
        (true, 1..=MAX_INSTANCES) => Ok(()),
        (true, _) => Err(tr!("Feld „{}“: Ein Eintrag hat eine Nummer von 1 bis {}.", field.label, MAX_INSTANCES)),
    }
}

/// Platz eines Wertes: das Feld, bei wiederholten Gruppen mit Index.
pub fn slot(field: &str, group_index: i64) -> String {
    match group_index {
        0 => field.to_string(),
        n => format!("{field}#{n}"),
    }
}

// ---------------------------------------------------------------- Formulare aus dem Log

#[derive(Clone, Debug, Serialize)]
pub struct FormVersion {
    pub version: i64,
    pub name: String,
    pub fields: Vec<Field>,
    pub change_note: String,
    pub published_at: String,
    pub published_by: Uuid,
    /// Die Leitung hat diese Version bestätigt.
    pub confirmed: bool,
    /// Veröffentlicht, nachdem das Formular schon bestätigt war: eine Änderung nach dem Pilot.
    pub after_confirmation: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Form {
    pub id: Uuid,
    pub purpose: String,
    /// Aufsteigend; nie leer.
    pub versions: Vec<FormVersion>,
    pub confirmed: bool,
}

impl Form {
    pub fn current(&self) -> &FormVersion {
        self.versions.last().expect("ein Formular hat mindestens eine Version")
    }

    /// Feld mit diesem Schlüssel aus der neuesten Version, die es kennt.
    pub fn field(&self, key: &str) -> Option<&Field> {
        self.versions.iter().rev().find_map(|v| v.fields.iter().find(|f| f.key == key))
    }
}

/// Alle Formulare eines Reviews in der Reihenfolge ihrer ersten Veröffentlichung.
#[derive(Clone, Debug, Default)]
pub struct Forms {
    pub list: Vec<Form>,
}

impl Forms {
    pub fn build(events: &[Event]) -> Forms {
        let mut sorted: Vec<&Event> = events.iter().collect();
        sorted.sort_by(|a, b| order_key(a).cmp(&order_key(b)));
        let mut forms = Forms::default();
        for e in sorted {
            let Some(id) = e.payload_str("form_id").and_then(|s| Uuid::parse_str(s).ok()) else { continue };
            let version = e.payload.get("version").and_then(Value::as_i64).unwrap_or(0);
            match e.event_type.as_str() {
                "FormVersionPublished" => {
                    let fields: Option<Vec<Field>> =
                        e.payload.get("fields").and_then(|f| serde_json::from_value(f.clone()).ok());
                    let Some(fields) = fields else { continue };
                    let index = match forms.list.iter().position(|f| f.id == id) {
                        Some(index) => index,
                        None => {
                            let purpose = e.payload_str("purpose").unwrap_or("charting").to_string();
                            forms.list.push(Form { id, purpose, versions: Vec::new(), confirmed: false });
                            forms.list.len() - 1
                        }
                    };
                    let form = &mut forms.list[index];
                    // Bei gleicher Nummer gilt die später veröffentlichte Version.
                    form.versions.retain(|v| v.version != version);
                    form.versions.push(FormVersion {
                        version,
                        name: e.payload_str("name").unwrap_or_default().to_string(),
                        fields,
                        change_note: e.payload_str("change_note").unwrap_or_default().to_string(),
                        published_at: e.occurred_at.clone(),
                        published_by: e.actor_id,
                        confirmed: false,
                        after_confirmation: form.confirmed,
                    });
                    form.versions.sort_by_key(|v| v.version);
                }
                "FormConfirmed" => {
                    let Some(form) = forms.list.iter_mut().find(|f| f.id == id) else { continue };
                    if let Some(v) = form.versions.iter_mut().find(|v| v.version == version) {
                        v.confirmed = true;
                        form.confirmed = true;
                    }
                }
                _ => {}
            }
        }
        forms
    }

    pub fn get(&self, id: &Uuid) -> Option<&Form> {
        self.list.iter().find(|f| f.id == *id)
    }

    /// Feld, wie es die genannte Version eines Formulars kennt.
    pub fn field_in(&self, form: &Uuid, version: i64, key: &str) -> Option<&Field> {
        let version = self.get(form)?.versions.iter().find(|v| v.version == version)?;
        version.fields.iter().find(|f| f.key == key)
    }

    /// Zwecke, für die ein bestätigtes Formular vorliegt.
    pub fn confirmed_purposes(&self) -> BTreeSet<String> {
        self.list.iter().filter(|f| f.confirmed).map(|f| f.purpose.clone()).collect()
    }
}

// ---------------------------------------------------------------- Werte einer Stufe

#[derive(Clone, Debug)]
pub struct Completion {
    pub form_version: i64,
    /// Zeit am Eintrag in Sekunden, von der Oberfläche gemessen.
    pub seconds: Option<i64>,
    /// Abschluss einer Prüfung statt einer Extraktion.
    pub verify: bool,
    at: String,
}

/// Werte, Abschlüsse und geklärte Werte einer Formular-Stufe.
#[derive(Clone, Debug, Default)]
pub struct FormState {
    /// (Eintrag, Person) → Platz → Wert; Leeres fehlt.
    pub values: BTreeMap<(String, Uuid), BTreeMap<String, Value>>,
    /// (Eintrag, Person) → Platz → Stelle im Volltext (`{page, highlight?}`), aus der der Wert stammt.
    pub sources: BTreeMap<(String, Uuid), BTreeMap<String, Value>>,
    pub completed: BTreeMap<(String, Uuid), Completion>,
    /// (Eintrag, Platz) → geklärter Wert; `null` heißt „geklärt: leer“. Bei wiederholbaren Feldern ist der
    /// Platz `feld@bezeichnung` (Vergleichsform der Bezeichnung).
    pub consensus: BTreeMap<(String, String), Value>,
    /// (Eintrag, Vergleichsform) → Bezeichnung, wie sie im geklärten Wert genannt ist.
    pub instance_labels: BTreeMap<(String, String), String>,
    /// (Eintrag, Person) → letzter KI-Vorschlag. Zählt in keinem Abgleich.
    pub extractions: BTreeMap<(String, Uuid), ExtractionInfo>,
}

/// Ergebnis einer Übernahme abgeglichener Pilotwerte (`Review::carry_form_values`).
#[derive(Clone, Debug, Default, Serialize)]
pub struct FormCarry {
    pub applied: bool,
    /// Quellen, deren Werte übernommen werden.
    pub n_sources: usize,
    pub n_values: usize,
    /// Quellen, zu denen es hier schon eigene Werte gibt oder die die Person nur prüft.
    pub skipped: usize,
}

/// Ein Pilot, aus dem sich Werte übernehmen lassen.
#[derive(Clone, Debug, Serialize)]
pub struct FormCarrySource {
    pub stage_id: Uuid,
    pub name: String,
    pub preview: FormCarry,
}

#[derive(Clone, Debug, Serialize)]
pub struct Given {
    pub actor_id: Uuid,
    pub name: String,
    pub value: Value,
}

#[derive(Clone, Debug, Serialize)]
pub struct Cell {
    pub field: String,
    /// `agreed`, `consensus`, `differs`, `empty` oder `mine` (nur eigene Werte, Stufe verblindet). Bei einem
    /// wiederholbaren Feld der zusammengefasste Stand seiner Einträge.
    pub status: &'static str,
    /// Gültiger Wert; `null` bei einer Abweichung, bei leeren Feldern und bei wiederholbaren Feldern.
    pub value: Value,
    /// Werte der Personen, die abgeschlossen haben.
    pub values: Vec<Given>,
    /// Bezeichnung des Eintrags, wenn die Zelle zu einem Eintrag eines wiederholbaren Abschnitts gehört.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    /// Bei einem wiederholbaren Feld: eine Zelle je Eintrag.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub instances: Vec<Cell>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Compared {
    /// `open`, `extracted` (wartet auf Prüfung), `conflict`, `incomplete` (Pflichtfeld leer) oder `done`.
    pub status: &'static str,
    pub cells: Vec<Cell>,
    pub n_completed: usize,
    /// Wer extrahiert hat; bei `single_verified` höchstens eine Person.
    pub extractors: Vec<Uuid>,
    /// Bezeichnungen, die eine Person in einem wiederholbaren Abschnitt doppelt vergeben hat.
    pub duplicates: Vec<String>,
    /// Einträge, die nur ein Teil der Personen angelegt hat und deren Bezeichnungen sich ähneln:
    /// vermutlich derselbe Befund oder dieselbe Primärstudie, verschieden benannt.
    pub similar: Vec<SimilarPair>,
}

/// Zwei ähnliche Einträge eines wiederholbaren Abschnitts aus verschiedenen Händen.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SimilarPair {
    /// Abschnitt (Schlüssel seines ersten Feldes).
    pub section: String,
    pub a: String,
    pub b: String,
    /// Ähnlichkeit der Bezeichnungen in Prozent.
    pub score: u32,
}

/// Ähnlichkeit zweier Bezeichnungen in Prozent: Anteil gemeinsamer Wörter (ab drei Zeichen, Vergleichsform,
/// grober Stamm) an allen; stecken die Wörter der einen ganz in der anderen, mindestens 80.
pub fn label_similarity(a: &str, b: &str) -> u32 {
    let (ka, kb) = (instance_key(a), instance_key(b));
    if ka.is_empty() || kb.is_empty() {
        return 0;
    }
    if ka == kb {
        return 100;
    }
    let words = |k: &str| -> BTreeSet<String> {
        // Wortstamm grob: die ersten sechs Zeichen, damit „schrumpfender“ und „schrumpft“ zusammenfallen.
        k.split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.chars().count() >= 3)
            .map(|w| w.chars().take(6).collect())
            .collect()
    };
    let (wa, wb) = (words(&ka), words(&kb));
    let union = wa.union(&wb).count();
    let jaccard = (wa.intersection(&wb).count() * 100).checked_div(union).unwrap_or(0) as u32;
    let contained = !wa.is_empty() && !wb.is_empty() && (wa.is_subset(&wb) || wb.is_subset(&wa));
    if contained {
        jaccard.max(80)
    } else {
        jaccard
    }
}

/// Ab dieser Ähnlichkeit schlägt der Abgleich zwei Einträge als mögliches Paar vor.
pub const SIMILAR_MIN: u32 = 50;

impl FormState {
    /// Baut den Zustand aus den Ereignissen einer Stufe.
    pub fn build(events: &[Event]) -> FormState {
        let mut sorted: Vec<&Event> = events.iter().collect();
        sorted.sort_by(|a, b| order_key(a).cmp(&order_key(b)));
        let mut state = FormState::default();
        for e in sorted {
            let Some(record) = e.payload_str("record_id") else { continue };
            let place = || {
                let index = e.payload.get("group_index").and_then(Value::as_i64).unwrap_or(0);
                e.payload_str("field").map(|f| slot(f, index))
            };
            let value = || normal(e.payload.get("value").unwrap_or(&Value::Null));
            let key = (record.to_string(), e.actor_id);
            match e.event_type.as_str() {
                "FormValueRecorded" => {
                    let Some(place) = place() else { continue };
                    let value = value();
                    let source = e.payload.get("source").filter(|s| !s.is_null() && !value.is_null());
                    let sources = state.sources.entry(key.clone()).or_default();
                    match source {
                        Some(source) => drop(sources.insert(place.clone(), source.clone())),
                        None => drop(sources.remove(&place)),
                    }
                    let own = state.values.entry(key).or_default();
                    match value {
                        Value::Null => drop(own.remove(&place)),
                        value => drop(own.insert(place, value)),
                    }
                }
                "FormEntryCompleted" => {
                    let completion = Completion {
                        form_version: e.payload.get("form_version").and_then(Value::as_i64).unwrap_or(0),
                        seconds: e.payload.get("seconds").and_then(Value::as_i64),
                        verify: e.payload.get("verify").and_then(Value::as_bool).unwrap_or(false),
                        at: e.occurred_at.clone(),
                    };
                    state.completed.insert(key, completion);
                }
                "FormConsensusRecorded" => {
                    let instance = e.payload_str("instance").map(str::trim).filter(|i| !i.is_empty());
                    let place = match (instance, e.payload_str("field")) {
                        (Some(label), Some(field)) => {
                            let key = instance_key(label);
                            state.instance_labels.insert((record.to_string(), key.clone()), label.to_string());
                            Some(format!("{field}@{key}"))
                        }
                        _ => place(),
                    };
                    if let Some(place) = place {
                        state.consensus.insert((record.to_string(), place), value());
                    }
                }
                // Innerhalb einer Kette in der Reihenfolge von `seq`: Der spätere Vorschlag ersetzt den früheren.
                "AiExtractionReceived" => drop(state.extractions.insert(key, ExtractionInfo::from_event(e))),
                "AiExtractionResolved" => {
                    let id = e.payload_str("suggestion").and_then(|id| Uuid::parse_str(id).ok());
                    if let Some(x) = state.extractions.get_mut(&key).filter(|x| Some(x.id) == id) {
                        let accepted = e.payload.get("accepted").and_then(Value::as_array).into_iter().flatten();
                        x.accepted = Some(accepted.filter_map(Value::as_str).map(str::to_string).collect());
                    }
                }
                _ => {}
            }
        }
        state
    }

    pub(crate) fn value_of(&self, record: &str, actor: &Uuid, field: &str) -> Value {
        self.values.get(&(record.to_string(), *actor)).and_then(|m| m.get(field)).cloned().unwrap_or(Value::Null)
    }

    /// Wer bei `single_verified` extrahiert hat: die Person mit dem ersten Abschluss, der keine
    /// Prüfung ist.
    fn extractor(&self, record: &str) -> Option<Uuid> {
        self.completed
            .iter()
            .filter(|((r, _), c)| r == record && !c.verify)
            .min_by(|a, b| (&a.1.at, a.0 .1).cmp(&(&b.1.at, b.0 .1)))
            .map(|((_, actor), _)| *actor)
    }

    /// Eigene Einträge einer Person in einem wiederholbaren Abschnitt: Index und Bezeichnung, nach Index.
    pub fn instances_of(&self, record: &str, actor: &Uuid, section: &Section) -> Vec<(i64, String)> {
        let Some(values) = self.values.get(&(record.to_string(), *actor)) else { return Vec::new() };
        let mut found: BTreeMap<i64, String> = BTreeMap::new();
        for slot in values.keys() {
            let Some((field, index)) = slot.split_once('#') else { continue };
            let Ok(index) = index.parse::<i64>() else { continue };
            if section.fields.iter().any(|f| f.key == field) {
                found.entry(index).or_default();
            }
        }
        for (index, label) in found.iter_mut() {
            *label = show(values.get(&slot(section.id, *index)).unwrap_or(&Value::Null));
        }
        found.into_iter().collect()
    }

    /// Abgleich einer Quelle über die Felder der geltenden Formularversion. Einträge wiederholbarer
    /// Abschnitte werden über ihre Bezeichnung einander zugeordnet, nicht über die Reihenfolge.
    pub fn compare(&self, record: &str, fields: &[Field], rule: &str, min_reviewers: i64) -> Compared {
        let single = rule == "single_verified";
        let done: Vec<(&Uuid, &Completion)> =
            self.completed.iter().filter(|((r, _), _)| r == record).map(|((_, a), c)| (a, c)).collect();
        let extractors: Vec<Uuid> = match single {
            true => self.extractor(record).into_iter().collect(),
            false => done.iter().filter(|(_, c)| !c.verify).map(|(a, _)| **a).collect(),
        };
        let verified = extractors.first().is_some_and(|x| done.iter().any(|(a, c)| c.verify && *a != x));
        let enough = extractors.len() >= if single { 1 } else { min_reviewers.max(1) as usize };
        let mut missing = false;
        let mut duplicates = Vec::new();
        let groups: BTreeMap<&str, Vec<(String, String, bool)>> = sections(fields)
            .iter()
            .map(|section| (section.id, self.instance_rows(record, section, &extractors, &mut duplicates)))
            .collect();
        let cells: Vec<Cell> = fields
            .iter()
            .map(|f| {
                let Some(section) = f.repeat.then(|| section_of(fields, &f.key)).flatten() else {
                    let given = |a: &Uuid| self.value_of(record, a, &f.key);
                    let cell = self.cell(record, f, &extractors, given, &f.key, None, false);
                    missing |= f.required && cell.status != "differs" && cell.value.is_null();
                    return cell;
                };
                let rows = &groups[section.id];
                let instances: Vec<Cell> = rows
                    .iter()
                    .map(|(key, label, dropped)| {
                        let index = |a: &Uuid| {
                            self.instances_of(record, a, &section).into_iter().find(|(_, l)| instance_key(l) == *key)
                        };
                        let given = |a: &Uuid| match index(a) {
                            Some((i, _)) => self.value_of(record, a, &slot(&f.key, i)),
                            None => Value::Null,
                        };
                        let place = format!("{}@{key}", f.key);
                        let label_field = f.key == section.id;
                        let cell = self.cell(record, f, &extractors, given, &place, Some(label.clone()), label_field);
                        let cell = match (dropped, label_field && cell.status == "agreed") {
                            (true, _) => Cell { status: "consensus", value: Value::Null, ..cell },
                            // Gleiche Bezeichnung in anderer Schreibweise: Es gilt die des Eintrags.
                            (false, true) => Cell { value: json!(label), ..cell },
                            (false, false) => cell,
                        };
                        missing |= !dropped && f.required && cell.status != "differs" && cell.value.is_null();
                        cell
                    })
                    .collect();
                let any = |status: &str| instances.iter().any(|c| c.status == status);
                let status = ["differs", "consensus", "agreed"].into_iter().find(|s| any(s)).unwrap_or("empty");
                Cell { field: f.key.clone(), status, value: Value::Null, values: Vec::new(), instance: None, instances }
            })
            .collect();
        let status = if !enough {
            "open"
        } else if cells.iter().any(|c| c.status == "differs") {
            "conflict"
        } else if missing || !duplicates.is_empty() {
            "incomplete"
        } else if single && !verified {
            "extracted"
        } else {
            "done"
        };
        let mut similar = Vec::new();
        if extractors.len() >= 2 {
            for section in sections(fields) {
                // Nur Einträge, die nicht alle angelegt haben und die noch nicht geklärt sind.
                let givers = |key: &str| -> BTreeSet<Uuid> {
                    extractors
                        .iter()
                        .filter(|a| self.instances_of(record, a, &section).iter().any(|(_, l)| instance_key(l) == key))
                        .copied()
                        .collect()
                };
                let open: Vec<(&String, &String, BTreeSet<Uuid>)> = groups[section.id]
                    .iter()
                    .filter(|(key, _, dropped)| {
                        !dropped && !self.consensus.contains_key(&(record.to_string(), format!("{}@{key}", section.id)))
                    })
                    .map(|(key, label, _)| (key, label, givers(key)))
                    .filter(|(_, _, by)| !by.is_empty() && by.len() < extractors.len())
                    .collect();
                for (i, (_, a, by_a)) in open.iter().enumerate() {
                    for (_, b, by_b) in &open[i + 1..] {
                        let score = label_similarity(a, b);
                        if by_a.is_disjoint(by_b) && score >= SIMILAR_MIN {
                            similar.push(SimilarPair {
                                section: section.id.to_string(),
                                a: (*a).clone(),
                                b: (*b).clone(),
                                score,
                            });
                        }
                    }
                }
            }
            similar.sort_by_key(|x| std::cmp::Reverse(x.score));
        }
        Compared { status, cells, n_completed: done.len(), extractors, duplicates, similar }
    }

    /// Ein Feld im Abgleich: Werte der Extrahierenden, geklärter Wert unter `place`. Bei der Bezeichnung
    /// eines Eintrags zählen gleiche Vergleichsformen als gleich.
    #[allow(clippy::too_many_arguments)]
    fn cell(
        &self,
        record: &str,
        f: &Field,
        extractors: &[Uuid],
        given: impl Fn(&Uuid) -> Value,
        place: &str,
        instance: Option<String>,
        label_field: bool,
    ) -> Cell {
        let values: Vec<Given> =
            extractors.iter().map(|a| Given { actor_id: *a, name: String::new(), value: given(a) }).collect();
        let distinct: BTreeSet<String> = values
            .iter()
            .map(|g| match (label_field, &g.value) {
                (true, Value::String(s)) => instance_key(s),
                (_, value) => value.to_string(),
            })
            .collect();
        let (status, value) = match self.consensus.get(&(record.to_string(), place.to_string())) {
            Some(value) => ("consensus", value.clone()),
            None if distinct.len() > 1 => ("differs", Value::Null),
            None => match values.first().map(|g| g.value.clone()) {
                Some(Value::Null) | None => ("empty", Value::Null),
                Some(value) => ("agreed", value),
            },
        };
        Cell { field: f.key.clone(), status, value, values, instance, instances: Vec::new() }
    }

    /// Einträge eines wiederholbaren Abschnitts über alle Extrahierenden und geklärten Werte:
    /// Vergleichsform, Bezeichnung und ob die Klärung den Eintrag verworfen hat. Doppelte Bezeichnungen
    /// einer Person landen in `duplicates`.
    fn instance_rows(
        &self,
        record: &str,
        section: &Section,
        extractors: &[Uuid],
        duplicates: &mut Vec<String>,
    ) -> Vec<(String, String, bool)> {
        // Vergleichsform → (kleinste Nummer, Bezeichnung). Die Reihenfolge folgt den Nummern der Personen,
        // bei gleicher Nummer der Vergleichsform; als Bezeichnung gilt die geklärte, sonst die kleinste.
        let mut found: BTreeMap<String, (i64, String)> = BTreeMap::new();
        let mut add = |key: String, index: i64, label: String| {
            let entry = found.entry(key).or_insert((index, label.clone()));
            entry.0 = entry.0.min(index);
            if label < entry.1 {
                entry.1 = label;
            }
        };
        for actor in extractors {
            let mut seen = BTreeSet::new();
            for (index, label) in self.instances_of(record, actor, section) {
                let key = instance_key(&label);
                if !seen.insert(key.clone()) && !duplicates.contains(&label) {
                    duplicates.push(label.clone());
                }
                add(key, index, label);
            }
        }
        let prefix = format!("{}@", section.id);
        let labels = |key: &str| self.instance_labels.get(&(record.to_string(), key.to_string())).cloned();
        for ((_, place), _) in self.consensus.iter().filter(|((r, _), _)| r == record) {
            let Some(key) = place.strip_prefix(&prefix) else { continue };
            add(key.to_string(), i64::MAX, labels(key).unwrap_or_default());
        }
        let mut rows: Vec<(i64, String, String, bool)> = found
            .into_iter()
            .map(|(key, (index, label))| {
                let place = format!("{}@{key}", section.id);
                let dropped = self.consensus.get(&(record.to_string(), place)).is_some_and(Value::is_null);
                let shown = self.consensus.get(&(record.to_string(), format!("{}@{key}", section.id)));
                let label = shown.and_then(Value::as_str).map(str::to_string).unwrap_or(label);
                (index, key, label, dropped)
            })
            .collect();
        rows.sort();
        rows.into_iter().map(|(_, key, label, dropped)| (key, label, dropped)).collect()
    }

    /// Pflichtfelder der geltenden Version, die einer Person bei einer Quelle fehlen; bei wiederholbaren
    /// Abschnitten je eigenem Eintrag, mit seiner Bezeichnung.
    fn missing(&self, record: &str, actor: &Uuid, fields: &[Field]) -> Vec<String> {
        let mut out: Vec<String> = fields
            .iter()
            .filter(|f| !f.repeat && f.required && self.value_of(record, actor, &f.key).is_null())
            .map(|f| f.label.clone())
            .collect();
        for section in sections(fields) {
            for (index, label) in self.instances_of(record, actor, &section) {
                for f in section.fields.iter().filter(|f| f.required) {
                    if self.value_of(record, actor, &slot(&f.key, index)).is_null() {
                        let name = if label.is_empty() { section.name.to_string() } else { label.clone() };
                        out.push(format!("{} ({name})", f.label));
                    }
                }
            }
        }
        out
    }

    /// Eigene Werte als Zellen, für eine verblindete Stufe.
    fn own_cells(&self, record: &str, me: &Uuid, fields: &[Field]) -> Vec<Cell> {
        let mine = |value: Value, f: &Field, instance: Option<String>| Cell {
            field: f.key.clone(),
            status: "mine",
            value,
            values: Vec::new(),
            instance,
            instances: Vec::new(),
        };
        fields
            .iter()
            .map(|f| match f.repeat.then(|| section_of(fields, &f.key)).flatten() {
                None => mine(self.value_of(record, me, &f.key), f, None),
                Some(section) => {
                    let instances = self
                        .instances_of(record, me, &section)
                        .into_iter()
                        .map(|(i, label)| mine(self.value_of(record, me, &slot(&f.key, i)), f, Some(label)))
                        .collect();
                    Cell { instances, ..mine(Value::Null, f, None) }
                }
            })
            .collect()
    }
}

// ---------------------------------------------------------------- Ansichten

#[derive(Clone, Debug, Serialize)]
pub struct FormsView {
    pub forms: Vec<Form>,
    /// Startformulare der Vorlage für Zwecke, zu denen es noch kein Formular gibt.
    pub starters: Vec<Starter>,
    /// Begriff der Vorlage für das Extrahieren, z. B. „Charting“.
    pub term: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct FormRef {
    pub id: Uuid,
    pub purpose: String,
    pub name: String,
    pub version: i64,
    pub fields: Vec<Field>,
    pub confirmed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct FormRow {
    pub record_id: Uuid,
    pub title: String,
    pub authors: String,
    pub year: Option<i64>,
    /// Bezeichnung des Bündels, sonst leer.
    pub label: String,
    pub source_type: String,
    /// Einträge der Quelle; mehr als einer bei einem Bündel.
    pub n_records: usize,
    /// Eigener Stand: `open`, `draft`, `completed`, `todo` (nachzutragen), `to_verify`, `locked`
    /// (jemand anderes extrahiert) oder `other` (liegt in einer Teilmenge anderer Personen).
    pub mine: &'static str,
    /// Teilmenge der Quelle, wenn die Stufe geteilt ist.
    pub subset: Option<usize>,
    /// Stand des Abgleichs; fehlt, solange die Stufe verblindet ist.
    pub status: Option<&'static str>,
    pub n_completed: Option<usize>,
    /// Je Feld der geltenden Version; verblindet nur die eigenen Werte.
    pub cells: Vec<Cell>,
    /// Runde und Stufe der Zeile; nur in der Tabelle über alle Runden.
    pub round: Option<i64>,
    pub stage_id: Option<Uuid>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct FormCounts {
    pub open: usize,
    pub extracted: usize,
    pub conflict: usize,
    pub incomplete: usize,
    pub done: usize,
}

impl FormCounts {
    fn add(&mut self, status: &str) {
        match status {
            "open" => self.open += 1,
            "extracted" => self.extracted += 1,
            "conflict" => self.conflict += 1,
            "incomplete" => self.incomplete += 1,
            _ => self.done += 1,
        }
    }
}

/// Mittlere Zeit je Quelle, nach Quellenart.
#[derive(Clone, Debug, Serialize)]
pub struct TimeRow {
    pub source_type: String,
    pub n: i64,
    pub seconds: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct FormStageView {
    pub stage: StageView,
    pub role: String,
    pub form: FormRef,
    pub rows: Vec<FormRow>,
    /// Ob die Zeilen aus allen Runden der Station stammen.
    pub all_rounds: bool,
    /// Runden der Station mit demselben Formular.
    pub rounds: Vec<i64>,
    /// Quellen, bei denen von dieser Person nichts mehr gebraucht wird.
    pub mine_done: usize,
    /// Fertige Quellen dieser Person, denen Pflichtfelder der geltenden Version fehlen.
    pub todo: usize,
    /// Fehlt, solange die Stufe verblindet ist.
    pub counts: Option<FormCounts>,
    /// Quellen, die so viele Personen fertig gemeldet haben, wie die Stufe verlangt. Verrät keine Werte
    /// und steht deshalb auch in einer verblindeten Stufe da (wie der Fortschritt im Screening).
    pub sources_ready: usize,
    pub times: Vec<TimeRow>,
    pub members: Vec<MemberView>,
    pub source_types: Vec<SchemaElement>,
    pub terms: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct EntryCompletion {
    pub form_version: i64,
    pub seconds: Option<i64>,
    pub verify: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct FormEntryView {
    pub stage: StageView,
    pub role: String,
    pub form: FormRef,
    pub record: RecordItem,
    /// Weitere Einträge der Quelle.
    pub companions: Vec<RecordItem>,
    /// Einträge der Quelle mit beschafftem Volltext.
    pub fulltexts: Vec<Uuid>,
    pub label: String,
    pub source_type: String,
    /// `extract`, `verify` oder `read`.
    pub mode: &'static str,
    /// Eigene Werte je Feld.
    pub values: BTreeMap<String, Value>,
    /// Stelle im Volltext je Feld, wenn der eigene Wert aus einer Markierung oder einem KI-Vorschlag stammt.
    pub sources: BTreeMap<String, Value>,
    /// Eigene Einträge je wiederholbarem Abschnitt (Kennung): Nummern, unter denen die Werte als
    /// `feld#nummer` in `values` stehen.
    pub instances: BTreeMap<String, Vec<i64>>,
    pub completed: Option<EntryCompletion>,
    /// Namen der Pflichtfelder, die noch leer sind.
    pub missing: Vec<String>,
    /// Abgleich; fehlt, solange die Stufe verblindet ist.
    pub compared: Option<Compared>,
    /// Ob KI-Vorschläge erlaubt sind, und der letzte eigene zu dieser Quelle.
    pub ai: EntryAi,
    pub position: usize,
    pub total: usize,
    pub previous: Option<Uuid>,
    pub next: Option<Uuid>,
    /// Nächste Quelle, an der diese Person noch etwas zu tun hat.
    pub next_open: Option<Uuid>,
    pub source_types: Vec<SchemaElement>,
    pub terms: BTreeMap<String, String>,
    /// Schlagwörter und Begriffe des Verzeichnisses in Titel und Abstract, je Eintrag der Quelle.
    pub hits: BTreeMap<Uuid, TextHits>,
}

#[derive(Clone, Debug, Serialize)]
pub struct OptionCount {
    pub option: String,
    pub n: i64,
}

/// Häufigkeiten eines Auswahlfeldes über die gültigen Werte einer Stufe.
#[derive(Clone, Debug, Serialize)]
pub struct Frequency {
    pub field: String,
    pub label: String,
    pub counts: Vec<OptionCount>,
    pub n_empty: i64,
    /// Quellen mit offener Abweichung in diesem Feld.
    pub n_open: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct FormFile {
    pub filename: String,
    pub content: String,
}

/// Eine Quelle einer Formular-Stufe im Bericht: Stand und gültige Werte je Feld. Solange die Stufe
/// verblindet ist, lautet der Stand `blind` und die Werte fehlen.
pub(crate) struct SummaryRow {
    pub record_id: Uuid,
    pub status: &'static str,
    pub values: Vec<String>,
}

/// Stand einer Formular-Stufe für Methodentext und Tabelle des Berichts.
pub(crate) struct StageSummary {
    pub form_name: String,
    pub form_version: i64,
    pub confirmed: bool,
    /// Felder der Version, mit der die Stufe lief.
    pub fields: Vec<Field>,
    /// Spalten von `rows.values`: Felder der neuesten Version des Formulars.
    pub columns: Vec<Field>,
    pub n_sources: i64,
    /// Fehlt wie die Zahl der Personen, solange die Stufe verblindet ist.
    pub counts: Option<FormCounts>,
    pub n_people: Option<i64>,
    /// Geklärte Felder.
    pub n_resolved: i64,
    pub rows: Vec<SummaryRow>,
    /// KI-Vorschläge zur Extraktion; fehlt ohne Vorschlag und solange die Stufe verblindet ist.
    pub ai: Option<AiUse>,
}

/// Wert einer Zelle für Tabellen; eine offene Abweichung zeigt alle abgegebenen Werte.
fn cell_text(cell: &Cell) -> String {
    if !cell.instances.is_empty() {
        let parts: Vec<String> = cell
            .instances
            .iter()
            .filter(|c| !(c.status == "consensus" && c.value.is_null()))
            .filter_map(|c| {
                let label = c.instance.clone().unwrap_or_default();
                match cell_text(c) {
                    text if text.is_empty() => None,
                    text if text == label || label.is_empty() => Some(text),
                    text => Some(format!("{label}: {text}")),
                }
            })
            .collect();
        return parts.join(" | ");
    }
    match cell.status {
        "differs" => {
            let given: Vec<String> = cell.values.iter().map(|g| show(&g.value)).collect();
            tr!("[Abweichung] {}", given.join(" | "))
        }
        _ => show(&cell.value),
    }
}

/// Was eine Formular-Stufe für ihre Ansichten braucht.
pub(crate) struct Parts {
    pub(crate) role: String,
    pub(crate) stage: StageState,
    pub(crate) form: Form,
    pub(crate) values: FormState,
}

impl Parts {
    pub(crate) fn fields(&self) -> &[Field] {
        &self.form.current().fields
    }

    pub(crate) fn compare(&self, record: &str) -> Compared {
        self.compare_with(record, self.fields())
    }

    fn compare_with(&self, record: &str, fields: &[Field]) -> Compared {
        let c = &self.stage.config;
        self.values.compare(record, fields, &c.decision_rule, c.min_reviewers)
    }

    /// Version, mit der die Stufe lief: bei einer geschlossenen Stufe die neueste, nach der jemand
    /// abgeschlossen hat. Ein später dazugekommenes Pflichtfeld macht eine fertige Runde nicht unvollständig.
    pub(crate) fn version_used(&self) -> &FormVersion {
        let ran = self.stage.closed.then(|| self.values.completed.values().map(|c| c.form_version).max()).flatten();
        ran.and_then(|v| self.form.versions.iter().find(|x| x.version == v)).unwrap_or(self.form.current())
    }

    fn single(&self) -> bool {
        self.stage.config.decision_rule == "single_verified"
    }

    /// Ob bei dieser Quelle jemand anderes extrahiert und diese Person nur prüft.
    pub(crate) fn verifies(&self, record: &str, me: &Uuid) -> bool {
        self.single() && self.values.extractor(record).is_some_and(|x| x != *me)
    }

    fn mine(&self, record: &str, me: &Uuid) -> &'static str {
        let key = (record.to_string(), *me);
        let completed = self.values.completed.get(&key);
        let untouched = completed.is_none() && self.values.values.get(&key).is_none_or(|v| v.is_empty());
        if untouched && !self.stage.responsible(record, me) {
            return "other";
        }
        if self.verifies(record, me) {
            return match completed.is_some_and(|c| c.verify) {
                true => "completed",
                false => "to_verify",
            };
        }
        match completed {
            Some(_) if !self.values.missing(record, me, self.fields()).is_empty() => "todo",
            Some(_) => "completed",
            None if self.values.values.get(&key).is_some_and(|v| !v.is_empty()) => "draft",
            None => "open",
        }
    }

    fn form_ref(&self) -> FormRef {
        let current = self.form.current();
        FormRef {
            id: self.form.id,
            purpose: self.form.purpose.clone(),
            name: current.name.clone(),
            version: current.version,
            fields: current.fields.clone(),
            confirmed: self.form.confirmed,
        }
    }
}

/// Bezeichnung, Einträge (Haupteintrag zuerst) und Quellenart der Quelle, zu der ein Eintrag gehört.
pub(crate) fn unit_of(studies: &Studies, record: &Uuid) -> (String, Vec<Uuid>, String) {
    let (label, records) = match studies.study_of(record) {
        Some(study) => {
            let mut records = vec![*record];
            records.extend(study.records.iter().copied().filter(|r| r != record));
            (study.label.clone(), records)
        }
        None => (String::new(), vec![*record]),
    };
    let source_type = records.iter().find_map(|r| studies.types.get(r)).cloned().unwrap_or_default();
    (label, records, source_type)
}

impl Review {
    pub(crate) fn form_defs(&self) -> Result<Forms> {
        Ok(Forms::build(&self.store.events_of_types(&FORM_TYPES)?))
    }

    /// Formulare des Reviews mit allen Versionen.
    pub fn forms(&self) -> Result<FormsView> {
        require(&self.state()?, &self.me.actor_id, &ROLES)?;
        let forms = self.form_defs()?.list;
        let template = self.workflow()?.template;
        // Reviews von früher haben eine Vorlage ohne Startformulare im Log; dann die mitgelieferten.
        let mut starters = template.forms.clone();
        if starters.is_empty() {
            starters = crate::workflow::builtin_template(&template.key).map(|t| t.forms).unwrap_or_default();
        }
        starters.retain(|s| !forms.iter().any(|f| f.purpose == s.purpose));
        // Instrumente der Bewertung: alle, die die Vorlage nennt, solange keines unter demselben Namen
        // veröffentlicht ist. Mehrere Bewertungsformulare nebeneinander sind üblich (je Studiendesign).
        let mut instruments = template.instruments.clone();
        if instruments.is_empty() {
            instruments = crate::workflow::builtin_template(&template.key).map(|t| t.instruments).unwrap_or_default();
        }
        let appraisal = template.stations.iter().any(|s| s.form.as_deref() == Some("appraisal"));
        let named = |name: &str| forms.iter().any(|f| f.current().name == name);
        for starter in instruments.iter().filter(|_| appraisal).filter_map(|k| crate::instruments::get(k)) {
            if !named(&starter.name) && !named(&crate::workflow::localized_starter(&starter).name) {
                starters.push(starter);
            }
        }
        // Angeboten wird das Startformular in der geltenden Sprache; die Leitung veröffentlicht es so.
        let starters = starters.iter().map(crate::workflow::localized_starter).collect();
        Ok(FormsView { forms, starters, term: template.term("extraction").to_string() })
    }

    /// Veröffentlicht ein neues Formular oder eine neue Version. `data` nennt `purpose`, `name`,
    /// `fields`, `change_note` und für eine neue Version `form_id`.
    pub fn publish_form(&self, data: &Value) -> Result<Form> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        let text = |key: &str| data.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_string();
        let fields: Vec<Field> = serde_json::from_value(data.get("fields").cloned().unwrap_or(Value::Null))
            .map_err(|_| invalid(tr!("Die Felder des Formulars sind nicht lesbar.")))?;
        let fields: Vec<Field> = fields
            .into_iter()
            .map(|mut f| {
                f.key = f.key.trim().to_string();
                f.label = f.label.trim().to_string();
                f.options = match f.has_options() {
                    true => f.options.iter().map(|o| o.trim().to_string()).collect(),
                    false => Vec::new(),
                };
                f.unrated = f.unrated.iter().map(|o| o.trim().to_string()).collect();
                f
            })
            .collect();
        check_fields(&fields).map_err(invalid)?;
        let name = text("name");
        if name.is_empty() {
            return Err(invalid(tr!("Dem Formular fehlt der Name.")));
        }
        let note = text("change_note");
        let forms = self.form_defs()?;
        let existing = match data.get("form_id").and_then(Value::as_str) {
            Some(id) => {
                let id = Uuid::parse_str(id).map_err(|_| invalid(tr!("Ungültige ID des Formulars.")))?;
                Some(forms.get(&id).ok_or_else(|| not_found(tr!("Dieses Formular gibt es nicht.")))?)
            }
            None => None,
        };
        let (id, purpose, version) = match existing {
            Some(form) => {
                let current = form.current();
                if current.name == name && current.fields == fields {
                    return Err(conflict(tr!("Am Formular hat sich nichts geändert.")));
                }
                for f in &fields {
                    if let Some(old) = form.field(&f.key).filter(|old| old.repeat != f.repeat) {
                        return Err(invalid(match old.repeat {
                            true => tr!(
                                "Das Feld „{}“ war bisher wiederholbar. Lege dafür ein neues Feld mit eigenem Schlüssel an.",
                                old.label
                            ),
                            false => tr!(
                                "Das Feld „{}“ war bisher nicht wiederholbar. Lege dafür ein neues Feld mit eigenem Schlüssel an.",
                                old.label
                            ),
                        }));
                    }
                    if let Some(old) = form.field(&f.key).filter(|old| old.kind != f.kind) {
                        return Err(invalid(tr!(
                            "Das Feld „{}“ hatte bisher einen anderen Typ. Lege für den neuen Typ ein neues Feld mit eigenem Schlüssel an.",
                            old.label
                        )));
                    }
                }
                if form.confirmed && note.is_empty() {
                    return Err(invalid(tr!("Das Formular ist bestätigt. Eine Änderung braucht eine Begründung.")));
                }
                (form.id, form.purpose.clone(), current.version + 1)
            }
            None => {
                let purpose = text("purpose");
                if !PURPOSES.contains(&purpose.as_str()) {
                    return Err(invalid(tr!("Unbekannter Zweck des Formulars.")));
                }
                (Uuid::new_v4(), purpose, 1)
            }
        };
        self.append(
            "FormVersionPublished",
            None,
            json!({
                "form_id": id, "version": version, "purpose": purpose, "name": name, "fields": fields,
                "change_note": note,
            }),
        )?;
        let form = self.form_defs()?.get(&id).cloned();
        form.ok_or_else(|| not_found(tr!("Dieses Formular gibt es nicht.")))
    }

    /// Die Leitung bestätigt die geltende Version, in der Regel nach dem Pilot.
    pub fn confirm_form(&self, form_id: &Uuid) -> Result<()> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        let forms = self.form_defs()?;
        let form = forms.get(form_id).ok_or_else(|| not_found(tr!("Dieses Formular gibt es nicht.")))?;
        if form.current().confirmed {
            return Err(conflict(tr!("Diese Version ist bereits bestätigt.")));
        }
        self.append("FormConfirmed", None, json!({"form_id": form.id, "version": form.current().version}))?;
        Ok(())
    }

    /// Formular für eine Stufe der Station: das genannte, sonst das einzige mit dem Zweck der Station.
    pub(crate) fn form_for(&self, station: &Station, wanted: Option<&Uuid>) -> Result<Form> {
        let purpose = station.form.as_deref().unwrap_or("charting");
        let forms = self.form_defs()?;
        let fitting: Vec<&Form> = forms.list.iter().filter(|f| f.purpose == purpose).collect();
        let form = match wanted {
            Some(id) => fitting.into_iter().find(|f| f.id == *id),
            None if fitting.len() > 1 => return Err(invalid(tr!("Mit welchem Formular arbeitet die Stufe?"))),
            None => fitting.into_iter().next(),
        };
        form.cloned()
            .ok_or_else(|| invalid(tr!("Für die Station „{}“ ist noch kein Formular veröffentlicht.", station.label)))
    }

    /// Haupteinträge der eingeschlossenen Quellen für eine Formular-Stufe. Eine Stichprobe zieht je
    /// Quellenart `per_type` Quellen; mit Seed lässt sie sich nachrechnen.
    pub(crate) fn form_stage_ids(
        &self,
        per_type: Option<i64>,
        seed: &mut Option<i64>,
        types: &[String],
    ) -> Result<Vec<String>> {
        let studies = self.studies()?;
        let mut units = crate::sources::units(&self.selection()?.included, &studies);
        // Nur Quellen der genannten Quellenarten, etwa RCTs für RoB 2.
        let types: BTreeSet<&str> = types.iter().map(|t| t.trim()).filter(|t| !t.is_empty()).collect();
        if !types.is_empty() {
            units.retain(|u| types.contains(u.source_type.as_str()));
            if units.is_empty() {
                return Err(invalid(tr!("Keine eingeschlossene Quelle hat eine der gewählten Quellenarten.")));
            }
        }
        let Some(per_type) = per_type else {
            let mut ids: Vec<String> = units.iter().map(|u| u.primary.to_string()).collect();
            ids.sort();
            return Ok(ids);
        };
        let s = seed.unwrap_or_else(|| rand::thread_rng().gen_range(1..2_147_483_647));
        *seed = Some(s);
        let mut by_type: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for unit in &units {
            by_type.entry(unit.source_type.as_str()).or_default().push(unit.primary.to_string());
        }
        let mut rng = ChaCha8Rng::seed_from_u64(s as u64);
        let mut picked = Vec::new();
        for ids in by_type.values_mut() {
            ids.sort();
            let amount = (per_type.max(1) as usize).min(ids.len());
            picked.extend(sample(&mut rng, ids.len(), amount).into_iter().map(|i| ids[i].clone()));
        }
        picked.sort();
        Ok(picked)
    }

    pub(crate) fn form_parts(&self, stage_id: &Uuid, allowed: &[&str]) -> Result<Parts> {
        let state = self.state()?;
        let role = require(&state, &self.me.actor_id, allowed)?.to_string();
        let events = self.store.stage_events(stage_id)?;
        let stage = StageState::build(stage_id, &events).ok_or_else(|| not_found(tr!("Stufe nicht gefunden.")))?;
        let stage = self.with_subsets(stage)?;
        let form_id =
            stage.config.form_id.ok_or_else(|| invalid(tr!("Diese Stufe arbeitet nicht mit einem Formular.")))?;
        let form = self.form_defs()?.get(&form_id).cloned();
        let form = form.ok_or_else(|| not_found(tr!("Das Formular dieser Stufe ist hier nicht bekannt.")))?;
        Ok(Parts { role, stage, form, values: FormState::build(&events) })
    }

    pub(crate) fn form_record(&self, stage_id: &Uuid, record_id: &str) -> Result<String> {
        let id = Uuid::parse_str(record_id).map_err(|_| invalid(tr!("Ungültige ID des Eintrags.")))?;
        if !self.store.is_assigned(stage_id, &id)? {
            return Err(not_found(tr!("Diese Quelle gehört nicht zu dieser Stufe.")));
        }
        Ok(id.to_string())
    }

    fn with_names(&self, mut compared: Compared) -> Result<Compared> {
        for cell in &mut compared.cells {
            let Cell { values, instances, .. } = cell;
            for values in std::iter::once(values).chain(instances.iter_mut().map(|c| &mut c.values)) {
                for given in values {
                    given.name = self.name_of(&given.actor_id)?;
                }
            }
        }
        Ok(compared)
    }

    /// Runden der Station dieser Stufe, die mit demselben Formular arbeiten, nach Runde geordnet.
    fn round_stages(&self, stage: &StageState) -> Result<Vec<StageState>> {
        let workflow = self.workflow()?;
        let station = workflow.station_of(stage).map(|s| s.key.clone());
        let mut out: Vec<StageState> = self
            .stage_states(&self.state()?)?
            .into_iter()
            .filter(|s| s.config.form_id == stage.config.form_id)
            .filter(|s| workflow.station_of(s).map(|x| x.key.clone()) == station)
            .collect();
        out.sort_by_key(|s| (s.config.round, s.config.id));
        if out.is_empty() {
            out.push(stage.clone());
        }
        Ok(out)
    }

    /// Tabelle einer Formular-Stufe: Zeilen sind Quellen, Spalten die Felder der geltenden Version.
    /// Solange die Stufe verblindet ist, stehen darin nur die eigenen Werte.
    pub fn form_stage(&self, stage_id: &Uuid) -> Result<FormStageView> {
        self.form_stage_in(stage_id, false)
    }

    /// Wie [`Review::form_stage`]; mit `rounds` stehen darin die Quellen aller Runden der Station, die mit
    /// demselben Formular arbeiten. Für eine Quelle gilt ihre späteste Runde. Spalten sind die Felder der
    /// geltenden Version; Werte werden über den Schlüssel des Feldes zugeordnet.
    pub fn form_stage_in(&self, stage_id: &Uuid, rounds: bool) -> Result<FormStageView> {
        let parts = self.form_parts(stage_id, &ROLES)?;
        let studies = self.studies()?;
        let template = self.workflow()?.template.localized();
        let all = self.round_stages(&parts.stage)?;
        let round_list: Vec<i64> = all.iter().map(|s| s.config.round).collect();
        let (rows, counts, times) = match rounds {
            false => self.stage_rows(&parts, &studies, None)?,
            true => {
                let mut latest: BTreeMap<Uuid, FormRow> = BTreeMap::new();
                let mut order: Vec<Uuid> = Vec::new();
                let mut times: BTreeMap<String, (i64, i64)> = BTreeMap::new();
                for stage in &all {
                    let other = match stage.config.id == *stage_id {
                        true => None,
                        false => Some(self.form_parts(&stage.config.id, &ROLES)?),
                    };
                    let (rows, _, t) = self.stage_rows(other.as_ref().unwrap_or(&parts), &studies, Some(stage))?;
                    for (key, (n, sum)) in t {
                        let entry = times.entry(key).or_default();
                        *entry = (entry.0 + n, entry.1 + sum);
                    }
                    for row in rows {
                        if !latest.contains_key(&row.record_id) {
                            order.push(row.record_id);
                        }
                        latest.insert(row.record_id, row);
                    }
                }
                let rows: Vec<FormRow> = order.iter().filter_map(|id| latest.remove(id)).collect();
                let mut counts = FormCounts::default();
                for status in rows.iter().filter_map(|r| r.status) {
                    counts.add(status);
                }
                (rows, counts, times)
            }
        };
        let blind = parts.stage.blind_active();
        let needed = match parts.stage.config.decision_rule.as_str() {
            "single_verified" => 1,
            _ => parts.stage.config.min_reviewers.max(1) as usize,
        };
        let sources_ready = self
            .store
            .assignments(Some(stage_id))?
            .iter()
            .map(|a| a.record_id.to_string())
            .filter(|id| parts.values.completed.iter().filter(|((r, _), c)| r == id && !c.verify).count() >= needed)
            .count();
        Ok(FormStageView {
            sources_ready,
            mine_done: rows.iter().filter(|r| r.mine == "completed").count(),
            todo: rows.iter().filter(|r| r.mine == "todo").count(),
            counts: (!blind).then_some(counts),
            times: times
                .into_iter()
                .map(|(source_type, (n, sum))| TimeRow { source_type, n, seconds: sum / n.max(1) })
                .collect(),
            stage: stage_view(&parts.stage),
            form: parts.form_ref(),
            role: parts.role,
            rows,
            all_rounds: rounds,
            rounds: round_list,
            members: self.members()?,
            source_types: template.source_types,
            terms: template.terms,
        })
    }

    /// Zeilen, Zählung und Zeiten einer Stufe. Mit `round` tragen die Zeilen die Runde.
    #[allow(clippy::type_complexity)]
    fn stage_rows(
        &self,
        parts: &Parts,
        studies: &Studies,
        round: Option<&StageState>,
    ) -> Result<(Vec<FormRow>, FormCounts, BTreeMap<String, (i64, i64)>)> {
        let me = self.me.actor_id;
        let blind = parts.stage.blind_active();
        let stage_id = &parts.stage.config.id;
        let mut rows = Vec::new();
        let mut counts = FormCounts::default();
        let mut times: BTreeMap<String, (i64, i64)> = BTreeMap::new();
        for assignment in self.store.assignments(Some(stage_id))? {
            let id = assignment.record_id;
            let record = id.to_string();
            let Some(row) = self.store.record(&id)? else { continue };
            let (label, records, source_type) = unit_of(studies, &id);
            let compared = parts.compare(&record);
            counts.add(compared.status);
            let timed =
                parts.values.completed.iter().filter(|((r, a), c)| *r == record && !c.verify && (!blind || *a == me));
            for seconds in timed.filter_map(|(_, c)| c.seconds) {
                let entry = times.entry(source_type.clone()).or_default();
                // Die Zahl kommt aus dem Ereignis eines anderen Rechners und ist nach oben nicht begrenzt.
                *entry = (entry.0 + 1, entry.1.saturating_add(seconds));
            }
            let cells = match blind {
                true => parts.values.own_cells(&record, &me, parts.fields()),
                false => self.with_names(compared.clone())?.cells,
            };
            rows.push(FormRow {
                record_id: id,
                title: row.title,
                authors: row.authors,
                year: row.year,
                label,
                source_type,
                n_records: records.len(),
                mine: parts.mine(&record, &me),
                subset: parts.stage.subsets.as_ref().and_then(|s| s.of.get(&record).copied()),
                status: (!blind).then_some(compared.status),
                n_completed: (!blind).then_some(compared.n_completed),
                cells,
                round: round.map(|s| s.config.round),
                stage_id: round.map(|s| s.config.id),
            });
        }
        Ok((rows, counts, times))
    }

    /// Eine Quelle mit den eigenen Werten; nach dem Entblinden auch mit dem Abgleich je Feld.
    pub fn form_entry(&self, stage_id: &Uuid, record_id: &str) -> Result<FormEntryView> {
        let parts = self.form_parts(stage_id, &ROLES)?;
        let record = self.form_record(stage_id, record_id)?;
        let me = self.me.actor_id;
        let id = Uuid::parse_str(&record).map_err(|_| invalid(tr!("Ungültige ID des Eintrags.")))?;
        let (label, records, source_type) = unit_of(&self.studies()?, &id);
        let fulltexts = self.fulltexts()?;
        let mut companions = Vec::new();
        for other in records.iter().filter(|r| **r != id) {
            if let Some(row) = self.store.record(other)? {
                companions.push(RecordItem::from(row));
            }
        }
        let row = self.store.record(&id)?.ok_or_else(|| not_found(tr!("Record nicht gefunden.")))?;
        let order: Vec<Uuid> = self.store.assignments(Some(stage_id))?.into_iter().map(|a| a.record_id).collect();
        let position = order.iter().position(|r| *r == id).unwrap_or(0);
        let wanted = |r: &&Uuid| matches!(parts.mine(&r.to_string(), &me), "open" | "draft" | "todo" | "to_verify");
        let next_open =
            order.iter().skip(position + 1).find(wanted).or_else(|| order.iter().take(position).find(wanted)).copied();
        let key = (record.clone(), me);
        let writes = WRITE_ROLES.contains(&parts.role.as_str()) && !parts.stage.closed;
        let mode = match (writes, parts.verifies(&record, &me)) {
            (false, _) => "read",
            (true, true) => "verify",
            (true, false) => "extract",
        };
        let template = self.workflow()?.template.localized();
        let ai =
            EntryAi { allowed: self.state()?.ai_allowed(), suggestion: parts.values.extractions.get(&key).cloned() };
        let matcher = self.matcher(Some(&parts.stage), true)?;
        let record_item = RecordItem::from(row);
        let hits = std::iter::once(&record_item)
            .chain(&companions)
            .map(|r| (r.id, matcher.record(&r.title, &r.abstract_text)))
            .collect();
        Ok(FormEntryView {
            hits,
            mode,
            ai,
            values: parts.values.values.get(&key).cloned().unwrap_or_default(),
            sources: parts.values.sources.get(&key).cloned().unwrap_or_default(),
            instances: sections(parts.fields())
                .iter()
                .map(|s| {
                    let own = parts.values.instances_of(&record, &me, s).into_iter().map(|(i, _)| i).collect();
                    (s.id.to_string(), own)
                })
                .collect(),
            completed: parts.values.completed.get(&key).map(|c| EntryCompletion {
                form_version: c.form_version,
                seconds: c.seconds,
                verify: c.verify,
            }),
            missing: parts.values.missing(&record, &me, parts.fields()),
            compared: match parts.stage.blind_active() {
                true => None,
                false => Some(self.with_names(parts.compare(&record))?),
            },
            position: position + 1,
            total: order.len(),
            previous: position.checked_sub(1).and_then(|i| order.get(i)).copied(),
            next: order.get(position + 1).copied(),
            next_open,
            stage: stage_view(&parts.stage),
            form: parts.form_ref(),
            role: parts.role,
            record: record_item,
            companions,
            fulltexts: records.into_iter().filter(|r| fulltexts.is_retrieved(r)).collect(),
            label,
            source_type,
            source_types: template.source_types,
            terms: template.terms,
        })
    }

    /// Hält den Wert eines Feldes fest. Gibt `false` zurück, wenn er schon so dastand.
    pub fn record_form_value(&self, stage_id: &Uuid, record_id: &str, field: &str, value: &Value) -> Result<bool> {
        self.record_form_value_from(stage_id, record_id, field, value, None)
    }

    /// Wie [`Review::record_form_value`], mit der Stelle im Volltext, aus der der Wert stammt
    /// (`{page, highlight?}`); ohne Stelle fällt eine frühere weg.
    pub fn record_form_value_from(
        &self,
        stage_id: &Uuid,
        record_id: &str,
        field: &str,
        value: &Value,
        source: Option<&Value>,
    ) -> Result<bool> {
        self.record_form_value_at(stage_id, record_id, field, 0, value, source)
    }

    /// Wie [`Review::record_form_value_from`] für einen Eintrag eines wiederholbaren Abschnitts: `index` ist
    /// die eigene Nummer des Eintrags (ab 1); bei anderen Feldern 0.
    pub fn record_form_value_at(
        &self,
        stage_id: &Uuid,
        record_id: &str,
        field: &str,
        index: i64,
        value: &Value,
        source: Option<&Value>,
    ) -> Result<bool> {
        let source = source.filter(|s| !s.is_null());
        if let Some(source) = source {
            check_source(source).map_err(invalid)?;
        }
        let parts = self.form_parts(stage_id, &WRITE_ROLES)?;
        if parts.stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        let record = self.form_record(stage_id, record_id)?;
        let me = self.me.actor_id;
        if parts.verifies(&record, &me) {
            return Err(conflict(tr!(
                "Diese Quelle hat schon jemand extrahiert. Beim Prüfen trägst du Korrekturen als geklärten Wert ein."
            )));
        }
        let def = parts.fields().iter().find(|f| f.key == field);
        let def = def.ok_or_else(|| invalid(tr!("Dieses Feld gibt es im Formular nicht.")))?;
        check_index(def, index).map_err(invalid)?;
        let value = normal(value);
        check_value(def, &value).map_err(invalid)?;
        if def.repeat && index > 0 && !value.is_null() {
            self.check_instance_label(&parts, &record, def, index, &value)?;
        }
        let source = source.filter(|_| !value.is_null());
        let place = slot(field, index);
        let before = parts.values.sources.get(&(record.clone(), me)).and_then(|s| s.get(&place));
        if parts.values.value_of(&record, &me, &place) == value && before == source {
            return Ok(false);
        }
        let mut payload = json!({
            "record_id": record, "field": field, "group_index": index, "value": value,
            "form_version": parts.form.current().version,
        });
        if let Some(source) = source {
            payload["source"] = source.clone();
        }
        self.append("FormValueRecorded", Some(*stage_id), payload)?;
        Ok(true)
    }

    /// Übernimmt die abgeglichenen Werte des Pilots (einer Stichprobe mit demselben Formular) als eigene Werte
    /// in diese Runde, für jede Quelle, die hier noch keinen eigenen Wert hat. Es ist ein Vorschlag: Fertig
    /// meldet die Person selbst, und wer prüft, prüft wie sonst. Ohne `apply` wird nur gezählt.
    pub fn carry_form_values(&self, stage_id: &Uuid, from_stage: &Uuid, apply: bool) -> Result<FormCarry> {
        let target = self.form_parts(stage_id, &WRITE_ROLES)?;
        let from = self.form_parts(from_stage, &ROLES)?;
        if target.stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        if from.stage.config.form_id != target.stage.config.form_id
            || !from.stage.is_sample()
            || target.stage.is_sample()
            || from.stage.blind_active()
            || from.stage.config.opened_at > target.stage.config.opened_at
        {
            return Err(invalid(tr!(
                "Werte lassen sich nur aus einem entblindeten Pilot mit demselben Formular übernehmen."
            )));
        }
        let fields = target.fields().to_vec();
        let me = self.me.actor_id;
        let mut out = FormCarry { applied: apply, ..FormCarry::default() };
        for a in self.store.assignments(Some(stage_id))? {
            let record = a.record_id.to_string();
            let compared = from.compare_with(&record, &fields);
            if compared.status != "done" {
                continue;
            }
            // Ein Eintrag, dessen Werte alle wieder geleert wurden, ist kein Eintrag.
            let filled =
                target.values.values.get(&(record.clone(), me)).is_some_and(|own| own.values().any(|v| !v.is_null()));
            if filled || target.verifies(&record, &me) {
                out.skipped += 1;
                continue;
            }
            let cell = |key: &str| compared.cells.iter().find(|c| c.field == key);
            let mut writes: Vec<(String, i64, Value)> = Vec::new();
            for f in fields.iter().filter(|f| !f.repeat) {
                if let Some(c) = cell(&f.key).filter(|c| !c.value.is_null()) {
                    writes.push((f.key.clone(), 0, c.value.clone()));
                }
            }
            // Wiederholbare Abschnitte: je geklärtem Eintrag eine eigene Nummer, die Bezeichnung verbindet die Felder.
            for section in sections(&fields) {
                let Some(label) = section.fields.first().and_then(|f| cell(&f.key)) else { continue };
                let entries: Vec<&Cell> = label.instances.iter().filter(|i| !i.value.is_null()).collect();
                for (n, entry) in entries.iter().enumerate() {
                    for f in &section.fields {
                        let value = cell(&f.key)
                            .and_then(|c| c.instances.iter().find(|i| i.instance == entry.instance))
                            .map(|i| i.value.clone())
                            .unwrap_or(Value::Null);
                        if !value.is_null() {
                            writes.push((f.key.clone(), n as i64 + 1, value));
                        }
                    }
                }
            }
            if writes.is_empty() {
                continue;
            }
            out.n_sources += 1;
            out.n_values += writes.len();
            if apply {
                for (field, index, value) in writes {
                    self.record_form_value_at(stage_id, &record, &field, index, &value, None)?;
                }
            }
        }
        Ok(out)
    }

    /// Pilotrunden, aus denen sich in diese Formular-Runde abgeglichene Werte übernehmen lassen, mit der
    /// Vorschau je Pilot.
    pub fn form_carry_sources(&self, stage_id: &Uuid) -> Result<Vec<FormCarrySource>> {
        let target = self.form_parts(stage_id, &ROLES)?;
        if target.stage.closed || target.stage.is_sample() || !WRITE_ROLES.contains(&target.role.as_str()) {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for from in self.stage_states(&self.state()?)? {
            let c = &from.config;
            if c.id == *stage_id || c.form_id != target.stage.config.form_id || !from.is_sample() || from.blind_active()
            {
                continue;
            }
            if let Ok(preview) = self.carry_form_values(stage_id, &c.id, false) {
                if preview.n_sources > 0 {
                    out.push(FormCarrySource { stage_id: c.id, name: c.name.clone(), preview });
                }
            }
        }
        Ok(out)
    }

    /// Meldet eine Quelle als fertig. Dafür müssen alle Pflichtfelder der geltenden Version gefüllt
    /// sein. Hat bei „einfach mit Prüfung“ schon jemand anderes extrahiert, ist das der Abschluss der
    /// Prüfung.
    pub fn complete_form_entry(&self, stage_id: &Uuid, record_id: &str, seconds: Option<i64>) -> Result<()> {
        let parts = self.form_parts(stage_id, &WRITE_ROLES)?;
        if parts.stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        let record = self.form_record(stage_id, record_id)?;
        let me = self.me.actor_id;
        let verify = parts.verifies(&record, &me);
        if !verify {
            let missing = parts.values.missing(&record, &me, parts.fields());
            if !missing.is_empty() {
                return Err(invalid(tr!("Es fehlen Pflichtfelder: {}.", missing.join(", "))));
            }
        }
        let mut payload = json!({"record_id": record, "form_version": parts.form.current().version, "verify": verify});
        if let Some(seconds) = seconds.filter(|s| *s >= 0) {
            payload["seconds"] = json!(seconds);
        }
        self.append("FormEntryCompleted", Some(*stage_id), payload)?;
        Ok(())
    }

    /// Legt den gültigen Wert eines Feldes fest: nach einer Abweichung oder als Korrektur beim Prüfen.
    pub fn record_form_consensus(
        &self,
        stage_id: &Uuid,
        record_id: &str,
        field: &str,
        value: &Value,
        note: &str,
    ) -> Result<()> {
        self.record_form_consensus_at(stage_id, record_id, field, None, value, note)
    }

    /// Wie [`Review::record_form_consensus`]; bei einem wiederholbaren Feld nennt `instance` die Bezeichnung
    /// des Eintrags. Ein leerer Wert für die Bezeichnung selbst verwirft den Eintrag.
    pub fn record_form_consensus_at(
        &self,
        stage_id: &Uuid,
        record_id: &str,
        field: &str,
        instance: Option<&str>,
        value: &Value,
        note: &str,
    ) -> Result<()> {
        let parts = self.form_parts(stage_id, &WRITE_ROLES)?;
        if parts.stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        if parts.stage.blind_active() {
            return Err(forbidden(tr!("Die Stufe ist verblindet. Geklärt wird erst nach dem Entblinden.")));
        }
        let record = self.form_record(stage_id, record_id)?;
        let def = parts.fields().iter().find(|f| f.key == field);
        let def = def.ok_or_else(|| invalid(tr!("Dieses Feld gibt es im Formular nicht.")))?;
        let instance = instance.map(str::trim).filter(|i| !i.is_empty());
        match (def.repeat, instance) {
            (true, None) => {
                return Err(invalid(tr!("Bei einem wiederholbaren Feld fehlt die Bezeichnung des Eintrags.")))
            }
            (false, Some(_)) => return Err(invalid(tr!("Dieses Feld ist nicht wiederholbar."))),
            (_, Some(label)) if label.chars().count() > MAX_INSTANCE_LABEL => {
                return Err(invalid(tr!("Eine Bezeichnung hat höchstens {} Zeichen.", MAX_INSTANCE_LABEL)))
            }
            _ => {}
        }
        let value = normal(value);
        check_value(def, &value).map_err(invalid)?;
        let mut payload = json!({
            "record_id": record, "field": field, "group_index": 0, "value": value,
            "form_version": parts.form.current().version, "note": note.trim(),
        });
        if let Some(label) = instance {
            payload["instance"] = json!(label);
        }
        self.append("FormConsensusRecorded", Some(*stage_id), payload)?;
        Ok(())
    }

    /// Entfernt einen eigenen Eintrag eines wiederholbaren Abschnitts: Jedes gefüllte Feld wird leer.
    /// Gibt die Zahl der geleerten Felder zurück.
    pub fn remove_form_instance(&self, stage_id: &Uuid, record_id: &str, section: &str, index: i64) -> Result<usize> {
        let parts = self.form_parts(stage_id, &WRITE_ROLES)?;
        let record = self.form_record(stage_id, record_id)?;
        let fields = parts.fields();
        let found = sections(fields).into_iter().find(|s| s.id == section);
        let found = found.ok_or_else(|| invalid(tr!("Diesen wiederholbaren Abschnitt gibt es im Formular nicht.")))?;
        let me = self.me.actor_id;
        let filled: Vec<String> = found
            .fields
            .iter()
            .filter(|f| !parts.values.value_of(&record, &me, &slot(&f.key, index)).is_null())
            .map(|f| f.key.clone())
            .collect();
        for key in &filled {
            self.record_form_value_at(stage_id, &record, key, index, &Value::Null, None)?;
        }
        Ok(filled.len())
    }

    /// Eine Person vergibt eine Bezeichnung in einem Abschnitt nur einmal je Quelle.
    fn check_instance_label(&self, parts: &Parts, record: &str, def: &Field, index: i64, value: &Value) -> Result<()> {
        let Some(section) = section_of(parts.fields(), &def.key).filter(|s| s.id == def.key) else { return Ok(()) };
        let key = instance_key(&show(value));
        let me = self.me.actor_id;
        let taken = parts
            .values
            .instances_of(record, &me, &section)
            .into_iter()
            .any(|(i, l)| i != index && instance_key(&l) == key);
        match taken {
            true => Err(conflict(tr!("Die Bezeichnung „{}“ gibt es in diesem Abschnitt schon.", show(value)))),
            false => Ok(()),
        }
    }

    /// Eingeschlossene Quellen, von denen kein Eintrag in einer Runde dieser Station liegt. Nach einem
    /// Update oder einem spät beschafften Volltext sind das die neuen Quellen.
    pub(crate) fn sources_without_round(
        &self,
        workflow: &Workflow,
        stages: &[StageState],
        station: &Station,
    ) -> Result<i64> {
        let mut assigned: BTreeSet<Uuid> = BTreeSet::new();
        for stage in stages.iter().filter(|s| workflow.station_of(s).is_some_and(|x| x.key == station.key)) {
            assigned.extend(self.store.assignments(Some(&stage.config.id))?.into_iter().map(|a| a.record_id));
        }
        let units = crate::sources::units(&self.selection()?.included, &self.studies()?);
        Ok(units.iter().filter(|u| !u.records.iter().any(|r| assigned.contains(r))).count() as i64)
    }

    /// Stand einer Formular-Stufe für den Bericht. Solange die Stufe verblindet ist, ohne Werte.
    pub(crate) fn form_summary(&self, stage: &StageState) -> Result<StageSummary> {
        let parts = self.form_parts(&stage.config.id, &ROLES)?;
        let blind = parts.stage.blind_active();
        let mut counts = FormCounts::default();
        let mut rows = Vec::new();
        let assignments = self.store.assignments(Some(&stage.config.id))?;
        let version = parts.version_used();
        for assignment in &assignments {
            let record = assignment.record_id.to_string();
            let compared = parts.compare_with(&record, &version.fields);
            counts.add(compared.status);
            // Werte je Feld der geltenden Version, über den Schlüssel: Runden mit älteren Versionen
            // verschieben so keine Spalten.
            let values = || parts.compare(&record).cells.iter().map(cell_text).collect();
            rows.push(match blind {
                true => SummaryRow { record_id: assignment.record_id, status: "blind", values: Vec::new() },
                false => SummaryRow { record_id: assignment.record_id, status: compared.status, values: values() },
            });
        }
        let people: BTreeSet<Uuid> = parts.values.completed.keys().map(|(_, actor)| *actor).collect();
        let current = version;
        Ok(StageSummary {
            form_name: current.name.clone(),
            form_version: current.version,
            confirmed: parts.form.confirmed,
            fields: current.fields.clone(),
            columns: parts.fields().to_vec(),
            n_sources: assignments.len() as i64,
            counts: (!blind).then_some(counts),
            n_people: if blind { None } else { Some(people.len() as i64) },
            n_resolved: parts.values.consensus.len() as i64,
            rows,
            ai: AiUse::of(&parts.values.extractions, &parts.values.values).filter(|_| !blind),
        })
    }

    /// Gate einer Formular-Station für eine Stufe.
    pub(crate) fn form_gate(&self, station: &Station, stage: &StageState) -> Result<GateResult> {
        let parts = self.form_parts(&stage.config.id, &ROLES)?;
        let unassigned = match station.gate.iter().any(|g| g.check == "all_sources_assigned") {
            true => {
                let stages = self.stage_states(&self.state()?)?;
                self.sources_without_round(&self.workflow()?, &stages, station)?
            }
            false => 0,
        };
        let statuses: Vec<&str> = self
            .store
            .assignments(Some(&stage.config.id))?
            .into_iter()
            .map(|a| parts.compare(&a.record_id.to_string()).status)
            .collect();
        let total = statuses.len() as i64;
        let count = |wanted: &[&str]| statuses.iter().filter(|s| wanted.contains(s)).count() as i64;
        let checks: Vec<CheckResult> = station
            .gate
            .iter()
            .map(|g| {
                let (passed, numerator, denominator) = match g.check.as_str() {
                    "form_confirmed" => (parts.form.confirmed, i64::from(parts.form.confirmed), 1),
                    "all_extracted" => {
                        let n = count(&["done", "conflict"]);
                        (n == total, n, total)
                    }
                    "all_sources_assigned" => (unassigned == 0, unassigned, total + unassigned),
                    _ => {
                        let n = count(&["conflict"]);
                        (n == 0, n, total)
                    }
                };
                CheckResult { check: g.check.clone(), passed, numerator, denominator, ..Default::default() }
            })
            .collect();
        Ok(GateResult { passed: checks.iter().all(|c| c.passed), checks })
    }

    /// Häufigkeiten je Auswahlfeld über die gültigen Werte. Erst nach dem Entblinden.
    pub fn form_frequencies(&self, stage_id: &Uuid) -> Result<Vec<Frequency>> {
        self.form_frequencies_in(stage_id, false)
    }

    /// Wie [`Review::form_frequencies`]; mit `rounds` über alle Runden der Station. Quellen aus einer
    /// verblindeten Runde zählen nicht.
    pub fn form_frequencies_in(&self, stage_id: &Uuid, rounds: bool) -> Result<Vec<Frequency>> {
        let view = self.form_stage_in(stage_id, rounds)?;
        if view.stage.blind_active {
            return Err(forbidden(tr!("Die Stufe ist verblindet. Ausgewertet wird erst nach dem Entblinden.")));
        }
        Ok(frequencies(&view))
    }

    /// Tabelle (`table`) oder Häufigkeiten (`frequencies`) einer Stufe als CSV, oder beides samt Formular
    /// als JSON (`json`). Im JSON stehen die Werte unter dem Schlüssel des Feldes und behalten ihren Typ.
    pub fn form_file(&self, stage_id: &Uuid, kind: &str) -> Result<FormFile> {
        self.form_file_in(stage_id, kind, false)
    }

    /// Wie [`Review::form_file`]; mit `rounds` über alle Runden der Station. Eine Quelle aus einer
    /// verblindeten Runde steht mit dem Stand `blind` und ohne Werte darin.
    pub fn form_file_in(&self, stage_id: &Uuid, kind: &str, rounds: bool) -> Result<FormFile> {
        if !["table", "frequencies", "json", "long"].contains(&kind) {
            return Err(invalid(tr!("Unbekannte Datei.")));
        }
        let view = self.form_stage_in(stage_id, rounds)?;
        if view.stage.blind_active {
            return Err(forbidden(tr!("Die Stufe ist verblindet. Exportiert wird erst nach dem Entblinden.")));
        }
        let name = |base: &str, ext: &str| match rounds {
            true => format!("{base}-alle-runden.{ext}"),
            false => format!("{base}.{ext}"),
        };
        if kind == "json" {
            return Ok(FormFile { filename: name("extraktion", "json"), content: self.form_json(&view)? });
        }
        if kind == "long" {
            return Ok(FormFile { filename: name("extraktion-gruppen", "csv"), content: long_csv(&view)? });
        }
        let line = |cells: Vec<String>| cells.iter().map(|c| csv_field(c)).collect::<Vec<_>>().join(",") + "\n";
        if kind == "frequencies" {
            let mut content = line(vec!["field".into(), "label".into(), "value".into(), "n".into()]);
            for f in frequencies(&view) {
                for count in &f.counts {
                    content += &line(vec![f.field.clone(), f.label.clone(), count.option.clone(), count.n.to_string()]);
                }
                content += &line(vec![f.field.clone(), f.label.clone(), tr!("(leer)"), f.n_empty.to_string()]);
                content +=
                    &line(vec![f.field.clone(), f.label.clone(), tr!("(Abweichung offen)"), f.n_open.to_string()]);
            }
            return Ok(FormFile { filename: name("extraktion-haeufigkeiten", "csv"), content });
        }
        let type_label =
            |key: &str| view.source_types.iter().find(|t| t.key == key).map_or(key.to_string(), |t| t.label.clone());
        let mut head: Vec<String> =
            ["nr", "record_id", "authors", "year", "title", "bundle", "source_type", "status"].map(String::from).into();
        if rounds {
            head.push("round".into());
        }
        head.extend(view.form.fields.iter().map(|f| f.label.clone()));
        let mut content = line(head);
        for (index, row) in view.rows.iter().enumerate() {
            let mut cells = vec![
                (index + 1).to_string(),
                row.record_id.to_string(),
                row.authors.clone(),
                row.year.map(|y| y.to_string()).unwrap_or_default(),
                row.title.clone(),
                row.label.clone(),
                type_label(&row.source_type),
                row.status.unwrap_or("blind").to_string(),
            ];
            if rounds {
                cells.push(row.round.map(|r| r.to_string()).unwrap_or_default());
            }
            match row.status {
                Some(_) => cells.extend(row.cells.iter().map(cell_text)),
                None => cells.extend(view.form.fields.iter().map(|_| String::new())),
            }
            content += &line(cells);
        }
        Ok(FormFile { filename: name("extraktion-tabelle", "csv"), content })
    }

    fn form_json(&self, view: &FormStageView) -> Result<String> {
        let rows: Vec<Value> = view
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let mut values = serde_json::Map::new();
                let mut differences = serde_json::Map::new();
                for cell in row.cells.iter().filter(|_| row.status.is_some()) {
                    if cell.instances.is_empty() {
                        values.insert(cell.field.clone(), cell.value.clone());
                        if cell.status == "differs" {
                            differences.insert(cell.field.clone(), json!(cell.values));
                        }
                        continue;
                    }
                    // Wiederholbare Felder: eine Liste der Einträge mit ihrer Bezeichnung.
                    let kept = cell.instances.iter().filter(|c| !(c.status == "consensus" && c.value.is_null()));
                    let list: Vec<Value> =
                        kept.clone().map(|c| json!({"instance": c.instance, "value": c.value})).collect();
                    values.insert(cell.field.clone(), json!(list));
                    let open: Vec<Value> = kept
                        .filter(|c| c.status == "differs")
                        .map(|c| json!({"instance": c.instance, "values": c.values}))
                        .collect();
                    if !open.is_empty() {
                        differences.insert(cell.field.clone(), json!(open));
                    }
                }
                json!({
                    "nr": index + 1, "record_id": row.record_id, "authors": row.authors, "year": row.year,
                    "title": row.title, "bundle": row.label, "source_type": row.source_type,
                    "status": row.status.unwrap_or("blind"), "round": row.round,
                    "values": values, "differences": differences,
                })
            })
            .collect();
        let file = json!({
            "review": { "id": view.stage.review_id, "title": self.state()?.title },
            "stage": { "id": view.stage.id, "name": view.stage.name, "closed": view.stage.closed },
            "all_rounds": view.all_rounds,
            "form": { "id": view.form.id, "name": view.form.name, "version": view.form.version, "fields": view.form.fields },
            "sources": rows,
            "frequencies": frequencies(view),
        });
        Ok(serde_json::to_string_pretty(&file).unwrap_or_default() + "\n")
    }
}

/// Langformat der wiederholbaren Abschnitte: eine Zeile je Quelle und Eintrag, mit Abschnitt, Bezeichnung und
/// den übrigen Feldern aller Abschnitte als Spalten. Verworfene Einträge fehlen.
fn long_csv(view: &FormStageView) -> Result<String> {
    let fields = &view.form.fields;
    let groups = sections(fields);
    if groups.is_empty() {
        return Err(invalid(tr!("Das Formular hat keinen wiederholbaren Abschnitt.")));
    }
    let line = |cells: Vec<String>| cells.iter().map(|c| csv_field(c)).collect::<Vec<_>>().join(",") + "\n";
    let columns: Vec<&Field> = groups.iter().flat_map(|g| g.fields.iter().skip(1).copied()).collect();
    let mut head: Vec<String> =
        ["nr", "record_id", "authors", "year", "title", "status", "section", "instance"].map(String::from).into();
    head.extend(columns.iter().map(|f| f.label.clone()));
    let mut out = line(head);
    let index_of = |key: &str| fields.iter().position(|f| f.key == key);
    for (number, row) in view.rows.iter().enumerate().filter(|(_, r)| r.status.is_some()) {
        for group in &groups {
            let Some(labels) = index_of(group.id).and_then(|i| row.cells.get(i)) else { continue };
            for (n, label) in labels.instances.iter().enumerate() {
                if label.status == "consensus" && label.value.is_null() {
                    continue;
                }
                let mut cells = vec![
                    (number + 1).to_string(),
                    row.record_id.to_string(),
                    row.authors.clone(),
                    row.year.map(|y| y.to_string()).unwrap_or_default(),
                    row.title.clone(),
                    row.status.unwrap_or_default().to_string(),
                    group.name.to_string(),
                    label.instance.clone().unwrap_or_default(),
                ];
                for column in &columns {
                    let value = match group.fields.iter().any(|f| f.key == column.key) {
                        true => index_of(&column.key)
                            .and_then(|i| row.cells.get(i))
                            .and_then(|c| c.instances.get(n))
                            .map(cell_text)
                            .unwrap_or_default(),
                        false => String::new(),
                    };
                    cells.push(value);
                }
                out += &line(cells);
            }
        }
    }
    Ok(out)
}

/// Häufigkeiten je Auswahlfeld über die Zeilen einer Tabelle; Zeilen ohne Stand (verblindet) zählen nicht.
fn frequencies(view: &FormStageView) -> Vec<Frequency> {
    let mut out = Vec::new();
    for (index, field) in view.form.fields.iter().enumerate().filter(|(_, f)| f.has_options()) {
        let mut counts: Vec<OptionCount> =
            field.options.iter().map(|o| OptionCount { option: o.clone(), n: 0 }).collect();
        let (mut n_empty, mut n_open) = (0, 0);
        let cells = view.rows.iter().filter(|r| r.status.is_some()).filter_map(|r| r.cells.get(index));
        let cells = cells.flat_map(|c| match c.instances.is_empty() {
            true => vec![c],
            false => c.instances.iter().filter(|i| !(i.status == "consensus" && i.value.is_null())).collect(),
        });
        for cell in cells {
            let chosen: Vec<&str> = match &cell.value {
                Value::String(s) => vec![s.as_str()],
                Value::Array(items) => items.iter().filter_map(Value::as_str).collect(),
                _ => Vec::new(),
            };
            match (cell.status, chosen.is_empty()) {
                ("differs", _) => n_open += 1,
                (_, true) => n_empty += 1,
                _ => {}
            }
            for option in chosen {
                match counts.iter_mut().find(|c| c.option == option) {
                    Some(count) => count.n += 1,
                    // Werte aus einer früheren Version der Auswahl bleiben sichtbar.
                    None => counts.push(OptionCount { option: option.to_string(), n: 1 }),
                }
            }
        }
        out.push(Frequency { field: field.key.clone(), label: field.label.clone(), counts, n_empty, n_open });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(key: &str, kind: &str, required: bool) -> Field {
        Field {
            key: key.into(),
            label: key.to_uppercase(),
            description: String::new(),
            kind: kind.into(),
            required,
            group: String::new(),
            analysis: String::new(),
            options: match kind {
                "choice" | "multi_choice" => vec!["a".into(), "b".into()],
                _ => Vec::new(),
            },
            repeat: false,
            judgement: String::new(),
            unrated: Vec::new(),
            overlap: false,
        }
    }

    #[test]
    fn similar_labels_are_found_despite_other_wording() {
        assert_eq!(label_similarity("Smith 2019", "Smith et al. 2019"), 100);
        assert!(label_similarity("Schrumpfender Freundeskreis", "Freundeskreis schrumpft") >= SIMILAR_MIN);
        assert!(label_similarity("Verlust der Tagesstruktur", "Tagesstruktur geht verloren") < 100);
        assert!(label_similarity("Pflege braucht Zeit", "Einsamkeit im Alter") < SIMILAR_MIN);
        assert_eq!(label_similarity("", "x"), 0);
    }

    #[test]
    fn findings_carry_text_illustration_page_and_credibility() {
        let finding = field("finding", "finding", false);
        let ok = |v: Value| check_value(&finding, &v).is_ok();
        assert!(ok(
            json!({"finding": "Pflege braucht Zeit", "illustration": "„keine Zeit“", "page": 3, "credibility": "unequivocal"})
        ));
        assert!(ok(json!({"finding": "nur Text"})) && ok(Value::Null));
        assert!(!ok(json!({"illustration": "ohne Befund"})), "ohne Befundtext");
        assert!(!ok(json!({"finding": "x", "credibility": "sicher"})), "unbekannte Glaubwürdigkeit");
        assert!(!ok(json!({"finding": "x", "page": 0})) && !ok(json!({"finding": "x", "extra": 1})));
        assert!(!ok(json!("nur ein Text")));
        // Normalform: ohne Rand und leere Teile; ohne Befund leer. Anzeige mit Kürzel der Glaubwürdigkeit.
        let value = json!({"finding": " B ", "illustration": "", "page": 2, "credibility": "credible"});
        assert_eq!(normal(&value), json!({"finding": "B", "page": 2, "credibility": "credible"}));
        assert_eq!(normal(&json!({"finding": "  ", "page": 2})), Value::Null);
        assert_eq!(
            show(&json!({"finding": "B", "illustration": "z", "page": 2, "credibility": "unsupported"})),
            "B „z“ (S. 2) [NS]"
        );
        assert_eq!(show(&json!({"finding": "B", "illustration": "\"The bus…\""})), "B „The bus…“");
        // Primärstudien markiert nur die Bezeichnung eines wiederholbaren Abschnitts, höchstens einmal.
        let label = |key: &str, group: &str| Field {
            repeat: true,
            group: group.into(),
            overlap: true,
            ..field(key, "text", true)
        };
        assert!(check_fields(&[label("study", "Primärstudien")]).is_ok());
        assert!(check_fields(&[Field { overlap: true, ..field("study", "text", true) }]).is_err());
        assert!(check_fields(&[label("a", "A"), label("b", "B")]).is_err());
        let second = Field { repeat: true, group: "A".into(), overlap: true, ..field("b", "text", false) };
        assert!(check_fields(&[label("a", "A"), second]).is_err());
    }

    #[test]
    fn judgements_are_choices_with_levels_and_one_overall() {
        let judged = |judgement: &str, options: &[&str], unrated: &[&str]| Field {
            judgement: judgement.into(),
            options: options.iter().map(|o| o.to_string()).collect(),
            unrated: unrated.iter().map(|o| o.to_string()).collect(),
            ..field("d", "choice", true)
        };
        let ok = |fields: Vec<Field>| check_fields(&fields).is_ok();
        assert!(ok(vec![judged("domain", &["niedrig", "hoch", "unklar"], &["unklar"])]));
        assert!(!ok(vec![Field { judgement: "domain".into(), ..field("d", "text", true) }]), "nur Auswahl");
        assert!(!ok(vec![judged("domain", &["niedrig", "unklar"], &["unklar"])]), "zwei Stufen nötig");
        assert!(!ok(vec![judged("domain", &["a", "b"], &["c"])]), "unbewertet ist ein Auswahlwert");
        assert!(!ok(vec![judged("gut", &["a", "b"], &[])]));
        assert!(!ok(vec![judged("", &["a", "b"], &["a"])]), "unbewertet nur bei einem Urteil");
        let overall = |key: &str| Field { key: key.into(), ..judged("overall", &["a", "b"], &[]) };
        assert!(!ok(vec![overall("o1"), overall("o2")]), "ein Gesamturteil je Formular");
        let level = judged("domain", &["niedrig", "unklar", "hoch"], &["unklar"]);
        assert_eq!((level.level("hoch"), level.level("unklar"), level.levels()), (Some(1), None, 2));
    }

    #[test]
    fn values_must_fit_the_field_type() {
        let ok = |kind: &str, value: Value| check_value(&field("f", kind, false), &value).is_ok();
        assert!(ok("text", json!("frei")) && ok("quote", json!("„so“, S. 3")) && ok("text", Value::Null));
        assert!(ok("integer", json!(12)) && !ok("integer", json!("12")) && !ok("integer", json!(1.5)));
        assert!(ok("decimal", json!("12,5")) && ok("decimal", json!("-0.25")) && ok("decimal", json!("7")));
        assert!(!ok("decimal", json!("1,2,3")) && !ok("decimal", json!("abc")) && !ok("decimal", json!(",5")));
        assert!(ok("choice", json!("a")) && !ok("choice", json!("c")) && !ok("choice", json!(["a"])));
        assert!(ok("multi_choice", json!(["a", "b"])) && !ok("multi_choice", json!(["a", "c"])));
        assert!(!ok("text", json!(1.5)) && !ok("text", json!({"a": 1})));
    }

    #[test]
    fn normal_form_makes_values_comparable() {
        assert_eq!(normal(&json!("  Prag ")), json!("Prag"));
        assert_eq!(normal(&json!("   ")), Value::Null);
        assert_eq!(normal(&json!(["b", "a", "b"])), json!(["a", "b"]));
        assert_eq!(normal(&json!([])), Value::Null);
        assert_eq!(show(&json!(["a", "b"])), "a; b");
        assert_eq!(show(&json!(12)), "12");
    }

    #[test]
    fn broken_field_lists_are_refused() {
        assert!(check_fields(&[]).is_err());
        assert!(check_fields(&[field("Land", "text", false)]).is_err(), "Großbuchstabe im Schlüssel");
        assert!(check_fields(&[field("a", "text", false), field("a", "text", false)]).is_err());
        assert!(check_fields(&[field("a", "bild", false)]).is_err());
        let mut choice = field("a", "choice", false);
        choice.options = vec!["x".into(), " x".into()];
        assert!(check_fields(&[choice]).is_err());
        assert!(check_fields(&[field("a", "choice", true), field("b_2", "decimal", false)]).is_ok());
    }
}
