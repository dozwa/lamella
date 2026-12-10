//! Auswertungen für Umbrella und qualitative Reviews, beide reine Projektionen aus den abgeglichenen
//! Werten der Formular-Station, aus der auch die Tabelle der Quellen stammt.
//!
//! - Überschneidung der Primärstudien (Umbrella Review): Ein wiederholbarer Abschnitt, dessen
//!   Bezeichnungsfeld `overlap` trägt, nennt je eingeschlossenem Review seine Primärstudien. Daraus
//!   entstehen die Zitationsmatrix und die korrigierte überdeckte Fläche (CCA, Pieper et al. 2014), für
//!   alle Reviews zusammen und je Paar.
//! - Befunde (qualitative Evidenzsynthese nach JBI): Felder vom Typ `finding` mit Belegzitat, Seite und
//!   Glaubwürdigkeit. Die Liste aller Befunde ist die Grundlage der Meta-Aggregation, die außerhalb der
//!   App geschieht.
//!
//! Gezählt werden nur Quellen, deren Abgleich fertig ist (`done`).

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use crate::forms::{instance_key, sections, FormRow, FormStageView, CREDIBILITY};
use crate::report::xml;
use crate::service::csv_field;

/// Kurzname einer Quelle: Bündel, sonst erster Autor und Jahr, sonst Titel.
pub(crate) fn source_label(row: &FormRow) -> String {
    if !row.label.trim().is_empty() {
        return row.label.trim().to_string();
    }
    let first =
        row.authors.split(';').next().unwrap_or_default().split(',').next().unwrap_or_default().trim().to_string();
    match (first.is_empty(), row.year) {
        (false, Some(year)) => format!("{first} {year}"),
        (false, None) => first,
        _ => row.title.clone(),
    }
}

/// Ein abgeglichener Eintrag eines wiederholbaren Abschnitts: Bezeichnung und Werte seiner Felder.
struct Entry {
    label: String,
    values: BTreeMap<String, Value>,
}

/// Abgeglichene Einträge des Abschnitts `section` (Kennung = Schlüssel seines ersten Feldes) einer Zeile.
fn entries(view: &FormStageView, row: &FormRow, section: &str) -> Vec<Entry> {
    let fields = &view.form.fields;
    let Some(group) = sections(fields).into_iter().find(|s| s.id == section) else { return Vec::new() };
    let cell = |key: &str| fields.iter().position(|f| f.key == key).and_then(|i| row.cells.get(i));
    let Some(labels) = cell(section) else { return Vec::new() };
    let mut out = Vec::new();
    for (n, label) in labels.instances.iter().enumerate() {
        if label.status == "consensus" && label.value.is_null() {
            continue;
        }
        let mut values = BTreeMap::new();
        for f in &group.fields {
            if let Some(value) = cell(&f.key).and_then(|c| c.instances.get(n)).map(|c| c.value.clone()) {
                values.insert(f.key.clone(), value);
            }
        }
        out.push(Entry { label: label.instance.clone().unwrap_or_default(), values });
    }
    out
}

// ---------------------------------------------------------------- Überschneidung

/// Überschneidung zweier Reviews.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PairOverlap {
    pub a: usize,
    pub b: usize,
    /// Primärstudien in beiden.
    pub shared: i64,
    /// Primärstudien in mindestens einem.
    pub union: i64,
    /// CCA des Paars, 0 bis 1; bei zwei Reviews gleich `shared / union`.
    pub cca: Option<f64>,
}

/// Zitationsmatrix der Primärstudien über die eingeschlossenen Reviews.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Overlap {
    /// Kurznamen der Reviews (Spalten).
    pub reviews: Vec<String>,
    pub review_ids: Vec<Uuid>,
    /// Primärstudien (Zeilen), wie sie zuerst genannt wurden.
    pub studies: Vec<String>,
    /// `matrix[study][review]`: das Review schließt die Primärstudie ein.
    pub matrix: Vec<Vec<bool>>,
    /// Alle Nennungen zusammen (N); Zeilen r, Spalten c.
    pub n_mentions: i64,
    /// CCA = (N − r) / (r · c − r), 0 bis 1; ohne mindestens zwei Reviews mit Primärstudien leer.
    pub cca: Option<f64>,
    pub pairs: Vec<PairOverlap>,
    /// Primärstudien mit ähnlicher, aber nicht gleicher Bezeichnung: vermutlich dieselbe Studie, verschieden
    /// geschrieben. Die Matrix zählt sie getrennt, bis die Bezeichnungen angeglichen sind.
    pub similar: Vec<(String, String)>,
}

/// CCA nach Pieper et al. (2014).
pub fn cca(n_mentions: i64, rows: i64, columns: i64) -> Option<f64> {
    let denominator = rows * columns - rows;
    (rows > 0 && columns > 1 && denominator > 0).then(|| (n_mentions - rows) as f64 / denominator as f64)
}

/// Stufe der Überschneidung nach Pieper et al. (2014): `slight` bis 5 %, `moderate` bis 10 %, `high` bis
/// 15 %, darüber `very_high`.
pub fn cca_level(cca: f64) -> &'static str {
    let percent = 100.0 * cca;
    if percent <= 5.0 {
        "slight"
    } else if percent <= 10.0 {
        "moderate"
    } else if percent <= 15.0 {
        "high"
    } else {
        "very_high"
    }
}

/// Matrix aus der Station; `None`, wenn das Formular keinen Abschnitt mit Primärstudien hat.
pub(crate) fn overlap(view: &FormStageView) -> Option<Overlap> {
    let section = view.form.fields.iter().find(|f| f.overlap && f.repeat)?.key.clone();
    let mut reviews = Vec::new();
    let mut review_ids = Vec::new();
    let mut studies: Vec<String> = Vec::new();
    let mut index: BTreeMap<String, usize> = BTreeMap::new();
    let mut lists: Vec<Vec<usize>> = Vec::new();
    for row in view.rows.iter().filter(|r| r.status == Some("done")) {
        let mut own = Vec::new();
        for entry in entries(view, row, &section) {
            let key = instance_key(&entry.label);
            if key.is_empty() {
                continue;
            }
            let at = *index.entry(key).or_insert_with(|| {
                studies.push(entry.label.trim().to_string());
                studies.len() - 1
            });
            if !own.contains(&at) {
                own.push(at);
            }
        }
        reviews.push(source_label(row));
        review_ids.push(row.record_id);
        lists.push(own);
    }
    let matrix: Vec<Vec<bool>> =
        (0..studies.len()).map(|s| lists.iter().map(|list| list.contains(&s)).collect()).collect();
    let n_mentions: i64 = lists.iter().map(|l| l.len() as i64).sum();
    let with_studies = lists.iter().filter(|l| !l.is_empty()).count() as i64;
    let mut pairs = Vec::new();
    for a in 0..lists.len() {
        for b in (a + 1)..lists.len() {
            let shared = lists[a].iter().filter(|s| lists[b].contains(s)).count() as i64;
            let union = (lists[a].len() + lists[b].len()) as i64 - shared;
            let n = (lists[a].len() + lists[b].len()) as i64;
            pairs.push(PairOverlap { a, b, shared, union, cca: cca(n, union, 2) });
        }
    }
    let mut similar = Vec::new();
    for (i, a) in studies.iter().enumerate() {
        for b in &studies[i + 1..] {
            if crate::forms::label_similarity(a, b) >= SIMILAR_STUDY {
                similar.push((a.clone(), b.clone()));
            }
        }
    }
    Some(Overlap {
        similar,
        reviews,
        review_ids,
        cca: if with_studies >= 2 { cca(n_mentions, studies.len() as i64, with_studies) } else { None },
        studies,
        matrix,
        n_mentions,
        pairs,
    })
}

/// Ab dieser Ähnlichkeit der Bezeichnungen gelten zwei Primärstudien als möglicherweise dieselbe.
const SIMILAR_STUDY: u32 = 60;

impl Overlap {
    /// Matrix als CSV: je Primärstudie eine Zeile, je Review eine Spalte mit 1, am Ende die Zahl der Reviews.
    pub fn csv(&self) -> String {
        let line = |cells: Vec<String>| cells.iter().map(|c| csv_field(c)).collect::<Vec<_>>().join(",") + "\n";
        let mut head = vec!["primary_study".to_string()];
        head.extend(self.reviews.iter().cloned());
        head.push("n_reviews".into());
        let mut out = line(head);
        for (study, row) in self.studies.iter().zip(&self.matrix) {
            let mut cells = vec![study.clone()];
            cells.extend(row.iter().map(|&x| if x { "1".to_string() } else { String::new() }));
            cells.push(row.iter().filter(|&&x| x).count().to_string());
            out.push_str(&line(cells));
        }
        out
    }

    /// CCA je Paar als Dreieck (wie GROOVE), Farben nach den Stufen von Pieper et al. (2014), feste Farben
    /// auf Weiß. Texte aus dem Review sind maskiert.
    pub fn svg(&self) -> String {
        // Unteres Dreieck: Zeile = späteres Review, Spalte = früheres. Die letzte Spalte hätte keine Zelle
        // und fehlt deshalb; die erste Zeile bleibt leer, nennt aber den Namen zu Spalte 1.
        let n = self.reviews.len();
        let columns = n.saturating_sub(1).max(1);
        let cell = 44;
        let label_width = 190;
        let top = 34;
        let grid_bottom = top + cell * n;
        let levels = [
            ("slight", crate::tr!("leicht (0–5 %)")),
            ("moderate", crate::tr!("mäßig (6–10 %)")),
            ("high", crate::tr!("hoch (11–15 %)")),
            ("very_high", crate::tr!("sehr hoch (> 15 %)")),
        ];
        let caption = crate::tr!("CCA je Paar in Prozent (Pieper et al. 2014)");
        let caption_y = grid_bottom + 24;
        let legend_y = caption_y + 10;
        let height = legend_y + 18 * levels.len() + 8;
        // Breite aus Gitter, Überschrift und Legende (grob 6,5 px je Zeichen bei 11 px Schrift).
        let text_width = |t: &str| t.chars().count() * 13 / 2;
        let widest = levels.iter().map(|(_, t)| 20 + text_width(t)).max().unwrap_or(0).max(text_width(&caption)) + 12;
        let width = (label_width + cell * columns + 20).max(widest);
        let colour = |level: &str| match level {
            "slight" => "#d9efd9",
            "moderate" => "#fff1b8",
            "high" => "#ffcf99",
            _ => "#f4a3a3",
        };
        let mut out = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" font-family="Helvetica, Arial, sans-serif" font-size="11"><rect width="100%" height="100%" fill="#ffffff"/>"##
        );
        let short = |s: &str| {
            let s: String = s.chars().take(26).collect();
            xml(&s)
        };
        for (i, name) in self.reviews.iter().enumerate() {
            let y = top + cell * i + cell / 2 + 4;
            out.push_str(&format!(r##"<text x="4" y="{y}" text-anchor="start" fill="#666666">{}</text>"##, i + 1));
            out.push_str(&format!(
                r##"<text x="{}" y="{y}" text-anchor="end" fill="#222222">{}</text>"##,
                label_width - 8,
                short(name)
            ));
            if i < columns {
                let x = label_width + cell * i + cell / 2;
                out.push_str(&format!(
                    r##"<text x="{x}" y="{}" text-anchor="middle" fill="#666666">{}</text>"##,
                    top - 10,
                    i + 1
                ));
            }
        }
        for p in &self.pairs {
            let (x, y) = (label_width + cell * p.a, top + cell * p.b);
            let (fill, text) = match p.cca {
                Some(v) => (colour(cca_level(v)), format!("{:.0}", 100.0 * v)),
                None => ("#eeeeee", "–".to_string()),
            };
            out.push_str(&format!(
                r##"<rect x="{x}" y="{y}" width="{cell}" height="{cell}" fill="{fill}" stroke="#ffffff"/><text x="{}" y="{}" text-anchor="middle" fill="#222222">{text}</text>"##,
                x + cell / 2,
                y + cell / 2 + 4
            ));
        }
        out.push_str(&format!(r##"<text x="4" y="{caption_y}" fill="#222222">{}</text>"##, xml(&caption)));
        for (k, (level, text)) in levels.iter().enumerate() {
            let y = legend_y + 18 * k;
            out.push_str(&format!(
                r##"<rect x="4" y="{y}" width="12" height="12" fill="{}"/><text x="20" y="{}" fill="#222222">{}</text>"##,
                colour(level),
                y + 10,
                xml(text)
            ));
        }
        out.push_str("</svg>");
        out
    }
}

// ---------------------------------------------------------------- Befunde

/// Ein Befund einer Quelle.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FindingRow {
    pub record_id: Uuid,
    pub source: String,
    pub authors: String,
    pub year: Option<i64>,
    pub title: String,
    /// Bezeichnung des Eintrags im wiederholbaren Abschnitt; leer bei einem einzelnen Feld.
    pub entry: String,
    pub field: String,
    pub finding: String,
    pub illustration: String,
    pub page: Option<i64>,
    /// Schlüssel aus [`CREDIBILITY`] oder leer.
    pub credibility: String,
}

/// Zahlen für Methodentext und Bericht.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct FindingCounts {
    pub n_sources: i64,
    pub n_findings: i64,
    /// Je Stufe aus [`CREDIBILITY`]: eindeutig, glaubwürdig, nicht gestützt.
    pub by_level: [i64; 3],
    /// Ohne Angabe der Glaubwürdigkeit.
    pub unrated: i64,
}

/// Alle abgeglichenen Befunde; `None`, wenn das Formular kein Feld vom Typ `finding` hat.
pub(crate) fn findings(view: &FormStageView) -> Option<Vec<FindingRow>> {
    let fields = &view.form.fields;
    let kinds: Vec<_> = fields.iter().filter(|f| f.kind == "finding").collect();
    if kinds.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for row in view.rows.iter().filter(|r| r.status == Some("done")) {
        let mut push = |entry: &str, label: &str, value: &Value| {
            let Some(parts) = value.as_object() else { return };
            let text = |k: &str| parts.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
            out.push(FindingRow {
                record_id: row.record_id,
                source: source_label(row),
                authors: row.authors.clone(),
                year: row.year,
                title: row.title.clone(),
                entry: entry.to_string(),
                field: label.to_string(),
                finding: text("finding"),
                illustration: text("illustration"),
                page: parts.get("page").and_then(Value::as_i64),
                credibility: text("credibility"),
            });
        };
        for f in &kinds {
            match f.repeat {
                false => {
                    if let Some(cell) = fields.iter().position(|g| g.key == f.key).and_then(|i| row.cells.get(i)) {
                        push("", &f.label, &cell.value);
                    }
                }
                true => {
                    let Some(section) = sections(fields).into_iter().find(|s| s.fields.iter().any(|g| g.key == f.key))
                    else {
                        continue;
                    };
                    for entry in entries(view, row, section.id) {
                        if let Some(value) = entry.values.get(&f.key) {
                            push(&entry.label, &f.label, value);
                        }
                    }
                }
            }
        }
    }
    Some(out)
}

pub(crate) fn finding_counts(rows: &[FindingRow]) -> FindingCounts {
    let mut counts = FindingCounts { n_findings: rows.len() as i64, ..Default::default() };
    let mut sources: Vec<Uuid> = rows.iter().map(|r| r.record_id).collect();
    sources.dedup();
    counts.n_sources = sources.len() as i64;
    for row in rows {
        match CREDIBILITY.iter().position(|c| *c == row.credibility) {
            Some(i) => counts.by_level[i] += 1,
            None => counts.unrated += 1,
        }
    }
    counts
}

/// Befunde als CSV, Glaubwürdigkeit als U, C oder NS.
pub(crate) fn findings_csv(rows: &[FindingRow]) -> String {
    let line = |cells: Vec<String>| cells.iter().map(|c| csv_field(c)).collect::<Vec<_>>().join(",") + "\n";
    let head = [
        "record_id",
        "source",
        "authors",
        "year",
        "title",
        "entry",
        "field",
        "finding",
        "illustration",
        "page",
        "credibility",
    ];
    let mut out = line(head.map(String::from).into());
    for r in rows {
        out.push_str(&line(vec![
            r.record_id.to_string(),
            r.source.clone(),
            r.authors.clone(),
            r.year.map(|y| y.to_string()).unwrap_or_default(),
            r.title.clone(),
            r.entry.clone(),
            r.field.clone(),
            r.finding.clone(),
            r.illustration.clone(),
            r.page.map(|p| p.to_string()).unwrap_or_default(),
            crate::forms::credibility_code(&r.credibility).to_string(),
        ]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Das Dreieck hat keine leere letzte Spalte, und die Legende liegt innerhalb der Breite.
    #[test]
    fn overlap_triangle_fits() {
        let reviews: Vec<String> = (1..=6).map(|i| format!("Review {i}")).collect();
        let mut pairs = Vec::new();
        for b in 1..6 {
            for a in 0..b {
                pairs.push(PairOverlap { a, b, shared: 1, union: 4, cca: Some(0.05 * (a + b) as f64) });
            }
        }
        let overlap = Overlap {
            similar: Vec::new(),
            review_ids: vec![Uuid::nil(); 6],
            reviews,
            studies: Vec::new(),
            matrix: Vec::new(),
            n_mentions: 0,
            cca: None,
            pairs,
        };
        let svg = overlap.svg();
        if let Ok(path) = std::env::var("ORT_SVG_OUT") {
            std::fs::write(path, &svg).unwrap();
        }
        let width: usize = svg.split("width=\"").nth(1).unwrap().split('"').next().unwrap().parse().unwrap();
        // Spaltennummern 1 bis 5, keine 6 über dem Gitter.
        assert!(svg.contains(">5</text>") && !svg.contains(r##"text-anchor="middle" fill="#666666">6<"##));
        assert!(width >= 20 + "sehr hoch (> 15 %)".chars().count() * 13 / 2);
    }

    #[test]
    fn cca_follows_pieper() {
        // Pieper et al. 2014: N = 10 Nennungen, r = 6 Studien, c = 3 Reviews → (10 − 6) / (18 − 6) = 33,3 %.
        let value = cca(10, 6, 3).unwrap();
        assert!((value - 1.0 / 3.0).abs() < 1e-9);
        assert_eq!(cca_level(value), "very_high");
        assert_eq!(cca(3, 3, 1), None, "ein Review allein überschneidet sich nicht");
        assert_eq!(cca_level(0.05), "slight");
        assert_eq!(cca_level(0.06), "moderate");
        assert_eq!(cca_level(0.15), "high");
        // Zwei Reviews: CCA = gemeinsame / alle.
        assert_eq!(cca(5, 4, 2), Some(0.25));
    }
}
