//! Befehle für die Oberfläche. Jede Review liegt als SQLite-Datei unter `reviews/<id>.ortreview`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ort_core::backup::{self, BackupInfo};
use ort_core::criteria::Criteria;
use ort_core::event::now_timestamp;
use ort_core::exchange::{self, MergeReport};
use ort_core::extraction::ExtractionInfo;
use ort_core::forms::{Form, FormEntryView, FormStageView, FormsView, Frequency};
use ort_core::fulltext::{
    Assign, FileProblem, FullTextOverview, Location, Suggestion, ZoteroConfirm, ZoteroConfirmed, ZoteroLink,
    ZoteroSuggestion,
};
use ort_core::fulltext_files::{self, FilesPreview, FilesReceived, FilesSpec, FilesWritten};
use ort_core::fulltext_links::{LinkSuggestions, LinksCopied, LinksRead};
use ort_core::guidance::{self, Guideline};
use ort_core::highlights::{Highlight, NewHighlight};
use ort_core::library::{self, LibraryLink, LibraryPreview};
use ort_core::matching::RecordMatch;
use ort_core::projection::SuggestionInfo;
use ort_core::protocol::Protocol;
use ort_core::publication;
use ort_core::ranking::RankingView;
use ort_core::registration::{OsfImport, RegistrationDraft};
use ort_core::report::Report;
use ort_core::retractions::RetractionsView;
use ort_core::sealed;
use ort_core::search::Search;
use ort_core::service::{
    AiScreeningImport, AiScreeningMeta, ChainReport, Conflict, DuplicateList, ExtendSpec, ExtensionPreview,
    ImportSource, NextRecord, OpenStage, PairDecision, RecordDetail, RecordFilter, RecordList, ReviewDetail,
    ReviewListItem, RuleChanges, RulesView, SearchView, Snapshot, StageDetail, StageView, Summary, VoteImport,
};
use ort_core::settings::{self, Effective, ProjectSettings, Settings};
use ort_core::setup::SetupView;
use ort_core::shared::{SealedFile, SharedStatus, SyncReport};
use ort_core::sources::SourceList;
use ort_core::store::BatchRow;
use ort_core::subsets::{SubsetAssignment, SubsetsView};
use ort_core::thesaurus::{Hit, Mode, ThesaurusView};
use ort_core::workflow::{self, GateCheck, GateResult, RuleOverrides, Rules, StationChange, SubsetPlan, TemplateInfo};
use ort_core::{i18n, tr, Identity, PublicIdentity, Review};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Runtime, State};
use uuid::Uuid;

use crate::{ai, crossref, osf, thesauri, zotero, AppState};
use ort_core::timestamp::{self, TimestampsView};

type Res<T> = Result<T, String>;

fn err(e: impl ToString) -> String {
    e.to_string()
}

fn me(state: &AppState) -> Res<Identity> {
    state.me.lock().map_err(err)?.clone().ok_or_else(|| tr!("Bitte zuerst deinen Namen festlegen."))
}

fn review_path(state: &AppState, review_id: &Uuid) -> PathBuf {
    state.data_dir.join("reviews").join(format!("{review_id}.ortreview"))
}

fn uuid(text: &str) -> Res<Uuid> {
    Uuid::parse_str(text).map_err(|_| tr!("Ungültige ID: {}", text))
}

fn open(state: &AppState, review_id: &str) -> Res<Review> {
    Review::open(&review_path(state, &uuid(review_id)?), me(state)?).map_err(err)
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// Führt `run` in der Sprache `lang` aus, etwa für einen Bericht in einer anderen Sprache als der
/// der Oberfläche. Ohne Angabe gilt die Sprache der App.
fn in_language<T>(lang: Option<&str>, run: impl FnOnce() -> T) -> Res<T> {
    match lang.filter(|code| !code.is_empty()) {
        None => Ok(run()),
        Some(code) if i18n::is_known(code) => Ok(i18n::with(code, run)),
        Some(code) => Err(tr!("Unbekannte Sprache: {}", code)),
    }
}

// ---------------------------------------------------------------- Sprache

/// Kennung des Menüeintrags „Einstellungen …“.
pub const SETTINGS_MENU: &str = "settings";

/// Setzt die Sprache der App: Fehlermeldungen, Texte der Vorlagen, Leitlinien und Bericht.
#[tauri::command]
pub async fn language_set<R: Runtime>(app: AppHandle<R>, code: String) -> Res<()> {
    if !i18n::set_default(&code) {
        return Err(tr!("Unbekannte Sprache: {}", code));
    }
    // Der Eintrag im Menü spricht dieselbe Sprache.
    for item in app.menu().and_then(|menu| menu.items().ok()).unwrap_or_default() {
        let entry = item.as_submenu().and_then(|submenu| submenu.get(SETTINGS_MENU));
        if let Some(entry) = entry.as_ref().and_then(|entry| entry.as_menuitem()) {
            entry.set_text(tr!("Einstellungen …")).map_err(err)?;
        }
        let entry = item.as_submenu().and_then(|submenu| submenu.get(crate::update::MENU));
        if let Some(entry) = entry.as_ref().and_then(|entry| entry.as_menuitem()) {
            entry.set_text(tr!("Nach Updates suchen …")).map_err(err)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- Einstellungen

/// Einstellungen des Programms und wo die Daten liegen. Die Speicherorte werden nur gezeigt.
#[derive(Serialize)]
pub struct SettingsView {
    settings: Settings,
    /// Ob schon eine Datei mit Einstellungen existiert; sonst übernimmt die Oberfläche einmal ihre alten Werte.
    stored: bool,
    data_dir: String,
    reviews_dir: String,
}

#[tauri::command]
pub async fn settings_get(state: State<'_, AppState>) -> Res<SettingsView> {
    Ok(SettingsView {
        settings: Settings::load(&state.data_dir),
        stored: Settings::stored(&state.data_dir),
        data_dir: state.data_dir.to_string_lossy().to_string(),
        reviews_dir: state.data_dir.join("reviews").to_string_lossy().to_string(),
    })
}

#[tauri::command]
pub async fn settings_set(state: State<'_, AppState>, settings: Settings) -> Res<()> {
    state.diagnostics.set_on(settings.diagnostics);
    settings.save(&state.data_dir).map_err(err)
}

/// Einstellungen eines Reviews auf diesem Rechner, dazu was mit den Programmwerten zusammen gilt.
#[derive(Serialize)]
pub struct ProjectSettingsView {
    project: ProjectSettings,
    effective: Effective,
    file: String,
    fulltext_folder: Option<String>,
}

fn project_view(state: &AppState, review_id: &str, review: &Review) -> Res<ProjectSettingsView> {
    let project = review.project_settings().map_err(err)?;
    Ok(ProjectSettingsView {
        effective: settings::resolve(&Settings::load(&state.data_dir), &project),
        project,
        file: review_path(state, &uuid(review_id)?).to_string_lossy().to_string(),
        fulltext_folder: review.fulltext_folder().map_err(err)?.map(|p| p.to_string_lossy().to_string()),
    })
}

#[tauri::command]
pub async fn project_settings_get(state: State<'_, AppState>, review_id: String) -> Res<ProjectSettingsView> {
    project_view(&state, &review_id, &open(&state, &review_id)?)
}

#[tauri::command]
pub async fn project_settings_set(
    state: State<'_, AppState>,
    review_id: String,
    project: ProjectSettings,
) -> Res<ProjectSettingsView> {
    let review = open(&state, &review_id)?;
    review.set_project_settings(&project).map_err(err)?;
    project_view(&state, &review_id, &review)
}

/// Zeigt im Finder, wo die Daten liegen: die Datei eines Reviews, sonst den Ordner der Reviews.
#[tauri::command]
pub async fn storage_reveal(state: State<'_, AppState>, review_id: Option<String>) -> Res<()> {
    let path = match review_id {
        Some(id) => review_path(&state, &uuid(&id)?),
        None => state.data_dir.join("reviews"),
    };
    crate::system::reveal(&path).map_err(err)
}

// ---------------------------------------------------------------- Identität

#[tauri::command]
pub async fn identity_get(state: State<'_, AppState>) -> Res<Option<PublicIdentity>> {
    Ok(state.me.lock().map_err(err)?.as_ref().map(Identity::public))
}

#[tauri::command]
pub async fn identity_create(state: State<'_, AppState>, name: String) -> Res<PublicIdentity> {
    let identity = state.identities.create(&name)?;
    let public = identity.public();
    *state.me.lock().map_err(err)? = Some(identity);
    Ok(public)
}

/// Die Identität dieses Rechners, solange ihr privater Schlüssel noch nicht gelesen ist: nach einem
/// Update, bevor die Oberfläche die Abfrage von macOS erklärt hat, oder wenn das Lesen scheiterte.
#[tauri::command]
pub async fn identity_pending(state: State<'_, AppState>) -> Res<Option<PublicIdentity>> {
    if state.me.lock().map_err(err)?.is_some() {
        return Ok(None);
    }
    state.identities.public()
}

/// Liest den privaten Schlüssel; dabei fragt macOS gegebenenfalls nach dem Passwort des Schlüsselbunds.
#[tauri::command]
pub async fn identity_unlock(state: State<'_, AppState>) -> Res<PublicIdentity> {
    let identity = state.identities.load()?.ok_or_else(|| tr!("Bitte zuerst deinen Namen festlegen."))?;
    let public = identity.public();
    *state.me.lock().map_err(err)? = Some(identity);
    Ok(public)
}

/// Name und Kennung aus einer Identitätsdatei, etwa um sie vor dem Anlegen eines Reviews zu zeigen.
#[tauri::command]
pub async fn identity_peek(path: String) -> Res<PublicIdentity> {
    let text = std::fs::read_to_string(&path).map_err(err)?;
    exchange::read_identity_file(&text).map_err(err)
}

#[tauri::command]
pub async fn identity_export(state: State<'_, AppState>, path: String) -> Res<()> {
    let text = exchange::identity_file(&me(&state)?.public()).map_err(err)?;
    std::fs::write(path, text).map_err(err)
}

/// Sichert die eigene Identität samt privatem Schlüssel in eine Datei, verschlüsselt mit `password`. Das
/// Passwort wird nirgends gespeichert.
#[tauri::command]
pub async fn identity_backup(state: State<'_, AppState>, path: String, password: String) -> Res<()> {
    let me = me(&state)?;
    let text = tauri::async_runtime::spawn_blocking(move || backup::backup(&me, &password).map_err(err))
        .await
        .map_err(err)??;
    std::fs::write(path, text).map_err(err)
}

/// Wem eine Sicherung gehört, ohne sie zu öffnen.
#[tauri::command]
pub async fn identity_backup_peek(path: String) -> Res<BackupInfo> {
    backup::backup_info(&std::fs::read_to_string(&path).map_err(err)?).map_err(err)
}

/// Richtet die Identität aus einer Sicherung ein. Nur auf einem Rechner, der noch keine hat.
#[tauri::command]
pub async fn identity_restore(state: State<'_, AppState>, path: String, password: String) -> Res<PublicIdentity> {
    if state.identities.public()?.is_some() {
        return Err(tr!("Auf diesem Rechner gibt es schon eine Identität."));
    }
    let text = std::fs::read_to_string(&path).map_err(err)?;
    let identity = tauri::async_runtime::spawn_blocking(move || backup::restore(&text, &password).map_err(err))
        .await
        .map_err(err)??;
    state.identities.restore(&identity)?;
    let public = identity.public();
    *state.me.lock().map_err(err)? = Some(identity);
    Ok(public)
}

// ---------------------------------------------------------------- Reviews

#[tauri::command]
pub async fn reviews_list(state: State<'_, AppState>) -> Res<Vec<ReviewListItem>> {
    let me = me(&state)?;
    let mut out = Vec::new();
    for entry in std::fs::read_dir(state.data_dir.join("reviews")).map_err(err)?.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "ortreview") {
            match Review::open(&path, me.clone()).and_then(|r| r.list_item()) {
                Ok(item) => out.push(item),
                Err(e) => eprintln!("{}: {e}", path.display()),
            }
        }
    }
    out.sort_by_key(|r| r.title.to_lowercase());
    Ok(out)
}

/// Mitgelieferte Vorlagen für die Auswahl des Review-Typs beim Anlegen.
#[tauri::command]
pub async fn templates_list() -> Res<Vec<TemplateInfo>> {
    Ok(workflow::template_infos())
}

#[tauri::command]
pub async fn review_create(state: State<'_, AppState>, title: String, template: Option<String>) -> Res<ReviewListItem> {
    // Die Datei heißt nach der Review-ID; die entsteht erst beim Anlegen, also vorläufiger Name.
    let tmp = state.data_dir.join("reviews").join(format!("neu-{}.tmp", Uuid::new_v4()));
    let review = Review::create_with(&tmp, me(&state)?, &title, template.as_deref()).map_err(err)?;
    let item = review.list_item().map_err(err)?;
    drop(review);
    std::fs::rename(&tmp, review_path(&state, &item.id)).map_err(err)?;
    for suffix in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", tmp.display()));
    }
    Ok(item)
}

/// Die Beispiel-Reviews, die die App anlegen kann, in der Sprache der Oberfläche.
#[tauri::command]
pub async fn demo_list() -> Res<Vec<ort_core::demo::Demo>> {
    Ok(ort_core::demo::list(i18n::current()))
}

/// Legt die gewählten Beispiel-Reviews an; die eigene Person leitet sie. Erzeugte Volltexte liegen im
/// Datenordner unter `beispiele/<review_id>/volltexte`.
#[tauri::command]
pub async fn demo_create(state: State<'_, AppState>, keys: Vec<String>) -> Res<Vec<String>> {
    let me = me(&state)?;
    let (reviews, files) = (state.data_dir.join("reviews"), state.data_dir.join("beispiele"));
    let lang = i18n::current();
    // Ein weit fortgeschrittenes Beispiel braucht einige Sekunden.
    tauri::async_runtime::spawn_blocking(move || {
        keys.iter()
            .map(|key| ort_core::demo::create(&reviews, &files, &me, key, lang).map(|id| id.to_string()).map_err(err))
            .collect()
    })
    .await
    .map_err(err)?
}

// ---------------------------------------------------------------- Lernmodule

/// Ordner der Übungsdateien aller Übungsreviews im Datenordner.
fn lessons_dir(state: &AppState) -> PathBuf {
    state.data_dir.join("uebungen")
}

/// Die Lernmodule, die die App anbietet, in der Sprache der Oberfläche.
#[tauri::command]
pub async fn learn_list() -> Res<Vec<ort_core::learn::Module>> {
    Ok(ort_core::learn::list(i18n::current()))
}

/// Beginnt ein Lernmodul: legt das Übungsreview an (die eigene Person leitet es) und schreibt die
/// Übungsdateien in den Datenordner unter `uebungen/<review_id>`. Gibt die ID des Reviews zurück.
#[tauri::command]
pub async fn learn_start(state: State<'_, AppState>, key: String, variant: String) -> Res<String> {
    let me = me(&state)?;
    let (reviews, files) = (state.data_dir.join("reviews"), lessons_dir(&state));
    let lang = i18n::current();
    tauri::async_runtime::spawn_blocking(move || {
        ort_core::learn::start(&reviews, &files, &me, &key, &variant, lang).map(|s| s.id.to_string()).map_err(err)
    })
    .await
    .map_err(err)?
}

/// Das Lernmodul eines Übungsreviews mit dem Stand jedes Schritts; nichts bei jedem anderen Review.
#[tauri::command]
pub async fn learn_progress(state: State<'_, AppState>, review_id: String) -> Res<Option<ort_core::learn::LessonView>> {
    open(&state, &review_id)?.lesson_view(&lessons_dir(&state)).map_err(err)
}

/// Die eigenen Stimmen einer Runde gegen die Referenz des Lernmoduls. Wer sie ansieht, hat den Schritt
/// „Rückmeldung ansehen“ getan.
#[tauri::command]
pub async fn learn_feedback(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
) -> Res<ort_core::learn::Feedback> {
    let review = open(&state, &review_id)?;
    let feedback = review.lesson_feedback(&uuid(&stage_id)?).map_err(err)?;
    if feedback.ready {
        review.note_lesson("feedback").map_err(err)?;
    }
    Ok(feedback)
}

/// Der Übungspartner des Lernmoduls zu zweit antwortet auf das Paket, das die lernende Person für ihn
/// gespeichert hat: Seine Rückmeldung liegt danach im Übungsordner und wird wie jede andere eingelesen.
#[tauri::command]
pub async fn learn_partner_answer(
    state: State<'_, AppState>,
    review_id: String,
    path: String,
) -> Res<ort_core::learn::PartnerAnswer> {
    let (file, me, files) = (review_path(&state, &uuid(&review_id)?), me(&state)?, lessons_dir(&state));
    let lang = i18n::current();
    tauri::async_runtime::spawn_blocking(move || {
        i18n::with(lang, || {
            Review::open(&file, me).and_then(|review| review.partner_answer(&files, Path::new(&path))).map_err(err)
        })
    })
    .await
    .map_err(err)?
}

/// Beendet das Lernmodul: Das Review und die Übungsdateien bleiben, die Schritte verschwinden.
#[tauri::command]
pub async fn learn_end(state: State<'_, AppState>, review_id: String) -> Res<()> {
    open(&state, &review_id)?.end_lesson().map_err(err)
}

/// Zeigt den Ordner mit den Übungsdateien eines Übungsreviews im Dateimanager.
#[tauri::command]
pub async fn learn_folder(state: State<'_, AppState>, review_id: String) -> Res<()> {
    let folder = ort_core::learn::folder(&lessons_dir(&state), &uuid(&review_id)?);
    if !folder.is_dir() {
        return Err(tr!("Den Übungsordner gibt es auf diesem Rechner nicht."));
    }
    crate::system::open(&folder).map_err(err)
}

/// Benennt das Review um (nur Leitung); der neue Titel steht im Log und geht mit dem nächsten Paket an alle.
#[tauri::command]
pub async fn review_rename(state: State<'_, AppState>, review_id: String, title: String) -> Res<()> {
    open(&state, &review_id)?.rename(&title).map_err(err)
}

/// Wohin gelöschte Reviews kommen: in den Papierkorb des Macs (Windows: `system::to_trash`). Mit `ORT_DATA_DIR` (Entwicklung, Tests)
/// bleibt der eigene Papierkorb unberührt, sie liegen dann im Datenordner unter `papierkorb`.
fn trash_dir(state: &AppState) -> Res<PathBuf> {
    if std::env::var_os("ORT_DATA_DIR").is_some() {
        return Ok(state.data_dir.join("papierkorb"));
    }
    let home = std::env::var_os("HOME").ok_or_else(|| tr!("Der Papierkorb lässt sich nicht finden."))?;
    Ok(PathBuf::from(home).join(".Trash"))
}

/// Ein freier Name im Papierkorb; liegt dort schon etwas mit diesem Namen, kommt eine Nummer dazu.
fn free_name(dir: &std::path::Path, stem: &str, extension: &str) -> PathBuf {
    let name = |n: usize| match (n, extension.is_empty()) {
        (0, true) => stem.to_string(),
        (0, false) => format!("{stem}.{extension}"),
        (n, true) => format!("{stem} {n}"),
        (n, false) => format!("{stem} {n}.{extension}"),
    };
    (0..).map(|n| dir.join(name(n))).find(|path| !path.exists()).expect("ein freier Name")
}

/// Löscht ein Review von diesem Rechner: Die Datei kommt in den Papierkorb, ebenso der Ordner mit den
/// erzeugten Volltexten eines Beispiel-Reviews. Bei den anderen Mitgliedern ändert sich nichts; ein
/// verknüpfter Volltext-Ordner bleibt, wo er ist. Die Datei behält ihren Namen (die ID), damit sie sich
/// in den Ordner der Reviews zurücklegen lässt.
#[tauri::command]
pub async fn review_delete(state: State<'_, AppState>, review_id: String) -> Res<()> {
    let id = uuid(&review_id)?;
    let path = review_path(&state, &id);
    // Öffnen und Schließen prüft, dass es ein Review dieser Person ist, und räumt das Journal auf.
    drop(open(&state, &review_id)?);
    let files = state.data_dir.join("beispiele").join(id.to_string());
    let lessons = ort_core::learn::folder(&lessons_dir(&state), &id);
    // Schlüssel und Review-Datei eines Übungspartners sind ohne das Übungsreview nichts wert: Sie werden
    // gelöscht, nicht in den Papierkorb gelegt.
    let partner = ort_core::learn::partner_folder(&lessons_dir(&state), &id);
    // Windows und Linux: in den Papierkorb des Systems, der die Datei an ihren Ort zurücklegen kann.
    #[cfg(any(windows, target_os = "linux"))]
    if std::env::var_os("ORT_DATA_DIR").is_none() {
        crate::system::to_trash(&path)?;
        if files.exists() {
            crate::system::to_trash(&files)?;
        }
        trash_folder(&state, &received_dir(&state, &id), &tr!("Erhaltene Volltexte {}", id))?;
        trash_folder(&state, &library_dir(&state, &id), &tr!("Entpackte Bibliothek {}", id))?;
        trash_folder(&state, &lessons, &tr!("Übungsdateien {}", id))?;
        let _ = std::fs::remove_dir_all(&partner);
        return Ok(());
    }
    let trash = trash_dir(&state)?;
    std::fs::create_dir_all(&trash).map_err(err)?;
    std::fs::rename(&path, free_name(&trash, &id.to_string(), "ortreview")).map_err(err)?;
    for suffix in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
    trash_folder(&state, &files, &format!("{} {id}", tr!("Volltexte")))?;
    trash_folder(&state, &received_dir(&state, &id), &tr!("Erhaltene Volltexte {}", id))?;
    trash_folder(&state, &library_dir(&state, &id), &tr!("Entpackte Bibliothek {}", id))?;
    trash_folder(&state, &lessons, &tr!("Übungsdateien {}", id))?;
    let _ = std::fs::remove_dir_all(&partner);
    Ok(())
}

/// Ordner der Volltexte, die die Leitung geschickt hat, im Datenordner.
/// Ordner, in den das Citavi-Archiv eines Reviews entpackt wird.
fn library_dir(state: &AppState, review_id: &Uuid) -> PathBuf {
    state.data_dir.join("bibliothek").join(review_id.to_string())
}

fn received_dir(state: &AppState, review_id: &Uuid) -> PathBuf {
    state.data_dir.join("erhalten").join(review_id.to_string())
}

/// Legt einen Ordner in den Papierkorb, unter seinem Namen dort; fehlt er, geschieht nichts.
fn trash_folder(state: &AppState, folder: &Path, stem: &str) -> Res<()> {
    if !folder.exists() {
        return Ok(());
    }
    #[cfg(any(windows, target_os = "linux"))]
    if std::env::var_os("ORT_DATA_DIR").is_none() {
        return crate::system::to_trash(folder);
    }
    let trash = trash_dir(state)?;
    std::fs::create_dir_all(&trash).map_err(err)?;
    std::fs::rename(folder, free_name(&trash, stem, "")).map_err(err)
}

#[tauri::command]
pub async fn review_detail(state: State<'_, AppState>, review_id: String) -> Res<ReviewDetail> {
    let detail = open(&state, &review_id)?.detail().map_err(err)?;
    state.counted.lock().map_err(err)?.opened(&review_id);
    Ok(detail)
}

#[tauri::command]
pub async fn member_add(state: State<'_, AppState>, review_id: String, path: String, role: String) -> Res<String> {
    let text = std::fs::read_to_string(&path).map_err(err)?;
    let person = exchange::read_identity_file(&text).map_err(err)?;
    open(&state, &review_id)?.set_member(&person, &role).map_err(err)?;
    Ok(person.name)
}

#[tauri::command]
pub async fn member_set_role(state: State<'_, AppState>, review_id: String, actor_id: String, role: String) -> Res<()> {
    open(&state, &review_id)?.set_member_role(&uuid(&actor_id)?, &role).map_err(err)
}

#[tauri::command]
pub async fn criteria_publish(state: State<'_, AppState>, review_id: String, data: Value) -> Res<Criteria> {
    open(&state, &review_id)?.publish_criteria(&data).map_err(err)
}

#[tauri::command]
pub async fn thesaurus_get(state: State<'_, AppState>, review_id: String) -> Res<ThesaurusView> {
    open(&state, &review_id)?.thesaurus_view().map_err(err)
}

#[tauri::command]
pub async fn thesaurus_change(state: State<'_, AppState>, review_id: String, data: Value) -> Res<ThesaurusView> {
    open(&state, &review_id)?.change_thesaurus(&data).map_err(err)
}

/// Katalog der Standard-Thesauri, lokale Indizes und laufende Aufträge.
#[derive(Serialize)]
pub struct ThesauriView {
    catalog: Vec<ort_core::vocab::Entry>,
    indexes: Vec<ort_core::vocab::IndexInfo>,
    jobs: std::collections::HashMap<String, thesauri::Progress>,
    warn_adopt: usize,
}

#[tauri::command]
pub async fn thesauri_get(state: State<'_, AppState>) -> Res<ThesauriView> {
    Ok(ThesauriView {
        catalog: ort_core::vocab::catalog(),
        indexes: ort_core::vocab::indexes(&thesauri::dir(&state.data_dir)).map_err(err)?,
        jobs: thesauri::all(),
        warn_adopt: ort_core::vocab::WARN_ADOPT,
    })
}

#[tauri::command]
pub async fn thesauri_download(state: State<'_, AppState>, key: String, languages: Vec<String>) -> Res<()> {
    thesauri::download(&state.data_dir, &key, languages)
}

#[tauri::command]
pub async fn thesauri_load_file(
    state: State<'_, AppState>,
    key: Option<String>,
    name: String,
    path: String,
    languages: Vec<String>,
) -> Res<String> {
    thesauri::load_file(&state.data_dir, key, &name, &path, languages)
}

#[tauri::command]
pub async fn thesauri_progress(key: String) -> Res<Option<thesauri::Progress>> {
    Ok(thesauri::progress(&key))
}

#[tauri::command]
pub async fn thesauri_cancel(key: String) -> Res<()> {
    thesauri::cancel(&key);
    Ok(())
}

#[tauri::command]
pub async fn thesauri_remove(state: State<'_, AppState>, key: String) -> Res<()> {
    ort_core::vocab::remove(&thesauri::dir(&state.data_dir), &key).map_err(err)
}

#[tauri::command]
pub async fn thesauri_search(
    state: State<'_, AppState>,
    key: String,
    query: String,
    lang: String,
) -> Res<Vec<ort_core::vocab::Found>> {
    let index = ort_core::vocab::Index::open(&thesauri::dir(&state.data_dir), &key).map_err(err)?;
    index.search(&query, &lang, 50).map_err(err)
}

#[tauri::command]
pub async fn thesauri_concept(
    state: State<'_, AppState>,
    key: String,
    id: String,
    lang: String,
) -> Res<ort_core::vocab::IndexConcept> {
    let index = ort_core::vocab::Index::open(&thesauri::dir(&state.data_dir), &key).map_err(err)?;
    index.concept(&id, &lang).map_err(err)
}

/// Übernimmt Begriffe aus einem lokalen Index ins Verzeichnis; ohne `apply` nur die Zahlen.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn thesauri_adopt(
    state: State<'_, AppState>,
    review_id: String,
    key: String,
    picks: Vec<ort_core::vocab::Pick>,
    lang: String,
    note: String,
    apply: bool,
) -> Res<ort_core::vocab::Adoption> {
    let review = open(&state, &review_id)?;
    let index = ort_core::vocab::Index::open(&thesauri::dir(&state.data_dir), &key).map_err(err)?;
    let picked = index.picked(&picks, &lang).map_err(err)?;
    review.adopt_concepts(&index.info.vocabulary, &index.info.edition, &picked, &note, apply).map_err(err)
}

#[tauri::command]
pub async fn thesaurus_or_block(
    state: State<'_, AppState>,
    review_id: String,
    term_id: String,
    with_narrower: bool,
) -> Res<String> {
    open(&state, &review_id)?.term_query(&uuid(&term_id)?, with_narrower).map_err(err)
}

/// Treffer der Begriffe in einzelnen Texten, etwa den Seiten eines Volltexts (`full_text`: Trennungen
/// am Zeilenende zählen mit).
#[tauri::command]
pub async fn thesaurus_find(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: Option<String>,
    texts: Vec<String>,
    full_text: bool,
) -> Res<Vec<Vec<Hit>>> {
    let stage = stage_id.as_deref().filter(|s| !s.is_empty()).map(uuid).transpose()?;
    let mode = if full_text { Mode::FullText } else { Mode::Text };
    open(&state, &review_id)?.find_terms(stage.as_ref(), &texts, mode).map_err(err)
}

#[tauri::command]
pub async fn records_import(
    state: State<'_, AppState>,
    review_id: String,
    path: String,
    from: ImportSource,
) -> Res<BatchRow> {
    let bytes = std::fs::read(&path).map_err(err)?;
    let text = ort_core::import::decode(&bytes);
    // Relative Dateiverweise im Export gelten vom Ordner der Datei aus; er bleibt auf diesem Rechner.
    let from = ImportSource { dir: Path::new(&path).parent().map(Path::to_path_buf), ..from };
    open(&state, &review_id)?.import_file_with(&file_name(Path::new(&path)), &text, &from).map_err(err)
}

// ---------------------------------------------------------------- Suche und Dubletten

/// Ordnet die Zeilen einer Datei aus einem anderen Programm den Einträgen zu, etwa eine dort
/// gezogene Stichprobe.
#[tauri::command]
pub async fn records_match(state: State<'_, AppState>, review_id: String, path: String) -> Res<RecordMatch> {
    let bytes = std::fs::read(&path).map_err(err)?;
    open(&state, &review_id)?.match_records(&ort_core::import::decode(&bytes)).map_err(err)
}

#[tauri::command]
pub async fn searches(state: State<'_, AppState>, review_id: String) -> Res<Vec<SearchView>> {
    open(&state, &review_id)?.searches().map_err(err)
}

#[tauri::command]
pub async fn search_publish(state: State<'_, AppState>, review_id: String, data: Value) -> Res<Search> {
    open(&state, &review_id)?.publish_search(&data).map_err(err)
}

#[tauri::command]
pub async fn search_review(
    state: State<'_, AppState>,
    review_id: String,
    search_id: String,
    version: i64,
    reviewed_on: String,
    note: String,
    reviewer: Option<String>,
) -> Res<()> {
    let reviewer = reviewer.filter(|r| !r.is_empty()).map(|r| uuid(&r)).transpose()?;
    open(&state, &review_id)?.review_search(&uuid(&search_id)?, version, &reviewed_on, &note, reviewer).map_err(err)
}

#[tauri::command]
pub async fn duplicates_list(state: State<'_, AppState>, review_id: String) -> Res<DuplicateList> {
    open(&state, &review_id)?.duplicate_candidates().map_err(err)
}

#[tauri::command]
pub async fn duplicates_external_set(
    state: State<'_, AppState>,
    review_id: String,
    entry: Option<String>,
    tool: String,
    removed: i64,
    note: String,
) -> Res<String> {
    let entry = entry.as_deref().map(uuid).transpose()?;
    let review = open(&state, &review_id)?;
    review.record_external_duplicates(entry.as_ref(), &tool, removed, &note).map(|id| id.to_string()).map_err(err)
}

/// Die Leitung legt die Regeln für Dublettenvorschläge fest; `true`, wenn sich etwas geändert hat.
#[tauri::command]
pub async fn duplicates_rules_set(
    state: State<'_, AppState>,
    review_id: String,
    rules: ort_core::duplicates::Rules,
) -> Res<bool> {
    open(&state, &review_id)?.set_duplicate_rules(&rules).map_err(err)
}

/// `bulk`: sichere Paare gesammelt bestätigt.
#[tauri::command]
pub async fn duplicates_resolve(
    state: State<'_, AppState>,
    review_id: String,
    pairs: Vec<PairDecision>,
    bulk: Option<bool>,
) -> Res<usize> {
    open(&state, &review_id)?.resolve_duplicates_with(&pairs, bulk.unwrap_or(false)).map_err(err)
}

// ---------------------------------------------------------------- Volltexte

/// Zeitstempel des Reviews, dazu was auf diesem Rechner eingestellt ist.
#[derive(Serialize)]
pub struct TimestampsStatus {
    #[serde(flatten)]
    view: TimestampsView,
    /// Name des eingetragenen Dienstes; leer, wenn keiner eingetragen ist.
    service: String,
    /// Holt die App Zeitstempel in diesem Review von selbst?
    auto: bool,
    /// Warum der letzte Versuch, von selbst zu stempeln, scheiterte.
    failed: String,
}

fn timestamps_status(state: &State<'_, AppState>, review: &Review, failed: String) -> Res<TimestampsStatus> {
    Ok(TimestampsStatus {
        view: review.timestamps().map_err(err)?,
        service: timestamp::service_name(&Settings::load(&state.data_dir).timestamp_url),
        auto: !review.project_settings().map_err(err)?.timestamp_off,
        failed,
    })
}

/// Stempelt den jetzigen Stand beim eingetragenen Dienst. Die Review-Datei ist geschlossen, solange der
/// Dienst antwortet.
async fn stamp(state: &State<'_, AppState>, review_id: &str) -> Res<()> {
    let url = Settings::load(&state.data_dir).timestamp_url;
    if url.is_empty() {
        return Err(tr!("In den Einstellungen ist kein Zeitstempeldienst eingetragen."));
    }
    let request = open(state, review_id)?.timestamp_request().map_err(err)?;
    let (lang, address, query) = (i18n::current(), url.clone(), request.query.clone());
    let response =
        tauri::async_runtime::spawn_blocking(move || i18n::with(lang, || crate::timestamp::ask(&address, &query)))
            .await
            .map_err(err)??;
    open(state, review_id)?.record_timestamp(&request, &url, &response).map(|_| ()).map_err(err)
}

/// Holt von selbst einen Zeitstempel, wenn einer fällig ist, ein Dienst eingetragen und das Review es nicht
/// abgestellt hat. Ein Fehler hält die Arbeit nicht auf: Der Meilenstein bleibt offen und lässt sich nachholen.
async fn stamp_if_due(state: &State<'_, AppState>, review_id: &str, everything: bool) -> String {
    let due = || -> Res<bool> {
        let review = open(state, review_id)?;
        let off = review.project_settings().map_err(err)?.timestamp_off;
        Ok(!off
            && !Settings::load(&state.data_dir).timestamp_url.is_empty()
            && review.timestamp_due(everything).map_err(err)?)
    };
    match due() {
        Ok(true) => stamp(state, review_id).await.err().unwrap_or_default(),
        _ => String::new(),
    }
}

#[tauri::command]
pub async fn timestamps_get(state: State<'_, AppState>, review_id: String) -> Res<TimestampsStatus> {
    // Was beim Abschluss einer Stufe oder bei der Registrierung nicht gelang, wird hier nachgeholt.
    let failed = stamp_if_due(&state, &review_id, false).await;
    timestamps_status(&state, &open(&state, &review_id)?, failed)
}

#[tauri::command]
pub async fn timestamp_now(state: State<'_, AppState>, review_id: String) -> Res<TimestampsStatus> {
    stamp(&state, &review_id).await?;
    timestamps_status(&state, &open(&state, &review_id)?, String::new())
}

/// Speichert einen Zeitstempel als Datei (`TimeStampToken`), etwa für `openssl ts -verify`.
#[tauri::command]
pub async fn timestamp_export(state: State<'_, AppState>, review_id: String, id: String, path: String) -> Res<()> {
    let (_, token) = open(&state, &review_id)?.timestamp_token(&uuid(&id)?).map_err(err)?;
    std::fs::write(path, token).map_err(err)
}

/// Prüfungen auf Rückzüge, Hinweise und was bei den eingeschlossenen Quellen noch offen ist.
#[tauri::command]
pub async fn retractions_get(state: State<'_, AppState>, review_id: String) -> Res<RetractionsView> {
    open(&state, &review_id)?.retractions().map_err(err)
}

/// Gleicht die DOIs des Umfangs (`included` oder `all`) mit Crossref ab und hält das Ergebnis fest. Die
/// Review-Datei ist geschlossen, solange Crossref antwortet.
#[tauri::command]
pub async fn retractions_check(
    state: State<'_, AppState>,
    review_id: String,
    scope: String,
    request_id: Option<String>,
) -> Res<RetractionsView> {
    let request = open(&state, &review_id)?.retraction_request(&scope).map_err(err)?;
    let _running = state.busy.start();
    let lang = i18n::current();
    // Mit `ai_cancel` und derselben Kennung hält die Leitung die Prüfung an; vermerkt wird dann nichts.
    let cancelled = state.cancelled.clone();
    let id = request_id.clone();
    let stopped = move || match (&id, cancelled.lock()) {
        (Some(id), Ok(set)) => set.contains(id),
        _ => false,
    };
    let answers =
        tauri::async_runtime::spawn_blocking(move || i18n::with(lang, || crossref::check(&request.dois, &stopped)))
            .await;
    if let Some(id) = &request_id {
        state.cancelled.lock().map_err(err)?.remove(id);
    }
    let answers = answers.map_err(err)??;
    let review = open(&state, &review_id)?;
    review.record_retraction_check(&scope, &answers).map_err(err)?;
    review.retractions().map_err(err)
}

/// Entscheidung der Leitung über einen Hinweis, mit Begründung.
#[tauri::command]
pub async fn retraction_review(
    state: State<'_, AppState>,
    review_id: String,
    record_id: String,
    notice_doi: String,
    decision: String,
    note: String,
) -> Res<()> {
    open(&state, &review_id)?.review_retraction(&uuid(&record_id)?, &notice_doi, &decision, &note).map_err(err)
}

#[tauri::command]
pub async fn fulltext_overview(state: State<'_, AppState>, review_id: String) -> Res<FullTextOverview> {
    open(&state, &review_id)?.fulltext_overview().map_err(err)
}

/// Verknüpft den Ordner auf diesem Rechner; ohne Pfad wird die Verknüpfung gelöst.
#[tauri::command]
pub async fn fulltext_folder_set(state: State<'_, AppState>, review_id: String, path: Option<String>) -> Res<()> {
    open(&state, &review_id)?.set_fulltext_folder(path.as_deref().map(Path::new)).map_err(err)
}

#[tauri::command]
pub async fn fulltext_suggestions(state: State<'_, AppState>, review_id: String) -> Res<Vec<Suggestion>> {
    open(&state, &review_id)?.fulltext_suggestions().map_err(err)
}

#[tauri::command]
pub async fn fulltext_assign(state: State<'_, AppState>, review_id: String, list: Vec<Assign>) -> Res<usize> {
    open(&state, &review_id)?.assign_fulltexts(&list).map_err(err)
}

/// Ordnet Dateien zu, die in der für das Team verknüpften Bibliothek liegen bleiben.
#[tauri::command]
pub async fn fulltext_assign_library(state: State<'_, AppState>, review_id: String, list: Vec<Assign>) -> Res<usize> {
    open(&state, &review_id)?.assign_from_library(&list).map_err(err)
}

/// Legt einen Eintrag von Hand an.
#[tauri::command]
pub async fn record_add(
    state: State<'_, AppState>,
    review_id: String,
    entry: library::ManualRecord,
    from: ImportSource,
) -> Res<BatchRow> {
    open(&state, &review_id)?.add_record(&entry, &from).map_err(err)
}

/// Übernimmt die Einträge der verknüpften Zotero-Bibliothek oder Collection als Import.
#[tauri::command]
pub async fn zotero_import(state: State<'_, AppState>, review_id: String, from: ImportSource) -> Res<BatchRow> {
    let link = linked_zotero(&open(&state, &review_id)?)?;
    let asked = link.clone();
    let answer = off_thread(move || zotero::raw_items(&asked)).await?;
    open(&state, &review_id)?.import_zotero(&link.name, &answer, &from).map_err(err)
}

/// Eine Anfrage, die auf ein anderes Programm oder das Netz wartet, auf einem eigenen Thread: Antwortet Zotero
/// nicht, bleiben sonst die Threads stehen, auf denen alle Befehle der App laufen. Die Review-Datei ist dabei
/// nicht geöffnet.
async fn off_thread<T: Send + 'static>(work: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    let lang = i18n::current();
    tauri::async_runtime::spawn_blocking(move || i18n::with(lang, work)).await.map_err(err)?
}

#[tauri::command]
pub async fn fulltext_unavailable(
    state: State<'_, AppState>,
    review_id: String,
    record_id: String,
    reason: String,
) -> Res<()> {
    open(&state, &review_id)?.set_fulltext_unavailable(&uuid(&record_id)?, &reason).map_err(err)
}

#[tauri::command]
pub async fn fulltext_reset(state: State<'_, AppState>, review_id: String, record_id: String) -> Res<()> {
    open(&state, &review_id)?.reset_fulltext(&uuid(&record_id)?).map_err(err)
}

#[tauri::command]
pub async fn fulltext_verify(state: State<'_, AppState>, review_id: String) -> Res<Vec<FileProblem>> {
    open(&state, &review_id)?.verify_fulltexts().map_err(err)
}

/// Liest einen Export einer Literaturverwaltung nur, um seine Dateiverweise zuzuordnen.
#[tauri::command]
pub async fn fulltext_links_read(state: State<'_, AppState>, review_id: String, path: String) -> Res<LinksRead> {
    let bytes = std::fs::read(&path).map_err(err)?;
    let text = ort_core::import::decode(&bytes);
    let file = Path::new(&path);
    open(&state, &review_id)?.read_fulltext_links(&file_name(file), &text, file.parent()).map_err(err)
}

/// Vorschläge aus den gemerkten Dateiverweisen; `base` ist ein gewählter Ordner für relative Verweise.
#[tauri::command]
pub async fn fulltext_link_suggestions(
    state: State<'_, AppState>,
    review_id: String,
    base: Option<String>,
) -> Res<LinkSuggestions> {
    open(&state, &review_id)?.fulltext_link_suggestions(base.as_deref().map(Path::new)).map_err(err)
}

#[tauri::command]
pub async fn fulltext_links_forget(state: State<'_, AppState>, review_id: String) -> Res<()> {
    open(&state, &review_id)?.forget_fulltext_links().map_err(err)
}

/// Kopiert gefundene Dateien, die außerhalb des verknüpften Ordners liegen, dort hinein und ordnet sie zu;
/// ohne Einträge alle.
#[tauri::command]
pub async fn fulltext_links_copy(
    state: State<'_, AppState>,
    review_id: String,
    record_ids: Vec<String>,
    base: Option<String>,
) -> Res<LinksCopied> {
    let ids = record_ids.iter().map(|id| uuid(id)).collect::<Res<Vec<Uuid>>>()?;
    open(&state, &review_id)?.copy_linked_fulltexts(&ids, base.as_deref().map(Path::new)).map_err(err)
}

// ---------------------------------------------------------------- Literaturverwaltung

/// Stand der verknüpften Bibliothek nach dem Lesen.
#[derive(Serialize)]
pub struct LibraryStatus {
    link: LibraryLink,
    preview: LibraryPreview,
    /// Wie viele Einträge der Bibliothek zu Einträgen des Reviews passen; fehlt ohne Schreibrecht.
    matched: Option<LinksRead>,
}

/// Liest die Bibliothek und ordnet ihre Dateien den Einträgen des Reviews zu, soweit die Person das darf.
fn library_status(state: &AppState, review: &Review, id: &Uuid, link: LibraryLink) -> Res<LibraryStatus> {
    let read = library::read(Path::new(&link.path), Some(&library_dir(state, id))).map_err(err)?;
    let preview = read.preview();
    // Lokal die Ordner der Dateien; bei der Leitung auch die Verknüpfung für das Team im Log.
    review.remember_library(&read).map_err(err)?;
    let link = review.library().map_err(err)?.unwrap_or(link);
    let matched = review.link_library(&read).ok();
    Ok(LibraryStatus { link, preview, matched })
}

/// Verknüpft die Bibliothek einer Literaturverwaltung (EndNote, Citavi, JabRef oder eine Exportdatei) auf
/// diesem Rechner und liest sie. Der Pfad bleibt lokal; verknüpft die Leitung EndNote, Citavi oder JabRef,
/// stehen Programm und Dateiname im Log (`LibraryLinked`).
#[tauri::command]
pub async fn library_link(state: State<'_, AppState>, review_id: String, path: String) -> Res<LibraryStatus> {
    let id = uuid(&review_id)?;
    let review = open(&state, &review_id)?;
    // Erst lesen: Eine Datei, die sich nicht lesen lässt, wird nicht verknüpft.
    library::read(Path::new(&path), Some(&library_dir(&state, &id))).map_err(err)?;
    let link =
        review.set_library(Some(Path::new(&path))).map_err(err)?.ok_or_else(|| tr!("Keine Bibliothek gewählt."))?;
    library_status(&state, &review, &id, link)
}

/// Liest die verknüpfte Bibliothek neu, etwa wenn dort inzwischen PDFs dazugekommen sind.
#[tauri::command]
pub async fn library_refresh(state: State<'_, AppState>, review_id: String) -> Res<LibraryStatus> {
    let id = uuid(&review_id)?;
    let review = open(&state, &review_id)?;
    let link =
        review.library().map_err(err)?.ok_or_else(|| tr!("Auf diesem Rechner ist keine Bibliothek verknüpft."))?;
    library_status(&state, &review, &id, link)
}

#[tauri::command]
pub async fn library_unlink(state: State<'_, AppState>, review_id: String) -> Res<()> {
    let id = uuid(&review_id)?;
    let review = open(&state, &review_id)?;
    trash_folder(&state, &library_dir(&state, &id), &tr!("Entpackte Bibliothek {}", id))?;
    review.set_library(None).map(|_| ()).map_err(err)
}

/// Übernimmt die Einträge der verknüpften Bibliothek als Import, wie eine Datei.
#[tauri::command]
pub async fn library_import(state: State<'_, AppState>, review_id: String, from: ImportSource) -> Res<BatchRow> {
    let id = uuid(&review_id)?;
    let review = open(&state, &review_id)?;
    let link =
        review.library().map_err(err)?.ok_or_else(|| tr!("Auf diesem Rechner ist keine Bibliothek verknüpft."))?;
    let read = library::read(Path::new(&link.path), Some(&library_dir(&state, &id))).map_err(err)?;
    review.import_library(read, &from).map_err(err)
}

#[tauri::command]
pub async fn fulltext_files_preview(state: State<'_, AppState>, review_id: String) -> Res<FilesPreview> {
    open(&state, &review_id)?.fulltext_files_preview().map_err(err)
}

/// Schreibt die Volltexte versiegelt in eine Datei. Anhänge aus Zotero sucht die App über Zotero, auf einem
/// eigenen Thread wie alle Anfragen an Zotero.
#[tauri::command]
pub async fn fulltext_files_export(
    state: State<'_, AppState>,
    review_id: String,
    spec: FilesSpec,
    path: String,
) -> Res<FilesWritten> {
    let (file, me) = (review_path(&state, &uuid(&review_id)?), me(&state)?);
    off_thread(move || {
        let review = Review::open(&file, me).map_err(err)?;
        let link = review.fulltext_overview().map_err(err)?.zotero;
        let zotero_path = |key: &str| link.as_ref().and_then(|l| zotero::file_path(l, key).ok());
        review.write_fulltext_files(&spec, Path::new(&path), &zotero_path).map_err(err)
    })
    .await
}

/// Liest eine Datei mit Volltexten ein; zu welchem Review sie gehört, sagt ihre Kopfzeile.
#[tauri::command]
pub async fn fulltext_files_import(state: State<'_, AppState>, path: String) -> Res<FilesReceived> {
    let file = Path::new(&path);
    let header = fulltext_files::header(file).map_err(err)?;
    let target = review_path(&state, &header.review_id);
    if !target.exists() {
        return Err(tr!("Dieses Review gibt es auf diesem Rechner noch nicht. Lies zuerst das Paket der Leitung ein."));
    }
    let review = Review::open(&target, me(&state)?).map_err(err)?;
    review.receive_fulltext_files(file, &received_dir(&state, &header.review_id)).map_err(err)
}

/// Legt die erhaltenen Volltexte dieses Reviews in den Papierkorb.
#[tauri::command]
pub async fn fulltext_received_remove(state: State<'_, AppState>, review_id: String) -> Res<()> {
    let id = uuid(&review_id)?;
    let review = open(&state, &review_id)?;
    trash_folder(&state, &received_dir(&state, &id), &tr!("Erhaltene Volltexte {}", id))?;
    review.forget_received_folder().map_err(err)
}

/// Pfad eines Volltexts aus Zotero auf diesem Rechner; bei Volltexten aus dem Ordner `None`. Die Anfrage an
/// Zotero läuft auf einem eigenen Thread, die Review-Datei ist dabei nicht geöffnet.
async fn zotero_file(state: &State<'_, AppState>, review_id: &str, record_id: &Uuid) -> Res<Option<PathBuf>> {
    let (link, key) = {
        let review = open(state, review_id)?;
        match review.fulltext_location(record_id).map_err(err)? {
            Location::Folder(_) => return Ok(None),
            Location::Zotero(key) => (review.fulltext_overview().map_err(err)?.zotero, key),
        }
    };
    let link = link.ok_or_else(|| tr!("Der Volltext liegt in Zotero, aber es ist keine Bibliothek verknüpft."))?;
    off_thread(move || zotero::file_path(&link, &key)).await.map(Some)
}

/// Bytes des Volltexts für die Vorschau. Der Kern prüft Pfad und Prüfsumme; die Oberfläche bekommt
/// nur den Inhalt, nie einen Pfad zum Selberlesen.
#[tauri::command]
pub async fn fulltext_read(
    state: State<'_, AppState>,
    review_id: String,
    record_id: String,
) -> Res<tauri::ipc::Response> {
    let record = uuid(&record_id)?;
    let file = zotero_file(&state, &review_id, &record).await?;
    let review = open(&state, &review_id)?;
    Ok(tauri::ipc::Response::new(review.read_fulltext(&record, file.as_deref()).map_err(err)?))
}

/// Öffnet den Volltext im Standardprogramm, nach derselben Prüfung wie die Vorschau.
#[tauri::command]
pub async fn fulltext_open_external(state: State<'_, AppState>, review_id: String, record_id: String) -> Res<()> {
    let record = uuid(&record_id)?;
    let file = zotero_file(&state, &review_id, &record).await?;
    let review = open(&state, &review_id)?;
    review.read_fulltext(&record, file.as_deref()).map_err(err)?;
    let path = match (review.fulltext_location(&record).map_err(err)?, file) {
        (Location::Folder(path), _) => path,
        (_, Some(path)) => path,
        _ => return Err(tr!("Die Datei ist nicht zu finden.")),
    };
    crate::system::open(path).map_err(err)
}

#[tauri::command]
pub async fn zotero_libraries() -> Res<Vec<zotero::Library>> {
    off_thread(zotero::libraries).await
}

#[tauri::command]
pub async fn zotero_link(state: State<'_, AppState>, review_id: String, link: ZoteroLink) -> Res<()> {
    open(&state, &review_id)?.link_zotero(&link).map_err(err)
}

fn linked_zotero(review: &Review) -> Res<ZoteroLink> {
    let link = review.fulltext_overview().map_err(err)?.zotero;
    link.ok_or_else(|| tr!("Es ist keine Zotero-Bibliothek verknüpft."))
}

/// Liest die verknüpfte Bibliothek und schlägt Zuordnungen für die offenen Einträge vor.
#[tauri::command]
pub async fn zotero_suggestions(state: State<'_, AppState>, review_id: String) -> Res<Vec<ZoteroSuggestion>> {
    let link = linked_zotero(&open(&state, &review_id)?)?;
    let items = off_thread(move || zotero::items(&link)).await?;
    open(&state, &review_id)?.zotero_suggestions(&items).map_err(err)
}

/// Bestätigt Zuordnungen. Den Pfad der PDF fragt die App bei Zotero ab; die Oberfläche nennt nur Schlüssel.
/// Fehlt eine PDF auf diesem Rechner, bleibt nur dieser Eintrag offen.
#[tauri::command]
pub async fn zotero_confirm(
    state: State<'_, AppState>,
    review_id: String,
    list: Vec<ZoteroConfirm>,
) -> Res<ZoteroConfirmed> {
    let link = linked_zotero(&open(&state, &review_id)?)?;
    let confirmed = off_thread(move || {
        let mut confirmed = Vec::new();
        for mut item in list {
            item.file = match &item.attachment_key {
                Some(key) => zotero::local_file(&link, key)?,
                None => None,
            };
            confirmed.push(item);
        }
        Ok(confirmed)
    })
    .await?;
    open(&state, &review_id)?.confirm_zotero(&confirmed).map_err(err)
}

// ---------------------------------------------------------------- Stufen

#[tauri::command]
pub async fn stage_open(state: State<'_, AppState>, review_id: String, params: OpenStage) -> Res<StageView> {
    open(&state, &review_id)?.open_stage(&params).map_err(err)
}

#[tauri::command]
pub async fn stage_detail(state: State<'_, AppState>, review_id: String, stage_id: String) -> Res<StageDetail> {
    open(&state, &review_id)?.stage_detail(&uuid(&stage_id)?).map_err(err)
}

#[tauri::command]
pub async fn stage_next(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    sort: Option<String>,
) -> Res<NextRecord> {
    open(&state, &review_id)?.next_record_in(&uuid(&stage_id)?, sort.as_deref().unwrap_or("position")).map_err(err)
}

/// Aufteilung einer Stufe in Teilmengen: Teile, Personen und was die eigene Person tun kann.
#[tauri::command]
pub async fn subsets_get(state: State<'_, AppState>, review_id: String, stage_id: String) -> Res<SubsetsView> {
    open(&state, &review_id)?.subsets(&uuid(&stage_id)?).map_err(err)
}

/// Teilt die Stufe nach einer Regel in `n` Teile; `n` gleich 0 hebt die Aufteilung auf (nur Leitung).
#[tauri::command]
pub async fn subsets_define(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    rule: String,
    n: i64,
    seed: Option<i64>,
) -> Res<SubsetsView> {
    open(&state, &review_id)?.define_subsets(&uuid(&stage_id)?, &rule, n, seed).map_err(err)
}

/// Gibt Teilmengen Personen (nur Leitung). Eine leere Liste gibt den Teil wieder zur Selbstwahl frei.
#[tauri::command]
pub async fn subsets_assign(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    assignments: Vec<SubsetAssignment>,
) -> Res<SubsetsView> {
    open(&state, &review_id)?.assign_subsets(&uuid(&stage_id)?, &assignments).map_err(err)
}

/// Verteilt die genannten Personen reihum auf alle Teilmengen (nur Leitung).
#[tauri::command]
pub async fn subsets_distribute(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    actors: Vec<String>,
) -> Res<SubsetsView> {
    let actors = actors.iter().map(|id| uuid(id)).collect::<Res<Vec<_>>>()?;
    open(&state, &review_id)?.distribute_subsets(&uuid(&stage_id)?, &actors).map_err(err)
}

/// Übernimmt eine freie Teilmenge oder gibt sie wieder ab.
#[tauri::command]
pub async fn subset_claim(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    subset: usize,
    claimed: bool,
) -> Res<SubsetsView> {
    open(&state, &review_id)?.claim_subset(&uuid(&stage_id)?, subset, claimed).map_err(err)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn vote_cast(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    record_id: String,
    decision: String,
    primary_reason: Option<String>,
    reasons: Vec<String>,
    note: String,
) -> Res<()> {
    open(&state, &review_id)?
        .cast_vote(&uuid(&stage_id)?, &record_id, &decision, primary_reason.as_deref(), &reasons, &note)
        .map_err(err)?;
    state.counted.lock().map_err(err)?.decided();
    Ok(())
}

#[tauri::command]
pub async fn stage_records(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    filter: RecordFilter,
) -> Res<RecordList> {
    open(&state, &review_id)?.stage_records(&uuid(&stage_id)?, &filter).map_err(err)
}

#[tauri::command]
pub async fn stage_record(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    record_id: String,
) -> Res<RecordDetail> {
    open(&state, &review_id)?.stage_record(&uuid(&stage_id)?, &record_id).map_err(err)
}

/// Übernimmt die eigenen Entscheidungen aus der Datei eines anderen Programms; ohne `apply` nur
/// die Vorschau.
#[tauri::command]
pub async fn votes_import(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    path: String,
    only: Option<String>,
    apply: bool,
) -> Res<VoteImport> {
    let bytes = std::fs::read(&path).map_err(err)?;
    let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    open(&state, &review_id)?
        .import_votes(&uuid(&stage_id)?, &name, &ort_core::import::decode(&bytes), only.as_deref(), apply)
        .map_err(err)
}

/// Liest das Ergebnis eines KI-Screenings ein, das außerhalb der App lief; ohne `apply` nur die
/// Vorschau.
#[tauri::command]
pub async fn ai_screening_import(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    path: String,
    meta: AiScreeningMeta,
    apply: bool,
) -> Res<AiScreeningImport> {
    let bytes = std::fs::read(&path).map_err(err)?;
    let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    open(&state, &review_id)?
        .import_ai_screening(&uuid(&stage_id)?, &name, &ort_core::import::decode(&bytes), &meta, apply)
        .map_err(err)
}

#[tauri::command]
pub async fn ai_screening_restore(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    entry: String,
) -> Res<()> {
    open(&state, &review_id)?.restore_ai_screening(&uuid(&stage_id)?, &uuid(&entry)?).map_err(err)
}

#[tauri::command]
pub async fn ai_screening_withdraw(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    entry: String,
) -> Res<()> {
    open(&state, &review_id)?.withdraw_ai_screening(&uuid(&stage_id)?, &uuid(&entry)?).map_err(err)
}

/// Relevanzsortierung einer Stufe und der Test fürs Aufhören.
#[tauri::command]
pub async fn ranking_get(state: State<'_, AppState>, review_id: String, stage_id: String) -> Res<RankingView> {
    open(&state, &review_id)?.ranking_view(&uuid(&stage_id)?).map_err(err)
}

/// Schaltet die Relevanzsortierung ein (`classic`) oder aus (`off`); nur die Leitung.
#[tauri::command]
pub async fn ranking_set(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    method: String,
    seed: Option<i64>,
    model: Option<String>,
) -> Res<RankingView> {
    let review = open(&state, &review_id)?;
    let stage = uuid(&stage_id)?;
    review.set_ranking(&stage, &method, seed, model.as_deref()).map_err(err)?;
    review.ranking_view(&stage).map_err(err)
}

/// Beendet die Sichtung einer Screening-Stufe vor dem letzten Eintrag (`stop`) oder nimmt das zurück;
/// nur die Leitung.
#[tauri::command]
pub async fn ranking_stop(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    stop: bool,
    reason: String,
) -> Res<RankingView> {
    let review = open(&state, &review_id)?;
    let stage = uuid(&stage_id)?;
    review.stop_screening(&stage, stop, &reason).map_err(err)?;
    review.ranking_view(&stage).map_err(err)
}

/// Fortschritt beim Berechnen der Bedeutungsvektoren einer Stufe.
#[derive(Serialize)]
pub struct VectorProgress {
    pub done: usize,
    pub total: usize,
}

/// Fortschritt beim Bewerten durch die KI; `failed` sind Einträge, deren Antwort keine Zahl war.
#[derive(Serialize)]
pub struct PriorProgress {
    pub done: usize,
    pub total: usize,
    pub failed: Vec<String>,
}

/// Lässt die KI die nächste Portion Einträge einer Stufe bewerten und vermerkt die Bewertungen im Log
/// (Leitung). Die Oberfläche ruft das, bis nichts mehr fehlt; `skip` sind Einträge, deren Antwort sich
/// schon nicht lesen ließ. `ai_cancel` mit `request_id` hält vor der nächsten Anfrage an; was bis dahin
/// bewertet ist, wird vermerkt.
#[tauri::command]
pub async fn ranking_prior(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    request_id: String,
    skip: Vec<String>,
) -> Res<PriorProgress> {
    let stage = uuid(&stage_id)?;
    let job = {
        let review = open(&state, &review_id)?;
        let own = settings::resolve(&Settings::load(&state.data_dir), &review.project_settings().map_err(err)?);
        review.prior_job(&stage, own.ai_publication, &skip).map_err(err)?
    };
    let mut failed = Vec::new();
    if job.requests.is_empty() {
        return Ok(PriorProgress { done: job.total - job.missing, total: job.total, failed });
    }
    let (access, key) = ai_access(&state)?;
    let model = access.model.trim().to_string();
    let _running = state.busy.start();
    let mut scores = Vec::new();
    let mut problem = None;
    for (id, request) in job.requests {
        if state.cancelled.lock().map_err(err)?.remove(&request_id) {
            break;
        }
        let (a, k, m) = (access.clone(), key.clone(), request.messages);
        state.counted.lock().map_err(err)?.request(&access.url, &model);
        match tauri::async_runtime::spawn_blocking(move || ai::complete(&a, k.as_deref(), &m)).await.map_err(err)? {
            Ok(text) => match ort_core::prior::parse(&text) {
                Some(score) => scores.push((id, score)),
                None => failed.push(id),
            },
            Err(e) => {
                problem = Some(e);
                break;
            }
        }
    }
    if !scores.is_empty() {
        open(&state, &review_id)?.record_prior(&stage, &model, &job.prompt_sha256, &scores).map_err(err)?;
    }
    if let Some(p) = problem {
        return Err(p);
    }
    Ok(PriorProgress { done: job.total - job.missing + scores.len(), total: job.total, failed })
}

/// Holt die Bedeutungsvektoren für die nächste Portion der Texte einer Stufe über den eingestellten
/// KI-Zugang und legt sie auf diesem Rechner ab. Die Oberfläche ruft das, bis nichts mehr fehlt; Anhalten
/// heißt, nicht weiter zu rufen.
#[tauri::command]
pub async fn ranking_embed(state: State<'_, AppState>, review_id: String, stage_id: String) -> Res<VectorProgress> {
    let job = open(&state, &review_id)?.ranking_vector_job(&uuid(&stage_id)?).map_err(err)?;
    if job.texts.is_empty() {
        return Ok(VectorProgress { done: job.total, total: job.total });
    }
    let access = Settings::load(&state.data_dir).ai;
    if !access.enabled || access.url.trim().is_empty() {
        return Err(tr!("Die KI ist nicht eingerichtet. Trage in den Einstellungen die Adresse ein."));
    }
    let key = state.identities.secret(ai::KEY_NAME)?;
    let _running = state.busy.start();
    let (model, texts) = (job.model.clone(), job.texts.clone());
    state.counted.lock().map_err(err)?.request(&access.url, &model);
    let vectors = tauri::async_runtime::spawn_blocking(move || ai::embed(&access, key.as_deref(), &model, &texts))
        .await
        .map_err(err)??;
    let items: Vec<(String, Vec<f32>)> = job.texts.iter().map(|t| ort_core::embeddings::key(t)).zip(vectors).collect();
    ort_core::embeddings::put(&job.model, &items).map_err(err)?;
    let left = job.missing - items.len().min(job.missing);
    Ok(VectorProgress { done: job.total - left.min(job.total), total: job.total })
}

/// Erweitert die Prüfmenge einer Stufe; ohne `apply` nur die Vorschau.
#[tauri::command]
pub async fn verification_extend(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    spec: ExtendSpec,
    apply: bool,
) -> Res<ExtensionPreview> {
    open(&state, &review_id)?.extend_verification(&uuid(&stage_id)?, &spec, apply).map_err(err)
}

#[tauri::command]
pub async fn verification_withdraw(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    extension: String,
) -> Res<()> {
    open(&state, &review_id)?.withdraw_extension(&uuid(&stage_id)?, &uuid(&extension)?).map_err(err)
}

#[tauri::command]
pub async fn rules_get(state: State<'_, AppState>, review_id: String) -> Res<RulesView> {
    open(&state, &review_id)?.rules().map_err(err)
}

/// Neue Konsens-Regeln für das Projekt und je Station; ergibt eine neue Version der Vorlage.
#[tauri::command]
pub async fn rules_set(
    state: State<'_, AppState>,
    review_id: String,
    defaults: Rules,
    stations: BTreeMap<String, RuleOverrides>,
    agreements: Option<BTreeMap<String, GateCheck>>,
    change_note: String,
) -> Res<i64> {
    open(&state, &review_id)?
        .set_rules(&defaults, &stations, &agreements.unwrap_or_default(), &change_note)
        .map_err(err)
}

/// Stand der Einrichtung für den Assistenten.
#[tauri::command]
pub async fn setup_get(state: State<'_, AppState>, review_id: String) -> Res<SetupView> {
    open(&state, &review_id)?.setup().map_err(err)
}

/// Ablauf anpassen: Stationen weglassen, umbenennen, Gates ändern.
#[tauri::command]
pub async fn stations_adjust(
    state: State<'_, AppState>,
    review_id: String,
    changes: Vec<StationChange>,
    change_note: String,
) -> Res<i64> {
    open(&state, &review_id)?.adjust_stations(&changes, &change_note).map_err(err)
}

/// Teilmengen-Vorgabe einer Station festlegen oder zurücknehmen (`plan` leer).
#[tauri::command]
pub async fn subsets_plan(
    state: State<'_, AppState>,
    review_id: String,
    station: String,
    plan: Option<SubsetPlan>,
    change_note: String,
) -> Res<i64> {
    open(&state, &review_id)?.plan_subsets(&station, plan.as_ref(), &change_note).map_err(err)
}

/// Übernimmt die eigenen Stimmen aus einer früheren Runde derselben Station; ohne `apply` nur die
/// Vorschau.
#[tauri::command]
pub async fn votes_carry(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    from_stage: String,
    apply: bool,
) -> Res<VoteImport> {
    open(&state, &review_id)?.carry_votes(&uuid(&stage_id)?, &uuid(&from_stage)?, apply).map_err(err)
}

/// Pilotrunden mit demselben Formular, aus denen sich abgeglichene Werte übernehmen lassen.
#[tauri::command]
pub async fn form_carry_sources(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
) -> Res<Vec<ort_core::forms::FormCarrySource>> {
    open(&state, &review_id)?.form_carry_sources(&uuid(&stage_id)?).map_err(err)
}

/// Übernimmt die abgeglichenen Werte eines Pilots als eigene Werte; ohne `apply` nur die Vorschau.
#[tauri::command]
pub async fn form_values_carry(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    from_stage: String,
    apply: bool,
) -> Res<ort_core::forms::FormCarry> {
    open(&state, &review_id)?.carry_form_values(&uuid(&stage_id)?, &uuid(&from_stage)?, apply).map_err(err)
}

/// Frühere Runden (auch der Pilot), aus denen die Person eigene Stimmen in diese Runde übernehmen kann.
#[tauri::command]
pub async fn votes_carry_sources(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
) -> Res<Vec<ort_core::service::CarrySource>> {
    open(&state, &review_id)?.carry_sources(&uuid(&stage_id)?).map_err(err)
}

/// Ändert die Regeln einer offenen Runde mit Begründung.
#[tauri::command]
pub async fn stage_rules_change(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    changes: RuleChanges,
    reason: String,
) -> Res<StageView> {
    open(&state, &review_id)?.change_stage_rules(&uuid(&stage_id)?, &changes, &reason).map_err(err)
}

#[tauri::command]
pub async fn record_flag(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    record_id: String,
    note: String,
) -> Res<()> {
    open(&state, &review_id)?.flag_undecidable(&uuid(&stage_id)?, &record_id, &note).map_err(err)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn consensus_record(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    record_id: String,
    decision: String,
    primary_reason: Option<String>,
    lead: Option<bool>,
    note: Option<String>,
) -> Res<()> {
    // Ohne `lead` bleibt die Methode leer: Der Kern setzt sie nach der Klärungsregel der Stufe.
    let method = if lead.unwrap_or(false) { "lead" } else { "" };
    open(&state, &review_id)?
        .record_consensus(
            &uuid(&stage_id)?,
            &record_id,
            &decision,
            method,
            primary_reason.as_deref(),
            &[],
            note.as_deref().unwrap_or_default(),
        )
        .map_err(err)?;
    state.counted.lock().map_err(err)?.decided();
    Ok(())
}

#[tauri::command]
pub async fn stage_unblind(state: State<'_, AppState>, review_id: String, stage_id: String) -> Res<()> {
    open(&state, &review_id)?.unblind_stage(&uuid(&stage_id)?).map_err(err)
}

#[tauri::command]
pub async fn stage_close(state: State<'_, AppState>, review_id: String, stage_id: String) -> Res<Snapshot> {
    let snapshot = open(&state, &review_id)?.close_stage(&uuid(&stage_id)?).map_err(err)?;
    stamp_if_due(&state, &review_id, false).await;
    Ok(snapshot)
}

/// Was das Gate beim Schließen ergäbe; `None`, wenn die Station keines hat.
#[tauri::command]
pub async fn stage_gate(state: State<'_, AppState>, review_id: String, stage_id: String) -> Res<Option<GateResult>> {
    open(&state, &review_id)?.gate_preview(&uuid(&stage_id)?).map_err(err)
}

#[tauri::command]
pub async fn gate_override(state: State<'_, AppState>, review_id: String, station: String, reason: String) -> Res<()> {
    open(&state, &review_id)?.override_gate(&station, &reason).map_err(err)
}

#[tauri::command]
pub async fn stage_conflicts(state: State<'_, AppState>, review_id: String, stage_id: String) -> Res<Vec<Conflict>> {
    open(&state, &review_id)?.conflicts(&uuid(&stage_id)?).map_err(err)
}

/// Ausschlüsse mit verschiedenen Hauptgründen; halten nichts auf.
#[tauri::command]
pub async fn stage_reason_differences(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
) -> Res<Vec<Conflict>> {
    open(&state, &review_id)?.reason_differences(&uuid(&stage_id)?).map_err(err)
}

#[tauri::command]
pub async fn stage_summary(state: State<'_, AppState>, review_id: String, stage_id: String) -> Res<Summary> {
    open(&state, &review_id)?.summary(&uuid(&stage_id)?).map_err(err)
}

/// Schreibt den Stand einer Screening-Stufe als `csv` oder `json`.
#[tauri::command]
pub async fn stage_export(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    format: String,
    path: String,
) -> Res<()> {
    let content = open(&state, &review_id)?.stage_file(&uuid(&stage_id)?, &format).map_err(err)?;
    std::fs::write(path, content).map_err(err)
}

// ---------------------------------------------------------------- Bericht

/// Eingeschlossene Quellen mit Bündeln und Quellenart.
#[tauri::command]
pub async fn sources(state: State<'_, AppState>, review_id: String) -> Res<SourceList> {
    open(&state, &review_id)?.sources().map_err(err)
}

/// Bündelt Einträge zu einer Quelle; mit `study_id` wird ein bestehendes Bündel ersetzt.
#[tauri::command]
pub async fn study_link(
    state: State<'_, AppState>,
    review_id: String,
    study_id: Option<String>,
    label: String,
    records: Vec<String>,
    primary: String,
) -> Res<String> {
    let study_id = study_id.as_deref().map(uuid).transpose()?;
    let records = records.iter().map(|id| uuid(id)).collect::<Res<Vec<Uuid>>>()?;
    let review = open(&state, &review_id)?;
    review.link_study(study_id, &label, &records, &uuid(&primary)?).map(|id| id.to_string()).map_err(err)
}

#[tauri::command]
pub async fn study_dissolve(state: State<'_, AppState>, review_id: String, study_id: String) -> Res<()> {
    open(&state, &review_id)?.dissolve_study(&uuid(&study_id)?).map_err(err)
}

#[tauri::command]
pub async fn source_type_set(
    state: State<'_, AppState>,
    review_id: String,
    records: Vec<String>,
    source_type: String,
) -> Res<usize> {
    let records = records.iter().map(|id| uuid(id)).collect::<Res<Vec<Uuid>>>()?;
    open(&state, &review_id)?.set_source_type(&records, &source_type).map_err(err)
}

#[tauri::command]
pub async fn report(state: State<'_, AppState>, review_id: String, lang: Option<String>) -> Res<Report> {
    let review = open(&state, &review_id)?;
    in_language(lang.as_deref(), || review.report())?.map_err(err)
}

/// Meta-Aggregation nach JBI: Kategorien und synthetisierte Befunde über den abgeglichenen Befunden.
#[tauri::command]
pub async fn meta_aggregation_get(
    state: State<'_, AppState>,
    review_id: String,
) -> Res<Option<ort_core::synthesis::MetaView>> {
    open(&state, &review_id)?.meta_aggregation().map_err(err)
}

/// Hält den ganzen Stand der Meta-Aggregation fest (nur Leitung).
#[tauri::command]
pub async fn meta_aggregation_set(
    state: State<'_, AppState>,
    review_id: String,
    meta: ort_core::synthesis::MetaAggregation,
) -> Res<ort_core::synthesis::MetaView> {
    open(&state, &review_id)?.set_meta_aggregation(&meta).map_err(err)
}

/// Hält die Registrierung des Protokolls fest; ein weiterer Eintrag berichtigt die Angaben.
#[tauri::command]
pub async fn protocol_register(
    state: State<'_, AppState>,
    review_id: String,
    registered_on: String,
    registry: String,
    identifier: String,
    note: String,
) -> Res<Protocol> {
    let protocol =
        open(&state, &review_id)?.register_protocol(&registered_on, &registry, &identifier, &note).map_err(err)?;
    stamp_if_due(&state, &review_id, false).await;
    Ok(protocol)
}

/// Mitgelieferte Leitlinien: Zusammenfassungen je Vorlage mit Verweis auf das Original.
#[tauri::command]
pub async fn guidance_list() -> Res<Vec<Guideline>> {
    Ok(guidance::guidelines())
}

/// Registrierungsformular mit Vorschlägen aus dem Review und den eigenen Texten.
#[tauri::command]
pub async fn registration_draft(
    state: State<'_, AppState>,
    review_id: String,
    lang: Option<String>,
) -> Res<RegistrationDraft> {
    let review = open(&state, &review_id)?;
    in_language(lang.as_deref(), || review.registration_draft())?.map_err(err)
}

/// Hält den eigenen Text zu einem Feld fest; ein leerer Text nimmt ihn zurück.
#[tauri::command]
pub async fn registration_answer(
    state: State<'_, AppState>,
    review_id: String,
    key: String,
    text: String,
    lang: Option<String>,
) -> Res<RegistrationDraft> {
    let review = open(&state, &review_id)?;
    in_language(lang.as_deref(), || review.draft_registration(&key, &text))?.map_err(err)
}

/// Liest eine öffentliche Registrierung bei OSF und verteilt ihre Texte auf die Felder des Formulars.
/// Im Review ändert sich dabei nichts; das geschieht erst mit `registration_import`.
#[tauri::command]
pub async fn registration_osf_fetch(source: String) -> Res<OsfImport> {
    tauri::async_runtime::spawn_blocking(move || osf::fetch(&source)).await.map_err(err)?
}

/// Übernimmt Texte aus einer bestehenden Registrierung als eigene Texte. Ohne `replace` bleiben Felder,
/// die schon einen eigenen Text haben, wie sie sind.
#[tauri::command]
pub async fn registration_import(
    state: State<'_, AppState>,
    review_id: String,
    answers: BTreeMap<String, String>,
    replace: bool,
    lang: Option<String>,
) -> Res<RegistrationDraft> {
    let review = open(&state, &review_id)?;
    in_language(lang.as_deref(), || review.import_registration(&answers, replace))?.map_err(err)
}

/// Schreibt die Vorbereitung als Markdown: je Feld der Name im Register und der Text zum Kopieren.
/// Mit `lang` in dieser Sprache statt in der der App.
#[tauri::command]
pub async fn registration_export(
    state: State<'_, AppState>,
    review_id: String,
    path: String,
    lang: Option<String>,
) -> Res<()> {
    let review = open(&state, &review_id)?;
    let text = in_language(lang.as_deref(), || review.registration_markdown())?.map_err(err)?;
    std::fs::write(path, text).map_err(err)
}

/// Schreibt eine Datei des Berichts, etwa Diagramm, Tabelle, Methodentext oder Checkliste. Mit `lang`
/// in dieser Sprache statt in der der App.
#[tauri::command]
pub async fn report_export(
    state: State<'_, AppState>,
    review_id: String,
    kind: String,
    path: String,
    lang: Option<String>,
) -> Res<()> {
    let review = open(&state, &review_id)?;
    let file = in_language(lang.as_deref(), || review.report_file(&kind))?.map_err(err)?;
    std::fs::write(path, file.content).map_err(err)?;
    // In einem Übungsreview ist damit der Schritt „Bericht“ getan; sonst geschieht nichts.
    review.note_lesson("report").map(|_| ()).map_err(err)
}

/// Speichert das Flussdiagramm als PNG. Das Bild zeichnet die Oberfläche aus dem SVG des Kerns; hier
/// wird nur geprüft, dass es ein PNG ist, und geschrieben.
#[tauri::command]
pub async fn report_export_png(path: String, data: String) -> Res<()> {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    let bytes = STANDARD.decode(data.as_bytes()).map_err(|_| tr!("Das Bild ließ sich nicht lesen."))?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(tr!("Das Bild ließ sich nicht lesen."));
    }
    std::fs::write(path, bytes).map_err(err)
}

// ---------------------------------------------------------------- Reproduktionspaket

/// Zahlen für den Dialog vor dem Erstellen des Reproduktionspakets.
#[tauri::command]
pub async fn publication_preview(state: State<'_, AppState>, review_id: String) -> Res<publication::Preview> {
    open(&state, &review_id)?.publication_preview().map_err(err)
}

/// Erstellt das Reproduktionspaket als Unterordner von `folder` und gibt dessen Pfad zurück. Bericht und
/// README erscheinen mit `lang` in dieser Sprache statt in der der App.
#[tauri::command]
pub async fn publication_export(
    state: State<'_, AppState>,
    review_id: String,
    folder: String,
    details: publication::Details,
    lang: Option<String>,
) -> Res<String> {
    // Der Zeitstempel muss vor der Bestätigung der Leitung im Log stehen, damit das Paket ihn enthält.
    stamp_if_due(&state, &review_id, true).await;
    let review = open(&state, &review_id)?;
    let files = in_language(lang.as_deref(), || review.export_publication(&details))?.map_err(err)?;
    let target = Path::new(&folder).join(format!("reproduktionspaket-{}", &now_timestamp()[..10]));
    std::fs::create_dir_all(&target).map_err(err)?;
    for file in files {
        std::fs::write(target.join(&file.filename), file.content).map_err(err)?;
    }
    Ok(target.to_string_lossy().to_string())
}

// ---------------------------------------------------------------- Formulare

#[tauri::command]
pub async fn forms(state: State<'_, AppState>, review_id: String) -> Res<FormsView> {
    open(&state, &review_id)?.forms().map_err(err)
}

#[tauri::command]
pub async fn form_publish(state: State<'_, AppState>, review_id: String, data: Value) -> Res<Form> {
    open(&state, &review_id)?.publish_form(&data).map_err(err)
}

#[tauri::command]
pub async fn form_confirm(state: State<'_, AppState>, review_id: String, form_id: String) -> Res<()> {
    open(&state, &review_id)?.confirm_form(&uuid(&form_id)?).map_err(err)
}

#[tauri::command]
pub async fn form_stage(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    rounds: Option<bool>,
) -> Res<FormStageView> {
    open(&state, &review_id)?.form_stage_in(&uuid(&stage_id)?, rounds.unwrap_or(false)).map_err(err)
}

#[tauri::command]
pub async fn form_entry(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    record_id: String,
) -> Res<FormEntryView> {
    open(&state, &review_id)?.form_entry(&uuid(&stage_id)?, &record_id).map_err(err)
}

/// Hält den Wert eines Feldes fest, optional mit der Stelle im Volltext (`{page, highlight?}`).
/// `false`, wenn er schon so dastand.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn form_value(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    record_id: String,
    field: String,
    value: Value,
    source: Option<Value>,
    group_index: Option<i64>,
) -> Res<bool> {
    open(&state, &review_id)?
        .record_form_value_at(&uuid(&stage_id)?, &record_id, &field, group_index.unwrap_or(0), &value, source.as_ref())
        .map_err(err)
}

/// Entfernt einen eigenen Eintrag eines wiederholbaren Abschnitts; gibt die Zahl der geleerten Felder zurück.
#[tauri::command]
pub async fn form_instance_remove(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    record_id: String,
    section: String,
    group_index: i64,
) -> Res<usize> {
    open(&state, &review_id)?.remove_form_instance(&uuid(&stage_id)?, &record_id, &section, group_index).map_err(err)
}

#[tauri::command]
pub async fn form_complete(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    record_id: String,
    seconds: Option<i64>,
) -> Res<()> {
    open(&state, &review_id)?.complete_form_entry(&uuid(&stage_id)?, &record_id, seconds).map_err(err)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn form_consensus(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    record_id: String,
    field: String,
    value: Value,
    note: String,
    instance: Option<String>,
) -> Res<()> {
    open(&state, &review_id)?
        .record_form_consensus_at(&uuid(&stage_id)?, &record_id, &field, instance.as_deref(), &value, &note)
        .map_err(err)
}

#[tauri::command]
pub async fn form_frequencies(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    rounds: Option<bool>,
) -> Res<Vec<Frequency>> {
    open(&state, &review_id)?.form_frequencies_in(&uuid(&stage_id)?, rounds.unwrap_or(false)).map_err(err)
}

/// Schreibt die Tabelle (`table`) oder die Häufigkeiten (`frequencies`) einer Formular-Stufe als CSV oder
/// beides als JSON (`json`); mit `rounds` über alle Runden der Station.
#[tauri::command]
pub async fn form_export(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    kind: String,
    path: String,
    rounds: Option<bool>,
) -> Res<()> {
    let file =
        open(&state, &review_id)?.form_file_in(&uuid(&stage_id)?, &kind, rounds.unwrap_or(false)).map_err(err)?;
    std::fs::write(path, file.content).map_err(err)
}

// ---------------------------------------------------------------- Austausch

/// Speichert das Paket für ein Mitglied, für genau diese Person verschlüsselt.
#[tauri::command]
pub async fn package_export(state: State<'_, AppState>, review_id: String, actor_id: String, path: String) -> Res<()> {
    let review = open(&state, &review_id)?;
    let file = review.sealed_package(&uuid(&actor_id)?).map_err(err)?;
    std::fs::write(path, file.text).map_err(err)?;
    // In einem Übungsreview ist damit der Schritt „Paket speichern“ getan.
    review.note_lesson("package").map_err(err)?;
    Ok(())
}

/// Speichert die eigene Rückmeldung, für die Leitung verschlüsselt. Leiten mehrere Personen, entsteht je Person
/// eine Datei neben dem gewählten Pfad, mit ihrem Namen dahinter.
#[tauri::command]
pub async fn return_export(state: State<'_, AppState>, review_id: String, path: String) -> Res<Vec<SealedFile>> {
    let review = open(&state, &review_id)?;
    let files = review.sealed_returns().map_err(err)?;
    let chosen = Path::new(&path);
    for file in &files {
        let target = if files.len() == 1 {
            chosen.to_path_buf()
        } else {
            let stem = chosen.file_stem().and_then(|s| s.to_str()).unwrap_or("rueckmeldung");
            let name: String = file.name.chars().map(|c| if "/\\:".contains(c) { '_' } else { c }).collect();
            let extension = chosen.extension().and_then(|e| e.to_str()).unwrap_or("ortvotes");
            chosen.with_file_name(format!("{stem} – {name}.{extension}"))
        };
        std::fs::write(target, &file.text).map_err(err)?;
    }
    review.note_lesson("return").map_err(err)?;
    Ok(files)
}

#[derive(Serialize)]
pub struct BundleImported {
    review_id: Uuid,
    title: String,
    created: bool,
    report: MergeReport,
    /// Mit diesem Paket wurde das Review zum Übungsreview des Lernmoduls zu zweit (eingeladenes Mitglied).
    lesson: bool,
}

/// Paket oder Rückmeldung einlesen, auch versiegelt aus dem gemeinsamen Ordner. Ein Paket zu einem
/// unbekannten Review legt es neu an; stammt die Datei aus einem gemeinsamen Ordner, ist er damit verknüpft.
#[tauri::command]
pub async fn bundle_import(state: State<'_, AppState>, path: String) -> Res<BundleImported> {
    let me = me(&state)?;
    // Für wen eine fremde Datei ist, weiß nur das Review auf diesem Rechner, falls es schon da ist.
    let name_of = |review: &Uuid, actor: &Uuid| {
        let path = review_path(&state, review);
        let review = path.exists().then(|| Review::open(&path, me.clone()).ok()).flatten()?;
        review.store().person_name(actor).ok().flatten()
    };
    let bundle = sealed::read_file_named(Path::new(&path), &me, &name_of).map_err(err)?;
    let target = review_path(&state, &bundle.review_id);
    let (created, review, report) = if target.exists() {
        let review = Review::open(&target, me).map_err(err)?;
        let report = exchange::merge(&review, &bundle).map_err(err)?;
        (false, review, report)
    } else {
        let (review, report) = exchange::create_from_package(&target, me, &bundle).map_err(err)?;
        (true, review, report)
    };
    review.adopt_shared_folder(Path::new(&path)).map_err(err)?;
    let lesson = review.adopt_lesson(&lessons_dir(&state)).map_err(err)?;
    Ok(BundleImported { review_id: bundle.review_id, title: bundle.title, created, report, lesson })
}

/// Der gemeinsame Ordner dieses Reviews auf diesem Rechner und wann zuletzt abgeglichen wurde.
#[tauri::command]
pub async fn shared_status(state: State<'_, AppState>, review_id: String) -> Res<SharedStatus> {
    open(&state, &review_id)?.shared_status().map_err(err)
}

/// Die Hinweise früherer Abgleiche (Abweisungen, zu spät angekommene Arbeit) sind gesehen.
#[tauri::command]
pub async fn shared_notes_ack(state: State<'_, AppState>, review_id: String) -> Res<()> {
    open(&state, &review_id)?.acknowledge_shared_notes().map_err(err)
}

/// Verknüpft den gemeinsamen Ordner; ohne Pfad wird die Verknüpfung gelöst. Im Ordner ändert das nichts.
#[tauri::command]
pub async fn shared_folder_set(state: State<'_, AppState>, review_id: String, path: Option<String>) -> Res<()> {
    open(&state, &review_id)?.set_shared_folder(path.as_deref().map(Path::new)).map_err(err)
}

/// Gleicht mit dem gemeinsamen Ordner ab: Neues einlesen, den eigenen Stand ablegen. Bei einem großen
/// Review dauert das einige Sekunden.
#[tauri::command]
pub async fn shared_sync(state: State<'_, AppState>, review_id: String) -> Res<SyncReport> {
    let (path, me, lessons) = (review_path(&state, &uuid(&review_id)?), me(&state)?, lessons_dir(&state));
    let lang = i18n::current();
    let _running = state.busy.start();
    tauri::async_runtime::spawn_blocking(move || {
        // Nacheinander: Zwei Abgleiche zugleich (beim Öffnen und per Knopf) kämen sich in der Datei in die Quere.
        static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        i18n::with(lang, || {
            let review = Review::open(&path, me).map_err(err)?;
            let report = review.sync_shared().map_err(err)?;
            // Kam das Paket des Lernmoduls zu zweit über den gemeinsamen Ordner, beginnt es auch so.
            review.adopt_lesson(&lessons).map_err(err)?;
            Ok(report)
        })
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn chain_verify(state: State<'_, AppState>, review_id: String) -> Res<ChainReport> {
    let review = open(&state, &review_id)?;
    let report = review.verify_chain().map_err(err)?;
    review.note_lesson("verify").map_err(err)?;
    Ok(report)
}

/// Öffnet eine DOI oder einen Link im Standardbrowser. Nur https.
#[tauri::command]
pub async fn open_url(url: String) -> Res<()> {
    if !url.starts_with("https://") {
        return Err(tr!("Nur https-Links werden geöffnet."));
    }
    crate::system::open(&url).map_err(err)
}

/// Öffnet eine Rückmeldung an die Entwicklung als Entwurf im Mailprogramm (`email`) oder als ausgefülltes
/// Issue-Formular im Browser (`github`). Gesendet wird erst dort.
#[tauri::command]
pub async fn feedback_open(channel: String, kind: String, title: String, body: String) -> Res<()> {
    let url = crate::feedback::link(&channel, &kind, &title, &body, &crate::feedback::system())?;
    crate::system::open(&url).map_err(err)
}

/// Öffnet ein festes Ziel im Browser: Handbuch (`guide`, `guide:<Seite>`), Datenschutzerklärung (`privacy`),
/// Nutzungsbedingungen (`terms`), Kaffee (`coffee`) oder das Repository (`star`). Die Adressen stehen in Rust.
#[tauri::command]
pub async fn link_open(which: String) -> Res<()> {
    let url =
        crate::feedback::target(&which, i18n::current()).ok_or_else(|| tr!("Dieses Ziel kennt die App nicht."))?;
    crate::system::open(&url).map_err(err)
}

/// Version der App, für „Über Lamella“.
#[tauri::command]
pub async fn app_version() -> Res<String> {
    Ok(env!("CARGO_PKG_VERSION").to_string())
}

/// Zählt diesen Start und sagt, ob die App jetzt um Unterstützung bitten darf. Einmal je Start aufrufen.
#[tauri::command]
pub async fn support_due(state: State<'_, AppState>) -> Res<bool> {
    Ok(crate::feedback::support_start(&state.data_dir))
}

/// Antwort auf die Bitte um Unterstützung: `coffee`, `feedback`, `star` oder `later`. Danach ist eine Weile Ruhe.
#[tauri::command]
pub async fn support_answered(state: State<'_, AppState>, answer: String) -> Res<()> {
    crate::feedback::support_answered(&state.data_dir, &answer);
    Ok(())
}

// ---------------------------------------------------------------- Markierungen im Volltext

/// Markierungen zum Volltext eines Eintrags, die die Person sehen darf.
#[tauri::command]
pub async fn highlights(state: State<'_, AppState>, review_id: String, record_id: String) -> Res<Vec<Highlight>> {
    open(&state, &review_id)?.highlights(&uuid(&record_id)?).map_err(err)
}

#[tauri::command]
pub async fn highlight_add(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    record_id: String,
    highlight: NewHighlight,
) -> Res<Highlight> {
    open(&state, &review_id)?.add_highlight(&uuid(&stage_id)?, &uuid(&record_id)?, &highlight).map_err(err)
}

/// Ändert Farbe und Kommentar einer eigenen Markierung.
#[tauri::command]
pub async fn highlight_update(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    record_id: String,
    highlight_id: String,
    color: String,
    note: String,
) -> Res<Highlight> {
    open(&state, &review_id)?
        .update_highlight(&uuid(&stage_id)?, &uuid(&record_id)?, &uuid(&highlight_id)?, &color, &note)
        .map_err(err)
}

#[tauri::command]
pub async fn highlight_remove(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    record_id: String,
    highlight_id: String,
) -> Res<()> {
    open(&state, &review_id)?
        .remove_highlight(&uuid(&stage_id)?, &uuid(&record_id)?, &uuid(&highlight_id)?)
        .map_err(err)
}

// ---------------------------------------------------------------- KI-Vorschlag

/// Ein Vorschlag der KI, wie er im Log steht, und der Prompt, der dafür gesendet wurde.
#[derive(Serialize)]
pub struct AiSuggestionView {
    suggestion: SuggestionInfo,
    prompt: String,
}

/// Zugang zur KI, wie er eingestellt ist. Ohne Adresse oder Modell gibt es keine Anfrage.
fn ai_access(state: &AppState) -> Res<(settings::Ai, Option<String>)> {
    let access = Settings::load(&state.data_dir).ai;
    if !access.enabled || access.url.is_empty() || access.model.trim().is_empty() {
        return Err(tr!("Die KI ist nicht eingerichtet. Trage in den Einstellungen Adresse und Modell ein."));
    }
    Ok((access, state.identities.secret(ai::KEY_NAME)?))
}

/// Sendet die Anfrage und merkt sich im Review, wie lange die Antwort brauchte. Wurde die Anfrage
/// inzwischen abgebrochen (`ai_cancel` mit derselben Kennung), verfällt die Antwort: Der Aufrufer vermerkt
/// dann nichts.
async fn ai_answer(
    state: &AppState,
    review_id: &str,
    kind: &str,
    request_id: &str,
    access: settings::Ai,
    key: Option<String>,
    messages: Vec<ort_core::ai::Message>,
) -> Res<String> {
    let model = access.model.trim().to_string();
    let started = std::time::Instant::now();
    let _running = state.busy.start();
    state.counted.lock().map_err(err)?.request(&access.url, &model);
    let answer = tauri::async_runtime::spawn_blocking(move || ai::complete(&access, key.as_deref(), &messages)).await;
    let cancelled = state.cancelled.lock().map_err(err)?.remove(request_id);
    let answer = answer.map_err(err)??;
    let seconds = u32::try_from(started.elapsed().as_secs()).unwrap_or(u32::MAX).max(1);
    open(state, review_id)?.record_ai_duration(kind, &model, seconds).map_err(err)?;
    if cancelled {
        return Err(tr!("Die Anfrage wurde abgebrochen. Es wurde nichts vermerkt."));
    }
    Ok(answer)
}

/// Bricht eine laufende Anfrage an die KI ab: Ihre Antwort wird verworfen und nicht im Log vermerkt.
/// Die Anfrage selbst läuft bei der KI zu Ende.
#[tauri::command]
pub async fn ai_cancel(state: State<'_, AppState>, request_id: String) -> Res<()> {
    state.cancelled.lock().map_err(err)?.insert(request_id);
    Ok(())
}

/// Erwartete Dauer einer Anfrage (`screening` oder `extraction`) mit dem eingestellten Modell, aus den
/// bisherigen Anfragen dieses Reviews auf diesem Rechner.
#[tauri::command]
pub async fn ai_expected(
    state: State<'_, AppState>,
    review_id: String,
    kind: String,
) -> Res<Option<settings::AiExpected>> {
    let model = Settings::load(&state.data_dir).ai.model;
    open(&state, &review_id)?.ai_expected(&kind, &model).map_err(err)
}

/// Holt einen Vorschlag der KI zu einem Eintrag und vermerkt ihn im Log. Die Stimme gibt danach die Person ab.
#[tauri::command]
pub async fn ai_suggest(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    record_id: String,
    request_id: String,
) -> Res<AiSuggestionView> {
    let stage = uuid(&stage_id)?;
    // Erst Rechte und Stufe prüfen, dann den Zugang: Wer nicht schreiben darf, erfährt das zuerst.
    // Die Datei des Reviews bleibt nicht offen, solange die KI rechnet.
    let request = {
        let review = open(&state, &review_id)?;
        let own = settings::resolve(&Settings::load(&state.data_dir), &review.project_settings().map_err(err)?);
        let options = ort_core::ai::Options { template: own.ai_prompt, publication: own.ai_publication };
        review.ai_request(&stage, &record_id, &options).map_err(err)?
    };
    let (access, key) = ai_access(&state)?;
    let model = access.model.trim().to_string();
    let answer = ai_answer(&state, &review_id, "screening", &request_id, access, key, request.messages.clone()).await?;
    let suggestion = open(&state, &review_id)?
        .record_ai_suggestion(&stage, &record_id, &model, &request.prompt_sha256, &answer)
        .map_err(|e| format!("{e}\n\n{}", ai::excerpt(&answer, 1500)))?;
    Ok(AiSuggestionView { suggestion, prompt: request.prompt() })
}

/// Holt einen Vorschlag der KI für die Felder des Formulars zu einer Quelle und vermerkt ihn im Log.
/// `pages` ist der Text des Volltexts je Seite, wie ihn die Oberfläche aus dem PDF gelesen hat;
/// `fulltext_id` der Eintrag der Quelle, zu dem die Datei gehört. Eingetragen wird damit noch nichts.
#[tauri::command]
pub async fn ai_extract(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    record_id: String,
    fulltext_id: String,
    pages: Vec<String>,
    request_id: String,
) -> Res<ExtractionInfo> {
    let stage = uuid(&stage_id)?;
    // Erst Rechte und Stufe prüfen, dann den Zugang: Wer nicht schreiben darf, erfährt das zuerst.
    // Die Datei des Reviews bleibt nicht offen, solange die KI rechnet.
    let sent = {
        let review = open(&state, &review_id)?;
        let own = settings::resolve(&Settings::load(&state.data_dir), &review.project_settings().map_err(err)?);
        let options = ort_core::ai::Options { template: own.ai_extraction_prompt, publication: own.ai_publication };
        review.ai_extraction_request(&stage, &record_id, &uuid(&fulltext_id)?, &pages, &options).map_err(err)?
    };
    let (access, key) = ai_access(&state)?;
    let model = access.model.trim().to_string();
    let answer =
        ai_answer(&state, &review_id, "extraction", &request_id, access, key, sent.request.messages.clone()).await?;
    open(&state, &review_id)?
        .record_ai_extraction(&stage, &record_id, &model, &sent, &answer)
        .map_err(|e| format!("{e}\n\n{}", ai::excerpt(&answer, 1500)))
}

/// Trägt die gewählten Werte eines Vorschlags ins Formular ein und vermerkt, welche Felder übernommen
/// wurden. Eine leere Liste verwirft den Vorschlag. Gibt die Zahl der geänderten Werte zurück.
#[tauri::command]
pub async fn ai_extract_apply(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    record_id: String,
    suggestion: String,
    accepted: Vec<String>,
) -> Res<usize> {
    open(&state, &review_id)?
        .apply_ai_extraction(&uuid(&stage_id)?, &record_id, &uuid(&suggestion)?, &accepted)
        .map_err(err)
}

/// Vermerkt, ob ein Vorschlag übernommen (`accepted`) oder abgelehnt (`declined`) wurde.
#[tauri::command]
pub async fn ai_resolve(
    state: State<'_, AppState>,
    review_id: String,
    stage_id: String,
    record_id: String,
    suggestion: String,
    outcome: String,
) -> Res<()> {
    open(&state, &review_id)?
        .resolve_ai_suggestion(&uuid(&stage_id)?, &record_id, &uuid(&suggestion)?, &outcome)
        .map_err(err)
}

/// Erlaubt KI-Vorschläge im Review oder schaltet sie für das ganze Team ab (nur Leitung).
#[tauri::command]
pub async fn ai_policy_set(state: State<'_, AppState>, review_id: String, allowed: bool) -> Res<()> {
    open(&state, &review_id)?.set_ai_policy(allowed).map_err(err)
}

/// Schickt eine kurze Probe an die KI und gibt deren Antwort zurück.
#[tauri::command]
pub async fn ai_test(state: State<'_, AppState>) -> Res<String> {
    let (access, key) = ai_access(&state)?;
    let messages = vec![ort_core::ai::Message { role: "user".into(), content: tr!("Antworte mit dem Wort OK.") }];
    state.counted.lock().map_err(err)?.request(&access.url, &access.model);
    let answer = tauri::async_runtime::spawn_blocking(move || ai::complete(&access, key.as_deref(), &messages))
        .await
        .map_err(err)??;
    Ok(ai::excerpt(&answer, 300))
}

/// Die Standardvorlage des Prompts in der Sprache der Oberfläche, als Ausgangspunkt für eine eigene.
#[tauri::command]
pub async fn ai_default_prompt(kind: Option<String>) -> Res<String> {
    Ok(match kind.as_deref() {
        Some("extraction") => ort_core::extraction::default_template(),
        _ => ort_core::ai::default_template(),
    })
}

/// Ob ein API-Schlüssel hinterlegt ist. Der Schlüssel selbst geht nie an die Oberfläche zurück.
#[tauri::command]
pub async fn ai_key_status(state: State<'_, AppState>) -> Res<bool> {
    Ok(state.identities.secret(ai::KEY_NAME)?.is_some())
}

#[tauri::command]
pub async fn ai_key_set(state: State<'_, AppState>, key: String) -> Res<()> {
    let key = key.trim();
    if key.is_empty() || key.contains(char::is_whitespace) {
        return Err(tr!("Der API-Schlüssel ist leer oder enthält Leerzeichen."));
    }
    state.identities.set_secret(ai::KEY_NAME, key)
}

#[tauri::command]
pub async fn ai_key_clear(state: State<'_, AppState>) -> Res<()> {
    state.identities.clear_secret(ai::KEY_NAME)
}
