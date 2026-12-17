//! Austausch zwischen Personen über Dateien.
//!
//! - **Identitätsdatei** (`.ortid`): ID, Anzeigename und öffentlicher Schlüssel einer Person.
//! - **Paket** (`.ortpkg`, vom Owner oder Admin an eine Person): Records, Importe, Zuweisungen und
//!   die Ereignisse, die diese Person sehen darf. In einer verblindeten Stufe fehlen die Voten und
//!   Markierungen aller anderen Personen vollständig. Die Verblindung hängt also nicht an der
//!   Oberfläche: Was nicht in der Datei steht, kann niemand sehen.
//! - **Rückmeldung** (`.ortvotes`, von einer Person zurück): die eigenen, signierten Ereignisse.
//!
//! Beim Einlesen ([`merge`]) wird alles geprüft: Prüfsumme und Signatur jedes Ereignisses,
//! lückenlose Ketten, Rolle der Person, Stufe offen, Prüfsummen über Records und Zuweisungen.
//! Ist eine Prüfsumme oder Signatur falsch, wird die ganze Datei abgewiesen. Fachlich
//! unzulässige Ereignisse (z. B. Voten nach Abschluss) werden einzeln abgewiesen, mit Grund.
//!
//! Rechte gelten an der Stelle des Ereignisses im Log ([`Membership`]): Wer später herabgestuft wurde, hat seine
//! früheren Ereignisse zu Recht geschrieben. Grenze: Die Stelle bestimmt die Zeit, die das Ereignis selbst
//! nennt; sie darf nur nicht hinter die eigene Kette zurück und nicht weit in die Zukunft.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use ed25519_dalek::VerifyingKey;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::catalog::{self, is_blindable, StageRule, Writer};
use crate::criteria::{check_reasons, Criteria};
use crate::error::{conflict, forbidden, integrity, invalid, not_found, Error, Result};
use crate::event::{
    now_timestamp, parse_public_key, parse_timestamp, stream_for, timestamp_text, Event, Identity, PublicIdentity,
    MAIN_STREAM,
};
use crate::forms::{check_value, normal, Forms};
use crate::projection::{string_list, Membership, ReviewState, StageState};
use crate::search::Searches;
use crate::service::{require, stage_criteria, Review, MANAGE_ROLES, ROLES, WRITE_ROLES};
use crate::store::{AssignmentRow, BatchRow, Head, RecordRow, Store};
use crate::tr;

/// So weit darf die Zeit eines fremden Ereignisses der eigenen Uhr voraus sein. Ein Ereignis aus der Zukunft
/// gewänne sonst jedes „das letzte gilt“ auf Dauer.
pub const FUTURE_HOURS: i64 = 24;

pub const BUNDLE_FORMAT: &str = "ort-bundle";
pub const IDENTITY_FORMAT: &str = "ort-identity";
/// Version 2: Ereignisse werden gegen das Register geprüft, neue Typen kommen dazu. Eine ältere App
/// weist solche Dateien mit einer klaren Meldung ab, statt einzelne Ereignisse zu verwerfen.
pub const FORMAT_VERSION: u32 = 2;
/// Die Identitätsdatei ist unverändert und bleibt für ältere Apps lesbar.
pub const IDENTITY_VERSION: u32 = 1;

/// Woran sich zeigt, ob eine ältere App-Version noch liest, was diese schreibt: der letzte Schritt des
/// Tabellenschemas der Review-Dateien, die Version der Austauschdateien und die Zahl der Ereignistypen (ein
/// unbekannter Typ wird beim Einlesen abgewiesen). Eine veröffentlichte Version nennt diese Zahlen in ihrem
/// `latest.json` (`ort-verify --compatibility`), und die App warnt vor einem Update, bei dem eine davon steigt.
pub fn compatibility() -> serde_json::Value {
    serde_json::json!({
        "schema_step": crate::store::SCHEMA_STEP,
        "bundle_format": FORMAT_VERSION,
        "event_types": catalog::CATALOG.len(),
    })
}

/// Ob eine Version mit den Zahlen `other` etwas schreibt, das diese Version nicht mehr liest.
pub fn writes_what_we_cannot_read(other: &serde_json::Value) -> bool {
    let own = compatibility();
    ["schema_step", "bundle_format", "event_types"].iter().any(|key| other[key].as_u64() > own[key].as_u64())
}

// ---------------------------------------------------------------- Identität

#[derive(Serialize, Deserialize)]
struct IdentityFile {
    format: String,
    version: u32,
    #[serde(flatten)]
    person: PublicIdentity,
}

pub fn identity_file(person: &PublicIdentity) -> Result<String> {
    Ok(serde_json::to_string_pretty(&IdentityFile {
        format: IDENTITY_FORMAT.into(),
        version: IDENTITY_VERSION,
        person: person.clone(),
    })?)
}

pub fn read_identity_file(text: &str) -> Result<PublicIdentity> {
    let file: IdentityFile =
        serde_json::from_str(text).map_err(|_| invalid(tr!("Das ist keine Identitätsdatei von Lamella.")))?;
    if file.format != IDENTITY_FORMAT {
        return Err(invalid(tr!("Das ist keine Identitätsdatei von Lamella.")));
    }
    if file.version > IDENTITY_VERSION {
        return Err(invalid(tr!("Die Identitätsdatei stammt aus einer neueren Version der App.")));
    }
    parse_public_key(&file.person.public_key)?;
    Ok(file.person)
}

// ---------------------------------------------------------------- Pakete und Rückmeldungen

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BundleKind {
    Package,
    Return,
    /// Reproduktionspaket zum Veröffentlichen, siehe [`crate::publication`]. Geht in kein Review ein.
    Publication,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PersonRow {
    pub actor_id: Uuid,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bundle {
    pub format: String,
    pub version: u32,
    pub kind: BundleKind,
    pub review_id: Uuid,
    pub title: String,
    pub created_at: String,
    pub created_by: Uuid,
    pub recipient: Option<Uuid>,
    pub people: Vec<PersonRow>,
    pub batches: Vec<BatchRow>,
    pub records: Vec<RecordRow>,
    pub assignments: Vec<AssignmentRow>,
    pub events: Vec<Event>,
}

impl Bundle {
    pub fn to_json(&self) -> Result<String> {
        Ok(serde_json::to_string(self)?)
    }

    pub fn from_json(text: &str) -> Result<Bundle> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|_| invalid(tr!("Die Datei ist kein Paket und keine Rückmeldung.")))?;
        if value.get("format").and_then(|f| f.as_str()) != Some(BUNDLE_FORMAT) {
            return Err(invalid(tr!("Die Datei ist kein Paket und keine Rückmeldung von Lamella.")));
        }
        if value.get("version").and_then(|v| v.as_u64()).unwrap_or(0) > FORMAT_VERSION as u64 {
            return Err(invalid(tr!("Diese Datei stammt aus einer neueren Version der App.")));
        }
        serde_json::from_value(value).map_err(|e| integrity(tr!("Die Datei ist beschädigt: {}", e)))
    }
}

fn people_rows(review: &Review, state: &ReviewState, only: Option<&Uuid>) -> Result<Vec<PersonRow>> {
    let mut out = Vec::new();
    for actor in state.members.keys() {
        if only.is_none_or(|o| o == actor) {
            if let Some(name) = review.store.person_name(actor)? {
                out.push(PersonRow { actor_id: *actor, name });
            }
        }
    }
    Ok(out)
}

/// Paket für eine Person. Bei verblindeten Stufen enthält es nur deren eigene Voten.
pub fn export_package(review: &Review, recipient: &Uuid) -> Result<Bundle> {
    let state = review.state()?;
    require(&state, &review.me.actor_id, &MANAGE_ROLES)?;
    if !state.members.contains_key(recipient) {
        return Err(not_found(tr!("Diese Person ist kein Mitglied des Reviews.")));
    }
    let events = review.store.events()?;
    let mut blinded = BTreeSet::new();
    for stage_id in &state.stage_ids {
        if StageState::build(stage_id, &events).is_some_and(|s| s.blind_active()) {
            blinded.insert(*stage_id);
        }
    }
    let visible: Vec<Event> = events
        .into_iter()
        .filter(|e| {
            let hidden = is_blindable(&e.event_type)
                && e.stage_instance_id.is_some_and(|s| blinded.contains(&s))
                && e.actor_id != *recipient;
            !hidden
        })
        .collect();
    let mut records = review.store.records_where("ORDER BY id", &[])?;
    // Originale vor Dubletten, damit die Verweise beim Einlesen schon existieren.
    records.sort_by_key(|r| r.duplicate_of.is_some());
    Ok(Bundle {
        format: BUNDLE_FORMAT.into(),
        version: FORMAT_VERSION,
        kind: BundleKind::Package,
        review_id: review.id()?,
        title: state.title.clone(),
        created_at: now_timestamp(),
        created_by: review.me.actor_id,
        recipient: Some(*recipient),
        people: people_rows(review, &state, None)?,
        batches: review.store.batches()?.into_iter().filter(|b| b.status == "done").collect(),
        records,
        assignments: review.store.assignments(None)?,
        events: visible,
    })
}

/// Rückmeldung: alle eigenen Ereignisse. Doppelt eingelesen ändert sie nichts.
pub fn export_return(review: &Review) -> Result<Bundle> {
    let state = review.state()?;
    require(&state, &review.me.actor_id, &ROLES)?;
    let me = review.me.actor_id;
    let events: Vec<Event> = review.store.events()?.into_iter().filter(|e| e.actor_id == me).collect();
    Ok(Bundle {
        format: BUNDLE_FORMAT.into(),
        version: FORMAT_VERSION,
        kind: BundleKind::Return,
        review_id: review.id()?,
        title: state.title.clone(),
        created_at: now_timestamp(),
        created_by: me,
        recipient: None,
        people: people_rows(review, &state, Some(&me))?,
        batches: Vec::new(),
        records: Vec::new(),
        assignments: Vec::new(),
        events,
    })
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct MergeReport {
    pub accepted: usize,
    pub already_known: usize,
    pub rejected: Vec<String>,
    /// Ereignisse, die hinter einer Abweisung in derselben Kette lagen und deshalb nicht geprüft wurden.
    pub skipped: usize,
    pub records_added: usize,
    /// Nur beim Einlesen eines Pakets: eigene Stimmen und Werte in einer Stufe, die die Leitung schon
    /// geschlossen hatte, ohne sie zu kennen. Sie zählen nicht; die Leitung hat sie abgewiesen oder wird es tun.
    pub late: Vec<LateWork>,
}

/// Eigene Arbeit in einer Stufe, die geschlossen wurde, bevor sie bei der Leitung ankam.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LateWork {
    pub stage_id: Uuid,
    pub stage: String,
    /// Einträge oder Quellen, zu denen eigene Ereignisse fehlen.
    pub n_records: usize,
}

/// Legt aus einem Paket ein neues Review an (erstes Einlesen bei einer Person).
pub fn create_from_package(path: &Path, me: Identity, bundle: &Bundle) -> Result<(Review, MergeReport)> {
    if bundle.kind == BundleKind::Publication {
        return Err(invalid(tr!(
            "Ein Reproduktionspaket lässt sich nicht einlesen. Es wird mit dem Prüfwerkzeug geprüft."
        )));
    }
    if bundle.kind != BundleKind::Package {
        return Err(invalid(tr!(
            "Ein neues Review lässt sich nur aus einem Paket anlegen, nicht aus einer Rückmeldung."
        )));
    }
    if path.exists() {
        return Err(conflict(tr!("Dieses Review gibt es auf diesem Rechner schon.")));
    }
    let result = (|| {
        let store = Store::open(path)?;
        store.set_meta("review_id", &bundle.review_id.to_string())?;
        let review = Review { store, me };
        let report = merge_any(&review, bundle)?;
        if review.state()?.role_of(&review.me.actor_id).is_none() {
            return Err(forbidden(tr!("Du bist in diesem Paket nicht als Mitglied eingetragen.")));
        }
        Ok((review, report))
    })();
    if result.is_err() {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }
    result
}

/// Mitglieder, ihre Rollen im Lauf der Zeit und ihre Schlüssel aus lokalem und eingehendem Log
/// ([`Membership`]). Das eigene `ReviewCreated` ist der Anker: Ein zweites in einer Datei zählt nie. Ohne
/// eigenes (erstes Einlesen, Prüfwerkzeug) muss die Datei genau eines enthalten.
fn membership(local: &[Event], all: &[&Event]) -> Result<(Membership, HashMap<Uuid, VerifyingKey>)> {
    let anchor = local.iter().find(|e| e.event_type == "ReviewCreated").map(|e| e.event_id);
    let membership = Membership::build(all.iter().copied(), anchor.as_ref());
    if anchor.is_none() && membership.creations > 1 {
        return Err(integrity(tr!("Die Datei enthält mehr als ein Ereignis, das das Review anlegt.")));
    }
    if membership.creations > 0 && membership.creator.is_none() {
        return Err(integrity(tr!("Das Ereignis ReviewCreated ist ungültig.")));
    }
    let mut keys = HashMap::new();
    for member in membership.members.values() {
        keys.insert(member.actor_id, parse_public_key(&member.public_key)?);
    }
    Ok((membership, keys))
}

/// Liest ein Paket oder eine Rückmeldung in ein bestehendes Review ein.
pub fn merge(review: &Review, bundle: &Bundle) -> Result<MergeReport> {
    if bundle.kind == BundleKind::Publication {
        return Err(invalid(tr!(
            "Ein Reproduktionspaket lässt sich nicht einlesen. Es wird mit dem Prüfwerkzeug geprüft."
        )));
    }
    merge_any(review, bundle)
}

/// Wie [`merge`], auch für ein Reproduktionspaket: Dessen Einträge tragen kein Abstract, ihre
/// Prüfsumme je Import lässt sich deshalb nicht nachrechnen. [`crate::publication::verify`] prüft
/// sie gegen die Bestätigung der Leitung.
pub(crate) fn merge_any(review: &Review, bundle: &Bundle) -> Result<MergeReport> {
    let store = &review.store;
    let review_id = store.review_id()?;
    if bundle.review_id != review_id {
        return Err(invalid(tr!("Die Datei gehört zu einem anderen Review.")));
    }
    if bundle.kind == BundleKind::Package && bundle.recipient.is_some_and(|r| r != review.me.actor_id) {
        return Err(forbidden(tr!("Dieses Paket ist für eine andere Person bestimmt.")));
    }

    // 1. Prüfsummen aller Ereignisse
    for e in &bundle.events {
        if e.review_id != review_id {
            return Err(integrity(tr!("Die Datei enthält Ereignisse eines anderen Reviews.")));
        }
        if e.compute_hash()? != e.hash {
            return Err(integrity(tr!(
                "Die Datei ist beschädigt oder wurde verändert: Prüfsumme von Ereignis {} ({}) stimmt nicht.",
                e.event_id,
                e.event_type
            )));
        }
    }

    // 2. Schlüssel und Rollen aus lokalem und eingehendem Log
    let local = store.events()?;
    let all: Vec<&Event> = local.iter().chain(bundle.events.iter()).collect();
    let (membership, keys) = membership(&local, &all)?;

    // 3. Signaturen
    for e in &bundle.events {
        let key = keys.get(&e.actor_id).ok_or_else(|| {
            forbidden(tr!(
                "Die Datei enthält Ereignisse einer Person, die in diesem Review nicht Mitglied ist ({}).",
                &e.actor_id.to_string()[..8]
            ))
        })?;
        e.verify(key)?;
    }

    // Stand vor dem Einlesen und Stufen nach dem Einlesen
    let local_state = ReviewState::build(&local);
    let closed_before: BTreeSet<Uuid> = local_state
        .stage_ids
        .iter()
        .filter(|id| StageState::build(id, &local).is_some_and(|s| s.closed))
        .copied()
        .collect();
    let all_owned: Vec<Event> = all.iter().map(|e| (*e).clone()).collect();
    let merged_state = ReviewState::build(&all_owned);
    let merged_stages: Vec<StageState> =
        merged_state.stage_ids.iter().filter_map(|id| StageState::build(id, &all_owned)).collect();
    let context = MergeContext {
        membership: &membership,
        has_created: local.iter().any(|e| e.event_type == "ReviewCreated"),
        known_stages: merged_state.stage_ids.iter().copied().collect(),
        closed_before,
        blind_after: merged_stages.iter().filter(|s| s.blind_active()).map(|s| s.config.id).collect(),
        // Bei Dritt-Entscheid: wer zu welchem Eintrag selbst abgestimmt hat
        own_votes: merged_stages
            .iter()
            .filter(|s| s.config.conflict_rule == "third_person")
            .flat_map(|s| s.votes.keys().map(|(record, actor)| (s.config.id, record.clone(), *actor)))
            .collect(),
        reason_rules: merged_stages
            .iter()
            .filter(|s| s.config.reason_required)
            .map(|s| (s.config.id, stage_criteria(&merged_state, s)))
            .collect(),
        searches: Searches::build(&all_owned).known(),
        form_stages: merged_stages.iter().filter_map(|s| s.config.form_id.map(|form| (s.config.id, form))).collect(),
        forms: Forms::build(&all_owned),
    };

    let mut report = MergeReport::default();
    let latest = timestamp_text(time::OffsetDateTime::now_utc() + time::Duration::hours(FUTURE_HOURS));
    let tx = store.conn().unchecked_transaction()?;

    // 4. Ketten einzeln, Verwaltung zuerst
    let mut chains: BTreeMap<(bool, Uuid, String), Vec<&Event>> = BTreeMap::new();
    for e in &bundle.events {
        chains.entry((e.stream != MAIN_STREAM, e.actor_id, e.stream.clone())).or_default().push(e);
    }
    for ((_, actor, stream), mut chain) in chains {
        chain.sort_by_key(|e| e.seq);
        let who = store.person_name(&actor).ok().flatten().unwrap_or_else(|| {
            bundle
                .people
                .iter()
                .find(|p| p.actor_id == actor)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| actor.to_string()[..8].to_string())
        });
        let mut head: Option<Head> = store.head(&actor, &stream)?;
        let mut last_at: Option<String> = match &head {
            Some(h) => store.event_at(&actor, &stream, h.seq)?.map(|e| e.occurred_at),
            None => None,
        };
        let mut stopped = false;
        let mut skipped = 0;
        for e in chain {
            if stopped {
                skipped += 1;
                continue;
            }
            if let Some(existing) = store.event_by_id(&e.event_id)? {
                if existing.hash != e.hash {
                    return Err(integrity(tr!(
                        "Ereignis {} liegt hier schon in einer anderen Fassung vor.",
                        e.event_id
                    )));
                }
                report.already_known += 1;
                continue;
            }
            let reject = |reason: String, report: &mut MergeReport| {
                report.rejected.push(tr!("{}, {} Nr. {}: {}", who, catalog::label(&e.event_type), e.seq, reason));
            };
            if store.event_at(&actor, &stream, e.seq)?.is_some() {
                reject(tr!("An dieser Stelle der Kette steht hier schon ein anderes Ereignis. Die Kette wurde auf zwei Rechnern getrennt fortgeschrieben."), &mut report);
                stopped = true;
                continue;
            }
            let expected = head.as_ref().map_or(1, |h| h.seq + 1);
            if e.seq != expected || e.prev_hash != head.as_ref().map(|h| h.hash.clone()) {
                reject(
                    tr!(
                        "Lücke in der Kette (erwartet Nr. {}). Bitte eine vollständige Rückmeldung anfordern.",
                        expected
                    ),
                    &mut report,
                );
                stopped = true;
                continue;
            }
            // Die Zeit ordnet Ereignisse über Personen hinweg; sie kommt vom Rechner, der das Ereignis schrieb.
            let time = if parse_timestamp(&e.occurred_at).is_none() {
                Err(tr!("Die Zeitangabe hat nicht die Schreibweise des Logs."))
            } else if last_at.as_ref().is_some_and(|last| e.occurred_at < *last) {
                Err(tr!("Die Zeitangabe liegt vor dem vorigen Ereignis derselben Kette."))
            } else if e.occurred_at > latest {
                Err(tr!("Die Zeitangabe liegt in der Zukunft. Geht die Uhr des anderen Rechners falsch? Nach dem Stellen der Uhr lässt sich die Datei später noch einmal einlesen."))
            } else {
                Ok(())
            };
            if let Err(reason) = time.and_then(|()| authorize(e, &context)) {
                reject(reason, &mut report);
                stopped = true;
                continue;
            }
            store.insert(e)?;
            last_at = Some(e.occurred_at.clone());
            head = Some(Head { seq: e.seq, hash: e.hash.clone() });
            report.accepted += 1;
        }
        if skipped > 0 {
            report.skipped += skipped;
            if let Some(last) = report.rejected.last_mut() {
                let note = match skipped {
                    1 => tr!("1 weiteres Ereignis dieser Kette wurde deshalb nicht übernommen."),
                    n => tr!("{} weitere Ereignisse dieser Kette wurden deshalb nicht übernommen.", n),
                };
                last.push(' ');
                last.push_str(&note);
            }
        }
    }

    // 5. Stammdaten
    // Namen und Importe sind nicht signiert. Eine Rückmeldung nennt deshalb nur den eigenen Namen, und ein
    // Import zählt nur mit seinem signierten Ereignis.
    let own_only = bundle.kind == BundleKind::Return;
    for p in &bundle.people {
        let allowed = membership.members.contains_key(&p.actor_id) && (!own_only || p.actor_id == bundle.created_by);
        if allowed && !p.name.trim().is_empty() {
            store.set_person(&p.actor_id, p.name.trim())?;
        }
    }
    let imports: BTreeSet<String> = store
        .events_of_types(&["RecordsImported"])?
        .iter()
        .filter_map(|e| e.payload_str("batch_id").map(str::to_string))
        .collect();
    for b in bundle.batches.iter().filter(|b| !own_only && imports.contains(&b.id.to_string())) {
        store.insert_batch(b)?;
    }
    let mut touched_batches = BTreeSet::new();
    let mut records: Vec<&RecordRow> = bundle.records.iter().collect();
    records.sort_by_key(|r| r.duplicate_of.is_some());
    for r in records {
        if store.insert_record(r)? {
            report.records_added += 1;
            touched_batches.insert(r.batch_id);
        }
    }
    let mut touched_stages = BTreeSet::new();
    for a in &bundle.assignments {
        if store.insert_assignment(a)? {
            touched_stages.insert(a.stage_instance_id);
        }
    }

    // 6. Prüfsummen über Records und Zuweisungen gegen die signierten Ereignisse
    let after = store.events_of_types(&["RecordsImported", "StageInstanceOpened"])?;
    for batch in touched_batches.into_iter().filter(|_| bundle.kind != BundleKind::Publication) {
        let event = after
            .iter()
            .find(|e| e.event_type == "RecordsImported" && e.payload_str("batch_id") == Some(&batch.to_string()));
        let expected = event.and_then(|e| e.payload_str("records_sha256"));
        if expected != Some(store.records_digest(&batch)?.as_str()) {
            return Err(integrity(tr!(
                "Die Records in der Datei passen nicht zur signierten Prüfsumme ihres Imports."
            )));
        }
    }
    for stage in touched_stages {
        let event = after.iter().find(|e| e.event_type == "StageInstanceOpened" && e.stage_instance_id == Some(stage));
        let expected = event.and_then(|e| e.payload_str("record_ids_sha256"));
        if expected != Some(store.assignment_digest(&stage)?.as_str()) {
            return Err(integrity(tr!("Die Zuweisungen einer Stufe passen nicht zur signierten Prüfsumme der Stufe.")));
        }
    }

    tx.commit()?;
    if bundle.kind == BundleKind::Package {
        report.late = late_work(review, bundle)?;
    }
    Ok(report)
}

/// Eigene Ereignisse in geschlossenen Stufen, die das Paket der Leitung nicht enthält. Das Paket bringt die
/// eigene Kette so weit zurück, wie die Leitung sie angenommen hat; was danach kommt und in einer
/// geschlossenen Stufe liegt, kann sie nicht mehr annehmen.
fn late_work(review: &Review, bundle: &Bundle) -> Result<Vec<LateWork>> {
    let me = review.me.actor_id;
    let mut known: BTreeMap<&str, i64> = BTreeMap::new();
    for e in bundle.events.iter().filter(|e| e.actor_id == me) {
        let seq = known.entry(e.stream.as_str()).or_insert(0);
        *seq = (*seq).max(e.seq);
    }
    let mut out = Vec::new();
    for opened in review.store.events_of_types(&["StageInstanceOpened"])? {
        let Some(stage_id) = opened.stage_instance_id else { continue };
        let events = review.store.stage_events(&stage_id)?;
        if !events.iter().any(|e| e.event_type == "StageInstanceClosed") {
            continue;
        }
        let records: BTreeSet<&str> = events
            .iter()
            .filter(|e| e.actor_id == me && e.stream.starts_with("stage:"))
            .filter(|e| e.seq > known.get(e.stream.as_str()).copied().unwrap_or(0))
            .filter_map(|e| e.payload_str("record_id"))
            .collect();
        if !records.is_empty() {
            out.push(LateWork {
                stage_id,
                stage: opened.payload_str("name").unwrap_or_default().to_string(),
                n_records: records.len(),
            });
        }
    }
    Ok(out)
}

/// Was beim Einlesen über das Review bekannt sein muss, um ein einzelnes Ereignis zu prüfen.
struct MergeContext<'a> {
    membership: &'a Membership,
    has_created: bool,
    known_stages: BTreeSet<Uuid>,
    closed_before: BTreeSet<Uuid>,
    blind_after: BTreeSet<Uuid>,
    /// (Stufe, Eintrag, Person) für Stufen mit Dritt-Entscheid.
    own_votes: BTreeSet<(Uuid, String, Uuid)>,
    /// Kriterien der Stufen, in denen jeder Ausschluss einen Hauptgrund braucht.
    reason_rules: BTreeMap<Uuid, Criteria>,
    /// Bekannte Suchversionen nach dem Einlesen.
    searches: BTreeSet<(Uuid, i64)>,
    /// Formular-Stufen mit ihrem Formular.
    form_stages: BTreeMap<Uuid, Uuid>,
    forms: Forms,
}

/// Prüft ein einzelnes fremdes Ereignis gegen das Register: Rolle, Kette, Stufe und Payload.
fn authorize(e: &Event, context: &MergeContext) -> std::result::Result<(), String> {
    let MergeContext {
        membership,
        has_created,
        known_stages,
        closed_before,
        blind_after,
        own_votes,
        reason_rules,
        searches,
        form_stages,
        forms,
    } = context;
    let has_created = *has_created;
    let t = e.event_type.as_str();
    let spec = catalog::spec(t).ok_or_else(|| tr!("Unbekannter Ereignistyp {}.", t))?;
    match spec.writer {
        Writer::Creator if has_created => return Err(tr!("Das Review ist hier schon angelegt.")),
        Writer::Creator => {}
        Writer::Manage if !membership.may(e, &MANAGE_ROLES) => return Err(tr!("Nur Leitung und Admins dürfen das.")),
        Writer::Manage => {}
        Writer::Write if !membership.may(e, &WRITE_ROLES) => return Err(tr!("Diese Person darf nicht abstimmen.")),
        Writer::Write => {}
    }
    // Eine Rollenvergabe, die nicht gilt: anderer Schlüssel für ein Mitglied, die letzte Leitung herabgestuft.
    if t == "MemberRoleSet" && !membership.applied(&e.event_id) {
        return Err(tr!("Diese Rollenvergabe gilt nicht: Der Schlüssel eines Mitglieds ändert sich nicht, und ein Review braucht eine Leitung."));
    }
    catalog::validate_event(e)?;
    if stream_for(t, e.stage_instance_id.as_ref()).ok().as_deref() != Some(e.stream.as_str()) {
        return Err(tr!("Das Ereignis liegt in der falschen Kette."));
    }
    // Ein Import oder ein Peer-Review nennt eine Suchversion, die es geben muss.
    let search_version = match t {
        "RecordsImported" => e.payload.get("search_version"),
        "SearchPeerReviewed" => e.payload.get("version"),
        _ => None,
    };
    if let Some(id) = e.payload_str("search_id").filter(|_| search_version.is_some()) {
        let known = Uuid::parse_str(id).ok().zip(search_version.and_then(|v| v.as_i64()));
        if !known.is_some_and(|key| searches.contains(&key)) {
            return Err(tr!("Die Suchversion ist hier nicht bekannt."));
        }
    }
    if t == "FormConfirmed" {
        let id = e.payload_str("form_id").and_then(|id| Uuid::parse_str(id).ok());
        let version = e.payload.get("version").and_then(|v| v.as_i64());
        let known =
            id.and_then(|id| forms.get(&id)).is_some_and(|f| f.versions.iter().any(|v| Some(v.version) == version));
        if !known {
            return Err(tr!("Die Formularversion ist hier nicht bekannt."));
        }
    }
    if matches!(spec.stage, StageRule::Open | StageRule::OpenUnblinded) {
        let stage = e.stage_instance_id.ok_or_else(|| tr!("Stufe fehlt."))?;
        if !known_stages.contains(&stage) {
            return Err(tr!("Die Stufe ist hier nicht bekannt."));
        }
        if closed_before.contains(&stage) {
            return Err(tr!("Die Stufe war bereits geschlossen."));
        }
        if spec.stage == StageRule::OpenUnblinded && blind_after.contains(&stage) {
            return Err(tr!("Konsens in einer verblindeten Stufe."));
        }
        // Stimmen gehören in Screening-Stufen, Formularwerte in Formular-Stufen.
        // Markierungen im Volltext und Teilmengen gibt es in beiden.
        match (t.starts_with("Form") || catalog::is_extraction(t), form_stages.get(&stage)) {
            _ if catalog::is_highlight(t) || catalog::is_subset(t) => {}
            (true, None) => return Err(tr!("Die Stufe arbeitet nicht mit einem Formular.")),
            (false, Some(_)) => return Err(tr!("Die Stufe arbeitet mit einem Formular, nicht mit Stimmen.")),
            // Vorgeschlagene Werte der KI müssen wie eingetragene zum Feld der genannten Version passen.
            (true, Some(form)) if t == "AiExtractionReceived" => {
                let version = e.payload.get("form_version").and_then(|v| v.as_i64()).unwrap_or(0);
                let fields = e.payload.get("fields").and_then(|f| f.as_object()).into_iter().flatten();
                let groups = e.payload.get("groups").and_then(|g| g.as_object()).into_iter().flatten();
                let entries = groups.flat_map(|(_, list)| list.as_array().into_iter().flatten());
                let grouped = entries.flat_map(|entry| entry.as_object().into_iter().flatten());
                for (key, proposed) in fields.chain(grouped) {
                    let field = forms.field_in(form, version, key);
                    let field = field.ok_or_else(|| tr!("Das Feld gibt es in dieser Version des Formulars nicht."))?;
                    check_value(field, &normal(proposed.get("value").unwrap_or(&serde_json::Value::Null)))?;
                }
            }
            (true, Some(_)) if catalog::is_extraction(t) => {}
            (true, Some(form)) if t != "FormEntryCompleted" => {
                let version = e.payload.get("form_version").and_then(|v| v.as_i64()).unwrap_or(0);
                let field = forms.field_in(form, version, e.payload_str("field").unwrap_or_default());
                let field = field.ok_or_else(|| tr!("Das Feld gibt es in dieser Version des Formulars nicht."))?;
                check_value(field, &normal(e.payload.get("value").unwrap_or(&serde_json::Value::Null)))?;
                // Wiederholbare Felder: eigene Werte mit Nummer, geklärte Werte mit Bezeichnung.
                let index = e.payload.get("group_index").and_then(|i| i.as_i64()).unwrap_or(0);
                let instance = e.payload_str("instance").is_some_and(|i| !i.trim().is_empty());
                match t {
                    "FormConsensusRecorded" if field.repeat != instance => {
                        return Err(tr!("Ein geklärter Wert nennt die Bezeichnung genau bei wiederholbaren Feldern."));
                    }
                    "FormConsensusRecorded" => {}
                    _ => crate::forms::check_index(field, index)?,
                }
            }
            _ => {}
        }
        let record = e.payload_str("record_id").unwrap_or_default().to_string();
        if t == "ConsensusRecorded" && own_votes.contains(&(stage, record, e.actor_id)) {
            return Err(tr!("Dritt-Entscheid: Diese Person hat zu dem Eintrag selbst abgestimmt."));
        }
        // Nur Stimmen und Konsens tragen Gründe. Andere Ereignisse nennen „decision“ in anderem Sinn
        // (eine erweiterte Prüfmenge: „nur Einträge mit dieser Stimme“).
        let decides = matches!(t, "VoteCast" | "VoteRevised" | "ConsensusRecorded");
        if let (Some(criteria), Some(decision)) =
            (reason_rules.get(&stage).filter(|_| decides), e.payload_str("decision"))
        {
            let reasons = string_list(e.payload.get("reasons"));
            check_reasons(criteria, true, decision, e.payload_str("primary_reason"), &reasons)?;
        }
    }
    Ok(())
}

/// Liest eine Datei und entscheidet, ob sie ein neues Review anlegt oder in ein bestehendes geht.
pub fn read_bundle_file(path: &Path) -> Result<Bundle> {
    let text = std::fs::read_to_string(path).map_err(Error::Io)?;
    Bundle::from_json(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::stage_stream;
    use serde_json::json;

    fn vote(stage: Uuid, actor: Uuid) -> Event {
        Event {
            event_id: Uuid::new_v4(),
            review_id: Uuid::new_v4(),
            actor_id: actor,
            stream: stage_stream(&stage),
            seq: 1,
            event_type: "VoteCast".into(),
            schema_version: 1,
            occurred_at: now_timestamp(),
            stage_instance_id: Some(stage),
            payload: json!({"record_id": Uuid::new_v4().to_string(), "decision": "include"}),
            prev_hash: None,
            hash: String::new(),
            signature: String::new(),
        }
    }

    #[test]
    fn authorize_follows_the_catalog() {
        let (stage, actor) = (Uuid::new_v4(), Uuid::new_v4());
        let roles = Membership::with_role(actor, "reviewer");
        let known = BTreeSet::from([stage]);
        let none = BTreeSet::new();
        let context = |roles: &'static Membership, closed: &BTreeSet<Uuid>, blind: &BTreeSet<Uuid>| MergeContext {
            membership: roles,
            has_created: true,
            known_stages: known.clone(),
            closed_before: closed.clone(),
            blind_after: blind.clone(),
            own_votes: BTreeSet::new(),
            reason_rules: BTreeMap::new(),
            searches: BTreeSet::new(),
            form_stages: BTreeMap::new(),
            forms: Forms::default(),
        };
        let roles: &'static Membership = Box::leak(Box::new(roles));
        let check =
            |e: &Event, closed: &BTreeSet<Uuid>, blind: &BTreeSet<Uuid>| authorize(e, &context(roles, closed, blind));
        let good = vote(stage, actor);
        assert_eq!(check(&good, &none, &none), Ok(()));
        assert!(check(&good, &known, &none).unwrap_err().contains("geschlossen"));
        // Votum in der Verwaltungskette: wäre für die Verblindung unsichtbar
        let wrong_chain = Event { stream: MAIN_STREAM.into(), ..good.clone() };
        assert!(check(&wrong_chain, &none, &none).unwrap_err().contains("falschen Kette"));
        let newer = Event { schema_version: 2, ..good.clone() };
        assert!(check(&newer, &none, &none).unwrap_err().contains("neueren Version"));
        let unknown_stage = vote(Uuid::new_v4(), actor);
        assert!(check(&unknown_stage, &none, &none).unwrap_err().contains("nicht bekannt"));
        // Verwaltung bleibt Owner und Admins vorbehalten, Konsens gibt es erst nach dem Entblinden
        let opened = Event { event_type: "StageUnblinded".into(), stream: MAIN_STREAM.into(), ..good.clone() };
        assert!(check(&opened, &none, &none).unwrap_err().contains("Leitung und Admins"));
        let consensus = Event { event_type: "ConsensusRecorded".into(), stream: MAIN_STREAM.into(), ..good.clone() };
        assert_eq!(check(&consensus, &none, &none), Ok(()));
        assert!(check(&consensus, &none, &known).unwrap_err().contains("verblindeten"));
        // Dritt-Entscheid: wer selbst abgestimmt hat, hält keinen Konsens fest
        let record = consensus.payload_str("record_id").unwrap().to_string();
        let mut third = context(roles, &none, &none);
        third.own_votes.insert((stage, record, actor));
        assert!(authorize(&consensus, &third).unwrap_err().contains("Dritt-Entscheid"));
        let viewer: &'static Membership = Box::leak(Box::new(Membership::with_role(actor, "viewer")));
        assert!(authorize(&good, &context(viewer, &none, &none)).unwrap_err().contains("nicht abstimmen"));
    }
}
