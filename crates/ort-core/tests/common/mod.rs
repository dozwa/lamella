#![allow(dead_code)]

use ort_core::exchange::{create_from_package, export_package, export_return, merge, Bundle, MergeReport};
use ort_core::service::OpenStage;
use ort_core::{Identity, Review};
use tempfile::TempDir;

pub const RIS: &str = "TY  - JOUR
AU  - Miller, Anna
AU  - Chen, Li
TI  - Deep learning for headache classification
AB  - We evaluate neural networks on clinical vignettes.
PY  - 2021
JO  - Journal of Tests
DO  - 10.1000/abc123
ER  -

TY  - JOUR
AU  - Novak, Petra
TI  - Rule-based triage of migraine patients in primary care
AB  - A prospective cohort study.
PY  - 2019
JO  - Primary Care Research
ER  -

TY  - JOUR
AU  - Okafor, Chidi
TI  - Knowledge graphs in neurology: a scoping review
PY  - 2022
JO  - Neuro Informatics
DO  - 10.1000/kg2022
ER  -

TY  - JOUR
AU  - Miller, A.
TI  - Deep Learning for Headache Classification.
PY  - 2021
DO  - https://doi.org/10.1000/ABC123
ER  -
";

pub const BIBTEX: &str = "@article{novak2019,
  title = {Rule-based triage of {Migraine} patients in primary care},
  author = {Novak, Petra and Svoboda, Jan},
  year = {2019},
  journal = {Primary Care Research}
}
@article{lee2020,
  title = {Large language models for symptom extraction},
  author = {Lee, Min},
  year = {2020},
  doi = {10.1000/llm2020}
}
";

/// Drei Einträge ohne DOI, die der exakte Abgleich nicht erkennt: zwei sind dieselben Artikel wie in
/// [`RIS`] und [`BIBTEX`], der dritte hat nur einen ähnlichen Titel.
pub const SECOND_SOURCE: &str = "TY  - JOUR
AU  - Miller, Anna
TI  - Deep learning for headache classification
PY  - 2021
ER  -

TY  - JOUR
AU  - Okafor, C.
TI  - Knowledge graphs in neurology - a scoping review
PY  - 2022
ER  -

TY  - JOUR
AU  - Lee, Min
TI  - Large language models for symptoms extraction
PY  - 2021
ER  -
";

/// Kriterien in der Form mit Kürzeln: ein Einschluss- und zwei Ausschlusskriterien.
pub fn criteria(change_note: &str) -> serde_json::Value {
    serde_json::json!({
        "items": [
            {"code": "I1", "kind": "include", "text": "Erwachsene mit Kopfschmerz", "note": "auch Migräne"},
            {"code": "E1", "kind": "exclude", "text": "Falsche Population"},
            {"code": "E2", "kind": "exclude", "text": "Keine Primärstudie"},
        ],
        "guidance": "Im Zweifel einschließen.",
        "include_keywords": "headache, migraine",
        "exclude_keywords": ["review"],
        "change_note": change_note,
    })
}

/// Eine Suche in einer Datenbank; mit `search_id` in `extra` eine neue Version davon.
pub fn search(source: &str, extra: serde_json::Value) -> serde_json::Value {
    let mut data = serde_json::json!({
        "source": source, "platform": "Ovid", "origin": "database",
        "query": "(headache OR migraine) AND adult", "searched_on": "2026-11-19",
        "limits": "ab 2015, Englisch und Deutsch",
    });
    for (key, value) in extra.as_object().into_iter().flatten() {
        data[key] = value.clone();
    }
    data
}

pub fn person(name: &str) -> Identity {
    Identity::generate(name).unwrap()
}

/// Ein Ereignis, wie es jemand an der App vorbei schreibt: frei gewählte Zeit, Stelle in der Kette und Person,
/// gültig gehasht und mit `key` signiert.
#[allow(clippy::too_many_arguments, dead_code)]
pub fn forged(
    key: &Identity,
    actor: uuid::Uuid,
    review: uuid::Uuid,
    stage: Option<uuid::Uuid>,
    (seq, prev): (i64, Option<String>),
    event_type: &str,
    at: &str,
    payload: serde_json::Value,
) -> ort_core::Event {
    use base64::Engine;
    use ed25519_dalek::Signer;
    let mut e = ort_core::Event {
        event_id: uuid::Uuid::new_v4(),
        review_id: review,
        actor_id: actor,
        stream: stage.map_or("main".to_string(), |s| format!("stage:{s}")),
        seq,
        event_type: event_type.into(),
        schema_version: 1,
        occurred_at: at.into(),
        stage_instance_id: stage,
        payload,
        prev_hash: prev,
        hash: String::new(),
        signature: String::new(),
    };
    e.hash = e.compute_hash().unwrap();
    let signature = ed25519_dalek::SigningKey::from_bytes(&key.secret_bytes()).sign(&hex::decode(&e.hash).unwrap());
    e.signature = base64::engine::general_purpose::STANDARD.encode(signature.to_bytes());
    e
}

/// Über JSON schicken, wie beim echten Austausch.
pub fn wire(bundle: &Bundle) -> Bundle {
    Bundle::from_json(&bundle.to_json().unwrap()).unwrap()
}

/// Owner, zwei Reviewer und eine Person mit Leserecht, jede mit eigener Datei.
pub struct Team {
    pub dir: TempDir,
    pub owner: Review,
    pub r1: Review,
    pub r2: Review,
    pub viewer: Review,
}

impl Team {
    /// Wie die frühere Fixture: 4 RIS-Einträge (1 DOI-Dublette), 2 BibTeX-Einträge (1 Titel-Dublette).
    pub fn new() -> Team {
        Team::with_template(None)
    }

    /// Dasselbe Team mit einer mitgelieferten Vorlage; ohne Angabe wie ein Review von früher.
    pub fn with_template(template: Option<&str>) -> Team {
        let dir = TempDir::new().unwrap();
        let owner =
            Review::create_with(&dir.path().join("owner.sqlite"), person("owner"), "Testreview", template).unwrap();
        let (r1, r2, viewer) = (person("r1"), person("r2"), person("viewer"));
        owner.set_member(&r1.public(), "reviewer").unwrap();
        owner.set_member(&r2.public(), "reviewer").unwrap();
        owner.set_member(&viewer.public(), "viewer").unwrap();
        let b = owner.import_file("suche.ris", RIS, "Test").unwrap();
        assert_eq!((b.status.as_str(), b.n_records, b.n_duplicates), ("done", 4, 1), "{}", b.error);
        let b = owner.import_file("suche.bib", BIBTEX, "Test").unwrap();
        assert_eq!((b.status.as_str(), b.n_records, b.n_duplicates), ("done", 2, 1), "{}", b.error);
        let join = |id: Identity, file: &str| {
            let pkg = wire(&export_package(&owner, &id.actor_id).unwrap());
            create_from_package(&dir.path().join(file), id, &pkg).unwrap().0
        };
        let r1 = join(r1, "r1.sqlite");
        let r2 = join(r2, "r2.sqlite");
        let viewer = join(viewer, "viewer.sqlite");
        Team { dir, owner, r1, r2, viewer }
    }

    pub fn open_stage(&self, extra: impl FnOnce(&mut OpenStage)) -> ort_core::service::StageView {
        let mut params = OpenStage { name: "Titel/Abstract".into(), ..OpenStage::default() };
        extra(&mut params);
        self.owner.open_stage(&params).unwrap()
    }
}

/// Owner schickt einer Person ein frisches Paket.
pub fn send_package(owner: &Review, to: &Review) -> MergeReport {
    let pkg = wire(&export_package(owner, &to.me().actor_id).unwrap());
    merge(to, &pkg).unwrap()
}

/// Eine Person schickt ihre Rückmeldung an den Owner.
pub fn send_return(from: &Review, owner: &Review) -> MergeReport {
    merge(owner, &wire(&export_return(from).unwrap())).unwrap()
}

/// Legt für jeden Eintrag, der einen Volltext braucht und noch keinen hat, eine Datei in einen Ordner
/// und ordnet sie zu. Der Dateiname ist der Titel; so würde ihn auch der Abgleich finden.
pub fn retrieve_fulltexts(t: &Team) -> std::path::PathBuf {
    let folder = t.dir.path().join("volltexte");
    std::fs::create_dir_all(&folder).unwrap();
    t.owner.set_fulltext_folder(Some(&folder)).unwrap();
    let open: Vec<_> =
        t.owner.fulltext_overview().unwrap().rows.into_iter().filter(|r| r.needed && r.fulltext.is_none()).collect();
    let list: Vec<ort_core::fulltext::Assign> = open
        .iter()
        .map(|row| {
            let name = format!("{}.pdf", row.title.replace(['/', ':', '?'], " "));
            std::fs::write(folder.join(&name), format!("%PDF-1.4 {}", row.record_id)).unwrap();
            ort_core::fulltext::Assign { record_id: row.record_id, path: name }
        })
        .collect();
    if !list.is_empty() {
        t.owner.assign_fulltexts(&list).unwrap();
    }
    folder
}

/// Prüfung auf Rückzüge, als hätte Crossref zu jeder DOI geantwortet; `updates` nennt Hinweise je DOI.
pub fn check_retractions(owner: &Review, scope: &str, updates: &[(&str, ort_core::retractions::Update)]) {
    use ort_core::retractions::DoiAnswer;
    let request = owner.retraction_request(scope).unwrap();
    let answers: Vec<DoiAnswer> = request
        .dois
        .iter()
        .map(|doi| DoiAnswer {
            doi: doi.clone(),
            found: true,
            updates: updates.iter().filter(|(d, _)| d == doi).map(|(_, u)| u.clone()).collect(),
        })
        .collect();
    owner.record_retraction_check(scope, &answers).unwrap();
}

/// Ein Zeitstempeldienst für Tests: beantwortet eine Anfrage nach RFC 3161 mit einem Zeitstempel, den ein
/// fester Schlüssel (P-256) signiert. Das Zertifikat ist selbst ausgestellt.
pub mod tsa {
    use p256::ecdsa::signature::Signer;
    use p256::ecdsa::{Signature, SigningKey};
    use sha2::{Digest, Sha256};

    const SHA256: &[u8] = &[0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01];
    const ECDSA_SHA256: &[u8] = &[0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02];
    const TST_INFO: &[u8] = &[0x06, 0x0b, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x10, 0x01, 0x04];
    const SIGNED_DATA: &[u8] = &[0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x02];

    fn wrap(tag: u8, parts: &[&[u8]]) -> Vec<u8> {
        let content = parts.concat();
        let mut out = vec![tag];
        match content.len() {
            n if n < 0x80 => out.push(n as u8),
            n if n < 0x100 => out.extend([0x81, n as u8]),
            n => out.extend([0x82, (n >> 8) as u8, n as u8]),
        }
        out.extend(content);
        out
    }

    fn key() -> SigningKey {
        SigningKey::from_slice(&[7u8; 32]).unwrap()
    }

    fn sign(data: &[u8]) -> Vec<u8> {
        let signature: Signature = key().sign(data);
        signature.to_der().as_bytes().to_vec()
    }

    fn name() -> Vec<u8> {
        let common_name = wrap(0x30, &[&[0x06, 0x03, 0x55, 0x04, 0x03], &wrap(0x0c, &[b"Test-TSA"])]);
        wrap(0x30, &[&wrap(0x31, &[&common_name])])
    }

    /// Das Zertifikat des Dienstes, gültig von 2020 bis 2049.
    pub fn certificate() -> Vec<u8> {
        let algorithm = wrap(0x30, &[ECDSA_SHA256]);
        let point = key().verifying_key().to_encoded_point(false);
        let key_algorithm = wrap(
            0x30,
            &[
                &[0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01],
                &[0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07],
            ],
        );
        let spki = wrap(0x30, &[&key_algorithm, &wrap(0x03, &[&[0], point.as_bytes()])]);
        let validity = wrap(0x30, &[&wrap(0x17, &[b"200101000000Z"]), &wrap(0x17, &[b"491231235959Z"])]);
        let tbs = wrap(
            0x30,
            &[&[0xa0, 0x03, 0x02, 0x01, 0x02], &[0x02, 0x01, 0x01], &algorithm, &name(), &validity, &name(), &spki],
        );
        let signature = sign(&tbs);
        wrap(0x30, &[&tbs, &algorithm, &wrap(0x03, &[&[0], &signature])])
    }

    /// Antwort (`TimeStampResp`) auf eine Anfrage, mit der Zeit `time` (`JJJJ-MM-TTThh:mm:ssZ`).
    pub fn respond(query: &[u8], time: &str) -> Vec<u8> {
        // Anfrage: SEQUENCE { INTEGER 1, MessageImprint, INTEGER Zufallszahl, BOOLEAN }
        let imprint = &query[5..5 + 2 + query[6] as usize];
        let rest = &query[5 + imprint.len()..];
        let nonce = &rest[..2 + rest[1] as usize];
        let digits: String = time.chars().filter(char::is_ascii_digit).collect();
        let info = wrap(
            0x30,
            &[
                &[0x02, 0x01, 0x01],
                &[0x06, 0x03, 0x2a, 0x03, 0x04],
                imprint,
                &[0x02, 0x02, 0x10, 0x01],
                &wrap(0x18, &[format!("{digits}Z").as_bytes()]),
                nonce,
            ],
        );
        let certificate = certificate();
        let attribute = |oid: &[u8], value: &[u8]| wrap(0x30, &[oid, &wrap(0x31, &[value])]);
        let certificate_id =
            wrap(0x30, &[&wrap(0x30, &[&wrap(0x30, &[&wrap(0x04, &[&Sha256::digest(&certificate)])])])]);
        let attributes = [
            attribute(&[0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x03], TST_INFO),
            attribute(
                &[0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x04],
                &wrap(0x04, &[&Sha256::digest(&info)]),
            ),
            attribute(&[0x06, 0x0b, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x10, 0x02, 0x2f], &certificate_id),
        ]
        .concat();
        let signature = sign(&wrap(0x31, &[&attributes]));
        let hash = wrap(0x30, &[SHA256]);
        let signer = wrap(
            0x30,
            &[
                &[0x02, 0x01, 0x01],
                &wrap(0x30, &[&name(), &[0x02, 0x01, 0x01]]),
                &hash,
                &wrap(0xa0, &[&attributes]),
                &wrap(0x30, &[ECDSA_SHA256]),
                &wrap(0x04, &[&signature]),
            ],
        );
        let content = wrap(0x30, &[TST_INFO, &wrap(0xa0, &[&wrap(0x04, &[&info])])]);
        let signed = wrap(
            0x30,
            &[
                &[0x02, 0x01, 0x03],
                &wrap(0x31, &[&hash]),
                &content,
                &wrap(0xa0, &[&certificate]),
                &wrap(0x31, &[&signer]),
            ],
        );
        let token = wrap(0x30, &[SIGNED_DATA, &wrap(0xa0, &[&signed])]);
        wrap(0x30, &[&[0x30, 0x03, 0x02, 0x01, 0x00], &token])
    }
}

/// Stempelt den jetzigen Stand der Leitung beim Testdienst.
pub fn stamp(owner: &Review, time: &str) -> ort_core::timestamp::Examined {
    let request = owner.timestamp_request().unwrap();
    owner.record_timestamp(&request, "https://tsa.example/tsr", &tsa::respond(&request.query, time)).unwrap()
}

// ---------------------------------------------------------------- Bibliotheken anderer Programme

/// Ein Eintrag für eine nachgebaute Bibliothek: Titel, DOI, Jahr und die angehängten Dateien.
pub struct LibraryEntry {
    pub title: String,
    pub doi: String,
    pub year: Option<i64>,
    pub files: Vec<String>,
}

/// Baut eine EndNote-Bibliothek nach: `<name>.enl` (SQLite mit den Tabellen, wie EndNote ab X9.3 sie anlegt,
/// samt einer Sortierfolge, die nur EndNote kennt) und `<name>.Data/PDF/<Ordner>/<Datei>`. Ein echtes
/// EndNote stand nicht zur Verfügung; der Aufbau folgt offenen Lesern (WispStudy, endnote-cli, NeoRead).
pub fn endnote_library(dir: &std::path::Path, name: &str, table: &str, entries: &[LibraryEntry]) -> std::path::PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(format!("{name}.enl"));
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.create_collation("ENCI_Base", |a, b| a.cmp(b)).unwrap();
    conn.execute_batch(&format!(
        "CREATE TABLE {table} (id INTEGER PRIMARY KEY, trash_state INTEGER NOT NULL DEFAULT 0, reference_type INTEGER,
            author TEXT COLLATE ENCI_Base, year TEXT, title TEXT COLLATE ENCI_Base, secondary_title TEXT, volume TEXT,
            number TEXT, pages TEXT, keywords TEXT, abstract TEXT, url TEXT, electronic_resource_number TEXT,
            accession_number TEXT, name_of_database TEXT);
         CREATE INDEX {table}_title ON {table}(title);
         CREATE TABLE file_res (refs_id INTEGER, file_path TEXT, file_type INTEGER, file_pos INTEGER);"
    ))
    .unwrap();
    for (i, entry) in entries.iter().enumerate() {
        let id = i as i64 + 1;
        conn.execute(
            &format!("INSERT INTO {table} (id, reference_type, author, year, title, secondary_title, volume, pages, keywords, abstract, electronic_resource_number, accession_number, name_of_database) VALUES (?1, 17, 'Meyer, Anna\rSchulz, Bernd', ?2, ?3, 'Rural Health', '12', '33-40', 'Telemedicine\rRural', 'Kurzfassung.', ?4, '31248886', 'PubMed')"),
            rusqlite::params![id, entry.year.map(|y| y.to_string()), entry.title, entry.doi],
        )
        .unwrap();
        for (pos, file) in entry.files.iter().enumerate() {
            let target = dir.join(format!("{name}.Data/PDF")).join(file);
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(&target, format!("%PDF-1.4 EndNote {name} {file}")).unwrap();
            conn.execute("INSERT INTO file_res VALUES (?1, ?2, 1, ?3)", rusqlite::params![id, file, pos as i64])
                .unwrap();
        }
    }
    // Ein Eintrag im Papierkorb von EndNote.
    conn.execute(&format!("INSERT INTO {table} (id, trash_state, title) VALUES (999, 1, 'Im Papierkorb')"), [])
        .unwrap();
    path
}

/// Baut ein lokales Citavi-Projekt nach: `<name>.ctv6` (SQLite, Kennungen als 16 Bytes, Anhänge als JSON in
/// `Location.Address`) und `Citavi Attachments/<Datei>`. Tabellen und Spalten wie in der Beispieldatei des
/// R-Pakets CitaviR (Citavi 6.0.3).
pub fn citavi_project(dir: &std::path::Path, name: &str, entries: &[LibraryEntry]) -> std::path::PathBuf {
    std::fs::create_dir_all(dir.join("Citavi Attachments")).unwrap();
    let path = dir.join(format!("{name}.ctv6"));
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(
        "PRAGMA encoding = 'UTF-16le';
         CREATE TABLE Reference (ID GUID PRIMARY KEY, ReferenceType TEXT, Title TEXT, Subtitle TEXT, Year TEXT, Abstract TEXT,
            DOI TEXT, PubMedID TEXT, PeriodicalID GUID, Volume TEXT, Number TEXT, PageRange TEXT, OnlineAddress TEXT, BibTeXKey TEXT, ISBN TEXT);
         CREATE TABLE Person (ID GUID PRIMARY KEY, FirstName TEXT, LastName TEXT, MiddleName TEXT, Prefix TEXT);
         CREATE TABLE ReferenceAuthor (ReferenceID GUID, PersonID GUID, [Index] INT);
         CREATE TABLE Periodical (ID GUID PRIMARY KEY, Name TEXT);
         CREATE TABLE Keyword (ID GUID PRIMARY KEY, Name TEXT);
         CREATE TABLE ReferenceKeyword (ReferenceID GUID, KeywordID GUID);
         CREATE TABLE Location (ID GUID PRIMARY KEY, Address TEXT, LocationType INT NOT NULL DEFAULT 0, MirrorsReferencePropertyId TEXT, ReferenceID GUID);
         CREATE TABLE ProjectSettings (Key TEXT, Value TEXT);
         INSERT INTO ProjectSettings VALUES ('ProjectSettings_ProjectName_1', '');",
    )
    .unwrap();
    let guid = || uuid::Uuid::new_v4().as_bytes().to_vec();
    let (anna, bernd, journal, keyword) = (guid(), guid(), guid(), guid());
    conn.execute(
        "INSERT INTO Person VALUES (?1, 'Anna', 'Meyer', NULL, NULL), (?2, 'Bernd', 'Schulz', 'K.', NULL)",
        [&anna, &bernd],
    )
    .unwrap();
    conn.execute("INSERT INTO Periodical VALUES (?1, 'Rural Health')", [&journal]).unwrap();
    conn.execute("INSERT INTO Keyword VALUES (?1, 'Telemedizin')", [&keyword]).unwrap();
    let address = |kind: i64, uri: &str| {
        serde_json::json!({"$id": "1", "$type": "SwissAcademic.Citavi.LinkedResource, SwissAcademic.Citavi",
            "LinkedResourceType": kind, "UriString": uri, "LinkedResourceStatus": 8})
        .to_string()
    };
    for entry in entries {
        let id = guid();
        conn.execute(
            "INSERT INTO Reference VALUES (?1, 'JournalArticle', ?2, NULL, ?3, 'Kurzfassung.', ?4, NULL, ?5, '12', '3',
                '<sp>\n <n>33</n>\n <os>33</os>\n</sp>\n<os>33-40</os>', NULL, 'Meyer2020', NULL)",
            rusqlite::params![id, entry.title, entry.year.map(|y| y.to_string()), entry.doi, journal],
        )
        .unwrap();
        // Die Reihenfolge der Autoren steht in `Index`, nicht in der Reihenfolge der Zeilen.
        conn.execute("INSERT INTO ReferenceAuthor VALUES (?1, ?2, 1), (?1, ?3, 0)", rusqlite::params![id, bernd, anna])
            .unwrap();
        conn.execute("INSERT INTO ReferenceKeyword VALUES (?1, ?2)", rusqlite::params![id, keyword]).unwrap();
        // Zwei Orte, die keine Anhänge sind: die gespiegelte DOI und eine Adresse im Netz.
        conn.execute(
            "INSERT INTO Location VALUES (?1, ?2, 0, 'Doi', ?3), (?4, ?5, 0, NULL, ?3)",
            rusqlite::params![
                guid(),
                address(5, "https://doi.org/10.1/x"),
                id,
                guid(),
                address(5, "https://example.org/a")
            ],
        )
        .unwrap();
        for file in &entry.files {
            std::fs::write(dir.join("Citavi Attachments").join(file), format!("%PDF-1.4 Citavi {name} {file}"))
                .unwrap();
            conn.execute(
                "INSERT INTO Location VALUES (?1, ?2, 0, NULL, ?3)",
                rusqlite::params![guid(), address(1, file), id],
            )
            .unwrap();
        }
    }
    path
}
