// Rückzüge und Korrekturen: die Quellen gegen Crossref abgleichen und über jeden Rückzug entscheiden.
// Was geprüft ist, was offen bleibt und was ein Hinweis bedeutet, rechnet der Kern.

import React, { useEffect, useState, useRef } from "react";
import { save } from "@tauri-apps/plugin-dialog";

import { requestId } from "./AiSuggestion";
import { api, errorText, RetractionNotice, RetractionsView, ReviewDetail } from "./api";
import { formatDate, formatNumber, t, tn } from "./i18n";
import { inFolder } from "./settings";
import { Banner, Group, Icon, Modal, Pill, Row, Working, Why } from "./ui";

type Run = (action: () => Promise<string | void>, done?: string) => Promise<void>;

const DECISIONS: { value: string; label: string; hint: string }[] = [
  { value: "kept", label: t("Bleibt eingeschlossen"), hint: t("Die Quelle wird weiter verwendet; die Begründung sagt, warum.") },
  { value: "set_aside", label: t("In der Synthese nicht berücksichtigt"), hint: t("Die Quelle bleibt in der Übersicht, ihre Ergebnisse fließen nicht ein.") },
  { value: "mismatch", label: t("Betrifft diese Quelle nicht"), hint: t("Der Hinweis gehört zu einem anderen Artikel oder ist falsch zugeordnet.") },
];
const DECISION_LABEL: Record<string, string> = Object.fromEntries(DECISIONS.map((d) => [d.value, d.label]));

function summary(view: RetractionsView): string {
  const last = view.checks[view.checks.length - 1];
  const serious = view.rows.filter((r) => r.included && r.serious).length;
  const other = view.rows.filter((r) => r.included && !r.serious).length;
  return t("Geprüft: {checked} DOIs, {serious} mit Rückzug oder Expression of Concern, {other} mit Korrektur oder Nachtrag.", {
    checked: formatNumber(last.n_checked + last.n_unknown),
    serious: formatNumber(serious),
    other: formatNumber(other),
  });
}

/** Dialog: Entscheidung über einen Hinweis, mit Begründung. */
function DecideDialog({ row, onClose, onSave }: { row: RetractionNotice; onClose: () => void; onSave: (decision: string, note: string) => Promise<void> }) {
  const [decision, setDecision] = useState(row.decision?.decision ?? "");
  const [note, setNote] = useState(row.decision?.note ?? "");
  const [busy, setBusy] = useState(false);
  const ready = !!decision && note.trim().length > 0 && !busy;
  const submit = async () => {
    if (!ready) return;
    setBusy(true);
    await onSave(decision, note);
  };
  return (
    <Modal
      title={t("{kind}: Umgang festhalten", { kind: row.kind_label })}
      onClose={onClose}
      footer={<><button onClick={onClose}>{t("Abbrechen")}</button><button className="primary" disabled={!ready} onClick={submit}>{t("Entscheidung speichern")}</button></>}
    >
      <p><strong>{row.title}</strong><br /><small>{[row.authors, row.year].filter(Boolean).join(", ")}</small></p>
      <p className="muted">{t("Die Entscheidung ist ein Vermerk mit Begründung. Sie steht im Methodentext; abgeschlossene Stufen und die Zahlen des Flussdiagramms ändern sich nicht.")}</p>
      {DECISIONS.map((d) => (
        <label key={d.value} className="retraction-choice">
          <input type="radio" name="retraction-decision" checked={decision === d.value} onChange={() => setDecision(d.value)} />
          <span>{d.label}<small>{d.hint}</small></span>
        </label>
      ))}
      <label className="field">
        <span>{t("Begründung")}</span>
        <textarea rows={3} value={note} onChange={(e) => setNote(e.target.value)} />
      </label>
    </Modal>
  );
}

/** Gruppe „Rückzüge und Korrekturen“ im Bereich der Quellen. */
export function RetractionsGroup({ review, run }: { review: ReviewDetail; run: Run }) {
  // Kennung der laufenden Crossref-Prüfung, mit der sie sich anhalten lässt.
  const request = useRef("");
  const [view, setView] = useState<RetractionsView | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState("");
  const [deciding, setDeciding] = useState<RetractionNotice | null>(null);
  const [all, setAll] = useState(false);

  useEffect(() => {
    api.retractions(review.id).then(setView).catch((e) => setError(errorText(e)));
  }, [review]);

  if (error) return <Banner kind="error">{error}</Banner>;
  if (!view) return null;

  async function check(scope: "included" | "all") {
    setBusy(scope);
    request.current = requestId();
    await run(async () => summary(await api.checkRetractions(review.id, scope, request.current)));
    setBusy("");
  }
  // Anhalten gilt ab der nächsten Abfrage an Crossref; vermerkt wird dann nichts.
  const stop = () => void api.aiCancel(request.current).catch(() => undefined);

  async function saveTable() {
    const path = await save({ defaultPath: await inFolder("export", t("rueckzuege.csv"), review.id), filters: [{ name: "CSV", extensions: ["csv"] }] });
    if (path) await run(() => api.exportReport(review.id, "retractions", path), t("Datei gespeichert."));
  }

  const last = view.checks[view.checks.length - 1];
  const shown = view.rows.filter((r) => all || r.included);
  const hidden = view.rows.length - view.rows.filter((r) => r.included).length;

  return (
    <Group
      title={t("Rückzüge und Korrekturen")}
      footer={t("Abgeglichen werden die DOIs mit Crossref, das auch die Daten von Retraction Watch führt; dorthin gehen nur die DOIs.")}
        more={t("Einträge ohne DOI lassen sich nicht prüfen. Über Rückzüge und Expressions of Concern entscheidet die Leitung, Korrekturen sind zur Kenntnis aufgeführt.")}
      action={
        <span className="ft-actions">
          {view.checks.length > 0 && <button className="small" onClick={saveTable}><Icon name="csv" size={13} /> {t("Tabelle speichern")}</button>}
          {view.can_check && (busy === "all" ? <Working onStop={stop}>{t("Fragt Crossref …")}</Working> : <button className="small" disabled={!!busy || view.n_records === 0} onClick={() => check("all")}>{t("Alle Einträge prüfen")}</button>)}
          <Why when={view.can_check && view.n_records === 0}>{t("Noch keine Einträge importiert.")}</Why>
          <Why when={view.can_check && view.n_records > 0 && view.n_included === 0}>{t("Noch keine eingeschlossenen Quellen.")}</Why>
        {view.can_check && (busy === "included" ? <Working onStop={stop}>{t("Fragt Crossref …")}</Working> : <button className="small primary" disabled={!!busy || view.n_included === 0} onClick={() => check("included")}><Icon name="shield" size={13} /> {t("Eingeschlossene prüfen")}</button>)}
        </span>
      }
    >
      <Row>
        <span className="sync-line">
          {last
            ? t("Zuletzt geprüft am {date}: {scope}.", { date: formatDate(last.at), scope: last.scope === "all" ? t("alle Einträge mit DOI") : t("die Einträge der eingeschlossenen Quellen") })
            : t("Noch nicht geprüft.")}
          <small>
            {tn("{n} Eintrag in den eingeschlossenen Quellen", "{n} Einträge in den eingeschlossenen Quellen", view.n_included)}
            {view.without_doi.length > 0 && <>, {t("{n} ohne DOI, nicht prüfbar", { n: view.without_doi.length })}</>}
            {view.unchecked.length > 0 && <>, {t("{n} noch nicht geprüft", { n: view.unchecked.length })}</>}
            {last && last.n_unknown > 0 && <>, {t("{n} DOIs kennt Crossref nicht", { n: last.n_unknown })}</>}
          </small>
        </span>
        {view.open > 0 ? <Pill tone="red">{tn("{n} Entscheidung offen", "{n} Entscheidungen offen", view.open)}</Pill> : last && view.unchecked.length === 0 ? <Pill tone="green">{t("nichts offen")}</Pill> : null}
      </Row>
      {last && shown.length === 0 && (
        <Row><span className="muted">{t("Zu den eingeschlossenen Quellen führt Crossref keinen Rückzug, keine Korrektur und keine Expression of Concern.")}</span></Row>
      )}
      {shown.map((row) => (
        <Row key={`${row.record_id}-${row.notice_doi}`}>
          <span className="sync-line">
            <Pill tone={row.serious ? "red" : undefined}>{row.kind_label}</Pill>{" "}
            {row.title}
            <small>
              {[row.authors.split(/[;,]/)[0], row.year].filter(Boolean).join(" ")}
              {row.date && <>, {t("Hinweis vom {date}", { date: formatDate(row.date) })}</>}
              {", "}<button className="link" onClick={() => api.openUrl(`https://doi.org/${row.notice_doi}`)}>{row.notice_doi}</button>
              {!row.included && <>, {t("nicht eingeschlossen")}</>}
            </small>
            {row.decision && <small><strong>{DECISION_LABEL[row.decision.decision] ?? row.decision.decision}:</strong> {row.decision.note}</small>}
          </span>
          {view.can_check && (row.serious || row.decision) && (
            <button className={row.decision ? "small" : "small primary"} onClick={() => setDeciding(row)}>{row.decision ? t("Ändern") : t("Entscheiden")}</button>
          )}
        </Row>
      ))}
      {hidden > 0 && (
        <Row>
          <button className="link" onClick={() => setAll(!all)}>
            {all ? t("Nur eingeschlossene Quellen zeigen") : tn("{n} Hinweis zu nicht eingeschlossenen Einträgen zeigen", "{n} Hinweise zu nicht eingeschlossenen Einträgen zeigen", hidden)}
          </button>
        </Row>
      )}
      {view.without_doi.length > 0 && (
        <details className="retraction-list">
          <summary>{tn("{n} Eintrag ohne DOI", "{n} Einträge ohne DOI", view.without_doi.length)}</summary>
          <ul>{view.without_doi.map((r) => <li key={r.record_id}>{r.title} <small>{[r.authors.split(/[;,]/)[0], r.year].filter(Boolean).join(" ")}</small></li>)}</ul>
        </details>
      )}
      {deciding && (
        <DecideDialog
          row={deciding}
          onClose={() => setDeciding(null)}
          onSave={async (decision, note) => {
            const row = deciding;
            setDeciding(null);
            await run(async () => void (await api.reviewRetraction(review.id, row.record_id, row.notice_doi, decision, note)), t("Entscheidung festgehalten."));
          }}
        />
      )}
    </Group>
  );
}
