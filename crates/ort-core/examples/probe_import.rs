//! Nur lokal: liest eine Datei und zeigt, was der Import daraus macht.
fn main() {
    let path = std::env::args().nth(1).expect("Pfad");
    let text = std::fs::read_to_string(&path).expect("lesbar");
    let format = ort_core::import::detect_format(&path, &text).expect("Format");
    let items = ort_core::import::parse(format, &text).expect("Einträge");
    let with = |f: fn(&ort_core::import::Item) -> bool| items.iter().filter(|i| f(i)).count();
    println!("{format}: {} Einträge, Titel {}, Autoren {}, Jahr {}, Zeitschrift {}, Abstract {}, DOI {}, PMID {}, Dateien {}",
        items.len(), with(|i| !i.title.is_empty()), with(|i| !i.authors.is_empty()), with(|i| i.year.is_some()),
        with(|i| !i.journal.is_empty()), with(|i| !i.abstract_text.is_empty()), with(|i| !i.doi.is_empty()),
        with(|i| !i.pmid.is_empty()), with(|i| !i.files.is_empty()));
    for item in items.iter().take(2) {
        println!("{}", serde_json::to_string_pretty(item).unwrap());
    }
    let dir = std::path::Path::new(&path).parent();
    println!("Basen: {:?}", ort_core::import::file_bases(format, &text, dir));
}
