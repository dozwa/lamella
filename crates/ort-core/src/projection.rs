//! Projektionen: aus dem Log berechnete Zustände. Nichts davon wird gespeichert.
//!
//! Regeln wie in der früheren SQL-Fassung (`0002_projections.sql`):
//! - gültiges Votum = neuestes `VoteCast`/`VoteRevised` je Person, Record und Stufe
//! - es gilt das erste `StageInstanceOpened` einer Stufe (Regeln sind danach fest)
//! - `final_decision`: Konsens schlägt alles; sonst Markierung „nicht entscheidbar“ → Klärung;
//!   sonst entscheidet die Auswahlregel der Stufe:
//!   - `unanimous`: einstimmig ab `min_reviewers`; verschiedene Voten → Widerspruch; sonst wartend
//!   - `liberal`: eine Einschluss-Stimme genügt; ein Ausschluss braucht zwei gleiche Stimmen
//!   - `single_verified`: eine Stimme entscheidet; Ausschlüsse brauchen eine zweite Stimme, alle
//!     oder die aus einer Stichprobe, die sich aus Seed und Eintrags-ID nachrechnen lässt
//!
//! Ordnung über Personen hinweg: (`occurred_at`, `actor_id`, `stream`, `seq`). Innerhalb einer
//! Kette gilt immer `seq`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::catalog;
use crate::event::{sha256_hex, Event};
use crate::subsets::Subsets;

pub fn order_key(e: &Event) -> (&str, Uuid, &str, i64) {
    (e.occurred_at.as_str(), e.actor_id, e.stream.as_str(), e.seq)
}

fn sorted(events: &[Event]) -> Vec<&Event> {
    let mut out: Vec<&Event> = events.iter().collect();
    out.sort_by(|a, b| order_key(a).cmp(&order_key(b)));
    out
}

#[derive(Clone, Debug, Serialize)]
pub struct Member {
    pub actor_id: Uuid,
    pub role: String,
    pub public_key: String,
}

/// Stelle eines Ereignisses in der Ordnung des Logs, als eigener Wert.
type Position = (String, Uuid, String, i64);

fn position(e: &Event) -> Position {
    (e.occurred_at.clone(), e.actor_id, e.stream.clone(), e.seq)
}

/// So lange vor ihrer Zeit gilt eine neue Rolle schon: Uhren zweier Rechner gehen nie ganz gleich, und ein
/// Ereignis, das nach der Uhr seines Rechners kurz vor der Rollenvergabe liegt, ist trotzdem danach entstanden.
pub const ROLE_GRACE_HOURS: i64 = 24;

const ALL_ROLES: [&str; 4] = ["owner", "admin", "reviewer", "viewer"];
const MANAGING: [&str; 2] = ["owner", "admin"];

/// Wer Mitglied ist, mit welchem Schlüssel und wann mit welcher Rolle. Die eine Rechnung für Projektion,
/// Einlesen und Prüfung:
/// - Angelegt hat das Review, wer das verankerte `ReviewCreated` schrieb (`anchor`: das des eigenen Logs), sonst
///   das erste in der Ordnung. Ein weiteres zählt nie.
/// - Ein `MemberRoleSet` gilt nur, wenn es an seiner Stelle von Leitung oder Admin stammt. Wer die Rolle erst
///   bis zu [`ROLE_GRACE_HOURS`] später bekam, dessen Ereignis gilt ab dann.
/// - Der Schlüssel eines Mitglieds ändert sich nie, und die letzte Leitung bleibt Leitung.
#[derive(Clone, Debug, Default)]
pub struct Membership {
    pub creator: Option<Uuid>,
    /// Das Ereignis, mit dem das Review angelegt wurde.
    pub created_by: Option<Uuid>,
    /// Wie viele verschiedene `ReviewCreated` vorlagen.
    pub creations: usize,
    pub members: BTreeMap<Uuid, Member>,
    history: BTreeMap<Uuid, Vec<(Position, String)>>,
    applied: BTreeSet<Uuid>,
}

impl Membership {
    pub fn build<'a>(events: impl IntoIterator<Item = &'a Event>, anchor: Option<&Uuid>) -> Membership {
        let mut seen = BTreeSet::new();
        let mut list: Vec<&Event> = events
            .into_iter()
            .filter(|e| matches!(e.event_type.as_str(), "ReviewCreated" | "MemberRoleSet"))
            .filter(|e| seen.insert(e.event_id))
            .collect();
        list.sort_by(|a, b| order_key(a).cmp(&order_key(b)));
        let mut out = Membership::default();
        let creations: Vec<&Event> = list.iter().copied().filter(|e| e.event_type == "ReviewCreated").collect();
        out.creations = creations.len();
        let created = match anchor {
            Some(id) => creations.iter().copied().find(|e| e.event_id == *id),
            None => creations.first().copied(),
        };
        if let Some(e) = created {
            let owner = e.payload_str("owner").and_then(|s| Uuid::parse_str(s).ok());
            let key = e.payload_str("public_key").unwrap_or_default();
            if owner == Some(e.actor_id) && e.stream == crate::event::MAIN_STREAM && e.seq == 1 && !key.is_empty() {
                out.creator = Some(e.actor_id);
                out.created_by = Some(e.event_id);
                out.applied.insert(e.event_id);
                out.set(e.actor_id, "owner", key.to_string(), position(e));
            }
        }
        // Ereignisse, deren Verfasser an ihrer Stelle (noch) nicht verwalten durfte
        let mut waiting: Vec<&Event> = Vec::new();
        for e in list.into_iter().filter(|e| e.event_type == "MemberRoleSet") {
            if !out.manages_now(&e.actor_id) {
                waiting.push(e);
                continue;
            }
            let mut due = vec![(e, position(e))];
            while let Some((event, at)) = due.pop() {
                let Some(promoted) = out.apply(event, at.clone()) else { continue };
                let (now_due, later): (Vec<&Event>, Vec<&Event>) = waiting.into_iter().partition(|w| {
                    w.actor_id == promoted && crate::event::within_hours(&w.occurred_at, &at.0, ROLE_GRACE_HOURS)
                });
                waiting = later;
                // in der Ordnung des Logs, das älteste zuerst (der Stapel gibt das letzte zuerst)
                due.extend(now_due.into_iter().rev().map(|w| (w, at.clone())));
            }
        }
        out
    }

    fn manages_now(&self, actor: &Uuid) -> bool {
        self.members.get(actor).is_some_and(|m| MANAGING.contains(&m.role.as_str()))
    }

    fn set(&mut self, actor: Uuid, role: &str, public_key: String, at: Position) {
        self.members.insert(actor, Member { actor_id: actor, role: role.to_string(), public_key });
        self.history.entry(actor).or_default().push((at, role.to_string()));
    }

    /// Wendet ein `MemberRoleSet` an, wenn nichts dagegen spricht. Gibt die Person zurück, wenn sie damit
    /// verwalten darf.
    fn apply(&mut self, e: &Event, at: Position) -> Option<Uuid> {
        if !self.manages_now(&e.actor_id) {
            return None;
        }
        let target = e.payload_str("actor_id").and_then(|s| Uuid::parse_str(s).ok())?;
        let role = e.payload_str("role").filter(|r| ALL_ROLES.contains(r))?;
        let named = e.payload_str("public_key").filter(|k| !k.is_empty());
        let key = match (self.members.get(&target), named) {
            (Some(known), Some(named)) if known.public_key != named => return None,
            (Some(known), _) => known.public_key.clone(),
            (None, Some(named)) => named.to_string(),
            (None, None) => return None,
        };
        let owners = self.members.values().filter(|m| m.role == "owner").count();
        if self.members.get(&target).is_some_and(|m| m.role == "owner") && role != "owner" && owners == 1 {
            return None;
        }
        self.applied.insert(e.event_id);
        self.set(target, role, key, at);
        MANAGING.contains(&role).then_some(target)
    }

    /// Für Tests: eine Person, die von Anfang an diese Rolle hat.
    #[cfg(test)]
    pub(crate) fn with_role(actor: Uuid, role: &str) -> Membership {
        let mut out = Membership::default();
        out.set(actor, role, String::new(), (String::new(), actor, String::new(), 0));
        out
    }

    /// Ob dieses `ReviewCreated` oder `MemberRoleSet` gilt.
    pub fn applied(&self, event_id: &Uuid) -> bool {
        self.applied.contains(event_id)
    }

    pub fn role_now(&self, actor: &Uuid) -> Option<&str> {
        self.members.get(actor).map(|m| m.role.as_str())
    }

    /// Ob die Person an der Stelle dieses Ereignisses eine der Rollen hatte. Es zählt die Rolle, die dort galt;
    /// dazu die erste, die sie je bekam (vorher war sie nicht dabei), und eine, die sie bis zu
    /// [`ROLE_GRACE_HOURS`] danach bekam.
    pub fn may(&self, e: &Event, allowed: &[&str]) -> bool {
        let Some(history) = self.history.get(&e.actor_id) else { return false };
        let at = position(e);
        let before = history.iter().rfind(|(p, _)| *p < at);
        let held = before.or(history.first()).is_some_and(|(_, role)| allowed.contains(&role.as_str()));
        held || history.iter().any(|(p, role)| {
            *p > at
                && allowed.contains(&role.as_str())
                && crate::event::within_hours(&e.occurred_at, &p.0, ROLE_GRACE_HOURS)
        })
    }
}

/// Zustand eines Reviews aus den Verwaltungsereignissen.
#[derive(Clone, Debug, Default)]
pub struct ReviewState {
    pub title: String,
    pub owner: Option<Uuid>,
    pub members: BTreeMap<Uuid, Member>,
    /// Neueste Kriterienversion in der aktuellen Form.
    pub criteria: Option<Value>,
    /// Alle Kriterienversionen; eine Stufe prüft gegen die, mit der sie geöffnet wurde.
    pub criteria_versions: BTreeMap<i64, Value>,
    /// Stufen in der Reihenfolge ihrer Eröffnung.
    pub stage_ids: Vec<Uuid>,
    /// Wann die Leitung KI-Vorschläge erlaubt oder abgeschaltet hat, in der Ordnung des Logs.
    pub ai_switches: Vec<AiSwitch>,
}

/// Eine Entscheidung der Leitung über KI-Vorschläge.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AiSwitch {
    pub at: String,
    pub allowed: bool,
}

impl ReviewState {
    pub fn build(events: &[Event]) -> ReviewState {
        let mut state = ReviewState::default();
        let mut seen_stages = BTreeSet::new();
        let membership = Membership::build(events, None);
        state.owner = membership.creator;
        state.members = membership.members.clone();
        for e in sorted(events) {
            match e.event_type.as_str() {
                "ReviewCreated" if membership.created_by == Some(e.event_id) => {
                    state.title = e.payload_str("title").unwrap_or_default().to_string();
                }
                "CriteriaVersionPublished" => {
                    // sortiert nach Ordnung: bei gleicher Nummer gilt die später veröffentlichte
                    let version = e.payload.get("version").and_then(Value::as_i64).unwrap_or(0);
                    state.criteria_versions.insert(version, catalog::upcast(e));
                }
                // Der Titel aus `ReviewCreated` gilt, bis die Leitung umbenennt; die letzte Umbenennung zählt.
                "ReviewRenamed" => {
                    if let Some(title) = e.payload_str("title") {
                        state.title = title.to_string();
                    }
                }
                "AiPolicySet" => {
                    let allowed = e.payload.get("allowed").and_then(Value::as_bool).unwrap_or(true);
                    state.ai_switches.push(AiSwitch { at: e.occurred_at.clone(), allowed });
                }
                "StageInstanceOpened" => {
                    if let Some(id) = e.stage_instance_id {
                        if seen_stages.insert(id) {
                            state.stage_ids.push(id);
                        }
                    }
                }
                _ => {}
            }
        }
        state.criteria = state.criteria_versions.values().next_back().cloned();
        state
    }

    /// Ob KI-Vorschläge im Review erlaubt sind. Ohne Entscheidung der Leitung sind sie es.
    pub fn ai_allowed(&self) -> bool {
        self.ai_switches.last().is_none_or(|s| s.allowed)
    }

    /// Ob KI-Vorschläge zu einem Zeitpunkt erlaubt waren (`occurred_at` eines Ereignisses).
    pub fn ai_allowed_at(&self, at: &str) -> bool {
        self.ai_switches.iter().rfind(|s| s.at.as_str() <= at).is_none_or(|s| s.allowed)
    }

    pub fn role_of(&self, actor: &Uuid) -> Option<&str> {
        self.members.get(actor).map(|m| m.role.as_str())
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct StageConfig {
    pub id: Uuid,
    pub review_id: Uuid,
    pub name: String,
    pub kind: String,
    pub blind: bool,
    pub min_reviewers: i64,
    pub maybe_as: Option<String>,
    pub criteria_version: Option<String>,
    pub scope: Option<String>,
    pub sample_size: Option<i64>,
    pub seed: Option<i64>,
    pub source_stage: Option<String>,
    pub n_records: i64,
    pub record_ids_sha256: Option<String>,
    pub opened_at: String,
    pub opened_by: Uuid,
    /// Station der Vorlage; fehlt bei Stufen aus der Zeit vor den Vorlagen.
    pub station: Option<String>,
    pub round: i64,
    pub decision_rule: String,
    pub conflict_rule: String,
    pub verify: Option<Verify>,
    /// Bei `scope = "list"`: wie die Liste der Einträge entstand.
    pub list_origin: Option<String>,
    /// Einträge, die eine frühere, geschlossene Runde ohne Entscheidung ließ.
    pub carried: i64,
    /// Ob ein KI-Screening eine zweite Stimme auslöst (ältere Stufen: ja).
    pub ai_second_vote: bool,
    /// Bei `single_verified`: wer die erste Stimme gibt und wer prüft. Ohne Angabe jede Person beides.
    pub roles: Option<Roles>,
    /// Wer in dieser Runde abstimmt; leer heißt: alle, die abstimmen dürfen. Anderen wird nichts vorgelegt,
    /// ihre Stimmen gelten aber, wenn sie trotzdem abstimmen.
    pub voters: Vec<Uuid>,
    /// Jeder Ausschluss braucht genau einen Hauptgrund aus den Kriterien der Stufe.
    pub reason_required: bool,
    /// Formular einer Formular-Stufe; Screening-Stufen haben keines.
    pub form_id: Option<Uuid>,
    pub form_version: Option<i64>,
    /// Formular-Stufe nur für Quellen dieser Quellenarten (etwa RoB 2 für RCTs); leer = alle.
    pub source_types: Vec<String>,
}

impl StageConfig {
    /// Ob die Stufe nur eine Stichprobe bewertet: zufällig gezogen (`sample`) oder als Liste
    /// vorgegeben (`list`), etwa ein Pilot, der in einem anderen Programm gezogen wurde.
    pub fn is_sample(&self) -> bool {
        matches!(self.scope.as_deref(), Some("sample" | "list"))
    }
}

/// Rollen in einer Runde mit „eine Stimme, zweite Person prüft“.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Roles {
    /// Geben die erste Stimme zu jedem Eintrag.
    pub first: Vec<Uuid>,
    /// Geben die zweite Stimme, wo die Prüfmenge oder ein KI-Screening sie verlangt.
    pub second: Vec<Uuid>,
}

/// Eine Änderung der Regeln einer offenen Runde, mit Begründung.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RuleChange {
    pub fields: Vec<String>,
    pub reason: String,
    pub by: Uuid,
    pub at: String,
}

/// Zweite Stimme für Ausschlüsse bei der Regel `single_verified`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Verify {
    /// `all`, `sample` oder `list`.
    pub scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<i64>,
    /// Bei `list`: die vorgegebene Prüfmenge, etwa eine anderswo gezogene Stichprobe.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<String>,
    /// Bei `list`: wie die Liste entstand, etwa „mit der Stichprobenfunktion von Rayyan, ohne Seed“.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub origin: String,
}

impl Verify {
    /// Ob die erste Stimme zu diesem Eintrag eine zweite braucht. Bei `all` und `sample` gilt das
    /// nur für Ausschlüsse, bei `list` für jede Entscheidung über einen Eintrag der Liste: Die
    /// Liste ist eine Stichprobe der Entscheidungen, nicht der Ausschlüsse.
    pub fn wants_second(&self, record_id: &str, excluded: bool) -> bool {
        match self.scope.as_str() {
            "list" => self.records.iter().any(|r| r == record_id),
            _ => excluded && self.covers(record_id),
        }
    }

    /// Ob ein Eintrag zur Prüfmenge gehört. Hängt nur an Seed und ID und ist damit für alle gleich.
    pub fn covers(&self, record_id: &str) -> bool {
        match self.scope.as_str() {
            "list" => return self.records.iter().any(|r| r == record_id),
            "sample" => {}
            _ => return true,
        }
        let digest = sha256_hex(format!("{}:{record_id}", self.seed.unwrap_or(0)).as_bytes());
        let bucket = u32::from_str_radix(&digest[..8], 16).unwrap_or(0) % 100;
        i64::from(bucket) < self.percent.unwrap_or(100)
    }
}

#[derive(Clone, Debug)]
pub struct VoteInfo {
    pub decision: String,
    pub primary_reason: Option<String>,
    pub reasons: Vec<String>,
    pub note: String,
    pub seq: i64,
    /// Tag der Entscheidung, wenn sie aus einem anderen Programm übernommen wurde.
    pub decided_on: Option<String>,
    /// Datei, aus der die Stimme übernommen wurde.
    pub imported_from: Option<String>,
    /// Zeitpunkt im Log.
    pub at: String,
}

impl VoteInfo {
    /// Wann entschieden wurde, zum Ordnen der Stimmen zu einem Eintrag: der Tag aus der Datei eines
    /// anderen Programms, sonst der Zeitpunkt im Log; bei gleichem Tag entscheidet der Zeitpunkt im Log.
    pub fn order_key(&self) -> (String, String) {
        let day = self.decided_on.clone().unwrap_or_else(|| self.at.chars().take(10).collect());
        (day, self.at.clone())
    }
}

#[derive(Clone, Debug)]
pub struct ConsensusInfo {
    pub decision: String,
    pub method: String,
    pub primary_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FinalDecision {
    pub n_votes: usize,
    pub decision: Option<String>,
    pub status: &'static str,
}

/// Wie Maybe gewertet wird. `Stage` = Regel aus dem Protokoll der Stufe; `Raw` = eigene Kategorie
/// (explizite Abweichung, z. B. Sensitivitätsanalyse); `As` = explizite Zuordnung.
#[derive(Clone, Debug)]
pub enum MaybeMode {
    Stage,
    Raw,
    As(String),
}

#[derive(Clone, Debug)]
pub struct StageState {
    pub config: StageConfig,
    pub unblinded: bool,
    pub closed: bool,
    /// (record_id, actor_id) → gültiges Votum
    pub votes: BTreeMap<(String, Uuid), VoteInfo>,
    pub consensus: BTreeMap<String, ConsensusInfo>,
    /// record_id → Zahl der Markierungen
    pub flags: BTreeMap<String, usize>,
    /// (record_id, actor_id) → letzter KI-Vorschlag. Zählt nirgends als Stimme.
    pub suggestions: BTreeMap<(String, Uuid), SuggestionInfo>,
    /// (record_id, actor_id, Markierung) → Markierung im Volltext, wie sie zuletzt gesetzt wurde.
    pub highlights: BTreeMap<(String, Uuid, Uuid), HighlightInfo>,
    /// Aufteilung in Teilmengen, falls die Leitung die Stufe geteilt hat.
    pub subsets: Option<Subsets>,
    /// Ergebnisse eines KI-Screenings außerhalb der App, je Vermerk (`entry`). Zählen nie als
    /// Stimme; schließt die KI einen Eintrag ein, den die erste Stimme ausschließt, braucht er bei
    /// `single_verified` eine zweite Stimme.
    pub ai_screenings: BTreeMap<Uuid, AiScreening>,
    /// Zurückgenommene KI-Screenings mit ihrem letzten Stand, damit sie sich wiederherstellen lassen.
    pub ai_withdrawn: BTreeMap<Uuid, AiScreening>,
    /// Änderungen der Regeln, seit die Runde geöffnet wurde; `config` zeigt den Stand danach.
    pub rule_changes: Vec<RuleChange>,
    /// Erweiterungen der Prüfmenge bei `single_verified`, je Vermerk (`extension`). Jeder Eintrag
    /// darin braucht eine zweite Stimme, gleich wie die erste entschied.
    pub extensions: BTreeMap<Uuid, Extension>,
    /// Einstellungen der Relevanzsortierung in der Reihenfolge des Logs; die letzte gilt.
    pub ranking: Vec<RankingSetting>,
    /// Bewertung durch die KI je Eintrag für die Relevanzsortierung (`AiPriorRecorded`); die letzte gilt.
    pub prior: BTreeMap<String, i64>,
    /// Woher die Bewertungen stammen: je Ereignis Modell, Prüfsumme des Prompts, Zahl und Zeit.
    pub prior_runs: Vec<PriorRun>,
    /// Die Leitung hat die Sichtung beendet, bevor alle Einträge gesichtet waren (`ScreeningStopped`);
    /// das letzte Ereignis gilt.
    pub stop: Option<ScreeningStop>,
}

/// Ein beendetes Sichten: wer, wann, warum und wie weit der Test fürs Aufhören zu dem Zeitpunkt war.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ScreeningStop {
    pub reason: String,
    pub n_seen: i64,
    pub n_total: i64,
    pub n_included: i64,
    /// Höchster Recall in Prozent, der mit 95 % Konfidenz erreicht war; `None`, wenn nicht einmal 50 %.
    pub recall_at_least: Option<i64>,
    pub by: Uuid,
    pub at: String,
}

/// Ein Ereignis `AiPriorRecorded`, ohne die Bewertungen.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PriorRun {
    pub model: String,
    pub prompt_sha256: String,
    pub n: usize,
    pub at: String,
}

/// Wie die Leitung die Relevanzsortierung einer Stufe eingestellt hat (`ScreeningRankingSet`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RankingSetting {
    /// `classic`, `semantic` oder `off`.
    pub method: String,
    pub version: i64,
    pub seed: i64,
    /// Modell der Bedeutungsvektoren bei `semantic`.
    pub model: Option<String>,
    pub by: Uuid,
    pub at: String,
}

/// Eine Erweiterung der Prüfmenge, wie die Leitung sie festgelegt hat. Die Einträge stehen im
/// Ereignis; die Angaben dazu sagen, wie sie bestimmt wurden.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Extension {
    pub id: Uuid,
    pub records: BTreeSet<String>,
    /// `random`, `list` oder `all`.
    pub source: String,
    /// Nur Einträge, deren einzige Stimme so lautet; `None` = gleich welche.
    pub decision: Option<String>,
    pub percent: Option<i64>,
    pub count: Option<i64>,
    pub seed: Option<i64>,
    pub origin: String,
    pub note: String,
    pub by: Uuid,
    pub at: String,
}

/// Ein KI-Screening, das außerhalb der App lief und dessen Ergebnis die Leitung eingelesen hat.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AiScreening {
    pub entry: Uuid,
    pub model: String,
    /// Prompt oder seine Version, wie die Leitung sie nennt.
    pub prompt: String,
    pub runs: i64,
    /// Wann ein Eintrag als eingeschlossen gilt: `any`, `majority` oder `all` der Läufe.
    pub rule: String,
    pub note: String,
    pub source: String,
    /// Ergebnis je Eintrag: `include` oder `exclude`.
    pub decisions: BTreeMap<String, String>,
    pub by: Uuid,
    pub at: String,
}

/// Eine Markierung im Volltext. Die Lage steht in Zehntausendsteln der Seite (`catalog::HIGHLIGHT_UNITS`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HighlightInfo {
    /// Prüfsumme der Datei, in der markiert wurde.
    pub sha256: String,
    pub page: i64,
    /// Rechtecke `[x, y, Breite, Höhe]`, von links oben.
    pub rects: Vec<[i64; 4]>,
    pub text: String,
    pub color: String,
    pub note: String,
    /// Zeitpunkt des ersten Setzens; eine Änderung von Farbe oder Kommentar lässt ihn stehen.
    pub at: String,
}

/// Ein KI-Vorschlag, wie ihn eine Person zu einem Eintrag eingeholt hat.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SuggestionInfo {
    pub id: Uuid,
    pub model: String,
    pub suggested: String,
    pub reason: Option<String>,
    pub rationale: String,
    /// `accepted`, `declined` oder `None`, solange nichts vermerkt ist.
    pub outcome: Option<String>,
    pub at: String,
}

impl StageState {
    /// Baut den Zustand aus allen Ereignissen mit dieser `stage_instance_id`.
    pub fn build(stage_id: &Uuid, events: &[Event]) -> Option<StageState> {
        let events: Vec<&Event> =
            sorted(events).into_iter().filter(|e| e.stage_instance_id.as_ref() == Some(stage_id)).collect();
        let opened = events.iter().find(|e| e.event_type == "StageInstanceOpened")?;
        let p = &catalog::upcast(opened);
        let s = |k: &str| p.get(k).and_then(Value::as_str).map(str::to_string);
        let i = |k: &str| p.get(k).and_then(Value::as_i64);
        let config = StageConfig {
            id: *stage_id,
            review_id: opened.review_id,
            name: s("name").unwrap_or_default(),
            kind: s("kind").unwrap_or_default(),
            blind: p.get("blind").and_then(Value::as_bool).unwrap_or(false),
            min_reviewers: i("min_reviewers").unwrap_or(2),
            maybe_as: s("maybe_as"),
            criteria_version: s("criteria_version"),
            scope: s("scope"),
            sample_size: i("sample_size"),
            seed: i("seed"),
            source_stage: s("source_stage"),
            n_records: i("n_records").unwrap_or(0),
            record_ids_sha256: s("record_ids_sha256"),
            opened_at: opened.occurred_at.clone(),
            opened_by: opened.actor_id,
            station: s("station"),
            round: i("round").unwrap_or(1),
            decision_rule: s("decision_rule").unwrap_or_else(|| "unanimous".into()),
            conflict_rule: s("conflict_rule").unwrap_or_else(|| "discussion".into()),
            verify: p.get("verify").and_then(|v| serde_json::from_value(v.clone()).ok()),
            list_origin: s("list_origin"),
            carried: i("carried").unwrap_or(0),
            ai_second_vote: p.get("ai_second_vote").and_then(Value::as_bool).unwrap_or(true),
            roles: p.get("roles").and_then(|v| serde_json::from_value(v.clone()).ok()),
            voters: p
                .get("voters")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).filter_map(|s| Uuid::parse_str(s).ok()).collect())
                .unwrap_or_default(),
            reason_required: p.get("reason_required").and_then(Value::as_bool).unwrap_or(false),
            form_id: s("form_id").and_then(|id| Uuid::parse_str(&id).ok()),
            form_version: i("form_version"),
            source_types: p
                .get("source_types")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default(),
        };
        let mut state = StageState {
            config,
            unblinded: false,
            closed: false,
            votes: BTreeMap::new(),
            consensus: BTreeMap::new(),
            flags: BTreeMap::new(),
            suggestions: BTreeMap::new(),
            highlights: BTreeMap::new(),
            subsets: Subsets::build(&events),
            ai_screenings: BTreeMap::new(),
            ai_withdrawn: BTreeMap::new(),
            rule_changes: Vec::new(),
            extensions: BTreeMap::new(),
            ranking: Vec::new(),
            prior: BTreeMap::new(),
            prior_runs: Vec::new(),
            stop: None,
        };
        for e in events {
            let record = e.payload_str("record_id").map(str::to_string);
            match (e.event_type.as_str(), record) {
                ("StageUnblinded", _) => state.unblinded = true,
                ("StageInstanceClosed", _) => state.closed = true,
                ("VoteCast" | "VoteRevised", Some(record)) => {
                    let info = VoteInfo {
                        decision: e.payload_str("decision").unwrap_or_default().to_string(),
                        primary_reason: e.payload_str("primary_reason").map(str::to_string),
                        reasons: string_list(e.payload.get("reasons")),
                        note: e.payload_str("note").unwrap_or_default().to_string(),
                        seq: e.seq,
                        decided_on: e.payload_str("decided_on").map(str::to_string),
                        imported_from: e.payload_str("imported_from").map(str::to_string),
                        at: e.occurred_at.clone(),
                    };
                    let key = (record, e.actor_id);
                    if state.votes.get(&key).is_none_or(|old| old.seq < info.seq) {
                        state.votes.insert(key, info);
                    }
                }
                ("ConsensusRecorded", Some(record)) => {
                    // sortiert nach Ordnung, also gewinnt der zuletzt gesehene
                    state.consensus.insert(
                        record,
                        ConsensusInfo {
                            decision: e.payload_str("decision").unwrap_or_default().to_string(),
                            method: e.payload_str("method").unwrap_or_default().to_string(),
                            primary_reason: e.payload_str("primary_reason").map(str::to_string),
                        },
                    );
                }
                ("RecordFlaggedUndecidable", Some(record)) => *state.flags.entry(record).or_default() += 1,
                // Innerhalb einer Kette in der Reihenfolge von `seq`: Der spätere Vorschlag ersetzt den früheren.
                ("StageRulesChanged", _) => {
                    let changes = e.payload.get("changes").cloned().unwrap_or_default();
                    let c = &mut state.config;
                    let mut fields = Vec::new();
                    for (key, value) in changes.as_object().into_iter().flatten() {
                        match key.as_str() {
                            "decision_rule" => value.as_str().into_iter().for_each(|v| c.decision_rule = v.to_string()),
                            "conflict_rule" => value.as_str().into_iter().for_each(|v| c.conflict_rule = v.to_string()),
                            "min_reviewers" => value.as_i64().into_iter().for_each(|v| c.min_reviewers = v),
                            "maybe_as" => c.maybe_as = value.as_str().map(str::to_string),
                            "verify" => c.verify = serde_json::from_value(value.clone()).ok(),
                            "ai_second_vote" => value.as_bool().into_iter().for_each(|v| c.ai_second_vote = v),
                            "roles" => c.roles = serde_json::from_value(value.clone()).ok(),
                            _ => continue,
                        }
                        fields.push(key.clone());
                    }
                    state.rule_changes.push(RuleChange {
                        fields,
                        reason: e.payload_str("reason").unwrap_or_default().to_string(),
                        by: e.actor_id,
                        at: e.occurred_at.clone(),
                    });
                }
                ("AiPriorRecorded", _) => {
                    let scores = e.payload.get("scores").and_then(Value::as_object);
                    for (record, score) in scores.into_iter().flatten() {
                        if let Some(s) = score.as_i64() {
                            state.prior.insert(record.clone(), s);
                        }
                    }
                    state.prior_runs.push(PriorRun {
                        model: e.payload_str("model").unwrap_or_default().to_string(),
                        prompt_sha256: e.payload_str("prompt_sha256").unwrap_or_default().to_string(),
                        n: scores.map_or(0, |s| s.len()),
                        at: e.occurred_at.clone(),
                    });
                }
                ("ScreeningStopped", _) => {
                    let int = |key: &str| e.payload.get(key).and_then(Value::as_i64);
                    state.stop = match e.payload.get("stopped").and_then(Value::as_bool) {
                        Some(true) => Some(ScreeningStop {
                            reason: e.payload_str("reason").unwrap_or_default().to_string(),
                            n_seen: int("n_seen").unwrap_or(0),
                            n_total: int("n_total").unwrap_or(0),
                            n_included: int("n_included").unwrap_or(0),
                            recall_at_least: int("recall_at_least"),
                            by: e.actor_id,
                            at: e.occurred_at.clone(),
                        }),
                        _ => None,
                    };
                }
                ("ScreeningRankingSet", _) => state.ranking.push(RankingSetting {
                    method: e.payload_str("method").unwrap_or("off").to_string(),
                    version: e.payload.get("version").and_then(Value::as_i64).unwrap_or(0),
                    seed: e.payload.get("seed").and_then(Value::as_i64).unwrap_or(0),
                    model: e.payload_str("model").map(str::to_string),
                    by: e.actor_id,
                    at: e.occurred_at.clone(),
                }),
                ("VerificationExtended", _) => {
                    let Some(id) = e.payload_str("extension").and_then(|v| Uuid::parse_str(v).ok()) else { continue };
                    let records: BTreeSet<String> = string_list(e.payload.get("records")).into_iter().collect();
                    if records.is_empty() {
                        state.extensions.remove(&id);
                        continue;
                    }
                    let int = |key: &str| e.payload.get(key).and_then(Value::as_i64);
                    state.extensions.insert(
                        id,
                        Extension {
                            id,
                            records,
                            source: e.payload_str("source").unwrap_or("list").to_string(),
                            decision: e.payload_str("decision").map(str::to_string),
                            percent: int("percent"),
                            count: int("count"),
                            seed: int("seed"),
                            origin: e.payload_str("origin").unwrap_or_default().to_string(),
                            note: e.payload_str("note").unwrap_or_default().to_string(),
                            by: e.actor_id,
                            at: e.occurred_at.clone(),
                        },
                    );
                }
                ("AiScreeningRecorded", _) => {
                    let Some(entry) = e.payload_str("entry").and_then(|v| Uuid::parse_str(v).ok()) else { continue };
                    let decisions: BTreeMap<String, String> = e
                        .payload
                        .get("decisions")
                        .and_then(Value::as_object)
                        .into_iter()
                        .flatten()
                        .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string())))
                        .collect();
                    if decisions.is_empty() {
                        if let Some(old) = state.ai_screenings.remove(&entry) {
                            state.ai_withdrawn.insert(entry, old);
                        }
                        continue;
                    }
                    state.ai_withdrawn.remove(&entry);
                    state.ai_screenings.insert(
                        entry,
                        AiScreening {
                            entry,
                            model: e.payload_str("model").unwrap_or_default().to_string(),
                            prompt: e.payload_str("prompt").unwrap_or_default().to_string(),
                            runs: e.payload.get("runs").and_then(Value::as_i64).unwrap_or(1),
                            rule: e.payload_str("rule").unwrap_or("any").to_string(),
                            note: e.payload_str("note").unwrap_or_default().to_string(),
                            source: e.payload_str("source").unwrap_or_default().to_string(),
                            decisions,
                            by: e.actor_id,
                            at: e.occurred_at.clone(),
                        },
                    );
                }
                ("AiSuggestionReceived", Some(record)) => {
                    let info = SuggestionInfo {
                        id: e.event_id,
                        model: e.payload_str("model").unwrap_or_default().to_string(),
                        suggested: e.payload_str("suggested").unwrap_or_default().to_string(),
                        reason: e.payload_str("reason").map(str::to_string),
                        rationale: e.payload_str("rationale").unwrap_or_default().to_string(),
                        outcome: None,
                        at: e.occurred_at.clone(),
                    };
                    state.suggestions.insert((record, e.actor_id), info);
                }
                ("AiSuggestionResolved", Some(record)) => {
                    let id = e.payload_str("suggestion").and_then(|id| Uuid::parse_str(id).ok());
                    if let Some(s) = state.suggestions.get_mut(&(record, e.actor_id)).filter(|s| Some(s.id) == id) {
                        s.outcome = e.payload_str("outcome").map(str::to_string);
                    }
                }
                ("FullTextHighlightAdded", Some(record)) => {
                    let Some(id) = e.payload_str("highlight").and_then(|id| Uuid::parse_str(id).ok()) else { continue };
                    let key = (record, e.actor_id, id);
                    let at = state.highlights.get(&key).map_or_else(|| e.occurred_at.clone(), |old| old.at.clone());
                    let rects = serde_json::from_value(e.payload.get("rects").cloned().unwrap_or_default());
                    let info = HighlightInfo {
                        sha256: e.payload_str("sha256").unwrap_or_default().to_string(),
                        page: e.payload.get("page").and_then(Value::as_i64).unwrap_or(1),
                        rects: rects.unwrap_or_default(),
                        text: e.payload_str("text").unwrap_or_default().to_string(),
                        color: e.payload_str("color").unwrap_or_default().to_string(),
                        note: e.payload_str("note").unwrap_or_default().to_string(),
                        at,
                    };
                    state.highlights.insert(key, info);
                }
                ("FullTextHighlightRemoved", Some(record)) => {
                    if let Some(id) = e.payload_str("highlight").and_then(|id| Uuid::parse_str(id).ok()) {
                        state.highlights.remove(&(record, e.actor_id, id));
                    }
                }
                _ => {}
            }
        }
        Some(state)
    }

    pub fn blind_active(&self) -> bool {
        self.config.blind && !self.unblinded
    }

    /// Voten als (record_id, actor_id, decision) mit der gewählten Maybe-Regel.
    pub fn stage_votes(&self, mode: &MaybeMode) -> Vec<(String, String, String)> {
        let rule = match mode {
            MaybeMode::Stage => self.config.maybe_as.clone(),
            MaybeMode::Raw => None,
            MaybeMode::As(to) => Some(to.clone()),
        };
        self.votes
            .iter()
            .map(|((record, actor), v)| {
                let decision = match (&rule, v.decision.as_str()) {
                    (Some(to), "maybe") => to.clone(),
                    _ => v.decision.clone(),
                };
                (record.clone(), actor.to_string(), decision)
            })
            .collect()
    }

    /// Hauptgrund eines Ausschlusses: der Grund der Klärung, sonst der gemeinsame Grund der Stimmen.
    /// Nennen die Stimmen verschiedene Gründe, gilt der, der in `order` (Reihenfolge der Kriterien) zuerst steht.
    /// Nannten die ausschließenden Stimmen ohne Klärung verschiedene Hauptgründe? Dann entscheidet in
    /// `exclusion_reason` die Reihenfolge der Kriterien, und der Methodentext nennt die Zahl.
    pub fn reasons_differ(&self, record: &str) -> bool {
        if self.consensus.contains_key(record) {
            return false;
        }
        let named: BTreeSet<&str> = self
            .votes
            .range((record.to_string(), Uuid::nil())..=(record.to_string(), Uuid::max()))
            .filter(|(_, vote)| vote.decision == "exclude")
            .filter_map(|(_, vote)| vote.primary_reason.as_deref())
            .collect();
        named.len() > 1
    }

    pub fn exclusion_reason(&self, record: &str, order: &[String]) -> String {
        if let Some(consensus) = self.consensus.get(record) {
            return consensus.primary_reason.clone().unwrap_or_default();
        }
        let named: BTreeSet<&str> = self
            .votes
            .range((record.to_string(), Uuid::nil())..=(record.to_string(), Uuid::max()))
            .filter(|(_, vote)| vote.decision == "exclude")
            .filter_map(|(_, vote)| vote.primary_reason.as_deref())
            .collect();
        order
            .iter()
            .map(String::as_str)
            .find(|code| named.contains(code))
            .or_else(|| named.iter().next().copied())
            .unwrap_or_default()
            .to_string()
    }

    /// Entscheidung je Record, der ein Votum, einen Konsens oder eine Markierung hat.
    pub fn final_decisions(&self) -> BTreeMap<String, FinalDecision> {
        let mut by_record: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (record, _, decision) in self.stage_votes(&MaybeMode::Stage) {
            by_record.entry(record).or_default().push(decision);
        }
        let keys: BTreeSet<String> =
            by_record.keys().chain(self.consensus.keys()).chain(self.flags.keys()).cloned().collect();
        let min = self.config.min_reviewers.max(0) as usize;
        let rule = self.config.decision_rule.as_str();
        keys.into_iter()
            .map(|record| {
                let votes = by_record.get(&record).cloned().unwrap_or_default();
                let distinct: BTreeSet<&String> = votes.iter().collect();
                let n_votes = votes.len();
                let (decision, status) = if let Some(c) = self.consensus.get(&record) {
                    (Some(c.decision.clone()), "consensus")
                } else if self.flags.contains_key(&record) {
                    (None, "needs_clarification")
                } else if rule == "liberal" && votes.iter().any(|v| v == "include") {
                    (Some("include".to_string()), "liberal")
                } else if distinct.len() > 1 {
                    (None, "disagreement")
                } else {
                    let value = distinct.into_iter().next().cloned();
                    let excluded = value.as_deref() == Some("exclude");
                    let needed = match rule {
                        "liberal" => min.max(2),
                        "single_verified" if self.needs_second_vote(&record, excluded) => 2,
                        "single_verified" => 1,
                        _ => min,
                    };
                    if n_votes < needed {
                        (None, "pending")
                    } else if rule == "single_verified" && n_votes == 1 {
                        (value, "single")
                    } else {
                        (value, "unanimous")
                    }
                };
                (record, FinalDecision { n_votes, decision, status })
            })
            .collect()
    }

    /// Bei `single_verified`: ob die erste Stimme zu diesem Eintrag eine zweite braucht; `excluded`
    /// sagt, ob sie ausschließt. Ohne Angabe zur Prüfung braucht jeder Ausschluss eine zweite.
    pub fn needs_second_vote(&self, record_id: &str, excluded: bool) -> bool {
        let verify = match &self.config.verify {
            Some(v) => v.wants_second(record_id, excluded),
            None => excluded,
        } || self.extended(record_id);
        // Ein KI-Screening darf nur hinzufügen: Schließt es ein, was die erste Stimme ausschließt,
        // entscheidet das nicht die KI, sondern eine zweite Person.
        verify || (excluded && self.config.ai_second_vote && self.ai_includes(record_id))
    }

    /// Ob der Eintrag nur wegen eines KI-Screenings eine zweite Stimme bekam und die zweite Person ihn
    /// wie die KI einschloss: Die KI schließt ihn ein, die Prüfmenge verlangte keine zweite Stimme,
    /// und unter den Stimmen sind ein Ausschluss und ein Einschluss.
    pub fn ai_confirmed(&self, record_id: &str) -> bool {
        self.ai_triggered(record_id)
            && self.ordered_votes(record_id).iter().skip(1).any(|v| self.mapped(v) == "include")
    }

    /// Ob der Eintrag nur wegen eines KI-Screenings eine zweite Stimme braucht oder bekam: Die KI
    /// schließt ihn ein, die Prüfmenge verlangte keine zweite Stimme, und die erste Stimme schließt aus.
    pub fn ai_triggered(&self, record_id: &str) -> bool {
        if self.config.decision_rule != "single_verified" || !self.config.ai_second_vote || !self.ai_includes(record_id)
        {
            return false;
        }
        let covered =
            self.extended(record_id) || self.config.verify.as_ref().is_none_or(|v| v.wants_second(record_id, true));
        !covered && self.ordered_votes(record_id).first().is_some_and(|v| self.mapped(v) == "exclude")
    }

    /// Stimmen zu einem Eintrag in der Reihenfolge, in der entschieden wurde.
    /// Mit Rollen kommt die Stimme der ersten Person zuerst, gleich wann sie abgegeben wurde.
    pub fn ordered_votes(&self, record_id: &str) -> Vec<&VoteInfo> {
        let mut votes: Vec<(&Uuid, &VoteInfo)> =
            self.votes.iter().filter(|((r, _), _)| r == record_id).map(|((_, a), v)| (a, v)).collect();
        let first = |a: &Uuid| self.config.roles.as_ref().is_some_and(|r| r.first.contains(a));
        votes.sort_by_key(|(a, v)| (!first(a), v.order_key()));
        votes.into_iter().map(|(_, v)| v).collect()
    }

    /// Entscheidung einer Stimme nach der Maybe-Regel der Stufe.
    pub(crate) fn mapped(&self, vote: &VoteInfo) -> String {
        match (vote.decision.as_str(), self.config.maybe_as.as_deref()) {
            ("maybe", Some(to)) => to.to_string(),
            (d, _) => d.to_string(),
        }
    }

    /// Ob eine Erweiterung der Prüfmenge diesen Eintrag enthält.
    pub fn extended(&self, record_id: &str) -> bool {
        self.extensions.values().any(|x| x.records.contains(record_id))
    }

    /// Ob ein KI-Screening außerhalb der App diesen Eintrag einschließt.
    pub fn ai_includes(&self, record_id: &str) -> bool {
        self.ai_screenings.values().any(|s| s.decisions.get(record_id).is_some_and(|d| d == "include"))
    }

    /// Ob die Stufe nur eine Stichprobe bewertet: zufällig gezogen oder als Liste vorgegeben.
    pub fn is_sample(&self) -> bool {
        self.config.is_sample()
    }

    /// Ob der Eintrag der Person vorgelegt wird: immer, solange die Stufe nicht geteilt ist, sonst nur
    /// in ihren Teilmengen.
    pub fn responsible(&self, record_id: &str, actor: &Uuid) -> bool {
        (self.config.voters.is_empty() || self.config.voters.contains(actor))
            && self.subsets.as_ref().is_none_or(|s| s.responsible(record_id, actor))
    }

    /// Ob die Person zu diesem Eintrag noch abstimmen soll. Grundlage sind die Stimmen, die auf
    /// diesem Rechner vorliegen; in einer verblindeten Stufe nur die der Person selbst. In einer
    /// geteilten Stufe nur zu Einträgen ihrer Teilmengen.
    pub fn wants_vote_from(&self, record_id: &str, actor: &Uuid) -> bool {
        // Solange die Stufe verblindet ist, zählen nur die eigenen Stimmen, auch dort, wo fremde vorliegen (bei
        // der Leitung): Sonst verriete die Liste der offenen Einträge, was andere schon eingeschlossen haben.
        let blind = self.blind_active();
        let votes: Vec<(&Uuid, &VoteInfo)> = self
            .votes
            .iter()
            .filter(|((r, a), _)| r == record_id && (!blind || a == actor))
            .map(|((_, a), v)| (a, v))
            .collect();
        // Bei „eine Stimme, zweite Person prüft“ verteilen Teilmengen nur die erste Stimme; prüfen kann jede
        // Person, die abstimmt, auch aus einer anderen Teilmenge.
        let checking = self.config.decision_rule == "single_verified" && !votes.is_empty();
        let voter = self.config.voters.is_empty() || self.config.voters.contains(actor);
        if !voter || (!checking && !self.responsible(record_id, actor)) {
            return false;
        }
        if votes.iter().any(|(a, _)| *a == actor) {
            return false;
        }
        // Mit Rollen: Die erste Stimme kommt von den Ersten, die zweite von den Prüfenden.
        if let (Some(roles), "single_verified") = (&self.config.roles, self.config.decision_rule.as_str()) {
            let first = votes.iter().find(|(a, _)| roles.first.contains(a)).map(|(_, v)| *v);
            return match first {
                None => roles.first.contains(actor),
                Some(v) => {
                    roles.second.contains(actor)
                        && votes.len() == 1
                        && self.needs_second_vote(record_id, self.mapped(v) == "exclude")
                }
            };
        }
        let mapped = |v: &VoteInfo| match (&self.config.maybe_as, v.decision.as_str()) {
            (Some(to), "maybe") => to.clone(),
            _ => v.decision.clone(),
        };
        match self.config.decision_rule.as_str() {
            "liberal" => !votes.iter().any(|(_, v)| mapped(v) == "include"),
            "single_verified" => {
                votes.is_empty()
                    || (votes.len() == 1 && self.needs_second_vote(record_id, mapped(votes[0].1) == "exclude"))
            }
            _ => true,
        }
    }
}

pub fn string_list(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        _ => Vec::new(),
    }
}
