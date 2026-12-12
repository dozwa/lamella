// Rückmeldung an die Entwicklung: Fehler melden oder Funktion wünschen. Der Knopf steht in der Seitenleiste
// und damit auf jeder Seite. Der Dialog stellt ein paar Fragen und übergibt Titel und Text dem Rust-Teil
// (`feedback_open`), der einen Entwurf im Mailprogramm oder das ausgefüllte Issue-Formular auf GitHub öffnet.
// Die App sendet nichts selbst; abgeschickt wird dort.

import React, { useEffect, useState } from "react";
import { useLocation } from "react-router-dom";

import { save } from "@tauri-apps/plugin-dialog";

import { api, errorText } from "./api";
import { t } from "./i18n";
import { LINUX, WINDOWS } from "./platform";
import { inFolder, useSettings } from "./settings";
import { OPEN_FEEDBACK } from "./Support";
import { Banner, Icon, Modal, Segmented, Why } from "./ui";

type Kind = "bug" | "feature";
type Channel = "email" | "github";

/** Die Fragen je Art der Rückmeldung; die erste braucht eine Antwort. */
const QUESTIONS: Record<Kind, { key: string; label: string; hint: string }[]> = {
  bug: [
    { key: "what", label: t("Was ist kaputt?"), hint: t("Was siehst du, und was stimmt daran nicht?") },
    { key: "steps", label: t("Wie bist du vorgegangen?"), hint: t("Schritt für Schritt, bis der Fehler auftritt.") },
    { key: "expected", label: t("Was hast du erwartet?"), hint: "" },
    { key: "impact", label: t("Welche Auswirkungen hat das?"), hint: t("Kannst du weiterarbeiten? Sind Daten betroffen?") },
  ],
  feature: [
    { key: "what", label: t("Was wünschst du dir?"), hint: "" },
    { key: "why", label: t("Wobei würde es dir helfen?"), hint: "" },
    { key: "now", label: t("Wie behilfst du dir bisher?"), hint: "" },
  ],
};

const KINDS: { value: Kind; label: string }[] = [{ value: "bug", label: t("Fehler") }, { value: "feature", label: t("Wunsch") }];
const CHANNELS: { value: Channel; label: string }[] = [{ value: "email", label: t("E-Mail") }, { value: "github", label: "GitHub" }];

/** Wie weit das angehängte Protokoll zurückreicht, und wie viel davon höchstens in den Text passt: Der ganze Text
 * geht als Adresse an Mailprogramm oder Browser, und die hat eine Grenze (`feedback.rs`). */
const LOG_MINUTES = 30;
const LONGEST_BODY = 4000;
const LONGEST_LOG = 2500;

/** Die neuesten Zeilen, die in `room` Zeichen passen. */
function fitted(log: string, room: number): string {
  const lines = log.split("\n");
  const kept: string[] = [];
  let used = 0;
  for (let i = lines.length - 1; i >= 0; i--) {
    if (used + lines[i].length + 1 > room) break;
    kept.unshift(lines[i]);
    used += lines[i].length + 1;
  }
  return kept.join("\n");
}

const EMPTY = { kind: "bug" as Kind, channel: "email" as Channel, title: "", answers: {} as Record<string, string> };

/** Die offene Seite ohne Kennungen: Sie sagen der Entwicklung nichts und gehören nicht in ein öffentliches Issue. */
function pageOf(pathname: string, search: string): string {
  const path = pathname.replace(/[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}/gi, ":id");
  const tab = new URLSearchParams(search).get("tab");
  return tab ? `${path}?tab=${tab}` : path;
}

export function FeedbackButton() {
  const location = useLocation();
  const [open, setOpen] = useState(false);
  // Der Entwurf bleibt erhalten, wenn der Dialog versehentlich zugeht; erst nach dem Übergeben wird er geleert.
  const [draft, setDraft] = useState(EMPTY);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [sent, setSent] = useState(false);
  const keepsLog = useSettings().diagnostics;
  // Das Protokoll der letzten Minuten, wenn die Person es anhängen will; sie sieht es vorher.
  const [log, setLog] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);

  // Die Bitte um Unterstützung und „Über Lamella“ öffnen diesen Dialog über ein Ereignis, auf Wunsch mit der Art.
  useEffect(() => {
    const onOpen = (event: Event) => {
      const kind = (event as CustomEvent<Kind | undefined>).detail;
      if (kind === "bug" || kind === "feature") setDraft((draft) => ({ ...draft, kind }));
      setOpen(true);
    };
    window.addEventListener(OPEN_FEEDBACK, onOpen);
    return () => window.removeEventListener(OPEN_FEEDBACK, onOpen);
  }, []);

  const page = pageOf(location.pathname, location.search);
  const questions = QUESTIONS[draft.kind];
  const answer = (key: string) => draft.answers[`${draft.kind}.${key}`] ?? "";
  const ready = draft.title.trim() !== "" && answer(questions[0].key).trim() !== "";

  async function addLog(wanted: boolean) {
    setLog(null);
    if (!wanted) return;
    try {
      setLog(await api.diagnosticsRecent(LOG_MINUTES));
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function saveLog() {
    setError("");
    try {
      const path = await save({ defaultPath: await inFolder("export", "lamella-protokoll.txt"), filters: [{ name: t("Text"), extensions: ["txt"] }] });
      if (!path) return;
      await api.diagnosticsSave(path, LOG_MINUTES);
      setSaved(true);
    } catch (e) {
      setError(errorText(e));
    }
  }

  function close() {
    setOpen(false);
    setError("");
    setSaved(false);
    if (sent) {
      setSent(false);
      setDraft({ ...EMPTY, channel: draft.channel });
    }
  }

  async function send() {
    const parts = questions
      .filter((q) => answer(q.key).trim() !== "")
      .map((q) => `## ${q.label}\n${answer(q.key).trim()}`);
    parts.push(`${t("Seite")}: ${page}`);
    if (log !== null) {
      // die Überschrift auf Englisch: Gelesen wird das Protokoll von der Entwicklung
      const heading = `--- Technical log, last ${LOG_MINUTES} minutes ---`;
      const room = Math.min(LONGEST_LOG, LONGEST_BODY - parts.join("\n\n").length - heading.length - 8);
      parts.push(`${heading}\n${fitted(log, room) || "(nothing was recorded)"}`);
    }
    setBusy(true);
    setError("");
    try {
      await api.openFeedback(draft.channel, draft.kind, draft.title, parts.join("\n\n"));
      setSent(true);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const footer = sent ? (
    <>
      <button onClick={() => setSent(false)}>{t("Zurück zum Text")}</button>
      <button className="primary" onClick={close}>{t("Schließen")}</button>
    </>
  ) : (
    <>
      <button onClick={close}>{t("Abbrechen")}</button>
      <Why when={!ready}>{t("Titel und die erste Antwort fehlen noch.")}</Why>
        <button className="primary" disabled={!ready || busy} onClick={send}>
        {draft.channel === "email" ? t("Weiter zum Mailprogramm") : t("Weiter zu GitHub")}
      </button>
    </>
  );

  return (
    <>
      <button className="nav-item" onClick={() => setOpen(true)} title={t("Fehler melden oder Funktion wünschen")}>
        <Icon name="chat" /> {t("Fehler melden")}
      </button>
      {open && (
        <Modal title={t("Rückmeldung an die Entwicklung")} onClose={close} footer={footer}>
          {sent ? (
            <p>
              {draft.channel === "email"
                ? t("Der Entwurf liegt in deinem Mailprogramm. Gesendet ist er erst, wenn du ihn dort abschickst.")
                : t("Das ausgefüllte Formular ist im Browser offen. Angelegt ist das Issue erst, wenn du es dort abschickst.")}
            </p>
          ) : (
            <div className="feedback">
              <div className="feedback-choice">
                <Segmented value={draft.kind} options={KINDS} onChange={(kind) => setDraft({ ...draft, kind })} label={t("Art der Rückmeldung")} />
                <span className="muted">{t("senden über")}</span>
                <Segmented value={draft.channel} options={CHANNELS} onChange={(channel) => setDraft({ ...draft, channel })} label={t("Weg der Rückmeldung")} />
              </div>
              <label>
                <span>{t("Kurz in einem Satz")}</span>
                <input value={draft.title} maxLength={200} autoFocus onChange={(e) => setDraft({ ...draft, title: e.target.value })} />
              </label>
              {questions.map((q, i) => (
                <label key={`${draft.kind}.${q.key}`}>
                  <span>{q.label}{i > 0 && <small> {t("(freiwillig)")}</small>}</span>
                  <textarea
                    rows={i === 0 ? 3 : 2}
                    maxLength={900}
                    placeholder={q.hint}
                    value={answer(q.key)}
                    onChange={(e) => setDraft({ ...draft, answers: { ...draft.answers, [`${draft.kind}.${q.key}`]: e.target.value } })}
                  />
                </label>
              ))}
              <label className="feedback-log">
                <input type="checkbox" checked={log !== null} disabled={!keepsLog} onChange={(e) => void addLog(e.target.checked)} />
                <span>
                  {t("Das technische Protokoll der letzten {minutes} Minuten anhängen", { minutes: LOG_MINUTES })}
                  <small>
                    {keepsLog
                      ? t("Es zeigt der Entwicklung, was vor dem Fehler geschah; Pfade, Namen, Titel und Schlüssel stehen nicht darin. Passt es nicht ganz in den Text, kommen die neuesten Zeilen hinein.")
                      : t("Das technische Protokoll ist ausgeschaltet (Einstellungen, Über Lamella), es gibt also nichts anzuhängen.")}
                  </small>
                </span>
              </label>
              {log !== null && <textarea className="feedback-log-text" readOnly rows={6} value={log || t("(Nichts notiert.)")} aria-label={t("Technisches Protokoll")} />}
              {log !== null && (
                <p className="muted">
                  {t("Für eine E-Mail mit dem ganzen Protokoll:")}{" "}
                  <button type="button" className="link" onClick={() => void saveLog()}>{t("Als Datei speichern …")}</button>
                  {saved && <> {t("Gespeichert. Häng die Datei selbst an.")}</>}
                </p>
              )}
              {error && <Banner kind="error">{error}</Banner>}
              <p className="muted">
                {draft.channel === "email"
                  ? t("Es öffnet sich ein Entwurf in deinem Mailprogramm; dort kannst du auch ein Bildschirmfoto anhängen.")
                  : t("Es öffnet sich das Formular für ein neues Issue; du brauchst ein Konto bei GitHub. Issues sind öffentlich: Schreib nichts hinein, was im Review vertraulich ist.")}
                {" "}
                {WINDOWS
                  ? t("Angehängt werden die offene Seite ({page}) und die Versionen von App und Windows, sonst nichts aus deinen Reviews.", { page })
                  : LINUX
                  ? t("Angehängt werden die offene Seite ({page}) und die Versionen von App und Linux, sonst nichts aus deinen Reviews.", { page })
                  : t("Angehängt werden die offene Seite ({page}) und die Versionen von App und macOS, sonst nichts aus deinen Reviews.", { page })}
              </p>
            </div>
          )}
        </Modal>
      )}
    </>
  );
}
