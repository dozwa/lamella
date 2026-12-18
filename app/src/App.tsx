import React, { useCallback, useEffect, useRef, useState } from "react";
import { LINUX, WINDOWS } from "./platform";
import { createRoot } from "react-dom/client";
import { HashRouter, Link, NavLink, Route, Routes, useLocation, useMatch, useNavigate } from "react-router-dom";
import { open, save } from "@tauri-apps/plugin-dialog";

import { api, BUNDLE_FILTER, canVote, Demo, errorText, importSummary, LearnModule, Person, ReviewListItem, safeFileName, Stage, TermsState } from "./api";
import { ArchivePage } from "./Archive";
import { FeedbackButton } from "./Feedback";
import { SupportPrompt } from "./Support";
import { watchWindow } from "./diagnostics";
import { TermsScreen } from "./Terms";
import { UsagePrompt, UsageSeen } from "./Usage";
import { UpdateHint, UpdateWatch } from "./Update";
import { FormEntryPage, FormStagePage } from "./FormStage";
import { LearnPanel, LearnStart, minutesText } from "./Learn";
import { capital, language, t, tn } from "./i18n";
import { RestoreForm } from "./IdentityBackup";
import { NewReviewPage } from "./NewReview";
import { SetupPage } from "./Setup";
import { ReviewPage } from "./ReviewPage";
import { ScreeningPage } from "./Screening";
import { folder, inFolder, useSettings } from "./settings";
import { shortcutLabel } from "./shortcuts";
import { SettingsPage } from "./SettingsPage";
import { StagePage } from "./StagePages";
import { inFlowOrder, isReviewTab, progressText, RefreshContext, REVIEW_TABS, ROLE_LABEL, TermsContext, useRefreshSidebar } from "./shared";
import { Avatar, Banner, Icon, Modal, More, Pill, Working } from "./ui";

/** Aktionen, die von überall erreichbar sind. */
function useGlobalActions(me: Person, onDone: (message: string, reviewId?: string) => void, onError: (e: string) => void) {
  const importBundle = async () => {
    const path = await open({ multiple: false, directory: false, defaultPath: await folder("package"), filters: BUNDLE_FILTER });
    if (typeof path !== "string") return;
    try {
      const result = await api.importBundle(path);
      onDone(importSummary(result), result.review_id);
    } catch (e) {
      onError(errorText(e));
    }
  };
  const exportIdentity = async () => {
    const path = await save({
      defaultPath: await inFolder("package", `${safeFileName(me.name)}.ortid`),
      filters: [{ name: t("Identitätsdatei"), extensions: ["ortid"] }],
    });
    if (!path) return;
    try {
      await api.exportIdentity(path);
      onDone(t("Identitätsdatei gespeichert. Schick sie der Person, die das Review leitet."));
    } catch (e) {
      onError(errorText(e));
    }
  };
  return { importBundle, exportIdentity };
}

/** Erklärt, wo der Schlüssel liegt und warum macOS nach einem Update nach dem Passwort fragt. */
function KeyNotes({ first }: { first: string }) {
  return (
    <>
      <p className="hint">
        <Icon name="key" size={14} />
        <span>{first} {WINDOWS
          ? t("Er liegt in der Anmeldeinformationsverwaltung von Windows unter „open-review-tool“. Auf andere Einträge dort greift die App nicht zu.")
          : LINUX
          ? t("Er liegt im Schlüsselbund des Systems (Secret Service, etwa GNOME-Schlüsselbund oder KWallet) unter „open-review-tool“. Auf andere Einträge dort greift die App nicht zu.")
          : t("Er liegt im Schlüsselbund dieses Macs unter „open-review-tool“. Auf andere Einträge dort greift die App nicht zu.")}</span>
      </p>
      {!WINDOWS && !LINUX && (
        <p className="hint">
          <Icon name="lock" size={14} />
          <span>{t("Nach einem Update der App fragt macOS nach dem Passwort deines Schlüsselbunds (in der Regel dein Anmeldepasswort), bevor die App den Schlüssel wieder lesen darf. Mit „Immer erlauben“ bleibt es bis zum nächsten Update bei dieser einen Abfrage.")}</span>
        </p>
      )}
    </>
  );
}

/** Nach einem Update: erst erklären, dann den Schlüssel lesen, damit die Abfrage von macOS nicht überrascht. */
function Unlock({ person, onDone }: { person: Person; onDone: (me: Person) => void }) {
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  async function unlock() {
    setError("");
    setBusy(true);
    try {
      onDone(await api.unlockIdentity());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="setup" data-tauri-drag-region>
      <div className="setup-card">
        <img className="setup-logo" src="/logo.png" alt="" />
        <h1>Lamella</h1>
        <p className="subtitle">{WINDOWS
          ? t("Hallo {name}. Die App braucht deinen Schlüssel aus der Anmeldeinformationsverwaltung.", { name: person.name })
          : t("Hallo {name}. Die App braucht deinen Schlüssel aus dem Schlüsselbund.", { name: person.name })}</p>
        <KeyNotes first={t("Mit diesem Schlüssel signiert die App jede deiner Entscheidungen.")} />
        {error && <Banner kind="error">{error}</Banner>}
        <button className="primary large" onClick={unlock} disabled={busy} autoFocus>{t("Schlüssel lesen")}</button>
      </div>
    </div>
  );
}

function Setup({ onDone }: { onDone: (me: Person) => void }) {
  const [name, setName] = useState("");
  const [error, setError] = useState("");
  const [restoring, setRestoring] = useState(false);

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    setError("");
    try {
      onDone(await api.createIdentity(name));
    } catch (e) {
      setError(errorText(e));
    }
  }

  if (restoring) {
    return (
      <div className="setup" data-tauri-drag-region>
        <RestoreForm onDone={onDone} onCancel={() => setRestoring(false)} />
      </div>
    );
  }

  return (
    <div className="setup" data-tauri-drag-region>
      <form className="setup-card" onSubmit={submit}>
        <img className="setup-logo" src="/logo.png" alt="" />
        <h1>Lamella</h1>
        <p className="subtitle">{t("Screening für Scoping und Systematic Reviews. Ohne Server, ohne Konto.")}</p>
        <label className="field">
          <span>{t("Wie heißt du?")}</span>
          <input value={name} onChange={(e) => setName(e.target.value)} placeholder={t("Vor- und Nachname")} autoFocus required />
        </label>
        <More
          more={<>
            {t("Dafür erzeugt Lamella einen Schlüssel, mit dem es jede deiner Entscheidungen signiert.")}{" "}
            {WINDOWS
              ? t("Er liegt in der Anmeldeinformationsverwaltung von Windows unter „open-review-tool“. Auf andere Einträge dort greift die App nicht zu.")
              : LINUX
              ? t("Er liegt im Schlüsselbund des Systems (Secret Service, etwa GNOME-Schlüsselbund oder KWallet) unter „open-review-tool“. Auf andere Einträge dort greift die App nicht zu.")
              : t("Er liegt im Schlüsselbund dieses Macs unter „open-review-tool“. Auf andere Einträge dort greift die App nicht zu.")}{" "}
            {t("Sichern oder auf einen anderen Computer mitnehmen kannst du ihn später in den Einstellungen.")}
          </>}
        >
          {t("Dein Name steht bei deinen Entscheidungen, damit dein Team sieht, wer was entschieden hat. Ein Konto brauchst du nicht.")}
        </More>
        {error && <Banner kind="error">{error}</Banner>}
        <button className="primary large" type="submit">{t("Los geht’s")}</button>
        <button type="button" className="link" onClick={() => setRestoring(true)}>{t("Ich habe schon eine Identität: aus einer Sicherung wiederherstellen")}</button>
      </form>
    </div>
  );
}

function Sidebar({ me, reviews, terms, stages, onImport, onNew }: {
  me: Person;
  reviews: ReviewListItem[] | null;
  terms: Record<string, string>;
  stages: Stage[];
  onImport: () => void;
  onNew: () => void;
}) {
  // In einem Review zeigt die Leiste dessen Bereiche; die Liste der Reviews liegt hinter „Alle Reviews“.
  const reviewId = useMatch("/reviews/:reviewId/*")?.params.reviewId;
  const onReviewPage = useMatch("/reviews/:reviewId") !== null;
  const location = useLocation();
  const [showList, setShowList] = useState(false);
  useEffect(() => setShowList(false), [reviewId]);
  const current = reviewId ? reviews?.find((r) => r.id === reviewId) : undefined;
  // Archivierte Reviews stehen nicht in der Liste, sondern hinter „Archiv“ an ihrem Ende.
  const active = (reviews ?? []).filter((r) => !r.archived);
  const archived = (reviews?.length ?? 0) - active.length;
  const wanted = new URLSearchParams(location.search).get("tab");
  // Auf den Seiten einer Stufe ist die Stufe markiert, kein Bereich.
  const stageId = useMatch("/reviews/:reviewId/:kind/:stageId/*")?.params.stageId;
  const activeTab = onReviewPage ? (isReviewTab(wanted) ? wanted : "overview") : null;
  // Wer abstimmen darf, landet in einer offenen Stufe gleich bei der Arbeit, sonst bei der Auswertung.
  const stageLink = (stage: Stage) => {
    if (stage.form_id) return `/reviews/${reviewId}/forms/${stage.id}`;
    const work = !stage.closed && current?.role && canVote(current.role);
    return `/reviews/${reviewId}/stages/${stage.id}${work ? "/screen" : ""}`;
  };

  return (
    <aside className="sidebar">
      <div className="sidebar-top" data-tauri-drag-region />
      {reviewId && !showList ? (
        <nav className="sidebar-nav" aria-label={t("Bereiche des Reviews")}>
          <button className="nav-item nav-back" onClick={() => setShowList(true)}>
            <Icon name="back" size={14} /> {t("Alle Reviews")}
          </button>
          <div className="nav-title" title={current?.title}>
            <strong>{current?.color && <span className={`tag-dot tag-${current.color}`} />}{current?.title ?? t("Review")}</strong>
            {current?.role && <small>{ROLE_LABEL[current.role] ?? current.role}{current.archived && ` · ${t("archiviert")}`}</small>}
          </div>
          {REVIEW_TABS.map((tab) => (
            <React.Fragment key={tab.value}>
            <Link
              to={tab.value === "overview" ? `/reviews/${reviewId}` : `/reviews/${reviewId}?tab=${tab.value}`}
              className={`nav-item${activeTab === tab.value ? " active" : ""}`}
              aria-current={activeTab === tab.value ? "page" : undefined}
            >
              <Icon name={tab.icon} />
              <span className="nav-label">{tab.value === "sources" ? (terms.sources && capital(terms.sources)) || tab.label : tab.label}</span>
            </Link>
            {/* Die Stufen gehören zum Ablauf und stehen deshalb eingerückt darunter. */}
            {tab.value === "overview" && stages.map((stage) => (
                <Link
                  key={stage.id}
                  to={stageLink(stage)}
                  className={`nav-item nav-sub${stageId === stage.id ? " active" : ""}`}
                  aria-current={stageId === stage.id ? "page" : undefined}
                  title={stage.closed ? `${stage.name} (${t("geschlossen")})` : stage.name}
                >
                  <Icon name={stage.closed ? "check" : stage.form_id ? "list" : "play"} size={13} />
                  <span className="nav-label">{stage.name}</span>
                </Link>
              ))}
            </React.Fragment>
          ))}
        </nav>
      ) : (
        <nav className="sidebar-nav">
          <NavLink to="/" end className="nav-item">
            <Icon name="inbox" /> {t("Übersicht")}
          </NavLink>
          <div className="nav-section">
            <span>{t("Reviews")}</span>
            <button className="plain" onClick={onNew} title={t("Neues Review")} aria-label={t("Neues Review")}>
              <Icon name="plus" size={14} />
            </button>
          </div>
          {reviews?.length === 0 && <p className="nav-empty">{t("Noch keine Reviews")}</p>}
          {active.map((r) => (
            <NavLink key={r.id} to={`/reviews/${r.id}`} className="nav-item" title={r.title} onClick={() => setShowList(false)}>
              {r.color ? <span className={`tag-dot tag-${r.color}`} /> : <Icon name="file" />}
              <span className="nav-label">{r.title}</span>
              {r.role && <span className="nav-meta">{ROLE_LABEL[r.role]?.[0]}</span>}
            </NavLink>
          ))}
          {reviews !== null && (
            <NavLink to="/archiv" className="nav-item" onClick={() => setShowList(false)}>
              <Icon name="archive" />
              <span className="nav-label">{t("Archiv")}</span>
              {archived > 0 && <span className="nav-meta">{archived}</span>}
            </NavLink>
          )}
        </nav>
      )}
      <div className="sidebar-bottom">
        <button className="nav-item" onClick={onImport}>
          <Icon name="download" /> {t("Paket einlesen")}
        </button>
        <UpdateHint />
        <FeedbackButton />
        <NavLink className="me" to="/settings" title={t("Einstellungen")}>
          <Avatar name={me.name} size={26} />
          <span>
            <strong>{me.name}</strong>
            <small>{t("Einstellungen")}</small>
          </span>
          <Icon name="gear" size={15} />
        </NavLink>
        <AppVersion />
      </div>
    </aside>
  );
}

/** Version unten in der Seitenleiste, damit immer zu sehen ist, mit welchem Stand man arbeitet. */
function AppVersion() {
  const [version, setVersion] = useState("");
  useEffect(() => {
    api.appVersion().then(setVersion).catch(() => {});
  }, []);
  if (!version) return null;
  // `npm run tauri dev` läuft über den Vite-Entwicklungsserver; ein Build nie.
  // „Alpha“ steht da, bis die Kriterien für eine Beta festgelegt und erfüllt sind.
  const text = import.meta.env.DEV
    ? t("Lamella {version} · Alpha · Entwicklungsstand", { version })
    : t("Lamella {version} · Alpha", { version });
  return <p className="app-version" title={t("Alpha: eine frühe Fassung, die noch an wenigen Reviews erprobt ist. Fehler bitte über „Fehler melden“ mitteilen.")}>{text}</p>;
}

/** Auswahl der Beispiel-Reviews, die die App für die eigene Person anlegt. */
function Examples({ onClose }: { onClose: () => void }) {
  const refresh = useRefreshSidebar();
  const [demos, setDemos] = useState<Demo[]>([]);
  const [chosen, setChosen] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    api.demos().then((list) => {
      setDemos(list);
      setChosen(list.map((d) => d.key));
    }).catch((e) => setError(errorText(e)));
  }, []);

  async function create() {
    if (busy || chosen.length === 0) return;
    setError("");
    setBusy(true);
    try {
      // In der Reihenfolge der Liste, nicht der des Anklickens.
      await api.createDemos(demos.map((d) => d.key).filter((key) => chosen.includes(key)));
      refresh();
      onClose();
    } catch (e) {
      refresh();
      setError(errorText(e));
      setBusy(false);
    }
  }

  const toggle = (key: string) => setChosen((now) => (now.includes(key) ? now.filter((k) => k !== key) : [...now, key]));
  return (
    <Modal
      title={t("Beispiel-Reviews anlegen")}
      onClose={busy ? () => undefined : onClose}
      onEnter={create}
      footer={
        <>
          <button onClick={onClose} disabled={busy}>{t("Abbrechen")}</button>
          {busy
            ? <Working>{t("Legt die Beispiele an …")}</Working>
            : <button className="primary" onClick={create} disabled={chosen.length === 0}>{t("Anlegen")}</button>}
        </>
      }
    >
      <p className="hint">{t("Die Beispiele entstehen auf diesem Rechner, mit dir als Leitung und erfundenen Teammitgliedern. Die Einträge sind erfunden. Das Anlegen dauert einige Sekunden.")}</p>
      <div className="examples">
        {demos.map((demo) => (
          <label key={demo.key} className="example">
            <input type="checkbox" checked={chosen.includes(demo.key)} onChange={() => toggle(demo.key)} disabled={busy} />
            <span>
              <strong>{demo.title}</strong>
              <small>{demo.description}</small>
            </span>
          </label>
        ))}
      </div>
      {error && <Banner kind="error">{error}</Banner>}
    </Modal>
  );
}

function Home({ me, reviews, onImport, onIdentity }: { me: Person; reviews: ReviewListItem[] | null; onImport: () => void; onIdentity: () => void }) {
  const [examples, setExamples] = useState(false);
  const [modules, setModules] = useState<LearnModule[]>([]);
  const [starting, setStarting] = useState<LearnModule | null>(null);
  const navigate = useNavigate();
  useEffect(() => {
    api.learnModules().then(setModules).catch(() => undefined);
  }, []);
  const guide = () => void api.openLink("guide:Erste-Schritte").catch(() => {});
  // Wer noch kein Review hat, sieht den Einstieg oben.
  const newcomer = reviews !== null && reviews.length === 0;
  const active = (reviews ?? []).filter((r) => !r.archived);
  const archived = (reviews?.length ?? 0) - active.length;
  // Ein begonnenes Modul wird fortgesetzt, nicht noch einmal angelegt.
  const begun = (key: string) => (reviews ?? []).find((r) => r.lesson === key);
  const start = (
    <section className={`home-part${newcomer ? " home-start" : ""}`}>
      <h2>{t("Lernen")}</h2>
      <p>{t("Ein Lernmodul führt dich Schritt für Schritt durch ein Übungsreview mit erfundenen Einträgen: Du tust jeden Schritt selbst, und neben der Seite steht, was als Nächstes kommt und wo du mehr dazu findest.")}</p>
      <ul className="modules">
        {modules.map((module, i) => {
          const review = begun(module.key);
          return (
            <li key={module.key} className="module">
              <strong>{module.title}</strong>
              <small>{minutesText(module.minutes)}</small>
              <p>{module.summary}</p>
              <div className="inline-actions">
                {review
                  ? <button onClick={() => navigate(`/reviews/${review.id}`)}>{t("Fortsetzen")}</button>
                  : <button className={newcomer && i === 0 ? "primary" : ""} onClick={() => setStarting(module)}>{t("Beginnen …")}</button>}
              </div>
            </li>
          );
        })}
      </ul>
      <p className="home-aside muted">{t("Lieber erst ansehen? Die App legt fertige Beispiel-Reviews in verschiedenen Ständen an, mit erfundenen Einträgen und Teammitgliedern.")}</p>
      <div className="inline-actions">
        <button onClick={() => setExamples(true)}>{t("Beispiele anlegen …")}</button>
        <button onClick={guide}><Icon name="help" size={13} /> {t("Rundgang im Handbuch")}</button>
      </div>
    </section>
  );
  const shortcuts = useSettings().shortcuts;
  const keys = {
    include: shortcutLabel(shortcuts.include || "I"),
    exclude: shortcutLabel(shortcuts.exclude || "E"),
    maybe: shortcutLabel(shortcuts.maybe || "M"),
  };
  const steps = [
    [t("Identität teilen"), t("Jede Person schickt ihre Identitätsdatei an die Leitung.")],
    [t("Review anlegen"), t("Die Leitung wählt den Review-Typ, importiert die Treffer und öffnet eine Stufe.")],
    [t("Pakete verteilen"), t("Jedes Mitglied bekommt ein Paket – verblindet nur mit den eigenen Stimmen.")],
    [t("Screenen"), t("Mit {include}, {exclude} und {maybe} geht es schnell. Danach eine Rückmeldung speichern.", keys)],
    [t("Zusammenführen"), t("Die Leitung liest Rückmeldungen ein, klärt Konflikte und schließt ab.")],
  ];

  return (
    <div className="home">
      <UsagePrompt />
      <SupportPrompt />
      <header className="home-head">
        <h1>{t("Hallo {name}", { name: me.name.split(" ")[0] })}</h1>
        <NavLink className="button primary" to="/neu">{t("Review anlegen …")}</NavLink>
      </header>

      {newcomer && start}

      <section className="home-part">
        <h2>{t("Deine Reviews")}</h2>
        {reviews !== null && reviews.length === 0 && (
          <p className="muted">{t("Noch keines. Lege eines an, lies das Paket einer Leitung ein oder beginne mit einem Lernmodul.")}</p>
        )}
        {active.length > 0 && (
          <ul className="review-list">
            {active.map((r) => (
              <li key={r.id}>
                <NavLink to={`/reviews/${r.id}`}>
                  <span className={r.color ? `tag-dot tag-${r.color}` : "tag-dot tag-none"} />
                  <span className="review-title">{r.title}</span>
                  {r.lesson && <Pill>{t("Übung")}</Pill>}
                  {r.progress && <span className="review-progress muted">{progressText(r)}</span>}
                  {r.role && <span className="muted">{ROLE_LABEL[r.role]}</span>}
                </NavLink>
              </li>
            ))}
          </ul>
        )}
        {archived > 0 && (
          <p className="muted">
            {active.length === 0 && t("Alle Reviews liegen im Archiv.")}{" "}
            <NavLink to="/archiv">{tn("{n} archiviertes Review", "{n} archivierte Reviews", archived)}</NavLink>
          </p>
        )}
      </section>

      <section className="home-part">
        <h2>{t("Weitere Wege")}</h2>
        <dl className="ways">
          <div>
            <dt>{t("Bei einem Review mitmachen")}</dt>
            <dd>
              <p>{t("Schick zuerst deine Identitätsdatei an die Leitung. Das Paket, das du dann bekommst, liest du hier ein.")}</p>
              <div className="inline-actions">
                <button onClick={onIdentity}>{t("Identitätsdatei speichern")}</button>
                <button onClick={onImport}>{t("Paket einlesen")}</button>
              </div>
            </dd>
          </div>
        </dl>
      </section>
      {!newcomer && start}
      {examples && <Examples onClose={() => setExamples(false)} />}
      {starting && <LearnStart module={starting} onClose={() => setStarting(null)} onIdentity={onIdentity} onImport={onImport} />}

      <section className="home-part">
        <h2>{t("So läuft ein Review")}</h2>
        <p className="muted">{t("Alle Entscheidungen werden signiert und lückenlos protokolliert. Zusammengearbeitet wird über Dateien.")}</p>
        <ol className="steps">
          {steps.map(([title, text]) => (
            <li key={title}>
              <strong>{title}</strong>
              <span>{text}</span>
            </li>
          ))}
        </ol>
      </section>
    </div>
  );
}

function Shell({ me }: { me: Person }) {
  const navigate = useNavigate();
  const [reviews, setReviews] = useState<ReviewListItem[] | null>(null);
  // Eine Meldung gilt für die Seite, auf der sie entstand; beim Wechsel der Seite oder des Bereichs verschwindet sie.
  const location = useLocation();
  const here = location.pathname + location.search;
  const [notice, setNoticeAt] = useState({ text: "", at: "" });
  const setNotice = (text: string, at = here) => setNoticeAt({ text, at });
  // Wer die Seite verlässt, sieht die Meldung bei der Rückkehr nicht noch einmal.
  useEffect(() => setNoticeAt((current) => (current.text && current.at !== here ? { text: "", at: "" } : current)), [here]);
  // Eine neue Seite, ein anderer Bereich oder Schritt beginnt oben, nicht an der Stelle der vorigen.
  const content = useRef<HTMLDivElement>(null);
  useEffect(() => {
    content.current?.scrollTo(0, 0);
  }, [here]);
  const [error, setError] = useState("");
  // Begriffe und Stufen des offenen Reviews für die Seitenleiste. Die Seite des Reviews meldet sie nach jedem
  // Laden; auf den Seiten einer Stufe lädt die Hülle sie selbst.
  const [tick, setTick] = useState(0);
  const [shared, setShared] = useState<{ reviewId: string; terms: Record<string, string>; stages: Stage[] }>({ reviewId: "", terms: {}, stages: [] });
  const shareTerms = useCallback((reviewId: string, terms: Record<string, string>, stages: Stage[]) => setShared({ reviewId, terms, stages }), []);
  const openReview = useMatch("/reviews/:reviewId/*")?.params.reviewId;
  const onReviewPage = useMatch("/reviews/:reviewId") !== null;
  useEffect(() => {
    if (!openReview || onReviewPage) return;
    let live = true;
    api.review(openReview).then((detail) => live && setShared({ reviewId: openReview, terms: detail.workflow.terms, stages: inFlowOrder(detail) })).catch(() => undefined);
    return () => {
      live = false;
    };
  }, [openReview, onReviewPage, location.pathname, tick]);
  const known = shared.reviewId === openReview;
  // Ein Übungsreview bringt sein Lernmodul mit: das Panel steht neben jeder seiner Seiten.
  const lesson = openReview && reviews?.some((r) => r.id === openReview && r.lesson) ? openReview : null;

  // Neu laden lässt auch die Stufen der Seitenleiste neu holen, etwa nach dem Schließen einer Stufe.
  const refresh = useCallback(() => {
    setTick((n) => n + 1);
    api.reviews().then(setReviews).catch((e) => setError(errorText(e)));
  }, []);
  useEffect(refresh, [refresh]);

  const actions = useGlobalActions(
    me,
    (message, reviewId) => {
      setError("");
      setNotice(message, reviewId ? `/reviews/${reviewId}` : here);
      refresh();
      if (reviewId) navigate(`/reviews/${reviewId}`);
    },
    (e) => {
      setNotice("");
      setError(e);
    },
  );

  // Der Menüeintrag „Einstellungen …“ (⌘,) der App meldet sich als Ereignis.
  useEffect(() => {
    if (!document.documentElement.classList.contains("native")) return;
    const stop = import("@tauri-apps/api/event").then(({ listen }) => listen("open-settings", () => navigate("/settings")));
    return () => void stop.then((off) => off()).catch(() => undefined);
  }, [navigate]);

  function newReview() {
    navigate("/neu");
  }

  return (
    <RefreshContext.Provider value={refresh}>
      <TermsContext.Provider value={shareTerms}>
      <div className="shell">
        <Sidebar me={me} reviews={reviews} terms={known ? shared.terms : {}} stages={known ? shared.stages : []} onImport={actions.importBundle} onNew={newReview} />
        <div className="content" ref={content}>
          <div className="content-drag" data-tauri-drag-region />
          <div className="toast-layer"><div id="toasts" /></div>
          <UpdateWatch atHome={location.pathname === "/"} />
          <UsageSeen />
          <main>
            {error && <Banner kind="error" onClose={() => setError("")}>{error}</Banner>}
            {notice.text && notice.at === here && <Banner kind="notice" onClose={() => setNotice("")}>{notice.text}</Banner>}
            <Routes>
              <Route path="/" element={<Home me={me} reviews={reviews} onImport={actions.importBundle} onIdentity={actions.exportIdentity} />} />
              <Route path="/neu" element={<NewReviewPage />} />
              <Route path="/archiv" element={<ArchivePage reviews={reviews} />} />
              <Route path="/settings" element={<SettingsPage me={me} onIdentity={actions.exportIdentity} />} />
              <Route path="/reviews/:reviewId" element={<ReviewPage />} />
              <Route path="/reviews/:reviewId/setup" element={<SetupPage />} />
              <Route path="/reviews/:reviewId/stages/:stageId" element={<StagePage />} />
              <Route path="/reviews/:reviewId/stages/:stageId/screen" element={<ScreeningPage />} />
              <Route path="/reviews/:reviewId/forms/:stageId" element={<FormStagePage />} />
              <Route path="/reviews/:reviewId/forms/:stageId/:recordId" element={<FormEntryPage />} />
              <Route path="*" element={<p>{t("Seite nicht gefunden.")}</p>} />
            </Routes>
          </main>
        </div>
        {lesson && <LearnPanel key={lesson} reviewId={lesson} />}
      </div>
      </TermsContext.Provider>
    </RefreshContext.Provider>
  );
}

function App() {
  const [me, setMe] = useState<Person | null | undefined>(undefined);
  const [pending, setPending] = useState<Person | null>(null);
  const [error, setError] = useState("");
  // Die Nutzungsbedingungen kommen vor allem anderen, auch vor der Identität.
  const [terms, setTerms] = useState<TermsState | null>(null);

  useEffect(() => {
    api.termsGet().then(setTerms).catch(() => setTerms({ due: false, change: false, version: "" }));
    (async () => {
      const found = await api.identity();
      // Gibt es die Identität schon, ist nur ihr Schlüssel noch nicht gelesen.
      if (!found) setPending(await api.pendingIdentity());
      setMe(found);
    })().catch((e) => setError(errorText(e)));
  }, []);

  if (error) return <div className="setup"><Banner kind="error">{error}</Banner></div>;
  if (me === undefined || terms === null) return <div className="setup" />;
  if (terms.due) return <TermsScreen change={terms.change} onAgreed={() => setTerms({ ...terms, due: false })} />;
  if (me === null && pending) return <Unlock person={pending} onDone={setMe} />;
  if (me === null) return <Setup onDone={setMe} />;
  return (
    <HashRouter>
      <Shell me={me} />
    </HashRouter>
  );
}

/** Zeichnet die App. Die Sprache steht beim Laden dieses Moduls schon fest (siehe `main.tsx`). */
export async function render() {
  // Fehler der Oberfläche, die niemand fängt, kommen ins technische Protokoll.
  watchWindow();
  // Der Kern spricht dieselbe Sprache wie die Oberfläche: Fehlermeldungen, Vorlagentexte, Leitlinien.
  await api.setLanguage(language).catch(() => undefined);
  createRoot(document.getElementById("root")!).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
}
