//! Beispieldaten in einem eigenen Datenordner, zum Ausprobieren ohne die eigene Identität: legt eine
//! Identität an und dazu alle Beispiel-Reviews, die auch die App anbietet (`ort_core::demo`).
//!
//!     cargo run -p ort-core --example demo_data -- /tmp/ort-demo "Dein Name" [de|en]
//!     cd app && ORT_DATA_DIR=/tmp/ort-demo ORT_KEY_STORE=file npm run tauri dev

use std::path::PathBuf;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use ort_core::{demo, Identity};

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().expect("Aufruf: demo_data <Datenverzeichnis> [Name] [de|en]"));
    let name = args.next().unwrap_or_else(|| "Leitung".into());
    let lang = args.next().unwrap_or_else(|| "de".into());
    if dir.join("identity.json").exists() {
        panic!("{} enthält schon eine Identität; bitte ein leeres Verzeichnis angeben.", dir.display());
    }
    // Die Identität liegt wie mit ORT_KEY_STORE=file als Datei im Datenordner.
    let me = Identity::generate(&name).unwrap();
    std::fs::create_dir_all(dir.join("reviews")).unwrap();
    std::fs::write(dir.join("identity.json"), serde_json::to_string_pretty(&me.public()).unwrap()).unwrap();
    std::fs::write(dir.join("identity.key"), B64.encode(me.secret_bytes())).unwrap();

    for example in demo::list(&lang) {
        let started = std::time::Instant::now();
        demo::create(&dir.join("reviews"), &dir.join("beispiele"), &me, example.key, &lang).unwrap();
        println!("{} ({:.1} s)", example.title, started.elapsed().as_secs_f32());
    }
    println!("Beispieldaten in {} angelegt (Identität: {name}).", dir.display());
    println!("Start: cd app && ORT_DATA_DIR={} ORT_KEY_STORE=file npm run tauri dev", dir.display());
}
