// Übernahme aus anderen Programmen: eigene Entscheidungen aus einer Datei, etwa aus Rayyan.
import React, { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { AiScreeningImport, AiScreeningMeta, AiScreeningView, api, errorText, TABLE_FILTER, VoteImport } from "./api";
import { formatNumber, t, tn } from "./i18n";
import { folder } from "./settings";
import { Banner, Group, Modal, Row } from "./ui";

/** Liste mit höchstens fünf Einträgen und Auslassungszeichen. */
function few(items: string[]): string {
  return items.slice(0, 5).join(" · ") + (items.length > 5 ? " …" : "");
}

/** Dialog: eigene Entscheidungen aus einer Datei übernehmen. Erst Vorschau, dann Übernehmen. */
export function VoteImportDialog({ reviewId, stageId, records, onClose, onDone }: {
  reviewId: string;
  stageId: string;
  records: string;
  onClose: () => void;
  onDone: (text: string) => void;
}) {
  const [path, setPath] = useState("");
  const [only, setOnly] = useState<string | null>(null);
  const [preview, setPreview] = useState<VoteImport | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  async function look(file: string, value: string | null) {
    setError("");
    setBusy(true);
    try {
      const result = await api.importVotes(reviewId, stageId, file, value, false);
      setPreview(result);
      if (value === null && result.filter_values.length > 1) setOnly(null);
    } catch (e) {
      setPreview(null);
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function pick() {
    const file = await open({ multiple: false, directory: false, defaultPath: await folder("export", reviewId), filters: TABLE_FILTER });
    if (typeof file !== "string") return;
    setPath(file);
    setOnly(null);
    await look(file, null);
  }

  async function choose(value: string) {
    setOnly(value || null);
    await look(path, value || null);
  }

  async function apply() {
    setBusy(true);
    try {
      const done = await api.importVotes(reviewId, stageId, path, only, true);
      onDone(t("{n} Stimmen übernommen, {m} geändert, {k} schon so abgegeben.", { n: done.cast, m: done.revised, k: done.unchanged }));
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  }

  const choosing = !!preview && preview.filter_values.length > 1;
  const ready = !!preview && (!choosing || only !== null) && preview.cast + preview.revised > 0;
  return (
    <Modal
      title={t("Entscheidungen übernehmen")}
      onClose={onClose}
      footer={
        <>
          <button onClick={onClose}>{t("Abbrechen")}</button>
          <button className="primary" onClick={apply} disabled={!ready || busy}>{t("Übernehmen")}</button>
        </>
      }
    >
      <p>{t("Liest deine eigenen Entscheidungen aus einer Tabelle eines anderen Programms, etwa Rayyan oder Covidence. Sie werden zu deinen Stimmen in dieser Stufe, mit dem Tag der Entscheidung aus der Datei. Lies nur deine eigene Datei ein: Die Stimmen tragen deine Signatur.")}</p>
      <p className="hint">{t("Spalten: Kennung, DOI, PMID oder Titel mit Jahr; decision (include, exclude, maybe); dazu wahlweise exclusion_reason (Kürzel, durch Semikolon getrennt), note und decided_on (JJJJ-MM-TT).")}</p>
      <div className="inline-actions">
        <button onClick={pick} disabled={busy}>{path ? t("Andere Datei…") : t("Datei wählen…")}</button>
        {path && <span className="muted">{path.split("/").pop()}</span>}
      </div>
      {choosing && (
        <label className="field">
          <span>{t("Die Datei enthält mehrere Stufen. Welche Zeilen gelten?")}</span>
          <select value={only ?? ""} onChange={(e) => choose(e.target.value)} disabled={busy}>
            <option value="">{t("Bitte wählen")}</option>
            {preview.filter_values.map((v) => <option key={v} value={v}>{v}</option>)}
          </select>
        </label>
      )}
      {preview && (!choosing || only !== null) && (
        <ul className="plain-list">
          <li>{t("{rows} Zeilen gelesen.", { rows: formatNumber(preview.n_rows) })}</li>
          <li>{tn("{n} neue Stimme", "{n} neue Stimmen", preview.cast)}</li>
          {preview.revised > 0 && <li>{tn("{n} eigene Stimme wird geändert", "{n} eigene Stimmen werden geändert", preview.revised)}</li>}
          {preview.unchanged > 0 && <li>{tn("{n} Stimme ist schon so abgegeben", "{n} Stimmen sind schon so abgegeben", preview.unchanged)}</li>}
          {preview.repeated > 0 && <li>{tn("{n} weitere Zeile zu einem Eintrag; die letzte gilt", "{n} weitere Zeilen zu einem Eintrag; die letzte gilt", preview.repeated)}</li>}
          {preview.not_in_stage > 0 && <li>{t("{n} {records} gehören nicht zu dieser Stufe", { n: formatNumber(preview.not_in_stage), records })}</li>}
          {preview.unmatched.length > 0 && <li>{t("Ohne Treffer ({n}): {list}", { n: preview.unmatched.length, list: few(preview.unmatched) })}</li>}
          {preview.invalid.length > 0 && <li>{t("Nicht übernommen ({n}): {list}", { n: preview.invalid.length, list: few(preview.invalid) })}</li>}
        </ul>
      )}
      {error && <Banner kind="error">{error}</Banner>}
    </Modal>
  );
}

const RULES: { value: AiScreeningMeta["rule"]; label: string }[] = [
  { value: "any", label: t("mindestens ein Lauf schließt ein") },
  { value: "majority", label: t("die Mehrheit der Läufe schließt ein") },
  { value: "all", label: t("alle Läufe schließen ein") },
];

/** Dialog der Leitung: Ergebnis eines KI-Screenings einlesen, das außerhalb der App lief. */
export function AiScreeningDialog({ reviewId, stageId, records, onClose, onDone }: {
  reviewId: string;
  stageId: string;
  records: string;
  onClose: () => void;
  onDone: (text: string) => void;
}) {
  const [path, setPath] = useState("");
  const [meta, setMeta] = useState<AiScreeningMeta>({ model: "", prompt: "", rule: "any", note: "" });
  const [preview, setPreview] = useState<AiScreeningImport | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  async function look(file: string, next: AiScreeningMeta) {
    setError("");
    setBusy(true);
    try {
      setPreview(await api.importAiScreening(reviewId, stageId, file, next, false));
    } catch (e) {
      setPreview(null);
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function pick() {
    const file = await open({ multiple: false, directory: false, defaultPath: await folder("export", reviewId), filters: TABLE_FILTER });
    if (typeof file !== "string") return;
    setPath(file);
    await look(file, meta);
  }

  async function setRule(rule: AiScreeningMeta["rule"]) {
    const next = { ...meta, rule };
    setMeta(next);
    if (path) await look(path, next);
  }

  async function apply() {
    setBusy(true);
    try {
      const done = await api.importAiScreening(reviewId, stageId, path, meta, true);
      onDone(t("KI-Screening eingelesen: {n} {records}, davon {k} eingeschlossen; {f} gehen an eine zweite Person.", { n: done.n_records, records, k: done.n_include, f: done.n_flagged }));
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  }

  const ready = !!preview && preview.n_records > 0 && meta.model.trim() !== "";
  return (
    <Modal
      title={t("KI-Screening einlesen")}
      onClose={onClose}
      footer={
        <>
          <button onClick={onClose}>{t("Abbrechen")}</button>
          <button className="primary" onClick={apply} disabled={!ready || busy}>{t("Einlesen")}</button>
        </>
      }
    >
      <p>{t("Für ein Screening mit einem Sprachmodell außerhalb der App, etwa auf einem eigenen Server. Das Ergebnis zählt nie als Stimme: Schließt die KI einen Eintrag ein, den die erste Stimme ausschließt, bewertet ihn eine zweite Person. Sichtbar wird es erst nach der eigenen Stimme.")}</p>
      <p className="hint">{t("Spalten: Kennung, DOI, PMID oder Titel mit Jahr; decision oder overall (include, exclude). Mehrere Zeilen zu einem Eintrag gelten als Läufe.")}</p>
      <label className="field">
        <span>{t("Modell")}</span>
        <input value={meta.model} onChange={(e) => setMeta({ ...meta, model: e.target.value })} placeholder="Qwen/Qwen3.8-27B" />
      </label>
      <label className="field">
        <span>{t("Prompt oder Version")}</span>
        <input value={meta.prompt} onChange={(e) => setMeta({ ...meta, prompt: e.target.value })} />
      </label>
      <label className="field">
        <span>{t("Eingeschlossen, wenn")}</span>
        <select value={meta.rule} onChange={(e) => setRule(e.target.value as AiScreeningMeta["rule"])} disabled={busy}>
          {RULES.map((r) => <option key={r.value} value={r.value}>{r.label}</option>)}
        </select>
      </label>
      <label className="field">
        <span>{t("Notiz")}</span>
        <input value={meta.note} onChange={(e) => setMeta({ ...meta, note: e.target.value })} />
      </label>
      <div className="inline-actions">
        <button onClick={pick} disabled={busy}>{path ? t("Andere Datei…") : t("Datei wählen…")}</button>
        {path && <span className="muted">{path.split("/").pop()}</span>}
      </div>
      {preview && (
        <ul className="plain-list">
          <li>{t("{rows} Zeilen gelesen.", { rows: formatNumber(preview.n_rows) })}</li>
          <li>{t("{n} {records} in bis zu {runs} Läufen; {k} eingeschlossen.", { n: formatNumber(preview.n_records), records, runs: preview.runs, k: formatNumber(preview.n_include) })}</li>
          <li>{t("{n} davon hat die erste Stimme ausgeschlossen; sie gehen an eine zweite Person.", { n: formatNumber(preview.n_flagged) })}</li>
          {preview.not_in_stage > 0 && <li>{t("{n} {records} gehören nicht zu dieser Stufe", { n: formatNumber(preview.not_in_stage), records })}</li>}
          {preview.unmatched.length > 0 && <li>{t("Ohne Treffer ({n}): {list}", { n: preview.unmatched.length, list: few(preview.unmatched) })}</li>}
          {preview.invalid.length > 0 && <li>{t("Nicht übernommen ({n}): {list}", { n: preview.invalid.length, list: few(preview.invalid) })}</li>}
        </ul>
      )}
      {error && <Banner kind="error">{error}</Banner>}
    </Modal>
  );
}

/** Die eingelesenen KI-Screenings einer Stufe; die Leitung kann eines zurücknehmen. */
export function AiScreeningGroup({ items, manage, records, onWithdraw }: {
  items: AiScreeningView[];
  manage: boolean;
  records: string;
  onWithdraw: (entry: string) => void;
}) {
  if (items.length === 0) return null;
  const rule = (r: string) => RULES.find((x) => x.value === r)?.label ?? r;
  return (
    <Group title={t("KI-Screening außerhalb der App")} footer={t("Zählt nie als Stimme. Einträge, die die KI einschließt und die erste Stimme ausschließt, bekommt eine zweite Person vorgelegt.")}>
      {items.map((s) => (
        <Row key={s.entry}>
          <span>
            <strong>{s.model}</strong>{s.prompt && <> · {s.prompt}</>}
            <small className="muted"> · {t("{runs} Läufe, eingeschlossen wenn {rule}", { runs: s.runs, rule: rule(s.rule) })} · {s.source} · {s.by}</small>
            {s.note && <small className="muted"> · {s.note}</small>}
          </span>
          <span className="inline-actions">
            <span className="num">{t("{k} von {n} {records} eingeschlossen, {f} zur zweiten Stimme", { k: formatNumber(s.n_include), n: formatNumber(s.n_records), records, f: formatNumber(s.n_flagged) })}</span>
            {manage && <button onClick={() => onWithdraw(s.entry)}>{t("Zurücknehmen")}</button>}
          </span>
        </Row>
      ))}
    </Group>
  );
}
