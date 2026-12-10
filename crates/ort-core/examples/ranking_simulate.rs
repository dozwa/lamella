//! Simulation der Relevanzsortierung an einem fertig gescreenten Datensatz, zum Vergleich mit
//! `asreview simulate` und der Verfahren untereinander. Eingabe: JSON `{"texts": [...], "labels": [0|1, ...]}`
//! (Titel und Abstract je Eintrag schon verbunden). Ausgabe: JSON-Liste der Indizes in der Reihenfolge, in
//! der die Einträge gesichtet würden, beginnend mit den Vorab-Einträgen.
//!
//! ```bash
//! cargo run -p ort-core --release --example ranking_simulate -- daten.json 12 345 [seed] [--all] [--vectors v.json]
//! ```
//! `12` ist ein eingeschlossener, `345` ein ausgeschlossener Eintrag zum Start (Index ab 0). Ohne `--all`
//! endet die Simulation, sobald alle Einschlüsse gefunden sind, wie bei ASReview. Mit `--vectors` (JSON-Liste
//! der Bedeutungsvektoren in derselben Reihenfolge) rechnet das Verfahren `semantic`, sonst `classic`.
//!
//! `--classic u4` rechnet `classic` Version 1 (ELAS u4), sonst Version 2 (ELAS u5).
//!
//! Mit `--prior b.json` (Bewertung durch die KI je Eintrag, 0–19 oder null) und `--prior-weight w` zählt die
//! Bewertung als weitere Spalte, mit `--prior-gate auc --prior-min n` nur, solange sie die bisherigen
//! Entscheidungen so gut trennt (`prior` Version 2: 0.70 und 2); `--cold "Suchtext"` beginnt ohne
//! Vorab-Einträge.
//!
//! `ranking_simulate daten.json scores entscheidungen.json` gibt stattdessen die Werte aller Einträge für feste
//! Entscheidungen aus (`{"12": 1, "345": 0}`), zum Vergleich mit scikit-learn.

use std::collections::BTreeMap;

use ort_core::ranking::{rank, scores, Features, Params, CLASSIC, CLASSIC_U5, SEMANTIC};
use serde_json::json;

fn read(path: &str) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(path).expect("Datei lesen")).expect("JSON lesen")
}

/// Nimmt `name wert` aus den Argumenten.
fn flag(args: &mut Vec<String>, name: &str) -> Option<String> {
    let at = args.iter().position(|a| a == name)?;
    args.remove(at);
    (at < args.len()).then(|| args.remove(at))
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let vectors = flag(&mut args, "--vectors");
    // Werte ohne Vektoren: `u4` (classic Version 1) oder `u5` (Version 2).
    let base = match flag(&mut args, "--classic").as_deref() {
        Some("u4") => CLASSIC,
        _ => CLASSIC_U5,
    };
    let prior = flag(&mut args, "--prior");
    let prior_weight: f64 = flag(&mut args, "--prior-weight").map_or(1.0, |w| w.parse().expect("Gewicht"));
    let prior_gate: f64 = flag(&mut args, "--prior-gate").map_or(0.0, |w| w.parse().expect("Schwelle"));
    let prior_min: usize = flag(&mut args, "--prior-min").map_or(0, |w| w.parse().expect("Mindestzahl"));
    // Ohne Vorab-Einträge beginnen; der Suchtext ordnet bis zum ersten Einschluss.
    let cold = flag(&mut args, "--cold");
    let all = args.iter().any(|a| a == "--all");
    args.retain(|a| a != "--all");
    if cold.is_some() {
        // Platzhalter für die beiden Vorab-Einträge.
        args.insert(1, "-".into());
        args.insert(2, "-".into());
    }
    if args.len() < 3 {
        eprintln!("Aufruf: ranking_simulate <daten.json> <einschluss> <ausschluss> [seed] [--all] [--vectors v.json]");
        std::process::exit(2);
    }
    let data = read(&args[0]);
    let texts: Vec<String> =
        data["texts"].as_array().expect("texts").iter().map(|t| t.as_str().unwrap_or("").to_string()).collect();
    let truth: Vec<bool> = data["labels"].as_array().expect("labels").iter().map(|l| l.as_i64() == Some(1)).collect();
    let (features, params): (Features, Params) = match &vectors {
        Some(path) => {
            let v: Vec<Vec<f32>> = serde_json::from_value(read(path)).expect("Vektoren");
            let f = Features::build_with(&texts, SEMANTIC.max_df).with_vectors(&v, SEMANTIC.weight);
            assert!(f.has_vectors(), "Vektoren passen nicht zu den Texten");
            (f, SEMANTIC)
        }
        None => (Features::build_with(&texts, base.max_df), base),
    };
    let (features, params) = match &prior {
        Some(path) => {
            let p: Vec<Option<i64>> = serde_json::from_value(read(path)).expect("Bewertungen");
            (features.with_prior(&p, 19, prior_weight), Params { prior_weight, prior_gate, prior_min, ..params })
        }
        None => (features, params),
    };
    if args[1] == "scores" {
        let given: BTreeMap<String, i64> = serde_json::from_value(read(&args[2])).expect("Entscheidungen");
        let labels: BTreeMap<usize, bool> =
            given.into_iter().map(|(i, l)| (i.parse().expect("Index"), l == 1)).collect();
        let out = json!({ "n_features": features.n_kept(), "scores": scores(&features, &labels, "", 0, params) });
        println!("{out}");
        return;
    }
    let priors: Vec<usize> = match cold {
        Some(_) => Vec::new(),
        None => args[1..3].iter().map(|a| a.parse().expect("Index")).collect(),
    };
    let query = cold.clone().unwrap_or_default();
    let seed: u64 = args.get(3).map(|a| a.parse().expect("Seed")).unwrap_or(0);

    let n_relevant = truth.iter().filter(|t| **t).count();
    let mut labels: BTreeMap<usize, bool> = BTreeMap::new();
    let mut order = Vec::with_capacity(texts.len());
    for i in priors {
        labels.insert(i, truth[i]);
        order.push(i);
    }
    let mut found = labels.values().filter(|l| **l).count();
    while order.len() < texts.len() && (all || found < n_relevant) {
        let next = rank(&features, &labels, &query, seed, params)[0];
        labels.insert(next, truth[next]);
        order.push(next);
        found += truth[next] as usize;
    }
    println!("{}", serde_json::to_string(&order).expect("JSON"));
}
