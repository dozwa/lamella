//! Zeitstempel nach RFC 3161 lesen und prüfen, ohne HTTP.
//!
//! Ein Zeitstempeldienst signiert einen Hash zusammen mit der Zeit. Die Antwort ist eine CMS-Nachricht
//! (`SignedData`) mit dem Inhalt `TSTInfo`. Dieses Modul baut die Anfrage ([`query`]), nimmt die Antwort
//! auseinander ([`token_of`]) und prüft den Zeitstempel ([`verify`]): Die Signatur passt zu einem der
//! mitgelieferten Zertifikate, sie deckt den Inhalt, und das Zertifikat galt zum genannten Zeitpunkt.
//!
//! Nicht geprüft wird, ob das Zertifikat zu einer vertrauenswürdigen Stelle führt: Die App bringt keine
//! Liste solcher Stellen mit. [`Token::signer`] nennt Inhaber, Aussteller und Fingerabdruck des
//! Zertifikats; wer mehr braucht, prüft die Datei mit `openssl ts -verify` gegen das Wurzelzertifikat des
//! Dienstes. Unterstützt sind RSA (PKCS #1 v1.5) und ECDSA (P-256, P-384) mit SHA-256, -384 und -512.

use der::{Decode, Encode};
use rsa::pkcs8::DecodePublicKey;
use serde::Serialize;
use sha2::{Digest, Sha256, Sha384, Sha512};
use x509_cert::Certificate;

use crate::error::{invalid, Result};
use crate::tr;

/// OIDs als DER-Inhalt (ohne Tag und Länge).
const OID_SHA256: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01];
const OID_SHA384: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x02];
const OID_SHA512: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x03];
const OID_SIGNED_DATA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x02];
const OID_TST_INFO: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x10, 0x01, 0x04];
const OID_MESSAGE_DIGEST: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x04];
const OID_CONTENT_TYPE: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x03];
const OID_SIGNING_CERT: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x10, 0x02, 0x0c];
const OID_SIGNING_CERT_V2: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x10, 0x02, 0x2f];
const OID_RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];
const OID_RSA_SHA256: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0b];
const OID_RSA_SHA384: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0c];
const OID_RSA_SHA512: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0d];
const OID_ECDSA_SHA256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02];
const OID_ECDSA_SHA384: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x03];
const OID_ECDSA_SHA512: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x04];
const OID_EC_KEY: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];
const OID_P256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];
const OID_P384: &[u8] = &[0x2b, 0x81, 0x04, 0x00, 0x22];

/// Größte Antwort eines Dienstes, die gelesen wird.
pub const MAX_TOKEN: usize = 64 * 1024;

fn broken() -> crate::error::Error {
    invalid(tr!("Der Zeitstempel ist nicht lesbar."))
}

/// Ein Element in DER: Tag, Inhalt und das ganze Element samt Kopf.
#[derive(Clone, Copy)]
struct Tlv<'a> {
    tag: u8,
    value: &'a [u8],
    whole: &'a [u8],
}

/// Liest das nächste Element und gibt den Rest zurück. Unbestimmte Längen (BER) gelten nicht.
fn tlv(input: &[u8]) -> Result<(Tlv<'_>, &[u8])> {
    let (&tag, &first) = (input.first().ok_or_else(broken)?, input.get(1).ok_or_else(broken)?);
    if tag & 0x1f == 0x1f {
        return Err(broken());
    }
    let (len, head) = match first {
        n if n < 0x80 => (n as usize, 2),
        0x80 => return Err(broken()),
        n => {
            let count = (n & 0x7f) as usize;
            let bytes = input.get(2..2 + count).filter(|_| count <= 4).ok_or_else(broken)?;
            (bytes.iter().fold(0usize, |acc, b| (acc << 8) | *b as usize), 2 + count)
        }
    };
    let end = head.checked_add(len).filter(|end| *end <= input.len()).ok_or_else(broken)?;
    Ok((Tlv { tag, value: &input[head..end], whole: &input[..end] }, &input[end..]))
}

/// Alle Elemente eines Inhalts hintereinander.
fn children(mut input: &[u8]) -> Result<Vec<Tlv<'_>>> {
    let mut out = Vec::new();
    while !input.is_empty() {
        let (item, rest) = tlv(input)?;
        out.push(item);
        input = rest;
    }
    Ok(out)
}

fn expect<'a>(items: &[Tlv<'a>], index: usize, tag: u8) -> Result<Tlv<'a>> {
    items.get(index).copied().filter(|item| item.tag == tag).ok_or_else(broken)
}

/// Die OID am Anfang einer `AlgorithmIdentifier`-Folge.
fn algorithm<'a>(item: &Tlv<'a>) -> Result<&'a [u8]> {
    Ok(expect(&children(item.value)?, 0, 0x06)?.value)
}

fn der_len(len: usize) -> Vec<u8> {
    match len {
        n if n < 0x80 => vec![n as u8],
        n if n < 0x100 => vec![0x81, n as u8],
        n => vec![0x82, (n >> 8) as u8, n as u8],
    }
}

fn wrap(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend(der_len(content.len()));
    out.extend_from_slice(content);
    out
}

/// Eine Zahl ohne führende Nullen als Hex, wie sie im Zeitstempel steht.
fn integer_hex(value: &[u8]) -> String {
    let start = value.iter().position(|b| *b != 0).unwrap_or(value.len().saturating_sub(1));
    hex::encode(&value[start.min(value.len())..])
}

/// Die Anfrage an den Dienst (`TimeStampReq`): SHA-256-Hash, Zufallszahl, Zertifikat erbeten.
pub fn query(sha256: &[u8; 32], nonce: &[u8; 8]) -> Vec<u8> {
    let algorithm = wrap(0x30, &[wrap(0x06, OID_SHA256), vec![0x05, 0x00]].concat());
    let imprint = wrap(0x30, &[algorithm, wrap(0x04, sha256)].concat());
    // Positiv und ohne überflüssige führende Null
    let mut number = nonce.to_vec();
    number[0] = (number[0] & 0x7f) | 0x40;
    wrap(0x30, &[vec![0x02, 0x01, 0x01], imprint, wrap(0x02, &number), vec![0x01, 0x01, 0xff]].concat())
}

/// Die Zufallszahl, wie [`query`] sie sendet und [`Token::nonce`] sie nennt.
pub fn nonce_hex(nonce: &[u8; 8]) -> String {
    let mut number = *nonce;
    number[0] = (number[0] & 0x7f) | 0x40;
    hex::encode(number)
}

/// Der Zeitstempel aus der Antwort des Dienstes (`TimeStampResp`); eine Ablehnung ist ein Fehler.
pub fn token_of(response: &[u8]) -> Result<Vec<u8>> {
    if response.len() > MAX_TOKEN {
        return Err(invalid(tr!("Die Antwort des Zeitstempeldienstes ist zu groß.")));
    }
    let unreadable = || invalid(tr!("Die Antwort ist kein Zeitstempel nach RFC 3161."));
    let (outer, _) = tlv(response).map_err(|_| unreadable())?;
    let parts = children(outer.value).map_err(|_| unreadable())?;
    let status = expect(&parts, 0, 0x30).and_then(|info| children(info.value)).map_err(|_| unreadable())?;
    let code = expect(&status, 0, 0x02).map_err(|_| unreadable())?.value;
    // 0 = erteilt, 1 = erteilt mit Änderungen
    if !matches!(code, [0] | [1]) {
        return Err(invalid(tr!("Der Zeitstempeldienst hat die Anfrage abgelehnt (Status {}).", integer_hex(code))));
    }
    Ok(expect(&parts, 1, 0x30).map_err(|_| unreadable())?.whole.to_vec())
}

/// Zertifikat, zu dem die Signatur eines Zeitstempels passt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Signer {
    pub subject: String,
    pub issuer: String,
    /// SHA-256 über das Zertifikat, hexadezimal.
    pub fingerprint: String,
    pub not_before: String,
    pub not_after: String,
}

/// Was ein geprüfter Zeitstempel belegt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Token {
    /// Zeitpunkt in UTC (`JJJJ-MM-TTThh:mm:ssZ`).
    pub time: String,
    /// Der gestempelte Hash, hexadezimal, und sein Verfahren (`sha256` …).
    pub imprint: String,
    pub hash: String,
    /// Seriennummer des Zeitstempels beim Dienst.
    pub serial: String,
    pub nonce: Option<String>,
    pub signer: Signer,
}

fn hash_name(oid: &[u8]) -> Option<&'static str> {
    match oid {
        OID_SHA256 => Some("sha256"),
        OID_SHA384 => Some("sha384"),
        OID_SHA512 => Some("sha512"),
        _ => None,
    }
}

fn digest(name: &str, data: &[u8]) -> Vec<u8> {
    match name {
        "sha1" => sha1::Sha1::digest(data).to_vec(),
        "sha384" => Sha384::digest(data).to_vec(),
        "sha512" => Sha512::digest(data).to_vec(),
        _ => Sha256::digest(data).to_vec(),
    }
}

/// `JJJJMMTThhmmss[.f]Z` → `JJJJ-MM-TTThh:mm:ssZ`.
fn iso_time(raw: &[u8]) -> Result<String> {
    let text = std::str::from_utf8(raw).map_err(|_| broken())?;
    let digits = text.get(..14).filter(|d| d.bytes().all(|b| b.is_ascii_digit())).ok_or_else(broken)?;
    let rest = &text[14..];
    let fraction_ok = rest.strip_suffix('Z').is_some_and(|f| {
        f.is_empty() || f.strip_prefix('.').is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
    });
    if !fraction_ok {
        return Err(broken());
    }
    let iso = format!(
        "{}-{}-{}T{}:{}:{}Z",
        &digits[..4],
        &digits[4..6],
        &digits[6..8],
        &digits[8..10],
        &digits[10..12],
        &digits[12..14]
    );
    seconds(&iso).map(|_| iso)
}

/// Sekunden seit 1970 zu einem Zeitpunkt in UTC (`JJJJ-MM-TTThh:mm:ssZ`).
pub(crate) fn seconds(iso: &str) -> Result<i64> {
    let bytes = iso.as_bytes();
    let shape = bytes.len() == 20
        && bytes.iter().enumerate().all(|(i, b)| match i {
            4 | 7 => *b == b'-',
            10 => *b == b'T',
            13 | 16 => *b == b':',
            19 => *b == b'Z',
            _ => b.is_ascii_digit(),
        });
    if !shape {
        return Err(broken());
    }
    let number = |range: std::ops::Range<usize>| iso[range].parse::<i64>().unwrap_or_default();
    let month = time::Month::try_from(number(5..7) as u8).map_err(|_| broken())?;
    let date = time::Date::from_calendar_date(number(0..4) as i32, month, number(8..10) as u8).map_err(|_| broken())?;
    let clock = time::Time::from_hms(number(11..13) as u8, number(14..16) as u8, number(17..19).min(59) as u8)
        .map_err(|_| broken())?;
    Ok(time::PrimitiveDateTime::new(date, clock).assume_utc().unix_timestamp())
}

fn iso_of(seconds: u64) -> String {
    let Ok(t) = time::OffsetDateTime::from_unix_timestamp(seconds as i64) else { return String::new() };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        t.year(),
        t.month() as u8,
        t.day(),
        t.hour(),
        t.minute(),
        t.second()
    )
}

/// Prüft die Signatur über `hashed` mit dem Schlüssel des Zertifikats.
fn signature_fits(certificate: &Certificate, hash: &str, hashed: &[u8], signature: &[u8]) -> bool {
    use p256::ecdsa::signature::hazmat::PrehashVerifier;
    let spki = &certificate.tbs_certificate.subject_public_key_info;
    let key_bytes = spki.subject_public_key.raw_bytes();
    let curve = spki.algorithm.parameters.as_ref().map(|p| p.value().to_vec()).unwrap_or_default();
    match spki.algorithm.oid.as_bytes() {
        OID_RSA => {
            let Some(key) = spki.to_der().ok().and_then(|der| rsa::RsaPublicKey::from_public_key_der(&der).ok()) else {
                return false;
            };
            let scheme = match hash {
                "sha384" => rsa::Pkcs1v15Sign::new::<Sha384>(),
                "sha512" => rsa::Pkcs1v15Sign::new::<Sha512>(),
                _ => rsa::Pkcs1v15Sign::new::<Sha256>(),
            };
            key.verify(scheme, hashed, signature).is_ok()
        }
        OID_EC_KEY if curve == OID_P256 => p256::ecdsa::VerifyingKey::from_sec1_bytes(key_bytes)
            .ok()
            .zip(p256::ecdsa::Signature::from_der(signature).ok())
            .is_some_and(|(key, sig)| key.verify_prehash(hashed, &sig).is_ok()),
        OID_EC_KEY if curve == OID_P384 => p384::ecdsa::VerifyingKey::from_sec1_bytes(key_bytes)
            .ok()
            .zip(p384::ecdsa::Signature::from_der(signature).ok())
            .is_some_and(|(key, sig)| key.verify_prehash(hashed, &sig).is_ok()),
        _ => false,
    }
}

/// Prüft einen Zeitstempel (`TimeStampToken`) und gibt zurück, was er belegt.
pub fn verify(token: &[u8]) -> Result<Token> {
    if token.len() > MAX_TOKEN {
        return Err(broken());
    }
    let (outer, rest) = tlv(token)?;
    let content_info = children(outer.value)?;
    if !rest.is_empty() || outer.tag != 0x30 || expect(&content_info, 0, 0x06)?.value != OID_SIGNED_DATA {
        return Err(broken());
    }
    let signed = children(expect(&children(expect(&content_info, 1, 0xa0)?.value)?, 0, 0x30)?.value)?;
    // version, digestAlgorithms, encapContentInfo, [0] certificates, [1] crls, signerInfos
    let encap = children(expect(&signed, 2, 0x30)?.value)?;
    if expect(&encap, 0, 0x06)?.value != OID_TST_INFO {
        return Err(invalid(tr!("Die Datei ist kein Zeitstempel nach RFC 3161.")));
    }
    let content = expect(&children(expect(&encap, 1, 0xa0)?.value)?, 0, 0x04)?.value;
    let certificates: Vec<(Certificate, &[u8])> = match signed.iter().find(|item| item.tag == 0xa0) {
        Some(set) => children(set.value)?
            .iter()
            .filter(|item| item.tag == 0x30)
            .filter_map(|item| Certificate::from_der(item.whole).ok().map(|c| (c, item.whole)))
            .collect(),
        None => Vec::new(),
    };
    if certificates.is_empty() {
        return Err(invalid(tr!("Der Zeitstempel enthält kein Zertifikat des Dienstes.")));
    }
    let signers = children(signed.last().filter(|item| item.tag == 0x31).ok_or_else(broken)?.value)?;
    let [signer] = signers[..] else { return Err(broken()) };
    // version, sid, digestAlgorithm, [0] signedAttrs, signatureAlgorithm, signature, [1] unsignedAttrs
    let info = children(signer.value)?;
    let unsupported = || invalid(tr!("Der Zeitstempel nutzt ein Signaturverfahren, das die App nicht prüfen kann."));
    let digest_name = hash_name(algorithm(&expect(&info, 2, 0x30)?)?).ok_or_else(unsupported)?;
    let attributes = expect(&info, 3, 0xa0)?;
    let hash = match algorithm(&expect(&info, 4, 0x30)?)? {
        OID_RSA => digest_name,
        OID_RSA_SHA256 | OID_ECDSA_SHA256 => "sha256",
        OID_RSA_SHA384 | OID_ECDSA_SHA384 => "sha384",
        OID_RSA_SHA512 | OID_ECDSA_SHA512 => "sha512",
        _ => return Err(unsupported()),
    };
    let signature = expect(&info, 5, 0x04)?.value;

    // Die signierten Attribute nennen den Hash des Inhalts und seine Art.
    let mut content_digest = None;
    let mut content_type = None;
    // Hash des Zertifikats, mit dem signiert wurde: (Verfahren, Hash)
    let mut bound: Vec<(&str, &[u8])> = Vec::new();
    for attribute in children(attributes.value)? {
        let parts = children(attribute.value)?;
        let value = children(expect(&parts, 1, 0x31)?.value)?;
        let oid = expect(&parts, 0, 0x06)?.value;
        match oid {
            OID_MESSAGE_DIGEST => content_digest = Some(expect(&value, 0, 0x04)?.value),
            OID_CONTENT_TYPE => content_type = Some(expect(&value, 0, 0x06)?.value),
            OID_SIGNING_CERT | OID_SIGNING_CERT_V2 => {
                // SigningCertificate: Folge von ESSCertID, die erste nennt das Zertifikat der Signatur.
                let list = children(expect(&children(expect(&value, 0, 0x30)?.value)?, 0, 0x30)?.value)?;
                let id = children(expect(&list, 0, 0x30)?.value)?;
                let (name, at) = match (oid == OID_SIGNING_CERT, id.first().map(|item| item.tag)) {
                    (true, _) => ("sha1", 0),
                    (false, Some(0x30)) => (hash_name(algorithm(&id[0])?).ok_or_else(unsupported)?, 1),
                    (false, _) => ("sha256", 0),
                };
                bound.push((name, expect(&id, at, 0x04)?.value));
            }
            _ => {}
        }
    }
    let wrong = || invalid(tr!("Die Signatur des Zeitstempels stimmt nicht."));
    if content_digest != Some(digest(digest_name, content).as_slice()) || content_type != Some(OID_TST_INFO) {
        return Err(wrong());
    }
    // Signiert sind die Attribute als SET, nicht mit dem Tag [0], unter dem sie in der Nachricht stehen.
    let mut signed_bytes = attributes.whole.to_vec();
    signed_bytes[0] = 0x31;
    let hashed = digest(hash, &signed_bytes);
    // Das Zertifikat muss in den signierten Attributen genannt sein (RFC 3161, 2.4.2): Sonst ließe sich ein
    // anderes mit demselben Schlüssel unterschieben.
    let named = |raw: &[u8]| !bound.is_empty() && bound.iter().all(|(name, hash)| digest(name, raw) == *hash);
    let (certificate, raw) = certificates
        .iter()
        .find(|(c, raw)| named(raw) && signature_fits(c, hash, &hashed, signature))
        .ok_or_else(wrong)?;

    // TSTInfo: version, policy, messageImprint, serialNumber, genTime, accuracy?, ordering?, nonce?, …
    let (tst, _) = tlv(content)?;
    let fields = children(tst.value)?;
    let imprint = children(expect(&fields, 2, 0x30)?.value)?;
    let imprint_hash = hash_name(algorithm(&expect(&imprint, 0, 0x30)?)?).ok_or_else(unsupported)?;
    let time = iso_time(expect(&fields, 4, 0x18)?.value)?;
    let nonce = fields[5..].iter().find(|item| item.tag == 0x02).map(|item| integer_hex(item.value));

    let validity = &certificate.tbs_certificate.validity;
    let (from, until) =
        (validity.not_before.to_unix_duration().as_secs(), validity.not_after.to_unix_duration().as_secs());
    let at = seconds(&time)?;
    if at < from as i64 || at > until as i64 {
        return Err(invalid(tr!("Das Zertifikat des Zeitstempeldienstes galt zum genannten Zeitpunkt nicht.")));
    }
    Ok(Token {
        time,
        imprint: hex::encode(expect(&imprint, 1, 0x04)?.value),
        hash: imprint_hash.to_string(),
        serial: integer_hex(expect(&fields, 3, 0x02)?.value),
        nonce,
        signer: Signer {
            subject: certificate.tbs_certificate.subject.to_string(),
            issuer: certificate.tbs_certificate.issuer.to_string(),
            fingerprint: hex::encode(Sha256::digest(raw)),
            not_before: iso_of(from),
            not_after: iso_of(until),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIGEST: &str = "7a63e72f2dba091de258a6e3c8cd121c8cb6b8e8afe7525426ce9ae84182c759";
    const TOKENS: [(&str, &[u8]); 5] = [
        ("digicert", include_bytes!("../tests/fixtures/timestamps/digicert.tst")),
        ("sectigo", include_bytes!("../tests/fixtures/timestamps/sectigo.tst")),
        ("dfn", include_bytes!("../tests/fixtures/timestamps/dfn.tst")),
        ("microsoft", include_bytes!("../tests/fixtures/timestamps/microsoft.tst")),
        ("belgium", include_bytes!("../tests/fixtures/timestamps/belgium.tst")),
    ];

    /// Echte Zeitstempel von fünf Diensten: RSA und ECDSA, SHA-256 und SHA-384, mit und ohne Sekundenbruchteil.
    #[test]
    fn real_tokens_verify() {
        for (name, token) in TOKENS {
            let read = verify(token).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!((read.imprint.as_str(), read.hash.as_str()), (DIGEST, "sha256"), "{name}");
            assert!(read.time.starts_with("2026-12-09T20:05:3") && read.time.ends_with('Z'), "{name}: {}", read.time);
            assert!(!read.signer.subject.is_empty() && read.signer.fingerprint.len() == 64, "{name}");
            assert!(read.signer.not_before < read.time && read.time < read.signer.not_after, "{name}");
        }
    }

    #[test]
    fn every_changed_byte_is_noticed() {
        let (_, token) = TOKENS[2];
        let reference = verify(token).unwrap();
        // Jedes 41. Byte umgedreht: Entweder scheitert die Prüfung, oder der Befund ist derselbe (unsignierte Teile).
        for at in (0..token.len()).step_by(41) {
            let mut changed = token.to_vec();
            changed[at] ^= 0x01;
            if let Ok(read) = verify(&changed) {
                assert_eq!(read, reference, "Byte {at}");
            }
        }
        // Ein anderer Hash oder eine andere Zeit im Inhalt bricht die Signatur.
        let place = token.windows(32).position(|w| w == hex::decode(DIGEST).unwrap()).unwrap();
        let mut forged = token.to_vec();
        forged[place] ^= 0xff;
        assert!(verify(&forged).is_err());
        assert!(verify(&token[..token.len() - 1]).is_err());
        assert!(verify(b"kein Zeitstempel").is_err());
    }

    #[test]
    fn query_and_response_are_read() {
        let hash: [u8; 32] = hex::decode(DIGEST).unwrap().try_into().unwrap();
        let ours = query(&hash, &[0xff; 8]);
        // Wie OpenSSL sie baut, bis auf die Zufallszahl
        let theirs: &[u8] = include_bytes!("../tests/fixtures/timestamps/query.tsq");
        assert_eq!(ours[2..50], theirs[2..50]);
        assert_eq!(&ours[ours.len() - 3..], &[0x01, 0x01, 0xff]);
        assert_eq!(nonce_hex(&[0xff; 8]), "7fffffffffffffff");
        assert_eq!(nonce_hex(&[0x00; 8]), "4000000000000000");

        let response: &[u8] = include_bytes!("../tests/fixtures/timestamps/dfn.tsr");
        assert_eq!(token_of(response).unwrap(), TOKENS[2].1);
        // Status 2 = abgelehnt
        let refused = [0x30, 0x05, 0x30, 0x03, 0x02, 0x01, 0x02];
        assert!(token_of(&refused).unwrap_err().to_string().contains("abgelehnt"));
        assert!(token_of(b"<html>").is_err());
    }
}
