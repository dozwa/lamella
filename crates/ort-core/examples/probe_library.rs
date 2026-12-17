//! Nur lokal: liest eine Bibliothek und zeigt, was daraus wird.
fn main() {
    let path = std::path::PathBuf::from(std::env::args().nth(1).expect("Pfad"));
    let unpack = std::env::args().nth(2).map(std::path::PathBuf::from);
    let read = ort_core::library::read(&path, unpack.as_deref()).expect("lesbar");
    println!("{:?}\nBasen: {:?}", read.preview(), read.bases);
    for item in read.items.iter().take(3) {
        println!("{}\nDateien: {:?}", serde_json::to_string_pretty(item).unwrap(), item.files);
    }
}
