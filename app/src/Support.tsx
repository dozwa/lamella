// Unterstützen und Nachlesen: die Gruppe „Über Lamella“ in den Einstellungen und die Frage auf der Übersicht.
// Die App öffnet nur feste Ziele im Browser (`link_open`); sie sendet selbst nichts.

import React, { useEffect, useState } from "react";

import { api, errorText, LinkTarget } from "./api";
import { t } from "./i18n";
import { saveSettings, useSettings } from "./settings";
import { Banner, Confirmed, Group, Modal, More, Row } from "./ui";
import { UpdateRow } from "./Update";
import { usageAsks, UsageRow } from "./Usage";

/** Ereignis, mit dem ein anderer Teil der Oberfläche den Dialog „Fehler melden“ öffnet; `detail` ist die Art
 * („bug“ oder „feature“), ohne sie bleibt die zuletzt gewählte. */
export const OPEN_FEEDBACK = "lamella-feedback";
const openFeedback = (kind?: "bug" | "feature") => window.dispatchEvent(new CustomEvent(OPEN_FEEDBACK, { detail: kind }));

/** Ob die Frage bei diesem Start schon gestellt wurde: Der Zähler im Kern zählt Starts, nicht Besuche der Übersicht. */
let counted: Promise<boolean> | null = null;
const supportDue = () => (counted ??= api.supportDue().catch(() => false));

/** Fragt bei jedem zehnten Start einmal nach Kaffee, Rückmeldung oder Stern. Nur auf der Übersicht, nie in der Arbeit. */
export function SupportPrompt() {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    let alive = true;
    // Fragt die App bei diesem Start nach dem Lebenszeichen, wartet die Bitte auf einen anderen Start.
    Promise.all([supportDue(), usageAsks()]).then(([due, usage]) => {
      if (alive && due && !usage) setOpen(true);
    });
    return () => { alive = false; };
  }, []);
  if (!open) return null;

  function answer(what: "coffee" | "feedback" | "star" | "later") {
    setOpen(false);
    counted = Promise.resolve(false);
    void api.supportAnswered(what).catch(() => {});
    if (what === "coffee" || what === "star") void api.openLink(what).catch(() => {});
    if (what === "feedback") openFeedback("feature");
  }

  return (
    <Modal
      title={t("Hilft dir Lamella?")}
      onClose={() => answer("later")}
      footer={
        <>
          <button onClick={() => answer("later")}>{t("Später")}</button>
          <button className="primary" onClick={() => answer("coffee")}>{t("Einen Kaffee spendieren")}</button>
        </>
      }
    >
      <p>{t("Lamella ist frei und wird neben der Forschung entwickelt. Ein Kaffee, eine Rückmeldung oder ein Stern auf GitHub helfen, dass es weitergeht.")}</p>
      <p className="support-other">
        <button onClick={() => answer("feedback")}>{t("Rückmeldung geben")}</button>
        <button onClick={() => answer("star")}>{t("Stern auf GitHub")}</button>
      </p>
      <p className="muted">{t("Die App fragt selten und nur hier auf der Übersicht. Sie öffnet dafür den Browser und sendet selbst nichts.")}</p>
    </Modal>
  );
}

/** „Über Lamella“ am Ende der Programmeinstellungen: Version, Handbuch, Rechtstexte, Unterstützen. */
export function AboutGroup() {
  const [version, setVersion] = useState("");
  const [error, setError] = useState("");
  useEffect(() => {
    api.appVersion().then(setVersion).catch(() => {});
  }, []);
  const open = (which: LinkTarget) => {
    setError("");
    api.openLink(which).catch((e) => setError(errorText(e)));
  };
  const support = (what: "coffee" | "star") => {
    void api.supportAnswered(what).catch(() => {});
    open(what);
  };

  return (
    <Group
      title={t("Über Lamella")}
      footer={t("Handbuch, Rechtstexte und Unterstützen öffnen eine Seite im Browser. Die App selbst sendet dabei nichts.")}
      more={t("Lamella ist freie Software unter der MIT-Lizenz und wird neben der Forschung entwickelt. Fehler und Wünsche gehen auch über „Fehler melden“ in der Seitenleiste an die Entwicklung.")}
    >
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      <Row>
        <label>
          {version ? t("Lamella {version}", { version }) : "Lamella"}
          <small>{t("Screening für Scoping und Systematic Reviews. Ohne Server, ohne Konto.")}</small>
        </label>
        <span className="inline-actions">
        <button onClick={() => open("guide")}>{t("Handbuch")}</button>
        </span>
      </Row>
      <UpdateRow />
      <UsageRow />
      <DiagnosticsRow />
      <Row>
        <label>
          {t("Datenschutz und Bedingungen")}
          <small>{t("Was die App wohin sendet und zu welchen Bedingungen sie genutzt wird.")}</small>
        </label>
        <span className="inline-actions">
        <button onClick={() => open("privacy")}>{t("Datenschutzerklärung")}</button>
        <button onClick={() => open("terms")}>{t("Nutzungsbedingungen")}</button>
        </span>
      </Row>
      <Row>
        <label>
          {t("Rückmeldung")}
          <small>{t("Fehler und Wünsche gehen als E-Mail oder Issue an die Entwicklung; das technische Protokoll kannst du anhängen.")}</small>
        </label>
        <span className="inline-actions">
        <button onClick={() => openFeedback("bug")}>{t("Fehler melden …")}</button>
        <button onClick={() => openFeedback("feature")}>{t("Funktion wünschen …")}</button>
        </span>
      </Row>
      <Row>
        <label>
          {t("Unterstützen")}
          <small>{t("Wenn dir Lamella hilft: Ein Kaffee oder ein Stern auf GitHub helfen, dass es weitergeht.")}</small>
        </label>
        <span className="inline-actions">
        <button onClick={() => support("coffee")}>{t("Einen Kaffee spendieren")}</button>
        <button onClick={() => support("star")}>{t("Stern auf GitHub")}</button>
        </span>
      </Row>
    </Group>
  );
}

/** Zeile in „Über Lamella“: das technische Protokoll ein- und ausschalten und löschen. */
function DiagnosticsRow() {
  const settings = useSettings();
  const [deleted, setDeleted] = useState(false);
  const [error, setError] = useState("");
  return (
    <>
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      <Row>
        <label>
          {t("Technisches Protokoll führen")}
          <More as="small" more={t("Es notiert, welche Befehle und Seiten benutzt wurden, wie lange sie dauerten und was fehlschlug, mit der Fehlermeldung. Daraus herausgenommen werden Pfade, Dateinamen, Adressen, alles in Anführungszeichen und alles, was wie ein Schlüssel aussieht. Es liegt als „diagnostics.log“ im Datenordner der App und verlässt den Computer nur, wenn du es selbst einer Fehlermeldung anhängst.")}>
            {t("Ein Protokoll, um Fehler zu finden. Nie notiert es Titel, Abstracts, Entscheidungen, Namen, Dateinamen, Adressen oder Schlüssel.")}
          </More>
        </label>
        <span className="inline-actions">
          {deleted && <Confirmed onGone={() => setDeleted(false)}>{t("Gelöscht.")}</Confirmed>}
          <button onClick={() => api.diagnosticsClear().then(() => setDeleted(true), (e) => setError(errorText(e)))}>{t("Protokoll löschen")}</button>
          <input type="checkbox" className="switch" aria-label={t("Technisches Protokoll führen")} checked={settings.diagnostics} onChange={(e) => void saveSettings({ diagnostics: e.target.checked })} />
        </span>
      </Row>
    </>
  );
}
