// Bericht: Flussdiagramm, Zahlen je Ebene, Protokoll mit Abweichungen, Anhänge und Checkliste. Alles
// kommt fertig aus dem Kern; hier wird nur angezeigt und gespeichert.

import React, { useEffect, useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";

import { AiEvaluation, api, canManage, Checklist, errorText, Estimate, FlowLevel, Protocol, Rate, Report, ReportFileKind, ReviewDetail, StationSensitivity, term } from "./api";
import { inFolder, saveProjectSettings, useProjectSettings } from "./settings";
import { capital, formatDate, formatNumber, formatPercent, Key, outputLanguage, t, tIn, tn } from "./i18n";
import { today } from "./Search";
import { Banner, Empty, Group, Icon, LanguageSelect, Pill, Row, Stat, Why, Confirmed } from "./ui";
import { PublicationDialog } from "./Publication";
import { MetaAggregationGroup } from "./MetaAggregation";

type Run = (action: () => Promise<string | void>, done?: string) => Promise<void>;

// Dateinamen sind Schlüssel des Katalogs; gespeichert wird unter dem Namen in der Sprache des Berichts.
const FILES: Record<ReportFileKind, { name: Key; type: string; extension: string }> = {
  diagram: { name: "flussdiagramm.svg", type: "SVG", extension: "svg" },
  excluded: { name: "ausgeschlossene-volltexte.csv", type: "CSV", extension: "csv" },
  included: { name: "eingeschlossen.ris", type: "RIS", extension: "ris" },
  sources: { name: "eingeschlossene-quellen.csv", type: "CSV", extension: "csv" },
  search: { name: "suchanhang.md", type: "Markdown", extension: "md" },
  methods: { name: "methoden-auswahl.md", type: "Markdown", extension: "md" },
  table: { name: "tabelle-quellen.csv", type: "CSV", extension: "csv" },
  deviations: { name: "protokoll-abweichungen.md", type: "Markdown", extension: "md" },
  checklist: { name: "checkliste.md", type: "Markdown", extension: "md" },
  groups: { name: "tabelle-gruppen.csv", type: "CSV", extension: "csv" },
  appraisal: { name: "bewertung.csv", type: "CSV", extension: "csv" },
  appraisal_traffic: { name: "bewertung-ampel.svg", type: "SVG", extension: "svg" },
  appraisal_domains: { name: "bewertung-domaenen.svg", type: "SVG", extension: "svg" },
  ai_evaluation: { name: "ki-auswertung.csv", type: "CSV", extension: "csv" },
  sensitivity: { name: "sensitivitaet.csv", type: "CSV", extension: "csv" },
  overlap: { name: "ueberschneidung.csv", type: "CSV", extension: "csv" },
  overlap_matrix: { name: "ueberschneidung.svg", type: "SVG", extension: "svg" },
  findings: { name: "befunde.csv", type: "CSV", extension: "csv" },
  meta_aggregation: { name: "meta-aggregation.csv", type: "CSV", extension: "csv" },
  timeline: { name: "zeitleiste.svg", type: "SVG", extension: "svg" },
  retractions: { name: "rueckzuege.csv", type: "CSV", extension: "csv" },
};

/** Stufe der Überschneidung nach Pieper et al. (2014), aus der CCA (0–1). */
function ccaLevel(cca: number): string {
  const percent = 100 * cca;
  if (percent <= 5) return t("leicht");
  if (percent <= 10) return t("mäßig");
  if (percent <= 15) return t("hoch");
  return t("sehr hoch");
}

const DEVIATION_LABEL: Record<string, string> = {
  criteria: t("Kriterien"),
  search: t("Suche"),
  form: t("Formular"),
  workflow: t("Ablauf"),
  gate: t("Gate"),
};

const CHECK_STATUS: Record<string, { label: string; tone: string }> = {
  ready: { label: t("liegt vor"), tone: "green" },
  open: { label: t("fehlt noch"), tone: "yellow" },
  manual: { label: t("selbst schreiben"), tone: "gray" },
  optional: { label: t("freiwillig"), tone: "gray" },
};

/** Vergrößerung des PNG gegenüber dem SVG: genug für den Druck in Spaltenbreite. */
const PNG_SCALE = 4;

/** Zeichnet das SVG des Kerns als PNG: schwarze Schrift auf weißem Grund, als Base64 ohne Vorspann. */
function svgToPng(svg: string): Promise<string> {
  return new Promise((resolve, reject) => {
    const failed = () => reject(new Error(t("Das Diagramm ließ sich nicht als Bild zeichnen.")));
    const image = new Image();
    image.onload = () => {
      const canvas = document.createElement("canvas");
      canvas.width = image.naturalWidth * PNG_SCALE;
      canvas.height = image.naturalHeight * PNG_SCALE;
      const context = canvas.getContext("2d");
      if (!context || canvas.width === 0) return failed();
      context.fillStyle = "#ffffff";
      context.fillRect(0, 0, canvas.width, canvas.height);
      context.drawImage(image, 0, 0, canvas.width, canvas.height);
      try {
        resolve(canvas.toDataURL("image/png").split(",")[1]);
      } catch {
        failed();
      }
    };
    image.onerror = failed;
    image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
  });
}

function RegistrationForm({ protocol, onSave, onCancel }: {
  protocol: Protocol;
  onSave: (date: string, registry: string, identifier: string, note: string) => void;
  onCancel: () => void;
}) {
  const r = protocol.registration;
  const [date, setDate] = useState(r?.registered_on ?? today());
  const [registry, setRegistry] = useState(r?.registry ?? "");
  const [identifier, setIdentifier] = useState(r?.identifier ?? "");
  const [note, setNote] = useState(r?.note ?? "");
  return (
    <form
      className="search-form"
      onSubmit={(e) => {
        e.preventDefault();
        onSave(date, registry, identifier, note);
      }}
    >
      <Row>
        <label htmlFor="p-date">{t("Registriert am")}</label>
        <input id="p-date" type="date" value={date} onChange={(e) => setDate(e.target.value)} required />
      </Row>
      <Row>
        <label htmlFor="p-registry">{t("Register oder Ort")} <small>{t("z. B. OSF, Zeitschrift, internes Dokument")}</small></label>
        <input id="p-registry" value={registry} onChange={(e) => setRegistry(e.target.value)} required />
      </Row>
      <Row>
        <label htmlFor="p-id">{t("Kennung oder Adresse")} <small>{t("falls vorhanden")}</small></label>
        <input id="p-id" value={identifier} onChange={(e) => setIdentifier(e.target.value)} />
      </Row>
      <Row>
        <label htmlFor="p-note">{t("Anmerkung")}</label>
        <input id="p-note" value={note} onChange={(e) => setNote(e.target.value)} />
      </Row>
      <div className="sheet-actions">
        <button type="button" onClick={onCancel}>{t("Abbrechen")}</button>
        <button className="primary" type="submit">{r ? t("Angaben berichtigen") : t("Registrierung festhalten")}</button>
      </div>
    </form>
  );
}

function ProtocolGroup({ protocol, manage, onRegister, onSave }: {
  protocol: Protocol;
  manage: boolean;
  onRegister: (date: string, registry: string, identifier: string, note: string) => Promise<void>;
  onSave: () => void;
}) {
  const [editing, setEditing] = useState(false);
  const r = protocol.registration;
  return (
    <Group
      title={t("Protokoll und Abweichungen")}
      action={
        <span className="report-actions">
          {manage && !editing && <button className="small" onClick={() => setEditing(true)}>{r ? t("Berichtigen") : t("Registrierung eintragen")}</button>}
          <button className="small" onClick={onSave}><Icon name="download" size={13} /> {t("Speichern")}</button>
        </span>
      }
      footer={
        r
          ? t("Als Abweichung zählt jede neue Version von Kriterien, Suchen und Ablauf seit dem Eintrag der Registrierung, dazu jede Formularänderung nach der Bestätigung und jedes übersteuerte Gate. Der Zeitpunkt des ersten Eintrags bleibt, auch wenn die Angaben berichtigt werden.")
          : t("Ohne Registrierung fehlt der Bezugspunkt: Es erscheinen nur Formularänderungen nach der Bestätigung und übersteuerte Gates. Trag die Registrierung ein, bevor Kriterien oder Suchen geändert werden.")
      }
    >
      {editing ? (
        <RegistrationForm
          protocol={protocol}
          onCancel={() => setEditing(false)}
          onSave={async (...args) => {
            await onRegister(...args);
            setEditing(false);
          }}
        />
      ) : (
        <>
          <div className="report-file">
            <div>
              <strong>{r ? t("Registriert am {date}: {registry}", { date: formatDate(r.registered_on), registry: r.registry }) : t("Kein Protokoll registriert")}</strong>
              {r && (r.identifier || r.note) && <span className="muted">{[r.identifier, r.note].filter(Boolean).join(", ")}</span>}
              {r && (
                <span className="muted">
                  {r.corrected
                    ? t("Im Review festgehalten am {date}, später berichtigt", { date: formatDate(r.recorded_at.slice(0, 10)) })
                    : t("Im Review festgehalten am {date}", { date: formatDate(r.recorded_at.slice(0, 10)) })}
                </span>
              )}
            </div>
          </div>
          {protocol.deviations.length === 0 && <div className="report-file"><div><span className="muted">{t("Keine Abweichungen.")}</span></div></div>}
          {protocol.deviations.map((d, i) => (
            <div className="report-file" key={i}>
              <div>
                <strong>{d.title}</strong>
                <span className="muted">{formatDate(d.at.slice(0, 10))}, {d.note || t("ohne Begründung")}</span>
              </div>
              <Pill tone={d.kind === "gate" ? "yellow" : "blue"}>{DEVIATION_LABEL[d.kind] ?? d.kind}</Pill>
            </div>
          ))}
        </>
      )}
    </Group>
  );
}

function ChecklistGroup({ checklist, onSave }: { checklist: Checklist; onSave: () => void }) {
  const ready = checklist.items.filter((i) => i.status === "ready").length;
  const open = checklist.items.filter((i) => i.status === "open").length;
  return (
    <Group
      title={t("Checkliste {name}", { name: checklist.name })}
      action={<button className="small" onClick={onSave}><Icon name="download" size={13} /> {t("Speichern")}</button>}
      footer={tn(
        "{ready} von {total} Punkten deckt das Review mit Material ab, {n} fehlt noch. Die Punkte stehen hier in eigenen Worten; maßgeblich ist die veröffentlichte Checkliste.",
        "{ready} von {total} Punkten deckt das Review mit Material ab, {n} fehlen noch. Die Punkte stehen hier in eigenen Worten; maßgeblich ist die veröffentlichte Checkliste.",
        open,
        { ready, total: checklist.items.length },
      )}
    >
      <table className="table checklist">
        <thead><tr><th>{t("Nr.")}</th><th>{t("Punkt")}</th><th>{t("Stand")}</th><th>{t("Material")}</th></tr></thead>
        <tbody>
          {checklist.items.map((item) => (
            <tr key={item.number}>
              <td>{item.number}</td>
              <td>{item.topic}<div className="muted small-text">{item.section}</div></td>
              <td><Pill tone={CHECK_STATUS[item.status]?.tone}>{CHECK_STATUS[item.status]?.label ?? item.status}</Pill></td>
              <td className="muted">{item.material}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </Group>
  );
}

/** Anteil, darunter 95-%-Intervall und Fälle; ohne Fälle ein Strich. */
function RateCell({ r }: { r: Rate }) {
  if (r.value === null || r.low === null || r.high === null) return <td>–<div className="muted small-text">{t("keine Fälle")}</div></td>;
  return (
    <td>
      {formatPercent(100 * r.value, 1)}
      <div className="muted small-text">{formatNumber(100 * r.low, 1)}–{formatPercent(100 * r.high, 1)}</div>
      <div className="muted small-text">{t("{k} von {n}", { k: r.k, n: r.n })}</div>
    </td>
  );
}

/** Kappa oder PABAK, darunter das Bootstrap-Intervall. */
function EstimateCell({ e }: { e: Estimate }) {
  if (e.value === null) return <td>–<div className="muted small-text">{t("nicht bestimmbar")}</div></td>;
  return (
    <td>
      {formatNumber(e.value, 2)}
      {e.ci_low !== null && e.ci_high !== null && (
        <div className="muted small-text">{formatNumber(e.ci_low, 2)} {t("bis")} {formatNumber(e.ci_high, 2)}</div>
      )}
    </td>
  );
}

/** KI-Vorschläge gemessen an den Entscheidungen der Menschen: Screening je Station und Modell, Extraktion je Feld. */
/** Was-wäre-wenn der Auswahlregeln: je Station, was andere Lesarten der Stimmen entschieden hätten. */
function SensitivityGroup({ stations, onSave }: { stations: StationSensitivity[]; onSave: () => void }) {
  return (
    <Group
      title={t("Sensitivität der Auswahlregel")}
      action={<button className="small" onClick={onSave}><Icon name="csv" size={13} /> {t("Speichern")}</button>}
      footer={t("Nachgerechnet aus den Einzelstimmen, für Einträge mit Entscheidung und mindestens zwei Stimmen.")}
        more={t("Zu Einträgen, die unter einer anderen Regel weitergekommen wären, gibt es in späteren Stationen keine Stimmen; eine Schätzung übersehener Einträge lässt sich daraus nicht ableiten. Verblindete Stufen fehlen.")}
    >
      {stations.map((s) => (
        <table className="table ai-evaluation" key={s.station}>
          <thead>
            <tr>
              <th>
                {s.label}
                <div className="muted small-text">
                  {t("{n} verglichen, {included} eingeschlossen", { n: s.n_compared, included: s.n_included })}
                </div>
              </th>
              <th>{t("Eingeschlossen")}</th><th>{t("Zusätzlich ein")}</th><th>{t("Zusätzlich aus")}</th>
              <th title={t("Einträge, die diese Lesart ausgeschlossen hätte und die am Ende des Reviews eingeschlossen sind.")}>{t("Davon am Ende eingeschlossen")}</th>
            </tr>
          </thead>
          <tbody>
            {s.scenarios.map((x) => (
              <tr key={x.key}>
                <td>{x.label}</td><td>{x.n_include}</td>
                <td>{x.to_include > 0 ? `+${x.to_include}` : "0"}</td>
                <td>{x.to_exclude > 0 ? `−${x.to_exclude}` : "0"}</td>
                <td>{x.to_exclude > 0 ? x.lost : "–"}</td>
              </tr>
            ))}
            <tr>
              <td colSpan={5} className="muted small-text" style={{ whiteSpace: "normal" }}>
                {t("Uneinige Stimmen: {n}. Entschieden für den Einschluss: {inc}, für den Ausschluss: {exc} (Diskussion {d}, dritte Person {third}, Leitung {lead}, Regel der Stufe {rule}).", {
                  n: s.conflicts.n, inc: s.conflicts.to_include, exc: s.conflicts.to_exclude, d: s.conflicts.discussion,
                  third: s.conflicts.third_person, lead: s.conflicts.lead, rule: s.conflicts.by_rule,
                })}
              </td>
            </tr>
          </tbody>
        </table>
      ))}
    </Group>
  );
}

function AiEvaluationGroup({ evaluation, onSave }: { evaluation: AiEvaluation; onSave: () => void }) {
  return (
    <Group
      title={t("KI-Auswertung")}
      action={<button className="small" onClick={onSave}><Icon name="csv" size={13} /> {t("Speichern")}</button>}
      footer={t("Screening: jeder Vorschlag gegen die finale Entscheidung der Stufe, Intervalle 95 % (Anteile nach Wilson, Kappa und PABAK per Bootstrap).")}
        more={t("Extraktion: je Feld, was die KI vorschlug, was übernommen und danach noch geändert wurde. Verblindete Stufen fehlen.")}
    >
      {evaluation.screening.length > 0 && (
        <table className="table ai-evaluation">
          <thead>
            <tr>
              <th>{t("Station")}</th><th>{t("Modell")}</th><th>{t("Bewertet")}</th><th>{t("Sensitivität")}</th>
              <th>{t("Spezifität")}</th><th>{t("Falsche Ausschlüsse")}</th><th>Kappa</th><th>PABAK</th>
            </tr>
          </thead>
          <tbody>
            {evaluation.screening.map((e) => (
              <tr key={`${e.station}-${e.model}`}>
                <td>{e.label}</td>
                <td>{e.model}</td>
                <td>
                  {e.true_include + e.false_include + e.true_exclude + e.false_exclude}
                  <div className="muted small-text">{t("von {n} Vorschlägen; {open} offen", { n: e.n_suggestions, open: e.n_open })}</div>
                </td>
                <RateCell r={e.sensitivity} />
                <RateCell r={e.specificity} />
                <RateCell r={e.false_exclusions} />
                <EstimateCell e={e.kappa} />
                <EstimateCell e={e.pabak} />
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {evaluation.extraction.map((e) => (
        <table className="table ai-evaluation" key={`${e.station}-${e.model}`}>
          <thead>
            <tr>
              <th>{t("{station}, {model}", { station: e.label, model: e.model })}</th>
              <th>{t("Vorgeschlagen")}</th><th>{t("Übernommen")}</th><th>{t("Danach geändert")}</th>
            </tr>
          </thead>
          <tbody>
            {e.fields.map((f) => (
              <tr key={f.key}><td>{f.label}</td><td>{f.proposed}</td><td>{f.accepted}</td><td>{f.changed}</td></tr>
            ))}
          </tbody>
        </table>
      ))}
    </Group>
  );
}

function LevelRow({ level, branch }: { level: FlowLevel; branch: boolean }) {
  const r = level.retrieval;
  return (
    <tr>
      <th scope="row">
        {level.label}
        {level.rounds > 1 && <span className="muted">, {tn("{n} Runde", "{n} Runden", level.rounds)}</span>}
      </th>
      <td>{level.input}</td>
      <td>{r ? r.unavailable + r.open : "–"}</td>
      {/* Offene Einträge sind zugeteilt, aber nicht entschieden: dann „30 von 48“. */}
      <td>{level.open + level.unscreened > 0 ? t("{done} von {total}", { done: level.included + level.excluded, total: level.assessed }) : level.assessed}</td>
      {branch && <td>{level.other_assessed}</td>}
      <td>{level.included}</td>
      <td>{level.excluded}</td>
      <td>
        {level.open + level.not_assigned + (r?.waiting ?? 0)}
        {level.blinded > 0 && <> <Pill tone="violet">{t("{n} verblindet", { n: level.blinded })}</Pill></>}
        {level.unscreened > 0 && <> <Pill tone="gray">{t("{n} nicht gesichtet", { n: level.unscreened })}</Pill></>}
      </td>
    </tr>
  );
}

function TextBlock({ title, text, onSave, footer }: { title: string; text: string; onSave: () => void; footer?: string }) {
  const [copied, setCopied] = useState(false);
  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
    } catch {
      setCopied(false);
    }
  }
  return (
    <Group
      title={title}
      footer={footer}
      action={
        <span className="report-actions">
          {copied ? <Confirmed onGone={() => setCopied(false)}>{t("Kopiert")}</Confirmed> : <button className="small" onClick={copy}><Icon name="list" size={13} /> {t("Kopieren")}</button>}
          <button className="small" onClick={onSave}><Icon name="download" size={13} /> {t("Speichern")}</button>
        </span>
      }
    >
      <pre className="report-text">{text}</pre>
    </Group>
  );
}

export function ReportTab({ review, run }: { review: ReviewDetail; run: Run }) {
  const [report, setReport] = useState<Report | null>(null);
  const [error, setError] = useState("");
  const [publishing, setPublishing] = useState(false);

  // Diagramm, Texte und Dateien erscheinen in der Sprache, in der berichtet wird.
  // Die Wahl gehört zum Review und steht in dessen Einstellungen.
  const lang = outputLanguage(useProjectSettings(review.id)?.effective.output_language);
  const setLang = (code: string) => void saveProjectSettings(review.id, { output_language: code }).catch((e) => setError(errorText(e)));
  const load = () => api.report(review.id, lang).then(setReport).catch((e) => setError(errorText(e)));
  // Nach einer Änderung bleibt der alte Stand stehen, bis der neue da ist: Die Seite springt nicht nach oben.
  useEffect(() => setReport(null), [review.id]);
  useEffect(() => {
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [review, lang]);

  async function saveFile(kind: ReportFileKind) {
    const file = FILES[kind];
    const path = await save({ defaultPath: await inFolder("export", tIn(lang, file.name), review.id), filters: [{ name: file.type, extensions: [file.extension] }] });
    if (path) await run(() => api.exportReport(review.id, kind, path, lang), t("Datei gespeichert."));
  }

  /** Speichert eine Grafik des Berichts als PNG, gezeichnet aus dem SVG des Kerns. */
  async function savePng(kind: "diagram" | "appraisal_traffic" | "appraisal_domains" | "overlap_matrix" | "timeline" = "diagram") {
    if (!report) return;
    const svgs = { diagram: report.svg, appraisal_traffic: report.appraisal_svg, appraisal_domains: report.appraisal_domains_svg, overlap_matrix: report.overlap_svg, timeline: report.timeline_svg };
    const svg = svgs[kind];
    if (!svg) return;
    const name = tIn(lang, FILES[kind].name).replace(/\.svg$/, ".png");
    const path = await save({ defaultPath: await inFolder("export", name, review.id), filters: [{ name: "PNG", extensions: ["png"] }] });
    if (path) await run(async () => api.exportReportPng(path, await svgToPng(svg)), t("Datei gespeichert."));
  }

  if (error) return <Banner kind="error">{error}</Banner>;
  if (!report) return null;
  const flow = report.flow;
  // Sätze der Oberfläche brauchen die Begriffe in ihrer Sprache; der Bericht liefert sie in der Sprache der Ausgabe.
  const terms = {
    record_term: term(review.workflow.terms, "record", t("Eintrag")),
    records_term: term(review.workflow.terms, "records", t("Einträge")),
    source_term: term(review.workflow.terms, "source", t("Quelle")),
    sources_term: term(review.workflow.terms, "sources", t("Quellen")),
  };
  const hasLevels = flow.levels.length > 0;
  // Zweig „andere Quellen“: Treffer aus Zitationssuche und anderen Wegen
  const branch = flow.other_identified > 0;
  const sources = flow.included_sources ?? flow.included;
  const bundled = flow.included !== null && sources !== null && sources !== flow.included;
  const nIncluded = flow.included ?? 0;
  const includedTerm = flow.included === 1 ? terms.record_term : terms.records_term;

  return (
    <>
      <div className="stats">
        <Stat
          label={t("Identifiziert")}
          value={formatNumber(flow.identified)}
          detail={
            branch
              ? tn("{n} Import-Quelle; Einträge aus anderen Quellen: {other}", "{n} Import-Quellen; Einträge aus anderen Quellen: {other}", flow.sources.length, { other: flow.other_identified })
              : tn("{n} Import-Quelle", "{n} Import-Quellen", flow.sources.length)
          }
        />
        <Stat
          label={t("Dubletten entfernt")}
          value={formatNumber(flow.external_duplicates + flow.exact_duplicates + flow.resolved_duplicates)}
          detail={[
            t("{count} {records} bleiben", { count: formatNumber(flow.unique), records: terms.records_term }),
            flow.external_duplicates > 0 ? t("davon {n} vor dem Import", { n: formatNumber(flow.external_duplicates) }) : null,
          ].filter(Boolean).join(", ")}
        />
        <Stat
          label={t("Eingeschlossen")}
          tone={flow.complete ? "inc" : "may"}
          value={sources === null ? "–" : formatNumber(sources)}
          detail={[
            sources === null ? t("noch keine Auswahl") : flow.complete ? t("Auswahl abgeschlossen") : t("vorläufig, die Auswahl läuft noch"),
            bundled
              ? tn("{sources}, gebündelt aus {n} Eintrag", "{sources}, gebündelt aus {n} {records}n", nIncluded, { sources: terms.sources_term, records: terms.records_term })
              : "",
          ].filter(Boolean).join(", ")}
        />
      </div>

      {report.problems.length > 0 && (
        <Banner kind="error">
          {t("Das Diagramm geht nicht auf: {problems} Bitte unter „Nachweis“ die Ketten prüfen.", { problems: report.problems.join(" ") })}
        </Banner>
      )}

      <Group
        title={t("Flussdiagramm")}
        action={
          <span className="inline-actions">
            <LanguageSelect value={lang} label={t("Sprache der Ausgabe")} onChange={setLang} />
            <button className="small" onClick={() => saveFile("diagram")}><Icon name="download" size={13} /> {t("Als SVG speichern")}</button>
            <button className="small" onClick={() => savePng()}><Icon name="download" size={13} /> {t("Als PNG speichern")}</button>
          </span>
        }
        footer={t("Eine Ebene ist eine Station mit allen Runden; für einen Eintrag gilt die letzte Runde.")}
        more={t("Stichproben wie der Pilot sortieren nichts aus und stehen deshalb nicht im Diagramm. Einträge in einer verblindeten Stufe zählen als offen.")}
      >
        {/* Das SVG baut der Kern; Texte aus dem Review sind dort maskiert. */}
        <div className="flow-diagram" dangerouslySetInnerHTML={{ __html: report.svg }} />
      </Group>

      {hasLevels ? (
        <Group title={t("Zahlen je Ebene")}>
          <table className="report-table">
            <thead>
              <tr>
                <th scope="col">{t("Ebene")}</th>
                <th scope="col">{t("Eingang")}</th>
                <th scope="col">{t("Nicht beschafft")}</th>
                <th scope="col">{t("Geprüft")}</th>
                {branch && <th scope="col">{t("davon andere Quellen")}</th>}
                <th scope="col">{t("Eingeschlossen")}</th>
                <th scope="col">{t("Ausgeschlossen")}</th>
                <th scope="col">{t("Offen")}</th>
              </tr>
            </thead>
            <tbody>{flow.levels.map((level) => <LevelRow key={level.key} level={level} branch={branch} />)}</tbody>
          </table>
        </Group>
      ) : (
        <Empty icon="chart" title={t("Noch keine Auswahl")}>{t("Sobald die erste Stufe nach dem Pilot geöffnet ist, erscheinen hier die Ebenen der Auswahl.")}</Empty>
      )}

      <Group title={t("Dateien")}>
        <div className="report-file">
          <div>
            <strong>{t("Ausgeschlossene Volltexte mit Grund")}</strong>
            <span className="muted">
              {tn("CSV, {n} Zeile; auch die nicht beschaffbaren mit Vermerk", "CSV, {n} Zeilen; auch die nicht beschaffbaren mit Vermerk", report.n_excluded_rows)}
            </span>
          </div>
          <button className="small" onClick={() => saveFile("excluded")}><Icon name="csv" size={13} /> {t("Speichern")}</button>
        </div>
        <div className="report-file">
          <div>
            <strong>{t("Eingeschlossene {sources}", { sources: terms.sources_term })}</strong>
            <span className="muted">
              {flow.complete
                ? t("RIS, {count} {records}; lässt sich in Zotero importieren", { count: nIncluded, records: includedTerm })
                : t("RIS, {count} {records} (vorläufig); lässt sich in Zotero importieren", { count: nIncluded, records: includedTerm })}
            </span>
          </div>
          <Why when={!hasLevels}>{t("Erst nach der ersten Auswahlstufe.")}</Why>
        <button className="small" disabled={!hasLevels} onClick={() => saveFile("included")}><Icon name="download" size={13} /> {t("Speichern")}</button>
        </div>
        <div className="report-file">
          <div>
            <strong>{t("{sources} mit Bündeln und Quellenart", { sources: terms.sources_term })}</strong>
            <span className="muted">
              {t("CSV, {count} {sources}; je {record} eine Zeile, {records} desselben Bündels tragen dieselbe Nummer", {
                count: sources ?? 0,
                sources: sources === 1 ? terms.source_term : terms.sources_term,
                record: terms.record_term,
                records: terms.records_term,
              })}
              {flow.source_types.length > 0 && `, ${flow.source_types.map((type) => `${type.label}: ${type.n}`).join(", ")}`}
            </span>
          </div>
          <button className="small" disabled={!hasLevels} onClick={() => saveFile("sources")}><Icon name="csv" size={13} /> {t("Speichern")}</button>
        </div>
        <div className="report-file">
          <div>
            <strong>{t("Tabelle der eingeschlossenen {sources}", { sources: terms.sources_term })}</strong>
            <span className="muted">
              {t("CSV, je {source} eine Zeile mit den gültigen Werten aus dem Formular", { source: terms.source_term })}
              {", "}
              {report.table.n_fields > 0
                ? tn("{charted} von {total} extrahiert und abgeglichen, {n} Feld", "{charted} von {total} extrahiert und abgeglichen, {n} Felder", report.table.n_fields, {
                    charted: report.table.n_charted,
                    total: report.table.n_sources,
                  })
                : t("noch ohne Werte, das Formular kommt mit der ersten Stufe dazu")}
            </span>
          </div>
          <button className="small" disabled={!hasLevels} onClick={() => saveFile("table")}><Icon name="csv" size={13} /> {t("Speichern")}</button>
        </div>
        {report.table.n_sections > 0 && (
          <div className="report-file">
            <div>
              <strong>{t("Wiederholbare Abschnitte im Langformat")}</strong>
              <span className="muted">{t("CSV, je Eintrag eines wiederholbaren Abschnitts (Arm, Zeitpunkt, Endpunkt) eine Zeile")}</span>
            </div>
            <button className="small" onClick={() => saveFile("groups")}><Icon name="csv" size={13} /> {t("Speichern")}</button>
          </div>
        )}
      </Group>

      {report.appraisal_svg && (
        <Group
          title={t("Kritische Bewertung")}
          footer={t("Abgeglichene Urteile je Quelle und Domäne; für eine Quelle gilt ihre späteste Runde. Verblindete Runden fehlen.")}
        >
          {/* Das SVG baut der Kern mit festen Farben auf Weiß; Texte aus dem Review sind dort maskiert. */}
          <div className="appraisal-plot" dangerouslySetInnerHTML={{ __html: report.appraisal_svg }} />
          <div className="report-file">
            <div>
              <strong>{t("Ampel je Quelle und Domäne")}</strong>
              <span className="muted">{t("Farbe und Zeichen je Urteil, mit Legende")}</span>
            </div>
            <span className="inline-actions">
              <button className="small" onClick={() => saveFile("appraisal_traffic")}><Icon name="download" size={13} /> SVG</button>
              <button className="small" onClick={() => savePng("appraisal_traffic")}><Icon name="download" size={13} /> PNG</button>
            </span>
          </div>
          <div className="report-file">
            <div>
              <strong>{t("Zusammenfassung je Domäne")}</strong>
              <span className="muted">{t("Anteil jeder Stufe an den Urteilen einer Domäne")}</span>
            </div>
            <span className="inline-actions">
              <button className="small" onClick={() => saveFile("appraisal_domains")}><Icon name="download" size={13} /> SVG</button>
              <button className="small" onClick={() => savePng("appraisal_domains")}><Icon name="download" size={13} /> PNG</button>
            </span>
          </div>
          <div className="report-file">
            <div>
              <strong>{t("Urteile als Tabelle")}</strong>
              <span className="muted">{t("CSV, je Quelle, Eintrag und Domäne eine Zeile")}</span>
            </div>
            <button className="small" onClick={() => saveFile("appraisal")}><Icon name="csv" size={13} /> {t("Speichern")}</button>
          </div>
        </Group>
      )}

      {report.overlap && (
        <Group
          title={t("Überschneidung der Primärstudien")}
          footer={t("Aus den Primärstudien je abgeglichenem Review.")}
        more={t("CCA (corrected covered area) nach Pieper et al. 2014: bis 5 % leicht, bis 10 % mäßig, bis 15 % hoch, darüber sehr hoch. Dieselbe Studie zählt nur, wenn sie in allen Reviews gleich geschrieben ist.")}
        >
          <div className="report-stats">
            <Stat label={capital(term(review.workflow.terms, "sources", t("Quellen")))} value={report.overlap.reviews.length} />
            <Stat label={t("Primärstudien")} value={report.overlap.studies.length} />
            <Stat label={t("Nennungen")} value={report.overlap.n_mentions} />
            <Stat
              label={t("CCA")}
              value={report.overlap.cca === null ? "–" : formatPercent(100 * report.overlap.cca, 1)}
              detail={report.overlap.cca === null ? t("ab zwei Reviews mit Primärstudien") : ccaLevel(report.overlap.cca)}
            />
          </div>
          {(report.overlap.similar ?? []).length > 0 && (
            <Banner kind="warning">
              {t("Vermutlich dieselbe Primärstudie, verschieden geschrieben: {pairs}. Die Matrix zählt sie getrennt, bis die Bezeichnungen im Abgleich angeglichen sind.", {
                pairs: report.overlap.similar.map(([a, b]) => `„${a}“ / „${b}“`).join("; "),
              })}
            </Banner>
          )}
          {report.overlap_svg && <div className="appraisal-plot" dangerouslySetInnerHTML={{ __html: report.overlap_svg }} />}
          <div className="report-file">
            <div>
              <strong>{t("Zitationsmatrix")}</strong>
              <span className="muted">{t("CSV, je Primärstudie eine Zeile, je Review eine Spalte")}</span>
            </div>
            <Why when={report.overlap.reviews.length < 2}>{t("Erst ab zwei abgeglichenen Reviews.")}</Why>
        <button className="small" disabled={report.overlap.reviews.length < 2} onClick={() => saveFile("overlap")}><Icon name="csv" size={13} /> {t("Speichern")}</button>
          </div>
          {report.overlap_svg && (
            <div className="report-file">
              <div>
                <strong>{t("CCA je Paar")}</strong>
                <span className="muted">{t("Dreieck mit der Überschneidung jedes Paars von Reviews, mit Legende")}</span>
              </div>
              <span className="inline-actions">
                <button className="small" onClick={() => saveFile("overlap_matrix")}><Icon name="download" size={13} /> SVG</button>
                <button className="small" onClick={() => savePng("overlap_matrix")}><Icon name="download" size={13} /> PNG</button>
              </span>
            </div>
          )}
        </Group>
      )}

      {report.timeline && (
        <Group
          title={t("Zeitleiste")}
          footer={t("Die abgeglichenen Quellen nach Jahr, wie es das Formular als Auswertung nennt. Gefüllt und hervorgehoben: Quellen mit einem Eintrag bei „{field}“.", { field: report.timeline.turning_label || "–" })}
        >
          {report.timeline_svg
            ? <div className="appraisal-plot" dangerouslySetInnerHTML={{ __html: report.timeline_svg }} />
            : <p className="muted small-text">{t("Noch keine abgeglichene Quelle.")}</p>}
          {report.timeline_svg && (
            <div className="report-file">
              <div>
                <strong>{t("Zeitleiste")}</strong>
                <span className="muted">{t("je Quelle eine Zeile mit Jahr, Wendepunkte hervorgehoben, mit Legende")}</span>
              </div>
              <span className="inline-actions">
                <button className="small" onClick={() => saveFile("timeline")}><Icon name="download" size={13} /> SVG</button>
                <button className="small" onClick={() => savePng("timeline")}><Icon name="download" size={13} /> PNG</button>
              </span>
            </div>
          )}
        </Group>
      )}

      {(report.distributions ?? []).filter((d) => d.n_sources > 0).map((d) => (
        <Group key={d.field} title={d.label} footer={t("Häufigkeit je Kategorie über {n} abgeglichene Quellen; bei Mehrfachauswahl zählt jede gewählte Kategorie.", { n: d.n_sources })}>
          <div className="report-stats">
            {d.counts.map(([option, n]) => (
              <Stat key={option} label={option} value={n} detail={formatPercent((100 * n) / d.n_sources, 0)} />
            ))}
            {d.n_empty > 0 && <Stat label={t("ohne Angabe")} value={d.n_empty} />}
          </div>
        </Group>
      ))}

      {report.findings && (
        <Group
          title={t("Befunde")}
          footer={t("Abgeglichene Befunde mit Belegzitat, Grundlage der Meta-Aggregation nach JBI. Nicht gestützte Befunde gehen nicht in die Synthese ein; ConQual erarbeitet das Team.")}
        >
          <div className="report-stats">
            <Stat label={capital(term(review.workflow.terms, "sources", t("Quellen")))} value={report.findings.n_sources} />
            <Stat label={t("Befunde")} value={report.findings.n_findings} />
            <Stat label={t("eindeutig")} value={report.findings.by_level[0]} />
            <Stat label={t("glaubwürdig")} value={report.findings.by_level[1]} />
            <Stat label={t("nicht gestützt")} value={report.findings.by_level[2]} />
            {report.findings.unrated > 0 && <Stat label={t("ohne Angabe")} value={report.findings.unrated} />}
          </div>
          <div className="report-file">
            <div>
              <strong>{t("Liste der Befunde")}</strong>
              <span className="muted">{t("CSV, je Befund eine Zeile mit Quelle, Belegzitat, Seite und Glaubwürdigkeit (U, C, NS)")}</span>
            </div>
            <Why when={report.findings.n_findings === 0}>{t("Noch keine abgeglichenen Befunde.")}</Why>
        <button className="small" disabled={report.findings.n_findings === 0} onClick={() => saveFile("findings")}><Icon name="csv" size={13} /> {t("Speichern")}</button>
          </div>
        </Group>
      )}

      {report.findings && report.findings.n_findings > 0 && (
        <MetaAggregationGroup reviewId={review.id} onSave={() => saveFile("meta_aggregation")} />
      )}

      {(report.ai_evaluation.screening.length > 0 || report.ai_evaluation.extraction.length > 0) && (
        <AiEvaluationGroup evaluation={report.ai_evaluation} onSave={() => saveFile("ai_evaluation")} />
      )}

      {report.sensitivity.length > 0 && (
        <SensitivityGroup stations={report.sensitivity} onSave={() => saveFile("sensitivity")} />
      )}

      <ProtocolGroup
        protocol={report.protocol}
        manage={canManage(review.role)}
        onSave={() => saveFile("deviations")}
        onRegister={(date, registry, identifier, note) =>
          run(async () => {
            await api.registerProtocol(review.id, date, registry, identifier, note);
            await load();
          }, t("Registrierung festgehalten."))
        }
      />

      <TextBlock
        title={t("Methodentext")}
        text={report.methods}
        onSave={() => saveFile("methods")}
        footer={t("Aus dem Log erzeugt, ohne Namen. Als Grundlage für den Methodenteil gedacht; die Formulierungen lassen sich frei anpassen.")}
      />
      <TextBlock title={t("Suchanhang")} text={report.search_appendix} onSave={() => saveFile("search")} />
      {report.checklist && <ChecklistGroup checklist={report.checklist} onSave={() => saveFile("checklist")} />}

      {canManage(review.role) && (
        <Group title={t("Reproduktionspaket")}>
          <div className="row">
            <div className="grow">
              <strong>{t("Stand zum Veröffentlichen")}</strong>
              <br />
              <span className="muted">{t("Ordner für OSF, Zenodo oder ein Repositorium: signiertes Log ohne Namen, Einträge ohne Abstracts, Bericht, README und Metadaten")}</span>
            </div>
            <button className="small" onClick={() => setPublishing(true)}><Icon name="download" size={13} /> {t("Erstellen …")}</button>
          </div>
        </Group>
      )}
      {publishing && <PublicationDialog review={review} lang={lang} run={run} onClose={() => setPublishing(false)} />}
    </>
  );
}
