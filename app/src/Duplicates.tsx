// Mögliche Dubletten: Paare, die der exakte Abgleich beim Import nicht erkennt, nebeneinander zur Entscheidung.
// Darüber die Regeln, nach denen die App sie vorschlägt (Voreinstellung oder, im Expertenmodus, eigene Schwellen
// und Felder); darunter die Vermerke über Dubletten, die schon vor dem Import woanders entfernt wurden.

import React, { useEffect, useRef, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";

import { api, canManage, DuplicateList, DuplicatePair, DuplicateRules, errorText, ExternalDuplicates, PairDecision, RecordItem, ReviewDetail } from "./api";
import { formatNumber, t, tn } from "./i18n";
import { typing } from "./shortcuts";
import { Banner, Group, Icon, Kbd, Pill, Row, Segmented } from "./ui";

/** Namen der Felder des Abgleichs. */
const FIELD_LABEL: Record<string, string> = {
  title: t("Titel"), year: t("Jahr"), doi: "DOI", pmid: "PMID", authors: t("Autoren"), journal: t("Zeitschrift"),
  volume: t("Band"), issue: t("Heft"), pages: t("erste Seite"), abstract: t("Abstract"), type: t("Art des Eintrags"),
};
/** Felder, die nur gleich oder verschieden sein können. */
const EXACT = new Set(["year", "doi", "pmid", "volume", "issue", "pages"]);
const OPTIONAL_FIELDS = ["authors", "journal", "volume", "issue", "pages", "abstract"];
const PRESET_LABEL: Record<DuplicateRules["preset"], string> = {
  careful: t("Vorsichtig"), standard: t("Standard"), thorough: t("Gründlich"), custom: t("Eigene Werte"),
};

/** Was die Felder zu einem Paar sagen, als kurze Zeile: „Autoren 100 % · Band ≠ · Abstract fehlt“. */
function FieldLine({ pair }: { pair: DuplicatePair }) {
  return (
    <p className="dup-fields">
      {pair.fields.filter((f) => f.field !== "title").map((f) => {
        const label = FIELD_LABEL[f.field] ?? f.field;
        const said = f.field === "type" ? t("verschieden") : f.score === null ? t("fehlt") : EXACT.has(f.field) ? (f.score === 100 ? "=" : "≠") : `${f.score} %`;
        return (
          <span key={f.field} className={f.against ? "against" : f.score === 100 || (f.score !== null && !EXACT.has(f.field) && f.score >= 80) ? "for" : f.score === null ? "missing" : ""}>
            {label} {said}
          </span>
        );
      })}
    </p>
  );
}

/**
 * Eine Schwelle der Regeln. Während des Tippens steht da, was getippt ist; erst beim Verlassen oder mit Enter
 * wird die Zahl ganz gemacht und in die Grenzen gesetzt. Sonst sprang schon die erste Ziffer von „87“ auf das
 * Minimum, und keine Zahl ließ sich eintippen.
 */
function RuleNumber({ id, min, max, disabled, value, onChange }: {
  id: string;
  min: number;
  max: number;
  disabled: boolean;
  value: number;
  onChange: (value: number) => void;
}) {
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  const commit = () => {
    const parsed = Math.trunc(Number(text));
    const next = text.trim() === "" || Number.isNaN(parsed) ? value : Math.max(min, Math.min(max, parsed));
    setText(String(next));
    if (next !== value) onChange(next);
  };
  return (
    <input id={id} className="narrow-input" type="number" min={min} max={max} step={1} disabled={disabled} value={text}
      onChange={(e) => setText(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => e.key === "Enter" && commit()} />
  );
}

/** Die Regeln für Vorschläge: Voreinstellung für alle, Schwellen und Felder im Expertenmodus. Nur die Leitung ändert sie. */
function RulesGroup({ review, list, run }: { review: ReviewDetail; list: DuplicateList; run: Run }) {
  const manage = canManage(review.role);
  const [draft, setDraft] = useState<DuplicateRules>(list.rules);
  const [expert, setExpert] = useState(list.rules.preset === "custom");
  useEffect(() => setDraft(list.rules), [list.rules]);
  const changed = JSON.stringify(draft) !== JSON.stringify(list.rules);
  const choose = (preset: DuplicateRules["preset"]) => {
    const found = list.presets.find((p) => p.preset === preset);
    setDraft(found ?? { ...draft, preset });
    if (preset === "custom") setExpert(true);
  };
  const set = (key: "title_suggest" | "title_safe" | "author_min" | "year_tolerance", value: number) =>
    setDraft({ ...draft, preset: "custom", [key]: value });
  const toggle = (field: string, on: boolean) =>
    setDraft({ ...draft, preset: "custom", fields: on ? [...draft.fields, field] : draft.fields.filter((f) => f !== field) });
  const save = () => run(async () => void (await api.setDuplicateRules(review.id, draft)), t("Regeln übernommen. Die Vorschläge sind neu berechnet."));
  const number = (key: "title_suggest" | "title_safe" | "author_min" | "year_tolerance", label: string, hint: string, min: number, max: number) => (
    <Row>
      <label htmlFor={`dup-${key}`}>{label} <small>{hint}</small></label>
      <RuleNumber id={`dup-${key}`} min={min} max={max} disabled={!manage} value={draft[key]} onChange={(value) => set(key, value)} />
    </Row>
  );

  return (
    <Group
      title={t("Regeln für Vorschläge")}
      footer={list.rules_set ? t("Von der Leitung festgelegt; gilt für alle im Team und steht im Methodentext.") : t("Voreinstellung „Standard“; die Leitung kann sie ändern. Die Regeln stehen im Methodentext.")}
      more={t("Verglichen werden Titel (Jaro-Winkler), Jahr, DOI und PMID, dazu die gewählten Felder. Vorgeschlagen wird ein Paar ab der Schwelle für Vorschläge, wenn ein weiteres Feld dafür spricht. Sicher ist es ab der Schwelle für sicher, wenn auch die Autoren passen, ein weiteres Feld es bestätigt (DOI oder PMID gleich, zwei von Band, Heft und Seite, Abstract oder Zeitschrift) und nichts dagegen spricht: verschiedene DOI, PMID, Band oder erste Seite, ein Erratum oder Kommentar auf nur einer Seite, verschiedene Jahre eines Cochrane-Reviews (meist Versionen). Das Verfahren folgt ASySD (Hair et al. 2023). Schon entschiedene Paare bleiben, wie sie sind.")}
      action={manage && (
        <button className="small" onClick={() => setExpert(!expert)}>{expert ? t("Expertenmodus aus") : t("Expertenmodus")}</button>
      )}
    >
      <Row>
        <label>{t("Einstellung")} <small>{t("Vorsichtig schlägt weniger vor, gründlich mehr.")}</small></label>
        {manage ? (
          <Segmented value={draft.preset} label={t("Einstellung")} onChange={choose}
            options={(["careful", "standard", "thorough", ...(expert ? ["custom" as const] : [])] as DuplicateRules["preset"][]).map((value) => ({ value, label: PRESET_LABEL[value] }))} />
        ) : (
          <span>{PRESET_LABEL[draft.preset]}</span>
        )}
      </Row>
      {expert && (
        <>
          {number("title_suggest", t("Vorschlag ab Titelähnlichkeit (%)"), t("mit einem weiteren passenden Feld"), 50, 100)}
          {number("title_safe", t("Sicher ab Titelähnlichkeit (%)"), t("dazu Autoren und ein bestätigendes Feld"), 50, 100)}
          {number("author_min", t("Autoren passen ab (%)"), t("Anteil gemeinsamer Namen der ersten fünf"), 0, 100)}
          {number("year_tolerance", t("Jahre Abstand höchstens"), t("Online vorab und gedruckt liegen oft ein Jahr auseinander"), 0, 5)}
          <Row>
            <label>{t("Verglichene Felder")} <small>{t("Titel, Jahr, DOI und PMID immer")}</small></label>
            <span className="dup-field-picks">
              {OPTIONAL_FIELDS.map((f) => (
                <label key={f} className="check">
                  <input type="checkbox" disabled={!manage} checked={draft.fields.includes(f)} onChange={(e) => toggle(f, e.target.checked)} /> {FIELD_LABEL[f]}
                </label>
              ))}
            </span>
          </Row>
        </>
      )}
      {manage && changed && (
        <div className="sheet-actions">
          <button onClick={() => setDraft(list.rules)}>{t("Verwerfen")}</button>
          <button className="primary" onClick={save}>{t("Regeln übernehmen")}</button>
        </div>
      )}
    </Group>
  );
}

type Run = (action: () => Promise<string | void>, done?: string) => Promise<void>;

function Side({ record, source, other, kept }: { record: RecordItem; source: string; other: RecordItem; kept: boolean }) {
  // Felder, die sich vom Gegenüber unterscheiden, sind hervorgehoben.
  const differs = (a: string | number | null, b: string | number | null) => (String(a ?? "") !== String(b ?? "") ? "differs" : "");
  return (
    <div className={`dup-side${kept ? " kept" : ""}`}>
      <p className={`dup-title ${differs(record.title, other.title)}`}>{record.title}</p>
      <p className={differs(record.authors, other.authors)}>{record.authors || <span className="muted">{t("ohne Autoren")}</span>}</p>
      <p>
        <span className={differs(record.year, other.year)}>{record.year ?? t("ohne Jahr")}</span>
        {record.journal && <span className={differs(record.journal, other.journal)}>, {record.journal}</span>}
      </p>
      <p className={`dup-ids ${differs(record.doi, other.doi)}`}>{record.doi ? `DOI ${record.doi}` : t("ohne DOI")}</p>
      <p className="muted">
        {source || t("ohne Quelle")}, {record.abstract ? t("mit Abstract") : t("ohne Abstract")}
        {kept && <>, <strong>{t("Vorschlag: bleibt")}</strong></>}
      </p>
    </div>
  );
}

/** Dubletten, die vor dem Import woanders entfernt wurden: Anwendung und Anzahl, von der Leitung eingetragen. */
function External({ review, entries, run }: { review: ReviewDetail; entries: ExternalDuplicates[]; run: Run }) {
  const manage = canManage(review.role);
  // null: kein Formular; "new": neuer Vermerk; sonst der Vermerk, der geändert wird
  const [editing, setEditing] = useState<ExternalDuplicates | "new" | null>(null);
  const [tool, setTool] = useState("");
  const [removed, setRemoved] = useState("");
  const [note, setNote] = useState("");

  function edit(entry: ExternalDuplicates | "new") {
    setEditing(entry);
    setTool(entry === "new" ? "" : entry.tool);
    setRemoved(entry === "new" ? "" : String(entry.removed));
    setNote(entry === "new" ? "" : entry.note);
  }
  async function submit(event: React.FormEvent) {
    event.preventDefault();
    const entry = editing === "new" || editing === null ? null : editing.id;
    await run(async () => {
      await api.setExternalDuplicates(review.id, entry, tool, Number(removed), note);
      setEditing(null);
    }, t("Vermerkt."));
  }
  const drop = (entry: ExternalDuplicates) =>
    run(async () => void (await api.setExternalDuplicates(review.id, entry.id, entry.tool, 0, "")), t("Vermerk entfernt."));

  if (!manage && entries.length === 0) return null;
  return (
    <Group
      title={t("Dubletten aus anderen Anwendungen")}
      footer={t("Für Dubletten, die schon vor dem Import woanders entfernt wurden, etwa in Zotero.")}
        more={t("Die App hat diese Einträge nie gesehen: Der Bericht zählt sie zu den identifizierten und zu den entfernten Einträgen und nennt die Anwendung.")}
      action={manage && editing === null && (
        <button className="small" onClick={() => edit("new")}><Icon name="plus" size={13} /> {t("Eintragen")}</button>
      )}
    >
      {entries.length === 0 && editing === null && <Row><span className="muted">{t("Nichts eingetragen.")}</span></Row>}
      {entries.map((entry) => (
        <Row key={entry.id}>
          <span className="external-entry">
            {entry.tool}
            <small>{[tn("{n} Dublette vor dem Import entfernt", "{n} Dubletten vor dem Import entfernt", entry.removed, { n: formatNumber(entry.removed) }), entry.note].filter(Boolean).join(", ")}</small>
          </span>
          {manage && (
            <span className="group-actions">
              <button className="small" onClick={() => edit(entry)}>{t("Ändern")}</button>
              <button className="small" onClick={() => drop(entry)}>{t("Entfernen")}</button>
            </span>
          )}
        </Row>
      ))}
      {editing !== null && (
        <form className="search-form" onSubmit={submit}>
          <Row>
            <label htmlFor="x-tool">{t("Anwendung")} <small>{t("worin die Dubletten entfernt wurden")}</small></label>
            <input id="x-tool" value={tool} onChange={(e) => setTool(e.target.value)} placeholder={t("z. B. Zotero")} required />
          </Row>
          <Row>
            <label htmlFor="x-removed">{t("Entfernte Dubletten")} <small>{t("Treffer vor dem Entfernen minus Einträge danach")}</small></label>
            <input id="x-removed" className="narrow-input" type="number" min={1} value={removed} onChange={(e) => setRemoved(e.target.value)} required />
          </Row>
          <Row>
            <label htmlFor="x-note">{t("Notiz")} <small>{t("wie abgeglichen wurde")}</small></label>
            <input id="x-note" value={note} onChange={(e) => setNote(e.target.value)} maxLength={1000} />
          </Row>
          <div className="sheet-actions">
            <button type="button" onClick={() => setEditing(null)}>{t("Abbrechen")}</button>
            <button className="primary" type="submit">{t("Vermerken")}</button>
          </div>
        </form>
      )}
    </Group>
  );
}

export function Duplicates({ review, run }: { review: ReviewDetail; run: Run }) {
  const manage = canManage(review.role);
  const [list, setList] = useState<DuplicateList | null>(null);
  const [error, setError] = useState("");
  // Nach einer Entscheidung rückt das nächste Paar an dieselbe Stelle; kurz gesperrte Knöpfe fangen einen
  // zweiten Klick ab, der sonst schon das neue Paar entschiede.
  const [cooling, setCooling] = useState(false);
  // Tasten 1, 2 und 3 entscheiden das oberste Paar wie die drei Knöpfe darunter (#52).
  const pressed = useRef<(key: string) => void>(() => {});

  useEffect(() => {
    api.duplicates(review.id).then(setList).catch((e) => setError(errorText(e)));
  }, [review]);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (typing(event) || event.metaKey || event.ctrlKey || event.altKey || event.repeat) return;
      if (["1", "2", "3"].includes(event.key)) {
        event.preventDefault();
        pressed.current(event.key);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  if (error) return <Banner kind="error">{error}</Banner>;
  if (!list) return null;
  const external = review.n_records > 0 || list.external.length > 0 ? <External review={review} entries={list.external} run={run} /> : null;
  const rulesGroup = review.n_records > 0 ? <RulesGroup review={review} list={list} run={run} /> : null;
  if (list.total === 0 && list.n_exact + list.n_resolved + list.n_distinct === 0) return <>{rulesGroup}{external}</>;

  const resolve = async (pairs: PairDecision[], done: string, bulk = false) => {
    setCooling(true);
    await run(async () => void (await api.resolveDuplicates(review.id, pairs, bulk)), done);
    setTimeout(() => setCooling(false), 700);
  };
  async function confirmSame() {
    const shown = same.slice(0, 5).map((p) => `• ${p.a.title}`).join("\n");
    const more = same.length > 5 ? "\n" + t("… und {n} weitere", { n: same.length - 5 }) : "";
    const ok = await ask(t("{n} sichere Paare werden als Dubletten entschieden; je Paar bleibt der vorgeschlagene Eintrag.", { n: same.length }) + "\n\n" + shown + more, {
      title: t("Alle bestätigen?"), kind: "warning", okLabel: t("Bestätigen"), cancelLabel: t("Abbrechen"),
    });
    if (ok) await resolve(same.map((p) => duplicate(p, p.keep)), t("{n} Paare als Dubletten entschieden.", { n: same.length }), true);
  }
  const duplicate = (p: DuplicatePair, keep: string): PairDecision => ({ a: p.a.id, b: p.b.id, decision: "duplicate", keep });
  const distinct = (p: DuplicatePair): PairDecision => ({ a: p.a.id, b: p.b.id, decision: "distinct" });
  const same = list.pairs.filter((p) => p.level === "safe");
  /** Die drei Entscheidungen zu einem Paar; der vorgeschlagene Eintrag steht immer links. */
  const sides = (p: DuplicatePair) => (p.keep === p.b.id ? [p.b, p.a] : [p.a, p.b]);
  const choices = (p: DuplicatePair): [PairDecision, string][] => [
    [duplicate(p, sides(p)[0].id), t("Als Dublette entschieden.")],
    [duplicate(p, sides(p)[1].id), t("Als Dublette entschieden.")],
    [distinct(p), t("Als verschieden entschieden.")],
  ];
  pressed.current = (key) => {
    const top = list.pairs[0];
    if (!manage || cooling || !top) return;
    const [decision, done] = choices(top)[Number(key) - 1];
    void resolve([decision], done);
  };

  const counts = [
    t("{n} beim Import erkannt", { n: list.n_exact }),
    t("{n} als Dublette entschieden", { n: list.n_resolved }),
    t("{n} als verschieden entschieden", { n: list.n_distinct }),
  ].join(", ");

  return (
    <>
    {rulesGroup}
    <Group
      title={list.total > 0 ? t("Mögliche Dubletten ({n})", { n: list.total }) : t("Dubletten")}
      footer={
        list.total > 0
          ? t("{counts}. Sicher heißt: Titel, Autoren und ein weiteres Feld passen, nichts spricht dagegen. Oben steht, was die Felder am meisten stützen; die Tasten 1, 2 und 3 entscheiden das oberste Paar. Wer als Dublette entschieden ist, fehlt in neuen Stufen; offene Stufen ändern sich nicht.", { counts })
          : t("{counts}. Keine offenen Paare.", { counts })
      }
      action={manage && same.length > 0 && (
        <button className="small" disabled={cooling} onClick={confirmSame}>
          {tn("Das sichere Paar bestätigen", "Alle {n} sicheren Paare bestätigen", same.length, { n: same.length })}
        </button>
      )}
    >
      {list.pairs.map((p, index) => {
        // Der vorgeschlagene Eintrag steht immer links.
        const flip = p.keep === p.b.id;
        const [left, right] = sides(p);
        const [take, keepRight, differ] = choices(p);
        const key = (n: string) => index === 0 && <Kbd>{n}</Kbd>;
        const [leftSource, rightSource] = flip ? [p.b_source, p.a_source] : [p.a_source, p.b_source];
        return (
          <div className="dup-pair" key={`${p.a.id}-${p.b.id}`}>
            <div className="dup-head">
              <Pill tone={p.level === "safe" ? "green" : "yellow"}>{p.level === "safe" ? t("sicher") : t("prüfen")}</Pill>
              <span className="muted">{p.similarity === 100 ? t("gleicher Titel") : t("Titel zu {percent} % gleich", { percent: p.similarity })}</span>
            </div>
            <FieldLine pair={p} />
            <div className="dup-sides">
              <Side record={left} source={leftSource} other={right} kept />
              <Side record={right} source={rightSource} other={left} kept={false} />
            </div>
            {manage && (
              <div className="dup-actions">
                <button className="small primary" disabled={cooling} onClick={() => resolve([take[0]], take[1])}><Icon name="check" size={13} /> {t("Vorschlag übernehmen")} {key("1")}</button>
                <button className="small" disabled={cooling} onClick={() => resolve([keepRight[0]], keepRight[1])}>{t("Dublette, rechten behalten")} {key("2")}</button>
                <button className="small" disabled={cooling} onClick={() => resolve([differ[0]], differ[1])}><Icon name="x" size={13} /> {t("Keine Dublette")} {key("3")}</button>
              </div>
            )}
          </div>
        );
      })}
      {list.total > list.pairs.length && (
        <p className="muted dup-more">{t("Gezeigt sind die ersten {shown} von {total} Paaren; nach dem Entscheiden rücken weitere nach.", { shown: list.pairs.length, total: list.total })}</p>
      )}
    </Group>
    {external}
    </>
  );
}
