//! Austausch über einen gemeinsamen Ordner: versiegelte Dateien und der Abgleich.

mod common;

use std::path::{Path, PathBuf};

use common::{person, send_package, wire, Team};
use ort_core::error::Error;
use ort_core::exchange::{create_from_package, export_package, export_return, merge, BundleKind};
use ort_core::sealed::{envelope, is_sealed, read_file, seal, unseal};
use ort_core::shared::FileName;
use ort_core::Review;
use uuid::Uuid;

fn key_of(review: &Review, actor: &Uuid) -> String {
    review.state().unwrap().members[actor].public_key.clone()
}

/// Alle vier verknüpfen denselben Ordner.
fn linked(t: &Team) -> PathBuf {
    let folder = t.dir.path().join("ablage");
    std::fs::create_dir_all(&folder).unwrap();
    for review in [&t.owner, &t.r1, &t.r2, &t.viewer] {
        review.set_shared_folder(Some(&folder)).unwrap();
    }
    folder.canonicalize().unwrap()
}

fn file(folder: &Path, review: &Review, from: &Review, to: &Review, kind: BundleKind) -> PathBuf {
    let name =
        FileName { review_id: review.id().unwrap(), sender: from.me().actor_id, recipient: to.me().actor_id, kind };
    folder.join(name.text())
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

/// Stimmen, die diese Kopie des Reviews kennt.
fn n_votes(review: &Review) -> usize {
    review.events().unwrap().iter().filter(|e| e.event_type == "VoteCast").count()
}

/// Verblindete Stufe; r1 hat zwei Einträge bewertet.
fn screened() -> (Team, Uuid) {
    let t = Team::new();
    let stage = t.open_stage(|p| p.blind = true);
    send_package(&t.owner, &t.r1);
    send_package(&t.owner, &t.r2);
    for decision in ["include", "exclude"] {
        let record = t.r1.next_record(&stage.id).unwrap().record.unwrap();
        t.r1.cast_vote(&stage.id, &record.id.to_string(), decision, None, &[], "").unwrap();
    }
    (t, stage.id)
}

#[test]
fn sealed_file_opens_only_for_its_recipient() {
    let (t, _) = screened();
    let (owner, r1) = (t.owner.me().actor_id, t.r1.me().actor_id);
    let ret = export_return(&t.r1).unwrap();
    let text = seal(&ret, &owner, &key_of(&t.r1, &owner)).unwrap();
    assert!(is_sealed(&text) && !is_sealed(&ret.to_json().unwrap()));

    // Lesbar sind nur Review, Art und die beiden IDs: kein Ereignis, kein Titel, kein Name
    let outside = envelope(&text).unwrap();
    assert_eq!((outside.sender, outside.recipient, outside.kind), (r1, owner, BundleKind::Return));
    // Nur Zeichenfolgen, die im verschlüsselten Text (Base64) nicht zufällig vorkommen
    for hidden in ["VoteCast", "Testreview", "\"events\"", "\"name\""] {
        assert!(!text.contains(hidden), "{hidden} steht lesbar in der Datei");
    }

    let opened = unseal(&text, t.owner.me()).unwrap();
    assert_eq!(opened.events.len(), ret.events.len());
    assert_eq!(merge(&t.owner, &opened).unwrap().accepted, 2);

    // Niemand sonst öffnet sie, auch nicht mit umgeschriebenem Umschlag
    let err = unseal(&text, t.r2.me()).unwrap_err();
    assert!(matches!(err, Error::Forbidden(_)), "{err}");
    let forged = text.replace(&owner.to_string(), &t.r2.me().actor_id.to_string());
    let err = unseal(&forged, t.r2.me()).unwrap_err();
    assert!(matches!(err, Error::Integrity(_)), "{err}");

    // Abgeschnitten oder verändert: fällt auf
    assert!(unseal(&text[..text.len() / 2], t.owner.me()).is_err());
    let cut = format!("{}\"}}", &text[..text.len() - 40]);
    assert!(matches!(unseal(&cut, t.owner.me()).unwrap_err(), Error::Integrity(_)));
    let at = text.find("\"box\":\"").unwrap() + 60;
    let swap = if &text[at..at + 1] == "A" { "B" } else { "A" };
    let changed = format!("{}{}{}", &text[..at], swap, &text[at + 1..]);
    assert!(matches!(unseal(&changed, t.owner.me()).unwrap_err(), Error::Integrity(_)));
    // Ein Umschlag, der etwas anderes behauptet als der Inhalt
    let other = text.replace(&ret.review_id.to_string(), &Uuid::new_v4().to_string());
    assert!(matches!(unseal(&other, t.owner.me()).unwrap_err(), Error::Integrity(_)));

    // Ein Paket für r1 lässt sich nicht für r2 versiegeln
    let package = export_package(&t.owner, &r1).unwrap();
    assert!(seal(&package, &t.r2.me().actor_id, &key_of(&t.owner, &t.r2.me().actor_id)).is_err());
}

#[test]
fn folder_carries_votes_to_the_lead_and_keeps_the_stage_blind() {
    let (t, stage) = screened();
    let folder = linked(&t);
    assert_eq!(t.owner.shared_status().unwrap().last_sync, "");

    // r1 legt die Rückmeldung für die Leitung ab, sonst nichts
    let first = t.r1.sync_shared().unwrap();
    assert_eq!((first.written.len(), first.received.len(), first.unreadable.len()), (1, 0, 0));
    assert_eq!((first.written[0].kind, first.written[0].actor_id), (BundleKind::Return, t.owner.me().actor_id));
    let votes = file(&folder, &t.r1, &t.r1, &t.owner, BundleKind::Return);
    assert_eq!(names(&folder), vec![votes.file_name().unwrap().to_string_lossy().into_owned()]);

    // r2 sieht die Datei im Ordner, kann sie aber nicht öffnen, und ein Abgleich liest sie nicht
    let text = std::fs::read_to_string(&votes).unwrap();
    assert!(unseal(&text, t.r2.me()).is_err());
    assert!(!text.contains("VoteCast"));
    let r2 = t.r2.sync_shared().unwrap();
    assert_eq!((r2.received.len(), r2.unreadable.len()), (0, 0));
    assert_eq!(n_votes(&t.r2), 0);

    // Die Leitung liest ein und legt danach je Mitglied ein Paket ab, das die Stimmen schon berücksichtigt
    let lead = t.owner.sync_shared().unwrap();
    assert_eq!(lead.received.len(), 1);
    assert_eq!((lead.received[0].report.accepted, lead.received[0].report.rejected.len()), (2, 0));
    assert_eq!(lead.received[0].name, "r1");
    assert_eq!(lead.written.len(), 3);
    assert!(lead.written.iter().all(|w| w.kind == BundleKind::Package));
    assert_eq!(n_votes(&t.owner), 2);
    assert!(!t.owner.shared_status().unwrap().last_sync.is_empty());

    // Das Paket für r2 enthält die Stimmen von r1 nicht: Die Stufe ist verblindet
    let for_r2 = std::fs::read_to_string(file(&folder, &t.owner, &t.owner, &t.r2, BundleKind::Package)).unwrap();
    let opened = unseal(&for_r2, t.r2.me()).unwrap();
    assert!(opened.events.iter().all(|e| e.event_type != "VoteCast"));
    let r2 = t.r2.sync_shared().unwrap();
    assert_eq!(r2.received.len(), 1);
    assert_eq!(n_votes(&t.r2), 0);

    // Nach dem Entblinden kommen die Stimmen mit dem nächsten Abgleich an
    t.owner.unblind_stage(&stage).unwrap();
    assert_eq!(t.owner.sync_shared().unwrap().written.len(), 3);
    assert_eq!(t.r2.sync_shared().unwrap().received[0].report.rejected.len(), 0);
    assert_eq!(n_votes(&t.r2), 2);

    // Wer nur liest, bekommt ein Paket und legt nichts ab, solange er nichts geschrieben hat
    let viewer = t.viewer.sync_shared().unwrap();
    assert_eq!((viewer.received.len(), viewer.written.len()), (1, 0));
}

#[test]
fn nothing_is_written_or_read_twice() {
    let (t, _) = screened();
    let folder = linked(&t);
    t.r1.sync_shared().unwrap();
    t.owner.sync_shared().unwrap();
    t.r1.sync_shared().unwrap();
    let bytes =
        |folder: &Path| names(folder).iter().map(|n| std::fs::read(folder.join(n)).unwrap()).collect::<Vec<_>>();
    let before = bytes(&folder);
    assert_eq!(before.len(), 4);

    for review in [&t.owner, &t.r1, &t.owner, &t.r1] {
        let again = review.sync_shared().unwrap();
        assert_eq!((again.written.len(), again.received.len(), again.removed), (0, 0, 0));
        assert!(again.unchanged > 0);
    }
    assert_eq!(bytes(&folder), before, "keine Datei wurde neu geschrieben");
    assert!(names(&folder).iter().all(|n| !n.ends_with(".part")));

    // Eine gelöschte eigene Datei wird wieder abgelegt
    std::fs::remove_file(file(&folder, &t.owner, &t.owner, &t.r2, BundleKind::Package)).unwrap();
    assert_eq!(t.owner.sync_shared().unwrap().written.len(), 1);

    // Mit einem neuen Ordner beginnt der Merkzettel neu
    let other = t.dir.path().join("neu");
    std::fs::create_dir_all(&other).unwrap();
    t.owner.set_shared_folder(Some(&other)).unwrap();
    assert_eq!(t.owner.sync_shared().unwrap().written.len(), 3);
    t.owner.set_shared_folder(None).unwrap();
    assert!(matches!(t.owner.sync_shared().unwrap_err(), Error::Invalid(_)));
    assert_eq!(t.owner.shared_status().unwrap().folder, "");
}

#[test]
fn half_written_and_foreign_files_do_no_harm() {
    let (t, _) = screened();
    let folder = linked(&t);
    t.r1.sync_shared().unwrap();
    let votes = file(&folder, &t.r1, &t.r1, &t.owner, BundleKind::Return);
    let whole = std::fs::read_to_string(&votes).unwrap();

    // Der Sync-Dienst hat erst die Hälfte übertragen
    std::fs::write(&votes, &whole[..whole.len() / 2]).unwrap();
    let early = t.owner.sync_shared().unwrap();
    assert_eq!((early.received.len(), early.unreadable.len()), (0, 1));
    assert_eq!(early.unreadable[0].name, "r1");
    assert_eq!(n_votes(&t.owner), 0);
    // Beim nächsten Mal wird sie wieder versucht, und ist sie ganz, wird sie eingelesen
    assert_eq!(t.owner.sync_shared().unwrap().unreadable.len(), 1);
    std::fs::write(&votes, &whole).unwrap();
    let late = t.owner.sync_shared().unwrap();
    assert_eq!((late.received.len(), late.unreadable.len()), (1, 0));
    assert_eq!(n_votes(&t.owner), 2);

    // Fremdes im Ordner: andere Dateien, ein anderes Review, Dateien für andere
    std::fs::write(folder.join("notizen.txt"), "hallo").unwrap();
    std::fs::write(folder.join(".DS_Store"), "x").unwrap();
    let other_review = FileName {
        review_id: Uuid::new_v4(),
        sender: t.r1.me().actor_id,
        recipient: t.owner.me().actor_id,
        kind: BundleKind::Return,
    };
    std::fs::write(folder.join(other_review.text()), &whole).unwrap();
    let quiet = t.owner.sync_shared().unwrap();
    assert_eq!((quiet.received.len(), quiet.unreadable.len(), quiet.removed), (0, 0, 0));
    assert!(folder.join("notizen.txt").exists() && folder.join(other_review.text()).exists());

    // Eine Datei unter falschem Namen: Der Inhalt stammt von r1, der Name nennt r2
    let wrong = file(&folder, &t.r1, &t.r2, &t.owner, BundleKind::Return);
    std::fs::write(&wrong, &whole).unwrap();
    let odd = t.owner.sync_shared().unwrap();
    assert_eq!(odd.unreadable.len(), 1);
    assert!(odd.unreadable[0].reason.contains("Namen"), "{}", odd.unreadable[0].reason);

    // Ohne Ordner am Ort: klare Meldung statt Absturz
    std::fs::remove_dir_all(&folder).unwrap();
    assert!(matches!(t.owner.sync_shared().unwrap_err(), Error::NotFound(_)));
    assert!(!t.owner.shared_status().unwrap().reachable);
}

#[test]
fn new_member_joins_through_the_sealed_file() {
    let t = Team::new();
    let folder = linked(&t);
    let new = person("Neu");
    t.owner.set_member(&new.public(), "reviewer").unwrap();
    let report = t.owner.sync_shared().unwrap();
    assert_eq!(report.written.len(), 4);

    let name = FileName {
        review_id: t.owner.id().unwrap(),
        sender: t.owner.me().actor_id,
        recipient: new.actor_id,
        kind: BundleKind::Package,
    };
    let path = folder.join(name.text());
    // Eine andere Person kann die Datei nicht lesen
    let foreign = read_file(&path, t.r1.me()).unwrap_err().to_string();
    let own = FileName { recipient: t.r1.me().actor_id, ..name.clone() }.text();
    assert!(foreign.contains(&own) && foreign.contains(&new.actor_id.to_string()[..8]), "{foreign}");
    let named = ort_core::sealed::read_file_named(&path, t.r1.me(), &|_, _| Some("Neu".into()));
    assert!(named.unwrap_err().to_string().contains("für Neu bestimmt"));
    let bundle = read_file(&path, &new).unwrap();
    let (joined, _) = create_from_package(&t.dir.path().join("neu.sqlite"), new, &bundle).unwrap();
    assert_eq!(joined.records(None, true).unwrap().len(), t.owner.records(None, true).unwrap().len());

    // Der Ordner der Datei ist damit verknüpft; ein Abgleich liest nichts Neues
    assert!(joined.adopt_shared_folder(&path).unwrap());
    assert_eq!(PathBuf::from(joined.shared_status().unwrap().folder), folder);
    assert!(!joined.adopt_shared_folder(&path).unwrap(), "ein verknüpfter Ordner bleibt");
    let first = joined.sync_shared().unwrap();
    assert_eq!(first.received.len(), 1);
    assert_eq!((first.received[0].report.accepted, first.received[0].report.records_added), (0, 0));
    // Eine Datei mit anderem Namen verknüpft nichts
    assert!(!t.r1.adopt_shared_folder(&t.dir.path().join("paket.ortpkg")).unwrap());

    // Ein unversiegeltes Paket liest dieselbe Funktion wie bisher
    let plain = t.dir.path().join("von-hand.ortpkg");
    std::fs::write(&plain, export_package(&t.owner, &t.r1.me().actor_id).unwrap().to_json().unwrap()).unwrap();
    assert_eq!(read_file(&plain, t.r1.me()).unwrap().kind, BundleKind::Package);
}

#[test]
fn folder_and_memo_stay_on_this_computer() {
    let (t, _) = screened();
    let folder = linked(&t);
    let events = t.owner.events().unwrap().len();
    t.r1.sync_shared().unwrap();
    t.owner.sync_shared().unwrap();
    // Nur die zwei eingelesenen Stimmen sind dazugekommen, kein Ereignis des Abgleichs
    assert_eq!(t.owner.events().unwrap().len(), events + 2);
    let package = wire(&export_package(&t.owner, &t.r1.me().actor_id).unwrap()).to_json().unwrap();
    let place = folder.file_name().unwrap().to_string_lossy().into_owned();
    assert!(!package.contains(&place) && !package.contains("shared"));
}

#[test]
fn files_for_people_who_no_longer_get_them_are_removed() {
    let (t, _) = screened();
    let folder = linked(&t);
    t.owner.sync_shared().unwrap();
    t.r1.sync_shared().unwrap();
    let stray = FileName {
        review_id: t.owner.id().unwrap(),
        sender: t.owner.me().actor_id,
        recipient: Uuid::new_v4(),
        kind: BundleKind::Package,
    };
    std::fs::write(folder.join(stray.text()), "alt").unwrap();
    // Eine fremde Datei an dieselbe unbekannte Person bleibt liegen
    let foreign = FileName { sender: t.r1.me().actor_id, ..stray.clone() };
    std::fs::write(folder.join(foreign.text()), "fremd").unwrap();
    assert_eq!(t.owner.sync_shared().unwrap().removed, 1);
    assert!(!folder.join(stray.text()).exists() && folder.join(foreign.text()).exists());
}

#[test]
fn packages_and_returns_saved_by_hand_open_only_for_their_recipient() {
    let (t, _) = screened();
    let r1 = t.r1.me().actor_id;
    let package = t.owner.sealed_package(&r1).unwrap();
    assert_eq!(package.actor_id, r1);
    assert!(is_sealed(&package.text));
    // Nichts Lesbares: weder Titel noch Ereignistypen, auch für jemanden, der die Datei abfängt.
    for word in ["VoteCast", "RecordsImported", "abstract", &t.owner.state().unwrap().title] {
        assert!(!package.text.contains(word), "{word} steht lesbar in der Datei");
    }
    assert!(matches!(
        unseal(&package.text, t.r2.me()),
        Err(Error::Invalid(_) | Error::Integrity(_) | Error::Forbidden(_))
    ));
    let opened = unseal(&package.text, t.r1.me()).unwrap();
    assert!(merge(&t.r1, &opened).unwrap().rejected.is_empty());

    // Die Rückmeldung geht an die Leitung und nur an sie.
    let returns = t.r1.sealed_returns().unwrap();
    assert_eq!(returns.iter().map(|f| f.actor_id).collect::<Vec<_>>(), [t.owner.me().actor_id]);
    assert!(!returns[0].text.contains("VoteCast"));
    assert!(unseal(&returns[0].text, t.r2.me()).is_err());
    let before = n_votes(&t.owner);
    merge(&t.owner, &unseal(&returns[0].text, t.owner.me()).unwrap()).unwrap();
    assert_eq!(n_votes(&t.owner), before + 2);

    // Wer allein leitet, hat niemanden, dem eine Rückmeldung nützt.
    assert!(matches!(t.owner.sealed_returns(), Err(Error::Invalid(_))));
    assert!(matches!(t.owner.sealed_package(&Uuid::new_v4()), Err(Error::NotFound(_))));
}

/// Eine Stimme nach dem Schließen: Die Leitung sieht die Abweisung, bis sie sie gesehen hat, und nur einmal;
/// das Mitglied erfährt mit dem nächsten Paket, dass sie nicht zählt.
#[test]
fn a_vote_after_closing_is_reported_to_both_sides_once() {
    let (t, stage) = screened();
    linked(&t);
    t.r1.sync_shared().unwrap();
    t.owner.sync_shared().unwrap();
    t.owner.unblind_stage(&stage).unwrap();
    t.owner.close_stage(&stage).unwrap();

    // r1 weiß noch nichts vom Schließen und stimmt weiter ab.
    let record = t.r1.next_record(&stage).unwrap().record.unwrap();
    t.r1.cast_vote(&stage, &record.id.to_string(), "include", None, &[], "").unwrap();
    t.r1.sync_shared().unwrap();
    let lead = t.owner.sync_shared().unwrap();
    assert!(lead.received[0].report.rejected[0].contains("bereits geschlossen"));
    let notes = t.owner.shared_status().unwrap().notes;
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(notes[0].name, "r1");
    assert!(notes[0].text.starts_with("Abgewiesen: "));

    // Gesehen: Dieselbe Abweisung, die mit der nächsten Rückmeldung wiederkommt, bleibt still.
    t.owner.acknowledge_shared_notes().unwrap();
    let other = t.r1.next_record(&stage).unwrap().record.unwrap();
    t.r1.cast_vote(&stage, &other.id.to_string(), "exclude", None, &[], "").unwrap();
    t.r1.sync_shared().unwrap();
    t.owner.sync_shared().unwrap();
    let again = t.owner.shared_status().unwrap().notes;
    assert!(again.is_empty(), "{again:?}");

    // r1 hat mit dem zweiten Abgleich das Paket mit dem Schließen bekommen; der Hinweis wartet, bis r1 ihn sieht.
    t.r1.sync_shared().unwrap();
    let notes = t.r1.shared_status().unwrap().notes;
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].text.contains("2 Einträgen erst nach dem Schließen"), "{notes:?}");
}
