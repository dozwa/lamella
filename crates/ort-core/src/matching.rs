//! Zeilen einer Datei aus einem anderen Programm den Einträgen des Reviews zuordnen: eine
//! vorgegebene Stichprobe, Entscheidungen aus Rayyan oder Covidence, die Ergebnisse eines
//! KI-Screenings. Nichts davon wird gespeichert; die Zuordnung ist eine Projektion.
//!
//! Die Datei ist eine Tabelle mit Kopfzeile (Komma, Semikolon oder Tabulator) oder eine Liste mit
//! einer Kennung je Zeile. Erkannt werden die Spalten für die eigene Kennung des anderen Programms
//! (`record_id`, `key`, `id`), `doi`, `pmid` sowie `title` mit `year`. Eine Zeile passt über die
//! erste Kennung, die genau einen Eintrag trifft, in dieser Reihenfolge: eigene Kennung (Feld `ID`
//! der importierten Datei, etwa RIS-`ID` oder BibTeX-Schlüssel, oder die ID im Review), DOI,
//! PMID, Titel mit Jahr.

use std::collections::BTreeMap;

use serde::Serialize;
use uuid::Uuid;

use crate::duplicates::normalize_title;
use crate::import::normalize_doi;
use crate::store::RecordRow;

/// Spalten, die eine Kennung des anderen Programms tragen.
pub const KEY_COLUMNS: [&str; 5] = ["record_id", "key", "id", "rayyan_id", "covidence_id"];
/// Höchstzahl der Zeilen, die eine Datei haben darf.
pub const MAX_ROWS: usize = 100_000;

/// Eine gelesene Tabelle: Spaltennamen in Kleinbuchstaben und die Zeilen dazu.
#[derive(Clone, Debug, Default)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl Table {
    /// Wert einer Spalte in einer Zeile; die erste der genannten Spalten, die es gibt.
    pub fn get<'a>(&self, row: &'a [String], names: &[&str]) -> Option<&'a str> {
        names
            .iter()
            .find_map(|name| self.columns.iter().position(|c| c == name))
            .and_then(|i| row.get(i))
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())
    }

    pub fn has(&self, name: &str) -> bool {
        self.columns.iter().any(|c| c == name)
    }

    /// Die verschiedenen Werte einer Spalte, in der Reihenfolge ihres ersten Auftretens.
    pub fn values(&self, name: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for row in &self.rows {
            if let Some(v) = self.get(row, &[name]) {
                if !out.iter().any(|o| o == v) {
                    out.push(v.to_string());
                }
            }
        }
        out
    }
}

/// Liest eine Tabelle. Ohne bekannte Spalte in der ersten Zeile ist jede Zeile eine Kennung.
pub fn read_table(text: &str) -> Table {
    let text = text.trim_start_matches('\u{feff}');
    let first = text.lines().next().unwrap_or_default();
    let delimiter = [',', ';', '\t'].into_iter().max_by_key(|d| first.matches(*d).count()).unwrap_or(',');
    let records = parse_delimited(text, delimiter);
    let Some(header) = records.first() else { return Table::default() };
    let columns: Vec<String> = header.iter().map(|h| h.trim().to_lowercase()).collect();
    let known =
        columns.iter().any(|c| KEY_COLUMNS.contains(&c.as_str()) || ["doi", "pmid", "title"].contains(&c.as_str()));
    if !known {
        // Eine Kennung je Zeile, ohne Kopfzeile.
        let rows = text
            .lines()
            .map(|l| l.trim().trim_matches('"').to_string())
            .filter(|l| !l.is_empty())
            .take(MAX_ROWS)
            .map(|l| vec![l])
            .collect();
        return Table { columns: vec!["identifier".into()], rows };
    }
    let rows = records.into_iter().skip(1).filter(|r| r.iter().any(|v| !v.trim().is_empty())).take(MAX_ROWS).collect();
    Table { columns, rows }
}

/// RFC 4180: Felder in Anführungszeichen dürfen Trennzeichen, Zeilenumbrüche und verdoppelte
/// Anführungszeichen enthalten.
fn parse_delimited(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            (true, '"') => quoted = false,
            (true, c) => field.push(c),
            (false, '"') if field.is_empty() => quoted = true,
            (false, c) if c == delimiter => row.push(std::mem::take(&mut field)),
            (false, '\r') => {}
            (false, '\n') => {
                row.push(std::mem::take(&mut field));
                out.push(std::mem::take(&mut row));
            }
            (false, c) => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        out.push(row);
    }
    out
}

/// Ergebnis einer Zuordnung: je Zeile der Eintrag oder nichts, dazu was nicht passte.
#[derive(Clone, Debug, Default, Serialize)]
pub struct RecordMatch {
    /// Zugeordnete Einträge in der Reihenfolge der Datei, ohne Wiederholung.
    pub ids: Vec<Uuid>,
    pub n_rows: usize,
    /// Zeilen ohne passenden Eintrag, beschrieben durch ihre Kennung oder ihren Titel.
    pub unmatched: Vec<String>,
}

/// Findet Einträge über ihre Kennungen.
pub struct Matcher {
    keys: BTreeMap<String, Vec<Uuid>>,
    dois: BTreeMap<String, Vec<Uuid>>,
    pmids: BTreeMap<String, Vec<Uuid>>,
    titles: BTreeMap<(String, Option<i64>), Vec<Uuid>>,
    titles_only: BTreeMap<String, Vec<Uuid>>,
}

fn title_key(title: &str) -> String {
    normalize_title(title).into_iter().collect()
}

impl Matcher {
    pub fn new(records: &[RecordRow]) -> Matcher {
        let mut m = Matcher {
            keys: BTreeMap::new(),
            dois: BTreeMap::new(),
            pmids: BTreeMap::new(),
            titles: BTreeMap::new(),
            titles_only: BTreeMap::new(),
        };
        for r in records {
            m.keys.entry(r.id.to_string()).or_default().push(r.id);
            if let Some(key) = r.raw.get("ID").and_then(|v| v.as_str()).map(str::trim).filter(|k| !k.is_empty()) {
                m.keys.entry(key.to_lowercase()).or_default().push(r.id);
            }
            if !r.doi.is_empty() {
                m.dois.entry(normalize_doi(&r.doi)).or_default().push(r.id);
            }
            if !r.pmid.is_empty() {
                m.pmids.entry(r.pmid.trim().to_string()).or_default().push(r.id);
            }
            let title = title_key(&r.title);
            if title.chars().count() >= 10 {
                m.titles.entry((title.clone(), r.year)).or_default().push(r.id);
                m.titles_only.entry(title).or_default().push(r.id);
            }
        }
        m
    }

    fn one(map: Option<&Vec<Uuid>>) -> Option<Uuid> {
        map.filter(|ids| ids.len() == 1).map(|ids| ids[0])
    }

    /// Eintrag zu einer Zeile der Tabelle.
    pub fn find(&self, table: &Table, row: &[String]) -> Option<Uuid> {
        if let Some(id) = table.get(row, &["identifier"]) {
            return self.find_identifier(id);
        }
        let key = table.get(row, &KEY_COLUMNS).and_then(|k| Self::one(self.keys.get(&k.to_lowercase())));
        let doi = || table.get(row, &["doi"]).and_then(|d| Self::one(self.dois.get(&normalize_doi(d))));
        let pmid = || table.get(row, &["pmid", "pubmed_id"]).and_then(|p| Self::one(self.pmids.get(p)));
        let title = || {
            let title = title_key(table.get(row, &["title"])?);
            let year = table.get(row, &["year"]).and_then(|y| y.parse::<i64>().ok());
            Self::one(self.titles.get(&(title.clone(), year))).or_else(|| match year {
                None => Self::one(self.titles_only.get(&title)),
                Some(_) => None,
            })
        };
        key.or_else(doi).or_else(pmid).or_else(title)
    }

    /// Eintrag zu einem Eintrag einer eingelesenen Datei: DOI, PMID, Titel mit Jahr, zuletzt die eigene
    /// Kennung (`ID`). Eine Kennung nur aus Ziffern zählt nicht: RIS-Dateien zählen oft nur durch.
    pub fn find_item(&self, item: &crate::import::Item) -> Option<Uuid> {
        let key = item.raw.get("ID").and_then(|v| v.as_str()).map(str::trim);
        let key = key.filter(|k| !k.is_empty() && !k.bytes().all(|b| b.is_ascii_digit()));
        let key = || key.and_then(|k| Self::one(self.keys.get(&k.to_lowercase())));
        let doi =
            || Some(&item.doi).filter(|d| !d.is_empty()).and_then(|d| Self::one(self.dois.get(&normalize_doi(d))));
        let pmid = || Some(item.pmid.trim()).filter(|p| !p.is_empty()).and_then(|p| Self::one(self.pmids.get(p)));
        let title = || {
            let title = title_key(&item.title);
            Self::one(self.titles.get(&(title.clone(), item.year))).or_else(|| match item.year {
                None => Self::one(self.titles_only.get(&title)),
                Some(_) => None,
            })
        };
        doi().or_else(pmid).or_else(title).or_else(key)
    }

    /// Eine einzelne Kennung: eigene Kennung, DOI oder PMID.
    pub fn find_identifier(&self, value: &str) -> Option<Uuid> {
        let value = value.trim();
        Self::one(self.keys.get(&value.to_lowercase()))
            .or_else(|| Self::one(self.dois.get(&normalize_doi(value))))
            .or_else(|| Self::one(self.pmids.get(value)))
    }
}

/// Wie eine Zeile in Meldungen heißt: ihre Kennung, sonst ihr Titel.
pub fn label(table: &Table, row: &[String]) -> String {
    let mut names = vec!["identifier"];
    names.extend(KEY_COLUMNS);
    names.extend(["doi", "pmid", "title"]);
    table.get(row, &names).map(|v| v.chars().take(120).collect()).unwrap_or_default()
}

/// Ordnet jede Zeile einer Tabelle einem Eintrag zu.
pub fn match_table(table: &Table, records: &[RecordRow]) -> RecordMatch {
    let matcher = Matcher::new(records);
    let mut out = RecordMatch { n_rows: table.rows.len(), ..Default::default() };
    for row in &table.rows {
        match matcher.find(table, row) {
            Some(id) if !out.ids.contains(&id) => out.ids.push(id),
            Some(_) => {}
            None => out.unmatched.push(label(table, row)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_quoted_fields_and_guesses_the_delimiter() {
        let t = read_table("record_id;title\n\"a;1\";\"Er sagte \"\"ja\"\"\nund ging\"\nb;Zwei\n");
        assert_eq!(t.columns, ["record_id", "title"]);
        assert_eq!(
            t.rows,
            vec![vec!["a;1".to_string(), "Er sagte \"ja\"\nund ging".into()], vec!["b".into(), "Zwei".into()]]
        );
        let plain = read_table("10.1/abc\n\n12345\n");
        assert_eq!(plain.columns, ["identifier"]);
        assert_eq!(plain.rows.len(), 2);
    }
}
