//! Austauschdateien: was beim Einlesen abgewiesen werden muss.

mod common;

use common::{forged, person, search, send_package, send_return, wire, Team, SECOND_SOURCE};
use ort_core::error::Error;
use ort_core::exchange::{
    create_from_package, export_package, export_return, identity_file, merge, read_identity_file, Bundle,
};
use ort_core::fulltext::{ZoteroConfirm, ZoteroLink};
use ort_core::Review;
use serde_json::json;
use uuid::Uuid;

/// Team mit offener, verblindeter Stufe; r1 hat zwei Records bewertet.
fn screened() -> (Team, uuid::Uuid) {
    let t = Team::new();
    let stage = t.open_stage(|_| {});
    send_package(&t.owner, &t.r1);
    for decision in ["include", "exclude"] {
        let record = t.r1.next_record(&stage.id).unwrap().record.unwrap();
        t.r1.cast_vote(&stage.id, &record.id.to_string(), decision, None, &[], "").unwrap();
    }
    (t, stage.id)
}

fn votes_of(bundle: &Bundle) -> Vec<usize> {
    (0..bundle.events.len()).filter(|&i| bundle.events[i].event_type == "VoteCast").collect()
}

#[test]
fn identity_file_roundtrip_and_rejects_other_files() {
    let me = person("Anna Berger");
    let text = identity_file(&me.public()).unwrap();
    assert_eq!(read_identity_file(&text).unwrap(), me.public());
    assert!(read_identity_file("{\"format\": \"etwas\"}").is_err());
    assert!(Bundle::from_json(&text).is_err(), "Identität ist kein Paket");
}

/// Einstellungen eines Reviews gehören der Person auf ihrem Rechner: kein Ereignis, nichts im Paket.
#[test]
fn project_settings_stay_on_this_computer() {
    use ort_core::settings::{ProjectSettings, Screening};
    let t = Team::new();
    send_package(&t.owner, &t.r1);
    let events = t.owner.events().unwrap().len();

    let own = ProjectSettings {
        color: "green".into(),
        export_dir: Some("/tmp/berichte".into()),
        shared_dir: "/tmp/gemeinsam".into(),
        screening: Some(Screening { show_list: false, ..Screening::default() }),
        archived: true,
        ..ProjectSettings::default()
    };
    t.owner.set_project_settings(&own).unwrap();
    assert_eq!(t.owner.project_settings().unwrap(), own);
    assert_eq!(t.owner.list_item().unwrap().color, "green");
    assert!(t.owner.list_item().unwrap().archived, "im Archiv nur auf diesem Rechner");
    assert_eq!(t.owner.events().unwrap().len(), events, "kein Ereignis im Log");
    assert!(t.owner.set_project_settings(&ProjectSettings { color: "neon".into(), ..own.clone() }).is_err());

    // Auch wer nur liest, hat eigene Einstellungen; beim Team kommt von denen der Leitung nichts an.
    t.viewer.set_project_settings(&ProjectSettings { color: "red".into(), ..ProjectSettings::default() }).unwrap();
    let package = wire(&export_package(&t.owner, &t.r1.me().actor_id).unwrap());
    assert!(!package.to_json().unwrap().contains("/tmp/berichte"));
    assert!(!package.to_json().unwrap().contains("/tmp/gemeinsam"));
    send_package(&t.owner, &t.r1);
    assert_eq!(t.r1.project_settings().unwrap(), ProjectSettings::default());
    assert_eq!(t.r1.list_item().unwrap().color, "");
    assert!(!t.r1.list_item().unwrap().archived);

    // Dauern der KI-Anfragen: je Art und Modell, der Median der letzten, ebenfalls nur auf diesem Rechner.
    assert_eq!(t.owner.ai_expected("extraction", "llama3").unwrap(), None);
    for seconds in [40, 75, 50] {
        t.owner.record_ai_duration("extraction", " llama3 ", seconds).unwrap();
    }
    t.owner.record_ai_duration("screening", "llama3", 3).unwrap();
    let expected = t.owner.ai_expected("extraction", "llama3").unwrap().unwrap();
    assert_eq!((expected.seconds, expected.requests), (50, 3));
    assert_eq!(t.owner.ai_expected("screening", "llama3").unwrap().unwrap().seconds, 3);
    assert_eq!(t.owner.ai_expected("extraction", "qwen").unwrap(), None);
    for _ in 0..ort_core::settings::AI_DURATIONS_KEPT {
        t.owner.record_ai_duration("extraction", "llama3", 10).unwrap();
    }
    let later = t.owner.ai_expected("extraction", "llama3").unwrap().unwrap();
    assert_eq!((later.seconds, later.requests), (10, ort_core::settings::AI_DURATIONS_KEPT));
    assert_eq!(t.owner.events().unwrap().len(), events, "kein Ereignis im Log");
    send_package(&t.owner, &t.r1);
    assert_eq!(t.r1.ai_expected("extraction", "llama3").unwrap(), None);
}

#[test]
fn return_twice_changes_nothing() {
    let (t, _) = screened();
    let ret = wire(&export_return(&t.r1).unwrap());
    let first = merge(&t.owner, &ret).unwrap();
    assert_eq!(first.accepted, 2);
    let second = merge(&t.owner, &ret).unwrap();
    assert_eq!((second.accepted, second.rejected.len()), (0, 0));
    assert_eq!(second.already_known, ret.events.len());
}

/// Auch ein Paket ändert beim zweiten Einlesen nichts: Der Abgleich über einen Ordner verlässt sich darauf.
#[test]
fn package_twice_changes_nothing() {
    let (t, _) = screened();
    send_return(&t.r1, &t.owner);
    let package = wire(&export_package(&t.owner, &t.r2.me().actor_id).unwrap());
    merge(&t.r2, &package).unwrap();
    let (events, records) = (t.r2.events().unwrap().len(), t.r2.records(None, true).unwrap().len());
    let second = merge(&t.r2, &package).unwrap();
    assert_eq!((second.accepted, second.records_added, second.rejected.len()), (0, 0, 0));
    assert_eq!(second.already_known, package.events.len());
    assert_eq!((t.r2.events().unwrap().len(), t.r2.records(None, true).unwrap().len()), (events, records));
}

#[test]
fn changed_payload_is_rejected() {
    let (t, _) = screened();
    let mut ret = wire(&export_return(&t.r1).unwrap());
    let i = votes_of(&ret)[0];
    ret.events[i].payload["decision"] = json!("include-geändert");
    let err = merge(&t.owner, &ret).unwrap_err();
    assert!(matches!(err, Error::Integrity(_)), "{err}");
    assert!(err.to_string().contains("Prüfsumme"));
}

#[test]
fn rehashed_but_unsigned_change_is_rejected() {
    let (t, _) = screened();
    let mut ret = wire(&export_return(&t.r1).unwrap());
    let i = votes_of(&ret)[0];
    ret.events[i].payload["decision"] = json!("exclude");
    ret.events[i].hash = ret.events[i].compute_hash().unwrap();
    let err = merge(&t.owner, &ret).unwrap_err();
    assert!(err.to_string().contains("Signatur"), "{err}");
    assert_eq!(t.owner.events().unwrap().iter().filter(|e| e.event_type == "VoteCast").count(), 0);
}

#[test]
fn outsider_is_rejected() {
    let (t, stage) = screened();
    // Ein Außenstehender bekommt eine Kopie des Pakets von r1 und stimmt mit eigenem Schlüssel ab.
    let dir = tempfile::TempDir::new().unwrap();
    let outsider_review = {
        let pkg = wire(&export_package(&t.owner, &t.r1.me().actor_id).unwrap());
        let mut pkg = pkg;
        pkg.recipient = None;
        let path = dir.path().join("outsider.sqlite");
        let err = create_from_package(&path, person("outsider"), &pkg).err().unwrap();
        assert!(err.to_string().contains("nicht als Mitglied"), "{err}");
        assert!(!path.exists(), "abgewiesene Datei wird wieder entfernt");
        // Direkt ins Log schreiben, als hätte jemand die App umgangen:
        let store = ort_core::store::Store::in_memory().unwrap();
        store.set_meta("review_id", &t.owner.id().unwrap().to_string()).unwrap();
        let fake = person("outsider");
        let e = store.append(&fake, "VoteCast", Some(stage), json!({"record_id": "x", "decision": "include"})).unwrap();
        let mut ret = wire(&export_return(&t.r1).unwrap());
        ret.events = vec![e];
        ret
    };
    let err = merge(&t.owner, &outsider_review).unwrap_err();
    assert!(matches!(err, Error::Forbidden(_)), "{err}");
}

#[test]
fn gap_in_chain_is_rejected() {
    let (t, stage) = screened();
    let record = t.r1.next_record(&stage).unwrap().record.unwrap();
    t.r1.cast_vote(&stage, &record.id.to_string(), "maybe", None, &[], "").unwrap();
    let mut ret = wire(&export_return(&t.r1).unwrap());
    let second_vote = votes_of(&ret)[1];
    ret.events.remove(second_vote);
    let report = merge(&t.owner, &ret).unwrap();
    assert_eq!(report.accepted, 1, "nur das Votum vor der Lücke");
    assert_eq!(report.rejected.len(), 1);
    assert!(report.rejected[0].contains("Lücke"), "{:?}", report.rejected);
    // Mit der vollständigen Rückmeldung kommt der Rest nach.
    let full = merge(&t.owner, &wire(&export_return(&t.r1).unwrap())).unwrap();
    assert_eq!(full.accepted, 2);
}

#[test]
fn package_for_someone_else_is_rejected() {
    let t = Team::new();
    let pkg = wire(&export_package(&t.owner, &t.r2.me().actor_id).unwrap());
    assert!(matches!(merge(&t.r1, &pkg), Err(Error::Forbidden(_))));
}

#[test]
fn changed_record_in_package_is_rejected() {
    let t = Team::new();
    let newcomer = person("neu");
    t.owner.set_member(&newcomer.public(), "reviewer").unwrap();
    let mut pkg = wire(&export_package(&t.owner, &newcomer.actor_id).unwrap());
    pkg.records[0].title = "Untergeschobener Titel".into();
    let dir = tempfile::TempDir::new().unwrap();
    let err = create_from_package(&dir.path().join("neu.sqlite"), newcomer, &pkg).err().unwrap();
    assert!(matches!(err, Error::Integrity(_)), "{err}");
}

#[test]
fn reviewer_cannot_grant_roles_by_editing_the_log() {
    let t = Team::new();
    let friend = person("Freund");
    // r1 umgeht die Rechteprüfung der App und schreibt selbst ein MemberRoleSet.
    t.r1.store()
        .append(
            t.r1.me(),
            "MemberRoleSet",
            None,
            json!({"actor_id": friend.actor_id.to_string(), "role": "admin", "public_key": friend.public_key()}),
        )
        .unwrap();
    let report = merge(&t.owner, &wire(&export_return(&t.r1).unwrap())).unwrap();
    assert_eq!(report.accepted, 0);
    assert!(report.rejected[0].contains("Leitung und Admins"), "{:?}", report.rejected);
    assert!(t.owner.state().unwrap().role_of(&friend.actor_id).is_none());
}

/// Eine Datei bringt ihr eigenes, zurückdatiertes „Review angelegt“ mit und will darüber zwei Fremde zur
/// Leitung machen. Angelegt hat das Review, wer es hier angelegt hat; die Datei wird ganz abgewiesen.
#[test]
fn a_file_with_its_own_creation_makes_nobody_a_member() {
    let t = Team::new();
    let review = t.owner.id().unwrap();
    let (x, a) = (person("x"), person("mallory"));
    let owner_role = |who: &ort_core::Identity| json!({"actor_id": who.actor_id.to_string(), "role": "owner", "public_key": who.public_key()});
    let created = json!({"title": "x", "owner": x.actor_id.to_string(), "public_key": x.public_key()});
    let e1 = forged(&x, x.actor_id, review, None, (1, None), "ReviewCreated", "0001-01-01T00:00:00.000000Z", created);
    let e2 = forged(
        &x,
        x.actor_id,
        review,
        None,
        (2, Some(e1.hash.clone())),
        "MemberRoleSet",
        "0001-01-01T00:00:01.000000Z",
        owner_role(&a),
    );
    let a1 =
        forged(&a, a.actor_id, review, None, (1, None), "MemberRoleSet", "2026-12-16T00:00:00.000000Z", owner_role(&a));
    let a2 = forged(
        &a,
        a.actor_id,
        review,
        None,
        (2, Some(a1.hash.clone())),
        "ReviewRenamed",
        "2026-12-16T00:00:01.000000Z",
        json!({"title": "Übernommen"}),
    );
    let mut file = wire(&export_return(&t.r1).unwrap());
    file.created_by = a.actor_id;
    file.events = vec![e1, e2, a1, a2];
    let err = merge(&t.owner, &wire(&file)).unwrap_err();
    assert!(matches!(err, Error::Forbidden(_)), "{err}");
    let state = t.owner.state().unwrap();
    assert_eq!(state.role_of(&a.actor_id), None);
    assert_eq!(state.title, "Testreview");
    assert!(export_package(&t.owner, &a.actor_id).is_err());
    // Die echten Mitglieder lesen die Pakete der Leitung weiter.
    assert!(send_package(&t.owner, &t.r1).rejected.is_empty());
}

/// Ein Admin vergibt einem Mitglied einen anderen Schlüssel und unterschreibt damit in dessen Namen.
#[test]
fn an_admin_cannot_replace_a_members_key() {
    let t = Team::new();
    let review = t.owner.id().unwrap();
    let admin = person("admin");
    t.owner.set_member(&admin.public(), "admin").unwrap();
    let (r1, other) = (t.r1.me().actor_id, person("anderer Schlüssel"));
    let now = ort_core::event::now_timestamp();
    let swap = json!({"actor_id": r1.to_string(), "role": "reviewer", "public_key": other.public_key()});
    let swap = forged(&admin, admin.actor_id, review, None, (1, None), "MemberRoleSet", &now, swap);
    let before = t.owner.store().n_events_of(&r1).unwrap();
    let mut file = wire(&export_return(&t.r1).unwrap());
    file.events = vec![swap.clone()];
    let report = merge(&t.owner, &wire(&file)).unwrap();
    assert_eq!(report.accepted, 0);
    assert!(report.rejected[0].contains("Rollenvergabe gilt nicht"), "{:?}", report.rejected);
    // Mit einem Ereignis unter dem neuen Schlüssel fällt die ganze Datei durch: Die Signatur passt nicht zu r1.
    let status = json!({"record_id": Uuid::new_v4().to_string(), "status": "unavailable", "reason": "gefälscht"});
    let fake = forged(&other, r1, review, None, (1, None), "FullTextStatusSet", &now, status);
    file.events = vec![swap, fake];
    assert!(merge(&t.owner, &wire(&file)).is_err());
    assert_eq!(t.owner.store().n_events_of(&r1).unwrap(), before);
    let key = t.owner.state().unwrap().members[&r1].public_key.clone();
    assert_eq!(key, t.r1.me().public_key());
}

/// Rechte gelten an der Stelle des Ereignisses: Was ein Admin tat, bevor er herabgestuft wurde, bleibt gültig,
/// auch für jemanden, der das Log erst danach bekommt. Was er danach tut, nicht.
#[test]
fn what_an_admin_did_before_being_demoted_still_counts() {
    let t = Team::new();
    let admin = person("admin");
    t.owner.set_member(&admin.public(), "admin").unwrap();
    let dir = tempfile::TempDir::new().unwrap();
    let pkg = wire(&export_package(&t.owner, &admin.actor_id).unwrap());
    let admin = create_from_package(&dir.path().join("admin.sqlite"), admin, &pkg).unwrap().0;
    admin.rename("Titel vom Admin").unwrap();
    assert!(send_return(&admin, &t.owner).rejected.is_empty());
    t.owner.set_member(&admin.me().public(), "reviewer").unwrap();
    // neu dabei: bekommt das ganze Log auf einmal
    let newcomer = person("neu");
    t.owner.set_member(&newcomer.public(), "reviewer").unwrap();
    let pkg = wire(&export_package(&t.owner, &newcomer.actor_id).unwrap());
    let (joined, report) = create_from_package(&dir.path().join("neu.sqlite"), newcomer, &pkg).unwrap();
    assert!(report.rejected.is_empty(), "{:?}", report.rejected);
    assert_eq!(joined.state().unwrap().title, "Titel vom Admin");
    // Der frühere Admin weiß noch nichts davon und verwaltet weiter.
    admin.rename("Titel nach der Herabstufung").unwrap();
    let report = merge(&t.owner, &wire(&export_return(&admin).unwrap())).unwrap();
    assert!(report.rejected[0].contains("Leitung und Admins"), "{:?}", report.rejected);
    assert_eq!(t.owner.state().unwrap().title, "Titel vom Admin");
}

/// Die Zeit eines Ereignisses nennt der Rechner, der es schrieb. Sie darf nicht weit voraus sein (ein Ereignis
/// aus der Zukunft gewänne jedes „das letzte gilt“) und nicht hinter die eigene Kette zurück.
#[test]
fn an_event_from_the_future_or_dated_back_is_rejected() {
    let (t, stage) = screened();
    let review = t.owner.id().unwrap();
    let ret = wire(&export_return(&t.r1).unwrap());
    let last = ret.events[*votes_of(&ret).last().unwrap()].clone();
    let me = t.r1.me();
    let vote = |at: &str| {
        let payload = json!({"record_id": last.payload["record_id"], "decision": "exclude"});
        let next = (last.seq + 1, Some(last.hash.clone()));
        let mut file = ret.clone();
        file.events.push(forged(me, me.actor_id, review, Some(stage), next, "VoteRevised", at, payload));
        wire(&file)
    };
    let report = merge(&t.owner, &vote("2999-01-01T00:00:00.000000Z")).unwrap();
    assert_eq!(report.accepted, 2, "die echten Stimmen");
    assert!(report.rejected[0].contains("Zukunft"), "{:?}", report.rejected);
    let report = merge(&t.owner, &vote("2001-01-01T00:00:00.000000Z")).unwrap();
    assert!(report.rejected[0].contains("vor dem vorigen"), "{:?}", report.rejected);
    let report = merge(&t.owner, &vote("gestern")).unwrap();
    assert!(report.rejected[0].contains("Schreibweise"), "{:?}", report.rejected);
    let report = merge(&t.owner, &vote(&ort_core::event::now_timestamp())).unwrap();
    assert_eq!((report.accepted, report.rejected.len()), (1, 0), "{:?}", report.rejected);
}

/// Namen und Importe sind nicht signiert: Eine Rückmeldung benennt nur die Person, die sie schickt, und bringt
/// keinen Import mit.
#[test]
fn a_return_renames_nobody_else_and_brings_no_import() {
    let (t, _) = screened();
    let owner = t.owner.me().actor_id;
    let name = t.owner.store().person_name(&owner).unwrap();
    let n_batches = t.owner.store().batches().unwrap().len();
    let mut ret = wire(&export_return(&t.r1).unwrap());
    ret.people.push(ort_core::exchange::PersonRow { actor_id: owner, name: "Jemand anderes".into() });
    ret.people.iter_mut().find(|p| p.actor_id == t.r1.me().actor_id).unwrap().name = "Rita Eins".into();
    let mut batch = t.owner.store().batches().unwrap()[0].clone();
    batch.id = Uuid::new_v4();
    ret.batches.push(batch);
    assert!(merge(&t.owner, &wire(&ret)).unwrap().rejected.is_empty());
    assert_eq!(t.owner.store().person_name(&owner).unwrap(), name);
    assert_eq!(t.owner.store().person_name(&t.r1.me().actor_id).unwrap().as_deref(), Some("Rita Eins"));
    assert_eq!(t.owner.store().batches().unwrap().len(), n_batches);
}

#[test]
fn package_into_wrong_review_is_rejected() {
    let t = Team::new();
    let other = Review::create_in_memory(person("x"), "Anderes Review").unwrap();
    let pkg = wire(&export_package(&t.owner, &t.r1.me().actor_id).unwrap());
    assert!(matches!(merge(&other, &pkg), Err(Error::Invalid(_))));
}

#[test]
fn unblinded_package_contains_all_votes() {
    let (t, stage) = screened();
    common::send_return(&t.r1, &t.owner);
    let before = export_package(&t.owner, &t.r2.me().actor_id).unwrap();
    assert_eq!(before.events.iter().filter(|e| e.event_type == "VoteCast").count(), 0);
    t.owner.unblind_stage(&stage).unwrap();
    let after = export_package(&t.owner, &t.r2.me().actor_id).unwrap();
    assert_eq!(after.events.iter().filter(|e| e.event_type == "VoteCast").count(), 2);
}

#[test]
fn invalid_payload_is_rejected_one_by_one() {
    let (t, stage) = screened();
    // r1 umgeht die App und schreibt ein Votum mit unzulässiger Entscheidung und danach ein gültiges.
    let record = t.r1.next_record(&stage).unwrap().record.unwrap().id.to_string();
    t.r1.store().append(t.r1.me(), "VoteCast", Some(stage), json!({"record_id": record, "decision": "ja"})).unwrap();
    t.r1.cast_vote(&stage, &record, "include", None, &[], "").unwrap();
    let report = merge(&t.owner, &wire(&export_return(&t.r1).unwrap())).unwrap();
    assert_eq!(report.accepted, 2, "die beiden gültigen Voten davor");
    assert_eq!(report.rejected.len(), 1, "{:?}", report.rejected);
    assert!(report.rejected[0].contains("unzulässigen Wert"), "{:?}", report.rejected);
    // Die Kette endet am abgewiesenen Ereignis; das Votum danach kommt nicht an.
    assert_eq!(t.owner.events().unwrap().iter().filter(|e| e.event_type.starts_with("Vote")).count(), 2);
    // Der Bericht zählt es mit und nennt den Ereignistyp lesbar.
    assert_eq!(report.skipped, 1);
    assert!(report.rejected[0].contains("Stimme Nr. 3"), "{:?}", report.rejected);
    assert!(report.rejected[0].contains("1 weiteres Ereignis dieser Kette"), "{:?}", report.rejected);
}

#[test]
fn file_from_newer_app_is_rejected_with_a_clear_message() {
    let (t, _) = screened();
    let mut value: serde_json::Value = serde_json::from_str(&export_return(&t.r1).unwrap().to_json().unwrap()).unwrap();
    value["version"] = json!(999);
    let err = Bundle::from_json(&value.to_string()).unwrap_err();
    assert!(err.to_string().contains("neueren Version"), "{err}");
}

/// Kopie der Datei einer Person, in der sie an der App vorbei Ereignisse anhängt.
fn copy_of(t: &Team, member: &Review) -> (tempfile::TempDir, Review) {
    let dir = tempfile::TempDir::new().unwrap();
    let pkg = wire(&export_package(&t.owner, &member.me().actor_id).unwrap());
    let copy = create_from_package(&dir.path().join("kopie.sqlite"), member.me().clone(), &pkg).unwrap().0;
    (dir, copy)
}

#[test]
fn searches_and_duplicate_decisions_need_the_lead() {
    let t = Team::new();
    let made = t.owner.publish_search(&search("MEDLINE", json!({}))).unwrap();
    let records = t.owner.records(None, false).unwrap();
    let (a, b) = (records[0].id.to_string(), records[1].id.to_string());
    assert!(matches!(t.r1.publish_search(&search("Embase", json!({}))), Err(Error::Forbidden(_))));
    assert!(matches!(t.r1.review_search(&made.id, 1, "2026-11-20", "geprüft", None), Err(Error::Forbidden(_))));

    // r1 umgeht die App: eigene Suche, eigener Prüfvermerk, eigene Dublettenentscheidung.
    let forged = [
        (
            "SearchVersionPublished",
            search("Embase", json!({"search_id": uuid::Uuid::new_v4().to_string(), "version": 1})),
        ),
        (
            "SearchPeerReviewed",
            json!({"search_id": made.id.to_string(), "version": 1, "reviewed_on": "2026-11-20", "note": "passt"}),
        ),
        ("DuplicatesResolved", json!({"pairs": [{"a": a, "b": b, "decision": "duplicate", "keep": a}]})),
    ];
    for (event_type, payload) in forged {
        let (_dir, copy) = copy_of(&t, &t.r1);
        copy.store().append(copy.me(), event_type, None, payload).unwrap();
        let report = merge(&t.owner, &wire(&export_return(&copy).unwrap())).unwrap();
        assert_eq!(report.accepted, 0, "{event_type}");
        assert!(report.rejected[0].contains("Leitung und Admins"), "{event_type}: {:?}", report.rejected);
    }
    assert_eq!(t.owner.searches().unwrap().len(), 1);
    assert_eq!(t.owner.records(None, false).unwrap().len(), 4);
}

#[test]
fn bundles_and_source_types_need_the_lead() {
    let t = Team::new();
    let records = t.owner.records(None, false).unwrap();
    let (a, b) = (records[0].id, records[1].id);

    // Richtige Rolle: Die Leitung bündelt und setzt die Quellenart; mit dem Paket kommt beides an.
    let stage = t.open_stage(|p| (p.blind, p.min_reviewers) = (false, 1));
    for record in &records {
        t.owner.cast_vote(&stage.id, &record.id.to_string(), "include", None, &[], "").unwrap();
    }
    let study = t.owner.link_study(None, "Kohorte", &[a, b], &a).unwrap();
    t.owner.set_source_type(&[a], "Primärstudie").unwrap();
    send_package(&t.owner, &t.r1);
    let seen = t.r1.sources().unwrap();
    assert_eq!((seen.n_records, seen.n_sources), (4, 3));
    let bundle = seen.sources.iter().find(|s| s.study_id == Some(study)).unwrap();
    assert_eq!((bundle.id, bundle.source_type.as_str()), (a, "Primärstudie"), "ohne Liste ist die Art freier Text");

    // Falsche Rolle an der App vorbei.
    let forged = [
        ("RecordsLinkedToStudy", json!({"study_id": study.to_string(), "label": "", "records": [], "primary": null})),
        ("SourceTypeSet", json!({"records": [b.to_string()], "source_type": "Review"})),
    ];
    for (event_type, payload) in forged {
        let (_dir, copy) = copy_of(&t, &t.r1);
        copy.store().append(copy.me(), event_type, None, payload).unwrap();
        let report = merge(&t.owner, &wire(&export_return(&copy).unwrap())).unwrap();
        assert_eq!(report.accepted, 0, "{event_type}");
        assert!(report.rejected[0].contains("Leitung und Admins"), "{event_type}: {:?}", report.rejected);
    }
    assert_eq!(t.owner.sources().unwrap().n_sources, 3, "das Bündel steht noch");
}

#[test]
fn fulltext_status_needs_write_rights_and_zotero_links_need_the_lead() {
    let t = Team::new();
    let record = t.owner.records(None, false).unwrap()[0].id;
    let sum = "0".repeat(64);
    let status = json!({"record_id": record.to_string(), "status": "unavailable", "reason": "nicht lieferbar"});
    let link = json!({"library_type": "group", "library_id": 7, "name": "Team"});
    let mapped = json!({"items": [{"record_id": record.to_string(), "item_key": "ABCD2345"}]});

    // Richtige Rolle: r1 vermerkt den Status, die Leitung verknüpft Zotero; alle erfahren es mit dem Paket.
    t.r1.set_fulltext_unavailable(&record, "nicht lieferbar").unwrap();
    assert_eq!(send_return(&t.r1, &t.owner).accepted, 1);
    let zotero = ZoteroLink { library_type: "group".into(), library_id: 7, collection_key: None, name: "Team".into() };
    t.owner.link_zotero(&zotero).unwrap();
    send_package(&t.owner, &t.r2);
    let seen = t.r2.fulltext_overview().unwrap();
    assert_eq!(seen.zotero, Some(zotero.clone()));
    assert_eq!(seen.rows[0].fulltext.as_ref().map(|f| f.reason.as_str()), Some("nicht lieferbar"));

    // Falsche Rolle über die App.
    assert!(matches!(t.viewer.set_fulltext_unavailable(&record, "x"), Err(Error::Forbidden(_))));
    assert!(matches!(t.r1.link_zotero(&zotero), Err(Error::Forbidden(_))));
    assert!(matches!(t.r1.confirm_zotero(&[]), Err(Error::Forbidden(_))));

    // Eine PDF, die auf diesem Rechner fehlt, hält die übrigen Zuordnungen nicht auf.
    let others: Vec<Uuid> = t.owner.records(None, false).unwrap()[1..3].iter().map(|r| r.id).collect();
    let pdf = t.dir.path().join("da.pdf");
    std::fs::write(&pdf, b"%PDF-1.4 Test").unwrap();
    let confirm = |record: Uuid, item: &str, key: &str, file: std::path::PathBuf| ZoteroConfirm {
        record_id: record,
        item_key: item.into(),
        attachment_key: Some(key.into()),
        file: Some(file),
    };
    let list = [
        confirm(others[0], "ITEM2345", "PDFA2345", pdf),
        confirm(others[1], "ITEM2346", "PDFA2346", t.dir.path().join("nicht-geladen.pdf")),
    ];
    let done = t.owner.confirm_zotero(&list).unwrap();
    assert_eq!((done.assigned, done.missing.as_slice()), (1, &others[1..]));
    let state_of = |id: &Uuid| t.owner.fulltext_of(id).unwrap().map(|f| f.status);
    assert_eq!(state_of(&others[0]).as_deref(), Some("retrieved"));
    assert_eq!(state_of(&others[1]), None, "bleibt offen");
    let events = t.owner.events().unwrap();
    let mapped_now = events.iter().rfind(|e| e.event_type == "ZoteroItemMapped").unwrap();
    assert_eq!(mapped_now.payload["items"].as_array().unwrap().len(), 2, "dem Zotero-Eintrag sind beide zugeordnet");

    // Falsche Rolle an der App vorbei, und ein Pfad, der aus dem Ordner herausführt.
    let forged = [
        (&t.viewer, "FullTextStatusSet", status, "nicht abstimmen"),
        (&t.r1, "ZoteroLibraryLinked", link, "Leitung und Admins"),
        (&t.r1, "ZoteroItemMapped", mapped, "Leitung und Admins"),
        (
            &t.r1,
            "FullTextStatusSet",
            json!({"record_id": record.to_string(), "status": "retrieved", "origin": "folder",
                "path": "../../geheim.pdf", "sha256": sum, "size": 1}),
            "innerhalb des Ordners",
        ),
    ];
    for (member, event_type, payload, reason) in forged {
        let (_dir, copy) = copy_of(&t, member);
        copy.store().append(copy.me(), event_type, None, payload).unwrap();
        let report = merge(&t.owner, &wire(&export_return(&copy).unwrap())).unwrap();
        assert_eq!(report.accepted, 0, "{event_type}");
        assert!(report.rejected[0].contains(reason), "{event_type}: {:?}", report.rejected);
    }
}

#[test]
fn a_second_lead_may_document_searches_but_only_for_known_versions() {
    let t = Team::new();
    let made = t.owner.publish_search(&search("MEDLINE", json!({}))).unwrap();
    t.owner.set_member_role(&t.r1.me().actor_id, "admin").unwrap();
    send_package(&t.owner, &t.r1);

    // Richtige Rolle, über die App: neue Version, Prüfvermerk und eine Dublettenentscheidung.
    let next = search("MEDLINE", json!({"search_id": made.id.to_string(), "change_note": "Begriff ergänzt"}));
    assert_eq!(t.r1.publish_search(&next).unwrap().versions.len(), 2);
    t.r1.review_search(&made.id, 2, "2026-11-21", "Bibliothekarin, PRESS: ohne Befund", None).unwrap();
    let report = send_return(&t.r1, &t.owner);
    assert_eq!((report.accepted, report.rejected.len()), (2, 0), "{:?}", report.rejected);
    let view = &t.owner.searches().unwrap()[0];
    assert_eq!(view.versions.len(), 2);
    assert_eq!(view.versions[1].version.peer_reviews[0].recorded_by, t.r1.me().actor_id);

    // Richtige Rolle, aber an der App vorbei auf eine Suchversion verwiesen, die es nicht gibt.
    let unknown = uuid::Uuid::new_v4().to_string();
    let forged = [
        (
            "RecordsImported",
            json!({
                "batch_id": uuid::Uuid::new_v4().to_string(), "records_sha256": "x", "n_records": 0,
                "origin": "database", "search_id": unknown, "search_version": 1,
            }),
        ),
        (
            "RecordsImported",
            json!({
                "batch_id": uuid::Uuid::new_v4().to_string(), "records_sha256": "x", "n_records": 0,
                "origin": "database", "search_id": made.id.to_string(), "search_version": 7,
            }),
        ),
        (
            "SearchPeerReviewed",
            json!({"search_id": unknown, "version": 1, "reviewed_on": "2026-11-20", "note": "passt"}),
        ),
    ];
    for (event_type, payload) in forged {
        let (_dir, copy) = copy_of(&t, &t.r1);
        copy.store().append(copy.me(), event_type, None, payload).unwrap();
        let report = merge(&t.owner, &wire(&export_return(&copy).unwrap())).unwrap();
        assert_eq!(report.accepted, 0, "{event_type}");
        assert!(report.rejected[0].contains("Suchversion ist hier nicht bekannt"), "{:?}", report.rejected);
    }
}

#[test]
fn duplicate_decisions_reach_everyone_with_the_package() {
    let t = Team::new();
    t.owner.import_file("embase.ris", SECOND_SOURCE, "Embase").unwrap();
    let list = t.owner.duplicate_candidates().unwrap();
    let decisions: Vec<ort_core::service::PairDecision> = list
        .pairs
        .iter()
        .map(|p| ort_core::service::PairDecision {
            a: p.a.id,
            b: p.b.id,
            decision: "duplicate".into(),
            keep: Some(p.keep),
        })
        .collect();
    t.owner.resolve_duplicates(&decisions).unwrap();
    for member in [&t.r1, &t.viewer] {
        let report = send_package(&t.owner, member);
        assert_eq!((report.records_added, report.rejected.len()), (3, 0), "{:?}", report.rejected);
        let detail = member.detail().unwrap();
        assert_eq!((detail.n_records, detail.n_duplicates), (9, 5));
        assert_eq!(member.duplicate_candidates().unwrap().total, 0);
        assert!(matches!(member.resolve_duplicates(&decisions), Err(Error::Forbidden(_))));
    }
}

#[test]
fn duplicate_rules_are_set_by_the_lead_and_travel_with_the_package() {
    let t = Team::new();
    let (rules, set) = t.owner.duplicate_rules().unwrap();
    assert_eq!((rules.preset.as_str(), set), ("standard", false));
    let careful = ort_core::duplicates::Rules::preset("careful").unwrap();
    assert!(t.owner.set_duplicate_rules(&careful).unwrap());
    assert!(!t.owner.set_duplicate_rules(&careful).unwrap(), "gleiche Regeln schreiben nichts");
    let wrong = ort_core::duplicates::Rules { title_safe: 60, ..careful.clone() };
    assert!(matches!(t.owner.set_duplicate_rules(&wrong), Err(Error::Invalid(_))));
    let report = send_package(&t.owner, &t.r1);
    assert!(report.rejected.is_empty(), "{:?}", report.rejected);
    assert_eq!(t.r1.duplicate_rules().unwrap(), (careful.clone(), true));
    assert!(matches!(t.r1.set_duplicate_rules(&careful), Err(Error::Forbidden(_))));
    // Eine Fälschung an der App vorbei wird beim Zusammenführen abgewiesen.
    let forged = json!({"preset": "standard", "version": 1, "title_suggest": 95, "title_safe": 85, "author_min": 75,
        "year_tolerance": 1, "fields": []});
    assert!(ort_core::catalog::validate("DuplicateRulesSet", 1, None, &forged).is_err());
    let pair =
        json!({"a": Uuid::from_u128(1).to_string(), "b": Uuid::from_u128(2).to_string(), "decision": "distinct"});
    assert!(
        ort_core::catalog::validate("DuplicatesResolved", 1, None, &json!({"pairs": [pair], "bulk": "ja"})).is_err()
    );
    assert!(ort_core::catalog::validate("DuplicatesResolved", 1, None, &json!({"pairs": [pair], "bulk": true})).is_ok());
}

#[test]
fn ai_suggestions_need_write_rights_and_an_open_screening_stage() {
    let (t, stage) = screened();
    let record = t.r1.next_record(&stage).unwrap().record.unwrap().id.to_string();
    let received = json!({"record_id": record, "model": "llama3", "prompt_sha256": "ab", "suggested": "exclude",
        "rationale": "Passt nicht."});

    // Richtige Rolle: Der Vorschlag kommt an, auch ohne Grund in einer Stufe ohne Pflichtgrund.
    let suggestion = t.r1.record_ai_suggestion(&stage, &record, "llama3", "ab", r#"{"decision": "maybe"}"#).unwrap();
    t.r1.resolve_ai_suggestion(&stage, &record, &suggestion.id, "declined").unwrap();
    let report = send_return(&t.r1, &t.owner);
    assert!(report.rejected.is_empty(), "{:?}", report.rejected);
    assert_eq!(report.accepted, 4, "zwei Stimmen, Vorschlag und Vermerk");

    // Falsche Rolle und unzulässiger Wert, an der App vorbei geschrieben.
    let forged = [
        (&t.viewer, received.clone(), "nicht abstimmen"),
        (
            &t.r2,
            json!({"record_id": record, "model": "x", "prompt_sha256": "ab", "suggested": "ja", "rationale": ""}),
            "unzulässigen Wert",
        ),
    ];
    for (member, payload, reason) in forged {
        let (_dir, copy) = copy_of(&t, member);
        copy.store().append(copy.me(), "AiSuggestionReceived", Some(stage), payload).unwrap();
        let report = merge(&t.owner, &wire(&export_return(&copy).unwrap())).unwrap();
        assert_eq!(report.accepted, 0);
        assert!(report.rejected[0].contains(reason), "{:?}", report.rejected);
    }

    // KI-Vorschläge abschalten: Von der Leitung kommt es an, von anderen nicht.
    t.owner.set_ai_policy(false).unwrap();
    let report = send_package(&t.owner, &t.r1);
    assert!(report.rejected.is_empty(), "{:?}", report.rejected);
    assert!(!t.r1.detail().unwrap().ai_allowed);
    let (_dir, copy) = copy_of(&t, &t.r2);
    copy.store().append(copy.me(), "AiPolicySet", None, json!({"allowed": true})).unwrap();
    let report = merge(&t.owner, &wire(&export_return(&copy).unwrap())).unwrap();
    assert!(report.rejected[0].contains("Leitung und Admins"), "{:?}", report.rejected);
    assert!(!t.owner.detail().unwrap().ai_allowed);
    t.owner.set_ai_policy(true).unwrap();

    // Nach dem Schließen der Stufe kommt kein Vorschlag mehr an.
    let (_dir, late) = copy_of(&t, &t.r2);
    late.store().append(late.me(), "AiSuggestionReceived", Some(stage), received).unwrap();
    t.owner.unblind_stage(&stage).unwrap();
    t.owner.close_stage(&stage).unwrap();
    let report = merge(&t.owner, &wire(&export_return(&late).unwrap())).unwrap();
    assert!(report.rejected[0].contains("geschlossen"), "{:?}", report.rejected);
}

#[test]
fn only_the_lead_changes_the_thesaurus() {
    let t = Team::new();
    send_package(&t.owner, &t.r1);
    // r1 umgeht die App und schreibt selbst einen Begriff.
    let term = json!({"id": Uuid::new_v4().to_string(), "name": "Schmerz", "synonyms": [], "broader": []});
    t.r1.store().append(t.r1.me(), "ThesaurusChanged", None, json!({"version": 1, "terms": [term]})).unwrap();
    let report = merge(&t.owner, &wire(&export_return(&t.r1).unwrap())).unwrap();
    assert!(report.rejected[0].contains("Leitung und Admins"), "{:?}", report.rejected);
    assert!(t.owner.thesaurus_view().unwrap().concepts.is_empty());
    // Von der Leitung kommt er an.
    t.owner.change_thesaurus(&json!({"terms": [{"name": "Schmerz", "synonyms": ["pain"]}]})).unwrap();
    let report = send_package(&t.owner, &t.r2);
    assert!(report.rejected.is_empty(), "{:?}", report.rejected);
    assert_eq!(t.r2.thesaurus_view().unwrap().concepts[0].synonyms, ["pain"]);
}
