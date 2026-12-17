//! Reproduktionspaket: der Stand eines Reviews zum Veröffentlichen, und seine Prüfung ohne die App.
//!
//! Das Paket ist ein Ordner mit flachen Dateien für OSF, Zenodo oder ein Hochschul-Repositorium:
//! das pseudonymisierte Log mit den Einträgen ([`BUNDLE_FILE`]), die Dateien des Berichts, ein README
//! und Metadaten. Namen fehlen (die Tabelle `person` bleibt zu Hause), Abstracts und Rohdaten der
//! Einträge auch, weil sie den Verlagen gehören. Wörtliche Stellen aus Volltexten, die als Markierung
//! oder als Beleg einer KI-Extraktion im Log stehen, bleiben: Sie liegen in signierten Ketten.
//!
//! Ohne Abstracts lässt sich `records_sha256` der Importe nicht mehr nachrechnen. Deshalb bestätigt
//! die Leitung beim Erstellen mit [`EVENT`] eine Prüfsumme über die gekürzten Einträge und über die
//! Enden aller Ketten. [`verify`] rechnet beides nach, dazu alles, was [`crate::exchange::merge`]
//! beim Einlesen prüft, die Zuweisungen der Stufen und die Zahlen des Flussdiagramms.
//!
//! Dieselbe Prüfung nimmt auch eine Review-Datei (`.ortreview`), wie sie auf dem Rechner eines Mitglieds
//! liegt ([`read`], [`verify_source`]): Sie wird als Kopie gelesen und nie verändert. Dort stehen die
//! Einträge vollständig, also wird `records_sha256` jedes Imports nachgerechnet, und die Bestätigung
//! der Leitung entfällt. Namen gibt die Prüfung auch dann nicht aus.
//!
//! Pseudonym heißt nicht anonym: Zeitstempel stehen sekundengenau im Log und gehören zum Hash, und
//! in einem kleinen Team verrät die Autorenliste der Veröffentlichung, wer wer ist.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::canonical::to_canonical;
use crate::error::{conflict, invalid, Error, Result};
use crate::event::{now_timestamp, sha256_hex, Event, Identity, MAIN_STREAM};
use crate::exchange::{merge_any, read_identity_file, Bundle, BundleKind, BUNDLE_FORMAT, FORMAT_VERSION};
use crate::projection::{order_key, Membership, ReviewState};
use crate::protocol::{Deviation, Registration};
use crate::report::{Flow, ReportFile, REPORT_FILES};
use crate::service::{require, Review, MANAGE_ROLES};
use crate::store::{RecordRow, Store};
use crate::tr;

/// Ereignis, mit dem die Leitung den veröffentlichten Stand bestätigt.
pub const EVENT: &str = "ReproductionPackageExported";
/// Datei mit Log und Einträgen im Ordner des Pakets.
pub const BUNDLE_FILE: &str = "reproduktionspaket.ortpub";
pub const README_FILE: &str = "README.md";
pub const METADATA_FILE: &str = "metadata.json";

/// Kurzform eines öffentlichen Schlüssels zum Vergleichen: die ersten 16 Byte seines SHA-256 in Vierergruppen.
pub fn fingerprint(public_key: &str) -> String {
    let bytes = B64.decode(public_key.trim()).unwrap_or_else(|_| public_key.as_bytes().to_vec());
    let hex = sha256_hex(&bytes);
    hex.as_bytes()[..32].chunks(4).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join(" ")
}

/// Derselbe Fingerabdruck ohne Leerzeichen und Großschreibung, zum Vergleichen einer Eingabe.
fn plain_fingerprint(text: &str) -> String {
    text.chars().filter(|c| c.is_ascii_hexdigit()).collect::<String>().to_lowercase()
}

/// Eintrag ohne Abstract und Rohdaten.
fn reduced(mut r: RecordRow) -> RecordRow {
    r.abstract_text = String::new();
    r.raw = json!({});
    r
}

/// Prüfsumme über alle Einträge ohne Abstract und Rohdaten, nach ID geordnet. Steht in [`EVENT`].
pub fn records_digest(records: &[RecordRow]) -> Result<String> {
    let mut rows: Vec<&RecordRow> = records.iter().collect();
    rows.sort_by_key(|r| r.id);
    let list: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.id.to_string(), "batch_id": r.batch_id.to_string(), "title": r.title, "authors": r.authors,
                "year": r.year, "journal": r.journal, "doi": r.doi, "pmid": r.pmid, "url": r.url,
                "keywords": r.keywords, "dedup_key": r.dedup_key,
                "duplicate_of": r.duplicate_of.map(|d| d.to_string()),
            })
        })
        .collect();
    Ok(sha256_hex(to_canonical(&Value::Array(list))?.as_bytes()))
}

/// Prüfsumme über das letzte Ereignis jeder Kette. `without` bleibt außen vor: Das bestätigende
/// Ereignis kann seinen eigenen Hash nicht enthalten.
pub fn heads_digest(events: &[Event], without: Option<&Uuid>) -> Result<String> {
    let mut heads: BTreeMap<(Uuid, &str), (i64, &str)> = BTreeMap::new();
    for e in events.iter().filter(|e| Some(&e.event_id) != without) {
        let head = heads.entry((e.actor_id, e.stream.as_str())).or_insert((e.seq, e.hash.as_str()));
        if e.seq > head.0 {
            *head = (e.seq, e.hash.as_str());
        }
    }
    let list: Vec<Value> =
        heads.iter().map(|((actor, stream), (seq, hash))| json!([actor.to_string(), stream, seq, hash])).collect();
    Ok(sha256_hex(to_canonical(&Value::Array(list))?.as_bytes()))
}

/// Das jüngste bestätigende Ereignis.
fn attestation(events: &[Event]) -> Option<&Event> {
    events.iter().filter(|e| e.event_type == EVENT).max_by_key(|e| order_key(e))
}

/// Wörtliche Stellen aus Volltexten im Log: Markierungen und Belege der KI-Extraktion.
fn count_quotes(events: &[Event]) -> i64 {
    let mut highlights = BTreeSet::new();
    let mut quotes = 0;
    for e in events {
        match e.event_type.as_str() {
            "FullTextHighlightAdded" if !e.payload_str("text").unwrap_or_default().trim().is_empty() => {
                highlights.extend(e.payload_str("highlight").map(|h| (e.actor_id, h.to_string())));
            }
            // Ein Wert mit Stelle im Volltext kann wörtlich aus der Quelle stammen.
            "FormValueRecorded" if e.payload.get("source").is_some_and(|s| !s.is_null()) => {
                quotes += i64::from(filled(e.payload.get("value")));
            }
            "AiExtractionReceived" => {
                let fields = e.payload.get("fields").and_then(Value::as_object);
                quotes += fields.into_iter().flat_map(|f| f.values()).filter(|f| filled(f.get("quote"))).count() as i64;
            }
            _ => {}
        }
    }
    // Entfernte Markierungen zählen mit: Sie bleiben im Log und damit im Paket.
    quotes + highlights.len() as i64
}

fn filled(value: Option<&Value>) -> bool {
    value.and_then(Value::as_str).is_some_and(|t| !t.trim().is_empty())
}

/// Was vor dem Erstellen zu sehen sein soll.
#[derive(Clone, Debug, Serialize)]
pub struct Preview {
    pub n_records: i64,
    pub n_events: i64,
    /// Personen mit eigenen Ereignissen; im Paket nur als ID.
    pub n_people: i64,
    /// Wörtliche Stellen aus Volltexten (Markierungen, Belege der KI-Extraktion).
    pub n_quotes: i64,
    /// Ereignisse mit eigenem Freitext (Notiz oder Begründung); dort können Namen stehen.
    pub n_notes: i64,
    /// Namen der Stufen, die noch verblindet sind. Solange es welche gibt, entsteht kein Paket.
    pub blind_stages: Vec<String>,
    pub registration: Option<Registration>,
    /// Fingerabdruck des Schlüssels, mit dem das Review angelegt wurde.
    pub owner_key: String,
}

/// Angaben der Leitung für das Repositorium. Sie stehen nur in den Metadaten, nie im Log.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Details {
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub description: String,
}

/// Wer das Review angelegt hat, mit Schlüssel: dieselbe Rechnung wie beim Einlesen ([`Membership`]), damit
/// der verglichene Fingerabdruck zu dem Ereignis gehört, von dem alle Rollen ausgehen.
fn owner_key(events: &[Event]) -> Option<(Uuid, String)> {
    let membership = Membership::build(events, None);
    let created = events.iter().find(|e| Some(e.event_id) == membership.created_by)?;
    Some((created.actor_id, created.payload_str("public_key")?.to_string()))
}

impl Review {
    fn blind_stage_names(&self) -> Result<Vec<String>> {
        let state = self.state()?;
        let stages = self.stage_states(&state)?;
        Ok(stages.iter().filter(|s| s.blind_active()).map(|s| s.config.name.clone()).collect())
    }

    /// Zahlen für den Dialog vor dem Erstellen. Schreibt nichts.
    pub fn publication_preview(&self) -> Result<Preview> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        let events = self.store.events()?;
        let people: BTreeSet<Uuid> = events.iter().map(|e| e.actor_id).collect();
        let notes =
            events.iter().filter(|e| ["note", "reason", "change_note"].iter().any(|k| filled(e.payload.get(*k))));
        Ok(Preview {
            n_records: self.store.record_keys()?.len() as i64,
            n_events: events.len() as i64,
            n_people: people.len() as i64,
            n_quotes: count_quotes(&events),
            n_notes: notes.count() as i64,
            blind_stages: self.blind_stage_names()?,
            registration: self.protocol()?.registration,
            owner_key: owner_key(&events).map(|(_, key)| fingerprint(&key)).unwrap_or_default(),
        })
    }

    /// Erstellt das Reproduktionspaket als Liste von Dateien. Bestätigt den Stand mit [`EVENT`]; hat sich
    /// seit der letzten Bestätigung nichts geändert, gilt sie weiter und es wird nichts geschrieben.
    /// Die Texte (Bericht, README) folgen der Sprache des Aufrufs, das Log nicht.
    pub fn export_publication(&self, details: &Details) -> Result<Vec<ReportFile>> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        let blind = self.blind_stage_names()?;
        if !blind.is_empty() {
            return Err(conflict(tr!(
                "Solange eine Stufe verblindet ist, lässt sich kein Reproduktionspaket erstellen: {}.",
                blind.join(", ")
            )));
        }
        let mut records: Vec<RecordRow> =
            self.store.records_where("ORDER BY id", &[])?.into_iter().map(reduced).collect();
        let digest = records_digest(&records)?;
        // Originale vor Dubletten, damit die Verweise beim Einlesen schon existieren.
        records.sort_by_key(|r| r.duplicate_of.is_some());

        let mut events = self.store.events()?;
        let current = events
            .iter()
            .filter(|e| e.actor_id == self.me.actor_id && e.stream == MAIN_STREAM)
            .max_by_key(|e| e.seq)
            .filter(|e| e.event_type == EVENT && e.payload_str("records_sha256") == Some(&digest))
            .is_some_and(|e| {
                heads_digest(&events, Some(&e.event_id)).is_ok_and(|h| e.payload_str("heads_sha256") == Some(&h))
            });
        if !current {
            self.append(
                EVENT,
                None,
                json!({
                    "records_sha256": digest, "n_records": records.len() as i64,
                    "heads_sha256": heads_digest(&events, None)?, "n_events": events.len() as i64,
                }),
            )?;
            events = self.store.events()?;
        }
        let exported_at = attestation(&events).map(|e| e.occurred_at.clone()).unwrap_or_else(now_timestamp);
        let bundle = Bundle {
            format: BUNDLE_FORMAT.into(),
            version: FORMAT_VERSION,
            kind: BundleKind::Publication,
            review_id: self.id()?,
            title: state.title.clone(),
            created_at: exported_at.clone(),
            created_by: self.me.actor_id,
            recipient: None,
            people: Vec::new(),
            batches: self.store.batches()?.into_iter().filter(|b| b.status == "done").collect(),
            records,
            assignments: self.store.assignments(None)?,
            events,
        };

        let mut files = vec![ReportFile { filename: BUNDLE_FILE.into(), content: bundle.to_json()? }];
        for (kind, _) in REPORT_FILES {
            match self.report_file(kind) {
                // Die Liste der Eingeschlossenen trägt sonst die Abstracts.
                Ok(file) if kind == "included" => files.push(ReportFile {
                    content: file
                        .content
                        .lines()
                        .filter(|l| !l.starts_with("AB  - "))
                        .map(|l| format!("{l}\n"))
                        .collect(),
                    ..file
                }),
                Ok(file) => files.push(file),
                // Was es in diesem Review noch nicht gibt (Auswahl, Checkliste), fehlt im Paket.
                Err(Error::Invalid(_)) => {}
                Err(e) => return Err(e),
            }
        }
        let owner = owner_key(&bundle.events).map(|(_, key)| fingerprint(&key)).unwrap_or_default();
        let members = member_keys(&ReviewState::build(&bundle.events), &bundle.events);
        let registration = self.protocol()?.registration;
        let names: Vec<String> = files.iter().map(|f| f.filename.clone()).collect();
        files.push(ReportFile {
            filename: METADATA_FILE.into(),
            content: serde_json::to_string_pretty(&metadata(&bundle, details, &registration, &owner, &members))? + "\n",
        });
        files.push(ReportFile {
            filename: README_FILE.into(),
            content: readme(&bundle, details, &registration, &owner, &members, &names),
        });
        Ok(files)
    }
}

fn day(timestamp: &str) -> &str {
    timestamp.get(..10).unwrap_or(timestamp)
}

fn metadata(
    bundle: &Bundle,
    details: &Details,
    registration: &Option<Registration>,
    owner: &str,
    members: &[MemberKey],
) -> Value {
    let people: BTreeSet<Uuid> = bundle.events.iter().map(|e| e.actor_id).collect();
    let description = match details.description.trim() {
        "" => tr!(
            "Reproduktionspaket des Reviews „{}“: signiertes, pseudonymisiertes Log aller Entscheidungen, Einträge ohne Abstracts, Bericht mit Flussdiagramm, Abweichungen vom Protokoll und Checkliste.",
            bundle.title
        ),
        own => own.to_string(),
    };
    json!({
        "title": tr!("Reproduktionspaket: {}", bundle.title),
        "description": description,
        "resource_type": "dataset",
        "publication_date": day(&bundle.created_at),
        "license": details.license.trim(),
        "registration": registration.as_ref().map(|r| json!({
            "registry": r.registry, "identifier": r.identifier, "registered_on": r.registered_on,
        })),
        "review_id": bundle.review_id.to_string(),
        "owner_key_fingerprint": owner,
        "member_keys": members.iter().map(|m| json!({
            "actor_id": m.actor_id.to_string(), "role": m.role, "fingerprint": m.fingerprint,
        })).collect::<Vec<_>>(),
        "n_records": bundle.records.len(),
        "n_events": bundle.events.len(),
        "n_people": people.len(),
        "created_with": format!("Lamella {}", env!("CARGO_PKG_VERSION")),
        "format": format!("{BUNDLE_FORMAT} {FORMAT_VERSION}"),
    })
}

fn readme(
    bundle: &Bundle,
    details: &Details,
    registration: &Option<Registration>,
    owner: &str,
    members: &[MemberKey],
    files: &[String],
) -> String {
    let mut out = tr!("# Reproduktionspaket: {}\n\n", bundle.title);
    out.push_str(&tr!(
        "Stand vom {}, erstellt mit Lamella {}.\n\n",
        day(&bundle.created_at),
        env!("CARGO_PKG_VERSION")
    ));
    if let Some(r) = registration {
        let reference =
            [r.registry.trim(), r.identifier.trim()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>();
        out.push_str(&tr!("Protokoll registriert am {}: {}\n\n", r.registered_on, reference.join(", ")));
    }
    if !details.license.trim().is_empty() {
        out.push_str(&tr!("Lizenz: {}\n\n", details.license.trim()));
    }
    out.push_str(&tr!("## Inhalt\n\n"));
    for name in files.iter().map(String::as_str).chain([METADATA_FILE]) {
        let what = if name == BUNDLE_FILE {
            tr!("signiertes Log aller Entscheidungen mit Einträgen, Importen und Zuweisungen")
        } else if name == METADATA_FILE {
            tr!("Angaben für das Repositorium")
        } else {
            tr!("Datei des Berichts")
        };
        out.push_str(&format!("- `{name}`: {what}\n"));
    }
    out.push_str(&tr!("\n## Was das Paket enthält und was nicht\n\n"));
    out.push_str(&tr!(
        "- Jede Entscheidung steht als signiertes Ereignis im Log. Personen erscheinen nur als ID, Namen fehlen.\n"
    ));
    out.push_str(&tr!("- Die Einträge tragen Titel, Autoren, Jahr, Zeitschrift, DOI, PMID und Schlagwörter. Abstracts und Volltexte fehlen, weil sie urheberrechtlich geschützt sind.\n"));
    out.push_str(&tr!(
        "- Markierungen und Belege der KI-Extraktion können kurze wörtliche Stellen aus Volltexten enthalten.\n"
    ));
    out.push_str(&tr!("- Die Zeitpunkte der Ereignisse stehen im Log. Das Paket ist pseudonym, nicht anonym.\n"));
    out.push_str(&tr!("\n## Nachprüfen\n\n"));
    out.push_str(&tr!("Das Prüfwerkzeug `ort-verify` läuft ohne die App und ändert nichts:\n\n"));
    out.push_str(&format!("```\nort-verify {BUNDLE_FILE} --owner-key \"{owner}\"\n```\n\n"));
    out.push_str(&tr!("Es prüft Hash und Signatur jedes Ereignisses, die Ketten je Person, Rechte und Regeln, die Prüfsummen über Einträge und Zuweisungen sowie die Zahlen des Flussdiagramms, und es listet die Abweichungen vom registrierten Protokoll.\n\n"));
    out.push_str(&tr!("Fingerabdruck des Schlüssels, mit dem das Review angelegt wurde: `{}`. Die Prüfung zeigt mehr als innere Stimmigkeit, wenn dieser Wert auch an anderer Stelle steht, etwa in der Veröffentlichung oder der Registrierung.\n", owner));
    out.push_str(&tr!("\n## Schlüssel der Mitglieder\n\n"));
    out.push_str(&tr!("Jedes Mitglied signiert mit einem eigenen Schlüssel und sieht dessen Fingerabdruck in der App unter „Mitglieder“. Wer den eigenen Fingerabdruck an anderer Stelle nennt, etwa im ORCID-Profil oder in der Veröffentlichung, lässt sich mit `--member-key` nachprüfen.\n\n"));
    for m in members {
        out.push_str(&format!("- `{}` ({}): `{}`\n", &m.actor_id.to_string()[..8], role_text(&m.role), m.fingerprint));
    }
    out
}

// ---------------------------------------------------------------- Prüfung

/// Ergebnis einer Prüfung.
#[derive(Clone, Debug, Serialize)]
pub struct Check {
    /// `format` (Paket) oder `file` (Review-Datei), `log`, `records`, `assignments`, `attestation` (nur
    /// Paket), `flow`, `owner_key` oder `member_keys`.
    pub key: &'static str,
    pub title: String,
    pub ok: bool,
    /// Was nicht stimmt; bei bestandener Prüfung, was geprüft wurde.
    pub details: Vec<String>,
}

/// Schlüssel eines Mitglieds, wie er im Log steht. Personen erscheinen nur als ID.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct MemberKey {
    pub actor_id: Uuid,
    pub role: String,
    pub fingerprint: String,
    /// Ereignisse dieser Person im geprüften Stand.
    pub n_events: i64,
    /// Der Fingerabdruck wurde zum Vergleich genannt.
    pub named: bool,
}

/// Rolle als Wort für Texte außerhalb der App.
fn role_text(role: &str) -> String {
    match role {
        "owner" => tr!("Leitung"),
        "viewer" => tr!("Lesend"),
        "admin" => "Admin".into(),
        "reviewer" => "Reviewer".into(),
        other => other.to_string(),
    }
}

/// Die Mitglieder mit ihren Schlüsseln: zuerst die Leitung, dann nach ID.
fn member_keys(state: &ReviewState, events: &[Event]) -> Vec<MemberKey> {
    let mut out: Vec<MemberKey> = state
        .members
        .values()
        .map(|m| MemberKey {
            actor_id: m.actor_id,
            role: m.role.clone(),
            fingerprint: fingerprint(&m.public_key),
            n_events: events.iter().filter(|e| e.actor_id == m.actor_id).count() as i64,
            named: false,
        })
        .collect();
    out.sort_by_key(|m| (m.role != "owner", m.actor_id));
    out
}

/// Was geprüft wird: ein Reproduktionspaket oder der Inhalt einer Review-Datei.
#[derive(Clone, Debug)]
pub struct Source {
    pub bundle: Bundle,
    pub review_file: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Verification {
    pub ok: bool,
    /// Geprüft wurde eine Review-Datei, kein Reproduktionspaket.
    pub review_file: bool,
    pub review_id: Uuid,
    pub title: String,
    /// Zeitpunkt der Bestätigung durch die Leitung.
    pub exported_at: Option<String>,
    /// Zeitpunkt des letzten Ereignisses im geprüften Stand.
    pub last_event_at: Option<String>,
    /// Fingerabdruck des Schlüssels, mit dem das Review angelegt wurde.
    pub owner_key: Option<String>,
    pub n_events: i64,
    pub n_records: i64,
    pub n_people: i64,
    pub members: Vec<MemberKey>,
    pub checks: Vec<Check>,
    /// Zahlen des Flussdiagramms, neu gerechnet.
    pub flow: Option<Flow>,
    pub registration: Option<Registration>,
    pub deviations: Vec<Deviation>,
    /// Zeitstempel im Log, geprüft, und was sie belegen.
    pub timestamps: Vec<crate::timestamp::Examined>,
    pub milestones: Vec<crate::timestamp::Milestone>,
}

/// Liest, was geprüft werden soll: ein Reproduktionspaket (die Datei selbst oder den Ordner, in dem sie
/// liegt) oder eine Review-Datei.
pub fn read(path: &Path) -> Result<Source> {
    let file = if path.is_dir() { path.join(BUNDLE_FILE) } else { path.to_path_buf() };
    let bytes = std::fs::read(&file).map_err(Error::Io)?;
    if bytes.starts_with(b"SQLite format 3\0") {
        return Ok(Source { bundle: read_review_file(&file)?, review_file: true });
    }
    let text = String::from_utf8(bytes).map_err(|_| invalid(tr!("Die Datei ist kein Paket und keine Rückmeldung.")))?;
    Ok(Source { bundle: Bundle::from_json(&text)?, review_file: false })
}

/// Inhalt einer Review-Datei als Paket im Speicher: alle Ereignisse, Importe, Einträge und Zuweisungen,
/// keine Namen. Gelesen wird eine Kopie in einem eigenen Ordner, den es danach nicht mehr gibt; die
/// Datei selbst bleibt, wie sie ist (auch ihr Schema, falls sie aus einer älteren Version stammt).
fn read_review_file(path: &Path) -> Result<Bundle> {
    let dir = std::env::temp_dir().join(format!("ort-verify-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).map_err(Error::Io)?;
    let result = (|| {
        let copy = dir.join("review.sqlite");
        std::fs::copy(path, &copy).map_err(Error::Io)?;
        // Noch nicht eingearbeitete Änderungen, falls die App die Datei gerade offen hat.
        let mut wal = path.as_os_str().to_owned();
        wal.push("-wal");
        if Path::new(&wal).is_file() {
            std::fs::copy(&wal, dir.join("review.sqlite-wal")).map_err(Error::Io)?;
        }
        let store = Store::open(&copy)?;
        let events = store.events()?;
        let (owner, _) =
            owner_key(&events).ok_or_else(|| invalid(tr!("Die Datei ist keine Review-Datei von Lamella.")))?;
        let mut records = store.records_where("ORDER BY id", &[])?;
        // Originale vor Dubletten, damit die Verweise beim Einlesen schon existieren.
        records.sort_by_key(|r| r.duplicate_of.is_some());
        Ok(Bundle {
            format: BUNDLE_FORMAT.into(),
            version: FORMAT_VERSION,
            kind: BundleKind::Package,
            review_id: store.review_id()?,
            title: ReviewState::build(&events).title,
            created_at: events.iter().map(|e| e.occurred_at.clone()).max().unwrap_or_else(now_timestamp),
            created_by: owner,
            recipient: None,
            people: Vec::new(),
            batches: store.batches()?.into_iter().filter(|b| b.status == "done").collect(),
            records,
            assignments: store.assignments(None)?,
            events,
        })
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// Ein Schlüssel, wie er beim Aufruf genannt wird: der Fingerabdruck selbst oder eine Identitätsdatei
/// (`.ortid`), aus der er gerechnet wird.
pub fn key_argument(text: &str) -> Result<String> {
    let path = Path::new(text);
    if path.is_file() {
        let identity = read_identity_file(&std::fs::read_to_string(path).map_err(Error::Io)?)?;
        return Ok(fingerprint(&identity.public_key));
    }
    if plain_fingerprint(text).len() != 32 {
        return Err(invalid(tr!(
            "„{}“ ist kein Fingerabdruck (32 Zeichen 0–9 und a–f) und keine Identitätsdatei.",
            text
        )));
    }
    Ok(text.to_string())
}

/// Lädt das Paket in ein Review im Speicher, aus der Sicht der Person, die es angelegt hat. Dabei
/// prüft [`merge_any`] Hashes, Signaturen, Ketten, Rechte und Regeln. Nur zum Lesen: Der Schlüssel
/// ist frisch erzeugt, und das Review verlässt dieses Modul nicht.
fn load(bundle: &Bundle) -> Result<(Review, Vec<String>)> {
    let (owner, _) = owner_key(&bundle.events)
        .ok_or_else(|| invalid(tr!("Im Paket fehlt das Ereignis, mit dem das Review angelegt wurde.")))?;
    let mut me = Identity::generate("")?;
    me.actor_id = owner;
    let store = Store::in_memory()?;
    store.set_meta("review_id", &bundle.review_id.to_string())?;
    let review = Review { store, me };
    let report = merge_any(&review, bundle)?;
    Ok((review, report.rejected))
}

/// Prüft ein Reproduktionspaket. `owner_key` ist der Fingerabdruck, den die Autorinnen und Autoren an
/// anderer Stelle genannt haben; ohne ihn zeigt die Prüfung nur, dass das Paket in sich stimmt.
pub fn verify(bundle: &Bundle, expected_owner_key: Option<&str>) -> Verification {
    check_all(bundle, false, expected_owner_key, &[])
}

/// Prüft ein Reproduktionspaket oder eine Review-Datei. `member_keys` sind Fingerabdrücke, die einzelne
/// Mitglieder an anderer Stelle genannt haben: Jeder muss zu einem Mitglied des Reviews gehören.
pub fn verify_source(source: &Source, expected_owner_key: Option<&str>, member_keys: &[String]) -> Verification {
    check_all(&source.bundle, source.review_file, expected_owner_key, member_keys)
}

fn check_all(bundle: &Bundle, file: bool, expected_owner_key: Option<&str>, named_keys: &[String]) -> Verification {
    let people: BTreeSet<Uuid> = bundle.events.iter().map(|e| e.actor_id).collect();
    let attested = attestation(&bundle.events);
    let owner = owner_key(&bundle.events).map(|(_, key)| fingerprint(&key));
    let (stamps, milestones) = crate::timestamp::overview(&bundle.events);
    let mut out = Verification {
        timestamps: stamps.clone(),
        milestones,
        ok: false,
        review_file: file,
        review_id: bundle.review_id,
        title: bundle.title.clone(),
        exported_at: attested.filter(|_| !file).map(|e| e.occurred_at.clone()),
        last_event_at: bundle.events.iter().map(|e| e.occurred_at.clone()).max(),
        owner_key: owner.clone(),
        n_events: bundle.events.len() as i64,
        n_records: bundle.records.len() as i64,
        n_people: people.len() as i64,
        members: Vec::new(),
        checks: Vec::new(),
        flow: None,
        registration: None,
        deviations: Vec::new(),
    };
    let mut check = |key: &'static str, title: String, problems: Vec<String>, passed: String| {
        let ok = problems.is_empty();
        out.checks.push(Check { key, title, ok, details: if ok { vec![passed] } else { problems } });
        ok
    };

    // 1. Was im Paket stehen darf
    let mut problems = Vec::new();
    if file {
        let passed = tr!("Geprüft wurde eine Kopie der Review-Datei; die Datei selbst bleibt unverändert.");
        check("file", tr!("Review-Datei"), Vec::new(), passed);
    } else {
        if bundle.kind != BundleKind::Publication {
            problems.push(tr!("Die Datei ist ein Paket oder eine Rückmeldung für das Team, kein Reproduktionspaket."));
        }
        if !bundle.people.is_empty() {
            problems.push(tr!("Das Paket enthält Namen von Personen."));
        }
        let full = bundle.records.iter().filter(|r| !r.abstract_text.is_empty() || r.raw != json!({})).count();
        if full > 0 {
            problems.push(tr!("{} Einträge tragen ein Abstract oder Rohdaten.", full));
        }
        check("format", tr!("Inhalt des Pakets"), problems, tr!("Keine Namen, keine Abstracts, keine Rohdaten."));
    }

    // 2. Log: Hashes, Signaturen, Ketten, Rechte, Regeln
    let loaded = match load(bundle) {
        Ok((review, rejected)) if rejected.is_empty() => Ok(review),
        Ok((_, rejected)) => Err(rejected),
        Err(e) => Err(vec![e.to_string()]),
    };
    let review = match loaded {
        Ok(review) => {
            let chains: BTreeSet<(Uuid, &str)> =
                bundle.events.iter().map(|e| (e.actor_id, e.stream.as_str())).collect();
            let passed = tr!(
                "{} Ereignisse in {} Ketten von {} Personen: Hash, Signatur, lückenlose Folge, Rechte und Regeln stimmen.",
                bundle.events.len(),
                chains.len(),
                people.len()
            );
            check("log", tr!("Log"), Vec::new(), passed);
            review
        }
        Err(problems) => {
            check("log", tr!("Log"), problems, String::new());
            return out;
        }
    };

    // 3. Einträge gegen die Importe und gegen die Bestätigung der Leitung
    let mut problems = Vec::new();
    let imports: Vec<&Event> = bundle.events.iter().filter(|e| e.event_type == "RecordsImported").collect();
    let mut by_batch: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for r in &bundle.records {
        by_batch.entry(r.batch_id.to_string()).or_default().push(r.id.to_string());
    }
    for e in &imports {
        let batch = e.payload_str("batch_id").unwrap_or_default();
        let mut ids = by_batch.remove(batch).unwrap_or_default();
        ids.sort();
        let name = e.payload_str("filename").unwrap_or(batch);
        if e.payload.get("n_records").and_then(Value::as_i64) != Some(ids.len() as i64) {
            problems.push(tr!("Import „{}“: Die Zahl der Einträge passt nicht zum signierten Import.", name));
        } else if e.payload_str("record_ids_sha256").is_some_and(|d| d != sha256_hex(ids.join("\n").as_bytes())) {
            problems.push(tr!("Import „{}“: Die Einträge sind nicht die des signierten Imports.", name));
        }
    }
    if !by_batch.is_empty() {
        problems.push(tr!(
            "{} Einträge gehören zu keinem signierten Import.",
            by_batch.values().map(Vec::len).sum::<usize>()
        ));
    }
    match (attested.filter(|_| !file), records_digest(&bundle.records)) {
        (Some(e), Ok(digest)) if e.payload_str("records_sha256") != Some(&digest) => problems.push(tr!(
            "Die Angaben zu den Einträgen (Titel, Autoren, Jahr, DOI) sind nicht die, die die Leitung bestätigt hat."
        )),
        (_, Err(e)) => problems.push(e.to_string()),
        _ => {}
    }
    let passed = if file {
        tr!(
            "{} Einträge aus {} Importen; die signierte Prüfsumme jedes Imports stimmt.",
            bundle.records.len(),
            imports.len()
        )
    } else {
        tr!("{} Einträge aus {} Importen, wie von der Leitung bestätigt.", bundle.records.len(), imports.len())
    };
    check("records", tr!("Einträge und Importe"), problems, passed);

    // 4. Zuweisungen der Stufen
    let mut problems = Vec::new();
    let stages: Vec<&Event> = bundle.events.iter().filter(|e| e.event_type == "StageInstanceOpened").collect();
    for e in &stages {
        let Some(stage) = e.stage_instance_id else { continue };
        let name = e.payload_str("name").unwrap_or_default();
        let ids = review.store.assignments(Some(&stage)).unwrap_or_default();
        let digest = review.store.assignment_digest(&stage).unwrap_or_default();
        let counted = e.payload.get("n_records").and_then(Value::as_i64);
        if e.payload_str("record_ids_sha256").is_some_and(|d| d != digest)
            || counted.is_some_and(|n| n != ids.len() as i64)
        {
            problems.push(tr!("Stufe „{}“: Die zugewiesenen Einträge sind nicht die der signierten Stufe.", name));
        }
    }
    check(
        "assignments",
        tr!("Zuweisungen"),
        problems,
        tr!("{} Stufen mit den Einträgen, mit denen sie geöffnet wurden.", stages.len()),
    );

    // 5. Bestätigung des Stands; eine Review-Datei ist ein Arbeitsstand und trägt keine.
    let mut problems = Vec::new();
    match attested.filter(|_| !file) {
        None if file => {}
        None => problems.push(tr!("Im Log fehlt die Bestätigung der Leitung für diesen Stand.")),
        Some(e) => match heads_digest(&bundle.events, Some(&e.event_id)) {
            Ok(digest) if e.payload_str("heads_sha256") == Some(&digest) => {}
            Ok(_) => problems.push(tr!(
                "Das Log ist nicht auf dem Stand, den die Leitung bestätigt hat: Es fehlen Ereignisse oder es sind welche dazugekommen."
            )),
            Err(e) => problems.push(e.to_string()),
        },
    }
    let passed =
        tr!("Die Leitung hat genau diesen Stand am {} bestätigt.", day(out.exported_at.as_deref().unwrap_or_default()));
    if !file {
        check("attestation", tr!("Bestätigter Stand"), problems, passed);
    }

    // Zeitstempel: Signatur des Dienstes, Hash über die Kettenköpfe, Ereignisse im Log
    if !stamps.is_empty() {
        let problems: Vec<String> = stamps
            .iter()
            .filter(|x| !x.valid)
            .map(|x| tr!("Zeitstempel vom {} ({}): {}", x.stamp.time, x.stamp.tsa, x.problem))
            .collect();
        let unchecked: i64 = stamps.iter().map(|x| x.n_unchecked).sum();
        let mut passed = tr!(
            "{} Zeitstempel nach RFC 3161 passen zum Log, der letzte vom {}. Nicht geprüft ist, ob die Zertifikate der Dienste zu einer vertrauenswürdigen Stelle führen.",
            stamps.len(),
            stamps.last().map(|x| x.stamp.time.as_str()).unwrap_or_default()
        );
        if unchecked > 0 {
            passed.push_str(&tr!(
                " {} genannte Ketten fehlen in dieser Datei und ließen sich nicht nachrechnen.",
                unchecked
            ));
        }
        check("timestamps", tr!("Zeitstempel"), problems, passed);
    }
    // 6. Zahlen des Flussdiagramms
    match review.report() {
        Ok(report) => {
            let mut passed = tr!("Das Flussdiagramm geht auf: {} identifiziert.", report.flow.identified);
            let blind = review.blind_stage_names().unwrap_or_default();
            if !blind.is_empty() {
                passed
                    .push_str(&tr!(" Verblindet, ihre Entscheidungen zählen deshalb als offen: {}.", blind.join(", ")));
            }
            check("flow", tr!("Flussdiagramm"), report.problems.clone(), passed);
            out.flow = Some(report.flow);
            out.registration = report.protocol.registration;
            out.deviations = report.protocol.deviations;
        }
        Err(e) => {
            check("flow", tr!("Flussdiagramm"), vec![e.to_string()], String::new());
        }
    }

    // 7. Schlüssel, falls einer zum Vergleich genannt ist
    if let Some(expected) = expected_owner_key {
        let same = owner.as_deref().is_some_and(|o| plain_fingerprint(o) == plain_fingerprint(expected));
        let problems = if same {
            Vec::new()
        } else {
            vec![tr!("Das Review wurde mit einem anderen Schlüssel angelegt als dem genannten.")]
        };
        check("owner_key", tr!("Schlüssel"), problems, tr!("Das Review wurde mit dem genannten Schlüssel angelegt."));
    }

    // 8. Schlüssel einzelner Mitglieder, falls welche genannt sind
    let mut members = review.state().map(|state| member_keys(&state, &bundle.events)).unwrap_or_default();
    if !named_keys.is_empty() {
        let mut problems = Vec::new();
        for named in named_keys {
            match members.iter_mut().find(|m| plain_fingerprint(&m.fingerprint) == plain_fingerprint(named)) {
                Some(member) => member.named = true,
                None => problems.push(tr!("Kein Mitglied des Reviews hat den Schlüssel {}.", named)),
            }
        }
        let n = members.iter().filter(|m| m.named).count();
        let passed =
            tr!("Genannte Schlüssel, die zu Mitgliedern des Reviews gehören: {} von {} Mitgliedern.", n, members.len());
        check("member_keys", tr!("Schlüssel der Mitglieder"), problems, passed);
    }
    out.members = members;

    out.ok = out.checks.iter().all(|c| c.ok);
    out
}

/// Aufruf des Prüfwerkzeugs.
pub fn usage() -> String {
    tr!("Aufruf: ort-verify <Reproduktionspaket (Datei oder Ordner) oder Review-Datei .ortreview> [--owner-key <Fingerabdruck oder .ortid>] [--member-key <Fingerabdruck oder .ortid>]… [--json] [--lang de|en]\n")
}

/// Das Ergebnis als lesbarer Text.
pub fn verification_text(v: &Verification, compared_key: bool) -> String {
    let mut out =
        if v.review_file { tr!("Review-Datei: {}\n", v.title) } else { tr!("Reproduktionspaket: {}\n", v.title) };
    out.push_str(&tr!("Review {}\n", v.review_id));
    if let Some(at) = &v.exported_at {
        out.push_str(&tr!("Stand vom {}\n", day(at)));
    } else if let Some(at) = v.last_event_at.as_ref().filter(|_| v.review_file) {
        out.push_str(&tr!("Arbeitsstand, letztes Ereignis vom {}\n", day(at)));
    }
    out.push('\n');
    for c in &v.checks {
        let mark = if c.ok { tr!("in Ordnung") } else { tr!("FEHLER") };
        out.push_str(&format!("[{mark}] {}\n", c.title));
        for detail in c.details.iter().filter(|d| !d.is_empty()) {
            out.push_str(&format!("    {detail}\n"));
        }
    }
    if let Some(flow) = &v.flow {
        out.push_str(&tr!("\nFlussdiagramm, neu gerechnet\n"));
        out.push_str(&tr!("    identifiziert: {}\n", flow.identified));
        out.push_str(&tr!("    nach Dubletten: {}\n", flow.unique));
        for level in &flow.levels {
            out.push_str(&tr!(
                "    {}: {} geprüft, {} eingeschlossen\n",
                level.label,
                level.included + level.excluded,
                level.included
            ));
        }
    }
    if v.flow.is_some() {
        out.push_str(&tr!("\nProtokoll\n"));
        match &v.registration {
            Some(r) => out.push_str(&tr!("    registriert am {}: {} {}\n", r.registered_on, r.registry, r.identifier)),
            None => out.push_str(&tr!("    Im Log ist keine Registrierung festgehalten.\n")),
        }
        match v.deviations.len() {
            0 => out.push_str(&tr!("    keine Abweichungen\n")),
            1 => out.push_str(&tr!("    1 Abweichung:\n")),
            n => out.push_str(&tr!("    {} Abweichungen:\n", n)),
        }
        for d in &v.deviations {
            let note = if d.note.trim().is_empty() { String::new() } else { format!(" ({})", d.note.trim()) };
            out.push_str(&format!("    - {} {}{note}\n", day(&d.at), d.title));
        }
    }
    if !v.timestamps.is_empty() {
        out.push_str(&tr!("\nZeitstempel (RFC 3161, Zeiten in UTC)\n"));
        for x in &v.timestamps {
            let state = if x.valid { tr!("passt zum Log") } else { tr!("FEHLER: {}", x.problem) };
            out.push_str(&tr!(
                "    {}  {}: {} Ereignisse in {} Ketten, {}\n",
                x.stamp.time,
                x.stamp.tsa,
                x.stamp.n_events,
                x.stamp.n_chains,
                state
            ));
            out.push_str(&tr!("        SHA-256 des Stands: {}\n", x.stamp.heads_sha256));
            if let Some(signer) = &x.signer {
                out.push_str(&tr!("        Zertifikat: {} (Fingerabdruck {})\n", signer.subject, signer.fingerprint));
            }
            for label in &x.covers {
                out.push_str(&tr!("        belegt: {}\n", label));
            }
        }
        for m in v.milestones.iter().filter(|m| m.stamped.is_none()) {
            out.push_str(&tr!("    ohne Zeitstempel: {}\n", m.label));
        }
    }
    if let Some(key) = &v.owner_key {
        out.push_str(&tr!("\nFingerabdruck des Schlüssels, mit dem das Review angelegt wurde:\n    {}\n", key));
        if !compared_key {
            out.push_str(&tr!("    Nicht verglichen. Ohne Vergleich mit einer Angabe der Autorinnen und Autoren zeigt die Prüfung nur, dass der Stand in sich stimmt.\n"));
        }
    }
    if !v.members.is_empty() {
        out.push_str(&tr!("\nSchlüssel der Mitglieder (Personen erscheinen nur als ID)\n"));
        for m in &v.members {
            let named = if m.named { tr!("  [genannt und gefunden]") } else { String::new() };
            let role = role_text(&m.role);
            let events = tr!("{} Ereignisse", m.n_events);
            out.push_str(&format!(
                "    {}  {role}, {events}: {}{named}\n",
                &m.actor_id.to_string()[..8],
                m.fingerprint
            ));
        }
    }
    out.push('\n');
    out.push_str(&match (v.ok, v.review_file) {
        (true, false) => tr!("Ergebnis: Das Paket ist in Ordnung.\n"),
        (false, false) => tr!("Ergebnis: Das Paket besteht die Prüfung nicht.\n"),
        (true, true) => tr!("Ergebnis: Die Review-Datei ist in Ordnung.\n"),
        (false, true) => tr!("Ergebnis: Die Review-Datei besteht die Prüfung nicht.\n"),
    });
    out
}
