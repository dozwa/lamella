use crate::tr;

/// Fehler mit deutschem Text für die Oberfläche. Die Varianten entsprechen den früheren HTTP-Status:
/// `Invalid` 400, `Forbidden` 403, `NotFound` 404, `Conflict` 409.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Forbidden(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    /// Datei beschädigt, verändert oder Signatur ungültig.
    #[error("{0}")]
    Integrity(String),
    // Der Vorsatz erscheint in der Sprache, die bei der Anzeige gilt.
    #[error("{}", db_text(.0))]
    Db(#[from] rusqlite::Error),
    #[error("{}", tr!("Ungültiges JSON: {}", .0))]
    Json(#[from] serde_json::Error),
    #[error("{}", tr!("Dateifehler: {}", .0))]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Text eines Datenbankfehlers. Ein voller Datenträger oder ein Schreibfehler sagt, was geschehen ist:
/// Die Transaktion ist zurückgerollt, es wurde nichts halb gespeichert.
fn db_text(error: &rusqlite::Error) -> String {
    use rusqlite::ErrorCode::{DiskFull, SystemIoFailure};
    match error.sqlite_error_code() {
        Some(DiskFull) => tr!("Kein Platz mehr auf dem Datenträger. Es wurde nichts gespeichert; deine Eingaben bleiben auf der Seite. Schaffe Platz und versuche es erneut."),
        Some(SystemIoFailure) => tr!("Schreibfehler auf dem Datenträger (oft ist er voll). Es wurde nichts gespeichert; deine Eingaben bleiben auf der Seite. Prüfe den freien Platz und versuche es erneut."),
        _ => tr!("Datenbankfehler: {}", error),
    }
}

pub(crate) fn invalid(message: impl Into<String>) -> Error {
    Error::Invalid(message.into())
}

pub(crate) fn forbidden(message: impl Into<String>) -> Error {
    Error::Forbidden(message.into())
}

pub(crate) fn not_found(message: impl Into<String>) -> Error {
    Error::NotFound(message.into())
}

pub(crate) fn conflict(message: impl Into<String>) -> Error {
    Error::Conflict(message.into())
}

pub(crate) fn integrity(message: impl Into<String>) -> Error {
    Error::Integrity(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_disk_says_what_happened() {
        let full = rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL), None);
        assert!(Error::from(full).to_string().starts_with("Kein Platz mehr auf dem Datenträger."));
        let io = rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_IOERR), None);
        assert!(Error::from(io).to_string().starts_with("Schreibfehler auf dem Datenträger"));
    }
}
