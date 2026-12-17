// Vorschau eines Volltexts: Blättern, Zoom, Suche, Markierungen und Kommentare. Die Datei bleibt, wie sie
// ist: Markierungen stehen im Log des Reviews und liegen als eigene Ebene über der Seite.
// Den Inhalt liefert der Rust-Kern nach Prüfung von Pfad und Prüfsumme; die WebView liest keine Datei selbst.

import React, { forwardRef, useCallback, useEffect, useImperativeHandle, useRef, useState } from "react";
import { getDocument, GlobalWorkerOptions, TextLayer } from "pdfjs-dist/legacy/build/pdf.mjs";
import type { PDFDocumentProxy, RenderTask } from "pdfjs-dist/legacy/build/pdf.mjs";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import "pdfjs-dist/web/pdf_viewer.css";

import { open } from "@tauri-apps/plugin-dialog";
import { api, errorText, Highlight, HIGHLIGHT_COLORS, HIGHLIGHT_UNITS, HighlightRect, Hit } from "./api";
import type { Marks } from "./highlights";
import { PdfTerms, TermPopover } from "./Thesaurus";
import { formatPercent, t, tn } from "./i18n";
import { Banner, Icon, place, Confirmed } from "./ui";

GlobalWorkerOptions.workerSrc = workerUrl;

const ZOOM_STEPS = [0.5, 0.75, 1, 1.25, 1.5, 2, 3];
type Size = { w: number; h: number };

/** Hebt in einer gerenderten Textebene die Stücke hervor, die den Suchbegriff enthalten. */
function mark(layer: Element | null, query: string) {
  const q = query.trim().toLowerCase();
  layer?.querySelectorAll("span").forEach((span) => {
    span.classList.toggle("hit", q.length >= 2 && (span.textContent ?? "").toLowerCase().includes(q));
  });
}

const COLOR_LABEL: Record<string, string> = {
  yellow: t("Gelb"), green: t("Grün"), blue: t("Blau"), pink: t("Rosa"), orange: t("Orange"), purple: t("Violett"),
};
// Die zuletzt benutzte Farbe gilt für „Kommentieren“ ohne Farbwahl.
let lastColor: string = HIGHLIGHT_COLORS[0];

/**
 * Macht aus den Rechtecken einer Auswahl eines je Zeile, in Zehntausendsteln der Seite. Der Browser meldet
 * je Textstück ein Rechteck, oft doppelt; Stücke auf einer Zeile, die aneinanderstoßen, werden eins.
 */
function lineRects(found: DOMRect[], page: DOMRect): HighlightRect[] {
  const boxes = found
    .map((r) => ({ l: Math.max(r.left, page.left), t: Math.max(r.top, page.top), r: Math.min(r.right, page.right), b: Math.min(r.bottom, page.bottom) }))
    .filter((r) => r.r - r.l > 1 && r.b - r.t > 1 && r.b - r.t < page.height * 0.2)
    .sort((a, b) => a.t - b.t || a.l - b.l);
  const lines: typeof boxes = [];
  for (const box of boxes) {
    const height = box.b - box.t;
    const same = lines.find((line) => {
      const overlap = Math.min(line.b, box.b) - Math.max(line.t, box.t);
      return overlap > 0.5 * Math.min(height, line.b - line.t) && box.l <= line.r + height && box.r >= line.l - height;
    });
    if (same) {
      same.l = Math.min(same.l, box.l);
      same.t = Math.min(same.t, box.t);
      same.r = Math.max(same.r, box.r);
      same.b = Math.max(same.b, box.b);
    } else {
      lines.push({ ...box });
    }
  }
  const unit = (value: number, size: number) => Math.min(HIGHLIGHT_UNITS, Math.max(0, Math.round((value / size) * HIGHLIGHT_UNITS)));
  return lines.slice(0, 200).map((line) => {
    const x = Math.min(unit(line.l - page.left, page.width), HIGHLIGHT_UNITS - 1);
    const y = Math.min(unit(line.t - page.top, page.height), HIGHLIGHT_UNITS - 1);
    const w = Math.max(1, Math.min(unit(line.r - line.l, page.width), HIGHLIGHT_UNITS - x));
    const h = Math.max(1, Math.min(unit(line.b - line.t, page.height), HIGHLIGHT_UNITS - y));
    return [x, y, w, h];
  });
}

const percent = (value: number) => `${value / (HIGHLIGHT_UNITS / 100)}%`;

/** Text einer Seite, wie der Kern ihn durchsucht, mit dem Anfang jedes Stücks der Textebene darin. */
interface PageText {
  text: string;
  starts: number[];
  strs: string[];
  divs: HTMLElement[];
}

function pageText(layer: TextLayer, items: { str: string; hasEOL: boolean }[]): PageText {
  const divs = layer.textDivs as HTMLElement[];
  const strs = layer.textContentItemsStr as string[];
  const starts: number[] = [];
  let text = "";
  for (let i = 0; i < divs.length; i += 1) {
    starts.push(text.length);
    text += strs[i] + (items[i]?.hasEOL ? "\n" : "");
  }
  return { text, starts, strs, divs };
}

/** Textknoten und Stelle darin für eine Stelle im Seitentext; am Ende eines Treffers zählt das Stück davor. */
function locate(page: PageText, pos: number, end: boolean): { node: Node; offset: number } | null {
  const order = end ? [...page.starts.keys()].reverse() : [...page.starts.keys()];
  for (const i of order) {
    const node = page.divs[i]?.firstChild;
    const from = page.starts[i];
    const to = from + page.strs[i].length;
    if (!node || to === from) continue;
    if (!end && pos < to) return { node, offset: Math.max(0, pos - from) };
    if (end && pos > from) return { node, offset: Math.min(to, pos) - from };
  }
  return null;
}

/**
 * Text für den Vergleich mit einem Zitat: klein, ohne Leerraum, ohne Trennstrich am Zeilenende und mit
 * einfachen Anführungszeichen. `map` nennt zu jedem Zeichen die Stelle im Original. So findet sich eine
 * Belegstelle auch dann, wenn die Textebene anders umbricht oder Leerzeichen fehlen.
 */
export function foldQuote(text: string): { text: string; map: number[] } {
  let out = "";
  const map: number[] = [];
  for (let i = 0; i < text.length; i += 1) {
    const c = text[i];
    if (/\s/.test(c) || c === "\u00ad") continue;
    if ((c === "-" || c === "\u2010") && /^\s*\n/.test(text.slice(i + 1, i + 4))) continue;
    const plain = c.replace(/[„“”«»]/g, '"').replace(/[‚‘’‹›]/g, "'").replace(/[‐‑–—]/g, "-").toLowerCase();
    for (const p of plain) {
      out += p;
      map.push(i);
    }
  }
  return { text: out, map };
}

/** Stelle eines Zitats in einem Text, in Zeichen des Originals; erst das ganze Zitat, dann sein Anfang. */
export function findIn(text: string, quote: string): { start: number; end: number } | null {
  const hay = foldQuote(text);
  const needle = foldQuote(quote).text;
  if (needle.length < 4) return null;
  for (const wanted of [needle, needle.slice(0, 60), needle.slice(0, 30)]) {
    if (wanted.length < 4) continue;
    const at = hay.text.indexOf(wanted);
    if (at >= 0) return { start: hay.map[at], end: hay.map[at + wanted.length - 1] + 1 };
  }
  return null;
}

/** Eine gesuchte Stelle im Volltext, etwa die Belegstelle eines KI-Vorschlags. */
interface Seek {
  page: number;
  text: string;
  /** Zählt bei jeder Suche hoch, damit dieselbe Stelle erneut aufblitzt. */
  id: number;
}

/** Ein Treffer des Begriffsverzeichnisses auf einer Seite, als Rechtecke je Zeile. */
interface TermMark {
  rects: HighlightRect[];
  hit: Hit;
  word: string;
}

function PdfPage({ doc, n, scale, base, query, root, marks, flash, terms, seek }: {
  doc: PDFDocumentProxy;
  n: number;
  scale: number;
  base: Size;
  query: string;
  root: React.RefObject<HTMLDivElement>;
  /** Markierungen auf dieser Seite. */
  marks: Highlight[];
  /** Die Markierung, zu der gerade gesprungen wurde. */
  flash: string;
  terms?: PdfTerms;
  /** Gesuchte Stelle, wenn sie auf dieser Seite liegt. */
  seek: Seek | null;
}) {
  const holder = useRef<HTMLDivElement>(null);
  const [ready, setReady] = useState(0);
  const [seekRects, setSeekRects] = useState<HighlightRect[]>([]);
  const content = useRef<HTMLDivElement>(null);
  const current = useRef(query);
  const [visible, setVisible] = useState(false);
  const [size, setSize] = useState(base);
  current.current = query;
  const termsNow = useRef(terms);
  termsNow.current = terms;
  const pageTextRef = useRef<PageText | null>(null);
  const found = useRef(new Map<string, Hit[]>());
  const [termMarks, setTermMarks] = useState<TermMark[]>([]);

  // Begriffe sucht der Kern im Text der Seite; die Stellen werden über die Textebene zu Rechtecken.
  const drawTerms = useCallback(async () => {
    const page = pageTextRef.current;
    const wanted = termsNow.current;
    const element = holder.current;
    if (!page || !wanted?.on || !element || !page.text.trim()) {
      setTermMarks([]);
      return;
    }
    let hits = found.current.get(page.text);
    if (!hits) {
      hits = await wanted.find(page.text);
      found.current.set(page.text, hits);
    }
    if (pageTextRef.current !== page) return;
    const box = element.getBoundingClientRect();
    const out: TermMark[] = [];
    for (const hit of hits) {
      const from = locate(page, hit.start, false);
      const to = locate(page, hit.end, true);
      if (!from || !to) continue;
      const range = document.createRange();
      try {
        range.setStart(from.node, from.offset);
        range.setEnd(to.node, to.offset);
      } catch {
        continue;
      }
      const rects = lineRects(Array.from(range.getClientRects()), box);
      if (rects.length > 0) out.push({ rects, hit, word: page.text.slice(hit.start, hit.end) });
    }
    setTermMarks(out);
  }, []);

  // Gerendert wird nur, was in der Nähe des sichtbaren Ausschnitts liegt; große Dateien bleiben so flüssig.
  useEffect(() => {
    const element = holder.current;
    if (!element) return;
    const observer = new IntersectionObserver(([entry]) => setVisible(entry.isIntersecting), { root: root.current, rootMargin: "120% 0px" });
    observer.observe(element);
    return () => observer.disconnect();
  }, [root]);

  useEffect(() => {
    const element = content.current;
    if (!visible || !element) return;
    let stale = false;
    let task: RenderTask | null = null;
    let layer: TextLayer | null = null;
    (async () => {
      const page = await doc.getPage(n);
      if (stale) return;
      const viewport = page.getViewport({ scale });
      setSize({ w: viewport.width / scale, h: viewport.height / scale });
      const ratio = window.devicePixelRatio || 1;
      const canvas = document.createElement("canvas");
      canvas.width = Math.floor(viewport.width * ratio);
      canvas.height = Math.floor(viewport.height * ratio);
      canvas.style.width = `${viewport.width}px`;
      canvas.style.height = `${viewport.height}px`;
      const text = document.createElement("div");
      text.className = "textLayer";
      holder.current?.style.setProperty("--scale-factor", String(scale));
      element.replaceChildren(canvas, text);
      task = page.render({ canvasContext: canvas.getContext("2d")!, viewport, transform: ratio !== 1 ? [ratio, 0, 0, ratio, 0, 0] : undefined });
      await task.promise;
      const source = await page.getTextContent();
      layer = new TextLayer({ textContentSource: source, container: text, viewport });
      await layer.render();
      if (stale) return;
      mark(text, current.current);
      const items = source.items.filter((item) => "str" in item) as { str: string; hasEOL: boolean }[];
      pageTextRef.current = pageText(layer, items);
      setReady((r) => r + 1);
      void drawTerms();
    })().catch(() => undefined); // abgebrochenes Rendern beim Weiterblättern ist kein Fehler
    return () => {
      stale = true;
      task?.cancel();
      layer?.cancel();
      element.replaceChildren();
      pageTextRef.current = null;
      setTermMarks([]);
    };
  }, [visible, doc, n, scale, drawTerms]);

  useEffect(() => mark(holder.current?.querySelector(".textLayer") ?? null, query), [query]);

  // Eine gesuchte Stelle blitzt kurz auf, sobald die Textebene der Seite steht.
  useEffect(() => {
    const page = pageTextRef.current;
    const element = holder.current;
    if (!seek || !page || !element) return;
    const at = findIn(page.text, seek.text);
    const from = at && locate(page, at.start, false);
    const to = at && locate(page, at.end, true);
    if (!from || !to) return;
    const range = document.createRange();
    try {
      range.setStart(from.node, from.offset);
      range.setEnd(to.node, to.offset);
    } catch {
      return;
    }
    const rects = lineRects(Array.from(range.getClientRects()), element.getBoundingClientRect());
    setSeekRects(rects);
    element.querySelector(".pdf-seek")?.scrollIntoView({ block: "center" });
    const timer = window.setTimeout(() => setSeekRects([]), 2600);
    return () => window.clearTimeout(timer);
  }, [seek, ready]);

  useEffect(() => {
    if (seekRects.length > 0) holder.current?.querySelector(".pdf-seek")?.scrollIntoView({ block: "center" });
  }, [seekRects]);
  useEffect(() => {
    drawTerms().catch(() => setTermMarks([]));
  }, [terms?.on, terms?.find, drawTerms]);

  // Die Ebene der Markierungen liegt über dem Text und nimmt keine Klicks an; so bleibt der Text wählbar.
  return (
    <div className="pdf-page" data-page={n} ref={holder} style={{ width: size.w * scale, height: size.h * scale }}>
      <div ref={content} />
      {termMarks.length > 0 && (
        <div className="pdf-terms" aria-hidden="true">
          {termMarks.map((term, index) =>
            term.rects.map(([x, y, w, h], i) => (
              <span
                key={`${index}-${i}`}
                className={`pdf-term term-${term.hit.kind}`}
                data-kind={term.hit.kind}
                data-term={term.hit.term ?? ""}
                data-word={term.word}
                style={{ left: percent(x), top: percent(y), width: percent(w), height: percent(h) }}
              />
            )),
          )}
        </div>
      )}
      <div className="pdf-marks" aria-hidden="true">
        {marks.map((mark) => (
          <React.Fragment key={`${mark.actor_id}-${mark.id}`}>
            {mark.rects.map(([x, y, w, h], i) => (
              <span
                key={i}
                className={`pdf-mark mark-${mark.color}${flash === mark.id ? " flash" : ""}`}
                data-mark={i === 0 ? mark.id : undefined}
                style={{ left: percent(x), top: percent(y), width: percent(w), height: percent(h) }}
              />
            ))}
            {mark.note && <span className={`pdf-mark-note mark-${mark.color}`} style={{ left: percent(mark.rects[0][0]), top: percent(mark.rects[0][1]) }} />}
          </React.Fragment>
        ))}
        {seekRects.map(([x, y, w, h], i) => (
          <span key={`seek-${i}`} className="pdf-seek" style={{ left: percent(x), top: percent(y), width: percent(w), height: percent(h) }} />
        ))}
      </div>
    </div>
  );
}

function Swatches({ value, onPick }: { value?: string; onPick: (color: string) => void }) {
  return (
    <span className="mark-swatches" role="group" aria-label={t("Farbe")}>
      {HIGHLIGHT_COLORS.map((color) => (
        <button
          key={color}
          type="button"
          className={`mark-swatch mark-${color}`}
          aria-pressed={value === undefined ? undefined : value === color}
          aria-label={COLOR_LABEL[color]}
          title={COLOR_LABEL[color]}
          onClick={() => onPick(color)}
        />
      ))}
    </span>
  );
}

/** Kommentar, Farbe und Löschen zu einer Markierung. Der Kommentar wird beim Verlassen des Feldes gespeichert. */
function MarkEditor({ mark, at, marks, take, onClose }: {
  mark: Highlight;
  at: { x: number; y: number };
  marks: Marks;
  take?: QuoteTarget;
  onClose: () => void;
}) {
  const [note, setNote] = useState(mark.note);
  const saved = useRef(mark.note);

  async function save(color = mark.color) {
    if (!mark.editable || (note.trim() === saved.current && color === mark.color)) return;
    saved.current = note.trim();
    await marks.onUpdate(mark, color, note);
  }

  // Ein Klick daneben oder Escape schließt das Fenster, bevor das Feld den Fokus verliert: Der Kommentar wird
  // deshalb auch beim Schließen gespeichert, sonst ginge er ohne Meldung verloren.
  const latest = useRef(note);
  latest.current = note;
  useEffect(
    () => () => {
      const text = latest.current;
      if (!mark.editable || text.trim() === saved.current) return;
      saved.current = text.trim();
      void Promise.resolve(marks.onUpdate(mark, mark.color, text)).catch(() => undefined);
    },
    // nur beim Schließen; Markierung und Befehle bleiben, solange das Fenster offen ist
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [],
  );

  return (
    <div className="mark-editor" style={place(at.x, at.y + 10, 300, 260)} role="dialog" aria-label={t("Markierung")}>
      <p className="mark-who">
        <span className={`mark-dot mark-${mark.color}`} />
        {mark.mine ? t("Deine Markierung") : mark.name}, {mark.stage_name}, {t("S. {page}", { page: mark.page })}
      </p>
      {mark.text && <blockquote className="mark-quote">{mark.text}</blockquote>}
      {mark.editable ? (
        <>
          <textarea
            value={note}
            autoFocus={!mark.note}
            rows={3}
            maxLength={4000}
            placeholder={t("Kommentar …")}
            aria-label={t("Kommentar")}
            onChange={(e) => setNote(e.target.value)}
            onBlur={() => void save()}
            onKeyDown={(e) => {
              if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) void save().then(onClose);
            }}
          />
          <Swatches
            value={mark.color}
            onPick={(color) => {
              lastColor = color;
              void save(color);
            }}
          />
        </>
      ) : (
        mark.note && <p className="mark-note">{mark.note}</p>
      )}
      <div className="mark-actions">
        {mark.text && take && <TakeButtons take={take} onTake={(to) => void save().then(() => take.onTake(mark, to)).then(onClose)} />}
        {mark.text && <CopyButton text={mark.text} label={t("Zitat kopieren")} />}
        {mark.editable && <button className="small" onClick={() => void marks.onRemove(mark).then(onClose)}>{t("Löschen")}</button>}
        <button className="small" onClick={() => void save().then(onClose)}>{t("Schließen")}</button>
      </div>
    </div>
  );
}

/** Felder, in die der Text einer Markierung übernommen werden kann. */
export interface QuoteTarget {
  /** Das zuletzt angeklickte Feld; leer, wenn noch keines gewählt ist. */
  label: string;
  /** Alle Felder, die Text aufnehmen, mit ihrem Platz (`feld` oder `feld#n`). */
  choices: { place: string; label: string }[];
  /** Ohne `place` geht der Text in das zuletzt angeklickte Feld. */
  onTake: (mark: Highlight, place?: string) => void | Promise<void>;
}

/** „In „Feld“ übernehmen“ für das zuletzt angeklickte Feld und eine Auswahl aller übrigen. */
function TakeButtons({ take, onTake }: { take: QuoteTarget; onTake: (place?: string) => void }) {
  return (
    <>
      {take.label && (
        <button className="small primary" onClick={() => onTake()}>
          {t("In „{field}“ übernehmen", { field: take.label })}
        </button>
      )}
      {take.choices.length > 0 && (
        <select
          className="small mark-take-to"
          value=""
          aria-label={t("In ein Feld übernehmen")}
          onChange={(e) => e.target.value && onTake(e.target.value)}
        >
          <option value="">{take.label ? t("Anderes Feld …") : t("In Feld übernehmen …")}</option>
          {take.choices.map((c) => <option key={c.place} value={c.place}>{c.label}</option>)}
        </select>
      )}
    </>
  );
}

/** Kopiert Text in die Zwischenablage und bestätigt es kurz. */
function CopyButton({ text, label }: { text: string; label: string }) {
  const [copied, setCopied] = useState(false);
  return copied
    ? <Confirmed onGone={() => setCopied(false)}>{t("Kopiert")}</Confirmed>
    : <button className="small" onClick={() => navigator.clipboard.writeText(text).then(() => setCopied(true)).catch(() => undefined)}>{label}</button>;
}

/** Was eine Seite mit dem Leser von außen tun kann. */
export interface PdfHandle {
  /** Ob das Dokument geladen ist. */
  ready: () => boolean;
  goTo: (page: number) => void;
  /** Springt zu einer Markierung; `false`, wenn sie nicht eingezeichnet ist. */
  showMark: (id: string) => boolean;
  /**
   * Sucht ein Zitat, zuerst auf der genannten Seite, dann im ganzen Dokument, springt hin und lässt es
   * aufblitzen. Ohne Fund springt der Leser nur auf die Seite; dann `false`.
   */
  findQuote: (page: number | null, text: string) => Promise<boolean>;
}

/** Eine Auswahl im Text, die noch keine Markierung ist. */
interface Draft {
  page: number;
  rects: HighlightRect[];
  text: string;
  x: number;
  y: number;
}

/** Der Text eines PDFs je Seite, etwa für den KI-Vorschlag zur Extraktion. Zeilenenden bleiben erhalten. */
export async function pdfPages(data: ArrayBuffer): Promise<string[]> {
  const task = getDocument({ data: new Uint8Array(data), isEvalSupported: false });
  try {
    const doc = await task.promise;
    const pages: string[] = [];
    for (let n = 1; n <= doc.numPages; n += 1) {
      const content = await (await doc.getPage(n)).getTextContent();
      pages.push(content.items.map((item) => ("str" in item ? item.str + (item.hasEOL ? "\n" : " ") : "")).join(""));
    }
    return pages;
  } finally {
    await task.destroy();
  }
}

export const PdfView = forwardRef<PdfHandle, {
  load: () => Promise<ArrayBuffer>;
  onExternal?: () => void;
  /** Markierungen zu diesem Volltext; ohne Angabe ist der Leser eine reine Vorschau. */
  marks?: Marks;
  /** Begriffe des Verzeichnisses als eigene Ebene; ein Klick darauf zeigt die Definition. */
  terms?: PdfTerms;
  /** Feld, in das der Text einer Markierung übernommen werden kann. */
  take?: QuoteTarget;
  /** Review des Volltexts: Fehlt der Ordner auf diesem Rechner, lässt er sich hier verknüpfen. */
  reviewId?: string;
}>(function PdfView({ load, onExternal, marks, terms, take, reviewId }, ref) {
  const scroller = useRef<HTMLDivElement>(null);
  const texts = useRef<string[] | null>(null);
  const [doc, setDoc] = useState<PDFDocumentProxy | null>(null);
  const [base, setBase] = useState<Size>({ w: 595, h: 842 });
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const [zoom, setZoom] = useState<number | null>(null);
  const [fit, setFit] = useState(1);
  const [page, setPage] = useState(1);
  const [input, setInput] = useState("");
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<{ pages: number[]; total: number } | null>(null);
  const [searching, setSearching] = useState(false);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [editing, setEditing] = useState<{ id: string; actor: string; x: number; y: number } | null>(null);
  const [listed, setListed] = useState(false);
  const [flash, setFlash] = useState("");
  const [seek, setSeek] = useState<Seek | null>(null);
  const [notice, setNotice] = useState("");
  const pagesText = useRef<string[] | null>(null);
  const [term, setTerm] = useState<{ word: string; kind: Hit["kind"]; term: string | null; at: { x: number; y: number } } | null>(null);
  const all = marks?.items ?? [];
  const drawn = all.filter((mark) => !mark.stale);
  const edited = editing ? all.find((mark) => mark.id === editing.id && mark.actor_id === editing.actor) : undefined;

  useEffect(() => {
    let stale = false;
    let task: ReturnType<typeof getDocument> | null = null;
    setDoc(null);
    setError("");
    setFound(null);
    setQuery("");
    setInput("");
    setPage(1);
    setSeek(null);
    texts.current = null;
    pagesText.current = null;
    (async () => {
      const data = await load();
      if (stale) return;
      task = getDocument({ data: new Uint8Array(data), isEvalSupported: false });
      const loaded = await task.promise;
      const first = (await loaded.getPage(1)).getViewport({ scale: 1 });
      if (stale) return;
      setBase({ w: first.width, h: first.height });
      setDoc(loaded);
    })().catch((e) => !stale && setError(errorText(e)));
    return () => {
      stale = true;
      task?.destroy();
    };
  }, [load, attempt]);

  // „Breite“ passt die Seite in die Spalte ein und folgt der Fenstergröße.
  useEffect(() => {
    const element = scroller.current;
    if (!element) return;
    const measure = () => setFit(Math.min(1.5, Math.max(0.4, (element.clientWidth - 36) / base.w)));
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, [base, doc]);

  const scale = zoom ?? fit;

  const goTo = useCallback((n: number) => {
    scroller.current?.querySelector(`[data-page="${n}"]`)?.scrollIntoView({ block: "start" });
  }, []);

  function onScroll() {
    const element = scroller.current;
    if (!element) return;
    const line = element.scrollTop + element.clientHeight / 3;
    const pages = Array.from(element.querySelectorAll<HTMLElement>(".pdf-page"));
    const at = pages.findIndex((p) => p.offsetTop + p.offsetHeight > line);
    setPage(at < 0 ? pages.length : at + 1);
  }

  function step(direction: 1 | -1) {
    const next = direction > 0 ? ZOOM_STEPS.find((z) => z > scale + 0.01) : [...ZOOM_STEPS].reverse().find((z) => z < scale - 0.01);
    if (next) setZoom(next);
  }

  /** Sucht in allen Seiten; die Eingabetaste springt danach von Fundseite zu Fundseite. */
  async function search(event: React.FormEvent) {
    event.preventDefault();
    const q = input.trim().toLowerCase();
    if (!doc || q.length < 2) {
      setQuery("");
      setFound(null);
      return;
    }
    if (q === query && found) {
      const next = found.pages.find((p) => p > page) ?? found.pages[0];
      if (next) goTo(next);
      return;
    }
    setSearching(true);
    try {
      if (!texts.current) {
        const all: string[] = [];
        for (let n = 1; n <= doc.numPages; n += 1) {
          const content = await (await doc.getPage(n)).getTextContent();
          all.push(content.items.map((item) => ("str" in item ? item.str : "")).join(" ").toLowerCase());
        }
        texts.current = all;
      }
      const pages: number[] = [];
      let total = 0;
      texts.current.forEach((text, index) => {
        const count = text.split(q).length - 1;
        if (count > 0) pages.push(index + 1);
        total += count;
      });
      setQuery(q);
      setFound({ pages, total });
      const first = pages.find((p) => p >= page) ?? pages[0];
      if (first) goTo(first);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSearching(false);
    }
  }

  // Solange ein kleines Fenster offen ist, schließt Escape nur dieses, und ein Klick daneben auch.
  const floating = draft !== null || edited !== undefined;
  useEffect(() => {
    if (!floating) return;
    const close = () => {
      setDraft(null);
      setEditing(null);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopImmediatePropagation();
      close();
    };
    const onDown = (event: MouseEvent) => {
      if (!(event.target as Element).closest?.(".mark-editor, .mark-draft")) close();
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("mousedown", onDown, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("mousedown", onDown, true);
    };
  }, [floating]);

  /** Nach dem Loslassen der Maus: Ist Text einer Seite ausgewählt, erscheint die Farbwahl. */
  function onMouseUp() {
    if (!marks?.onAdd) return;
    const selection = window.getSelection();
    if (!selection || selection.isCollapsed || selection.rangeCount === 0) return;
    const pageOf = (node: Node) => (node instanceof Element ? node : node.parentElement)?.closest<HTMLElement>(".pdf-page") ?? null;
    let range = selection.getRangeAt(0);
    const start = pageOf(range.startContainer);
    if (!start || !scroller.current?.contains(start)) return;
    let text = selection.toString();
    // Eine Markierung liegt auf einer Seite; reicht die Auswahl weiter, zählt der Teil auf der ersten.
    if (pageOf(range.endContainer) !== start) {
      const last = start.querySelector(".textLayer")?.lastChild;
      if (!last) return;
      range = range.cloneRange();
      range.setEndAfter(last);
      text = range.toString();
    }
    const rects = lineRects(Array.from(range.getClientRects()), start.getBoundingClientRect());
    text = text.replace(/\s+/g, " ").trim();
    if (rects.length === 0 || !text) return;
    // Die Farbwahl steht unter der letzten markierten Zeile, bei Platzmangel über der ersten. Das Rechteck der
    // ganzen Auswahl taugt dafür nicht: pdf.js zieht beim Auswählen ein Hilfselement über die ganze Seite.
    const box = start.getBoundingClientRect();
    const [first, last] = [rects[0], rects[rects.length - 1]];
    const at = (value: number, size: number) => (value / HIGHLIGHT_UNITS) * size;
    const below = box.top + at(last[1] + last[3], box.height);
    const above = box.top + at(first[1], box.height) - 56;
    setEditing(null);
    setDraft({ page: Number(start.dataset.page), rects, text, x: box.left + at(last[0], box.width), y: below + 56 > window.innerHeight && above > 0 ? above : below });
  }

  async function add(color: string, comment: boolean) {
    if (!draft || !marks?.onAdd) return null;
    const { x, y, ...highlight } = draft;
    lastColor = color;
    setDraft(null);
    window.getSelection()?.removeAllRanges();
    const added = await marks.onAdd({ ...highlight, color, note: "" });
    if (added && comment) setEditing({ id: added.id, actor: added.actor_id, x, y });
    return added;
  }

  /** Übernimmt die Auswahl in ein Feld. Dafür wird sie markiert: Der Wert verweist so auf seine Stelle. */
  async function takeSelection(to?: string) {
    if (!take) return;
    const added = await add(lastColor, false);
    if (added) await take.onTake(added, to);
  }

  /** Ein Klick auf eine Markierung öffnet sie. Die Ebene selbst nimmt keine Klicks an, also zählt die Lage. */
  function onClick(event: React.MouseEvent) {
    if (!window.getSelection()?.isCollapsed) return;
    const holder = (event.target as Element).closest<HTMLElement>(".pdf-page");
    if (!holder) return;
    if (marks) {
      const box = holder.getBoundingClientRect();
      const x = ((event.clientX - box.left) / box.width) * HIGHLIGHT_UNITS;
      const y = ((event.clientY - box.top) / box.height) * HIGHLIGHT_UNITS;
      const n = Number(holder.dataset.page);
      const hit = drawn.filter((mark) => mark.page === n && mark.rects.some(([l, top, w, h]) => x >= l && x <= l + w && y >= top && y <= top + h));
      const mark = hit.find((m) => m.mine) ?? hit[0];
      if (mark) {
        setEditing({ id: mark.id, actor: mark.actor_id, x: event.clientX, y: event.clientY });
        return;
      }
    }
    // Sonst ein Begriff: Auch seine Ebene nimmt keine Klicks an, also zählt die Lage.
    if (!terms?.on) return;
    const inside = (r: DOMRect) => event.clientX >= r.left && event.clientX <= r.right && event.clientY >= r.top && event.clientY <= r.bottom;
    const span = Array.from(holder.querySelectorAll<HTMLElement>(".pdf-term")).find((el) => inside(el.getBoundingClientRect()));
    if (!span) return;
    setTerm({
      word: span.dataset.word ?? "",
      kind: (span.dataset.kind ?? "neutral") as Hit["kind"],
      term: span.dataset.term || null,
      at: { x: event.clientX, y: event.clientY + 14 },
    });
  }

  function showMark(mark: Highlight) {
    if (mark.stale) return;
    scroller.current?.querySelector(`[data-mark="${mark.id}"]`)?.scrollIntoView({ block: "center" });
    setFlash(mark.id);
    window.setTimeout(() => setFlash(""), 1400);
  }

  /** Text jeder Seite wie in der Textebene: Stücke aneinander, Zeilenende als Umbruch. */
  async function allPages(): Promise<string[]> {
    if (pagesText.current || !doc) return pagesText.current ?? [];
    const out: string[] = [];
    for (let n = 1; n <= doc.numPages; n += 1) {
      const content = await (await doc.getPage(n)).getTextContent();
      out.push(content.items.map((item) => ("str" in item ? item.str + (item.hasEOL ? "\n" : "") : "")).join(""));
    }
    pagesText.current = out;
    return out;
  }

  function say(text: string) {
    setNotice(text);
    window.setTimeout(() => setNotice(""), 3000);
  }

  useImperativeHandle(ref, () => ({
    ready: () => doc !== null,
    goTo,
    showMark: (id: string) => {
      const mark = drawn.find((m) => m.id === id);
      if (!mark) return false;
      showMark(mark);
      return true;
    },
    findQuote: async (wanted: number | null, text: string) => {
      if (!doc) return false;
      const pages = await allPages();
      const order = [...pages.keys()].map((i) => i + 1);
      if (wanted && wanted >= 1 && wanted <= pages.length) order.unshift(wanted);
      const hit = order.find((n) => findIn(pages[n - 1] ?? "", text) !== null);
      const target = hit ?? (wanted && wanted <= pages.length ? wanted : null);
      if (target) {
        goTo(target);
        setSeek((old) => ({ page: target, text, id: (old?.id ?? 0) + 1 }));
      }
      if (!hit) say(t("Stelle nicht gefunden; der Leser zeigt die genannte Seite."));
      return hit !== undefined;
    },
  }));

  // Der Volltext-Ordner ist eine Einstellung dieses Rechners: Jede Person verknüpft ihren eigenen.
  if (error && reviewId && error === t("Auf diesem Rechner ist kein Ordner verknüpft.")) {
    return (
      <div className="pdf-view">
        <Banner kind="warning">
          <p>{t("Auf diesem Rechner ist kein Volltext-Ordner verknüpft. Jede Person verknüpft ihren eigenen Ordner mit den PDF-Dateien; die Zuordnung der Dateien kommt aus dem Review.")}</p>
          <button
            className="small"
            onClick={async () => {
              const path = await open({ multiple: false, directory: true, title: t("Ordner mit den Volltexten") });
              if (typeof path !== "string") return;
              try {
                await api.setFulltextFolder(reviewId, path);
                setAttempt((n) => n + 1);
              } catch (e) {
                setError(errorText(e));
              }
            }}
          >
            {t("Ordner wählen")}
          </button>
        </Banner>
      </div>
    );
  }
  if (error) return <div className="pdf-view"><Banner kind="error">{error}</Banner></div>;

  return (
    <div className="pdf-view">
      <div className="pdf-bar">
        <span className="pdf-pages">{doc ? t("Seite {page} von {total}", { page, total: doc.numPages }) : t("Lädt …")}</span>
        <span className="pdf-zoom">
          <button className="small" onClick={() => step(-1)} aria-label={t("Verkleinern")} disabled={!doc}>−</button>
          <button className="small" onClick={() => setZoom(null)} aria-pressed={zoom === null} disabled={!doc} title={t("An die Breite anpassen")}>{formatPercent(Math.round(scale * 100))}</button>
          <button className="small" onClick={() => step(1)} aria-label={t("Vergrößern")} disabled={!doc}>+</button>
        </span>
        <form className="pdf-search" onSubmit={search} role="search">
          <input value={input} onChange={(e) => setInput(e.target.value)} placeholder={t("Im Volltext suchen")} aria-label={t("Im Volltext suchen")} disabled={!doc} />
          {found && <span className="pdf-found">{found.total === 0 ? t("nichts gefunden") : tn("{total} Treffer auf {n} Seite", "{total} Treffer auf {n} Seiten", found.pages.length, { total: found.total })}</span>}
          {searching && <span className="pdf-found">{t("sucht …")}</span>}
        </form>
        {marks && (
          <button className="small" onClick={() => setListed(!listed)} aria-pressed={listed} title={t("Markierungen und Kommentare zu diesem Volltext")}>
            <Icon name="pen" size={13} /> {t("Markierungen")}{all.length > 0 && ` ${all.length}`}
          </button>
        )}
        {onExternal && <button className="small" onClick={onExternal} title={t("Im Standardprogramm öffnen")}><Icon name="file" size={13} /> {t("Extern öffnen")}</button>}
      </div>
      <div className="pdf-body">
        <div
          className="pdf-scroll"
          ref={scroller}
          onScroll={() => {
            onScroll();
            if (draft) setDraft(null);
          }}
          onMouseUp={onMouseUp}
          onClick={onClick}
          tabIndex={0}
          aria-label={t("Volltext")}
        >
          {doc && Array.from({ length: doc.numPages }, (_, i) => (
            <PdfPage
              key={i + 1}
              doc={doc}
              n={i + 1}
              scale={scale}
              base={base}
              query={query}
              root={scroller}
              marks={drawn.filter((mark) => mark.page === i + 1)}
              flash={flash}
              terms={terms}
              seek={seek?.page === i + 1 ? seek : null}
            />
          ))}
        </div>
        {marks && listed && (
          <aside className="mark-list" aria-label={t("Markierungen")}>
            {all.length === 0 && (
              <p className="muted">
                {marks.onAdd ? t("Noch keine Markierungen. Wähle Text im Volltext aus und klicke eine Farbe.") : t("Zu diesem Volltext gibt es keine Markierungen.")}
              </p>
            )}
            {all.map((mark) => (
              <div key={`${mark.actor_id}-${mark.id}`} className="mark-row">
                <button className="mark-item" onClick={() => showMark(mark)} disabled={mark.stale}>
                  <span className="mark-who">
                    <span className={`mark-dot mark-${mark.color}`} />
                    {t("S. {page}", { page: mark.page })}{!mark.mine && `, ${mark.name}`}
                    {mark.stale && <span className="mark-stale" title={t("Diese Markierung gehört zu einer früheren Datei und wird nicht eingezeichnet.")}>{t("andere Datei")}</span>}
                  </span>
                  {mark.text && <span className="mark-quote">{mark.text}</span>}
                  {mark.note && <span className="mark-note">{mark.note}</span>}
                </button>
                {take && mark.text && (
                  <span className="mark-take">
                    <TakeButtons take={take} onTake={(to) => void take.onTake(mark, to)} />
                  </span>
                )}
              </div>
            ))}
          </aside>
        )}
      </div>
      {draft && marks?.onAdd && (
        // Ein Mausklick in die Leiste soll die Auswahl nicht aufheben; die Feldauswahl muss aber aufgehen.
        <div
          className="mark-draft"
          style={place(draft.x, draft.y + 8, 460, take ? 84 : 40)}
          onMouseDown={(e) => !(e.target instanceof HTMLSelectElement) && e.preventDefault()}
        >
          <Swatches onPick={(color) => void add(color, false)} />
          <button className="small" onClick={() => void add(lastColor, true)} title={t("Markieren und einen Kommentar dazuschreiben")}>{t("Kommentieren")}</button>
          <CopyButton text={draft.text} label={t("Kopieren")} />
          {take && <TakeButtons take={take} onTake={(to) => void takeSelection(to)} />}
        </div>
      )}
      {term && terms && <TermPopover {...term} glossary={terms.glossary} onClose={() => setTerm(null)} />}
      {edited && editing && marks && <MarkEditor key={`${edited.actor_id}-${edited.id}`} mark={edited} at={editing} marks={marks} take={take} onClose={() => setEditing(null)} />}
      {notice && <div className="pdf-notice" role="status">{notice}</div>}
    </div>
  );
});
