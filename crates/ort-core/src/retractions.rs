//! Zurückgezogene und korrigierte Studien erkennen (#8).
//!
//! Die DOIs der eingeschlossenen Quellen, auf Wunsch aller Einträge, werden gegen Crossref abgeglichen;
//! Crossref führt dort auch die Daten von Retraction Watch. Gesendet wird in der App, der Kern baut die
//! Anfrage ([`Review::retraction_request`]) und hält das Ergebnis fest.
//!
//! - `RetractionCheckRecorded` (Hauptkette, nur Leitung): eine Prüfung mit Umfang, Zahlen und allen Hinweisen
//!   (Rückzug, Korrektur, Expression of Concern …), die Crossref zu einem Eintrag führt. Bei `included` nennt
//!   sie die geprüften Einträge, bei `all` die Importe, deren Einträge geprüft sind.
//! - `RetractionReviewed` (Hauptkette, nur Leitung): die Entscheidung über einen Hinweis, mit Begründung. Sie
//!   ist ein Vermerk: Abgeschlossene Stufen und die Zahlen des Flussdiagramms ändern sich nicht.
//!
//! Hinweise verschwinden nicht wieder: Es gilt die Vereinigung aller Prüfungen. Einträge ohne DOI lassen
//! sich nicht prüfen und werden nur ausgewiesen. Die Gate-Prüfung `no_unreviewed_retractions` verlangt, dass
//! jeder Eintrag der eingeschlossenen Quellen mit DOI von einer Prüfung erfasst ist und über jeden
//! schwerwiegenden Hinweis ([`is_serious`]) entschieden wurde; kommt bei einem Update eine Quelle dazu, ist
//! sie wieder offen.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::catalog::MAX_LABEL;
use crate::error::{invalid, not_found, Result};
use crate::event::Event;
use crate::import::normalize_doi;
use crate::projection::order_key;
use crate::service::{require, Review, MANAGE_ROLES, ROLES};
use crate::sources;
use crate::store::RecordRow;
use crate::tr;

pub const RETRACTION_TYPES: [&str; 2] = ["RetractionCheckRecorded", "RetractionReviewed"];
/// Was eine Prüfung abgleicht: die Einträge der eingeschlossenen Quellen oder alle Einträge.
pub const SCOPES: [&str; 2] = ["included", "all"];
/// Wie die Leitung mit einem Hinweis umgeht.
pub const DECISIONS: [&str; 3] = ["kept", "set_aside", "mismatch"];
pub const SOURCE: &str = "crossref";
/// Höchstzahl der Hinweise und der genannten Einträge in einer Prüfung.
pub const MAX_NOTICES: usize = 5_000;
pub const MAX_CHECKED: usize = 20_000;
/// Arten, über die die Leitung entscheiden muss. Korrekturen und Nachträge werden gezeigt, sperren aber nichts.
const SERIOUS: [&str; 5] = ["retraction", "partial_retraction", "withdrawal", "removal", "expression_of_concern"];

/// Art eines Hinweises in einheitlicher Schreibweise (`expression-of-concern` → `expression_of_concern`).
pub fn kind_key(kind: &str) -> String {
    let key: String =
        kind.trim().to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    key.chars().take(40).collect()
}

pub fn is_serious(kind: &str) -> bool {
    SERIOUS.contains(&kind)
}

/// Bezeichnung einer Art; unbekannte behalten die Bezeichnung von Crossref.
pub fn kind_label(kind: &str, label: &str) -> String {
    match kind {
        "retraction" => tr!("Rückzug"),
        "partial_retraction" => tr!("Teilweiser Rückzug"),
        "withdrawal" => tr!("Rücknahme"),
        "removal" => tr!("Entfernung"),
        "expression_of_concern" => tr!("Expression of Concern"),
        "correction" | "corrigendum" => tr!("Korrektur"),
        "erratum" => tr!("Erratum"),
        "addendum" => tr!("Nachtrag"),
        "new_version" => tr!("Neue Version"),
        _ if !label.trim().is_empty() => label.trim().to_string(),
        _ => kind.to_string(),
    }
}

pub fn decision_label(decision: &str) -> String {
    match decision {
        "kept" => tr!("bleibt eingeschlossen"),
        "set_aside" => tr!("in der Synthese nicht berücksichtigt"),
        "mismatch" => tr!("betrifft diese Quelle nicht"),
        _ => tr!("noch nicht entschieden"),
    }
}

// ---------------------------------------------------------------- Projektion

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Notice {
    pub record_id: Uuid,
    pub doi: String,
    /// DOI des Hinweises selbst (der Rückzugsnotiz, der Korrektur).
    pub notice_doi: String,
    pub kind: String,
    pub label: String,
    /// Wer den Hinweis bei Crossref führt: `publisher` oder `retraction-watch`.
    pub source: String,
    /// Datum des Hinweises (`JJJJ-MM-TT`) oder leer.
    pub date: String,
    /// Wann eine Prüfung ihn zuerst fand.
    pub found_at: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Check {
    pub id: Uuid,
    pub at: String,
    pub by: Uuid,
    pub scope: String,
    pub n_checked: i64,
    pub n_without_doi: i64,
    /// DOIs, die Crossref nicht kennt (etwa von DataCite).
    pub n_unknown: i64,
    pub n_notices: i64,
    #[serde(skip)]
    pub records: BTreeSet<Uuid>,
    #[serde(skip)]
    pub batches: BTreeSet<Uuid>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Decision {
    pub decision: String,
    pub note: String,
    pub by: Uuid,
    pub at: String,
}

type NoticeKey = (Uuid, String);

#[derive(Clone, Debug, Default)]
pub struct Retractions {
    pub checks: Vec<Check>,
    pub notices: BTreeMap<NoticeKey, Notice>,
    pub decisions: BTreeMap<NoticeKey, Decision>,
}

fn ids(value: Option<&Value>) -> BTreeSet<Uuid> {
    let list = value.and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    list.iter().filter_map(|v| v.as_str().and_then(|s| Uuid::parse_str(s).ok())).collect()
}

impl Retractions {
    pub fn build(events: &[Event]) -> Retractions {
        let mut sorted: Vec<&Event> =
            events.iter().filter(|e| RETRACTION_TYPES.contains(&e.event_type.as_str())).collect();
        sorted.sort_by(|a, b| order_key(a).cmp(&order_key(b)));
        let mut out = Retractions::default();
        for e in sorted {
            let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
            let number = |key: &str| e.payload.get(key).and_then(Value::as_i64).unwrap_or(0);
            if e.event_type == "RetractionReviewed" {
                let Ok(record) = Uuid::parse_str(&text(&e.payload, "record_id")) else { continue };
                out.decisions.insert(
                    (record, text(&e.payload, "notice_doi")),
                    Decision {
                        decision: text(&e.payload, "decision"),
                        note: text(&e.payload, "note"),
                        by: e.actor_id,
                        at: e.occurred_at.clone(),
                    },
                );
                continue;
            }
            let Ok(id) = Uuid::parse_str(&text(&e.payload, "check")) else { continue };
            let notices = e.payload.get("notices").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
            for n in notices {
                let Ok(record_id) = Uuid::parse_str(&text(n, "record_id")) else { continue };
                let notice_doi = text(n, "notice_doi");
                let notice = Notice {
                    record_id,
                    doi: text(n, "doi"),
                    notice_doi: notice_doi.clone(),
                    kind: text(n, "type"),
                    label: text(n, "label"),
                    source: text(n, "source"),
                    date: text(n, "date"),
                    found_at: e.occurred_at.clone(),
                };
                // Der erste Hinweis bleibt, außer ein späterer wiegt schwerer: Aus einer Korrektur kann ein
                // Rückzug werden, und der braucht eine Entscheidung.
                match out.notices.get_mut(&(record_id, notice_doi.clone())) {
                    Some(known) if is_serious(&notice.kind) && !is_serious(&known.kind) => *known = notice,
                    Some(_) => {}
                    None => {
                        out.notices.insert((record_id, notice_doi), notice);
                    }
                }
            }
            out.checks.push(Check {
                id,
                at: e.occurred_at.clone(),
                by: e.actor_id,
                scope: text(&e.payload, "scope"),
                n_checked: number("n_checked"),
                n_without_doi: number("n_without_doi"),
                n_unknown: number("n_unknown"),
                n_notices: notices.len() as i64,
                records: ids(e.payload.get("records")),
                batches: ids(e.payload.get("batches")),
            });
        }
        out
    }

    /// Hat eine Prüfung diesen Eintrag erfasst?
    pub fn covered(&self, record: &RecordRow) -> bool {
        self.checks.iter().any(|c| c.records.contains(&record.id) || c.batches.contains(&record.batch_id))
    }

    /// Schwerwiegende Hinweise zu diesen Einträgen, über die noch nicht entschieden ist.
    pub fn open(&self, records: &BTreeSet<Uuid>) -> usize {
        self.notices
            .iter()
            .filter(|(key, n)| records.contains(&key.0) && is_serious(&n.kind) && !self.decisions.contains_key(*key))
            .count()
    }
}

// ---------------------------------------------------------------- Anfrage und Ergebnis

/// Was die App bei Crossref abfragt.
#[derive(Clone, Debug, Serialize)]
pub struct RetractionRequest {
    pub scope: String,
    /// Jede DOI einmal, in normalisierter Schreibweise.
    pub dois: Vec<String>,
    pub n_without_doi: i64,
}

/// Ein Hinweis, wie Crossref ihn im Feld `updated-by` führt.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Update {
    pub doi: String,
    pub kind: String,
    pub label: String,
    pub source: String,
    pub date: String,
}

/// Antwort zu einer DOI: bei Crossref verzeichnet oder nicht, und die Hinweise dazu.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct DoiAnswer {
    pub doi: String,
    pub found: bool,
    pub updates: Vec<Update>,
}

#[derive(Clone, Debug, Serialize)]
pub struct NoticeRow {
    #[serde(flatten)]
    pub notice: Notice,
    pub kind_label: String,
    pub title: String,
    pub authors: String,
    pub year: Option<i64>,
    /// Gehört der Eintrag zu einer eingeschlossenen Quelle?
    pub included: bool,
    pub serious: bool,
    pub decision: Option<Decision>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Brief {
    pub record_id: Uuid,
    pub title: String,
    pub authors: String,
    pub year: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RetractionsView {
    pub can_check: bool,
    pub checks: Vec<Check>,
    pub rows: Vec<NoticeRow>,
    /// Einträge der eingeschlossenen Quellen.
    pub n_included: i64,
    /// Alle aktiven Einträge (ohne entfernte Dubletten): der Umfang von „Alle Einträge prüfen“.
    pub n_records: i64,
    /// Davon ohne DOI: nicht prüfbar.
    pub without_doi: Vec<Brief>,
    /// Davon mit DOI, aber von keiner Prüfung erfasst.
    pub unchecked: Vec<Brief>,
    /// Schwerwiegende Hinweise zu eingeschlossenen Quellen ohne Entscheidung.
    pub open: i64,
}

/// Was die Gate-Prüfung `no_unreviewed_retractions` wissen muss.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RetractionFacts {
    pub checked: bool,
    pub unchecked: i64,
    pub open: i64,
}

fn brief(r: &RecordRow) -> Brief {
    Brief { record_id: r.id, title: r.title.clone(), authors: r.authors.clone(), year: r.year }
}

fn date_ok(text: &str) -> bool {
    text.is_empty() || crate::catalog::is_date(text)
}

impl Review {
    pub(crate) fn retraction_state(&self) -> Result<Retractions> {
        Ok(Retractions::build(&self.store.events_of_types(&RETRACTION_TYPES)?))
    }

    /// Einträge der eingeschlossenen Quellen: bei einem Bündel alle seine Einträge.
    fn included_records(&self) -> Result<Vec<RecordRow>> {
        let units = sources::units(&self.selection()?.included, &self.studies()?);
        let wanted: BTreeSet<Uuid> = units.iter().flat_map(|u| u.records.iter().copied()).collect();
        Ok(self
            .store
            .records_where("ORDER BY title, id", &[])?
            .into_iter()
            .filter(|r| wanted.contains(&r.id))
            .collect())
    }

    fn retraction_targets(&self, scope: &str) -> Result<Vec<RecordRow>> {
        match scope {
            "included" => self.included_records(),
            "all" => self.active_records(),
            _ => Err(invalid(tr!("Unbekannter Umfang der Prüfung: {}", scope))),
        }
    }

    /// Die DOIs, die eine Prüfung dieses Umfangs bei Crossref abfragt.
    pub fn retraction_request(&self, scope: &str) -> Result<RetractionRequest> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        let targets = self.retraction_targets(scope)?;
        if targets.is_empty() {
            return Err(invalid(match scope {
                "included" => tr!("Es gibt noch keine eingeschlossenen Quellen, die sich prüfen ließen."),
                _ => tr!("Es gibt noch keine Einträge, die sich prüfen ließen."),
            }));
        }
        let dois: BTreeSet<String> = targets.iter().map(|r| normalize_doi(&r.doi)).filter(|d| !d.is_empty()).collect();
        if dois.len() > MAX_CHECKED {
            return Err(invalid(tr!("Eine Prüfung gleicht höchstens {} DOIs ab.", MAX_CHECKED)));
        }
        Ok(RetractionRequest {
            scope: scope.to_string(),
            n_without_doi: targets.iter().filter(|r| normalize_doi(&r.doi).is_empty()).count() as i64,
            dois: dois.into_iter().collect(),
        })
    }

    /// Hält das Ergebnis einer Prüfung fest. Zu jeder DOI des Umfangs braucht es eine Antwort; sonst wäre
    /// offen, was die Prüfung erfasst hat.
    pub fn record_retraction_check(&self, scope: &str, answers: &[DoiAnswer]) -> Result<Check> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        let targets = self.retraction_targets(scope)?;
        let by_doi: BTreeMap<String, &DoiAnswer> = answers.iter().map(|a| (normalize_doi(&a.doi), a)).collect();
        let (mut checked, mut unknown, mut without) = (Vec::new(), 0i64, 0i64);
        let mut notices = Vec::new();
        for record in &targets {
            let doi = normalize_doi(&record.doi);
            if doi.is_empty() {
                without += 1;
                continue;
            }
            let answer = by_doi
                .get(&doi)
                .ok_or_else(|| invalid(tr!("Die Prüfung ist unvollständig: Zu {} gibt es keine Antwort.", doi)))?;
            checked.push(record.id.to_string());
            if !answer.found {
                unknown += 1;
                continue;
            }
            let mut seen = BTreeSet::new();
            // Nennt die Antwort einen Hinweis zweimal, gilt die schwerere Art.
            let mut updates: Vec<&Update> = answer.updates.iter().collect();
            updates.sort_by_key(|u| !is_serious(&kind_key(&u.kind)));
            for update in updates {
                let (notice_doi, kind) = (normalize_doi(&update.doi), kind_key(&update.kind));
                if notice_doi.is_empty() || kind.is_empty() || !seen.insert(notice_doi.clone()) {
                    continue;
                }
                notices.push(json!({
                    "record_id": record.id.to_string(),
                    "doi": doi,
                    "notice_doi": notice_doi,
                    "type": kind,
                    "label": update.label.trim().chars().take(MAX_LABEL).collect::<String>(),
                    "source": update.source.trim().chars().take(MAX_LABEL).collect::<String>(),
                    "date": if date_ok(&update.date) { update.date.as_str() } else { "" },
                }));
            }
        }
        if notices.len() > MAX_NOTICES {
            return Err(invalid(tr!("Eine Prüfung hält höchstens {} Hinweise fest.", MAX_NOTICES)));
        }
        let (records, batches) = match scope {
            // Bei allen Einträgen stehen die Importe für die Einträge: Die Liste bliebe sonst sehr lang.
            "all" => {
                let batches: BTreeSet<String> = targets.iter().map(|r| r.batch_id.to_string()).collect();
                (Vec::new(), batches.into_iter().collect::<Vec<_>>())
            }
            _ => (checked.clone(), Vec::new()),
        };
        let id = Uuid::new_v4();
        self.append(
            "RetractionCheckRecorded",
            None,
            json!({
                "check": id.to_string(),
                "source": SOURCE,
                "scope": scope,
                "records": records,
                "batches": batches,
                "n_checked": checked.len() as i64 - unknown,
                "n_without_doi": without,
                "n_unknown": unknown,
                "notices": notices,
            }),
        )?;
        let state = self.retraction_state()?;
        state.checks.into_iter().find(|c| c.id == id).ok_or_else(|| not_found(tr!("Prüfung nicht gefunden.")))
    }

    /// Entscheidung der Leitung über einen Hinweis, mit Begründung. Eine spätere ersetzt die frühere.
    pub fn review_retraction(&self, record_id: &Uuid, notice_doi: &str, decision: &str, note: &str) -> Result<()> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        if !self.retraction_state()?.notices.contains_key(&(*record_id, notice_doi.to_string())) {
            return Err(not_found(tr!("Diesen Hinweis hat keine Prüfung gefunden.")));
        }
        if note.trim().is_empty() {
            return Err(invalid(tr!("Die Entscheidung braucht eine Begründung.")));
        }
        self.append(
            "RetractionReviewed",
            None,
            json!({"record_id": record_id.to_string(), "notice_doi": notice_doi, "decision": decision, "note": note.trim()}),
        )?;
        Ok(())
    }

    pub(crate) fn retraction_facts(&self) -> Result<RetractionFacts> {
        let state = self.retraction_state()?;
        let included = self.included_records()?;
        let ids: BTreeSet<Uuid> = included.iter().map(|r| r.id).collect();
        Ok(RetractionFacts {
            checked: !state.checks.is_empty(),
            unchecked: included.iter().filter(|r| !normalize_doi(&r.doi).is_empty() && !state.covered(r)).count()
                as i64,
            open: state.open(&ids) as i64,
        })
    }

    /// Prüfungen, Hinweise und was bei den eingeschlossenen Quellen noch offen ist.
    pub fn retractions(&self) -> Result<RetractionsView> {
        let review = self.state()?;
        require(&review, &self.me.actor_id, &ROLES)?;
        let state = self.retraction_state()?;
        let included = self.included_records()?;
        let ids: BTreeSet<Uuid> = included.iter().map(|r| r.id).collect();
        let all: BTreeMap<Uuid, RecordRow> =
            self.store.records_where("", &[])?.into_iter().map(|r| (r.id, r)).collect();
        let mut rows: Vec<NoticeRow> = state
            .notices
            .iter()
            .map(|(key, notice)| {
                let record = all.get(&notice.record_id);
                NoticeRow {
                    kind_label: kind_label(&notice.kind, &notice.label),
                    title: record.map(|r| r.title.clone()).unwrap_or_default(),
                    authors: record.map(|r| r.authors.clone()).unwrap_or_default(),
                    year: record.and_then(|r| r.year),
                    included: ids.contains(&notice.record_id),
                    serious: is_serious(&notice.kind),
                    decision: state.decisions.get(key).cloned(),
                    notice: notice.clone(),
                }
            })
            .collect();
        // Erst was eine Entscheidung braucht, dann Eingeschlossene, dann nach Titel
        rows.sort_by_key(|r| {
            (!(r.serious && r.included && r.decision.is_none()), !r.included, !r.serious, r.title.clone())
        });
        let role = review.members.get(&self.me.actor_id).map(|m| m.role.as_str()).unwrap_or_default();
        Ok(RetractionsView {
            can_check: MANAGE_ROLES.contains(&role),
            open: state.open(&ids) as i64,
            n_included: included.len() as i64,
            n_records: self.active_records()?.len() as i64,
            without_doi: included.iter().filter(|r| normalize_doi(&r.doi).is_empty()).map(brief).collect(),
            unchecked: included
                .iter()
                .filter(|r| !normalize_doi(&r.doi).is_empty() && !state.covered(r))
                .map(brief)
                .collect(),
            checks: state.checks,
            rows,
        })
    }
}

// ---------------------------------------------------------------- Bericht

pub(crate) fn local_date(iso: &str) -> String {
    let day = &iso[..iso.len().min(10)];
    let parts: Vec<&str> = day.split('-').collect();
    match parts.as_slice() {
        [y, m, d] => tr!("{}.{}.{}", d, m, y),
        _ => day.to_string(),
    }
}

/// Abschnitt des Methodentexts. Ohne Prüfung steht dort nur etwas, wenn der Ablauf eine verlangt.
pub(crate) fn methods_text(view: &RetractionsView, asked: bool) -> String {
    let Some(last) = view.checks.last() else {
        return match asked {
            true => tr!("\n## Rückzüge und Korrekturen\n\nEine Prüfung der eingeschlossenen Quellen auf Rückzüge steht noch aus.\n"),
            false => String::new(),
        };
    };
    let mut out = tr!("\n## Rückzüge und Korrekturen\n\n");
    out.push_str(&match view.checks.len() {
        1 => tr!(
            "Am {} wurden die DOIs gegen Crossref abgeglichen, das auch die Daten von Retraction Watch führt. ",
            local_date(&last.at)
        ),
        n => tr!(
            "Die DOIs wurden {}-mal gegen Crossref abgeglichen, das auch die Daten von Retraction Watch führt, zuletzt am {}. ",
            n,
            local_date(&last.at)
        ),
    });
    out.push_str(&match last.scope.as_str() {
        "all" => tr!("Die letzte Prüfung umfasste alle Einträge mit DOI ({}); ", last.n_checked + last.n_unknown),
        _ => tr!(
            "Die letzte Prüfung umfasste die Einträge der eingeschlossenen Quellen mit DOI ({}); ",
            last.n_checked + last.n_unknown
        ),
    });
    out.push_str(&tr!("{} dieser DOIs waren bei Crossref nicht verzeichnet. ", last.n_unknown));
    out.push_str(&tr!(
        "Von den {} Einträgen der eingeschlossenen Quellen hatten {} keine DOI und ließen sich nicht prüfen",
        view.n_included,
        view.without_doi.len()
    ));
    out.push_str(&match view.unchecked.len() {
        0 => ". ".to_string(),
        n => tr!("; {} mit DOI hat noch keine Prüfung erfasst. ", n),
    });
    let included: Vec<&NoticeRow> = view.rows.iter().filter(|r| r.included).collect();
    if included.is_empty() {
        out.push_str(&tr!("Zu den eingeschlossenen Quellen führt Crossref keinen Rückzug, keine Korrektur und keine Expression of Concern.\n"));
        return out;
    }
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for row in &included {
        *kinds.entry(row.kind_label.clone()).or_default() += 1;
    }
    let counted: Vec<String> = kinds.iter().map(|(label, n)| format!("{label}: {n}")).collect();
    out.push_str(&tr!("Zu den eingeschlossenen Quellen führt Crossref diese Hinweise: {}. ", counted.join(", ")));
    out.push_str(&tr!("Über Rückzüge und Expressions of Concern hat die Leitung je Quelle entschieden; Korrekturen sind nur aufgeführt.\n\n"));
    for row in included.iter().filter(|r| r.serious) {
        let year = row.year.map(|y| format!(" ({y})")).unwrap_or_default();
        let author = row.authors.split([';', ',']).next().unwrap_or_default().trim();
        let when =
            if row.notice.date.is_empty() { String::new() } else { format!(", {}", local_date(&row.notice.date)) };
        let decided = match &row.decision {
            Some(d) => {
                format!("{}: {}", decision_label(&d.decision), d.note.split_whitespace().collect::<Vec<_>>().join(" "))
            }
            None => decision_label(""),
        };
        out.push_str(&format!(
            "- {author}{year}, {}: {}{when} (https://doi.org/{}). {decided}\n",
            row.title, row.kind_label, row.notice.notice_doi
        ));
    }
    out
}

/// Alle Hinweise als Tabelle, eine Zeile je Hinweis.
pub(crate) fn csv(view: &RetractionsView) -> String {
    let line =
        |cells: Vec<String>| cells.iter().map(|c| crate::service::csv_field(c)).collect::<Vec<_>>().join(",") + "\n";
    let head = [
        "record_id",
        "authors",
        "year",
        "title",
        "doi",
        "type",
        "label",
        "notice_doi",
        "notice_date",
        "source",
        "found_at",
        "included",
        "decision",
        "note",
        "decided_at",
    ];
    let mut out = line(head.map(String::from).into());
    for row in &view.rows {
        let n = &row.notice;
        let decision = row.decision.as_ref();
        out.push_str(&line(vec![
            n.record_id.to_string(),
            row.authors.clone(),
            row.year.map(|y| y.to_string()).unwrap_or_default(),
            row.title.clone(),
            n.doi.clone(),
            n.kind.clone(),
            n.label.clone(),
            n.notice_doi.clone(),
            n.date.clone(),
            n.source.clone(),
            n.found_at.clone(),
            if row.included { "yes" } else { "no" }.to_string(),
            decision.map(|d| d.decision.clone()).unwrap_or_default(),
            decision.map(|d| d.note.clone()).unwrap_or_default(),
            decision.map(|d| d.at.clone()).unwrap_or_default(),
        ]));
    }
    out
}
