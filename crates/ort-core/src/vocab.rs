//! Standard-Thesauri: Katalog, lokaler Suchindex und Leser für MeSH (Deskriptor-XML) und SKOS (RDF/XML,
//! Turtle, N-Triples, N-Quads, TriG), auch gepackt als `.gz` oder `.zip`.
//!
//! Der Index liegt im Datenordner der App (`thesauri/<schlüssel>.sqlite`), nie im Log oder in einem
//! Paket. Ins Log kommen nur Begriffe, die die Leitung übernimmt ([`Review::adopt_concepts`]), mit
//! Thesaurus, Kennung und Fassung als Quelle. Der Kern macht kein HTTP: Herunterladen ist Sache der App,
//! die danach [`load`] mit der Datei aufruft.

use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use flate2::read::MultiGzDecoder;
use oxrdf::{NamedOrBlankNode, Term};
use oxrdfio::{RdfFormat, RdfParser};
use quick_xml::events::Event as Xml;
use rusqlite::functions::FunctionFlags;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::catalog::{MAX_LABEL, MAX_RATIONALE};
use crate::error::{conflict, invalid, not_found, Result};
use crate::service::{require, Review, MANAGE_ROLES};
use crate::thesaurus::{check_index, label_key, Concept, Source, ThesaurusView, MAX_BROADER, MAX_SYNONYMS};
use crate::tr;

/// Höchstens so viele Begriffe übernimmt ein Aufruf, mit allen Unterbegriffen.
pub const MAX_ADOPT: usize = 5_000;
/// Ab so vielen Begriffen warnt die Oberfläche: Sie bleiben dauerhaft im Log und in jedem Paket.
pub const WARN_ADOPT: usize = 500;
/// Höchstens so viele Treffer liefert eine Suche im Index.
pub const MAX_FOUND: usize = 100;

// ---------------------------------------------------------------- Katalog

/// Ein Thesaurus im Katalog der App.
#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub key: &'static str,
    pub name: &'static str,
    pub publisher: &'static str,
    pub description: String,
    pub license: String,
    pub homepage: &'static str,
    /// Ob die App die Datei selbst herunterlädt; sonst wird eine Datei gewählt.
    pub download: bool,
    pub format: &'static str,
    /// Ungefähre Größe des Downloads.
    pub size: &'static str,
    pub languages: &'static str,
    /// Sprachen, die beim Einlesen vorgeschlagen werden.
    pub default_languages: &'static [&'static str],
    /// Hinweis, etwa wie die Datei zu bekommen ist; leer, wenn es nichts zu sagen gibt.
    pub note: String,
}

/// Die Thesauri, die die App kennt. Andere SKOS-Dateien liest [`load`] genauso.
pub fn catalog() -> Vec<Entry> {
    vec![
        Entry {
            key: "mesh",
            name: "MeSH",
            publisher: "U.S. National Library of Medicine (NLM)",
            description: tr!("Medical Subject Headings: Schlagwörter der Medizin und der Gesundheitswissenschaften, nach denen MEDLINE/PubMed indexiert. Englisch, mit Eintrittsbegriffen und Baumstruktur."),
            license: tr!("frei nutzbar nach den Bedingungen der NLM; Quellenangabe mit Fassung erbeten"),
            homepage: "https://www.nlm.nih.gov/mesh/",
            download: true,
            format: "XML (gz)",
            size: "≈ 17 MB",
            languages: "en",
            default_languages: &["en"],
            note: String::new(),
        },
        Entry {
            key: "agrovoc",
            name: "AGROVOC",
            publisher: "Food and Agriculture Organization (FAO)",
            description: tr!("Thesaurus der FAO zu Landwirtschaft, Ernährung, Fischerei, Forstwirtschaft und Umwelt, in über 40 Sprachen."),
            license: "CC BY 4.0".into(),
            homepage: "https://www.fao.org/agrovoc/",
            download: true,
            format: "N-Triples (zip)",
            size: "≈ 75 MB",
            languages: "de, en, es, fr, … (40+)",
            default_languages: &["de", "en"],
            note: tr!("Das Einlesen dauert einige Minuten; nur die gewählten Sprachen kommen in den Index."),
        },
        Entry {
            key: "gemet",
            name: "GEMET",
            publisher: "European Environment Agency (EEA)",
            description: tr!("General Multilingual Environmental Thesaurus: Umweltbegriffe in über 30 Sprachen."),
            license: "CC BY 4.0".into(),
            homepage: "https://www.eionet.europa.eu/gemet/",
            download: false,
            format: "SKOS (RDF/XML)",
            size: "",
            languages: "de, en, fr, … (30+)",
            default_languages: &["de", "en"],
            note: tr!("Die EEA nennt keine feste Download-Adresse. Lade die SKOS-Dateien auf der Seite von GEMET unter „Exports“ herunter und wähle sie hier aus."),
        },
    ]
}

/// Adressen, unter denen die App einen Thesaurus herunterlädt, je mit der Fassung, die die Datei hat.
/// Die erste, die antwortet, gilt. MeSH erscheint jahrgangsweise, die nächste Fassung schon im Herbst.
pub fn downloads(key: &str) -> Vec<(String, String)> {
    let today = crate::event::now_timestamp();
    let year: i32 = today[..4].parse().unwrap_or(2026);
    match key {
        "mesh" => [year + 1, year]
            .iter()
            .map(|y| {
                (format!("https://nlmpubs.nlm.nih.gov/projects/mesh/MESH_FILES/xmlmesh/desc{y}.gz"), y.to_string())
            })
            .collect(),
        "agrovoc" => {
            vec![("https://agrovoc.fao.org/latestAgrovoc/agrovoc_core.nt.zip".into(), today[..10].to_string())]
        }
        _ => Vec::new(),
    }
}

// ---------------------------------------------------------------- Index im Datenordner

/// Stand eines lokalen Index.
#[derive(Clone, Debug, Serialize)]
pub struct IndexInfo {
    pub key: String,
    /// Was als Quelle eines übernommenen Begriffs im Log steht, etwa `mesh`.
    pub vocabulary: String,
    pub name: String,
    pub edition: String,
    /// Adresse oder Dateiname, aus dem der Index stammt.
    pub origin: String,
    pub loaded_at: String,
    pub languages: Vec<String>,
    pub n_concepts: i64,
    pub bytes: u64,
}

/// Wie eine Datei eingelesen wird.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct LoadOptions {
    pub key: String,
    pub vocabulary: String,
    pub name: String,
    /// Leer: aus der Datei, sonst aus einer Jahreszahl im Dateinamen.
    pub edition: String,
    pub origin: String,
    /// Sprachen der Bezeichnungen, die in den Index kommen; leer heißt alle.
    pub languages: Vec<String>,
}

pub fn index_path(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.sqlite"))
}

/// Schlüssel nur aus Kleinbuchstaben, Ziffern und Bindestrich: Er wird Teil eines Dateinamens.
pub fn check_key(key: &str) -> Result<()> {
    let ok = !key.is_empty()
        && key.len() <= 60
        && key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if ok {
        Ok(())
    } else {
        Err(invalid(tr!("Ungültiger Schlüssel für einen Thesaurus.")))
    }
}

/// Schlüssel für eine eingelesene Datei, aus ihrem Namen.
pub fn file_key(name: &str) -> String {
    let mut slug = String::new();
    for c in crate::thesaurus::fold(name).text {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let slug: String = slug.trim_end_matches('-').chars().take(40).collect();
    format!("file-{}", if slug.is_empty() { "skos" } else { &slug })
}

/// Alle lokalen Indizes im Ordner.
pub fn indexes(dir: &Path) -> Result<Vec<IndexInfo>> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return Ok(out) };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(key) = name.strip_suffix(".sqlite") else { continue };
        if check_key(key).is_err() {
            continue;
        }
        if let Ok(index) = Index::open(dir, key) {
            out.push(index.info);
        }
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    Ok(out)
}

/// Löscht einen lokalen Index. Das Log bleibt unberührt; übernommene Begriffe bleiben.
pub fn remove(dir: &Path, key: &str) -> Result<()> {
    check_key(key)?;
    let path = index_path(dir, key);
    if !path.exists() {
        return Err(not_found(tr!("Diesen Thesaurus gibt es hier nicht.")));
    }
    std::fs::remove_file(path)?;
    Ok(())
}

// ---------------------------------------------------------------- Einlesen

#[derive(Clone, Copy, Debug, PartialEq)]
enum Format {
    Mesh,
    Rdf(RdfFormat),
}

/// Liest eine Datei in den Index `opts.key`. `progress` erhält die Zahl der gelesenen Datensätze oder
/// Tripel und bricht mit `false` ab. Bis zum Ende bleibt ein vorhandener Index unverändert.
pub fn load(input: &Path, dir: &Path, opts: &LoadOptions, progress: &mut dyn FnMut(u64) -> bool) -> Result<IndexInfo> {
    check_key(&opts.key)?;
    std::fs::create_dir_all(dir)?;
    let part = dir.join(format!("{}.sqlite.part", opts.key));
    let _ = std::fs::remove_file(&part);
    let result = (|| -> Result<()> {
        let conn = create(&part)?;
        let langs = Langs::new(&opts.languages);
        let edition = with_input(input, |reader, name| {
            let mut reader = BufReader::with_capacity(1 << 20, reader);
            let start = reader.fill_buf()?;
            let head = String::from_utf8_lossy(start).to_string();
            // Die Byte-Order-Marke gehört nicht zum Inhalt: Der RDF-Leser verlöre an ihr das erste Tripel.
            if start.starts_with(&[0xEF, 0xBB, 0xBF]) {
                reader.consume(3);
            }
            match detect(&head, name) {
                Format::Mesh => load_mesh(&conn, reader, progress),
                Format::Rdf(format) => load_skos(&conn, reader, format, &langs, progress),
            }
        })?;
        let edition = match opts.edition.trim() {
            "" if !edition.is_empty() => edition,
            "" => year_in(&input.file_name().unwrap_or_default().to_string_lossy()),
            given => given.to_string(),
        };
        let n: i64 = conn.query_row("SELECT count(*) FROM concept", [], |r| r.get(0))?;
        if n == 0 {
            return Err(invalid(tr!(
                "In der Datei stehen keine Begriffe, die die App lesen kann (MeSH-XML oder SKOS), oder keine in den gewählten Sprachen."
            )));
        }
        let origin = if opts.origin.is_empty() {
            input.file_name().unwrap_or_default().to_string_lossy().to_string()
        } else {
            opts.origin.clone()
        };
        let languages: Vec<String> = langs.0.iter().cloned().collect();
        let meta = [
            ("vocabulary", if opts.vocabulary.is_empty() { opts.name.clone() } else { opts.vocabulary.clone() }),
            ("name", opts.name.clone()),
            ("edition", edition),
            ("origin", origin),
            ("loaded_at", crate::event::now_timestamp()),
            ("languages", languages.join(",")),
        ];
        for (key, value) in meta {
            conn.execute("INSERT OR REPLACE INTO meta(key, value) VALUES (?1, ?2)", params![key, value])?;
        }
        conn.execute_batch(
            "UPDATE label SET folded = fold_label(text);
             CREATE INDEX label_folded ON label(folded);
             CREATE INDEX label_concept ON label(concept);
             CREATE INDEX note_concept ON note(concept);
             CREATE INDEX broader_parent ON broader(parent);
             ANALYZE;",
        )?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            std::fs::rename(&part, index_path(dir, &opts.key))?;
            Ok(Index::open(dir, &opts.key)?.info)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

fn create(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA journal_mode = OFF;
         PRAGMA synchronous = OFF;
         PRAGMA temp_store = FILE;
         CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE concept(id TEXT PRIMARY KEY, uri TEXT NOT NULL);
         CREATE TABLE label(concept TEXT NOT NULL, lang TEXT NOT NULL, pref INTEGER NOT NULL, text TEXT NOT NULL,
                            folded TEXT NOT NULL DEFAULT '', UNIQUE(concept, lang, text));
         CREATE TABLE note(concept TEXT NOT NULL, lang TEXT NOT NULL, kind INTEGER NOT NULL, text TEXT NOT NULL);
         CREATE TABLE broader(concept TEXT NOT NULL, parent TEXT NOT NULL, PRIMARY KEY(concept, parent)) WITHOUT ROWID;",
    )?;
    register(&conn)?;
    Ok(conn)
}

/// Die Faltung der Suche als SQL-Funktion: dieselbe Form wie die Schlagwörter im Verzeichnis.
fn register(conn: &Connection) -> Result<()> {
    conn.create_scalar_function("fold_label", 1, FunctionFlags::SQLITE_DETERMINISTIC, |ctx| {
        let text: String = ctx.get(0)?;
        Ok(folded(&text))
    })?;
    Ok(())
}

fn folded(text: &str) -> String {
    label_key(text).map(|k| k.trim_end_matches('*').to_string()).unwrap_or_default()
}

/// Öffnet die Datei, packt `.gz` und `.zip` aus und übergibt den Inhalt mit dem Namen der eigentlichen
/// Datei, an dem das Format zu erkennen ist.
fn with_input<T>(path: &Path, run: impl FnOnce(&mut dyn Read, &str) -> Result<T>) -> Result<T> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
    let mut magic = [0u8; 4];
    let n = File::open(path)?.read(&mut magic)?;
    let magic = &magic[..n];
    if magic.starts_with(&[0x1f, 0x8b]) {
        let inner = name.strip_suffix(".gz").or_else(|| name.strip_suffix(".GZ")).unwrap_or(&name).to_string();
        let mut reader = MultiGzDecoder::new(File::open(path)?);
        return run(&mut reader, &inner);
    }
    if magic.starts_with(b"PK\x03\x04") {
        let mut archive = zip::ZipArchive::new(File::open(path)?)
            .map_err(|e| invalid(tr!("Das ZIP-Archiv lässt sich nicht lesen: {}", e)))?;
        let mut best: Option<(usize, u64)> = None;
        for i in 0..archive.len() {
            let file = archive.by_index_raw(i).map_err(|e| invalid(e.to_string()))?;
            let known = ["nt", "nq", "ttl", "trig", "n3", "rdf", "owl", "xml"]
                .iter()
                .any(|ext| file.name().to_ascii_lowercase().ends_with(&format!(".{ext}")));
            if file.is_file() && known && best.is_none_or(|(_, size)| file.size() > size) {
                best = Some((i, file.size()));
            }
        }
        let (index, _) =
            best.ok_or_else(|| invalid(tr!("Im ZIP-Archiv steht keine Datei im Format MeSH-XML oder SKOS.")))?;
        let mut file = archive.by_index(index).map_err(|e| invalid(e.to_string()))?;
        let inner = file.name().rsplit('/').next().unwrap_or_default().to_string();
        return run(&mut file, &inner);
    }
    let mut file = File::open(path)?;
    run(&mut file, &name)
}

fn detect(head: &str, name: &str) -> Format {
    let head = head.trim_start_matches('\u{feff}').trim_start();
    // der Anfang, zeichenweise gekürzt: Byte 4096 kann mitten in einem Zeichen liegen
    let start: String = head.chars().take(4096).collect();
    if head.starts_with('<') && start.contains("DescriptorRecordSet") {
        return Format::Mesh;
    }
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "nt" => Format::Rdf(RdfFormat::NTriples),
        "nq" => Format::Rdf(RdfFormat::NQuads),
        "trig" => Format::Rdf(RdfFormat::TriG),
        "ttl" => Format::Rdf(RdfFormat::Turtle),
        "n3" => Format::Rdf(RdfFormat::N3),
        "rdf" | "owl" | "xml" => Format::Rdf(RdfFormat::RdfXml),
        _ if head.starts_with("<?xml") || head.starts_with("<!") || head.starts_with("<rdf:") => {
            Format::Rdf(RdfFormat::RdfXml)
        }
        // Zeilen wie `<http://…> <http://…> …`: N-Quads liest auch N-Triples.
        _ if head.starts_with('<') || head.starts_with("_:") => Format::Rdf(RdfFormat::NQuads),
        _ => Format::Rdf(RdfFormat::Turtle),
    }
}

fn year_in(name: &str) -> String {
    let digits: Vec<char> = name.chars().collect();
    for w in digits.windows(4) {
        let s: String = w.iter().collect();
        if s.chars().all(|c| c.is_ascii_digit()) && (s.starts_with("19") || s.starts_with("20")) {
            return s;
        }
    }
    String::new()
}

/// Sprachen, deren Bezeichnungen in den Index kommen; Bezeichnungen ohne Sprache immer.
struct Langs(BTreeSet<String>);

impl Langs {
    fn new(list: &[String]) -> Langs {
        Langs(list.iter().map(|l| primary(l)).filter(|l| !l.is_empty()).collect())
    }

    fn keep(&self, lang: &str) -> bool {
        self.0.is_empty() || lang.is_empty() || self.0.contains(lang)
    }
}

fn primary(lang: &str) -> String {
    lang.split('-').next().unwrap_or_default().trim().to_ascii_lowercase()
}

fn stopped() -> crate::error::Error {
    conflict(tr!("Das Einlesen wurde abgebrochen."))
}

// ---------------------------------------------------------------- MeSH

/// Liest die Deskriptoren der NLM: Name, alle Begriffe aller Konzepte als Synonyme, Scope Note des
/// bevorzugten Konzepts als Definition, Oberbegriffe aus den Baumnummern.
fn load_mesh(conn: &Connection, reader: impl BufRead, progress: &mut dyn FnMut(u64) -> bool) -> Result<String> {
    conn.execute_batch("CREATE TEMP TABLE s_tree(concept TEXT NOT NULL, number TEXT NOT NULL, parent TEXT NOT NULL);")?;
    let mut xml = quick_xml::Reader::from_reader(reader);
    let mut buf = Vec::new();
    let mut path: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut record = MeshRecord::default();
    let mut preferred = false;
    let mut n: u64 = 0;
    let bad = |e: quick_xml::Error| invalid(tr!("Die MeSH-Datei lässt sich nicht lesen: {}", e));
    loop {
        match xml.read_event_into(&mut buf).map_err(bad)? {
            Xml::Start(e) => {
                let name = e.local_name().as_ref().to_string();
                if name == "Concept" && path.len() == 3 {
                    preferred =
                        e.try_get_attribute("PreferredConceptYN").ok().flatten().is_some_and(|a| &*a.value == "Y");
                }
                path.push(name);
                text.clear();
            }
            Xml::Text(e) => text.push_str(&e.xml10_content()),
            Xml::CData(e) => text.push_str(&e.xml10_content()),
            Xml::GeneralRef(e) => match e.resolve_char_ref() {
                Ok(Some(c)) => text.push(c),
                _ => text.push_str(match &*e {
                    "amp" => "&",
                    "lt" => "<",
                    "gt" => ">",
                    "quot" => "\"",
                    "apos" => "'",
                    _ => "",
                }),
            },
            Xml::End(_) => {
                let p: Vec<&str> = path.iter().map(String::as_str).collect();
                match p.get(1..).unwrap_or_default() {
                    ["DescriptorRecord", "DescriptorUI"] => record.ui = text.trim().to_string(),
                    ["DescriptorRecord", "DescriptorName", "String"] => record.name = text.trim().to_string(),
                    ["DescriptorRecord", "TreeNumberList", "TreeNumber"] => record.trees.push(text.trim().to_string()),
                    ["DescriptorRecord", "ConceptList", "Concept", "ScopeNote"] if preferred => {
                        record.note = text.split_whitespace().collect::<Vec<_>>().join(" ")
                    }
                    ["DescriptorRecord", "ConceptList", "Concept", "TermList", "Term", "String"] => {
                        record.terms.push(text.trim().to_string())
                    }
                    ["DescriptorRecord"] => {
                        record.write(conn)?;
                        record = MeshRecord::default();
                        n += 1;
                        if n % 1000 == 0 && !progress(n) {
                            return Err(stopped());
                        }
                    }
                    _ => {}
                }
                path.pop();
                text.clear();
            }
            Xml::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    if !progress(n) {
        return Err(stopped());
    }
    conn.execute_batch(
        "CREATE INDEX s_tree_number ON s_tree(number);
         INSERT OR IGNORE INTO broader(concept, parent)
           SELECT t.concept, p.concept FROM s_tree t JOIN s_tree p ON p.number = t.parent
           WHERE t.parent <> '' AND t.concept <> p.concept;
         DROP TABLE s_tree;",
    )?;
    Ok(String::new())
}

#[derive(Default)]
struct MeshRecord {
    ui: String,
    name: String,
    trees: Vec<String>,
    note: String,
    terms: Vec<String>,
}

impl MeshRecord {
    fn write(&self, conn: &Connection) -> Result<()> {
        if self.ui.is_empty() || self.name.is_empty() {
            return Ok(());
        }
        let uri = format!("http://id.nlm.nih.gov/mesh/{}", self.ui);
        conn.prepare_cached("INSERT OR IGNORE INTO concept(id, uri) VALUES (?1, ?2)")?
            .execute(params![self.ui, uri])?;
        let mut label =
            conn.prepare_cached("INSERT OR IGNORE INTO label(concept, lang, pref, text) VALUES (?1, 'en', ?2, ?3)")?;
        label.execute(params![self.ui, 1, self.name])?;
        for term in &self.terms {
            label.execute(params![self.ui, 0, term])?;
        }
        if !self.note.is_empty() {
            conn.prepare_cached("INSERT INTO note(concept, lang, kind, text) VALUES (?1, 'en', 2, ?2)")?
                .execute(params![self.ui, self.note])?;
        }
        let mut tree = conn.prepare_cached("INSERT INTO s_tree(concept, number, parent) VALUES (?1, ?2, ?3)")?;
        for number in &self.trees {
            let parent = number.rsplit_once('.').map(|(p, _)| p).unwrap_or_default();
            tree.execute(params![self.ui, number, parent])?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- SKOS

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDF_VALUE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#value";
const SKOS: &str = "http://www.w3.org/2004/02/skos/core#";
const SKOSXL: &str = "http://www.w3.org/2008/05/skos-xl#";
const OWL_VERSION: &str = "http://www.w3.org/2002/07/owl#versionInfo";

/// Liest SKOS: Begriffe (`skos:Concept`), Bezeichnungen (`prefLabel`, `altLabel`, auch als SKOS-XL),
/// Definition und Scope Note (als Text oder als Knoten mit `rdf:value`), `broader` und `narrower`.
/// Tripel landen zuerst in Zwischentabellen und werden am Ende verbunden, weil die Reihenfolge in der
/// Datei beliebig ist.
fn load_skos(
    conn: &Connection,
    reader: impl BufRead,
    format: RdfFormat,
    langs: &Langs,
    progress: &mut dyn FnMut(u64) -> bool,
) -> Result<String> {
    conn.execute_batch(
        "CREATE TEMP TABLE s_concept(uri TEXT PRIMARY KEY) WITHOUT ROWID;
         CREATE TEMP TABLE s_label(uri TEXT, lang TEXT, pref INTEGER, text TEXT);
         CREATE TEMP TABLE s_xl(uri TEXT, node TEXT, pref INTEGER);
         CREATE TEMP TABLE s_lit(node TEXT, lang TEXT, text TEXT);
         CREATE TEMP TABLE s_note(uri TEXT, lang TEXT, kind INTEGER, text TEXT);
         CREATE TEMP TABLE s_notenode(uri TEXT, node TEXT, kind INTEGER);
         CREATE TEMP TABLE s_val(node TEXT, lang TEXT, text TEXT);
         CREATE TEMP TABLE s_broader(uri TEXT, parent TEXT);",
    )?;
    let concept_type = format!("{SKOS}Concept");
    let mut edition = String::new();
    let (mut n, mut errors): (u64, u64) = (0, 0);
    let mut first_error = String::new();
    for quad in RdfParser::from_format(format).lenient().for_reader(reader) {
        n += 1;
        if n % 20_000 == 0 && !progress(n) {
            return Err(stopped());
        }
        let quad = match quad {
            Ok(q) => q,
            Err(e) => {
                errors += 1;
                if first_error.is_empty() {
                    first_error = e.to_string();
                }
                if errors > 1000 || matches!(e, oxrdfio::RdfParseError::Io(_)) {
                    return Err(invalid(tr!("Die Datei lässt sich nicht als SKOS lesen: {}", first_error)));
                }
                continue;
            }
        };
        let subject = node(&quad.subject);
        let predicate = quad.predicate.as_str();
        let literal = |langs: &Langs| match &quad.object {
            Term::Literal(l) => {
                let lang = primary(l.language().unwrap_or_default());
                langs.keep(&lang).then(|| (lang, l.value().trim().to_string()))
            }
            _ => None,
        };
        let object = match &quad.object {
            Term::NamedNode(o) => Some(o.as_str().to_string()),
            Term::BlankNode(o) => Some(format!("_:{}", o.as_str())),
            _ => None,
        };
        let Some(local) = predicate
            .strip_prefix(SKOS)
            .map(|l| ("skos", l))
            .or_else(|| predicate.strip_prefix(SKOSXL).map(|l| ("xl", l)))
        else {
            if predicate == RDF_VALUE {
                if let Some((lang, text)) = literal(langs) {
                    conn.prepare_cached("INSERT INTO s_val VALUES (?1, ?2, ?3)")?
                        .execute(params![subject, lang, text])?;
                }
            } else if predicate == RDF_TYPE && object.as_deref() == Some(concept_type.as_str()) {
                conn.prepare_cached("INSERT OR IGNORE INTO s_concept VALUES (?1)")?.execute(params![subject])?;
            } else if predicate == OWL_VERSION && edition.is_empty() {
                if let Term::Literal(l) = &quad.object {
                    edition = l.value().trim().chars().take(MAX_LABEL).collect();
                }
            }
            continue;
        };
        match local {
            ("skos", "prefLabel" | "altLabel") => {
                if let Some((lang, text)) = literal(langs).filter(|(_, t)| !t.is_empty()) {
                    conn.prepare_cached("INSERT INTO s_label VALUES (?1, ?2, ?3, ?4)")?.execute(params![
                        subject,
                        lang,
                        (local.1 == "prefLabel") as i64,
                        text
                    ])?;
                }
            }
            ("xl", "prefLabel" | "altLabel") => {
                if let Some(o) = &object {
                    conn.prepare_cached("INSERT INTO s_xl VALUES (?1, ?2, ?3)")?.execute(params![
                        subject,
                        o,
                        (local.1 == "prefLabel") as i64
                    ])?;
                }
            }
            ("xl", "literalForm") => {
                if let Some((lang, text)) = literal(langs).filter(|(_, t)| !t.is_empty()) {
                    conn.prepare_cached("INSERT INTO s_lit VALUES (?1, ?2, ?3)")?
                        .execute(params![subject, lang, text])?;
                }
            }
            ("skos", "definition" | "scopeNote") => {
                let kind = if local.1 == "definition" { 1 } else { 2 };
                if let Some((lang, text)) = literal(langs) {
                    conn.prepare_cached("INSERT INTO s_note VALUES (?1, ?2, ?3, ?4)")?
                        .execute(params![subject, lang, kind, text])?;
                } else if let Some(o) = &object {
                    conn.prepare_cached("INSERT INTO s_notenode VALUES (?1, ?2, ?3)")?
                        .execute(params![subject, o, kind])?;
                }
            }
            ("skos", "broader") => {
                if let Some(o) = &object {
                    conn.prepare_cached("INSERT INTO s_broader VALUES (?1, ?2)")?.execute(params![subject, o])?;
                }
            }
            ("skos", "narrower") => {
                if let Some(o) = &object {
                    conn.prepare_cached("INSERT INTO s_broader VALUES (?1, ?2)")?.execute(params![o, subject])?;
                }
            }
            _ => {}
        }
    }
    if !progress(n) {
        return Err(stopped());
    }

    // Ohne ausdrücklichen Typ gilt alles mit einer Bezeichnung als Begriff.
    let typed: i64 = conn.query_row("SELECT count(*) FROM s_concept", [], |r| r.get(0))?;
    if typed == 0 {
        conn.execute_batch(
            "INSERT OR IGNORE INTO s_concept SELECT uri FROM s_label;
             INSERT OR IGNORE INTO s_concept SELECT uri FROM s_xl;",
        )?;
    }
    // Kennung: der letzte Teil der Adresse (`c_12332`, `60`), bei Gleichstand die ganze Adresse.
    let uris: Vec<String> = conn
        .prepare("SELECT uri FROM s_concept")?
        .query_map([], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    let mut taken: HashMap<String, usize> = HashMap::new();
    for uri in &uris {
        *taken.entry(short_id(uri)).or_default() += 1;
    }
    {
        let mut insert = conn.prepare("INSERT INTO concept(id, uri) VALUES (?1, ?2)")?;
        for uri in &uris {
            let short = short_id(uri);
            let id = if taken[&short] == 1 && short.chars().count() <= MAX_LABEL { short } else { uri.clone() };
            insert.execute(params![id, uri])?;
        }
    }
    conn.execute_batch(
        "CREATE INDEX s_concept_uri ON concept(uri);
         CREATE INDEX s_lit_node ON s_lit(node);
         CREATE INDEX s_val_node ON s_val(node);
         INSERT OR IGNORE INTO label(concept, lang, pref, text)
           SELECT id, lang, pref, text FROM (
             SELECT c.id, l.lang, l.pref, l.text FROM s_label l JOIN concept c ON c.uri = l.uri
             UNION ALL
             SELECT c.id, f.lang, x.pref, f.text FROM s_xl x JOIN s_lit f ON f.node = x.node JOIN concept c ON c.uri = x.uri
           ) ORDER BY pref DESC;
         INSERT INTO note(concept, lang, kind, text)
           SELECT c.id, n.lang, n.kind, n.text FROM s_note n JOIN concept c ON c.uri = n.uri;
         INSERT INTO note(concept, lang, kind, text)
           SELECT c.id, v.lang, d.kind, v.text FROM s_notenode d JOIN s_val v ON v.node = d.node
           JOIN concept c ON c.uri = d.uri;
         INSERT OR IGNORE INTO broader(concept, parent)
           SELECT c.id, p.id FROM s_broader b JOIN concept c ON c.uri = b.uri JOIN concept p ON p.uri = b.parent
           WHERE c.id <> p.id;
         DELETE FROM concept WHERE id NOT IN (SELECT concept FROM label);
         DELETE FROM broader WHERE concept NOT IN (SELECT id FROM concept) OR parent NOT IN (SELECT id FROM concept);
         DELETE FROM note WHERE concept NOT IN (SELECT id FROM concept);
         DROP INDEX s_concept_uri;
         DROP TABLE s_concept; DROP TABLE s_label; DROP TABLE s_xl; DROP TABLE s_lit;
         DROP TABLE s_note; DROP TABLE s_notenode; DROP TABLE s_val; DROP TABLE s_broader;",
    )?;
    Ok(edition)
}

fn node(subject: &NamedOrBlankNode) -> String {
    match subject {
        NamedOrBlankNode::NamedNode(n) => n.as_str().to_string(),
        NamedOrBlankNode::BlankNode(b) => format!("_:{}", b.as_str()),
    }
}

fn short_id(uri: &str) -> String {
    let tail = uri.trim_end_matches(['/', '#']).rsplit(['/', '#']).next().unwrap_or(uri);
    if tail.is_empty() {
        uri.to_string()
    } else {
        tail.to_string()
    }
}

// ---------------------------------------------------------------- Suchen und Auswählen

/// Ein geöffneter lokaler Index.
pub struct Index {
    conn: Connection,
    pub info: IndexInfo,
}

/// Verweis auf einen Begriff des Index mit Namen in der gewünschten Sprache.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Ref {
    pub id: String,
    pub name: String,
}

/// Ein Treffer der Suche.
#[derive(Clone, Debug, Serialize)]
pub struct Found {
    pub id: String,
    pub name: String,
    /// Die Bezeichnung, die gefunden wurde, wenn sie nicht der Name ist.
    pub matched: String,
    pub broader: Vec<Ref>,
    pub n_narrower: i64,
}

/// Ein Begriff des Index im Einzelnen.
#[derive(Clone, Debug, Serialize)]
pub struct IndexConcept {
    pub id: String,
    pub uri: String,
    pub name: String,
    /// Weitere Bezeichnungen je Sprache, Sprache leer bei Bezeichnungen ohne Angabe.
    pub labels: Vec<(String, String)>,
    pub definition: String,
    pub broader: Vec<Ref>,
    pub narrower: Vec<Ref>,
    /// Alle Unterbegriffe in jeder Tiefe.
    pub n_descendants: i64,
}

/// Was aus dem Index übernommen wird, bevor es ins Verzeichnis geht.
#[derive(Clone, Debug, Serialize)]
pub struct Picked {
    pub id: String,
    pub uri: String,
    pub name: String,
    pub synonyms: Vec<String>,
    pub definition: String,
    /// Kennungen der Oberbegriffe im Index.
    pub broader: Vec<String>,
}

/// Eine Auswahl: ein Begriff, auf Wunsch mit allen Unterbegriffen.
#[derive(Clone, Debug, Deserialize)]
pub struct Pick {
    pub id: String,
    #[serde(default)]
    pub narrower: bool,
}

impl Index {
    pub fn open(dir: &Path, key: &str) -> Result<Index> {
        check_key(key)?;
        let path = index_path(dir, key);
        if !path.exists() {
            return Err(not_found(tr!(
                "Diesen Thesaurus gibt es hier nicht. Lade ihn zuerst herunter oder lies eine Datei ein."
            )));
        }
        let conn = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        register(&conn)?;
        let meta = |k: &str| -> Result<String> {
            Ok(conn
                .query_row("SELECT value FROM meta WHERE key = ?1", [k], |r| r.get::<_, String>(0))
                .optional()?
                .unwrap_or_default())
        };
        let info = IndexInfo {
            key: key.to_string(),
            vocabulary: meta("vocabulary")?,
            name: meta("name")?,
            edition: meta("edition")?,
            origin: meta("origin")?,
            loaded_at: meta("loaded_at")?,
            languages: meta("languages")?.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect(),
            n_concepts: conn.query_row("SELECT count(*) FROM concept", [], |r| r.get(0))?,
            bytes: std::fs::metadata(&path)?.len(),
        };
        Ok(Index { conn, info })
    }

    /// Name eines Begriffs: bevorzugte Bezeichnung in `lang`, sonst Englisch, sonst irgendeine.
    fn name(&self, id: &str, lang: &str) -> Result<String> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT text FROM label WHERE concept = ?1
                 ORDER BY pref DESC, lang = ?2 DESC, lang = 'en' DESC, lang = '' DESC, text LIMIT 1",
            )?
            .query_row(params![id, lang], |r| r.get(0))
            .optional()?
            .unwrap_or_else(|| id.to_string()))
    }

    fn refs(&self, sql: &str, id: &str, lang: &str) -> Result<Vec<Ref>> {
        let ids: Vec<String> =
            self.conn.prepare_cached(sql)?.query_map([id], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
        let mut out =
            ids.into_iter().map(|id| Ok(Ref { name: self.name(&id, lang)?, id })).collect::<Result<Vec<_>>>()?;
        out.sort_by_key(|a| a.name.to_lowercase());
        Ok(out)
    }

    /// Sucht Bezeichnungen, die mit dem Suchwort beginnen oder ein Wort enthalten, das damit beginnt.
    /// Genaue Treffer und Namen zuerst.
    pub fn search(&self, query: &str, lang: &str, limit: usize) -> Result<Vec<Found>> {
        let q = folded(query);
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let lang = primary(lang);
        let mut rows: Vec<(String, String, i64, String)> = Vec::new();
        let collect = |sql: &str, rows: &mut Vec<(String, String, i64, String)>| -> Result<()> {
            let mut stmt = self.conn.prepare_cached(sql)?;
            let found = stmt.query_map([&q], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
            for row in found {
                rows.push(row?);
            }
            Ok(())
        };
        collect(
            "SELECT concept, text, pref, folded FROM label
             WHERE folded >= ?1 AND folded < ?1 || char(1114111) LIMIT 2000",
            &mut rows,
        )?;
        if rows.len() < limit {
            collect(
                "SELECT concept, text, pref, folded FROM label WHERE folded LIKE '% ' || ?1 || '%' LIMIT 2000",
                &mut rows,
            )?;
        }
        // Je Begriff die beste Bezeichnung: genau, dann Name, dann kürzer.
        let rank = |(_, _, pref, f): &(String, String, i64, String)| (f != &q, *pref == 0, !f.starts_with(&q), f.len());
        rows.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.1.cmp(&b.1)));
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for (id, text, _, _) in rows {
            if out.len() >= limit.min(MAX_FOUND) {
                break;
            }
            if !seen.insert(id.clone()) {
                continue;
            }
            let name = self.name(&id, &lang)?;
            out.push(Found {
                matched: if text == name { String::new() } else { text },
                broader: self.refs("SELECT parent FROM broader WHERE concept = ?1", &id, &lang)?,
                n_narrower: self
                    .conn
                    .query_row("SELECT count(*) FROM broader WHERE parent = ?1", [&id], |r| r.get(0))?,
                name,
                id,
            });
        }
        Ok(out)
    }

    pub fn concept(&self, id: &str, lang: &str) -> Result<IndexConcept> {
        let lang = primary(lang);
        let uri: String = self
            .conn
            .query_row("SELECT uri FROM concept WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| not_found(tr!("Diesen Begriff gibt es im Thesaurus nicht.")))?;
        let name = self.name(id, &lang)?;
        let labels: Vec<(String, String)> = self
            .conn
            .prepare("SELECT lang, text FROM label WHERE concept = ?1 ORDER BY lang <> ?2, lang, pref DESC, text")?
            .query_map(params![id, lang], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|(_, text)| text != &name)
            .collect();
        Ok(IndexConcept {
            id: id.to_string(),
            uri,
            labels,
            definition: self.definition(id, &lang)?,
            broader: self.refs("SELECT parent FROM broader WHERE concept = ?1", id, &lang)?,
            narrower: self.refs("SELECT concept FROM broader WHERE parent = ?1", id, &lang)?,
            n_descendants: self.descendants(&[id.to_string()])?.len() as i64 - 1,
            name,
        })
    }

    /// Definition vor Scope Note, in `lang`, sonst Englisch, sonst irgendeine.
    fn definition(&self, id: &str, lang: &str) -> Result<String> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT text FROM note WHERE concept = ?1
                 ORDER BY lang = ?2 DESC, lang = 'en' DESC, kind, length(text) DESC LIMIT 1",
            )?
            .query_row(params![id, lang], |r| r.get(0))
            .optional()?
            .unwrap_or_default())
    }

    /// Die Begriffe selbst und alle Unterbegriffe in jeder Tiefe, ohne Doppelte.
    fn descendants(&self, ids: &[String]) -> Result<Vec<String>> {
        let seeds = serde_json::to_string(ids)?;
        let list = self
            .conn
            .prepare_cached(
                "WITH RECURSIVE d(id) AS (
                   SELECT value FROM json_each(?1) WHERE value IN (SELECT id FROM concept)
                   UNION SELECT b.concept FROM broader b JOIN d ON b.parent = d.id)
                 SELECT id FROM d",
            )?
            .query_map([seeds], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        Ok(list)
    }

    /// Wie viele Begriffe eine Auswahl umfasst.
    pub fn count(&self, picks: &[Pick]) -> Result<usize> {
        Ok(self.expand(picks)?.len())
    }

    fn expand(&self, picks: &[Pick]) -> Result<Vec<String>> {
        let mut out: Vec<String> = Vec::new();
        let mut seen = BTreeSet::new();
        let (deep, flat): (Vec<&Pick>, Vec<&Pick>) = picks.iter().partition(|p| p.narrower);
        let deep: Vec<String> = deep.iter().map(|p| p.id.clone()).collect();
        for id in flat.iter().map(|p| p.id.clone()).chain(self.descendants(&deep)?) {
            if seen.insert(id.clone()) {
                out.push(id);
            }
        }
        Ok(out)
    }

    /// Die Begriffe einer Auswahl, bereit zur Übernahme: Name in `lang`, alle anderen Bezeichnungen des
    /// Index als Synonyme, Definition, Oberbegriffe.
    pub fn picked(&self, picks: &[Pick], lang: &str) -> Result<Vec<Picked>> {
        let lang = primary(lang);
        let ids = self.expand(picks)?;
        if ids.len() > MAX_ADOPT {
            return Err(invalid(tr!(
                "Die Auswahl umfasst {} Begriffe; übernehmen lassen sich höchstens {} auf einmal.",
                ids.len(),
                MAX_ADOPT
            )));
        }
        let mut out = Vec::new();
        for id in ids {
            let Some(uri) = self
                .conn
                .query_row("SELECT uri FROM concept WHERE id = ?1", [&id], |r| r.get::<_, String>(0))
                .optional()?
            else {
                continue;
            };
            let name: String = self.name(&id, &lang)?.chars().take(MAX_LABEL).collect();
            let mut keys = BTreeSet::from([folded(&name)]);
            let mut synonyms = Vec::new();
            let labels: Vec<String> = self
                .conn
                .prepare_cached(
                    "SELECT text FROM label WHERE concept = ?1 ORDER BY lang <> ?2, pref DESC, length(text), text",
                )?
                .query_map(params![id, lang], |r| r.get(0))?
                .collect::<std::result::Result<_, _>>()?;
            for label in labels {
                let key = folded(&label);
                if synonyms.len() < MAX_SYNONYMS
                    && !key.is_empty()
                    && label.chars().count() <= MAX_LABEL
                    && keys.insert(key)
                {
                    synonyms.push(label);
                }
            }
            let broader = self
                .conn
                .prepare_cached("SELECT parent FROM broader WHERE concept = ?1")?
                .query_map([&id], |r| r.get(0))?
                .collect::<std::result::Result<_, _>>()?;
            let definition: String = self.definition(&id, &lang)?.chars().take(MAX_RATIONALE).collect();
            out.push(Picked { id, uri, name, synonyms, definition, broader });
        }
        Ok(out)
    }
}

// ---------------------------------------------------------------- Übernahme ins Verzeichnis

/// Ergebnis einer Übernahme oder ihrer Vorschau.
#[derive(Clone, Debug, Serialize)]
pub struct Adoption {
    pub n_terms: usize,
    pub n_new: usize,
    pub n_updated: usize,
    pub n_unchanged: usize,
    /// Ab [`WARN_ADOPT`] Begriffen zeigt die Oberfläche eine Warnung.
    pub warn: bool,
    /// Das Verzeichnis nach der Übernahme; fehlt in der Vorschau.
    pub view: Option<ThesaurusView>,
}

impl Review {
    /// Übernimmt Begriffe aus einem Thesaurus ins Verzeichnis. Ein Begriff mit derselben Kennung aus
    /// demselben Thesaurus wird ergänzt, ebenso einer mit gleichem Namen; eigene Namen und Definitionen
    /// bleiben, Synonyme und Oberbegriffe kommen hinzu. Ohne `apply` wird nur gezählt.
    pub fn adopt_concepts(
        &self,
        vocabulary: &str,
        edition: &str,
        picked: &[Picked],
        note: &str,
        apply: bool,
    ) -> Result<Adoption> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        let current = self.thesaurus()?;
        let mut by_source: HashMap<String, Uuid> = HashMap::new();
        let mut by_name: HashMap<String, Uuid> = HashMap::new();
        for c in current.concepts.values() {
            if let Some(s) = c.source.as_ref().filter(|s| s.vocabulary == vocabulary) {
                by_source.insert(s.id.clone(), c.id);
            }
            by_name.insert(folded(&c.name), c.id);
        }
        // Erst die Kennungen, damit Oberbegriffe innerhalb der Auswahl aufgelöst werden.
        let mut ids: HashMap<&str, Uuid> = HashMap::new();
        for p in picked {
            let id =
                by_source.get(&p.id).or_else(|| by_name.get(&folded(&p.name))).copied().unwrap_or_else(Uuid::new_v4);
            by_name.entry(folded(&p.name)).or_insert(id);
            ids.insert(p.id.as_str(), id);
        }
        let mut next = current.concepts.clone();
        let mut touched: Vec<Uuid> = Vec::new();
        for p in picked {
            let id = ids[p.id.as_str()];
            let mut c = next.get(&id).cloned().unwrap_or_else(|| Concept {
                id,
                name: p.name.clone(),
                synonyms: Vec::new(),
                broader: Vec::new(),
                narrower: Vec::new(),
                definition: String::new(),
                source: None,
                changed_at: String::new(),
            });
            let mut keys: BTreeSet<String> = c.labels().map(folded).collect();
            for label in std::iter::once(&p.name).chain(&p.synonyms) {
                if c.synonyms.len() < MAX_SYNONYMS && keys.insert(folded(label)) {
                    c.synonyms.push(label.clone());
                }
            }
            if c.definition.trim().is_empty() {
                c.definition = p.definition.clone();
            }
            for parent in &p.broader {
                let parent = ids.get(parent.as_str()).or_else(|| by_source.get(parent)).copied();
                if let Some(parent) = parent.filter(|x| *x != id && !c.broader.contains(x)) {
                    if c.broader.len() < MAX_BROADER {
                        c.broader.push(parent);
                    }
                }
            }
            if c.source.as_ref().is_none_or(|s| s.vocabulary == vocabulary) {
                c.source = Some(Source {
                    vocabulary: vocabulary.to_string(),
                    id: p.id.clone(),
                    edition: edition.to_string(),
                    uri: p.uri.clone(),
                });
            }
            if !touched.contains(&id) {
                touched.push(id);
            }
            next.insert(id, c);
        }
        let changed: Vec<Uuid> = touched
            .iter()
            .copied()
            .filter(|id| current.concepts.get(id).is_none_or(|old| !old.same(&next[id])))
            .collect();
        let n_new = changed.iter().filter(|id| !current.concepts.contains_key(id)).count();
        let mut adoption = Adoption {
            n_terms: touched.len(),
            n_new,
            n_updated: changed.len() - n_new,
            n_unchanged: touched.len() - changed.len(),
            warn: touched.len() >= WARN_ADOPT,
            view: None,
        };
        if !changed.is_empty() {
            check_index(&next, &changed)?;
        }
        if apply {
            if !changed.is_empty() {
                let terms: Vec<Value> = changed.iter().map(|id| next[id].payload()).collect();
                self.append_thesaurus(current.version, terms, Vec::new(), note.trim())?;
            }
            adoption.view = Some(self.thesaurus_view()?);
        }
        Ok(adoption)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_are_told_apart() {
        assert_eq!(detect("<?xml version=\"1.0\"?>\n<!DOCTYPE DescriptorRecordSet>", "desc2026"), Format::Mesh);
        assert_eq!(detect("<?xml version=\"1.0\"?><rdf:RDF>", "gemet"), Format::Rdf(RdfFormat::RdfXml));
        assert_eq!(detect("<http://a> <http://b> <http://c> .", "agrovoc_core.nt"), Format::Rdf(RdfFormat::NTriples));
        assert_eq!(detect("<http://a> <http://b> <http://c> .", "dump"), Format::Rdf(RdfFormat::NQuads));
        assert_eq!(
            detect("@prefix skos: <http://www.w3.org/2004/02/skos/core#> .", "x"),
            Format::Rdf(RdfFormat::Turtle)
        );
    }

    #[test]
    fn keys_and_ids_are_safe() {
        assert_eq!(file_key("Mein Thesaurus (2025).ttl"), "file-mein-thesaurus-2025-ttl");
        assert_eq!(file_key("…"), "file-skos");
        assert!(check_key("../x").is_err() && check_key("mesh").is_ok());
        assert_eq!(short_id("http://aims.fao.org/aos/agrovoc/c_1234"), "c_1234");
        assert_eq!(short_id("http://www.eionet.europa.eu/gemet/concept/60"), "60");
        assert_eq!(short_id("http://example.org/v#term"), "term");
        assert_eq!(year_in("desc2026.gz"), "2026");
        assert_eq!(folded("Pain, Postoperative"), "pain postoperative");
    }
}
