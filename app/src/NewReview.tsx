// Neues Review: Titel und Review-Typ. Alles Weitere (Ablauf, Regeln, Team, Kriterien, Teilmengen, Suche
// und Import, Formulare) richtet danach der Einrichtungsassistent ein (`Setup.tsx`).

import React, { useEffect, useState } from "react";
import { Link, useNavigate } from "react-router-dom";

import { api, errorText, TemplateInfo } from "./api";
import { t } from "./i18n";
import { useRefreshSidebar } from "./shared";
import { Banner, Group, Icon, PageHeader, Why } from "./ui";

/** Wofür ein Typ passt, in Alltagssprache; die Beschreibung der Vorlage nennt danach die Methode. */
const PLAIN: Record<string, string> = {
  jbi_scoping: t("Passt, wenn du wissen willst, was es zu einem Thema überhaupt an Forschung gibt und wo Lücken sind."),
  systematic_review: t("Passt, wenn du eine eng gefasste Frage streng beantworten willst, etwa ob eine Maßnahme wirkt."),
  umbrella_review: t("Passt, wenn du nicht einzelne Studien, sondern bestehende Reviews zusammenfassen willst."),
  qualitative_review: t("Passt, wenn du wissen willst, wie Menschen etwas erleben, aus Interviews und anderen qualitativen Studien."),
  rapid_review: t("Passt, wenn eine belastbare Antwort in wenigen Wochen nötig ist und dafür Abkürzungen in Ordnung sind."),
  state_of_the_art: t("Passt, wenn du den aktuellen Stand eines Feldes beschreiben willst, etwa für eine Einleitung oder die Lehre."),
  free: t("Passt, wenn du erst ausprobieren oder ohne feste Schritte und Regeln arbeiten willst."),
};

/** Fragen für „Welcher Typ passt?“: je Antwort der passende Typ. */
const QUESTIONS: [string, string][] = [
  [t("Was gibt es zu einem Thema, und wo fehlt Forschung?"), "jbi_scoping"],
  [t("Wirkt etwas, und wie stark ist der Beleg?"), "systematic_review"],
  [t("Was sagen die vorhandenen Reviews zusammen?"), "umbrella_review"],
  [t("Wie erleben Menschen etwas?"), "qualitative_review"],
  [t("Ich brauche schnell eine belastbare Antwort."), "rapid_review"],
  [t("Wo steht das Feld gerade?"), "state_of_the_art"],
  [t("Ich will erst einmal ausprobieren."), "free"],
];

export function NewReviewPage() {
  const navigate = useNavigate();
  const refresh = useRefreshSidebar();
  const [templates, setTemplates] = useState<TemplateInfo[]>([]);
  const [title, setTitle] = useState("");
  const [template, setTemplate] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [helping, setHelping] = useState(false);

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
      <Group
        title={t("Review-Typ")}
        footer={t("Der Typ legt Stationen, Regeln und Begriffe fest. Die Vorlage wird ins Review kopiert und gilt dort unabhängig von der App-Version.")}
        action={<button type="button" className="link" aria-expanded={helping} onClick={() => setHelping(!helping)}>{t("Welcher Typ passt?")}</button>}
      >
        {helping && (
          <div className="type-help">
            <p>{t("Was willst du herausfinden?")}</p>
            <div className="type-help-answers">
              {QUESTIONS.filter(([, key]) => templates.some((o) => o.key === key)).map(([question, key]) => (
                <button
                  type="button"
                  key={key}
                  className={key === template ? "small selected" : "small"}
                  onClick={() => { setTemplate(key); setHelping(false); }}
                >
                  {question}
                </button>
              ))}
            </div>
          </div>
        )}
        {templates.map((option) => (
          <label key={option.key} className={`template-option${option.key === template ? " selected" : ""}`}>
            <input type="radio" name="template" value={option.key} checked={option.key === template} onChange={() => setTemplate(option.key)} />
            <span>
              <strong>{option.name}</strong>
              {PLAIN[option.key] && <span className="template-plain">{PLAIN[option.key]}</span>}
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
        <Why when={!title.trim()}>{t("Gib zuerst einen Titel ein.")}</Why>
        <button className="primary" type="submit" disabled={busy || !title.trim()}>{t("Review anlegen und einrichten")}</button>
      </div>
    </form>
  );
}
