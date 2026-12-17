// Formular-Stufe: Tabelle der Quellen mit Stand und Werten, und die Eingabe einer Quelle neben dem Volltext.
// Was verblindet ist, was als Abweichung gilt und wann eine Quelle fertig ist, entscheidet der Kern.

import React, { useCallback, useEffect, useRef, useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import { ask, save } from "@tauri-apps/plugin-dialog";

import {
  api,
  canManage,
  canVote,
  Credibility,
  CREDIBILITY_LABEL,
  FindingValue,
  isFinding,
  EntryStatus,
  errorText,
  Extraction,
  FormCell,
  FormEntryView,
  FormField,
  FormStageView,
  FormValue,
  Frequency,
  Highlight,
  gateText,
  MineStatus,
  SchemaElement,
  showValue,
  term,
  ValueSource,
  FormCarrySource,
} from "./api";
import { distribute, syncIfLinked } from "./SharedFolder";
import { ExtractionDialog, ExtractionLine, ExtractionState } from "./AiExtraction";
import { Block, blocksOf, slot, splitPlace } from "./formBlocks";
import { requestId } from "./AiSuggestion";
import { useHighlights } from "./highlights";
import { PdfHandle, pdfPages, PdfView } from "./PdfView";
import { stageState } from "./ReviewPage";
import { HelpButton } from "./Guidance";
import { FocusButton, useFocusMode } from "./focus";
import { formatTime, t, tn } from "./i18n";
import { inFolder, useScreeningLayout, useSettings } from "./settings";
import { useRefreshSidebar } from "./shared";
import { SubsetsGroup } from "./Subsets";
import { TermText, usePdfTerms, useThesaurus } from "./Thesaurus";
import { Banner, Empty, Group, Icon, More, PageHeader, Pill, Row, Segmented, Stat } from "./ui";

const MINE_LABEL: Record<MineStatus, string> = {
  open: t("offen"),
  draft: t("angefangen"),
  completed: t("fertig"),
  todo: t("nachzutragen"),
  to_verify: t("zu prüfen"),
  locked: t("bearbeitet jemand anderes"),
  other: t("andere Teilmenge"),
};
const MINE_TONE: Record<MineStatus, string | undefined> = { open: undefined, draft: "yellow", completed: "green", todo: "red", to_verify: "blue", locked: undefined, other: undefined };
const STATUS_LABEL: Record<EntryStatus, string> = {
  open: t("wartet auf Bearbeitung"),
  extracted: t("wartet auf Prüfung"),
  conflict: t("Abweichung"),
  incomplete: t("Pflichtfeld leer"),
  done: t("abgeglichen"),
};
const STATUS_TONE: Record<EntryStatus, string | undefined> = { open: undefined, extracted: "blue", conflict: "red", incomplete: "yellow", done: "green" };
const MODE_LABEL: Record<string, string> = { unanimous: t("doppelt"), single_verified: t("einfach mit Prüfung") };

const typeLabel = (types: SchemaElement[], key: string) => types.find((st) => st.key === key)?.label ?? key;

/** Wert einer Zelle für die Tabelle; bei wiederholbaren Feldern „Bezeichnung: Wert | …“ ohne verworfene Einträge. */
function cellText(cell: FormCell): string {
  if (!cell.instances || cell.instances.length === 0) return showValue(cell.value);
  return cell.instances
    .filter((c) => !(c.status === "consensus" && c.value === null))
    .map((c) => {
      const text = c.status === "differs" ? t("weicht ab") : showValue(c.value);
      return !text ? "" : text === c.instance || !c.instance ? text : `${c.instance}: ${text}`;
    })
    .filter(Boolean)
    .join(" | ");
}

function minutes(seconds: number): string {
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")} min`;
}

// ---------------------------------------------------------------- Tabelle

/** Je Stufe eine eigene Seite: Was zur vorigen geladen war, steht sonst noch da, wenn die neue schon gilt. */
export function FormStagePage() {
  const { stageId = "" } = useParams();
  return <FormStage key={stageId} />;
}

function FormStage() {
  const { reviewId = "", stageId = "" } = useParams();
  const navigate = useNavigate();
  const [view, setView] = useState<FormStageView | null>(null);
  const refreshSidebar = useRefreshSidebar();
  const [frequencies, setFrequencies] = useState<Frequency[]>([]);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  // Tabelle, Häufigkeiten und Export über alle Runden der Station statt nur über diese Stufe.
  const [rounds, setRounds] = useState(false);
  // Pilot mit abgeglichenen Werten, die sich als eigene Werte übernehmen lassen.
  const [carry, setCarry] = useState<FormCarrySource[]>([]);

  const load = useCallback(async () => {
    try {
      const loaded = await api.formStage(reviewId, stageId, rounds);
      setView(loaded);
      setCarry(await api.formCarrySources(reviewId, stageId).catch(() => []));
      setFrequencies(loaded.stage.blind_active ? [] : await api.formFrequencies(reviewId, stageId, rounds));
    } catch (e) {
      setError(errorText(e));
    }
  }, [reviewId, stageId, rounds]);
  useEffect(() => {
    load();
  }, [load]);

  /** `done` ist die Meldung danach; ohne sie meldet die Aktion selbst, wenn sie Text liefert. */
  async function run(action: () => Promise<unknown>, done?: string) {
    setError("");
    setNotice("");
    try {
      const said = await action();
      setNotice(done ?? (typeof said === "string" ? said : ""));
      await load();
      return true;
    } catch (e) {
      setError(errorText(e));
      return false;
    }
  }

  if (!view) return error ? <Banner kind="error">{error}</Banner> : null;
  const { stage, form, rows, counts } = view;
  const manage = canManage(view.role);
  const sources = term(view.terms, "sources", t("Quellen"));
  const mineOpen = rows.find((r) => r.mine !== "completed" && r.mine !== "locked" && r.mine !== "other");
  // In einer geteilten Stufe zählt der eigene Fortschritt nur über die eigenen Teilmengen.
  const mineTotal = rows.filter((r) => r.mine !== "other").length;
  // Bei einfacher Extraktion mit Prüfung prüft man oft nur, was andere extrahiert haben.
  const verifying = stage.decision_rule === "single_verified" && rows.some((r) => r.mine === "to_verify");
  // Wer selbst nichts extrahiert hat, während zu jeder Quelle genug andere fertig sind, klärt nur noch:
  // Die Seite zeigt dann keinen eigenen Fortschritt und führt zu den Abweichungen statt zum Extrahieren.
  const watching = !stage.blind_active && rows.length > 0 && rows.every((r) => (r.mine === "open" || r.mine === "other") && r.status !== null && r.status !== "open");
  const firstConflict = rows.find((r) => r.status === "conflict");
  const entry = (recordId: string, stage = stageId) => `/reviews/${reviewId}/forms/${stage}/${recordId}`;

  async function unblind() {
    let text = t("Danach sehen alle, die ein neues Paket bekommen, die Werte der anderen. Das lässt sich nicht zurücknehmen.");
    // Wer zu früh entblindet, nimmt den Übrigen die Unabhängigkeit; das soll die Frage sagen.
    if (view && view.sources_ready < rows.length) {
      text += "\n\n" + t("Erst {ready} von {n} {sources} sind von so vielen Personen fertig gemeldet, wie die Stufe verlangt. Wer danach noch einträgt, sieht die Werte der anderen.", { ready: view.sources_ready, n: rows.length, sources });
    }
    const ok = await ask(text, {
      title: t("Stufe entblinden?"), kind: "warning", okLabel: t("Entblinden"), cancelLabel: t("Abbrechen"),
    });
    if (ok) await run(async () => {
      await api.unblind(reviewId, stageId);
      return distribute(reviewId, t("Stufe entblindet."), view?.members.length);
    });
  }

  async function closeStage() {
    // Verblindet oder mit offenen Abweichungen schließt der Kern nicht; das steht hier vor der Rückfrage.
    setNotice("");
    if (stage.blind_active) {
      setError(t("Die Stufe ist noch verblindet. Entblinde sie zuerst und kläre, was offen ist; danach lässt sie sich schließen."));
      return;
    }
    const differing = counts?.conflict ?? 0;
    if (differing > 0 && stage.scope !== "sample") {
      setError(t("Quellen mit offenen Abweichungen: {n}. Kläre sie zuerst; danach lässt sich die Stufe schließen.", { n: differing }));
      return;
    }
    const gate = await api.gate(reviewId, stageId).catch(() => null);
    let text = t("Danach sind keine Werte mehr möglich, auch keine nachgereichten. Der Stand wird als Snapshot festgehalten.");
    const appraisal = form.purpose === "appraisal";
    if (gate) text += "\n\n" + (gate.passed ? t("Das Gate der Station ist erfüllt: {gate}.", { gate: gateText(gate, appraisal) }) : t("Das Gate der Station ist nicht erfüllt: {gate}.", { gate: gateText(gate, appraisal) }));
    if (differing > 0) text += "\n\n" + t("Quellen mit offenen Abweichungen: {n}. Nach dem Schließen lassen sie sich nicht mehr klären.", { n: differing });
    const ok = await ask(text, { title: t("Stufe schließen?"), kind: "warning", okLabel: t("Schließen"), cancelLabel: t("Abbrechen") });
    if (ok && await run(() => api.close(reviewId, stageId), t("Stufe geschlossen, Snapshot erstellt."))) {
      refreshSidebar();
      // Wer noch extrahiert, soll vom Schließen erfahren, bevor weitere Arbeit verloren geht.
      void syncIfLinked(reviewId).catch(() => null);
    }
  }

  async function exportFile(kind: "table" | "frequencies" | "json" | "long") {
    const base = kind === "table" ? t("extraktion-tabelle.csv") : kind === "frequencies" ? t("extraktion-haeufigkeiten.csv") : kind === "long" ? t("extraktion-gruppen.csv") : t("extraktion.json");
    const name = rounds ? base.replace(/\.(csv|json)$/, `-${t("alle-runden")}.$1`) : base;
    const format = kind === "json" ? "json" : "csv";
    const path = await save({ defaultPath: await inFolder("export", name, reviewId), filters: [{ name: format.toUpperCase(), extensions: [format] }] });
    if (path) await run(() => api.exportForm(reviewId, stageId, kind, path, rounds), kind === "json" ? t("JSON gespeichert.") : t("CSV gespeichert."));
  }

  return (
    <>
      <PageHeader
        back={<Link to={`/reviews/${reviewId}`} className="back-link"><Icon name="back" size={14} /> {t("Review")}</Link>}
        title={stage.name}
        subtitle={
          <>
            <Pill>{stageState(stage)}</Pill>
            <span>{t("{n} {sources}", { n: rows.length, sources })}</span>
            {stage.decision_rule === "unanimous" && stage.min_reviewers <= 1
              ? <span>{t("eine Person")}</span>
              : <>
                <span>{MODE_LABEL[stage.decision_rule] ?? stage.decision_rule}</span>
                {stage.decision_rule === "unanimous" && <span>{t("mind. {n} Personen", { n: stage.min_reviewers })}</span>}
              </>}
            {stage.seed !== null && <span>{t("Stichprobe je Quellenart, Seed {seed}", { seed: stage.seed })}</span>}
            <span>{form.confirmed ? t("{name}, Version {version}", { name: form.name, version: form.version }) : t("{name}, Version {version} (nicht bestätigt)", { name: form.name, version: form.version })}</span>
          </>
        }
        help={<HelpButton reviewId={reviewId} station={stage.station} context={stage.name} />}
      >
        {!stage.blind_active && <button onClick={() => exportFile("table")}><Icon name="csv" size={14} /> {t("Tabelle")}</button>}
        {!stage.blind_active && form.fields.some((f) => f.repeat) && (
          <button onClick={() => exportFile("long")} title={t("Je Eintrag eines wiederholbaren Abschnitts eine Zeile")}><Icon name="csv" size={14} /> {t("Langformat")}</button>
        )}
        {!stage.blind_active && frequencies.length > 0 && <button onClick={() => exportFile("frequencies")}><Icon name="csv" size={14} /> {t("Häufigkeiten")}</button>}
        {!stage.blind_active && <button onClick={() => exportFile("json")} title={t("Formular, Werte je Quelle und Häufigkeiten in einer Datei")}><Icon name="csv" size={14} /> JSON</button>}
        {manage && stage.blind_active && <button onClick={unblind}><Icon name="eye" size={14} /> {t("Entblinden")}</button>}
        {manage && !stage.closed && <button onClick={closeStage}><Icon name="lock" size={14} /> {t("Schließen")}</button>}
        {canVote(view.role) && !stage.closed && mineOpen && !watching && (
          <button className="primary" onClick={() => navigate(entry(mineOpen.record_id))}><Icon name="play" size={14} /> {mineOpen.mine === "to_verify" ? t("Prüfen") : form.purpose === "appraisal" ? t("Bewerten") : t("Extrahieren")}</button>
        )}
        {canVote(view.role) && !stage.closed && watching && firstConflict && (
          <button className="primary" onClick={() => navigate(entry(firstConflict.record_id))}><Icon name="play" size={14} /> {t("Abweichungen klären")}</button>
        )}
      </PageHeader>
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      {notice && <Banner kind="notice" onClose={() => setNotice("")}>{notice}</Banner>}
      {carry.map((c) => (
        <Banner key={c.stage_id} kind="notice">
          <div className="inline-actions">
            <span>{tn("Zu {n} {sources} gibt es abgeglichene Werte aus „{name}“. Du kannst sie als deine Werte übernehmen und hier prüfen; fertig meldest du jede Quelle selbst.", "Zu {n} {sources} gibt es abgeglichene Werte aus „{name}“. Du kannst sie als deine Werte übernehmen und hier prüfen; fertig meldest du jede Quelle selbst.", c.preview.n_sources, { name: c.name, sources })}</span>
            <button className="small" onClick={() => run(async () => {
              const done = await api.carryFormValues(reviewId, stageId, c.stage_id, true);
              return tn("{n} Wert übernommen.", "{n} Werte übernommen.", done.n_values);
            })}>{t("Werte übernehmen")}</button>
          </div>
        </Banner>
      ))}
      {view.todo > 0 && (
        <Banner kind="notice">
          {t("Das Formular hat neue Pflichtfelder. Bei {n} fertigen {sources} ist etwas nachzutragen.", { n: view.todo, sources })}
        </Banner>
      )}

      <div className="stats">
        {watching
          ? <Stat label={t("Dein Fortschritt")} value="–" detail={t("andere haben eingetragen; du klärst Abweichungen")} />
          : <Stat label={t("Dein Fortschritt")} value={`${view.mine_done} / ${mineTotal}`} detail={view.todo > 0 ? t("{n} nachzutragen", { n: view.todo }) : verifying ? t("fertig gemeldet oder geprüft") : t("fertig gemeldet")} />}
        {counts ? (
          <>
            <Stat label={t("Abgeglichen")} value={`${counts.done} / ${rows.length}`} detail={[counts.open && t("{n} offen", { n: counts.open }), counts.extracted && t("{n} zu prüfen", { n: counts.extracted }), counts.incomplete && t("{n} unvollständig", { n: counts.incomplete })].filter(Boolean).join(", ") || t("alle fertig")} />
            <Stat label={t("Abweichungen")} value={counts.conflict} tone={counts.conflict > 0 ? "wait" : undefined} detail={t("Quellen mit ungeklärtem Feld")} />
          </>
        ) : (
          <Stat label={t("Abgleich")} value={<Icon name="lock" size={20} />} detail={t("sichtbar nach dem Entblinden")} />
        )}
        {view.times.length > 0 && (
          <Stat
            label={t("Zeit je Quelle")}
            value={minutes(Math.round(view.times.reduce((sum, x) => sum + x.seconds * x.n, 0) / view.times.reduce((sum, x) => sum + x.n, 0)))}
            detail={view.times.map((x) => `${typeLabel(view.source_types, x.source_type) || t("ohne Quellenart")} ${minutes(x.seconds)}`).join(", ")}
          />
        )}
      </div>

      <SubsetsGroup reviewId={reviewId} stageId={stageId} units={sources} onChange={load} stamp={view} />

      {view.rounds.length > 1 && (
        <div className="form-scope">
          <Segmented
            label={t("Umfang")}
            value={rounds ? "rounds" : "stage"}
            onChange={(value) => setRounds(value === "rounds")}
            options={[
              { value: "stage", label: t("Diese Runde") },
              { value: "rounds", label: t("Alle Runden der Station") },
            ]}
          />
          {rounds && <span className="muted small-text">{t("Je Quelle gilt ihre späteste Runde. Tabelle, Häufigkeiten und Export folgen dieser Wahl.")}</span>}
        </div>
      )}

      <Group title={sources} footer={stage.blind_active ? t("Verblindet: Die Tabelle zeigt nur deine eigenen Werte.") : t("Gültige Werte nach dem Abgleich. Rot markierte Felder weichen ab und sind zu klären.")}>
        <div className="form-table-wrap">
          <table className="table form-table">
            <thead>
              <tr>
                <th>{t("Quelle")}</th>
                {view.all_rounds && <th>{t("Runde")}</th>}
                <th>{t("Dein Stand")}</th>
                {!stage.blind_active && <th>{t("Abgleich")}</th>}
                {form.fields.map((f) => <th key={f.key}>{f.label}</th>)}
              </tr>
            </thead>
            <tbody>
              {rows.map((row) => (
                <tr key={row.record_id} className="form-row" onClick={() => navigate(entry(row.record_id, row.stage_id ?? stageId))}>
                  <td className="form-source">
                    <Link to={entry(row.record_id, row.stage_id ?? stageId)}>{row.title || t("(ohne Titel)")}</Link>
                    <div className="muted small-text">
                      {[row.authors.split(";")[0], row.year, row.label, typeLabel(view.source_types, row.source_type), row.subset !== null ? t("Teilmenge {n}", { n: row.subset }) : null, row.n_records > 1 ? t("{n} Einträge", { n: row.n_records }) : null].filter(Boolean).join(", ")}
                    </div>
                  </td>
                  {view.all_rounds && <td className="num">{row.round ?? ""}</td>}
                  <td>{watching ? <span className="muted">–</span> : <Pill tone={MINE_TONE[row.mine]}>{MINE_LABEL[row.mine]}</Pill>}</td>
                  {row.status && <td><Pill tone={STATUS_TONE[row.status]}>{STATUS_LABEL[row.status]}</Pill>{row.n_completed !== null && <span className="muted small-text"> {row.n_completed}×</span>}</td>}
                  {!row.status && !stage.blind_active && <td><Pill tone="violet"><Icon name="lock" size={11} /> {t("verblindet")}</Pill></td>}
                  {row.cells.map((cell) => (
                    <td key={cell.field} className={`form-cell c-${cell.status}`} title={cell.status === "differs" ? cell.values.map((g) => `${g.name}: ${showValue(g.value) || t("leer")}`).join("\n") : undefined}>
                      {cell.status === "differs" && !cell.instances?.length ? t("weicht ab") : cellText(cell)}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Group>

      {frequencies.map((f) => {
        const max = Math.max(1, ...f.counts.map((c) => c.n));
        return (
          <Group key={f.field} title={t("Häufigkeiten: {label}", { label: f.label })} footer={[f.n_empty > 0 && t("{n} ohne Angabe", { n: f.n_empty }), f.n_open > 0 && t("{n} mit offener Abweichung", { n: f.n_open })].filter(Boolean).join(", ") || undefined}>
            {f.counts.map((c) => (
              <Row key={c.option}>
                <span>{c.option}</span>
                <span className="meter-cell">
                  <span className="meter"><span style={{ width: `${(c.n / max) * 100}%` }} /></span>
                  <span className="num">{c.n}</span>
                </span>
              </Row>
            ))}
          </Group>
        );
      })}
    </>
  );
}

// ---------------------------------------------------------------- Eingabe

/** Eingabe eines Befunds: Text, Belegzitat, Seite und Glaubwürdigkeit. Geschrieben wird beim Verlassen
 *  eines Teils, die Glaubwürdigkeit sofort; ohne Befundtext ist der Wert leer. */
function FindingInput({ id, value, disabled, onCommit, onFocus }: {
  id: string;
  value: FormValue;
  disabled: boolean;
  onCommit: (value: FormValue) => void;
  onFocus?: () => void;
}) {
  const given: FindingValue = isFinding(value) ? value : { finding: "" };
  const [draft, setDraft] = useState<FindingValue>(given);
  useEffect(() => setDraft(isFinding(value) ? value : { finding: "" }), [value]);
  const commit = (next: FindingValue) => {
    const out: FindingValue = { finding: next.finding.trim() };
    if (next.illustration?.trim()) out.illustration = next.illustration.trim();
    if (next.page && next.page >= 1) out.page = Math.trunc(next.page);
    if (next.credibility) out.credibility = next.credibility;
    onCommit(out.finding ? out : null);
  };
  return (
    <div className="finding-input">
      <textarea
        id={id}
        rows={2}
        placeholder={t("Befund in den Worten der Studie")}
        value={draft.finding}
        disabled={disabled}
        onChange={(e) => setDraft({ ...draft, finding: e.target.value })}
        onBlur={() => commit(draft)}
      />
      <textarea
        id={`${id}-illustration`}
        rows={2}
        placeholder={t("Belegzitat (Illustration); eine Markierung im Volltext lässt sich übernehmen")}
        value={draft.illustration ?? ""}
        disabled={disabled}
        onFocus={onFocus}
        onChange={(e) => setDraft({ ...draft, illustration: e.target.value })}
        onBlur={() => commit(draft)}
      />
      <div className="finding-meta">
        <label>
          {t("Seite")}{" "}
          <input
            className="narrow-input"
            type="number"
            min={1}
            step={1}
            value={draft.page ?? ""}
            disabled={disabled}
            onChange={(e) => setDraft({ ...draft, page: e.target.value === "" ? undefined : Number(e.target.value) })}
            onBlur={() => commit(draft)}
          />
        </label>
        <label>
          {t("Glaubwürdigkeit")}{" "}
          <select
            value={draft.credibility ?? ""}
            disabled={disabled || !draft.finding.trim()}
            onChange={(e) => {
              const next = { ...draft, credibility: (e.target.value || undefined) as Credibility | undefined };
              setDraft(next);
              commit(next);
            }}
          >
            <option value="">–</option>
            {(Object.keys(CREDIBILITY_LABEL) as Credibility[]).map((c) => <option key={c} value={c}>{CREDIBILITY_LABEL[c]}</option>)}
          </select>
        </label>
      </div>
    </div>
  );
}

/** Eingabe eines Feldes. Geschrieben wird beim Verlassen des Feldes, bei Auswahlen sofort. */
function FieldInput({ field, value, disabled, onCommit, onFocus, place }: {
  field: FormField;
  /** Platz des Wertes (`feld` oder `feld#n`); bestimmt die Kennung des Eingabefeldes. */
  place?: string;
  value: FormValue;
  disabled: boolean;
  onCommit: (value: FormValue) => void;
  /** Ein Text- oder Zitatfeld hat den Fokus bekommen; dorthin geht der Text einer Markierung. */
  onFocus?: () => void;
}) {
  const [text, setText] = useState(showValue(value));
  useEffect(() => setText(showValue(value)), [value]);
  const id = `field-${place ?? field.key}`;
  const options = field.options ?? [];
  switch (field.type) {
    case "choice":
      return (
        <select id={id} value={typeof value === "string" ? value : ""} disabled={disabled} onChange={(e) => onCommit(e.target.value || null)}>
          <option value="">–</option>
          {typeof value === "string" && !options.includes(value) && <option value={value}>{value}</option>}
          {options.map((o) => <option key={o} value={o}>{o}</option>)}
        </select>
      );
    case "multi_choice": {
      const chosen = Array.isArray(value) ? value : [];
      return (
        <div className="check-list" role="group" aria-labelledby={`${id}-label`}>
          {options.map((o) => (
            <label key={o} className="check">
              <input
                type="checkbox"
                checked={chosen.includes(o)}
                disabled={disabled}
                onChange={(e) => onCommit(e.target.checked ? [...chosen, o] : chosen.filter((c) => c !== o))}
              />{" "}
              {o}
            </label>
          ))}
        </div>
      );
    }
    case "integer":
      return (
        <input
          id={id}
          className="narrow-input"
          type="number"
          step={1}
          value={text}
          disabled={disabled}
          onChange={(e) => setText(e.target.value)}
          onBlur={() => onCommit(text.trim() === "" ? null : Math.trunc(Number(text)))}
        />
      );
    case "finding":
      return <FindingInput id={id} value={value} disabled={disabled} onCommit={onCommit} onFocus={onFocus} />;
    case "decimal":
      return <input id={id} className="narrow-input" inputMode="decimal" placeholder={t("z. B. 12,5")} value={text} disabled={disabled} onChange={(e) => setText(e.target.value)} onBlur={() => onCommit(text.trim() || null)} />;
    default:
      return (
        <textarea
          id={id}
          rows={field.type === "quote" ? 3 : 2}
          placeholder={field.type === "quote" ? t("Wörtliche Stelle; eine Markierung im Volltext lässt sich übernehmen") : undefined}
          value={text}
          disabled={disabled}
          onFocus={onFocus}
          onChange={(e) => setText(e.target.value)}
          onBlur={() => onCommit(text.trim() || null)}
        />
      );
  }
}

/** Abgleich eines Feldes nach dem Entblinden: Werte der anderen, Stand und die Klärung. */
function CellCompare({ field, cell, mayResolve, onResolve }: {
  field: FormField;
  cell: FormCell;
  mayResolve: boolean;
  onResolve: (value: FormValue) => void;
}) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState<FormValue>(cell.value);
  return (
    <div className={`cell-compare c-${cell.status}`}>
      {cell.status === "differs" && <p className="cell-line"><Icon name="flag" size={11} /> {t("Die Werte weichen ab.")}</p>}
      {cell.status === "consensus" && <p className="cell-line"><Icon name="check" size={11} /> {t("Geklärt: {value}", { value: showValue(cell.value) || t("leer") })}</p>}
      {(cell.status === "differs" || cell.status === "consensus") && cell.values.map((g) => (
        <p className="cell-line" key={g.actor_id}>
          <span><strong>{g.name}:</strong> {showValue(g.value) || t("leer")}</span>
          {mayResolve && cell.status === "differs" && <button className="link" onClick={() => onResolve(g.value)}>{t("übernehmen")}</button>}
        </p>
      ))}
      {mayResolve && !editing && (
        <button className="link" onClick={() => { setDraft(cell.value); setEditing(true); }}>
          {cell.status === "differs" ? t("Anderen Wert festlegen …") : t("Gültigen Wert ändern …")}
        </button>
      )}
      {editing && (
        <div className="cell-resolve">
          <FieldInput field={{ ...field, key: `${field.key}-resolve` }} value={draft} disabled={false} onCommit={setDraft} />
          <span className="inline-actions">
            <button onClick={() => setEditing(false)}>{t("Abbrechen")}</button>
            <button className="primary" onClick={() => { onResolve(draft); setEditing(false); }}>{t("Als gültigen Wert festlegen")}</button>
          </span>
        </div>
      )}
    </div>
  );
}

/**
 * Je Quelle eine eigene Seite. Ohne den Schlüssel bliebe der Zustand beim Blättern stehen, und die Antwort auf
 * das Speichern der vorigen Quelle schriebe ihren Wert ins Formular der nächsten.
 */
export function FormEntryPage() {
  const { stageId = "", recordId = "" } = useParams();
  return <FormEntry key={`${stageId}/${recordId}`} />;
}

function FormEntry() {
  const { reviewId = "", stageId = "", recordId = "" } = useParams();
  const navigate = useNavigate();
  const [entry, setEntry] = useState<FormEntryView | null>(null);
  const [values, setValues] = useState<Record<string, FormValue>>({});
  // Selbst extrahieren, obwohl andere die Quelle schon fertig haben
  const [own, setOwn] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [reading, setReading] = useState("abstract");
  const [focus, setFocus] = useFocusMode();
  const settings = useSettings();
  const { glossary } = useThesaurus(reviewId);
  const [layout] = useScreeningLayout(reviewId);
  const pdfTerms = usePdfTerms(reviewId, stageId, glossary, layout.highlight);
  const [ai, setAi] = useState<ExtractionState | null>(null);
  const [busy, setBusy] = useState(false);
  const [sources, setSources] = useState<Record<string, ValueSource>>({});
  // Das zuletzt fokussierte Text- oder Zitatfeld (Platz `feld` oder `feld#n`): Dorthin geht der Text einer Markierung.
  const [activePlace, setActive] = useState<string | null>(null);
  const active = activePlace;
  // Neu ergänzte, noch leere Einträge je wiederholbarem Abschnitt.
  const [added, setAdded] = useState<Record<string, number[]>>({});
  // Name eines Eintrags, den die prüfende oder klärende Person ergänzt.
  const [newLabel, setNewLabel] = useState<Record<string, string>>({});
  // Eine Stelle, die der Leser zeigen soll, sobald der Volltext geladen ist.
  const [jump, setJump] = useState<{ page: number | null; text: string; highlight: string | null } | null>(null);
  const pdf = useRef<PdfHandle>(null);
  // Schreiben nacheinander: Verlassen eines Feldes und Übernehmen einer Markierung folgen dicht aufeinander.
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  // Wann zuletzt ein Wert gespeichert wurde: Jedes Feld speichert beim Verlassen, nicht erst „Fertig melden“.
  const [savedAt, setSavedAt] = useState<Date | null>(null);
  const started = useRef(Date.now());
  // Die Quelle, die gerade offen ist: Eine Antwort der KI zu einer verlassenen Quelle öffnet keinen Dialog.
  const shown = useRef(recordId);
  // Kennung der laufenden KI-Anfrage; leer, wenn keine läuft oder sie abgebrochen wurde.
  const aiRequest = useRef("");
  shown.current = recordId;

  const load = useCallback(async () => {
    try {
      const loaded = await api.formEntry(reviewId, stageId, recordId);
      setEntry(loaded);
      setValues(loaded.values);
      setSources(loaded.sources ?? {});
      return loaded;
    } catch (e) {
      setError(errorText(e));
      return null;
    }
  }, [reviewId, stageId, recordId]);

  useEffect(() => {
    setEntry(null);
    setError("");
    setNotice("");
    setAi(null);
    setOwn(false);
    setActive(null);
    setAdded({});
    setNewLabel({});
    setJump(null);
    started.current = Date.now();
    load().then((loaded) => setReading(loaded?.fulltexts[0] ?? "abstract"));
  }, [load]);

  const loadFulltext = useCallback(() => api.readFulltext(reviewId, reading), [reviewId, reading]);
  const mayMark = entry !== null && canVote(entry.role) && !entry.stage.closed;
  const marks = useHighlights(reviewId, reading === "abstract" ? null : reading, mayMark ? stageId : null, setError);

  // Eine gewünschte Stelle zeigen, sobald der Leser den Volltext geladen hat.
  useEffect(() => {
    if (!jump || reading === "abstract") return;
    let tries = 0;
    let stopped = false;
    const attempt = async () => {
      if (stopped) return;
      const viewer = pdf.current;
      if (viewer?.ready()) {
        setJump(null);
        if (jump.highlight && viewer.showMark(jump.highlight)) return;
        if (jump.text) await viewer.findQuote(jump.page, jump.text);
        else if (jump.page) viewer.goTo(jump.page);
        return;
      }
      tries += 1;
      if (tries < 40) window.setTimeout(attempt, 250);
    };
    void attempt();
    return () => {
      stopped = true;
    };
  }, [jump, reading]);

  if (!entry) return error ? <Banner kind="error">{error}</Banner> : null;
  const { stage, form, record, compared } = entry;
  // Andere haben diese Quelle schon extrahiert und diese Person hat nichts eingetragen: Dann zeigt die
  // Seite die gültigen Werte mit den Abweichungen (`resolve`) statt leerer eigener Felder. Wer doch selbst
  // extrahieren will, schaltet um.
  const untouched = !entry.completed && Object.values(values).every((v) => v === null);
  const pageMode = entry.mode === "extract" && compared !== null && compared.status !== "open" && untouched && !own ? "resolve" : entry.mode;
  const mode = pageMode;
  const source = term(entry.terms, "source", t("Quelle"));
  const all = [record, ...entry.companions];
  const base = `/reviews/${reviewId}/forms/${stageId}`;
  const blocks = blocksOf(form.fields);
  /** Eigene Einträge eines Abschnitts: Nummern mit einem Wert, dazu neu ergänzte. */
  const ownInstances = (section: { id: string; fields: FormField[] }) => {
    const found = new Set<number>(added[section.id] ?? []);
    for (const [place, value] of Object.entries(values)) {
      const [key, n] = splitPlace(place);
      if (n && value !== null && section.fields.some((f) => f.key === key)) found.add(Number(n));
    }
    return [...found].sort((a, b) => a - b);
  };
  // Fehlende Pflichtangaben, bei Einträgen mit der Bezeichnung in Klammern.
  const missing: string[] = blocks.flatMap((block) =>
    block.kind === "field"
      ? block.field.required && (values[block.field.key] ?? null) === null ? [block.field.label] : []
      : ownInstances(block).flatMap((n) => {
          const label = showValue(values[slot(block.id, n)] ?? null) || t("Eintrag {n}", { n });
          return block.fields
            .filter((f) => f.required && (values[slot(f.key, n)] ?? null) === null)
            .map((f) => (f.key === block.id ? f.label : `${f.label} (${label})`));
        }),
  );
  const mayResolve = compared !== null && canVote(entry.role) && !stage.closed;

  /** Schreibt einen Wert. Ohne neue Stelle behält ein Wert die bisherige; ein leerer Wert hat keine. */
  function commit(field: FormField, value: FormValue, source?: ValueSource | null, index = 0) {
    setError("");
    const place = slot(field.key, index);
    const from = value === null ? null : source === undefined ? (sources[place] ?? null) : source;
    // Der Wert gilt hier sofort, nicht erst nach der Antwort: Zwei schnell gesetzte Häkchen bauen aufeinander
    // auf, und „Fertig melden“ ist nicht gesperrt, solange die letzte Pflichtangabe noch gespeichert wird.
    // Scheitert das Speichern, steht wieder der alte Wert da.
    let before: FormValue | undefined;
    setValues((old) => {
      before = old[place];
      return { ...old, [place]: value };
    });
    const run = queue.current.then(async () => {
      try {
        if (await api.formValue(reviewId, stageId, recordId, field.key, value, from, index)) {
          setSavedAt(new Date());
          setSources((old) => {
            const next = { ...old };
            if (from) next[place] = from;
            else delete next[place];
            return next;
          });
        }
      } catch (e) {
        setValues((old) => {
          const next = { ...old };
          if (before === undefined) delete next[place];
          else next[place] = before;
          return next;
        });
        setError(errorText(e));
      }
    });
    queue.current = run;
    return run;
  }

  /** Übernimmt den Text einer Markierung in ein Feld: das genannte oder das zuletzt fokussierte. */
  async function takeQuote(mark: Highlight, to?: string) {
    const active = to ?? activePlace;
    const [key, n] = splitPlace(active ?? "");
    const index = mode === "extract" ? Number(n ?? 0) : 0;
    const field = entry?.form.fields.find((f) => f.key === key);
    if (!field || !mark.text || !active) return;
    let value: FormValue;
    if (field.type === "finding") {
      // Beim Befund geht die Markierung ins Belegzitat, mit ihrer Seite; der Befundtext bleibt.
      const own = values[active];
      const text = (document.getElementById(`field-${active}`) as HTMLTextAreaElement | null)?.value.trim() ?? "";
      const given: FindingValue = isFinding(own) ? own : { finding: "" };
      const finding = text || given.finding || mark.text;
      const illustration = given.illustration ? `${given.illustration}\n${mark.text}` : mark.text;
      value = { ...given, finding, illustration, page: given.page ?? mark.page };
    } else {
      // Was im Feld steht, auch wenn es noch nicht gespeichert ist.
      const box = document.getElementById(`field-${active}`) as HTMLTextAreaElement | null;
      const before = (box?.value ?? showValue(values[active] ?? null)).trim();
      value = before ? `${before}\n${mark.text}` : mark.text;
    }
    // Beim Prüfen ist der Platz eine Bezeichnung (`feld#Bezeichnung`), kein Index.
    if (mode === "verify") await resolve(field, value, n ?? null);
    else await commit(field, value, { page: mark.page, highlight: mark.id }, index);
    setNotice(t("Markierung in „{field}“ übernommen.", { field: field.label }));
  }

  /** Zeigt die Stelle eines Wertes oder eines Zitats im Volltext. */
  function show(page: number | null, text: string, highlight: string | null) {
    if (reading === "abstract" && entry?.fulltexts[0]) setReading(entry.fulltexts[0]);
    setJump({ page, text, highlight });
  }

  async function resolve(field: FormField, value: FormValue, instance: string | null = null) {
    setError("");
    try {
      await api.formConsensus(reviewId, stageId, recordId, field.key, value, "", instance);
      await load();
    } catch (e) {
      setError(errorText(e));
    }
  }

  /** Liest den Text des Volltexts und holt dazu einen Vorschlag der KI für die Felder des Formulars. */
  async function askAi() {
    const fulltext = reading !== "abstract" ? reading : entry!.fulltexts[0];
    if (!fulltext) return;
    setError("");
    setAi({ step: "loading", recordId });
    const id = requestId();
    aiRequest.current = id;
    const failed = (e: unknown, file: boolean) => {
      if (shown.current === recordId && aiRequest.current === id) setAi((now) => (now ? { step: "error", recordId, text: errorText(e), file } : now));
    };
    // Erst die Datei: Was an ihr scheitert, behebt kein zweiter Versuch und keine Einstellung der KI.
    let pages: string[];
    try {
      pages = await pdfPages(await api.readFulltext(reviewId, fulltext));
    } catch (e) {
      return failed(e, true);
    }
    if (aiRequest.current !== id) return;
    if (!pages.join("").trim()) return failed(t("Aus diesem Volltext lässt sich kein Text lesen. Vermutlich ist es ein Scan ohne Textebene."), true);
    try {
      const suggestion = await api.aiExtract(reviewId, stageId, recordId, fulltext, pages, id);
      // Abgebrochen: Die Antwort ist verworfen und steht nicht im Log.
      if (shown.current !== recordId || aiRequest.current !== id) return;
      setAi((now) => (now ? { step: "done", recordId, suggestion } : now));
      await load();
    } catch (e) {
      failed(e, false);
    }
  }

  async function applyAi(suggestion: Extraction, keys: string[]) {
    setBusy(true);
    setError("");
    try {
      const changed = await api.aiExtractApply(reviewId, stageId, recordId, suggestion.id, keys);
      setAi(null);
      setNotice(keys.length === 0 ? t("KI-Vorschlag verworfen. Eingetragen wurde nichts.") : tn("{n} Wert aus dem KI-Vorschlag eingetragen. Prüfe ihn am Volltext.", "{n} Werte aus dem KI-Vorschlag eingetragen. Prüfe sie am Volltext.", changed));
      await load();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function complete() {
    setError("");
    try {
      // Erst wenn der letzte Wert gespeichert ist: Der Abschluss stünde sonst vor ihm im Log.
      await queue.current;
      // Die Zeit zählt nur beim ersten Abschluss; späteres Nachtragen würde sie verfälschen.
      const seconds = entry!.completed ? null : Math.round((Date.now() - started.current) / 1000);
      await api.completeEntry(reviewId, stageId, recordId, seconds);
      if (entry!.next_open) navigate(`${base}/${entry!.next_open}`);
      else {
        setNotice(mode === "verify"
          ? t("Prüfung abgeschlossen. Das war die letzte offene {source}; speichere im Review unter „Austausch“ eine Rückmeldung.", { source })
          : t("Fertig gemeldet. Das war die letzte offene {source}; speichere im Review unter „Austausch“ eine Rückmeldung.", { source }));
        await load();
      }
    } catch (e) {
      setError(errorText(e));
    }
  }

  /** Entfernt einen eigenen Eintrag; ein noch leerer verschwindet nur hier. */
  async function removeInstance(section: { id: string; fields: FormField[] }, index: number) {
    setError("");
    try {
      const filled = section.fields.some((f) => (values[slot(f.key, index)] ?? null) !== null);
      if (filled) await queue.current.then(() => api.removeInstance(reviewId, stageId, recordId, section.id, index));
      setAdded((old) => ({ ...old, [section.id]: (old[section.id] ?? []).filter((n) => n !== index) }));
      await load();
    } catch (e) {
      setError(errorText(e));
    }
  }

  /** Ein Feld der Eingabe: eigener Wert oder, beim Prüfen und Klären, der gültige Wert mit Abgleich. */
  /** `compare`: ein Feld im Abgleich eines Abschnitts, auch beim Extrahieren nur mit den gültigen Werten. */
  function renderField(field: FormField, index: number, cell: FormCell | undefined, instance: string | null, compare = false) {
    const mode = compare ? "resolve" : pageMode;
    const place = mode === "extract" ? slot(field.key, index) : instance ? `${field.key}#${instance}` : field.key;
    const own = values[place] ?? null;
    const shown = mode === "verify" || mode === "resolve" ? (cell?.value ?? null) : own;
    const from = mode === "extract" ? sources[place] : undefined;
    return (
      <div className="form-field" key={place}>
        <label htmlFor={`field-${place}`} id={`field-${place}-label`}>
          {field.label}{field.required && <span className="required" title={t("Pflichtfeld")}> *</span>}
          {from && entry!.fulltexts.length > 0 && (
            <button
              type="button"
              className="small field-source"
              title={t("Stelle im Volltext zeigen")}
              onClick={() => show(from.page, showValue(own), from.highlight ?? null)}
            >
              {t("S. {page}", { page: from.page })} ↗
            </button>
          )}
        </label>
        {field.description && <p className="muted small-text">{field.description}</p>}
        <FieldInput
          field={field}
          place={place}
          value={shown}
          disabled={mode !== "extract"}
          onCommit={(value) => void commit(field, value, undefined, index)}
          onFocus={field.type === "text" || field.type === "quote" || field.type === "finding" ? () => setActive(place) : undefined}
        />
        {active === place && takeTarget && (marks?.items.length ?? 0) > 0 && reading !== "abstract" && (
          <p className="muted small-text">{t("Markierungen im Volltext lassen sich in dieses Feld übernehmen.")}</p>
        )}
        {cell && (cell.status === "differs" || cell.status === "consensus" || (mayResolve && mode === "verify")) && (
          <CellCompare field={field} cell={cell} mayResolve={mayResolve} onResolve={(value) => resolve(field, value, instance)} />
        )}
      </div>
    );
  }

  /** Ein wiederholbarer Abschnitt: beim Extrahieren die eigenen Einträge, sonst die abgeglichenen. */
  function renderSection(block: Extract<Block, { kind: "section" }>) {
    const labelField = block.fields[0];
    if (mode === "extract") {
      const numbers = ownInstances(block);
      const next = Math.max(0, ...numbers) + 1;
      // Nach dem Entblinden klärt auch, wer selbst extrahiert hat: Weicht ein Eintrag ab, steht der Abgleich
      // des Abschnitts unter den eigenen Einträgen, wie bei einfachen Feldern der Vergleich unter dem Feld.
      const differs = mayResolve && block.fields.some((f) =>
        compared?.cells.find((c) => c.field === f.key)?.instances?.some((c) => c.status === "differs"));
      return (
        <React.Fragment key={block.id}>
          {differs && (
            <div className="form-section-compare">
              {compareSection(block, labelField, t("Abgleich „{section}“", { section: block.name }))}
            </div>
          )}
          <h3 className="form-group-title">{block.name} <small className="muted">{t("wiederholbar")}</small></h3>
          {numbers.length === 0 && <p className="muted small-text">{t("Noch kein Eintrag.")}</p>}
          {numbers.map((n) => (
            <div className="form-instance" key={n}>
              <div className="form-instance-head">
                <strong>{showValue(values[slot(block.id, n)] ?? null) || t("Eintrag {n}", { n })}</strong>
                <button type="button" className="link" onClick={() => removeInstance(block, n)}><Icon name="x" size={11} /> {t("Entfernen")}</button>
              </div>
              {block.fields.map((field) => renderField(field, n, undefined, null))}
            </div>
          ))}
          <button
            type="button"
            className="small"
            disabled={next > 50}
            onClick={() => setAdded((old) => ({ ...old, [block.id]: [...(old[block.id] ?? []), next] }))}
          >
            <Icon name="plus" size={12} /> {t("„{section}“ ergänzen", { section: block.name })}
          </button>
        </React.Fragment>
      );
    }
    return <React.Fragment key={block.id}>{compareSection(block, labelField, block.name)}</React.Fragment>;
  }

  /**
   * Zwei verschieden benannte Einträge zu einem: `keep` bleibt mit seiner Bezeichnung, `drop` wird verworfen.
   * Felder mit nur einem Wert über beide hinweg werden geklärt; weichen Werte ab, nennt die Meldung sie.
   */
  async function merge(block: Extract<Block, { kind: "section" }>, labelField: FormField, keep: string, drop: string) {
    const cellOf = (key: string, name: string) => compared?.cells.find((c) => c.field === key)?.instances?.find((c) => c.instance === name);
    const open: string[] = [];
    setError("");
    try {
      for (const field of block.fields.filter((f) => f.key !== labelField.key)) {
        const given = [cellOf(field.key, keep), cellOf(field.key, drop)].flatMap((c) => c?.values ?? []).map((g) => g.value).filter((v) => v !== null);
        const distinct = [...new Map(given.map((v) => [JSON.stringify(v), v])).values()];
        if (distinct.length === 1) await api.formConsensus(reviewId, stageId, recordId, field.key, distinct[0], "", keep);
        else if (distinct.length > 1) open.push(field.label);
      }
      await api.formConsensus(reviewId, stageId, recordId, labelField.key, keep, "", keep);
      await api.formConsensus(reviewId, stageId, recordId, labelField.key, null, t("zusammengeführt mit „{name}“", { name: keep }), drop);
      await load();
      setNotice(open.length
        ? t("„{drop}“ ist in „{keep}“ aufgegangen. Noch festzulegen, weil die Werte abweichen: {fields}.", { drop, keep, fields: open.join(", ") })
        : t("„{drop}“ ist in „{keep}“ aufgegangen.", { drop, keep }));
    } catch (e) {
      setError(errorText(e));
    }
  }

  /** Abgleich eines wiederholbaren Abschnitts: je Bezeichnung die Werte aller, mit Klärung. */
  function compareSection(block: Extract<Block, { kind: "section" }>, labelField: FormField, title: string) {
    const cells = (key: string) => compared?.cells.find((c) => c.field === key)?.instances ?? [];
    const labels = cells(block.id);
    const pairs = (compared?.similar ?? []).filter((p) => p.section === block.id);
    return (
      <>
        <h3 className="form-group-title">{title} <small className="muted">{t("wiederholbar")}</small></h3>
        {mayResolve && pairs.map((p) => (
          <div className="similar-pair" key={`${p.a}|${p.b}`}>
            <span>{t("Vermutlich derselbe Eintrag, verschieden benannt: „{a}“ und „{b}“", { a: p.a, b: p.b })}</span>
            <span className="inline-actions">
              <button type="button" className="small" onClick={() => merge(block, labelField, p.a, p.b)}>{t("Als „{name}“ zusammenführen", { name: p.a })}</button>
              <button type="button" className="small" onClick={() => merge(block, labelField, p.b, p.a)}>{t("Als „{name}“ zusammenführen", { name: p.b })}</button>
            </span>
          </div>
        ))}
        {labels.length === 0 && <p className="muted small-text">{t("Kein Eintrag.")}</p>}
        {labels.map((label, i) => {
          const name = label.instance ?? "";
          const dropped = label.status === "consensus" && label.value === null;
          return (
            <div className={`form-instance${dropped ? " dropped" : ""}`} key={name}>
              <div className="form-instance-head">
                <strong>{name}</strong>
                {dropped && <Pill tone="gray">{t("verworfen")}</Pill>}
                {mayResolve && (dropped
                  ? <button type="button" className="link" onClick={() => resolve(labelField, name, name)}>{t("Wiederherstellen")}</button>
                  : <button type="button" className="link" onClick={() => resolve(labelField, null, name)}><Icon name="x" size={11} /> {t("Eintrag verwerfen")}</button>)}
              </div>
              {!dropped && block.fields.map((field) => renderField(field, 0, cells(field.key)[i], name, mode === "extract"))}
            </div>
          );
        })}
        {mayResolve && (
          <form
            className="inline-actions"
            onSubmit={(e) => {
              e.preventDefault();
              const name = (newLabel[block.id] ?? "").trim();
              if (name) resolve(labelField, name, name).then(() => setNewLabel((old) => ({ ...old, [block.id]: "" })));
            }}
          >
            <input
              value={newLabel[block.id] ?? ""}
              onChange={(e) => setNewLabel((old) => ({ ...old, [block.id]: e.target.value }))}
              placeholder={t("Bezeichnung eines fehlenden Eintrags")}
              aria-label={t("Bezeichnung eines fehlenden Eintrags")}
            />
            <button type="submit" className="small"><Icon name="plus" size={12} /> {t("Ergänzen")}</button>
          </form>
        )}
        {compared?.duplicates.some((d) => labels.some((l) => l.instance && d.toLowerCase() === l.instance.toLowerCase())) && (
          <p className="reading-note">{t("Eine Bezeichnung ist bei einer Person doppelt vergeben. Die Person muss einen der Einträge umbenennen oder entfernen.")}</p>
        )}
      </>
    );
  }

  const [activeKey] = splitPlace(active ?? "");
  const target = form.fields.find((f) => f.key === activeKey);
  // Wohin eine Stelle übernommen werden kann: das zuletzt angeklickte Feld und, beim Extrahieren, jedes Feld,
  // das Text aufnimmt (in wiederholbaren Abschnitten je eigenem Eintrag).
  const takesText = (f: FormField) => f.type === "text" || f.type === "quote" || f.type === "finding";
  const choices = mode !== "extract" ? [] : blocks.flatMap((block) =>
    block.kind === "field"
      ? takesText(block.field) ? [{ place: block.field.key, label: block.field.label }] : []
      : ownInstances(block).flatMap((n) => {
          const name = showValue(values[slot(block.id, n)] ?? null) || t("Eintrag {n}", { n });
          return block.fields.filter(takesText).map((f) => ({ place: slot(f.key, n), label: `${f.label} (${name})` }));
        }),
  );
  const takeTarget = mode === "extract" || (mode === "verify" && mayResolve) ? { label: target?.label ?? "", choices, onTake: takeQuote } : undefined;
  const aiOn = settings.ai.enabled && entry.ai.allowed && mode === "extract" && entry.fulltexts.length > 0;
  const tabs = [{ value: "abstract", label: t("Titel und Abstract") }, ...entry.fulltexts.map((id, i) => ({ value: id, label: entry.fulltexts.length > 1 ? t("Volltext {n}", { n: i + 1 }) : t("Volltext") }))];
  let group = "";

  return (
    <div className="screening form-entry">
      <div className="screening-top">
        <Link to={base} className="back-link" title={stage.name}><Icon name="back" size={14} /> {stage.name}</Link>
        <div className="screening-title">
          <strong>{t("{source} {position} von {total}", { source, position: entry.position, total: entry.total })}</strong>
          {stage.blind_active && <Pill tone="violet"><Icon name="lock" size={11} /> {t("verblindet")}</Pill>}
          {mode === "verify" && <Pill tone="blue">{t("Prüfung")}</Pill>}
          {compared && <Pill tone={STATUS_TONE[compared.status]}>{STATUS_LABEL[compared.status]}</Pill>}
        </div>
        <span className="screening-tools">
          <FocusButton on={focus} onChange={setFocus} />
          <button className="ghost" disabled={!entry.previous} onClick={() => navigate(`${base}/${entry.previous}`)}>{t("Zurück")}</button>
          <button className="ghost" disabled={!entry.next} onClick={() => navigate(`${base}/${entry.next}`)}>{t("Weiter")}</button>
          <span className="focus-hide"><HelpButton reviewId={reviewId} station={stage.station} context={stage.name} /></span>
        </span>
      </div>
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      {notice && <Banner kind="notice" onClose={() => setNotice("")}>{notice}</Banner>}
      {ai && ai.recordId === recordId && (
        <ExtractionDialog
          reviewId={reviewId}
          state={ai}
          model={settings.ai.model}
          fields={form.fields}
          values={values}
          busy={busy}
          onApply={applyAi}
          onClose={() => {
            // Schließen, während die KI noch rechnet, bricht ab: Die Antwort wird verworfen.
            if (ai.step === "loading" && aiRequest.current) api.aiCancel(aiRequest.current).catch(() => undefined);
            aiRequest.current = "";
            setAi(null);
          }}
          onRetry={askAi}
          onQuote={(quote, page) => {
            setAi(null);
            show(page, quote, null);
          }}
        />
      )}

      <div className="screening-columns">
        <section className="screening-main">
          {tabs.length > 1 && (
            <div className="reading-switch">
              <Segmented label={t("Ansicht")} value={reading} onChange={setReading} options={tabs} />
              <span className="reading-title" title={record.title}>{record.title}</span>
            </div>
          )}
          {reading !== "abstract" ? (
            <PdfView
              key={reading}
              ref={pdf}
              reviewId={reviewId}
              load={loadFulltext}
              marks={marks}
              terms={pdfTerms}
              take={takeTarget}
              onExternal={() => api.openFulltext(reviewId, reading).catch((e) => setError(errorText(e)))}
            />
          ) : (
            <div className={`reading${layout.highlight ? "" : " no-highlight"}`}>
              {all.map((r, i) => (
                <article className={i === 0 ? "record record-large" : "record"} key={r.id}>
                  {i > 0 && <p className="muted small-text">{t("Weiterer Eintrag im Bündel")}</p>}
                  <h2>{r.title ? <TermText text={r.title} hits={entry.hits[r.id]?.title} glossary={glossary} /> : t("(ohne Titel)")}</h2>
                  <p className="record-meta">{[r.authors, r.journal, r.year].filter(Boolean).join(", ")}</p>
                  {r.abstract ? <p className="abstract"><TermText text={r.abstract} hits={entry.hits[r.id]?.abstract} glossary={glossary} /></p> : <p className="abstract missing">{t("Kein Abstract vorhanden.")}</p>}
                </article>
              ))}
              {entry.fulltexts.length === 0 && <p className="reading-note">{t("Hierzu ist kein Volltext beschafft.")}</p>}
            </div>
          )}
        </section>

        <aside className="screening-criteria form-panel" aria-label={t("Formular")}>
          <h2>{form.name} <small>{t("Version {version}", { version: form.version })}</small></h2>
          <p className="muted small-text">
            {[entry.label, typeLabel(entry.source_types, entry.source_type)].filter(Boolean).join(", ")}
          </p>
          {aiOn && (
            <div className="form-ai">
              <button className="small" onClick={askAi} title={t("Die KI liest den Volltext und schlägt Werte für die Felder vor. Eingetragen wird erst, was du übernimmst.")}>
                <Icon name="spark" size={13} /> {entry.ai.suggestion ? t("Neuen KI-Vorschlag holen") : t("KI-Vorschlag aus dem Volltext")}
              </button>
              {entry.ai.suggestion && <ExtractionLine suggestion={entry.ai.suggestion} onShow={() => setAi({ step: "done", recordId, suggestion: entry.ai.suggestion! })} />}
            </div>
          )}
          {mode === "verify" && <p className="reading-note">{t("Die Werte hier hat jemand anderes eingetragen. Prüfe sie am Volltext, lege Korrekturen als gültigen Wert fest und schließe die Prüfung ab.")}</p>}
          {mode === "resolve" && (
            <p className="reading-note">
              {t("Hier haben andere schon Werte eingetragen. Du siehst die gültigen Werte und kannst Abweichungen klären.")}{" "}
              <button className="link" onClick={() => setOwn(true)}>{t("Selbst eintragen")}</button>
            </p>
          )}
          {entry.completed && mode === "extract" && missing.length > 0 && <p className="reading-note">{t("Nachzutragen: {fields}", { fields: missing.join(", ") })}</p>}
          {blocks.map((block) => {
            if (block.kind === "section") {
              group = block.name;
              return renderSection(block);
            }
            const field = block.field;
            const heading = field.group !== group ? field.group : "";
            group = field.group;
            return (
              <React.Fragment key={field.key}>
                {heading && <h3 className="form-group-title">{heading}</h3>}
                {renderField(field, 0, compared?.cells.find((c) => c.field === field.key), null)}
              </React.Fragment>
            );
          })}
          {mode !== "read" && mode !== "resolve" && (
            <div className="form-actions">
              {mode === "extract" && (
                <p className="muted small-text form-saved">
                  {savedAt && <><Icon name="check" size={11} /> {t("Gespeichert um {time}.", { time: formatTime(savedAt) })} </>}
                  <More as="span" className="" more={t("Du kannst jederzeit aufhören, mit „Weiter“ zur nächsten Quelle gehen und später zurückkommen. „Fertig melden“ sagt nur, dass die Quelle vollständig ist; danach lässt sich weiter ändern.")}>
                    {t("Jedes Feld wird gespeichert, sobald du es verlässt.")}
                  </More>
                </p>
              )}
              {mode === "extract" && missing.length > 0 && <p className="muted small-text">{t("Es fehlen: {fields}", { fields: missing.join(", ") })}</p>}
              {entry.completed && <p className="muted small-text"><Icon name="check" size={11} /> {entry.completed.verify ? t("Prüfung abgeschlossen. Änderungen werden weiter gespeichert.") : t("Fertig gemeldet. Änderungen werden weiter gespeichert.")}</p>}
              <button className="primary" disabled={mode === "extract" && missing.length > 0} onClick={complete}>
                {entry.next_open
                  ? (mode === "verify" ? t("Prüfung abschließen und weiter") : entry.completed ? t("Erneut fertig melden und weiter") : t("Fertig melden und weiter"))
                  : (mode === "verify" ? t("Prüfung abschließen") : entry.completed ? t("Erneut fertig melden") : t("Fertig melden"))}
              </button>
            </div>
          )}
          {mode === "read" && <Empty icon="lock" title={stage.closed ? t("Die Stufe ist geschlossen") : t("Nur Ansicht")} />}
        </aside>
      </div>
    </div>
  );
}
