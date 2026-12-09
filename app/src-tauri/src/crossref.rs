//! Lesender Abgleich von DOIs mit Crossref (`https://api.crossref.org`), für die Prüfung auf Rückzüge.
//!
//! Crossref führt zu einem Werk im Feld `updated-by`, was es ändert: Rückzug, Korrektur, Expression of
//! Concern und anderes, auch aus den Daten von Retraction Watch. Abgefragt werden mehrere DOIs auf einmal;
//! an Crossref gehen dabei nur die DOIs. Es braucht kein Konto, geschrieben wird nichts. Welche DOIs gefragt
//! sind und was aus den Antworten wird, bestimmt der Kern (`ort_core::retractions`).

use std::time::Duration;

use ort_core::retractions::{DoiAnswer, Update};
use ort_core::tr;
use serde_json::Value;

const API: &str = "https://api.crossref.org/works";
/// So viele DOIs gehen in eine Anfrage; die Adresse bliebe sonst zu lang.
const BATCH: usize = 40;
/// So oft wartet die App, wenn Crossref um Geduld bittet.
const RETRIES: usize = 4;

/// Kodiert eine DOI für die Adresse: alles außer Buchstaben, Ziffern und `-._~`.
fn encode(doi: &str) -> String {
    let mut out = String::new();
    for byte in doi.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn get(url: &str) -> Result<Option<Value>, String> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(60)).redirects(0).build();
    let unreadable = |e: &dyn std::fmt::Display| tr!("Antwort von Crossref nicht lesbar: {}", e);
    for attempt in 0..=RETRIES {
        match agent.get(url).set("User-Agent", "open-review-tool").call() {
            Ok(response) => {
                let text = response.into_string().map_err(|e| unreadable(&e))?;
                return serde_json::from_str(&text).map(Some).map_err(|e| unreadable(&e));
            }
            Err(ureq::Error::Status(404, _)) => return Ok(None),
            Err(ureq::Error::Status(429 | 503, _)) if attempt < RETRIES => {
                std::thread::sleep(Duration::from_secs(2 << attempt));
            }
            Err(ureq::Error::Status(code, _)) => return Err(tr!("Crossref meldet einen Fehler ({}).", code)),
            Err(ureq::Error::Transport(e)) => return Err(tr!("Crossref antwortet nicht: {}", e)),
        }
    }
    Err(tr!("Crossref meldet einen Fehler ({}).", 429))
}

/// Die Hinweise eines Werks aus `updated-by`.
fn updates(work: &Value) -> Vec<Update> {
    let list = work["updated-by"].as_array().map(Vec::as_slice).unwrap_or_default();
    list.iter()
        .map(|u| {
            let text = |key: &str| u[key].as_str().unwrap_or_default().to_string();
            let parts: Vec<i64> = u["updated"]["date-parts"][0]
                .as_array()
                .map(|p| p.iter().filter_map(Value::as_i64).collect())
                .unwrap_or_default();
            let date = match parts[..] {
                [y, m, d] => format!("{y:04}-{m:02}-{d:02}"),
                _ => String::new(),
            };
            Update { doi: text("DOI"), kind: text("type"), label: text("label"), source: text("source"), date }
        })
        .collect()
}

/// Antworten zu den gefragten DOIs aus den Werken, die Crossref kennt; was fehlt, ist dort nicht verzeichnet.
fn answers(asked: &[String], works: &[Value]) -> Vec<DoiAnswer> {
    asked
        .iter()
        .map(|doi| {
            let work = works.iter().find(|w| w["DOI"].as_str().is_some_and(|d| d.eq_ignore_ascii_case(doi)));
            DoiAnswer { doi: doi.clone(), found: work.is_some(), updates: work.map(updates).unwrap_or_default() }
        })
        .collect()
}

/// Fragt Crossref nach allen DOIs; bricht bei einem Fehler ganz ab, damit keine Prüfung halb gilt.
/// `stopped` wird vor jeder Abfrage gefragt: Wer anhält, bekommt nichts, auch nicht den Anfang.
pub fn check(dois: &[String], stopped: &dyn Fn() -> bool) -> Result<Vec<DoiAnswer>, String> {
    let halt = || if stopped() { Err(tr!("Die Prüfung wurde angehalten. Es wurde nichts vermerkt.")) } else { Ok(()) };
    // Ein Komma trennt in der Sammelabfrage die DOIs; die seltenen DOIs mit Komma gehen einzeln.
    let (single, batched): (Vec<String>, Vec<String>) = dois.iter().cloned().partition(|d| d.contains(','));
    let mut out = Vec::new();
    for group in batched.chunks(BATCH) {
        halt()?;
        let filter: Vec<String> = group.iter().map(|d| format!("doi:{}", encode(d))).collect();
        let url = format!("{API}?filter={}&select=DOI,updated-by&rows={}", filter.join(","), group.len());
        let page = get(&url)?.ok_or_else(|| tr!("Crossref meldet einen Fehler ({}).", 404))?;
        let works = page["message"]["items"].as_array().cloned().unwrap_or_default();
        out.extend(answers(group, &works));
    }
    for doi in single {
        halt()?;
        let works: Vec<Value> =
            get(&format!("{API}/{}", encode(&doi)))?.map(|w| w["message"].clone()).into_iter().collect();
        out.extend(answers(std::slice::from_ref(&doi), &works));
    }
    halt()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn answers_are_read_from_updated_by() {
        let works = vec![
            json!({"DOI": "10.1016/s0140-6736(97)11096-0", "updated-by": [
                {"DOI": "10.1016/s0140-6736(10)60175-4", "type": "retraction", "label": "Retraction",
                 "source": "retraction-watch", "updated": {"date-parts": [[2010, 2, 6]]}},
                {"DOI": "10.1016/s0140-6736(04)15715-2", "type": "correction", "label": "Correction",
                 "source": "retraction-watch", "updated": {"date-parts": [[2004]]}}
            ]}),
            json!({"DOI": "10.1136/bmj-2024-082068"}),
        ];
        let asked: Vec<String> =
            ["10.1016/S0140-6736(97)11096-0", "10.1136/bmj-2024-082068", "10.9999/fehlt"].map(String::from).into();
        let got = answers(&asked, &works);
        assert_eq!(
            got.iter().map(|a| (a.found, a.updates.len())).collect::<Vec<_>>(),
            [(true, 2), (true, 0), (false, 0)]
        );
        let first = &got[0].updates;
        assert_eq!((first[0].kind.as_str(), first[0].date.as_str()), ("retraction", "2010-02-06"));
        assert_eq!((first[1].kind.as_str(), first[1].date.as_str()), ("correction", ""), "ohne Tag kein Datum");
        assert_eq!(encode("10.1016/S0140-6736(97)11096-0"), "10.1016%2FS0140-6736%2897%2911096-0");
    }
}
