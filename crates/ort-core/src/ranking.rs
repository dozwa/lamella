//! Relevanzsortierung beim Screening (aktives Lernen) und die Hilfe zum Aufhören. Nur Projektion:
//! Die Sortierung ordnet die Liste, aus der eine Person den nächsten Eintrag bekommt; sie schließt nie
//! etwas aus und zählt nie als Stimme. Im Log steht nur, dass und mit welchem Verfahren die Leitung sie
//! für eine Stufe eingeschaltet hat (`ScreeningRankingSet`), nie ein Wert des Modells.
//!
//! Verfahren `classic`, Version 1, baut das Standardmodell von ASReview nach (ELAS u4, ASReview 2 und 3,
//! `asreview/models/models.py`): Merkmale TF-IDF über Titel und Abstract aus Wörtern und Wortpaaren
//! (Kleinschreibung, Wörter aus mindestens zwei Wortzeichen, `1 + ln(tf)`, idf `ln((1+n)/(1+df)) + 1`,
//! Wörter in mehr als 95 % der Einträge fallen weg, Zeilen L2-normiert), eine lineare SVM mit quadriertem
//! Hinge-Verlust (C = 0,11, Achsenabschnitt als Merkmal mit Wert 1, duale Koordinatenabstiegsmethode nach
//! Hsieh et al. 2008 wie liblinear), Gewichtung „balanced“ mit Verhältnis 9,8 (jeder Einschluss wiegt 1,
//! jeder Ausschluss n₁/(9,8·n₀), dann auf die Summe n skaliert) und als Nächstes der Eintrag mit dem
//! höchsten Wert. Abweichung: Die SVM mischt die Reihenfolge je Durchgang mit festem Seed (ChaCha8), damit
//! die Sortierung auf jedem Rechner gleich ist; ASReview setzt dort keinen Seed.
//!
//! Vor dem ersten Ein- und Ausschluss (Kaltstart): Ohne Einschluss sortiert BM25 (k1 = 1,2, b = 0,75)
//! nach den Schlagwörtern für den Einschluss samt Synonymen und Unterbegriffen aus dem Begriffsverzeichnis;
//! gibt es Ausschlüsse, aber noch keinen Einschluss, gilt dieser Suchtext als ein eingeschlossenes
//! Pseudo-Dokument. Mit Einschlüssen, aber ohne Ausschluss, gelten 100 zufällig gezogene ungesichtete
//! Einträge vorläufig als Ausschlüsse (AutoTAR, Cormack & Grossman 2015), in jeder Lage neu gezogen.
//!
//! Aufhören: der Test von Callaghan & Müller-Hansen (2020, `buscar`) ohne Verzerrungsfaktor. Er prüft die
//! Hypothese „Der Recall liegt unter dem Ziel“ an den zuletzt gesichteten Einträgen als Stichprobe.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, OnceLock};

use rand::seq::SliceRandom;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use regex::Regex;
use serde::Serialize;
use uuid::Uuid;

use crate::error::{conflict, invalid, Result};
use crate::event::sha256_hex;
use crate::projection::{RankingSetting, StageState, VoteInfo};
use crate::service::{require, stage_criteria, Review, MANAGE_ROLES, ROLES};
use crate::tr;
use serde_json::json;

/// Verfahren, die sich einschalten lassen; `off` schaltet aus.
pub const METHODS: [&str; 4] = ["classic", "semantic", "prior", "off"];
/// Version der Verfahren, die diese App rechnet. Ändern sich Werte, kommt eine neue Version.
pub const CLASSIC_VERSION: i64 = 2;
pub const SEMANTIC_VERSION: i64 = 1;
pub const PRIOR_VERSION: i64 = 2;
/// Längster Name eines Modells für Bedeutungsvektoren.
pub const MAX_MODEL: usize = 200;

/// Werte eines Verfahrens: C der SVM, Gewichtung der Einschlüsse, `max_df` der TF-IDF und das Gewicht der
/// Bedeutungsvektoren neben der TF-IDF (0 = ohne).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub c: f64,
    pub ratio: f64,
    pub max_df: f64,
    pub weight: f64,
    /// Gewicht der Bewertung durch die KI (0–1) als eigene Spalte neben den übrigen Merkmalen; 0 = ohne.
    pub prior_weight: f64,
    /// Die Spalte zählt nur, wenn die Bewertung die bisherigen Entscheidungen mindestens so gut trennt
    /// (AUC, 0 = immer) und es von beiden Seiten mindestens `prior_min` Entscheidungen gibt.
    pub prior_gate: f64,
    pub prior_min: usize,
}

/// `classic` Version 1 (ASReview ELAS u4).
pub const CLASSIC: Params =
    Params { c: 0.11, ratio: 9.8, max_df: 0.95, weight: 0.0, prior_weight: 0.0, prior_gate: 0.0, prior_min: 0 };
/// `classic` Version 2 (ASReview ELAS u5, Standard seit ASReview 3.0.9): andere Werte, sonst gleich.
pub const CLASSIC_U5: Params = Params { c: 0.024, ratio: 9.242, max_df: 1.0, ..CLASSIC };
/// `semantic` Version 1 (ASReview ELAS h5, `tfidf-mxbai` aus asreview-dory): TF-IDF und daneben die
/// L2-normierten Bedeutungsvektoren mit Gewicht 0,747.
pub const SEMANTIC: Params = Params { c: 0.0129, ratio: 4.578, max_df: 0.962, weight: 0.747, ..CLASSIC };
/// `prior` Version 1: wie `classic` Version 2; die Bewertung durch die KI (`prior.rs`) ordnet nur, solange
/// es keinen Einschluss gibt, und liefert bis zum ersten Ausschluss die vorläufigen Ausschlüsse (die am
/// niedrigsten bewerteten). Als Spalte der SVM (`prior_weight` > 0) schadete sie in der Simulation mit einem
/// 7B-Modell auf SYNERGY (`docs/pruefung.md`), deshalb Gewicht 0.
pub const PRIOR: Params = Params { prior_weight: 0.0, ..CLASSIC_U5 };
/// `prior` Version 2: wie Version 1, dazu nach dem ersten Einschluss die Bewertung als Spalte der SVM mit
/// Gewicht 0,5, aber nur, solange sie die bisherigen Entscheidungen trennt (`prior_gate`). In der
/// Simulation (`docs/pruefung.md`) hob das WSS@95 mit Qwen 3.5 4B von 0,596 auf 0,681 und auch mit
/// Mistral 7B auf 0,630, das ohne die Schwelle schadete.
pub const PRIOR_V2: Params = Params { prior_weight: 0.5, prior_gate: 0.70, prior_min: 2, ..PRIOR };
const MAX_ITER: usize = 5000;
const TOL: f64 = 1e-4;
/// Wie viele ungesichtete Einträge vorläufig als Ausschluss gelten, solange es keinen echten gibt.
const PSEUDO_EXCLUDES: usize = 100;
const BM25_K1: f64 = 1.2;
const BM25_B: f64 = 0.75;

/// Ziel des Tests fürs Aufhören und die Ziele, für die die Ansicht zeigt, welches sicher erreicht ist.
pub const RECALL_TARGET: f64 = 0.95;
pub const ALPHA: f64 = 0.05;

fn token_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"(?u)\b\w\w+\b").expect("Muster"))
}

/// Wörter eines Texts wie im `TfidfVectorizer` von scikit-learn: kleingeschrieben, je mindestens zwei
/// Wortzeichen.
pub fn tokens(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    token_pattern().find_iter(&lower).map(|m| m.as_str().to_string()).collect()
}

/// Merkmale aller Einträge einer Stufe. Gebaut über alle Einträge, nicht nur die gesichteten (wie ASReview).
pub struct Features {
    /// TF-IDF je Eintrag, dünn und nach Merkmal sortiert, L2-normiert.
    rows: Vec<Vec<(u32, f64)>>,
    /// Wörter (Unigramme) je Eintrag mit Anzahl, für BM25.
    words: Vec<Vec<(u32, u32)>>,
    lengths: Vec<u32>,
    /// Merkmal je Wort oder Wortpaar (Paare als „a b“).
    vocab: HashMap<String, u32>,
    /// idf je Merkmal; `None`, wenn es wegen `max_df` wegfällt.
    idf: Vec<Option<f64>>,
    /// Zahl der Einträge, die ein Wort enthalten (für BM25).
    df: Vec<u32>,
    n_features: u32,
    /// Bedeutungsvektoren je Eintrag hintereinander, L2-normiert und schon mit dem Gewicht malgenommen;
    /// leer ohne.
    dense: Vec<f32>,
    dims: usize,
    /// Bewertung durch die KI je Eintrag, auf 0–1 gebracht (ohne Bewertung der Mittelwert); leer ohne.
    prior: Vec<f64>,
    /// Ob die Bewertung als letzte Spalte in `dense` steht.
    prior_column: bool,
}

/// Eine Zeile für die SVM: TF-IDF und, wenn vorhanden, der Bedeutungsvektor.
#[derive(Clone, Copy)]
struct Row<'a> {
    sparse: &'a [(u32, f64)],
    dense: &'a [f32],
}

fn grams(words: &[String]) -> impl Iterator<Item = String> + '_ {
    words.iter().cloned().chain(words.windows(2).map(|w| format!("{} {}", w[0], w[1])))
}

impl Features {
    /// Merkmale mit `max_df` von `classic` Version 1.
    pub fn build(texts: &[String]) -> Features {
        Features::build_with(texts, CLASSIC.max_df)
    }

    pub fn build_with(texts: &[String], max_df: f64) -> Features {
        let mut vocab: HashMap<String, u32> = HashMap::new();
        let mut counts: Vec<Vec<(u32, u32)>> = Vec::with_capacity(texts.len());
        let mut words: Vec<Vec<(u32, u32)>> = Vec::with_capacity(texts.len());
        let mut lengths = Vec::with_capacity(texts.len());
        for text in texts {
            let toks = tokens(text);
            lengths.push(toks.len() as u32);
            let mut doc: BTreeMap<u32, u32> = BTreeMap::new();
            let mut uni: BTreeMap<u32, u32> = BTreeMap::new();
            for (k, gram) in grams(&toks).enumerate() {
                let next = vocab.len() as u32;
                let id = *vocab.entry(gram).or_insert(next);
                *doc.entry(id).or_default() += 1;
                if k < toks.len() {
                    *uni.entry(id).or_default() += 1;
                }
            }
            counts.push(doc.into_iter().collect());
            words.push(uni.into_iter().collect());
        }
        let n_features = vocab.len() as u32;
        let mut df = vec![0u32; n_features as usize];
        for doc in &counts {
            for (id, _) in doc {
                df[*id as usize] += 1;
            }
        }
        let n = texts.len() as f64;
        let idf: Vec<Option<f64>> = df
            .iter()
            .map(|d| {
                let d = *d as f64;
                (d <= max_df * n || texts.len() < 2).then(|| ((1.0 + n) / (1.0 + d)).ln() + 1.0)
            })
            .collect();
        let rows = counts
            .iter()
            .map(|doc| {
                let mut row: Vec<(u32, f64)> = doc
                    .iter()
                    .filter_map(|(id, tf)| idf[*id as usize].map(|w| (*id, (1.0 + (*tf as f64).ln()) * w)))
                    .collect();
                normalise(&mut row);
                row
            })
            .collect();
        Features {
            rows,
            words,
            lengths,
            vocab,
            idf,
            df,
            n_features,
            dense: Vec::new(),
            dims: 0,
            prior: Vec::new(),
            prior_column: false,
        }
    }

    /// Fügt jedem Eintrag seinen Bedeutungsvektor hinzu (gleiche Reihenfolge wie die Texte, alle gleich
    /// lang), L2-normiert und mit `weight` malgenommen wie `transformer_weights` in scikit-learn.
    pub fn with_vectors(mut self, vectors: &[Vec<f32>], weight: f64) -> Features {
        let dims = vectors.first().map_or(0, Vec::len);
        if vectors.len() != self.rows.len() || dims == 0 || vectors.iter().any(|v| v.len() != dims) {
            return self;
        }
        self.dense = Vec::with_capacity(dims * vectors.len());
        for v in vectors {
            let norm = v.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>().sqrt();
            let scale = if norm > 0.0 { weight / norm } else { 0.0 };
            self.dense.extend(v.iter().map(|x| (f64::from(*x) * scale) as f32));
        }
        self.dims = dims;
        self
    }

    /// Fügt die Bewertung durch die KI hinzu (`scores` je Eintrag auf der Skala 0..=`scale`, `None` = nicht
    /// bewertet und dann wie der Mittelwert). Mit `weight` > 0 wird sie eine weitere Spalte der Merkmale,
    /// sodass die SVM selbst lernt, wie viel sie zählt; vor dem ersten Einschluss ordnet sie allein.
    pub fn with_prior(mut self, scores: &[Option<i64>], scale: i64, weight: f64) -> Features {
        if scores.len() != self.rows.len() || scale <= 0 {
            return self;
        }
        let known: Vec<f64> = scores.iter().flatten().map(|s| (*s).clamp(0, scale) as f64 / scale as f64).collect();
        let mean = if known.is_empty() { 0.5 } else { known.iter().sum::<f64>() / known.len() as f64 };
        self.prior = scores.iter().map(|s| s.map_or(mean, |s| s.clamp(0, scale) as f64 / scale as f64)).collect();
        if weight > 0.0 {
            let d = self.dims;
            let mut dense = Vec::with_capacity((d + 1) * self.rows.len());
            for (i, p) in self.prior.iter().enumerate() {
                dense.extend_from_slice(&self.dense[i * d..(i + 1) * d]);
                dense.push((p * weight) as f32);
            }
            self.dense = dense;
            self.dims = d + 1;
            self.prior_column = true;
        }
        self
    }

    /// Ob eine Bewertung durch die KI dabei ist.
    pub fn has_prior(&self) -> bool {
        !self.prior.is_empty()
    }

    /// Ob Bedeutungsvektoren dabei sind.
    pub fn has_vectors(&self) -> bool {
        self.dims > 0
    }

    /// Zeile ohne die Spalte der Bewertung, wenn `prior` falsch ist (sie steht zuletzt).
    fn row_with(&self, i: usize, prior: bool) -> Row<'_> {
        let d = self.dims;
        let used = d - usize::from(self.prior_column && !prior);
        Row { sparse: &self.rows[i], dense: &self.dense[i * d..i * d + used] }
    }

    /// Zahl aller Merkmale samt Bedeutungsvektor, ohne Achsenabschnitt (und ohne die Bewertung, wenn
    /// `prior` falsch ist).
    fn width_with(&self, prior: bool) -> usize {
        self.n_features as usize + self.dims - usize::from(self.prior_column && !prior)
    }

    /// Wie gut die Bewertung die Entscheidungen trennt (AUC nach Mann-Whitney, Gleichstand halb).
    fn prior_auc(&self, labels: &BTreeMap<usize, bool>) -> f64 {
        let (inc, exc): (Vec<f64>, Vec<f64>) = {
            let (a, b): (Vec<_>, Vec<_>) = labels.iter().partition(|(_, l)| **l);
            (a.iter().map(|(i, _)| self.prior[**i]).collect(), b.iter().map(|(i, _)| self.prior[**i]).collect())
        };
        if inc.is_empty() || exc.is_empty() {
            return 0.5;
        }
        let mut wins = 0.0;
        for a in &inc {
            for b in &exc {
                wins += if a > b {
                    1.0
                } else if a == b {
                    0.5
                } else {
                    0.0
                };
            }
        }
        wins / (inc.len() * exc.len()) as f64
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Zahl der Merkmale, die nach `max_df` bleiben (wie `len(vocabulary_)` in scikit-learn).
    pub fn n_kept(&self) -> usize {
        self.idf.iter().filter(|i| i.is_some()).count()
    }

    /// Ein Text als Zeile im selben Raum, etwa der Suchtext als Pseudo-Dokument; unbekannte Wörter fallen weg.
    fn transform(&self, text: &str) -> Vec<(u32, f64)> {
        let toks = tokens(text);
        let mut doc: BTreeMap<u32, u32> = BTreeMap::new();
        for gram in grams(&toks) {
            if let Some(id) = self.vocab.get(&gram) {
                *doc.entry(*id).or_default() += 1;
            }
        }
        let mut row: Vec<(u32, f64)> = doc
            .into_iter()
            .filter_map(|(id, tf)| self.idf[id as usize].map(|w| (id, (1.0 + (tf as f64).ln()) * w)))
            .collect();
        normalise(&mut row);
        row
    }

    /// BM25 jedes Eintrags für den Suchtext; 0 für Einträge ohne eines seiner Wörter.
    fn bm25(&self, query: &str) -> Vec<f64> {
        let mut terms: Vec<u32> = tokens(query).iter().filter_map(|t| self.vocab.get(t).copied()).collect();
        terms.sort_unstable();
        terms.dedup();
        let n = self.len() as f64;
        let mean = self.lengths.iter().map(|l| *l as f64).sum::<f64>() / n.max(1.0);
        self.words
            .iter()
            .zip(&self.lengths)
            .map(|(doc, len)| {
                terms
                    .iter()
                    .filter_map(|t| doc.binary_search_by_key(t, |(id, _)| *id).ok().map(|at| (t, doc[at].1 as f64)))
                    .map(|(t, tf)| {
                        let d = self.df[*t as usize] as f64;
                        let idf = ((n - d + 0.5) / (d + 0.5) + 1.0).ln();
                        idf * tf * (BM25_K1 + 1.0)
                            / (tf + BM25_K1 * (1.0 - BM25_B + BM25_B * *len as f64 / mean.max(1.0)))
                    })
                    .sum()
            })
            .collect()
    }
}

fn normalise(row: &mut [(u32, f64)]) {
    let norm = row.iter().map(|(_, v)| v * v).sum::<f64>().sqrt();
    if norm > 0.0 {
        row.iter_mut().for_each(|(_, v)| *v /= norm);
    }
}

fn dot(w: &[f64], row: &[(u32, f64)]) -> f64 {
    row.iter().map(|(id, v)| w[*id as usize] * v).sum()
}

/// Skalarprodukt mit einer Zeile; der Bedeutungsvektor sitzt in `w` ab `offset`.
fn dot_row(w: &[f64], row: Row<'_>, offset: usize) -> f64 {
    dot(w, row.sparse) + row.dense.iter().zip(&w[offset..]).map(|(x, wi)| f64::from(*x) * wi).sum::<f64>()
}

/// Lineare SVM mit quadriertem Hinge-Verlust und L2-Regularisierung, dual gelöst (Hsieh et al. 2008, ohne
/// Schrumpfen). `weights` je Beispiel wie `sample_weight` in scikit-learn (C_i = C·w_i). Der letzte
/// Eintrag des Ergebnisses ist der Achsenabschnitt (Merkmal mit Wert 1, mitregularisiert wie liblinear).
fn svm(
    rows: &[Row<'_>],
    labels: &[bool],
    weights: &[f64],
    n_sparse: usize,
    width: usize,
    c: f64,
    seed: u64,
) -> Vec<f64> {
    let bias = width;
    let mut w = vec![0.0; width + 1];
    let mut alpha = vec![0.0; rows.len()];
    let y: Vec<f64> = labels.iter().map(|l| if *l { 1.0 } else { -1.0 }).collect();
    let d: Vec<f64> = weights.iter().map(|wi| 1.0 / (2.0 * c * wi)).collect();
    let q: Vec<f64> = rows
        .iter()
        .zip(&d)
        .map(|(r, d)| {
            r.sparse.iter().map(|(_, v)| v * v).sum::<f64>()
                + r.dense.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>()
                + 1.0
                + d
        })
        .collect();
    let mut order: Vec<usize> = (0..rows.len()).collect();
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    for _ in 0..MAX_ITER {
        order.shuffle(&mut rng);
        let (mut max_pg, mut min_pg) = (f64::NEG_INFINITY, f64::INFINITY);
        for &i in &order {
            let g = y[i] * (dot_row(&w, rows[i], n_sparse) + w[bias]) - 1.0 + d[i] * alpha[i];
            let pg = if alpha[i] == 0.0 { g.min(0.0) } else { g };
            max_pg = max_pg.max(pg);
            min_pg = min_pg.min(pg);
            if pg.abs() > 1e-12 {
                let old = alpha[i];
                alpha[i] = (alpha[i] - g / q[i]).max(0.0);
                let step = (alpha[i] - old) * y[i];
                for (id, v) in rows[i].sparse {
                    w[*id as usize] += step * v;
                }
                for (k, x) in rows[i].dense.iter().enumerate() {
                    w[n_sparse + k] += step * f64::from(*x);
                }
                w[bias] += step;
            }
        }
        if max_pg - min_pg <= TOL {
            break;
        }
    }
    w
}

/// Gewichte „balanced“ von ASReview: Einschluss 1, Ausschluss n₁/(ratio·n₀), skaliert auf die Summe n.
fn balanced(labels: &[bool], ratio: f64) -> Vec<f64> {
    let n1 = labels.iter().filter(|l| **l).count() as f64;
    let n0 = labels.len() as f64 - n1;
    let raw: Vec<f64> = labels.iter().map(|l| if *l { 1.0 } else { n1 / (ratio * n0) }).collect();
    let sum: f64 = raw.iter().sum();
    raw.iter().map(|w| w * labels.len() as f64 / sum).collect()
}

/// Seed aus Text, etwa aus Stufe, Person und Seed der Einstellung.
pub fn seed_of(text: &str) -> u64 {
    u64::from_str_radix(&sha256_hex(text.as_bytes())[..16], 16).unwrap_or(0)
}

/// Rangfolge der Einträge ohne Entscheidung (Indizes in `features`), relevanteste zuerst; Gleichstand bleibt
/// in der Reihenfolge der Stufe.
pub fn rank(features: &Features, labels: &BTreeMap<usize, bool>, query: &str, seed: u64, params: Params) -> Vec<usize> {
    let scores = scores(features, labels, query, seed, params);
    let mut order: Vec<usize> = (0..features.len()).filter(|i| !labels.contains_key(i)).collect();
    order.sort_by(|a, b| scores[*b].partial_cmp(&scores[*a]).unwrap_or(std::cmp::Ordering::Equal));
    order
}

/// Wert jedes Eintrags (Indizes in `features`): je höher, desto eher relevant. `labels` sind die
/// Entscheidungen, aus denen gelernt wird (Index → eingeschlossen), `query` der Suchtext für den Kaltstart.
/// Mit Bedeutungsvektoren in `features` rechnet die SVM über beide Blöcke, sonst nur über die TF-IDF.
pub fn scores(features: &Features, labels: &BTreeMap<usize, bool>, query: &str, seed: u64, params: Params) -> Vec<f64> {
    let unseen: Vec<usize> = (0..features.len()).filter(|i| !labels.contains_key(i)).collect();
    let n1 = labels.values().filter(|l| **l).count();
    let n0 = labels.len() - n1;
    let pseudo_doc;
    // Die Spalte der Bewertung zählt nur, solange sie die bisherigen Entscheidungen trennt.
    let use_prior = features.prior_column
        && (params.prior_gate <= 0.0
            || (n1 >= params.prior_min && n0 >= params.prior_min && features.prior_auc(labels) >= params.prior_gate));
    let mut rows: Vec<Row<'_>> = labels.keys().map(|i| features.row_with(*i, use_prior)).collect();
    let mut ys: Vec<bool> = labels.values().copied().collect();
    if n1 == 0 && features.has_prior() {
        // Ohne Einschluss ordnet die Bewertung durch die KI; Gleichstand löst der Suchtext.
        let bm25 = features.bm25(query);
        let top = bm25.iter().cloned().fold(0.0, f64::max);
        features.prior.iter().zip(&bm25).map(|(p, b)| p + if top > 0.0 { b / top * 1e-3 } else { 0.0 }).collect()
    } else if n1 == 0 && (n0 == 0 || query.trim().is_empty()) {
        // Ohne Einschluss: nach dem Suchtext, sonst in der Reihenfolge der Stufe.
        features.bm25(query)
    } else {
        if n1 == 0 {
            pseudo_doc = features.transform(query);
            rows.push(Row { sparse: &pseudo_doc, dense: &[] });
            ys.push(true);
        }
        if n0 == 0 {
            let mut pool = unseen;
            pool.shuffle(&mut ChaCha8Rng::seed_from_u64(seed ^ labels.len() as u64));
            if features.has_prior() {
                // Mit Bewertung durch die KI: die am niedrigsten bewerteten als vorläufige Ausschlüsse.
                pool.sort_by(|a, b| {
                    features.prior[*a].partial_cmp(&features.prior[*b]).unwrap_or(std::cmp::Ordering::Equal)
                });
            }
            for i in pool.into_iter().take(PSEUDO_EXCLUDES) {
                rows.push(features.row_with(i, use_prior));
                ys.push(false);
            }
        }
        if !ys.iter().any(|y| !*y) {
            features.bm25(query)
        } else {
            let weights = balanced(&ys, params.ratio);
            let n_sparse = features.n_features as usize;
            let width = features.width_with(use_prior);
            let w = svm(&rows, &ys, &weights, n_sparse, width, params.c, seed);
            let bias = w[width];
            (0..features.len()).map(|i| dot_row(&w, features.row_with(i, use_prior), n_sparse) + bias).collect()
        }
    }
}

/// Merkmale einer Stufe für die Dauer des Programms: Gebaut werden sie einmal je Stufe und Bestand an
/// Einträgen, gerechnet wird danach bei jeder Entscheidung nur noch die SVM.
pub fn features_cached(key: &str, build: impl FnOnce() -> Features) -> std::sync::Arc<Features> {
    type Slot = Option<(String, std::sync::Arc<Features>)>;
    static CACHE: OnceLock<Mutex<Slot>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    let mut slot = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((k, f)) = slot.as_ref() {
        if k == key {
            return f.clone();
        }
    }
    let features = std::sync::Arc::new(build());
    *slot = Some((key.to_string(), features.clone()));
    features
}

// ---------------------------------------------------------------- Im Review

/// Was die Stufenseite über die Relevanzsortierung zeigt.
#[derive(Clone, Debug, Serialize)]
pub struct RankingView {
    /// Eingeschaltetes Verfahren; `None`, wenn aus.
    pub method: Option<String>,
    pub version: i64,
    pub seed: i64,
    /// Seit wann die geltende Einstellung gilt.
    pub since: Option<String>,
    /// Ob ich sie ändern darf (Leitung, Screening-Stufe offen).
    pub editable: bool,
    /// Modell der Bedeutungsvektoren bei `semantic`.
    pub model: Option<String>,
    /// Bei `semantic`: wie viele Texte der Stufe auf diesem Rechner schon einen Vektor haben.
    pub vectors: Option<VectorCount>,
    /// Bei `prior`: wie viele Einträge der Stufe eine Bewertung durch die KI haben.
    pub scored: Option<VectorCount>,
    /// Ob die Leitung KI-Funktionen für das Review erlaubt (sonst lässt sich `semantic` nicht einschalten).
    pub ai_allowed: bool,
    /// Test fürs Aufhören über die eigenen Entscheidungen, in der Reihenfolge, in der ich sie traf.
    pub mine: Option<Stopping>,
    /// Derselbe Test über die Entscheidungen der Stufe; erst nach dem Entblinden.
    pub stage: Option<Stopping>,
    /// Ob und wie die Leitung die Sichtung beendet hat.
    pub stop: Option<crate::projection::ScreeningStop>,
}

/// Bedeutungsvektoren einer Stufe auf diesem Rechner.
#[derive(Clone, Debug, Serialize)]
pub struct VectorCount {
    pub done: usize,
    pub total: usize,
}

/// Texte einer Stufe, denen auf diesem Rechner noch ein Vektor fehlt: höchstens `embeddings::BATCH` davon.
#[derive(Clone, Debug)]
pub struct VectorJob {
    pub model: String,
    pub texts: Vec<String>,
    pub missing: usize,
    pub total: usize,
}

/// Werte eines Verfahrens in einer Version.
pub fn params(method: &str, version: i64) -> Option<Params> {
    match (method, version) {
        ("classic", 1) => Some(CLASSIC),
        ("classic", 2) => Some(CLASSIC_U5),
        ("semantic", 1) => Some(SEMANTIC),
        ("prior", 1) => Some(PRIOR),
        ("prior", 2) => Some(PRIOR_V2),
        _ => None,
    }
}

/// Ob eine Entscheidung zum Lernen als Einschluss zählt; „vielleicht“ zählt mit (vorsichtig).
fn as_label(decision: &str) -> Option<bool> {
    match decision {
        "include" | "maybe" => Some(true),
        "exclude" => Some(false),
        _ => None,
    }
}

impl Review {
    /// Schaltet die Relevanzsortierung einer offenen Screening-Stufe ein oder aus (Leitung).
    /// `model` braucht nur `semantic`: das Modell der Bedeutungsvektoren, das jede Person über ihren
    /// KI-Zugang abfragt.
    pub fn set_ranking(&self, stage_id: &Uuid, method: &str, seed: Option<i64>, model: Option<&str>) -> Result<()> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        let stage = self.stage_state(stage_id)?;
        if stage.config.form_id.is_some() {
            return Err(invalid(tr!("Die Relevanzsortierung gibt es nur in Screening-Stufen.")));
        }
        if stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        if !METHODS.contains(&method) {
            return Err(invalid(tr!("Unbekanntes Verfahren der Relevanzsortierung.")));
        }
        let model = model.map(str::trim).filter(|m| !m.is_empty() && method == "semantic");
        if method == "prior" && !state.ai_allowed() {
            return Err(conflict(tr!("Die Leitung hat KI-Funktionen für dieses Review ausgeschaltet.")));
        }
        if method == "semantic" {
            if !state.ai_allowed() {
                return Err(conflict(tr!(
                    "Die Leitung hat KI-Funktionen für dieses Review ausgeschaltet; Bedeutungsvektoren gibt es dann nicht."
                )));
            }
            match model {
                None => return Err(invalid(tr!("Für die Sortierung mit Bedeutungsvektoren fehlt das Modell."))),
                Some(m) if m.chars().count() > MAX_MODEL => {
                    return Err(invalid(tr!("Der Name des Modells ist zu lang.")))
                }
                _ => {}
            }
        }
        let current = stage.ranking.last().filter(|r| r.method != "off");
        if current.map_or("off", |r| r.method.as_str()) == method
            && seed.is_none_or(|s| current.is_some_and(|r| r.seed == s))
            && current.and_then(|r| r.model.as_deref()) == model
        {
            return Ok(());
        }
        let payload = match method {
            "off" => json!({"method": "off"}),
            _ => {
                let seed = seed.unwrap_or_else(|| rand::random::<u32>() as i64);
                if seed < 0 {
                    return Err(invalid(tr!("Der Seed ist eine ganze Zahl ab 0.")));
                }
                match (method, model) {
                    (_, Some(m)) => json!({"method": method, "version": SEMANTIC_VERSION, "seed": seed, "model": m}),
                    ("prior", None) => json!({"method": method, "version": PRIOR_VERSION, "seed": seed}),
                    _ => json!({"method": method, "version": CLASSIC_VERSION, "seed": seed}),
                }
            }
        };
        self.append("ScreeningRankingSet", Some(*stage_id), payload)?;
        Ok(())
    }

    /// Die geltende Einstellung, wenn die Sortierung an ist.
    fn ranking_setting(stage: &StageState) -> Option<&RankingSetting> {
        stage.ranking.last().filter(|r| r.method != "off")
    }

    /// Woraus die Person lernt: In einer verblindeten Stufe nur aus den eigenen Stimmen, sonst aus der
    /// eigenen Stimme, der Entscheidung der Stufe oder, solange es keine gibt, den Stimmen der anderen.
    fn ranking_labels(&self, stage: &StageState) -> BTreeMap<String, bool> {
        let me = self.me.actor_id;
        let mut labels: BTreeMap<String, bool> = BTreeMap::new();
        if !stage.blind_active() {
            for ((record, _), vote) in &stage.votes {
                if let Some(l) = as_label(&stage.mapped(vote)) {
                    let entry = labels.entry(record.clone()).or_insert(l);
                    *entry = *entry || l;
                }
            }
            for (record, decision) in stage.final_decisions() {
                if let Some(l) = decision.decision.as_deref().and_then(as_label) {
                    labels.insert(record, l);
                }
            }
        }
        for ((record, actor), vote) in &stage.votes {
            if *actor == me {
                if let Some(l) = as_label(&vote.decision) {
                    labels.insert(record.clone(), l);
                }
            }
        }
        labels
    }

    /// Suchtext für den Kaltstart: Schlagwörter für den Einschluss mit Synonymen und Unterbegriffen.
    fn ranking_query(&self, stage: &StageState) -> Result<String> {
        let state = self.state()?;
        let criteria = stage_criteria(&state, stage);
        let thesaurus = self.thesaurus()?;
        let mut words: Vec<String> = Vec::new();
        for keyword in &criteria.include_keywords {
            words.push(keyword.trim_end_matches('*').to_string());
            for concept in thesaurus.resolve(keyword) {
                for (c, _) in thesaurus.descendants(&concept.id) {
                    words.extend(c.labels().map(str::to_string));
                }
            }
        }
        Ok(words.join(" "))
    }

    /// Rang jedes Eintrags der Stufe (ID → Platz, 0 zuerst) für mich, wenn die Sortierung an ist.
    /// Eingeschlossen in die Rangfolge sind alle Einträge; wonach ich noch nicht gefragt werde, sortiert
    /// die aufrufende Stelle selbst nach hinten.
    pub(crate) fn ranking_places(&self, stage_id: &Uuid, stage: &StageState) -> Result<Option<HashMap<Uuid, usize>>> {
        let Some(setting) = Self::ranking_setting(stage) else { return Ok(None) };
        let rows = self.store.stage_records(stage_id)?;
        let ids: Vec<Uuid> = rows.iter().map(|r| r.id).collect();
        let texts: Vec<String> = rows.iter().map(|r| format!("{} {}", r.title, r.abstract_text)).collect();
        let mut params = params(&setting.method, setting.version).unwrap_or(CLASSIC_U5);
        // Bedeutungsvektoren nur, wenn alle da sind; sonst wie `classic`, bis sie berechnet sind.
        let vectors = match setting.model.as_deref().filter(|_| params.weight > 0.0) {
            Some(model) => {
                let keys: Vec<String> = texts.iter().map(|t| crate::embeddings::key(t)).collect();
                let found = crate::embeddings::get(model, &keys)?;
                keys.iter().map(|k| found.get(k).cloned()).collect::<Option<Vec<Vec<f32>>>>()
            }
            None => None,
        };
        if params.weight > 0.0 && vectors.is_none() {
            params = CLASSIC_U5;
        }
        // Bewertungen durch die KI, solange die Sortierung sie nutzt; ohne Bewertung zählt der Mittelwert.
        let prior: Option<Vec<Option<i64>>> = (setting.method == "prior" && !stage.prior.is_empty())
            .then(|| ids.iter().map(|id| stage.prior.get(&id.to_string()).copied()).collect());
        // Stufen-IDs sind eindeutig; die Prüfsumme der IDs merkt, wenn sich der Bestand ändert.
        let key = format!(
            "{}:{}:{}:{}:{}",
            stage_id,
            sha256_hex(ids.iter().map(Uuid::to_string).collect::<Vec<_>>().join(",").as_bytes()),
            params.max_df,
            vectors.as_ref().map_or("", |_| setting.model.as_deref().unwrap_or("")),
            prior.as_ref().map_or(String::new(), |p| sha256_hex(format!("{p:?}").as_bytes()))
        );
        let features = features_cached(&key, || {
            let f = Features::build_with(&texts, params.max_df);
            let f = match &vectors {
                Some(v) => f.with_vectors(v, params.weight),
                None => f,
            };
            match &prior {
                Some(p) => f.with_prior(p, crate::prior::SCALE, params.prior_weight),
                None => f,
            }
        });
        let index: HashMap<String, usize> = ids.iter().enumerate().map(|(i, id)| (id.to_string(), i)).collect();
        let labels: BTreeMap<usize, bool> = self
            .ranking_labels(stage)
            .into_iter()
            .filter_map(|(record, l)| index.get(&record).map(|i| (*i, l)))
            .collect();
        let query = self.ranking_query(stage)?;
        let seed = seed_of(&format!("{stage_id}:{}:{}", self.me.actor_id, setting.seed));
        let scores = scores(&features, &labels, &query, seed, params);
        let mut order: Vec<usize> = (0..ids.len()).collect();
        order.sort_by(|a, b| scores[*b].partial_cmp(&scores[*a]).unwrap_or(std::cmp::Ordering::Equal));
        Ok(Some(order.into_iter().enumerate().map(|(place, i)| (ids[i], place)).collect()))
    }

    /// Einstellung der Relevanzsortierung und der Test fürs Aufhören.
    pub fn ranking_view(&self, stage_id: &Uuid) -> Result<RankingView> {
        let state = self.state()?;
        let role = require(&state, &self.me.actor_id, &ROLES)?;
        let stage = self.stage_state(stage_id)?;
        let setting = Self::ranking_setting(&stage);
        let me = self.me.actor_id;
        let total = self.store.stage_keys(stage_id)?.len();
        let mine: Vec<(String, bool)> = {
            let mut own: Vec<(&VoteInfo, bool)> = stage
                .votes
                .iter()
                .filter(|((_, a), _)| *a == me)
                .filter_map(|(_, v)| as_label(&v.decision).map(|l| (v, l)))
                .collect();
            own.sort_by_key(|(v, _)| v.at.clone());
            own.into_iter().map(|(v, l)| (v.at.clone(), l)).collect()
        };
        let stage_seen = (!stage.blind_active()).then(|| stage_labels(&stage));
        let labels: Vec<bool> = mine.into_iter().map(|(_, l)| l).collect();
        let vectors = match setting.and_then(|r| r.model.as_deref()) {
            Some(model) => {
                let keys: Vec<String> = self
                    .store
                    .stage_records(stage_id)?
                    .iter()
                    .map(|r| crate::embeddings::key(&format!("{} {}", r.title, r.abstract_text)))
                    .collect();
                let found = crate::embeddings::get(model, &keys)?;
                Some(VectorCount { done: keys.iter().filter(|k| found.contains_key(*k)).count(), total: keys.len() })
            }
            None => None,
        };
        let scored = match setting.filter(|r| r.method == "prior") {
            Some(_) => {
                let ids = self.store.stage_keys(stage_id)?;
                let done = ids.iter().filter(|k| stage.prior.contains_key(&k.id.to_string())).count();
                Some(VectorCount { done, total: ids.len() })
            }
            None => None,
        };
        Ok(RankingView {
            scored,
            model: setting.and_then(|r| r.model.clone()),
            vectors,
            ai_allowed: state.ai_allowed(),
            method: setting.map(|r| r.method.clone()),
            version: setting.map_or(0, |r| r.version),
            seed: setting.map_or(0, |r| r.seed),
            since: setting.map(|r| r.at.clone()),
            editable: MANAGE_ROLES.contains(&role) && !stage.closed && stage.config.form_id.is_none(),
            mine: (!labels.is_empty()).then(|| stopping(&labels, total)),
            stage: stage_seen.filter(|s| !s.is_empty()).map(|s| stopping(&s, total)),
            stop: stage.stop.clone(),
        })
    }

    /// Die Leitung beendet die Sichtung einer offenen Screening-Stufe, bevor alle Einträge gesichtet
    /// sind (`stop`), mit Begründung; oder nimmt das zurück. Festgehalten wird der Stand des Tests fürs
    /// Aufhören über die Entscheidungen der Stufe. Danach zählen Einträge ohne jede Stimme im Bericht als
    /// „nicht gesichtet“ statt als offen. Die Stufe bleibt offen, bis die Leitung sie schließt.
    pub fn stop_screening(&self, stage_id: &Uuid, stop: bool, reason: &str) -> Result<()> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        let stage = self.stage_state(stage_id)?;
        if stage.config.form_id.is_some() {
            return Err(invalid(tr!("Die Sichtung lässt sich nur in Screening-Stufen beenden.")));
        }
        if stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        if !stop {
            if stage.stop.is_none() {
                return Ok(());
            }
            self.append("ScreeningStopped", Some(*stage_id), json!({"stopped": false}))?;
            return Ok(());
        }
        if stage.blind_active() {
            return Err(conflict(tr!(
                "Die Stufe ist noch verblindet. Entblinde sie zuerst; der Test fürs Aufhören braucht die Entscheidungen der Stufe."
            )));
        }
        let reason = reason.trim();
        if reason.is_empty() {
            return Err(invalid(tr!("Bitte begründe, warum die Sichtung endet.")));
        }
        let total = self.store.stage_keys(stage_id)?.len();
        let seen = stage_labels(&stage);
        let test = stopping(&seen, total);
        let mut payload = json!({
            "stopped": true,
            "reason": reason,
            "n_seen": test.n_seen as i64,
            "n_total": test.n_total as i64,
            "n_included": test.n_included as i64,
        });
        if let Some(r) = test.recall_at_least {
            payload["recall_at_least"] = json!(r);
        }
        self.append("ScreeningStopped", Some(*stage_id), payload)?;
        Ok(())
    }
}

/// Die Entscheidungen der Stufe als ein/aus, in der Reihenfolge der ersten Stimme je Eintrag.
fn stage_labels(stage: &StageState) -> Vec<bool> {
    let mut first: BTreeMap<&str, &str> = BTreeMap::new();
    for ((record, _), vote) in &stage.votes {
        let at = first.entry(record.as_str()).or_insert(vote.at.as_str());
        if vote.at.as_str() < *at {
            *at = vote.at.as_str();
        }
    }
    let finals = stage.final_decisions();
    let mut seen: Vec<(&str, bool)> = finals
        .iter()
        .filter_map(|(r, f)| {
            let l = f.decision.as_deref().and_then(as_label)?;
            Some((first.get(r.as_str()).copied().unwrap_or(""), l))
        })
        .collect();
    seen.sort();
    seen.into_iter().map(|(_, l)| l).collect()
}

impl Review {
    /// Texte der Stufe, denen auf diesem Rechner noch ein Bedeutungsvektor fehlt, für die nächste Anfrage.
    /// Nur bei `semantic` und solange die Leitung KI-Funktionen erlaubt.
    pub fn ranking_vector_job(&self, stage_id: &Uuid) -> Result<VectorJob> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &ROLES)?;
        if !state.ai_allowed() {
            return Err(conflict(tr!(
                "Die Leitung hat KI-Funktionen für dieses Review ausgeschaltet; Bedeutungsvektoren gibt es dann nicht."
            )));
        }
        let stage = self.stage_state(stage_id)?;
        let Some(model) = Self::ranking_setting(&stage).and_then(|r| r.model.clone()) else {
            return Err(invalid(tr!("In dieser Stufe sortiert die Liste nicht mit Bedeutungsvektoren.")));
        };
        let mut texts: Vec<String> =
            self.store.stage_records(stage_id)?.iter().map(|r| format!("{} {}", r.title, r.abstract_text)).collect();
        let total = texts.len();
        let keys: Vec<String> = texts.iter().map(|t| crate::embeddings::key(t)).collect();
        let found = crate::embeddings::get(&model, &keys)?;
        let mut seen = std::collections::HashSet::new();
        texts = texts
            .into_iter()
            .zip(keys)
            .filter(|(_, k)| !found.contains_key(k) && seen.insert(k.clone()))
            .map(|(t, _)| t)
            .collect();
        let missing = texts.len();
        texts.truncate(crate::embeddings::BATCH);
        Ok(VectorJob { model, texts, missing, total })
    }
}

// ---------------------------------------------------------------- Aufhören

/// ln(k!) für k = 0..=n.
fn ln_factorials(n: usize) -> Vec<f64> {
    let mut out = Vec::with_capacity(n + 1);
    out.push(0.0);
    for k in 1..=n {
        out.push(out[k - 1] + (k as f64).ln());
    }
    out
}

/// P(X ≤ k) für X hypergeometrisch: Population `m`, darin `big_k` Treffer, `n` Ziehungen.
fn hypergeom_cdf(k: usize, m: usize, big_k: usize, n: usize, lf: &[f64]) -> f64 {
    let ln_choose = |a: usize, b: usize| lf[a] - lf[b] - lf[a - b];
    let low = (n + big_k).saturating_sub(m);
    let high = k.min(big_k).min(n);
    if high < low {
        return 0.0;
    }
    let total = ln_choose(m, n);
    let sum: f64 = (low..=high).map(|j| (ln_choose(big_k, j) + ln_choose(m - big_k, n - j) - total).exp()).sum();
    sum.min(1.0)
}

/// p-Wert für die Hypothese „Recall unter `target`“ (Callaghan & Müller-Hansen 2020, buscar, ohne
/// Verzerrung). `seen` sind die Entscheidungen in der Reihenfolge, in der gesichtet wurde (eingeschlossen =
/// true), `total` die Zahl aller Einträge. `None`, solange nichts eingeschlossen ist.
pub fn p_below(seen: &[bool], total: usize, target: f64) -> Option<f64> {
    let r_seen = seen.iter().filter(|s| **s).count();
    if r_seen == 0 || seen.is_empty() || total < seen.len() {
        return None;
    }
    let lf = ln_factorials(total);
    let n = seen.len();
    let mut k = 0usize;
    let mut best = 1.0f64;
    // Urne i: die letzten i gesichteten Einträge.
    for i in 1..=n {
        if seen[n - i] {
            k += 1;
        }
        let k_hat = (r_seen as f64 / target + 1.0 - (r_seen - k) as f64).floor();
        let m = total - (n - i);
        if k_hat < 0.0 {
            continue;
        }
        let k_hat = (k_hat as usize).min(m);
        best = best.min(hypergeom_cdf(k, m, k_hat, i, &lf));
    }
    Some(best)
}

/// Was der Test fürs Aufhören über einen Stand sagt.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Stopping {
    /// Gesichtete Einträge und darunter eingeschlossene.
    pub n_seen: usize,
    pub n_included: usize,
    pub n_total: usize,
    /// p-Wert für „Recall unter 95 %“ in Zehntausendsteln; `None` ohne Einschluss.
    pub p_x10000: Option<i64>,
    /// Ob die Hypothese bei α = 5 % abgelehnt ist: Mit 95 % Konfidenz sind mindestens 95 % gefunden.
    pub reached: bool,
    /// Höchster Recall in Prozent (50 bis 99), der mit 95 % Konfidenz erreicht ist; `None`, wenn nicht einmal 50 %.
    pub recall_at_least: Option<i64>,
    /// Ausschlüsse in Folge seit dem letzten Einschluss; nur ein Hinweis, kein Kriterium.
    pub since_last_include: usize,
}

pub fn stopping(seen: &[bool], total: usize) -> Stopping {
    let p = p_below(seen, total, RECALL_TARGET);
    let recall_at_least = (50..=99).rev().find(|r| p_below(seen, total, *r as f64 / 100.0).is_some_and(|p| p < ALPHA));
    Stopping {
        n_seen: seen.len(),
        n_included: seen.iter().filter(|s| **s).count(),
        n_total: total,
        p_x10000: p.map(|p| (p * 10000.0).round() as i64),
        reached: p.is_some_and(|p| p < ALPHA),
        recall_at_least,
        since_last_include: seen.iter().rev().take_while(|s| !**s).count(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts() -> Vec<String> {
        let mut out = Vec::new();
        for i in 0..40 {
            out.push(format!("Physical activity intervention for older adults, trial {i}"));
            out.push(format!("Soil nitrogen in maize fields under irrigation, plot {i}"));
        }
        out
    }

    #[test]
    fn ai_rating_counts_after_the_first_inclusion_only_while_it_fits_the_decisions() {
        let t = texts();
        // Gerade Indizes sind Bewegung (relevant), ungerade Mais.
        let labels = BTreeMap::from([(0, true), (2, true), (1, false), (3, false), (5, false)]);
        let plain = Features::build_with(&t, PRIOR_V2.max_df).with_prior(&vec![None; t.len()], 19, 0.0);
        let without = scores(&plain, &labels, "", 3, PRIOR);
        // Eine Bewertung, die den Entscheidungen widerspricht, zählt nicht: wie ohne Spalte.
        let wrong: Vec<Option<i64>> = (0..t.len()).map(|i| Some(if i % 2 == 0 { 2 } else { 17 })).collect();
        let f = Features::build_with(&t, PRIOR_V2.max_df).with_prior(&wrong, 19, PRIOR_V2.prior_weight);
        assert!(f.prior_auc(&labels) < PRIOR_V2.prior_gate);
        assert_eq!(scores(&f, &labels, "", 3, PRIOR_V2), without);
        // Eine passende zählt mit, aber erst ab zwei Ein- und zwei Ausschlüssen.
        let right: Vec<Option<i64>> = (0..t.len()).map(|i| Some(if i % 2 == 0 { 17 } else { 2 })).collect();
        let f = Features::build_with(&t, PRIOR_V2.max_df).with_prior(&right, 19, PRIOR_V2.prior_weight);
        assert_eq!(f.prior_auc(&labels), 1.0);
        assert_ne!(scores(&f, &labels, "", 3, PRIOR_V2), without);
        let few = BTreeMap::from([(0, true), (1, false), (3, false)]);
        let plain_few = scores(&plain, &few, "", 3, PRIOR);
        assert_eq!(scores(&f, &few, "", 3, PRIOR_V2), plain_few);
    }

    #[test]
    fn tokens_follow_scikit_learn() {
        assert_eq!(tokens("A b-Test, Über 2x a1"), ["test", "über", "2x", "a1"]);
    }

    #[test]
    fn learns_from_one_include_and_one_exclude() {
        let f = Features::build(&texts());
        let labels = BTreeMap::from([(0, true), (1, false)]);
        let order = rank(&f, &labels, "", 7, CLASSIC);
        assert_eq!(order.len(), 78);
        // Die ersten 39 sind die übrigen Einträge zum gleichen Thema wie der Einschluss.
        assert!(order[..39].iter().all(|i| i % 2 == 0), "{order:?}");
        assert_eq!(rank(&f, &labels, "", 7, CLASSIC), order, "gleicher Seed, gleiche Reihenfolge");
    }

    #[test]
    fn cold_start_follows_the_keywords() {
        let f = Features::build(&texts());
        let order = rank(&f, &BTreeMap::new(), "nitrogen maize", 1, CLASSIC);
        assert!(order[..40].iter().all(|i| i % 2 == 1));
        // Nur Ausschlüsse: Der Suchtext gilt als Einschluss.
        let order = rank(&f, &BTreeMap::from([(0, false), (2, false)]), "nitrogen", 1, CLASSIC);
        assert!(order[..40].iter().all(|i| i % 2 == 1));
        // Nur ein Einschluss: vorläufige Ausschlüsse aus dem Rest.
        let order = rank(&f, &BTreeMap::from([(1, true)]), "", 1, CLASSIC);
        assert!(order[..20].iter().all(|i| i % 2 == 1));
    }

    #[test]
    fn hypergeometric_matches_known_values() {
        let lf = ln_factorials(100);
        // scipy.stats.hypergeom.cdf(1, 50, 5, 10) = 0.7419...
        assert!((hypergeom_cdf(1, 50, 5, 10, &lf) - 0.741_906).abs() < 1e-4);
        assert!((hypergeom_cdf(5, 50, 5, 10, &lf) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn stopping_needs_a_long_run_without_includes() {
        // 20 Einschlüsse früh, danach nur Ausschlüsse.
        let mut seen = vec![true; 20];
        assert!(!stopping(&seen, 1000).reached);
        seen.extend(std::iter::repeat_n(false, 400));
        // Bei 1000 Einträgen könnten unter den 580 ungesichteten noch zwei fehlen (p ≈ 0,35) ...
        assert!(!stopping(&seen, 1000).reached);
        // ... bei 500 unter 80 kaum noch: (80/480)·(79/479) ≈ 0,027.
        let late = stopping(&seen, 500);
        assert_eq!(late.p_x10000, Some(275));
        assert!(late.reached, "{late:?}");
        assert_eq!(late.since_last_include, 400);
        assert!(late.recall_at_least.is_some_and(|r| r >= 95));
        assert_eq!(stopping(&[false; 10], 100).p_x10000, None);
    }

    /// Zeiten mit 20.000 Einträgen: `cargo test -p ort-core --release --lib ranking -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn timing_with_20000_records() {
        let words: Vec<String> = (0..5000).map(|i| format!("w{i}")).collect();
        let mut rng = ChaCha8Rng::seed_from_u64(1);
        let texts: Vec<String> = (0..20_000)
            .map(|_| {
                let mut pick = words.clone();
                pick.shuffle(&mut rng);
                pick[..250].join(" ")
            })
            .collect();
        let start = std::time::Instant::now();
        let f = Features::build(&texts);
        println!("Merkmale: {:?}, {} Merkmale", start.elapsed(), f.n_features);
        let labels: BTreeMap<usize, bool> = (0..2000).map(|i| (i, i % 20 == 0)).collect();
        let start = std::time::Instant::now();
        let order = rank(&f, &labels, "", 1, CLASSIC);
        println!("Rangfolge nach 2.000 Entscheidungen: {:?}", start.elapsed());
        assert_eq!(order.len(), 18_000);
    }
}
