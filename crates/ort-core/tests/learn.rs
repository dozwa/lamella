//! Die Lernmodule: Ein Übungsreview entsteht über den echten Kern, die Schritte haken sich in der
//! vorgesehenen Reihenfolge ab, die Rückmeldung vergleicht nur eigene Stimmen, und nichts vom Lernmodul
//! steht im Log oder in einem Paket.

mod common;

use std::path::{Path, PathBuf};

use common::person;
use ort_core::exchange::{create_from_package, export_package, export_return, merge, read_identity_file};
use ort_core::fulltext::Assign;
use ort_core::learn::{self, LessonView};
use ort_core::service::{ImportSource, PairDecision};
use ort_core::{i18n, sealed, Identity, Review};
use serde_json::json;
use tempfile::TempDir;
use uuid::Uuid;

struct Made {
    dir: TempDir,
    me: Identity,
    review: Review,
    id: Uuid,
    folder: PathBuf,
}

impl Made {
    fn files(&self) -> PathBuf {
        self.dir.path().join("uebungen")
    }

    fn view(&self) -> LessonView {
        self.review.lesson_view(&self.files()).unwrap().expect("ein Übungsreview")
    }

    /// Die erledigten Schritte, in der Reihenfolge des Moduls.
    fn done(&self) -> Vec<&'static str> {
        self.view().steps.iter().filter(|s| s.done).map(|s| s.id).collect()
    }

    /// Bis zu diesem Schritt ist alles erledigt, danach nichts.
    fn reached(&self, step: &str) {
        let view = self.view();
        let at = view.steps.iter().position(|s| s.id == step).unwrap_or_else(|| panic!("Schritt {step} fehlt"));
        let expected: Vec<&str> = view.steps[..=at].iter().map(|s| s.id).collect();
        assert_eq!(self.done(), expected, "nach „{step}“");
        assert_eq!(view.current, view.steps.get(at + 1).map(|s| s.id));
    }
}

fn start(key: &str, variant: &str, lang: &str) -> Made {
    let dir = TempDir::new().unwrap();
    let me = person("Lernende");
    let started =
        learn::start(&dir.path().join("reviews"), &dir.path().join("uebungen"), &me, key, variant, lang).unwrap();
    let review =
        Review::open(&dir.path().join("reviews").join(format!("{}.ortreview", started.id)), me.clone()).unwrap();
    Made { dir, me, review, id: started.id, folder: started.folder }
}

/// Ein Import ohne festgehaltene Suche braucht Quelle und Herkunft.
fn database() -> ImportSource {
    ImportSource { source: "MEDLINE".into(), origin: "database".into(), ..ImportSource::default() }
}

fn files_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|list| list.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.sort();
    names
}

/// Stimmt in einer Runde über alles ab: erst alles einschließen, dann nach der Rückmeldung richtigstellen.
/// Gibt die Zahl der Einschlüsse nach der Referenz zurück.
fn vote_by_reference(review: &Review, stage: &Uuid, primary: bool) -> usize {
    while let Some(record) = review.next_record(stage).unwrap().record {
        review.cast_vote(stage, &record.id.to_string(), "include", None, &[], "").unwrap();
    }
    let feedback = review.lesson_feedback(stage).unwrap();
    assert!(feedback.ready);
    for row in feedback.rows.iter().filter(|r| r.reference == "exclude") {
        assert!(!row.agrees && !row.code.is_empty() && !row.criterion.is_empty() && !row.why.is_empty());
        let reasons = [row.code.clone()];
        let reason = primary.then_some(row.code.as_str());
        review.cast_vote(stage, &row.record_id.to_string(), "exclude", reason, &reasons, "").unwrap();
    }
    let again = review.lesson_feedback(stage).unwrap();
    assert_eq!(again.agree, again.rows.len(), "nach dem Richtigstellen stimmt alles überein");
    again.rows.iter().filter(|r| r.reference == "include").count()
}

#[test]
fn the_modules_are_listed_in_both_languages() {
    for lang in ["de", "en"] {
        let list = learn::list(lang);
        assert_eq!(list.iter().map(|m| m.key.as_str()).collect::<Vec<_>>(), learn::KEYS);
        assert!(list.iter().all(|m| !m.title.is_empty() && !m.goals.is_empty() && !m.variants.is_empty()));
    }
    assert_eq!(learn::list("de")[0].template, "state_of_the_art");
    let scoping = &learn::list("de")[1];
    assert_eq!(scoping.template, "jbi_scoping");
    let ways: Vec<(&str, bool)> = scoping.variants.iter().map(|v| (v.key.as_str(), v.joins)).collect();
    assert_eq!(ways, [("alone", false), ("lead", false), ("member", true)]);
    assert_ne!(learn::list("de")[0].title, learn::list("en")[0].title);
}

#[test]
fn an_unknown_module_or_variant_is_rejected_and_leaves_nothing() {
    let dir = TempDir::new().unwrap();
    let (reviews, files) = (dir.path().join("reviews"), dir.path().join("uebungen"));
    assert!(learn::start(&reviews, &files, &person("x"), "nix", "alone", "de").is_err());
    assert!(learn::start(&reviews, &files, &person("x"), "quick", "zu dritt", "de").is_err());
    // Das eingeladene Mitglied beginnt mit dem Paket der Leitung, nicht mit einem eigenen Review.
    assert!(learn::start(&reviews, &files, &person("x"), "scoping", "member", "de").is_err());
    assert!(files_in(&reviews).is_empty() && files_in(&files).is_empty());
}

#[test]
fn the_quick_review_is_played_to_the_end_and_every_step_ticks_in_order() {
    let m = start("quick", "alone", "de");
    assert!(m.review.detail().unwrap().title.starts_with("Übung:"));
    assert_eq!(m.review.list_item().unwrap().lesson.as_deref(), Some("quick"));
    assert_eq!(files_in(&m.folder), ["suchstring.txt", "treffer-pubmed.ris", "treffer-scopus.ris", "volltexte"]);
    assert_eq!(files_in(&m.folder.join("volltexte")).len(), 12, "zu jedem Eintrag ein Volltext");

    // Nichts ist eingerichtet: Das ist der erste Schritt.
    let view = m.view();
    assert_eq!((view.done, view.total, view.current), (0, 15, Some("criteria")));
    assert!(view.steps.iter().all(|s| !s.title.is_empty() && !s.text.is_empty() && !s.why.is_empty()));
    assert!(view.steps[1].text[0].contains("suchstring.txt"), "Dateinamen sind eingesetzt");
    assert!(m.review.list_stages().unwrap().is_empty());
    assert_eq!(m.review.current_criteria().unwrap().version, 0);

    // Kriterien: der Entwurf des Moduls, veröffentlicht von der lernenden Person.
    let draft = view.criteria_draft.expect("Entwurf der Kriterien");
    m.review.publish_criteria(&draft).unwrap();
    m.reached("criteria");
    assert!(m.view().criteria_draft.is_none());

    // Suche und Import aus den Dateien des Übungsordners.
    let query = std::fs::read_to_string(m.folder.join("suchstring.txt")).unwrap();
    let search = m
        .review
        .publish_search(&json!({
            "source": "MEDLINE", "platform": "PubMed", "origin": "database", "query": query.trim(),
            "searched_on": "2026-12-18", "hits": 8,
        }))
        .unwrap();
    // Eine Suche genügt nicht: Jede Trefferdatei hat ihre eigene.
    assert_eq!(m.view().current, Some("search"));
    let second = m
        .review
        .publish_search(&json!({
            "source": "Scopus", "platform": "Scopus", "origin": "database", "query": query.trim(),
            "searched_on": "2026-12-18", "hits": 6,
        }))
        .unwrap();
    m.reached("search");
    for (i, name) in ["treffer-pubmed.ris", "treffer-scopus.ris"].iter().enumerate() {
        let from = ImportSource { search_id: Some([search.id, second.id][i]), ..ImportSource::default() };
        let text = std::fs::read_to_string(m.folder.join(name)).unwrap();
        let batch = m.review.import_file_with(name, &text, &from).unwrap();
        assert_eq!((batch.n_records, batch.n_duplicates), [(8, 0), (6, 2)][i], "{name}");
        if i == 0 {
            m.reached("search");
        }
    }
    m.reached("import");

    // Titel/Abstract: öffnen, abstimmen, Rückmeldung, schließen.
    let stage = m.review.open_stage(&m.review.stage_defaults("title_abstract").unwrap()).unwrap();
    assert_eq!(stage.n_records, 12);
    m.reached("open_title_abstract");
    let before = m.review.lesson_feedback(&stage.id).unwrap();
    assert!(!before.ready && before.rows.is_empty(), "vor der letzten Stimme gibt es keine Rückmeldung");
    assert!(!m.review.note_lesson("feedback").unwrap(), "und der Schritt lässt sich nicht vorziehen");
    assert_eq!(vote_by_reference(&m.review, &stage.id, false), 4);
    m.reached("vote_title_abstract");
    assert!(m.review.note_lesson("feedback").unwrap());
    m.reached("feedback_title_abstract");
    m.review.close_stage(&stage.id).unwrap();
    m.reached("close_title_abstract");

    // Volltexte: Der Ordner des Moduls, die App schlägt die Dateien vor.
    m.review.set_fulltext_folder(Some(&m.folder.join("volltexte"))).unwrap();
    let suggestions = m.review.fulltext_suggestions().unwrap();
    assert_eq!(suggestions.len(), 4, "zu jedem eingeschlossenen Eintrag ein Vorschlag");
    let assign: Vec<Assign> =
        suggestions.into_iter().map(|s| Assign { record_id: s.record_id, path: s.path }).collect();
    assert_eq!(m.review.assign_fulltexts(&assign).unwrap(), 4);
    m.reached("fulltexts");

    let fulltext = m.review.open_stage(&m.review.stage_defaults("fulltext").unwrap()).unwrap();
    assert_eq!(fulltext.n_records, 4);
    assert_eq!(vote_by_reference(&m.review, &fulltext.id, fulltext.reason_required), 3, "einer scheitert am Volltext");
    let at_fulltext = m.review.lesson_feedback(&fulltext.id).unwrap();
    assert!(at_fulltext.rows.iter().any(|r| r.code == "E2" && r.criterion == "Keine Bewegungspause"));
    m.reached("vote_fulltext");
    assert!(m.review.note_lesson("feedback").unwrap() || m.done().contains(&"vote_fulltext"));
    m.review.close_stage(&fulltext.id).unwrap();
    m.reached("close_fulltext");

    // Auswertung: Formular der Vorlage, jede Quelle ausfüllen und fertig melden.
    assert!(!m.review.note_lesson("report").unwrap(), "der Bericht zählt erst nach der Auswertung");
    let starter = m.review.forms().unwrap().starters.first().cloned().expect("Formular der Vorlage");
    m.review.publish_form(&serde_json::to_value(starter).unwrap()).unwrap();
    m.reached("form");
    let analysis = m.review.open_stage(&m.review.stage_defaults("analysis").unwrap()).unwrap();
    let form = m.review.form_stage(&analysis.id).unwrap();
    assert_eq!(form.rows.len(), 3);
    for row in &form.rows {
        let record = row.record_id.to_string();
        for field in form.form.fields.iter().filter(|f| f.required) {
            let value = match field.kind.as_str() {
                "choice" => json!(field.options.first()),
                "integer" => json!(1),
                _ => json!("Aus dem Volltext."),
            };
            m.review.record_form_value(&analysis.id, &record, &field.key, &value).unwrap();
        }
        m.review.complete_form_entry(&analysis.id, &record, Some(120)).unwrap();
    }
    m.reached("fill");
    m.review.close_stage(&analysis.id).unwrap();
    m.reached("close_analysis");

    // Bericht und Nachweis hinterlassen keine Spur im Log; der Merkzettel hält sie fest.
    assert!(m.review.note_lesson("report").unwrap());
    m.reached("report");
    assert!(!m.review.note_lesson("report").unwrap(), "ein zweites Mal ändert nichts");
    assert!(m.review.note_lesson("verify").unwrap());
    let view = m.view();
    assert_eq!((view.done, view.total, view.current), (15, 15, None));

    // Es ist ein gewöhnliches Review: Kette und Bericht gehen auf.
    assert!(m.review.verify_chain().unwrap().ok);
    let report = m.review.report().unwrap();
    assert_eq!(report.problems, Vec::<String>::new());

    // Nach dem Beenden bleibt das Review, das Lernmodul ist weg.
    m.review.end_lesson().unwrap();
    assert!(m.review.lesson_view(&m.files()).unwrap().is_none());
    assert!(m.review.list_item().unwrap().lesson.is_none());
    assert!(m.review.lesson_feedback(&stage.id).is_err());
    assert_eq!(m.review.id().unwrap(), m.id);
}

#[test]
fn nothing_of_the_lesson_is_in_the_log_or_in_a_package() {
    let m = start("quick", "alone", "de");
    let draft = m.view().criteria_draft.unwrap();
    m.review.publish_criteria(&draft).unwrap();
    let text = std::fs::read_to_string(m.folder.join("treffer-pubmed.ris")).unwrap();
    m.review.import_file_with("treffer-pubmed.ris", &text, &database()).unwrap();
    let stage = m.review.open_stage(&m.review.stage_defaults("title_abstract").unwrap()).unwrap();
    vote_by_reference(&m.review, &stage.id, false);
    assert!(m.review.note_lesson("feedback").unwrap());
    let why = m.review.lesson_feedback(&stage.id).unwrap().rows[0].why.clone();

    let colleague = person("Kollegin");
    m.review.set_member(&colleague.public(), "reviewer").unwrap();
    let package = serde_json::to_string(&export_package(&m.review, &colleague.actor_id).unwrap()).unwrap();
    let own = serde_json::to_string(&export_return(&m.review).unwrap()).unwrap();
    for (name, bundle) in [("Paket", &package), ("Rückgabe", &own)] {
        for trace in ["\"lesson\"", "\"noted\"", "feedback_title_abstract", "quick", why.as_str()] {
            assert!(!bundle.contains(trace), "{name} enthält „{trace}“");
        }
    }
    // Wer das Paket bekommt, hat ein gewöhnliches Review vor sich.
    let dir = TempDir::new().unwrap();
    let bundle = export_package(&m.review, &colleague.actor_id).unwrap();
    let (theirs, _) =
        ort_core::exchange::create_from_package(&dir.path().join("k.sqlite"), colleague.clone(), &bundle).unwrap();
    assert!(!theirs.adopt_lesson(dir.path()).unwrap(), "auch nicht als Übungsreview des Moduls zu zweit");
    assert!(theirs.lesson().unwrap().is_none());
    assert!(theirs.lesson_view(dir.path()).unwrap().is_none());
    assert!(!theirs.note_lesson("feedback").unwrap());
    assert_eq!(m.me.actor_id, m.review.me().actor_id);
}

#[test]
fn the_feedback_shows_my_deviations_first_and_never_someone_elses_votes() {
    let m = start("quick", "alone", "de");
    m.review.publish_criteria(&m.view().criteria_draft.unwrap()).unwrap();
    for name in ["treffer-pubmed.ris", "treffer-scopus.ris"] {
        let text = std::fs::read_to_string(m.folder.join(name)).unwrap();
        m.review.import_file_with(name, &text, &database()).unwrap();
    }
    let colleague = person("Kollegin");
    m.review.set_member(&colleague.public(), "reviewer").unwrap();
    let mut open = m.review.stage_defaults("title_abstract").unwrap();
    open.min_reviewers = 2;
    let stage = m.review.open_stage(&open).unwrap();
    // Die Kollegin schließt alles aus, in ihrer eigenen Datei, und schickt es zurück.
    let dir = TempDir::new().unwrap();
    let bundle = export_package(&m.review, &colleague.actor_id).unwrap();
    let (theirs, _) =
        ort_core::exchange::create_from_package(&dir.path().join("k.sqlite"), colleague.clone(), &bundle).unwrap();
    while let Some(record) = theirs.next_record(&stage.id).unwrap().record {
        let reasons = ["E1".to_string()];
        theirs.cast_vote(&stage.id, &record.id.to_string(), "exclude", None, &reasons, "").unwrap();
    }
    assert!(theirs.lesson_feedback(&stage.id).is_err(), "bei ihr ist es kein Übungsreview");
    common::send_return(&theirs, &m.review);

    // Eigene Stimmen: alles einschließen, ein Eintrag bleibt „vielleicht“.
    let mut n = 0;
    while let Some(record) = m.review.next_record(&stage.id).unwrap().record {
        let decision = if n == 0 { "maybe" } else { "include" };
        m.review.cast_vote(&stage.id, &record.id.to_string(), decision, None, &[], "").unwrap();
        n += 1;
    }
    let feedback = m.review.lesson_feedback(&stage.id).unwrap();
    assert_eq!(feedback.rows.len(), 12, "je Eintrag genau die eigene Stimme");
    assert!(feedback.rows.iter().all(|r| r.mine != "exclude"), "die Ausschlüsse der Kollegin kommen nicht vor");
    assert_eq!(feedback.rows.iter().filter(|r| r.mine == "maybe").count(), 1);
    let first_agreeing = feedback.rows.iter().position(|r| r.agrees).unwrap();
    assert!(feedback.rows[..first_agreeing].iter().all(|r| !r.agrees));
    assert!(feedback.rows[first_agreeing..].iter().all(|r| r.agrees), "Abweichungen stehen oben");
    assert_eq!(feedback.agree, feedback.rows.iter().filter(|r| r.agrees).count());
}

#[test]
fn the_english_module_has_english_files_and_follows_the_app_language_for_its_texts() {
    let m = start("quick", "alone", "en");
    assert!(m.review.detail().unwrap().title.starts_with("Practice:"));
    assert_eq!(files_in(&m.folder), ["full-texts", "hits-pubmed.ris", "hits-scopus.ris", "search-string.txt"]);
    let draft = m.view().criteria_draft.unwrap();
    assert_eq!(draft["items"][0]["text"], "Adults in office work");
    // Die Texte folgen der Sprache der App, die Dateinamen der Sprache, in der begonnen wurde.
    let german = m.view();
    assert_eq!(german.title, "Schnelles Review allein");
    assert!(german.steps[1].text[0].contains("search-string.txt"));
    let english = i18n::with("en", || m.view());
    assert_eq!(english.title, "Quick review on your own");
    assert!(english.steps[1].text[0].contains("search-string.txt"));
}

// ------------------------------------------------------------------------------------- Scoping Review zu zweit

/// Kriterien, Suchen, Import der drei Dateien und die mögliche Dublette: der Anfang des Moduls zu zweit.
fn prepare_scoping(m: &Made) {
    let draft = m.view().criteria_draft.expect("Entwurf der Kriterien");
    m.review.publish_criteria(&draft).unwrap();
    let query = std::fs::read_to_string(m.folder.join("suchstring.txt")).unwrap();
    let search = |source: &str, hits: i64| {
        let data = json!({
            "source": source, "platform": source, "origin": "database", "query": query.trim(),
            "searched_on": "2026-12-18", "hits": hits,
        });
        m.review.publish_search(&data).unwrap().id
    };
    let (medline, scopus) = (search("MEDLINE", 16), search("Scopus", 12));
    let hand = ImportSource { source: "Handsuche".into(), origin: "other".into(), ..ImportSource::default() };
    let from = |id: Uuid| ImportSource { search_id: Some(id), ..ImportSource::default() };
    let files = [
        ("treffer-pubmed.ris", from(medline), (16, 0)),
        ("treffer-scopus.ris", from(scopus), (12, 4)),
        ("handsuche.ris", hand, (1, 0)),
    ];
    for (name, source, expected) in files {
        let text = std::fs::read_to_string(m.folder.join(name)).unwrap();
        let batch = m.review.import_file_with(name, &text, &source).unwrap();
        assert_eq!((batch.n_records, batch.n_duplicates), expected, "{name}");
    }
}

/// Die Leitung entscheidet das eine offene Paar als Dublette.
fn decide_duplicate(m: &Made) {
    let pairs = m.review.duplicate_candidates().unwrap().pairs;
    assert_eq!(pairs.len(), 1, "der Fund aus der Handsuche steht als mögliche Dublette an");
    let decision =
        PairDecision { a: pairs[0].a.id, b: pairs[0].b.id, decision: "duplicate".into(), keep: Some(pairs[0].keep) };
    m.review.resolve_duplicates(&[decision]).unwrap();
}

/// Speichert das Paket für eine Person, wie die App es tut: versiegelt, als Datei.
fn save_package(m: &Made, actor: &Uuid, name: &str) -> PathBuf {
    let path = m.folder.join(name);
    std::fs::write(&path, m.review.sealed_package(actor).unwrap().text).unwrap();
    path
}

/// Liest eine versiegelte Datei ein, wie „Paket einlesen“.
fn read_in(review: &Review, path: &Path) {
    let bundle = sealed::read_file(path, review.me()).unwrap();
    merge(review, &bundle).unwrap();
}

/// Klärt jeden Konflikt einer Stufe mit der Stimme der genannten Person.
fn resolve_like(review: &Review, stage: &Uuid, name: &str) -> usize {
    let conflicts = review.conflicts(stage).unwrap();
    for conflict in &conflicts {
        let vote = conflict.votes.iter().find(|v| v.name == name).expect("Stimme der Person");
        let id = conflict.record.id.to_string();
        let primary = vote.primary_reason.as_deref();
        review
            .record_consensus(stage, &id, &vote.decision, "discussion", primary, &vote.reasons, "besprochen")
            .unwrap();
    }
    conflicts.len()
}

/// Füllt die Pflichtfelder jeder Quelle einer Formular-Stufe aus und meldet sie fertig.
fn chart_all(review: &Review, stage: &Uuid) -> usize {
    let form = review.form_stage(stage).unwrap();
    for row in &form.rows {
        let record = row.record_id.to_string();
        for field in form.form.fields.iter().filter(|f| f.required) {
            let value = match field.kind.as_str() {
                "choice" => json!(field.options.first()),
                "multi_choice" => json!(field.options.iter().take(1).collect::<Vec<_>>()),
                "integer" => json!(1),
                _ => json!("Aus dem Volltext."),
            };
            review.record_form_value(stage, &record, &field.key, &value).unwrap();
        }
        review.complete_form_entry(stage, &record, Some(120)).unwrap();
    }
    form.rows.len()
}

#[test]
fn the_scoping_review_is_played_alone_with_the_practice_partner() {
    let m = start("scoping", "alone", "de");
    assert_eq!(
        files_in(&m.folder),
        [
            "handsuche.ris",
            "suchstring.txt",
            "treffer-pubmed.ris",
            "treffer-scopus.ris",
            "uebungspartner.ortid",
            "volltexte"
        ]
    );
    assert_eq!(files_in(&m.folder.join("volltexte")).len(), 24);
    assert_eq!(files_in(&learn::partner_folder(&m.files(), &m.id)), ["identitaet.json"]);

    // Der Ablauf ist gekürzt und sagt es: Version 2 mit Begründung.
    let workflow = m.review.workflow().unwrap();
    let keys: Vec<&str> = workflow.template.stations.iter().map(|s| s.key.as_str()).collect();
    assert_eq!(workflow.version, 2);
    assert_eq!(
        keys,
        [
            "protocol",
            "search",
            "import",
            "pilot_title_abstract",
            "title_abstract",
            "fulltext_retrieval",
            "fulltext",
            "charting",
            "report"
        ]
    );
    let view = m.view();
    assert_eq!((view.done, view.total, view.current), (0, 23, Some("criteria")));
    assert!(view.partner && !view.complete);
    assert!(view.chapters.iter().any(|c| c.optional) && !view.chapters[0].optional);
    let member = view.steps.iter().find(|s| s.id == "member").unwrap();
    assert!(member.text.iter().any(|p| p.contains("uebungspartner.ortid")), "der Absatz der Variante steht dabei");

    // Kriterien, Übungspartner aus seiner Identitätsdatei, Suchen, Import, Dublette.
    m.review.publish_criteria(&view.criteria_draft.unwrap()).unwrap();
    m.reached("criteria");
    let partner = read_identity_file(&std::fs::read_to_string(m.folder.join("uebungspartner.ortid")).unwrap()).unwrap();
    assert!(partner.name.contains("Übungspartner"));
    m.review.set_member(&partner, "reviewer").unwrap();
    m.reached("member");
    let query = std::fs::read_to_string(m.folder.join("suchstring.txt")).unwrap();
    let search = |source: &str, hits: i64| {
        let data = json!({
            "source": source, "platform": source, "origin": "database", "query": query.trim(),
            "searched_on": "2026-12-18", "hits": hits,
        });
        m.review.publish_search(&data).unwrap().id
    };
    let (medline, scopus) = (search("MEDLINE", 16), search("Scopus", 12));
    m.reached("search");
    let hand = ImportSource { source: "Handsuche".into(), origin: "other".into(), ..ImportSource::default() };
    let from = |id: Uuid| ImportSource { search_id: Some(id), ..ImportSource::default() };
    let files = [
        ("treffer-pubmed.ris", from(medline), (16, 0)),
        ("treffer-scopus.ris", from(scopus), (12, 4)),
        ("handsuche.ris", hand, (1, 0)),
    ];
    for (name, source, expected) in files {
        m.reached("search");
        let text = std::fs::read_to_string(m.folder.join(name)).unwrap();
        let batch = m.review.import_file_with(name, &text, &source).unwrap();
        assert_eq!((batch.n_records, batch.n_duplicates), expected, "{name}");
    }
    m.reached("import");
    decide_duplicate(&m);
    m.reached("duplicates");

    // Pilot: 12 Einträge, verblindet. Das Paket geht als Datei an den Übungspartner.
    let pilot = m.review.open_stage(&m.review.stage_defaults("pilot_title_abstract").unwrap()).unwrap();
    assert_eq!((pilot.n_records, pilot.blind_active, pilot.min_reviewers), (12, true, 2));
    m.reached("open_pilot");
    let package = save_package(&m, &partner.actor_id, "paket-1.ortpkg");
    assert!(m.review.note_lesson("package").unwrap());
    m.reached("package_pilot");
    vote_by_reference(&m.review, &pilot.id, false);
    m.reached("vote_pilot");
    let answer = m.review.partner_answer(&m.files(), &package).unwrap();
    assert_eq!((answer.votes, answer.sources, answer.name.as_str()), (12, 0, "antwort-uebungspartner-1.ortvotes"));
    m.reached("vote_pilot");
    read_in(&m.review, &answer.file);
    m.reached("return_pilot");
    m.review.unblind_stage(&pilot.id).unwrap();
    m.reached("unblind_pilot");
    assert_eq!(m.review.conflicts(&pilot.id).unwrap().len(), 1, "der Übungspartner weicht im Pilot einmal ab");
    assert!(m.review.note_lesson("feedback").unwrap());
    m.reached("compare_pilot");
    m.review.close_stage(&pilot.id).unwrap();
    m.reached("close_pilot");

    // Titel/Abstract: alle 24, vier Konflikte durch die geplanten Abweichungen.
    let screening = m.review.open_stage(&m.review.stage_defaults("title_abstract").unwrap()).unwrap();
    assert_eq!(screening.n_records, 24, "die Dublette ist nicht dabei");
    m.reached("open_title_abstract");
    let package = save_package(&m, &partner.actor_id, "paket-2.ortpkg");
    assert!(m.review.note_lesson("package").unwrap());
    m.reached("package_title_abstract");
    assert_eq!(vote_by_reference(&m.review, &screening.id, false), 7);
    m.reached("vote_title_abstract");
    let answer = m.review.partner_answer(&m.files(), &package).unwrap();
    assert_eq!((answer.votes, answer.name.as_str()), (24, "antwort-uebungspartner-2.ortvotes"));
    let again = m.review.partner_answer(&m.files(), &package).unwrap();
    assert_eq!((again.votes, again.sources), (0, 0), "ein zweites Mal entscheidet er nichts neu");
    read_in(&m.review, &answer.file);
    m.reached("vote_title_abstract");
    m.review.unblind_stage(&screening.id).unwrap();
    m.reached("return_title_abstract");
    assert_eq!(resolve_like(&m.review, &screening.id, "Lernende"), 4);
    m.reached("conflicts_title_abstract");
    assert!(!m.view().complete);
    m.review.close_stage(&screening.id).unwrap();
    m.reached("close_title_abstract");
    let view = m.view();
    assert!(view.complete, "der Kern ist geschafft");
    assert_eq!(view.current, Some("fulltexts"), "die Vertiefung geht weiter");

    // Vertiefung: Volltexte, Volltext-Screening mit Hauptgrund, Charting zu zweit, Bericht.
    m.review.set_fulltext_folder(Some(&m.folder.join("volltexte"))).unwrap();
    let suggestions = m.review.fulltext_suggestions().unwrap();
    assert_eq!(suggestions.len(), 7);
    let assign: Vec<Assign> =
        suggestions.into_iter().map(|s| Assign { record_id: s.record_id, path: s.path }).collect();
    m.review.assign_fulltexts(&assign).unwrap();
    m.reached("fulltexts");
    let fulltext = m.review.open_stage(&m.review.stage_defaults("fulltext").unwrap()).unwrap();
    assert_eq!((fulltext.n_records, fulltext.reason_required), (7, true));
    let package = save_package(&m, &partner.actor_id, "paket-3.ortpkg");
    assert_eq!(vote_by_reference(&m.review, &fulltext.id, true), 5, "zwei scheitern am Volltext");
    let answer = m.review.partner_answer(&m.files(), &package).unwrap();
    assert_eq!(answer.votes, 7);
    read_in(&m.review, &answer.file);
    m.review.unblind_stage(&fulltext.id).unwrap();
    assert_eq!(resolve_like(&m.review, &fulltext.id, "Lernende"), 1);
    m.reached("fulltexts");
    m.review.close_stage(&fulltext.id).unwrap();
    m.reached("fulltext");

    // Die Oberfläche bildet die Schlüssel der Felder aus den Beschriftungen („land“ statt „country“). Der
    // Übungspartner findet seine Werte trotzdem.
    let mut starter = m.review.forms().unwrap().starters.first().cloned().expect("Formular der Vorlage");
    for field in &mut starter.fields {
        field.key = field.label.to_lowercase().replace('ö', "oe").replace('ß', "ss").replace([' ', '-'], "_");
    }
    assert!(
        starter.fields.iter().any(|f| f.key == "land") && starter.fields.iter().any(|f| f.key == "stichprobengroesse")
    );
    m.review.publish_form(&serde_json::to_value(starter).unwrap()).unwrap();
    m.reached("form");
    let charting = m.review.open_stage(&m.review.stage_defaults("charting").unwrap()).unwrap();
    let package = save_package(&m, &partner.actor_id, "paket-4.ortpkg");
    assert_eq!(chart_all(&m.review, &charting.id), 5);
    let answer = m.review.partner_answer(&m.files(), &package).unwrap();
    assert_eq!((answer.votes, answer.sources), (0, 5));
    read_in(&m.review, &answer.file);
    m.review.unblind_stage(&charting.id).unwrap();
    let theirs = |field: &str| -> Vec<serde_json::Value> {
        let mut out = Vec::new();
        for row in m.review.form_stage(&charting.id).unwrap().rows {
            let entry = m.review.form_entry(&charting.id, &row.record_id.to_string()).unwrap();
            let cells = entry.compared.expect("Abgleich").cells.into_iter().filter(|c| c.field == field);
            out.extend(cells.flat_map(|c| c.values).filter(|v| v.actor_id == partner.actor_id).map(|v| v.value));
        }
        out
    };
    let countries = theirs("land");
    assert_eq!(countries.len(), 5);
    assert!(
        countries.iter().all(|c| c.as_str().is_some_and(|c| c.len() > 2)),
        "Länder des Übungspartners: {countries:?}"
    );
    assert!(theirs("stichprobengroesse").iter().all(|n| n.as_i64().is_some_and(|n| n > 10)));
    // Was abweicht, klärt die Leitung Feld für Feld mit dem ersten genannten Wert.
    for row in m.review.form_stage(&charting.id).unwrap().rows {
        let record = row.record_id.to_string();
        let compared = m.review.form_entry(&charting.id, &record).unwrap().compared.expect("Abgleich");
        for cell in compared.cells.iter().filter(|c| c.status == "differs") {
            let value = cell.values[0].value.clone();
            m.review.record_form_consensus(&charting.id, &record, &cell.field, &value, "geklärt").unwrap();
        }
    }
    m.reached("form");
    m.review.close_stage(&charting.id).unwrap();
    m.reached("charting");
    assert!(m.review.note_lesson("report").unwrap());
    let view = m.view();
    assert_eq!((view.done, view.total, view.current), (23, 23, None));

    // Ein gewöhnliches Review: Kette und Bericht gehen auf.
    assert!(m.review.verify_chain().unwrap().ok);
    let report = m.review.report().unwrap();
    assert_eq!(report.problems, Vec::<String>::new());
    assert_eq!(report.flow.included, Some(5));
    // Der Übungspartner hinterlässt im Log nur, was ein Mitglied hinterlässt.
    let own = serde_json::to_string(&export_return(&m.review).unwrap()).unwrap();
    for trace in ["\"lesson\"", "\"noted\"", "package_pilot", "identitaet"] {
        assert!(!own.contains(trace), "die Rückgabe enthält „{trace}“");
    }
}

#[test]
fn an_invited_member_gets_the_tutorial_with_the_leads_package() {
    let m = start("scoping", "lead", "de");
    assert!(!m.view().partner, "mit einer echten zweiten Person gibt es keinen Übungspartner");
    assert!(!files_in(&m.folder).iter().any(|name| name.ends_with(".ortid")));
    assert!(!learn::partner_folder(&m.files(), &m.id).exists());
    let lead_text = m.view().steps.iter().find(|s| s.id == "member").unwrap().text.join(" ");
    assert!(lead_text.contains("schickt sie dir") && !lead_text.contains("uebungspartner"));

    // Die zweite Person kommt früh dazu: Ihr erstes Paket hat noch keine Einträge.
    let guest = person("Gast");
    m.review.set_member(&guest.public(), "reviewer").unwrap();
    let dir = TempDir::new().unwrap();
    let guest_files = dir.path().join("uebungen");
    let package = export_package(&m.review, &guest.actor_id).unwrap();
    let (theirs, _) = create_from_package(&dir.path().join("gast.ortreview"), guest.clone(), &package).unwrap();
    assert!(!theirs.adopt_lesson(&guest_files).unwrap(), "ohne Einträge ist es noch kein Übungsreview");
    assert!(theirs.lesson().unwrap().is_none());

    prepare_scoping(&m);
    decide_duplicate(&m);
    let pilot = m.review.open_stage(&m.review.stage_defaults("pilot_title_abstract").unwrap()).unwrap();
    merge(&theirs, &export_package(&m.review, &guest.actor_id).unwrap()).unwrap();
    assert!(theirs.adopt_lesson(&guest_files).unwrap(), "mit den Einträgen des Moduls beginnt es");
    assert!(!theirs.adopt_lesson(&guest_files).unwrap(), "und nur einmal");
    assert!(!m.review.adopt_lesson(&m.files()).unwrap(), "bei der Leitung ändert sich nichts");
    assert_eq!(theirs.list_item().unwrap().lesson.as_deref(), Some("scoping"));
    let folder = learn::folder(&guest_files, &m.id);
    assert_eq!(files_in(&folder), ["volltexte"]);
    assert_eq!(files_in(&folder.join("volltexte")).len(), 24);

    let view = || theirs.lesson_view(&guest_files).unwrap().expect("Übungsreview des Mitglieds");
    let done = || view().steps.iter().filter(|s| s.done).map(|s| s.id).collect::<Vec<_>>();
    let first = view();
    assert_eq!((first.variant.as_str(), first.total, first.current), ("member", 12, Some("m_vote_pilot")));
    assert!(first.criteria_draft.is_none() && !first.partner && !first.complete);
    assert!(first.steps.iter().all(|s| !s.title.is_empty() && !s.text.is_empty()));
    let chapters: Vec<&str> = first.chapters.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(chapters, ["team", "pilot", "screening", "deep"], "ohne das Kapitel, in dem das Mitglied nichts tut");

    // Pilot: abstimmen, Rückmeldung, neues Paket nach dem Entblinden, Vergleich mit der Referenz.
    vote_by_reference(&theirs, &pilot.id, false);
    assert_eq!(done(), ["m_join", "m_vote_pilot"]);
    assert!(theirs.note_lesson("return").unwrap());
    assert!(!theirs.note_lesson("return").unwrap(), "die nächste Rückmeldung zählt erst nach der nächsten Stufe");
    merge(&m.review, &export_return(&theirs).unwrap()).unwrap();
    vote_by_reference(&m.review, &pilot.id, false);
    assert_eq!(m.view().current, Some("package_pilot"), "bei der Leitung wartet nur noch das Paket");
    m.review.unblind_stage(&pilot.id).unwrap();
    assert_eq!(done(), ["m_join", "m_vote_pilot", "m_return_pilot"]);
    merge(&theirs, &export_package(&m.review, &guest.actor_id).unwrap()).unwrap();
    assert_eq!(done(), ["m_join", "m_vote_pilot", "m_return_pilot", "m_unblind_pilot"]);
    assert!(theirs.note_lesson("feedback").unwrap());
    let feedback = theirs.lesson_feedback(&pilot.id).unwrap();
    assert_eq!((feedback.rows.len(), feedback.agree), (12, 12), "nur die eigenen Stimmen, auch entblindet");

    // Titel/Abstract bis zur geschlossenen Stufe: Damit ist der Kern geschafft.
    m.review.close_stage(&pilot.id).unwrap();
    let screening = m.review.open_stage(&m.review.stage_defaults("title_abstract").unwrap()).unwrap();
    merge(&theirs, &export_package(&m.review, &guest.actor_id).unwrap()).unwrap();
    vote_by_reference(&theirs, &screening.id, false);
    assert!(theirs.note_lesson("return").unwrap());
    merge(&m.review, &export_return(&theirs).unwrap()).unwrap();
    vote_by_reference(&m.review, &screening.id, false);
    m.review.unblind_stage(&screening.id).unwrap();
    assert_eq!(m.review.conflicts(&screening.id).unwrap().len(), 0, "beide entscheiden nach der Referenz");
    m.review.close_stage(&screening.id).unwrap();
    assert!(!view().complete);
    merge(&theirs, &export_package(&m.review, &guest.actor_id).unwrap()).unwrap();
    let after = view();
    assert!(after.complete);
    assert_eq!(after.current, Some("m_fulltexts"));

    // Vertiefung: Die Volltexte des Mitglieds sind dieselben Dateien; die Prüfsumme der Leitung passt.
    m.review.set_fulltext_folder(Some(&m.folder.join("volltexte"))).unwrap();
    let assign: Vec<Assign> = m
        .review
        .fulltext_suggestions()
        .unwrap()
        .into_iter()
        .map(|s| Assign { record_id: s.record_id, path: s.path })
        .collect();
    assert_eq!(assign.len(), 7);
    m.review.assign_fulltexts(&assign).unwrap();
    merge(&theirs, &export_package(&m.review, &guest.actor_id).unwrap()).unwrap();
    theirs.set_fulltext_folder(Some(&folder.join("volltexte"))).unwrap();
    assert_eq!(view().current, Some("m_fulltext"));
    let read = theirs.read_fulltext(&assign[0].record_id, None).unwrap();
    assert!(read.starts_with(b"%PDF"), "die eigene Kopie wird gelesen");

    // Nichts davon steht in der Rückmeldung, und beendet bleibt beendet.
    let own = serde_json::to_string(&export_return(&theirs).unwrap()).unwrap();
    for trace in ["\"lesson\"", "\"noted\"", "m_return_pilot", "member"] {
        assert!(!own.contains(trace), "die Rückmeldung enthält „{trace}“");
    }
    theirs.end_lesson().unwrap();
    merge(&theirs, &export_package(&m.review, &guest.actor_id).unwrap()).unwrap();
    assert!(!theirs.adopt_lesson(&guest_files).unwrap());
    assert!(theirs.lesson().unwrap().is_none() && theirs.list_item().unwrap().lesson.is_none());
}

#[test]
fn the_practice_partner_only_answers_a_package_of_his_own_practice_review() {
    let m = start("scoping", "alone", "de");
    let partner = read_identity_file(&std::fs::read_to_string(m.folder.join("uebungspartner.ortid")).unwrap()).unwrap();
    m.review.set_member(&partner, "reviewer").unwrap();
    let stranger = person("Fremde");
    m.review.set_member(&stranger.public(), "reviewer").unwrap();
    // Ein Paket für jemand anderen öffnet er nicht.
    let foreign = save_package(&m, &stranger.actor_id, "fremd.ortpkg");
    assert!(m.review.partner_answer(&m.files(), &foreign).is_err());
    assert!(m.review.partner_answer(&m.files(), &m.folder.join("gibt-es-nicht.ortpkg")).is_err());
    // Ohne Übungspartner (Modul allein, echte zweite Person) gibt es keine Antwort.
    let quick = start("quick", "alone", "de");
    assert!(quick.review.partner_answer(&quick.files(), &foreign).is_err());
    // Mit dem eigenen Paket antwortet er, auch wenn noch keine Stufe offen ist: Dann hat er nichts zu tun.
    let own = save_package(&m, &partner.actor_id, "eigen.ortpkg");
    let answer = m.review.partner_answer(&m.files(), &own).unwrap();
    assert_eq!((answer.votes, answer.sources), (0, 0));
    assert!(answer.file.exists());
}
