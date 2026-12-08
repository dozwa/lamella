//! Reproduktionspaket: Was drinsteht, dass die Prüfung es bestätigt und jede Veränderung bemerkt.

mod common;

use common::{person, send_package, wire, Team};
use ort_core::exchange::{merge, Bundle};
use ort_core::publication::{self, Details, BUNDLE_FILE, EVENT, METADATA_FILE, README_FILE};
use ort_core::report::ReportFile;
use ort_core::{demo, Error, Review};
use serde_json::json;
use tempfile::TempDir;

fn finished() -> (TempDir, Review) {
    let dir = TempDir::new().unwrap();
    let me = person("Xaver Quendel");
    let id = demo::create(&dir.path().join("reviews"), &dir.path().join("beispiele"), &me, "finished", "de").unwrap();
    let review = Review::open(&dir.path().join("reviews").join(format!("{id}.ortreview")), me).unwrap();
    (dir, review)
}

fn bundle_of(files: &[ReportFile]) -> Bundle {
    Bundle::from_json(&files.iter().find(|f| f.filename == BUNDLE_FILE).unwrap().content).unwrap()
}

fn failed(bundle: &Bundle) -> Vec<&'static str> {
    publication::verify(bundle, None).checks.iter().filter(|c| !c.ok).map(|c| c.key).collect()
}

#[test]
fn package_holds_the_log_without_names_and_abstracts() {
    let (_dir, review) = finished();
    let preview = review.publication_preview().unwrap();
    assert!(preview.blind_stages.is_empty() && preview.n_records > 0 && preview.n_people > 1);

    let details = Details { license: "CC BY 4.0".into(), description: String::new() };
    let files = review.export_publication(&details).unwrap();
    let names: Vec<&str> = files.iter().map(|f| f.filename.as_str()).collect();
    for name in [BUNDLE_FILE, README_FILE, METADATA_FILE, "flussdiagramm.svg", "methoden-auswahl.md", "glossar.md"] {
        assert!(names.contains(&name), "{name} fehlt: {names:?}");
    }
    let bundle = bundle_of(&files);
    assert!(bundle.people.is_empty());
    assert!(bundle.records.iter().all(|r| r.abstract_text.is_empty() && r.raw == json!({})));
    assert!(review.store().records_where("", &[]).unwrap().iter().any(|r| !r.abstract_text.is_empty()));
    assert_eq!(bundle.records.len() as i64, preview.n_records);
    let ris = files.iter().find(|f| f.filename == "eingeschlossen.ris").unwrap();
    assert!(ris.content.contains("TI  - ") && !ris.content.contains("AB  - "));
    let metadata: serde_json::Value =
        serde_json::from_str(&files.iter().find(|f| f.filename == METADATA_FILE).unwrap().content).unwrap();
    assert_eq!(metadata["license"], "CC BY 4.0");
    assert_eq!(metadata["owner_key_fingerprint"], json!(preview.owner_key));
    // Kein Name eines Mitglieds in irgendeiner Datei.
    for member in review.detail().unwrap().members {
        assert!(files.iter().all(|f| !f.content.contains(&member.name)), "{} steht im Paket", member.name);
    }

    // Die Prüfung bestätigt das Paket, auch nach dem Weg über die Datei.
    let checked = publication::verify(&wire(&bundle), Some(&preview.owner_key));
    assert!(checked.ok, "{:#?}", checked.checks);
    assert_eq!(checked.flow.as_ref().unwrap(), &review.report().unwrap().flow);
    assert_eq!(checked.deviations, review.protocol().unwrap().deviations);
    assert!(publication::verification_text(&checked, true).contains("in Ordnung"));
    assert!(!publication::verify(&bundle, Some("0000 1111")).ok);

    // Ohne Änderung gilt die Bestätigung weiter; nach einer Änderung kommt eine neue.
    let count = |r: &Review| r.events().unwrap().iter().filter(|e| e.event_type == EVENT).count();
    assert_eq!(count(&review), 1);
    review.export_publication(&details).unwrap();
    assert_eq!(count(&review), 1);
    review.rename("Neuer Titel").unwrap();
    let again = bundle_of(&review.export_publication(&details).unwrap());
    assert_eq!(count(&review), 2);
    assert!(publication::verify(&again, None).ok);
}

#[test]
fn verification_notices_every_change() {
    let (_dir, review) = finished();
    let bundle = bundle_of(&review.export_publication(&Details::default()).unwrap());
    assert_eq!(failed(&bundle), Vec::<&str>::new());

    // Angaben eines Eintrags verändert
    let mut changed = bundle.clone();
    changed.records[0].title.push_str(" (geändert)");
    assert_eq!(failed(&changed), ["records"]);

    // Ein Eintrag fehlt: eine Dublette, die in keiner Stufe liegt, und einer aus einer Stufe
    let mut changed = bundle.clone();
    let duplicate = changed.records.iter().position(|r| r.duplicate_of.is_some()).unwrap();
    changed.records.remove(duplicate);
    assert_eq!(failed(&changed), ["records"]);
    let mut changed = bundle.clone();
    let gone = changed.assignments[0].record_id;
    changed.records.retain(|r| r.id != gone && r.duplicate_of != Some(gone));
    changed.assignments.retain(|a| a.record_id != gone);
    assert_eq!(failed(&changed), ["log"]);

    // Abstract wieder drin
    let mut changed = bundle.clone();
    changed.records[0].abstract_text = "Text".into();
    assert_eq!(failed(&changed), ["format"]);

    // Ein Votum verändert: Hash stimmt nicht mehr
    let mut changed = bundle.clone();
    let vote = changed.events.iter().position(|e| e.event_type == "VoteCast").unwrap();
    let flipped = if changed.events[vote].payload["decision"] == "include" { "maybe" } else { "include" };
    changed.events[vote].payload["decision"] = json!(flipped);
    assert_eq!(failed(&changed), ["log"]);

    // Das letzte Ereignis einer Kette weggelassen: Die Kette bleibt gültig, der Stand ist ein anderer.
    let mut changed = bundle.clone();
    let last = changed
        .events
        .iter()
        .filter(|e| e.event_type == "VoteCast")
        .max_by_key(|e| (e.actor_id, e.stream.clone(), e.seq))
        .map(|e| (e.actor_id, e.stream.clone()))
        .unwrap();
    let seq = changed.events.iter().filter(|e| (e.actor_id, e.stream.clone()) == last).map(|e| e.seq).max().unwrap();
    changed.events.retain(|e| !((e.actor_id, e.stream.clone()) == last && e.seq == seq));
    assert!(failed(&changed).contains(&"attestation"), "{:?}", failed(&changed));

    // Eine Zuweisung fehlt, dann alle einer Stufe
    let mut changed = bundle.clone();
    let stage = changed.assignments.pop().unwrap().stage_instance_id;
    assert_eq!(failed(&changed), ["log"]);
    changed.assignments.retain(|a| a.stage_instance_id != stage);
    assert!(failed(&changed).contains(&"assignments"));

    // Ohne Bestätigung der Leitung
    let mut changed = bundle.clone();
    changed.events.retain(|e| e.event_type != EVENT);
    assert!(failed(&changed).contains(&"attestation"));
}

#[test]
fn only_the_lead_exports_and_never_a_blind_stage() {
    let t = Team::new();
    assert!(matches!(t.r1.export_publication(&Details::default()), Err(Error::Forbidden(_))));
    assert!(matches!(t.r1.publication_preview(), Err(Error::Forbidden(_))));

    let stage = t.open_stage(|p| p.blind = true);
    assert_eq!(t.owner.publication_preview().unwrap().blind_stages, ["Titel/Abstract"]);
    assert!(matches!(t.owner.export_publication(&Details::default()), Err(Error::Conflict(_))));
    t.owner.unblind_stage(&stage.id).unwrap();

    let bundle = bundle_of(&t.owner.export_publication(&Details::default()).unwrap());
    assert!(publication::verify(&bundle, None).ok);
    // Ein Reproduktionspaket geht in kein Review ein, das bestätigende Ereignis im Paket fürs Team schon.
    assert!(matches!(merge(&t.r1, &wire(&bundle)), Err(Error::Invalid(_))));
    let report = send_package(&t.owner, &t.r1);
    assert_eq!(report.rejected, Vec::<String>::new());
    assert!(t.r1.events().unwrap().iter().any(|e| e.event_type == EVENT));
}
