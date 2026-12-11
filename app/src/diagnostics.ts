// Was die Oberfläche dem technischen Protokoll meldet (`diagnostics.rs`): welche Befehle aufgerufen wurden, wie
// lange sie dauerten und ob sie fehlschlugen; welche Seite gezeigt wurde; Fehler der Oberfläche selbst. Nie, was
// ein Befehl bekam oder zurückgab: Ein Aufruf ist sein Name, seine Dauer und, wenn er fehlschlug, seine Meldung
// (aus der die App alles Private herausnimmt, bevor sie schreibt). Übernommen aus QuesKat.

import { invoke } from "@tauri-apps/api/core";

type Seen = { kind: "call" | "view" | "error"; name: string; ok: boolean; ms: number; count: number; message: string };

/** Aufrufe, die nicht notiert werden: das Notieren selbst und das Lesen des Protokolls. */
const UNSEEN = new Set(["diagnostics_seen", "diagnostics_recent", "usage_seen"]);
/** Was wartet, geht so lange nach dem ersten Eintrag hinüber; ein Fehler sofort. */
const WAIT_MS = 5000;
const MOST_WAITING = 50;

let waiting = new Map<string, Seen>();
let timer: ReturnType<typeof setTimeout> | undefined;

/** Übergibt, was wartet; ein Protokoll, das nicht erreichbar ist, hält nichts auf. */
export function flushDiagnostics(): void {
  clearTimeout(timer);
  timer = undefined;
  if (waiting.size === 0) return;
  const seen = [...waiting.values()];
  waiting = new Map();
  void invoke("diagnostics_seen", { seen }).catch(() => {});
}

function add(key: string, entry: Seen, urgent = false): void {
  const before = waiting.get(key);
  // derselbe Befehl noch einmal zählt hoch: ein Aufruf bei jedem Tastendruck ist eine Zeile, nicht hundert
  if (before) waiting.set(key, { ...before, count: before.count + 1, ms: Math.max(before.ms, entry.ms), message: entry.message || before.message });
  else if (waiting.size < MOST_WAITING) waiting.set(key, entry);
  if (urgent) flushDiagnostics();
  else timer ??= setTimeout(flushDiagnostics, WAIT_MS);
}

/** Ein Befehl lief: Name, Dauer, Ausgang. */
export function seeCall(command: string, ok: boolean, ms: number, message: string): void {
  if (UNSEEN.has(command)) return;
  add(`call ${command} ${ok}`, { kind: "call", name: command, ok, ms: Math.round(ms), count: 1, message: message.slice(0, 600) }, !ok);
}

/** Eine Seite oder ein Bereich wurde gezeigt, unter dem Namen der Nutzungszahlen (`tab:criteria`). */
export function seeView(name: string): void {
  add(`view ${name} ${waiting.size}`, { kind: "view", name, ok: true, ms: 0, count: 1, message: "" });
}

/** Etwas ging in der Oberfläche selbst schief. */
export function seeError(message: string): void {
  add(`error ${message}`, { kind: "error", name: "", ok: false, ms: 0, count: 1, message: message.slice(0, 600) }, true);
}

/** Fehler, die niemand gefangen hat, und die letzten Einträge, wenn das Fenster geht. */
export function watchWindow(): void {
  window.addEventListener("error", (event) => seeError(`${event.message} (${(event.filename ?? "").split("/").pop() ?? ""}:${event.lineno})`));
  window.addEventListener("unhandledrejection", (event) =>
    seeError(`unhandled: ${event.reason instanceof Error ? `${event.reason.name}: ${event.reason.message}` : String(event.reason)}`));
  window.addEventListener("pagehide", flushDiagnostics);
}
