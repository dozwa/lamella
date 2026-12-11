//! Protokoll, Abweichungen und Checkliste.
//!
//! `ProtocolRegistered` hält fest, wann und wo das Protokoll registriert wurde. Die Liste der
//! Abweichungen ist eine Projektion: alles, was danach als neue Version veröffentlicht wurde
//! (Kriterien, Suchen, Ablauf), dazu unabhängig von der Registrierung jede Formularänderung nach der
//! Bestätigung und jedes übersteuerte Gate. Die Checkliste zeigt je Punkt, ob das Review das Material
//! dafür schon hergibt; gespeichert wird davon nichts.

use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use uuid::Uuid;

use crate::catalog;
use crate::error::{invalid, Result};
use crate::event::Event;
use crate::i18n;
use crate::projection::order_key;
use crate::service::{require, Review, MANAGE_ROLES};
use crate::tr;
use crate::workflow::Workflow;

/// Ereignisse, aus denen Registrierung und Abweichungen entstehen.
pub const PROTOCOL_TYPES: [&str; 7] = [
    "ProtocolRegistered",
    "CriteriaVersionPublished",
    "SearchVersionPublished",
    "FormVersionPublished",
    "FormConfirmed",
    "WorkflowVersionPublished",
    "GateOverridden",
];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Registration {
    /// Tag der Registrierung als JJJJ-MM-TT.
    pub registered_on: String,
    /// Register oder Ort, z. B. OSF.
    pub registry: String,
    /// Kennung oder Adresse; darf leer sein.
    pub identifier: String,
    pub note: String,
    /// Zeitpunkt des ersten Eintrags; ab hier zählen neue Versionen als Abweichung.
    pub recorded_at: String,
    /// Die Angaben wurden später berichtigt. Der Zeitpunkt bleibt der des ersten Eintrags.
    pub corrected: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Deviation {
    /// `criteria`, `search`, `form`, `workflow` oder `gate`.
    pub kind: &'static str,
    pub at: String,
    pub title: String,
    /// Begründung aus dem Ereignis.
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Protocol {
    pub registration: Option<Registration>,
    pub deviations: Vec<Deviation>,
}

impl Protocol {
    /// Baut Registrierung und Abweichungen aus den Ereignissen in [`PROTOCOL_TYPES`].
    pub fn build(events: &[Event], workflow: &Workflow) -> Protocol {
        let mut sorted: Vec<&Event> = events.iter().collect();
        sorted.sort_by(|a, b| order_key(a).cmp(&order_key(b)));
        let text = |e: &Event, key: &str| e.payload_str(key).unwrap_or_default().trim().to_string();
        let version = |e: &Event| e.payload.get("version").and_then(Value::as_i64).unwrap_or(0);
        let mut out = Protocol::default();
        let mut confirmed: BTreeSet<String> = BTreeSet::new();
        for e in sorted {
            let registered = out.registration.is_some();
            let (kind, title, note) = match e.event_type.as_str() {
                "ProtocolRegistered" => {
                    let first = out.registration.take();
                    out.registration = Some(Registration {
                        registered_on: text(e, "registered_on"),
                        registry: text(e, "registry"),
                        identifier: text(e, "identifier"),
                        note: text(e, "note"),
                        recorded_at: first.as_ref().map_or(e.occurred_at.clone(), |f| f.recorded_at.clone()),
                        corrected: first.is_some(),
                    });
                    continue;
                }
                "FormConfirmed" => {
                    confirmed.insert(text(e, "form_id"));
                    continue;
                }
                "CriteriaVersionPublished" if registered && version(e) > 1 => {
                    ("criteria", tr!("Kriterien geändert (Version {})", version(e)), text(e, "change_note"))
                }
                "SearchVersionPublished" if registered && version(e) > 1 => (
                    "search",
                    tr!("Suche in {} geändert oder wiederholt (Version {})", text(e, "source"), version(e)),
                    text(e, "change_note"),
                ),
                "WorkflowVersionPublished" if registered && version(e) > 1 => {
                    ("workflow", tr!("Ablauf geändert (Version {})", version(e)), text(e, "change_note"))
                }
                "FormVersionPublished" if confirmed.contains(&text(e, "form_id")) => (
                    "form",
                    tr!("Formular „{}“ nach der Bestätigung geändert (Version {})", text(e, "name"), version(e)),
                    text(e, "change_note"),
                ),
                "GateOverridden" => {
                    let key = text(e, "station");
                    let label = workflow.template.station(&key).map_or(key.clone(), |s| i18n::text(&s.label));
                    ("gate", tr!("„{}“ ohne erfülltes Gate freigegeben", label), text(e, "reason"))
                }
                _ => continue,
            };
            out.deviations.push(Deviation { kind, at: e.occurred_at.clone(), title, note });
        }
        out
    }
}

// ---------------------------------------------------------------- Checkliste

/// Was das Review für die Checkliste schon hergibt. Der Bericht füllt das aus dem Log.
#[derive(Clone, Debug, Default)]
pub struct Evidence {
    pub registered: bool,
    pub criteria_version: i64,
    pub n_searches: i64,
    pub selection_started: bool,
    pub has_levels: bool,
    pub form_published: bool,
    pub charting_started: bool,
    /// Ein Feld des Formulars nennt, wie es ausgewertet wird.
    pub analysis_planned: bool,
    pub n_charted: i64,
    /// Eingeschlossene Quellen; `n_charted` darunter heißt: erst ein Teil ist extrahiert.
    pub n_sources: i64,
    pub has_choice_fields: bool,
    /// Eine Bewertungsstation hat eine Stufe; Urteile abgeglichen.
    pub appraisal_started: bool,
    pub n_appraised: i64,
    /// Abgeglichene Bewertungen, deren Gesamturteil zum Ausschluss rät; die Quellen bleiben eingeschlossen.
    pub n_advised_exclusions: i64,
    /// Limitationen und Abweichungen im Methodentext.
    pub n_limitations: i64,
    /// Ein Formular nennt je Review seine Primärstudien (Umbrella Review).
    pub overlap_planned: bool,
    /// Die Überschneidung ist bestimmt: mindestens zwei abgeglichene Reviews.
    pub overlap_ready: bool,
    /// Abgeglichene Befunde mit Belegzitat (qualitative Evidenzsynthese).
    pub n_findings: i64,
}

/// Stand eines Punkts, dessen Material aus der Extraktion kommt: liegt erst vor, wenn alle eingeschlossenen
/// Quellen extrahiert und abgeglichen sind, sonst fehlt noch der Rest.
fn charted(have: &Evidence, sources: &str, found: String, missing: String) -> (&'static str, String) {
    match have.n_charted {
        0 => ("open", missing),
        n if n < have.n_sources => {
            ("open", tr!("Erst {} von {} {} sind extrahiert und abgeglichen. {}", n, have.n_sources, sources, found))
        }
        _ => ("ready", found),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ChecklistItem {
    pub number: i64,
    pub section: String,
    pub topic: String,
    /// `ready` (Material liegt vor), `open` (das Review kann es liefern, es fehlt aber noch),
    /// `manual` (schreibt das Team selbst) oder `optional`.
    pub status: &'static str,
    /// Wo das Material steht oder was noch zu tun ist.
    pub material: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Checklist {
    pub name: String,
    pub items: Vec<ChecklistItem>,
}

/// Name der Checkliste, die diese App-Version kennt.
pub const PRISMA_SCR: &str = "PRISMA-ScR";

/// Punkte der PRISMA-ScR in eigenen Worten: Nummer, Abschnitt, Thema. Abschnitt und Thema werden bei
/// der Ausgabe übersetzt; die Übersetzungen stehen im Katalog.
const PRISMA_SCR_ITEMS: [(i64, &str, &str); 22] = [
    (1, "Titel", "Bericht als Scoping Review kennzeichnen"),
    (2, "Zusammenfassung", "Strukturierte Zusammenfassung"),
    (3, "Einleitung", "Begründung des Reviews"),
    (4, "Einleitung", "Ziele und Fragestellung"),
    (5, "Methoden", "Protokoll und Registrierung"),
    (6, "Methoden", "Einschlusskriterien"),
    (7, "Methoden", "Informationsquellen mit Tag der letzten Suche"),
    (8, "Methoden", "Vollständige Suchstrategie mindestens einer Quelle"),
    (9, "Methoden", "Auswahl der Quellen"),
    (10, "Methoden", "Ablauf des Chartings"),
    (11, "Methoden", "Erhobene Angaben"),
    (12, "Methoden", "Kritische Bewertung der Quellen, falls gemacht"),
    (13, "Methoden", "Vorgehen bei der Zusammenfassung der Ergebnisse"),
    (14, "Ergebnisse", "Auswahl der Quellen mit Zahlen und Flussdiagramm"),
    (15, "Ergebnisse", "Merkmale der Quellen"),
    (16, "Ergebnisse", "Kritische Bewertung innerhalb der Quellen, falls gemacht"),
    (17, "Ergebnisse", "Ergebnisse je Quelle"),
    (18, "Ergebnisse", "Zusammenfassung der Ergebnisse"),
    (19, "Diskussion", "Zusammenfassung der Evidenz"),
    (20, "Diskussion", "Limitationen"),
    (21, "Diskussion", "Schlussfolgerungen"),
    (22, "Finanzierung", "Finanzierung des Reviews und der Quellen"),
];

pub const PRISMA_2020: &str = "PRISMA 2020";

/// Punkte der PRISMA 2020 in eigenen Worten (Page et al. 2021, BMJ 372:n71), Unterpunkte im Thema
/// zusammengefasst. Abschnitt und Thema werden bei der Ausgabe übersetzt.
const PRISMA_2020_ITEMS: [(i64, &str, &str); 27] = [
    (1, "Titel", "Bericht als systematischen Review kennzeichnen"),
    (2, "Zusammenfassung", "Zusammenfassung nach der Liste für Abstracts"),
    (3, "Einleitung", "Begründung des Reviews"),
    (4, "Einleitung", "Ziele und Fragestellung"),
    (5, "Methoden", "Einschlusskriterien und Gruppierung für die Synthese"),
    (6, "Methoden", "Informationsquellen mit Tag der letzten Suche"),
    (7, "Methoden", "Vollständige Suchstrategien"),
    (8, "Methoden", "Auswahl der Studien"),
    (9, "Methoden", "Ablauf der Datenextraktion"),
    (10, "Methoden", "Erhobene Endpunkte und weitere Angaben"),
    (11, "Methoden", "Bewertung des Verzerrungsrisikos"),
    (12, "Methoden", "Effektmaße"),
    (13, "Methoden", "Methoden der Synthese"),
    (14, "Methoden", "Bewertung von Berichtsverzerrungen"),
    (15, "Methoden", "Bewertung des Vertrauens in die Evidenz"),
    (16, "Ergebnisse", "Auswahl der Studien mit Zahlen und Flussdiagramm"),
    (17, "Ergebnisse", "Merkmale der Studien"),
    (18, "Ergebnisse", "Verzerrungsrisiko in den Studien"),
    (19, "Ergebnisse", "Ergebnisse der einzelnen Studien"),
    (20, "Ergebnisse", "Ergebnisse der Synthesen"),
    (21, "Ergebnisse", "Berichtsverzerrungen"),
    (22, "Ergebnisse", "Vertrauen in die Evidenz"),
    (23, "Diskussion", "Diskussion mit Limitationen der Evidenz und des Vorgehens"),
    (24, "Weitere Angaben", "Registrierung und Protokoll"),
    (25, "Weitere Angaben", "Finanzierung und Unterstützung"),
    (26, "Weitere Angaben", "Interessenkonflikte"),
    (27, "Weitere Angaben", "Verfügbarkeit von Daten, Code und Material"),
];

pub const PRIOR: &str = "PRIOR";

/// Punkte von PRIOR, der Berichtsleitlinie für Übersichten von Reviews, in eigenen Worten (Gates et al.
/// 2022, BMJ 378:e070849), Unterpunkte im Thema zusammengefasst.
const PRIOR_ITEMS: [(i64, &str, &str); 27] = [
    (1, "Titel", "Bericht als Übersicht von Reviews kennzeichnen"),
    (2, "Zusammenfassung", "Strukturierte Zusammenfassung"),
    (3, "Einleitung", "Begründung vor dem Stand des Wissens"),
    (4, "Einleitung", "Ziele und Fragestellung"),
    (5, "Methoden", "Einschlusskriterien und verwendete Definition eines systematischen Reviews"),
    (6, "Methoden", "Informationsquellen mit Tag der letzten Suche"),
    (7, "Methoden", "Vollständige Suchstrategien"),
    (8, "Methoden", "Auswahl der Reviews und Umgang mit sich überschneidenden Fragestellungen"),
    (9, "Methoden", "Datenerhebung, Überschneidung der Primärstudien und abweichende Angaben"),
    (10, "Methoden", "Erhobene Endpunkte und weitere Angaben"),
    (11, "Methoden", "Bewertung der Reviews und ihrer Primärstudien"),
    (12, "Methoden", "Methoden der Synthese"),
    (13, "Methoden", "Verzerrung durch fehlende Ergebnisse"),
    (14, "Methoden", "Bewertung des Vertrauens in die Evidenz"),
    (15, "Ergebnisse", "Auswahl mit Zahlen, Flussdiagramm und knapp ausgeschlossenen Reviews"),
    (16, "Ergebnisse", "Merkmale der Reviews"),
    (17, "Ergebnisse", "Ausmaß der Überschneidung der Primärstudien"),
    (18, "Ergebnisse", "Verzerrungsrisiko der Reviews und ihrer Primärstudien"),
    (19, "Ergebnisse", "Zusammenfassung der Evidenz je Endpunkt"),
    (20, "Ergebnisse", "Verzerrung durch fehlende Ergebnisse"),
    (21, "Ergebnisse", "Vertrauen in die Evidenz"),
    (22, "Diskussion", "Diskussion mit Abweichungen, Limitationen und Folgerungen"),
    (23, "Weitere Angaben", "Registrierung, Protokoll und Änderungen"),
    (24, "Weitere Angaben", "Finanzierung und Unterstützung"),
    (25, "Weitere Angaben", "Interessenkonflikte"),
    (26, "Weitere Angaben", "Kontakt und Beiträge der Autorinnen und Autoren"),
    (27, "Weitere Angaben", "Verfügbarkeit von Daten, Formularen und Code"),
];

pub const ENTREQ: &str = "ENTREQ";

/// Punkte von ENTREQ, der Berichtsleitlinie für Synthesen qualitativer Forschung, in eigenen Worten (Tong
/// et al. 2012, BMC Med Res Methodol 12:181).
const ENTREQ_ITEMS: [(i64, &str, &str); 21] = [
    (1, "Einleitung", "Ziel und Fragestellung"),
    (2, "Methoden und Methodologie", "Methode der Synthese mit Begründung"),
    (3, "Methoden und Methodologie", "Vorgehen bei der Suche, vorab geplant oder schrittweise"),
    (4, "Methoden und Methodologie", "Ein- und Ausschlusskriterien"),
    (5, "Suche und Auswahl", "Informationsquellen mit Tag der Suche"),
    (6, "Suche und Auswahl", "Suchstrategie mit Begriffen und Grenzen"),
    (7, "Suche und Auswahl", "Vorgehen bei der Auswahl und Zahl der Personen"),
    (8, "Suche und Auswahl", "Merkmale der eingeschlossenen Studien"),
    (9, "Suche und Auswahl", "Ergebnis der Auswahl mit Zahlen und Gründen"),
    (10, "Bewertung", "Begründung der Bewertung"),
    (11, "Bewertung", "Verwendetes Instrument"),
    (12, "Bewertung", "Ablauf der Bewertung"),
    (13, "Bewertung", "Ergebnis der Bewertung und Folgen für den Einschluss"),
    (14, "Synthese", "Welche Teile der Studien extrahiert wurden und wie"),
    (15, "Synthese", "Verwendete Software"),
    (16, "Synthese", "Zahl der Personen bei Kodierung und Analyse"),
    (17, "Synthese", "Vorgehen bei der Kodierung"),
    (18, "Synthese", "Vergleich innerhalb und zwischen den Studien"),
    (19, "Synthese", "Ableitung der Themen, induktiv oder deduktiv"),
    (20, "Synthese", "Zitate aus den Studien als Belege"),
    (21, "Synthese", "Ergebnis der Synthese über die einzelnen Studien hinaus"),
];

/// Checkliste mit Stand je Punkt. `None`, wenn die Vorlage keine Checkliste nennt, die die App kennt.
pub fn checklist(workflow: &Workflow, have: &Evidence) -> Option<Checklist> {
    let name = workflow.template.report.get("checklist").and_then(Value::as_str)?;
    if name == PRISMA_2020 {
        return Some(prisma_2020(workflow, have));
    }
    if name == PRIOR {
        return Some(prior(workflow, have));
    }
    if name == ENTREQ {
        return Some(entreq(workflow, have));
    }
    if name != PRISMA_SCR {
        return None;
    }
    let extraction = i18n::text(workflow.template.term("extraction"));
    let sources = i18n::text(workflow.template.term("sources"));
    let state = |ready: bool, found: String, missing: String| match ready {
        true => ("ready", found),
        false => ("open", missing),
    };
    let own = |hint: String| ("manual", hint);
    let items = PRISMA_SCR_ITEMS
        .iter()
        .map(|(number, section, topic)| {
            let (status, material) = match number {
                4 => own(tr!("Schreibt ihr selbst. Die Elemente der Fragestellung stehen in den Kriterien.")),
                5 => state(
                    have.registered,
                    tr!("Registrierung und Abweichungen stehen im Bericht unter „Protokoll“."),
                    tr!("Registrierung im Bericht unter „Protokoll“ eintragen. Gibt es kein Protokoll, gehört das in den Text."),
                ),
                6 => state(
                    have.criteria_version > 0,
                    tr!("Reiter „Kriterien“, Version {}.", have.criteria_version),
                    tr!("Kriterien veröffentlichen."),
                ),
                7 => state(
                    have.n_searches > 0,
                    tr!("Suchanhang: Quellen und Tag der Suche."),
                    tr!("Suchen im Reiter „Suche“ festhalten."),
                ),
                8 => state(
                    have.n_searches > 0,
                    tr!("Suchanhang: Suchstring, Grenzen und Treffer je Quelle."),
                    tr!("Suchen im Reiter „Suche“ festhalten."),
                ),
                9 => state(
                    have.selection_started,
                    tr!("Methodentext, Abschnitte zur Auswahl."),
                    tr!("Entsteht mit der ersten Stufe der Auswahl."),
                ),
                10 => state(
                    have.charting_started,
                    tr!("Methodentext, Abschnitt „{}“.", extraction),
                    tr!("Entsteht mit der ersten Stufe im {}.", extraction),
                ),
                11 => state(
                    have.form_published,
                    tr!("Die Felder des Formulars stehen im Methodentext."),
                    tr!("Formular veröffentlichen."),
                ),
                12 if have.appraisal_started => {
                    ("ready", tr!("Instrumente und Vorgehen der Bewertung stehen im Methodentext."))
                }
                16 if have.n_appraised > 0 => {
                    ("ready", tr!("Die Urteile je Quelle und Domäne stehen in bewertung.csv und in der Ampel."))
                }
                16 if have.appraisal_started => (
                    "open",
                    tr!("Entsteht, sobald Urteile abgeglichen sind."),
                ),
                12 | 16 => (
                    "optional",
                    tr!("In dieser Vorlage nicht vorgesehen. Wer bewertet, beschreibt Vorgehen und Ergebnis im Text."),
                ),
                13 if have.analysis_planned => {
                    ("ready", tr!("Die Auswertung je Feld steht im Formular und im Methodentext."))
                }
                13 => own(tr!(
                    "Schreibt ihr selbst. Im Formular lässt sich je Feld festhalten, wie es ausgewertet wird."
                )),
                14 => state(
                    have.has_levels,
                    tr!("Flussdiagramm und ausgeschlossene Volltexte mit Grund."),
                    tr!("Entsteht mit der ersten Stufe der Auswahl."),
                ),
                15 | 17 => charted(
                    have,
                    &sources,
                    tr!("Tabelle der eingeschlossenen {}.", sources),
                    tr!("Entsteht, sobald {} extrahiert und abgeglichen sind.", sources),
                ),
                18 if have.has_choice_fields && have.n_charted > 0 => charted(
                    have,
                    &sources,
                    tr!("Häufigkeiten je Auswahlfeld stehen in der Formular-Stufe. Den Text schreibt ihr selbst."),
                    String::new(),
                ),
                20 if have.n_limitations > 0 => (
                    "ready",
                    tr!("Methodentext, Abschnitt „Abweichungen und Limitationen“. Das betrifft das Vorgehen; die Grenzen der Evidenz schreibt ihr selbst."),
                ),
                _ => own(tr!("Schreibt ihr selbst.")),
            };
            ChecklistItem { number: *number, section: i18n::text(section), topic: i18n::text(topic), status, material }
        })
        .collect();
    Some(Checklist { name: name.to_string(), items })
}

/// Stand der PRISMA 2020: was das Review belegt, was offen ist und was das Team schreibt. Eine
/// Meta-Analyse rechnet die App nicht; Synthese und Vertrauen in die Evidenz bleiben beim Team.
fn prisma_2020(workflow: &Workflow, have: &Evidence) -> Checklist {
    let extraction = i18n::text(workflow.template.term("extraction"));
    let sources = i18n::text(workflow.template.term("sources"));
    let state = |ready: bool, found: String, missing: String| match ready {
        true => ("ready", found),
        false => ("open", missing),
    };
    let own = |hint: String| ("manual", hint);
    let synthesis = || own(tr!("Schreibt ihr selbst. Eine Meta-Analyse rechnet die App nicht."));
    let items = PRISMA_2020_ITEMS
        .iter()
        .map(|(number, section, topic)| {
            let (status, material) = match number {
                4 => own(tr!("Schreibt ihr selbst. Die Elemente der Fragestellung stehen in den Kriterien.")),
                5 => state(
                    have.criteria_version > 0,
                    tr!("Reiter „Kriterien“, Version {}. Die Gruppierung für die Synthese schreibt ihr selbst.", have.criteria_version),
                    tr!("Kriterien veröffentlichen."),
                ),
                6 => state(
                    have.n_searches > 0,
                    tr!("Suchanhang: Quellen und Tag der Suche."),
                    tr!("Suchen im Reiter „Suche“ festhalten."),
                ),
                7 => state(
                    have.n_searches > 0,
                    tr!("Suchanhang: Suchstring, Grenzen und Treffer je Quelle."),
                    tr!("Suchen im Reiter „Suche“ festhalten."),
                ),
                8 => state(
                    have.selection_started,
                    tr!("Methodentext, Abschnitte zur Auswahl."),
                    tr!("Entsteht mit der ersten Stufe der Auswahl."),
                ),
                9 => state(
                    have.charting_started,
                    tr!("Methodentext, Abschnitt „{}“.", extraction),
                    tr!("Entsteht mit der ersten Stufe im {}.", extraction),
                ),
                10 => state(
                    have.form_published,
                    tr!("Die Felder des Formulars stehen im Methodentext."),
                    tr!("Formular veröffentlichen."),
                ),
                11 => state(
                    have.appraisal_started,
                    tr!("Instrumente und Vorgehen der Bewertung stehen im Methodentext."),
                    tr!("Entsteht mit der ersten Runde der Bewertung."),
                ),
                16 => state(
                    have.has_levels,
                    tr!("Flussdiagramm nach PRISMA 2020 und ausgeschlossene Volltexte mit Grund."),
                    tr!("Entsteht mit der ersten Stufe der Auswahl."),
                ),
                17 | 19 => charted(
                    have,
                    &sources,
                    tr!("Tabelle der eingeschlossenen {}; Einträge wiederholbarer Abschnitte in tabelle-gruppen.csv.", sources),
                    tr!("Entsteht, sobald {} extrahiert und abgeglichen sind.", sources),
                ),
                18 => state(
                    have.n_appraised > 0,
                    tr!("Die Urteile je Quelle und Domäne stehen in bewertung.csv und in der Ampel."),
                    tr!("Entsteht, sobald Urteile abgeglichen sind."),
                ),
                12 | 13 | 14 | 15 | 20 | 21 | 22 => synthesis(),
                23 if have.n_limitations > 0 => (
                    "ready",
                    tr!("Methodentext, Abschnitt „Abweichungen und Limitationen“. Das betrifft das Vorgehen; die Grenzen der Evidenz schreibt ihr selbst."),
                ),
                24 => state(
                    have.registered,
                    tr!("Registrierung und Abweichungen stehen im Bericht unter „Protokoll“."),
                    tr!("Registrierung im Bericht unter „Protokoll“ eintragen. Gibt es kein Protokoll, gehört das in den Text."),
                ),
                27 => own(tr!("Schreibt ihr selbst. Das Reproduktionspaket des Berichts lässt sich in einem Repositorium veröffentlichen.")),
                _ => own(tr!("Schreibt ihr selbst.")),
            };
            ChecklistItem { number: *number, section: i18n::text(section), topic: i18n::text(topic), status, material }
        })
        .collect();
    Checklist { name: PRISMA_2020.to_string(), items }
}

/// Stand von PRIOR. Synthese, Verzerrung durch fehlende Ergebnisse und Vertrauen in die Evidenz bleiben
/// beim Team; die Überschneidung der Primärstudien rechnet die App.
fn prior(workflow: &Workflow, have: &Evidence) -> Checklist {
    let extraction = i18n::text(workflow.template.term("extraction"));
    let sources = i18n::text(workflow.template.term("sources"));
    let state = |ready: bool, found: String, missing: String| match ready {
        true => ("ready", found),
        false => ("open", missing),
    };
    let own = |hint: String| ("manual", hint);
    let items = PRIOR_ITEMS
        .iter()
        .map(|(number, section, topic)| {
            let (status, material) = match number {
                4 => own(tr!("Schreibt ihr selbst. Die Elemente der Fragestellung stehen in den Kriterien.")),
                5 => state(
                    have.criteria_version > 0,
                    tr!("Reiter „Kriterien“, Version {}. Wie ihr einen systematischen Review abgrenzt, schreibt ihr selbst.", have.criteria_version),
                    tr!("Kriterien veröffentlichen."),
                ),
                6 => state(
                    have.n_searches > 0,
                    tr!("Suchanhang: Quellen und Tag der Suche."),
                    tr!("Suchen im Reiter „Suche“ festhalten."),
                ),
                7 => state(
                    have.n_searches > 0,
                    tr!("Suchanhang: Suchstring, Grenzen und Treffer je Quelle."),
                    tr!("Suchen im Reiter „Suche“ festhalten."),
                ),
                8 => state(
                    have.selection_started,
                    tr!("Methodentext, Abschnitte zur Auswahl. Den Umgang mit Reviews zur selben Frage schreibt ihr selbst."),
                    tr!("Entsteht mit der ersten Stufe der Auswahl."),
                ),
                9 => state(
                    have.charting_started && have.overlap_planned,
                    tr!("Methodentext, Abschnitt „{}“, mit der Überschneidung der Primärstudien.", extraction),
                    tr!("Entsteht mit der ersten Stufe im {}; das Formular braucht einen Abschnitt mit den Primärstudien je Review.", extraction),
                ),
                10 => state(
                    have.form_published,
                    tr!("Die Felder des Formulars stehen im Methodentext."),
                    tr!("Formular veröffentlichen."),
                ),
                11 => state(
                    have.appraisal_started,
                    tr!("Instrumente und Vorgehen der Bewertung stehen im Methodentext."),
                    tr!("Entsteht mit der ersten Runde der Bewertung."),
                ),
                15 => state(
                    have.has_levels,
                    tr!("Flussdiagramm und ausgeschlossene Volltexte mit Grund."),
                    tr!("Entsteht mit der ersten Stufe der Auswahl."),
                ),
                16 => charted(
                    have,
                    &sources,
                    tr!("Tabelle der eingeschlossenen {}.", sources),
                    tr!("Entsteht, sobald {} extrahiert und abgeglichen sind.", sources),
                ),
                17 => state(
                    have.overlap_ready,
                    tr!("Matrix in ueberschneidung.csv, CCA je Paar in ueberschneidung.svg und insgesamt im Methodentext."),
                    match have.overlap_planned {
                        true => tr!("Entsteht, sobald mindestens zwei Reviews mit ihren Primärstudien abgeglichen sind."),
                        false => tr!("Im Formular einen wiederholbaren Abschnitt mit den Primärstudien je Review anlegen."),
                    },
                ),
                18 => state(
                    have.n_appraised > 0,
                    tr!("Die Urteile je Quelle und Domäne stehen in bewertung.csv und in der Ampel."),
                    tr!("Entsteht, sobald Urteile abgeglichen sind."),
                ),
                12 | 13 | 14 | 19 | 20 | 21 => own(tr!("Schreibt ihr selbst. Eine Synthese rechnet die App nicht.")),
                22 if have.n_limitations > 0 => (
                    "ready",
                    tr!("Methodentext, Abschnitt „Abweichungen und Limitationen“. Das betrifft das Vorgehen; die Grenzen der Evidenz schreibt ihr selbst."),
                ),
                23 => state(
                    have.registered,
                    tr!("Registrierung und Abweichungen stehen im Bericht unter „Protokoll“."),
                    tr!("Registrierung im Bericht unter „Protokoll“ eintragen. Gibt es kein Protokoll, gehört das in den Text."),
                ),
                27 => own(tr!("Schreibt ihr selbst. Das Reproduktionspaket des Berichts lässt sich in einem Repositorium veröffentlichen.")),
                _ => own(tr!("Schreibt ihr selbst.")),
            };
            ChecklistItem { number: *number, section: i18n::text(section), topic: i18n::text(topic), status, material }
        })
        .collect();
    Checklist { name: PRIOR.to_string(), items }
}

/// Stand von ENTREQ. Kodierung, Themen und Synthese schreibt das Team; Befunde mit Belegzitat liefert die App.
fn entreq(workflow: &Workflow, have: &Evidence) -> Checklist {
    let extraction = i18n::text(workflow.template.term("extraction"));
    let sources = i18n::text(workflow.template.term("sources"));
    let state = |ready: bool, found: String, missing: String| match ready {
        true => ("ready", found),
        false => ("open", missing),
    };
    let own = |hint: String| ("manual", hint);
    let items = ENTREQ_ITEMS
        .iter()
        .map(|(number, section, topic)| {
            let (status, material) = match number {
                2 => own(tr!("Schreibt ihr selbst, etwa Meta-Aggregation nach JBI.")),
                3 | 5 => state(
                    have.n_searches > 0,
                    tr!("Suchanhang: Quellen, Versionen und Tag der Suche."),
                    tr!("Suchen im Reiter „Suche“ festhalten."),
                ),
                4 => state(
                    have.criteria_version > 0,
                    tr!("Reiter „Kriterien“, Version {}.", have.criteria_version),
                    tr!("Kriterien veröffentlichen."),
                ),
                6 => state(
                    have.n_searches > 0,
                    tr!("Suchanhang: Suchstring, Grenzen und Treffer je Quelle."),
                    tr!("Suchen im Reiter „Suche“ festhalten."),
                ),
                7 => state(
                    have.selection_started,
                    tr!("Methodentext, Abschnitte zur Auswahl, mit Zahl der Personen und Regeln."),
                    tr!("Entsteht mit der ersten Stufe der Auswahl."),
                ),
                8 => charted(
                    have,
                    &sources,
                    tr!("Tabelle der eingeschlossenen {}.", sources),
                    tr!("Entsteht, sobald {} extrahiert und abgeglichen sind.", sources),
                ),
                9 => state(
                    have.has_levels,
                    tr!("Flussdiagramm und ausgeschlossene Volltexte mit Grund."),
                    tr!("Entsteht mit der ersten Stufe der Auswahl."),
                ),
                11 | 12 => state(
                    have.appraisal_started,
                    tr!("Instrumente und Vorgehen der Bewertung stehen im Methodentext."),
                    tr!("Entsteht mit der ersten Runde der Bewertung."),
                ),
                13 if have.n_advised_exclusions > 0 => own(tr!(
                    "Bei {} {} riet das Gesamturteil zum Ausschluss; sie blieben eingeschlossen. Schreibt, wie ihr mit ihnen umgegangen seid.",
                    have.n_advised_exclusions,
                    sources
                )),
                13 => state(
                    have.n_appraised > 0,
                    tr!("Die Urteile je Quelle und Domäne stehen in bewertung.csv. Ob die Bewertung über den Einschluss entschied, schreibt ihr selbst."),
                    tr!("Entsteht, sobald Urteile abgeglichen sind."),
                ),
                14 | 16 => state(
                    have.charting_started,
                    tr!("Methodentext, Abschnitt „{}“, mit Zahl der Personen und Regeln.", extraction),
                    tr!("Entsteht mit der ersten Stufe im {}.", extraction),
                ),
                15 => own(tr!("Schreibt ihr selbst. Auswahl, Extraktion und Bewertung liefen in dieser App.")),
                20 if have.n_findings > 0 => ("ready", tr!("Die Befunde mit Belegzitat und Glaubwürdigkeit stehen in befunde.csv.")),
                20 => ("open", tr!("Entsteht, sobald Befunde mit Belegzitat abgeglichen sind.")),
                _ => own(tr!("Schreibt ihr selbst.")),
            };
            ChecklistItem { number: *number, section: i18n::text(section), topic: i18n::text(topic), status, material }
        })
        .collect();
    Checklist { name: ENTREQ.to_string(), items }
}

/// Checkliste als Markdown-Tabelle.
pub fn checklist_markdown(list: &Checklist) -> String {
    let mut out = tr!(
        "# Checkliste {}\n\n| Nr. | Abschnitt | Punkt | Stand | Material |\n| --- | --- | --- | --- | --- |\n",
        list.name
    );
    for item in &list.items {
        let status = match item.status {
            "ready" => tr!("liegt vor"),
            "open" => tr!("fehlt noch"),
            "optional" => tr!("freiwillig"),
            _ => tr!("selbst schreiben"),
        };
        out.push_str(&format!(
            "| {} | {} | {} | {status} | {} |\n",
            item.number, item.section, item.topic, item.material
        ));
    }
    out
}

impl Review {
    /// Registrierung und Abweichungen auf dem Stand des Logs.
    pub fn protocol(&self) -> Result<Protocol> {
        Ok(Protocol::build(&self.store().events_of_types(&PROTOCOL_TYPES)?, &self.workflow()?))
    }

    /// Hält die Registrierung des Protokolls fest. Der erste Eintrag legt fest, ab wann neue Versionen
    /// als Abweichung zählen; ein weiterer berichtigt nur die Angaben.
    pub fn register_protocol(
        &self,
        registered_on: &str,
        registry: &str,
        identifier: &str,
        note: &str,
    ) -> Result<Protocol> {
        require(&self.state()?, &self.me().actor_id, &MANAGE_ROLES)?;
        if !catalog::is_date(registered_on) {
            return Err(invalid(tr!("Das Datum der Registrierung fehlt oder hat nicht die Form JJJJ-MM-TT.")));
        }
        if registry.trim().is_empty() {
            return Err(invalid(tr!("Wo ist das Protokoll registriert oder abgelegt? Die Angabe fehlt.")));
        }
        if let Some(problem) = crate::registration::identifier_problem(registry, identifier) {
            return Err(invalid(problem));
        }
        self.append(
            "ProtocolRegistered",
            None::<Uuid>,
            json!({
                "registered_on": registered_on, "registry": registry.trim(), "identifier": identifier.trim(),
                "note": note.trim(),
            }),
        )?;
        self.protocol()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Abschnitte und Themen beider Checklisten stehen in jedem Katalog.
    #[test]
    fn checklist_items_are_translated() {
        for language in &i18n::LANGUAGES[1..] {
            let catalog = i18n::catalog(language.code).unwrap();
            let texts = PRISMA_SCR_ITEMS
                .iter()
                .chain(&PRISMA_2020_ITEMS)
                .chain(&PRIOR_ITEMS)
                .chain(&ENTREQ_ITEMS)
                .flat_map(|(_, s, t)| [*s, *t]);
            let missing: Vec<&str> = texts.filter(|t| !catalog.contains_key(*t)).collect();
            assert!(missing.is_empty(), "{}: {missing:?}", language.code);
        }
        let numbers: Vec<i64> = PRISMA_2020_ITEMS.iter().map(|(n, _, _)| *n).collect();
        assert_eq!(numbers, (1..=27).collect::<Vec<_>>());
        let numbers: Vec<i64> = PRIOR_ITEMS.iter().map(|(n, _, _)| *n).collect();
        assert_eq!(numbers, (1..=27).collect::<Vec<_>>());
        let numbers: Vec<i64> = ENTREQ_ITEMS.iter().map(|(n, _, _)| *n).collect();
        assert_eq!(numbers, (1..=21).collect::<Vec<_>>());
    }

    /// Erst ein Teil extrahiert: der Punkt fehlt noch und sagt, wie viele.
    #[test]
    fn a_partly_charted_review_is_not_ready() {
        let mut have = Evidence { n_charted: 3, n_sources: 10, ..Default::default() };
        let (status, text) = charted(&have, "Quellen", "Tabelle.".into(), "fehlt".into());
        assert_eq!(
            (status, text.as_str()),
            ("open", "Erst 3 von 10 Quellen sind extrahiert und abgeglichen. Tabelle.")
        );
        have.n_charted = 10;
        assert_eq!(charted(&have, "Quellen", "Tabelle.".into(), String::new()).0, "ready");
        have.n_charted = 0;
        assert_eq!(charted(&have, "Quellen", String::new(), "fehlt".into()), ("open", "fehlt".to_string()));
    }
}
