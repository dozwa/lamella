//! Bibliotheken anderer Literaturverwaltungen lesen (#43): EndNote, Citavi, JabRef.
//!
//! Zotero wird über seine laufende Schnittstelle angesprochen, diese Programme über ihre Datei auf der
//! Platte. Heraus kommt dasselbe wie aus einem Export: Einträge mit Dateiverweisen ([`import::Item`]) und die
//! Ordner, in denen die Dateien liegen. Damit gehen sie denselben Weg wie ein Export: als Import
//! (`Review::import_library`) oder nur zum Zuordnen der Volltexte (`Review::link_library`, Herkunft `folder`).
//! Wo die Bibliothek liegt, steht lokal in `meta` und nie im Log oder in einem Paket. Verknüpft die Leitung
//! eine Bibliothek von EndNote, Citavi oder JabRef, stehen Programm und Dateiname im Log (`LibraryLinked`);
//! Volltexte können dann in der Bibliothek bleiben (Herkunft `library`), wie bei Zotero.
//!
//! - **EndNote** (ab X9.3): `<Name>.enl` ist SQLite, die Anhänge liegen in `<Name>.Data/PDF`. Auf dem Mac ist
//!   `<Name>.enlp` ein Ordner mit beidem. Die Haupttabelle heißt `refs`, in älteren Fassungen `enl_refs`.
//! - **Citavi** 6 und 7: `<Name>.ctv6` ist SQLite, die Anhänge liegen in `Citavi Attachments` daneben.
//!   `<Name>.ctv6archive` ist ein ZIP mit beidem; es wird in einen Ordner der App entpackt.
//! - **JabRef**: die `.bib`-Datei selbst; die Ordner nennt sie in `jabref-meta` ([`import::jabref_dirs`]).
//! - Ein gewöhnlicher **Export** (RIS, BibTeX, EndNote XML) lässt sich genauso verknüpfen und neu lesen.
//!
//! Keines der Formate ist dokumentiert. Gelesen wird deshalb nur lesend und nachsichtig: Spalten, die es
//! nicht gibt, bleiben leer; fehlt eine Tabelle, sagt die Meldung, was erwartet wurde.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::{conflict, invalid, not_found, Result};
use crate::event::sha256_hex;
use crate::fulltext_links::{candidates, LinksRead};
use crate::import::{self, Item};
use crate::service::{require, ImportRead, ImportSource, Review, MANAGE_ROLES, ROLES, WRITE_ROLES};
use crate::store::BatchRow;
use crate::tr;

const LIBRARY_KEY: &str = "library";
/// Programme, deren Bibliothek gelesen wird; `export` ist eine Exportdatei eines beliebigen Programms.
pub const TOOLS: [&str; 4] = ["endnote", "citavi", "jabref", "export"];
/// Mehr entpackt die App aus einem Citavi-Archiv nicht.
const MAX_ARCHIVE_BYTES: u64 = 50 * 1024 * 1024 * 1024;

/// Name des Programms, wie er angezeigt wird.
pub fn label(tool: &str) -> String {
    match tool {
        "endnote" => "EndNote".into(),
        "citavi" => "Citavi".into(),
        "jabref" => "JabRef".into(),
        _ => tr!("Exportdatei"),
    }
}

/// Die verknüpfte Bibliothek dieses Rechners.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryLink {
    pub tool: String,
    pub path: String,
    /// Ordner, in denen die Dateien der Bibliothek liegen, wie beim letzten Lesen gefunden.
    #[serde(default)]
    pub bases: Vec<String>,
}

/// Ein Eintrag, den die Leitung von Hand anlegt.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct ManualRecord {
    pub title: String,
    #[serde(default)]
    pub authors: String,
    #[serde(default)]
    pub year: Option<i64>,
    #[serde(default)]
    pub journal: String,
    #[serde(default)]
    pub doi: String,
    #[serde(default)]
    pub pmid: String,
    #[serde(default)]
    pub url: String,
    #[serde(default, rename = "abstract")]
    pub abstract_text: String,
}

/// Einträge aus der Antwort von Zoteros Schnittstelle (`…/items`): alles außer Anhängen, Notizen und
/// Markierungen. Die PDFs ordnet weiter „In Zotero suchen“ zu.
pub fn zotero_items(answer: &Value) -> Vec<Item> {
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_string();
    let mut out = Vec::new();
    for entry in answer.as_array().into_iter().flatten() {
        let data = &entry["data"];
        let kind = text(data, "itemType");
        if matches!(kind.as_str(), "attachment" | "note" | "annotation" | "") || text(data, "title").is_empty() {
            continue;
        }
        let authors: Vec<String> = data["creators"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| matches!(text(c, "creatorType").as_str(), "author" | ""))
            .map(|c| match (text(c, "lastName"), text(c, "firstName")) {
                (last, first) if !last.is_empty() && !first.is_empty() => format!("{last}, {first}"),
                (last, _) if !last.is_empty() => last,
                _ => text(c, "name"),
            })
            .filter(|name| !name.is_empty())
            .collect();
        let extra = text(data, "extra");
        let in_extra = |label: &str| {
            extra.lines().find_map(|l| l.trim().strip_prefix(label).map(|v| v.trim().to_string())).unwrap_or_default()
        };
        let doi = match text(data, "DOI") {
            doi if doi.is_empty() => in_extra("DOI:"),
            doi => doi,
        };
        let keywords: Vec<String> =
            data["tags"].as_array().into_iter().flatten().map(|t| text(t, "tag")).filter(|t| !t.is_empty()).collect();
        let mut raw = Map::new();
        for (key, value) in [
            ("type", kind),
            ("ID", text(entry, "key")),
            ("volume", text(data, "volume")),
            ("number", text(data, "issue")),
            ("pages", text(data, "pages")),
        ] {
            if !value.is_empty() {
                raw.insert(key.into(), Value::String(value));
            }
        }
        let journal = [text(data, "publicationTitle"), text(data, "bookTitle"), text(data, "publisher")]
            .into_iter()
            .find(|v| !v.is_empty())
            .unwrap_or_default();
        out.push(Item {
            title: text(data, "title"),
            abstract_text: text(data, "abstractNote"),
            authors: authors.join("; "),
            year: import::year_of(&text(data, "date")),
            journal,
            doi: if doi.is_empty() { doi } else { import::normalize_doi(&doi) },
            pmid: in_extra("PMID:").chars().filter(char::is_ascii_digit).collect(),
            url: text(data, "url"),
            keywords: keywords.join("; "),
            raw: Value::Object(raw),
            files: Vec::new(),
        });
    }
    out
}

/// Eine gelesene Bibliothek.
#[derive(Clone, Debug)]
pub struct LibraryRead {
    pub tool: &'static str,
    /// Name der Datei, wie er im Import steht.
    pub name: String,
    pub sha256: String,
    pub items: Vec<Item>,
    /// Ordner, in denen relative Dateiverweise gesucht werden.
    pub bases: Vec<PathBuf>,
}

/// Was eine Bibliothek enthält, bevor etwas übernommen wird.
#[derive(Clone, Debug, Serialize)]
pub struct LibraryPreview {
    pub tool: &'static str,
    pub name: String,
    pub n_items: usize,
    /// Einträge, die eine Datei nennen.
    pub n_with_files: usize,
    /// Davon mit einer Datei, die auf diesem Rechner liegt.
    pub n_found: usize,
}

impl LibraryRead {
    pub fn preview(&self) -> LibraryPreview {
        let with_files: Vec<&Item> = self.items.iter().filter(|i| !i.files.is_empty()).collect();
        let found = |item: &&&Item| item.files.iter().any(|f| candidates(f, &self.bases).iter().any(|p| p.is_file()));
        LibraryPreview {
            tool: self.tool,
            name: self.name.clone(),
            n_items: self.items.len(),
            n_with_files: with_files.len(),
            n_found: with_files.iter().filter(found).count(),
        }
    }
}

fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Welches Programm hat diese Datei geschrieben? Entscheidet nach der Endung.
pub fn detect(path: &Path) -> Result<&'static str> {
    match extension(path).as_str() {
        "enl" | "enlp" => Ok("endnote"),
        "ctv6" | "ctv5" | "ctv6archive" | "ctv5archive" => Ok("citavi"),
        "bib" | "bibtex" => Ok("jabref"),
        "ris" | "xml" | "txt" | "nbib" => Ok("export"),
        "enlx" => Err(invalid(tr!(
            "Das ist eine komprimierte EndNote-Bibliothek. Öffne sie einmal in EndNote und wähle dann die Datei mit der Endung .enl."
        ))),
        "ctv6bak" | "ctv5bak" => Err(invalid(tr!(
            "Das ist eine Sicherungskopie von Citavi; sie enthält keine Anhänge. Wähle das Projekt (.ctv6) oder ein Archiv (.ctv6archive)."
        ))),
        _ => Err(invalid(tr!(
            "Diese Datei kenne ich nicht. Gelesen werden EndNote (.enl), Citavi (.ctv6, .ctv6archive), JabRef (.bib) und Exporte (RIS, BibTeX, EndNote XML)."
        ))),
    }
}

/// Liest eine Bibliothek. `unpack` ist der Ordner, in den ein Citavi-Archiv entpackt wird; sein Inhalt wird
/// dabei ersetzt.
pub fn read(path: &Path, unpack: Option<&Path>) -> Result<LibraryRead> {
    let tool = detect(path)?;
    if !path.exists() {
        return Err(not_found(tr!("Die Bibliothek „{}“ ist auf diesem Rechner nicht zu finden.", path.display())));
    }
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut read = match tool {
        "endnote" => endnote(path)?,
        "citavi" if extension(path).ends_with("archive") => {
            let into = unpack.ok_or_else(|| invalid(tr!("Für ein Citavi-Archiv fehlt der Ordner zum Entpacken.")))?;
            let project = unpack_archive(path, into)?;
            let mut read = citavi(&project)?;
            // Geprüft wird das Archiv, nicht die entpackte Kopie.
            read.sha256 = sha256_hex(&std::fs::read(path)?);
            read
        }
        "citavi" => citavi(path)?,
        _ => {
            let bytes = std::fs::read(path)?;
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let format = import::detect_format(&name, &text)?;
            LibraryRead {
                tool,
                name: String::new(),
                sha256: sha256_hex(&bytes),
                items: import::parse(format, &text)?,
                bases: import::file_bases(format, &text, Some(&dir)),
            }
        }
    };
    read.name = name;
    Ok(read)
}

// ---------------------------------------------------------------- SQLite anderer Programme

/// Öffnet die Datei eines anderen Programms nur lesend. Sortierfolgen, die nur das Programm kennt (EndNote:
/// `ENCI_Base`), werden durch einen einfachen Vergleich ersetzt, damit Abfragen nicht daran scheitern.
fn open(path: &Path, program: &str) -> Result<Connection> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .map_err(|e| unreadable(program, &e))?;
    conn.busy_timeout(Duration::from_millis(1500))?;
    conn.collation_needed(|conn, name| conn.create_collation(name, |a, b| a.cmp(b)))?;
    // Die erste Abfrage zeigt, ob die Datei eine Datenbank ist und ob das Programm sie gerade sperrt.
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0))
        .map_err(|e| unreadable(program, &e))?;
    Ok(conn)
}

fn unreadable(program: &str, error: &rusqlite::Error) -> crate::error::Error {
    use rusqlite::ErrorCode::{DatabaseBusy, DatabaseLocked};
    match error.sqlite_error_code() {
        Some(DatabaseBusy | DatabaseLocked) => conflict(tr!(
            "{} hat die Bibliothek gerade geöffnet und sperrt sie. Schließe {} und versuche es erneut.",
            program,
            program
        )),
        _ => invalid(tr!("Die Datei lässt sich nicht als Bibliothek von {} lesen: {}", program, error)),
    }
}

fn tables(conn: &Connection) -> Result<BTreeSet<String>> {
    let mut stmt = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?;
    let names = stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<BTreeSet<_>>>()?;
    Ok(names)
}

/// Zeilen einer Tabelle als Text je gewünschter Spalte; Spalten, die es nicht gibt, bleiben leer. Bezeichner
/// werden mit ihrer Schreibweise aus der Datei eingesetzt, nie aus einer Eingabe.
fn rows(conn: &Connection, table: &str, wanted: &[&str], filter: &str) -> Result<Vec<Vec<Cell>>> {
    let mut stmt = conn.prepare("SELECT name FROM pragma_table_info(?1)")?;
    let existing = stmt.query_map([table], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let columns: Vec<String> = wanted
        .iter()
        .map(|w| match existing.iter().find(|e| e.eq_ignore_ascii_case(w)) {
            Some(name) => format!("\"{}\"", name.replace('"', "\"\"")),
            None => "NULL".to_string(),
        })
        .collect();
    let sql = format!("SELECT {} FROM \"{}\" {}", columns.join(", "), table.replace('"', "\"\""), filter);
    let mut stmt = conn.prepare(&sql)?;
    let n = wanted.len();
    let out = stmt
        .query_map([], |r| (0..n).map(|i| r.get_ref(i).map(Cell::from)).collect::<rusqlite::Result<Vec<Cell>>>())?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(out)
}

/// Ein Wert, wie er gebraucht wird: als Text oder als Schlüssel (Citavi nutzt 16 Bytes als Kennung).
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Cell {
    text: String,
    key: Vec<u8>,
}

impl From<ValueRef<'_>> for Cell {
    fn from(value: ValueRef<'_>) -> Cell {
        match value {
            ValueRef::Null => Cell::default(),
            ValueRef::Integer(n) => Cell { text: n.to_string(), key: n.to_string().into_bytes() },
            ValueRef::Real(x) => Cell { text: x.to_string(), key: Vec::new() },
            ValueRef::Text(bytes) => {
                Cell { text: String::from_utf8_lossy(bytes).trim().to_string(), key: bytes.to_vec() }
            }
            ValueRef::Blob(bytes) => Cell { text: String::new(), key: bytes.to_vec() },
        }
    }
}

fn lines(text: &str) -> String {
    text.split(['\r', '\n']).map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("; ")
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Rohfelder eines Eintrags; leere bleiben weg. Band, Heft und Seiten heißen so, wie der Dublettenabgleich
/// sie sucht.
fn raw(pairs: &[(&str, &str)]) -> Value {
    let map: Map<String, Value> = pairs
        .iter()
        .filter(|(_, v)| !v.trim().is_empty())
        .map(|(k, v)| (k.to_string(), Value::String(one_line(v))))
        .collect();
    Value::Object(map)
}

// ---------------------------------------------------------------- EndNote

fn endnote(path: &Path) -> Result<LibraryRead> {
    // Auf dem Mac ist die Bibliothek oft ein Paket: ein Ordner mit der .enl und dem Ordner .Data.
    let file = if path.is_dir() {
        std::fs::read_dir(path)?
            .flatten()
            .map(|e| e.path())
            .find(|p| extension(p) == "enl")
            .ok_or_else(|| invalid(tr!("In diesem EndNote-Paket liegt keine Bibliothek (.enl).")))?
    } else {
        path.to_path_buf()
    };
    let conn = open(&file, "EndNote")?;
    let known = tables(&conn)?;
    let table = ["refs", "enl_refs"].into_iter().find(|t| known.contains(*t)).ok_or_else(|| {
        invalid(tr!(
            "Diese EndNote-Bibliothek hat einen Aufbau, den ich nicht kenne (keine Tabelle „refs“). Gelesen werden Bibliotheken ab EndNote X9.3. Als Ausweg: in EndNote als XML exportieren."
        ))
    })?;
    const FIELDS: [&str; 17] = [
        "id",
        "trash_state",
        "reference_type",
        "author",
        "year",
        "title",
        "secondary_title",
        "volume",
        "number",
        "pages",
        "keywords",
        "abstract",
        "url",
        "electronic_resource_number",
        "accession_number",
        "name_of_database",
        "database_provider",
    ];
    let mut files: BTreeMap<Vec<u8>, Vec<(i64, String)>> = BTreeMap::new();
    if known.contains("file_res") {
        for row in rows(&conn, "file_res", &["refs_id", "file_path", "file_pos"], "")? {
            let reference = row[1].text.replace('\\', "/");
            if reference.is_empty() {
                continue;
            }
            // Ohne Laufwerk oder Wurzel liegt die Datei im Ordner `PDF` der Bibliothek.
            let absolute =
                reference.starts_with('/') || reference.contains("://") || reference.as_bytes().get(1) == Some(&b':');
            let reference = if absolute { row[1].text.clone() } else { format!("internal-pdf://{reference}") };
            files.entry(row[0].key.clone()).or_default().push((row[2].text.parse().unwrap_or(0), reference));
        }
    }
    let mut items = Vec::new();
    for row in rows(&conn, table, &FIELDS, "")? {
        let get = |i: usize| row[i].text.as_str();
        if !matches!(get(1), "" | "0") {
            continue;
        }
        let provider = format!("{} {}", get(15), get(16)).to_lowercase();
        let from_pubmed = ["nlm", "pubmed", "medline"].iter().any(|p| provider.contains(p));
        let pmid = if from_pubmed && !get(14).is_empty() && get(14).chars().all(|c| c.is_ascii_digit()) {
            get(14)
        } else {
            ""
        };
        let mut attached = files.remove(&row[0].key).unwrap_or_default();
        attached.sort();
        items.push(Item {
            title: one_line(get(5)),
            abstract_text: one_line(get(11)),
            authors: lines(get(3)),
            year: import::year_of(get(4)),
            journal: one_line(get(6)),
            doi: import::normalize_doi(get(13)),
            pmid: pmid.to_string(),
            url: get(12).split(['\r', '\n']).map(str::trim).find(|l| !l.is_empty()).unwrap_or_default().to_string(),
            keywords: lines(get(10)),
            raw: raw(&[
                ("type", get(2)),
                ("volume", get(7)),
                ("number", get(8)),
                ("pages", get(9)),
                ("accession-num", get(14)),
                ("rec-number", get(0)),
            ]),
            files: attached.into_iter().map(|(_, f)| f).collect(),
        });
    }
    let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
    Ok(LibraryRead {
        tool: "endnote",
        name: String::new(),
        sha256: sha256_hex(&std::fs::read(&file)?),
        items,
        bases: vec![dir.join(format!("{stem}.Data")), dir],
    })
}

// ---------------------------------------------------------------- Citavi

/// Der Dateiverweis aus `Location.Address`: ab Citavi 6 JSON mit `LinkedResourceType` (1 = Datei im Ordner
/// der Anhänge, 5 = Adresse im Netz), in Citavi 5 der bloße Pfad.
fn citavi_file(address: &str) -> Option<String> {
    let address = address.trim();
    let reference = match serde_json::from_str::<Value>(address) {
        Ok(Value::Object(object)) => {
            let text = |key: &str| object.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_string();
            // Bei einem Cloud-Projekt liegt die Datei im Zwischenspeicher von Citavi.
            [text("CacheFilePath"), text("UriString"), text("OriginalString")].into_iter().find(|t| !t.is_empty())?
        }
        _ => address.to_string(),
    };
    let lower = reference.to_lowercase();
    let web = ["http://", "https://", "ftp://", "www."].iter().any(|p| lower.starts_with(p));
    (!reference.is_empty() && !web).then_some(reference)
}

/// Seiten aus Citavis Angabe: `<sp>…</sp><ep>…</ep><os>991-1008</os>`; die letzte `os` ist der ganze Bereich.
fn citavi_pages(text: &str) -> String {
    match text.rfind("<os>") {
        Some(at) => text[at + 4..].split("</os>").next().unwrap_or_default().trim().to_string(),
        None => text.trim().to_string(),
    }
}

fn citavi(path: &Path) -> Result<LibraryRead> {
    let conn = open(path, "Citavi")?;
    let known = tables(&conn)?;
    if !known.contains("Reference") {
        return Err(invalid(tr!(
            "Dieses Citavi-Projekt hat einen Aufbau, den ich nicht kenne (keine Tabelle „Reference“). Gelesen werden lokale Projekte von Citavi 5 bis 7. Als Ausweg: in Citavi als BibTeX exportieren."
        )));
    }
    let has = |table: &str| known.contains(table);
    // Namen je Kennung: Personen, Zeitschriften, Schlagwörter.
    let mut people: BTreeMap<Vec<u8>, String> = BTreeMap::new();
    if has("Person") {
        for row in rows(&conn, "Person", &["ID", "LastName", "FirstName", "MiddleName", "Prefix"], "")? {
            let given = one_line(&format!("{} {} {}", row[2].text, row[3].text, row[4].text));
            let name = if given.is_empty() { row[1].text.clone() } else { format!("{}, {given}", row[1].text) };
            people.insert(row[0].key.clone(), name);
        }
    }
    let names = |table: &str| -> Result<BTreeMap<Vec<u8>, String>> {
        if !has(table) {
            return Ok(BTreeMap::new());
        }
        Ok(rows(&conn, table, &["ID", "Name"], "")?
            .into_iter()
            .map(|r| (r[0].key.clone(), r[1].text.clone()))
            .collect())
    };
    let periodicals = names("Periodical")?;
    let keywords = names("Keyword")?;
    let mut authors: BTreeMap<Vec<u8>, Vec<(i64, String)>> = BTreeMap::new();
    if has("ReferenceAuthor") {
        for row in rows(&conn, "ReferenceAuthor", &["ReferenceID", "PersonID", "Index"], "")? {
            if let Some(name) = people.get(&row[1].key) {
                authors.entry(row[0].key.clone()).or_default().push((row[2].text.parse().unwrap_or(0), name.clone()));
            }
        }
    }
    let mut tagged: BTreeMap<Vec<u8>, Vec<String>> = BTreeMap::new();
    if has("ReferenceKeyword") {
        for row in rows(&conn, "ReferenceKeyword", &["ReferenceID", "KeywordID"], "")? {
            if let Some(name) = keywords.get(&row[1].key) {
                tagged.entry(row[0].key.clone()).or_default().push(name.clone());
            }
        }
    }
    let mut files: BTreeMap<Vec<u8>, Vec<String>> = BTreeMap::new();
    if has("Location") {
        for row in rows(&conn, "Location", &["ReferenceID", "Address", "MirrorsReferencePropertyId"], "")? {
            // Ein Ort, der nur ein Feld des Eintrags spiegelt (DOI, PubMed), ist kein Anhang.
            if !row[2].text.is_empty() {
                continue;
            }
            files.entry(row[0].key.clone()).or_default().extend(citavi_file(&row[1].text));
        }
    }
    const FIELDS: [&str; 15] = [
        "ID",
        "ReferenceType",
        "Title",
        "Subtitle",
        "Year",
        "Abstract",
        "DOI",
        "PubMedID",
        "PeriodicalID",
        "Volume",
        "Number",
        "PageRange",
        "OnlineAddress",
        "BibTeXKey",
        "ISBN",
    ];
    let mut items = Vec::new();
    for row in rows(&conn, "Reference", &FIELDS, "")? {
        let get = |i: usize| row[i].text.as_str();
        let id = &row[0].key;
        let title = match (one_line(get(2)), one_line(get(3))) {
            (title, subtitle) if subtitle.is_empty() => title,
            (title, subtitle) => format!("{title}: {subtitle}"),
        };
        let mut by = authors.remove(id).unwrap_or_default();
        by.sort();
        let pages = citavi_pages(get(11));
        items.push(Item {
            title,
            abstract_text: one_line(get(5)),
            authors: by.into_iter().map(|(_, name)| name).collect::<Vec<_>>().join("; "),
            year: import::year_of(get(4)),
            journal: periodicals.get(&row[8].key).cloned().unwrap_or_default(),
            doi: import::normalize_doi(get(6)),
            pmid: get(7).chars().filter(char::is_ascii_digit).take(32).collect(),
            url: get(12).to_string(),
            keywords: tagged.remove(id).unwrap_or_default().join("; "),
            raw: raw(&[
                ("type", get(1)),
                ("volume", get(9)),
                ("number", get(10)),
                ("pages", &pages),
                ("isbn", get(14)),
                ("ID", get(13)),
            ]),
            files: files.remove(id).unwrap_or_default(),
        });
    }
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut bases = Vec::new();
    if has("ProjectSettings") {
        for row in rows(&conn, "ProjectSettings", &["Key", "Value"], "")? {
            let folder = PathBuf::from(&row[1].text);
            if row[0].text.contains("AttachmentsFolderPath") && folder.is_absolute() {
                bases.push(folder);
            }
        }
    }
    bases.push(dir.join("Citavi Attachments"));
    bases.push(dir);
    Ok(LibraryRead { tool: "citavi", name: String::new(), sha256: sha256_hex(&std::fs::read(path)?), items, bases })
}

/// Entpackt ein Citavi-Archiv nach `into` (der Inhalt dort wird ersetzt) und gibt das Projekt darin zurück.
fn unpack_archive(archive: &Path, into: &Path) -> Result<PathBuf> {
    let bad = |e: zip::result::ZipError| invalid(tr!("Das Citavi-Archiv lässt sich nicht öffnen: {}", e));
    let mut zip = zip::ZipArchive::new(std::fs::File::open(archive)?).map_err(bad)?;
    if into.exists() {
        std::fs::remove_dir_all(into)?;
    }
    std::fs::create_dir_all(into)?;
    let (mut project, mut total) = (None, 0u64);
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(bad)?;
        // Namen, die aus dem Ordner hinausführen, werden übergangen.
        let Some(inner) = entry.enclosed_name() else { continue };
        let target = into.join(inner);
        if entry.is_dir() {
            std::fs::create_dir_all(&target)?;
            continue;
        }
        total += entry.size();
        if total > MAX_ARCHIVE_BYTES {
            return Err(invalid(tr!("Das Citavi-Archiv ist entpackt größer als 50 GB; so viel lese ich nicht.")));
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::io::copy(&mut entry, &mut std::fs::File::create(&target)?)?;
        if matches!(extension(&target).as_str(), "ctv6" | "ctv5") && project.is_none() {
            project = Some(target);
        }
    }
    project.ok_or_else(|| invalid(tr!("In diesem Archiv liegt kein Citavi-Projekt (.ctv6).")))
}

// ---------------------------------------------------------------- Review

impl Review {
    /// Die auf diesem Rechner verknüpfte Bibliothek.
    pub fn library(&self) -> Result<Option<LibraryLink>> {
        Ok(self.store.meta(LIBRARY_KEY)?.and_then(|text| serde_json::from_str(&text).ok()))
    }

    /// Merkt sich die Bibliothek oder löst die Verknüpfung. Lokal: Jede Person hat ihre eigene.
    pub fn set_library(&self, path: Option<&Path>) -> Result<Option<LibraryLink>> {
        require(&self.state()?, &self.me.actor_id, &ROLES)?;
        let link = match path {
            None => None,
            Some(path) => {
                let tool = detect(path)?;
                let path = path.canonicalize().map_err(|_| {
                    not_found(tr!("Die Bibliothek „{}“ ist auf diesem Rechner nicht zu finden.", path.display()))
                })?;
                Some(LibraryLink {
                    tool: tool.to_string(),
                    path: path.to_string_lossy().to_string(),
                    bases: Vec::new(),
                })
            }
        };
        let text = link.as_ref().map(serde_json::to_string).transpose()?.unwrap_or_default();
        self.store.set_meta(LIBRARY_KEY, &text)?;
        Ok(link)
    }

    /// Hält fest, was das Lesen der verknüpften Bibliothek ergab: lokal die Ordner ihrer Dateien, und, wenn
    /// die Leitung eine Bibliothek von EndNote, Citavi oder JabRef verknüpft, im Log Programm und Dateiname
    /// (`LibraryLinked`). Damit können Volltexte in der Bibliothek bleiben; jede Person verknüpft ihre Kopie.
    pub fn remember_library(&self, read: &LibraryRead) -> Result<()> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &ROLES)?;
        let Some(mut link) = self.library()? else { return Ok(()) };
        link.bases =
            read.bases.iter().filter_map(|b| b.canonicalize().ok()).map(|b| b.to_string_lossy().to_string()).collect();
        self.store.set_meta(LIBRARY_KEY, &serde_json::to_string(&link)?)?;
        let team = crate::fulltext::TeamLibrary { tool: read.tool.to_string(), name: read.name.clone() };
        let manage = require(&state, &self.me.actor_id, &MANAGE_ROLES).is_ok();
        if manage
            && crate::catalog::LIBRARY_TOOLS.contains(&read.tool)
            && self.fulltexts()?.library.as_ref() != Some(&team)
        {
            self.append("LibraryLinked", None, serde_json::json!({ "tool": team.tool, "name": team.name }))?;
        }
        Ok(())
    }

    /// Wo eine Datei der Bibliothek auf diesem Rechner liegt; `relative` ist der Pfad aus dem Log.
    pub(crate) fn library_file(&self, relative: &str) -> Result<PathBuf> {
        let link = self.library()?.ok_or_else(|| {
            not_found(tr!("Dieser Volltext liegt in der Bibliothek der Literaturverwaltung. Verknüpfe deine Kopie im Reiter „Volltexte“."))
        })?;
        link.bases.iter().map(|b| Path::new(b).join(relative)).find(|p| p.is_file()).ok_or_else(|| {
            not_found(tr!(
                "Die Datei „{}“ ist in der verknüpften Bibliothek auf diesem Rechner nicht zu finden.",
                relative
            ))
        })
    }

    /// Pfad einer Datei relativ zu einem Ordner der verknüpften Bibliothek, wie er im Log steht.
    pub(crate) fn library_relative(&self, file: &Path) -> Option<String> {
        let link = self.library().ok()??;
        link.bases.iter().find_map(|base| {
            let rest = file.strip_prefix(base).ok()?;
            let text = rest.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            crate::catalog::is_relative_path(&text).then_some(text)
        })
    }

    /// Übernimmt Einträge aus Zotero als Import. `answer` ist die Antwort der lokalen Schnittstelle, die die
    /// App geholt hat; `name` der Name der Bibliothek oder Collection.
    pub fn import_zotero(&self, name: &str, answer: &Value, from: &ImportSource) -> Result<BatchRow> {
        let items = zotero_items(answer);
        let sha256 = sha256_hex(serde_json::to_string(&items)?.as_bytes());
        let import = ImportRead { filename: name, format: "zotero", sha256, items: Ok(items), bases: Vec::new() };
        self.import_items(import, from)
    }

    /// Legt einen Eintrag von Hand an: ein Import mit einem Eintrag.
    pub fn add_record(&self, entry: &ManualRecord, from: &ImportSource) -> Result<BatchRow> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        if entry.title.trim().is_empty() {
            return Err(invalid(tr!("Der Eintrag braucht einen Titel.")));
        }
        let doi = entry.doi.trim();
        let item = Item {
            title: entry.title.trim().to_string(),
            abstract_text: entry.abstract_text.trim().to_string(),
            authors: entry.authors.trim().to_string(),
            year: entry.year,
            journal: entry.journal.trim().to_string(),
            doi: if doi.is_empty() { String::new() } else { import::normalize_doi(doi) },
            pmid: entry.pmid.trim().to_string(),
            url: entry.url.trim().to_string(),
            keywords: String::new(),
            raw: serde_json::json!({}),
            files: Vec::new(),
        };
        let sha256 = sha256_hex(serde_json::to_string(&item)?.as_bytes());
        let import =
            ImportRead { filename: "manuell", format: "manual", sha256, items: Ok(vec![item]), bases: Vec::new() };
        self.import_items(import, from)
    }

    /// Übernimmt die Einträge einer gelesenen Bibliothek als Import, wie eine Datei.
    pub fn import_library(&self, read: LibraryRead, from: &ImportSource) -> Result<BatchRow> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        let format = if read.tool == "export" { "export" } else { read.tool };
        let import =
            ImportRead { filename: &read.name, format, sha256: read.sha256, items: Ok(read.items), bases: read.bases };
        self.import_items(import, from)
    }

    /// Ordnet die Dateien einer gelesenen Bibliothek den vorhandenen Einträgen zu und merkt sie sich. Es
    /// entstehen keine Einträge und kein Ereignis.
    pub fn link_library(&self, read: &LibraryRead) -> Result<LinksRead> {
        require(&self.state()?, &self.me.actor_id, &WRITE_ROLES)?;
        self.link_items(&read.items, &read.bases)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn citavi_addresses_are_files_or_web() {
        let file = r#"{"$id":"1","$type":"SwissAcademic.Citavi.LinkedResource, SwissAcademic.Citavi","LinkedResourceType":1,"UriString":"Meyer 2020.pdf","LinkedResourceStatus":8}"#;
        assert_eq!(citavi_file(file).as_deref(), Some("Meyer 2020.pdf"));
        let web = r#"{"LinkedResourceType":5,"OriginalString":"https://doi.org/10.1/x","UriString":"https://doi.org/10.1/x"}"#;
        assert_eq!(citavi_file(web), None);
        // Citavi 5 schreibt den Pfad ohne Hülle.
        assert_eq!(citavi_file(r"C:\Texte\a.pdf").as_deref(), Some(r"C:\Texte\a.pdf"));
        assert_eq!(citavi_file("  "), None);
        assert_eq!(
            citavi_pages("<sp>\n <n>991</n>\n <os>991</os>\n</sp>\n<ep>\n <os>1008</os>\n</ep>\n<os>991-1008</os>"),
            "991-1008"
        );
        assert_eq!(citavi_pages("12-14"), "12-14");
    }

    #[test]
    fn the_ending_names_the_program() {
        assert_eq!(detect(Path::new("/x/Review.enl")).unwrap(), "endnote");
        assert_eq!(detect(Path::new("/x/Review.enlp")).unwrap(), "endnote");
        assert_eq!(detect(Path::new("/x/Projekt.ctv6")).unwrap(), "citavi");
        assert_eq!(detect(Path::new("/x/Projekt.ctv6archive")).unwrap(), "citavi");
        assert_eq!(detect(Path::new("/x/lit.bib")).unwrap(), "jabref");
        assert_eq!(detect(Path::new("/x/export.ris")).unwrap(), "export");
        assert!(detect(Path::new("/x/Review.enlx")).is_err());
        assert!(detect(Path::new("/x/Projekt.ctv6bak")).is_err());
        assert!(detect(Path::new("/x/bild.png")).is_err());
    }
}
