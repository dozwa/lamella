/** Läuft die App unter Windows? Dort heißen Schlüsselbund, Finder und Tasten anders, und das Fenster hat eine
 *  eigene Titelleiste. Ohne Abhängigkeiten, damit auch `settings.ts` es lesen darf. */
export const WINDOWS = typeof navigator !== "undefined" && /Windows/.test(navigator.userAgent);
/** Läuft die App unter Linux? Der Schlüssel liegt dann im Schlüsselbund des Systems (Secret Service), Dateien
 *  zeigt der Dateimanager, und das Fenster hat wie unter Windows eine eigene Titelleiste. */
export const LINUX = typeof navigator !== "undefined" && !WINDOWS && /Linux/.test(navigator.userAgent) && !/Android/.test(navigator.userAgent);
/** Windows oder Linux: Strg statt ⌘, eigene Titelleiste. */
export const PC = WINDOWS || LINUX;
