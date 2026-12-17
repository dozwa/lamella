//! Vorlagen und Ablauf: Stationen eines Reviews, ihr Zustand, Runden und Gates.
//!
//! Eine Vorlage beschreibt den Ablauf eines Review-Typs. Beim Anlegen wird sie vollständig in
//! `WorkflowVersionPublished` kopiert; danach hängt das Review nicht mehr von der App-Version ab.
//! Reviews ohne dieses Ereignis laufen mit der mitgelieferten Vorlage „Freier Ablauf“, die nichts
//! sperrt.
//!
//! Vier Arten von Stationen: `setup` (arbeitet am Review), `screening` und `form` (Stufeninstanzen)
//! und `report`. Eine Station mit Gate sperrt alle späteren Stationen, bis das Gate erfüllt oder von
//! der Leitung mit Begründung übersteuert ist. Zahlen stehen als Zähler und Nenner im Log, nie als
//! Gleitkommazahl.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::agreement;
use crate::catalog::{MAX_SUBSETS, SUBSET_RULES};
use crate::event::Event;
use crate::forms::{check_starter, Starter, PURPOSES};
use crate::i18n;
use crate::projection::{order_key, MaybeMode, StageState};
use crate::tr;

pub const STATION_KINDS: [&str; 4] = ["setup", "screening", "form", "report"];
pub const DECISION_RULES: [&str; 3] = ["unanimous", "liberal", "single_verified"];
/// Klärungsregeln: im Gespräch; durch eine dritte Person, die nicht abgestimmt hat; oder im
/// Gespräch und ohne Einigung durch eine dritte Person (`discussion_third`).
pub const CONFLICT_RULES: [&str; 3] = ["discussion", "third_person", "discussion_third"];
const SETUP_CHECKS: [&str; 10] = [
    "criteria_published",
    "min_writers",
    "records_imported",
    "search_documented",
    "no_unresolved_duplicates",
    "all_fulltext_status",
    "citation_search_documented",
    "all_records_assigned",
    "source_types_set",
    "no_unreviewed_retractions",
];
const SCREENING_CHECKS: [&str; 3] = ["agreement_min", "all_decided", "no_open_conflicts"];
const FORM_CHECKS: [&str; 4] = ["form_confirmed", "all_extracted", "no_open_differences", "all_sources_assigned"];
/// Werkzeuge für `setup`-Stationen, die diese App-Version schon hat.
const BUILT_TOOLS: [&str; 7] = ["protocol", "search", "import", "fulltext", "citation", "bundling", "retractions"];
pub const WORKFLOW_TYPES: [&str; 3] = ["WorkflowVersionPublished", "GateEvaluated", "GateOverridden"];

const BUILTIN: [&str; 7] = [
    include_str!("../templates/jbi_scoping.json"),
    include_str!("../templates/systematic_review.json"),
    include_str!("../templates/umbrella_review.json"),
    include_str!("../templates/qualitative_review.json"),
    include_str!("../templates/rapid_review.json"),
    include_str!("../templates/state_of_the_art.json"),
    include_str!("../templates/free.json"),
];
pub const FREE_TEMPLATE: &str = "free";

// ---------------------------------------------------------------- Vorlage

/// Eine Regel mit der Angabe, ob sie beim Öffnen einer Stufe geändert werden darf.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule<T> {
    pub value: T,
    #[serde(default)]
    pub editable: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rules {
    pub decision_rule: Rule<String>,
    pub min_reviewers: Rule<i64>,
    pub maybe_as: Rule<Option<String>>,
    pub conflict_rule: Rule<String>,
    pub blind: Rule<bool>,
    /// Bei „eine Stimme, zweite Person prüft“: welche Ausschlüsse eine zweite Stimme brauchen.
    #[serde(default = "default_verify")]
    pub verify: Rule<VerifyRule>,
    /// Jeder Ausschluss braucht einen Hauptgrund. Eine Station, die das verlangt, behält es.
    #[serde(default = "default_off")]
    pub reason_required: Rule<bool>,
    /// Schließt ein KI-Screening außerhalb der App ein, was die erste Stimme ausschloss, braucht der
    /// Eintrag eine zweite Stimme.
    #[serde(default = "default_on")]
    pub ai_second_vote: Rule<bool>,
}

/// Vorgabe für die Prüfmenge: alle Ausschlüsse oder ein Anteil davon. Eine Liste gibt es nur je Runde.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VerifyRule {
    pub scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<i64>,
}

fn default_verify() -> Rule<VerifyRule> {
    Rule { value: VerifyRule { scope: "all".into(), percent: None }, editable: true }
}

fn default_off() -> Rule<bool> {
    Rule { value: false, editable: true }
}

fn default_on() -> Rule<bool> {
    Rule { value: true, editable: true }
}

/// Abweichungen einer Station von den Regeln der Vorlage.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RuleOverrides {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_rule: Option<Rule<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_reviewers: Option<Rule<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maybe_as: Option<Rule<Option<String>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict_rule: Option<Rule<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blind: Option<Rule<bool>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verify: Option<Rule<VerifyRule>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_required: Option<Rule<bool>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_second_vote: Option<Rule<bool>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GateCheck {
    pub check: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub n: Option<i64>,
    /// Maßzahl von `agreement_min` (`AGREEMENT_METRICS`); ohne Angabe die Prozent-Übereinstimmung.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metric: Option<String>,
    /// Schwelle einer anderen Maßzahl als Prozent in Hundertsteln, z. B. 80 für 0,80.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_x100: Option<i64>,
    /// `lower`: Geprüft wird die untere Grenze des 95-%-Bootstrap-Intervalls statt des Punktwerts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound: Option<String>,
}

/// Maßzahlen der Übereinstimmung für `agreement_min`. Cohens Kappa und PABAK gelten je Paar; das Gate
/// nimmt das schwächste Paar.
pub const AGREEMENT_METRICS: [&str; 5] = ["percent", "alpha", "cohen", "fleiss", "pabak"];
/// Bootstrap für die untere Grenze eines Gates: fester Seed und feste Zahl an Wiederholungen, damit
/// jeder Rechner dasselbe Ergebnis erhält. Beide stehen auch im `GateEvaluated`.
pub const GATE_SEED: u64 = 20_240_101;
pub const GATE_BOOT: usize = 1000;

impl GateCheck {
    /// Maßzahl, ohne Angabe `percent`.
    pub fn metric(&self) -> &str {
        self.metric.as_deref().unwrap_or("percent")
    }

    /// Schwelle in Zehntausendsteln: 80 % → 8000, Kappa 0,80 → 8000.
    pub fn threshold_x10000(&self) -> i64 {
        match self.metric() {
            "percent" => self.percent.unwrap_or(100) * 100,
            _ => self.min_x100.unwrap_or(100) * 100,
        }
    }

    /// Was das Gate verlangt, als Satzteil: „Übereinstimmung mindestens 80 %“, „Cohens Kappa mindestens
    /// 0,80 (untere Grenze des 95-%-Intervalls)“.
    pub fn requirement(&self) -> String {
        let text = match self.metric() {
            "percent" => tr!("Übereinstimmung mindestens {} %", self.percent.unwrap_or(100)),
            metric => tr!("{} mindestens {}", metric_name(metric), hundredths(self.min_x100.unwrap_or(100))),
        };
        match self.bound.as_deref() {
            Some("lower") => tr!("{} (untere Grenze des 95-%-Intervalls)", text),
            _ => text,
        }
    }
}

/// Die Auswahlregel in wenigen Worten, für Stationstexte.
pub fn rule_text(rules: &Rules) -> String {
    let n = rules.min_reviewers.value;
    match rules.decision_rule.value.as_str() {
        "single_verified" => match rules.verify.value.percent.filter(|_| rules.verify.value.scope == "sample") {
            Some(p) => tr!("eine Stimme je Eintrag, eine zweite Person prüft {} % der Ausschlüsse", p),
            None => tr!("eine Stimme je Eintrag, eine zweite Person prüft alle Ausschlüsse"),
        },
        "liberal" => tr!("{} Stimmen je Eintrag, ein Einschluss genügt", n),
        "unanimous" if n <= 1 => tr!("eine Stimme je Eintrag"),
        _ => tr!("{} Stimmen je Eintrag, Abweichungen werden geklärt", n),
    }
}

/// Name einer Maßzahl der Übereinstimmung.
pub fn metric_name(metric: &str) -> String {
    match metric {
        "alpha" => tr!("Krippendorffs Alpha"),
        "cohen" => tr!("Cohens Kappa"),
        "fleiss" => tr!("Fleiss’ Kappa"),
        "pabak" => tr!("PABAK"),
        _ => tr!("Übereinstimmung"),
    }
}

/// Hundertstel als Dezimalzahl mit zwei Stellen: 80 → „0,80“, -5 → „-0,05“.
fn hundredths(x100: i64) -> String {
    let sign = if x100 < 0 { "-" } else { "" };
    let a = x100.abs();
    tr!("{}{},{}", sign, a / 100, format!("{:02}", a % 100))
}

/// Zehntausendstel als Dezimalzahl mit zwei Stellen, gerundet: 7449 → „0,74“.
fn x10000_text(x10000: i64) -> String {
    let rounded = if x10000 < 0 { -((-x10000 + 50) / 100) } else { (x10000 + 50) / 100 };
    hundredths(rounded)
}

/// Eingangsmenge einer Stufe: alle Einträge, eine Stichprobe oder die Eingeschlossenen einer Station.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Input {
    pub scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_size: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub station: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Station {
    pub key: String,
    pub kind: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gate: Vec<GateCheck>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Input>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<RuleOverrides>,
    /// Mehrere Stufen dürfen gleichzeitig offen sein.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub free_rounds: bool,
    /// Jeder Ausschluss braucht genau einen Hauptgrund (Volltext).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reason_required: bool,
    /// Die Stufe bekommt nur Einträge mit beschafftem Volltext; Nachzügler laufen als weitere Runde.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub requires_fulltext: bool,
    /// Zweck des Formulars einer `form`-Station; ohne Angabe `charting`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<String>,
    /// Vorgabe für Teilmengen: Beim Öffnen einer Runde, die keine Stichprobe ist, wird die Stufe danach
    /// aufgeteilt und die Teile reihum vergeben.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subsets: Option<SubsetPlan>,
}

/// Geplante Aufteilung einer Station: Regel und Zahl der Teile wie bei `SubsetsDefined`, dazu die
/// Personen, die beim Öffnen reihum auf die Teile verteilt werden. Ohne Personen bleiben die Teile
/// zur Selbstwahl.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SubsetPlan {
    pub rule: String,
    pub n: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<Uuid>,
}

/// Änderung einer Station im Einrichtungsassistenten: verwenden oder weglassen, Name und Gate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StationChange {
    pub key: String,
    pub keep: bool,
    pub label: String,
    #[serde(default)]
    pub gate: Vec<GateCheck>,
}

/// Prüfungen, die ein Gate einer Station dieser Art enthalten darf.
pub fn allowed_checks(kind: &str) -> &'static [&'static str] {
    match kind {
        "setup" => &SETUP_CHECKS,
        "screening" => &SCREENING_CHECKS,
        "form" => &FORM_CHECKS,
        _ => &[],
    }
}

/// Was eine Prüfung in der Vorlage voraussetzt: ein Werkzeug oder eine Station mit Volltext. Prüfungen ohne
/// Eintrag gehen in jeder Vorlage.
fn check_needs(check: &str) -> Option<&'static str> {
    match check {
        "citation_search_documented" => Some("citation"),
        "source_types_set" => Some("bundling"),
        "no_unreviewed_retractions" => Some("retractions"),
        "all_fulltext_status" => Some("fulltext"),
        _ => None,
    }
}

impl Template {
    /// Die Prüfungen, die eine Station dieser Art in dieser Vorlage bekommen kann. Eine Prüfung, deren
    /// Werkzeug die Vorlage nicht hat, würde nie erfüllt oder nie gebraucht und wird nicht angeboten.
    pub fn offered_checks(&self, kind: &str) -> Vec<String> {
        let has = |need: &str| {
            self.stations.iter().any(|s| s.tool.as_deref() == Some(need) || (need == "fulltext" && s.requires_fulltext))
        };
        allowed_checks(kind).iter().filter(|check| check_needs(check).is_none_or(has)).map(|c| c.to_string()).collect()
    }
}

/// Regeln einer geplanten Aufteilung; dieselben wie beim Festlegen an einer offenen Stufe.
fn check_subset_plan(plan: &SubsetPlan) -> Check {
    if !SUBSET_RULES.contains(&plan.rule.as_str()) {
        return Err(tr!("Unbekannte Regel für die Aufteilung."));
    }
    if !(2..=MAX_SUBSETS).contains(&plan.n) {
        return Err(tr!("Eine Stufe hat zwischen 2 und {} Teilmengen.", MAX_SUBSETS));
    }
    if plan.seed.is_some_and(|s| s < 0) {
        return Err(tr!("Der Seed ist eine ganze Zahl ab 0."));
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SchemaElement {
    pub key: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Template {
    pub key: String,
    pub name: String,
    pub review_type: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub terms: BTreeMap<String, String>,
    #[serde(default)]
    pub criteria_schema: Vec<SchemaElement>,
    /// Quellenarten zur Auswahl beim Bündeln. Ohne Liste ist die Quellenart freier Text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_types: Vec<SchemaElement>,
    pub rules: Rules,
    pub stations: Vec<Station>,
    /// Startformulare; die Leitung veröffentlicht daraus das erste Formular.
    #[serde(default)]
    pub forms: Vec<Starter>,
    /// Mitgelieferte Instrumente der Bewertung, die die Vorlage anbietet (Schlüssel aus `instruments`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instruments: Vec<String>,
    #[serde(default)]
    pub report: Value,
}

type Check = std::result::Result<(), String>;

fn check_rules(
    decision_rule: Option<&str>,
    min_reviewers: Option<i64>,
    maybe_as: Option<&str>,
    conflict_rule: Option<&str>,
) -> Check {
    if decision_rule.is_some_and(|r| !DECISION_RULES.contains(&r)) {
        return Err(tr!("Unbekannte Auswahlregel „{}“.", decision_rule.unwrap_or_default()));
    }
    if min_reviewers.is_some_and(|n| n < 1) {
        return Err(tr!("Mindestens eine Stimme je Eintrag ist nötig."));
    }
    if maybe_as.is_some_and(|m| !matches!(m, "include" | "exclude")) {
        return Err(tr!("Die Maybe-Regel muss leer, include oder exclude sein."));
    }
    if conflict_rule.is_some_and(|r| !CONFLICT_RULES.contains(&r)) {
        return Err(tr!("Unbekannte Klärungsregel „{}“.", conflict_rule.unwrap_or_default()));
    }
    Ok(())
}

fn check_verify(v: &VerifyRule) -> Check {
    match (v.scope.as_str(), v.percent) {
        ("all", _) => Ok(()),
        ("sample", Some(p)) if (1..=100).contains(&p) => Ok(()),
        _ => Err(tr!("Die Prüfmenge ist „alle Ausschlüsse“ oder ein Anteil zwischen 1 und 100 Prozent.")),
    }
}

impl Template {
    /// Liest eine Vorlage und prüft, dass diese App-Version jeden Teil versteht.
    pub fn parse(value: &Value) -> std::result::Result<Template, String> {
        let template: Template =
            serde_json::from_value(value.clone()).map_err(|e| tr!("Die Vorlage ist nicht lesbar: {}.", e))?;
        template.check()?;
        Ok(template)
    }

    fn check(&self) -> Check {
        if self.key.trim().is_empty() || self.name.trim().is_empty() {
            return Err(tr!("Der Vorlage fehlen Schlüssel oder Name."));
        }
        let r = &self.rules;
        check_rules(
            Some(&r.decision_rule.value),
            Some(r.min_reviewers.value),
            r.maybe_as.value.as_deref(),
            Some(&r.conflict_rule.value),
        )?;
        check_verify(&r.verify.value)?;
        for station in &self.stations {
            if let Some(v) = station.rules.as_ref().and_then(|o| o.verify.as_ref()) {
                check_verify(&v.value)?;
            }
        }
        if self.stations.is_empty() {
            return Err(tr!("Die Vorlage hat keine Stationen."));
        }
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut screening: BTreeSet<&str> = BTreeSet::new();
        for s in &self.stations {
            let name = &s.key;
            if name.trim().is_empty() || s.label.trim().is_empty() {
                return Err(tr!("Einer Station fehlen Schlüssel oder Name."));
            }
            if !seen.insert(name) {
                return Err(tr!("Die Station „{}“ steht doppelt in der Vorlage.", name));
            }
            if !STATION_KINDS.contains(&s.kind.as_str()) {
                return Err(tr!("Station „{}“: unbekannte Art „{}“.", name, s.kind));
            }
            let allowed = allowed_checks(&s.kind);
            if let Some(plan) = &s.subsets {
                if !matches!(s.kind.as_str(), "screening" | "form") {
                    return Err(tr!("Station „{}“: Nur Stationen mit Stufen lassen sich aufteilen.", name));
                }
                check_subset_plan(plan).map_err(|e| tr!("Station „{}“: {}", name, e))?;
            }
            for g in &s.gate {
                if !allowed.contains(&g.check.as_str()) {
                    return Err(tr!("Station „{}“: unbekannte Prüfung „{}“.", name, g.check));
                }
                if g.check == "agreement_min" {
                    check_agreement(g).map_err(|e| tr!("Station „{}“: {}", name, e))?;
                }
                if g.check == "min_writers" && !g.n.is_some_and(|n| n >= 1) {
                    return Err(tr!("Station „{}“: Die Mindestzahl an Personen fehlt.", name));
                }
            }
            if let Some(o) = &s.rules {
                check_rules(
                    o.decision_rule.as_ref().map(|r| r.value.as_str()),
                    o.min_reviewers.as_ref().map(|r| r.value),
                    o.maybe_as.as_ref().and_then(|r| r.value.as_deref()),
                    o.conflict_rule.as_ref().map(|r| r.value.as_str()),
                )
                .map_err(|e| tr!("Station „{}“: {}", name, e))?;
            }
            if s.form.as_deref().is_some_and(|f| !PURPOSES.contains(&f)) {
                return Err(tr!("Station „{}“: unbekannter Zweck des Formulars.", name));
            }
            if let Some(input) = &s.input {
                match input.scope.as_str() {
                    "all" | "sample" => {}
                    "from_station" => {
                        if !input.station.as_deref().is_some_and(|k| screening.contains(k)) {
                            return Err(tr!(
                                "Station „{}“: Die Eingangsstation muss eine frühere Screening-Station sein.",
                                name
                            ));
                        }
                    }
                    other => return Err(tr!("Station „{}“: unbekannter Umfang „{}“.", name, other)),
                }
            }
            if s.requires_fulltext && s.input.as_ref().is_none_or(|i| i.scope != "from_station") {
                return Err(tr!("Station „{}“: Volltexte setzen eine Eingangsstation voraus.", name));
            }
            if s.kind == "screening" {
                screening.insert(name);
            }
        }
        for starter in &self.forms {
            check_starter(starter)?;
        }
        if let Some(unknown) = self.instruments.iter().find(|k| crate::instruments::get(k).is_none()) {
            return Err(tr!("Unbekanntes Instrument „{}“.", unknown));
        }
        Ok(())
    }

    pub fn station(&self, key: &str) -> Option<&Station> {
        self.stations.iter().find(|s| s.key == key)
    }

    /// Stufen ohne Angabe einer Station zählen zur ersten Screening-Station.
    pub fn default_station(&self) -> Option<&Station> {
        self.stations.iter().find(|s| s.kind == "screening")
    }

    /// Regeln einer Station: Vorgaben der Vorlage, überschrieben durch die der Station.
    pub fn rules_for(&self, station: &Station) -> Rules {
        let mut rules = self.rules.clone();
        if let Some(o) = &station.rules {
            if let Some(r) = &o.decision_rule {
                rules.decision_rule = r.clone();
            }
            if let Some(r) = &o.min_reviewers {
                rules.min_reviewers = r.clone();
            }
            if let Some(r) = &o.maybe_as {
                rules.maybe_as = r.clone();
            }
            if let Some(r) = &o.conflict_rule {
                rules.conflict_rule = r.clone();
            }
            if let Some(r) = &o.blind {
                rules.blind = r.clone();
            }
            if let Some(r) = &o.verify {
                rules.verify = r.clone();
            }
            if let Some(r) = &o.reason_required {
                rules.reason_required = r.clone();
            }
            if let Some(r) = &o.ai_second_vote {
                rules.ai_second_vote = r.clone();
            }
        }
        // Verlangt die Station selbst einen Hauptgrund, bleibt es dabei.
        if station.reason_required {
            rules.reason_required = Rule { value: true, editable: false };
        }
        rules
    }

    /// Begriff der Vorlage in der geltenden Sprache, z. B. „Einträge“ oder „Quellen“. Nur für die
    /// Anzeige: Was ins Log geht, nimmt den Begriff aus `terms`.
    pub fn term<'a>(&'a self, key: &'a str) -> &'a str {
        self.terms.get(key).map_or(key, |t| shown_term(t))
    }

    /// Texte für Menschen außer den Begriffen: Namen, Beschreibungen und Beschriftungen.
    fn texts_mut(&mut self) -> Vec<&mut String> {
        let mut out = vec![&mut self.name, &mut self.description];
        out.extend(self.criteria_schema.iter_mut().chain(&mut self.source_types).map(|e| &mut e.label));
        for station in &mut self.stations {
            out.extend([&mut station.label, &mut station.description]);
        }
        for starter in &mut self.forms {
            out.extend(starter_texts_mut(starter));
        }
        out
    }

    /// Kopie der Vorlage für die Anzeige: Texte der mitgelieferten Vorlagen in der geltenden Sprache,
    /// eigene Texte unverändert. Die Kopie darf nie ins Log: Dort steht die Vorlage, wie sie
    /// veröffentlicht wurde, und die mitgelieferten Vorlagen immer in der deutschen Fassung.
    pub fn localized(&self) -> Template {
        let mut out = self.clone();
        for term in out.terms.values_mut() {
            *term = shown_term(term).to_string();
        }
        for text in out.texts_mut() {
            *text = shown(text).to_string();
        }
        out
    }
}

/// Vorsatz, unter dem die Begriffe (`terms`) der mitgelieferten Vorlagen im Katalog stehen, z. B.
/// „Begriff: Quelle“. Begriffe stehen mitten im Satz und brauchen in anderen Sprachen oft eine
/// andere Schreibung als dasselbe Wort als Überschrift.
const TERM_CONTEXT: &str = "Begriff: ";

/// Text einer mitgelieferten Vorlage in der geltenden Sprache. Eigene Texte haben keinen
/// Katalogeintrag und bleiben, wie sie sind.
fn shown(source: &str) -> &str {
    i18n::catalog(i18n::current()).and_then(|c| c.get(source)).map_or(source, String::as_str)
}

fn shown_term(term: &str) -> &str {
    let entry = i18n::catalog(i18n::current()).and_then(|c| c.get(&format!("{TERM_CONTEXT}{term}")));
    entry.map_or(term, String::as_str)
}

fn starter_texts_mut(starter: &mut Starter) -> Vec<&mut String> {
    let mut out = vec![&mut starter.name, &mut starter.source];
    for field in &mut starter.fields {
        out.extend([&mut field.label, &mut field.description, &mut field.group, &mut field.analysis]);
        out.extend(field.options.iter_mut().chain(field.unrated.iter_mut()));
    }
    out
}

/// Startformular für die Anzeige, siehe [`Template::localized`]. Die Leitung veröffentlicht daraus
/// ihr erstes Formular; es steht dann so im Log, wie sie es bestätigt hat.
pub fn localized_starter(starter: &Starter) -> Starter {
    let mut out = starter.clone();
    for text in starter_texts_mut(&mut out) {
        *text = shown(text).to_string();
    }
    out
}

/// Mitgelieferte Vorlagen, in der Reihenfolge der Auswahl beim Anlegen.
pub fn builtin_templates() -> Vec<Template> {
    BUILTIN
        .iter()
        .map(|text| {
            let value: Value = serde_json::from_str(text).expect("mitgelieferte Vorlage ist gültiges JSON");
            Template::parse(&value).expect("mitgelieferte Vorlage ist gültig")
        })
        .collect()
}

pub fn builtin_template(key: &str) -> Option<Template> {
    builtin_templates().into_iter().find(|t| t.key == key)
}

/// Kurzangaben für die Auswahl beim Anlegen.
#[derive(Clone, Debug, Serialize)]
pub struct TemplateInfo {
    pub key: String,
    pub name: String,
    pub review_type: String,
    pub description: String,
    pub stations: Vec<String>,
}

pub fn template_infos() -> Vec<TemplateInfo> {
    builtin_templates()
        .into_iter()
        .map(|t| t.localized())
        .map(|t| TemplateInfo {
            stations: t.stations.iter().map(|s| s.label.clone()).collect(),
            key: t.key,
            name: t.name,
            review_type: t.review_type,
            description: t.description,
        })
        .collect()
}

// ---------------------------------------------------------------- Gates

/// Regeln für `agreement_min`: bekannte Maßzahl, Schwelle im Bereich, `bound` leer oder `lower`.
pub fn check_agreement(g: &GateCheck) -> Result<(), String> {
    let metric = g.metric();
    if !AGREEMENT_METRICS.contains(&metric) {
        return Err(tr!("Unbekannte Maßzahl „{}“.", metric));
    }
    if metric == "percent" {
        if !g.percent.is_some_and(|p| (1..=100).contains(&p)) {
            return Err(tr!("Die Schwelle muss zwischen 1 und 100 Prozent liegen."));
        }
    } else if !g.min_x100.is_some_and(|p| (1..=100).contains(&p)) {
        return Err(tr!("Die Schwelle muss zwischen 0,01 und 1 liegen."));
    }
    if g.bound.as_deref().is_some_and(|b| b != "lower") {
        return Err(tr!("Unbekannte Grenze „{}“.", g.bound.as_deref().unwrap_or_default()));
    }
    Ok(())
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CheckResult {
    pub check: String,
    pub passed: bool,
    pub numerator: i64,
    pub denominator: i64,
    /// Schwelle in Prozent, nur bei `agreement_min` mit der Prozent-Übereinstimmung.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold_percent: Option<i64>,
    /// Anteil in Hundertstel Prozent, abgerundet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent_x100: Option<i64>,
    /// Andere Maßzahl als Prozent (`AGREEMENT_METRICS`); ältere Ergebnisse haben keine und gelten als Prozent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metric: Option<String>,
    /// Punktwert der Maßzahl in Zehntausendsteln, gerundet; fehlt, wenn er nicht bestimmbar ist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_x10000: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold_x10000: Option<i64>,
    /// `lower`: Geprüft wurde die untere Grenze des 95-%-Intervalls (`ci_low_x10000`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ci_low_x10000: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub n_boot: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GateResult {
    pub passed: bool,
    pub checks: Vec<CheckResult>,
}

/// Wertet das Gate einer Screening-Station für eine Stufe aus. `assigned` sind die Einträge der Stufe.
pub fn evaluate_gate(station: &Station, stage: &StageState, assigned: &[String]) -> GateResult {
    let finals = stage.final_decisions();
    let total = assigned.len() as i64;
    let checks: Vec<CheckResult> = station
        .gate
        .iter()
        .map(|g| match g.check.as_str() {
            "agreement_min" => agreement_check(g, stage),
            "all_decided" => {
                let decided = assigned.iter().filter(|r| finals.get(*r).is_some_and(|d| d.decision.is_some())).count();
                CheckResult {
                    check: g.check.clone(),
                    passed: decided as i64 == total,
                    numerator: decided as i64,
                    denominator: total,
                    ..Default::default()
                }
            }
            _ => {
                let open =
                    finals.values().filter(|d| matches!(d.status, "disagreement" | "needs_clarification")).count();
                CheckResult {
                    check: g.check.clone(),
                    passed: open == 0,
                    numerator: open as i64,
                    denominator: total,
                    ..Default::default()
                }
            }
        })
        .collect();
    GateResult { passed: checks.iter().all(|c| c.passed), checks }
}

/// `agreement_min` für eine Stufe. Prozent bleibt bei Zähler und Nenner wie bisher; andere Maßzahlen
/// rechnen über `agreement` und stehen gerundet in Zehntausendsteln im Ergebnis.
fn agreement_check(g: &GateCheck, stage: &StageState) -> CheckResult {
    let votes = stage.stage_votes(&MaybeMode::Stage);
    let (agree, n) = agreement::agreement_counts(&votes);
    let base = CheckResult { check: g.check.clone(), numerator: agree, denominator: n, ..Default::default() };
    let metric = g.metric();
    if metric == "percent" && g.bound.is_none() {
        let threshold = g.percent.unwrap_or(100);
        return CheckResult {
            passed: n > 0 && agree * 100 >= threshold * n,
            threshold_percent: Some(threshold),
            percent_x100: (n > 0).then(|| agree * 10_000 / n),
            ..base
        };
    }
    // Cohen und PABAK: das schwächste Paar zählt, auch für den Bootstrap.
    let weakest = || {
        agreement::cohen_pairs(&votes)
            .into_iter()
            .filter_map(|p| {
                let v = if metric == "pabak" { p.pabak } else { p.kappa };
                v.filter(|v| v.is_finite()).map(|v| (v, p.rater_a, p.rater_b))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    };
    let (value, chosen) = match metric {
        "percent" => (agreement::percent_agreement(&votes).percent_agreement, None),
        "alpha" => (agreement::krippendorff_alpha(&votes).alpha, Some(agreement::Metric::Alpha)),
        "fleiss" => {
            let raters = stage.config.min_reviewers.max(2) as usize;
            (agreement::fleiss_kappa(&votes, raters).kappa, Some(agreement::Metric::Fleiss(raters)))
        }
        _ => match weakest() {
            Some((v, a, b)) => (
                Some(v),
                Some(if metric == "pabak" { agreement::Metric::Pabak(a, b) } else { agreement::Metric::Cohen(a, b) }),
            ),
            None => (None, None),
        },
    };
    let value = value.filter(|v| v.is_finite());
    let threshold = g.threshold_x10000();
    // abgerundet: 0,79996 erreicht 0,80 nicht (die kleine Zugabe fängt nur den Rechenfehler der Gleitkommazahl)
    let x10000 = |v: f64| (v * 10_000.0 + 1e-6).floor() as i64;
    let mut result = CheckResult {
        metric: (metric != "percent").then(|| metric.to_string()),
        value_x10000: value.map(x10000),
        threshold_x10000: Some(threshold),
        threshold_percent: (metric == "percent").then(|| g.percent.unwrap_or(100)),
        percent_x100: (metric == "percent" && n > 0).then(|| agree * 10_000 / n),
        ..base
    };
    let tested = if g.bound.as_deref() == Some("lower") {
        let metric = chosen.unwrap_or(agreement::Metric::Percent);
        let estimate = agreement::bootstrap(&votes, &metric, GATE_BOOT, GATE_SEED, 0.95);
        let low = value.and(estimate.ci_low.filter(|v| v.is_finite()));
        result.bound = Some("lower".into());
        result.ci_low_x10000 = low.map(x10000);
        result.n_boot = Some(GATE_BOOT as i64);
        result.seed = Some(GATE_SEED as i64);
        result.ci_low_x10000
    } else {
        result.value_x10000
    };
    // Sind alle Stimmen gleich, ist Cohens Kappa nicht bestimmbar (kein Zufallsanteil zu trennen). Volle
    // Übereinstimmung erfüllt die Schwelle trotzdem: Ein Pilot nur aus Ausschlüssen bliebe sonst gesperrt.
    let unanimous = metric == "cohen" && value.is_none() && agree == n;
    result.passed = n > 0 && (unanimous || tested.is_some_and(|v| v >= threshold));
    result
}

/// Ergebnis von `agreement_min` in Worten: Wert, Zahl der doppelt bewerteten Einträge und, beim
/// Bootstrap, die untere Grenze.
fn agreement_detail(r: &CheckResult, records: &str) -> String {
    if r.denominator == 0 {
        return tr!("keine doppelt bewerteten {}", records);
    }
    let percent = r.metric.is_none();
    let show = |x10000: i64| if percent { tr!("{} %", tenths(x10000)) } else { x10000_text(x10000) };
    let value = match (r.metric.as_deref(), r.percent_x100.or(r.value_x10000)) {
        (None, Some(v)) => show(v),
        (Some(m), Some(v)) => tr!("{} {}", metric_name(m), show(v)),
        (Some("cohen"), None) if r.numerator == r.denominator => {
            tr!("{} nicht bestimmbar (alle Stimmen gleich, volle Übereinstimmung)", metric_name("cohen"))
        }
        (m, None) => tr!("{} nicht bestimmbar", metric_name(m.unwrap_or("percent"))),
    };
    let mut text = tr!("{} bei {} doppelt bewerteten {}n", value, r.denominator, records);
    if r.bound.as_deref() == Some("lower") {
        text.push_str(&match r.ci_low_x10000 {
            Some(low) => tr!(", untere Grenze {}", show(low)),
            None => tr!(", untere Grenze nicht bestimmbar"),
        });
    }
    text
}

/// Eine Zahl in Hundertstel als Text mit einer Nachkommastelle, z. B. 6800 → „68,0“.
fn tenths(x100: i64) -> String {
    let t = (x100 + 5) / 10;
    tr!("{},{}", t / 10, t % 10)
}

// ---------------------------------------------------------------- Zustand

#[derive(Clone, Debug, Serialize)]
pub struct Override {
    pub station: String,
    pub round: i64,
    pub reason: String,
    pub actor_id: Uuid,
    pub occurred_at: String,
}

/// Vorlage, Gate-Ergebnisse und Übersteuerungen eines Reviews, aus dem Log berechnet.
#[derive(Clone, Debug)]
pub struct Workflow {
    /// 0, wenn das Review keine Vorlage veröffentlicht hat und im freien Ablauf läuft.
    pub version: i64,
    pub template: Template,
    /// Stufe → letztes Gate-Ergebnis.
    pub gates: BTreeMap<Uuid, GateResult>,
    pub overrides: Vec<Override>,
}

/// Was der Ablauf über das Review wissen muss, um `setup`-Stationen zu bewerten.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub criteria_published: bool,
    pub n_writers: i64,
    /// Einträge ohne Dubletten.
    pub n_records: i64,
    pub n_searches: i64,
    /// Mögliche Dubletten, über die noch nicht entschieden ist.
    pub open_duplicates: i64,
    /// Einträge, die einen Volltext brauchen: die Eingeschlossenen der Station vor dem Volltext.
    pub fulltext_needed: i64,
    pub fulltext_retrieved: i64,
    pub fulltext_unavailable: i64,
    /// Suchen und Importe mit der Herkunft „Zitationssuche“.
    pub n_citation_searches: i64,
    /// Davon festgehaltene Suchen mit mehr als 0 gemeldeten Treffern, zu deren neuester Version noch kein Import vorliegt.
    pub n_citation_unimported: i64,
    /// Einträge ohne Dubletten, die in einer Station mit allen Einträgen noch keiner Runde zugeteilt sind.
    pub unassigned_records: i64,
    /// Eingeschlossene Quellen nach dem Bündeln und wie viele davon noch keine Quellenart haben.
    pub n_sources: i64,
    pub sources_without_type: i64,
    /// Prüfung auf Rückzüge: gab es eine, wie viele Einträge der eingeschlossenen Quellen mit DOI hat noch
    /// keine erfasst, und über wie viele schwerwiegende Hinweise ist noch nicht entschieden.
    pub retractions: crate::retractions::RetractionFacts,
    /// Zwecke, für die ein bestätigtes Formular vorliegt.
    pub forms_confirmed: BTreeSet<String>,
    /// Je Formular-Station, die danach fragt: eingeschlossene Quellen, die in keiner ihrer Runden liegen.
    pub sources_without_round: BTreeMap<String, i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CheckView {
    pub check: String,
    pub label: String,
    /// `None`, solange es nichts auszuwerten gibt.
    pub passed: Option<bool>,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct RoundView {
    pub round: i64,
    pub stage_id: Uuid,
    pub name: String,
    pub closed: bool,
    pub gate: Option<GateResult>,
}

#[derive(Clone, Debug, Serialize)]
pub struct StationRef {
    pub key: String,
    pub label: String,
}

/// Voreinstellungen für die nächste Stufe einer Station.
#[derive(Clone, Debug, Serialize)]
pub struct StageDefaults {
    pub name: String,
    pub round: i64,
    pub scope: String,
    pub sample_size: Option<i64>,
    pub source_stage: Option<Uuid>,
    pub rules: Rules,
    pub reason_required: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct StationView {
    pub key: String,
    pub kind: String,
    pub label: String,
    pub description: String,
    pub tool: Option<String>,
    /// `locked`, `open`, `running` oder `done`.
    pub state: &'static str,
    /// Ob diese App-Version die Station schon bearbeiten kann.
    pub available: bool,
    /// Ob die Station spätere Stationen sperrt, solange sie nicht abgeschlossen ist.
    pub blocking: bool,
    pub blocked_by: Vec<StationRef>,
    pub checks: Vec<CheckView>,
    pub rounds: Vec<RoundView>,
    pub overridden: Option<String>,
    pub free_rounds: bool,
    pub defaults: Option<StageDefaults>,
    /// Zweck des Formulars einer `form`-Station (`charting`, `appraisal`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub form: Option<String>,
    /// Vorgabe für Teilmengen, die beim Öffnen einer Runde gilt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subsets: Option<SubsetPlan>,
}

impl Workflow {
    pub fn build(events: &[Event]) -> Workflow {
        let mut sorted: Vec<&Event> = events.iter().collect();
        sorted.sort_by(|a, b| order_key(a).cmp(&order_key(b)));
        let mut published: Option<(i64, Template)> = None;
        let mut gates = BTreeMap::new();
        let mut overrides = Vec::new();
        for e in sorted {
            match e.event_type.as_str() {
                "WorkflowVersionPublished" => {
                    let version = e.payload.get("version").and_then(Value::as_i64).unwrap_or(0);
                    let template = e.payload.get("template").and_then(|t| Template::parse(t).ok());
                    if let Some(template) = template {
                        if published.as_ref().is_none_or(|(v, _)| version >= *v) {
                            published = Some((version, template));
                        }
                    }
                }
                "GateEvaluated" => {
                    let result = serde_json::from_value::<GateResult>(e.payload.clone()).ok();
                    if let (Some(stage), Some(result)) = (e.stage_instance_id, result) {
                        gates.insert(stage, result);
                    }
                }
                "GateOverridden" => overrides.push(Override {
                    station: e.payload_str("station").unwrap_or_default().to_string(),
                    round: e.payload.get("round").and_then(Value::as_i64).unwrap_or(0),
                    reason: e.payload_str("reason").unwrap_or_default().to_string(),
                    actor_id: e.actor_id,
                    occurred_at: e.occurred_at.clone(),
                }),
                _ => {}
            }
        }
        let (version, template) = published.unwrap_or_else(|| {
            (0, builtin_template(FREE_TEMPLATE).expect("die Vorlage „Freier Ablauf“ wird mitgeliefert"))
        });
        Workflow { version, template, gates, overrides }
    }

    pub fn published(&self) -> bool {
        self.version > 0
    }

    /// Station einer Stufe; ohne Angabe oder mit unbekanntem Schlüssel die erste Screening-Station.
    /// Beschreibung einer Station. Der Text der Vorlage nennt deren Schwelle und Regel; hat die Leitung
    /// sie geändert, steht dahinter, was jetzt gilt, damit der Text nicht etwas anderes behauptet.
    fn described(&self, station: &Station) -> String {
        let text = shown(&station.description).to_string();
        let Some(original) = builtin_template(&self.template.key) else { return text };
        let Some(before) = original.station(&station.key) else { return text };
        let agreement = |s: &Station| s.gate.iter().find(|g| g.check == "agreement_min").cloned();
        let mut now = Vec::new();
        if let Some(gate) = agreement(station).filter(|g| agreement(before).as_ref() != Some(g)) {
            now.push(tr!("Gate: {}", gate.requirement()));
        }
        let (was, is) = (original.rules_for(before), self.template.rules_for(station));
        let verify = |r: &Rules| (r.decision_rule.value == "single_verified").then(|| r.verify.value.clone());
        if was.decision_rule.value != is.decision_rule.value
            || was.min_reviewers.value != is.min_reviewers.value
            || verify(&was) != verify(&is)
        {
            now.push(rule_text(&is));
        }
        let mut text = match now.is_empty() {
            true => text,
            false => format!("{} {}", text, tr!("Inzwischen gilt: {}.", now.join("; "))),
        };
        if agreement(station).is_some_and(|g| g.bound.as_deref() == Some("lower")) {
            text.push(' ');
            text.push_str(&tr!("Die untere Grenze des Intervalls erreicht eine kleine Stichprobe nur bei fast vollständiger Übereinstimmung."));
        }
        text
    }

    pub fn station_of(&self, stage: &StageState) -> Option<&Station> {
        stage
            .config
            .station
            .as_deref()
            .and_then(|k| self.template.station(k))
            .filter(|s| matches!(s.kind.as_str(), "screening" | "form"))
            .or_else(|| self.template.default_station())
    }

    fn setup_check(&self, g: &GateCheck, facts: &Facts) -> CheckView {
        let (label, passed, detail) = match g.check.as_str() {
            "criteria_published" => (tr!("Kriterien veröffentlicht"), facts.criteria_published, String::new()),
            "min_writers" => {
                let n = g.n.unwrap_or(1);
                (
                    tr!("Mindestens {} Personen mit Schreibrecht", n),
                    facts.n_writers >= n,
                    tr!("{} vorhanden", facts.n_writers),
                )
            }
            "search_documented" => (
                tr!("Suche dokumentiert"),
                facts.n_searches > 0,
                match facts.n_searches {
                    1 => tr!("1 Suche"),
                    n => tr!("{} Suchen", n),
                },
            ),
            "all_fulltext_status" => (
                tr!("Jeder Volltext beschafft oder als nicht beschaffbar vermerkt"),
                facts.fulltext_needed > 0
                    && facts.fulltext_retrieved + facts.fulltext_unavailable >= facts.fulltext_needed,
                tr!(
                    "{} von {} beschafft, {} nicht beschaffbar",
                    facts.fulltext_retrieved,
                    facts.fulltext_needed,
                    facts.fulltext_unavailable
                ),
            ),
            "citation_search_documented" => (
                tr!("Zitationssuche festgehalten"),
                facts.n_citation_searches > 0 && facts.n_citation_unimported == 0,
                match (facts.n_citation_searches, facts.n_citation_unimported) {
                    (0, _) => tr!("noch keine Suche und kein Import mit dieser Herkunft"),
                    (_, 1) => tr!("Treffer einer Suche noch nicht eingelesen"),
                    (_, n) if n > 1 => tr!("Treffer von {} Suchen noch nicht eingelesen", n),
                    (1, _) => tr!("1 Suche oder Import"),
                    (n, _) => tr!("{} Suchen oder Importe", n),
                },
            ),
            "all_records_assigned" => (
                tr!("Alle {} einer Runde zugeteilt", self.template.term("records")),
                facts.unassigned_records == 0,
                tr!("{} ohne Runde", facts.unassigned_records),
            ),
            "source_types_set" => (
                tr!("Alle eingeschlossenen {} haben eine Quellenart", self.template.term("sources")),
                facts.n_sources > 0 && facts.sources_without_type == 0,
                tr!("{} von {} ohne Quellenart", facts.sources_without_type, facts.n_sources),
            ),
            "no_unreviewed_retractions" => {
                let r = facts.retractions;
                (
                    tr!("Rückzüge geprüft und über jeden entschieden"),
                    r.checked && r.unchecked == 0 && r.open == 0,
                    match (r.checked, r.unchecked, r.open) {
                        (false, _, _) => tr!("noch keine Prüfung"),
                        (_, 0, 0) => tr!("geprüft, nichts offen"),
                        (_, 0, n) => tr!("{} ohne Entscheidung", n),
                        (_, n, 0) => tr!("{} noch nicht geprüft", n),
                        (_, n, m) => tr!("{} noch nicht geprüft, {} ohne Entscheidung", n, m),
                    },
                )
            }
            "no_unresolved_duplicates" => (
                tr!("Mögliche Dubletten entschieden"),
                facts.open_duplicates == 0,
                tr!("{} offen", facts.open_duplicates),
            ),
            _ => (
                tr!("Treffer importiert"),
                facts.n_records > 0,
                format!("{} {}", facts.n_records, self.template.term("records")),
            ),
        };
        CheckView { check: g.check.clone(), label, passed: Some(passed), detail }
    }

    fn screening_check(&self, g: &GateCheck, result: Option<&CheckResult>) -> CheckView {
        let records = self.template.term("records");
        let label = match g.check.as_str() {
            "agreement_min" => g.requirement(),
            "all_decided" => tr!("Alle {} entschieden", records),
            _ => tr!("Keine offenen Konflikte"),
        };
        let detail = match (g.check.as_str(), result) {
            (_, None) => String::new(),
            ("agreement_min", Some(r)) => agreement_detail(r, records),
            ("all_decided", Some(r)) => tr!("{} von {}", r.numerator, r.denominator),
            (_, Some(r)) => tr!("{} offen", r.numerator),
        };
        CheckView { check: g.check.clone(), label, passed: result.map(|r| r.passed), detail }
    }

    /// Prüfungen einer Formular-Station. Die Bestätigung des Formulars und die Frage, ob jede Quelle
    /// in einer Runde liegt, gelten sofort; die übrigen stehen im Gate-Ergebnis der zuletzt
    /// geschlossenen Stufe.
    fn form_check(&self, station: &Station, g: &GateCheck, result: Option<&CheckResult>, facts: &Facts) -> CheckView {
        let sources = self.template.term("sources");
        let (label, passed, detail) = match (g.check.as_str(), result) {
            ("form_confirmed", _) => {
                let confirmed = facts.forms_confirmed.contains(station.form.as_deref().unwrap_or("charting"));
                (tr!("Formular von der Leitung bestätigt"), Some(confirmed), String::new())
            }
            ("all_sources_assigned", _) => {
                let left = facts.sources_without_round.get(&station.key).copied().unwrap_or(0);
                (tr!("Alle {} einer Runde zugeteilt", sources), Some(left == 0), tr!("{} ohne Runde", left))
            }
            ("all_extracted", r) => (
                if station.form.as_deref() == Some("appraisal") {
                    tr!("Alle {} bewertet", sources)
                } else {
                    tr!("Alle {} extrahiert", sources)
                },
                r.map(|r| r.passed),
                r.map(|r| tr!("{} von {}", r.numerator, r.denominator)).unwrap_or_default(),
            ),
            (_, r) => (
                tr!("Keine offenen Abweichungen"),
                r.map(|r| r.passed),
                r.map(|r| tr!("{} offen", r.numerator)).unwrap_or_default(),
            ),
        };
        CheckView { check: g.check.clone(), label, passed, detail }
    }

    /// Stationen der Vorlage mit Zustand. `stages` sind alle Stufen des Reviews in der Reihenfolge
    /// ihrer Eröffnung.
    pub fn stations(&self, facts: &Facts, stages: &[StageState]) -> Vec<StationView> {
        let mut out: Vec<StationView> = Vec::new();
        let mut blockers: Vec<StationRef> = Vec::new();
        for station in &self.template.stations {
            let mut rounds: Vec<RoundView> = stages
                .iter()
                .filter(|s| self.station_of(s).is_some_and(|x| x.key == station.key))
                .map(|s| RoundView {
                    round: s.config.round,
                    stage_id: s.config.id,
                    name: s.config.name.clone(),
                    closed: s.closed,
                    gate: self.gates.get(&s.config.id).cloned(),
                })
                .collect();
            rounds.sort_by_key(|r| r.round);
            let last = rounds.last();
            let last_round = last.map_or(0, |r| r.round);
            let any_open = rounds.iter().any(|r| !r.closed);
            let overridden = self
                .overrides
                .iter()
                .rev()
                .find(|o| o.station == station.key && (station.kind == "setup" || o.round == last_round))
                .map(|o| o.reason.clone());
            let checks: Vec<CheckView> = match station.kind.as_str() {
                "setup" => station.gate.iter().map(|g| self.setup_check(g, facts)).collect(),
                "screening" | "form" => {
                    let result = last.filter(|r| r.closed).and_then(|r| r.gate.as_ref());
                    station
                        .gate
                        .iter()
                        .map(|g| {
                            let result = result.and_then(|r| r.checks.iter().find(|c| c.check == g.check));
                            match station.kind.as_str() {
                                "form" => self.form_check(station, g, result, facts),
                                _ => self.screening_check(g, result),
                            }
                        })
                        .collect()
                }
                _ => Vec::new(),
            };
            let blocking = !station.gate.is_empty();
            let passed = !checks.is_empty() && checks.iter().all(|c| c.passed == Some(true));
            let done = match station.kind.as_str() {
                "setup" => (blocking && passed) || overridden.is_some(),
                "screening" | "form" => match last {
                    None => overridden.is_some(),
                    Some(r) => !any_open && r.closed && (!blocking || passed || overridden.is_some()),
                },
                _ => false,
            };
            let state = if done {
                "done"
            } else if any_open {
                "running"
            } else if !blockers.is_empty() {
                "locked"
            } else if station.kind == "setup" && checks.iter().any(|c| c.passed == Some(true)) {
                "running"
            } else {
                "open"
            };
            let available = match station.kind.as_str() {
                "screening" | "form" => true,
                "setup" => station.tool.as_deref().is_some_and(|t| BUILT_TOOLS.contains(&t)),
                "report" => true,
                _ => false,
            };
            let defaults = matches!(station.kind.as_str(), "screening" | "form").then(|| {
                let input = station.input.as_ref();
                let round = last_round + 1;
                let source_stage = input.and_then(|i| i.station.as_deref()).and_then(|key| {
                    stages
                        .iter()
                        .filter(|s| self.station_of(s).is_some_and(|x| x.key == key))
                        .max_by_key(|s| s.config.round)
                        .map(|s| s.config.id)
                });
                StageDefaults {
                    // Ein Vorschlag in der Sprache der Person, die die Stufe öffnet. Mit der Stufe kommt
                    // der Name ins Log und bleibt dann, wie er ist.
                    name: if round > 1 && !station.free_rounds {
                        tr!("{} (Runde {})", shown(&station.label), round)
                    } else {
                        shown(&station.label).to_string()
                    },
                    round,
                    scope: match input.map(|i| i.scope.as_str()) {
                        Some("from_station") => "from_stage".to_string(),
                        Some(scope) => scope.to_string(),
                        None => "all".to_string(),
                    },
                    sample_size: input.and_then(|i| i.sample_size),
                    source_stage,
                    rules: self.template.rules_for(station),
                    reason_required: self.template.rules_for(station).reason_required.value,
                }
            });
            out.push(StationView {
                key: station.key.clone(),
                kind: station.kind.clone(),
                label: shown(&station.label).to_string(),
                description: self.described(station),
                tool: station.tool.clone(),
                state,
                available,
                blocking,
                blocked_by: if done { Vec::new() } else { blockers.clone() },
                checks,
                rounds,
                overridden,
                free_rounds: station.free_rounds,
                form: (station.kind == "form").then(|| station.form.clone().unwrap_or_else(|| "charting".into())),
                subsets: station.subsets.clone(),
                defaults,
            });
            if blocking && !done {
                blockers.push(StationRef { key: station.key.clone(), label: shown(&station.label).to_string() });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn builtin_templates_are_valid_and_differ() {
        let templates = builtin_templates();
        assert_eq!(
            templates.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(),
            [
                "jbi_scoping",
                "systematic_review",
                "umbrella_review",
                "qualitative_review",
                "rapid_review",
                "state_of_the_art",
                "free"
            ]
        );
        let jbi = &templates[0];
        assert_eq!(jbi.stations.len(), 13);
        let pilot = jbi.station("pilot_title_abstract").unwrap();
        assert_eq!(pilot.gate[0].percent, Some(75));
        // Der Pilot bleibt einstimmig, auch wenn das Review sonst eine andere Regel wählt.
        assert!(!jbi.rules_for(pilot).decision_rule.editable);
        assert!(jbi.rules_for(jbi.station("title_abstract").unwrap()).decision_rule.editable);
        // Der Rapid Review kürzt ab, aber nicht im Pilot: Dort bleiben zwei unabhängige Stimmen.
        // Der Systematic Review bleibt überall doppelt und berichtet nach PRISMA 2020.
        let systematic = &templates[1];
        assert_eq!(
            (systematic.rules.decision_rule.value.as_str(), systematic.rules.decision_rule.editable),
            ("unanimous", false)
        );
        assert_eq!(systematic.station("appraisal").unwrap().form.as_deref(), Some("appraisal"));
        assert_eq!(systematic.report.get("checklist").and_then(Value::as_str), Some("PRISMA 2020"));
        // Umbrella und qualitative Synthese nach JBI: Primärstudien je Review, Befunde mit Belegzitat.
        let umbrella = &templates[2];
        assert_eq!(umbrella.report.get("checklist").and_then(Value::as_str), Some("PRIOR"));
        assert!(umbrella.forms[0].fields.iter().any(|f| f.overlap && f.repeat));
        let qualitative = &templates[3];
        assert_eq!(qualitative.report.get("checklist").and_then(Value::as_str), Some("ENTREQ"));
        assert!(qualitative.forms[0].fields.iter().any(|f| f.kind == "finding" && f.repeat));
        let rapid = &templates[4];
        assert_eq!(rapid.rules.decision_rule.value, "single_verified");
        let pilot = rapid.station("pilot_title_abstract").unwrap();
        let rules = rapid.rules_for(pilot);
        assert_eq!((rules.decision_rule.value.as_str(), rules.decision_rule.editable), ("unanimous", false));
        assert_eq!((rules.min_reviewers.value, rules.blind.value, pilot.gate[0].metric()), (2, true, "cohen"));
        assert_eq!(pilot.gate[0].requirement(), "Cohens Kappa mindestens 0,80");
        for free in &templates[5..] {
            assert!(free.stations.iter().all(|s| s.gate.is_empty()), "{} sperrt nichts", free.key);
            assert_eq!(free.rules.min_reviewers.value, 1);
        }
    }

    #[test]
    fn template_survives_the_log_unchanged() {
        for t in builtin_templates() {
            let value = serde_json::to_value(&t).unwrap();
            assert!(crate::canonical::to_canonical(&value).is_ok(), "keine Gleitkommazahlen in {}", t.key);
            assert_eq!(Template::parse(&value).unwrap(), t);
        }
    }

    #[test]
    fn broken_templates_are_refused() {
        let good = serde_json::to_value(builtin_template("jbi_scoping").unwrap()).unwrap();
        let cases: [(&str, Value, &str); 6] = [
            ("/stations/0/kind", json!("tanz"), "unbekannte Art"),
            ("/stations/0/gate/0/check", json!("mondphase"), "unbekannte Prüfung"),
            ("/stations/1/key", json!("protocol"), "doppelt"),
            ("/rules/decision_rule/value", json!("würfeln"), "Auswahlregel"),
            ("/stations/3/gate/0/percent", json!(140), "zwischen 1 und 100"),
            ("/stations/6/input/station", json!("report"), "frühere Screening-Station"),
        ];
        for (pointer, value, expected) in cases {
            let mut broken = good.clone();
            *broken.pointer_mut(pointer).unwrap() = value;
            let err = Template::parse(&broken).unwrap_err();
            assert!(err.contains(expected), "{pointer}: {err}");
        }
        assert!(Template::parse(&json!({"key": "x"})).unwrap_err().contains("nicht lesbar"));
    }

    /// Jeder Text der mitgelieferten Vorlagen steht in jedem Katalog; Begriffe unter ihrem Vorsatz.
    #[test]
    fn every_check_has_a_label_in_the_ui() {
        // Die Oberfläche beschriftet Prüfungen in `CHECK_LABEL` (Setup.tsx); fehlt einer, stünde der Schlüssel roh da.
        let ui = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../app/src/Setup.tsx")).unwrap();
        let table = ui.split("const CHECK_LABEL").nth(1).unwrap().split("};").next().unwrap();
        for kind in STATION_KINDS {
            for check in allowed_checks(kind) {
                assert!(table.contains(&format!("{check}:")), "Beschriftung fehlt: {check}");
            }
        }
    }

    #[test]
    fn checks_are_offered_only_where_the_template_can_use_them() {
        let rapid = builtin_template("rapid_review").unwrap();
        let offered = rapid.offered_checks("setup");
        assert!(!offered.contains(&"citation_search_documented".to_string()), "{offered:?}");
        assert!(offered.contains(&"no_unreviewed_retractions".to_string()), "{offered:?}");
        let free = builtin_template("free").unwrap();
        let offered = free.offered_checks("setup");
        assert!(!offered.contains(&"no_unreviewed_retractions".to_string()), "{offered:?}");
        assert!(offered.contains(&"criteria_published".to_string()));
        let jbi = builtin_template("jbi_scoping").unwrap();
        assert_eq!(jbi.offered_checks("setup").len(), allowed_checks("setup").len());
    }

    #[test]
    fn template_texts_are_translated() {
        let mut missing = Vec::new();
        for language in &i18n::LANGUAGES[1..] {
            let catalog = i18n::catalog(language.code).unwrap();
            for mut t in builtin_templates() {
                let mut texts: Vec<String> = t.terms.values().map(|term| format!("{TERM_CONTEXT}{term}")).collect();
                texts.extend(t.texts_mut().into_iter().map(|text| text.clone()).filter(|text| !text.is_empty()));
                for text in texts.into_iter().filter(|text| !catalog.contains_key(text)) {
                    missing.push(format!("{} [{}]: {text}", t.key, language.code));
                }
            }
            for mut starter in crate::instruments::all() {
                let texts: Vec<String> = starter_texts_mut(&mut starter).into_iter().map(|t| t.clone()).collect();
                for text in texts.into_iter().filter(|t| !t.is_empty() && !catalog.contains_key(t)) {
                    missing.push(format!("{} [{}]: {text}", starter.key, language.code));
                }
            }
        }
        assert!(missing.is_empty(), "Ohne Übersetzung:\n{}", missing.join("\n"));
    }

    #[test]
    fn view_is_translated_and_the_template_is_not() {
        // Auf Deutsch ist die Ansicht die Vorlage, wie sie im Log steht.
        for t in builtin_templates() {
            assert_eq!(t.localized(), t);
        }
        i18n::with("en", || {
            let mut own = builtin_template("jbi_scoping").unwrap();
            own.name = "Unser Ablauf".into();
            own.stations[0].label = "Eigene Station".into();
            own.terms.insert("records".into(), "Dokumente".into());
            let shown = own.localized();
            // Eigene Texte haben keinen Katalogeintrag und bleiben stehen.
            assert_eq!((shown.name.as_str(), shown.stations[0].label.as_str()), ("Unser Ablauf", "Eigene Station"));
            assert_eq!(shown.term("records"), "Dokumente");
            // Schlüssel und Regeln ändern sich nie, und die Vorlage selbst bleibt deutsch.
            let keys = |t: &Template| t.stations.iter().map(|s| s.key.clone()).collect::<Vec<_>>();
            assert_eq!((keys(&shown), &shown.rules), (keys(&own), &own.rules));
            assert_eq!(builtin_template("jbi_scoping").unwrap().stations[1].label, "Suche");
            assert_eq!(Workflow::build(&[]).template.name, "Freier Ablauf");
        });
    }

    #[test]
    fn tenths_rounds_to_one_decimal() {
        assert_eq!(tenths(6800), "68,0");
        assert_eq!(tenths(7496), "75,0");
        assert_eq!(tenths(10000), "100,0");
        assert_eq!(tenths(333), "3,3");
    }

    #[test]
    fn agreement_gate_names_a_known_measure_and_threshold() {
        let gate = |metric: &str, percent: Option<i64>, min: Option<i64>, bound: Option<&str>| GateCheck {
            check: "agreement_min".into(),
            metric: (!metric.is_empty()).then(|| metric.into()),
            percent,
            min_x100: min,
            bound: bound.map(Into::into),
            n: None,
        };
        assert!(check_agreement(&gate("", Some(75), None, None)).is_ok());
        assert!(check_agreement(&gate("cohen", None, Some(80), Some("lower"))).is_ok());
        assert!(check_agreement(&gate("kappa", None, Some(80), None)).is_err(), "unbekannte Maßzahl");
        assert!(check_agreement(&gate("alpha", Some(80), None, None)).is_err(), "Schwelle in Hundertsteln fehlt");
        assert!(check_agreement(&gate("alpha", None, Some(101), None)).is_err());
        assert!(check_agreement(&gate("", Some(0), None, None)).is_err());
        assert!(check_agreement(&gate("pabak", None, Some(60), Some("upper"))).is_err());
        assert_eq!(gate("", Some(75), None, None).requirement(), "Übereinstimmung mindestens 75 %");
        assert_eq!(
            gate("alpha", None, Some(67), Some("lower")).requirement(),
            "Krippendorffs Alpha mindestens 0,67 (untere Grenze des 95-%-Intervalls)"
        );
        assert_eq!(
            (x10000_text(7449), x10000_text(-512), hundredths(5)),
            ("0,74".into(), "-0,05".into(), "0,05".into())
        );
    }

    /// Ergebnisse von Gates aus älteren Versionen kennen keine Maßzahl und gelten als Prozent.
    #[test]
    fn older_gate_results_read_as_percent() {
        let old = serde_json::json!({"check": "agreement_min", "passed": true, "numerator": 3, "denominator": 4,
            "threshold_percent": 75, "percent_x100": 7500});
        let result: CheckResult = serde_json::from_value(old).unwrap();
        assert_eq!((result.metric.as_deref(), result.value_x10000, result.bound.as_deref()), (None, None, None));
        assert_eq!(agreement_detail(&result, "Einträge"), "75,0 % bei 4 doppelt bewerteten Einträgen");
    }
}
