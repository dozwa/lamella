//! Nutzungszahlen für den Hersteller, nur mit Einwilligung und in drei getrennten Stufen: ein Lebenszeichen bei
//! jedem Start, die Zahlen einer Sitzung beim Schließen und, ebenfalls beim Schließen, wie oft welche Funktion
//! benutzt wurde. Jede Stufe ist eine eigene Entscheidung; keine folgt aus einer anderen.
//!
//! Gesendet werden genau die Nachrichten aus [`start_message`], [`session_message`] und [`features_message`], an
//! den Nutzungsdienst des Herstellers (das Repository `cowriting-server`, eine Instanz je Produkt; er nimmt
//! dieselben Nachrichten wie QuesKats Editor an, nur zählt eine Sitzung Lamellas Entscheidungen statt Wörter).
//! Die Nummer der Installation ist eine Zufallszahl, erzeugt bei der ersten Einwilligung und gelöscht, wenn
//! keine mehr besteht; sie ist aus nichts über die Person oder den Rechner abgeleitet. Einwilligungen, Nummer und
//! Zahlen, die noch auf das Senden warten, stehen in `usage.json` im Datenordner, nie in einem Review oder Paket.
//! Gezählt wird im Speicher ([`Counted`]): Zahlen und Namen aus [`FEATURES`], nie ein Text.
//!
//! Unterwegs ist jede Nachricht versiegelt ([`seal`]): verschlüsselt für einen öffentlichen Schlüssel des
//! Dienstes, so dass auch der Proxy vor dem Server (Cloudflare) sie nicht lesen kann. Das verbirgt nicht, dass
//! gesendet wurde, wann und von welcher Internetadresse.
//!
//! Die App fragt nicht und sendet nicht, solange keine Adresse ([`SERVER`]) und kein Schlüssel ([`KEY`])
//! eingetragen sind oder die Datenschutzerklärung noch Lücken (`[[…]]`) hat, und eine Dev-Version nie.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use crypto_box::aead::OsRng;
use crypto_box::PublicKey;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{Manager, State};

use crate::AppState;

/// Wohin die Zahlen gehen. Leer: Die App fragt nicht und sendet nichts.
pub const SERVER: &str = "https://usage-lamella.dorianzwanzig.de/usage";

/// Ein öffentlicher Schlüssel des Dienstes und sein Name in einer versiegelten Nachricht.
pub struct Key {
    /// Die ersten 16 Hex-Ziffern des SHA-256 des öffentlichen Schlüssels.
    pub id: &'static str,
    /// Die 32 Bytes des Schlüssels in Base64, wie `usage-server keygen` sie ausgibt.
    pub public: &'static str,
}

/// Der Schlüssel, für den diese Version versiegelt. Ein neuer kommt mit einer neuen Version; der Dienst öffnet
/// weiter Nachrichten für den alten, solange ältere Versionen senden.
pub const KEY: Key = Key { id: "4d0389abb837cb21", public: "lFW10ffxc5D69T9EwuPQk8Ci0JiAKH2+AEtQ6Qx3Jx0=" };

/// Adresse eines Probelaufs auf diesem Rechner; dort gilt nur `127.0.0.1` oder `localhost`.
const TRIAL: &str = "ORT_USAGE_SERVER";
/// Öffentlicher Schlüssel für den Probelauf (Base64), nur zusammen mit [`TRIAL`].
const TRIAL_KEY: &str = "ORT_USAGE_KEY";

/// Die Größen, auf die eine Nachricht vor dem Versiegeln mit Leerzeichen aufgefüllt wird: Ihre Länge sagt so wenig.
const SIZES: [usize; 4] = [512, 1024, 2048, 4096];

const STATE_FILE: &str = "usage.json";
const STATEMENT_DE: &str = include_str!("../../../docs/DATENSCHUTZ.md");
const STATEMENT_EN: &str = include_str!("../../../docs/PRIVACY.md");

/// Wie viele Stufen die Frage hat: Lebenszeichen, Zahlen einer Sitzung, benutzte Funktionen. Wer gefragt wurde,
/// als es weniger waren (0.5.4: nur das Lebenszeichen), wird einmal neu gefragt.
pub const ASKED_FOR: u64 = 3;

type Res<T> = Result<T, String>;

/// Die Datenschutzerklärung, deutsch oder englisch.
pub fn statement(german: bool) -> &'static str {
    if german {
        STATEMENT_DE
    } else {
        STATEMENT_EN
    }
}

/// Eine Erklärung mit einer noch offenen Stelle (`[[…]]`) ist ein Entwurf: Niemand wird gebeten, ihr zuzustimmen.
pub fn is_complete(statement: &str) -> bool {
    !statement.contains("[[")
}

/// Wohin gesendet wird und mit welchem Schlüssel, wenn überhaupt. `trial` und `trial_key` sind Adresse und
/// Schlüssel eines Probelaufs auf diesem Rechner.
pub fn target(trial: Option<&str>, trial_key: Option<&str>, version: &str) -> Option<(String, PublicKey)> {
    match trial.map(str::trim) {
        Some(address) if address.starts_with("http://127.0.0.1:") || address.starts_with("http://localhost:") => {
            Some((address.to_string(), public_key(trial_key.unwrap_or(KEY.public))?))
        }
        Some(_) => None,
        None if !version.ends_with("-dev")
            && !SERVER.is_empty()
            && !KEY.id.is_empty()
            && is_complete(STATEMENT_DE)
            && is_complete(STATEMENT_EN) =>
        {
            Some((SERVER.to_string(), public_key(KEY.public)?))
        }
        None => None,
    }
}

fn target_here() -> Option<(String, PublicKey)> {
    let trial = std::env::var(TRIAL).ok();
    let trial_key = std::env::var(TRIAL_KEY).ok();
    target(trial.as_deref(), trial_key.as_deref(), env!("CARGO_PKG_VERSION"))
}

fn public_key(base64: &str) -> Option<PublicKey> {
    let bytes = BASE64.decode(base64.trim()).ok()?;
    PublicKey::from_slice(&bytes).ok()
}

/// Der Name eines öffentlichen Schlüssels in einer versiegelten Nachricht.
pub fn key_id(public: &PublicKey) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(public.as_bytes()).iter().take(8).map(|byte| format!("{byte:02x}")).collect()
}

/// Die Art des Systems, etwa „macos aarch64“ oder „windows x86_64“: keine Version, kein Name des Rechners.
pub fn system() -> String {
    format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
}

/// Die Funktionen, deren Benutzung gezählt wird, unter Lamellas eigenen Namen. Was nicht auf dieser Liste steht,
/// wird nie gezählt oder gesendet. `tab:` ist ein Bereich eines Reviews oder eine Seite, die gezeigt wurde
/// (gemeldet von der Oberfläche, `Usage.tsx`), `look:` eine eingeschaltete Ansicht, `did:` ein Befehl der
/// Oberfläche, der aufgerufen wurde (sein Name in camelCase, gezählt in [`called`]).
pub const FEATURES: &[&str] = &[
    "tab:home",
    "tab:archive",
    "tab:newReview",
    "tab:programSettings",
    "tab:setup",
    "tab:stage",
    "tab:screening",
    "tab:formStage",
    "tab:formEntry",
    "tab:overview",
    "tab:criteria",
    "tab:thesaurus",
    "tab:registration",
    "tab:search",
    "tab:imports",
    "tab:fulltext",
    "tab:sources",
    "tab:forms",
    "tab:report",
    "tab:guidance",
    "tab:members",
    "tab:exchange",
    "tab:proof",
    "tab:settings",
    "look:focus",
    "did:reviewCreate",
    "did:demoCreate",
    "did:learnStart",
    "did:learnEnd",
    "did:learnPartnerAnswer",
    "did:reviewDelete",
    "did:memberAdd",
    "did:criteriaPublish",
    "did:thesaurusChange",
    "did:thesauriDownload",
    "did:thesauriAdopt",
    "did:recordsImport",
    "did:searchPublish",
    "did:duplicatesResolve",
    "did:duplicatesRulesSet",
    "did:timestampNow",
    "did:retractionsCheck",
    "did:fulltextFolderSet",
    "did:fulltextAssign",
    "did:fulltextLinksRead",
    "did:fulltextLinksCopy",
    "did:libraryLink",
    "did:libraryImport",
    "did:zoteroImport",
    "did:recordAdd",
    "did:fulltextFilesExport",
    "did:fulltextFilesImport",
    "did:recordsMatch",
    "did:votesImport",
    "did:votesCarry",
    "did:aiScreeningImport",
    "did:rankingSet",
    "did:rankingEmbed",
    "did:rankingPrior",
    "did:rulesSet",
    "did:zoteroLink",
    "did:stageOpen",
    "did:subsetsDefine",
    "did:subsetsDistribute",
    "did:voteCast",
    "did:recordFlag",
    "did:consensusRecord",
    "did:stageUnblind",
    "did:stageClose",
    "did:gateOverride",
    "did:stageExport",
    "did:studyLink",
    "did:sourceTypeSet",
    "did:reportExport",
    "did:reportExportPng",
    "did:publicationExport",
    "did:protocolRegister",
    "did:registrationAnswer",
    "did:registrationImport",
    "did:registrationExport",
    "did:formPublish",
    "did:formValue",
    "did:formComplete",
    "did:formConsensus",
    "did:formExport",
    "did:packageExport",
    "did:returnExport",
    "did:bundleImport",
    "did:sharedFolderSet",
    "did:sharedSync",
    "did:chainVerify",
    "did:feedbackOpen",
    "did:linkOpen",
    "did:highlightAdd",
    "did:aiSuggest",
    "did:aiExtract",
    "did:aiExtractApply",
    "did:aiTest",
    "did:identityBackup",
    "did:identityRestore",
    "did:updateCheck",
    "did:updateInstall",
    "did:languageSet",
];

/// Was die App zählt, solange sie offen ist. Nur Zahlen und Lamellas eigene Namen.
#[derive(Debug)]
pub struct Counted {
    started: Instant,
    /// Anfragen an eine KI: Art des Anbieters → Modell → wie viele.
    requests: BTreeMap<String, BTreeMap<String, u64>>,
    /// Die geöffneten Reviews, um sie zu zählen; nie gesendet.
    reviews: BTreeSet<String>,
    /// Stimmen und Konsense.
    decisions: u64,
    /// Wie oft jede Funktion der Liste benutzt wurde.
    used: BTreeMap<String, u64>,
}

impl Default for Counted {
    fn default() -> Self {
        Counted {
            started: Instant::now(),
            requests: BTreeMap::new(),
            reviews: BTreeSet::new(),
            decisions: 0,
            used: BTreeMap::new(),
        }
    }
}

impl Counted {
    /// Eine Funktion wurde benutzt. Ein Name, der nicht auf der Liste steht, wird nicht gezählt.
    pub fn used(&mut self, name: &str) {
        if let Some(known) = FEATURES.iter().find(|known| **known == name) {
            *self.used.entry((*known).to_string()).or_default() += 1;
        }
    }

    /// Eine Anfrage ging an eine KI. Die Adresse ist nicht Teil davon, nur die Art des Anbieters ([`provider`]).
    pub fn request(&mut self, url: &str, model: &str) {
        let model: String = model.trim().chars().filter(|c| !c.is_control()).take(120).collect();
        let model = if model.is_empty() { "?".to_string() } else { model };
        *self.requests.entry(provider(url).to_string()).or_default().entry(model).or_default() += 1;
    }

    /// Ein Review wurde geöffnet; gezählt wird nur, wie viele verschiedene.
    pub fn opened(&mut self, review_id: &str) {
        self.reviews.insert(review_id.to_string());
    }

    /// Eine Stimme oder ein Konsens.
    pub fn decided(&mut self) {
        self.decisions += 1;
    }

    fn minutes(&self) -> u64 {
        self.started.elapsed().as_secs() / 60
    }
}

/// Die Art des Anbieters zu einer Adresse, ohne die Adresse selbst: ein bekannter Dienst beim Namen, eine KI auf
/// diesem Rechner als „local“, alles andere als „other“.
pub fn provider(url: &str) -> &'static str {
    let host = url.split("://").nth(1).unwrap_or(url).split(['/', '?']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or(host);
    let name = if host.starts_with('[') {
        host.split(']').next().unwrap_or(host).trim_start_matches('[')
    } else {
        host.split(':').next().unwrap_or(host)
    }
    .to_ascii_lowercase();
    let is = |domain: &str| name == domain || name.ends_with(&format!(".{domain}"));
    if name == "localhost" || name == "::1" || name.starts_with("127.") || name.ends_with(".local") {
        "local"
    } else if is("openai.com") {
        "openai"
    } else if is("anthropic.com") {
        "anthropic"
    } else if is("openrouter.ai") {
        "openrouter"
    } else if is("mistral.ai") {
        "mistral"
    } else if is("googleapis.com") {
        "google"
    } else if is("azure.com") {
        "azure"
    } else if is("groq.com") {
        "groq"
    } else if is("deepseek.com") {
        "deepseek"
    } else {
        "other"
    }
}

/// Wer sendet: die Nummer der Installation, die Version der App und die Art des Systems.
#[derive(Debug, Clone)]
pub struct Sender {
    pub installation: String,
    pub version: String,
    pub system: String,
}

impl Sender {
    fn here(installation: &str) -> Sender {
        Sender { installation: installation.to_string(), version: env!("CARGO_PKG_VERSION").into(), system: system() }
    }
}

/// Das Lebenszeichen, genau so, wie es gesendet wird.
pub fn start_message(sender: &Sender) -> Value {
    json!({ "kind": "start", "installation": sender.installation, "version": sender.version, "system": sender.system })
}

/// Die Zahlen einer Sitzung, genau so, wie sie gesendet werden.
pub fn session_message(sender: &Sender, counted: &Counted) -> Value {
    json!({
        "kind": "session",
        "installation": sender.installation,
        "version": sender.version,
        "system": sender.system,
        "minutes": counted.minutes(),
        "aiRequests": counted.requests.values().flat_map(BTreeMap::values).sum::<u64>(),
        "aiRequestsBy": counted.requests,
        "documents": counted.reviews.len(),
        "decisions": counted.decisions,
    })
}

/// Die benutzten Funktionen, genau so, wie sie gesendet werden: Namen aus [`FEATURES`] und wie oft.
pub fn features_message(sender: &Sender, used: &BTreeMap<String, u64>) -> Value {
    json!({ "kind": "features", "installation": sender.installation, "version": sender.version, "system": sender.system, "used": used })
}

/// Versiegelt eine Nachricht für einen öffentlichen Schlüssel (Sealed Box wie in libsodium: X25519,
/// XSalsa20-Poly1305). Eine Nachricht, die länger ist als die größte feste Größe, wird nicht versiegelt.
pub fn seal(message: &Value, public: &PublicKey) -> Res<Value> {
    let mut filled = message.to_string().into_bytes();
    let size = SIZES.into_iter().find(|size| filled.len() <= *size).ok_or("Die Nachricht ist zu lang.")?;
    filled.resize(size, b' ');
    let sealed = public.seal(&mut OsRng, &filled).map_err(|_| "Die Nachricht ließ sich nicht versiegeln.")?;
    Ok(json!({ "v": 1, "key": key_id(public), "sealed": BASE64.encode(sealed) }))
}

/// Die drei Einwilligungen, jede für sich.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Consents {
    /// Lebenszeichen bei jedem Start.
    pub ping: bool,
    /// Zahlen jeder Sitzung, beim Schließen.
    pub figures: bool,
    /// Welche Funktionen benutzt werden, beim Schließen.
    pub features: bool,
}

impl Consents {
    fn any(self) -> bool {
        self.ping || self.figures || self.features
    }
}

/// Liest und schreibt `usage.json`; ein Schloss, damit Start, Schließen und Einstellungen sich nicht überschreiben.
static FILE: Mutex<()> = Mutex::new(());

fn read(data_dir: &Path) -> Value {
    std::fs::read_to_string(data_dir.join(STATE_FILE))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn write(data_dir: &Path, state: &Value) -> Res<()> {
    std::fs::write(data_dir.join(STATE_FILE), state.to_string())
        .map_err(|e| ort_core::tr!("Die Entscheidung ließ sich nicht speichern: {}", e))
}

/// Die Einwilligungen, wie sie gelten. Eine Datei aus 0.5.4 kennt nur die Nummer: Mit ihr bestand das Lebenszeichen.
pub fn consents(data_dir: &Path) -> Consents {
    let state = read(data_dir);
    let flag = |name: &str| state[name].as_bool().unwrap_or(false);
    Consents {
        ping: state["ping"].as_bool().unwrap_or_else(|| installation_in(&state).is_some()),
        figures: flag("figures"),
        features: flag("features"),
    }
}

/// Ob die Person mit allen Stufen, die es jetzt gibt, schon gefragt wurde; dann fragt kein Dialog mehr.
pub fn was_asked(data_dir: &Path) -> bool {
    let state = read(data_dir);
    state["asked"] == json!(true) && state["askedFor"].as_u64().unwrap_or(1) >= ASKED_FOR
}

fn installation_in(state: &Value) -> Option<String> {
    state["installation"].as_str().filter(|id| !id.is_empty()).map(String::from)
}

/// Die Nummer der Installation, solange eine Einwilligung besteht.
pub fn installation(data_dir: &Path) -> Option<String> {
    installation_in(&read(data_dir))
}

/// Was die Person entschieden hat, gilt ab jetzt. Eine Einwilligung erzeugt die Nummer, wenn es keine gibt;
/// ohne jede Einwilligung wird sie gelöscht, und Zahlen, die noch warteten, fallen mit ihrer Einwilligung weg.
/// Gibt zurück, ob das Lebenszeichen damit neu eingewilligt ist.
pub fn decide(data_dir: &Path, chosen: Consents, new_id: &dyn Fn() -> String) -> Res<bool> {
    let _file = FILE.lock().map_err(|e| e.to_string())?;
    let before = consents(data_dir);
    let mut state = read(data_dir);
    let fields = state.as_object_mut().ok_or("usage.json")?;
    fields.insert("asked".into(), json!(true));
    fields.insert("askedFor".into(), json!(ASKED_FOR));
    fields.insert("ping".into(), json!(chosen.ping));
    fields.insert("figures".into(), json!(chosen.figures));
    fields.insert("features".into(), json!(chosen.features));
    if chosen.any() {
        if installation_in(&Value::Object(fields.clone())).is_none() {
            fields.insert("installation".into(), json!(new_id()));
        }
    } else {
        fields.remove("installation");
    }
    if !chosen.figures {
        fields.remove("waiting");
    }
    if !chosen.features {
        fields.remove("waitingFeatures");
    }
    write(data_dir, &state)?;
    Ok(chosen.ping && !before.ping)
}

/// Eine neue Nummer der Installation: 32 zufällige Hex-Ziffern.
fn new_installation() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// Legt Zahlen beiseite, die nicht gesendet werden konnten: Sie warten auf den nächsten Start. Benutzte
/// Funktionen werden zu denen gezählt, die schon warten; von den Sitzungen wartet nur die letzte.
fn keep_waiting(data_dir: &Path, message: &Value) {
    let Ok(_file) = FILE.lock() else { return };
    let mut state = read(data_dir);
    let Some(fields) = state.as_object_mut() else { return };
    if message["kind"] == "features" {
        let mut used: BTreeMap<String, u64> = fields
            .get("waitingFeatures")
            .and_then(|w| w["used"].as_object())
            .into_iter()
            .flatten()
            .filter_map(|(name, count)| Some((name.clone(), count.as_u64()?)))
            .collect();
        for (name, count) in message["used"].as_object().into_iter().flatten() {
            *used.entry(name.clone()).or_default() += count.as_u64().unwrap_or(0);
        }
        let mut waiting = message.clone();
        waiting["used"] = json!(used);
        fields.insert("waitingFeatures".into(), waiting);
    } else {
        fields.insert("waiting".into(), message.clone());
    }
    let _ = write(data_dir, &state);
}

/// Die wartenden Zahlen einer Art, aus der Datei genommen.
fn take_waiting(data_dir: &Path, name: &str) -> Option<Value> {
    let _file = FILE.lock().ok()?;
    let mut state = read(data_dir);
    let waiting = state.as_object_mut()?.remove(name)?;
    write(data_dir, &state).ok()?;
    Some(waiting).filter(Value::is_object)
}

/// Gibt die Nachricht versiegelt an den Dienst. Wartet höchstens einige Sekunden.
pub fn send(server: &str, key: &PublicKey, message: &Value) -> Res<()> {
    send_within(server, key, message, Duration::from_secs(4))
}

fn send_within(server: &str, key: &PublicKey, message: &Value, patience: Duration) -> Res<()> {
    let sealed = seal(message, key)?;
    let agent = ureq::AgentBuilder::new().timeout(patience).build();
    agent
        .post(server)
        .set("User-Agent", "open-review-tool")
        .set("Content-Type", "application/json")
        .send_string(&sealed.to_string())
        .map(|_| ())
        .map_err(|e| match e {
            ureq::Error::Status(code, _) => format!("Der Dienst antwortet mit {code}."),
            ureq::Error::Transport(_) => "Der Dienst ist nicht erreichbar.".to_string(),
        })
}

/// Beim Start, im Hintergrund: das Lebenszeichen, wenn eingewilligt, und was beim letzten Schließen nicht
/// gesendet werden konnte. Ein Lebenszeichen, das nicht ankommt, wird nicht nachgeholt.
pub fn at_start(data_dir: &Path) {
    let Some((server, key)) = target_here() else { return };
    let Some(installation) = installation(data_dir) else { return };
    let consents = consents(data_dir);
    let data_dir = data_dir.to_path_buf();
    std::thread::spawn(move || {
        if consents.ping {
            let _ = send(&server, &key, &start_message(&Sender::here(&installation)));
        }
        for (name, agreed) in [("waiting", consents.figures), ("waitingFeatures", consents.features)] {
            if let Some(waiting) = take_waiting(&data_dir, name).filter(|_| agreed) {
                if send(&server, &key, &waiting).is_err() {
                    keep_waiting(&data_dir, &waiting);
                }
            }
        }
    });
}

/// Beim Schließen: die Zahlen der Sitzung und die benutzten Funktionen, jeweils nur mit ihrer Einwilligung.
/// Was nicht ankommt, wartet auf den nächsten Start.
pub fn at_exit(data_dir: &Path, counted: &Counted) {
    let Some((server, key)) = target_here() else { return };
    let Some(installation) = installation(data_dir) else { return };
    let consents = consents(data_dir);
    let sender = Sender::here(&installation);
    let mut messages = Vec::new();
    if consents.figures {
        messages.push(session_message(&sender, counted));
    }
    if consents.features && !counted.used.is_empty() {
        messages.push(features_message(&sender, &counted.used));
    }
    // Das Schließen wartet auf alle Nachrichten zusammen nur kurz; was nicht mehr hinausgeht, wartet auf den
    // nächsten Start.
    let until = std::time::Instant::now() + AT_EXIT;
    for message in messages {
        let left = until.saturating_duration_since(std::time::Instant::now());
        if left < Duration::from_millis(200) || send_within(&server, &key, &message, left).is_err() {
            keep_waiting(data_dir, &message);
        }
    }
}

/// So lange hält das Senden der Zahlen das Schließen der App höchstens auf.
const AT_EXIT: Duration = Duration::from_secs(2);

/// Ein Befehl der Oberfläche wurde aufgerufen: Steht er auf der Liste, wird er gezählt.
pub fn called(app: &tauri::AppHandle<impl tauri::Runtime>, command: &str) {
    let Some(state) = app.try_state::<AppState>() else { return };
    let mut name = String::from("did:");
    let mut upper = false;
    for c in command.chars() {
        if c == '_' {
            upper = true;
        } else if upper {
            name.extend(c.to_uppercase());
            upper = false;
        } else {
            name.push(c);
        }
    }
    if let Ok(mut counted) = state.counted.lock() {
        counted.used(&name);
    };
}

/// Was die Einstellungen und die Frage zeigen.
#[derive(Serialize)]
pub struct Usage {
    /// Diese Version kann senden: Es gibt einen Dienst, und die Erklärung ist vollständig.
    pub offered: bool,
    /// Schon gefragt, mit allen Stufen, die es jetzt gibt.
    pub asked: bool,
    pub consents: Consents,
    /// Die Nummer der Installation; leer ohne Einwilligung.
    pub installation: String,
    /// Die drei Nachrichten, wie sie jetzt gesendet würden (ohne Einwilligung mit einer Beispielnummer):
    /// beim Start, beim Schließen die Sitzung bisher, beim Schließen die benutzten Funktionen bisher.
    pub messages: [String; 3],
}

fn usage(data_dir: &Path, counted: &Counted) -> Usage {
    let installation = installation(data_dir);
    let sender = Sender::here(&installation.clone().unwrap_or_else(|| "0".repeat(32)));
    let pretty = |message: Value| serde_json::to_string_pretty(&message).unwrap_or_default();
    Usage {
        offered: target_here().is_some(),
        asked: was_asked(data_dir),
        consents: consents(data_dir),
        installation: installation.unwrap_or_default(),
        messages: [
            pretty(start_message(&sender)),
            pretty(session_message(&sender, counted)),
            pretty(features_message(&sender, &counted.used)),
        ],
    }
}

#[tauri::command]
pub async fn usage_get(state: State<'_, AppState>) -> Res<Usage> {
    let counted = state.counted.lock().map_err(|e| e.to_string())?;
    Ok(usage(&state.data_dir, &counted))
}

/// Die drei Entscheidungen. Ein neues Ja zum Lebenszeichen sendet gleich für diesen Start.
#[tauri::command]
pub async fn usage_decide(state: State<'_, AppState>, consents: Consents) -> Res<Usage> {
    if decide(&state.data_dir, consents, &new_installation)? {
        if let (Some(installation), Some((server, key))) = (installation(&state.data_dir), target_here()) {
            let message = start_message(&Sender::here(&installation));
            std::thread::spawn(move || {
                let _ = send(&server, &key, &message);
            });
        }
    }
    let counted = state.counted.lock().map_err(|e| e.to_string())?;
    Ok(usage(&state.data_dir, &counted))
}

/// Die Oberfläche meldet einen gezeigten Bereich oder eine eingeschaltete Ansicht (`tab:…`, `look:…`).
#[tauri::command]
pub async fn usage_seen(state: State<'_, AppState>, name: String) -> Res<()> {
    if name.starts_with("tab:") || name.starts_with("look:") {
        state.counted.lock().map_err(|e| e.to_string())?.used(&name);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crypto_box::SecretKey;

    fn dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("lamella-usage-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sender() -> Sender {
        Sender { installation: "0123456789abcdef0123456789abcdef".into(), version: "0.5.5".into(), system: system() }
    }

    fn names(message: &Value) -> Vec<&str> {
        let mut names: Vec<&str> = message.as_object().unwrap().keys().map(String::as_str).collect();
        names.sort();
        names
    }

    #[test]
    fn only_a_released_version_sends_and_trials_stay_on_this_computer() {
        // Eine veröffentlichte Version sendet an den Dienst des Herstellers, eine Dev-Version nie.
        let (server, key) = target(None, None, "0.5.4").expect("Dienst, Schlüssel und Erklärung sind vollständig");
        assert_eq!(server, SERVER);
        assert!(server.starts_with("https://"));
        // Der Name des eingebauten Schlüssels ist der, den der Dienst für ihn kennt.
        assert_eq!(key_id(&key), KEY.id);
        assert!(target(None, None, "0.5.4-dev").is_none());
        // Ein Probelauf nur auf diesem Rechner, und nur mit einem Schlüssel.
        let public = BASE64.encode(SecretKey::generate(&mut OsRng).public_key().as_bytes());
        assert!(target(Some("http://127.0.0.1:8788/usage"), Some(&public), "0.5.4-dev").is_some());
        assert!(target(Some("https://usage.example.org/usage"), Some(&public), "0.5.4").is_none());
        assert!(target(Some("http://127.0.0.1:8788/usage"), Some("kein Schlüssel"), "0.5.4").is_none());
        assert!(!is_complete("Gespeichert für [[Speicherdauer]]."));
    }

    #[test]
    fn the_messages_are_what_the_service_takes_and_nothing_more() {
        let start = start_message(&sender());
        assert_eq!(names(&start), ["installation", "kind", "system", "version"]);
        assert_eq!(start["kind"], "start");
        // Wie der Dienst die Art des Systems prüft: Buchstaben, Ziffern, Leerzeichen, - und _, höchstens 40.
        let system = system();
        assert!(
            system.len() <= 40 && system.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        );

        let mut counted = Counted::default();
        counted.request("https://api.openai.com/v1", "gpt-5.5");
        counted.request("http://user:secret@127.0.0.1:11434", "qwen3.8:27b");
        counted.request("http://localhost:11434/v1", "qwen3.8:27b");
        counted.request("https://ki.example-uni.de/api", "eigenes-modell");
        counted.opened("review-1");
        counted.opened("review-1");
        counted.opened("review-2");
        counted.decided();
        let session = session_message(&sender(), &counted);
        assert_eq!(
            names(&session),
            [
                "aiRequests",
                "aiRequestsBy",
                "decisions",
                "documents",
                "installation",
                "kind",
                "minutes",
                "system",
                "version"
            ]
        );
        assert_eq!(session["aiRequests"], 4);
        assert_eq!(session["aiRequestsBy"]["local"]["qwen3.8:27b"], 2);
        assert_eq!(session["aiRequestsBy"]["openai"]["gpt-5.5"], 1);
        assert_eq!(session["aiRequestsBy"]["other"]["eigenes-modell"], 1);
        assert_eq!((session["documents"].as_u64(), session["decisions"].as_u64()), (Some(2), Some(1)));
        // Keine Adresse, kein Passwort und keine Kennung eines Reviews in der Nachricht.
        let text = session.to_string();
        assert!(!text.contains("example-uni") && !text.contains("secret") && !text.contains("review-1"));

        let id = new_installation();
        assert_eq!(id.len(), 32);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn only_functions_on_the_list_are_counted_and_all_of_them_fit_into_one_message() {
        let mut counted = Counted::default();
        counted.used("tab:screening");
        counted.used("tab:screening");
        counted.used("did:voteCast");
        counted.used("tab:Mein Review über Kopfschmerz");
        counted.used("did:somethingElse");
        assert_eq!(counted.used.len(), 2);
        assert_eq!(counted.used["tab:screening"], 2);
        // Wie der Dienst einen Namen prüft: eine Art, ein Doppelpunkt, Buchstaben, höchstens 40 Zeichen.
        let unique: BTreeSet<&&str> = FEATURES.iter().collect();
        assert_eq!(unique.len(), FEATURES.len(), "kein Name doppelt");
        for name in FEATURES {
            let (kind, what) = name.split_once(':').unwrap();
            assert!(["format", "look", "tab", "dialog", "did"].contains(&kind), "{name}");
            assert!(name.len() <= 40 && !what.is_empty() && what.chars().all(|c| c.is_ascii_alphabetic()), "{name}");
        }
        // Jede Funktion oft benutzt: Die Nachricht passt noch in die größte feste Größe.
        let all: BTreeMap<String, u64> = FEATURES.iter().map(|name| (name.to_string(), 9_999_999)).collect();
        let message = features_message(&sender(), &all);
        assert!(message.to_string().len() <= SIZES[3], "{} Bytes", message.to_string().len());
        assert_eq!(names(&message), ["installation", "kind", "system", "used", "version"]);
    }

    #[test]
    fn every_counted_command_is_one_the_interface_has() {
        let main = include_str!("main.rs");
        for name in FEATURES.iter().filter_map(|name| name.strip_prefix("did:")) {
            let snake: String = name
                .chars()
                .map(|c| if c.is_ascii_uppercase() { format!("_{}", c.to_ascii_lowercase()) } else { c.to_string() })
                .collect();
            assert!(main.contains(&format!("::{snake},")), "Befehl {snake} fehlt in handler()");
        }
    }

    #[test]
    fn the_provider_is_named_by_its_kind_never_by_its_address() {
        assert_eq!(provider("https://api.anthropic.com/v1"), "anthropic");
        assert_eq!(provider("https://openrouter.ai/api/v1"), "openrouter");
        assert_eq!(provider("http://[::1]:8080"), "local");
        assert_eq!(provider("http://rechner.local:11434"), "local");
        assert_eq!(provider("https://openai.com.example.org"), "other");
        assert_eq!(provider("kaputt"), "other");
    }

    #[test]
    fn a_sealed_message_opens_only_with_the_services_key_and_has_a_fixed_size() {
        let secret = SecretKey::generate(&mut OsRng);
        let message = start_message(&sender());
        let sealed = seal(&message, &secret.public_key()).unwrap();
        assert_eq!(sealed.as_object().unwrap().len(), 3);
        assert_eq!(sealed["v"], 1);
        assert_eq!(sealed["key"], key_id(&secret.public_key()));
        let bytes = BASE64.decode(sealed["sealed"].as_str().unwrap()).unwrap();
        assert_eq!(bytes.len(), 512 + 32 + 16);
        let opened = secret.unseal(&bytes).unwrap();
        let text = String::from_utf8(opened).unwrap();
        assert_eq!(serde_json::from_str::<Value>(text.trim_end()).unwrap(), message);
        assert!(SecretKey::generate(&mut OsRng).unseal(&bytes).is_err());
    }

    /// Gegen einen Dienst auf diesem Rechner (`ORT_USAGE_SERVER`, `ORT_USAGE_KEY`), etwa `usage-server serve`:
    /// `cargo test -p open-review-tool usage -- --ignored`.
    #[test]
    #[ignore]
    fn a_trial_service_takes_the_messages() {
        let (server, key) = target_here().expect("ORT_USAGE_SERVER und ORT_USAGE_KEY fehlen");
        let sender = Sender::here("probe0123456789abcdef0123456789ab");
        let mut counted = Counted::default();
        counted.request("http://127.0.0.1:11434", "qwen3.8:27b");
        counted.opened("r");
        counted.decided();
        counted.used("tab:screening");
        counted.used("did:voteCast");
        send(&server, &key, &start_message(&sender)).unwrap();
        send(&server, &key, &session_message(&sender, &counted)).unwrap();
        send(&server, &key, &features_message(&sender, &counted.used)).unwrap();
    }

    #[test]
    fn each_consent_is_its_own_and_the_number_goes_with_the_last() {
        let dir = dir("consent");
        let none = Consents::default();
        let ping = Consents { ping: true, ..none };
        let features = Consents { features: true, ..none };
        assert!(!was_asked(&dir));
        assert_eq!(installation(&dir), None);
        assert!(!decide(&dir, none, &|| "zufall-1".into()).unwrap());
        assert!(was_asked(&dir));
        assert_eq!(installation(&dir), None);
        // Nur die Funktionen: Eine Nummer entsteht, das Lebenszeichen bleibt aus.
        assert!(!decide(&dir, features, &|| "zufall-1".into()).unwrap());
        assert_eq!(installation(&dir).as_deref(), Some("zufall-1"));
        assert_eq!(consents(&dir), features);
        // Dazu das Lebenszeichen: neu, also gleich senden; die Nummer bleibt.
        assert!(decide(&dir, Consents { ping: true, features: true, ..none }, &|| "zufall-2".into()).unwrap());
        assert_eq!(installation(&dir).as_deref(), Some("zufall-1"));
        assert!(!decide(&dir, ping, &|| "zufall-3".into()).unwrap());
        assert_eq!(installation(&dir).as_deref(), Some("zufall-1"));
        // Alles zurück: Die Nummer ist weg; eine neue Einwilligung macht eine neue.
        assert!(!decide(&dir, none, &|| "zufall-4".into()).unwrap());
        assert_eq!(installation(&dir), None);
        assert!(decide(&dir, ping, &|| "zufall-5".into()).unwrap());
        assert_eq!(installation(&dir).as_deref(), Some("zufall-5"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn who_agreed_in_0_5_4_is_asked_again_with_the_answer_as_given() {
        let dir = dir("earlier");
        std::fs::write(dir.join(STATE_FILE), r#"{"asked":true,"installation":"alt-0123456789"}"#).unwrap();
        assert!(!was_asked(&dir), "neu gefragt, weil es jetzt drei Stufen gibt");
        assert_eq!(consents(&dir), Consents { ping: true, figures: false, features: false });
        std::fs::write(dir.join(STATE_FILE), r#"{"asked":true}"#).unwrap();
        assert!(!was_asked(&dir));
        assert_eq!(consents(&dir), Consents::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_could_not_be_sent_waits_and_goes_with_its_consent() {
        let dir = dir("waiting");
        let all = Consents { ping: true, figures: true, features: true };
        decide(&dir, all, &|| "zufall-1".into()).unwrap();
        let mut counted = Counted::default();
        counted.used("did:voteCast");
        keep_waiting(&dir, &features_message(&sender(), &counted.used));
        keep_waiting(&dir, &features_message(&sender(), &counted.used));
        keep_waiting(&dir, &session_message(&sender(), &counted));
        assert_eq!(take_waiting(&dir, "waitingFeatures").unwrap()["used"]["did:voteCast"], 2);
        assert!(take_waiting(&dir, "waitingFeatures").is_none());
        // Wer die Sitzungszahlen zurücknimmt, dessen wartende Sitzung wird gelöscht.
        decide(&dir, Consents { figures: false, ..all }, &|| "x".into()).unwrap();
        assert!(take_waiting(&dir, "waiting").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
