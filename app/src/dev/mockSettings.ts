// Einstellungen in der Vorschau mit Beispieldaten. Sie liegen im Browser-Speicher, damit ein Wechsel der
// Sprache das Neuladen übersteht. Dieses Modul kennt `i18n` nicht, denn es lädt vor der Sprache.

import { DEFAULTS, ProjectSettings, ProjectView, Settings } from "../settings";

const KEY = "ort.mock.settings";
const projects = new Map<string, ProjectSettings>();
const folders = new Map<string, string | null>([["r1", "/Users/beispiel/Reviews/Migräne/Volltexte"]]);

export function readMockSettings(): { settings: Settings; stored: boolean } {
  try {
    const text = localStorage.getItem(KEY);
    if (text) {
      // Felder, die es beim Speichern noch nicht gab, nehmen den Standard.
      const stored = JSON.parse(text) as Partial<Settings>;
      const settings = { ...DEFAULTS, ...stored, shortcuts: { ...DEFAULTS.shortcuts, ...stored.shortcuts }, ai: { ...DEFAULTS.ai, ...stored.ai } };
      return { settings, stored: true };
    }
  } catch {
    // Ohne Speicher gelten die Standardwerte.
  }
  return { settings: DEFAULTS, stored: false };
}

function view(reviewId: string): ProjectView {
  const program = readMockSettings().settings;
  const project = projects.get(reviewId) ?? { output_language: null, export_dir: null, package_dir: null, screening: null, ai_prompt: null, ai_extraction_prompt: null, ai_publication: null, color: reviewId === "r1" ? "green" : "", shared_dir: "", timestamp_off: false, archived: false };
  return {
    project,
    effective: {
      output_language: project.output_language ?? program.output_language,
      export_dir: project.export_dir ?? program.export_dir,
      package_dir: project.package_dir ?? program.package_dir,
      screening: project.screening ?? program.screening,
      ai_prompt: project.ai_prompt ?? program.ai.prompt,
      ai_extraction_prompt: project.ai_extraction_prompt ?? program.ai.extraction_prompt,
      ai_publication: project.ai_publication ?? program.ai.publication,
    },
    file: `/Users/beispiel/Library/Application Support/org.openreviewtool.app/reviews/${reviewId}.ortreview`,
    fulltext_folder: folders.get(reviewId) ?? null,
  };
}

/** Vorschau des Abgleichs: Beim ersten Mal gibt es etwas zu sehen, danach ist alles auf dem Stand. */
let synced = 0;
let lastSync = "";

/** Kennfarbe eines Reviews für die Liste. */
export const mockColor = (reviewId: string): string => view(reviewId).project.color;
/** Ob ein Review im Archiv liegt. */
export const mockArchived = (reviewId: string): boolean => view(reviewId).project.archived;

/** Beantwortet die Befehle zu den Einstellungen; `undefined` bei jedem anderen Befehl. */
export function mockSettings(cmd: string, a: Record<string, unknown>): unknown {
  switch (cmd) {
    case "settings_get":
      return { ...readMockSettings(), data_dir: "/Users/beispiel/Library/Application Support/org.openreviewtool.app", reviews_dir: "/Users/beispiel/Library/Application Support/org.openreviewtool.app/reviews" };
    case "settings_set":
      try {
        localStorage.setItem(KEY, JSON.stringify(a.settings));
      } catch {
        // gilt dann nur bis zum Neuladen
      }
      return null;
    case "project_settings_get":
      return view(String(a.reviewId));
    case "project_settings_set":
      projects.set(String(a.reviewId), a.project as ProjectSettings);
      return view(String(a.reviewId));
    case "fulltext_folder_set":
      folders.set(String(a.reviewId), (a.path as string | null) ?? null);
      return undefined;
    case "shared_folder_set": {
      const id = String(a.reviewId);
      projects.set(id, { ...view(id).project, shared_dir: (a.path as string | null) ?? "" });
      return null;
    }
    case "shared_status": {
      const folder = view(String(a.reviewId)).project.shared_dir;
      return { folder, reachable: !!folder, last_sync: folder ? lastSync : "" };
    }
    case "shared_sync":
      lastSync = new Date().toISOString();
      return {
        folder: view(String(a.reviewId)).project.shared_dir,
        synced_at: lastSync,
        written: synced ? [] : [{ actor_id: "u2", name: "Jonas Weber", kind: "package", events: 212 }, { actor_id: "u3", name: "Mira Schulz", kind: "package", events: 198 }],
        unchanged: synced++ ? 2 : 0,
        received: synced > 1 ? [] : [{ actor_id: "u2", name: "Jonas Weber", kind: "return", report: { accepted: 14, already_known: 96, rejected: [], skipped: 0, records_added: 0 } }],
        unreadable: synced > 1 ? [] : [{ file: "r1.u3.u1.votes.ortx", name: "Mira Schulz", reason: "Die Datei ist unvollständig oder verändert und lässt sich nicht öffnen." }],
        removed: 0,
      };
    case "storage_reveal":
      return null;
    default:
      return undefined;
  }
}
