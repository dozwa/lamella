import React, { useCallback, useEffect, useState } from "react";
import { Link, useParams } from "react-router-dom";
import { ask, save } from "@tauri-apps/plugin-dialog";

import { AgreementMetric, api, canManage, canVote, Conflict, CONFLICT_LABEL, counted, errorText, Estimate, gateText, METRIC_LABEL, reasonsOf, RecordItem, RULE_LABEL, safeFileName, StageDetail, Subsets, Summary, term, TextHits, CarrySource } from "./api";
import { distribute, syncIfLinked } from "./SharedFolder";
import { stageState } from "./ReviewPage";
import { HelpButton } from "./Guidance";
import { formatNumber, formatPercent, t, tn } from "./i18n";
import { inFolder } from "./settings";
import { useRefreshSidebar } from "./shared";
import { SubsetsGroup } from "./Subsets";
import { Glossary, TermText, useThesaurus } from "./Thesaurus";
import { RuleChangeDialog, RuleChangesGroup } from "./Rules";
import { RankingGroup } from "./Ranking";
import { AiScreeningDialog, AiScreeningGroup, ExtendDialog, ExtensionsGroup, VoteImportDialog } from "./TakeOver";
import { Avatar, Banner, DECISION_PARTS, DecisionBar, Empty, Group, Icon, PageHeader, Pill, Row, Stat } from "./ui";

export { DECISION_LABEL } from "./shared";
import { DECISION_LABEL } from "./shared";

/** Ein Eintrag. Ohne `showSource` bleiben Autoren und Zeitschrift ausgeblendet, damit sie das Urteil nicht färben. */
export function RecordView({ record, hits, glossary, large = false, showSource = true }: {
  record: RecordItem;
  /** Schlagwörter und Begriffe aus dem Kern; ohne Angabe bleibt der Text schlicht. */
  hits?: TextHits | null;
  glossary: Glossary;
  large?: boolean;
  showSource?: boolean;
}) {
  const meta = (showSource ? [record.authors, record.journal, record.year] : [record.year]).filter(Boolean).join(", ");
  return (
    <article className={large ? "record record-large" : "record"}>
      <h2>{record.title ? <TermText text={record.title} hits={hits?.title} glossary={glossary} /> : t("(ohne Titel)")}</h2>
      <p className="record-meta">
        {meta}
        {record.doi && showSource && (
          <>, <button className="link" onClick={() => api.openUrl(`https://doi.org/${record.doi}`)}>doi:{record.doi}</button></>
        )}
      </p>
      {record.abstract ? (
        <p className="abstract"><TermText text={record.abstract} hits={hits?.abstract} glossary={glossary} /></p>
      ) : (
        <p className="abstract missing">{t("Kein Abstract vorhanden.")}</p>
      )}
      {record.keywords && <div className="chips">{record.keywords.split(";").map((k) => k.trim()).filter(Boolean).map((k) => <span className="chip" key={k}>{k}</span>)}</div>}
    </article>
  );
}

// ---------------------------------------------------------------- Auswertung

/** Unter so vielen doppelt bewerteten Einträgen sagt eine Übereinstimmung wenig; die Seite nennt dann keine Zahl. */
const MIN_CASES = 10;

function fmt(value: number | null | undefined, digits = 2): string {
  return value === null || value === undefined ? "–" : formatNumber(value, digits);
}

/** Konfidenzintervall, z. B. „95-%-KI 0,41–0,63“. */
function ci(e: Estimate, percent = false): string {
  if (e.ci_low === null || e.ci_high === null) return t("kein Intervall");
  return percent
    ? t("95-%-KI {low}–{high} %", { low: fmt(e.ci_low * 100, 1), high: fmt(e.ci_high * 100, 1) })
    : t("95-%-KI {low}–{high}", { low: fmt(e.ci_low), high: fmt(e.ci_high) });
}

/** Je Stufe eine eigene Seite: Notizen und Gründe zu einem Eintrag gehören zu der Stufe, in der sie getippt wurden. */
export function StagePage() {
  const { stageId = "" } = useParams();
  return <Stage key={stageId} />;
}

function Stage() {
  const { reviewId = "", stageId = "" } = useParams();
  const { glossary } = useThesaurus(reviewId);
  const [detail, setDetail] = useState<StageDetail | null>(null);
  const [summary, setSummary] = useState<Summary | null>(null);
  const [subsets, setSubsets] = useState<Subsets | null>(null);
  const refreshSidebar = useRefreshSidebar();
  const [conflicts, setConflicts] = useState<Conflict[]>([]);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  // Geschlossen, aber das Gate ist nicht erfüllt: kein Erfolg und kein Fehler.
  const [warning, setWarning] = useState("");
  const [taking, setTaking] = useState(false);
  // Frühere Runden (etwa der Pilot) mit eigenen Stimmen zu Einträgen dieser Runde; der Dialog wählt sie vor.
  const [carry, setCarry] = useState<CarrySource[]>([]);
  const [takeFrom, setTakeFrom] = useState<string | undefined>(undefined);
  const [screening, setScreening] = useState(false);
  const [extending, setExtending] = useState(false);
  const [changing, setChanging] = useState(false);
  // Gewählter Hauptgrund je Eintrag für den Konsens „Exclude“
  const [consensusReason, setConsensusReason] = useState<Record<string, string>>({});
  // Auf dieser Seite geklärte Einträge bleiben bis zum Verlassen an ihrem Platz stehen: Nichts rückt nach,
  // und ein Konsens lässt sich noch ändern. `changing` zeigt die Knöpfe wieder.
  // Ausschlüsse mit verschiedenen Hauptgründen: kein Konflikt, aber der Grund lässt sich festlegen.
  const [differing, setDiffering] = useState<Conflict[]>([]);
  // Notiz zum Konsens je Eintrag.
  const [notes, setNotes] = useState<Record<string, string>>({});
  const [cards, setCards] = useState<{ conflict: Conflict; resolved: { decision: string; reason: string | null } | null; changing: boolean }[]>([]);

  const load = useCallback(async () => {
    try {
      const d = await api.stage(reviewId, stageId);
      setDetail(d);
      setCarry(canVote(d.role) && !d.stage.closed ? await api.carrySources(reviewId, stageId).catch(() => []) : []);
      setSummary(await api.summary(reviewId, stageId));
      const open = d.stage.blind_active ? [] : await api.conflicts(reviewId, stageId);
      setConflicts(open);
      setDiffering(d.stage.blind_active ? [] : await api.reasonDifferences(reviewId, stageId).catch(() => []));
      setCards((before) => [
        ...before.flatMap((card) => {
          const still = open.find((c) => c.record.id === card.conflict.record.id);
          if (still) return [{ conflict: still, resolved: null, changing: false }];
          return card.resolved ? [card] : [];
        }),
        ...open.filter((c) => !before.some((card) => card.conflict.record.id === c.record.id)).map((conflict) => ({ conflict, resolved: null, changing: false })),
      ]);
    } catch (e) {
      setError(errorText(e));
    }
  }, [reviewId, stageId]);

  useEffect(() => {
    setCards([]);
    load();
  }, [load]);

  /** Hält den Konsens fest und lässt die Karte als geklärt stehen. */
  async function resolve(conflict: Conflict, decision: string, reason: string | null) {
    const id = conflict.record.id;
    // Wer selbst abgestimmt hat und gegen die Mehrheit der Stimmen entscheidet, soll das bewusst tun.
    const mine = detail?.members.find((m) => m.is_me)?.name;
    const counted = (v: string) => (v === "maybe" && detail?.stage.maybe_as ? detail.stage.maybe_as : v);
    const same = conflict.votes.filter((v) => counted(v.decision) === decision).length;
    if (mine && conflict.votes.some((v) => v.name === mine) && same * 2 < conflict.votes.length) {
      const ok = await ask(t("Die Mehrheit der Stimmen sagt etwas anderes, und du hast selbst abgestimmt. Trotzdem so festhalten?"), {
        title: t("Gegen die Mehrheit entscheiden?"), kind: "warning", okLabel: t("Festhalten"), cancelLabel: t("Abbrechen"),
      });
      if (!ok) return;
    }
    return run(async () => {
      await api.consensus(reviewId, stageId, id, decision, reason, false, notes[id] ?? "");
      setCards((before) => before.map((card) => (card.conflict.record.id === id ? { conflict, resolved: { decision, reason }, changing: false } : card)));
    }, t("Konsens gespeichert."));
  }

  /** `done` ist die Meldung danach; ohne sie meldet die Aktion selbst, wenn sie Text liefert. */
  async function run(action: () => Promise<unknown>, done?: string) {
    setError("");
    setNotice("");
    try {
      const said = await action();
      setNotice(done ?? (typeof said === "string" ? said : ""));
      await load();
    } catch (e) {
      setError(errorText(e));
    }
  }

  if (!detail || !summary) return error ? <Banner kind="error">{error}</Banner> : null;
  const { stage, role, criteria } = detail;
  const manage = canManage(role);
  const records = term(detail.terms, "records", t("Einträge"));
  const d = summary.decisions;
  const a = summary.agreement;
  const maxVotes = Math.max(1, ...(summary.reviewers ?? []).map((r) => r.n_votes));

  async function unblind() {
    const ok = await ask(t("Danach sehen alle, die ein neues Paket bekommen, die Stimmen der anderen. Das lässt sich nicht zurücknehmen."), {
      title: t("Stufe entblinden?"), kind: "warning", okLabel: t("Entblinden"), cancelLabel: t("Abbrechen"),
    });
    if (ok) await run(async () => {
      await api.unblind(reviewId, stageId);
      return distribute(reviewId, t("Stufe entblindet."), detail?.members.length);
    });
  }

  async function closeStage() {
    // Verblindet oder mit offenen Konflikten schließt der Kern nicht; das steht hier vor der Rückfrage.
    setNotice("");
    setWarning("");
    if (stage.blind_active) {
      setError(t("Die Stufe ist noch verblindet. Entblinde sie zuerst und kläre, was offen ist; danach lässt sie sich schließen."));
      return;
    }
    if (conflicts.length > 0 && stage.scope !== "sample" && stage.scope !== "list") {
      setError(t("Offene Konflikte: {n}. Kläre sie zuerst; danach lässt sich die Stufe schließen.", { n: conflicts.length }));
      return;
    }
    // Vorab zeigen, was das Gate der Station ergäbe.
    const gate = await api.gate(reviewId, stageId).catch(() => null);
    let text = t("Danach sind keine Stimmen mehr möglich, auch keine nachgereichten. Der Stand wird als Snapshot festgehalten.");
    if (gate) {
      text += "\n\n";
      text += gate.passed
        ? t("Das Gate der Station ist erfüllt: {gate}.", { gate: gateText(gate) })
        : t("Das Gate der Station ist nicht erfüllt: {gate}. Die nächste Station bleibt gesperrt, bis eine neue Runde das Gate erfüllt oder die Leitung es mit Begründung übersteuert.", { gate: gateText(gate) });
    }
    if (conflicts.length > 0) {
      text += "\n\n";
      text += t("Offene Konflikte: {n}. Nach dem Schließen lassen sie sich nicht mehr klären.", { n: conflicts.length });
    }
    const undecided = (summary?.decisions?.pending ?? 0) + (summary?.decisions?.needs_clarification ?? 0);
    if (undecided > 0) {
      // Hat die Leitung die Sichtung beendet, gehen ungesichtete Einträge nicht weiter, sondern zählen als „nicht gesichtet“.
      const stopped = await api.ranking(reviewId, stageId).then((r) => r.stop).catch(() => null);
      text += "\n\n";
      text += stopped
        ? t("{n} {records} sind nicht entschieden. Die Sichtung ist beendet: Was ohne jede Stimme ist, zählt im Bericht als „nicht gesichtet“.", { n: undecided, records })
        : t("{n} {records} sind noch nicht entschieden, etwa weil eine zweite Stimme fehlt. Sie gehen in die nächste Runde dieser Station.", { n: undecided, records });
    }
    const ok = await ask(text, { title: t("Stufe schließen?"), kind: "warning", okLabel: t("Schließen"), cancelLabel: t("Abbrechen") });
    if (!ok) return;
    setError("");
    setNotice("");
    try {
      const closed = await api.close(reviewId, stageId);
      // Wer noch abstimmt, soll vom Schließen erfahren, bevor weitere Stimmen verloren gehen.
      void syncIfLinked(reviewId).catch(() => null);
      refreshSidebar();
      if (!closed.gate) setNotice(t("Stufe geschlossen, Snapshot erstellt."));
      else if (closed.gate.passed) setNotice(t("Stufe geschlossen, Snapshot erstellt. Gate erfüllt: {gate}.", { gate: gateText(closed.gate) }));
      else setWarning(t("Stufe geschlossen, Snapshot erstellt. Gate nicht erfüllt: {gate}.", { gate: gateText(closed.gate) }));
      await load();
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function exportFile(format: "csv" | "json") {
    const path = await save({ defaultPath: await inFolder("export", `${safeFileName(stage.name)}.${format}`, reviewId), filters: [{ name: format.toUpperCase(), extensions: [format] }] });
    if (path) await run(() => api.exportStage(reviewId, stageId, format, path), format === "csv" ? t("CSV gespeichert.") : t("JSON gespeichert."));
  }

  const counts: Record<string, number> = d ? { ...d } : {};
  // Ist die Stufe geteilt und hat diese Person keine Teilmenge, wird ihr nichts vorgelegt.
  const withoutSubset = canVote(role) && !stage.closed && subsets?.rule != null && !subsets.subsets.some((s) => s.mine) && summary.progress.total === 0;

  return (
    <>
      <PageHeader
        back={<Link to={`/reviews/${reviewId}`} className="back-link"><Icon name="back" size={14} /> {t("Review")}</Link>}
        title={stage.name}
        subtitle={
          <>
            <Pill>{stageState(stage)}</Pill>
            <span>{counted(detail.terms, stage.n_records, "records")}</span>
            <span>{RULE_LABEL[stage.decision_rule] ?? stage.decision_rule}</span>
            {stage.decision_rule === "unanimous" && <span>{t("mind. {n} Stimmen", { n: stage.min_reviewers })}</span>}
            {stage.verify && <span>{stage.verify.scope === "sample"
              ? t("Prüfung von {percent} % der Ausschlüsse, Seed {seed}", { percent: stage.verify.percent ?? "", seed: stage.verify.seed ?? "" })
              : stage.verify.scope === "list"
                ? t("Prüfmenge: vorgegebene Liste ({n} {records})", { n: formatNumber(stage.verify.records?.length ?? 0), records }) + (stage.verify.origin ? `, ${stage.verify.origin}` : "")
                : t("Prüfung aller Ausschlüsse")}</span>}
            {stage.conflict_rule !== "discussion" && <span>{t("Klärung: {rule}", { rule: CONFLICT_LABEL[stage.conflict_rule] ?? stage.conflict_rule })}</span>}
            {stage.seed !== null && <span>{t("Stichprobe, Seed {seed}", { seed: stage.seed })}</span>}
            {stage.reason_required && <span>{t("Ausschluss nur mit Hauptgrund")}</span>}
            {criteria.version > 0 && <span>{t("Kriterien Version {version}", { version: criteria.version })}</span>}
          </>
        }
        help={<HelpButton reviewId={reviewId} station={stage.station} context={stage.name} />}
      >
        {!stage.blind_active && <button onClick={() => exportFile("csv")} title={t("Entscheidung und Stimmen je Eintrag als Tabelle")}><Icon name="csv" size={14} /> CSV</button>}
        {!stage.blind_active && <button onClick={() => exportFile("json")} title={t("Wie die CSV, dazu Gründe, Notizen und Klärung")}><Icon name="csv" size={14} /> JSON</button>}
        {canVote(role) && !stage.closed && (
          <button onClick={() => { setTakeFrom(undefined); setTaking(true); }} title={t("Eigene Entscheidungen aus einer früheren Runde oder aus einer Datei eines anderen Programms übernehmen")}><Icon name="upload" size={14} /> {t("Übernehmen")}</button>
        )}
        {manage && !stage.closed && !stage.form_id && (
          <button onClick={() => setChanging(true)} title={t("Regeln dieser Runde mit Begründung ändern")}><Icon name="gear" size={14} /> {t("Regeln ändern")}</button>
        )}
        {manage && !stage.closed && stage.decision_rule === "single_verified" && (
          <button onClick={() => setExtending(true)} title={t("Weitere Einträge bekommen eine zweite Stimme")}><Icon name="plus" size={14} /> {t("Prüfmenge erweitern")}</button>
        )}
        {manage && !stage.closed && (
          <button onClick={() => setScreening(true)} title={t("Ergebnis eines KI-Screenings einlesen, das außerhalb der App lief")}><Icon name="spark" size={14} /> {t("KI-Screening")}</button>
        )}
        {manage && stage.blind_active && <button onClick={unblind}><Icon name="eye" size={14} /> {t("Entblinden")}</button>}
        {manage && !stage.closed && <button onClick={closeStage}><Icon name="lock" size={14} /> {t("Schließen")}</button>}
        {canVote(role) && !stage.closed && (
          <Link className={`button${withoutSubset ? "" : " primary"}`} to={`/reviews/${reviewId}/stages/${stageId}/screen`}><Icon name="play" size={14} /> {t("Screenen")}</Link>
        )}
      </PageHeader>
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      {notice && <Banner kind="notice" onClose={() => setNotice("")}>{notice}</Banner>}
      {warning && <Banner kind="warning" onClose={() => setWarning("")}>{warning}</Banner>}
      {carry.length > 0 && !taking && (
        <Banner kind="notice">
          {carry.map((c) => (
            <div key={c.stage_id} className="inline-actions">
              <span>{tn("In „{name}“ hast du {n} dieser {records} schon bewertet.", "In „{name}“ hast du {n} dieser {records} schon bewertet.", c.n_votes, { name: c.name, records })}</span>
              <button className="small" onClick={() => { setTakeFrom(c.stage_id); setTaking(true); }}>{t("Stimmen übernehmen")}</button>
            </div>
          ))}
        </Banner>
      )}
      {taking && (
        <VoteImportDialog
          reviewId={reviewId}
          stageId={stageId}
          from={takeFrom}
          records={records}
          onClose={() => setTaking(false)}
          onDone={async (text) => {
            setTaking(false);
            setNotice(text);
            await load();
          }}
        />
      )}

      {changing && (
        <RuleChangeDialog
          reviewId={reviewId}
          stage={stage}
          members={detail.members}
          onClose={() => setChanging(false)}
          onDone={async (text) => {
            setChanging(false);
            setNotice(text);
            await load();
          }}
        />
      )}
      {extending && (
        <ExtendDialog
          reviewId={reviewId}
          stageId={stageId}
          records={records}
          onClose={() => setExtending(false)}
          onDone={async (text) => {
            setExtending(false);
            setNotice(text);
            await load();
          }}
        />
      )}
      {screening && (
        <AiScreeningDialog
          reviewId={reviewId}
          stageId={stageId}
          records={records}
          onClose={() => setScreening(false)}
          onDone={async (text) => {
            setScreening(false);
            setNotice(text);
            await load();
          }}
        />
      )}

      <div className="stats">
        <Stat
          label={t("Dein Fortschritt")}
          value={summary.progress.total === 0 ? "–" : `${summary.progress.done} / ${summary.progress.total}`}
          detail={withoutSubset
            ? t("Du hast noch keine Teilmenge. Übernimm unten eine.")
            : summary.progress.total === 0
            ? t("Gerade ist nichts für dich offen.")
            : t("{percent} % bewertet", { percent: Math.round((summary.progress.done / Math.max(summary.progress.total, 1)) * 100) })}
        />
        {a && a.percent.n_items > 0 && a.percent.n_items < MIN_CASES && (
          <Stat label={t("Übereinstimmung")} value="–" detail={t("zu wenige Fälle: {n} von mindestens {min} doppelt bewerteten {records}", { n: a.percent.n_items, min: MIN_CASES, records })} />
        )}
        {a && a.percent.n_items >= MIN_CASES && ((a) => {
          // Die Maßzahl des Gates steht zuerst; Prozent und Alpha folgen, wenn sie nicht selbst das Gate sind.
          const metric = (summary.gate?.metric ?? "percent") as AgreementMetric;
          const weakest = (pick: (p: (typeof a.cohen_pairs)[number]) => number | null) => {
            const values = a.cohen_pairs.map(pick).filter((v): v is number => v !== null);
            return values.length ? Math.min(...values) : null;
          };
          const percent = <Stat key="percent" label={t("Übereinstimmung")} value={a.percent.percent_agreement == null ? "–" : formatPercent(a.percent.percent_agreement * 100, 1)} detail={`${ci(a.percent_ci, true)}, ${a.percent.n_items} ${records}`} />;
          const alpha = <Stat key="alpha" label={t("Krippendorffs Alpha")} value={fmt(a.krippendorff.alpha)} detail={ci(a.alpha_ci)} />;
          const gate = summary.gate;
          const first = !gate ? null
            : metric === "percent" ? <Stat key="gate" label={METRIC_LABEL.percent} value={a.percent.percent_agreement == null ? "–" : formatPercent(a.percent.percent_agreement * 100, 1)} detail={`${t("Gate: {requirement}", { requirement: gate.requirement })}; ${ci(a.percent_ci, true)}, ${a.percent.n_items} ${records}`} />
            : metric === "alpha" ? <Stat key="gate" label={METRIC_LABEL.alpha} value={fmt(a.krippendorff.alpha)} detail={`${t("Gate: {requirement}", { requirement: gate.requirement })}; ${ci(a.alpha_ci)}`} />
            : metric === "cohen" ? <Stat key="gate" label={METRIC_LABEL.cohen} value={fmt(weakest((p) => p.kappa))} detail={t("Gate: {requirement}; schwächstes Paar", { requirement: gate.requirement })} />
            : metric === "pabak" ? <Stat key="gate" label={METRIC_LABEL.pabak} value={fmt(weakest((p) => p.pabak))} detail={t("Gate: {requirement}; schwächstes Paar", { requirement: gate.requirement })} />
            : <Stat key="gate" label={METRIC_LABEL[metric]} value="–" detail={t("Gate: {requirement}; berechnet beim Schließen", { requirement: gate.requirement })} />;
          return [first, metric !== "percent" || !gate ? percent : null, metric !== "alpha" || !gate ? alpha : null];
        })(a)}
        {!a && <Stat label={t("Konflikte")} value={<Icon name="lock" size={20} />} detail={t("sichtbar nach dem Entblinden")} />}
      </div>

      {d && (
        <Group title={t("Entscheidungen")}>
          <div className="decisions">
            <DecisionBar counts={counts} />
            <div className="decision-legend">
              {DECISION_PARTS.map((p) => (
                <Stat key={p.key} tone={p.tone} label={p.label} value={formatNumber(counts[p.key] ?? 0)} />
              ))}
            </div>
          </div>
        </Group>
      )}

      <RuleChangesGroup stage={stage} />

      <ExtensionsGroup
        items={detail.extensions}
        manage={manage && !stage.closed}
        records={records}
        onWithdraw={async (id) => {
          const ok = await ask(t("Die Einträge der Erweiterung brauchen dann keine zweite Stimme mehr; abgegebene Stimmen bleiben."), {
            title: t("Erweiterung zurücknehmen?"), kind: "warning", okLabel: t("Zurücknehmen"), cancelLabel: t("Abbrechen"),
          });
          if (ok) await run(() => api.withdrawExtension(reviewId, stageId, id), t("Erweiterung zurückgenommen."));
        }}
      />

      <AiScreeningGroup
        items={detail.ai_screenings}
        withdrawn={detail.ai_withdrawn}
        manage={manage && !stage.closed}
        records={records}
        onWithdraw={async (entry) => {
          const ok = await ask(t("Das KI-Screening gilt dann nicht mehr für diese Runde. Es bleibt im Log und lässt sich wiederherstellen."), {
            title: t("KI-Screening zurücknehmen?"), kind: "warning", okLabel: t("Zurücknehmen"), cancelLabel: t("Abbrechen"),
          });
          if (ok) await run(() => api.withdrawAiScreening(reviewId, stageId, entry), t("KI-Screening zurückgenommen."));
        }}
        onRestore={(entry) => run(() => api.restoreAiScreening(reviewId, stageId, entry), t("KI-Screening wiederhergestellt."))}
      />

      <RankingGroup reviewId={reviewId} stageId={stageId} units={records} onChange={load} stamp={summary} />

      {detail.members.filter((m) => canVote(m.role)).length > 1 && <SubsetsGroup reviewId={reviewId} stageId={stageId} units={records} verified={stage.decision_rule === "single_verified"} onChange={load} onView={setSubsets} stamp={summary} />}

      {summary.reviewers && (
        <Group title={t("Team")} footer={stage.blind_active ? t("Verblindet: Hier steht nur, wie viele Stimmen eingegangen sind. Neue Stimmen kommen über Rückmeldungen herein.") : undefined}>
          {summary.reviewers.length === 0 && <Row><span className="muted">{t("Noch keine Stimmen eingegangen.")}</span></Row>}
          {summary.reviewers.map((r) => (
            <Row key={r.name}>
              <span className="person"><Avatar name={r.name} /> {r.name}</span>
              <span className="meter-cell">
                {r.n_open ? <span className="pill-open">{t("{n} offen", { n: formatNumber(r.n_open) })}</span> : null}
                <span className="meter"><span style={{ width: `${(r.n_votes / Math.max(stage.n_records, maxVotes)) * 100}%` }} /></span>
                <span className="num">{r.n_votes}</span>
              </span>
            </Row>
          ))}
        </Group>
      )}

      {a && a.cohen_pairs.length > 0 && a.percent.n_items >= MIN_CASES && (
        <Group title={t("Paare")} footer={t("Kappa allein kann bei seltenen Einschlüssen täuschen (Kappa-Paradox); deshalb stehen Prozent und PABAK daneben. Intervalle: Perzentil-Bootstrap über die Einträge.")}>
          <table className="table">
            <thead><tr><th>{t("Paar")}</th><th className="num">{records}</th><th className="num">{t("Übereinstimmung")}</th><th className="num">Kappa</th><th className="num">PABAK</th></tr></thead>
            <tbody>
              {a.cohen_pairs.map((p) => (
                <tr key={`${p.rater_a}-${p.rater_b}`}>
                  <td>{p.rater_a}, {p.rater_b}</td>
                  <td className="num">{p.n_items}</td>
                  <td className="num">{p.p_o == null ? "–" : formatPercent(p.p_o * 100, 1)}</td>
                  <td className="num">{fmt(p.kappa)}</td>
                  <td className="num">{fmt(p.pabak)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </Group>
      )}

      {!stage.blind_active && (
        <>
          <h2 className="section-title">{t("Klärung")} <span className="count">{conflicts.length}</span></h2>
          {cards.length === 0 && <Empty icon="check" title={t("Keine offenen Konflikte")} />}
          {cards.map(({ conflict: c, resolved, changing }) => (
            <div className={resolved ? "conflict resolved" : "conflict"} key={c.record.id}>
              <RecordView record={c.record} hits={c.hits} glossary={glossary} />
              <div className="votes">
                {!resolved && c.status === "needs_clarification" && <Pill tone="violet"><Icon name="flag" size={11} /> {t("als nicht entscheidbar markiert")}</Pill>}
                {c.votes.map((v) => (
                  <div className="vote-chip" key={v.name}>
                    <Avatar name={v.name} size={22} />
                    <span>
                      <strong>{v.name}</strong> <span className={`decision-text d-${v.decision}`}>{DECISION_LABEL[v.decision] ?? v.decision}</span>
                      {v.ai && <span className="ai-mark" title={t("Diese Person hatte zu dem Eintrag einen KI-Vorschlag eingeholt.")}><Icon name="spark" size={11} /> {t("KI-Vorschlag: {decision}", { decision: DECISION_LABEL[v.ai] ?? v.ai })}</span>}
                      {(v.primary_reason || v.reasons.length > 0 || v.note) && (
                        <small>{[v.primary_reason && t("Hauptgrund {reason}", { reason: v.primary_reason }), v.reasons.join(", "), v.note].filter(Boolean).join("; ")}</small>
                      )}
                    </span>
                  </div>
                ))}
              </div>
              {resolved && !changing && (
                <div className="conflict-actions">
                  <Pill tone="green"><Icon name="check" size={11} /> {t("Geklärt: {decision}", { decision: [DECISION_LABEL[resolved.decision] ?? resolved.decision, resolved.reason].filter(Boolean).join(", ") })}</Pill>
                  {canVote(role) && !stage.closed && (
                    <button className="small" onClick={() => setCards(cards.map((card) => (card.conflict.record.id === c.record.id ? { ...card, changing: true } : card)))}>{t("Ändern")}</button>
                  )}
                </div>
              )}
              {canVote(role) && !stage.closed && (!resolved || changing) && (
                <div className="conflict-actions">
                  <span className="muted">{t("Konsens")}</span>
                  <input className="conflict-note" value={notes[c.record.id] ?? ""} onChange={(e) => setNotes({ ...notes, [c.record.id]: e.target.value })} placeholder={t("Notiz (optional)")} aria-label={t("Notiz zum Konsens")} />
                  <button className="vote-include small" onClick={() => resolve(c, "include", null)}><Icon name="check" size={14} /> Include</button>
                  {stage.reason_required && (
                    <select value={consensusReason[c.record.id] ?? ""} onChange={(e) => setConsensusReason({ ...consensusReason, [c.record.id]: e.target.value })} aria-label={t("Hauptgrund für den Ausschluss")}>
                      <option value="">{t("Hauptgrund …")}</option>
                      {reasonsOf(criteria).map((r) => <option key={r.code} value={r.code}>{r.code} {r.text}</option>)}
                    </select>
                  )}
                  <button
                    className="vote-exclude small"
                    disabled={stage.reason_required && !consensusReason[c.record.id]}
                    onClick={() => resolve(c, "exclude", consensusReason[c.record.id] || null)}
                  >
                    <Icon name="x" size={14} /> Exclude
                  </button>
                </div>
              )}
            </div>
          ))}
          {differing.length > 0 && (
            <>
              <h2 className="section-title">{t("Gründe uneinig")} <span className="count">{differing.length}</span></h2>
              <p className="muted">{t("Alle schließen aus, nennen aber verschiedene Hauptgründe. Das hält nichts auf: Ohne Festlegung gilt der erste Grund in der Reihenfolge der Kriterien, und der Methodentext nennt die Zahl.")}</p>
              {differing.map((c) => (
                <div className="conflict" key={c.record.id}>
                  <RecordView record={c.record} hits={c.hits} glossary={glossary} />
                  <div className="votes">
                    {c.votes.map((v) => (
                      <div className="vote-chip" key={v.name}>
                        <Avatar name={v.name} size={22} />
                        <span><strong>{v.name}</strong> {v.primary_reason && t("Hauptgrund {reason}", { reason: v.primary_reason })}</span>
                      </div>
                    ))}
                  </div>
                  {canVote(role) && !stage.closed && (
                    <div className="conflict-actions">
                      <select value={consensusReason[c.record.id] ?? ""} onChange={(e) => setConsensusReason({ ...consensusReason, [c.record.id]: e.target.value })} aria-label={t("Hauptgrund für den Ausschluss")}>
                        <option value="">{t("Hauptgrund …")}</option>
                        {reasonsOf(criteria).map((r) => <option key={r.code} value={r.code}>{r.code} {r.text}</option>)}
                      </select>
                      <input className="conflict-note" value={notes[c.record.id] ?? ""} onChange={(e) => setNotes({ ...notes, [c.record.id]: e.target.value })} placeholder={t("Notiz (optional)")} aria-label={t("Notiz zum Konsens")} />
                      <button className="small" disabled={!consensusReason[c.record.id]} onClick={() => run(
                        () => api.consensus(reviewId, stageId, c.record.id, "exclude", consensusReason[c.record.id], false, notes[c.record.id] ?? ""),
                        t("Grund festgelegt."),
                      )}>{t("Grund festlegen")}</button>
                    </div>
                  )}
                </div>
              ))}
            </>
          )}
        </>
      )}
    </>
  );
}
