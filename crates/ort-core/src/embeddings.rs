//! Bedeutungsvektoren (Embeddings) für die Relevanzsortierung `semantic`, ohne HTTP. Die App holt sie über
//! den eingestellten KI-Zugang und legt sie hier ab; der Kern liest sie beim Sortieren. Sie liegen nur auf
//! diesem Rechner, in einer eigenen Datei im Datenordner (`embeddings.sqlite`), nie im Log, in einem Paket
//! oder in der Review-Datei: Gleitkommazahlen gehören nicht ins Log, und jede Person sortiert ohnehin nur
//! für sich.
//!
//! Schlüssel ist das Modell und die SHA-256 des Texts (Titel und Abstract mit einem Leerzeichen verbunden,
//! wie für die TF-IDF). Derselbe Text in mehreren Reviews wird so nur einmal berechnet.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use rusqlite::{params, Connection};
use serde_json::Value;

use crate::error::{invalid, Result};
use crate::event::sha256_hex;
use crate::tr;

/// Wie viele Texte die App in einer Anfrage schickt.
pub const BATCH: usize = 32;

fn slot() -> &'static Mutex<Option<PathBuf>> {
    static PATH: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
    PATH.get_or_init(|| Mutex::new(None))
}

/// Legt fest, wo die Vektoren liegen; die App ruft das einmal beim Start. Ohne Ablage gibt es keine
/// Vektoren, und `semantic` sortiert wie `classic`.
pub fn set_store(path: PathBuf) {
    *slot().lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
}

fn store_path() -> Option<PathBuf> {
    slot().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Schlüssel eines Texts.
pub fn key(text: &str) -> String {
    sha256_hex(text.as_bytes())
}

fn open(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS vector (
            model TEXT NOT NULL,
            text_sha256 TEXT NOT NULL,
            data BLOB NOT NULL,
            PRIMARY KEY (model, text_sha256)
        ) WITHOUT ROWID;",
    )?;
    Ok(conn)
}

/// Die vorhandenen Vektoren zu den Schlüsseln; was fehlt, fehlt in der Antwort.
pub fn get(model: &str, keys: &[String]) -> Result<HashMap<String, Vec<f32>>> {
    let Some(path) = store_path() else { return Ok(HashMap::new()) };
    if !path.exists() {
        return Ok(HashMap::new());
    }
    let conn = open(&path)?;
    let mut stmt = conn.prepare_cached("SELECT data FROM vector WHERE model = ?1 AND text_sha256 = ?2")?;
    let mut out = HashMap::new();
    for k in keys {
        if out.contains_key(k) {
            continue;
        }
        let blob: Option<Vec<u8>> = stmt.query_row(params![model, k], |r| r.get(0)).ok();
        if let Some(blob) = blob {
            out.insert(k.clone(), blob.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect());
        }
    }
    Ok(out)
}

/// Legt Vektoren ab (Schlüssel, Vektor); vorhandene werden ersetzt.
pub fn put(model: &str, items: &[(String, Vec<f32>)]) -> Result<()> {
    let Some(path) = store_path() else { return Err(invalid(tr!("Für Bedeutungsvektoren fehlt die Ablage."))) };
    let mut conn = open(&path)?;
    let tx = conn.transaction()?;
    {
        let mut stmt =
            tx.prepare_cached("INSERT OR REPLACE INTO vector (model, text_sha256, data) VALUES (?1, ?2, ?3)")?;
        for (k, v) in items {
            let blob: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
            stmt.execute(params![model, k, blob])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Der Körper einer Anfrage nach dem Muster von OpenAI (`/embeddings`), den auch Ollama, LM Studio und
/// andere verstehen.
pub fn request(model: &str, texts: &[String]) -> Value {
    serde_json::json!({"model": model, "input": texts})
}

/// Liest die Vektoren aus der Antwort: `data[].embedding` nach `index` (OpenAI) oder `embeddings`
/// (Ollama `/api/embed`). Es müssen genau `n` gleich lange Vektoren sein.
pub fn parse(response: &str, n: usize) -> Result<Vec<Vec<f32>>> {
    let value: Value = serde_json::from_str(response)
        .map_err(|_| invalid(tr!("Die Antwort mit den Bedeutungsvektoren ist kein JSON.")))?;
    let numbers = |v: &Value| -> Option<Vec<f32>> {
        v.as_array()?.iter().map(|x| x.as_f64().map(|f| f as f32)).collect::<Option<Vec<f32>>>()
    };
    let vectors: Option<Vec<Vec<f32>>> = if let Some(data) = value.get("data").and_then(Value::as_array) {
        let mut items: Vec<(i64, Vec<f32>)> = Vec::new();
        for (i, item) in data.iter().enumerate() {
            let index = item.get("index").and_then(Value::as_i64).unwrap_or(i as i64);
            match item.get("embedding").and_then(numbers) {
                Some(v) => items.push((index, v)),
                None => return Err(invalid(tr!("In der Antwort fehlt ein Bedeutungsvektor."))),
            }
        }
        items.sort_by_key(|(i, _)| *i);
        Some(items.into_iter().map(|(_, v)| v).collect())
    } else {
        value.get("embeddings").and_then(Value::as_array).and_then(|a| a.iter().map(numbers).collect())
    };
    let Some(vectors) = vectors else {
        return Err(invalid(tr!("In der Antwort stehen keine Bedeutungsvektoren.")));
    };
    let dims = vectors.first().map_or(0, Vec::len);
    if vectors.len() != n || dims == 0 || vectors.iter().any(|v| v.len() != dims) {
        return Err(invalid(tr!("Die Antwort enthält {} Bedeutungsvektoren statt {}.", vectors.len(), n)));
    }
    Ok(vectors)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_openai_and_ollama_answers() {
        let openai = r#"{"data":[{"index":1,"embedding":[0,1]},{"index":0,"embedding":[1,0.5]}]}"#;
        assert_eq!(parse(openai, 2).unwrap(), vec![vec![1.0, 0.5], vec![0.0, 1.0]]);
        let ollama = r#"{"model":"m","embeddings":[[1,2,3]]}"#;
        assert_eq!(parse(ollama, 1).unwrap(), vec![vec![1.0, 2.0, 3.0]]);
        assert!(parse(ollama, 2).is_err());
        assert!(parse(r#"{"embeddings":[[1,2],[1]]}"#, 2).is_err());
        assert!(parse("kein json", 1).is_err());
    }
}
