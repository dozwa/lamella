//! Den Stand des Logs mit einem unabhängigen Zeitstempel verankern (#9).
//!
//! Die Signatur im Log belegt, wer etwas entschieden hat, aber nicht wann: `occurred_at` stammt von der
//! Uhr des eigenen Rechners. Ein Zeitstempeldienst nach RFC 3161 signiert deshalb einen Hash über den Stand
//! des Logs zusammen mit der Zeit. Der Hash ist die Prüfsumme über das letzte Ereignis jeder Kette, wie sie
//! auch das Reproduktionspaket bestätigt ([`heads_sha256`]). Weil jedes Ereignis den Hash seines Vorgängers
//! trägt, belegt der Zeitstempel alles, was bis dahin in diesen Ketten stand.
//!
//! - `LogStateTimestamped` (Hauptkette, nur Leitung): die Kettenköpfe, ihre Prüfsumme, der Dienst (nur sein
//!   Name) und der Zeitstempel selbst. Die Leitung stempelt ihren zusammengeführten Stand; ein Zeitstempel
//!   deckt nur, was sie bis dahin eingelesen hat.
//! - Gesendet wird in der App; an den Dienst geht nur der Hash. Der Kern baut die Anfrage
//!   ([`Review::timestamp_request`]), prüft die Antwort ([`crate::tsp`]) und hält sie fest.
//! - Meilensteine ([`MILESTONES`]) sind die Registrierung des Protokolls und jede Gate-Prüfung beim Abschluss
//!   einer Stufe. [`TimestampsView::pending`] zählt, welche noch kein Zeitstempel deckt; die App holt dann
//!   von sich aus einen, wenn ein Dienst eingetragen ist.
//! - Vor einem Reproduktionspaket wird gestempelt, was seit dem letzten Zeitstempel dazukam
//!   ([`TimestampsView::uncovered`]): Der Zeitstempel muss vor der Bestätigung der Leitung im Log stehen,
//!   damit das Paket ihn enthält und die Bestätigung den Stand danach noch trifft.
//!
//! Der Dienst und der Schalter je Review sind Einstellungen dieses Rechners und stehen nie im Log.

use std::collections::{BTreeMap, BTreeSet};

use base64::Engine;
use serde::Serialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::canonical::to_canonical;
use crate::error::{invalid, not_found, Result};
use crate::event::{sha256_hex, Event};
use crate::projection::order_key;
use crate::service::{require, Review, MANAGE_ROLES, ROLES};
use crate::tr;
use crate::tsp::{self, Signer};

pub const EVENT: &str = "LogStateTimestamped";
/// Ereignisse, nach denen der Stand gestempelt werden soll.
pub const MILESTONES: [&str; 2] = ["ProtocolRegistered", "GateEvaluated"];
/// Ereignisse, die selbst keinen neuen Zeitstempel verlangen.
const UNCOUNTED: [&str; 2] = [EVENT, "ReproductionPackageExported"];
/// Höchstzahl der Ketten in einem Zeitstempel.
pub const MAX_HEADS: usize = 20_000;
/// Längster Zeitstempel in Base64.
pub const MAX_TOKEN_TEXT: usize = tsp::MAX_TOKEN * 4 / 3 + 4;

/// Letztes Ereignis einer Kette: Person, Kette, laufende Nummer, Hash.
pub type Head = (Uuid, String, i64, String);

fn heads_value(heads: &[Head]) -> Value {
    Value::Array(heads.iter().map(|(actor, stream, seq, hash)| json!([actor.to_string(), stream, seq, hash])).collect())
}

/// Prüfsumme über die Kettenköpfe; dieselbe Rechnung wie in der Bestätigung des Reproduktionspakets.
pub fn heads_sha256(heads: &[Head]) -> Result<String> {
    Ok(sha256_hex(to_canonical(&heads_value(heads))?.as_bytes()))
}

/// Die Kettenköpfe aus einer Nutzlast, sortiert und ohne doppelte Ketten; sonst `None`.
pub fn heads_of(payload: &Value) -> Option<Vec<Head>> {
    let list = payload.get("heads")?.as_array()?;
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let [actor, stream, seq, hash] = item.as_array()?.as_slice() else { return None };
        let hash = hash.as_str().filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
        out.push((
            Uuid::parse_str(actor.as_str()?).ok()?,
            stream.as_str().filter(|s| !s.is_empty())?.to_string(),
            seq.as_i64().filter(|n| *n >= 1)?,
            hash.to_string(),
        ));
    }
    let ordered = out.windows(2).all(|pair| (&pair[0].0, &pair[0].1) < (&pair[1].0, &pair[1].1));
    ordered.then_some(out)
}

/// Der Name des Dienstes aus seiner Adresse: nur der Rechnername, ohne Pfad und ohne Zugangsdaten.
pub fn service_name(url: &str) -> String {
    let rest = url.trim().split_once("://").map_or(url.trim(), |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    host.to_lowercase().chars().take(255).collect()
}

/// Ob die Adresse eines Dienstes brauchbar ist: `http://` oder `https://` mit Rechnername.
pub fn is_service_url(url: &str) -> bool {
    let url = url.trim();
    (url.starts_with("https://") || url.starts_with("http://"))
        && !url.contains(char::is_whitespace)
        && service_name(url).chars().any(|c| c.is_ascii_alphanumeric())
}

/// Anfrage an den Dienst und der Stand, den sie stempeln lässt.
#[derive(Clone, Debug)]
pub struct TimestampRequest {
    pub heads: Vec<Head>,
    pub heads_sha256: String,
    pub n_events: i64,
    pub nonce: String,
    /// `TimeStampReq`, zu senden mit `Content-Type: application/timestamp-query`.
    pub query: Vec<u8>,
}

/// Ein Zeitstempel im Log.
#[derive(Clone, Debug, Serialize)]
pub struct Stamp {
    pub id: Uuid,
    /// Wann die Leitung ihn festhielt (Uhr des Rechners) und wer.
    pub at: String,
    pub by: Uuid,
    /// Name des Dienstes.
    pub tsa: String,
    /// Zeitpunkt laut Dienst, UTC.
    pub time: String,
    pub heads_sha256: String,
    pub n_events: i64,
    pub n_chains: i64,
    #[serde(skip)]
    pub heads: Vec<Head>,
    #[serde(skip)]
    pub token: Vec<u8>,
    #[serde(skip)]
    pub event_id: Uuid,
}

/// Alle Zeitstempel des Logs in der Reihenfolge der Ereignisse.
pub fn stamps(events: &[Event]) -> Vec<Stamp> {
    let mut found: Vec<&Event> = events.iter().filter(|e| e.event_type == EVENT).collect();
    found.sort_by_key(|e| order_key(e));
    found
        .into_iter()
        .filter_map(|e| {
            let heads = heads_of(&e.payload)?;
            Some(Stamp {
                id: Uuid::parse_str(e.payload_str("anchor")?).ok()?,
                at: e.occurred_at.clone(),
                by: e.actor_id,
                tsa: e.payload_str("tsa").unwrap_or_default().to_string(),
                time: e.payload_str("time").unwrap_or_default().to_string(),
                heads_sha256: e.payload_str("heads_sha256").unwrap_or_default().to_string(),
                n_events: e.payload["n_events"].as_i64().unwrap_or_default(),
                n_chains: heads.len() as i64,
                heads,
                token: base64::engine::general_purpose::STANDARD.decode(e.payload_str("token")?).ok()?,
                event_id: e.event_id,
            })
        })
        .collect()
}

/// Ergebnis der Prüfung eines Zeitstempels gegen das Log.
#[derive(Clone, Debug, Serialize)]
pub struct Examined {
    #[serde(flatten)]
    pub stamp: Stamp,
    pub valid: bool,
    /// Was nicht stimmt; leer, wenn alles passt.
    pub problem: String,
    pub signer: Option<Signer>,
    /// Seriennummer beim Dienst.
    pub serial: String,
    /// Ketten, die in dieser Datei fehlen oder kürzer sind (etwa verblindete Stimmen anderer) und deshalb
    /// nicht nachgerechnet werden konnten.
    pub n_unchecked: i64,
    /// Meilensteine, die dieser Zeitstempel als erster deckt.
    pub covers: Vec<String>,
}

/// Prüft jeden Zeitstempel: Signatur des Dienstes, Hash über die Kettenköpfe, und ob die genannten Ereignisse
/// mit genau diesem Hash im Log stehen.
pub fn examine(events: &[Event]) -> Vec<Examined> {
    let by_place: BTreeMap<(Uuid, &str, i64), &str> =
        events.iter().map(|e| ((e.actor_id, e.stream.as_str(), e.seq), e.hash.as_str())).collect();
    stamps(events)
        .into_iter()
        .map(|stamp| {
            let mut unchecked = 0;
            let mut problem = String::new();
            for (actor, stream, seq, hash) in &stamp.heads {
                match by_place.get(&(*actor, stream.as_str(), *seq)) {
                    None => unchecked += 1,
                    Some(found) if found == hash => {}
                    Some(_) => problem = tr!("Ein gestempeltes Ereignis steht mit anderem Inhalt im Log."),
                }
            }
            let token = tsp::verify(&stamp.token);
            if problem.is_empty() {
                problem = match (&token, heads_sha256(&stamp.heads)) {
                    (Err(e), _) => e.to_string(),
                    (_, Err(e)) => e.to_string(),
                    (_, Ok(sum)) if sum != stamp.heads_sha256 => {
                        tr!("Die Prüfsumme passt nicht zu den genannten Kettenköpfen.")
                    }
                    (Ok(t), _) if t.hash != "sha256" || t.imprint != stamp.heads_sha256 => {
                        tr!("Der Zeitstempel gilt einem anderen Stand als dem genannten.")
                    }
                    (Ok(t), _) if t.time != stamp.time => tr!("Die genannte Zeit weicht vom Zeitstempel ab."),
                    _ => String::new(),
                };
            }
            let token = token.ok();
            Examined {
                valid: problem.is_empty(),
                problem,
                serial: token.as_ref().map(|t| t.serial.clone()).unwrap_or_default(),
                signer: token.map(|t| t.signer),
                n_unchecked: unchecked,
                covers: Vec::new(),
                stamp,
            }
        })
        .collect()
}

/// Ein Punkt im Ablauf, dessen Stand gestempelt sein soll.
#[derive(Clone, Debug, Serialize)]
pub struct Milestone {
    /// `registration` oder `gate`.
    pub kind: &'static str,
    pub label: String,
    /// Wann das Ereignis laut eigener Uhr geschah.
    pub at: String,
    /// Zeit des ersten gültigen Zeitstempels, der es deckt.
    pub stamped: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TimestampsView {
    pub can_stamp: bool,
    pub stamps: Vec<Examined>,
    pub milestones: Vec<Milestone>,
    /// Meilensteine ohne Zeitstempel.
    pub pending: i64,
    /// Ereignisse, die noch kein gültiger Zeitstempel deckt.
    pub uncovered: i64,
}

/// Zahl der Ereignisse, die kein gültiger Zeitstempel deckt; Zeitstempel und Bestätigungen zählen nicht mit.
fn uncovered(events: &[Event], stamps: &[Examined]) -> i64 {
    let mut reach: BTreeMap<(Uuid, &str), i64> = BTreeMap::new();
    for (actor, stream, seq, _) in stamps.iter().filter(|x| x.valid).flat_map(|x| &x.stamp.heads) {
        let known = reach.entry((*actor, stream.as_str())).or_default();
        *known = (*known).max(*seq);
    }
    let open = |e: &&Event| reach.get(&(e.actor_id, e.stream.as_str())).is_none_or(|seq| e.seq > *seq);
    events.iter().filter(|e| !UNCOUNTED.contains(&e.event_type.as_str())).filter(open).count() as i64
}

/// Meilensteine und Zeitstempel eines Logs.
pub fn overview(events: &[Event]) -> (Vec<Examined>, Vec<Milestone>) {
    let mut examined = examine(events);
    let stage_names: BTreeMap<Uuid, &str> = events
        .iter()
        .filter(|e| e.event_type == "StageInstanceOpened")
        .filter_map(|e| Some((e.stage_instance_id?, e.payload_str("name")?)))
        .collect();
    let mut marks: Vec<&Event> = events.iter().filter(|e| MILESTONES.contains(&e.event_type.as_str())).collect();
    marks.sort_by_key(|e| order_key(e));
    let mut registered = false;
    let mut milestones = Vec::new();
    for e in marks {
        let (kind, label) = match e.event_type.as_str() {
            // Nur die erste Registrierung setzt den Bezugspunkt, spätere berichtigen die Angaben.
            "ProtocolRegistered" if registered => continue,
            "ProtocolRegistered" => {
                registered = true;
                ("registration", tr!("Registrierung des Protokolls"))
            }
            _ => {
                let stage = e.stage_instance_id.and_then(|id| stage_names.get(&id).copied()).unwrap_or_default();
                ("gate", tr!("Abschluss: {}", stage))
            }
        };
        let first = examined.iter_mut().filter(|x| x.valid).find(|x| {
            x.stamp
                .heads
                .iter()
                .any(|(actor, stream, seq, _)| *actor == e.actor_id && *stream == e.stream && *seq >= e.seq)
        });
        let stamped = first.map(|x| {
            x.covers.push(label.clone());
            x.stamp.time.clone()
        });
        milestones.push(Milestone { kind, label, at: e.occurred_at.clone(), stamped });
    }
    (examined, milestones)
}

impl Review {
    /// Baut die Anfrage für den jetzigen Stand. Nur die Leitung stempelt.
    pub fn timestamp_request(&self) -> Result<TimestampRequest> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        let heads = self.store.heads()?;
        if heads.len() > MAX_HEADS {
            return Err(invalid(tr!("Ein Zeitstempel fasst höchstens {} Ketten.", MAX_HEADS)));
        }
        let sum = heads_sha256(&heads)?;
        let hash: [u8; 32] = hex::decode(&sum).ok().and_then(|b| b.try_into().ok()).unwrap_or_default();
        let mut nonce = [0u8; 8];
        getrandom::getrandom(&mut nonce).map_err(|e| invalid(e.to_string()))?;
        Ok(TimestampRequest {
            n_events: self.store.events()?.len() as i64,
            heads,
            heads_sha256: sum,
            nonce: tsp::nonce_hex(&nonce),
            query: tsp::query(&hash, &nonce),
        })
    }

    /// Prüft die Antwort des Dienstes auf die Anfrage und hält den Zeitstempel fest.
    pub fn record_timestamp(&self, request: &TimestampRequest, service: &str, response: &[u8]) -> Result<Examined> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        let token = tsp::token_of(response)?;
        let read = tsp::verify(&token)?;
        if read.hash != "sha256"
            || read.imprint != request.heads_sha256
            || heads_sha256(&request.heads)? != read.imprint
        {
            return Err(invalid(tr!("Der Zeitstempel gilt einem anderen Stand als dem angefragten.")));
        }
        if read.nonce.as_deref() != Some(request.nonce.as_str()) {
            return Err(invalid(tr!("Der Zeitstempel antwortet nicht auf diese Anfrage.")));
        }
        let name = service_name(service);
        if name.is_empty() {
            return Err(invalid(tr!("Der Zeitstempeldienst hat keinen Namen.")));
        }
        let id = Uuid::new_v4();
        self.append(
            EVENT,
            None,
            json!({
                "anchor": id.to_string(),
                "tsa": name,
                "time": read.time,
                "heads": heads_value(&request.heads),
                "heads_sha256": request.heads_sha256,
                "n_events": request.n_events,
                "token": base64::engine::general_purpose::STANDARD.encode(&token),
            }),
        )?;
        let found = overview(&self.store.events()?).0.into_iter().find(|x| x.stamp.id == id);
        found.filter(|x| x.valid).ok_or_else(|| invalid(tr!("Der Zeitstempel passt nicht zum Log.")))
    }

    /// Zeitstempel und Meilensteine, wie diese Datei sie belegt.
    pub fn timestamps(&self) -> Result<TimestampsView> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &ROLES)?;
        let events = self.store.events()?;
        let (stamps, milestones) = overview(&events);
        Ok(TimestampsView {
            uncovered: uncovered(&events, &stamps),
            can_stamp: require(&state, &self.me.actor_id, &MANAGE_ROLES).is_ok(),
            pending: milestones.iter().filter(|m| m.stamped.is_none()).count() as i64,
            stamps,
            milestones,
        })
    }

    /// Ob jetzt gestempelt werden soll und die eigene Person das darf: wenn ein Meilenstein ohne Zeitstempel
    /// ist, vor einem Reproduktionspaket (`everything`) auch, wenn seither irgendetwas dazukam.
    pub fn timestamp_due(&self, everything: bool) -> Result<bool> {
        let view = self.timestamps()?;
        Ok(view.can_stamp && (view.pending > 0 || (everything && view.uncovered > 0)))
    }

    /// Der Zeitstempel als Datei (`TimeStampToken`, DER), etwa für `openssl ts -verify -token_in`.
    pub fn timestamp_token(&self, id: &Uuid) -> Result<(String, Vec<u8>)> {
        require(&self.state()?, &self.me.actor_id, &ROLES)?;
        let stamp = stamps(&self.store.events()?)
            .into_iter()
            .find(|s| s.id == *id)
            .ok_or_else(|| not_found(tr!("Zeitstempel nicht gefunden.")))?;
        let day: String = stamp.time.chars().filter(|c| c.is_ascii_digit()).take(14).collect();
        Ok((format!("zeitstempel-{day}.tst"), stamp.token))
    }
}

/// Satz für den Methodentext; leer ohne gültigen Zeitstempel.
pub(crate) fn methods_text(events: &[Event]) -> String {
    let (stamps, milestones) = overview(events);
    let valid: Vec<&Examined> = stamps.iter().filter(|s| s.valid).collect();
    let (Some(first), Some(last)) = (valid.first(), valid.last()) else { return String::new() };
    let services: BTreeSet<&str> = valid.iter().map(|s| s.stamp.tsa.as_str()).collect();
    let services = services.into_iter().collect::<Vec<_>>().join(", ");
    let day = |iso: &str| crate::retractions::local_date(iso);
    let mut out = tr!("\n## Zeitstempel\n\n");
    out.push_str(&match valid.len() {
        1 => tr!(
            "Der Stand des Logs wurde am {} mit einem Zeitstempel nach RFC 3161 belegt (Dienst: {}). ",
            day(&first.stamp.time),
            services
        ),
        n => tr!(
            "Der Stand des Logs wurde {}-mal mit einem Zeitstempel nach RFC 3161 belegt (Dienst: {}), zuerst am {}, zuletzt am {}. ",
            n,
            services,
            day(&first.stamp.time),
            day(&last.stamp.time)
        ),
    });
    out.push_str(&tr!("Ein Zeitstempel belegt, dass alle bis dahin im Log stehenden Ereignisse zu diesem Zeitpunkt vorlagen; die Zeitangaben der Ereignisse selbst stammen von den Rechnern des Teams.\n\n"));
    for m in milestones.iter().filter(|m| m.stamped.is_some()) {
        let time = m.stamped.as_deref().unwrap_or_default();
        out.push_str(&tr!("- {}: belegt seit {} UTC\n", m.label, time.replace('T', " ").trim_end_matches('Z')));
    }
    out
}
