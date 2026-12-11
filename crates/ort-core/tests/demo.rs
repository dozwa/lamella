//! Die Beispiel-Reviews der App: Jedes entsteht über den echten Kern, steht im beschriebenen Stand und
//! lässt sich weiterbearbeiten. Das Beispiel zum Zusammenarbeiten wird mit einer zweiten Person über
//! Paket und Rückgabe durchgespielt.

mod common;

use std::collections::BTreeMap;
use std::path::Path;

use common::{person, send_package, send_return, wire};
use ort_core::demo;
use ort_core::exchange::{create_from_package, export_package};
use ort_core::report::REPORT_FILES;
use ort_core::service::RecordFilter;
use ort_core::{Identity, Review};
use tempfile::TempDir;
use uuid::Uuid;

struct Made {
    dir: TempDir,
    me: Identity,
    review: Review,
    id: Uuid,
}

fn make(key: &str, lang: &str) -> Made {
    let dir = TempDir::new().unwrap();
    let me = person("Leitung");
    let id = demo::create(&dir.path().join("reviews"), &dir.path().join("beispiele"), &me, key, lang).unwrap();
    let review = Review::open(&dir.path().join("reviews").join(format!("{id}.ortreview")), me.clone()).unwrap();
    assert!(review.verify_chain().unwrap().ok, "{key}: Kette ungültig");
    assert_eq!(review.report().unwrap().problems, Vec::<String>::new(), "{key}: Bericht geht nicht auf");
    Made { dir, me, review, id }
}

fn states(review: &Review) -> BTreeMap<String, &'static str> {
    review.stations().unwrap().into_iter().map(|s| (s.key, s.state)).collect()
}

fn files_in(dir: &Path) -> usize {
    std::fs::read_dir(dir).map(|list| list.count()).unwrap_or(0)
}

#[test]
fn list_names_every_example_in_both_languages() {
    for lang in ["de", "en"] {
        let list = demo::list(lang);
        assert_eq!(list.iter().map(|d| d.key).collect::<Vec<_>>(), demo::KEYS);
        assert!(list.iter().all(|d| !d.title.is_empty() && !d.description.is_empty()));
    }
    assert!(demo::list("de")[0].title.starts_with("Beispiel:"));
    assert!(demo::list("en")[0].title.starts_with("Example:"));
    let m = make("setup", "en");
    assert!(m.review.detail().unwrap().title.starts_with("Example:"));
    assert_eq!(m.review.current_criteria().unwrap().items[0].text, "Adults with chronic low back pain");
}

#[test]
fn unknown_example_is_rejected_and_leaves_nothing() {
    let dir = TempDir::new().unwrap();
    let err = demo::create(&dir.path().join("reviews"), &dir.path().join("beispiele"), &person("x"), "nix", "de");
    assert!(err.is_err());
    assert_eq!(files_in(&dir.path().join("reviews")), 0);
}

#[test]
fn setup_example_waits_for_duplicate_decisions() {
    let m = make("setup", "de");
    let s = states(&m.review);
    assert_eq!((s["protocol"], s["search"]), ("done", "done"));
    assert_ne!(s["import"], "done", "Dubletten sind noch offen");
    assert_eq!(s["pilot_title_abstract"], "locked");
    assert!(m.review.list_stages().unwrap().is_empty());
    let duplicates = m.review.duplicate_candidates().unwrap();
    assert!(duplicates.total >= 2, "{} mögliche Dubletten", duplicates.total);
    assert_eq!(duplicates.n_exact, 4);
    // Von hier aus geht es weiter wie in jedem Review: Dubletten entscheiden, dann ist der Pilot frei.
    let pairs: Vec<_> = duplicates
        .pairs
        .iter()
        .map(|p| ort_core::service::PairDecision { a: p.a.id, b: p.b.id, decision: "distinct".into(), keep: None })
        .collect();
    m.review.resolve_duplicates(&pairs).unwrap();
    assert_eq!(states(&m.review)["pilot_title_abstract"], "open");
}

#[test]
fn screening_example_has_conflicts_and_open_records() {
    let m = make("screening", "de");
    let s = states(&m.review);
    assert_eq!((s["pilot_title_abstract"], s["title_abstract"]), ("done", "running"));
    let stages = m.review.list_stages().unwrap();
    assert_eq!(stages.len(), 2);
    let stage = stages.iter().find(|s| !s.closed).unwrap();
    assert!(stage.unblinded && !stage.blind_active);
    assert!(m.review.conflicts(&stage.id).unwrap().len() >= 3);
    // Die Leitung kann selbst abstimmen: Einträge mit nur einer Stimme werden ihr vorgelegt.
    let next = m.review.next_record(&stage.id).unwrap().record.expect("ein Eintrag wartet auf die Leitung");
    m.review.cast_vote(&stage.id, &next.id.to_string(), "include", None, &[], "").unwrap();
    assert_eq!(m.review.current_criteria().unwrap().version, 2);
    assert!(m.review.verify_chain().unwrap().ok);
}

/// Der Pilot zum Üben: Volltext-Screening offen, eine erfundene Person hat abgestimmt, die eigene Person gibt
/// die zweite Stimme an mehrseitigen PDFs, in denen steht, was das Formular wissen will.
#[test]
fn pilot_example_waits_for_my_fulltext_votes() {
    let m = make("pilot", "de");
    let s = states(&m.review);
    for done in ["title_abstract", "fulltext_retrieval"] {
        assert_eq!(s[done], "done", "{done}");
    }
    assert_eq!(s["fulltext"], "running");
    let stage = m.review.list_stages().unwrap().into_iter().find(|s| !s.closed).unwrap();
    assert!(stage.blind_active && stage.reason_required);
    let n = stage.n_records as usize;
    assert!((5..=12).contains(&n), "{n} Volltexte");
    let texts = m.review.fulltext_overview().unwrap();
    assert_eq!(texts.retrieved as usize, n);
    let folder = demo::fulltext_folder(&m.dir.path().join("beispiele"), &m.id);
    assert_eq!(files_in(&folder), n);
    // Das PDF hat eine Textebene mit Methoden und Ergebnissen, auf mehr als einer Seite.
    let row = texts.rows.iter().find(|r| r.fulltext.as_ref().is_some_and(|f| f.status == "retrieved")).unwrap();
    let bytes = m.review.read_fulltext(&row.record_id, None).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(bytes.starts_with(b"%PDF-1.4"));
    for part in ["(2 Methods)", "(3 Results)", "(Participants)", "/Count 2"] {
        assert!(text.contains(part), "{part} fehlt");
    }
    // Jeder Volltext wird der eigenen Person vorgelegt; mit ihren Stimmen und geklärten Konflikten schließt
    // die Runde.
    let mut voted = 0;
    while let Some(record) = m.review.next_record(&stage.id).unwrap().record {
        m.review.cast_vote(&stage.id, &record.id.to_string(), "include", None, &[], "").unwrap();
        voted += 1;
    }
    assert_eq!(voted, n);
    m.review.unblind_stage(&stage.id).unwrap();
    let conflicts = m.review.conflicts(&stage.id).unwrap();
    assert!(!conflicts.is_empty(), "einige Volltexte passen nicht");
    for c in conflicts {
        m.review.record_consensus(&stage.id, &c.record.id.to_string(), "include", "discussion", None, &[], "").unwrap();
    }
    m.review.close_stage(&stage.id).unwrap();
    assert_eq!(states(&m.review)["fulltext"], "done");
    assert!(m.review.verify_chain().unwrap().ok);
}

#[test]
fn fulltext_example_is_half_way_through_the_extraction() {
    let m = make("fulltext", "de");
    let s = states(&m.review);
    for done in ["title_abstract", "fulltext_retrieval", "fulltext", "citation_search", "bundling", "charting_pilot"] {
        assert_eq!(s[done], "done", "{done}");
    }
    assert_eq!(s["charting"], "running");
    let texts = m.review.fulltext_overview().unwrap();
    assert!(
        texts.retrieved >= 5 && texts.unavailable == 1,
        "{} beschafft, {} nicht",
        texts.retrieved,
        texts.unavailable
    );
    let folder = demo::fulltext_folder(&m.dir.path().join("beispiele"), &m.id);
    assert_eq!(files_in(&folder) as i64, texts.retrieved);
    // Die Dateien sind echte PDFs und passen zur Prüfsumme im Log.
    let row = texts.rows.iter().find(|r| r.fulltext.as_ref().is_some_and(|f| f.status == "retrieved")).unwrap();
    assert!(m.review.read_fulltext(&row.record_id, None).unwrap().starts_with(b"%PDF-1.4"));
    let stage = m.review.list_stages().unwrap().into_iter().find(|s| !s.closed).unwrap();
    assert!(stage.blind_active);
    let view = m.review.form_stage(&stage.id).unwrap();
    assert!(view.form.confirmed);
    assert!(view.rows.len() >= 4);
    assert!(m.review.protocol().unwrap().registration.is_some());
    assert!(m.review.sources().unwrap().sources.iter().any(|s| s.records.len() == 2), "ein Bündel");
}

#[test]
fn finished_example_has_a_complete_report() {
    let m = make("finished", "de");
    let stations = m.review.stations().unwrap();
    assert!(stations.iter().filter(|s| s.kind != "report").all(|s| s.state == "done"), "{:?}", states(&m.review));
    assert!(m.review.list_stages().unwrap().iter().all(|s| s.closed));
    let report = m.review.report().unwrap();
    assert!(report.flow.complete);
    let included = report.flow.included.unwrap();
    assert!((5..40).contains(&included), "{included} eingeschlossen");
    assert!(!report.protocol.deviations.is_empty(), "die Kriterien wurden nach der Registrierung geschärft");
    // Das Beispiel-Formular hat keinen wiederholbaren Abschnitt und die JBI-Vorlage keine Bewertung; dann
    // gibt es Langformat und Bewertungsdateien nicht.
    // Ohne KI-Vorschläge gibt es keine KI-Auswertung, ohne Primärstudien und Befunde keine Überschneidung
    // und keine Befundliste.
    let absent = [
        "groups",
        "appraisal",
        "appraisal_traffic",
        "appraisal_domains",
        "ai_evaluation",
        "overlap",
        "overlap_matrix",
        "findings",
        "meta_aggregation",
        "timeline",
    ];
    for (file, _) in REPORT_FILES.iter().filter(|(file, _)| !absent.contains(file)) {
        assert!(!m.review.report_file(file).unwrap().content.is_empty(), "{file}");
    }
    for file in absent {
        assert!(matches!(m.review.report_file(file), Err(ort_core::error::Error::Invalid(_))), "{file}");
    }
    assert_eq!(report.table.n_sources, report.flow.included_sources.unwrap());
    assert_eq!(report.table.n_charted, report.table.n_sources, "jede Quelle ist extrahiert");
}

#[test]
fn examples_are_independent_and_leave_no_team_files() {
    let dir = TempDir::new().unwrap();
    let me = person("Leitung");
    let make = || demo::create(&dir.path().join("reviews"), &dir.path().join("beispiele"), &me, "team", "de").unwrap();
    let (a, b) = (make(), make());
    assert_ne!(a, b);
    assert_eq!(files_in(&dir.path().join("reviews")), 2, "nur die beiden Review-Dateien");
    assert_eq!(files_in(&dir.path().join("beispiele")), 0, "Dateien des erfundenen Teams sind gelöscht");
}

/// Das Beispiel zum Zusammenarbeiten, wie es zwei echte Personen benutzen: aufnehmen, Paket, abstimmen,
/// Rückgabe, entblinden, Konflikte.
#[test]
fn team_example_works_with_a_real_second_person() {
    let m = make("team", "de");
    let s = states(&m.review);
    assert_eq!((s["pilot_title_abstract"], s["title_abstract"]), ("done", "running"));
    let stage = m.review.list_stages().unwrap().into_iter().find(|s| !s.closed).unwrap();
    assert!(stage.blind_active);
    let n = stage.n_records as usize;

    // Die zweite Person schickt ihre Identitätsdatei, wird aufgenommen und bekommt ein Paket.
    let colleague = person("Kollegin");
    let file = ort_core::exchange::identity_file(&colleague.public()).unwrap();
    m.review.set_member(&ort_core::exchange::read_identity_file(&file).unwrap(), "reviewer").unwrap();
    let package = wire(&export_package(&m.review, &colleague.actor_id).unwrap());
    let (theirs, _) = create_from_package(&m.dir.path().join("kollegin.ortreview"), colleague, &package).unwrap();
    assert_eq!(theirs.list_stages().unwrap().len(), 2);

    // Verblindet sieht sie keine fremden Stimmen, bekommt aber jeden Eintrag vorgelegt.
    let list = theirs.stage_records(&stage.id, &RecordFilter::default()).unwrap();
    assert_eq!(list.items.len(), n);
    let mut voted = 0;
    while let Some(record) = theirs.next_record(&stage.id).unwrap().record {
        // Sie schließt alles aus; wo die erfundene Person eingeschlossen hat, entsteht ein Konflikt.
        theirs.cast_vote(&stage.id, &record.id.to_string(), "exclude", None, &["E1".to_string()], "").unwrap();
        voted += 1;
    }
    assert_eq!(voted, n, "jeder Eintrag braucht ihre Stimme");
    let report = send_return(&theirs, &m.review);
    assert_eq!(report.rejected, Vec::<String>::new());

    // Auch die Leitung selbst kann abstimmen, solange sie will; danach entblindet sie.
    m.review.unblind_stage(&stage.id).unwrap();
    let conflicts = m.review.conflicts(&stage.id).unwrap();
    assert!(conflicts.len() >= 5, "{} Konflikte", conflicts.len());
    send_package(&m.review, &theirs);
    assert_eq!(theirs.conflicts(&stage.id).unwrap().len(), conflicts.len());
    assert!(m.review.verify_chain().unwrap().ok && theirs.verify_chain().unwrap().ok);
    let _ = &m.me;
}

#[test]
fn english_examples_run_through_as_well() {
    for key in ["screening", "finished"] {
        let m = make(key, "en");
        assert!(m.review.detail().unwrap().title.starts_with("Example:"), "{key}");
    }
}
