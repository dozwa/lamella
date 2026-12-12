//! Volltexte im Team verteilen (#41): eine versiegelte Datei mit PDFs (`.ortfiles`).
//!
//! Die Leitung packt die beschafften Volltexte in eine Datei, die nur die genannten Personen öffnen
//! können; jede Person liest sie ein und hat die Volltexte sofort, ohne eigenen Ordner, ohne Zotero und
//! ohne „Im Ordner suchen“. Die Datei ist kein Paket: Sie trägt kein Ereignis, und nichts davon kommt ins
//! Log oder in ein Reproduktionspaket. Welche Datei zu welchem Eintrag gehört, steht schon im Log
//! (`FullTextStatusSet` mit Prüfsumme); eingelesen wird nur, was zu einer dort genannten Prüfsumme passt.
//!
//! Auf dem Rechner der Empfängerin liegen die Dateien als `<sha256>.pdf` in einem Ordner des Reviews im
//! Datenordner (die App nennt ihn). Das ist lokal wie ein verknüpfter Ordner und lässt sich wieder löschen;
//! `fulltext_location` sieht dort zuerst nach, gleich ob der Volltext aus einem Ordner oder aus Zotero kam.
//!
//! Aufbau: eine lesbare Kopfzeile (JSON) mit Review, Absender, Zahl der Dateien und je Empfängerin dem
//! Inhaltsschlüssel, versiegelt wie in `sealed` (X25519, XSalsa20-Poly1305). Danach je Datei 8 Byte Länge
//! (big endian), 24 Byte Nonce und der mit dem Inhaltsschlüssel verschlüsselte Inhalt: eine JSON-Zeile mit
//! Eintrag, Prüfsumme, Größe, laufender Nummer und Kennung der Datei, dann die Bytes der PDF. So steht jede
//! PDF nur einmal in der Datei, gleich für wie viele Personen, und die App hält nie mehr als eine PDF im
//! Speicher.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use crypto_box::{PublicKey, SecretKey};
use crypto_secretbox::aead::{Aead, KeyInit};
use crypto_secretbox::{Key, Nonce, XSalsa20Poly1305};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::error::{forbidden, integrity, invalid, Error, Result};
use crate::event::{box_public_key, sha256_hex};
use crate::fulltext::FileProblem;
use crate::service::{require, Review, MANAGE_ROLES, ROLES};
use crate::tr;

pub const FILES_FORMAT: &str = "ort-files";
pub const FILES_VERSION: u32 = 1;
/// Dateiendung einer Datei mit Volltexten.
pub const FILES_EXTENSION: &str = "ortfiles";
/// Größer darf eine einzelne PDF nicht sein.
const MAX_FILE: u64 = 1 << 30;
/// Größer darf die Kopfzeile nicht sein.
const MAX_HEADER: u64 = 1 << 20;
/// Prüfsummen, die dieser Rechner schon einmal verschickt hat (lokal).
const SENT_KEY: &str = "fulltext_sent";
/// Ordner der erhaltenen Volltexte auf diesem Rechner (lokal).
const RECEIVED_KEY: &str = "fulltext_received";

/// Inhaltsschlüssel, versiegelt für eine Person.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecipientKey {
    pub recipient: Uuid,
    /// Versiegelter Inhaltsschlüssel, Base64.
    pub key: String,
}

/// Die lesbare Kopfzeile.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FilesHeader {
    pub format: String,
    pub version: u32,
    pub review_id: Uuid,
    pub sender: Uuid,
    /// Kennung dieser Datei; jede Datei darin nennt sie, damit nichts aus einer anderen Datei hineinpasst.
    pub file_id: Uuid,
    pub count: u64,
    pub keys: Vec<RecipientKey>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct EntryMeta {
    file_id: Uuid,
    index: u64,
    record_id: Uuid,
    sha256: String,
    size: u64,
}

/// Was in die Datei soll.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct FilesSpec {
    /// Empfängerinnen; leer heißt alle anderen im Team.
    #[serde(default)]
    pub recipients: Vec<Uuid>,
    /// Nur Volltexte, die dieser Rechner noch nie verschickt hat (Nachlieferung).
    #[serde(default)]
    pub only_new: bool,
}

/// Ergebnis beim Erstellen.
#[derive(Clone, Debug, Serialize)]
pub struct FilesWritten {
    pub n_files: usize,
    pub bytes: u64,
    pub recipients: Vec<Uuid>,
    /// Volltexte, deren Datei hier fehlt oder nicht mehr die zugeordnete ist.
    pub skipped: Vec<FileProblem>,
}

/// Eine Datei, die beim Einlesen nicht übernommen wurde.
#[derive(Clone, Debug, Serialize)]
pub struct FileRejected {
    pub record_id: Uuid,
    pub title: String,
    pub reason: String,
}

/// Ergebnis beim Einlesen.
#[derive(Clone, Debug, Serialize)]
pub struct FilesReceived {
    pub review_id: Uuid,
    pub n_files: usize,
    /// Neu auf diesem Rechner.
    pub n_new: usize,
    /// Schon vorhanden.
    pub n_known: usize,
    pub rejected: Vec<FileRejected>,
}

/// Vorschau vor dem Erstellen: wie viele Volltexte in die Datei kämen.
#[derive(Clone, Debug, Serialize)]
pub struct FilesPreview {
    pub n_retrieved: usize,
    /// Davon schon einmal von diesem Rechner verschickt.
    pub n_sent: usize,
    pub bytes: u64,
    pub bytes_new: u64,
}

fn io(error: std::io::Error) -> Error {
    Error::Io(error)
}

fn broken() -> Error {
    integrity(tr!("Die Datei ist unvollständig oder verändert und lässt sich nicht öffnen."))
}

fn is_sha(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Liest die Kopfzeile, ohne etwas zu öffnen.
pub fn header(path: &Path) -> Result<FilesHeader> {
    let mut reader = BufReader::new(std::fs::File::open(path).map_err(io)?);
    read_header(&mut reader)
}

fn read_header(reader: &mut impl BufRead) -> Result<FilesHeader> {
    let mut line = Vec::new();
    reader.take(MAX_HEADER).read_until(b'\n', &mut line).map_err(io)?;
    let value: Value = serde_json::from_slice(&line)
        .map_err(|_| invalid(tr!("Die Datei ist keine Datei mit Volltexten von Lamella.")))?;
    if value.get("format").and_then(Value::as_str) != Some(FILES_FORMAT) {
        return Err(invalid(tr!("Die Datei ist keine Datei mit Volltexten von Lamella.")));
    }
    if value.get("version").and_then(Value::as_u64).unwrap_or(0) > FILES_VERSION as u64 {
        return Err(invalid(tr!("Diese Datei stammt aus einer neueren Version der App.")));
    }
    serde_json::from_value(value).map_err(|e| integrity(tr!("Die Datei ist beschädigt: {}", e)))
}

impl Review {
    fn sent_shas(&self) -> Result<BTreeSet<String>> {
        Ok(self.store.meta(SENT_KEY)?.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default())
    }

    /// Ordner der erhaltenen Volltexte auf diesem Rechner, falls schon einmal welche eingelesen wurden.
    pub fn received_folder(&self) -> Result<Option<PathBuf>> {
        Ok(self.store.meta(RECEIVED_KEY)?.filter(|p| !p.is_empty()).map(PathBuf::from))
    }

    /// Erhaltene Datei mit dieser Prüfsumme, wenn sie auf diesem Rechner liegt.
    pub(crate) fn received_file(&self, sha256: &str) -> Result<Option<PathBuf>> {
        if !is_sha(sha256) {
            return Ok(None);
        }
        Ok(self.received_folder()?.map(|dir| dir.join(format!("{sha256}.pdf"))).filter(|p| p.is_file()))
    }

    /// Vergisst den Ordner der erhaltenen Volltexte; die App hat ihn dann in den Papierkorb gelegt.
    pub fn forget_received_folder(&self) -> Result<()> {
        self.store.set_meta(RECEIVED_KEY, "")
    }

    /// Beschaffte Volltexte: Eintrag, Prüfsumme, Größe und wo die Datei hier liegt.
    fn retrieved(&self) -> Result<Vec<(Uuid, crate::fulltext::FullText)>> {
        Ok(self.fulltexts()?.status.into_iter().filter(|(_, f)| f.status == "retrieved").collect())
    }

    /// Wie viele Volltexte in eine Datei kämen.
    pub fn fulltext_files_preview(&self) -> Result<FilesPreview> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        let sent = self.sent_shas()?;
        let all = self.retrieved()?;
        let old: Vec<_> = all.iter().filter(|(_, f)| sent.contains(&f.sha256)).collect();
        let bytes: u64 = all.iter().map(|(_, f)| f.size.max(0) as u64).sum();
        let bytes_old: u64 = old.iter().map(|(_, f)| f.size.max(0) as u64).sum();
        Ok(FilesPreview { n_retrieved: all.len(), n_sent: old.len(), bytes, bytes_new: bytes - bytes_old })
    }

    /// Schreibt die beschafften Volltexte versiegelt nach `out`. `zotero_path` nennt zu einem Zotero-Anhang
    /// die Datei auf diesem Rechner (die App fragt Zotero). Jede Datei wird gegen ihre Prüfsumme geprüft;
    /// was fehlt oder nicht mehr passt, steht in `skipped` und bleibt draußen.
    pub fn write_fulltext_files(
        &self,
        spec: &FilesSpec,
        out: &Path,
        zotero_path: &dyn Fn(&str) -> Option<PathBuf>,
    ) -> Result<FilesWritten> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        let others: BTreeMap<Uuid, &crate::projection::Member> = state
            .members
            .iter()
            .filter(|(id, m)| **id != self.me.actor_id && ROLES.contains(&m.role.as_str()))
            .map(|(id, m)| (*id, m))
            .collect();
        let recipients: Vec<Uuid> = match spec.recipients.is_empty() {
            true => others.keys().copied().collect(),
            false => spec.recipients.clone(),
        };
        if recipients.is_empty() {
            return Err(invalid(tr!("Außer dir ist niemand im Team. Es gibt niemanden, für den die Datei wäre.")));
        }
        let mut content_key = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut content_key);
        let mut keys = Vec::new();
        for id in &recipients {
            let member = others.get(id).ok_or_else(|| invalid(tr!("Diese Person gehört nicht zum Team.")))?;
            let sealed = PublicKey::from_bytes(box_public_key(&member.public_key)?)
                .seal(&mut rand::rngs::OsRng, &content_key)
                .map_err(|_| invalid(tr!("Die Datei ließ sich nicht verschlüsseln.")))?;
            keys.push(RecipientKey { recipient: *id, key: B64.encode(sealed) });
        }

        // Erst prüfen, was mitkommt, damit die Kopfzeile die Zahl nennen kann.
        let sent = self.sent_shas()?;
        let folder = self.fulltext_folder()?.and_then(|f| f.canonicalize().ok());
        let mut chosen = Vec::new();
        let mut skipped = Vec::new();
        let mut seen = BTreeSet::new();
        for (id, fulltext) in self.retrieved()? {
            if spec.only_new && sent.contains(&fulltext.sha256) {
                continue;
            }
            let place = match self.received_file(&fulltext.sha256)? {
                Some(path) => Some(path),
                None if fulltext.origin == "zotero" => zotero_path(&fulltext.zotero_key),
                None if fulltext.origin == "library" => self.library_file(&fulltext.path).ok(),
                None => folder.as_ref().map(|f| f.join(&fulltext.path)),
            };
            let title = || self.store.record(&id).ok().flatten().map(|r| r.title).unwrap_or_default();
            let shown = if fulltext.origin == "zotero" { fulltext.zotero_key.clone() } else { fulltext.path.clone() };
            let problem = match place.as_deref().map(crate::fulltext::hash_file) {
                Some(Ok((sum, size))) if sum == fulltext.sha256 && (size as u64) <= MAX_FILE => None,
                Some(Ok(_)) => Some("changed"),
                _ => Some("missing"),
            };
            match problem {
                Some(problem) => skipped.push(FileProblem { record_id: id, title: title(), path: shown, problem }),
                None => {
                    seen.insert(fulltext.sha256.clone());
                    chosen.push((id, fulltext, place.unwrap_or_default()));
                }
            }
        }
        if chosen.is_empty() {
            return Err(invalid(match spec.only_new {
                true => tr!("Seit der letzten Datei ist kein Volltext dazugekommen, der hier lesbar ist."),
                false => tr!("Auf diesem Rechner ist kein beschaffter Volltext lesbar."),
            }));
        }

        let header = FilesHeader {
            format: FILES_FORMAT.into(),
            version: FILES_VERSION,
            review_id: self.id()?,
            sender: self.me.actor_id,
            file_id: Uuid::new_v4(),
            count: chosen.len() as u64,
            keys,
        };
        let part = out.with_extension(format!("{FILES_EXTENSION}.part"));
        let written = (|| -> Result<u64> {
            let mut file = std::io::BufWriter::new(std::fs::File::create(&part).map_err(io)?);
            let line = serde_json::to_string(&header)?;
            file.write_all(line.as_bytes()).map_err(io)?;
            file.write_all(b"\n").map_err(io)?;
            let cipher = XSalsa20Poly1305::new(Key::from_slice(&content_key));
            let mut bytes = line.len() as u64 + 1;
            for (index, (id, fulltext, place)) in chosen.iter().enumerate() {
                let data = std::fs::read(place).map_err(io)?;
                // Zwischen Prüfung und Lesen könnte jemand die Datei ersetzt haben.
                if sha256_hex(&data) != fulltext.sha256 {
                    return Err(integrity(tr!(
                        "Eine Datei hat sich während des Packens geändert. Versuche es noch einmal."
                    )));
                }
                let meta = EntryMeta {
                    file_id: header.file_id,
                    index: index as u64,
                    record_id: *id,
                    sha256: fulltext.sha256.clone(),
                    size: data.len() as u64,
                };
                let mut plain = serde_json::to_vec(&meta)?;
                plain.push(b'\n');
                plain.extend_from_slice(&data);
                let mut nonce = [0u8; 24];
                rand::rngs::OsRng.fill_bytes(&mut nonce);
                let sealed = cipher.encrypt(Nonce::from_slice(&nonce), plain.as_slice()).map_err(|_| broken())?;
                let length = (nonce.len() + sealed.len()) as u64;
                file.write_all(&length.to_be_bytes()).map_err(io)?;
                file.write_all(&nonce).map_err(io)?;
                file.write_all(&sealed).map_err(io)?;
                bytes += 8 + length;
            }
            file.flush().map_err(io)?;
            Ok(bytes)
        })();
        let bytes = match written {
            Ok(bytes) => bytes,
            Err(e) => {
                let _ = std::fs::remove_file(&part);
                return Err(e);
            }
        };
        std::fs::rename(&part, out).map_err(io)?;
        let mut memo = sent;
        memo.extend(seen);
        self.store.set_meta(SENT_KEY, &serde_json::to_string(&memo)?)?;
        Ok(FilesWritten { n_files: chosen.len(), bytes, recipients, skipped })
    }

    /// Liest eine Datei mit Volltexten ein und legt jede PDF, deren Prüfsumme im Log einem beschafften
    /// Volltext des Eintrags entspricht, als `<sha256>.pdf` in `dir`. Alles andere bleibt draußen.
    pub fn receive_fulltext_files(&self, path: &Path, dir: &Path) -> Result<FilesReceived> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &ROLES)?;
        let mut reader = BufReader::new(std::fs::File::open(path).map_err(io)?);
        let header = read_header(&mut reader)?;
        if header.review_id != self.id()? {
            return Err(invalid(tr!("Diese Datei gehört zu einem anderen Review.")));
        }
        let mine = header.keys.iter().find(|k| k.recipient == self.me.actor_id).ok_or_else(|| {
            forbidden(tr!(
                "Diese Datei ist nicht für dich bestimmt. Bitte die Leitung, eine Datei für dich zu erstellen."
            ))
        })?;
        let sealed = B64.decode(&mine.key).map_err(|_| broken())?;
        let content_key = SecretKey::from_bytes(self.me.box_secret()).unseal(&sealed).map_err(|_| broken())?;
        if content_key.len() != 32 {
            return Err(broken());
        }
        let cipher = XSalsa20Poly1305::new(Key::from_slice(&content_key));

        // Alle Prüfsummen, die je für einen Eintrag als beschafft galten; frühere Fassungen tragen
        // vielleicht noch Markierungen.
        let mut known: BTreeSet<(Uuid, String)> = BTreeSet::new();
        for event in self.store.events_of_types(&["FullTextStatusSet"])? {
            let record = event.payload_str("record_id").and_then(|s| Uuid::parse_str(s).ok());
            if let (Some(record), Some("retrieved"), Some(sha)) =
                (record, event.payload_str("status"), event.payload_str("sha256"))
            {
                known.insert((record, sha.to_string()));
            }
        }
        std::fs::create_dir_all(dir).map_err(io)?;
        let dir = dir.canonicalize().map_err(io)?;
        let (mut n_new, mut n_known, mut rejected) = (0, 0, Vec::new());
        for index in 0..header.count {
            let mut length = [0u8; 8];
            reader.read_exact(&mut length).map_err(|_| broken())?;
            let length = u64::from_be_bytes(length);
            if !(24 + 16..=MAX_FILE + MAX_HEADER).contains(&length) {
                return Err(broken());
            }
            let mut buffer = vec![0u8; length as usize];
            reader.read_exact(&mut buffer).map_err(|_| broken())?;
            let (nonce, sealed) = buffer.split_at(24);
            let plain = cipher.decrypt(Nonce::from_slice(nonce), sealed).map_err(|_| broken())?;
            let split = plain.iter().position(|b| *b == b'\n').ok_or_else(broken)?;
            let meta: EntryMeta = serde_json::from_slice(&plain[..split]).map_err(|_| broken())?;
            if meta.file_id != header.file_id || meta.index != index || !is_sha(&meta.sha256) {
                return Err(broken());
            }
            let data = &plain[split + 1..];
            let title = || self.store.record(&meta.record_id).ok().flatten().map(|r| r.title).unwrap_or_default();
            let reason = if sha256_hex(data) != meta.sha256 || data.len() as u64 != meta.size {
                Some(tr!("Die Datei passt nicht zu ihrer Prüfsumme."))
            } else if !known.contains(&(meta.record_id, meta.sha256.clone())) {
                Some(tr!("Im Log steht zu diesem Eintrag keine Datei mit dieser Prüfsumme. Lies zuerst das neueste Paket der Leitung ein und dann diese Datei noch einmal."))
            } else {
                None
            };
            if let Some(reason) = reason {
                rejected.push(FileRejected { record_id: meta.record_id, title: title(), reason });
                continue;
            }
            let target = dir.join(format!("{}.pdf", meta.sha256));
            if target.is_file() && crate::fulltext::hash_file(&target).is_ok_and(|(sum, _)| sum == meta.sha256) {
                n_known += 1;
                continue;
            }
            let part = dir.join(format!(".{}.part", meta.sha256));
            std::fs::write(&part, data).map_err(io)?;
            std::fs::rename(&part, &target).map_err(io)?;
            n_new += 1;
        }
        self.store.set_meta(RECEIVED_KEY, &dir.to_string_lossy())?;
        Ok(FilesReceived { review_id: header.review_id, n_files: header.count as usize, n_new, n_known, rejected })
    }
}
