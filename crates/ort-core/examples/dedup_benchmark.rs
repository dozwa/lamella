//! Messung der Dublettenerkennung an einem Datensatz mit bekannten Dubletten, etwa den fünf Datensätzen von
//! ASySD (Hair et al. 2023, OSF c9evs). Eingabe: JSON-Liste von Einträgen
//! `{gold, title, authors, year, journal, doi, abstract, volume, issue, pages}`; `gold` ist gleich, wenn zwei
//! Einträge derselbe Artikel sind.
//!
//! ```bash
//! cargo run -p ort-core --release --example dedup_benchmark -- daten.json [weitere.json …]
//! ```
//!
//! Nachgebildet wird die ganze Kette: erst der exakte Abgleich des Imports (`import::dedup_key`: DOI, sonst
//! Titel und Jahr), dann die Vorschläge je Voreinstellung. Gezählt wird wie bei ASySD je Eintrag:
//! Sensitivität = Anteil der Dubletten, die entfernt werden; Spezifität = Anteil der Studien, von denen ein
//! Eintrag bleibt. Zwei Fälle: Die Leitung bestätigt nur die sicheren Paare gesammelt, oder sie entscheidet
//! zusätzlich jedes Paar zum Prüfen richtig (die Obergrenze, mit der Zahl der Paare als Aufwand).

use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use ort_core::duplicates::{candidates, DupRecord, Level, Resolutions, Rules};
use ort_core::import::{dedup_key, normalize_doi, same_work, Item};
use serde_json::{json, Value};
use uuid::Uuid;

struct Groups(Vec<usize>);

impl Groups {
    fn find(&mut self, i: usize) -> usize {
        let mut i = i;
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }
    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.0[a.max(b)] = a.min(b);
        }
    }
}

/// Sensitivität, Spezifität, verbliebene Dubletten und verlorene Studien, wenn je Gruppe der erste Eintrag
/// bleibt.
fn score(groups: &mut Groups, gold: &[usize]) -> (f64, f64, usize, usize) {
    let n = gold.len();
    let studies = gold.iter().collect::<std::collections::BTreeSet<_>>().len();
    let mut kept: Vec<usize> = (0..n).filter(|&i| groups.find(i) == i).collect();
    kept.sort();
    let represented = kept.iter().map(|&i| gold[i]).collect::<std::collections::BTreeSet<_>>().len();
    let lost = studies - represented;
    let left = kept.len() - represented;
    let duplicates = n - studies;
    let sens = (duplicates - left) as f64 / duplicates as f64;
    let spec = (studies - lost) as f64 / studies as f64;
    (sens, spec, left, lost)
}

fn main() {
    let mut out = Vec::new();
    for path in std::env::args().skip(1) {
        let rows: Vec<Value> = serde_json::from_slice(&std::fs::read(&path).expect("Datei lesen")).expect("JSON");
        let s = |r: &Value, k: &str| r[k].as_str().unwrap_or_default().to_string();
        let mut ids: HashMap<String, usize> = HashMap::new();
        let gold: Vec<usize> = rows
            .iter()
            .map(|r| {
                let next = ids.len();
                *ids.entry(s(r, "gold")).or_insert(next)
            })
            .collect();
        // exakter Abgleich wie beim Import: der erste Eintrag mit demselben Schlüssel bleibt
        let mut first: HashMap<String, Vec<usize>> = HashMap::new();
        let mut items: Vec<Item> = Vec::new();
        let old = std::env::var("ALT").is_ok();
        let mut records = Vec::new();
        let mut exact = Groups((0..rows.len()).collect());
        for (i, r) in rows.iter().enumerate() {
            let item = Item {
                title: s(r, "title"),
                authors: s(r, "authors"),
                year: r["year"].as_i64(),
                journal: s(r, "journal"),
                doi: normalize_doi(&s(r, "doi")),
                abstract_text: s(r, "abstract"),
                raw: json!({"volume": s(r, "volume"), "number": s(r, "issue"), "pages": s(r, "pages")}),
                ..Item::default()
            };
            items.push(item.clone());
            let key = dedup_key(&item);
            let id = Uuid::from_u128(i as u128 + 1);
            let duplicate_of = match key.is_empty() {
                true => None,
                false => {
                    let hit = first
                        .get(&key)
                        .and_then(|list| list.iter().copied().find(|&j| old || same_work(&key, &items[j], &item)));
                    match hit {
                        Some(j) => {
                            exact.join(j, i);
                            Some(Uuid::from_u128(j as u128 + 1))
                        }
                        None => {
                            first.entry(key).or_default().push(i);
                            None
                        }
                    }
                }
            };
            records.push(
                DupRecord {
                    id,
                    title: item.title,
                    authors: item.authors,
                    year: item.year,
                    journal: item.journal,
                    abstract_text: item.abstract_text,
                    doi: item.doi,
                    duplicate_of,
                    ..Default::default()
                }
                .with_raw(&item.raw),
            );
        }
        let index = |u: &Uuid| u.as_u128() as usize - 1;
        let (es, ep, eleft, elost) = score(&mut Groups(exact.0.clone()), &gold);
        let name = path.rsplit('/').next().unwrap_or(&path).trim_end_matches(".json").to_string();
        println!(
            "\n{name}: {} Einträge, {} Studien\n  nur Import (exakt): Sensitivität {:.3}, Spezifität {:.4}, {} Dubletten übrig, {} Studien verloren",
            rows.len(),
            ids.len(),
            es,
            ep,
            eleft,
            elost
        );
        let mut presets = BTreeMap::new();
        for preset in ["careful", "standard", "thorough"] {
            let rules = Rules::preset(preset).unwrap();
            let start = Instant::now();
            let found = candidates(&records, &Resolutions::default(), &rules);
            let ms = start.elapsed().as_millis();
            let same = |c: &ort_core::duplicates::Candidate| gold[index(&c.a)] == gold[index(&c.b)];
            let safe: Vec<_> = found.iter().filter(|c| c.level == Level::Safe).collect();
            let check: Vec<_> = found.iter().filter(|c| c.level == Level::Check).collect();
            let safe_wrong = safe.iter().filter(|c| !same(c)).count();
            if std::env::var("ZEIGEN").is_ok() && preset == "standard" {
                for c in safe.iter().filter(|c| !same(c)) {
                    for r in [&records[index(&c.a)], &records[index(&c.b)]] {
                        let t: String = r.title.chars().take(70).collect();
                        let a: String = r.authors.chars().take(30).collect();
                        println!(
                            "    {} | {:?} | {t} | {a} | {} {} {} | {}",
                            gold[index(&r.id)],
                            r.year,
                            r.journal,
                            r.volume,
                            r.pages,
                            r.doi
                        );
                    }
                    println!();
                }
            }
            let check_true = check.iter().filter(|c| same(c)).count();
            let mut g = Groups(exact.0.clone());
            for c in &safe {
                g.join(index(&c.a), index(&c.b));
            }
            let (ss, sp, sleft, slost) = score(&mut g, &gold);
            for c in check.iter().filter(|c| same(c)) {
                g.join(index(&c.a), index(&c.b));
            }
            let (cs, cp, cleft, clost) = score(&mut g, &gold);
            println!(
                "  {preset:9} {ms:>5} ms | sicher {:>5} (falsch {:>3}) | prüfen {:>5} (davon Dubletten {:>5}) | \
                 sicher bestätigt: Sens. {ss:.3}, Spez. {sp:.4}, übrig {sleft}, verloren {slost} | \
                 dazu geprüft: Sens. {cs:.3}, Spez. {cp:.4}, übrig {cleft}, verloren {clost}",
                safe.len(),
                safe_wrong,
                check.len(),
                check_true,
            );
            presets.insert(
                preset,
                json!({"ms": ms, "safe": safe.len(), "safe_wrong": safe_wrong, "check": check.len(),
                    "check_true": check_true, "safe_sens": ss, "safe_spec": sp, "safe_left": sleft, "safe_lost": slost,
                    "all_sens": cs, "all_spec": cp, "all_left": cleft, "all_lost": clost}),
            );
        }
        out.push(json!({"name": name, "records": rows.len(), "studies": ids.len(),
            "exact": {"sens": es, "spec": ep, "left": eleft, "lost": elost}, "presets": presets}));
    }
    eprintln!("{}", serde_json::to_string(&out).unwrap());
}
