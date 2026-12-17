//! Reproduktionspaket: Was drinsteht, dass die Prüfung es bestätigt und jede Veränderung bemerkt.

mod common;

use common::{forged, person, send_package, wire, Team};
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

fn failed_in(v: &publication::Verification) -> Vec<&'static str> {
    v.checks.iter().filter(|c| !c.ok).map(|c| c.key).collect()
}

/// Eine Review-Datei lässt sich ohne Paket prüfen: mit vollen Einträgen, ohne Bestätigung der Leitung,
/// ohne Namen in der Ausgabe und ohne dass sich die Datei ändert.
#[test]
fn review_file_is_verified_as_a_copy_and_any_change_is_noticed() {
    let (dir, review) = finished();
    let path = dir.path().join("reviews").join(format!("{}.ortreview", review.id().unwrap()));
    let members = review.detail().unwrap().members;
    let flow = review.report().unwrap().flow;
    drop(review);
    let before = std::fs::read(&path).unwrap();

    let source = publication::read(&path).unwrap();
    assert!(source.review_file && source.bundle.people.is_empty());
    let checked = publication::verify_source(&source, None, &[]);
    assert!(checked.ok && checked.review_file, "{:#?}", checked.checks);
    let keys: Vec<&str> = checked.checks.iter().map(|c| c.key).collect();
    assert_eq!(keys, ["file", "log", "records", "assignments", "flow"]);
    assert_eq!(checked.flow.as_ref().unwrap(), &flow);
    assert_eq!(std::fs::read(&path).unwrap(), before, "die Datei bleibt unverändert");
    assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "keine Nebendateien");

    // Jedes Mitglied steht mit seinem Schlüssel da, nie mit Namen.
    assert_eq!(checked.members.len(), members.len());
    assert_eq!(checked.members[0].role, "owner");
    let text = publication::verification_text(&checked, false);
    assert!(
        text.starts_with("Review-Datei: ") && text.contains("Ergebnis: Die Review-Datei ist in Ordnung."),
        "{text}"
    );
    for member in &members {
        assert!(text.contains(&member.key) && !text.contains(&member.name), "{text}");
    }

    // Genannte Schlüssel müssen zu Mitgliedern gehören.
    let named = publication::verify_source(&source, Some(&checked.members[0].fingerprint), &[members[1].key.clone()]);
    assert!(named.ok, "{:#?}", named.checks);
    assert_eq!(named.members.iter().filter(|m| m.named).count(), 1);
    let unknown = "0000 1111 2222 3333 4444 5555 6666 7777".to_string();
    let wrong = publication::verify_source(&source, None, &[members[1].key.clone(), unknown]);
    assert_eq!(failed_in(&wrong), ["member_keys"]);
    assert!(wrong.checks.last().unwrap().details[0].contains("0000 1111"));

    // Der Fingerabdruck lässt sich auch aus einer Identitätsdatei lesen.
    let someone = person("Ida Prüfer");
    let file = dir.path().join("ida.ortid");
    std::fs::write(&file, ort_core::exchange::identity_file(&someone.public()).unwrap()).unwrap();
    assert_eq!(
        publication::key_argument(file.to_str().unwrap()).unwrap(),
        publication::fingerprint(&someone.public().public_key)
    );
    assert!(matches!(publication::key_argument("kein Schlüssel"), Err(Error::Invalid(_))));

    // Ein veränderter Eintrag passt nicht mehr zur signierten Prüfsumme seines Imports.
    let changed = dir.path().join("veraendert.ortreview");
    std::fs::copy(&path, &changed).unwrap();
    let conn = rusqlite::Connection::open(&changed).unwrap();
    conn.execute("UPDATE record SET title = title || ' (geändert)' WHERE id = (SELECT min(id) FROM record)", [])
        .unwrap();
    drop(conn);
    let tampered = publication::verify_source(&publication::read(&changed).unwrap(), None, &[]);
    assert_eq!(failed_in(&tampered), ["log"]);
    assert!(publication::verification_text(&tampered, false).contains("besteht die Prüfung nicht"));

    // Eine andere SQLite-Datei ist keine Review-Datei.
    let other = dir.path().join("anderes.sqlite");
    rusqlite::Connection::open(&other).unwrap().execute("CREATE TABLE x (y)", []).unwrap();
    assert!(publication::read(&other).is_err());
}

/// Die Datei eines Mitglieds während einer verblindeten Stufe: Fremde Stimmen fehlen als ganze Ketten,
/// die Prüfung geht trotzdem auf und sagt, was als offen zählt. Die Datei darf dabei geöffnet sein.
#[test]
fn review_file_of_a_member_passes_while_a_stage_is_blind() {
    let t = Team::new();
    let stage = t.open_stage(|p| p.blind = true);
    send_package(&t.owner, &t.r1);
    send_package(&t.owner, &t.r2);
    let records = t.r1.stage_records(&stage.id, &Default::default()).unwrap().items;
    for reviewer in [&t.r1, &t.r2] {
        reviewer.cast_vote(&stage.id, &records[0].id.to_string(), "include", None, &[], "").unwrap();
    }
    let source = publication::read(&t.dir.path().join("r1.sqlite")).unwrap();
    let r2 = t.r2.me().actor_id;
    assert!(source.bundle.events.iter().all(|e| e.actor_id != r2 || e.event_type != "VoteCast"));
    let checked = publication::verify_source(&source, None, &[]);
    assert!(checked.ok, "{:#?}", checked.checks);
    let flow = checked.checks.iter().find(|c| c.key == "flow").unwrap();
    assert!(flow.details[0].contains("Verblindet, ihre Entscheidungen zählen deshalb als offen: Titel/Abstract."));
    assert_eq!(checked.members.len(), 4);
    assert_eq!(checked.exported_at, None);
}

#[test]
fn package_lists_the_keys_of_all_members() {
    let (_dir, review) = finished();
    let members = review.detail().unwrap().members;
    let files = review.export_publication(&Details::default()).unwrap();
    let content = |name: &str| files.iter().find(|f| f.filename == name).unwrap().content.clone();
    let metadata: serde_json::Value = serde_json::from_str(&content(METADATA_FILE)).unwrap();
    assert_eq!(metadata["member_keys"].as_array().unwrap().len(), members.len());
    let readme = content(README_FILE);
    assert!(readme.contains("## Schlüssel der Mitglieder"));
    for member in &members {
        assert!(readme.contains(&member.key), "{readme}");
    }
    let keys: Vec<String> = members.iter().map(|m| m.key.clone()).collect();
    let source = publication::Source { bundle: bundle_of(&files), review_file: false };
    let checked = publication::verify_source(&source, None, &keys);
    assert!(checked.ok && checked.members.iter().all(|m| m.named), "{:#?}", checked.checks);
}

/// Jemand hängt an das echte Paket eine eigene Kette: ein zurückdatiertes „Review angelegt“, die echte Leitung
/// als Mitglied, eine Änderung und eine neue Bestätigung. Das Paket legt genau eine Person an.
#[test]
fn a_package_with_a_second_creation_fails() {
    let (_dir, review) = finished();
    let key = publication::fingerprint(&review.me().public_key());
    let mut bundle = bundle_of(&review.export_publication(&Details::default()).unwrap());
    assert!(publication::verify(&bundle, Some(&key)).ok);
    let attested = bundle.events.iter().find(|e| e.event_type == EVENT).unwrap().payload.clone();
    let (id, owner, x) = (bundle.review_id, review.me(), person("x"));
    let mut chain: Vec<ort_core::Event> = Vec::new();
    let mut add = |bundle: &mut Bundle, event_type: &str, at: &str, payload: serde_json::Value| {
        let next = (chain.len() as i64 + 1, chain.last().map(|e| e.hash.clone()));
        chain.push(forged(&x, x.actor_id, id, None, next, event_type, at, payload));
        bundle.events.push(chain.last().unwrap().clone());
    };
    let created = json!({"title": "x", "owner": x.actor_id.to_string(), "public_key": x.public_key()});
    add(&mut bundle, "ReviewCreated", "0001-01-01T00:00:00.000000Z", created);
    let role = json!({"actor_id": owner.actor_id.to_string(), "role": "owner", "public_key": owner.public_key()});
    add(&mut bundle, "MemberRoleSet", "0001-01-01T00:00:01.000000Z", role);
    add(&mut bundle, "ReviewRenamed", "2026-01-01T00:00:00.000000Z", json!({"title": "Gefälschtes Ergebnis"}));
    let heads = publication::heads_digest(&bundle.events, None).unwrap();
    let again = json!({"records_sha256": attested["records_sha256"], "n_records": attested["n_records"],
        "heads_sha256": heads, "n_events": bundle.events.len() as i64});
    add(&mut bundle, EVENT, "2026-01-02T00:00:00.000000Z", again);
    let checked = publication::verify(&wire(&bundle), Some(&key));
    assert!(!checked.ok, "{:?}", checked.checks);
}
