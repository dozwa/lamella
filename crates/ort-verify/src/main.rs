//! Prüfwerkzeug: prüft ein Reproduktionspaket oder eine Review-Datei ohne die App und ändert nichts.
//!
//! Die Prüfung selbst und alle Texte stehen im Kern ([`ort_core::publication`]); hier werden nur die
//! Argumente gelesen und das Ergebnis ausgegeben. Rückgabe: 0 in Ordnung, 1 Prüfung nicht bestanden,
//! 2 Aufruf oder Datei unbrauchbar.

use std::path::PathBuf;
use std::process::ExitCode;

use ort_core::{i18n, publication};

struct Args {
    path: PathBuf,
    json: bool,
    owner_key: Option<String>,
    member_keys: Vec<String>,
}

fn parse(args: &[String]) -> Option<Args> {
    let (mut path, mut json, mut owner_key, mut member_keys) = (None, false, None, Vec::new());
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--json" => json = true,
            "--owner-key" => owner_key = Some(rest.next()?.clone()),
            "--member-key" => member_keys.push(rest.next()?.clone()),
            "--lang" => {
                if !i18n::set_default(rest.next()?) {
                    return None;
                }
            }
            other if other.starts_with("--") || path.is_some() => return None,
            other => path = Some(PathBuf::from(other)),
        }
    }
    Some(Args { path: path?, json, owner_key, member_keys })
}

fn main() -> ExitCode {
    // Ohne Angabe die Sprache des Systems, sonst Englisch.
    let system = std::env::var("LC_ALL").or_else(|_| std::env::var("LANG")).unwrap_or_default();
    i18n::set_default(if system.starts_with("de") { "de" } else { "en" });
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Für den Release-Workflow: die Zahlen, an denen sich zeigt, ob ältere Versionen noch lesen, was diese schreibt.
    if args == ["--compatibility"] {
        println!("{}", ort_core::exchange::compatibility());
        return ExitCode::SUCCESS;
    }
    let Some(args) = parse(&args) else {
        eprint!("{}", publication::usage());
        return ExitCode::from(2);
    };
    // Schlüssel als Fingerabdruck oder als Identitätsdatei.
    let keys = |given: &[String]| given.iter().map(|k| publication::key_argument(k)).collect::<Result<Vec<_>, _>>();
    let read = publication::read(&args.path).and_then(|source| {
        let owner = keys(args.owner_key.as_slice())?.pop();
        Ok((source, owner, keys(&args.member_keys)?))
    });
    let (source, owner, members) = match read {
        Ok(read) => read,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let result = publication::verify_source(&source, owner.as_deref(), &members);
    if args.json {
        println!("{}", serde_json::to_string_pretty(&result).expect("Ergebnis ist JSON"));
    } else {
        print!("{}", publication::verification_text(&result, args.owner_key.is_some()));
    }
    ExitCode::from(if result.ok { 0 } else { 1 })
}
