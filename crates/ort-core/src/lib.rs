//! Fachkern von Lamella.
//!
//! Alle Entscheidungen eines Reviews stehen als signierte, unveränderliche Ereignisse in einer
//! SQLite-Datei. Jede Person schreibt eigene Hash-Ketten: eine für Verwaltung (`main`) und je Stufe
//! eine für Voten und Markierungen (`stage:<id>`). Dadurch kann ein Austauschpaket die verblindeten
//! Voten anderer Personen als ganze Ketten weglassen, ohne Lücken zu reißen.
//!
//! Schichten: [`event`] (Umschlag, Hash, Signatur) und [`catalog`] (Register der Ereignistypen) →
//! [`store`] (einzige Schreibstelle) →
//! [`projection`], [`workflow`] und [`agreement`] (aus dem Log berechnet) → [`service`] (Fachlogik,
//! Rechte, Verblindung) → [`exchange`] (Dateien zwischen Personen). [`report`] rechnet aus alldem
//! das Flussdiagramm und die Anhänge, [`sources`] bündelt Einträge zu Quellen, [`forms`] hält Formulare,
//! Werte und den Abgleich je Feld, [`protocol`] die Registrierung des Protokolls, die Abweichungen danach
//! und die Checkliste des Berichts. [`settings`] hält, was nur für diesen Rechner gilt: Einstellungen des
//! Programms und je Review. [`ai`] baut den Prompt für einen KI-Vorschlag im Screening und liest die
//! Antwort; gesendet wird in der App. [`highlights`] hält Markierungen und Kommentare im Volltext,
//! [`subsets`] die Aufteilung einer Stufe in Teilmengen und wer welche bearbeitet. [`publication`] erstellt
//! das Reproduktionspaket zum Veröffentlichen und prüft es ohne die App. [`thesaurus`] hält das
//! Begriffsverzeichnis (Synonyme, Unterbegriffe, Definitionen) und sucht die Begriffe im Text; [`vocab`]
//! liest Standard-Thesauri (MeSH, AGROVOC, GEMET, SKOS) in einen lokalen Index, aus dem Begriffe übernommen werden.
//! [`sealed`] verschlüsselt ein Paket für genau eine Person, [`shared`] gleicht damit über einen gemeinsamen
//! Ordner ab. [`backup`] sichert die eigene Identität in eine passwortgeschützte Datei.
//! [`retractions`] hält fest, was der Abgleich der Quellen mit Crossref zu Rückzügen und Korrekturen ergab.

pub mod agreement;
pub mod ai;
pub mod ai_eval;
pub mod appraisal;
pub mod backup;
pub mod canonical;
pub mod catalog;
pub mod criteria;
pub mod demo;
pub mod duplicates;
pub mod embeddings;
pub mod error;
pub mod event;
pub mod exchange;
pub mod extraction;
pub mod forms;
pub mod fulltext;
pub mod fulltext_files;
pub mod fulltext_links;
pub mod guidance;
pub mod highlights;
pub mod i18n;
pub mod import;
pub mod instruments;
mod invented;
pub mod learn;
pub mod library;
pub mod matching;
pub mod prior;
pub mod projection;
pub mod protocol;
pub mod publication;
pub mod ranking;
pub mod registration;
pub mod report;
pub mod retractions;
pub mod sealed;
pub mod search;
pub mod sensitivity;
pub mod service;
pub mod settings;
pub mod setup;
pub mod shared;
pub mod sources;
pub mod store;
pub mod subsets;
pub mod synthesis;
pub mod thesaurus;
pub mod timestamp;
pub mod tsp;
pub mod vocab;
pub mod workflow;

pub use error::{Error, Result};
pub use event::{Event, Identity, PublicIdentity};
pub use service::Review;
