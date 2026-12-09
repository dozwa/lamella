//! Was-wäre-wenn-Analyse der Auswahlregeln (#10): wie stark die Auswahl einer Station von der Regel
//! abhängt. Reine Projektion aus den Einzelstimmen, die das Log auch nach der Konfliktlösung behält;
//! nichts wird gespeichert.
//!
//! Verglichen werden Einträge mit finaler Entscheidung (Einschluss oder Ausschluss) und mindestens zwei
//! Stimmen, je Eintrag in der letzten Runde der Station. Vier Lesarten derselben Stimmen:
//!
//! - `liberal`: ein Einschluss genügt.
//! - `strict`: alle müssen einschließen, jeder Konflikt ist ein Ausschluss (einstimmig ohne Klärung).
//! - `first` und `second`: allein die erste bzw. zweite Stimme ([`StageState::ordered_votes`]).
//!
//! Dazu, was die Konfliktlösung entschied und in welche Richtung. Folgestationen werden nicht
//! fortgeschrieben: Ein Eintrag, der unter einer anderen Regel weitergekommen wäre, hat dort keine
//! Stimmen. In die andere Richtung ist die Aussage belastbar und steht in `lost`: wie viele der
//! Einträge, die eine Lesart ausgeschlossen hätte, am Ende des Reviews eingeschlossen sind. Eine
//! Schätzung übersehener Einträge leitet die App daraus nicht ab.
//!
//! Verblindete Stufen bleiben immer außen vor.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use uuid::Uuid;

use crate::projection::StageState;
use crate::tr;

/// Die Lesarten in der Reihenfolge der Ausgabe.
pub const SCENARIOS: [&str; 4] = ["liberal", "strict", "first", "second"];

/// Name einer Lesart für Texte.
pub fn scenario_label(key: &str) -> String {
    match key {
        "liberal" => tr!("Liberale Regel (ein Einschluss genügt)"),
        "strict" => tr!("Alle müssen einschließen (jeder Konflikt ein Ausschluss)"),
        "first" => tr!("Nur die erste Stimme"),
        "second" => tr!("Nur die zweite Stimme"),
        other => other.to_string(),
    }
}

/// Ein Eintrag mit seinen Stimmen und dem, was jede Lesart entschieden hätte.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub stage_id: Uuid,
    pub record_id: String,
    /// Stimmen in ihrer Reihenfolge, „vielleicht“ nach der Regel der Stufe gewertet.
    pub votes: Vec<String>,
    pub actual: String,
    /// Wie die Entscheidung zustande kam (`FinalDecision::status`).
    pub status: String,
    /// Weg der Konfliktlösung, falls es einen Konsens gibt: `discussion`, `third_person` oder `lead`.
    pub method: Option<String>,
    /// Entscheidung je Lesart in der Reihenfolge von [`SCENARIOS`]; `None`, wenn die Stimmen keine hergeben.
    pub scenarios: [Option<String>; 4],
}

impl Row {
    /// Die Stimmen waren sich nicht einig.
    pub fn conflict(&self) -> bool {
        self.votes.iter().any(|v| v != &self.votes[0])
    }

    /// Lesarten, die anders entschieden hätten.
    pub fn changed(&self) -> Vec<&'static str> {
        let differs = |i: &usize| self.scenarios[*i].as_ref().is_some_and(|d| d != &self.actual);
        (0..SCENARIOS.len()).filter(differs).map(|i| SCENARIOS[i]).collect()
    }
}

/// Eine Lesart gegen die tatsächliche Auswahl.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Scenario {
    pub key: String,
    pub label: String,
    pub n_include: i64,
    pub n_exclude: i64,
    /// Tatsächlich ausgeschlossen, in dieser Lesart eingeschlossen.
    pub to_include: i64,
    /// Tatsächlich eingeschlossen, in dieser Lesart ausgeschlossen.
    pub to_exclude: i64,
    /// Von `to_exclude`: am Ende des Reviews eingeschlossen.
    pub lost: i64,
}

/// Was die Konfliktlösung entschied.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Conflicts {
    /// Einträge mit uneinigen Stimmen.
    pub n: i64,
    pub to_include: i64,
    pub to_exclude: i64,
    /// Durch die liberale Regel der Stufe entschieden, ohne Klärung.
    pub by_rule: i64,
    pub discussion: i64,
    pub third_person: i64,
    pub lead: i64,
    /// Einige Stimmen, aber ein Konsens entschied anders.
    pub overruled: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StationSensitivity {
    pub station: String,
    pub label: String,
    /// Auswahlregeln der Runden, aus denen die Einträge stammen.
    pub rules: Vec<String>,
    /// Einträge mit finaler Entscheidung.
    pub n_decided: i64,
    /// Davon mit mindestens zwei Stimmen; nur sie lassen sich vergleichen.
    pub n_compared: i64,
    /// Von den Verglichenen tatsächlich eingeschlossen.
    pub n_included: i64,
    pub conflicts: Conflicts,
    pub scenarios: Vec<Scenario>,
    pub rows: Vec<Row>,
}

fn read(votes: &[String]) -> [Option<String>; 4] {
    let rated = |v: &String| (v == "include" || v == "exclude").then(|| v.clone());
    let liberal = if votes.iter().any(|v| v == "include") {
        Some("include".to_string())
    } else if votes.iter().all(|v| v == "exclude") {
        Some("exclude".to_string())
    } else {
        None
    };
    let strict = if votes.iter().all(|v| v == "include") { "include" } else { "exclude" };
    [liberal, Some(strict.to_string()), votes.first().and_then(rated), votes.get(1).and_then(rated)]
}

/// Auswertung einer Station über ihre Runden (`stages` in der Reihenfolge der Runden); `included` sind
/// die am Ende des Reviews eingeschlossenen Einträge. `None`, wenn sich nichts vergleichen lässt.
pub fn station(
    key: &str,
    label: &str,
    stages: &[&StageState],
    included: &BTreeSet<String>,
) -> Option<StationSensitivity> {
    let mut latest: BTreeMap<String, Option<Row>> = BTreeMap::new();
    let mut rules: BTreeMap<String, &str> = BTreeMap::new();
    for stage in stages.iter().filter(|s| !s.blind_active()) {
        for (record, decision) in stage.final_decisions() {
            let Some(actual) = decision.decision.filter(|d| d == "include" || d == "exclude") else { continue };
            let votes: Vec<String> = stage.ordered_votes(&record).into_iter().map(|v| stage.mapped(v)).collect();
            rules.insert(record.clone(), stage.config.decision_rule.as_str());
            let row = (votes.len() >= 2).then(|| Row {
                stage_id: stage.config.id,
                record_id: record.clone(),
                scenarios: read(&votes),
                votes,
                actual,
                status: decision.status.to_string(),
                method: stage.consensus.get(&record).map(|c| c.method.clone()),
            });
            latest.insert(record, row);
        }
    }
    let n_decided = latest.len() as i64;
    let rows: Vec<Row> = latest.into_values().flatten().collect();
    if rows.is_empty() {
        return None;
    }
    let mut conflicts = Conflicts::default();
    for row in &rows {
        if !row.conflict() {
            conflicts.overruled += i64::from(row.method.is_some() && row.actual != row.votes[0]);
            continue;
        }
        conflicts.n += 1;
        match row.actual.as_str() {
            "include" => conflicts.to_include += 1,
            _ => conflicts.to_exclude += 1,
        }
        match row.method.as_deref() {
            Some("third_person") => conflicts.third_person += 1,
            Some("lead") => conflicts.lead += 1,
            Some(_) => conflicts.discussion += 1,
            None => conflicts.by_rule += 1,
        }
    }
    let scenarios = SCENARIOS
        .iter()
        .enumerate()
        .map(|(i, key)| {
            let mut s = Scenario { key: key.to_string(), label: scenario_label(key), ..Default::default() };
            for row in &rows {
                match (row.scenarios[i].as_deref(), row.actual.as_str()) {
                    (Some("include"), actual) => {
                        s.n_include += 1;
                        s.to_include += i64::from(actual == "exclude");
                    }
                    (Some(_), actual) => {
                        s.n_exclude += 1;
                        if actual == "include" {
                            s.to_exclude += 1;
                            s.lost += i64::from(included.contains(&row.record_id));
                        }
                    }
                    (None, _) => {}
                }
            }
            s
        })
        .collect();
    let used: BTreeSet<&str> = rules.into_values().collect();
    Some(StationSensitivity {
        station: key.to_string(),
        label: label.to_string(),
        rules: used.into_iter().map(String::from).collect(),
        n_decided,
        n_compared: rows.len() as i64,
        n_included: rows.iter().filter(|r| r.actual == "include").count() as i64,
        conflicts,
        scenarios,
        rows,
    })
}

/// Alle verglichenen Einträge als CSV, je Eintrag eine Zeile. `titles` liefert Autoren, Jahr und Titel.
pub fn csv(stations: &[StationSensitivity], titles: &BTreeMap<String, (String, String, String)>) -> String {
    let line =
        |cells: Vec<String>| cells.iter().map(|c| crate::service::csv_field(c)).collect::<Vec<_>>().join(",") + "\n";
    let mut head: Vec<String> = ["station", "record_id", "authors", "year", "title", "votes", "decision", "decided_by"]
        .map(String::from)
        .into();
    head.extend(SCENARIOS.map(String::from));
    head.extend(["changed_under".to_string(), "conflict".to_string()]);
    let mut out = line(head);
    for s in stations {
        for row in &s.rows {
            let (authors, year, title) = titles.get(&row.record_id).cloned().unwrap_or_default();
            let mut cells = vec![
                s.label.clone(),
                row.record_id.clone(),
                authors,
                year,
                title,
                row.votes.join("|"),
                row.actual.clone(),
                row.method.clone().unwrap_or_else(|| row.status.clone()),
            ];
            cells.extend(row.scenarios.iter().map(|d| d.clone().unwrap_or_default()));
            cells.push(row.changed().join("|"));
            cells.push(if row.conflict() { "1".into() } else { "0".into() });
            out.push_str(&line(cells));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::read;

    #[test]
    fn readings_follow_the_votes() {
        let votes = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let some = |v: &str| Some(v.to_string());
        assert_eq!(
            read(&votes(&["include", "exclude"])),
            [some("include"), some("exclude"), some("include"), some("exclude")]
        );
        assert_eq!(
            read(&votes(&["exclude", "exclude"])),
            [some("exclude"), some("exclude"), some("exclude"), some("exclude")]
        );
        assert_eq!(read(&votes(&["include", "include", "exclude"]))[..2], [some("include"), some("exclude")]);
        // „Vielleicht“ ohne Zuordnung ist kein Einschluss; allein entscheidet es nichts.
        assert_eq!(read(&votes(&["maybe", "exclude"])), [None, some("exclude"), None, some("exclude")]);
    }
}
