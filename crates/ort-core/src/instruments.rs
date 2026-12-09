//! Mitgelieferte Instrumente der Bewertung (Verzerrungsrisiko, kritische Bewertung). Sie sind nur
//! Gerüste: Domänen, Urteilsstufen und kurze eigene Hinweise, dazu Quelle und Adresse des Originals.
//! Signalfragen und Entscheidungsregeln der Originale gibt die App nicht wieder (Lizenzen: RoB 2 und
//! ROBINS-I CC BY-NC-ND 4.0, AMSTAR 2 CC BY-NC 4.0, JBI-Checklisten nur für die Forschung freigegeben). Die Texte stehen
//! deutsch in den Dateien und werden wie die Vorlagen über den Katalog übersetzt.

use crate::forms::Starter;

/// Schlüssel und Inhalt, in der Reihenfolge des Angebots.
const BUILTIN: [(&str, &str); 7] = [
    ("general", include_str!("../instruments/general.json")),
    ("rob2", include_str!("../instruments/rob2.json")),
    ("robins_i", include_str!("../instruments/robins_i.json")),
    ("jbi_checklist", include_str!("../instruments/jbi_checklist.json")),
    ("amstar2", include_str!("../instruments/amstar2.json")),
    ("robis", include_str!("../instruments/robis.json")),
    ("jbi_qualitative", include_str!("../instruments/jbi_qualitative.json")),
];

/// Alle mitgelieferten Instrumente, deutsch wie in den Dateien.
pub fn all() -> Vec<Starter> {
    BUILTIN
        .iter()
        .map(|(key, text)| {
            let starter: Starter = serde_json::from_str(text).expect("mitgeliefertes Instrument ist gültiges JSON");
            assert_eq!(starter.key, *key, "Schlüssel des Instruments");
            starter
        })
        .collect()
}

/// Ein Instrument nach seinem Schlüssel.
pub fn get(key: &str) -> Option<Starter> {
    all().into_iter().find(|s| s.key == key)
}

pub fn keys() -> Vec<&'static str> {
    BUILTIN.iter().map(|(key, _)| *key).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::check_starter;

    #[test]
    fn instruments_are_valid_skeletons() {
        for starter in all() {
            check_starter(&starter).unwrap_or_else(|e| panic!("{}: {e}", starter.key));
            assert_eq!(starter.purpose, "appraisal");
            assert!(!starter.source.is_empty(), "{}", starter.key);
            let judged: Vec<_> = starter.fields.iter().filter(|f| !f.judgement.is_empty()).collect();
            assert!(judged.iter().any(|f| f.judgement == "overall"), "{}", starter.key);
            assert!(judged.iter().filter(|f| f.judgement == "domain").count() >= 3, "{}", starter.key);
        }
        // RoB 2 und ROBINS-I gelten je Ergebnis.
        assert!(get("rob2").unwrap().fields.iter().all(|f| f.repeat));
        assert_eq!(get("robins_i").unwrap().fields.iter().filter(|f| f.judgement == "domain").count(), 7);
    }
}
