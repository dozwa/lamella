// Screening in drei Spalten: Liste mit Filtern, Eintrag mit Entscheidung, Kriterien mit Erläuterung.
// Welche Filter in einer verblindeten Stufe gesperrt sind, sagt der Kern (`locked`); er weist sie auch ab.

import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Link, useParams } from "react-router-dom";

import { AiDialog, AiLine, AiState, requestId, suggestionLabel } from "./AiSuggestion";
import { api, canManage, canVote, errorText, FullText, ListOrder, MyVote, Progress, Vote, reasonsOf, RecordDetail, RecordFilter, RecordItem, RecordList, StageDetail, Suggestion, term, TextHits, EarlierDecision } from "./api";
import { syncIfLinked } from "./SharedFolder";
import { CriteriaView } from "./Criteria";
import { useHighlights } from "./highlights";
import { PdfView } from "./PdfView";
import { DECISION_LABEL, RecordView } from "./StagePages";
import { usePdfTerms, useThesaurus } from "./Thesaurus";
import { HelpButton } from "./Guidance";
import { FocusButton, useFocusMode } from "./focus";
import { formatNumber, t, tn, tx } from "./i18n";
import { useScreeningLayout, useSettings } from "./settings";
import { hits, shortcutLabel, typing } from "./shortcuts";
import { Banner, Empty, Icon, Kbd, Pill, Segmented, Why } from "./ui";

const PAGE = 200;
const DECISION_FILTERS: [string, string][] = [
  ["", t("Alle")],
  ["open", t("Offen")],
  ["todo", t("Für mich")],
  ["include", "Include"],
  ["maybe", "Maybe"],
  ["exclude", "Exclude"],
  ["conflict", t("Konflikt")],
];
const VOTE_FILTERS: Record<string, { label: string; min?: number; max?: number }> = {
  "": { label: t("beliebig viele Stimmen") },
  none: { label: t("keine Stimme"), max: 0 },
  min1: { label: t("mindestens 1 Stimme"), min: 1 },
  min2: { label: t("mindestens 2 Stimmen"), min: 2 },
  max1: { label: t("höchstens 1 Stimme"), max: 1 },
};
const LIST_ORDERS: [ListOrder, string][] = [
  ["position", t("Reihenfolge der Stufe")],
  ["title", t("Nach Titel")],
  ["author", t("Nach Autorin oder Autor")],
  ["year_desc", t("Nach Jahr, neueste zuerst")],
  ["year", t("Nach Jahr, älteste zuerst")],
];
const STATUS_LABEL: Record<string, string> = { disagreement: t("Konflikt"), needs_clarification: t("Nicht entscheidbar"), consensus: t("Konsens") };

/** Je Stufe eine eigene Instanz, damit Filter und Auswahl nicht von einer Stufe in die nächste wandern. */
/** Wie eine frühere Runde zu ihrer Entscheidung kam (`RecordDetail.earlier`). */
const EARLIER_TEXT: Record<EarlierDecision["how"], Parameters<typeof tx>[0]> = {
  consensus: "In „{stage}“: {decision} (Konsens).",
  lead: "In „{stage}“: {decision} (Entscheidung der Leitung).",
  votes: "In „{stage}“: {decision} (übereinstimmende Stimmen).",
  mine: "In „{stage}“ hast du {decision} gestimmt; die Runde kam zu keiner Entscheidung.",
};

export function ScreeningPage() {
  const { stageId = "" } = useParams();
  return <Screening key={stageId} />;
}

function Screening() {
  const { reviewId = "", stageId = "" } = useParams();
  const [detail, setDetail] = useState<StageDetail | null>(null);
  const [list, setList] = useState<RecordList | null>(null);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [record, setRecord] = useState<RecordItem | null>(null);
  const [myVote, setMyVote] = useState<MyVote | null>(null);
  const [fulltext, setFulltext] = useState<FullText | null>(null);
  // Bei „eine Stimme mit Prüfung“: der Ausschluss, den diese Person gerade prüft.
  const [verifying, setVerifying] = useState<Vote | null>(null);
  const [aiScreening, setAiScreening] = useState<RecordDetail["ai_screening"]>([]);
  // Was zum Eintrag in einer früheren Runde derselben Ebene entschieden wurde, etwa im Pilot.
  const [earlier, setEarlier] = useState<EarlierDecision[]>([]);
  const [termHits, setTermHits] = useState<TextHits | null>(null);
  const { glossary } = useThesaurus(reviewId);
  const [reading, setReading] = useState<"abstract" | "fulltext" | null>(null);
  const [primary, setPrimary] = useState<string | null>(null);
  const [reasons, setReasons] = useState<string[]>([]);
  const [note, setNote] = useState("");
  const [decision, setDecision] = useState("");
  const [person, setPerson] = useState("");
  const [voteCount, setVoteCount] = useState("");
  // Reihenfolge der Liste; „nächster Eintrag“ folgt ihr.
  const [sort, setSort] = useState<ListOrder>("position");
  const sortChosen = useRef(false);
  // Teilmenge: "" = alle, "mine" = die eigenen, sonst die Nummer. Wer Teilmengen hat, beginnt mit den eigenen.
  const [subset, setSubset] = useState("");
  const subsetChosen = useRef(false);
  const [keyword, setKeyword] = useState("");
  const [query, setQuery] = useState("");
  const [limit, setLimit] = useState(PAGE);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [last, setLast] = useState("");
  const [focus, setFocus] = useFocusMode();
  // Aufbau der Seite aus den Einstellungen (Projekt vor Programm); die Schalter hier ändern sie.
  const [layout, setLayout] = useScreeningLayout(reviewId);
  const pdfTerms = usePdfTerms(reviewId, stageId, glossary, layout.highlight);
  const settings = useSettings();
  const keys = settings.shortcuts;
  // Eingeschaltet auf diesem Rechner und von der Leitung im Review nicht abgeschaltet.
  const aiOn = settings.ai.enabled && (detail?.ai_allowed ?? false);
  // Der letzte eigene KI-Vorschlag zum offenen Eintrag und der Dialog dazu.
  const [suggestion, setSuggestion] = useState<Suggestion | null>(null);
  const [ai, setAi] = useState<AiState | null>(null);
  const showSource = layout.show_source;
  const showCriteria = layout.show_criteria;
  const setShowSource = (show_source: boolean) => setLayout({ show_source });
  const setShowCriteria = (show_criteria: boolean) => setLayout({ show_criteria });

  const filter = useCallback((): RecordFilter => {
    const votes = VOTE_FILTERS[voteCount] ?? {};
    return {
      decision: decision || null, person: person || null, votes_min: votes.min ?? null, votes_max: votes.max ?? null, keyword: keyword || null, query: query || null,
      sort, subset: subset && subset !== "mine" ? Number(subset) : null, mine: subset === "mine", limit,
    };
  }, [decision, person, voteCount, keyword, query, sort, subset, limit]);

  const show = useCallback((item: RecordItem | null, vote: MyVote | null) => {
    setRecord(item);
    setMyVote(vote);
    setPrimary(vote?.primary_reason ?? null);
    setReasons(vote?.reasons ?? []);
    setNote(vote?.note ?? "");
  }, []);

  // Ob es zum Eintrag einen Volltext oder schon einen KI-Vorschlag gibt, weiß nur der Kern.
  const recordId = record?.id;
  useEffect(() => {
    let stale = false;
    setFulltext(null);
    setVerifying(null);
    setAiScreening([]);
    setEarlier([]);
    setTermHits(null);
    setSuggestion(null);
    setAi(null);
    if (recordId) {
      api.record(reviewId, stageId, recordId).then((found) => {
        if (stale) return;
        setFulltext(found.fulltext);
        setVerifying(found.verifying);
        setAiScreening(found.ai_screening);
        setEarlier(found.earlier ?? []);
        setTermHits(found.hits);
        setSuggestion(found.my_suggestion);
      }).catch(() => undefined);
    }
    return () => {
      stale = true;
    };
  }, [reviewId, stageId, recordId]);
  const openRecord = useRef(recordId);
  // Kennung der laufenden KI-Anfrage; leer, wenn keine läuft oder sie abgebrochen wurde.
  const aiRequest = useRef("");
  openRecord.current = recordId;
  const loadFulltext = useCallback(() => api.readFulltext(reviewId, recordId ?? ""), [reviewId, recordId]);
  const mayMark = detail !== null && canVote(detail.role) && !detail.stage.closed;
  const marks = useHighlights(reviewId, fulltext?.status === "retrieved" ? recordId ?? null : null, mayMark ? stageId : null, setError);

  const select = useCallback(async (recordId: string) => {
    try {
      const found = await api.record(reviewId, stageId, recordId);
      show(found.record, found.my_vote);
    } catch (e) {
      setError(errorText(e));
    }
  }, [reviewId, stageId, show]);

  // Liste neu laden, wenn sich ein Filter ändert. Die Suche wartet kurz, bis nicht mehr getippt wird.
  useEffect(() => {
    let stale = false;
    const timer = setTimeout(async () => {
      try {
        const loaded = await api.records(reviewId, stageId, filter());
        if (stale) return;
        setList(loaded);
        if (!subsetChosen.current && loaded.my_subsets.length > 0) {
          subsetChosen.current = true;
          setSubset("mine");
        }
        // Gehört der offene Eintrag nicht zur gefilterten Liste, zeigt die Seite deren ersten. Ist die Liste
        // nur ein Ausschnitt, bleibt er stehen: Er kann weiter hinten liegen.
        const filtered = decision || person || voteCount || keyword || query || subset;
        const complete = loaded.items.length >= loaded.total;
        const open = openRecord.current;
        if (filtered && complete && open && loaded.items.length > 0 && !loaded.items.some((row) => row.id === open)) {
          select(loaded.items[0].id);
        }
      } catch (e) {
        if (!stale) setError(errorText(e));
      }
    }, query ? 200 : 0);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  }, [reviewId, stageId, filter, query, select, decision, person, voteCount, keyword, subset]);

  // Beim Öffnen: Stufe laden und mit dem nächsten offenen Eintrag beginnen.
  useEffect(() => {
    let stale = false;
    (async () => {
      try {
        const loaded = await api.stage(reviewId, stageId);
        // Hat die Leitung die Relevanzsortierung eingeschaltet, beginnt die Liste damit.
        const ranked = Boolean(loaded.ranking) && !sortChosen.current;
        const next = await api.next(reviewId, stageId, ranked ? "relevance" : undefined);
        if (stale) return;
        setDetail(loaded);
        if (ranked) setSort("relevance");
        setProgress(next.progress);
        show(next.record, null);
        // Wer bei „eine Stimme mit Prüfung“ nur Ausschlüsse prüft, sieht in der Liste zuerst nur diese.
        if (loaded.stage.decision_rule === "single_verified" && canVote(loaded.role) && next.progress.total < loaded.stage.n_records) setDecision("todo");
        // Mit gemeinsamem Ordner vor dem Abstimmen abgleichen: Hat die Leitung die Stufe inzwischen
        // geschlossen, soll das hier stehen, bevor weitere Stimmen verloren gehen.
        const synced = await syncIfLinked(reviewId).catch(() => null);
        if (stale || !synced?.received.some((r) => r.report.accepted > 0)) return;
        const [fresh, after] = await Promise.all([api.stage(reviewId, stageId), api.next(reviewId, stageId, ranked ? "relevance" : undefined)]);
        if (stale) return;
        setDetail(fresh);
        setProgress(after.progress);
      } catch (e) {
        if (!stale) setError(errorText(e));
      }
    })();
    return () => {
      stale = true;
    };
  }, [reviewId, stageId, show]);

  /** Nach einer Entscheidung: nächster Eintrag der Liste hinter dem aktuellen, der meine Stimme noch braucht,
   *  sonst der nächste der Stufe. Was die Stufe braucht, entscheidet der Kern nach ihrer Auswahlregel. */
  const advance = useCallback(async (votedId: string) => {
    const [loaded, next] = await Promise.all([api.records(reviewId, stageId, filter()), api.next(reviewId, stageId, sort)]);
    const rows = loaded.items;
    const at = rows.findIndex((r) => r.id === votedId);
    // Steht der Filter auf einer fremden Teilmenge, will die Stufe dort keine Stimme von mir; wer sie
    // trotzdem bewertet, bekommt den nächsten Eintrag dieser Teilmenge ohne eigene Stimme.
    const foreign = subset !== "" && subset !== "mine" && !loaded.my_subsets.includes(Number(subset));
    const following = at >= 0 ? rows.slice(at + 1).find((r) => r.wants_my_vote || (foreign && !r.my_decision)) : undefined;
    setList(loaded);
    setProgress(next.progress);
    if (following) await select(following.id);
    else show(next.record, null);
  }, [reviewId, stageId, filter, sort, subset, select, show]);

  // Läuft das Speichern noch, gilt eine weitere Taste nicht: Der nächste Eintrag steht noch nicht da, und
  // niemand soll über einen Eintrag abstimmen, den er nicht gesehen hat. Das sagt die Seite aber, statt die
  // Taste still zu verschlucken. Die Sperre ist ein Ref, damit zwei Tasten im selben Augenblick nicht beide gelten.
  const sending = useRef(false);
  const send = useCallback(async (action: (recordId: string) => Promise<void>, label: string) => {
    if (!record) return;
    if (sending.current) {
      setError(t("Die letzte Entscheidung wurde noch gespeichert. Diese Eingabe gilt nicht; gib sie für den Eintrag, der jetzt offen ist, noch einmal."));
      return;
    }
    sending.current = true;
    setBusy(true);
    setError("");
    try {
      await action(record.id);
      setLast(label);
      await advance(record.id);
    } catch (e) {
      setError(errorText(e));
    } finally {
      sending.current = false;
      setBusy(false);
    }
  }, [record, advance]);

  const required = detail?.stage.reason_required ?? false;
  const reasonList = useMemo(() => (detail ? reasonsOf(detail.criteria) : []), [detail]);

  const vote = useCallback((choice: string) => {
    if (choice === "exclude" && required && !primary) {
      setError(t("In dieser Stufe braucht jeder Ausschluss genau einen Hauptgrund. Wähle ihn mit den Tasten 1 bis 9."));
      return;
    }
    const excluded = choice === "exclude";
    const label = excluded && primary ? `${DECISION_LABEL[choice]}, ${primary}` : DECISION_LABEL[choice];
    send((id) => api.vote(reviewId, stageId, id, choice, excluded ? primary : null, excluded ? reasons : [], note), label);
  }, [send, reviewId, stageId, primary, reasons, note, required]);

  // KI-Vorschlag einholen. Kommt die Antwort, steht sie schon im Log; der Dialog zeigt sie nur.
  const askAi = useCallback(async () => {
    if (!recordId || busy) return;
    setError("");
    setAi({ step: "loading", recordId });
    // Die Antwort gilt dem Eintrag, zu dem gefragt wurde; ist inzwischen ein anderer offen, verfällt sie hier.
    const id = requestId();
    aiRequest.current = id;
    const still = (current: AiState | null) => aiRequest.current === id && current?.step === "loading" && current.recordId === recordId;
    try {
      const found = await api.aiSuggest(reviewId, stageId, recordId, id);
      // Abgebrochen: Die Antwort ist verworfen und steht nicht im Log.
      if (aiRequest.current !== id) return;
      if (openRecord.current === recordId) setSuggestion(found.suggestion);
      setAi((current) => (still(current) ? { step: "done", recordId, suggestion: found.suggestion, prompt: found.prompt } : current));
    } catch (e) {
      setAi((current) => (still(current) ? { step: "error", recordId, text: errorText(e) } : current));
    }
  }, [reviewId, stageId, recordId, busy]);

  /** Übernehmen: vermerken und mit dem Vorschlag abstimmen. Der Grund wird Hauptgrund, wenn die Stufe einen verlangt. */
  const acceptAi = useCallback((found: Suggestion) => {
    const excluded = found.suggested === "exclude";
    setAi(null);
    // Erst die Stimme, dann der Vermerk: Scheitert die Stimme (Stufe inzwischen geschlossen, Grund ungültig),
    // steht sonst „übernommen“ im Log, ohne dass es eine Stimme gibt.
    send(async (id) => {
      await api.vote(reviewId, stageId, id, found.suggested, excluded && required ? found.reason : null, excluded && !required && found.reason ? [found.reason] : [], note);
      await api.aiResolve(reviewId, stageId, id, found.id, "accepted");
    }, t("{label} (KI-Vorschlag übernommen)", { label: suggestionLabel(found) }));
  }, [send, reviewId, stageId, required, note]);

  /** Ablehnen: vermerken, der Eintrag bleibt offen. */
  const declineAi = useCallback((found: Suggestion) => {
    setAi(null);
    if (!recordId) return;
    api.aiResolve(reviewId, stageId, recordId, found.id, "declined")
      .then(() => setSuggestion((current) => (current?.id === found.id ? { ...current, outcome: "declined" } : current)))
      .catch((e) => setError(errorText(e)));
  }, [reviewId, stageId, recordId]);

  const toggleReason = useCallback((code: string) => {
    setError("");
    if (required) setPrimary((current) => (current === code ? null : code));
    else setReasons((current) => (current.includes(code) ? current.filter((r) => r !== code) : [...current, code]));
  }, [required]);

  // Tastatur: Entscheiden und Blättern mit den Kürzeln aus den Einstellungen (anfangs i, e, m und j, k);
  // 1–9 wählen den Grund. Beim Tippen in einem Feld gelten nur Kürzel mit Strg oder Befehlstaste.
  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      if (!detail) return;
      const choice = hits(event, keys.include) ? "include" : hits(event, keys.exclude) ? "exclude" : hits(event, keys.maybe) ? "maybe" : null;
      if (choice) {
        event.preventDefault();
        // Eine gehaltene Taste wiederholt sich: Ohne diese Zeile stimmte sie nach dem Speichern gleich über
        // den nächsten Eintrag ab, den noch niemand gelesen hat.
        if (event.repeat) return;
        if (canVote(detail.role) && !detail.stage.closed) vote(choice);
        return;
      }
      if (hits(event, keys.ai)) {
        event.preventDefault();
        if (event.repeat) return;
        if (aiOn && canVote(detail.role) && !detail.stage.closed) askAi();
        return;
      }
      const forward = hits(event, keys.next);
      if (forward || hits(event, keys.previous)) {
        event.preventDefault();
        const rows = list?.items ?? [];
        const at = rows.findIndex((r) => r.id === record?.id);
        const row = rows[forward ? at + 1 : Math.max(at - 1, 0)];
        if (row) select(row.id);
        return;
      }
      if (typing(event) || event.ctrlKey || event.metaKey || event.altKey) return;
      const reason = reasonList[Number(event.key) - 1];
      if (reason) toggleReason(reason.code);
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [vote, toggleReason, detail, reasonList, list, record, select, keys, aiOn, askAi]);

  if (!detail) return error ? <Banner kind="error">{error}</Banner> : null;
  const { stage, criteria } = detail;
  const records = term(detail.terms, "records", t("Einträge"));
  const locked = new Set(list?.locked ?? []);
  const voters = detail.members.filter((m) => canVote(m.role));
  const mayVote = canVote(detail.role) && !stage.closed;
  // Bekommt diese Person nicht alles vorgelegt (Prüfung von Ausschlüssen, Teilmengen), gibt es den Filter „Für mich“.
  const partial = mayVote && progress !== null && progress.total < stage.n_records;
  // Liegt der offene Eintrag in einer Teilmenge, die nicht meine ist, sagt die Seite das vor der Stimme.
  const openRow = list?.items.find((r) => r.id === record?.id);
  const foreignSubset = mayVote && list && list.subsets > 0 && openRow?.subset != null && !list.my_subsets.includes(openRow.subset) ? openRow.subset : null;
  const hasFulltext = fulltext?.status === "retrieved";
  // In Stufen mit Pflichtgrund (Volltext) steht die PDF vorn, sonst der Abstract.
  const showFulltext = hasFulltext && (reading ?? (stage.reason_required ? "fulltext" : "abstract")) === "fulltext";
  const pct = progress ? Math.round((progress.done / Math.max(progress.total, 1)) * 100) : 0;

  return (
    <div className={`screening${showCriteria ? "" : " no-criteria"}${layout.show_list ? "" : " no-list"}${layout.highlight ? "" : " no-highlight"}`}>
      <div className="screening-top">
        <Link to={`/reviews/${reviewId}`} className="back-link"><Icon name="back" size={14} /> {t("Review")}</Link>
        <div className="screening-title">
          <strong title={stage.name}>{stage.name}</strong>
          {stage.blind_active && <Pill tone="violet"><Icon name="lock" size={11} /> {t("verblindet")}</Pill>}
          {stage.closed && <Pill>{t("geschlossen")}</Pill>}
        </div>
        <span className="screening-tools">
          <span className="screening-count">{progress ? `${progress.done} / ${progress.total}` : ""}</span>
          <Link className="button ghost focus-hide" to={`/reviews/${reviewId}/stages/${stageId}`} title={t("Übereinstimmung, Klärung und Abschluss der Stufe")}><Icon name="chart" size={14} /> {t("Auswertung")}</Link>
          <FocusButton on={focus} onChange={setFocus} />
          <button className="ghost focus-hide" aria-pressed={layout.show_list} onClick={() => setLayout({ show_list: !layout.show_list })} title={t("Liste ein- oder ausblenden")}><Icon name="stack" size={14} /> {t("Liste")}</button>
          <button className="ghost focus-hide" aria-pressed={showCriteria} onClick={() => setShowCriteria(!showCriteria)} title={t("Kriterien ein- oder ausblenden")}><Icon name="list" size={14} /> {t("Kriterien")}</button>
          <span className="focus-hide"><HelpButton reviewId={reviewId} station={stage.station} context={stage.name} /></span>
        </span>
      </div>
      <div className="progress-line"><span style={{ width: `${pct}%` }} /></div>
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      {ai && (
        <AiDialog
          reviewId={reviewId}
          state={ai}
          model={settings.ai.model}
          reasons={reasonList}
          required={required}
          busy={busy}
          onAccept={acceptAi}
          onDecline={declineAi}
          onClose={() => {
            // Schließen, während die KI noch rechnet, bricht ab: Die Antwort wird verworfen.
            if (ai.step === "loading" && aiRequest.current) api.aiCancel(aiRequest.current).catch(() => undefined);
            aiRequest.current = "";
            setAi(null);
          }}
          onRetry={askAi}
        />
      )}

      <div className="screening-columns">
        <aside className="screening-list" aria-label={t("Liste der {records}", { records })}>
          <div className="filters">
            <input type="search" value={query} onChange={(e) => { setQuery(e.target.value); setLimit(PAGE); }} placeholder={t("In Titel und Abstract suchen")} aria-label={t("Suche")} />
            <div className="filter-chips" role="group" aria-label={t("Entscheidung")}>
              {DECISION_FILTERS.filter(([value]) => value !== "todo" || partial || decision === "todo").map(([value, label]) => {
                const off = value === "conflict" && locked.has("conflict");
                return (
                  <button key={value} className={`chip toggle${decision === value ? " active" : ""}`} aria-pressed={decision === value} disabled={off} title={off ? t("Erst nach dem Entblinden") : undefined} onClick={() => { setDecision(value); setLimit(PAGE); }}>
                    {off && <Icon name="lock" size={10} />} {label}
                  </button>
                );
              })}
            </div>
            <select value={person} onChange={(e) => { setPerson(e.target.value); setLimit(PAGE); }} disabled={locked.has("person")} aria-label={t("Person")}>
              <option value="">{t("Meine Stimmen")}</option>
              {voters.filter((m) => !m.is_me).map((m) => <option key={m.actor_id} value={m.actor_id}>{t("Stimmen von {name}", { name: m.name })}</option>)}
            </select>
            <select value={voteCount} onChange={(e) => { setVoteCount(e.target.value); setLimit(PAGE); }} disabled={locked.has("votes")} aria-label={t("Zahl der Stimmen")}>
              {Object.entries(VOTE_FILTERS).map(([value, f]) => <option key={value} value={value}>{f.label}</option>)}
            </select>
            {list && list.subsets > 0 && (
              <select value={subset} onChange={(e) => { subsetChosen.current = true; setSubset(e.target.value); setLimit(PAGE); }} aria-label={t("Teilmenge")}>
                <option value="">{t("Alle Teilmengen")}</option>
                <option value="mine" disabled={list.my_subsets.length === 0}>{t("Meine Teilmengen")}</option>
                {Array.from({ length: list.subsets }, (_, i) => i + 1).map((k) => (
                  <option key={k} value={String(k)}>{list.my_subsets.includes(k) ? t("Teilmenge {n} (meine)", { n: k }) : t("Teilmenge {n}", { n: k })}</option>
                ))}
              </select>
            )}
            <select value={sort} onChange={(e) => { sortChosen.current = true; setSort(e.target.value as ListOrder); setLimit(PAGE); }} aria-label={t("Sortierung")}>
              {detail?.ranking && <option value="relevance">{t("Nach Relevanz")}</option>}
              {LIST_ORDERS.map(([value, label]) => <option key={value} value={value}>{label}</option>)}
            </select>
            {locked.size > 0 && <small className="locked-hint"><Icon name="lock" size={11} /> {t("Verblindet: Konflikt, Person und Zahl der Stimmen sind gesperrt.")}</small>}
            {list && list.keywords.length > 0 && (
              <div className="filter-chips" role="group" aria-label={t("Schlagwörter")}>
                {list.keywords.map((k) => (
                  <button key={`${k.kind}-${k.keyword}`} className={`chip toggle kw-${k.kind}${keyword === k.keyword ? " active" : ""}`} aria-pressed={keyword === k.keyword} onClick={() => { setKeyword(keyword === k.keyword ? "" : k.keyword); setLimit(PAGE); }}>
                    {k.keyword} <span className="count">{k.n}</span>
                  </button>
                ))}
              </div>
            )}
          </div>
          <p className="list-count">{list ? `${formatNumber(list.total)} ${records}` : ""}</p>
          <ol className="record-list">
            {list?.items.map((r) => (
              <li key={r.id}>
                <button className={`record-row${record?.id === r.id ? " current" : ""}`} aria-current={record?.id === r.id} onClick={() => select(r.id)}>
                  <span className={`dot d-${r.my_decision ?? "open"}`} title={r.my_decision ? t("Deine Stimme: {decision}", { decision: DECISION_LABEL[r.my_decision] ?? r.my_decision }) : t("Noch nicht bewertet")} />
                  <span className="record-row-text">
                    <span className="record-row-title">{r.title || t("(ohne Titel)")}</span>
                    <small>
                      {[r.year, list.subsets > 0 && r.subset !== null && subset === "" ? t("Teilmenge {n}", { n: r.subset }) : null, r.n_votes !== null ? tn("{n} Stimme", "{n} Stimmen", r.n_votes) : null, r.status ? STATUS_LABEL[r.status] : null].filter(Boolean).join(", ")}
                    </small>
                  </span>
                </button>
              </li>
            ))}
          </ol>
          {list && list.total > list.items.length && <button className="ghost more" onClick={() => setLimit(limit + PAGE)}>{t("Weitere laden")}</button>}
          {list && list.total === 0 && <p className="muted list-empty">{t("Kein Eintrag passt zu den Filtern.")}</p>}
        </aside>

        <section className="screening-main">
          {!record && (
            <Empty icon="check" title={stage.closed ? t("Diese Stufe ist geschlossen") : t("Alles bewertet")}>
              {stage.closed
                ? t("Einträge lassen sich über die Liste weiter ansehen.")
                : canManage(detail.role)
                  ? t("Liegen die Rückmeldungen des Teams vor, liest du sie unter „Austausch“ ein und klärst die Abweichungen in der Auswertung der Stufe.")
                  : t("Speichere im Review unter „Austausch“ eine Rückmeldung und schick sie an die Leitung.")}
              <div>
                <Link className="button primary" to={canManage(detail.role) ? `/reviews/${reviewId}/stages/${stageId}` : `/reviews/${reviewId}?tab=exchange`}>
                  {canManage(detail.role) ? t("Zur Auswertung") : t("Zum Austausch")}
                </Link>
              </div>
            </Empty>
          )}
          {record && (
            <>
              {hasFulltext && (
                <div className="reading-switch">
                  <Segmented<"abstract" | "fulltext">
                    label={t("Ansicht")}
                    value={showFulltext ? "fulltext" : "abstract"}
                    onChange={setReading}
                    options={[{ value: "abstract", label: t("Titel und Abstract") }, { value: "fulltext", label: t("Volltext") }]}
                  />
                  {showFulltext && <span className="reading-title" title={record.title}>{record.title}</span>}
                </div>
              )}
              <div className="record-context">
              {verifying && !myVote && (
                <p className="my-vote verify-hint">
                  <Icon name="eye" size={12} />{" "}
                  {tx(verifying.decision === "exclude" || verifying.decision === "maybe"
                    ? "Du prüfst einen Ausschluss: {name} hat diesen Eintrag ausgeschlossen{reason}. Schließt du ihn auch aus, gilt der Ausschluss; sonst geht der Eintrag in die Klärung."
                    : "Der Eintrag gehört zur Prüfmenge: {name} hat ihn eingeschlossen{reason}. Entscheidest du gleich, gilt das; sonst geht der Eintrag in die Klärung.", {
                    name: <strong>{verifying.name}</strong>,
                    reason: [verifying.primary_reason, ...verifying.reasons].filter(Boolean).length > 0 || verifying.note
                      ? ` (${[[verifying.primary_reason, ...verifying.reasons].filter(Boolean).join(", "), verifying.note].filter(Boolean).join("; ")})`
                      : "",
                  })}
                </p>
              )}
              {earlier.map((e) => (
                <p key={e.stage_id} className="my-vote">
                  <Icon name="flag" size={12} />{" "}
                  {tx(EARLIER_TEXT[e.how], { stage: e.stage, decision: <strong>{DECISION_LABEL[e.decision] ?? e.decision}</strong> })}
                </p>
              ))}
              {aiScreening.map((a, i) => (
                <p key={i} className="my-vote verify-hint">
                  <Icon name="spark" size={12} />{" "}
                  {tx("KI-Screening außerhalb der App ({model}): {decision}. Es zählt nicht als Stimme.", {
                    model: [a.model, a.prompt].filter(Boolean).join(", "),
                    decision: <strong>{a.decision === "include" ? t("schließt ein") : t("schließt aus")}</strong>,
                  })}
                </p>
              ))}
              {canManage(detail.role) && !stage.closed && !stage.blind_active && (
                <LeadDecision
                  reviewId={reviewId}
                  stageId={stageId}
                  recordId={record.id}
                  reasons={reasonList.map((r) => r.code)}
                  required={stage.reason_required}
                  onDone={() => void advance(record.id).catch((e) => setError(errorText(e)))}
                />
              )}
              {foreignSubset !== null && (
                <p className="my-vote verify-hint">
                  <Icon name="people" size={12} />{" "}
                  {t("Dieser Eintrag liegt in Teilmenge {n}, nicht in deinen. Deine Stimme gilt trotzdem und zählt zu deinem Fortschritt.", { n: foreignSubset })}
                </p>
              )}
              </div>
              {fulltext?.status === "unavailable" && <p className="reading-note">{t("Volltext nicht beschaffbar: {reason}", { reason: fulltext.reason ?? "" })}</p>}
              {showFulltext ? (
                <PdfView key={record.id} reviewId={reviewId} load={loadFulltext} marks={marks} terms={pdfTerms} onExternal={() => api.openFulltext(reviewId, record.id).catch((e) => setError(errorText(e)))} />
              ) : (
                <div className="reading">
                  <RecordView record={record} hits={termHits} glossary={glossary} large showSource={showSource} />
                  <button className="link source-toggle" onClick={() => setShowSource(!showSource)}>
                    {showSource ? t("Autoren und Zeitschrift ausblenden") : t("Autoren und Zeitschrift einblenden")}
                  </button>
                </div>
              )}
              {mayVote && (
                <div className={showFulltext ? "decision-dock compact" : "decision-dock"}>
                  {myVote && (
                    <p className="my-vote">
                      {myVote.primary_reason
                        ? tx("Deine Stimme: {decision}, Hauptgrund {reason}. Eine neue Entscheidung ersetzt sie; die alte bleibt im Log.", {
                            decision: <strong>{DECISION_LABEL[myVote.decision] ?? myVote.decision}</strong>,
                            reason: myVote.primary_reason,
                          })
                        : tx("Deine Stimme: {decision}. Eine neue Entscheidung ersetzt sie; die alte bleibt im Log.", {
                            decision: <strong>{DECISION_LABEL[myVote.decision] ?? myVote.decision}</strong>,
                          })}
                    </p>
                  )}
                  {reasonList.length > 0 && (
                    <div className="reasons" role="group" aria-label={required ? t("Hauptgrund für den Ausschluss") : t("Ausschlussgründe")}>
                      {reasonList.map((reason, i) => {
                        const on = required ? primary === reason.code : reasons.includes(reason.code);
                        return (
                          <button key={reason.code} className={`chip toggle ${on ? "on" : ""}`} aria-pressed={on} onClick={() => toggleReason(reason.code)} title={[reason.text, reason.note].filter(Boolean).join(" – ")}>
                            {i < 9 && <Kbd>{i + 1}</Kbd>} <strong>{reason.code}</strong> <span className="reason-text">{reason.text}</span>
                          </button>
                        );
                      })}
                    </div>
                  )}
                  {required && <p className="reason-hint">{primary ? t("Hauptgrund für den Ausschluss: {reason}", { reason: primary }) : showFulltext ? t("Ausschluss: erst den Hauptgrund wählen.") : t("Ein Ausschluss braucht in dieser Stufe genau einen Hauptgrund.")}</p>}
                  <div className="dock-row">
                    <input className="note" value={note} onChange={(e) => setNote(e.target.value)} placeholder={t("Notiz (optional)")} aria-label={t("Notiz")} />
                    <button className="ghost" disabled={busy} onClick={() => send((id) => api.flag(reviewId, stageId, id, note), t("Zur Klärung"))} title={t("Nicht entscheidbar, zur Klärung geben")}>
                      <Icon name="flag" size={14} /> <span className="dock-label">{t("Zur Klärung")}</span>
                    </button>
                    {aiOn && (
                      <button className="ghost" disabled={busy} onClick={askAi} title={t("Vorschlag der KI zu diesem Eintrag einholen")}>
                        <Icon name="spark" size={14} /> <span className="dock-label">{t("KI-Vorschlag")}</span> {keys.ai && <Kbd>{shortcutLabel(keys.ai)}</Kbd>}
                      </button>
                    )}
                  </div>
                  <div className="vote-buttons">
                    <button className={`vote vote-include${myVote?.decision === "include" ? " chosen" : ""}`} aria-pressed={myVote?.decision === "include"} disabled={busy} onClick={() => vote("include")}>
                      <Icon name="check" /> Include {keys.include && <Kbd>{shortcutLabel(keys.include)}</Kbd>}
                    </button>
                    <button className={`vote vote-maybe${myVote?.decision === "maybe" ? " chosen" : ""}`} aria-pressed={myVote?.decision === "maybe"} disabled={busy} onClick={() => vote("maybe")}>
                      <Icon name="help" /> Maybe {keys.maybe && <Kbd>{shortcutLabel(keys.maybe)}</Kbd>}
                    </button>
                    <button className={`vote vote-exclude${myVote?.decision === "exclude" ? " chosen" : ""}`} aria-pressed={myVote?.decision === "exclude"} disabled={busy || (required && !primary)} onClick={() => vote("exclude")}>
                      <Icon name="x" /> Exclude {keys.exclude && <Kbd>{shortcutLabel(keys.exclude)}</Kbd>}
                    </button>
                  </div>
                  {suggestion && <AiLine suggestion={suggestion} onShow={() => setAi({ step: "done", recordId: record.id, suggestion })} />}
                  {last && <p className="last-vote">{t("Voriger Eintrag gespeichert: {label}", { label: last })}</p>}
                </div>
              )}
            </>
          )}
        </section>

        {showCriteria && (
          <aside className="screening-criteria" aria-label={t("Kriterien")}>
            <h2>{t("Kriterien")} <small>{t("Version {version}", { version: criteria.version })}</small></h2>
            {detail.newer_criteria && <p className="criteria-newer">{t("Es gibt eine neuere Version. Sie gilt ab der nächsten Stufe; diese Stufe bleibt bei Version {version}.", { version: criteria.version })}</p>}
            <CriteriaView criteria={criteria} schema={detail.criteria_schema} />
          </aside>
        )}
      </div>
    </div>
  );
}

/** Entscheid der Leitung zu einem Eintrag, auch ohne Konflikt; braucht eine Begründung. */
function LeadDecision({ reviewId, stageId, recordId, reasons, required, onDone }: {
  reviewId: string;
  stageId: string;
  recordId: string;
  reasons: string[];
  required: boolean;
  onDone: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [decision, setDecision] = useState<"include" | "exclude">("include");
  const [reason, setReason] = useState("");
  const [note, setNote] = useState("");
  const [error, setError] = useState("");
  useEffect(() => {
    setOpen(false);
    setDecision("include");
    setReason("");
    setNote("");
    setError("");
  }, [recordId]);
  if (!open) {
    return (
      <p className="my-vote">
        <button className="link-button" onClick={() => setOpen(true)}>{t("Entscheid der Leitung…")}</button>
      </p>
    );
  }
  async function save() {
    setError("");
    try {
      await api.consensus(reviewId, stageId, recordId, decision, decision === "exclude" && reason ? reason : null, true, note);
      setOpen(false);
      onDone();
    } catch (e) {
      setError(errorText(e));
    }
  }
  return (
    <div className="lead-decision">
      <span className="inline-actions">
        <select value={decision} onChange={(e) => setDecision(e.target.value as "include" | "exclude")}>
          <option value="include">Include</option>
          <option value="exclude">Exclude</option>
        </select>
        {decision === "exclude" && reasons.length > 0 && (
          <select value={reason} onChange={(e) => setReason(e.target.value)}>
            <option value="">{required ? t("Hauptgrund wählen") : t("ohne Grund")}</option>
            {reasons.map((r) => <option key={r} value={r}>{r}</option>)}
          </select>
        )}
        <input value={note} onChange={(e) => setNote(e.target.value)} placeholder={t("Begründung, steht im Log")} />
        <button onClick={() => setOpen(false)}>{t("Abbrechen")}</button>
        <Why when={!note.trim()}>{t("Die Begründung fehlt.")}</Why>
        <button className="primary" onClick={save} disabled={!note.trim()}>{t("Festlegen")}</button>
      </span>
      <small className="muted">{t("Gilt als Klärung: Die Entscheidung steht fest, gleich wie die Stimmen lauten. Der Methodentext zählt sie eigens.")}</small>
      {error && <Banner kind="error">{error}</Banner>}
    </div>
  );
}
