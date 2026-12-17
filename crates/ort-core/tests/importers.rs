//! Import von RIS und BibTeX, portiert aus backend/tests/test_importers.py.

use ort_core::import::{dedup_key, detect_format, parse, same_work, Item};

const RIS: &str = "TY  - JOUR
AU  - Miller, Anna
AU  - Chen, Li
TI  - Deep learning for headache classification
AB  - We evaluate neural networks.
PY  - 2021/03/01
JO  - Journal of Tests
DO  - https://doi.org/10.1000/ABC123
KW  - headache
KW  - deep learning
UR  - https://example.org/a
ER  -
";

const BIBTEX: &str = "@article{smith2020,
  title = {A {Study} of things},
  author = {Smith, John and Doe, Jane},
  year = {2020},
  journal = {Journal of Things},
  doi = {10.1000/XYZ}
}
";

#[test]
fn ris() {
    let items = parse("ris", RIS).unwrap();
    assert_eq!(items.len(), 1);
    let item = &items[0];
    assert_eq!(item.title, "Deep learning for headache classification");
    assert_eq!(item.abstract_text, "We evaluate neural networks.");
    assert_eq!(item.authors, "Miller, Anna; Chen, Li");
    assert_eq!(item.year, Some(2021));
    assert_eq!(item.journal, "Journal of Tests");
    assert_eq!(item.doi, "10.1000/abc123");
    assert_eq!(item.keywords, "headache; deep learning");
    assert_eq!(item.url, "https://example.org/a");
    assert_eq!(dedup_key(item), "doi:10.1000/abc123");
}

#[test]
fn ris_continuation_lines_and_missing_er() {
    let text = "TY  - JOUR\nTI  - A long title\n  that continues here\nAB  - x\n\nTY  - JOUR\nTI  - Second\n";
    let items = parse("ris", text).unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].title, "A long title that continues here");
    assert_eq!(items[1].title, "Second");
}

#[test]
fn bibtex() {
    let items = parse("bibtex", BIBTEX).unwrap();
    assert_eq!(items.len(), 1);
    let item = &items[0];
    assert_eq!(item.title, "A Study of things");
    assert_eq!(item.authors, "Smith, John; Doe, Jane");
    assert_eq!(item.year, Some(2020));
    assert_eq!(item.journal, "Journal of Things");
    assert_eq!(item.doi, "10.1000/xyz");
}

#[test]
fn bibtex_quotes_numbers_comments_and_concatenation() {
    let text = r#"@comment{ignore {me}}
@Book{k1, title = "The {RNA} world", year = 1999, author = "A and B", note = "x" # " y",}
@inproceedings(k2, title = {Proc}, booktitle = {Conf}, date = {2021-05-01})
"#;
    let items = parse("bibtex", text).unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].title, "The RNA world");
    assert_eq!(items[0].year, Some(1999));
    assert_eq!(items[0].authors, "A; B");
    assert_eq!(items[0].raw["note"], "x y");
    assert_eq!(items[1].journal, "Conf");
    assert_eq!(items[1].year, Some(2021));
}

#[test]
fn bibtex_unclosed_entry_is_an_error() {
    assert!(parse("bibtex", "@article{x, title = {open").is_err());
}

#[test]
fn dedup_key_without_doi() {
    let item = |title: &str, year| Item { title: title.into(), year, ..Item::default() };
    let a = item("Rule-based triage of Migraine patients", Some(2019));
    let b = item("Rule-Based Triage of migraine patients.", Some(2019));
    assert_eq!(dedup_key(&a), dedup_key(&b));
    assert_ne!(dedup_key(&a), "");
    assert_eq!(dedup_key(&item("Kurz", Some(2019))), "");
}

#[test]
fn the_same_doi_alone_does_not_make_an_exact_duplicate() {
    let item = |title: &str, year, pages: &str| Item {
        title: title.into(),
        year: Some(year),
        doi: "10.1007/s00125-017-4350-z".into(),
        raw: serde_json::json!({"SP": pages}),
        ..Item::default()
    };
    let abstract_a = item("Patterns of glucose-lowering medication use", 2017, "S299");
    let key = dedup_key(&abstract_a);
    // ein Supplement, eine DOI für alle Abstracts: verschiedene Titel sind verschiedene Arbeiten
    assert!(!same_work(
        &key,
        &abstract_a,
        &item("DPP4 inhibition by linagliptin prevents heart failure", 2017, "S259")
    ));
    assert!(same_work(&key, &abstract_a, &item("Patterns of Glucose-Lowering Medication Use.", 2017, "S299")));
    // aktualisiertes Cochrane-Review mit alter DOI, Kongressabstract mit demselben Titel wie der Artikel
    assert!(!same_work(&key, &abstract_a, &item("Patterns of glucose-lowering medication use", 2020, "S299")));
    let plain =
        |pages: &str| Item { doi: String::new(), ..item("Patterns of glucose-lowering medication use", 2017, pages) };
    assert!(!same_work(&dedup_key(&plain("1289")), &plain("1289"), &plain("S45")));
    assert!(same_work(&dedup_key(&plain("1289")), &plain("1289"), &plain("")));
}

#[test]
fn sample_file_imports_with_duplicate() {
    let review =
        ort_core::Review::create_in_memory(ort_core::Identity::generate("owner").unwrap(), "Beispiel").unwrap();
    let batch = review.import_file("sample.ris", include_str!("fixtures/sample.ris"), "Beispiel").unwrap();
    assert_eq!(batch.status, "done", "{}", batch.error);
    assert_eq!((batch.n_records, batch.n_duplicates), (5, 1));
}

#[test]
fn format_detection() {
    assert_eq!(detect_format("a.bib", "").unwrap(), "bibtex");
    assert_eq!(detect_format("a.ris", "").unwrap(), "ris");
    assert_eq!(detect_format("export", RIS).unwrap(), "ris");
    assert_eq!(detect_format("export", BIBTEX).unwrap(), "bibtex");
    assert!(detect_format("bild.png", "kein Literaturformat").is_err());
    // PubMed speichert sein Format als .nbib oder .txt; der Dateianfang entscheidet.
    assert_eq!(detect_format("pubmed.nbib", "").unwrap(), "nbib");
    assert_eq!(detect_format("pubmed-set.txt", NBIB).unwrap(), "nbib");
    assert_eq!(detect_format("export.txt", RIS).unwrap(), "ris");
}

const NBIB: &str = "
PMID- 31234567
OWN - NLM
DP  - 2021 Mar 15
TI  - Deep learning for headache classification: a multicentre
      validation study.
LID - 10.1000/ABC123 [doi]
LID - e0123456 [pii]
AB  - BACKGROUND: Headache is common. METHODS: We trained a model
      on clinical vignettes.
FAU - Miller, Anna K
AU  - Miller AK
FAU - Chen, Li
AU  - Chen L
JT  - Journal of tests
TA  - J Tests
MH  - Headache/*classification
MH  - Humans
OT  - deep learning
AID - S0000-0000(21)00001-1 [pii]
SO  - J Tests. 2021 Mar 15;12(3):45-52.

PMID- 29876543
DP  - 2019
TI  - Rule-based triage of migraine patients in primary care.
AU  - Novak P
TA  - Prim Care Res
AID - 10.1000/triage2019 [doi]
";

#[test]
fn nbib() {
    let items = parse("nbib", NBIB).unwrap();
    assert_eq!(items.len(), 2);
    let first = &items[0];
    assert_eq!(first.pmid, "31234567");
    assert_eq!(first.title, "Deep learning for headache classification: a multicentre validation study.");
    assert_eq!(
        first.abstract_text,
        "BACKGROUND: Headache is common. METHODS: We trained a model on clinical vignettes."
    );
    assert_eq!(first.authors, "Miller, Anna K; Chen, Li", "ausgeschriebene Namen vor Kurzform");
    assert_eq!((first.year, first.journal.as_str()), (Some(2021), "Journal of tests"));
    assert_eq!(first.doi, "10.1000/abc123");
    assert_eq!(first.keywords, "Headache/*classification; Humans; deep learning");
    assert_eq!(first.raw["OWN"], "NLM");
    assert_eq!(first.raw["FAU"], serde_json::json!(["Miller, Anna K", "Chen, Li"]));
    let second = &items[1];
    assert_eq!((second.authors.as_str(), second.journal.as_str()), ("Novak P", "Prim Care Res"));
    assert_eq!((second.doi.as_str(), second.year), ("10.1000/triage2019", Some(2019)));
    // Derselbe Artikel aus RIS und aus PubMed trifft sich über die DOI.
    assert_eq!(dedup_key(first), "doi:10.1000/abc123");
}

#[test]
fn safe_pairs_confirmed_together_are_counted_apart_in_the_methods_text() {
    let review =
        ort_core::Review::create_in_memory(ort_core::Identity::generate("owner").unwrap(), "Beispiel").unwrap();
    // Online vorab und gedruckt: ein Jahr auseinander, sonst gleich; dazu ein ähnlicher Titel ohne Bestätigung.
    let ris = "TY  - JOUR\nTI  - School-based migraine education for children: a cluster randomised trial\n\
AU  - Garcia, M.\nAU  - Okafor, N.\nPY  - 2020\nJO  - Cephalalgia\nVL  - 22\nSP  - 112\nER  - \n\n\
TY  - JOUR\nTI  - School-based migraine education for children: a cluster randomised trial\n\
AU  - Garcia, M.\nAU  - Okafor, N.\nPY  - 2021\nJO  - Cephalalgia\nVL  - 22\nSP  - 112\nER  - \n\n\
TY  - JOUR\nTI  - School based migraine education in children: a cluster randomized trial\n\
AU  - Garcia, M.\nPY  - 2021\nER  - \n\n";
    review.import_file("a.ris", ris, "Beispiel").unwrap();
    let list = review.duplicate_candidates().unwrap();
    let safe: Vec<_> = list.pairs.iter().filter(|p| p.level == ort_core::duplicates::Level::Safe).collect();
    let check: Vec<_> = list.pairs.iter().filter(|p| p.level == ort_core::duplicates::Level::Check).collect();
    assert_eq!(safe.len(), 1, "{:?}", list.pairs.iter().map(|p| (p.level, p.similarity)).collect::<Vec<_>>());
    let decide = |p: &ort_core::service::DuplicatePair, decision: &str| ort_core::service::PairDecision {
        a: p.a.id,
        b: p.b.id,
        decision: decision.into(),
        keep: (decision == "duplicate").then_some(p.keep),
    };
    // Gesammelt geht nur ein sicheres Paar als Dublette.
    assert!(review.resolve_duplicates_with(&[decide(check[0], "duplicate")], true).is_err());
    assert!(review.resolve_duplicates_with(&[decide(safe[0], "distinct")], true).is_err());
    review.resolve_duplicates_with(&[decide(safe[0], "duplicate")], true).unwrap();
    let rest = review.duplicate_candidates().unwrap();
    review.resolve_duplicates(&rest.pairs.iter().map(|p| decide(p, "distinct")).collect::<Vec<_>>()).unwrap();
    let text = review.report().unwrap().methods;
    assert!(
        text.contains("Als Dubletten entschiedene Paare: 1 (gesammelt als sicher bestätigt: 1, einzeln: 0)"),
        "{text}"
    );
}

#[test]
fn file_references_are_read_but_stay_out_of_the_record() {
    let ris = "TY  - JOUR
TI  - Telemedicine in rural care
L1  - internal-pdf://1234567890/Meyer 2020.pdf
L1  - https://example.org/volltext.pdf
L4  - file:///Users/anna/Zotero/storage/ABCD1234/Meyer.pdf
ER  -
";
    let item = &parse("ris", ris).unwrap()[0];
    assert_eq!(
        item.files,
        vec!["internal-pdf://1234567890/Meyer 2020.pdf", "file:///Users/anna/Zotero/storage/ABCD1234/Meyer.pdf"]
    );
    // Die Adresse im Netz bleibt Teil des Eintrags, die Pfade dieses Rechners nicht.
    assert_eq!(item.raw["L1"], serde_json::json!(["https://example.org/volltext.pdf"]));
    assert!(item.raw.get("L4").is_none());
    assert!(!item.raw.to_string().contains("anna"));

    let bib = r"@article{meyer2020,
  title = {Telemedicine},
  file = {Full Text PDF:/Users/anna/Zotero/storage/K1/Meyer.pdf:application/pdf;Snapshot:/Users/anna/Zotero/storage/K1/page.html:text/html}
}
@article{jabref,
  title = {Escaped},
  file = {:C\:\\Literatur\\a.pdf:PDF}
}
@article{bbt,
  title = {Plain},
  file = {pdfs/b.pdf}
}
";
    let items = parse("bibtex", bib).unwrap();
    assert_eq!(
        items[0].files,
        vec!["/Users/anna/Zotero/storage/K1/Meyer.pdf", "/Users/anna/Zotero/storage/K1/page.html"]
    );
    assert_eq!(items[1].files, vec![r"C:\Literatur\a.pdf"]);
    assert_eq!(items[2].files, vec!["pdfs/b.pdf"]);
    assert!(items.iter().all(|i| i.raw.get("file").is_none()));
}

#[test]
fn endnote_xml_is_read_with_its_attachments() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8" ?><xml><records><record><database name="Review.enl" path="C:\Users\anna\Documents\Review.enl">Review.enl</database><source-app name="EndNote" version="20.4">EndNote</source-app><rec-number>7</rec-number><foreign-keys><key app="EN" db-id="x">7</key></foreign-keys><ref-type name="Journal Article">17</ref-type><contributors><authors><author><style face="normal" font="default" size="100%">Meyer, Anna</style></author><author><style face="normal" font="default" size="100%">Schulz, B.</style></author></authors></contributors><titles><title><style face="normal" font="default" size="100%">Telemedicine </style><style face="italic" font="default" size="100%">in rural</style><style face="normal" font="default" size="100%"> care &amp; beyond</style></title><secondary-title><style face="normal" font="default" size="100%">Rural Health</style></secondary-title></titles><pages><style face="normal" font="default" size="100%">233-5</style></pages><volume><style face="normal" font="default" size="100%">88</style></volume><keywords><keyword><style face="normal" font="default" size="100%">Telemedicine</style></keyword><keyword><style face="normal" font="default" size="100%">Rural Health</style></keyword></keywords><dates><year><style face="normal" font="default" size="100%">2020</style></year></dates><accession-num><style face="normal" font="default" size="100%">31248886</style></accession-num><abstract><style face="normal" font="default" size="100%">Line one.&#xD;Line two.</style></abstract><urls><related-urls><url><style face="normal" font="default" size="100%">https://example.org/a</style></url></related-urls><pdf-urls><url>internal-pdf://0123456789/Meyer-2020.pdf</url></pdf-urls></urls><electronic-resource-num><style face="normal" font="default" size="100%">https://doi.org/10.1000/ABC</style></electronic-resource-num><remote-database-provider><style face="normal" font="default" size="100%">NLM</style></remote-database-provider></record><record><ref-type name="Book">6</ref-type><titles><title>Ohne Stil</title></titles><accession-num>20201234</accession-num><remote-database-name>Embase</remote-database-name><urls></urls></record></records></xml>"#;
    assert_eq!(detect_format("export.xml", xml).unwrap(), "endnote-xml");
    assert_eq!(detect_format("My EndNote Library.txt", xml).unwrap(), "endnote-xml");
    assert!(detect_format("other.xml", "<?xml version=\"1.0\"?><CitaviExchangeData/>").is_err());
    let items = parse("endnote-xml", xml).unwrap();
    assert_eq!(items.len(), 2);
    let item = &items[0];
    assert_eq!(item.title, "Telemedicine in rural care & beyond");
    assert_eq!(item.authors, "Meyer, Anna; Schulz, B.");
    assert_eq!(item.year, Some(2020));
    assert_eq!(item.journal, "Rural Health");
    assert_eq!(item.doi, "10.1000/abc");
    assert_eq!(item.pmid, "31248886");
    assert_eq!(item.abstract_text, "Line one. Line two.");
    assert_eq!(item.keywords, "Telemedicine; Rural Health");
    assert_eq!(item.url, "https://example.org/a");
    assert_eq!(item.files, vec!["internal-pdf://0123456789/Meyer-2020.pdf"]);
    // Band und Seiten stehen dort, wo der Dublettenabgleich sie sucht.
    assert_eq!(item.raw["volume"], "88");
    assert_eq!(item.raw["pages"], "233-5");
    assert_eq!(item.raw["type"], "Journal Article");
    // Weder der Pfad der Bibliothek noch der Anhang gehören zum Eintrag.
    let raw = item.raw.to_string();
    assert!(!raw.contains("anna") && !raw.contains("internal-pdf") && !raw.contains("Review.enl"), "{raw}");
    // Die Nummer aus Embase ist keine PMID.
    assert_eq!(items[1].title, "Ohne Stil");
    assert_eq!(items[1].pmid, "");
}

#[test]
fn jabref_names_the_folders_of_its_files() {
    let bib = r"@Article{a, title = {A}, file = {:paper.pdf:PDF}}
@Article{b, title = {B}, file = {Volltext:sub/b.pdf:PDF:https\://example.org/b.pdf;:C\:\\x&#44;y.pdf:PDF}}

@Comment{jabref-meta: databaseType:bibtex;}

@Comment{jabref-meta: fileDirectory:pdfs;}

@Comment{jabref-meta: fileDirectory-anna-laptop:/Users/anna/Papers;}

@Comment{jabref-meta: fileDirectory-bert-pc:D\:\\Documents;}

@Comment{jabref-meta: fileDirectoryLatex-anna-laptop:/Users/anna/tex;}
";
    use ort_core::import::{file_bases, jabref_dirs};
    assert_eq!(jabref_dirs(bib), vec!["/Users/anna/Papers", r"D:\Documents", "pdfs"]);
    let dir = std::path::Path::new("/tmp/lib");
    let bases = file_bases("bibtex", bib, Some(dir));
    assert_eq!(bases.first().unwrap(), std::path::Path::new("/Users/anna/Papers"));
    assert_eq!(bases.last().unwrap(), dir);
    assert!(bases.contains(&dir.join("pdfs")));
    assert!(!bases.iter().any(|b| b.to_string_lossy().contains("Documents")), "{bases:?}");
    // Ohne Angabe und in anderen Formaten bleibt der Ordner der Datei.
    assert_eq!(file_bases("ris", bib, Some(dir)), vec![dir.to_path_buf()]);
    let items = parse("bibtex", bib).unwrap();
    assert_eq!(items[0].files, vec!["paper.pdf"]);
    assert_eq!(items[1].files, vec!["sub/b.pdf", r"C:\x,y.pdf"]);
}

#[test]
fn a_doi_is_read_out_of_whatever_surrounds_it() {
    use ort_core::import::normalize_doi;
    for (given, doi) in [
        ("https://doi.org/10.1000/ABC.", "10.1000/abc"),
        ("https://www.doi.org/10.1000/abc", "10.1000/abc"),
        ("DOI 10.1000/abc", "10.1000/abc"),
        ("doi: 10.1000/abc", "10.1000/abc"),
        ("10.1002/abc [doi]", "10.1002/abc"),
        ("10.1000/a; 10.1000/b", "10.1000/a"),
        (
            "10.1002/(SICI)1097-4571(199205)43:4<284::AID-ASI3>3.0.CO;2-0",
            "10.1002/(sici)1097-4571(199205)43:4<284::aid-asi3>3.0.co;2-0",
        ),
        ("10.1016%2Fj.x.2020.01", "10.1016/j.x.2020.01"),
        ("", ""),
    ] {
        assert_eq!(normalize_doi(given), doi, "{given}");
    }
}

/// Derselbe Titel und dasselbe Jahr machen noch nicht dieselbe Arbeit.
#[test]
fn the_same_title_by_someone_else_is_no_exact_duplicate() {
    let item = |title: &str, authors: &str| Item {
        title: title.into(),
        authors: authors.into(),
        year: Some(2020),
        ..Item::default()
    };
    let lancet = item("Letter to the Editor", "Smith, John");
    let key = dedup_key(&lancet);
    assert_eq!(key, dedup_key(&item("Letter to the editor.", "Okafor, Ngozi")));
    assert!(!same_work(&key, &lancet, &item("Letter to the editor.", "Okafor, Ngozi")));
    assert!(same_work(&key, &lancet, &item("Letter to the editor.", "Smith J")));
    assert!(same_work(&key, &lancet, &item("Letter to the editor.", "")));
    // Der Schlüssel kennt nur ASCII; der Vergleich den ganzen Titel.
    let a = item("Влияние SARS-CoV-2 на течение COVID-19 у детей", "");
    let b = item("Вакцинация против SARS-CoV-2 и COVID-19 у взрослых", "");
    assert_eq!(dedup_key(&a), dedup_key(&b));
    assert!(!same_work(&dedup_key(&a), &a, &b));
    assert!(same_work(&dedup_key(&a), &a, &a.clone()));
}

/// Exporte aus Windows-Programmen sind oft nicht UTF-8. Umlaute kommen trotzdem an.
#[test]
fn files_in_windows_1252_and_utf_16_keep_their_letters() {
    use ort_core::import::decode;
    let ris = "TY  - JOUR\nAU  - Müller, Jörg\nTI  - Kopfschmerz – „Migräne“ bei Kindern\nER  - \n";
    let latin: Vec<u8> = "TY  - JOUR\nAU  - M\u{fc}ller, J\u{f6}rg\nER  - \n".chars().map(|c| c as u8).collect();
    assert_eq!(decode(&latin), "TY  - JOUR\nAU  - Müller, Jörg\nER  - \n");
    assert_eq!(decode(&[0x93, b'a', 0x94, 0x96, 0x80]), "“a”–€");
    assert_eq!(decode(ris.as_bytes()), ris);
    let mut utf16 = vec![0xFF, 0xFE];
    utf16.extend(ris.encode_utf16().flat_map(u16::to_le_bytes));
    assert_eq!(decode(&utf16), ris);
    let mut big = vec![0xFE, 0xFF];
    big.extend(ris.encode_utf16().flat_map(u16::to_be_bytes));
    assert_eq!(decode(&big), ris);
    let items = parse("ris", &decode(&latin)).unwrap();
    assert_eq!(items[0].authors, "Müller, Jörg");
}
