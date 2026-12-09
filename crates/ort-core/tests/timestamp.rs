//! Zeitstempel (#9): Der Stand des Logs wird bei einem Dienst nach RFC 3161 gestempelt, das Log hält den
//! Zeitstempel fest, und Projektion und Prüfwerkzeug rechnen ihn nach.

mod common;

use common::{person, send_package, send_return, stamp, tsa, Team};
use ort_core::exchange::Bundle;
use ort_core::publication::{self, Details, BUNDLE_FILE};
use ort_core::timestamp::{examine, EVENT};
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

fn count(review: &Review, kind: &str) -> usize {
    review.events().unwrap().iter().filter(|e| e.event_type == kind).count()
}

#[test]
fn milestones_are_covered_by_a_stamp_of_the_log_state() {
    let (_dir, review) = finished();
    let before = review.timestamps().unwrap();
    assert!(before.can_stamp && before.stamps.is_empty());
    assert!(before.milestones.len() >= 3, "Registrierung und Gates: {:?}", before.milestones);
    assert_eq!(before.milestones[0].kind, "registration");
    assert_eq!(before.pending as usize, before.milestones.len());
    assert!(before.milestones.iter().any(|m| m.kind == "gate" && m.label.starts_with("Abschluss: ")));
    assert!(review.timestamp_due(false).unwrap());
    assert!(!review.report().unwrap().methods.contains("## Zeitstempel"));

    let events = review.events().unwrap().len();
    let first = stamp(&review, "2026-12-01T10:00:00Z");
    assert_eq!(review.events().unwrap().len(), events + 1);
    assert!(first.valid && first.problem.is_empty());
    assert_eq!((first.stamp.time.as_str(), first.stamp.tsa.as_str()), ("2026-12-01T10:00:00Z", "tsa.example"));
    assert_eq!((first.stamp.n_events as usize, first.n_unchecked), (events, 0));
    assert_eq!(first.signer.as_ref().unwrap().subject, "CN=Test-TSA");
    assert_eq!(first.covers.len(), before.milestones.len(), "ein Zeitstempel deckt alles davor");

    let view = review.timestamps().unwrap();
    assert_eq!((view.stamps.len(), view.pending, view.uncovered), (1, 0, 0));
    assert!(view.milestones.iter().all(|m| m.stamped.as_deref() == Some("2026-12-01T10:00:00Z")));
    assert!(!review.timestamp_due(false).unwrap() && !review.timestamp_due(true).unwrap());
    let (name, token) = review.timestamp_token(&first.stamp.id).unwrap();
    assert_eq!(name, "zeitstempel-20261201100000.tst");
    assert_eq!(ort_core::tsp::verify(&token).unwrap().imprint, first.stamp.heads_sha256);

    // Der Dienst steht nur mit Namen im Log; Adresse und Zugangsdaten nicht
    let request = review.timestamp_request().unwrap();
    let response = tsa::respond(&request.query, "2026-12-01T10:05:00Z");
    review.record_timestamp(&request, "https://nutzer:geheim@tsa.example:8443/tsr?key=abc", &response).unwrap();
    let logged = review.events().unwrap().into_iter().rfind(|e| e.event_type == EVENT).unwrap();
    assert_eq!(logged.payload["tsa"], "tsa.example:8443");
    // Gesucht wird nur, was in Prüfsummen (hex) und im Zeitstempel (Base64) nicht zufällig vorkommt
    let text = logged.payload.to_string();
    assert!(!text.contains("nutzer:") && !text.contains("key=") && !text.contains("/tsr"), "{text}");

    // Was danach kommt, deckt erst der nächste Zeitstempel; von selbst fällig ist er nur vor einem Paket
    review.rename("Neuer Titel").unwrap();
    let view = review.timestamps().unwrap();
    assert_eq!((view.pending, view.uncovered), (0, 1));
    assert!(!review.timestamp_due(false).unwrap() && review.timestamp_due(true).unwrap());

    let methods = review.report().unwrap().methods;
    assert!(methods.contains("## Zeitstempel") && methods.contains("2-mal mit einem Zeitstempel nach RFC 3161"));
    assert!(methods.contains("Dienst: tsa.example, tsa.example:8443"), "{methods}");
    assert!(methods.contains("- Registrierung des Protokolls: belegt seit 2026-12-01 10:00:00 UTC"), "{methods}");
    assert!(review.verify_chain().unwrap().ok);
}

#[test]
fn answers_that_do_not_fit_are_refused() {
    let (_dir, review) = finished();
    let request = review.timestamp_request().unwrap();
    let service = "https://tsa.example/tsr";
    let time = "2026-12-01T10:00:00Z";
    let refused = |response: &[u8], service: &str| review.record_timestamp(&request, service, response).unwrap_err();

    // Antwort auf eine andere Anfrage zum selben Stand, und auf einen anderen Stand
    let other = review.timestamp_request().unwrap();
    assert_eq!(other.heads_sha256, request.heads_sha256);
    assert!(refused(&tsa::respond(&other.query, time), service).to_string().contains("nicht auf diese Anfrage"));
    let mut changed = request.query.clone();
    changed[30] ^= 0xff;
    assert!(refused(&tsa::respond(&changed, time), service).to_string().contains("anderen Stand"));
    // Keine Antwort nach RFC 3161, eine Ablehnung, eine veränderte Signatur, ein Zertifikat außerhalb seiner Zeit
    assert!(refused(b"<html>503</html>", service).to_string().contains("kein Zeitstempel"));
    assert!(refused(&[0x30, 0x05, 0x30, 0x03, 0x02, 0x01, 0x02], service).to_string().contains("abgelehnt"));
    let mut broken = tsa::respond(&request.query, time);
    let last = broken.len() - 1;
    broken[last] ^= 0x01;
    assert!(refused(&broken, service).to_string().contains("Signatur"));
    assert!(refused(&tsa::respond(&request.query, "2055-01-01T00:00:00Z"), service).to_string().contains("Zertifikat"));
    assert!(refused(&tsa::respond(&request.query, time), "https:///").to_string().contains("keinen Namen"));
    assert_eq!(count(&review, EVENT), 0);

    // Später verändert: ein anderer Zeitstempel untergeschoben, ein anderer Stand behauptet
    stamp(&review, time);
    review.rename("Neuer Titel").unwrap();
    stamp(&review, "2026-12-02T10:00:00Z");
    let events = review.events().unwrap();
    assert!(examine(&events).iter().all(|x| x.valid));
    let places: Vec<usize> = events.iter().enumerate().filter(|(_, e)| e.event_type == EVENT).map(|(i, _)| i).collect();
    let mut swapped = events.clone();
    swapped[places[1]].payload["token"] = events[places[0]].payload["token"].clone();
    let found = examine(&swapped);
    assert!(found[0].valid && !found[1].valid && found[1].problem.contains("anderen Stand"), "{:?}", found[1].problem);
    let mut backdated = events.clone();
    backdated[places[0]].payload["time"] = json!("2020-01-01T00:00:00Z");
    assert!(examine(&backdated)[0].problem.contains("weicht"));
    let mut rewritten = events.clone();
    let head = rewritten.iter().position(|e| e.event_type == "ReviewCreated").unwrap();
    rewritten[head].hash = "0".repeat(64);
    assert!(examine(&rewritten).iter().all(|x| x.valid), "nur Kettenköpfe sind genannt");
    let at = rewritten.iter().position(|e| e.event_type == "ReviewRenamed").unwrap();
    rewritten[at].hash = "0".repeat(64);
    let found = examine(&rewritten);
    assert!(found[0].valid && found[1].problem.contains("anderem Inhalt"), "{:?}", found[1].problem);
}

#[test]
fn only_the_lead_stamps_and_members_see_what_their_file_can_check() {
    let t = Team::new();
    let stage = t.open_stage(|p| p.blind = true);
    send_package(&t.owner, &t.r1);
    send_package(&t.owner, &t.r2);
    let record = t.r1.next_record(&stage.id).unwrap().record.unwrap();
    t.r1.cast_vote(&stage.id, &record.id.to_string(), "include", None, &[], "").unwrap();
    send_return(&t.r1, &t.owner);
    assert!(stage.blind_active);

    assert!(matches!(t.r1.timestamp_request().unwrap_err(), Error::Forbidden(_)));
    let made = stamp(&t.owner, "2026-12-01T10:00:00Z");
    assert_eq!(made.n_unchecked, 0);
    // Kein Meilenstein, also auch nichts fällig; gestempelt werden kann trotzdem
    assert_eq!(t.owner.timestamps().unwrap().pending, 0);

    // Bei r2 fehlt die verblindete Kette von r1: Der Zeitstempel stimmt, eine Kette bleibt ungeprüft
    send_package(&t.owner, &t.r2);
    let theirs = t.r2.timestamps().unwrap();
    assert!(!theirs.can_stamp);
    assert_eq!((theirs.stamps.len(), theirs.stamps[0].valid, theirs.stamps[0].n_unchecked), (1, true, 1));
    // Ein Mitglied kann keinen Zeitstempel ins Log bringen
    let forged = t.r1.timestamp_request();
    assert!(forged.is_err());
}

#[test]
fn reproduction_package_carries_the_stamp_and_the_tool_checks_it() {
    let (_dir, review) = finished();
    stamp(&review, "2026-12-01T10:00:00Z");
    let files = review.export_publication(&Details::default()).unwrap();
    // Die Bestätigung der Leitung verlangt keinen neuen Zeitstempel, ein zweites Paket schreibt nichts
    assert!(!review.timestamp_due(true).unwrap());
    let events = review.events().unwrap().len();
    review.export_publication(&Details::default()).unwrap();
    assert_eq!(review.events().unwrap().len(), events);

    let bundle = Bundle::from_json(&files.iter().find(|f| f.filename == BUNDLE_FILE).unwrap().content).unwrap();
    let checked = publication::verify(&bundle, None);
    assert!(checked.ok, "{:?}", checked.checks.iter().filter(|c| !c.ok).collect::<Vec<_>>());
    let stamps = checked.checks.iter().find(|c| c.key == "timestamps").unwrap();
    assert!(stamps.ok && stamps.details[0].contains("1 Zeitstempel"), "{:?}", stamps.details);
    assert_eq!((checked.timestamps.len(), checked.milestones.iter().filter(|m| m.stamped.is_none()).count()), (1, 0));
    let text = publication::verification_text(&checked, false);
    assert!(text.contains("Zeitstempel (RFC 3161") && text.contains("2026-12-01T10:00:00Z  tsa.example"), "{text}");
    assert!(text.contains("Zertifikat: CN=Test-TSA") && text.contains("belegt: Registrierung des Protokolls"));

    // Ohne Zeitstempel gibt es die Prüfung nicht
    let (_dir, plain) = finished();
    let files = plain.export_publication(&Details::default()).unwrap();
    let bundle = Bundle::from_json(&files.iter().find(|f| f.filename == BUNDLE_FILE).unwrap().content).unwrap();
    let checked = publication::verify(&bundle, None);
    assert!(checked.ok && checked.checks.iter().all(|c| c.key != "timestamps"));
}
