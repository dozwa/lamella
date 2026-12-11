//! Teilmengen: Die Leitung teilt die Einträge einer Stufe in gleich große Teile und gibt jedem Teil
//! Personen. Wer zu einem Teil gehört, bekommt dessen Einträge vorgelegt; die anderen nicht.
//!
//! `SubsetsDefined` hält Regel, Zahl der Teile und bei der zufälligen Aufteilung den Seed fest. Welche
//! Einträge in welchem Teil liegen, steht nicht im Ereignis: Es lässt sich aus Regel, Seed und den
//! Einträgen der Stufe auf jedem Rechner gleich nachrechnen ([`divide`]); das Ereignis trägt dazu die
//! Prüfsumme. Das letzte `SubsetsDefined` einer Stufe gilt, `n` gleich 0 hebt die Aufteilung auf.
//! Zuweisungen und Übernahmen nennen die Aufteilung (`split`), für die sie gelten; eine neue
//! Aufteilung beginnt also ohne Personen.
//!
//! `SubsetsAssigned` (Leitung) nennt je Teil die Personen, eine leere Liste nimmt die Zuweisung zurück.
//! Solange die Leitung einen Teil niemandem gegeben hat, übernehmen ihn Reviewer selbst
//! (`SubsetClaimed`). Ohne Server können zwei Personen denselben Teil übernehmen, ohne voneinander zu
//! wissen; dann hat der Teil eine Person mehr, verloren geht nichts.
//!
//! Die Teilmenge entscheidet nur, was jemandem vorgelegt wird ([`StageState::wants_vote_from`]). Eine
//! Stimme außerhalb des eigenen Teils bleibt gültig, und an den Regeln der Stufe ändert sich nichts.

use std::collections::BTreeMap;

use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::catalog::{MAX_SUBSETS, SUBSET_RULES};
use crate::error::{conflict, invalid, not_found, Result};
use crate::event::{sha256_hex, Event};
use crate::forms::FormState;
use crate::projection::{StageConfig, StageState};
use crate::service::{require, Review, MANAGE_ROLES, ROLES, WRITE_ROLES};
use crate::store::RecordKey;
use crate::tr;

/// Aufteilung einer Stufe, wie sie zuletzt festgelegt wurde.
#[derive(Clone, Debug)]
pub struct Subsets {
    pub split: Uuid,
    pub rule: String,
    pub n: usize,
    pub seed: Option<i64>,
    pub digest: String,
    pub by: Uuid,
    pub at: String,
    /// Teil → Personen, die die Leitung genannt hat.
    assigned: BTreeMap<usize, Vec<Uuid>>,
    /// Teil → Personen, die ihn selbst übernommen haben, in der Reihenfolge der Übernahme.
    claimed: BTreeMap<usize, Vec<Uuid>>,
    /// Eintrag → Teil (ab 1). Füllt der Dienst, weil dazu die Einträge der Stufe nötig sind.
    pub of: BTreeMap<String, usize>,
}

impl Subsets {
    /// Baut die Aufteilung aus den Ereignissen einer Stufe, in der Ordnung des Logs.
    pub fn build(events: &[&Event]) -> Option<Subsets> {
        let defined = events.iter().rev().find(|e| e.event_type == "SubsetsDefined")?;
        let n = defined.payload.get("n").and_then(Value::as_i64).unwrap_or(0).max(0) as usize;
        let split = defined.payload_str("split").and_then(|id| Uuid::parse_str(id).ok())?;
        if n == 0 {
            return None;
        }
        let mut out = Subsets {
            split,
            rule: defined.payload_str("rule").unwrap_or("position").to_string(),
            n,
            seed: defined.payload.get("seed").and_then(Value::as_i64),
            digest: defined.payload_str("subsets_sha256").unwrap_or_default().to_string(),
            by: defined.actor_id,
            at: defined.occurred_at.clone(),
            assigned: BTreeMap::new(),
            claimed: BTreeMap::new(),
            of: BTreeMap::new(),
        };
        let split = split.to_string();
        let number =
            |v: &Value| v.get("subset").and_then(Value::as_i64).map(|k| k as usize).filter(|k| (1..=n).contains(k));
        for e in events.iter().filter(|e| e.payload_str("split") == Some(split.as_str())) {
            match e.event_type.as_str() {
                "SubsetsAssigned" => {
                    for item in e.payload.get("assignments").and_then(Value::as_array).into_iter().flatten() {
                        let Some(subset) = number(item) else { continue };
                        let actors: Vec<Uuid> = crate::projection::string_list(item.get("actors"))
                            .iter()
                            .filter_map(|id| Uuid::parse_str(id).ok())
                            .collect();
                        match actors.is_empty() {
                            true => out.assigned.remove(&subset),
                            false => out.assigned.insert(subset, actors),
                        };
                    }
                }
                "SubsetClaimed" => {
                    let Some(subset) = number(&e.payload) else { continue };
                    let people = out.claimed.entry(subset).or_default();
                    people.retain(|a| *a != e.actor_id);
                    if e.payload.get("claimed").and_then(Value::as_bool) == Some(true) {
                        people.push(e.actor_id);
                    }
                }
                _ => {}
            }
        }
        Some(out)
    }

    /// Ob die Leitung den Teil vergeben hat. Dann zählt die Selbstwahl dort nicht.
    pub fn is_assigned(&self, subset: usize) -> bool {
        self.assigned.contains_key(&subset)
    }

    /// Wer den Teil bearbeitet: die von der Leitung Genannten, sonst die, die ihn übernommen haben.
    pub fn members(&self, subset: usize) -> &[Uuid] {
        self.assigned.get(&subset).or_else(|| self.claimed.get(&subset)).map_or(&[], Vec::as_slice)
    }

    /// Ob der Eintrag in einem Teil der Person liegt.
    pub fn responsible(&self, record_id: &str, actor: &Uuid) -> bool {
        self.of.get(record_id).is_none_or(|subset| self.members(*subset).contains(actor))
    }
}

/// Wie viele Personen ein Teil braucht: so viele, wie die Stufe Stimmen je Eintrag verlangt. Bei „eine
/// Stimme, zweite Person prüft“ gilt der Teil nur für die erste Stimme: eine Person.
pub fn capacity(config: &StageConfig) -> usize {
    let min = config.min_reviewers.max(1) as usize;
    match config.decision_rule.as_str() {
        "single_verified" => 1,
        "liberal" => min.max(2),
        _ => min,
    }
}

fn plain(text: &str) -> String {
    text.trim().to_lowercase()
}

/// Schlüssel, nach dem eine Liste von Einträgen sortiert wird: `title`, `author`, `year` (älteste
/// zuerst) oder `year_desc`; Einträge ohne Jahr stehen am Ende. Alles andere lässt die Reihenfolge stehen.
pub fn sort_key(order: &str, r: &RecordKey) -> Option<(i64, String, String, Uuid)> {
    match order {
        "title" => Some((0, plain(&r.title), String::new(), r.id)),
        "author" => Some((0, plain(&r.authors), plain(&r.title), r.id)),
        "year" => Some((r.year.unwrap_or(i64::MAX), plain(&r.title), String::new(), r.id)),
        "year_desc" => Some((r.year.map_or(i64::MAX, |y| -y), plain(&r.title), String::new(), r.id)),
        _ => None,
    }
}

/// Reihenfolgen, in denen sich die Liste einer Stufe zeigen lässt.
pub const ORDERS: [&str; 5] = ["position", "title", "author", "year", "year_desc"];

/// Sortiert Einträge einer Stufe; `position` lässt die Reihenfolge der Stufe stehen.
pub fn sort(rows: &mut [RecordKey], order: &str) {
    if ORDERS[1..].contains(&order) {
        rows.sort_by_cached_key(|r| sort_key(order, r));
    }
}

/// Teilt die Einträge einer Stufe (in ihrer Reihenfolge übergeben) nach der Regel in `n` Teile, die
/// sich in der Größe um höchstens eins unterscheiden. `random` mischt die nach ID sortierten Einträge
/// mit dem Seed; die anderen Regeln schneiden die sortierte Liste in aufeinanderfolgende Stücke.
pub fn divide(mut rows: Vec<RecordKey>, rule: &str, n: usize, seed: Option<i64>) -> Vec<Vec<RecordKey>> {
    match rule {
        "random" => {
            rows.sort_by_key(|r| r.id);
            rows.shuffle(&mut ChaCha8Rng::seed_from_u64(seed.unwrap_or(0) as u64));
        }
        _ => sort(&mut rows, rule),
    }
    let n = n.max(1);
    let total = rows.len();
    let mut rest = rows.into_iter();
    (0..n).map(|k| rest.by_ref().take((k + 1) * total / n - k * total / n).collect()).collect()
}

/// Prüfsumme einer Aufteilung: je Teil die IDs in ihrer Reihenfolge.
pub fn digest(chunks: &[Vec<RecordKey>]) -> String {
    let mut text = String::new();
    for (k, chunk) in chunks.iter().enumerate() {
        for r in chunk {
            text.push_str(&format!("{}:{}\n", k + 1, r.id));
        }
    }
    sha256_hex(text.as_bytes())
}

// ---------------------------------------------------------------- Ansichten

#[derive(Clone, Debug, Serialize)]
pub struct SubsetMember {
    pub actor_id: Uuid,
    pub name: String,
    pub is_me: bool,
    /// Einträge des Teils, zu denen die Person abgestimmt oder extrahiert hat. Fremde Zahlen fehlen in
    /// einer verblindeten Stufe, außer für die Leitung.
    pub done: Option<usize>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SubsetView {
    pub number: usize,
    pub size: usize,
    /// Womit der Teil beginnt und endet (Titel, Name oder Jahr); leer bei `random` und `position`.
    pub first: String,
    pub last: String,
    /// Von der Leitung vergeben; sonst steht der Teil zur Selbstwahl.
    pub assigned: bool,
    pub members: Vec<SubsetMember>,
    pub mine: bool,
    pub can_claim: bool,
    pub can_release: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Person {
    pub actor_id: Uuid,
    pub name: String,
    pub role: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct SubsetsView {
    /// Regel der geltenden Aufteilung; fehlt, wenn die Stufe nicht geteilt ist.
    pub rule: Option<String>,
    pub seed: Option<i64>,
    pub defined_by: String,
    pub defined_at: String,
    pub subsets: Vec<SubsetView>,
    /// So viele Personen braucht ein Teil.
    pub capacity: usize,
    pub n_records: usize,
    pub can_manage: bool,
    pub can_write: bool,
    pub closed: bool,
    /// Wem die Leitung einen Teil geben kann.
    pub people: Vec<Person>,
}

/// Zuweisung der Leitung für einen Teil.
#[derive(Clone, Debug, Deserialize)]
pub struct SubsetAssignment {
    pub subset: usize,
    pub actors: Vec<Uuid>,
}

fn range_label(rule: &str, r: &RecordKey) -> String {
    let short = |text: &str| {
        let text = text.trim();
        match text.chars().count() > 32 {
            true => format!("{}…", text.chars().take(32).collect::<String>().trim_end()),
            false => text.to_string(),
        }
    };
    match rule {
        "title" => short(&r.title),
        "author" => short(r.authors.split([';', ',']).next().unwrap_or_default()),
        "year" => r.year.map(|y| y.to_string()).unwrap_or_default(),
        _ => String::new(),
    }
}

impl Review {
    fn subset_chunks(&self, stage_id: &Uuid, rule: &str, n: usize, seed: Option<i64>) -> Result<Vec<Vec<RecordKey>>> {
        Ok(divide(self.store.stage_keys(stage_id)?, rule, n, seed))
    }

    /// Trägt in den Zustand der Stufe ein, welcher Eintrag in welchem Teil liegt.
    pub(crate) fn with_subsets(&self, mut stage: StageState) -> Result<StageState> {
        let Some((rule, n, seed)) = stage.subsets.as_ref().map(|s| (s.rule.clone(), s.n, s.seed)) else {
            return Ok(stage);
        };
        let chunks = self.subset_chunks(&stage.config.id, &rule, n, seed)?;
        if let Some(subsets) = stage.subsets.as_mut() {
            for (k, chunk) in chunks.iter().enumerate() {
                subsets.of.extend(chunk.iter().map(|r| (r.id.to_string(), k + 1)));
            }
        }
        Ok(stage)
    }

    /// Zahl der Einträge je Person und Teil, zu denen sie abgestimmt oder (Formular-Stufe) abgeschlossen hat.
    fn subset_work(&self, stage: &StageState) -> Result<BTreeMap<(usize, Uuid), usize>> {
        let Some(subsets) = &stage.subsets else { return Ok(BTreeMap::new()) };
        let worked: Vec<(String, Uuid)> = match stage.config.form_id {
            Some(_) => {
                let values = FormState::build(&self.store.stage_events(&stage.config.id)?);
                values.values.iter().filter(|(_, v)| !v.is_empty()).map(|(key, _)| key.clone()).collect()
            }
            None => stage.votes.keys().cloned().collect(),
        };
        let mut out = BTreeMap::new();
        for (record, actor) in worked {
            if let Some(subset) = subsets.of.get(&record) {
                *out.entry((*subset, actor)).or_default() += 1;
            }
        }
        Ok(out)
    }

    /// Aufteilung einer Stufe für die Oberfläche: Teile, Personen und was die eigene Person tun kann.
    pub fn subsets(&self, stage_id: &Uuid) -> Result<SubsetsView> {
        let state = self.state()?;
        let role = require(&state, &self.me.actor_id, &ROLES)?;
        let stage = self.stage_state(stage_id)?;
        let me = self.me.actor_id;
        let can_manage = MANAGE_ROLES.contains(&role);
        let can_write = WRITE_ROLES.contains(&role);
        let capacity = capacity(&stage.config);
        let mut people = Vec::new();
        for member in state.members.values().filter(|m| WRITE_ROLES.contains(&m.role.as_str())) {
            people.push(Person {
                actor_id: member.actor_id,
                name: self.name_of(&member.actor_id)?,
                role: member.role.clone(),
            });
        }
        people.sort_by_key(|p| (p.name.to_lowercase(), p.actor_id));
        let mut view = SubsetsView {
            rule: None,
            seed: None,
            defined_by: String::new(),
            defined_at: String::new(),
            subsets: Vec::new(),
            capacity,
            n_records: stage.config.n_records.max(0) as usize,
            can_manage,
            can_write,
            closed: stage.closed,
            people,
        };
        let Some(subsets) = &stage.subsets else { return Ok(view) };
        let work = self.subset_work(&stage)?;
        let sees_all = can_manage || !stage.blind_active();
        let chunks = self.subset_chunks(stage_id, &subsets.rule, subsets.n, subsets.seed)?;
        for (k, chunk) in chunks.iter().enumerate() {
            let number = k + 1;
            let assigned = subsets.is_assigned(number);
            let ids = subsets.members(number);
            let mine = ids.contains(&me);
            let mut members = Vec::new();
            for actor in ids {
                let done = work.get(&(number, *actor)).copied().unwrap_or(0);
                members.push(SubsetMember {
                    actor_id: *actor,
                    name: self.name_of(actor)?,
                    is_me: *actor == me,
                    done: (sees_all || *actor == me).then_some(done),
                });
            }
            let open = can_write && !stage.closed && !assigned;
            view.subsets.push(SubsetView {
                number,
                size: chunk.len(),
                first: chunk.first().map(|r| range_label(&subsets.rule, r)).unwrap_or_default(),
                last: chunk.last().map(|r| range_label(&subsets.rule, r)).unwrap_or_default(),
                assigned,
                mine,
                can_claim: open && !mine && ids.len() < capacity,
                can_release: open && mine && !work.contains_key(&(number, me)),
                members,
            });
        }
        view.rule = Some(subsets.rule.clone());
        view.seed = subsets.seed;
        view.defined_by = self.name_of(&subsets.by)?;
        view.defined_at = subsets.at.clone();
        Ok(view)
    }

    fn open_stage_for_subsets(&self, stage_id: &Uuid, allowed: &[&str]) -> Result<StageState> {
        require(&self.state()?, &self.me.actor_id, allowed)?;
        let stage = self.stage_state(stage_id)?;
        if stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        Ok(stage)
    }

    /// Teilt die Stufe nach einer Regel in `n` Teile. `n` gleich 0 hebt die Aufteilung auf. Eine neue
    /// Aufteilung ersetzt die alte samt ihren Zuweisungen; abgegebene Stimmen bleiben.
    pub fn define_subsets(&self, stage_id: &Uuid, rule: &str, n: i64, seed: Option<i64>) -> Result<SubsetsView> {
        let stage = self.open_stage_for_subsets(stage_id, &MANAGE_ROLES)?;
        if n == 0 {
            if stage.subsets.is_none() {
                return Err(invalid(tr!("Die Stufe ist nicht aufgeteilt.")));
            }
            let payload = json!({ "split": Uuid::new_v4(), "rule": "position", "n": 0 });
            self.append("SubsetsDefined", Some(*stage_id), payload)?;
            return self.subsets(stage_id);
        }
        if !SUBSET_RULES.contains(&rule) {
            return Err(invalid(tr!("Unbekannte Regel für die Aufteilung.")));
        }
        if !(2..=MAX_SUBSETS).contains(&n) {
            return Err(invalid(tr!("Eine Stufe hat zwischen 2 und {} Teilmengen.", MAX_SUBSETS)));
        }
        if n > stage.config.n_records {
            return Err(invalid(tr!("Die Stufe hat weniger Einträge als Teilmengen.")));
        }
        if seed.is_some_and(|s| s < 0) {
            return Err(invalid(tr!("Der Seed ist eine ganze Zahl ab 0.")));
        }
        let seed = match rule {
            "random" => Some(seed.unwrap_or_else(|| rand::thread_rng().gen_range(1..2_147_483_647))),
            _ => None,
        };
        let chunks = self.subset_chunks(stage_id, rule, n as usize, seed)?;
        let mut payload = json!({
            "split": Uuid::new_v4(), "rule": rule, "n": n, "subsets_sha256": digest(&chunks),
            "sizes": chunks.iter().map(Vec::len).collect::<Vec<_>>(),
        });
        if let Some(seed) = seed {
            payload["seed"] = json!(seed);
        }
        self.append("SubsetsDefined", Some(*stage_id), payload)?;
        self.subsets(stage_id)
    }

    /// Gibt Teilen Personen. Eine leere Liste nimmt die Zuweisung zurück; der Teil steht dann wieder
    /// zur Selbstwahl.
    pub fn assign_subsets(&self, stage_id: &Uuid, assignments: &[SubsetAssignment]) -> Result<SubsetsView> {
        let stage = self.open_stage_for_subsets(stage_id, &MANAGE_ROLES)?;
        let subsets = stage.subsets.as_ref().ok_or_else(|| invalid(tr!("Die Stufe ist nicht aufgeteilt.")))?;
        let state = self.state()?;
        if assignments.is_empty() {
            return Err(invalid(tr!("Es ist keine Teilmenge genannt.")));
        }
        for a in assignments {
            if !(1..=subsets.n).contains(&a.subset) {
                return Err(not_found(tr!("Die Teilmenge {} gibt es nicht.", a.subset)));
            }
            for actor in &a.actors {
                let role = state.members.get(actor).map(|m| m.role.as_str());
                if !role.is_some_and(|r| WRITE_ROLES.contains(&r)) {
                    return Err(invalid(tr!("Eine Teilmenge bekommt nur, wer im Review abstimmen darf.")));
                }
            }
        }
        let list: Vec<Value> = assignments.iter().map(|a| json!({ "subset": a.subset, "actors": a.actors })).collect();
        self.append("SubsetsAssigned", Some(*stage_id), json!({ "split": subsets.split, "assignments": list }))?;
        self.subsets(stage_id)
    }

    /// Verteilt die genannten Personen reihum auf alle Teile, je Teil so viele, wie die Stufe Stimmen braucht.
    pub fn distribute_subsets(&self, stage_id: &Uuid, actors: &[Uuid]) -> Result<SubsetsView> {
        let stage = self.open_stage_for_subsets(stage_id, &MANAGE_ROLES)?;
        let subsets = stage.subsets.as_ref().ok_or_else(|| invalid(tr!("Die Stufe ist nicht aufgeteilt.")))?;
        if actors.is_empty() {
            return Err(invalid(tr!("Wähle mindestens eine Person.")));
        }
        let each = capacity(&stage.config).min(actors.len());
        let assignments: Vec<SubsetAssignment> = (0..subsets.n)
            .map(|k| SubsetAssignment {
                subset: k + 1,
                actors: (0..each).map(|j| actors[(k * each + j) % actors.len()]).collect(),
            })
            .collect();
        self.assign_subsets(stage_id, &assignments)
    }

    /// Übernimmt einen Teil, den die Leitung niemandem gegeben hat, oder gibt ihn wieder ab.
    pub fn claim_subset(&self, stage_id: &Uuid, subset: usize, claimed: bool) -> Result<SubsetsView> {
        let stage = self.open_stage_for_subsets(stage_id, &WRITE_ROLES)?;
        let subsets = stage.subsets.as_ref().ok_or_else(|| invalid(tr!("Die Stufe ist nicht aufgeteilt.")))?;
        if !(1..=subsets.n).contains(&subset) {
            return Err(not_found(tr!("Die Teilmenge {} gibt es nicht.", subset)));
        }
        if subsets.is_assigned(subset) {
            return Err(conflict(tr!("Die Leitung hat die Teilmenge {} vergeben.", subset)));
        }
        let me = self.me.actor_id;
        let members = subsets.members(subset);
        match (claimed, members.contains(&me)) {
            (true, true) => return Err(conflict(tr!("Du hast die Teilmenge {} schon übernommen.", subset))),
            (false, false) => return Err(conflict(tr!("Du hast die Teilmenge {} nicht übernommen.", subset))),
            (true, false) if members.len() >= capacity(&stage.config) => {
                return Err(conflict(tr!("Die Teilmenge {} ist schon voll besetzt.", subset)));
            }
            (false, true) if self.subset_work(&stage)?.contains_key(&(subset, me)) => {
                return Err(conflict(tr!(
                    "Du hast in der Teilmenge {} schon gearbeitet. Abgeben kann sie jetzt nur noch die Leitung, indem sie sie jemandem zuweist.",
                    subset
                )));
            }
            _ => {}
        }
        let payload = json!({ "split": subsets.split, "subset": subset, "claimed": claimed });
        self.append("SubsetClaimed", Some(*stage_id), payload)?;
        self.subsets(stage_id)
    }
}
