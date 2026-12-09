// Reproduktionspaket: Dialog vor dem Erstellen. Zeigt, was hineinkommt und was nicht, nimmt die Angaben für
// das Repositorium und lässt den Kern den Ordner schreiben.

import React, { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";

import { api, errorText, PublicationPreview, ReviewDetail } from "./api";
import { folder } from "./settings";
import { t, tn } from "./i18n";
import { Banner, Modal, Why, Working, Done } from "./ui";

type Run = (action: () => Promise<string | void>, done?: string) => Promise<void>;

export function PublicationDialog({ review, lang, run, onClose }: { review: ReviewDetail; lang: string; run: Run; onClose: () => void }) {
  const [preview, setPreview] = useState<PublicationPreview | null>(null);
  const [error, setError] = useState("");
  const [license, setLicense] = useState("CC BY 4.0");
  const [description, setDescription] = useState("");
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<string | null>(null);

  useEffect(() => {
    api.publicationPreview(review.id).then(setPreview).catch((e) => setError(errorText(e)));
  }, [review.id]);

  const blind = preview?.blind_stages ?? [];
  const ready = !!preview && blind.length === 0 && !busy;

  async function create() {
    if (!ready) return;
    const target = await open({ multiple: false, directory: true, title: t("Ordner für das Reproduktionspaket"), defaultPath: await folder("export", review.id) });
    if (typeof target !== "string") return;
    setBusy(true);
    setError("");
    try {
      setDone(await api.exportPublication(review.id, target, { license, description }, lang));
      // Der Export kann eine Attestierung ins Log schreiben; die Seite darunter lädt neu.
      await run(async () => undefined);
    } catch (e) {
      setError(errorText(e));
    }
    setBusy(false);
  }

  if (done !== null) {
    return (
      <Done title={t("Reproduktionspaket erstellt")} onClose={onClose}>
        <p className="done-file">{done}</p>
        <p className="muted">{t("Lade den Ordner als Ganzes in dein Repositorium. Andere prüfen ihn mit dem Prüfwerkzeug nach; wie, steht im README des Pakets.")}</p>
      </Done>
    );
  }

  return (
    <Modal
      title={t("Reproduktionspaket erstellen")}
      onClose={onClose}
      footer={
        <>
          <button onClick={onClose}>{t("Abbrechen")}</button>
          <Why when={blind.length > 0}>{t("Solange eine Stufe verblindet ist, gibt es kein Paket.")}</Why>
        {busy ? <Working>{t("Erstellt das Paket …")}</Working> : <button className="primary" onClick={create} disabled={!ready}>{t("Ordner wählen und erstellen")}</button>}
        </>
      }
    >
      <p>{t("Das Paket ist ein Ordner für OSF, Zenodo oder ein Hochschul-Repositorium: das signierte Log aller Entscheidungen, die Einträge, die Dateien des Berichts, ein README und Metadaten. Andere prüfen es mit dem Prüfwerkzeug nach, ohne die App und ohne zum Team zu gehören.")}</p>
      {error && <Banner kind="error">{error}</Banner>}
      {blind.length > 0 && (
        <Banner kind="warning">{t("Noch verblindet: {stages}. Solange eine Stufe verblindet ist, lässt sich kein Paket erstellen.", { stages: blind.join(", ") })}</Banner>
      )}
      {preview && (
        <>
          <p className="hint">
            {t("{records} Einträge ohne Abstract und Rohdaten, {events} Ereignisse von {people} Personen.", {
              records: preview.n_records,
              events: preview.n_events,
              people: preview.n_people,
            })}
          </p>
          <ul>
            <li>{t("Namen fehlen, anonym ist das Paket trotzdem nicht: Der Zeitpunkt jeder Entscheidung steht im Log, und in einem kleinen Team lässt sich über die Autorenliste erschließen, wer wer ist. Hol vorher das Einverständnis des Teams ein.")}</li>
            {preview.n_quotes > 0 && (
              <li>{tn("{n} wörtliche Stelle aus Volltexten kommt mit (Markierungen, Belege der KI-Extraktion).", "{n} wörtliche Stellen aus Volltexten kommen mit (Markierungen, Belege der KI-Extraktion).", preview.n_quotes)}</li>
            )}
            {preview.n_notes > 0 && (
              <li>{tn("{n} Ereignis trägt eigenen Freitext (Notiz, Begründung). Dort können Namen stehen.", "{n} Ereignisse tragen eigenen Freitext (Notiz, Begründung). Dort können Namen stehen.", preview.n_notes)}</li>
            )}
            {!preview.registration && <li>{t("Im Review ist keine Registrierung festgehalten. Die Liste der Abweichungen hat dann keinen Bezugspunkt.")}</li>}
            <li>{t("Beim Erstellen bestätigst du den Stand mit einem signierten Ereignis im Log. Das Team bekommt es mit dem nächsten Paket.")}</li>
          </ul>
          <label className="field">
            <span>{t("Lizenz")}</span>
            <input value={license} onChange={(e) => setLicense(e.target.value)} />
          </label>
          <label className="field">
            <span>{t("Beschreibung für das Repositorium (freiwillig)")}</span>
            <textarea rows={3} value={description} onChange={(e) => setDescription(e.target.value)} />
          </label>
          <p className="hint">
            {t("Fingerabdruck des Schlüssels, mit dem das Review angelegt wurde: {key}. Nenne ihn in der Veröffentlichung oder der Registrierung, dann zeigt die Prüfung auch, dass das Paket von euch stammt.", { key: preview.owner_key })}
          </p>
        </>
      )}
    </Modal>
  );
}
