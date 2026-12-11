import { createContext, useContext, useEffect } from "react";
import { ask } from "@tauri-apps/plugin-dialog";

import type { ReviewDetail, ReviewListItem, Stage } from "./api";
import { capital, t } from "./i18n";

/** Rollen, wie die Oberfläche sie nennt. Im Log stehen die Schlüssel. */
export const ROLE_LABEL: Record<string, string> = { owner: t("Leitung"), admin: "Admin", reviewer: "Reviewer", viewer: t("Lesend") };

/** Stand eines Reviews in einer Liste (Startseite, Archiv); leer, wenn er sich nicht bestimmen lässt. */
export function progressText(review: ReviewListItem): string {
  const p = review.progress;
  if (!p) return "";
  if (p.setup) return t("in Einrichtung");
  return p.next
    ? t("{done} von {total} Stationen · als Nächstes: {next}", { done: p.done, total: p.total, next: p.next })
    : t("alle Stationen erledigt");
}

/** Seitenleiste neu laden, z. B. nach Anlegen oder Einlesen eines Reviews. */
export const RefreshContext = createContext<() => void>(() => {});
export const useRefreshSidebar = () => useContext(RefreshContext);

/** Die Bereiche eines Reviews. Sie stehen in der Seitenleiste; welcher offen ist, steht in der Adresse (`?tab=`). */
export const REVIEW_TABS = [
  { value: "overview", label: t("Ablauf"), icon: "stack" },
  { value: "criteria", label: t("Kriterien"), icon: "list" },
  { value: "thesaurus", label: t("Begriffe"), icon: "book" },
  { value: "registration", label: t("Registrierung"), icon: "pen" },
  { value: "search", label: t("Suche"), icon: "search" },
  { value: "imports", label: t("Import"), icon: "upload" },
  { value: "fulltext", label: t("Volltexte"), icon: "file" },
  { value: "sources", label: capital(t("Quellen")), icon: "stack" },
  { value: "forms", label: t("Formular"), icon: "list" },
  { value: "report", label: t("Bericht"), icon: "chart" },
  { value: "guidance", label: t("Leitlinie"), icon: "book" },
  { value: "members", label: t("Mitglieder"), icon: "people" },
  { value: "exchange", label: t("Austausch"), icon: "exchange" },
  { value: "proof", label: t("Nachweis"), icon: "shield" },
  { value: "settings", label: t("Einstellungen"), icon: "gear" },
] as const;
export type ReviewTab = (typeof REVIEW_TABS)[number]["value"];
export const isReviewTab = (value: string | null): value is ReviewTab => REVIEW_TABS.some((tab) => tab.value === value);

/**
 * Stufen in der Reihenfolge des Ablaufs: nach Station, darin nach Runde. Stufen ohne Station (freie Vorlage)
 * stehen in der Reihenfolge ihrer Eröffnung dahinter.
 */
export function inFlowOrder(detail: ReviewDetail): Stage[] {
  const keys = detail.workflow.stations.map((s) => s.key);
  const at = (stage: Stage) => (stage.station && keys.includes(stage.station) ? keys.indexOf(stage.station) : keys.length);
  return detail.stages.map((stage, i) => ({ stage, i }))
    .sort((a, b) => at(a.stage) - at(b.stage) || a.stage.round - b.stage.round || a.i - b.i)
    .map((x) => x.stage);
}

/** Begriffe aus der Vorlage und Stufen des offenen Reviews, damit die Seitenleiste sie zeigen kann. */
export const TermsContext = createContext<(reviewId: string, terms: Record<string, string>, stages: Stage[]) => void>(() => {});
export const useShareTerms = () => useContext(TermsContext);

// Ungespeicherte Entwürfe: Ein Editor meldet sich, solange er Änderungen hält; wer die Seite wechselt,
// fragt vorher nach. So geht im Assistenten nichts mit „Weiter“ verloren.
const unsaved = new Set<symbol>();

export function useUnsaved(dirty: boolean) {
  useEffect(() => {
    if (!dirty) return;
    const key = Symbol();
    unsaved.add(key);
    return () => {
      unsaved.delete(key);
    };
  }, [dirty]);
}

/** Ja, wenn nichts ungespeichert ist oder die Person die Änderungen verwerfen will. */
export async function leaveUnsaved(): Promise<boolean> {
  if (unsaved.size === 0) return true;
  return ask(t("Auf dieser Seite gibt es ungespeicherte Änderungen. Sie gehen verloren, wenn du weitergehst."), {
    title: t("Änderungen verwerfen?"), kind: "warning", okLabel: t("Verwerfen und weiter"), cancelLabel: t("Hierbleiben"),
  });
}

/** Entscheidungen heißen überall gleich, auch in Hinweisen wie „erste Stimme: Exclude“. */
export const DECISION_LABEL: Record<string, string> = { include: "Include", exclude: "Exclude", maybe: "Maybe" };
