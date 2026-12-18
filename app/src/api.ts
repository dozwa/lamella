// Aufrufe in den Rust-Kern. Rechte, Verblindung und Prüfungen liegen dort, nicht hier.

import { invoke } from "@tauri-apps/api/core";

import { seeCall } from "./diagnostics";
import { formatNumber, formatPercent, t, tn } from "./i18n";

const afterCall = new Set<(command: string) => void>();

/**
 * Meldet jeden Befehl, der geklappt hat, mit seinem Namen. So erfährt das Lernmodul (`Learn.tsx`), dass sich
 * etwas getan haben kann, ohne dass jede Seite es ihm sagen müsste. Gibt die Abmeldung zurück.
 */
export function onCommand(listener: (command: string) => void): () => void {
  afterCall.add(listener);
  return () => void afterCall.delete(listener);
}

/** Jeder Befehl geht hier durch; das technische Protokoll notiert Name, Dauer und Ausgang, nie die Daten. */
async function call<T>(command: string, args: Record<string, unknown> = {}): Promise<T> {
  const from = performance.now();
  try {
    const result = await invoke<T>(command, args);
    seeCall(command, true, performance.now() - from, "");
    afterCall.forEach((listener) => listener(command));
    return result;
  } catch (e) {
    seeCall(command, false, performance.now() - from, typeof e === "string" ? e : e instanceof Error ? e.message : "");
    throw e;
  }
}

export function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  return error instanceof Error ? error.message : t("Unbekannter Fehler");
}

export interface Person {
  actor_id: string;
  name: string;
  public_key: string;
}

export interface ReviewListItem {
  id: string;
  title: string;
  role: string | null;
  /** Kennfarbe aus den Einstellungen des Reviews; leer heißt ohne. */
  color: string;
  /** Liegt auf diesem Rechner im Archiv (Einstellung des Reviews). */
  archived: boolean;
  /** Stand: erledigte Stationen und die nächste; fehlt, wenn er sich nicht bestimmen lässt. */
  progress?: { done: number; total: number; next: string; setup: boolean } | null;
  /** Schlüssel des Lernmoduls, wenn das Review auf diesem Rechner ein Übungsreview ist (`learn.rs`). */
  lesson?: string | null;
}

/** Ein Kriterium. Das Kürzel eines Ausschlusskriteriums ist zugleich der Ausschlussgrund. */
export interface Criterion {
  code: string;
  element: string;
  kind: "include" | "exclude";
  text: string;
  note: string;
}

export interface Criteria {
  version: number;
  previous_version: number | null;
  items: Criterion[];
  guidance: string;
  include_keywords: string[];
  exclude_keywords: string[];
  change_note: string;
}

/** Element des Kriterienschemas der Vorlage, z. B. Population. */
/** Ein Treffer im Text, Stellen in UTF-16-Einheiten wie in JavaScript. */
export interface Hit {
  start: number;
  end: number;
  /** Begriff des Verzeichnisses; leer bei einem Schlagwort ohne Eintrag. */
  term: string | null;
  kind: "include" | "exclude" | "neutral";
}

export interface TextHits {
  title: Hit[];
  abstract: Hit[];
}

/** Woher ein übernommener Begriff stammt. */
export interface TermSource {
  vocabulary: string;
  id: string;
  edition: string;
  uri: string;
}

/** Ein Begriff des Verzeichnisses: Thesaurus und Glossar in einem. */
export interface Concept {
  id: string;
  name: string;
  synonyms: string[];
  broader: string[];
  narrower: string[];
  definition: string;
  source: TermSource | null;
  changed_at: string;
}

/** Ein Thesaurus im Katalog der App. */
export interface VocabEntry {
  key: string;
  name: string;
  publisher: string;
  description: string;
  license: string;
  homepage: string;
  /** Ob die App die Datei selbst herunterlädt; sonst wird eine Datei gewählt. */
  download: boolean;
  format: string;
  size: string;
  languages: string;
  default_languages: string[];
  note: string;
}

/** Ein lokaler Index im Datenordner. */
export interface VocabIndex {
  key: string;
  vocabulary: string;
  name: string;
  edition: string;
  origin: string;
  loaded_at: string;
  languages: string[];
  n_concepts: number;
  bytes: number;
}

export interface VocabProgress {
  phase: "download" | "load" | "done" | "error" | "cancelled";
  done: number;
  total: number;
  error: string;
}

export interface ThesauriView {
  catalog: VocabEntry[];
  indexes: VocabIndex[];
  jobs: Record<string, VocabProgress>;
  warn_adopt: number;
}

export interface VocabRef {
  id: string;
  name: string;
}

export interface VocabFound {
  id: string;
  name: string;
  /** Die gefundene Bezeichnung, wenn sie nicht der Name ist. */
  matched: string;
  broader: VocabRef[];
  n_narrower: number;
}

export interface VocabConcept {
  id: string;
  uri: string;
  name: string;
  /** Weitere Bezeichnungen als [Sprache, Text]. */
  labels: [string, string][];
  definition: string;
  broader: VocabRef[];
  narrower: VocabRef[];
  n_descendants: number;
}

export interface VocabPick {
  id: string;
  narrower: boolean;
}

export interface Adoption {
  n_terms: number;
  n_new: number;
  n_updated: number;
  n_unchanged: number;
  warn: boolean;
  view: ThesaurusView | null;
}

export interface ThesaurusView {
  version: number;
  changed_at: string;
  concepts: Concept[];
  /** Schlagwörter der aktuellen Kriterien und die Begriffe, die sie nennen. */
  keywords: { keyword: string; kind: "include" | "exclude"; terms: string[]; n_terms: number }[];
  can_edit: boolean;
}

/** Änderung am Verzeichnis: ganze Begriffe (ohne `id` ein neuer) und entfernte IDs. */
export interface ThesaurusChange {
  terms?: { id?: string; name: string; synonyms: string[]; broader: string[]; definition: string }[];
  removed?: string[];
  change_note?: string;
}

export interface SchemaElement {
  key: string;
  label: string;
}

/** Ausschlussgründe einer Kriterienversion: Ausschlusskriterien mit Kürzel. */
export function reasonsOf(criteria: Criteria): Criterion[] {
  return criteria.items.filter((c) => c.kind === "exclude" && c.code);
}

export interface Stage {
  id: string;
  review_id: string;
  name: string;
  kind: string;
  blind: boolean;
  min_reviewers: number;
  maybe_as: string | null;
  scope: string | null;
  sample_size: number | null;
  seed: number | null;
  n_records: number;
  opened_at: string;
  unblinded: boolean;
  closed: boolean;
  blind_active: boolean;
  /** Zahl der Teilmengen, 0 ohne Aufteilung. */
  subsets: number;
  station: string | null;
  round: number;
  decision_rule: string;
  conflict_rule: string;
  verify: Verify | null;
  ai_second_vote: boolean;
  roles: Roles | null;
  rule_changes: RuleChange[];
  /** Bei `scope = "list"`: wie die Liste der Einträge entstand. */
  list_origin?: string | null;
  reason_required: boolean;
  criteria_version: string | null;
  /** Formular einer Formular-Stufe; Screening-Stufen haben keines. */
  form_id: string | null;
  form_version: number | null;
}

/** Zweite Stimme für Ausschlüsse bei der Regel „eine Stimme mit Prüfung“. */
export interface Verify {
  scope: "all" | "sample" | "list";
  percent?: number | null;
  seed?: number | null;
  /** Bei `list`: die vorgegebene Prüfmenge. */
  records?: string[];
  /** Bei `list`: wie die Liste entstand. */
  origin?: string;
}

/** Ergebnis einer Übernahme von Entscheidungen aus einer Datei; ohne `applied` nur die Vorschau. */
export interface VoteImport {
  n_rows: number;
  filter_values: string[];
  only: string | null;
  cast: number;
  revised: number;
  unchanged: number;
  repeated: number;
  not_in_stage: number;
  unmatched: string[];
  invalid: string[];
  applied: boolean;
}

/** Zeilen einer Datei, den Einträgen des Reviews zugeordnet. */
export interface RecordMatch {
  ids: string[];
  n_rows: number;
  unmatched: string[];
}

/** Eine Regel der Vorlage und ob sie beim Öffnen einer Stufe geändert werden darf. */
export interface Rule<T> {
  value: T;
  editable: boolean;
}

export interface Rules {
  decision_rule: Rule<string>;
  min_reviewers: Rule<number>;
  maybe_as: Rule<string | null>;
  conflict_rule: Rule<string>;
  blind: Rule<boolean>;
  /** Vorgabe für die Prüfmenge bei „eine Stimme, zweite Person prüft“. */
  verify: Rule<VerifyRule>;
  reason_required: Rule<boolean>;
  /** Ob ein KI-Screening eine zweite Stimme auslöst. */
  ai_second_vote: Rule<boolean>;
}

export interface VerifyRule {
  scope: "all" | "sample";
  percent?: number | null;
}

/** Wer in einer Runde die erste Stimme gibt und wer prüft. */
export interface Roles {
  first: string[];
  second: string[];
}

/** Änderungen an den Regeln einer offenen Runde; was fehlt, bleibt. */
export interface RuleChanges {
  decision_rule?: string;
  min_reviewers?: number;
  maybe_as?: string;
  conflict_rule?: string;
  verify?: Verify;
  ai_second_vote?: boolean;
  roles?: Roles;
}

export interface RuleChange {
  fields: string[];
  reason: string;
  by: string;
  at: string;
}

/** Abweichungen einer Station von den Regeln des Projekts; fehlt ein Feld, gilt das Projekt. */
export type RuleOverrides = Partial<Rules>;

/** Die Konsens-Regeln eines Reviews: Vorgaben für das Projekt und je Station mit Stufen. */
export interface RulesView {
  published: boolean;
  version: number;
  defaults: Rules;
  /** `agreement`: Prüfung der Übereinstimmung im Gate der Station, falls sie eine hat. */
  stations: { key: string; label: string; kind: string; overrides: RuleOverrides; effective: Rules; agreement?: AgreementGate }[];
}

/** Maßzahlen für die Schwelle der Übereinstimmung; Cohen und PABAK nehmen das schwächste Paar. */
export type AgreementMetric = "percent" | "alpha" | "cohen" | "fleiss" | "pabak";

/** Prüfung `agreement_min` eines Gates: Prozent in `percent`, sonst Schwelle in Hundertsteln (`min_x100`). */
export interface AgreementGate {
  check: "agreement_min";
  metric?: AgreementMetric | null;
  percent?: number | null;
  min_x100?: number | null;
  /** `lower`: untere Grenze des 95-%-Bootstrap-Intervalls statt des Punktwerts. */
  bound?: "lower" | null;
}

export interface GateCheckResult {
  check: string;
  passed: boolean;
  numerator: number;
  denominator: number;
  threshold_percent?: number | null;
  percent_x100?: number | null;
  /** Andere Maßzahl als Prozent; Werte in Zehntausendsteln. */
  metric?: AgreementMetric | null;
  value_x10000?: number | null;
  threshold_x10000?: number | null;
  bound?: "lower" | null;
  ci_low_x10000?: number | null;
  n_boot?: number | null;
  seed?: number | null;
}

export const METRIC_LABEL: Record<AgreementMetric, string> = {
  percent: t("Übereinstimmung"),
  alpha: t("Krippendorffs Alpha"),
  cohen: t("Cohens Kappa"),
  fleiss: t("Fleiss’ Kappa"),
  pabak: t("PABAK"),
};

/** Was ein Gate an Übereinstimmung verlangt, z. B. „Cohens Kappa mindestens 0,80“. */
export function agreementRequirement(g: AgreementGate): string {
  const metric = g.metric ?? "percent";
  const text = metric === "percent"
    ? t("Übereinstimmung mindestens {threshold}", { threshold: formatPercent(g.percent ?? 100) })
    : t("{metric} mindestens {threshold}", { metric: METRIC_LABEL[metric], threshold: formatNumber((g.min_x100 ?? 100) / 100, 2) });
  return g.bound === "lower" ? t("{text} (untere Grenze des 95-%-Intervalls)", { text }) : text;
}

export interface GateResult {
  passed: boolean;
  checks: GateCheckResult[];
}

export interface StationCheck {
  check: string;
  label: string;
  passed: boolean | null;
  detail: string;
}

export interface Round {
  round: number;
  stage_id: string;
  name: string;
  closed: boolean;
  gate: GateResult | null;
}

export interface StageDefaults {
  name: string;
  round: number;
  scope: string;
  sample_size: number | null;
  source_stage: string | null;
  rules: Rules;
  reason_required: boolean;
}

export interface Station {
  key: string;
  kind: "setup" | "screening" | "form" | "report";
  label: string;
  description: string;
  tool: string | null;
  state: "locked" | "open" | "running" | "done";
  available: boolean;
  blocking: boolean;
  blocked_by: { key: string; label: string }[];
  checks: StationCheck[];
  rounds: Round[];
  overridden: string | null;
  free_rounds: boolean;
  defaults: StageDefaults | null;
  /** Zweck des Formulars einer Formular-Station: `charting` oder `appraisal`. */
  form?: string;
  /** Vorgabe für Teilmengen, die beim Öffnen einer Runde gilt. */
  subsets?: SubsetPlan | null;
}

/** Geplante Aufteilung einer Station; beim Öffnen einer Runde, die keine Stichprobe ist, angewendet. */
export interface SubsetPlan {
  rule: SubsetRule;
  n: number;
  seed?: number | null;
  /** Personen, die reihum auf die Teile verteilt werden; leer heißt Selbstwahl. */
  people?: string[];
}

/** Gate-Prüfung einer Station, wie die Vorlage sie speichert. */
export interface GateCheckSpec {
  check: string;
  percent?: number | null;
  n?: number | null;
  metric?: AgreementMetric | null;
  min_x100?: number | null;
  bound?: "lower" | null;
}

export interface SetupStation {
  key: string;
  label: string;
  kind: Station["kind"];
  description: string;
  has_stages: boolean;
  /** Stichproben-Station (Pilot): Teilmengen-Vorgaben greifen dort nicht. */
  sample: boolean;
  gate: GateCheckSpec[];
  allowed_checks: string[];
  subsets: SubsetPlan | null;
}

export interface SetupStep {
  key: "workflow" | "rules" | "team" | "criteria" | "subsets" | "library" | "search" | "forms";
  done: boolean;
  optional: boolean;
  detail: string;
}

/** Stand der Einrichtung; `editable`, solange keine Stufe geöffnet ist. */
export interface SetupView {
  editable: boolean;
  template_name: string;
  version: number;
  stations: SetupStation[];
  steps: SetupStep[];
}

export interface StationChange {
  key: string;
  keep: boolean;
  label: string;
  gate: GateCheckSpec[];
}

export interface Workflow {
  published: boolean;
  version: number;
  template_key: string;
  template_name: string;
  review_type: string;
  terms: Record<string, string>;
  criteria_schema: SchemaElement[];
  stations: Station[];
}

/** Quelle einer Leitlinie mit Adresse und Abrufdatum. */
export interface GuidelineSource {
  key: string;
  citation: string;
  url: string;
  license: string;
  accessed: string;
}

/** Ein Eintrag der Leitlinie: Zusammenfassung in eigenen Worten mit Verweis auf den Abschnitt im Original. */
export interface GuidelineEntry {
  id: string;
  title: string;
  source: string;
  section: string;
  url: string;
  text: string[];
  points: string[];
  stations: string[];
  areas: string[];
}

export interface Guideline {
  /** Schlüssel der Vorlage, zu der die Leitlinie gehört. */
  key: string;
  title: string;
  summary: string;
  sources: GuidelineSource[];
  entries: GuidelineEntry[];
}

export interface RegistrationSection {
  key: string;
  label: string;
  original: string;
}

export interface RegistrationItem {
  number: number;
  key: string;
  section: string;
  label: string;
  /** Name des Feldes im Register. */
  original: string;
  hint: string;
  suggestion: string;
  answer: string | null;
  status: "answered" | "suggested" | "open";
}

export interface RegistrationDraft {
  form: string;
  name: string;
  registry: string;
  citation: string;
  url: string;
  sections: RegistrationSection[];
  items: RegistrationItem[];
  n_answered: number;
  n_suggested: number;
  n_open: number;
  updated_at: string | null;
  registration: Registration | null;
  can_edit: boolean;
  /** Dieselben Texte nach den Pflichtfeldern von PROSPERO. */
  prospero: { label: string; keys: string[]; text: string }[];
}

/** Eine bestehende Registrierung bei OSF, auf die Felder des Formulars verteilt. */
export interface OsfImport {
  identifier: string;
  url: string;
  title: string;
  /** Name des Formulars, mit dem bei OSF registriert wurde. */
  schema: string;
  registered_on: string;
  answers: { key: string; text: string }[];
  /** Texte, zu denen das Formular kein Feld hat. */
  unmatched: { label: string; text: string }[];
  files: string[];
}

export interface TemplateInfo {
  key: string;
  name: string;
  review_type: string;
  description: string;
  stations: string[];
}

export interface ImportBatch {
  id: string;
  filename: string;
  format: string;
  source: string;
  status: string;
  n_records: number;
  n_duplicates: number;
  error: string;
  created_at: string;
  /** Leer bei Importen aus der Zeit vor der Angabe. */
  origin: string;
  search_id: string | null;
  search_version: number | null;
}

export const ORIGIN_LABEL: Record<string, string> = {
  database: t("Datenbank"),
  register: t("Register"),
  citation: t("Zitationssuche"),
  other: t("Andere Quelle"),
};

/** Woher die Treffer eines Imports stammen: eine Suche oder Quelle mit Herkunft. */
export interface ImportSource {
  source?: string;
  origin?: string;
  search_id?: string | null;
  search_version?: number | null;
}

export interface PeerReview {
  reviewed_on: string;
  note: string;
  reviewer: string | null;
  recorded_by: string;
}

export interface SearchLine {
  label: string;
  query: string;
  hits: number | null;
}

export interface SearchVersion {
  version: number;
  previous_version: number | null;
  source: string;
  platform: string;
  origin: string;
  query: string;
  searched_on: string;
  limits: string;
  hit_limit: number | null;
  hits: number | null;
  /** Die Suche Zeile für Zeile, je mit Trefferzahl. */
  lines: SearchLine[];
  change_note: string;
  published_at: string;
  peer_reviews: PeerReview[];
  n_imports: number;
  n_records: number;
  n_duplicates: number;
}

export interface Search {
  id: string;
  versions: SearchVersion[];
}

export interface DuplicatePair {
  a: RecordItem;
  b: RecordItem;
  a_source: string;
  b_source: string;
  similarity: number;
  /** Sicher (gesammelt bestätigen) oder zu prüfen. */
  level: "safe" | "check";
  /** Was jedes Feld zu dem Paar sagt; `score` fehlt, wenn ein Eintrag das Feld nicht hat. */
  fields: { field: string; score: number | null; against: boolean }[];
  /** Vorschlag, welcher Eintrag bleibt. */
  keep: string;
}

/** Regeln für Dublettenvorschläge (`duplicates::Rules`). */
export interface DuplicateRules {
  preset: "careful" | "standard" | "thorough" | "custom";
  version: number;
  title_suggest: number;
  title_safe: number;
  author_min: number;
  year_tolerance: number;
  fields: string[];
}

export interface DuplicateList {
  pairs: DuplicatePair[];
  total: number;
  n_safe: number;
  rules: DuplicateRules;
  /** Hat die Leitung die Regeln festgelegt? Sonst gilt die Voreinstellung. */
  rules_set: boolean;
  presets: DuplicateRules[];
  n_exact: number;
  n_resolved: number;
  n_distinct: number;
  /** Vermerke über Dubletten, die vor dem Import in einer anderen Anwendung entfernt wurden. */
  external: ExternalDuplicates[];
}

export interface ExternalDuplicates {
  id: string;
  tool: string;
  removed: number;
  note: string;
  at: string;
}

export interface PairDecision {
  a: string;
  b: string;
  decision: "duplicate" | "distinct";
  keep?: string | null;
}

export interface Member {
  actor_id: string;
  name: string;
  role: string;
  is_me: boolean;
  /** Fingerabdruck des öffentlichen Schlüssels, zum Nennen außerhalb der App. */
  key: string;
}

export interface ReviewDetail {
  id: string;
  title: string;
  role: string;
  me: string;
  members: Member[];
  n_records: number;
  n_duplicates: number;
  /** Vor dem Import in anderen Anwendungen entfernte Dubletten (Vermerk der Leitung). */
  n_external_duplicates: number;
  criteria: Criteria;
  stages: Stage[];
  imports: ImportBatch[];
  workflow: Workflow;
  /** Ob die Leitung KI-Vorschläge in diesem Review erlaubt. */
  ai_allowed: boolean;
}

export interface RecordItem {
  id: string;
  title: string;
  abstract: string;
  authors: string;
  year: number | null;
  journal: string;
  doi: string;
  url: string;
  keywords: string;
  duplicate_of: string | null;
}

export interface Progress {
  done: number;
  total: number;
}

export interface StageDetail {
  stage: Stage;
  /** Verfahren der Relevanzsortierung, wenn die Leitung sie eingeschaltet hat. */
  ranking: string | null;
  role: string;
  progress: Progress;
  /** Kriterien, mit denen die Stufe geöffnet wurde. */
  criteria: Criteria;
  newer_criteria: boolean;
  criteria_schema: SchemaElement[];
  members: Member[];
  terms: Record<string, string>;
  ai_allowed: boolean;
  /** KI-Screenings außerhalb der App; in einer verblindeten Stufe nur die eigenen. */
  ai_screenings: AiScreeningView[];
  /** Zurückgenommene KI-Screenings, die sich wiederherstellen lassen. */
  ai_withdrawn: AiScreeningView[];
  /** Erweiterungen der Prüfmenge bei „eine Stimme mit Prüfung“. */
  extensions: ExtensionView[];
}

/** Wie eine Erweiterung der Prüfmenge bestimmt wird. */
export interface ExtendSpec {
  source: "random" | "list" | "all";
  decision: "include" | "exclude" | "maybe" | null;
  percent: number | null;
  count: number | null;
  seed: number | null;
  record_ids: string[];
  origin: string;
  note: string;
}

export interface ExtensionPreview {
  n_pool: number;
  n_records: number;
  n_done: number;
  n_skipped: number;
  seed: number | null;
  applied: boolean;
}

export interface ExtensionView {
  id: string;
  n_records: number;
  n_done: number;
  source: string;
  decision: string | null;
  percent: number | null;
  count: number | null;
  seed: number | null;
  origin: string;
  note: string;
  by: string;
  at: string;
}

/** Ein KI-Screening, das außerhalb der App lief und von der Leitung eingelesen wurde. */
export interface AiScreeningView {
  entry: string;
  model: string;
  prompt: string;
  runs: number;
  rule: "any" | "majority" | "all";
  note: string;
  source: string;
  by: string;
  at: string;
  n_records: number;
  n_include: number;
  /** Eingeschlossen von der KI, ausgeschlossen von der ersten Stimme: geht an eine zweite Person. */
  n_flagged: number;
}

export interface AiScreeningMeta {
  model: string;
  prompt: string;
  rule: "any" | "majority" | "all";
  note: string;
}

/** Ergebnis beim Einlesen eines KI-Screenings; ohne `applied` nur die Vorschau. */
export interface AiScreeningImport {
  n_rows: number;
  n_records: number;
  runs: number;
  n_include: number;
  n_flagged: number;
  not_in_stage: number;
  unmatched: string[];
  invalid: string[];
  applied: boolean;
}

export interface Vote {
  name: string;
  decision: string;
  primary_reason: string | null;
  reasons: string[];
  note: string;
  /** Was die KI dieser Person vorgeschlagen hatte, falls sie einen Vorschlag eingeholt hat. */
  ai: string | null;
}

/** Filter der Liste auf der Screening-Seite. Gesperrte Filter weist der Kern ab. */
export interface RecordFilter {
  decision?: string | null;
  person?: string | null;
  votes_min?: number | null;
  votes_max?: number | null;
  keyword?: string | null;
  query?: string | null;
  /** Reihenfolge der Liste; ohne Angabe die der Stufe. */
  sort?: ListOrder | null;
  /** Nur diese Teilmenge. */
  subset?: number | null;
  /** Nur die eigenen Teilmengen. */
  mine?: boolean;
  offset?: number;
  limit?: number | null;
}

export type ListOrder = "position" | "title" | "author" | "year" | "year_desc" | "relevance";

/** Was der Test fürs Aufhören (Callaghan & Müller-Hansen 2020) über einen Stand sagt. */
export interface Stopping {
  n_seen: number;
  n_included: number;
  n_total: number;
  /** p-Wert für „Recall unter 95 %“ in Zehntausendsteln; null ohne Einschluss. */
  p_x10000: number | null;
  /** Mit 95 % Konfidenz sind mindestens 95 % der relevanten Einträge gefunden. */
  reached: boolean;
  /** Höchster Recall in Prozent, der mit 95 % Konfidenz erreicht ist. */
  recall_at_least: number | null;
  since_last_include: number;
}

/** Relevanzsortierung einer Stufe. */
export interface RankingView {
  method: string | null;
  version: number;
  seed: number;
  since: string | null;
  editable: boolean;
  /** Modell der Bedeutungsvektoren bei `semantic`. */
  model: string | null;
  /** Bei `semantic`: wie viele Texte der Stufe auf diesem Rechner einen Vektor haben. */
  vectors: { done: number; total: number } | null;
  /** Bei `prior`: wie viele Einträge eine Bewertung durch die KI haben. */
  scored: { done: number; total: number } | null;
  /** Ob die Leitung KI-Funktionen erlaubt. */
  ai_allowed: boolean;
  /** Test über die eigenen Entscheidungen. */
  mine: Stopping | null;
  /** Test über die Entscheidungen der Stufe; erst nach dem Entblinden. */
  stage: Stopping | null;
  /** Ob und wie die Leitung die Sichtung beendet hat. */
  stop: ScreeningStop | null;
}

/** Ein beendetes Sichten: Begründung und Stand des Tests fürs Aufhören zu dem Zeitpunkt. */
export interface ScreeningStop {
  reason: string;
  n_seen: number;
  n_total: number;
  n_included: number;
  recall_at_least: number | null;
  by: string;
  at: string;
}

export type SubsetRule = "random" | "title" | "author" | "year" | "position";

export interface SubsetMember {
  actor_id: string;
  name: string;
  is_me: boolean;
  /** Bearbeitete Einträge des Teils; fehlt für andere, solange die Stufe verblindet ist. */
  done: number | null;
}

export interface Subset {
  number: number;
  size: number;
  first: string;
  last: string;
  /** Von der Leitung vergeben; sonst steht der Teil zur Selbstwahl. */
  assigned: boolean;
  members: SubsetMember[];
  mine: boolean;
  can_claim: boolean;
  can_release: boolean;
}

export interface Subsets {
  /** Regel der geltenden Aufteilung; fehlt, wenn die Stufe nicht geteilt ist. */
  rule: SubsetRule | null;
  seed: number | null;
  defined_by: string;
  defined_at: string;
  subsets: Subset[];
  /** So viele Personen braucht ein Teil. */
  capacity: number;
  n_records: number;
  can_manage: boolean;
  can_write: boolean;
  closed: boolean;
  people: { actor_id: string; name: string; role: string }[];
}

export interface ListRow {
  id: string;
  title: string;
  year: number | null;
  my_decision: string | null;
  /** Ob die Stufe von mir noch eine Stimme braucht (Auswahlregel der Stufe). */
  wants_my_vote: boolean;
  n_votes: number | null;
  status: string | null;
  decision: string | null;
  /** Teilmenge des Eintrags, wenn die Stufe geteilt ist. */
  subset: number | null;
}

export interface RecordList {
  items: ListRow[];
  total: number;
  keywords: { keyword: string; kind: "include" | "exclude"; n: number }[];
  locked: string[];
  /** Zahl der Teilmengen der Stufe, 0 ohne Aufteilung, und die eigenen davon. */
  subsets: number;
  my_subsets: number[];
}

export interface MyVote {
  decision: string;
  primary_reason: string | null;
  reasons: string[];
  note: string;
}

export interface RecordDetail {
  record: RecordItem;
  my_vote: MyVote | null;
  fulltext: FullText | null;
  my_suggestion: Suggestion | null;
  /** Bei „eine Stimme mit Prüfung“: der Ausschluss der ersten Person, den diese Person prüfen soll. */
  verifying: Vote | null;
  /** Ergebnisse eines KI-Screenings außerhalb der App; erst nach der eigenen Stimme oder beim Prüfen. */
  ai_screening: { model: string; prompt: string; decision: string }[];
  /** Schlagwörter und Begriffe des Verzeichnisses in Titel und Abstract. */
  hits: TextHits;
  /** Entscheidungen in früheren Runden derselben Ebene, etwa im Pilot; nur aus entblindeten Runden. */
  earlier: EarlierDecision[];
}

export interface EarlierDecision {
  stage_id: string;
  stage: string;
  decision: string;
  how: "consensus" | "lead" | "votes" | "mine";
}

/** Übernahme abgeglichener Pilotwerte in eine Formular-Runde. */
export interface FormCarry {
  applied: boolean;
  n_sources: number;
  n_values: number;
  /** Quellen mit schon eigenen Werten oder solche, die die Person nur prüft. */
  skipped: number;
}

export interface FormCarrySource {
  stage_id: string;
  name: string;
  preview: FormCarry;
}

/** Eine frühere Runde, aus der sich eigene Stimmen übernehmen lassen. */
export interface CarrySource {
  stage_id: string;
  name: string;
  n_votes: number;
}

/** Ein KI-Vorschlag zu einem Eintrag, wie er im Log steht. Er ist keine Stimme. */
export interface Suggestion {
  id: string;
  model: string;
  suggested: string;
  reason: string | null;
  rationale: string;
  /** `accepted`, `declined` oder `null`, solange nichts vermerkt ist. */
  outcome: string | null;
  at: string;
}

/** Farben einer Markierung im Volltext, wie der Kern sie kennt. */
export const HIGHLIGHT_COLORS = ["yellow", "green", "blue", "pink", "orange", "purple"] as const;
/** Seitenbreite und Seitenhöhe in den Einheiten der Rechtecke. */
export const HIGHLIGHT_UNITS = 10000;

/** Rechteck `[x, y, Breite, Höhe]` in Zehntausendsteln der Seite, von links oben. */
export type HighlightRect = [number, number, number, number];

export interface NewHighlight {
  page: number;
  rects: HighlightRect[];
  text: string;
  color: string;
  note: string;
}

/** Eine Markierung im Volltext; sie gehört zur Stufe, in der sie gesetzt wurde. */
export interface Highlight extends NewHighlight {
  id: string;
  stage_id: string;
  stage_name: string;
  actor_id: string;
  name: string;
  mine: boolean;
  /** Die eigene Markierung in einer offenen Stufe. */
  editable: boolean;
  /** Sie gehört zu einer Datei, die dem Eintrag nicht mehr zugeordnet ist. */
  stale: boolean;
  sha256: string;
  at: string;
}

/** Vorschlag der KI zu einem Feld des Formulars, mit Belegstelle aus dem Volltext. */
export interface ProposedValue {
  value: FormValue;
  quote: string;
  page: number | null;
}

/** Vorschlag der KI für die Felder eines Formulars, gelesen aus dem Volltext einer Quelle. */
export interface Extraction {
  id: string;
  model: string;
  fulltext_sha256: string;
  form_version: number;
  /** Der Volltext war zu lang; die KI sah nur den Anfang. */
  truncated: boolean;
  /** Feld → Vorschlag; Felder ohne Vorschlag fehlen. */
  fields: Record<string, ProposedValue>;
  /** Übernommene Felder; `null`, solange nichts vermerkt ist. */
  accepted: string[] | null;
  at: string;
}

export interface AiSuggestion {
  suggestion: Suggestion;
  /** Der Prompt, der dafür gesendet wurde. */
  prompt: string;
}

/** Stand eines Volltexts. Die Datei liegt im verknüpften Ordner oder in Zotero, nie in der App. */
export interface FullText {
  status: "retrieved" | "unavailable";
  origin: "folder" | "zotero" | "library" | "";
  path: string;
  /** Bei `library` das Programm. */
  tool: string;
  zotero_key: string;
  sha256: string;
  size: number;
  reason: string;
  set_by: string;
  set_at: string;
}

export interface ZoteroLink {
  library_type: "user" | "group";
  library_id: number;
  collection_key: string | null;
  name: string;
}

export interface ZoteroLibrary {
  library_type: "user" | "group";
  library_id: number;
  name: string;
  collections: { key: string; name: string }[];
}

export interface FullTextRow {
  record_id: string;
  title: string;
  authors: string;
  year: number | null;
  doi: string;
  needed: boolean;
  fulltext: FullText | null;
  /** `received`: Datei der Leitung auf diesem Rechner. */
  file: "ok" | "missing" | "received" | "";
  zotero_item: string | null;
}

export interface FullTextOverview {
  folder: string | null;
  folder_found: boolean;
  zotero: ZoteroLink | null;
  /** Bibliothek, die die Leitung für das Team verknüpft hat (aus dem Log): Programm und Dateiname. */
  team_library: { tool: LibraryTool; name: string } | null;
  needed: number;
  retrieved: number;
  unavailable: number;
  /** Volltexte, die als Datei der Leitung hier liegen. */
  received: number;
  received_folder: string | null;
  /** Einträge mit gemerktem Dateiverweis aus einem Export. */
  links: number;
  /** Bibliothek einer Literaturverwaltung, auf diesem Rechner verknüpft. */
  library: LibraryLink | null;
  library_found: boolean;
  rows: FullTextRow[];
}

export type LibraryTool = "endnote" | "citavi" | "jabref" | "export";

export interface LibraryLink {
  tool: LibraryTool;
  path: string;
}

/** Eine gelesene Bibliothek: was sie enthält und was davon zu Einträgen des Reviews passt. */
export interface LibraryStatus {
  link: LibraryLink;
  preview: { tool: LibraryTool; name: string; n_items: number; n_with_files: number; n_found: number };
  matched: LinksRead | null;
}

/** Eine gefundene Datei außerhalb des verknüpften Ordners. */
export interface OutsideFile {
  record_id: string;
  title: string;
  path: string;
  size: number;
}

export interface LinksCopied {
  copied: number;
  reused: number;
  assigned: number;
}

/** Ein Export nur zum Zuordnen der Dateien eingelesen. */
export interface LinksRead {
  n_items: number;
  n_with_files: number;
  n_matched: number;
  unmatched: string[];
}

/** Vorschläge aus den Dateiverweisen eines Exports. */
export interface LinkSuggestions {
  suggestions: FileSuggestion[];
  n_linked: number;
  missing: number;
  outside: number;
  folder_hint: string | null;
  outside_files: OutsideFile[];
}

/** Was in eine Datei mit Volltexten soll; ohne Empfängerinnen alle anderen im Team. */
export interface FilesSpec {
  recipients: string[];
  only_new: boolean;
}

export interface FilesPreview {
  n_retrieved: number;
  n_sent: number;
  bytes: number;
  bytes_new: number;
}

export interface FilesWritten {
  n_files: number;
  bytes: number;
  recipients: string[];
  skipped: FileProblem[];
}

export interface FilesReceived {
  review_id: string;
  n_files: number;
  n_new: number;
  n_known: number;
  rejected: { record_id: string; title: string; reason: string }[];
}

/** Vorschlag, eine Datei aus dem Ordner einem Eintrag zuzuordnen. */
export interface FileSuggestion {
  record_id: string;
  title: string;
  authors: string;
  year: number | null;
  path: string;
  size: number;
  basis: "doi_metadata" | "doi_filename" | "title" | "author_year" | "export" | "library";
  similarity: number;
  /** `folder`: Pfad im verknüpften Ordner; `library`: Pfad in der für das Team verknüpften Bibliothek. */
  origin: "folder" | "library";
}

/** Ein Eintrag, den die Leitung von Hand anlegt. */
export interface ManualRecord {
  title: string;
  authors: string;
  year: number | null;
  journal: string;
  doi: string;
  pmid: string;
  url: string;
  abstract: string;
}

/** Ergebnis einer Bestätigung: zugeordnete Volltexte und Einträge, deren PDF hier nicht lesbar war. */
export interface ZoteroConfirmed {
  assigned: number;
  missing: string[];
}

export interface ZoteroSuggestion {
  record_id: string;
  title: string;
  authors: string;
  year: number | null;
  item_key: string;
  item_title: string;
  attachment_key: string | null;
  basis: "doi" | "title";
  similarity: number;
}

export interface FileProblem {
  record_id: string;
  title: string;
  path: string;
  problem: "missing" | "changed";
}

/** Erwartete Dauer einer KI-Anfrage: Median in Sekunden und die Zahl der Anfragen, aus denen er stammt. */
export interface AiExpected {
  seconds: number;
  requests: number;
}

export interface Conflict {
  record: RecordItem;
  status: string;
  votes: Vote[];
  hits: TextHits;
}

export interface CohenPair {
  rater_a: string;
  rater_b: string;
  n_items: number;
  p_o: number | null;
  p_e: number | null;
  kappa: number | null;
  pabak: number | null;
}

export interface Estimate {
  value: number | null;
  ci_low: number | null;
  ci_high: number | null;
  level: number;
  n_items: number;
  n_boot: number;
  seed: number;
}

export interface Summary {
  stage: Stage;
  progress: Progress;
  /** Je Person: abgegebene Stimmen und was noch ihre Stimme braucht (fehlt bei verblindeter Stufe). */
  reviewers: { name: string; n_votes: number; n_open?: number | null }[] | null;
  decisions: {
    include: number;
    exclude: number;
    maybe: number;
    disagreement: number;
    needs_clarification: number;
    pending: number;
  } | null;
  agreement: {
    percent: { n_items: number; percent_agreement: number | null };
    percent_ci: Estimate;
    krippendorff: { n_items: number; alpha: number | null };
    alpha_ci: Estimate;
    cohen_pairs: CohenPair[];
  } | null;
  /** Die Maßzahl, an der das Gate der Station hängt. */
  gate: { metric: string; requirement: string } | null;
}

export interface Snapshot {
  label: string;
  hash: string;
  n_heads: number;
  gate: GateResult | null;
}

export interface ChainReport {
  n_events: number;
  n_bad: number;
  problems: string[];
  ok: boolean;
}

export interface MergeReport {
  accepted: number;
  already_known: number;
  rejected: string[];
  /** Ereignisse hinter einer Abweisung in derselben Kette; nicht geprüft und nicht übernommen. */
  skipped: number;
  records_added: number;
  /** Nur beim Einlesen eines Pakets: eigene Arbeit, die nach dem Schließen ankam und nicht zählt. */
  late: LateWork[];
}

export interface BundleImported {
  review_id: string;
  title: string;
  created: boolean;
  report: MergeReport;
  /** Mit diesem Paket begann das Lernmodul zu zweit (eingeladenes Mitglied). */
  lesson?: boolean;
}

/** Ein Zeitstempel im Log, geprüft gegen diese Datei. */
export interface Stamp {
  id: string;
  at: string;
  by: string;
  tsa: string;
  /** Zeitpunkt laut Dienst, UTC. */
  time: string;
  heads_sha256: string;
  n_events: number;
  n_chains: number;
  valid: boolean;
  problem: string;
  signer: { subject: string; issuer: string; fingerprint: string; not_before: string; not_after: string } | null;
  serial: string;
  n_unchecked: number;
  covers: string[];
}

export interface TimestampsStatus {
  can_stamp: boolean;
  stamps: Stamp[];
  milestones: { kind: "registration" | "gate"; label: string; at: string; stamped: string | null }[];
  pending: number;
  uncovered: number;
  /** Name des auf diesem Rechner eingetragenen Dienstes; leer: keiner. */
  service: string;
  auto: boolean;
  failed: string;
}

/** Ein Hinweis von Crossref zu einem Eintrag: Rückzug, Korrektur, Expression of Concern … */
export interface RetractionNotice {
  record_id: string;
  doi: string;
  notice_doi: string;
  kind: string;
  kind_label: string;
  label: string;
  source: string;
  date: string;
  found_at: string;
  title: string;
  authors: string;
  year: number | null;
  included: boolean;
  /** Rückzug oder Expression of Concern: braucht eine Entscheidung der Leitung. */
  serious: boolean;
  decision: { decision: string; note: string; by: string; at: string } | null;
}

export interface RetractionBrief {
  record_id: string;
  title: string;
  authors: string;
  year: number | null;
}

export interface RetractionsView {
  can_check: boolean;
  checks: { id: string; at: string; by: string; scope: "included" | "all"; n_checked: number; n_without_doi: number; n_unknown: number; n_notices: number }[];
  rows: RetractionNotice[];
  n_included: number;
  /** Alle aktiven Einträge: der Umfang von „Alle Einträge prüfen“. */
  n_records: number;
  without_doi: RetractionBrief[];
  unchecked: RetractionBrief[];
  open: number;
}

/** Ergebnis eines Abgleichs mit dem gemeinsamen Ordner. */
export interface SyncReport {
  folder: string;
  synced_at: string;
  written: { actor_id: string; name: string; kind: "package" | "return"; events: number }[];
  /** Eigene Dateien, die schon auf dem neuesten Stand waren. */
  unchanged: number;
  received: { actor_id: string; name: string; kind: "package" | "return"; report: MergeReport }[];
  /** Dateien für die eigene Person, die sich nicht einlesen ließen; sie werden wieder versucht. */
  unreadable: { file: string; name: string; reason: string }[];
  removed: number;
}

export interface SharedStatus {
  /** Leer: kein Ordner verknüpft. */
  folder: string;
  reachable: boolean;
  last_sync: string;
  /** Hinweise früherer Abgleiche, bis sie gesehen sind. */
  notes: SyncNote[];
}

export interface SyncNote {
  name: string;
  text: string;
  at: string;
}

/** Eigene Arbeit in einer Stufe, die geschlossen war, bevor sie bei der Leitung ankam. */
export interface LateWork {
  stage_id: string;
  stage: string;
  n_records: number;
}

export interface StageParams {
  name: string;
  kind: string;
  blind: boolean;
  min_reviewers: number;
  maybe_as: string | null;
  scope: string;
  sample_size: number | null;
  seed: number | null;
  source_stage: string | null;
  station: string | null;
  decision_rule: string | null;
  conflict_rule: string | null;
  verify: Verify | null;
  reason_required: boolean | null;
  form_id?: string | null;
  /** Bei `scope = "list"`: die vorgegebenen Einträge. */
  record_ids?: string[];
  /** Bei `scope = "list"`: wie die Liste entstand. */
  list_origin?: string;
  /** KI-Screenings früherer Runden dieser Station übernehmen. */
  carry_ai?: boolean;
  ai_second_vote?: boolean | null;
  roles?: Roles | null;
  /** Wer abstimmt; leer = alle, die abstimmen dürfen. */
  voters?: string[];
  /** Formular-Stufe nur für Quellen dieser Quellenarten. */
  source_types?: string[];
}

export const RULE_LABEL: Record<string, string> = {
  unanimous: t("Einstimmig"),
  liberal: t("Eine Einschluss-Stimme genügt"),
  single_verified: t("Eine Stimme, zweite Person prüft"),
};
export const CONFLICT_LABEL: Record<string, string> = {
  discussion: t("Diskussion"),
  third_person: t("Entscheid durch eine dritte Person"),
  discussion_third: t("Diskussion, ohne Einigung dritte Person"),
};

/** Begriff aus der Vorlage, z. B. „Einträge“ oder „Quellen“. */
export function term(terms: Record<string, string> | undefined, key: string, fallback: string): string {
  return terms?.[key] || fallback;
}

/**
 * Zahl mit dem Begriff der Vorlage in Einzahl oder Mehrzahl: „1 Eintrag“, „12 Einträge“. `plural` ist der
 * Schlüssel der Mehrzahl (`records`, `sources`); die Einzahl steht unter demselben Schlüssel ohne „s“.
 */
export function counted(terms: Record<string, string> | undefined, n: number, plural: "records" | "sources"): string {
  const one = plural === "records" ? term(terms, "record", t("Eintrag")) : term(terms, "source", t("Quelle"));
  const many = plural === "records" ? term(terms, "records", t("Einträge")) : term(terms, "sources", t("Quellen"));
  return `${formatNumber(n)}\u00a0${n === 1 ? one : many}`;
}

/** Ergebnis eines Gates in einem Satz je Prüfung; `appraisal` für eine Bewertungsstation. */
export function gateText(gate: GateResult, appraisal = false): string {
  return gate.checks
    .map((c) => {
      if (c.check === "agreement_min" && c.metric) {
        const metric = METRIC_LABEL[c.metric];
        const threshold = formatNumber((c.threshold_x10000 ?? 0) / 10000, 2);
        if (c.denominator === 0) return t("{metric} nicht bestimmbar, noch kein Eintrag doppelt bewertet; verlangt sind {threshold}", { metric, threshold });
        const value = c.value_x10000 == null ? t("nicht bestimmbar") : formatNumber(c.value_x10000 / 10000, 2);
        const text = t("{metric} {value}, verlangt sind {threshold}", { metric, value, threshold });
        if (c.bound !== "lower") return text;
        const low = c.ci_low_x10000 == null ? t("nicht bestimmbar") : formatNumber(c.ci_low_x10000 / 10000, 2);
        return t("{text}, untere Grenze des 95-%-Intervalls {low}", { text, low });
      }
      if (c.check === "agreement_min") {
        const threshold = formatPercent(c.threshold_percent ?? 0);
        if (c.percent_x100 == null) return t("Übereinstimmung nicht bestimmbar, noch kein Eintrag doppelt bewertet; verlangt sind {threshold}", { threshold });
        const percent = formatPercent(c.percent_x100 / 100, c.percent_x100 % 100 === 0 ? 0 : 1);
        const text = t("Übereinstimmung {percent}, verlangt sind {threshold}", { percent, threshold });
        if (c.bound !== "lower") return text;
        const low = c.ci_low_x10000 == null ? t("nicht bestimmbar") : formatPercent(c.ci_low_x10000 / 100, 1);
        return t("{text}, untere Grenze des 95-%-Intervalls {low}", { text, low });
      }
      if (c.check === "all_decided") return t("{n} von {total} entschieden", { n: c.numerator, total: c.denominator });
      if (c.check === "no_open_conflicts") return tn("{n} offener Konflikt", "{n} offene Konflikte", c.numerator);
      // Gates der Formular-Stationen
      if (c.check === "form_confirmed") return c.passed ? t("Formular bestätigt") : t("Formular noch nicht bestätigt");
      if (c.check === "all_extracted") {
        const counts = { n: c.numerator, total: c.denominator };
        return appraisal ? t("{n} von {total} bewertet", counts) : t("{n} von {total} extrahiert", counts);
      }
      if (c.check === "no_open_differences") return tn("{n} Quelle mit offener Abweichung", "{n} Quellen mit offener Abweichung", c.numerator);
      if (c.check === "all_sources_assigned") return tn("{n} Quelle ohne Runde", "{n} Quellen ohne Runde", c.numerator);
      return c.passed ? t("{check} erfüllt", { check: c.check }) : t("{check} nicht erfüllt", { check: c.check });
    })
    .join("; ");
}

export const canManage = (role: string) => role === "owner" || role === "admin";
export const canVote = (role: string) => role === "owner" || role === "admin" || role === "reviewer";

/** Grund eines Ausschlusses mit Zahl; ohne Kürzel heißt: kein Hauptgrund genannt. */
export interface ReasonCount {
  code: string;
  text: string;
  n: number;
}

/** Eine Ebene des Flussdiagramms: eine Screening-Station mit allen Runden. */
export interface FlowLevel {
  key: string;
  label: string;
  rounds: number;
  input_from: string | null;
  input: number;
  retrieval: { sought: number; unavailable: number; open: number; waiting: number } | null;
  not_assigned: number;
  /** Hier geprüft, obwohl die Ebene davor sie nachträglich anders entschieden hat; zählt zum Eingang. */
  revised: number;
  assessed: number;
  included: number;
  excluded: number;
  open: number;
  blinded: number;
  /** Ohne Stimme, weil die Leitung die Sichtung beendet hat; weder offen noch entschieden. */
  unscreened: number;
  reasons: ReasonCount[];
  fulltext: boolean;
  /** Von den Geprüften und Eingeschlossenen: Einträge aus Zitationssuche und anderen Wegen. */
  other_assessed: number;
  other_included: number;
}

export interface TypeCount {
  /** Schlüssel der Quellenart; leer für „ohne Quellenart“. */
  key: string;
  label: string;
  n: number;
}

export interface SourceRecord extends RecordItem {
  primary: boolean;
  /** Ob der Eintrag am Ende der Auswahl eingeschlossen ist. */
  included: boolean;
}

/** Eine Quelle: ein einzelner Eintrag oder ein Bündel mit Haupteintrag. */
export interface SourceView {
  /** ID des Haupteintrags. */
  id: string;
  study_id: string | null;
  label: string;
  source_type: string;
  records: SourceRecord[];
}

export interface SourceList {
  sources: SourceView[];
  /** Quellenarten der Vorlage; ohne Liste ist die Quellenart freier Text. */
  source_types: SchemaElement[];
  n_records: number;
  n_sources: number;
  n_without_type: number;
  by_type: TypeCount[];
  level: string | null;
  complete: boolean;
}

export interface Flow {
  sources: { source: string; origin: string; n_records: number; n_duplicates: number }[];
  identified: number;
  exact_duplicates: number;
  resolved_duplicates: number;
  /** Vor dem Import in einer anderen Anwendung entfernt; zählt zu `identified`. */
  external_duplicates: number;
  external: { tool: string; removed: number }[];
  unique: number;
  /** Von `identified`: Treffer aus Zitationssuche und anderen Wegen. */
  other_identified: number;
  levels: FlowLevel[];
  included: number | null;
  /** Dasselbe nach dem Bündeln. */
  included_sources: number | null;
  source_types: TypeCount[];
  complete: boolean;
  record_term: string;
  records_term: string;
  source_term: string;
  sources_term: string;
  /** Art des Diagramms aus der Vorlage, etwa `prisma_2020`; leer für die übliche Form. */
  style?: string;
}

export interface Report {
  flow: Flow;
  /** Stellen, an denen das Diagramm nicht aufgeht; im Normalfall leer. */
  problems: string[];
  svg: string;
  methods: string;
  search_appendix: string;
  n_excluded_rows: number;
  protocol: Protocol;
  /** Fehlt, wenn die Vorlage keine Checkliste nennt. */
  checklist: Checklist | null;
  table: { n_sources: number; n_charted: number; n_fields: number; n_sections: number };
  /** Ampel der Bewertung und Zusammenfassung je Domäne; fehlen ohne Urteile. */
  appraisal_svg: string | null;
  appraisal_domains_svg: string | null;
  /** KI-Vorschläge gemessen an den Entscheidungen der Menschen; leer ohne Vorschläge außerhalb verblindeter Stufen. */
  ai_evaluation: AiEvaluation;
  /** Was-wäre-wenn der Auswahlregeln je Screening-Station; leer, solange sich nichts vergleichen lässt. */
  sensitivity: StationSensitivity[];
  /** Überschneidung der Primärstudien (Umbrella Review); fehlt ohne Abschnitt mit Primärstudien. */
  overlap: Overlap | null;
  /** CCA je Paar als SVG; fehlt unter zwei Reviews. */
  overlap_svg: string | null;
  /** Befunde mit Glaubwürdigkeit (qualitative Evidenzsynthese). */
  findings: FindingCounts | null;
  /** Zeitleiste, wenn ein Feld sie als Auswertung nennt. */
  timeline: {
    category_label: string;
    options: string[];
    turning_label: string;
    points: { record_id: string; source: string; year: number | null; category: string; turning: string }[];
  } | null;
  timeline_svg: string | null;
  /** Verteilungen der Auswahlfelder mit der Auswertung „Häufigkeit“. */
  distributions: { field: string; label: string; counts: [string, number][]; n_sources: number; n_empty: number }[];
}

export interface Overlap {
  reviews: string[];
  review_ids: string[];
  studies: string[];
  /** `matrix[studie][review]` */
  matrix: boolean[][];
  n_mentions: number;
  /** CCA nach Pieper et al. (2014), 0–1. */
  cca: number | null;
  pairs: { a: number; b: number; shared: number; union: number; cca: number | null }[];
  /** Ähnlich geschriebene Primärstudien: vermutlich dieselbe, in der Matrix noch getrennt. */
  similar: [string, string][];
}

export interface FindingRow {
  record_id: string;
  source: string;
  authors: string;
  year: number | null;
  title: string;
  entry: string;
  field: string;
  finding: string;
  illustration: string;
  page: number | null;
  /** `unequivocal`, `credible`, `unsupported` oder leer. */
  credibility: string;
  reference: string;
}

export interface CredibilityCount {
  by_level: [number, number, number];
  unrated: number;
}

/** Was die Leitung festhält: Kategorien aus Befunden, synthetisierte Befunde aus Kategorien. */
export interface MetaAggregation {
  categories: { id: string; label: string; findings: string[] }[];
  syntheses: { id: string; statement: string; categories: string[] }[];
}

export interface MetaView {
  categories: { id: string; label: string; findings: FindingRow[]; credibility: CredibilityCount }[];
  syntheses: { id: string; statement: string; categories: string[]; n_findings: number; credibility: CredibilityCount }[];
  unassigned: FindingRow[];
  missing: string[];
  editable: boolean;
}

export interface FindingCounts {
  n_sources: number;
  n_findings: number;
  /** eindeutig, glaubwürdig, nicht gestützt */
  by_level: [number, number, number];
  unrated: number;
}

/** Anteil k/n mit 95-%-Intervall nach Wilson (0–1); ohne Fälle `null`. */
export interface Rate { k: number; n: number; value: number | null; low: number | null; high: number | null }

/** Kappa oder PABAK mit Perzentil-Bootstrap. */
export interface Estimate { value: number | null; ci_low: number | null; ci_high: number | null; n_items: number; n_boot: number; seed: number }

export interface ScreeningEval {
  station: string;
  label: string;
  model: string;
  n_suggestions: number;
  /** Ohne finale Entscheidung der Stufe. */
  n_open: number;
  /** Vorschlag oder Entscheidung weder Ein- noch Ausschluss. */
  n_unrated: number;
  true_include: number;
  false_include: number;
  true_exclude: number;
  false_exclude: number;
  sensitivity: Rate;
  specificity: Rate;
  false_exclusions: Rate;
  kappa: Estimate;
  pabak: Estimate;
}

export interface ExtractionEval {
  station: string;
  label: string;
  model: string;
  n_suggestions: number;
  fields: { key: string; label: string; proposed: number; accepted: number; changed: number }[];
}

export interface AiEvaluation { screening: ScreeningEval[]; extraction: ExtractionEval[] }

/** Eine Lesart der Stimmen (`liberal`, `strict`, `first`, `second`) gegen die tatsächliche Auswahl. */
export interface SensitivityScenario {
  key: string;
  label: string;
  n_include: number;
  n_exclude: number;
  /** Tatsächlich ausgeschlossen, in dieser Lesart eingeschlossen. */
  to_include: number;
  /** Tatsächlich eingeschlossen, in dieser Lesart ausgeschlossen. */
  to_exclude: number;
  /** Von `to_exclude`: am Ende des Reviews eingeschlossen. */
  lost: number;
}

export interface SensitivityConflicts {
  n: number;
  to_include: number;
  to_exclude: number;
  by_rule: number;
  discussion: number;
  third_person: number;
  lead: number;
  overruled: number;
}

export interface StationSensitivity {
  station: string;
  label: string;
  rules: string[];
  n_decided: number;
  /** Mit mindestens zwei Stimmen; nur sie lassen sich vergleichen. */
  n_compared: number;
  n_included: number;
  conflicts: SensitivityConflicts;
  scenarios: SensitivityScenario[];
}

export interface Registration {
  /** JJJJ-MM-TT */
  registered_on: string;
  registry: string;
  identifier: string;
  note: string;
  /** Erster Eintrag im Review; ab hier zählen neue Versionen als Abweichung. */
  recorded_at: string;
  corrected: boolean;
}

export interface Deviation {
  kind: "criteria" | "search" | "form" | "workflow" | "gate";
  at: string;
  title: string;
  note: string;
}

/** Was ins Reproduktionspaket käme; Zahlen für den Dialog vor dem Erstellen. */
export interface PublicationPreview {
  n_records: number;
  n_events: number;
  n_people: number;
  /** Wörtliche Stellen aus Volltexten: Markierungen und Belege der KI-Extraktion. */
  n_quotes: number;
  /** Ereignisse mit eigenem Freitext; dort können Namen stehen. */
  n_notes: number;
  /** Stufen, die noch verblindet sind; mit ihnen entsteht kein Paket. */
  blind_stages: string[];
  registration: Registration | null;
  /** Fingerabdruck des Schlüssels, mit dem das Review angelegt wurde. */
  owner_key: string;
}

export interface Protocol {
  registration: Registration | null;
  deviations: Deviation[];
}

export interface ChecklistItem {
  number: number;
  section: string;
  topic: string;
  status: "ready" | "open" | "manual" | "optional";
  material: string;
}

export interface Checklist {
  name: string;
  items: ChecklistItem[];
}

// ---------------------------------------------------------------- Formulare

export type FieldType = "text" | "integer" | "decimal" | "choice" | "multi_choice" | "quote" | "finding";

/** Glaubwürdigkeit eines Befunds nach JBI; im Wert steht der Schlüssel. */
/** Die drei Einwilligungen in Nutzungszahlen (`usage.rs`), jede für sich. */
export interface UsageConsents {
  /** Lebenszeichen bei jedem Start. */
  ping: boolean;
  /** Zahlen jeder Sitzung, beim Schließen. */
  figures: boolean;
  /** Welche Funktionen benutzt werden, beim Schließen. */
  features: boolean;
}

/** Nutzungszahlen (`usage.rs`). */
export interface UsageState {
  /** Diese Version kann senden: Es gibt einen Dienst, und die Datenschutzerklärung ist vollständig. */
  offered: boolean;
  /** Schon gefragt, mit allen drei Teilen. */
  asked: boolean;
  consents: UsageConsents;
  /** Die Nummer der Installation; leer ohne Einwilligung. */
  installation: string;
  /** Die drei Nachrichten, wie sie jetzt gesendet würden, als JSON: beim Start, Sitzung bisher, Funktionen bisher. */
  messages: [string, string, string];
}

/** Ob den Nutzungsbedingungen zugestimmt werden muss (`terms.rs`). */
export interface TermsState {
  due: boolean;
  /** Einer früheren Fassung wurde zugestimmt; die Texte haben sich geändert. */
  change: boolean;
  version: string;
}

export type Credibility = "unequivocal" | "credible" | "unsupported";

/** Wert eines Feldes vom Typ Befund: Text, Belegzitat (Illustration), Seite, Glaubwürdigkeit. */
export interface FindingValue {
  finding: string;
  illustration?: string;
  page?: number;
  credibility?: Credibility;
}

export type FormValue = string | number | string[] | FindingValue | null;

export const CREDIBILITY_LABEL: Record<Credibility, string> = {
  unequivocal: t("eindeutig"),
  credible: t("glaubwürdig"),
  unsupported: t("nicht gestützt"),
};

/** Kürzel der Glaubwürdigkeit wie bei JBI. */
export const CREDIBILITY_CODE: Record<Credibility, string> = { unequivocal: "U", credible: "C", unsupported: "NS" };

export function isFinding(value: FormValue | undefined): value is FindingValue {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Stelle im Volltext, aus der ein Wert stammt. */
export interface ValueSource {
  page: number;
  highlight?: string | null;
}

export const FIELD_TYPE_LABEL: Record<FieldType, string> = {
  text: t("Text"),
  integer: t("Ganze Zahl"),
  decimal: t("Dezimalzahl"),
  choice: t("Auswahl"),
  multi_choice: t("Mehrfachauswahl"),
  quote: t("Zitat"),
  finding: t("Befund"),
};

export interface FormField {
  key: string;
  label: string;
  description: string;
  type: FieldType;
  required: boolean;
  group: string;
  analysis: string;
  options?: string[];
  /** Feld eines wiederholbaren Abschnitts (je Arm, Zeitpunkt, Endpunkt); das erste Feld ist die Bezeichnung. */
  repeat?: boolean;
  /** Urteil einer Domäne oder Gesamturteil (nur Auswahl); Werte von geringem zu hohem Risiko. */
  judgement?: "" | "domain" | "overall";
  /** Auswahlwerte eines Urteils ohne Einstufung (unklar, keine Angabe). */
  unrated?: string[];
  /** Bezeichnungsfeld eines wiederholbaren Abschnitts mit den Primärstudien je Review (Überschneidungsmatrix). */
  overlap?: boolean;
}

export interface FormVersion {
  version: number;
  name: string;
  fields: FormField[];
  change_note: string;
  published_at: string;
  confirmed: boolean;
  after_confirmation: boolean;
}

export interface Form {
  id: string;
  purpose: string;
  versions: FormVersion[];
  confirmed: boolean;
}

export interface FormStarter {
  /** Schlüssel eines mitgelieferten Instruments; fehlt bei Startformularen der Vorlage. */
  key?: string;
  purpose: string;
  name: string;
  /** Woher das Gerüst stammt; Signalfragen und Regeln stehen im Original unter `url`. */
  source?: string;
  url?: string;
  fields: FormField[];
}

export interface FormsView {
  forms: Form[];
  starters: FormStarter[];
  term: string;
}

export interface FormRef {
  id: string;
  purpose: string;
  name: string;
  version: number;
  fields: FormField[];
  confirmed: boolean;
}

export interface FormCell {
  field: string;
  status: "agreed" | "consensus" | "differs" | "empty" | "mine";
  value: FormValue;
  values: { actor_id: string; name: string; value: FormValue }[];
  /** Bezeichnung des Eintrags, bei Zellen eines wiederholbaren Abschnitts. */
  instance?: string;
  /** Bei wiederholbaren Feldern: eine Zelle je Eintrag. */
  instances?: FormCell[];
}

export type EntryStatus = "open" | "extracted" | "conflict" | "incomplete" | "done";
export type MineStatus = "open" | "draft" | "completed" | "todo" | "to_verify" | "locked" | "other";

export interface FormRow {
  record_id: string;
  title: string;
  authors: string;
  year: number | null;
  label: string;
  source_type: string;
  n_records: number;
  mine: MineStatus;
  /** Teilmenge der Quelle, wenn die Stufe geteilt ist. */
  subset: number | null;
  status: EntryStatus | null;
  n_completed: number | null;
  cells: FormCell[];
  /** Runde und Stufe der Zeile; nur in der Tabelle über alle Runden. */
  round: number | null;
  stage_id: string | null;
}

export interface FormStageView {
  stage: Stage;
  role: string;
  form: FormRef;
  rows: FormRow[];
  /** Ob die Zeilen aus allen Runden der Station stammen. */
  all_rounds: boolean;
  /** Runden der Station mit demselben Formular. */
  rounds: number[];
  mine_done: number;
  todo: number;
  counts: Record<EntryStatus, number> | null;
  /** Quellen, die so viele Personen fertig gemeldet haben, wie die Stufe verlangt; auch verblindet. */
  sources_ready: number;
  times: { source_type: string; n: number; seconds: number }[];
  members: Member[];
  source_types: SchemaElement[];
  terms: Record<string, string>;
}

export interface FormCompared {
  status: EntryStatus;
  cells: FormCell[];
  n_completed: number;
  extractors: string[];
  /** Bezeichnungen, die eine Person im selben Abschnitt doppelt vergeben hat. */
  duplicates: string[];
  /** Ähnlich benannte Einträge aus verschiedenen Händen: vermutlich derselbe Eintrag. */
  similar: { section: string; a: string; b: string; score: number }[];
}

export interface FormEntryView {
  stage: Stage;
  role: string;
  form: FormRef;
  record: RecordItem;
  companions: RecordItem[];
  fulltexts: string[];
  label: string;
  source_type: string;
  mode: "extract" | "verify" | "read";
  values: Record<string, FormValue>;
  /** Stelle im Volltext je Feld, wenn der Wert aus einer Markierung oder einem KI-Vorschlag stammt. */
  sources: Record<string, ValueSource>;
  /** Eigene Einträge je wiederholbarem Abschnitt (Schlüssel der Bezeichnung → Nummern); Werte unter `feld#n`. */
  instances: Record<string, number[]>;
  completed: { form_version: number; seconds: number | null; verify: boolean } | null;
  missing: string[];
  compared: FormCompared | null;
  /** Ob die Leitung KI-Vorschläge erlaubt, und der letzte eigene Vorschlag zu dieser Quelle. */
  ai: { allowed: boolean; suggestion: Extraction | null };
  position: number;
  total: number;
  previous: string | null;
  next: string | null;
  next_open: string | null;
  source_types: SchemaElement[];
  terms: Record<string, string>;
  /** Schlagwörter und Begriffe in Titel und Abstract, je Eintrag der Quelle. */
  hits: Record<string, TextHits>;
}

export interface Frequency {
  field: string;
  label: string;
  counts: { option: string; n: number }[];
  n_empty: number;
  n_open: number;
}

/** Wert eines Formularfeldes als Text. */
export function showValue(value: FormValue | undefined): string {
  if (value === null || value === undefined) return "";
  if (isFinding(value)) {
    let out = value.finding;
    if (value.illustration) out += ` „${value.illustration}“`;
    if (value.page) out += " " + t("(S. {page})", { page: value.page });
    if (value.credibility) out += ` [${CREDIBILITY_CODE[value.credibility]}]`;
    return out;
  }
  return Array.isArray(value) ? value.join("; ") : String(value);
}

export type ReportFileKind =
  | "diagram" | "excluded" | "included" | "sources" | "search" | "methods" | "table" | "deviations" | "checklist" | "groups"
  | "appraisal" | "appraisal_traffic" | "appraisal_domains" | "ai_evaluation" | "sensitivity" | "overlap" | "overlap_matrix" | "findings" | "meta_aggregation" | "timeline" | "retractions";

export interface Demo {
  key: string;
  title: string;
  description: string;
}

/** Ein Lernmodul, das die App anbietet (`learn.rs`). */
export interface LearnModule {
  key: string;
  title: string;
  minutes: number;
  summary: string;
  goals: string[];
  /** Wie man das Modul machen kann, etwa allein oder zu zweit. */
  variants: { key: string; title: string; description: string; /** Beginnt mit dem Paket der Leitung, nicht mit einem eigenen Review. */ joins?: boolean }[];
  template: string;
  /** Seite des Handbuchs zum Modul. */
  handbook: string;
}

/** Wo ein Schritt eines Lernmoduls geschieht. */
export interface LessonPlace {
  kind: "tab" | "stage" | "form" | "feedback";
  tab: string | null;
  stage_id: string | null;
}

export interface LessonStep {
  id: string;
  chapter: string;
  title: string;
  /** Was zu tun ist, Absatz für Absatz. */
  text: string[];
  why: string;
  done: boolean;
  place: LessonPlace;
  /** Seite des Handbuchs (deutscher Name, wie `LinkTarget` ihn erwartet). */
  handbook: string;
  /** Eintrag der Leitlinie, wenn es einen gibt. */
  guidance: string | null;
  /** In diesem Schritt antwortet der Übungspartner, wenn es einen gibt. */
  partner?: boolean;
}

/** Was der Übungspartner des Lernmoduls zu zweit getan hat. */
export interface PartnerAnswer {
  /** Die Rückmeldung im Übungsordner: ganzer Pfad und Dateiname. */
  file: string;
  name: string;
  votes: number;
  sources: number;
}

/** Das Lernmodul eines Übungsreviews mit dem Stand jedes Schritts. */
export interface LessonView {
  key: string;
  variant: string;
  title: string;
  /** Ordner mit den Übungsdateien auf diesem Rechner. */
  folder: string;
  handbook: string;
  chapters: { id: string; title: string; /** Vertiefung: gehört nicht zu dem, was das Modul verlangt. */ optional?: boolean }[];
  steps: LessonStep[];
  /** Der erste Schritt, der noch offen ist. */
  current: string | null;
  done: number;
  total: number;
  /** Alle Schritte außerhalb der Vertiefung sind getan. */
  complete: boolean;
  /** Ob die App die zweite Person spielt. */
  partner: boolean;
  /** Kriterien als Vorschlag für den Editor, solange noch keine veröffentlicht sind. */
  criteria_draft: Pick<Criteria, "items" | "guidance" | "include_keywords" | "exclude_keywords" | "change_note"> | null;
  /** Runden, zu denen es eine Rückmeldung gibt. */
  feedback: { stage_id: string; name: string; ready: boolean }[];
}

/** Eine eigene Stimme gegen die Referenz des Lernmoduls. */
export interface LessonFeedbackRow {
  record_id: string;
  title: string;
  mine: "include" | "exclude" | "maybe";
  reference: "include" | "exclude";
  agrees: boolean;
  /** Kürzel und Text des Ausschlusskriteriums der Referenz; leer bei einem Einschluss. */
  code: string;
  criterion: string;
  why: string;
}

export interface LessonFeedback {
  stage_id: string;
  stage: string;
  /** Erst wenn alle eigenen Stimmen abgegeben sind, gibt es Zeilen. */
  ready: boolean;
  agree: number;
  rows: LessonFeedbackRow[];
}

/** Feste Ziele von `link_open`: Handbuch (auch eine Seite daraus), Rechtstexte, Unterstützen. */
export type LinkTarget = "guide" | `guide:${string}` | "releases" | "privacy" | "terms" | "coffee" | "star";

/** Eine für eine Person verschlüsselte Austauschdatei: für wen sie ist und wie viele Ereignisse sie enthält. */
export interface SealedFile {
  actor_id: string;
  name: string;
  events: number;
}

/** Was die Suche nach Updates gefunden hat. */
export type UpdateFound =
  | {
      state: "newer";
      version: string;
      /** Was sich geändert hat (Markdown aus dem Changelog). */
      notes: string;
      date: string;
      /** Die App hat diese Version noch nicht von selbst gezeigt. */
      is_news: boolean;
      /** Diese Kopie kann die Version selbst laden und installieren. */
      can_install: boolean;
      /** Die Version schreibt Dateien, die ältere Versionen nicht mehr lesen. */
      changes_format: boolean;
    }
  | { state: "newest" };

/** Wie weit das Laden eines Updates ist. */
export interface UpdateProgress {
  done: number;
  total: number | null;
  is_fetched: boolean;
}

export const api = {
  identity: () => call<Person | null>("identity_get"),
  createIdentity: (name: string) => call<Person>("identity_create", { name }),
  /** Die eigene Identität, solange ihr Schlüssel noch nicht aus dem Schlüsselbund gelesen ist. */
  pendingIdentity: () => call<Person | null>("identity_pending"),
  /** Liest den Schlüssel; macOS fragt dabei gegebenenfalls nach dem Passwort. */
  unlockIdentity: () => call<Person>("identity_unlock"),
  exportIdentity: (path: string) => call<void>("identity_export", { path }),
  /** Sichert die Identität samt privatem Schlüssel, verschlüsselt mit dem Passwort. */
  backupIdentity: (path: string, password: string) => call<void>("identity_backup", { path, password }),
  /** Wem eine Sicherung gehört, ohne sie zu öffnen. */
  peekBackup: (path: string) => call<Person>("identity_backup_peek", { path }),
  /** Richtet die Identität aus einer Sicherung ein; nur auf einem Rechner ohne Identität. */
  restoreIdentity: (path: string, password: string) => call<Person>("identity_restore", { path, password }),
  /** Name aus einer Identitätsdatei, ohne sie einzulesen. */
  peekIdentity: (path: string) => call<Person>("identity_peek", { path }),

  reviews: () => call<ReviewListItem[]>("reviews_list"),
  templates: () => call<TemplateInfo[]>("templates_list"),
  /** Beispiel-Reviews, die die App anlegen kann. */
  demos: () => call<Demo[]>("demo_list"),
  /** Legt die gewählten Beispiele an und gibt die IDs der Reviews zurück. */
  createDemos: (keys: string[]) => call<string[]>("demo_create", { keys }),
  /** Die Lernmodule, die die App anbietet. */
  learnModules: () => call<LearnModule[]>("learn_list"),
  /** Beginnt ein Lernmodul: legt das Übungsreview und die Übungsdateien an und gibt die ID des Reviews zurück. */
  learnStart: (key: string, variant: string) => call<string>("learn_start", { key, variant }),
  /** Das Lernmodul eines Übungsreviews mit dem Stand jedes Schritts; nichts bei jedem anderen Review. */
  learnProgress: (reviewId: string) => call<LessonView | null>("learn_progress", { reviewId }),
  /** Die eigenen Stimmen einer Runde gegen die Referenz des Lernmoduls. */
  learnFeedback: (reviewId: string, stageId: string) => call<LessonFeedback>("learn_feedback", { reviewId, stageId }),
  /** Beendet das Lernmodul; Review und Übungsdateien bleiben. */
  learnEnd: (reviewId: string) => call<void>("learn_end", { reviewId }),
  /** Der Übungspartner liest das für ihn gespeicherte Paket und legt seine Rückmeldung in den Übungsordner. */
  learnPartnerAnswer: (reviewId: string, path: string) => call<PartnerAnswer>("learn_partner_answer", { reviewId, path }),
  /** Zeigt den Ordner mit den Übungsdateien im Dateimanager. */
  learnFolder: (reviewId: string) => call<void>("learn_folder", { reviewId }),
  /** Benennt das Review für alle um (nur Leitung). */
  renameReview: (reviewId: string, title: string) => call<void>("review_rename", { reviewId, title }),
  /** Legt die Review-Datei dieses Rechners in den Papierkorb. */
  deleteReview: (reviewId: string) => call<void>("review_delete", { reviewId }),
  createReview: (title: string, template: string | null) => call<ReviewListItem>("review_create", { title, template }),
  review: (reviewId: string) => call<ReviewDetail>("review_detail", { reviewId }),
  addMember: (reviewId: string, path: string, role: string) => call<string>("member_add", { reviewId, path, role }),
  setRole: (reviewId: string, actorId: string, role: string) =>
    call<void>("member_set_role", { reviewId, actorId, role }),
  publishCriteria: (reviewId: string, data: Record<string, unknown>) =>
    call<Criteria>("criteria_publish", { reviewId, data }),
  thesaurus: (reviewId: string) => call<ThesaurusView>("thesaurus_get", { reviewId }),
  changeThesaurus: (reviewId: string, data: ThesaurusChange) => call<ThesaurusView>("thesaurus_change", { reviewId, data }),
  /** Katalog der Standard-Thesauri, lokale Indizes und laufende Aufträge. */
  thesauri: () => call<ThesauriView>("thesauri_get"),
  downloadThesaurus: (key: string, languages: string[]) => call<void>("thesauri_download", { key, languages }),
  /** Liest eine Datei ein; `key` für einen Eintrag des Katalogs, sonst `null`. Gibt den Schlüssel des Index zurück. */
  loadThesaurusFile: (key: string | null, name: string, path: string, languages: string[]) =>
    call<string>("thesauri_load_file", { key, name, path, languages }),
  thesaurusProgress: (key: string) => call<VocabProgress | null>("thesauri_progress", { key }),
  cancelThesaurus: (key: string) => call<void>("thesauri_cancel", { key }),
  removeThesaurus: (key: string) => call<void>("thesauri_remove", { key }),
  searchThesaurus: (key: string, query: string, lang: string) => call<VocabFound[]>("thesauri_search", { key, query, lang }),
  thesaurusConcept: (key: string, id: string, lang: string) => call<VocabConcept>("thesauri_concept", { key, id, lang }),
  /** Übernimmt Begriffe ins Verzeichnis; ohne `apply` nur die Zahlen. */
  adoptConcepts: (reviewId: string, key: string, picks: VocabPick[], lang: string, note: string, apply: boolean) =>
    call<Adoption>("thesauri_adopt", { reviewId, key, picks, lang, note, apply }),
  /** Ein Begriff mit Synonymen (und Unterbegriffen) als ODER-Block für eine Suchzeile. */
  termQuery: (reviewId: string, termId: string, withNarrower: boolean) =>
    call<string>("thesaurus_or_block", { reviewId, termId, withNarrower }),
  /** Treffer in einzelnen Texten, etwa den Seiten eines Volltexts; mit Stufe gelten deren Kriterien. */
  findTerms: (reviewId: string, stageId: string | null, texts: string[], fullText: boolean) =>
    call<Hit[][]>("thesaurus_find", { reviewId, stageId, texts, fullText }),
  importRecords: (reviewId: string, path: string, from: ImportSource) =>
    call<ImportBatch>("records_import", { reviewId, path, from }),
  searches: (reviewId: string) => call<Search[]>("searches", { reviewId }),
  publishSearch: (reviewId: string, data: Record<string, unknown>) =>
    call<Search>("search_publish", { reviewId, data }),
  reviewSearch: (reviewId: string, searchId: string, version: number, reviewedOn: string, note: string, reviewer: string | null) =>
    call<void>("search_review", { reviewId, searchId, version, reviewedOn, note, reviewer }),
  duplicates: (reviewId: string) => call<DuplicateList>("duplicates_list", { reviewId }),
  resolveDuplicates: (reviewId: string, pairs: PairDecision[], bulk = false) =>
    call<number>("duplicates_resolve", { reviewId, pairs, bulk }),
  setDuplicateRules: (reviewId: string, rules: DuplicateRules) => call<boolean>("duplicates_rules_set", { reviewId, rules }),
  setExternalDuplicates: (reviewId: string, entry: string | null, tool: string, removed: number, note: string) =>
    call<string>("duplicates_external_set", { reviewId, entry, tool, removed, note }),
  verifyChain: (reviewId: string) => call<ChainReport>("chain_verify", { reviewId }),
  sources: (reviewId: string) => call<SourceList>("sources", { reviewId }),
  linkStudy: (reviewId: string, studyId: string | null, label: string, records: string[], primary: string) =>
    call<string>("study_link", { reviewId, studyId, label, records, primary }),
  dissolveStudy: (reviewId: string, studyId: string) => call<void>("study_dissolve", { reviewId, studyId }),
  setSourceType: (reviewId: string, records: string[], sourceType: string) =>
    call<number>("source_type_set", { reviewId, records, sourceType }),
  report: (reviewId: string, lang?: string) => call<Report>("report", { reviewId, lang }),
  metaAggregation: (reviewId: string) => call<MetaView | null>("meta_aggregation_get", { reviewId }),
  setMetaAggregation: (reviewId: string, meta: MetaAggregation) => call<MetaView>("meta_aggregation_set", { reviewId, meta }),
  registerProtocol: (reviewId: string, registeredOn: string, registry: string, identifier: string, note: string) =>
    call<Protocol>("protocol_register", { reviewId, registeredOn, registry, identifier, note }),
  /** Sprache des Kerns: Fehlermeldungen, Vorlagentexte, Bericht, Leitlinien. */
  setLanguage: (code: string) => call<void>("language_set", { code }),
  /** Zeigt im Finder die Datei eines Reviews, ohne Angabe den Ordner der Reviews. */
  revealStorage: (reviewId?: string) => call<void>("storage_reveal", { reviewId: reviewId ?? null }),
  exportReport: (reviewId: string, kind: ReportFileKind, path: string, lang?: string) =>
    call<void>("report_export", { reviewId, kind, path, lang }),
  exportReportPng: (path: string, data: string) => call<void>("report_export_png", { path, data }),
  publicationPreview: (reviewId: string) => call<PublicationPreview>("publication_preview", { reviewId }),
  /** Schreibt das Reproduktionspaket als Unterordner von `folder` und gibt dessen Pfad zurück. */
  exportPublication: (reviewId: string, folder: string, details: { license: string; description: string }, lang?: string) =>
    call<string>("publication_export", { reviewId, folder, details, lang }),
  guidelines: () => call<Guideline[]>("guidance_list"),
  registrationDraft: (reviewId: string, lang?: string) => call<RegistrationDraft>("registration_draft", { reviewId, lang }),
  answerRegistration: (reviewId: string, key: string, text: string, lang?: string) =>
    call<RegistrationDraft>("registration_answer", { reviewId, key, text, lang }),
  fetchOsfRegistration: (source: string) => call<OsfImport>("registration_osf_fetch", { source }),
  importRegistration: (reviewId: string, answers: Record<string, string>, replace: boolean, lang?: string) =>
    call<RegistrationDraft>("registration_import", { reviewId, answers, replace, lang }),
  exportRegistration: (reviewId: string, path: string, lang?: string) =>
    call<void>("registration_export", { reviewId, path, lang }),

  fulltexts: (reviewId: string) => call<FullTextOverview>("fulltext_overview", { reviewId }),
  setFulltextFolder: (reviewId: string, path: string | null) => call<void>("fulltext_folder_set", { reviewId, path }),
  fulltextSuggestions: (reviewId: string) => call<FileSuggestion[]>("fulltext_suggestions", { reviewId }),
  assignFulltexts: (reviewId: string, list: { record_id: string; path: string }[]) =>
    call<number>("fulltext_assign", { reviewId, list }),
  fulltextUnavailable: (reviewId: string, recordId: string, reason: string) =>
    call<void>("fulltext_unavailable", { reviewId, recordId, reason }),
  resetFulltext: (reviewId: string, recordId: string) => call<void>("fulltext_reset", { reviewId, recordId }),
  formCarrySources: (reviewId: string, stageId: string) => call<FormCarrySource[]>("form_carry_sources", { reviewId, stageId }),
  carryFormValues: (reviewId: string, stageId: string, fromStage: string, apply: boolean) =>
    call<FormCarry>("form_values_carry", { reviewId, stageId, fromStage, apply }),
  carrySources: (reviewId: string, stageId: string) => call<CarrySource[]>("votes_carry_sources", { reviewId, stageId }),
  carryVotes: (reviewId: string, stageId: string, fromStage: string, apply: boolean) =>
    call<VoteImport>("votes_carry", { reviewId, stageId, fromStage, apply }),
  importVotes: (reviewId: string, stageId: string, path: string, only: string | null, apply: boolean) =>
    call<VoteImport>("votes_import", { reviewId, stageId, path, only, apply }),
  importAiScreening: (reviewId: string, stageId: string, path: string, meta: AiScreeningMeta, apply: boolean) =>
    call<AiScreeningImport>("ai_screening_import", { reviewId, stageId, path, meta, apply }),
  restoreAiScreening: (reviewId: string, stageId: string, entry: string) =>
    call<void>("ai_screening_restore", { reviewId, stageId, entry }),
  withdrawAiScreening: (reviewId: string, stageId: string, entry: string) =>
    call<void>("ai_screening_withdraw", { reviewId, stageId, entry }),
  ranking: (reviewId: string, stageId: string) => call<RankingView>("ranking_get", { reviewId, stageId }),
  setRanking: (reviewId: string, stageId: string, method: "classic" | "semantic" | "prior" | "off", seed: number | null, model: string | null) =>
    call<RankingView>("ranking_set", { reviewId, stageId, method, seed, model }),
  /** Beendet die Sichtung vor dem letzten Eintrag (`stop`) oder nimmt das zurück; nur die Leitung. */
  stopScreening: (reviewId: string, stageId: string, stop: boolean, reason: string) =>
    call<RankingView>("ranking_stop", { reviewId, stageId, stop, reason }),
  /** Lässt die nächste Portion Einträge von der KI bewerten (Leitung); `skip` sind schon unlesbare. */
  rankingPrior: (reviewId: string, stageId: string, requestId: string, skip: string[]) =>
    call<{ done: number; total: number; failed: string[] }>("ranking_prior", { reviewId, stageId, requestId, skip }),
  /** Berechnet die nächste Portion Bedeutungsvektoren; rufen, bis `done` gleich `total` ist. */
  rankingEmbed: (reviewId: string, stageId: string) =>
    call<{ done: number; total: number }>("ranking_embed", { reviewId, stageId }),
  extendVerification: (reviewId: string, stageId: string, spec: ExtendSpec, apply: boolean) =>
    call<ExtensionPreview>("verification_extend", { reviewId, stageId, spec, apply }),
  withdrawExtension: (reviewId: string, stageId: string, extension: string) =>
    call<void>("verification_withdraw", { reviewId, stageId, extension }),
  changeStageRules: (reviewId: string, stageId: string, changes: RuleChanges, reason: string) =>
    call<Stage>("stage_rules_change", { reviewId, stageId, changes, reason }),
  rules: (reviewId: string) => call<RulesView>("rules_get", { reviewId }),
  setup: (reviewId: string) => call<SetupView>("setup_get", { reviewId }),
  adjustStations: (reviewId: string, changes: StationChange[], changeNote: string) =>
    call<number>("stations_adjust", { reviewId, changes, changeNote }),
  planSubsets: (reviewId: string, station: string, plan: SubsetPlan | null, changeNote: string) =>
    call<number>("subsets_plan", { reviewId, station, plan, changeNote }),
  setRules: (reviewId: string, defaults: Rules, stations: Record<string, RuleOverrides>, agreements: Record<string, AgreementGate>, changeNote: string) =>
    call<number>("rules_set", { reviewId, defaults, stations, agreements, changeNote }),
  matchRecords: (reviewId: string, path: string) => call<RecordMatch>("records_match", { reviewId, path }),
  verifyFulltexts: (reviewId: string) => call<FileProblem[]>("fulltext_verify", { reviewId }),
  readFulltextLinks: (reviewId: string, path: string) => call<LinksRead>("fulltext_links_read", { reviewId, path }),
  fulltextLinkSuggestions: (reviewId: string, base: string | null) =>
    call<LinkSuggestions>("fulltext_link_suggestions", { reviewId, base }),
  forgetFulltextLinks: (reviewId: string) => call<void>("fulltext_links_forget", { reviewId }),
  /** Kopiert gefundene Dateien in den verknüpften Ordner und ordnet sie zu; ohne Einträge alle. */
  copyFulltextLinks: (reviewId: string, recordIds: string[], base: string | null) =>
    call<LinksCopied>("fulltext_links_copy", { reviewId, recordIds, base }),
  linkLibrary: (reviewId: string, path: string) => call<LibraryStatus>("library_link", { reviewId, path }),
  refreshLibrary: (reviewId: string) => call<LibraryStatus>("library_refresh", { reviewId }),
  unlinkLibrary: (reviewId: string) => call<void>("library_unlink", { reviewId }),
  importLibrary: (reviewId: string, from: ImportSource) => call<ImportBatch>("library_import", { reviewId, from }),
  /** Übernimmt die Einträge der verknüpften Zotero-Bibliothek oder Collection. */
  importZotero: (reviewId: string, from: ImportSource) => call<ImportBatch>("zotero_import", { reviewId, from }),
  addRecord: (reviewId: string, entry: ManualRecord, from: ImportSource) => call<ImportBatch>("record_add", { reviewId, entry, from }),
  /** Ordnet Dateien zu, die in der für das Team verknüpften Bibliothek liegen bleiben. */
  assignFromLibrary: (reviewId: string, list: { record_id: string; path: string }[]) =>
    call<number>("fulltext_assign_library", { reviewId, list }),
  fulltextFilesPreview: (reviewId: string) => call<FilesPreview>("fulltext_files_preview", { reviewId }),
  exportFulltextFiles: (reviewId: string, spec: FilesSpec, path: string) =>
    call<FilesWritten>("fulltext_files_export", { reviewId, spec, path }),
  importFulltextFiles: (path: string) => call<FilesReceived>("fulltext_files_import", { path }),
  removeReceivedFulltexts: (reviewId: string) => call<void>("fulltext_received_remove", { reviewId }),
  /** Inhalt der PDF für die Vorschau; der Kern hat Pfad und Prüfsumme geprüft. */
  readFulltext: (reviewId: string, recordId: string) => call<ArrayBuffer>("fulltext_read", { reviewId, recordId }),
  openFulltext: (reviewId: string, recordId: string) => call<void>("fulltext_open_external", { reviewId, recordId }),
  highlights: (reviewId: string, recordId: string) => call<Highlight[]>("highlights", { reviewId, recordId }),
  addHighlight: (reviewId: string, stageId: string, recordId: string, highlight: NewHighlight) =>
    call<Highlight>("highlight_add", { reviewId, stageId, recordId, highlight }),
  updateHighlight: (reviewId: string, stageId: string, recordId: string, highlightId: string, color: string, note: string) =>
    call<Highlight>("highlight_update", { reviewId, stageId, recordId, highlightId, color, note }),
  removeHighlight: (reviewId: string, stageId: string, recordId: string, highlightId: string) =>
    call<void>("highlight_remove", { reviewId, stageId, recordId, highlightId }),
  zoteroLibraries: () => call<ZoteroLibrary[]>("zotero_libraries"),
  linkZotero: (reviewId: string, link: ZoteroLink) => call<void>("zotero_link", { reviewId, link }),
  zoteroSuggestions: (reviewId: string) => call<ZoteroSuggestion[]>("zotero_suggestions", { reviewId }),
  confirmZotero: (reviewId: string, list: { record_id: string; item_key: string; attachment_key: string | null }[]) =>
    call<ZoteroConfirmed>("zotero_confirm", { reviewId, list }),

  openStage: (reviewId: string, params: StageParams) => call<Stage>("stage_open", { reviewId, params }),
  stage: (reviewId: string, stageId: string) => call<StageDetail>("stage_detail", { reviewId, stageId }),
  next: (reviewId: string, stageId: string, sort: ListOrder = "position") =>
    call<{ record: RecordItem | null; progress: Progress }>("stage_next", { reviewId, stageId, sort }),
  subsets: (reviewId: string, stageId: string) => call<Subsets>("subsets_get", { reviewId, stageId }),
  /** Teilt die Stufe in `n` Teile; `n` gleich 0 hebt die Aufteilung auf. */
  subsetsDefine: (reviewId: string, stageId: string, rule: SubsetRule, n: number, seed: number | null) =>
    call<Subsets>("subsets_define", { reviewId, stageId, rule, n, seed }),
  subsetsAssign: (reviewId: string, stageId: string, assignments: { subset: number; actors: string[] }[]) =>
    call<Subsets>("subsets_assign", { reviewId, stageId, assignments }),
  subsetsDistribute: (reviewId: string, stageId: string, actors: string[]) =>
    call<Subsets>("subsets_distribute", { reviewId, stageId, actors }),
  subsetClaim: (reviewId: string, stageId: string, subset: number, claimed: boolean) =>
    call<Subsets>("subset_claim", { reviewId, stageId, subset, claimed }),
  records: (reviewId: string, stageId: string, filter: RecordFilter) =>
    call<RecordList>("stage_records", { reviewId, stageId, filter }),
  record: (reviewId: string, stageId: string, recordId: string) =>
    call<RecordDetail>("stage_record", { reviewId, stageId, recordId }),
  vote: (
    reviewId: string,
    stageId: string,
    recordId: string,
    decision: string,
    primaryReason: string | null,
    reasons: string[],
    note: string,
  ) => call<void>("vote_cast", { reviewId, stageId, recordId, decision, primaryReason, reasons, note }),
  flag: (reviewId: string, stageId: string, recordId: string, note: string) =>
    call<void>("record_flag", { reviewId, stageId, recordId, note }),
  /** `requestId` ist eine frei gewählte Kennung, mit der sich die Anfrage abbrechen lässt (`aiCancel`). */
  aiSuggest: (reviewId: string, stageId: string, recordId: string, requestId: string) =>
    call<AiSuggestion>("ai_suggest", { reviewId, stageId, recordId, requestId }),
  /** Verwirft die Antwort einer laufenden Anfrage: Sie wird nicht im Log vermerkt. */
  aiCancel: (requestId: string) => call<void>("ai_cancel", { requestId }),
  /** Erwartete Dauer aus den bisherigen Anfragen dieses Reviews auf diesem Rechner. */
  aiExpected: (reviewId: string, kind: "screening" | "extraction") => call<AiExpected | null>("ai_expected", { reviewId, kind }),
  aiResolve: (reviewId: string, stageId: string, recordId: string, suggestion: string, outcome: "accepted" | "declined") =>
    call<void>("ai_resolve", { reviewId, stageId, recordId, suggestion, outcome }),
  /** Holt einen Vorschlag für die Felder des Formulars; `pages` ist der Text des Volltexts je Seite. */
  aiExtract: (reviewId: string, stageId: string, recordId: string, fulltextId: string, pages: string[], requestId: string) =>
    call<Extraction>("ai_extract", { reviewId, stageId, recordId, fulltextId, pages, requestId }),
  /** Trägt die gewählten Werte ein; eine leere Liste verwirft den Vorschlag. Gibt die Zahl der geänderten Werte zurück. */
  aiExtractApply: (reviewId: string, stageId: string, recordId: string, suggestion: string, accepted: string[]) =>
    call<number>("ai_extract_apply", { reviewId, stageId, recordId, suggestion, accepted }),
  aiPolicySet: (reviewId: string, allowed: boolean) => call<void>("ai_policy_set", { reviewId, allowed }),
  aiTest: () => call<string>("ai_test"),
  aiDefaultPrompt: (kind: "screening" | "extraction" = "screening") => call<string>("ai_default_prompt", { kind }),
  aiKeyStatus: () => call<boolean>("ai_key_status"),
  aiKeySet: (key: string) => call<void>("ai_key_set", { key }),
  aiKeyClear: () => call<void>("ai_key_clear"),
  consensus: (reviewId: string, stageId: string, recordId: string, decision: string, primaryReason: string | null, lead = false, note = "") =>
    call<void>("consensus_record", { reviewId, stageId, recordId, decision, primaryReason, lead, note }),
  unblind: (reviewId: string, stageId: string) => call<void>("stage_unblind", { reviewId, stageId }),
  close: (reviewId: string, stageId: string) => call<Snapshot>("stage_close", { reviewId, stageId }),
  gate: (reviewId: string, stageId: string) => call<GateResult | null>("stage_gate", { reviewId, stageId }),
  overrideGate: (reviewId: string, station: string, reason: string) =>
    call<void>("gate_override", { reviewId, station, reason }),
  conflicts: (reviewId: string, stageId: string) => call<Conflict[]>("stage_conflicts", { reviewId, stageId }),
  /** Ausschlüsse mit verschiedenen Hauptgründen; halten das Schließen nicht auf. */
  reasonDifferences: (reviewId: string, stageId: string) => call<Conflict[]>("stage_reason_differences", { reviewId, stageId }),
  summary: (reviewId: string, stageId: string) => call<Summary>("stage_summary", { reviewId, stageId }),
  exportStage: (reviewId: string, stageId: string, format: "csv" | "json", path: string) =>
    call<void>("stage_export", { reviewId, stageId, format, path }),

  forms: (reviewId: string) => call<FormsView>("forms", { reviewId }),
  publishForm: (reviewId: string, data: Record<string, unknown>) => call<Form>("form_publish", { reviewId, data }),
  confirmForm: (reviewId: string, formId: string) => call<void>("form_confirm", { reviewId, formId }),
  formStage: (reviewId: string, stageId: string, rounds = false) =>
    call<FormStageView>("form_stage", { reviewId, stageId, rounds }),
  formEntry: (reviewId: string, stageId: string, recordId: string) =>
    call<FormEntryView>("form_entry", { reviewId, stageId, recordId }),
  formValue: (
    reviewId: string,
    stageId: string,
    recordId: string,
    field: string,
    value: FormValue,
    source: ValueSource | null = null,
    groupIndex = 0,
  ) => call<boolean>("form_value", { reviewId, stageId, recordId, field, value, source, groupIndex }),
  removeInstance: (reviewId: string, stageId: string, recordId: string, section: string, groupIndex: number) =>
    call<number>("form_instance_remove", { reviewId, stageId, recordId, section, groupIndex }),
  completeEntry: (reviewId: string, stageId: string, recordId: string, seconds: number | null) =>
    call<void>("form_complete", { reviewId, stageId, recordId, seconds }),
  formConsensus: (
    reviewId: string,
    stageId: string,
    recordId: string,
    field: string,
    value: FormValue,
    note: string,
    instance: string | null = null,
  ) => call<void>("form_consensus", { reviewId, stageId, recordId, field, value, note, instance }),
  formFrequencies: (reviewId: string, stageId: string, rounds = false) =>
    call<Frequency[]>("form_frequencies", { reviewId, stageId, rounds }),
  exportForm: (
    reviewId: string,
    stageId: string,
    kind: "table" | "frequencies" | "json" | "long",
    path: string,
    rounds = false,
  ) => call<void>("form_export", { reviewId, stageId, kind, path, rounds }),

  exportPackage: (reviewId: string, actorId: string, path: string) =>
    call<void>("package_export", { reviewId, actorId, path }),
  /** Speichert die eigene Rückmeldung, je Person mit Leitungsrolle eine nur für sie lesbare Datei. */
  exportReturn: (reviewId: string, path: string) => call<SealedFile[]>("return_export", { reviewId, path }),
  importBundle: (path: string) => call<BundleImported>("bundle_import", { path }),
  /** Zeitstempel des Reviews; holt dabei einen fälligen nach, wenn ein Dienst eingetragen ist. */
  timestamps: (reviewId: string) => call<TimestampsStatus>("timestamps_get", { reviewId }),
  timestampNow: (reviewId: string) => call<TimestampsStatus>("timestamp_now", { reviewId }),
  exportTimestamp: (reviewId: string, id: string, path: string) => call<void>("timestamp_export", { reviewId, id, path }),
  retractions: (reviewId: string) => call<RetractionsView>("retractions_get", { reviewId }),
  /** Gleicht die DOIs mit Crossref ab und hält das Ergebnis fest. */
  /** `requestId` wie bei den KI-Anfragen: `aiCancel` mit derselben Kennung hält die Prüfung an. */
  checkRetractions: (reviewId: string, scope: "included" | "all", requestId?: string) => call<RetractionsView>("retractions_check", { reviewId, scope, requestId: requestId ?? null }),
  reviewRetraction: (reviewId: string, recordId: string, noticeDoi: string, decision: string, note: string) =>
    call<void>("retraction_review", { reviewId, recordId, noticeDoi, decision, note }),
  sharedStatus: (reviewId: string) => call<SharedStatus>("shared_status", { reviewId }),
  acknowledgeSharedNotes: (reviewId: string) => call<void>("shared_notes_ack", { reviewId }),
  setSharedFolder: (reviewId: string, path: string | null) => call<void>("shared_folder_set", { reviewId, path }),
  /** Liest Neues aus dem gemeinsamen Ordner ein und legt den eigenen Stand dort ab. */
  sharedSync: (reviewId: string) => call<SyncReport>("shared_sync", { reviewId }),
  openUrl: (url: string) => call<void>("open_url", { url }),
  /** Öffnet ein festes Ziel im Browser; die Adressen stehen in Rust. */
  openLink: (which: LinkTarget) => call<void>("link_open", { which }),
  appVersion: () => call<string>("app_version"),
  /** Ob diese Version nach Updates sucht (die Dev-App nicht). */
  updateAsks: () => call<boolean>("update_asks"),
  /** Die Prüfung beim Start; `null`, wenn sie ausgeschaltet ist, scheitert oder die Version übersprungen wurde. */
  updateAtStart: () => call<UpdateFound | null>("update_at_start"),
  updateCheck: () => call<UpdateFound>("update_check"),
  updateSkip: (version: string) => call<void>("update_skip", { version }),
  /** Lädt und installiert die gefundene Version und startet die App neu. */
  updateInstall: () => call<void>("update_install"),
  /** Zählt diesen Start und sagt, ob die App um Unterstützung bitten darf. Einmal je Start. */
  supportDue: () => call<boolean>("support_due"),
  supportAnswered: (answer: "coffee" | "feedback" | "star" | "later") => call<void>("support_answered", { answer }),
  /** Ob diese Version Nutzungszahlen senden kann, ob gefragt wurde, die Einwilligungen und was gesendet würde. */
  usageGet: () => call<UsageState>("usage_get"),
  /** Die letzten Minuten des technischen Protokolls, zum Anhängen an eine Fehlermeldung. */
  diagnosticsRecent: (minutes: number) => call<string>("diagnostics_recent", { minutes }),
  diagnosticsClear: () => call<void>("diagnostics_clear"),
  /** Schreibt die letzten Minuten in eine gewählte Datei. */
  diagnosticsSave: (path: string, minutes: number) => call<void>("diagnostics_save", { path, minutes }),
  /** Die drei Einwilligungen; ein neues Ja zum Lebenszeichen sendet gleich für diesen Start. */
  usageDecide: (consents: UsageConsents) => call<UsageState>("usage_decide", { consents }),
  /** Meldet einen gezeigten Bereich oder eine Ansicht (`tab:…`, `look:…`); gezählt nur, was auf der Liste steht. */
  usageSeen: (name: string) => call<void>("usage_seen", { name }),
  /** Ob den Nutzungsbedingungen (wieder) zugestimmt werden muss. */
  termsGet: () => call<TermsState>("terms_get"),
  /** Nutzungsbedingungen und Datenschutzerklärung als Markdown, in der Sprache der Oberfläche. */
  termsText: (lang: string) => call<[string, string]>("terms_text", { lang }),
  termsAgree: () => call<TermsState>("terms_agree"),
  /** Beendet die App (wer den Bedingungen nicht zustimmt). */
  appQuit: () => call<void>("app_quit"),
  /** Öffnet die Rückmeldung als Entwurf im Mailprogramm oder als Issue-Formular im Browser; gesendet wird dort. */
  openFeedback: (channel: "email" | "github", kind: "bug" | "feature", title: string, body: string) =>
    call<void>("feedback_open", { channel, kind, title, body }),
};

/** Tabellen und Listen aus anderen Programmen: Stichproben, Entscheidungen, KI-Läufe. */
export const TABLE_FILTER = [{ name: t("Tabelle oder Liste"), extensions: ["csv", "tsv", "txt"] }];

export const BUNDLE_FILTER = [{ name: t("Paket oder Rückmeldung"), extensions: ["ortpkg", "ortvotes", "ortx"] }];

/** Dateiname ohne Zeichen, die macOS oder andere Systeme stören. */
export function safeFileName(text: string): string {
  return text.replace(/[\\/:*?"<>|]+/g, "-").replace(/\s+/g, " ").trim().slice(0, 80) || "review";
}

export function importSummary(result: BundleImported): string {
  const r = result.report;
  // „Ereignisse“ sind Einträge im Log, „Einträge“ die Literatur des Reviews.
  const parts = [tn("{n} neues Ereignis", "{n} neue Ereignisse", r.accepted)];
  if (r.already_known) parts.push(t("{n} schon vorhanden", { n: r.already_known }));
  if (r.records_added) parts.push(tn("{n} neuer Eintrag", "{n} neue Einträge", r.records_added));
  if (r.rejected.length) parts.push(t("{n} abgewiesen", { n: r.rejected.length }));
  if (r.skipped) parts.push(t("{n} nicht übernommen", { n: r.skipped }));
  const details = parts.join(", ");
  const summary = result.created
    ? t("Review angelegt: {title} ({details}).", { title: result.title, details })
    : t("Eingelesen: {title} ({details}).", { title: result.title, details });
  // Eigene Arbeit, die die Leitung nach dem Schließen nicht mehr annehmen kann, soll niemand übersehen.
  const late = (r.late ?? []).map((l) => tn("In „{stage}“ kam deine Arbeit an {n} Eintrag erst nach dem Schließen der Stufe an und zählt nicht.", "In „{stage}“ kam deine Arbeit an {n} Einträgen erst nach dem Schließen der Stufe an und zählt nicht.", l.n_records, { stage: l.stage }));
  const lesson = result.lesson ? [t("Das ist das Übungsreview des Lernmoduls zu zweit: Die Schritte stehen rechts neben dem Review.")] : [];
  return [summary, ...late, ...lesson].join(" ");
}
