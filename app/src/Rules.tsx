// Konsens-Regeln: Vorgaben für das ganze Projekt, Abweichungen je Station, und je Regel, ob eine
// Runde beim Öffnen davon abweichen darf. Gespeichert wird eine neue Version der Vorlage im Log.
import React, { useEffect, useState } from "react";
import { AgreementGate, AgreementMetric, agreementRequirement, api, canManage, canVote, CONFLICT_LABEL, errorText, Member, METRIC_LABEL, ReviewDetail, Roles, Rule, RuleChanges, RuleOverrides, Rules, RulesView, RULE_LABEL, Stage, VerifyRule } from "./api";
import { distribute } from "./SharedFolder";
import { formatDate, t } from "./i18n";
import { Banner, Group, Modal, Row, Why } from "./ui";

type Key = keyof Rules;
const KEYS: Key[] = ["decision_rule", "min_reviewers", "maybe_as", "conflict_rule", "blind", "verify", "reason_required", "ai_second_vote"];

const HEAD: Record<Key, string> = {
  decision_rule: t("Auswahlregel"),
  min_reviewers: t("Stimmen je Eintrag"),
  maybe_as: t("„Maybe“ zählt als"),
  conflict_rule: t("Klärung"),
  blind: t("Verblindet"),
  verify: t("Prüfmenge"),
  reason_required: t("Hauptgrund Pflicht"),
  ai_second_vote: t("KI löst zweite Stimme aus"),
};

/** Text eines Regelwerts für die Anzeige. */
function shown(key: Key, value: unknown): string {
  switch (key) {
    case "decision_rule": return RULE_LABEL[value as string] ?? String(value);
    case "conflict_rule": return CONFLICT_LABEL[value as string] ?? String(value);
    case "maybe_as": return value === "include" ? "Include" : value === "exclude" ? "Exclude" : t("eigene Kategorie");
    case "blind":
    case "reason_required":
    case "ai_second_vote":
      return value ? t("ja") : t("nein");
    case "verify": {
      const v = value as VerifyRule;
      return v.scope === "sample" ? t("{p} % der Ausschlüsse", { p: v.percent ?? "" }) : t("alle Ausschlüsse");
    }
    default: return String(value);
  }
}

/** Eingabe für einen Regelwert. */
function ValueInput({ field, value, form, onChange }: { field: Key; value: unknown; form: boolean; onChange: (v: unknown) => void }) {
  switch (field) {
    case "min_reviewers":
      return <input className="narrow-input" type="number" min={1} value={value as number} onChange={(e) => onChange(Number(e.target.value))} />;
    case "verify": {
      const v = value as VerifyRule;
      return (
        <span className="inline-actions">
          <select value={v.scope} onChange={(e) => onChange(e.target.value === "sample" ? { scope: "sample", percent: v.percent ?? 20 } : { scope: "all" })}>
            <option value="all">{t("alle Ausschlüsse")}</option>
            <option value="sample">{t("Anteil")}</option>
          </select>
          {v.scope === "sample" && (
            <input className="narrow-input" type="number" min={1} max={100} value={v.percent ?? 20} onChange={(e) => onChange({ scope: "sample", percent: Number(e.target.value) })} aria-label={t("Anteil in Prozent")} />
          )}
        </span>
      );
    }
    case "blind":
    case "reason_required":
    case "ai_second_vote":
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

/** Schwelle der Übereinstimmung im Gate einer Station: Maßzahl, Wert und ob die untere Grenze des
 *  Bootstrap-Intervalls zählt. Prozent in ganzen Prozent, die übrigen Maßzahlen als Dezimalzahl. */
export function AgreementInput({ value, onChange }: { value: AgreementGate; onChange: (g: AgreementGate) => void }) {
  const metric = value.metric ?? "percent";
  const setMetric = (next: AgreementMetric) =>
    onChange(next === "percent"
      ? { check: "agreement_min", percent: value.percent ?? 80, bound: value.bound }
      : { check: "agreement_min", metric: next, min_x100: value.min_x100 ?? 80, bound: value.bound });
  return (
    <div className="rule-cell">
      <select value={metric} onChange={(e) => setMetric(e.target.value as AgreementMetric)} aria-label={t("Maßzahl")}>
        {(Object.keys(METRIC_LABEL) as AgreementMetric[]).map((m) => (
          <option key={m} value={m}>{m === "cohen" || m === "pabak" ? t("{metric} (schwächstes Paar)", { metric: METRIC_LABEL[m] }) : METRIC_LABEL[m]}</option>
        ))}
      </select>
      {metric === "percent"
        ? <input className="narrow-input" type="number" min={1} max={100} value={value.percent ?? 80} onChange={(e) => onChange({ ...value, percent: Number(e.target.value) })} aria-label={t("Schwelle in Prozent")} />
        : <input className="narrow-input" type="number" min={0.01} max={1} step={0.01} value={(value.min_x100 ?? 80) / 100} onChange={(e) => onChange({ ...value, min_x100: Math.round(Number(e.target.value) * 100) })} aria-label={t("Schwelle")} />}
      <label className="rule-editable">
        <input type="checkbox" checked={value.bound === "lower"} onChange={(e) => onChange({ ...value, bound: e.target.checked ? "lower" : null })} />
        {t("untere Grenze des 95-%-Intervalls")}
      </label>
    </div>
  );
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
  const [agreements, setAgreements] = useState<Record<string, AgreementGate>>({});
  const [note, setNote] = useState("");
  const [error, setError] = useState("");
  const manage = canManage(review.role);
  // Allein gibt es nichts abzugleichen; die Tabelle bleibt erreichbar, steht aber nicht im Weg.
  const alone = review.members.filter((m) => canVote(m.role)).length <= 1;
  const [unfolded, setUnfolded] = useState(false);

  async function load() {
    try {
      const v = await api.rules(review.id);
      setView(v);
      setDefaults(v.defaults);
      setOverrides(Object.fromEntries(v.stations.map((s) => [s.key, s.overrides])));
      setAgreements(Object.fromEntries(v.stations.flatMap((s) => (s.agreement ? [[s.key, s.agreement]] : []))));
    } catch (e) {
      setError(errorText(e));
    }
  }
  useEffect(() => {
    load();
  }, [review.id]);

  if (!view || !defaults) return error ? <Banner kind="error">{error}</Banner> : null;
  const gated = view.stations.some((s) => s.agreement);

  async function save() {
    setError("");
    try {
      await api.setRules(review.id, defaults!, overrides, agreements, note);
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
      title={alone ? t("Regeln") : t("Konsens-Regeln")}
      footer={t("Die Regeln des Projekts gelten für jede Station, die keine eigene hat. „In Runden änderbar“ heißt: Wer eine Runde öffnet, darf davon abweichen.")}
        more={t("Eine Änderung ist eine neue Version des Ablaufs mit Begründung und erscheint bei den Abweichungen vom Protokoll; geöffnete Stufen behalten ihre Regeln.")}
    >
      {error && <Banner kind="error">{error}</Banner>}
      {alone && !unfolded && !editing ? (
        <div className="inline-actions">
          <span className="muted">{t("Du stimmst allein ab: Abweichungen, Klärung und Übereinstimmung entfallen. Die Regeln greifen, sobald weitere Mitglieder abstimmen.")}</span>
          <button className="small" onClick={() => setUnfolded(true)}>{t("Regeln zeigen")}</button>
        </div>
      ) : <>
      <div className="rules-table-wrap">
        <table className="rules-table">
          <thead>
            <tr>
              <th />
              {KEYS.map((k) => <th key={k}>{HEAD[k]}</th>)}
              {gated && <th>{t("Gate: Übereinstimmung")}</th>}
            </tr>
          </thead>
          <tbody>
            <tr>
              <th>{t("Projekt")}</th>
              {KEYS.map((k) => (
                <td key={k}>
                  {editing
                    ? <RuleCell field={k} rule={defaults[k] as Rule<unknown>} form={false} onChange={(r) => setDefaults({ ...defaults, [k]: r })} />
                    : <span>{shown(k, defaults[k].value)}{defaults[k].editable && <small className="muted">, {t("änderbar")}</small>}</span>}
                </td>
              ))}
              {gated && <td />}
            </tr>
            {view.stations.map((s) => (
              <tr key={s.key}>
                <th>{s.label}</th>
                {KEYS.map((k) => {
                  const own = overrides[s.key]?.[k] as Rule<unknown> | undefined;
                  const effective = s.effective[k] as Rule<unknown>;
                  // Was die Station selbst festlegt (etwa den Hauptgrund beim Volltext), ist keine Projektregel.
                  const fixed = !own && !effective.editable && JSON.stringify(effective.value) !== JSON.stringify(defaults[k].value);
                  // Prüfmenge und KI-Zweitstimme wirken nur bei „eine Stimme, zweite Person prüft“.
                  const rule = overrides[s.key]?.decision_rule?.value ?? defaults.decision_rule.value;
                  const unused = (k === "verify" || k === "ai_second_vote") && rule !== "single_verified";
                  return (
                    <td key={k}>
                      {fixed
                        ? <span><strong>{shown(k, effective.value)}</strong><small className="muted">, {t("von der Station festgelegt")}</small></span>
                        : unused && !editing
                          ? <span className="muted" title={t("Gilt nur bei „Eine Stimme, zweite Person prüft“.")}>–</span>
                          : editing
                            ? <RuleCell field={k} rule={own} inherited={defaults[k] as Rule<unknown>} form={s.kind === "form"} onChange={(r) => setStation(s.key, k, r)} />
                            : own
                              ? <span><strong>{shown(k, own.value)}</strong>{own.editable && <small className="muted">, {t("änderbar")}</small>}</span>
                              : <span className="muted">{t("wie Projekt")}</span>}
                    </td>
                  );
                })}
                {gated && (
                  <td>
                    {!agreements[s.key]
                      ? <span className="muted">–</span>
                      : editing
                        ? <AgreementInput value={agreements[s.key]} onChange={(g) => setAgreements({ ...agreements, [s.key]: g })} />
                        : <span>{agreementRequirement(agreements[s.key])}</span>}
                  </td>
                )}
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
          <Why when={view.published && note.trim() === ""}>{t("Die Begründung fehlt.")}</Why>
        <button className="primary" onClick={save} disabled={view.published && note.trim() === ""}>{t("Speichern")}</button>
        </div>
      )}
      </>}
    </Group>
  );
}

/** Rollen einer Runde: wer die erste Stimme gibt, wer prüft. Ohne Auswahl bei den Ersten gibt es keine Rollen. */
export function RolesPicker({ members, value, onChange }: { members: Member[]; value: Roles; onChange: (r: Roles) => void }) {
  const writers = members.filter((m) => canVote(m.role));
  const toggle = (list: "first" | "second", id: string) => {
    const has = value[list].includes(id);
    onChange({ ...value, [list]: has ? value[list].filter((x) => x !== id) : [...value[list], id] });
  };
  return (
    <div className="roles-picker">
      {(["first", "second"] as const).map((list) => (
        <div key={list}>
          <strong>{list === "first" ? t("Erste Stimme") : t("Prüft")}</strong>
          {writers.map((m) => (
            <label key={m.actor_id} className="rule-editable">
              <input type="checkbox" checked={value[list].includes(m.actor_id)} onChange={() => toggle(list, m.actor_id)} />
              {m.name}
            </label>
          ))}
        </div>
      ))}
    </div>
  );
}

/** Dialog der Leitung: Regeln einer offenen Runde ändern, mit Begründung. Was die Station fest
 *  vorgibt, lehnt der Kern ab; Verblindung, Umfang und Hauptgrund-Pflicht bleiben. */
export function RuleChangeDialog({ reviewId, stage, members, onClose, onDone }: {
  reviewId: string;
  stage: Stage;
  members: Member[];
  onClose: () => void;
  onDone: (text: string) => void;
}) {
  const [decision, setDecision] = useState(stage.decision_rule);
  const [minReviewers, setMinReviewers] = useState(stage.min_reviewers);
  const [maybeAs, setMaybeAs] = useState(stage.maybe_as ?? "");
  const [conflict, setConflict] = useState(stage.conflict_rule);
  const [verifyScope, setVerifyScope] = useState<string>(stage.verify?.scope ?? "all");
  const [percent, setPercent] = useState(stage.verify?.percent ?? 20);
  const [ai, setAi] = useState(stage.ai_second_vote);
  const [roles, setRoles] = useState<Roles>(stage.roles ?? { first: [], second: [] });
  const [reason, setReason] = useState("");
  const [error, setError] = useState("");
  const single = decision === "single_verified";

  async function save() {
    const changes: RuleChanges = {};
    if (decision !== stage.decision_rule) changes.decision_rule = decision;
    if (minReviewers !== stage.min_reviewers) changes.min_reviewers = minReviewers;
    if ((maybeAs || null) !== (stage.maybe_as ?? null)) changes.maybe_as = maybeAs;
    if (conflict !== stage.conflict_rule) changes.conflict_rule = conflict;
    if (single && (verifyScope !== (stage.verify?.scope ?? "all") || (verifyScope === "sample" && percent !== stage.verify?.percent))) {
      changes.verify = verifyScope === "sample" ? { scope: "sample", percent } : { scope: "all" };
    }
    if (single && ai !== stage.ai_second_vote) changes.ai_second_vote = ai;
    const before = stage.roles ?? { first: [], second: [] };
    if (single && JSON.stringify(roles) !== JSON.stringify(before)) changes.roles = roles;
    setError("");
    try {
      await api.changeStageRules(reviewId, stage.id, changes, reason);
      onDone(await distribute(reviewId, t("Regeln der Runde geändert.")));
    } catch (e) {
      setError(errorText(e));
    }
  }

  return (
    <Modal
      title={t("Regeln der Runde ändern")}
      onClose={onClose}
      footer={
        <>
          <button onClick={onClose}>{t("Abbrechen")}</button>
          <Why when={!reason.trim()}>{t("Die Begründung fehlt.")}</Why>
        <button className="primary" onClick={save} disabled={!reason.trim()}>{t("Ändern")}</button>
        </>
      }
    >
      <p>{t("Die Änderung gilt ab sofort für diese Runde, auch für schon abgegebene Stimmen: Was entschieden ist, rechnet die App nach den neuen Regeln. Sie steht mit Begründung im Log und im Methodentext.")}</p>
      <label className="field">
        <span>{t("Auswahlregel")}</span>
        <select value={decision} onChange={(e) => setDecision(e.target.value)}>
          {Object.entries(RULE_LABEL).map(([v, label]) => <option key={v} value={v}>{label}</option>)}
        </select>
      </label>
      {decision === "unanimous" && (
        <label className="field">
          <span>{t("Stimmen je Eintrag")}</span>
          <input type="number" min={1} value={minReviewers} onChange={(e) => setMinReviewers(Number(e.target.value))} />
        </label>
      )}
      <label className="field">
        <span>{t("„Maybe“ zählt als")}</span>
        <select value={maybeAs} onChange={(e) => setMaybeAs(e.target.value)}>
          <option value="">{t("eigene Kategorie")}</option>
          <option value="include">Include</option>
          <option value="exclude">Exclude</option>
        </select>
      </label>
      <label className="field">
        <span>{t("Klärung")}</span>
        <select value={conflict} onChange={(e) => setConflict(e.target.value)}>
          {Object.entries(CONFLICT_LABEL).map(([v, label]) => <option key={v} value={v}>{label}</option>)}
        </select>
      </label>
      {single && (
        <>
          <label className="field">
            <span>{t("Prüfmenge")}</span>
            <span className="inline-actions">
              <select value={verifyScope} onChange={(e) => setVerifyScope(e.target.value)}>
                <option value="all">{t("alle Ausschlüsse")}</option>
                <option value="sample">{t("Anteil")}</option>
                {stage.verify?.scope === "list" && <option value="list">{t("vorgegebene Liste (bleibt)")}</option>}
              </select>
              {verifyScope === "sample" && <input className="narrow-input" type="number" min={1} max={100} value={percent} onChange={(e) => setPercent(Number(e.target.value))} />}
            </span>
          </label>
          <label className="rule-editable">
            <input type="checkbox" checked={ai} onChange={(e) => setAi(e.target.checked)} />
            {t("KI-Screening löst zweite Stimme aus")}
          </label>
          <div className="field">
            <span>{t("Rollen")}</span>
            <RolesPicker members={members} value={roles} onChange={setRoles} />
          </div>
        </>
      )}
      <label className="field">
        <span>{t("Begründung")}</span>
        <input value={reason} onChange={(e) => setReason(e.target.value)} placeholder={t("Begründung, erscheint im Bericht")} />
      </label>
      {error && <Banner kind="error">{error}</Banner>}
    </Modal>
  );
}

/** Änderungen der Regeln einer Runde, wie sie im Log stehen. */
export function RuleChangesGroup({ stage }: { stage: Stage }) {
  if (!stage.rule_changes?.length) return null;
  const label: Record<string, string> = {
    decision_rule: t("Auswahlregel"), min_reviewers: t("Stimmen je Eintrag"), maybe_as: t("„Maybe“ zählt als"),
    conflict_rule: t("Klärung"), verify: t("Prüfmenge"), ai_second_vote: t("KI löst zweite Stimme aus"), roles: t("Rollen"),
  };
  return (
    <Group title={t("Geänderte Regeln")}>
      {stage.rule_changes.map((c, i) => (
        <Row key={i}>
          <span><strong>{c.fields.map((f) => label[f] ?? f).join(", ")}</strong>, {c.reason}</span>
          <span className="muted">{formatDate(c.at)}</span>
        </Row>
      ))}
    </Group>
  );
}
