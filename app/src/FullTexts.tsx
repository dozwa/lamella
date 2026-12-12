// Volltexte beschaffen: Ordner oder Zotero verknüpfen, Zuordnungen bestätigen, Status je Eintrag.
// Die Dateien bleiben, wo sie sind; im Log stehen nur Prüfsumme und relativer Pfad oder Zotero-Schlüssel.

import React, { useCallback, useEffect, useMemo, useState } from "react";
import { ask, open, save } from "@tauri-apps/plugin-dialog";

import {
  api, canManage, canVote, errorText, FileProblem, FileSuggestion, FilesPreview, FullTextOverview, FullTextRow,
  LibraryStatus, LinkSuggestions, ReviewDetail, safeFileName, ZoteroLibrary, ZoteroSuggestion,
} from "./api";
import { chooseLibrary, libraryMessage, TOOL_LABEL } from "./Library";
import { formatNumber, formatPercent, t, tn, tx } from "./i18n";
import { useHighlights } from "./highlights";
import { PdfView } from "./PdfView";
import { folder as startFolder, inFolder, useScreeningLayout } from "./settings";
import { usePdfTerms, useThesaurus } from "./Thesaurus";
import { Banner, Empty, Group, Icon, Pill, Segmented, Stat, Working, Why } from "./ui";

type Run = (action: () => Promise<string | void>, done?: string) => Promise<void>;
type Filter = "open" | "retrieved" | "unavailable" | "all";

const BASIS: Record<string, string> = {
  doi_metadata: t("DOI in der Datei"),
  doi_filename: t("DOI im Dateinamen"),
  title: t("Titel im Dateinamen"),
  author_year: t("Autor und Jahr im Dateinamen"),
  doi: t("gleiche DOI"),
  export: t("Datei im Export"),
};
const PROBLEM: Record<string, string> = { missing: t("Datei fehlt"), changed: t("Datei wurde ersetzt oder geändert") };
const EXPORT_FILTER = [{ name: t("Export einer Literaturverwaltung"), extensions: ["ris", "bib", "bibtex", "xml", "txt"] }];
const FILES_FILTER = [{ name: t("Volltexte"), extensions: ["ortfiles"] }];

function megabytes(bytes: number): string {
  return `${formatNumber(bytes / 1024 / 1024, 1)} MB`;
}

/** Zuordnung aus dem Export einer Literaturverwaltung: Dateiverweise aus RIS oder BibTeX. */
function ExportGroup({ review, data, run, confirm }: {
  review: ReviewDetail;
  data: FullTextOverview;
  run: Run;
  confirm: (chosen: FileSuggestion[]) => Promise<void>;
}) {
  const [found, setFound] = useState<LinkSuggestions | null>(null);
  const [base, setBase] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  async function search(chosenBase: string | null = base) {
    setBusy(true);
    setError("");
    try {
      setFound(await api.fulltextLinkSuggestions(review.id, chosenBase));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }
  async function readExport() {
    const path = await open({ multiple: false, directory: false, filters: EXPORT_FILTER, title: t("Export mit Dateiverweisen") });
    if (typeof path !== "string") return;
    await run(async () => {
      const read = await api.readFulltextLinks(review.id, path);
      const text = t("{files} von {n} Einträgen nennen eine Datei, {matched} davon passen zu einem Eintrag des Reviews.", { n: read.n_items, files: read.n_with_files, matched: read.n_matched });
      return read.n_with_files === 0 ? t("Der Export nennt keine Dateien. Exportiere mit Anhängen oder Dateipfaden.") : text;
    });
  }
  async function chooseBase() {
    const path = await open({ multiple: false, directory: true, title: t("Ordner, von dem aus die Pfade gelten") });
    if (typeof path !== "string") return;
    setBase(path);
    await search(path);
  }
  // Die Bibliothek lesen und gleich nach ihren Dateien suchen.
  const withLibrary = (action: () => Promise<LibraryStatus | null>) => run(async () => {
    const status = await action();
    if (!status) return;
    setFound(null);
    return libraryMessage(status);
  });
  const copyOutside = () => {
    const n = found?.outside ?? 0;
    setFound(null);
    return run(async () => {
      const done = await api.copyFulltextLinks(review.id, [], base);
      return tn("{n} Volltext in den Ordner kopiert und zugeordnet.", "{n} Volltexte in den Ordner kopiert und zugeordnet.", done.assigned);
    }, tn("{n} Volltext zugeordnet.", "{n} Volltexte zugeordnet.", n));
  };
  const linkHint = (hint: string) => {
    setFound(null);
    return run(() => api.setFulltextFolder(review.id, hint), t("Ordner verknüpft. Suche jetzt noch einmal."));
  };

  return (
    <Group
      title={t("EndNote, Citavi, JabRef und Exporte")}
      footer={t("Lamella liest die Bibliothek von EndNote (.enl), Citavi (.ctv6, .ctv6archive) und JabRef (.bib) oder einen Export (RIS, BibTeX, EndNote XML) und merkt sich, welche Datei zu welchem Eintrag gehört. Die Pfade bleiben auf diesem Rechner; ins Log und an das Team geht nichts davon.")}
      more={t("Eine verknüpfte Bibliothek liest du neu, sobald dort PDFs dazugekommen sind; EndNote muss dabei geschlossen sein. Neue Einträge entstehen dabei nicht. Zugeordnet wird wie beim Ordner: Die Datei muss im verknüpften Ordner liegen, sonst kopiert Lamella sie auf Wunsch hinein.")}
      action={
        <span className="ft-actions">
          {data.links > 0 && (busy ? <Working>{t("Sucht die Dateien …")}</Working> : <button className="small" onClick={() => search()}><Icon name="search" size={13} /> {t("Dateien suchen")}</button>)}
          {data.library && <button className="small" onClick={() => withLibrary(() => api.refreshLibrary(review.id))}>{t("Neu lesen")}</button>}
          <button className="small" onClick={() => withLibrary(() => chooseLibrary(review.id))}>{data.library ? t("Andere Bibliothek …") : t("Bibliothek verknüpfen …")}</button>
          {data.library && <button className="small" onClick={() => run(() => api.unlinkLibrary(review.id), t("Verknüpfung gelöst."))}>{t("Lösen")}</button>}
          <button className="small" onClick={readExport}>{t("Export einlesen …")}</button>
          {data.links > 0 && <button className="small" onClick={() => run(() => api.forgetFulltextLinks(review.id), t("Dateiverweise vergessen."))}>{t("Vergessen")}</button>}
        </span>
      }
    >
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      {data.library && (
        <p className="ft-folder">
          <Icon name="file" size={14} /> <strong>{TOOL_LABEL[data.library.tool]}</strong> <code>{data.library.path}</code> {!data.library_found && <Pill tone="red">{t("nicht erreichbar")}</Pill>}
        </p>
      )}
      <p className="ft-folder">
        {data.links > 0
          ? tn("{n} Eintrag mit Dateiverweis.", "{n} Einträge mit Dateiverweis.", data.links)
          : <span className="muted">{t("Noch kein Export mit Dateiverweisen eingelesen.")}</span>}
        {base && <> <span className="muted">{t("Relative Pfade ab")}</span> <code>{base}</code></>}
      </p>
      {found && (
        <>
          {found.outside > 0 && (
            <Banner kind="notice">
              {tn("{n} Datei liegt außerhalb des verknüpften Ordners.", "{n} Dateien liegen außerhalb des verknüpften Ordners.", found.outside)}{" "}
              {found.folder_hint && !data.folder && <button className="link" onClick={() => linkHint(found.folder_hint!)}>{t("„{folder}“ verknüpfen", { folder: found.folder_hint })}</button>}
              {found.folder_hint && data.folder && t("Sie liegen unter „{folder}“.", { folder: found.folder_hint })}{" "}
              {data.folder
                ? <button className="link" onClick={copyOutside}>{t("In den Volltext-Ordner kopieren und zuordnen")}</button>
                : !found.folder_hint && t("Verknüpfe oben einen Ordner für Volltexte; dann kopiert Lamella sie dorthin.")}
            </Banner>
          )}
          {found.missing > 0 && (
            <p className="muted ft-none">
              {tn("{n} Datei ist auf diesem Rechner nicht zu finden.", "{n} Dateien sind auf diesem Rechner nicht zu finden.", found.missing)}{" "}
              {t("Bei relativen Pfaden (EndNote: der Ordner „….Data“, JabRef: der Ordner der Bibliothek) wähle, von wo aus sie gelten.")}{" "}
              <button className="link" onClick={chooseBase}>{t("Ordner wählen …")}</button>
            </p>
          )}
          {(found.suggestions.length > 0 || (found.outside === 0 && found.missing === 0)) && (
            <Suggestions items={found.suggestions} onConfirm={(chosen) => { setFound(null); return confirm(chosen); }} onDismiss={() => setFound(null)} describe={(s) => ({ from: s.path, basis: BASIS[s.basis], sure: true })} />
          )}
        </>
      )}
    </Group>
  );
}

/** Volltexte im Team verteilen: eine versiegelte Datei der Leitung, die jede Person einliest. */
function TeamFilesGroup({ review, data, run }: { review: ReviewDetail; data: FullTextOverview; run: Run }) {
  const manage = canManage(review.role);
  const others = review.members.filter((m) => !m.is_me);
  const [preview, setPreview] = useState<FilesPreview | null>(null);
  const [recipient, setRecipient] = useState("");
  const [onlyNew, setOnlyNew] = useState(false);

  useEffect(() => {
    if (manage) api.fulltextFilesPreview(review.id).then((p) => { setPreview(p); setOnlyNew(p.n_sent > 0); }).catch(() => setPreview(null));
  }, [review, manage, data]);

  async function create() {
    const who = others.find((m) => m.actor_id === recipient);
    const name = who ? t("{review} – Volltexte für {name}", { review: safeFileName(review.title), name: safeFileName(who.name) }) : t("{review} – Volltexte", { review: safeFileName(review.title) });
    const path = await save({ defaultPath: await inFolder("package", `${name}.ortfiles`, review.id), filters: FILES_FILTER });
    if (!path) return;
    await run(async () => {
      const done = await api.exportFulltextFiles(review.id, { recipients: who ? [who.actor_id] : [], only_new: onlyNew }, path);
      const text = tn("{n} Volltext gespeichert ({size}).", "{n} Volltexte gespeichert ({size}).", done.n_files, { size: megabytes(done.bytes) });
      const names = review.members.filter((m) => done.recipients.includes(m.actor_id)).map((m) => m.name).join(", ");
      const opened = t("Öffnen können sie: {names}.", { names });
      if (done.skipped.length === 0) return `${text} ${opened}`;
      const list = done.skipped.map((p) => `„${p.title}“ (${PROBLEM[p.problem]})`).join("; ");
      return `${text} ${opened} ${tn("{n} fehlt, weil die Datei hier nicht lesbar ist: {list}", "{n} fehlen, weil die Datei hier nicht lesbar ist: {list}", done.skipped.length, { list })}`;
    });
  }
  async function receive() {
    const path = await open({ multiple: false, directory: false, defaultPath: await startFolder("package", review.id), filters: FILES_FILTER });
    if (typeof path !== "string") return;
    await run(async () => {
      const got = await api.importFulltextFiles(path);
      if (got.review_id !== review.id) return t("Die Datei gehört zu einem anderen Review; dort sind die Volltexte jetzt eingelesen.");
      const text = t("{new} Volltexte neu, {known} schon vorhanden.", { new: got.n_new, known: got.n_known });
      if (got.rejected.length === 0) return text;
      return `${text} ${tn("{n} nicht übernommen: {list}", "{n} nicht übernommen: {list}", got.rejected.length, { list: got.rejected.map((r) => `„${r.title}“: ${r.reason}`).join(" ") })}`;
    });
  }
  async function remove() {
    const ok = await ask(t("Die {n} erhaltenen Volltexte kommen von diesem Rechner in den Papierkorb. Zuordnungen und Markierungen bleiben; die Leitung kann die Datei wieder schicken.", { n: data.received }), {
      title: t("Erhaltene Volltexte löschen?"), kind: "warning", okLabel: t("In den Papierkorb"), cancelLabel: t("Abbrechen"),
    });
    if (ok) await run(() => api.removeReceivedFulltexts(review.id), t("Erhaltene Volltexte liegen im Papierkorb."));
  }

  return (
    <Group
      title={t("Im Team verteilen")}
      footer={manage
        ? t("Ob du Volltexte im Team teilen darfst, hängt von Lizenz und Land ab; die Verantwortung liegt bei dir. Lamella verschickt nichts von selbst.")
        : t("Die Leitung kann dir die Volltexte als Datei schicken. Lies sie hier ein; danach brauchst du weder Ordner noch Zotero.")}
      more={t("Die Datei ist für die genannten Personen verschlüsselt. Beim Einlesen prüft Lamella jede PDF gegen die Prüfsumme im Log und legt sie in den Datenordner dieses Rechners; ins Log und in ein Reproduktionspaket kommt davon nichts.")}
      action={
        <span className="ft-actions">
          <button className="small" onClick={receive}><Icon name="download" size={13} /> {t("Datei einlesen …")}</button>
          {data.received > 0 && <button className="small" onClick={remove}>{t("Erhaltene löschen …")}</button>}
        </span>
      }
    >
      {data.received > 0 && <p className="ft-folder"><Icon name="file" size={14} /> {tn("{n} Volltext der Leitung liegt auf diesem Rechner.", "{n} Volltexte der Leitung liegen auf diesem Rechner.", data.received)}</p>}
      {manage && preview && (preview.n_retrieved === 0
        ? <p className="muted ft-none">{t("Sobald Volltexte beschafft sind, lassen sie sich hier verteilen.")}</p>
        : (
          <>
          <p className="ft-folder">{t("{n} beschafft ({size}), davon {sent} schon verschickt.", { n: preview.n_retrieved, size: megabytes(preview.bytes), sent: preview.n_sent })}</p>
          <div className="ft-link">
            <select value={recipient} onChange={(e) => setRecipient(e.target.value)} aria-label={t("Für wen")}>
              <option value="">{t("für alle im Team")}</option>
              {others.map((m) => <option key={m.actor_id} value={m.actor_id}>{t("für {name}", { name: m.name })}</option>)}
            </select>
            <label className="check"><input type="checkbox" checked={onlyNew} onChange={(e) => setOnlyNew(e.target.checked)} /> {t("nur noch nicht verschickte ({size})", { size: megabytes(preview.bytes_new) })}</label>
            <Why when={others.length === 0}>{t("Füge unter „Mitglieder“ zuerst Personen hinzu.")}</Why>
            <button className="primary" disabled={others.length === 0} onClick={create}><Icon name="upload" size={14} /> {t("Datei erstellen …")}</button>
          </div>
          </>
        ))}
    </Group>
  );
}

function statusOf(row: FullTextRow): Filter {
  return row.fulltext ? row.fulltext.status : "open";
}

function byline(authors: string, year: number | null): string {
  const first = authors.split(";")[0]?.trim() ?? "";
  const more = authors.includes(";") ? " et al." : "";
  return [first ? first + more : "", year ?? ""].filter(Boolean).join(", ");
}

/** Vorschau über dem Fenster; schließt mit Escape. */
export function FullTextPreview({ reviewId, recordId, title, onClose }: { reviewId: string; recordId: string; title: string; onClose: () => void }) {
  const load = useCallback(() => api.readFulltext(reviewId, recordId), [reviewId, recordId]);
  const [error, setError] = useState("");
  // Im Reiter gibt es keine Stufe: Markierungen aus den Stufen sind zu sehen, neue entstehen beim Screening und Extrahieren.
  const marks = useHighlights(reviewId, recordId, null, setError);
  // Ohne Stufe gelten die aktuellen Kriterien.
  const { glossary } = useThesaurus(reviewId);
  const [layout] = useScreeningLayout(reviewId);
  const terms = usePdfTerms(reviewId, null, glossary, layout.highlight);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => event.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  return (
    <div className="pdf-overlay" role="dialog" aria-label={t("Volltext: {title}", { title })}>
      <div className="pdf-overlay-head">
        <strong>{title}</strong>
        <button className="small" onClick={onClose}><Icon name="x" size={13} /> {t("Schließen")}</button>
      </div>
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      <PdfView reviewId={reviewId} load={load} marks={marks} terms={terms} onExternal={() => api.openFulltext(reviewId, recordId).catch((e) => setError(errorText(e)))} />
    </div>
  );
}

/** Liste von Vorschlägen mit Häkchen; bestätigt wird nur, was angehakt ist. */
function Suggestions<T extends { record_id: string }>({ items, describe, onConfirm, onDismiss }: {
  items: T[];
  describe: (item: T) => { from: string; basis: string; sure: boolean; note?: string };
  onConfirm: (chosen: T[]) => void;
  onDismiss: () => void;
}) {
  const [off, setOff] = useState<Set<string>>(new Set(items.filter((i) => !describe(i).sure).map((i) => i.record_id)));
  const chosen = items.filter((i) => !off.has(i.record_id));
  const toggle = (id: string) => {
    const next = new Set(off);
    if (!next.delete(id)) next.add(id);
    setOff(next);
  };
  if (items.length === 0) {
    return <p className="muted ft-none">{t("Nichts gefunden, das zu einem offenen Eintrag passt.")} <button className="link" onClick={onDismiss}>{t("Schließen")}</button></p>;
  }
  const confirm = (
    <div className="ft-confirm">
      <span className="muted">{t("Unsichere Vorschläge sind nicht angehakt. Nichts gilt, bevor du bestätigst.")}</span>
      <button onClick={onDismiss}>{t("Verwerfen")}</button>
      <Why when={chosen.length === 0}>{t("Hake mindestens einen Vorschlag an.")}</Why>
        <button className="primary" disabled={chosen.length === 0} onClick={() => onConfirm(chosen)}>{t("{n} bestätigen", { n: chosen.length })}</button>
    </div>
  );
  return (
    <div className="ft-suggestions">
      {/* Bei einer langen Liste steht die Bestätigung auch oben, damit niemand erst ans Ende scrollen muss. */}
      {items.length > 8 && confirm}
      {items.map((item) => {
        const d = describe(item);
        return (
          <label className="ft-suggestion" key={item.record_id}>
            <input type="checkbox" checked={!off.has(item.record_id)} onChange={() => toggle(item.record_id)} />
            <span>
              <span className="ft-file">{d.from}</span>
              <span className="ft-arrow">{t("gehört zu")}</span>
              <span className="ft-title">{(item as unknown as { title: string }).title}</span>
              <span className="ft-meta"><Pill tone={d.sure ? "green" : "yellow"}>{d.basis}</Pill>{d.note && <span className="muted"> {d.note}</span>}</span>
            </span>
          </label>
        );
      })}
      {confirm}
    </div>
  );
}

export function FullTextTab({ review, run }: { review: ReviewDetail; run: Run }) {
  const write = canVote(review.role);
  const manage = canManage(review.role);
  const [data, setData] = useState<FullTextOverview | null>(null);
  const [error, setError] = useState("");
  const [filter, setFilter] = useState<Filter>("open");
  const [query, setQuery] = useState("");
  const [files, setFiles] = useState<FileSuggestion[] | null>(null);
  const [problems, setProblems] = useState<FileProblem[] | null>(null);
  const [libraries, setLibraries] = useState<ZoteroLibrary[] | null>(null);
  const [library, setLibrary] = useState("");
  const [collection, setCollection] = useState("");
  const [zotero, setZotero] = useState<ZoteroSuggestion[] | null>(null);
  const [busy, setBusy] = useState("");
  const [reasonFor, setReasonFor] = useState("");
  // Sammelvermerk „nicht beschaffbar“ für alle angezeigten offenen Einträge
  const [bulk, setBulk] = useState(false);
  const [bulkReason, setBulkReason] = useState("");
  const [reason, setReason] = useState("");
  const [preview, setPreview] = useState<FullTextRow | null>(null);

  useEffect(() => {
    api.fulltexts(review.id).then(setData).catch((e) => setError(errorText(e)));
  }, [review]);

  /** Lesende Schritte (suchen, prüfen) laufen hier; alles, was das Log ändert, läuft über `run`. */
  async function look<T>(label: string, action: () => Promise<T>, done: (value: T) => void) {
    setBusy(label);
    setError("");
    try {
      done(await action());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy("");
    }
  }

  const rows = useMemo(() => {
    const q = query.trim().toLowerCase();
    return (data?.rows ?? []).filter((r) => (filter === "all" || statusOf(r) === filter) && (!q || `${r.title} ${r.authors}`.toLowerCase().includes(q)));
  }, [data, filter, query]);

  if (!data) return error ? <Banner kind="error">{error}</Banner> : null;
  const open_ = data.needed - data.retrieved - data.unavailable;
  const count = (f: Filter) => data.rows.filter((r) => f === "all" || statusOf(r) === f).length;

  async function chooseFolder() {
    const path = await open({ multiple: false, directory: true, title: t("Ordner mit den Volltexten") });
    if (typeof path === "string") await run(() => api.setFulltextFolder(review.id, path), t("Ordner verknüpft."));
  }

  async function chooseFile(row: FullTextRow) {
    const path = await open({ multiple: false, directory: false, defaultPath: data?.folder ?? undefined, filters: [{ name: "PDF", extensions: ["pdf"] }] });
    if (typeof path === "string") await run(async () => void (await api.assignFulltexts(review.id, [{ record_id: row.record_id, path }])), t("Volltext zugeordnet."));
  }

  const confirmFiles = (chosen: FileSuggestion[]) => {
    setFiles(null);
    return run(async () => void (await api.assignFulltexts(review.id, chosen.map((s) => ({ record_id: s.record_id, path: s.path })))), tn("{n} Volltext zugeordnet.", "{n} Volltexte zugeordnet.", chosen.length));
  };
  const confirmZotero = (chosen: ZoteroSuggestion[]) => {
    setZotero(null);
    return run(async () => {
      const done = await api.confirmZotero(review.id, chosen.map((s) => ({ record_id: s.record_id, item_key: s.item_key, attachment_key: s.attachment_key })));
      const text = t("{n} Einträge Zotero zugeordnet, {pdf} davon mit PDF.", { n: chosen.length, pdf: done.assigned });
      if (done.missing.length === 0) return text;
      // Die PDF ist in Zotero bekannt, liegt aber nicht auf diesem Rechner: mit Titel nennen, der Rest ist zugeordnet.
      const titles = chosen.filter((s) => done.missing.includes(s.record_id)).map((s) => `„${s.title}“`);
      return text + " " + tn(
        "Bei {n} Eintrag liegt die PDF nicht auf diesem Rechner; er bleibt offen. Lade sie in Zotero herunter und suche erneut: {titles}",
        "Bei {n} Einträgen liegt die PDF nicht auf diesem Rechner; sie bleiben offen. Lade sie in Zotero herunter und suche erneut: {titles}",
        done.missing.length, { titles: titles.join("; ") },
      );
    });
  };
  const linkZotero = () => {
    const lib = libraries?.find((l) => `${l.library_type}:${l.library_id}` === library);
    if (!lib) return;
    const col = lib.collections.find((c) => c.key === collection);
    setLibraries(null);
    return run(() => api.linkZotero(review.id, {
      library_type: lib.library_type, library_id: lib.library_id, collection_key: col?.key ?? null, name: col ? `${lib.name} › ${col.name}` : lib.name,
    }), t("Zotero verknüpft."));
  };
  const saveBulk = () => {
    const targets = rows.filter((row) => !row.fulltext);
    setBulk(false);
    return run(async () => {
      for (const row of targets) await api.fulltextUnavailable(review.id, row.record_id, bulkReason);
    }, tn("{n} Eintrag als nicht beschaffbar vermerkt.", "{n} Einträge als nicht beschaffbar vermerkt.", targets.length));
  };
  const saveReason = (row: FullTextRow) => {
    const text = reason;
    setReasonFor("");
    setReason("");
    return run(() => api.fulltextUnavailable(review.id, row.record_id, text), t("Als nicht beschaffbar vermerkt."));
  };

  return (
    <>
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      <div className="stats compact">
        <Stat label={t("Brauchen einen Volltext")} value={data.needed} detail={t("eingeschlossen nach Titel und Abstract")} />
        <Stat label={t("Beschafft")} value={data.retrieved} tone="ok" />
        <Stat label={t("Nicht beschaffbar")} value={data.unavailable} tone="note" />
        <Stat label={t("Offen")} value={open_} tone="pen" />
      </div>

      <Group
        title={t("Ordner")}
        footer={t("Wo der Ordner liegt, gilt nur für diesen Rechner und steht nicht im Log.")}
        more={t("Liegt er in einer geteilten Ablage, verknüpft jede Person ihn bei sich; zugeordnet wird nur einmal. Die App liest die Dateien und ändert nichts daran.")}
        action={
          <span className="ft-actions">
            {data.folder && write && (busy === "ordner" ? <Working>{t("Sucht im Ordner …")}</Working> : <button className="small" disabled={!!busy} onClick={() => look("ordner", () => api.fulltextSuggestions(review.id), setFiles)}><Icon name="search" size={13} /> {t("Im Ordner suchen")}</button>)}
            {data.folder && (busy === "pruefen" ? <Working>{t("Prüft die Dateien …")}</Working> : <button className="small" disabled={!!busy} onClick={() => look("pruefen", () => api.verifyFulltexts(review.id), setProblems)}><Icon name="shield" size={13} /> {t("Dateien prüfen")}</button>)}
            <button className="small" onClick={chooseFolder}>{data.folder ? t("Anderen Ordner wählen") : t("Ordner wählen")}</button>
            {data.folder && <button className="small" onClick={() => run(() => api.setFulltextFolder(review.id, null), t("Verknüpfung gelöst."))}>{t("Lösen")}</button>}
          </span>
        }
      >
        <p className="ft-folder">
          {data.folder ? <><Icon name="file" size={14} /> <code>{data.folder}</code> {!data.folder_found && <Pill tone="red">{t("nicht erreichbar")}</Pill>}</> : <span className="muted">{t("Auf diesem Rechner ist kein Ordner verknüpft.")}</span>}
        </p>
        {files && <Suggestions items={files} onConfirm={confirmFiles} onDismiss={() => setFiles(null)} describe={(s) => ({ from: s.path, basis: BASIS[s.basis], sure: s.basis !== "author_year" && s.similarity >= 95, note: s.basis === "title" && s.similarity < 100 ? t("{percent} gleich", { percent: formatPercent(s.similarity) }) : undefined })} />}
        {problems && (problems.length === 0
          ? <p className="muted ft-none">{t("Alle zugeordneten Dateien sind vorhanden und unverändert.")} <button className="link" onClick={() => setProblems(null)}>{t("Schließen")}</button></p>
          : (
            <ul className="ft-problems">
              {problems.map((p) => <li key={p.record_id}><Pill tone="red">{PROBLEM[p.problem]}</Pill> <code>{p.path}</code> <span className="muted">{p.title}</span></li>)}
            </ul>
          ))}
      </Group>

      <Group
        title="Zotero"
        footer={t("Gelesen wird über die lokale Schnittstelle von Zotero (ab Version 7; in den Zotero-Einstellungen unter „Erweitert“ einschalten). Die App schreibt nichts nach Zotero.")}
        more={t("Eine eigene Bibliothek kennt nur dieser Rechner; für das Team eignet sich eine Gruppenbibliothek.")}
        action={manage && (
          <span className="ft-actions">
            {data.zotero && (busy === "zotero" ? <Working>{t("Liest Zotero …")}</Working> : <button className="small" disabled={!!busy} onClick={() => look("zotero", () => api.zoteroSuggestions(review.id), setZotero)}><Icon name="search" size={13} /> {t("In Zotero suchen")}</button>)}
            {busy === "bibliotheken" ? <Working>{t("Fragt Zotero …")}</Working> : (
              <button className="small" disabled={!!busy} onClick={() => look("bibliotheken", api.zoteroLibraries, (list) => { setLibraries(list); setLibrary(list[0] ? `${list[0].library_type}:${list[0].library_id}` : ""); setCollection(""); })}>
                {data.zotero ? t("Andere Bibliothek wählen") : t("Bibliothek wählen")}
              </button>
            )}
          </span>
        )}
      >
        <p className="ft-folder">{data.zotero ? <>{tx("Verknüpft mit {name}", { name: <strong>{data.zotero.name}</strong> })} <Pill>{data.zotero.library_type === "group" ? t("Gruppenbibliothek") : t("eigene Bibliothek")}</Pill></> : <span className="muted">{t("Keine Bibliothek verknüpft.")}</span>}</p>
        {libraries && (
          <div className="ft-link">
            <select value={library} onChange={(e) => { setLibrary(e.target.value); setCollection(""); }} aria-label={t("Bibliothek")}>
              {libraries.map((l) => <option key={`${l.library_type}:${l.library_id}`} value={`${l.library_type}:${l.library_id}`}>{l.name}</option>)}
            </select>
            <select value={collection} onChange={(e) => setCollection(e.target.value)} aria-label={t("Collection")}>
              <option value="">{t("ganze Bibliothek")}</option>
              {(libraries.find((l) => `${l.library_type}:${l.library_id}` === library)?.collections ?? []).map((c) => <option key={c.key} value={c.key}>{c.name}</option>)}
            </select>
            <button onClick={() => setLibraries(null)}>{t("Abbrechen")}</button>
            <button className="primary" onClick={linkZotero} disabled={!library}>{t("Verknüpfen")}</button>
          </div>
        )}
        {zotero && <Suggestions items={zotero} onConfirm={confirmZotero} onDismiss={() => setZotero(null)} describe={(s) => ({ from: s.item_title || s.item_key, basis: BASIS[s.basis], sure: true, note: s.attachment_key ? undefined : t("ohne PDF in Zotero: bleibt offen") })} />}
      </Group>

      {write && <ExportGroup review={review} data={data} run={run} confirm={confirmFiles} />}
      <TeamFilesGroup review={review} data={data} run={run} />

      <Group title={t("Einträge")} action={<input className="ft-query" value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t("Titel oder Autor")} aria-label={t("Einträge filtern")} />}>
        <div className="ft-filter">
          <Segmented<Filter>
            label={t("Status")}
            value={filter}
            onChange={setFilter}
            options={[
              { value: "open", label: t("Offen ({n})", { n: count("open") }) },
              { value: "retrieved", label: t("Beschafft ({n})", { n: count("retrieved") }) },
              { value: "unavailable", label: t("Nicht beschaffbar ({n})", { n: count("unavailable") }) },
              { value: "all", label: t("Alle ({n})", { n: count("all") }) },
            ]}
          />
        </div>
        {write && filter === "open" && rows.length > 1 && (
          bulk ? (
            <form className="ft-reason ft-bulk" onSubmit={(e) => { e.preventDefault(); saveBulk(); }}>
              <input autoFocus value={bulkReason} onChange={(e) => setBulkReason(e.target.value)} placeholder={t("Grund für alle {n} angezeigten Einträge", { n: rows.length })} aria-label={t("Grund")} required />
              <button type="button" onClick={() => setBulk(false)}>{t("Abbrechen")}</button>
              <button className="primary" type="submit">{t("{n} vermerken", { n: rows.length })}</button>
            </form>
          ) : (
            <p className="ft-bulk">
              <button className="small" onClick={() => { setBulk(true); setBulkReason(""); }}>{t("Alle {n} angezeigten als nicht beschaffbar vermerken …", { n: rows.length })}</button>
              <span className="muted">{t("Mit dem Suchfeld oben lässt sich die Liste vorher eingrenzen.")}</span>
            </p>
          )
        )}
        {data.rows.length === 0 && (
          <Empty icon="file" title={t("Noch nichts zu beschaffen")}>{t("Sobald Titel und Abstract entblindet oder abgeschlossen sind, stehen hier die eingeschlossenen Einträge.")}</Empty>
        )}
        {rows.map((row) => {
          const ft = row.fulltext;
          return (
            <div className="ft-row" key={row.record_id}>
              <div className="ft-row-main">
                <p className="ft-row-title">{row.title || t("(ohne Titel)")}</p>
                <p className="muted">
                  {byline(row.authors, row.year)}{row.doi && `, DOI ${row.doi}`}
                  {!row.needed && `, ${t("gehört nicht (mehr) zu den Eingeschlossenen")}`}
                </p>
                {ft?.status === "retrieved" && (
                  <p className="ft-where">
                    <Pill tone={row.file === "missing" ? "red" : "green"}>{row.file === "missing" ? t("Datei fehlt hier") : row.file === "received" ? t("von der Leitung") : ft.origin === "zotero" ? "Zotero" : t("Ordner")}</Pill>{" "}
                    <code>{ft.origin === "zotero" ? t("Anhang {key}", { key: ft.zotero_key }) : ft.path}</code> <span className="muted">{megabytes(ft.size)}</span>
                  </p>
                )}
                {ft?.status === "unavailable" && <p className="ft-where"><Pill tone="yellow">{t("Nicht beschaffbar")}</Pill> {ft.reason}</p>}
                {!ft && row.zotero_item && <p className="ft-where"><Pill>Zotero</Pill> <span className="muted">{t("zugeordnet, dort ohne PDF")}</span></p>}
                {reasonFor === row.record_id && (
                  <form className="ft-reason" onSubmit={(e) => { e.preventDefault(); saveReason(row); }}>
                    <input autoFocus value={reason} onChange={(e) => setReason(e.target.value)} placeholder={t("Grund, z. B. Fernleihe erfolglos, Autorin nicht erreichbar")} aria-label={t("Grund")} required />
                    <button type="button" onClick={() => setReasonFor("")}>{t("Abbrechen")}</button>
                    <button className="primary" type="submit">{t("Vermerken")}</button>
                  </form>
                )}
              </div>
              <div className="ft-row-actions">
                {ft?.status === "retrieved" && <button className="small" onClick={() => setPreview(row)}><Icon name="eye" size={13} /> {t("Ansehen")}</button>}
                {write && data.folder && <button className="small" onClick={() => chooseFile(row)}>{ft?.status === "retrieved" ? t("Andere Datei") : t("Datei zuordnen")}</button>}
                {write && !ft && <button className="small" onClick={() => { setReasonFor(row.record_id); setReason(""); }}>{t("Nicht beschaffbar")}</button>}
                {write && ft && <button className="small" onClick={() => run(() => api.resetFulltext(review.id, row.record_id), t("Zurückgenommen; der Eintrag ist wieder offen."))}>{t("Zurücknehmen")}</button>}
              </div>
            </div>
          );
        })}
        {data.rows.length > 0 && rows.length === 0 && <p className="muted ft-none">{t("Kein Eintrag passt zu diesem Filter.")}</p>}
      </Group>

      {preview && <FullTextPreview reviewId={review.id} recordId={preview.record_id} title={preview.title} onClose={() => setPreview(null)} />}
    </>
  );
}
