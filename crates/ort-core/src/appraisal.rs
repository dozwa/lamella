//! Auswertung der Bewertung (Verzerrungsrisiko, kritische Bewertung): Urteile je Quelle, Eintrag und
//! Domäne aus den geklärten Werten der Formular-Stufen mit dem Zweck `appraisal`. Alles ist Projektion:
//! die Datei `bewertung.csv`, die Ampel je Quelle und Domäne und die Zusammenfassung je Domäne als SVG.
//! Verblindete Stufen erscheinen nirgends. Farben stehen fest im SVG (rot, gelb, grün, grau), dazu ein
//! Zeichen je Stufe, damit die Grafik auch ohne Farben lesbar bleibt.

use std::collections::BTreeMap;

use serde_json::Value;
use uuid::Uuid;

use crate::error::Result;
use crate::forms::{section_of, Cell, Field};
use crate::projection::StageState;
use crate::report::xml;
use crate::service::{csv_field, Review, ROLES};
use crate::tr;

/// Urteile einer Quelle, bei Instrumenten je Ergebnis einer Zeile je Eintrag.
#[derive(Clone, Debug, PartialEq)]
pub struct Judged {
    pub record_id: Uuid,
    pub instance: Option<String>,
    /// Stand der Quelle im Abgleich (`done`, `conflict`, …).
    pub status: &'static str,
    /// Je Urteilsfeld des Blocks der geklärte Wert; offen oder abweichend `None`.
    pub values: Vec<Option<String>>,
    pub round: i64,
}

/// Ein Formular der Bewertung mit seinen Urteilsfeldern (erst die Domänen, dann das Gesamturteil).
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub form_id: Uuid,
    pub form_name: String,
    pub fields: Vec<Field>,
    pub rows: Vec<Judged>,
}

/// Antworten eines Gesamturteils, die zum Ausschluss raten (JBI-Checkliste für qualitative Forschung).
/// Instrumente stehen immer auf Deutsch im Log, deshalb genügt der Wortlaut.
pub const EXCLUDING: [&str; 1] = ["Ausschließen"];

/// Quellen, deren abgeglichenes Gesamturteil zum Ausschluss rät. Lamella schließt sie nicht selbst aus.
pub fn advised_exclusions(blocks: &[Block]) -> std::collections::BTreeSet<Uuid> {
    let mut out = std::collections::BTreeSet::new();
    for block in blocks {
        let Some(i) = block.fields.iter().position(|f| f.judgement == "overall") else { continue };
        for row in block.rows.iter().filter(|r| r.status == "done") {
            if row.values.get(i).and_then(|v| v.as_deref()).is_some_and(|v| EXCLUDING.contains(&v)) {
                out.insert(row.record_id);
            }
        }
    }
    out
}

impl Review {
    /// Urteile einer Formular-Stufe; `None`, solange sie verblindet ist oder das Formular kein Urteil hat.
    pub(crate) fn appraisal_block(&self, stage: &StageState) -> Result<Option<Block>> {
        let parts = self.form_parts(&stage.config.id, &ROLES)?;
        if parts.stage.blind_active() {
            return Ok(None);
        }
        let all = parts.fields();
        let mut fields: Vec<Field> = all.iter().filter(|f| f.judgement == "domain").cloned().collect();
        fields.extend(all.iter().filter(|f| f.judgement == "overall").cloned());
        if fields.is_empty() {
            return Ok(None);
        }
        let section = fields.iter().find(|f| f.repeat).and_then(|f| section_of(all, &f.key)).map(|s| s.id.to_string());
        let text = |c: &Cell| match (c.status, &c.value) {
            ("differs", _) => None,
            (_, Value::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };
        let mut rows = Vec::new();
        for assignment in self.store.assignments(Some(&stage.config.id))? {
            let compared = parts.compare(&assignment.record_id.to_string());
            let cell = |key: &str| compared.cells.iter().find(|c| c.field == key);
            let row = |instance: Option<String>, values| Judged {
                record_id: assignment.record_id,
                instance,
                status: compared.status,
                values,
                round: stage.config.round,
            };
            let Some(section) = &section else {
                rows.push(row(None, fields.iter().map(|f| cell(&f.key).and_then(text)).collect()));
                continue;
            };
            let labels = cell(section).map(|c| c.instances.clone()).unwrap_or_default();
            let kept: Vec<(usize, &Cell)> =
                labels.iter().enumerate().filter(|(_, c)| !(c.status == "consensus" && c.value.is_null())).collect();
            if kept.is_empty() {
                rows.push(row(None, vec![None; fields.len()]));
            }
            for (i, label) in kept {
                let values = fields
                    .iter()
                    .map(|f| match f.repeat {
                        true => cell(&f.key).and_then(|c| c.instances.get(i)).and_then(text),
                        false => cell(&f.key).and_then(text),
                    })
                    .collect();
                rows.push(row(label.instance.clone(), values));
            }
        }
        Ok(Some(Block { form_id: parts.form.id, form_name: parts.form.current().name.clone(), fields, rows }))
    }
}

/// Fasst die Blöcke mehrerer Runden je Formular zusammen; je Quelle gilt ihre späteste Runde.
pub(crate) fn merge(blocks: Vec<Block>) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    for block in blocks {
        let Some(found) = out.iter_mut().find(|b| b.form_id == block.form_id) else {
            out.push(block);
            continue;
        };
        // Spalten der neuesten Runde; Werte älterer Runden über den Schlüssel.
        let latest: BTreeMap<Uuid, i64> = block.rows.iter().map(|r| (r.record_id, r.round)).collect();
        found.rows.retain(|r| latest.get(&r.record_id).is_none_or(|round| *round < r.round));
        let old = std::mem::replace(&mut found.fields, block.fields.clone());
        for row in &mut found.rows {
            let by_key: BTreeMap<&str, &Option<String>> =
                old.iter().map(|f| f.key.as_str()).zip(row.values.iter()).collect();
            row.values = block.fields.iter().map(|f| by_key.get(f.key.as_str()).and_then(|v| (*v).clone())).collect();
        }
        found.form_name = block.form_name;
        found.rows.extend(block.rows);
    }
    out
}

/// Kurzname einer Domäne für Spaltenköpfe: „D1“ aus „D1 Randomisierung“, sonst „D“ und Nummer;
/// das Gesamturteil heißt „Gesamt“.
pub fn short(field: &Field, number: usize) -> String {
    if field.judgement == "overall" {
        return tr!("Gesamt");
    }
    match field.label.split_whitespace().next() {
        Some(head)
            if head.len() <= 4
                && head.chars().next().is_some_and(char::is_alphabetic)
                && head.chars().skip(1).all(|c| c.is_ascii_digit())
                && head.len() > 1 =>
        {
            head.to_string()
        }
        _ => format!("D{number}"),
    }
}

/// Farbe und Zeichen eines Urteils. Unbewertet: grau, der erste Wert ohne Stufe (etwa „Unklar“) mit
/// Fragezeichen, weitere (etwa „Nicht zutreffend“) mit Strich, damit sie in der Grafik unterscheidbar sind.
/// Leer: weiß ohne Zeichen.
pub fn look(field: &Field, value: Option<&str>) -> (&'static str, &'static str) {
    let Some(level) = value.and_then(|v| field.level(v)) else {
        return match value {
            Some(v) if field.unrated.iter().position(|u| u == v).is_some_and(|i| i > 0) => ("#bdbdbd", "–"),
            Some(_) => ("#9e9e9e", "?"),
            None => ("#ffffff", ""),
        };
    };
    let top = field.levels().saturating_sub(1).max(1);
    match level {
        0 => ("#2e7d32", "+"),
        l if l == top && field.levels() >= 4 => ("#6d1b1b", "!"),
        l if l == top => ("#c62828", "×"),
        l if l * 2 >= top && field.levels() >= 4 => ("#c62828", "×"),
        _ => ("#f9a825", "−"),
    }
}

/// `bewertung.csv`: je Quelle, Eintrag und Urteil eine Zeile. `name` gibt Autoren, Jahr und Titel einer Quelle.
pub(crate) fn csv(blocks: &[Block], name: &dyn Fn(&Uuid) -> (String, String, String)) -> String {
    let line = |cells: Vec<String>| cells.iter().map(|c| csv_field(c)).collect::<Vec<_>>().join(",") + "\n";
    let head =
        ["record_id", "authors", "year", "title", "instrument", "instance", "status", "domain", "kind", "judgement"];
    let mut out = line(head.map(String::from).into());
    for block in blocks {
        for row in &block.rows {
            let (authors, year, title) = name(&row.record_id);
            for (field, value) in block.fields.iter().zip(&row.values) {
                out.push_str(&line(vec![
                    row.record_id.to_string(),
                    authors.clone(),
                    year.clone(),
                    title.clone(),
                    block.form_name.clone(),
                    row.instance.clone().unwrap_or_default(),
                    row.status.to_string(),
                    field.label.clone(),
                    field.judgement.clone(),
                    value.clone().unwrap_or_default(),
                ]));
            }
        }
    }
    out
}

const FONT: &str = "font-family=\"Helvetica, Arial, sans-serif\" font-size=\"12\"";

fn wrap_svg(width: i64, height: i64, title: &str, body: &str) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\" \
         {FONT} fill=\"#222222\" role=\"img\" aria-label=\"{}\">\n<rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>\n{body}</svg>\n",
        xml(title)
    )
}

fn cut(text: &str, chars: usize) -> String {
    match text.chars().count() > chars {
        true => text.chars().take(chars.saturating_sub(1)).collect::<String>() + "…",
        false => text.to_string(),
    }
}

/// Name einer Domäne ohne den Kurznamen, mit dem er beginnt („Randomisierung“ aus „D1 Randomisierung“).
fn rest(field: &Field, number: usize) -> String {
    let head = short(field, number);
    match field.label.strip_prefix(&head) {
        Some(rest) if rest.starts_with(char::is_whitespace) => rest.trim().to_string(),
        _ => field.label.clone(),
    }
}

/// Legende eines Blocks: mit `domains` Kurzname und Domäne, dann die Stufen mit Farbe und Zeichen,
/// umbrochen vor dem rechten Rand `right`.
fn legend(block: &Block, x: i64, mut y: i64, right: i64, domains: bool, body: &mut String) -> i64 {
    for (i, field) in block.fields.iter().enumerate().filter(|_| domains) {
        body.push_str(&format!(
            "<text x=\"{x}\" y=\"{y}\"><tspan font-weight=\"bold\">{}</tspan> {}</text>\n",
            xml(&short(field, i + 1)),
            xml(&cut(&rest(field, i + 1), 90))
        ));
        y += 16;
    }
    y += if domains { 6 } else { 2 };
    let mut seen: Vec<(String, &str, &str)> = Vec::new();
    for field in &block.fields {
        for option in &field.options {
            let (color, sign) = look(field, Some(option));
            if !seen.iter().any(|(o, _, _)| o == option) {
                seen.push((option.clone(), color, sign));
            }
        }
    }
    let mut cx = x;
    for (option, color, sign) in seen {
        let wide = 30 + option.chars().count() as i64 * 7;
        if cx > x && cx + wide > right {
            cx = x;
            y += 20;
        }
        body.push_str(&format!(
            "<circle cx=\"{}\" cy=\"{}\" r=\"7\" fill=\"{color}\"/><text x=\"{}\" y=\"{}\" text-anchor=\"middle\" fill=\"#ffffff\" font-weight=\"bold\">{}</text>\
             <text x=\"{}\" y=\"{}\">{}</text>\n",
            cx + 7,
            y - 4,
            cx + 7,
            y,
            xml(sign),
            cx + 19,
            y,
            xml(&option)
        ));
        cx += wide;
    }
    y + 14
}

/// Ampel: je Formular ein Block mit einer Zeile je Quelle (und Eintrag) und einer Spalte je Domäne.
pub fn traffic_svg(blocks: &[Block], label: &dyn Fn(&Uuid) -> String) -> String {
    const LEFT: i64 = 300;
    const COL: i64 = 46;
    const ROW: i64 = 24;
    let width = LEFT + 20 + COL * blocks.iter().map(|b| b.fields.len() as i64).max().unwrap_or(1).max(8);
    let mut body = String::new();
    let mut y = 28;
    for block in blocks {
        body.push_str(&format!(
            "<text x=\"16\" y=\"{y}\" font-size=\"14\" font-weight=\"bold\">{}</text>\n",
            xml(&block.form_name)
        ));
        y += 26;
        for (i, field) in block.fields.iter().enumerate() {
            let x = LEFT + COL * i as i64 + COL / 2;
            body.push_str(&format!(
                "<text x=\"{x}\" y=\"{y}\" text-anchor=\"middle\" font-weight=\"bold\">{}</text>\n",
                xml(&short(field, i + 1))
            ));
        }
        y += 8;
        for (n, row) in block.rows.iter().enumerate() {
            let top = y + n as i64 * ROW;
            if n % 2 == 0 {
                body.push_str(&format!(
                    "<rect x=\"10\" y=\"{top}\" width=\"{}\" height=\"{ROW}\" fill=\"#f3f3f3\"/>\n",
                    width - 20
                ));
            }
            let mut name = label(&row.record_id);
            if let Some(instance) = &row.instance {
                name = format!("{name} · {instance}");
            }
            body.push_str(&format!("<text x=\"16\" y=\"{}\">{}</text>\n", top + 16, xml(&cut(&name, 44))));
            for (i, (field, value)) in block.fields.iter().zip(&row.values).enumerate() {
                let x = LEFT + COL * i as i64 + COL / 2;
                let (color, sign) = look(field, value.as_deref());
                let stroke = if value.is_none() { " stroke=\"#9e9e9e\" stroke-dasharray=\"2 2\"" } else { "" };
                body.push_str(&format!(
                    "<circle cx=\"{x}\" cy=\"{}\" r=\"9\" fill=\"{color}\"{stroke}/><text x=\"{x}\" y=\"{}\" text-anchor=\"middle\" fill=\"#ffffff\" font-weight=\"bold\">{}</text>\n",
                    top + 12,
                    top + 16,
                    xml(sign)
                ));
            }
        }
        y += block.rows.len() as i64 * ROW + 24;
        y = legend(block, 16, y, width - 16, true, &mut body) + 20;
    }
    if blocks.is_empty() {
        body.push_str(&format!("<text x=\"16\" y=\"{y}\">{}</text>\n", xml(&tr!("Noch keine Urteile."))));
        y += 20;
    }
    wrap_svg(width, y, &tr!("Bewertung je Quelle und Domäne"), &body)
}

/// Zusammenfassung: je Domäne ein Balken mit dem Anteil jeder Stufe an den Urteilen.
pub fn domains_svg(blocks: &[Block]) -> String {
    const LEFT: i64 = 300;
    const BAR: i64 = 420;
    const ROW: i64 = 26;
    let width = LEFT + BAR + 40;
    let mut body = String::new();
    let mut y = 28;
    for block in blocks {
        body.push_str(&format!(
            "<text x=\"16\" y=\"{y}\" font-size=\"14\" font-weight=\"bold\">{}</text>\n",
            xml(&block.form_name)
        ));
        y += 14;
        for (i, field) in block.fields.iter().enumerate() {
            let given: Vec<&str> =
                block.rows.iter().filter_map(|r| r.values.get(i).and_then(|v| v.as_deref())).collect();
            let top = y + i as i64 * ROW;
            body.push_str(&format!(
                "<text x=\"16\" y=\"{}\"{}>{}</text>\n",
                top + 17,
                if field.judgement == "overall" { " font-weight=\"bold\"" } else { "" },
                xml(&cut(
                    &match field.judgement.as_str() {
                        "overall" => field.label.clone(),
                        _ => format!("{} {}", short(field, i + 1), rest(field, i + 1)),
                    },
                    44
                ))
            ));
            if given.is_empty() {
                body.push_str(&format!(
                    "<rect x=\"{LEFT}\" y=\"{}\" width=\"{BAR}\" height=\"18\" fill=\"none\" stroke=\"#9e9e9e\" stroke-dasharray=\"3 3\"/>\n",
                    top + 4
                ));
                continue;
            }
            let mut x = LEFT;
            for option in &field.options {
                let n = given.iter().filter(|v| **v == option).count() as i64;
                if n == 0 {
                    continue;
                }
                let w = BAR * n / given.len() as i64;
                let (color, sign) = look(field, Some(option));
                let percent = (100 * n + given.len() as i64 / 2) / given.len() as i64;
                body.push_str(&format!(
                    "<rect x=\"{x}\" y=\"{}\" width=\"{w}\" height=\"18\" fill=\"{color}\"><title>{}: {n}</title></rect>\n",
                    top + 4,
                    xml(option)
                ));
                if w >= 34 {
                    body.push_str(&format!(
                        "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" fill=\"#ffffff\" font-weight=\"bold\">{sign} {percent} %</text>\n",
                        x + w / 2,
                        top + 17
                    ));
                }
                x += w;
            }
            body.push_str(&format!("<text x=\"{}\" y=\"{}\">n = {}</text>\n", LEFT + BAR + 6, top + 17, given.len()));
        }
        y += block.fields.len() as i64 * ROW + 18;
        // Die Domänen stehen schon an den Balken; die Legende nennt nur die Stufen.
        y = legend(block, 16, y, width - 16, false, &mut body) + 20;
    }
    if blocks.is_empty() {
        body.push_str(&format!("<text x=\"16\" y=\"{y}\">{}</text>\n", xml(&tr!("Noch keine Urteile."))));
        y += 20;
    }
    wrap_svg(width, y, &tr!("Bewertung je Domäne"), &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(label: &str, judgement: &str, options: &[&str], unrated: &[&str]) -> Field {
        serde_json::from_value(serde_json::json!({
            "key": "k", "label": label, "type": "choice", "options": options, "judgement": judgement, "unrated": unrated,
        }))
        .unwrap()
    }

    #[test]
    fn levels_give_colour_and_sign() {
        let rob2 = field("D1 Randomisierung", "domain", &["Niedrig", "Einige Bedenken", "Hoch"], &[]);
        assert_eq!(look(&rob2, Some("Niedrig")).1, "+");
        assert_eq!(look(&rob2, Some("Einige Bedenken")).1, "−");
        assert_eq!(look(&rob2, Some("Hoch")).1, "×");
        assert_eq!(look(&rob2, None).1, "");
        let robins = field(
            "Störfaktoren",
            "domain",
            &["Niedrig", "Moderat", "Schwer", "Kritisch", "Keine Angabe"],
            &["Keine Angabe"],
        );
        let signs: Vec<&str> = robins.options.iter().map(|o| look(&robins, Some(o)).1).collect();
        assert_eq!(signs, ["+", "−", "×", "!", "?"]);
        let qualitative =
            field("Q1", "domain", &["Ja", "Nein", "Unklar", "Nicht zutreffend"], &["Unklar", "Nicht zutreffend"]);
        let signs: Vec<&str> = qualitative.options.iter().map(|o| look(&qualitative, Some(o)).1).collect();
        assert_eq!(signs, ["+", "×", "?", "–"]);
        assert_eq!((short(&rob2, 1), short(&robins, 3)), ("D1".to_string(), "D3".to_string()));
    }

    #[test]
    fn an_overall_exclude_is_found_only_when_reconciled() {
        let overall = field("Gesamturteil", "overall", &["Einschließen", "Ausschließen"], &[]);
        let row = |status: &'static str, value: &str| Judged {
            record_id: Uuid::new_v4(),
            instance: None,
            status,
            values: vec![Some(value.to_string())],
            round: 1,
        };
        let rows = vec![row("done", "Ausschließen"), row("done", "Einschließen"), row("conflict", "Ausschließen")];
        let advised = rows[0].record_id;
        let block = Block { form_id: Uuid::new_v4(), form_name: "JBI".into(), fields: vec![overall], rows };
        assert_eq!(advised_exclusions(&[block]).into_iter().collect::<Vec<_>>(), [advised]);
    }
}
