import React, { useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";

import { api, errorText, Person, safeFileName } from "./api";
import { t } from "./i18n";
import { folder, inFolder } from "./settings";
import { Banner, Icon, Modal, Working } from "./ui";

/** Kürzer darf das Passwort einer Sicherung nicht sein (wie im Kern). */
const MIN_PASSWORD = 10;
const BACKUP_FILTER = [{ name: t("Sicherung der Identität"), extensions: ["ortkey"] }];

/** Dialog „Identität sichern“: Passwort wählen, Datei speichern. */
export function BackupDialog({ me, onClose, onDone }: { me: Person; onClose: () => void; onDone: (message: string) => void }) {
  const [password, setPassword] = useState("");
  const [again, setAgain] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const problem = password.length < MIN_PASSWORD
    ? t("Das Passwort braucht mindestens {n} Zeichen.", { n: MIN_PASSWORD })
    : password !== again ? t("Die beiden Eingaben stimmen nicht überein.") : "";

  async function submit() {
    if (problem || busy) return;
    const path = await save({ defaultPath: await inFolder("package", `${safeFileName(me.name)}.ortkey`), filters: BACKUP_FILTER });
    if (!path) return;
    setBusy(true);
    setError("");
    try {
      await api.backupIdentity(path, password);
      onDone(t("Identität gesichert. Bewahre die Datei und das Passwort getrennt voneinander auf."));
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  }

  return (
    <Modal
      title={t("Identität sichern")}
      onClose={onClose}
      onEnter={submit}
      footer={
        <>
          <button onClick={onClose}>{t("Abbrechen")}</button>
          {busy ? <Working>{t("Sichert …")}</Working> : <button className="primary" disabled={!!problem || busy} onClick={submit}>{t("Sicherung speichern …")}</button>}
        </>
      }
    >
      <p>{t("Die Sicherung enthält deinen Namen, deine ID und deinen privaten Schlüssel, verschlüsselt mit einem Passwort. Mit ihr richtest du deine Identität auf einem anderen Rechner ein oder stellst sie nach einem Verlust wieder her.")}</p>
      <label className="field">
        <span>{t("Passwort")}</span>
        <input type="password" value={password} onChange={(e) => setPassword(e.target.value)} autoFocus autoComplete="new-password" />
      </label>
      <label className="field">
        <span>{t("Passwort wiederholen")}</span>
        <input type="password" value={again} onChange={(e) => setAgain(e.target.value)} autoComplete="new-password" />
      </label>
      {(password || again) && problem && <p className="muted">{problem}</p>}
      <p className="hint"><Icon name="lock" size={14} /><span>{t("Das Passwort lässt sich nicht zurücksetzen: Ohne es ist die Sicherung wertlos. Die App speichert es nicht.")}</span></p>
      <p className="hint"><Icon name="key" size={14} /><span>{t("Arbeite immer nur auf einem Rechner zur Zeit. Schreiben zwei Rechner unter derselben Identität im selben Review, weist das Einlesen einen der beiden Stände ab. Deine Reviews sind nicht Teil der Sicherung; sie kommen über ein Paket der Leitung oder den gemeinsamen Ordner.")}</span></p>
      {error && <Banner kind="error">{error}</Banner>}
    </Modal>
  );
}

/** Auf einem Rechner ohne Identität: Sicherung wählen, Passwort eingeben. */
export function RestoreForm({ onDone, onCancel }: { onDone: (me: Person) => void; onCancel: () => void }) {
  const [file, setFile] = useState<{ path: string; owner: Person } | null>(null);
  const [password, setPassword] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  async function choose() {
    setError("");
    const path = await open({ multiple: false, directory: false, defaultPath: await folder("package"), filters: BACKUP_FILTER });
    if (typeof path !== "string") return;
    try {
      setFile({ path, owner: await api.peekBackup(path) });
    } catch (e) {
      setFile(null);
      setError(errorText(e));
    }
  }

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (!file || busy) return;
    setBusy(true);
    setError("");
    try {
      onDone(await api.restoreIdentity(file.path, password));
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  }

  return (
    <form className="setup-card" onSubmit={submit}>
      <img className="setup-logo" src="/logo.svg" alt="" />
      <h1>{t("Identität wiederherstellen")}</h1>
      <p className="subtitle">{t("Aus einer Sicherung, die du auf einem anderen Rechner gespeichert hast.")}</p>
      <button type="button" onClick={choose}><Icon name="file" size={14} /> {file ? t("Andere Sicherung wählen …") : t("Sicherung wählen …")}</button>
      {file && (
        <>
          <p>{t("Sicherung von {name}", { name: file.owner.name })}<br /><small className="mono">{file.owner.actor_id}</small></p>
          <label className="field">
            <span>{t("Passwort der Sicherung")}</span>
            <input type="password" value={password} onChange={(e) => setPassword(e.target.value)} autoFocus required autoComplete="current-password" />
          </label>
        </>
      )}
      <p className="hint"><Icon name="key" size={14} /><span>{t("Arbeite danach nur noch auf diesem Rechner unter dieser Identität. Deine Reviews holst du über ein Paket der Leitung oder den gemeinsamen Ordner.")}</span></p>
      {error && <Banner kind="error">{error}</Banner>}
      {busy ? <Working>{t("Stellt wieder her …")}</Working> : <button className="primary large" type="submit" disabled={!file || !password || busy}>{t("Wiederherstellen")}</button>}
      <button type="button" className="link" onClick={onCancel}>{t("Zurück: neue Identität anlegen")}</button>
    </form>
  );
}
