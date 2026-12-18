// Lernmodule: der Dialog zum Beginnen, das Panel neben der Seite und der Vergleich mit der Referenz.
// Was ein Schritt ist und wann er erledigt ist, entscheidet der Kern (`learn.rs`); hier wird es nur gezeigt.

import React, { useCallback, useEffect, useRef, useState } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { open as openDialog } from "@tauri-apps/plugin-dialog";

import { api, errorText, LearnModule, LessonFeedback, LessonPlace, LessonStep, LessonView, onCommand, PartnerAnswer } from "./api";
import { HelpPanel } from "./Guidance";
import { t, tn } from "./i18n";
import { practiceFolder, setPracticeFolder } from "./settings";
import { DECISION_LABEL, REVIEW_TABS, useRefreshSidebar } from "./shared";
import { Banner, Companion, Icon, Modal, More, StepItem, StepList, Working } from "./ui";

/** Dauer eines Moduls in Worten. */
export const minutesText = (minutes: number) => t("etwa {minutes} Minuten", { minutes });

/** Der Dialog, der ein Lernmodul beginnt: was man lernt, wie man es macht, und was die App dafür anlegt. */
export function LearnStart({ module, onClose, onIdentity, onImport }: {
  module: LearnModule;
  onClose: () => void;
  /** Speichert die eigene Identitätsdatei und liest ein Paket ein: die beiden Dinge, die ein eingeladenes Mitglied tut. */
  onIdentity: () => void;
  onImport: () => void;
}) {
  const navigate = useNavigate();
  const refresh = useRefreshSidebar();
  const [variant, setVariant] = useState(module.variants[0]?.key ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  // Wer eingeladen wurde, legt nichts an: Das Übungsreview kommt mit dem Paket der Leitung.
  const joins = module.variants.find((v) => v.key === variant)?.joins ?? false;

  async function start() {
    if (busy || joins) return;
    setError("");
    setBusy(true);
    try {
      const id = await api.learnStart(module.key, variant);
      refresh();
      onClose();
      navigate(`/reviews/${id}`);
    } catch (e) {
      refresh();
      setError(errorText(e));
      setBusy(false);
    }
  }

  return (
    <Modal
      title={module.title}
      onClose={busy ? () => undefined : onClose}
      onEnter={start}
      footer={
        <>
          <button onClick={onClose} disabled={busy}>{joins ? t("Schließen") : t("Abbrechen")}</button>
          {joins && <button onClick={onIdentity}><Icon name="key" size={14} /> {t("Identitätsdatei speichern")}</button>}
          {joins && <button className="primary" onClick={() => { onClose(); onImport(); }}>{t("Paket einlesen")}</button>}
          {!joins && (busy
            ? <Working>{t("Legt das Übungsreview an …")}</Working>
            : <button className="primary" onClick={start}>{t("Beginnen")}</button>)}
        </>
      }
    >
      <p>{module.summary}</p>
      <div>
        <strong>{t("Danach kannst du")}</strong>
        <ul className="learn-goals">
          {module.goals.map((goal) => <li key={goal}>{goal}</li>)}
        </ul>
      </div>
      {module.variants.length > 1 && (
        <div className="learn-variants" role="radiogroup" aria-label={t("Wie möchtest du das Modul machen?")}>
          {module.variants.map((v) => (
            <label key={v.key} className={`template-option${v.key === variant ? " selected" : ""}`}>
              <input type="radio" name="learn-variant" value={v.key} checked={v.key === variant} onChange={() => setVariant(v.key)} disabled={busy} />
              <span>
                <strong>{v.title}</strong>
                <small>{v.description}</small>
              </span>
            </label>
          ))}
        </div>
      )}
      {joins && (
        <More more={t("Die Person, die leitet, beginnt dieses Lernmodul bei sich mit „Zu zweit, als Leitung“ und nimmt dich mit deiner Identitätsdatei auf. Ihr Paket ist nur für dich verschlüsselt. Die Volltexte der Übung legt die App bei dir selbst an.")}>
          {t("Speichere deine Identitätsdatei und schick sie der Person, die leitet. Sobald du ihr Paket einliest, erscheint das Übungsreview mit deinen Schritten.")}
        </More>
      )}
      {!joins && <More more={t("Das Übungsreview ist ein gewöhnliches Review mit dir als Leitung. Die Übungsdateien liegen im Datenordner der App; das Panel zeigt sie dir, und die Dateidialoge beginnen dort. Löschst du das Review, kommen sie mit in den Papierkorb.")}>
        {t("Die App legt ein Übungsreview und einen Ordner mit erfundenen Übungsdateien an. Es dauert {minutes}; du kannst jederzeit unterbrechen und später weitermachen.", { minutes: minutesText(module.minutes) })}
      </More>}
      {error && <Banner kind="error">{error}</Banner>}
    </Modal>
  );
}

// Befehle, nach denen sich am Stand eines Lernmoduls nichts geändert haben kann.
const QUIET = /^(learn_progress|diagnostics_|usage_|update_|settings_|link_open|support_)/;

/**
 * Das Lernmodul des offenen Reviews. Nach jedem Befehl der App wird der Stand neu geholt (gebündelt), damit
 * sich ein Schritt von selbst abhakt, sobald er getan ist.
 */
export function useLesson(reviewId: string): { lesson: LessonView | null; reload: () => void } {
  const [lesson, setLesson] = useState<LessonView | null>(null);
  const reload = useCallback(() => {
    api.learnProgress(reviewId).then(setLesson).catch(() => undefined);
  }, [reviewId]);
  useEffect(() => {
    setLesson(null);
    reload();
    let waiting = 0;
    const off = onCommand((command) => {
      if (QUIET.test(command)) return;
      window.clearTimeout(waiting);
      waiting = window.setTimeout(reload, 250);
    });
    return () => {
      window.clearTimeout(waiting);
      off();
    };
  }, [reload]);
  return { lesson, reload };
}

/** Adresse des Orts, an dem ein Schritt geschieht; nichts für den Vergleich mit der Referenz, der ein Dialog ist. */
function pathOf(reviewId: string, place: LessonPlace): string | null {
  if (place.kind === "stage" && place.stage_id) return `/reviews/${reviewId}/stages/${place.stage_id}`;
  if (place.kind === "form" && place.stage_id) return `/reviews/${reviewId}/forms/${place.stage_id}`;
  if (place.kind !== "tab") return null;
  return place.tab && place.tab !== "overview" ? `/reviews/${reviewId}?tab=${place.tab}` : `/reviews/${reviewId}`;
}

/** Name des Orts für den Knopf, der dorthin führt. */
function placeLabel(place: LessonPlace): string {
  if (place.kind === "stage" || place.kind === "form") return t("Zur Stufe gehen");
  const tab = REVIEW_TABS.find((entry) => entry.value === (place.tab ?? "overview"));
  return t("Zu „{area}“ gehen", { area: tab?.label ?? t("Ablauf") });
}

/** Seiten, die die ganze Breite brauchen: Dort steht das Panel zuerst eingeklappt. */
const isWorkPage = (pathname: string) => /\/stages\/[^/]+\/screen$/.test(pathname) || /\/forms\/[^/]+\/[^/]+$/.test(pathname);

/**
 * Das Panel eines Lernmoduls neben der Seite: die Schritte nach Kapiteln, der nächste aufgeklappt, mit dem
 * Weg dorthin, dem Handbuch und der Leitlinie. Die Hülle zeigt es, solange das offene Review ein Übungsreview ist.
 */
export function LearnPanel({ reviewId }: { reviewId: string }) {
  const { lesson, reload } = useLesson(reviewId);
  const navigate = useNavigate();
  const location = useLocation();
  const refresh = useRefreshSidebar();
  const work = isWorkPage(location.pathname);
  // Die Wahl gilt je Art der Seite: neben dem Screening eingeklappt, sonst offen, bis jemand es anders will.
  // In einem breiten Fenster ist neben dem Screening Platz genug.
  const [shown, setShown] = useState(() => ({ wide: true, work: window.innerWidth >= 1500 }));
  const open = work ? shown.work : shown.wide;
  const toggle = () => setShown((now) => (work ? { ...now, work: !now.work } : { ...now, wide: !now.wide }));
  const [picked, setPicked] = useState<string | null | undefined>(undefined);
  const [feedback, setFeedback] = useState<string | null>(null);
  const [guide, setGuide] = useState<LessonStep | null>(null);
  const [ending, setEnding] = useState(false);
  const [error, setError] = useState("");
  const [answering, setAnswering] = useState(false);
  const [answer, setAnswer] = useState<PartnerAnswer | null>(null);

  // Dateidialoge beginnen im Übungsordner, solange das Übungsreview offen ist.
  const folder = lesson?.folder;
  useEffect(() => {
    setPracticeFolder(folder);
    return () => setPracticeFolder(undefined);
  }, [folder]);

  // Rückt der nächste Schritt weiter, klappt er auf und kommt ins Blickfeld; eine eigene Wahl gilt bis dahin.
  const current = lesson?.current ?? null;
  const body = useRef<HTMLDivElement>(null);
  useEffect(() => {
    setPicked(undefined);
    if (current) body.current?.querySelector(`[data-step="${current}"]`)?.scrollIntoView({ block: "nearest" });
    // Ist alles getan, steht das oben.
    else body.current?.parentElement?.scrollTo(0, 0);
  }, [current]);
  // Was seit dem letzten Stand erledigt wurde, zeigt seinen Haken einmal.
  const before = useRef<Set<string> | null>(null);
  const [fresh, setFresh] = useState<string[]>([]);
  useEffect(() => {
    if (!lesson) return;
    const done = new Set(lesson.steps.filter((s) => s.done).map((s) => s.id));
    if (before.current) setFresh([...done].filter((id) => !before.current!.has(id)));
    before.current = done;
  }, [lesson]);

  if (!lesson) return null;
  const openStep = picked === undefined ? current : picked;
  const here = location.pathname + location.search;

  async function end() {
    setError("");
    try {
      await api.learnEnd(reviewId);
      setEnding(false);
      refresh();
    } catch (e) {
      setError(errorText(e));
    }
  }

  // Der Übungspartner liest das Paket, das für ihn gespeichert wurde, und legt seine Rückmeldung in den Übungsordner.
  async function askPartner() {
    setError("");
    const path = await openDialog({ multiple: false, directory: false, defaultPath: practiceFolder(), title: t("Paket für den Übungspartner"), filters: [{ name: t("Paket"), extensions: ["ortpkg"] }] });
    if (typeof path !== "string") return;
    setAnswering(true);
    try {
      setAnswer(await api.learnPartnerAnswer(reviewId, path));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setAnswering(false);
    }
  }

  const item = (step: LessonStep): StepItem => {
    const path = pathOf(reviewId, step.place);
    const there = path === here || (path === `/reviews/${reviewId}` && here === `/reviews/${reviewId}?tab=overview`);
    // Zu einer Screening-Stufe, in der alles entschieden ist, gibt es den Vergleich auch später noch.
    const compare = step.place.kind === "stage" ? lesson!.feedback.find((f) => f.stage_id === step.place.stage_id && f.ready) : undefined;
    return {
      id: step.id,
      title: step.title,
      done: step.done,
      fresh: fresh.includes(step.id),
      children: (
        <>
          {step.text.map((paragraph, i) => <p key={i}>{paragraph}</p>)}
          {step.why && <More as="small" more={step.why}>{t("Wozu dieser Schritt?")}</More>}
          <div className="step-actions">
            {step.place.kind === "feedback" && step.place.stage_id
              ? <button className="small" onClick={() => setFeedback(step.place.stage_id)}>{t("Mit der Referenz vergleichen")}</button>
              : path && !there && <button className="small" onClick={() => navigate(path)}>{placeLabel(step.place)}</button>}
            {step.partner && !step.done && (answering
              ? <Working>{t("Der Übungspartner arbeitet …")}</Working>
              : <button className="small" onClick={() => void askPartner()}><Icon name="people" size={13} /> {t("Übungspartner antworten lassen …")}</button>)}
            {compare && <button className="link" onClick={() => setFeedback(compare.stage_id)}>{t("Mit der Referenz vergleichen")}</button>}
            <button className="link" onClick={() => void api.openLink(`guide:${step.handbook}`).catch(() => {})}>{t("Im Handbuch")}</button>
            {step.guidance && <button className="link" onClick={() => setGuide(step)}>{t("In der Leitlinie")}</button>}
          </div>
        </>
      ),
    };
  };

  let from = 1;
  return (
    <>
      <Companion
        label={t("Lernmodul")}
        title={lesson.title}
        done={lesson.done}
        total={lesson.total}
        open={open}
        onToggle={toggle}
        footer={
          <>
            <button className="small" onClick={() => void api.learnFolder(reviewId).catch((e) => setError(errorText(e)))}>
              <Icon name="folder" size={13} /> {t("Übungsdateien zeigen")}
            </button>
            <button className="link" onClick={() => setEnding(true)}>{t("Lernmodul beenden")}</button>
          </>
        }
      >
        <div className="learn-steps" ref={body}>
          {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
          {lesson.complete && (
            <div className="learn-finished">
              <strong>{t("Geschafft.")}</strong>
              <p>{current === null
                ? t("Du hast jeden Schritt des Moduls getan. Das Übungsreview bleibt, solange du es nicht löschst; du kannst darin weiter ausprobieren.")
                : t("Du hast den Kern des Moduls geschafft. Die Vertiefung geht im selben Review weiter, wenn du magst.")}</p>
              <div className="step-actions">
                <button className="small" onClick={() => navigate("/")}>{t("Zur Startseite")}</button>
                <button className="link" onClick={() => void api.openLink(`guide:${lesson.handbook}`).catch(() => {})}>{t("Zum Nachlesen")}</button>
              </div>
            </div>
          )}
          {lesson.chapters.map((chapter) => {
            const steps = lesson.steps.filter((s) => s.chapter === chapter.id);
            const first = from;
            from += steps.length;
            return (
              <section key={chapter.id}>
                <h3>{chapter.title}</h3>
                <StepList steps={steps.map(item)} current={current} open={openStep} onOpen={setPicked} from={first} />
              </section>
            );
          })}
        </div>
      </Companion>
      {feedback && <FeedbackView reviewId={reviewId} stageId={feedback} onClose={() => { setFeedback(null); reload(); }} />}
      {answer && (
        <Modal
          title={t("Dein Übungspartner hat geantwortet")}
          onClose={() => setAnswer(null)}
          onEnter={() => setAnswer(null)}
          footer={<button className="primary" onClick={() => setAnswer(null)}>{t("Verstanden")}</button>}
        >
          <p>
            {answer.votes + answer.sources === 0
              ? t("In diesem Paket war nichts Neues für ihn zu tun: keine offene Stufe, oder er hat schon alles entschieden.")
              : [
                answer.votes > 0 ? tn("Er hat {n} Eintrag entschieden.", "Er hat {n} Einträge entschieden.", answer.votes) : "",
                answer.sources > 0 ? tn("Er hat das Formular für {n} Quelle ausgefüllt.", "Er hat das Formular für {n} Quellen ausgefüllt.", answer.sources) : "",
              ].filter(Boolean).join(" ")}
          </p>
          <p>{t("Seine Rückmeldung liegt im Übungsordner: „{name}“. Lies sie links unten mit „Paket einlesen“ ein, wie die Datei einer echten zweiten Person.", { name: answer.name })}</p>
        </Modal>
      )}
      {guide && guide.guidance && <HelpPanel reviewId={reviewId} entry={guide.guidance} context={guide.title} onClose={() => setGuide(null)} />}
      {ending && (
        <Modal
          title={t("Lernmodul beenden")}
          onClose={() => setEnding(false)}
          onEnter={end}
          footer={
            <>
              <button onClick={() => setEnding(false)}>{t("Abbrechen")}</button>
              <button className="primary" onClick={end}>{t("Beenden")}</button>
            </>
          }
        >
          <p>{t("Die Schritte verschwinden und kommen für dieses Review nicht wieder. Das Review und die Übungsdateien bleiben, bis du das Review löschst.")}</p>
          {error && <Banner kind="error">{error}</Banner>}
        </Modal>
      )}
    </>
  );
}

const DOT: Record<string, string> = { include: "inc", exclude: "exc", maybe: "may" };

function Decided({ label, decision }: { label: string; decision: string }) {
  return (
    <span className="learn-vote">
      {label} <span className={`dot dot-${DOT[decision] ?? "pen"}`} /> <strong>{DECISION_LABEL[decision] ?? decision}</strong>
    </span>
  );
}

/**
 * Die eigenen Entscheidungen einer Runde gegen die Referenz des Lernmoduls: Abweichungen zuerst, je mit dem
 * Kriterium und einem Satz dazu. Gibt es nur in Übungsreviews und nie im Bericht. Er heißt nicht „Rückmeldung“:
 * So heißt in der App die Datei, die ein Mitglied der Leitung schickt.
 */
export function FeedbackView({ reviewId, stageId, onClose }: { reviewId: string; stageId: string; onClose: () => void }) {
  const [data, setData] = useState<LessonFeedback | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    api.learnFeedback(reviewId, stageId).then(setData).catch((e) => setError(errorText(e)));
  }, [reviewId, stageId]);
  const differing = data?.rows.filter((row) => !row.agrees) ?? [];
  const agreeing = data?.rows.filter((row) => row.agrees) ?? [];

  return (
    <Modal
      title={data ? t("Vergleich mit der Referenz: {stage}", { stage: data.stage }) : t("Vergleich mit der Referenz")}
      wide
      onClose={onClose}
      onEnter={onClose}
      footer={<button className="primary" onClick={onClose}>{t("Fertig")}</button>}
    >
      {error && <Banner kind="error">{error}</Banner>}
      {data && !data.ready && <p>{t("Den Vergleich gibt es, sobald du jeden Eintrag dieser Stufe entschieden hast.")}</p>}
      {data && data.ready && (
        <>
          <More more={t("Die Referenz ist die Lösung, mit der die Übung gebaut wurde. In einem echten Review gibt es sie nicht: Dort klärt ihr Abweichungen im Team. Den Vergleich gibt es nur in Übungsreviews; er kommt in keinen Bericht und in kein Paket.")}>
            {tn("{agree} von {n} Entscheidung stimmt mit der Referenz überein.", "{agree} von {n} Entscheidungen stimmen mit der Referenz überein.", data.rows.length, { agree: data.agree })}
          </More>
          {differing.length > 0 && (
            <section className="learn-feedback">
              <h3>{tn("{n} Abweichung", "{n} Abweichungen", differing.length)}</h3>
              <ul>
                {differing.map((row) => (
                  <li key={row.record_id}>
                    <span className="learn-feedback-title">{row.title}</span>
                    <span className="learn-feedback-votes">
                      <Decided label={t("Du:")} decision={row.mine} />
                      <Decided label={t("Referenz:")} decision={row.reference} />
                    </span>
                    {row.code && <span><strong>{row.code}</strong> {row.criterion}</span>}
                    <span className="muted">{row.why}</span>
                  </li>
                ))}
              </ul>
            </section>
          )}
          {agreeing.length > 0 && (
            <section className="learn-feedback agreeing">
              <h3>{tn("{n} Übereinstimmung", "{n} Übereinstimmungen", agreeing.length)}</h3>
              <ul>
                {agreeing.map((row) => (
                  <li key={row.record_id}>
                    <span className="learn-feedback-title">{row.title}</span>
                    <span className="learn-feedback-votes">
                      <Decided label="" decision={row.reference} />
                      {row.code && <span className="muted"><strong>{row.code}</strong> {row.criterion}</span>}
                    </span>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </>
      )}
    </Modal>
  );
}
