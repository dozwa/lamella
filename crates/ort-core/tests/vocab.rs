//! Standard-Thesauri: Dateien lesen (MeSH-XML, SKOS als Turtle, RDF/XML, gepackt), im Index suchen und
//! Begriffe ins Verzeichnis übernehmen.

mod common;

use std::io::Write;
use std::path::{Path, PathBuf};

use common::{send_package, Team};
use ort_core::error::Error;
use ort_core::vocab::{self, Index, LoadOptions, Pick};
use tempfile::TempDir;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/thesauri").join(name)
}

fn options(key: &str, languages: &[&str]) -> LoadOptions {
    LoadOptions {
        key: key.into(),
        vocabulary: key.into(),
        name: key.to_uppercase(),
        languages: languages.iter().map(|l| l.to_string()).collect(),
        ..LoadOptions::default()
    }
}

fn load(dir: &Path, file: &Path, key: &str, languages: &[&str]) -> Index {
    vocab::load(file, dir, &options(key, languages), &mut |_| true).unwrap();
    Index::open(dir, key).unwrap()
}

fn pick(id: &str, narrower: bool) -> Pick {
    Pick { id: id.into(), narrower }
}

#[test]
fn mesh_descriptors_become_concepts_with_tree_parents() {
    let dir = TempDir::new().unwrap();
    // Gepackt wie bei der NLM.
    let gz = dir.path().join("desc2026.gz");
    let mut encoder = flate2::write::GzEncoder::new(std::fs::File::create(&gz).unwrap(), flate2::Compression::fast());
    encoder.write_all(&std::fs::read(fixture("desc2026-mini.xml")).unwrap()).unwrap();
    encoder.finish().unwrap();
    let index = load(dir.path(), &gz, "mesh", &[]);
    assert_eq!((index.info.n_concepts, index.info.edition.as_str()), (3, "2026"));

    let headache = index.concept("D006261", "de").unwrap();
    assert_eq!(headache.name, "Headache");
    // Begriffe aller Konzepte sind Synonyme; die Scope Note stammt vom bevorzugten Konzept. Ein
    // verschachtelter Deskriptor (Pharmakologische Wirkung) wird kein Begriff.
    let labels: Vec<&str> = headache.labels.iter().map(|(_, t)| t.as_str()).collect();
    assert_eq!(labels, ["Cephalgia", "Headaches"]);
    assert_eq!(headache.definition, "The symptom of pain in the cranial region.");
    assert_eq!(headache.broader.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["D010146"]);
    assert_eq!((headache.narrower[0].name.as_str(), headache.n_descendants), ("Migraine Disorders", 1));
    assert!(index.concept("D000700", "en").is_err());
    let pain = index.concept("D010146", "en").unwrap();
    assert!(pain.labels.iter().any(|(_, t)| t == "Ache & Pain"));
    assert_eq!(pain.definition, "An unpleasant sensation induced by noxious stimuli.");

    // Suche: Wortanfang irgendwo in der Bezeichnung, ohne Groß/Klein und Satzzeichen.
    let found = index.search("migr", "en", 10).unwrap();
    assert_eq!((found[0].id.as_str(), found[0].broader[0].name.as_str()), ("D008881", "Headache"));
    let found = index.search("PHYSICAL", "en", 10).unwrap();
    assert_eq!((found[0].name.as_str(), found[0].matched.as_str()), ("Pain", "Suffering, Physical"));
    assert!(index.search("", "en", 10).unwrap().is_empty());
}

#[test]
fn skos_reads_xl_labels_definition_nodes_and_language_choice() {
    let dir = TempDir::new().unwrap();
    let index = load(dir.path(), &fixture("agrovoc-mini.ttl"), "agrovoc", &["de", "en"]);
    assert_eq!((index.info.n_concepts, index.info.edition.as_str()), (3, "2026-11"));
    assert_eq!(index.info.languages, ["de", "en"]);
    let farming = index.concept("c_330", "de").unwrap();
    assert_eq!(farming.name, "Landwirtschaft");
    assert_eq!(farming.definition, "Die Bewirtschaftung von Land.");
    // Französisch wurde nicht gewählt.
    assert_eq!(farming.labels, [("en".to_string(), "agriculture".to_string()), ("en".into(), "farming".into())]);
    let organic = index.concept("c_4830", "de").unwrap();
    assert_eq!(
        (organic.name.as_str(), organic.definition.as_str()),
        ("Ökologischer Landbau", "Landbau ohne synthetische Pflanzenschutzmittel.")
    );
    assert_eq!(index.concept("c_330", "en").unwrap().n_descendants, 2);
    assert_eq!(index.search("oko", "de", 10).unwrap()[0].id, "c_4830");
    assert_eq!(index.count(&[pick("c_330", true)]).unwrap(), 3);
    assert_eq!(index.count(&[pick("c_330", false), pick("c_9999", false)]).unwrap(), 2);

    // RDF/XML mit narrower statt broader; dieselben Regeln.
    let gemet = load(dir.path(), &fixture("gemet-mini.rdf"), "gemet", &["de"]);
    let soil = gemet.concept("6400", "de").unwrap();
    assert_eq!((soil.name.as_str(), soil.broader[0].name.as_str()), ("Bodenschutz", "Umweltschutz"));
    // Definition nur auf Englisch: Sie fehlt, weil Englisch nicht gewählt ist.
    assert_eq!(gemet.concept("2768", "de").unwrap().definition, "");

    let all = vocab::indexes(dir.path()).unwrap();
    assert_eq!(all.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(), ["agrovoc", "gemet"]);
    vocab::remove(dir.path(), "gemet").unwrap();
    assert!(Index::open(dir.path(), "gemet").is_err());
}

#[test]
fn zipped_ntriples_and_bad_files() {
    let dir = TempDir::new().unwrap();
    let zip_path = dir.path().join("agrovoc_core.nt.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
    zip.start_file("readme.txt", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(b"nichts").unwrap();
    zip.start_file("agrovoc_core.nt", zip::write::SimpleFileOptions::default()).unwrap();
    let skos = "http://www.w3.org/2004/02/skos/core#";
    for (s, p, o) in [
        ("c_1", "prefLabel", "\"soil\"@en"),
        ("c_1", "prefLabel", "\"Boden\"@de"),
        ("c_2", "prefLabel", "\"soil fertility\"@en"),
        ("c_2", "broader", "<http://aims.fao.org/aos/agrovoc/c_1>"),
    ] {
        writeln!(zip, "<http://aims.fao.org/aos/agrovoc/{s}> <{skos}{p}> {o} .").unwrap();
    }
    zip.finish().unwrap();
    // Ohne `skos:Concept` gilt, was eine Bezeichnung hat.
    let index = load(dir.path(), &zip_path, "agrovoc", &["en"]);
    assert_eq!(index.info.n_concepts, 2);
    assert_eq!(index.concept("c_2", "de").unwrap().broader[0].name, "soil");

    let empty = dir.path().join("leer.ttl");
    std::fs::write(&empty, "@prefix x: <http://x/> . x:a x:b x:c .").unwrap();
    assert!(matches!(vocab::load(&empty, dir.path(), &options("leer", &[]), &mut |_| true), Err(Error::Invalid(_))));
    assert!(Index::open(dir.path(), "leer").is_err(), "nichts bleibt zurück");
    // Abbrechen lässt den vorhandenen Index stehen.
    let stopped = vocab::load(&fixture("desc2026-mini.xml"), dir.path(), &options("agrovoc", &[]), &mut |_| false);
    assert!(matches!(stopped, Err(Error::Conflict(_))), "{stopped:?}");
    assert_eq!(Index::open(dir.path(), "agrovoc").unwrap().info.n_concepts, 2);
    assert!(vocab::load(&empty, dir.path(), &options("../x", &[]), &mut |_| true).is_err());
}

#[test]
fn adopted_concepts_carry_their_source_and_merge_on_repeat() {
    let dir = TempDir::new().unwrap();
    let index = load(dir.path(), &fixture("desc2026-mini.xml"), "mesh", &[]);
    let t = Team::new();
    // Ein eigener Begriff gleichen Namens wird ergänzt, nicht verdoppelt; Name und Definition bleiben.
    t.owner
        .change_thesaurus(&serde_json::json!({"terms": [{"name": "Headache", "definition": "Eigene Definition."}]}))
        .unwrap();

    let picked = index.picked(&[pick("D006261", true)], "en").unwrap();
    assert_eq!(picked.len(), 2);
    let events = t.owner.events().unwrap().len();
    let preview = t.owner.adopt_concepts("mesh", "2026", &picked, "", false).unwrap();
    assert_eq!((preview.n_terms, preview.n_new, preview.n_updated, preview.warn), (2, 1, 1, false));
    assert!(preview.view.is_none());
    assert_eq!(t.owner.events().unwrap().len(), events, "die Vorschau schreibt nichts");

    let view = t.owner.adopt_concepts("mesh", "2026", &picked, "aus MeSH", true).unwrap().view.unwrap();
    assert_eq!(view.concepts.len(), 2);
    let head = view.concepts.iter().find(|c| c.name == "Headache").unwrap();
    let migraine = view.concepts.iter().find(|c| c.name == "Migraine Disorders").unwrap();
    assert_eq!(head.definition, "Eigene Definition.");
    assert_eq!(head.synonyms, ["Cephalgia", "Headaches"]);
    assert_eq!(migraine.broader, [head.id]);
    let source = migraine.source.as_ref().unwrap();
    assert_eq!((source.vocabulary.as_str(), source.id.as_str(), source.edition.as_str()), ("mesh", "D008881", "2026"));
    assert_eq!(source.uri, "http://id.nlm.nih.gov/mesh/D008881");

    // Nochmal: nichts Neues. Der Oberbegriff später nachgeholt hängt sich über die Kennung ein.
    let again = t.owner.adopt_concepts("mesh", "2026", &picked, "", true).unwrap();
    assert_eq!((again.n_new, again.n_updated, again.n_unchanged), (0, 0, 2));
    let pain = index.picked(&[pick("D010146", false)], "en").unwrap();
    let view = t.owner.adopt_concepts("mesh", "2026", &pain, "", true).unwrap().view.unwrap();
    let pain_id = view.concepts.iter().find(|c| c.name == "Pain").unwrap().id;
    // Der eigene „Headache“ hatte keinen Oberbegriff; nur neu übernommene Kanten kommen hinzu.
    let picked = index.picked(&[pick("D006261", false)], "en").unwrap();
    let view = t.owner.adopt_concepts("mesh", "2026", &picked, "", true).unwrap().view.unwrap();
    assert_eq!(view.concepts.iter().find(|c| c.name == "Headache").unwrap().broader, [pain_id]);

    // Nur die Leitung übernimmt; das Ergebnis reist im Paket mit.
    assert!(matches!(t.r1.adopt_concepts("mesh", "2026", &picked, "", false), Err(Error::Forbidden(_))));
    send_package(&t.owner, &t.viewer);
    assert_eq!(t.viewer.thesaurus_view().unwrap().concepts.len(), 3);
    let methods = t.owner.report_file("methods").unwrap().content;
    assert!(methods.contains("Übernommen aus Thesauri: MeSH 2026: 3."), "{methods}");
}

/// Herunterladen geht in der App; hier nur, ob die Adressen des Katalogs antworten. Läuft nicht von selbst.
#[test]
#[ignore]
fn catalog_addresses_answer() {
    for entry in vocab::catalog().iter().filter(|e| e.download) {
        // Eine fehlende Fassung leitet die NLM auf eine HTML-Seite mit 200 um; die zählt nicht.
        let ok = vocab::downloads(entry.key).iter().any(|(url, _)| {
            std::process::Command::new("curl")
                .args(["-sfIL", "-m", "30", "-o", "/dev/null", "-w", "%{content_type}", url])
                .output()
                .is_ok_and(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).starts_with("text/html"))
        });
        assert!(ok, "{}", entry.key);
    }
}

/// Eine Byte-Order-Marke am Anfang und ein Umlaut genau dort, wo der Anfang der Datei geprüft wird, stören nicht.
#[test]
fn a_byte_order_mark_and_letters_beyond_ascii_do_not_break_loading() {
    let dir = TempDir::new().unwrap();
    let plain = load(dir.path(), &fixture("agrovoc-mini.ttl"), "plain", &["en", "de"]).info.n_concepts;
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend(std::fs::read(fixture("agrovoc-mini.ttl")).unwrap());
    let file = dir.path().join("mit-marke.ttl");
    std::fs::write(&file, &bytes).unwrap();
    assert_eq!(load(dir.path(), &file, "marke", &["en", "de"]).info.n_concepts, plain);
    // Zeichen aus zwei Bytes ab Byte 4095: Byte 4096 liegt mitten in einem Zeichen.
    let mut text = format!("#{}", "x".repeat(4094));
    text.push_str(&"é".repeat(8));
    text.push('\n');
    text.push_str(&std::fs::read_to_string(fixture("agrovoc-mini.ttl")).unwrap());
    let file = dir.path().join("mit-umlaut.ttl");
    std::fs::write(&file, text).unwrap();
    assert_eq!(load(dir.path(), &file, "umlaut", &["en", "de"]).info.n_concepts, plain);
}
