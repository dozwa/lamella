// Relevanzsortierung einer Screening-Stufe: Die Leitung schaltet sie ein, jede Person sieht, wie weit der
// Test fürs Aufhören ist. Rechnen, Rechte und Verblindung sitzen im Kern (`ranking.rs`).

import React, { useCallback, useEffect, useRef, useState } from "react";

import { api, errorText, RankingView, Stopping } from "./api";
import { formatDate, formatNumber, t } from "./i18n";
import { Banner, Group, More, Row, Working } from "./ui";

/** Modell, das ASReview für ELAS h5 nutzt; bei Ollama heißt es so. */
const DEFAULT_MODEL = "mxbai-embed-large";

/** Was der Test über einen Stand sagt, in einem Satz. */
function stoppingText(s: Stopping, units: string): string {
  if (s.n_included === 0) return t("Noch kein Einschluss: Der Test fürs Aufhören braucht mindestens einen.");
  if (s.reached) return t("Mit 95 % Konfidenz sind mindestens 95 % der relevanten {units} gefunden.", { units });
  if (s.recall_at_least !== null) return t("Mit 95 % Konfidenz sind mindestens {percent} % der relevanten {units} gefunden; für 95 % ist es zu früh.", { percent: s.recall_at_least, units });
  return t("Für eine Aussage, wie viele relevante {units} gefunden sind, ist es noch zu früh.", { units });
}

function StoppingRow({ label, s, units }: { label: string; s: Stopping; units: string }) {
  return (
    <Row className="ranking-stop">
      <div>
        <strong>{label}</strong>
        <p>{stoppingText(s, units)}</p>
        <p className="muted small-text">
          {t("{seen} von {total} gesichtet, {included} eingeschlossen; seit dem letzten Einschluss {since} Ausschlüsse in Folge.", {
            seen: formatNumber(s.n_seen), total: formatNumber(s.n_total), included: formatNumber(s.n_included), since: formatNumber(s.since_last_include),
          })}
        </p>
      </div>
    </Row>
  );
}

/** Ob zwei Stände des Tests gleich sind (dann zeigt die Seite nur einen). */
/** Gleicher Stand: Wer allein abstimmt, sieht den Test nur einmal. */
/** Unter so vielen Einträgen sagt der Test fürs Aufhören nichts. */
const MIN_STOP_RECORDS = 20;

/** Der Test fürs Aufhören lohnt nur, wenn die Stufe groß genug ist und noch etwas offen ist. */
function worth(s: Stopping): boolean {
  return s.n_total >= MIN_STOP_RECORDS && s.n_seen < s.n_total;
}

function sameStand(a: Stopping, b: Stopping): boolean {
  return a.n_seen === b.n_seen && a.n_included === b.n_included;
}

/** Bereich „Relevanzsortierung“ auf der Seite einer Screening-Stufe. `onChange` lädt die Seite neu. */
export function RankingGroup({ reviewId, stageId, units, onChange, stamp }: {
  reviewId: string;
  stageId: string;
  units: string;
  onChange?: () => void;
  stamp?: unknown;
}) {
  const [view, setView] = useState<RankingView | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [method, setMethod] = useState<"classic" | "semantic" | "prior">("classic");
  // Bewerten durch die KI: Stand, solange es läuft, und die Kennung, mit der es sich anhalten lässt.
  const [rating, setRating] = useState<{ done: number; total: number; request: string } | null>(null);
  const [unreadable, setUnreadable] = useState(0);
  const [model, setModel] = useState(DEFAULT_MODEL);
  // Berechnen der Bedeutungsvektoren: Stand, solange es läuft; `stop` hält vor der nächsten Portion an.
  const [embedding, setEmbedding] = useState<{ done: number; total: number } | null>(null);
  const stop = useRef(false);
  // Sichtung beenden: offen ist das Feld für die Begründung.
  const [ending, setEnding] = useState<string | null>(null);

  const load = useCallback(() => {
    api.ranking(reviewId, stageId).then(setView).catch((e) => setError(errorText(e)));
  }, [reviewId, stageId]);
  useEffect(load, [load, stamp]);

  const rate = useCallback(async () => {
    setError("");
    stop.current = false;
    const request = `prior-${Date.now()}`;
    const skip: string[] = [];
    setRating({ done: view?.scored?.done ?? 0, total: view?.scored?.total ?? 0, request });
    try {
      for (;;) {
        const step = await api.rankingPrior(reviewId, stageId, request, skip);
        skip.push(...step.failed);
        setUnreadable(skip.length);
        setRating({ done: step.done, total: step.total, request });
        if (step.done + skip.length >= step.total || stop.current) break;
      }
      onChange?.();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setRating(null);
      load();
    }
  }, [reviewId, stageId, view, onChange, load]);

  const set = useCallback(async (next: "classic" | "semantic" | "prior" | "off") => {
    setError("");
    setBusy(true);
    try {
      setView(await api.setRanking(reviewId, stageId, next, null, next === "semantic" ? model.trim() : null));
      onChange?.();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }, [reviewId, stageId, onChange, model]);

  const end = useCallback(async (stopped: boolean, reason: string) => {
    setError("");
    setBusy(true);
    try {
      setView(await api.stopScreening(reviewId, stageId, stopped, reason));
      setEnding(null);
      onChange?.();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }, [reviewId, stageId, onChange]);

  const embed = useCallback(async () => {
    setError("");
    stop.current = false;
    setEmbedding({ done: view?.vectors?.done ?? 0, total: view?.vectors?.total ?? 0 });
    try {
      for (;;) {
        const step = await api.rankingEmbed(reviewId, stageId);
        setEmbedding(step);
        if (step.done >= step.total || stop.current) break;
      }
      onChange?.();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setEmbedding(null);
      load();
    }
  }, [reviewId, stageId, view, onChange, load]);

  if (!view) return error ? <Banner kind="error">{error}</Banner> : null;
  const on = view.method !== null;
  if (!on && !view.editable) return null;
  const semantic = view.method === "semantic";
  const prior = view.method === "prior";
  const unrated = view.scored ? view.scored.total - view.scored.done : 0;
  const missing = view.vectors ? view.vectors.total - view.vectors.done : 0;

  return (
    <Group
      title={t("Relevanzsortierung")}
      action={view.editable && (
        <button className="small" onClick={() => set(on ? "off" : method)} disabled={busy || (!on && method === "semantic" && !model.trim())}>
          {on ? t("Ausschalten") : t("Einschalten")}
        </button>
      )}
      footer={t("Die Sortierung ordnet nur die Liste; ausschließen tut sie nie. Aufhören ist eine Entscheidung der Leitung.")}
      more={t("Verfahren „semantisch“ wie ASReview (ELAS h5): Zu den Wörtern kommen Bedeutungsvektoren, sodass auch anders formulierte, aber inhaltlich passende {units} nach vorn rücken; in Simulationen von ASReview bringt das wenig mehr als „klassisch“ und kostet einmal Rechenzeit.", { units }) + " " + t("Verfahren „klassisch“ wie ASReview (ELAS u5): Aus Titel und Abstract lernt eine lineare SVM nach jeder Entscheidung, welche {units} relevant aussehen, und bietet sie zuerst an. Vor dem ersten Ein- und Ausschluss sortieren die Schlagwörter für den Einschluss. In einer verblindeten Stufe lernt die Sortierung nur aus den eigenen Stimmen. Der Test fürs Aufhören (Callaghan & Müller-Hansen 2020) prüft an den zuletzt gesichteten {units}, wie viele relevante höchstens noch fehlen. Ausschlüsse in Folge sind nur ein Hinweis: Wer nach 50 aufhörte, verfehlte in Studien oft das Ziel. Der Methodentext nennt Verfahren, Werte und Seed.", { units })}
    >
      {error && <Banner kind="error">{error}</Banner>}
      <Row>
        <span>
          {on
            ? t("An seit {date}: Verfahren „{method}“, Version {version}, Seed {seed}. Beim Screening ist die Liste nach Relevanz sortiert.", {
              date: view.since ? formatDate(view.since) : "", method: semantic ? t("semantisch") : prior ? t("KI-Vorwissen") : t("klassisch"), version: view.version, seed: view.seed,
            })
            : t("Aus. Die Liste folgt der Reihenfolge der Stufe.")}
        </span>
      </Row>
      {!on && view.editable && (
        <Row className="ranking-choice">
          <label>
            {t("Verfahren")}
            <select value={method} onChange={(e) => setMethod(e.target.value as "classic" | "semantic" | "prior")}>
              <option value="classic">{t("klassisch (Wörter)")}</option>
              <option value="semantic" disabled={!view.ai_allowed}>{t("semantisch (Wörter und Bedeutung)")}</option>
              <option value="prior" disabled={!view.ai_allowed}>{t("KI-Vorwissen (Wörter und Bewertung durch die KI)")}</option>
            </select>
          </label>
          {method === "semantic" && (
            <label>
              {t("Modell für Bedeutungsvektoren")}
              <input value={model} onChange={(e) => setModel(e.target.value)} spellCheck={false} />
            </label>
          )}
        </Row>
      )}
      {!on && view.editable && method === "semantic" && (
        <Row>
          <More as="small" more={t("Jede Person berechnet die Vektoren einmal über ihren eigenen KI-Zugang, etwa ein lokales Ollama („ollama pull {model}“). Dabei gehen Titel und Abstract jedes Eintrags an diesen Zugang. Die Vektoren bleiben auf dem Rechner und kommen nie in eine Datei für das Team.", { model: model.trim() || DEFAULT_MODEL })}>
            {t("Braucht den KI-Zugang aus den Einstellungen. Bis die Vektoren berechnet sind, sortiert die Liste klassisch.")}
          </More>
        </Row>
      )}
      {!on && view.editable && method === "prior" && (
        <Row>
          <More as="small" more={t("Die KI aus den Einstellungen der Leitung bewertet jeden Eintrag einmal nach Titel, Abstract und Kriterien mit einer Zahl von 0 bis 19. Die Zahlen kommen ins Log und gehen so an alle. Sie ordnen die Liste, bis es den ersten Einschluss gibt; danach zählen sie weiter mit, solange sie zu den bisherigen Entscheidungen passen. In Simulationen bewertete lokal „qwen3.5:4b“ am besten, in etwa einer halben Sekunde je Eintrag; schwächere Modelle helfen vor allem am Anfang.")}>
            {t("Die Leitung lässt die Einträge einmal von ihrer KI bewerten. Eine Bewertung ist nie eine Stimme.")}
          </More>
        </Row>
      )}
      {prior && view.scored && (
        <Row className="ranking-vectors">
          {rating ? (
            <Working ai done={rating.done} total={rating.total} onStop={() => { stop.current = true; void api.aiCancel(rating.request); }}>
              {t("Einträge von der KI bewerten lassen …")}
            </Working>
          ) : (
            <>
              <span>
                {unrated === 0
                  ? t("Alle {total} Einträge sind von der KI bewertet.", { total: formatNumber(view.scored.total) })
                  : t("Von der KI bewertet: {done} von {total}. Nicht bewertete zählen wie der Durchschnitt.", {
                    done: formatNumber(view.scored.done), total: formatNumber(view.scored.total),
                  })}
                {unreadable > 0 && <> {t("Bei {count} ließ sich die Antwort nicht lesen.", { count: formatNumber(unreadable) })}</>}
              </span>
              {unrated > 0 && view.editable && view.ai_allowed && <button className="small" onClick={rate}>{t("Bewerten lassen")}</button>}
            </>
          )}
        </Row>
      )}
      {semantic && view.vectors && (
        <Row className="ranking-vectors">
          {embedding ? (
            <Working ai done={embedding.done} total={embedding.total} onStop={() => { stop.current = true; }}>
              {t("Bedeutungsvektoren mit „{model}“ berechnen …", { model: view.model ?? "" })}
            </Working>
          ) : (
            <>
              <span>
                {missing === 0
                  ? t("Bedeutungsvektoren mit „{model}“: alle {total} auf diesem Rechner.", { model: view.model ?? "", total: formatNumber(view.vectors.total) })
                  : t("Bedeutungsvektoren mit „{model}“: {done} von {total} auf diesem Rechner. Bis alle da sind, sortiert die Liste klassisch.", {
                    model: view.model ?? "", done: formatNumber(view.vectors.done), total: formatNumber(view.vectors.total),
                  })}
              </span>
              {missing > 0 && view.ai_allowed && <button className="small" onClick={embed}>{t("Berechnen")}</button>}
            </>
          )}
        </Row>
      )}
      {/* Der Test fürs Aufhören setzt eine sortierte Liste voraus; gleiche Stände zeigt er nur einmal. */}
      {on && view.mine && worth(view.mine) && !(view.stage && sameStand(view.mine, view.stage)) && <StoppingRow label={t("Deine Entscheidungen")} s={view.mine} units={units} />}
      {on && view.stage && worth(view.stage) && <StoppingRow label={t("Entscheidungen der Stufe")} s={view.stage} units={units} />}
      {on && !view.mine && <Row><More more={t("Gezählt wird in der Reihenfolge, in der du entschieden hast.")}>{t("Sobald du entschieden hast, steht hier, wie weit der Test fürs Aufhören ist.")}</More></Row>}
      {view.stop && (
        <Row className="ranking-stop">
          <div>
            <strong>{t("Sichtung beendet am {date}", { date: formatDate(view.stop.at) })}</strong>
            <p>{t("Begründung: {reason}", { reason: view.stop.reason })}</p>
            <p className="muted small-text">
              {t("{seen} von {total} entschieden, {included} eingeschlossen. Was danach ohne Stimme bleibt, zählt im Bericht als „nicht gesichtet“.", {
                seen: formatNumber(view.stop.n_seen), total: formatNumber(view.stop.n_total), included: formatNumber(view.stop.n_included),
              })}
            </p>
          </div>
          {view.editable && <button className="small" disabled={busy} onClick={() => end(false, "")}>{t("Zurücknehmen")}</button>}
        </Row>
      )}
      {view.editable && on && view.stage && !view.stop && ending === null && (
        <Row>
          <More more={t("Die Stufe bleibt offen, bis du sie schließt. Was bis dahin niemand bewertet hat, zählt im Flussdiagramm als „nicht gesichtet“; der Methodentext nennt Begründung und den Stand des Tests.")}>
            {t("Wenn der Test genug sagt, halte fest, dass die Sichtung hier endet.")}
          </More>
          <button className="small" onClick={() => setEnding("")}>{t("Sichtung beenden …")}</button>
        </Row>
      )}
      {ending !== null && (
        <Row className="ranking-end">
          <label>
            {t("Begründung")}
            <textarea rows={2} value={ending} onChange={(e) => setEnding(e.target.value)}
              placeholder={t("z. B. Ziel von 95 % mit 95 % Konfidenz erreicht")} />
          </label>
          <div className="inline-actions">
            <button className="small" onClick={() => setEnding(null)}>{t("Abbrechen")}</button>
            <button className="small primary" disabled={busy || !ending.trim()} onClick={() => end(true, ending)}>{t("Sichtung beenden")}</button>
          </div>
        </Row>
      )}
    </Group>
  );
}
