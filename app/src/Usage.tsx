// Nutzungszahlen (`usage.rs`), in drei getrennten Stufen: die einmalige Frage auf der Übersicht, die Schalter in
// „Über Lamella“ und das Melden gezeigter Bereiche. Gesendet wird nur mit Einwilligung und nur, wenn diese Version
// einen Dienst kennt; sonst erscheint hier nichts.

import React, { useEffect, useState } from "react";
import { useLocation } from "react-router-dom";

import { api, errorText, UsageConsents, UsageState } from "./api";
import { seeView } from "./diagnostics";
import { t } from "./i18n";
import { Banner, Modal, Row } from "./ui";

/** Ob bei diesem Start gefragt wird; die Bitte um Unterstützung wartet dann bis zu einem anderen Start. */
let pending: Promise<boolean> | null = null;
export const usageAsks = () =>
  (pending ??= api.usageGet().then((u) => u.offered && !u.asked).catch(() => false));

const NOTHING: UsageConsents = { ping: false, figures: false, features: false };

/** Die drei Teile, je mit dem, was er sendet. */
const PARTS: { key: keyof UsageConsents; label: string; what: string }[] = [
  {
    key: "ping",
    label: t("Ein Lebenszeichen bei jedem Start"),
    what: t("Eine Zufallsnummer dieser Installation, die Version der App und die Art des Systems. Nichts, was aus deinem Namen oder deinem Computer abgeleitet ist."),
  },
  {
    key: "figures",
    label: t("Zusätzlich: die Zahlen jeder Sitzung, beim Schließen"),
    what: t("Wie lange Lamella geöffnet war, wie viele Anfragen an welche Art von KI und welches Modell gingen, wie viele Reviews geöffnet und wie viele Entscheidungen getroffen wurden. Nie Titel, Abstracts, Notizen, Namen oder Schlüssel."),
  },
  {
    key: "features",
    label: t("Zusätzlich: welche Funktionen benutzt werden, beim Schließen"),
    what: t("Wie oft jede Funktion benutzt wurde, solange Lamella offen war: welche Bereiche und Seiten gezeigt wurden, der Fokusmodus, Befehle wie Importieren, Abstimmen, Exportieren. Gezählt unter festen Namen, die Lamella seinen Funktionen gibt; nie ein Inhalt."),
  },
];

/** Die drei Nachrichten, wie sie jetzt gesendet würden. */
function Sent({ usage }: { usage: UsageState }) {
  const titles = [t("Beim Start"), t("Beim Schließen: die Sitzung bisher"), t("Beim Schließen: die benutzten Funktionen bisher")];
  return (
    <div className="usage-sent">
      <p className="hint">{t("Genau das wird gesendet, verschlüsselt für den Server:")}</p>
      {usage.messages.map((message, i) => (
        <label key={i} className="field">
          <span>{titles[i]}</span>
          <textarea className="usage-message" readOnly rows={Math.min(12, message.split("\n").length)} value={message} />
        </label>
      ))}
    </div>
  );
}

/** Die drei Haken, jeder für sich, mit dem, was er sendet. Dient der Frage und den Einstellungen. */
export function UsageChoice({ usage, chosen, onChange }: {
  usage: UsageState;
  chosen: UsageConsents;
  onChange: (chosen: UsageConsents) => void;
}) {
  const [showing, setShowing] = useState(false);
  return (
    <>
      <div className="examples usage-parts">
        {PARTS.map((part) => (
          <label key={part.key} className="example">
            <input type="checkbox" checked={chosen[part.key]} onChange={(e) => onChange({ ...chosen, [part.key]: e.target.checked })} />
            <span>
              <strong>{part.label}</strong>
              <small>{part.what}</small>
            </span>
          </label>
        ))}
      </div>
      <p className="hint">{t("Der Entwickler kann nicht erkennen, von wem diese Zahlen stammen: Sie tragen eine Zufallsnummer, die nur auf deinem Computer steht. Der Dienst speichert keine Internetadresse.")}</p>
      <p className="usage-links">
        <button type="button" className="link" aria-expanded={showing} onClick={() => setShowing(!showing)}>
          {showing ? t("Ausblenden, was gesendet würde") : t("Zeigen, was gesendet würde")}
        </button>
        <button type="button" className="link" onClick={() => void api.openLink("privacy").catch(() => {})}>{t("Datenschutzerklärung")}</button>
      </p>
      {showing && <Sent usage={usage} />}
    </>
  );
}

/** Fragt einmal, ob Lamella Nutzungszahlen senden darf, für jeden der drei Teile getrennt. Nichts ist vorgewählt;
 * wer schon einmal gefragt wurde, findet seine frühere Antwort so, wie er sie gab. Schließen heißt: nichts senden. */
export function UsagePrompt() {
  const [usage, setUsage] = useState<UsageState | null>(null);
  const [chosen, setChosen] = useState<UsageConsents>(NOTHING);
  useEffect(() => {
    let alive = true;
    usageAsks().then((asks) => {
      if (asks) api.usageGet().then((u) => {
        if (!alive) return;
        setUsage(u);
        setChosen(u.consents);
      }).catch(() => {});
    });
    return () => { alive = false; };
  }, []);
  if (!usage) return null;

  function decide(consents: UsageConsents) {
    setUsage(null);
    pending = Promise.resolve(false);
    void api.usageDecide(consents).catch(() => {});
  }
  const any = chosen.ping || chosen.figures || chosen.features;

  return (
    <Modal
      title={t("Darf Lamella zählen, dass und wie es benutzt wird?")}
      onClose={() => decide(NOTHING)}
      footer={
        <>
          <button onClick={() => decide(NOTHING)}>{t("Nichts senden")}</button>
          <button className="primary" disabled={!any} onClick={() => decide(chosen)}>{t("In das Angekreuzte einwilligen")}</button>
        </>
      }
    >
      <p>{t("Lamella ist kostenlos und sendet nichts über dich an den Entwickler, es sei denn, du willigst hier ein. Was du erlaubst, hilft der Entwicklung sehr: Es zeigt, ob sich die Arbeit lohnt und welche Funktionen gebraucht werden. Jeder Teil ist deine Entscheidung, und ein Nein ändert nichts an dem, was Lamella kann.")}</p>
      <UsageChoice usage={usage} chosen={chosen} onChange={setChosen} />
      <p className="hint">{t("Du kannst das jederzeit in den Einstellungen unter „Über Lamella“ ändern.")}</p>
    </Modal>
  );
}

/** Zeile in „Über Lamella“: die drei Einwilligungen, was gesendet wird und die Nummer. Fehlt, wenn diese Version nichts sendet. */
export function UsageRow() {
  const [usage, setUsage] = useState<UsageState | null>(null);
  const [error, setError] = useState("");
  const [open, setOpen] = useState(false);
  useEffect(() => {
    api.usageGet().then(setUsage).catch(() => {});
  }, []);
  if (!usage?.offered) return null;

  function decide(consents: UsageConsents) {
    setError("");
    pending = Promise.resolve(false);
    api.usageDecide(consents).then(setUsage).catch((e) => setError(errorText(e)));
  }
  const { ping, figures, features } = usage.consents;

  return (
    <>
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      <Row>
        <label>
          {t("Nutzungszahlen")}
          <small>
            {ping || figures || features
              ? t("Eingewilligt in: {parts}. Nummer dieser Installation: {id}. Mit ihr lässt sich das Gesendete löschen lassen.", {
                  parts: PARTS.filter((part) => usage.consents[part.key]).map((part) => SHORT[part.key]).join(", "),
                  id: usage.installation,
                })
              : t("Aus. Lamella sendet nichts an den Entwickler.")}
          </small>
        </label>
        <span className="inline-actions">
          <button aria-expanded={open} onClick={() => setOpen(!open)}>{open ? t("Fertig") : t("Ändern …")}</button>
        </span>
      </Row>
      {open && (
        <div className="usage-choice">
          <UsageChoice usage={usage} chosen={usage.consents} onChange={decide} />
        </div>
      )}
    </>
  );
}

const SHORT: Record<keyof UsageConsents, string> = {
  ping: t("Lebenszeichen beim Start"),
  figures: t("Zahlen jeder Sitzung"),
  features: t("benutzte Funktionen"),
};

/** Was ein Pfad der App als Funktion heißt (`usage.rs`, `FEATURES`): die Seite und, in einem Review, der Bereich. */
export function seenName(pathname: string, search: string): string | null {
  const parts = pathname.split("/").filter(Boolean);
  if (parts.length === 0) return "tab:home";
  if (parts[0] === "archiv") return "tab:archive";
  if (parts[0] === "neu") return "tab:newReview";
  if (parts[0] === "settings") return "tab:programSettings";
  if (parts[0] !== "reviews") return null;
  if (parts.length === 2) return `tab:${new URLSearchParams(search).get("tab") ?? "overview"}`;
  if (parts[2] === "setup") return "tab:setup";
  if (parts[2] === "stages") return parts[4] === "screen" ? "tab:screening" : "tab:stage";
  if (parts[2] === "forms") return parts.length > 4 ? "tab:formEntry" : "tab:formStage";
  return null;
}

/** Meldet jede gezeigte Seite und jeden Bereich eines Reviews: den Nutzungszahlen (gezählt wird nur, was auf der
 * Liste steht, gesendet nur mit Einwilligung) und dem technischen Protokoll. */
export function UsageSeen() {
  const location = useLocation();
  const name = seenName(location.pathname, location.search);
  useEffect(() => {
    if (!name) return;
    void api.usageSeen(name).catch(() => {});
    seeView(name);
  }, [name]);
  return null;
}
