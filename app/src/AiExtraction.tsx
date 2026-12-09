// KI-Vorschlag auf der Eingabeseite einer Formular-Stufe: Werte für die Felder des Formulars aus dem Volltext.
// Die Oberfläche liest den Text des PDFs Seite für Seite, der Kern baut daraus die Anfrage, die App sendet sie
// (`ai_extract`). Der Vorschlag steht danach im Log, eingetragen ist damit nichts: Die Person wählt je Feld,
// was sie übernimmt, und kann den Dialog schließen, um die Belegstellen erst im Volltext nachzulesen.

import React, { useEffect, useState } from "react";

import { Extraction, FormField, FormValue, showValue } from "./api";
import { AiWait } from "./AiSuggestion";
import { blocksOf, slot } from "./formBlocks";
import { t, tn } from "./i18n";
import { Banner, Icon, Modal, Pill, Why } from "./ui";

/** Was der Dialog gerade zeigt. */
export type ExtractionState =
  | { step: "loading"; recordId: string }
  /** `file`: Die Datei ließ sich nicht lesen oder hat keinen Text; an die KI ging nichts. */
  | { step: "error"; recordId: string; text: string; file: boolean }
  | { step: "done"; recordId: string; suggestion: Extraction };

const same = (a: FormValue | undefined, b: FormValue) => JSON.stringify(a ?? null) === JSON.stringify(b);

export function ExtractionDialog({ reviewId, state, model, fields, values, busy, onApply, onClose, onRetry, onQuote }: {
  reviewId: string;
  state: ExtractionState;
  /** Das eingestellte Modell, solange noch keine Antwort da ist. */
  model: string;
  fields: FormField[];
  /** Die eigenen Werte, wie sie jetzt im Formular stehen. */
  values: Record<string, FormValue>;
  busy: boolean;
  /** Übernimmt die genannten Felder; eine leere Liste verwirft den Vorschlag. */
  onApply: (suggestion: Extraction, keys: string[]) => void;
  onClose: () => void;
  onRetry: () => void;
  /** Zeigt eine Belegstelle im Volltext; der Dialog schließt dafür, der Vorschlag bleibt offen. */
  onQuote?: (quote: string, page: number | null) => void;
}) {
  const suggestion = state.step === "done" ? state.suggestion : null;
  const [chosen, setChosen] = useState<Record<string, boolean>>({});
  // Eine neue Antwort beginnt ohne eigene Wahl; vorbelegt ist dann, was nichts Eigenes überschreibt.
  useEffect(() => setChosen({}), [suggestion?.id]);

  if (state.step === "loading") {
    return (
      <Modal title={t("KI-Vorschlag zur Extraktion")} onClose={onClose} footer={<button onClick={onClose}>{t("Abbrechen")}</button>}>
        <AiWait reviewId={reviewId} kind="extraction" text={t("{model} liest den Volltext …", { model })} fallback={t("Bei einem Volltext braucht die Antwort oft etwa eine Minute.")} />
        <p className="muted">{t("Der Text des Volltexts geht an die eingestellte Adresse der KI. Nach dem Abbrechen wird die Antwort verworfen und nichts vermerkt.")}</p>
      </Modal>
    );
  }
  if (state.step === "error" || !suggestion) {
    const file = state.step === "error" && state.file;
    return (
      <Modal
        title={t("KI-Vorschlag zur Extraktion")}
        onClose={onClose}
        footer={file
          ? <button className="primary" onClick={onClose}>{t("Schließen")}</button>
          : <><button onClick={onClose}>{t("Schließen")}</button><button className="primary" onClick={onRetry}>{t("Erneut versuchen")}</button></>}
      >
        <Banner kind="error"><span className="ai-error">{state.step === "error" ? state.text : ""}</span></Banner>
        <p className="muted">
          {file
            ? t("An die KI ging nichts, und es wurde nichts vermerkt. Ordne im Reiter „Volltexte“ eine lesbare Datei zu; die Werte lassen sich auch ohne KI eintragen.")
            : t("Es wurde nichts vermerkt. Adresse, Modell und Schlüssel stehen in den Einstellungen unter „KI-Unterstützung“.")}
        </p>
      </Modal>
    );
  }

  const open = suggestion.accepted === null;
  // Je Vorschlag der Platz im Vorschlag, das Feld und der eigene Wert an der Stelle, an die er käme:
  // Bei Einträgen wiederholbarer Abschnitte der eigene Eintrag mit derselben Bezeichnung, sonst ein neuer.
  const fold = (v: FormValue | undefined) => showValue(v ?? null).trim().toLowerCase();
  const proposed: { place: string; field: FormField; own: FormValue; entry: string | null }[] = [];
  for (const block of blocksOf(fields)) {
    if (block.kind === "field") {
      if (suggestion.fields[block.field.key]) proposed.push({ place: block.field.key, field: block.field, own: values[block.field.key] ?? null, entry: null });
      continue;
    }
    const numbers = [...new Set(Object.keys(suggestion.fields).filter((k) => k.startsWith(`${block.id}#`)).map((k) => Number(k.split("#")[1])))].sort((a, b) => a - b);
    for (const n of numbers) {
      const label = showValue(suggestion.fields[slot(block.id, n)]?.value ?? null);
      const mine = Object.keys(values).map((k) => k.split("#")).find(([k, m]) => k === block.id && m && fold(values[`${k}#${m}`]) === fold(label));
      for (const field of block.fields) {
        const place = slot(field.key, n);
        if (!suggestion.fields[place]) continue;
        const own = mine ? (values[slot(field.key, Number(mine[1]))] ?? null) : null;
        proposed.push({ place, field, own, entry: `${block.name}: ${label}` });
      }
    }
  }
  const without = fields.filter((f) => !f.repeat && !suggestion.fields[f.key]);
  const ticked = (p: { place: string; own: FormValue }) => chosen[p.place] ?? p.own === null;
  const keys = proposed.filter((p) => ticked(p) && !same(p.own, suggestion.fields[p.place].value)).map((p) => p.place);
  const footer = open ? (
    <>
      <button disabled={busy} onClick={() => onApply(suggestion, [])}>{t("Verwerfen")}</button>
      <Why when={keys.length === 0}>{t("Hake an, was du übernehmen willst.")}</Why>
        <button className="primary" disabled={busy || keys.length === 0} onClick={() => onApply(suggestion, keys)}>
        {tn("{n} Wert übernehmen", "{n} Werte übernehmen", keys.length)}
      </button>
    </>
  ) : (
    <button onClick={onClose}>{t("Schließen")}</button>
  );

  return (
    <Modal title={t("KI-Vorschlag zur Extraktion")} onClose={onClose} footer={footer}>
      <div className="ai-extract">
        {suggestion.truncated && <Banner kind="notice">{t("Der Volltext war zu lang. Die KI hat nur den Anfang gelesen; was weiter hinten steht, fehlt im Vorschlag.")}</Banner>}
        {proposed.length === 0 && <p>{t("Die KI hat im Volltext zu keinem Feld eine Angabe gefunden.")}</p>}
        {proposed.map(({ place, field, own, entry }, i) => {
          const item = suggestion.fields[place];
          const taken = suggestion.accepted?.includes(place);
          return (
            <React.Fragment key={place}>
            {entry && entry !== proposed[i - 1]?.entry && <p className="ai-entry"><strong>{entry}</strong></p>}
            <label className="ai-field">
              {open && (
                <input
                  type="checkbox"
                  checked={ticked({ place, own }) && !same(own, item.value)}
                  disabled={busy || same(own, item.value)}
                  onChange={(e) => setChosen({ ...chosen, [place]: e.target.checked })}
                />
              )}
              <span className="ai-field-body">
                <span className="ai-field-head">
                  <strong>{field.label}</strong>
                  {open
                    ? same(own, item.value) ? <Pill tone="gray">{t("steht schon so da")}</Pill> : own !== null && <Pill tone="yellow">{t("ersetzt deinen Wert")}</Pill>
                    : <Pill tone={taken ? "green" : "gray"}>{taken ? t("übernommen") : t("nicht übernommen")}</Pill>}
                </span>
                <span className="ai-value">{showValue(item.value)}</span>
                {open && own !== null && !same(own, item.value) && <span className="muted">{t("Bisher eingetragen: {value}", { value: showValue(own) })}</span>}
                {item.quote && (onQuote ? (
                  <button
                    type="button"
                    className="link ai-quote"
                    title={t("Im Volltext zeigen")}
                    onClick={(e) => {
                      e.preventDefault();
                      onQuote(item.quote, item.page);
                    }}
                  >
                    „{item.quote}“{item.page !== null && <em> {t("S. {page}", { page: item.page })}</em>} ↗
                  </button>
                ) : (
                  <span className="ai-quote">
                    „{item.quote}“{item.page !== null && <em> {t("S. {page}", { page: item.page })}</em>}
                  </span>
                ))}
              </span>
            </label>
            </React.Fragment>
          );
        })}
        {without.length > 0 && proposed.length > 0 && <p className="muted">{t("Ohne Vorschlag: {fields}", { fields: without.map((f) => f.label).join(", ") })}</p>}
        <p className="ai-meta">{t("Modell: {model}", { model: suggestion.model })}</p>
        <p className="muted">
          {open
            ? t("Der Vorschlag ist im Log vermerkt, eingetragen ist noch nichts. Prüfe die Belegstellen im Volltext; du kannst den Dialog schließen und später wieder öffnen. Was du übernimmst, gilt als deine Angabe.")
            : t("Der Vorschlag und was daraus übernommen wurde, stehen im Log.")}
        </p>
      </div>
    </Modal>
  );
}

/** Zeile im Formular: der letzte eigene Vorschlag zu dieser Quelle. */
export function ExtractionLine({ suggestion, onShow }: { suggestion: Extraction; onShow: () => void }) {
  const n = Object.keys(suggestion.fields).length;
  return (
    <p className="ai-line ai-line-form">
      <Icon name="spark" size={13} />
      <span>
        {tn("KI-Vorschlag mit {n} Wert", "KI-Vorschlag mit {n} Werten", n)}
        {", "}
        {suggestion.accepted === null ? t("noch offen") : t("{n} übernommen", { n: suggestion.accepted.length })}
      </span>
      <button className="link" onClick={onShow}>{t("Ansehen")}</button>
    </p>
  );
}
