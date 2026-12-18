import React, { useEffect, useRef, useState } from "react";
import { Link, useLocation, useNavigate, useParams, useSearchParams } from "react-router-dom";
import { open, save } from "@tauri-apps/plugin-dialog";

import {
  api,
  BUNDLE_FILTER,
  LessonView,
  RecordMatch,
  Roles,
  TABLE_FILTER,
  canManage,
  canVote,
  ChainReport,
  CONFLICT_LABEL,
  errorText,
  gateText,
  importSummary,
  Member,
  ORIGIN_LABEL,
  reasonsOf,
  ReviewDetail,
  FullTextOverview,
  RULE_LABEL,
  safeFileName,
  Form,
  SchemaElement,
  Search,
  Stage,
  StageDefaults,
  StageParams,
  Station,
  StationCheck,
  SyncReport,
  term,
  counted,
} from "./api";
import { CriteriaEditor, CriteriaView } from "./Criteria";
import { Experimental, ManualRecordDialog, TakeOverButtons, TOOL_LABEL } from "./Library";
import { ThesaurusTab, useThesaurus } from "./Thesaurus";
import { Duplicates } from "./Duplicates";
import { FormsTab } from "./Forms";
import { FullTextTab } from "./FullTexts";
import { GuidanceTab, HelpButton } from "./Guidance";
import { capital, formatNumber, t, tn, tx } from "./i18n";
import { folder, inFolder, practiceFolder, saveProjectSettings, useProjectSettings } from "./settings";
import { ProjectSettingsTab } from "./SettingsPage";
import { RegistrationTab } from "./Registration";
import { RolesPicker, RulesGroup } from "./Rules";
import { ReportTab } from "./Report";
import { SourcesTab } from "./Sources";
import { searchName, SearchTab } from "./Search";
import { distribute, SharedFolderGroup, syncIfLinked, syncSummary } from "./SharedFolder";
import { TimestampsGroup } from "./Timestamps";
import { SUBSET_RULES } from "./Subsets";
import { inFlowOrder, isReviewTab, REVIEW_TABS, ReviewTab, ROLE_LABEL, useRefreshSidebar, useShareTerms } from "./shared";
import { Avatar, Banner, Empty, Group, Icon, PageHeader, Pill, Row, Stat, Why } from "./ui";

const IMPORT_STATUS: Record<string, string> = { running: t("läuft"), done: t("fertig"), failed: t("fehlgeschlagen") };

type Tab = ReviewTab;

export function stageState(stage: Stage): string {
  if (stage.closed) return t("Geschlossen");
  if (stage.blind_active) return t("Verblindet");
  return stage.blind ? t("Entblindet") : t("Offen");
}

export function ReviewPage() {
  const { reviewId = "" } = useParams();
  const location = useLocation();
  const refreshSidebar = useRefreshSidebar();
  const [review, setReview] = useState<ReviewDetail | null>(null);
  const shareTerms = useShareTerms();
  const [params, setParams] = useSearchParams();
  const wanted = params.get("tab");
  const tab: Tab = isReviewTab(wanted) ? wanted : "overview";
  // `origin` belegt in Suche und Import die Herkunft vor (Sprung von der Station „Zitationssuche“).
  const setTab = (next: Tab, origin?: string) => setParams(next === "overview" ? {} : origin ? { tab: next, origin } : { tab: next });
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  // Meldungen gehören zum Bereich, in dem sie entstanden.
  useEffect(() => setNotice(""), [tab]);

  // Ergebnis des letzten Abgleichs mit dem gemeinsamen Ordner, für den Bereich „Austausch“.
  const [shared, setShared] = useState<SyncReport | null>(null);
  const archived = useProjectSettings(reviewId ?? "")?.project.archived ?? false;

  async function load() {
    try {
      const loaded = await api.review(reviewId);
      setReview(loaded);
      shareTerms(reviewId, loaded.workflow.terms, inFlowOrder(loaded));
    } catch (e) {
      setError(errorText(e));
    }
  }
  useEffect(() => {
    setReview(null);
    // Der Assistent zum Anlegen reicht mit, was beim Import oder beim Team nicht geklappt hat.
    const problems = (location.state as { problems?: string[] } | null)?.problems;
    setError(problems?.length ? t("Das Review ist angelegt, aber nicht alles hat geklappt: {problems}", { problems: problems.join(", ") }) : "");
    setNotice("");
    setShared(null);
    // Mit verknüpftem Ordner gleicht das Öffnen ab; ein Fehler dabei hält niemanden auf.
    let current = true;
    load()
      .then(() => syncIfLinked(reviewId))
      .then(async (report) => {
        if (!current || !report) return;
        setShared(report);
        // Gemeldet wird nur, was sich geändert hat oder Aufmerksamkeit braucht.
        const news = report.received.some((r) => r.report.accepted + r.report.records_added + r.report.rejected.length + (r.report.late?.length ?? 0) > 0);
        if (!news && report.unreadable.length === 0) return;
        setNotice(syncSummary(report));
        await load();
        refreshSidebar();
      })
      .catch((e) => current && setError(t("Der Abgleich mit dem gemeinsamen Ordner ist nicht gelungen: {error}", { error: errorText(e) })));
    return () => {
      current = false;
    };
  }, [reviewId]);

  async function run(action: () => Promise<string | void>, done = "") {
    setError("");
    setNotice("");
    try {
      const message = await action();
      setNotice(message || done);
      await load();
      refreshSidebar();
    } catch (e) {
      setError(errorText(e));
    }
  }

  if (!review) return error ? <Banner kind="error">{error}</Banner> : null;
  const unique = review.n_records - review.n_duplicates;

  return (
    <>
      <PageHeader
        title={review.title}
        subtitle={
          <>
            <Pill>{ROLE_LABEL[review.role] ?? review.role}</Pill>
            <span>{review.workflow.template_name}</span>
            <span>{formatNumber(unique)} {term(review.workflow.terms, "records", t("Einträge"))}</span>
            {review.n_duplicates > 0 && <span>{tn("{n} Dublette", "{n} Dubletten", review.n_duplicates)}</span>}
            <span>{tn("{n} Mitglied", "{n} Mitglieder", review.members.length)}</span>
            <span>{t("Kriterien v{version}", { version: review.criteria.version })}</span>
          </>
        }
        help={tab !== "guidance" && (
          <HelpButton reviewId={review.id} area={tab === "thesaurus" ? "criteria" : tab} context={REVIEW_TABS.find((area) => area.value === tab)?.label ?? t("Review")} />
        )}
      />
      <div className="tab-body">
        {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
        {notice && <Banner kind="notice" onClose={() => setNotice("")}>{notice}</Banner>}
        {archived && (
          <Banner kind="notice">
            {t("Dieses Review liegt im Archiv. Es lässt sich weiter bearbeiten; in der Liste der Reviews steht es erst wieder, wenn es aktiviert ist.")}{" "}
            <button className="small" onClick={() => void saveProjectSettings(review.id, { archived: false }).then(refreshSidebar).catch((e) => setError(errorText(e)))}>{t("Wieder aktivieren")}</button>
          </Banner>
        )}
        {tab === "overview" && <OverviewTab review={review} run={run} goTo={setTab} />}
        {tab === "exchange" && <ExchangeTab review={review} run={run} shared={shared} onShared={setShared} />}
        {tab === "members" && <MembersTab review={review} run={run} />}
        {tab === "search" && <SearchTab review={review} run={run} wantedOrigin={params.get("origin") ?? ""} />}
        {tab === "imports" && <ImportsTab review={review} run={run} wantedOrigin={params.get("origin") ?? ""} />}
        {tab === "fulltext" && <FullTextTab review={review} run={run} />}
        {tab === "sources" && <SourcesTab review={review} run={run} />}
        {tab === "criteria" && <CriteriaTab review={review} run={run} />}
        {tab === "thesaurus" && <ThesaurusTab review={review} run={run} />}
        {tab === "registration" && <RegistrationTab review={review} run={run} />}
        {tab === "guidance" && <GuidanceTab review={review} />}
        {tab === "forms" && <FormsTab review={review} run={run} />}
        {tab === "report" && <ReportTab review={review} run={run} />}
        {tab === "proof" && <ProofTab review={review} />}
        {tab === "settings" && <ProjectSettingsTab review={review} run={run} />}
      </div>
    </>
  );
}

export type Run = (action: () => Promise<string | void>, done?: string) => Promise<void>;

const STATE_LABEL: Record<Station["state"], string> = { locked: t("Gesperrt"), open: t("Offen"), running: t("Läuft"), done: t("Abgeschlossen") };
const STATE_TONE: Record<Station["state"], string | undefined> = { locked: undefined, open: "blue", running: "yellow", done: "green" };
const TOOL_TABS: Record<string, { tab: Tab; label: string; origin?: string }[]> = {
  protocol: [{ tab: "criteria", label: t("Kriterien öffnen") }, { tab: "members", label: t("Mitglieder öffnen") }, { tab: "registration", label: t("Registrierung vorbereiten") }],
  search: [{ tab: "search", label: t("Suche öffnen") }],
  import: [{ tab: "imports", label: t("Import und Dubletten öffnen") }],
  fulltext: [{ tab: "fulltext", label: t("Volltexte öffnen") }],
  citation: [{ tab: "search", label: t("Suche festhalten"), origin: "citation" }, { tab: "imports", label: t("Treffer einlesen"), origin: "citation" }],
  bundling: [{ tab: "sources", label: t("Quellen bündeln") }],
  retractions: [{ tab: "sources", label: t("Rückzüge prüfen") }],
};

/** Auswahlregeln heißen beim Extrahieren anders als beim Screening. */
const FORM_RULE_LABEL: Record<string, string> = { unanimous: t("Doppelt, unabhängig"), single_verified: t("Einfach mit Prüfung") };

/** Stationen der Vorlage als Leiste: Wo steht das Review? */
function StationBar({ stations }: { stations: Station[] }) {
  // Ab neun Stationen zwei Zeilen: Eine Zeile wäre zu eng für die Namen, seitliches Scrollen versteckt Stationen.
  const columns = stations.length > 8 ? Math.ceil(stations.length / 2) : Math.max(stations.length, 1);
  return (
    <ol className="station-bar" aria-label={t("Ablauf")} style={{ "--columns": columns } as React.CSSProperties}>
      {stations.map((s, i) => (
        <li key={s.key} className={`station-step s-${s.state}${s.available ? "" : " s-later"}`} title={`${s.label}: ${s.available ? STATE_LABEL[s.state] : t("folgt in einer späteren Version")}`}>
          <a href={`#station-${s.key}`} onClick={(e) => { e.preventDefault(); document.getElementById(`station-${s.key}`)?.scrollIntoView({ behavior: "smooth", block: "center" }); }}>
            <span className="station-dot">{s.state === "done" ? <Icon name="check" size={12} /> : s.state === "locked" ? <Icon name="lock" size={11} /> : i + 1}</span>
            <span className="station-name">{s.label}</span>
          </a>
        </li>
      ))}
    </ol>
  );
}

function CheckList({ checks }: { checks: StationCheck[] }) {
  if (checks.length === 0) return null;
  return (
    <ul className="checks">
      {checks.map((c) => (
        <li key={c.check} className={c.passed === null ? "check-open" : c.passed ? "check-ok" : "check-bad"}>
          <span className="check-mark">{c.passed === null ? null : <Icon name={c.passed ? "check" : "x"} size={11} />}</span>
          <span>{c.label}{c.detail && <small>, {c.detail}</small>}</span>
        </li>
      ))}
    </ul>
  );
}

function OverviewTab({ review, run, goTo }: { review: ReviewDetail; run: Run; goTo: (tab: Tab, origin?: string) => void }) {
  const [creating, setCreating] = useState<Station | null>(null);
  const [overriding, setOverriding] = useState("");
  const [reason, setReason] = useState("");
  const manage = canManage(review.role);
  const navigate = useNavigate();
  const { workflow } = review;
  // Aus dem Assistenten: „Erste Stufe öffnen“ zeigt gleich das Formular der Station, wenn sie offen ist.
  const [query, setQuery] = useSearchParams();
  const wanted = query.get("open");
  useEffect(() => {
    if (!wanted) return;
    const station = workflow.stations.find((s) => s.key === wanted);
    if (station && manage && station.state !== "locked") {
      setCreating(station);
      setTimeout(() => document.getElementById(`station-${station.key}`)?.scrollIntoView({ block: "start" }), 50);
    }
    query.delete("open");
    setQuery(query, { replace: true });
  }, [wanted]);
  const records = term(workflow.terms, "records", t("Einträge"));
  const stages = new Map(review.stages.map((s) => [s.id, s]));
  const unique = review.n_records - review.n_duplicates;
  const external = review.n_external_duplicates;
  const duplicates = review.n_duplicates > 0 && external > 0
    ? t("{n} Dubletten erkannt, {m} vorab entfernt", { n: review.n_duplicates, m: formatNumber(external) })
    : review.n_duplicates > 0
      ? tn("{n} Dublette erkannt", "{n} Dubletten erkannt", review.n_duplicates)
      : external > 0
        ? tn("{n} Dublette vorab entfernt", "{n} Dubletten vorab entfernt", external)
        : t("keine Dubletten");
  const blocking = workflow.stations.filter((s) => s.blocking);
  // Stationen ohne Abschlussregel werden nie „fertig“; sie taugen nicht als nächster Schritt.
  const next = workflow.stations.find((s) => s.available && s.state !== "done" && s.state !== "locked" && (s.blocking || s.kind === "screening" || s.kind === "form"));
  const openStages = review.stages.filter((s) => !s.closed).length;
  // Vor der ersten Stufe ist das Review in Einrichtung; der Assistent zeigt, was noch offen ist.
  const [openSteps, setOpenSteps] = useState<number | null>(null);
  useEffect(() => {
    if (!manage || review.stages.length > 0) return setOpenSteps(null);
    api.setup(review.id).then((s) => setOpenSteps(s.steps.filter((x) => !x.done && !x.optional).length)).catch(() => setOpenSteps(null));
  }, [review]);

  return (
    <>
      {openSteps !== null && (
        <div className="setup-banner">
          <Icon name="gear" size={14} />
          <span>{openSteps > 0
            ? tn("Das Review ist in Einrichtung; {n} Schritt ist noch offen.", "Das Review ist in Einrichtung; {n} Schritte sind noch offen.", openSteps)
            : t("Das Review ist eingerichtet. Gestartet wird mit dem Öffnen der ersten Stufe.")}</span>
          <Link to={`/reviews/${review.id}/setup`} className="link-button">{openSteps > 0 ? t("Einrichtung fortsetzen") : t("Einrichtungsassistent")}</Link>
        </div>
      )}
      <StationBar stations={workflow.stations} />
      <div className="stats compact">
        <Stat label={capital(records)} value={formatNumber(unique)} detail={duplicates} />
        <Stat label={t("Team")} value={review.members.length} detail={t("{n} mit Schreibrecht", { n: review.members.filter((m) => canVote(m.role)).length })} />
        <Stat label={t("Stufen")} value={review.stages.length} detail={openStages ? t("{n} offen", { n: openStages }) : t("keine offen")} />
        {blocking.length > 0 && (
          <Stat label={t("Abschlussregeln")} value={`${blocking.filter((s) => s.state === "done").length} / ${blocking.length}`} detail={t("Stationen mit erfülltem Gate")} />
        )}
      </div>
      {next && (() => {
        // Wer abstimmen darf, kommt bei einer offenen Runde gleich zur Arbeit; sonst zeigt der Knopf die Station.
        const round = next.rounds.find((r) => !r.closed);
        const form = next.kind === "form";
        const work = round && canVote(review.role)
          ? `/reviews/${review.id}/${form ? "forms" : "stages"}/${round.stage_id}${form ? "" : "/screen"}`
          : null;
        const go = () => (work ? navigate(work) : document.getElementById(`station-${next.key}`)?.scrollIntoView({ behavior: "smooth", block: "start" }));
        return (
        <button type="button" className="next-step" onClick={go}>
          <Icon name="play" size={12} />{" "}
          {(next.kind === "screening" || next.kind === "form") && next.rounds.length === 0
            // Noch keine Runde: Der nächste Schritt ist das Öffnen; die Abschlussregeln kommen danach.
            ? tx("Als Nächstes: {station} – Stufe öffnen", { station: <strong>{next.label}</strong> })
            : next.checks.some((c) => c.passed === false && c.label.trim())
            ? tx("Als Nächstes: {station} – offen: {checks}", {
                station: <strong>{next.label}</strong>,
                checks: next.checks.filter((c) => c.passed === false && c.label.trim()).map((c) => c.label).join(", "),
              })
            : tx("Als Nächstes: {station}", { station: <strong>{next.label}</strong> })}
          <span className="next-go">{work ? (form ? t("Weiterarbeiten") : t("Weiter screenen")) : t("Zur Station")} →</span>
        </button>
        );
      })()}

      <div className="stations">
        {workflow.stations.map((station, i) => {
          const staged = station.kind === "screening" || station.kind === "form";
          // Bewertungsrunden je Studiendesign laufen nebeneinander; ob sich die Quellenarten überschneiden, prüft der Kern.
          const canOpen = manage && staged && station.state !== "locked" && (station.free_rounds || station.form === "appraisal" || station.rounds.every((r) => r.closed));
          const canOverride = manage && station.blocking && station.state !== "done" && station.state !== "locked" && station.rounds.every((r) => r.closed);
          // Die Bestätigung des Formulars hängt nicht an einer Runde; eine neue Runde hilft dort nicht.
          const failed = staged && station.rounds.length > 0 && station.rounds.every((r) => r.closed) && station.checks.some((c) => c.passed === false && c.check !== "form_confirmed");
          return (
            <section key={station.key} id={`station-${station.key}`} className={`station s-${station.state}${station.available ? "" : " s-later"}`}>
              <header>
                <span className="station-dot">{station.state === "done" ? <Icon name="check" size={12} /> : i + 1}</span>
                <h3>{station.label}</h3>
                {station.available ? <Pill tone={STATE_TONE[station.state]}>{STATE_LABEL[station.state]}</Pill> : <Pill>{t("folgt")}</Pill>}
              </header>
              <p className="muted">{station.description}</p>
              {station.state === "locked" && station.available && (
                <p className="station-note"><Icon name="lock" size={12} /> {t("Wartet auf: {stations}", { stations: station.blocked_by[station.blocked_by.length - 1]?.label ?? "" })}</p>
              )}
              <CheckList checks={station.checks} />
              {station.overridden && <p className="station-note"><Icon name="flag" size={12} /> {t("Übersteuert: {reason}", { reason: station.overridden })}</p>}
              {failed && !station.overridden && station.state !== "done" && (
                <p className="station-note">{manage ? t("Das Gate der letzten Runde ist nicht erfüllt. Öffne eine neue Runde oder übersteuere mit Begründung.") : t("Das Gate der letzten Runde ist nicht erfüllt. Die Leitung öffnet eine neue Runde.")}</p>
              )}

              {station.rounds.length > 0 && (
                <div className="stage-grid">
                  {station.rounds.map((round) => {
                    const stage = stages.get(round.stage_id);
                    if (!stage) return null;
                    return (
                      <article key={stage.id} className="stage-card">
                        <div className="stage-card-head">
                          <span className="stage-kind">{station.free_rounds ? t("Stufe") : t("Runde {n}", { n: round.round })}</span>
                          <Pill>{stageState(stage)}</Pill>
                        </div>
                        <h3>{stage.name}</h3>
                        <p className="muted">
                          {counted(workflow.terms, stage.n_records, stage.form_id ? "sources" : "records")},{" "}
                          {stage.decision_rule === "unanimous" && stage.min_reviewers <= 1
                            ? (stage.form_id ? t("eine Person") : t("eine Stimme je Eintrag"))
                            : stage.form_id ? FORM_RULE_LABEL[stage.decision_rule] ?? stage.decision_rule : RULE_LABEL[stage.decision_rule] ?? stage.decision_rule}
                          {stage.decision_rule === "unanimous" && stage.min_reviewers > 1 && `, ${stage.form_id ? tn("mind. {n} Person", "mind. {n} Personen", stage.min_reviewers) : tn("mind. {n} Stimme", "mind. {n} Stimmen", stage.min_reviewers)}`}
                          {stage.maybe_as && !stage.form_id && `, ${stage.maybe_as === "include" ? t("Maybe zählt als Include") : t("Maybe zählt als Exclude")}`}
                        </p>
                        {round.gate && (
                          <p className={round.gate.passed ? "gate-line ok" : "gate-line bad"}>
                            <Icon name={round.gate.passed ? "check" : "x"} size={12} /> {round.gate.passed ? t("Gate beim Schließen erfüllt: {result}", { result: gateText(round.gate, station.form === "appraisal") }) : t("Gate beim Schließen nicht erfüllt: {result}", { result: gateText(round.gate, station.form === "appraisal") })}
                          </p>
                        )}
                        <div className="stage-card-actions">
                          {stage.form_id && (
                            <Link className={canVote(review.role) && !stage.closed ? "button primary" : "button"} to={`/reviews/${review.id}/forms/${stage.id}`}>
                              <Icon name="list" size={14} /> {canVote(review.role) && !stage.closed ? (station.form === "appraisal" ? t("Bewerten") : t("Extrahieren")) : t("Tabelle")}
                            </Link>
                          )}
                          {!stage.form_id && canVote(review.role) && !stage.closed && (
                            <Link className="button primary" to={`/reviews/${review.id}/stages/${stage.id}/screen`}>
                              <Icon name="play" size={14} /> {t("Screenen")}
                            </Link>
                          )}
                          {!stage.form_id && (
                            <Link className="button" to={`/reviews/${review.id}/stages/${stage.id}`}>
                              <Icon name="chart" size={14} /> {t("Auswertung")}
                            </Link>
                          )}
                        </div>
                      </article>
                    );
                  })}
                </div>
              )}

              <div className="station-actions">
                {(TOOL_TABS[station.tool ?? ""] ?? []).map((tool) => (
                  <button key={tool.tab} onClick={() => goTo(tool.tab, tool.origin)}>{tool.label}</button>
                ))}
                {station.kind === "form" && <button onClick={() => goTo("forms")}>{t("Formular öffnen")}</button>}
                {/* Neue Einträge etwa aus der Zitationssuche: der Weg zur Folgerunde der ersten Auswahl. */}
                {manage && station.checks.some((c) => c.check === "all_records_assigned" && c.passed === false) && (() => {
                  const first = workflow.stations.find((s) => s.kind === "screening" && s.state !== "locked" && s.rounds.every((r) => r.closed) && s.defaults?.scope !== "sample");
                  return first && (
                    <button className="primary" onClick={() => {
                      setCreating(first);
                      setTimeout(() => document.getElementById(`station-${first.key}`)?.scrollIntoView({ block: "start" }), 50);
                    }}>
                      <Icon name="plus" size={14} /> {t("Folgerunde in „{station}“ öffnen", { station: first.label })}
                    </button>
                  );
                })()}
                {station.kind === "report" && station.available && (
                  <button onClick={() => goTo("report")}>{t("Bericht öffnen")}</button>
                )}
                {canOpen && creating?.key !== station.key && overriding !== station.key && (
                  <button className={station.state === "open" ? "primary" : ""} onClick={() => setCreating(station)}>
                    <Icon name="plus" size={14} /> {station.free_rounds || station.rounds.length === 0 ? t("Stufe öffnen") : t("Neue Runde öffnen")}
                  </button>
                )}
                {/* Übersteuern steht abgesetzt rechts: Nach dem Öffnen einer Runde rückt es nicht unter die Maus,
                    und neben dem Formular einer neuen Runde erscheint es nicht. */}
                {canOverride && overriding !== station.key && creating?.key !== station.key && (
                  <button className="ghost push-right" onClick={() => { setOverriding(station.key); setReason(""); setCreating(null); }}>{t("Übersteuern …")}</button>
                )}
              </div>

              {overriding === station.key && (
                <form
                  className="override"
                  onSubmit={(e) => {
                    e.preventDefault();
                    run(async () => {
                      await api.overrideGate(review.id, station.key, reason);
                      setOverriding("");
                    }, t("„{station}“ übersteuert. Die Begründung steht im Log.", { station: station.label }));
                  }}
                >
                  <label htmlFor={`override-${station.key}`}>{t("Warum gilt die Station ohne erfülltes Gate als abgeschlossen?")}</label>
                  <div className="inline-form">
                    <input id={`override-${station.key}`} value={reason} onChange={(e) => setReason(e.target.value)} placeholder={t("Begründung, erscheint später im Bericht")} required autoFocus
                      // Die Eingabetaste übersteuert nicht: Der Schritt steht im Bericht und braucht den Knopf.
                      onKeyDown={(e) => e.key === "Enter" && e.preventDefault()} />
                    <button type="button" onClick={() => setOverriding("")}>{t("Abbrechen")}</button>
                    <button className="primary" type="submit">{t("Übersteuern")}</button>
                  </div>
                </form>
              )}

              {creating?.key === station.key && station.defaults && (
                <StageForm
                  review={review}
                  station={station}
                  defaults={station.defaults}
                  onForms={() => goTo("forms")}
                  onCancel={() => setCreating(null)}
                  onSubmit={(params) =>
                    run(async () => {
                      await api.openStage(review.id, params);
                      setCreating(null);
                      return distribute(review.id, t("Stufe geöffnet."), review.members.length);
                    })
                      // Das Formular ist weg und die Seite kürzer; die Station mit der neuen Runde bleibt im Blick.
                      .then(() => document.getElementById(`station-${station.key}`)?.scrollIntoView({ block: "center" }))
                  }
                />
              )}
            </section>
          );
        })}
      </div>
      <RulesGroup review={review} onSaved={(text) => run(async () => undefined, text)} />
      {!manage && review.stages.length === 0 && (
        <p className="muted center">{t("Sobald die Leitung eine Stufe öffnet, bekommst du ein neues Paket.")}</p>
      )}
    </>
  );
}

function StageForm({ review, station, defaults, onSubmit, onCancel, onForms }: {
  review: ReviewDetail;
  station: Station;
  defaults: StageDefaults;
  onSubmit: (params: StageParams) => void;
  onCancel: () => void;
  /** Führt zum Reiter „Formular“, wenn die Station noch keines hat. */
  onForms: () => void;
}) {
  const { rules } = defaults;
  const records = term(review.workflow.terms, "records", t("Einträge"));
  const [name, setName] = useState(defaults.name);
  const [scope, setScope] = useState(defaults.scope);
  // Eine Stichprobe kann nicht größer sein als das, was da ist.
  const available = Math.max(1, review.n_records - review.n_duplicates);
  // Wäre die Stichprobe der Vorlage schon alles, was da ist, wäre sie kein Pilot: dann etwa ein Fünftel.
  const planned = defaults.sample_size ?? 25;
  const [sampleSize, setSampleSize] = useState(station.kind === "form" ? planned : planned < available ? planned : Math.max(1, Math.ceil(available * 0.2)));
  const [sourceStage, setSourceStage] = useState(defaults.source_stage ?? "");
  const [decisionRule, setDecisionRule] = useState(rules.decision_rule.value);
  const [conflictRule, setConflictRule] = useState(rules.conflict_rule.value);
  const [blind, setBlind] = useState(rules.blind.value);
  const [minReviewers, setMinReviewers] = useState(rules.min_reviewers.value);
  const [maybeAs, setMaybeAs] = useState(rules.maybe_as.value ?? "");
  const [verifyScope, setVerifyScope] = useState<"all" | "sample" | "list">(rules.verify?.value.scope ?? "all");
  const [aiSecondVote, setAiSecondVote] = useState(rules.ai_second_vote?.value ?? true);
  const [roles, setRoles] = useState<Roles>({ first: [], second: [] });
  // Wer abstimmt. Klärt eine dritte Person, stimmt die Leitung selbst zunächst nicht mit ab.
  const writers = review.members.filter((m) => canVote(m.role));
  const withoutMe = (rule: string) => writers.filter((m) => !(rule === "third_person" && m.is_me && canManage(m.role))).map((m) => m.actor_id);
  const [voters, setVoters] = useState<string[]>(() => withoutMe(rules.conflict_rule.value));
  useEffect(() => setVoters(withoutMe(conflictRule)), [conflictRule]);
  const [listed, setListed] = useState<RecordMatch | null>(null);
  const [verifyListed, setVerifyListed] = useState<RecordMatch | null>(null);
  const [listOrigin, setListOrigin] = useState("");
  const [verifyOrigin, setVerifyOrigin] = useState("");
  const [verifyPercent, setVerifyPercent] = useState(rules.verify?.value.percent ?? 20);
  const [reasonRequired, setReasonRequired] = useState(defaults.reason_required);
  // Eine weitere Runde kann das KI-Screening der früheren Runden mitnehmen.
  const [carryAi, setCarryAi] = useState(true);
  const hasReasons = reasonsOf(review.criteria).length > 0;
  const single = decisionRule === "single_verified";
  const isForm = station.kind === "form";
  const sources = term(review.workflow.terms, "sources", t("Quellen"));
  // In der Vorlage festgelegte Eingangsmenge bleibt fest; nur der freie Ablauf lässt die Wahl.
  const scopeFixed = review.workflow.published && !station.free_rounds;
  // Eine Stichprobe darf auch als Liste kommen, etwa ein in einem anderen Programm gezogener Pilot.
  const sampleStation = defaults.scope === "sample" && !isForm;
  const missingList = (scope === "list" && !listed?.ids.length) || (single && !isForm && verifyScope === "list" && !verifyListed?.ids.length);
  // Formular-Stufen: welches Formular (bei mehreren mit dem Zweck der Station) und welche Quellenarten.
  const [forms, setForms] = useState<Form[] | null>(null);
  const [formId, setFormId] = useState("");
  const [types, setTypes] = useState<SchemaElement[]>([]);
  const [typeCounts, setTypeCounts] = useState<Record<string, number>>({});
  const [chosenTypes, setChosenTypes] = useState<string[]>([]);
  // Solange der Name unverändert ist, nennt er die gewählten Quellenarten; so unterscheiden sich die Runden.
  const [nameTouched, setNameTouched] = useState(false);
  const chooseTypes = (next: string[]) => {
    setChosenTypes(next);
    if (nameTouched) return;
    const labels = types.filter((type) => next.includes(type.key)).map((type) => type.label);
    setName(labels.length ? `${defaults.name}: ${labels.join(", ")}` : defaults.name);
  };
  useEffect(() => {
    if (!isForm) return;
    api.forms(review.id).then((view) => {
      const fitting = view.forms.filter((f) => f.purpose === (station.form ?? "charting"));
      setForms(fitting);
      if (fitting.length === 1) setFormId(fitting[0].id);
    }).catch(() => undefined);
    api.sources(review.id).then((list) => {
      setTypes(list.source_types);
      setTypeCounts(Object.fromEntries(list.by_type.map((c) => [c.key, c.n])));
    }).catch(() => undefined);
  }, [review.id, isForm, station.form]);

  function submit(event: React.FormEvent) {
    event.preventDefault();
    onSubmit({
      name, scope, blind: single ? false : blind, min_reviewers: minReviewers, maybe_as: maybeAs || null,
      kind: station.key,
      sample_size: scope === "sample" ? sampleSize : null,
      record_ids: scope === "list" ? listed?.ids ?? [] : [],
      list_origin: scope === "list" ? listOrigin : "",
      seed: null,
      source_stage: scope === "from_stage" ? sourceStage || null : null,
      station: station.key,
      decision_rule: decisionRule,
      conflict_rule: conflictRule,
      verify: single && !isForm
        ? { scope: verifyScope, percent: verifyScope === "sample" ? verifyPercent : null, records: verifyScope === "list" ? verifyListed?.ids ?? [] : [], origin: verifyScope === "list" ? verifyOrigin : "" }
        : null,
      reason_required: reasonRequired,
      carry_ai: !isForm && defaults.round > 1 && carryAi,
      ai_second_vote: aiSecondVote,
      roles: single && !isForm && roles.first.length > 0 ? roles : null,
      voters: !single && !isForm && voters.length < writers.length ? voters : [],
      form_id: isForm && formId ? formId : null,
      source_types: isForm ? chosenTypes : [],
    });
  }

  return (
    <form className="sheet" onSubmit={submit}>
      <h2>{station.free_rounds || defaults.round === 1 ? t("{station}: neue Stufe", { station: station.label }) : t("{station}: Runde {n}", { station: station.label, n: defaults.round })}</h2>
      {station.subsets && (
        <p className="reading-note">
          {scope === "sample" || scope === "list"
            ? t("Die Vorgabe für Teilmengen gilt nicht für Stichproben; diese Runde bleibt ungeteilt.")
            : t("Nach Vorgabe wird die Runde in {n} Teilmengen geteilt ({rule}){people}.", {
              n: station.subsets.n,
              rule: SUBSET_RULES.find(([r]) => r === station.subsets?.rule)?.[1] ?? station.subsets.rule,
              people: station.subsets.people?.length ? t(", vergeben an {n} Personen", { n: station.subsets.people.length }) : t(", zur Selbstwahl"),
            })}
        </p>
      )}
      <Group>
        <Row>
          <label htmlFor="stage-name">{t("Name")}</label>
          <input id="stage-name" value={name} onChange={(e) => { setName(e.target.value); setNameTouched(true); }} required />
        </Row>
        <Row>
          <label htmlFor="stage-scope">{t("Umfang")}</label>
          <select id="stage-scope" value={scope} onChange={(e) => setScope(e.target.value)} disabled={scopeFixed && !isForm && !sampleStation}>
            {/* In Formular-Stationen ist „alle“ der Normalfall und steht oben; die Stichprobe ist eine Erprobung. */}
            {isForm && <option value="all">{t("Alle eingeschlossenen {sources}", { sources })}</option>}
            <option value="sample">{isForm ? t("Erprobung: Stichprobe je Quellenart") : t("Zufallsstichprobe")}</option>
            {!isForm && (!scopeFixed || sampleStation) && <option value="list">{t("Vorgegebene Liste aus einer Datei")}</option>}
            {!isForm && (!scopeFixed || !sampleStation) && <option value="all">
              {/* Eine Folgerunde bekommt nur, was noch in keiner Runde war oder dort unentschieden blieb. */}
              {scopeFixed && defaults.round > 1 ? t("Neue und unentschiedene {records}", { records }) : t("Alle {records} ohne Dubletten", { records })}
            </option>}
            {!isForm && (!scopeFixed || !sampleStation) && <option value="from_stage">{t("Eingeschlossene einer früheren Stufe")}</option>}
          </select>
        </Row>
        {isForm && forms?.length === 0 && (
          <Banner kind="warning">
            <p>{t("Für diese Station ist noch kein Formular veröffentlicht. Die Leitung legt es im Reiter „Formular“ an.")}</p>
            <button type="button" className="small" onClick={onForms}>{t("Formular anlegen")}</button>
          </Banner>
        )}
        {isForm && forms && forms.length > 1 && (
          <Row>
            <label htmlFor="stage-form">{t("Formular")}</label>
            <select id="stage-form" value={formId} onChange={(e) => setFormId(e.target.value)} required>
              <option value="">{t("Bitte wählen")}</option>
              {forms.map((f) => <option key={f.id} value={f.id}>{f.versions[f.versions.length - 1].name}</option>)}
            </select>
          </Row>
        )}
        {isForm && types.length > 0 && (
          <Row>
            <label>
              {t("Quellenarten")}
              <small>{t("Ohne Wahl alle. Mit Wahl etwa je Studiendesign ein eigenes Instrument in einer eigenen Runde.")}</small>
            </label>
            <div className="check-list">
              {types.map((type) => (
                <label key={type.key} className="check">
                  <input
                    type="checkbox"
                    checked={chosenTypes.includes(type.key)}
                    onChange={(e) => chooseTypes(e.target.checked ? [...chosenTypes, type.key] : chosenTypes.filter((k) => k !== type.key))}
                  />{" "}
                  {type.label} <span className="muted">({formatNumber(typeCounts[type.key] ?? 0)})</span>
                </label>
              ))}
            </div>
          </Row>
        )}
        {scope === "list" && (
          <Row>
            <label>
              {t("Liste")}
              <small>{t("Tabelle mit Kennung, DOI, PMID oder Titel und Jahr, oder eine Kennung je Zeile")}</small>
            </label>
            <ListPicker review={review} value={listed} onChange={setListed} />
          </Row>
        )}
        {scope === "list" && (
          <Row>
            <label htmlFor="stage-list-origin">
              {t("Wie gezogen")}
              <small>{t("Steht im Methodentext, z. B. „mit sample.py, Seed 20261111“")}</small>
            </label>
            <input id="stage-list-origin" value={listOrigin} onChange={(e) => setListOrigin(e.target.value)} />
          </Row>
        )}
        {scope === "sample" && (
          <Row>
            <label htmlFor="stage-sample">{isForm ? t("{sources} je Quellenart", { sources }) : t("Größe der Stichprobe")}</label>
            <input id="stage-sample" className="narrow-input" type="number" min={1} value={sampleSize} onChange={(e) => setSampleSize(Math.trunc(Number(e.target.value)) || 0)} />
            {!isForm && <span className="muted">{t("von {n} {records}", { n: formatNumber(available), records })}</span>}
          </Row>
        )}
        {scope === "from_stage" && (
          <Row>
            <label htmlFor="stage-source">{t("Quellstufe")}</label>
            <select id="stage-source" value={sourceStage} onChange={(e) => setSourceStage(e.target.value)} required disabled={scopeFixed && !!defaults.source_stage}>
              <option value="">{t("Bitte wählen")}</option>
              {review.stages.map((s) => (
                <option key={s.id} value={s.id}>{s.name}</option>
              ))}
            </select>
          </Row>
        )}
        <Row>
          <label htmlFor="stage-rule">
            {isForm ? t("Arbeitsweise") : t("Auswahlregel")}
            {!rules.decision_rule.editable && <small>{t("von der Vorlage festgelegt")}</small>}
          </label>
          <select id="stage-rule" value={decisionRule} onChange={(e) => setDecisionRule(e.target.value)} disabled={!rules.decision_rule.editable}>
            {Object.entries(isForm ? FORM_RULE_LABEL : RULE_LABEL).map(([value, label]) => (
              <option key={value} value={value}>{isForm && value === "unanimous" && minReviewers <= 1 ? t("Eine Person, ohne Abgleich") : label}</option>
            ))}
          </select>
        </Row>
        {single && isForm ? (
          <Row>
            <span>{t("Eine Person extrahiert, eine zweite prüft die {sources}. Die Stufe ist nicht verblindet.", { sources: term(review.workflow.terms, "sources", t("Quellen")) })}</span>
          </Row>
        ) : single ? (
          <><Row className="stacked">
            <label htmlFor="stage-verify">
              {t("Zweite Stimme für")}
              <small>{t("Die zweite Person sieht die Ausschlüsse; die Stufe ist nicht verblindet")}</small>
            </label>
            <span className="inline-actions">
              <select id="stage-verify" value={verifyScope} onChange={(e) => setVerifyScope(e.target.value as "all" | "sample" | "list")} disabled={rules.verify && !rules.verify.editable}>
                <option value="all">{t("alle Ausschlüsse")}</option>
                <option value="sample">{t("eine Stichprobe der Ausschlüsse")}</option>
                <option value="list">{t("eine vorgegebene Liste, gleich wie entschieden")}</option>
              </select>
              {verifyScope === "sample" && (
                <>
                  <input className="narrow-input" type="number" min={1} max={100} value={verifyPercent} onChange={(e) => setVerifyPercent(Math.trunc(Number(e.target.value)) || 0)} aria-label={t("Anteil in Prozent")} /> %
                </>
              )}
            </span>
          </Row>
          {verifyScope === "list" && (
            <Row>
              <label>
                {t("Prüfmenge")}
                <small>{t("Die zweite Person bewertet jeden Eintrag der Liste")}</small>
              </label>
              <ListPicker review={review} value={verifyListed} onChange={setVerifyListed} />
            </Row>
          )}
          <Row className="stacked">
            <label>
              {t("Rollen")}
              <small>{t("Ohne Auswahl bei „Erste Stimme“ gibt jede Person die erste oder zweite Stimme")}</small>
            </label>
            <RolesPicker members={review.members} value={roles} onChange={setRoles} />
          </Row>
          <Row>
            <label htmlFor="stage-ai-second">
              {t("KI-Screening löst zweite Stimme aus")}
              <small>{t("Schließt ein KI-Screening ein, was die erste Stimme ausschloss, prüft eine zweite Person")}</small>
            </label>
            <input id="stage-ai-second" type="checkbox" className="switch" checked={aiSecondVote} onChange={(e) => setAiSecondVote(e.target.checked)} disabled={rules.ai_second_vote && !rules.ai_second_vote.editable} />
          </Row>
          {verifyScope === "list" && (
            <Row>
              <label htmlFor="stage-verify-origin">
                {t("Wie gezogen")}
                <small>{t("Steht im Methodentext, z. B. „mit der Stichprobenfunktion von Rayyan, ohne Seed“")}</small>
              </label>
              <input id="stage-verify-origin" value={verifyOrigin} onChange={(e) => setVerifyOrigin(e.target.value)} />
            </Row>
          )}</>
        ) : (
          <Row>
            <label htmlFor="stage-min">
              {isForm ? t("Personen je Quelle") : t("Stimmen je Eintrag")}
              {decisionRule === "liberal" && <small>{t("Ein Ausschluss braucht mindestens zwei")}</small>}
            </label>
            <input id="stage-min" className="narrow-input" type="number" min={1} value={minReviewers} onChange={(e) => setMinReviewers(Math.trunc(Number(e.target.value)) || 0)} disabled={!rules.min_reviewers.editable} />
          </Row>
        )}
        {!isForm && <><Row>
          <label htmlFor="stage-maybe">{t("„Maybe“ zählt als")}</label>
          <select id="stage-maybe" value={maybeAs} onChange={(e) => setMaybeAs(e.target.value)} disabled={!rules.maybe_as.editable}>
            <option value="">{t("eigene Kategorie")}</option>
            <option value="include">Include</option>
            <option value="exclude">Exclude</option>
          </select>
        </Row>
        <Row>
          <label htmlFor="stage-conflict">
            {t("Klärung")}
            <small>{t("Bei Dritt-Entscheid darf niemand mit eigener Stimme den Konsens festhalten")}</small>
          </label>
          <select id="stage-conflict" value={conflictRule} onChange={(e) => setConflictRule(e.target.value)} disabled={!rules.conflict_rule.editable}>
            {Object.entries(CONFLICT_LABEL).map(([value, label]) => <option key={value} value={value}>{label}</option>)}
          </select>
        </Row>
        {!single && writers.length > 1 && (
          <Row className="stacked">
            <label>
              {t("Wer stimmt ab")}
              <small>{t("Wer nicht abstimmt, bekommt nichts vorgelegt; etwa die Leitung, die als dritte Person klärt")}</small>
            </label>
            <div className="roles-picker">
              <div>
                {writers.map((m) => (
                  <label key={m.actor_id} className="rule-editable">
                    <input type="checkbox" checked={voters.includes(m.actor_id)} onChange={() => setVoters(voters.includes(m.actor_id) ? voters.filter((x) => x !== m.actor_id) : [...voters, m.actor_id])} />
                    {m.name}
                  </label>
                ))}
              </div>
            </div>
          </Row>
        )}</>}
        <Row>
          <label htmlFor="stage-blind">
            {t("Verblindet")}
            <small>{isForm ? t("Werte anderer bleiben bis zum Entblinden unsichtbar") : t("Stimmen anderer bleiben bis zum Entblinden unsichtbar")}</small>
          </label>
          <input id="stage-blind" type="checkbox" className="switch" checked={!single && blind} onChange={(e) => setBlind(e.target.checked)} disabled={single || !rules.blind.editable} />
        </Row>
        {!isForm && <Row>
          <label htmlFor="stage-reason">
            {t("Ausschluss nur mit Hauptgrund")}
            <small>
              {defaults.reason_required
                ? hasReasons ? t("von der Vorlage festgelegt; genau ein Kürzel aus den Ausschlusskriterien") : t("von der Vorlage festgelegt; dafür fehlen Ausschlusskriterien mit Kürzel")
                : hasReasons ? t("genau ein Kürzel aus den Ausschlusskriterien") : t("dafür fehlen Ausschlusskriterien mit Kürzel")}
            </small>
          </label>
          <input id="stage-reason" type="checkbox" className="switch" checked={reasonRequired} onChange={(e) => setReasonRequired(e.target.checked)} disabled={rules.reason_required ? !rules.reason_required.editable : defaults.reason_required} />
        </Row>}
        {!isForm && defaults.round > 1 && (
          <Row>
            <label htmlFor="stage-carry-ai">
              {t("KI-Screening aus früheren Runden übernehmen")}
              <small>{t("Für die Einträge dieser Runde, etwa die, die eine geschlossene Runde ohne Entscheidung ließ")}</small>
            </label>
            <input id="stage-carry-ai" type="checkbox" className="switch" checked={carryAi} onChange={(e) => setCarryAi(e.target.checked)} />
          </Row>
        )}
      </Group>
      <p className="hint">{t("Die Regeln sind nach dem Öffnen fest. Für andere Regeln öffnest du eine neue Stufe.")}</p>
      <div className="sheet-actions">
        <button type="button" onClick={onCancel}>{t("Abbrechen")}</button>
        <Why when={missingList}>{t("Die Liste der Einträge fehlt.")}</Why>
        <button className="primary" type="submit" disabled={missingList}>{t("Stufe öffnen")}</button>
      </div>
    </form>
  );
}

/** Liest eine Liste von Einträgen aus einer Datei und zeigt, was zugeordnet wurde. */
function ListPicker({ review, value, onChange }: { review: ReviewDetail; value: RecordMatch | null; onChange: (m: RecordMatch | null) => void }) {
  const [error, setError] = useState("");
  const [name, setName] = useState("");

  async function pick() {
    const path = await open({ multiple: false, directory: false, defaultPath: await folder("export", review.id), filters: TABLE_FILTER });
    if (typeof path !== "string") return;
    setError("");
    try {
      onChange(await api.matchRecords(review.id, path));
      setName(path.split("/").pop() ?? path);
    } catch (e) {
      onChange(null);
      setError(errorText(e));
    }
  }

  const records = term(review.workflow.terms, "records", t("Einträge"));
  return (
    <div className="list-picker">
      <button type="button" onClick={pick}>{value ? t("Andere Datei…") : t("Datei wählen…")}</button>
      {value && (
        <p className="hint">
          {t("{file}: {n} {records} aus {rows} Zeilen zugeordnet.", { file: name, n: formatNumber(value.ids.length), records, rows: formatNumber(value.n_rows) })}
          {value.unmatched.length > 0 && (
            <> {t("Ohne Treffer: {list}", { list: value.unmatched.slice(0, 5).join(", ") + (value.unmatched.length > 5 ? " …" : "") })}</>
          )}
        </p>
      )}
      {error && <Banner kind="error">{error}</Banner>}
    </div>
  );
}

function ExchangeTab({ review, run, shared, onShared }: { review: ReviewDetail; run: Run; shared: SyncReport | null; onShared: (report: SyncReport | null) => void }) {
  const manage = canManage(review.role);
  const me = review.members.find((m) => m.is_me);

  async function importBundle() {
    const path = await open({ multiple: false, directory: false, defaultPath: await folder("package", review.id), filters: BUNDLE_FILTER });
    if (typeof path !== "string") return;
    await run(async () => {
      const result = await api.importBundle(path);
      if (result.review_id !== review.id) return t("{summary} Das war ein anderes Review.", { summary: importSummary(result) });
      const rejected = result.report.rejected;
      return rejected.length ? t("{summary} Abgewiesen: {list}", { summary: importSummary(result), list: rejected.join(", ") }) : importSummary(result);
    });
  }

  async function exportReturn() {
    const path = await save({
      defaultPath: await inFolder("package", `${t("{review} – Rückmeldung {name}", { review: safeFileName(review.title), name: safeFileName(me?.name ?? "") })}.ortvotes`, review.id),
      filters: [{ name: t("Rückmeldung"), extensions: ["ortvotes"] }],
    });
    if (!path) return;
    await run(async () => {
      const files = await api.exportReturn(review.id, path);
      const names = files.map((f) => f.name).join(", ");
      return files.length === 1
        ? t("Rückmeldung für {name} gespeichert. Nur {name} kann sie öffnen.", { name: names })
        : t("Rückmeldungen gespeichert, je eine Datei für {names}. Jede öffnet nur die genannte Person.", { names });
    });
  }

  async function exportPackage(member: Member) {
    const path = await save({
      defaultPath: await inFolder("package", `${t("{review} – Paket für {name}", { review: safeFileName(review.title), name: safeFileName(member.name) })}.ortpkg`, review.id),
      filters: [{ name: t("Paket"), extensions: ["ortpkg"] }],
    });
    if (!path) return;
    await run(() => api.exportPackage(review.id, member.actor_id, path), t("Paket für {name} gespeichert. Nur {name} kann es öffnen.", { name: member.name }));
  }

  const others = review.members.filter((m) => !m.is_me);

  return (
    <>
      <SharedFolderGroup review={review} run={run} report={shared} onReport={onShared} />
      <div className="exchange-cards">
        <button className="exchange-card" onClick={importBundle}>
          <Icon name="download" size={20} />
          <strong>{t("Datei einlesen")}</strong>
          <span>{manage ? t("Rückmeldungen deines Teams") : t("Neues Paket der Leitung")}</span>
        </button>
        {canVote(review.role) && (
          <button className="exchange-card" onClick={exportReturn}>
            <Icon name="upload" size={20} />
            <strong>{t("Rückmeldung speichern")}</strong>
            <span>{t("Deine signierten Entscheidungen, verschlüsselt für die Leitung")}</span>
          </button>
        )}
      </div>
      {manage && (
        <Group
          title={t("Pakete verteilen")}
          footer={t("Jedes Paket ist für genau eine Person verschlüsselt: Wer die Datei sonst in die Hände bekommt, liest weder Titel noch Abstracts.")}
          more={t("In verblindeten Stufen enthält jedes Paket nur die eigenen Stimmen der Person. Was nicht in der Datei steht, kann niemand sehen. Ein Passwort braucht es nicht: Die App verschlüsselt mit dem Schlüssel aus der Identitätsdatei der Person.")}
        >
          {others.length === 0 && <Row><span className="muted">{t("Füge unter „Mitglieder“ zuerst Personen hinzu.")}</span></Row>}
          {others.map((m) => (
            <Row key={m.actor_id}>
              <span className="person">
                <Avatar name={m.name} />
                <span>
                  {m.name}
                  <small>{ROLE_LABEL[m.role]}</small>
                </span>
              </span>
              <button onClick={() => exportPackage(m)}><Icon name="upload" size={14} /> {t("Paket speichern")}</button>
            </Row>
          ))}
        </Group>
      )}
    </>
  );
}

export function MembersTab({ review, run }: { review: ReviewDetail; run: Run }) {
  const manage = canManage(review.role);
  const [role, setRole] = useState("reviewer");

  async function add() {
    const path = await open({ multiple: false, directory: false, defaultPath: practiceFolder(), filters: [{ name: t("Identitätsdatei"), extensions: ["ortid"] }] });
    if (typeof path !== "string") return;
    await run(async () => t("{name} ist jetzt Mitglied. Schick unter „Austausch“ ein Paket.", { name: await api.addMember(review.id, path, role) }));
  }

  return (
    <>
      <Group title={tn("{n} Mitglied", "{n} Mitglieder", review.members.length)}>
        {review.members.map((m) => (
          <Row key={m.actor_id}>
            <span className="person">
              <Avatar name={m.name} />
              <span>
                {m.name}{m.is_me && <span className="muted"> {t("(du)")}</span>}
                <small className="mono" title={t("Fingerabdruck des Schlüssels, mit dem diese Person signiert. Wer ihn in der Veröffentlichung oder im ORCID-Profil nennt, lässt sich mit dem Prüfwerkzeug nachprüfen.")}>
                  {m.actor_id.slice(0, 8)}, {t("Schlüssel")} {m.key}
                </small>
              </span>
            </span>
            {manage ? (
              <select
                aria-label={t("Rolle von {name}", { name: m.name })}
                value={m.role}
                onChange={(e) => run(() => api.setRole(review.id, m.actor_id, e.target.value), t("Rolle geändert."))}
              >
                {Object.entries(ROLE_LABEL).map(([value, label]) => (
                  <option key={value} value={value}>{label}</option>
                ))}
              </select>
            ) : (
              <Pill>{ROLE_LABEL[m.role] ?? m.role}</Pill>
            )}
          </Row>
        ))}
      </Group>
      {manage && (
        <Group title={t("Mitglied hinzufügen")} footer={t("Die Person speichert in ihrer App eine Identitätsdatei (.ortid) und schickt sie dir.")}>
          <Row>
            <label htmlFor="new-role">{t("Rolle")}</label>
            <select id="new-role" value={role} onChange={(e) => setRole(e.target.value)}>
              <option value="reviewer">{ROLE_LABEL.reviewer}</option>
              <option value="admin">{ROLE_LABEL.admin}</option>
              <option value="viewer">{ROLE_LABEL.viewer}</option>
              <option value="owner">{ROLE_LABEL.owner}</option>
            </select>
          </Row>
          <Row>
            <span className="muted">{t("Identitätsdatei")}</span>
            <button onClick={add}><Icon name="file" size={14} /> {t("Wählen …")}</button>
          </Row>
        </Group>
      )}
    </>
  );
}

export function ImportsTab({ review, run, wantedOrigin }: { review: ReviewDetail; run: Run; wantedOrigin: string }) {
  const manage = canManage(review.role);
  const [searches, setSearches] = useState<Search[]>([]);
  // ID einer Suche oder leer für einen Import ohne Suchversion
  const [searchId, setSearchId] = useState("");
  const [source, setSource] = useState("");
  const [origin, setOrigin] = useState(wantedOrigin || "database");

  // Suchen, die schon bekannt waren: Kommt eine neue dazu (im Assistenten steht die Suche über dem Import),
  // ist sie die, deren Treffer als Nächstes eingelesen werden.
  const known = useRef<Set<string> | null>(null);
  useEffect(() => {
    api.searches(review.id).then((list) => {
      setSearches(list);
      const added = known.current ? list.filter((s) => !known.current!.has(s.id)) : [];
      known.current = new Set(list.map((s) => s.id));
      // Wer von einer Station mit eigener Herkunft kommt (Zitationssuche), findet deren neueste Suche vorbelegt.
      const wanted = wantedOrigin ? list.filter((s) => s.versions[s.versions.length - 1].origin === wantedOrigin).pop() : undefined;
      setSearchId((current) => (added.length === 1 ? added[0].id : list.some((s) => s.id === current) ? current : wanted ? wanted.id : list.length === 1 ? list[0].id : ""));
    }).catch(() => setSearches([]));
  }, [review]);

  async function choose() {
    const path = await open({
      multiple: false,
      directory: false,
      defaultPath: practiceFolder(),
      filters: [{ name: t("RIS, BibTeX, EndNote XML oder PubMed"), extensions: ["ris", "bib", "bibtex", "nbib", "xml", "txt"] }],
    });
    if (typeof path !== "string") return;
    await run(async () => {
      const batch = await api.importRecords(review.id, path, searchId ? { search_id: searchId } : { source, origin });
      setSource("");
      // Ein gescheiterter Import ist ein Fehler, keine Erfolgsmeldung mit Häkchen.
      if (batch.status === "failed") throw t("Import fehlgeschlagen: {error}", { error: batch.error ?? "" });
      return tn("{n} Eintrag importiert, davon {duplicates} Dubletten.", "{n} Einträge importiert, davon {duplicates} Dubletten.", batch.n_records, { duplicates: batch.n_duplicates });
    });
  }

  // Die auf diesem Rechner verknüpfte Bibliothek einer Literaturverwaltung, falls es eine gibt.
  const [linked, setLinked] = useState<FullTextOverview | null>(null);
  const [manual, setManual] = useState(false);
  useEffect(() => {
    if (manage) api.fulltexts(review.id).then(setLinked).catch(() => setLinked(null));
  }, [review, manage]);
  const library = linked?.library ?? null;
  const importFrom = () => (searchId ? { search_id: searchId } : { source, origin });
  const nameOf = (id: string | null) => {
    const search = searches.find((s) => s.id === id);
    return search ? searchName(search) : "";
  };

  return (
    <>
      {/* Das Formular steht oben, damit es nicht mit jedem Import weiter nach unten rutscht. */}
      {manage && (
        <Group
          title={t("Datei importieren")}
          footer={t("Gleiche Einträge werden über die DOI oder den Titel mit Jahr erkannt und nicht gescreent. Was nur ähnlich ist, erscheint danach unter „Mögliche Dubletten“.")}
        >
          <Row>
            <label htmlFor="import-search">{t("Suche")} <small>{t("die neueste Version; festgehalten im Reiter „Suche“")}</small></label>
            <select id="import-search" value={searchId} onChange={(e) => setSearchId(e.target.value)}>
              <option value="">{t("ohne Suchversion")}</option>
              {searches.map((s) => (
                <option key={s.id} value={s.id}>{t("{name} (Version {version})", { name: nameOf(s.id), version: s.versions[s.versions.length - 1].version })}</option>
              ))}
            </select>
          </Row>
          {!searchId && (
            <>
              <Row>
                <label htmlFor="import-source">{t("Quelle")}</label>
                <input id="import-source" value={source} onChange={(e) => setSource(e.target.value)} placeholder={t("z. B. Handsuche")} />
              </Row>
              <Row>
                <label htmlFor="import-origin">{t("Herkunft")}</label>
                <select id="import-origin" value={origin} onChange={(e) => setOrigin(e.target.value)}>
                  {Object.entries(ORIGIN_LABEL).map(([value, label]) => <option key={value} value={value}>{label}</option>)}
                </select>
              </Row>
            </>
          )}
          <Row>
            <span className="muted">{t("RIS, BibTeX, EndNote XML oder PubMed (nbib)")}</span>
            <button className="primary" onClick={choose}><Icon name="upload" size={14} /> {t("Datei wählen …")}</button>
          </Row>
          {linked && (linked.library || linked.zotero) && (
            <Row>
              <span className="muted">
                {t("Verknüpft: {names}", { names: [linked.zotero && `Zotero, ${linked.zotero.name}`, library && `${TOOL_LABEL[library.tool]}, ${library.path.split(/[\\/]/).pop() ?? ""}`].filter(Boolean).join("; ") })}
                {library && <> <Experimental tool={library.tool} /></>}
              </span>
              <TakeOverButtons review={review} data={linked} run={run} from={importFrom} after={() => setSource("")} />
            </Row>
          )}
          <Row>
            <span className="muted">{t("Ein einzelner Fund, etwa aus der Handsuche")}</span>
            <button onClick={() => setManual(true)}>{t("Eintrag von Hand anlegen …")}</button>
          </Row>
          {manual && <ManualRecordDialog review={review} run={run} from={importFrom} onClose={() => setManual(false)} />}
        </Group>
      )}
      {review.imports.length === 0 ? (
        <Empty icon="upload" title={t("Noch nichts importiert")}>{t("Exportiere die Treffer jeder Suche als RIS, BibTeX oder im PubMed-Format und lies sie hier ein.")}</Empty>
      ) : (
        <Group title={t("Importe")}>
          {review.imports.map((b) => (
            <Row key={b.id}>
              <span className="person">
                <span className="file-icon"><Icon name="file" /></span>
                <span>
                  {b.filename}
                  <small>
                    {b.status === "failed" ? b.error : `${tn("{n} Eintrag", "{n} Einträge", b.n_records)}, ${tn("{n} Dublette", "{n} Dubletten", b.n_duplicates)}`}
                    {b.source && `, ${b.source}`}
                    {b.origin && `, ${ORIGIN_LABEL[b.origin] ?? b.origin}`}
                    {b.status !== "failed" && (b.search_version != null ? `, ${t("Suchversion {version}", { version: b.search_version })}` : `, ${t("ohne Suchversion")}`)}
                  </small>
                </span>
              </span>
              <Pill>{IMPORT_STATUS[b.status] ?? b.status}</Pill>
            </Row>
          ))}
        </Group>
      )}
      <Duplicates review={review} run={run} />
    </>
  );
}

export function CriteriaTab({ review, run }: { review: ReviewDetail; run: Run }) {
  const c = review.criteria;
  const schema = review.workflow.criteria_schema;
  const { view } = useThesaurus(review.id);
  // In einem Übungsreview ohne Kriterien schlägt das Lernmodul welche vor; veröffentlicht wird wie immer von Hand.
  const [draft, setDraft] = useState<LessonView["criteria_draft"]>(null);
  const empty = c.version === 0 && c.items.length === 0;
  useEffect(() => {
    if (!empty) return setDraft(null);
    let live = true;
    api.learnProgress(review.id).then((lesson) => live && setDraft(lesson?.criteria_draft ?? null)).catch(() => undefined);
    return () => {
      live = false;
    };
  }, [review.id, empty]);
  if (!canManage(review.role)) {
    return (
      <Group title={c.version ? t("Version {version}", { version: c.version }) : t("Kriterien")} footer={c.change_note ? t("Letzte Änderung: {note}", { note: c.change_note }) : undefined}>
        <CriteriaView criteria={c} schema={schema} />
      </Group>
    );
  }
  // Der Schlüssel setzt den Editor nach dem Veröffentlichen auf die neue Version zurück, und auf den Vorschlag, sobald er da ist.
  return (
    <CriteriaEditor
      key={`${c.version}${draft && empty ? "-vorschlag" : ""}`}
      criteria={draft && empty ? { ...c, ...draft, change_note: "" } : c}
      schema={schema}
      concepts={view?.concepts ?? []}
      onPublish={(data) => run(async () => { await api.publishCriteria(review.id, data); }, t("Neue Kriterienversion veröffentlicht."))}
    />
  );
}

function ProofTab({ review }: { review: ReviewDetail }) {
  const [chain, setChain] = useState<ChainReport | null>(null);
  const [error, setError] = useState("");
  async function verify() {
    setError("");
    try {
      setChain(await api.verifyChain(review.id));
    } catch (e) {
      setError(errorText(e));
    }
  }
  return (
    <>
      <Group
        title={t("Hash-Ketten")}
        footer={t("Prüft Prüfsumme, Signatur und Lückenlosigkeit jedes Ereignisses. Eine nachträgliche Änderung an der Datei fällt hier auf.")}
      >
        <Row>
          <span className="person">
            <span className={`proof-icon ${chain ? (chain.ok ? "ok" : "bad") : ""}`}><Icon name="shield" size={18} /></span>
            <span>
              {chain ? (chain.ok ? t("Alles unversehrt") : tn("{n} fehlerhaftes Ereignis", "{n} fehlerhafte Ereignisse", chain.n_bad)) : t("Noch nicht geprüft")}
              <small>{chain ? tn("{n} Ereignis geprüft", "{n} Ereignisse geprüft", chain.n_events) : t("Dauert wenige Sekunden")}</small>
            </span>
          </span>
          <button onClick={verify}>{t("Jetzt prüfen")}</button>
        </Row>
        {chain && !chain.ok && chain.problems.map((p) => <Row key={p}><span className="error-text">{p}</span></Row>)}
      </Group>
      <TimestampsGroup review={review} />
      {error && <Banner kind="error">{error}</Banner>}
    </>
  );
}
