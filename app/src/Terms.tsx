// Die Nutzungsbedingungen beim ersten Start und wieder, wenn sie oder die Datenschutzerklärung sich mit einer neuen
// Version geändert haben (`terms.rs`). Weiter geht es nur mit einem eigenen Haken; der andere Weg beendet die App.
// Das ist keine Einwilligung in Nutzungszahlen: Danach wird gesondert gefragt (`Usage.tsx`).

import React, { useEffect, useState } from "react";

import { api, errorText } from "./api";
import { language, t } from "./i18n";
import { Banner } from "./ui";

/** Fett und Code in einer Zeile; ein Link bleibt Text, damit aus dem Dialog nichts geöffnet wird. */
function inline(text: string): React.ReactNode[] {
  const plain = text.replace(/\[([^\]]+)\]\([^)]*\)/g, "$1").replace(/\\$/, "");
  return plain.split(/(\*\*[^*]+\*\*|`[^`]+`)/g).map((part, i) =>
    part.startsWith("**") && part.endsWith("**") ? <strong key={i}>{part.slice(2, -2)}</strong>
      : part.startsWith("`") && part.endsWith("`") ? <code key={i}>{part.slice(1, -1)}</code>
      : part,
  );
}

/** Die Rechtstexte als einfaches Markdown: Überschriften, Absätze, Listen und Tabellen (als Zeilen). */
export function LegalText({ text }: { text: string }) {
  const blocks = text.replace(/\r/g, "").split(/\n\s*\n/);
  return (
    <>
      {blocks.map((block, i) => {
        const lines = block.split("\n").filter((line) => line.trim() !== "");
        if (lines.length === 0) return null;
        const heading = /^(#{1,4})\s+(.*)$/.exec(lines[0]);
        if (heading && lines.length === 1) {
          const level = heading[1].length;
          return level <= 1 ? <h3 key={i}>{inline(heading[2])}</h3> : <h4 key={i}>{inline(heading[2])}</h4>;
        }
        if (lines.every((line) => line.startsWith("|"))) {
          const rows = lines.filter((line) => !/^\|[\s|:-]+\|$/.test(line)).map((line) => line.slice(1, -1).split("|").map((cell) => cell.trim()));
          return (
            <table key={i} className="legal-table">
              <tbody>{rows.map((cells, r) => <tr key={r}>{cells.map((cell, c) => (r === 0 ? <th key={c}>{inline(cell)}</th> : <td key={c}>{inline(cell)}</td>))}</tr>)}</tbody>
            </table>
          );
        }
        if (/^\s*[-*]\s/.test(lines[0])) {
          const items: string[] = [];
          for (const line of lines) {
            if (/^\s*[-*]\s/.test(line)) items.push(line.replace(/^\s*[-*]\s+/, ""));
            else items[items.length - 1] += " " + line.trim();
          }
          return <ul key={i}>{items.map((item, n) => <li key={n}>{inline(item)}</li>)}</ul>;
        }
        return <p key={i}>{lines.map((line, n) => <React.Fragment key={n}>{n > 0 && (lines[n - 1].endsWith("\\") ? <br /> : " ")}{inline(line.trim())}</React.Fragment>)}</p>;
      })}
    </>
  );
}

/** Der Bildschirm vor allem anderen, solange den Bedingungen nicht zugestimmt ist. */
export function TermsScreen({ change, onAgreed }: { change: boolean; onAgreed: () => void }) {
  const [texts, setTexts] = useState<[string, string] | null>(null);
  const [reading, setReading] = useState<0 | 1>(0);
  const [ticked, setTicked] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    api.termsText(language).then(setTexts).catch((e) => setError(errorText(e)));
  }, []);

  function agree() {
    setBusy(true);
    setError("");
    api.termsAgree().then(onAgreed, (e) => {
      setError(errorText(e));
      setBusy(false);
    });
  }

  return (
    <div className="setup" data-tauri-drag-region>
      <div className="setup-card terms-card">
        <img className="setup-logo" src="/logo.png" alt="" />
        <h1>{t("Nutzungsbedingungen und Datenschutz")}</h1>
        <p>
          {change
            ? t("Diese Version von Lamella bringt geänderte Nutzungsbedingungen oder eine geänderte Datenschutzerklärung mit. Bitte lies sie noch einmal; Lamella arbeitet weiter, wenn du zustimmst.")
            : t("Bevor du anfängst: die Bedingungen, unter denen Lamella angeboten wird, und was die App mit deinen Daten tut. Kurz gesagt ist Lamella kostenlos und kommt so, wie es ist, ohne Gewährleistung und ohne Haftung für Schäden oder Datenverlust, soweit das Gesetz es zulässt. Deine Reviews bleiben auf deinem Computer; sichere sie deshalb selbst.")}
        </p>
        <div className="segmented" role="tablist">
          <button role="tab" aria-selected={reading === 0} className={reading === 0 ? "active" : ""} onClick={() => setReading(0)}>{t("Nutzungsbedingungen")}</button>
          <button role="tab" aria-selected={reading === 1} className={reading === 1 ? "active" : ""} onClick={() => setReading(1)}>{t("Datenschutzerklärung")}</button>
        </div>
        <div className="legal-text" role="tabpanel" tabIndex={0} aria-label={reading === 0 ? t("Nutzungsbedingungen") : t("Datenschutzerklärung")}>
          {texts ? <LegalText key={reading} text={texts[reading]} /> : <p className="hint">…</p>}
        </div>
        <label className="terms-tick">
          <input type="checkbox" checked={ticked} disabled={!texts} onChange={(e) => setTicked(e.target.checked)} />
          <span>{t("Ich habe die Nutzungsbedingungen und die Datenschutzerklärung gelesen und stimme den Nutzungsbedingungen zu.")}</span>
        </label>
        <p className="hint">{t("Diese Zustimmung ist keine Einwilligung in Nutzungszahlen. Danach wird gesondert gefragt, und ein Nein dort ändert nichts.")}</p>
        {error && <Banner kind="error">{error}</Banner>}
        <div className="terms-actions">
          <button onClick={() => void api.appQuit().catch((e) => setError(errorText(e)))}>{t("Lamella beenden")}</button>
          <button className="primary" disabled={busy || !texts || !ticked} onClick={agree}>{t("Zustimmen und weiter")}</button>
        </div>
      </div>
    </div>
  );
}
