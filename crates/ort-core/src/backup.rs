//! Sicherung der eigenen Identität.
//!
//! Der private Schlüssel liegt nur auf dem eigenen Rechner. Geht der verloren, kann die Person in keinem
//! Review mehr unter ihrer ID weiterschreiben. Die Sicherungsdatei (`.ortkey`) enthält ID, Name und den
//! privaten Schlüssel, verschlüsselt mit einem selbst gewählten Passwort: Aus dem Passwort wird mit Argon2id
//! ein Schlüssel abgeleitet, der Inhalt ist mit XSalsa20-Poly1305 verschlüsselt. Ohne das Passwort ist die
//! Datei wertlos, und es lässt sich nicht zurücksetzen.
//!
//! Gedacht ist sie zum Sichern und zum Umzug auf einen anderen Rechner. Gearbeitet wird immer nur auf einem
//! Rechner zur Zeit: Zwei Rechner, die unter derselben Identität im selben Review schreiben, erzeugen zwei
//! Ketten mit denselben Nummern, und das Einlesen weist eine davon ab.
//!
//! Die Review-Dateien gehören nicht dazu. Sie kommen über ein Paket der Leitung oder den gemeinsamen Ordner.

use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use crypto_secretbox::aead::{Aead, KeyInit};
use crypto_secretbox::{Key, Nonce, XSalsa20Poly1305};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{integrity, invalid, Result};
use crate::event::Identity;
use crate::tr;

pub const BACKUP_FORMAT: &str = "ort-identity-backup";
pub const BACKUP_VERSION: u32 = 1;
/// Dateiendung der Sicherung.
pub const BACKUP_EXTENSION: &str = "ortkey";
/// Kürzer darf ein Passwort nicht sein.
pub const MIN_PASSWORD: usize = 10;

/// Aufwand der Schlüsselableitung: Speicher in KiB, Durchläufe, Stränge. Steht in der Datei, damit spätere
/// Versionen ihn erhöhen können.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cost {
    pub memory_kib: u32,
    pub passes: u32,
    pub lanes: u32,
}

/// 64 MiB und drei Durchläufe: auf einem Laptop etwa eine Sekunde, für massenhaftes Raten teuer.
pub const COST: Cost = Cost { memory_kib: 64 * 1024, passes: 3, lanes: 1 };
/// Mehr rechnet die App für eine fremde Datei nicht.
const MAX_COST: Cost = Cost { memory_kib: 1024 * 1024, passes: 16, lanes: 8 };

#[derive(Serialize, Deserialize)]
struct BackupFile {
    format: String,
    version: u32,
    actor_id: Uuid,
    name: String,
    public_key: String,
    kdf: String,
    cost: Cost,
    salt: String,
    nonce: String,
    /// Der private Schlüssel, verschlüsselt.
    #[serde(rename = "box")]
    sealed: String,
}

/// Wem die Sicherung gehört; lesbar ohne Passwort.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BackupInfo {
    pub actor_id: Uuid,
    pub name: String,
    pub public_key: String,
}

fn check_password(password: &str) -> Result<()> {
    match password.chars().count() >= MIN_PASSWORD {
        true => Ok(()),
        false => Err(invalid(tr!("Das Passwort braucht mindestens {} Zeichen.", MIN_PASSWORD))),
    }
}

fn cipher(password: &str, salt: &[u8], cost: Cost) -> Result<XSalsa20Poly1305> {
    let failed = |e: argon2::Error| invalid(tr!("Die Schlüsselableitung ist fehlgeschlagen: {}", e));
    let params = Params::new(cost.memory_kib, cost.passes, cost.lanes, Some(32)).map_err(failed)?;
    let mut key = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut key)
        .map_err(failed)?;
    Ok(XSalsa20Poly1305::new(Key::from_slice(&key)))
}

/// Salz der Schlüsselableitung: das zufällige Salz der Datei zusammen mit ihrem lesbaren Teil. Wer dort ID
/// oder Schlüssel austauscht, leitet einen anderen Schlüssel ab, und die Datei öffnet sich nicht.
fn bound(salt: &[u8], actor_id: &Uuid, public_key: &str) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(salt);
    hash.update(format!("{BACKUP_FORMAT}:{BACKUP_VERSION}:{actor_id}:{public_key}"));
    hash.finalize().to_vec()
}

/// Sicherung der Identität, verschlüsselt mit `password`.
pub fn backup(me: &Identity, password: &str) -> Result<String> {
    backup_with(me, password, COST)
}

pub(crate) fn backup_with(me: &Identity, password: &str, cost: Cost) -> Result<String> {
    check_password(password)?;
    let (mut salt, mut nonce) = ([0u8; 16], [0u8; 24]);
    let no_random = |e: getrandom::Error| invalid(tr!("Kein Zufall verfügbar: {}", e));
    getrandom::getrandom(&mut salt).map_err(no_random)?;
    getrandom::getrandom(&mut nonce).map_err(no_random)?;
    let public_key = me.public_key();
    let sealed = cipher(password, &bound(&salt, &me.actor_id, &public_key), cost)?
        .encrypt(Nonce::from_slice(&nonce), me.secret_bytes().as_slice())
        .map_err(|_| invalid(tr!("Die Datei ließ sich nicht verschlüsseln.")))?;
    Ok(serde_json::to_string_pretty(&BackupFile {
        format: BACKUP_FORMAT.into(),
        version: BACKUP_VERSION,
        actor_id: me.actor_id,
        name: me.name.clone(),
        public_key,
        kdf: "argon2id".into(),
        cost,
        salt: B64.encode(salt),
        nonce: B64.encode(nonce),
        sealed: B64.encode(sealed),
    })?)
}

fn read(text: &str) -> Result<BackupFile> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|_| invalid(tr!("Das ist keine Sicherung einer Identität.")))?;
    if value.get("format").and_then(|f| f.as_str()) != Some(BACKUP_FORMAT) {
        return Err(invalid(tr!("Das ist keine Sicherung einer Identität.")));
    }
    if value.get("version").and_then(|v| v.as_u64()).unwrap_or(0) > BACKUP_VERSION as u64 {
        return Err(invalid(tr!("Diese Datei stammt aus einer neueren Version der App.")));
    }
    let file: BackupFile =
        serde_json::from_value(value).map_err(|e| integrity(tr!("Die Datei ist beschädigt: {}", e)))?;
    let cost = file.cost;
    let fits = file.kdf == "argon2id"
        && cost.memory_kib <= MAX_COST.memory_kib
        && cost.passes <= MAX_COST.passes
        && cost.lanes <= MAX_COST.lanes;
    match fits {
        true => Ok(file),
        false => Err(invalid(tr!("Diese Sicherung nutzt ein Verfahren, das die App nicht kennt."))),
    }
}

/// Wem die Sicherung gehört, ohne sie zu öffnen.
pub fn backup_info(text: &str) -> Result<BackupInfo> {
    let file = read(text)?;
    Ok(BackupInfo { actor_id: file.actor_id, name: file.name, public_key: file.public_key })
}

/// Öffnet eine Sicherung. Ein falsches Passwort und eine veränderte Datei lassen sich nicht unterscheiden.
pub fn restore(text: &str, password: &str) -> Result<Identity> {
    let file = read(text)?;
    let broken = || integrity(tr!("Die Datei ist beschädigt: {}", "Base64"));
    let (salt, nonce, sealed) = (
        B64.decode(&file.salt).map_err(|_| broken())?,
        B64.decode(&file.nonce).map_err(|_| broken())?,
        B64.decode(&file.sealed).map_err(|_| broken())?,
    );
    if nonce.len() != 24 {
        return Err(broken());
    }
    let secret = cipher(password, &bound(&salt, &file.actor_id, &file.public_key), file.cost)?
        .decrypt(Nonce::from_slice(&nonce), sealed.as_slice())
        .map_err(|_| invalid(tr!("Das Passwort stimmt nicht, oder die Datei wurde verändert.")))?;
    let identity = Identity::from_secret(file.actor_id, &file.name, &secret)?;
    match identity.public_key() == file.public_key {
        true => Ok(identity),
        false => Err(integrity(tr!("Der Schlüssel in der Sicherung passt nicht zu ihren Angaben."))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;

    const LIGHT: Cost = Cost { memory_kib: 64, passes: 1, lanes: 1 };

    #[test]
    fn backup_opens_only_with_the_password() {
        let me = Identity::generate("Anna Berger").unwrap();
        let text = backup_with(&me, "korrekt pferd batterie", LIGHT).unwrap();
        // Lesbar sind ID, Name und öffentlicher Schlüssel, nie der private
        assert_eq!(backup_info(&text).unwrap().name, "Anna Berger");
        assert!(!text.contains(&B64.encode(me.secret_bytes())));

        let back = restore(&text, "korrekt pferd batterie").unwrap();
        assert_eq!(
            (back.actor_id, back.public_key(), back.secret_bytes()),
            (me.actor_id, me.public_key(), me.secret_bytes())
        );
        assert_eq!(back.name, "Anna Berger");

        assert!(matches!(restore(&text, "korrekt pferd batterie!").unwrap_err(), Error::Invalid(_)));
        assert!(backup_with(&me, "zu kurz", LIGHT).is_err(), "kurzes Passwort");
        // Zwei Sicherungen derselben Identität sind verschieden (Salz und Nonce)
        assert_ne!(text, backup_with(&me, "korrekt pferd batterie", LIGHT).unwrap());
    }

    #[test]
    fn changed_backup_is_rejected() {
        let me = Identity::generate("Anna").unwrap();
        let text = backup_with(&me, "korrekt pferd batterie", LIGHT).unwrap();
        // Wer ID oder Schlüssel im lesbaren Teil austauscht, bekommt die Datei nicht mehr auf
        let other = Identity::generate("Mallory").unwrap();
        let swapped = text.replace(&me.actor_id.to_string(), &other.actor_id.to_string());
        assert!(restore(&swapped, "korrekt pferd batterie").is_err());
        let swapped = text.replace(&me.public_key(), &other.public_key());
        assert!(restore(&swapped, "korrekt pferd batterie").is_err());
        assert!(restore(&text[..text.len() / 2], "korrekt pferd batterie").is_err());
        // Keine Sicherung, eine neuere Version, ein absurder Aufwand
        assert!(backup_info("{\"format\": \"ort-identity\"}").is_err());
        assert!(backup_info(&text.replace("\"version\": 1", "\"version\": 2")).is_err());
        let heavy = text.replace("\"memory_kib\": 64", "\"memory_kib\": 4000000000");
        assert!(matches!(restore(&heavy, "korrekt pferd batterie").unwrap_err(), Error::Invalid(_)));
    }

    #[test]
    fn default_cost_works() {
        let me = Identity::generate("Anna").unwrap();
        let text = backup(&me, "korrekt pferd batterie").unwrap();
        assert!(text.contains("\"memory_kib\": 65536"));
        assert_eq!(restore(&text, "korrekt pferd batterie").unwrap().public_key(), me.public_key());
    }
}
