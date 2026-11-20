// Konsens-Regeln: Vorgaben für das ganze Projekt, Abweichungen je Station, und je Regel, ob eine
// Runde beim Öffnen davon abweichen darf. Gespeichert wird eine neue Version der Vorlage im Log.
import React, { useEffect, useState } from "react";
import { api, canManage, CONFLICT_LABEL, errorText, ReviewDetail, Rule, RuleOverrides, Rules, RulesView, RULE_LABEL } from "./api";
import { t } from "./i18n";
import { Banner, Group } from "./ui";

type Key = keyof Rules;
const KEYS: Key[] = ["decision_rule", "min_reviewers", "maybe_as", "conflict_rule", "blind"];

const HEAD: Record<Key, string> = {
  decision_rule: t("Auswahlregel"),
  min_reviewers: t("Stimmen je Eintrag"),
  maybe_as: t("„Maybe“ zählt als"),
  conflict_rule: t("Klärung"),
  blind: t("Verblindet"),
};

/** Text eines Regelwerts für die Anzeige. */
function shown(key: Key, value: unknown): string {
  switch (key) {
    case "decision_rule": return RULE_LABEL[value as string] ?? String(value);
    case "conflict_rule": return CONFLICT_LABEL[value as string] ?? String(value);
    case "maybe_as": return value === "include" ? "Include" : value === "exclude" ? "Exclude" : t("eigene Kategorie");
    case "blind": return value ? t("ja") : t("nein");
    default: return String(value);
  }
}

/** Eingabe für einen Regelwert. */
function ValueInput({ field, value, form, onChange }: { field: Key; value: unknown; form: boolean; onChange: (v: unknown) => void }) {
  switch (field) {
    case "min_reviewers":
      return <input className="narrow-input" type="number" min={1} value={value as number} onChange={(e) => onChange(Number(e.target.value))} />;
    case "blind":
      return (
        <select value={value ? "yes" : "no"} onChange={(e) => onChange(e.target.value === "yes")}>
          <option value="yes">{t("ja")}</option>
          <option value="no">{t("nein")}</option>
        </select>
      );
    case "maybe_as":
      return (
        <select value={(value as string | null) ?? ""} onChange={(e) => onChange(e.target.value || null)}>
          <option value="">{t("eigene Kategorie")}</option>
          <option value="include">Include</option>
          <option value="exclude">Exclude</option>
        </select>
      );
    default: {
      const labels = field === "decision_rule" ? RULE_LABEL : CONFLICT_LABEL;
      return (
        <select value={value as string} onChange={(e) => onChange(e.target.value)}>
          {Object.entries(labels).filter(([v]) => !(form && v === "liberal")).map(([v, label]) => <option key={v} value={v}>{label}</option>)}
        </select>
      );
    }
  }
}

/** Zelle einer Regel: Wert, und ob eine Runde davon abweichen darf. Bei Stationen auch „wie Projekt“. */
function RuleCell({ field, rule, inherited, form, onChange }: {
  field: Key;
  rule: Rule<unknown> | undefined;
  inherited?: Rule<unknown>;
  form: boolean;
  onChange: (r: Rule<unknown> | undefined) => void;
}) {
  const own = rule !== undefined;
  const current = rule ?? inherited!;
  return (
    <div className="rule-cell">
      {inherited && (
        <select value={own ? "own" : "project"} onChange={(e) => onChange(e.target.value === "own" ? { ...inherited } : undefined)}>
          <option value="project">{t("wie Projekt: {value}", { value: shown(field, inherited.value) })}</option>
          <option value="own">{t("eigene Regel")}</option>
        </select>
      )}
      {(own || !inherited) && <ValueInput field={field} value={current.value} form={form} onChange={(v) => onChange({ ...current, value: v })} />}
      <label className="rule-editable">
        <input type="checkbox" checked={current.editable} disabled={!own && !!inherited} onChange={(e) => onChange({ ...current, editable: e.target.checked })} />
        {t("in Runden änderbar")}
      </label>
    </div>
  );
}

export function RulesGroup({ review, onSaved }: { review: ReviewDetail; onSaved: (text: string) => void }) {
  const [view, setView] = useState<RulesView | null>(null);
  const [editing, setEditing] = useState(false);
  const [defaults, setDefaults] = useState<Rules | null>(null);
  const [overrides, setOverrides] = useState<Record<string, RuleOverrides>>({});
  const [note, setNote] = useState("");
  const [error, setError] = useState("");
  const manage = canManage(review.role);

  async function load() {
    try {
      const v = await api.rules(review.id);
      setView(v);
      setDefaults(v.defaults);
      setOverrides(Object.fromEntries(v.stations.map((s) => [s.key, s.overrides])));
    } catch (e) {
      setError(errorText(e));
    }
  }
  useEffect(() => {
    load();
  }, [review.id]);

  if (!view || !defaults) return error ? <Banner kind="error">{error}</Banner> : null;

  async function save() {
    setError("");
    try {
      await api.setRules(review.id, defaults!, overrides, note);
      setEditing(false);
      setNote("");
      await load();
      onSaved(t("Regeln gespeichert. Sie gelten für neue Runden; geöffnete Stufen behalten ihre Regeln."));
    } catch (e) {
      setError(errorText(e));
    }
  }

  const setStation = (key: string, field: Key, rule: Rule<unknown> | undefined) => {
    const next = { ...overrides[key] } as Record<string, Rule<unknown> | undefined>;
    if (rule === undefined) delete next[field];
    else next[field] = rule;
    setOverrides({ ...overrides, [key]: next as RuleOverrides });
  };

  return (
    <Group
      title={t("Konsens-Regeln")}
      footer={t("Die Regeln des Projekts gelten für jede Station, die keine eigene hat. „In Runden änderbar“ heißt: Wer eine Runde öffnet, darf davon abweichen. Eine Änderung ist eine neue Version des Ablaufs mit Begründung und erscheint bei den Abweichungen vom Protokoll; geöffnete Stufen behalten ihre Regeln.")}
    >
      {error && <Banner kind="error">{error}</Banner>}
      <div className="rules-table-wrap">
        <table className="rules-table">
          <thead>
            <tr>
              <th />
              {KEYS.map((k) => <th key={k}>{HEAD[k]}</th>)}
            </tr>
          </thead>
          <tbody>
            <tr>
              <th>{t("Projekt")}</th>
              {KEYS.map((k) => (
                <td key={k}>
                  {editing
                    ? <RuleCell field={k} rule={defaults[k] as Rule<unknown>} form={false} onChange={(r) => setDefaults({ ...defaults, [k]: r })} />
                    : <span>{shown(k, defaults[k].value)}{defaults[k].editable && <small className="muted"> · {t("änderbar")}</small>}</span>}
                </td>
              ))}
            </tr>
            {view.stations.map((s) => (
              <tr key={s.key}>
                <th>{s.label}</th>
                {KEYS.map((k) => {
                  const own = overrides[s.key]?.[k] as Rule<unknown> | undefined;
                  return (
                    <td key={k}>
                      {editing
                        ? <RuleCell field={k} rule={own} inherited={defaults[k] as Rule<unknown>} form={s.kind === "form"} onChange={(r) => setStation(s.key, k, r)} />
                        : own
                          ? <span><strong>{shown(k, own.value)}</strong>{own.editable && <small className="muted"> · {t("änderbar")}</small>}</span>
                          : <span className="muted">{t("wie Projekt")}</span>}
                    </td>
                  );
                })}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {manage && !editing && (
        <div className="inline-actions">
          <button onClick={() => setEditing(true)}>{t("Regeln bearbeiten")}</button>
        </div>
      )}
      {editing && (
        <div className="inline-form">
          <input value={note} onChange={(e) => setNote(e.target.value)} placeholder={view.published ? t("Begründung der Änderung, erscheint im Bericht") : t("Begründung (optional)")} />
          <button onClick={() => { setEditing(false); load(); }}>{t("Abbrechen")}</button>
          <button className="primary" onClick={save} disabled={view.published && note.trim() === ""}>{t("Speichern")}</button>
        </div>
      )}
    </Group>
  );
}
