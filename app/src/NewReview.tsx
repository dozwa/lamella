// Neues Review: Titel und Review-Typ. Alles Weitere (Ablauf, Regeln, Team, Kriterien, Teilmengen, Suche
// und Import, Formulare) richtet danach der Einrichtungsassistent ein (`Setup.tsx`).

import React, { useEffect, useState } from "react";
import { Link, useNavigate } from "react-router-dom";

import { api, errorText, TemplateInfo } from "./api";
import { t } from "./i18n";
import { useRefreshSidebar } from "./shared";
import { Banner, Group, Icon, PageHeader } from "./ui";

export function NewReviewPage() {
  const navigate = useNavigate();
  const refresh = useRefreshSidebar();
  const [templates, setTemplates] = useState<TemplateInfo[]>([]);
  const [title, setTitle] = useState("");
  const [template, setTemplate] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    api.templates()
      .then((list) => {
        setTemplates(list);
        setTemplate((current) => current || list[0]?.key || "");
      })
      .catch((e) => setError(errorText(e)));
  }, []);

  /** Legt das Review an und öffnet den Einrichtungsassistenten. */
  async function create(event: React.FormEvent) {
    event.preventDefault();
    setBusy(true);
    setError("");
    try {
      const review = await api.createReview(title, template || null);
      refresh();
      navigate(`/reviews/${review.id}/setup`);
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  }

  const chosen = templates.find((option) => option.key === template);

  return (
    <form className="wizard" onSubmit={create}>
      <PageHeader back={<Link to="/" className="back-link"><Icon name="back" size={14} /> {t("Übersicht")}</Link>} title={t("Neues Review")} />
      {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
      <Group title={t("Titel")}>
        <div className="stack-field">
          <input value={title} onChange={(e) => setTitle(e.target.value)} placeholder={t("Titel des Reviews")} aria-label={t("Titel des Reviews")} required autoFocus />
        </div>
      </Group>
      <Group title={t("Review-Typ")} footer={t("Der Typ legt Stationen, Regeln und Begriffe fest. Die Vorlage wird ins Review kopiert und gilt dort unabhängig von der App-Version.")}>
        {templates.map((option) => (
          <label key={option.key} className={`template-option${option.key === template ? " selected" : ""}`}>
            <input type="radio" name="template" value={option.key} checked={option.key === template} onChange={() => setTemplate(option.key)} />
            <span>
              <strong>{option.name}</strong>
              <small>{option.description}</small>
            </span>
          </label>
        ))}
      </Group>
      {chosen && (
        <p className="template-flow" aria-label={t("Stationen der Vorlage")}>
          {chosen.stations.map((s, i) => <span key={s}>{i > 0 && <span className="flow-arrow">›</span>}{s}</span>)}
        </p>
      )}
      <p className="muted">{t("Danach führt der Einrichtungsassistent durch Ablauf, Regeln, Team, Kriterien, Teilmengen, Suche und Import und Formulare. Jeder Schritt lässt sich überspringen und später nachholen.")}</p>
      <div className="sheet-actions">
        {!title.trim() && <span className="why">{t("Gib zuerst einen Titel ein.")}</span>}
        <button className="primary" type="submit" disabled={busy || !title.trim()}>{t("Review anlegen und einrichten")}</button>
      </div>
    </form>
  );
}
