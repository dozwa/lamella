// Teilmengen einer Stufe: Die Leitung teilt die Einträge auf und gibt jedem Teil Personen; was die
// Leitung nicht vergeben hat, übernehmen Reviewer selbst. Regeln, Rechte und Grenzen sitzen im Kern.

import React, { useCallback, useEffect, useRef, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";

import { api, errorText, Subset, SubsetRule, Subsets } from "./api";
import { formatDate, formatNumber, t, tn } from "./i18n";
import { Banner, Group, Icon, Pill, Why } from "./ui";

export const SUBSET_RULES: [SubsetRule, string][] = [
  ["random", t("zufällig")],
  ["title", t("nach Titel")],
  ["author", t("nach Autorin oder Autor")],
  ["year", t("nach Jahr")],
  ["position", t("in der Reihenfolge der Stufe")],
];

function ruleText(view: Subsets): string {
  const label = SUBSET_RULES.find(([rule]) => rule === view.rule)?.[1] ?? view.rule ?? "";
  return view.rule === "random" ? t("{rule}, Seed {seed}", { rule: label, seed: view.seed ?? "" }) : label;
}

/**
 * Bereich „Teilmengen“ einer Stufe. `units` ist der Begriff der Vorlage, z. B. „Einträge“ oder „Quellen“.
 * Ändert sich `stamp` (der Stand der Seite, etwa nach dem Schließen), lädt der Bereich neu; `onView` meldet
 * der Seite den geladenen Stand.
 */
export function SubsetsGroup({ reviewId, stageId, units, verified, onChange, onView, stamp }: {
  reviewId: string;
  stageId: string;
  units: string;
  /** Bei „eine Stimme, zweite Person prüft“ verteilen Teilmengen nur die erste Stimme. */
  verified?: boolean;
  onChange?: () => void;
  onView?: (view: Subsets) => void;
  stamp?: unknown;
}) {
  const [view, setView] = useState<Subsets | null>(null);
  const [error, setError] = useState("");
  const [editing, setEditing] = useState(false);
  const [rule, setRule] = useState<SubsetRule>("random");
  const [count, setCount] = useState("2");
  const [seed, setSeed] = useState("");
  // Wer beim Verteilen reihum mitmacht; ohne Auswahl alle mit der Rolle Reviewer.
  const [picked, setPicked] = useState<string[] | null>(null);
  // Teil, dessen Personen die Leitung gerade wählt.
  const [open, setOpen] = useState<number | null>(null);

  const report = useRef(onView);
  report.current = onView;
  const show = useCallback((loaded: Subsets) => {
    setView(loaded);
    report.current?.(loaded);
  }, []);

  useEffect(() => {
    api.subsets(reviewId, stageId).then(show).catch((e) => setError(errorText(e)));
  }, [reviewId, stageId, stamp, show]);

  const run = useCallback(async (action: () => Promise<Subsets>) => {
    setError("");
    try {
      show(await action());
      onChange?.();
      return true;
    } catch (e) {
      setError(errorText(e));
      return false;
    }
  }, [onChange, show]);

  if (!view) return error ? <Banner kind="error">{error}</Banner> : null;
  const split = view.rule !== null;
  const mayEdit = view.can_manage && !view.closed;
  // Ohne Aufteilung sehen nur die, die aufteilen können, diesen Bereich.
  if (!split && !mayEdit) return null;

  const reviewers = view.people.filter((p) => p.role === "reviewer");
  const chosen = picked ?? (reviewers.length > 0 ? reviewers : view.people).map((p) => p.actor_id);
  const understaffed = view.subsets.filter((s) => s.members.length < view.capacity).length;
  // Übernehmen zwei Personen offline denselben freien Teil, hat er nach dem Zusammenführen zu viele.
  const overstaffed = view.subsets.filter((s) => s.members.length > view.capacity).length;

  async function define() {
    const n = Number(count);
    if (!Number.isInteger(n) || n < 2) {
      setError(t("Die Zahl der Teilmengen ist eine ganze Zahl ab 2."));
      return;
    }
    if (split) {
      const ok = await ask(t("Die neue Aufteilung ersetzt die bisherige samt allen Zuweisungen. Abgegebene Stimmen und Werte bleiben."), {
        title: t("Neu aufteilen?"), kind: "warning", okLabel: t("Neu aufteilen"), cancelLabel: t("Abbrechen"),
      });
      if (!ok) return;
    }
    const wanted = seed.trim() === "" ? null : Number(seed);
    if (wanted !== null && (!Number.isInteger(wanted) || wanted < 0)) {
      setError(t("Der Seed ist eine ganze Zahl ab 0."));
      return;
    }
    if (await run(() => api.subsetsDefine(reviewId, stageId, rule, n, rule === "random" ? wanted : null))) setEditing(false);
  }

  async function remove() {
    const ok = await ask(t("Danach wird wieder allen alles vorgelegt. Abgegebene Stimmen und Werte bleiben."), {
      title: t("Aufteilung aufheben?"), kind: "warning", okLabel: t("Aufheben"), cancelLabel: t("Abbrechen"),
    });
    if (ok) await run(() => api.subsetsDefine(reviewId, stageId, "position", 0, null));
  }

  function toggle(subset: Subset, actor: string) {
    const now = subset.members.map((m) => m.actor_id);
    const next = now.includes(actor) ? now.filter((id) => id !== actor) : [...now, actor];
    return run(() => api.subsetsAssign(reviewId, stageId, [{ subset: subset.number, actors: next }]));
  }

  const form = (
    <div className="subset-form">
      <label>
        {t("Regel")}
        <select value={rule} onChange={(e) => setRule(e.target.value as SubsetRule)}>
          {SUBSET_RULES.map(([value, label]) => <option key={value} value={value}>{label}</option>)}
        </select>
      </label>
      <label>
        {t("Teilmengen")}
        <input type="number" min={2} max={Math.min(100, view.n_records)} value={count} onChange={(e) => setCount(e.target.value)} />
      </label>
      {rule === "random" && (
        <label>
          {t("Seed")}
          <input type="number" min={0} value={seed} onChange={(e) => setSeed(e.target.value)} placeholder={t("wird gezogen")} />
        </label>
      )}
      <button className="primary" onClick={define}>{split ? t("Neu aufteilen") : t("Aufteilen")}</button>
      {split && <button onClick={() => setEditing(false)}>{t("Abbrechen")}</button>}
    </div>
  );

  // Gleich große Teile trennen auch mitten in einem Jahrgang oder Anfangsbuchstaben; dann teilen sich zwei
  // benachbarte Teilmengen die Grenze, was ohne Satz dazu wie ein Fehler aussieht.
  const shared = view.subsets.some((s, i) => i > 0 && s.first !== "" && s.first === view.subsets[i - 1].last);
  const footer = split
    ? [
      shared ? t("Weil alle Teilmengen gleich groß sind, kann ein Wert an der Grenze in zwei benachbarten Teilmengen vorkommen.") : "",
      verified
        ? t("Teilmengen verteilen nur die erste Stimme; prüfen kann jede Person, die abstimmt, auch {units} aus anderen Teilmengen.", { units })
        : t("Jede Person bekommt nur die {units} ihrer Teilmengen vorgelegt.", { units }),
      tn("Eine Teilmenge braucht {n} Person.", "Eine Teilmenge braucht {n} Personen.", view.capacity),
      t("Was die Leitung nicht vergeben hat, kann jede Person mit Stimmrecht selbst übernehmen. Regel und Seed stehen im Log und im Methodentext."),
    ].filter(Boolean).join(" ")
    : t("Teilt die {units} der Stufe in gleich große Teilmengen, zufällig oder sortiert. Danach bekommt jede Person nur ihre Teilmengen vorgelegt. Bei der zufälligen Aufteilung ergibt derselbe Seed dieselbe Aufteilung.", { units });

  return (
    <Group
      title={t("Teilmengen")}
      footer={footer}
      action={split && mayEdit && !editing ? (
        <span className="group-actions">
          <button onClick={() => setEditing(true)}>{t("Neu aufteilen")}</button>
          <button onClick={remove}>{t("Aufheben")}</button>
        </span>
      ) : undefined}
    >
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      {(!split || editing) && mayEdit && form}
      {split && (
        <>
          <p className="subset-summary">
            {t("{n} Teilmengen, {rule}. Aufgeteilt von {name} am {date}.", { n: view.subsets.length, rule: ruleText(view), name: view.defined_by, date: formatDate(view.defined_at) })}
            {understaffed > 0 && <> <Pill tone="yellow">{t("{n} unterbesetzt", { n: understaffed })}</Pill></>}
            {overstaffed > 0 && <> <Pill tone="red">{t("{n} überbesetzt", { n: overstaffed })}</Pill></>}
          </p>
          <table className="table subset-table">
            <thead>
              <tr>
                <th>{t("Teilmenge")}</th>
                <th className="num">{units}</th>
                {view.subsets.some((s) => s.first) && <th>{t("Bereich")}</th>}
                <th>{t("Personen")}</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {view.subsets.map((s) => (
                <tr key={s.number} className={s.mine ? "subset-mine" : undefined}>
                  <td>{s.number}{s.mine && <> <Pill tone="green">{t("meine")}</Pill></>}</td>
                  <td className="num">{formatNumber(s.size)}</td>
                  {view.subsets.some((x) => x.first) && <td className="muted">{s.first === s.last ? s.first : `${s.first} – ${s.last}`}</td>}
                  <td>
                    {s.members.length === 0 && <span className="muted">{t("frei")}</span>}
                    {s.members.length > 0 && !s.assigned && <span className="muted small-text">{t("Selbst übernommen von")} </span>}
                    {s.members.map((m) => (
                      <span key={m.actor_id} className="subset-person">
                        {m.name}{m.done !== null && <span className="muted"> {m.done}/{s.size}</span>}
                      </span>
                    ))}
                    {s.members.length > view.capacity && (
                      <span className="muted small-text"> {tn("Braucht {n} Person; zieh überzählige über „Zuweisen“ ab.", "Braucht {n} Personen; zieh überzählige über „Zuweisen“ ab.", view.capacity)}</span>
                    )}
                    {open === s.number && (
                      <div className="filter-chips subset-people" role="group" aria-label={t("Personen der Teilmenge {n}", { n: s.number })}>
                        {view.people.map((p) => {
                          const on = s.members.some((m) => m.actor_id === p.actor_id);
                          return <button key={p.actor_id} className={`chip toggle${on ? " active" : ""}`} aria-pressed={on} onClick={() => toggle(s, p.actor_id)}>{p.name}</button>;
                        })}
                      </div>
                    )}
                  </td>
                  <td className="subset-actions">
                    {mayEdit && <button onClick={() => setOpen(open === s.number ? null : s.number)}>{open === s.number ? t("Fertig") : t("Zuweisen")}</button>}
                    {mayEdit && s.assigned && open === s.number && (
                      <button onClick={() => run(() => api.subsetsAssign(reviewId, stageId, [{ subset: s.number, actors: [] }]))} title={t("Nimmt die Zuweisung zurück; die Teilmenge steht dann zur Selbstwahl.")}>{t("Freigeben")}</button>
                    )}
                    {s.can_claim && <button className="primary" onClick={() => run(() => api.subsetClaim(reviewId, stageId, s.number, true))}>{t("Übernehmen")}</button>}
                    {s.can_release && <button onClick={() => run(() => api.subsetClaim(reviewId, stageId, s.number, false))}>{t("Abgeben")}</button>}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          {mayEdit && (
            <div className="subset-distribute">
              <span className="muted"><Icon name="people" size={13} /> {t("Reihum verteilen an:")}</span>
              <div className="filter-chips" role="group" aria-label={t("Personen")}>
                {view.people.map((p) => {
                  const on = chosen.includes(p.actor_id);
                  return (
                    <button key={p.actor_id} className={`chip toggle${on ? " active" : ""}`} aria-pressed={on} onClick={() => setPicked(on ? chosen.filter((id) => id !== p.actor_id) : [...chosen, p.actor_id])}>
                      {p.name}
                    </button>
                  );
                })}
              </div>
              <Why when={chosen.length === 0}>{t("Wähle zuerst die Personen.")}</Why>
        <button disabled={chosen.length === 0} onClick={() => run(() => api.subsetsDistribute(reviewId, stageId, view.people.filter((p) => chosen.includes(p.actor_id)).map((p) => p.actor_id)))} title={t("Gibt jeder Teilmenge so viele der gewählten Personen, wie sie braucht, der Reihe nach.")}>
                {t("Verteilen")}
              </button>
            </div>
          )}
        </>
      )}
    </Group>
  );
}
