// Literaturverwaltung anbinden (#43): der Schritt im Einrichtungsassistenten und die Bausteine, die auch der
// Reiter „Volltexte“ nutzt. Zotero wird über seine Schnittstelle gelesen, EndNote, Citavi und JabRef über
// ihre Datei; für alles andere dient ein Export. Die Verknüpfung gilt nur für diesen Rechner.

import React, { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";

import { api, canManage, canVote, errorText, FullTextOverview, ImportBatch, ImportSource, LibraryStatus, LibraryTool, ManualRecord, ORIGIN_LABEL, ReviewDetail, ZoteroLibrary } from "./api";
import { t, tn, tx } from "./i18n";
import { WINDOWS } from "./platform";
import { Banner, Group, Icon, Modal, Pill, Row, Segmented, Working } from "./ui";

type Run = (action: () => Promise<string | void>, done?: string) => Promise<void>;
type Choice = "zotero" | LibraryTool | "none";

export const TOOL_LABEL: Record<LibraryTool, string> = {
  endnote: "EndNote",
  citavi: "Citavi",
  jabref: "JabRef",
  export: t("Exportdatei"),
};

const FILTERS: Record<LibraryTool, { name: string; extensions: string[] }[]> = {
  endnote: [{ name: t("EndNote-Bibliothek"), extensions: ["enl", "enlp"] }],
  citavi: [{ name: t("Citavi-Projekt oder -Archiv"), extensions: ["ctv6", "ctv6archive", "ctv5", "ctv5archive"] }],
  jabref: [{ name: t("BibTeX-Datei"), extensions: ["bib", "bibtex"] }],
  export: [{ name: t("Export einer Literaturverwaltung"), extensions: ["ris", "bib", "bibtex", "xml", "txt"] }],
};
/** Direkt gelesene Bibliotheken, die noch an keiner echten Bibliothek des Programms geprüft sind. */
export const EXPERIMENTAL: readonly LibraryTool[] = ["endnote", "citavi", "jabref"];
/** Kennzeichen „experimentell“ neben dem Namen eines solchen Programms. */
export function Experimental({ tool }: { tool: LibraryTool }) {
  return EXPERIMENTAL.includes(tool) ? <Pill tone="yellow">{t("experimentell")}</Pill> : null;
}

/** Alles, was sich verknüpfen lässt, für den Reiter „Volltexte“. */
export const LIBRARY_FILTER = [{ name: t("Bibliothek oder Export"), extensions: Array.from(new Set(Object.values(FILTERS).flatMap((f) => f[0].extensions))) }];

/** Was nach dem Lesen einer Bibliothek zu sagen ist. */
export function libraryMessage(status: LibraryStatus): string {
  const { preview, matched } = status;
  const read = t("{tool}: {n} Einträge, {files} mit Datei, {found} davon liegen auf diesem Rechner.", { tool: TOOL_LABEL[preview.tool], n: preview.n_items, files: preview.n_with_files, found: preview.n_found });
  if (!matched || matched.n_with_files === 0) return read;
  return read + " " + tn("{n} passt zu einem Eintrag des Reviews.", "{n} passen zu Einträgen des Reviews.", matched.n_matched);
}

/** Lässt eine Bibliothek wählen und verknüpft sie; `null`, wenn nichts gewählt wurde. */
export async function chooseLibrary(reviewId: string, tool?: LibraryTool): Promise<LibraryStatus | null> {
  const path = await open({ multiple: false, directory: false, filters: tool ? FILTERS[tool] : LIBRARY_FILTER, title: t("Bibliothek der Literaturverwaltung") });
  return typeof path === "string" ? api.linkLibrary(reviewId, path) : null;
}

/** Zotero-Bibliothek wählen und verknüpfen (nur die Leitung: Die Verknüpfung steht im Log). */
function ZoteroLinker({ review, run }: { review: ReviewDetail; run: Run }) {
  const [libraries, setLibraries] = useState<ZoteroLibrary[] | null>(null);
  const [library, setLibrary] = useState("");
  const [collection, setCollection] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const idOf = (l: ZoteroLibrary) => `${l.library_type}:${l.library_id}`;

  async function ask() {
    setBusy(true);
    setError("");
    try {
      const list = await api.zoteroLibraries();
      setLibraries(list);
      setLibrary(list[0] ? idOf(list[0]) : "");
      setCollection("");
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }
  const link = () => {
    const lib = libraries?.find((l) => idOf(l) === library);
    if (!lib) return;
    const col = lib.collections.find((c) => c.key === collection);
    setLibraries(null);
    return run(() => api.linkZotero(review.id, {
      library_type: lib.library_type, library_id: lib.library_id, collection_key: col?.key ?? null, name: col ? `${lib.name} › ${col.name}` : lib.name,
    }), t("Zotero verknüpft."));
  };

  return (
    <>
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      {!libraries && (
        <p className="ft-folder">
          {busy ? <Working>{t("Fragt Zotero …")}</Working> : <button className="small" onClick={ask}>{t("Bibliothek wählen")}</button>}
        </p>
      )}
      {libraries && (
        <div className="ft-link">
          <select value={library} onChange={(e) => { setLibrary(e.target.value); setCollection(""); }} aria-label={t("Bibliothek")}>
            {libraries.map((l) => <option key={idOf(l)} value={idOf(l)}>{l.name}</option>)}
          </select>
          <select value={collection} onChange={(e) => setCollection(e.target.value)} aria-label={t("Collection")}>
            <option value="">{t("ganze Bibliothek")}</option>
            {(libraries.find((l) => idOf(l) === library)?.collections ?? []).map((c) => <option key={c.key} value={c.key}>{c.name}</option>)}
          </select>
          <button onClick={() => setLibraries(null)}>{t("Abbrechen")}</button>
          <button className="primary" onClick={link} disabled={!library}>{t("Verknüpfen")}</button>
        </div>
      )}
    </>
  );
}

/** Was vor dem Verknüpfen zu wissen ist, je Programm. */
function hints(tool: Choice): string[] {
  switch (tool) {
    case "zotero":
      return [
        t("Zotero muss laufen, mit eingeschalteter lokaler Schnittstelle (ab Version 7; Zotero-Einstellungen, „Erweitert“)."),
        t("Für das Team eignet sich eine Gruppenbibliothek: Dann findet jede Person die Volltexte in ihrem eigenen Zotero."),
        t("Die Treffer selbst exportierst du in Zotero als RIS oder BibTeX und liest sie im nächsten Schritt ein."),
      ];
    case "endnote":
      return [
        t("Wähle die Bibliothek (.enl). Der Ordner mit der Endung .Data muss daneben liegen; dort stehen die PDFs."),
        t("Schließe EndNote, solange Lamella liest: EndNote sperrt die Bibliothek, während es läuft."),
        t("Gelesen werden Bibliotheken ab EndNote X9.3. Bei älteren hilft der Export als XML („Anderes Programm“)."),
      ];
    case "citavi":
      return [
        WINDOWS
          ? t("Wähle das Projekt (.ctv6), meist unter Dokumente, „Citavi 6“ oder „Citavi 7“, „Projects“. Die Anhänge liegen daneben im Ordner „Citavi Attachments“.")
          : t("Citavi läuft nur unter Windows. Erzeuge dort über Datei, „Dieses Projekt“, „Archivkopie erstellen“ ein Archiv (.ctv6archive) und wähle es hier: Es enthält Projekt und Anhänge."),
        t("Cloud-Projekte liegen nicht als Datei vor: Speichere in Citavi eine lokale Kopie oder ein Archiv."),
        t("Ein Archiv ist ein Stand von einem Tag. Kommen PDFs dazu, erzeuge ein neues und verknüpfe es erneut."),
      ];
    case "jabref":
      return [
        t("Wähle die Bibliothek (.bib). Lamella sucht die Dateien in den Ordnern, die JabRef in der Bibliothek festhält, und neben der Datei."),
        t("Steht der Ordner nur in den JabRef-Einstellungen dieses Rechners, wähle ihn später im Reiter „Volltexte“."),
      ];
    case "export":
      return [
        t("Exportiere die Bibliothek als RIS, BibTeX oder EndNote XML, mit Anhängen oder Dateipfaden, und wähle die Datei."),
        t("Mendeley, Paperpile, Papers und RefWorks nennen im Export keine brauchbaren Pfade. Lege die PDFs dann in den Ordner für Volltexte; Lamella ordnet sie über DOI, Titel oder Autor und Jahr zu."),
        t("Nach neuen PDFs exportierst du erneut in dieselbe Datei und liest sie im Reiter „Volltexte“ neu."),
      ];
    default:
      return [t("Ohne Literaturverwaltung legst du die PDFs in den Ordner für Volltexte. Lamella ordnet sie über DOI, Titel oder Autor und Jahr zu.")];
  }
}

const LOCAL_NOTE = t("Wo die Bibliothek liegt, gilt nur für diesen Rechner. Verknüpft die Leitung EndNote, Citavi oder JabRef, stehen Programm und Dateiname im Log, damit das Team dieselbe Bibliothek nutzt. Lamella liest nur und ändert nichts an der Bibliothek.");

/** Die eine Auswahl für jede Literaturverwaltung: Programm wählen, Hinweise lesen, verknüpfen oder lösen. */
export function LibraryChooser({ review, data, run, none = false }: { review: ReviewDetail; data: FullTextOverview; run: Run; none?: boolean }) {
  const manage = canManage(review.role);
  const write = canVote(review.role);
  const [choice, setChoice] = useState<Choice | null>(null);
  const tool: Choice = choice ?? data.library?.tool ?? (data.zotero ? "zotero" : "endnote");
  const linkFile = (which: LibraryTool) => run(async () => {
    const status = await chooseLibrary(review.id, which);
    return status ? libraryMessage(status) : undefined;
  });
  const unlink = () => run(async () => {
    await api.unlinkLibrary(review.id);
    if (write) await api.forgetFulltextLinks(review.id);
  }, t("Verknüpfung gelöst."));
  const options: { value: Choice; label: string }[] = [
    { value: "zotero", label: "Zotero" },
    { value: "endnote", label: t("EndNote (experimentell)") },
    { value: "citavi", label: t("Citavi (experimentell)") },
    { value: "jabref", label: t("JabRef (experimentell)") },
    { value: "export", label: t("Anderes Programm") },
  ];

  return (
    <>
      <div className="ft-filter">
        <Segmented<Choice> label={t("Programm")} value={tool} onChange={setChoice} options={none ? [...options, { value: "none", label: t("Keines") }] : options} />
      </div>
      {tool !== "zotero" && tool !== "none" && EXPERIMENTAL.includes(tool) && (
        <Banner kind="notice">
          {t("Experimentell: Das direkte Lesen von {tool} ist noch nicht an echten Bibliotheken geprüft. Prüfe die Vorschläge, bevor du sie bestätigst, und melde über „Fehler melden“, was nicht stimmt. Erprobt ist bisher nur Zotero.", { tool: TOOL_LABEL[tool] })}
        </Banner>
      )}
      <ul className="library-hints">
        {hints(tool).map((hint) => <li key={hint}>{hint}</li>)}
      </ul>
      {tool === "zotero" && (
        <>
          <p className="ft-folder">
            {data.zotero
              ? <><Icon name="file" size={14} /> <strong>Zotero</strong> {data.zotero.name} <Pill>{data.zotero.library_type === "group" ? t("Gruppenbibliothek") : t("eigene Bibliothek")}</Pill></>
              : <span className="muted">{manage ? t("Keine Bibliothek verknüpft.") : t("Die Zotero-Bibliothek verknüpft die Leitung.")}</span>}
          </p>
          {manage && <ZoteroLinker review={review} run={run} />}
        </>
      )}
      {tool !== "zotero" && tool !== "none" && (
        <p className="ft-folder">
          {data.library
            ? <><Icon name="file" size={14} /> <strong>{TOOL_LABEL[data.library.tool]}</strong> <Experimental tool={data.library.tool} /> <code>{data.library.path}</code> {!data.library_found && <Pill tone="red">{t("nicht erreichbar")}</Pill>}</>
            : <span className="muted">{t("Auf diesem Rechner ist keine Bibliothek verknüpft.")}</span>}
          <span className="ft-actions library-actions">
            <button className="small" onClick={() => linkFile(tool)}>{data.library ? t("Andere Datei wählen …") : t("Datei wählen …")}</button>
            {data.library && <button className="small" onClick={unlink}>{t("Lösen")}</button>}
          </span>
        </p>
      )}
      {tool !== "zotero" && tool !== "none" && data.library && !write && (
        <p className="muted ft-none">{t("Zuordnen kann nur, wer im Review schreiben darf.")}</p>
      )}
    </>
  );
}

/** Derselbe Dialog für jede Literaturverwaltung, aus dem Reiter „Volltexte“. */
export function LibraryDialog({ review, data, run, onClose }: { review: ReviewDetail; data: FullTextOverview; run: Run; onClose: () => void }) {
  return (
    <Modal title={t("Literaturverwaltung verknüpfen")} onClose={onClose} footer={<button className="primary" onClick={onClose}>{t("Fertig")}</button>}>
      <LibraryChooser review={review} data={data} run={run} />
      <p className="muted library-note">{LOCAL_NOTE}</p>
    </Modal>
  );
}


/** Meldung nach einem Import; ein gescheiterter Import ist ein Fehler. */
export function importMessage(batch: ImportBatch): string {
  if (batch.status === "failed") throw t("Import fehlgeschlagen: {error}", { error: batch.error ?? "" });
  return tn("{n} Eintrag importiert, davon {duplicates} Dubletten.", "{n} Einträge importiert, davon {duplicates} Dubletten.", batch.n_records, { duplicates: batch.n_duplicates });
}

/** Je verknüpfter Literaturverwaltung ein Knopf, der ihre Einträge (Titel, Autoren, Abstract …) übernimmt. */
export function TakeOverButtons({ review, data, run, from, after }: { review: ReviewDetail; data: FullTextOverview; run: Run; from: () => ImportSource; after?: () => void }) {
  const take = (action: (source: ImportSource) => Promise<ImportBatch>) => run(async () => {
    const batch = await action(from());
    after?.();
    return importMessage(batch);
  });
  return (
    <span className="ft-actions">
      {data.zotero && <button onClick={() => take((f) => api.importZotero(review.id, f))}>{t("Aus Zotero übernehmen")}</button>}
      {data.library && <button onClick={() => take((f) => api.importLibrary(review.id, f))}>{t("Aus {tool} übernehmen", { tool: TOOL_LABEL[data.library.tool] })}</button>}
    </span>
  );
}

/** Im Assistenten: die Einträge der verknüpften Literaturverwaltung gleich ins Review übernehmen. */
function TakeOver({ review, data, run }: { review: ReviewDetail; data: FullTextOverview; run: Run }) {
  const [origin, setOrigin] = useState("database");
  const source = data.library ? TOOL_LABEL[data.library.tool] : "Zotero";
  return (
    <Group
      title={t("Einträge übernehmen")}
      footer={t("Übernimmt Titel, Autoren, Jahr, Zeitschrift, Abstract, DOI und Schlagwörter aller Einträge als Import. Dubletten erkennt Lamella wie bei jeder Datei. Wer die Treffer lieber je Suche einliest, überspringt das und nutzt den nächsten Schritt.")}
    >
      <Row>
        <label htmlFor="takeover-origin">{t("Herkunft")}</label>
        <select id="takeover-origin" value={origin} onChange={(e) => setOrigin(e.target.value)}>
          {Object.entries(ORIGIN_LABEL).map(([value, label]) => <option key={value} value={value}>{label}</option>)}
        </select>
      </Row>
      <Row>
        <span className="muted">{tn("Bisher {n} Eintrag im Review.", "Bisher {n} Einträge im Review.", review.imports.reduce((sum, b) => sum + b.n_records - b.n_duplicates, 0))}</span>
        <TakeOverButtons review={review} data={data} run={run} from={() => ({ source, origin })} />
      </Row>
    </Group>
  );
}

const EMPTY_RECORD: ManualRecord = { title: "", authors: "", year: null, journal: "", doi: "", pmid: "", url: "", abstract: "" };

/** Einen Eintrag von Hand anlegen, etwa einen Fund aus der Handsuche. */
export function ManualRecordDialog({ review, run, from, onClose }: { review: ReviewDetail; run: Run; from: () => ImportSource; onClose: () => void }) {
  const [entry, setEntry] = useState<ManualRecord>(EMPTY_RECORD);
  const set = (key: keyof ManualRecord) => (e: React.ChangeEvent<HTMLInputElement | HTMLTextAreaElement>) => setEntry({ ...entry, [key]: e.target.value });
  const save = () => {
    if (!entry.title.trim()) return;
    onClose();
    return run(async () => importMessage(await api.addRecord(review.id, entry, from())));
  };
  const field = (key: "title" | "authors" | "journal" | "doi" | "pmid" | "url", label: string, placeholder = "") => (
    <Row>
      <label htmlFor={`manual-${key}`}>{label}</label>
      <input id={`manual-${key}`} value={entry[key]} onChange={set(key)} placeholder={placeholder} autoFocus={key === "title"} />
    </Row>
  );
  return (
    <Modal
      title={t("Eintrag von Hand anlegen")}
      onClose={onClose}
      footer={<><button onClick={onClose}>{t("Abbrechen")}</button><button className="primary" disabled={!entry.title.trim()} onClick={save}>{t("Anlegen")}</button></>}
    >
      {field("title", t("Titel"))}
      {field("authors", t("Autoren"), t("Nachname, Vorname; Nachname, Vorname"))}
      <Row>
        <label htmlFor="manual-year">{t("Jahr")}</label>
        <input id="manual-year" inputMode="numeric" value={entry.year ?? ""} onChange={(e) => setEntry({ ...entry, year: /^\d{1,4}$/.test(e.target.value) ? Number(e.target.value) : null })} />
      </Row>
      {field("journal", t("Zeitschrift"))}
      {field("doi", "DOI")}
      {field("pmid", "PMID")}
      {field("url", t("Adresse"))}
      <label className="library-abstract" htmlFor="manual-abstract">
        {t("Abstract")}
        <textarea id="manual-abstract" rows={5} value={entry.abstract} onChange={set("abstract")} />
      </label>
      <p className="muted library-note">{t("Der Eintrag wird wie ein Import mit einem Eintrag angelegt, mit der Quelle und Herkunft, die im Import gewählt sind.")}</p>
    </Modal>
  );
}

/** Schritt „Literaturverwaltung“ im Assistenten: Programm wählen, verknüpfen, Ordner für Volltexte festlegen. */
export function LibraryStep({ review, run }: { review: ReviewDetail; run: Run }) {
  const manage = canManage(review.role);
  const [data, setData] = useState<FullTextOverview | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    api.fulltexts(review.id).then(setData).catch((e) => setError(errorText(e)));
  }, [review]);

  if (!data) return error ? <Banner kind="error">{error}</Banner> : null;
  async function chooseFolder() {
    const path = await open({ multiple: false, directory: true, title: t("Ordner mit den Volltexten") });
    if (typeof path === "string") await run(() => api.setFulltextFolder(review.id, path), t("Ordner verknüpft."));
  }

  return (
    <>
      <Group
        title={t("Literaturverwaltung")}
        footer={LOCAL_NOTE}
        more={t("Wozu jetzt schon? Die PDFs kommen meist erst nach dem Screening von Titel und Abstract in die Literaturverwaltung. Ist sie verknüpft, liest Lamella sie dann im Reiter „Volltexte“ neu und ordnet die Dateien zu, ohne dass du noch einmal exportierst. Der Schritt lässt sich auch später nachholen.")}
      >
        <LibraryChooser review={review} data={data} run={run} none />
      </Group>

      <Group
        title={t("Ordner für Volltexte")}
        footer={t("Hier liegen später die PDFs, die Lamella zuordnet. Was die Literaturverwaltung woanders ablegt, kopiert Lamella auf Wunsch hierher. Wo der Ordner liegt, gilt nur für diesen Rechner.")}
        more={t("Liegt er in einer geteilten Ablage, verknüpft jede Person ihn bei sich; zugeordnet wird nur einmal. Ohne geteilte Ablage verteilt die Leitung die Volltexte als Datei im Reiter „Volltexte“.")}
        action={
          <span className="ft-actions">
            <button className="small" onClick={chooseFolder}>{data.folder ? t("Anderen Ordner wählen") : t("Ordner wählen")}</button>
            {data.folder && <button className="small" onClick={() => run(() => api.setFulltextFolder(review.id, null), t("Verknüpfung gelöst."))}>{t("Lösen")}</button>}
          </span>
        }
      >
        <p className="ft-folder">
          {data.folder ? <><Icon name="file" size={14} /> <code>{data.folder}</code> {!data.folder_found && <Pill tone="red">{t("nicht erreichbar")}</Pill>}</> : <span className="muted">{t("Auf diesem Rechner ist kein Ordner verknüpft.")}</span>}
        </p>
      </Group>

      {manage && (data.library || data.zotero) && <TakeOver review={review} data={data} run={run} />}
    </>
  );
}
