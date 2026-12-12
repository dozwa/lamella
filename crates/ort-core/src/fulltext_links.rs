//! Volltexte aus dem Export einer Literaturverwaltung zuordnen (#42).
//!
//! RIS und BibTeX nennen oft die Dateien, die in der Literaturverwaltung an einem Eintrag hängen: RIS
//! `L1`/`L4` (EndNote mit `internal-pdf://`, relativ zum Ordner `PDF` in `<Bibliothek>.Data`), BibTeX
//! `file` (JabRef, Zotero, Mendeley) oder `local-url`. Der Import liest sie mit, nimmt sie aus den Daten
//! des Eintrags heraus und merkt sie sich lokal (`meta`): Pfade dieses Rechners gehören weder ins Log noch
//! in ein Paket. Auch nachträglich lässt sich ein Export nur zum Zuordnen einlesen, ohne neue Einträge.
//!
//! Daraus werden Vorschläge wie bei „Im Ordner suchen“: nur für offene Einträge, nur für Dateien, die auf
//! diesem Rechner liegen, und nur innerhalb des verknüpften Ordners, denn im Log steht der Pfad relativ zu
//! ihm. Liegen die Dateien woanders, nennt die Antwort den gemeinsamen Ordner, den man verknüpfen kann.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::Result;
use crate::fulltext::Suggestion;
use crate::import;
use crate::matching::Matcher;
use crate::service::{require, Review, WRITE_ROLES};
use crate::tr;

const LINKS_KEY: &str = "fulltext_links";
/// Mehr Dateiverweise je Eintrag werden nicht gemerkt.
const MAX_FILES_PER_RECORD: usize = 20;
/// Teile eines Dateinamens, die auf Beiwerk statt auf den Artikel deuten.
const EXTRA: [&str; 6] = ["supplement", "suppl", "appendix", "anhang", "zusatz", "erratum"];

/// Gemerkte Verweise eines Eintrags und der Ordner der Datei, aus der sie stammen.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Linked {
    files: Vec<String>,
    /// Ordner der Datei, aus der die Verweise stammen (bis 0.6.0 der einzige).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base: Option<String>,
    /// Ordner, in denen relative Verweise gesucht werden, in dieser Reihenfolge.
    #[serde(default)]
    bases: Vec<String>,
}

impl Linked {
    fn folders(&self) -> Vec<PathBuf> {
        self.bases.iter().chain(self.base.iter()).map(PathBuf::from).collect()
    }
}

type Links = BTreeMap<Uuid, Linked>;

/// Ergebnis, wenn ein Export nur zum Zuordnen eingelesen wird.
#[derive(Clone, Debug, Serialize)]
pub struct LinksRead {
    /// Einträge in der Datei.
    pub n_items: usize,
    /// Davon mit mindestens einer Datei dieses Rechners.
    pub n_with_files: usize,
    /// Davon einem Eintrag des Reviews zugeordnet.
    pub n_matched: usize,
    /// Titel der Einträge mit Datei, die zu keinem Eintrag passten (höchstens 20).
    pub unmatched: Vec<String>,
}

/// Vorschläge aus den gemerkten Verweisen.
#[derive(Clone, Debug, Serialize)]
pub struct LinkSuggestions {
    /// Wie bei „Im Ordner suchen“, Pfad relativ zum verknüpften Ordner, Grundlage `export`.
    pub suggestions: Vec<Suggestion>,
    /// Offene Einträge mit Verweis.
    pub n_linked: usize,
    /// Verweise, deren Datei auf diesem Rechner nicht zu finden war.
    pub missing: usize,
    /// Gefundene Dateien außerhalb des verknüpften Ordners (oder alle, wenn keiner verknüpft ist).
    pub outside: usize,
    /// Ordner, der alle Dateien außerhalb enthält; verknüpft man ihn, passen sie.
    pub folder_hint: Option<String>,
    /// Die Dateien außerhalb, je Eintrag; sie lassen sich in den verknüpften Ordner kopieren.
    pub outside_files: Vec<OutsideFile>,
}

/// Eine gefundene Datei, die nicht im verknüpften Ordner liegt.
#[derive(Clone, Debug, Serialize)]
pub struct OutsideFile {
    pub record_id: Uuid,
    pub title: String,
    pub path: String,
    pub size: i64,
}

/// Was beim Kopieren in den verknüpften Ordner geschah.
#[derive(Clone, Debug, Serialize)]
pub struct LinksCopied {
    pub copied: usize,
    /// Dateien, die schon mit gleichem Inhalt im Ordner lagen.
    pub reused: usize,
    pub assigned: usize,
}

/// Dateiname im verknüpften Ordner: Erstautor, Jahr, Anfang des Titels.
fn file_name(row: &crate::store::RecordRow, source: &Path) -> String {
    let words = |text: &str, n: usize| -> String {
        let clean: String = text.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
        clean.split_whitespace().take(n).collect::<Vec<_>>().join(" ")
    };
    let author = row.authors.split([';', ',']).next().map(|a| words(a, 2)).unwrap_or_default();
    let year = row.year.map(|y| y.to_string()).unwrap_or_default();
    let title: String = words(&row.title, 8).chars().take(60).collect();
    let stem = [author, year, title].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" - ");
    let stem = if stem.is_empty() { row.id.to_string() } else { stem };
    let ending = source.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_else(|| "pdf".into());
    format!("{stem}.{ending}")
}

/// `%20` und Verwandte in einer Datei-Adresse.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((high * 16 + low) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn is_absolute(path: &str) -> bool {
    Path::new(path).is_absolute()
        || path.starts_with('/')
        || path.starts_with("\\\\")
        || path.as_bytes().get(1..3).is_some_and(|b| b[0] == b':' && (b[1] == b'\\' || b[1] == b'/'))
}

/// Mögliche Orte einer Datei auf diesem Rechner, in der Reihenfolge, in der sie geprüft werden.
pub fn candidates(reference: &str, bases: &[PathBuf]) -> Vec<PathBuf> {
    let mut text = reference.trim().to_string();
    let lower = text.to_lowercase();
    if lower.starts_with("file://") {
        text = percent_decode(&text[7..]);
        // file://localhost/… und file:///C:/…
        if let Some(rest) = text.strip_prefix("localhost") {
            text = rest.to_string();
        }
        if text.as_bytes().get(2) == Some(&b':') && text.starts_with('/') {
            text.remove(0);
        }
    } else if lower.starts_with("file:") {
        text = percent_decode(&text[5..]);
    }
    let mut out = Vec::new();
    if let Some(rest) = text.strip_prefix("internal-pdf://") {
        // EndNote: relativ zum Ordner `PDF` in `<Bibliothek>.Data`, neben der Bibliothek.
        let rest = percent_decode(rest);
        for base in bases {
            out.push(base.join("PDF").join(&rest));
            out.push(base.join(&rest));
            for entry in std::fs::read_dir(base).into_iter().flatten().flatten() {
                if entry.file_name().to_string_lossy().ends_with(".Data") {
                    out.push(entry.path().join("PDF").join(&rest));
                }
            }
        }
        return out;
    }
    if is_absolute(&text) {
        out.push(PathBuf::from(&text));
        return out;
    }
    for base in bases {
        out.push(base.join(&text));
    }
    // Mendeley schreibt absolute Pfade ohne den ersten Schrägstrich.
    out.push(PathBuf::from(format!("/{text}")));
    out
}

/// Die Datei, die als Volltext gilt: eine PDF vor anderem, der Artikel vor Beiwerk, sonst die erste.
fn pick(files: &[PathBuf]) -> Option<PathBuf> {
    let rank = |path: &PathBuf| {
        let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        (!name.ends_with(".pdf"), EXTRA.iter().any(|w| name.contains(w)))
    };
    files.iter().min_by_key(|p| rank(p)).cloned()
}

/// Gemeinsamer Ordner aller Pfade; `None`, wenn nur die Wurzel übrig bliebe.
fn common_folder(paths: &[PathBuf]) -> Option<PathBuf> {
    let mut common: Option<PathBuf> = None;
    for path in paths {
        let parent = path.parent()?.to_path_buf();
        common = Some(match common {
            None => parent,
            Some(c) => {
                let shared: PathBuf =
                    c.components().zip(parent.components()).take_while(|(a, b)| a == b).map(|(a, _)| a).collect();
                shared
            }
        });
    }
    common.filter(|c| c.components().count() > 2)
}

impl Review {
    fn links(&self) -> Result<Links> {
        Ok(self.store.meta(LINKS_KEY)?.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default())
    }

    /// Merkt sich Dateiverweise je Eintrag; ein neuer Verweis ersetzt den alten desselben Eintrags.
    pub(crate) fn remember_links(&self, found: Vec<(Uuid, Vec<String>)>, bases: &[PathBuf]) -> Result<usize> {
        if found.is_empty() {
            return Ok(0);
        }
        let mut links = self.links()?;
        let bases: Vec<String> = bases.iter().map(|b| b.to_string_lossy().to_string()).collect();
        let n = found.len();
        for (id, files) in found {
            let files: Vec<String> = files.into_iter().take(MAX_FILES_PER_RECORD).collect();
            links.insert(id, Linked { files, base: None, bases: bases.clone() });
        }
        self.store.set_meta(LINKS_KEY, &serde_json::to_string(&links)?)?;
        Ok(n)
    }

    /// Liest einen Export nur, um seine Dateiverweise den vorhandenen Einträgen zuzuordnen. Es entstehen
    /// keine Einträge und kein Ereignis; `dir` ist der Ordner der Datei.
    pub fn read_fulltext_links(&self, filename: &str, text: &str, dir: Option<&Path>) -> Result<LinksRead> {
        require(&self.state()?, &self.me.actor_id, &WRITE_ROLES)?;
        let format = import::detect_format(filename, text)?;
        let items = import::parse(format, text)?;
        self.link_items(&items, &import::file_bases(format, text, dir))
    }

    /// Ordnet die Dateiverweise schon gelesener Einträge (Export oder Bibliothek) den Einträgen des Reviews zu.
    pub(crate) fn link_items(&self, items: &[import::Item], bases: &[PathBuf]) -> Result<LinksRead> {
        let records = self.store.records_where("WHERE duplicate_of IS NULL", &[])?;
        let matcher = Matcher::new(&records);
        let mut found = Vec::new();
        let mut unmatched = Vec::new();
        let with_files: Vec<&import::Item> = items.iter().filter(|i| !i.files.is_empty()).collect();
        for item in &with_files {
            match matcher.find_item(item) {
                Some(id) => found.push((id, item.files.clone())),
                None if unmatched.len() < 20 => unmatched.push(item.title.clone()),
                None => {}
            }
        }
        let n_matched = found.len();
        self.remember_links(found, bases)?;
        Ok(LinksRead { n_items: items.len(), n_with_files: with_files.len(), n_matched, unmatched })
    }

    /// Vorschläge aus den gemerkten Verweisen für alle offenen Einträge. `base` ist ein Ordner, den die
    /// Person für relative Verweise wählt (bei EndNote der Ordner `<Bibliothek>.Data`); daneben gilt der
    /// Ordner der eingelesenen Datei.
    pub fn fulltext_link_suggestions(&self, base: Option<&Path>) -> Result<LinkSuggestions> {
        require(&self.state()?, &self.me.actor_id, &WRITE_ROLES)?;
        let fulltexts = self.fulltexts()?;
        let open: BTreeMap<Uuid, crate::store::RecordRow> =
            self.open_records(&fulltexts)?.into_iter().map(|r| (r.id, r)).collect();
        let resolutions = self.resolutions()?;
        let kept = |mut id: Uuid| {
            for _ in 0..16 {
                match resolutions.removed.get(&id) {
                    Some(next) => id = *next,
                    None => break,
                }
            }
            id
        };
        // Je offenem Eintrag die Verweise, auch die einer als Dublette entfernten Fassung.
        let mut wanted: BTreeMap<Uuid, Vec<(String, Vec<PathBuf>)>> = BTreeMap::new();
        for (id, linked) in self.links()? {
            let target = kept(id);
            if open.contains_key(&target) {
                let refs = wanted.entry(target).or_default();
                let folders = linked.folders();
                refs.extend(linked.files.into_iter().map(|f| (f, folders.clone())));
            }
        }
        let folder = self.fulltext_folder()?.and_then(|f| f.canonicalize().ok());
        let taken: BTreeSet<String> =
            fulltexts.status.values().filter(|f| f.origin == "folder").map(|f| f.path.clone()).collect();
        let taken_in_library: BTreeSet<String> =
            fulltexts.status.values().filter(|f| f.origin == "library").map(|f| f.path.clone()).collect();
        // Hat die Leitung die Bibliothek für das Team verknüpft, bleibt die Datei dort (wie bei Zotero).
        let team = fulltexts.library.is_some();
        let (mut suggestions, mut missing, mut outside_files, mut outside_paths) =
            (Vec::new(), 0, Vec::new(), Vec::new());
        for (id, refs) in &wanted {
            let mut found = Vec::new();
            for (reference, from) in refs {
                let bases: Vec<PathBuf> = base.map(Path::to_path_buf).into_iter().chain(from.iter().cloned()).collect();
                if let Some(path) = candidates(reference, &bases).into_iter().find(|p| p.is_file()) {
                    found.extend(path.canonicalize().ok());
                }
            }
            let Some(file) = pick(&found) else {
                missing += 1;
                continue;
            };
            let inside = folder.as_ref().and_then(|f| self.inside_folder(f, &file.to_string_lossy()).ok());
            match inside {
                Some((relative, _)) if taken.contains(&relative) => {}
                Some((relative, full)) => {
                    let row = &open[id];
                    suggestions.push(Suggestion {
                        record_id: *id,
                        title: row.title.clone(),
                        authors: row.authors.clone(),
                        year: row.year,
                        path: relative,
                        size: std::fs::metadata(&full).map(|m| m.len() as i64).unwrap_or(0),
                        basis: "export",
                        similarity: 100,
                        origin: "folder",
                    });
                }
                None if team && self.library_relative(&file).is_some() => {
                    let relative = self.library_relative(&file).unwrap_or_default();
                    if !taken_in_library.contains(&relative) {
                        let row = &open[id];
                        suggestions.push(Suggestion {
                            record_id: *id,
                            title: row.title.clone(),
                            authors: row.authors.clone(),
                            year: row.year,
                            path: relative,
                            size: std::fs::metadata(&file).map(|m| m.len() as i64).unwrap_or(0),
                            basis: "library",
                            similarity: 100,
                            origin: "library",
                        });
                    }
                }
                None => {
                    outside_files.push(OutsideFile {
                        record_id: *id,
                        title: open[id].title.clone(),
                        path: file.to_string_lossy().to_string(),
                        size: std::fs::metadata(&file).map(|m| m.len() as i64).unwrap_or(0),
                    });
                    outside_paths.push(file);
                }
            }
        }
        suggestions.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(LinkSuggestions {
            suggestions,
            n_linked: wanted.len(),
            missing,
            outside: outside_files.len(),
            folder_hint: common_folder(&outside_paths).map(|p| p.to_string_lossy().to_string()),
            outside_files,
        })
    }

    /// Kopiert Dateien, die außerhalb des verknüpften Ordners gefunden wurden, dort hinein und ordnet sie zu.
    /// Kopiert wird nur, was die gemerkten Verweise für genau diesen Eintrag nennen; nichts wird überschrieben.
    pub fn copy_linked_fulltexts(&self, record_ids: &[Uuid], base: Option<&Path>) -> Result<LinksCopied> {
        require(&self.state()?, &self.me.actor_id, &WRITE_ROLES)?;
        let folder = self.linked_folder()?;
        let found = self.fulltext_link_suggestions(base)?;
        let wanted: Vec<&OutsideFile> =
            found.outside_files.iter().filter(|f| record_ids.is_empty() || record_ids.contains(&f.record_id)).collect();
        if wanted.is_empty() {
            return Err(crate::error::invalid(tr!("Für diese Einträge liegt keine Datei außerhalb des Ordners vor.")));
        }
        let (mut list, mut copied, mut reused) = (Vec::new(), 0, 0);
        for file in wanted {
            let source = PathBuf::from(&file.path);
            let row = self.require_record(&file.record_id)?;
            let name = file_name(&row, &source);
            let (stem, ending) = name.rsplit_once('.').unwrap_or((&name, "pdf"));
            let (digest, _) = crate::fulltext::hash_file(&source)?;
            let mut target = folder.join(&name);
            let mut n = 1;
            // Liegt dort schon dieselbe Datei, bleibt sie; ein anderer Inhalt bekommt einen eigenen Namen.
            let same = loop {
                if !target.exists() {
                    break false;
                }
                if crate::fulltext::hash_file(&target).is_ok_and(|(other, _)| other == digest) {
                    break true;
                }
                n += 1;
                target = folder.join(format!("{stem} ({n}).{ending}"));
            };
            if same {
                reused += 1;
            } else {
                std::fs::copy(&source, &target)?;
                copied += 1;
            }
            list.push(crate::fulltext::Assign {
                record_id: file.record_id,
                path: target.to_string_lossy().to_string(),
            });
        }
        let assigned = self.assign_fulltexts(&list)?;
        Ok(LinksCopied { copied, reused, assigned })
    }

    /// Vergisst alle gemerkten Dateiverweise dieses Reviews.
    pub fn forget_fulltext_links(&self) -> Result<()> {
        self.store.set_meta(LINKS_KEY, "")
    }

    /// Zahl der Einträge mit gemerktem Dateiverweis.
    pub fn fulltext_link_count(&self) -> Result<usize> {
        Ok(self.links()?.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_become_places_on_this_computer() {
        let base = PathBuf::from("/tmp/basis");
        assert_eq!(candidates("/Users/a/x.pdf", std::slice::from_ref(&base)), vec![PathBuf::from("/Users/a/x.pdf")]);
        assert_eq!(
            candidates("file:///Users/a/mein%20Artikel.pdf", &[]),
            vec![PathBuf::from("/Users/a/mein Artikel.pdf")]
        );
        let rel = candidates("pdfs/x.pdf", std::slice::from_ref(&base));
        assert_eq!(rel[0], base.join("pdfs/x.pdf"));
        assert_eq!(rel.last().unwrap(), &PathBuf::from("/pdfs/x.pdf"));
        let endnote = candidates("internal-pdf://1234567890/Meyer 2020.pdf", std::slice::from_ref(&base));
        assert_eq!(endnote[0], base.join("PDF/1234567890/Meyer 2020.pdf"));
        assert_eq!(endnote[1], base.join("1234567890/Meyer 2020.pdf"));
    }

    #[test]
    fn the_article_wins_over_supplements() {
        let files =
            vec![PathBuf::from("/a/Supplement S1.pdf"), PathBuf::from("/a/notes.txt"), PathBuf::from("/a/Meyer.pdf")];
        assert_eq!(pick(&files), Some(PathBuf::from("/a/Meyer.pdf")));
        assert_eq!(pick(&[]), None);
        let common = common_folder(&[
            PathBuf::from("/Users/a/Zotero/storage/K1/x.pdf"),
            PathBuf::from("/Users/a/Zotero/storage/K2/y.pdf"),
        ]);
        assert_eq!(common, Some(PathBuf::from("/Users/a/Zotero/storage")));
        assert_eq!(common_folder(&[PathBuf::from("/a/x.pdf"), PathBuf::from("/b/y.pdf")]), None);
    }
}
