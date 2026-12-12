//! Register aller Ereignistypen: Kette, Schreibrecht, Bezug zur Stufe und Prüfung des Payloads.
//!
//! Jeder Typ steht genau hier. [`crate::store`] liest daraus die Kette, [`crate::exchange`] die
//! Verblindung und die Rechte beim Einlesen, [`crate::service`] prüft damit jeden Payload vor dem
//! Anhängen. Ein neuer Ereignistyp braucht einen Eintrag in [`CATALOG`] und sonst keine Liste.
//!
//! Die Payload-Prüfung verlangt nur, was die Projektionen brauchen. Zusätzliche Felder sind erlaubt,
//! damit ein Typ wachsen kann, ohne dass ältere Ereignisse ungültig werden.

use serde_json::{json, Value};
use uuid::Uuid;

use crate::criteria::valid_code;
use crate::event::Event;
use crate::forms::{self, Field, PURPOSES};
use crate::service::ROLES;
use crate::tr;
use crate::workflow::{GateResult, Template, CONFLICT_RULES, DECISION_RULES};

/// In welcher Kette ein Ereignis liegt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chain {
    /// Verwaltung und alles, was nie verblindet wird.
    Main,
    /// Kette je Person und Stufe. Ein Paket lässt sie bei verblindeten Stufen für andere ganz weg.
    Stage,
}

/// Wer einen Typ schreiben darf.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writer {
    /// Nur als erstes Ereignis des Reviews.
    Creator,
    /// Owner und Admins.
    Manage,
    /// Owner, Admins und Reviewer.
    Write,
}

/// Was für die Stufe gelten muss, auf die sich ein Ereignis bezieht.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageRule {
    /// Kein Bezug zu einer Stufe.
    None,
    /// Stufe muss angegeben sein (Ereignisse, die eine Stufe öffnen, entblinden oder schließen).
    Required,
    /// Stufe muss bekannt und offen sein.
    Open,
    /// Stufe muss bekannt, offen und entblindet sein.
    OpenUnblinded,
}

type Check = std::result::Result<(), String>;

pub struct Spec {
    pub name: &'static str,
    /// Name für Menschen, deutsch; übersetzt über den Sprachkatalog ([`label`]).
    pub label: &'static str,
    /// Höchste Schema-Version, die diese App schreibt und versteht.
    pub version: i64,
    pub chain: Chain,
    pub writer: Writer,
    pub stage: StageRule,
    check: fn(&Value) -> Check,
}

pub static CATALOG: [Spec; 56] = [
    Spec {
        name: "ReviewCreated",
        label: "Review angelegt",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Creator,
        stage: StageRule::None,
        check: review_created,
    },
    Spec {
        name: "MemberRoleSet",
        label: "Rolle festgelegt",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: member_role_set,
    },
    Spec {
        name: "CriteriaVersionPublished",
        label: "Kriterien veröffentlicht",
        version: 2,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: criteria_version_published,
    },
    Spec {
        name: "RecordsImported",
        label: "Einträge importiert",
        version: 2,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: records_imported,
    },
    Spec {
        name: "StageInstanceOpened",
        label: "Stufe geöffnet",
        version: 2,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::Required,
        check: stage_instance_opened,
    },
    Spec {
        name: "StageUnblinded",
        label: "Stufe entblindet",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::Required,
        check: any_object,
    },
    Spec {
        name: "StageInstanceClosed",
        label: "Stufe geschlossen",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::Required,
        check: any_object,
    },
    Spec {
        name: "SnapshotTaken",
        label: "Snapshot",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::Required,
        check: snapshot_taken,
    },
    Spec {
        name: "VoteCast",
        label: "Stimme",
        version: 1,
        chain: Chain::Stage,
        writer: Writer::Write,
        stage: StageRule::Open,
        check: vote,
    },
    Spec {
        name: "VoteRevised",
        label: "Geänderte Stimme",
        version: 1,
        chain: Chain::Stage,
        writer: Writer::Write,
        stage: StageRule::Open,
        check: vote,
    },
    Spec {
        name: "RecordFlaggedUndecidable",
        label: "Markierung „Zur Klärung“",
        version: 1,
        chain: Chain::Stage,
        writer: Writer::Write,
        stage: StageRule::Open,
        check: record_flagged,
    },
    Spec {
        name: "StageRulesChanged",
        label: "Regeln der Runde geändert",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::Open,
        check: stage_rules_changed,
    },
    Spec {
        name: "VerificationExtended",
        label: "Prüfmenge erweitert",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::Open,
        check: verification_extended,
    },
    Spec {
        name: "ScreeningRankingSet",
        label: "Relevanzsortierung eingestellt",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::Open,
        check: screening_ranking_set,
    },
    Spec {
        name: "ScreeningStopped",
        label: "Sichtung beendet",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::Open,
        check: screening_stopped,
    },
    Spec {
        name: "AiPriorRecorded",
        label: "KI-Bewertung für die Relevanzsortierung",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::Open,
        check: ai_prior_recorded,
    },
    Spec {
        name: "AiScreeningRecorded",
        label: "KI-Screening außerhalb der App",
        version: 1,
        chain: Chain::Stage,
        writer: Writer::Manage,
        stage: StageRule::Open,
        check: ai_screening_recorded,
    },
    Spec {
        name: "AiSuggestionReceived",
        label: "KI-Vorschlag",
        version: 1,
        chain: Chain::Stage,
        writer: Writer::Write,
        stage: StageRule::Open,
        check: ai_suggestion_received,
    },
    Spec {
        name: "AiSuggestionResolved",
        label: "KI-Vorschlag übernommen oder abgelehnt",
        version: 1,
        chain: Chain::Stage,
        writer: Writer::Write,
        stage: StageRule::Open,
        check: ai_suggestion_resolved,
    },
    Spec {
        name: "AiExtractionReceived",
        label: "KI-Vorschlag zur Extraktion",
        version: 2,
        chain: Chain::Stage,
        writer: Writer::Write,
        stage: StageRule::Open,
        check: ai_extraction_received,
    },
    Spec {
        name: "AiExtractionResolved",
        label: "KI-Vorschlag zur Extraktion übernommen oder verworfen",
        version: 2,
        chain: Chain::Stage,
        writer: Writer::Write,
        stage: StageRule::Open,
        check: ai_extraction_resolved,
    },
    Spec {
        name: "FullTextHighlightAdded",
        label: "Markierung im Volltext",
        version: 1,
        chain: Chain::Stage,
        writer: Writer::Write,
        stage: StageRule::Open,
        check: highlight_added,
    },
    Spec {
        name: "FullTextHighlightRemoved",
        label: "Markierung im Volltext entfernt",
        version: 1,
        chain: Chain::Stage,
        writer: Writer::Write,
        stage: StageRule::Open,
        check: highlight_removed,
    },
    Spec {
        name: "SubsetsDefined",
        label: "Teilmengen festgelegt",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::Open,
        check: subsets_defined,
    },
    Spec {
        name: "SubsetsAssigned",
        label: "Teilmengen zugewiesen",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::Open,
        check: subsets_assigned,
    },
    Spec {
        name: "SubsetClaimed",
        label: "Teilmenge übernommen oder abgegeben",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Write,
        stage: StageRule::Open,
        check: subset_claimed,
    },
    Spec {
        name: "ReviewRenamed",
        label: "Review umbenannt",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: review_renamed,
    },
    Spec {
        name: "ReproductionPackageExported",
        label: "Reproduktionspaket erstellt",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: reproduction_package_exported,
    },
    Spec {
        name: "AiPolicySet",
        label: "KI-Vorschläge erlaubt oder abgeschaltet",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: ai_policy_set,
    },
    Spec {
        name: "ConsensusRecorded",
        label: "Konsens",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Write,
        stage: StageRule::OpenUnblinded,
        check: consensus_recorded,
    },
    Spec {
        name: "WorkflowVersionPublished",
        label: "Ablauf veröffentlicht",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: workflow_version_published,
    },
    Spec {
        name: "GateEvaluated",
        label: "Gate ausgewertet",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::Required,
        check: gate_evaluated,
    },
    Spec {
        name: "GateOverridden",
        label: "Gate übersteuert",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: gate_overridden,
    },
    Spec {
        name: "SearchVersionPublished",
        label: "Suchversion",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: search_version_published,
    },
    Spec {
        name: "SearchPeerReviewed",
        label: "Peer-Review der Suche",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: search_peer_reviewed,
    },
    Spec {
        name: "DuplicatesResolved",
        label: "Dubletten entschieden",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: duplicates_resolved,
    },
    Spec {
        name: "DuplicateRulesSet",
        label: "Regeln für Dubletten festgelegt",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: duplicate_rules_set,
    },
    Spec {
        name: "ExternalDuplicatesRecorded",
        label: "Dubletten außerhalb der App vermerkt",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: external_duplicates_recorded,
    },
    Spec {
        name: "MetaAggregationSet",
        label: "Meta-Aggregation festgehalten",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: meta_aggregation_set,
    },
    Spec {
        name: "RetractionCheckRecorded",
        label: "Prüfung auf Rückzüge festgehalten",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: retraction_check_recorded,
    },
    Spec {
        name: "LogStateTimestamped",
        label: "Stand des Logs mit Zeitstempel belegt",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: log_state_timestamped,
    },
    Spec {
        name: "RetractionReviewed",
        label: "Über einen Rückzug oder eine Korrektur entschieden",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: retraction_reviewed,
    },
    Spec {
        name: "FullTextStatusSet",
        label: "Stand des Volltexts",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Write,
        stage: StageRule::None,
        check: fulltext_status_set,
    },
    Spec {
        name: "ZoteroLibraryLinked",
        label: "Zotero-Bibliothek verknüpft",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: zotero_library_linked,
    },
    Spec {
        name: "ZoteroItemMapped",
        label: "Zotero-Eintrag zugeordnet",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: zotero_item_mapped,
    },
    Spec {
        name: "LibraryLinked",
        label: "Bibliothek einer Literaturverwaltung verknüpft",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: library_linked,
    },
    Spec {
        name: "RecordsLinkedToStudy",
        label: "Bündel",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: records_linked_to_study,
    },
    Spec {
        name: "SourceTypeSet",
        label: "Quellenart",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: source_type_set,
    },
    Spec {
        name: "ProtocolRegistered",
        label: "Registrierung",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: protocol_registered,
    },
    Spec {
        name: "ProtocolDrafted",
        label: "Text für die Registrierung",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: protocol_drafted,
    },
    Spec {
        name: "FormVersionPublished",
        label: "Formularversion",
        version: 2,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: form_version_published,
    },
    Spec {
        name: "FormConfirmed",
        label: "Formular bestätigt",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: form_confirmed,
    },
    Spec {
        name: "FormValueRecorded",
        label: "Formularwert",
        version: 1,
        chain: Chain::Stage,
        writer: Writer::Write,
        stage: StageRule::Open,
        check: form_value_recorded,
    },
    Spec {
        name: "FormEntryCompleted",
        label: "Formular fertig gemeldet",
        version: 1,
        chain: Chain::Stage,
        writer: Writer::Write,
        stage: StageRule::Open,
        check: form_entry_completed,
    },
    Spec {
        name: "ThesaurusChanged",
        label: "Begriffsverzeichnis geändert",
        version: 1,
        chain: Chain::Main,
        writer: Writer::Manage,
        stage: StageRule::None,
        check: thesaurus_changed,
    },
    Spec {
        name: "FormConsensusRecorded",
        label: "Abgleich eines Formularwerts",
        version: 2,
        chain: Chain::Main,
        writer: Writer::Write,
        stage: StageRule::OpenUnblinded,
        check: form_value_recorded,
    },
];

/// Woher die Treffer eines Imports stammen. Der Bericht zählt Datenbanken und Register getrennt von
/// anderen Wegen.
pub const ORIGINS: [&str; 4] = ["database", "register", "citation", "other"];
/// Höchstzahl der Paare in einem `DuplicatesResolved`.
pub const MAX_PAIRS: usize = 500;
/// Zustand eines Volltexts: beschafft, nicht beschaffbar oder (wieder) offen.
pub const FULLTEXT_STATUS: [&str; 3] = ["retrieved", "unavailable", "open"];
/// Woher ein beschaffter Volltext kommt.
pub const FULLTEXT_ORIGINS: [&str; 3] = ["folder", "zotero", "library"];
/// Literaturverwaltungen, deren Bibliothek als Datei für das Team verknüpft werden kann.
pub const LIBRARY_TOOLS: [&str; 3] = ["endnote", "citavi", "jabref"];
/// Höchstzahl der Zuordnungen in einem `ZoteroItemMapped`.
pub const MAX_MAPPINGS: usize = 500;

pub fn spec(event_type: &str) -> Option<&'static Spec> {
    CATALOG.iter().find(|s| s.name == event_type)
}

/// Name eines Ereignistyps für Menschen, in der geltenden Sprache (Katalog „Ereignis: …“).
/// Unbekannte Typen erscheinen unter ihrem technischen Namen.
pub fn label(event_type: &str) -> String {
    spec(event_type).map_or_else(|| event_type.to_string(), |s| crate::i18n::text_in("Ereignis", s.label))
}

/// Ereignisse in der Kette einer Stufe. Ein Paket lässt sie weg, solange die Stufe verblindet ist.
pub fn is_blindable(event_type: &str) -> bool {
    spec(event_type).is_some_and(|s| s.chain == Chain::Stage)
}

/// Prüft Typ, Schema-Version, Stufenbezug und Payload. Der Text der Ablehnung ist für Menschen.
pub fn validate(event_type: &str, schema_version: i64, stage_id: Option<&Uuid>, payload: &Value) -> Check {
    let spec = spec(event_type).ok_or_else(|| tr!("Unbekannter Ereignistyp {}.", event_type))?;
    if schema_version > spec.version {
        return Err(tr!("{} stammt aus einer neueren Version der App.", event_type));
    }
    if schema_version < 1 {
        return Err(tr!("{} hat eine ungültige Schema-Version.", event_type));
    }
    if spec.stage != StageRule::None && stage_id.is_none() {
        return Err(tr!("{} braucht eine Stufe.", event_type));
    }
    if !payload.is_object() {
        return Err(tr!("{}: Der Inhalt ist kein Objekt.", event_type));
    }
    (spec.check)(payload).map_err(|reason| format!("{event_type}: {reason}"))
}

pub fn validate_event(e: &Event) -> Check {
    validate(&e.event_type, e.schema_version, e.stage_instance_id.as_ref(), &e.payload)
}

/// Payload in der aktuellen Form des Typs. Das Ereignis selbst bleibt unverändert, weil Prüfsumme und
/// Signatur über dem ursprünglichen Inhalt liegen. Projektionen lesen deshalb über diese Funktion.
pub fn upcast(e: &Event) -> Value {
    let mut payload = e.payload.clone();
    match e.event_type.as_str() {
        "CriteriaVersionPublished" => upcast_criteria(&mut payload),
        "StageInstanceOpened" => upcast_stage(&mut payload),
        "RecordsImported" => upcast_import(&mut payload),
        _ => {}
    }
    payload
}

/// Stufen aus Version 1 kennen weder Station noch Auswahl- und Klärungsregel. Sie galten als
/// einstimmig mit Klärung durch Diskussion; das steht nach der Umwandlung ausdrücklich da.
fn upcast_stage(payload: &mut Value) {
    let Some(map) = payload.as_object_mut() else { return };
    map.entry("round").or_insert_with(|| Value::from(1));
    map.entry("decision_rule").or_insert_with(|| Value::from("unanimous"));
    map.entry("conflict_rule").or_insert_with(|| Value::from("discussion"));
    map.entry("reason_required").or_insert_with(|| Value::from(false));
}

/// Importe aus Version 1 nennen weder Herkunft noch Suchversion. Die leere Herkunft heißt „ohne Angabe“.
fn upcast_import(payload: &mut Value) {
    let Some(map) = payload.as_object_mut() else { return };
    map.entry("origin").or_insert_with(|| Value::String(String::new()));
}

/// Version 1 kannte Freitext und frei benannte Ausschlussgründe. Der Text wird zu einem Kriterium
/// ohne Kürzel; jeder alte Grund wird ein Ausschlusskriterium, dessen Kürzel der alte Wortlaut ist,
/// damit die Gründe in Stimmen alter Stufen weiter passen.
fn upcast_criteria(payload: &mut Value) {
    let Some(map) = payload.as_object_mut() else { return };
    if !map.get("items").is_some_and(Value::is_array) {
        let mut items = Vec::new();
        let text = map.get("text").and_then(Value::as_str).unwrap_or_default().trim().to_string();
        if !text.is_empty() {
            items.push(json!({"code": "", "element": "", "kind": "include", "text": text, "note": ""}));
        }
        for reason in map.get("exclusion_reasons").and_then(Value::as_array).into_iter().flatten() {
            if let Some(reason) = reason.as_str() {
                items.push(json!({"code": reason, "element": "", "kind": "exclude", "text": reason, "note": ""}));
            }
        }
        map.insert("items".into(), Value::Array(items));
    }
    for key in ["guidance", "change_note"] {
        map.entry(key).or_insert_with(|| Value::String(String::new()));
    }
    for key in ["include_keywords", "exclude_keywords"] {
        map.entry(key).or_insert_with(|| Value::Array(Vec::new()));
    }
}

// ---------------------------------------------------------------- Bausteine der Prüfung

fn text<'a>(p: &'a Value, key: &str) -> std::result::Result<&'a str, String> {
    p.get(key).and_then(Value::as_str).ok_or_else(|| tr!("Feld „{}“ fehlt oder ist kein Text.", key))
}

fn filled(p: &Value, key: &str) -> Check {
    if text(p, key)?.trim().is_empty() {
        return Err(tr!("Feld „{}“ ist leer.", key));
    }
    Ok(())
}

fn uuid(p: &Value, key: &str) -> Check {
    Uuid::parse_str(text(p, key)?).map(|_| ()).map_err(|_| tr!("Feld „{}“ ist keine gültige ID.", key))
}

fn integer(p: &Value, key: &str, min: i64) -> Check {
    match p.get(key).and_then(Value::as_i64) {
        Some(n) if n >= min => Ok(()),
        Some(_) => Err(tr!("Feld „{}“ ist kleiner als {}.", key, min)),
        None => Err(tr!("Feld „{}“ fehlt oder ist keine ganze Zahl.", key)),
    }
}

fn one_of(p: &Value, key: &str, allowed: &[&str]) -> Check {
    let value = text(p, key)?;
    if !allowed.contains(&value) {
        return Err(tr!("Feld „{}“ hat den unzulässigen Wert „{}“.", key, value));
    }
    Ok(())
}

/// Fehlt das Feld oder ist es `null`, ist das in Ordnung.
fn optional(p: &Value, key: &str, check: impl FnOnce(&Value, &str) -> Check) -> Check {
    match p.get(key) {
        None | Some(Value::Null) => Ok(()),
        Some(_) => check(p, key),
    }
}

fn text_list(p: &Value, key: &str) -> Check {
    match p.get(key) {
        Some(Value::Array(items)) if items.iter().all(Value::is_string) => Ok(()),
        _ => Err(tr!("Feld „{}“ ist keine Liste von Texten.", key)),
    }
}

fn is_text(p: &Value, key: &str) -> Check {
    text(p, key).map(|_| ())
}

// ---------------------------------------------------------------- Prüfung je Typ

fn any_object(_: &Value) -> Check {
    Ok(())
}

fn review_created(p: &Value) -> Check {
    is_text(p, "title")?;
    uuid(p, "owner")?;
    filled(p, "public_key")?;
    optional(p, "review_type", filled)
}

fn member_role_set(p: &Value) -> Check {
    uuid(p, "actor_id")?;
    one_of(p, "role", &ROLES)?;
    optional(p, "public_key", filled)
}

fn criteria_version_published(p: &Value) -> Check {
    integer(p, "version", 1)?;
    optional(p, "text", is_text)?;
    for key in ["include_keywords", "exclude_keywords", "exclusion_reasons"] {
        optional(p, key, text_list)?;
    }
    optional(p, "guidance", is_text)?;
    // Version 1 hat keine Liste; sie bleibt gültig und wird beim Lesen umgeformt.
    let items = match p.get("items") {
        None | Some(Value::Null) => return Ok(()),
        Some(Value::Array(items)) => items,
        Some(_) => return Err(tr!("Feld „items“ ist keine Liste.")),
    };
    let mut codes = std::collections::BTreeSet::new();
    for item in items {
        let code = text(item, "code")?;
        if !valid_code(code) {
            return Err(tr!("Das Kürzel „{}“ braucht ein bis acht Buchstaben oder Ziffern.", code));
        }
        if !codes.insert(code) {
            return Err(tr!("Das Kürzel „{}“ kommt mehrfach vor.", code));
        }
        one_of(item, "kind", &["include", "exclude"])?;
        filled(item, "text").map_err(|e| tr!("Kriterium {}: {}", code, e))?;
        optional(item, "element", is_text)?;
        optional(item, "note", is_text)?;
    }
    Ok(())
}

fn records_imported(p: &Value) -> Check {
    uuid(p, "batch_id")?;
    filled(p, "records_sha256")?;
    integer(p, "n_records", 0)?;
    // Version 1 kennt die Herkunft nicht; leer bleibt deshalb erlaubt.
    optional(p, "origin", |p, key| if text(p, key)?.is_empty() { Ok(()) } else { one_of(p, key, &ORIGINS) })?;
    optional(p, "search_id", uuid)?;
    match (p.get("search_id").is_some_and(|v| !v.is_null()), p.get("search_version").is_some_and(|v| !v.is_null())) {
        (true, true) => integer(p, "search_version", 1),
        (false, false) => Ok(()),
        _ => Err(tr!("Suche und Suchversion gehören zusammen.")),
    }
}

/// Ob ein Text ein Datum der Form JJJJ-MM-TT ist.
pub fn is_date(value: &str) -> bool {
    let b = value.as_bytes();
    let digits = |range: std::ops::Range<usize>| b[range].iter().all(u8::is_ascii_digit);
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' || !digits(0..4) || !digits(5..7) || !digits(8..10) {
        return false;
    }
    let (month, day) = (value[5..7].parse::<u32>().unwrap_or(0), value[8..10].parse::<u32>().unwrap_or(0));
    (1..=12).contains(&month) && (1..=31).contains(&day)
}

fn date(p: &Value, key: &str) -> Check {
    if is_date(text(p, key)?) {
        return Ok(());
    }
    Err(tr!("Feld „{}“ ist kein Datum der Form JJJJ-MM-TT.", key))
}

fn search_version_published(p: &Value) -> Check {
    uuid(p, "search_id")?;
    integer(p, "version", 1)?;
    optional(p, "previous_version", |p, key| integer(p, key, 1))?;
    filled(p, "source")?;
    one_of(p, "origin", &ORIGINS)?;
    filled(p, "query")?;
    date(p, "searched_on")?;
    for key in ["platform", "limits", "change_note"] {
        optional(p, key, is_text)?;
    }
    optional(p, "hit_limit", |p, key| integer(p, key, 1))?;
    optional(p, "hits", |p, key| integer(p, key, 0))?;
    optional(p, "lines", search_lines)
}

/// Höchstzahl der Zeilen einer Suche, je mit eigener Trefferzahl.
pub const MAX_SEARCH_LINES: usize = 200;

/// Die Zeilen einer Suche: Bezeichnung (etwa „#3“), Teilstring und die Trefferzahl dieser Zeile.
fn search_lines(p: &Value, key: &str) -> Check {
    let lines = p.get(key).and_then(Value::as_array).ok_or_else(|| tr!("Feld „{}“ ist keine Liste.", key))?;
    if lines.len() > MAX_SEARCH_LINES {
        return Err(tr!("Eine Suche hat höchstens {} Zeilen.", MAX_SEARCH_LINES));
    }
    for line in lines {
        if text(line, "label")?.chars().count() > MAX_LABEL {
            return Err(tr!("Feld „{}“ hat höchstens {} Zeichen.", "label", MAX_LABEL));
        }
        filled(line, "query")?;
        optional(line, "hits", |p, key| integer(p, key, 0))?;
    }
    Ok(())
}

fn search_peer_reviewed(p: &Value) -> Check {
    uuid(p, "search_id")?;
    integer(p, "version", 1)?;
    date(p, "reviewed_on")?;
    filled(p, "note")?;
    optional(p, "reviewer", uuid)
}

fn duplicates_resolved(p: &Value) -> Check {
    if p.get("bulk").is_some_and(|b| !b.is_boolean()) {
        return Err(tr!("Feld „bulk“ ist kein Wahrheitswert."));
    }
    let pairs =
        p.get("pairs").and_then(Value::as_array).ok_or_else(|| tr!("Feld „pairs“ fehlt oder ist keine Liste."))?;
    if pairs.is_empty() || pairs.len() > MAX_PAIRS {
        return Err(tr!("Ein Ereignis entscheidet 1 bis {} Paare.", MAX_PAIRS));
    }
    for pair in pairs {
        uuid(pair, "a")?;
        uuid(pair, "b")?;
        one_of(pair, "decision", &["duplicate", "distinct"])?;
        let (a, b) = (text(pair, "a")?, text(pair, "b")?);
        if a == b {
            return Err(tr!("Ein Paar braucht zwei verschiedene Einträge."));
        }
        let keep = pair.get("keep").and_then(Value::as_str);
        match (text(pair, "decision")?, keep) {
            ("duplicate", Some(k)) if k == a || k == b => {}
            ("duplicate", _) => return Err(tr!("Bei einer Dublette muss „keep“ einer der beiden Einträge sein.")),
            (_, None) => {}
            (_, Some(_)) => return Err(tr!("„keep“ gehört nur zu einer Dublette.")),
        }
    }
    Ok(())
}

/// Die Regeln für Dublettenvorschläge (`duplicates::Rules`): Voreinstellung, Version, Schwellen in Prozent,
/// Abstand der Jahre und die verglichenen Felder. Die letzte gilt.
fn duplicate_rules_set(p: &Value) -> Check {
    integer(p, "version", 1)?;
    for key in ["title_suggest", "title_safe", "author_min", "year_tolerance"] {
        integer(p, key, 0)?;
    }
    let rules: crate::duplicates::Rules =
        serde_json::from_value(p.clone()).map_err(|_| tr!("Die Regeln für Dubletten sind unvollständig."))?;
    rules.check()
}

/// Höchstzahl der Dubletten in einem Vermerk über eine Deduplizierung außerhalb der App.
pub const MAX_EXTERNAL_DUPLICATES: i64 = 10_000_000;

/// Dubletten, die vor dem Import in einer anderen Anwendung entfernt wurden: Anwendung und Anzahl.
/// Ein späterer Vermerk mit derselben `entry` ersetzt den früheren; die Anzahl 0 nimmt ihn zurück.
fn external_duplicates_recorded(p: &Value) -> Check {
    uuid(p, "entry")?;
    filled(p, "tool")?;
    if text(p, "tool")?.chars().count() > MAX_LABEL {
        return Err(tr!("Feld „{}“ hat höchstens {} Zeichen.", "tool", MAX_LABEL));
    }
    integer(p, "removed", 0)?;
    if p.get("removed").and_then(Value::as_i64).is_some_and(|n| n > MAX_EXTERNAL_DUPLICATES) {
        return Err(tr!("Feld „{}“ ist größer als {}.", "removed", MAX_EXTERNAL_DUPLICATES));
    }
    if text(p, "note")?.chars().count() > MAX_EVIDENCE {
        return Err(tr!("Feld „{}“ ist länger als {} Zeichen.", "note", MAX_EVIDENCE));
    }
    Ok(())
}

/// Kategorien und synthetisierte Befunde der Meta-Aggregation; der ganze Stand in einem Ereignis.
fn meta_aggregation_set(p: &Value) -> Check {
    use crate::synthesis::{MetaAggregation, MAX_CATEGORIES, MAX_CATEGORY_FINDINGS, MAX_SYNTHESES};
    let meta: MetaAggregation =
        serde_json::from_value(p.clone()).map_err(|_| tr!("Die Meta-Aggregation hat nicht die erwartete Form."))?;
    if meta.categories.len() > MAX_CATEGORIES || meta.syntheses.len() > MAX_SYNTHESES {
        return Err(tr!("Höchstens {} Kategorien und {} synthetisierte Befunde.", MAX_CATEGORIES, MAX_SYNTHESES));
    }
    for c in &meta.categories {
        if c.label.chars().count() > MAX_LABEL || c.findings.len() > MAX_CATEGORY_FINDINGS {
            return Err(tr!("Eine Kategorie ist zu groß."));
        }
        if c.findings.iter().any(|f| f.is_empty() || f.chars().count() > 400) {
            return Err(tr!("Eine Kategorie nennt einen Befund ohne gültige Referenz."));
        }
    }
    if meta.syntheses.iter().any(|s| s.statement.chars().count() > MAX_EVIDENCE || s.categories.len() > MAX_CATEGORIES)
    {
        return Err(tr!("Ein synthetisierter Befund ist zu lang."));
    }
    meta.check()
}

/// Höchstzahl der Personen, die eine Runde als Abstimmende nennt.
pub const MAX_VOTERS: usize = 200;

fn uuid_list(p: &Value, key: &str, max: usize) -> Check {
    let items = p.get(key).and_then(Value::as_array).ok_or_else(|| tr!("Feld „{}“ ist keine Liste.", key))?;
    if items.len() > max {
        return Err(tr!("Feld „{}“ hat höchstens {} Einträge.", key, max));
    }
    match items.iter().all(|v| v.as_str().is_some_and(|s| Uuid::parse_str(s).is_ok())) {
        true => Ok(()),
        false => Err(tr!("Feld „{}“ ist keine gültige ID.", key)),
    }
}

fn retraction_check_recorded(p: &Value) -> Check {
    use crate::retractions::{kind_key, MAX_CHECKED, MAX_NOTICES, SCOPES, SOURCE};
    uuid(p, "check")?;
    one_of(p, "source", &[SOURCE])?;
    one_of(p, "scope", &SCOPES)?;
    uuid_list(p, "records", MAX_CHECKED)?;
    uuid_list(p, "batches", MAX_CHECKED)?;
    for key in ["n_checked", "n_without_doi", "n_unknown"] {
        integer(p, key, 0)?;
    }
    let notices =
        p.get("notices").and_then(Value::as_array).ok_or_else(|| tr!("Feld „{}“ ist keine Liste.", "notices"))?;
    if notices.len() > MAX_NOTICES {
        return Err(tr!("Feld „{}“ hat höchstens {} Einträge.", "notices", MAX_NOTICES));
    }
    for n in notices {
        uuid(n, "record_id")?;
        for key in ["doi", "notice_doi", "type"] {
            filled(n, key)?;
            short(n, key, 255)?;
        }
        if kind_key(text(n, "type")?) != text(n, "type")? {
            return Err(tr!("Feld „{}“ hat einen unzulässigen Wert.", "type"));
        }
        short(n, "label", MAX_LABEL)?;
        short(n, "source", MAX_LABEL)?;
        let date = text(n, "date")?;
        if !date.is_empty() && !is_date(date) {
            return Err(tr!("Feld „{}“ ist kein Datum.", "date"));
        }
    }
    Ok(())
}

/// Form und Zusammenhang der Nutzlast; die Signatur des Dienstes prüfen Projektion und Prüfwerkzeug.
fn log_state_timestamped(p: &Value) -> Check {
    use crate::timestamp::{heads_of, heads_sha256, MAX_HEADS, MAX_TOKEN_TEXT};
    uuid(p, "anchor")?;
    filled(p, "tsa")?;
    short(p, "tsa", 255)?;
    integer(p, "n_events", 1)?;
    if crate::tsp::seconds(text(p, "time")?).is_err() {
        return Err(tr!("Feld „{}“ ist kein Datum.", "time"));
    }
    let heads = heads_of(p).filter(|h| !h.is_empty()).ok_or_else(|| tr!("Feld „{}“ ist keine Liste.", "heads"))?;
    if heads.len() > MAX_HEADS {
        return Err(tr!("Feld „{}“ hat höchstens {} Einträge.", "heads", MAX_HEADS));
    }
    if heads_sha256(&heads).ok().as_deref() != Some(text(p, "heads_sha256")?) {
        return Err(tr!("Feld „{}“ hat einen unzulässigen Wert.", "heads_sha256"));
    }
    filled(p, "token")?;
    short(p, "token", MAX_TOKEN_TEXT)
}

fn retraction_reviewed(p: &Value) -> Check {
    uuid(p, "record_id")?;
    filled(p, "notice_doi")?;
    short(p, "notice_doi", 255)?;
    one_of(p, "decision", &crate::retractions::DECISIONS)?;
    filled(p, "note")?;
    short(p, "note", MAX_RATIONALE)
}

/// Ob ein Text ein Pfad unterhalb des verknüpften Ordners ist: relativ, mit `/` getrennt, ohne `..`.
pub fn is_relative_path(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('/')
        && !value.contains('\\')
        && !value.contains('\0')
        && value.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Schlüssel eines Zotero-Objekts: acht Zeichen aus Großbuchstaben und Ziffern.
pub fn is_zotero_key(value: &str) -> bool {
    value.len() == 8 && value.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

fn zotero_key(p: &Value, key: &str) -> Check {
    if is_zotero_key(text(p, key)?) {
        return Ok(());
    }
    Err(tr!("Feld „{}“ ist kein Zotero-Schlüssel.", key))
}

fn fulltext_status_set(p: &Value) -> Check {
    uuid(p, "record_id")?;
    one_of(p, "status", &FULLTEXT_STATUS)?;
    match text(p, "status")? {
        "retrieved" => {
            one_of(p, "origin", &FULLTEXT_ORIGINS)?;
            let sum = text(p, "sha256")?;
            if sum.len() != 64 || !sum.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
                return Err(tr!("Feld „sha256“ ist keine Prüfsumme."));
            }
            integer(p, "size", 0)?;
            match text(p, "origin")? {
                "folder" if is_relative_path(text(p, "path")?) => Ok(()),
                "folder" => Err(tr!("Feld „path“ ist kein Pfad innerhalb des Ordners.")),
                "library" if is_relative_path(text(p, "path")?) => one_of(p, "tool", &LIBRARY_TOOLS),
                "library" => Err(tr!("Feld „path“ ist kein Pfad innerhalb der Bibliothek.")),
                _ => zotero_key(p, "zotero_key"),
            }
        }
        "unavailable" => filled(p, "reason"),
        _ => Ok(()),
    }
}

fn zotero_library_linked(p: &Value) -> Check {
    one_of(p, "library_type", &["user", "group"])?;
    integer(p, "library_id", 0)?;
    optional(p, "collection_key", zotero_key)?;
    filled(p, "name")
}

/// Die Bibliothek für das Team: Programm und Dateiname, nie ein Pfad dieses Rechners.
fn library_linked(p: &Value) -> Check {
    one_of(p, "tool", &LIBRARY_TOOLS)?;
    filled(p, "name")?;
    if text(p, "name")?.contains(['/', '\\']) {
        return Err(tr!("Feld „name“ ist ein Pfad; erwartet wird nur der Name der Datei."));
    }
    Ok(())
}

fn zotero_item_mapped(p: &Value) -> Check {
    let items =
        p.get("items").and_then(Value::as_array).ok_or_else(|| tr!("Feld „items“ fehlt oder ist keine Liste."))?;
    if items.is_empty() || items.len() > MAX_MAPPINGS {
        return Err(tr!("Ein Ereignis ordnet 1 bis {} Einträge zu.", MAX_MAPPINGS));
    }
    for item in items {
        uuid(item, "record_id")?;
        // Ohne Schlüssel ist die Zuordnung aufgehoben.
        optional(item, "item_key", zotero_key)?;
    }
    Ok(())
}

/// Höchstzahl der Einträge in einem Bündel.
pub const MAX_STUDY_RECORDS: usize = 50;
/// Längste Bezeichnung eines Bündels und längster Schlüssel einer Quellenart.
pub const MAX_LABEL: usize = 200;

fn id_list<'a>(p: &'a Value, key: &str) -> std::result::Result<Vec<&'a str>, String> {
    let list = p.get(key).and_then(Value::as_array).ok_or(tr!("Feld „{}“ fehlt oder ist keine Liste.", key))?;
    let mut out = Vec::new();
    for item in list {
        let id = item.as_str().filter(|s| Uuid::parse_str(s).is_ok());
        let id = id.ok_or(tr!("Feld „{}“ enthält etwas, das keine ID ist.", key))?;
        if out.contains(&id) {
            return Err(tr!("Feld „{}“ nennt einen Eintrag doppelt.", key));
        }
        out.push(id);
    }
    Ok(out)
}

/// Ein Bündel nennt mindestens zwei Einträge und einen davon als Haupteintrag. Eine leere Liste löst
/// das Bündel auf.
fn records_linked_to_study(p: &Value) -> Check {
    uuid(p, "study_id")?;
    if text(p, "label")?.chars().count() > MAX_LABEL {
        return Err(tr!("Die Bezeichnung hat höchstens {} Zeichen.", MAX_LABEL));
    }
    let records = id_list(p, "records")?;
    let primary = p.get("primary").and_then(Value::as_str);
    match (records.len(), primary) {
        (0, None) => Ok(()),
        (0, Some(_)) => Err(tr!("Ein aufgelöstes Bündel hat keinen Haupteintrag.")),
        (1, _) => Err(tr!("Ein Bündel braucht mindestens zwei Einträge.")),
        (n, _) if n > MAX_STUDY_RECORDS => Err(tr!("Ein Bündel hat höchstens {} Einträge.", MAX_STUDY_RECORDS)),
        (_, Some(primary)) if records.contains(&primary) => Ok(()),
        _ => Err(tr!("Der Haupteintrag muss einer der Einträge des Bündels sein.")),
    }
}

/// Quellenart für einen oder mehrere Einträge; ein leerer Text nimmt sie zurück.
fn source_type_set(p: &Value) -> Check {
    let records = id_list(p, "records")?;
    if records.is_empty() || records.len() > MAX_PAIRS {
        return Err(tr!("Ein Ereignis setzt die Quellenart für 1 bis {} Einträge.", MAX_PAIRS));
    }
    if text(p, "source_type")?.chars().count() > MAX_LABEL {
        return Err(tr!("Die Quellenart hat höchstens {} Zeichen.", MAX_LABEL));
    }
    Ok(())
}

/// Registrierung des Protokolls: Tag, Register und Kennung. Die Kennung darf leer sein, etwa bei
/// einem Protokoll, das nur intern vorliegt.
fn protocol_registered(p: &Value) -> Check {
    date(p, "registered_on")?;
    filled(p, "registry")?;
    for key in ["registry", "identifier"] {
        if text(p, key)?.chars().count() > MAX_LABEL {
            return Err(tr!("Feld „{}“ hat höchstens {} Zeichen.", key, MAX_LABEL));
        }
    }
    optional(p, "note", is_text)
}

/// Eigene Texte zur Vorbereitung der Registrierung: Formular und je Feld ein Text; leer nimmt zurück.
fn protocol_drafted(p: &Value) -> Check {
    one_of(p, "form", &crate::registration::FORMS)?;
    let answers = p.get("answers").and_then(Value::as_object).ok_or_else(|| tr!("Feld „answers“ fehlt."))?;
    if answers.is_empty() || answers.len() > forms::MAX_FIELDS {
        return Err(tr!("Ein Eintrag enthält 1 bis {} Felder.", forms::MAX_FIELDS));
    }
    for (key, value) in answers {
        if !forms::valid_key(key) {
            return Err(tr!("„{}“ ist kein Schlüssel eines Feldes.", key));
        }
        match value.as_str() {
            Some(text) if text.chars().count() <= crate::registration::MAX_ANSWER => {}
            Some(_) => return Err(tr!("Feld „{}“ ist zu lang.", key)),
            None => return Err(tr!("Feld „{}“ ist kein Text.", key)),
        }
    }
    Ok(())
}

/// Eine Formularversion: Zweck, Name und Felder. Ob ein Feld seinen Typ behält, prüft der Dienst.
fn form_version_published(p: &Value) -> Check {
    uuid(p, "form_id")?;
    integer(p, "version", 1)?;
    one_of(p, "purpose", &PURPOSES)?;
    filled(p, "name")?;
    optional(p, "change_note", is_text)?;
    let fields = p.get("fields").cloned().ok_or_else(|| tr!("Feld „fields“ fehlt."))?;
    let fields: Vec<Field> =
        serde_json::from_value(fields).map_err(|_| tr!("Die Felder des Formulars sind nicht lesbar."))?;
    forms::check_fields(&fields)
}

fn form_confirmed(p: &Value) -> Check {
    uuid(p, "form_id")?;
    integer(p, "version", 1)
}

/// Wert eines Feldes, von einer Person oder als geklärter Wert. Ob er zum Feld passt, prüfen Dienst
/// und Einlesen gegen das Formular der Stufe.
fn form_value_recorded(p: &Value) -> Check {
    uuid(p, "record_id")?;
    if !forms::valid_key(text(p, "field")?) {
        return Err(tr!("Feld „field“ ist kein Schlüssel eines Formularfeldes."));
    }
    integer(p, "group_index", 0)?;
    integer(p, "form_version", 1)?;
    forms::check_shape(p.get("value").unwrap_or(&Value::Null))?;
    optional(p, "source", |p, key| forms::check_source(&p[key]))?;
    optional(p, "instance", |p, key| match text(p, key)?.chars().count() <= forms::MAX_INSTANCE_LABEL {
        true => Ok(()),
        false => Err(tr!("Feld „{}“ ist zu lang.", key)),
    })?;
    optional(p, "note", is_text)
}

fn form_entry_completed(p: &Value) -> Check {
    uuid(p, "record_id")?;
    integer(p, "form_version", 1)?;
    optional(p, "seconds", |p, key| integer(p, key, 0))
}

fn stage_instance_opened(p: &Value) -> Check {
    filled(p, "name")?;
    if !p.get("blind").is_some_and(Value::is_boolean) {
        return Err(tr!("Feld „blind“ fehlt oder ist kein Wahrheitswert."));
    }
    integer(p, "min_reviewers", 1)?;
    optional(p, "maybe_as", |p, key| one_of(p, key, &["include", "exclude"]))?;
    integer(p, "n_records", 0)?;
    filled(p, "record_ids_sha256")?;
    optional(p, "station", filled)?;
    optional(p, "round", |p, key| integer(p, key, 1))?;
    optional(p, "decision_rule", |p, key| one_of(p, key, &DECISION_RULES))?;
    optional(p, "conflict_rule", |p, key| one_of(p, key, &CONFLICT_RULES))?;
    optional(p, "reason_required", |p, key| match p[key].is_boolean() {
        true => Ok(()),
        false => Err(tr!("Feld „{}“ ist kein Wahrheitswert.", key)),
    })?;
    optional(p, "form_id", uuid)?;
    optional(p, "form_version", |p, key| integer(p, key, 1))?;
    optional(p, "source_types", text_list)?;
    optional(p, "list_origin", is_text)?;
    optional(p, "carried", |p, key| integer(p, key, 1))?;
    optional(p, "voters", |p, key| uuid_list(p, key, MAX_VOTERS))?;
    optional(p, "ai_second_vote", |p, key| match p[key].is_boolean() {
        true => Ok(()),
        false => Err(tr!("Feld „{}“ ist kein Wahrheitswert.", key)),
    })?;
    optional(p, "verify", |p, key| {
        let v = &p[key];
        optional(v, "origin", is_text).map_err(|e| tr!("Feld „{}“: {}", key, e))?;
        one_of(v, "scope", &["all", "sample", "list"]).map_err(|e| tr!("Feld „{}“: {}", key, e))?;
        if v["scope"] == "list" {
            let ok = v.get("records").and_then(Value::as_array).is_some_and(|items| {
                !items.is_empty() && items.iter().all(|r| r.as_str().is_some_and(|r| Uuid::parse_str(r).is_ok()))
            });
            if !ok {
                return Err(tr!("Feld „{}“: Die Liste der zu prüfenden Einträge fehlt oder ist ungültig.", key));
            }
        }
        if v["scope"] == "sample" {
            let percent = v.get("percent").and_then(Value::as_i64);
            if !percent.is_some_and(|n| (1..=100).contains(&n)) {
                return Err(tr!("Feld „{}“: Der Anteil der Stichprobe muss zwischen 1 und 100 Prozent liegen.", key));
            }
            integer(v, "seed", 0).map_err(|e| tr!("Feld „{}“: {}", key, e))?;
        }
        Ok(())
    })
}

fn workflow_version_published(p: &Value) -> Check {
    integer(p, "version", 1)?;
    let template = p.get("template").ok_or_else(|| tr!("Feld „template“ fehlt."))?;
    Template::parse(template).map(|_| ())
}

fn gate_evaluated(p: &Value) -> Check {
    filled(p, "station")?;
    integer(p, "round", 1)?;
    serde_json::from_value::<GateResult>(p.clone())
        .map(|_| ())
        .map_err(|_| tr!("Das Ergebnis des Gates ist nicht lesbar."))
}

fn gate_overridden(p: &Value) -> Check {
    filled(p, "station")?;
    integer(p, "round", 0)?;
    filled(p, "reason")
}

fn snapshot_taken(p: &Value) -> Check {
    filled(p, "hash")?;
    if !p.get("heads").is_some_and(Value::is_array) {
        return Err(tr!("Feld „heads“ fehlt oder ist keine Liste."));
    }
    Ok(())
}

fn vote(p: &Value) -> Check {
    uuid(p, "record_id")?;
    one_of(p, "decision", &["include", "exclude", "maybe"])?;
    optional(p, "primary_reason", filled)?;
    optional(p, "reasons", text_list)?;
    optional(p, "note", is_text)?;
    // Aus einem anderen Programm übernommen: Tag der Entscheidung und Name der Datei.
    optional(p, "decided_on", |p, key| match p[key].as_str().is_some_and(is_date) {
        true => Ok(()),
        false => Err(tr!("Feld „{}“ ist kein Datum der Form JJJJ-MM-TT.", key)),
    })?;
    optional(p, "imported_from", filled)
}

fn record_flagged(p: &Value) -> Check {
    uuid(p, "record_id")?;
    optional(p, "note", is_text)
}

/// Regeln, nach denen eine Stufe in Teilmengen geteilt wird: zufällig oder in der Reihenfolge von
/// Titel, Autorinnen und Autoren, Jahr oder der Stufe selbst.
pub const SUBSET_RULES: [&str; 5] = ["random", "title", "author", "year", "position"];
/// Höchstzahl der Teilmengen einer Stufe.
pub const MAX_SUBSETS: i64 = 100;
/// Höchstzahl der Personen einer Teilmenge.
pub const MAX_SUBSET_PEOPLE: usize = 50;

/// Teilmengen einer Stufe: festgelegt, zugewiesen, übernommen. Sie liegen in der Hauptkette und
/// gelten für Screening- wie für Formular-Stufen.
pub fn is_subset(event_type: &str) -> bool {
    matches!(event_type, "SubsetsDefined" | "SubsetsAssigned" | "SubsetClaimed")
}

/// `n` gleich 0 hebt die Aufteilung auf. Der Seed gehört zur zufälligen Aufteilung.
fn subsets_defined(p: &Value) -> Check {
    uuid(p, "split")?;
    one_of(p, "rule", &SUBSET_RULES)?;
    integer(p, "n", 0)?;
    let n = p.get("n").and_then(Value::as_i64).unwrap_or(0);
    if n == 1 || n > MAX_SUBSETS {
        return Err(tr!("Eine Stufe hat zwischen 2 und {} Teilmengen.", MAX_SUBSETS));
    }
    optional(p, "seed", |p, key| integer(p, key, 0))?;
    if n > 0 && p.get("rule").and_then(Value::as_str) == Some("random") && p.get("seed").is_none_or(Value::is_null) {
        return Err(tr!("Die zufällige Aufteilung braucht einen Seed."));
    }
    optional(p, "subsets_sha256", is_text)
}

fn subsets_assigned(p: &Value) -> Check {
    uuid(p, "split")?;
    let list = p
        .get("assignments")
        .and_then(Value::as_array)
        .ok_or(tr!("Feld „{}“ fehlt oder ist keine Liste.", "assignments"))?;
    if list.is_empty() || list.len() > MAX_SUBSETS as usize {
        return Err(tr!("Eine Zuweisung nennt zwischen 1 und {} Teilmengen.", MAX_SUBSETS));
    }
    for item in list {
        integer(item, "subset", 1)?;
        if id_list(item, "actors")?.len() > MAX_SUBSET_PEOPLE {
            return Err(tr!("Eine Teilmenge hat höchstens {} Personen.", MAX_SUBSET_PEOPLE));
        }
    }
    Ok(())
}

fn subset_claimed(p: &Value) -> Check {
    uuid(p, "split")?;
    integer(p, "subset", 1)?;
    match p.get("claimed").is_some_and(Value::is_boolean) {
        true => Ok(()),
        false => Err(tr!("Feld „{}“ fehlt oder ist kein Wahrheitswert.", "claimed")),
    }
}

/// Längster Begründungstext eines KI-Vorschlags, in Zeichen.
pub const MAX_RATIONALE: usize = 4000;

/// Die Leitung erlaubt KI-Vorschläge im Review oder schaltet sie ab.
fn review_renamed(p: &Value) -> Check {
    filled(p, "title")
}

// Bestätigt den Stand eines Reproduktionspakets: Prüfsummen über die Einträge ohne Abstract und über
// die Enden aller Ketten, siehe `publication`.
fn reproduction_package_exported(p: &Value) -> Check {
    filled(p, "records_sha256")?;
    filled(p, "heads_sha256")?;
    integer(p, "n_records", 0)?;
    integer(p, "n_events", 1)
}

fn ai_policy_set(p: &Value) -> Check {
    match p.get("allowed") {
        Some(Value::Bool(_)) => Ok(()),
        _ => Err(tr!("Feld „{}“ fehlt oder ist kein Ja-Nein-Wert.", "allowed")),
    }
}

// Die Entscheidung heißt hier `suggested` und nicht `decision`: Ein Vorschlag ist keine Stimme, und die
// Regeln für Ausschlussgründe gelten für ihn nicht.
/// Felder, die sich in einer offenen Runde ändern lassen.
pub const CHANGEABLE_RULES: [&str; 7] =
    ["decision_rule", "min_reviewers", "maybe_as", "conflict_rule", "verify", "ai_second_vote", "roles"];

/// Änderung der Regeln einer offenen Runde: die geänderten Felder und eine Begründung.
fn stage_rules_changed(p: &Value) -> Check {
    filled(p, "reason")?;
    let changes = p.get("changes").and_then(Value::as_object).ok_or_else(|| tr!("Feld „changes“ fehlt."))?;
    if changes.is_empty() || changes.keys().any(|k| !CHANGEABLE_RULES.contains(&k.as_str())) {
        return Err(tr!("Feld „changes“ nennt keine oder eine unbekannte Regel."));
    }
    if let Some(v) = changes.get("decision_rule") {
        one_of(&json!({"v": v}), "v", &DECISION_RULES)?;
    }
    if let Some(v) = changes.get("conflict_rule") {
        one_of(&json!({"v": v}), "v", &CONFLICT_RULES)?;
    }
    if let Some(v) = changes.get("min_reviewers") {
        integer(&json!({"v": v}), "v", 1)?;
    }
    Ok(())
}

/// Woher die Einträge einer Erweiterung der Prüfmenge kommen.
pub const EXTENSION_SOURCES: [&str; 3] = ["random", "list", "all"];

/// Erweiterung der Prüfmenge: die Einträge und wie sie bestimmt wurden. Eine leere Liste nimmt die
/// Erweiterung zurück.
fn verification_extended(p: &Value) -> Check {
    uuid(p, "extension")?;
    one_of(p, "source", &EXTENSION_SOURCES)?;
    let records = p.get("records").and_then(Value::as_array).ok_or_else(|| tr!("Feld „records“ fehlt."))?;
    if !records.iter().all(|r| r.as_str().is_some_and(|r| Uuid::parse_str(r).is_ok())) {
        return Err(tr!("Feld „records“ enthält eine ungültige ID."));
    }
    optional(p, "decision", |p, key| one_of(p, key, &["include", "exclude", "maybe"]))?;
    optional(p, "percent", |p, key| integer(p, key, 1))?;
    optional(p, "count", |p, key| integer(p, key, 1))?;
    optional(p, "seed", |p, key| integer(p, key, 0))?;
    optional(p, "origin", is_text)?;
    optional(p, "note", is_text)
}

/// Relevanzsortierung einer Screening-Stufe: Verfahren (`ranking::METHODS`), seine Version und der Seed;
/// `off` schaltet sie aus. Werte des Modells stehen nie im Log.
fn screening_ranking_set(p: &Value) -> Check {
    one_of(p, "method", &crate::ranking::METHODS)?;
    let method = p.get("method").and_then(Value::as_str);
    if method != Some("off") {
        integer(p, "version", 1)?;
    }
    if method == Some("semantic") {
        let model = p.get("model").and_then(Value::as_str).map(str::trim).unwrap_or("");
        if model.is_empty() || model.chars().count() > crate::ranking::MAX_MODEL {
            return Err(tr!("Für die Sortierung mit Bedeutungsvektoren fehlt das Modell."));
        }
    } else if p.get("model").is_some() {
        return Err(tr!("Ein Modell gibt es nur bei der Sortierung mit Bedeutungsvektoren."));
    }
    optional(p, "seed", |p, key| integer(p, key, 0))
}

/// Die Leitung beendet die Sichtung einer Screening-Stufe, bevor alle Einträge gesichtet sind
/// (`stopped`), oder nimmt das zurück. Beim Beenden: Begründung und der Stand des Tests fürs Aufhören
/// in ganzen Zahlen (gesichtet, gesamt, eingeschlossen, Recall mit 95 % Konfidenz in Prozent).
fn screening_stopped(p: &Value) -> Check {
    match p.get("stopped").and_then(Value::as_bool) {
        None => Err(tr!("Feld „stopped“ fehlt.")),
        Some(false) => Ok(()),
        Some(true) => {
            filled(p, "reason")?;
            short(p, "reason", MAX_RATIONALE)?;
            integer(p, "n_seen", 0)?;
            integer(p, "n_total", 0)?;
            integer(p, "n_included", 0)?;
            optional(p, "recall_at_least", |p, key| integer(p, key, 0))
        }
    }
}

/// Bewertungen durch die KI für die Relevanzsortierung: Modell, Skala, Prüfsumme des Prompts ohne den
/// Eintrag und je Eintrag eine ganze Zahl von 0 bis zur Skala.
fn ai_prior_recorded(p: &Value) -> Check {
    filled(p, "model")?;
    filled(p, "prompt_sha256")?;
    if p.get("scale").and_then(Value::as_i64) != Some(crate::prior::SCALE) {
        return Err(tr!("Feld „scale“ muss {} sein.", crate::prior::SCALE));
    }
    let scores = p.get("scores").and_then(Value::as_object).ok_or_else(|| tr!("Feld „scores“ fehlt."))?;
    if scores.is_empty() || scores.len() > crate::prior::MAX_SCORES {
        return Err(tr!("Feld „scores“ muss 1 bis {} Einträge haben.", crate::prior::MAX_SCORES));
    }
    for (record, score) in scores {
        if Uuid::parse_str(record).is_err() {
            return Err(tr!("Feld „scores“: „{}“ ist keine ID eines Eintrags.", record));
        }
        if !score.as_i64().is_some_and(|s| (0..=crate::prior::SCALE).contains(&s)) {
            return Err(tr!("Feld „scores“: Bewertung muss eine ganze Zahl von 0 bis {} sein.", crate::prior::SCALE));
        }
    }
    Ok(())
}

/// Regeln, nach denen mehrere Läufe eines KI-Screenings einen Eintrag einschließen.
pub const AI_SCREENING_RULES: [&str; 3] = ["any", "majority", "all"];

/// Ein KI-Screening außerhalb der App: Modell, Prompt, Läufe, Regel und je Eintrag das Ergebnis.
/// Ein leeres `decisions` nimmt den Vermerk zurück.
fn ai_screening_recorded(p: &Value) -> Check {
    uuid(p, "entry")?;
    filled(p, "model")?;
    optional(p, "prompt", is_text)?;
    integer(p, "runs", 1)?;
    one_of(p, "rule", &AI_SCREENING_RULES)?;
    optional(p, "note", is_text)?;
    optional(p, "source", is_text)?;
    let decisions = p.get("decisions").and_then(Value::as_object).ok_or_else(|| tr!("Feld „decisions“ fehlt."))?;
    for (record, decision) in decisions {
        if Uuid::parse_str(record).is_err() {
            return Err(tr!("Feld „decisions“: „{}“ ist keine ID eines Eintrags.", record));
        }
        if !matches!(decision.as_str(), Some("include" | "exclude")) {
            return Err(tr!("Feld „decisions“: Ergebnis muss include oder exclude sein."));
        }
    }
    Ok(())
}

fn ai_suggestion_received(p: &Value) -> Check {
    uuid(p, "record_id")?;
    filled(p, "model")?;
    filled(p, "prompt_sha256")?;
    one_of(p, "suggested", &["include", "exclude", "maybe"])?;
    optional(p, "reason", filled)?;
    if text(p, "rationale")?.chars().count() > MAX_RATIONALE {
        return Err(tr!("Feld „{}“ ist länger als {} Zeichen.", "rationale", MAX_RATIONALE));
    }
    Ok(())
}

fn ai_suggestion_resolved(p: &Value) -> Check {
    uuid(p, "record_id")?;
    uuid(p, "suggestion")?;
    one_of(p, "outcome", &["accepted", "declined"])
}

/// Längste Belegstelle zu einem vorgeschlagenen Wert, in Zeichen.
pub const MAX_EVIDENCE: usize = 1000;

/// Vorschläge der KI zu den Feldern eines Formulars liegen in der Kette einer Formular-Stufe.
pub fn is_extraction(event_type: &str) -> bool {
    event_type.starts_with("AiExtraction")
}

// Je Feld ein Wert in der Form eines Formularwerts, dazu Belegstelle und Seite. Leere Vorschläge stehen
// nicht im Ereignis. Ob ein Wert zum Feld passt, prüfen Dienst und Einlesen gegen das Formular der Stufe.
fn ai_extraction_received(p: &Value) -> Check {
    uuid(p, "record_id")?;
    filled(p, "model")?;
    filled(p, "prompt_sha256")?;
    filled(p, "fulltext_sha256")?;
    integer(p, "form_version", 1)?;
    let fields = p.get("fields").and_then(Value::as_object).filter(|f| f.len() <= forms::MAX_FIELDS);
    let fields = fields.ok_or_else(|| tr!("Feld „{}“ fehlt oder ist keine Liste von Feldern.", "fields"))?;
    proposed_fields(fields)?;
    // Einträge wiederholbarer Abschnitte: Kennung des Abschnitts → Liste der Einträge, je Eintrag Felder.
    optional(p, "groups", |p, key| {
        let groups = p[key].as_object().filter(|g| g.len() <= forms::MAX_FIELDS);
        let groups = groups.ok_or_else(|| tr!("Feld „{}“ fehlt oder ist keine Liste von Feldern.", key))?;
        for (id, entries) in groups {
            let entries = entries.as_array().filter(|e| e.len() as i64 <= forms::MAX_INSTANCES);
            let entries = entries.ok_or_else(|| tr!("Feld „{}“ fehlt oder ist keine Liste von Feldern.", key))?;
            if !forms::valid_key(id) {
                return Err(tr!("Feld „field“ ist kein Schlüssel eines Formularfeldes."));
            }
            for entry in entries {
                let entry = entry.as_object().filter(|e| e.len() <= forms::MAX_FIELDS);
                proposed_fields(entry.ok_or_else(|| tr!("Feld „{}“ fehlt oder ist keine Liste von Feldern.", key))?)?;
            }
        }
        Ok(())
    })
}

fn proposed_fields(fields: &serde_json::Map<String, Value>) -> Check {
    for (key, proposed) in fields {
        if !forms::valid_key(key) {
            return Err(tr!("Feld „field“ ist kein Schlüssel eines Formularfeldes."));
        }
        match proposed.get("value") {
            None | Some(Value::Null) => return Err(tr!("Ein vorgeschlagener Wert ist leer.")),
            Some(value) => forms::check_shape(value)?,
        }
        if proposed.get("quote").is_some_and(|q| q.as_str().is_none_or(|q| q.chars().count() > MAX_EVIDENCE)) {
            return Err(tr!("Feld „{}“ ist länger als {} Zeichen.", "quote", MAX_EVIDENCE));
        }
        optional(proposed, "page", |p, key| integer(p, key, 1))?;
    }
    Ok(())
}

fn ai_extraction_resolved(p: &Value) -> Check {
    uuid(p, "record_id")?;
    uuid(p, "suggestion")?;
    let most = forms::MAX_FIELDS * forms::MAX_INSTANCES as usize;
    let accepted = p.get("accepted").and_then(Value::as_array).filter(|a| a.len() <= most);
    match accepted.is_some_and(|a| a.iter().all(|k| k.as_str().is_some_and(forms::valid_slot))) {
        true => Ok(()),
        false => Err(tr!("Feld „{}“ fehlt oder ist keine Liste von Feldern.", "accepted")),
    }
}

/// Farben einer Markierung im Volltext.
pub const HIGHLIGHT_COLORS: [&str; 6] = ["yellow", "green", "blue", "pink", "orange", "purple"];
/// Längster markierter Text und längster Kommentar, in Zeichen.
pub const MAX_HIGHLIGHT_TEXT: usize = 4000;
/// Höchste Zahl der Rechtecke einer Markierung (etwa eines je Zeile).
pub const MAX_HIGHLIGHT_RECTS: usize = 200;
/// Seitenbreite und Seitenhöhe in den Einheiten der Rechtecke.
pub const HIGHLIGHT_UNITS: i64 = 10_000;

/// Markierungen und Formularwerte liegen beide in der Kette einer Stufe; nur Markierungen gibt es in
/// Screening- und in Formular-Stufen.
pub fn is_highlight(event_type: &str) -> bool {
    event_type.starts_with("FullTextHighlight")
}

// Die Lage steht in ganzen Zahlen: Rechtecke `[x, y, Breite, Höhe]` in Zehntausendsteln der Seite, von
// links oben. So hängt sie nicht am Zoom, und im Payload steht keine Kommazahl. Ein zweites Ereignis mit
// derselben `highlight` von derselben Person ersetzt das erste (andere Farbe, anderer Kommentar).
fn highlight_added(p: &Value) -> Check {
    uuid(p, "record_id")?;
    uuid(p, "highlight")?;
    let sum = text(p, "sha256")?;
    if sum.len() != 64 || !sum.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(tr!("Feld „{}“ ist keine Prüfsumme.", "sha256"));
    }
    integer(p, "page", 1)?;
    one_of(p, "color", &HIGHLIGHT_COLORS)?;
    for key in ["text", "note"] {
        if text(p, key)?.chars().count() > MAX_HIGHLIGHT_TEXT {
            return Err(tr!("Feld „{}“ ist länger als {} Zeichen.", key, MAX_HIGHLIGHT_TEXT));
        }
    }
    let rects = p.get("rects").and_then(Value::as_array).filter(|r| !r.is_empty() && r.len() <= MAX_HIGHLIGHT_RECTS);
    let inside = |rect: &Value| {
        let n: Vec<i64> = rect.as_array().map(|r| r.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
        rect.as_array().is_some_and(|r| r.len() == 4)
            && n.len() == 4
            && n[0] >= 0
            && n[1] >= 0
            && n[2] >= 1
            && n[3] >= 1
            && n[0] + n[2] <= HIGHLIGHT_UNITS
            && n[1] + n[3] <= HIGHLIGHT_UNITS
    };
    if !rects.is_some_and(|r| r.iter().all(inside)) {
        return Err(tr!("Feld „{}“ nennt keine Rechtecke innerhalb der Seite.", "rects"));
    }
    Ok(())
}

fn highlight_removed(p: &Value) -> Check {
    uuid(p, "record_id")?;
    uuid(p, "highlight")
}

fn consensus_recorded(p: &Value) -> Check {
    uuid(p, "record_id")?;
    one_of(p, "decision", &["include", "exclude"])?;
    optional(p, "primary_reason", filled)?;
    optional(p, "reasons", text_list)?;
    optional(p, "note", is_text)
}

/// Höchstens so viele Zeichen in einem Feld.
fn short(p: &Value, key: &str, max: usize) -> Check {
    if text(p, key)?.chars().count() > max {
        return Err(tr!("Feld „{}“ ist länger als {} Zeichen.", key, max));
    }
    Ok(())
}

/// Geänderte Begriffe ganz, entfernte per ID. Ob Oberbegriffe bekannt sind und Namen eindeutig,
/// prüft der Dienst beim Schreiben; die Projektion übergeht, was nicht passt.
fn thesaurus_changed(p: &Value) -> Check {
    use crate::thesaurus::{MAX_BROADER, MAX_SYNONYMS, MAX_TERMS};
    integer(p, "version", 1)?;
    optional(p, "change_note", |p, key| short(p, key, MAX_EVIDENCE))?;
    let terms = p.get("terms").and_then(Value::as_array).ok_or_else(|| tr!("Feld „{}“ ist keine Liste.", "terms"))?;
    let removed = match p.get("removed") {
        None | Some(Value::Null) => Vec::new(),
        Some(_) => id_list(p, "removed")?,
    };
    if terms.is_empty() && removed.is_empty() || terms.len() + removed.len() > MAX_TERMS {
        return Err(tr!("Ein Ereignis ändert 1 bis {} Begriffe.", MAX_TERMS));
    }
    let mut seen: std::collections::BTreeSet<&str> = removed.into_iter().collect();
    for term in terms {
        uuid(term, "id")?;
        let id = text(term, "id")?;
        if !seen.insert(id) {
            return Err(tr!("Der Begriff {} kommt mehrfach vor.", id));
        }
        filled(term, "name")?;
        short(term, "name", MAX_LABEL)?;
        text_list(term, "synonyms")?;
        let synonyms = term["synonyms"].as_array().map_or(0, Vec::len);
        if synonyms > MAX_SYNONYMS {
            return Err(tr!("Ein Begriff hat höchstens {} Synonyme.", MAX_SYNONYMS));
        }
        if term["synonyms"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|s| s.as_str().is_none_or(|s| s.trim().is_empty() || s.chars().count() > MAX_LABEL))
        {
            return Err(tr!("Ein Synonym ist leer oder länger als {} Zeichen.", MAX_LABEL));
        }
        let broader = id_list(term, "broader")?;
        if broader.len() > MAX_BROADER || broader.contains(&id) {
            return Err(tr!("Ein Begriff hat höchstens {} Oberbegriffe und nie sich selbst.", MAX_BROADER));
        }
        optional(term, "definition", |p, key| short(p, key, MAX_RATIONALE))?;
        optional(term, "source", |p, key| {
            let source = &p[key];
            filled(source, "vocabulary")?;
            for field in ["vocabulary", "id", "edition", "uri"] {
                optional(source, field, |p, key| short(p, key, MAX_LABEL))?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_type_is_listed_once() {
        let mut names: Vec<&str> = CATALOG.iter().map(|s| s.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), CATALOG.len());
    }

    #[test]
    fn upcast_fills_missing_criteria_fields_without_touching_the_event() {
        let mut e: Event = serde_json::from_value(json!({
            "event_id": Uuid::new_v4(), "review_id": Uuid::new_v4(), "actor_id": Uuid::new_v4(), "stream": "main",
            "seq": 1, "type": "CriteriaVersionPublished", "schema_version": 1, "occurred_at": "", "payload": {},
            "stage_instance_id": null, "prev_hash": null, "hash": "", "signature": "",
        }))
        .unwrap();
        e.payload = json!({"version": 1, "text": "Nur Erwachsene", "exclusion_reasons": ["Falsche Population"]});
        let before = e.payload.clone();
        let current = upcast(&e);
        // der alte Text wird ein Kriterium ohne Kürzel, alte Gründe behalten ihren Wortlaut als Kürzel
        assert_eq!(
            current["items"][0],
            json!({"code": "", "element": "", "kind": "include", "text": "Nur Erwachsene", "note": ""})
        );
        assert_eq!(
            (current["items"][1]["code"].as_str(), current["items"][1]["kind"].as_str()),
            (Some("Falsche Population"), Some("exclude"))
        );
        assert_eq!((&current["guidance"], &current["include_keywords"]), (&json!(""), &json!([])));
        assert_eq!(e.payload, before);
        // Version 2 bleibt, wie sie ist
        e.schema_version = 2;
        e.payload = json!({"version": 2, "items": [{"code": "E1", "kind": "exclude", "text": "Kinder"}]});
        assert_eq!(upcast(&e)["items"], e.payload["items"]);
    }

    #[test]
    fn thesaurus_changes_name_terms_or_removals() {
        let check = |p: Value| validate("ThesaurusChanged", 1, None, &p);
        let id = Uuid::new_v4().to_string();
        let term = |extra: Value| {
            let mut t = json!({"id": id, "name": "Schmerz", "synonyms": ["pain"], "broader": [], "definition": ""});
            t.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            t
        };
        assert!(check(json!({"version": 1, "terms": [term(json!({}))]})).is_ok());
        let source = json!({"source": {"vocabulary": "mesh", "id": "D010146", "edition": "2026", "uri": ""}});
        assert!(check(json!({"version": 2, "terms": [term(source)], "removed": []})).is_ok());
        assert!(check(json!({"version": 2, "terms": [], "removed": [Uuid::new_v4().to_string()]})).is_ok());
        assert!(check(json!({"version": 1, "terms": []})).unwrap_err().contains("1 bis"));
        assert!(check(json!({"version": 1, "terms": [term(json!({})), term(json!({}))]}))
            .unwrap_err()
            .contains("mehrfach"));
        assert!(check(json!({"version": 1, "terms": [term(json!({}))], "removed": [id]}))
            .unwrap_err()
            .contains("mehrfach"));
        assert!(check(json!({"version": 1, "terms": [term(json!({"name": " "}))]})).is_err());
        assert!(check(json!({"version": 1, "terms": [term(json!({"synonyms": [""]}))]})).is_err());
        assert!(check(json!({"version": 1, "terms": [term(json!({"broader": [id]}))]})).is_err());
        assert!(check(json!({"version": 1, "terms": [term(json!({"definition": "x".repeat(MAX_RATIONALE + 1)}))]}))
            .is_err());
        assert!(check(json!({"version": 1, "terms": [term(json!({"source": {"id": "D1"}}))]})).is_err());
        let many: Vec<Value> = (0..=crate::thesaurus::MAX_TERMS)
            .map(|_| json!({"id": Uuid::new_v4().to_string(), "name": "x", "synonyms": [], "broader": []}))
            .collect();
        assert!(check(json!({"version": 1, "terms": many})).is_err());
    }

    #[test]
    fn criteria_items_need_unique_codes_and_text() {
        let check =
            |items: Value| validate("CriteriaVersionPublished", 2, None, &json!({"version": 1, "items": items}));
        assert!(
            check(json!([{"code": "I1", "element": "population", "kind": "include", "text": "Erwachsene"}])).is_ok()
        );
        assert!(check(json!([])).is_ok());
        let e1 = json!({"code": "E1", "kind": "exclude", "text": "Kinder"});
        assert!(check(json!([e1, e1])).unwrap_err().contains("mehrfach"));
        assert!(check(json!([{"code": "E 1", "kind": "exclude", "text": "x"}])).unwrap_err().contains("Kürzel"));
        assert!(check(json!([{"code": "", "kind": "exclude", "text": "x"}])).unwrap_err().contains("Kürzel"));
        assert!(check(json!([{"code": "E1", "kind": "vielleicht", "text": "x"}]))
            .unwrap_err()
            .contains("unzulässigen"));
        assert!(check(json!([{"code": "E1", "kind": "exclude", "text": " "}])).unwrap_err().contains("ist leer"));
        assert!(check(json!("E1")).unwrap_err().contains("keine Liste"));
        // die alte Form ohne Liste gilt weiter
        assert!(validate("CriteriaVersionPublished", 1, None, &json!({"version": 1, "text": "frei"})).is_ok());
    }

    #[test]
    fn old_stages_get_the_rules_they_always_had() {
        let mut e: Event = serde_json::from_value(json!({
            "event_id": Uuid::new_v4(), "review_id": Uuid::new_v4(), "actor_id": Uuid::new_v4(), "stream": "main",
            "seq": 1, "type": "StageInstanceOpened", "schema_version": 1, "occurred_at": "", "payload": {},
            "stage_instance_id": Uuid::new_v4(), "prev_hash": null, "hash": "", "signature": "",
        }))
        .unwrap();
        e.payload = json!({"name": "Alt", "blind": true, "min_reviewers": 2});
        let current = upcast(&e);
        assert_eq!((current["decision_rule"].as_str(), current["round"].as_i64()), (Some("unanimous"), Some(1)));
        assert_eq!(current["conflict_rule"], "discussion");
        assert!(e.payload.get("decision_rule").is_none());
    }

    #[test]
    fn stage_rules_and_verification_are_checked() {
        let stage = Uuid::new_v4();
        let base = json!({"name": "TA", "blind": false, "min_reviewers": 1, "n_records": 3, "record_ids_sha256": "x"});
        let with = |extra: Value| {
            let mut p = base.clone();
            p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            validate("StageInstanceOpened", 2, Some(&stage), &p)
        };
        assert!(with(json!({})).is_ok());
        assert!(with(json!({"station": "title_abstract", "round": 2, "decision_rule": "liberal"})).is_ok());
        assert!(with(json!({"verify": {"scope": "sample", "percent": 20, "seed": 7}})).is_ok());
        assert!(with(json!({"verify": {"scope": "all"}})).is_ok());
        assert!(with(json!({"reason_required": true})).is_ok());
        assert!(with(json!({"reason_required": "ja"})).unwrap_err().contains("Wahrheitswert"));
        assert!(with(json!({"decision_rule": "mehrheit"})).unwrap_err().contains("unzulässigen Wert"));
        assert!(with(json!({"conflict_rule": "münze"})).unwrap_err().contains("unzulässigen Wert"));
        assert!(with(json!({"round": 0})).unwrap_err().contains("kleiner als 1"));
        assert!(with(json!({"verify": {"scope": "sample", "percent": 0, "seed": 7}})).unwrap_err().contains("Anteil"));
        assert!(with(json!({"verify": {"scope": "sample", "percent": 20}})).unwrap_err().contains("seed"));
    }

    #[test]
    fn ai_suggestions_are_checked() {
        let stage = Uuid::new_v4();
        let record = Uuid::new_v4().to_string();
        let received = |extra: Value| {
            let mut p = json!({"record_id": record, "model": "llama3", "prompt_sha256": "ab", "suggested": "exclude", "rationale": "Falsche Population."});
            p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            validate("AiSuggestionReceived", 1, Some(&stage), &p)
        };
        assert!(received(json!({})).is_ok());
        assert!(received(json!({"reason": "E1"})).is_ok());
        assert!(received(json!({"reason": null})).is_ok());
        assert!(received(json!({"suggested": "vielleicht"})).unwrap_err().contains("unzulässigen Wert"));
        assert!(received(json!({"model": " "})).unwrap_err().contains("leer"));
        assert!(received(json!({"rationale": "x".repeat(MAX_RATIONALE + 1)})).unwrap_err().contains("länger"));
        assert!(validate("AiSuggestionReceived", 1, None, &json!({})).is_err());

        let resolved = |outcome: &str| {
            let p = json!({"record_id": record, "suggestion": Uuid::new_v4().to_string(), "outcome": outcome});
            validate("AiSuggestionResolved", 1, Some(&stage), &p)
        };
        assert!(resolved("accepted").is_ok());
        assert!(resolved("declined").is_ok());
        assert!(resolved("ignoriert").unwrap_err().contains("unzulässigen Wert"));
        assert!(is_blindable("AiSuggestionReceived") && is_blindable("AiSuggestionResolved"));

        let extracted = |fields: Value| {
            let p = json!({"record_id": record, "model": "gpt", "prompt_sha256": "ab", "fulltext_sha256": "cd", "form_version": 1, "fields": fields});
            validate("AiExtractionReceived", 1, Some(&stage), &p)
        };
        assert!(extracted(json!({})).is_ok());
        assert!(extracted(json!({"design": {"value": "RCT", "quote": "randomised", "page": 2}, "n": {"value": 40}}))
            .is_ok());
        assert!(extracted(json!({"design": {"value": null}})).unwrap_err().contains("leer"));
        assert!(extracted(json!({"design": {"value": 1.5}})).is_err());
        assert!(extracted(json!({"Design": {"value": "RCT"}})).is_err());
        assert!(extracted(json!({"design": {"value": "RCT", "page": 0}})).is_err());
        assert!(extracted(json!({"design": {"value": "RCT", "quote": "x".repeat(MAX_EVIDENCE + 1)}})).is_err());
        assert!(extracted(json!(["design"])).is_err());
        let taken = |accepted: Value| {
            let p = json!({"record_id": record, "suggestion": Uuid::new_v4().to_string(), "accepted": accepted});
            validate("AiExtractionResolved", 1, Some(&stage), &p)
        };
        assert!(taken(json!([])).is_ok() && taken(json!(["design", "n"])).is_ok());
        assert!(taken(json!(["Design"])).is_err() && taken(json!("design")).is_err());
        assert!(is_blindable("AiExtractionReceived") && is_extraction("AiExtractionResolved"));
        assert_eq!(validate("AiPolicySet", 1, None, &json!({"allowed": false})), Ok(()));
        assert!(validate("AiPolicySet", 1, None, &json!({"allowed": "nein"})).is_err());
        assert!(!is_blindable("AiPolicySet"));
        let exported = json!({"records_sha256": "a", "heads_sha256": "b", "n_records": 0, "n_events": 3});
        assert_eq!(validate("ReproductionPackageExported", 1, None, &exported), Ok(()));
        assert!(
            validate("ReproductionPackageExported", 1, None, &json!({"records_sha256": "a", "n_records": 0})).is_err()
        );
        assert_eq!(validate("ReviewRenamed", 1, None, &json!({"title": "Neuer Titel"})), Ok(()));
        assert!(validate("ReviewRenamed", 1, None, &json!({"title": ""})).is_err());
    }

    #[test]
    fn highlights_are_checked() {
        let stage = Uuid::new_v4();
        let record = Uuid::new_v4().to_string();
        let added = |extra: Value| {
            let mut p = json!({"record_id": record, "highlight": Uuid::new_v4().to_string(), "sha256": "a".repeat(64), "page": 2,
                "rects": [[1000, 2000, 5000, 150], [1000, 2150, 3000, 150]], "text": "zwei Zeilen", "color": "yellow", "note": ""});
            p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            validate("FullTextHighlightAdded", 1, Some(&stage), &p)
        };
        assert_eq!(added(json!({})), Ok(()));
        assert_eq!(added(json!({"note": "Population passt", "color": "green"})), Ok(()));
        assert!(added(json!({"color": "black"})).unwrap_err().contains("unzulässigen Wert"));
        assert!(added(json!({"page": 0})).is_err());
        assert!(added(json!({"sha256": "abc"})).unwrap_err().contains("Prüfsumme"));
        assert!(added(json!({"text": "x".repeat(MAX_HIGHLIGHT_TEXT + 1)})).unwrap_err().contains("länger"));
        for rects in [
            json!([]),
            json!([[0, 0, 10]]),
            json!([[9000, 0, 2000, 100]]),
            json!([[0, 0, 0, 100]]),
            json!([[0.5, 0, 10, 10]]),
            json!("x"),
        ] {
            assert!(added(json!({"rects": rects})).unwrap_err().contains("Rechtecke"), "{rects}");
        }
        assert!(added(json!({"rects": vec![json!([0, 0, 10, 10]); MAX_HIGHLIGHT_RECTS + 1]})).is_err());
        let removed = json!({"record_id": record, "highlight": Uuid::new_v4().to_string()});
        assert_eq!(validate("FullTextHighlightRemoved", 1, Some(&stage), &removed), Ok(()));
        assert!(validate("FullTextHighlightRemoved", 1, Some(&stage), &json!({"record_id": record})).is_err());
        assert!(is_blindable("FullTextHighlightAdded") && is_blindable("FullTextHighlightRemoved"));
        assert!(is_highlight("FullTextHighlightAdded") && !is_highlight("FullTextStatusSet"));
    }

    #[test]
    fn stage_chain_events_are_bound_to_an_open_stage() {
        for s in CATALOG.iter().filter(|s| s.chain == Chain::Stage) {
            assert_eq!(s.stage, StageRule::Open, "{}", s.name);
            // Das KI-Screening außerhalb der App liest nur die Leitung ein; es ist verblindbar wie
            // jedes Ergebnis einer Stufe.
            let writer = if s.name == "AiScreeningRecorded" { Writer::Manage } else { Writer::Write };
            assert_eq!(s.writer, writer, "{}", s.name);
        }
        assert!(is_blindable("VoteCast"));
        assert_eq!(label("VoteCast"), "Stimme");
        assert_eq!(crate::i18n::with("en", || label("VoteCast")), "vote");
        for spec in &CATALOG {
            for language in &crate::i18n::LANGUAGES[1..] {
                let key = format!("Ereignis: {}", spec.label);
                assert!(crate::i18n::catalog(language.code).unwrap().contains_key(&key), "{}: {key}", language.code);
            }
        }
        assert!(!is_blindable("ConsensusRecorded"));
        assert!(!is_blindable("Erfunden"));
    }

    #[test]
    fn validate_checks_type_version_stage_and_payload() {
        let stage = Uuid::new_v4();
        let record = Uuid::new_v4().to_string();
        let good = json!({"record_id": record, "decision": "include", "reasons": ["E1"], "note": ""});
        assert!(validate("VoteCast", 1, Some(&stage), &good).is_ok());
        // zusätzliche Felder stören nicht
        assert!(
            validate("VoteCast", 1, Some(&stage), &json!({"record_id": record, "decision": "maybe", "x": 1})).is_ok()
        );

        let cases = [
            ("Erfunden", 1, Some(&stage), good.clone(), "Unbekannter Ereignistyp"),
            ("VoteCast", 2, Some(&stage), good.clone(), "neueren Version"),
            ("VoteCast", 0, Some(&stage), good.clone(), "Schema-Version"),
            ("VoteCast", 1, None, good.clone(), "braucht eine Stufe"),
            ("VoteCast", 1, Some(&stage), json!([]), "kein Objekt"),
            ("VoteCast", 1, Some(&stage), json!({"record_id": "r1", "decision": "include"}), "keine gültige ID"),
            ("VoteCast", 1, Some(&stage), json!({"record_id": record, "decision": "ja"}), "unzulässigen Wert"),
            ("VoteCast", 1, Some(&stage), json!({"record_id": record, "decision": "include", "reasons": [1]}), "Liste"),
            (
                "VoteCast",
                1,
                Some(&stage),
                json!({"record_id": record, "decision": "exclude", "primary_reason": ""}),
                "leer",
            ),
            ("ConsensusRecorded", 1, Some(&stage), json!({"record_id": record, "decision": "maybe"}), "unzulässigen"),
            ("MemberRoleSet", 1, None, json!({"actor_id": record, "role": "chef"}), "unzulässigen Wert"),
            ("StageInstanceOpened", 1, Some(&stage), json!({"name": " ", "blind": true}), "ist leer"),
            ("StageInstanceOpened", 3, Some(&stage), json!({}), "neueren Version"),
            ("GateOverridden", 1, None, json!({"station": "pilot", "round": 1, "reason": " "}), "ist leer"),
            ("GateEvaluated", 1, None, json!({"station": "pilot", "round": 1}), "braucht eine Stufe"),
            ("GateEvaluated", 1, Some(&stage), json!({"station": "pilot", "round": 1}), "nicht lesbar"),
            ("WorkflowVersionPublished", 1, None, json!({"version": 1, "template": {"key": "x"}}), "nicht lesbar"),
        ];
        for (event_type, version, stage, payload, expected) in cases {
            let err = validate(event_type, version, stage, &payload).unwrap_err();
            assert!(err.contains(expected), "{event_type}: {err}");
        }
    }

    #[test]
    fn bundle_and_source_type_payloads_are_checked() {
        let (study, a, b) = (Uuid::new_v4().to_string(), Uuid::new_v4().to_string(), Uuid::new_v4().to_string());
        let link = |records: Value, primary: Value| {
            let payload = json!({"study_id": study, "label": "Kohorte", "records": records, "primary": primary});
            validate("RecordsLinkedToStudy", 1, None, &payload)
        };
        assert_eq!(link(json!([a, b]), json!(a)), Ok(()));
        assert_eq!(link(json!([]), Value::Null), Ok(()), "eine leere Liste löst das Bündel auf");
        for (records, primary) in [
            (json!([a]), json!(a)),
            (json!([a, a]), json!(a)),
            (json!([a, b]), json!(study)),
            (json!([a, b]), Value::Null),
            (json!([]), json!(a)),
            (json!([a, "keine-id"]), json!(a)),
        ] {
            assert!(link(records.clone(), primary).is_err(), "{records}");
        }
        let many: Vec<String> = (0..=MAX_STUDY_RECORDS).map(|_| Uuid::new_v4().to_string()).collect();
        assert!(link(json!(many), json!(many[0])).is_err());

        let kind = |records: Value, source_type: &str| {
            validate("SourceTypeSet", 1, None, &json!({"records": records, "source_type": source_type}))
        };
        assert_eq!(kind(json!([a, b]), "review"), Ok(()));
        assert_eq!(kind(json!([a]), ""), Ok(()), "ein leerer Text nimmt die Quellenart zurück");
        assert!(kind(json!([]), "review").is_err());
        assert!(kind(json!([a]), &"x".repeat(MAX_LABEL + 1)).is_err());
        assert!(validate("SourceTypeSet", 1, None, &json!({"records": [a]})).is_err());
        // Registrierung des Protokolls: Datum und Register sind Pflicht, die Kennung darf leer sein.
        let protocol = json!({"registered_on": "2026-01-10", "registry": "OSF", "identifier": ""});
        assert_eq!(validate("ProtocolRegistered", 1, None, &protocol), Ok(()));
        for (key, bad) in [("registered_on", json!("10.01.2026")), ("registry", json!(" ")), ("identifier", json!(7))] {
            let mut changed = protocol.clone();
            changed[key] = bad;
            assert!(validate("ProtocolRegistered", 1, None, &changed).is_err(), "{key}");
        }
        // Vorbereitung der Registrierung: bekanntes Formular, je Feld ein Text; leer nimmt zurück.
        let draft =
            json!({"form": "osf_gsrrf", "answers": {"background": "Warum es das Review braucht", "funding": ""}});
        assert_eq!(validate("ProtocolDrafted", 1, None, &draft), Ok(()));
        for bad in [
            json!({"form": "prospero", "answers": {"background": "x"}}),
            json!({"form": "osf_gsrrf", "answers": {}}),
            json!({"form": "osf_gsrrf", "answers": {"background": 7}}),
            json!({"form": "osf_gsrrf", "answers": {"Mein Feld": "x"}}),
            json!({"form": "osf_gsrrf", "answers": {"background": "x".repeat(20_001)}}),
        ] {
            assert!(validate("ProtocolDrafted", 1, None, &bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn search_and_duplicate_payloads_are_checked() {
        let id = Uuid::new_v4().to_string();
        let search = json!({
            "search_id": id, "version": 1, "source": "MEDLINE", "platform": "Ovid", "origin": "database",
            "query": "headache AND adult", "searched_on": "2026-11-19", "limits": "", "hits": 120,
        });
        assert_eq!(validate("SearchVersionPublished", 1, None, &search), Ok(()));
        for (key, value) in [("searched_on", json!("19.11.2026")), ("origin", json!("web")), ("query", json!(" "))] {
            let mut bad = search.clone();
            bad[key] = value;
            assert!(validate("SearchVersionPublished", 1, None, &bad).is_err(), "{key}");
        }
        let review = json!({"search_id": id, "version": 1, "reviewed_on": "2026-11-20", "note": "PRESS, ohne Befund"});
        assert_eq!(validate("SearchPeerReviewed", 1, None, &review), Ok(()));

        let (a, b) = (Uuid::new_v4().to_string(), Uuid::new_v4().to_string());
        let pairs = |pair: Value| json!({"pairs": [pair]});
        let ok = [
            json!({"a": a, "b": b, "decision": "duplicate", "keep": a}),
            json!({"a": a, "b": b, "decision": "distinct"}),
        ];
        for pair in ok {
            assert_eq!(validate("DuplicatesResolved", 1, None, &pairs(pair)), Ok(()));
        }
        let bad = [
            json!({"a": a, "b": a, "decision": "distinct"}),
            json!({"a": a, "b": b, "decision": "duplicate"}),
            json!({"a": a, "b": b, "decision": "duplicate", "keep": Uuid::new_v4().to_string()}),
            json!({"a": a, "b": b, "decision": "distinct", "keep": a}),
        ];
        for pair in bad {
            assert!(validate("DuplicatesResolved", 1, None, &pairs(pair)).is_err());
        }
        assert!(validate("DuplicatesResolved", 1, None, &json!({"pairs": []})).is_err());

        let entry = Uuid::new_v4().to_string();
        let external =
            |tool: &str, removed: Value| json!({"entry": entry, "tool": tool, "removed": removed, "note": ""});
        for ok in [external("Zotero", json!(212)), external("Zotero", json!(0))] {
            assert_eq!(validate("ExternalDuplicatesRecorded", 1, None, &ok), Ok(()));
        }
        let bad = [
            external("", json!(3)),
            external("Zotero", json!(-1)),
            external("Zotero", json!("3")),
            external("Zotero", json!(MAX_EXTERNAL_DUPLICATES + 1)),
            json!({"entry": "x", "tool": "Zotero", "removed": 3, "note": ""}),
            json!({"entry": entry, "tool": "Zotero", "removed": 3}),
        ];
        for payload in bad {
            assert!(validate("ExternalDuplicatesRecorded", 1, None, &payload).is_err(), "{payload}");
        }
    }

    #[test]
    fn timestamp_payloads_are_checked() {
        let head = json!([Uuid::nil().to_string(), "main", 3, "a".repeat(64)]);
        let heads = crate::timestamp::heads_of(&json!({"heads": [head]})).unwrap();
        let ok = json!({"anchor": Uuid::new_v4().to_string(), "tsa": "tsa.example", "time": "2026-12-01T10:00:00Z", "heads": [head],
            "heads_sha256": crate::timestamp::heads_sha256(&heads).unwrap(), "n_events": 3, "token": "MIIB"});
        assert_eq!(validate("LogStateTimestamped", 1, None, &ok), Ok(()));
        for (key, value) in [
            ("time", json!("01.12.2026")),
            ("tsa", json!("")),
            ("token", json!("")),
            ("n_events", json!(0)),
            ("heads_sha256", json!("b".repeat(64))),
            ("heads", json!([])),
            ("heads", json!([head, head])),
            ("heads", json!([[Uuid::nil().to_string(), "main", 0, "a".repeat(64)]])),
            ("heads", json!([[Uuid::nil().to_string(), "main", 3, "kurz"]])),
        ] {
            let mut bad = ok.clone();
            bad[key] = value.clone();
            assert!(validate("LogStateTimestamped", 1, None, &bad).is_err(), "{key}: {value}");
        }
    }

    #[test]
    fn retraction_payloads_are_checked() {
        let id = Uuid::new_v4().to_string();
        let notice = json!({"record_id": id, "doi": "10.1/a", "notice_doi": "10.1/b", "type": "retraction", "label": "Retraction", "source": "retraction-watch", "date": "2025-03-04"});
        let check = |notices: Value| json!({"check": id, "source": "crossref", "scope": "included", "records": [id], "batches": [], "n_checked": 1, "n_without_doi": 0, "n_unknown": 0, "notices": notices});
        assert_eq!(validate("RetractionCheckRecorded", 1, None, &check(json!([notice]))), Ok(()));
        assert_eq!(validate("RetractionCheckRecorded", 1, None, &check(json!([]))), Ok(()));
        for (key, value) in [
            ("type", json!("Retraction")),
            ("date", json!("gestern")),
            ("notice_doi", json!("")),
            ("record_id", json!("x")),
        ] {
            let mut bad = notice.clone();
            bad[key] = value;
            assert!(validate("RetractionCheckRecorded", 1, None, &check(json!([bad]))).is_err(), "{key}");
        }
        for (key, value) in
            [("scope", json!("some")), ("source", json!("pubmed")), ("records", json!(["x"])), ("n_checked", json!(-1))]
        {
            let mut bad = check(json!([]));
            bad[key] = value;
            assert!(validate("RetractionCheckRecorded", 1, None, &bad).is_err(), "{key}");
        }
        let decided = json!({"record_id": id, "notice_doi": "10.1/b", "decision": "kept", "note": "Grund"});
        assert_eq!(validate("RetractionReviewed", 1, None, &decided), Ok(()));
        for (key, value) in [("decision", json!("weg")), ("note", json!(" ")), ("notice_doi", json!(""))] {
            let mut bad = decided.clone();
            bad[key] = value;
            assert!(validate("RetractionReviewed", 1, None, &bad).is_err(), "{key}");
        }
    }

    #[test]
    fn fulltext_and_zotero_payloads_are_checked() {
        let id = Uuid::new_v4().to_string();
        let sum = "a".repeat(64);
        let ok = |t: &str, p: Value| validate(t, 1, None, &p);
        let folder = json!({"record_id": id, "status": "retrieved", "origin": "folder", "path": "a/b.pdf", "sha256": sum, "size": 10});
        assert_eq!(ok("FullTextStatusSet", folder.clone()), Ok(()));
        for path in ["/etc/passwd", "../b.pdf", "a//b.pdf", "a/../b.pdf", ""] {
            let mut bad = folder.clone();
            bad["path"] = json!(path);
            assert!(ok("FullTextStatusSet", bad).is_err(), "{path}");
        }
        let library = json!({"record_id": id, "status": "retrieved", "origin": "library", "tool": "endnote", "path": "PDF/12/a.pdf", "sha256": sum, "size": 10});
        assert_eq!(ok("FullTextStatusSet", library.clone()), Ok(()));
        for (key, value) in [("path", "/Users/a/x.pdf"), ("path", "../x.pdf"), ("tool", "export"), ("tool", "")] {
            let mut bad = library.clone();
            bad[key] = json!(value);
            assert!(ok("FullTextStatusSet", bad).is_err(), "{key} {value}");
        }
        assert_eq!(ok("LibraryLinked", json!({"tool": "citavi", "name": "Review.ctv6"})), Ok(()));
        for bad in [
            json!({"tool": "mendeley", "name": "x"}),
            json!({"tool": "endnote", "name": ""}),
            json!({"tool": "endnote", "name": "/Users/a/Review.enl"}),
        ] {
            assert!(ok("LibraryLinked", bad).is_err());
        }
        let mut bad = folder.clone();
        bad["sha256"] = json!("abc");
        assert!(ok("FullTextStatusSet", bad).unwrap_err().contains("Prüfsumme"));
        let zotero = json!({"record_id": id, "status": "retrieved", "origin": "zotero", "zotero_key": "ABCD2345", "sha256": sum, "size": 1});
        assert_eq!(ok("FullTextStatusSet", zotero.clone()), Ok(()));
        let mut bad = zotero.clone();
        bad["zotero_key"] = json!("abc");
        assert!(ok("FullTextStatusSet", bad).is_err());
        assert_eq!(
            ok("FullTextStatusSet", json!({"record_id": id, "status": "unavailable", "reason": "Fernleihe erfolglos"})),
            Ok(())
        );
        assert!(ok("FullTextStatusSet", json!({"record_id": id, "status": "unavailable", "reason": " "})).is_err());
        assert_eq!(ok("FullTextStatusSet", json!({"record_id": id, "status": "open"})), Ok(()));
        assert!(ok("FullTextStatusSet", json!({"record_id": id, "status": "lost"})).is_err());

        let link = json!({"library_type": "group", "library_id": 12, "collection_key": "ABCD2345", "name": "Team"});
        assert_eq!(ok("ZoteroLibraryLinked", link), Ok(()));
        assert!(ok("ZoteroLibraryLinked", json!({"library_type": "web", "library_id": 0, "name": "x"})).is_err());
        assert_eq!(
            ok(
                "ZoteroItemMapped",
                json!({"items": [{"record_id": id, "item_key": "ABCD2345"}, {"record_id": id, "item_key": null}]})
            ),
            Ok(())
        );
        assert!(ok("ZoteroItemMapped", json!({"items": []})).is_err());
        assert!(ok("ZoteroItemMapped", json!({"items": [{"record_id": id, "item_key": "kurz"}]})).is_err());
    }

    #[test]
    fn imports_name_origin_and_search_together() {
        let base = json!({"batch_id": Uuid::new_v4().to_string(), "records_sha256": "x", "n_records": 3});
        assert_eq!(validate("RecordsImported", 1, None, &base), Ok(()));
        let mut with = base.clone();
        with["origin"] = json!("register");
        with["search_id"] = json!(Uuid::new_v4().to_string());
        assert!(validate("RecordsImported", 2, None, &with).unwrap_err().contains("gehören zusammen"));
        with["search_version"] = json!(1);
        assert_eq!(validate("RecordsImported", 2, None, &with), Ok(()));
        with["origin"] = json!("web");
        assert!(validate("RecordsImported", 2, None, &with).is_err());
    }
}
