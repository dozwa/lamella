//! Erfundene Inhalte für Beispiel-Reviews ([`crate::demo`]) und Lernmodule ([`crate::learn`]): Themen,
//! Einträge mit ihrer „richtigen“ Entscheidung, RIS-Text, Volltexte als PDF, Kriterien und Begriffe, dazu
//! das Abstimmen und Ausfüllen einer erfundenen Person. Ohne Zufall: Jeder Lauf ergibt dasselbe.
//!
//! Die Einträge sind erfunden (DOI-Präfix 10.5555 ist für Tests reserviert). Titel, Kriterien und
//! Notizen gibt es auf Deutsch und Englisch; das ist Inhalt, wie ihn sonst die Leitung eintippt, und
//! geht deshalb nicht über die Kataloge.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use uuid::Uuid;

use crate::error::Result;
use crate::service::StageView;
use crate::{i18n, workflow, Review};

/// Deutsch oder Englisch; jede andere Sprache bekommt die deutschen Inhalte.
#[derive(Clone, Copy)]
pub(crate) struct Lang(pub(crate) bool);

impl Lang {
    pub(crate) fn of(code: &str) -> Lang {
        Lang(code == "en")
    }

    pub(crate) fn t(self, de: &'static str, en: &'static str) -> &'static str {
        if self.0 {
            en
        } else {
            de
        }
    }
}

/// Thema eines Beispiels: woraus Titel, Kriterien, Suche und Einträge entstehen.
pub(crate) struct Topic {
    pub(crate) slug: &'static str,
    pub(crate) title: (&'static str, &'static str),
    pub(crate) population: (&'static str, &'static str),
    pub(crate) concept: (&'static str, &'static str),
    pub(crate) context: (&'static str, &'static str),
    pub(crate) wrong_population: (&'static str, &'static str),
    pub(crate) wrong_concept: (&'static str, &'static str),
    pub(crate) query: &'static str,
    pub(crate) keywords: &'static str,
    pub(crate) interventions: [&'static str; 8],
    /// Population und ob sie zu den Kriterien passt.
    pub(crate) populations: [(&'static str, bool); 5],
    pub(crate) outcome: &'static str,
    pub(crate) setting: &'static str,
    pub(crate) journals: [&'static str; 3],
    /// Begriffsverzeichnis des Beispiels; das erste Schlagwort nennt den ersten Begriff.
    pub(crate) terms: &'static [DemoTerm],
}

/// Ein Begriff des Beispiels: Name und Definition je Sprache, Synonyme englisch wie die erfundenen
/// Einträge, Oberbegriff als Stelle in der Liste.
pub(crate) struct DemoTerm {
    pub(crate) name: (&'static str, &'static str),
    pub(crate) synonyms: &'static [&'static str],
    pub(crate) definition: (&'static str, &'static str),
    pub(crate) broader: Option<usize>,
}

pub(crate) const fn term(
    name: (&'static str, &'static str),
    synonyms: &'static [&'static str],
    definition: (&'static str, &'static str),
    broader: Option<usize>,
) -> DemoTerm {
    DemoTerm { name, synonyms, definition, broader }
}

/// Erfundener Eintrag mit der „richtigen“ Entscheidung, damit die Stimmen des Teams zusammenpassen.
pub(crate) struct Study {
    pub(crate) ris: String,
    pub(crate) title: String,
    pub(crate) doi: String,
    /// Autoren, wie sie im Volltext stehen: „Name, I.; Name, I.“
    pub(crate) authors: String,
    pub(crate) year: usize,
    /// Passt nach Titel und Abstract.
    pub(crate) include: bool,
    /// Passt auch am Volltext.
    pub(crate) include_fulltext: bool,
    /// Kürzel des Ausschlusskriteriums, falls er nicht passt.
    pub(crate) reason: &'static str,
    /// Werte für das Charting-Formular, nach Feldschlüssel.
    pub(crate) values: BTreeMap<&'static str, Value>,
    /// Woraus der Volltext entsteht.
    pub(crate) article: Article,
}

/// Was im erzeugten Volltext steht; dieselben Angaben wie in den Werten für das Formular.
pub(crate) struct Article {
    pub(crate) intervention: &'static str,
    pub(crate) population: &'static str,
    pub(crate) design: &'static str,
    pub(crate) country: &'static str,
    pub(crate) sample: usize,
    pub(crate) weeks: usize,
    pub(crate) year: usize,
    pub(crate) journal: &'static str,
    pub(crate) outcome: &'static str,
    pub(crate) setting: &'static str,
}

const DESIGNS: [(&str, &str, bool); 6] = [
    ("A randomised controlled trial", "randomised controlled trial", true),
    ("A prospective cohort study", "cohort study", true),
    ("A qualitative interview study", "qualitative study", true),
    ("A pilot feasibility study", "feasibility study", true),
    ("An editorial commentary", "editorial", false),
    ("A study protocol", "protocol", false),
];
const AUTHORS: [&str; 12] = [
    "Müller",
    "Nguyen",
    "Okafor",
    "Rossi",
    "Kowalski",
    "Haddad",
    "Johansson",
    "Tanaka",
    "García",
    "Novak",
    "Chen",
    "Silva",
];
const COUNTRIES: [&str; 6] = ["Germany", "Canada", "Australia", "Netherlands", "Japan", "Brazil"];

/// `n` verschiedene Einträge zu einem Thema. Jede Kombination aus Intervention, Population und Design
/// kommt höchstens einmal vor, also sind die Titel eindeutig. Ohne Zufall: Jeder Lauf ergibt dasselbe.
pub(crate) fn studies(topic: &Topic, n: usize) -> Vec<Study> {
    (0..n.min(240)).map(|i| study(topic, i)).collect()
}

/// Der Eintrag an der Stelle `i` (0 bis 239) eines Themas; Lernmodule wählen damit einzelne aus.
pub(crate) fn study(topic: &Topic, i: usize) -> Study {
    let combo = (i * 77 + 13) % 240;
    let intervention = topic.interventions[combo % 8];
    let (population, population_fits) = topic.populations[(combo / 8) % 5];
    let (design, kind, design_fits) = DESIGNS[combo / 40];
    let year = 2015 + (i * 7) % 11;
    let weeks = [8, 12, 24, 52][i % 4];
    let sample = 24 + (i * 37) % 400;
    let country = COUNTRIES[i % COUNTRIES.len()];
    let article = if kind.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
    let title =
        format!("{}{} for {population}: {article} {kind}", intervention[..1].to_uppercase(), &intervention[1..]);
    let abstract_text = if i % 13 == 5 {
        String::new()
    } else if design_fits {
        format!(
            "{design} evaluating a {intervention} in {population} ({country}, n = {sample}). Outcomes were {} over {weeks} weeks. The study was conducted in {}.",
            topic.outcome, topic.setting
        )
    } else {
        format!("{design} on the use of a {intervention} in {population}. No original data are reported.")
    };
    let mut ris = String::from("TY  - JOUR\n");
    let mut authors = Vec::new();
    for a in 0..1 + i % 3 {
        let initial = (b'A' + ((i * 5 + a * 3) % 20) as u8) as char;
        let author = format!("{}, {initial}.", AUTHORS[(i * 5 + a * 7) % AUTHORS.len()]);
        ris += &format!("AU  - {author}\n");
        authors.push(author);
    }
    ris += &format!("TI  - {title}\nAB  - {abstract_text}\nPY  - {year}\nJO  - {}\n", topic.journals[i % 3]);
    let doi = format!("10.5555/{}.{year}.{}", topic.slug, 1000 + i);
    ris += &format!("DO  - {doi}\nKW  - {kind}\nER  - \n\n");
    let include = population_fits && design_fits;
    let reason = match (population_fits, kind) {
        (false, _) => "E1",
        (_, "protocol") => "E4",
        (_, "editorial") => "E3",
        // Erst am Volltext zeigt sich, dass die Intervention nicht zum Concept passt.
        _ => "E2",
    };
    let values = BTreeMap::from([
        ("country", json!(country)),
        ("aim", json!(format!("To evaluate a {intervention} in {population}."))),
        ("design", json!(kind)),
        ("population", json!(population)),
        ("sample_size", json!(sample)),
        ("concept", json!(intervention)),
        ("context", json!(topic.setting)),
        ("key_findings", json!(format!("Improvement in {} after {weeks} weeks.", topic.outcome))),
    ]);
    let article = Article {
        intervention,
        population,
        design,
        country,
        sample,
        weeks,
        year,
        journal: topic.journals[i % 3],
        outcome: topic.outcome,
        setting: topic.setting,
    };
    Study {
        ris,
        title,
        doi,
        authors: authors.join("; "),
        year,
        include,
        include_fulltext: include && i % 4 != 1,
        reason,
        values,
        article,
    }
}

/// Text eines erfundenen Artikels: Abstract, Methoden, Ergebnisse, Diskussion. Was ins Charting-Formular
/// gehört (Land, Design, Population, Stichprobe, Intervention, Setting, Ziel, Befund), steht darin wörtlich.
/// Passt die Quelle erst am Volltext nicht, sagt der Methodenteil warum. Jede Zeile: (Schriftgröße, fett, Text).
pub(crate) fn article_lines(study: &Study, authors: &str, doi: &str) -> Vec<(u8, bool, String)> {
    let a = &study.article;
    let completed = a.sample - a.sample / 9;
    let aim = study.values.get("aim").and_then(Value::as_str).unwrap_or_default();
    let finding = study.values.get("key_findings").and_then(Value::as_str).unwrap_or_default();
    let mut out: Vec<(u8, bool, String)> = Vec::new();
    let mut para = |size: u8, bold: bool, text: &str| {
        for line in wrap(text, if size > 12 { 60 } else { 88 }) {
            out.push((size, bold, line));
        }
        out.push((11, false, String::new()));
    };
    para(9, false, &format!("{} ({}) - doi:{doi}", a.journal, a.year));
    para(16, true, &study.title);
    para(11, false, authors);
    para(12, true, "Abstract");
    para(
        11,
        false,
        &format!(
            "Background: {} are a growing group in {}. Methods: {} in {} (n = {}). Results: {} Conclusions: The {} was acceptable and feasible.",
            capitalise(a.population), a.setting, a.design, a.country, a.sample, finding, a.intervention
        ),
    );
    para(12, true, "1 Introduction");
    para(
        11,
        false,
        &format!(
            "Digital and remote approaches may help {} in {}. Evidence on the {} is limited. Aim: {aim}",
            a.population, a.setting, a.intervention
        ),
    );
    para(12, true, "2 Methods");
    para(11, true, "Design and setting");
    para(
        11,
        false,
        &format!(
            "{} was conducted in {} {} in {} between {} and {}.",
            a.design,
            3 + a.sample % 9,
            a.setting,
            a.country,
            a.year - 2,
            a.year - 1
        ),
    );
    para(11, true, "Participants");
    para(
        11,
        false,
        &format!("We recruited {} {}. Participants were eligible if they were 18 years or older and gave written informed consent.", a.sample, a.population),
    );
    para(11, true, "Intervention");
    if study.include && !study.include_fulltext {
        para(
            11,
            false,
            &format!(
                "The study was planned to test a {}. Because of technical problems the digital component was dropped before recruitment; participants received printed information leaflets and usual care only. No {} was delivered.",
                a.intervention, a.intervention
            ),
        );
    } else {
        para(
            11,
            false,
            &format!(
                "Participants used a {} for {} weeks. Staff contacted them once a month to answer questions.",
                a.intervention, a.weeks
            ),
        );
    }
    para(11, true, "Outcomes");
    para(
        11,
        false,
        &format!("The primary outcomes were {}, measured at baseline and after {} weeks.", a.outcome, a.weeks),
    );
    para(12, true, "3 Results");
    para(
        11,
        false,
        &format!(
            "Of {} participants, {completed} completed the follow-up ({}%). {finding} Adherence was high: participants used the intervention on {} of 7 days per week on average.",
            a.sample, completed * 100 / a.sample.max(1), 3 + a.weeks % 4
        ),
    );
    para(
        11,
        false,
        &format!(
            "Table 1. Participants by group: intervention {} and control {}.",
            a.sample / 2,
            a.sample - a.sample / 2
        ),
    );
    para(12, true, "4 Discussion");
    para(
        11,
        false,
        &format!(
            "This {} adds to the evidence on digital support for {}. Limitations include the follow-up of only {} weeks, self-reported outcomes and a single country ({}).",
            a.design.to_lowercase().trim_start_matches("a ").trim_start_matches("an "), a.population, a.weeks, a.country
        ),
    );
    para(9, false, "Funding: none. This document is invented demo content of Lamella and describes no real study.");
    out
}

pub(crate) fn capitalise(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// Bricht Text an Wortgrenzen auf höchstens `width` Zeichen um.
pub(crate) fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("eine Zeile");
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            lines.push(word.to_string());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines
}

/// Kleine gültige PDF mit Textebene, so viele Seiten wie nötig. Die DOI steht in den Metadaten, wie Verlage
/// sie eintragen. Text in WinAnsi (Latin-1); was darin fehlt, wird `?`.
pub(crate) fn pdf(title: &str, doi: &str, lines: &[(u8, bool, String)]) -> Vec<u8> {
    let latin = |text: &str| -> Vec<u8> {
        let mut out = Vec::new();
        for c in text.chars() {
            match c {
                '(' | ')' | '\\' => out.extend([b'\\', c as u8]),
                c if (c as u32) < 256 && !c.is_control() => out.push(c as u32 as u8),
                '\u{2013}' | '\u{2014}' => out.push(b'-'),
                _ => out.push(b'?'),
            }
        }
        out
    };
    // Seiten füllen: oben 790, unten 60 pt.
    let mut pages: Vec<Vec<u8>> = Vec::new();
    let mut stream: Vec<u8> = Vec::new();
    let mut y = 790i32;
    for (size, bold, text) in lines {
        let lead = i32::from(*size) + 4;
        if y - lead < 60 {
            pages.push(std::mem::take(&mut stream));
            y = 790;
        }
        y -= lead;
        if text.is_empty() {
            continue;
        }
        stream.extend(format!("BT /{} {size} Tf 60 {y} Td (", if *bold { "F2" } else { "F1" }).into_bytes());
        stream.extend(latin(text));
        stream.extend(b") Tj ET\n");
    }
    pages.push(stream);
    let n = pages.len();
    // Objekte: 1 Katalog, 2 Seiten, 3 Info, 4 und 5 Schriften, dann je Seite Seite und Inhalt.
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 6 + 2 * i)).collect();
    let subject = if doi.is_empty() { String::new() } else { format!(" /Subject (doi:{doi})") };
    let mut objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")).into_bytes(),
        [b"<< /Title (".to_vec(), latin(title), format!("){subject} >>").into_bytes()].concat(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec(),
    ];
    for (i, content) in pages.iter().enumerate() {
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents {} 0 R /Resources << /Font << /F1 4 0 R /F2 5 0 R >> >> >>",
                7 + 2 * i
            )
            .into_bytes(),
        );
        objects.push(
            [
                format!("<< /Length {} >>\nstream\n", content.len()).into_bytes(),
                content.clone(),
                b"\nendstream".to_vec(),
            ]
            .concat(),
        );
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).into_bytes());
        out.extend(body);
        out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).into_bytes());
    for offset in offsets {
        out.extend(format!("{offset:010} 00000 n \n").into_bytes());
    }
    out.extend(
        format!("trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1)
            .into_bytes(),
    );
    out
}

/// Das Begriffsverzeichnis eines Beispiels als Änderung für [`Review::change_thesaurus`].
pub(crate) fn thesaurus(topic: &Topic, lang: Lang) -> Value {
    let ids: Vec<String> = topic.terms.iter().map(|_| Uuid::new_v4().to_string()).collect();
    let terms: Vec<Value> = topic
        .terms
        .iter()
        .zip(&ids)
        .map(|(t, id)| {
            json!({
                "id": id, "name": lang.t(t.name.0, t.name.1), "synonyms": t.synonyms,
                "broader": t.broader.map(|b| vec![ids[b].clone()]).unwrap_or_default(),
                "definition": lang.t(t.definition.0, t.definition.1),
            })
        })
        .collect();
    json!({ "terms": terms })
}

pub(crate) fn criteria(topic: &Topic, lang: Lang, change_note: &str, qualitative: bool) -> Value {
    let pick = |pair: (&'static str, &'static str)| lang.t(pair.0, pair.1);
    let original = match (qualitative, lang.0) {
        (false, false) => "Originalarbeit mit eigenen Daten",
        (true, false) => "Originalarbeit mit eigenen Daten, auch qualitativ",
        (false, true) => "Original research with its own data",
        (true, true) => "Original research with its own data, including qualitative work",
    };
    json!({
        "items": [
            {"code": "I1", "element": "population", "kind": "include", "text": pick(topic.population)},
            {"code": "I2", "element": "concept", "kind": "include", "text": pick(topic.concept)},
            {"code": "I3", "element": "context", "kind": "include", "text": pick(topic.context)},
            {"code": "I4", "element": "source_type", "kind": "include", "text": original},
            {"code": "E1", "element": "population", "kind": "exclude", "text": pick(topic.wrong_population)},
            {"code": "E2", "element": "concept", "kind": "exclude", "text": pick(topic.wrong_concept)},
            {"code": "E3", "element": "source_type", "kind": "exclude",
             "text": lang.t("Kein Originalbeitrag", "Not an original contribution"),
             "note": lang.t("Editorials, Kommentare, Übersichtsarbeiten", "Editorials, commentaries, reviews")},
            {"code": "E4", "element": "source_type", "kind": "exclude",
             "text": lang.t("Protokoll ohne Daten", "Protocol without data")},
        ],
        "guidance": lang.t(
            "Im Zweifel bei Titel und Abstract einschließen; entschieden wird am Volltext.",
            "When in doubt, include at title and abstract; the decision is made on the full text.",
        ),
        "include_keywords": topic.keywords,
        "exclude_keywords": "editorial, protocol",
        "change_note": change_note,
    })
}

/// Der Eintrag mit diesem Titel.
pub(crate) fn find<'a>(studies: &'a [Study], title: &str) -> Option<&'a Study> {
    studies.iter().find(|s| s.title == title)
}

/// Eine erfundene Person stimmt der Reihe nach ab, höchstens `limit` Einträge. Jede `slip`-te Stimme weicht
/// von der richtigen Entscheidung ab (0: nie); so entstehen Konflikte in fester Zahl.
pub(crate) fn vote(
    member: &Review,
    stage: &StageView,
    studies: &[Study],
    limit: usize,
    slip: usize,
    lang: Lang,
) -> Result<()> {
    let fulltext = stage.reason_required;
    for i in 0..limit {
        let Some(record) = member.next_record(&stage.id)?.record else { break };
        let id = record.id.to_string();
        let study = find(studies, &record.title);
        let right = study.is_none_or(|s| if fulltext { s.include_fulltext } else { s.include });
        let slipped = slip > 0 && (i + 1) % slip == 0;
        let note = if slipped { lang.t("Unsicher, bitte besprechen.", "Not sure, please discuss.") } else { "" };
        if right != slipped {
            member.cast_vote(&stage.id, &id, "include", None, &[], note)?;
        } else {
            let reason = study.map_or("E1", |s| s.reason).to_string();
            let primary = fulltext.then_some(reason.as_str());
            member.cast_vote(&stage.id, &id, "exclude", primary, std::slice::from_ref(&reason), note)?;
        }
    }
    Ok(())
}

/// Eine erfundene Person füllt das Formular für höchstens `limit` Quellen aus und schließt sie ab. Bei jeder
/// `differ`-ten Quelle (0: nie) trägt sie eine andere Stichprobe ein, damit es etwas abzugleichen gibt.
pub(crate) fn extract(
    member: &Review,
    stage: &StageView,
    studies: &[Study],
    limit: usize,
    differ: usize,
) -> Result<()> {
    let view = member.form_stage(&stage.id)?;
    let labels = starter_labels();
    for (i, row) in view.rows.iter().take(limit).enumerate() {
        let record = row.record_id.to_string();
        let extracts = member.form_entry(&stage.id, &record)?.mode == "extract";
        let study = find(studies, &row.title);
        let differs = differ > 0 && (i + 1) % differ == 0;
        for field in view.form.fields.iter().filter(|_| extracts) {
            // Die erfundenen Werte hängen an den Schlüsseln der Vorlage. Wer das Startformular in der Oberfläche
            // veröffentlicht, bekommt Schlüssel aus den Beschriftungen („land“ statt „country“): Dann zählt
            // die Beschriftung.
            let known = |key: &str| study.is_some_and(|s| s.values.contains_key(key));
            let key = match labels.get(&folded(&field.label)) {
                Some(key) if !known(&field.key) && known(key) => key.as_str(),
                _ => field.key.as_str(),
            };
            let value = match study.and_then(|s| s.values.get(key)) {
                Some(Value::Number(n)) if differs && key == "sample_size" => json!(n.as_i64().unwrap_or(0) + 10),
                Some(value) => value.clone(),
                None if !field.required => continue,
                None => match field.kind.as_str() {
                    "integer" => json!(1),
                    "decimal" => json!("1,5"),
                    "choice" => json!(field.options.first()),
                    "multi_choice" => json!(field.options.iter().take(1).collect::<Vec<_>>()),
                    _ => json!("–"),
                },
            };
            member.record_form_value(&stage.id, &record, &field.key, &value)?;
        }
        member.complete_form_entry(&stage.id, &record, extracts.then_some(420 + 30 * (row.title.len() as i64 % 9)))?;
    }
    Ok(())
}

fn folded(label: &str) -> String {
    label.trim().to_lowercase()
}

/// Beschriftung → Schlüssel für die Felder der Startformulare aller mitgelieferten Vorlagen, in jeder Sprache
/// der App. Gleiche Beschriftungen mit verschiedenen Schlüsseln gibt es dort nicht; die erste gewinnt.
fn starter_labels() -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for template in workflow::builtin_templates() {
        for field in template.forms.iter().flat_map(|form| &form.fields) {
            for language in &i18n::LANGUAGES {
                let shown = i18n::catalog(language.code).and_then(|c| c.get(&field.label)).unwrap_or(&field.label);
                out.entry(folded(shown)).or_insert_with(|| field.key.clone());
            }
        }
    }
    out
}
