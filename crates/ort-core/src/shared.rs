//! Austausch über einen gemeinsamen Ordner (#7).
//!
//! Optional verknüpft jedes Mitglied denselben Ordner eines Sync-Dienstes oder Laufwerks mit dem Review.
//! Ein Abgleich ([`Review::sync_shared`]) liest, was für die eigene Person neu im Ordner liegt, und legt
//! danach den eigenen Stand ab: die Leitung je Mitglied ein Paket, jede Person ihre Rückmeldung an die
//! Leitung. Einen Server gibt es weiter nicht, und [`crate::exchange::merge`] prüft wie beim Weg von Hand.
//!
//! - Jede Datei ist für genau eine Person versiegelt ([`crate::sealed`]). Der Ordner darf deshalb dem
//!   ganzen Team gehören, ohne dass die Verblindung leidet.
//! - Je Absender, Empfängerin und Art gibt es eine Datei: `<Review>.<von>.<an>.<pkg|votes>.ortx`. Sie wird
//!   durch den neuesten Stand ersetzt (erst unter anderem Namen geschrieben, dann umbenannt). Der Ordner
//!   wächst nicht, und aufzuräumen gibt es nichts.
//! - Geschrieben wird nur, wenn sich der eigene Stand geändert hat; gelesen nur, was sich seit dem
//!   letzten Mal geändert hat. Eine Datei, die sich nicht öffnen lässt (der Sync-Dienst ist noch nicht
//!   fertig), wird gemeldet und beim nächsten Abgleich wieder versucht.
//! - Der Ordner ist eine Einstellung auf diesem Rechner (`ProjectSettings::shared_dir`), der Merkzettel des
//!   Abgleichs steht daneben in `meta`. Nichts davon erreicht das Log oder ein Paket.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{invalid, not_found, Error, Result};
use crate::event::{now_timestamp, sha256_hex};
use crate::exchange::{export_package, export_return, merge, BundleKind, MergeReport};
use crate::sealed::{seal, unseal, SEALED_EXTENSION};
use crate::service::{Review, MANAGE_ROLES};
use crate::tr;

const MEMO_KEY: &str = "shared_sync";

/// Was sich der Abgleich auf diesem Rechner merkt.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Memo {
    /// Für welchen Ordner der Merkzettel gilt; mit einem anderen Ordner beginnt er neu.
    folder: String,
    /// Je eigener Datei das Standkennzeichen, mit dem sie geschrieben wurde.
    out: BTreeMap<String, String>,
    /// Je fremder Datei, was zuletzt eingelesen wurde.
    seen: BTreeMap<String, Seen>,
    last_sync: String,
    /// Abweisungen und zu spät angekommene eigene Arbeit, bis die Person sie gesehen hat. Ein Abgleich im
    /// Hintergrund soll sie nicht verschlucken.
    notes: Vec<SyncNote>,
    /// Gesehene Hinweise; dieselbe Abweisung kommt mit jeder neuen Rückmeldung wieder und bleibt dann still.
    acknowledged: BTreeSet<String>,
}

/// Ein Hinweis aus einem Abgleich, der bleibt, bis die Person ihn gesehen hat.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncNote {
    /// Von wem die Datei kam.
    pub name: String,
    pub text: String,
    /// Woran derselbe Hinweis wiedererkannt wird.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub key: String,
    pub at: String,
}

/// Eine Abweisung ohne den angehängten Satz über übersprungene Ereignisse.
fn without_skipped(text: &str) -> String {
    let one = format!(" {}", tr!("1 weiteres Ereignis dieser Kette wurde deshalb nicht übernommen."));
    if let Some(head) = text.strip_suffix(&one) {
        return head.to_string();
    }
    let many = tr!("{} weitere Ereignisse dieser Kette wurden deshalb nicht übernommen.", "\u{1}");
    if let Some((before, after)) = many.split_once('\u{1}') {
        if let Some(head) = text.strip_suffix(after) {
            let head = head.trim_end_matches(|c: char| c.is_ascii_digit());
            if let Some(head) = head.strip_suffix(before) {
                return head.trim_end().to_string();
            }
        }
    }
    text.to_string()
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Seen {
    size: u64,
    modified: String,
    sha256: String,
}

/// Eine Datei, die dieser Abgleich abgelegt hat.
#[derive(Clone, Debug, Serialize)]
pub struct Written {
    pub actor_id: Uuid,
    pub name: String,
    pub kind: BundleKind,
    pub events: usize,
}

/// Eine Datei, die dieser Abgleich eingelesen hat.
#[derive(Clone, Debug, Serialize)]
pub struct Received {
    pub actor_id: Uuid,
    pub name: String,
    pub kind: BundleKind,
    pub report: MergeReport,
}

/// Eine Datei für die eigene Person, die sich nicht einlesen ließ.
#[derive(Clone, Debug, Serialize)]
pub struct Unreadable {
    pub file: String,
    pub name: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct SyncReport {
    pub folder: String,
    pub synced_at: String,
    pub written: Vec<Written>,
    /// Eigene Dateien, die schon auf dem neuesten Stand waren.
    pub unchanged: usize,
    pub received: Vec<Received>,
    pub unreadable: Vec<Unreadable>,
    /// Eigene Dateien an Personen, die sie nicht mehr bekommen.
    pub removed: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct SharedStatus {
    /// Leer heißt: kein Ordner verknüpft.
    pub folder: String,
    pub reachable: bool,
    /// Zeitpunkt des letzten Abgleichs mit diesem Ordner, leer ohne.
    pub last_sync: String,
    /// Ungesehene Hinweise aus früheren Abgleichen.
    pub notes: Vec<SyncNote>,
}

/// Teile eines Dateinamens im Ordner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileName {
    pub review_id: Uuid,
    pub sender: Uuid,
    pub recipient: Uuid,
    pub kind: BundleKind,
}

impl FileName {
    pub fn parse(name: &str) -> Option<FileName> {
        let parts: Vec<&str> = name.split('.').collect();
        let [review, sender, recipient, kind, extension] = parts.as_slice() else { return None };
        let kind = match *kind {
            "pkg" => BundleKind::Package,
            "votes" => BundleKind::Return,
            _ => return None,
        };
        (*extension == SEALED_EXTENSION).then_some(())?;
        Some(FileName {
            review_id: Uuid::parse_str(review).ok()?,
            sender: Uuid::parse_str(sender).ok()?,
            recipient: Uuid::parse_str(recipient).ok()?,
            kind,
        })
    }

    pub fn text(&self) -> String {
        let kind = if self.kind == BundleKind::Package { "pkg" } else { "votes" };
        format!("{}.{}.{}.{}.{}", self.review_id, self.sender, self.recipient, kind, SEALED_EXTENSION)
    }
}

fn seen_of(path: &Path) -> Seen {
    let meta = std::fs::metadata(path).ok();
    let modified = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos().to_string())
        .unwrap_or_default();
    Seen { size: meta.map(|m| m.len()).unwrap_or(0), modified, sha256: String::new() }
}

/// Schreibt erst unter anderem Namen und benennt dann um: Im Ordner liegt nie eine halbe Datei
/// unter dem endgültigen Namen.
fn write_whole(folder: &Path, name: &str, text: &str) -> Result<()> {
    let part = folder.join(format!(".{name}.part"));
    std::fs::write(&part, text)?;
    std::fs::rename(&part, folder.join(name)).inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })?;
    Ok(())
}

/// Eine versiegelte Datei für den Weg von Hand: für wen sie ist und was darin steht.
#[derive(Clone, Debug, Serialize)]
pub struct SealedFile {
    pub actor_id: Uuid,
    /// Name der Person, nur für die Anzeige.
    pub name: String,
    pub events: usize,
    /// Der Inhalt der Datei.
    #[serde(skip)]
    pub text: String,
}

impl Review {
    /// Das Paket für ein Mitglied, für genau diese Person versiegelt. Auch von Hand weitergegeben (Mail,
    /// Cloud-Ordner) kann es niemand sonst lesen: weder Titel noch Abstracts noch Stimmen.
    pub fn sealed_package(&self, actor: &Uuid) -> Result<SealedFile> {
        let state = self.state()?;
        let member = state.members.get(actor).ok_or_else(|| not_found(tr!("Diese Person ist kein Mitglied.")))?;
        let bundle = export_package(self, actor)?;
        Ok(SealedFile {
            actor_id: *actor,
            name: self.shown_name(actor)?,
            events: bundle.events.len(),
            text: seal(&bundle, actor, &member.public_key)?,
        })
    }

    /// Die eigene Rückmeldung, je Person mit Leitungsrolle einmal und nur für sie versiegelt.
    pub fn sealed_returns(&self) -> Result<Vec<SealedFile>> {
        let state = self.state()?;
        let bundle = export_return(self)?;
        let mut files = Vec::new();
        for (actor, member) in &state.members {
            if *actor != self.me.actor_id && MANAGE_ROLES.contains(&member.role.as_str()) {
                files.push(SealedFile {
                    actor_id: *actor,
                    name: self.shown_name(actor)?,
                    events: bundle.events.len(),
                    text: seal(&bundle, actor, &member.public_key)?,
                });
            }
        }
        if files.is_empty() {
            return Err(invalid(tr!(
                "Außer dir leitet niemand dieses Review. Es gibt niemanden, der eine Rückmeldung einliest."
            )));
        }
        Ok(files)
    }

    fn shared_folder(&self) -> Result<Option<PathBuf>> {
        let dir = self.project_settings()?.shared_dir;
        Ok((!dir.is_empty()).then(|| PathBuf::from(dir)))
    }

    fn shared_memo(&self, folder: &Path) -> Result<Memo> {
        let memo: Memo = serde_json::from_str(&self.store.meta(MEMO_KEY)?.unwrap_or_default()).unwrap_or_default();
        match memo.folder == folder.to_string_lossy() {
            true => Ok(memo),
            false => Ok(Memo { folder: folder.to_string_lossy().into_owned(), ..Memo::default() }),
        }
    }

    fn shown_name(&self, actor: &Uuid) -> Result<String> {
        Ok(self.store.person_name(actor)?.unwrap_or_else(|| actor.to_string()[..8].to_string()))
    }

    /// Verknüpft den gemeinsamen Ordner oder löst ihn (`None`). Lokal, kein Ereignis.
    pub fn set_shared_folder(&self, folder: Option<&Path>) -> Result<()> {
        let mut settings = self.project_settings()?;
        settings.shared_dir = match folder {
            Some(folder) => {
                let folder = folder
                    .canonicalize()
                    .map_err(|_| not_found(tr!("Der gemeinsame Ordner ist nicht erreichbar: {}", folder.display())))?;
                if !folder.is_dir() {
                    return Err(invalid(tr!("Das ist kein Ordner: {}", folder.display())));
                }
                folder.to_string_lossy().into_owned()
            }
            None => String::new(),
        };
        self.set_project_settings(&settings)
    }

    /// Übernimmt den Ordner einer versiegelten Datei als gemeinsamen Ordner, wenn noch keiner verknüpft ist
    /// und die Datei nach ihrem Namen aus einem solchen Ordner stammt: Wer über die Datei im Ordner beitritt,
    /// muss ihn nicht noch einmal wählen.
    pub fn adopt_shared_folder(&self, file: &Path) -> Result<bool> {
        let named = file.file_name().and_then(|n| n.to_str()).and_then(FileName::parse);
        let fits =
            named.is_some_and(|n| self.id().is_ok_and(|id| id == n.review_id) && n.recipient == self.me.actor_id);
        match (fits && self.shared_folder()?.is_none(), file.parent()) {
            (true, Some(folder)) => self.set_shared_folder(Some(folder)).map(|_| true),
            _ => Ok(false),
        }
    }

    pub fn shared_status(&self) -> Result<SharedStatus> {
        let Some(folder) = self.shared_folder()? else { return Ok(SharedStatus::default()) };
        let memo = self.shared_memo(&folder)?;
        Ok(SharedStatus {
            reachable: folder.is_dir(),
            last_sync: memo.last_sync,
            notes: memo.notes,
            folder: folder.to_string_lossy().into_owned(),
        })
    }

    /// Die Hinweise des Abgleichs sind gesehen; dieselben erscheinen nicht wieder.
    pub fn acknowledge_shared_notes(&self) -> Result<()> {
        let Some(folder) = self.shared_folder()? else { return Ok(()) };
        let mut memo = self.shared_memo(&folder)?;
        let seen: Vec<String> = memo.notes.drain(..).map(|n| n.key).collect();
        memo.acknowledged.extend(seen);
        self.store.set_meta(MEMO_KEY, &serde_json::to_string(&memo)?)
    }

    /// Gleicht mit dem gemeinsamen Ordner ab: erst einlesen, was für die eigene Person neu ist, dann den
    /// eigenen Stand ablegen. So enthält ein Paket der Leitung schon, was sie eben eingelesen hat.
    pub fn sync_shared(&self) -> Result<SyncReport> {
        let folder = self
            .shared_folder()?
            .ok_or_else(|| invalid(tr!("Für dieses Review ist kein gemeinsamer Ordner verknüpft.")))?;
        if !folder.is_dir() {
            return Err(not_found(tr!("Der gemeinsame Ordner ist nicht erreichbar: {}", folder.display())));
        }
        let (review_id, me) = (self.id()?, self.me.actor_id);
        let mut memo = self.shared_memo(&folder)?;
        let mut report = SyncReport { folder: folder.to_string_lossy().into_owned(), ..SyncReport::default() };

        let mut files: Vec<(FileName, String)> = Vec::new();
        for entry in std::fs::read_dir(&folder)? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            if let Some(parsed) = FileName::parse(&name).filter(|f| f.review_id == review_id) {
                files.push((parsed, name));
            }
        }
        // Pakete vor Rückmeldungen, sonst in fester Reihenfolge
        files.sort_by_key(|(f, name)| (f.kind != BundleKind::Package, name.clone()));

        for (file, name) in files.iter().filter(|(f, _)| f.recipient == me && f.sender != me) {
            let path = folder.join(name);
            let mut now = seen_of(&path);
            let before = memo.seen.get(name).cloned().unwrap_or_default();
            if (now.size, &now.modified) == (before.size, &before.modified) && !before.sha256.is_empty() {
                continue;
            }
            let sender = self.shown_name(&file.sender)?;
            let mut unreadable = |reason: String| {
                report.unreadable.push(Unreadable { file: name.clone(), name: sender.clone(), reason })
            };
            let text = match std::fs::read_to_string(&path) {
                Ok(text) => text,
                Err(_) => {
                    unreadable(tr!("Die Datei ist unvollständig oder keine versiegelte Datei."));
                    continue;
                }
            };
            now.sha256 = sha256_hex(text.as_bytes());
            if now.sha256 == before.sha256 {
                memo.seen.insert(name.clone(), now);
                continue;
            }
            let merged = unseal(&text, &self.me).and_then(|bundle| {
                match bundle.created_by == file.sender && bundle.kind == file.kind {
                    true => merge(self, &bundle),
                    false => Err(invalid(tr!("Der Inhalt der Datei passt nicht zu ihrem Namen."))),
                }
            });
            match merged {
                Ok(merged) => {
                    memo.seen.insert(name.clone(), now);
                    // Der Name kann erst mit dieser Datei bekannt geworden sein.
                    let name = self.shown_name(&file.sender)?;
                    // Dieselbe Abweisung kommt mit jeder Rückmeldung wieder, nur die Zahl der übersprungenen
                    // Ereignisse wächst; verglichen wird ohne sie.
                    let texts = merged
                        .rejected
                        .iter()
                        .map(|r| (tr!("Abgewiesen: {}", r), without_skipped(r)))
                        .chain(merged.late.iter().map(|l| (late_text(l), late_text(l))));
                    for (text, key) in texts {
                        if !memo.acknowledged.contains(&key) && !memo.notes.iter().any(|n| n.key == key) {
                            memo.notes.push(SyncNote { name: name.clone(), text, key, at: now_timestamp() });
                        } else if let Some(note) = memo.notes.iter_mut().find(|n| n.key == key) {
                            note.text = text;
                        }
                    }
                    report.received.push(Received { actor_id: file.sender, name, kind: file.kind, report: merged });
                }
                // Ein Fehler der eigenen Datenbank ist kein Mangel der Datei im Ordner.
                Err(e @ (Error::Db(_) | Error::Io(_))) => return Err(e),
                Err(e) => unreadable(e.to_string()),
            }
        }

        // Ablegen: Wer leitet, schickt jedem Mitglied ein Paket; jede Person schickt ihre Rückmeldung an
        // alle, die leiten. Zwischen zwei Leitungen geht beides, weil ein Paket bei verblindeten Stufen
        // die eigenen Stimmen des Absenders nicht enthält.
        let state = self.state()?;
        let manages = |actor: &Uuid| state.members.get(actor).is_some_and(|m| MANAGE_ROLES.contains(&m.role.as_str()));
        let own_events = self.store.n_events_of(&me)?;
        let (package_token, return_token) =
            (self.store.state_token()?, format!("{own_events}.{}", self.store.person_name(&me)?.unwrap_or_default()));
        let mut wanted = BTreeSet::new();
        for (actor, member) in state.members.iter().filter(|(a, _)| **a != me) {
            let mut kinds = Vec::new();
            if manages(&me) {
                kinds.push(BundleKind::Package);
            }
            if state.members.contains_key(&me) && manages(actor) && own_events > 0 {
                kinds.push(BundleKind::Return);
            }
            for kind in kinds {
                let name = FileName { review_id, sender: me, recipient: *actor, kind }.text();
                wanted.insert(name.clone());
                let token = if kind == BundleKind::Package { &package_token } else { &return_token };
                if memo.out.get(&name) == Some(token) && folder.join(&name).is_file() {
                    report.unchanged += 1;
                    continue;
                }
                let bundle = match kind {
                    BundleKind::Package => export_package(self, actor)?,
                    _ => export_return(self)?,
                };
                write_whole(&folder, &name, &seal(&bundle, actor, &member.public_key)?)?;
                memo.out.insert(name, token.clone());
                report.written.push(Written {
                    actor_id: *actor,
                    name: self.shown_name(actor)?,
                    kind,
                    events: bundle.events.len(),
                });
            }
        }
        // Eigene Dateien, die niemand mehr bekommt (die Person ist kein Mitglied mehr oder leitet nicht mehr)
        for (_, name) in files.iter().filter(|(f, name)| f.sender == me && !wanted.contains(name)) {
            if std::fs::remove_file(folder.join(name)).is_ok() {
                report.removed += 1;
            }
        }
        memo.out.retain(|name, _| wanted.contains(name));
        memo.seen.retain(|name, _| folder.join(name).is_file());
        memo.last_sync = now_timestamp();
        report.synced_at = memo.last_sync.clone();
        self.store.set_meta(MEMO_KEY, &serde_json::to_string(&memo)?)?;
        Ok(report)
    }
}

/// Satz für eigene Arbeit, die nach dem Schließen der Stufe ankam.
pub fn late_text(late: &crate::exchange::LateWork) -> String {
    match late.n_records {
        1 => tr!(
            "In „{}“ kam deine Arbeit an 1 Eintrag erst nach dem Schließen der Stufe an und zählt nicht.",
            late.stage
        ),
        n => tr!(
            "In „{}“ kam deine Arbeit an {} Einträgen erst nach dem Schließen der Stufe an und zählt nicht.",
            late.stage,
            n
        ),
    }
}
