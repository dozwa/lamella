/** Läuft die App unter Windows? Dort heißen Schlüsselbund, Finder und Tasten anders, und das Fenster hat eine
 *  eigene Titelleiste. Ohne Abhängigkeiten, damit auch `settings.ts` es lesen darf. */
export const WINDOWS = typeof navigator !== "undefined" && /Windows/.test(navigator.userAgent);
