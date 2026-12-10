// Relevanzsortierung einer Screening-Stufe: Die Leitung schaltet sie ein, jede Person sieht, wie weit der
// Test fürs Aufhören ist. Rechnen, Rechte und Verblindung sitzen im Kern (`ranking.rs`).

import React, { useCallback, useEffect, useState } from "react";

import { api, errorText, RankingView, Stopping } from "./api";
import { formatDate, formatNumber, t } from "./i18n";
import { Banner, Group, More, Row } from "./ui";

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

  useEffect(() => {
    api.ranking(reviewId, stageId).then(setView).catch((e) => setError(errorText(e)));
  }, [reviewId, stageId, stamp]);

  const set = useCallback(async (method: "classic" | "off") => {
    setError("");
    setBusy(true);
    try {
      setView(await api.setRanking(reviewId, stageId, method, null));
      onChange?.();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }, [reviewId, stageId, onChange]);

  if (!view) return error ? <Banner kind="error">{error}</Banner> : null;
  const on = view.method !== null;
  if (!on && !view.editable) return null;

  return (
    <Group
      title={t("Relevanzsortierung")}
      action={view.editable && (
        <button className="small" onClick={() => set(on ? "off" : "classic")} disabled={busy}>
          {on ? t("Ausschalten") : t("Einschalten")}
        </button>
      )}
      footer={t("Die Sortierung ordnet nur die Liste; ausschließen tut sie nie. Aufhören ist eine Entscheidung der Leitung.")}
      more={t("Verfahren „klassisch“ wie ASReview (ELAS u4): Aus Titel und Abstract lernt eine lineare SVM nach jeder Entscheidung, welche {units} relevant aussehen, und bietet sie zuerst an. Vor dem ersten Ein- und Ausschluss sortieren die Schlagwörter für den Einschluss. In einer verblindeten Stufe lernt die Sortierung nur aus den eigenen Stimmen. Der Test fürs Aufhören (Callaghan & Müller-Hansen 2020) prüft an den zuletzt gesichteten {units}, wie viele relevante höchstens noch fehlen. Ausschlüsse in Folge sind nur ein Hinweis: Wer nach 50 aufhörte, verfehlte in Studien oft das Ziel. Der Methodentext nennt Verfahren, Werte und Seed.", { units })}
    >
      {error && <Banner kind="error">{error}</Banner>}
      <Row>
        <span>
          {on
            ? t("An seit {date}: Verfahren „klassisch“, Version {version}, Seed {seed}. Beim Screening ist die Liste nach Relevanz sortiert.", {
              date: view.since ? formatDate(view.since) : "", version: view.version, seed: view.seed,
            })
            : t("Aus. Die Liste folgt der Reihenfolge der Stufe.")}
        </span>
      </Row>
      {view.mine && <StoppingRow label={t("Deine Entscheidungen")} s={view.mine} units={units} />}
      {view.stage && <StoppingRow label={t("Entscheidungen der Stufe")} s={view.stage} units={units} />}
      {on && !view.mine && <Row><More more={t("Gezählt wird in der Reihenfolge, in der du entschieden hast.")}>{t("Sobald du entschieden hast, steht hier, wie weit der Test fürs Aufhören ist.")}</More></Row>}
    </Group>
  );
}
