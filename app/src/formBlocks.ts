// Felder eines Formulars in Blöcken: einzelne Felder und wiederholbare Abschnitte. Werte eines Eintrags
// stehen unter `feld#n` (eigene Nummer), geklärte unter der Bezeichnung des Eintrags.

import { FormField } from "./api";

/** Felder in Blöcken: einzelne Felder und wiederholbare Abschnitte; das erste Feld eines Abschnitts ist die Bezeichnung. */
export type Block = { kind: "field"; field: FormField } | { kind: "section"; id: string; name: string; fields: FormField[] };

export function blocksOf(fields: FormField[]): Block[] {
  const out: Block[] = [];
  for (const field of fields) {
    const last = out[out.length - 1];
    if (field.repeat && last?.kind === "section" && last.name === field.group) last.fields.push(field);
    else if (field.repeat) out.push({ kind: "section", id: field.key, name: field.group, fields: [field] });
    else out.push({ kind: "field", field });
  }
  return out;
}

/** Platz eines Wertes: Schlüssel, bei Einträgen wiederholbarer Abschnitte mit Nummer. */
export const slot = (key: string, index: number) => (index > 0 ? `${key}#${index}` : key);

/** Feld und Rest eines Platzes; Schlüssel enthalten kein `#`, Bezeichnungen schon. */
export function splitPlace(place: string): [string, string | null] {
  const at = place.indexOf("#");
  return at < 0 ? [place, null] : [place.slice(0, at), place.slice(at + 1)];
}

