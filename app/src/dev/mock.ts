// Nur für die Vorschau im Browser während der Entwicklung (`npm run dev`, dann http://127.0.0.1:5173).
// Ersetzt die Rust-Befehle durch Beispieldaten, damit sich die Gestaltung ohne App ansehen lässt.
// Wird in der App und im Release-Build nie geladen. Mit `?neu` startet die Vorschau beim Erststart.

import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
// Die echten Rechtstexte, wie die App sie mitbringt (`terms.rs`).
import PRIVACY_DE from "../../../docs/DATENSCHUTZ.md?raw";
import PRIVACY_EN from "../../../docs/PRIVACY.md?raw";
import TERMS_DE from "../../../docs/NUTZUNGSBEDINGUNGEN.md?raw";
import TERMS_EN from "../../../docs/TERMS.md?raw";

import { core } from "./core";
import { formStage, mockForms } from "./mockForms";
import { mockGuidance } from "./mockGuidance";
import { mockReport } from "./mockReport";
import type { FindingRow, MetaAggregation, MetaView } from "../api";

// Meta-Aggregation: zwölf Befunde aus drei Studien, Kategorien und Synthesen wie im Kern verknüpft.
const mockFindings: FindingRow[] = Array.from({ length: 12 }, (_, i) => ({
  record_id: `rec-${i % 3}`, source: ["Meyer 2019", "Okafor 2021", "Lindqvist 2022"][i % 3], authors: "", year: 2019 + (i % 3), title: "",
  entry: `Befund ${i + 1}`, field: "Befunde",
  finding: ["Tagesstruktur gibt Halt", "Verlust sozialer Kontakte", "Angst vor Kontrollverlust", "Rituale stiften Sicherheit"][i % 4],
  illustration: "„…“", page: 3 + i, credibility: i === 11 ? "unsupported" : i % 2 ? "credible" : "unequivocal", reference: `rec-${i % 3}/finding/befund ${i + 1}`,
}));
let mockMeta: MetaAggregation = { categories: [], syntheses: [] };
function metaView(): MetaView {
  const count = (rows: FindingRow[]) => ({
    by_level: [0, 1, 2].map((k) => rows.filter((r) => r.credibility === ["unequivocal", "credible", "unsupported"][k]).length) as [number, number, number],
    unrated: rows.filter((r) => !r.credibility).length,
  });
  const categories = mockMeta.categories.map((c) => {
    const findings = mockFindings.filter((f) => c.findings.includes(f.reference));
    return { id: c.id, label: c.label, findings, credibility: count(findings) };
  });
  const placed = new Set(mockMeta.categories.flatMap((c) => c.findings));
  return {
    categories,
    syntheses: mockMeta.syntheses.map((s) => {
      const rows = categories.filter((c) => s.categories.includes(c.id)).flatMap((c) => c.findings);
      return { ...s, n_findings: rows.length, credibility: count(rows) };
    }),
    unassigned: mockFindings.filter((f) => !placed.has(f.reference)),
    missing: [],
    editable: true,
  };
}
import { mockArchived, mockColor, mockSettings, readMockSettings } from "./mockSettings";

// Protokoll, Abweichungen und Checkliste des Berichts
const mockProtocol: { registration: Record<string, unknown> | null; deviations: Record<string, string>[] } = {
  registration: {
    registered_on: "2026-09-14", registry: "OSF", identifier: "osf.io/k7m2x", note: "",
    recorded_at: "2026-10-02T09:12:00Z", corrected: false,
  },
  deviations: [
    { kind: "criteria", at: "2026-11-05T10:00:00Z", title: "Kriterien geändert (Version 2)", note: "Nach dem Pilot: Altersgrenze genauer gefasst" },
    { kind: "gate", at: "2026-11-09T14:30:00Z", title: "„Zitationssuche“ ohne erfülltes Gate freigegeben", note: "Zitationssuche folgt nach dem Volltext-Screening" },
    { kind: "form", at: "2026-11-17T08:45:00Z", title: "Formular „Charting-Formular“ nach der Bestätigung geändert (Version 2)", note: "Feld „Art der Intervention“ fehlte im Pilot" },
  ],
};

const CHECKLIST: [string, string, string, string][] = [
  ["Titel", "Bericht als Scoping Review kennzeichnen", "manual", "Schreibt ihr selbst."],
  ["Zusammenfassung", "Strukturierte Zusammenfassung", "manual", "Schreibt ihr selbst."],
  ["Einleitung", "Begründung des Reviews", "manual", "Schreibt ihr selbst."],
  ["Einleitung", "Ziele und Fragestellung", "manual", "Schreibt ihr selbst. Die Elemente der Fragestellung stehen in den Kriterien."],
  ["Methoden", "Protokoll und Registrierung", "ready", "Registrierung und Abweichungen stehen im Bericht unter „Protokoll“."],
  ["Methoden", "Einschlusskriterien", "ready", "Reiter „Kriterien“, Version 2."],
  ["Methoden", "Informationsquellen mit Tag der letzten Suche", "ready", "Suchanhang: Quellen und Tag der Suche."],
  ["Methoden", "Vollständige Suchstrategie mindestens einer Quelle", "ready", "Suchanhang: Suchstring, Grenzen und Treffer je Quelle."],
  ["Methoden", "Auswahl der Quellen", "ready", "Methodentext, Abschnitte zur Auswahl."],
  ["Methoden", "Ablauf des Chartings", "ready", "Methodentext, Abschnitt „Charting“."],
  ["Methoden", "Erhobene Angaben", "ready", "Die Felder des Formulars stehen im Methodentext."],
  ["Methoden", "Kritische Bewertung der Quellen, falls gemacht", "optional", "In dieser Vorlage nicht vorgesehen. Wer bewertet, beschreibt Vorgehen und Ergebnis im Text."],
  ["Methoden", "Vorgehen bei der Zusammenfassung der Ergebnisse", "ready", "Die Auswertung je Feld steht im Formular und im Methodentext."],
  ["Ergebnisse", "Auswahl der Quellen mit Zahlen und Flussdiagramm", "ready", "Flussdiagramm und ausgeschlossene Volltexte mit Grund."],
  ["Ergebnisse", "Merkmale der Quellen", "open", "Entsteht, sobald Quellen extrahiert und abgeglichen sind."],
  ["Ergebnisse", "Kritische Bewertung innerhalb der Quellen, falls gemacht", "optional", "In dieser Vorlage nicht vorgesehen. Wer bewertet, beschreibt Vorgehen und Ergebnis im Text."],
  ["Ergebnisse", "Ergebnisse je Quelle", "open", "Entsteht, sobald Quellen extrahiert und abgeglichen sind."],
  ["Ergebnisse", "Zusammenfassung der Ergebnisse", "manual", "Schreibt ihr selbst."],
  ["Diskussion", "Zusammenfassung der Evidenz", "manual", "Schreibt ihr selbst."],
  ["Diskussion", "Limitationen", "ready", "Methodentext, Abschnitt „Abweichungen und Limitationen“. Das betrifft das Vorgehen; die Grenzen der Evidenz schreibt ihr selbst."],
  ["Diskussion", "Schlussfolgerungen", "manual", "Schreibt ihr selbst."],
  ["Finanzierung", "Finanzierung des Reviews und der Quellen", "manual", "Schreibt ihr selbst."],
];

/** Was der Bericht seit Teil 2 zusätzlich trägt; der freie Ablauf hat keine Checkliste. */
function reportExtras(jbi: boolean) {
  return {
    protocol: jbi ? mockProtocol : { registration: null, deviations: [] },
    checklist: jbi
      ? { name: "PRISMA-ScR", items: CHECKLIST.map(([section, topic, status, material], i) => ({ number: i + 1, section, topic, status, material })) }
      : null,
    table: jbi ? { n_sources: 3, n_charted: 2, n_fields: 6, n_sections: 1 } : { n_sources: 0, n_charted: 0, n_fields: 0, n_sections: 0 },
    appraisal_svg: null,
    appraisal_domains_svg: null,
    // Vorschau: Überschneidung dreier Reviews und einige Befunde, damit beide Gruppen sichtbar sind.
    overlap: {
      reviews: ["Meier 2021", "Ahmed 2022", "Liu 2023"],
      review_ids: ["a", "b", "c"],
      studies: ["Berg 2015", "Costa 2017", "Diaz 2019", "Evans 2020"],
      matrix: [[true, true, false], [true, false, true], [false, true, true], [true, false, false]],
      n_mentions: 7,
      cca: 0.375,
      pairs: [
        { a: 0, b: 1, shared: 1, union: 4, cca: 0.25 },
        { a: 0, b: 2, shared: 1, union: 4, cca: 0.25 },
        { a: 1, b: 2, shared: 1, union: 3, cca: 1 / 3 },
      ],
    },
    overlap_svg: null,
    findings: { n_sources: 3, n_findings: 12, by_level: [5, 6, 1], unrated: 0 },
    sensitivity: [{
      station: "title_abstract", label: "Titel/Abstract", rules: ["unanimous"], n_decided: 412, n_compared: 412, n_included: 96,
      conflicts: { n: 58, to_include: 31, to_exclude: 27, by_rule: 0, discussion: 49, third_person: 9, lead: 0, overruled: 0 },
      scenarios: [
        { key: "liberal", label: "Liberale Regel (ein Einschluss genügt)", n_include: 123, n_exclude: 289, to_include: 27, to_exclude: 0, lost: 0 },
        { key: "strict", label: "Alle müssen einschließen (jeder Konflikt ein Ausschluss)", n_include: 65, n_exclude: 347, to_include: 0, to_exclude: 31, lost: 6 },
        { key: "first", label: "Nur die erste Stimme", n_include: 94, n_exclude: 318, to_include: 12, to_exclude: 14, lost: 3 },
        { key: "second", label: "Nur die zweite Stimme", n_include: 99, n_exclude: 313, to_include: 15, to_exclude: 12, lost: 2 },
      ],
    }],
    ai_evaluation: {
      screening: [{
        station: "title_abstract", label: "Titel/Abstract", model: "llama3", n_suggestions: 42, n_open: 4, n_unrated: 2,
        true_include: 8, false_include: 6, true_exclude: 20, false_exclude: 2,
        sensitivity: { k: 8, n: 10, value: 0.8, low: 0.49, high: 0.943 },
        specificity: { k: 20, n: 26, value: 0.769, low: 0.579, high: 0.89 },
        false_exclusions: { k: 2, n: 22, value: 0.091, low: 0.025, high: 0.278 },
        kappa: { value: 0.55, ci_low: 0.27, ci_high: 0.8, n_items: 36, n_boot: 1000, seed: 20240101 },
        pabak: { value: 0.56, ci_low: 0.28, ci_high: 0.83, n_items: 36, n_boot: 1000, seed: 20240101 },
      }],
      extraction: [{
        station: "charting", label: "Charting", model: "gpt", n_suggestions: 5,
        fields: [
          { key: "country", label: "Land", proposed: 5, accepted: 4, changed: 1 },
          { key: "design", label: "Studiendesign", proposed: 5, accepted: 3, changed: 0 },
        ],
      }],
    },
  };
}


const me = { actor_id: "a1b2c3d4-0000-4000-8000-000000000001", name: "Dorian Zwanzig", public_key: "x" };
const criterion = (code: string, kind: string, element: string, text: string, note = "") => ({ code, kind, element, text, note });
const criteria = {
  version: 2,
  previous_version: 1,
  items: [
    criterion("I1", "include", "population", "Menschen mit Migräne, alle Altersgruppen"),
    criterion("I2", "include", "concept", "Digitale Intervention, z. B. App oder Telemedizin", "Auch Wearables, wenn sie Rückmeldung geben"),
    criterion("I3", "include", "source_type", "Originalstudie, auch qualitativ"),
    criterion("E1", "exclude", "population", "Falsche Population", "Andere Kopfschmerzarten ohne eigene Auswertung für Migräne"),
    criterion("E2", "exclude", "concept", "Keine digitale Intervention"),
    criterion("E3", "exclude", "source_type", "Kein Originalbeitrag", "Editorials, Kommentare, Übersichtsarbeiten"),
    criterion("E4", "exclude", "source_type", "Protokoll ohne Daten"),
  ],
  guidance: "Im Zweifel bei Titel und Abstract einschließen; entschieden wird am Volltext.\nGemischte Stichproben zählen, wenn Migräne getrennt ausgewertet ist.",
  include_keywords: ["migraine", "smartphone", "app", "telemedicine"],
  exclude_keywords: ["editorial", "protocol", "tension-type"],
  change_note: "Qualitative Studien ausdrücklich eingeschlossen",
};
// Begriffsverzeichnis: Migräne liegt unter Kopfschmerz; „smartphone“ nennt die App, Telemedizin ist neutral.
const concept = (id: string, name: string, synonyms: string[], broader: string[], definition: string, source: Record<string, string> | null = null) =>
  ({ id, name, synonyms, broader, narrower: [] as string[], definition, source, changed_at: "2026-12-01T10:00:00Z" });
let concepts = [
  concept("t1", "Kopfschmerz", ["headache", "cephalalgia"], [], "Jeder primäre oder sekundäre Kopfschmerz."),
  concept("t2", "Migräne", ["migraine", "migraine disorders"], ["t1"], "Primärer Kopfschmerz nach ICHD-3, mit oder ohne Aura.", { vocabulary: "mesh", id: "D008881", edition: "2026", uri: "" }),
  concept("t3", "Smartphone-App", ["smartphone", "mobile app*", "app"], [], "Anwendung auf einem Mobiltelefon, die Nutzende selbst bedienen."),
  concept("t4", "Telemedizin", ["telemedicine", "telehealth"], [], ""),
];
function linkConcepts() {
  for (const c of concepts) c.narrower = concepts.filter((o) => o.broader.includes(c.id)).map((o) => o.id);
}
linkConcepts();
const thesaurusView = () => ({
  version: 3, changed_at: "2026-12-01T10:00:00Z", concepts, can_edit: true,
  keywords: [...criteria.include_keywords.map((k) => ["include", k]), ...criteria.exclude_keywords.map((k) => ["exclude", k])].map(([kind, keyword]) => {
    const named = concepts.filter((c) => [c.name, ...c.synonyms].some((l) => l.toLowerCase() === keyword.toLowerCase()));
    return { keyword, kind, terms: named.map((c) => c.id), n_terms: named.length + named.flatMap((c) => c.narrower).length };
  }),
});
/** Grobe Nachbildung der Suche im Kern: ganze Wörter, `*` kürzt ab, Schlagwörter vor neutralen Begriffen. */
function mockHits(text: string) {
  const labels: { label: string; term: string | null; kind: string }[] = [];
  const kindOf = (c: { id: string; name: string; synonyms: string[]; broader: string[] }): string => {
    const words = [c.name, ...c.synonyms].map((l) => l.toLowerCase());
    if (criteria.exclude_keywords.some((k) => words.includes(k))) return "exclude";
    if (criteria.include_keywords.some((k) => words.includes(k))) return "include";
    const parent = concepts.find((p) => c.broader.includes(p.id));
    return parent ? kindOf(parent) : "neutral";
  };
  for (const c of concepts) for (const label of [c.name, ...c.synonyms]) labels.push({ label, term: c.id, kind: kindOf(c) });
  for (const [kind, list] of [["include", criteria.include_keywords], ["exclude", criteria.exclude_keywords]] as const) {
    for (const k of list) labels.push({ label: k, term: null, kind });
  }
  const found: { start: number; end: number; term: string | null; kind: string }[] = [];
  for (const { label, term, kind } of labels) {
    const body = label.replace(/\*$/, "").replace(/[.*+?^${}()|[\]\\]/g, "\\$&").replace(/[\s-]+/g, "[\\s-]+");
    const pattern = new RegExp(`(?<![\\p{L}\\p{N}])${body}${label.endsWith("*") ? "[\\p{L}\\p{N}]*" : ""}(?![\\p{L}\\p{N}])`, "giu");
    for (const m of text.matchAll(pattern)) {
      const hit = { start: m.index ?? 0, end: (m.index ?? 0) + m[0].length, term, kind };
      if (!found.some((f) => f.start < hit.end && hit.start < f.end)) found.push(hit);
    }
  }
  return found.sort((a, b) => a.start - b.start);
}
const recordHits = (r: { title: string; abstract: string } | undefined) => ({ title: mockHits(r?.title ?? ""), abstract: mockHits(r?.abstract ?? "") });

const criteriaSchema = [
  { key: "population", label: "Population" }, { key: "concept", label: "Concept" },
  { key: "context", label: "Context" }, { key: "source_type", label: "Quellenart" },
].map((element) => ({ ...element, label: core(element.label) }));
const stage = (id: string, name: string, kind: string, extra: Record<string, unknown>) => ({
  id, review_id: "r1", name, kind, blind: true, min_reviewers: 2, maybe_as: null, scope: "all",
  sample_size: null, seed: null, n_records: 38, opened_at: "2026-11-12T09:00:00Z",
  unblinded: false, closed: false, blind_active: true, station: kind, round: 1,
  decision_rule: "unanimous", conflict_rule: "discussion", verify: null, reason_required: false, criteria_version: "2", form_id: null, form_version: null, ...extra,
});
const pilotDone = { n_records: 25, unblinded: true, closed: true, blind_active: false, maybe_as: "include" };
const stages = [
  stage("s0", "Pilot Titel/Abstract", "pilot_title_abstract", { ...pilotDone, seed: 42 }),
  stage("s1", "Pilot Titel/Abstract (Runde 2)", "pilot_title_abstract", { ...pilotDone, seed: 77, round: 2 }),
  stage("s2", "Titel/Abstract", "title_abstract", { unblinded: true, blind_active: false, maybe_as: "include" }),
];
// Zum Ansehen der verblindeten Ansicht mit Pflichtgrund: /#/reviews/r1/stages/s3/screen
const fulltextStage = stage("s3", "Volltext-Screening", "fulltext", { n_records: 12, reason_required: true, criteria_version: "1" });

// Ablauf wie ihn der Kern für die Vorlage „JBI Scoping Review“ liefert, mitten im Titel/Abstract-Screening.
const rule = <T,>(value: T, editable = true) => ({ value, editable });
const rules = {
  decision_rule: rule("unanimous"), min_reviewers: rule(2), maybe_as: rule<string | null>("include"),
  conflict_rule: rule("discussion"), blind: rule(true),
};
const gate = (agree: number, n: number) => ({
  passed: agree * 100 >= 75 * n,
  checks: [{ check: "agreement_min", passed: agree * 100 >= 75 * n, numerator: agree, denominator: n, threshold_percent: 75, percent_x100: Math.floor((agree * 10000) / n) }],
});
// Namen, Beschreibungen und Prüfungen der Stationen kommen im Kern aus der Vorlage und folgen der Sprache.
const labelled = <T extends { label: string }>(item: T): T => ({ ...item, label: core(item.label) });
const station = (key: string, kind: string, label: string, description: string, extra: Record<string, unknown> = {}) => {
  const s = {
    key, kind, label, description, tool: null, state: "locked", available: kind === "screening", blocking: false,
    blocked_by: [{ key: "title_abstract", label: "Titel/Abstract" }], checks: [] as { label: string }[], rounds: [], overridden: null, free_rounds: false,
    defaults: kind === "screening" ? { name: label, round: 1, scope: "all", sample_size: null, source_stage: null, rules, reason_required: false } : null,
    ...extra,
  };
  return {
    ...s, label: core(s.label), description: core(s.description), blocked_by: s.blocked_by.map(labelled), checks: s.checks.map(labelled),
    defaults: s.defaults && { ...s.defaults, name: core(s.defaults.name) },
  };
};
const done = { state: "done", available: true, blocking: true, blocked_by: [] };
const jbiStations = [
  station("protocol", "setup", "Protokoll und Team", "Kriterien veröffentlichen und das Team zusammenstellen.", {
    ...done, tool: "protocol",
    checks: [
      { check: "criteria_published", label: "Kriterien veröffentlicht", passed: true, detail: "" },
      { check: "min_writers", label: "Mindestens 2 Personen mit Schreibrecht", passed: true, detail: "4 vorhanden" },
    ],
  }),
  station("search", "setup", "Suche", "Je Quelle eine Suchversion mit Suchstring, Datum und Grenzen festhalten.", {
    ...done, tool: "search", checks: [{ check: "search_documented", label: "Suche dokumentiert", passed: true, detail: "2 Suchen" }],
  }),
  station("import", "setup", "Import und Dubletten", "Treffer je Suche einlesen. Gleiche Einträge werden erkannt, mögliche Dubletten einzeln entschieden.", {
    ...done, tool: "import", overridden: "Die zwei offenen Paare klären wir nach dem Pilot.",
    checks: [
      { check: "records_imported", label: "Treffer importiert", passed: true, detail: "38 Einträge" },
      { check: "no_unresolved_duplicates", label: "Mögliche Dubletten entschieden", passed: false, detail: "2 offen" },
    ],
  }),
  station("pilot_title_abstract", "screening", "Pilot Titel/Abstract", "Mindestens zwei Personen bewerten unabhängig dieselbe Zufallsstichprobe, am besten das ganze Team. Weiter geht es ab 75 % Übereinstimmung; sonst Kriterien überarbeiten und eine neue Runde öffnen.", {
    ...done,
    checks: [{ check: "agreement_min", label: "Übereinstimmung mindestens 75 %", passed: true, detail: "84,0 % bei 25 doppelt bewerteten Einträgen" }],
    rounds: [
      { round: 1, stage_id: "s0", name: "Pilot Titel/Abstract", closed: true, gate: gate(17, 25) },
      { round: 2, stage_id: "s1", name: "Pilot Titel/Abstract (Runde 2)", closed: true, gate: gate(21, 25) },
    ],
    defaults: { name: "Pilot Titel/Abstract (Runde 3)", round: 3, scope: "sample", sample_size: 25, source_stage: null, rules: { ...rules, decision_rule: rule("unanimous", false) }, reason_required: false },
  }),
  station("title_abstract", "screening", "Titel/Abstract", "Alle Einträge ohne Dubletten, danach Klärung der Abweichungen.", {
    state: "running", blocking: true, blocked_by: [],
    checks: [
      { check: "all_decided", label: "Alle Einträge entschieden", passed: null, detail: "" },
      { check: "no_open_conflicts", label: "Keine offenen Konflikte", passed: null, detail: "" },
    ],
    rounds: [{ round: 1, stage_id: "s2", name: "Titel/Abstract", closed: false, gate: null }],
  }),
  station("fulltext_retrieval", "setup", "Volltexte beschaffen", "Jeder eingeschlossene Eintrag ist beschafft oder mit Grund nicht beschaffbar.", {
    tool: "fulltext", available: true, blocking: true,
    checks: [{ check: "all_fulltext_status", label: "Jeder Volltext beschafft oder als nicht beschaffbar vermerkt", passed: false, detail: "2 von 6 beschafft, 1 nicht beschaffbar" }],
  }),
  station("fulltext", "screening", "Volltext-Screening", "Eingeschlossene aus Titel/Abstract mit beschafftem Volltext prüfen, danach Klärung. Jeder Ausschluss braucht genau einen Hauptgrund. Später beschaffte Volltexte laufen als weitere Runde.", {
    blocking: true, defaults: { name: "Volltext-Screening", round: 1, scope: "from_stage", sample_size: null, source_stage: "s2", rules, reason_required: true },
  }),
  station("citation_search", "setup", "Zitationssuche", "Vorwärts und rückwärts suchen, bis nichts Neues mehr kommt. Die Suche wird wie jede andere festgehalten, Treffer mit der Herkunft „Zitationssuche“ eingelesen. Neue Einträge laufen als weitere Runde durch Titel/Abstract und Volltext.", {
    tool: "citation", available: true, blocking: true,
    checks: [
      { check: "citation_search_documented", label: "Zitationssuche festgehalten", passed: false, detail: "noch keine Suche und kein Import mit dieser Herkunft" },
      { check: "all_records_assigned", label: "Alle Einträge einer Runde zugeteilt", passed: true, detail: "0 ohne Runde" },
    ],
  }),
  station("bundling", "setup", "Quellen bündeln", "Begleitpublikationen derselben Studie zu einer Quelle zusammenfassen und jeder Quelle eine Quellenart geben.", {
    tool: "bundling", available: true, blocking: true,
    checks: [{ check: "source_types_set", label: "Jede eingeschlossene Quelle hat eine Quellenart", passed: false, detail: "3 von 4 ohne Quellenart" }],
  }),
  // In der Vorschau läuft der Pilot schon, damit Tabelle und Eingabe etwas zeigen: /#/reviews/r1/forms/s4
  station("charting_pilot", "form", "Charting-Pilot", "Je Quellenart zwei Quellen unabhängig extrahieren, das Formular abstimmen und bestätigen.", {
    state: "running", available: true, blocking: true, blocked_by: [],
    checks: [{ check: "form_confirmed", label: "Formular von der Leitung bestätigt", passed: false, detail: "" }],
    rounds: [{ round: 1, stage_id: "s4", name: "Charting-Pilot", closed: false, gate: null }],
    defaults: { name: "Charting-Pilot (Runde 2)", round: 2, scope: "sample", sample_size: 2, source_stage: null, rules, reason_required: false },
  }),
  station("charting", "form", "Charting", "Alle Quellen mit dem abgestimmten Formular extrahieren und abgleichen, auch die aus dem Pilot noch einmal. Später dazugekommene Quellen laufen als weitere Runde.", {
    available: true, blocking: true, blocked_by: [{ key: "charting_pilot", label: "Charting-Pilot" }],
    checks: [
      { check: "all_sources_assigned", label: "Alle Quellen einer Runde zugeteilt", passed: false, detail: "3 ohne Runde" },
      { check: "all_extracted", label: "Alle Quellen extrahiert", passed: null, detail: "" },
      { check: "no_open_differences", label: "Keine offenen Abweichungen", passed: null, detail: "" },
    ],
    defaults: { name: "Charting", round: 1, scope: "all", sample_size: null, source_stage: null, rules, reason_required: false },
  }),
  station("report", "report", "Auswertung und Bericht", "Flussdiagramm, Tabellen und Methodentext.", { available: true }),
];
const terms = { record: core("Eintrag"), records: core("Einträge"), source: core("Quelle"), sources: core("Quellen"), extraction: core("Charting") };
const jbiWorkflow = {
  published: true, version: 1, template_key: "jbi_scoping", template_name: core("JBI Scoping Review"), review_type: "scoping", terms,
  criteria_schema: criteriaSchema, stations: jbiStations,
};
// Ein Review aus der Zeit vor den Vorlagen: freier Ablauf, nichts gesperrt.
const freeWorkflow = {
  published: false, version: 0, template_key: "free", template_name: core("Freier Ablauf"), review_type: "free", terms,
  criteria_schema: [], stations: [
    station("protocol", "setup", "Kriterien und Team", "Kriterien festhalten und Personen hinzufügen.", { state: "open", available: true, tool: "protocol", blocked_by: [] }),
    station("import", "setup", "Import", "Treffer einlesen; Dubletten werden erkannt und gezählt.", { state: "open", available: true, tool: "import", blocked_by: [] }),
    station("screening", "screening", "Screening", "Beliebig viele Stufen, auch nebeneinander.", {
      state: "open", blocked_by: [], free_rounds: true,
      defaults: { name: "Screening", round: 1, scope: "all", sample_size: null, source_stage: null, rules: { ...rules, min_reviewers: rule(1), maybe_as: rule(null), blind: rule(false) }, reason_required: false },
    }),
  ],
};
const templates = [
  { key: "jbi_scoping", name: "JBI Scoping Review", review_type: "scoping", description: "Ablauf nach dem JBI Manual, Kapitel 10: Pilot mit mindestens 75 % Übereinstimmung, zwei unabhängige Stimmen, Klärung, Volltext, Charting und Bericht nach PRISMA-ScR.", stations: jbiStations.map((s) => s.label) },
  { key: "systematic_review", name: "Systematic Review", review_type: "systematic", description: "Ablauf nach dem Cochrane Handbook und PRISMA 2020 ohne Meta-Analyse: Pilot mit mindestens 80 % Übereinstimmung, zwei unabhängige verblindete Stimmen, Volltext mit Hauptgrund, Extraktion und Bewertung des Verzerrungsrisikos doppelt, Bericht nach PRISMA 2020.", stations: ["Protokoll und Team", "Suche", "Import und Dubletten", "Pilot Titel/Abstract", "Titel/Abstract", "Berichte beschaffen", "Volltext-Screening", "Zitationssuche", "Studien bündeln", "Extraktions-Pilot", "Datenextraktion", "Bewertung des Verzerrungsrisikos", "Auswertung und Bericht"] },
  { key: "rapid_review", name: "Rapid Review", review_type: "rapid", description: "Abgekürzter Ablauf nach den Empfehlungen der Cochrane Rapid Reviews Methods Group (2024): doppelte Bewertung einer Stichprobe mit mindestens 80 % Übereinstimmung, danach eine Stimme je Eintrag mit Prüfung der Ausschlüsse, Extraktion durch eine Person mit Prüfung. Jede Abkürzung steht als Limitation im Methodentext.", stations: ["Protokoll und Team", "Suche", "Import und Dubletten", "Pilot und doppelte Bewertung", "Titel/Abstract", "Volltexte beschaffen", "Volltext-Screening", "Studien bündeln", "Extraktions-Pilot", "Datenextraktion und Bewertung", "Auswertung und Bericht"] },
  { key: "state_of_the_art", name: "State-of-the-Art-Review", review_type: "state_of_the_art", description: "Übersicht zum aktuellen Stand eines Feldes, angelehnt an die sechs Schritte von Barry, Merkebu und Varpio (2022): Frage und Zeitraum festlegen, suchen, auswählen, auswerten. Eine Stimme je Eintrag, keine Abschlussregeln. Einen verbindlichen Berichtsstandard gibt es nicht.", stations: ["Frage, Feld und Zeitraum", "Suche", "Import", "Titel/Abstract", "Volltexte beschaffen", "Volltext-Auswahl", "Auswertung", "Bericht"] },
  { key: "free", name: "Freier Ablauf", review_type: "free", description: "Ohne feste Reihenfolge und ohne Abschlussregeln: Stufen lassen sich jederzeit öffnen, eine Stimme je Eintrag genügt. Für Literaturübersichten und zum Ausprobieren.", stations: ["Kriterien und Team", "Import", "Screening"] },
].map((template) => ({ ...template, name: core(template.name), description: core(template.description), stations: template.stations.map(core) }));
const members = [
  { actor_id: me.actor_id, name: me.name, role: "owner", is_me: true, key: "3f9a 1c0e 77b2 4d15 a8e6 0b3c 92d4 5e71" },
  { actor_id: "b0000000-0000-4000-8000-000000000002", name: "Anna Berger", role: "reviewer", is_me: false, key: "a41b 7e2c 05d9 f386 1c4a b72e 6d08 93f5" },
  { actor_id: "c0000000-0000-4000-8000-000000000003", name: "Ben Krüger", role: "reviewer", is_me: false, key: "7c05 e9b1 2a64 d83f 0e17 c5a2 9b46 3d80" },
  { actor_id: "d0000000-0000-4000-8000-000000000004", name: "Clara Weiß", role: "reviewer", is_me: false, key: "d2e8 4f61 b90a 3c75 e1d7 8a04 5f2b c693" },
  { actor_id: "e0000000-0000-4000-8000-000000000005", name: "Dora Lang", role: "viewer", is_me: false, key: "09b6 c3d4 81fe 5a27 7d90 2e1c f4a8 6b35" },
];
// Aufteilung der Stufen in Teilmengen, je Stufe: Regel, Seed und die Personen je Teil.
const subsetState = new Map<string, { rule: string; seed: number | null; people: string[][]; assigned: boolean[] }>();
// Relevanzsortierung der Vorschau: an oder aus, mit einem festen Stand des Tests fürs Aufhören.
let rankingMethod: string | null = null;
let rankingModel: string | null = null;
let rankingVectors = 0;
let rankingScored = 0;
/** Beendete Sichtung der Vorschau; wie `ScreeningStop` im Kern. */
let rankingStop: Record<string, unknown> | null = null;
function rankingView() {
  const done = doneCount();
  return {
    method: rankingMethod, version: rankingMethod ? 1 : 0, seed: rankingMethod ? 4711 : 0, since: rankingMethod ? "2026-12-10T09:00:00Z" : null, editable: true,
    model: rankingModel, ai_allowed: true,
    vectors: rankingMethod === "semantic" ? { done: rankingVectors, total: records.length } : null,
    scored: rankingMethod === "prior" ? { done: rankingScored, total: records.length } : null,
    mine: done ? { n_seen: done, n_included: Math.ceil(done / 4), n_total: records.length, p_x10000: 3500, reached: false, recall_at_least: 80, since_last_include: 2 } : null,
    stage: null,
    stop: rankingStop,
  };
}

function subsetsView(stageId: string, total: number) {
  const split = subsetState.get(stageId);
  const n = split?.people.length ?? 0;
  return {
    rule: split?.rule ?? null, seed: split?.seed ?? null, defined_by: me.name, defined_at: new Date().toISOString(),
    subsets: (split?.people ?? []).map((actors, i) => ({
      number: i + 1, size: Math.floor(((i + 1) * total) / n) - Math.floor((i * total) / n), first: "", last: "",
      assigned: split?.assigned[i] ?? false,
      members: actors.map((id) => ({ actor_id: id, name: members.find((m) => m.actor_id === id)?.name ?? id, is_me: id === me.actor_id, done: 0 })),
      mine: actors.includes(me.actor_id),
      can_claim: !split?.assigned[i] && !actors.includes(me.actor_id) && actors.length < 2,
      can_release: !split?.assigned[i] && actors.includes(me.actor_id),
    })),
    capacity: 2, n_records: total, can_manage: true, can_write: true, closed: false,
    people: members.filter((m) => m.role !== "viewer").map(({ actor_id, name, role }) => ({ actor_id, name, role })),
  };
}
const record = (i: number, title: string, abstract: string) => ({
  id: `rec-${i}`, title, abstract, authors: "Okafor C.; Rossi M.; Tanaka H.", year: 2023,
  journal: "Cephalalgia Digital", doi: `10.5555/mig.2023.10${i}`, url: "", keywords: "migraine; smartphone app; cohort study",
  duplicate_of: null,
});
const records = [
  record(1, "Smartphone app–based self-management for adults with episodic migraine: a randomised controlled trial",
    "A randomised controlled trial evaluating a smartphone app in adults with episodic migraine. Outcomes were monthly headache days, medication use and quality of life over 12 weeks. The app combined a headache diary, relaxation training and personalised trigger feedback; the control group received usual care. Mean monthly headache days fell by 2.1 in the intervention group compared with 0.8 under usual care."),
  record(2, "Telemedicine consultation for adolescents with migraine: a prospective cohort study",
    "A prospective cohort study evaluating telemedicine consultation in adolescents with migraine. Outcomes were school absence and headache days over 24 weeks."),
  record(3, "Wearable biofeedback for patients with tension-type headache: editorial",
    "An editorial commentary on the use of wearable biofeedback devices in patients with tension-type headache. No original data are reported."),
  record(4, "Digital headache diaries in primary care: a qualitative interview study",
    "Semi-structured interviews with 24 adults with migraine about keeping a digital headache diary in a smartphone app."),
  record(5, "Protocol for a trial of app-delivered relaxation training in chronic migraine",
    "Study protocol. Participants will be randomised to app-delivered relaxation training or waiting list. No results are reported."),
  record(6, "Acupuncture versus sham for episodic migraine: a multicentre trial",
    "A multicentre randomised trial comparing acupuncture with sham acupuncture in adults with episodic migraine."),
  record(7, "Remote monitoring of medication overuse with a smartphone app", ""),
  record(8, "Web-based cognitive behavioural therapy for children with migraine: pilot study",
    "A pilot study of a web-based programme for children aged 8 to 12 years with migraine and their parents."),
];
// Stand der Liste: eigene Stimme und, entblindet sichtbar, Stimmenzahl und Status je Eintrag.
const listState: Record<string, { mine: string | null; primary: string | null; n: number; status: string }> = {
  "rec-1": { mine: "include", primary: null, n: 2, status: "unanimous" },
  "rec-2": { mine: "include", primary: null, n: 2, status: "disagreement" },
  "rec-3": { mine: "exclude", primary: "E3", n: 2, status: "unanimous" },
  "rec-4": { mine: null, primary: null, n: 1, status: "pending" },
  "rec-5": { mine: null, primary: null, n: 1, status: "pending" },
  "rec-6": { mine: null, primary: null, n: 0, status: "pending" },
  "rec-7": { mine: null, primary: null, n: 1, status: "needs_clarification" },
  "rec-8": { mine: null, primary: null, n: 0, status: "pending" },
};
const query = `(migraine[tiab] OR "Migraine Disorders"[mh])
AND (app[tiab] OR "mobile health"[tiab] OR telemedicine[tiab] OR digital[tiab])`;
const version = (n: number, extra: Record<string, unknown>) => ({
  version: n, previous_version: n > 1 ? n - 1 : null, source: "MEDLINE", platform: "PubMed", origin: "database", query,
  searched_on: "2026-11-02", limits: "ab 2015, Englisch und Deutsch", hit_limit: null, hits: 35, change_note: "",
  published_at: "", lines: [], peer_reviews: [], n_imports: 0, n_records: 0, n_duplicates: 0, ...extra,
});
let externalDuplicates: { id: string; tool: string; removed: number; note: string; at: string }[] = [];
let searches = [
  {
    id: "q1",
    versions: [
      version(1, { hits: 31, query: query.replace(" OR digital[tiab]", "") }),
      version(2, {
        change_note: "Freitext „digital“ ergänzt", n_imports: 1, n_records: 35,
        lines: [
          { label: "#1", query: "migraine[mh] OR migrain*[tiab] OR headache*[tiab]", hits: 48210 },
          { label: "#2", query: "telemedicine[mh] OR mhealth[tiab] OR app[tiab] OR digital[tiab]", hits: 391875 },
          { label: "#3", query: "#1 AND #2", hits: 35 },
        ],
        peer_reviews: [{ reviewed_on: "2026-11-03", note: "Bibliothekarin der Einrichtung, PRESS: ohne Befund", reviewer: null, recorded_by: "p0" }],
      }),
    ],
  },
  { id: "q2", versions: [version(1, { source: "Scopus", platform: "Elsevier", hits: 6, n_imports: 1, n_records: 5, n_duplicates: 2, query: "TITLE-ABS-KEY(migraine AND (app OR telemedicine OR digital))" })] },
];
const dupRecord = (id: string, extra: Record<string, unknown>) => ({
  id, title: "Smartphone-based headache diary for adults with episodic migraine: a randomised trial", abstract: "",
  authors: "Keller, Jana; Moreau, Luc", year: 2023, journal: "Cephalalgia Reports", doi: "", url: "", keywords: "", duplicate_of: null, ...extra,
});
const sourceTypes = [
  { key: "primary_study", label: "Primärstudie" },
  { key: "review", label: "Review oder Evidenzsynthese" },
  { key: "guideline", label: "Leitlinie oder Policy-Dokument" },
  { key: "grey", label: "Graue Literatur" },
  { key: "opinion", label: "Meinung, Kommentar oder Editorial" },
  { key: "other", label: "Sonstiges" },
].map(labelled);
const sourceRecord = (id: string, title: string, authors: string, year: number, journal: string) =>
  ({ id, title, abstract: "", authors, year, journal, doi: "", url: "", keywords: "", duplicate_of: null, included: true });
// Eingeschlossene Einträge; `study` und `primary` beschreiben die Bündel.
let sourceRecords = [
  { ...sourceRecord("e1", "App-based relaxation training for adults with migraine: a randomised trial", "Hartmann, Eva; Lindqvist, Per", 2022, "Headache Care"), study: "b1", primary: true, type: "primary_study" },
  { ...sourceRecord("e2", "App-based relaxation training for adults with migraine: twelve-month follow-up", "Hartmann, Eva; Lindqvist, Per", 2023, "Headache Care"), study: "b1", primary: false, type: "" },
  { ...sourceRecord("e3", "Smartphone-based headache diary for adults with episodic migraine: a randomised trial", "Keller, Jana; Moreau, Luc", 2023, "Cephalalgia Reports"), study: "", primary: true, type: "" },
  { ...sourceRecord("e4", "Telemedicine follow-up in specialised headache clinics", "Okonkwo, Ada", 2021, "Digital Neurology"), study: "", primary: true, type: "" },
  { ...sourceRecord("e5", "Digital self-management of migraine: recommendations of a working group", "Sauer, Timo", 2024, ""), study: "", primary: true, type: "" },
];
let studyLabels: Record<string, string> = { b1: "Hartmann-Studie" };
function mockSources() {
  const groups = new Map<string, typeof sourceRecords>();
  for (const r of sourceRecords) groups.set(r.study || r.id, [...(groups.get(r.study || r.id) ?? []), r]);
  const sources = [...groups.values()].map((group) => {
    const records = [...group].sort((x, y) => Number(y.primary) - Number(x.primary));
    return {
      id: records[0].id, study_id: records[0].study || null, label: studyLabels[records[0].study] ?? "",
      source_type: records.find((r) => r.type)?.type ?? "", records,
    };
  });
  const count = (key: string) => sources.filter((s) => s.source_type === key).length;
  return {
    sources, source_types: sourceTypes, n_records: sourceRecords.length, n_sources: sources.length, n_without_type: count(""),
    by_type: sourceTypes.map((t) => ({ ...t, n: count(t.key) })).filter((t) => t.n > 0), level: core("Volltext-Screening"), complete: false,
  };
}

let duplicatePairs = [
  {
    a: dupRecord("d1", { abstract: "Background: Paper diaries are often incomplete.", doi: "10.5555/mig.2023.1004" }),
    b: dupRecord("d2", { title: "Smartphone-based headache diary for adults with episodic migraine - a randomised trial.", authors: "Keller, J.", journal: "" }),
    a_source: "MEDLINE", b_source: "Handsuche", similarity: 100, keep: "d1", level: "safe" as const,
    fields: [{ field: "title", score: 100, against: false }, { field: "year", score: 100, against: false }, { field: "doi", score: null, against: false }, { field: "pmid", score: null, against: false }, { field: "authors", score: 100, against: false }, { field: "journal", score: null, against: false }, { field: "volume", score: 100, against: false }, { field: "issue", score: 100, against: false }, { field: "pages", score: 100, against: false }, { field: "abstract", score: null, against: false }],
  },
  {
    a: dupRecord("d3", { title: "Telemedicine follow-up for chronic migraine in rural areas", authors: "Okafor, Chidi", year: 2022, journal: "Neurology Practice", doi: "10.5555/mig.2022.1011", abstract: "Cohort study." }),
    b: dupRecord("d4", { title: "Telemedicine follow up for chronic migraine in rural regions", authors: "Okafor, C.", year: 2022, journal: "Neurol Pract" }),
    a_source: "MEDLINE", b_source: "Scopus", similarity: 93, keep: "d3", level: "check" as const,
    fields: [{ field: "title", score: 93, against: false }, { field: "year", score: 100, against: false }, { field: "doi", score: null, against: false }, { field: "pmid", score: null, against: false }, { field: "authors", score: 100, against: false }, { field: "journal", score: 72, against: false }, { field: "volume", score: 0, against: true }, { field: "issue", score: null, against: false }, { field: "pages", score: null, against: false }, { field: "abstract", score: null, against: false }],
  },
];
let duplicateCounts = { n_resolved: 0, n_distinct: 0 };
const DUP_FIELDS = ["authors", "journal", "volume", "issue", "pages", "abstract"];
const dupPreset = (preset: string, title_suggest: number, title_safe: number, author_min: number) =>
  ({ preset, version: 1, title_suggest, title_safe, author_min, year_tolerance: 1, fields: DUP_FIELDS });
const dupPresets = [dupPreset("careful", 90, 97, 75), dupPreset("standard", 85, 95, 75), dupPreset("thorough", 75, 95, 65)];
let dupRules = { rules: dupPresets[1], rules_set: false };

// Kleine zweiseitige PDF für die Vorschau, damit Blättern, Zoom und Suche etwas zu zeigen haben.
function samplePdf(title: string): ArrayBuffer {
  const page = (lines: string[]) => `BT /F1 12 Tf 60 780 Td 16 TL ${lines.map((l) => `(${l.replace(/[()\\]/g, "")}) Tj T*`).join(" ")} ET`;
  const streams = [
    page([title.slice(0, 70), "", "Background: Migraine is a common neurological disorder.", "Methods: Randomised trial of a smartphone app in adults with migraine.", "Results: Monthly migraine days fell in the intervention group."]),
    page(["Discussion", "", "The app was acceptable and adherence was high.", "Limitations include the short follow-up of twelve weeks.", "Keywords: migraine, smartphone, telemedicine"]),
  ];
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 5 0 R /Resources << /Font << /F1 7 0 R >> >> >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 6 0 R /Resources << /Font << /F1 7 0 R >> >> >>",
    ...streams.map((body) => `<< /Length ${body.length} >>\nstream\n${body}\nendstream`),
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
  ];
  let out = "%PDF-1.4\n";
  const offsets = objects.map((body, i) => {
    const at = out.length;
    out += `${i + 1} 0 obj\n${body}\nendobj\n`;
    return at;
  });
  const xref = out.length;
  out += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n${offsets.map((o) => `${String(o).padStart(10, "0")} 00000 n \n`).join("")}`;
  out += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF`;
  return new TextEncoder().encode(out).buffer as ArrayBuffer;
}

const fulltextOf = (path: string) => ({
  status: "retrieved", origin: "folder", path, zotero_key: "", sha256: "ab".repeat(32), size: 1_480_000, reason: "", set_by: me.actor_id, set_at: "2026-11-18T10:00:00Z",
});
const ftRow = (i: number, title: string, authors: string, year: number, extra: Record<string, unknown> = {}) => ({
  record_id: `rec-${i}`, title, authors, year, doi: i % 2 ? `10.5555/mig.2023.10${i}` : "", needed: true, fulltext: null as Record<string, unknown> | null, file: "", zotero_item: null as string | null, ...extra,
});
const fulltexts = {
  folder: "/Users/dorian/Reviews/Migräne/Volltexte" as string | null, folder_found: true,
  zotero: null as Record<string, unknown> | null,
  rows: [
    ftRow(0, "Smartphone-based behavioural therapy for episodic migraine: a randomised trial", "Okafor C.; Rossi M.", 2023, { fulltext: fulltextOf("Okafor - 2023 - Smartphone-based behavioural therapy.pdf"), file: "ok" }),
    ftRow(1, "Telemedicine follow-up in a tertiary headache centre", "Lindqvist P.; Meyer A.", 2022, { fulltext: fulltextOf("unter/lindqvist2022.pdf"), file: "ok" }),
    ftRow(2, "A wearable neuromodulation device with app feedback for migraine prevention", "Tanaka H.", 2021, {
      fulltext: { ...fulltextOf(""), status: "unavailable", origin: "", size: 0, sha256: "", reason: "Fernleihe erfolglos, Autorin antwortet nicht" },
    }),
    ftRow(3, "Digital headache diaries and adherence in adolescents", "Novak J.; Keller J.", 2020),
    ftRow(4, "App-guided relaxation training for chronic migraine: cohort study", "Suzuki K.; Moreau L.", 2024),
    ftRow(5, "Patient experiences with a migraine self-management app: qualitative study", "Haddad S.", 2022, { zotero_item: "ABCD2345" }),
  ],
};
const fulltextView = () => {
  const has = (status: string) => fulltexts.rows.filter((r) => r.fulltext?.status === status).length;
  return { ...fulltexts, needed: fulltexts.rows.length, retrieved: has("retrieved"), unavailable: has("unavailable"), received: fulltexts.rows.filter((r) => r.file === "received").length, received_folder: null, links: ftLinks, library: ftLibrary, library_found: true, team_library: ftLibrary && ftLibrary.tool !== "export" ? { tool: ftLibrary.tool, name: ftLibrary.path.split("/").pop() } : null };
};
// Einträge mit Dateiverweis aus einem Export; nur für diese Sitzung.
let ftLinks = 0;
// Verknüpfte Bibliothek einer Literaturverwaltung; nur für diese Sitzung.
let ftLibrary: { tool: string; path: string } | null = null;
const libraryStatus = () => ({ link: ftLibrary, preview: { tool: ftLibrary?.tool ?? "endnote", name: "Review.enl", n_items: 312, n_with_files: 40, n_found: 38 }, matched: { n_items: 312, n_with_files: 40, n_matched: 3, unmatched: [] } });
const ftRowOf = (id: unknown) => fulltexts.rows.find((r) => r.record_id === id);

const stageOf = (id: unknown) => [...stages, fulltextStage].find((x) => x.id === id) ?? stages[1];
// KI-Vorschläge der Vorschau: je Eintrag der letzte. Das Modell „fehler“ zeigt, wie eine Absage aussieht.
const suggestions = new Map<string, Record<string, unknown>>();
// Markierungen im Volltext, je Eintrag; nur für diese Sitzung.
const marks: { record: string; item: Record<string, unknown> }[] = [];
let aiKey = false;
let aiAllowed = true;
const AI_ANSWERS: [string, string | null, string][] = [
  ["include", null, "Die Studie untersucht Erwachsene mit Migräne und eine digitale Intervention. Sie berichtet Kopfschmerztage als Endpunkt und ist eine Primärstudie. Damit sind alle Einschlusskriterien erfüllt."],
  ["exclude", "E1", "Untersucht werden Jugendliche. Die Kriterien verlangen Erwachsene ab 18 Jahren, deshalb passt die Population nicht."],
  ["exclude", "E3", "Der Beitrag ist ein Editorial ohne eigene Daten. Verlangt sind Primärstudien."],
  ["maybe", null, "Der Abstract nennt weder das Alter der Teilnehmenden noch das Studiendesign. Ohne Volltext lässt sich das nicht entscheiden."],
];
const wait = <T,>(value: T, ms: number) => new Promise<T>((resolve) => setTimeout(() => resolve(value), ms));

const nextOpen = () => records.find((r) => !listState[r.id].mine) ?? null;
const doneCount = () => records.filter((r) => listState[r.id].mine).length;

export function installMock() {
  mockWindows("main");
  const mockStamps: string[] = [];
  const retractionChecks: Record<string, unknown>[] = [];
  const retractionDecisions = new Map<string, { decision: string; note: string; by: string; at: string }>();
  let identity: typeof me | null = new URLSearchParams(location.search).has("neu") ? null : me;
  // „?schluessel“ zeigt den Schritt nach einem Update, vor dem Lesen des Schlüssels.
  let locked = new URLSearchParams(location.search).has("schluessel");
  mockIPC((cmd, args) => {
    const a = (args ?? {}) as Record<string, unknown>;
    const form = mockForms(cmd, a, { members, sourceTypes, terms });
    if (form !== undefined) return form;
    const own = mockSettings(cmd, a);
    if (own !== undefined) return own;
    const guidance = mockGuidance(cmd, a, () => mockProtocol.registration);
    if (guidance !== undefined) return guidance;
    switch (cmd) {
      case "identity_get": return locked ? null : identity;
      case "identity_pending": return locked ? me : null;
      case "identity_unlock": locked = false; return identity;
      case "templates_list": return templates;
      case "demo_list": return [
        { key: "setup", title: "Beispiel: Bewegungsprogramme bei Rückenschmerz", description: "Frisch eingerichtet: Kriterien, zwei Suchen und der Import stehen, mögliche Dubletten warten auf eine Entscheidung." },
        { key: "screening", title: "Beispiel: Digitale Interventionen bei Migräne", description: "Screening läuft: Der Pilot ist abgeschlossen, die Runde Titel/Abstract ist teils bearbeitet." },
        { key: "pilot", title: "Beispiel: Pilot: Volltext-Screening und Charting", description: "Zum Üben an Volltexten: Die Runde Volltext-Screening ist offen, die Volltexte liegen als mehrseitige PDFs bereit." },
        { key: "team", title: "Beispiel: Zum gemeinsamen Ausprobieren: Schlaf-Apps", description: "Zum Zusammenarbeiten: Die Runde Titel/Abstract ist offen und verblindet." },
      ];
      case "review_rename":
      case "review_delete": return null;
      case "demo_create": return wait(["r1"], 800);
      case "learn_list": return learnModules;
      case "learn_start": return wait("r1", 800);
      case "learn_progress": return learning && a.reviewId === "r1" && !learnEnded ? learnView() : null;
      case "learn_feedback": learnNoted = true; return learnFeedback;
      case "learn_end": learnEnded = true; return null;
      case "learn_folder": return null;
      case "learn_partner_answer": return wait({ file: "/Users/anna/uebungen/r1/antwort-uebungspartner-1.ortvotes", name: "antwort-uebungspartner-1.ortvotes", votes: 12, sources: 0 }, 800);
      case "review_create": return { id: "r2", title: String(a.title), role: "owner", color: "", archived: false };
      // Einrichtungsassistent: ein Stand, in dem Team und Formulare noch fehlen.
      case "setup_get": return {
        editable: true, template_name: "Scoping Review (JBI)", version: 1,
        stations: [
          { key: "pilot_title_abstract", label: "Pilot Titel/Abstract", kind: "screening", description: "", has_stages: false, sample: false, gate: [{ check: "agreement_min", percent: 75 }], allowed_checks: ["agreement_min", "all_decided", "no_open_conflicts"], subsets: null },
          { key: "title_abstract", label: "Titel/Abstract", kind: "screening", description: "", has_stages: false, sample: false, gate: [{ check: "all_decided" }], allowed_checks: ["agreement_min", "all_decided", "no_open_conflicts"], subsets: { rule: "title", n: 2, people: [] } },
          { key: "report", label: "Bericht", kind: "report", description: "", has_stages: false, sample: false, gate: [], allowed_checks: [], subsets: null },
        ],
        steps: [
          { key: "workflow", done: true, optional: false, detail: "Scoping Review (JBI), Version 1" },
          { key: "rules", done: true, optional: false, detail: "0 Stationen mit eigenen Regeln" },
          { key: "team", done: false, optional: false, detail: "1 von 2 Personen mit Stimme" },
          { key: "criteria", done: true, optional: false, detail: "Version 1" },
          { key: "subsets", done: true, optional: true, detail: "1 Stationen mit Vorgabe" },
          { key: "library", done: !!ftLibrary, optional: true, detail: ftLibrary ? "EndNote verknüpft" : "noch nichts verknüpft" },
          { key: "search", done: true, optional: false, detail: "1 Suchen, 4 Einträge" },
          { key: "forms", done: false, optional: false, detail: "1 Formulare fehlen" },
        ],
      };
      case "stations_adjust":
      case "subsets_plan": return 2;
      case "stage_gate": return a.stageId === "s2" ? { passed: false, checks: [
        { check: "all_decided", passed: false, numerator: 24, denominator: 38 },
        { check: "no_open_conflicts", passed: false, numerator: 9, denominator: 38 },
      ] } : null;
      case "identity_create": identity = { ...me, name: String(a.name) }; return identity;
      case "timestamps_get":
      case "timestamp_now": {
        if (cmd === "timestamp_now") mockStamps.push(new Date().toISOString().slice(0, 19) + "Z");
        const stamps = ["2026-11-04T09:12:31Z", ...mockStamps];
        return {
          can_stamp: true,
          stamps: stamps.map((time, i) => ({
            id: `ts${i}`, at: time, by: "u1", tsa: "zeitstempel.example.org", time, heads_sha256: "86f07f06b048fe2e8a82e561fc9966bc51c6a4773ce870afdd6d522c2f96d854",
            n_events: 212 + i * 140, n_chains: 7 + i, valid: true, problem: "", serial: "9e4033c4ddc425fd", n_unchecked: 0,
            signer: { subject: "CN=Zeitstempel 2026,O=Beispiel-Forschungsnetz,C=DE", issuer: "CN=Beispiel Issuing CA,C=DE", fingerprint: "e4ad208f5ad1af73ee276b17c9d3638d91ecf4de18aad433d6d7d0083fad5585", not_before: "2026-06-23T09:07:10Z", not_after: "2029-06-22T09:07:10Z" },
            covers: i === 0 ? ["Registrierung des Protokolls"] : i === 1 ? ["Abschluss: Pilot Titel/Abstract"] : [],
          })),
          milestones: [
            { kind: "registration", label: "Registrierung des Protokolls", at: "2026-11-04T09:12:00Z", stamped: "2026-11-04T09:12:31Z" },
            { kind: "gate", label: "Abschluss: Pilot Titel/Abstract", at: "2026-11-20T15:02:00Z", stamped: mockStamps[0] ?? null },
          ],
          pending: mockStamps.length ? 0 : 1,
          uncovered: mockStamps.length ? 0 : 140,
          service: "zeitstempel.example.org",
          auto: true,
          failed: mockStamps.length ? "" : "Der Zeitstempeldienst antwortet nicht: Zeitüberschreitung",
        };
      }
      case "timestamp_export": return null;
      case "retractions_get":
      case "retractions_check": {
        if (cmd === "retractions_check") retractionChecks.push({ id: `c${retractionChecks.length}`, at: new Date().toISOString(), by: "u1", scope: String(a.scope), n_checked: 21, n_without_doi: 2, n_unknown: 1, n_notices: 3 });
        const checked = retractionChecks.length > 0;
        const notice = (kind: string, kind_label: string, serious: boolean, title: string, n: number, included = true) => ({
          record_id: `rec${n}`, doi: `10.5555/demo.${n}`, notice_doi: `10.5555/demo.${n}.notice`, kind, kind_label, label: kind_label, source: "retraction-watch",
          date: "2025-03-04", found_at: "2026-12-09T10:00:00Z", title, authors: "Meyer, Jana; Okafor, Chidi", year: 2021, included, serious,
          decision: retractionDecisions.get(`rec${n}`) ?? null,
        });
        return {
          can_check: true,
          checks: retractionChecks,
          rows: checked ? [
            notice("retraction", "Rückzug", true, "Telemonitoring bei Herzinsuffizienz: eine randomisierte Studie", 1),
            notice("correction", "Korrektur", false, "Videosprechstunden in der hausärztlichen Versorgung", 2),
            notice("expression_of_concern", "Expression of Concern", true, "App-gestützte Nachsorge nach Schlaganfall", 3, false),
          ] : [],
          n_included: 24,
          n_records: 412,
          without_doi: [{ record_id: "rec8", title: "Handsuche: Bericht einer Fachgesellschaft", authors: "", year: null }, { record_id: "rec9", title: "Graue Literatur ohne DOI", authors: "Novak, Petra", year: 2019 }],
          unchecked: checked ? [] : [{ record_id: "rec1", title: "x", authors: "", year: null }],
          open: checked && !retractionDecisions.has("rec1") ? 1 : 0,
        };
      }
      case "retraction_review":
        retractionDecisions.set(String(a.recordId), { decision: String(a.decision), note: String(a.note), by: "u1", at: new Date().toISOString() });
        return null;
      case "identity_backup": return null;
      case "identity_backup_peek": return me;
      case "identity_restore": identity = me; return identity;
      case "reviews_list": return [
        { id: "r1", title: learning ? "Übung: Bewegungspausen im Büro" : "Digitale Interventionen bei Migräne", role: "owner", color: mockColor("r1"), archived: mockArchived("r1"), lesson: learning && !learnEnded ? "quick" : null },
        { id: "r2", title: "KI-gestützte Triage in der Notaufnahme", role: "admin", color: mockColor("r2"), archived: mockArchived("r2") },
      ];
      case "review_detail": return {
        id: a.reviewId, title: a.reviewId === "r2" ? "KI-gestützte Triage in der Notaufnahme" : "Digitale Interventionen bei Migräne",
        role: "owner", me: me.actor_id, members, n_records: 40, n_duplicates: 2, n_external_duplicates: 0, criteria, ai_allowed: aiAllowed,
        stages: a.reviewId === "r2" ? [] : [...stages, formStage],
        workflow: a.reviewId === "r2" ? freeWorkflow : jbiWorkflow,
        imports: [
          { id: "i1", filename: "pubmed_2026-11-02.nbib", format: "nbib", source: "MEDLINE", status: "done", n_records: 35, n_duplicates: 0, error: "", created_at: "", origin: "database", search_id: "q1", search_version: 2 },
          { id: "i2", filename: "scopus_2026-11-02.bib", format: "bibtex", source: "Scopus", status: "done", n_records: 5, n_duplicates: 2, error: "", created_at: "", origin: "database", search_id: "q2", search_version: 1 },
          { id: "i3", filename: "handsuche.ris", format: "ris", source: "Handsuche", status: "done", n_records: 1, n_duplicates: 0, error: "", created_at: "", origin: "other", search_id: null, search_version: null },
        ],
      };
      case "searches": return a.reviewId === "r2" ? [] : searches;
      case "search_publish": {
        const d = a.data as Record<string, unknown>;
        const existing = searches.find((x) => x.id === d.search_id);
        const entry = version(existing ? existing.versions.length + 1 : 1, { ...d, published_at: "" });
        if (existing) existing.versions.push(entry);
        else searches = [...searches, { id: `q${searches.length + 1}`, versions: [entry] }];
        return existing ?? searches[searches.length - 1];
      }
      case "search_review": {
        const target = searches.find((x) => x.id === a.searchId)?.versions.find((v) => v.version === a.version);
        target?.peer_reviews.push({ reviewed_on: String(a.reviewedOn), note: String(a.note), reviewer: (a.reviewer as string | null) ?? null, recorded_by: "p0" } as never);
        return null;
      }
      case "duplicates_list": return a.reviewId === "r2"
        ? { pairs: [], total: 0, n_safe: 0, ...dupRules, presets: dupPresets, n_exact: 0, n_resolved: 0, n_distinct: 0, external: [] }
        : { pairs: duplicatePairs, total: duplicatePairs.length, n_safe: duplicatePairs.filter((p) => p.level === "safe").length, ...dupRules, presets: dupPresets, n_exact: 2, ...duplicateCounts, external: externalDuplicates };
      case "duplicates_rules_set":
        dupRules = { rules: a.rules as typeof dupPresets[number], rules_set: true };
        return true;
      case "duplicates_external_set": {
        const id = (a.entry as string | null) ?? `x${externalDuplicates.length + 1}`;
        const entry = { id, tool: String(a.tool), removed: Number(a.removed), note: String(a.note), at: "" };
        externalDuplicates = [...externalDuplicates.filter((x) => x.id !== id), ...(entry.removed > 0 ? [entry] : [])];
        return id;
      }
      case "duplicates_resolve": {
        const decided = a.pairs as { a: string; b: string; decision: string }[];
        for (const d of decided) {
          duplicatePairs = duplicatePairs.filter((p) => !(p.a.id === d.a && p.b.id === d.b));
          if (d.decision === "duplicate") duplicateCounts = { ...duplicateCounts, n_resolved: duplicateCounts.n_resolved + 1 };
          else duplicateCounts = { ...duplicateCounts, n_distinct: duplicateCounts.n_distinct + 1 };
        }
        return decided.length;
      }
      case "stage_detail": {
        const s = stageOf(a.stageId);
        const old = s.criteria_version === "1";
        return {
          stage: s, ranking: rankingMethod, role: "owner", progress: { done: doneCount(), total: records.length },
          criteria: old ? { ...criteria, version: 1, previous_version: null } : criteria, newer_criteria: old,
          criteria_schema: criteriaSchema, members, terms, ai_allowed: aiAllowed, ai_screenings: [], ai_withdrawn: [], extensions: [],
        };
      }
      case "stage_next": return { record: nextOpen(), progress: { done: doneCount(), total: records.length } };
      case "stage_records": {
        const blind = stageOf(a.stageId).blind_active;
        const f = (a.filter ?? {}) as Record<string, string | number | null>;
        const text = (r: (typeof records)[number]) => `${r.title}\n${r.abstract}`.toLowerCase();
        const hits = records.filter((r) => {
          const st = listState[r.id];
          if (f.decision === "open" && st.mine) return false;
          if (f.decision === "conflict" && !["disagreement", "needs_clarification"].includes(st.status)) return false;
          if (["include", "exclude", "maybe"].includes(String(f.decision)) && st.mine !== f.decision) return false;
          if (typeof f.votes_min === "number" && st.n < f.votes_min) return false;
          if (typeof f.votes_max === "number" && st.n > f.votes_max) return false;
          if (f.keyword && !text(r).includes(String(f.keyword).toLowerCase())) return false;
          return !f.query || text(r).includes(String(f.query).toLowerCase());
        });
        const count = (kind: string) => (keyword: string) => ({ keyword, kind, n: records.filter((r) => text(r).includes(keyword)).length });
        return {
          items: hits.map((r) => {
            const st = listState[r.id];
            return { id: r.id, title: r.title, year: r.year, my_decision: st.mine, wants_my_vote: !st.mine, n_votes: blind ? null : st.n, status: blind ? null : st.status, decision: null, subset: null };
          }),
          total: hits.length,
          keywords: [...criteria.include_keywords.map(count("include")), ...criteria.exclude_keywords.map(count("exclude"))],
          locked: blind ? ["conflict", "person", "votes"] : [],
          subsets: 0, my_subsets: [],
        };
      }
      case "stage_record": {
        const st = listState[String(a.recordId)];
        return {
          record: records.find((r) => r.id === a.recordId),
          my_vote: st?.mine ? { decision: st.mine, primary_reason: st.primary, reasons: [], note: "" } : null,
          fulltext: a.stageId === "s3" ? fulltextOf("Okafor - 2023 - Smartphone-based behavioural therapy.pdf") : null,
          my_suggestion: suggestions.get(String(a.recordId)) ?? null,
          verifying: null,
          ai_screening: [],
          hits: recordHits(records.find((r) => r.id === a.recordId)),
        };
      }
      case "thesaurus_get": return thesaurusView();
      case "thesaurus_change": {
        const data = a.data as { terms?: { id?: string; name: string; synonyms: string[]; broader: string[]; definition: string }[]; removed?: string[] };
        concepts = concepts.filter((c) => !(data.removed ?? []).includes(c.id));
        for (const term of data.terms ?? []) {
          const id = term.id ?? `t${Date.now()}`;
          const old = concepts.find((c) => c.id === id);
          concepts = [...concepts.filter((c) => c.id !== id), concept(id, term.name, term.synonyms, term.broader, term.definition, old?.source ?? null)];
        }
        concepts.sort((x, y) => x.name.localeCompare(y.name));
        linkConcepts();
        return thesaurusView();
      }
      case "thesaurus_find": return (a.texts as string[]).map(mockHits);
      // Standard-Thesauri: MeSH ist geladen, AGROVOC lädt gerade, GEMET fehlt.
      case "thesauri_get": return {
        catalog: [
          { key: "mesh", name: "MeSH", publisher: "U.S. National Library of Medicine (NLM)", description: "Medical Subject Headings: Schlagwörter der Medizin und der Gesundheitswissenschaften.", license: "frei nutzbar nach den Bedingungen der NLM", homepage: "https://www.nlm.nih.gov/mesh/", download: true, format: "XML (gz)", size: "≈ 17 MB", languages: "en", default_languages: ["en"], note: "" },
          { key: "agrovoc", name: "AGROVOC", publisher: "Food and Agriculture Organization (FAO)", description: "Thesaurus der FAO zu Landwirtschaft, Ernährung und Umwelt.", license: "CC BY 4.0", homepage: "https://www.fao.org/agrovoc/", download: true, format: "N-Triples (zip)", size: "≈ 75 MB", languages: "de, en, … (40+)", default_languages: ["de", "en"], note: "Das Einlesen dauert einige Minuten." },
          { key: "gemet", name: "GEMET", publisher: "European Environment Agency (EEA)", description: "Umweltbegriffe in über 30 Sprachen.", license: "CC BY 4.0", homepage: "https://www.eionet.europa.eu/gemet/", download: false, format: "SKOS (RDF/XML)", size: "", languages: "de, en, … (30+)", default_languages: ["de", "en"], note: "Keine feste Download-Adresse." },
        ],
        indexes: [{ key: "mesh", vocabulary: "mesh", name: "MeSH", edition: "2027", origin: "desc2027.gz", loaded_at: "2026-12-08T10:00:00Z", languages: [], n_concepts: 30956, bytes: 90_000_000 }],
        jobs: { agrovoc: { phase: "download", done: 31_000_000, total: 74_741_947, error: "" } },
        warn_adopt: 500,
      };
      case "thesauri_download": case "thesauri_cancel": case "thesauri_remove": return null;
      case "thesauri_load_file": return "file-mock";
      case "thesauri_progress": return null;
      case "thesauri_search": return [
        { id: "D008881", name: "Migraine Disorders", matched: "", broader: [{ id: "D020773", name: "Headache Disorders, Primary" }], n_narrower: 4 },
        { id: "D006261", name: "Headache", matched: "Cephalgia", broader: [{ id: "D010146", name: "Pain" }], n_narrower: 2 },
      ];
      case "thesauri_concept": return {
        id: a.id, uri: `http://id.nlm.nih.gov/mesh/${a.id}`, name: a.id === "D006261" ? "Headache" : "Migraine Disorders",
        labels: [["en", "Migraine"], ["en", "Sick Headache"]], definition: "A class of disabling primary headache disorders.",
        broader: [{ id: "D020773", name: "Headache Disorders, Primary" }], narrower: [{ id: "D020325", name: "Migraine with Aura" }, { id: "D020326", name: "Migraine without Aura" }], n_descendants: 4,
      };
      case "thesauri_adopt": {
        const n = (a.picks as { narrower: boolean }[]).reduce((sum, p) => sum + (p.narrower ? 5 : 1), 0);
        return { n_terms: n, n_new: n - 1, n_updated: 1, n_unchanged: 0, warn: n >= 500, view: a.apply ? thesaurusView() : null };
      }
      case "thesaurus_or_block": {
        const c = concepts.find((x) => x.id === a.termId);
        const labels = c ? [c.name, ...c.synonyms, ...(a.withNarrower ? concepts.filter((x) => x.broader.includes(c.id)).flatMap((x) => [x.name, ...x.synonyms]) : [])] : [];
        return `(${labels.map((l) => (/[\s,-]/.test(l) ? `"${l}"` : l)).join(" OR ")})`;
      }
      case "vote_cast": {
        const st = listState[String(a.recordId)];
        if (!st.mine) st.n += 1;
        st.mine = String(a.decision);
        st.primary = (a.primaryReason as string | null) ?? null;
        return null;
      }
      case "highlights": return marks.filter((m) => m.record === a.recordId).map((m) => m.item);
      case "highlight_add": {
        const item = {
          ...(a.highlight as object), id: `mark-${marks.length + 1}`, stage_id: String(a.stageId), stage_name: "Volltext", actor_id: "me",
          name: "Ich", mine: true, editable: true, stale: false, sha256: "", at: new Date().toISOString(),
        };
        marks.push({ record: String(a.recordId), item });
        return item;
      }
      case "highlight_update": {
        const found = marks.find((m) => m.item.id === a.highlightId);
        if (!found) return Promise.reject("Markierung nicht gefunden.");
        found.item = { ...found.item, color: String(a.color), note: String(a.note).trim() };
        return found.item;
      }
      case "link_open":
        console.info("Link", a.which);
        return wait(null, 100);
      case "app_version":
        return "0.4.0-dev";
      // Vorschau des Updates: `?update` zeigt eine neuere Version, `?update=fest` eine, die sich nicht selbst installiert.
      case "update_asks":
        return true;
      case "update_at_start":
        return new URLSearchParams(window.location.search).has("update") ? mockUpdate(true) : null;
      case "update_check":
        return wait(new URLSearchParams(window.location.search).has("update") ? mockUpdate(false) : { state: "newest" }, 700);
      case "update_skip":
        return null;
      case "update_install":
        return wait(null, 1500).then(() => Promise.reject("In der Vorschau wird nichts installiert."));
      case "support_due":
        return new URLSearchParams(window.location.search).has("support");
      case "support_answered":
        return null;
      case "usage_get":
        return mockUsage();
      case "usage_decide": {
        const c = a.consents as { ping: boolean; figures: boolean; features: boolean };
        usage.asked = true;
        usage.consents = { ...c };
        usage.installation = c.ping || c.figures || c.features ? usage.installation || "3f2a9c41d0b84e7aa1c95f60e2d7b813" : "";
        return mockUsage();
      }
      case "usage_seen":
      case "diagnostics_seen":
      case "diagnostics_clear":
      case "diagnostics_save":
        return null;
      case "diagnostics_recent":
        return "2026-12-11T21:40:02Z start Lamella 0.5.5-dev macos aarch64, language de\n2026-12-11T21:40:05Z view tab:home\n2026-12-11T21:41:17Z call records_import failed 812ms: Die Datei <file> ist kein RIS.";
      case "terms_get":
        return { due: termsMock.due, change: false, version: "2026-12-11" };
      case "terms_agree":
        termsMock.due = false;
        return { due: false, change: false, version: "2026-12-11" };
      case "terms_text":
        return a.lang === "en" ? [TERMS_EN, PRIVACY_EN] : [TERMS_DE, PRIVACY_DE];
      case "app_quit":
        return null;
      case "feedback_open":
        console.info("Rückmeldung", a);
        return wait(null, 300);
      case "highlight_remove": {
        const at = marks.findIndex((m) => m.item.id === a.highlightId);
        if (at >= 0) marks.splice(at, 1);
        return null;
      }
      case "ai_suggest": {
        const id = String(a.recordId);
        const model = readMockSettings().settings.ai.model || "llama3.1";
        if (model === "fehler") return wait(null, 800).then(() => Promise.reject("Die KI antwortet nicht unter http://localhost:11434/v1/chat/completions: Connection refused"));
        const [suggested, reason, rationale] = AI_ANSWERS[Math.max(records.findIndex((r) => r.id === id), 0) % AI_ANSWERS.length];
        const suggestion = { id: `ai-${id}-${suggestions.size}`, model, suggested, reason, rationale, outcome: null, at: new Date().toISOString() };
        const item = records.find((r) => r.id === id);
        const prompt = `Du unterstützt das Screening für ein Review. …\n\n## Review\nTitel: Digitale Interventionen bei Migräne\n\n## Eintrag\nTitel: ${item?.title ?? ""}\nAbstract: ${item?.abstract ?? ""}\n\n## Antwort\nAntworte nur mit einem JSON-Objekt …`;
        return wait(null, 1200).then(() => {
          suggestions.set(id, suggestion);
          return { suggestion, prompt };
        });
      }
      case "ai_resolve": {
        const found = suggestions.get(String(a.recordId));
        if (found) suggestions.set(String(a.recordId), { ...found, outcome: a.outcome });
        return null;
      }
      case "ai_policy_set": aiAllowed = Boolean(a.allowed); return null;
      case "ai_test": return wait("OK", 700);
      case "ai_cancel": return undefined;
      case "ai_expected": return a.kind === "extraction" ? { seconds: 48, requests: 6 } : null;
      case "ai_default_prompt": return a.kind === "extraction" ? "Du unterstützt die Datenextraktion für ein Review. Lies den Volltext und trage zu jedem Feld des Formulars ein, was der Volltext dazu berichtet.\n\n## Review\n{{review}}\n\n## Fragestellung\n{{questions}}\n\n## Begriffe\n{{glossary}}\n\n## Quelle\n{{source}}\n\n## Formular\n{{fields}}\n\n## Volltext\n{{fulltext}}\n\n## Antwort\n{{format}}" : "Du unterstützt das Screening für ein Review. Beurteile, ob der folgende Eintrag nach den Kriterien eingeschlossen oder ausgeschlossen werden soll.\n\n## Review\n{{review}}\n\n## Fragestellung\n{{questions}}\n\n## Kriterien\n{{criteria}}\n\n## Begriffe\n{{glossary}}\n\n## Eintrag\n{{record}}\n\n## Antwort\n{{format}}";
      case "ai_key_status": return aiKey;
      case "ai_key_set": aiKey = true; return null;
      case "ai_key_clear": aiKey = false; return null;
      case "record_flag": listState[String(a.recordId)].mine = "maybe"; return null;
      case "stage_summary": {
        const s = stageOf(a.stageId);
        const reviewers = [{ name: "Anna Berger", n_votes: 38 }, { name: "Ben Krüger", n_votes: 32 }, { name: "Clara Weiß", n_votes: 15 }, { name: me.name, n_votes: 31 }];
        if (s.blind_active) return { stage: s, progress: { done: 4, total: s.n_records }, reviewers, decisions: null, agreement: null };
        const est = (v: number, lo: number, hi: number) => ({ value: v, ci_low: lo, ci_high: hi, level: 0.95, n_items: 32, n_boot: 1000, seed: 20261117 });
        return {
          stage: s, progress: { done: 31, total: 38 }, reviewers,
          decisions: { include: 9, exclude: 14, maybe: 1, disagreement: 7, needs_clarification: 2, pending: 5 },
          agreement: {
            percent: { n_items: 32, percent_agreement: 0.719 },
            percent_ci: est(0.719, 0.563, 0.875),
            krippendorff: { n_items: 32, alpha: 0.452 },
            alpha_ci: est(0.452, 0.193, 0.689),
            cohen_pairs: [
              { rater_a: "Anna Berger", rater_b: "Ben Krüger", n_items: 32, p_o: 0.75, p_e: 0.48, kappa: 0.52, pabak: 0.5 },
              { rater_a: "Anna Berger", rater_b: "Clara Weiß", n_items: 15, p_o: 0.8, p_e: 0.5, kappa: 0.6, pabak: 0.6 },
            ],
          },
        };
      }
      case "stage_conflicts": return [
        { record: records[1], hits: recordHits(records[1]), status: "disagreement", votes: [
          { name: "Anna Berger", decision: "include", primary_reason: null, reasons: [], note: "" },
          { name: "Ben Krüger", decision: "exclude", primary_reason: "E1", reasons: [], note: "Nur Jugendliche?", ai: "exclude" },
        ] },
        { record: { ...records[2], abstract: "" }, hits: recordHits({ ...records[2], abstract: "" }), status: "needs_clarification", votes: [
          { name: "Clara Weiß", decision: "maybe", primary_reason: null, reasons: [], note: "Kein Abstract vorhanden, Volltext nötig." },
        ] },
      ];
      case "sources": return a.reviewId === "r2"
        ? { sources: [], source_types: [], n_records: 0, n_sources: 0, n_without_type: 0, by_type: [], level: null, complete: false }
        : mockSources();
      case "study_link": {
        const chosen = a.records as string[];
        const study = (a.studyId as string | null) ?? `b${Object.keys(studyLabels).length + 1}`;
        studyLabels = { ...studyLabels, [study]: String(a.label) };
        sourceRecords = sourceRecords.map((r) => (chosen.includes(r.id) ? { ...r, study, primary: r.id === a.primary } : r));
        return study;
      }
      case "study_dissolve":
        sourceRecords = sourceRecords.map((r) => (r.study === a.studyId ? { ...r, study: "", primary: true } : r));
        return null;
      case "source_type_set": {
        const chosen = a.records as string[];
        sourceRecords = sourceRecords.map((r) => (chosen.includes(r.id) ? { ...r, type: String(a.sourceType) } : r));
        return chosen.length;
      }
      case "protocol_register":
        mockProtocol.registration = {
          registered_on: a.registeredOn as string, registry: a.registry as string, identifier: a.identifier as string,
          note: a.note as string, recorded_at: mockProtocol.registration?.recorded_at ?? new Date().toISOString(),
          corrected: mockProtocol.registration !== null,
        };
        return mockProtocol;
      case "report": return a.reviewId === "r2"
        ? { ...reportExtras(false), ...mockReport, flow: { ...mockReport.flow, sources: [], identified: 0, exact_duplicates: 0, resolved_duplicates: 0, external_duplicates: 0, external: [], unique: 0, levels: [], included: null }, svg: "", methods: "# Methoden: Auswahl der Quellen\n\nDas Review lief ohne feste Vorlage.", search_appendix: "# Suchanhang\n\nEs ist keine Suche festgehalten.\n", n_excluded_rows: 0 }
        : { ...mockReport, ...reportExtras(true) };
      case "meta_aggregation_get": return metaView();
      case "meta_aggregation_set": mockMeta = a.meta as MetaAggregation; return metaView();
      case "report_export": return null;
      case "report_export_png": return null;
      case "publication_preview": return { n_records: 312, n_events: 1840, n_people: 3, n_quotes: 14, n_notes: 9, blind_stages: [], registration: mockProtocol.registration, owner_key: "3f9a 1c0e 77b2 4d05 a8e1 90cc 5b3d 2f64" };
      case "publication_export": return `${a.folder}/reproduktionspaket-2026-12-08`;
      case "fulltext_overview": return a.reviewId === "r2" ? { folder: null, folder_found: false, zotero: null, needed: 0, retrieved: 0, unavailable: 0, received: 0, received_folder: null, links: 0, library: null, library_found: false, team_library: null, rows: [] } : fulltextView();
      case "fulltext_folder_set": fulltexts.folder = (a.path as string | null) ?? null; return null;
      case "fulltext_suggestions": return fulltexts.rows.filter((r) => !r.fulltext).slice(0, 2).map((r, i) => ({
        record_id: r.record_id, title: r.title, authors: r.authors, year: r.year, size: 900_000,
        path: i === 0 ? "Novak - 2020 - Digital headache diaries and adherence.pdf" : "suzuki2024.pdf",
        basis: i === 0 ? "title" : "author_year", similarity: i === 0 ? 97 : 0,
      }));
      case "fulltext_assign": {
        const list = a.list as { record_id: string; path: string }[];
        list.forEach((item) => Object.assign(ftRowOf(item.record_id) ?? {}, { fulltext: fulltextOf(item.path), file: "ok" }));
        return list.length;
      }
      case "fulltext_assign_library": {
        const list = a.list as { record_id: string; path: string }[];
        list.forEach((item) => Object.assign(ftRowOf(item.record_id) ?? {}, { fulltext: { ...fulltextOf(item.path), origin: "library", tool: "endnote" }, file: "ok" }));
        return list.length;
      }
      case "zotero_import": return { id: "i8", filename: "Migräne-Review", format: "zotero", source: "Zotero", status: "done", n_records: 48, n_duplicates: 3, error: "", created_at: "", origin: "database", search_id: null, search_version: null };
      case "record_add": return { id: "i7", filename: "manuell", format: "manual", source: "Handsuche", status: "done", n_records: 1, n_duplicates: 0, error: "", created_at: "", origin: "other", search_id: null, search_version: null };
      case "fulltext_unavailable": Object.assign(ftRowOf(a.recordId) ?? {}, { fulltext: { ...fulltextOf(""), status: "unavailable", origin: "", reason: String(a.reason) } }); return null;
      case "fulltext_reset": Object.assign(ftRowOf(a.recordId) ?? {}, { fulltext: null, file: "" }); return null;
      case "fulltext_verify": return [{ record_id: "rec-1", title: fulltexts.rows[1].title, path: "unter/lindqvist2022.pdf", problem: "changed" }];
      case "fulltext_read": return samplePdf(ftRowOf(a.recordId)?.title ?? records.find((r) => r.id === a.recordId)?.title ?? "Volltext");
      case "fulltext_open_external": return null;
      case "fulltext_links_read": ftLinks = 2; return { n_items: 312, n_with_files: 2, n_matched: 2, unmatched: [] };
      case "fulltext_links_forget": ftLinks = 0; return null;
      case "fulltext_link_suggestions": return {
        suggestions: fulltexts.rows.filter((r) => !r.fulltext).slice(0, 1).map((r) => ({ record_id: r.record_id, title: r.title, authors: r.authors, year: r.year, size: 1_200_000, path: "Zotero/storage/K7Q2ZP4M/Novak 2020.pdf", basis: "export", similarity: 100 })),
        n_linked: 3, missing: 1, outside: ftLibrary ? 1 : 0, folder_hint: ftLibrary ? "/Users/dorian/Documents/Review.Data/PDF" : null,
        outside_files: ftLibrary ? fulltexts.rows.filter((r) => !r.fulltext).slice(1, 2).map((r) => ({ record_id: r.record_id, title: r.title, path: "/Users/dorian/Documents/Review.Data/PDF/0412/Suzuki-2024.pdf", size: 800_000 })) : [],
      };
      case "library_link": {
        const path = String(a.path);
        const ending = path.split(".").pop() ?? "";
        ftLibrary = { tool: ending.startsWith("enl") ? "endnote" : ending.startsWith("ctv") ? "citavi" : ending.startsWith("bib") ? "jabref" : "export", path };
        ftLinks = 3;
        return libraryStatus();
      }
      case "library_refresh": return libraryStatus();
      case "library_unlink": ftLibrary = null; return null;
      case "library_import": return { id: "i9", filename: "Review.enl", format: "endnote", source: "EndNote", status: "done", n_records: 312, n_duplicates: 4, error: "", created_at: "", origin: "other", search_id: null, search_version: null };
      case "fulltext_links_copy": {
        const row = fulltexts.rows.filter((r) => !r.fulltext)[1] ?? fulltexts.rows.find((r) => !r.fulltext);
        if (row) Object.assign(row, { fulltext: { status: "retrieved", origin: "folder", path: "Suzuki - 2024 - Volltext.pdf", zotero_key: "", sha256: "ab".repeat(32), size: 800_000, reason: "", set_by: "", set_at: "" }, file: "ok" });
        return { copied: 1, reused: 0, assigned: 1 };
      }
      case "fulltext_files_preview": return { n_retrieved: 2, n_sent: 0, bytes: 3_400_000, bytes_new: 3_400_000 };
      case "fulltext_files_export": return { n_files: 2, bytes: 3_410_000, recipients: (a.spec as { recipients: string[] }).recipients.length ? (a.spec as { recipients: string[] }).recipients : ["b0000000-0000-4000-8000-000000000002", "c0000000-0000-4000-8000-000000000003"], skipped: [] };
      case "fulltext_files_import": fulltexts.rows.filter((r) => r.fulltext?.status === "retrieved").forEach((r) => { r.file = "received"; }); return { review_id: "r1", n_files: 2, n_new: 2, n_known: 0, rejected: [] };
      case "fulltext_received_remove": fulltexts.rows.filter((r) => r.file === "received").forEach((r) => { r.file = "ok"; }); return null;
      case "zotero_libraries": return [
        { library_type: "user", library_id: 0, name: "Meine Bibliothek", collections: [{ key: "COLL0001", name: "Migräne Review" }] },
        { library_type: "group", library_id: 4711, name: "AG Kopfschmerz", collections: [] },
      ];
      case "zotero_link": fulltexts.zotero = a.link as Record<string, unknown>; return null;
      case "zotero_suggestions": return fulltexts.rows.filter((r) => !r.fulltext).slice(0, 2).map((r, i) => ({
        record_id: r.record_id, title: r.title, authors: r.authors, year: r.year, item_key: `ITEM000${i}`, item_title: r.title,
        attachment_key: i === 0 ? "PDF00001" : null, basis: i === 0 ? "doi" : "title", similarity: 100,
      }));
      case "zotero_confirm": {
        const list = a.list as { record_id: string; item_key: string; attachment_key: string | null }[];
        list.forEach((item) => Object.assign(ftRowOf(item.record_id) ?? {}, item.attachment_key
          ? { fulltext: { ...fulltextOf(""), origin: "zotero", zotero_key: item.attachment_key }, zotero_item: item.item_key }
          : { zotero_item: item.item_key }));
        return { assigned: list.filter((item) => item.attachment_key).length, missing: [] };
      }
      case "chain_verify": return { n_events: 214, n_bad: 0, problems: [], ok: true };
      // Wie in der Brücke: Ein Skript kann den nächsten Pfad in `window.__ortPicks` legen.
      case "plugin:dialog|open": case "plugin:dialog|save": return (window as unknown as { __ortPicks?: string[] }).__ortPicks?.shift() ?? null;
      case "plugin:dialog|ask": return true;
      // `ask` und `confirm` schicken eine Meldung mit Knöpfen und vergleichen den gedrückten Knopf.
      case "plugin:dialog|message": {
        const buttons = a.buttons as string | Record<string, string | string[]> | undefined;
        if (buttons === "YesNo" || buttons === "YesNoCancel") return "Yes";
        if (buttons && typeof buttons === "object") {
          const custom = Object.values(buttons)[0];
          return Array.isArray(custom) ? custom[0] : custom;
        }
        return "Ok";
      }
      case "subsets_get": return subsetsView(String(a.stageId), records.length);
      case "ranking_set":
        rankingMethod = a.method === "off" ? null : String(a.method);
        rankingModel = a.method === "semantic" ? String(a.model) : null;
        rankingVectors = 0;
        rankingScored = 0;
        return rankingView();
      case "ranking_prior":
        rankingScored = Math.min(records.length, rankingScored + 2);
        return wait({ done: rankingScored, total: records.length, failed: [] }, 600);
      case "ranking_embed":
        rankingVectors = Math.min(records.length, rankingVectors + 3);
        return wait({ done: rankingVectors, total: records.length }, 400);
      case "ranking_get": return rankingView();
      case "ranking_stop":
        rankingStop = a.stop ? { reason: String(a.reason), n_seen: doneCount(), n_total: records.length, n_included: Math.ceil(doneCount() / 4), recall_at_least: 80, by: me.actor_id, at: new Date().toISOString() } : null;
        return rankingView();
      case "subsets_define": {
        const n = Number(a.n);
        if (n === 0) subsetState.delete(String(a.stageId));
        else subsetState.set(String(a.stageId), { rule: String(a.rule), seed: a.rule === "random" ? Number(a.seed ?? 4711) : null, people: Array.from({ length: n }, () => []), assigned: Array(n).fill(false) });
        return subsetsView(String(a.stageId), records.length);
      }
      case "subsets_assign": {
        const split = subsetState.get(String(a.stageId));
        for (const item of a.assignments as { subset: number; actors: string[] }[]) {
          if (!split) break;
          split.people[item.subset - 1] = item.actors;
          split.assigned[item.subset - 1] = item.actors.length > 0;
        }
        return subsetsView(String(a.stageId), records.length);
      }
      case "subsets_distribute": {
        const split = subsetState.get(String(a.stageId));
        const actors = a.actors as string[];
        const each = Math.min(2, actors.length);
        if (split) {
          split.people = split.people.map((_, k) => Array.from({ length: each }, (_, j) => actors[(k * each + j) % actors.length]));
          split.assigned = split.people.map(() => true);
        }
        return subsetsView(String(a.stageId), records.length);
      }
      case "subset_claim": {
        const split = subsetState.get(String(a.stageId));
        const at = Number(a.subset) - 1;
        if (split) split.people[at] = a.claimed ? [...split.people[at], me.actor_id] : split.people[at].filter((id) => id !== me.actor_id);
        return subsetsView(String(a.stageId), records.length);
      }
      case "return_export":
        return wait([{ actor_id: "leitung", name: "Mira Brandt", events: 12 }], 300);
      // Listen antworten wie der Kern leer, nie mit null.
      case "form_carry_sources": case "votes_carry_sources": return [];
      default: return null;
    }
  });
}

/** Nutzungszahlen; die Vorschau bietet sie nur mit `?usage` an. Die Bedingungen fragt sie nur mit `?terms`. */
const usage = { asked: false, installation: "", consents: { ping: false, figures: false, features: false } };
// Lernmodule (`learn.rs`): die Auswahl immer, das Panel mit `?learn` am ersten Review. Der Stand ist fest;
// nur der Vergleich mit der Referenz hakt seinen Schritt ab. Echt geprüft wird über die Entwicklungsbrücke.
const learning = new URLSearchParams(window.location.search).has("learn");
let learnEnded = false;
let learnNoted = false;
const learnModules = [
  {
    key: "quick", title: "Schnelles Review allein", minutes: 20, template: "state_of_the_art", handbook: "Lernmodul-Schnelles-Review",
    summary: "Du führst ein kleines Review von den Kriterien bis zum Bericht selbst durch: zwölf erfundene Einträge, zwei Trefferdateien und ein Ordner mit Volltexten.",
    goals: ["Kriterien veröffentlichen, eine Suche festhalten und Treffer einlesen", "Einträge nach Titel und Abstract und am Volltext entscheiden", "Volltexte zuordnen und Quellen mit einem Formular auswerten"],
    variants: [{ key: "alone", title: "Allein", description: "Du leitest das Review und entscheidest alles selbst." }],
  },
  {
    key: "scoping", title: "Scoping Review zu zweit", minutes: 35, template: "jbi_scoping", handbook: "Lernmodul-Scoping-Review-zu-zweit",
    summary: "Zwei Personen screenen verblindet, tauschen Pakete und Rückmeldungen und klären ihre Konflikte.",
    goals: ["Ein Mitglied aufnehmen und Pakete verteilen", "Verblindet screenen und die Übereinstimmung lesen", "Konflikte klären"],
    variants: [
      { key: "alone", title: "Allein mit Übungspartner", description: "Die App spielt die zweite Person und schreibt ihre Rückmeldungen." },
      { key: "lead", title: "Zu zweit, als Leitung", description: "Eine zweite Person macht an ihrem Rechner mit." },
      { key: "member", title: "Zu zweit, als eingeladenes Mitglied", joins: true, description: "Jemand anderes leitet. Schick deine Identitätsdatei und lies das Paket ein, das du bekommst." },
    ],
  },
];
function learnView() {
  const step = (id: string, chapter: string, title: string, done: boolean, place: object, text: string[], guidance: string | null = null) =>
    ({ id, chapter, title, done, place, text, why: "Jede veröffentlichte Fassung ist eine Version im Log; eine Stufe gilt immer mit der Fassung, mit der sie geöffnet wurde.", handbook: "Lernmodul-Schnelles-Review", guidance });
  const tab = (name: string) => ({ kind: "tab", tab: name, stage_id: null });
  const steps = [
    step("criteria", "setup", "Kriterien lesen und veröffentlichen", true, tab("criteria"), ["Öffne den Bereich „Kriterien“ und veröffentliche den Vorschlag."], "question"),
    step("search", "setup", "Suche festhalten", true, tab("search"), ["Lege unter „Suche“ eine Suche an."], "search"),
    step("import", "setup", "Beide Trefferdateien einlesen", true, tab("imports"), ["Lies „treffer-pubmed.ris“ und „treffer-scopus.ris“ aus dem Übungsordner ein."]),
    step("open_title_abstract", "screening", "Stufe „Titel/Abstract“ öffnen", true, tab("overview"), ["Öffne die Stufe im Bereich „Ablauf“."]),
    step("vote_title_abstract", "screening", "Alle 12 Einträge entscheiden", true, { kind: "stage", tab: null, stage_id: "s2" }, ["Entscheide jeden Eintrag mit I, E oder M."], "selection"),
    step("feedback_title_abstract", "screening", "Mit der Referenz vergleichen", learnNoted, { kind: "feedback", tab: null, stage_id: "s2" }, ["Öffne hier den Vergleich mit der Referenz. Er zeigt, wo deine Entscheidung abweicht, mit Kriterium und einem Satz dazu.", "Willst du eine Entscheidung ändern, geh zurück ins Screening; die Stufe ist noch offen."]),
    step("close_title_abstract", "screening", "Stufe schließen", false, { kind: "stage", tab: null, stage_id: "s2" }, ["Schließe die Stufe auf ihrer Seite."]),
    step("fulltexts", "fulltext", "Volltexte zuordnen", false, tab("fulltext"), ["Verknüpfe den Ordner „volltexte“ und bestätige die Vorschläge."]),
    step("report", "report", "Bericht ansehen und Methodentext speichern", false, tab("report"), ["Sieh dir das Flussdiagramm an und speichere den Methodentext."]),
  ];
  return {
    key: "quick", variant: "alone", title: "Schnelles Review allein", folder: "/Users/anna/Library/Application Support/org.openreviewtool.desktop/uebungen/r1", handbook: "Lernmodul-Schnelles-Review",
    chapters: [{ id: "setup", title: "Einrichten" }, { id: "screening", title: "Titel und Abstract" }, { id: "fulltext", title: "Volltexte" }, { id: "report", title: "Bericht und Nachweis" }],
    steps, current: steps.find((s) => !s.done)?.id ?? null, done: steps.filter((s) => s.done).length, total: steps.length,
    complete: steps.every((s) => s.done), partner: false,
    criteria_draft: null, feedback: [{ stage_id: "s2", name: "Titel/Abstract", ready: true }],
  };
}
const learnFeedback = {
  stage_id: "s2", stage: "Titel/Abstract", ready: true, agree: 2,
  rows: [
    { record_id: "rec3", title: "Bewegungspausen am Bildschirmarbeitsplatz: ein Editorial", mine: "include", reference: "exclude", agrees: false, code: "E3", criterion: "Kein Originalbeitrag", why: "Der Beitrag ist ein Editorial und berichtet keine eigenen Daten." },
    { record_id: "rec7", title: "Aktive Pausen bei Büroangestellten: eine Clusterstudie", mine: "exclude", reference: "include", agrees: false, code: "", criterion: "", why: "Population und Studienart passen; entschieden wird am Volltext." },
    { record_id: "rec1", title: "Kurze Bewegungspausen und Nackenbeschwerden im Büro", mine: "include", reference: "include", agrees: true, code: "", criterion: "", why: "" },
    { record_id: "rec2", title: "Bewegungspausen in der Grundschule", mine: "exclude", reference: "exclude", agrees: true, code: "E1", criterion: "Keine Büroangestellten", why: "" },
  ],
};

const termsMock = { due: new URLSearchParams(window.location.search).has("terms") };
function mockUsage() {
  const offered = new URLSearchParams(window.location.search).has("usage");
  const installation = usage.installation || "0".repeat(32);
  const who = { installation, version: "0.5.5-dev", system: "macos aarch64" };
  const json = (message: object) => JSON.stringify(message, null, 2);
  return {
    offered,
    asked: usage.asked,
    consents: usage.consents,
    installation: usage.installation,
    messages: [
      json({ kind: "start", ...who }),
      json({ kind: "session", ...who, minutes: 12, aiRequests: 3, aiRequestsBy: { local: { "qwen3.8:27b": 3 } }, documents: 1, decisions: 24 }),
      json({ kind: "features", ...who, used: { "did:voteCast": 24, "tab:criteria": 1, "tab:screening": 2 } }),
    ],
  };
}

function mockUpdate(isNews: boolean) {
  return {
    state: "newer",
    version: "0.4.1",
    notes: "### Neu\n\n- **Updates aus der App heraus:** Lamella meldet eine neue Version beim Start und installiert sie\n  auf Wunsch.\n- Ein Hinweis, wenn eine Version das Austauschformat ändert.\n\n### Behoben\n\n- Der Abgleich mit dem gemeinsamen Ordner läuft nicht mehr doppelt.",
    date: "2026-12-20",
    is_news: isNews,
    can_install: new URLSearchParams(window.location.search).get("update") !== "fest",
    changes_format: true,
  };
}
