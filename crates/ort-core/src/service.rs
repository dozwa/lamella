//! Fachlogik eines Reviews. Port von `backend/reviews/services.py` samt den Rechte- und
//! Verblindungsprüfungen aus `api.py`: Sie werden hier erzwungen, nicht in der Oberfläche.
//!
//! Alle Entscheidungen werden als Ereignisse angehängt; gelesen wird aus den Projektionen.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use rand::seq::index::sample;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::agreement::{self, Alpha, CohenPair, Estimate, Metric, Percent};
use crate::canonical::to_canonical;
use crate::catalog;
use crate::criteria::{check_reasons, Criteria};
use crate::duplicates::{self, External, Resolutions};
use crate::error::{conflict, forbidden, invalid, not_found, Result};
use crate::event::{now_timestamp, parse_public_key, sha256_hex, Event, Identity, PublicIdentity};
use crate::forms::PILOT_PER_TYPE;
use crate::fulltext::FullText;
use crate::import;
use crate::matching;
use crate::projection::{
    string_list, FinalDecision, MaybeMode, ReviewState, Roles, StageState, SuggestionInfo, Verify, VoteInfo,
};
use crate::search::{Search, SearchVersion, Searches, SEARCH_TYPES};
use crate::sources;
use crate::store::{AssignmentRow, BatchRow, RecordKey, RecordRow, Store};
use crate::subsets;
use crate::thesaurus::{self, TextHits};
use crate::tr;
use crate::workflow::{
    self, Facts, GateCheck, GateResult, RuleOverrides, Rules, SchemaElement, StationView, Template, Workflow,
    WORKFLOW_TYPES,
};

pub const ROLES: [&str; 4] = ["owner", "admin", "reviewer", "viewer"];
pub const MANAGE_ROLES: [&str; 2] = ["owner", "admin"];
pub const WRITE_ROLES: [&str; 3] = ["owner", "admin", "reviewer"];
const DECISIONS: [&str; 3] = ["include", "exclude", "maybe"];
const MANAGEMENT_TYPES: [&str; 6] = [
    "ReviewCreated",
    "ReviewRenamed",
    "MemberRoleSet",
    "CriteriaVersionPublished",
    "StageInstanceOpened",
    "AiPolicySet",
];
pub const BOOTSTRAP_SEED: u64 = 20261117;
pub const BOOTSTRAP_N: usize = 1000;

// ---------------------------------------------------------------- Ansichten für die Oberfläche

#[derive(Clone, Debug, Serialize)]
pub struct ReviewListItem {
    pub id: Uuid,
    pub title: String,
    pub role: Option<String>,
    /// Kennfarbe aus den Einstellungen des Reviews auf diesem Rechner; leer heißt ohne.
    pub color: String,
    /// Ob das Review auf diesem Rechner im Archiv liegt.
    pub archived: bool,
    /// Schlüssel des Lernmoduls, wenn das Review auf diesem Rechner ein Übungsreview ist.
    pub lesson: Option<String>,
    /// Stand für die Liste der Reviews; fehlt, wenn er sich nicht bestimmen lässt.
    pub progress: Option<ListProgress>,
}

/// Wie weit ein Review ist, kurz: erledigte Stationen und was als Nächstes ansteht.
#[derive(Clone, Debug, Serialize)]
pub struct ListProgress {
    pub done: usize,
    pub total: usize,
    /// Bezeichnung der nächsten Station (angezeigte Sprache); leer, wenn alles erledigt ist.
    pub next: String,
    /// Ob noch keine Stufe geöffnet ist (das Review ist in Einrichtung).
    pub setup: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct MemberView {
    pub actor_id: Uuid,
    pub name: String,
    pub role: String,
    pub is_me: bool,
    /// Fingerabdruck des öffentlichen Schlüssels ([`crate::publication::fingerprint`]).
    pub key: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct StageView {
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
    pub opened_at: String,
    pub unblinded: bool,
    pub closed: bool,
    pub blind_active: bool,
    pub station: Option<String>,
    pub round: i64,
    pub decision_rule: String,
    pub conflict_rule: String,
    pub verify: Option<Verify>,
    /// Bei `scope = "list"`: wie die Liste der Einträge entstand.
    pub list_origin: Option<String>,
    pub ai_second_vote: bool,
    pub roles: Option<Roles>,
    /// Änderungen der Regeln seit dem Öffnen, mit Begründung.
    pub rule_changes: Vec<crate::projection::RuleChange>,
    pub reason_required: bool,
    pub form_id: Option<Uuid>,
    pub form_version: Option<i64>,
    /// Zahl der Teilmengen, 0 ohne Aufteilung.
    pub subsets: usize,
}

/// Ablauf des Reviews für die Oberfläche: Vorlage, Begriffe und Stationen mit Zustand.
#[derive(Clone, Debug, Serialize)]
pub struct WorkflowView {
    /// `false` bei Reviews ohne veröffentlichte Vorlage; sie laufen im freien Ablauf.
    pub published: bool,
    pub version: i64,
    pub template_key: String,
    pub template_name: String,
    pub review_type: String,
    pub terms: BTreeMap<String, String>,
    /// Elemente, denen Kriterien zugeordnet werden, z. B. Population, Concept, Context.
    pub criteria_schema: Vec<SchemaElement>,
    pub stations: Vec<StationView>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReviewDetail {
    pub id: Uuid,
    pub title: String,
    pub role: String,
    pub me: Uuid,
    pub members: Vec<MemberView>,
    pub n_records: i64,
    pub n_duplicates: i64,
    /// Dubletten, die vor dem Import in einer anderen Anwendung entfernt wurden (Vermerk der Leitung).
    pub n_external_duplicates: i64,
    pub criteria: Criteria,
    pub stages: Vec<StageView>,
    pub imports: Vec<ImportView>,
    pub workflow: WorkflowView,
    /// Ob die Leitung KI-Vorschläge in diesem Review erlaubt.
    pub ai_allowed: bool,
}

/// Import mit Herkunft und Suchversion aus dem Log.
#[derive(Clone, Debug, Serialize)]
pub struct ImportView {
    #[serde(flatten)]
    pub batch: BatchRow,
    /// `database`, `register`, `citation`, `other`; leer bei Importen aus der Zeit vor der Angabe.
    pub origin: String,
    pub search_id: Option<Uuid>,
    pub search_version: Option<i64>,
}

/// Gelesene Einträge vor dem Anlegen: woher sie stammen und wo ihre Dateien zu suchen sind.
pub(crate) struct ImportRead<'a> {
    pub filename: &'a str,
    /// Steht im Ereignis: `ris`, `bibtex`, `nbib`, `endnote-xml`, bei einer Bibliothek `endnote`, `citavi`, `jabref`.
    pub format: &'a str,
    pub sha256: String,
    pub items: Result<Vec<import::Item>>,
    pub bases: Vec<PathBuf>,
}

/// Woher die Treffer eines Imports stammen. Mit Suche kommen Quelle und Herkunft von dort.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct ImportSource {
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub search_id: Option<Uuid>,
    /// Ohne Angabe die neueste Version der Suche.
    #[serde(default)]
    pub search_version: Option<i64>,
    /// Ordner der eingelesenen Datei auf diesem Rechner; gegen ihn werden relative Dateiverweise
    /// aufgelöst. Setzt die App, nie die Oberfläche; er bleibt lokal.
    #[serde(skip)]
    pub dir: Option<std::path::PathBuf>,
}

/// Eine frühere Runde, aus der die Person Stimmen übernehmen kann (`Review::carry_sources`).
#[derive(Clone, Debug, Serialize)]
pub struct CarrySource {
    pub stage_id: Uuid,
    pub name: String,
    /// Eigene Stimmen dort zu Einträgen dieser Runde, die hier noch keine eigene Stimme haben.
    pub n_votes: usize,
}

/// Ergebnis einer Übernahme von Entscheidungen aus einer Datei (`Review::import_votes`).
#[derive(Clone, Debug, Default, Serialize)]
pub struct VoteImport {
    pub n_rows: usize,
    /// Werte der Spalte `stage`, falls die Datei mehrere Stufen enthält.
    pub filter_values: Vec<String>,
    pub only: Option<String>,
    /// Neue Stimmen.
    pub cast: usize,
    /// Geänderte eigene Stimmen.
    pub revised: usize,
    /// Schon so abgegeben; bleiben unberührt.
    pub unchanged: usize,
    /// Weitere Zeilen zu einem Eintrag, der schon eine Zeile hatte; die letzte gilt.
    pub repeated: usize,
    /// Zeilen zu Einträgen, die nicht in dieser Stufe sind.
    pub not_in_stage: usize,
    pub unmatched: Vec<String>,
    /// Zeilen, die nicht gelten können, mit Grund.
    pub invalid: Vec<String>,
    /// Ob die Stimmen geschrieben wurden oder nur gezählt.
    pub applied: bool,
}

/// Was ein `RecordsImported` über seinen Import sagt.
#[derive(Clone, Debug)]
struct ImportEvent {
    batch_id: Option<Uuid>,
    source: String,
    origin: String,
    search: Option<(Uuid, i64)>,
    n_records: i64,
    n_duplicates: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct SearchVersionView {
    #[serde(flatten)]
    pub version: SearchVersion,
    pub n_imports: i64,
    /// Importierte Einträge dieser Version, mit exakten Dubletten.
    pub n_records: i64,
    pub n_duplicates: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct SearchView {
    pub id: Uuid,
    pub versions: Vec<SearchVersionView>,
}

/// Treffer einer Quelle, allein aus dem Log gezählt.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SourceCount {
    pub source: String,
    pub origin: String,
    pub search_id: Option<Uuid>,
    pub search_version: Option<i64>,
    pub n_imports: i64,
    pub n_records: i64,
    /// Beim Import exakt erkannte Dubletten.
    pub n_duplicates: i64,
}

/// Zahlen für den Kopf des Flussdiagramms: Treffer je Quelle und entfernte Dubletten.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ImportSummary {
    pub sources: Vec<SourceCount>,
    pub n_records: i64,
    pub n_exact_duplicates: i64,
    /// Als Dublette entschiedene Paare (`DuplicatesResolved`).
    pub n_resolved_duplicates: i64,
    /// Vor dem Import in einer anderen Anwendung entfernte Dubletten; in `n_records` nicht enthalten.
    pub n_external_duplicates: i64,
    pub external: Vec<External>,
    pub n_unique: i64,
}

/// Entscheidung über ein Paar möglicher Dubletten.
#[derive(Clone, Debug, Deserialize)]
pub struct PairDecision {
    pub a: Uuid,
    pub b: Uuid,
    /// `duplicate` oder `distinct`.
    pub decision: String,
    /// Bei `duplicate`: der Eintrag, der bleibt.
    #[serde(default)]
    pub keep: Option<Uuid>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DuplicatePair {
    pub a: RecordItem,
    pub b: RecordItem,
    /// Quelle des Imports, aus dem der Eintrag stammt.
    pub a_source: String,
    pub b_source: String,
    pub similarity: i64,
    /// Sicher (gesammelt bestätigen) oder zu prüfen.
    pub level: duplicates::Level,
    /// Was jedes Feld zu dem Paar sagt.
    pub fields: Vec<duplicates::FieldMatch>,
    /// Vorschlag, welcher Eintrag bleibt: der vollständigere.
    pub keep: Uuid,
}

#[derive(Clone, Debug, Serialize)]
pub struct DuplicateList {
    /// Offene Paare, höchstens [`PAIR_LIMIT`].
    pub pairs: Vec<DuplicatePair>,
    pub total: usize,
    /// Davon sicher.
    pub n_safe: usize,
    /// Die geltenden Regeln und ob die Leitung sie festgelegt hat (sonst die Voreinstellung).
    pub rules: duplicates::Rules,
    pub rules_set: bool,
    /// Die Voreinstellungen zum Wählen.
    pub presets: Vec<duplicates::Rules>,
    pub n_exact: i64,
    pub n_resolved: i64,
    pub n_distinct: usize,
    /// Vermerke über Dubletten, die vor dem Import in einer anderen Anwendung entfernt wurden.
    pub external: Vec<External>,
}

pub const PAIR_LIMIT: usize = 200;

#[derive(Clone, Debug, Serialize)]
pub struct RecordItem {
    pub id: Uuid,
    pub title: String,
    #[serde(rename = "abstract")]
    pub abstract_text: String,
    pub authors: String,
    pub year: Option<i64>,
    pub journal: String,
    pub doi: String,
    pub url: String,
    pub keywords: String,
    pub duplicate_of: Option<Uuid>,
}

impl From<RecordRow> for RecordItem {
    fn from(r: RecordRow) -> Self {
        RecordItem {
            id: r.id,
            title: r.title,
            abstract_text: r.abstract_text,
            authors: r.authors,
            year: r.year,
            journal: r.journal,
            doi: r.doi,
            url: r.url,
            keywords: r.keywords,
            duplicate_of: r.duplicate_of,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct StageDetail {
    pub stage: StageView,
    /// Verfahren der Relevanzsortierung, wenn die Leitung sie eingeschaltet hat.
    pub ranking: Option<String>,
    pub role: String,
    pub progress: Progress,
    /// Kriterien, mit denen die Stufe geöffnet wurde.
    pub criteria: Criteria,
    /// Es gibt eine neuere Kriterienversion; sie gilt ab der nächsten Stufe.
    pub newer_criteria: bool,
    pub criteria_schema: Vec<SchemaElement>,
    pub members: Vec<MemberView>,
    /// Begriffe der Vorlage, z. B. „Einträge“ oder „Quellen“.
    pub terms: BTreeMap<String, String>,
    /// Ob die Leitung KI-Vorschläge in diesem Review erlaubt.
    pub ai_allowed: bool,
    /// KI-Screenings außerhalb der App; in einer verblindeten Stufe nur die eigenen.
    pub ai_screenings: Vec<AiScreeningView>,
    /// Zurückgenommene KI-Screenings, die sich wiederherstellen lassen.
    pub ai_withdrawn: Vec<AiScreeningView>,
    /// Erweiterungen der Prüfmenge bei „eine Stimme mit Prüfung“.
    pub extensions: Vec<ExtensionView>,
}

/// Filter der Liste auf der Screening-Seite. Leere Felder filtern nicht.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct RecordFilter {
    /// `open`, `include`, `exclude`, `maybe` (Stimme der Person), `conflict` oder `todo` (die Stufe
    /// will von mir noch eine Stimme, etwa zu prüfende Ausschlüsse).
    pub decision: Option<String>,
    /// Wessen Stimme der Filter meint; ohne Angabe die eigene. Ohne `decision` bleiben die Einträge,
    /// zu denen diese Person abgestimmt hat.
    pub person: Option<Uuid>,
    pub votes_min: Option<usize>,
    pub votes_max: Option<usize>,
    /// Schlagwort der Kriterien, gesucht in Titel und Abstract samt Synonymen und Unterbegriffen aus
    /// dem Begriffsverzeichnis. Ein Wort, das kein Schlagwort ist, wird als Text gesucht.
    pub keyword: Option<String>,
    pub query: Option<String>,
    /// Reihenfolge der Liste (`subsets::ORDERS` oder `relevance`, wenn die Leitung die Relevanzsortierung
    /// eingeschaltet hat); ohne Angabe die der Stufe.
    pub sort: Option<String>,
    /// Nur diese Teilmenge.
    pub subset: Option<usize>,
    /// Nur die eigenen Teilmengen.
    pub mine: bool,
    pub offset: usize,
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ListRow {
    pub id: Uuid,
    pub title: String,
    pub year: Option<i64>,
    pub my_decision: Option<String>,
    /// Ob die Stufe von mir noch eine Stimme zu diesem Eintrag braucht (nach ihrer Auswahlregel,
    /// z. B. bei `single_verified` nur zu Ausschlüssen, die noch niemand geprüft hat).
    pub wants_my_vote: bool,
    /// Stimmenzahl, Status und Entscheidung gibt es erst nach dem Entblinden.
    pub n_votes: Option<usize>,
    pub status: Option<String>,
    pub decision: Option<String>,
    /// Teilmenge des Eintrags, wenn die Stufe geteilt ist.
    pub subset: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KeywordCount {
    pub keyword: String,
    /// `include` oder `exclude`.
    pub kind: String,
    pub n: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct RecordList {
    pub items: Vec<ListRow>,
    /// Treffer des Filters, auch jenseits von `limit`.
    pub total: usize,
    pub keywords: Vec<KeywordCount>,
    /// Filter, die in dieser Stufe gerade gesperrt sind: `conflict`, `person`, `votes`.
    pub locked: Vec<&'static str>,
    /// Zahl der Teilmengen der Stufe, 0 ohne Aufteilung, und die eigenen davon.
    pub subsets: usize,
    pub my_subsets: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MyVote {
    pub decision: String,
    pub primary_reason: Option<String>,
    pub reasons: Vec<String>,
    pub note: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct RecordDetail {
    pub record: RecordItem,
    pub my_vote: Option<MyVote>,
    /// Stand des Volltexts, falls einer beschafft oder als nicht beschaffbar vermerkt ist.
    pub fulltext: Option<FullText>,
    /// Der letzte eigene KI-Vorschlag zu diesem Eintrag.
    pub my_suggestion: Option<SuggestionInfo>,
    /// Bei „eine Stimme mit Prüfung“: der Ausschluss der ersten Person, den diese Person prüfen soll.
    pub verifying: Option<ConflictVote>,
    /// Ergebnisse eines KI-Screenings außerhalb der App zu diesem Eintrag. Erst sichtbar, wenn die
    /// eigene Stimme vorliegt oder die Person eine Stimme prüfen soll.
    pub ai_screening: Vec<AiScreeningResult>,
    /// Schlagwörter und Begriffe des Verzeichnisses in Titel und Abstract.
    pub hits: TextHits,
    /// Entscheidungen zu diesem Eintrag in früheren Runden derselben Ebene, etwa im Pilot. Nur aus Runden,
    /// die nicht mehr verblindet sind.
    pub earlier: Vec<EarlierDecision>,
}

/// Eine Entscheidung aus einer früheren Runde (`RecordDetail.earlier`).
#[derive(Clone, Debug, Serialize)]
pub struct EarlierDecision {
    pub stage_id: Uuid,
    pub stage: String,
    pub decision: String,
    /// `consensus`, `lead`, `votes` (übereinstimmende Stimmen) oder `mine` (nur die eigene Stimme, die
    /// Runde kam zu keiner Entscheidung).
    pub how: String,
}

/// Ergebnis eines KI-Screenings außerhalb der App zu einem Eintrag.
#[derive(Clone, Debug, Serialize)]
pub struct AiScreeningResult {
    pub model: String,
    pub prompt: String,
    pub decision: String,
}

/// Ein KI-Screening außerhalb der App, wie die Stufenseite es zeigt.
#[derive(Clone, Debug, Serialize)]
pub struct AiScreeningView {
    pub entry: Uuid,
    pub model: String,
    pub prompt: String,
    pub runs: i64,
    pub rule: String,
    pub note: String,
    pub source: String,
    pub by: String,
    pub at: String,
    pub n_records: usize,
    pub n_include: usize,
    /// Eingeschlossen von der KI, ausgeschlossen von der ersten Stimme: geht an eine zweite Person.
    pub n_flagged: usize,
}

/// Wie die Leitung eine Erweiterung der Prüfmenge bestimmt. Grundmenge sind die Einträge der Stufe,
/// die noch nicht zur Prüfmenge gehören, wahlweise nur die, deren einzige Stimme `decision` lautet.
/// Daraus `all` (alle), `random` (`percent` der Stufe oder `count` Einträge, mit `seed`) oder `list`
/// (die Einträge `record_ids`, etwa aus einer Datei).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ExtendSpec {
    pub source: String,
    pub decision: Option<String>,
    pub percent: Option<i64>,
    pub count: Option<i64>,
    pub seed: Option<i64>,
    pub record_ids: Vec<Uuid>,
    pub origin: String,
    pub note: String,
}

/// Ergebnis einer Erweiterung der Prüfmenge; ohne `applied` nur die Vorschau.
#[derive(Clone, Debug, Default, Serialize)]
pub struct ExtensionPreview {
    /// Einträge der Grundmenge.
    pub n_pool: usize,
    /// Einträge, die dazukommen.
    pub n_records: usize,
    /// Davon schon mit zweiter Stimme.
    pub n_done: usize,
    /// Einträge einer Liste, die schon zur Prüfmenge gehören oder nicht zur Stufe.
    pub n_skipped: usize,
    pub seed: Option<i64>,
    pub applied: bool,
}

/// Eine Erweiterung der Prüfmenge, wie die Stufenseite sie zeigt.
#[derive(Clone, Debug, Serialize)]
pub struct ExtensionView {
    pub id: Uuid,
    pub n_records: usize,
    pub n_done: usize,
    pub source: String,
    pub decision: Option<String>,
    pub percent: Option<i64>,
    pub count: Option<i64>,
    pub seed: Option<i64>,
    pub origin: String,
    pub note: String,
    pub by: String,
    pub at: String,
}

/// Die Konsens-Regeln eines Reviews, wie der Regel-Editor sie zeigt.
#[derive(Clone, Debug, Serialize)]
pub struct RulesView {
    pub published: bool,
    pub version: i64,
    pub defaults: Rules,
    pub stations: Vec<StationRules>,
}

/// Regeln einer Station mit Stufen: was von den Vorgaben abweicht und was damit gilt.
#[derive(Clone, Debug, Serialize)]
pub struct StationRules {
    pub key: String,
    pub label: String,
    pub kind: String,
    pub overrides: RuleOverrides,
    pub effective: Rules,
    /// Die Prüfung `agreement_min` des Gates, falls die Station eine hat: Maßzahl und Schwelle.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agreement: Option<GateCheck>,
}

/// Was beim Einlesen eines KI-Screenings angegeben wird.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct AiScreeningMeta {
    pub model: String,
    #[serde(default)]
    pub prompt: String,
    /// `any`, `majority` oder `all`.
    #[serde(default)]
    pub rule: String,
    #[serde(default)]
    pub note: String,
}

/// Ergebnis beim Einlesen eines KI-Screenings; ohne `applied` nur die Vorschau.
#[derive(Clone, Debug, Default, Serialize)]
pub struct AiScreeningImport {
    pub n_rows: usize,
    pub n_records: usize,
    /// Größte Zahl der Läufe je Eintrag.
    pub runs: i64,
    pub n_include: usize,
    /// Eingeschlossen von der KI, ausgeschlossen von der ersten Stimme.
    pub n_flagged: usize,
    pub not_in_stage: usize,
    pub unmatched: Vec<String>,
    pub invalid: Vec<String>,
    pub applied: bool,
}

pub const LIST_LIMIT: usize = 200;

#[derive(Clone, Debug, Serialize)]
pub struct NextRecord {
    pub record: Option<RecordItem>,
    pub progress: Progress,
}

#[derive(Clone, Debug, Serialize)]
pub struct ConflictVote {
    pub name: String,
    pub decision: String,
    pub primary_reason: Option<String>,
    pub reasons: Vec<String>,
    pub note: String,
    /// Was die KI dieser Person vorgeschlagen hatte, falls sie einen Vorschlag eingeholt hat.
    pub ai: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Conflict {
    pub record: RecordItem,
    pub status: String,
    pub votes: Vec<ConflictVote>,
    pub hits: TextHits,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReviewerCount {
    pub name: String,
    pub n_votes: usize,
    /// Einträge, die noch die Stimme dieser Person brauchen, nach den Regeln der Stufe (Rollen,
    /// Prüfmenge, KI-Screening, Teilmengen). Fehlt, solange die Stufe verblindet ist: Dann kennt
    /// dieser Rechner die Stimmen der anderen nicht.
    pub n_open: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Decisions {
    pub include: usize,
    pub exclude: usize,
    pub maybe: usize,
    pub disagreement: usize,
    pub needs_clarification: usize,
    pub pending: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgreementView {
    pub percent: Percent,
    pub percent_ci: Estimate,
    pub krippendorff: Alpha,
    pub alpha_ci: Estimate,
    pub cohen_pairs: Vec<CohenPair>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Summary {
    pub stage: StageView,
    pub progress: Progress,
    pub reviewers: Option<Vec<ReviewerCount>>,
    pub decisions: Option<Decisions>,
    pub agreement: Option<AgreementView>,
    /// Die Maßzahl, an der das Gate der Station hängt; die Seite zeigt sie zuerst.
    pub gate: Option<GateMetric>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GateMetric {
    /// `percent`, `alpha`, `cohen`, `fleiss` oder `pabak`.
    pub metric: String,
    /// Die Anforderung in Worten, etwa „Cohens Kappa mindestens 0,80“.
    pub requirement: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Snapshot {
    pub label: String,
    pub hash: String,
    pub n_heads: usize,
    /// Ergebnis des Gates, wenn die Station der Stufe eines hat.
    pub gate: Option<GateResult>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChainReport {
    pub n_events: usize,
    pub n_bad: usize,
    pub problems: Vec<String>,
    pub ok: bool,
}

/// Eingaben für eine neue Stufe, Namen wie im früheren API.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct OpenStage {
    pub name: String,
    pub kind: String,
    pub blind: bool,
    pub min_reviewers: i64,
    pub maybe_as: Option<String>,
    pub scope: String,
    pub sample_size: Option<i64>,
    pub seed: Option<i64>,
    pub source_stage: Option<Uuid>,
    /// Station der Vorlage. Ohne veröffentlichte Vorlage darf sie fehlen.
    pub station: Option<String>,
    /// Ohne Angabe gilt die Regel der Vorlage.
    pub decision_rule: Option<String>,
    pub conflict_rule: Option<String>,
    /// Nur bei `single_verified`; ohne Angabe werden alle Ausschlüsse geprüft.
    pub verify: Option<Verify>,
    /// Ausschluss nur mit Hauptgrund. Ohne Angabe gilt die Station der Vorlage.
    pub reason_required: Option<bool>,
    /// Formular einer Formular-Stufe. Ohne Angabe das einzige mit dem Zweck der Station.
    pub form_id: Option<Uuid>,
    /// Bei `scope = "list"`: die vorgegebenen Einträge, etwa ein anderswo gezogener Pilot.
    #[serde(default)]
    pub record_ids: Vec<Uuid>,
    /// Bei `scope = "list"`: wie die Liste entstand; steht im Methodentext.
    #[serde(default)]
    pub list_origin: String,
    /// KI-Screenings früherer Runden dieser Station für die Einträge der neuen Runde übernehmen.
    #[serde(default)]
    pub carry_ai: bool,
    /// Ob ein KI-Screening eine zweite Stimme auslöst. Ohne Angabe gilt die Regel der Station.
    #[serde(default)]
    pub ai_second_vote: Option<bool>,
    /// Bei „eine Stimme, zweite Person prüft“: wer die erste Stimme gibt und wer prüft.
    #[serde(default)]
    pub roles: Option<Roles>,
    /// Formular-Stufe nur für Quellen dieser Quellenarten, etwa ein Instrument je Studiendesign.
    #[serde(default)]
    pub source_types: Vec<String>,
    /// Wer abstimmt; leer = alle, die abstimmen dürfen. Etwa ohne die Leitung, die als dritte Person klärt.
    #[serde(default)]
    pub voters: Vec<Uuid>,
}

/// Änderungen an den Regeln einer offenen Runde; was fehlt, bleibt. `maybe_as` leer = eigene Kategorie,
/// `roles` mit leerer Liste der Ersten = ohne Rollen.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct RuleChanges {
    pub decision_rule: Option<String>,
    pub min_reviewers: Option<i64>,
    pub maybe_as: Option<String>,
    pub conflict_rule: Option<String>,
    pub verify: Option<Verify>,
    pub ai_second_vote: Option<bool>,
    pub roles: Option<Roles>,
}

impl Default for OpenStage {
    fn default() -> Self {
        OpenStage {
            name: String::new(),
            kind: "title_abstract".into(),
            blind: true,
            min_reviewers: 2,
            maybe_as: None,
            scope: "all".into(),
            sample_size: None,
            seed: None,
            source_stage: None,
            station: None,
            decision_rule: None,
            conflict_rule: None,
            verify: None,
            reason_required: None,
            form_id: None,
            record_ids: Vec::new(),
            list_origin: String::new(),
            carry_ai: false,
            ai_second_vote: None,
            roles: None,
            source_types: Vec::new(),
            voters: Vec::new(),
        }
    }
}

// ---------------------------------------------------------------- Review

pub struct Review {
    pub(crate) store: Store,
    pub(crate) me: Identity,
}

fn str_list(value: Option<&Value>) -> Vec<String> {
    let items: Vec<String> = match value {
        Some(Value::String(s)) => s.replace('\n', ",").split(',').map(str::to_string).collect(),
        Some(Value::Array(a)) => {
            a.iter().map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())).collect()
        }
        _ => Vec::new(),
    };
    items.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

pub(crate) fn require<'a>(state: &'a ReviewState, me: &Uuid, allowed: &[&str]) -> Result<&'a str> {
    let role = state.role_of(me).ok_or_else(|| forbidden(tr!("Du bist nicht Mitglied dieses Reviews.")))?;
    if allowed.contains(&role) {
        Ok(role)
    } else {
        Err(forbidden(tr!("Dafür fehlt dir die Berechtigung.")))
    }
}

/// Gründe ohne Leerzeichen und Leereinträge. Der Hauptgrund steht nicht noch einmal in der Liste.
fn clean_reasons<'a>(primary_reason: Option<&'a str>, reasons: &[String]) -> (Option<&'a str>, Vec<String>) {
    let primary = primary_reason.map(str::trim).filter(|r| !r.is_empty());
    let mut out: Vec<String> = Vec::new();
    for reason in reasons.iter().map(|r| r.trim()).filter(|r| !r.is_empty() && Some(*r) != primary) {
        if !out.iter().any(|r| r == reason) {
            out.push(reason.to_string());
        }
    }
    (primary, out)
}

/// Zahl der Stimmen zu einem Eintrag.
fn votes_on(stage: &StageState, record: &str) -> usize {
    stage.votes.keys().filter(|(r, _)| r == record).count()
}

/// Ob die einzige Stimme zu einem Eintrag ihn ausschließt (Maybe nach der Regel der Stufe).
fn first_excluded(stage: &StageState, record: &str) -> bool {
    let votes: Vec<&VoteInfo> = stage.votes.iter().filter(|((r, _), _)| r == record).map(|(_, v)| v).collect();
    votes.len() == 1
        && (votes[0].decision == "exclude"
            || (votes[0].decision == "maybe" && stage.config.maybe_as.as_deref() == Some("exclude")))
}

fn parse_record_id(record_id: &str) -> Result<Uuid> {
    Uuid::parse_str(record_id).map_err(|_| invalid(tr!("Ungültige Record-ID.")))
}

impl Review {
    /// Legt ein neues Review in einer neuen Datei an. Wer es anlegt, ist Owner.
    /// Ohne Vorlage läuft es im freien Ablauf wie Reviews aus der Zeit vor den Vorlagen.
    pub fn create(path: &Path, me: Identity, title: &str) -> Result<Review> {
        Self::create_with(path, me, title, None)
    }

    /// Legt ein Review an und kopiert die gewählte mitgelieferte Vorlage ins Log.
    pub fn create_with(path: &Path, me: Identity, title: &str, template: Option<&str>) -> Result<Review> {
        if title.trim().is_empty() {
            return Err(invalid(tr!("Titel fehlt.")));
        }
        if path.exists() {
            return Err(conflict(tr!("Für dieses Review gibt es schon eine Datei.")));
        }
        let template = Self::builtin(template)?;
        Self::init(Store::open(path)?, me, title, template)
    }

    /// Für Tests und Werkzeuge: Review nur im Speicher.
    pub fn create_in_memory(me: Identity, title: &str) -> Result<Review> {
        Self::init(Store::in_memory()?, me, title, None)
    }

    pub fn create_in_memory_with(me: Identity, title: &str, template: Option<&str>) -> Result<Review> {
        Self::init(Store::in_memory()?, me, title, Self::builtin(template)?)
    }

    fn builtin(key: Option<&str>) -> Result<Option<Template>> {
        key.map(|k| workflow::builtin_template(k).ok_or_else(|| invalid(tr!("Unbekannte Vorlage „{}“.", k))))
            .transpose()
    }

    fn init(store: Store, me: Identity, title: &str, template: Option<Template>) -> Result<Review> {
        let title = title.trim();
        if title.is_empty() {
            return Err(invalid(tr!("Titel fehlt.")));
        }
        let review = Review { store, me };
        let review_id = Uuid::new_v4();
        let tx = review.store.conn().unchecked_transaction()?;
        review.store.set_meta("review_id", &review_id.to_string())?;
        let me = &review.me;
        let mut created = json!({"title": title, "owner": me.actor_id.to_string(), "public_key": me.public_key()});
        if let Some(t) = &template {
            created["review_type"] = json!(t.review_type);
        }
        review.append("ReviewCreated", None, created)?;
        review.append(
            "MemberRoleSet",
            None,
            json!({"actor_id": me.actor_id.to_string(), "role": "owner", "public_key": me.public_key()}),
        )?;
        if let Some(t) = &template {
            review.append(
                "WorkflowVersionPublished",
                None,
                json!({"version": 1, "template": serde_json::to_value(t)?, "change_note": ""}),
            )?;
        }
        review.store.set_person(&me.actor_id, &me.name)?;
        tx.commit()?;
        Ok(review)
    }

    pub fn open(path: &Path, me: Identity) -> Result<Review> {
        if !path.exists() {
            return Err(not_found(tr!("Review-Datei nicht gefunden.")));
        }
        let store = Store::open(path)?;
        store.review_id()?;
        Ok(Review { store, me })
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn me(&self) -> &Identity {
        &self.me
    }

    pub fn id(&self) -> Result<Uuid> {
        self.store.review_id()
    }

    pub fn events(&self) -> Result<Vec<Event>> {
        self.store.events()
    }

    pub fn state(&self) -> Result<ReviewState> {
        Ok(ReviewState::build(&self.store.events_of_types(&MANAGEMENT_TYPES)?))
    }

    /// Einziger Weg der Fachlogik ins Log: prüft den Payload gegen das Register und hängt dann an.
    pub(crate) fn append(&self, event_type: &str, stage_id: Option<Uuid>, payload: Value) -> Result<Event> {
        let version = catalog::spec(event_type).map_or(1, |s| s.version);
        catalog::validate(event_type, version, stage_id.as_ref(), &payload).map_err(invalid)?;
        self.store.append(&self.me, event_type, stage_id, payload)
    }

    pub(crate) fn stage_state(&self, stage_id: &Uuid) -> Result<StageState> {
        let stage = StageState::build(stage_id, &self.store.stage_events(stage_id)?);
        self.with_subsets(stage.ok_or_else(|| not_found(tr!("Stufe nicht gefunden.")))?)
    }

    // ------------------------------------------------------------ Ablauf

    /// Vorlage, Gate-Ergebnisse und Übersteuerungen. Ohne veröffentlichte Vorlage der freie Ablauf.
    pub fn workflow(&self) -> Result<Workflow> {
        Ok(Workflow::build(&self.store.events_of_types(&WORKFLOW_TYPES)?))
    }

    pub(crate) fn stage_states(&self, state: &ReviewState) -> Result<Vec<StageState>> {
        state.stage_ids.iter().map(|id| self.stage_state(id)).collect()
    }

    fn facts(&self, state: &ReviewState, workflow: &Workflow, stages: &[StageState]) -> Result<Facts> {
        let needed = self.fulltext_scope(workflow, stages)?;
        let (fulltext_retrieved, fulltext_unavailable) = self.fulltexts()?.counts(&needed);
        let resolutions = self.resolutions()?;
        let (total, exact, resolved) = self.duplicate_counts(&resolutions)?;
        // Der Abgleich liest alle Titel; nur rechnen, wenn die Vorlage danach fragt.
        let asks =
            workflow.template.stations.iter().any(|s| s.gate.iter().any(|g| g.check == "no_unresolved_duplicates"));
        let open_duplicates = match asks {
            true => duplicates::candidates(&self.store.dup_records()?, &resolutions, &self.duplicate_rules()?.0).len()
                as i64,
            false => 0,
        };
        let asks = |check: &str| workflow.template.stations.iter().any(|s| s.gate.iter().any(|g| g.check == check));
        let (n_citation_searches, n_citation_unimported) = match asks("citation_search_documented") {
            true => {
                let searches = self.search_state()?;
                let imports = self.import_events()?;
                let named: Vec<_> = searches
                    .list
                    .iter()
                    .filter_map(|s| s.versions.last().filter(|v| v.origin == "citation").map(|v| (s.id, v)))
                    .collect();
                // Eine Suche mit gemeldeten Treffern ist erst erledigt, wenn ihre Treffer eingelesen sind.
                let unimported = named
                    .iter()
                    .filter(|(id, v)| {
                        v.hits.is_some_and(|hits| hits > 0)
                            && !imports.iter().any(|i| i.search == Some((*id, v.version)))
                    })
                    .count();
                let loose = imports.iter().filter(|e| e.origin == "citation" && e.search.is_none()).count();
                ((named.len() + loose) as i64, unimported as i64)
            }
            false => (0, 0),
        };
        let unassigned_records = match asks("all_records_assigned") {
            true => self.unassigned(workflow, stages, &resolutions)?,
            false => 0,
        };
        let (n_sources, sources_without_type) = match asks("source_types_set") {
            true => {
                let units = sources::units(&self.selection()?.included, &self.studies()?);
                (units.len() as i64, units.iter().filter(|u| u.source_type.is_empty()).count() as i64)
            }
            false => (0, 0),
        };
        let retractions = match asks("no_unreviewed_retractions") {
            true => self.retraction_facts()?,
            false => Default::default(),
        };
        let mut sources_without_round = BTreeMap::new();
        for station in &workflow.template.stations {
            if station.kind == "form" && station.gate.iter().any(|g| g.check == "all_sources_assigned") {
                sources_without_round
                    .insert(station.key.clone(), self.sources_without_round(workflow, stages, station)?);
            }
        }
        Ok(Facts {
            retractions,
            sources_without_round,
            forms_confirmed: self.form_defs()?.confirmed_purposes(),
            n_citation_searches,
            n_citation_unimported,
            unassigned_records,
            n_sources,
            sources_without_type,
            criteria_published: Criteria::from_payload(state.criteria.as_ref()).version > 0,
            n_writers: state.members.values().filter(|m| WRITE_ROLES.contains(&m.role.as_str())).count() as i64,
            n_records: total - exact - resolved,
            n_searches: self.search_state()?.list.len() as i64,
            open_duplicates,
            fulltext_needed: needed.len() as i64,
            fulltext_retrieved,
            fulltext_unavailable,
        })
    }

    /// Einträge ohne Dubletten, die in einer Station mit allen Einträgen keiner Runde zugeteilt sind.
    /// Nach einem späteren Import (Zitationssuche) sind das die neuen Einträge.
    fn unassigned(&self, workflow: &Workflow, stages: &[StageState], resolutions: &Resolutions) -> Result<i64> {
        let active: BTreeSet<Uuid> = self
            .store
            .record_keys()?
            .into_iter()
            .filter(|k| k.duplicate_of.is_none() && !resolutions.is_removed(&k.id))
            .map(|k| k.id)
            .collect();
        let mut most = 0;
        for station in &workflow.template.stations {
            let whole = station.kind == "screening"
                && !station.free_rounds
                && station.input.as_ref().is_none_or(|i| i.scope == "all");
            if !whole {
                continue;
            }
            let mut left = active.clone();
            for stage in stages.iter().filter(|s| workflow.station_of(s).is_some_and(|x| x.key == station.key)) {
                for assignment in self.store.assignments(Some(&stage.config.id))? {
                    left.remove(&assignment.record_id);
                }
            }
            most = most.max(left.len() as i64);
        }
        Ok(most)
    }

    /// Stationen der Vorlage mit Zustand, Runden und Gates.
    pub fn stations(&self) -> Result<Vec<StationView>> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &ROLES)?;
        let workflow = self.workflow()?;
        let stages = self.stage_states(&state)?;
        Ok(workflow.stations(&self.facts(&state, &workflow, &stages)?, &stages))
    }

    pub fn station(&self, key: &str) -> Result<StationView> {
        self.stations()?
            .into_iter()
            .find(|s| s.key == key)
            .ok_or_else(|| not_found(tr!("Diese Station gibt es nicht.")))
    }

    /// Eingaben für die nächste Stufe einer Station, wie die Vorlage sie vorsieht.
    pub fn stage_defaults(&self, station: &str) -> Result<OpenStage> {
        let view = self.station(station)?;
        let d = view.defaults.ok_or_else(|| invalid(tr!("Diese Station arbeitet nicht mit Stufen.")))?;
        Ok(OpenStage {
            name: d.name,
            kind: view.key.clone(),
            blind: d.rules.blind.value && d.rules.decision_rule.value != "single_verified",
            min_reviewers: d.rules.min_reviewers.value,
            maybe_as: d.rules.maybe_as.value,
            scope: d.scope,
            sample_size: d.sample_size,
            seed: None,
            source_stage: d.source_stage,
            station: Some(view.key),
            decision_rule: Some(d.rules.decision_rule.value.clone()),
            conflict_rule: Some(d.rules.conflict_rule.value),
            verify: (d.rules.decision_rule.value == "single_verified").then(|| Verify {
                scope: d.rules.verify.value.scope.clone(),
                percent: d.rules.verify.value.percent,
                seed: None,
                records: vec![],
                origin: String::new(),
            }),
            reason_required: Some(d.reason_required),
            form_id: None,
            record_ids: Vec::new(),
            list_origin: String::new(),
            carry_ai: false,
            ai_second_vote: Some(d.rules.ai_second_vote.value),
            roles: None,
            source_types: Vec::new(),
            voters: Vec::new(),
        })
    }

    /// Veröffentlicht eine geänderte Vorlage als neue Version. Stufen behalten die Regeln, mit denen
    /// sie geöffnet wurden.
    pub fn publish_workflow(&self, template: &Value, change_note: &str) -> Result<i64> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        Template::parse(template).map_err(invalid)?;
        let current = self.workflow()?;
        if current.published() && change_note.trim().is_empty() {
            return Err(invalid(tr!("Eine geänderte Vorlage braucht eine Begründung.")));
        }
        let version = current.version + 1;
        self.append(
            "WorkflowVersionPublished",
            None,
            json!({"version": version, "template": template, "change_note": change_note.trim()}),
        )?;
        Ok(version)
    }

    /// Die Konsens-Regeln des Reviews: die Vorgaben für das ganze Projekt und je Station mit Stufen,
    /// was dort abweicht. „editable“ sagt, ob eine Runde beim Öffnen davon abweichen darf.
    pub fn rules(&self) -> Result<RulesView> {
        require(&self.state()?, &self.me.actor_id, &ROLES)?;
        let workflow = self.workflow()?;
        let shown = workflow.template.localized();
        Ok(RulesView {
            published: workflow.published(),
            version: workflow.version,
            defaults: workflow.template.rules.clone(),
            stations: shown
                .stations
                .iter()
                .zip(&workflow.template.stations)
                .filter(|(s, _)| matches!(s.kind.as_str(), "screening" | "form"))
                .map(|(shown, logged)| StationRules {
                    key: logged.key.clone(),
                    label: shown.label.clone(),
                    kind: logged.kind.clone(),
                    overrides: logged.rules.clone().unwrap_or_default(),
                    effective: workflow.template.rules_for(logged),
                    agreement: logged.gate.iter().find(|g| g.check == "agreement_min").cloned(),
                })
                .collect(),
        })
    }

    /// Ändert die Konsens-Regeln: Vorgaben für das Projekt und Abweichungen je Station, dazu Maßzahl
    /// und Schwelle der Übereinstimmung im Gate (`agreements`, je Station mit `agreement_min`). Das
    /// ergibt eine neue Version der Vorlage im Log (mit Begründung, sobald schon eine veröffentlicht
    /// ist); geöffnete Stufen behalten ihre Regeln, neue Runden nehmen die neuen, und eine neue
    /// Schwelle gilt für Runden, die danach schließen.
    pub fn set_rules(
        &self,
        defaults: &Rules,
        stations: &BTreeMap<String, RuleOverrides>,
        agreements: &BTreeMap<String, GateCheck>,
        change_note: &str,
    ) -> Result<i64> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        let workflow = self.workflow()?;
        let mut template = workflow.template.clone();
        template.rules = defaults.clone();
        for station in template.stations.iter_mut() {
            if let Some(o) = stations.get(&station.key) {
                if !matches!(station.kind.as_str(), "screening" | "form") {
                    return Err(invalid(tr!("Die Station „{}“ arbeitet nicht mit Stufen.", station.label)));
                }
                station.rules = (o != &RuleOverrides::default()).then(|| o.clone());
            }
            if let Some(new) = agreements.get(&station.key) {
                let Some(gate) = station.gate.iter_mut().find(|g| g.check == "agreement_min") else {
                    return Err(invalid(tr!(
                        "Die Station „{}“ hat keine Schwelle der Übereinstimmung.",
                        station.label
                    )));
                };
                workflow::check_agreement(new).map_err(|e| invalid(tr!("Station „{}“: {}", station.label, e)))?;
                *gate = GateCheck {
                    check: gate.check.clone(),
                    percent: (new.metric() == "percent").then_some(new.percent).flatten(),
                    metric: (new.metric() != "percent").then(|| new.metric().to_string()),
                    min_x100: (new.metric() != "percent").then_some(new.min_x100).flatten(),
                    bound: new.bound.clone(),
                    n: None,
                };
            }
        }
        if let Some(key) = agreements.keys().find(|k| !template.stations.iter().any(|s| &s.key == *k)) {
            return Err(invalid(tr!("Unbekannte Station „{}“.", key)));
        }
        for station in template.stations.iter().filter(|s| s.kind == "form") {
            if template.rules_for(station).decision_rule.value == "liberal" {
                return Err(invalid(tr!("Extrahiert wird doppelt oder einfach mit Prüfung.")));
            }
        }
        if template == workflow.template && workflow.published() {
            return Err(invalid(tr!("An den Regeln hat sich nichts geändert.")));
        }
        let value = serde_json::to_value(&template).map_err(|e| invalid(e.to_string()))?;
        self.publish_workflow(&value, change_note)
    }

    /// Schaltet eine Station mit Begründung frei, obwohl ihr Gate nicht erfüllt ist.
    pub fn override_gate(&self, station: &str, reason: &str) -> Result<()> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        let reason = reason.trim();
        if reason.is_empty() {
            return Err(invalid(tr!("Übersteuern braucht eine Begründung.")));
        }
        let view = self.station(station)?;
        if !view.blocking {
            return Err(invalid(tr!("Die Station „{}“ sperrt nichts.", view.label)));
        }
        if view.state == "done" {
            return Err(conflict(tr!("Die Station „{}“ ist bereits abgeschlossen.", view.label)));
        }
        if view.rounds.iter().any(|r| !r.closed) {
            return Err(conflict(tr!("Erst die laufende Stufe dieser Station schließen.")));
        }
        let round = view.rounds.last().map_or(0, |r| r.round);
        self.append("GateOverridden", None, json!({"station": view.key, "round": round, "reason": reason}))?;
        Ok(())
    }

    /// Ergebnis des Gates, wie es beim Schließen ins Log käme. Schreibt nichts.
    pub fn gate_preview(&self, stage_id: &Uuid) -> Result<Option<GateResult>> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        let stage = self.stage_state(stage_id)?;
        if stage.blind_active() {
            return Err(forbidden(tr!("Die Stufe ist verblindet. Das Gate ist erst nach dem Entblinden einsehbar.")));
        }
        self.evaluate_gate(&self.workflow()?, &stage)
    }

    fn evaluate_gate(&self, workflow: &Workflow, stage: &StageState) -> Result<Option<GateResult>> {
        let Some(station) = workflow.station_of(stage).filter(|s| !s.gate.is_empty()) else { return Ok(None) };
        if stage.config.form_id.is_some() {
            return Ok(Some(self.form_gate(station, stage)?));
        }
        let assigned: Vec<String> =
            self.store.assignments(Some(&stage.config.id))?.into_iter().map(|a| a.record_id.to_string()).collect();
        Ok(Some(workflow::evaluate_gate(station, stage, &assigned)))
    }

    pub fn name_of(&self, actor: &Uuid) -> Result<String> {
        Ok(self.store.person_name(actor)?.unwrap_or_else(|| tr!("Unbekannt ({})", &actor.to_string()[..8])))
    }

    pub fn list_item(&self) -> Result<ReviewListItem> {
        let state = self.state()?;
        let project = self.project_settings()?;
        Ok(ReviewListItem {
            id: self.id()?,
            title: state.title.clone(),
            role: state.role_of(&self.me.actor_id).map(str::to_string),
            color: project.color,
            archived: project.archived,
            lesson: self.lesson()?.map(|lesson| lesson.key),
            progress: self.list_progress(&state).ok(),
        })
    }

    /// Stand für die Liste: Wie im Reiter „Ablauf“ ist die nächste Station die erste verfügbare, nicht
    /// erledigte und nicht gesperrte, die blockiert oder in der gearbeitet wird.
    fn list_progress(&self, state: &ReviewState) -> Result<ListProgress> {
        let stations = self.stations()?;
        let counted: Vec<_> = stations.iter().filter(|s| s.available).collect();
        let next = counted.iter().find(|s| {
            s.state != "done" && s.state != "locked" && (s.blocking || s.kind == "screening" || s.kind == "form")
        });
        Ok(ListProgress {
            done: counted.iter().filter(|s| s.state == "done").count(),
            total: counted.len(),
            next: next.map(|s| s.label.clone()).unwrap_or_default(),
            setup: state.stage_ids.is_empty(),
        })
    }

    // ------------------------------------------------------------ Mitglieder

    pub fn members(&self) -> Result<Vec<MemberView>> {
        let state = self.state()?;
        let mut out = Vec::new();
        for m in state.members.values() {
            out.push(MemberView {
                actor_id: m.actor_id,
                name: self.name_of(&m.actor_id)?,
                role: m.role.clone(),
                is_me: m.actor_id == self.me.actor_id,
                key: crate::publication::fingerprint(&m.public_key),
            });
        }
        out.sort_by_key(|m| m.name.to_lowercase());
        Ok(out)
    }

    /// Fügt eine Person über ihre Identitätsdatei hinzu oder ändert ihre Rolle.
    /// Benennt das Review um (nur Leitung). Der Titel steht im Log und gilt für alle, sobald sie das
    /// nächste Paket eingelesen haben.
    pub fn rename(&self, title: &str) -> Result<()> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        let title = title.trim();
        if title.is_empty() {
            return Err(invalid(tr!("Bitte einen Titel eingeben.")));
        }
        if title != state.title {
            self.append("ReviewRenamed", None, json!({ "title": title }))?;
        }
        Ok(())
    }

    pub fn set_member(&self, person: &PublicIdentity, role: &str) -> Result<()> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        if !ROLES.contains(&role) {
            return Err(invalid(tr!("Unbekannte Rolle.")));
        }
        parse_public_key(&person.public_key)?;
        if let Some(current) = state.members.get(&person.actor_id) {
            if current.public_key != person.public_key {
                return Err(conflict(tr!("Diese Person ist schon mit einem anderen Schlüssel Mitglied.")));
            }
            let owners = state.members.values().filter(|m| m.role == "owner").count();
            if current.role == "owner" && role != "owner" && owners == 1 {
                return Err(invalid(tr!("Ein Review braucht mindestens eine Leitung.")));
            }
            if current.role == role {
                // Nichts zu protokollieren; ein neuer Name aus der Identitätsdatei gilt trotzdem.
                if !person.name.trim().is_empty() {
                    self.store.set_person(&person.actor_id, person.name.trim())?;
                }
                let name = self.store.person_name(&person.actor_id)?.unwrap_or_default();
                return Err(conflict(tr!(
                    "{} ist schon Mitglied mit dieser Rolle. Eine andere Rolle wählst du in der Liste der Mitglieder.",
                    name
                )));
            }
        }
        let tx = self.store.conn().unchecked_transaction()?;
        self.append(
            "MemberRoleSet",
            None,
            json!({"actor_id": person.actor_id.to_string(), "role": role, "public_key": person.public_key}),
        )?;
        if !person.name.trim().is_empty() {
            self.store.set_person(&person.actor_id, person.name.trim())?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_member_role(&self, actor_id: &Uuid, role: &str) -> Result<()> {
        let state = self.state()?;
        let member = state.members.get(actor_id).ok_or_else(|| not_found(tr!("Diese Person ist kein Mitglied.")))?;
        let person = PublicIdentity {
            actor_id: *actor_id,
            name: self.name_of(actor_id)?,
            public_key: member.public_key.clone(),
        };
        self.set_member(&person, role)
    }

    // ------------------------------------------------------------ Kriterien

    pub fn current_criteria(&self) -> Result<Criteria> {
        Ok(Criteria::from_payload(self.state()?.criteria.as_ref()))
    }

    pub fn publish_criteria(&self, data: &Value) -> Result<Criteria> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        let previous = Criteria::from_payload(state.criteria.as_ref());
        let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_string();
        let schema = self.workflow()?.template.criteria_schema;
        let mut items = Vec::new();
        for item in data.get("items").and_then(Value::as_array).into_iter().flatten() {
            let element = text(item, "element");
            if !element.is_empty() && !schema.iter().any(|s| s.key == element) {
                return Err(invalid(tr!("Das Element „{}“ gibt es im Kriterienschema der Vorlage nicht.", element)));
            }
            items.push(json!({
                "code": text(item, "code"), "element": element, "kind": text(item, "kind"),
                "text": text(item, "text"), "note": text(item, "note"),
            }));
        }
        if items.is_empty() {
            return Err(invalid(tr!("Mindestens ein Kriterium ist nötig.")));
        }
        let change_note = text(data, "change_note");
        if previous.version > 0 && change_note.is_empty() {
            return Err(invalid(tr!("Was hat sich an den Kriterien geändert? Die Angabe fehlt.")));
        }
        let include = str_list(data.get("include_keywords"));
        let exclude = str_list(data.get("exclude_keywords"));
        if let Some(word) = self.keyword_in_both(&include, &exclude)? {
            return Err(invalid(tr!(
                "„{}“ steht bei den Schlagwörtern für Einschluss und für Ausschluss; ein Begriff kann nur eins sein.",
                word
            )));
        }
        let payload = json!({
            "version": previous.version + 1,
            "previous_version": if previous.version > 0 { Some(previous.version) } else { None },
            "items": items,
            "guidance": text(data, "guidance"),
            "include_keywords": include,
            "exclude_keywords": exclude,
            "change_note": change_note,
        });
        self.append("CriteriaVersionPublished", None, payload.clone())?;
        Ok(Criteria::from_payload(Some(&payload)))
    }

    /// Das erste Schlagwort für Ausschluss, das dasselbe meint wie eines für Einschluss: dasselbe Wort, oder
    /// beide nennen denselben Begriff des Verzeichnisses (Name oder Synonym). Ein Unterbegriff ist erlaubt.
    fn keyword_in_both(&self, include: &[String], exclude: &[String]) -> Result<Option<String>> {
        let thesaurus = self.thesaurus()?;
        let meaning = |word: &str| -> (Option<String>, BTreeSet<Uuid>) {
            (thesaurus::label_key(word), thesaurus.resolve(word).into_iter().map(|c| c.id).collect())
        };
        let included: Vec<_> = include.iter().map(|w| meaning(w)).collect();
        for word in exclude {
            let (key, ids) = meaning(word);
            if included.iter().any(|(k, i)| (key.is_some() && *k == key) || !i.is_disjoint(&ids)) {
                return Ok(Some(word.clone()));
            }
        }
        Ok(None)
    }

    // ------------------------------------------------------------ Import

    /// Kurzform ohne Suchversion: Treffer einer Datenbank mit frei benannter Quelle.
    pub fn import_file(&self, filename: &str, text: &str, source: &str) -> Result<BatchRow> {
        let from = ImportSource { source: source.into(), origin: "database".into(), ..ImportSource::default() };
        self.import_file_with(filename, text, &from)
    }

    /// Liest eine Datei in RIS, BibTeX, EndNote XML oder dem PubMed-Format ein. Fehler in der Datei landen
    /// im Importstatus. Mit Suchversion übernimmt der Import Quelle und Herkunft von dort.
    pub fn import_file_with(&self, filename: &str, text: &str, from: &ImportSource) -> Result<BatchRow> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        let format = import::detect_format(filename, text)?;
        let read = ImportRead {
            filename,
            format,
            sha256: sha256_hex(text.as_bytes()),
            items: import::parse(format, text),
            bases: import::file_bases(format, text, from.dir.as_deref()),
        };
        self.import_items(read, from)
    }

    /// Legt schon gelesene Einträge als Import an: aus einer Datei oder aus der Bibliothek einer
    /// Literaturverwaltung ([`crate::library`]).
    pub(crate) fn import_items(&self, read: ImportRead, from: &ImportSource) -> Result<BatchRow> {
        let ImportRead { filename, format, sha256, items, bases } = read;
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        let (source, origin, search) = match from.search_id {
            Some(id) => {
                let searches = self.search_state()?;
                let search = searches.get(&id).ok_or_else(|| not_found(tr!("Diese Suche gibt es nicht.")))?;
                let version = match from.search_version {
                    Some(n) => search.version(n),
                    None => search.latest(),
                }
                .ok_or_else(|| not_found(tr!("Diese Suchversion gibt es nicht.")))?;
                (version.source.clone(), version.origin.clone(), Some((id, version.version)))
            }
            None => {
                if !catalog::ORIGINS.contains(&from.origin.as_str()) {
                    return Err(invalid(tr!(
                        "Woher stammen die Treffer? Wähle eine Suche oder die Herkunft: Datenbank, Register, Zitationssuche oder andere."
                    )));
                }
                (from.source.trim().to_string(), from.origin.clone(), None)
            }
        };
        let source = source.as_str();
        let mut batch = BatchRow {
            id: Uuid::new_v4(),
            filename: filename.chars().take(255).collect(),
            format: format.into(),
            source: source.chars().take(255).collect(),
            sha256,
            status: "running".into(),
            n_records: 0,
            n_duplicates: 0,
            error: String::new(),
            created_by: self.me.actor_id,
            created_at: now_timestamp(),
        };
        let items = match items {
            Ok(items) if !items.is_empty() => items,
            Ok(_) => return self.fail_batch(batch, "Die Datei enthält keine Einträge."),
            Err(e) => return self.fail_batch(batch, &e.to_string()),
        };
        let tx = self.store.conn().unchecked_transaction()?;
        self.store.insert_batch(&batch)?;
        // Je Schlüssel alle Einträge, die bleiben, mit ihrem Titel: Unter einer DOI können verschiedene
        // Artikel stehen (`import::same_work`).
        let mut known: BTreeMap<String, Vec<(Uuid, import::Item)>> = BTreeMap::new();
        for r in self.store.records_where("WHERE duplicate_of IS NULL", &[])? {
            let item = import::Item { title: r.title, year: r.year, raw: r.raw, ..import::Item::default() };
            known.entry(r.dedup_key).or_default().push((r.id, item));
        }
        let mut ids = Vec::new();
        let mut n_duplicates = 0;
        let mut files: Vec<(Uuid, Vec<String>)> = Vec::new();
        for item in items {
            let id = Uuid::new_v4();
            let key = match import::dedup_key(&item) {
                k if k.is_empty() => format!("id:{id}"),
                k => k,
            };
            let original = known
                .get(&key)
                .and_then(|list| list.iter().find(|(_, other)| import::same_work(&key, other, &item)))
                .map(|(id, _)| *id);
            match original {
                Some(_) => n_duplicates += 1,
                None => known.entry(key.clone()).or_default().push((id, item.clone())),
            }
            if !item.files.is_empty() {
                // Bei einer exakten Dublette gehört die Datei zum Eintrag, der bleibt.
                files.push((original.unwrap_or(id), item.files.clone()));
            }
            self.store.insert_record(&RecordRow {
                id,
                batch_id: batch.id,
                title: item.title,
                abstract_text: item.abstract_text,
                authors: item.authors,
                year: item.year,
                journal: item.journal,
                doi: item.doi,
                pmid: item.pmid,
                url: item.url,
                keywords: item.keywords,
                raw: item.raw,
                dedup_key: key,
                duplicate_of: original,
            })?;
            ids.push(id.to_string());
        }
        ids.sort();
        batch.status = "done".into();
        batch.n_records = ids.len() as i64;
        batch.n_duplicates = n_duplicates;
        let mut payload = json!({
            "batch_id": batch.id.to_string(), "source": batch.source, "filename": batch.filename,
            "file_sha256": batch.sha256, "format": batch.format, "n_records": batch.n_records,
            "n_duplicates": n_duplicates, "record_ids_sha256": sha256_hex(ids.join("\n").as_bytes()),
            "records_sha256": self.store.records_digest(&batch.id)?,
            "created_at": batch.created_at, "origin": origin,
        });
        if let Some((id, version)) = search {
            payload["search_id"] = json!(id.to_string());
            payload["search_version"] = json!(version);
        }
        self.append("RecordsImported", None, payload)?;
        self.store.finish_batch(&batch)?;
        self.remember_links(files, &bases)?;
        tx.commit()?;
        Ok(batch)
    }

    fn fail_batch(&self, mut batch: BatchRow, error: &str) -> Result<BatchRow> {
        batch.status = "failed".into();
        batch.error = error.chars().take(2000).collect();
        self.store.insert_batch(&batch)?;
        Ok(batch)
    }

    fn import_events(&self) -> Result<Vec<ImportEvent>> {
        let events = self.store.events_of_types(&["RecordsImported"])?;
        Ok(events
            .iter()
            .map(|e| {
                let p = catalog::upcast(e);
                let text = |key: &str| p.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
                let number = |key: &str| p.get(key).and_then(Value::as_i64);
                let search_id = p.get("search_id").and_then(Value::as_str).and_then(|s| Uuid::parse_str(s).ok());
                ImportEvent {
                    batch_id: Uuid::parse_str(&text("batch_id")).ok(),
                    // Ohne genannte Quelle steht der Dateiname im Bericht, nicht „ohne Angabe“.
                    source: match text("source") {
                        s if s.trim().is_empty() => text("filename"),
                        s => s,
                    },
                    origin: text("origin"),
                    search: search_id.zip(number("search_version")),
                    n_records: number("n_records").unwrap_or(0),
                    n_duplicates: number("n_duplicates").unwrap_or(0),
                }
            })
            .collect())
    }

    /// Import → Herkunft, für jeden Import, den das Log nennt.
    pub(crate) fn import_origins(&self) -> Result<Vec<(Uuid, String)>> {
        Ok(self.import_events()?.into_iter().filter_map(|e| Some((e.batch_id?, e.origin))).collect())
    }

    /// Treffer je Quelle und Dublettenzahl, allein aus dem Log. Grundlage für das Flussdiagramm.
    pub fn import_summary(&self) -> Result<ImportSummary> {
        require(&self.state()?, &self.me.actor_id, &ROLES)?;
        let mut sources: Vec<SourceCount> = Vec::new();
        for e in self.import_events()? {
            let (search_id, search_version) = (e.search.map(|s| s.0), e.search.map(|s| s.1));
            let found = sources.iter().position(|s| {
                s.source == e.source
                    && s.origin == e.origin
                    && s.search_id == search_id
                    && s.search_version == search_version
            });
            let index = found.unwrap_or_else(|| {
                sources.push(SourceCount {
                    source: e.source.clone(),
                    origin: e.origin.clone(),
                    search_id,
                    search_version,
                    n_imports: 0,
                    n_records: 0,
                    n_duplicates: 0,
                });
                sources.len() - 1
            });
            sources[index].n_imports += 1;
            sources[index].n_records += e.n_records;
            sources[index].n_duplicates += e.n_duplicates;
        }
        let n_records: i64 = sources.iter().map(|s| s.n_records).sum();
        let n_exact_duplicates: i64 = sources.iter().map(|s| s.n_duplicates).sum();
        let n_resolved_duplicates = self.resolutions()?.removed.len() as i64;
        let external = self.external_duplicates()?;
        Ok(ImportSummary {
            sources,
            n_records,
            n_exact_duplicates,
            n_resolved_duplicates,
            n_external_duplicates: external.iter().map(|x| x.removed).sum(),
            external,
            n_unique: n_records - n_exact_duplicates - n_resolved_duplicates,
        })
    }

    // ------------------------------------------------------------ Suche

    fn search_state(&self) -> Result<Searches> {
        Ok(Searches::build(&self.store.events_of_types(&SEARCH_TYPES)?))
    }

    /// Suchen mit ihren Versionen und den Importen je Version.
    pub fn searches(&self) -> Result<Vec<SearchView>> {
        require(&self.state()?, &self.me.actor_id, &ROLES)?;
        let imports = self.import_events()?;
        Ok(self
            .search_state()?
            .list
            .into_iter()
            .map(|search| {
                let versions = search
                    .versions
                    .into_iter()
                    .map(|version| {
                        let own: Vec<&ImportEvent> =
                            imports.iter().filter(|i| i.search == Some((search.id, version.version))).collect();
                        SearchVersionView {
                            n_imports: own.len() as i64,
                            n_records: own.iter().map(|i| i.n_records).sum(),
                            n_duplicates: own.iter().map(|i| i.n_duplicates).sum(),
                            version,
                        }
                    })
                    .collect();
                SearchView { id: search.id, versions }
            })
            .collect())
    }

    /// Hält eine Suche fest. Mit `search_id` entsteht eine neue Version dieser Suche, sonst eine neue Suche.
    pub fn publish_search(&self, data: &Value) -> Result<Search> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        let text = |key: &str| data.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_string();
        let number = |key: &str| data.get(key).and_then(Value::as_i64);
        let searches = self.search_state()?;
        let (id, version, previous) = match data.get("search_id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            Some(raw) => {
                let id = Uuid::parse_str(raw).map_err(|_| invalid(tr!("Ungültige ID der Suche.")))?;
                let search = searches.get(&id).ok_or_else(|| not_found(tr!("Diese Suche gibt es nicht.")))?;
                let last = search.latest().map_or(0, |v| v.version);
                (id, last + 1, Some(last))
            }
            None => (Uuid::new_v4(), 1, None),
        };
        if text("source").is_empty() {
            return Err(invalid(tr!("Die Quelle fehlt, z. B. MEDLINE oder ClinicalTrials.gov.")));
        }
        if text("query").is_empty() {
            return Err(invalid(tr!("Der Suchstring fehlt.")));
        }
        if !catalog::ORIGINS.contains(&text("origin").as_str()) {
            return Err(invalid(tr!("Die Herkunft fehlt: Datenbank, Register, Zitationssuche oder andere.")));
        }
        if !catalog::is_date(&text("searched_on")) {
            return Err(invalid(tr!("Das Datum der Suche fehlt oder hat nicht die Form JJJJ-MM-TT.")));
        }
        if number("hit_limit").is_some_and(|n| n < 1) || number("hits").is_some_and(|n| n < 0) {
            return Err(invalid(tr!("Trefferzahl und Trefferlimit dürfen nicht negativ sein.")));
        }
        // Zeilen ohne jeden Inhalt fallen weg; eine Zeile mit Trefferzahl braucht ihren Teilstring.
        let mut lines: Vec<Value> = Vec::new();
        for line in data.get("lines").and_then(Value::as_array).into_iter().flatten() {
            let part = |key: &str| line.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_string();
            let hits = line.get("hits").and_then(Value::as_i64);
            if part("query").is_empty() {
                if part("label").is_empty() && hits.is_none() {
                    continue;
                }
                return Err(invalid(tr!("Zu einer Zeile der Suche fehlt der Teilstring.")));
            }
            if hits.is_some_and(|n| n < 0) {
                return Err(invalid(tr!("Trefferzahl und Trefferlimit dürfen nicht negativ sein.")));
            }
            lines.push(json!({"label": part("label"), "query": part("query"), "hits": hits}));
        }
        if lines.len() > catalog::MAX_SEARCH_LINES {
            return Err(invalid(tr!("Eine Suche hat höchstens {} Zeilen.", catalog::MAX_SEARCH_LINES)));
        }
        if version > 1 && text("change_note").is_empty() {
            return Err(invalid(tr!("Was hat sich an der Suche geändert? Die Notiz zur Änderung fehlt.")));
        }
        self.append(
            "SearchVersionPublished",
            None,
            json!({
                "search_id": id.to_string(), "version": version, "previous_version": previous,
                "source": text("source"), "platform": text("platform"), "origin": text("origin"),
                "query": text("query"), "searched_on": text("searched_on"), "limits": text("limits"),
                "hit_limit": number("hit_limit"), "hits": number("hits"), "change_note": text("change_note"),
                "lines": lines,
            }),
        )?;
        self.search_state()?.get(&id).cloned().ok_or_else(|| not_found(tr!("Diese Suche gibt es nicht.")))
    }

    /// Vermerkt ein Peer-Review der Suche, z. B. nach PRESS. Im Log steht kein Name: entweder ein
    /// Mitglied oder nur der Vermerk mit der Rolle der Person.
    pub fn review_search(
        &self,
        search_id: &Uuid,
        version: i64,
        reviewed_on: &str,
        note: &str,
        reviewer: Option<Uuid>,
    ) -> Result<()> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        let searches = self.search_state()?;
        if searches.get(search_id).and_then(|s| s.version(version)).is_none() {
            return Err(not_found(tr!("Diese Suchversion gibt es nicht.")));
        }
        if note.trim().is_empty() {
            return Err(invalid(tr!("Der Vermerk fehlt: Wer hat geprüft (Rolle) und mit welchem Ergebnis?")));
        }
        if !catalog::is_date(reviewed_on) {
            return Err(invalid(tr!("Das Datum der Prüfung fehlt oder hat nicht die Form JJJJ-MM-TT.")));
        }
        if reviewer.is_some_and(|r| !state.members.contains_key(&r)) {
            return Err(not_found(tr!("Diese Person ist kein Mitglied des Reviews.")));
        }
        self.append(
            "SearchPeerReviewed",
            None,
            json!({
                "search_id": search_id.to_string(), "version": version, "reviewed_on": reviewed_on,
                "note": note.trim(), "reviewer": reviewer.map(|r| r.to_string()),
            }),
        )?;
        Ok(())
    }

    // ------------------------------------------------------------ Dubletten

    pub(crate) fn resolutions(&self) -> Result<Resolutions> {
        Ok(Resolutions::build(&self.store.events_of_types(&["DuplicatesResolved"])?))
    }

    /// Einträge insgesamt, exakte Dubletten aus dem Import und als Dublette entschiedene.
    pub(crate) fn duplicate_counts(&self, resolutions: &Resolutions) -> Result<(i64, i64, i64)> {
        let count = |sql: &str| -> Result<i64> { Ok(self.store.conn().query_row(sql, [], |r| r.get(0))?) };
        let mut resolved = 0;
        for id in resolutions.removed.keys() {
            // Zählt nur, was hier vorhanden und nicht schon exakte Dublette ist.
            if self.store.record(id)?.is_some_and(|r| r.duplicate_of.is_none()) {
                resolved += 1;
            }
        }
        Ok((
            count("SELECT count(*) FROM record")?,
            count("SELECT count(*) FROM record WHERE duplicate_of IS NOT NULL")?,
            resolved,
        ))
    }

    /// Mögliche Dubletten, über die noch nicht entschieden ist, die sichersten zuerst.
    pub fn duplicate_candidates(&self) -> Result<DuplicateList> {
        require(&self.state()?, &self.me.actor_id, &ROLES)?;
        let resolutions = self.resolutions()?;
        let (rules, rules_set) = self.duplicate_rules()?;
        let found = duplicates::candidates(&self.store.dup_records()?, &resolutions, &rules);
        let sources: BTreeMap<Uuid, String> = self.store.batches()?.into_iter().map(|b| (b.id, b.source)).collect();
        let source_of = |r: &RecordRow| sources.get(&r.batch_id).cloned().unwrap_or_default();
        // Vollständiger ist, wer Abstract und DOI hat; bei Gleichstand bleibt der erste.
        let weight = |r: &RecordRow| {
            2 * i64::from(!r.abstract_text.is_empty())
                + 2 * i64::from(!r.doi.is_empty())
                + i64::from(!r.pmid.is_empty())
        };
        // Wer schon in einer Stufe ist, bleibt: An ihm hängen Stimmen und Entscheidungen.
        let assigned: BTreeSet<Uuid> = self.store.assignments(None)?.into_iter().map(|a| a.record_id).collect();
        let mut pairs = Vec::new();
        for c in found.iter().take(PAIR_LIMIT) {
            let (Some(a), Some(b)) = (self.store.record(&c.a)?, self.store.record(&c.b)?) else { continue };
            let keep = match (assigned.contains(&a.id), assigned.contains(&b.id)) {
                (true, false) => a.id,
                (false, true) => b.id,
                _ if weight(&b) > weight(&a) => b.id,
                _ => a.id,
            };
            pairs.push(DuplicatePair {
                keep,
                a_source: source_of(&a),
                b_source: source_of(&b),
                similarity: c.similarity,
                level: c.level,
                fields: c.fields.clone(),
                a: a.into(),
                b: b.into(),
            });
        }
        let (_, n_exact, n_resolved) = self.duplicate_counts(&resolutions)?;
        Ok(DuplicateList {
            pairs,
            total: found.len(),
            n_safe: found.iter().filter(|c| c.level == duplicates::Level::Safe).count(),
            rules,
            rules_set,
            presets: ["careful", "standard", "thorough"].into_iter().filter_map(duplicates::Rules::preset).collect(),
            n_exact,
            n_resolved,
            n_distinct: resolutions.distinct.len(),
            external: self.external_duplicates()?,
        })
    }

    /// Entscheidet Paare: Dublette (mit dem Eintrag, der bleibt) oder keine. Eine spätere Entscheidung
    /// zum selben Paar ersetzt die frühere. Offene und geschlossene Stufen ändern sich nicht.
    pub fn resolve_duplicates(&self, pairs: &[PairDecision]) -> Result<usize> {
        self.resolve_duplicates_with(pairs, false)
    }

    /// Wie [`Review::resolve_duplicates`]; mit `bulk` bestätigt die Leitung sichere Paare gesammelt. Dann muss
    /// jedes Paar nach den geltenden Regeln gerade ein sicherer Vorschlag sein und als Dublette entschieden
    /// werden; das Ereignis trägt `bulk`, und der Methodentext zählt solche Paare getrennt (#55).
    pub fn resolve_duplicates_with(&self, pairs: &[PairDecision], bulk: bool) -> Result<usize> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        if pairs.is_empty() {
            return Err(invalid(tr!("Kein Paar gewählt.")));
        }
        for pair in pairs {
            for id in [&pair.a, &pair.b] {
                let record = self.store.record(id)?.ok_or_else(|| not_found(tr!("Eintrag nicht gefunden.")))?;
                if record.duplicate_of.is_some() {
                    return Err(invalid(tr!(
                        "„{}“ ist schon beim Import als Dublette erkannt.",
                        record.title.chars().take(60).collect::<String>()
                    )));
                }
            }
        }
        if bulk {
            let safe: BTreeSet<(Uuid, Uuid)> =
                duplicates::candidates(&self.store.dup_records()?, &self.resolutions()?, &self.duplicate_rules()?.0)
                    .into_iter()
                    .filter(|c| c.level == duplicates::Level::Safe)
                    .map(|c| (c.a, c.b))
                    .collect();
            for p in pairs {
                let pair = if p.a <= p.b { (p.a, p.b) } else { (p.b, p.a) };
                if p.decision != "duplicate" || !safe.contains(&pair) {
                    return Err(invalid(tr!("Gesammelt bestätigen lassen sich nur sichere Paare als Dublette.")));
                }
            }
        }
        for chunk in pairs.chunks(catalog::MAX_PAIRS) {
            let list: Vec<Value> = chunk
                .iter()
                .map(|p| {
                    let mut pair = json!({"a": p.a.to_string(), "b": p.b.to_string(), "decision": p.decision});
                    if let Some(keep) = p.keep {
                        pair["keep"] = json!(keep.to_string());
                    }
                    pair
                })
                .collect();
            let mut payload = json!({ "pairs": list });
            if bulk {
                payload["bulk"] = json!(true);
            }
            self.append("DuplicatesResolved", None, payload)?;
        }
        Ok(pairs.len())
    }

    /// Die geltenden Regeln für Dublettenvorschläge und ob die Leitung sie festgelegt hat.
    pub fn duplicate_rules(&self) -> Result<(duplicates::Rules, bool)> {
        Ok(duplicates::rules(&self.store.events_of_types(&["DuplicateRulesSet"])?))
    }

    /// Die Leitung legt fest, wie Dubletten vorgeschlagen werden. Gilt für alle im Team, sobald sie das Paket
    /// haben; schon entschiedene Paare bleiben, wie sie sind. Gleiche Regeln schreiben nichts.
    pub fn set_duplicate_rules(&self, rules: &duplicates::Rules) -> Result<bool> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        let mut rules = rules.clone();
        rules.version = duplicates::RULES_VERSION;
        rules.fields.sort_by_key(|f| duplicates::FIELDS.iter().position(|x| x == f));
        rules.fields.dedup();
        rules.check().map_err(invalid)?;
        if self.duplicate_rules()?.0 == rules {
            return Ok(false);
        }
        self.append("DuplicateRulesSet", None, serde_json::to_value(&rules).map_err(|e| invalid(e.to_string()))?)?;
        Ok(true)
    }

    /// Vermerke über Dubletten, die vor dem Import in einer anderen Anwendung entfernt wurden.
    pub(crate) fn external_duplicates(&self) -> Result<Vec<External>> {
        Ok(duplicates::externals(&self.store.events_of_types(&["ExternalDuplicatesRecorded"])?))
    }

    /// Vermerkt, wie viele Dubletten vor dem Import in einer anderen Anwendung entfernt wurden. Ohne
    /// `entry` entsteht ein neuer Vermerk, mit `entry` wird der bestehende ersetzt; die Anzahl 0 nimmt
    /// ihn zurück. Die App hat diese Einträge nie gesehen: Die Zahl ist eine Angabe der Leitung.
    pub fn record_external_duplicates(
        &self,
        entry: Option<&Uuid>,
        tool: &str,
        removed: i64,
        note: &str,
    ) -> Result<Uuid> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        let known = self.external_duplicates()?;
        let (id, tool) = match entry {
            None if removed == 0 => return Err(invalid(tr!("Trag ein, wie viele Dubletten entfernt wurden."))),
            None => (Uuid::new_v4(), tool.trim().to_string()),
            Some(id) => {
                let found =
                    known.iter().find(|x| &x.id == id).ok_or_else(|| not_found(tr!("Vermerk nicht gefunden.")))?;
                // Beim Zurücknehmen bleibt der Name stehen, auch wenn das Feld geleert wurde.
                (*id, if removed == 0 && tool.trim().is_empty() { found.tool.clone() } else { tool.trim().to_string() })
            }
        };
        if tool.is_empty() {
            return Err(invalid(tr!("Nenn die Anwendung, in der die Dubletten entfernt wurden.")));
        }
        self.append(
            "ExternalDuplicatesRecorded",
            None,
            json!({"entry": id.to_string(), "tool": tool, "removed": removed, "note": note.trim()}),
        )?;
        Ok(id)
    }

    pub fn records(&self, query: Option<&str>, include_duplicates: bool) -> Result<Vec<RecordItem>> {
        let rows = self.store.records_where("ORDER BY title, id", &[])?;
        let q = query.map(str::to_lowercase).filter(|q| !q.is_empty());
        let resolutions = self.resolutions()?;
        Ok(rows
            .into_iter()
            .filter(|r| include_duplicates || (r.duplicate_of.is_none() && !resolutions.is_removed(&r.id)))
            .filter(|r| {
                q.as_ref().is_none_or(|q| {
                    r.title.to_lowercase().contains(q)
                        || r.abstract_text.to_lowercase().contains(q)
                        || r.authors.to_lowercase().contains(q)
                })
            })
            .map(RecordItem::from)
            .collect())
    }

    // ------------------------------------------------------------ Überblick

    pub fn detail(&self) -> Result<ReviewDetail> {
        let state = self.state()?;
        let role =
            state.role_of(&self.me.actor_id).ok_or_else(|| forbidden(tr!("Du bist nicht Mitglied dieses Reviews.")))?;
        let (n_records, n_exact, n_resolved) = self.duplicate_counts(&self.resolutions()?)?;
        let events = self.import_events()?;
        let imports = self
            .store
            .batches()?
            .into_iter()
            .map(|batch| {
                let event = events.iter().find(|e| e.batch_id == Some(batch.id));
                ImportView {
                    origin: event.map(|e| e.origin.clone()).unwrap_or_default(),
                    search_id: event.and_then(|e| e.search).map(|s| s.0),
                    search_version: event.and_then(|e| e.search).map(|s| s.1),
                    batch,
                }
            })
            .collect();
        Ok(ReviewDetail {
            id: self.id()?,
            title: state.title.clone(),
            role: role.to_string(),
            me: self.me.actor_id,
            members: self.members()?,
            n_records,
            n_duplicates: n_exact + n_resolved,
            n_external_duplicates: self.external_duplicates()?.iter().map(|x| x.removed).sum(),
            criteria: Criteria::from_payload(state.criteria.as_ref()),
            stages: self.list_stages()?,
            imports,
            workflow: self.workflow_view(&state)?,
            ai_allowed: state.ai_allowed(),
        })
    }

    fn workflow_view(&self, state: &ReviewState) -> Result<WorkflowView> {
        let workflow = self.workflow()?;
        let stages = self.stage_states(state)?;
        let stations = workflow.stations(&self.facts(state, &workflow, &stages)?, &stages);
        // Texte der Vorlage in der geltenden Sprache; im Log bleibt sie, wie sie veröffentlicht wurde.
        let shown = workflow.template.localized();
        Ok(WorkflowView {
            published: workflow.published(),
            version: workflow.version,
            template_key: shown.key,
            template_name: shown.name,
            review_type: shown.review_type,
            terms: shown.terms,
            criteria_schema: shown.criteria_schema,
            stations,
        })
    }

    // ------------------------------------------------------------ Stufen

    pub fn list_stages(&self) -> Result<Vec<StageView>> {
        let state = self.state()?;
        state.stage_ids.iter().map(|id| Ok(stage_view(&self.stage_state(id)?))).collect()
    }

    pub fn get_stage(&self, stage_id: &Uuid) -> Result<StageView> {
        Ok(stage_view(&self.stage_state(stage_id)?))
    }

    pub fn open_stage(&self, params: &OpenStage) -> Result<StageView> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        if !matches!(params.maybe_as.as_deref(), None | Some("include") | Some("exclude")) {
            return Err(invalid(tr!("maybe_as muss leer, include oder exclude sein.")));
        }
        let name = params.name.trim();
        if name.is_empty() {
            return Err(invalid(tr!("Name der Stufe fehlt.")));
        }
        if params.min_reviewers < 1 {
            return Err(invalid(tr!("Mindestens eine Stimme je Record ist nötig.")));
        }

        // Station, Sperren und Regeln aus der Vorlage
        let workflow = self.workflow()?;
        let stages = self.stage_states(&state)?;
        let views = workflow.stations(&self.facts(&state, &workflow, &stages)?, &stages);
        let key = match (&params.station, workflow.published()) {
            (Some(key), _) => key.clone(),
            (None, false) => workflow.template.default_station().map(|s| s.key.clone()).unwrap_or_default(),
            (None, true) => return Err(invalid(tr!("Zu welcher Station gehört die Stufe? Die Angabe fehlt."))),
        };
        let station = workflow.template.station(&key).ok_or_else(|| not_found(tr!("Diese Station gibt es nicht.")))?;
        let is_form = station.kind == "form";
        if !is_form && station.kind != "screening" {
            return Err(invalid(tr!("Die Station „{}“ arbeitet nicht mit Stufen.", station.label)));
        }
        // Formular-Stufen arbeiten mit der geltenden Version; die Nummer beim Öffnen steht im Log.
        let form = match is_form {
            true => Some(self.form_for(station, params.form_id.as_ref())?),
            false => None,
        };
        let view = views.iter().find(|v| v.key == key).ok_or_else(|| not_found(tr!("Diese Station gibt es nicht.")))?;
        if let Some(blocker) = view.blocked_by.first() {
            return Err(conflict(tr!(
                "Die Station „{}“ ist gesperrt: „{}“ ist noch nicht abgeschlossen. Die Leitung kann das mit einer Begründung übersteuern.",
                station.label, blocker.label
            )));
        }
        // Bewertungsrunden je Studiendesign dürfen nebeneinander laufen, solange sich ihre Quellenarten
        // nicht überschneiden; jede Quelle bleibt so in höchstens einer offenen Runde.
        let appraisal = station.form.as_deref() == Some("appraisal");
        let beside = |round: &workflow::RoundView| {
            appraisal
                && !params.source_types.is_empty()
                && stages.iter().find(|s| s.config.id == round.stage_id).is_some_and(|s| {
                    !s.config.source_types.is_empty()
                        && s.config.source_types.iter().all(|t| !params.source_types.contains(t))
                })
        };
        if !station.free_rounds && view.rounds.iter().any(|r| !r.closed && !beside(r)) {
            return Err(conflict(match appraisal {
                true => tr!(
                    "In der Station „{}“ ist noch eine Stufe offen. Daneben geht nur eine Runde für andere Quellenarten; beide Runden brauchen dafür eine Wahl der Quellenarten.",
                    station.label
                ),
                false => tr!("In der Station „{}“ ist noch eine Stufe offen.", station.label),
            }));
        }
        let round = view.rounds.last().map_or(0, |r| r.round) + 1;
        let rules = workflow.template.rules_for(station);
        let decision_rule = params.decision_rule.clone().unwrap_or_else(|| rules.decision_rule.value.clone());
        let conflict_rule = params.conflict_rule.clone().unwrap_or_else(|| rules.conflict_rule.value.clone());
        if !workflow::DECISION_RULES.contains(&decision_rule.as_str()) {
            return Err(invalid(tr!("Unbekannte Auswahlregel.")));
        }
        if is_form && decision_rule == "liberal" {
            return Err(invalid(tr!("Extrahiert wird doppelt oder einfach mit Prüfung.")));
        }
        if !workflow::CONFLICT_RULES.contains(&conflict_rule.as_str()) {
            return Err(invalid(tr!("Unbekannte Klärungsregel.")));
        }
        let label = &station.label;
        let fixed = |editable: bool, same: bool, message: &dyn Fn() -> String| -> Result<()> {
            if editable || same {
                Ok(())
            } else {
                Err(invalid(message()))
            }
        };
        fixed(rules.decision_rule.editable, decision_rule == rules.decision_rule.value, &|| {
            tr!("Die Vorlage legt die Auswahlregel für die Station „{}“ fest.", label)
        })?;
        fixed(rules.conflict_rule.editable, conflict_rule == rules.conflict_rule.value, &|| {
            tr!("Die Vorlage legt die Klärungsregel für die Station „{}“ fest.", label)
        })?;
        fixed(rules.min_reviewers.editable, params.min_reviewers == rules.min_reviewers.value, &|| {
            tr!("Die Vorlage legt die Zahl der Stimmen für die Station „{}“ fest.", label)
        })?;
        fixed(rules.maybe_as.editable, params.maybe_as == rules.maybe_as.value, &|| {
            tr!("Die Vorlage legt die Maybe-Regel für die Station „{}“ fest.", label)
        })?;
        fixed(rules.blind.editable, params.blind == rules.blind.value, &|| {
            tr!("Die Vorlage legt die Verblindung für die Station „{}“ fest.", label)
        })?;
        let verify = if decision_rule == "single_verified" {
            if params.blind {
                return Err(invalid(tr!(
                    "Bei „eine Stimme mit Prüfung“ sieht die zweite Person die Ausschlüsse. Die Stufe kann deshalb nicht verblindet sein."
                )));
            }
            let default = &rules.verify.value;
            let mut verify = params.verify.clone().unwrap_or(Verify {
                scope: default.scope.clone(),
                percent: default.percent,
                seed: None,
                records: vec![],
                origin: String::new(),
            });
            if !rules.verify.editable && (verify.scope != default.scope || verify.percent != default.percent) {
                return Err(invalid(tr!("Die Regeln legen die Prüfmenge für die Station „{}“ fest.", label)));
            }
            verify.origin = verify.origin.trim().to_string();
            if verify.scope != "list" {
                verify.records.clear();
                verify.origin.clear();
            }
            match verify.scope.as_str() {
                "all" => (verify.percent, verify.seed) = (None, None),
                "list" => {
                    (verify.percent, verify.seed) = (None, None);
                    let ids: Vec<Uuid> = verify
                        .records
                        .iter()
                        .map(|r| Uuid::parse_str(r).map_err(|_| invalid(tr!("Ungültige ID eines Eintrags."))))
                        .collect::<Result<_>>()?;
                    verify.records = self.active_ids(&ids)?.into_iter().map(|id| id.to_string()).collect();
                    if verify.records.is_empty() {
                        return Err(invalid(tr!("Die Liste der zu prüfenden Einträge ist leer.")));
                    }
                }
                "sample" => {
                    if !verify.percent.is_some_and(|p| (1..=100).contains(&p)) {
                        return Err(invalid(tr!("Der Anteil der Stichprobe muss zwischen 1 und 100 Prozent liegen.")));
                    }
                    verify.seed = Some(verify.seed.unwrap_or_else(|| rand::thread_rng().gen_range(1..2_147_483_647)));
                }
                _ => {
                    return Err(invalid(tr!(
                        "Die Prüfung gilt für alle Ausschlüsse, eine Stichprobe oder eine vorgegebene Liste."
                    )))
                }
            }
            Some(verify)
        } else {
            None
        };
        let criteria = Criteria::from_payload(state.criteria.as_ref());
        let reason_required = params.reason_required.unwrap_or(rules.reason_required.value);
        if !rules.reason_required.editable && reason_required != rules.reason_required.value {
            return Err(invalid(tr!("Die Regeln legen den Hauptgrund für die Station „{}“ fest.", station.label)));
        }
        let ai_second_vote = params.ai_second_vote.unwrap_or(rules.ai_second_vote.value);
        if !rules.ai_second_vote.editable && ai_second_vote != rules.ai_second_vote.value {
            return Err(invalid(tr!(
                "Die Regeln legen für die Station „{}“ fest, ob ein KI-Screening eine zweite Stimme auslöst.",
                station.label
            )));
        }
        if station.reason_required && !reason_required {
            return Err(invalid(tr!(
                "Die Vorlage verlangt in der Station „{}“ für jeden Ausschluss einen Hauptgrund.",
                station.label
            )));
        }
        if reason_required && criteria.reason_codes().is_empty() {
            return Err(invalid(tr!(
                "In dieser Stufe braucht jeder Ausschluss einen Hauptgrund. Dafür fehlen Ausschlusskriterien mit Kürzel."
            )));
        }
        let source_stage = params.source_stage.or(view.defaults.as_ref().and_then(|d| d.source_stage));

        let resolutions = self.resolutions()?;
        let sample_scope = matches!(params.scope.as_str(), "sample" | "list");
        let mut seed = params.seed;
        let ids: Vec<String> = match params.scope.as_str() {
            "all" | "sample" if is_form => {
                let per_type = sample_scope.then(|| params.sample_size.unwrap_or(PILOT_PER_TYPE));
                self.form_stage_ids(per_type, &mut seed, &params.source_types)?
            }
            _ if is_form => return Err(invalid(tr!("Eine Formular-Stufe bekommt alle Quellen oder eine Stichprobe."))),
            "list" => {
                let ids = self.active_ids(&params.record_ids)?;
                if ids.is_empty() {
                    return Err(invalid(tr!("Die Liste der Einträge für diese Stufe ist leer.")));
                }
                ids.into_iter().map(|id| id.to_string()).collect()
            }
            "from_stage" => {
                let source_id = source_stage.ok_or_else(|| invalid(tr!("Quellstufe fehlt.")))?;
                let source = self.stage_state(&source_id)?;
                // Speist eine Station mit festen Runden, zählen alle ihre Runden: Was eine frühere
                // Runde eingeschlossen hat, geht nicht verloren, wenn später eine weitere dazukam.
                let feeding = workflow.station_of(&source).filter(|s| {
                    workflow.published()
                        && !s.free_rounds
                        && station.input.as_ref().and_then(|i| i.station.as_deref()) == Some(s.key.as_str())
                });
                let mut sources: Vec<&StageState> = match feeding {
                    Some(feeding) => {
                        stages.iter().filter(|s| workflow.station_of(s).is_some_and(|x| x.key == feeding.key)).collect()
                    }
                    None => vec![&source],
                };
                sources.sort_by_key(|s| s.config.round);
                // Die Zuweisungen der neuen Stufe gehen an alle: Sie verrieten, was die Quellstufe einschloss.
                if let Some(blind) = sources.iter().find(|s| s.blind_active()) {
                    return Err(conflict(tr!(
                        "„{}“ ist noch verblindet. Entblinde die Stufe, bevor eine weitere aus ihren Einschlüssen entsteht.",
                        blind.config.name
                    )));
                }
                let mut decided: BTreeMap<Uuid, bool> = BTreeMap::new();
                for stage in sources {
                    for (id, d) in stage.final_decisions() {
                        let Ok(id) = Uuid::parse_str(&id) else { continue };
                        decided.insert(id, d.decision.as_deref() == Some("include"));
                    }
                }
                // Was inzwischen als Dublette entschieden ist, geht als der Eintrag in die Folgestufe, der bleibt.
                resolutions
                    .carry_to_kept(decided)
                    .into_iter()
                    .filter(|(_, included)| *included)
                    .map(|(id, _)| id.to_string())
                    .collect()
            }
            "all" | "sample" => {
                let mut ids: Vec<String> = self
                    .store
                    .records_where("WHERE duplicate_of IS NULL", &[])?
                    .into_iter()
                    .filter(|r| !resolutions.is_removed(&r.id))
                    .map(|r| r.id.to_string())
                    .collect();
                ids.sort();
                if params.scope == "sample" {
                    let s = seed.unwrap_or_else(|| rand::thread_rng().gen_range(1..2_147_483_647));
                    seed = Some(s);
                    let amount = (params.sample_size.unwrap_or(25).max(1) as usize).min(ids.len());
                    let mut rng = ChaCha8Rng::seed_from_u64(s as u64);
                    let picked = sample(&mut rng, ids.len(), amount).into_vec();
                    ids = picked.into_iter().map(|i| ids[i].clone()).collect();
                }
                ids
            }
            _ => return Err(invalid(tr!("Unbekannter Umfang der Stufe."))),
        };
        // Stationen mit festen Runden legen nichts doppelt vor: Eine weitere Runde bekommt nur, was in
        // keiner früheren war, etwa die Treffer der Zitationssuche. Stichproben ziehen jedes Mal neu.
        // Was eine geschlossene Runde ohne Entscheidung ließ, etwa weil die zweite Stimme fehlte, geht
        // in die nächste Runde mit.
        let mut earlier: BTreeSet<Uuid> = BTreeSet::new();
        let mut carried: BTreeSet<Uuid> = BTreeSet::new();
        if workflow.published() && !station.free_rounds && !sample_scope {
            for round in &view.rounds {
                // Ein anderes Formular (etwa ein zweites Bewertungsinstrument) bearbeitet dieselben Quellen neu.
                let round_form = stages.iter().find(|s| s.config.id == round.stage_id).and_then(|s| s.config.form_id);
                if is_form && round_form != form.as_ref().map(|f| f.id) {
                    continue;
                }
                // Abgeschlossen ist im Screening, was entschieden ist, im Formular, was abgeglichen ist.
                let decided: BTreeSet<String> = match (round.closed, is_form) {
                    (false, _) => BTreeSet::new(),
                    (true, false) => self
                        .stage_state(&round.stage_id)?
                        .final_decisions()
                        .into_iter()
                        .filter(|(_, d)| d.decision.is_some())
                        .map(|(id, _)| id)
                        .collect(),
                    (true, true) => {
                        let parts = self.form_parts(&round.stage_id, &ROLES)?;
                        self.store
                            .assignments(Some(&round.stage_id))?
                            .into_iter()
                            .map(|a| a.record_id.to_string())
                            .filter(|id| parts.compare(id).status == "done")
                            .collect()
                    }
                };
                for a in self.store.assignments(Some(&round.stage_id))? {
                    match !round.closed || decided.contains(&a.record_id.to_string()) {
                        true => {
                            earlier.insert(a.record_id);
                        }
                        false => {
                            carried.insert(a.record_id);
                        }
                    }
                }
            }
            carried.retain(|id| !earlier.contains(id));
        }
        let fulltexts = match station.requires_fulltext {
            true => Some(self.fulltexts()?),
            false => None,
        };
        let ids: Vec<String> = ids
            .into_iter()
            .filter(|id| {
                Uuid::parse_str(id)
                    .is_ok_and(|id| !earlier.contains(&id) && fulltexts.as_ref().is_none_or(|f| f.is_retrieved(&id)))
            })
            .collect();
        if ids.is_empty() {
            return Err(invalid(match (station.requires_fulltext, earlier.is_empty()) {
                _ if is_form && earlier.is_empty() => tr!("Es gibt noch keine eingeschlossenen Quellen."),
                (true, true) => tr!("Für diese Stufe ist noch kein Volltext beschafft."),
                (true, false) => tr!("Seit der letzten Runde ist kein weiterer Volltext beschafft worden."),
                (false, true) => tr!("Für diese Stufe gibt es keine Records."),
                (false, false) => tr!("Seit der letzten Runde ist nichts Neues dazugekommen."),
            }));
        }
        let stage_id = Uuid::new_v4();
        let tx = self.store.conn().unchecked_transaction()?;
        for (position, id) in ids.iter().enumerate() {
            self.store.insert_assignment(&AssignmentRow {
                stage_instance_id: stage_id,
                record_id: parse_record_id(id)?,
                position: position as i64,
            })?;
        }
        let mut payload = json!({
            "name": name, "kind": params.kind, "blind": params.blind, "min_reviewers": params.min_reviewers,
            "maybe_as": params.maybe_as, "criteria_version": criteria.version.to_string(),
            "scope": params.scope, "sample_size": if sample_scope { Some(ids.len()) } else { None },
            "seed": if params.scope == "sample" { seed } else { None },
            "source_stage": if params.scope == "from_stage" { source_stage.map(|s| s.to_string()) } else { None },
            "n_records": ids.len(), "record_ids_sha256": self.store.assignment_digest(&stage_id)?,
            "station": key, "round": round, "decision_rule": decision_rule, "conflict_rule": conflict_rule,
            "verify": verify, "reason_required": reason_required, "ai_second_vote": ai_second_vote,
        });
        if let Some(roles) = self.checked_roles(&state, params.roles.as_ref(), &decision_rule)? {
            payload["roles"] = json!(roles);
        }
        if !params.voters.is_empty() {
            let voters: BTreeSet<Uuid> = params.voters.iter().copied().collect();
            if voters.iter().any(|a| !state.role_of(a).is_some_and(|r| WRITE_ROLES.contains(&r))) {
                return Err(invalid(tr!("Abstimmen können nur Mitglieder, die abstimmen dürfen.")));
            }
            let needed = if decision_rule == "single_verified" { 2 } else { params.min_reviewers.max(1) as usize };
            if voters.len() < needed {
                return Err(invalid(tr!(
                    "Die Runde braucht {} Stimmen je Eintrag; ausgewählt sind zu wenige Personen ({}).",
                    needed,
                    voters.len()
                )));
            }
            payload["voters"] = json!(voters);
        }
        let n_carried = ids.iter().filter(|id| Uuid::parse_str(id).is_ok_and(|id| carried.contains(&id))).count();
        if n_carried > 0 {
            payload["carried"] = json!(n_carried);
        }
        if params.scope == "list" && !params.list_origin.trim().is_empty() {
            payload["list_origin"] = json!(params.list_origin.trim());
        }
        if let Some(form) = &form {
            payload["form_id"] = json!(form.id);
            payload["form_version"] = json!(form.current().version);
            let mut types: Vec<&str> = params.source_types.iter().map(|t| t.trim()).filter(|t| !t.is_empty()).collect();
            types.sort();
            types.dedup();
            if !types.is_empty() {
                payload["source_types"] = json!(types);
            }
        }
        self.append("StageInstanceOpened", Some(stage_id), payload)?;
        if params.carry_ai {
            // Das KI-Screening früherer Runden gilt für die Einträge, die diese Runde bekommt.
            let here: BTreeSet<&String> = ids.iter().collect();
            for round in &view.rounds {
                let earlier_stage = self.stage_state(&round.stage_id)?;
                for s in earlier_stage.ai_screenings.values() {
                    let decisions: BTreeMap<&String, &String> =
                        s.decisions.iter().filter(|(r, _)| here.contains(r)).collect();
                    if decisions.is_empty() {
                        continue;
                    }
                    self.append(
                        "AiScreeningRecorded",
                        Some(stage_id),
                        json!({
                            "entry": Uuid::new_v4().to_string(), "model": s.model, "prompt": s.prompt, "runs": s.runs,
                            "rule": s.rule, "note": s.note,
                            // Ins Log kommt nichts Übersetztes: Name der Runde und Datei, wie sie sind.
                            "source": format!("{} · {}", earlier_stage.config.name, s.source),
                            "decisions": decisions,
                        }),
                    )?;
                }
            }
        }
        // Vorgabe der Station für Teilmengen: Aufteilung und Personen entstehen mit der Runde.
        if let Some(plan) = station.subsets.clone() {
            self.apply_subset_plan(&stage_id, &plan)?;
        }
        tx.commit()?;
        self.get_stage(&stage_id)
    }

    /// Einträge des Reviews ohne entfernte Dubletten.
    pub(crate) fn active_records(&self) -> Result<Vec<RecordRow>> {
        let resolutions = self.resolutions()?;
        Ok(self
            .store
            .records_where("WHERE duplicate_of IS NULL", &[])?
            .into_iter()
            .filter(|r| !resolutions.is_removed(&r.id))
            .collect())
    }

    /// Ordnet die Zeilen einer Datei aus einem anderen Programm den Einträgen zu, etwa eine dort
    /// gezogene Stichprobe. Nur eine Projektion; gespeichert wird nichts.
    pub fn match_records(&self, text: &str) -> Result<matching::RecordMatch> {
        require(&self.state()?, &self.me.actor_id, &WRITE_ROLES)?;
        let table = matching::read_table(text);
        if table.rows.is_empty() {
            return Err(invalid(tr!("Die Datei enthält keine Zeilen.")));
        }
        Ok(matching::match_table(&table, &self.active_records()?))
    }

    /// Prüft Rollen einer Runde: nur bei „eine Stimme, zweite Person prüft“, nur Personen mit
    /// Schreibrecht, mindestens eine erste Person. Ohne Erste: keine Rollen.
    fn checked_roles(&self, state: &ReviewState, roles: Option<&Roles>, rule: &str) -> Result<Option<Roles>> {
        let Some(roles) = roles.filter(|r| !r.first.is_empty()) else { return Ok(None) };
        if rule != "single_verified" {
            return Err(invalid(tr!("Rollen gibt es nur bei „eine Stimme, zweite Person prüft“.")));
        }
        for actor in roles.first.iter().chain(&roles.second) {
            if !state.role_of(actor).is_some_and(|r| WRITE_ROLES.contains(&r)) {
                return Err(invalid(tr!("Rollen bekommen nur Mitglieder, die abstimmen dürfen.")));
            }
        }
        if roles.second.is_empty() {
            return Err(invalid(tr!("Wer prüft? Mindestens eine Person für die zweite Stimme fehlt.")));
        }
        Ok(Some(roles.clone()))
    }

    /// Ändert die Regeln einer offenen Runde mit Begründung (`StageRulesChanged`). Was die Regeln der
    /// Station fest vorgeben, bleibt fest. Verblindung, Umfang und Hauptgrund-Pflicht ändern sich nicht;
    /// Dritt-Entscheid nur, solange es keine Klärung gibt.
    pub fn change_stage_rules(&self, stage_id: &Uuid, changes: &RuleChanges, reason: &str) -> Result<StageView> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        let stage = self.stage_state(stage_id)?;
        if stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        if stage.config.form_id.is_some() {
            return Err(invalid(tr!("Die Regeln einer Formular-Stufe lassen sich nach dem Öffnen nicht ändern.")));
        }
        let reason = reason.trim();
        if reason.is_empty() {
            return Err(invalid(tr!("Warum ändern sich die Regeln? Die Begründung fehlt.")));
        }
        let workflow = self.workflow()?;
        let station = workflow.station_of(&stage);
        let rules = station.map(|s| workflow.template.rules_for(s));
        let c = &stage.config;
        let mut out = serde_json::Map::new();
        let fixed = |editable: bool, label: String| -> Result<()> {
            match editable {
                true => Ok(()),
                false => Err(invalid(tr!("Die Regeln der Station legen „{}“ fest.", label))),
            }
        };
        let rule = changes.decision_rule.clone().unwrap_or_else(|| c.decision_rule.clone());
        if let Some(v) = changes.decision_rule.as_ref().filter(|v| **v != c.decision_rule) {
            if !workflow::DECISION_RULES.contains(&v.as_str()) {
                return Err(invalid(tr!("Unbekannte Auswahlregel.")));
            }
            if v == "single_verified" && c.blind && !stage.unblinded {
                return Err(invalid(tr!(
                    "Bei „eine Stimme mit Prüfung“ sieht die zweite Person die Ausschlüsse. Die Stufe kann deshalb nicht verblindet sein."
                )));
            }
            fixed(rules.as_ref().is_none_or(|r| r.decision_rule.editable), tr!("Auswahlregel"))?;
            out.insert("decision_rule".into(), json!(v));
        }
        if let Some(v) = changes.min_reviewers.filter(|v| *v != c.min_reviewers) {
            if v < 1 {
                return Err(invalid(tr!("Mindestens eine Stimme je Record ist nötig.")));
            }
            fixed(rules.as_ref().is_none_or(|r| r.min_reviewers.editable), tr!("Stimmen je Eintrag"))?;
            out.insert("min_reviewers".into(), json!(v));
        }
        if let Some(v) = &changes.maybe_as {
            let v = Some(v.as_str()).filter(|v| !v.is_empty());
            if v != c.maybe_as.as_deref() {
                if v.is_some_and(|v| !matches!(v, "include" | "exclude")) {
                    return Err(invalid(tr!("maybe_as muss leer, include oder exclude sein.")));
                }
                fixed(rules.as_ref().is_none_or(|r| r.maybe_as.editable), tr!("„Maybe“ zählt als"))?;
                out.insert("maybe_as".into(), json!(v));
            }
        }
        if let Some(v) = changes.conflict_rule.as_ref().filter(|v| **v != c.conflict_rule) {
            if !workflow::CONFLICT_RULES.contains(&v.as_str()) {
                return Err(invalid(tr!("Unbekannte Klärungsregel.")));
            }
            if v == "third_person" && !stage.consensus.is_empty() {
                return Err(conflict(tr!(
                    "Es gibt schon Klärungen; auf Dritt-Entscheid lässt sich die Runde nicht mehr umstellen."
                )));
            }
            fixed(rules.as_ref().is_none_or(|r| r.conflict_rule.editable), tr!("Klärung"))?;
            out.insert("conflict_rule".into(), json!(v));
        }
        if let Some(mut v) = changes.verify.clone() {
            if rule != "single_verified" {
                return Err(invalid(tr!(
                    "Eine Prüfmenge gibt es nur in Screening-Stufen mit „eine Stimme mit Prüfung“."
                )));
            }
            match v.scope.as_str() {
                "all" => {
                    (v.percent, v.seed, v.records) = (None, None, vec![]);
                }
                "sample" => {
                    if !v.percent.is_some_and(|p| (1..=100).contains(&p)) {
                        return Err(invalid(tr!("Der Anteil der Stichprobe muss zwischen 1 und 100 Prozent liegen.")));
                    }
                    v.seed = Some(v.seed.unwrap_or_else(|| rand::thread_rng().gen_range(1..2_147_483_647)));
                    v.records.clear();
                }
                "list" => {
                    let ids: Vec<Uuid> = v
                        .records
                        .iter()
                        .map(|r| Uuid::parse_str(r).map_err(|_| invalid(tr!("Ungültige ID eines Eintrags."))))
                        .collect::<Result<_>>()?;
                    v.records = self.active_ids(&ids)?.into_iter().map(|id| id.to_string()).collect();
                    if v.records.is_empty() {
                        return Err(invalid(tr!("Die Liste der zu prüfenden Einträge ist leer.")));
                    }
                    (v.percent, v.seed) = (None, None);
                }
                _ => {
                    return Err(invalid(tr!(
                        "Die Prüfung gilt für alle Ausschlüsse, eine Stichprobe oder eine vorgegebene Liste."
                    )))
                }
            }
            if c.verify.as_ref() != Some(&v) {
                fixed(rules.as_ref().is_none_or(|r| r.verify.editable), tr!("Prüfmenge"))?;
                out.insert("verify".into(), json!(v));
            }
        } else if rule == "single_verified" && c.verify.is_none() {
            out.insert("verify".into(), json!({"scope": "all"}));
        }
        if let Some(v) = changes.ai_second_vote.filter(|v| *v != c.ai_second_vote) {
            fixed(
                rules.as_ref().is_none_or(|r| r.ai_second_vote.editable),
                tr!("KI-Screening löst zweite Stimme aus"),
            )?;
            out.insert("ai_second_vote".into(), json!(v));
        }
        if let Some(r) = &changes.roles {
            let checked = self.checked_roles(&state, Some(r), &rule)?;
            if checked != c.roles {
                out.insert("roles".into(), json!(checked));
            }
        }
        if out.is_empty() {
            return Err(invalid(tr!("An den Regeln hat sich nichts geändert.")));
        }
        self.append("StageRulesChanged", Some(*stage_id), json!({"changes": out, "reason": reason}))?;
        self.get_stage(stage_id)
    }

    /// Prüft eine vorgegebene Liste von Einträgen: Jeder muss im Review sein und darf keine entfernte
    /// Dublette sein. Gibt die Liste ohne Wiederholungen in ihrer Reihenfolge zurück.
    fn active_ids(&self, ids: &[Uuid]) -> Result<Vec<Uuid>> {
        let active: BTreeSet<Uuid> = self.active_records()?.into_iter().map(|r| r.id).collect();
        let unknown = ids.iter().filter(|id| !active.contains(id)).count();
        if unknown > 0 {
            return Err(invalid(tr!(
                "{} Einträge der Liste sind nicht im Review oder als Dublette entfernt.",
                unknown
            )));
        }
        let mut seen = BTreeSet::new();
        Ok(ids.iter().copied().filter(|id| seen.insert(*id)).collect())
    }

    pub fn unblind_stage(&self, stage_id: &Uuid) -> Result<()> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        let stage = self.stage_state(stage_id)?;
        if !stage.blind_active() {
            return Err(conflict(tr!("Die Stufe ist nicht verblindet.")));
        }
        self.append("StageUnblinded", Some(*stage_id), json!({}))?;
        Ok(())
    }

    /// Was vor dem Schließen noch zu klären ist: strittige oder markierte Einträge, in einer
    /// Formular-Stufe Quellen mit Abweichungen.
    fn open_conflicts(&self, stage: &StageState) -> Result<usize> {
        if stage.config.form_id.is_some() {
            let parts = self.form_parts(&stage.config.id, &ROLES)?;
            let assigned = self.store.assignments(Some(&stage.config.id))?;
            return Ok(assigned
                .iter()
                .filter(|a| parts.compare(&a.record_id.to_string()).status == "conflict")
                .count());
        }
        let decisions = stage.final_decisions();
        Ok(decisions.values().filter(|d| matches!(d.status, "disagreement" | "needs_clarification")).count())
    }

    /// Schließt die Stufe und hält den Stand aller Ketten als Snapshot fest. Verblindet oder mit offenen
    /// Konflikten geht das nicht; Stichproben (Pilot) dürfen mit offenen Konflikten schließen, weil ihre
    /// Entscheidungen nicht weiterlaufen und eine neue Runde neu zieht.
    pub fn close_stage(&self, stage_id: &Uuid) -> Result<Snapshot> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        let stage = self.stage_state(stage_id)?;
        if stage.closed {
            return Err(conflict(tr!("Die Stufe ist bereits geschlossen.")));
        }
        // Nach dem Schließen ist nichts mehr zu klären. Eine verblindete Stufe bliebe für immer verblindet,
        // ein offener Konflikt für immer unentschieden: Beides wäre eine Sackgasse.
        if stage.blind_active() {
            return Err(conflict(tr!(
                "Die Stufe ist noch verblindet. Entblinde sie zuerst und kläre, was offen ist; danach lässt sie sich schließen."
            )));
        }
        let open = self.open_conflicts(&stage)?;
        if open > 0 && !stage.is_sample() {
            return Err(conflict(match stage.config.form_id {
                Some(_) => tr!(
                    "Quellen mit offenen Abweichungen: {}. Kläre sie zuerst; danach lässt sich die Stufe schließen.",
                    open
                ),
                None => tr!("Offene Konflikte: {}. Kläre sie zuerst; danach lässt sich die Stufe schließen.", open),
            }));
        }
        let label = format!("Abschluss {}", stage.config.name);
        let workflow = self.workflow()?;
        let gate = self.evaluate_gate(&workflow, &stage)?;
        let tx = self.store.conn().unchecked_transaction()?;
        self.append("StageInstanceClosed", Some(*stage_id), json!({"label": label}))?;
        if let Some(result) = &gate {
            let mut payload = serde_json::to_value(result)?;
            payload["station"] = json!(workflow.station_of(&stage).map(|s| s.key.clone()));
            payload["round"] = json!(stage.config.round);
            self.append("GateEvaluated", Some(*stage_id), payload)?;
        }
        let heads: Vec<Value> = self
            .store
            .heads()?
            .into_iter()
            .map(|(actor, stream, seq, hash)| json!({"actor_id": actor.to_string(), "stream": stream, "seq": seq, "hash": hash}))
            .collect();
        let hash = sha256_hex(to_canonical(&Value::Array(heads.clone()))?.as_bytes());
        let n_heads = heads.len();
        self.append("SnapshotTaken", Some(*stage_id), json!({"label": label, "heads": heads, "hash": hash}))?;
        tx.commit()?;
        Ok(Snapshot { label, hash, n_heads, gate })
    }

    // ------------------------------------------------------------ Abstimmen

    pub(crate) fn require_assigned(&self, stage_id: &Uuid, record_id: &str) -> Result<Uuid> {
        let id = parse_record_id(record_id)?;
        if !self.store.is_assigned(stage_id, &id)? {
            return Err(not_found(tr!("Der Record gehört nicht zu dieser Stufe.")));
        }
        Ok(id)
    }

    fn my_votes(&self, stage: &StageState) -> BTreeMap<String, String> {
        stage
            .votes
            .iter()
            .filter(|((_, actor), _)| *actor == self.me.actor_id)
            .map(|((record, _), v)| (record.clone(), v.decision.clone()))
            .collect()
    }

    pub fn my_stage_votes(&self, stage_id: &Uuid) -> Result<BTreeMap<String, String>> {
        Ok(self.my_votes(&self.stage_state(stage_id)?))
    }

    pub fn cast_vote(
        &self,
        stage_id: &Uuid,
        record_id: &str,
        decision: &str,
        primary_reason: Option<&str>,
        reasons: &[String],
        note: &str,
    ) -> Result<()> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &WRITE_ROLES)?;
        let stage = self.stage_state(stage_id)?;
        if stage.config.form_id.is_some() {
            return Err(invalid(tr!("Diese Stufe arbeitet mit einem Formular, nicht mit Stimmen.")));
        }
        if stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        if !DECISIONS.contains(&decision) {
            return Err(invalid(tr!("Entscheidung muss include, exclude oder maybe sein.")));
        }
        let record = self.require_assigned(stage_id, record_id)?.to_string();
        let previous = self.my_votes(&stage).get(&record).cloned();
        let (primary_reason, reasons) = clean_reasons(primary_reason, reasons);
        check_reasons(
            &stage_criteria(&state, &stage),
            stage.config.reason_required,
            decision,
            primary_reason,
            &reasons,
        )
        .map_err(invalid)?;
        let mut payload = json!({"record_id": record, "decision": decision, "reasons": reasons, "note": note});
        if let Some(code) = primary_reason {
            payload["primary_reason"] = json!(code);
        }
        let event_type = match previous {
            Some(previous) => {
                payload["previous"] = json!(previous);
                "VoteRevised"
            }
            None => "VoteCast",
        };
        self.append(event_type, Some(*stage_id), payload)?;
        Ok(())
    }

    /// Übernimmt die eigenen Entscheidungen aus der Datei eines anderen Programms, etwa Rayyan oder
    /// Covidence, als eigene Stimmen. Jede Person liest nur ihre eigene Datei ein: Die Stimmen
    /// tragen ihre Signatur, dazu den Tag der Entscheidung (`decided_on`) und den Dateinamen.
    ///
    /// Spalten: Kennung wie bei [`matching`], `decision` (include, exclude, maybe; auch Included,
    /// Excluded, Maybe), `exclusion_reason` oder `reasons` (Kürzel, durch Semikolon getrennt; das
    /// erste ist der Hauptgrund), `note`, `decided_on` oder `date`. Hat die Datei eine Spalte
    /// `stage` mit mehreren Werten, gilt nur `only`. Ohne `apply` wird nur gezählt.
    pub fn import_votes(
        &self,
        stage_id: &Uuid,
        filename: &str,
        text: &str,
        only: Option<&str>,
        apply: bool,
    ) -> Result<VoteImport> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &WRITE_ROLES)?;
        let stage = self.stage_state(stage_id)?;
        if stage.config.form_id.is_some() {
            return Err(invalid(tr!("Diese Stufe arbeitet mit einem Formular, nicht mit Stimmen.")));
        }
        if stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        let table = matching::read_table(text);
        if table.rows.is_empty() {
            return Err(invalid(tr!("Die Datei enthält keine Zeilen.")));
        }
        if !table.has("decision") {
            return Err(invalid(tr!("Die Datei braucht eine Spalte „decision“ mit include, exclude oder maybe.")));
        }
        let mut report = VoteImport {
            n_rows: table.rows.len(),
            filter_values: table.values("stage"),
            only: only.map(str::to_string),
            ..Default::default()
        };
        if report.filter_values.len() > 1 && only.is_none_or(|o| !report.filter_values.iter().any(|v| v == o)) {
            if apply {
                return Err(invalid(tr!("Die Datei enthält mehrere Stufen. Wähle, welche Zeilen gelten.")));
            }
            return Ok(report);
        }
        let criteria = stage_criteria(&state, &stage);
        let assigned: BTreeSet<Uuid> =
            self.store.assignments(Some(stage_id))?.into_iter().map(|a| a.record_id).collect();
        let matcher = matching::Matcher::new(&self.active_records()?);
        let mine = self.my_votes(&stage);
        let mine_full: BTreeMap<String, VoteInfo> = stage
            .votes
            .iter()
            .filter(|((_, a), _)| *a == self.me.actor_id)
            .map(|((r, _), v)| (r.clone(), v.clone()))
            .collect();
        // Je Eintrag gilt die letzte Zeile der Datei.
        let mut planned: BTreeMap<String, Value> = BTreeMap::new();
        for row in &table.rows {
            if report.filter_values.len() > 1 && table.get(row, &["stage"]) != only {
                continue;
            }
            let label = matching::label(&table, row);
            let Some(id) = matcher.find(&table, row) else {
                report.unmatched.push(label);
                continue;
            };
            if !assigned.contains(&id) {
                report.not_in_stage += 1;
                continue;
            }
            let raw = table.get(row, &["decision"]).unwrap_or_default().to_lowercase();
            let decision = match raw.as_str() {
                "include" | "included" | "einschluss" | "ein" | "yes" => "include",
                "exclude" | "excluded" | "ausschluss" | "aus" | "no" => "exclude",
                "maybe" | "unsure" | "vielleicht" => "maybe",
                _ => {
                    report.invalid.push(tr!("{}: Entscheidung „{}“ unbekannt", label, raw));
                    continue;
                }
            };
            let codes: Vec<String> = match decision {
                "exclude" => table
                    .get(row, &["exclusion_reason", "reasons", "reason"])
                    .unwrap_or_default()
                    .split([';', ',', '|'])
                    .map(|c| c.trim().to_string())
                    .filter(|c| !c.is_empty())
                    .collect(),
                _ => Vec::new(),
            };
            let (primary, reasons) = clean_reasons(codes.first().map(String::as_str), &codes);
            if let Err(e) = check_reasons(&criteria, stage.config.reason_required, decision, primary, &reasons) {
                report.invalid.push(format!("{label}: {e}"));
                continue;
            }
            let decided_on = table.get(row, &["decided_on", "date"]).map(|d| d.chars().take(10).collect::<String>());
            if decided_on.as_deref().is_some_and(|d| !catalog::is_date(d)) {
                report.invalid.push(tr!(
                    "{}: Datum „{}“ ist nicht in der Form JJJJ-MM-TT",
                    label,
                    decided_on.unwrap_or_default()
                ));
                continue;
            }
            let record = id.to_string();
            if planned.contains_key(&record) {
                report.repeated += 1;
            }
            let mut payload = json!({
                "record_id": record, "decision": decision, "reasons": reasons,
                "note": table.get(row, &["note", "comment"]).unwrap_or_default(),
                "imported_from": filename,
            });
            if let Some(code) = primary {
                payload["primary_reason"] = json!(code);
            }
            if let Some(day) = decided_on {
                payload["decided_on"] = json!(day);
            }
            planned.insert(record, payload);
        }
        for (record, mut payload) in planned {
            let same = mine_full.get(&record).is_some_and(|v| {
                v.decision == payload["decision"]
                    && v.reasons == string_list(payload.get("reasons"))
                    && v.note == payload["note"].as_str().unwrap_or_default()
            });
            if same {
                report.unchanged += 1;
                continue;
            }
            let event_type = match mine.get(&record) {
                Some(previous) => {
                    payload["previous"] = json!(previous);
                    report.revised += 1;
                    "VoteRevised"
                }
                None => {
                    report.cast += 1;
                    "VoteCast"
                }
            };
            if apply {
                self.append(event_type, Some(*stage_id), payload)?;
            }
        }
        report.applied = apply;
        Ok(report)
    }

    /// Übernimmt die eigenen Stimmen aus einer früheren Runde derselben Station für die Einträge,
    /// die diese Runde hat, etwa wenn eine Runde mit noch fehlenden zweiten Stimmen geschlossen
    /// wurde. Jede Person übernimmt nur ihre eigenen; der Tag der Entscheidung bleibt. Ohne `apply`
    /// wird nur gezählt.
    pub fn carry_votes(&self, stage_id: &Uuid, from_stage: &Uuid, apply: bool) -> Result<VoteImport> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &WRITE_ROLES)?;
        let stage = self.stage_state(stage_id)?;
        let from = self.stage_state(from_stage)?;
        if stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        if stage.config.form_id.is_some() || from.config.form_id.is_some() {
            return Err(invalid(tr!("Diese Stufe arbeitet mit einem Formular, nicht mit Stimmen.")));
        }
        if !self.may_carry(&stage, &from)? {
            return Err(invalid(tr!(
                "Stimmen lassen sich nur aus einer früheren Runde derselben Station oder aus einem Pilot derselben Ebene übernehmen."
            )));
        }
        if from.blind_active() && !from.closed {
            return Err(invalid(tr!("Die frühere Runde ist noch verblindet.")));
        }
        let assigned: BTreeSet<String> =
            self.store.assignments(Some(stage_id))?.into_iter().map(|a| a.record_id.to_string()).collect();
        let criteria = stage_criteria(&state, &stage);
        let mine = self.my_votes(&stage);
        let mut report = VoteImport { applied: apply, ..Default::default() };
        for ((record, actor), vote) in &from.votes {
            if *actor != self.me.actor_id {
                continue;
            }
            report.n_rows += 1;
            if !assigned.contains(record) {
                report.not_in_stage += 1;
                continue;
            }
            if mine.contains_key(record) {
                report.unchanged += 1;
                continue;
            }
            if let Err(e) = check_reasons(
                &criteria,
                stage.config.reason_required,
                &vote.decision,
                vote.primary_reason.as_deref(),
                &vote.reasons,
            ) {
                report.invalid.push(format!("{record}: {e}"));
                continue;
            }
            report.cast += 1;
            if apply {
                let mut payload = json!({
                    "record_id": record, "decision": vote.decision, "reasons": vote.reasons, "note": vote.note,
                    "decided_on": vote.decided_on.clone().unwrap_or_else(|| vote.at.chars().take(10).collect()),
                    "imported_from": from.config.name,
                });
                if let Some(code) = &vote.primary_reason {
                    payload["primary_reason"] = json!(code);
                }
                self.append("VoteCast", Some(*stage_id), payload)?;
            }
        }
        Ok(report)
    }

    /// Woraus eine Runde Stimmen übernehmen darf: aus einer früheren Runde derselben Station oder aus einer
    /// früher geöffneten Stichprobe (Pilot) einer anderen Station, die auf derselben Ebene prüft (beide mit
    /// oder beide ohne Volltext).
    fn may_carry(&self, stage: &StageState, from: &StageState) -> Result<bool> {
        if stage.config.station.is_some() && stage.config.station == from.config.station {
            return Ok(from.config.round < stage.config.round);
        }
        if !from.is_sample() || stage.is_sample() || from.config.opened_at > stage.config.opened_at {
            return Ok(false);
        }
        let workflow = self.workflow()?;
        let fulltext = |s: &StageState| workflow.station_of(s).map(|s| s.requires_fulltext);
        Ok(fulltext(stage) == fulltext(from))
    }

    /// Frühere Runden, aus denen die Person in dieser Runde Stimmen übernehmen kann, mit der Zahl ihrer
    /// eigenen Stimmen zu Einträgen dieser Runde, die hier noch fehlen.
    pub fn carry_sources(&self, stage_id: &Uuid) -> Result<Vec<CarrySource>> {
        let stage = self.stage_state(stage_id)?;
        if stage.config.form_id.is_some() || stage.closed {
            return Ok(Vec::new());
        }
        let assigned: BTreeSet<String> =
            self.store.assignments(Some(stage_id))?.into_iter().map(|a| a.record_id.to_string()).collect();
        let mine = self.my_votes(&stage);
        let mut out = Vec::new();
        for from in self.stage_states(&self.state()?)? {
            let other = from.config.id;
            if other == *stage_id {
                continue;
            }
            if from.config.form_id.is_some()
                || (from.blind_active() && !from.closed)
                || !self.may_carry(&stage, &from)?
            {
                continue;
            }
            let n = from
                .votes
                .keys()
                .filter(|(r, a)| *a == self.me.actor_id && assigned.contains(r) && !mine.contains_key(r))
                .count();
            if n > 0 {
                out.push(CarrySource { stage_id: other, name: from.config.name.clone(), n_votes: n });
            }
        }
        Ok(out)
    }

    pub fn flag_undecidable(&self, stage_id: &Uuid, record_id: &str, note: &str) -> Result<()> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &WRITE_ROLES)?;
        let stage = self.stage_state(stage_id)?;
        if stage.config.form_id.is_some() {
            return Err(invalid(tr!("Diese Stufe arbeitet mit einem Formular, nicht mit Stimmen.")));
        }
        if stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        let record = self.require_assigned(stage_id, record_id)?.to_string();
        self.append("RecordFlaggedUndecidable", Some(*stage_id), json!({"record_id": record, "note": note}))?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_consensus(
        &self,
        stage_id: &Uuid,
        record_id: &str,
        decision: &str,
        method: &str,
        primary_reason: Option<&str>,
        reasons: &[String],
        note: &str,
    ) -> Result<()> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &WRITE_ROLES)?;
        let stage = self.stage_state(stage_id)?;
        if stage.config.form_id.is_some() {
            return Err(invalid(tr!("Diese Stufe arbeitet mit einem Formular, nicht mit Stimmen.")));
        }
        if stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        if stage.blind_active() {
            return Err(forbidden(tr!("Die Stufe ist verblindet. Ein Konsens ist erst nach dem Entblinden möglich.")));
        }
        if !matches!(decision, "include" | "exclude") {
            return Err(invalid(tr!("Ein Konsens muss include oder exclude sein.")));
        }
        let record = self.require_assigned(stage_id, record_id)?.to_string();
        let third_person = stage.config.conflict_rule == "third_person";
        if third_person && stage.votes.contains_key(&(record.clone(), self.me.actor_id)) {
            return Err(forbidden(tr!(
                "In dieser Stufe entscheidet eine dritte Person. Du hast zu diesem Eintrag selbst abgestimmt."
            )));
        }
        // Gespräch, sonst dritte Person: Wer selbst abgestimmt hat, hält ein Gespräch fest; wer nicht
        // abgestimmt hat, entscheidet als dritte Person.
        let voted = stage.votes.contains_key(&(record.clone(), self.me.actor_id));
        // Entscheid der Leitung: auch ohne Konflikt, nur mit Begründung.
        if method == "lead" {
            require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
            if note.trim().is_empty() {
                return Err(invalid(tr!("Ein Entscheid der Leitung braucht eine Begründung.")));
            }
        }
        let method = match method {
            "" if third_person => "third_person",
            "" if stage.config.conflict_rule == "discussion_third" && !voted => "third_person",
            "" => "discussion",
            other => other,
        };
        let (primary_reason, reasons) = clean_reasons(primary_reason, reasons);
        check_reasons(
            &stage_criteria(&state, &stage),
            stage.config.reason_required,
            decision,
            primary_reason,
            &reasons,
        )
        .map_err(invalid)?;
        let mut payload =
            json!({"record_id": record, "decision": decision, "method": method, "reasons": reasons, "note": note});
        if let Some(code) = primary_reason {
            payload["primary_reason"] = json!(code);
        }
        self.append("ConsensusRecorded", Some(*stage_id), payload)?;
        Ok(())
    }

    pub(crate) fn record_item(&self, id: &str) -> Result<RecordItem> {
        let id = parse_record_id(id)?;
        self.store.record(&id)?.map(RecordItem::from).ok_or_else(|| not_found(tr!("Record nicht gefunden.")))
    }

    /// Fortschritt der eigenen Arbeit. Bei `liberal` und `single_verified` zählt nur, was von dieser
    /// Person noch gebraucht wird; bei `unanimous` sind das alle Einträge der Stufe.
    fn progress(&self, stage: &StageState) -> Result<Progress> {
        let done = self.my_votes(stage).len();
        if stage.config.decision_rule == "unanimous" && stage.subsets.is_none() && stage.config.voters.is_empty() {
            return Ok(Progress { done, total: stage.config.n_records.max(0) as usize });
        }
        let open = self
            .store
            .assignments(Some(&stage.config.id))?
            .into_iter()
            .filter(|a| stage.wants_vote_from(&a.record_id.to_string(), &self.me.actor_id))
            .count();
        Ok(Progress { done, total: done + open })
    }

    pub fn stage_detail(&self, stage_id: &Uuid) -> Result<StageDetail> {
        let state = self.state()?;
        let role = require(&state, &self.me.actor_id, &ROLES)?.to_string();
        let stage = self.stage_state(stage_id)?;
        let criteria = stage_criteria(&state, &stage);
        let template = self.workflow()?.template.localized();
        Ok(StageDetail {
            progress: self.progress(&stage)?,
            stage: stage_view(&stage),
            ranking: stage.ranking.last().filter(|r| r.method != "off").map(|r| r.method.clone()),
            role,
            newer_criteria: Criteria::from_payload(state.criteria.as_ref()).version > criteria.version,
            criteria,
            criteria_schema: template.criteria_schema,
            members: self.members()?,
            terms: template.terms,
            ai_allowed: state.ai_allowed(),
            ai_screenings: self.ai_screening_views(&stage, &stage.ai_screenings)?,
            ai_withdrawn: self.ai_screening_views(&stage, &stage.ai_withdrawn)?,
            extensions: stage
                .extensions
                .values()
                .map(|x| {
                    Ok(ExtensionView {
                        id: x.id,
                        n_records: x.records.len(),
                        n_done: x.records.iter().filter(|r| votes_on(&stage, r) > 1).count(),
                        source: x.source.clone(),
                        decision: x.decision.clone(),
                        percent: x.percent,
                        count: x.count,
                        seed: x.seed,
                        origin: x.origin.clone(),
                        note: x.note.clone(),
                        by: self.name_of(&x.by)?,
                        at: x.at.clone(),
                    })
                })
                .collect::<Result<_>>()?,
        })
    }

    /// Erweitert die Prüfmenge einer Stufe mit „eine Stimme mit Prüfung“, etwa weil eine Abweichung
    /// in der Stichprobe zum Einschluss führte. Nur die Leitung. Die Einträge werden einmal bestimmt
    /// und stehen im Ereignis; ohne `apply` nur die Vorschau.
    pub fn extend_verification(&self, stage_id: &Uuid, spec: &ExtendSpec, apply: bool) -> Result<ExtensionPreview> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        let stage = self.stage_state(stage_id)?;
        if stage.config.decision_rule != "single_verified" || stage.config.form_id.is_some() {
            return Err(invalid(tr!("Eine Prüfmenge gibt es nur in Screening-Stufen mit „eine Stimme mit Prüfung“.")));
        }
        if stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        if !catalog::EXTENSION_SOURCES.contains(&spec.source.as_str()) {
            return Err(invalid(tr!("Woher kommen die Einträge? Zufall, Liste oder alle.")));
        }
        if spec.decision.as_deref().is_some_and(|d| !DECISIONS.contains(&d)) {
            return Err(invalid(tr!("Entscheidung muss include, exclude oder maybe sein.")));
        }
        let assigned: Vec<String> = {
            let mut ids: Vec<String> =
                self.store.assignments(Some(stage_id))?.into_iter().map(|a| a.record_id.to_string()).collect();
            ids.sort();
            ids
        };
        // Schon in der Prüfmenge: aus der Liste beim Öffnen oder einer früheren Erweiterung.
        let covered = |r: &str| {
            stage.extended(r) || stage.config.verify.as_ref().is_some_and(|v| v.scope == "list" && v.covers(r))
        };
        let only_vote = |r: &str| {
            let votes: Vec<&VoteInfo> = stage.votes.iter().filter(|((rec, _), _)| rec == r).map(|(_, v)| v).collect();
            (votes.len() == 1).then(|| votes[0].decision.clone())
        };
        let pool: Vec<String> = assigned
            .iter()
            .filter(|r| !covered(r))
            .filter(|r| spec.decision.as_ref().is_none_or(|d| only_vote(r).as_deref() == Some(d.as_str())))
            .cloned()
            .collect();
        let mut seed = None;
        let mut skipped = 0;
        let picked: Vec<String> = match spec.source.as_str() {
            "all" => pool.clone(),
            "list" => {
                let wanted: BTreeSet<String> = spec.record_ids.iter().map(|id| id.to_string()).collect();
                skipped = wanted.iter().filter(|r| !pool.contains(r)).count();
                pool.iter().filter(|r| wanted.contains(*r)).cloned().collect()
            }
            _ => {
                let amount = match (spec.percent, spec.count) {
                    (Some(p), _) if (1..=100).contains(&p) => (assigned.len() as i64 * p + 50) / 100,
                    (None, Some(n)) if n >= 1 => n,
                    _ => {
                        return Err(invalid(tr!("Wie viele? Ein Anteil zwischen 1 und 100 Prozent oder eine Anzahl.")))
                    }
                };
                let s = spec.seed.unwrap_or_else(|| rand::thread_rng().gen_range(1..2_147_483_647));
                seed = Some(s);
                let amount = (amount.max(1) as usize).min(pool.len());
                let mut rng = ChaCha8Rng::seed_from_u64(s as u64);
                sample(&mut rng, pool.len(), amount).into_vec().into_iter().map(|i| pool[i].clone()).collect()
            }
        };
        let preview = ExtensionPreview {
            n_pool: pool.len(),
            n_records: picked.len(),
            n_done: picked.iter().filter(|r| votes_on(&stage, r) > 1).count(),
            n_skipped: skipped,
            seed,
            applied: apply,
        };
        if apply {
            if picked.is_empty() {
                return Err(invalid(tr!("Die Erweiterung wäre leer.")));
            }
            let mut payload = json!({
                "extension": Uuid::new_v4().to_string(), "source": spec.source, "records": picked,
                "origin": spec.origin.trim(), "note": spec.note.trim(),
            });
            for (key, value) in [("percent", spec.percent), ("count", spec.count), ("seed", seed)] {
                if let Some(v) = value.filter(|_| spec.source == "random") {
                    payload[key] = json!(v);
                }
            }
            if let Some(d) = &spec.decision {
                payload["decision"] = json!(d);
            }
            self.append("VerificationExtended", Some(*stage_id), payload)?;
        }
        Ok(preview)
    }

    /// Nimmt eine Erweiterung der Prüfmenge zurück; abgegebene Stimmen bleiben.
    pub fn withdraw_extension(&self, stage_id: &Uuid, extension: &Uuid) -> Result<()> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        let stage = self.stage_state(stage_id)?;
        let known = stage.extensions.get(extension).ok_or_else(|| not_found(tr!("Vermerk nicht gefunden.")))?;
        if stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        self.append(
            "VerificationExtended",
            Some(*stage_id),
            json!({"extension": extension.to_string(), "source": known.source, "records": []}),
        )?;
        Ok(())
    }

    fn ai_screening_views(
        &self,
        stage: &StageState,
        screenings: &BTreeMap<Uuid, crate::projection::AiScreening>,
    ) -> Result<Vec<AiScreeningView>> {
        let mut out = Vec::new();
        for s in screenings.values() {
            if stage.blind_active() && s.by != self.me.actor_id {
                continue;
            }
            // In einer verblindeten Stufe sagt die Zahl etwas über die Stimmen der anderen.
            let flagged = match stage.blind_active() {
                true => 0,
                false => {
                    s.decisions.iter().filter(|(record, d)| *d == "include" && first_excluded(stage, record)).count()
                }
            };
            out.push(AiScreeningView {
                entry: s.entry,
                model: s.model.clone(),
                prompt: s.prompt.clone(),
                runs: s.runs,
                rule: s.rule.clone(),
                note: s.note.clone(),
                source: s.source.clone(),
                by: self.name_of(&s.by)?,
                at: s.at.clone(),
                n_records: s.decisions.len(),
                n_include: s.decisions.values().filter(|d| *d == "include").count(),
                n_flagged: flagged,
            });
        }
        Ok(out)
    }

    /// Liest das Ergebnis eines KI-Screenings ein, das außerhalb der App lief, etwa mit einem
    /// eigenen Sprachmodell auf einem Server. Nur die Leitung; eine Zeile je Eintrag und Lauf.
    /// Spalten: Kennung wie bei [`matching`] und `decision`, `overall` oder `suggested`
    /// (include/exclude; maybe zählt als include). Mehrere Zeilen zu einem Eintrag sind Läufe; die
    /// Regel (`any`, `majority`, `all`) sagt, wann er als eingeschlossen gilt. Das Ergebnis zählt
    /// nie als Stimme. Ohne `apply` wird nur gezählt.
    pub fn import_ai_screening(
        &self,
        stage_id: &Uuid,
        filename: &str,
        text: &str,
        meta: &AiScreeningMeta,
        apply: bool,
    ) -> Result<AiScreeningImport> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        let stage = self.stage_state(stage_id)?;
        if stage.config.form_id.is_some() {
            return Err(invalid(tr!("Diese Stufe arbeitet mit einem Formular, nicht mit Stimmen.")));
        }
        if stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        let rule = if meta.rule.is_empty() { "any" } else { meta.rule.as_str() };
        if !catalog::AI_SCREENING_RULES.contains(&rule) {
            return Err(invalid(tr!("Unbekannte Regel für die Läufe.")));
        }
        if apply && meta.model.trim().is_empty() {
            return Err(invalid(tr!("Nenn das Modell, mit dem das Screening lief.")));
        }
        let table = matching::read_table(text);
        if table.rows.is_empty() {
            return Err(invalid(tr!("Die Datei enthält keine Zeilen.")));
        }
        let columns = ["decision", "overall", "suggested"];
        if !columns.iter().any(|c| table.has(c)) {
            return Err(invalid(tr!(
                "Die Datei braucht eine Spalte „decision“ oder „overall“ mit include oder exclude."
            )));
        }
        let assigned: BTreeSet<String> =
            self.store.assignments(Some(stage_id))?.into_iter().map(|a| a.record_id.to_string()).collect();
        let matcher = matching::Matcher::new(&self.active_records()?);
        let mut report = AiScreeningImport { n_rows: table.rows.len(), ..Default::default() };
        // Je Eintrag: Läufe mit Einschluss, Läufe insgesamt.
        let mut runs: BTreeMap<String, (i64, i64)> = BTreeMap::new();
        for row in &table.rows {
            let label = matching::label(&table, row);
            let Some(id) = matcher.find(&table, row) else {
                report.unmatched.push(label);
                continue;
            };
            let record = id.to_string();
            if !assigned.contains(&record) {
                report.not_in_stage += 1;
                continue;
            }
            let value = table.get(row, &columns).unwrap_or_default().to_lowercase();
            let include = match value.as_str() {
                "include" | "included" | "maybe" => true,
                "exclude" | "excluded" => false,
                _ => {
                    report.invalid.push(tr!("{}: Entscheidung „{}“ unbekannt", label, value));
                    continue;
                }
            };
            let entry = runs.entry(record).or_default();
            entry.0 += i64::from(include);
            entry.1 += 1;
        }
        let decisions: BTreeMap<String, String> = runs
            .iter()
            .map(|(record, (yes, all))| {
                let include = match rule {
                    "all" => yes == all,
                    "majority" => 2 * yes > *all,
                    _ => *yes > 0,
                };
                (record.clone(), if include { "include" } else { "exclude" }.to_string())
            })
            .collect();
        report.n_records = decisions.len();
        report.runs = runs.values().map(|(_, all)| *all).max().unwrap_or(0);
        report.n_include = decisions.values().filter(|d| *d == "include").count();
        report.n_flagged = match stage.blind_active() {
            true => 0,
            false => decisions.iter().filter(|(record, d)| *d == "include" && first_excluded(&stage, record)).count(),
        };
        if apply {
            if decisions.is_empty() {
                return Err(invalid(tr!("Keine Zeile passt zu einem Eintrag dieser Stufe.")));
            }
            self.append(
                "AiScreeningRecorded",
                Some(*stage_id),
                json!({
                    "entry": Uuid::new_v4().to_string(), "model": meta.model.trim(), "prompt": meta.prompt.trim(),
                    "runs": report.runs, "rule": rule, "note": meta.note.trim(), "source": filename,
                    "decisions": decisions,
                }),
            )?;
            report.applied = true;
        }
        Ok(report)
    }

    /// Stellt ein zurückgenommenes KI-Screening mit seinem letzten Stand wieder her.
    pub fn restore_ai_screening(&self, stage_id: &Uuid, entry: &Uuid) -> Result<()> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        let stage = self.stage_state(stage_id)?;
        if stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        let old = stage.ai_withdrawn.get(entry).ok_or_else(|| not_found(tr!("Vermerk nicht gefunden.")))?;
        self.append(
            "AiScreeningRecorded",
            Some(*stage_id),
            json!({
                "entry": entry.to_string(), "model": old.model, "prompt": old.prompt, "runs": old.runs,
                "rule": old.rule, "note": old.note, "source": old.source, "decisions": old.decisions,
            }),
        )?;
        Ok(())
    }

    /// Nimmt ein eingelesenes KI-Screening zurück.
    pub fn withdraw_ai_screening(&self, stage_id: &Uuid, entry: &Uuid) -> Result<()> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        let stage = self.stage_state(stage_id)?;
        let known = stage.ai_screenings.get(entry).ok_or_else(|| not_found(tr!("Vermerk nicht gefunden.")))?;
        if stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        self.append(
            "AiScreeningRecorded",
            Some(*stage_id),
            json!({"entry": entry.to_string(), "model": known.model, "runs": known.runs, "rule": known.rule, "decisions": {}}),
        )?;
        Ok(())
    }

    /// Nächster Record, zu dem die eigene Stimme gebraucht wird, in der für alle gleichen Reihenfolge.
    pub fn next_record(&self, stage_id: &Uuid) -> Result<NextRecord> {
        self.next_record_in(stage_id, "position")
    }

    /// Wie [`Review::next_record`], aber in der Reihenfolge, in der die Liste gerade sortiert ist.
    pub fn next_record_in(&self, stage_id: &Uuid, order: &str) -> Result<NextRecord> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &ROLES)?;
        let stage = self.stage_state(stage_id)?;
        let me = self.me.actor_id;
        let mut keys = self.store.stage_keys(stage_id)?;
        match order {
            "relevance" => {
                let places = self.relevance(stage_id, &stage)?;
                keys.sort_by_key(|k| places.get(&k.id).copied().unwrap_or(usize::MAX));
            }
            _ => subsets::sort(&mut keys, order),
        }
        let next = keys.into_iter().find(|r| stage.wants_vote_from(&r.id.to_string(), &me));
        Ok(NextRecord {
            record: next.map(|r| self.record_item(&r.id.to_string())).transpose()?,
            progress: self.progress(&stage)?,
        })
    }

    /// Rang der Einträge nach der Relevanzsortierung; ein Fehler, wenn sie für die Stufe aus ist.
    fn relevance(&self, stage_id: &Uuid, stage: &StageState) -> Result<std::collections::HashMap<Uuid, usize>> {
        self.ranking_places(stage_id, stage)?
            .ok_or_else(|| invalid(tr!("Die Relevanzsortierung ist für diese Stufe ausgeschaltet.")))
    }

    /// Einträge der Stufe für die Liste der Screening-Seite. Solange die Stufe verblindet ist, sind
    /// die Filter nach Konflikt, nach einer anderen Person und nach der Zahl der Stimmen gesperrt.
    pub fn stage_records(&self, stage_id: &Uuid, filter: &RecordFilter) -> Result<RecordList> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &ROLES)?;
        let stage = self.stage_state(stage_id)?;
        let blind = stage.blind_active();
        let me = self.me.actor_id;
        let person = filter.person.unwrap_or(me);
        let wanted = filter.decision.as_deref().filter(|d| !d.is_empty());
        if !matches!(wanted, None | Some("open" | "todo" | "include" | "exclude" | "maybe" | "conflict")) {
            return Err(invalid(tr!("Unbekannter Filter für die Entscheidung.")));
        }
        if blind {
            let locked = if wanted == Some("conflict") {
                Some(tr!("Die Stufe ist verblindet. Konflikte sind erst nach dem Entblinden sichtbar."))
            } else if person != me {
                Some(tr!("Die Stufe ist verblindet. Stimmen anderer Personen sind erst nach dem Entblinden sichtbar."))
            } else if filter.votes_min.is_some() || filter.votes_max.is_some() {
                Some(tr!("Die Stufe ist verblindet. Die Zahl der Stimmen ist erst nach dem Entblinden sichtbar."))
            } else {
                None
            };
            if let Some(message) = locked {
                return Err(forbidden(message));
            }
        }
        let finals = if blind { BTreeMap::new() } else { stage.final_decisions() };
        let mut n_votes: BTreeMap<&str, usize> = BTreeMap::new();
        for (record, _) in stage.votes.keys() {
            *n_votes.entry(record.as_str()).or_default() += 1;
        }
        // Schlagwörter samt Synonymen und Unterbegriffen; neutrale Begriffe zählen hier nicht.
        let matcher = self.matcher(Some(&stage), false)?;
        let mut keywords: Vec<KeywordCount> = matcher
            .keywords
            .iter()
            .map(|(keyword, kind)| KeywordCount { keyword: keyword.clone(), kind: kind.as_str().to_string(), n: 0 })
            .collect();
        let keyword = filter.keyword.as_deref().map(str::trim).filter(|k| !k.is_empty());
        let keyword_index = keyword.and_then(|k| matcher.keyword_index(k));
        let keyword = keyword.filter(|_| keyword_index.is_none()).map(str::to_lowercase);
        let query = filter.query.as_deref().map(str::trim).filter(|q| !q.is_empty()).map(str::to_lowercase);
        let limit = filter.limit.unwrap_or(LIST_LIMIT);
        let order = filter.sort.as_deref().filter(|o| !o.is_empty()).unwrap_or("position");
        if !subsets::ORDERS.contains(&order) && order != "relevance" {
            return Err(invalid(tr!("Unbekannte Reihenfolge der Liste.")));
        }
        let mut rows = self.store.stage_records(stage_id)?;
        if order == "relevance" {
            // Was noch meine Stimme braucht, zuerst, jeweils nach Relevanz.
            let places = self.relevance(stage_id, &stage)?;
            rows.sort_by_key(|r| {
                (!stage.wants_vote_from(&r.id.to_string(), &me), places.get(&r.id).copied().unwrap_or(usize::MAX))
            });
        } else if order != "position" {
            rows.sort_by_cached_key(|r| subsets::sort_key(order, &key_of(r)));
        }
        let split = stage.subsets.as_ref();
        let my_subsets: Vec<usize> =
            split.map(|s| (1..=s.n).filter(|k| s.members(*k).contains(&me)).collect()).unwrap_or_default();
        let mut items = Vec::new();
        let mut total = 0;
        for r in rows {
            let id = r.id.to_string();
            let subset = split.and_then(|s| s.of.get(&id).copied());
            let original = format!("{}\n{}", r.title, r.abstract_text);
            let found = matcher.keywords_in(&original);
            for index in &found {
                keywords[*index].n += 1;
            }
            let text = original.to_lowercase();
            let votes = n_votes.get(id.as_str()).copied().unwrap_or(0);
            let status = finals.get(&id).map(|f| f.status);
            let vote_of = |actor: Uuid| stage.votes.get(&(id.clone(), actor)).map(|v| v.decision.as_str());
            let matches = match wanted {
                None => filter.person.is_none_or(|p| vote_of(p).is_some()),
                Some("open") => vote_of(person).is_none(),
                Some("todo") => stage.wants_vote_from(&id, &me),
                Some("conflict") => matches!(status, Some("disagreement" | "needs_clarification")),
                Some(decision) => vote_of(person) == Some(decision),
            } && filter.votes_min.is_none_or(|n| votes >= n)
                && filter.votes_max.is_none_or(|n| votes <= n)
                && keyword_index.is_none_or(|k| found.contains(&k))
                && keyword.as_ref().is_none_or(|k| text.contains(k.as_str()))
                && query.as_ref().is_none_or(|q| text.contains(q.as_str()))
                && filter.subset.is_none_or(|k| subset == Some(k))
                && (!filter.mine || split.is_none() || subset.is_some_and(|k| my_subsets.contains(&k)));
            if !matches {
                continue;
            }
            total += 1;
            if total > filter.offset && items.len() < limit {
                items.push(ListRow {
                    id: r.id,
                    my_decision: vote_of(me).map(str::to_string),
                    wants_my_vote: stage.wants_vote_from(&id, &me),
                    n_votes: (!blind).then_some(votes),
                    status: if blind { None } else { Some(status.unwrap_or("pending").to_string()) },
                    decision: finals.get(&id).and_then(|f| f.decision.clone()),
                    subset,
                    title: r.title,
                    year: r.year,
                });
            }
        }
        let locked = if blind { vec!["conflict", "person", "votes"] } else { Vec::new() };
        Ok(RecordList { items, total, keywords, locked, subsets: split.map_or(0, |s| s.n), my_subsets })
    }

    /// Ein Eintrag der Stufe mit der eigenen Stimme, etwa um sie zu ändern.
    pub fn stage_record(&self, stage_id: &Uuid, record_id: &str) -> Result<RecordDetail> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &ROLES)?;
        let stage = self.stage_state(stage_id)?;
        let record = self.require_assigned(stage_id, record_id)?.to_string();
        let my_vote = stage.votes.get(&(record.clone(), self.me.actor_id)).map(|v| MyVote {
            decision: v.decision.clone(),
            primary_reason: v.primary_reason.clone(),
            reasons: v.reasons.clone(),
            note: v.note.clone(),
        });
        let fulltext = Uuid::parse_str(&record).ok().and_then(|id| self.fulltexts().ok()?.status.remove(&id));
        let my_suggestion = stage.suggestions.get(&(record.clone(), self.me.actor_id)).cloned();
        // Die Stufe ist bei dieser Regel nie verblindet; wer prüft, soll sehen, was er prüft.
        let mut verifying = None;
        let me = self.me.actor_id;
        if stage.config.decision_rule == "single_verified" && !stage.blind_active() {
            let others: Vec<(&Uuid, &VoteInfo)> =
                stage.votes.iter().filter(|((r, a), _)| *r == record && *a != me).map(|((_, a), v)| (a, v)).collect();
            let excluded = |v: &VoteInfo| {
                v.decision == "exclude"
                    || (v.decision == "maybe" && stage.config.maybe_as.as_deref() == Some("exclude"))
            };
            let first = others.first().filter(|_| others.len() == 1);
            if let Some((actor, v)) = first.filter(|(_, v)| stage.needs_second_vote(&record, excluded(v))) {
                verifying = Some(ConflictVote {
                    name: self.name_of(actor)?,
                    decision: v.decision.clone(),
                    primary_reason: v.primary_reason.clone(),
                    reasons: v.reasons.clone(),
                    note: v.note.clone(),
                    ai: None,
                });
            }
        }
        // Was eine KI außerhalb der App dazu meinte, erst nach der eigenen Stimme oder beim Prüfen.
        let ai_screening = match my_vote.is_some() || verifying.is_some() {
            true => stage
                .ai_screenings
                .values()
                .filter(|s| !stage.blind_active() || s.by == me)
                .filter_map(|s| {
                    s.decisions.get(&record).map(|d| AiScreeningResult {
                        model: s.model.clone(),
                        prompt: s.prompt.clone(),
                        decision: d.clone(),
                    })
                })
                .collect(),
            false => Vec::new(),
        };
        let mut earlier = Vec::new();
        for from in self.stage_states(&state)? {
            if from.config.id == *stage_id
                || from.config.form_id.is_some()
                || from.blind_active()
                || !self.may_carry(&stage, &from)?
            {
                continue;
            }
            let decided = from.final_decisions().remove(&record).and_then(|f| f.decision);
            let (decision, how) = match (decided, from.consensus.get(&record), from.votes.get(&(record.clone(), me))) {
                (Some(d), Some(c), _) => (d, if c.method == "lead" { "lead" } else { "consensus" }),
                (Some(d), None, _) => (d, "votes"),
                (None, _, Some(v)) => (v.decision.clone(), "mine"),
                (None, _, None) => continue,
            };
            earlier.push(EarlierDecision {
                stage_id: from.config.id,
                stage: from.config.name.clone(),
                decision,
                how: how.into(),
            });
        }
        let item = self.record_item(&record)?;
        Ok(RecordDetail {
            earlier,
            hits: self.matcher(Some(&stage), true)?.record(&item.title, &item.abstract_text),
            record: item,
            my_vote,
            fulltext,
            my_suggestion,
            verifying,
            ai_screening,
        })
    }

    // ------------------------------------------------------------ Auswertung

    /// Records mit Widerspruch oder Markierung, samt Einzelvoten. Erst nach dem Entblinden.
    pub fn conflicts(&self, stage_id: &Uuid) -> Result<Vec<Conflict>> {
        self.conflicts_where(stage_id, &|_, _, decision| {
            matches!(decision.status, "disagreement" | "needs_clarification")
        })
    }

    /// Ausschlüsse, bei denen sich alle einig sind, aber verschiedene Hauptgründe nennen. Sie halten nichts
    /// auf: Ohne Klärung gilt der erste Grund in der Reihenfolge der Kriterien. Wer klärt, legt den Grund
    /// mit einem Konsens fest. Status `reasons`.
    pub fn reason_differences(&self, stage_id: &Uuid) -> Result<Vec<Conflict>> {
        let mut out = self.conflicts_where(stage_id, &|stage, record, decision| {
            decision.decision.as_deref() == Some("exclude") && stage.reasons_differ(record)
        })?;
        for c in &mut out {
            c.status = "reasons".into();
        }
        Ok(out)
    }

    fn conflicts_where(
        &self,
        stage_id: &Uuid,
        wanted: &dyn Fn(&StageState, &str, &FinalDecision) -> bool,
    ) -> Result<Vec<Conflict>> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &ROLES)?;
        let stage = self.stage_state(stage_id)?;
        if stage.blind_active() {
            return Err(forbidden(tr!("Die Stufe ist verblindet. Konflikte sind erst nach dem Entblinden sichtbar.")));
        }
        let matcher = self.matcher(Some(&stage), true)?;
        let mut out = Vec::new();
        for (record, decision) in stage.final_decisions() {
            if !wanted(&stage, &record, &decision) {
                continue;
            }
            let mut votes = Vec::new();
            for ((r, actor), v) in &stage.votes {
                if *r == record {
                    votes.push(ConflictVote {
                        name: self.name_of(actor)?,
                        decision: v.decision.clone(),
                        primary_reason: v.primary_reason.clone(),
                        reasons: v.reasons.clone(),
                        note: v.note.clone(),
                        ai: stage.suggestions.get(&(r.clone(), *actor)).map(|s| s.suggested.clone()),
                    });
                }
            }
            votes.sort_by(|a, b| a.name.cmp(&b.name));
            let record = self.record_item(&record)?;
            let hits = matcher.record(&record.title, &record.abstract_text);
            out.push(Conflict { record, status: decision.status.to_string(), votes, hits });
        }
        Ok(out)
    }

    pub fn summary(&self, stage_id: &Uuid) -> Result<Summary> {
        let state = self.state()?;
        let role = require(&state, &self.me.actor_id, &ROLES)?;
        let stage = self.stage_state(stage_id)?;
        let mut out = Summary {
            stage: stage_view(&stage),
            progress: self.progress(&stage)?,
            reviewers: None,
            decisions: None,
            agreement: None,
            gate: self.workflow()?.station_of(&stage).and_then(|station| {
                station
                    .gate
                    .iter()
                    .find(|g| g.check == "agreement_min")
                    .map(|g| GateMetric { metric: g.metric().to_string(), requirement: g.requirement() })
            }),
        };
        if MANAGE_ROLES.contains(&role) || !stage.blind_active() {
            let mut counts: BTreeMap<Uuid, usize> = BTreeMap::new();
            for (_, actor) in stage.votes.keys() {
                *counts.entry(*actor).or_default() += 1;
            }
            // Auch wer noch keine Stimme hat, aber welche geben soll, steht im Team.
            let records: Vec<String> =
                self.store.assignments(Some(stage_id))?.into_iter().map(|a| a.record_id.to_string()).collect();
            let open_for = |actor: &Uuid| -> Option<usize> {
                (!stage.blind_active() && !stage.closed)
                    .then(|| records.iter().filter(|r| stage.wants_vote_from(r, actor)).count())
            };
            for actor in state.members.keys().filter(|a| state.role_of(a).is_some_and(|r| WRITE_ROLES.contains(&r))) {
                if !counts.contains_key(actor) && open_for(actor).is_some_and(|n| n > 0) {
                    counts.insert(*actor, 0);
                }
            }
            let mut reviewers = Vec::new();
            for (actor, n_votes) in counts {
                reviewers.push(ReviewerCount { name: self.name_of(&actor)?, n_votes, n_open: open_for(&actor) });
            }
            reviewers.sort_by(|a, b| a.name.cmp(&b.name));
            out.reviewers = Some(reviewers);
        }
        if stage.blind_active() {
            return Ok(out);
        }
        let finals = stage.final_decisions();
        let count = |f: &dyn Fn(&FinalDecision) -> bool| finals.values().filter(|d| f(d)).count();
        let pending =
            count(&|d| d.status == "pending") + (stage.config.n_records.max(0) as usize).saturating_sub(finals.len());
        out.decisions = Some(Decisions {
            include: count(&|d| d.decision.as_deref() == Some("include")),
            exclude: count(&|d| d.decision.as_deref() == Some("exclude")),
            maybe: count(&|d| d.decision.as_deref() == Some("maybe")),
            disagreement: count(&|d| d.status == "disagreement"),
            needs_clarification: count(&|d| d.status == "needs_clarification"),
            pending,
        });
        let votes = stage.stage_votes(&MaybeMode::Stage);
        let mut pairs = agreement::cohen_pairs(&votes);
        for p in &mut pairs {
            p.rater_a = self.name_of(&Uuid::parse_str(&p.rater_a).unwrap_or_default())?;
            p.rater_b = self.name_of(&Uuid::parse_str(&p.rater_b).unwrap_or_default())?;
        }
        out.agreement = Some(AgreementView {
            percent: agreement::percent_agreement(&votes),
            percent_ci: agreement::bootstrap(&votes, &Metric::Percent, BOOTSTRAP_N, BOOTSTRAP_SEED, 0.95),
            krippendorff: agreement::krippendorff_alpha(&votes),
            alpha_ci: agreement::bootstrap(&votes, &Metric::Alpha, BOOTSTRAP_N, BOOTSTRAP_SEED, 0.95),
            cohen_pairs: pairs,
        });
        Ok(out)
    }

    pub fn final_decisions(&self, stage_id: &Uuid) -> Result<BTreeMap<String, FinalDecision>> {
        let stage = self.stage_state(stage_id)?;
        if stage.blind_active() {
            return Err(forbidden(tr!("Die Stufe ist verblindet.")));
        }
        Ok(stage.final_decisions())
    }

    /// Tabelle einer Screening-Stufe als CSV: je Eintrag eine Zeile, je Person eine Spalte mit ihrer Stimme.
    pub fn export_csv(&self, stage_id: &Uuid) -> Result<String> {
        self.stage_file(stage_id, "csv")
    }

    /// Stand einer Screening-Stufe als Datei, `csv` oder `json`. Beide zeigen dasselbe: je Eintrag die
    /// Entscheidung, den Hauptgrund eines Ausschlusses und die Stimmen der Personen. Das JSON nennt dazu
    /// alle Gründe, die Notizen und die Klärung.
    pub fn stage_file(&self, stage_id: &Uuid, format: &str) -> Result<String> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &ROLES)?;
        if !["csv", "json"].contains(&format) {
            return Err(invalid(tr!("Unbekannte Datei.")));
        }
        let stage = self.stage_state(stage_id)?;
        if stage.config.form_id.is_some() {
            return Err(invalid(tr!("Diese Stufe arbeitet mit einem Formular, nicht mit Stimmen.")));
        }
        if stage.blind_active() {
            return Err(forbidden(tr!("Die Stufe ist verblindet. Der Export ist erst nach dem Entblinden möglich.")));
        }
        let finals = stage.final_decisions();
        let order: Vec<String> = stage_criteria(&state, &stage).reason_codes().into_iter().map(String::from).collect();
        let mut voters: Vec<(String, Uuid)> = Vec::new();
        for actor in stage.votes.keys().map(|(_, actor)| *actor).collect::<BTreeSet<_>>() {
            voters.push((self.name_of(&actor)?, actor));
        }
        voters.sort_by_key(|(name, actor)| (name.to_lowercase(), *actor));

        let mut csv: Vec<String> =
            ["record_id", "title", "authors", "year", "journal", "doi", "status", "decision", "n_votes", "reason"]
                .map(String::from)
                .into();
        csv.extend(voters.iter().map(|(name, _)| format!("vote_{name}")));
        let mut csv = csv.iter().map(|f| csv_field(f)).collect::<Vec<_>>().join(",") + "\n";
        let mut rows = Vec::new();
        for a in self.store.assignments(Some(stage_id))? {
            let Some(r) = self.store.record(&a.record_id)? else { continue };
            let id = r.id.to_string();
            let d = finals.get(&id);
            let status = d.map_or("pending", |d| d.status);
            let decision = d.and_then(|d| d.decision.clone());
            let n_votes = d.map_or(0, |d| d.n_votes);
            let reason = match decision.as_deref() {
                Some("exclude") => stage.exclusion_reason(&id, &order),
                _ => String::new(),
            };
            let vote = |actor: &Uuid| stage.votes.get(&(id.clone(), *actor));
            let mut fields = vec![
                id.clone(),
                r.title.clone(),
                r.authors.clone(),
                r.year.map(|y| y.to_string()).unwrap_or_default(),
                r.journal.clone(),
                r.doi.clone(),
                status.to_string(),
                decision.clone().unwrap_or_default(),
                n_votes.to_string(),
                reason.clone(),
            ];
            fields.extend(voters.iter().map(|(_, actor)| vote(actor).map(|v| v.decision.clone()).unwrap_or_default()));
            csv.push_str(&fields.iter().map(|f| csv_field(f)).collect::<Vec<_>>().join(","));
            csv.push('\n');
            if format == "json" {
                let votes: Vec<Value> = voters
                    .iter()
                    .filter_map(|(name, actor)| {
                        let v = vote(actor)?;
                        Some(json!({
                            "actor_id": actor, "name": name, "decision": v.decision,
                            "primary_reason": v.primary_reason, "reasons": v.reasons, "note": v.note,
                            "decided_on": v.decided_on, "imported_from": v.imported_from,
                        }))
                    })
                    .collect();
                let consensus = stage
                    .consensus
                    .get(&id)
                    .map(|c| json!({ "decision": c.decision, "method": c.method, "primary_reason": c.primary_reason }));
                rows.push(json!({
                    "record_id": id, "title": r.title, "authors": r.authors, "year": r.year,
                    "journal": r.journal, "doi": r.doi, "status": status, "decision": decision,
                    "n_votes": n_votes, "reason": if reason.is_empty() { Value::Null } else { json!(reason) },
                    "votes": votes, "consensus": consensus,
                    "subset": stage.subsets.as_ref().and_then(|s| s.of.get(&id)),
                }));
            }
        }
        if format == "csv" {
            return Ok(csv);
        }
        let c = &stage.config;
        let file = json!({
            "review": { "id": self.id()?, "title": state.title },
            "stage": {
                "id": c.id, "name": c.name, "station": c.station, "round": c.round,
                "decision_rule": c.decision_rule, "conflict_rule": c.conflict_rule,
                "min_reviewers": c.min_reviewers, "closed": stage.closed,
                "subsets": stage.subsets.as_ref().map(|s| json!({
                    "rule": s.rule, "n": s.n, "seed": s.seed, "subsets_sha256": s.digest,
                    "members": (1..=s.n).map(|k| s.members(k).to_vec()).collect::<Vec<_>>(),
                })),
            },
            "records": rows,
        });
        Ok(serde_json::to_string_pretty(&file).unwrap_or_default() + "\n")
    }

    /// Prüft alle Ketten: lückenlose Folge, Vorgänger-Hash, eigener Hash, Signatur.
    pub fn verify_chain(&self) -> Result<ChainReport> {
        let events = self.store.events()?;
        let state = ReviewState::build(&events);
        let mut by_chain: BTreeMap<(Uuid, String), Vec<&Event>> = BTreeMap::new();
        for e in &events {
            by_chain.entry((e.actor_id, e.stream.clone())).or_default().push(e);
        }
        let mut problems = Vec::new();
        let mut bad = BTreeSet::new();
        for ((actor, stream), mut chain) in by_chain {
            chain.sort_by_key(|e| e.seq);
            let key = state.members.get(&actor).and_then(|m| parse_public_key(&m.public_key).ok());
            let mut prev: Option<&Event> = None;
            for e in chain {
                let expected_seq = prev.map_or(1, |p| p.seq + 1);
                let mut problem = None;
                if e.seq != expected_seq {
                    problem = Some(tr!(
                        "Lücke in der Kette {} von {}: erwartet {}, gefunden {}.",
                        stream,
                        &actor.to_string()[..8],
                        expected_seq,
                        e.seq
                    ));
                } else if e.prev_hash != prev.map(|p| p.hash.clone()) {
                    problem = Some(tr!("Vorgänger-Hash passt nicht bei {} ({}).", e.event_id, e.event_type));
                } else if let Some(key) = &key {
                    if let Err(err) = e.verify(key) {
                        problem = Some(err.to_string());
                    }
                } else {
                    problem = Some(tr!("Kein Schlüssel für die Person {}.", &actor.to_string()[..8]));
                }
                if let Some(p) = problem {
                    bad.insert(e.event_id);
                    if problems.len() < 20 {
                        problems.push(p);
                    }
                }
                prev = Some(e);
            }
        }
        Ok(ChainReport { n_events: events.len(), n_bad: bad.len(), ok: bad.is_empty(), problems })
    }
}

pub(crate) fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// Kriterien, mit denen die Stufe geöffnet wurde. Fehlt die Version im Log, gelten die neuesten.
pub(crate) fn stage_criteria(state: &ReviewState, stage: &StageState) -> Criteria {
    let version = stage.config.criteria_version.as_deref().and_then(|v| v.parse::<i64>().ok());
    let payload = version.and_then(|v| state.criteria_versions.get(&v)).or(state.criteria.as_ref());
    Criteria::from_payload(payload)
}

fn key_of(r: &RecordRow) -> RecordKey {
    RecordKey {
        id: r.id,
        title: r.title.clone(),
        authors: r.authors.clone(),
        year: r.year,
        doi: String::new(),
        pmid: String::new(),
        duplicate_of: None,
    }
}

pub(crate) fn stage_view(s: &StageState) -> StageView {
    let c = &s.config;
    StageView {
        id: c.id,
        review_id: c.review_id,
        name: c.name.clone(),
        kind: c.kind.clone(),
        blind: c.blind,
        min_reviewers: c.min_reviewers,
        maybe_as: c.maybe_as.clone(),
        criteria_version: c.criteria_version.clone(),
        scope: c.scope.clone(),
        sample_size: c.sample_size,
        seed: c.seed,
        source_stage: c.source_stage.clone(),
        n_records: c.n_records,
        opened_at: c.opened_at.clone(),
        unblinded: s.unblinded,
        closed: s.closed,
        blind_active: s.blind_active(),
        station: c.station.clone(),
        round: c.round,
        decision_rule: c.decision_rule.clone(),
        conflict_rule: c.conflict_rule.clone(),
        verify: c.verify.clone(),
        list_origin: c.list_origin.clone(),
        ai_second_vote: c.ai_second_vote,
        roles: c.roles.clone(),
        rule_changes: s.rule_changes.clone(),
        reason_required: c.reason_required,
        form_id: c.form_id,
        form_version: c.form_version,
        subsets: s.subsets.as_ref().map_or(0, |x| x.n),
    }
}
