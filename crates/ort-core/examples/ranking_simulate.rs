//! Simulation der Relevanzsortierung an einem fertig gescreenten Datensatz, zum Vergleich mit
//! `asreview simulate` (ELAS u4). Eingabe: JSON `{"texts": [...], "labels": [0|1, ...]}` (Titel und
//! Abstract je Eintrag schon verbunden). Ausgabe: JSON-Liste der Indizes in der Reihenfolge, in der die
//! Einträge gesichtet würden, beginnend mit den Vorab-Einträgen.
//!
//! ```bash
//! cargo run -p ort-core --release --example ranking_simulate -- daten.json 12 345 [seed] [--all]
//! ```
//! `12` ist ein eingeschlossener, `345` ein ausgeschlossener Eintrag zum Start (Index ab 0). Ohne `--all`
//! endet die Simulation, sobald alle Einschlüsse gefunden sind, wie bei ASReview.

use std::collections::BTreeMap;

use ort_core::ranking::{rank, scores, Features, CLASSIC};
use serde_json::json;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        eprintln!("Aufruf: ranking_simulate <daten.json> <einschluss> <ausschluss> [seed] [--all]");
        std::process::exit(2);
    }
    let data: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&args[0]).expect("Datei lesen")).expect("JSON lesen");
    let texts: Vec<String> =
        data["texts"].as_array().expect("texts").iter().map(|t| t.as_str().unwrap_or("").to_string()).collect();
    let truth: Vec<bool> = data["labels"].as_array().expect("labels").iter().map(|l| l.as_i64() == Some(1)).collect();
    let features = Features::build(&texts);
    if args[1] == "scores" {
        // Werte aller Einträge für feste Entscheidungen (`{"12": 1, "345": 0}`), zum Vergleich mit scikit-learn.
        let given: BTreeMap<String, i64> =
            serde_json::from_slice(&std::fs::read(&args[2]).expect("Datei lesen")).expect("JSON lesen");
        let labels: BTreeMap<usize, bool> =
            given.into_iter().map(|(i, l)| (i.parse().expect("Index"), l == 1)).collect();
        let out = json!({ "n_features": features.n_kept(), "scores": scores(&features, &labels, "", 0, CLASSIC) });
        println!("{out}");
        return;
    }
    let priors: Vec<usize> = args[1..3].iter().map(|a| a.parse().expect("Index")).collect();
    let seed: u64 = args.get(3).filter(|a| !a.starts_with("--")).map(|a| a.parse().expect("Seed")).unwrap_or(0);
    let all = args.iter().any(|a| a == "--all");

    let n_relevant = truth.iter().filter(|t| **t).count();
    let mut labels: BTreeMap<usize, bool> = BTreeMap::new();
    let mut order = Vec::with_capacity(texts.len());
    for i in priors {
        labels.insert(i, truth[i]);
        order.push(i);
    }
    let mut found = labels.values().filter(|l| **l).count();
    while order.len() < texts.len() && (all || found < n_relevant) {
        let next = rank(&features, &labels, "", seed, CLASSIC)[0];
        labels.insert(next, truth[next]);
        order.push(next);
        found += truth[next] as usize;
    }
    println!("{}", serde_json::to_string(&order).expect("JSON"));
}
