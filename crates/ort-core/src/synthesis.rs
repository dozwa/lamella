//! Auswertungen für Umbrella und qualitative Reviews, beide reine Projektionen aus den abgeglichenen
//! Werten der Formular-Station, aus der auch die Tabelle der Quellen stammt.
//!
//! - Überschneidung der Primärstudien (Umbrella Review): Ein wiederholbarer Abschnitt, dessen
//!   Bezeichnungsfeld `overlap` trägt, nennt je eingeschlossenem Review seine Primärstudien. Daraus
//!   entstehen die Zitationsmatrix und die korrigierte überdeckte Fläche (CCA, Pieper et al. 2014), für
//!   alle Reviews zusammen und je Paar.
//! - Befunde (qualitative Evidenzsynthese nach JBI): Felder vom Typ `finding` mit Belegzitat, Seite und
//!   Glaubwürdigkeit. Die Liste aller Befunde ist die Grundlage der Meta-Aggregation.
//! - Meta-Aggregation: Die Leitung fasst Befunde zu Kategorien und Kategorien zu synthetisierten Befunden
//!   zusammen (`MetaAggregationSet`, das letzte Ereignis gilt). Die Befunde selbst nennt das Ereignis nur
//!   über ihre Referenz (`FindingRow::reference`); Text und Glaubwürdigkeit kommen aus dem Abgleich.
//!
//! Gezählt werden nur Quellen, deren Abgleich fertig ist (`done`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::forms::{credibility_code, instance_key, sections, FormRow, FormStageView, CREDIBILITY};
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
    /// Stabile Referenz für die Meta-Aggregation: Quelle, Feld und Vergleichsform des Eintrags.
    pub reference: String,
}

/// Referenz eines Befunds: `<record>/<field>/<Vergleichsform des Eintrags>` (leer bei einem einzelnen Feld).
pub fn finding_reference(record: &Uuid, field: &str, entry: &str) -> String {
    format!("{record}/{field}/{}", instance_key(entry))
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
        let mut push = |entry: &str, key: &str, label: &str, value: &Value| {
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
                reference: finding_reference(&row.record_id, key, entry),
            });
        };
        for f in &kinds {
            match f.repeat {
                false => {
                    if let Some(cell) = fields.iter().position(|g| g.key == f.key).and_then(|i| row.cells.get(i)) {
                        push("", &f.key, &f.label, &cell.value);
                    }
                }
                true => {
                    let Some(section) = sections(fields).into_iter().find(|s| s.fields.iter().any(|g| g.key == f.key))
                    else {
                        continue;
                    };
                    for entry in entries(view, row, section.id) {
                        if let Some(value) = entry.values.get(&f.key) {
                            push(&entry.label, &f.key, &f.label, value);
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

// ---------------------------------------------------------------- Zeitleiste und Häufigkeiten

/// Ob die Angabe „Auswertung“ eines Feldes eine Zeitleiste verlangt. Eingebaute Vorlagen stehen deutsch im
/// Log; eigene Formulare dürfen auch englisch schreiben.
fn wants_timeline(analysis: &str) -> bool {
    let a = analysis.to_lowercase();
    a.contains("zeitleiste") || a.contains("timeline")
}

/// Ob die Angabe „Auswertung“ eines Auswahlfeldes eine Häufigkeit je Kategorie verlangt.
fn wants_frequency(analysis: &str) -> bool {
    let a = analysis.to_lowercase();
    ["häufigkeit", "verteilung", "frequenc", "distribution"].iter().any(|w| a.contains(w))
}

/// Text eines Wertes für die Anzeige: Auswahl als Liste mit Komma, Text gekürzt auf eine Zeile.
fn value_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.split_whitespace().collect::<Vec<_>>().join(" "),
        Value::Array(items) => items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Eine Quelle auf der Zeitleiste.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TimePoint {
    pub record_id: Uuid,
    pub source: String,
    pub year: Option<i64>,
    /// Wert des Auswahlfeldes der Zeitleiste (etwa „im Zeitraum“); leer ohne.
    pub category: String,
    /// Text des Textfeldes der Zeitleiste (etwa der Wendepunkt); leer, wenn die Quelle keiner ist.
    pub turning: String,
}

/// Zeitleiste der abgeglichenen Quellen: nach Jahr, mit Wendepunkten.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Timeline {
    /// Bezeichnung des Auswahlfeldes und seine Optionen; leer ohne.
    pub category_label: String,
    pub options: Vec<String>,
    /// Bezeichnung des Textfeldes, das Wendepunkte nennt; leer ohne.
    pub turning_label: String,
    /// Nach Jahr sortiert, Quellen ohne Jahr am Ende.
    pub points: Vec<TimePoint>,
}

/// Die Zeitleiste; `None`, wenn kein Feld sie verlangt.
pub(crate) fn timeline(view: &FormStageView) -> Option<Timeline> {
    let fields = &view.form.fields;
    let wanted: Vec<(usize, &crate::forms::Field)> =
        fields.iter().enumerate().filter(|(_, f)| !f.repeat && wants_timeline(&f.analysis)).collect();
    if wanted.is_empty() {
        return None;
    }
    let category = wanted.iter().find(|(_, f)| f.kind == "choice").copied();
    let turning = wanted.iter().find(|(_, f)| matches!(f.kind.as_str(), "text" | "quote")).copied();
    let cell = |row: &FormRow, at: Option<(usize, &crate::forms::Field)>| {
        at.and_then(|(i, _)| row.cells.get(i)).map(|c| value_text(&c.value)).unwrap_or_default()
    };
    let mut points: Vec<TimePoint> = view
        .rows
        .iter()
        .filter(|r| r.status == Some("done"))
        .map(|row| TimePoint {
            record_id: row.record_id,
            source: source_label(row),
            year: row.year,
            category: cell(row, category),
            turning: cell(row, turning),
        })
        .collect();
    points.sort_by(|a, b| (a.year.is_none(), a.year, &a.source).cmp(&(b.year.is_none(), b.year, &b.source)));
    Some(Timeline {
        category_label: category.map(|(_, f)| f.label.clone()).unwrap_or_default(),
        options: category.map(|(_, f)| f.options.clone()).unwrap_or_default(),
        turning_label: turning.map(|(_, f)| f.label.clone()).unwrap_or_default(),
        points,
    })
}

impl Timeline {
    /// Senkrechte Zeitleiste: je Quelle eine Zeile mit Jahr, Marke und Bezeichnung; Wendepunkte gefüllt und
    /// mit ihrem Text. Die Füllung der übrigen Marken folgt der Option des Auswahlfeldes.
    pub fn svg(&self) -> String {
        let shades = ["#ffffff", "#c9ced6", "#8a93a0", "#4b5563"];
        let shade = |category: &str| match self.options.iter().position(|o| o == category) {
            Some(i) => shades[i.min(shades.len() - 1)],
            None => "#ffffff",
        };
        let row_height = |p: &TimePoint| if p.turning.is_empty() { 20 } else { 34 };
        let top = 16;
        let rows_height: usize = self.points.iter().map(row_height).sum();
        let mut legend: Vec<(String, &str, bool)> = self.options.iter().map(|o| (o.clone(), shade(o), false)).collect();
        if !self.turning_label.is_empty() {
            legend.push((self.turning_label.clone(), "#b4532a", true));
        }
        let legend_y = top + rows_height + 14;
        let height = legend_y + 18 * legend.len() + 8;
        let text_width = |t: &str| t.chars().count() * 13 / 2;
        let cut = |t: &str, n: usize| match t.chars().count() > n {
            true => format!("{}…", t.chars().take(n - 1).collect::<String>()),
            false => t.to_string(),
        };
        let widest = self
            .points
            .iter()
            .map(|p| text_width(&cut(&p.source, 60)).max(text_width(&cut(&p.turning, 90))))
            .chain(legend.iter().map(|(t, _, _)| text_width(t) + 20))
            .max()
            .unwrap_or(0);
        let width = (90 + widest + 20).max(320);
        let line_x = 62;
        let mut out = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" font-family="Helvetica, Arial, sans-serif" font-size="11"><rect width="100%" height="100%" fill="#ffffff"/>"##
        );
        out.push_str(&format!(
            r##"<line x1="{line_x}" y1="{top}" x2="{line_x}" y2="{}" stroke="#9aa1ab" stroke-width="1"/>"##,
            top + rows_height
        ));
        let mut y = top;
        let mut last_year: Option<Option<i64>> = None;
        for p in &self.points {
            let cy = y + 10;
            if last_year != Some(p.year) {
                let year = p.year.map(|y| y.to_string()).unwrap_or_else(|| crate::tr!("o. J."));
                out.push_str(&format!(
                    r##"<text x="{}" y="{}" text-anchor="end" fill="#222222">{}</text>"##,
                    line_x - 12,
                    cy + 4,
                    xml(&year)
                ));
                last_year = Some(p.year);
            }
            let turning = !p.turning.is_empty();
            let (fill, stroke) = if turning { ("#b4532a", "#b4532a") } else { (shade(&p.category), "#4b5563") };
            out.push_str(&format!(
                r##"<circle cx="{line_x}" cy="{cy}" r="5" fill="{fill}" stroke="{stroke}" stroke-width="1.2"/>"##
            ));
            out.push_str(&format!(
                r##"<text x="{}" y="{}" fill="#222222"{}>{}</text>"##,
                line_x + 14,
                cy + 4,
                if turning { r#" font-weight="bold""# } else { "" },
                xml(&cut(&p.source, 60))
            ));
            if turning {
                out.push_str(&format!(
                    r##"<text x="{}" y="{}" fill="#b4532a">{}</text>"##,
                    line_x + 14,
                    cy + 18,
                    xml(&cut(&p.turning, 90))
                ));
            }
            y += row_height(p);
        }
        for (k, (text, colour, turning)) in legend.iter().enumerate() {
            let cy = legend_y + 18 * k + 6;
            let stroke = if *turning { "#b4532a" } else { "#4b5563" };
            out.push_str(&format!(
                r##"<circle cx="10" cy="{cy}" r="5" fill="{colour}" stroke="{stroke}" stroke-width="1.2"/><text x="22" y="{}" fill="#222222">{}</text>"##,
                cy + 4,
                xml(text)
            ));
        }
        out.push_str("</svg>");
        out
    }
}

/// Verteilung eines Auswahlfeldes über die abgeglichenen Quellen.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Distribution {
    pub field: String,
    pub label: String,
    /// Je Option die Zahl der Quellen, in der Reihenfolge der Optionen; bei Mehrfachauswahl zählt jede.
    pub counts: Vec<(String, i64)>,
    pub n_sources: i64,
    /// Quellen ohne Angabe.
    pub n_empty: i64,
}

/// Verteilungen aller Auswahlfelder, deren Auswertung eine Häufigkeit nennt.
pub(crate) fn distributions(view: &FormStageView) -> Vec<Distribution> {
    let done: Vec<&FormRow> = view.rows.iter().filter(|r| r.status == Some("done")).collect();
    view.form
        .fields
        .iter()
        .enumerate()
        .filter(|(_, f)| {
            !f.repeat && matches!(f.kind.as_str(), "choice" | "multi_choice") && wants_frequency(&f.analysis)
        })
        .map(|(i, f)| {
            let mut counts: Vec<(String, i64)> = f.options.iter().map(|o| (o.clone(), 0)).collect();
            let mut n_empty = 0;
            for row in &done {
                let value = row.cells.get(i).map(|c| c.value.clone()).unwrap_or(Value::Null);
                let chosen: Vec<String> = match value {
                    Value::String(s) => vec![s],
                    Value::Array(items) => items.iter().filter_map(Value::as_str).map(str::to_string).collect(),
                    _ => Vec::new(),
                };
                if chosen.is_empty() {
                    n_empty += 1;
                }
                for c in chosen {
                    match counts.iter_mut().find(|(o, _)| *o == c) {
                        Some((_, n)) => *n += 1,
                        None => counts.push((c, 1)),
                    }
                }
            }
            Distribution { field: f.key.clone(), label: f.label.clone(), counts, n_sources: done.len() as i64, n_empty }
        })
        .collect()
}

/// Absatz im Methodentext zu Zeitleiste und Verteilungen.
pub(crate) fn timeline_text(timeline: Option<&Timeline>, distributions: &[Distribution]) -> String {
    let mut out = String::new();
    if let Some(t) = timeline.filter(|t| !t.points.is_empty()) {
        let years: Vec<i64> = t.points.iter().filter_map(|p| p.year).collect();
        let turning = t.points.iter().filter(|p| !p.turning.is_empty()).count();
        if let (Some(first), Some(last)) = (years.iter().min(), years.iter().max()) {
            out.push_str(&crate::tr!(
                "\nZeitleiste: Die {} abgeglichenen Quellen stammen aus den Jahren {} bis {}; {} davon wurden als Wendepunkt beschrieben. Die Zeitleiste steht in {}.\n",
                t.points.len(),
                first,
                last,
                turning,
                crate::i18n::text("zeitleiste.svg")
            ));
        }
    }
    for d in distributions.iter().filter(|d| d.n_sources > 0) {
        let parts: Vec<String> = d.counts.iter().map(|(o, n)| format!("„{o}“ {n}")).collect();
        out.push_str(&crate::tr!(
            "\n{}: {} von {} abgeglichenen Quellen; ohne Angabe {}.\n",
            d.label,
            parts.join(", "),
            d.n_sources,
            d.n_empty
        ));
    }
    out
}

// ---------------------------------------------------------------- Meta-Aggregation

/// Höchstzahlen im Ereignis `MetaAggregationSet`.
pub const MAX_CATEGORIES: usize = 500;
pub const MAX_SYNTHESES: usize = 200;
pub const MAX_CATEGORY_FINDINGS: usize = 2000;

/// Eine Kategorie: ähnliche Befunde unter einer Bezeichnung.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Category {
    pub id: Uuid,
    pub label: String,
    /// Referenzen der Befunde ([`FindingRow::reference`]).
    pub findings: Vec<String>,
}

/// Ein synthetisierter Befund aus mehreren Kategorien.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Synthesized {
    pub id: Uuid,
    pub statement: String,
    pub categories: Vec<Uuid>,
}

/// Stand der Meta-Aggregation, wie ihn das letzte `MetaAggregationSet` festhält.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MetaAggregation {
    pub categories: Vec<Category>,
    pub syntheses: Vec<Synthesized>,
}

impl MetaAggregation {
    /// Prüft, was sich ohne die Befunde prüfen lässt: eindeutige Kennungen, Bezeichnungen und bekannte
    /// Kategorien. Ein Befund steht in höchstens einer Kategorie.
    pub fn check(&self) -> Result<(), String> {
        let mut ids = std::collections::BTreeSet::new();
        let mut placed = std::collections::BTreeSet::new();
        for c in &self.categories {
            if !ids.insert(c.id) {
                return Err(crate::tr!("Eine Kennung steht doppelt in der Meta-Aggregation."));
            }
            if c.label.trim().is_empty() {
                return Err(crate::tr!("Jede Kategorie braucht eine Bezeichnung."));
            }
            for f in &c.findings {
                if !placed.insert(f.as_str()) {
                    return Err(crate::tr!("Ein Befund steht in höchstens einer Kategorie."));
                }
            }
        }
        for s in &self.syntheses {
            if !ids.insert(s.id) {
                return Err(crate::tr!("Eine Kennung steht doppelt in der Meta-Aggregation."));
            }
            if s.statement.trim().is_empty() {
                return Err(crate::tr!("Jeder synthetisierte Befund braucht eine Aussage."));
            }
            if s.categories.iter().any(|id| !self.categories.iter().any(|c| c.id == *id)) {
                return Err(crate::tr!("Ein synthetisierter Befund nennt eine unbekannte Kategorie."));
            }
        }
        Ok(())
    }
}

/// Glaubwürdigkeit einer Gruppe von Befunden: je Stufe aus [`CREDIBILITY`] und ohne Angabe.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Credibility {
    pub by_level: [i64; 3],
    pub unrated: i64,
}

impl Credibility {
    fn of<'a>(rows: impl Iterator<Item = &'a FindingRow>) -> Credibility {
        let mut out = Credibility::default();
        for row in rows {
            match CREDIBILITY.iter().position(|c| *c == row.credibility) {
                Some(i) => out.by_level[i] += 1,
                None => out.unrated += 1,
            }
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CategoryView {
    pub id: Uuid,
    pub label: String,
    pub findings: Vec<FindingRow>,
    pub credibility: Credibility,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SynthesizedView {
    pub id: Uuid,
    pub statement: String,
    pub categories: Vec<Uuid>,
    pub n_findings: i64,
    pub credibility: Credibility,
}

/// Die Meta-Aggregation mit den Befunden aus dem Abgleich.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MetaView {
    pub categories: Vec<CategoryView>,
    pub syntheses: Vec<SynthesizedView>,
    /// Befunde ohne Kategorie, in der Reihenfolge der Liste.
    pub unassigned: Vec<FindingRow>,
    /// Referenzen, zu denen es keinen abgeglichenen Befund mehr gibt (etwa nach einer späteren Klärung).
    pub missing: Vec<String>,
    /// Ob die Leitung die Zusammenfassung ändern darf.
    pub editable: bool,
}

/// Verknüpft den festgehaltenen Stand mit den Befunden.
pub fn meta_view(meta: &MetaAggregation, rows: &[FindingRow], editable: bool) -> MetaView {
    let by_ref: BTreeMap<&str, &FindingRow> = rows.iter().map(|r| (r.reference.as_str(), r)).collect();
    let mut missing = Vec::new();
    let categories: Vec<CategoryView> = meta
        .categories
        .iter()
        .map(|c| {
            let findings: Vec<FindingRow> = c
                .findings
                .iter()
                .filter_map(|f| match by_ref.get(f.as_str()) {
                    Some(row) => Some((*row).clone()),
                    None => {
                        missing.push(f.clone());
                        None
                    }
                })
                .collect();
            let credibility = Credibility::of(findings.iter());
            CategoryView { id: c.id, label: c.label.clone(), findings, credibility }
        })
        .collect();
    let placed: std::collections::BTreeSet<&str> =
        meta.categories.iter().flat_map(|c| c.findings.iter().map(String::as_str)).collect();
    let syntheses = meta
        .syntheses
        .iter()
        .map(|s| {
            let rows: Vec<&FindingRow> =
                categories.iter().filter(|c| s.categories.contains(&c.id)).flat_map(|c| c.findings.iter()).collect();
            SynthesizedView {
                id: s.id,
                statement: s.statement.clone(),
                categories: s.categories.clone(),
                n_findings: rows.len() as i64,
                credibility: Credibility::of(rows.into_iter()),
            }
        })
        .collect();
    let unassigned = rows.iter().filter(|r| !placed.contains(r.reference.as_str())).cloned().collect();
    MetaView { categories, syntheses, unassigned, missing, editable }
}

/// Absatz im Methodentext: wie viele Befunde in wie viele Kategorien und synthetisierte Befunde eingingen.
pub(crate) fn meta_text(view: &MetaView) -> String {
    if view.categories.is_empty() {
        return String::new();
    }
    let placed: i64 = view.categories.iter().map(|c| c.findings.len() as i64).sum();
    let mut out = crate::tr!(
        "\nMeta-Aggregation nach JBI: Die Befunde wurden nach Ähnlichkeit der Bedeutung zu Kategorien und diese zu synthetisierten Befunden zusammengefasst (Befunde in Kategorien: {}, Kategorien: {}, synthetisierte Befunde: {}, Befunde ohne Kategorie: {}). Die Zuordnung steht in {}.\n",
        placed,
        view.categories.len(),
        view.syntheses.len(),
        view.unassigned.len(),
        crate::i18n::text("meta-aggregation.csv")
    );
    for s in &view.syntheses {
        let c = &s.credibility;
        out.push_str(&crate::tr!(
            "- „{}“: Befunde {} (eindeutig {}, glaubwürdig {}, nicht gestützt {}, ohne Angabe {})\n",
            s.statement,
            s.n_findings,
            c.by_level[0],
            c.by_level[1],
            c.by_level[2],
            c.unrated
        ));
    }
    out
}

/// `meta-aggregation.csv`: je Befund in einer Kategorie eine Zeile, mit Kategorie und synthetisierten Befunden.
pub(crate) fn meta_csv(view: &MetaView) -> String {
    let line = |cells: Vec<String>| cells.iter().map(|c| csv_field(c)).collect::<Vec<_>>().join(",") + "\n";
    let mut out = line(
        ["synthesized_finding", "category", "source", "entry", "finding", "illustration", "page", "credibility"]
            .map(String::from)
            .to_vec(),
    );
    for c in &view.categories {
        let synthesized: Vec<&str> =
            view.syntheses.iter().filter(|s| s.categories.contains(&c.id)).map(|s| s.statement.as_str()).collect();
        for f in &c.findings {
            out.push_str(&line(vec![
                synthesized.join(" | "),
                c.label.clone(),
                f.source.clone(),
                f.entry.clone(),
                f.finding.clone(),
                f.illustration.clone(),
                f.page.map(|p| p.to_string()).unwrap_or_default(),
                credibility_code(&f.credibility).to_string(),
            ]));
        }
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
