// Mögliche Dubletten: Paare, die der exakte Abgleich beim Import nicht erkennt, nebeneinander zur Entscheidung.
// Darunter die Vermerke über Dubletten, die schon vor dem Import in einer anderen Anwendung entfernt wurden.

import React, { useEffect, useState } from "react";
import { ask } from "@tauri-apps/plugin-dialog";

import { api, canManage, DuplicateList, DuplicatePair, errorText, ExternalDuplicates, PairDecision, RecordItem, ReviewDetail } from "./api";
import { formatNumber, t, tn } from "./i18n";
import { Banner, Group, Icon, Pill, Row } from "./ui";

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

  useEffect(() => {
    api.duplicates(review.id).then(setList).catch((e) => setError(errorText(e)));
  }, [review]);

  if (error) return <Banner kind="error">{error}</Banner>;
  if (!list) return null;
  const external = review.n_records > 0 || list.external.length > 0 ? <External review={review} entries={list.external} run={run} /> : null;
  if (list.total === 0 && list.n_exact + list.n_resolved + list.n_distinct === 0) return external;

  const resolve = async (pairs: PairDecision[], done: string) => {
    setCooling(true);
    await run(async () => void (await api.resolveDuplicates(review.id, pairs)), done);
    setTimeout(() => setCooling(false), 700);
  };
  async function confirmSame() {
    const shown = same.slice(0, 5).map((p) => `• ${p.a.title}`).join("\n");
    const more = same.length > 5 ? "\n" + t("… und {n} weitere", { n: same.length - 5 }) : "";
    const ok = await ask(t("{n} Paare mit gleichem Titel werden als Dubletten entschieden; je Paar bleibt der vorgeschlagene Eintrag.", { n: same.length }) + "\n\n" + shown + more, {
      title: t("Alle bestätigen?"), kind: "warning", okLabel: t("Bestätigen"), cancelLabel: t("Abbrechen"),
    });
    if (ok) await resolve(same.map((p) => duplicate(p, p.keep)), t("{n} Paare als Dubletten entschieden.", { n: same.length }));
  }
  const duplicate = (p: DuplicatePair, keep: string): PairDecision => ({ a: p.a.id, b: p.b.id, decision: "duplicate", keep });
  const distinct = (p: DuplicatePair): PairDecision => ({ a: p.a.id, b: p.b.id, decision: "distinct" });
  const same = list.pairs.filter((p) => p.similarity === 100);

  const counts = [
    t("{n} beim Import erkannt", { n: list.n_exact }),
    t("{n} als Dublette entschieden", { n: list.n_resolved }),
    t("{n} als verschieden entschieden", { n: list.n_distinct }),
  ].join(", ");

  return (
    <>
    <Group
      title={list.total > 0 ? t("Mögliche Dubletten ({n})", { n: list.total }) : t("Dubletten")}
      footer={
        list.total > 0
          ? t("{counts}. Vorgeschlagen werden Paare mit gleichem oder sehr ähnlichem Titel. Wer als Dublette entschieden ist, fehlt in neuen Stufen; offene Stufen ändern sich nicht.", { counts })
          : t("{counts}. Keine offenen Paare.", { counts })
      }
      action={manage && same.length > 1 && (
        <button className="small" disabled={cooling} onClick={confirmSame}>
          {t("Alle {n} mit gleichem Titel bestätigen", { n: same.length })}
        </button>
      )}
    >
      {list.pairs.map((p) => {
        // Der vorgeschlagene Eintrag steht immer links.
        const flip = p.keep === p.b.id;
        const [left, right] = flip ? [p.b, p.a] : [p.a, p.b];
        const [leftSource, rightSource] = flip ? [p.b_source, p.a_source] : [p.a_source, p.b_source];
        return (
          <div className="dup-pair" key={`${p.a.id}-${p.b.id}`}>
            <div className="dup-head">
              <Pill tone={p.similarity === 100 ? "green" : "yellow"}>{p.similarity === 100 ? t("gleicher Titel") : t("Titel zu {percent} % gleich", { percent: p.similarity })}</Pill>
            </div>
            <div className="dup-sides">
              <Side record={left} source={leftSource} other={right} kept />
              <Side record={right} source={rightSource} other={left} kept={false} />
            </div>
            {manage && (
              <div className="dup-actions">
                <button className="small primary" disabled={cooling} onClick={() => resolve([duplicate(p, left.id)], t("Als Dublette entschieden."))}><Icon name="check" size={13} /> {t("Vorschlag übernehmen")}</button>
                <button className="small" disabled={cooling} onClick={() => resolve([duplicate(p, right.id)], t("Als Dublette entschieden."))}>{t("Dublette, rechten behalten")}</button>
                <button className="small" disabled={cooling} onClick={() => resolve([distinct(p)], t("Als verschieden entschieden."))}><Icon name="x" size={13} /> {t("Keine Dublette")}</button>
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
