//! Bericht, Teil 1: Zahlen des Flussdiagramms, das Diagramm als SVG und die Anhänge zur Auswahl.
//!
//! Alles hier ist eine Projektion; der Bericht schreibt nichts ins Log. Eine Ebene des Diagramms ist
//! eine Screening-Station mit allen ihren Runden (im freien Ablauf jede Stufe für sich). Stichproben
//! wie der Pilot sind keine Ebene, weil sie nichts aussortieren. Für einen Eintrag gilt die letzte
//! Runde, in der er zugeteilt war. Einträge in einer noch verblindeten Stufe zählen als offen; ihre
//! Entscheidungen erscheinen nirgends.
//!
//! [`Flow::check`] rechnet jede Ebene nach: Was hineingeht, muss sich auf geprüft, nicht zugeteilt
//! und nicht beschafft verteilen, und was geprüft ist, auf eingeschlossen, ausgeschlossen und offen.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use crate::agreement::{self, Metric};
use crate::criteria::Criteria;
use crate::error::{invalid, Result};
use crate::forms::{Field, StageSummary};
use crate::i18n;
use crate::projection::{MaybeMode, ReviewState, StageState, VoteInfo};
use crate::protocol::{self, Checklist, Evidence, Protocol};
use crate::service::{csv_field, require, stage_criteria, Review, SourceCount, BOOTSTRAP_N, BOOTSTRAP_SEED, ROLES};
use crate::sources::{self, TypeCount, Unit as SourceUnit};
use crate::store::RecordRow;
use crate::thesaurus::Thesaurus;
use crate::tr;
use crate::workflow::{Station, Workflow};

/// Dateien, die der Bericht ausgibt: Schlüssel und vorgeschlagener Dateiname. Der Name wird bei der
/// Ausgabe in die geltende Sprache übersetzt.
pub const REPORT_FILES: [(&str, &str); 22] = [
    ("diagram", "flussdiagramm.svg"),
    ("excluded", "ausgeschlossene-volltexte.csv"),
    ("included", "eingeschlossen.ris"),
    ("sources", "eingeschlossene-quellen.csv"),
    ("search", "suchanhang.md"),
    ("methods", "methoden-auswahl.md"),
    ("table", "tabelle-quellen.csv"),
    ("deviations", "protokoll-abweichungen.md"),
    ("checklist", "checkliste.md"),
    ("glossary", "glossar.md"),
    ("groups", "tabelle-gruppen.csv"),
    ("appraisal", "bewertung.csv"),
    ("appraisal_traffic", "bewertung-ampel.svg"),
    ("appraisal_domains", "bewertung-domaenen.svg"),
    ("ai_evaluation", "ki-auswertung.csv"),
    ("sensitivity", "sensitivitaet.csv"),
    ("overlap", "ueberschneidung.csv"),
    ("overlap_matrix", "ueberschneidung.svg"),
    ("findings", "befunde.csv"),
    ("meta_aggregation", "meta-aggregation.csv"),
    ("timeline", "zeitleiste.svg"),
    ("retractions", "rueckzuege.csv"),
];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReasonCount {
    /// Kürzel des Ausschlusskriteriums; leer, wenn kein Hauptgrund genannt ist.
    pub code: String,
    pub text: String,
    pub n: i64,
}

/// Beschaffung der Volltexte vor einer Ebene. `sought` verteilt sich auf geprüft, `waiting`,
/// `unavailable` und `open`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Retrieval {
    pub sought: i64,
    /// Mit Grund als nicht beschaffbar vermerkt.
    pub unavailable: i64,
    /// Noch ohne Status.
    pub open: i64,
    /// Beschafft, aber noch keiner Runde zugeteilt.
    pub waiting: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Level {
    /// Schlüssel der Station, im freien Ablauf die ID der Stufe.
    pub key: String,
    pub label: String,
    pub rounds: i64,
    /// Ebene, deren Eingeschlossene hier hineingehen; ohne Angabe alle Einträge ohne Dubletten.
    pub input_from: Option<String>,
    pub input: i64,
    pub retrieval: Option<Retrieval>,
    /// Im Eingang, aber keiner Stufe zugeteilt (nur ohne Beschaffung).
    pub not_assigned: i64,
    /// Hier geprüft, obwohl die Ebene davor sie heute nicht (mehr) einschließt: Dort wurde anders entschieden,
    /// nachdem diese Stufe ihre Einträge schon hatte. Sie zählen zum Eingang.
    pub revised: i64,
    pub assessed: i64,
    pub included: i64,
    pub excluded: i64,
    /// Unentschieden: ohne genug Stimmen, im Konflikt, in Klärung oder noch verblindet.
    pub open: i64,
    /// Davon in einer noch verblindeten Stufe.
    pub blinded: i64,
    /// Zugeteilt, aber nie gesichtet, weil die Leitung die Sichtung beendet hat (`ScreeningStopped`).
    /// Weder offen noch entschieden.
    pub unscreened: i64,
    /// Gründe der Ausgeschlossenen in der Reihenfolge der Kriterien; die Summe ist `excluded`.
    pub reasons: Vec<ReasonCount>,
    /// Volltext-Ebene: Das Diagramm nennt die Gründe, der Export listet die Ausschlüsse.
    pub fulltext: bool,
    /// Von den Geprüften und den Eingeschlossenen: Einträge aus anderen Quellen als Datenbanken und
    /// Registern (Zitationssuche, andere Wege).
    pub other_assessed: i64,
    pub other_included: i64,
    /// Eingeschlossene, die nur über ein KI-Screening zur zweiten Stimme kamen und die die zweite
    /// Person einschloss.
    pub ai_added: i64,
}

/// Vor dem Import entfernte Dubletten je Anwendung.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ExternalCount {
    pub tool: String,
    pub removed: i64,
}

/// Zahlen des Flussdiagramms.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Flow {
    pub sources: Vec<SourceCount>,
    pub identified: i64,
    pub exact_duplicates: i64,
    pub resolved_duplicates: i64,
    /// Vor dem Import in einer anderen Anwendung entfernte Dubletten. Sie stehen in keiner Quelle,
    /// zählen aber zu `identified`.
    pub external_duplicates: i64,
    /// Dasselbe je Anwendung.
    pub external: Vec<ExternalCount>,
    pub unique: i64,
    /// Von `identified`: Treffer aus Zitationssuche und anderen Wegen, der Zweig „andere Quellen“.
    pub other_identified: i64,
    pub levels: Vec<Level>,
    /// Eingeschlossene der letzten Ebene; fehlt, solange es keine Ebene gibt.
    pub included: Option<i64>,
    /// Dasselbe nach dem Bündeln: Begleitpublikationen derselben Studie zählen als eine Quelle.
    pub included_sources: Option<i64>,
    /// Eingeschlossene Quellen je Quellenart; leer, solange keine Quellenart vergeben ist.
    pub source_types: Vec<TypeCount>,
    /// Am Ende eingeschlossen und auf einer Ebene nur über ein KI-Screening hinzugekommen.
    pub ai_only: i64,
    /// Ob in keiner Ebene mehr etwas offen ist.
    pub complete: bool,
    pub record_term: String,
    pub records_term: String,
    pub source_term: String,
    pub sources_term: String,
    /// Art des Diagramms aus der Vorlage (`report.diagram`): `prisma_2020` nennt die Volltext-Ebenen
    /// „Berichte“ und unterscheidet am Ende Studien und Berichte; sonst die bisherige Form.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub style: String,
}

impl Flow {
    /// Rechnet jede Ebene nach und nennt, was nicht aufgeht. Leer heißt: Das Diagramm stimmt.
    pub fn check(&self) -> Vec<String> {
        let mut out = Vec::new();
        // Obergrenzen statt Gleichungen; sie stehen am Ende der Liste.
        let mut beyond = Vec::new();
        let mut expect = |what: String, left: i64, right: i64| {
            if left != right {
                out.push(tr!("{}: {} ist nicht {}.", what, left, right));
            }
        };
        expect(
            tr!("Treffer je Quelle und Summe"),
            self.sources.iter().map(|s| s.n_records).sum::<i64>() + self.external_duplicates,
            self.identified,
        );
        expect(
            tr!("Vor dem Import entfernte Dubletten je Anwendung"),
            self.external.iter().map(|x| x.removed).sum(),
            self.external_duplicates,
        );
        expect(
            tr!("Treffer aus anderen Quellen"),
            self.sources.iter().filter(|s| is_other(&s.origin)).map(|s| s.n_records).sum(),
            self.other_identified,
        );
        expect(
            tr!("Treffer ohne Dubletten"),
            self.identified - self.external_duplicates - self.exact_duplicates - self.resolved_duplicates,
            self.unique,
        );
        for level in &self.levels {
            let name = &level.label;
            let from = match &level.input_from {
                None => Some(self.unique),
                Some(key) => self.levels.iter().find(|l| &l.key == key).map(|l| l.included),
            };
            if let Some(from) = from {
                expect(tr!("Eingang von „{}“", name), level.input, from + level.revised);
            }
            let aside = match &level.retrieval {
                Some(r) => {
                    expect(tr!("Gesuchte Volltexte vor „{}“", name), r.sought, level.input);
                    r.unavailable + r.open + r.waiting
                }
                None => level.not_assigned,
            };
            expect(tr!("Verbleib des Eingangs von „{}“", name), level.assessed + aside, level.input);
            expect(
                tr!("Entscheidungen in „{}“", name),
                level.included + level.excluded + level.open + level.unscreened,
                level.assessed,
            );
            expect(tr!("Gründe in „{}“", name), level.reasons.iter().map(|r| r.n).sum(), level.excluded);
            for (what, part, whole) in [
                (
                    tr!("Geprüfte aus anderen Quellen in „{}“", name),
                    level.other_assessed,
                    level.assessed.min(self.other_identified),
                ),
                (
                    tr!("Eingeschlossene aus anderen Quellen in „{}“", name),
                    level.other_included,
                    level.included.min(level.other_assessed),
                ),
            ] {
                if part > whole {
                    beyond.push(tr!("{}: {} ist mehr als {}.", what, part, whole));
                }
            }
        }
        if let (Some(sources), Some(records)) = (self.included_sources, self.included) {
            if sources > records {
                beyond.push(tr!("Eingeschlossene Quellen: {} ist mehr als {} Einträge.", sources, records));
            }
            if !self.source_types.is_empty() {
                expect(tr!("Quellen je Quellenart"), self.source_types.iter().map(|t| t.n).sum(), sources);
            }
        }
        expect(
            tr!("Eingeschlossene am Ende"),
            self.included.unwrap_or(0),
            self.levels.last().map_or(0, |l| l.included),
        );
        out.extend(beyond);
        out
    }
}

/// Bericht für die Oberfläche.
#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub flow: Flow,
    /// Stellen, an denen das Diagramm nicht aufgeht; im Normalfall leer.
    pub problems: Vec<String>,
    pub svg: String,
    pub methods: String,
    pub search_appendix: String,
    /// Zeilen des Exports der ausgeschlossenen und nicht beschafften Volltexte.
    pub n_excluded_rows: i64,
    /// Registrierung des Protokolls und was danach geändert wurde.
    pub protocol: Protocol,
    /// Checkliste des Berichts mit Stand je Punkt; fehlt, wenn die Vorlage keine nennt.
    pub checklist: Option<Checklist>,
    pub table: TableInfo,
    /// Ampel der Bewertung und Zusammenfassung je Domäne als SVG; fehlen ohne Urteile.
    pub appraisal_svg: Option<String>,
    pub appraisal_domains_svg: Option<String>,
    /// KI-Vorschläge gemessen an den Entscheidungen der Menschen; leer ohne Vorschläge.
    pub ai_evaluation: crate::ai_eval::AiEvaluation,
    /// Was-wäre-wenn der Auswahlregeln je Screening-Station; leer, solange sich nichts vergleichen lässt.
    pub sensitivity: Vec<crate::sensitivity::StationSensitivity>,
    /// Überschneidung der Primärstudien (Umbrella Review); fehlt ohne Abschnitt mit Primärstudien.
    pub overlap: Option<crate::synthesis::Overlap>,
    pub overlap_svg: Option<String>,
    /// Befunde mit Glaubwürdigkeit (qualitative Evidenzsynthese); fehlt ohne Feld vom Typ Befund.
    pub findings: Option<crate::synthesis::FindingCounts>,
    /// Zeitleiste der Quellen, wenn ein Feld sie als Auswertung nennt (State of the Art).
    pub timeline: Option<crate::synthesis::Timeline>,
    pub timeline_svg: Option<String>,
    /// Verteilungen der Auswahlfelder, deren Auswertung eine Häufigkeit nennt.
    pub distributions: Vec<crate::synthesis::Distribution>,
}

/// Umfang der Tabelle der eingeschlossenen Quellen.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TableInfo {
    pub n_sources: i64,
    /// Quellen, die extrahiert und abgeglichen sind.
    pub n_charted: i64,
    pub n_fields: i64,
    /// Wiederholbare Abschnitte des Formulars (Langformat in `tabelle-gruppen.csv`).
    pub n_sections: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReportFile {
    pub filename: String,
    pub content: String,
}

// ---------------------------------------------------------------- Zahlen

enum Outcome {
    Include,
    Exclude(String),
    Open,
    /// Ohne jede Stimme in einer Stufe, deren Sichtung die Leitung beendet hat.
    Unscreened,
    Blind,
}

/// Eine Ebene vor dem Zählen: ihre Stufen und woher ihr Eingang kommt.
struct Unit<'a> {
    key: String,
    label: String,
    stages: Vec<&'a StageState>,
    from: Option<String>,
    requires_fulltext: bool,
}

struct ExcludedRow {
    record_id: Uuid,
    level: String,
    /// `excluded` oder `not_retrieved`.
    status: &'static str,
    code: String,
    reason: String,
}

struct Data {
    /// Für die Frage, wann KI-Vorschläge erlaubt waren.
    state: ReviewState,
    workflow: Workflow,
    stages: Vec<StageState>,
    flow: Flow,
    included: Vec<Uuid>,
    /// Die Eingeschlossenen als Quellen, Bündel zusammengefasst.
    units: Vec<SourceUnit>,
    excluded: Vec<ExcludedRow>,
}

/// Was am Ende der Auswahl eingeschlossen ist. Grundlage für das Bündeln und später das Charting.
pub(crate) struct Selection {
    pub included: Vec<Uuid>,
    /// Name der letzten Ebene.
    pub level: Option<String>,
    pub complete: bool,
}

/// Formular-Station mit ihren Stufen in der Reihenfolge der Runden.
struct ChartStation<'a> {
    station: &'a Station,
    stages: Vec<(&'a StageState, StageSummary)>,
}

/// Zeile der Tabelle der eingeschlossenen Quellen.
struct TableRow<'a> {
    unit: &'a SourceUnit,
    /// Stand aus dem Formular, sonst `blind` oder `not_assigned`.
    status: &'static str,
    values: Vec<String>,
}

/// Herkunft außerhalb von Datenbanken und Registern.
fn is_other(origin: &str) -> bool {
    matches!(origin, "citation" | "other")
}

/// Überschneidung der Primärstudien und Befunde als Absätze des Methodentexts.
fn synthesis_text(view: Option<&crate::forms::FormStageView>, sources: &str) -> String {
    let Some(view) = view else { return String::new() };
    let mut out = String::new();
    if let Some(o) = crate::synthesis::overlap(view).filter(|o| o.reviews.len() >= 2) {
        out.push_str(&tr!(
            "\nÜberschneidung der Primärstudien: Die {} abgeglichenen {} schlossen zusammen {} verschiedene Primärstudien ein ({} Nennungen). ",
            o.reviews.len(),
            sources,
            o.studies.len(),
            o.n_mentions
        ));
        match o.cca {
            Some(value) => out.push_str(&tr!(
                "Die korrigierte überdeckte Fläche (CCA) betrug {}, eine {} Überschneidung nach Pieper et al. (2014). Die Matrix steht in {}, die CCA je Paar in {}.\n",
                percent(decimal(100.0 * value, 1)),
                match crate::synthesis::cca_level(value) {
                    "slight" => tr!("leichte"),
                    "moderate" => tr!("mäßige"),
                    "high" => tr!("hohe"),
                    _ => tr!("sehr hohe"),
                },
                i18n::text("ueberschneidung.csv"),
                i18n::text("ueberschneidung.svg")
            )),
            None => out.push_str(&tr!("Eine CCA ist erst mit mindestens zwei Reviews mit Primärstudien bestimmbar.\n")),
        }
    }
    if let Some(rows) = crate::synthesis::findings(view).filter(|r| !r.is_empty()) {
        let c = crate::synthesis::finding_counts(&rows);
        out.push_str(&tr!(
            "\nBefunde: Aus {} {} wurden {} Befunde mit Belegzitat extrahiert und abgeglichen. Glaubwürdigkeit nach JBI: eindeutig {}, glaubwürdig {}, nicht gestützt {}, ohne Angabe {}. Nicht gestützte Befunde gehen nach JBI nicht in die Meta-Aggregation ein; die Liste aller Befunde steht in {}.\n",
            c.n_sources,
            sources,
            c.n_findings,
            c.by_level[0],
            c.by_level[1],
            c.by_level[2],
            c.unrated,
            i18n::text("befunde.csv")
        ));
    }
    out
}

/// Die Screening-Stationen mit ihren Stufen, wie der Methodentext sie gliedert: je Station alle Runden,
/// bei freien Runden je Stufe. Stichproben wie der Pilot gehören nicht dazu.
fn screening_groups(data: &Data) -> Vec<(String, String, Vec<&StageState>)> {
    let mut out = Vec::new();
    for station in data.workflow.template.stations.iter().filter(|s| s.kind == "screening" && !is_sample(s)) {
        let own = stages_of(&data.workflow, &data.stages, station);
        match station.free_rounds {
            true => out.extend(own.iter().map(|s| (s.config.id.to_string(), i18n::text(&s.config.name), vec![*s]))),
            false if !own.is_empty() => out.push((station.key.clone(), i18n::text(&station.label), own)),
            false => {}
        }
    }
    out
}

/// Was-wäre-wenn der Auswahlregeln je Screening-Station (`sensitivity`).
fn sensitivity(data: &Data) -> Vec<crate::sensitivity::StationSensitivity> {
    let included: BTreeSet<String> = data.included.iter().map(Uuid::to_string).collect();
    screening_groups(data)
        .into_iter()
        .filter_map(|(key, label, stages)| crate::sensitivity::station(&key, &label, &stages, &included))
        .collect()
}

/// Absatz im Methodentext zu einer Station; leer, solange sich nichts vergleichen lässt.
fn sensitivity_text(data: &Data, s: &crate::sensitivity::StationSensitivity) -> String {
    let mut out = tr!(
        "\nSensitivität der Auswahlregel: Für {} mit mindestens zwei Stimmen wurde aus den Einzelstimmen nachgerechnet, wie andere Regeln entschieden hätten; tatsächlich eingeschlossen wurden davon {}. ",
        count(s.n_compared, &data.flow.record_term, &data.flow.records_term),
        s.n_included
    );
    for scenario in &s.scenarios {
        out.push_str(&tr!(
            "{}: {} zusätzlich eingeschlossen, {} zusätzlich ausgeschlossen (davon am Ende des Reviews eingeschlossen: {}). ",
            scenario.label,
            scenario.to_include,
            scenario.to_exclude,
            scenario.lost
        ));
    }
    let c = &s.conflicts;
    out.push_str(&tr!(
        "Uneinig waren die Stimmen bei {}; entschieden wurde {}-mal für den Einschluss und {}-mal für den Ausschluss (Diskussion {}, dritte Person {}, Leitung {}, Regel der Stufe {}). ",
        c.n,
        c.to_include,
        c.to_exclude,
        c.discussion,
        c.third_person,
        c.lead,
        c.by_rule
    ));
    out.push_str(&tr!(
        "Zu Einträgen, die unter einer anderen Regel weitergekommen wären, gibt es in späteren Stationen keine Stimmen; eine Schätzung übersehener Einträge lässt sich daraus nicht ableiten. Die Einträge stehen in {}.\n",
        i18n::text("sensitivitaet.csv")
    ));
    out
}

/// KI-Vorschläge aller Stationen gemessen an den Entscheidungen der Menschen (`ai_eval`).
fn ai_evaluation(data: &Data, charting: &[ChartStation]) -> crate::ai_eval::AiEvaluation {
    let mut out = crate::ai_eval::AiEvaluation::default();
    for station in data.workflow.template.stations.iter().filter(|s| s.kind == "screening") {
        let stages = stages_of(&data.workflow, &data.stages, station);
        out.screening.extend(crate::ai_eval::screening(&station.key, &i18n::text(&station.label), &stages));
    }
    for chart in charting {
        let mut counted: BTreeMap<String, (i64, BTreeMap<String, [i64; 3]>)> = BTreeMap::new();
        for ai in chart.stages.iter().filter_map(|(_, summary)| summary.ai.as_ref()) {
            for (model, (n, fields)) in &ai.counted {
                let entry = counted.entry(model.clone()).or_default();
                entry.0 += n;
                for (key, c) in fields {
                    let slot = entry.1.entry(key.clone()).or_default();
                    for (sum, add) in slot.iter_mut().zip(c) {
                        *sum += add;
                    }
                }
            }
        }
        let labels: Vec<(String, String)> = chart
            .stages
            .last()
            .map(|(_, s)| s.fields.iter().map(|f| (f.key.clone(), f.label.clone())).collect())
            .unwrap_or_default();
        out.extraction.extend(crate::ai_eval::extraction(
            &chart.station.key,
            &i18n::text(&chart.station.label),
            counted,
            &labels,
        ));
    }
    out
}

fn stages_of<'a>(workflow: &Workflow, stages: &'a [StageState], station: &Station) -> Vec<&'a StageState> {
    let mut out: Vec<&StageState> =
        stages.iter().filter(|s| workflow.station_of(s).is_some_and(|x| x.key == station.key)).collect();
    out.sort_by_key(|s| s.config.round);
    out
}

fn is_sample(station: &Station) -> bool {
    station.input.as_ref().is_some_and(|i| i.scope == "sample")
}

/// Ob eine Formular-Station bewertet (Verzerrungsrisiko) statt zu extrahieren.
fn is_appraisal(station: &Station) -> bool {
    station.form.as_deref() == Some("appraisal")
}

fn units<'a>(workflow: &Workflow, stages: &'a [StageState]) -> Vec<Unit<'a>> {
    let mut out = Vec::new();
    for station in workflow.template.stations.iter().filter(|s| s.kind == "screening") {
        let own = stages_of(workflow, stages, station);
        if station.free_rounds {
            // Freier Ablauf: Jede Stufe ist eine Ebene, in der Reihenfolge ihrer Eröffnung.
            for stage in stages.iter().filter(|s| own.iter().any(|o| o.config.id == s.config.id)) {
                if stage.config.is_sample() {
                    continue;
                }
                out.push(Unit {
                    key: stage.config.id.to_string(),
                    label: i18n::text(&stage.config.name),
                    stages: vec![stage],
                    from: stage.config.source_stage.clone(),
                    requires_fulltext: false,
                });
            }
        } else if !is_sample(station) {
            let from = station.input.as_ref().filter(|i| i.scope == "from_station").and_then(|i| i.station.clone());
            // Ohne eigene Stufe erscheint die Ebene erst, wenn ihre Vorstufe läuft: Dann zeigt sie,
            // was auf die Beschaffung oder die nächste Stufe wartet.
            let fed = from.as_ref().is_some_and(|key| out.iter().any(|u: &Unit| &u.key == key));
            if own.is_empty() && !fed {
                continue;
            }
            out.push(Unit {
                key: station.key.clone(),
                label: i18n::text(&station.label),
                stages: own,
                from,
                requires_fulltext: station.requires_fulltext,
            });
        }
    }
    out
}

impl Review {
    fn report_data(&self) -> Result<Data> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &ROLES)?;
        let workflow = self.workflow()?;
        let stages = self.stage_states(&state)?;
        let resolutions = self.resolutions()?;
        let active: BTreeSet<Uuid> = self
            .store
            .record_keys()?
            .into_iter()
            .filter(|k| k.duplicate_of.is_none() && !resolutions.is_removed(&k.id))
            .map(|k| k.id)
            .collect();
        let summary = self.import_summary()?;
        let (_, _, resolved) = self.duplicate_counts(&resolutions)?;
        let fulltexts = self.fulltexts()?;
        let other = self.records_of_origin(is_other)?;

        let mut levels: Vec<Level> = Vec::new();
        let mut included_of: BTreeMap<String, BTreeSet<Uuid>> = BTreeMap::new();
        let mut excluded_rows = Vec::new();
        let mut last_included: Vec<Uuid> = Vec::new();
        for unit in units(&workflow, &stages) {
            let mut latest: BTreeMap<Uuid, Outcome> = BTreeMap::new();
            let mut order: Vec<String> = Vec::new();
            let mut texts: BTreeMap<String, String> = BTreeMap::new();
            for stage in &unit.stages {
                let criteria = stage_criteria(&state, stage);
                for item in criteria.items.iter().filter(|i| i.kind == "exclude" && !i.code.is_empty()) {
                    if !order.contains(&item.code) {
                        order.push(item.code.clone());
                    }
                    texts.insert(item.code.clone(), item.text.clone());
                }
                let blind = stage.blind_active();
                let finals = if blind { BTreeMap::new() } else { stage.final_decisions() };
                for assignment in self.store.assignments(Some(&stage.config.id))? {
                    // Eine entfernte Dublette zählt unten als der Eintrag, der bleibt.
                    if !active.contains(&assignment.record_id) && !resolutions.is_removed(&assignment.record_id) {
                        continue;
                    }
                    let id = assignment.record_id.to_string();
                    let outcome = match finals.get(&id).and_then(|d| d.decision.as_deref()) {
                        _ if blind => Outcome::Blind,
                        Some("include") => Outcome::Include,
                        Some("exclude") => Outcome::Exclude(stage.exclusion_reason(&id, &order)),
                        _ if stage.stop.is_some() && !stage.votes.keys().any(|(r, _)| *r == id) => Outcome::Unscreened,
                        _ => Outcome::Open,
                    };
                    latest.insert(assignment.record_id, outcome);
                }
            }
            // Erst nach der Entscheidung als Dublette erkannt: Das Ergebnis gilt für den Eintrag, der bleibt,
            // wenn dieser in der Station kein eigenes hat (#12).
            let mut latest = resolutions.carry_to_kept(latest);
            latest.retain(|id, _| active.contains(id));

            let feeding = unit.from.as_ref().and_then(|key| included_of.get(key));
            // Was geprüft wurde, ist auch hineingegangen, selbst wenn die Vorstufe es heute anders sieht.
            let mut input: BTreeSet<Uuid> = feeding.cloned().unwrap_or_else(|| active.clone());
            let revised = input.len();
            input.extend(latest.keys().copied());
            let revised = (input.len() - revised) as i64;
            let is_fulltext = unit.requires_fulltext
                || unit.stages.iter().any(|s| s.config.reason_required || s.config.kind == "fulltext");

            let mut retrieval = unit.requires_fulltext.then_some(Retrieval {
                sought: input.len() as i64,
                unavailable: 0,
                open: 0,
                waiting: 0,
            });
            let mut not_assigned = 0;
            for id in input.iter().filter(|id| !latest.contains_key(id)) {
                match (&mut retrieval, fulltexts.status.get(id)) {
                    (None, _) => not_assigned += 1,
                    (Some(r), Some(ft)) if ft.status == "retrieved" => r.waiting += 1,
                    (Some(r), Some(ft)) => {
                        r.unavailable += 1;
                        excluded_rows.push(ExcludedRow {
                            record_id: *id,
                            level: unit.label.clone(),
                            status: "not_retrieved",
                            code: String::new(),
                            reason: ft.reason.clone(),
                        });
                    }
                    (Some(r), None) => r.open += 1,
                }
            }

            let mut level = Level {
                key: unit.key.clone(),
                label: unit.label.clone(),
                rounds: unit.stages.len() as i64,
                input_from: unit.from.clone().filter(|_| feeding.is_some()),
                input: input.len() as i64,
                retrieval,
                not_assigned,
                revised,
                assessed: latest.len() as i64,
                included: 0,
                excluded: 0,
                open: 0,
                blinded: 0,
                unscreened: 0,
                reasons: Vec::new(),
                fulltext: is_fulltext,
                other_assessed: latest.keys().filter(|id| other.contains(id)).count() as i64,
                other_included: 0,
                ai_added: 0,
            };
            let mut included = BTreeSet::new();
            let mut by_reason: BTreeMap<String, i64> = BTreeMap::new();
            for (id, outcome) in &latest {
                match outcome {
                    Outcome::Include => {
                        level.included += 1;
                        level.other_included += i64::from(other.contains(id));
                        let key = id.to_string();
                        level.ai_added += i64::from(ai_added(&unit.stages, &key));
                        included.insert(*id);
                    }
                    Outcome::Exclude(code) => {
                        level.excluded += 1;
                        *by_reason.entry(code.clone()).or_default() += 1;
                        if is_fulltext {
                            excluded_rows.push(ExcludedRow {
                                record_id: *id,
                                level: unit.label.clone(),
                                status: "excluded",
                                code: code.clone(),
                                reason: texts.get(code).cloned().unwrap_or_default(),
                            });
                        }
                    }
                    Outcome::Open => level.open += 1,
                    Outcome::Unscreened => level.unscreened += 1,
                    Outcome::Blind => {
                        level.open += 1;
                        level.blinded += 1;
                    }
                }
            }
            // Erst die Kriterien in ihrer Reihenfolge, dann unbekannte Kürzel, zuletzt „ohne Hauptgrund“.
            let unknown: Vec<String> =
                by_reason.keys().filter(|c| !c.is_empty() && !order.contains(c)).cloned().collect();
            for code in order.iter().chain(&unknown).chain(std::iter::once(&String::new())) {
                if let Some(n) = by_reason.get(code) {
                    let text = match code.is_empty() {
                        true => tr!("ohne Hauptgrund"),
                        false => texts.get(code).cloned().unwrap_or_default(),
                    };
                    level.reasons.push(ReasonCount { code: code.clone(), text, n: *n });
                }
            }
            last_included = included.iter().copied().collect();
            included_of.insert(unit.key, included);
            levels.push(level);
        }

        let complete = !levels.is_empty()
            && levels.iter().all(|l| {
                l.open == 0 && l.not_assigned == 0 && l.retrieval.as_ref().is_none_or(|r| r.open == 0 && r.waiting == 0)
            });
        let studies = self.studies()?;
        let units = match levels.is_empty() {
            true => Vec::new(),
            false => sources::units(&last_included, &studies),
        };
        let source_types = match units.iter().any(|u| !u.source_type.is_empty()) {
            true => sources::count_types(&units, &workflow.template.source_types)
                .into_iter()
                .map(|t| TypeCount { label: i18n::text(&t.label), ..t })
                .collect(),
            false => Vec::new(),
        };
        // Je Anwendung eine Zahl, auch wenn es mehrere Vermerke gibt.
        let mut external: Vec<ExternalCount> = Vec::new();
        for x in &summary.external {
            match external.iter_mut().find(|e| e.tool == x.tool) {
                Some(found) => found.removed += x.removed,
                None => external.push(ExternalCount { tool: x.tool.clone(), removed: x.removed }),
            }
        }
        let ai_only = last_included
            .iter()
            .filter(|id| {
                let key = id.to_string();
                let all: Vec<&StageState> = stages.iter().collect();
                ai_added(&all, &key)
            })
            .count() as i64;
        let flow = Flow {
            ai_only,
            other_identified: summary.sources.iter().filter(|s| is_other(&s.origin)).map(|s| s.n_records).sum(),
            included_sources: levels.last().map(|_| units.len() as i64),
            source_types,
            sources: summary.sources,
            identified: summary.n_records + summary.n_external_duplicates,
            external_duplicates: summary.n_external_duplicates,
            external,
            exact_duplicates: summary.n_exact_duplicates,
            resolved_duplicates: resolved,
            unique: active.len() as i64,
            included: levels.last().map(|l| l.included),
            complete,
            levels,
            record_term: i18n::text(workflow.template.term("record")),
            records_term: i18n::text(workflow.template.term("records")),
            source_term: i18n::text(workflow.template.term("source")),
            sources_term: i18n::text(workflow.template.term("sources")),
            style: workflow.template.report.get("diagram").and_then(Value::as_str).unwrap_or_default().to_string(),
        };
        Ok(Data { state, workflow, stages, flow, included: last_included, units, excluded: excluded_rows })
    }

    /// Eingeschlossene der letzten Ebene. Entscheidungen verblindeter Stufen sind nicht dabei.
    pub(crate) fn selection(&self) -> Result<Selection> {
        let data = self.report_data()?;
        Ok(Selection {
            included: data.included,
            level: data.flow.levels.last().map(|l| l.label.clone()),
            complete: data.flow.complete,
        })
    }

    /// Flussdiagramm, Methodentext, Suchanhang, Protokoll und Checkliste auf dem Stand des Logs.
    pub fn report(&self) -> Result<Report> {
        let data = self.report_data()?;
        let charting = self.charting(&data);
        let protocol = self.protocol()?;
        let (methods, n_limitations) = self.methods_text(&data, &charting, &protocol)?;
        let (fields, rows) = table_rows(&data, &charting);
        let table = TableInfo {
            n_sources: rows.len() as i64,
            n_charted: rows.iter().filter(|r| r.status == "done").count() as i64,
            n_fields: fields.len() as i64,
            n_sections: crate::forms::sections(&fields).len() as i64,
        };
        let checklist = self.checklist(&data, &charting, &protocol, &table, n_limitations)?;
        let view = self.main_form_view(&charting);
        let overlap = view.as_ref().and_then(crate::synthesis::overlap);
        let findings = view.as_ref().and_then(crate::synthesis::findings);
        let timeline = view.as_ref().and_then(crate::synthesis::timeline);
        let distributions = view.as_ref().map(crate::synthesis::distributions).unwrap_or_default();
        Ok(Report {
            problems: data.flow.check(),
            svg: diagram_svg(&data.flow),
            methods,
            search_appendix: self.search_appendix()?,
            n_excluded_rows: data.excluded.len() as i64,
            flow: data.flow.clone(),
            protocol,
            checklist,
            table,
            appraisal_svg: self.appraisal_file(&data, "appraisal_traffic").ok(),
            appraisal_domains_svg: self.appraisal_file(&data, "appraisal_domains").ok(),
            ai_evaluation: ai_evaluation(&data, &charting),
            sensitivity: sensitivity(&data),
            overlap_svg: overlap.as_ref().filter(|o| o.reviews.len() >= 2).map(|o| o.svg()),
            overlap,
            findings: findings.as_deref().map(crate::synthesis::finding_counts),
            timeline_svg: timeline.as_ref().filter(|t| !t.points.is_empty()).map(|t| t.svg()),
            timeline,
            distributions,
        })
    }

    /// Der zuletzt festgehaltene Stand der Meta-Aggregation; leer, solange es keinen gibt.
    fn meta_state(&self) -> Result<crate::synthesis::MetaAggregation> {
        let mut events = self.store.events_of_types(&["MetaAggregationSet"])?;
        events.sort_by(|a, b| crate::projection::order_key(a).cmp(&crate::projection::order_key(b)));
        Ok(events.last().and_then(|e| serde_json::from_value(e.payload.clone()).ok()).unwrap_or_default())
    }

    /// Abgeglichene Befunde der Haupt-Formular-Station; `None` ohne Feld vom Typ `finding`.
    fn finding_rows(&self, data: &Data) -> Option<Vec<crate::synthesis::FindingRow>> {
        self.main_form_view(&self.charting(data)).as_ref().and_then(crate::synthesis::findings)
    }

    /// Meta-Aggregation nach JBI: Kategorien und synthetisierte Befunde über den abgeglichenen Befunden.
    /// `None`, wenn das Formular keine Befunde kennt.
    pub fn meta_aggregation(&self) -> Result<Option<crate::synthesis::MetaView>> {
        let data = self.report_data()?;
        let role = self.state()?.role_of(&self.me.actor_id).unwrap_or_default().to_string();
        let editable = crate::service::MANAGE_ROLES.contains(&role.as_str());
        let Some(rows) = self.finding_rows(&data) else { return Ok(None) };
        Ok(Some(crate::synthesis::meta_view(&self.meta_state()?, &rows, editable)))
    }

    /// Hält den ganzen Stand der Meta-Aggregation fest (nur die Leitung). Jeder genannte Befund muss
    /// abgeglichen vorliegen; ein unveränderter Stand schreibt nichts.
    pub fn set_meta_aggregation(&self, meta: &crate::synthesis::MetaAggregation) -> Result<crate::synthesis::MetaView> {
        require(&self.state()?, &self.me.actor_id, &crate::service::MANAGE_ROLES)?;
        meta.check().map_err(invalid)?;
        let data = self.report_data()?;
        let rows = self.finding_rows(&data).ok_or_else(|| invalid(tr!("Das Formular kennt keine Befunde.")))?;
        let known: BTreeSet<&str> = rows.iter().map(|r| r.reference.as_str()).collect();
        let before = self.meta_state()?;
        // Referenzen, die schon festgehalten waren, dürfen bleiben, auch wenn ihr Befund inzwischen fehlt.
        let kept: BTreeSet<&str> =
            before.categories.iter().flat_map(|c| c.findings.iter().map(String::as_str)).collect();
        if meta
            .categories
            .iter()
            .flat_map(|c| &c.findings)
            .any(|f| !known.contains(f.as_str()) && !kept.contains(f.as_str()))
        {
            return Err(invalid(tr!("Ein Befund ist unbekannt oder noch nicht abgeglichen.")));
        }
        if *meta != before {
            self.append("MetaAggregationSet", None, serde_json::to_value(meta).expect("Meta-Aggregation als JSON"))?;
        }
        Ok(crate::synthesis::meta_view(meta, &rows, true))
    }

    /// Ansicht der Formular-Station, aus der Tabelle, Überschneidung und Befunde stammen, über alle Runden;
    /// `None` ohne solche Station oder solange sie verblindet ist.
    fn main_form_view(&self, charting: &[ChartStation]) -> Option<crate::forms::FormStageView> {
        let stage = main_charting(charting)?.stages.last()?.0.config.id;
        self.form_stage_in(&stage, true).ok().filter(|v| !v.stage.blind_active)
    }

    /// Urteile aller Bewertungsstationen ohne Pilot, je Formular zusammengefasst (späteste Runde je Quelle).
    fn appraisal_blocks(&self, data: &Data) -> Result<Vec<crate::appraisal::Block>> {
        let mut blocks = Vec::new();
        for station in data.workflow.template.stations.iter().filter(|s| is_appraisal(s) && !is_sample(s)) {
            let mut stages = stages_of(&data.workflow, &data.stages, station);
            stages.sort_by_key(|stage| stage.config.round);
            for stage in stages {
                blocks.extend(self.appraisal_block(stage)?);
            }
        }
        Ok(crate::appraisal::merge(blocks))
    }

    /// Dateien der Bewertung: `appraisal` (CSV), `appraisal_traffic` (Ampel), `appraisal_domains`.
    fn appraisal_file(&self, data: &Data, kind: &str) -> Result<String> {
        let blocks = self.appraisal_blocks(data)?;
        if blocks.iter().all(|b| b.rows.is_empty()) {
            return Err(invalid(tr!("Es gibt noch keine Urteile einer Bewertung.")));
        }
        let mut names: BTreeMap<Uuid, (String, String, String)> = BTreeMap::new();
        for id in blocks.iter().flat_map(|b| b.rows.iter().map(|r| r.record_id)) {
            if let Some(r) = self.store.record(&id)? {
                names.insert(id, (r.authors, r.year.map(|y| y.to_string()).unwrap_or_default(), r.title));
            }
        }
        let name = |id: &Uuid| names.get(id).cloned().unwrap_or_default();
        let label = |id: &Uuid| {
            let (authors, year, title) = name(id);
            let first =
                authors.split(';').next().unwrap_or_default().split(',').next().unwrap_or_default().trim().to_string();
            match (first.is_empty(), year.is_empty()) {
                (false, false) => format!("{first} {year}"),
                (false, true) => first,
                _ => title,
            }
        };
        Ok(match kind {
            "appraisal" => crate::appraisal::csv(&blocks, &name),
            "appraisal_traffic" => crate::appraisal::traffic_svg(&blocks, &label),
            _ => crate::appraisal::domains_svg(&blocks),
        })
    }

    /// Formular-Stationen mit dem Stand ihrer Stufen. Eine Stufe, deren Formular hier fehlt, bleibt weg.
    fn charting<'a>(&self, data: &'a Data) -> Vec<ChartStation<'a>> {
        let mut out = Vec::new();
        for station in data.workflow.template.stations.iter().filter(|s| s.kind == "form") {
            let mut stages: Vec<(&StageState, StageSummary)> = stages_of(&data.workflow, &data.stages, station)
                .into_iter()
                .filter_map(|stage| self.form_summary(stage).ok().map(|summary| (stage, summary)))
                .collect();
            stages.sort_by_key(|(stage, _)| stage.config.round);
            if !stages.is_empty() {
                out.push(ChartStation { station, stages });
            }
        }
        out
    }

    fn checklist(
        &self,
        data: &Data,
        charting: &[ChartStation],
        protocol: &Protocol,
        table: &TableInfo,
        n_limitations: i64,
    ) -> Result<Option<Checklist>> {
        let forms = self.form_defs()?;
        let fields = || forms.list.iter().flat_map(|f| f.current().fields.iter());
        let view = self.main_form_view(charting);
        let have = Evidence {
            registered: protocol.registration.is_some(),
            criteria_version: Criteria::from_payload(self.state()?.criteria.as_ref()).version,
            n_searches: self.searches()?.len() as i64,
            selection_started: data.stages.iter().any(|s| s.config.form_id.is_none()),
            has_levels: !data.flow.levels.is_empty(),
            form_published: !forms.list.is_empty(),
            charting_started: charting.iter().any(|c| !is_appraisal(c.station)),
            appraisal_started: charting.iter().any(|c| is_appraisal(c.station)),
            n_appraised: self
                .appraisal_blocks(data)?
                .iter()
                .flat_map(|b| &b.rows)
                .filter(|r| r.status == "done")
                .count() as i64,
            n_advised_exclusions: crate::appraisal::advised_exclusions(&self.appraisal_blocks(data)?).len() as i64,
            analysis_planned: fields().any(|f| !f.analysis.trim().is_empty()),
            n_charted: table.n_charted,
            n_sources: table.n_sources,
            has_choice_fields: fields().any(|f| matches!(f.kind.as_str(), "choice" | "multi_choice")),
            n_limitations,
            overlap_planned: fields().any(|f| f.overlap),
            overlap_ready: view.as_ref().and_then(crate::synthesis::overlap).is_some_and(|o| o.reviews.len() >= 2),
            n_findings: view.as_ref().and_then(crate::synthesis::findings).map_or(0, |r| r.len() as i64),
        };
        Ok(protocol::checklist(&data.workflow, &have))
    }

    /// Tabelle der eingeschlossenen Quellen mit den gültigen Werten aus dem Formular.
    fn table_csv(&self, data: &Data, charting: &[ChartStation]) -> Result<String> {
        let known = &data.workflow.template.source_types;
        let studies = self.studies()?;
        let (fields, rows) = table_rows(data, charting);
        let line = |cells: Vec<String>| cells.iter().map(|c| csv_field(c)).collect::<Vec<_>>().join(",") + "\n";
        let mut head: Vec<String> =
            ["nr", "bundle", "source_type", "authors", "year", "title", "doi", "status"].map(String::from).into();
        head.extend(fields.iter().map(|f| f.label.clone()));
        let mut out = line(head);
        for (number, row) in rows.iter().enumerate() {
            let unit = row.unit;
            let Some(r) = self.store.record(&unit.primary)? else { continue };
            let label = unit.study.and_then(|s| studies.list.get(&s)).map(|s| s.label.clone()).unwrap_or_default();
            let kind = known.iter().find(|k| k.key == unit.source_type).map_or(&unit.source_type, |k| &k.label);
            let mut cells = vec![
                (number + 1).to_string(),
                label,
                i18n::text(kind),
                r.authors,
                r.year.map(|y| y.to_string()).unwrap_or_default(),
                r.title,
                r.doi,
                row.status.to_string(),
            ];
            cells.extend(row.values.iter().cloned());
            cells.resize(8 + fields.len(), String::new());
            out.push_str(&line(cells));
        }
        Ok(out)
    }

    /// Eine Datei des Berichts: `diagram`, `excluded`, `included`, `sources`, `search` oder `methods`.
    pub fn report_file(&self, kind: &str) -> Result<ReportFile> {
        let filename = REPORT_FILES
            .iter()
            .find(|(key, _)| *key == kind)
            .map(|(_, name)| i18n::text(name))
            .ok_or_else(|| invalid(tr!("Diese Datei kennt der Bericht nicht.")))?;
        let data = self.report_data()?;
        let methods = |review: &Review| -> Result<(String, i64)> {
            review.methods_text(&data, &review.charting(&data), &review.protocol()?)
        };
        let content = match kind {
            "diagram" => diagram_svg(&data.flow),
            "excluded" => self.excluded_csv(&data)?,
            "included" => {
                if data.flow.levels.is_empty() {
                    return Err(invalid(tr!("Es gibt noch keine Auswahl, aus der Eingeschlossene hervorgehen.")));
                }
                let mut records = Vec::new();
                for id in &data.included {
                    records.extend(self.store.record(id)?);
                }
                to_ris(&records)
            }
            "sources" => self.sources_csv(&data)?,
            "search" => self.search_appendix()?,
            "table" => self.table_csv(&data, &self.charting(&data))?,
            "deviations" => deviations_markdown(&self.protocol()?),
            "appraisal" | "appraisal_traffic" | "appraisal_domains" => self.appraisal_file(&data, kind)?,
            "overlap" | "overlap_matrix" => {
                let charting = self.charting(&data);
                let overlap = self.main_form_view(&charting).as_ref().and_then(crate::synthesis::overlap);
                let overlap = overlap.filter(|o| o.reviews.len() >= 2).ok_or_else(|| {
                    invalid(tr!("Es gibt noch keine Überschneidung: Dafür braucht es mindestens zwei abgeglichene Reviews mit Primärstudien."))
                })?;
                match kind {
                    "overlap" => overlap.csv(),
                    _ => overlap.svg(),
                }
            }
            "findings" => {
                let charting = self.charting(&data);
                let rows = self.main_form_view(&charting).as_ref().and_then(crate::synthesis::findings);
                let rows = rows
                    .filter(|r| !r.is_empty())
                    .ok_or_else(|| invalid(tr!("Es gibt noch keine abgeglichenen Befunde.")))?;
                crate::synthesis::findings_csv(&rows)
            }
            "timeline" => {
                let charting = self.charting(&data);
                let timeline = self.main_form_view(&charting).as_ref().and_then(crate::synthesis::timeline);
                timeline
                    .filter(|t| !t.points.is_empty())
                    .ok_or_else(|| invalid(tr!("Es gibt noch keine Zeitleiste: Dafür braucht es abgeglichene Quellen und ein Feld mit der Auswertung „Zeitleiste“.")))?
                    .svg()
            }
            "meta_aggregation" => {
                let view = self
                    .meta_aggregation()?
                    .filter(|v| !v.categories.is_empty())
                    .ok_or_else(|| invalid(tr!("Es gibt noch keine Kategorien der Meta-Aggregation.")))?;
                crate::synthesis::meta_csv(&view)
            }
            "retractions" => {
                let view = self.retractions()?;
                if view.checks.is_empty() {
                    return Err(invalid(tr!("Es gibt noch keine Prüfung auf Rückzüge.")));
                }
                crate::retractions::csv(&view)
            }
            "sensitivity" => {
                let stations = sensitivity(&data);
                if stations.is_empty() {
                    return Err(invalid(tr!(
                        "Es gibt noch keine entschiedenen Einträge mit mindestens zwei Stimmen außerhalb verblindeter Stufen."
                    )));
                }
                let mut titles = BTreeMap::new();
                for r in self.store.records_where("", &[])? {
                    let year = r.year.map(|y| y.to_string()).unwrap_or_default();
                    titles.insert(r.id.to_string(), (r.authors.clone(), year, r.title.clone()));
                }
                crate::sensitivity::csv(&stations, &titles)
            }
            "ai_evaluation" => {
                let evaluation = ai_evaluation(&data, &self.charting(&data));
                if evaluation.is_empty() {
                    return Err(invalid(tr!("Es gibt noch keine KI-Vorschläge außerhalb verblindeter Stufen.")));
                }
                evaluation.csv()
            }
            // Langformat der wiederholbaren Abschnitte aus derselben Station wie die Tabelle der Quellen.
            "groups" => {
                let charting = self.charting(&data);
                let main = main_charting(&charting);
                let stage = main.and_then(|c| c.stages.last()).map(|(stage, _)| stage.config.id);
                let stage = stage.ok_or_else(|| invalid(tr!("Es gibt noch keine Formular-Stufe.")))?;
                // Ohne wiederholbaren Abschnitt oder solange die Stufe verblindet ist, gibt es die Datei nicht.
                self.form_file_in(&stage, "long", true).map_err(|e| invalid(e.to_string()))?.content
            }
            "glossary" => {
                let thesaurus = self.thesaurus()?;
                if thesaurus.concepts.is_empty() {
                    return Err(invalid(tr!("Das Begriffsverzeichnis ist leer.")));
                }
                thesaurus.glossary_markdown()
            }
            "checklist" => {
                let charting = self.charting(&data);
                let protocol = self.protocol()?;
                let (fields, rows) = table_rows(&data, &charting);
                let table = TableInfo {
                    n_sources: rows.len() as i64,
                    n_charted: rows.iter().filter(|r| r.status == "done").count() as i64,
                    n_fields: fields.len() as i64,
                    n_sections: crate::forms::sections(&fields).len() as i64,
                };
                let list = self.checklist(&data, &charting, &protocol, &table, methods(self)?.1)?;
                let list = list.ok_or_else(|| invalid(tr!("Die Vorlage dieses Reviews nennt keine Checkliste.")))?;
                protocol::checklist_markdown(&list)
            }
            _ => methods(self)?.0,
        };
        Ok(ReportFile { filename, content })
    }

    fn excluded_csv(&self, data: &Data) -> Result<String> {
        let mut out = String::from("record_id,title,authors,year,journal,doi,station,status,reason_code,reason\n");
        for row in &data.excluded {
            let Some(r) = self.store.record(&row.record_id)? else { continue };
            let fields = [
                r.id.to_string(),
                r.title,
                r.authors,
                r.year.map(|y| y.to_string()).unwrap_or_default(),
                r.journal,
                r.doi,
                row.level.clone(),
                row.status.to_string(),
                row.code.clone(),
                row.reason.clone(),
            ];
            out.push_str(&fields.iter().map(|f| csv_field(f)).collect::<Vec<_>>().join(","));
            out.push('\n');
        }
        Ok(out)
    }

    /// Eingeschlossene Quellen: je Eintrag eine Zeile, Einträge desselben Bündels tragen dieselbe Nummer.
    fn sources_csv(&self, data: &Data) -> Result<String> {
        let known = &data.workflow.template.source_types;
        let studies = self.studies()?;
        let included: BTreeSet<&Uuid> = data.included.iter().collect();
        let mut out =
            String::from("source,bundle,source_type,role,included,record_id,title,authors,year,journal,doi\n");
        for (number, unit) in data.units.iter().enumerate() {
            let label = unit.study.and_then(|s| studies.list.get(&s)).map(|s| s.label.clone()).unwrap_or_default();
            let kind = known.iter().find(|k| k.key == unit.source_type).map_or(&unit.source_type, |k| &k.label);
            for id in &unit.records {
                let Some(r) = self.store.record(id)? else { continue };
                let fields = [
                    (number + 1).to_string(),
                    label.clone(),
                    i18n::text(kind),
                    if *id == unit.primary { "primary" } else { "companion" }.to_string(),
                    if included.contains(id) { "yes" } else { "no" }.to_string(),
                    r.id.to_string(),
                    r.title,
                    r.authors,
                    r.year.map(|y| y.to_string()).unwrap_or_default(),
                    r.journal,
                    r.doi,
                ];
                out.push_str(&fields.iter().map(|f| csv_field(f)).collect::<Vec<_>>().join(","));
                out.push('\n');
            }
        }
        Ok(out)
    }

    /// Einträge, deren Import eine Herkunft nennt, auf die `wanted` zutrifft.
    fn records_of_origin(&self, wanted: fn(&str) -> bool) -> Result<BTreeSet<Uuid>> {
        let batches: Vec<String> =
            self.import_origins()?.into_iter().filter(|(_, o)| wanted(o)).map(|(b, _)| b.to_string()).collect();
        let mut out = BTreeSet::new();
        if batches.is_empty() {
            return Ok(out);
        }
        let mut stmt = self.store.conn().prepare("SELECT id, batch_id FROM record")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (id, batch) = row?;
            if batches.contains(&batch) {
                out.extend(Uuid::parse_str(&id));
            }
        }
        Ok(out)
    }

    // ------------------------------------------------------------ Suchanhang

    /// Suchen mit Suchstring, Datum, Grenzen und Trefferzahlen als Markdown.
    fn search_appendix(&self) -> Result<String> {
        let searches = self.searches()?;
        let summary = self.import_summary()?;
        let mut out = tr!("# Suchanhang\n");
        if searches.is_empty() {
            out.push_str(&tr!("\nEs ist keine Suche festgehalten.\n"));
        }
        for search in &searches {
            let Some(latest) = search.versions.last() else { continue };
            let v = &latest.version;
            let platform = if v.platform.is_empty() { String::new() } else { format!(" ({})", v.platform) };
            out.push_str(&format!("\n## {}{platform}\n\n", v.source));
            out.push_str(&tr!("- Herkunft: {}\n", origin_label(&v.origin)));
            out.push_str(&tr!("- Tag der Suche: {}\n", local_date(&v.searched_on)));
            if !v.limits.is_empty() {
                out.push_str(&tr!("- Grenzen: {}\n", v.limits));
            }
            if let Some(limit) = v.hit_limit {
                out.push_str(&tr!("- Übernommen wurden höchstens die ersten {} Treffer.\n", grouped(limit)));
            }
            if let Some(hits) = v.hits {
                out.push_str(&tr!("- Treffer der gesamten Suche laut Quelle: {}\n", grouped(hits)));
            }
            out.push_str(&tr!(
                "- Importiert: {} (davon {} beim Import als Dublette erkannt)\n",
                grouped(latest.n_records),
                grouped(latest.n_duplicates)
            ));
            for review in &v.peer_reviews {
                out.push_str(&tr!(
                    "- Peer-Review am {}: {}\n",
                    local_date(&review.reviewed_on),
                    one_line(&review.note)
                ));
            }
            out.push_str(&tr!("\nSuchstring (Version {}):\n\n{}\n", v.version, code_block(&v.query)));
            if !v.lines.is_empty() {
                out.push_str(&tr!(
                    "\nTreffer je Zeile der Suche:\n\n| Zeile | Teilstring | Treffer |\n| --- | --- | --- |\n"
                ));
                for (i, line) in v.lines.iter().enumerate() {
                    let label = if line.label.is_empty() { (i + 1).to_string() } else { table_cell(&line.label) };
                    let hits = line.hits.map_or_else(|| "–".to_string(), grouped);
                    out.push_str(&format!("| {label} | {} | {hits} |\n", table_cell(&line.query)));
                }
            }
            let older: Vec<_> = search.versions.iter().rev().skip(1).collect();
            for earlier in older {
                let e = &earlier.version;
                out.push_str(&tr!(
                    "\nVersion {} vom {}, importiert: {}.",
                    e.version,
                    local_date(&e.searched_on),
                    grouped(earlier.n_records)
                ));
                if let Some(next) = search.versions.iter().find(|x| x.version.previous_version == Some(e.version)) {
                    if !next.version.change_note.is_empty() {
                        out.push_str(&tr!(
                            " Geändert zu Version {}: {}",
                            next.version.version,
                            one_line(&next.version.change_note)
                        ));
                    }
                }
                out.push_str(&format!("\n\n{}\n", code_block(&e.query)));
            }
        }
        let loose: Vec<&SourceCount> = summary.sources.iter().filter(|s| s.search_id.is_none()).collect();
        if !loose.is_empty() {
            out.push_str(&tr!("\n## Importe ohne festgehaltene Suche\n\n"));
            for s in loose {
                let source = if s.source.is_empty() { tr!("ohne Angabe") } else { s.source.clone() };
                out.push_str(&tr!(
                    "- {} ({}): {} importiert, davon {} beim Import als Dublette erkannt\n",
                    source,
                    origin_label(&s.origin),
                    s.n_records,
                    s.n_duplicates
                ));
            }
        }
        Ok(out)
    }

    // ------------------------------------------------------------ Methodentext

    /// Methodentext zur Auswahl als Markdown: Regel, Personenzahl, Pilot mit Runden, Übereinstimmung,
    /// Klärung und die Limitation bei abgekürzter Auswahl. Namen stehen nicht darin.
    fn methods_text(&self, data: &Data, charting: &[ChartStation], protocol: &Protocol) -> Result<(String, i64)> {
        let (flow, workflow) = (&data.flow, &data.workflow);
        let records = &flow.records_term;
        let mut out = tr!("# Methoden: Auswahl der {}\n\n", flow.sources_term);
        if workflow.published() {
            out.push_str(&tr!(
                "Der Ablauf folgte der Vorlage „{}“ (Version {}).",
                i18n::text(&workflow.template.name),
                workflow.version
            ));
        } else {
            out.push_str(&tr!("Das Review lief ohne feste Vorlage."));
        }
        if let Some(r) = &protocol.registration {
            let on = local_date(&r.registered_on);
            out.push_str(&match r.identifier.is_empty() {
                true => tr!(" Das Protokoll wurde am {} registriert: {}.", on, r.registry),
                false => tr!(" Das Protokoll wurde am {} registriert: {} ({}).", on, r.registry, r.identifier),
            });
        }
        if let Some(switch) = data.state.ai_switches.last().filter(|s| !s.allowed) {
            let on = local_date(&switch.at[..switch.at.len().min(10)]);
            out.push_str(&tr!(" KI-Vorschläge hat die Leitung für dieses Review am {} abgeschaltet.", on));
        }
        if !flow.complete {
            out.push_str(&tr!(" Stand: Die Auswahl ist noch nicht abgeschlossen; die Zahlen sind vorläufig."));
        }
        out.push_str(&tr!("\n\n## Suche und Dubletten\n\n"));
        let unnamed = tr!("ohne Angabe");
        let mut names: Vec<&str> = Vec::new();
        for s in &flow.sources {
            let name = if s.source.is_empty() { unnamed.as_str() } else { s.source.as_str() };
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let listed = names.join(", ");
        let identified = count(flow.identified - flow.external_duplicates, &flow.record_term, records);
        out.push_str(&match names.len() {
            1 => tr!("Übernommen aus 1 Quelle: {} ({}). ", identified, listed),
            n => tr!("Übernommen aus {} Quellen: {} ({}). ", n, identified, listed),
        });
        if flow.other_identified > 0 {
            out.push_str(&match flow.other_identified {
                1 => tr!("1 davon stammt aus der Zitationssuche oder von anderen Wegen außerhalb von Datenbanken und Registern und durchlief dieselben Schritte als weitere Runde. "),
                n => tr!("Davon stammen {} aus der Zitationssuche oder von anderen Wegen außerhalb von Datenbanken und Registern; sie durchliefen dieselben Schritte als weitere Runde. ", n),
            });
        }
        if flow.external_duplicates > 0 {
            let tools: Vec<String> = flow.external.iter().map(|x| format!("{}: {}", x.tool, x.removed)).collect();
            out.push_str(&tr!(
                "Schon vor dem Import wurden außerhalb der App Dubletten entfernt ({}); mit ihnen wurden {} identifiziert. Diese Zahl ist eine Angabe der Leitung und aus den importierten Daten nicht nachzurechnen. ",
                tools.join(", "),
                count(flow.identified, &flow.record_term, records)
            ));
        }
        out.push_str(&tr!(
            "Beim Import als exakte Dubletten erkannt (gleiche DOI, sonst gleicher Titel und gleiches Jahr; nur wenn Titel, Jahr und erste Seite nicht widersprachen): {}. Mögliche weitere Dubletten wurden paarweise geprüft; davon entfernt: {}. Verbleibend: {}. ",
            flow.exact_duplicates,
            flow.resolved_duplicates,
            count(flow.unique, &flow.record_term, records)
        ));
        out.push_str(&crate::duplicates::methods_text(&self.duplicate_rules()?.0, &self.resolutions()?));
        let searches = self.searches()?;
        out.push_str(&match searches.is_empty() {
            false => tr!("Suchstrings, Datum und Grenzen je Quelle stehen im Suchanhang.\n"),
            true => tr!(
                "Die Suche ist in der App nicht festgehalten; die Quellen sind die Namen der importierten Dateien.\n"
            ),
        });
        for search in searches {
            let (Some(first), Some(last)) = (search.versions.first(), search.versions.last()) else { continue };
            if search.versions.len() > 1 && first.version.searched_on == last.version.searched_on {
                out.push_str(&tr!(
                    "\nDie Suche in {} wurde am {} geändert oder wiederholt (Version {}).\n",
                    last.version.source,
                    local_date(&last.version.searched_on),
                    last.version.version
                ));
            } else if search.versions.len() > 1 {
                out.push_str(&tr!(
                    "\nDie Suche in {} wurde nach dem {} geändert oder wiederholt, zuletzt am {} (Version {}).\n",
                    last.version.source,
                    local_date(&first.version.searched_on),
                    local_date(&last.version.searched_on),
                    last.version.version
                ));
            }
        }

        out.push_str(&thesaurus_text(&self.thesaurus()?));

        let mut limitations: Vec<String> = Vec::new();
        for station in workflow.template.stations.iter().filter(|s| s.kind == "screening") {
            let own = stages_of(workflow, &data.stages, station);
            if own.is_empty() {
                continue;
            }
            let groups: Vec<(String, Vec<&StageState>)> = match station.free_rounds {
                true => own.iter().map(|s| (i18n::text(&s.config.name), vec![*s])).collect(),
                false => vec![(i18n::text(&station.label), own)],
            };
            for (label, group) in groups {
                out.push_str(&format!("\n## {label}\n\n"));
                let level = flow
                    .levels
                    .iter()
                    .find(|l| l.key == station.key || group.first().is_some_and(|s| l.key == s.config.id.to_string()));
                out.push_str(&self.station_text(data, station, &label, &group, level, &mut limitations));
                if !is_sample(station) {
                    let included: BTreeSet<String> = data.included.iter().map(Uuid::to_string).collect();
                    if let Some(s) = crate::sensitivity::station(&station.key, &label, &group, &included) {
                        out.push_str(&sensitivity_text(data, &s));
                    }
                }
                out.push_str(&subsets_text(&group, records));
                out.push_str(&ranking_text(&group, records));
            }
        }

        for chart in charting {
            out.push_str(&format!("\n## {}\n\n", i18n::text(&chart.station.label)));
            out.push_str(&charting_text(data, chart, &mut limitations));
            if is_appraisal(chart.station) && !is_sample(chart.station) {
                let blocks = self.appraisal_blocks(data)?;
                out.push_str(&appraisal_results(&blocks, &flow.sources_term));
                // Ein Gesamturteil „Ausschließen“ schließt in Lamella nichts aus; das muss der Text sagen.
                let advised = crate::appraisal::advised_exclusions(&blocks);
                if !advised.is_empty() {
                    out.push_str(&tr!(
                        "\nBei {} {} lautete das Gesamturteil „Ausschließen“. Die Bewertung entschied hier nicht über den Einschluss: Diese {} blieben eingeschlossen und gingen in Extraktion und Synthese ein.\n",
                        advised.len(),
                        flow.sources_term,
                        flow.sources_term
                    ));
                    limitations.push(tr!(
                        "- {} {} mit dem Gesamturteil „Ausschließen“ blieben eingeschlossen; wie mit ihnen umgegangen wurde, steht nicht im Ablauf.\n",
                        advised.len(),
                        flow.sources_term
                    ));
                }
            }
            let stages: Vec<&StageState> = chart.stages.iter().map(|(stage, _)| *stage).collect();
            out.push_str(&subsets_text(&stages, &flow.sources_term));
            if main_charting(charting).is_some_and(|m| m.station.key == chart.station.key) {
                out.push_str(&synthesis_text(self.main_form_view(charting).as_ref(), &flow.sources_term));
                let view = self.main_form_view(charting);
                if let Some(view) = view.as_ref() {
                    let timeline = crate::synthesis::timeline(view);
                    out.push_str(&crate::synthesis::timeline_text(
                        timeline.as_ref(),
                        &crate::synthesis::distributions(view),
                    ));
                }
                if let Some(rows) = view.as_ref().and_then(crate::synthesis::findings) {
                    let meta = crate::synthesis::meta_view(&self.meta_state()?, &rows, false);
                    out.push_str(&crate::synthesis::meta_text(&meta));
                }
            }
        }

        let asked = workflow.template.stations.iter().any(|s| s.tool.as_deref() == Some("retractions"));
        out.push_str(&crate::retractions::methods_text(&self.retractions()?, asked));

        out.push_str(&crate::timestamp::methods_text(&self.store.events()?));

        let changes = protocol.deviations.iter().filter(|d| d.kind != "gate").map(|d| {
            let note = if d.note.is_empty() { String::new() } else { format!(": {}", one_line(&d.note)) };
            format!("- {}: {}{note}\n", local_date(&d.at[..d.at.len().min(10)]), d.title)
        });
        limitations.extend(changes);
        let overrides: Vec<String> = workflow
            .overrides
            .iter()
            .map(|o| {
                let label = workflow.template.station(&o.station).map_or(o.station.clone(), |s| i18n::text(&s.label));
                tr!("- „{}“ wurde von der Leitung ohne erfülltes Gate freigegeben: {}\n", label, one_line(&o.reason))
            })
            .collect();
        if !limitations.is_empty() || !overrides.is_empty() {
            out.push_str(&tr!("\n## Abweichungen und Limitationen\n\n"));
            for line in limitations.iter().chain(&overrides) {
                out.push_str(line);
            }
        }
        if let Some(n) = flow.included {
            out.push_str(&tr!("\n## Ergebnis\n\n"));
            out.push_str(&match (n, flow.complete) {
                (1, true) => tr!("{} wurde eingeschlossen.\n", count(1, &flow.record_term, records)),
                (1, false) => tr!("{} wurde eingeschlossen (vorläufig).\n", count(1, &flow.record_term, records)),
                (_, true) => tr!("{} {} wurden eingeschlossen.\n", n, records),
                (_, false) => tr!("{} {} wurden eingeschlossen (vorläufig).\n", n, records),
            });
            out.push_str(&ai_result_text(data));
            let other = flow.levels.last().map_or(0, |l| l.other_included);
            if flow.other_identified > 0 {
                out.push_str(&match other {
                    1 => tr!("Davon stammt 1 aus der Zitationssuche oder von anderen Wegen.\n"),
                    _ => tr!("Davon stammen {} aus der Zitationssuche oder von anderen Wegen.\n", other),
                });
            }
            if let Some(sources) = flow.included_sources.filter(|s| *s != n) {
                out.push_str(&tr!(
                    "\nMehrere Veröffentlichungen derselben Studie wurden zu einer {} gebündelt, damit nichts doppelt zählt. Gezählt werden {}.\n",
                    flow.source_term,
                    count(sources, &flow.source_term, &flow.sources_term)
                ));
            }
            if !flow.source_types.is_empty() {
                out.push_str(&tr!("\n{} je Quellenart:\n\n", flow.sources_term));
                for kind in &flow.source_types {
                    out.push_str(&format!("- {}: {}\n", kind.label, kind.n));
                }
            }
        }
        Ok((out, (limitations.len() + overrides.len()) as i64))
    }

    fn station_text(
        &self,
        data: &Data,
        station: &Station,
        label: &str,
        stages: &[&StageState],
        level: Option<&Level>,
        limitations: &mut Vec<String>,
    ) -> String {
        let records = &data.flow.records_term;
        let Some(last) = stages.last() else { return String::new() };
        let config = &last.config;
        let mut out = String::new();
        let pilot = is_sample(station) || config.is_sample();
        if pilot {
            let listed = stages.iter().all(|s| s.config.scope.as_deref() == Some("list"));
            out.push_str(&match (stages.len(), listed) {
                // Im freien Ablauf steht nirgends fest, dass die Stichprobe vor der Auswahl lief.
                (1, false) if station.free_rounds => tr!("Das Team bewertete in 1 Runde eine Zufallsstichprobe. "),
                (1, false) => tr!("Vor der Auswahl bewertete das Team in 1 Runde eine Zufallsstichprobe. "),
                (n, false) => tr!("Vor der Auswahl bewertete das Team in {} Runden eine Zufallsstichprobe. ", n),
                (1, true) => tr!(
                    "Vor der Auswahl bewertete das Team in 1 Runde eine vorgegebene Stichprobe ({}). ",
                    listed_size(config.n_records, config.list_origin.as_deref(), &data.flow.record_term, records)
                ),
                (n, true) => tr!("Vor der Auswahl bewertete das Team in {} Runden vorgegebene Stichproben. ", n),
            });
            match station.gate.iter().find(|g| g.check == "agreement_min") {
                Some(g) if g.metric() == "percent" && g.bound.is_none() => out.push_str(&tr!(
                    "Für den Übergang waren mindestens {} Übereinstimmung verlangt. ",
                    percent(g.percent.unwrap_or(100))
                )),
                Some(g) => {
                    out.push_str(&tr!("Für den Übergang war verlangt: {}. ", g.requirement()));
                    // Der erreichte Wert der verlangten Maßzahl; die Prozentwerte unten nennen ihn nicht.
                    let reached = stages.iter().rev().find_map(|s| {
                        let result = data.workflow.gates.get(&s.config.id)?;
                        result.checks.iter().find(|c| c.check == "agreement_min").map(|c| (result.passed, c.clone()))
                    });
                    if let Some((passed, c)) = reached {
                        out.push_str(&gate_reached_text(&c, passed));
                    }
                }
                None => {}
            }
        }

        // Regel der Auswahl
        let sources = &data.flow.sources_term;
        match config.decision_rule.as_str() {
            "single_verified" if config.verify.as_ref().is_some_and(|v| v.scope == "list") => {
                let n = config.verify.as_ref().map_or(0, |v| v.records.len()) as i64;
                let origin = config.verify.as_ref().map(|v| v.origin.as_str());
                out.push_str(&tr!(
                    "Eine Person bewertete jeden Eintrag; eine zweite Person bewertete eine vorgegebene Stichprobe ({}) ebenfalls. ",
                    listed_size(n, origin, &data.flow.record_term, records)
                ));
                limitations.push(tr!(
                    "- In „{}“ bewertete nur eine Person jeden Eintrag; eine zweite bewertete eine vorgegebene Stichprobe ({}). Das weicht von zwei unabhängigen Stimmen je Eintrag ab; einzelne passende {} können dadurch fehlen.\n",
                    label,
                    count(n, &data.flow.record_term, records),
                    sources
                ));
            }
            "single_verified" => match config.verify.as_ref().filter(|v| v.scope == "sample").and_then(|v| v.percent) {
                Some(p) => {
                    out.push_str(&tr!(
                            "Eine Person bewertete jeden Eintrag; eine zweite Person prüfte eine Zufallsstichprobe von {} der Ausschlüsse. ",
                            percent(p)
                        ));
                    limitations.push(tr!(
                            "- In „{}“ bewertete nur eine Person jeden Eintrag; eine zweite prüfte eine Zufallsstichprobe von {} der Ausschlüsse. Einschlüsse wurden nicht doppelt bewertet. Das weicht von zwei unabhängigen Stimmen je Eintrag ab; einzelne passende {} können dadurch fehlen.\n",
                            label,
                            percent(p),
                            sources
                        ));
                }
                None => {
                    out.push_str(&tr!(
                        "Eine Person bewertete jeden Eintrag; eine zweite Person prüfte alle Ausschlüsse. "
                    ));
                    limitations.push(tr!(
                            "- In „{}“ bewertete nur eine Person jeden Eintrag; eine zweite prüfte alle Ausschlüsse. Einschlüsse wurden nicht doppelt bewertet. Das weicht von zwei unabhängigen Stimmen je Eintrag ab; einzelne passende {} können dadurch fehlen.\n",
                            label,
                            sources
                        ));
                }
            },
            rule => {
                let n = config.min_reviewers.max(if rule == "liberal" { 2 } else { 1 });
                out.push_str(&match (n, config.blind) {
                    (1, _) => tr!("Jeder Eintrag wurde von einer Person bewertet. "),
                    // Sichtbare Stimmen und „ein Einschluss genügt“: Was eingeschlossen war, sah niemand mehr.
                    (n, false) if rule == "liberal" => tr!(
                        "Jeder Eintrag wurde bewertet, bis eine Person ihn einschloss oder {} Personen ihn ausschlossen; die Stimmen waren gegenseitig sichtbar. ",
                        n
                    ),
                    (n, true) => tr!(
                        "Jeder Eintrag wurde von mindestens {} Personen unabhängig bewertet; die Stimmen der anderen waren bis zum Entblinden nicht sichtbar. ",
                        n
                    ),
                    (n, false) => tr!(
                        "Jeder Eintrag wurde von mindestens {} Personen bewertet; die Stimmen waren gegenseitig sichtbar. ",
                        n
                    ),
                });
                match (rule, n) {
                    ("liberal", _) => out.push_str(&tr!(
                        "Ein Eintrag kam weiter, sobald eine Person ihn einschloss; ausgeschlossen wurde nur einstimmig. "
                    )),
                    (_, 1) => {}
                    _ => out.push_str(&tr!("Entschieden war ein Eintrag bei übereinstimmenden Stimmen. ")),
                }
                if n == 1 {
                    limitations.push(tr!(
                        "- In „{}“ bewertete nur eine Person jeden Eintrag, ohne Prüfung durch eine zweite. Einzelne passende {} können dadurch fehlen.\n",
                        label,
                        sources
                    ));
                }
                if !config.blind && n > 1 {
                    limitations.push(tr!("- In „{}“ waren die Stimmen nicht verblindet.\n", label));
                }
            }
        }
        out.push_str(&match config.maybe_as.as_deref() {
            Some("include") => tr!("„Vielleicht“ zählte als Einschluss. "),
            Some("exclude") => tr!("„Vielleicht“ zählte als Ausschluss. "),
            _ => tr!("„Vielleicht“ blieb eine eigene Antwort und musste geklärt werden. "),
        });
        // Auch bei „eine Stimme mit Prüfung“ gibt es Abweichungen: zwischen erster und zweiter Stimme.
        if config.min_reviewers.max(1) > 1
            || matches!(config.decision_rule.as_str(), "liberal" | "single_verified")
            || stages.iter().any(|s| !s.consensus.is_empty())
        {
            out.push_str(&match config.conflict_rule.as_str() {
                "third_person" => {
                    tr!("Abweichungen entschied eine dritte Person, die den Eintrag nicht selbst bewertet hatte. ")
                }
                "discussion_third" => tr!(
                    "Abweichungen wurden im Gespräch geklärt; ohne Einigung entschied eine dritte Person, die den Eintrag nicht selbst bewertet hatte. "
                ),
                _ => tr!("Abweichungen wurden im Gespräch geklärt. "),
            });
        }
        if config.reason_required {
            out.push_str(&tr!(
                "Jeder Ausschluss trägt genau einen Hauptgrund aus den Ausschlusskriterien. Nannten die Stimmen verschiedene Gründe und gab es keine Klärung, zählt der Grund, der in den Kriterien zuerst steht. "
            ));
            let differ: usize = stages
                .iter()
                .filter(|s| !s.blind_active())
                .map(|s| {
                    s.final_decisions()
                        .iter()
                        .filter(|(id, d)| d.decision.as_deref() == Some("exclude") && s.reasons_differ(id))
                        .count()
                })
                .sum();
            out.push_str(&match differ {
                0 => String::new(),
                1 => tr!("Das betraf 1 Ausschluss. "),
                n => tr!("Das betraf {} Ausschlüsse. ", n),
            });
        }
        if let Some(roles) = config.roles.as_ref().filter(|_| config.decision_rule == "single_verified") {
            out.push_str(&tr!(
                "Die erste Stimme gaben festgelegte Personen ({}), die zweite andere festgelegte Personen ({}). ",
                roles.first.len(),
                roles.second.len()
            ));
        }
        if !config.ai_second_vote && stages.iter().any(|s| !s.ai_screenings.is_empty()) {
            out.push_str(&tr!("Ein KI-Screening löste in dieser Runde keine zweite Stimme aus. "));
        }
        for stage in stages {
            for change in &stage.rule_changes {
                let fields: Vec<String> = change.fields.iter().map(|f| rule_label(f)).collect();
                out.push_str(&tr!(
                    "Am {} wurden die Regeln der laufenden Runde geändert ({}): {}. ",
                    change.at.chars().take(10).collect::<String>(),
                    fields.join(", "),
                    change.reason.trim_end_matches('.')
                ));
            }
        }
        if let Some(version) = config.criteria_version.as_deref().filter(|v| !v.is_empty()) {
            out.push_str(&tr!("Es galten die Kriterien in Version {}. ", version));
        }
        out.push('\n');

        // Zahlen je Runde
        for stage in stages {
            let c = &stage.config;
            out.push_str(&round_head(stages.len(), c.round, &count(c.n_records, &data.flow.record_term, records)));
            if stage.blind_active() {
                out.push_str(&tr!("; die Stufe ist noch verblindet, Zahlen folgen nach dem Entblinden.\n"));
                continue;
            }
            let people: BTreeSet<Uuid> = stage.votes.keys().map(|(_, actor)| *actor).collect();
            out.push_str(&people_text(people.len() as i64));
            out.push_str(&agreement_text(stage, records));
            if c.carried > 0 {
                out.push_str(&tr!("{} davon blieben in einer früheren Runde ohne Entscheidung. ", c.carried));
            }
            out.push_str(&imported_text(stage));
            out.push_str(&extensions_text(stage, &data.flow.record_term, records));
            out.push_str(&extra_votes_text(stage, &data.flow.record_term, records));
            if !stage.consensus.is_empty() {
                out.push_str(&match stage.consensus.len() {
                    1 => tr!("Über 1 Eintrag wurde in der Klärung entschieden. "),
                    n => tr!("Über {} {} wurde in der Klärung entschieden. ", n, records),
                });
                let lead = stage.consensus.values().filter(|c| c.method == "lead").count();
                if stage.config.conflict_rule == "discussion_third" {
                    let third = stage.consensus.values().filter(|c| c.method == "third_person").count();
                    out.push_str(&tr!(
                        "Davon im Gespräch: {}, durch eine dritte Person: {}. ",
                        stage.consensus.len() - third - lead,
                        third
                    ));
                }
                if lead > 0 {
                    out.push_str(&tr!("Über {} davon entschied die Leitung direkt, jeweils mit Begründung. ", lead));
                }
            }
            if !stage.closed {
                out.push_str(&tr!("Die Stufe ist noch offen. "));
            }
            out.push('\n');
        }

        out.push_str(&ai_text(data, label, stages, limitations));
        out.push_str(&ai_screening_text(stages, &data.flow.record_term, records));

        if let Some(level) = level {
            out.push('\n');
            if let Some(r) = &level.retrieval {
                out.push_str(&match r.sought {
                    1 => tr!("Für 1 Eintrag wurde der Volltext gesucht"),
                    n => tr!("Für {} {} wurde der Volltext gesucht", n, records),
                });
                out.push_str(&match r.unavailable {
                    1 => tr!("; 1 war nicht beschaffbar"),
                    n => tr!("; {} waren nicht beschaffbar", n),
                });
                if r.open + r.waiting > 0 {
                    out.push_str(&tr!(", bei {} läuft die Beschaffung oder Prüfung noch", r.open + r.waiting));
                }
                out.push_str(". ");
            }
            // Offene Einträge sind zugeteilt, aber nicht entschieden; „geprüft“ hieße hier zu viel.
            if level.open + level.unscreened > 0 {
                out.push_str(&tr!(
                    "Zugeteilt: {}, davon entschieden: {} (eingeschlossen: {}, ausgeschlossen: {})",
                    level.assessed,
                    level.included + level.excluded,
                    level.included,
                    level.excluded
                ));
                if level.open > 0 {
                    out.push_str(&tr!(", noch offen: {}", level.open));
                }
                if level.unscreened > 0 {
                    out.push_str(&tr!(", nicht gesichtet: {}", level.unscreened));
                }
            } else {
                out.push_str(&tr!(
                    "Geprüft: {}, eingeschlossen: {}, ausgeschlossen: {}",
                    level.assessed,
                    level.included,
                    level.excluded
                ));
            }
            out.push_str(".\n");
            if level.unscreened > 0 {
                out.push_str(&stop_text(stages, records));
                limitations.push(tr!(
                    "- In „{}“ endete die Sichtung vor dem letzten Eintrag; {} blieben ungesichtet. Passende {} können darunter sein; wie viele, schätzt der Test fürs Aufhören.\n",
                    label,
                    count(level.unscreened, &data.flow.record_term, records),
                    records
                ));
            }
            if level.fulltext && level.excluded > 0 {
                out.push_str(&tr!("\nAusschlussgründe:\n\n"));
                for reason in &level.reasons {
                    out.push_str(&format!("- {}: {}\n", reason_label(reason), reason.n));
                }
            }
        }
        out
    }
}

/// Zehntausendstel als Dezimalzahl mit zwei Stellen: 8000 → „0,80“.
fn x10000(v: i64) -> String {
    let v = (v as f64 / 100.0).round() as i64;
    let sign = if v < 0 { "-" } else { "" };
    format!("{sign}{},{:02}", v.abs() / 100, v.abs() % 100)
}

/// Was eine Runde bei der verlangten Maßzahl erreichte, in einem Satz.
fn gate_reached_text(c: &crate::workflow::CheckResult, passed: bool) -> String {
    let Some(metric) = c.metric.as_deref().filter(|m| *m != "percent") else { return String::new() };
    let name = crate::workflow::metric_name(metric);
    let value = match (c.bound.as_deref(), c.ci_low_x10000, c.value_x10000) {
        (Some("lower"), Some(low), Some(v)) => {
            tr!("untere Grenze des 95-%-Intervalls {} ({} {})", x10000(low), name, x10000(v))
        }
        (_, _, Some(v)) => format!("{name} {}", x10000(v)),
        _ => return tr!("Die Maßzahl ließ sich nicht bestimmen; das Gate war nicht erfüllt. "),
    };
    match passed {
        true => tr!("Erreicht: {}; das Gate war erfüllt. ", value),
        false => tr!("Erreicht: {}; das Gate war nicht erfüllt. ", value),
    }
}

/// Das beendete Sichten einer Ebene: wann, warum und wie weit der Test fürs Aufhören war.
fn stop_text(stages: &[&StageState], records: &str) -> String {
    let mut out = String::new();
    for stage in stages {
        let Some(stop) = &stage.stop else { continue };
        out.push('\n');
        out.push_str(&tr!(
            "Die Leitung beendete die Sichtung am {}, bevor alle {} gesichtet waren: {} von {} entschieden, davon {} eingeschlossen. Begründung: „{}“. ",
            local_date(&stop.at[..stop.at.len().min(10)]),
            records,
            stop.n_seen,
            stop.n_total,
            stop.n_included,
            stop.reason
        ));
        out.push_str(&match stop.recall_at_least {
            Some(r) => tr!(
                "Nach dem Test fürs Aufhören (Callaghan und Müller-Hansen 2020, Ziel 95 %, α = 5 %) waren zu diesem Zeitpunkt mit 95 % Konfidenz mindestens {} % der relevanten Einträge gefunden.",
                r
            ),
            None => tr!(
                "Der Test fürs Aufhören (Callaghan und Müller-Hansen 2020) konnte zu diesem Zeitpunkt nicht einmal 50 % der relevanten Einträge mit 95 % Konfidenz bestätigen."
            ),
        });
        out.push('\n');
    }
    out
}

/// Name einer Regel im Methodentext.
fn rule_label(field: &str) -> String {
    match field {
        "decision_rule" => tr!("Auswahlregel"),
        "min_reviewers" => tr!("Stimmen je Eintrag"),
        "maybe_as" => tr!("Maybe-Regel"),
        "conflict_rule" => tr!("Klärung"),
        "verify" => tr!("Prüfmenge"),
        "ai_second_vote" => tr!("zweite Stimme nach KI-Screening"),
        "roles" => tr!("Rollen"),
        other => other.to_string(),
    }
}

/// Ob ein Eintrag über ein KI-Screening hinzukam, auch über Runden hinweg: In einer Runde löste nur
/// die KI die zweite Stimme aus, und in dieser oder einer späteren Runde folgte auf den Ausschluss der
/// ersten Stimme ein Einschluss.
fn ai_added(stages: &[&StageState], record: &str) -> bool {
    stages.iter().any(|s| s.ai_confirmed(record))
        || (stages.iter().any(|s| s.ai_triggered(record))
            && stages.iter().any(|s| {
                let votes = s.ordered_votes(record);
                votes.first().is_some_and(|v| v.decision == "exclude")
                    && votes.iter().skip(1).any(|v| v.decision == "include")
            }))
}

/// Ergebnis eines KI-Screenings außerhalb der App, gemessen an den am Ende Eingeschlossenen: wie
/// viele davon es einschloss (Sensitivität) und wie viele nur über es hinzukamen.
fn ai_result_text(data: &Data) -> String {
    let screenings: Vec<&StageState> =
        data.stages.iter().filter(|s| !s.ai_screenings.is_empty() && !s.blind_active()).collect();
    if screenings.is_empty() || data.included.is_empty() {
        return String::new();
    }
    let screened: Vec<String> = data
        .included
        .iter()
        .map(|id| id.to_string())
        .filter(|id| screenings.iter().any(|s| s.ai_screenings.values().any(|x| x.decisions.contains_key(id))))
        .collect();
    let hit = screened.iter().filter(|id| screenings.iter().any(|s| s.ai_includes(id))).count();
    let mut out = tr!(
        "Von den eingeschlossenen Einträgen, die das Sprachmodell bewertet hatte, schloss es {} von {} ein (Sensitivität {}). ",
        hit,
        screened.len(),
        match screened.len() {
            0 => "–".to_string(),
            n => percent(decimal(100.0 * hit as f64 / n as f64, 1)),
        }
    );
    out.push_str(&tr!("Nur über das Sprachmodell kamen davon {} hinzu.\n", data.flow.ai_only));
    out
}

/// Was der Methodentext über ein KI-Screening außerhalb der App sagt: Modell, Prompt, Läufe und
/// Regel, wie viele Einträge die KI einschloss und wie viele davon eine zweite Person bewertete.
/// Nichts für eine verblindete Stufe.
fn ai_screening_text(stages: &[&StageState], one: &str, records: &str) -> String {
    let mut out = String::new();
    for stage in stages.iter().filter(|s| !s.blind_active()) {
        for s in stage.ai_screenings.values() {
            let rule = match s.rule.as_str() {
                "all" => tr!("wenn alle Läufe ihn einschlossen"),
                "majority" => tr!("wenn die Mehrheit der Läufe ihn einschloss"),
                _ => tr!("wenn mindestens ein Lauf ihn einschloss"),
            };
            let prompt = match s.prompt.is_empty() {
                true => String::new(),
                false => tr!(", Prompt {}", s.prompt),
            };
            out.push_str(&tr!(
                "Zusätzlich bewertete ein Sprachmodell außerhalb der App ({}{}) {} {} in {} Läufen; ein Eintrag galt als eingeschlossen, {}. ",
                s.model,
                prompt,
                s.decisions.len(),
                records,
                s.runs,
                rule
            ));
            let included: Vec<&String> = s.decisions.iter().filter(|(_, d)| *d == "include").map(|(r, _)| r).collect();
            // Zweite Stimme zu einem Eintrag, den die KI einschloss und den erste Stimme ausschloss.
            let checked = included
                .iter()
                .filter(|r| {
                    let votes: Vec<&VoteInfo> =
                        stage.votes.iter().filter(|((rec, _), _)| rec == **r).map(|(_, v)| v).collect();
                    votes.len() > 1 || stage.consensus.contains_key(**r)
                })
                .count();
            out.push_str(&tr!(
                "Es schloss {} {} ein. Das Sprachmodell konnte nur hinzufügen: Schloss es ein, was die erste Stimme ausschloss, entschied eine zweite Person; seine Ergebnisse zählten nie als Stimme. Zu {} der von ihm eingeschlossenen {} liegt eine zweite Stimme oder eine Klärung vor. ",
                included.len(),
                records,
                checked,
                records
            ));
            // Nur über die KI zur zweiten Stimme gekommen, und was die zweite Person daraus machte.
            let triggered: Vec<&String> = included.iter().copied().filter(|r| stage.ai_triggered(r)).collect();
            if !triggered.is_empty() {
                let confirmed = triggered.iter().filter(|r| stage.ai_confirmed(r)).count();
                let decided =
                    triggered.iter().filter(|r| stage.votes.keys().filter(|(rec, _)| rec == **r).count() > 1).count();
                out.push_str(&tr!(
                    "Nur über das Sprachmodell kamen {} zu einer zweiten Stimme; zu {} liegt sie vor, {} davon schloss die zweite Person ein. Ein solcher Eintrag galt erst als eingeschlossen, wenn die zweite Person ihn einschloss und die Klärung es bestätigte. ",
                    count(triggered.len() as i64, one, records),
                    decided,
                    confirmed
                ));
            }
        }
    }
    out
}

/// Wie die Prüfmenge erweitert wurde: je Erweiterung Größe, wie sie bestimmt wurde, und zu wie
/// vielen Einträgen die zweite Stimme schon vorliegt.
fn extensions_text(stage: &StageState, one: &str, records: &str) -> String {
    let mut out = String::new();
    for x in stage.extensions.values() {
        let filter = match x.decision.as_deref() {
            Some("exclude") => tr!(" mit Ausschluss durch die erste Stimme"),
            Some("include") => tr!(" mit Einschluss durch die erste Stimme"),
            Some("maybe") => tr!(" mit „Vielleicht“ durch die erste Stimme"),
            _ => String::new(),
        };
        let seed = x.seed.map(|s| tr!(", Seed {}", s)).unwrap_or_default();
        let mut how = match (x.source.as_str(), x.percent, x.count) {
            ("random", Some(p), _) => {
                tr!("zufällig {} der Stufe aus den noch nicht geprüften Einträgen{}{}", percent(p), filter, seed)
            }
            ("random", None, Some(n)) => tr!("zufällig {} aus den noch nicht geprüften Einträgen{}{}", n, filter, seed),
            ("all", _, _) => tr!("alle noch nicht geprüften Einträge{}", filter),
            _ => tr!("vorgegebene Liste"),
        };
        for extra in [&x.origin, &x.note] {
            if !extra.is_empty() {
                how.push_str("; ");
                how.push_str(extra);
            }
        }
        let done = x.records.iter().filter(|r| stage.votes.keys().filter(|(rec, _)| rec == *r).count() > 1).count();
        out.push_str(&tr!(
            "Die Prüfmenge wurde um {} erweitert ({}); zweite Stimmen liegen zu {} davon vor. ",
            count(x.records.len() as i64, one, records),
            how,
            done
        ));
    }
    out
}

/// Bei „eine Stimme mit Prüfung“: zu wie vielen Einträgen eine zweite Stimme vorliegt, obwohl
/// weder die Prüfmenge noch ein KI-Screening sie verlangte, etwa weil die zweite Person aus Versehen
/// auch außerhalb ihrer Stichprobe bewertet hat. Diese Stimmen zählen wie jede andere.
fn extra_votes_text(stage: &StageState, one: &str, records: &str) -> String {
    if stage.config.decision_rule != "single_verified" {
        return String::new();
    }
    let mut by_record: BTreeMap<&str, Vec<&VoteInfo>> = BTreeMap::new();
    for ((record, _), vote) in &stage.votes {
        by_record.entry(record.as_str()).or_default().push(vote);
    }
    let excluded = |v: &VoteInfo| {
        v.decision == "exclude" || (v.decision == "maybe" && stage.config.maybe_as.as_deref() == Some("exclude"))
    };
    // Gezählt wird jede zweite Stimme, die die Prüfmenge nicht verlangte; auch solche, zu denen ein
    // KI-Screening Anlass gab, denn welche Stimme die erste war, steht in keiner Reihenfolge fest.
    let extra = by_record
        .iter()
        .filter(|(record, votes)| {
            let wanted = match &stage.config.verify {
                Some(v) => v.wants_second(record, votes.iter().any(|v| excluded(v))),
                None => votes.iter().any(|v| excluded(v)),
            };
            votes.len() > 1 && !wanted && !stage.extended(record)
        })
        .count() as i64;
    match extra {
        0 => String::new(),
        n => tr!(
            "Außerhalb der Prüfmenge liegen weitere zweite Stimmen vor ({}); sie zählen wie jede Stimme. ",
            count(n, one, records)
        ),
    }
}

/// Wie viele Stimmen einer Runde aus Dateien anderer Programme übernommen wurden, und aus welchem
/// Zeitraum die Entscheidungen stammen. Ohne übernommene Stimmen steht nichts da.
fn imported_text(stage: &StageState) -> String {
    let imported: Vec<&VoteInfo> = stage.votes.values().filter(|v| v.imported_from.is_some()).collect();
    if imported.is_empty() {
        return String::new();
    }
    let people: BTreeSet<Uuid> =
        stage.votes.iter().filter(|(_, v)| v.imported_from.is_some()).map(|((_, a), _)| *a).collect();
    let days: BTreeSet<&str> = imported.iter().filter_map(|v| v.decided_on.as_deref()).collect();
    let mut out = match (imported.len(), people.len()) {
        (1, _) => tr!("1 Stimme wurde aus der Datei eines anderen Programms übernommen"),
        (n, 1) => tr!("{} Stimmen von 1 Person wurden aus Dateien anderer Programme übernommen", n),
        (n, p) => tr!("{} Stimmen von {} Personen wurden aus Dateien anderer Programme übernommen", n, p),
    };
    match (days.first(), days.last()) {
        (Some(first), Some(last)) if first == last => out.push_str(&tr!(" (entschieden am {})", first)),
        (Some(first), Some(last)) => out.push_str(&tr!(" (entschieden vom {} bis {})", first, last)),
        _ => {}
    }
    out.push_str(". ");
    out
}

/// Was der Methodentext über die Aufteilung in Teilmengen sagt: Regel, Zahl der Teile, Seed und wie
/// viele Personen daran gearbeitet haben. Ohne Aufteilung steht nichts da.
fn subsets_text(stages: &[&StageState], units: &str) -> String {
    let mut out = String::new();
    for stage in stages {
        let Some(split) = &stage.subsets else { continue };
        let people: BTreeSet<&Uuid> = (1..=split.n).flat_map(|k| split.members(k)).collect();
        let how = match split.rule.as_str() {
            "random" => tr!(
                "zufällig in {} gleich große Teilmengen geteilt (die nach ID sortierten {} mit ChaCha8 gemischt, Seed {}, und der Reihe nach verteilt)",
                split.n,
                units,
                split.seed.unwrap_or(0)
            ),
            "title" => tr!("nach dem Titel sortiert und in {} gleich große Teilmengen geteilt", split.n),
            "author" => tr!("nach den Autorinnen und Autoren sortiert und in {} gleich große Teilmengen geteilt", split.n),
            "year" => tr!("nach dem Jahr sortiert und in {} gleich große Teilmengen geteilt", split.n),
            _ => tr!("in der Reihenfolge der Stufe in {} gleich große Teilmengen geteilt", split.n),
        };
        let who = match people.len() {
            0 => tr!("Die Teilmengen sind noch niemandem zugeordnet."),
            1 => tr!("Die Teilmengen bearbeitete 1 Person."),
            // „Nur ihre Teilmengen“ trifft nur zu, wenn niemand in allen steht.
            n if people.iter().all(|p| (1..=split.n).all(|k| split.members(k).contains(p))) => {
                tr!("Die Teilmengen bearbeiteten {} Personen; jede war allen Teilmengen zugeordnet.", n)
            }
            n => tr!(
                "Die Teilmengen bearbeiteten {} Personen; jeder wurden nur die Einträge ihrer Teilmengen angeboten.",
                n
            ),
        };
        out.push_str(&match stages.len() {
            1 => tr!("\nDie {} wurden {}. {}\n", units, how, who),
            // Alle Stufen der Gruppe gehören zu einer Station; die Runde unterscheidet sie in jeder Sprache.
            _ => tr!("\nRunde {}: Die {} wurden {}. {}\n", stage.config.round, units, how, who),
        });
    }
    out
}

/// Absatz zur Relevanzsortierung einer Screening-Station: Verfahren mit seinen Werten, Seed, woraus gelernt
/// wurde und dass sie nichts ausschloss. Ohne eingeschaltete Sortierung steht nichts da.
fn ranking_text(stages: &[&StageState], units: &str) -> String {
    let mut out = String::new();
    for stage in stages {
        let on: Vec<&crate::projection::RankingSetting> = stage.ranking.iter().filter(|r| r.method != "off").collect();
        let Some(first) = on.first() else { continue };
        let round = match stages.len() {
            1 => String::new(),
            _ => tr!("Runde {}: ", stage.config.round),
        };
        let seeds: BTreeSet<i64> = on.iter().map(|r| r.seed).collect();
        let seeds = seeds.iter().map(i64::to_string).collect::<Vec<_>>().join(", ");
        let mut methods: Vec<(&str, i64, Option<&str>)> = Vec::new();
        for r in &on {
            let m = (r.method.as_str(), r.version, r.model.as_deref());
            if !methods.contains(&m) {
                methods.push(m);
            }
        }
        let methods: Vec<String> = methods
            .into_iter()
            .map(|(method, version, model)| match method {
                "semantic" => tr!(
                    "Verfahren „semantisch“ Version {}, wie ASReview ELAS h5: TF-IDF aus Wörtern und Wortpaaren und daneben Bedeutungsvektoren des Modells „{}“ mit Gewicht 0,747, beide L2-normiert, lineare SVM mit quadriertem Hinge-Verlust, C = 0,0129, Gewichtung der Einschlüsse 4,578; die Vektoren berechnete jede Person über ihren eigenen KI-Zugang, bis dahin sortierte die Liste wie im Verfahren „klassisch“ Version 2",
                    version,
                    model.unwrap_or("")
                ),
                "prior" if version >= 2 => tr!("Verfahren „KI-Vorwissen“ Version {}: wie „klassisch“ Version 2, dazu bewertete eine KI jeden Eintrag einmal nach Titel, Abstract und Kriterien auf einer Skala von 0 bis 19; bis zum ersten Einschluss ordnete diese Bewertung die Liste, bis zum ersten Ausschluss galten die am niedrigsten bewerteten Einträge als vorläufige Ausschlüsse, danach war sie eine weitere Spalte der SVM mit Gewicht 0,5, solange sie die bisherigen Entscheidungen mit einer AUC von mindestens 0,70 trennte und es mindestens zwei Ein- und zwei Ausschlüsse gab, sonst lernte die Sortierung nur aus den Entscheidungen", version),
                "prior" => tr!(
                    "Verfahren „KI-Vorwissen“ Version {}: wie „klassisch“ Version 2, dazu bewertete eine KI jeden Eintrag einmal nach Titel, Abstract und Kriterien auf einer Skala von 0 bis 19; bis zum ersten Einschluss ordnete diese Bewertung die Liste, bis zum ersten Ausschluss galten die am niedrigsten bewerteten Einträge als vorläufige Ausschlüsse, danach lernte die Sortierung nur aus den Entscheidungen",
                    version
                ),
                _ if version == 1 => tr!(
                    "Verfahren „klassisch“ Version {}, wie ASReview ELAS u4: TF-IDF aus Wörtern und Wortpaaren, lineare SVM mit quadriertem Hinge-Verlust, C = 0,11, Gewichtung der Einschlüsse 9,8",
                    version
                ),
                _ => tr!(
                    "Verfahren „klassisch“ Version {}, wie ASReview ELAS u5: TF-IDF aus Wörtern und Wortpaaren, lineare SVM mit quadriertem Hinge-Verlust, C = 0,024, Gewichtung der Einschlüsse 9,242",
                    version
                ),
            })
            .collect();
        out.push_str(&tr!(
            "\n{}Die {} wurden ab {} nach Relevanz sortiert angeboten (aktives Lernen in Lamella; {}; nach jeder Entscheidung neu berechnet; vor dem ersten Ein- und Ausschluss BM25 über die Schlagwörter für den Einschluss samt Synonymen und Unterbegriffen; Seed {}).",
            round,
            units,
            local_date(&first.at[..first.at.len().min(10)]),
            methods.join(tr!("; später ").as_str()),
            seeds
        ));
        out.push(' ');
        out.push_str(&match stage.config.blind {
            true => tr!(
                "Solange die Runde verblindet war, lernte die Sortierung jeder Person nur aus deren eigenen Stimmen."
            ),
            false => tr!("Die Sortierung lernte aus den eigenen Stimmen und den Entscheidungen der Runde."),
        });
        if !stage.prior_runs.is_empty() {
            let mut models: Vec<&str> = Vec::new();
            for run in &stage.prior_runs {
                if !models.contains(&run.model.as_str()) {
                    models.push(run.model.as_str());
                }
            }
            let prompts: BTreeSet<&str> = stage.prior_runs.iter().map(|r| r.prompt_sha256.as_str()).collect();
            out.push(' ');
            out.push_str(&tr!(
                "Bewertet hat die KI {} von {} Einträgen (Modell {}, Prüfsumme des Prompts ohne den Eintrag {}). Die Bewertungen stehen im Log; sie zählten nie als Stimme.",
                stage.prior.len(),
                stage.config.n_records,
                models.join(", "),
                prompts.into_iter().map(|p| &p[..p.len().min(12)]).collect::<Vec<_>>().join(", ")
            ));
        }
        if let Some(off) = stage.ranking.iter().rfind(|r| r.method == "off").filter(|r| r.at > first.at) {
            out.push(' ');
            out.push_str(&tr!("Ab {} war sie ausgeschaltet.", local_date(&off.at[..off.at.len().min(10)])));
        }
        out.push(' ');
        out.push_str(&tr!("Sie bestimmte nur die Reihenfolge; ausgeschlossen hat sie nichts."));
        out.push('\n');
    }
    out
}

/// Was der Methodentext über KI-Vorschläge einer Station sagt. Verblindete Stufen bleiben außen vor;
/// ohne Vorschlag steht nichts da.
/// Absatz zum Begriffsverzeichnis: wie viele Begriffe, aus welchen Thesauri, wozu sie dienten.
fn thesaurus_text(thesaurus: &Thesaurus) -> String {
    if thesaurus.concepts.is_empty() {
        return String::new();
    }
    let mut out = tr!("\n## Begriffe\n\n");
    let on = local_date(&thesaurus.changed_at[..thesaurus.changed_at.len().min(10)]);
    out.push_str(&match thesaurus.concepts.len() {
        1 => tr!("Ein Begriffsverzeichnis mit 1 Begriff (Stand {}) hielt fest, wie das Team zentrale Begriffe verstand; es steht im Glossar. ", on),
        n => tr!("Ein Begriffsverzeichnis mit {} Begriffen (Stand {}) hielt fest, wie das Team zentrale Begriffe verstand; es steht im Glossar. ", n, on),
    });
    let sources: Vec<String> = thesaurus
        .vocabularies()
        .into_iter()
        .map(|(name, editions, n)| match editions.is_empty() {
            true => format!("{name}: {n}"),
            false => format!("{name} {}: {n}", editions.join(", ")),
        })
        .collect();
    if !sources.is_empty() {
        out.push_str(&tr!("Übernommen aus Thesauri: {}. ", sources.join("; ")));
    }
    out.push_str(&tr!(
        "Im Screening hob die App die Schlagwörter der Kriterien samt Synonymen und Unterbegriffen in Titel, Abstract und Volltext hervor; das war eine Lesehilfe und entschied nichts.\n"
    ));
    out
}

fn ai_text(data: &Data, label: &str, stages: &[&StageState], limitations: &mut Vec<String>) -> String {
    let shown = || stages.iter().filter(|s| !s.blind_active()).flat_map(|s| &s.suggestions);
    if shown().next().is_none() {
        return String::new();
    }
    let records: BTreeSet<&str> = shown().map(|((record, _), _)| record.as_str()).collect();
    let people: BTreeSet<Uuid> = shown().map(|((_, actor), _)| *actor).collect();
    let models: BTreeSet<&str> = shown().map(|(_, s)| s.model.as_str()).collect();
    let outcome = |wanted: Option<&str>| shown().filter(|(_, s)| s.outcome.as_deref() == wanted).count();
    let late = shown().filter(|(_, s)| !data.state.ai_allowed_at(&s.at)).count();
    limitations.push(tr!(
        "- In „{}“ lagen zu einem Teil der Stimmen Vorschläge einer KI vor. Sie können die Entscheidungen beeinflusst haben.\n",
        label
    ));
    if late > 0 {
        limitations.push(tr!(
            "- In „{}“ entstanden KI-Vorschläge, nachdem die Leitung sie abgeschaltet hatte: {}. Das kommt vor, solange die Abschaltung auf einem Rechner noch nicht angekommen ist.\n",
            label,
            late
        ));
    }
    tr!(
        "\nKI-Unterstützung: {} mit Vorschlag einer KI, eingeholt von {} (Modell: {}). Übernommen: {}, abgelehnt: {}, ohne Vermerk: {}. Ein Vorschlag zählte nie als Stimme; die Entscheidung traf stets die Person.\n",
        count(records.len() as i64, &data.flow.record_term, &data.flow.records_term),
        count(people.len() as i64, &tr!("Person"), &tr!("Personen")),
        models.into_iter().collect::<Vec<_>>().join(", "),
        outcome(Some("accepted")),
        outcome(Some("declined")),
        outcome(None)
    ) + &ai_evaluation_text(&crate::ai_eval::screening("", label, stages))
}

/// Anteil mit Intervall als Satzteil: „80,0 % (95-%-KI 49,0–94,3 %; 8 von 10)“.
fn rate_text(r: &crate::ai_eval::Rate) -> String {
    match (r.value, r.low, r.high) {
        (Some(v), Some(low), Some(high)) => tr!(
            "{} (95-%-KI {}–{}; {} von {})",
            percent(decimal(100.0 * v, 1)),
            decimal(100.0 * low, 1),
            percent(decimal(100.0 * high, 1)),
            r.k,
            r.n
        ),
        _ => tr!("nicht bestimmbar (keine Fälle)"),
    }
}

/// Kappa oder PABAK mit Bootstrap-Intervall als Satzteil.
fn estimate_text(e: &crate::agreement::Estimate) -> String {
    match (e.value, e.ci_low, e.ci_high) {
        (Some(v), Some(low), Some(high)) => {
            tr!("{} (95-%-KI {} bis {})", decimal(v, 2), decimal(low, 2), decimal(high, 2))
        }
        (Some(v), _, _) => decimal(v, 2),
        _ => tr!("nicht bestimmbar"),
    }
}

/// Wie gut die Vorschläge je Modell zu den finalen Entscheidungen passten.
fn ai_evaluation_text(evaluations: &[crate::ai_eval::ScreeningEval]) -> String {
    let mut out = String::new();
    for e in evaluations {
        out.push_str(&tr!(
            "Gemessen an der finalen Entscheidung der Stufe ({}: {} Vorschläge mit Einschluss oder Ausschluss auf beiden Seiten, {} noch ohne finale Entscheidung, {} sonstige) betrug die Sensitivität {}, die Spezifität {}; der Anteil falscher Ausschlüsse unter den Ausschlüssen der KI lag bei {}. Cohen's Kappa {}, PABAK {}; Intervalle für Anteile nach Wilson, für Kappa und PABAK per Bootstrap ({} Wiederholungen, Seed {}). ",
            e.model,
            e.n_rated(),
            e.n_open,
            e.n_unrated,
            rate_text(&e.sensitivity),
            rate_text(&e.specificity),
            rate_text(&e.false_exclusions),
            estimate_text(&e.kappa),
            estimate_text(&e.pabak),
            crate::workflow::GATE_BOOT,
            crate::workflow::GATE_SEED
        ));
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

/// Was der Methodentext über KI-Vorschläge zur Extraktion einer Station sagt, über alle ihre Runden.
/// Verblindete Stufen bleiben außen vor; ohne Vorschlag steht nichts da.
fn extraction_ai_text(data: &Data, label: &str, chart: &ChartStation, limitations: &mut Vec<String>) -> String {
    let used: Vec<_> = chart.stages.iter().filter_map(|(_, summary)| summary.ai.as_ref()).collect();
    if used.is_empty() {
        return String::new();
    }
    let models: BTreeSet<&str> = used.iter().flat_map(|u| &u.models).map(String::as_str).collect();
    let sum = |part: fn(&crate::extraction::AiUse) -> i64| used.iter().map(|u| part(u)).sum::<i64>();
    let late = used.iter().flat_map(|u| &u.at).filter(|at| !data.state.ai_allowed_at(at)).count();
    limitations.push(tr!(
        "- In „{}“ lagen zu einem Teil der Extraktionen Vorschläge einer KI aus dem Volltext vor. Sie können die eingetragenen Werte beeinflusst haben.\n",
        label
    ));
    if late > 0 {
        limitations.push(tr!(
            "- In „{}“ entstanden KI-Vorschläge, nachdem die Leitung sie abgeschaltet hatte: {}. Das kommt vor, solange die Abschaltung auf einem Rechner noch nicht angekommen ist.\n",
            label,
            late
        ));
    }
    tr!(
        "\nKI-Unterstützung: Eine KI schlug aus dem Volltext Werte für die Felder des Formulars vor (Modell: {}). Vorschläge eingeholt: {}, vorgeschlagene Werte: {}, davon übernommen: {}, nach der Übernahme geändert: {}. Jeden übernommenen Wert wählte eine Person aus; er zählt als ihre Angabe und geht wie jede andere in den Abgleich. Die Zahlen je Feld stehen in {}.\n",
        models.into_iter().collect::<Vec<_>>().join(", "),
        sum(|u| u.sources_by_person),
        sum(|u| u.proposed),
        sum(|u| u.accepted),
        sum(|u| u.changed),
        i18n::text("ki-auswertung.csv")
    )
}

/// Felder und Zeilen der Tabelle der eingeschlossenen Quellen. Die Werte kommen aus der letzten
/// Formular-Station, die alle Quellen bearbeitet; für eine Quelle gilt ihre späteste Runde.
/// Die Formular-Station der Tabelle: die letzte, die keine Stichprobe und keine Bewertung ist.
fn main_charting<'a, 'b>(charting: &'b [ChartStation<'a>]) -> Option<&'b ChartStation<'a>> {
    charting.iter().rev().find(|c| !is_sample(c.station) && !is_appraisal(c.station))
}

fn table_rows<'a>(data: &'a Data, charting: &[ChartStation]) -> (Vec<Field>, Vec<TableRow<'a>>) {
    let main = main_charting(charting);
    let fields = main.and_then(|c| c.stages.last()).map(|(_, s)| s.columns.clone()).unwrap_or_default();
    let mut found: BTreeMap<Uuid, (&'static str, Vec<String>)> = BTreeMap::new();
    for (_, summary) in main.into_iter().flat_map(|c| &c.stages) {
        for row in &summary.rows {
            found.insert(row.record_id, (row.status, row.values.clone()));
        }
    }
    let rows = data
        .units
        .iter()
        .map(|unit| match unit.records.iter().find_map(|r| found.get(r)) {
            Some((status, values)) => TableRow { unit, status, values: values.clone() },
            None => TableRow { unit, status: "not_assigned", values: Vec::new() },
        })
        .collect();
    (fields, rows)
}

/// Abschnitt des Methodentexts zu einer Formular-Station.
fn charting_text(data: &Data, chart: &ChartStation, limitations: &mut Vec<String>) -> String {
    let (source, sources) = (&data.flow.source_term, &data.flow.sources_term);
    let label = i18n::text(&chart.station.label);
    let Some((_, summary)) = chart.stages.last() else { return String::new() };
    let mut out = String::new();
    if is_sample(chart.station) {
        // Nur Runden, in denen jemand Werte erfasst hat, zählen als Erprobung; „im Team“ erst ab zwei Personen.
        let ran = chart.stages.iter().filter(|(_, s)| s.n_people.unwrap_or(0) > 0).count();
        let team = chart.stages.iter().any(|(_, s)| s.n_people.unwrap_or(0) >= 2);
        out.push_str(&match (ran, team) {
            (0, _) => tr!(
                "Für das Formular „{}“ war eine Erprobung an einer Stichprobe vorgesehen; erfasst wurde dabei nichts. ",
                summary.form_name
            ),
            (1, true) => tr!(
                "Das Formular „{}“ wurde in 1 Runde an einer Zufallsstichprobe je Quellenart erprobt und im Team abgestimmt. ",
                summary.form_name
            ),
            (n, true) => tr!(
                "Das Formular „{}“ wurde in {} Runden an einer Zufallsstichprobe je Quellenart erprobt und im Team abgestimmt. ",
                summary.form_name,
                n
            ),
            (1, false) => tr!(
                "Das Formular „{}“ wurde in 1 Runde an einer Zufallsstichprobe je Quellenart von einer Person erprobt. ",
                summary.form_name
            ),
            (n, false) => tr!(
                "Das Formular „{}“ wurde in {} Runden an einer Zufallsstichprobe je Quellenart von einer Person erprobt. ",
                summary.form_name,
                n
            ),
        });
        out.push_str(&match (summary.confirmed, ran) {
            (true, 0) => tr!("Die Leitung bestätigte das Formular ohne Erprobung. "),
            (true, _) => tr!("Danach bestätigte die Leitung das Formular. "),
            (false, _) => tr!("Das Formular ist noch nicht bestätigt. "),
        });
        if ran == 0 {
            limitations.push(tr!(
                "- Das Formular „{}“ wurde vor der Extraktion nicht an einer Stichprobe erprobt.\n",
                summary.form_name
            ));
        }
    } else if is_appraisal(chart.station) {
        // Je Runde ein Formular, oft je Studiendesign ein anderes Instrument.
        let used: Vec<String> = chart
            .stages
            .iter()
            .map(|(stage, s)| {
                let types = &stage.config.source_types;
                let known = &data.workflow.template.source_types;
                let names: Vec<String> = types
                    .iter()
                    .map(|t| i18n::text(known.iter().find(|k| k.key == *t).map_or(t.as_str(), |k| k.label.as_str())))
                    .collect();
                match names.is_empty() {
                    true => tr!("„{}“ (Version {})", s.form_name, s.form_version),
                    false => tr!("„{}“ (Version {}) für {}", s.form_name, s.form_version, names.join(", ")),
                }
            })
            .fold(Vec::new(), |mut list, item| {
                if !list.contains(&item) {
                    list.push(item);
                }
                list
            });
        out.push_str(&tr!("Bewertet wurde mit {}. ", used.join("; ")));
    } else {
        out.push_str(&tr!(
            "Extrahiert wurde mit dem Formular „{}“ (Version {}). ",
            summary.form_name,
            summary.form_version
        ));
    }
    let appraisal = is_appraisal(chart.station);
    // Je verschiedener Regel der Runden ein Satz; Runden können unterschiedlich laufen.
    let mut rules: Vec<(&str, i64, bool)> = Vec::new();
    for (stage, _) in &chart.stages {
        let c = &stage.config;
        let rule = (c.decision_rule.as_str(), c.min_reviewers.max(1), c.blind);
        if !rules.contains(&rule) {
            rules.push(rule);
        }
    }
    for rule in rules {
        match rule {
            ("single_verified", _, _) if appraisal => {
                out.push_str(&tr!("Eine Person bewertete alle {}; eine zweite prüfte die Urteile und berichtigte sie. ", sources));
                limitations.push(tr!(
                    "- In „{}“ bewertete nur eine Person alle {}; eine zweite prüfte die Urteile. Das weicht von zwei unabhängigen Bewertungen ab.\n",
                    label,
                    sources
                ));
            }
            (_, 1, _) if appraisal => {
                out.push_str(&tr!("Die {} wurden je von einer Person bewertet. ", sources));
                limitations.push(tr!("- In „{}“ bewertete nur eine Person alle {}, ohne Prüfung durch eine zweite.\n", label, sources));
            }
            (_, n, true) if appraisal => out.push_str(&tr!(
                "Die {} wurden je von mindestens {} Personen unabhängig bewertet; die Urteile der anderen waren bis zum Entblinden nicht sichtbar. Abweichungen wurden je Domäne geklärt. ",
                sources,
                n
            )),
            (_, n, false) if appraisal => {
                out.push_str(&tr!(
                    "Die {} wurden je von mindestens {} Personen bewertet; die Urteile waren gegenseitig sichtbar. Abweichungen wurden je Domäne geklärt. ",
                    sources,
                    n
                ));
                limitations.push(tr!("- In „{}“ waren die Urteile nicht verblindet.\n", label));
            }
            ("single_verified", _, _) => {
                out.push_str(&tr!(
                    "Eine Person extrahierte alle {}; eine zweite prüfte die Angaben und berichtigte sie. ",
                    sources
                ));
                limitations.push(tr!(
                    "- In „{}“ extrahierte nur eine Person alle {}; eine zweite prüfte die Angaben. Das weicht von zwei unabhängigen Extraktionen ab.\n",
                    label,
                    sources
                ));
            }
            (_, 1, _) => {
                out.push_str(&tr!("Die {} wurden je von einer Person extrahiert. ", sources));
                limitations.push(tr!(
                    "- In „{}“ extrahierte nur eine Person alle {}, ohne Prüfung durch eine zweite.\n",
                    label,
                    sources
                ));
            }
            (_, n, true) => out.push_str(&tr!(
                "Die {} wurden je von mindestens {} Personen unabhängig extrahiert; die Angaben der anderen waren bis zum Entblinden nicht sichtbar. Abweichungen wurden je Feld geklärt. ",
                sources,
                n
            )),
            (_, n, false) => {
                out.push_str(&tr!(
                    "Die {} wurden je von mindestens {} Personen extrahiert; die Angaben waren gegenseitig sichtbar. Abweichungen wurden je Feld geklärt. ",
                    sources,
                    n
                ));
                limitations.push(tr!("- In „{}“ waren die Angaben nicht verblindet.\n", label));
            }
        }
    }
    out.push('\n');
    out.push_str(&extraction_ai_text(data, &label, chart, limitations));
    if !is_sample(chart.station) && appraisal {
        // Die Domänen ohne Wortlaut der Signalfragen; die Stufen in der Reihenfolge des Formulars. Mehrere
        // Instrumente (je Runde eines) stehen jedes für sich, sonst fehlten die Domänen aller außer dem letzten.
        let mut forms: Vec<(&str, i64, Vec<&Field>)> = Vec::new();
        for (_, s) in &chart.stages {
            let judged: Vec<&Field> = s.fields.iter().filter(|f| !f.judgement.is_empty()).collect();
            if !judged.is_empty() && !forms.iter().any(|(n, v, _)| *n == s.form_name && *v == s.form_version) {
                forms.push((s.form_name.as_str(), s.form_version, judged));
            }
        }
        let several = forms.len() > 1;
        for (name, _, judged) in forms {
            out.push_str(&match several {
                true => tr!("\nBeurteilt wurden mit „{}“:\n\n", name),
                false => tr!("\nBeurteilt wurden:\n\n"),
            });
            for field in judged {
                out.push_str(&format!("- {} ({})\n", field.label, field.options.join(", ")));
            }
        }
    } else if !is_sample(chart.station) {
        out.push_str(&match summary.fields.len() {
            1 => tr!("\nErhoben wurde 1 Angabe:\n\n"),
            n => tr!("\nErhoben wurden {} Angaben:\n\n", n),
        });
        for field in &summary.fields {
            let mut line = format!("- {}", field.label);
            if !field.description.trim().is_empty() {
                line.push_str(&format!(": {}", one_line(&field.description)));
            }
            if !field.options.is_empty() {
                line.push_str(&format!(" ({})", field.options.join(", ")));
            }
            if !field.analysis.trim().is_empty() {
                // Ohne Beschreibung endet die Zeile noch nicht mit einem Satzzeichen.
                if !line.ends_with(['.', '?', '!']) {
                    line.push('.');
                }
                line.push_str(&tr!(" Auswertung: {}.", one_line(field.analysis.trim_end_matches('.'))));
            }
            out.push_str(&line);
            out.push('\n');
        }
    }
    for (stage, s) in &chart.stages {
        out.push_str(&round_head(chart.stages.len(), stage.config.round, &count(s.n_sources, source, sources)));
        let (Some(counts), Some(people)) = (&s.counts, s.n_people) else {
            out.push_str(&tr!("; die Stufe ist noch verblindet, Zahlen folgen nach dem Entblinden.\n"));
            continue;
        };
        out.push_str(&people_text(people));
        out.push_str(&tr!("Abgeglichen: {}", counts.done));
        for (n, text) in [
            (counts.conflict, tr!(", mit offener Abweichung: {}", counts.conflict)),
            (counts.incomplete, tr!(", mit leerem Pflichtfeld: {}", counts.incomplete)),
            (counts.extracted, tr!(", wartet auf Prüfung: {}", counts.extracted)),
            (counts.open, tr!(", noch offen: {}", counts.open)),
        ] {
            if n > 0 {
                out.push_str(&text);
            }
        }
        out.push_str(". ");
        if stage.config.carried > 0 {
            out.push_str(&tr!(
                "{} davon blieben in einer früheren Runde ohne Abgleich und wurden hier weiter bearbeitet. ",
                stage.config.carried
            ));
        }
        if s.n_resolved > 0 && stage.config.decision_rule == "single_verified" {
            out.push_str(&match s.n_resolved {
                1 => tr!("1 Feld wurde bei der Prüfung berichtigt. "),
                n => tr!("{} Felder wurden bei der Prüfung berichtigt. ", n),
            });
        } else if s.n_resolved > 0 {
            out.push_str(&match s.n_resolved {
                1 => tr!("1 Feld wurde in der Klärung festgelegt. "),
                n => tr!("{} Felder wurden in der Klärung festgelegt. ", n),
            });
        }
        if !stage.closed {
            out.push_str(&tr!("Die Stufe ist noch offen. "));
        }
        out.push('\n');
    }
    out
}

/// Verteilung der abgeglichenen Urteile je Formular und Domäne für den Methodentext.
fn appraisal_results(blocks: &[crate::appraisal::Block], sources: &str) -> String {
    let mut out = String::new();
    for block in blocks.iter().filter(|b| b.rows.iter().any(|r| r.status == "done")) {
        let done: Vec<_> = block.rows.iter().filter(|r| r.status == "done").collect();
        out.push_str(&tr!(
            "\nErgebnis mit „{}“ über {} abgeglichene Bewertungen der {}:\n\n",
            block.form_name,
            done.len(),
            sources
        ));
        for (i, field) in block.fields.iter().enumerate() {
            let counts: Vec<String> = field
                .options
                .iter()
                .map(|o| (o, done.iter().filter(|r| r.values.get(i).and_then(|v| v.as_deref()) == Some(o)).count()))
                .filter(|(_, n)| *n > 0)
                .map(|(o, n)| format!("{o} {n}"))
                .collect();
            if !counts.is_empty() {
                out.push_str(&format!("- {}: {}\n", field.label, counts.join(", ")));
            }
        }
    }
    out
}

/// Registrierung und Abweichungen als Markdown.
fn deviations_markdown(protocol: &Protocol) -> String {
    let mut out = tr!("# Protokoll und Abweichungen\n\n");
    match &protocol.registration {
        Some(r) => {
            let on = local_date(&r.registered_on);
            out.push_str(&match r.identifier.is_empty() {
                true => tr!("Protokoll registriert am {}: {}.", on, r.registry),
                false => tr!("Protokoll registriert am {}: {} ({}).", on, r.registry, r.identifier),
            });
            if !r.note.is_empty() {
                out.push_str(&format!(" {}", one_line(&r.note)));
            }
            out.push_str(&tr!(
                "\n\nIm Review festgehalten am {}. Neue Versionen von Kriterien, Suchen und Ablauf seit diesem Tag stehen unten.\n",
                local_date(&r.recorded_at[..r.recorded_at.len().min(10)])
            ));
        }
        None => out.push_str(&tr!(
            "Es ist kein Protokoll registriert. Ohne diesen Bezugspunkt stehen hier nur Formularänderungen nach der Bestätigung und übersteuerte Gates.\n"
        )),
    }
    out.push_str(&tr!("\n## Abweichungen\n\n"));
    if protocol.deviations.is_empty() {
        out.push_str(&tr!("Keine.\n"));
    }
    for d in &protocol.deviations {
        let note = if d.note.is_empty() { tr!("ohne Begründung") } else { one_line(&d.note) };
        out.push_str(&tr!("- {}: {}. Begründung: {}\n", local_date(&d.at[..d.at.len().min(10)]), d.title, note));
    }
    out
}

/// Übereinstimmung vor der Klärung: Prozent und Krippendorffs Alpha, beide mit Intervall.
fn agreement_text(stage: &StageState, records: &str) -> String {
    let votes = stage.stage_votes(&MaybeMode::Stage);
    let (agree, n) = agreement::agreement_counts(&votes);
    if n == 0 {
        return String::new();
    }
    let share = agreement::bootstrap(&votes, &Metric::Percent, BOOTSTRAP_N, BOOTSTRAP_SEED, 0.95);
    let alpha = agreement::bootstrap(&votes, &Metric::Alpha, BOOTSTRAP_N, BOOTSTRAP_SEED, 0.95);
    let interval = |low: Option<f64>, high: Option<f64>, scale: f64, digits: usize| match (low, high) {
        (Some(low), Some(high)) => {
            tr!("95-%-Intervall {} bis {}", decimal(low * scale, digits), decimal(high * scale, digits))
        }
        _ => tr!("Intervall nicht bestimmbar"),
    };
    let mut out = tr!(
        "Übereinstimmung vor der Klärung: {} ({} von {} mehrfach bewerteten {}n; {})",
        percent(decimal(agree as f64 * 100.0 / n as f64, 1)),
        agree,
        n,
        records,
        interval(share.ci_low, share.ci_high, 100.0, 1)
    );
    match alpha.value {
        Some(value) => out.push_str(&tr!(
            ", Krippendorffs Alpha {} ({}; Perzentil-Bootstrap mit {} Ziehungen, Startwert {}). ",
            decimal(value, 2),
            interval(alpha.ci_low, alpha.ci_high, 1.0, 2),
            BOOTSTRAP_N,
            BOOTSTRAP_SEED
        )),
        None => out.push_str(&tr!("; Krippendorffs Alpha ist nicht bestimmbar, weil alle Stimmen gleich lauten. ")),
    }
    out
}

// ---------------------------------------------------------------- Texthelfer

/// Größe einer vorgegebenen Liste, dazu wie sie entstand, falls angegeben: „271 Einträge; mit …“.
fn listed_size(n: i64, origin: Option<&str>, one: &str, many: &str) -> String {
    match origin.map(str::trim).filter(|o| !o.is_empty()) {
        Some(origin) => format!("{}; {origin}", count(n, one, many)),
        None => count(n, one, many),
    }
}

fn count(n: i64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Zahl mit dem Dezimalzeichen der geltenden Sprache: deutsch Komma, sonst Punkt.
fn decimal(value: f64, digits: usize) -> String {
    // Halbe kaufmännisch aufrunden wie die Oberfläche (0,125 → 0,13); `format!` rundet zur geraden Ziffer.
    let scale = 10f64.powi(digits as i32);
    let rounded = (value * scale + value.signum() * 1e-9).round() / scale;
    // keine „-0,00“ für einen kleinen negativen Wert
    let rounded = if rounded == 0.0 { 0.0 } else { rounded };
    let text = format!("{rounded:.digits$}");
    match i18n::current() == i18n::SOURCE {
        true => text.replace('.', ","),
        false => text,
    }
}

/// Ganze Zahl mit dem Tausendertrennzeichen der geltenden Sprache: deutsch „1.340“, sonst „1,340“.
fn grouped(n: impl TryInto<i64>) -> String {
    let n: i64 = n.try_into().unwrap_or(0);
    let digits = n.unsigned_abs().to_string();
    let mark = if i18n::current() == i18n::SOURCE { '.' } else { ',' };
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(mark);
        }
        out.push(c);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

/// Prozentangabe in der geltenden Sprache: deutsch „71,9 %“, sonst „71.9%“. Die Zahl kommt fertig
/// formatiert, Dezimalstellen über [`decimal`].
pub(crate) fn percent(number: impl std::fmt::Display) -> String {
    match i18n::current() == i18n::SOURCE {
        true => format!("{number} %"),
        false => format!("{number}%"),
    }
}

/// Wie viele Personen an einer Stufe beteiligt waren, als Satzteil nach den Zahlen der Runde.
fn people_text(n: i64) -> String {
    match n {
        1 => tr!(", 1 Person beteiligt. "),
        _ => tr!(", {} Personen beteiligt. ", n),
    }
}

/// Beginn der Zeile zu einer Runde: Zahl und Begriff, bei mehreren Runden mit deren Nummer.
fn round_head(rounds: usize, round: i64, counted: &str) -> String {
    match rounds {
        1 => format!("\n{counted}"),
        _ => tr!("\nRunde {}: {}", round, counted),
    }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Text für eine Zelle einer Markdown-Tabelle: eine Zeile, senkrechte Striche maskiert.
fn table_cell(text: &str) -> String {
    one_line(text).replace('|', "\\|")
}

/// Codeblock in Markdown; der Zaun ist länger als jede Folge von Backticks im Text.
fn code_block(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}\n{}\n{fence}", text.trim_end())
}

/// Datum in der Schreibweise der geltenden Sprache; die Reihenfolge der Teile steht im Katalog.
fn local_date(iso: &str) -> String {
    let parts: Vec<&str> = iso.split('-').collect();
    match parts.as_slice() {
        [y, m, d] => tr!("{}.{}.{}", d, m, y),
        _ => iso.to_string(),
    }
}

fn origin_label(origin: &str) -> String {
    match origin {
        "database" => tr!("Datenbank"),
        "register" => tr!("Register"),
        "citation" => i18n::text_in("Herkunft", "Zitationssuche"),
        "other" => tr!("andere Quelle"),
        _ => tr!("ohne Angabe"),
    }
}

fn reason_label(reason: &ReasonCount) -> String {
    match (reason.code.is_empty(), reason.text.is_empty()) {
        (true, _) => reason.text.clone(),
        (false, true) => reason.code.clone(),
        (false, false) => format!("{} {}", reason.code, reason.text),
    }
}

// ---------------------------------------------------------------- RIS

/// Schreibt Einträge als RIS. Der Typ kommt aus den Rohdaten eines RIS-Imports, sonst `JOUR`.
pub fn to_ris(records: &[RecordRow]) -> String {
    let mut out = String::new();
    let line = |out: &mut String, tag: &str, value: &str| {
        let value = one_line(value);
        if !value.is_empty() {
            out.push_str(&format!("{tag}  - {value}\n"));
        }
    };
    for r in records {
        let kind = r
            .raw
            .get("TY")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_uppercase()))
            .unwrap_or("JOUR");
        line(&mut out, "TY", kind);
        for author in r.authors.split(';') {
            line(&mut out, "AU", author);
        }
        line(&mut out, "TI", &r.title);
        line(&mut out, "PY", &r.year.map(|y| y.to_string()).unwrap_or_default());
        line(&mut out, "JO", &r.journal);
        line(&mut out, "DO", &r.doi);
        line(&mut out, "AN", &r.pmid);
        line(&mut out, "UR", &r.url);
        for keyword in r.keywords.split(';') {
            line(&mut out, "KW", keyword);
        }
        line(&mut out, "AB", &r.abstract_text);
        out.push_str("ER  - \n\n");
    }
    out
}

// ---------------------------------------------------------------- Diagramm

const MAIN_WIDTH: i64 = 330;
const SIDE_WIDTH: i64 = 310;
const COLUMN_GAP: i64 = 50;
const ROW_GAP: i64 = 30;
const MARGIN: i64 = 12;
const PADDING: i64 = 10;
const LINE: i64 = 18;
/// Zeichen je Zeile; bei 13 px Schrift passen gut sieben Pixel je Zeichen.
const MAIN_CHARS: usize = 42;
const SIDE_CHARS: usize = 39;

/// Kasten des Diagramms: eine fette Kopfzeile und Zeilen darunter.
struct TextBox {
    head: String,
    lines: Vec<String>,
}

impl TextBox {
    fn new(head: String) -> TextBox {
        TextBox { head, lines: Vec::new() }
    }

    fn line(mut self, text: String) -> TextBox {
        self.lines.push(text);
        self
    }

    fn line_if(self, condition: bool, text: String) -> TextBox {
        match condition {
            true => self.line(text),
            false => self,
        }
    }

    /// Zeilen nach dem Umbruch: (Text, fett, eingerückt).
    fn wrapped(&self, chars: usize) -> Vec<(String, bool, bool)> {
        let mut out: Vec<(String, bool, bool)> =
            wrap(&self.head, chars).into_iter().map(|l| (l, true, false)).collect();
        for line in &self.lines {
            for (i, part) in wrap(line, chars - 2).into_iter().enumerate() {
                out.push((part, false, i > 0));
            }
        }
        out
    }
}

/// Bricht an Leerzeichen um; ein Wort, das länger ist als die Zeile, bleibt ganz. Eine Zahl steht nie
/// allein hinter einem Doppelpunkt am Zeilenende: „entfernt: 12“ wandert dann zusammen in die nächste Zeile.
fn wrap(text: &str, chars: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if !current.is_empty() && current.chars().count() + 1 + word.chars().count() > chars {
            let number = word.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',');
            match current.rsplit_once(' ').filter(|_| number && current.ends_with(':')) {
                Some((head, label)) => {
                    let label = label.to_string();
                    out.push(head.to_string());
                    current = label;
                }
                None => out.push(std::mem::take(&mut current)),
            }
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

pub(crate) fn xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Kasten rechts neben der Hauptspalte.
enum Side {
    None,
    /// Was die Hauptspalte verlässt (entfernt, ausgeschlossen).
    Out(TextBox),
    /// Was von der Seite dazukommt und unterhalb der Zeile in den Fluss mündet.
    In(TextBox),
}

impl Side {
    fn text(&self) -> Option<&TextBox> {
        match self {
            Side::None => None,
            Side::Out(text) | Side::In(text) => Some(text),
        }
    }
}

fn rows(flow: &Flow) -> Vec<(TextBox, Side)> {
    let records = &flow.records_term;
    let mut out = Vec::new();
    // Je Quelle eine Zeile, getrennt nach Datenbanken und Registern und nach anderen Wegen.
    let mut by_source: Vec<(bool, String, i64)> = Vec::new();
    for s in &flow.sources {
        let name = if s.source.is_empty() { tr!("ohne Angabe") } else { s.source.clone() };
        let other = is_other(&s.origin);
        match by_source.iter_mut().find(|(o, n, _)| *o == other && *n == name) {
            Some(entry) => entry.2 += s.n_records,
            None => by_source.push((other, name, s.n_records)),
        }
    }
    let listed = |mut text: TextBox, other: bool| {
        for (_, name, n) in by_source.iter().filter(|(o, _, _)| *o == other) {
            text = text.line(format!("{name}: {n}"));
        }
        // Was vor dem Import entfernt wurde, steht in keiner Quelle; ohne die Zeile ginge der Kasten nicht auf.
        text.line_if(
            !other && flow.external_duplicates > 0,
            tr!("Vor dem Import entfernt: {}", flow.external_duplicates),
        )
    };
    let branch = flow.other_identified > 0;
    let total = tr!("Identifiziert: {}", count(flow.identified, &flow.record_term, records));
    let mut removed = TextBox::new(tr!(
        "Vor der Auswahl entfernt: {}",
        flow.external_duplicates + flow.exact_duplicates + flow.resolved_duplicates
    ));
    for x in &flow.external {
        removed = removed.line(tr!("Dubletten, vorher in {} entfernt: {}", x.tool, x.removed));
    }
    let removed = removed
        .line(tr!("Dubletten, beim Import erkannt: {}", flow.exact_duplicates))
        .line(tr!("Dubletten, einzeln entschieden: {}", flow.resolved_duplicates));
    if branch {
        let main = TextBox::new(tr!("Datenbanken und Register: {}", flow.identified - flow.other_identified));
        let side = TextBox::new(tr!("Andere Quellen: {}", flow.other_identified));
        out.push((listed(main, false), Side::In(listed(side, true))));
        out.push((TextBox::new(total), Side::Out(removed)));
    } else {
        out.push((listed(TextBox::new(total), false), Side::Out(removed)));
    }

    // PRISMA 2020: Ab dem Volltext geht es um Berichte, am Ende um Studien und ihre Berichte.
    let prisma_2020 = flow.style == "prisma_2020";
    let mut reports = false;
    for level in &flow.levels {
        reports |= prisma_2020 && (level.fulltext || level.retrieval.is_some());
        if let Some(r) = &level.retrieval {
            // Ist nichts mehr offen, wäre die Aufteilung dieselbe Zahl zweimal.
            let missing = match r.open {
                0 => TextBox::new(tr!("Nicht beschaffbar: {}", r.unavailable)),
                open => TextBox::new(tr!("Nicht beschafft: {}", r.unavailable + open))
                    .line(tr!("nicht beschaffbar: {}", r.unavailable))
                    .line(tr!("Beschaffung offen: {}", open)),
            };
            let sought = match reports {
                true => tr!("Berichte gesucht: {}", r.sought),
                false => tr!("Volltext gesucht: {}", r.sought),
            };
            out.push((TextBox::new(sought), Side::Out(missing)));
        }
        let decided = level.included + level.excluded;
        let head = match (reports, level.open + level.unscreened > 0) {
            (true, false) => tr!("{}: {} Berichte auf Eignung geprüft", level.label, level.assessed),
            (false, false) => tr!("{}: {} geprüft", level.label, level.assessed),
            (true, true) => tr!("{}: {} Berichte zugeteilt, {} geprüft", level.label, level.assessed, decided),
            (false, true) => tr!("{}: {} zugeteilt, {} entschieden", level.label, level.assessed, decided),
        };
        let main = TextBox::new(head)
            .line_if(level.rounds > 1, tr!("in {} Runden", level.rounds))
            .line_if(level.not_assigned > 0, tr!("noch keiner Stufe zugeteilt: {}", level.not_assigned))
            .line_if(
                level.retrieval.as_ref().is_some_and(|r| r.waiting > 0),
                tr!("beschafft, noch nicht zugeteilt: {}", level.retrieval.as_ref().map_or(0, |r| r.waiting)),
            )
            .line_if(level.revised > 0, tr!("davor nachträglich anders entschieden: {}", level.revised))
            .line_if(level.open > 0, tr!("noch offen: {}", level.open))
            .line_if(level.unscreened > 0, tr!("nicht gesichtet (Sichtung beendet): {}", level.unscreened))
            .line_if(level.blinded > 0, tr!("davon in verblindeter Stufe: {}", level.blinded))
            .line_if(branch, tr!("aus anderen Quellen: {}", level.other_assessed))
            .line_if(level.ai_added > 0, tr!("eingeschlossen über das KI-Screening: {}", level.ai_added));
        let mut excluded = TextBox::new(match reports {
            true => tr!("Berichte ausgeschlossen: {}", level.excluded),
            false => tr!("Ausgeschlossen: {}", level.excluded),
        });
        if level.fulltext {
            for reason in &level.reasons {
                excluded = excluded.line(format!("{}: {}", reason_label(reason), reason.n));
            }
        }
        out.push((main, Side::Out(excluded)));
    }

    if let Some(n) = flow.included {
        let sources = flow.included_sources.unwrap_or(n);
        let other = flow.levels.last().map_or(0, |l| l.other_included);
        let first = match prisma_2020 {
            true => tr!("Eingeschlossene {}: {}", flow.sources_term, sources),
            false => tr!("Eingeschlossen: {}", count(sources, &flow.source_term, &flow.sources_term)),
        };
        let mut last = TextBox::new(first)
            .line_if(prisma_2020, tr!("Berichte eingeschlossener {}: {}", flow.sources_term, n))
            .line_if(!prisma_2020 && sources != n, tr!("{} darin: {}", records, n))
            .line_if(branch, tr!("{} aus anderen Quellen: {}", records, other))
            .line_if(flow.ai_only > 0, tr!("{} nur über das KI-Screening: {}", records, flow.ai_only));
        for kind in &flow.source_types {
            last = last.line(format!("{}: {}", kind.label, kind.n));
        }
        out.push((last.line_if(!flow.complete, tr!("vorläufig, die Auswahl läuft noch")), Side::None));
    }
    out
}

/// Flussdiagramm als SVG. Linien und Schrift nehmen `currentColor`; ohne Vorgabe ist das Schwarz.
pub fn diagram_svg(flow: &Flow) -> String {
    let rows = rows(flow);
    let side_x = MARGIN + MAIN_WIDTH + COLUMN_GAP;
    let width = side_x + SIDE_WIDTH + MARGIN;
    let height_of = |lines: usize| lines as i64 * LINE + 2 * PADDING;
    let mut body = String::new();
    let mut y = MARGIN;
    let draw = |body: &mut String, x: i64, top: i64, w: i64, lines: &[(String, bool, bool)]| {
        body.push_str(&format!(
            "<rect x=\"{x}\" y=\"{top}\" width=\"{w}\" height=\"{}\" rx=\"4\" fill=\"none\" stroke=\"currentColor\"/>\n",
            height_of(lines.len())
        ));
        for (i, (text, bold, indent)) in lines.iter().enumerate() {
            body.push_str(&format!(
                "<text x=\"{}\" y=\"{}\"{}>{}</text>\n",
                x + PADDING + if *indent { 12 } else { 0 },
                top + PADDING + 13 + i as i64 * LINE,
                if *bold { " font-weight=\"bold\"" } else { "" },
                xml(text)
            ));
        }
    };
    let arrow = |body: &mut String, x1: i64, y1: i64, x2: i64, y2: i64| {
        body.push_str(&format!(
            "<line x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\" stroke=\"currentColor\" marker-end=\"url(#pfeil)\"/>\n"
        ));
    };
    let count = rows.len();
    for (i, (main, side)) in rows.iter().enumerate() {
        let main_lines = main.wrapped(MAIN_CHARS);
        let side_lines = side.text().map(|s| s.wrapped(SIDE_CHARS));
        let main_height = height_of(main_lines.len());
        let side_height = side_lines.as_ref().map_or(0, |l| height_of(l.len()));
        let row_height = main_height.max(side_height);
        let main_top = y + (row_height - main_height) / 2;
        draw(&mut body, MARGIN, main_top, MAIN_WIDTH, &main_lines);
        if let Some(lines) = &side_lines {
            let side_top = y + (row_height - side_height) / 2;
            draw(&mut body, side_x, side_top, SIDE_WIDTH, lines);
            let middle = y + row_height / 2;
            match side {
                Side::In(_) => {
                    // Mündet unterhalb der Zeile in den Pfeil der Hauptspalte.
                    let (x, join) = (side_x + SIDE_WIDTH / 2, y + row_height + ROW_GAP / 2);
                    body.push_str(&format!(
                        "<polyline points=\"{x},{} {x},{join} {},{join}\" fill=\"none\" stroke=\"currentColor\" marker-end=\"url(#pfeil)\"/>\n",
                        side_top + side_height,
                        MARGIN + MAIN_WIDTH / 2 + 2
                    ));
                }
                _ => arrow(&mut body, MARGIN + MAIN_WIDTH, middle, side_x - 2, middle),
            }
        }
        if i + 1 < count {
            let next_main = height_of(rows[i + 1].0.wrapped(MAIN_CHARS).len());
            let next_side = rows[i + 1].1.text().map_or(0, |s| height_of(s.wrapped(SIDE_CHARS).len()));
            let next_top = y + row_height + ROW_GAP + (next_main.max(next_side) - next_main) / 2;
            let x = MARGIN + MAIN_WIDTH / 2;
            arrow(&mut body, x, main_top + main_height, x, next_top - 2);
        }
        y += row_height + ROW_GAP;
    }
    let height = y - ROW_GAP + MARGIN;
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\" width=\"{width}\" height=\"{height}\" \
         font-family=\"Helvetica, Arial, sans-serif\" font-size=\"13\" fill=\"currentColor\" role=\"img\" \
         aria-label=\"{}\">\n\
         <defs><marker id=\"pfeil\" markerWidth=\"8\" markerHeight=\"8\" refX=\"7\" refY=\"4\" orient=\"auto\">\
         <path d=\"M0,0 L8,4 L0,8 z\" fill=\"currentColor\"/></marker></defs>\n{body}</svg>\n",
        xml(&tr!("Flussdiagramm der Auswahl"))
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn level(key: &str, from: Option<&str>, input: i64, assessed: i64, included: i64, excluded: i64) -> Level {
        Level {
            key: key.into(),
            label: key.into(),
            rounds: 1,
            input_from: from.map(str::to_string),
            input,
            retrieval: None,
            not_assigned: input - assessed,
            revised: 0,
            assessed,
            included,
            excluded,
            open: assessed - included - excluded,
            blinded: 0,
            unscreened: 0,
            reasons: vec![ReasonCount { code: "E1".into(), text: "Falsche <Population> & mehr".into(), n: excluded }],
            fulltext: true,
            other_assessed: 0,
            other_included: 0,
            ai_added: 0,
        }
    }

    fn flow() -> Flow {
        let source = |name: &str, n: i64| SourceCount {
            source: name.into(),
            origin: "database".into(),
            search_id: None,
            search_version: None,
            n_imports: 1,
            n_records: n,
            n_duplicates: 0,
        };
        Flow {
            sources: vec![source("MEDLINE", 60), source("Embase", 40), source("MEDLINE", 20)],
            identified: 120,
            exact_duplicates: 15,
            resolved_duplicates: 5,
            external_duplicates: 0,
            external: Vec::new(),
            unique: 100,
            levels: vec![level("ta", None, 100, 100, 30, 70), level("vt", Some("ta"), 30, 30, 12, 18)],
            included: Some(12),
            included_sources: Some(12),
            source_types: Vec::new(),
            ai_only: 0,
            other_identified: 0,
            complete: true,
            record_term: "Eintrag".into(),
            records_term: "Einträge".into(),
            source_term: "Quelle".into(),
            sources_term: "Quellen".into(),
            style: String::new(),
        }
    }

    #[test]
    fn a_flow_that_adds_up_has_no_problems_and_a_broken_one_names_the_level() {
        let mut f = flow();
        assert_eq!(f.check(), Vec::<String>::new());
        f.levels[1].excluded = 17;
        let problems = f.check();
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].contains("Entscheidungen in „vt“"), "{problems:?}");
        f = flow();
        f.levels[1].input = 31;
        assert!(f.check()[0].contains("Eingang von „vt“"));
        f = flow();
        f.unique = 99;
        assert!(f.check().iter().any(|p| p.contains("ohne Dubletten")));
    }

    #[test]
    fn diagram_names_every_number_and_escapes_text() {
        let svg = diagram_svg(&flow());
        for text in [
            "Identifiziert: 120 Einträge",
            "MEDLINE: 80",
            "Embase: 40",
            "Vor der Auswahl entfernt: 20",
            "ta: 100 geprüft",
            "Ausgeschlossen: 70",
            "Ausgeschlossen: 18",
            "Eingeschlossen: 12 Quellen",
            "E1 Falsche &lt;Population&gt; &amp; mehr: 18",
        ] {
            assert!(svg.contains(text), "{text} fehlt in\n{svg}");
        }
        assert!(!svg.contains("vorläufig"));
        assert_eq!(svg.matches("<rect").count(), 7);
        assert_eq!(svg.matches("<line").count(), 6, "drei nach unten, drei zur Seite");
        let mut open = flow();
        open.complete = false;
        assert!(diagram_svg(&open).contains("vorläufig"));
    }

    #[test]
    fn decimals_round_half_up_like_the_interface() {
        i18n::with("de", || {
            assert_eq!(decimal(0.125, 2), "0,13");
            assert_eq!(decimal(-0.125, 2), "-0,13");
        });
    }

    #[test]
    fn open_records_are_assigned_but_not_called_assessed() {
        // 100 zugeteilt, 30 + 40 entschieden, 30 offen: „100 geprüft“ wäre falsch.
        let mut f = flow();
        f.levels[0] = level("ta", None, 100, 100, 30, 40);
        f.complete = false;
        assert_eq!(f.check(), Vec::<String>::new());
        let svg = diagram_svg(&f);
        assert!(svg.contains("ta: 100 zugeteilt, 70 entschieden"), "{svg}");
        assert!(svg.contains("noch offen: 30"), "{svg}");
        assert!(!svg.contains("ta: 100 geprüft"), "{svg}");
    }

    #[test]
    fn long_lines_wrap_at_spaces() {
        assert_eq!(wrap("eins zwei drei", 9), ["eins zwei", "drei"]);
        assert_eq!(wrap("Donaudampfschifffahrt ab", 5), ["Donaudampfschifffahrt", "ab"]);
        assert!(wrap("  ", 5).is_empty());
    }

    #[test]
    fn ris_export_is_read_back_by_the_importer() {
        let record = RecordRow {
            id: Uuid::new_v4(),
            batch_id: Uuid::new_v4(),
            title: "Ein Titel\nüber zwei Zeilen".into(),
            abstract_text: "Kurz.".into(),
            authors: "Miller, Anna; Chen, Li".into(),
            year: Some(2021),
            journal: "Journal of Tests".into(),
            doi: "10.1000/abc".into(),
            pmid: "12345".into(),
            url: String::new(),
            keywords: "headache; adult".into(),
            raw: json!({"TY": "CHAP"}),
            dedup_key: String::new(),
            duplicate_of: None,
        };
        let text = to_ris(&[record.clone(), RecordRow { raw: json!({}), ..record }]);
        assert!(text.starts_with("TY  - CHAP\nAU  - Miller, Anna\nAU  - Chen, Li\nTI  - Ein Titel über zwei Zeilen\n"));
        let items = crate::import::parse_ris(&text);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].authors, "Miller, Anna; Chen, Li");
        assert_eq!((items[0].year, items[0].doi.as_str()), (Some(2021), "10.1000/abc"));
        assert_eq!(items[0].keywords, "headache; adult");
        assert_eq!(items[1].raw["TY"], "JOUR");
    }

    #[test]
    fn helpers_format_german_text() {
        assert_eq!(decimal(91.25, 1), "91,3");
        assert_eq!(
            (grouped(1340), grouped(999), grouped(-5210)),
            ("1.340".to_string(), "999".to_string(), "-5.210".to_string())
        );
        assert_eq!(grouped(1_234_567), "1.234.567");
        assert_eq!(
            wrap("Dubletten, vorher in Zotero entfernt: 12", 37),
            ["Dubletten, vorher in Zotero", "entfernt: 12"]
        );
        assert_eq!(local_date("2026-11-19"), "19.11.2026");
        assert_eq!(code_block("a ``` b"), "````\na ``` b\n````");
        assert_eq!(count(1, "Runde", "Runden"), "1 Runde");
    }
}
