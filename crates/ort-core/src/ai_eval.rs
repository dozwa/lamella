//! Auswertung der KI-Vorschläge gegen die Entscheidungen der Menschen (#2). Reine Projektion, nichts
//! wird gespeichert.
//!
//! Screening: Jeder Vorschlag (letzter je Eintrag und Person) wird an der finalen Entscheidung der
//! Stufe gemessen (`StageState::final_decisions`), nicht an der Stimme der Person, die ihn sah.
//! Kennzahlen je Modell: Sensitivität, Spezifität und Anteil falscher Ausschlüsse mit Wilson-Intervall,
//! Cohen's Kappa und PABAK mit Perzentil-Bootstrap (fester Seed). Sie stehen immer da, auch bei wenigen
//! Fällen; das Intervall zeigt dann die Unsicherheit.
//!
//! Extraktion: je Feld, wie viele Werte die KI vorschlug, wie viele die Person übernahm und wie viele
//! davon sie danach änderte.
//!
//! Verblindete Stufen bleiben immer außen vor.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use crate::agreement::{self, Estimate, Metric};
use crate::extraction::ExtractionInfo;
use crate::projection::StageState;
use crate::workflow::{GATE_BOOT, GATE_SEED};

/// Ein Anteil `k / n` mit 95-%-Intervall nach Wilson; ohne Fälle leer.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Rate {
    pub k: i64,
    pub n: i64,
    pub value: Option<f64>,
    pub low: Option<f64>,
    pub high: Option<f64>,
}

/// Wilson-Score-Intervall (95 %) für `k` Treffer in `n` Fällen.
pub fn wilson(k: i64, n: i64) -> Rate {
    if n <= 0 {
        return Rate { k, n, ..Default::default() };
    }
    let z = 1.959_963_984_540_054_f64;
    let (kf, nf) = (k as f64, n as f64);
    let p = kf / nf;
    let denominator = 1.0 + z * z / nf;
    let centre = (p + z * z / (2.0 * nf)) / denominator;
    let half = z * (p * (1.0 - p) / nf + z * z / (4.0 * nf * nf)).sqrt() / denominator;
    Rate { k, n, value: Some(p), low: Some((centre - half).max(0.0)), high: Some((centre + half).min(1.0)) }
}

/// Auswertung der Screening-Vorschläge eines Modells in einer Station, über alle ihre Runden.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ScreeningEval {
    pub station: String,
    pub label: String,
    pub model: String,
    /// Alle Vorschläge (je Eintrag und Person der letzte).
    pub n_suggestions: i64,
    /// Ohne finale Entscheidung der Stufe (offen, Konflikt, Klärung).
    pub n_open: i64,
    /// Vorschlag oder finale Entscheidung ist weder Einschluss noch Ausschluss (etwa „vielleicht“).
    pub n_unrated: i64,
    /// KI schließt ein, final eingeschlossen.
    pub true_include: i64,
    /// KI schließt ein, final ausgeschlossen.
    pub false_include: i64,
    /// KI schließt aus, final ausgeschlossen.
    pub true_exclude: i64,
    /// KI schließt aus, final eingeschlossen.
    pub false_exclude: i64,
    /// Anteil der final Eingeschlossenen, die die KI einschloss.
    pub sensitivity: Rate,
    /// Anteil der final Ausgeschlossenen, die die KI ausschloss.
    pub specificity: Rate,
    /// Anteil der Ausschlüsse der KI, die final eingeschlossen sind.
    pub false_exclusions: Rate,
    pub kappa: Estimate,
    pub pabak: Estimate,
}

impl ScreeningEval {
    /// Fälle mit Einschluss oder Ausschluss auf beiden Seiten.
    pub fn n_rated(&self) -> i64 {
        self.true_include + self.false_include + self.true_exclude + self.false_exclude
    }
}

/// Screening-Vorschläge einer Station gegen die finalen Entscheidungen ihrer Stufen, je Modell.
pub fn screening(station: &str, label: &str, stages: &[&StageState]) -> Vec<ScreeningEval> {
    #[derive(Default)]
    struct Tally {
        n: i64,
        open: i64,
        unrated: i64,
        cells: [i64; 4],
        votes: Vec<(String, String, String)>,
    }
    let mut by_model: BTreeMap<&str, Tally> = BTreeMap::new();
    for stage in stages.iter().filter(|s| !s.blind_active()) {
        let finals = stage.final_decisions();
        for ((record, actor), suggestion) in &stage.suggestions {
            let tally = by_model.entry(suggestion.model.as_str()).or_default();
            tally.n += 1;
            let Some(decision) = finals.get(record).and_then(|f| f.decision.as_deref()) else {
                tally.open += 1;
                continue;
            };
            let cell = match (suggestion.suggested.as_str(), decision) {
                ("include", "include") => 0,
                ("include", "exclude") => 1,
                ("exclude", "exclude") => 2,
                ("exclude", "include") => 3,
                _ => {
                    tally.unrated += 1;
                    continue;
                }
            };
            tally.cells[cell] += 1;
            let item = format!("{}/{record}/{actor}", stage.config.id);
            tally.votes.push((item.clone(), "ai".into(), suggestion.suggested.clone()));
            tally.votes.push((item, "final".into(), decision.to_string()));
        }
    }
    by_model
        .into_iter()
        .map(|(model, t)| {
            let [ti, fi, te, fe] = t.cells;
            let estimate = |metric: Metric| agreement::bootstrap(&t.votes, &metric, GATE_BOOT, GATE_SEED, 0.95);
            ScreeningEval {
                station: station.to_string(),
                label: label.to_string(),
                model: model.to_string(),
                n_suggestions: t.n,
                n_open: t.open,
                n_unrated: t.unrated,
                true_include: ti,
                false_include: fi,
                true_exclude: te,
                false_exclude: fe,
                sensitivity: wilson(ti, ti + fe),
                specificity: wilson(te, te + fi),
                false_exclusions: wilson(fe, fe + te),
                kappa: estimate(Metric::Cohen("ai".into(), "final".into())),
                pabak: estimate(Metric::Pabak("ai".into(), "final".into())),
            }
        })
        .collect()
}

/// Zählung je Feld: vorgeschlagen, übernommen, nach der Übernahme geändert.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct FieldEval {
    pub key: String,
    pub label: String,
    pub proposed: i64,
    pub accepted: i64,
    pub changed: i64,
}

/// Auswertung der Extraktionsvorschläge eines Modells in einer Station, über alle ihre Runden.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ExtractionEval {
    pub station: String,
    pub label: String,
    pub model: String,
    /// Vorschläge: je Quelle und Person der letzte.
    pub n_suggestions: i64,
    pub fields: Vec<FieldEval>,
}

impl ExtractionEval {
    pub fn proposed(&self) -> i64 {
        self.fields.iter().map(|f| f.proposed).sum()
    }
    pub fn accepted(&self) -> i64 {
        self.fields.iter().map(|f| f.accepted).sum()
    }
    pub fn changed(&self) -> i64 {
        self.fields.iter().map(|f| f.changed).sum()
    }
}

/// Feld eines Platzes: `feld#3` gehört zu `feld`.
fn base(slot: &str) -> &str {
    slot.split('#').next().unwrap_or(slot)
}

/// Zählt die Vorschläge einer Formular-Stufe je Modell und Feld in `into` ein. `values` sind die eigenen
/// Werte je (Eintrag, Person), wie sie jetzt stehen. Ein übernommener Wert gilt als geändert, wenn der
/// eigene Wert an seinem Platz (bei wiederholbaren Abschnitten: in keinem Eintrag desselben Felds)
/// nicht mehr dem Vorschlag gleicht.
pub(crate) fn count_extractions(
    extractions: &BTreeMap<(String, Uuid), ExtractionInfo>,
    values: &BTreeMap<(String, Uuid), BTreeMap<String, Value>>,
    into: &mut BTreeMap<String, (i64, BTreeMap<String, [i64; 3]>)>,
) {
    for (key, x) in extractions {
        let (n, fields) = into.entry(x.model.clone()).or_default();
        *n += 1;
        let own = values.get(key);
        let accepted = x.accepted.clone().unwrap_or_default();
        for (slot, proposed) in &x.fields {
            let counts = fields.entry(base(slot).to_string()).or_default();
            counts[0] += 1;
            if !accepted.contains(slot) {
                continue;
            }
            counts[1] += 1;
            let kept = match slot.contains('#') {
                true => own.is_some_and(|o| o.iter().any(|(s, v)| base(s) == base(slot) && *v == proposed.value)),
                false => own.and_then(|o| o.get(slot)) == Some(&proposed.value),
            };
            if !kept {
                counts[2] += 1;
            }
        }
    }
}

/// Macht aus den Zählungen die Auswertung einer Station; `labels` nennt die Felder in Formularreihenfolge.
pub(crate) fn extraction(
    station: &str,
    label: &str,
    counted: BTreeMap<String, (i64, BTreeMap<String, [i64; 3]>)>,
    labels: &[(String, String)],
) -> Vec<ExtractionEval> {
    counted
        .into_iter()
        .map(|(model, (n, mut fields))| {
            let mut out: Vec<FieldEval> = Vec::new();
            for (key, name) in labels {
                if let Some([proposed, accepted, changed]) = fields.remove(key) {
                    out.push(FieldEval { key: key.clone(), label: name.clone(), proposed, accepted, changed });
                }
            }
            // Felder, die es in der neuesten Version nicht mehr gibt, stehen mit ihrem Schlüssel am Ende.
            for (key, [proposed, accepted, changed]) in fields {
                out.push(FieldEval { label: key.clone(), key, proposed, accepted, changed });
            }
            ExtractionEval {
                station: station.to_string(),
                label: label.to_string(),
                model,
                n_suggestions: n,
                fields: out,
            }
        })
        .collect()
}

/// Die ganze Auswertung eines Reviews.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct AiEvaluation {
    pub screening: Vec<ScreeningEval>,
    pub extraction: Vec<ExtractionEval>,
}

impl AiEvaluation {
    pub fn is_empty(&self) -> bool {
        self.screening.is_empty() && self.extraction.is_empty()
    }

    /// Langformat für `ki-auswertung.csv`: eine Zeile je Kennzahl.
    pub fn csv(&self) -> String {
        let line = |cells: Vec<String>| {
            cells.iter().map(|c| crate::service::csv_field(c)).collect::<Vec<_>>().join(",") + "\n"
        };
        let number = |v: Option<f64>| v.map(|v| format!("{v:.4}")).unwrap_or_default();
        let mut out = line(
            ["kind", "station", "model", "field", "measure", "value", "ci_low", "ci_high", "k", "n"]
                .map(String::from)
                .into(),
        );
        for e in &self.screening {
            let row = |measure: &str, value: String, low: String, high: String, k: String, n: String| {
                line(vec![
                    "screening".into(),
                    e.label.clone(),
                    e.model.clone(),
                    String::new(),
                    measure.into(),
                    value,
                    low,
                    high,
                    k,
                    n,
                ])
            };
            let count = |measure: &str, n: i64| {
                row(measure, n.to_string(), String::new(), String::new(), String::new(), String::new())
            };
            out.push_str(&count("suggestions", e.n_suggestions));
            out.push_str(&count("open", e.n_open));
            out.push_str(&count("unrated", e.n_unrated));
            out.push_str(&count("true_include", e.true_include));
            out.push_str(&count("false_include", e.false_include));
            out.push_str(&count("true_exclude", e.true_exclude));
            out.push_str(&count("false_exclude", e.false_exclude));
            for (measure, r) in [
                ("sensitivity", &e.sensitivity),
                ("specificity", &e.specificity),
                ("false_exclusions", &e.false_exclusions),
            ] {
                out.push_str(&row(
                    measure,
                    number(r.value),
                    number(r.low),
                    number(r.high),
                    r.k.to_string(),
                    r.n.to_string(),
                ));
            }
            for (measure, est) in [("kappa", &e.kappa), ("pabak", &e.pabak)] {
                out.push_str(&row(
                    measure,
                    number(est.value),
                    number(est.ci_low),
                    number(est.ci_high),
                    String::new(),
                    est.n_items.to_string(),
                ));
            }
        }
        for e in &self.extraction {
            for f in &e.fields {
                for (measure, n) in [("proposed", f.proposed), ("accepted", f.accepted), ("changed", f.changed)] {
                    out.push_str(&line(vec![
                        "extraction".into(),
                        e.label.clone(),
                        e.model.clone(),
                        f.label.clone(),
                        measure.into(),
                        n.to_string(),
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                    ]));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wilson_matches_the_reference_values() {
        // Referenz: statsmodels proportion_confint(8, 10, method="wilson") = (0.4902, 0.9433).
        let r = wilson(8, 10);
        assert_eq!(r.value, Some(0.8));
        assert!((r.low.unwrap() - 0.4902).abs() < 1e-4, "{r:?}");
        assert!((r.high.unwrap() - 0.9433).abs() < 1e-4, "{r:?}");
        let all = wilson(5, 5);
        assert_eq!(all.high, Some(1.0));
        assert!(all.low.unwrap() > 0.5);
        assert_eq!(wilson(0, 0).value, None);
    }
}
