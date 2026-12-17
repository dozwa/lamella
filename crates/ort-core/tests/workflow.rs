//! Vorlagen, Stationen, Gates und Auswahlregeln. Alles läuft wie im echten Betrieb über Pakete und
//! Rückmeldungen.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{
    citavi_project, criteria, endnote_library, person, retrieve_fulltexts, search, send_package, send_return, wire,
    LibraryEntry, Team, SECOND_SOURCE,
};
use ort_core::error::Error;
use ort_core::event::sha256_hex;
use ort_core::exchange::{export_return, merge};
use ort_core::fulltext::Assign;
use ort_core::fulltext_files::FilesSpec;
use ort_core::highlights::NewHighlight;
use ort_core::projection::{Roles, Verify};
use ort_core::registration::RegistrationDraft;
use ort_core::report::{Level, Retrieval};
use ort_core::service::{
    AiScreeningMeta, ExtendSpec, ImportSource, OpenStage, PairDecision, RecordFilter, RuleChanges, StageView,
};
use ort_core::subsets::SubsetAssignment;
use ort_core::workflow::{
    builtin_template, GateCheck, Rule, RuleOverrides, StationChange, StationView, SubsetPlan, VerifyRule,
};
use ort_core::Review;
use serde_json::{json, Value};
use uuid::Uuid;

const JBI: Option<&str> = Some("jbi_scoping");

fn station(review: &Review, key: &str) -> StationView {
    review.station(key).unwrap()
}

fn states(review: &Review) -> BTreeMap<String, &'static str> {
    review.stations().unwrap().into_iter().map(|s| (s.key, s.state)).collect()
}

/// Öffnet die nächste Stufe einer Station mit den Vorgaben der Vorlage.
fn open(t: &Team, key: &str, change: impl FnOnce(&mut OpenStage)) -> StageView {
    let mut params = t.owner.stage_defaults(key).unwrap();
    change(&mut params);
    let stage = t.owner.open_stage(&params).unwrap();
    for member in [&t.r1, &t.r2] {
        send_package(&t.owner, member);
    }
    stage
}

/// Die Einträge der Stufe in der Reihenfolge, in der sie vorgelegt werden.
fn order(t: &Team, stage: &Uuid) -> Vec<String> {
    t.owner.export_csv(stage).map(|csv| csv.lines().skip(1).map(|l| l[..36].to_string()).collect()).unwrap()
}

/// Dieselbe Reihenfolge, gelesen aus der Liste; geht auch in einer verblindeten Stufe.
fn order_of(review: &Review, stage: &Uuid) -> Vec<String> {
    review.stage_records(stage, &RecordFilter::default()).unwrap().items.iter().map(|i| i.id.to_string()).collect()
}

fn vote(review: &Review, stage: &Uuid, record: &str, decision: &str) {
    review.cast_vote(stage, record, decision, None, &[], "").unwrap();
}

/// Beide Reviewer stimmen der Reihe nach ab; danach liegen alle Stimmen beim Owner.
fn vote_all(t: &Team, stage: &Uuid, r1: &[&str], r2: &[&str]) {
    for (reviewer, plan) in [(&t.r1, r1), (&t.r2, r2)] {
        for decision in plan {
            let record = reviewer.next_record(stage).unwrap().record.expect("noch ein Eintrag offen");
            vote(reviewer, stage, &record.id.to_string(), decision);
        }
        send_return(reviewer, &t.owner);
    }
}

fn jbi_team_with_protocol() -> Team {
    let t = Team::with_template(JBI);
    t.owner.publish_criteria(&criteria("")).unwrap();
    t.owner.publish_search(&search("MEDLINE", json!({}))).unwrap();
    t
}

#[test]
fn review_carries_its_template_in_the_log() {
    let t = Team::with_template(JBI);
    let detail = t.r1.detail().unwrap();
    assert!(detail.workflow.published);
    assert_eq!((detail.workflow.template_key.as_str(), detail.workflow.version), ("jbi_scoping", 1));
    assert_eq!(detail.workflow.terms["records"], "Einträge");
    assert_eq!(detail.workflow.stations.len(), 13);
    let created = &t.r1.events().unwrap()[0];
    assert_eq!(created.payload["review_type"], "scoping");
    // Alle Stationen der Vorlage kann die App bearbeiten.
    let available: Vec<&str> =
        detail.workflow.stations.iter().filter(|s| s.available).map(|s| s.key.as_str()).collect();
    assert_eq!(
        available,
        [
            "protocol",
            "search",
            "import",
            "pilot_title_abstract",
            "title_abstract",
            "fulltext_retrieval",
            "fulltext",
            "citation_search",
            "bundling",
            "charting_pilot",
            "charting",
            "retractions",
            "report"
        ]
    );
    assert!(Review::create_in_memory_with(person("x"), "X", Some("gibtsnicht")).is_err());
}

#[test]
fn protocol_gate_locks_the_pilot() {
    let t = Team::with_template(JBI);
    let s = states(&t.owner);
    assert_eq!((s["protocol"], s["import"], s["pilot_title_abstract"]), ("running", "done", "locked"));
    let protocol = station(&t.owner, "protocol");
    let checks: Vec<(&str, Option<bool>)> = protocol.checks.iter().map(|c| (c.check.as_str(), c.passed)).collect();
    assert_eq!(checks, [("criteria_published", Some(false)), ("min_writers", Some(true))]);
    assert_eq!(protocol.checks[1].detail, "3 vorhanden");

    let params = t.owner.stage_defaults("pilot_title_abstract").unwrap();
    let err = t.owner.open_stage(&params).unwrap_err();
    assert!(matches!(err, Error::Conflict(_)), "{err}");
    assert!(err.to_string().contains("Protokoll und Team"), "{err}");

    t.owner.publish_criteria(&criteria("")).unwrap();
    // Als Nächstes fehlt die Suche; sie lässt sich festhalten oder mit Begründung übersteuern.
    let s = states(&t.owner);
    assert_eq!((s["protocol"], s["search"], s["pilot_title_abstract"]), ("done", "open", "locked"));
    assert!(t.owner.open_stage(&params).unwrap_err().to_string().contains("„Suche“"));
    t.owner.publish_search(&search("MEDLINE", json!({}))).unwrap();
    let s = states(&t.owner);
    assert_eq!((s["search"], s["pilot_title_abstract"]), ("done", "open"));
    assert_eq!(station(&t.owner, "search").checks[0].detail, "1 Suche");
    // Ohne Station geht es in einem Review mit Vorlage nicht, und nicht jede Station hat Stufen.
    assert!(t.owner.open_stage(&OpenStage { name: "x".into(), ..params.clone() }).is_ok());
    let no_station = OpenStage { station: None, ..params.clone() };
    assert!(t.owner.open_stage(&no_station).unwrap_err().to_string().contains("Station"));
    let setup = OpenStage { station: Some("import".into()), ..params };
    assert!(matches!(t.owner.open_stage(&setup), Err(Error::Invalid(_))));
}

#[test]
fn pilot_below_75_percent_locks_title_abstract_and_a_new_round_opens_it() {
    let t = jbi_team_with_protocol();
    let pilot = open(&t, "pilot_title_abstract", |p| p.seed = Some(7));
    assert_eq!((pilot.station.as_deref(), pilot.round, pilot.n_records), (Some("pilot_title_abstract"), 1, 4));
    assert_eq!((pilot.decision_rule.as_str(), pilot.min_reviewers, pilot.blind), ("unanimous", 2, true));
    assert_eq!(states(&t.owner)["pilot_title_abstract"], "running");
    // Solange die Runde läuft, gibt es keine zweite.
    let again = t.owner.stage_defaults("pilot_title_abstract").unwrap();
    assert!(t.owner.open_stage(&again).unwrap_err().to_string().contains("noch eine Stufe offen"));

    // 2 von 4 gleich: 50 %. „Maybe“ zählt in der Vorlage als Include.
    vote_all(&t, &pilot.id, &["include", "include", "include", "include"], &["maybe", "exclude", "exclude", "include"]);
    assert!(matches!(t.owner.gate_preview(&pilot.id), Err(Error::Forbidden(_))), "verblindet kein Einblick");
    t.owner.unblind_stage(&pilot.id).unwrap();
    assert!(matches!(t.r1.gate_preview(&pilot.id), Err(Error::Forbidden(_))));
    let preview = t.owner.gate_preview(&pilot.id).unwrap().unwrap();
    let closed = t.owner.close_stage(&pilot.id).unwrap();
    let gate = closed.gate.unwrap();
    assert_eq!(gate, preview, "die Vorschau zeigt, was ins Log kommt");
    assert!(!gate.passed);
    let c = &gate.checks[0];
    assert_eq!((c.numerator, c.denominator, c.threshold_percent, c.percent_x100), (2, 4, Some(75), Some(5000)));

    let view = station(&t.owner, "pilot_title_abstract");
    assert_eq!(view.state, "open", "eine neue Runde ist möglich");
    assert_eq!(view.checks[0].passed, Some(false));
    assert_eq!(view.checks[0].detail, "50,0 % bei 4 doppelt bewerteten Einträgen");
    assert_eq!(states(&t.owner)["title_abstract"], "locked");
    let ta = t.owner.stage_defaults("title_abstract").unwrap();
    let err = t.owner.open_stage(&ta).unwrap_err();
    assert!(err.to_string().contains("Pilot Titel/Abstract"), "{err}");

    // Runde 2: 3 von 4 gleich, genau die Schwelle.
    let second = open(&t, "pilot_title_abstract", |_| {});
    assert_eq!((second.round, second.name.as_str()), (2, "Pilot Titel/Abstract (Runde 2)"));
    vote_all(&t, &second.id, &["include"; 4], &["include", "include", "exclude", "include"]);
    t.owner.unblind_stage(&second.id).unwrap();
    assert!(t.owner.close_stage(&second.id).unwrap().gate.unwrap().passed);
    let view = station(&t.owner, "pilot_title_abstract");
    assert_eq!((view.state, view.rounds.len()), ("done", 2));
    assert_eq!(view.rounds[0].gate.as_ref().map(|g| g.passed), Some(false), "Runden bleiben nebeneinander sichtbar");
    assert_eq!(states(&t.owner)["title_abstract"], "open");
    let main = t.owner.open_stage(&ta).unwrap();

    // Das Ergebnis des Gates kommt mit dem Paket bei allen an.
    send_package(&t.owner, &t.r1);
    assert_eq!(states(&t.r1)["pilot_title_abstract"], "done");
    assert_eq!(states(&t.r1)["title_abstract"], "running");
    assert!(t.r1.verify_chain().unwrap().ok);

    // Die Hauptrunde zeigt, was im Pilot entschieden wurde, und die eigenen Pilotstimmen lassen sich übernehmen.
    let sources = t.r1.carry_sources(&main.id).unwrap();
    let from_second = sources.iter().find(|s| s.stage_id == second.id).expect("Runde 2 des Pilots ist eine Quelle");
    assert_eq!(from_second.n_votes, 4);
    let pilot_records = order(&t, &second.id);
    let agreed = &pilot_records[0];
    let detail = t.r1.stage_record(&main.id, agreed).unwrap();
    let earlier = detail.earlier.iter().find(|e| e.stage_id == second.id).unwrap();
    assert_eq!((earlier.decision.as_str(), earlier.how.as_str()), ("include", "votes"));
    let report = t.r1.carry_votes(&main.id, &second.id, true).unwrap();
    assert_eq!(report.cast, 4);
    assert!(t.r1.carry_sources(&main.id).unwrap().iter().all(|s| s.stage_id != second.id), "nichts mehr offen");
    // Umgekehrt nicht: Ein Pilot übernimmt nichts aus der späteren Hauptrunde.
    assert!(matches!(t.r1.carry_votes(&second.id, &main.id, false), Err(Error::Invalid(_) | Error::Conflict(_))));
}

/// Die Leitung stellt das Gate des Piloten auf Cohens Kappa um: 75 % Übereinstimmung reichen dann
/// nicht mehr. Krippendorffs Alpha mit unterer Grenze rechnet mit festem Seed auf jedem Rechner gleich.
#[test]
fn pilot_gate_can_require_kappa_or_the_lower_bound_of_alpha() {
    let t = jbi_team_with_protocol();
    let rules = t.owner.rules().unwrap();
    let pilot_rules = rules.stations.iter().find(|s| s.key == "pilot_title_abstract").unwrap();
    assert_eq!(pilot_rules.agreement.as_ref().map(|g| g.metric()), Some("percent"));
    assert!(rules.stations.iter().find(|s| s.key == "title_abstract").unwrap().agreement.is_none());
    let overrides: BTreeMap<String, RuleOverrides> =
        rules.stations.iter().map(|s| (s.key.clone(), s.overrides.clone())).collect();
    let gate = |metric: &str, min: i64, bound: Option<&str>| GateCheck {
        check: "agreement_min".into(),
        metric: Some(metric.into()),
        min_x100: Some(min),
        bound: bound.map(Into::into),
        ..Default::default()
    };
    let set = |review: &Review, key: &str, g: GateCheck| {
        let agreements = BTreeMap::from([(key.to_string(), g)]);
        review.set_rules(&rules.defaults, &overrides, &agreements, "Protokoll 1.1: Kappa statt Prozent")
    };
    assert!(matches!(set(&t.r1, "pilot_title_abstract", gate("cohen", 80, None)), Err(Error::Forbidden(_))));
    assert!(matches!(set(&t.owner, "title_abstract", gate("cohen", 80, None)), Err(Error::Invalid(_))), "kein Gate");
    assert!(matches!(set(&t.owner, "pilot_title_abstract", gate("cohen", 0, None)), Err(Error::Invalid(_))));
    set(&t.owner, "pilot_title_abstract", gate("cohen", 80, None)).unwrap();
    assert_eq!(station(&t.owner, "pilot_title_abstract").checks[0].label, "Cohens Kappa mindestens 0,80");
    // Der Text der Vorlage nennt 75 %; dahinter steht, was jetzt gilt.
    let text = station(&t.owner, "pilot_title_abstract").description;
    assert!(text.ends_with("Inzwischen gilt: Gate: Cohens Kappa mindestens 0,80."), "{text}");
    assert!(!station(&t.owner, "title_abstract").description.contains("Inzwischen"), "unverändert");

    // 3 von 4 gleich wären 75 %, Kappa ist aber nur 0,50.
    let pilot = open(&t, "pilot_title_abstract", |_| {});
    // Die Stufenseite zeigt die Maßzahl des Gates zuerst.
    let shown = t.owner.summary(&pilot.id).unwrap().gate.unwrap();
    assert_eq!((shown.metric.as_str(), shown.requirement.as_str()), ("cohen", "Cohens Kappa mindestens 0,80"));
    vote_all(
        &t,
        &pilot.id,
        &["include", "include", "include", "exclude"],
        &["include", "include", "exclude", "exclude"],
    );
    t.owner.unblind_stage(&pilot.id).unwrap();
    let gate_result = t.owner.close_stage(&pilot.id).unwrap().gate.unwrap();
    let c = &gate_result.checks[0];
    assert!(!gate_result.passed);
    assert_eq!((c.metric.as_deref(), c.value_x10000, c.threshold_x10000), (Some("cohen"), Some(5000), Some(8000)));
    assert_eq!((c.numerator, c.denominator, c.threshold_percent), (3, 4, None));
    let view = station(&t.owner, "pilot_title_abstract");
    assert_eq!(view.checks[0].detail, "Cohens Kappa 0,50 bei 4 doppelt bewerteten Einträgen");
    assert_eq!(states(&t.owner)["title_abstract"], "locked");

    // Runde 2 mit Alpha und unterer Grenze: gleich gewertet, das Ergebnis lässt sich nachrechnen.
    set(&t.owner, "pilot_title_abstract", gate("alpha", 60, Some("lower"))).unwrap();
    assert!(station(&t.owner, "pilot_title_abstract").description.contains("kleine Stichprobe"));
    let second = open(&t, "pilot_title_abstract", |_| {});
    let plan = ["include", "exclude", "include", "include"];
    vote_all(&t, &second.id, &plan, &plan);
    t.owner.unblind_stage(&second.id).unwrap();
    let preview = t.owner.gate_preview(&second.id).unwrap().unwrap();
    assert_eq!(t.owner.gate_preview(&second.id).unwrap().unwrap(), preview, "fester Seed, gleiches Ergebnis");
    let c = &preview.checks[0];
    assert_eq!((c.bound.as_deref(), c.n_boot, c.seed), (Some("lower"), Some(1000), Some(20_240_101)));
    assert_eq!((c.value_x10000, c.ci_low_x10000), (Some(10_000), Some(10_000)));
    assert!(t.owner.close_stage(&second.id).unwrap().gate.unwrap().passed);
    let view = station(&t.owner, "pilot_title_abstract");
    assert_eq!(view.state, "done");
    assert_eq!(
        view.checks[0].detail,
        "Krippendorffs Alpha 1,00 bei 4 doppelt bewerteten Einträgen, untere Grenze 1,00"
    );

    // Der Methodentext nennt die verlangte Maßzahl; das Ergebnis kommt mit dem Paket bei allen an.
    let methods = t.owner.report().unwrap().methods;
    assert!(methods.contains("Krippendorffs Alpha mindestens 0,60 (untere Grenze des 95-%-Intervalls)"), "{methods}");
    assert!(
        methods.contains(
            "Erreicht: untere Grenze des 95-%-Intervalls 1,00 (Krippendorffs Alpha 1,00); das Gate war erfüllt."
        ),
        "{methods}"
    );
    send_package(&t.owner, &t.r1);
    assert_eq!(states(&t.r1)["title_abstract"], "open");
    assert!(t.r1.verify_chain().unwrap().ok);
}

/// Der Einrichtungsassistent: Stand der Schritte, Ablauf auf Basis der Vorlage anpassen und Teilmengen
/// vorplanen, die beim Öffnen einer Runde entstehen. Nach dem Start ist das Review nicht mehr in Einrichtung.
#[test]
fn setup_adjusts_the_workflow_and_plans_subsets_before_the_start() {
    // Ein frisches Review: Nur die Vorlage steht.
    let dir = tempfile::TempDir::new().unwrap();
    let fresh = Review::create_with(&dir.path().join("neu.sqlite"), person("solo"), "Neu", JBI).unwrap();
    let setup = fresh.setup().unwrap();
    let done = |view: &ort_core::setup::SetupView| -> BTreeMap<String, bool> {
        view.steps.iter().map(|s| (s.key.clone(), s.done)).collect()
    };
    assert!(setup.editable);
    let steps = done(&setup);
    assert!(steps["workflow"] && steps["rules"] && steps["subsets"]);
    assert!(!steps["team"] && !steps["criteria"] && !steps["search"] && !steps["forms"], "{steps:?}");
    assert_eq!(setup.steps.iter().find(|s| s.key == "team").unwrap().detail, "1 Person mit Stimme, mindestens 2 nötig");

    let t = jbi_team_with_protocol();
    let steps = done(&t.owner.setup().unwrap());
    assert!(steps["team"] && steps["criteria"] && steps["search"] && !steps["forms"], "{steps:?}");

    // Ablauf anpassen: Zitationssuche weglassen, Titel/Abstract umbenennen, Pilot mit Kappa.
    let kappa = GateCheck {
        check: "agreement_min".into(),
        metric: Some("cohen".into()),
        min_x100: Some(60),
        ..Default::default()
    };
    let change = |key: &str, keep: bool, label: &str, gate: Vec<GateCheck>| StationChange {
        key: key.into(),
        keep,
        label: label.into(),
        gate,
    };
    let stations = t.owner.setup().unwrap().stations;
    let gate_of = |key: &str| stations.iter().find(|s| s.key == key).unwrap().gate.clone();
    let changes = vec![
        change("citation_search", false, "Zitationssuche", gate_of("citation_search")),
        change("title_abstract", true, "Titel und Abstract", gate_of("title_abstract")),
        change("pilot_title_abstract", true, "Pilot Titel/Abstract", vec![kappa]),
    ];
    let note = "Einrichtung vor dem Start";
    assert!(matches!(t.r1.adjust_stations(&changes, note), Err(Error::Forbidden(_))));
    let broken = vec![change("title_abstract", false, "Titel/Abstract", gate_of("title_abstract"))];
    assert!(matches!(t.owner.adjust_stations(&broken, note), Err(Error::Invalid(_))), "Volltext braucht sie");
    let unnamed = vec![change("title_abstract", true, " ", gate_of("title_abstract"))];
    assert!(matches!(t.owner.adjust_stations(&unnamed, note), Err(Error::Invalid(_))));
    t.owner.adjust_stations(&changes, note).unwrap();
    assert!(matches!(t.owner.adjust_stations(&changes, note), Err(Error::Invalid(_))), "nichts geändert");
    let setup = t.owner.setup().unwrap();
    assert!(setup.stations.iter().all(|s| s.key != "citation_search"));
    assert_eq!(station(&t.owner, "title_abstract").label, "Titel und Abstract");
    assert_eq!(station(&t.owner, "pilot_title_abstract").checks[0].label, "Cohens Kappa mindestens 0,60");
    // Ein unverändert gelassener Name bleibt der aus dem Log, auch wenn die Oberfläche ihn übersetzt.
    ort_core::i18n::with("en", || {
        let shown = t.owner.setup().unwrap().stations.into_iter().find(|s| s.key == "fulltext").unwrap();
        assert_ne!(shown.label, "Volltext-Screening");
        let english = vec![change("fulltext", true, &shown.label, vec![])];
        t.owner.adjust_stations(&english, "no gate").unwrap();
    });
    let logged = t.owner.workflow().unwrap().template.station("fulltext").unwrap().clone();
    assert_eq!((logged.label.as_str(), logged.gate.len()), ("Volltext-Screening", 0));

    // Teilmengen vorplanen: nur die Leitung, nur sinnvolle Pläne, nur Personen mit Stimme.
    let (r1, r2) = (t.r1.me().actor_id, t.r2.me().actor_id);
    let plan = |rule: &str, n: i64, people: Vec<Uuid>| SubsetPlan { rule: rule.into(), n, seed: None, people };
    let good = plan("title", 2, vec![r1, r2, r1]);
    assert!(matches!(t.r1.plan_subsets("title_abstract", Some(&good), note), Err(Error::Forbidden(_))));
    for bad in [plan("title", 1, vec![]), plan("farbe", 2, vec![]), plan("title", 2, vec![t.viewer.me().actor_id])] {
        assert!(matches!(t.owner.plan_subsets("title_abstract", Some(&bad), note), Err(Error::Invalid(_))));
    }
    assert!(matches!(t.owner.plan_subsets("search", Some(&good), note), Err(Error::Invalid(_))), "keine Stufen");
    t.owner.plan_subsets("title_abstract", Some(&good), note).unwrap();
    let planned = station(&t.owner, "title_abstract").subsets.unwrap();
    assert_eq!(planned.people, [r1, r2], "doppelte Personen fallen weg");
    assert_eq!(done(&t.owner.setup().unwrap()).len(), 8, "mit dem Schritt für die Literaturverwaltung");

    // Der Pilot ist eine Stichprobe und bleibt ungeteilt, auch mit einer Vorgabe.
    t.owner.plan_subsets("pilot_title_abstract", Some(&plan("position", 2, vec![])), note).unwrap();
    let pilot = open(&t, "pilot_title_abstract", |_| {});
    assert!(t.owner.subsets(&pilot.id).unwrap().rule.is_none());
    assert!(!t.owner.setup().unwrap().editable, "eine Stufe ist offen");
    let drop_pilot = vec![change("pilot_title_abstract", false, "Pilot Titel/Abstract", vec![])];
    assert!(matches!(t.owner.adjust_stations(&drop_pilot, note), Err(Error::Conflict(_))));
    t.owner.unblind_stage(&pilot.id).unwrap();
    t.owner.close_stage(&pilot.id).unwrap();
    t.owner.override_gate("pilot_title_abstract", "Test").unwrap();

    // Titel/Abstract: Aufteilung und Personen entstehen mit der Runde, auch bei den anderen.
    let stage = open(&t, "title_abstract", |_| {});
    let view = t.owner.subsets(&stage.id).unwrap();
    assert_eq!((view.rule.as_deref(), view.subsets.len()), (Some("title"), 2));
    for subset in &view.subsets {
        let people: BTreeSet<Uuid> = subset.members.iter().map(|m| m.actor_id).collect();
        assert!(subset.assigned && people == BTreeSet::from([r1, r2]), "{people:?}");
    }
    assert_eq!(t.r1.subsets(&stage.id).unwrap().subsets.len(), 2);
    assert_eq!(t.r1.station("title_abstract").unwrap().subsets.map(|p| p.n), Some(2));
    assert!(t.r1.verify_chain().unwrap().ok);
}

#[test]
fn failed_gate_can_be_overridden_with_a_reason() {
    let t = jbi_team_with_protocol();
    let pilot = open(&t, "pilot_title_abstract", |_| {});
    // Niemand hat doppelt bewertet: nichts zu messen, Gate nicht erfüllt.
    assert!(matches!(t.owner.override_gate("pilot_title_abstract", "eilig"), Err(Error::Conflict(_))));
    assert!(matches!(t.owner.close_stage(&pilot.id), Err(Error::Conflict(_))), "verblindet schließt nichts");
    t.owner.unblind_stage(&pilot.id).unwrap();
    let gate = t.owner.close_stage(&pilot.id).unwrap().gate.unwrap();
    assert_eq!((gate.passed, gate.checks[0].denominator, gate.checks[0].percent_x100), (false, 0, None));
    assert_eq!(states(&t.owner)["title_abstract"], "locked");

    assert!(matches!(t.owner.override_gate("pilot_title_abstract", "  "), Err(Error::Invalid(_))));
    assert!(matches!(t.r1.override_gate("pilot_title_abstract", "Grund"), Err(Error::Forbidden(_))));
    assert!(matches!(t.owner.override_gate("report", "Grund"), Err(Error::Invalid(_))), "sperrt nichts");
    t.owner.override_gate("pilot_title_abstract", "Team hat sich mündlich abgestimmt").unwrap();
    let view = station(&t.owner, "pilot_title_abstract");
    assert_eq!(view.state, "done");
    assert_eq!(view.overridden.as_deref(), Some("Team hat sich mündlich abgestimmt"));
    assert!(matches!(t.owner.override_gate("pilot_title_abstract", "nochmal"), Err(Error::Conflict(_))));
    let ta = open(&t, "title_abstract", |_| {});
    assert_eq!(ta.n_records, 4);
    assert_eq!(station(&t.r2, "pilot_title_abstract").overridden.as_deref(), Some("Team hat sich mündlich abgestimmt"));

    // Eine neue Runde nach dem Übersteuern muss ihr Gate wieder selbst bestehen.
    let again = open(&t, "pilot_title_abstract", |_| {});
    t.owner.unblind_stage(&again.id).unwrap();
    t.owner.close_stage(&again.id).unwrap();
    assert_eq!(station(&t.owner, "pilot_title_abstract").state, "open");
}

#[test]
fn title_abstract_gate_needs_all_decided_and_no_conflicts() {
    let t = jbi_team_with_protocol();
    t.owner.override_gate("pilot_title_abstract", "Pilot entfällt, eingespieltes Team").unwrap();
    let ta = open(&t, "title_abstract", |_| {});
    vote_all(&t, &ta.id, &["include", "include", "exclude"], &["include", "exclude", "exclude", "include"]);
    t.owner.unblind_stage(&ta.id).unwrap();
    let gate = t.owner.gate_preview(&ta.id).unwrap().unwrap();
    let by: BTreeMap<&str, (bool, i64, i64)> =
        gate.checks.iter().map(|c| (c.check.as_str(), (c.passed, c.numerator, c.denominator))).collect();
    assert_eq!(by["all_decided"], (false, 2, 4), "ein Widerspruch, ein Eintrag mit nur einer Stimme");
    assert_eq!(by["no_open_conflicts"], (false, 1, 4));

    let records = order(&t, &ta.id);
    t.owner.record_consensus(&ta.id, &records[1], "include", "", None, &[], "").unwrap();
    vote(&t.r1, &ta.id, &records[3], "include");
    send_return(&t.r1, &t.owner);
    let closed = t.owner.close_stage(&ta.id).unwrap();
    assert!(closed.gate.unwrap().passed);
    assert_eq!(states(&t.owner)["title_abstract"], "done");

    // Die Volltext-Stufe nimmt die Eingeschlossenen der Station, ohne dass jemand die Stufe wählt.
    retrieve_fulltexts(&t);
    let fulltext = open(&t, "fulltext", |_| {});
    assert_eq!((fulltext.n_records, fulltext.scope.as_deref()), (3, Some("from_stage")));
}

#[test]
fn template_rules_that_are_fixed_cannot_be_changed() {
    let t = jbi_team_with_protocol();
    let mut params = t.owner.stage_defaults("pilot_title_abstract").unwrap();
    params.decision_rule = Some("liberal".into());
    let err = t.owner.open_stage(&params).unwrap_err();
    assert!(err.to_string().contains("legt die Auswahlregel"), "{err}");
    params.decision_rule = Some("würfeln".into());
    assert!(matches!(t.owner.open_stage(&params), Err(Error::Invalid(_))));
}

#[test]
fn liberal_rule_matches_hand_calculation() {
    let t = Team::with_template(Some("free"));
    let stage = open(&t, "screening", |p| {
        p.decision_rule = Some("liberal".into());
        p.min_reviewers = 2;
        p.blind = false;
    });
    let [a, b, c, d]: [String; 4] = order(&t, &stage.id).try_into().unwrap();
    for (record, decision) in [(&a, "include"), (&b, "exclude"), (&c, "exclude"), (&d, "include")] {
        vote(&t.r1, &stage.id, record, decision);
    }
    send_return(&t.r1, &t.owner);
    send_package(&t.owner, &t.r2);
    // r2 sieht die Stimmen von r1: Was schon eingeschlossen ist, braucht keine zweite Stimme.
    let next = t.r2.next_record(&stage.id).unwrap();
    assert_eq!(next.record.unwrap().id.to_string(), b);
    assert_eq!((next.progress.done, next.progress.total), (0, 2));
    vote(&t.r2, &stage.id, &b, "exclude");
    vote(&t.r2, &stage.id, &a, "exclude");
    assert!(t.r2.next_record(&stage.id).unwrap().record.is_some(), "c ist noch offen");
    send_return(&t.r2, &t.owner);

    let finals = t.owner.final_decisions(&stage.id).unwrap();
    let got = |r: &String| (finals[r].decision.as_deref(), finals[r].status);
    assert_eq!(got(&a), (Some("include"), "liberal"), "eine Einschluss-Stimme genügt, auch gegen einen Ausschluss");
    assert_eq!(got(&b), (Some("exclude"), "unanimous"), "zwei Ausschlüsse");
    assert_eq!(got(&c), (None, "pending"), "ein Ausschluss allein reicht nicht");
    assert_eq!(got(&d), (Some("include"), "liberal"));
    assert!(t.owner.conflicts(&stage.id).unwrap().is_empty());
}

#[test]
fn single_verified_rule_matches_hand_calculation() {
    let t = Team::with_template(Some("free"));
    let blind = OpenStage {
        decision_rule: Some("single_verified".into()),
        blind: true,
        ..t.owner.stage_defaults("screening").unwrap()
    };
    assert!(t.owner.open_stage(&blind).unwrap_err().to_string().contains("nicht verblindet"));

    let stage = open(&t, "screening", |p| p.decision_rule = Some("single_verified".into()));
    assert_eq!(
        stage.verify,
        Some(Verify { scope: "all".into(), percent: None, seed: None, records: vec![], origin: String::new() })
    );
    let [a, b, c, d]: [String; 4] = order(&t, &stage.id).try_into().unwrap();
    for (record, decision) in [(&a, "include"), (&b, "exclude"), (&c, "exclude"), (&d, "maybe")] {
        vote(&t.r1, &stage.id, record, decision);
    }
    send_return(&t.r1, &t.owner);
    let finals = t.owner.final_decisions(&stage.id).unwrap();
    assert_eq!((finals[&a].decision.as_deref(), finals[&a].status), (Some("include"), "single"));
    assert_eq!((finals[&b].decision.as_deref(), finals[&b].status), (None, "pending"), "Ausschluss wartet auf Prüfung");
    assert_eq!(finals[&d].decision.as_deref(), Some("maybe"));

    // Die zweite Person bekommt nur die Ausschlüsse vorgelegt.
    send_package(&t.owner, &t.r2);
    let next = t.r2.next_record(&stage.id).unwrap();
    assert_eq!((next.record.unwrap().id.to_string(), next.progress.total), (b.clone(), 2));
    // Die Liste sagt dasselbe, damit die Screening-Seite nach einer Stimme nicht zu Einschlüssen springt.
    let wanted: Vec<String> =
        t.r2.stage_records(&stage.id, &RecordFilter::default())
            .unwrap()
            .items
            .into_iter()
            .filter(|row| row.wants_my_vote)
            .map(|row| row.id.to_string())
            .collect();
    assert_eq!(wanted, vec![b.clone(), c.clone()]);
    // Der Filter „Für mich“ liefert genau diese; die Zahl passt zum Fortschritt.
    let todo = RecordFilter { decision: Some("todo".into()), ..RecordFilter::default() };
    let list = t.r2.stage_records(&stage.id, &todo).unwrap();
    assert_eq!(
        (list.total, list.items.iter().map(|r| r.id.to_string()).collect::<Vec<_>>()),
        (2, vec![b.clone(), c.clone()])
    );
    // Wer prüft, sieht den Ausschluss der ersten Person; bei einem Einschluss gibt es nichts zu prüfen.
    let checked = t.r2.stage_record(&stage.id, &b).unwrap().verifying.unwrap();
    assert_eq!((checked.name.as_str(), checked.decision.as_str()), ("r1", "exclude"));
    assert!(t.r2.stage_record(&stage.id, &a).unwrap().verifying.is_none());
    assert!(t.r1.stage_record(&stage.id, &b).unwrap().verifying.is_none(), "die eigene Stimme prüft niemand");
    vote(&t.r2, &stage.id, &b, "exclude");
    vote(&t.r2, &stage.id, &c, "include");
    assert!(t.r2.next_record(&stage.id).unwrap().record.is_none());
    send_return(&t.r2, &t.owner);
    let finals = t.owner.final_decisions(&stage.id).unwrap();
    assert_eq!((finals[&b].decision.as_deref(), finals[&b].status), (Some("exclude"), "unanimous"));
    assert_eq!(finals[&c].status, "disagreement");
}

#[test]
fn verification_sample_can_be_recomputed_from_seed_and_id() {
    let t = Team::with_template(Some("free"));
    let stage = open(&t, "screening", |p| {
        p.decision_rule = Some("single_verified".into());
        p.verify = Some(Verify {
            scope: "sample".into(),
            percent: Some(50),
            seed: Some(11),
            records: vec![],
            origin: String::new(),
        });
    });
    let verify = stage.verify.clone().unwrap();
    // Nachrechnen ohne die App: SHA-256 über „Seed:ID“, erste acht Hex-Stellen, Rest bei Teilung durch 100.
    let by_hand = |record: &str| {
        let digest = sha256_hex(format!("11:{record}").as_bytes());
        u32::from_str_radix(&digest[..8], 16).unwrap() % 100 < 50
    };
    let records = order(&t, &stage.id);
    for record in &records {
        assert_eq!(verify.covers(record), by_hand(record));
        vote(&t.r1, &stage.id, record, "exclude");
    }
    send_return(&t.r1, &t.owner);
    let finals = t.owner.final_decisions(&stage.id).unwrap();
    for record in &records {
        let expected = if by_hand(record) { (None, "pending") } else { (Some("exclude"), "single") };
        assert_eq!((finals[record].decision.as_deref(), finals[record].status), expected);
    }
    let hits = (0..2000).filter(|_| verify.covers(&Uuid::new_v4().to_string())).count();
    assert!((850..1150).contains(&hits), "etwa die Hälfte, gezählt {hits}");

    // Ohne Seed würfelt die App einen und schreibt ihn in die Stufe; ohne Anteil geht es nicht.
    let mut params = t.owner.stage_defaults("screening").unwrap();
    params.decision_rule = Some("single_verified".into());
    params.verify =
        Some(Verify { scope: "sample".into(), percent: Some(20), seed: None, records: vec![], origin: String::new() });
    assert!(t.owner.open_stage(&params).unwrap().verify.unwrap().seed.is_some());
    params.verify =
        Some(Verify { scope: "sample".into(), percent: None, seed: None, records: vec![], origin: String::new() });
    assert!(matches!(t.owner.open_stage(&params), Err(Error::Invalid(_))));
}

#[test]
fn a_sample_and_a_verification_set_can_be_given_as_a_list() {
    let t = Team::with_template(Some("free"));
    let ids: Vec<Uuid> = t.owner.records(None, false).unwrap().iter().map(|r| r.id).collect();
    // Ein anderswo gezogener Pilot: genau diese Einträge, doppelte Angaben zählen einmal.
    let pilot = open(&t, "screening", |p| {
        p.name = "Pilot".into();
        p.scope = "list".into();
        p.record_ids = vec![ids[2], ids[0], ids[2]];
        p.list_origin = "mit sample.py, Seed 20261111".into();
    });
    assert_eq!((pilot.scope.as_deref(), pilot.n_records, pilot.seed), (Some("list"), 2, None));
    let listed: BTreeSet<String> = order(&t, &pilot.id).into_iter().collect();
    assert_eq!(listed, [ids[0], ids[2]].iter().map(|i| i.to_string()).collect());
    let mut params = t.owner.stage_defaults("screening").unwrap();
    params.scope = "list".into();
    params.record_ids = vec![Uuid::new_v4()];
    assert!(matches!(t.owner.open_stage(&params), Err(Error::Invalid(_))), "unbekannter Eintrag");
    params.record_ids = vec![];
    assert!(matches!(t.owner.open_stage(&params), Err(Error::Invalid(_))), "leere Liste");

    // Prüfmenge als Liste: Die zweite Person bewertet jeden Eintrag der Liste, gleich wie die erste
    // entschieden hat; außerhalb der Liste gilt die erste Stimme.
    let stage = open(&t, "screening", |p| {
        p.decision_rule = Some("single_verified".into());
        p.blind = false;
        p.verify = Some(Verify {
            scope: "list".into(),
            percent: None,
            seed: None,
            records: vec![ids[0].to_string()],
            origin: " mit der Stichprobenfunktion von Rayyan, ohne Seed ".into(),
        });
    });
    let (a, b) = (ids[0].to_string(), ids[1].to_string());
    for record in order(&t, &stage.id) {
        vote(&t.r1, &stage.id, &record, if record == a { "include" } else { "exclude" });
    }
    send_return(&t.r1, &t.owner);
    send_package(&t.owner, &t.r2);
    let finals = t.owner.final_decisions(&stage.id).unwrap();
    assert_eq!(finals[&a].status, "pending", "auch ein Einschluss der Liste braucht die zweite Stimme");
    assert_eq!((finals[&b].decision.as_deref(), finals[&b].status), (Some("exclude"), "single"));
    assert_eq!(t.r2.next_record(&stage.id).unwrap().record.map(|r| r.id.to_string()), Some(a.clone()));
    assert_eq!(t.r2.stage_record(&stage.id, &a).unwrap().verifying.unwrap().decision, "include");
    let mut params = t.owner.stage_defaults("screening").unwrap();
    params.decision_rule = Some("single_verified".into());
    params.blind = false;
    params.verify =
        Some(Verify { scope: "list".into(), percent: None, seed: None, records: vec![], origin: String::new() });
    assert!(matches!(t.owner.open_stage(&params), Err(Error::Invalid(_))), "leere Prüfmenge");
    // Aus Versehen auch außerhalb der Prüfmenge bewertet: Die Stimme gilt und wird benannt.
    vote(&t.r2, &stage.id, &b, "exclude");
    send_return(&t.r2, &t.owner);
    let methods = t.owner.report().unwrap().methods;
    assert!(
        methods.contains("eine zweite Person bewertete eine vorgegebene Stichprobe (1 Eintrag; mit der Stichprobenfunktion von Rayyan, ohne Seed) ebenfalls"),
        "{methods}"
    );
    assert!(methods.contains("Außerhalb der Prüfmenge liegen weitere zweite Stimmen vor (1 Eintrag)"), "{methods}");
    assert!(methods.contains("vorgegebene Stichprobe (2 Einträge; mit sample.py, Seed 20261111)"), "{methods}");
}

#[test]
fn decisions_from_another_program_become_own_votes() {
    let t = Team::with_template(Some("free"));
    t.owner.publish_criteria(&criteria("")).unwrap();
    let stage = open(&t, "screening", |p| p.blind = false);
    let records = t.owner.records(None, false).unwrap();
    let (a, b) = (&records[0], &records[1]);
    let quote = |v: &str| format!("\"{}\"", v.replace('"', "\"\""));
    // Wie die Dateien aus Rayyan: eine Zeile je Entscheidung, Pilot und Hauptstufe gemischt.
    let csv = format!(
        "title,year,stage,decision,exclusion_reason,note,decided_on\n\
         {ta},{ya},pilot,include,,,2026-11-12\n\
         {ta},{ya},ta,exclude,E1;E2,\"zu breit, kein Bezug\",2026-11-14\n\
         {tb},{yb},ta,Included,,,2026-11-15\n\
         Gibt es nicht im Review,2020,ta,exclude,,,2026-11-15\n\
         {tb},{yb},ta,exclude,E9,,2026-11-16\n",
        ta = quote(&a.title),
        ya = a.year.unwrap_or_default(),
        tb = quote(&b.title),
        yb = b.year.unwrap_or_default(),
    );
    let first = t.r1.import_votes(&stage.id, "rayyan_R1.csv", &csv, None, false).unwrap();
    assert_eq!(first.filter_values, ["pilot", "ta"]);
    assert_eq!(first.cast, 0, "erst wählen, welche Zeilen gelten");
    assert!(matches!(t.r1.import_votes(&stage.id, "rayyan_R1.csv", &csv, None, true), Err(Error::Invalid(_))));

    let preview = t.r1.import_votes(&stage.id, "rayyan_R1.csv", &csv, Some("ta"), false).unwrap();
    assert_eq!((preview.cast, preview.unmatched.len(), preview.invalid.len()), (2, 1, 1), "{preview:?}");
    assert!(t.r1.my_stage_votes(&stage.id).unwrap().is_empty(), "die Vorschau schreibt nichts");
    let done = t.r1.import_votes(&stage.id, "rayyan_R1.csv", &csv, Some("ta"), true).unwrap();
    assert!(done.applied);
    let mine = t.r1.my_stage_votes(&stage.id).unwrap();
    assert_eq!((mine[&a.id.to_string()].as_str(), mine[&b.id.to_string()].as_str()), ("exclude", "include"));
    let again = t.r1.import_votes(&stage.id, "rayyan_R1.csv", &csv, Some("ta"), true).unwrap();
    assert_eq!((again.cast, again.revised, again.unchanged), (0, 0, 2), "zweimal einlesen ändert nichts");

    // Die Stimmen gehören der Person, die sie eingelesen hat, und kommen wie jede Stimme an.
    send_return(&t.r1, &t.owner);
    let export: Value = serde_json::from_str(&t.owner.stage_file(&stage.id, "json").unwrap()).unwrap();
    let row = export["records"].as_array().unwrap().iter().find(|r| r["record_id"] == a.id.to_string()).unwrap();
    let vote = &row["votes"].as_array().unwrap()[0];
    assert_eq!((vote["decided_on"].as_str(), vote["primary_reason"].as_str()), (Some("2026-11-14"), Some("E1")));
    assert_eq!(vote["note"], "zu breit, kein Bezug");
    let methods = t.owner.report().unwrap().methods;
    assert!(
        methods.contains("aus Dateien anderer Programme übernommen (entschieden vom 2026-11-14 bis 2026-11-15)"),
        "{methods}"
    );
}

#[test]
fn an_ai_screening_from_outside_only_adds_records_for_a_second_person() {
    let t = Team::with_template(Some("free"));
    t.owner.publish_criteria(&criteria("")).unwrap();
    let ids: Vec<Uuid> = t.owner.records(None, false).unwrap().iter().map(|r| r.id).collect();
    let stage = open(&t, "screening", |p| {
        p.decision_rule = Some("single_verified".into());
        p.blind = false;
        p.verify = Some(Verify {
            scope: "list".into(),
            percent: None,
            seed: None,
            records: vec![ids[2].to_string()],
            origin: String::new(),
        });
    });
    let (a, b) = (ids[0].to_string(), ids[1].to_string());
    for record in order(&t, &stage.id) {
        vote(&t.r1, &stage.id, &record, if record == a || record == b { "exclude" } else { "include" });
    }
    send_return(&t.r1, &t.owner);
    assert_eq!(t.owner.final_decisions(&stage.id).unwrap()[&a].status, "single");

    // Drei Läufe je Eintrag, wie sie ein eigenes Skript schreibt; dazu eine Zeile ohne Treffer.
    let csv = format!(
        "record_id,run,overall\n{a},1,include\n{a},2,exclude\n{a},3,exclude\n{b},1,exclude\n{b},2,exclude\n{b},3,exclude\nunbekannt,1,include\n"
    );
    let meta = |rule: &str| AiScreeningMeta {
        model: "Qwen3.8-27B".into(),
        prompt: "v0.4".into(),
        rule: rule.into(),
        note: String::new(),
    };
    assert!(matches!(
        t.r1.import_ai_screening(&stage.id, "llm.csv", &csv, &meta("any"), false),
        Err(Error::Forbidden(_))
    ));
    let strict = t.owner.import_ai_screening(&stage.id, "llm.csv", &csv, &meta("majority"), false).unwrap();
    assert_eq!((strict.n_records, strict.n_include, strict.runs), (2, 0, 3));
    let preview = t.owner.import_ai_screening(&stage.id, "llm.csv", &csv, &meta("any"), false).unwrap();
    assert_eq!((preview.n_include, preview.n_flagged, preview.unmatched.len()), (1, 1, 1));
    assert!(t.owner.stage_detail(&stage.id).unwrap().ai_screenings.is_empty(), "die Vorschau schreibt nichts");
    t.owner.import_ai_screening(&stage.id, "llm.csv", &csv, &meta("any"), true).unwrap();

    // Der Ausschluss, den die KI einschließt, braucht jetzt eine zweite Stimme; sonst ändert sich nichts.
    let finals = t.owner.final_decisions(&stage.id).unwrap();
    assert_eq!((finals[&a].status, finals[&b].status), ("pending", "single"));
    let view = &t.owner.stage_detail(&stage.id).unwrap().ai_screenings[0];
    assert_eq!((view.n_records, view.n_include, view.n_flagged, view.rule.as_str()), (2, 1, 1, "any"));
    send_package(&t.owner, &t.r2);
    let offered: Vec<String> = std::iter::from_fn(|| {
        let next = t.r2.next_record(&stage.id).unwrap().record?;
        vote(&t.r2, &stage.id, &next.id.to_string(), "include");
        Some(next.id.to_string())
    })
    .collect();
    assert!(offered.contains(&a) && offered.contains(&ids[2].to_string()) && !offered.contains(&b), "{offered:?}");
    // Erst wer selbst abgestimmt hat oder prüft, sieht das Ergebnis der KI.
    assert_eq!(t.r2.stage_record(&stage.id, &a).unwrap().ai_screening[0].decision, "include");
    assert!(t.r2.stage_record(&stage.id, &b).unwrap().ai_screening.is_empty());
    assert_eq!(t.r1.stage_record(&stage.id, &a).unwrap().ai_screening.len(), 0, "r1 hat das Paket noch nicht");
    send_return(&t.r2, &t.owner);
    assert_eq!(t.owner.final_decisions(&stage.id).unwrap()[&a].status, "disagreement");
    // Erst die Klärung macht den Eintrag zum Einschluss; dann zählt er als über die KI hinzugekommen.
    t.owner.record_consensus(&stage.id, &a, "include", "", None, &[], "").unwrap();
    let report = t.owner.report().unwrap();
    assert_eq!((report.flow.levels[0].ai_added, report.flow.ai_only), (1, 1));
    assert!(report.svg.contains("eingeschlossen über das KI-Screening: 1"), "{}", report.svg);
    let members = t.owner.members().unwrap();
    assert_eq!(members.len(), 4, "die KI ist kein Mitglied");
    let methods = t.owner.report().unwrap().methods;
    assert!(
        methods.contains("Zusätzlich bewertete ein Sprachmodell außerhalb der App (Qwen3.8-27B, Prompt v0.4)"),
        "{methods}"
    );
    assert!(methods.contains("Zu 1 der von ihm eingeschlossenen"), "{methods}");
    assert!(methods.contains("Nur über das Sprachmodell kamen 1 Eintrag zu einer zweiten Stimme; zu 1 liegt sie vor, 1 davon schloss die zweite Person ein."), "{methods}");
    assert!(methods.contains("schloss es 1 von "), "{methods}");
    assert!(methods.contains("Nur über das Sprachmodell kamen davon 1 hinzu."), "{methods}");
}

/// Was-wäre-wenn der Auswahlregeln (#10): aus den Einzelstimmen, nie aus einer verblindeten Stufe.
#[test]
fn sensitivity_shows_what_other_rules_would_have_decided() {
    let t = Team::with_template(Some("free"));
    let stage = open(&t, "screening", |p| {
        p.conflict_rule = Some("discussion_third".into());
        p.blind = true;
    });
    assert!(stage.blind_active);
    vote_all(
        &t,
        &stage.id,
        &["include", "include", "exclude", "exclude"],
        &["exclude", "include", "exclude", "include"],
    );
    // Verblindet gibt es nichts zu sehen.
    assert!(t.owner.report().unwrap().sensitivity.is_empty());
    assert!(matches!(t.owner.report_file("sensitivity"), Err(Error::Invalid(_))));
    assert!(!t.owner.report().unwrap().methods.contains("Sensitivität der Auswahlregel"));

    // Entblindet zählen nur entschiedene Einträge; die beiden Konflikte sind noch offen.
    t.owner.unblind_stage(&stage.id).unwrap();
    let records = order(&t, &stage.id);
    let open_conflicts = t.owner.report().unwrap().sensitivity;
    assert_eq!((open_conflicts[0].n_decided, open_conflicts[0].n_compared, open_conflicts[0].conflicts.n), (2, 2, 0));
    assert!(open_conflicts[0].scenarios.iter().all(|s| (s.to_include, s.to_exclude) == (0, 0)));

    // Ein Konflikt im Gespräch zum Einschluss, einer durch die dritte Person zum Ausschluss.
    send_package(&t.owner, &t.r1);
    t.r1.record_consensus(&stage.id, &records[0], "include", "", None, &[], "").unwrap();
    send_return(&t.r1, &t.owner);
    t.owner.record_consensus(&stage.id, &records[3], "exclude", "", None, &[], "").unwrap();

    let report = t.owner.report().unwrap();
    let s = &report.sensitivity[0];
    assert_eq!((s.n_decided, s.n_compared, s.n_included), (4, 4, 2));
    assert_eq!(s.rules, ["unanimous"]);
    let c = &s.conflicts;
    assert_eq!((c.n, c.to_include, c.to_exclude), (2, 1, 1));
    assert_eq!((c.discussion, c.third_person, c.lead, c.by_rule, c.overruled), (1, 1, 0, 0, 0));
    let scenario = |key: &str| {
        let x = s.scenarios.iter().find(|x| x.key == key).unwrap();
        (x.n_include, x.to_include, x.to_exclude, x.lost)
    };
    assert_eq!(scenario("liberal"), (3, 1, 0, 0));
    assert_eq!(scenario("strict"), (1, 0, 1, 1), "der geklärte Einschluss ginge verloren");
    assert_eq!(scenario("first"), (2, 0, 0, 0));
    assert_eq!(scenario("second"), (2, 1, 1, 1));
    let row = s.rows.iter().find(|r| r.record_id == records[0]).unwrap();
    assert_eq!((row.votes.join("|").as_str(), row.actual.as_str()), ("include|exclude", "include"));
    assert_eq!((row.method.as_deref(), row.changed()), (Some("discussion"), vec!["strict", "second"]));

    let csv = t.owner.report_file("sensitivity").unwrap().content;
    assert!(csv.starts_with("station,record_id,authors,year,title,votes,decision,decided_by,liberal,strict,first,second,changed_under,conflict\n"));
    assert_eq!(csv.lines().count(), 5);
    let line = csv.lines().find(|l| l.contains(&records[3])).unwrap();
    assert!(
        line.ends_with(",exclude|include,exclude,third_person,include,exclude,exclude,include,liberal|second,1"),
        "{line}"
    );
    for part in [
        "Sensitivität der Auswahlregel: Für 4 Einträge mit mindestens zwei Stimmen",
        "tatsächlich eingeschlossen wurden davon 2.",
        "Liberale Regel (ein Einschluss genügt): 1 zusätzlich eingeschlossen, 0 zusätzlich ausgeschlossen",
        "Alle müssen einschließen (jeder Konflikt ein Ausschluss): 0 zusätzlich eingeschlossen, 1 zusätzlich ausgeschlossen (davon am Ende des Reviews eingeschlossen: 1).",
        "Uneinig waren die Stimmen bei 2; entschieden wurde 1-mal für den Einschluss und 1-mal für den Ausschluss (Diskussion 1, dritte Person 1, Leitung 0, Regel der Stufe 0).",
        "eine Schätzung übersehener Einträge lässt sich daraus nicht ableiten",
    ] {
        assert!(report.methods.contains(part), "{part} fehlt in:\n{}", report.methods);
    }
}

#[test]
fn discussion_first_then_a_third_person_is_counted_apart() {
    let t = Team::with_template(Some("free"));
    let stage = open(&t, "screening", |p| {
        p.conflict_rule = Some("discussion_third".into());
        p.blind = false;
    });
    let records = order(&t, &stage.id);
    for record in &records[..2] {
        vote(&t.r1, &stage.id, record, "include");
        vote(&t.r2, &stage.id, record, "exclude");
    }
    send_return(&t.r1, &t.owner);
    send_return(&t.r2, &t.owner);
    send_package(&t.owner, &t.r1);
    // r1 hat abgestimmt: ein Gespräch. Die Leitung hat nicht abgestimmt: dritte Person.
    t.r1.record_consensus(&stage.id, &records[0], "include", "", None, &[], "").unwrap();
    send_return(&t.r1, &t.owner);
    t.owner.record_consensus(&stage.id, &records[1], "exclude", "", None, &[], "").unwrap();
    let methods = t.owner.report().unwrap().methods;
    assert!(methods.contains("ohne Einigung entschied eine dritte Person"), "{methods}");
    assert!(methods.contains("Davon im Gespräch: 1, durch eine dritte Person: 1."), "{methods}");

    // Die Leitung entscheidet einen Eintrag direkt, auch ohne Konflikt, nur mit Begründung.
    let open_record = &records[2];
    assert!(matches!(
        t.owner.record_consensus(&stage.id, open_record, "include", "lead", None, &[], " "),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        t.r1.record_consensus(&stage.id, open_record, "include", "lead", None, &[], "Grund"),
        Err(Error::Forbidden(_))
    ));
    t.owner.record_consensus(&stage.id, open_record, "include", "lead", None, &[], "eindeutig im Volltext").unwrap();
    assert_eq!(t.owner.final_decisions(&stage.id).unwrap()[open_record].decision.as_deref(), Some("include"));
    let methods = t.owner.report().unwrap().methods;
    assert!(methods.contains("Über 1 davon entschied die Leitung direkt, jeweils mit Begründung."), "{methods}");
    assert!(methods.contains("Davon im Gespräch: 1, durch eine dritte Person: 1."), "{methods}");
}

#[test]
fn the_verification_set_can_be_extended_with_a_freely_defined_set() {
    let t = Team::with_template(Some("free"));
    let ids: Vec<Uuid> = t.owner.records(None, false).unwrap().iter().map(|r| r.id).collect();
    let stage = open(&t, "screening", |p| {
        p.decision_rule = Some("single_verified".into());
        p.blind = false;
        p.verify = Some(Verify {
            scope: "list".into(),
            percent: None,
            seed: None,
            records: vec![ids[0].to_string()],
            origin: String::new(),
        });
    });
    let all = order(&t, &stage.id);
    for (i, record) in all.iter().enumerate() {
        vote(&t.r1, &stage.id, record, if i % 2 == 0 { "exclude" } else { "include" });
    }
    send_return(&t.r1, &t.owner);
    let excluded_outside: Vec<&String> =
        all.iter().enumerate().filter(|(i, r)| i % 2 == 0 && **r != ids[0].to_string()).map(|(_, r)| r).collect();

    // Zufällig einen der Ausschlüsse außerhalb der Prüfmenge, mit festem Seed.
    let spec = ExtendSpec {
        source: "random".into(),
        decision: Some("exclude".into()),
        count: Some(1),
        seed: Some(5),
        note: "Abweichung in der Stichprobe führte zum Einschluss".into(),
        ..Default::default()
    };
    assert!(matches!(t.r1.extend_verification(&stage.id, &spec, false), Err(Error::Forbidden(_))));
    let preview = t.owner.extend_verification(&stage.id, &spec, false).unwrap();
    assert_eq!((preview.n_pool, preview.n_records, preview.seed), (excluded_outside.len(), 1, Some(5)));
    assert!(t.owner.stage_detail(&stage.id).unwrap().extensions.is_empty(), "die Vorschau schreibt nichts");
    t.owner.extend_verification(&stage.id, &spec, true).unwrap();
    let detail = t.owner.stage_detail(&stage.id).unwrap();
    assert_eq!((detail.extensions.len(), detail.extensions[0].n_records), (1, 1));
    let picked = t
        .owner
        .final_decisions(&stage.id)
        .unwrap()
        .into_iter()
        .filter(|(r, d)| d.status == "pending" && *r != ids[0].to_string())
        .map(|(r, _)| r)
        .collect::<Vec<_>>();
    assert_eq!(picked.len(), 1);
    assert!(excluded_outside.contains(&&picked[0]));

    // Eine Liste: was schon zur Prüfmenge gehört, wird übersprungen. Alle Einschlüsse dazu.
    let list = ExtendSpec { source: "list".into(), record_ids: vec![ids[0]], ..Default::default() };
    let preview = t.owner.extend_verification(&stage.id, &list, false).unwrap();
    assert_eq!((preview.n_records, preview.n_skipped), (0, 1));
    assert!(matches!(t.owner.extend_verification(&stage.id, &list, true), Err(Error::Invalid(_))));
    let includes = ExtendSpec { source: "all".into(), decision: Some("include".into()), ..Default::default() };
    t.owner.extend_verification(&stage.id, &includes, true).unwrap();
    send_package(&t.owner, &t.r2);
    let mut offered = 0;
    while let Some(next) = t.r2.next_record(&stage.id).unwrap().record {
        vote(&t.r2, &stage.id, &next.id.to_string(), "include");
        offered += 1;
    }
    // Liste beim Öffnen, die zufällige Erweiterung und alle Einschlüsse, jeder Eintrag einmal.
    let mut expected: BTreeSet<String> =
        all.iter().enumerate().filter(|(i, _)| i % 2 == 1).map(|(_, r)| r.clone()).collect();
    expected.insert(ids[0].to_string());
    expected.insert(picked[0].clone());
    assert_eq!(offered, expected.len());
    send_return(&t.r2, &t.owner);
    let methods = t.owner.report().unwrap().methods;
    assert!(
        methods.contains("Die Prüfmenge wurde um 1 Eintrag erweitert (zufällig 1 aus den noch nicht geprüften Einträgen mit Ausschluss durch die erste Stimme, Seed 5; Abweichung in der Stichprobe führte zum Einschluss); zweite Stimmen liegen zu 1 davon vor."),
        "{methods}"
    );
    assert!(
        methods.contains("(alle noch nicht geprüften Einträge mit Einschluss durch die erste Stimme)"),
        "{methods}"
    );
    assert!(!methods.contains("Außerhalb der Prüfmenge"), "{methods}");

    // Zurücknehmen: Die Stimmen bleiben, die Erweiterung ist weg.
    let first = t.owner.stage_detail(&stage.id).unwrap().extensions[0].id;
    t.owner.withdraw_extension(&stage.id, &first).unwrap();
    assert_eq!(t.owner.stage_detail(&stage.id).unwrap().extensions.len(), 1);
}

#[test]
fn consensus_rules_are_set_for_the_project_and_per_station() {
    let t = Team::with_template(Some("jbi_scoping"));
    let view = t.owner.rules().unwrap();
    assert!(view.published);
    assert!(view.stations.iter().any(|s| s.key == "title_abstract"));
    assert!(view.stations.iter().all(|s| s.kind == "screening" || s.kind == "form"));

    // Projekt: Klärung im Gespräch, sonst dritte Person, in Runden nicht änderbar. Titel/Abstract:
    // eine Stimme mit Prüfung, in Runden änderbar.
    let mut defaults = view.defaults.clone();
    defaults.conflict_rule = Rule { value: "discussion_third".into(), editable: false };
    let mut stations = BTreeMap::new();
    stations.insert(
        "title_abstract".to_string(),
        RuleOverrides {
            decision_rule: Some(Rule { value: "single_verified".into(), editable: true }),
            blind: Some(Rule { value: false, editable: false }),
            ..Default::default()
        },
    );
    assert!(matches!(
        t.r1.set_rules(&defaults, &stations, &BTreeMap::new(), "Protokoll 4.2"),
        Err(Error::Forbidden(_))
    ));
    assert!(
        matches!(t.owner.set_rules(&defaults, &stations, &BTreeMap::new(), " "), Err(Error::Invalid(_))),
        "Begründung fehlt"
    );
    let version =
        t.owner.set_rules(&defaults, &stations, &BTreeMap::new(), "Protokoll 4.2: eine Person, zweite prüft").unwrap();
    assert_eq!(version, view.version + 1);
    assert!(
        matches!(t.owner.set_rules(&defaults, &stations, &BTreeMap::new(), "noch mal"), Err(Error::Invalid(_))),
        "nichts geändert"
    );

    let after = t.owner.rules().unwrap();
    let ta = after.stations.iter().find(|s| s.key == "title_abstract").unwrap();
    assert_eq!(
        (ta.effective.decision_rule.value.as_str(), ta.effective.conflict_rule.value.as_str()),
        ("single_verified", "discussion_third")
    );
    let pilot = after.stations.iter().find(|s| s.key == "pilot_title_abstract").unwrap();
    assert_eq!(pilot.effective.decision_rule.value, "unanimous", "die Station behält ihre eigene Regel");
    let d = t.owner.stage_defaults("title_abstract").unwrap();
    assert_eq!(
        (d.decision_rule.as_deref(), d.conflict_rule.as_deref(), d.blind),
        (Some("single_verified"), Some("discussion_third"), false)
    );

    // In der Runde: Was nicht änderbar ist, bleibt fest.
    let mut form_rule = BTreeMap::new();
    form_rule.insert(
        "charting".to_string(),
        RuleOverrides { decision_rule: Some(Rule { value: "liberal".into(), editable: true }), ..Default::default() },
    );
    assert!(
        matches!(t.owner.set_rules(&defaults, &form_rule, &BTreeMap::new(), "x"), Err(Error::Invalid(_))),
        "liberal im Formular"
    );
}

#[test]
fn a_further_round_takes_what_a_closed_round_left_undecided() {
    let t = jbi_team_with_protocol();
    t.owner.override_gate("pilot_title_abstract", "Pilot in einem anderen Programm").unwrap();
    let ids: Vec<Uuid> = t.owner.records(None, false).unwrap().iter().map(|r| r.id).collect();
    let (x, y) = (ids[0].to_string(), ids[1].to_string());
    let ta = open(&t, "title_abstract", |p| {
        p.decision_rule = Some("single_verified".into());
        p.conflict_rule = Some("discussion_third".into());
        p.blind = false;
        p.verify = Some(Verify {
            scope: "list".into(),
            percent: None,
            seed: None,
            records: vec![x.clone()],
            origin: String::new(),
        });
    });
    for record in order(&t, &ta.id) {
        vote(&t.r1, &ta.id, &record, "exclude");
    }
    send_return(&t.r1, &t.owner);
    let csv = format!("record_id,overall\n{y},include\n");
    let meta = AiScreeningMeta { model: "LLM".into(), prompt: "v1".into(), rule: "any".into(), note: String::new() };
    t.owner.import_ai_screening(&ta.id, "llm.csv", &csv, &meta, true).unwrap();
    send_package(&t.owner, &t.r2);
    vote(&t.r2, &ta.id, &x, "exclude");
    send_return(&t.r2, &t.owner);
    // Geschlossen, obwohl die zweite Stimme zu y fehlt: y bleibt ohne Entscheidung.
    let closed = t.owner.close_stage(&ta.id).unwrap();
    assert!(!closed.gate.unwrap().passed);

    // Runde 2 bekommt genau y, dazu das KI-Screening; die erste Person übernimmt ihre Stimme.
    let round2 = open(&t, "title_abstract", |p| {
        p.decision_rule = Some("single_verified".into());
        p.conflict_rule = Some("discussion_third".into());
        p.blind = false;
        p.verify = None;
        p.carry_ai = true;
    });
    assert_eq!((round2.round, round2.n_records), (2, 1));
    assert_eq!(order(&t, &round2.id), std::slice::from_ref(&y));
    assert_eq!(t.owner.stage_detail(&round2.id).unwrap().ai_screenings.len(), 1);
    send_package(&t.owner, &t.r1);
    let preview = t.r1.carry_votes(&round2.id, &ta.id, false).unwrap();
    assert_eq!((preview.cast, preview.not_in_stage), (1, ids.len() - 2 + 1));
    t.r1.carry_votes(&round2.id, &ta.id, true).unwrap();
    assert_eq!(t.r1.carry_votes(&round2.id, &ta.id, false).unwrap().unchanged, 1, "zweimal übernehmen ändert nichts");
    assert!(matches!(t.r1.carry_votes(&ta.id, &round2.id, false), Err(Error::Conflict(_) | Error::Invalid(_))));
    send_return(&t.r1, &t.owner);
    send_package(&t.owner, &t.r2);
    // Die Leitung sieht, bei wem noch etwas offen ist, auch wenn die Person noch keine Stimme hat.
    let team = t.owner.summary(&round2.id).unwrap().reviewers.unwrap();
    let r2_row = team.iter().find(|r| r.name == t.r2.name_of(&t.r2.me().actor_id).unwrap()).expect("r2 im Team");
    assert_eq!((r2_row.n_votes, r2_row.n_open), (0, Some(1)));
    let next = t.r2.next_record(&round2.id).unwrap().record.unwrap();
    assert_eq!(next.id.to_string(), y);
    vote(&t.r2, &round2.id, &y, "include");
    send_return(&t.r2, &t.owner);
    t.owner.record_consensus(&round2.id, &y, "include", "", None, &[], "").unwrap();
    assert!(t.owner.close_stage(&round2.id).unwrap().gate.unwrap().passed);
    assert_eq!(states(&t.owner)["title_abstract"], "done");
    let report = t.owner.report().unwrap();
    assert!(
        report.methods.contains("1 davon blieben in einer früheren Runde ohne Entscheidung."),
        "{}",
        report.methods
    );
    assert_eq!(report.flow.levels[0].ai_added, 1);
}

#[test]
fn roles_and_rule_changes_in_a_running_round() {
    let t = jbi_team_with_protocol();
    t.owner.override_gate("pilot_title_abstract", "Pilot in einem anderen Programm").unwrap();
    // Projekt: Prüfmenge als Anteil der Ausschlüsse (hier 100 %), in Runden nicht änderbar.
    let mut defaults = t.owner.rules().unwrap().defaults;
    defaults.verify = Rule { value: VerifyRule { scope: "sample".into(), percent: Some(100) }, editable: false };
    let mut stations = BTreeMap::new();
    stations.insert(
        "title_abstract".to_string(),
        RuleOverrides {
            decision_rule: Some(Rule { value: "single_verified".into(), editable: true }),
            ..Default::default()
        },
    );
    t.owner.set_rules(&defaults, &stations, &BTreeMap::new(), "Protokoll").unwrap();
    let d = t.owner.stage_defaults("title_abstract").unwrap();
    assert_eq!(d.verify.as_ref().map(|v| (v.scope.as_str(), v.percent)), Some(("sample", Some(100))));
    let mut params = d.clone();
    params.verify =
        Some(Verify { scope: "all".into(), percent: None, seed: None, records: vec![], origin: String::new() });
    assert!(matches!(t.owner.open_stage(&params), Err(Error::Invalid(_))), "Prüfmenge ist fest");

    // Rollen: r1 gibt die erste Stimme, r2 prüft; die Leitung bekommt nichts vorgelegt.
    let (r1, r2) = (t.r1.me().actor_id, t.r2.me().actor_id);
    let stage = open(&t, "title_abstract", |p| p.roles = Some(Roles { first: vec![r1], second: vec![r2] }));
    assert_eq!(stage.roles.as_ref().map(|r| r.first.clone()), Some(vec![r1]));
    assert!(t.r2.next_record(&stage.id).unwrap().record.is_none(), "vor der ersten Stimme hat r2 nichts zu tun");
    assert!(t.owner.next_record(&stage.id).unwrap().record.is_none());
    for record in order(&t, &stage.id) {
        vote(&t.r1, &stage.id, &record, "exclude");
    }
    send_return(&t.r1, &t.owner);

    // Nachträglich: Prüfmenge darf nicht, Klärung schon; ohne Begründung nichts.
    let verify_all = RuleChanges {
        verify: Some(Verify { scope: "all".into(), percent: None, seed: None, records: vec![], origin: String::new() }),
        ..Default::default()
    };
    assert!(matches!(t.owner.change_stage_rules(&stage.id, &verify_all, "alle prüfen"), Err(Error::Invalid(_))));
    let third = RuleChanges { conflict_rule: Some("discussion_third".into()), ..Default::default() };
    assert!(matches!(t.owner.change_stage_rules(&stage.id, &third, " "), Err(Error::Invalid(_))));
    assert!(matches!(t.r1.change_stage_rules(&stage.id, &third, "Grund"), Err(Error::Forbidden(_))));
    let changed = t.owner.change_stage_rules(&stage.id, &third, "Protokoll: sonst Reviewer 3").unwrap();
    assert_eq!((changed.conflict_rule.as_str(), changed.rule_changes.len()), ("discussion_third", 1));
    assert!(matches!(t.owner.change_stage_rules(&stage.id, &third, "noch mal"), Err(Error::Invalid(_))));
    // Rollen tauschen: Ab jetzt prüft die Leitung statt r2.
    let owner = t.owner.me().actor_id;
    let swap = RuleChanges { roles: Some(Roles { first: vec![r1], second: vec![owner] }), ..Default::default() };
    let swapped = t.owner.change_stage_rules(&stage.id, &swap, "r2 fällt aus").unwrap();
    assert_eq!(swapped.roles.map(|r| r.second), Some(vec![owner]));
    assert!(t.owner.next_record(&stage.id).unwrap().record.is_some(), "jetzt prüft die Leitung");
    let methods = t.owner.report().unwrap().methods;
    assert!(
        methods
            .contains("Die erste Stimme gaben festgelegte Personen (1), die zweite andere festgelegte Personen (1)."),
        "{methods}"
    );
    assert!(
        methods.contains("wurden die Regeln der laufenden Runde geändert (Klärung): Protokoll: sonst Reviewer 3."),
        "{methods}"
    );
}

#[test]
fn third_person_rule_keeps_voters_from_recording_consensus() {
    let t = Team::with_template(Some("free"));
    let stage = open(&t, "screening", |p| {
        p.conflict_rule = Some("third_person".into());
        p.min_reviewers = 2;
    });
    let record = order(&t, &stage.id)[0].clone();
    vote(&t.r1, &stage.id, &record, "include");
    vote(&t.r2, &stage.id, &record, "exclude");
    send_return(&t.r2, &t.owner);

    let err = t.r1.record_consensus(&stage.id, &record, "include", "", None, &[], "").unwrap_err();
    assert!(matches!(err, Error::Forbidden(_)), "{err}");
    // r1 umgeht die App und schreibt den Konsens selbst ins Log: Der Owner weist ihn beim Einlesen ab.
    t.r1.store()
        .append(t.r1.me(), "ConsensusRecorded", Some(stage.id), json!({"record_id": record, "decision": "include"}))
        .unwrap();
    let report = merge(&t.owner, &wire(&export_return(&t.r1).unwrap())).unwrap();
    assert_eq!(report.rejected.len(), 1, "{:?}", report.rejected);
    assert!(report.rejected[0].contains("Dritt-Entscheid"), "{:?}", report.rejected);
    assert_eq!(t.owner.final_decisions(&stage.id).unwrap()[&record].status, "disagreement");

    // Der Owner hat nicht abgestimmt und darf entscheiden.
    t.owner.record_consensus(&stage.id, &record, "exclude", "", None, &[], "").unwrap();
    let event = t.owner.events().unwrap().into_iter().rfind(|e| e.event_type == "ConsensusRecorded").unwrap();
    assert_eq!(event.payload["method"], "third_person");
    assert_eq!(t.owner.final_decisions(&stage.id).unwrap()[&record].decision.as_deref(), Some("exclude"));
}

#[test]
fn only_the_lead_may_write_workflow_events() {
    let t = jbi_team_with_protocol();
    let pilot = open(&t, "pilot_title_abstract", |_| {});
    let template = serde_json::to_value(builtin_template("free").unwrap()).unwrap();
    assert!(matches!(t.r1.publish_workflow(&template, "lockerer"), Err(Error::Forbidden(_))));
    // r1 umgeht die App: eigene Vorlage, eigenes Gate-Ergebnis, eigenes Übersteuern.
    let forged = [
        ("WorkflowVersionPublished", None, json!({"version": 2, "template": template})),
        (
            "GateEvaluated",
            Some(pilot.id),
            json!({"station": "pilot_title_abstract", "round": 1, "passed": true, "checks": []}),
        ),
        ("GateOverridden", None, json!({"station": "pilot_title_abstract", "round": 1, "reason": "passt schon"})),
    ];
    for (event_type, stage, payload) in forged {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("r1.sqlite");
        let pkg = wire(&ort_core::exchange::export_package(&t.owner, &t.r1.me().actor_id).unwrap());
        let copy = ort_core::exchange::create_from_package(&path, t.r1.me().clone(), &pkg).unwrap().0;
        copy.store().append(copy.me(), event_type, stage, payload).unwrap();
        let report = merge(&t.owner, &wire(&export_return(&copy).unwrap())).unwrap();
        assert_eq!(report.accepted, 0, "{event_type}");
        assert!(report.rejected[0].contains("Leitung und Admins"), "{event_type}: {:?}", report.rejected);
    }
    assert_eq!(t.owner.detail().unwrap().workflow.version, 1);
    assert_eq!(states(&t.owner)["pilot_title_abstract"], "running");
}

#[test]
fn changed_template_is_a_new_version_with_a_reason() {
    let t = jbi_team_with_protocol();
    let mut template = serde_json::to_value(builtin_template("jbi_scoping").unwrap()).unwrap();
    template["stations"][3]["gate"][0]["percent"] = json!(80);
    assert!(matches!(t.owner.publish_workflow(&template, " "), Err(Error::Invalid(_))));
    assert_eq!(t.owner.publish_workflow(&template, "Schwelle laut Protokoll 80 %").unwrap(), 2);
    assert_eq!(station(&t.owner, "pilot_title_abstract").checks[0].label, "Übereinstimmung mindestens 80 %");
    template["stations"][3]["gate"][0]["check"] = json!("mondphase");
    assert!(matches!(t.owner.publish_workflow(&template, "x"), Err(Error::Invalid(_))));
    send_package(&t.owner, &t.r1);
    assert_eq!(t.r1.detail().unwrap().workflow.version, 2);
}

#[test]
fn reviews_without_a_template_run_freely_as_before() {
    let t = Team::new();
    let workflow = t.owner.detail().unwrap().workflow;
    assert!(!workflow.published);
    assert_eq!((workflow.version, workflow.template_key.as_str()), (0, "free"));
    // Stufen ohne Station, auch mehrere nebeneinander, mit den Regeln von früher.
    let first = t.open_stage(|_| {});
    let second = t.open_stage(|p| p.name = "Zweite".into());
    assert_eq!((first.decision_rule.as_str(), first.min_reviewers, first.blind), ("unanimous", 2, true));
    let screening = station(&t.owner, "screening");
    assert_eq!((screening.state, screening.rounds.len()), ("running", 2));
    t.owner.unblind_stage(&first.id).unwrap();
    assert!(t.owner.close_stage(&first.id).unwrap().gate.is_none());
    t.owner.unblind_stage(&second.id).unwrap();
    t.owner.close_stage(&second.id).unwrap();
    assert_eq!(station(&t.owner, "screening").state, "done");
    assert!(t.owner.events().unwrap().iter().all(|e| !e.event_type.starts_with("Gate")));

    // Eine Vorlage lässt sich nachträglich veröffentlichen; die erste Version braucht keine Begründung.
    let template = serde_json::to_value(builtin_template("free").unwrap()).unwrap();
    assert_eq!(t.owner.publish_workflow(&template, "").unwrap(), 1);
    assert!(t.owner.detail().unwrap().workflow.published);
}

/// Scoping Review bis vor den Volltext: Titel/Abstract ist geschlossen, alle vier Einträge sind eingeschlossen.
fn team_before_fulltext() -> Team {
    let t = jbi_team_with_protocol();
    t.owner.override_gate("pilot_title_abstract", "Pilot entfällt, eingespieltes Team").unwrap();
    let ta = open(&t, "title_abstract", |_| {});
    vote_all(&t, &ta.id, &["include"; 4], &["include"; 4]);
    t.owner.unblind_stage(&ta.id).unwrap();
    assert!(t.owner.close_stage(&ta.id).unwrap().gate.unwrap().passed);
    t
}

/// Dasselbe, und alle vier Volltexte liegen im Ordner.
fn team_with_fulltexts() -> Team {
    let t = team_before_fulltext();
    retrieve_fulltexts(&t);
    t
}

fn last_payload(review: &Review, event_type: &str) -> serde_json::Value {
    review.events().unwrap().into_iter().rfind(|e| e.event_type == event_type).unwrap().payload
}

#[test]
fn fulltext_exclusion_needs_exactly_one_primary_reason() {
    let t = team_with_fulltexts();
    // Die Vorlage verlangt den Grund; abschalten lässt er sich nicht.
    let mut params = t.owner.stage_defaults("fulltext").unwrap();
    assert_eq!(params.reason_required, Some(true));
    params.reason_required = Some(false);
    assert!(t.owner.open_stage(&params).unwrap_err().to_string().contains("Hauptgrund"));
    let stage = open(&t, "fulltext", |_| {});
    assert!(stage.reason_required);
    let records = order_of(&t.r1, &stage.id);
    let (first, second) = (records[0].as_str(), records[1].as_str());
    let reasons = |codes: &[&str]| codes.iter().map(|c| c.to_string()).collect::<Vec<_>>();

    let cases: [(&str, Option<&str>, &[&str], &str); 5] = [
        ("exclude", None, &["E1"], "genau einen Hauptgrund"),
        ("exclude", Some("I1"), &[], "kein Ausschlusskriterium"),
        ("exclude", Some("E9"), &[], "kein Ausschlusskriterium"),
        ("exclude", Some("E1"), &["Falsche Population"], "kein Ausschlusskriterium"),
        ("include", Some("E1"), &[], "nur zu einem Ausschluss"),
    ];
    for (decision, primary, more, expected) in cases {
        let err = t.r1.cast_vote(&stage.id, first, decision, primary, &reasons(more), "").unwrap_err();
        assert!(matches!(err, Error::Invalid(_)), "{err}");
        assert!(err.to_string().contains(expected), "{err}");
    }
    // Der Hauptgrund steht einmal im Ereignis, nicht noch einmal unter den weiteren Gründen.
    t.r1.cast_vote(&stage.id, first, "exclude", Some("E1"), &reasons(&["E2", "E1", " "]), "").unwrap();
    let payload = last_payload(&t.r1, "VoteCast");
    assert_eq!((&payload["primary_reason"], &payload["reasons"]), (&json!("E1"), &json!(["E2"])));
    t.r1.cast_vote(&stage.id, first, "exclude", Some("E2"), &[], "").unwrap();
    assert_eq!(last_payload(&t.r1, "VoteRevised")["primary_reason"], "E2");
    // Einschluss und Maybe brauchen keinen Grund.
    t.r1.cast_vote(&stage.id, second, "maybe", None, &[], "").unwrap();
    t.r2.cast_vote(&stage.id, first, "include", None, &[], "").unwrap();
    for reviewer in [&t.r1, &t.r2] {
        assert_eq!(send_return(reviewer, &t.owner).rejected, Vec::<String>::new());
    }

    // Klärung: Der Hauptgrund der Stimme ist sichtbar, und auch der Konsens braucht einen.
    t.owner.unblind_stage(&stage.id).unwrap();
    let conflicts = t.owner.conflicts(&stage.id).unwrap();
    let r1_vote = conflicts[0].votes.iter().find(|v| v.name == "r1").unwrap();
    assert_eq!(r1_vote.primary_reason.as_deref(), Some("E2"));
    let err = t.owner.record_consensus(&stage.id, first, "exclude", "", None, &[], "").unwrap_err();
    assert!(err.to_string().contains("genau einen Hauptgrund"), "{err}");
    t.owner.record_consensus(&stage.id, first, "exclude", "", Some("E2"), &[], "").unwrap();
    assert_eq!(last_payload(&t.owner, "ConsensusRecorded")["primary_reason"], "E2");
    assert_eq!(t.owner.final_decisions(&stage.id).unwrap()[first].decision.as_deref(), Some("exclude"));

    // Zwei Ausschlüsse mit verschiedenen Hauptgründen und ohne Klärung: der Methodentext nennt die Zahl.
    t.r1.cast_vote(&stage.id, second, "exclude", Some("E1"), &[], "").unwrap();
    t.r2.cast_vote(&stage.id, second, "exclude", Some("E2"), &[], "").unwrap();
    for reviewer in [&t.r1, &t.r2] {
        send_return(reviewer, &t.owner);
    }
    let methods = t.owner.report_file("methods").unwrap().content;
    assert!(methods.contains("Das betraf 1 Ausschluss."), "{methods}");
    // Das ist kein Konflikt, steht aber zur Klärung bereit; mit einem Konsens ist der Grund festgelegt.
    assert!(t.owner.conflicts(&stage.id).unwrap().iter().all(|c| c.record.id.to_string() != *second));
    let differing = t.owner.reason_differences(&stage.id).unwrap();
    assert_eq!((differing.len(), differing[0].status.as_str()), (1, "reasons"));
    t.owner.record_consensus(&stage.id, second, "exclude", "", Some("E2"), &[], "Grund besprochen").unwrap();
    assert!(t.owner.reason_differences(&stage.id).unwrap().is_empty());
}

#[test]
fn exclusion_without_primary_reason_is_rejected_on_merge() {
    let t = team_with_fulltexts();
    let stage = open(&t, "fulltext", |_| {});
    let record = order_of(&t.r1, &stage.id)[0].clone();
    // Beide Reviewer umgehen die App: ohne Hauptgrund und mit einem Kürzel, das es nicht gibt.
    let forged = [
        (&t.r1, json!({"record_id": record, "decision": "exclude", "reasons": ["E1"]}), "genau einen Hauptgrund"),
        (
            &t.r2,
            json!({"record_id": record, "decision": "exclude", "primary_reason": "X1"}),
            "kein Ausschlusskriterium",
        ),
    ];
    for (reviewer, payload, expected) in forged {
        reviewer.store().append(reviewer.me(), "VoteCast", Some(stage.id), payload).unwrap();
        let report = merge(&t.owner, &wire(&export_return(reviewer).unwrap())).unwrap();
        assert_eq!(report.accepted, 0, "{:?}", report.rejected);
        assert!(report.rejected[0].contains(expected), "{:?}", report.rejected);
    }

    // Dasselbe gilt für einen Konsens. Er liegt in der Verwaltungskette und wird einzeln abgewiesen.
    t.owner.unblind_stage(&stage.id).unwrap();
    assert!(t.owner.final_decisions(&stage.id).unwrap().is_empty());
    send_package(&t.owner, &t.r1);
    t.r1.store()
        .append(t.r1.me(), "ConsensusRecorded", Some(stage.id), json!({"record_id": record, "decision": "exclude"}))
        .unwrap();
    let report = merge(&t.owner, &wire(&export_return(&t.r1).unwrap())).unwrap();
    assert!(report.rejected.iter().any(|r| r.contains("Konsens Nr.") && r.contains("Hauptgrund")), "{report:?}");
    // Mit Hauptgrund kommt eine Stimme durch die Rückmeldung.
    let other = order(&t, &stage.id)[1].clone();
    send_package(&t.owner, &t.viewer);
    let r2_copy = t.dir.path().join("r2-neu.sqlite");
    let pkg = wire(&ort_core::exchange::export_package(&t.owner, &t.r2.me().actor_id).unwrap());
    let fresh = ort_core::exchange::create_from_package(&r2_copy, t.r2.me().clone(), &pkg).unwrap().0;
    fresh.cast_vote(&stage.id, &other, "exclude", Some("E2"), &[], "").unwrap();
    let report = merge(&t.owner, &wire(&export_return(&fresh).unwrap())).unwrap();
    assert_eq!((report.accepted, report.rejected.len()), (1, 0), "{report:?}");
}

#[test]
fn a_stage_keeps_the_criteria_it_was_opened_with() {
    let t = Team::with_template(Some("free"));
    // Ohne Ausschlusskriterien mit Kürzel gibt es keine Stufe mit Pflichtgrund.
    let mut params = t.owner.stage_defaults("screening").unwrap();
    assert_eq!(params.reason_required, Some(false));
    params.reason_required = Some(true);
    assert!(t.owner.open_stage(&params).unwrap_err().to_string().contains("Kürzel"));

    t.owner.publish_criteria(&criteria("")).unwrap();
    let old = open(&t, "screening", |p| p.reason_required = Some(true));
    let changed = json!({
        "items": [{"code": "I1", "kind": "include", "text": "Erwachsene"}, {"code": "E7", "kind": "exclude", "text": "Tierstudie"}],
        "change_note": "Gründe neu gefasst",
    });
    assert_eq!(t.owner.publish_criteria(&changed).unwrap().version, 2);
    let new = open(&t, "screening", |p| {
        p.name = "Zweite".into();
        p.reason_required = Some(true);
    });
    assert_eq!((old.criteria_version.as_deref(), new.criteria_version.as_deref()), (Some("1"), Some("2")));

    let record = order(&t, &old.id)[0].clone();
    let err = t.r1.cast_vote(&old.id, &record, "exclude", Some("E7"), &[], "").unwrap_err();
    assert!(err.to_string().contains("Kriterienversion 1"), "{err}");
    t.r1.cast_vote(&old.id, &record, "exclude", Some("E2"), &[], "").unwrap();
    assert!(t.r1.cast_vote(&new.id, &record, "exclude", Some("E2"), &[], "").is_err());
    t.r1.cast_vote(&new.id, &record, "exclude", Some("E7"), &[], "").unwrap();
    assert_eq!(send_return(&t.r1, &t.owner).rejected, Vec::<String>::new());

    let detail = t.r1.stage_detail(&old.id).unwrap();
    assert_eq!((detail.criteria.version, detail.newer_criteria), (1, true));
    assert_eq!(detail.criteria.reason_codes(), ["E1", "E2"]);
    let detail = t.r1.stage_detail(&new.id).unwrap();
    assert_eq!((detail.criteria.version, detail.newer_criteria), (2, false));
}

#[test]
fn criteria_elements_come_from_the_template() {
    let with_element =
        |element: &str| json!({"items": [{"code": "I1", "element": element, "kind": "include", "text": "Erwachsene"}]});
    let jbi = Team::with_template(JBI);
    assert_eq!(jbi.owner.detail().unwrap().workflow.criteria_schema.len(), 4);
    let err = jbi.owner.publish_criteria(&with_element("wetter")).unwrap_err();
    assert!(err.to_string().contains("Kriterienschema"), "{err}");
    let published = jbi.owner.publish_criteria(&with_element("population")).unwrap();
    assert_eq!(published.items[0].element, "population");
    // Ungültige Kürzel weist das Register ab, auch wenn die Oberfläche sie durchlässt.
    let bad = json!({"items": [{"code": "E 1", "kind": "exclude", "text": "x"}], "change_note": "x"});
    assert!(matches!(jbi.owner.publish_criteria(&bad), Err(Error::Invalid(_))));
    // Der freie Ablauf hat kein Schema; Kriterien stehen dort ohne Element.
    let free = Team::with_template(Some("free"));
    assert!(free.owner.publish_criteria(&with_element("population")).is_err());
    assert!(free.owner.publish_criteria(&with_element("")).is_ok());
}

#[test]
fn list_filters_are_locked_while_the_stage_is_blind() {
    let t = Team::new();
    t.owner.publish_criteria(&criteria("")).unwrap();
    let stage = t.open_stage(|_| {}).id;
    for member in [&t.r1, &t.r2] {
        send_package(&t.owner, member);
    }
    let records = order_of(&t.r1, &stage);
    vote(&t.r1, &stage, &records[0], "include");
    vote(&t.r1, &stage, &records[1], "exclude");
    vote(&t.r2, &stage, &records[0], "exclude");
    for reviewer in [&t.r1, &t.r2] {
        send_return(reviewer, &t.owner);
    }
    let r1 = t.r1.me().actor_id;
    let filter = |change: &dyn Fn(&mut RecordFilter)| {
        let mut f = RecordFilter::default();
        change(&mut f);
        f
    };
    let decision = |d: &str| filter(&|f| f.decision = Some(d.to_string()));

    // Verblindet: nur die eigene Stimme, keine Stimmenzahl, kein Status.
    let all = t.r1.stage_records(&stage, &RecordFilter::default()).unwrap();
    assert_eq!((all.total, all.items.len()), (4, 4));
    assert_eq!(all.locked, ["conflict", "person", "votes"]);
    let mine: Vec<Option<&str>> = all.items.iter().map(|i| i.my_decision.as_deref()).collect();
    assert_eq!(mine, [Some("include"), Some("exclude"), None, None]);
    assert!(all.items.iter().all(|i| i.n_votes.is_none() && i.status.is_none() && i.decision.is_none()));
    let counts: Vec<(&str, &str, usize)> =
        all.keywords.iter().map(|k| (k.keyword.as_str(), k.kind.as_str(), k.n)).collect();
    assert_eq!(counts, [("headache", "include", 1), ("migraine", "include", 1), ("review", "exclude", 1)]);
    assert_eq!(t.r1.stage_records(&stage, &decision("open")).unwrap().total, 2);
    assert_eq!(t.r1.stage_records(&stage, &decision("exclude")).unwrap().items[0].id.to_string(), records[1]);
    assert_eq!(t.r1.stage_records(&stage, &filter(&|f| f.keyword = Some("Migraine".into()))).unwrap().total, 1);
    assert_eq!(t.r1.stage_records(&stage, &filter(&|f| f.query = Some("neurology".into()))).unwrap().total, 1);
    let page = t.r1.stage_records(&stage, &filter(&|f| (f.offset, f.limit) = (1, Some(2)))).unwrap();
    assert_eq!((page.total, page.items.len(), page.items[0].id.to_string()), (4, 2, records[1].clone()));
    assert!(matches!(t.r1.stage_records(&stage, &decision("vielleicht")), Err(Error::Invalid(_))));

    // Die Sperre sitzt im Kern und gilt auch bei der Leitung, die alle Stimmen auf dem Rechner hat.
    let locked = [
        decision("conflict"),
        filter(&|f| f.person = Some(r1)),
        filter(&|f| f.votes_min = Some(1)),
        filter(&|f| f.votes_max = Some(0)),
    ];
    for f in &locked {
        let err = t.owner.stage_records(&stage, f).unwrap_err();
        assert!(matches!(err, Error::Forbidden(_)), "{err}");
        assert!(err.to_string().contains("verblindet"), "{err}");
    }
    let own = t.r1.stage_records(&stage, &filter(&|f| f.person = Some(r1))).unwrap();
    assert_eq!(own.total, 2, "die eigene Person geht immer");

    t.owner.unblind_stage(&stage).unwrap();
    let all = t.owner.stage_records(&stage, &RecordFilter::default()).unwrap();
    assert!(all.locked.is_empty());
    let rows: Vec<(Option<usize>, Option<&str>)> = all.items.iter().map(|i| (i.n_votes, i.status.as_deref())).collect();
    assert_eq!(
        rows,
        [
            (Some(2), Some("disagreement")),
            (Some(1), Some("pending")),
            (Some(0), Some("pending")),
            (Some(0), Some("pending"))
        ]
    );
    let totals: Vec<usize> = locked.iter().map(|f| t.owner.stage_records(&stage, f).unwrap().total).collect();
    assert_eq!(totals, [1, 2, 2, 2], "Konflikt, Stimmen von r1, mindestens eine Stimme, keine Stimme");
    let r1_excluded = filter(&|f| (f.person, f.decision) = (Some(r1), Some("exclude".into())));
    assert_eq!(t.owner.stage_records(&stage, &r1_excluded).unwrap().items[0].id.to_string(), records[1]);

    // Ein Eintrag mit der eigenen Stimme, um sie zu ändern.
    let mine = t.r1.stage_record(&stage, &records[0]).unwrap();
    assert_eq!(mine.my_vote.map(|v| v.decision).as_deref(), Some("include"));
    assert!(t.r1.stage_record(&stage, &records[2]).unwrap().my_vote.is_none());
    assert!(matches!(t.r1.stage_record(&stage, &Uuid::new_v4().to_string()), Err(Error::NotFound(_))));
}

/// Entscheidung über ein vorgeschlagenes Paar: Dublette mit dem vorgeschlagenen Eintrag oder keine.
fn decide(pair: &ort_core::service::DuplicatePair, duplicate: bool) -> PairDecision {
    PairDecision {
        a: pair.a.id,
        b: pair.b.id,
        decision: if duplicate { "duplicate" } else { "distinct" }.into(),
        keep: duplicate.then_some(pair.keep),
    }
}

#[test]
fn open_duplicate_candidates_lock_the_pilot_until_each_pair_is_decided() {
    let t = jbi_team_with_protocol();
    assert_eq!(states(&t.owner)["import"], "done");
    let batch = t.owner.import_file("embase.ris", SECOND_SOURCE, "Embase").unwrap();
    assert_eq!((batch.n_records, batch.n_duplicates), (3, 0), "der exakte Abgleich erkennt nichts");

    let s = states(&t.owner);
    assert_eq!((s["import"], s["pilot_title_abstract"]), ("running", "locked"));
    let check = station(&t.owner, "import").checks.into_iter().find(|c| c.check == "no_unresolved_duplicates").unwrap();
    assert_eq!((check.passed, check.detail.as_str()), (Some(false), "3 offen"));

    let list = t.owner.duplicate_candidates().unwrap();
    assert_eq!((list.total, list.n_exact, list.n_resolved, list.n_distinct), (3, 2, 0, 0));
    let similar = list.pairs.iter().find(|p| p.similarity < 100).unwrap();
    assert!(similar.a.title.starts_with("Large language") && similar.b.title.starts_with("Large language"));
    assert_eq!(list.pairs.iter().filter(|p| p.similarity == 100).count(), 2);
    for pair in &list.pairs {
        // Vorschlag: der Eintrag mit DOI bleibt; er stammt aus dem ersten Import.
        let kept = if pair.keep == pair.a.id { (&pair.a, &pair.a_source) } else { (&pair.b, &pair.b_source) };
        assert!(!kept.0.doi.is_empty() && kept.1 == "Test", "{}", kept.0.title);
    }

    let decisions: Vec<PairDecision> = list.pairs.iter().map(|p| decide(p, p.similarity == 100)).collect();
    assert!(matches!(t.r1.resolve_duplicates(&decisions), Err(Error::Forbidden(_))));
    assert!(matches!(t.owner.resolve_duplicates(&[]), Err(Error::Invalid(_))));
    assert_eq!(t.owner.resolve_duplicates(&decisions).unwrap(), 3);

    let list = t.owner.duplicate_candidates().unwrap();
    assert_eq!((list.total, list.n_exact, list.n_resolved, list.n_distinct), (0, 2, 2, 1));
    let detail = t.owner.detail().unwrap();
    assert_eq!((detail.n_records, detail.n_duplicates), (9, 4));
    assert_eq!(t.owner.records(None, false).unwrap().len(), 5);
    let s = states(&t.owner);
    assert_eq!((s["import"], s["pilot_title_abstract"]), ("done", "open"));

    // Der Pilot enthält die fünf Einträge, die übrig sind: vier von vorher und den ähnlichen, aber eigenen.
    let pilot = open(&t, "pilot_title_abstract", |_| {});
    assert_eq!(pilot.n_records, 5);
    let removed: Vec<Uuid> =
        decisions.iter().filter(|d| d.keep.is_some()).map(|d| if d.keep == Some(d.a) { d.b } else { d.a }).collect();
    let in_stage = order_of(&t.owner, &pilot.id);
    assert!(removed.iter().all(|id| !in_stage.contains(&id.to_string())));

    // Eine spätere Entscheidung zum selben Paar ersetzt die frühere. Die offene Stufe bleibt, wie sie ist.
    let back = decisions.iter().find(|d| d.keep.is_some()).unwrap();
    let back = PairDecision { decision: "distinct".into(), keep: None, ..back.clone() };
    t.owner.resolve_duplicates(&[back]).unwrap();
    let list = t.owner.duplicate_candidates().unwrap();
    assert_eq!((list.total, list.n_resolved, list.n_distinct), (0, 1, 2));
    assert_eq!(order_of(&t.owner, &pilot.id), in_stage);
    send_package(&t.owner, &t.viewer);
    assert_eq!(t.viewer.records(None, false).unwrap().len(), 6);
}

#[test]
fn new_stages_leave_out_decided_duplicates_and_open_stages_stay() {
    let t = Team::new();
    let first = open(&t, "screening", |_| {});
    assert_eq!(first.n_records, 4);
    let before = order_of(&t.owner, &first.id);

    // Erst nach dem Öffnen kommt eine zweite Quelle dazu. Ein Eintrag der offenen Stufe erweist sich
    // als Dublette; hier bleibt ausdrücklich der neue.
    t.owner.import_file("embase.ris", SECOND_SOURCE, "Embase").unwrap();
    let list = t.owner.duplicate_candidates().unwrap();
    let pair = list.pairs.iter().find(|p| p.a.title.starts_with("Knowledge")).unwrap();
    let (old, new) =
        if before.contains(&pair.a.id.to_string()) { (pair.a.id, pair.b.id) } else { (pair.b.id, pair.a.id) };
    let decision = PairDecision { a: pair.a.id, b: pair.b.id, decision: "duplicate".into(), keep: Some(new) };
    // Wer bleibt, muss einer der beiden sein; ein Eintrag ist nicht seine eigene Dublette.
    let wrong = PairDecision { keep: Some(Uuid::new_v4()), ..decision.clone() };
    assert!(matches!(t.owner.resolve_duplicates(&[wrong]), Err(Error::Invalid(_))));
    let same = PairDecision { b: pair.a.id, keep: Some(pair.a.id), ..decision.clone() };
    assert!(matches!(t.owner.resolve_duplicates(&[same]), Err(Error::Invalid(_))));
    t.owner.resolve_duplicates(&[decision]).unwrap();

    assert_eq!(order_of(&t.owner, &first.id), before, "die offene Stufe ändert sich nicht");
    let second = open(&t, "screening", |p| p.name = "Zweiter Durchgang".into());
    let ids = order_of(&t.owner, &second.id);
    assert_eq!(ids.len(), 6, "vier von vorher, drei neue, einer entfernt");
    assert!(ids.contains(&new.to_string()) && !ids.contains(&old.to_string()));

    // Auch die Folgestufe lässt den entfernten Eintrag weg, obwohl er in der Quellstufe eingeschlossen wurde;
    // sein Einschluss gilt für den Eintrag, der bleibt (#12).
    vote_all(&t, &first.id, &["include"; 4], &["include"; 4]);
    if first.blind_active {
        t.owner.unblind_stage(&first.id).unwrap();
    }
    let follow = open(&t, "screening", |p| {
        (p.name, p.scope, p.source_stage) = ("Volltext".into(), "from_stage".into(), Some(first.id));
    });
    let ids = order_of(&t.owner, &follow.id);
    assert_eq!(ids.len(), 4);
    assert!(!ids.contains(&old.to_string()) && ids.contains(&new.to_string()));
    assert_eq!(t.owner.final_decisions(&first.id).unwrap().len(), 4, "die Stimmen der ersten Stufe bleiben");
}

#[test]
fn fulltext_stage_takes_only_retrieved_records_and_latecomers_run_as_a_further_round() {
    let t = team_before_fulltext();
    let needed = t.owner.fulltext_overview().unwrap();
    assert_eq!((needed.needed, needed.retrieved, needed.unavailable, needed.rows.len()), (4, 0, 0, 4));
    assert_eq!(states(&t.owner)["fulltext"], "locked");
    assert!(t.owner.fulltext_suggestions().unwrap_err().to_string().contains("kein Ordner"));

    // Zwei Dateien liegen im Ordner; die App schlägt die Zuordnung über den Titel im Namen vor.
    let folder = t.dir.path().join("volltexte");
    std::fs::create_dir_all(folder.join("unter")).unwrap();
    let rows = &needed.rows;
    std::fs::write(folder.join(format!("Autor - 2020 - {}.pdf", rows[0].title)), "%PDF eins").unwrap();
    std::fs::write(folder.join(format!("unter/{}.pdf", rows[1].title)), "%PDF zwei").unwrap();
    std::fs::write(folder.join("Einkaufszettel.pdf"), "%PDF nichts").unwrap();
    std::fs::write(folder.join("notizen.txt"), "keine PDF").unwrap();
    t.owner.set_fulltext_folder(Some(&folder)).unwrap();
    let found = t.owner.fulltext_suggestions().unwrap();
    let mut matched: Vec<_> = found.iter().map(|s| (s.record_id, s.basis)).collect();
    matched.sort();
    let mut expected = vec![(rows[0].record_id, "title"), (rows[1].record_id, "title")];
    expected.sort();
    assert_eq!(matched, expected);
    // Bestätigen ist ein eigener Schritt; r1 darf das, die Person mit Leserecht nicht.
    assert_eq!(t.owner.fulltext_overview().unwrap().retrieved, 0);
    let list: Vec<_> = found.iter().map(|s| Assign { record_id: s.record_id, path: s.path.clone() }).collect();
    assert!(matches!(t.viewer.set_fulltext_unavailable(&rows[2].record_id, "x"), Err(Error::Forbidden(_))));
    t.owner.assign_fulltexts(&list).unwrap();
    assert!(
        t.owner.fulltext_suggestions().unwrap().is_empty(),
        "zugeordnete Dateien werden nicht erneut vorgeschlagen"
    );
    assert!(matches!(t.owner.set_fulltext_unavailable(&rows[2].record_id, " "), Err(Error::Invalid(_))));
    send_package(&t.owner, &t.r1);
    t.r1.set_fulltext_unavailable(&rows[2].record_id, "Fernleihe erfolglos, Autorin antwortet nicht").unwrap();
    send_return(&t.r1, &t.owner);

    // Ein Eintrag ist offen: Das Gate hält, die Zahlen stehen an der Station.
    let view = station(&t.owner, "fulltext_retrieval");
    assert_eq!(view.state, "open");
    assert_eq!(view.checks[0].passed, Some(false));
    assert_eq!(view.checks[0].detail, "2 von 4 beschafft, 1 nicht beschaffbar");
    assert!(matches!(t.owner.open_stage(&t.owner.stage_defaults("fulltext").unwrap()), Err(Error::Conflict(_))));
    t.owner.override_gate("fulltext_retrieval", "Ein Volltext ist per Fernleihe unterwegs").unwrap();

    // Die Stufe enthält nur die beschafften Einträge.
    let first = open(&t, "fulltext", |_| {});
    assert_eq!((first.n_records, first.round), (2, 1));
    let mut assigned = order_of(&t.owner, &first.id);
    assigned.sort();
    let mut retrieved = vec![rows[0].record_id.to_string(), rows[1].record_id.to_string()];
    retrieved.sort();
    assert_eq!(assigned, retrieved);
    let detail = t.r1.stage_record(&first.id, &assigned[0]).unwrap();
    assert_eq!(detail.fulltext.map(|f| f.status), Some("retrieved".to_string()));
    for reviewer in [&t.r1, &t.r2] {
        for record in &assigned {
            vote(reviewer, &first.id, record, "include");
        }
        send_return(reviewer, &t.owner);
    }
    t.owner.unblind_stage(&first.id).unwrap();
    t.owner.close_stage(&first.id).unwrap();
    assert!(t
        .owner
        .open_stage(&t.owner.stage_defaults("fulltext").unwrap())
        .unwrap_err()
        .to_string()
        .contains("kein weiterer"));

    // Der Nachzügler kommt und läuft als zweite Runde, allein.
    std::fs::write(folder.join("nachzuegler.pdf"), "%PDF vier").unwrap();
    t.owner.assign_fulltexts(&[Assign { record_id: rows[3].record_id, path: "nachzuegler.pdf".into() }]).unwrap();
    let second = open(&t, "fulltext", |_| {});
    assert_eq!((second.n_records, second.round), (1, 2));
    assert_eq!(order_of(&t.owner, &second.id), [rows[3].record_id.to_string()]);
    let after = t.owner.fulltext_overview().unwrap();
    assert_eq!((after.needed, after.retrieved, after.unavailable), (4, 3, 1));
    // Das Paket zur zweiten Runde bringt auch den neuen Stand der Volltexte mit.
    assert_eq!(station(&t.r2, "fulltext_retrieval").checks[0].passed, Some(true));

    // Zurücknehmen öffnet den Eintrag wieder; bestehende Stufen bleiben, wie sie sind.
    t.owner.reset_fulltext(&rows[2].record_id).unwrap();
    assert_eq!(t.owner.fulltext_overview().unwrap().unavailable, 0);
    assert_eq!(order_of(&t.owner, &second.id).len(), 1);
}

#[test]
fn a_swapped_or_missing_file_is_caught_by_its_checksum() {
    let t = team_before_fulltext();
    let folder = retrieve_fulltexts(&t);
    let overview = t.owner.fulltext_overview().unwrap();
    assert!(overview.rows.iter().all(|r| r.file == "ok"));
    let row = &overview.rows[0];
    let path = folder.join(&row.fulltext.as_ref().unwrap().path);
    let data = t.owner.read_fulltext(&row.record_id, None).unwrap();
    assert_eq!(data, std::fs::read(&path).unwrap());
    assert!(t.owner.verify_fulltexts().unwrap().is_empty());

    // Jemand ersetzt die Datei durch eine andere gleichen Namens.
    std::fs::write(&path, "%PDF ein ganz anderer Artikel").unwrap();
    assert!(matches!(t.owner.read_fulltext(&row.record_id, None), Err(Error::Integrity(_))));
    let problems = t.owner.verify_fulltexts().unwrap();
    assert_eq!(problems.len(), 1);
    assert_eq!((problems[0].record_id, problems[0].problem), (row.record_id, "changed"));
    // Neu zuordnen ist eine bewusste Entscheidung und steht als neues Ereignis im Log.
    t.owner.assign_fulltexts(&[Assign { record_id: row.record_id, path: path.to_string_lossy().to_string() }]).unwrap();
    assert!(t.owner.read_fulltext(&row.record_id, None).is_ok());

    std::fs::remove_file(&path).unwrap();
    assert!(matches!(t.owner.read_fulltext(&row.record_id, None), Err(Error::NotFound(_))));
    assert_eq!(t.owner.verify_fulltexts().unwrap()[0].problem, "missing");
    assert_eq!(t.owner.fulltext_overview().unwrap().rows[0].file, "missing");

    // Nichts außerhalb des Ordners lässt sich zuordnen oder lesen.
    let outside = t.dir.path().join("draussen.pdf");
    std::fs::write(&outside, "%PDF draußen").unwrap();
    for bad in [outside.to_string_lossy().to_string(), "../draussen.pdf".to_string()] {
        let result = t.owner.assign_fulltexts(&[Assign { record_id: row.record_id, path: bad }]);
        assert!(result.unwrap_err().to_string().contains("nicht im verknüpften Ordner"));
    }

    // Jede Person hat ihren eigenen Ort für den gemeinsamen Ordner; im Log steht nur der relative Pfad.
    send_package(&t.owner, &t.r1);
    let other = &overview.rows[1];
    assert!(t.r1.read_fulltext(&other.record_id, None).unwrap_err().to_string().contains("kein Ordner"));
    let mirror = t.dir.path().join("spiegel");
    std::fs::create_dir_all(&mirror).unwrap();
    let name = &other.fulltext.as_ref().unwrap().path;
    std::fs::copy(folder.join(name), mirror.join(name)).unwrap();
    t.r1.set_fulltext_folder(Some(&mirror)).unwrap();
    assert!(t.r1.read_fulltext(&other.record_id, None).is_ok());
    assert!(!t.r1.events().unwrap().iter().any(|e| e.payload.to_string().contains("spiegel")));
}

#[test]
fn fulltexts_from_an_export_are_suggested_inside_the_linked_folder() {
    let t = team_before_fulltext();
    let rows = t.owner.fulltext_overview().unwrap().rows;
    let library = t.dir.path().join("bibliothek");
    std::fs::create_dir_all(library.join("pdfs")).unwrap();
    // Export einer Literaturverwaltung: drei Einträge mit Datei, die dritte liegt nicht auf diesem Rechner.
    let mut ris = String::new();
    for (i, row) in rows.iter().take(3).enumerate() {
        if i < 2 {
            std::fs::write(library.join(format!("pdfs/{i}.pdf")), format!("%PDF-1.4 {i}")).unwrap();
        }
        let year = row.year.map(|y| y.to_string()).unwrap_or_default();
        ris +=
            &format!("TY  - JOUR\nTI  - {}\nPY  - {year}\nDO  - {}\nL1  - pdfs/{i}.pdf\nER  - \n", row.title, row.doi);
    }
    let read = t.owner.read_fulltext_links("export.ris", &ris, Some(&library)).unwrap();
    assert_eq!((read.n_items, read.n_with_files, read.n_matched), (3, 3, 3));
    assert_eq!(t.owner.fulltext_overview().unwrap().links, 3);

    // Ohne verknüpften Ordner wird nichts vorgeschlagen; die Antwort nennt den Ordner, der passt.
    let found = t.owner.fulltext_link_suggestions(None).unwrap();
    assert_eq!((found.suggestions.len(), found.outside, found.missing, found.n_linked), (0, 2, 1, 3));
    let hint = library.join("pdfs").canonicalize().unwrap();
    assert_eq!(found.folder_hint.as_deref(), Some(hint.to_string_lossy().as_ref()));

    t.owner.set_fulltext_folder(Some(&library)).unwrap();
    let found = t.owner.fulltext_link_suggestions(None).unwrap();
    assert_eq!((found.suggestions.len(), found.outside, found.missing), (2, 0, 1));
    assert!(found.suggestions.iter().all(|s| s.basis == "export" && s.path.starts_with("pdfs/")));
    let list: Vec<Assign> =
        found.suggestions.iter().map(|s| Assign { record_id: s.record_id, path: s.path.clone() }).collect();
    assert_eq!(t.owner.assign_fulltexts(&list).unwrap(), 2);
    assert_eq!(t.owner.fulltext_overview().unwrap().retrieved, 2);
    // Zugeordnetes kommt nicht noch einmal.
    assert!(t.owner.fulltext_link_suggestions(None).unwrap().suggestions.is_empty());

    // Die Pfade bleiben auf diesem Rechner: nicht im Log, nicht im Paket.
    assert!(!t.owner.events().unwrap().iter().any(|e| e.payload.to_string().contains("bibliothek")));
    send_package(&t.owner, &t.r1);
    assert_eq!(t.r1.fulltext_overview().unwrap().links, 0);

    // Ein Import merkt sich die Verweise ebenso, gegen den Ordner der Datei.
    let more =
        "TY  - JOUR\nTI  - Ein später gefundener Artikel über Telemedizin\nPY  - 2022\nL1  - pdfs/neu.pdf\nER  - \n";
    let from = ImportSource {
        source: "Hand".into(),
        origin: "other".into(),
        dir: Some(library.clone()),
        ..Default::default()
    };
    t.owner.import_file_with("nachtrag.ris", more, &from).unwrap();
    assert_eq!(t.owner.fulltext_overview().unwrap().links, 4);
    t.owner.forget_fulltext_links().unwrap();
    assert_eq!(t.owner.fulltext_overview().unwrap().links, 0);
}

/// Die ersten drei offenen Einträge als Einträge einer Bibliothek, je mit den genannten Dateien.
fn library_entries(t: &Team, files: [&[&str]; 3]) -> Vec<LibraryEntry> {
    let rows = t.owner.fulltext_overview().unwrap().rows;
    rows.iter()
        .zip(files)
        .map(|(row, files)| LibraryEntry {
            title: row.title.clone(),
            doi: row.doi.clone(),
            year: row.year,
            files: files.iter().map(|f| f.to_string()).collect(),
        })
        .collect()
}

#[test]
fn an_endnote_library_is_read_and_its_pdfs_are_copied_into_the_folder() {
    let t = team_before_fulltext();
    let home = t.dir.path().join("endnote");
    let entries = library_entries(&t, [&["0123456789/Meyer 2020.pdf"], &["22/b.pdf", "22/b supplement.pdf"], &[]]);
    let path = endnote_library(&home, "Review", "refs", &entries);
    // Ein Verweis, dessen Datei fehlt.
    std::fs::remove_file(home.join("Review.Data/PDF/22/b.pdf")).unwrap();
    std::fs::remove_file(home.join("Review.Data/PDF/22/b supplement.pdf")).unwrap();

    let read = ort_core::library::read(&path, None).unwrap();
    let preview = read.preview();
    // Der Eintrag im Papierkorb von EndNote fehlt.
    assert_eq!((preview.tool, preview.n_items, preview.n_with_files, preview.n_found), ("endnote", 3, 2, 1));
    let first = &read.items[0];
    assert_eq!(first.authors, "Meyer, Anna; Schulz, Bernd");
    assert_eq!(first.journal, "Rural Health");
    assert_eq!(first.keywords, "Telemedicine; Rural");
    assert_eq!(first.pmid, "31248886");
    assert_eq!(first.raw["pages"], "33-40");
    assert_eq!(first.files, vec!["internal-pdf://0123456789/Meyer 2020.pdf"]);

    // Verknüpfen: lokal gemerkt, den Einträgen des Reviews zugeordnet.
    let link = t.owner.set_library(Some(&path)).unwrap().unwrap();
    assert_eq!(link.tool, "endnote");
    let linked = t.owner.link_library(&read).unwrap();
    assert_eq!((linked.n_items, linked.n_with_files, linked.n_matched), (3, 2, 2));
    let overview = t.owner.fulltext_overview().unwrap();
    assert_eq!(overview.library, Some(link));
    assert!(overview.library_found);
    let step = |review: &Review| review.setup().unwrap().steps.into_iter().find(|s| s.key == "library").unwrap();
    assert!(step(&t.owner).done && step(&t.owner).optional);
    assert_eq!(step(&t.owner).detail, "EndNote verknüpft");

    // Die PDF liegt im Ordner der Bibliothek, nicht im Ordner der Volltexte: Sie wird hineinkopiert.
    let folder = t.dir.path().join("volltexte-endnote");
    std::fs::create_dir_all(&folder).unwrap();
    t.owner.set_fulltext_folder(Some(&folder)).unwrap();
    let found = t.owner.fulltext_link_suggestions(None).unwrap();
    assert_eq!((found.suggestions.len(), found.outside, found.missing), (0, 1, 1));
    assert!(found.outside_files[0].path.ends_with("Meyer 2020.pdf"));
    let copied = t.owner.copy_linked_fulltexts(&[], None).unwrap();
    assert_eq!((copied.copied, copied.reused, copied.assigned), (1, 0, 1));
    let overview = t.owner.fulltext_overview().unwrap();
    assert_eq!(overview.retrieved, 1);
    let first_path = overview.rows.iter().find_map(|r| r.fulltext.as_ref()).unwrap().path.clone();
    assert!(folder.join(&first_path).is_file(), "{first_path}");
    assert!(t.owner.verify_fulltexts().unwrap().is_empty());
    // Das Original in der Bibliothek bleibt, und im Log steht nur der Pfad im Ordner.
    assert!(home.join("Review.Data/PDF/0123456789/Meyer 2020.pdf").is_file());
    let payload = last_payload(&t.owner, "FullTextStatusSet");
    assert_eq!(payload["origin"], "folder");
    assert!(!t.owner.events().unwrap().iter().any(|e| e.payload.to_string().contains("Review.Data")));

    // Kommt die fehlende PDF später in die Bibliothek, findet ein neues Lesen sie; eine gleichnamige Datei
    // mit anderem Inhalt im Ordner wird nicht überschrieben.
    std::fs::write(home.join("Review.Data/PDF/22/b.pdf"), "%PDF-1.4 nachgereicht").unwrap();
    let read = ort_core::library::read(&path, None).unwrap();
    assert_eq!(read.preview().n_found, 2);
    t.owner.link_library(&read).unwrap();
    let found = t.owner.fulltext_link_suggestions(None).unwrap();
    assert_eq!((found.outside, found.missing), (1, 0));
    let other = t.owner.copy_linked_fulltexts(&[found.outside_files[0].record_id], None).unwrap();
    assert_eq!((other.copied, other.assigned), (1, 1));
    assert_eq!(
        std::fs::read_to_string(folder.join(&first_path)).unwrap(),
        "%PDF-1.4 EndNote Review 0123456789/Meyer 2020.pdf"
    );
    assert_eq!(t.owner.fulltext_overview().unwrap().retrieved, 2);

    // Die Verknüpfung bleibt auf diesem Rechner.
    send_package(&t.owner, &t.r1);
    assert_eq!(t.r1.library().unwrap(), None);
    assert!(!step(&t.r1).done);
    t.owner.set_library(None).unwrap();
    assert_eq!(t.owner.fulltext_overview().unwrap().library, None);

    // Solange EndNote die Datei sperrt, sagt die Meldung, was zu tun ist.
    let lock = rusqlite::Connection::open(&path).unwrap();
    lock.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let locked = ort_core::library::read(&path, None).unwrap_err();
    assert!(matches!(locked, Error::Conflict(_)) && locked.to_string().contains("Schließe EndNote"), "{locked}");
    drop(lock);

    // Ältere Bibliotheken nennen die Tabelle `enl_refs`; das Mac-Paket ist ein Ordner mit der Bibliothek.
    let package = t.dir.path().join("Alt.enlp");
    endnote_library(&package, "Alt", "enl_refs", &entries);
    let old = ort_core::library::read(&package, None).unwrap();
    assert_eq!((old.items.len(), old.name.as_str()), (3, "Alt.enlp"));
    assert!(old.bases[0].ends_with("Alt.Data"));
    // Eine Datei mit anderem Aufbau wird abgelehnt und nennt den Ausweg.
    let strange = t.dir.path().join("Fremd.enl");
    rusqlite::Connection::open(&strange).unwrap().execute("CREATE TABLE x (y)", []).unwrap();
    let error = ort_core::library::read(&strange, None).unwrap_err().to_string();
    assert!(error.contains("als XML exportieren"), "{error}");
    std::fs::write(&strange, "kein SQLite, nur Text, der lang genug ist, um keine leere Datenbank zu sein").unwrap();
    assert!(matches!(ort_core::library::read(&strange, None), Err(Error::Invalid(_))));
    assert!(matches!(ort_core::library::read(&t.dir.path().join("fehlt.enl"), None), Err(Error::NotFound(_))));
}

#[test]
fn a_citavi_project_and_its_archive_are_read_and_imported() {
    let t = team_before_fulltext();
    let home = t.dir.path().join("citavi/Projekt");
    let mut entries = library_entries(&t, [&["Meyer 2020.pdf"], &[], &[]]);
    entries.push(LibraryEntry {
        title: "Ein nur in Citavi geführter Artikel über Telemedizin".into(),
        doi: "10.5555/citavi.1".into(),
        year: Some(2021),
        files: vec!["Neu.pdf".into()],
    });
    let path = citavi_project(&home, "Projekt", &entries);
    let read = ort_core::library::read(&path, None).unwrap();
    let preview = read.preview();
    assert_eq!((preview.tool, preview.n_items, preview.n_with_files, preview.n_found), ("citavi", 4, 2, 2));
    let first = &read.items[0];
    // Reihenfolge der Autoren nach `Index`; DOI-Spiegel und Adresse im Netz sind keine Anhänge.
    assert_eq!(first.authors, "Meyer, Anna; Schulz, Bernd K.");
    assert_eq!(first.journal, "Rural Health");
    assert_eq!(first.keywords, "Telemedizin");
    assert_eq!(first.raw["pages"], "33-40");
    assert_eq!(first.raw["ID"], "Meyer2020");
    assert_eq!(first.files, vec!["Meyer 2020.pdf"]);

    // Das Archiv (ZIP mit Projekt und Anhängen) wird in einen Ordner der App entpackt und dort gelesen.
    let archive = t.dir.path().join("Projekt.ctv6archive");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for inner in ["Projekt.ctv6", "Citavi Attachments/Meyer 2020.pdf", "Citavi Attachments/Neu.pdf"] {
        zip.start_file(inner, options).unwrap();
        std::io::Write::write_all(&mut zip, &std::fs::read(home.join(inner)).unwrap()).unwrap();
    }
    zip.start_file("../draussen.txt", options).unwrap();
    zip.finish().unwrap();
    let unpack = t.dir.path().join("entpackt");
    std::fs::create_dir_all(&unpack).unwrap();
    std::fs::write(unpack.join("alt.txt"), "vom letzten Mal").unwrap();
    assert!(ort_core::library::read(&archive, None).is_err());
    let packed = ort_core::library::read(&archive, Some(&unpack)).unwrap();
    assert_eq!((packed.items.len(), packed.preview().n_found, packed.name.as_str()), (4, 2, "Projekt.ctv6archive"));
    assert!(!unpack.join("alt.txt").exists() && !t.dir.path().join("draussen.txt").exists());

    // Als Import: Bekannte Einträge sind exakte Dubletten, der neue kommt dazu; die Dateien sind gemerkt.
    let unique = |review: &Review| review.import_summary().unwrap().n_unique;
    let before = unique(&t.owner);
    let from = ImportSource { source: "Citavi".into(), origin: "other".into(), ..Default::default() };
    assert!(matches!(t.r1.import_library(read.clone(), &from), Err(Error::Forbidden(_))));
    let batch = t.owner.import_library(read.clone(), &from).unwrap();
    assert_eq!(
        (batch.format.as_str(), batch.filename.as_str(), batch.status.as_str()),
        ("citavi", "Projekt.ctv6", "done")
    );
    assert_eq!((batch.n_records, batch.n_duplicates), (4, 3));
    assert_eq!(unique(&t.owner), before + 1);
    assert_eq!(last_payload(&t.owner, "RecordsImported")["format"], "citavi");
    assert_eq!(t.owner.fulltext_overview().unwrap().links, 2);
    // Kein Pfad dieses Rechners im Log, und die anderen bekommen den Import wie jeden anderen.
    assert!(!t.owner.events().unwrap().iter().any(|e| e.payload.to_string().contains("Citavi Attachments")));
    assert!(send_package(&t.owner, &t.r1).rejected.is_empty());
    assert_eq!(unique(&t.r1), before + 1);
    assert_eq!(t.r1.fulltext_overview().unwrap().links, 0);

    // Liegt der Ordner der Anhänge schon im verknüpften Ordner, wird vorgeschlagen statt kopiert.
    t.owner.set_fulltext_folder(Some(&home)).unwrap();
    let found = t.owner.fulltext_link_suggestions(None).unwrap();
    assert_eq!((found.suggestions.len(), found.outside), (1, 0));
    assert_eq!(found.suggestions[0].path, "Citavi Attachments/Meyer 2020.pdf");
    assert!(t.owner.copy_linked_fulltexts(&[], None).is_err());

    let strange = t.dir.path().join("Fremd.ctv6");
    rusqlite::Connection::open(&strange).unwrap().execute("CREATE TABLE x (y)", []).unwrap();
    assert!(ort_core::library::read(&strange, None).unwrap_err().to_string().contains("als BibTeX exportieren"));
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        match entry.path().is_dir() {
            true => copy_dir(&entry.path(), &to.join(entry.file_name())),
            false => std::fs::copy(entry.path(), to.join(entry.file_name())).map(|_| ()).unwrap(),
        }
    }
}

#[test]
fn a_library_linked_for_the_team_keeps_its_pdfs_and_everyone_reads_their_own_copy() {
    let t = team_before_fulltext();
    let home = t.dir.path().join("endnote-team");
    let entries = library_entries(&t, [&["0123456789/Meyer 2020.pdf"], &["22/b.pdf"], &[]]);
    let path = endnote_library(&home, "Review", "refs", &entries);
    let read = ort_core::library::read(&path, None).unwrap();

    // Die Leitung verknüpft: Im Log stehen Programm und Dateiname, kein Pfad dieses Rechners.
    t.owner.set_library(Some(&path)).unwrap();
    t.owner.remember_library(&read).unwrap();
    t.owner.link_library(&read).unwrap();
    assert_eq!(last_payload(&t.owner, "LibraryLinked"), json!({"tool": "endnote", "name": "Review.enl"}));
    let n = t.owner.events().unwrap().len();
    t.owner.remember_library(&read).unwrap();
    assert_eq!(t.owner.events().unwrap().len(), n, "erneutes Lesen schreibt nichts");
    let overview = t.owner.fulltext_overview().unwrap();
    assert_eq!(overview.team_library.unwrap().name, "Review.enl");

    // Die Dateien bleiben in der Bibliothek, wie bei Zotero: zugeordnet wird ohne Ordner und ohne Kopie.
    let found = t.owner.fulltext_link_suggestions(None).unwrap();
    assert_eq!((found.suggestions.len(), found.outside, found.missing), (2, 0, 0));
    assert!(found.suggestions.iter().all(|s| s.origin == "library" && s.basis == "library"));
    let list: Vec<Assign> =
        found.suggestions.iter().map(|s| Assign { record_id: s.record_id, path: s.path.clone() }).collect();
    assert_eq!(t.owner.assign_from_library(&list).unwrap(), 2);
    let payload = last_payload(&t.owner, "FullTextStatusSet");
    assert_eq!((payload["origin"].as_str(), payload["tool"].as_str()), (Some("library"), Some("endnote")));
    assert!(payload["path"].as_str().unwrap().starts_with("PDF/"), "{payload}");
    let local = home.to_string_lossy().to_string();
    assert!(!t.owner.events().unwrap().iter().any(|e| e.payload.to_string().contains(&local)));
    let overview = t.owner.fulltext_overview().unwrap();
    assert_eq!(overview.retrieved, 2);
    let record = list[0].record_id;
    assert!(t.owner.read_fulltext(&record, None).unwrap().starts_with(b"%PDF"));
    assert!(t.owner.verify_fulltexts().unwrap().is_empty());
    assert!(t.owner.fulltext_link_suggestions(None).unwrap().suggestions.is_empty(), "nichts zweimal");
    // Ein Pfad aus der Bibliothek hinaus wird abgewiesen.
    for bad in ["/etc/passwd", "../x.pdf"] {
        assert!(t.owner.assign_from_library(&[Assign { record_id: record, path: bad.into() }]).is_err(), "{bad}");
    }

    // Eine zweite Person sieht die Zuordnung, hat die Datei aber erst mit ihrer eigenen Kopie der Bibliothek.
    send_package(&t.owner, &t.r1);
    let theirs = t.r1.fulltext_overview().unwrap();
    assert_eq!((theirs.retrieved, theirs.library.clone()), (2, None));
    assert_eq!(theirs.team_library.unwrap().tool, "endnote");
    assert!(theirs.rows.iter().filter(|r| r.fulltext.is_some()).all(|r| r.file == "missing"));
    let missing = t.r1.read_fulltext(&record, None).unwrap_err();
    assert!(missing.to_string().contains("Verknüpfe deine Kopie"), "{missing}");
    let copy = t.dir.path().join("endnote-kopie");
    copy_dir(&home, &copy);
    let their_path = copy.join("Review.enl");
    let their_read = ort_core::library::read(&their_path, None).unwrap();
    let n = t.r1.events().unwrap().len();
    t.r1.set_library(Some(&their_path)).unwrap();
    t.r1.remember_library(&their_read).unwrap();
    assert_eq!(t.r1.events().unwrap().len(), n, "nur die Leitung verknüpft für das Team");
    assert_eq!(t.r1.read_fulltext(&record, None).unwrap(), t.owner.read_fulltext(&record, None).unwrap());
    assert!(t.r1.fulltext_overview().unwrap().rows.iter().filter(|r| r.fulltext.is_some()).all(|r| r.file == "ok"));
    // Eine andere Datei unter demselben Namen fällt an der Prüfsumme auf.
    std::fs::write(copy.join("Review.Data/PDF/0123456789/Meyer 2020.pdf"), "%PDF-1.4 andere Fassung").unwrap();
    assert!(matches!(t.r1.read_fulltext(&record, None), Err(Error::Integrity(_))));
    assert_eq!(t.r1.verify_fulltexts().unwrap().len(), 1);

    // Ohne Verknüpfung für das Team (ein Export) bleibt es beim Kopieren in den Ordner.
    assert!(t.r2.assign_from_library(&list).is_err());
}

#[test]
fn records_come_from_zotero_and_by_hand() {
    let t = Team::new();
    let answer = json!([
        {"key": "AAAAAAA1", "data": {"itemType": "journalArticle", "title": "Telemedicine in rural care",
            "creators": [{"creatorType": "author", "lastName": "Meyer", "firstName": "Anna"},
                         {"creatorType": "editor", "lastName": "Nicht", "firstName": "Dabei"},
                         {"creatorType": "author", "name": "WHO"}],
            "date": "2020-03-01", "publicationTitle": "Rural Health", "volume": "12", "issue": "3", "pages": "33-40",
            "DOI": "https://doi.org/10.1000/TELE.1", "abstractNote": "Ein Abstract.", "extra": "PMID: 31248886\nx: y",
            "tags": [{"tag": "Telemedicine"}, {"tag": "Rural"}], "url": "https://example.org/a"}},
        {"key": "AAAAAAA2", "data": {"itemType": "report", "title": "Bericht ohne DOI", "date": "2019", "extra": "DOI: 10.1000/rep.2"}},
        {"key": "AAAAAAA3", "data": {"itemType": "attachment", "title": "Meyer 2020.pdf", "parentItem": "AAAAAAA1"}},
        {"key": "AAAAAAA4", "data": {"itemType": "note", "note": "Notiz"}}
    ]);
    let items = ort_core::library::zotero_items(&answer);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].authors, "Meyer, Anna; WHO");
    assert_eq!(
        (items[0].year, items[0].journal.as_str(), items[0].pmid.as_str()),
        (Some(2020), "Rural Health", "31248886")
    );
    assert_eq!((items[0].doi.as_str(), items[1].doi.as_str()), ("10.1000/tele.1", "10.1000/rep.2"));
    assert_eq!(items[0].keywords, "Telemedicine; Rural");
    assert_eq!((items[0].raw["ID"].as_str(), items[0].raw["number"].as_str()), (Some("AAAAAAA1"), Some("3")));

    let from =
        |source: &str| serde_json::from_value::<ImportSource>(json!({"source": source, "origin": "other"})).unwrap();
    let before = t.owner.import_summary().unwrap().n_unique;
    let batch = t.owner.import_zotero("Review › Treffer", &answer, &from("Zotero")).unwrap();
    assert_eq!(
        (batch.status.as_str(), batch.format.as_str(), batch.n_records, batch.n_duplicates),
        ("done", "zotero", 2, 0)
    );
    // Noch einmal dasselbe: alles Dubletten.
    assert_eq!(t.owner.import_zotero("Review › Treffer", &answer, &from("Zotero")).unwrap().n_duplicates, 2);
    assert_eq!(t.owner.import_summary().unwrap().n_unique, before + 2);
    assert!(t.r1.import_zotero("x", &answer, &from("Zotero")).is_err(), "nur die Leitung importiert");

    // Von Hand: ein Eintrag mit Titel; die DOI wird wie sonst vereinheitlicht und als Dublette erkannt.
    let entry = |title: &str, doi: &str| {
        serde_json::from_value::<ort_core::library::ManualRecord>(
            json!({"title": title, "authors": "Okafor, N.", "year": 2021, "doi": doi}),
        )
        .unwrap()
    };
    assert!(t.owner.add_record(&entry("  ", ""), &from("Handsuche")).is_err());
    let added = t
        .owner
        .add_record(&entry("Ein Fund aus der Handsuche", "https://doi.org/10.1000/HAND.1"), &from("Handsuche"))
        .unwrap();
    assert_eq!((added.format.as_str(), added.n_records, added.n_duplicates), ("manual", 1, 0));
    assert_eq!(
        t.owner
            .add_record(&entry("Ein Fund aus der Handsuche", "10.1000/hand.1"), &from("Handsuche"))
            .unwrap()
            .n_duplicates,
        1
    );
    assert!(t.r1.add_record(&entry("Nicht erlaubt", ""), &from("Handsuche")).is_err());
    assert_eq!(t.owner.import_summary().unwrap().n_unique, before + 3, "die Dublette zählt nicht");
}

#[test]
fn a_jabref_library_finds_its_files_in_the_folders_it_names() {
    let t = team_before_fulltext();
    let home = t.dir.path().join("jabref");
    std::fs::create_dir_all(home.join("pdfs")).unwrap();
    let rows = t.owner.fulltext_overview().unwrap().rows;
    std::fs::write(home.join("pdfs/a.pdf"), "%PDF-1.4 a").unwrap();
    let bib = format!(
        "@Article{{a, title = {{{}}}, doi = {{{}}}, file = {{:a.pdf:PDF}}}}\n@Article{{b, title = {{{}}}, file = {{:fehlt.pdf:PDF}}}}\n\n@Comment{{jabref-meta: fileDirectory:pdfs;}}\n",
        rows[0].title, rows[0].doi, rows[1].title
    );
    let path = home.join("literatur.bib");
    std::fs::write(&path, bib).unwrap();
    let read = ort_core::library::read(&path, None).unwrap();
    let preview = read.preview();
    assert_eq!((preview.tool, preview.n_items, preview.n_with_files, preview.n_found), ("jabref", 2, 2, 1));
    assert_eq!(t.owner.link_library(&read).unwrap().n_matched, 2);
    t.owner.set_fulltext_folder(Some(&home)).unwrap();
    let found = t.owner.fulltext_link_suggestions(None).unwrap();
    assert_eq!((found.suggestions.len(), found.missing), (1, 1));
    assert_eq!(found.suggestions[0].path, "pdfs/a.pdf");
    // Auch eine Exportdatei lässt sich verknüpfen und später neu lesen.
    let ris = home.join("export.ris");
    std::fs::write(&ris, format!("TY  - JOUR\nTI  - {}\nL1  - pdfs/a.pdf\nER  - \n", rows[0].title)).unwrap();
    assert_eq!(t.owner.set_library(Some(&ris)).unwrap().unwrap().tool, "export");
    assert_eq!(ort_core::library::read(&ris, None).unwrap().preview().n_found, 1);
    assert!(t.owner.set_library(Some(&home.join("bild.png"))).is_err());
}

#[test]
fn the_lead_hands_out_fulltexts_in_a_sealed_file() {
    let t = team_with_fulltexts();
    send_package(&t.owner, &t.r1);
    send_package(&t.owner, &t.r2);
    let out = t.dir.path().join("volltexte.ortfiles");
    let only_r1 = FilesSpec { recipients: vec![t.r1.me().actor_id], only_new: false };
    assert_eq!(t.owner.fulltext_files_preview().unwrap().n_retrieved, 4);
    let written = t.owner.write_fulltext_files(&only_r1, &out, &|_| None).unwrap();
    assert_eq!((written.n_files, written.skipped.len()), (4, 0));
    assert_eq!(t.owner.fulltext_files_preview().unwrap().n_sent, 4);
    // Lesbar ist nur die Kopfzeile; keine PDF steht offen in der Datei.
    let bytes = std::fs::read(&out).unwrap();
    assert!(!bytes.windows(5).any(|w| w == b"%PDF-"));
    // Nur wer genannt ist, öffnet sie, und nur eine Mitarbeiterin des Reviews.
    let r2_dir = t.dir.path().join("r2-erhalten");
    assert!(matches!(t.r2.receive_fulltext_files(&out, &r2_dir), Err(Error::Forbidden(_))));
    assert!(t.r2.fulltext_files_preview().is_err());

    let r1_dir = t.dir.path().join("r1-erhalten");
    let got = t.r1.receive_fulltext_files(&out, &r1_dir).unwrap();
    assert_eq!((got.n_files, got.n_new, got.n_known, got.rejected.len()), (4, 4, 0, 0));
    let overview = t.r1.fulltext_overview().unwrap();
    assert_eq!(overview.received, 4);
    assert!(overview.rows.iter().all(|r| r.file == "received"));
    // Ohne eigenen Ordner liest r1 die Volltexte, geprüft gegen die Prüfsumme aus dem Log.
    let row = overview.rows[0].clone();
    let path = t.dir.path().join("volltexte").join(&row.fulltext.as_ref().unwrap().path);
    assert_eq!(t.r1.read_fulltext(&row.record_id, None).unwrap(), std::fs::read(&path).unwrap());
    assert_eq!(t.r1.receive_fulltext_files(&out, &r1_dir).unwrap().n_known, 4);
    assert!(!t.r1.events().unwrap().iter().any(|e| e.payload.to_string().contains("erhalten")));

    // Nachlieferung: Nur ein ersetzter Volltext kommt neu.
    assert!(t.owner.write_fulltext_files(&FilesSpec { only_new: true, ..only_r1.clone() }, &out, &|_| None).is_err());
    std::fs::write(&path, "%PDF-1.4 bessere Fassung aus der Fernleihe").unwrap();
    let name = row.fulltext.as_ref().unwrap().path.clone();
    t.owner.assign_fulltexts(&[Assign { record_id: row.record_id, path: name }]).unwrap();
    let later = t.dir.path().join("nachlieferung.ortfiles");
    let spec = FilesSpec { only_new: true, ..FilesSpec::default() };
    let written = t.owner.write_fulltext_files(&spec, &later, &|_| None).unwrap();
    assert_eq!((written.n_files, written.recipients.len()), (1, 3));
    // Erst mit dem neuen Paket kennt r1 die neue Prüfsumme; vorher bleibt die Datei draußen.
    let early = t.r1.receive_fulltext_files(&later, &r1_dir).unwrap();
    assert_eq!((early.n_new, early.rejected.len()), (0, 1));
    send_package(&t.owner, &t.r1);
    assert_eq!(t.r1.receive_fulltext_files(&later, &r1_dir).unwrap().n_new, 1);
    assert_eq!(t.r1.read_fulltext(&row.record_id, None).unwrap(), std::fs::read(&path).unwrap());

    // Abgeschnitten oder verändert lässt sich die Datei nicht öffnen.
    let bytes = std::fs::read(&later).unwrap();
    let cut = t.dir.path().join("kaputt.ortfiles");
    std::fs::write(&cut, &bytes[..bytes.len() - 10]).unwrap();
    assert!(matches!(t.r1.receive_fulltext_files(&cut, &r1_dir), Err(Error::Integrity(_))));
    let mut changed = bytes.clone();
    let last = changed.len() - 1;
    changed[last] ^= 1;
    std::fs::write(&cut, &changed).unwrap();
    assert!(matches!(t.r1.receive_fulltext_files(&cut, &r1_dir), Err(Error::Integrity(_))));
    // Der Leser im Team darf lesen, aber nicht verteilen.
    assert!(t.viewer.write_fulltext_files(&FilesSpec::default(), &cut, &|_| None).is_err());
}

/// Zahlen einer Ebene des Flussdiagramms: Eingang, geprüft, eingeschlossen, ausgeschlossen, offen.
fn level_numbers(level: &Level) -> (i64, i64, i64, i64, i64) {
    (level.input, level.assessed, level.included, level.excluded, level.open)
}

#[test]
fn report_adds_up_at_every_step_and_keeps_blind_decisions_out() {
    let t = team_before_fulltext();
    // Vor dem Volltext: Die Ebene steht schon da und zeigt, was auf die Beschaffung wartet.
    let report = t.owner.report().unwrap();
    let flow = &report.flow;
    assert_eq!(report.problems, Vec::<String>::new());
    assert_eq!((flow.identified, flow.exact_duplicates, flow.resolved_duplicates, flow.unique), (6, 2, 0, 4));
    assert_eq!(flow.levels.iter().map(|l| l.key.as_str()).collect::<Vec<_>>(), ["title_abstract", "fulltext"]);
    assert_eq!(level_numbers(&flow.levels[0]), (4, 4, 4, 0, 0));
    assert_eq!(level_numbers(&flow.levels[1]), (4, 0, 0, 0, 0));
    assert_eq!(flow.levels[1].retrieval, Some(Retrieval { sought: 4, unavailable: 0, open: 4, waiting: 0 }));
    assert_eq!((flow.included, flow.complete), (Some(0), false));
    assert!(report.svg.contains("Volltext gesucht: 4") && report.svg.contains("Beschaffung offen: 4"));
    assert!(report.svg.contains("vorläufig"));

    // Drei Volltexte liegen vor, einer ist nicht beschaffbar.
    let rows = t.owner.fulltext_overview().unwrap().rows;
    t.owner.set_fulltext_unavailable(&rows[3].record_id, "Fernleihe erfolglos").unwrap();
    retrieve_fulltexts(&t);
    let waiting = t.owner.report().unwrap().flow.levels[1].retrieval.clone();
    assert_eq!(waiting, Some(Retrieval { sought: 4, unavailable: 1, open: 0, waiting: 3 }));

    // Volltext: einmal einig drin, einmal einig draußen mit verschiedenen Gründen, einmal uneins.
    let stage = open(&t, "fulltext", |_| {});
    let records = order_of(&t.owner, &stage.id);
    let (a, b, c) = (records[0].as_str(), records[1].as_str(), records[2].as_str());
    type Votes<'a> = [(&'a str, Option<&'a str>); 3];
    let plan: [(&Review, Votes); 2] = [
        (&t.r1, [("include", None), ("exclude", Some("E2")), ("include", None)]),
        (&t.r2, [("include", None), ("exclude", Some("E1")), ("exclude", Some("E2"))]),
    ];
    for (reviewer, votes) in plan {
        for (record, (decision, reason)) in [a, b, c].into_iter().zip(votes) {
            reviewer.cast_vote(&stage.id, record, decision, reason, &[], "").unwrap();
        }
        send_return(reviewer, &t.owner);
    }
    // Solange die Stufe verblindet ist, zählt alles als offen, auch bei der Leitung.
    for review in [&t.owner, &t.r1] {
        let report = review.report().unwrap();
        let level = &report.flow.levels[1];
        assert_eq!(report.problems, Vec::<String>::new());
        assert_eq!((level_numbers(level), level.blinded), ((4, 3, 0, 0, 3), 3));
        assert!(level.reasons.is_empty());
        assert!(report.methods.contains("noch verblindet"));
        assert!(!report.methods.contains("Ausschlussgründe"));
        assert_eq!(review.report_file("excluded").unwrap().content.lines().count(), 2, "nur der nicht beschaffte");
        assert_eq!(review.report_file("included").unwrap().content, "");
    }

    // Nach dem Entblinden ist ein Eintrag im Konflikt; die Klärung schließt ihn mit Grund aus.
    t.owner.unblind_stage(&stage.id).unwrap();
    let open_conflict = t.owner.report().unwrap();
    assert_eq!(level_numbers(&open_conflict.flow.levels[1]), (4, 3, 1, 1, 1));
    assert_eq!(open_conflict.problems, Vec::<String>::new());
    t.owner.record_consensus(&stage.id, c, "exclude", "", Some("E2"), &[], "").unwrap();
    assert!(t.owner.close_stage(&stage.id).unwrap().gate.unwrap().passed);

    send_package(&t.owner, &t.viewer);
    for review in [&t.owner, &t.viewer] {
        let report = review.report().unwrap();
        let flow = &report.flow;
        assert_eq!(report.problems, Vec::<String>::new());
        let level = &flow.levels[1];
        assert_eq!(level_numbers(level), (4, 3, 1, 2, 0));
        assert_eq!(level.retrieval, Some(Retrieval { sought: 4, unavailable: 1, open: 0, waiting: 0 }));
        // Verschiedene Gründe ohne Klärung: Es gilt der, der in den Kriterien zuerst steht.
        let reasons: Vec<_> = level.reasons.iter().map(|r| (r.code.as_str(), r.text.as_str(), r.n)).collect();
        assert_eq!(reasons, [("E1", "Falsche Population", 1), ("E2", "Keine Primärstudie", 1)]);
        assert_eq!((flow.included, flow.complete), (Some(1), true));
        for text in [
            "Identifiziert: 6 Einträge",
            "Test: 6",
            "Vor der Auswahl entfernt: 2",
            "Titel/Abstract: 4 geprüft",
            "Volltext gesucht: 4",
            "Nicht beschaffbar: 1",
            "Volltext-Screening: 3 geprüft",
            "Ausgeschlossen: 2",
            "E1 Falsche Population: 1",
            "Eingeschlossen: 1 Quelle<",
        ] {
            assert!(report.svg.contains(text), "{text} fehlt im Diagramm");
        }
        assert!(!report.svg.contains("vorläufig"));
        assert_eq!(report.n_excluded_rows, 3);
    }

    // Die Anhänge: Ausschlüsse mit Grund, Eingeschlossene als RIS, Suche, Methoden.
    let file = |kind: &str| t.viewer.report_file(kind).unwrap();
    let csv = file("excluded");
    assert_eq!(csv.filename, "ausgeschlossene-volltexte.csv");
    let lines: Vec<&str> = csv.content.lines().collect();
    assert_eq!(lines.len(), 4);
    let line_of = |id: &str| lines.iter().find(|l| l.starts_with(id)).unwrap().to_string();
    assert!(line_of(b).ends_with("Volltext-Screening,excluded,E1,Falsche Population"));
    assert!(line_of(c).ends_with("Volltext-Screening,excluded,E2,Keine Primärstudie"));
    assert!(line_of(&rows[3].record_id.to_string()).ends_with("not_retrieved,,Fernleihe erfolglos"));
    let included = ort_core::import::parse_ris(&file("included").content);
    let title_of_a = rows.iter().find(|r| r.record_id.to_string() == a).unwrap().title.clone();
    assert_eq!(included.iter().map(|i| i.title.clone()).collect::<Vec<_>>(), [title_of_a]);
    let appendix = file("search").content;
    assert!(appendix.contains("## MEDLINE (Ovid)") && appendix.contains("(headache OR migraine) AND adult"));
    assert!(appendix.contains("Tag der Suche: 19.11.2026"));
    assert!(appendix.contains("Importe ohne festgehaltene Suche"), "die Testimporte nennen keine Suche");
    let methods = file("methods").content;
    for text in [
        "Vorlage „JBI Scoping Review“ (Version 1)",
        "## Titel/Abstract",
        "mindestens 2 Personen unabhängig bewertet",
        "Übereinstimmung vor der Klärung: 100,0 % (4 von 4",
        "## Volltext-Screening",
        "Übereinstimmung vor der Klärung: 66,7 % (2 von 3",
        "Über 1 Eintrag wurde in der Klärung entschieden",
        "1 war nicht beschaffbar",
        "- E1 Falsche Population: 1",
        "„Pilot Titel/Abstract“ wurde von der Leitung ohne erfülltes Gate freigegeben: Pilot entfällt",
        "1 Eintrag wurde eingeschlossen.",
    ] {
        assert!(methods.contains(text), "{text} fehlt in\n{methods}");
    }
    assert!(!methods.contains("vorläufig"));
    assert!(file("diagram").content.starts_with("<svg"));
    assert!(matches!(t.owner.report_file("alles"), Err(Error::Invalid(_))));
}

#[test]
fn abbreviated_selection_is_named_as_a_limitation() {
    let t = Team::new();
    let stage = t.open_stage(|p| {
        p.blind = false;
        p.min_reviewers = 1;
        p.decision_rule = Some("single_verified".into());
        p.verify = Some(Verify {
            scope: "sample".into(),
            percent: Some(20),
            seed: Some(7),
            records: vec![],
            origin: String::new(),
        });
    });
    let report = t.owner.report().unwrap();
    assert_eq!(report.problems, Vec::<String>::new());
    assert_eq!(level_numbers(&report.flow.levels[0]), (4, 4, 0, 0, 4));
    assert_eq!(report.flow.levels[0].key, stage.id.to_string(), "im freien Ablauf ist jede Stufe eine Ebene");
    assert!(report.methods.contains("Das Review lief ohne feste Vorlage."));
    assert!(report.methods.contains("## Abweichungen und Limitationen"));
    assert!(report.methods.contains("eine Zufallsstichprobe von 20 % der Ausschlüsse"));
    assert!(report.methods.contains("Einschlüsse wurden nicht doppelt bewertet"));
    assert!(report.search_appendix.contains("Es ist keine Suche festgehalten."));
}

/// Treffer einer Zitationssuche: Der erste ist schon da (gleiche DOI), zwei sind neu.
const CITATIONS: &str = "TY  - JOUR
AU  - Lee, Min
TI  - Large language models for symptom extraction
PY  - 2020
DO  - 10.1000/llm2020
ER  -

TY  - JOUR
AU  - Novak, Petra
TI  - Two-year outcomes after rule-based triage of migraine
PY  - 2022
DO  - 10.1000/followup
ER  -

TY  - RPRT
AU  - Weber, Ida
TI  - Headache services in rural regions
PY  - 2018
ER  -
";

#[test]
fn citation_search_runs_as_a_further_round_and_bundles_count_once() {
    let t = team_with_fulltexts();
    let close = |stage: &StageView| {
        t.owner.unblind_stage(&stage.id).unwrap();
        assert!(t.owner.close_stage(&stage.id).unwrap().gate.unwrap().passed);
    };
    let ft = open(&t, "fulltext", |_| {});
    vote_all(&t, &ft.id, &["include"; 4], &["include"; 4]);
    close(&ft);
    assert_eq!(states(&t.owner)["bundling"], "locked", "erst die Zitationssuche");
    let check = |station_key: &str, key: &str| {
        station(&t.owner, station_key).checks.into_iter().find(|c| c.check == key).unwrap()
    };
    assert_eq!(check("citation_search", "citation_search_documented").passed, Some(false));

    // Die Zitationssuche wird wie jede Suche festgehalten; ihr Import bringt zwei neue Einträge.
    let found = search(
        "Zitationssuche",
        json!({"origin": "citation", "platform": "", "query": "Literaturverzeichnisse", "hits": 3}),
    );
    let made = t.owner.publish_search(&found).unwrap();
    let pending = check("citation_search", "citation_search_documented");
    assert_eq!(
        (pending.passed, pending.detail.as_str()),
        (Some(false), "Treffer einer Suche noch nicht eingelesen"),
        "festgehalten, aber noch nichts eingelesen"
    );
    // Eine Suche ohne Treffer braucht keinen Import.
    t.owner.publish_search(&search("Vorwärtssuche", json!({"origin": "citation", "hits": 0}))).unwrap();
    assert_eq!(check("citation_search", "citation_search_documented").passed, Some(false));
    let from = ImportSource { search_id: Some(made.id), ..ImportSource::default() };
    let batch = t.owner.import_file_with("zitationen.ris", CITATIONS, &from).unwrap();
    assert_eq!((batch.n_records, batch.n_duplicates), (3, 1), "{}", batch.error);
    assert_eq!(check("citation_search", "citation_search_documented").passed, Some(true));
    let unassigned = check("citation_search", "all_records_assigned");
    assert_eq!((unassigned.passed, unassigned.detail.as_str()), (Some(false), "2 ohne Runde"));
    let report = t.owner.report().unwrap();
    assert_eq!(report.problems, Vec::<String>::new());
    assert_eq!((report.flow.other_identified, report.flow.levels[0].not_assigned, report.flow.complete), (3, 2, false));

    // Zweiter Durchlauf: Jede Station bekommt nur, was neu ist.
    let ta = open(&t, "title_abstract", |_| {});
    assert_eq!((ta.round, ta.n_records), (2, 2));
    vote_all(&t, &ta.id, &["include"; 2], &["include"; 2]);
    close(&ta);
    assert!(t
        .owner
        .open_stage(&t.owner.stage_defaults("title_abstract").unwrap())
        .unwrap_err()
        .to_string()
        .contains("nichts Neues"));
    assert_eq!(check("fulltext_retrieval", "all_fulltext_status").detail, "4 von 6 beschafft, 0 nicht beschaffbar");
    retrieve_fulltexts(&t);
    let ft2 = open(&t, "fulltext", |_| {});
    assert_eq!((ft2.round, ft2.n_records), (2, 2), "die vier aus Runde 1 liegen nicht noch einmal vor");
    let new = order_of(&t.owner, &ft2.id);
    for reviewer in [&t.r1, &t.r2] {
        reviewer.cast_vote(&ft2.id, &new[0], "include", None, &[], "").unwrap();
        reviewer.cast_vote(&ft2.id, &new[1], "exclude", Some("E1"), &[], "").unwrap();
        send_return(reviewer, &t.owner);
    }
    close(&ft2);
    assert_eq!(states(&t.owner)["citation_search"], "done");

    // Der Zweig „andere Quellen“ im Diagramm.
    let report = t.owner.report().unwrap();
    let flow = &report.flow;
    assert_eq!(report.problems, Vec::<String>::new());
    assert_eq!((flow.identified, flow.exact_duplicates, flow.unique, flow.other_identified), (9, 3, 6, 3));
    assert_eq!((level_numbers(&flow.levels[0]), flow.levels[0].rounds), ((6, 6, 6, 0, 0), 2));
    assert_eq!((level_numbers(&flow.levels[1]), flow.levels[1].rounds), ((6, 6, 5, 1, 0), 2));
    assert_eq!((flow.levels[1].other_assessed, flow.levels[1].other_included), (2, 1));
    assert!(flow.complete);
    for text in [
        "Datenbanken und Register: 6",
        "Andere Quellen: 3",
        "Zitationssuche: 3",
        "Identifiziert: 9 Einträge",
        "aus anderen Quellen: 2",
        "Einträge aus anderen Quellen: 1",
        "<polyline",
    ] {
        assert!(report.svg.contains(text), "{text} fehlt im Diagramm");
    }
    assert!(report.methods.contains("Davon stammen 3 aus der Zitationssuche"));

    // Bündeln: Zwei Einträge derselben Studie zählen als eine Quelle.
    let list = t.owner.sources().unwrap();
    assert_eq!((list.n_records, list.n_sources, list.n_without_type, list.complete), (5, 5, 5, true));
    assert_eq!(list.level.as_deref(), Some("Volltext-Screening"));
    let ids: Vec<Uuid> = list.sources.iter().map(|s| s.id).collect();
    let (a, b, c) = (ids[0], ids[1], ids[2]);
    assert!(matches!(t.r1.link_study(None, "", &[a, b], &a), Err(Error::Forbidden(_))));
    assert!(matches!(t.owner.link_study(None, "", &[a], &a), Err(Error::Invalid(_))));
    assert!(matches!(t.owner.link_study(None, "", &[a, b], &c), Err(Error::Invalid(_))));
    let study = t.owner.link_study(None, "Kohorte Prag", &[a, b], &b).unwrap();
    assert!(matches!(t.owner.link_study(None, "", &[b, c], &c), Err(Error::Conflict(_))), "b ist schon gebündelt");
    let list = t.owner.sources().unwrap();
    assert_eq!((list.n_records, list.n_sources), (5, 4));
    let bundle = list.sources.iter().find(|s| s.study_id == Some(study)).unwrap();
    assert_eq!((bundle.id, bundle.label.as_str(), bundle.records.len()), (b, "Kohorte Prag", 2));
    assert!(bundle.records[0].primary && !bundle.records[1].primary);

    // Quellenart: Das Gate verlangt sie für jede Quelle, die Vorlage nennt die Auswahl.
    assert_eq!(check("bundling", "source_types_set").detail, "4 von 4 ohne Quellenart");
    assert!(matches!(t.owner.set_source_type(&ids, "roman"), Err(Error::Invalid(_))));
    assert!(matches!(t.r1.set_source_type(&ids, "review"), Err(Error::Forbidden(_))));
    t.owner.set_source_type(&ids, "primary_study").unwrap();
    t.owner.set_source_type(&[c], "review").unwrap();
    assert_eq!(states(&t.owner)["bundling"], "done");

    // Bericht und Dateien zählen Quellen; alle im Team sehen dasselbe.
    send_package(&t.owner, &t.viewer);
    let report = t.viewer.report().unwrap();
    assert_eq!(report.problems, Vec::<String>::new());
    assert_eq!((report.flow.included, report.flow.included_sources), (Some(5), Some(4)));
    let kinds: Vec<(&str, i64)> = report.flow.source_types.iter().map(|k| (k.label.as_str(), k.n)).collect();
    assert_eq!(kinds, [("Primärstudie", 3), ("Review oder Evidenzsynthese", 1)]);
    for text in ["Eingeschlossen: 4 Quellen", "Einträge darin: 5", "Primärstudie: 3"] {
        assert!(report.svg.contains(text), "{text} fehlt im Diagramm");
    }
    assert!(report.methods.contains("Gezählt werden 4 Quellen."));
    let csv = t.viewer.report_file("sources").unwrap();
    assert_eq!(csv.filename, "eingeschlossene-quellen.csv");
    let lines: Vec<&str> = csv.content.lines().skip(1).collect();
    assert_eq!(lines.len(), 5, "je Eintrag eine Zeile");
    let bundled: Vec<&&str> = lines.iter().filter(|l| l.contains("Kohorte Prag")).collect();
    assert_eq!(bundled.len(), 2);
    assert_eq!(bundled[0].split(',').next(), bundled[1].split(',').next(), "dieselbe Nummer der Quelle");
    assert!(bundled[0].contains(",primary,yes,") && bundled[1].contains(",companion,yes,"));
    assert_eq!(t.viewer.report_file("included").unwrap().content.matches("TY  - ").count(), 5);

    // Aufgelöst zählt wieder jeder Eintrag für sich.
    assert!(matches!(t.r1.dissolve_study(&study), Err(Error::Forbidden(_))));
    t.owner.dissolve_study(&study).unwrap();
    assert_eq!(t.owner.sources().unwrap().n_sources, 5);
    assert!(matches!(t.owner.dissolve_study(&study), Err(Error::NotFound(_))));
    assert!(t.owner.verify_chain().unwrap().ok);
}

/// Auswahl abgeschlossen, Zitationssuche übersteuert, jede der vier Quellen hat eine Quellenart:
/// drei Primärstudien und ein Review.
fn team_before_charting() -> Team {
    let t = team_with_fulltexts();
    let ft = open(&t, "fulltext", |_| {});
    vote_all(&t, &ft.id, &["include"; 4], &["include"; 4]);
    t.owner.unblind_stage(&ft.id).unwrap();
    assert!(t.owner.close_stage(&ft.id).unwrap().gate.unwrap().passed);
    t.owner.override_gate("citation_search", "Keine Zitationssuche in diesem Review").unwrap();
    let ids: Vec<Uuid> = t.owner.sources().unwrap().sources.iter().map(|s| s.id).collect();
    t.owner.set_source_type(&ids[..3], "primary_study").unwrap();
    t.owner.set_source_type(&ids[3..], "review").unwrap();
    assert_eq!(states(&t.owner)["bundling"], "done");
    t
}

fn charting_form(extra: serde_json::Value) -> serde_json::Value {
    let mut data = json!({
        "purpose": "charting", "name": "Charting", "change_note": "",
        "fields": [
            {"key": "country", "label": "Land", "type": "text", "required": true},
            {"key": "design", "label": "Design", "type": "choice", "required": true, "options": ["Kohorte", "RCT"]},
            {"key": "n", "label": "Stichprobe", "type": "integer"},
            {"key": "themes", "label": "Themen", "type": "multi_choice", "options": ["Diagnose", "Therapie"]},
        ],
    });
    for (key, value) in extra.as_object().into_iter().flatten() {
        data[key] = value.clone();
    }
    data
}

fn sources_of(review: &Review, stage: &Uuid) -> Vec<String> {
    review.form_stage(stage).unwrap().rows.iter().map(|r| r.record_id.to_string()).collect()
}

fn chart(review: &Review, stage: &Uuid, record: &str, country: &str, design: &str) {
    review.record_form_value(stage, record, "country", &json!(country)).unwrap();
    review.record_form_value(stage, record, "design", &json!(design)).unwrap();
    review.complete_form_entry(stage, record, Some(120)).unwrap();
}

#[test]
fn an_empty_charting_pilot_is_not_reported_as_a_pilot() {
    let t = team_before_charting();
    let form = t.owner.publish_form(&charting_form(json!({}))).unwrap();
    let pilot = open(&t, "charting_pilot", |_| {});
    let view = t.owner.form_stage(&pilot.id).unwrap();
    assert_eq!((view.sources_ready, view.counts.is_none()), (0, true), "verblindet: nur wie viele fertig sind");
    t.owner.unblind_stage(&pilot.id).unwrap();
    t.owner.confirm_form(&form.id).unwrap();
    t.owner.close_stage(&pilot.id).unwrap();
    let methods = t.owner.report_file("methods").unwrap().content;
    assert!(!methods.contains("erprobt und im Team abgestimmt"), "{methods}");
    for part in ["erfasst wurde dabei nichts", "ohne Erprobung", "nicht an einer Stichprobe erprobt"] {
        assert!(methods.contains(part), "{part} fehlt in:\n{methods}");
    }
}

#[test]
fn charting_runs_blind_and_differences_show_only_after_unblinding() {
    let t = team_before_charting();
    // Ohne Formular keine Stufe; nur die Leitung veröffentlicht eines.
    let no_form = t.owner.open_stage(&t.owner.stage_defaults("charting_pilot").unwrap()).unwrap_err();
    assert!(no_form.to_string().contains("kein Formular"), "{no_form}");
    assert_eq!(t.owner.forms().unwrap().starters.len(), 1, "die Vorlage bringt ein Startformular mit");
    assert!(matches!(t.r1.publish_form(&charting_form(json!({}))), Err(Error::Forbidden(_))));
    let form = t.owner.publish_form(&charting_form(json!({}))).unwrap();
    assert_eq!((form.current().version, form.confirmed), (1, false));
    assert!(t.owner.forms().unwrap().starters.is_empty());

    // Pilot: je Quellenart höchstens zwei Quellen, verblindet.
    let pilot = open(&t, "charting_pilot", |_| {});
    assert_eq!((pilot.n_records, pilot.blind_active, pilot.form_version), (3, true, Some(1)));
    assert!(pilot.seed.is_some());
    let records = sources_of(&t.r1, &pilot.id);
    let (a, b, c) = (&records[0], &records[1], &records[2]);
    assert!(matches!(t.r1.cast_vote(&pilot.id, a, "include", None, &[], ""), Err(Error::Invalid(_))));
    assert!(matches!(t.viewer.record_form_value(&pilot.id, a, "country", &json!("CZ")), Err(Error::Forbidden(_))));

    // Werte müssen zum Feld passen; der Abschluss verlangt die Pflichtfelder.
    assert!(matches!(t.r1.record_form_value(&pilot.id, a, "n", &json!("viele")), Err(Error::Invalid(_))));
    assert!(matches!(t.r1.record_form_value(&pilot.id, a, "design", &json!("Fallserie")), Err(Error::Invalid(_))));
    assert!(matches!(t.r1.record_form_value(&pilot.id, a, "gibtsnicht", &json!("x")), Err(Error::Invalid(_))));
    assert!(t.r1.record_form_value(&pilot.id, a, "country", &json!(" Tschechien ")).unwrap());
    assert!(!t.r1.record_form_value(&pilot.id, a, "country", &json!("Tschechien")).unwrap(), "unverändert");
    let missing = t.r1.complete_form_entry(&pilot.id, a, None).unwrap_err();
    assert!(missing.to_string().contains("Pflichtfelder: Design"), "{missing}");
    assert_eq!(t.r1.form_stage(&pilot.id).unwrap().rows[0].mine, "draft");
    t.r1.record_form_value(&pilot.id, a, "n", &json!(120)).unwrap();
    t.r1.record_form_value(&pilot.id, a, "themes", &json!(["Therapie", "Diagnose"])).unwrap();
    chart(&t.r1, &pilot.id, a, "Tschechien", "Kohorte");
    chart(&t.r1, &pilot.id, b, "Polen", "RCT");
    chart(&t.r1, &pilot.id, c, "Ungarn", "RCT");
    // r2 weicht bei einer Quelle in einem Feld ab.
    t.r2.record_form_value(&pilot.id, a, "n", &json!(120)).unwrap();
    t.r2.record_form_value(&pilot.id, a, "themes", &json!(["Diagnose", "Therapie"])).unwrap();
    chart(&t.r2, &pilot.id, a, "Tschechien", "Kohorte");
    chart(&t.r2, &pilot.id, b, "Polen", "Kohorte");
    chart(&t.r2, &pilot.id, c, "Ungarn", "RCT");
    send_return(&t.r1, &t.owner);
    send_return(&t.r2, &t.owner);

    // Verblindet: kein Abgleich, kein Export, keine Klärung; das Paket trägt keine fremden Werte.
    let view = t.owner.form_stage(&pilot.id).unwrap();
    assert!(view.counts.is_none() && view.rows.iter().all(|r| r.status.is_none() && r.n_completed.is_none()));
    assert!(
        view.rows.iter().all(|r| r.cells.iter().all(|cell| cell.value.is_null())),
        "die Leitung hat nichts eingetragen"
    );
    assert!(t.owner.form_entry(&pilot.id, b).unwrap().compared.is_none());
    assert!(matches!(t.owner.form_file(&pilot.id, "table"), Err(Error::Forbidden(_))));
    assert!(matches!(t.owner.form_frequencies(&pilot.id), Err(Error::Forbidden(_))));
    assert!(matches!(t.r1.record_form_consensus(&pilot.id, b, "design", &json!("RCT"), ""), Err(Error::Forbidden(_))));
    send_package(&t.owner, &t.r2);
    let foreign = |review: &Review| {
        let me = review.me().actor_id;
        review
            .events()
            .unwrap()
            .iter()
            .filter(|e| e.event_type.starts_with("Form") && e.stream != "main" && e.actor_id != me)
            .count()
    };
    assert_eq!(foreign(&t.r2), 0);
    assert_eq!(t.r2.form_stage(&pilot.id).unwrap().mine_done, 3);

    // Entblindet: Die Abweichung erscheint mit beiden Werten.
    t.owner.unblind_stage(&pilot.id).unwrap();
    send_package(&t.owner, &t.r1);
    send_package(&t.owner, &t.r2);
    assert!(foreign(&t.r2) > 0);
    let view = t.r2.form_stage(&pilot.id).unwrap();
    let counts = view.counts.unwrap();
    assert_eq!((counts.conflict, counts.done, counts.open), (1, 2, 0));
    assert_eq!(
        view.times.iter().map(|x| (x.source_type.as_str(), x.n, x.seconds)).collect::<Vec<_>>(),
        [("primary_study", 4, 120), ("review", 2, 120)]
    );
    let entry = t.r2.form_entry(&pilot.id, b).unwrap();
    let compared = entry.compared.unwrap();
    let design = compared.cells.iter().find(|cell| cell.field == "design").unwrap();
    assert_eq!((compared.status, design.status), ("conflict", "differs"));
    let mut given: Vec<(&str, &str)> =
        design.values.iter().map(|g| (g.name.as_str(), g.value.as_str().unwrap())).collect();
    given.sort();
    assert_eq!(given, [("r1", "RCT"), ("r2", "Kohorte")]);
    let same = t.r2.form_entry(&pilot.id, a).unwrap().compared.unwrap();
    assert!(same.cells.iter().all(|cell| cell.status == "agreed"), "Listen zählen ohne Reihenfolge");

    // Klärung je Feld.
    t.r1.record_form_consensus(&pilot.id, b, "design", &json!("RCT"), "im Volltext nachgesehen").unwrap();
    send_return(&t.r1, &t.owner);
    let counts = t.owner.form_stage(&pilot.id).unwrap().counts.unwrap();
    assert_eq!((counts.conflict, counts.done), (0, 3));

    // Gate des Pilots ist die Bestätigung des Formulars durch die Leitung.
    assert!(!t.owner.close_stage(&pilot.id).unwrap().gate.unwrap().passed);
    assert_eq!((states(&t.owner)["charting_pilot"], states(&t.owner)["charting"]), ("open", "locked"));
    assert!(matches!(t.r1.confirm_form(&form.id), Err(Error::Forbidden(_))));
    t.owner.confirm_form(&form.id).unwrap();
    assert!(matches!(t.owner.confirm_form(&form.id), Err(Error::Conflict(_))));
    assert_eq!((states(&t.owner)["charting_pilot"], states(&t.owner)["charting"]), ("done", "open"));
    assert!(send_package(&t.owner, &t.r1).late.is_empty(), "wer rechtzeitig war, hört nichts");
    assert!(matches!(t.r1.record_form_value(&pilot.id, a, "country", &json!("CZ")), Err(Error::Conflict(_))));

    // Charting: alle vier Quellen, auch die aus dem Pilot.
    let charting = open(&t, "charting", |_| {});
    assert_eq!((charting.n_records, charting.round), (4, 1));
    let records = sources_of(&t.r1, &charting.id);
    // Die abgeglichenen Pilotwerte lassen sich als eigene Werte übernehmen: drei Quellen, der Wert „RCT“ der
    // geklärten Abweichung eingeschlossen. Fertig meldet die Person selbst.
    let offered = t.r1.form_carry_sources(&charting.id).unwrap();
    assert_eq!((offered.len(), offered[0].stage_id, offered[0].preview.n_sources), (1, pilot.id, 3));
    let carried = t.r1.carry_form_values(&charting.id, &pilot.id, true).unwrap();
    assert_eq!((carried.n_sources, carried.skipped), (3, 0));
    let entry = t.r1.form_entry(&charting.id, b).unwrap();
    assert!(entry.completed.is_none());
    assert_eq!(entry.values.get("design"), Some(&json!("RCT")));
    assert!(t.r1.form_carry_sources(&charting.id).unwrap().is_empty(), "zweimal übernehmen ändert nichts");
    assert!(matches!(
        t.r1.carry_form_values(&pilot.id, &charting.id, false),
        Err(Error::Invalid(_) | Error::Conflict(_))
    ));
    t.r2.carry_form_values(&charting.id, &pilot.id, true).unwrap();
    for reviewer in [&t.r1, &t.r2] {
        for record in &records {
            chart(reviewer, &charting.id, record, "Polen", "RCT");
        }
        send_return(reviewer, &t.owner);
    }
    t.owner.unblind_stage(&charting.id).unwrap();
    assert_eq!(t.owner.form_stage(&charting.id).unwrap().counts.unwrap().done, 4);

    // Änderung nach dem Pilot: Begründung Pflicht, der Typ eines Feldes bleibt.
    let with_setting = |note: &str| {
        let mut data = charting_form(json!({"form_id": form.id, "change_note": note}));
        let field = json!({"key": "setting", "label": "Setting", "type": "text", "required": true});
        data["fields"].as_array_mut().unwrap().push(field);
        data
    };
    assert!(matches!(t.owner.publish_form(&with_setting("")), Err(Error::Invalid(_))));
    let mut retyped = with_setting("n als Text");
    retyped["fields"][2]["type"] = json!("text");
    assert!(matches!(t.owner.publish_form(&retyped), Err(Error::Invalid(_))));
    let changed = t.owner.publish_form(&with_setting("Setting fehlte im Pilot")).unwrap();
    let current = changed.current();
    assert_eq!((current.version, current.after_confirmation, current.confirmed), (2, true, false));
    assert_eq!(current.change_note, "Setting fehlte im Pilot");
    assert!(matches!(t.owner.publish_form(&with_setting("noch einmal")), Err(Error::Conflict(_))));
    // Der geschlossene Pilot zählt nach der Version, mit der er lief, nicht nach dem neuen Pflichtfeld.
    let methods = t.owner.report_file("methods").unwrap().content;
    let pilot_text = methods.split("## Charting-Pilot").nth(1).unwrap().split("\n## ").next().unwrap();
    assert!(pilot_text.contains("Abgeglichen: 3.") && !pilot_text.contains("Pflichtfeld"), "{pilot_text}");

    // Fertige Quellen sind nachzutragen; das Gate hält die Station offen.
    let view = t.owner.form_stage(&charting.id).unwrap();
    assert_eq!(view.counts.unwrap().incomplete, 4);
    assert_eq!(t.owner.gate_preview(&charting.id).unwrap().unwrap().checks[0].numerator, 0);
    for reviewer in [&t.r1, &t.r2] {
        send_package(&t.owner, reviewer);
        let view = reviewer.form_stage(&charting.id).unwrap();
        assert_eq!((view.todo, view.form.version, view.rows[0].mine), (4, 2, "todo"));
        assert_eq!(reviewer.form_entry(&charting.id, &records[0]).unwrap().missing, ["Setting"]);
        for record in &records {
            reviewer.record_form_value(&charting.id, record, "setting", &json!("Hausarztpraxis")).unwrap();
        }
        assert_eq!(reviewer.form_stage(&charting.id).unwrap().todo, 0);
        let report = send_return(reviewer, &t.owner);
        assert_eq!((report.accepted, report.rejected.len()), (4, 0), "{:?}", report.rejected);
    }

    // Tabelle und Häufigkeiten.
    let frequencies = t.owner.form_frequencies(&charting.id).unwrap();
    let design = &frequencies[0];
    assert_eq!((design.label.as_str(), design.n_empty, design.n_open), ("Design", 0, 0));
    assert_eq!(
        design.counts.iter().map(|x| (x.option.as_str(), x.n)).collect::<Vec<_>>(),
        [("Kohorte", 0), ("RCT", 4)]
    );
    assert_eq!(frequencies[1].n_empty, 3, "Themen stehen nur bei der Quelle, deren Pilotwerte übernommen wurden");
    let table = t.owner.form_file(&charting.id, "table").unwrap();
    assert_eq!(table.filename, "extraktion-tabelle.csv");
    assert!(table.content.lines().next().unwrap().ends_with("status,Land,Design,Stichprobe,Themen,Setting"));
    assert_eq!(table.content.lines().filter(|l| l.contains(",done,Polen,RCT,,,Hausarztpraxis")).count(), 3);
    assert!(t.owner.form_file(&charting.id, "frequencies").unwrap().content.contains("design,Design,RCT,4"));
    // Dasselbe als JSON: Werte unter dem Schlüssel des Feldes, mit ihrem Typ.
    let file = t.owner.form_file(&charting.id, "json").unwrap();
    let data: Value = serde_json::from_str(&file.content).unwrap();
    assert_eq!(file.filename, "extraktion.json");
    assert_eq!(data["form"]["fields"].as_array().unwrap().len(), 5);
    let done: Vec<&Value> = data["sources"].as_array().unwrap().iter().filter(|s| s["status"] == "done").collect();
    assert_eq!(done.len(), 4);
    assert!(done.iter().all(|s| s["values"]["design"] == "RCT" && s["differences"].as_object().unwrap().is_empty()));
    assert_eq!(data["frequencies"][0]["field"], "design");
    assert!(matches!(t.owner.stage_file(&charting.id, "csv"), Err(Error::Invalid(_))), "keine Stimmen im Formular");

    // Mit einer offenen Abweichung schließt die Stufe nicht: Danach wäre nichts mehr zu klären.
    t.r1.record_form_value(&charting.id, &records[0], "setting", &json!("Klinik")).unwrap();
    send_return(&t.r1, &t.owner);
    assert_eq!(t.owner.form_stage(&charting.id).unwrap().counts.unwrap().conflict, 1);
    let refused = t.owner.close_stage(&charting.id).unwrap_err();
    assert!(matches!(&refused, Error::Conflict(text) if text.contains("Abweichungen: 1")), "{refused:?}");
    t.owner.record_form_consensus(&charting.id, &records[0], "setting", &json!("Hausarztpraxis"), "").unwrap();

    let closed = t.owner.close_stage(&charting.id).unwrap();
    assert!(closed.gate.unwrap().passed);
    // Vor dem Bericht steht die Prüfung auf Rückzüge.
    assert_eq!((states(&t.owner)["charting"], states(&t.owner)["report"]), ("done", "locked"));
    common::check_retractions(&t.owner, "included", &[]);
    assert_eq!((states(&t.owner)["retractions"], states(&t.owner)["report"]), ("done", "open"));
    assert_eq!(t.owner.report().unwrap().problems, Vec::<String>::new(), "Formular-Stufen sind keine Ebene");
    for member in [&t.r1, &t.r2, &t.viewer] {
        send_package(&t.owner, member);
        assert_eq!(states(member), states(&t.owner));
        assert!(member.verify_chain().unwrap().ok);
    }
    assert_eq!(t.viewer.form_stage(&charting.id).unwrap().counts.unwrap().done, 4);
}

#[test]
fn values_keep_their_passage_in_the_fulltext() {
    let t = team_before_charting();
    t.owner.publish_form(&charting_form(json!({}))).unwrap();
    let pilot = open(&t, "charting_pilot", |_| {});
    let record = &sources_of(&t.r1, &pilot.id)[0];
    let highlight = Uuid::new_v4().to_string();
    let source = json!({"page": 3, "highlight": highlight});
    assert!(t.r1.record_form_value_from(&pilot.id, record, "country", &json!("Polen"), Some(&source)).unwrap());
    assert!(!t.r1.record_form_value_from(&pilot.id, record, "country", &json!("Polen"), Some(&source)).unwrap());
    assert_eq!(t.r1.form_entry(&pilot.id, record).unwrap().sources["country"], source);
    for broken in [json!({"page": 0}), json!({"page": 2, "highlight": "x"}), json!({"page": 2, "line": 4}), json!(5)] {
        let refused = t.r1.record_form_value_from(&pilot.id, record, "n", &json!(10), Some(&broken));
        assert!(matches!(refused, Err(Error::Invalid(_))), "{broken}");
    }
    // Ohne Stelle gilt der Wert als eigene Angabe; die frühere Stelle fällt weg.
    assert!(t.r1.record_form_value(&pilot.id, record, "country", &json!("Polen")).unwrap());
    assert!(t.r1.form_entry(&pilot.id, record).unwrap().sources.is_empty());
    t.r1.record_form_value_from(&pilot.id, record, "country", &json!("Polen"), Some(&json!({"page": 4}))).unwrap();
    // Die Stelle kommt mit der Rückmeldung an und zählt beim Reproduktionspaket als wörtliche Stelle.
    let report = send_return(&t.r1, &t.owner);
    assert_eq!(report.rejected.len(), 0, "{:?}", report.rejected);
    assert!(t.owner.verify_chain().unwrap().ok);
}

#[test]
fn the_table_over_all_rounds_takes_the_latest_round_per_source() {
    let t = team_before_charting();
    let form = t.owner.publish_form(&charting_form(json!({}))).unwrap();
    let first = open(&t, "charting_pilot", |_| {});
    for record in sources_of(&t.r1, &first.id) {
        for reviewer in [&t.r1, &t.r2] {
            chart(reviewer, &first.id, &record, "Polen", "RCT");
        }
    }
    for reviewer in [&t.r1, &t.r2] {
        send_return(reviewer, &t.owner);
    }
    t.owner.unblind_stage(&first.id).unwrap();
    t.owner.close_stage(&first.id).unwrap();
    // Eine neue Version mit einem Feld mehr; die zweite Runde zieht eine neue Stichprobe.
    let mut data = charting_form(json!({"form_id": form.id}));
    data["fields"].as_array_mut().unwrap().insert(0, json!({"key": "setting", "label": "Setting", "type": "text"}));
    t.owner.publish_form(&data).unwrap();
    let second = open(&t, "charting_pilot", |p| p.seed = Some(first.seed.unwrap() + 1));
    let second_records = sources_of(&t.r1, &second.id);
    for record in &second_records {
        for reviewer in [&t.r1, &t.r2] {
            reviewer.record_form_value(&second.id, record, "setting", &json!("Klinik")).unwrap();
            chart(reviewer, &second.id, record, "Chile", "Kohorte");
        }
    }
    for reviewer in [&t.r1, &t.r2] {
        send_return(reviewer, &t.owner);
    }
    t.owner.unblind_stage(&second.id).unwrap();

    let one = t.owner.form_stage(&second.id).unwrap();
    assert_eq!((one.all_rounds, one.rounds.clone(), one.rows.len()), (false, vec![1, 2], second_records.len()));
    let all = t.owner.form_stage_in(&second.id, true).unwrap();
    let union: BTreeSet<String> =
        sources_of(&t.owner, &first.id).into_iter().chain(second_records.iter().cloned()).collect();
    assert_eq!(all.rows.len(), union.len());
    for row in &all.rows {
        let latest = if second_records.contains(&row.record_id.to_string()) { 2 } else { 1 };
        assert_eq!(row.round, Some(latest));
        // Spalten folgen den Feldern der neuesten Version; die erste Runde kannte „Setting“ nicht.
        let value = |key: &str| row.cells.iter().find(|c| c.field == key).unwrap().value.clone();
        let expected = if latest == 2 { ("Chile", json!("Klinik")) } else { ("Polen", Value::Null) };
        assert_eq!((value("country"), value("setting")), (json!(expected.0), expected.1));
    }
    let table = t.owner.form_file_in(&second.id, "table", true).unwrap();
    assert_eq!(table.filename, "extraktion-tabelle-alle-runden.csv");
    assert!(table.content.lines().next().unwrap().ends_with("status,round,Setting,Land,Design,Stichprobe,Themen"));
    let frequencies = t.owner.form_frequencies_in(&second.id, true).unwrap();
    let total: i64 = frequencies.iter().find(|f| f.field == "design").unwrap().counts.iter().map(|c| c.n).sum();
    assert_eq!(total as usize, union.len());
    // Der Bericht ordnet die Werte über den Schlüssel zu, nicht über die Stelle in der Liste.
    let report = t.owner.report_file("table").unwrap().content;
    assert!(!report.contains("Polen,Kohorte") && !report.contains("Chile,RCT"), "{report}");
}

/// Formular mit einem wiederholbaren Abschnitt „Arme“: Bezeichnung, Teilnehmende, Dosis.
fn arms_form() -> serde_json::Value {
    charting_form(json!({"fields": [
        {"key": "country", "label": "Land", "type": "text", "required": true},
        {"key": "arm", "label": "Arm", "type": "text", "required": true, "group": "Arme", "repeat": true},
        {"key": "arm_n", "label": "Teilnehmende", "type": "integer", "required": true, "group": "Arme", "repeat": true},
        {"key": "dose", "label": "Dosis", "type": "decimal", "group": "Arme", "repeat": true},
    ]}))
}

fn arm(review: &Review, stage: &Uuid, record: &str, index: i64, label: &str, n: i64, dose: &str) {
    review.record_form_value_at(stage, record, "arm", index, &json!(label), None).unwrap();
    review.record_form_value_at(stage, record, "arm_n", index, &json!(n), None).unwrap();
    if !dose.is_empty() {
        review.record_form_value_at(stage, record, "dose", index, &json!(dose), None).unwrap();
    }
}

#[test]
fn repeatable_sections_follow_their_rules() {
    let t = team_before_charting();
    let broken = |change: &dyn Fn(&mut serde_json::Value)| {
        let mut data = arms_form();
        change(&mut data);
        matches!(t.owner.publish_form(&data), Err(Error::Invalid(_)))
    };
    assert!(broken(&|d| d["fields"][1]["required"] = json!(false)), "die Bezeichnung ist Pflicht");
    assert!(broken(&|d| d["fields"][1]["type"] = json!("integer")), "die Bezeichnung ist Text");
    assert!(broken(&|d| d["fields"][2]["repeat"] = json!(false)), "ein Abschnitt ist ganz wiederholbar");
    assert!(broken(&|d| d["fields"][1]["group"] = json!("")), "ein wiederholbares Feld steht unter einer Überschrift");
    assert!(
        broken(&|d| {
            let fields = d["fields"].as_array_mut().unwrap();
            fields.insert(3, json!({"key": "x", "label": "X", "type": "text", "group": "Andere"}));
        }),
        "die Felder eines Abschnitts stehen zusammen"
    );
    let form = t.owner.publish_form(&arms_form()).unwrap();
    // Ob ein Feld wiederholbar ist, bleibt über alle Versionen gleich.
    let mut flat = arms_form();
    flat["form_id"] = json!(form.id);
    for field in flat["fields"].as_array_mut().unwrap() {
        field["repeat"] = json!(false);
        field["group"] = json!("");
    }
    assert!(matches!(t.owner.publish_form(&flat), Err(Error::Invalid(_))));

    let pilot = open(&t, "charting_pilot", |_| {});
    let record = &sources_of(&t.r1, &pilot.id)[0];
    let refused =
        |field: &str, index: i64| t.r1.record_form_value_at(&pilot.id, record, field, index, &json!("x"), None);
    assert!(matches!(refused("country", 1), Err(Error::Invalid(_))), "kein Index bei gewöhnlichen Feldern");
    assert!(matches!(refused("arm", 0), Err(Error::Invalid(_))), "ein Eintrag hat eine Nummer");
    assert!(matches!(refused("arm", 51), Err(Error::Invalid(_))));
    arm(&t.r1, &pilot.id, record, 1, "Intervention", 40, "");
    let twice = t.r1.record_form_value_at(&pilot.id, record, "arm", 2, &json!("intervention"), None);
    assert!(matches!(twice, Err(Error::Conflict(_))), "eine Bezeichnung gibt es je Abschnitt einmal");
    let entry = t.r1.form_entry(&pilot.id, record).unwrap();
    assert_eq!(entry.instances["arm"], [1]);
    assert_eq!(entry.values["arm_n#1"], json!(40));
    // Eine Pflichtangabe fehlt je Eintrag.
    t.r1.record_form_value_at(&pilot.id, record, "arm", 2, &json!("Kontrolle"), None).unwrap();
    let missing = t.r1.complete_form_entry(&pilot.id, record, None).unwrap_err().to_string();
    assert!(missing.contains("Teilnehmende (Kontrolle)") && missing.contains("Land"), "{missing}");
    assert_eq!(t.r1.remove_form_instance(&pilot.id, record, "arm", 2).unwrap(), 1);
    assert_eq!(t.r1.form_entry(&pilot.id, record).unwrap().instances["arm"], [1]);
    assert_eq!(send_return(&t.r1, &t.owner).rejected, Vec::<String>::new());

    // Beim Einlesen gilt dieselbe Regel: Eine Nummer an einem gewöhnlichen Feld wird abgewiesen.
    let payload =
        json!({"record_id": record, "field": "country", "group_index": 3, "value": "Polen", "form_version": 1});
    t.r2.store().append(t.r2.me(), "FormValueRecorded", Some(pilot.id), payload).unwrap();
    let report = merge(&t.owner, &wire(&export_return(&t.r2).unwrap())).unwrap();
    assert!(report.rejected.iter().any(|r| r.contains("nicht wiederholbar")), "{:?}", report.rejected);
}

#[test]
fn entries_of_repeatable_sections_match_by_their_label() {
    let t = team_before_charting();
    t.owner.publish_form(&arms_form()).unwrap();
    let pilot = open(&t, "charting_pilot", |_| {});
    let records = sources_of(&t.r1, &pilot.id);
    let (a, b) = (&records[0], &records[1]);
    // Dieselben Arme in anderer Reihenfolge und Schreibweise.
    for (reviewer, order) in [(&t.r1, ["Intervention", "Kontrolle"]), (&t.r2, ["kontrolle", "intervention"])] {
        for (i, label) in order.iter().enumerate() {
            let n = if label.to_lowercase() == "intervention" { 40 } else { 38 };
            arm(reviewer, &pilot.id, a, i as i64 + 1, label, n, if n == 40 { "12,50" } else { "-0.250" });
        }
        reviewer.record_form_value(&pilot.id, a, "country", &json!("Polen")).unwrap();
        reviewer.complete_form_entry(&pilot.id, a, None).unwrap();
        arm(reviewer, &pilot.id, b, 1, "Intervention", 20, "");
        reviewer.record_form_value(&pilot.id, b, "country", &json!("Polen")).unwrap();
    }
    // Bei b nennt nur die zweite Person einen Placebo-Arm.
    arm(&t.r2, &pilot.id, b, 2, "Placebo", 19, "");
    for reviewer in [&t.r1, &t.r2] {
        reviewer.complete_form_entry(&pilot.id, b, None).unwrap();
        let report = send_return(reviewer, &t.owner);
        assert_eq!(report.rejected.len(), 0, "{:?}", report.rejected);
    }
    t.owner.unblind_stage(&pilot.id).unwrap();
    let entry = t.owner.form_entry(&pilot.id, a).unwrap().compared.unwrap();
    assert_eq!(entry.status, "done", "{:?}", entry.cells);
    let arms = entry.cells.iter().find(|c| c.field == "arm").unwrap();
    assert_eq!(
        arms.instances.iter().map(|c| c.instance.clone().unwrap()).collect::<Vec<_>>(),
        ["Intervention", "Kontrolle"]
    );
    let other = t.owner.form_entry(&pilot.id, b).unwrap().compared.unwrap();
    assert_eq!(other.status, "conflict");
    let placebo = |review: &Review| {
        let compared = review.form_entry(&pilot.id, b).unwrap().compared.unwrap();
        let cell = compared.cells.into_iter().find(|c| c.field == "arm_n").unwrap();
        (compared.status, cell.instances.into_iter().find(|c| c.instance.as_deref() == Some("Placebo")).unwrap())
    };
    assert_eq!(placebo(&t.owner).1.status, "differs");
    // Ein geklärter Wert braucht bei wiederholbaren Feldern die Bezeichnung.
    let missing = t.owner.record_form_consensus(&pilot.id, b, "arm", &Value::Null, "");
    assert!(matches!(missing, Err(Error::Invalid(_))));
    // Die Klärung verwirft den Eintrag: Danach ist die Quelle abgeglichen.
    t.owner.record_form_consensus_at(&pilot.id, b, "arm", Some("Placebo"), &Value::Null, "kein eigener Arm").unwrap();
    assert_eq!(placebo(&t.owner).0, "done");
    let table = t.owner.form_file(&pilot.id, "table").unwrap().content;
    assert!(
        table.contains("Intervention | Kontrolle") && table.contains("Intervention: 40 | Kontrolle: 38"),
        "{table}"
    );
    assert!(!table.contains("Placebo"), "verworfene Einträge fehlen: {table}");
    // Langformat: je Eintrag eine Zeile; Dezimalwerte bleiben zeichengleich.
    let long = t.owner.form_file(&pilot.id, "long").unwrap();
    assert_eq!(long.filename, "extraktion-gruppen.csv");
    assert!(long.content.lines().next().unwrap().ends_with("section,instance,Teilnehmende,Dosis"));
    assert!(long.content.contains(",Arme,Intervention,40,\"12,50\""), "{}", long.content);
    assert!(long.content.contains(",Arme,Kontrolle,38,-0.250"), "{}", long.content);
    assert_eq!(long.content.lines().filter(|l| l.contains(",Arme,")).count(), 3, "zwei Arme bei a, einer bei b");
    let data: Value = serde_json::from_str(&t.owner.form_file(&pilot.id, "json").unwrap().content).unwrap();
    let first = data["sources"].as_array().unwrap().iter().find(|s| s["record_id"] == a.as_str()).unwrap();
    assert_eq!(first["values"]["dose"][0], json!({"instance": "Intervention", "value": "12,50"}));
    // Was die Leitung geklärt hat, kommt bei allen an, Dezimalwerte zeichengleich auch nach dem Paket.
    send_package(&t.owner, &t.r1);
    assert_eq!(placebo(&t.r1).0, "done");
    assert_eq!(t.r1.form_file(&pilot.id, "long").unwrap().content, long.content);
    assert!(t.r1.verify_chain().unwrap().ok);
}

#[test]
fn differently_named_entries_are_offered_as_pairs() {
    let t = team_before_charting();
    t.owner.publish_form(&arms_form()).unwrap();
    let pilot = open(&t, "charting_pilot", |_| {});
    let a = &sources_of(&t.r1, &pilot.id)[0];
    // Derselbe Arm, verschieden benannt; dazu ein Arm, den beide gleich nennen.
    for (reviewer, label) in [(&t.r1, "Kraft- und Balancetraining"), (&t.r2, "Balancetraining mit Kraft")] {
        arm(reviewer, &pilot.id, a, 1, "Kontrolle", 38, "");
        arm(reviewer, &pilot.id, a, 2, label, 40, "");
        reviewer.record_form_value(&pilot.id, a, "country", &json!("Polen")).unwrap();
        reviewer.complete_form_entry(&pilot.id, a, None).unwrap();
        send_return(reviewer, &t.owner);
    }
    t.owner.unblind_stage(&pilot.id).unwrap();
    let compared = t.owner.form_entry(&pilot.id, a).unwrap().compared.unwrap();
    assert_eq!(compared.similar.len(), 1, "{:?}", compared.similar);
    let pair = &compared.similar[0];
    assert_eq!((pair.section.as_str(), pair.score >= 50), ("arm", true));
    assert_eq!(
        BTreeSet::from([pair.a.as_str(), pair.b.as_str()]),
        BTreeSet::from(["Kraft- und Balancetraining", "Balancetraining mit Kraft"])
    );
    // Ist einer der beiden verworfen, ist das Paar erledigt.
    t.owner.record_form_consensus_at(&pilot.id, a, "arm", Some(&pair.b), &Value::Null, "derselbe Arm").unwrap();
    assert!(t.owner.form_entry(&pilot.id, a).unwrap().compared.unwrap().similar.is_empty());
}

#[test]
fn ai_extraction_fills_repeatable_sections_per_entry() {
    let t = team_before_charting();
    t.owner.publish_form(&arms_form()).unwrap();
    let pilot = open(&t, "charting_pilot", |_| {});
    let record = &sources_of(&t.r1, &pilot.id)[0];
    let file = Uuid::parse_str(record).unwrap();
    let pages = vec![format!("Methods. Two arms: app (n=40) and waiting list (n=38). {}", "Text. ".repeat(40))];
    let sent = t.r1.ai_extraction_request(&pilot.id, record, &file, &pages, &ort_core::ai::Options::default()).unwrap();
    let prompt = sent.request.prompt();
    assert!(
        prompt.contains("### Arme (wiederholbar, Kennung „arm“") && prompt.contains(r#"{"groups": {"<id>""#),
        "{prompt}"
    );
    let answer = r#"{"fields": {"country": {"value": "Polen", "quote": "", "page": 1}},
        "groups": {"arm": [
            {"arm": {"value": "App", "quote": "app (n=40)", "page": 1}, "arm_n": {"value": 40, "page": 1}},
            {"arm": {"value": "Warteliste"}, "arm_n": {"value": "38"}, "dose": {"value": 2.5}},
            {"arm_n": {"value": 7}}
        ]}}"#;
    let info = t.r1.record_ai_extraction(&pilot.id, record, "gpt", &sent, answer).unwrap();
    assert_eq!(
        info.fields.keys().map(String::as_str).collect::<Vec<_>>(),
        ["arm#1", "arm#2", "arm_n#1", "arm_n#2", "country", "dose#2"],
        "ein Eintrag ohne Bezeichnung zählt nicht"
    );
    // Eine eigene Warteliste gibt es schon: Der Vorschlag ergänzt sie, die App kommt als neuer Eintrag dazu.
    arm(&t.r1, &pilot.id, record, 1, "warteliste", 37, "");
    let accepted: Vec<String> = ["arm_n#1", "dose#2", "country"].map(String::from).into();
    let changed = t.r1.apply_ai_extraction(&pilot.id, record, &info.id, &accepted).unwrap();
    let entry = t.r1.form_entry(&pilot.id, record).unwrap();
    assert_eq!(entry.instances["arm"], [1, 2]);
    assert_eq!((entry.values["arm#2"].clone(), entry.values["arm_n#2"].clone()), (json!("App"), json!(40)));
    assert_eq!((entry.values["arm_n#1"].clone(), entry.values["dose#1"].clone()), (json!(37), json!("2.5")));
    assert_eq!(entry.sources["arm_n#2"], json!({"page": 1}));
    assert_eq!(changed, 4, "Land, App mit Teilnehmenden, Dosis der Warteliste");
    let report = send_return(&t.r1, &t.owner);
    assert_eq!(report.rejected.len(), 0, "{:?}", report.rejected);
}

/// Füllt ein Bewertungsformular: Urteile auf der Stufe `level` (soweit vorhanden), Texte mit „x“,
/// in wiederholbaren Abschnitten einen Eintrag mit der Bezeichnung `entry`.
fn appraise(review: &Review, stage: &Uuid, record: &str, level: usize, entry: &str) {
    let fields = review.form_entry(stage, record).unwrap().form.fields;
    for field in &fields {
        let index = i64::from(field.repeat);
        let first = ort_core::forms::section_of(&fields, &field.key).is_some_and(|s| s.id == field.key);
        let value = match field.kind.as_str() {
            "choice" if !field.judgement.is_empty() => json!(field.options[level.min(field.levels() - 1)]),
            "choice" => json!(field.options[0]),
            _ if first => json!(entry),
            _ => json!("x"),
        };
        review.record_form_value_at(stage, record, &field.key, index, &value, None).unwrap();
    }
    review.complete_form_entry(stage, record, Some(30)).unwrap();
}

#[test]
fn appraisal_runs_per_study_design_and_the_report_draws_it() {
    let t = walk_to("rapid_review", Some("appraisal"));
    let list = t.owner.sources().unwrap();
    let ids: Vec<Uuid> = list.sources.iter().map(|s| s.id).collect();
    t.owner.set_source_type(&ids[..2], "rct").unwrap();
    t.owner.set_source_type(&ids[2..], "nrsi").unwrap();
    let before = t.owner.report().unwrap();
    assert!(before.appraisal_svg.is_none());
    // Mehrere Instrumente stehen bereit; je Studiendesign eines.
    let starters = t.owner.forms().unwrap().starters;
    let instrument = |key: &str| starters.iter().find(|s| s.key == key).unwrap().clone();
    let rob2 = t.owner.publish_form(&serde_json::to_value(instrument("rob2")).unwrap()).unwrap();
    let robins = t.owner.publish_form(&serde_json::to_value(instrument("robins_i")).unwrap()).unwrap();
    assert!(
        t.owner.forms().unwrap().starters.iter().all(|s| s.key != "rob2"),
        "veröffentlicht wird nicht noch einmal angeboten"
    );
    let ambiguous = t.owner.stage_defaults("appraisal").unwrap();
    assert!(matches!(t.owner.open_stage(&ambiguous), Err(Error::Invalid(_))), "welches Formular?");

    // Runde 1: RoB 2 für RCTs, eine Person bewertet, eine zweite prüft.
    let first = open(&t, "appraisal", |p| {
        p.form_id = Some(rob2.id);
        p.source_types = vec!["rct".into()];
    });
    assert_eq!(first.n_records, 2);
    for record in sources_of(&t.r1, &first.id) {
        appraise(&t.r1, &first.id, &record, 0, "Schmerz nach 12 Wochen");
    }
    send_return(&t.r1, &t.owner);
    send_package(&t.owner, &t.r2);
    for record in sources_of(&t.r2, &first.id) {
        t.r2.complete_form_entry(&first.id, &record, None).unwrap();
    }
    send_return(&t.r2, &t.owner);
    t.owner.close_stage(&first.id).unwrap();

    // Runde 2: ROBINS-I für die übrigen, doppelt und verblindet; Einträge über die Bezeichnung abgeglichen.
    let second = open(&t, "appraisal", |p| {
        p.form_id = Some(robins.id);
        p.source_types = vec!["nrsi".into()];
        p.decision_rule = Some("unanimous".into());
        p.verify = None;
        p.min_reviewers = 2;
        p.blind = true;
    });
    assert_eq!(second.n_records, 2);
    for (reviewer, entry) in [(&t.r1, "Sturz nach 1 Jahr"), (&t.r2, "sturz nach 1 Jahr")] {
        for record in sources_of(reviewer, &second.id) {
            appraise(reviewer, &second.id, &record, 2, entry);
        }
        send_return(reviewer, &t.owner);
    }
    // Verblindet erscheint nichts aus Runde 2.
    let blind = t.owner.report_file("appraisal").unwrap().content;
    assert_eq!(blind.lines().filter(|l| l.contains("ROBINS-I")).count(), 0, "{blind}");
    assert_eq!(blind.lines().filter(|l| l.contains("RoB 2")).count(), 2 * 6);
    t.owner.unblind_stage(&second.id).unwrap();
    t.owner.close_stage(&second.id).unwrap();
    assert_eq!(station(&t.owner, "appraisal").state, "done");

    let report = t.owner.report().unwrap();
    // Die Tabelle der Quellen bleibt beim Charting.
    assert!(report.table.n_fields > 0 && report.table.n_charted == 4);
    let csv = t.owner.report_file("appraisal").unwrap();
    assert_eq!(csv.filename, "bewertung.csv");
    assert_eq!(csv.content.lines().filter(|l| l.contains("ROBINS-I")).count(), 2 * 8);
    assert!(
        csv.content.contains("Sturz nach 1 Jahr,done,D1 Störfaktoren,domain,Schwerwiegendes Risiko"),
        "{}",
        csv.content
    );
    assert!(csv.content.contains("Schmerz nach 12 Wochen,done,Gesamturteil,overall,Niedriges Risiko"));
    let svg = report.appraisal_svg.unwrap();
    for name in ["RoB 2 (randomisierte Studien)", "D5", "Gesamt", "Sturz nach 1 Jahr", "Kritisches Risiko"] {
        assert!(svg.contains(name), "{name}");
    }
    assert_eq!(
        svg.matches("<circle").count(),
        2 * 6 + 2 * 8 + 3 + 5,
        "je Quelle und Urteil ein Kreis, dazu die Legenden"
    );
    let domains = t.owner.report_file("appraisal_domains").unwrap().content;
    assert!(domains.contains("+ 100 %") && domains.contains("× 100 %"), "{domains}");
    let methods = &report.methods;
    assert!(methods.contains("## Bewertung des Verzerrungsrisikos"));
    assert!(
        methods.contains("„RoB 2 (randomisierte Studien)“ (Version 1) für Randomisierte kontrollierte Studie"),
        "{methods}"
    );
    assert!(methods.contains("- D1 Störfaktoren: Schwerwiegendes Risiko 2"), "{methods}");
    assert!(methods.contains("bewertete nur eine Person alle Studien"));
    assert!(!methods.contains("Signalfrage"), "die Signalfragen stehen nur im Original");
    // Beide Instrumente mit ihren Domänen, nicht nur das der letzten Runde.
    for part in ["Beurteilt wurden mit „RoB 2", "Beurteilt wurden mit „ROBINS-I"] {
        assert!(methods.contains(part), "{part} fehlt in:\n{methods}");
    }
    assert!(report.checklist.is_none(), "der Rapid Review nennt keine Checkliste");

    // Ein weiteres Instrument für dieselben Quellen: die Runde bekommt sie alle, nicht „nichts Neues“.
    let general = t.owner.publish_form(&serde_json::to_value(instrument("general")).unwrap()).unwrap();
    let third = open(&t, "appraisal", |p| {
        p.form_id = Some(general.id);
        p.source_types = Vec::new();
    });
    assert_eq!(third.n_records, 4);
}

#[test]
fn update_runs_as_further_rounds_and_the_report_names_protocol_and_deviations() {
    let t = team_before_charting();
    let item = |review: &Review, number: i64| {
        review.report().unwrap().checklist.unwrap().items.into_iter().find(|i| i.number == number).unwrap()
    };
    let kinds = |review: &Review| review.protocol().unwrap().deviations.iter().map(|d| d.kind).collect::<Vec<_>>();

    // Ohne Registrierung stehen nur die übersteuerten Gates in der Liste.
    assert!(t.owner.protocol().unwrap().registration.is_none());
    assert_eq!(kinds(&t.owner), ["gate", "gate"]);
    assert_eq!(
        (item(&t.owner, 5).status, item(&t.owner, 6).status, item(&t.owner, 1).status),
        ("open", "ready", "manual")
    );
    assert_eq!((item(&t.owner, 12).status, item(&t.owner, 15).status), ("optional", "open"));
    assert!(matches!(t.r1.register_protocol("2026-01-10", "OSF", "osf.io/abc12", ""), Err(Error::Forbidden(_))));
    assert!(matches!(t.owner.register_protocol("10.01.2026", "OSF", "", ""), Err(Error::Invalid(_))));
    assert!(matches!(t.owner.register_protocol("2026-01-10", " ", "", ""), Err(Error::Invalid(_))));
    // Die Kennung muss zum Register passen; andere Register prüft die App nicht.
    let err = t.owner.register_protocol("2026-01-10", "PROSPERO", "CRD4202", "").unwrap_err();
    assert!(err.to_string().contains("CRD"), "{err}");
    assert!(matches!(t.owner.register_protocol("2026-01-10", "OSF", "osf.io/abc", ""), Err(Error::Invalid(_))));
    // PROSPERO: dieselben Texte nach seinen Pflichtfeldern, der Titel aus dem OSF-Feld.
    let draft = t.owner.registration_draft().unwrap();
    let title = draft.items.iter().find(|i| i.item.key == "title").unwrap().text().to_string();
    assert_eq!(draft.prospero[0].text, title);
    assert!(t.owner.registration_markdown().unwrap().contains("## Für PROSPERO"));
    let registered = t.owner.register_protocol("2026-01-10", "OSF", "osf.io/abc12", "").unwrap();
    let first = registered.registration.unwrap();
    assert_eq!((first.registry.as_str(), first.corrected), ("OSF", false));
    assert_eq!(item(&t.owner, 5).status, "ready");

    // Charting ohne Pilot: Formular bestätigen, Pilot mit Begründung übergehen.
    let form = t.owner.publish_form(&charting_form(json!({}))).unwrap();
    t.owner.confirm_form(&form.id).unwrap();
    t.owner.override_gate("charting_pilot", "Formular aus dem Vorprojekt übernommen").unwrap();
    let assigned = |review: &Review| {
        station(review, "charting").checks.into_iter().find(|c| c.check == "all_sources_assigned").unwrap()
    };
    assert_eq!((assigned(&t.owner).passed, assigned(&t.owner).detail.as_str()), (Some(false), "4 ohne Runde"));
    let charting = open(&t, "charting", |_| {});
    let chart_all = |stage: &StageView, country: &str| {
        for reviewer in [&t.r1, &t.r2] {
            for record in sources_of(reviewer, &stage.id) {
                chart(reviewer, &stage.id, &record, country, "RCT");
            }
            send_return(reviewer, &t.owner);
        }
        t.owner.unblind_stage(&stage.id).unwrap();
        assert!(t.owner.close_stage(&stage.id).unwrap().gate.unwrap().passed);
    };
    assert_eq!(
        t.owner.report().unwrap().table,
        ort_core::report::TableInfo { n_sources: 4, n_charted: 0, n_fields: 4, n_sections: 0 }
    );
    assert!(t.owner.report_file("table").unwrap().content.lines().skip(1).all(|l| l.contains(",blind")));
    chart_all(&charting, "Polen");
    assert_eq!(states(&t.owner)["charting"], "done");
    assert_eq!(t.owner.report().unwrap().table.n_charted, 4);

    // Update: Kriterien bleiben, die Suche wird wiederholt und bringt zwei neue Einträge.
    let medline = t.owner.searches().unwrap()[0].id;
    let again = search(
        "MEDLINE",
        json!({"search_id": medline.to_string(), "searched_on": "2027-03-01", "change_note": "Update nach einem Jahr"}),
    );
    t.owner.publish_search(&again).unwrap();
    let from = ImportSource { search_id: Some(medline), ..ImportSource::default() };
    let batch = t.owner.import_file_with("update.ris", CITATIONS, &from).unwrap();
    assert_eq!((batch.n_records, batch.n_duplicates), (3, 1), "{}", batch.error);
    let close = |stage: &StageView| {
        t.owner.unblind_stage(&stage.id).unwrap();
        assert!(t.owner.close_stage(&stage.id).unwrap().gate.unwrap().passed);
    };
    let ta = open(&t, "title_abstract", |_| {});
    assert_eq!((ta.round, ta.n_records), (2, 2));
    vote_all(&t, &ta.id, &["include"; 2], &["include"; 2]);
    close(&ta);
    retrieve_fulltexts(&t);
    let ft = open(&t, "fulltext", |_| {});
    assert_eq!((ft.round, ft.n_records), (2, 2));
    let new = order_of(&t.owner, &ft.id);
    for reviewer in [&t.r1, &t.r2] {
        reviewer.cast_vote(&ft.id, &new[0], "include", None, &[], "").unwrap();
        reviewer.cast_vote(&ft.id, &new[1], "exclude", Some("E1"), &[], "").unwrap();
        send_return(reviewer, &t.owner);
    }
    close(&ft);

    // Die neue Quelle hält das Charting wieder offen, bis sie in einer Runde liegt.
    t.owner.set_source_type(&[Uuid::parse_str(&new[0]).unwrap()], "primary_study").unwrap();
    assert_eq!((assigned(&t.owner).passed, assigned(&t.owner).detail.as_str()), (Some(false), "1 ohne Runde"));
    assert_ne!(states(&t.owner)["charting"], "done");
    let table = t.owner.report_file("table").unwrap();
    assert_eq!(table.filename, "tabelle-quellen.csv");
    assert_eq!(table.content.lines().filter(|l| l.contains(",not_assigned")).count(), 1);
    let round2 = open(&t, "charting", |_| {});
    assert_eq!((round2.round, round2.n_records), (2, 1));
    chart_all(&round2, "Ungarn");
    assert_eq!((assigned(&t.owner).passed, states(&t.owner)["charting"]), (Some(true), "done"));

    // Tabelle: eine Zeile je Quelle, Werte aus der Runde, in der die Quelle lag.
    let report = t.owner.report().unwrap();
    assert_eq!(report.problems, Vec::<String>::new());
    assert_eq!(report.table, ort_core::report::TableInfo { n_sources: 5, n_charted: 5, n_fields: 4, n_sections: 0 });
    let table = t.owner.report_file("table").unwrap().content;
    assert!(table.lines().next().unwrap().ends_with("doi,status,Land,Design,Stichprobe,Themen"), "{table}");
    assert_eq!(table.lines().filter(|l| l.ends_with(",done,Polen,RCT,,")).count(), 4, "{table}");
    assert_eq!(table.lines().filter(|l| l.ends_with(",done,Ungarn,RCT,,")).count(), 1, "{table}");

    // Abweichungen: was nach der Registrierung neu versioniert wurde, in der Reihenfolge des Logs.
    t.owner.publish_criteria(&criteria("E2 genauer gefasst")).unwrap();
    assert_eq!(kinds(&t.owner), ["gate", "gate", "gate", "search", "criteria"]);
    let corrected = t.owner.register_protocol("2026-01-12", "OSF", "osf.io/abc12", "Datum berichtigt").unwrap();
    let registration = corrected.registration.unwrap();
    assert_eq!((registration.registered_on.as_str(), registration.corrected), ("2026-01-12", true));
    assert_eq!(registration.recorded_at, first.recorded_at, "der Bezugspunkt bleibt der erste Eintrag");
    assert_eq!(corrected.deviations.len(), 5);
    let deviations = t.owner.report_file("deviations").unwrap().content;
    assert!(deviations.contains("Protokoll registriert am 12.01.2026: OSF (osf.io/abc12)."), "{deviations}");
    assert!(deviations
        .contains("Suche in MEDLINE geändert oder wiederholt (Version 2). Begründung: Update nach einem Jahr"));
    assert!(deviations.contains("Kriterien geändert (Version 2). Begründung: E2 genauer gefasst"));

    // Methodentext und Checkliste.
    let methods = t.owner.report_file("methods").unwrap().content;
    for part in [
        "Das Protokoll wurde am 12.01.2026 registriert: OSF (osf.io/abc12).",
        "Die Suche in MEDLINE wurde nach dem 19.11.2026 geändert oder wiederholt, zuletzt am 01.03.2027 (Version 2).",
        "## Charting\n\nExtrahiert wurde mit dem Formular „Charting“ (Version 1).",
        "von mindestens 2 Personen unabhängig extrahiert",
        "Erhoben wurden 4 Angaben:",
        "- Design (Kohorte, RCT)",
        "Runde 1: 4 Quellen, 2 Personen beteiligt. Abgeglichen: 4.",
        "Runde 2: 1 Quelle, 2 Personen beteiligt. Abgeglichen: 1.",
        "Kriterien geändert (Version 2): E2 genauer gefasst",
        "„Charting-Pilot“ wurde von der Leitung ohne erfülltes Gate freigegeben",
    ] {
        assert!(methods.contains(part), "fehlt: {part}\n{methods}");
    }
    assert_eq!(
        (item(&t.owner, 10).status, item(&t.owner, 15).status, item(&t.owner, 20).status),
        ("ready", "ready", "ready")
    );
    let checklist = t.owner.report_file("checklist").unwrap().content;
    assert!(checklist.starts_with("# Checkliste PRISMA-ScR"));
    assert_eq!(checklist.lines().filter(|l| l.starts_with("| ")).count(), 24, "Kopf, Trennzeile und 22 Punkte");

    // Alle sehen dasselbe; eine Registrierung von r1 an der App vorbei wird beim Einlesen abgewiesen.
    for member in [&t.r1, &t.r2, &t.viewer] {
        send_package(&t.owner, member);
        assert_eq!(member.protocol().unwrap(), t.owner.protocol().unwrap());
        assert_eq!(member.report().unwrap().table.n_charted, 5);
    }
    let forged = json!({"registered_on": "2025-01-01", "registry": "PROSPERO", "identifier": "", "note": ""});
    t.r1.store().append(t.r1.me(), "ProtocolRegistered", None, forged).unwrap();
    let report = merge(&t.owner, &wire(&export_return(&t.r1).unwrap())).unwrap();
    assert!(report.rejected.iter().any(|r| r.contains("Leitung und Admins")), "{:?}", report.rejected);
    assert_eq!(t.owner.protocol().unwrap().registration.unwrap().registry, "OSF");
}

#[test]
fn registration_is_prepared_from_the_review_and_own_texts_win() {
    let t = jbi_team_with_protocol();
    let find = |draft: &RegistrationDraft, key: &str| draft.items.iter().find(|i| i.item.key == key).unwrap().clone();
    let draft = t.owner.registration_draft().unwrap();
    assert_eq!((draft.items.len(), draft.sections.len(), draft.n_answered), (65, 6, 0));
    assert_eq!(draft.items.iter().map(|i| i.item.number).collect::<Vec<_>>(), (1..=65).collect::<Vec<_>>());
    assert!(draft.can_edit && draft.registration.is_none());

    // Was das Review schon weiß, steht als Vorschlag da; der Rest bleibt offen.
    let title = find(&draft, "title");
    assert_eq!((title.status, title.text()), ("suggested", "Testreview"));
    assert!(find(&draft, "criteria").suggestion.contains("Ausschluss:\n- E1 Falsche Population"));
    assert_eq!(find(&draft, "databases").suggestion, "MEDLINE");
    assert_eq!(find(&draft, "interfaces").suggestion, "- MEDLINE über Ovid");
    assert!(find(&draft, "query_strings").suggestion.contains("(headache OR migraine) AND adult"));
    assert!(find(&draft, "review_type").suggestion.contains("JBI Manual for Evidence Synthesis"));
    assert!(find(&draft, "review_type").suggestion.contains("PRISMA-ScR"));
    assert!(find(&draft, "review_stages").suggestion.starts_with("Protokoll und Team; Suche; Import und Dubletten"));
    let reliability = find(&draft, "screening_reliability").suggestion;
    assert!(reliability.contains("Pilot Titel/Abstract: 2 Personen bewerten jeden Eintrag unabhängig; weiter ab 75 %"));
    assert!(find(&draft, "screening_blinding").suggestion.contains("Titel/Abstract: verblindet"));
    assert!(find(&draft, "exclusion_criteria").suggestion.contains("In „Volltext-Screening“ braucht jeder Ausschluss"));
    assert!(find(&draft, "entities").suggestion.contains("- Land: Land, in dem die Arbeit entstand"));
    assert!(find(&draft, "synthesis_plan").suggestion.contains("- Land: Häufigkeit je Land"));
    assert!(find(&draft, "other_search").suggestion.contains("Zitationssuche"));
    for key in ["background", "primary_questions", "funding", "start_date"] {
        assert_eq!(find(&draft, key).status, "open", "{key}");
    }
    assert_eq!(draft.n_suggested + draft.n_open, 65);

    // Eigene Texte schreibt nur die Leitung; je Feld gilt der letzte, ein leerer nimmt ihn zurück.
    assert!(matches!(t.r1.draft_registration("background", "x"), Err(Error::Forbidden(_))));
    assert!(matches!(t.owner.draft_registration("lieblingsfarbe", "blau"), Err(Error::Invalid(_))));
    let draft = t.owner.draft_registration("background", "  Warum es das Review braucht  ").unwrap();
    assert_eq!(find(&draft, "background").answer.as_deref(), Some("Warum es das Review braucht"));
    t.owner.draft_registration("background", "Warum es das Review braucht").unwrap();
    let drafted = |review: &Review| review.store().events_of_types(&["ProtocolDrafted"]).unwrap().len();
    assert_eq!(drafted(&t.owner), 1, "derselbe Text ist kein neues Ereignis");
    let draft = t.owner.draft_registration("title", "Formalisierung von Kopfschmerz: ein Scoping Review").unwrap();
    let title = find(&draft, "title");
    assert_eq!((title.status, title.suggestion.as_str()), ("answered", "Testreview"));
    assert_eq!((draft.n_answered, draft.updated_at.is_some()), (2, true));
    let markdown = t.owner.registration_markdown().unwrap();
    assert!(markdown.contains("### 1 Title · Titel\n\nFormalisierung von Kopfschmerz: ein Scoping Review\n"));
    assert!(markdown
        .contains("### 21 Databases · Datenbanken\n\n*Vorschlag aus dem Review, noch nicht geprüft:*\n\nMEDLINE\n"));
    assert!(markdown.contains("### 18 Funding · Finanzierung\n\n*Noch offen.*\n"));
    let draft = t.owner.draft_registration("title", "").unwrap();
    assert_eq!((find(&draft, "title").status, draft.n_answered), ("suggested", 1));

    // Texte aus einer bestehenden Registrierung kommen in einem Ereignis; eigene Texte bleiben, außer
    // auf Wunsch, und ein leerer Text nimmt nichts zurück.
    let texts = |pairs: &[(&str, &str)]| -> std::collections::BTreeMap<String, String> {
        pairs.iter().map(|(key, text)| (key.to_string(), text.to_string())).collect()
    };
    let osf = texts(&[("background", "Aus der Registrierung"), ("funding", " Keine Förderung "), ("end_date", "")]);
    assert!(matches!(t.r1.import_registration(&osf, false), Err(Error::Forbidden(_))));
    assert!(matches!(
        t.owner.import_registration(&texts(&[("lieblingsfarbe", "blau")]), false),
        Err(Error::Invalid(_))
    ));
    let before = drafted(&t.owner);
    let draft = t.owner.import_registration(&osf, false).unwrap();
    assert_eq!(find(&draft, "background").text(), "Warum es das Review braucht");
    assert_eq!(find(&draft, "funding").answer.as_deref(), Some("Keine Förderung"));
    assert_eq!((find(&draft, "end_date").status, draft.n_answered), ("open", 2));
    t.owner.import_registration(&osf, false).unwrap();
    assert_eq!(drafted(&t.owner), before + 1, "nichts Neues ist kein neues Ereignis");
    let draft = t.owner.import_registration(&osf, true).unwrap();
    assert_eq!(find(&draft, "background").text(), "Aus der Registrierung");
    t.owner.draft_registration("background", "Warum es das Review braucht").unwrap();

    // Das Team liest mit; ein untergeschobener Eintrag eines Reviewers wird beim Einlesen abgewiesen.
    send_package(&t.owner, &t.r1);
    let seen = t.r1.registration_draft().unwrap();
    assert_eq!((find(&seen, "background").status, seen.can_edit), ("answered", false));
    let forged = json!({"form": "osf_gsrrf", "answers": {"background": "Anders"}});
    t.r1.store().append(t.r1.me(), "ProtocolDrafted", None, forged).unwrap();
    let report = send_return(&t.r1, &t.owner);
    assert_eq!(report.rejected.len(), 1, "{:?}", report.rejected);
    assert_eq!(find(&t.owner.registration_draft().unwrap(), "background").text(), "Warum es das Review braucht");

    // Nach dem Einreichen trägt die Leitung die Registrierung ein; der Dialog zeigt sie.
    t.owner.register_protocol("2026-11-20", "OSF", "osf.io/abc12", "").unwrap();
    assert_eq!(t.owner.registration_draft().unwrap().registration.unwrap().registry, "OSF");
    assert!(t.owner.verify_chain().unwrap().ok);
}

#[test]
fn reviews_without_a_checklist_in_the_template_get_none() {
    let t = Team::with_template(Some("free"));
    let report = t.owner.report().unwrap();
    assert!(report.checklist.is_none() && report.protocol.deviations.is_empty());
    assert!(matches!(t.owner.report_file("checklist"), Err(Error::Invalid(_))));
    assert_eq!(report.table, ort_core::report::TableInfo::default());
}

#[test]
fn single_extraction_is_checked_by_a_second_person() {
    let t = team_before_charting();
    let mut form = charting_form(json!({}));
    form["fields"][1]["analysis"] = json!("Häufigkeit");
    t.owner.publish_form(&form).unwrap();
    t.owner.override_gate("charting_pilot", "Formular aus einem früheren Review").unwrap();
    assert!(t
        .owner
        .open_stage(&OpenStage { decision_rule: Some("liberal".into()), ..t.owner.stage_defaults("charting").unwrap() })
        .is_err());
    let stage = open(&t, "charting", |p| {
        p.decision_rule = Some("single_verified".into());
        p.blind = false;
    });
    let record = &sources_of(&t.r1, &stage.id)[0];
    chart(&t.r1, &stage.id, record, "Polen", "RCT");
    send_return(&t.r1, &t.owner);
    assert_eq!(t.owner.form_stage(&stage.id).unwrap().counts.unwrap().extracted, 1);
    assert_eq!(t.owner.form_stage(&stage.id).unwrap().sources_ready, 1, "eine Person genügt bei single_verified");

    // Die zweite Person sieht die Werte, trägt nichts Eigenes ein und korrigiert über geklärte Werte.
    send_package(&t.owner, &t.r2);
    let entry = t.r2.form_entry(&stage.id, record).unwrap();
    assert_eq!((entry.mode, t.r2.form_stage(&stage.id).unwrap().rows[0].mine), ("verify", "to_verify"));
    assert!(matches!(t.r2.record_form_value(&stage.id, record, "country", &json!("CZ")), Err(Error::Conflict(_))));
    t.r2.record_form_consensus(&stage.id, record, "country", &json!("Tschechien"), "Tabelle 1").unwrap();
    t.r2.complete_form_entry(&stage.id, record, None).unwrap();
    // Wer extrahiert hat, kann die eigene Arbeit nicht selbst prüfen.
    t.r1.complete_form_entry(&stage.id, record, None).unwrap();
    assert_eq!(t.r1.form_entry(&stage.id, record).unwrap().compared.unwrap().status, "extracted");
    send_return(&t.r2, &t.owner);
    send_return(&t.r1, &t.owner);
    let compared = t.owner.form_entry(&stage.id, record).unwrap().compared.unwrap();
    assert_eq!(compared.status, "done");
    let country = compared.cells.iter().find(|cell| cell.field == "country").unwrap();
    assert_eq!((country.status, country.value.as_str()), ("consensus", Some("Tschechien")));
    let counts = t.owner.form_stage(&stage.id).unwrap().counts.unwrap();
    assert_eq!((counts.done, counts.open), (1, 3));
    assert!(!t.owner.close_stage(&stage.id).unwrap().gate.unwrap().passed, "drei Quellen fehlen noch");
    let methods = t.owner.report().unwrap().methods;
    assert!(methods.contains("1 Feld wurde bei der Prüfung berichtigt."), "{methods}");
    assert!(!methods.contains("in der Klärung festgelegt"), "{methods}");
    assert!(methods.contains("- Design (Kohorte, RCT). Auswertung: Häufigkeit."), "{methods}");

    // Zu früh geschlossen ist keine Sackgasse: die nächste Runde bekommt die drei offenen Quellen.
    let next = open(&t, "charting", |p| {
        p.decision_rule = Some("single_verified".into());
        p.blind = false;
    });
    assert_eq!((next.round, next.n_records), (2, 3));
    assert!(!sources_of(&t.owner, &next.id).contains(record));
    let methods = t.owner.report().unwrap().methods;
    assert!(methods.contains("3 davon blieben in einer früheren Runde ohne Abgleich"), "{methods}");
}

#[test]
fn form_events_are_checked_when_a_file_is_read() {
    let t = team_before_charting();
    let form = t.owner.publish_form(&charting_form(json!({}))).unwrap();
    let pilot = open(&t, "charting_pilot", |_| {});
    send_package(&t.owner, &t.viewer);
    let record = sources_of(&t.r1, &pilot.id)[0].clone();
    let value = |field: &str, value: serde_json::Value| json!({"record_id": record, "field": field, "group_index": 0, "value": value, "form_version": 1});
    let rejected = |from: &Review, event_type: &str, stage: Option<Uuid>, payload: serde_json::Value| {
        from.store().append(from.me(), event_type, stage, payload).unwrap();
        let report = merge(&t.owner, &wire(&export_return(from).unwrap())).unwrap();
        // Eine abgewiesene Kette bleibt stehen und wird bei jedem Einlesen wieder gemeldet.
        report
            .rejected
            .iter()
            .find(|r| r.contains(&ort_core::catalog::label(event_type)))
            .expect("das Ereignis wird abgewiesen")
            .clone()
    };
    // richtige Rolle, passender Wert
    t.r1.record_form_value(&pilot.id, &record, "country", &json!("Polen")).unwrap();
    assert_eq!(send_return(&t.r1, &t.owner).rejected, Vec::<String>::new());
    // falsche Rolle
    assert!(rejected(&t.viewer, "FormValueRecorded", Some(pilot.id), value("country", json!("Polen")))
        .contains("darf nicht abstimmen"));
    let published = charting_form(json!({"form_id": form.id, "version": 2}));
    assert!(rejected(&t.r1, "FormVersionPublished", None, published).contains("Leitung und Admins"));
    // Wert passt nicht zum Feld, Stimme in einer Formular-Stufe, Klärung in einer verblindeten Stufe
    assert!(rejected(&t.r1, "FormValueRecorded", Some(pilot.id), value("n", json!("viele"))).contains("ganze Zahl"));
    let vote = json!({"record_id": record, "decision": "include"});
    assert!(rejected(&t.r2, "VoteCast", Some(pilot.id), vote).contains("Formular"));
    assert!(rejected(&t.r2, "FormConsensusRecorded", Some(pilot.id), value("country", json!("Polen")))
        .contains("verblindet"));
    // geschlossene Stufe
    let late = person("spät");
    t.owner.set_member(&late.public(), "reviewer").unwrap();
    let again = t.owner.set_member(&late.public(), "reviewer").unwrap_err().to_string();
    assert!(again.contains("spät ist schon Mitglied"), "{again}");
    let pkg = wire(&ort_core::exchange::export_package(&t.owner, &late.actor_id).unwrap());
    let late = ort_core::exchange::create_from_package(&t.dir.path().join("late.sqlite"), late, &pkg).unwrap().0;
    late.record_form_value(&pilot.id, &record, "country", &json!("Polen")).unwrap();
    t.owner.unblind_stage(&pilot.id).unwrap();
    t.owner.close_stage(&pilot.id).unwrap();
    let report = send_return(&late, &t.owner);
    assert!(report.rejected[0].contains("bereits geschlossen"), "{:?}", report.rejected);
    assert!(t.owner.verify_chain().unwrap().ok);
    // Das Mitglied erfährt es mit dem nächsten Paket: ein Eintrag, dessen Wert nicht mehr zählt.
    let back = send_package(&t.owner, &late);
    assert_eq!(back.late.len(), 1, "{:?}", back.late);
    assert_eq!((back.late[0].stage_id, back.late[0].n_records), (pilot.id, 1));
}

/// Derselbe Ablauf für jede Vorlage: Stationen der Reihe nach, bis alle abgeschlossen sind, die die
/// App bearbeiten kann. Im Test steht kein Schlüssel einer Station.
fn walk(template: &str) -> Team {
    let t = walk_to(template, None);
    walk_end(template, t)
}

/// Der Ablauf bis vor die Station `stop`; ohne Angabe durch alle Stationen.
fn walk_to(template: &str, stop: Option<&str>) -> Team {
    let t = Team::with_template(Some(template));
    let stations = t.owner.stations().unwrap();
    for planned in stations.iter().filter(|s| s.available) {
        if stop == Some(planned.key.as_str()) {
            return t;
        }
        let now = station(&t.owner, &planned.key);
        assert_ne!(now.state, "locked", "{template}: {} ist gesperrt durch {:?}", now.label, now.blocked_by);
        match now.kind.as_str() {
            "setup" => {
                match now.tool.as_deref() {
                    Some("protocol") => drop(t.owner.publish_criteria(&criteria("")).unwrap()),
                    Some("search") => drop(t.owner.publish_search(&search("MEDLINE", json!({}))).unwrap()),
                    Some("fulltext") => drop(retrieve_fulltexts(&t)),
                    Some("citation") => {
                        let found = search("Zitationssuche", json!({"origin": "citation", "platform": ""}));
                        t.owner.publish_search(&found).unwrap();
                    }
                    Some("retractions") => common::check_retractions(&t.owner, "included", &[]),
                    Some("bundling") => {
                        let list = t.owner.sources().unwrap();
                        let ids: Vec<Uuid> = list.sources.iter().map(|s| s.id).collect();
                        t.owner.set_source_type(&ids, &list.source_types[0].key).unwrap();
                    }
                    _ => {}
                }
                if now.blocking {
                    assert_eq!(station(&t.owner, &now.key).state, "done", "{template}: {}", now.label);
                }
            }
            "screening" => {
                let stage = open(&t, &now.key, |_| {});
                assert_eq!(stage.station.as_deref(), Some(now.key.as_str()));
                let n = stage.n_records as usize;
                // In einer Stichprobe schließen beide den ersten Eintrag aus: Ohne Streuung wäre Kappa
                // nicht bestimmbar, und ein Gate mit Kappa käme nie durch.
                let first = if stage.scope.as_deref() == Some("sample") { "exclude" } else { "include" };
                let plan: Vec<&str> = (0..n).map(|i| if i == 0 { first } else { "include" }).collect();
                vote_all(&t, &stage.id, &plan, &plan);
                if stage.blind_active {
                    t.owner.unblind_stage(&stage.id).unwrap();
                }
                let closed = t.owner.close_stage(&stage.id).unwrap();
                assert_eq!(closed.gate.is_some(), now.blocking);
                assert!(closed.gate.is_none_or(|g| g.passed), "{template}: {}", now.label);
                assert_eq!(station(&t.owner, &now.key).state, "done", "{template}: {}", now.label);
            }
            "form" => {
                // Das erste Startformular mit dem Zweck der Station, solange es dafür noch keines gibt.
                let purpose = builtin_template(template).unwrap().station(&now.key).unwrap().form.clone();
                let purpose = purpose.unwrap_or_else(|| "charting".into());
                let forms = t.owner.forms().unwrap();
                if !forms.forms.iter().any(|f| f.purpose == purpose) {
                    let starter = forms.starters.iter().find(|s| s.purpose == purpose).unwrap();
                    t.owner.publish_form(&serde_json::to_value(starter).unwrap()).unwrap();
                }
                let stage = open(&t, &now.key, |_| {});
                let view = t.owner.form_stage(&stage.id).unwrap();
                for reviewer in [&t.r1, &t.r2] {
                    // Bei einfacher Extraktion mit Prüfung sieht die zweite Person die Arbeit der ersten
                    // und schließt nur ab; verblindet kommt davon nichts an.
                    send_package(&t.owner, reviewer);
                    for row in &view.rows {
                        let record = row.record_id.to_string();
                        let extracts = reviewer.form_entry(&stage.id, &record).unwrap().mode == "extract";
                        for field in view.form.fields.iter().filter(|f| f.required && extracts) {
                            let value = match field.kind.as_str() {
                                "integer" => json!(1),
                                "decimal" => json!("1,5"),
                                "choice" => json!(field.options[0]),
                                "multi_choice" => json!([field.options[0]]),
                                "finding" => {
                                    json!({"finding": "x", "illustration": "„x“", "page": 2, "credibility": "credible"})
                                }
                                _ => json!("x"),
                            };
                            // Wiederholbare Abschnitte bekommen einen Eintrag.
                            let index = i64::from(field.repeat);
                            reviewer.record_form_value_at(&stage.id, &record, &field.key, index, &value, None).unwrap();
                        }
                        reviewer.complete_form_entry(&stage.id, &record, extracts.then_some(60)).unwrap();
                    }
                    send_return(reviewer, &t.owner);
                }
                if stage.blind_active {
                    t.owner.unblind_stage(&stage.id).unwrap();
                }
                if !view.form.confirmed {
                    t.owner.confirm_form(&view.form.id).unwrap();
                }
                let closed = t.owner.close_stage(&stage.id).unwrap();
                assert!(closed.gate.is_none_or(|g| g.passed), "{template}: {}", now.label);
                assert_eq!(station(&t.owner, &now.key).state, "done", "{template}: {}", now.label);
            }
            "report" => {}
            other => panic!("{template}: Station der Art {other} gilt als verfügbar"),
        }
    }
    t
}

fn walk_end(template: &str, t: Team) -> Team {
    // Am Ende geht das Flussdiagramm auf, und nichts ist mehr offen.
    let report = t.owner.report().unwrap();
    assert_eq!(report.problems, Vec::<String>::new(), "{template}");
    assert!(report.flow.complete, "{template}: {:?}", report.flow.levels);
    assert_eq!(report.flow.included, Some(4), "{template}");
    // Der Methodentext nennt je Ebene dieselben Zahlen wie das Flussdiagramm.
    let methods = t.owner.report_file("methods").unwrap().content;
    for level in &report.flow.levels {
        let line = format!(
            "Geprüft: {}, eingeschlossen: {}, ausgeschlossen: {}",
            level.assessed, level.included, level.excluded
        );
        assert!(methods.contains(&line), "{template}, {}: {line} fehlt in:\n{methods}", level.label);
    }
    let identified = format!("Übernommen aus 1 Quelle: {} {}", report.flow.identified, report.flow.records_term);
    assert!(methods.contains(&identified), "{template}: {identified} fehlt in:\n{methods}");
    for member in [&t.r1, &t.r2, &t.viewer] {
        send_package(&t.owner, member);
        assert_eq!(states(member), states(&t.owner), "alle sehen denselben Stand");
        assert!(member.verify_chain().unwrap().ok);
    }
    let after = t.owner.stations().unwrap();
    assert!(after.iter().filter(|s| s.blocking).all(|s| s.state == "done"));
    assert!(after.iter().filter(|s| s.kind == "screening").all(|s| s.state == "done"));
    t
}

#[test]
fn same_walk_runs_with_the_scoping_template() {
    walk("jbi_scoping");
}

/// Der Systematic Review läuft mit Gruppen in der Extraktion und einer Bewertung durch und berichtet nach
/// PRISMA 2020: Berichte im Diagramm, Studien am Ende, 27 Punkte in der Checkliste.
/// Umbrella Review nach JBI: Die Primärstudien je Review ergeben Zitationsmatrix und CCA, berichtet wird
/// nach PRIOR. Im Ablauf nennt jedes Review dieselbe Primärstudie „x“: volle Überschneidung.
#[test]
fn same_walk_runs_with_the_umbrella_template() {
    let t = walk("umbrella_review");
    let report = t.owner.report().unwrap();
    assert_eq!(report.flow.sources_term, "Reviews");
    let overlap = report.overlap.clone().expect("Matrix der Primärstudien");
    assert_eq!((overlap.reviews.len(), overlap.studies.len(), overlap.n_mentions), (4, 1, 4));
    assert_eq!(overlap.cca, Some(1.0));
    assert_eq!(overlap.pairs.len(), 6);
    assert!(overlap.pairs.iter().all(|p| (p.shared, p.union, p.cca) == (1, 1, Some(1.0))));
    assert!(report.overlap_svg.as_deref().is_some_and(|s| s.starts_with("<svg") && s.contains(">100<")));
    let csv = t.owner.report_file("overlap").unwrap().content;
    assert!(csv.starts_with("primary_study,") && csv.contains("\nx,1,1,1,1,4\n"), "{csv}");
    let methods = t.owner.report_file("methods").unwrap().content;
    for part in [
        "Die 4 abgeglichenen Reviews schlossen zusammen 1 verschiedene Primärstudien ein (4 Nennungen)",
        "Die korrigierte überdeckte Fläche (CCA) betrug 100,0 %, eine sehr hohe Überschneidung nach Pieper et al. (2014)",
    ] {
        assert!(methods.contains(part), "{part} fehlt in:\n{methods}");
    }
    let checklist = report.checklist.unwrap();
    assert_eq!((checklist.name.as_str(), checklist.items.len()), ("PRIOR", 27));
    assert_eq!((checklist.items[16].number, checklist.items[16].status), (17, "ready"));
    assert!(report.findings.is_none());
    assert!(matches!(t.owner.report_file("findings"), Err(Error::Invalid(_))));
}

/// Unterschiedliche Studienlisten je Review: Die Matrix führt jede Primärstudie einmal, auch bei anderer
/// Schreibweise, und die CCA folgt Pieper et al. (2014) insgesamt und je Paar.
#[test]
fn overlap_counts_shared_primary_studies_across_reviews() {
    let t = walk_to("umbrella_review", Some("extraction"));
    let stage = open(&t, "extraction", |_| {});
    let view = t.owner.form_stage(&stage.id).unwrap();
    assert_eq!(view.rows.len(), 4);
    // Review 1 und 2 teilen sich genau eine Studie, in anderer Schreibweise; sonst überschneidet sich nichts.
    let lists: [&[&str]; 4] = [
        &["Meyer 2019", "B 2001", "C 2002", "D 2003", "E 2004"],
        &["meyer  2019", "F 2005", "G 2006", "H 2007", "I 2008"],
        &["J 2009", "K 2010", "L 2011", "M 2012"],
        &["N 2013", "O 2014", "P 2015"],
    ];
    for reviewer in [&t.r1, &t.r2] {
        for (row, list) in view.rows.iter().zip(lists) {
            let record = row.record_id.to_string();
            let set = |field: &str, index: i64, value: &str| {
                reviewer.record_form_value_at(&stage.id, &record, field, index, &json!(value), None).unwrap();
            };
            set("objectives", 0, "x");
            set("outcome", 1, "x");
            set("outcome_result", 1, "x");
            for (i, study) in list.iter().enumerate() {
                set("primary_study", i as i64 + 1, study);
            }
            reviewer.complete_form_entry(&stage.id, &record, Some(60)).unwrap();
        }
        send_return(reviewer, &t.owner);
    }
    // Verblindet gibt es keine Matrix.
    assert!(t.owner.report().unwrap().overlap.is_none_or(|o| o.reviews.is_empty()));
    t.owner.unblind_stage(&stage.id).unwrap();

    let report = t.owner.report().unwrap();
    assert_eq!(report.problems, Vec::<String>::new());
    let overlap = report.overlap.expect("Matrix der Primärstudien");
    assert_eq!((overlap.reviews.len(), overlap.studies.len(), overlap.n_mentions), (4, 16, 17));
    // (N − r) / (r·c − r) = (17 − 16) / (16·4 − 16) = 1/48
    let close = |value: Option<f64>, expected: f64| (value.unwrap() - expected).abs() < 1e-12;
    assert!(close(overlap.cca, 1.0 / 48.0), "{:?}", overlap.cca);
    assert_eq!(ort_core::synthesis::cca_level(overlap.cca.unwrap()), "slight");
    let at = |row: usize| overlap.review_ids.iter().position(|id| *id == view.rows[row].record_id).unwrap();
    for pair in &overlap.pairs {
        let shared = [pair.a, pair.b].iter().all(|i| *i == at(0) || *i == at(1));
        if shared {
            // Zwei Listen mit je fünf Studien, eine gemeinsam: (10 − 9) / (9·2 − 9) = 1/9
            assert_eq!((pair.shared, pair.union), (1, 9));
            assert!(close(pair.cca, 1.0 / 9.0));
            assert_eq!(ort_core::synthesis::cca_level(pair.cca.unwrap()), "high");
        } else {
            assert_eq!((pair.shared, pair.cca), (0, Some(0.0)), "{pair:?}");
        }
    }
    // Die gemeinsame Studie steht einmal in der Matrix, in der zuerst gelesenen Schreibweise.
    let both: Vec<&String> = overlap
        .studies
        .iter()
        .zip(&overlap.matrix)
        .filter(|(_, row)| row.iter().filter(|x| **x).count() == 2)
        .map(|(s, _)| s)
        .collect();
    assert_eq!(both.len(), 1);
    assert_eq!(instance_fold(both[0]), "meyer 2019");
    let csv = t.owner.report_file("overlap").unwrap().content;
    assert_eq!(csv.lines().count(), 17);
    assert_eq!(csv.lines().filter(|l| l.ends_with(",2")).count(), 1, "{csv}");
    assert_eq!(csv.lines().skip(1).filter(|l| l.ends_with(",1")).count(), 15, "{csv}");
    let methods = t.owner.report_file("methods").unwrap().content;
    for part in [
        "Die 4 abgeglichenen Reviews schlossen zusammen 16 verschiedene Primärstudien ein (17 Nennungen)",
        "Die korrigierte überdeckte Fläche (CCA) betrug 2,1 %, eine leichte Überschneidung nach Pieper et al. (2014)",
    ] {
        assert!(methods.contains(part), "{part} fehlt in:\n{methods}");
    }
}

/// Schreibweise ohne Groß- und Kleinschreibung und mit einfachen Leerzeichen.
fn instance_fold(label: &str) -> String {
    label.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Qualitative Evidenzsynthese nach JBI: Befunde mit Belegzitat, Seite und Glaubwürdigkeit werden
/// abgeglichen und als Liste für die Meta-Aggregation ausgegeben, berichtet wird nach ENTREQ.
#[test]
fn same_walk_runs_with_the_qualitative_template() {
    let t = walk("qualitative_review");
    let report = t.owner.report().unwrap();
    let findings = report.findings.clone().expect("Befunde");
    assert_eq!((findings.n_sources, findings.n_findings, findings.by_level, findings.unrated), (4, 4, [0, 4, 0], 0));
    let csv = t.owner.report_file("findings").unwrap().content;
    assert!(csv.starts_with("record_id,source,authors,year,title,entry,field,finding,illustration,page,credibility\n"));
    assert!(csv.lines().nth(1).unwrap().ends_with(",x,Befund mit Belegzitat,x,„x“,2,C"), "{csv}");
    let methods = t.owner.report_file("methods").unwrap().content;
    let part = "Befunde: Aus 4 Studien wurden 4 Befunde mit Belegzitat extrahiert und abgeglichen. Glaubwürdigkeit nach JBI: eindeutig 0, glaubwürdig 4, nicht gestützt 0, ohne Angabe 0.";
    assert!(methods.contains(part), "{part} fehlt in:\n{methods}");
    // Die Tabelle der Quellen zeigt den Befund als Text mit Kürzel.
    let table = t.owner.report_file("table").unwrap().content;
    assert!(table.contains("(S. 2) [C]"), "{table}");
    // Meta-Aggregation: drei Befunde in eine Kategorie, diese in einen synthetisierten Befund.
    use ort_core::synthesis::{Category, MetaAggregation, Synthesized};
    let meta = t.owner.meta_aggregation().unwrap().expect("Befunde vorhanden");
    assert_eq!((meta.unassigned.len(), meta.categories.len(), meta.editable), (4, 0, true));
    assert!(matches!(t.owner.report_file("meta_aggregation"), Err(Error::Invalid(_))));
    let refs: Vec<String> = meta.unassigned.iter().map(|f| f.reference.clone()).collect();
    let category = Uuid::new_v4();
    let set = MetaAggregation {
        categories: vec![Category { id: category, label: "Halt im Alltag".into(), findings: refs[..3].to_vec() }],
        syntheses: vec![Synthesized {
            id: Uuid::new_v4(),
            statement: "Struktur gibt Sicherheit".into(),
            categories: vec![category],
        }],
    };
    let view = t.owner.set_meta_aggregation(&set).unwrap();
    assert_eq!((view.categories[0].findings.len(), view.unassigned.len()), (3, 1));
    assert_eq!((view.syntheses[0].n_findings, view.syntheses[0].credibility.by_level), (3, [0, 3, 0]));
    let n = t.owner.verify_chain().unwrap();
    assert!(n.ok);
    // Ein unveränderter Stand schreibt nichts; ein Befund in zwei Kategorien und Unbekanntes werden abgelehnt.
    let count = || t.owner.events().unwrap().len();
    let before = count();
    t.owner.set_meta_aggregation(&set).unwrap();
    assert_eq!(count(), before);
    let mut twice = set.clone();
    twice.categories.push(Category { id: Uuid::new_v4(), label: "Zweite".into(), findings: refs[..1].to_vec() });
    assert!(matches!(t.owner.set_meta_aggregation(&twice), Err(Error::Invalid(_))));
    let mut unknown = set.clone();
    unknown.categories[0].findings.push("gibt-es-nicht".into());
    assert!(matches!(t.owner.set_meta_aggregation(&unknown), Err(Error::Invalid(_))));
    assert!(matches!(t.r1.set_meta_aggregation(&set), Err(Error::Forbidden(_))));
    let csv = t.owner.report_file("meta_aggregation").unwrap().content;
    assert_eq!(csv.lines().count(), 4, "{csv}");
    assert!(csv.lines().nth(1).unwrap().starts_with("Struktur gibt Sicherheit,Halt im Alltag,"), "{csv}");
    let methods = t.owner.report_file("methods").unwrap().content;
    let part = "(Befunde in Kategorien: 3, Kategorien: 1, synthetisierte Befunde: 1, Befunde ohne Kategorie: 1)";
    assert!(methods.contains(part), "{part} fehlt in:\n{methods}");
    // Was die Leitung festhält, kommt beim Team an.
    send_package(&t.owner, &t.r1);
    assert_eq!(t.r1.meta_aggregation().unwrap().unwrap().categories.len(), 1);
    let checklist = report.checklist.unwrap();
    assert_eq!((checklist.name.as_str(), checklist.items.len()), ("ENTREQ", 21));
    assert_eq!((checklist.items[19].number, checklist.items[19].status), (20, "ready"));
    assert!(report.overlap.is_none());
}

#[test]
fn same_walk_runs_with_the_systematic_template() {
    let t = walk("systematic_review");
    let stations = t.owner.stations().unwrap();
    assert!(stations.iter().all(|s| s.available), "die Vorlage braucht keinen neuen Baustein");
    assert!(stations.iter().filter(|s| s.kind != "report").all(|s| s.blocking && s.state == "done"));
    // Die Bewertungsstation prüft, ob alle Studien bewertet sind, die Extraktion, ob alle extrahiert sind.
    let label = |key: &str| {
        let station = stations.iter().find(|s| s.key == key).unwrap();
        station.checks.iter().find(|c| c.check == "all_extracted").unwrap().label.clone()
    };
    assert_eq!(label("appraisal"), "Alle Studien bewertet");
    assert_eq!(label("extraction"), "Alle Studien extrahiert");
    let stages = t.owner.detail().unwrap().stages;
    for stage in stages.iter().filter(|s| s.station.is_some()) {
        assert_eq!(stage.decision_rule, "unanimous", "{:?}", stage.station);
    }

    let report = t.owner.report().unwrap();
    assert_eq!((report.flow.style.as_str(), report.flow.sources_term.as_str()), ("prisma_2020", "Studien"));
    assert!(report.svg.contains("Berichte auf Eignung"), "{}", report.svg);
    assert!(report.svg.contains("Eingeschlossene Studien: 4"));
    assert!(report.svg.contains("Berichte eingeschlossener Studien: 4"));
    // Die Tabelle bleibt bei der Extraktion, die Bewertung hat ihre eigenen Dateien.
    assert_eq!(report.table.n_charted, 4);
    assert!(report.appraisal_svg.is_some(), "Ampel fehlt");
    let checklist = report.checklist.as_ref().expect("Checkliste PRISMA 2020");
    assert_eq!((checklist.name.as_str(), checklist.items.len()), ("PRISMA 2020", 27));
    let status = |n: i64| checklist.items.iter().find(|i| i.number == n).unwrap().status;
    for n in [6, 7, 8, 9, 10, 11, 16, 17, 18, 19] {
        assert_eq!(status(n), "ready", "Punkt {n}");
    }
    for n in [12, 13, 20, 22] {
        assert_eq!(status(n), "manual", "Punkt {n}: Synthese schreibt das Team");
    }
    assert!(t.owner.report_file("groups").unwrap().content.lines().count() > 1, "Arme und Endpunkte als Langformat");
}

#[test]
fn same_walk_runs_with_the_free_template() {
    walk("free");
}

#[test]
fn rapid_review_runs_with_the_same_parts_and_names_its_shortcuts() {
    let t = walk("rapid_review");
    let stations = t.owner.stations().unwrap();
    assert!(stations.iter().all(|s| s.available), "die Vorlage braucht keinen neuen Baustein");
    assert!(stations.iter().filter(|s| s.kind != "report").all(|s| s.blocking && s.state == "done"));

    // Der Pilot lief mit zwei unabhängigen Stimmen, alles danach mit einer Stimme und Prüfung.
    let stages = t.owner.detail().unwrap().stages;
    let rule = |key: &str| {
        let stage = stages.iter().find(|s| s.station.as_deref() == Some(key)).unwrap();
        (stage.decision_rule.clone(), stage.blind)
    };
    assert_eq!(rule("pilot_title_abstract"), ("unanimous".to_string(), true));
    assert_eq!(rule("extraction_pilot"), ("unanimous".to_string(), true));
    for key in ["title_abstract", "fulltext", "extraction"] {
        assert_eq!(rule(key), ("single_verified".to_string(), false), "{key}");
    }
    let shortcut = OpenStage {
        decision_rule: Some("single_verified".into()),
        blind: false,
        ..t.owner.stage_defaults("pilot_title_abstract").unwrap()
    };
    assert!(matches!(t.owner.open_stage(&shortcut), Err(Error::Invalid(_))), "der Pilot bleibt doppelt");

    // Jede Abkürzung steht bei den Limitationen; die Begriffe kommen aus der Vorlage.
    let report = t.owner.report().unwrap();
    assert!(report.methods.contains("Der Ablauf folgte der Vorlage „Rapid Review“"));
    assert!(
        report.methods.contains("Für den Übergang war verlangt: Cohens Kappa mindestens 0,80."),
        "{}",
        report.methods
    );
    let limitations = report.methods.split("## Abweichungen und Limitationen").nth(1).unwrap();
    for label in ["Titel/Abstract", "Volltext-Screening", "Datenextraktion", "Bewertung des Verzerrungsrisikos"] {
        assert!(limitations.contains(&format!("- In „{label}“")), "{label} fehlt in:\n{limitations}");
    }
    assert!(!limitations.contains("- In „Pilot und doppelte Bewertung“"));
    assert!(limitations.contains("einzelne passende Studien können dadurch fehlen"));
    assert!(limitations.contains("extrahierte nur eine Person alle Studien"));
    assert_eq!((report.flow.sources_term.as_str(), report.table.n_charted), ("Studien", 4));
    assert!(report.checklist.is_none(), "PRISMA-ScR passt nicht; eine eigene Checkliste gibt es noch nicht");
}

#[test]
fn state_of_the_art_review_blocks_nothing_and_one_vote_is_enough() {
    let t = Team::with_template(Some("state_of_the_art"));
    let stations = t.owner.stations().unwrap();
    assert!(stations.iter().all(|s| s.available && !s.blocking && s.state != "locked"));
    // Ohne Kriterien und ohne Suche lässt sich sofort auswählen, mit einer Stimme je Eintrag.
    let stage = open(&t, "title_abstract", |_| {});
    assert_eq!((stage.min_reviewers, stage.blind, stage.decision_rule.as_str()), (1, false, "unanimous"));
    for _ in 0..stage.n_records {
        let record = t.r1.next_record(&stage.id).unwrap().record.unwrap();
        vote(&t.r1, &stage.id, &record.id.to_string(), "include");
    }
    send_return(&t.r1, &t.owner);
    assert!(t.owner.close_stage(&stage.id).unwrap().gate.is_none());
    let report = t.owner.report().unwrap();
    assert_eq!(report.flow.levels[0].included, 4);
    assert!(report.methods.contains("- In „Titel/Abstract“ bewertete nur eine Person jeden Eintrag, ohne Prüfung"));

    // Derselbe Ablauf wie bei den anderen Vorlagen geht bis zur Auswertung durch.
    let t = walk("state_of_the_art");
    let report = t.owner.report().unwrap();
    assert_eq!((report.table.n_charted, report.checklist.is_none()), (4, true));
    assert!(report.methods.contains("Auswertungsformular"));

    // Was das Formular als Auswertung nennt, zeigt der Bericht: Zeitleiste mit Wendepunkt und die Verteilung.
    let t = walk_to("state_of_the_art", Some("analysis"));
    let forms = t.owner.forms().unwrap();
    let starter = forms.starters.iter().find(|s| s.purpose == "charting").unwrap();
    t.owner.publish_form(&serde_json::to_value(starter).unwrap()).unwrap();
    let stage = open(&t, "analysis", |_| {});
    let view = t.owner.form_stage(&stage.id).unwrap();
    for reviewer in [&t.r1, &t.r2] {
        send_package(&t.owner, reviewer);
        for (i, row) in view.rows.iter().enumerate() {
            let record = row.record_id.to_string();
            if reviewer.form_entry(&stage.id, &record).unwrap().mode != "extract" {
                reviewer.complete_form_entry(&stage.id, &record, None).unwrap();
                continue;
            }
            let set =
                |field: &str, value: Value| reviewer.record_form_value(&stage.id, &record, field, &value).unwrap();
            set("period", json!("im Zeitraum"));
            set("contribution", json!("x"));
            if i == 0 {
                set("turning_point", json!("Erste Studie mit Längsschnitt"));
                set("stance", json!("widerspricht ihr"));
            }
            reviewer.complete_form_entry(&stage.id, &record, Some(60)).unwrap();
        }
        send_return(reviewer, &t.owner);
    }
    if t.owner.list_stages().unwrap().iter().any(|s| s.id == stage.id && s.blind_active) {
        t.owner.unblind_stage(&stage.id).unwrap();
    }
    let report = t.owner.report().unwrap();
    let timeline = report.timeline.expect("Zeitleiste");
    assert_eq!(
        (timeline.points.len(), timeline.category_label.as_str(), timeline.turning_label.as_str()),
        (4, "Einordnung", "Wendepunkt")
    );
    let years: Vec<Option<i64>> = timeline.points.iter().map(|p| p.year).collect();
    assert!(years.windows(2).all(|w| w[0].is_none() == w[1].is_none() && w[0] <= w[1] || w[1].is_none()), "{years:?}");
    assert_eq!(timeline.points.iter().filter(|p| !p.turning.is_empty()).count(), 1);
    let svg = report.timeline_svg.expect("Zeitleiste als SVG");
    assert!(svg.contains("Erste Studie mit Längsschnitt") && svg.contains("font-weight=\"bold\""), "{svg}");
    assert_eq!(t.owner.report_file("timeline").unwrap().content, svg);
    assert_eq!(report.distributions.len(), 1);
    let stance = &report.distributions[0];
    assert_eq!((stance.label.as_str(), stance.n_sources, stance.n_empty), ("Verhältnis zur eigenen Deutung", 4, 3));
    assert_eq!(stance.counts[1], ("widerspricht ihr".to_string(), 1));
    for part in [
        "1 davon wurden als Wendepunkt beschrieben",
        "Verhältnis zur eigenen Deutung: „stützt sie“ 0, „widerspricht ihr“ 1, „weder noch“ 0 von 4 abgeglichenen Quellen; ohne Angabe 3.",
    ] {
        assert!(report.methods.contains(part), "{part} fehlt in:\n{}", report.methods);
    }
}

/// Die Sprache gehört der Person, nicht dem Review: Im Log steht die Vorlage immer in der deutschen
/// Fassung, angezeigt wird sie in der Sprache, die gerade gilt.
#[test]
fn language_changes_what_the_app_says_and_never_the_log() {
    use ort_core::i18n;

    // Auf Englisch angelegt: dasselbe Log wie auf Deutsch.
    let t = i18n::with("en", || Team::with_template(Some("jbi_scoping")));
    let logged = t.owner.store().events_of_types(&["WorkflowVersionPublished"]).unwrap();
    let logged = serde_json::to_string(&logged[0].payload).unwrap();
    assert!(logged.contains("Protokoll und Team") && !logged.contains("Protocol and team"), "{logged}");

    let labels = |review: &Review| -> Vec<String> {
        review.detail().unwrap().workflow.stations.iter().map(|s| s.label.clone()).collect()
    };
    let german = labels(&t.owner);
    let english = i18n::with("en", || labels(&t.owner));
    assert_eq!(german[0], "Protokoll und Team");
    assert_eq!(english.len(), german.len());
    // „Charting“ heißt in beiden Sprachen gleich; alles andere ist übersetzt.
    let same: Vec<&String> = german.iter().zip(&english).filter(|(de, en)| de == en).map(|(de, _)| de).collect();
    assert_eq!(same, ["Charting"]);
    let detail = i18n::with("en", || t.owner.detail().unwrap());
    assert_eq!(detail.workflow.terms["records"], "records");

    // Fehlermeldungen, Bericht, Leitlinie und Registrierung folgen der Sprache des Aufrufs.
    let message = |review: &Review| review.draft_registration("lieblingsfarbe", "blau").unwrap_err().to_string();
    let (de, en) = (message(&t.owner), i18n::with("en", || message(&t.owner)));
    assert_ne!(de, en);
    assert!(!en.contains("Feld") && !en.contains('„'), "{en}");

    let report = i18n::with("en", || t.owner.report().unwrap());
    assert!(report.methods.starts_with("# Methods"), "{}", report.methods);
    assert!(report.svg.contains("Identified") && !report.svg.contains("Identifiziert"));
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert!(t.owner.report().unwrap().methods.starts_with("# Methoden"));

    let draft = i18n::with("en", || t.owner.registration_draft().unwrap());
    let stages = draft.items.iter().find(|i| i.item.key == "review_stages").unwrap();
    assert!(stages.suggestion.starts_with(&english[0]), "{}", stages.suggestion);
    assert_eq!(draft.items.len(), t.owner.registration_draft().unwrap().items.len());

    let guideline = |code: &str| i18n::with(code, || ort_core::guidance::guideline("jbi_scoping").unwrap());
    assert_ne!(guideline("en").entries[0].title, guideline("de").entries[0].title);

    // Wer eine Stufe öffnet, bekommt den Namen in der eigenen Sprache vorgeschlagen.
    let name = |code: &str| i18n::with(code, || t.owner.stage_defaults("title_abstract").unwrap().name);
    assert_ne!(name("en"), name("de"));
    assert_eq!(name("de"), "Titel/Abstract");
}

#[test]
fn ai_suggestions_are_noted_stay_blind_and_never_count_as_votes() {
    let t = Team::new();
    t.owner.publish_criteria(&criteria("")).unwrap();
    t.owner.draft_registration("primary_questions", "Welche Formen von Kopfschmerz sind beschrieben?").unwrap();
    let stage = t.open_stage(|_| {}).id;
    for member in [&t.r1, &t.r2] {
        send_package(&t.owner, member);
    }
    let records = order_of(&t.r1, &stage);
    let record = &records[0];
    let title = t.r1.stage_record(&stage, record).unwrap().record.title;
    let ai_events =
        |review: &Review| review.events().unwrap().iter().filter(|e| e.event_type.starts_with("AiSuggestion")).count();

    // Der Prompt entsteht aus den Daten des Reviews: Titel, Fragestellung, Kriterien der Stufe, Eintrag.
    let options = ort_core::ai::Options::default();
    let request = t.r1.ai_request(&stage, record, &options).unwrap();
    let prompt = request.prompt();
    for part in ["Testreview", "Welche Formen von Kopfschmerz", "- E1 Falsche Population", "E1, E2", title.as_str()] {
        assert!(prompt.contains(part), "{part} fehlt in:\n{prompt}");
    }
    assert_eq!(request.prompt_sha256, sha256_hex(prompt.as_bytes()));
    let with_publication = ort_core::ai::Options { publication: true, ..options.clone() };
    assert_ne!(t.r1.ai_request(&stage, record, &with_publication).unwrap().prompt_sha256, request.prompt_sha256);
    let own = ort_core::ai::Options { template: "Kurz: {{record}}\n{{format}}".into(), publication: false };
    let short = t.r1.ai_request(&stage, record, &own).unwrap().prompt();
    assert!(short.starts_with("Kurz: ") && !short.contains("Falsche Population"), "{short}");
    assert_eq!(ai_events(&t.r1), 0, "die Anfrage allein schreibt nichts");

    // Eine unlesbare Antwort wird nicht vermerkt.
    let unreadable = t.r1.record_ai_suggestion(&stage, record, "llama3", &request.prompt_sha256, "Schwer zu sagen.");
    assert!(matches!(unreadable, Err(Error::Invalid(_))));
    assert_eq!(ai_events(&t.r1), 0);

    // Der Vorschlag steht im Log und ist keine Stimme.
    let progress = t.r1.next_record(&stage).unwrap().progress;
    let answer = r#"{"decision": "exclude", "reason": "E1", "rationale": "Es geht um Kinder."}"#;
    let suggestion = t.r1.record_ai_suggestion(&stage, record, "llama3", &request.prompt_sha256, answer).unwrap();
    assert_eq!((suggestion.suggested.as_str(), suggestion.reason.as_deref()), ("exclude", Some("E1")));
    assert_eq!(t.r1.next_record(&stage).unwrap().progress, progress);
    let detail = t.r1.stage_record(&stage, record).unwrap();
    assert_eq!(detail.my_vote, None);
    assert_eq!(detail.my_suggestion, Some(suggestion.clone()));
    assert!(t.r1.my_stage_votes(&stage).unwrap().is_empty());

    // Übernehmen ist ein Vermerk; die Stimme gibt die Person selbst ab.
    let other = Uuid::new_v4();
    assert!(matches!(t.r1.resolve_ai_suggestion(&stage, record, &other, "accepted"), Err(Error::NotFound(_))));
    assert!(matches!(t.r1.resolve_ai_suggestion(&stage, record, &suggestion.id, "vielleicht"), Err(Error::Invalid(_))));
    t.r1.resolve_ai_suggestion(&stage, record, &suggestion.id, "accepted").unwrap();
    assert!(matches!(t.r1.resolve_ai_suggestion(&stage, record, &suggestion.id, "declined"), Err(Error::Conflict(_))));
    t.r1.cast_vote(&stage, record, "exclude", None, &["E1".to_string()], "").unwrap();
    let detail = t.r1.stage_record(&stage, record).unwrap();
    assert_eq!(detail.my_suggestion.unwrap().outcome.as_deref(), Some("accepted"));
    assert_eq!(detail.my_vote.unwrap().decision, "exclude");

    // Ein zweiter Vorschlag zum selben Eintrag ersetzt den ersten in der Ansicht; abgelehnt bleibt er ohne Stimme.
    let second = t.r1.record_ai_suggestion(&stage, &records[1], "llama3", "ab", r#"{"decision": "include"}"#).unwrap();
    t.r1.resolve_ai_suggestion(&stage, &records[1], &second.id, "declined").unwrap();
    assert_eq!(t.r1.stage_record(&stage, &records[1]).unwrap().my_vote, None);
    assert_eq!(ai_events(&t.r1), 4);

    // Wer nur liest, bekommt keinen Vorschlag; ein Eintrag außerhalb der Stufe auch nicht.
    assert!(matches!(t.viewer.ai_request(&stage, record, &options), Err(Error::Forbidden(_))));
    let outside = Uuid::new_v4().to_string();
    assert!(matches!(t.r1.ai_request(&stage, &outside, &options), Err(Error::NotFound(_))));

    // Verblindet: Die Leitung bekommt die Vorschläge mit der Rückmeldung, die zweite Person nicht.
    assert!(send_return(&t.r1, &t.owner).rejected.is_empty());
    assert_eq!(ai_events(&t.owner), 4);
    vote(&t.r2, &stage, record, "include");
    send_return(&t.r2, &t.owner);
    send_package(&t.owner, &t.r2);
    assert_eq!(ai_events(&t.r2), 0);

    // Entblindet: Alle sehen, dass der Stimme ein Vorschlag vorausging.
    t.owner.unblind_stage(&stage).unwrap();
    send_package(&t.owner, &t.r2);
    assert_eq!(ai_events(&t.r2), 4);
    let conflicts = t.r2.conflicts(&stage).unwrap();
    let votes = &conflicts.iter().find(|c| c.record.id.to_string() == *record).unwrap().votes;
    let ai: Vec<(&str, Option<&str>)> = votes.iter().map(|v| (v.name.as_str(), v.ai.as_deref())).collect();
    assert_eq!(ai, [("r1", Some("exclude")), ("r2", None)]);

    // In einer geschlossenen Stufe gibt es keine Vorschläge mehr. Vorher muss der Konflikt geklärt sein.
    assert!(matches!(t.owner.close_stage(&stage), Err(Error::Conflict(_))));
    t.owner.record_consensus(&stage, record, "include", "", None, &[], "").unwrap();
    t.owner.close_stage(&stage).unwrap();
    assert!(matches!(t.owner.ai_request(&stage, record, &options), Err(Error::Conflict(_))));
}

#[test]
fn ai_suggestions_are_measured_against_the_final_decisions() {
    let t = Team::new();
    t.owner.publish_criteria(&criteria("")).unwrap();
    let stage = t.open_stage(|_| {}).id;
    for member in [&t.r1, &t.r2] {
        send_package(&t.owner, member);
    }
    let records = order_of(&t.r1, &stage);
    let suggest = |review: &Review, record: &str, model: &str, decision: &str| {
        let answer = format!(r#"{{"decision": "{decision}"}}"#);
        review.record_ai_suggestion(&stage, record, model, "ab", &answer).unwrap();
    };
    // llama3 (bei r1): richtig ein, falsch aus, richtig aus, einer noch offen. qwen (bei r2): falsch ein.
    suggest(&t.r1, &records[0], "llama3", "include");
    suggest(&t.r1, &records[1], "llama3", "exclude");
    suggest(&t.r1, &records[2], "llama3", "exclude");
    suggest(&t.r1, &records[3], "llama3", "include");
    suggest(&t.r2, &records[2], "qwen", "include");
    for (record, r1, r2) in [(0, "include", "include"), (1, "exclude", "include"), (2, "exclude", "exclude")] {
        vote(&t.r1, &stage, &records[record], r1);
        vote(&t.r2, &stage, &records[record], r2);
    }
    vote(&t.r1, &stage, &records[3], "include");
    send_return(&t.r1, &t.owner);
    send_return(&t.r2, &t.owner);

    // Verblindet gibt es keine Auswertung, auch nicht als Datei.
    assert!(t.owner.report().unwrap().ai_evaluation.is_empty());
    assert!(matches!(t.owner.report_file("ai_evaluation"), Err(Error::Invalid(_))));

    // Entblindet zählt die finale Entscheidung: Der Konflikt um den zweiten Eintrag endet mit Einschluss.
    t.owner.unblind_stage(&stage).unwrap();
    t.owner.record_consensus(&stage, &records[1], "include", "", None, &[], "").unwrap();
    let evaluation = t.owner.report().unwrap().ai_evaluation;
    assert_eq!(evaluation.screening.len(), 2);
    let llama = evaluation.screening.iter().find(|e| e.model == "llama3").unwrap();
    assert_eq!((llama.n_suggestions, llama.n_open, llama.n_rated()), (4, 1, 3));
    assert_eq!((llama.true_include, llama.false_exclude, llama.true_exclude, llama.false_include), (1, 1, 1, 0));
    assert_eq!((llama.sensitivity.k, llama.sensitivity.n), (1, 2));
    assert_eq!(llama.sensitivity.value, Some(0.5));
    assert!(
        llama.sensitivity.low.unwrap() < 0.5 && llama.sensitivity.high.unwrap() > 0.5,
        "auch wenige Fälle mit Intervall"
    );
    assert_eq!((llama.specificity.k, llama.specificity.n), (1, 1));
    assert_eq!((llama.false_exclusions.k, llama.false_exclusions.n), (1, 2));
    assert_eq!((llama.kappa.n_items, llama.kappa.seed), (3, 20_240_101));
    assert!(llama.kappa.value.is_some() && llama.pabak.value.is_some());
    let qwen = evaluation.screening.iter().find(|e| e.model == "qwen").unwrap();
    assert_eq!((qwen.false_include, qwen.sensitivity.n, qwen.sensitivity.value), (1, 0, None));

    let text = t.owner.report_file("methods").unwrap().content;
    for part in [
        "Gemessen an der finalen Entscheidung der Stufe (llama3: 3 Vorschläge mit Einschluss oder Ausschluss auf beiden Seiten, 1 noch ohne finale Entscheidung, 0 sonstige)",
        "die Sensitivität 50,0 % (95-%-KI",
        "1 von 2)",
        "Seed 20240101",
    ] {
        assert!(text.contains(part), "{part} fehlt in:\n{text}");
    }
    let csv = t.owner.report_file("ai_evaluation").unwrap().content;
    assert!(csv.starts_with("kind,station,model,field,measure,value,ci_low,ci_high,k,n\n"), "{csv}");
    assert!(csv.contains(",llama3,,sensitivity,0.5000,") && csv.contains(",qwen,,false_include,1,"), "{csv}");
}

#[test]
fn the_lead_switches_ai_off_and_the_methods_text_names_its_use() {
    let t = Team::new();
    t.owner.publish_criteria(&criteria("")).unwrap();
    let stage = t.open_stage(|_| {}).id;
    for member in [&t.r1, &t.r2] {
        send_package(&t.owner, member);
    }
    let records = order_of(&t.r1, &stage);
    let record = &records[0];
    let options = ort_core::ai::Options::default();
    let methods = |review: &Review| review.report_file("methods").unwrap().content;
    let switches = |review: &Review| review.events().unwrap().iter().filter(|e| e.event_type == "AiPolicySet").count();

    // Ohne Entscheidung der Leitung sind Vorschläge erlaubt. Eine Person holt einen ein und übernimmt ihn.
    assert!(t.owner.detail().unwrap().ai_allowed);
    let answer = r#"{"decision": "exclude", "reason": "E1", "rationale": "Es geht um Kinder."}"#;
    let suggestion = t.r1.record_ai_suggestion(&stage, record, "llama3", "ab", answer).unwrap();
    t.r1.resolve_ai_suggestion(&stage, record, &suggestion.id, "accepted").unwrap();
    t.r1.cast_vote(&stage, record, "exclude", None, &["E1".to_string()], "").unwrap();
    send_return(&t.r1, &t.owner);
    assert!(!methods(&t.owner).contains("KI-Unterstützung"), "verblindet steht nichts im Bericht");

    // Abschalten darf nur die Leitung; dasselbe noch einmal schreibt nichts.
    assert!(matches!(t.r1.set_ai_policy(false), Err(Error::Forbidden(_))));
    t.owner.set_ai_policy(false).unwrap();
    t.owner.set_ai_policy(false).unwrap();
    assert_eq!(switches(&t.owner), 1);
    assert!(!t.owner.detail().unwrap().ai_allowed);
    assert!(matches!(t.owner.ai_request(&stage, record, &options), Err(Error::Forbidden(_))));
    assert!(matches!(t.owner.record_ai_suggestion(&stage, record, "llama3", "ab", answer), Err(Error::Forbidden(_))));

    // Bei der zweiten Person ist die Abschaltung noch nicht angekommen. Ihr Vorschlag wird beim Einlesen
    // nicht abgewiesen, damit ihre Stimmen nicht verloren gehen; der Bericht nennt ihn.
    let late = t.r2.record_ai_suggestion(&stage, record, "qwen", "cd", r#"{"decision": "include"}"#).unwrap();
    t.r2.resolve_ai_suggestion(&stage, record, &late.id, "declined").unwrap();
    vote(&t.r2, &stage, record, "exclude");
    assert!(send_return(&t.r2, &t.owner).rejected.is_empty());

    // Mit dem nächsten Paket gilt die Abschaltung auch dort.
    send_package(&t.owner, &t.r2);
    assert!(!t.r2.detail().unwrap().ai_allowed);
    assert!(matches!(t.r2.ai_request(&stage, record, &options), Err(Error::Forbidden(_))));

    // Entblindet nennt der Methodentext Umfang, Modelle und Ausgang, und was nach dem Abschalten entstand.
    t.owner.unblind_stage(&stage).unwrap();
    let text = methods(&t.owner);
    for part in [
        "KI-Vorschläge hat die Leitung für dieses Review am",
        "1 Eintrag mit Vorschlag einer KI, eingeholt von 2 Personen (Modell: llama3, qwen)",
        "Übernommen: 1, abgelehnt: 1, ohne Vermerk: 0",
        "Sie können die Entscheidungen beeinflusst haben",
        "nachdem die Leitung sie abgeschaltet hatte: 1",
    ] {
        assert!(text.contains(part), "{part} fehlt in:\n{text}");
    }

    // Wieder erlaubt: Vorschläge gehen wieder, der Satz zur Abschaltung entfällt.
    t.owner.set_ai_policy(true).unwrap();
    assert!(t.owner.ai_request(&stage, record, &options).is_ok());
    assert!(!methods(&t.owner).contains("KI-Vorschläge hat die Leitung"));
}

fn highlight(color: &str, note: &str) -> NewHighlight {
    NewHighlight {
        page: 2,
        rects: vec![[1000, 2000, 5000, 150], [1000, 2150, 3000, 150]],
        text: "Erwachsene mit Migräne".into(),
        color: color.into(),
        note: note.into(),
    }
}

#[test]
fn highlights_in_the_fulltext_stay_blind_and_belong_to_their_author() {
    let t = team_with_fulltexts();
    let stage = open(&t, "fulltext", |_| {}).id;
    let record = Uuid::parse_str(&order_of(&t.r1, &stage)[0]).unwrap();

    // Setzen darf, wer Schreibrecht hat, auf einer Seite, in einer der Farben, an einem beschafften Volltext.
    assert!(matches!(t.viewer.add_highlight(&stage, &record, &highlight("yellow", "")), Err(Error::Forbidden(_))));
    assert!(matches!(t.r1.add_highlight(&stage, &record, &highlight("black", "")), Err(Error::Invalid(_))));
    let outside = NewHighlight { rects: vec![[9000, 0, 2000, 100]], ..highlight("yellow", "") };
    assert!(matches!(t.r1.add_highlight(&stage, &record, &outside), Err(Error::Invalid(_))));
    assert!(matches!(t.r1.add_highlight(&stage, &Uuid::new_v4(), &highlight("yellow", "")), Err(Error::NotFound(_))));
    assert!(t.r1.highlights(&record).unwrap().is_empty());

    let mine = t.r1.add_highlight(&stage, &record, &highlight("yellow", "")).unwrap();
    assert_eq!((mine.mine, mine.editable, mine.stale, mine.info.page), (true, true, false, 2));
    let payload = last_payload(&t.r1, "FullTextHighlightAdded");
    assert_eq!(payload["rects"], json!([[1000, 2000, 5000, 150], [1000, 2150, 3000, 150]]));
    assert_eq!(payload["sha256"], t.r1.fulltext_of(&record).unwrap().unwrap().sha256);

    // Farbe und Kommentar lassen sich ändern; es bleibt eine Markierung mit ihrem ersten Zeitpunkt.
    let changed = t.r1.update_highlight(&stage, &record, &mine.id, "green", " Population passt ").unwrap();
    assert_eq!((changed.info.color.as_str(), changed.info.note.as_str()), ("green", "Population passt"));
    let seen = t.r1.highlights(&record).unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!((seen[0].id, &seen[0].info.at, seen[0].name.as_str()), (mine.id, &mine.info.at, "r1"));
    assert_eq!(seen[0].info.text, "Erwachsene mit Migräne");

    // Verblindet: Bei der Leitung liegen beide Ketten, zu sehen ist für jede Person nur die eigene.
    let other =
        t.r2.add_highlight(&stage, &record, &NewHighlight { page: 1, ..highlight("pink", "Design unklar") }).unwrap();
    for reviewer in [&t.r1, &t.r2] {
        assert_eq!(send_return(reviewer, &t.owner).rejected, Vec::<String>::new());
    }
    assert!(t.owner.highlights(&record).unwrap().is_empty());
    send_package(&t.owner, &t.r1);
    assert_eq!(t.r1.highlights(&record).unwrap().len(), 1);
    // Fremde Markierungen ändert und entfernt niemand.
    assert!(matches!(t.r2.remove_highlight(&stage, &record, &mine.id), Err(Error::NotFound(_))));
    assert!(matches!(t.r2.update_highlight(&stage, &record, &mine.id, "blue", ""), Err(Error::NotFound(_))));

    // Entblindet: alle sehen alle, geordnet nach Seite; bearbeiten lässt sich nur die eigene.
    t.owner.unblind_stage(&stage).unwrap();
    send_package(&t.owner, &t.r1);
    let all = t.r1.highlights(&record).unwrap();
    assert_eq!(
        all.iter().map(|h| (h.id, h.mine, h.editable)).collect::<Vec<_>>(),
        [(other.id, false, false), (mine.id, true, true)]
    );
    assert_eq!(all[0].name, "r2");
    assert_eq!(t.viewer.highlights(&record).unwrap().len(), 0, "die Person mit Leserecht hat noch kein Paket");
    send_package(&t.owner, &t.viewer);
    assert!(t.viewer.highlights(&record).unwrap().iter().all(|h| !h.editable));

    // Eine andere Datei zum selben Eintrag: Die Markierungen gelten als veraltet.
    std::fs::write(t.dir.path().join("volltexte/neu.pdf"), "%PDF-1.4 andere Fassung").unwrap();
    t.owner.assign_fulltexts(&[Assign { record_id: record, path: "neu.pdf".into() }]).unwrap();
    assert!(t.owner.highlights(&record).unwrap().iter().all(|h| h.stale));
    let fresh = t.owner.add_highlight(&stage, &record, &highlight("blue", "")).unwrap();
    assert_eq!(
        t.owner.highlights(&record).unwrap().iter().filter(|h| !h.stale).map(|h| h.id).collect::<Vec<_>>(),
        [fresh.id]
    );

    // Entfernen nimmt sie aus der Ansicht; in einer geschlossenen Stufe ändert sich nichts mehr.
    t.r1.remove_highlight(&stage, &record, &mine.id).unwrap();
    assert!(t.r1.highlights(&record).unwrap().iter().all(|h| h.id != mine.id));
    assert_eq!(send_return(&t.r1, &t.owner).rejected, Vec::<String>::new());
    assert!(t.owner.highlights(&record).unwrap().iter().all(|h| h.id != mine.id));
    vote_all(&t, &stage, &["include"; 4], &["include"; 4]);
    t.owner.close_stage(&stage).unwrap();
    assert!(matches!(t.owner.add_highlight(&stage, &record, &highlight("blue", "")), Err(Error::Conflict(_))));
    assert!(matches!(t.owner.remove_highlight(&stage, &record, &fresh.id), Err(Error::Conflict(_))));
    assert!(t.owner.highlights(&record).unwrap().iter().all(|h| !h.editable));
}

#[test]
fn highlights_also_live_in_form_stages() {
    let t = team_before_charting();
    t.owner.publish_form(&charting_form(json!({}))).unwrap();
    let pilot = open(&t, "charting_pilot", |_| {});
    let record = Uuid::parse_str(&sources_of(&t.r1, &pilot.id)[0]).unwrap();
    let mine = t.r1.add_highlight(&pilot.id, &record, &highlight("orange", "Land steht hier")).unwrap();
    // Beim Einlesen gilt die Regel „keine Stimmen in Formular-Stufen“ für Markierungen nicht.
    assert_eq!(send_return(&t.r1, &t.owner).rejected, Vec::<String>::new());
    assert!(t.owner.highlights(&record).unwrap().is_empty(), "die Stufe ist verblindet");
    t.owner.unblind_stage(&pilot.id).unwrap();
    let seen = t.owner.highlights(&record).unwrap();
    assert_eq!(seen.iter().map(|h| (h.id, h.stage_id)).collect::<Vec<_>>(), [(mine.id, pilot.id)]);
    // Die Markierungen aus dem Volltext-Screening und aus der Extraktion stehen nebeneinander.
    assert_eq!(seen[0].stage_name, pilot.name);
}

#[test]
fn ai_extraction_proposes_values_from_the_fulltext_and_the_person_takes_them_over() {
    let t = team_before_charting();
    t.owner.publish_form(&charting_form(json!({}))).unwrap();
    let pilot = open(&t, "charting_pilot", |_| {});
    let methods = |review: &Review| review.report_file("methods").unwrap().content;
    let records = sources_of(&t.r1, &pilot.id);
    let record = &records[0];
    let file = Uuid::parse_str(record).unwrap();
    let pages = vec![
        format!("Methods. We conducted a cohort study in the Czech Republic. {}", "Background text. ".repeat(20)),
        "Results. A total of 120 adults were enrolled.".to_string(),
    ];

    let options = ort_core::ai::Options::default();
    // Eine eigene Vorlage ersetzt den Rahmen; Felder, Volltext und Antwortformat bleiben in jedem Fall.
    let own = ort_core::ai::Options { template: "Extrahiere streng. {{fulltext}}".into(), publication: false };
    let custom = t.r1.ai_extraction_request(&pilot.id, record, &file, &pages, &own).unwrap().request.prompt();
    assert!(custom.starts_with("Extrahiere streng. [Seite 1]") && custom.contains("- country (Land) [Text]"));
    assert!(custom.contains(r#"{"fields": {"<key>""#) && !custom.contains("## Review"));
    // Die Anfrage nennt Formular und Volltext mit Seitenmarken; im Log steht nur die Prüfsumme der Datei.
    let sent = t.r1.ai_extraction_request(&pilot.id, record, &file, &pages, &options).unwrap();
    let prompt = sent.request.prompt();
    for part in [
        "- country (Land) [Text]",
        "- design (Design) [Auswahl, genau ein Wert] Auswahlwerte: „Kohorte“, „RCT“",
        "[Seite 2]\nResults. A total of 120 adults were enrolled.",
        r#"{"fields": {"<key>""#,
    ] {
        assert!(prompt.contains(part), "{part} fehlt in:\n{prompt}");
    }
    assert_eq!(sent.fulltext_sha256, t.r1.fulltext_of(&file).unwrap().unwrap().sha256);
    assert!(!sent.truncated);
    let scan = t.r1.ai_extraction_request(&pilot.id, record, &file, &["  ".to_string()], &options).unwrap_err();
    assert!(scan.to_string().contains("Scan"), "{scan}");
    let other = Uuid::parse_str(&records[1]).unwrap();
    assert!(matches!(t.r1.ai_extraction_request(&pilot.id, record, &other, &pages, &options), Err(Error::NotFound(_))));
    assert!(matches!(
        t.viewer.ai_extraction_request(&pilot.id, record, &file, &pages, &options),
        Err(Error::Forbidden(_))
    ));

    // Die Antwort wird gegen die Felder gelesen: Was nicht passt, steht nicht im Vorschlag.
    let answer = r#"{"fields": {
        "country": {"value": "Tschechien", "quote": "in the Czech Republic", "page": 1},
        "design": {"value": "kohorte", "quote": "a cohort study", "page": 1},
        "n": {"value": 120, "quote": "A total of 120 adults", "page": 2},
        "themes": {"value": ["Prävention"]}
    }}"#;
    assert!(matches!(t.r1.record_ai_extraction(&pilot.id, record, "gpt", &sent, "Nichts."), Err(Error::Invalid(_))));
    let info = t.r1.record_ai_extraction(&pilot.id, record, "gpt", &sent, answer).unwrap();
    assert_eq!(info.fields.keys().collect::<Vec<_>>(), ["country", "design", "n"]);
    assert_eq!((info.fields["design"].value.clone(), info.fields["n"].page), (json!("Kohorte"), Some(2)));

    // Ein Vorschlag ist kein Wert: Das Formular ist noch leer, die Quelle offen.
    let entry = t.r1.form_entry(&pilot.id, record).unwrap();
    assert!(entry.values.is_empty() && entry.ai.allowed);
    assert_eq!(entry.ai.suggestion.as_ref().map(|s| (s.id, s.accepted.clone())), Some((info.id, None)));
    assert_eq!(t.r1.form_stage(&pilot.id).unwrap().rows[0].mine, "open");

    // Übernommen wird je Feld; ein eigener Wert bleibt, wenn sein Feld nicht gewählt ist.
    t.r1.record_form_value(&pilot.id, record, "n", &json!(118)).unwrap();
    let unknown = t.r1.apply_ai_extraction(&pilot.id, record, &info.id, &["themes".to_string()]).unwrap_err();
    assert!(unknown.to_string().contains("keinen Vorschlag"), "{unknown}");
    assert!(matches!(t.r2.apply_ai_extraction(&pilot.id, record, &info.id, &[]), Err(Error::NotFound(_))));
    let chosen = ["country".to_string(), "design".to_string()];
    assert_eq!(t.r1.apply_ai_extraction(&pilot.id, record, &info.id, &chosen).unwrap(), 2);
    let entry = t.r1.form_entry(&pilot.id, record).unwrap();
    assert_eq!(entry.values["country"], json!("Tschechien"));
    assert_eq!((entry.values["design"].clone(), entry.values["n"].clone()), (json!("Kohorte"), json!(118)));
    assert_eq!(entry.ai.suggestion.unwrap().accepted, Some(chosen.to_vec()));
    assert!(matches!(t.r1.apply_ai_extraction(&pilot.id, record, &info.id, &chosen), Err(Error::Conflict(_))));
    // Ein übernommener Wert lässt sich danach ändern; die Auswertung zählt ihn als geändert.
    t.r1.record_form_value(&pilot.id, record, "country", &json!("Slowakei")).unwrap();
    t.r1.complete_form_entry(&pilot.id, record, Some(60)).unwrap();

    // Verblindet reist der Vorschlag nur zur Leitung, wird dort angenommen und bleibt unsichtbar.
    assert_eq!(send_return(&t.r1, &t.owner).rejected, Vec::<String>::new());
    assert!(t.owner.form_entry(&pilot.id, record).unwrap().ai.suggestion.is_none());
    assert!(!methods(&t.owner).contains("KI-Unterstützung: Eine KI schlug"));
    send_package(&t.owner, &t.r2);
    let noted = |review: &Review| {
        review.store().events_of_types(&["AiExtractionReceived", "AiExtractionResolved"]).unwrap().len()
    };
    assert_eq!((noted(&t.owner), noted(&t.r2)), (2, 0));

    // Entblindet nennt der Methodentext die Nutzung.
    t.owner.unblind_stage(&pilot.id).unwrap();
    let text = methods(&t.owner);
    for part in [
        "Eine KI schlug aus dem Volltext Werte für die Felder des Formulars vor (Modell: gpt)",
        "Vorschläge eingeholt: 1, vorgeschlagene Werte: 3, davon übernommen: 2, nach der Übernahme geändert: 1",
        "Die Zahlen je Feld stehen in ki-auswertung.csv",
        "Sie können die eingetragenen Werte beeinflusst haben",
    ] {
        assert!(text.contains(part), "{part} fehlt in:\n{text}");
    }
    // Je Feld: vorgeschlagen, übernommen, danach geändert.
    let evaluation = t.owner.report().unwrap().ai_evaluation;
    let extraction = &evaluation.extraction[0];
    assert_eq!((extraction.model.as_str(), extraction.n_suggestions), ("gpt", 1));
    let counts: Vec<(&str, i64, i64, i64)> =
        extraction.fields.iter().map(|f| (f.key.as_str(), f.proposed, f.accepted, f.changed)).collect();
    assert!(counts.contains(&("country", 1, 1, 1)) && counts.contains(&("design", 1, 1, 0)), "{counts:?}");
    assert_eq!(counts.iter().map(|c| c.1).sum::<i64>(), 3);
    let csv = t.owner.report_file("ai_evaluation").unwrap().content;
    assert!(csv.contains(",gpt,") && csv.contains(",changed,1,"), "{csv}");

    // Abgeschaltet gibt es keinen neuen Vorschlag; in einer Screening-Stufe ohnehin nicht.
    t.owner.set_ai_policy(false).unwrap();
    assert!(matches!(
        t.owner.ai_extraction_request(&pilot.id, record, &file, &pages, &options),
        Err(Error::Forbidden(_))
    ));
    assert!(!t.owner.form_entry(&pilot.id, record).unwrap().ai.allowed);
}

fn titles(review: &Review, stage: &Uuid, change: &dyn Fn(&mut RecordFilter)) -> Vec<String> {
    let mut filter = RecordFilter::default();
    change(&mut filter);
    let list = review.stage_records(stage, &filter).unwrap();
    list.items.iter().map(|i| i.title.split(' ').next().unwrap_or_default().to_string()).collect()
}

#[test]
fn subsets_split_a_stage_and_each_person_gets_only_their_part() {
    let t = Team::new();
    t.owner.publish_criteria(&criteria("")).unwrap();
    let stage = t.open_stage(|_| {}).id;
    let (r1, r2) = (t.r1.me().actor_id, t.r2.me().actor_id);

    // Die Liste lässt sich sortieren; „nächster Eintrag“ folgt derselben Reihenfolge.
    let by = |order: &'static str| titles(&t.owner, &stage, &move |f| f.sort = Some(order.into()));
    assert_eq!(by("title"), ["Deep", "Knowledge", "Large", "Rule-based"]);
    assert_eq!(by("year"), ["Rule-based", "Large", "Deep", "Knowledge"]);
    assert_eq!(by("year_desc"), ["Knowledge", "Deep", "Large", "Rule-based"]);
    assert_eq!(by("author"), ["Large", "Deep", "Rule-based", "Knowledge"]);
    let unknown = RecordFilter { sort: Some("zufall".into()), ..RecordFilter::default() };
    assert!(matches!(t.owner.stage_records(&stage, &unknown), Err(Error::Invalid(_))));
    assert!(t.owner.next_record_in(&stage, "year_desc").unwrap().record.unwrap().title.starts_with("Knowledge"));

    // Nur die Leitung teilt auf; ohne Aufteilung gibt es nichts zu übernehmen.
    assert!(matches!(t.r1.define_subsets(&stage, "title", 2, None), Err(Error::Forbidden(_))));
    assert!(matches!(t.owner.define_subsets(&stage, "title", 1, None), Err(Error::Invalid(_))));
    assert!(matches!(t.owner.define_subsets(&stage, "title", 5, None), Err(Error::Invalid(_))));
    assert!(matches!(t.owner.define_subsets(&stage, "farbe", 2, None), Err(Error::Invalid(_))));
    assert!(matches!(t.owner.claim_subset(&stage, 1, true), Err(Error::Invalid(_))));
    let view = t.owner.define_subsets(&stage, "title", 2, Some(5)).unwrap();
    assert_eq!((view.rule.as_deref(), view.seed, view.capacity), (Some("title"), None, 2), "Seed nur bei Zufall");
    let shape: Vec<(usize, usize, &str, &str)> =
        view.subsets.iter().map(|s| (s.number, s.size, s.first.as_str(), s.last.as_str())).collect();
    assert_eq!(shape[0], (1, 2, "Deep learning for headache class…", "Knowledge graphs in neurology: a…"));
    assert_eq!((shape[1].0, shape[1].1), (2, 2));
    assert_eq!(t.owner.get_stage(&stage).unwrap().subsets, 2);
    // Niemand ist zugeordnet: Niemandem wird etwas vorgelegt.
    assert!(t.owner.next_record(&stage).unwrap().record.is_none());

    // Selbstwahl: r1 und r2 übernehmen denselben Teil, ohne voneinander zu wissen. Beide bleiben.
    for member in [&t.r1, &t.r2] {
        send_package(&t.owner, member);
    }
    let mine = t.r1.claim_subset(&stage, 1, true).unwrap();
    assert!(mine.subsets[0].mine && mine.subsets[0].can_release && !mine.subsets[0].can_claim);
    assert!(matches!(t.r1.claim_subset(&stage, 1, true), Err(Error::Conflict(_))));
    assert!(matches!(t.r1.claim_subset(&stage, 3, true), Err(Error::NotFound(_))));
    assert!(matches!(t.viewer.claim_subset(&stage, 1, true), Err(Error::Forbidden(_))));
    t.r2.claim_subset(&stage, 1, true).unwrap();
    let progress = t.r1.next_record(&stage).unwrap();
    assert_eq!((progress.progress.done, progress.progress.total), (0, 2));
    let offered = progress.record.unwrap().title;
    assert!(offered.starts_with("Deep") || offered.starts_with("Knowledge"), "nur der eigene Teil: {offered}");
    assert_eq!(titles(&t.r1, &stage, &|f| (f.mine, f.sort) = (true, Some("title".into()))), ["Deep", "Knowledge"]);
    assert_eq!(titles(&t.r1, &stage, &|f| f.subset = Some(2)).len(), 2);
    let all = t.r1.stage_records(&stage, &RecordFilter::default()).unwrap();
    assert_eq!((all.subsets, all.my_subsets.clone()), (2, vec![1]));
    for row in &all.items {
        assert_eq!(row.wants_my_vote, row.subset == Some(1), "{}", row.title);
    }
    for reviewer in [&t.r1, &t.r2] {
        assert!(send_return(reviewer, &t.owner).rejected.is_empty());
    }
    let view = t.owner.subsets(&stage).unwrap();
    assert_eq!(view.subsets[0].members.len(), 2);
    assert!(matches!(t.owner.claim_subset(&stage, 1, true), Err(Error::Conflict(_))), "voll besetzt");

    // Wer im Teil gearbeitet hat, gibt ihn nicht mehr ab. Eine Stimme außerhalb bleibt gültig.
    let first = t.r1.next_record(&stage).unwrap().record.unwrap().id.to_string();
    vote(&t.r1, &stage, &first, "include");
    assert!(matches!(t.r1.claim_subset(&stage, 1, false), Err(Error::Conflict(_))));
    t.r2.claim_subset(&stage, 1, false).unwrap();
    let outside = t.r1.stage_records(&stage, &RecordFilter { subset: Some(2), ..RecordFilter::default() }).unwrap();
    vote(&t.r1, &stage, &outside.items[0].id.to_string(), "exclude");
    assert_eq!(t.r1.next_record(&stage).unwrap().progress.total, 3, "zwei Stimmen und ein offener Eintrag im Teil");

    // Die Leitung weist zu; das geht der Selbstwahl vor.
    for reviewer in [&t.r1, &t.r2] {
        send_return(reviewer, &t.owner);
    }
    assert!(matches!(t.r1.assign_subsets(&stage, &[]), Err(Error::Forbidden(_))));
    let viewer = SubsetAssignment { subset: 2, actors: vec![t.viewer.me().actor_id] };
    assert!(matches!(t.owner.assign_subsets(&stage, &[viewer]), Err(Error::Invalid(_))));
    let view = t.owner.assign_subsets(&stage, &[SubsetAssignment { subset: 2, actors: vec![r2] }]).unwrap();
    assert!(view.subsets[1].assigned && !view.subsets[0].assigned);
    assert_eq!(view.subsets[0].members.iter().map(|m| (m.actor_id, m.done)).collect::<Vec<_>>(), [(r1, Some(1))]);
    send_package(&t.owner, &t.r2);
    assert!(matches!(t.r2.claim_subset(&stage, 2, true), Err(Error::Conflict(_))));
    assert_eq!(titles(&t.r2, &stage, &|f| (f.mine, f.sort) = (true, Some("title".into()))), ["Large", "Rule-based"]);
    assert_eq!(t.r2.next_record(&stage).unwrap().progress.total, 2);
    // Verblindet sieht r2 nicht, wie weit r1 ist.
    assert_eq!(t.r2.subsets(&stage).unwrap().subsets[0].members[0].done, None);

    // Reihum verteilen: je Teil so viele Personen, wie die Stufe Stimmen braucht.
    let view = t.owner.distribute_subsets(&stage, &[r1, r2, t.owner.me().actor_id]).unwrap();
    let people: Vec<Vec<Uuid>> = view.subsets.iter().map(|s| s.members.iter().map(|m| m.actor_id).collect()).collect();
    assert_eq!(people, [vec![r1, r2], vec![t.owner.me().actor_id, r1]]);

    // Zufällig mit Seed: Derselbe Seed ergibt dieselbe Aufteilung; die neue beginnt ohne Personen.
    let digest_of = |review: &Review| {
        let file: Value = serde_json::from_str(&review.stage_file(&stage, "json").unwrap()).unwrap();
        file["stage"]["subsets"].clone()
    };
    t.owner.unblind_stage(&stage).unwrap();
    let random = t.owner.define_subsets(&stage, "random", 2, Some(7)).unwrap();
    assert_eq!((random.seed, random.subsets[0].members.len(), random.subsets[0].first.as_str()), (Some(7), 0, ""));
    let first = digest_of(&t.owner);
    assert_eq!((first["rule"].as_str(), first["seed"].as_i64()), (Some("random"), Some(7)));
    t.owner.define_subsets(&stage, "title", 2, None).unwrap();
    t.owner.define_subsets(&stage, "random", 2, Some(7)).unwrap();
    assert_eq!(digest_of(&t.owner)["subsets_sha256"], first["subsets_sha256"]);
    assert!(t.owner.define_subsets(&stage, "random", 2, None).unwrap().seed.is_some(), "ohne Angabe gezogen");
    t.owner.define_subsets(&stage, "random", 2, Some(7)).unwrap();
    t.owner.distribute_subsets(&stage, &[r1, r2]).unwrap();
    // Auf dem Rechner von r1 ergibt sich dieselbe Aufteilung.
    send_package(&t.owner, &t.r1);
    let here: Vec<Option<usize>> =
        t.owner.stage_records(&stage, &RecordFilter::default()).unwrap().items.iter().map(|i| i.subset).collect();
    let there: Vec<Option<usize>> =
        t.r1.stage_records(&stage, &RecordFilter::default()).unwrap().items.iter().map(|i| i.subset).collect();
    assert_eq!(here, there);
    assert_eq!(here.iter().filter(|s| **s == Some(1)).count(), 2);
    let methods = t.owner.report_file("methods").unwrap().content;
    assert!(methods.contains("zufällig in 2 gleich große Teilmengen geteilt"), "{methods}");
    assert!(methods.contains("Seed 7") && methods.contains("bearbeiteten 2 Personen"), "{methods}");
    // Beide stehen in beiden Teilmengen: der Text sagt das statt „nur ihre Teilmengen“.
    assert!(methods.contains("jede war allen Teilmengen zugeordnet"), "{methods}");
    t.owner
        .assign_subsets(
            &stage,
            &[SubsetAssignment { subset: 1, actors: vec![r1] }, SubsetAssignment { subset: 2, actors: vec![r2] }],
        )
        .unwrap();
    let methods = t.owner.report_file("methods").unwrap().content;
    assert!(methods.contains("nur die Einträge ihrer Teilmengen angeboten"), "{methods}");

    // Aufheben: Alles wird wieder allen vorgelegt. Nach dem Schließen ändert sich nichts mehr.
    assert_eq!(t.owner.define_subsets(&stage, "title", 0, None).unwrap().subsets.len(), 0);
    assert_eq!(t.owner.next_record(&stage).unwrap().progress.total, 4);
    assert!(!t.owner.report_file("methods").unwrap().content.contains("Teilmengen"));
    t.owner.define_subsets(&stage, "year", 2, None).unwrap();
    send_package(&t.owner, &t.r2);
    t.r2.claim_subset(&stage, 1, true).unwrap();
    t.owner.close_stage(&stage).unwrap();
    assert!(matches!(t.owner.define_subsets(&stage, "title", 2, None), Err(Error::Conflict(_))));
    // Eine Übernahme nach dem Schließen wird beim Einlesen abgelehnt.
    let report = send_return(&t.r2, &t.owner);
    assert!(report.rejected.iter().any(|r| r.contains("geschlossen")), "{:?}", report.rejected);
}

#[test]
fn subsets_also_split_a_form_stage() {
    let t = team_before_charting();
    t.owner.publish_form(&charting_form(json!({}))).unwrap();
    t.owner.override_gate("charting_pilot", "Formular aus einem früheren Review").unwrap();
    let stage = open(&t, "charting", |_| {}).id;
    let (r1, r2) = (t.r1.me().actor_id, t.r2.me().actor_id);
    let view = t.owner.define_subsets(&stage, "random", 2, Some(11)).unwrap();
    assert_eq!(view.subsets.iter().map(|s| s.size).collect::<Vec<_>>(), [2, 2]);
    let list = [SubsetAssignment { subset: 1, actors: vec![r1] }, SubsetAssignment { subset: 2, actors: vec![r2] }];
    t.owner.assign_subsets(&stage, &list).unwrap();
    for member in [&t.r1, &t.r2] {
        send_package(&t.owner, member);
    }
    let rows = t.r1.form_stage(&stage).unwrap().rows;
    for row in &rows {
        assert_eq!(row.mine == "open", row.subset == Some(1), "{}", row.title);
        assert_eq!(row.mine == "other", row.subset == Some(2), "{}", row.title);
    }
    // „Nächste offene Quelle“ bleibt im eigenen Teil.
    let own: Vec<Uuid> = rows.iter().filter(|r| r.subset == Some(1)).map(|r| r.record_id).collect();
    let foreign = rows.iter().find(|r| r.subset == Some(2)).unwrap().record_id.to_string();
    assert_eq!(t.r1.form_entry(&stage, &own[0].to_string()).unwrap().next_open, Some(own[1]));
    assert_eq!(t.r1.form_entry(&stage, &foreign).unwrap().next_open.map(|id| own.contains(&id)), Some(true));
    chart(&t.r1, &stage, &own[0].to_string(), "Polen", "RCT");
    assert_eq!(t.r1.subsets(&stage).unwrap().subsets[0].members[0].done, Some(1));
    // Wer außerhalb des eigenen Teils extrahiert, darf das; die Quelle zählt dann als eigene.
    chart(&t.r1, &stage, &foreign, "Polen", "RCT");
    assert!(t.r1.form_stage(&stage).unwrap().rows.iter().filter(|r| r.mine == "completed").count() == 2);
    assert!(send_return(&t.r1, &t.owner).rejected.is_empty());
    let methods = t.owner.report_file("methods").unwrap().content;
    assert!(methods.contains("Seed 11"), "{methods}");
}

#[test]
fn lead_renames_the_review_for_everyone() {
    let t = Team::with_template(JBI);
    assert_eq!(t.owner.detail().unwrap().title, "Testreview");
    // Ein leerer Titel und derselbe Titel schreiben nichts.
    let before = t.owner.verify_chain().unwrap().n_events;
    assert!(matches!(t.owner.rename("  "), Err(Error::Invalid(_))));
    t.owner.rename("Testreview").unwrap();
    assert_eq!(t.owner.verify_chain().unwrap().n_events, before);

    t.owner.rename("  Kopfschmerz bei Erwachsenen ").unwrap();
    t.owner.rename("Kopfschmerz: Scoping Review").unwrap();
    assert_eq!(t.owner.detail().unwrap().title, "Kopfschmerz: Scoping Review");
    assert_eq!(t.owner.list_item().unwrap().title, "Kopfschmerz: Scoping Review");
    // Wer mitarbeitet, darf nicht umbenennen und sieht den neuen Titel mit dem nächsten Paket.
    assert!(matches!(t.r1.rename("Mein Titel"), Err(Error::Forbidden(_))));
    assert_eq!(t.r1.detail().unwrap().title, "Testreview");
    assert_eq!(send_package(&t.owner, &t.r1).rejected, Vec::<String>::new());
    assert_eq!(t.r1.detail().unwrap().title, "Kopfschmerz: Scoping Review");
    assert!(t.owner.verify_chain().unwrap().ok && t.r1.verify_chain().unwrap().ok);
}

/// Ein Schlagwort meint Einschluss oder Ausschluss, nie beides: dasselbe Wort nicht und kein Synonym desselben
/// Begriffs. Ein Unterbegriff darf auf der anderen Seite stehen.
#[test]
fn a_keyword_is_never_include_and_exclude() {
    let t = Team::new();
    let (head, migraine) = (Uuid::new_v4(), Uuid::new_v4());
    t.owner
        .change_thesaurus(&json!({"terms": [
            {"id": head.to_string(), "name": "Kopfschmerz", "synonyms": ["headache"]},
            {"id": migraine.to_string(), "name": "Migräne", "broader": [head.to_string()]},
        ]}))
        .unwrap();
    let publish = |include: Value, exclude: Value| {
        let mut data = criteria("");
        data["include_keywords"] = include;
        data["exclude_keywords"] = exclude;
        t.owner.publish_criteria(&data)
    };
    assert!(matches!(publish(json!(["Kopfschmerz"]), json!(["kopfschmerz"])), Err(Error::Invalid(_))));
    assert!(matches!(publish(json!(["Kopfschmerz"]), json!(["Headache"])), Err(Error::Invalid(_))));
    assert!(matches!(publish(json!(["Studie"]), json!(["Studie"])), Err(Error::Invalid(_))));
    let c = publish(json!(["Kopfschmerz"]), json!(["Migräne"])).unwrap();
    assert_eq!(
        (c.include_keywords, c.exclude_keywords),
        (vec!["Kopfschmerz".to_string()], vec!["Migräne".to_string()])
    );
}

/// Das Begriffsverzeichnis: Schlagwörter der Kriterien ziehen Synonyme und Unterbegriffe mit, übrige
/// Begriffe erscheinen neutral; nur die Leitung ändert es, und es kommt per Paket an.
#[test]
fn thesaurus_expands_keywords_and_travels_with_the_package() {
    let t = Team::new();
    t.owner.register_protocol("2026-01-10", "OSF", "osf.io/abc12", "").unwrap();
    let mut data = criteria("");
    data["include_keywords"] = json!(["Kopfschmerz"]);
    data["exclude_keywords"] = json!(["Übersicht"]);
    t.owner.publish_criteria(&data).unwrap();
    let stage = t.open_stage(|_| {}).id;
    let count = |review: &Review| -> Vec<(String, usize)> {
        let list = review.stage_records(&stage, &RecordFilter::default()).unwrap();
        list.keywords.into_iter().map(|k| (k.keyword, k.n)).collect()
    };
    assert_eq!(count(&t.owner), [("Kopfschmerz".to_string(), 0), ("Übersicht".to_string(), 0)]);

    let (head, migraine) = (Uuid::new_v4(), Uuid::new_v4());
    let view = t
        .owner
        .change_thesaurus(&json!({"terms": [
            {"id": head.to_string(), "name": "Kopfschmerz", "synonyms": ["headache"], "definition": "Jeder Kopfschmerz."},
            {"id": migraine.to_string(), "name": "Migräne", "synonyms": "migraine\nMigraine", "broader": [head.to_string()]},
            {"name": "Übersicht", "synonyms": ["review*", "Übersicht"]},
            {"name": "Neurologie", "synonyms": ["neurology"]},
        ]}))
        .unwrap();
    assert_eq!(view.concepts.len(), 4);
    let migraine_view = view.concepts.iter().find(|c| c.id == migraine).unwrap();
    // Doppelte Synonyme und der eigene Name fallen weg.
    assert_eq!(migraine_view.synonyms, ["migraine"]);
    assert_eq!(view.concepts.iter().find(|c| c.id == head).unwrap().narrower, [migraine]);
    assert_eq!((view.keywords[0].terms.as_slice(), view.keywords[0].n_terms), ([head].as_slice(), 2));
    // Die Stufe war schon offen; das Verzeichnis gilt trotzdem im neuesten Stand.
    assert_eq!(count(&t.owner), [("Kopfschmerz".to_string(), 2), ("Übersicht".to_string(), 1)]);
    let filtered = |word: &str| {
        let filter = RecordFilter { keyword: Some(word.into()), ..RecordFilter::default() };
        t.owner.stage_records(&stage, &filter).unwrap().total
    };
    assert_eq!((filtered("kopfschmerz"), filtered("neurology"), filtered("Primary")), (2, 1, 1));

    let titles: BTreeMap<String, String> = t
        .owner
        .stage_records(&stage, &RecordFilter::default())
        .unwrap()
        .items
        .into_iter()
        .map(|i| (i.title, i.id.to_string()))
        .collect();
    let hits = |title: &str| {
        let detail = t.owner.stage_record(&stage, &titles[title]).unwrap();
        let units: Vec<u16> = detail.record.title.encode_utf16().collect();
        detail
            .hits
            .title
            .iter()
            .map(|h| (String::from_utf16_lossy(&units[h.start..h.end]), h.kind, h.term))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        hits("Rule-based triage of migraine patients in primary care"),
        [("migraine".to_string(), "include", Some(migraine))]
    );
    let kg = hits("Knowledge graphs in neurology: a scoping review");
    assert_eq!(
        kg.iter().map(|(text, kind, _)| (text.as_str(), *kind)).collect::<Vec<_>>(),
        [("neurology", "neutral"), ("review", "exclude")]
    );
    // Im Volltext zählt auch ein am Zeilenende getrenntes Wort.
    let page = "Kopf- und head-\nache".to_string();
    let pages = t.owner.find_terms(Some(&stage), &[page], ort_core::thesaurus::Mode::FullText).unwrap();
    assert_eq!(pages[0].iter().map(|h| (h.start, h.end, h.kind)).collect::<Vec<_>>(), [(10, 20, "include")]);

    // Gleiche Namen, Kreise und unbekannte Oberbegriffe weist der Dienst ab; Unverändertes schreibt nichts.
    let events = t.owner.events().unwrap().len();
    let same = json!({"terms": [{"id": head.to_string(), "name": "Kopfschmerz", "synonyms": ["headache"], "definition": "Jeder Kopfschmerz."}]});
    t.owner.change_thesaurus(&same).unwrap();
    assert_eq!(t.owner.events().unwrap().len(), events);
    let twice = t.owner.change_thesaurus(&json!({"terms": [{"name": "kopfschmerz"}]}));
    assert!(matches!(twice, Err(Error::Conflict(_))), "{twice:?}");
    let circle = json!({"terms": [{"id": head.to_string(), "name": "Kopfschmerz", "broader": [migraine.to_string()]}]});
    assert!(matches!(t.owner.change_thesaurus(&circle), Err(Error::Invalid(_))));
    let unknown = json!({"terms": [{"name": "Neu", "broader": [Uuid::new_v4().to_string()]}]});
    assert!(matches!(t.owner.change_thesaurus(&unknown), Err(Error::Invalid(_))));
    // Nur die Leitung ändert; alle im Team lesen. Eine Änderung ist keine Abweichung vom Protokoll.
    assert!(matches!(t.r1.change_thesaurus(&json!({"terms": [{"name": "X"}]})), Err(Error::Forbidden(_))));
    assert!(t.owner.protocol().unwrap().deviations.is_empty());
    send_package(&t.owner, &t.viewer);
    let seen = t.viewer.thesaurus_view().unwrap();
    assert_eq!((seen.concepts.len(), seen.can_edit), (4, false));
    // Der KI-Prompt nennt die Begriffe, die Schlagwörter erreichen, zuerst und mit Definition; eine eigene
    // Vorlage ohne den Platzhalter bleibt, wie sie ist.
    let record = &titles["Rule-based triage of migraine patients in primary care"];
    let prompt = t.owner.ai_request(&stage, record, &ort_core::ai::Options::default()).unwrap().prompt();
    let glossary = prompt.split("## Begriffe\n").nth(1).unwrap();
    assert!(
        glossary.starts_with("- Kopfschmerz (auch: headache): Jeder Kopfschmerz.\n- Migräne (auch: migraine)"),
        "{prompt}"
    );
    let own = ort_core::ai::Options { template: "Kurz: {{record}}\n{{format}}".into(), publication: false };
    assert!(!t.owner.ai_request(&stage, record, &own).unwrap().prompt().contains("Kopfschmerz (auch"));
    // Bericht: Glossar als Datei und ein Absatz im Methodentext; Suche: ein Begriff als ODER-Block.
    let file = t.owner.report_file("glossary").unwrap();
    assert_eq!(file.filename, "glossar.md");
    assert!(
        file.content.contains(
            "## Migräne\n\n_Keine Definition hinterlegt._\n\n- Synonyme: migraine\n- Oberbegriffe: Kopfschmerz"
        ),
        "{}",
        file.content
    );
    assert!(t.owner.report_file("methods").unwrap().content.contains("Begriffsverzeichnis mit 4 Begriffen"));
    assert_eq!(t.owner.term_query(&head, true).unwrap(), "(Kopfschmerz OR headache OR Migräne OR migraine)");
    assert_eq!(t.owner.term_query(&head, false).unwrap(), "(Kopfschmerz OR headache)");
    // Entfernen: der Unterbegriff bleibt und steht dann oben.
    let removed = t.owner.change_thesaurus(&json!({"removed": [head.to_string()], "change_note": "zu breit"})).unwrap();
    assert!(removed.concepts.iter().all(|c| c.broader.is_empty()));
    assert_eq!(count(&t.owner)[0], ("Kopfschmerz".to_string(), 0));
}

/// Bewertungsrunden je Studiendesign laufen nebeneinander, solange sich ihre Quellenarten nicht
/// überschneiden; ohne Wahl der Quellenarten bleibt es bei einer offenen Runde.
#[test]
fn appraisal_rounds_for_other_source_types_run_side_by_side() {
    let t = walk_to("systematic_review", Some("appraisal"));
    let ids: Vec<Uuid> = t.owner.sources().unwrap().sources.iter().map(|s| s.id).collect();
    t.owner.set_source_type(&ids[..2], "rct").unwrap();
    t.owner.set_source_type(&ids[2..], "nrsi").unwrap();
    let starters = t.owner.forms().unwrap().starters;
    let instrument = |key: &str| starters.iter().find(|s| s.key == key).unwrap().clone();
    let rob2 = t.owner.publish_form(&serde_json::to_value(instrument("rob2")).unwrap()).unwrap();
    let robins = t.owner.publish_form(&serde_json::to_value(instrument("robins_i")).unwrap()).unwrap();
    let params = |form: Uuid, types: &[&str]| OpenStage {
        form_id: Some(form),
        source_types: types.iter().map(|t| t.to_string()).collect(),
        ..t.owner.stage_defaults("appraisal").unwrap()
    };
    let first = t.owner.open_stage(&params(rob2.id, &["rct"])).unwrap();
    for overlapping in [params(robins.id, &["rct", "nrsi"]), params(robins.id, &[])] {
        assert!(matches!(t.owner.open_stage(&overlapping), Err(Error::Conflict(_))));
    }
    let second = t.owner.open_stage(&params(robins.id, &["nrsi"])).unwrap();
    assert_eq!((first.n_records, second.n_records), (2, 2));
    assert_eq!(station(&t.owner, "appraisal").rounds.iter().filter(|r| !r.closed).count(), 2);
}

/// Rückzüge (#8): Die Prüfung hält fest, was Crossref zu den eingeschlossenen Quellen führt; über einen
/// Rückzug entscheidet die Leitung mit Begründung, und erst dann ist der Bericht frei.
#[test]
fn retractions_are_checked_and_decided_before_the_report() {
    use ort_core::retractions::{DoiAnswer, Update};
    let t = walk_to(JBI.unwrap(), Some("retractions"));
    assert_eq!((states(&t.owner)["retractions"], states(&t.owner)["report"]), ("open", "locked"));
    let before = t.owner.retractions().unwrap();
    assert!(before.can_check && before.checks.is_empty() && before.n_included > 0);
    assert_eq!(before.unchecked.len() + before.without_doi.len(), before.n_included as usize);
    assert!(t.owner.report().unwrap().methods.contains("steht noch aus"));
    assert!(t.owner.report_file("retractions").is_err());

    // Nur die Leitung fragt ab; ohne Antwort zu jeder DOI gilt nichts als geprüft
    assert!(matches!(t.r1.retraction_request("included").unwrap_err(), Error::Forbidden(_)));
    assert!(t.owner.retraction_request("überall").is_err());
    let request = t.owner.retraction_request("included").unwrap();
    assert_eq!(request.dois.len(), before.unchecked.len());
    assert_eq!(request.n_without_doi as usize, before.without_doi.len());
    let doi = request.dois[0].clone();
    let err = t.owner.record_retraction_check("included", &[]).unwrap_err();
    assert!(err.to_string().contains("unvollständig"), "{err}");

    // Crossref führt zur ersten DOI einen Rückzug und eine Korrektur; doppelte Hinweise zählen einmal
    let update = |kind: &str, n: &str| Update {
        doi: format!("https://doi.org/10.1000/HINWEIS.{n}"),
        kind: kind.into(),
        label: kind.into(),
        source: "retraction-watch".into(),
        date: "2025-03-04".into(),
    };
    let notices = [
        (doi.as_str(), update("retraction", "1")),
        (doi.as_str(), update("retraction", "1")),
        (doi.as_str(), update("correction", "2")),
        (doi.as_str(), Update { date: "bald".into(), ..update("Expression-of-Concern", "3") }),
    ];
    let events = t.owner.events().unwrap().len();
    common::check_retractions(&t.owner, "included", &notices);
    assert_eq!(t.owner.events().unwrap().len(), events + 1);
    let view = t.owner.retractions().unwrap();
    assert_eq!((view.checks.len(), view.rows.len(), view.unchecked.len(), view.open), (1, 3, 0, 2));
    assert_eq!(view.checks[0].n_checked as usize, request.dois.len());
    let kinds: Vec<(&str, bool, &str)> =
        view.rows.iter().map(|r| (r.notice.kind.as_str(), r.serious, r.notice.date.as_str())).collect();
    assert!(kinds.contains(&("retraction", true, "2025-03-04")), "{kinds:?}");
    assert!(kinds.contains(&("expression_of_concern", true, "")), "{kinds:?}");
    assert!(kinds.contains(&("correction", false, "2025-03-04")), "{kinds:?}");
    assert!(view.rows.iter().all(|r| r.included && r.notice.notice_doi.starts_with("10.1000/hinweis.")));
    let check = station(&t.owner, "retractions");
    assert_eq!(check.state, "open");
    assert!(check.checks.iter().any(|c| c.detail == "2 ohne Entscheidung"), "{:?}", check.checks);

    // Entscheidung: nur die Leitung, nur mit Begründung, nur über bekannte Hinweise
    let (record, retraction) = (view.rows[0].notice.record_id, "10.1000/hinweis.1");
    assert!(matches!(t.r1.review_retraction(&record, retraction, "kept", "x").unwrap_err(), Error::Forbidden(_)));
    assert!(t.owner.review_retraction(&record, retraction, "kept", " ").is_err());
    assert!(t.owner.review_retraction(&record, retraction, "egal", "Grund").is_err());
    assert!(matches!(t.owner.review_retraction(&record, "10.1/x", "kept", "Grund").unwrap_err(), Error::NotFound(_)));
    t.owner.review_retraction(&record, retraction, "kept", "Vorläufig").unwrap();
    t.owner.review_retraction(&record, retraction, "set_aside", "Daten nicht nachvollziehbar").unwrap();
    assert_eq!(states(&t.owner)["report"], "locked", "die Expression of Concern ist noch offen");
    t.owner.review_retraction(&record, "10.1000/hinweis.3", "mismatch", "Betrifft einen anderen Artikel").unwrap();
    assert_eq!((states(&t.owner)["retractions"], states(&t.owner)["report"]), ("done", "open"));
    assert_eq!(t.owner.retractions().unwrap().open, 0);

    // Bericht: Methodentext und Tabelle nennen Prüfung, Hinweise und Entscheidung
    let methods = t.owner.report().unwrap().methods;
    assert!(methods.contains("## Rückzüge und Korrekturen"), "{methods}");
    assert!(methods.contains("gegen Crossref abgeglichen"));
    assert!(methods.contains("Rückzug: 1") && methods.contains("Korrektur: 1"), "{methods}");
    assert!(methods.contains("in der Synthese nicht berücksichtigt: Daten nicht nachvollziehbar"), "{methods}");
    assert!(methods.contains("betrifft diese Quelle nicht"));
    assert!(!methods.contains("Vorläufig"), "die spätere Entscheidung gilt");
    let csv = t.owner.report_file("retractions").unwrap();
    assert_eq!(csv.filename, "rueckzuege.csv");
    assert_eq!(csv.content.lines().count(), 4);
    assert!(csv.content.contains("set_aside") && csv.content.contains("10.1000/hinweis.2"));

    // Beim Team kommt alles mit dem Paket an; prüfen und entscheiden kann dort niemand
    send_package(&t.owner, &t.r1);
    let theirs = t.r1.retractions().unwrap();
    assert_eq!((theirs.rows.len(), theirs.open, theirs.can_check), (3, 0, false));

    // Alle Einträge prüfen: erfasst auch, was nicht eingeschlossen ist, und steht für die Importe
    let all = t.owner.retraction_request("all").unwrap();
    assert!(all.dois.len() >= request.dois.len());
    let answers: Vec<DoiAnswer> =
        all.dois.iter().map(|d| DoiAnswer { doi: d.clone(), found: d != &doi, updates: Vec::new() }).collect();
    let second = t.owner.record_retraction_check("all", &answers).unwrap();
    assert_eq!((second.scope.as_str(), second.n_unknown), ("all", 1));
    let view = t.owner.retractions().unwrap();
    assert_eq!((view.checks.len(), view.rows.len()), (2, 3), "ein Hinweis verschwindet nicht wieder");
    assert!(t.owner.report().unwrap().methods.contains("2-mal gegen Crossref abgeglichen"));
    assert_eq!(t.owner.report().unwrap().problems, Vec::<String>::new());
    assert!(t.owner.verify_chain().unwrap().ok);
}

#[test]
fn relevance_ranking_only_orders_learns_blind_from_own_votes_and_is_reported() {
    let t = Team::new();
    t.owner.publish_criteria(&criteria("")).unwrap();
    let stage = t.open_stage(|_| {}).id;
    let by_relevance = RecordFilter { sort: Some("relevance".into()), ..RecordFilter::default() };

    // Aus, solange die Leitung sie nicht einschaltet; nur die Leitung darf das.
    assert!(matches!(t.owner.stage_records(&stage, &by_relevance), Err(Error::Invalid(_))));
    assert_eq!(t.owner.ranking_view(&stage).unwrap().method, None);
    send_package(&t.owner, &t.r1);
    assert!(matches!(t.r1.set_ranking(&stage, "classic", Some(7), None), Err(Error::Forbidden(_))));
    assert!(matches!(t.owner.set_ranking(&stage, "neu", None, None), Err(Error::Invalid(_))));
    t.owner.set_ranking(&stage, "classic", Some(7), None).unwrap();
    let n_events = t.owner.events().unwrap().len();
    t.owner.set_ranking(&stage, "classic", Some(7), None).unwrap();
    assert_eq!(t.owner.events().unwrap().len(), n_events, "unverändert schreibt nichts");
    let view = t.owner.ranking_view(&stage).unwrap();
    assert_eq!((view.method.as_deref(), view.version, view.seed, view.editable), (Some("classic"), 2, 7, true));

    // Vor der ersten Entscheidung sortieren die Schlagwörter; die Liste enthält weiter alle Einträge.
    let all = order_of(&t.owner, &stage);
    let ranked: Vec<String> =
        t.owner.stage_records(&stage, &by_relevance).unwrap().items.iter().map(|i| i.id.to_string()).collect();
    assert_eq!(ranked.len(), all.len());
    let mut sorted = ranked.clone();
    sorted.sort();
    let mut expected = all.clone();
    expected.sort();
    assert_eq!(sorted, expected);
    let next = t.owner.next_record_in(&stage, "relevance").unwrap().record.unwrap();
    assert_eq!(next.id.to_string(), ranked[0]);

    // Lernen: nach einem Ein- und einem Ausschluss rechnet die SVM, immer gleich.
    vote(&t.owner, &stage, &ranked[0], "include");
    vote(&t.owner, &stage, &ranked[1], "exclude");
    let again = |r: &Review| -> Vec<String> {
        r.stage_records(&stage, &by_relevance).unwrap().items.iter().map(|i| i.id.to_string()).collect()
    };
    let mine = again(&t.owner);
    assert_eq!(again(&t.owner), mine);
    assert!(!mine[..2].contains(&ranked[0]), "Entschiedenes steht hinten: {mine:?}");
    let view = t.owner.ranking_view(&stage).unwrap();
    assert_eq!(view.mine.as_ref().map(|s| (s.n_seen, s.n_included)), Some((2, 1)));
    assert!(view.stage.is_none(), "verblindet: kein Test über die Stimmen aller");

    // Verblindet lernt die Leitung nicht aus den Stimmen anderer, die bei ihr eingehen.
    send_package(&t.owner, &t.r1);
    vote(&t.r1, &stage, &all[2], "include");
    vote(&t.r1, &stage, &all[3], "exclude");
    send_return(&t.r1, &t.owner);
    assert_eq!(again(&t.owner), mine);

    // Ausschließen tut die Sortierung nie, und der Methodentext nennt sie.
    assert_eq!(t.owner.my_stage_votes(&stage).unwrap().len(), 2, "keine Stimme dazugekommen");
    let methods = t.owner.report_file("methods").unwrap().content;
    for part in [
        "nach Relevanz sortiert",
        "ELAS u5",
        "Seed 7",
        "nur aus deren eigenen Stimmen",
        "ausgeschlossen hat sie nichts",
    ] {
        assert!(methods.contains(part), "{part} fehlt in:\n{methods}");
    }

    // Ausschalten: danach wieder ein Fehler beim Sortieren.
    t.owner.set_ranking(&stage, "off", None, None).unwrap();
    assert!(matches!(t.owner.stage_records(&stage, &by_relevance), Err(Error::Invalid(_))));
    assert!(t.owner.report_file("methods").unwrap().content.contains("war sie ausgeschaltet"));
}

#[test]
fn stopping_early_is_recorded_reported_and_can_be_withdrawn() {
    let t = Team::new();
    t.owner.publish_criteria(&criteria("")).unwrap();
    let stage = t
        .open_stage(|o| {
            o.blind = false;
            o.min_reviewers = 1;
        })
        .id;
    let all = order_of(&t.owner, &stage);
    assert!(all.len() >= 4, "{all:?}");
    vote(&t.owner, &stage, &all[0], "include");
    vote(&t.owner, &stage, &all[1], "exclude");
    let level = |r: &Review| r.report().unwrap().flow.levels[0].clone();
    assert_eq!((level(&t.owner).open, level(&t.owner).unscreened), (all.len() as i64 - 2, 0));

    // Nur die Leitung, nur mit Begründung.
    send_package(&t.owner, &t.r1);
    assert!(matches!(t.r1.stop_screening(&stage, true, "genug"), Err(Error::Forbidden(_))));
    assert!(matches!(t.owner.stop_screening(&stage, true, "  "), Err(Error::Invalid(_))));
    t.owner.stop_screening(&stage, true, "Stopptest erreicht").unwrap();
    let stop = t.owner.ranking_view(&stage).unwrap().stop.expect("festgehalten");
    assert_eq!((stop.n_seen, stop.n_included, stop.n_total), (2, 1, all.len() as i64));

    // Ohne jede Stimme: nicht gesichtet statt offen; der Bericht geht auf und sagt es.
    let l = level(&t.owner);
    assert_eq!((l.open, l.unscreened, l.included, l.excluded), (0, all.len() as i64 - 2, 1, 1));
    let report = t.owner.report().unwrap();
    assert_eq!(report.problems, Vec::<String>::new());
    assert!(report.svg.contains("nicht gesichtet (Sichtung beendet)"), "{}", report.svg);
    let methods = t.owner.report_file("methods").unwrap().content;
    for part in [
        "beendete die Sichtung",
        "Stopptest erreicht",
        "nicht gesichtet:",
        "endete die Sichtung vor dem letzten Eintrag",
    ] {
        assert!(methods.contains(part), "{part} fehlt in:\n{methods}");
    }

    // Was danach noch entschieden wird, zählt als entschieden; das Ereignis geht durch den Austausch.
    vote(&t.owner, &stage, &all[2], "exclude");
    assert_eq!(level(&t.owner).unscreened, all.len() as i64 - 3);
    send_package(&t.owner, &t.r1);
    assert_eq!(level(&t.r1).unscreened, all.len() as i64 - 3);

    // Zurücknehmen: wieder offen.
    t.owner.stop_screening(&stage, false, "").unwrap();
    assert_eq!((level(&t.owner).open, level(&t.owner).unscreened), (all.len() as i64 - 3, 0));
    assert!(t.owner.ranking_view(&stage).unwrap().stop.is_none());
}

#[test]
fn semantic_ranking_needs_vectors_on_this_computer_and_falls_back_until_then() {
    let dir = std::env::temp_dir().join(format!("ort-embeddings-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    ort_core::embeddings::set_store(dir.join("embeddings.sqlite"));
    let t = Team::new();
    t.owner.publish_criteria(&criteria("")).unwrap();
    let stage = t.open_stage(|_| {}).id;
    let by_relevance = RecordFilter { sort: Some("relevance".into()), ..RecordFilter::default() };
    let order = |r: &Review| -> Vec<String> {
        r.stage_records(&stage, &by_relevance).unwrap().items.iter().map(|i| i.id.to_string()).collect()
    };

    // Ohne Modell geht es nicht; mit Modell steht es im Log, die Vektoren nie.
    assert!(matches!(t.owner.set_ranking(&stage, "semantic", Some(3), None), Err(Error::Invalid(_))));
    t.owner.set_ranking(&stage, "semantic", Some(3), Some("test-embed")).unwrap();
    let view = t.owner.ranking_view(&stage).unwrap();
    assert_eq!((view.method.as_deref(), view.model.as_deref()), (Some("semantic"), Some("test-embed")));
    let total = view.vectors.as_ref().unwrap().total;
    assert_eq!(view.vectors.as_ref().map(|v| v.done), Some(0));

    // Ohne Vektoren sortiert die Liste wie „klassisch“.
    let all = order_of(&t.owner, &stage);
    vote(&t.owner, &stage, &all[0], "include");
    vote(&t.owner, &stage, &all[1], "exclude");
    let classic = order(&t.owner);
    assert_eq!(classic.len(), all.len());

    // Die App holt die Vektoren in Portionen; hier stehen erfundene an ihrer Stelle.
    loop {
        let job = t.owner.ranking_vector_job(&stage).unwrap();
        if job.texts.is_empty() {
            assert_eq!(job.missing, 0);
            break;
        }
        assert_eq!(job.model, "test-embed");
        let items: Vec<(String, Vec<f32>)> = job
            .texts
            .iter()
            .map(|text| {
                let h = sha256_hex(text.as_bytes());
                let v = h.bytes().take(8).map(|b| f32::from(b) / 255.0).collect();
                (ort_core::embeddings::key(text), v)
            })
            .collect();
        ort_core::embeddings::put("test-embed", &items).unwrap();
    }
    let view = t.owner.ranking_view(&stage).unwrap();
    assert_eq!(view.vectors.as_ref().map(|v| (v.done, v.total)), Some((total, total)));
    let semantic = order(&t.owner);
    assert_eq!(semantic.len(), all.len());
    assert_eq!(order(&t.owner), semantic, "gleicher Stand, gleiche Reihenfolge");
    let set = t.owner.events().unwrap().into_iter().rfind(|e| e.event_type == "ScreeningRankingSet").unwrap();
    assert_eq!(set.payload, json!({"method": "semantic", "version": 1, "seed": 3, "model": "test-embed"}));

    // Der Methodentext nennt Verfahren und Modell.
    let methods = t.owner.report_file("methods").unwrap().content;
    for part in ["ELAS h5", "„test-embed“", "eigenen KI-Zugang", "Seed 3"] {
        assert!(methods.contains(part), "{part} fehlt in:\n{methods}");
    }

    // Schaltet die Leitung KI-Funktionen aus, holt niemand mehr Vektoren.
    t.owner.set_ai_policy(false).unwrap();
    assert!(matches!(t.owner.ranking_vector_job(&stage), Err(Error::Conflict(_))));
    assert!(matches!(t.owner.set_ranking(&stage, "semantic", Some(4), Some("test-embed")), Err(Error::Conflict(_))));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn ai_prior_scores_are_logged_once_and_order_the_list_for_everyone() {
    let t = Team::new();
    t.owner.publish_criteria(&criteria("")).unwrap();
    let stage = t.open_stage(|_| {}).id;
    let by_relevance = RecordFilter { sort: Some("relevance".into()), ..RecordFilter::default() };
    let order = |r: &Review| -> Vec<String> {
        r.stage_records(&stage, &by_relevance).unwrap().items.iter().map(|i| i.id.to_string()).collect()
    };
    // Ohne eingeschaltetes Verfahren gibt es nichts zu bewerten.
    assert!(matches!(t.owner.prior_job(&stage, false, &[]), Err(Error::Invalid(_))));
    t.owner.set_ranking(&stage, "prior", Some(5), None).unwrap();
    assert_eq!(t.owner.ranking_view(&stage).unwrap().version, 2);

    // Die App holt Portionen; der Prompt nennt Kriterien und Skala, im Log stehen nur Zahlen.
    let all = order_of(&t.owner, &stage);
    let job = t.owner.prior_job(&stage, false, &[]).unwrap();
    assert_eq!((job.missing, job.total), (all.len(), all.len()));
    assert!(job.requests.len() <= ort_core::prior::PORTION);
    let prompt = job.requests[0].1.prompt();
    assert!(prompt.contains("19 (sicher relevant)") && prompt.contains("## Kriterien"), "{prompt}");
    // Erfunden: Die KI hält den letzten Eintrag der Stufe für den relevantesten.
    let wanted = all.last().unwrap().clone();
    let skip = vec![all[0].clone()];
    let mut seen = 0;
    loop {
        let job = t.owner.prior_job(&stage, false, &skip).unwrap();
        if job.requests.is_empty() {
            assert_eq!(job.missing, 1, "der übersprungene fehlt noch");
            break;
        }
        let scores: Vec<(String, i64)> =
            job.requests.iter().map(|(id, _)| (id.clone(), if *id == wanted { 19 } else { 2 })).collect();
        seen += scores.len();
        t.owner.record_prior(&stage, "test-llm", &job.prompt_sha256, &scores).unwrap();
    }
    assert_eq!(seen, all.len() - 1);
    let view = t.owner.ranking_view(&stage).unwrap();
    assert_eq!(view.scored.as_ref().map(|s| (s.done, s.total)), Some((all.len() - 1, all.len())));
    assert_eq!(order(&t.owner)[0], wanted, "vor dem ersten Einschluss ordnet die Bewertung");

    // Andere bekommen die Bewertungen mit dem Paket; bewerten lassen darf nur die Leitung.
    send_package(&t.owner, &t.r1);
    assert_eq!(order(&t.r1)[0], wanted);
    assert!(matches!(t.r1.prior_job(&stage, false, &[]), Err(Error::Forbidden(_))));
    assert!(matches!(t.r1.record_prior(&stage, "x", "y", &[(wanted.clone(), 3)]), Err(Error::Forbidden(_))));
    assert!(matches!(
        t.owner.record_prior(&stage, "x", "y", &[(Uuid::new_v4().to_string(), 3)]),
        Err(Error::Invalid(_))
    ));

    // Nach Entscheidungen lernt die SVM weiter; der Methodentext nennt Verfahren, Modell und Zahl.
    vote(&t.owner, &stage, &wanted, "include");
    vote(&t.owner, &stage, &all[1], "exclude");
    assert_eq!(order(&t.owner).len(), all.len());
    let methods = t.owner.report_file("methods").unwrap().content;
    for part in
        ["KI-Vorwissen", "test-llm", &format!("{} von {} Einträgen", all.len() - 1, all.len()), "nie als Stimme"]
    {
        assert!(methods.contains(part), "{part} fehlt in:\n{methods}");
    }
    t.owner.set_ai_policy(false).unwrap();
    assert!(matches!(t.owner.prior_job(&stage, false, &[]), Err(Error::Conflict(_))));
}

#[test]
fn an_import_without_source_is_named_by_its_file() {
    let t = Team::new();
    t.owner.import_file("weitere.ris", common::RIS, " ").unwrap();
    let names: Vec<String> = t.owner.import_summary().unwrap().sources.iter().map(|s| s.source.clone()).collect();
    assert_eq!(names, ["Test", "weitere.ris"]);
    let methods = t.owner.report_file("methods").unwrap().content;
    assert!(methods.contains("(Test, weitere.ris)"), "{methods}");
    assert!(methods.contains("Die Suche ist in der App nicht festgehalten"), "{methods}");
    assert!(!methods.contains("Suchanhang"), "{methods}");
}

/// Die Leitung klärt als dritte Person und stimmt selbst nicht ab: Sie nimmt sich beim Öffnen aus. Dann
/// bekommt sie nichts vorgelegt und steht nicht mit offenen Einträgen im Team; ihre Stimme gälte trotzdem.
#[test]
fn the_lead_can_leave_voting_to_others() {
    let t = jbi_team_with_protocol();
    let voters = vec![t.r1.me().actor_id, t.r2.me().actor_id];
    let too_few =
        OpenStage { voters: vec![t.r1.me().actor_id], ..t.owner.stage_defaults("pilot_title_abstract").unwrap() };
    assert!(t.owner.open_stage(&too_few).unwrap_err().to_string().contains("zu wenige Personen (1)"));
    let viewer = OpenStage { voters: vec![t.viewer.me().actor_id, t.r1.me().actor_id], ..too_few.clone() };
    assert!(matches!(t.owner.open_stage(&viewer), Err(Error::Invalid(_))));
    let pilot = open(&t, "pilot_title_abstract", |p| {
        p.voters = voters.clone();
        p.conflict_rule = Some("third_person".into());
    });
    assert!(t.owner.next_record(&pilot.id).unwrap().record.is_none(), "der Leitung wird nichts vorgelegt");
    let progress = t.owner.next_record(&pilot.id).unwrap().progress;
    assert_eq!((progress.done, progress.total), (0, 0));
    assert!(t.r1.next_record(&pilot.id).unwrap().record.is_some());
    vote_all(&t, &pilot.id, &["include"; 4], &["include"; 4]);
    t.owner.unblind_stage(&pilot.id).unwrap();
    let team = t.owner.summary(&pilot.id).unwrap().reviewers.unwrap();
    assert_eq!(team.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["r1", "r2"]);
}

/// Bei „eine Stimme, zweite Person prüft“ verteilen Teilmengen nur die erste Stimme: reihum je eine Person,
/// und den Ausschluss aus der einen Teilmenge prüft die Person der anderen.
#[test]
fn subsets_split_the_first_vote_when_a_second_person_verifies() {
    let t = Team::new();
    let stage = t
        .open_stage(|p| {
            p.decision_rule = Some("single_verified".into());
            p.blind = false;
        })
        .id;
    t.owner.define_subsets(&stage, "position", 2, None).unwrap();
    let view = t.owner.distribute_subsets(&stage, &[t.r1.me().actor_id, t.r2.me().actor_id]).unwrap();
    assert!(view.subsets.iter().all(|s| s.members.len() == 1), "eine Person je Teilmenge");
    send_package(&t.owner, &t.r1);
    send_package(&t.owner, &t.r2);
    let total = t.r1.next_record(&stage).unwrap().progress.total;
    assert!(total < order_of(&t.owner, &stage).len(), "r1 bekommt nur die eigene Teilmenge");
    let record = t.r1.next_record(&stage).unwrap().record.unwrap().id.to_string();
    vote(&t.r1, &stage, &record, "exclude");
    send_return(&t.r1, &t.owner);
    send_package(&t.owner, &t.r2);
    let offered: Vec<String> =
        t.r2.stage_records(&stage, &RecordFilter::default())
            .unwrap()
            .items
            .iter()
            .filter(|i| i.wants_my_vote)
            .map(|i| i.id.to_string())
            .collect();
    assert!(offered.contains(&record), "den Ausschluss aus der anderen Teilmenge prüft r2");
}

/// Wo Ausschlüsse einen Grund brauchen, erweitert die Leitung die Prüfmenge um „alle Ausschlüsse“. Das Ereignis
/// nennt „exclude“ als Auswahl, nicht als Entscheidung: Bei den anderen kommt es an, und was die Leitung danach
/// verwaltet, auch.
#[test]
fn an_extended_verification_set_reaches_everyone_where_reasons_are_required() {
    let t = Team::with_template(Some("free"));
    t.owner.publish_criteria(&criteria("")).unwrap();
    let ids: Vec<Uuid> = t.owner.records(None, false).unwrap().iter().map(|r| r.id).collect();
    let stage = open(&t, "screening", |p| {
        p.decision_rule = Some("single_verified".into());
        p.blind = false;
        p.reason_required = Some(true);
        let records = vec![ids[0].to_string()];
        p.verify = Some(Verify { scope: "list".into(), percent: None, seed: None, records, origin: String::new() });
    });
    for record in order(&t, &stage.id) {
        t.r1.cast_vote(&stage.id, &record, "exclude", Some("E1"), &[], "").unwrap();
    }
    send_return(&t.r1, &t.owner);
    let spec = ExtendSpec { source: "all".into(), decision: Some("exclude".into()), ..Default::default() };
    t.owner.extend_verification(&stage.id, &spec, true).unwrap();
    t.owner.rename("Neuer Titel").unwrap();
    assert_eq!(send_package(&t.owner, &t.r2).rejected, Vec::<String>::new());
    assert_eq!(t.r2.state().unwrap().title, "Neuer Titel");
    assert_eq!(t.r2.stage_detail(&stage.id).unwrap().extensions.len(), 1);
}

/// Bei der Leitung liegen auch in einer verblindeten Stufe die Stimmen der anderen. Was sie selbst noch
/// bewerten soll, hängt trotzdem nur an ihren eigenen: Sonst fehlte in ihrer Liste, was andere einschlossen.
#[test]
fn a_blind_stage_stays_blind_in_the_leads_own_list() {
    let t = Team::with_template(Some("free"));
    let stage = open(&t, "screening", |p| {
        p.decision_rule = Some("liberal".into());
        p.min_reviewers = 2;
        p.blind = true;
    });
    let all = order_of(&t.owner, &stage.id);
    vote(&t.r1, &stage.id, &all[0], "include");
    vote(&t.r1, &stage.id, &all[1], "exclude");
    send_return(&t.r1, &t.owner);
    let todo = RecordFilter { decision: Some("todo".into()), ..Default::default() };
    let list = t.owner.stage_records(&stage.id, &todo).unwrap();
    assert_eq!(list.items.len(), all.len(), "auch der Eintrag, den r1 eingeschlossen hat");
    assert!(list.items.iter().all(|i| i.wants_my_vote));
    let progress = t.owner.next_record(&stage.id).unwrap().progress;
    assert_eq!((progress.done, progress.total), (0, all.len()));
    // Entblindet gilt die Regel wieder mit allen Stimmen: Ein Einschluss genügt.
    t.owner.unblind_stage(&stage.id).unwrap();
    let list = t.owner.stage_records(&stage.id, &todo).unwrap();
    assert_eq!(list.items.len(), all.len() - 1);
}

/// Eine Stufe aus den Einschlüssen einer verblindeten Stufe verriete diese Einschlüsse allen.
#[test]
fn no_stage_is_built_from_a_stage_that_is_still_blind() {
    let t = Team::with_template(Some("free"));
    let first = open(&t, "screening", |p| p.blind = true);
    vote_all(
        &t,
        &first.id,
        &["include", "include", "exclude", "exclude"],
        &["include", "include", "exclude", "exclude"],
    );
    let mut next = t.owner.stage_defaults("screening").unwrap();
    next.name = "Volltext".into();
    next.scope = "from_stage".into();
    next.source_stage = Some(first.id);
    let err = t.owner.open_stage(&next).unwrap_err();
    assert!(matches!(err, Error::Conflict(_)) && err.to_string().contains("verblindet"), "{err}");
    t.owner.unblind_stage(&first.id).unwrap();
    assert_eq!(t.owner.open_stage(&next).unwrap().n_records, 2);
}

/// Die Folgestufe hat ihre Einträge schon, da wird einer in der Stufe davor doch noch ausgeschlossen. Er ist in
/// der Folgestufe geprüft worden und zählt dort zum Eingang; das Diagramm sagt es, und die Rechnung geht auf.
#[test]
fn a_decision_revised_after_the_next_stage_opened_still_adds_up() {
    let t = Team::with_template(Some("free"));
    let first = open(&t, "screening", |p| p.blind = false);
    vote_all(&t, &first.id, &["include"; 4], &["include"; 4]);
    let follow = open(&t, "screening", |p| {
        (p.name, p.scope, p.source_stage) = ("Volltext".into(), "from_stage".into(), Some(first.id));
        p.blind = false;
    });
    assert_eq!(follow.n_records, 4);
    let record = order(&t, &first.id)[0].clone();
    for reviewer in [&t.r1, &t.r2] {
        vote(reviewer, &first.id, &record, "exclude");
        send_return(reviewer, &t.owner);
    }
    let report = t.owner.report().unwrap();
    assert_eq!(report.flow.check(), Vec::<String>::new());
    let (before, after) = (&report.flow.levels[0], &report.flow.levels[1]);
    assert_eq!((before.included, after.input, after.revised, after.assessed), (3, 4, 1, 4));
    assert!(report.svg.contains("davor nachträglich anders entschieden: 1"), "{}", report.svg);
}

/// Von zwei Dubletten bleibt als Vorschlag, wer schon in einer Stufe ist: An ihm hängen die Stimmen.
#[test]
fn the_record_already_in_a_stage_is_the_one_suggested_to_keep() {
    let t = Team::new();
    let first = open(&t, "screening", |_| {});
    let assigned = order_of(&t.owner, &first.id);
    t.owner.import_file("embase.ris", SECOND_SOURCE, "Embase").unwrap();
    let list = t.owner.duplicate_candidates().unwrap();
    let mut seen = 0;
    for pair in &list.pairs {
        let (a, b) = (assigned.contains(&pair.a.id.to_string()), assigned.contains(&pair.b.id.to_string()));
        if a != b {
            seen += 1;
            assert_eq!(pair.keep, if a { pair.a.id } else { pair.b.id });
        }
    }
    assert!(seen > 0);
}

/// Crossref nennt denselben Hinweis erst als Korrektur, dann als Rückzug: Es gilt der Rückzug, und er braucht
/// eine Entscheidung. Auch eine spätere Prüfung macht aus der bekannten Korrektur den Rückzug.
#[test]
fn of_two_kinds_for_one_notice_the_more_serious_counts() {
    use ort_core::retractions::Update;
    let t = walk_to(JBI.unwrap(), Some("retractions"));
    let dois = t.owner.retraction_request("included").unwrap().dois;
    let update = |kind: &str, n: &str| Update {
        doi: format!("10.1000/hinweis.{n}"),
        kind: kind.into(),
        label: kind.into(),
        source: "retraction-watch".into(),
        date: "2025-03-04".into(),
    };
    let both = [(dois[0].as_str(), update("correction", "1")), (dois[0].as_str(), update("retraction", "1"))];
    common::check_retractions(&t.owner, "included", &both);
    let view = t.owner.retractions().unwrap();
    assert_eq!((view.rows.len(), view.rows[0].notice.kind.as_str(), view.open), (1, "retraction", 1));
    let first = [(dois[1].as_str(), update("correction", "2"))];
    common::check_retractions(&t.owner, "included", &first);
    assert_eq!(t.owner.retractions().unwrap().open, 1);
    let later = [(dois[1].as_str(), update("retraction", "2"))];
    common::check_retractions(&t.owner, "included", &later);
    assert_eq!(t.owner.retractions().unwrap().open, 2);
}

/// Erst nach dem Screening als Dublette erkannt, und die Leitung behält den Eintrag, der in keiner Stufe war:
/// Der Einschluss geht nicht verloren, sondern gilt für ihn, in der Folgestufe wie im Bericht (#12).
#[test]
fn an_include_passes_to_the_record_kept_when_the_duplicate_is_found_later() {
    let t = Team::with_template(Some("free"));
    let first = open(&t, "screening", |p| p.blind = false);
    let assigned = order_of(&t.owner, &first.id);
    vote_all(&t, &first.id, &["include"; 4], &["include"; 4]);
    t.owner.import_file("embase.ris", SECOND_SOURCE, "Embase").unwrap();
    let list = t.owner.duplicate_candidates().unwrap();
    let pair = list
        .pairs
        .iter()
        .find(|p| assigned.contains(&p.a.id.to_string()) != assigned.contains(&p.b.id.to_string()))
        .expect("ein Paar aus einem geprüften und einem neuen Eintrag");
    let (screened, newer) =
        if assigned.contains(&pair.a.id.to_string()) { (pair.a.id, pair.b.id) } else { (pair.b.id, pair.a.id) };
    let keep_newer = PairDecision { a: pair.a.id, b: pair.b.id, decision: "duplicate".into(), keep: Some(newer) };
    t.owner.resolve_duplicates(&[keep_newer]).unwrap();

    let follow = open(&t, "screening", |p| {
        (p.name, p.scope, p.source_stage) = ("Volltext".into(), "from_stage".into(), Some(first.id));
        p.blind = false;
    });
    let records = order_of(&t.owner, &follow.id);
    assert_eq!(records.len(), 4);
    assert!(records.contains(&newer.to_string()) && !records.contains(&screened.to_string()));

    let report = t.owner.report().unwrap();
    assert_eq!(report.flow.check(), Vec::<String>::new());
    let level = &report.flow.levels[0];
    assert_eq!((level.assessed, level.included), (4, 4));
    assert_eq!(report.flow.levels[1].input, 4);
}
