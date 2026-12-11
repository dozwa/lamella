// Meta-Aggregation nach JBI im Bericht: Die Leitung fasst abgeglichene Befunde zu Kategorien und
// Kategorien zu synthetisierten Befunden zusammen. Jede Änderung hält den ganzen Stand als ein Ereignis fest.

import React, { useEffect, useState } from "react";
import { api, CredibilityCount, errorText, FindingRow, MetaAggregation, MetaView } from "./api";
import { t, tn } from "./i18n";
import { Banner, Group, Icon, Pill, Why } from "./ui";

const CODE: Record<string, string> = { unequivocal: "U", credible: "C", unsupported: "NS" };

/** Glaubwürdigkeit einer Gruppe kurz: „U 2 · C 1 · NS 0“. */
function credibilityLine(c: CredibilityCount) {
  const parts = [`U ${c.by_level[0]}`, `C ${c.by_level[1]}`, `NS ${c.by_level[2]}`];
  if (c.unrated > 0) parts.push(t("ohne Angabe {n}", { n: c.unrated }));
  return parts.join(" · ");
}

function Finding({ row, children }: { row: FindingRow; children?: React.ReactNode }) {
  const code = CODE[row.credibility];
  return (
    <li className="meta-finding">
      <div>
        <span>{row.finding}</span>
        {code && <Pill tone={code === "NS" ? "red" : "gray"}>{code}</Pill>}
        <div className="muted small-text">
          {row.source}{row.entry ? ` · ${row.entry}` : ""}{row.page !== null ? ` · ${t("S. {page}", { page: row.page })}` : ""}
        </div>
      </div>
      {children}
    </li>
  );
}

export function MetaAggregationGroup({ reviewId, onSave }: { reviewId: string; onSave: () => void }) {
  const [view, setView] = useState<MetaView | null>(null);
  const [error, setError] = useState("");
  const [label, setLabel] = useState("");
  const [statement, setStatement] = useState("");

  useEffect(() => {
    api.metaAggregation(reviewId).then(setView, (e) => setError(errorText(e)));
  }, [reviewId]);

  if (!view) return error ? <Banner kind="error">{error}</Banner> : null;
  const v = view;

  /** Der festgehaltene Stand, wie ihn die Ansicht zeigt; Referenzen ohne Befund bleiben erhalten. */
  function current(): MetaAggregation {
    return {
      categories: v.categories.map((c) => ({ id: c.id, label: c.label, findings: c.findings.map((f) => f.reference) })),
      syntheses: v.syntheses.map((s) => ({ id: s.id, statement: s.statement, categories: s.categories })),
    };
  }

  async function change(edit: (meta: MetaAggregation) => void) {
    const meta = current();
    edit(meta);
    setError("");
    try {
      setView(await api.setMetaAggregation(reviewId, meta));
    } catch (e) {
      setError(errorText(e));
    }
  }

  function place(reference: string, category: string) {
    change((meta) => {
      for (const c of meta.categories) c.findings = c.findings.filter((f) => f !== reference);
      meta.categories.find((c) => c.id === category)?.findings.push(reference);
    });
  }

  const editable = v.editable;
  const supported = v.unassigned.filter((f) => f.credibility !== "unsupported");
  return (
    <Group
      title={t("Meta-Aggregation")}
      footer={t("Ähnliche Befunde bilden eine Kategorie, mehrere Kategorien einen synthetisierten Befund. Nicht gestützte Befunde (NS) gehen nach JBI nicht in die Synthese ein.")}
    >
      <div className="meta-body">
      {error && <Banner kind="error">{error}</Banner>}
      {v.missing.length > 0 && (
        <Banner kind="warning">{tn("{n} zugeordneter Befund ist nicht mehr abgeglichen.", "{n} zugeordnete Befunde sind nicht mehr abgeglichen.", v.missing.length)}</Banner>
      )}

      <h3 className="form-group-title">{t("Synthetisierte Befunde")}</h3>
      {v.syntheses.length === 0 && <p className="muted small-text">{t("Noch keiner.")}</p>}
      {v.syntheses.map((s) => (
        <div className="meta-box" key={s.id}>
          <div className="meta-head">
            <strong>{s.statement}</strong>
            <span className="muted small-text">{tn("{n} Befund", "{n} Befunde", s.n_findings)} · {credibilityLine(s.credibility)}</span>
            {editable && (
              <button type="button" className="link" onClick={() => change((m) => { m.syntheses = m.syntheses.filter((x) => x.id !== s.id); })}>
                <Icon name="x" size={11} /> {t("Entfernen")}
              </button>
            )}
          </div>
          <div className="meta-checks">
            {v.categories.map((c) => (
              <label key={c.id} className="check">
                <input
                  type="checkbox"
                  disabled={!editable}
                  checked={s.categories.includes(c.id)}
                  onChange={(e) => change((m) => {
                    const x = m.syntheses.find((y) => y.id === s.id)!;
                    x.categories = e.target.checked ? [...x.categories, c.id] : x.categories.filter((id) => id !== c.id);
                  })}
                />
                {c.label}
              </label>
            ))}
          </div>
        </div>
      ))}
      {editable && (
        <form
          className="inline-actions meta-form"
          onSubmit={(e) => {
            e.preventDefault();
            const text = statement.trim();
            if (text) change((m) => { m.syntheses.push({ id: crypto.randomUUID(), statement: text, categories: [] }); }).then(() => setStatement(""));
          }}
        >
          <input value={statement} onChange={(e) => setStatement(e.target.value)} placeholder={t("Aussage des synthetisierten Befunds")} aria-label={t("Aussage des synthetisierten Befunds")} />
          <Why when={v.categories.length === 0}>{t("Erst Kategorien bilden.")}</Why>
          <button type="submit" className="small" disabled={v.categories.length === 0 || !statement.trim()}><Icon name="plus" size={12} /> {t("Hinzufügen")}</button>
        </form>
      )}

      <h3 className="form-group-title">{t("Kategorien")}</h3>
      {v.categories.length === 0 && <p className="muted small-text">{t("Noch keine.")}</p>}
      {v.categories.map((c) => (
        <div className="meta-box" key={c.id}>
          <div className="meta-head">
            <strong>{c.label}</strong>
            <span className="muted small-text">{tn("{n} Befund", "{n} Befunde", c.findings.length)} · {credibilityLine(c.credibility)}</span>
            {editable && (
              <button
                type="button"
                className="link"
                onClick={() => change((m) => {
                  m.categories = m.categories.filter((x) => x.id !== c.id);
                  for (const s of m.syntheses) s.categories = s.categories.filter((id) => id !== c.id);
                })}
              >
                <Icon name="x" size={11} /> {t("Auflösen")}
              </button>
            )}
          </div>
          <ul className="meta-findings">
            {c.findings.map((f) => (
              <Finding row={f} key={f.reference}>
                {editable && <button type="button" className="link" onClick={() => place(f.reference, "")}>{t("Herausnehmen")}</button>}
              </Finding>
            ))}
          </ul>
        </div>
      ))}
      {editable && (
        <form
          className="inline-actions meta-form"
          onSubmit={(e) => {
            e.preventDefault();
            const text = label.trim();
            if (text) change((m) => { m.categories.push({ id: crypto.randomUUID(), label: text, findings: [] }); }).then(() => setLabel(""));
          }}
        >
          <input value={label} onChange={(e) => setLabel(e.target.value)} placeholder={t("Bezeichnung der Kategorie")} aria-label={t("Bezeichnung der Kategorie")} />
          <button type="submit" className="small" disabled={!label.trim()}><Icon name="plus" size={12} /> {t("Hinzufügen")}</button>
        </form>
      )}

      <h3 className="form-group-title">
        {t("Ohne Kategorie")} <small className="muted">{tn("{n} Befund", "{n} Befunde", v.unassigned.length)}</small>
      </h3>
      {v.unassigned.length === 0 && <p className="muted small-text">{t("Jeder Befund steht in einer Kategorie.")}</p>}
      <ul className="meta-findings">
        {v.unassigned.map((f) => (
          <Finding row={f} key={f.reference}>
            {editable && v.categories.length > 0 && (
              <select value="" aria-label={t("Kategorie wählen")} onChange={(e) => e.target.value && place(f.reference, e.target.value)}>
                <option value="">{t("Kategorie …")}</option>
                {v.categories.map((c) => <option key={c.id} value={c.id}>{c.label}</option>)}
              </select>
            )}
          </Finding>
        ))}
      </ul>
      {editable && supported.length > 0 && v.categories.length === 0 && (
        <p className="muted small-text">{t("Lege zuerst eine Kategorie an, dann ordne die Befunde ihr zu.")}</p>
      )}

      </div>
      <div className="report-file">
        <div>
          <strong>{t("Meta-Aggregation")}</strong>
          <span className="muted">{t("CSV, je Befund in einer Kategorie eine Zeile mit synthetisiertem Befund, Kategorie und Glaubwürdigkeit")}</span>
        </div>
        <Why when={v.categories.length === 0}>{t("Noch keine Kategorie.")}</Why>
        <button className="small" disabled={v.categories.length === 0} onClick={onSave}><Icon name="csv" size={13} /> {t("Speichern")}</button>
      </div>
    </Group>
  );
}
