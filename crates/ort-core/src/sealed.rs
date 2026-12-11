//! Ein Paket oder eine Rückmeldung, verschlüsselt für genau eine Person.
//!
//! Pakete sind signiert, aber lesbar. In einem Ordner, den das ganze Team sieht, wäre die Verblindung
//! damit aufgehoben: Auch eine Rückmeldung enthält die eigenen Stimmen einer verblindeten Stufe. Eine
//! versiegelte Datei (`.ortx`) kann nur die Person öffnen, für die sie bestimmt ist.
//!
//! Verfahren: „Sealed Box“ wie in libsodium (X25519 mit einem Einmalschlüssel des Absenders,
//! XSalsa20-Poly1305), aus der Bibliothek `crypto_box`. Der Schlüssel der Empfängerin wird aus ihrem
//! Signaturschlüssel (Ed25519) abgeleitet, den das Log ohnehin kennt; eine neue Identitätsdatei
//! braucht es nicht. Wer die Datei geschrieben hat, belegt nicht die Verschlüsselung, sondern wie immer
//! die Signatur jedes Ereignisses beim Einlesen.
//!
//! Der Umschlag nennt nur Review, Art und die pseudonymen IDs von Absender und Empfängerin, keinen Namen.

use std::io::{Read, Write};
use std::path::Path;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use crypto_box::{PublicKey, SecretKey};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{forbidden, integrity, invalid, Error, Result};
use crate::event::{box_public_key, Identity};
use crate::exchange::{Bundle, BundleKind};
use crate::tr;

pub const SEALED_FORMAT: &str = "ort-sealed";
pub const SEALED_VERSION: u32 = 1;
/// Dateiendung einer versiegelten Datei.
pub const SEALED_EXTENSION: &str = "ortx";
/// Mehr entpackt die App aus einer Datei nicht.
const MAX_PLAIN: u64 = 2 << 30;

/// Der lesbare Teil einer versiegelten Datei.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Envelope {
    pub format: String,
    pub version: u32,
    pub review_id: Uuid,
    pub kind: BundleKind,
    pub sender: Uuid,
    pub recipient: Uuid,
    /// Das gepackte und verschlüsselte Paket, Base64.
    #[serde(rename = "box")]
    pub sealed: String,
}

/// Versiegelt ein Paket oder eine Rückmeldung für eine Person; `recipient_key` ist ihr öffentlicher
/// Schlüssel aus dem Log.
pub fn seal(bundle: &Bundle, recipient: &Uuid, recipient_key: &str) -> Result<String> {
    if bundle.kind == BundleKind::Publication {
        return Err(invalid(tr!("Ein Reproduktionspaket wird nicht versiegelt.")));
    }
    if bundle.recipient.is_some_and(|r| r != *recipient) {
        return Err(invalid(tr!("Dieses Paket ist für eine andere Person bestimmt.")));
    }
    let mut packed = GzEncoder::new(Vec::new(), Compression::default());
    packed.write_all(bundle.to_json()?.as_bytes())?;
    let packed = packed.finish()?;
    let key = PublicKey::from_bytes(box_public_key(recipient_key)?);
    let sealed = key
        .seal(&mut rand::rngs::OsRng, &packed)
        .map_err(|_| invalid(tr!("Die Datei ließ sich nicht verschlüsseln.")))?;
    Ok(serde_json::to_string(&Envelope {
        format: SEALED_FORMAT.into(),
        version: SEALED_VERSION,
        review_id: bundle.review_id,
        kind: bundle.kind,
        sender: bundle.created_by,
        recipient: *recipient,
        sealed: B64.encode(sealed),
    })?)
}

/// Ist das eine versiegelte Datei? Entscheidet nur über den Weg beim Einlesen.
pub fn is_sealed(text: &str) -> bool {
    text.trim_start().starts_with(&format!("{{\"format\":\"{SEALED_FORMAT}\""))
}

/// Liest den Umschlag, ohne zu öffnen.
pub fn envelope(text: &str) -> Result<Envelope> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|_| invalid(tr!("Die Datei ist unvollständig oder keine versiegelte Datei.")))?;
    if value.get("format").and_then(|f| f.as_str()) != Some(SEALED_FORMAT) {
        return Err(invalid(tr!("Die Datei ist keine versiegelte Datei von Lamella.")));
    }
    if value.get("version").and_then(|v| v.as_u64()).unwrap_or(0) > SEALED_VERSION as u64 {
        return Err(invalid(tr!("Diese Datei stammt aus einer neueren Version der App.")));
    }
    serde_json::from_value(value).map_err(|e| integrity(tr!("Die Datei ist beschädigt: {}", e)))
}

/// Öffnet eine versiegelte Datei mit dem eigenen Schlüssel. Eine abgeschnittene oder veränderte Datei
/// fällt hier sicher auf, ebenso ein Inhalt, der nicht zum Umschlag passt.
pub fn unseal(text: &str, me: &Identity) -> Result<Bundle> {
    let envelope = envelope(text)?;
    if envelope.recipient != me.actor_id {
        return Err(forbidden(tr!("Diese Datei ist für eine andere Person bestimmt.")));
    }
    let broken = || integrity(tr!("Die Datei ist unvollständig oder verändert und lässt sich nicht öffnen."));
    let sealed = B64.decode(&envelope.sealed).map_err(|_| broken())?;
    let packed = SecretKey::from_bytes(me.box_secret()).unseal(&sealed).map_err(|_| broken())?;
    let mut json = String::new();
    GzDecoder::new(packed.as_slice()).take(MAX_PLAIN).read_to_string(&mut json).map_err(|_| broken())?;
    let bundle = Bundle::from_json(&json)?;
    let fits = bundle.review_id == envelope.review_id
        && bundle.kind == envelope.kind
        && bundle.created_by == envelope.sender
        && bundle.recipient.is_none_or(|r| r == envelope.recipient);
    match fits {
        true => Ok(bundle),
        false => Err(integrity(tr!("Der Inhalt der Datei passt nicht zu ihrem Umschlag."))),
    }
}

/// Liest ein Paket oder eine Rückmeldung aus einer Datei, versiegelt oder nicht.
pub fn read_file(path: &Path, me: &Identity) -> Result<Bundle> {
    read_file_named(path, me, &|_, _| None)
}

/// Wie `read_file`; ist die Datei für jemand anderen, nennt die Meldung die Person (`name_of` mit Review und
/// Person, soweit dieser Rechner sie kennt) und den Namen, den die eigene Datei im gemeinsamen Ordner trägt.
pub fn read_file_named(path: &Path, me: &Identity, name_of: &dyn Fn(&Uuid, &Uuid) -> Option<String>) -> Result<Bundle> {
    let text = std::fs::read_to_string(path).map_err(Error::Io)?;
    if !is_sealed(&text) {
        return Bundle::from_json(&text);
    }
    let outer = envelope(&text)?;
    if outer.recipient != me.actor_id {
        let own = crate::shared::FileName {
            review_id: outer.review_id,
            sender: outer.sender,
            recipient: me.actor_id,
            kind: outer.kind,
        };
        let recipient = name_of(&outer.review_id, &outer.recipient)
            .unwrap_or_else(|| tr!("eine andere Person (Kennung {})", &outer.recipient.to_string()[..8]));
        return Err(forbidden(tr!(
            "Diese Datei ist für {} bestimmt, nicht für dich. Deine Datei trägt im gemeinsamen Ordner den Namen „{}“. Fehlt sie, hat die Leitung dich noch nicht aufgenommen oder noch nicht abgeglichen.",
            recipient,
            own.text()
        )));
    }
    unseal(&text, me)
}
