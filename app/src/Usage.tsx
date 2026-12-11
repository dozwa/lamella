// Das Lebenszeichen beim Start (`usage.rs`): die einmalige Frage auf der Übersicht und die Zeile in „Über Lamella“.
// Gesendet wird nur mit Einwilligung und nur, wenn diese Version einen Dienst kennt; sonst erscheint hier nichts.

import React, { useEffect, useState } from "react";

import { api, errorText, UsageState } from "./api";
import { t } from "./i18n";
import { Banner, Modal, More, Row } from "./ui";

/** Ob bei diesem Start gefragt wird; die Bitte um Unterstützung wartet dann bis zu einem anderen Start. */
let pending: Promise<boolean> | null = null;
export const usageAsks = () =>
  (pending ??= api.usageGet().then((u) => u.offered && !u.asked).catch(() => false));

/** Die Nachricht in einer Zeile; steht hinter „Mehr“, also innerhalb eines Absatzes. */
function Sent({ usage }: { usage: UsageState }) {
  let line = usage.message;
  try { line = JSON.stringify(JSON.parse(usage.message)); } catch { /* wie sie kam */ }
  return (
    <span className="usage-sent">
      {t("Genau das wird gesendet, verschlüsselt für den Server:")} <code className="usage-message">{line}</code>
    </span>
  );
}

/** Fragt einmal, ob Lamella beim Start ein Lebenszeichen senden darf. Nichts ist vorgewählt, beide Knöpfe wiegen
 * gleich (kein gefüllter, keine Eingabetaste); Schließen heißt Nein. */
export function UsagePrompt() {
  const [usage, setUsage] = useState<UsageState | null>(null);
  useEffect(() => {
    let alive = true;
    usageAsks().then((asks) => {
      if (asks) api.usageGet().then((u) => alive && setUsage(u)).catch(() => {});
    });
    return () => { alive = false; };
  }, []);
  if (!usage) return null;

  function decide(agree: boolean) {
    setUsage(null);
    pending = Promise.resolve(false);
    void api.usageDecide(agree).catch(() => {});
  }

  return (
    <Modal
      title={t("Darf Lamella zählen, dass es benutzt wird?")}
      onClose={() => decide(false)}
      footer={
        <>
          <button onClick={() => decide(false)}>{t("Nein, danke")}</button>
          <button onClick={() => decide(true)}>{t("Ja, einverstanden")}</button>
        </>
      }
    >
      <p>{t("Wenn du einwilligst, sendet Lamella bei jedem Start ein kurzes Lebenszeichen an den Server des Entwicklers: eine Zufallsnummer dieser Installation, die Version der App und die Art des Systems. Nichts über dich, deine Reviews oder deine Dateien.")}</p>
      <p>{t("So sieht die Entwicklung, ob und wie viel Lamella genutzt wird. Ein Nein ändert nichts an dem, was Lamella kann, und du kannst es jederzeit in den Einstellungen unter „Über Lamella“ ändern.")}</p>
      <More more={<Sent usage={usage} />}>
        {t("Mehr dazu in der")}{" "}
        <button type="button" className="link" onClick={() => void api.openLink("privacy").catch(() => {})}>{t("Datenschutzerklärung")}</button>.
      </More>
    </Modal>
  );
}

/** Zeile in „Über Lamella“: Einwilligung ein oder aus, was gesendet wird und die Nummer. Fehlt, wenn diese Version nichts sendet. */
export function UsageRow() {
  const [usage, setUsage] = useState<UsageState | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    api.usageGet().then(setUsage).catch(() => {});
  }, []);
  if (!usage?.offered) return null;

  function decide(agree: boolean) {
    setError("");
    pending = Promise.resolve(false);
    api.usageDecide(agree).then(setUsage).catch((e) => setError(errorText(e)));
  }

  return (
    <>
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      <Row>
        <label>
          {t("Lebenszeichen beim Start")}
          <More as="small" more={<Sent usage={usage} />}>
            {usage.agreed
              ? t("Eingewilligt. Nummer dieser Installation: {id}. Mit ihr lässt sich das Gesendete löschen lassen.", { id: usage.installation })
              : t("Aus. Lamella sendet nichts an den Entwickler.")}
          </More>
        </label>
        <span className="inline-actions">
          <input type="checkbox" className="switch" aria-label={t("Lebenszeichen beim Start")} checked={usage.agreed} onChange={(e) => decide(e.target.checked)} />
        </span>
      </Row>
    </>
  );
}
