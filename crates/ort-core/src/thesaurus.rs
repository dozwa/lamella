//! Begriffsverzeichnis eines Reviews: Thesaurus und Glossar in einem.
//!
//! Ein Begriff hat einen Namen, Synonyme (auch Schreibvarianten und Übersetzungen), Oberbegriffe und
//! eine Definition, wie das Team ihn versteht; übernommene Begriffe nennen ihre Quelle (etwa MeSH mit
//! Kennung und Jahrgang). Die Leitung ändert das Verzeichnis mit `ThesaurusChanged`: Jedes Ereignis
//! nennt geänderte Begriffe ganz und entfernte per ID, der spätere Stand ersetzt den früheren.
//!
//! Die Rolle eines Begriffs im Screening bestimmen die Kriterien: Nennt ein Schlagwort einen Begriff
//! beim Namen oder Synonym, zählen dessen Synonyme und alle Unterbegriffe mit. Begriffe, die kein
//! Schlagwort erreicht, sind neutral und erscheinen nur als Glossar. Gesucht wird in ganzen Wörtern,
//! ohne Groß- und Kleinschreibung und Akzente; ein `*` am Ende kürzt ab wie in Datenbanken.
//!
//! Das Verzeichnis ist eine Projektion und gilt immer im neuesten Stand, auch für ältere Stufen.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use serde::Serialize;
use serde_json::{json, Value};
use unicode_normalization::char::{decompose_compatible, is_combining_mark};
use uuid::Uuid;

use crate::catalog::{MAX_EVIDENCE, MAX_LABEL, MAX_RATIONALE};
use crate::criteria::Criteria;
use crate::error::{conflict, invalid, not_found, Result};
use crate::event::Event;
use crate::projection::{order_key, StageState};
use crate::service::{require, stage_criteria, Review, MANAGE_ROLES, ROLES};
use crate::tr;

pub const THESAURUS_TYPES: [&str; 1] = ["ThesaurusChanged"];
/// Höchstzahl geänderter und entfernter Begriffe in einem Ereignis. Größere Änderungen teilt der Dienst.
pub const MAX_TERMS: usize = 500;
/// Höchstzahl der Synonyme eines Begriffs.
pub const MAX_SYNONYMS: usize = 100;
/// Höchstzahl der Oberbegriffe eines Begriffs.
pub const MAX_BROADER: usize = 20;
/// Höchstzahl der Begriffe im Verzeichnis. Eine Regel dieses Rechners, keine Prüfung beim Einlesen.
pub const MAX_CONCEPTS: usize = 20_000;
/// Höchstzahl der Texte in einer Anfrage nach Treffern.
pub const MAX_TEXTS: usize = 2_000;

/// Woher ein übernommener Begriff stammt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Source {
    /// Schlüssel des Thesaurus, etwa `mesh` oder `agrovoc`, oder der Name einer eingelesenen Datei.
    pub vocabulary: String,
    /// Kennung im Thesaurus, etwa `D010146`.
    pub id: String,
    /// Fassung oder Jahrgang, etwa `2026`.
    pub edition: String,
    pub uri: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Concept {
    pub id: Uuid,
    pub name: String,
    pub synonyms: Vec<String>,
    pub broader: Vec<Uuid>,
    /// Aus den Oberbegriffen der anderen berechnet, nach Namen geordnet.
    pub narrower: Vec<Uuid>,
    pub definition: String,
    pub source: Option<Source>,
    pub changed_at: String,
}

impl Concept {
    /// Name und Synonyme, unter denen der Begriff im Text gefunden wird.
    pub fn labels(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.name.as_str()).chain(self.synonyms.iter().map(String::as_str))
    }

    /// Ob zwei Fassungen inhaltlich gleich sind; berechnete Felder zählen nicht.
    pub(crate) fn same(&self, other: &Concept) -> bool {
        (&self.name, &self.synonyms, &self.broader, &self.definition, &self.source)
            == (&other.name, &other.synonyms, &other.broader, &other.definition, &other.source)
    }

    pub(crate) fn payload(&self) -> Value {
        let mut out = json!({
            "id": self.id.to_string(), "name": self.name, "synonyms": self.synonyms,
            "broader": self.broader.iter().map(Uuid::to_string).collect::<Vec<_>>(), "definition": self.definition,
        });
        if let Some(s) = &self.source {
            out["source"] = json!({"vocabulary": s.vocabulary, "id": s.id, "edition": s.edition, "uri": s.uri});
        }
        out
    }
}

/// Das Verzeichnis im neuesten Stand.
#[derive(Clone, Debug, Default)]
pub struct Thesaurus {
    /// Höchste Versionsnummer; nur zur Anzeige, zwei Admins können dieselbe vergeben.
    pub version: i64,
    pub changed_at: String,
    pub concepts: BTreeMap<Uuid, Concept>,
}

fn texts(value: Option<&Value>) -> Vec<String> {
    value.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
}

fn ids(value: Option<&Value>) -> Vec<Uuid> {
    value.and_then(Value::as_array).into_iter().flatten().filter_map(|v| v.as_str()?.parse().ok()).collect()
}

fn source_of(value: Option<&Value>) -> Option<Source> {
    let v = value.filter(|v| v.is_object())?;
    let text = |key: &str| v.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_string();
    Some(Source { vocabulary: text("vocabulary"), id: text("id"), edition: text("edition"), uri: text("uri") })
        .filter(|s| !s.vocabulary.is_empty())
}

impl Thesaurus {
    pub fn build(events: &[Event]) -> Thesaurus {
        let mut sorted: Vec<&Event> =
            events.iter().filter(|e| THESAURUS_TYPES.contains(&e.event_type.as_str())).collect();
        sorted.sort_by(|a, b| order_key(a).cmp(&order_key(b)));
        let mut out = Thesaurus::default();
        for e in sorted {
            out.version = out.version.max(e.payload.get("version").and_then(Value::as_i64).unwrap_or(0));
            out.changed_at = e.occurred_at.clone();
            for id in ids(e.payload.get("removed")) {
                out.concepts.remove(&id);
            }
            for term in e.payload.get("terms").and_then(Value::as_array).into_iter().flatten() {
                let Some(id) = term.get("id").and_then(Value::as_str).and_then(|s| s.parse().ok()) else { continue };
                let text = |key: &str| term.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
                out.concepts.insert(
                    id,
                    Concept {
                        id,
                        name: text("name"),
                        synonyms: texts(term.get("synonyms")),
                        broader: ids(term.get("broader")),
                        narrower: Vec::new(),
                        definition: text("definition"),
                        source: source_of(term.get("source")),
                        changed_at: e.occurred_at.clone(),
                    },
                );
            }
        }
        out.link();
        out
    }

    /// Verwirft Oberbegriffe, die es nicht gibt oder die einen Kreis schließen würden, und berechnet
    /// die Unterbegriffe. Die Reihenfolge nach ID macht das Ergebnis auf jedem Rechner gleich.
    fn link(&mut self) {
        let mut accepted: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
        let ids: Vec<Uuid> = self.concepts.keys().copied().collect();
        for id in &ids {
            let wanted = self.concepts[id].broader.clone();
            let mut kept = Vec::new();
            for parent in wanted {
                if parent == *id || !self.concepts.contains_key(&parent) || kept.contains(&parent) {
                    continue;
                }
                // Ein Kreis entstünde, wenn der Begriff schon über dem Oberbegriff steht.
                if !reaches(&accepted, &parent, id) {
                    kept.push(parent);
                    accepted.entry(*id).or_default().push(parent);
                }
            }
            self.concepts.get_mut(id).expect("vorhanden").broader = kept;
        }
        let mut narrower: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
        for c in self.concepts.values() {
            for parent in &c.broader {
                narrower.entry(*parent).or_default().push(c.id);
            }
        }
        for (parent, mut children) in narrower {
            children.sort_by_cached_key(|c| (sort_key(&self.concepts[c].name), *c));
            self.concepts.get_mut(&parent).expect("vorhanden").narrower = children;
        }
    }

    /// Der Begriff und alle Begriffe darunter, je mit Abstand in Stufen.
    pub fn descendants(&self, id: &Uuid) -> Vec<(&Concept, u32)> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        let mut queue = VecDeque::from([(*id, 0u32)]);
        while let Some((id, depth)) = queue.pop_front() {
            let Some(c) = self.concepts.get(&id).filter(|_| seen.insert(id)) else { continue };
            out.push((c, depth));
            queue.extend(c.narrower.iter().map(|n| (*n, depth + 1)));
        }
        out
    }

    /// Begriffe, die ein Wort beim Namen oder Synonym nennt.
    pub fn resolve(&self, word: &str) -> Vec<&Concept> {
        let Some(key) = label_key(word) else { return Vec::new() };
        self.concepts.values().filter(|c| c.labels().any(|l| label_key(l).as_deref() == Some(key.as_str()))).collect()
    }

    /// Begriffe nach Namen geordnet.
    pub fn sorted(&self) -> Vec<&Concept> {
        let mut out: Vec<&Concept> = self.concepts.values().collect();
        out.sort_by_cached_key(|c| (sort_key(&c.name), c.id));
        out
    }

    /// Der Begriff mit Synonymen (und auf Wunsch allen Unterbegriffen) als ODER-Block für eine Suchzeile.
    pub fn or_block(&self, id: &Uuid, with_narrower: bool) -> Option<String> {
        self.concepts.get(id)?;
        let mut seen = BTreeSet::new();
        let mut parts = Vec::new();
        for (c, depth) in self.descendants(id) {
            if depth > 0 && !with_narrower {
                break;
            }
            for label in c.labels() {
                let label = label.trim();
                if label_key(label).is_some_and(|k| seen.insert(k)) {
                    let (body, star) = label.strip_suffix('*').map_or((label, ""), |b| (b, "*"));
                    let quoted = body.contains(char::is_whitespace) || body.contains(['-', '/', ',']);
                    parts.push(if quoted { format!("\"{body}\"{star}") } else { format!("{body}{star}") });
                }
            }
        }
        Some(match parts.len() {
            1 => parts.remove(0),
            _ => format!("({})", parts.join(" OR ")),
        })
    }
}

fn reaches(edges: &BTreeMap<Uuid, Vec<Uuid>>, from: &Uuid, target: &Uuid) -> bool {
    let mut stack = vec![*from];
    let mut seen = BTreeSet::new();
    while let Some(id) = stack.pop() {
        if id == *target {
            return true;
        }
        if seen.insert(id) {
            stack.extend(edges.get(&id).into_iter().flatten().copied());
        }
    }
    false
}

fn sort_key(name: &str) -> String {
    fold(name).text.into_iter().collect()
}

// ---------------------------------------------------------------- Falten und Zerlegen

/// Text ohne Groß- und Kleinschreibung und Akzente, mit der Stelle jedes Zeichens im Original.
#[derive(Clone, Debug, Default)]
pub struct Folded {
    pub text: Vec<char>,
    /// Anfang und Ende des Originalzeichens in UTF-16-Einheiten, wie die Oberfläche zählt.
    pub spans: Vec<(usize, usize)>,
}

/// Faltet Kompatibilitätszeichen (Ligaturen wie „ﬁ“), Akzente, Groß- und Kleinschreibung und „ß“.
/// Weiche Trennstriche fallen weg.
pub fn fold(text: &str) -> Folded {
    let mut out = Folded::default();
    let mut pos = 0;
    for c in text.chars() {
        let span = (pos, pos + c.len_utf16());
        pos = span.1;
        let mut push = |f: char| {
            for lower in f.to_lowercase().filter(|l| !is_combining_mark(*l)) {
                out.text.push(lower);
                out.spans.push(span);
            }
        };
        match c {
            '\u{AD}' => {}
            'ß' | 'ẞ' => {
                push('s');
                push('s');
            }
            _ => decompose_compatible(c, &mut push),
        }
    }
    out
}

#[derive(Clone, Debug)]
struct Token {
    text: String,
    /// Stellen im gefalteten Text, Ende ausschließlich.
    start: usize,
    end: usize,
}

fn tokens(chars: &[char]) -> Vec<Token> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_alphanumeric() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && chars[i].is_alphanumeric() {
            i += 1;
        }
        out.push(Token { text: chars[start..i].iter().collect(), start, end: i });
    }
    out
}

/// Was zwischen zwei Wörtern steht.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gap {
    /// Satzzeichen oder anderes: Ein Begriff aus mehreren Wörtern läuft hier nicht weiter.
    Stop,
    /// Leerraum, Bindestrich, Schrägstrich oder Apostroph.
    Join,
    /// Bindestrich am Zeilenende: im Volltext vielleicht ein getrenntes Wort.
    Hyphen,
}

fn gap(chars: &[char]) -> Gap {
    let dash = |c: &char| matches!(c, '-' | '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2013}');
    let joins = |c: &char| c.is_whitespace() || dash(c) || matches!(c, '/' | '\'' | '\u{2019}');
    if !chars.iter().all(joins) {
        return Gap::Stop;
    }
    match chars.iter().position(dash) {
        Some(at) if chars[at + 1..].contains(&'\n') && chars[..at].iter().all(|c| !c.is_whitespace()) => Gap::Hyphen,
        _ => Gap::Join,
    }
}

/// Ein Suchmuster: Wörter in gefalteter Form, das letzte auf Wunsch als Anfang eines Wortes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pattern {
    words: Vec<String>,
    prefix: bool,
}

fn pattern(label: &str) -> Option<Pattern> {
    let label = label.trim();
    let (body, prefix) = label.strip_suffix('*').map_or((label, false), |b| (b, true));
    let words: Vec<String> = tokens(&fold(body).text).into_iter().map(|t| t.text).collect();
    (!words.is_empty()).then_some(Pattern { words, prefix })
}

/// Vergleichsform eines Namens oder Synonyms: gefaltete Wörter, ein `*` bleibt. `None`, wenn kein
/// Buchstabe und keine Ziffer darin steht.
pub fn label_key(label: &str) -> Option<String> {
    pattern(label).map(|p| p.words.join(" ") + if p.prefix { "*" } else { "" })
}

// ---------------------------------------------------------------- Suchen im Text

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Exclude,
    Include,
    Neutral,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Exclude => "exclude",
            Kind::Include => "include",
            Kind::Neutral => "neutral",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    kind: Kind,
    term: Option<Uuid>,
    /// Schlagwort der Kriterien, über das der Begriff erreicht wurde.
    keyword: Option<usize>,
    /// Abstand zum genannten Begriff; das nähere Schlagwort gewinnt.
    depth: u32,
}

impl Entry {
    fn beats(&self, other: &Entry) -> bool {
        (self.depth, self.kind) < (other.depth, other.kind)
    }
}

#[derive(Clone, Debug, Default)]
struct Node {
    exact: HashMap<String, usize>,
    prefix: Vec<(String, Entry)>,
    end: Option<Entry>,
}

/// Ein Treffer im Text, Stellen in UTF-16-Einheiten.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Hit {
    pub start: usize,
    pub end: usize,
    /// Begriff des Verzeichnisses; leer bei einem Schlagwort ohne Eintrag.
    pub term: Option<Uuid>,
    /// `include`, `exclude` oder `neutral`.
    pub kind: &'static str,
    #[serde(skip)]
    pub keyword: Option<usize>,
}

/// Treffer in Titel und Abstract eines Eintrags.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TextHits {
    pub title: Vec<Hit>,
    #[serde(rename = "abstract")]
    pub abstract_text: Vec<Hit>,
}

/// Wo gesucht wird. Im Volltext kann ein Wort am Zeilenende getrennt sein.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Text,
    FullText,
}

/// Sucht die Schlagwörter einer Kriterienversion samt Synonymen und Unterbegriffen, auf Wunsch auch
/// alle übrigen Begriffe des Verzeichnisses. Ein Baum über Wörtern statt eines regulären Ausdrucks,
/// damit auch einige tausend Begriffe schnell bleiben.
#[derive(Clone, Debug)]
pub struct Matcher {
    nodes: Vec<Node>,
    /// Schlagwörter der Kriterien in der Reihenfolge der Zählung: erst Einschluss, dann Ausschluss.
    pub keywords: Vec<(String, Kind)>,
}

impl Matcher {
    pub fn new(thesaurus: &Thesaurus, criteria: &Criteria, neutral: bool) -> Matcher {
        let mut m = Matcher { nodes: vec![Node::default()], keywords: Vec::new() };
        for (kind, list) in [(Kind::Include, &criteria.include_keywords), (Kind::Exclude, &criteria.exclude_keywords)] {
            m.keywords.extend(list.iter().map(|k| (k.clone(), kind)));
        }
        let mut by_key: HashMap<String, Vec<Uuid>> = HashMap::new();
        for c in thesaurus.concepts.values() {
            for key in c.labels().filter_map(label_key) {
                let list = by_key.entry(key).or_default();
                if !list.contains(&c.id) {
                    list.push(c.id);
                }
            }
        }
        for index in 0..m.keywords.len() {
            let (word, kind) = m.keywords[index].clone();
            let named = label_key(&word).and_then(|k| by_key.get(&k));
            let Some(named) = named else {
                m.insert(&word, Entry { kind, term: None, keyword: Some(index), depth: 0 });
                continue;
            };
            for id in named {
                for (c, depth) in thesaurus.descendants(id) {
                    for label in c.labels() {
                        m.insert(label, Entry { kind, term: Some(c.id), keyword: Some(index), depth });
                    }
                }
            }
        }
        if neutral {
            for c in thesaurus.concepts.values() {
                for label in c.labels() {
                    m.insert(label, Entry { kind: Kind::Neutral, term: Some(c.id), keyword: None, depth: u32::MAX });
                }
            }
        }
        m
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.len() == 1 && self.nodes[0].end.is_none() && self.nodes[0].prefix.is_empty()
    }

    fn insert(&mut self, label: &str, entry: Entry) {
        let Some(p) = pattern(label) else { return };
        let full = if p.prefix { p.words.len() - 1 } else { p.words.len() };
        let mut node = 0;
        for word in &p.words[..full] {
            node = match self.nodes[node].exact.get(word) {
                Some(next) => *next,
                None => {
                    self.nodes.push(Node::default());
                    let next = self.nodes.len() - 1;
                    self.nodes[node].exact.insert(word.clone(), next);
                    next
                }
            };
        }
        let node = &mut self.nodes[node];
        let slot = match p.prefix {
            true => {
                let last = &p.words[full];
                match node.prefix.iter().position(|(w, _)| w == last) {
                    Some(at) => &mut node.prefix[at].1,
                    None => {
                        node.prefix.push((last.clone(), entry));
                        return;
                    }
                }
            }
            false => match &mut node.end {
                Some(slot) => slot,
                None => {
                    node.end = Some(entry);
                    return;
                }
            },
        };
        if entry.beats(slot) {
            *slot = entry;
        }
    }

    /// Alle Treffer, ohne Überlappung; der längste gewinnt, bei gleicher Länge das nähere Schlagwort
    /// und dann Ausschluss vor Einschluss vor neutral.
    pub fn find(&self, text: &str, mode: Mode) -> Vec<Hit> {
        if self.is_empty() {
            return Vec::new();
        }
        let folded = fold(text);
        let words = tokens(&folded.text);
        let gaps: Vec<Gap> = words.windows(2).map(|w| gap(&folded.text[w[0].end..w[1].start])).collect();
        let walk = Walk { m: self, words: &words, gaps: &gaps, mode };
        let mut out = Vec::new();
        let mut i = 0;
        while i < words.len() {
            let mut best: Option<(usize, Entry)> = None;
            walk.step(0, i, &mut best);
            match best {
                Some((last, entry)) => {
                    out.push(Hit {
                        start: folded.spans[words[i].start].0,
                        end: folded.spans[words[last].end - 1].1,
                        term: entry.term,
                        kind: entry.kind.as_str(),
                        keyword: entry.keyword,
                    });
                    i = last + 1;
                }
                None => i += 1,
            }
        }
        out
    }

    pub fn record(&self, title: &str, abstract_text: &str) -> TextHits {
        TextHits { title: self.find(title, Mode::Text), abstract_text: self.find(abstract_text, Mode::Text) }
    }

    /// Welche Schlagwörter in einem Text treffen, als Stellen in [`Matcher::keywords`].
    pub fn keywords_in(&self, text: &str) -> BTreeSet<usize> {
        self.find(text, Mode::Text).into_iter().filter_map(|h| h.keyword).collect()
    }

    /// Stelle des Schlagworts, das ein Wort nennt (gleiche Vergleichsform).
    pub fn keyword_index(&self, word: &str) -> Option<usize> {
        let key = label_key(word)?;
        self.keywords.iter().position(|(k, _)| label_key(k).as_deref() == Some(key.as_str()))
    }
}

struct Walk<'a> {
    m: &'a Matcher,
    words: &'a [Token],
    gaps: &'a [Gap],
    mode: Mode,
}

impl Walk<'_> {
    fn step(&self, node: usize, i: usize, best: &mut Option<(usize, Entry)>) {
        let mut options = vec![(self.words[i].text.clone(), i)];
        if self.mode == Mode::FullText && self.gaps.get(i) == Some(&Gap::Hyphen) {
            options.push((format!("{}{}", self.words[i].text, self.words[i + 1].text), i + 1));
        }
        let n = &self.m.nodes[node];
        for (word, last) in options {
            for (start, entry) in &n.prefix {
                if word.starts_with(start.as_str()) {
                    offer(best, last, *entry);
                }
            }
            let Some(&child) = n.exact.get(&word) else { continue };
            if let Some(entry) = self.m.nodes[child].end {
                offer(best, last, entry);
            }
            if last + 1 < self.words.len() && self.gaps[last] != Gap::Stop {
                self.step(child, last + 1, best);
            }
        }
    }
}

/// Merkt sich einen Treffer, wenn er länger ist oder bei gleicher Länge Vorrang hat.
fn offer(best: &mut Option<(usize, Entry)>, last: usize, entry: Entry) {
    let better = match best {
        None => true,
        Some((l, e)) => last > *l || (last == *l && entry.beats(e)),
    };
    if better {
        *best = Some((last, entry));
    }
}

// ---------------------------------------------------------------- Glossar für Prompt und Bericht

/// Längster Glossar-Block in einem Prompt, in Zeichen.
pub const MAX_GLOSSARY: usize = 6_000;

/// Name eines Thesaurus für Menschen; eingelesene Dateien behalten ihren Namen.
pub fn vocabulary_name(key: &str) -> String {
    match key {
        "mesh" => "MeSH".into(),
        "agrovoc" => "AGROVOC".into(),
        "gemet" => "GEMET".into(),
        other => other.to_string(),
    }
}

impl Thesaurus {
    /// Begriffe, die Schlagwörter der Kriterien erreichen (in deren Reihenfolge), dann alle übrigen nach
    /// Namen.
    pub fn by_relevance(&self, criteria: &Criteria) -> Vec<&Concept> {
        let mut out: Vec<&Concept> = Vec::new();
        let mut seen = BTreeSet::new();
        for keyword in criteria.include_keywords.iter().chain(&criteria.exclude_keywords) {
            for named in self.resolve(keyword) {
                for (c, _) in self.descendants(&named.id) {
                    if seen.insert(c.id) {
                        out.push(c);
                    }
                }
            }
        }
        out.extend(self.sorted().into_iter().filter(|c| !seen.contains(&c.id)));
        out
    }

    /// Begriffe mit Definition oder Synonymen als Text für einen Prompt, höchstens [`MAX_GLOSSARY`]
    /// Zeichen; leer, wenn es nichts zu sagen gibt.
    pub fn glossary_block(&self, criteria: &Criteria) -> String {
        let mut out = String::new();
        for c in self.by_relevance(criteria) {
            if c.definition.trim().is_empty() && c.synonyms.is_empty() {
                continue;
            }
            let mut line = format!("- {}", c.name);
            if !c.synonyms.is_empty() {
                line.push_str(&format!(" ({})", tr!("auch: {}", c.synonyms.join(", "))));
            }
            if !c.definition.trim().is_empty() {
                line.push_str(&format!(": {}", c.definition.split_whitespace().collect::<Vec<_>>().join(" ")));
            }
            if out.chars().count() + line.chars().count() > MAX_GLOSSARY {
                out.push_str(&tr!("- … weitere Begriffe gekürzt"));
                break;
            }
            out.push_str(&line);
            out.push('\n');
        }
        out.trim_end().to_string()
    }

    /// Das Glossar als Markdown für den Bericht.
    pub fn glossary_markdown(&self) -> String {
        let mut out = tr!("# Glossar\n\n");
        out.push_str(&match self.concepts.len() {
            1 => tr!("1 Begriff, Stand {}.\n", &self.changed_at[..self.changed_at.len().min(10)]),
            n => tr!("{} Begriffe, Stand {}.\n", n, &self.changed_at[..self.changed_at.len().min(10)]),
        });
        let names = |ids: &[Uuid]| -> String {
            ids.iter().filter_map(|id| self.concepts.get(id)).map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")
        };
        for c in self.sorted() {
            out.push_str(&format!("\n## {}\n\n", c.name));
            if c.definition.trim().is_empty() {
                out.push_str(&format!("_{}_\n", tr!("Keine Definition hinterlegt.")));
            } else {
                out.push_str(c.definition.trim());
                out.push('\n');
            }
            let mut facts = Vec::new();
            if !c.synonyms.is_empty() {
                facts.push(tr!("Synonyme: {}", c.synonyms.join(", ")));
            }
            if !c.broader.is_empty() {
                facts.push(tr!("Oberbegriffe: {}", names(&c.broader)));
            }
            if !c.narrower.is_empty() {
                facts.push(tr!("Unterbegriffe: {}", names(&c.narrower)));
            }
            if let Some(s) = &c.source {
                let edition = if s.edition.is_empty() { String::new() } else { format!(" ({})", s.edition) };
                let uri = if s.uri.is_empty() { String::new() } else { format!(", <{}>", s.uri) };
                facts.push(tr!("Quelle: {} {}{}{}", vocabulary_name(&s.vocabulary), s.id, edition, uri));
            }
            if !facts.is_empty() {
                out.push('\n');
                for fact in facts {
                    out.push_str(&format!("- {fact}\n"));
                }
            }
        }
        out
    }

    /// Thesauri, aus denen Begriffe stammen, je mit Fassungen und Zahl der Begriffe.
    pub fn vocabularies(&self) -> Vec<(String, Vec<String>, usize)> {
        let mut out: BTreeMap<String, (BTreeSet<String>, usize)> = BTreeMap::new();
        for s in self.concepts.values().filter_map(|c| c.source.as_ref()) {
            let entry = out.entry(vocabulary_name(&s.vocabulary)).or_default();
            if !s.edition.is_empty() {
                entry.0.insert(s.edition.clone());
            }
            entry.1 += 1;
        }
        out.into_iter().map(|(name, (editions, n))| (name, editions.into_iter().collect(), n)).collect()
    }
}

// ---------------------------------------------------------------- Ansichten und Dienst

/// Ein Schlagwort der Kriterien und die Begriffe, die es nennt.
#[derive(Clone, Debug, Serialize)]
pub struct KeywordLink {
    pub keyword: String,
    pub kind: &'static str,
    /// Begriffe, die das Schlagwort beim Namen oder Synonym nennt.
    pub terms: Vec<Uuid>,
    /// Begriffe, die es samt Unterbegriffen erreicht.
    pub n_terms: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct ThesaurusView {
    pub version: i64,
    pub changed_at: String,
    /// Nach Namen geordnet.
    pub concepts: Vec<Concept>,
    /// Schlagwörter der aktuellen Kriterien.
    pub keywords: Vec<KeywordLink>,
    pub can_edit: bool,
}

impl Review {
    pub(crate) fn thesaurus(&self) -> Result<Thesaurus> {
        Ok(Thesaurus::build(&self.store.events_of_types(&THESAURUS_TYPES)?))
    }

    /// Sucher für eine Stufe (mit den Kriterien, mit denen sie geöffnet wurde) oder, ohne Stufe, für
    /// die aktuellen Kriterien.
    pub(crate) fn matcher(&self, stage: Option<&StageState>, neutral: bool) -> Result<Matcher> {
        let state = self.state()?;
        let criteria = match stage {
            Some(stage) => stage_criteria(&state, stage),
            None => Criteria::from_payload(state.criteria.as_ref()),
        };
        Ok(Matcher::new(&self.thesaurus()?, &criteria, neutral))
    }

    pub fn thesaurus_view(&self) -> Result<ThesaurusView> {
        let state = self.state()?;
        let role = require(&state, &self.me.actor_id, &ROLES)?;
        let thesaurus = self.thesaurus()?;
        let criteria = Criteria::from_payload(state.criteria.as_ref());
        let mut keywords = Vec::new();
        for (kind, list) in [(Kind::Include, &criteria.include_keywords), (Kind::Exclude, &criteria.exclude_keywords)] {
            for keyword in list {
                let named = thesaurus.resolve(keyword);
                let reached: BTreeSet<Uuid> =
                    named.iter().flat_map(|c| thesaurus.descendants(&c.id)).map(|(c, _)| c.id).collect();
                keywords.push(KeywordLink {
                    keyword: keyword.clone(),
                    kind: kind.as_str(),
                    terms: named.iter().map(|c| c.id).collect(),
                    n_terms: reached.len(),
                });
            }
        }
        Ok(ThesaurusView {
            version: thesaurus.version,
            changed_at: thesaurus.changed_at.clone(),
            concepts: thesaurus.sorted().into_iter().cloned().collect(),
            keywords,
            can_edit: MANAGE_ROLES.contains(&role),
        })
    }

    /// Ändert das Verzeichnis: `terms` (je `id` oder ohne für einen neuen Begriff, `name`, `synonyms`,
    /// `broader`, `definition`, `source`), `removed` (IDs) und `change_note`. Was sich nicht ändert,
    /// schreibt nichts.
    pub fn change_thesaurus(&self, data: &Value) -> Result<ThesaurusView> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        let current = self.thesaurus()?;
        let mut next = current.concepts.clone();
        let mut removed = Vec::new();
        for raw in data.get("removed").and_then(Value::as_array).into_iter().flatten() {
            let id: Uuid = raw.as_str().and_then(|s| s.parse().ok()).ok_or_else(|| invalid(tr!("Ungültige ID.")))?;
            if next.remove(&id).is_none() {
                return Err(not_found(tr!("Diesen Begriff gibt es nicht.")));
            }
            removed.push(id);
        }
        let mut changed: Vec<Uuid> = Vec::new();
        for term in data.get("terms").and_then(Value::as_array).into_iter().flatten() {
            let concept = concept_from_input(term, &current)?;
            if removed.contains(&concept.id) || changed.contains(&concept.id) {
                return Err(invalid(tr!("Ein Begriff steht zweimal in derselben Änderung.")));
            }
            if current.concepts.get(&concept.id).is_some_and(|c| c.same(&concept)) {
                continue;
            }
            changed.push(concept.id);
            next.insert(concept.id, concept);
        }
        if changed.is_empty() && removed.is_empty() {
            return self.thesaurus_view();
        }
        check_index(&next, &changed)?;
        let note = data.get("change_note").and_then(Value::as_str).unwrap_or_default().trim().to_string();
        if note.chars().count() > MAX_EVIDENCE {
            return Err(invalid(tr!("Die Notiz zur Änderung hat höchstens {} Zeichen.", MAX_EVIDENCE)));
        }
        let terms: Vec<Value> = changed.iter().map(|id| next[id].payload()).collect();
        self.append_thesaurus(current.version, terms, removed, &note)?;
        self.thesaurus_view()
    }

    /// Schreibt eine Änderung, aufgeteilt in Ereignisse zu höchstens [`MAX_TERMS`] Einträgen.
    pub(crate) fn append_thesaurus(
        &self,
        version: i64,
        terms: Vec<Value>,
        removed: Vec<Uuid>,
        note: &str,
    ) -> Result<()> {
        let mut items: Vec<(Option<Value>, Option<Uuid>)> = removed.into_iter().map(|id| (None, Some(id))).collect();
        items.extend(terms.into_iter().map(|t| (Some(t), None)));
        for (k, chunk) in items.chunks(MAX_TERMS).enumerate() {
            let terms: Vec<&Value> = chunk.iter().filter_map(|(t, _)| t.as_ref()).collect();
            let removed: Vec<String> = chunk.iter().filter_map(|(_, r)| r.map(|r| r.to_string())).collect();
            self.append(
                "ThesaurusChanged",
                None,
                json!({"version": version + 1 + k as i64, "terms": terms, "removed": removed, "change_note": note}),
            )?;
        }
        Ok(())
    }

    /// Ein Begriff mit Synonymen, auf Wunsch mit allen Unterbegriffen, als ODER-Block für eine Suchzeile.
    pub fn term_query(&self, id: &Uuid, with_narrower: bool) -> Result<String> {
        require(&self.state()?, &self.me.actor_id, &ROLES)?;
        self.thesaurus()?.or_block(id, with_narrower).ok_or_else(|| not_found(tr!("Diesen Begriff gibt es nicht.")))
    }

    /// Treffer in einzelnen Texten, etwa den Seiten eines Volltexts. Mit Stufe gelten deren Kriterien.
    pub fn find_terms(&self, stage_id: Option<&Uuid>, texts: &[String], mode: Mode) -> Result<Vec<Vec<Hit>>> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &ROLES)?;
        if texts.len() > MAX_TEXTS {
            return Err(invalid(tr!("Höchstens {} Texte auf einmal.", MAX_TEXTS)));
        }
        let stage = stage_id.map(|id| self.stage_state(id)).transpose()?;
        let matcher = self.matcher(stage.as_ref(), true)?;
        Ok(texts.iter().map(|t| matcher.find(t, mode)).collect())
    }
}

fn concept_from_input(term: &Value, current: &Thesaurus) -> Result<Concept> {
    let text = |key: &str| term.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_string();
    let id = match term.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        Some(raw) => raw.parse().map_err(|_| invalid(tr!("Ungültige ID.")))?,
        None => Uuid::new_v4(),
    };
    let name = text("name");
    let Some(name_key) = label_key(&name) else {
        return Err(invalid(tr!("Der Begriff braucht einen Namen mit Buchstaben oder Ziffern.")));
    };
    let too_long = |s: &str| s.chars().count() > MAX_LABEL;
    if too_long(&name) {
        return Err(invalid(tr!("Ein Name hat höchstens {} Zeichen.", MAX_LABEL)));
    }
    // Synonyme als Liste oder je Zeile; Kommas gehören zum Wort (MeSH: „Pain, Postoperative“).
    let raw: Vec<String> = match term.get("synonyms") {
        Some(Value::String(s)) => s.lines().map(str::to_string).collect(),
        other => texts(other),
    };
    let mut keys = BTreeSet::from([name_key]);
    let mut synonyms = Vec::new();
    for s in raw.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        if too_long(s) {
            return Err(invalid(tr!("Ein Synonym hat höchstens {} Zeichen.", MAX_LABEL)));
        }
        let Some(key) = label_key(s) else { continue };
        if keys.insert(key) {
            synonyms.push(s.to_string());
        }
    }
    if synonyms.len() > MAX_SYNONYMS {
        return Err(invalid(tr!("Ein Begriff hat höchstens {} Synonyme.", MAX_SYNONYMS)));
    }
    let mut broader = Vec::new();
    for parent in ids(term.get("broader")) {
        if parent != id && !broader.contains(&parent) {
            broader.push(parent);
        }
    }
    if broader.len() > MAX_BROADER {
        return Err(invalid(tr!("Ein Begriff hat höchstens {} Oberbegriffe.", MAX_BROADER)));
    }
    let definition = text("definition");
    if definition.chars().count() > MAX_RATIONALE {
        return Err(invalid(tr!("Eine Definition hat höchstens {} Zeichen.", MAX_RATIONALE)));
    }
    let source = match term.get("source") {
        None => current.concepts.get(&id).and_then(|c| c.source.clone()),
        Some(value) => source_of(Some(value)),
    };
    if let Some(s) = &source {
        if [&s.vocabulary, &s.id, &s.edition, &s.uri].iter().any(|v| too_long(v)) {
            return Err(invalid(tr!("Die Angaben zur Quelle haben je höchstens {} Zeichen.", MAX_LABEL)));
        }
    }
    Ok(Concept { id, name, synonyms, broader, narrower: Vec::new(), definition, source, changed_at: String::new() })
}

/// Regeln für das ganze Verzeichnis nach einer Änderung: Oberbegriffe gibt es, kein Kreis, Namen
/// eindeutig, Obergrenze.
pub(crate) fn check_index(next: &BTreeMap<Uuid, Concept>, changed: &[Uuid]) -> Result<()> {
    if next.len() > MAX_CONCEPTS {
        return Err(invalid(tr!("Das Verzeichnis hat höchstens {} Begriffe.", MAX_CONCEPTS)));
    }
    let edges: BTreeMap<Uuid, Vec<Uuid>> = next.values().map(|c| (c.id, c.broader.clone())).collect();
    for id in changed {
        let c = &next[id];
        for parent in &c.broader {
            if !next.contains_key(parent) {
                return Err(invalid(tr!("Den Oberbegriff von „{}“ gibt es nicht.", c.name)));
            }
            if reaches(&edges, parent, id) {
                return Err(invalid(tr!("„{}“ kann nicht unter sich selbst stehen.", c.name)));
            }
        }
    }
    let mut names: HashMap<String, &Concept> = HashMap::new();
    for c in next.values() {
        if let Some(other) = label_key(&c.name).and_then(|k| names.insert(k, c)) {
            let name = if changed.contains(&c.id) { &c.name } else { &other.name };
            return Err(conflict(tr!("Den Begriff „{}“ gibt es schon.", name)));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn concept(name: &str, synonyms: &[&str], broader: &[Uuid]) -> Concept {
        Concept {
            id: Uuid::new_v4(),
            name: name.into(),
            synonyms: synonyms.iter().map(|s| s.to_string()).collect(),
            broader: broader.to_vec(),
            narrower: Vec::new(),
            definition: String::new(),
            source: None,
            changed_at: String::new(),
        }
    }

    fn thesaurus(concepts: Vec<Concept>) -> Thesaurus {
        let mut t = Thesaurus { concepts: concepts.into_iter().map(|c| (c.id, c)).collect(), ..Default::default() };
        t.link();
        t
    }

    fn criteria(include: &[&str], exclude: &[&str]) -> Criteria {
        Criteria {
            include_keywords: include.iter().map(|s| s.to_string()).collect(),
            exclude_keywords: exclude.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    fn found(text: &str, hits: &[Hit]) -> Vec<(String, &'static str)> {
        let units: Vec<u16> = text.encode_utf16().collect();
        hits.iter().map(|h| (String::from_utf16_lossy(&units[h.start..h.end]), h.kind)).collect::<Vec<_>>()
    }

    #[test]
    fn folding_keeps_utf16_positions() {
        let f = fold("Straße Ärzte ﬁt 😀x\u{AD}y");
        assert_eq!(f.text.iter().collect::<String>(), "strasse arzte fit 😀xy");
        // „ss“ zeigt beide Male auf das „ß“, das Emoji zählt zwei Einheiten
        assert_eq!((f.spans[4], f.spans[5]), ((4, 5), (4, 5)));
        let x = f.text.iter().position(|c| *c == 'x').unwrap();
        assert_eq!(f.spans[x], (18, 19));
        assert_eq!(label_key("  Schmerz,  Chronisch "), Some("schmerz chronisch".into()));
        assert_eq!(label_key("Therap*"), Some("therap*".into()));
        assert_eq!(label_key(" - "), None);
    }

    #[test]
    fn whole_words_truncation_and_multi_word_terms() {
        let m =
            Matcher::new(&Thesaurus::default(), &criteria(&["app", "therap*", "low back pain"], &["review"]), false);
        let text = "Application of an app-based therapy for low-back\npain: a Review of reviews";
        assert_eq!(
            found(text, &m.find(text, Mode::Text)),
            [
                ("app".into(), "include"),
                ("therapy".into(), "include"),
                ("low-back\npain".into(), "include"),
                ("Review".into(), "exclude")
            ]
        );
        // Satzzeichen unterbrechen einen Begriff aus mehreren Wörtern
        assert!(m.find("low back. Pain", Mode::Text).is_empty());
        assert_eq!(m.keywords_in("app review"), BTreeSet::from([0, 3]));
        assert_eq!(m.keyword_index("Low  Back-Pain"), Some(2));
    }

    #[test]
    fn longest_match_wins_and_exclude_beats_include() {
        let m = Matcher::new(&Thesaurus::default(), &criteria(&["back pain", "pain"], &["pain", "chronic"]), false);
        let text = "chronic back pain and pain";
        assert_eq!(
            found(text, &m.find(text, Mode::Text)),
            [("chronic".into(), "exclude"), ("back pain".into(), "include"), ("pain".into(), "exclude")]
        );
    }

    #[test]
    fn keywords_pull_in_synonyms_and_narrower_terms() {
        let pain = concept("Schmerz", &["pain", "dolor*"], &[]);
        let headache = concept("Kopfschmerz", &["headache"], &[pain.id]);
        let migraine = concept("Migräne", &["migraine"], &[headache.id]);
        let other = concept("Telemedizin", &["telehealth"], &[]);
        let (pain_id, migraine_id, other_id) = (pain.id, migraine.id, other.id);
        let t = thesaurus(vec![pain, headache, migraine, other]);
        // Das Ausschluss-Schlagwort „migraine“ ist näher als „pain“ zwei Stufen darüber.
        let m = Matcher::new(&t, &criteria(&["PAIN"], &["migraine"]), true);
        let text = "Dolores, headache and Migräne via telehealth";
        let hits = m.find(text, Mode::Text);
        assert_eq!(
            found(text, &hits),
            [
                ("Dolores".into(), "include"),
                ("headache".into(), "include"),
                ("Migräne".into(), "exclude"),
                ("telehealth".into(), "neutral")
            ]
        );
        assert_eq!(hits[0].term, Some(pain_id));
        assert_eq!((hits[2].term, hits[3].term, hits[3].keyword), (Some(migraine_id), Some(other_id), None));
        // Ohne neutrale Begriffe bleibt nur, was ein Schlagwort erreicht.
        assert_eq!(Matcher::new(&t, &criteria(&["pain"], &[]), false).find(text, Mode::Text).len(), 3);
        assert_eq!(t.resolve("schmerz").len(), 1);
        assert_eq!(t.descendants(&pain_id).len(), 3);
    }

    #[test]
    fn hyphenated_line_breaks_in_full_texts() {
        let m = Matcher::new(&Thesaurus::default(), &criteria(&["screening", "evidence based"], &[]), false);
        let text = "screen-\ning and evidence-\nbased";
        assert!(m.find(text, Mode::Text).iter().all(|h| h.keyword == Some(1)));
        assert_eq!(
            found(text, &m.find(text, Mode::FullText)),
            [("screen-\ning".into(), "include"), ("evidence-\nbased".into(), "include")]
        );
    }

    #[test]
    fn cycles_and_unknown_parents_are_dropped() {
        let mut a = concept("A", &[], &[]);
        let b = concept("B", &[], &[a.id]);
        a.broader = vec![b.id, Uuid::new_v4()];
        let (a_id, b_id) = (a.id, b.id);
        let t = thesaurus(vec![a, b]);
        // Genau eine der beiden Kanten bleibt, unabhängig von der Reihenfolge der Eingabe.
        let edges = t.concepts[&a_id].broader.len() + t.concepts[&b_id].broader.len();
        assert_eq!(edges, 1);
        assert!(t.descendants(&a_id).len() + t.descendants(&b_id).len() == 3);
    }

    #[test]
    fn or_block_quotes_phrases_and_keeps_truncation() {
        let pain = concept("Pain", &["dolor*", "Pain, Postoperative"], &[]);
        let child = concept("Headache", &[], &[pain.id]);
        let id = pain.id;
        let t = thesaurus(vec![pain, child]);
        assert_eq!(t.or_block(&id, false).unwrap(), "(Pain OR dolor* OR \"Pain, Postoperative\")");
        assert!(t.or_block(&id, true).unwrap().ends_with(" OR Headache)"));
        assert_eq!(t.or_block(&Uuid::new_v4(), true), None);
    }
}
