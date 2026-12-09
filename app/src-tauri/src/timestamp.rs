//! Anfrage an einen Zeitstempeldienst nach RFC 3161.
//!
//! Der Kern baut die Anfrage und prüft die Antwort (`ort_core::timestamp`, `ort_core::tsp`); hier wird nur
//! gesendet. An den Dienst geht ein Hash über den Stand des Logs, sonst nichts. Die Adresse trägt die
//! Leitung in den Einstellungen ein; die App bringt keinen Dienst mit.

use std::io::Read;
use std::time::Duration;

use ort_core::tr;
use ort_core::tsp::MAX_TOKEN;

/// Sendet die Anfrage und gibt die Antwort (`TimeStampResp`) zurück.
pub fn ask(url: &str, query: &[u8]) -> Result<Vec<u8>, String> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).redirects(3).build();
    let request = agent
        .post(url.trim())
        .set("User-Agent", "open-review-tool")
        .set("Content-Type", "application/timestamp-query")
        .set("Accept", "application/timestamp-reply");
    match request.send_bytes(query) {
        Ok(response) => {
            let mut bytes = Vec::new();
            let read = response.into_reader().take(MAX_TOKEN as u64 + 1).read_to_end(&mut bytes);
            read.map(|_| bytes).map_err(|e| tr!("Antwort des Zeitstempeldienstes nicht lesbar: {}", e))
        }
        Err(ureq::Error::Status(code, _)) => Err(tr!("Der Zeitstempeldienst meldet einen Fehler ({}).", code)),
        Err(ureq::Error::Transport(e)) => Err(tr!("Der Zeitstempeldienst antwortet nicht: {}", e)),
    }
}
