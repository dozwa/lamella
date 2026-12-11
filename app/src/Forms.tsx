// Formular: Felder für das Extrahieren ansehen, bearbeiten, veröffentlichen und bestätigen.
// Versionen, Begründungen und die Regel „ein Feld behält seinen Typ“ prüft der Kern.

import { ask } from "@tauri-apps/plugin-dialog";
import React, { useEffect, useState } from "react";

import { api, canManage, errorText, FIELD_TYPE_LABEL, FieldType, Form, FormField, FormStarter, FormsView, ReviewDetail } from "./api";
import { distribute } from "./SharedFolder";
import { formatDate, t, tn } from "./i18n";
import { Banner, Empty, Group, Icon, Pill, Row, Why } from "./ui";

type Run = (action: () => Promise<string | void>, done?: string) => Promise<void>;

/** Feld im Editor. `fixed` heißt: schon veröffentlicht, Schlüssel und Typ bleiben. */
interface Draft extends FormField {
  fixed: boolean;
  optionsText: string;
}

const latest = (form: Form) => form.versions[form.versions.length - 1];
const PURPOSE_LABEL: Record<string, string> = { charting: t("Extraktion"), appraisal: t("Bewertung") };
const JUDGEMENT_LABEL: Record<string, string> = { domain: t("Urteil einer Domäne"), overall: t("Gesamturteil") };
const hasOptions = (type: FieldType) => type === "choice" || type === "multi_choice";

/** Schlüssel aus dem Namen: Kleinbuchstaben, Ziffern, Unterstriche. */
function keyFrom(label: string, taken: string[]): string {
  const base =
    label
      .toLowerCase()
      .replace(/ä/g, "ae").replace(/ö/g, "oe").replace(/ü/g, "ue").replace(/ß/g, "ss")
      .replace(/[^a-z0-9]+/g, "_")
      .replace(/^_+|_+$/g, "")
      .slice(0, 36) || "feld";
  let key = base;
  for (let n = 2; taken.includes(key); n++) key = `${base}_${n}`;
  return key;
}

const toDraft = (field: FormField, fixed: boolean): Draft => ({ ...field, fixed, optionsText: (field.options ?? []).join("\n") });

function FormEditor({ name: startName, fields: startFields, form, purpose, overlapOffered, onCancel, onSave }: {
  /** Die Überschneidungsmatrix gehört zu Umbrella Reviews (und zur freien Vorlage). */
  overlapOffered: boolean;
  name: string;
  fields: Draft[];
  form: Form | null;
  purpose: string;
  onCancel: () => void;
  onSave: (data: Record<string, unknown>) => void;
}) {
  const [name, setName] = useState(startName);
  const [fields, setFields] = useState<Draft[]>(startFields);
  const [note, setNote] = useState("");

  const change = (index: number, patch: Partial<Draft>) => setFields(fields.map((f, i) => (i === index ? { ...f, ...patch } : f)));
  const move = (index: number, by: number) => {
    const next = [...fields];
    const [field] = next.splice(index, 1);
    next.splice(index + by, 0, field);
    setFields(next);
  };
  const add = () => {
    const last = fields[fields.length - 1];
    setFields([...fields, { key: "", label: "", description: "", type: "text", required: false, group: last?.group ?? "", repeat: last?.repeat ?? false, analysis: "", fixed: false, optionsText: "" }]);
  };
  // Wiederholbar ist immer ein ganzer Abschnitt; das erste Feld ist die Bezeichnung des Eintrags.
  const setRepeat = (group: string, repeat: boolean) =>
    setFields(fields.map((f) => (f.group.trim() === group.trim() ? { ...f, repeat } : f)));
  const firstOf = (i: number) => fields.findIndex((f) => f.group.trim() === fields[i].group.trim()) === i;
  const wasRepeat = (group: string) => fields.some((f) => f.fixed && f.group.trim() === group.trim());

  function submit(event: React.FormEvent) {
    event.preventDefault();
    const taken = fields.filter((f) => f.fixed).map((f) => f.key);
    const out = fields.map((f) => {
      const key = f.fixed ? f.key : keyFrom(f.label, taken);
      taken.push(key);
      const options = hasOptions(f.type) ? f.optionsText.split("\n").map((o) => o.trim()).filter(Boolean) : [];
      const repeat = Boolean(f.repeat && f.group.trim());
      // Ein Urteil gibt es nur bei einer Auswahl mit genau einem Wert.
      const judgement = f.type === "choice" ? f.judgement ?? "" : "";
      const unrated = judgement ? (f.unrated ?? []).filter((u) => options.includes(u)) : [];
      // Primärstudien markiert nur die Bezeichnung eines wiederholbaren Abschnitts.
      const overlap = Boolean(repeat && f.overlap && firstOf(fields.indexOf(f)));
      return { key, label: f.label, description: f.description, type: f.type, required: f.required, group: f.group, repeat, analysis: f.analysis, options, judgement, unrated, overlap };
    });
    onSave({ form_id: form?.id, purpose, name, fields: out, change_note: note });
  }

  return (
    <form className="sheet form-editor" onSubmit={submit}>
      <h2>{form ? t("Formular bearbeiten: Version {version}", { version: latest(form).version + 1 }) : t("Neues Formular")}</h2>
      <Group>
        <Row>
          <label htmlFor="form-name">{t("Name")}</label>
          <input id="form-name" value={name} onChange={(e) => setName(e.target.value)} required />
        </Row>
      </Group>
      {/* Vorhandene Abschnitte zur Auswahl: Ein Tippfehler legte sonst still einen neuen an. */}
      <datalist id="form-sections">
        {[...new Set(fields.map((f) => f.group.trim()).filter(Boolean))].map((g) => <option key={g} value={g} />)}
      </datalist>
      {fields.map((f, i) => (
        <fieldset className="field-draft" key={i}>
          <legend>{t("Feld {n}", { n: i + 1 })}{f.fixed && <small>, {t("Schlüssel {key}", { key: f.key })}</small>}</legend>
          <div className="field-draft-grid">
            <label>
              {t("Name")}
              <input value={f.label} onChange={(e) => change(i, { label: e.target.value })} required />
            </label>
            <label>
              {t("Typ")}
              <select value={f.type} onChange={(e) => change(i, { type: e.target.value as FieldType })} disabled={f.fixed} title={f.fixed ? t("Ein veröffentlichtes Feld behält seinen Typ") : undefined}>
                {Object.entries(FIELD_TYPE_LABEL).map(([value, label]) => <option key={value} value={value}>{label}</option>)}
              </select>
            </label>
            <label>
              {t("Abschnitt")}
              <input value={f.group} onChange={(e) => change(i, { group: e.target.value })} placeholder={t("z. B. Methodik")} list="form-sections" />
            </label>
            <label className="check">
              <input type="checkbox" checked={f.required} onChange={(e) => change(i, { required: e.target.checked })} /> {t("Pflichtfeld")}
            </label>
            {f.group.trim() !== "" && firstOf(i) && (
              <label className="check wide" title={t("Je Quelle mehrere Einträge, etwa je Arm, Zeitpunkt oder Endpunkt. Abgeglichen wird über die Bezeichnung im ersten Feld.")}>
                <input
                  type="checkbox"
                  checked={Boolean(f.repeat)}
                  disabled={wasRepeat(f.group)}
                  onChange={(e) => setRepeat(f.group, e.target.checked)}
                />
                <span>
                  {t("Abschnitt „{group}“ wiederholbar", { group: f.group.trim() })}
                  {f.repeat && <small className="check-note">{t("Dieses Feld ist die Bezeichnung des Eintrags: Text und Pflicht.")}</small>}
                </span>
              </label>
            )}
            {f.repeat && firstOf(i) && (overlapOffered || f.overlap) && (
              <label className="check wide" title={t("Für Umbrella Reviews: Aus den Bezeichnungen entstehen Zitationsmatrix und CCA im Bericht. Höchstens ein Abschnitt je Formular.")}>
                <input
                  type="checkbox"
                  checked={Boolean(f.overlap)}
                  onChange={(e) => setFields(fields.map((g, j) => ({ ...g, overlap: j === i ? e.target.checked : e.target.checked ? false : g.overlap })))}
                />{" "}
                {t("Die Einträge sind Primärstudien (Überschneidungsmatrix)")}
              </label>
            )}
            <label className="wide">
              {t("Hinweis zum Ausfüllen")}
              <textarea rows={2} value={f.description} onChange={(e) => change(i, { description: e.target.value })} />
            </label>
            <label className="wide">
              {t("Auswertung")}
              <input value={f.analysis} onChange={(e) => change(i, { analysis: e.target.value })} placeholder={t("z. B. Häufigkeit je Kategorie")} />
            </label>
            {hasOptions(f.type) && (
              <label className="wide">
                {f.judgement ? t("Stufen, einer je Zeile, von geringem zu hohem Risiko") : t("Auswahlwerte, einer je Zeile")}
                <textarea rows={4} value={f.optionsText} onChange={(e) => change(i, { optionsText: e.target.value })} required />
              </label>
            )}
            {purpose === "appraisal" && f.type === "choice" && (
              <label>
                {t("Urteil")}
                <select value={f.judgement ?? ""} onChange={(e) => change(i, { judgement: e.target.value as FormField["judgement"] })}>
                  <option value="">{t("kein Urteil")}</option>
                  <option value="domain">{JUDGEMENT_LABEL.domain}</option>
                  <option value="overall">{JUDGEMENT_LABEL.overall}</option>
                </select>
              </label>
            )}
            {f.judgement && f.type === "choice" && (
              <div className="unrated" role="group" aria-label={t("Werte ohne Einstufung")}>
                <span className="muted small-text">{t("Werte ohne Einstufung (grau in der Ampel):")}</span>
                {f.optionsText.split("\n").map((o) => o.trim()).filter(Boolean).map((o) => (
                  <label key={o} className="check">
                    <input
                      type="checkbox"
                      checked={(f.unrated ?? []).includes(o)}
                      onChange={(e) => change(i, { unrated: e.target.checked ? [...(f.unrated ?? []), o] : (f.unrated ?? []).filter((u) => u !== o) })}
                    />{" "}
                    {o}
                  </label>
                ))}
              </div>
            )}
          </div>
          <div className="field-draft-actions">
            <button type="button" className="ghost" disabled={i === 0} onClick={() => move(i, -1)}>{t("Nach oben")}</button>
            <button type="button" className="ghost" disabled={i === fields.length - 1} onClick={() => move(i, 1)}>{t("Nach unten")}</button>
            <button type="button" className="ghost" onClick={() => setFields(fields.filter((_, j) => j !== i))}><Icon name="x" size={12} /> {t("Entfernen")}</button>
          </div>
        </fieldset>
      ))}
      <button type="button" onClick={add}><Icon name="plus" size={14} /> {t("Feld hinzufügen")}</button>
      {form && (
        <Group>
          <Row>
            <label htmlFor="form-note">
              {t("Was hat sich geändert?")}
              {form.confirmed && <small>{t("Pflicht, weil das Formular bestätigt ist. Die Begründung steht im Log.")}</small>}
            </label>
            <input id="form-note" value={note} onChange={(e) => setNote(e.target.value)} required={form.confirmed} />
          </Row>
        </Group>
      )}
      <p className="hint">
        {t("Entfernte Felder verschwinden aus Tabelle und Eingabe; ihre Werte bleiben im Log. Neue Pflichtfelder sind bei fertigen Quellen nachzutragen.")}
      </p>
      <div className="sheet-actions">
        <button type="button" onClick={onCancel}>{t("Abbrechen")}</button>
        <Why when={fields.length === 0}>{t("Das Formular hat noch kein Feld.")}</Why>
        <button className="primary" type="submit" disabled={fields.length === 0}>{t("Veröffentlichen")}</button>
      </div>
    </form>
  );
}

function FormCard({ form, manage, onEdit, onConfirm }: { form: Form; manage: boolean; onEdit: () => void; onConfirm: () => void }) {
  const current = latest(form);
  const [history, setHistory] = useState(false);
  return (
    <Group
      title={t("{name}, Version {version}, {purpose}", { name: current.name, version: current.version, purpose: PURPOSE_LABEL[form.purpose] ?? form.purpose })}
      action={
        manage && (
          <span className="inline-actions">
            {!current.confirmed && <button onClick={onConfirm}><Icon name="check" size={14} /> {t("Bestätigen")}</button>}
            <button onClick={onEdit}>{t("Bearbeiten")}</button>
          </span>
        )
      }
      footer={
        current.confirmed
          ? t("Diese Version ist bestätigt. Jede weitere Änderung braucht eine Begründung.")
          : form.confirmed
            ? t("Geändert nach der Bestätigung. Die Begründung steht in den Versionen.")
            : t("Noch nicht bestätigt. Die Leitung bestätigt das Formular nach dem Pilot.")
      }
    >
      <table className="table">
        <thead><tr><th>{t("Feld")}</th><th>{t("Typ")}</th><th>{t("Abschnitt")}</th><th>{t("Auswertung")}</th></tr></thead>
        <tbody>
          {current.fields.map((f) => (
            <tr key={f.key}>
              <td>
                {f.label} {f.required && <Pill tone="blue">{t("Pflicht")}</Pill>}
                {f.judgement && <> <Pill tone="violet">{JUDGEMENT_LABEL[f.judgement]}</Pill></>}
                {f.description && <div className="muted small-text">{f.description}</div>}
                {f.options && f.options.length > 0 && <div className="muted small-text">{f.options.join(", ")}</div>}
              </td>
              <td>{FIELD_TYPE_LABEL[f.type] ?? f.type}</td>
              <td>{f.group}{f.repeat && <> <Pill tone="gray">{t("wiederholbar")}</Pill></>}{f.overlap && <> <Pill tone="blue">{t("Primärstudien")}</Pill></>}</td>
              <td>{f.analysis}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {form.versions.length > 1 && (
        <Row>
          <button className="link" onClick={() => setHistory(!history)}>{history ? t("Versionen ausblenden") : t("{n} Versionen anzeigen", { n: form.versions.length })}</button>
        </Row>
      )}
      {history && form.versions.map((v) => (
        <Row key={v.version}>
          <span>
            {tn("Version {version}, {date}, {n} Feld", "Version {version}, {date}, {n} Felder", v.fields.length, { version: v.version, date: formatDate(v.published_at.slice(0, 10)) })}
            {v.confirmed && <> <Pill tone="green">{t("bestätigt")}</Pill></>}
            {v.after_confirmation && <> <Pill tone="yellow">{t("nach der Bestätigung")}</Pill></>}
          </span>
          <span className="muted">{v.change_note}</span>
        </Row>
      ))}
    </Group>
  );
}

/** Ein Startformular oder mitgeliefertes Instrument zum Übernehmen, mit Quelle des Originals. */
function StarterRow({ starter, onUse }: { starter: FormStarter; onUse: () => void }) {
  return (
    <Row>
      <span>
        <strong>{starter.name}</strong> <Pill tone="gray">{PURPOSE_LABEL[starter.purpose] ?? starter.purpose}</Pill>
        {starter.source && <div className="muted small-text">{starter.source}</div>}
        {starter.url && (
          <div className="small-text">
            <button className="link" onClick={() => api.openUrl(starter.url!).catch(() => undefined)}>{t("Original öffnen")} ↗</button>
          </div>
        )}
      </span>
      <button className="small" onClick={onUse}>{t("Übernehmen")}</button>
    </Row>
  );
}

export function FormsTab({ review, run }: { review: ReviewDetail; run: Run }) {
  const manage = canManage(review.role);
  const [view, setView] = useState<FormsView | null>(null);
  const [error, setError] = useState("");
  const [editing, setEditing] = useState<{ form: Form | null; name: string; fields: Draft[]; purpose: string } | null>(null);

  const load = () => api.forms(review.id).then(setView).catch((e) => setError(errorText(e)));
  useEffect(() => {
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [review]);

  if (!view) return error ? <Banner kind="error">{error}</Banner> : null;
  const appraisal = review.workflow.stations.some((s) => s.form === "appraisal");
  // Ohne Formular-Station (etwa im freien Ablauf) könnte niemand mit einem Formular arbeiten.
  if (view.forms.length === 0 && !review.workflow.stations.some((s) => s.kind === "form")) {
    return (
      <Empty icon="list" title={t("Dieser Ablauf hat keine Formular-Station")}>
        <p>{t("Formulare für Extraktion und Bewertung gehören zu Stationen der Vorlage. Der freie Ablauf kennt nur das Screening; wer extrahieren will, legt ein Review mit einer anderen Vorlage an, etwa „State-of-the-Art-Review“ oder „JBI Scoping Review“.")}</p>
      </Empty>
    );
  }
  const start = (s: FormStarter) => setEditing({ form: null, name: s.name, purpose: s.purpose, fields: s.fields.map((f) => toDraft(f, false)) });

  if (editing) {
    return (
      <FormEditor
        {...editing}
        overlapOffered={["umbrella_review", "free"].includes(review.workflow.template_key)}
        onCancel={() => setEditing(null)}
        onSave={(data) =>
          run(async () => {
            await api.publishForm(review.id, data);
            setEditing(null);
            return distribute(review.id, t("Formular veröffentlicht."), review.members.length);
          })
        }
      />
    );
  }

  return (
    <>
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      {view.forms.length === 0 && (
        <Empty icon="list" title={t("Noch kein Formular: {term}", { term: view.term })}>
          <p>
            {manage
              ? t("Das Formular legt fest, was aus jeder Quelle festgehalten wird. Im Pilot stimmt ihr es ab; danach bestätigt die Leitung es.")
              : t("Das Formular legt fest, was aus jeder Quelle festgehalten wird. Die Leitung veröffentlicht es.")}
          </p>
          {manage && (
            <div className="inline-actions center">
              {view.starters.filter((s) => !s.key).map((s) => (
                <button key={s.purpose} className="primary" onClick={() => start(s)}>
                  {t("Mit dem Formular der Vorlage beginnen")}
                </button>
              ))}
              <button onClick={() => setEditing({ form: null, name: t("{term}-Formular", { term: view.term }), purpose: "charting", fields: [] })}>{t("Leeres Formular")}</button>
            </div>
          )}
        </Empty>
      )}
      {manage && view.forms.length > 0 && (view.starters.length > 0 || appraisal) && (
        <Group title={t("Weiteres Formular")} footer={t("Mitgelieferte Instrumente sind nur Gerüste: Domänen und Stufen. Signalfragen und Entscheidungsregeln stehen im Original.")}>
          {view.starters.map((s) => <StarterRow key={s.key ?? s.purpose} starter={s} onUse={() => start(s)} />)}
          {appraisal && (
            <Row>
              <span>{t("Leeres Bewertungsformular")}</span>
              <button className="small" onClick={() => setEditing({ form: null, name: t("Bewertung"), purpose: "appraisal", fields: [] })}>{t("Anlegen")}</button>
            </Row>
          )}
        </Group>
      )}
      {view.forms.map((form) => (
        <FormCard
          key={form.id}
          form={form}
          manage={manage}
          onEdit={() => {
            const current = latest(form);
            setEditing({ form, name: current.name, purpose: form.purpose, fields: current.fields.map((f) => toDraft(f, true)) });
          }}
          onConfirm={async () => {
            // Ohne erprobende Stichprobe ist die Bestätigung eine Abweichung vom üblichen Weg; der
            // Methodentext nennt sie als Einschränkung. Das soll vorher klar sein.
            const piloted = review.stages.some((s) => s.form_id === form.id && (s.scope === "sample" || s.scope === "list"));
            if (!piloted && !(await ask(t("Für dieses Formular gab es noch keinen Pilot an einer Stichprobe. Nach der Bestätigung beginnt die Extraktion; der Methodentext nennt den fehlenden Pilot als Einschränkung. Trotzdem bestätigen?"), {
              title: t("Formular ohne Pilot bestätigen?"), kind: "warning", okLabel: t("Bestätigen"), cancelLabel: t("Abbrechen"),
            }))) return;
            await run(() => api.confirmForm(review.id, form.id), t("Formular bestätigt."));
          }}
        />
      ))}
    </>
  );
}
