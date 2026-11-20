// Übernahme aus anderen Programmen: eigene Entscheidungen aus einer Datei, etwa aus Rayyan.
import React, { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, errorText, TABLE_FILTER, VoteImport } from "./api";
import { formatNumber, t, tn } from "./i18n";
import { folder } from "./settings";
import { Banner, Modal } from "./ui";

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
