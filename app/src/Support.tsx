// Unterstützen und Nachlesen: die Gruppe „Über Lamella“ in den Einstellungen und die Frage auf der Übersicht.
// Die App öffnet nur feste Ziele im Browser (`link_open`); sie sendet selbst nichts.

import React, { useEffect, useState } from "react";

import { api, errorText, LinkTarget } from "./api";
import { t } from "./i18n";
import { Banner, Group, Modal, Row } from "./ui";
import { UpdateRow } from "./Update";
import { usageAsks, UsageRow } from "./Usage";

/** Ereignis, mit dem ein anderer Teil der Oberfläche den Dialog „Fehler melden“ öffnet. */
export const OPEN_FEEDBACK = "lamella-feedback";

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
    if (what === "feedback") window.dispatchEvent(new Event(OPEN_FEEDBACK));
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
      more={t("Lamella ist freie Software unter der MIT-Lizenz und wird neben der Forschung entwickelt. Fehler und Wünsche gehen über „Fehler melden“ in der Seitenleiste an die Entwicklung.")}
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
          {t("Unterstützen")}
          <small>{t("Wenn dir Lamella hilft: Ein Kaffee oder ein Stern auf GitHub helfen der Entwicklung.")}</small>
        </label>
        <span className="inline-actions">
        <button onClick={() => support("star")}>{t("Stern auf GitHub")}</button>
        <button onClick={() => support("coffee")}>{t("Einen Kaffee spendieren")}</button>
        </span>
      </Row>
    </Group>
  );
}
