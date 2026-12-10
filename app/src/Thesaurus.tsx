// Begriffsverzeichnis: Thesaurus und Glossar eines Reviews. Der Tab „Begriffe“, die Hervorhebung mit
// Definition in Titel und Abstract und die Eingabe der Schlagwörter in den Kriterien.

import React, { useCallback, useEffect, useMemo, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";

import { api, Concept, Hit, ReviewDetail, TermSource, ThesaurusView } from "./api";
import { formatDate, t, tn } from "./i18n";
import { ThesauriDialog } from "./Thesauri";
import { Empty, Group, Icon, Pill, Popover } from "./ui";

type Run = (action: () => Promise<string | void>, done?: string) => Promise<void>;

/** Begriffe nach ID, für die Definition zu einem Treffer. */
export type Glossary = Map<string, Concept>;

/**
 * Vergleichsform eines Wortes wie im Kern (`label_key`): ohne Akzente, Groß- und Kleinschreibung und
 * Satzzeichen, ein `*` am Ende bleibt. Nur für Hinweise in der Oberfläche; gesucht wird im Kern.
 */
export function labelKey(label: string): string {
  const trimmed = label.trim();
  const words = trimmed
    .normalize("NFKD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .replace(/ß/g, "ss")
    .split(/[^\p{L}\p{N}]+/u)
    .filter(Boolean);
  return words.join(" ") + (trimmed.endsWith("*") && words.length > 0 ? "*" : "");
}

/** Das Verzeichnis eines Reviews, einmal je Seite geladen. */
export function useThesaurus(reviewId: string) {
  const [view, setView] = useState<ThesaurusView | null>(null);
  useEffect(() => {
    let stale = false;
    api.thesaurus(reviewId).then((found) => !stale && setView(found)).catch(() => undefined);
    return () => {
      stale = true;
    };
  }, [reviewId]);
  const glossary: Glossary = useMemo(() => new Map((view?.concepts ?? []).map((c) => [c.id, c])), [view]);
  return { view, setView, glossary };
}

const VOCABULARY: Record<string, string> = { mesh: "MeSH", agrovoc: "AGROVOC", gemet: "GEMET" };

export function sourceLabel(source: TermSource): string {
  const name = VOCABULARY[source.vocabulary] ?? source.vocabulary;
  return [name, source.id, source.edition && `(${source.edition})`].filter(Boolean).join(" ");
}

const HIT_LABEL: Record<Hit["kind"], string> = {
  include: t("Schlagwort für Einschluss"),
  exclude: t("Schlagwort für Ausschluss"),
  neutral: t("Begriff aus dem Verzeichnis"),
};
const HIT_TONE: Record<Hit["kind"], string> = { include: "green", exclude: "red", neutral: "gray" };
const HIT_CLASS: Record<Hit["kind"], string> = { include: "inc", exclude: "exc", neutral: "neutral" };

/** Was das Glossar zu einem Begriff weiß. */
function TermCard({ word, kind, concept, glossary }: { word: string; kind: Hit["kind"]; concept?: Concept; glossary: Glossary }) {
  const broader = (concept?.broader ?? []).map((id) => glossary.get(id)?.name).filter(Boolean);
  return (
    <div className="term-card">
      <div className="term-card-head">
        <strong>{concept?.name ?? word}</strong>
        <Pill tone={HIT_TONE[kind]}>{HIT_LABEL[kind]}</Pill>
      </div>
      {!concept && <p className="term-muted">{t("Schlagwort ohne Eintrag im Begriffsverzeichnis.")}</p>}
      {concept && (concept.definition ? <p>{concept.definition}</p> : <p className="term-muted">{t("Keine Definition hinterlegt.")}</p>)}
      {concept && concept.synonyms.length > 0 && <p className="term-meta">{t("Auch: {list}", { list: concept.synonyms.join(", ") })}</p>}
      {broader.length > 0 && <p className="term-meta">{t("Unter: {list}", { list: broader.join(", ") })}</p>}
      {concept?.source && <p className="term-meta">{t("Quelle: {source}", { source: sourceLabel(concept.source) })}</p>}
    </div>
  );
}

/**
 * Text mit hervorgehobenen Treffern aus dem Kern. Überfahren oder Fokus zeigt die Definition, ein Klick
 * (oder Enter) hält sie offen.
 */
export function TermText({ text, hits, glossary }: { text: string; hits?: Hit[] | null; glossary: Glossary }) {
  const [open, setOpen] = useState<{ hit: Hit; at: { x: number; y: number }; pinned: boolean } | null>(null);
  if (!hits || hits.length === 0) return <>{text}</>;
  const show = (element: HTMLElement, hit: Hit, pinned: boolean) => {
    const box = element.getBoundingClientRect();
    setOpen({ hit, at: { x: box.left, y: box.bottom + 6 }, pinned });
  };
  const leave = () => setOpen((o) => (o?.pinned ? o : null));
  const parts: React.ReactNode[] = [];
  let pos = 0;
  hits.forEach((hit, index) => {
    if (hit.start < pos || hit.end > text.length) return;
    if (hit.start > pos) parts.push(text.slice(pos, hit.start));
    parts.push(
      <mark
        key={index}
        className={`term ${HIT_CLASS[hit.kind]}`}
        tabIndex={0}
        onMouseEnter={(e) => !open?.pinned && show(e.currentTarget, hit, false)}
        onMouseLeave={leave}
        onFocus={(e) => !open?.pinned && show(e.currentTarget, hit, false)}
        onBlur={leave}
        onClick={(e) => show(e.currentTarget, hit, true)}
        onKeyDown={(e) => {
          if (e.key !== "Enter" && e.key !== " ") return;
          e.preventDefault();
          e.stopPropagation();
          show(e.currentTarget, hit, true);
        }}
      >
        {text.slice(hit.start, hit.end)}
      </mark>,
    );
    pos = hit.end;
  });
  if (pos < text.length) parts.push(text.slice(pos));
  return (
    <>
      {parts}
      {open && (
        <Popover at={open.at} label={t("Begriff")} onClose={() => setOpen(null)}>
          <TermCard
            word={text.slice(open.hit.start, open.hit.end)}
            kind={open.hit.kind}
            concept={open.hit.term ? glossary.get(open.hit.term) : undefined}
            glossary={glossary}
          />
        </Popover>
      )}
    </>
  );
}

/** Die Definition zu einem Treffer an einer Stelle im Fenster, etwa im Volltext. */
export function TermPopover({ word, kind, term, at, glossary, onClose }: {
  word: string;
  kind: Hit["kind"];
  term: string | null;
  at: { x: number; y: number };
  glossary: Glossary;
  onClose: () => void;
}) {
  return (
    <Popover at={at} label={t("Begriff")} onClose={onClose}>
      <TermCard word={word} kind={kind} concept={term ? glossary.get(term) : undefined} glossary={glossary} />
    </Popover>
  );
}

/** Wie der Volltext die Begriffe findet: Treffer je Seitentext, das Glossar und ob hervorgehoben wird. */
export interface PdfTerms {
  find: (text: string) => Promise<Hit[]>;
  glossary: Glossary;
  on: boolean;
}

/** Begriffe für den Volltext einer Stufe; ohne Stufe gelten die aktuellen Kriterien. */
export function usePdfTerms(reviewId: string, stageId: string | null, glossary: Glossary, on: boolean): PdfTerms {
  const find = useCallback(
    (text: string) => api.findTerms(reviewId, stageId, [text], true).then((found) => found[0] ?? []),
    [reviewId, stageId],
  );
  return useMemo(() => ({ find, glossary, on }), [find, glossary, on]);
}

/** Schlagwörter als Chips. Enter oder Semikolon trennt; Kommas gehören zum Wort (MeSH: „Pain, Postoperative“). */
export function KeywordInput({ id, kind, value, onChange, concepts, taken = [] }: {
  id: string;
  kind: "include" | "exclude";
  value: string[];
  onChange: (value: string[]) => void;
  concepts: Concept[];
  /** Die Schlagwörter der anderen Seite: Was dort steht, kann hier nicht stehen (der Kern prüft dasselbe). */
  taken?: string[];
}) {
  const [draft, setDraft] = useState("");
  const [refused, setRefused] = useState("");
  // Jede Bezeichnung (Name, Synonym) zeigt auf ihren Begriff; ein Wort ohne Begriff steht für sich.
  const conceptOf = useMemo(() => {
    const map = new Map<string, string>();
    for (const c of concepts) for (const label of [c.name, ...c.synonyms]) map.set(labelKey(label), c.id);
    return map;
  }, [concepts]);
  const meaning = (word: string) => conceptOf.get(labelKey(word)) ?? `word:${labelKey(word)}`;
  const own = new Set(value.map(meaning));
  const other = new Set(taken.map(meaning));
  const add = (raw: string) => {
    const next = [...value];
    const seen = new Set(own);
    let blocked = "";
    for (const word of raw.split(/[;\n]/).map((w) => w.trim()).filter(Boolean)) {
      const m = meaning(word);
      if (other.has(m)) blocked = word;
      else if (!seen.has(m)) {
        seen.add(m);
        next.push(word);
      }
    }
    setRefused(blocked);
    onChange(next);
    setDraft("");
  };
  return (
    <div className="keyword-input">
      {value.map((word, index) => {
        const linked = conceptOf.has(labelKey(word));
        return (
          <span
            key={word}
            className={`chip kw-${kind}`}
            title={linked ? t("verweist auf einen Begriff im Verzeichnis") : t("ohne Eintrag im Verzeichnis, wird als Wort gesucht")}
          >
            {linked && <Icon name="book" size={11} />} {word}
            <button type="button" className="plain" onClick={() => onChange(value.filter((_, j) => j !== index))} aria-label={t("{word} entfernen", { word })}>
              <Icon name="x" size={10} />
            </button>
          </span>
        );
      })}
      <input
        id={id}
        list={`${id}-terms`}
        value={draft}
        placeholder={t("Wort oder Begriff, Enter fügt hinzu")}
        onChange={(e) => {
          setRefused("");
          if (e.target.value.includes(";")) add(e.target.value);
          else setDraft(e.target.value);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            add(draft);
          } else if (e.key === "Backspace" && !draft && value.length > 0) {
            onChange(value.slice(0, -1));
          }
        }}
        onBlur={() => draft.trim() && add(draft)}
      />
      <datalist id={`${id}-terms`}>
        {concepts.filter((c) => !own.has(c.id) && !other.has(c.id)).map((c) => <option key={c.id} value={c.name} />)}
      </datalist>
      {refused && (
        <p className="keyword-refused" role="alert">
          {kind === "include"
            ? t("„{word}“ steht schon bei den Schlagwörtern für Ausschluss.", { word: refused })
            : t("„{word}“ steht schon bei den Schlagwörtern für Einschluss.", { word: refused })}
        </p>
      )}
    </div>
  );
}

// ---------------------------------------------------------------- Tab „Begriffe“

/** Alle Begriffe unter einem Begriff, damit er nicht unter sich selbst landet. */
function below(id: string, glossary: Glossary): Set<string> {
  const out = new Set<string>();
  const stack = [id];
  while (stack.length > 0) {
    const next = stack.pop() as string;
    if (out.has(next)) continue;
    out.add(next);
    stack.push(...(glossary.get(next)?.narrower ?? []));
  }
  return out;
}

function TreeNode({ concept, glossary, selected, onSelect, depth, path }: {
  concept: Concept;
  glossary: Glossary;
  selected: string | null;
  onSelect: (id: string) => void;
  depth: number;
  path: string[];
}) {
  const [open, setOpen] = useState(depth < 1);
  const children = concept.narrower.map((id) => glossary.get(id)).filter((c): c is Concept => !!c && !path.includes(c.id));
  return (
    <li>
      <div className={`tree-row${selected === concept.id ? " on" : ""}`} style={{ paddingLeft: 8 + depth * 16 }}>
        {children.length > 0 ? (
          <button className="plain tree-toggle" onClick={() => setOpen(!open)} aria-label={open ? t("Zuklappen") : t("Aufklappen")} aria-expanded={open}>
            {open ? "▾" : "▸"}
          </button>
        ) : (
          <span className="tree-toggle" />
        )}
        <button className="plain tree-label" onClick={() => onSelect(concept.id)}>
          {concept.name}
          {concept.source && <small>, {VOCABULARY[concept.source.vocabulary] ?? concept.source.vocabulary}</small>}
        </button>
      </div>
      {open && children.length > 0 && (
        <ul>
          {children.map((c) => (
            <TreeNode key={c.id} concept={c} glossary={glossary} selected={selected} onSelect={onSelect} depth={depth + 1} path={[...path, c.id]} />
          ))}
        </ul>
      )}
    </li>
  );
}

interface Draft {
  id?: string;
  name: string;
  synonyms: string;
  broader: string[];
  definition: string;
}

function ConceptEditor({ draft, concept, glossary, canEdit, onSave, onRemove, onChild }: {
  draft: Draft;
  concept?: Concept;
  glossary: Glossary;
  canEdit: boolean;
  onSave: (draft: Draft) => void;
  onRemove: () => void;
  onChild: () => void;
}) {
  const [value, setValue] = useState(draft);
  const blocked = useMemo(() => (value.id ? below(value.id, glossary) : new Set<string>()), [value.id, glossary]);
  const options = [...glossary.values()].filter((c) => !blocked.has(c.id) && !value.broader.includes(c.id)).sort((a, b) => a.name.localeCompare(b.name));
  if (!canEdit && concept) {
    return (
      <Group title={concept.name}>
        <div className="stack-field">
          <TermCard word={concept.name} kind="neutral" concept={concept} glossary={glossary} />
        </div>
      </Group>
    );
  }
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        onSave(value);
      }}
    >
      <Group
        title={value.id ? t("Begriff bearbeiten") : t("Neuer Begriff")}
        footer={concept?.source ? t("Übernommen aus {source}. Änderungen gelten nur in diesem Review.", { source: sourceLabel(concept.source) }) : undefined}
      >
        <div className="stack-field">
          <label htmlFor="term-name">{t("Name")}</label>
          <input id="term-name" value={value.name} onChange={(e) => setValue({ ...value, name: e.target.value })} required autoFocus={!value.id} />
        </div>
        <div className="stack-field">
          <label htmlFor="term-synonyms">
            {t("Synonyme")} <small>{t("je Zeile eines: Schreibvarianten, Übersetzungen, Abkürzungen; * am Ende kürzt ab")}</small>
          </label>
          <textarea id="term-synonyms" rows={4} value={value.synonyms} onChange={(e) => setValue({ ...value, synonyms: e.target.value })} />
        </div>
        <div className="stack-field">
          <label htmlFor="term-broader">{t("Oberbegriffe")} <small>{t("ein Schlagwort zum Oberbegriff hebt auch diesen Begriff hervor")}</small></label>
          <div className="keyword-input">
            {value.broader.map((id) => (
              <span className="chip" key={id}>
                {glossary.get(id)?.name ?? id}
                <button type="button" className="plain" onClick={() => setValue({ ...value, broader: value.broader.filter((b) => b !== id) })} aria-label={t("{word} entfernen", { word: glossary.get(id)?.name ?? id })}>
                  <Icon name="x" size={10} />
                </button>
              </span>
            ))}
            <select id="term-broader" value="" onChange={(e) => e.target.value && setValue({ ...value, broader: [...value.broader, e.target.value] })}>
              <option value="">{t("Oberbegriff hinzufügen …")}</option>
              {options.map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}
            </select>
          </div>
        </div>
        <div className="stack-field">
          <label htmlFor="term-definition">{t("Definition")} <small>{t("wie das Team den Begriff in diesem Review versteht; erscheint beim Screening")}</small></label>
          <textarea id="term-definition" rows={4} value={value.definition} onChange={(e) => setValue({ ...value, definition: e.target.value })} />
        </div>
      </Group>
      <div className="sheet-actions">
        {value.id && <button type="button" className="danger" onClick={onRemove}>{t("Entfernen")}</button>}
        {value.id && <button type="button" onClick={onChild}><Icon name="plus" size={14} /> {t("Unterbegriff anlegen")}</button>}
        <button className="primary" type="submit">{t("Speichern")}</button>
      </div>
    </form>
  );
}

const EMPTY: Draft = { name: "", synonyms: "", broader: [], definition: "" };

function draftOf(concept: Concept): Draft {
  return { id: concept.id, name: concept.name, synonyms: concept.synonyms.join("\n"), broader: concept.broader, definition: concept.definition };
}

export function ThesaurusTab({ review, run }: { review: ReviewDetail; run: Run }) {
  const { view, setView, glossary } = useThesaurus(review.id);
  // Gewählter Begriff, ein neuer (mit Oberbegriff) oder nichts.
  const [selected, setSelected] = useState<{ id: string } | { parent: string | null } | null>(null);
  const [filter, setFilter] = useState("");
  const [vocab, setVocab] = useState(false);
  if (!view) return null;
  const canEdit = view.can_edit;
  const concept = selected && "id" in selected ? glossary.get(selected.id) : undefined;
  const wanted = labelKey(filter).replace(/\*$/, "");
  const matches = wanted ? view.concepts.filter((c) => [c.name, ...c.synonyms].some((l) => labelKey(l).includes(wanted))) : [];
  const roots = view.concepts.filter((c) => c.broader.length === 0);

  const save = (draft: Draft) =>
    run(async () => {
      const synonyms = draft.synonyms.split("\n").map((s) => s.trim()).filter(Boolean);
      const changed = await api.changeThesaurus(review.id, { terms: [{ id: draft.id, name: draft.name, synonyms, broader: draft.broader, definition: draft.definition }] });
      setView(changed);
      const saved = changed.concepts.find((c) => labelKey(c.name) === labelKey(draft.name));
      if (saved) setSelected({ id: saved.id });
    }, t("Begriff gespeichert."));
  const remove = async (target: Concept) => {
    const ok = await ask(t("„{name}“ aus dem Verzeichnis entfernen? Unterbegriffe bleiben und stehen dann ohne diesen Oberbegriff.", { name: target.name }), {
      title: t("Begriff entfernen?"), kind: "warning", okLabel: t("Entfernen"), cancelLabel: t("Abbrechen"),
    });
    if (!ok) return;
    await run(async () => {
      setView(await api.changeThesaurus(review.id, { removed: [target.id] }));
      setSelected(null);
    }, t("Begriff entfernt."));
  };

  return (
    <>
      {vocab && <ThesauriDialog reviewId={review.id} onClose={() => setVocab(false)} onAdopted={setView} />}
      <Group
        title={t("Schlagwörter der Kriterien")}
        footer={t("Nennt ein Schlagwort einen Begriff beim Namen oder Synonym, werden auch dessen Synonyme und Unterbegriffe hervorgehoben.")}
        more={t("Die Schlagwörter stehen bei den Kriterien; Begriffe, die keines erreicht, erscheinen neutral mit ihrer Definition.")}
      >
        {view.keywords.length === 0 ? (
          <p className="stack-field term-muted">{t("Die aktuellen Kriterien nennen keine Schlagwörter.")}</p>
        ) : (
          <div className="chips keyword-links">
            {view.keywords.map((k) => (
              <span className={`chip kw-${k.kind}`} key={`${k.kind}-${k.keyword}`}>
                {k.keyword}, {k.terms.length > 0 ? tn("{n} Begriff", "{n} Begriffe", k.n_terms) : t("ohne Eintrag")}
              </span>
            ))}
          </div>
        )}
      </Group>
      <div className="thesaurus">
        <Group
          title={tn("{n} Begriff", "{n} Begriffe", view.concepts.length)}
          action={canEdit && (
            <span className="vocab-actions">
              <button onClick={() => setVocab(true)}><Icon name="book" size={14} /> {t("Aus Thesaurus")}</button>
              <button onClick={() => setSelected({ parent: null })}><Icon name="plus" size={14} /> {t("Begriff")}</button>
            </span>
          )}
          footer={view.changed_at ? t("Zuletzt geändert am {date}", { date: formatDate(view.changed_at) }) : undefined}
        >
          <div className="stack-field">
            <input type="search" value={filter} onChange={(e) => setFilter(e.target.value)} placeholder={t("Begriff oder Synonym suchen")} aria-label={t("Begriff oder Synonym suchen")} />
          </div>
          {view.concepts.length === 0 && (
            <Empty icon="book" title={t("Noch keine Begriffe")}>
              {canEdit ? t("Lege Begriffe mit Synonymen, Unterbegriffen und einer Definition an.") : t("Die Leitung hat noch keine Begriffe angelegt.")}
            </Empty>
          )}
          {wanted ? (
            <ul className="tree">
              {matches.map((c) => (
                <li key={c.id}>
                  <div className={`tree-row${concept?.id === c.id ? " on" : ""}`}>
                    <button className="plain tree-label" onClick={() => setSelected({ id: c.id })}>{c.name}</button>
                  </div>
                </li>
              ))}
              {matches.length === 0 && <li className="term-muted stack-field">{t("Kein Begriff gefunden.")}</li>}
            </ul>
          ) : (
            <ul className="tree">
              {roots.map((c) => (
                <TreeNode key={c.id} concept={c} glossary={glossary} selected={concept?.id ?? null} onSelect={(id) => setSelected({ id })} depth={0} path={[c.id]} />
              ))}
            </ul>
          )}
        </Group>
        <div>
          {selected === null && <Empty icon="book" title={t("Begriff wählen")}>{t("Links einen Begriff wählen, um Synonyme, Oberbegriffe und Definition zu sehen.")}</Empty>}
          {concept && (
            <ConceptEditor
              key={`${concept.id}-${concept.changed_at}`}
              draft={draftOf(concept)}
              concept={concept}
              glossary={glossary}
              canEdit={canEdit}
              onSave={save}
              onRemove={() => remove(concept)}
              onChild={() => setSelected({ parent: concept.id })}
            />
          )}
          {selected && "parent" in selected && canEdit && (
            <ConceptEditor
              key={`new-${selected.parent ?? ""}`}
              draft={{ ...EMPTY, broader: selected.parent ? [selected.parent] : [] }}
              glossary={glossary}
              canEdit
              onSave={save}
              onRemove={() => undefined}
              onChild={() => undefined}
            />
          )}
        </div>
      </div>
    </>
  );
}
