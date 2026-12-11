// Archiv: Reviews, die auf diesem Rechner aus der Liste genommen sind. Archiviert wird in den Einstellungen
// des Reviews (`ProjectSettings.archived`); hier lassen sie sich öffnen, wieder aktivieren oder löschen.

import { useState } from "react";
import { NavLink } from "react-router-dom";

import { errorText, ReviewListItem } from "./api";
import { t } from "./i18n";
import { saveProjectSettings } from "./settings";
import { deleteReviewAsked } from "./SettingsPage";
import { progressText, ROLE_LABEL, useRefreshSidebar } from "./shared";
import { Banner, Empty, PageHeader } from "./ui";

export function ArchivePage({ reviews }: { reviews: ReviewListItem[] | null }) {
  const refresh = useRefreshSidebar();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState("");
  const archived = (reviews ?? []).filter((r) => r.archived);

  async function act(review: ReviewListItem, action: () => Promise<unknown>) {
    setError("");
    setBusy(review.id);
    try {
      await action();
      refresh();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy("");
    }
  }
  const reactivate = (review: ReviewListItem) => act(review, () => saveProjectSettings(review.id, { archived: false }));
  const remove = (review: ReviewListItem) => act(review, () => deleteReviewAsked(review));

  return (
    <>
      <PageHeader
        title={t("Archiv")}
        subtitle={t("Archivierte Reviews stehen nicht in der Liste, bleiben aber vollständig erhalten. Das Archiv gilt nur für diesen Rechner; bei den anderen Mitgliedern ändert sich nichts.")}
      />
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      {reviews !== null && archived.length === 0 && (
        <Empty icon="archive" title={t("Das Archiv ist leer")}>
          {t("Ein Review kommt ins Archiv über „Archivieren“ in seinen Einstellungen.")}
        </Empty>
      )}
      {archived.length > 0 && (
        <ul className="review-list">
          {archived.map((r) => (
            <li key={r.id} className="archive-row">
              <NavLink to={`/reviews/${r.id}`}>
                <span className={r.color ? `tag-dot tag-${r.color}` : "tag-dot tag-none"} />
                <span className="review-title">{r.title}</span>
                {r.progress && <span className="review-progress muted">{progressText(r)}</span>}
                {r.role && <span className="muted">{ROLE_LABEL[r.role]}</span>}
              </NavLink>
              <span className="inline-actions">
                <button className="small" disabled={busy !== ""} onClick={() => void reactivate(r)}>{t("Wieder aktivieren")}</button>
                <button className="small danger" disabled={busy !== ""} onClick={() => void remove(r)}>{t("Löschen …")}</button>
              </span>
            </li>
          ))}
        </ul>
      )}
    </>
  );
}
