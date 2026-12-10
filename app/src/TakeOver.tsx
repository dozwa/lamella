// Übernahme aus anderen Programmen: eigene Entscheidungen aus einer Datei, etwa aus Rayyan.
import React, { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { AiScreeningImport, AiScreeningMeta, AiScreeningView, api, CarrySource, errorText, ExtendSpec, ExtensionPreview, ExtensionView, TABLE_FILTER, VoteImport } from "./api";
import { formatNumber, t, tn } from "./i18n";
import { folder } from "./settings";
import { Banner, Group, Modal, Row, Why, Working } from "./ui";
import { DECISION_LABEL } from "./shared";

/** Liste mit höchstens fünf Einträgen und Auslassungszeichen. */
function few(items: string[]): string {
  return items.slice(0, 5).join(", ") + (items.length > 5 ? " …" : "");
}

/** Dialog: eigene Entscheidungen aus einer Datei übernehmen. Erst Vorschau, dann Übernehmen. */
export function VoteImportDialog({ reviewId, stageId, records, from, onClose, onDone }: {
  reviewId: string;
  stageId: string;
  records: string;
  /** Vorgewählte frühere Runde, etwa der Pilot. */
  from?: string;
  onClose: () => void;
  onDone: (text: string) => void;
}) {
  const [path, setPath] = useState("");
  const [only, setOnly] = useState<string | null>(null);
  const [preview, setPreview] = useState<VoteImport | null>(null);
  // Frühere Runden derselben Station und der Pilot, aus denen sich die eigenen Stimmen übernehmen lassen.
  const [rounds, setRounds] = useState<CarrySource[]>([]);
  const [fromRound, setFromRound] = useState("");
  useEffect(() => {
    api.carrySources(reviewId, stageId).then((found) => {
      setRounds(found);
      if (from && found.some((r) => r.stage_id === from)) void lookRound(from);
    }).catch(() => undefined);
  }, [reviewId, stageId]);

  async function lookRound(id: string) {
    setFromRound(id);
    setPath("");
    setError("");
    if (!id) return setPreview(null);
    try {
      setPreview(await api.carryVotes(reviewId, stageId, id, false));
    } catch (e) {
      setPreview(null);
      setError(errorText(e));
    }
  }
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
    setFromRound("");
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
      const done = fromRound
        ? await api.carryVotes(reviewId, stageId, fromRound, true)
        : await api.importVotes(reviewId, stageId, path, only, true);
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
          <Why when={!ready && !busy}>{t("Erst eine Datei wählen, aus der sich Entscheidungen zuordnen lassen.")}</Why>
        {busy ? <Working>{t("Übernimmt die Entscheidungen …")}</Working> : <button className="primary" onClick={apply} disabled={!ready || busy}>{t("Übernehmen")}</button>}
        </>
      }
    >
      <p>{t("Übernimmt deine eigenen Entscheidungen aus einer früheren Runde dieses Reviews, etwa dem Pilot, oder aus einer Tabelle eines anderen Programms wie Rayyan oder Covidence. Sie werden zu deinen Stimmen in dieser Stufe, mit dem Tag der ursprünglichen Entscheidung. Lies nur deine eigene Datei ein: Die Stimmen tragen deine Signatur.")}</p>
      {!fromRound && <p className="hint">{t("Spalten: Kennung, DOI, PMID oder Titel mit Jahr; decision (include, exclude, maybe); dazu wahlweise exclusion_reason (Kürzel, durch Semikolon getrennt), note und decided_on (JJJJ-MM-TT).")}</p>}
      {rounds.length > 0 && (
        <label className="field">
          <span>{t("Aus einer früheren Runde")}</span>
          <select value={fromRound} onChange={(e) => lookRound(e.target.value)} disabled={busy}>
            <option value="">{t("nein, aus einer Datei")}</option>
            {rounds.map((r) => <option key={r.stage_id} value={r.stage_id}>{tn("{name} ({n} eigene Stimme)", "{name} ({n} eigene Stimmen)", r.n_votes, { name: r.name })}</option>)}
          </select>
        </label>
      )}
      {!fromRound && (
        <div className="inline-actions">
          <button onClick={pick} disabled={busy}>{path ? t("Andere Datei…") : t("Datei wählen…")}</button>
          {path && <span className="muted">{path.split("/").pop()}</span>}
        </div>
      )}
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
          <li>{fromRound
            ? t("{rows} eigene Stimmen in der früheren Runde.", { rows: formatNumber(preview.n_rows) })
            : t("{rows} Zeilen gelesen.", { rows: formatNumber(preview.n_rows) })}</li>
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
          <Why when={!ready && !busy}>{t("Es fehlen eine Datei mit zuordenbaren Einträgen und der Name des Modells.")}</Why>
        {busy ? <Working>{t("Liest das KI-Screening ein …")}</Working> : <button className="primary" onClick={apply} disabled={!ready || busy}>{t("Einlesen")}</button>}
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
export function AiScreeningGroup({ items, withdrawn, manage, records, onWithdraw, onRestore }: {
  items: AiScreeningView[];
  withdrawn: AiScreeningView[];
  manage: boolean;
  records: string;
  onWithdraw: (entry: string) => void;
  onRestore: (entry: string) => void;
}) {
  if (items.length === 0 && (withdrawn.length === 0 || !manage)) return null;
  const rule = (r: string) => RULES.find((x) => x.value === r)?.label ?? r;
  return (
    <Group title={t("KI-Screening außerhalb der App")} footer={t("Zählt nie als Stimme. Einträge, die die KI einschließt und die erste Stimme ausschließt, bekommt eine zweite Person vorgelegt.")}>
      {items.map((s) => (
        <Row key={s.entry}>
          <span>
            <strong>{s.model}</strong>{s.prompt && <>, {s.prompt}</>}
            <small className="muted">, {t("{runs} Läufe, eingeschlossen wenn {rule}", { runs: s.runs, rule: rule(s.rule) })}, {s.source}, {s.by}</small>
            {s.note && <small className="muted">, {s.note}</small>}
          </span>
          <span className="inline-actions">
            <span className="num">{t("{k} von {n} {records} eingeschlossen, {f} zur zweiten Stimme", { k: formatNumber(s.n_include), n: formatNumber(s.n_records), records, f: formatNumber(s.n_flagged) })}</span>
            {manage && <button onClick={() => onWithdraw(s.entry)}>{t("Zurücknehmen")}</button>}
          </span>
        </Row>
      ))}
      {manage && withdrawn.map((s) => (
        <Row key={s.entry}>
          <span className="muted">
            {t("Zurückgenommen: {model}", { model: s.model })}{s.prompt && <>, {s.prompt}</>}
            <small>, {formatNumber(s.n_records)} {records}</small>
          </span>
          <button onClick={() => onRestore(s.entry)}>{t("Wiederherstellen")}</button>
        </Row>
      ))}
    </Group>
  );
}

/** Dialog der Leitung: Prüfmenge erweitern. Die Menge ist frei wählbar: Zufall, Liste oder alle,
 *  jeweils aus den noch nicht geprüften Einträgen, wahlweise nur mit einer bestimmten ersten Stimme. */
export function ExtendDialog({ reviewId, stageId, records, onClose, onDone }: {
  reviewId: string;
  stageId: string;
  records: string;
  onClose: () => void;
  onDone: (text: string) => void;
}) {
  const [spec, setSpec] = useState<ExtendSpec>({ source: "random", decision: null, percent: 20, count: null, seed: null, record_ids: [], origin: "", note: "" });
  const [by, setBy] = useState<"percent" | "count">("percent");
  const [listName, setListName] = useState("");
  const [preview, setPreview] = useState<ExtensionPreview | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  function change(next: Partial<ExtendSpec>) {
    setSpec({ ...spec, ...next });
    // Anlass und Herkunft sind Freitext und ändern nicht, welche Einträge dazukommen; die Vorschau bleibt.
    if (Object.keys(next).some((key) => key !== "note" && key !== "origin")) setPreview(null);
  }

  async function look() {
    setError("");
    setBusy(true);
    try {
      const result = await api.extendVerification(reviewId, stageId, spec, false);
      setPreview(result);
      // Der gewürfelte Seed gilt auch für das Erweitern, damit Vorschau und Ergebnis gleich sind.
      if (result.seed !== null && spec.seed === null) setSpec({ ...spec, seed: result.seed });
    } catch (e) {
      setPreview(null);
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function pickList() {
    const file = await open({ multiple: false, directory: false, defaultPath: await folder("export", reviewId), filters: TABLE_FILTER });
    if (typeof file !== "string") return;
    try {
      const matched = await api.matchRecords(reviewId, file);
      setListName(t("{file}: {n} {records} aus {rows} Zeilen zugeordnet.", { file: file.split("/").pop() ?? file, n: formatNumber(matched.ids.length), records, rows: formatNumber(matched.n_rows) }));
      change({ record_ids: matched.ids });
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function apply() {
    setBusy(true);
    try {
      const done = await api.extendVerification(reviewId, stageId, spec, true);
      onDone(t("Prüfmenge um {n} {records} erweitert.", { n: formatNumber(done.n_records), records }));
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  }

  return (
    <Modal
      title={t("Prüfmenge erweitern")}
      onClose={onClose}
      footer={
        <>
          <button onClick={onClose}>{t("Abbrechen")}</button>
          <button onClick={look} disabled={busy}>{t("Vorschau")}</button>
          <Why when={!busy && !preview}>{t("Sieh dir zuerst die Vorschau an.")}</Why>
        <button className="primary" onClick={apply} disabled={busy || !preview || preview.n_records === 0}>{t("Erweitern")}</button>
        </>
      }
    >
      <p>{t("Jeder Eintrag der Erweiterung bekommt eine zweite Stimme, gleich wie die erste entschieden hat. Ausgewählt wird aus den Einträgen der Stufe, die noch nicht zur Prüfmenge gehören. Die Einträge werden einmal bestimmt und stehen im Log.")}</p>
      <label className="field">
        <span>{t("Einträge")}</span>
        <select value={spec.source} onChange={(e) => change({ source: e.target.value as ExtendSpec["source"] })}>
          <option value="random">{t("zufällig")}</option>
          <option value="all">{t("alle")}</option>
          <option value="list">{t("aus einer Datei")}</option>
        </select>
      </label>
      <label className="field">
        <span>{t("Nur mit dieser ersten Stimme")}</span>
        <select value={spec.decision ?? ""} onChange={(e) => change({ decision: (e.target.value || null) as ExtendSpec["decision"] })}>
          <option value="">{t("gleich welche")}</option>
          <option value="exclude">{t("Ausschluss")}</option>
          <option value="include">{t("Einschluss")}</option>
          <option value="maybe">Maybe</option>
        </select>
      </label>
      {spec.source === "random" && (
        <>
          <label className="field">
            <span>{t("Größe")}</span>
            <span className="inline-actions">
              <select value={by} onChange={(e) => {
                const next = e.target.value as "percent" | "count";
                setBy(next);
                change(next === "percent" ? { percent: spec.percent ?? 20, count: null } : { count: spec.count ?? 50, percent: null });
              }}>
                <option value="percent">{t("Prozent der Stufe")}</option>
                <option value="count">{t("Anzahl")}</option>
              </select>
              <input className="narrow-input" type="number" min={1} max={by === "percent" ? 100 : undefined}
                value={(by === "percent" ? spec.percent : spec.count) ?? ""}
                onChange={(e) => change(by === "percent" ? { percent: Number(e.target.value) } : { count: Number(e.target.value) })} />
            </span>
          </label>
          <label className="field">
            <span>{t("Seed (leer = zufällig)")}</span>
            <input type="number" value={spec.seed ?? ""} onChange={(e) => change({ seed: e.target.value === "" ? null : Number(e.target.value) })} />
          </label>
        </>
      )}
      {spec.source === "list" && (
        <div className="inline-actions">
          <button onClick={pickList}>{spec.record_ids.length ? t("Andere Datei…") : t("Datei wählen…")}</button>
          {listName && <span className="muted">{listName}</span>}
        </div>
      )}
      <label className="field">
        <span>{t("Wie gezogen")}</span>
        <input value={spec.origin} onChange={(e) => change({ origin: e.target.value })} />
      </label>
      <label className="field">
        <span>{t("Anlass")}</span>
        <input value={spec.note} onChange={(e) => change({ note: e.target.value })} placeholder={t("z. B. Abweichung in der Stichprobe führte zum Einschluss")} />
      </label>
      {preview && (
        <ul className="plain-list">
          <li>{t("{n} {records} kommen in Frage.", { n: formatNumber(preview.n_pool), records })}</li>
          <li>{t("{n} {records} kommen dazu; zu {k} liegt die zweite Stimme schon vor.", { n: formatNumber(preview.n_records), records, k: formatNumber(preview.n_done) })}</li>
          {preview.n_skipped > 0 && <li>{t("{n} {records} der Liste gehören schon zur Prüfmenge oder passen nicht.", { n: formatNumber(preview.n_skipped), records })}</li>}
          {preview.seed !== null && <li>{t("Seed: {seed}", { seed: preview.seed })}</li>}
        </ul>
      )}
      {error && <Banner kind="error">{error}</Banner>}
    </Modal>
  );
}

/** Die Erweiterungen der Prüfmenge einer Stufe. */
export function ExtensionsGroup({ items, manage, records, onWithdraw }: {
  items: ExtensionView[];
  manage: boolean;
  records: string;
  onWithdraw: (id: string) => void;
}) {
  if (items.length === 0) return null;
  const how = (x: ExtensionView) =>
    x.source === "random"
      ? x.percent !== null ? t("zufällig {p} % der Stufe, Seed {seed}", { p: x.percent, seed: x.seed ?? "" }) : t("zufällig {n}, Seed {seed}", { n: x.count ?? 0, seed: x.seed ?? "" })
      : x.source === "all" ? t("alle noch nicht geprüften") : t("vorgegebene Liste");
  return (
    <Group title={t("Erweiterungen der Prüfmenge")}>
      {items.map((x) => (
        <Row key={x.id}>
          <span>
            <strong>{how(x)}</strong>
            {x.decision && <small className="muted">, {t("erste Stimme: {d}", { d: DECISION_LABEL[x.decision] ?? x.decision })}</small>}
            {[x.origin, x.note].filter(Boolean).map((s, i) => <small key={i} className="muted">, {s}</small>)}
            <small className="muted">, {x.by}</small>
          </span>
          <span className="inline-actions">
            <span className="num">{t("{k} von {n} {records} mit zweiter Stimme", { k: formatNumber(x.n_done), n: formatNumber(x.n_records), records })}</span>
            {manage && <button onClick={() => onWithdraw(x.id)}>{t("Zurücknehmen")}</button>}
          </span>
        </Row>
      ))}
    </Group>
  );
}
