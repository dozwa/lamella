//! Tauri-Hülle von Lamella. Dünne Befehle über `ort-core`; Rechte, Verblindung und alle
//! Prüfungen liegen im Kern. Die Oberfläche liest und schreibt keine Dateien selbst.

mod ai;
#[cfg(feature = "bridge")]
mod bridge;
mod commands;
mod crossref;
mod diagnostics;
mod feedback;
mod identity;
mod osf;
mod system;
mod terms;
mod thesauri;
mod timestamp;
mod update;
mod usage;
mod zotero;

use std::path::PathBuf;
use std::sync::Mutex;

#[cfg(target_os = "macos")]
use ort_core::tr;
#[cfg(target_os = "macos")]
use tauri::menu::{Menu, MenuItem};
use tauri::{Emitter, Manager};

pub struct AppState {
    pub data_dir: PathBuf,
    pub identities: identity::IdentityStore,
    pub me: Mutex<Option<ort_core::Identity>>,
    /// Kennungen abgebrochener Anfragen (KI, Crossref): Ihre Antwort wird verworfen, wenn sie noch eintrifft.
    /// Geteilt, damit auch eine laufende Abfrage in ihrem eigenen Thread nachsehen kann.
    pub cancelled: std::sync::Arc<Mutex<std::collections::HashSet<String>>>,
    /// Die neuere Version, die die letzte Prüfung gefunden hat, mit der Antwort: Daraus wird installiert.
    pub newer: Mutex<Option<update::Release>>,
    /// Was gerade läuft und von einem Neustart abgebrochen würde; solange installiert die App kein Update.
    pub busy: update::Busy,
    /// Was die App in dieser Sitzung zählt; gesendet nur mit Einwilligung (`usage.rs`).
    pub counted: Mutex<usage::Counted>,
    /// Das technische Protokoll (`diagnostics.rs`); schreibt nur, solange es eingeschaltet ist.
    pub diagnostics: diagnostics::Diagnostics,
}

/// Alle Befehle der Oberfläche. Eine Liste für die App und die Entwicklungsbrücke.
fn handler<R: tauri::Runtime>() -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        commands::language_set,
        commands::settings_get,
        commands::settings_set,
        commands::project_settings_get,
        commands::project_settings_set,
        commands::storage_reveal,
        commands::identity_get,
        commands::identity_create,
        commands::identity_pending,
        commands::identity_unlock,
        commands::identity_export,
        commands::identity_backup,
        commands::identity_backup_peek,
        commands::identity_restore,
        commands::identity_peek,
        commands::reviews_list,
        commands::templates_list,
        commands::review_create,
        commands::review_rename,
        commands::review_delete,
        commands::demo_list,
        commands::demo_create,
        commands::learn_list,
        commands::learn_start,
        commands::learn_progress,
        commands::learn_feedback,
        commands::learn_partner_answer,
        commands::learn_end,
        commands::learn_folder,
        commands::review_detail,
        commands::member_add,
        commands::member_set_role,
        commands::criteria_publish,
        commands::thesaurus_get,
        commands::thesaurus_change,
        commands::thesaurus_find,
        commands::thesaurus_or_block,
        commands::thesauri_get,
        commands::thesauri_download,
        commands::thesauri_load_file,
        commands::thesauri_progress,
        commands::thesauri_cancel,
        commands::thesauri_remove,
        commands::thesauri_search,
        commands::thesauri_concept,
        commands::thesauri_adopt,
        commands::records_import,
        commands::searches,
        commands::search_publish,
        commands::search_review,
        commands::duplicates_list,
        commands::duplicates_resolve,
        commands::duplicates_rules_set,
        commands::duplicates_external_set,
        commands::timestamps_get,
        commands::timestamp_now,
        commands::timestamp_export,
        commands::retractions_get,
        commands::retractions_check,
        commands::retraction_review,
        commands::fulltext_overview,
        commands::fulltext_folder_set,
        commands::fulltext_suggestions,
        commands::fulltext_assign,
        commands::fulltext_unavailable,
        commands::fulltext_reset,
        commands::fulltext_assign_library,
        commands::record_add,
        commands::zotero_import,
        commands::fulltext_verify,
        commands::fulltext_links_read,
        commands::fulltext_link_suggestions,
        commands::fulltext_links_forget,
        commands::fulltext_links_copy,
        commands::library_link,
        commands::library_refresh,
        commands::library_unlink,
        commands::library_import,
        commands::fulltext_files_preview,
        commands::fulltext_files_export,
        commands::fulltext_files_import,
        commands::fulltext_received_remove,
        commands::records_match,
        commands::votes_import,
        commands::votes_carry,
        commands::votes_carry_sources,
        commands::form_carry_sources,
        commands::form_values_carry,
        commands::ai_screening_import,
        commands::ai_screening_withdraw,
        commands::ai_screening_restore,
        commands::verification_extend,
        commands::ranking_get,
        commands::ranking_set,
        commands::ranking_stop,
        commands::ranking_embed,
        commands::ranking_prior,
        commands::verification_withdraw,
        commands::rules_get,
        commands::rules_set,
        commands::setup_get,
        commands::stations_adjust,
        commands::subsets_plan,
        commands::stage_rules_change,
        commands::fulltext_read,
        commands::fulltext_open_external,
        commands::zotero_libraries,
        commands::zotero_link,
        commands::zotero_suggestions,
        commands::zotero_confirm,
        commands::stage_open,
        commands::stage_detail,
        commands::stage_next,
        commands::subsets_get,
        commands::subsets_define,
        commands::subsets_assign,
        commands::subsets_distribute,
        commands::subset_claim,
        commands::stage_records,
        commands::stage_record,
        commands::vote_cast,
        commands::record_flag,
        commands::consensus_record,
        commands::stage_unblind,
        commands::stage_close,
        commands::stage_gate,
        commands::gate_override,
        commands::stage_conflicts,
        commands::stage_reason_differences,
        commands::stage_summary,
        commands::stage_export,
        commands::sources,
        commands::study_link,
        commands::study_dissolve,
        commands::source_type_set,
        commands::report,
        commands::meta_aggregation_get,
        commands::meta_aggregation_set,
        commands::report_export,
        commands::report_export_png,
        commands::publication_preview,
        commands::publication_export,
        commands::protocol_register,
        commands::guidance_list,
        commands::registration_draft,
        commands::registration_answer,
        commands::registration_osf_fetch,
        commands::registration_import,
        commands::registration_export,
        commands::forms,
        commands::form_publish,
        commands::form_confirm,
        commands::form_stage,
        commands::form_entry,
        commands::form_value,
        commands::form_complete,
        commands::form_consensus,
        commands::form_instance_remove,
        commands::form_frequencies,
        commands::form_export,
        commands::package_export,
        commands::return_export,
        commands::bundle_import,
        commands::shared_status,
        commands::shared_notes_ack,
        commands::shared_folder_set,
        commands::shared_sync,
        commands::chain_verify,
        commands::open_url,
        commands::feedback_open,
        commands::link_open,
        commands::app_version,
        commands::support_due,
        commands::support_answered,
        update::update_asks,
        update::update_at_start,
        update::update_check,
        update::update_skip,
        update::update_install,
        usage::usage_get,
        usage::usage_decide,
        usage::usage_seen,
        diagnostics::diagnostics_seen,
        diagnostics::diagnostics_recent,
        diagnostics::diagnostics_clear,
        diagnostics::diagnostics_save,
        terms::terms_get,
        terms::terms_text,
        terms::terms_agree,
        terms::app_quit,
        commands::highlights,
        commands::highlight_add,
        commands::highlight_update,
        commands::highlight_remove,
        commands::ai_suggest,
        commands::ai_resolve,
        commands::ai_extract,
        commands::ai_extract_apply,
        commands::ai_policy_set,
        commands::ai_test,
        commands::ai_cancel,
        commands::ai_expected,
        commands::ai_default_prompt,
        commands::ai_key_status,
        commands::ai_key_set,
        commands::ai_key_clear,
    ]
}

/// Zustand der App für ein Datenverzeichnis.
/// `dev`: die Dev-App mit eigenem Eintrag im Schlüsselbund.
fn state(data_dir: PathBuf, dev: bool) -> std::io::Result<AppState> {
    std::fs::create_dir_all(data_dir.join("reviews"))?;
    let identities = identity::IdentityStore::new(&data_dir, dev);
    // Würde macOS dabei nach dem Passwort fragen, wartet das Lesen, bis die Oberfläche es erklärt hat
    // (`identity_pending`, `identity_unlock`).
    let me = if identities.needs_notice() {
        None
    } else {
        identities.load().unwrap_or_else(|e| {
            eprintln!("Identität nicht geladen: {e}");
            None
        })
    };
    let settings = ort_core::settings::Settings::load(&data_dir);
    let log = diagnostics::Diagnostics::at(data_dir.join(diagnostics::FILE), settings.diagnostics);
    log.note_plain(
        "start",
        &format!(
            "Lamella {} {} {}, language {}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            ort_core::i18n::current()
        ),
    );
    Ok(AppState {
        data_dir,
        identities,
        me: Mutex::new(me),
        cancelled: Default::default(),
        newer: Mutex::new(None),
        busy: Default::default(),
        counted: Default::default(),
        diagnostics: log,
    })
}

fn main() {
    #[cfg(feature = "bridge")]
    if let Some(port) = std::env::var("ORT_BRIDGE_PORT").ok().and_then(|p| p.parse().ok()) {
        return bridge::run(port);
    }
    // Ohne das bricht das Laden eines Updates sofort ab; die übrigen Abrufe bringen ihre Kryptografie selbst mit.
    let _ = rustls::crypto::ring::default_provider().install_default();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // Nur eine veröffentlichte Version nennt den Updater und seinen Schlüssel in ihrer Konfiguration;
            // die Dev-App hat beides nicht und aktualisiert sich nie.
            if update::can_update_itself(app.handle()) {
                app.handle().plugin(tauri_plugin_updater::Builder::new().build())?;
            }
            // Die Dev-App („Lamella Dev“) hat eine eigene Kennung und damit Datenordner und Schlüsselbund für sich.
            let dev = app.config().identifier.ends_with(".dev");
            // ORT_DATA_DIR erlaubt eine zweite Identität auf demselben Rechner (Entwicklung, Tests).
            let data_dir = match std::env::var_os("ORT_DATA_DIR") {
                Some(dir) => PathBuf::from(dir),
                None => app.path().app_data_dir()?,
            };
            // Mit eigener Wahl der Sprache steht sie schon vor dem Fenster fest; sonst meldet die Oberfläche die des Systems.
            ort_core::i18n::set_default(&ort_core::settings::Settings::load(&data_dir).language);
            ort_core::embeddings::set_store(data_dir.join("embeddings.sqlite"));
            // Das Lebenszeichen und was beim letzten Schließen liegen blieb, nur mit Einwilligung und nur aus einer
            // veröffentlichten Version; im Hintergrund.
            usage::at_start(&data_dir);
            app.manage(state(data_dir, dev)?);

            // „Einstellungen …“ steht wie in jeder Mac-App im Menü der App, mit ⌘,. Unter Windows hat das Fenster
            // keine Menüleiste: Einstellungen und Updates erreicht man über die Seitenleiste.
            #[cfg(target_os = "macos")]
            {
                let menu = Menu::default(app.handle())?;
                if let Some(first) = menu.items()?.first().and_then(|item| item.as_submenu()) {
                    let label = tr!("Einstellungen …");
                    first.insert(
                        &MenuItem::with_id(app, commands::SETTINGS_MENU, label, true, Some("CmdOrCtrl+,"))?,
                        1,
                    )?;
                    if update::asks(app.handle()) {
                        let label = tr!("Nach Updates suchen …");
                        first.insert(&MenuItem::with_id(app, update::MENU, label, true, None::<&str>)?, 1)?;
                    }
                }
                app.set_menu(menu)?;
            }
            Ok(())
        })
        .on_menu_event(|app, event| {
            if event.id() == commands::SETTINGS_MENU {
                let _ = app.emit("open-settings", ());
            } else if event.id() == update::MENU {
                let _ = app.emit("update-asked", ());
            }
        })
        .invoke_handler({
            // Jeder Befehl geht hier durch; steht er auf der Liste der Funktionen, wird er gezählt (`usage::called`).
            let inner = handler();
            move |invoke| {
                usage::called(invoke.message.webview_ref().app_handle(), invoke.message.command());
                inner(invoke)
            }
        })
        .build(tauri::generate_context!())
        .expect("Lamella konnte nicht starten")
        .run(|app, event| {
            // Beim Schließen die Zahlen der Sitzung und die benutzten Funktionen, nur mit ihrer Einwilligung.
            if let tauri::RunEvent::Exit = event {
                if let Some(state) = app.try_state::<AppState>() {
                    if let Ok(counted) = state.counted.lock() {
                        usage::at_exit(&state.data_dir, &counted);
                    }
                }
            }
        });
}
