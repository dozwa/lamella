// Updates: die Prüfung beim Start, der Dialog und die Zeile in „Über Lamella“.
// Die App fragt eine feste Datei auf GitHub ab und sendet dabei nichts über sich; installiert wird nur auf Wunsch.

import React, { useEffect, useState } from "react";

import { api, errorText, UpdateFound, UpdateProgress } from "./api";
import { formatDate, t } from "./i18n";
import { LINUX, WINDOWS } from "./platform";
import { saveSettings, useSettings } from "./settings";
import { Banner, Icon, Modal, More, Row, Working } from "./ui";

type Newer = Extract<UpdateFound, { state: "newer" }>;

/** Ereignis, mit dem ein anderer Teil der Oberfläche die Suche nach Updates öffnet. */
const OPEN_UPDATE = "lamella-update";

/** Die Prüfung beim Start läuft einmal je Start der App, nicht je Besuch der Übersicht. */
let atStart: Promise<UpdateFound | null> | null = null;
const checkedAtStart = () => (atStart ??= api.updateAtStart().catch(() => null));
/** Die neuere Version, von der die Oberfläche weiß, und wer davon erfahren will. */
let known: Newer | null = null;
const listeners = new Set<() => void>();
function setKnown(found: Newer | null) {
  known = found;
  listeners.forEach((tell) => tell());
}
function useKnown(): Newer | null {
  const [, tick] = useState(0);
  useEffect(() => {
    const tell = () => tick((n) => n + 1);
    listeners.add(tell);
    return () => void listeners.delete(tell);
  }, []);
  return known;
}

/**
 * Gehört einmal in die Hülle der App: prüft beim Start, zeigt eine neue Version einmal von selbst (nur auf der
 * Übersicht, nie mitten in der Arbeit) und öffnet den Dialog, wenn das Menü oder die Einstellungen danach fragen.
 */
export function UpdateWatch({ atHome }: { atHome: boolean }) {
  const [open, setOpen] = useState<"known" | "check" | null>(null);
  const newer = useKnown();
  const [news, setNews] = useState(false);
  useEffect(() => {
    let alive = true;
    checkedAtStart().then((found) => {
      if (!alive || found?.state !== "newer") return;
      setKnown(found);
      setNews(found.is_news);
    });
    return () => { alive = false; };
  }, []);
  useEffect(() => {
    if (news && atHome && open === null) {
      setNews(false);
      setOpen("known");
    }
  }, [news, atHome, open]);
  useEffect(() => {
    const ask = () => setOpen("check");
    window.addEventListener(OPEN_UPDATE, ask);
    // „Nach Updates suchen …“ im Menü der App meldet sich als Ereignis.
    const stop = document.documentElement.classList.contains("native")
      ? import("@tauri-apps/api/event").then(({ listen }) => listen("update-asked", ask))
      : null;
    return () => {
      window.removeEventListener(OPEN_UPDATE, ask);
      void stop?.then((off) => off()).catch(() => undefined);
    };
  }, []);
  if (open === null) return null;
  return <UpdateDialog found={open === "known" ? newer : null} onClose={() => setOpen(null)} />;
}

/** Hinweis in der Seitenleiste, solange eine neuere Version bekannt ist. */
export function UpdateHint() {
  const newer = useKnown();
  if (!newer) return null;
  return (
    <button className="nav-item update-hint" onClick={() => window.dispatchEvent(new Event(OPEN_UPDATE))}>
      <Icon name="upload" /> {t("Version {version} ist da", { version: newer.version })}
    </button>
  );
}

/** Was sich geändert hat: der Abschnitt des Changelogs, mit Überschriften, Listen und fetten Stellen. */
function Notes({ text }: { text: string }) {
  const inline = (line: string, key: number) =>
    line.split(/(\*\*[^*]+\*\*|`[^`]+`)/).map((part, i) =>
      part.startsWith("**") ? <strong key={`${key}-${i}`}>{part.slice(2, -2)}</strong>
        : part.startsWith("`") ? <code key={`${key}-${i}`}>{part.slice(1, -1)}</code>
          : part);
  const blocks: React.ReactNode[] = [];
  let items: string[] = [];
  let paragraph: string[] = [];
  const flush = () => {
    if (items.length) blocks.push(<ul key={blocks.length}>{items.map((item, i) => <li key={i}>{inline(item, i)}</li>)}</ul>);
    if (paragraph.length) blocks.push(<p key={blocks.length}>{inline(paragraph.join(" "), 0)}</p>);
    items = [];
    paragraph = [];
  };
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    const heading = /^#+\s+(.*)$/.exec(line);
    if (heading) {
      flush();
      blocks.push(<h4 key={blocks.length}>{heading[1]}</h4>);
    } else if (/^[-*]\s+/.test(line)) {
      if (paragraph.length) flush();
      items.push(line.replace(/^[-*]\s+/, ""));
    } else if (line === "") {
      flush();
    } else if (items.length) {
      items[items.length - 1] += ` ${line}`;
    } else {
      paragraph.push(line);
    }
  }
  flush();
  return <div className="update-notes" aria-label={t("Was ist neu")}>{blocks}</div>;
}

const megabytes = (bytes: number) => (bytes / 1_000_000).toFixed(1);

function UpdateDialog({ found, onClose }: { found: Newer | null; onClose: () => void }) {
  const [now, setNow] = useState<UpdateFound | null>(found);
  const [version, setVersion] = useState("");
  const [error, setError] = useState("");
  const [installing, setInstalling] = useState(false);
  const [progress, setProgress] = useState<UpdateProgress | null>(null);

  useEffect(() => {
    api.appVersion().then(setVersion).catch(() => {});
  }, []);
  useEffect(() => {
    if (found) return;
    let alive = true;
    api.updateCheck().then(
      (result) => {
        if (!alive) return;
        setNow(result);
        setKnown(result.state === "newer" ? result : null);
      },
      (e) => alive && setError(errorText(e)),
    );
    return () => { alive = false; };
  }, [found]);
  useEffect(() => {
    if (!installing || !document.documentElement.classList.contains("native")) return;
    const stop = import("@tauri-apps/api/event").then(({ listen }) => listen<UpdateProgress>("update-progress", (event) => setProgress(event.payload)));
    return () => void stop.then((off) => off()).catch(() => undefined);
  }, [installing]);

  const newer = now?.state === "newer" ? now : null;
  // Während geladen und installiert wird, bleibt der Dialog offen.
  const close = () => { if (!installing) onClose(); };

  async function install() {
    setError("");
    setProgress(null);
    setInstalling(true);
    try {
      await api.updateInstall();
    } catch (e) {
      setError(errorText(e));
    }
    setInstalling(false);
  }

  function skip() {
    if (!newer) return;
    api.updateSkip(newer.version).then(() => { setKnown(null); onClose(); }, (e) => setError(errorText(e)));
  }

  return (
    <Modal
      title={t("Updates")}
      onClose={close}
      footer={
        <>
          {newer && <button onClick={skip} disabled={installing} title={t("Diese Version beim Start nicht mehr melden, bis eine neuere kommt")}>{t("Überspringen")}</button>}
          <button onClick={close} disabled={installing}>{newer ? t("Später") : t("Schließen")}</button>
          {newer && newer.can_install && <button className="primary" onClick={() => void install()} disabled={installing}>{t("Installieren und neu starten")}</button>}
          {newer && !newer.can_install && <button className="primary" onClick={() => void api.openLink("releases").catch((e) => setError(errorText(e)))}>{t("Zur Releases-Seite")}</button>}
        </>
      }
    >
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      {now === null && !error && <Working>{t("Suche nach Updates …")}</Working>}
      {now?.state === "newest" && <p role="status">{version ? t("Lamella {version} ist die neueste Version.", { version }) : t("Du hast die neueste Version.")}</p>}
      {newer && (
        <>
          <p>
            {t("Lamella {version} ist da.", { version: newer.version })}{" "}
            {version && t("Du hast {version}.", { version })}{" "}
            {newer.date && t("Veröffentlicht am {date}.", { date: formatDate(newer.date) })}
          </p>
          {newer.changes_format && (
            <Banner kind="warning">{t("Diese Version ändert, was Lamella speichert und austauscht. Ältere Versionen lesen Pakete, Rückmeldungen und Review-Dateien aus ihr unter Umständen nicht mehr. Im Team sollten alle zur selben Zeit aktualisieren.")}</Banner>
          )}
          {newer.notes && <Notes text={newer.notes} />}
          {newer.can_install ? (
            <More more={t("Die Datei kommt von der Releases-Seite des Projekts auf GitHub. Installiert wird sie nur, wenn ihre Signatur zum Schlüssel passt, der in diese App gebaut ist. Deine Reviews und deine Identität bleiben, wo sie sind.")}>
              {t("Lamella lädt die neue Version, prüft ihre Signatur, ersetzt die App und startet neu.")}
            </More>
          ) : (
            <p className="muted">{WINDOWS
              ? t("Diese Kopie kann sich nicht selbst aktualisieren. Lade den Installer der neuen Version von der Releases-Seite und führe ihn aus.")
              : LINUX
              ? t("Diese Kopie kann sich nicht selbst aktualisieren. Lade die neue Version von der Releases-Seite (AppImage oder .deb) und ersetze die alte.")
              : t("Diese Kopie kann sich nicht selbst aktualisieren. Lade die neue Version von der Releases-Seite und ersetze die App im Ordner „Programme“.")}</p>
          )}
        </>
      )}
      {installing && (
        progress?.is_fetched ? <Working>{t("Installiere …")}</Working>
          : progress && progress.total ? (
            <Working done={progress.done} total={progress.total} count={t("{done} von {total} MB", { done: megabytes(progress.done), total: megabytes(progress.total) })}>{t("Lade die neue Version …")}</Working>
          ) : <Working>{t("Lade die neue Version …")}</Working>
      )}
    </Modal>
  );
}

/** Zeile in „Über Lamella“: Prüfung beim Start ein oder aus, und jetzt suchen. Fehlt, wenn diese Version nicht sucht (Dev-App). */
export function UpdateRow() {
  const settings = useSettings();
  const [asks, setAsks] = useState(false);
  useEffect(() => {
    api.updateAsks().then(setAsks).catch(() => {});
  }, []);
  if (!asks) return null;
  return (
    <Row>
      <label>
        {t("Beim Start nach Updates suchen")}
        <small>{t("Ein Abruf einer Datei bei GitHub. Die App sendet dabei nichts über sich oder deine Reviews.")}</small>
      </label>
      <span className="inline-actions">
        <button onClick={() => window.dispatchEvent(new Event(OPEN_UPDATE))}>{t("Jetzt suchen")}</button>
        <input type="checkbox" className="switch" aria-label={t("Beim Start nach Updates suchen")} checked={settings.update_check} onChange={(e) => void saveSettings({ update_check: e.target.checked })} />
      </span>
    </Row>
  );
}
