// Dialog „Aus Thesaurus übernehmen“ im Reiter „Begriffe“: Katalog der Standard-Thesauri (MeSH, AGROVOC,
// GEMET) und eigene SKOS-Dateien, Herunterladen oder Einlesen in einen lokalen Index, Suche darin und
// Übernahme ausgewählter Begriffe ins Verzeichnis. Der Index bleibt auf diesem Rechner; ins Log kommt nur,
// was übernommen wird.

import React, { useEffect, useState } from "react";
import { ask, open } from "@tauri-apps/plugin-dialog";

import { api, errorText, ThesauriView, ThesaurusView, VocabConcept, VocabEntry, VocabFound, VocabIndex, VocabPick, VocabProgress, Adoption } from "./api";
import { formatDateTime, formatNumber, language, t, tn } from "./i18n";
import { Banner, Group, Icon, Modal, Pill, Why, Working } from "./ui";

const SKOS_FILTER = [{ name: "MeSH, SKOS", extensions: ["xml", "gz", "zip", "rdf", "owl", "ttl", "nt", "nq", "trig", "n3"] }];

const running = (p: VocabProgress | undefined) => p?.phase === "download" || p?.phase === "load";

const languagesOf = (text: string) => text.split(/[,;\s]+/).map((l) => l.trim().toLowerCase()).filter(Boolean);

function progressText(p: VocabProgress): string {
  if (p.phase === "download") {
    const mb = (n: number) => formatNumber(n / 1_000_000, 1);
    return p.total > 0
      ? t("Herunterladen: {done} von {total} MB", { done: mb(p.done), total: mb(p.total) })
      : t("Herunterladen: {done} MB", { done: mb(p.done) });
  }
  return t("Einlesen: {n} Einträge gelesen", { n: formatNumber(p.done) });
}

export function ThesauriDialog({ reviewId, onClose, onAdopted }: { reviewId: string; onClose: () => void; onAdopted: (view: ThesaurusView) => void }) {
  const [data, setData] = useState<ThesauriView | null>(null);
  const [browse, setBrowse] = useState<VocabIndex | null>(null);
  const [error, setError] = useState("");
  const reload = () => api.thesauri().then(setData).catch((e) => setError(errorText(e)));
  useEffect(() => void reload(), []);
  // Solange etwas lädt, den Stand regelmäßig abfragen.
  const busy = data ? Object.values(data.jobs).some(running) : false;
  useEffect(() => {
    if (!busy) return;
    const timer = window.setTimeout(() => void reload(), 700);
    return () => window.clearTimeout(timer);
  }, [busy, data]);

  return (
    <Modal
      wide
      title={t("Begriffe aus Thesauri übernehmen")}
      onClose={onClose}
      // Herunterladen und Übernehmen gelten sofort; der Dialog hat deshalb nur „Fertig“. Beim Durchsuchen ist
      // „Übernehmen“ der gefüllte Knopf.
      footer={<button className={browse ? "" : "primary"} onClick={onClose}>{t("Fertig")}</button>}
    >
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      {!data ? null : browse ? (
        <Browse index={browse} reviewId={reviewId} warnAt={data.warn_adopt} onBack={() => setBrowse(null)} onAdopted={onAdopted} />
      ) : (
        <Catalog data={data} reload={reload} onError={setError} onBrowse={setBrowse} />
      )}
    </Modal>
  );
}

function Catalog({ data, reload, onError, onBrowse }: { data: ThesauriView; reload: () => void; onError: (e: string) => void; onBrowse: (index: VocabIndex) => void }) {
  const [fileName, setFileName] = useState("");
  const [fileLanguages, setFileLanguages] = useState("de, en");
  const files = data.indexes.filter((i) => !data.catalog.some((e) => e.key === i.key));
  const attempt = async (action: () => Promise<unknown>) => {
    try {
      await action();
      onError("");
    } catch (e) {
      onError(errorText(e));
    }
    reload();
  };
  const pickFile = async (key: string | null, name: string, languages: string[]) => {
    const path = await open({ multiple: false, directory: false, filters: SKOS_FILTER });
    if (typeof path !== "string") return;
    await attempt(() => api.loadThesaurusFile(key, name, path, languages));
  };
  const remove = async (index: VocabIndex) => {
    const ok = await ask(t("Den lokalen Index von „{name}“ löschen? Übernommene Begriffe bleiben im Verzeichnis.", { name: index.name }), {
      title: t("Index löschen?"), kind: "warning", okLabel: t("Löschen"), cancelLabel: t("Abbrechen"),
    });
    if (ok) await attempt(() => api.removeThesaurus(index.key));
  };

  return (
    <>
      <p className="term-muted">{t("Ein Thesaurus wird einmal auf diesen Rechner geladen und dort durchsucht. Ins Begriffsverzeichnis und damit ins Log kommen nur die Begriffe, die du übernimmst, mit Thesaurus, Kennung und Fassung als Quelle.")}</p>
      {data.catalog.map((entry) => (
        <VocabCard
          key={entry.key}
          entry={entry}
          index={data.indexes.find((i) => i.key === entry.key)}
          job={data.jobs[entry.key]}
          onDownload={(languages) => attempt(() => api.downloadThesaurus(entry.key, languages))}
          onFile={(languages) => pickFile(entry.key, entry.name, languages)}
          onCancel={() => attempt(() => api.cancelThesaurus(entry.key))}
          onRemove={remove}
          onBrowse={onBrowse}
        />
      ))}
      <Group title={t("Andere SKOS-Datei")} footer={t("RDF/XML, Turtle, N-Triples oder N-Quads, auch als .gz oder .zip. Begriffe sind skos:Concept mit prefLabel und altLabel (auch SKOS-XL), broader, narrower, definition und scopeNote.")}>
        <div className="vocab-file">
          <input value={fileName} onChange={(e) => setFileName(e.target.value)} placeholder={t("Name des Thesaurus")} aria-label={t("Name des Thesaurus")} />
          <input value={fileLanguages} onChange={(e) => setFileLanguages(e.target.value)} placeholder={t("Sprachen, z. B. de, en")} aria-label={t("Sprachen")} className="narrow-input" />
          <button onClick={() => void pickFile(null, fileName, languagesOf(fileLanguages))}><Icon name="upload" size={14} /> {t("Datei wählen")}</button>
        </div>
        {files.map((index) => (
          <IndexLine key={index.key} index={index} job={data.jobs[index.key]} onBrowse={onBrowse} onRemove={remove} onCancel={() => attempt(() => api.cancelThesaurus(index.key))} />
        ))}
        {Object.entries(data.jobs)
          .filter(([key, job]) => key.startsWith("file-") && !files.some((f) => f.key === key) && (running(job) || job.phase === "error"))
          .map(([key, job]) => <JobLine key={key} job={job} onCancel={() => attempt(() => api.cancelThesaurus(key))} />)}
      </Group>
    </>
  );
}

function VocabCard({ entry, index, job, onDownload, onFile, onCancel, onRemove, onBrowse }: {
  entry: VocabEntry;
  index?: VocabIndex;
  job?: VocabProgress;
  onDownload: (languages: string[]) => void;
  onFile: (languages: string[]) => void;
  onCancel: () => void;
  onRemove: (index: VocabIndex) => void;
  onBrowse: (index: VocabIndex) => void;
}) {
  const [languages, setLanguages] = useState((index?.languages.length ? index.languages : entry.default_languages).join(", "));
  const multilingual = entry.default_languages.length > 1;
  return (
    <section className="vocab-card">
      <header>
        <strong>{entry.name}</strong> <span className="term-muted">{entry.publisher}</span>
        <span className="vocab-meta">{[entry.format, entry.size, t("Lizenz: {license}", { license: entry.license })].filter(Boolean).join(", ")}</span>
      </header>
      <p>{entry.description}</p>
      {entry.note && <p className="term-muted">{entry.note}</p>}
      <p className="term-muted">{entry.homepage}</p>
      {index && <IndexLine index={index} job={job} onBrowse={onBrowse} onRemove={onRemove} onCancel={onCancel} />}
      {!index && job && <JobLine job={job} onCancel={onCancel} />}
      {!running(job) && (
        <div className="vocab-actions">
          {multilingual && (
            <label className="vocab-langs">{t("Sprachen")} <input value={languages} onChange={(e) => setLanguages(e.target.value)} className="narrow-input" /></label>
          )}
          {entry.download && <button onClick={() => onDownload(languagesOf(languages))}><Icon name="download" size={14} /> {index ? t("Neu herunterladen") : t("Herunterladen")}</button>}
          <button onClick={() => onFile(languagesOf(languages))}><Icon name="upload" size={14} /> {t("Datei wählen")}</button>
        </div>
      )}
    </section>
  );
}

function JobLine({ job, onCancel }: { job: VocabProgress; onCancel: () => void }) {
  if (running(job)) {
    const counted = job.phase === "download" && job.total > 0;
    return (
      <div className="vocab-job">
        <Working done={counted ? job.done : undefined} total={counted ? job.total : undefined} count="" onStop={onCancel}>{progressText(job)}</Working>
      </div>
    );
  }
  if (job.phase === "error") return <p className="error-text">{job.error}</p>;
  if (job.phase === "cancelled") return <p className="term-muted">{t("Abgebrochen.")}</p>;
  return null;
}

function IndexLine({ index, job, onBrowse, onRemove, onCancel }: { index: VocabIndex; job?: VocabProgress; onBrowse: (i: VocabIndex) => void; onRemove: (i: VocabIndex) => void; onCancel: () => void }) {
  return (
    <div className="vocab-index">
      <span>
        <Pill tone="green">{t("geladen")}</Pill>{" "}
        {[index.name, index.edition && t("Fassung {edition}", { edition: index.edition }), tn("{n} Begriff", "{n} Begriffe", index.n_concepts), index.languages.length ? index.languages.join(", ") : t("alle Sprachen"), formatDateTime(index.loaded_at)].filter(Boolean).join("; ")}
      </span>
      {job && <JobLine job={job} onCancel={onCancel} />}
      <span className="vocab-actions">
        <button className="primary small" onClick={() => onBrowse(index)}><Icon name="search" size={13} /> {t("Durchsuchen")}</button>
        <button className="small" onClick={() => onRemove(index)} aria-label={t("Index löschen")}><Icon name="x" size={13} /></button>
      </span>
    </div>
  );
}

/** Suche im Index, Einzelansicht und Auswahl zur Übernahme. */
function Browse({ index, reviewId, warnAt, onBack, onAdopted }: { index: VocabIndex; reviewId: string; warnAt: number; onBack: () => void; onAdopted: (view: ThesaurusView) => void }) {
  const langs = index.languages.length ? index.languages : [];
  const [lang, setLang] = useState(langs.includes(language) ? language : langs[0] ?? "en");
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<VocabFound[]>([]);
  const [concept, setConcept] = useState<VocabConcept | null>(null);
  const [narrower, setNarrower] = useState(true);
  const [picks, setPicks] = useState<(VocabPick & { name: string; size: number })[]>([]);
  const [preview, setPreview] = useState<Adoption | null>(null);
  const [note, setNote] = useState("");
  const [error, setError] = useState("");
  const [done, setDone] = useState("");

  useEffect(() => {
    const timer = window.setTimeout(() => {
      api.searchThesaurus(index.key, query, lang).then(setFound).catch((e) => setError(errorText(e)));
    }, 250);
    return () => window.clearTimeout(timer);
  }, [query, lang, index.key]);
  useEffect(() => {
    if (picks.length === 0) return setPreview(null);
    api.adoptConcepts(reviewId, index.key, picks, lang, "", false).then(setPreview).catch((e) => setError(errorText(e)));
  }, [picks, lang, reviewId, index.key]);
  const show = (id: string) => api.thesaurusConcept(index.key, id, lang).then(setConcept).catch((e) => setError(errorText(e)));
  useEffect(() => {
    if (concept) void show(concept.id);
  }, [lang]);

  const add = () => {
    if (!concept) return;
    const pick = { id: concept.id, narrower: narrower && concept.n_descendants > 0, name: concept.name, size: 1 + (narrower ? concept.n_descendants : 0) };
    setPicks([...picks.filter((p) => p.id !== concept.id), pick]);
  };
  const adopt = async () => {
    try {
      const result = await api.adoptConcepts(reviewId, index.key, picks, lang, note, true);
      if (result.view) onAdopted(result.view);
      setDone(t("Übernommen: {n} neu, {m} ergänzt.", { n: formatNumber(result.n_new), m: formatNumber(result.n_updated) }));
      setPicks([]);
      setNote("");
    } catch (e) {
      setError(errorText(e));
    }
  };

  return (
    <>
      <div className="vocab-head">
        <button className="small" onClick={onBack}><Icon name="back" size={13} /> {t("Katalog")}</button>
        <strong>{index.name}</strong>
        <span className="term-muted">{[index.edition && t("Fassung {edition}", { edition: index.edition }), tn("{n} Begriff", "{n} Begriffe", index.n_concepts)].filter(Boolean).join(", ")}</span>
        {langs.length > 1 && (
          <select value={lang} onChange={(e) => setLang(e.target.value)} aria-label={t("Sprache der Namen")}>
            {langs.map((l) => <option key={l} value={l}>{l}</option>)}
          </select>
        )}
      </div>
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      {done && <Banner kind="notice" onClose={() => setDone("")}>{done}</Banner>}
      <div className="vocab-browse">
        <div className="vocab-results">
          <input type="search" autoFocus value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t("Im Thesaurus suchen")} aria-label={t("Im Thesaurus suchen")} />
          <ul>
            {found.map((f) => (
              <li key={f.id}>
                <button className={`plain${concept?.id === f.id ? " active" : ""}`} onClick={() => void show(f.id)}>
                  <strong>{f.name}</strong>
                  {f.matched && <span className="term-muted"> ({f.matched})</span>}
                  {f.broader.length > 0 && <small className="term-muted">, {f.broader.map((b) => b.name).join(", ")}</small>}
                  {f.n_narrower > 0 && <small className="term-muted">, {tn("{n} Unterbegriff", "{n} Unterbegriffe", f.n_narrower)}</small>}
                </button>
              </li>
            ))}
          </ul>
          {query && found.length === 0 && <p className="term-muted">{t("Nichts gefunden.")}</p>}
        </div>
        <div className="vocab-detail">
          {!concept ? (
            <p className="term-muted">{t("Wähle einen Begriff aus der Liste.")}</p>
          ) : (
            <>
              <h3>{concept.name} <small className="term-muted">{concept.id}</small></h3>
              {concept.definition ? <p>{concept.definition}</p> : <p className="term-muted">{t("Keine Definition hinterlegt.")}</p>}
              {concept.labels.length > 0 && (
                <p><span className="term-muted">{t("Weitere Bezeichnungen")}: </span>{concept.labels.map(([l, text]) => (l ? `${text} (${l})` : text)).join("; ")}</p>
              )}
              <RefList label={t("Oberbegriffe")} refs={concept.broader} onOpen={show} />
              <RefList label={t("Unterbegriffe")} refs={concept.narrower} onOpen={show} />
              <div className="vocab-actions">
                {concept.n_descendants > 0 && (
                  <label className="check"><input type="checkbox" checked={narrower} onChange={(e) => setNarrower(e.target.checked)} /> {tn("mit {n} Unterbegriff", "mit allen {n} Unterbegriffen", concept.n_descendants)}</label>
                )}
                <button onClick={add}><Icon name="plus" size={13} /> {t("Vormerken")}</button>
              </div>
            </>
          )}
        </div>
      </div>
      {picks.length > 0 && (
        <Group title={t("Vorgemerkt")}>
          <div className="chips">
            {picks.map((p) => (
              <span className="chip" key={p.id}>
                {p.narrower ? t("{name} mit Unterbegriffen", { name: p.name }) : p.name}
                <button className="plain" onClick={() => setPicks(picks.filter((x) => x.id !== p.id))} aria-label={t("Entfernen")}><Icon name="x" size={11} /></button>
              </span>
            ))}
          </div>
          {preview && (
            <p className="stack-field">
              {t("{n} Begriffe: {new} neu, {updated} ergänzt, {same} schon vorhanden.", { n: formatNumber(preview.n_terms), new: formatNumber(preview.n_new), updated: formatNumber(preview.n_updated), same: formatNumber(preview.n_unchanged) })}
            </p>
          )}
          {preview && preview.n_terms >= warnAt && (
            <Banner kind="warning">{t("Das sind viele Begriffe. Sie bleiben dauerhaft im Log und gehen mit jedem Paket mit. Übernimm nur, was das Team beim Lesen braucht.")}</Banner>
          )}
          <div className="vocab-actions">
            <input value={note} onChange={(e) => setNote(e.target.value)} placeholder={t("Vermerk zur Änderung (freiwillig)")} aria-label={t("Vermerk zur Änderung")} />
            <Why when={!preview || preview.n_new + preview.n_updated === 0}>{t("Wähle Begriffe, die noch nicht im Verzeichnis stehen.")}</Why>
        <button className="primary" disabled={!preview || preview.n_new + preview.n_updated === 0} onClick={() => void adopt()}>{t("Übernehmen")}</button>
          </div>
        </Group>
      )}
    </>
  );
}

function RefList({ label, refs, onOpen }: { label: string; refs: { id: string; name: string }[]; onOpen: (id: string) => void }) {
  if (refs.length === 0) return null;
  return (
    <p>
      <span className="term-muted">{label}: </span>
      {refs.slice(0, 40).map((r, i) => (
        <React.Fragment key={r.id}>
          {i > 0 && ", "}
          <button className="link" onClick={() => onOpen(r.id)}>{r.name}</button>
        </React.Fragment>
      ))}
      {refs.length > 40 && ` … (+${refs.length - 40})`}
    </p>
  );
}
