// Bausteine der Oberfläche: Icons, Kopfzeilen, Gruppen, Statuspillen, Kennzahlen.

import React, { createContext, useContext, useEffect, useRef, useId, useState } from "react";
import { createPortal } from "react-dom";

import { formatPercent, LanguageCode, LANGUAGES, t } from "./i18n";

const ICONS: Record<string, React.ReactNode> = {
  right: <path d="m9 5 7 7-7 7" />,
  left: <path d="m15 5-7 7 7 7" />,
  folder: <path d="M3 7a2 2 0 0 1 2-2h4l2 2.5h8a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7Z" />,
  stack: <><path d="m12 3 9 5-9 5-9-5 9-5Z" /><path d="m3 13 9 5 9-5" /></>,
  exchange: <><path d="M7 4 3 8l4 4" /><path d="M3 8h13" /><path d="m17 20 4-4-4-4" /><path d="M21 16H8" /></>,
  people: <><circle cx="9" cy="8" r="3.2" /><path d="M3 20c0-3.3 2.7-5.5 6-5.5s6 2.2 6 5.5" /><path d="M16 4.6a3.2 3.2 0 0 1 0 6.3" /><path d="M18 14.8c1.9.7 3 2.6 3 5.2" /></>,
  upload: <><path d="M12 15V4" /><path d="m7 9 5-5 5 5" /><path d="M5 20h14" /></>,
  download: <><path d="M12 4v11" /><path d="m7 10 5 5 5-5" /><path d="M5 20h14" /></>,
  list: <><path d="M9 6h11" /><path d="M9 12h11" /><path d="M9 18h11" /><circle cx="4.5" cy="6" r="1" /><circle cx="4.5" cy="12" r="1" /><circle cx="4.5" cy="18" r="1" /></>,
  shield: <><path d="M12 3 5 6v5c0 4.4 3 8.3 7 10 4-1.7 7-5.6 7-10V6l-7-3Z" /><path d="m9 12 2 2 4-4" /></>,
  plus: <><path d="M12 5v14" /><path d="M5 12h14" /></>,
  search: <><circle cx="11" cy="11" r="6.5" /><path d="m16 16 4.5 4.5" /></>,
  back: <path d="m15 5-7 7 7 7" />,
  chart: <><path d="M4 20V10" /><path d="M10 20V4" /><path d="M16 20v-7" /><path d="M21 20H3" /></>,
  play: <path d="M8 5v14l11-7L8 5Z" />,
  lock: <><rect x="5" y="11" width="14" height="9" rx="2" /><path d="M8 11V8a4 4 0 0 1 8 0v3" /></>,
  eye: <><path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12Z" /><circle cx="12" cy="12" r="2.8" /></>,
  flag: <><path d="M5 21V4" /><path d="M5 4h11l-2 4 2 4H5" /></>,
  key: <><circle cx="8" cy="15" r="4" /><path d="m11 12 9-9" /><path d="m17 6 3 3" /></>,
  inbox: <><path d="M4 13 6.5 5h11L20 13" /><path d="M4 13v6h16v-6h-5l-1.5 2h-3L9 13H4Z" /></>,
  file: <><path d="M14 3H6v18h12V7l-4-4Z" /><path d="M14 3v4h4" /></>,
  check: <path d="m5 12 4.5 4.5L19 7" />,
  x: <><path d="M6 6l12 12" /><path d="M18 6 6 18" /></>,
  help: <><circle cx="12" cy="12" r="9" /><path d="M9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.6.3-1 .9-1 1.6v.6" /><circle cx="12" cy="17" r=".6" /></>,
  globe: <><circle cx="12" cy="12" r="9" /><path d="M3 12h18" /><path d="M12 3c2.6 2.8 3.9 5.8 3.9 9s-1.300 6.2-3.9 9c-2.6-2.8-3.9-5.800-3.9-9S9.400 5.800 12 3Z" /></>,
  book: <><path d="M5 4.5h10.5a3 3 0 0 1 3 3V20H8a3 3 0 0 1-3-3V4.5Z" /><path d="M5 17a3 3 0 0 1 3-3h10.5" /></>,
  pen: <><path d="m4 20 1-4.5L16.5 4a2.1 2.1 0 0 1 3 3L8 18.5 4 20Z" /><path d="m14.5 6 3 3" /></>,
  spark: <><path d="M11 4.5 12.8 9.2 17.5 11l-4.7 1.8L11 17.5l-1.8-4.7L4.5 11l4.7-1.8L11 4.5Z" /><path d="M18.5 15.5v4M16.5 17.5h4" /></>,
  gear: <><circle cx="12" cy="12" r="3" /><path d="M12 3v2.5M12 18.5V21M3 12h2.5M18.5 12H21M5.6 5.6l1.8 1.8M16.6 16.6l1.8 1.8M5.6 18.4l1.8-1.8M16.6 7.4l1.8-1.8" /></>,
  chat: <><path d="M4 5h16v11H10l-4.5 4v-4H4V5Z" /><path d="M8 9h8" /><path d="M8 12.5h5" /></>,
  csv: <><path d="M14 3H6v18h12V7l-4-4Z" /><path d="M9 13h6" /><path d="M9 17h6" /></>,
  archive: <><rect x="3" y="4" width="18" height="5" rx="1" /><path d="M5 9v11h14V9" /><path d="M10 13h4" /></>,
};

export function Icon({ name, size = 16 }: { name: keyof typeof ICONS | string; size?: number }) {
  return (
    <svg
      className={name === "spark" ? "icon icon-ai" : "icon"}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.8}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {ICONS[name]}
    </svg>
  );
}

export function PageHeader({ title, subtitle, children, back, help }: {
  title: string;
  subtitle?: React.ReactNode;
  children?: React.ReactNode;
  back?: React.ReactNode;
  /** Steht ganz rechts oben, etwa das „?“ zur Leitlinie. */
  help?: React.ReactNode;
}) {
  return (
    <header className="page-header">
      {back && <div className="back">{back}</div>}
      <div className="page-header-row">
        <div>
          <h1>{title}</h1>
          {subtitle && <p className="subtitle">{subtitle}</p>}
        </div>
        {(children || help) && <div className="toolbar">{children}{help}</div>}
      </div>
    </header>
  );
}

export function Group({ title, footer, more, children, action }: {
  title?: string;
  /** Was man zum richtigen Handeln wissen muss: ein Satz, höchstens zwei. */
  footer?: React.ReactNode;
  /** Was man einmal wissen oder nachschlagen will; öffnet sich hinter „Mehr“. */
  more?: React.ReactNode;
  children: React.ReactNode;
  action?: React.ReactNode;
}) {
  return (
    <section className="group">
      {(title || action) && (
        <div className="group-head">
          {title && <h2>{title}</h2>}
          {action}
        </div>
      )}
      <div className="group-body">{children}</div>
      {footer && <p className="group-foot">{more ? <More as="span" className="" more={more}>{footer}</More> : footer}</p>}
    </section>
  );
}

export function Row({ children, className = "" }: { children: React.ReactNode; className?: string }) {
  return <div className={`row ${className}`}>{children}</div>;
}

// Farbe einer Pille nach ihrem Text, in der Sprache der Oberfläche und klein geschrieben.
const TONE: Record<string, string> = {
  [t("Verblindet").toLowerCase()]: "violet", [t("Entblindet").toLowerCase()]: "blue",
  [t("Offen").toLowerCase()]: "green", [t("Geschlossen").toLowerCase()]: "gray",
  owner: "blue", admin: "blue", reviewer: "green", viewer: "gray",
  [t("fertig")]: "green", [t("fehlgeschlagen")]: "red", [t("läuft")]: "yellow",
};

export function Pill({ children, tone }: { children: React.ReactNode; tone?: string }) {
  const resolved = tone ?? TONE[String(children).toLowerCase()] ?? "gray";
  return <span className={`pill pill-${resolved}`}>{children}</span>;
}

/**
 * Hinweis oder Fehler. Mit `onClose` ist es die Antwort auf einen Arbeitsschritt: Sie liegt oben über dem Inhalt
 * und bleibt beim Scrollen im Blickfeld (`banner-live`), damit sie auch sieht, wer weit unten auf einen Knopf gedrückt hat.
 */
export function Banner({ kind, children, onClose }: { kind: "error" | "notice" | "warning"; children: React.ReactNode; onClose?: () => void }) {
  // Eine Erfolgsmeldung geht von selbst wieder, damit sie nicht noch beim übernächsten Schritt dasteht:
  // nach einigen Sekunden, bei langem Text später. Fehler und Warnungen bleiben, bis jemand sie schließt.
  const close = useRef(onClose);
  close.current = onClose;
  const text = typeof children === "string" ? children : "";
  const live = !!onClose;
  useEffect(() => {
    if (kind !== "notice" || !live) return;
    const timer = window.setTimeout(() => close.current?.(), Math.min(30000, 6000 + text.length * 60));
    return () => window.clearTimeout(timer);
  }, [kind, live, text]);
  const inModal = useContext(InModal);
  const banner = (
    <div className={`banner banner-${kind}${onClose ? " banner-live" : ""}`} role={kind === "notice" ? "status" : "alert"}>
      <Icon name={kind === "error" ? "x" : kind === "warning" ? "flag" : "check"} />
      <span>{children}</span>
      {onClose && (
        <button className="plain" onClick={onClose} aria-label={t("Schließen")}>
          <Icon name="x" size={14} />
        </button>
      )}
    </div>
  );
  // Die Antwort auf einen Arbeitsschritt liegt über dem Inhalt (`#toasts` in der Hülle) statt im Fluss der Seite:
  // Wenn sie kommt oder geht, verrutscht nichts, und ein Klick trifft, worauf er zielte.
  const host = live && !inModal ? document.getElementById("toasts") : null;
  return host ? createPortal(banner, host) : banner;
}

/** Innerhalb eines Dialogs bleiben Meldungen im Dialog. */
const InModal = createContext(false);

/**
 * Dialog über dem Fenster: eine Aufgabe mit Anfang und Ende (docs/INTERFACE.md). Das Fenster darunter ist
 * abgedunkelt und ruht. Solange er offen ist, gehören ihm die Tasten: Esc ist „Abbrechen“, die Eingabetaste
 * löst `onEnter` aus, und die Kürzel der Seite darunter ruhen. Der Fokus geht beim Öffnen in den Dialog,
 * bleibt darin und kehrt beim Schließen dorthin zurück, woher er kam. In `footer` steht der eine gefüllte
 * Knopf, benannt nach dem, was er tut, daneben „Abbrechen“; ein Dialog, der eine Liste verwaltet, in der
 * jede Änderung sofort gilt, hat stattdessen nur „Fertig“.
 */
export function Modal({ title, onClose, onEnter, children, footer, wide = false, className = "", mark }: {
  title: string;
  /** Breiter, etwa für Listen mit Einzelansicht daneben. */
  wide?: boolean;
  className?: string;
  /** Zeichen vor dem Titel, etwa der Haken einer Meldung. */
  mark?: React.ReactNode;
  onClose: () => void;
  onEnter?: () => void;
  children: React.ReactNode;
  /** Pflicht: Jeder Dialog schließt über einen Knopf im Fuß („Abbrechen“ oder „Fertig“), nie nur mit Esc. */
  footer: React.ReactNode;
}) {
  const actions = useRef({ onClose, onEnter });
  actions.current = { onClose, onEnter };
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const before = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const inside = () => Array.from(box.current?.querySelectorAll<HTMLElement>(FOCUSABLE) ?? []).filter((el) => el.offsetParent !== null);
    // Das erste Feld bekommt den Fokus; gibt es keines, der Titel, damit der Dialog von oben gelesen wird.
    const first = box.current?.querySelector<HTMLElement>(".modal-body input:not([type=hidden]), .modal-body textarea, .modal-body select");
    (first ?? box.current?.querySelector<HTMLElement>("h2"))?.focus({ preventScroll: true });
    const onKey = (event: KeyboardEvent) => {
      event.stopPropagation();
      if (event.key === "Escape") {
        event.preventDefault();
        actions.current.onClose();
      } else if (event.key === "Enter" && actions.current.onEnter && !(event.target instanceof HTMLTextAreaElement) && !(event.target instanceof HTMLButtonElement)) {
        event.preventDefault();
        actions.current.onEnter();
      } else if (event.key === "Tab") {
        const list = inside();
        if (list.length === 0) return;
        const at = list.indexOf(document.activeElement as HTMLElement);
        if (event.shiftKey && at <= 0) {
          event.preventDefault();
          list[list.length - 1].focus();
        } else if (!event.shiftKey && (at === -1 || at === list.length - 1)) {
          event.preventDefault();
          list[0].focus();
        }
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      before?.focus({ preventScroll: true });
    };
  }, []);
  return createPortal(
    <div className="modal-layer">
      <div ref={box} className={["modal", wide ? "modal-wide" : "", className].filter(Boolean).join(" ")} role="dialog" aria-modal="true" aria-label={title}>
        <header>
          {mark}
          <h2 tabIndex={-1}>{title}</h2>
        </header>
        <div className="modal-body"><InModal.Provider value={true}>{children}</InModal.Provider></div>
        <footer>{footer}</footer>
      </div>
    </div>,
    document.body,
  );
}

/** Der Grund neben einem Knopf, der gerade nicht geht. Er steht da, nicht erst im Tooltip. */
export function Why({ when, children }: { when: boolean; children: React.ReactNode }) {
  return when ? <span className="why">{children}</span> : null;
}

const FOCUSABLE = "button:not(:disabled), [href], input:not(:disabled):not([type=hidden]), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex='-1'])";

const TICK = <path d="M4 12.5l5.2 5.2L20 6.5" />;

/**
 * Meldung für etwas, das geklappt hat und einen nächsten Schritt hat: Sie bleibt, bis sie geschlossen wird,
 * sagt im Titel mit dem Wort des Knopfes, was getan wurde („Exportieren“ ergibt „Exportiert“), und bietet den
 * nächsten Schritt als Knopf an. Ein Fehler wird nie so gezeigt: Er bleibt, wo er geschah, als Fehler markiert.
 */
export function Done({ title, actions, onClose, children }: {
  title: string;
  /** Die nächsten Schritte als Knöpfe; „Schließen“ kommt dahinter. */
  actions?: React.ReactNode;
  onClose: () => void;
  children: React.ReactNode;
}) {
  return (
    <Modal
      title={title}
      className="done"
      onClose={onClose}
      onEnter={onClose}
      mark={<svg className="done-mark" viewBox="0 0 24 24" aria-hidden="true">{TICK}</svg>}
      footer={<>{actions}<button className="primary" onClick={onClose}>{t("Schließen")}</button></>}
    >
      <div role="status">{children}</div>
    </Modal>
  );
}

/**
 * Kurze Bestätigung für etwas, das geklappt hat und nichts weiter braucht („Kopiert.“): der Haken in Grün
 * neben wenigen Worten, einem Screenreader gesagt, und nach einem Moment von selbst wieder weg. Mit `stays`
 * bleibt sie, wenn sie auch etwas zu lesen gibt (wohin eine Datei ging). Ein Fehler wird nie so gezeigt.
 */
export function Confirmed({ children, onGone, stays = false }: { children: React.ReactNode; onGone?: () => void; stays?: boolean }) {
  const gone = useRef(onGone);
  gone.current = onGone;
  useEffect(() => {
    if (stays) return;
    const waiting = window.setTimeout(() => gone.current?.(), 4000);
    return () => window.clearTimeout(waiting);
  }, [stays]);
  return (
    <span className="confirmed" role="status">
      <svg viewBox="0 0 24 24" aria-hidden="true">{TICK}</svg>
      {children}
    </span>
  );
}

/**
 * Arbeitszeichen für alles, was länger als eine Sekunde dauert: eine Linie, die weiter gezogen wird, in Worten,
 * was getan wird, wie weit es ist, wo sich zählen lässt, und ein Weg, es anzuhalten, wo es lange dauern kann.
 * Ein ausgegrauter Knopf allein sagt „geht nicht“, nicht „arbeitet“. Mit `ai` arbeitet die KI: blauer Punkt.
 */
export function Working({ children, done, total, count, onStop, ai = false }: {
  children: React.ReactNode;
  done?: number;
  total?: number;
  /** Die Zählung in Worten, statt „3 von 10“. */
  count?: string;
  onStop?: () => void;
  ai?: boolean;
}) {
  const counted = done !== undefined && total !== undefined && total > 0;
  const said = count ?? (counted ? t("{done} von {total}", { done: done!, total: total! }) : undefined);
  return (
    <div className={ai ? "working ai" : "working"} role="status">
      <span className="working-text">
        {children}
        {said && <span className="working-count"> {said}</span>}
      </span>
      {onStop && <button className="link" onClick={onStop}>{t("Anhalten")}</button>}
      {/* Bis das Erste getan ist, bewegt sich die Linie weiter: Ein Balken, der bei null steht, sagte „hängt“. */}
      {counted && done! > 0 ? <progress value={done} max={total} aria-label={said} /> : <span className="working-line" aria-hidden="true" />}
    </div>
  );
}

/**
 * Erklärung mit zweiter Ebene: der eine Weg, auf Wunsch mehr zu zeigen. Die erste Zeile steht immer da und
 * sagt, was man zum richtigen Handeln wissen muss (was an wen geht, was sich nicht zurücknehmen lässt): ein
 * Satz, höchstens zwei. `more` hält, was man einmal wissen oder nachschlagen will. Wozu jemand zustimmt, steht
 * nie dahinter. Geschlossen ist es bei jedem Zeichnen; eine dritte Ebene gibt es im Fenster nicht.
 */
export function More({ children, more, as: Tag = "p", className = "muted" }: {
  children: React.ReactNode;
  more: React.ReactNode;
  as?: "p" | "small" | "span";
  className?: string;
}) {
  const [open, setOpen] = useState(false);
  const id = useId();
  return (
    <Tag className={[className, "more"].filter(Boolean).join(" ")}>
      {children}{" "}
      <button type="button" className="link more-toggle" aria-expanded={open} aria-controls={id} onClick={() => setOpen(!open)}>
        {open ? t("Weniger") : t("Mehr")}
      </button>
      <span id={id} className="more-text" hidden={!open}>{more}</span>
    </Tag>
  );
}

/** Wo ein kleines Fenster neben einer Stelle im Fenster Platz hat. */
export function place(x: number, y: number, width: number, height: number): React.CSSProperties {
  return { left: Math.max(8, Math.min(x, window.innerWidth - width - 8)), top: Math.max(8, Math.min(y, window.innerHeight - height - 8)) };
}

/** Kleines Fenster an einer Stelle des Fensters; Esc oder ein Klick daneben schließt es. */
export function Popover({ at, label, onClose, children, width = 320 }: {
  at: { x: number; y: number };
  label: string;
  onClose: () => void;
  children: React.ReactNode;
  width?: number;
}) {
  const box = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.stopPropagation();
      close.current();
    };
    const onDown = (event: MouseEvent) => {
      if (!box.current?.contains(event.target as Node)) close.current();
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("mousedown", onDown, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("mousedown", onDown, true);
    };
  }, []);
  return createPortal(
    <div ref={box} className="popover" role="dialog" aria-label={label} style={{ ...place(at.x, at.y, width, 220), width }}>
      {children}
    </div>,
    document.body,
  );
}

export function Empty({ icon, title, children }: { icon: string; title: string; children?: React.ReactNode }) {
  return (
    <div className="empty">
      <div className="empty-icon"><Icon name={icon} size={22} /></div>
      <strong>{title}</strong>
      {children && <div className="empty-text">{children}</div>}
    </div>
  );
}

export function Segmented<T extends string>({ value, options, onChange, label }: {
  value: T;
  options: { value: T; label: string; icon?: string }[];
  onChange: (value: T) => void;
  label: string;
}) {
  return (
    <div className="segmented" role="tablist" aria-label={label}>
      {options.map((o) => (
        <button
          key={o.value}
          role="tab"
          aria-selected={value === o.value}
          className={value === o.value ? "active" : ""}
          onClick={() => onChange(o.value)}
        >
          {o.icon && <Icon name={o.icon} size={14} />}
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function Avatar({ name, size = 28 }: { name: string; size?: number }) {
  const initials = name.split(/\s+/).filter(Boolean).slice(0, 2).map((p) => p[0]?.toUpperCase()).join("") || "?";
  let hash = 0;
  for (const c of name) hash = (hash * 31 + c.charCodeAt(0)) % 360;
  return (
    <span className="avatar" style={{ width: size, height: size, fontSize: size * 0.4, background: `hsl(${hash} 45% 52%)` }}>
      {initials}
    </span>
  );
}

/** Verteilung der Entscheidungen. Reihenfolge und Farben sind mit dem Paletten-Validator geprüft
 *  (hell und dunkel, benachbarte Paare, Farbsehschwächen): positiv → unsicher → negativ, offen grau. */
export const DECISION_PARTS = [
  { key: "include", label: "Include", tone: "inc" },
  { key: "maybe", label: "Maybe", tone: "may" },
  { key: "needs_clarification", label: t("Nicht entscheidbar"), tone: "cla" },
  { key: "disagreement", label: t("Konflikt"), tone: "dis" },
  { key: "exclude", label: "Exclude", tone: "exc" },
  { key: "pending", label: t("Offen"), tone: "pen" },
] as const;

export function DecisionBar({ counts }: { counts: Record<string, number> }) {
  const total = DECISION_PARTS.reduce((s, p) => s + (counts[p.key] ?? 0), 0);
  const label = DECISION_PARTS.map((p) => `${p.label} ${counts[p.key] ?? 0}`).join(", ");
  return (
    <div className="decision-bar" role="img" aria-label={t("Entscheidungen: {list}", { list: label })}>
      {total > 0 &&
        DECISION_PARTS.filter((p) => (counts[p.key] ?? 0) > 0).map((p) => {
          const n = counts[p.key] ?? 0;
          return (
            <span
              key={p.key}
              className={`seg seg-${p.tone}`}
              style={{ flexGrow: n }}
              title={`${p.label}: ${n} (${formatPercent(Math.round((n / total) * 100))})`}
            />
          );
        })}
    </div>
  );
}

export function Stat({ label, value, detail, tone }: { label: string; value: React.ReactNode; detail?: React.ReactNode; tone?: string }) {
  return (
    <div className="stat">
      <span className="stat-label">
        {tone && <span className={`dot dot-${tone}`} />}
        {label}
      </span>
      <span className="stat-value">{value}</span>
      {detail && <span className="stat-detail">{detail}</span>}
    </div>
  );
}

export function Kbd({ children }: { children: React.ReactNode }) {
  return <kbd>{children}</kbd>;
}

/** Auswahl einer Sprache der App. */
export function LanguageSelect({ value, onChange, label }: { value: LanguageCode; onChange: (code: LanguageCode) => void; label: string }) {
  return (
    <select className="language-select" value={value} aria-label={label} title={label} onChange={(e) => onChange(e.target.value as LanguageCode)}>
      {LANGUAGES.map((l) => <option key={l.code} value={l.code}>{l.name}</option>)}
    </select>
  );
}

/** Ein Schritt einer [`StepList`]. */
export interface StepItem {
  id: string;
  title: string;
  done: boolean;
  /** Gerade erst erledigt: Der Haken zeigt es einmal. */
  fresh?: boolean;
  /** Was unter dem aufgeklappten Schritt steht. */
  children?: React.ReactNode;
}

/**
 * Schritte, die man der Reihe nach tut. Erledigte tragen den Haken, der nächste ist hervorgehoben; genau
 * einer ist aufgeklappt (`open`), und ein Klick auf einen Titel klappt diesen auf. `from` ist die Nummer
 * des ersten Schritts, wenn die Liste eine längere Folge fortsetzt.
 */
export function StepList({ steps, current, open, onOpen, from = 1 }: {
  steps: StepItem[];
  /** Der nächste offene Schritt. */
  current: string | null;
  open: string | null;
  onOpen: (id: string | null) => void;
  from?: number;
}) {
  return (
    <ol className="step-list">
      {steps.map((step, i) => {
        const isOpen = step.id === open;
        const state = step.done ? "done" : step.id === current ? "current" : "ahead";
        return (
          <li key={step.id} className={`step-item ${state}${isOpen ? " open" : ""}`} data-step={step.id}>
            <button type="button" className="step-head" aria-expanded={isOpen} onClick={() => onOpen(isOpen ? null : step.id)}>
              <span className={`step-mark${step.fresh ? " fresh" : ""}`} aria-hidden="true">
                {step.done ? <svg viewBox="0 0 24 24">{TICK}</svg> : from + i}
              </span>
              <span className="step-title">{step.title}</span>
              {step.done && <span className="sr-only">{t("erledigt")}</span>}
            </button>
            {isOpen && step.children && <div className="step-body">{step.children}</div>}
          </li>
        );
      })}
    </ol>
  );
}

/**
 * Begleiter: ein Panel, das rechts neben der Seite steht und bleibt, während man in ihr arbeitet (das
 * Lernmodul). Es liegt nicht über dem Inhalt und sperrt nichts. Eingeklappt ist es ein schmaler Streifen
 * mit dem Stand; so steht es auf Seiten, die die ganze Breite brauchen.
 */
export function Companion({ label, title, done, total, open, onToggle, children, footer }: {
  /** Was das Panel ist, in einem Wort („Lernmodul“). */
  label: string;
  title: string;
  done: number;
  total: number;
  open: boolean;
  onToggle: () => void;
  children: React.ReactNode;
  footer?: React.ReactNode;
}) {
  if (!open) {
    return (
      <aside className="companion rail focus-hide" aria-label={label}>
        <button type="button" className="plain" onClick={onToggle} title={t("{label} zeigen", { label })} aria-label={t("{label} zeigen", { label })}>
          <Icon name="left" size={15} />
        </button>
        <span className="companion-count" title={title}>{done}/{total}</span>
      </aside>
    );
  }
  return (
    <aside className="companion focus-hide" aria-label={label}>
      <header>
        <div>
          <span className="companion-label">{label}</span>
          <strong>{title}</strong>
        </div>
        <button type="button" className="plain" onClick={onToggle} title={t("Einklappen")} aria-label={t("Einklappen")}>
          <Icon name="right" size={15} />
        </button>
      </header>
      <div className="companion-progress" role="status">
        <span className="progress-line"><span style={{ width: `${total ? (100 * done) / total : 0}%` }} /></span>
        <small>{t("{done} von {total} Schritten erledigt", { done, total })}</small>
      </div>
      <div className="companion-body">{children}</div>
      {footer && <footer>{footer}</footer>}
    </aside>
  );
}
