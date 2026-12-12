// Einrichtungsassistent: das Review vor dem Start Schritt für Schritt einrichten. Jeder Schritt speichert
// sofort, wie die Bereiche des Reviews; der Assistent lässt sich wieder öffnen, solange keine Stufe
// geöffnet ist. Ablauf und Teilmengen-Vorgaben werden zu neuen Versionen der Vorlage im Log.

import React, { useEffect, useState } from "react";
import { Link, useNavigate, useParams, useSearchParams } from "react-router-dom";

import { AgreementGate, api, canVote, errorText, GateCheckSpec, ReviewDetail, SetupStation, SetupView, StationChange, SubsetPlan, SubsetRule } from "./api";
import { FormsTab } from "./Forms";
import { t } from "./i18n";
import { LibraryStep } from "./Library";
import { CriteriaTab, ImportsTab, MembersTab, Run } from "./ReviewPage";
import { AgreementInput, RulesGroup } from "./Rules";
import { SearchTab } from "./Search";
import { leaveUnsaved, useRefreshSidebar } from "./shared";
import { SUBSET_RULES } from "./Subsets";
import { Banner, Group, Icon, PageHeader, Pill, Why } from "./ui";

type StepKey = "workflow" | "rules" | "team" | "criteria" | "subsets" | "library" | "search" | "forms" | "overview";

const STEPS: { key: StepKey; label: string }[] = [
  { key: "workflow", label: t("Ablauf") },
  { key: "rules", label: t("Regeln") },
  { key: "team", label: t("Team") },
  { key: "criteria", label: t("Kriterien") },
  { key: "subsets", label: t("Teilmengen") },
  { key: "library", label: t("Literaturverwaltung") },
  { key: "search", label: t("Suche und Import") },
  { key: "forms", label: t("Formulare") },
  { key: "overview", label: t("Übersicht") },
];

/** Prüfungen, die ein Gate enthalten kann, wie die Oberfläche sie nennt. */
const CHECK_LABEL: Record<string, string> = {
  criteria_published: t("Kriterien veröffentlicht"),
  min_writers: t("Mindestzahl an Personen mit Stimme"),
  records_imported: t("Treffer eingelesen"),
  search_documented: t("Suche dokumentiert"),
  no_unresolved_duplicates: t("Mögliche Dubletten entschieden"),
  all_fulltext_status: t("Jeder Volltext beschafft oder als nicht beschaffbar vermerkt"),
  citation_search_documented: t("Zitationssuche festgehalten"),
  all_records_assigned: t("Alle Einträge einer Runde zugeteilt"),
  source_types_set: t("Jede eingeschlossene Quelle hat eine Quellenart"),
  agreement_min: t("Übereinstimmung im Pilot"),
  all_decided: t("Alle Einträge entschieden"),
  no_open_conflicts: t("Keine offenen Konflikte"),
  form_confirmed: t("Formular von der Leitung bestätigt"),
  all_extracted: t("Alle Quellen bearbeitet"),
  no_open_differences: t("Keine offenen Abweichungen"),
  all_sources_assigned: t("Alle Quellen einer Runde zugeteilt"),
  no_unreviewed_retractions: t("Über jeden Rückzug entschieden"),
};

const KIND_LABEL: Record<string, string> = {
  setup: t("Vorbereitung"),
  screening: t("Screening"),
  form: t("Formular"),
  report: t("Bericht"),
};

/** Begründung, die der Assistent für eine neue Version des Ablaufs vorschlägt. */
const SETUP_NOTE = t("Einrichtung vor dem Start");

/** Eine neue Prüfung mit den Werten, die sie braucht. */
function newCheck(check: string): GateCheckSpec {
  if (check === "agreement_min") return { check, percent: 75 };
  if (check === "min_writers") return { check, n: 2 };
  return { check };
}

const sameGate = (a: GateCheckSpec[], b: GateCheckSpec[]) => JSON.stringify(a) === JSON.stringify(b);

/** Schritt „Ablauf“: Stationen der Vorlage verwenden oder weglassen, umbenennen, Gates festlegen. */
function WorkflowStep({ review, setup, run, onNext }: { review: ReviewDetail; setup: SetupView; run: Run; onNext: () => void }) {
  const fresh = () => setup.stations.map((s) => ({ key: s.key, keep: true, label: s.label, gate: s.gate }));
  // Die Seite baut den Schritt mit jeder neuen Version des Ablaufs neu auf (`key`), so passen die Zeilen
  // immer zu den Stationen.
  const [rows, setRows] = useState<StationChange[]>(fresh);
  const [note, setNote] = useState(SETUP_NOTE);
  // Zuerst nur die Übersicht: Die Vorlage passt meist, die Stellschrauben kommen erst auf Wunsch.
  const [adjusting, setAdjusting] = useState(false);
  const manage = review.role === "owner" || review.role === "admin";
  const station = (key: string) => setup.stations.find((s) => s.key === key) as SetupStation;
  const update = (key: string, change: Partial<StationChange>) => setRows(rows.map((r) => (r.key === key ? { ...r, ...change } : r)));
  const changed = rows.filter((r) => {
    const s = station(r.key);
    return !r.keep || r.label.trim() !== s.label || !sameGate(r.gate, s.gate);
  });

  function toggleCheck(row: StationChange, check: string, on: boolean) {
    const gate = on ? [...row.gate, newCheck(check)] : row.gate.filter((g) => g.check !== check);
    update(row.key, { gate });
  }
  function setCheck(row: StationChange, spec: GateCheckSpec) {
    update(row.key, { gate: row.gate.map((g) => (g.check === spec.check ? spec : g)) });
  }

  if (!adjusting) {
    return (
      <Group
        title={t("Ablauf: {template}", { template: setup.template_name })}
        footer={t("So läuft das Review nach der Vorlage. Ein Gate hält die folgenden Stationen zurück, bis seine Prüfungen erfüllt sind.")}
      >
        <ol className="setup-overview">
          {setup.stations.map((s) => (
            <li key={s.key}>
              <strong>{s.label}</strong> <Pill>{KIND_LABEL[s.kind] ?? s.kind}</Pill>
              {s.gate.length > 0 && (
                <small className="muted"> {t("Gate: {checks}", { checks: s.gate.map((g) => CHECK_LABEL[g.check] ?? g.check).join(", ") })}</small>
              )}
            </li>
          ))}
        </ol>
        <div className="inline-actions">
          <button type="button" className="primary" onClick={onNext}>{t("Passt so (empfohlen)")}</button>
          {manage && <button type="button" onClick={() => setAdjusting(true)}>{t("Anpassen …")}</button>}
        </div>
      </Group>
    );
  }

  return (
    <Group
      title={t("Ablauf: {template}", { template: setup.template_name })}
      footer={t("Die Vorlage gibt die Stationen vor. Weglassen lässt sich eine Station, solange sie keine Stufen hat und keine spätere auf ihr aufbaut. Ein Gate sperrt die folgenden Stationen, bis seine Prüfungen erfüllt sind.")}
    >
      <ol className="setup-stations">
        {rows.map((row) => {
          const s = station(row.key);
          return (
            <li key={row.key} className={row.keep ? "" : "dropped"}>
              <div className="setup-station-head">
                <label className="rule-editable">
                  <input type="checkbox" checked={row.keep} disabled={!manage || s.has_stages} onChange={(e) => update(row.key, { keep: e.target.checked })} />
                  {t("verwenden")}
                </label>
                <input value={row.label} disabled={!manage || !row.keep} onChange={(e) => update(row.key, { label: e.target.value })} aria-label={t("Name der Station")} />
                <Pill>{KIND_LABEL[s.kind] ?? s.kind}</Pill>
                {s.has_stages && <small className="muted">{t("hat schon Stufen")}</small>}
              </div>
              {s.description && <p className="muted">{s.description}</p>}
              {row.keep && s.allowed_checks.length > 0 && (
                <div className="setup-gate">
                  <strong>{t("Gate")}</strong>
                  {row.gate.length === 0 && <small className="muted">{t("kein Gate: die Station sperrt nichts")}</small>}
                  {s.allowed_checks.filter((check) => row.gate.some((g) => g.check === check)).map((check) => {
                    const spec = row.gate.find((g) => g.check === check);
                    return (
                      <div key={check} className="setup-check">
                        <label className="rule-editable">
                          <input type="checkbox" checked={!!spec} disabled={!manage} onChange={(e) => toggleCheck(row, check, e.target.checked)} />
                          {CHECK_LABEL[check] ?? check}
                        </label>
                        {spec && check === "agreement_min" && manage && (
                          <AgreementInput value={{ ...spec, check: "agreement_min" } as AgreementGate} onChange={(g) => setCheck(row, g)} />
                        )}
                        {spec && check === "min_writers" && (
                          <input className="narrow-input" type="number" min={1} value={spec.n ?? 2} disabled={!manage} onChange={(e) => setCheck(row, { ...spec, n: Number(e.target.value) })} aria-label={t("Mindestzahl")} />
                        )}
                      </div>
                    );
                  })}
                  {manage && s.allowed_checks.some((check) => !row.gate.some((g) => g.check === check)) && (
                    <select className="setup-add-check" value="" onChange={(e) => e.target.value && toggleCheck(row, e.target.value, true)} aria-label={t("Prüfung ergänzen")}>
                      <option value="">{t("Prüfung ergänzen …")}</option>
                      {s.allowed_checks.filter((check) => !row.gate.some((g) => g.check === check)).map((check) => (
                        <option key={check} value={check}>{CHECK_LABEL[check] ?? check}</option>
                      ))}
                    </select>
                  )}
                </div>
              )}
            </li>
          );
        })}
      </ol>
      {manage && (
        <div className="inline-form">
          <input value={note} onChange={(e) => setNote(e.target.value)} placeholder={t("Begründung der Änderung, erscheint im Bericht")} aria-label={t("Begründung")} />
          <button onClick={() => setRows(fresh())} disabled={changed.length === 0}>{t("Zurücksetzen")}</button>
          <Why when={changed.length > 0 && note.trim() === ""}>{t("Die Begründung fehlt.")}</Why>
        <button className="primary" disabled={changed.length === 0 || note.trim() === ""} onClick={() => run(() => api.adjustStations(review.id, changed, note).then(() => undefined), t("Ablauf gespeichert."))}>
            {t("Ablauf speichern")}
          </button>
        </div>
      )}
    </Group>
  );
}

/** Vorgabe der Teilmengen für eine Station. */
function SubsetPlanEditor({ review, station, run }: { review: ReviewDetail; station: SetupStation; run: Run }) {
  const empty: SubsetPlan = { rule: "random", n: 2, seed: null, people: [] };
  const [plan, setPlan] = useState<SubsetPlan>(station.subsets ?? empty);
  const writers = review.members.filter((m) => canVote(m.role));
  const people = plan.people ?? [];
  const toggle = (id: string) => setPlan({ ...plan, people: people.includes(id) ? people.filter((p) => p !== id) : [...people, id] });
  const save = (next: SubsetPlan | null, done: string) => run(() => api.planSubsets(review.id, station.key, next, SETUP_NOTE).then(() => undefined), done);
  const label = SUBSET_RULES.find(([rule]) => rule === station.subsets?.rule)?.[1];

  return (
    <div className="setup-plan">
      <h4>{station.label} {station.subsets ? <Pill tone="green">{t("{n} Teile, {rule}", { n: station.subsets.n, rule: label ?? "" })}</Pill> : <Pill>{t("ungeteilt")}</Pill>}</h4>
      <div className="inline-actions">
        <select value={plan.rule} onChange={(e) => setPlan({ ...plan, rule: e.target.value as SubsetRule })} aria-label={t("Regel")}>
          {SUBSET_RULES.map(([value, text]) => <option key={value} value={value}>{text}</option>)}
        </select>
        <label>
          {t("Teile")} <input className="narrow-input" type="number" min={2} max={100} value={plan.n} onChange={(e) => setPlan({ ...plan, n: Number(e.target.value) })} />
        </label>
        {plan.rule === "random" && (
          <label>
            {t("Seed")} <input className="narrow-input" type="number" min={0} value={plan.seed ?? ""} placeholder="–" title={t("beim Öffnen gezogen")} onChange={(e) => setPlan({ ...plan, seed: e.target.value === "" ? null : Number(e.target.value) })} />
          </label>
        )}
      </div>
      <div className="roles-picker">
        <div>
          <strong>{t("Reihum vergeben an")}</strong>
          {writers.map((m) => (
            <label key={m.actor_id} className="rule-editable">
              <input type="checkbox" checked={people.includes(m.actor_id)} onChange={() => toggle(m.actor_id)} />
              {m.name}
            </label>
          ))}
          {people.length === 0 && <small className="muted">{t("Ohne Auswahl übernehmen die Personen Teile selbst.")}</small>}
        </div>
      </div>
      <div className="inline-actions">
        <button className="primary" onClick={() => save(plan, t("Vorgabe gespeichert."))}>{t("Vorgabe speichern")}</button>
        {station.subsets && <button onClick={() => save(null, t("Vorgabe entfernt."))}>{t("Vorgabe entfernen")}</button>}
      </div>
    </div>
  );
}

function SubsetsStep({ review, setup, run }: { review: ReviewDetail; setup: SetupView; run: Run }) {
  const stations = setup.stations.filter((s) => (s.kind === "screening" || s.kind === "form") && !s.sample);
  return (
    <Group
      title={t("Teilmengen")}
      footer={t("Eine Vorgabe teilt jede Runde der Station beim Öffnen in Teile und verteilt die gewählten Personen reihum, je Teil so viele, wie die Runde Stimmen braucht.")}
        more={t("Stichproben wie der Pilot bleiben ungeteilt. An der offenen Stufe lässt sich die Aufteilung weiter ändern.")}
    >
      {stations.length === 0 && <p className="muted">{t("Der Ablauf hat keine Station mit Stufen außer Stichproben.")}</p>}
      {stations.map((s) => <SubsetPlanEditor key={`${s.key}-${setup.version}`} review={review} station={s} run={run} />)}
    </Group>
  );
}

/** Übersicht: welcher Schritt erledigt ist, mit Sprung dorthin. */
function OverviewStep({ setup, goTo }: { setup: SetupView; goTo: (step: number) => void }) {
  return (
    <Group
      title={t("Stand der Einrichtung")}
      footer={setup.editable
        ? t("Gestartet wird mit dem Öffnen der ersten Stufe im Ablauf. Danach ist der Assistent geschlossen; Änderungen laufen über die Bereiche des Reviews und brauchen eine Begründung.")
        : t("Das Review läuft. Änderungen laufen über die Bereiche des Reviews und brauchen eine Begründung.")}
    >
      <ul className="checks">
        {setup.steps.map((step) => {
          const index = STEPS.findIndex((s) => s.key === step.key);
          return (
            <li key={step.key} className={step.done ? "check-ok" : "check-bad"}>
              <span className="check-mark"><Icon name={step.done ? "check" : "x"} size={11} /></span>
              <span>
                <button className="link-button" disabled={!setup.editable} onClick={() => goTo(index)}>{STEPS[index]?.label ?? step.key}</button>
                {step.optional && <small>, {t("optional")}</small>}
                {step.detail && <small>, {step.detail}</small>}
              </span>
            </li>
          );
        })}
      </ul>
    </Group>
  );
}

export function SetupPage() {
  const { reviewId = "" } = useParams();
  const refreshSidebar = useRefreshSidebar();
  const navigate = useNavigate();
  const [params, setParams] = useSearchParams();
  const [review, setReview] = useState<ReviewDetail | null>(null);
  const [setup, setSetup] = useState<SetupView | null>(null);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const wanted = Number(params.get("step") ?? 0);
  const step = Number.isInteger(wanted) && wanted >= 0 && wanted < STEPS.length ? wanted : 0;
  const goTo = async (next: number) => {
    if (!(await leaveUnsaved())) return;
    setNotice("");
    setParams(next === 0 ? {} : { step: String(next) });
  };

  async function load() {
    try {
      const [detail, view] = await Promise.all([api.review(reviewId), api.setup(reviewId)]);
      setReview(detail);
      setSetup(view);
    } catch (e) {
      setError(errorText(e));
    }
  }
  useEffect(() => {
    load();
  }, [reviewId]);

  const run: Run = async (action, done = "") => {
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
  };

  if (!review || !setup) return error ? <Banner kind="error">{error}</Banner> : null;
  // Nach dem Start bleibt nur die Übersicht; Änderungen laufen dann über die Bereiche.
  const current = setup.editable ? STEPS[step].key : "overview";
  const stepState = (key: StepKey) => setup.steps.find((s) => s.key === key);
  // Die erste Station, in der Einträge bewertet werden: Dort beginnt die Arbeit.
  const firstStation = setup.stations.find((s) => s.kind === "screening");

  return (
    <div className="wizard setup-wizard">
      <PageHeader
        back={<Link to={`/reviews/${review.id}`} className="back-link"><Icon name="back" size={14} /> {review.title}</Link>}
        title={t("Einrichtung")}
        subtitle={<span>{setup.template_name}</span>}
      />
      {setup.editable && (
        <ol className="wizard-steps" aria-label={t("Schritte")}>
          {STEPS.map((s, i) => {
            const state = stepState(s.key);
            return (
              <li key={s.key} className={i === step ? "current" : state?.done ? "done" : ""} aria-current={i === step ? "step" : undefined}>
                <button type="button" className="link-button" onClick={() => goTo(i)}>
                  <span className="step-num">{state?.done && i !== step ? <Icon name="check" size={12} /> : i + 1}</span> {s.label}
                </button>
              </li>
            );
          })}
        </ol>
      )}
      {!setup.editable && <Banner kind="notice">{t("Das Review ist gestartet: Eine Stufe ist geöffnet. Der Assistent zeigt nur noch den Stand.")}</Banner>}
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      {notice && <Banner kind="notice" onClose={() => setNotice("")}>{notice}</Banner>}

      {current === "workflow" && <WorkflowStep key={setup.version} review={review} setup={setup} run={run} onNext={() => goTo(step + 1)} />}
      {current === "rules" && <RulesGroup review={review} onSaved={(text) => { setNotice(text); load(); }} />}
      {current === "team" && <MembersTab review={review} run={run} />}
      {current === "criteria" && <CriteriaTab review={review} run={run} />}
      {current === "subsets" && <SubsetsStep review={review} setup={setup} run={run} />}
      {current === "library" && <LibraryStep review={review} run={run} />}
      {current === "search" && (
        <>
          {review.n_records > 0 && firstStation && (
            <div className="setup-banner">
              <Icon name="play" size={14} />
              <span>{t("Die Treffer sind eingelesen. Wenn Kriterien und Team stehen, kann es mit „{station}“ losgehen.", { station: firstStation.label })}</span>
              <Link to={`/reviews/${review.id}?open=${firstStation.key}`} className="link-button">{t("Erste Stufe öffnen")}</Link>
            </div>
          )}
          <SearchTab review={review} run={run} />
          <ImportsTab review={review} run={run} wantedOrigin="" />
        </>
      )}
      {current === "forms" && <FormsTab review={review} run={run} />}
      {current === "overview" && <OverviewStep setup={setup} goTo={goTo} />}

      {setup.editable && (
        <div className="sheet-actions">
          {step > 0 && <button type="button" onClick={() => goTo(step - 1)}>{t("Zurück")}</button>}
          <button type="button" onClick={() => navigate(`/reviews/${review.id}`)}>{t("Zum Review")}</button>
          {step < STEPS.length - 1 && <button type="button" className="primary" onClick={() => goTo(step + 1)}>{t("Weiter")}</button>}
        </div>
      )}
    </div>
  );
}
