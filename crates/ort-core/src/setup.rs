//! Einrichtung eines Reviews vor dem Start: Ablauf auf Basis der Vorlage anpassen, Teilmengen je
//! Station vorplanen und der Stand der Einrichtung als Projektion.
//!
//! Nichts davon ist ein eigenes Ereignis. Ablauf und Teilmengen-Vorgaben stehen in einer neuen Version
//! der Vorlage (`WorkflowVersionPublished`); beim Öffnen einer Runde entstehen aus der Vorgabe die
//! gewöhnlichen `SubsetsDefined` und `SubsetsAssigned`. Der Stand der Einrichtung wird bei jedem Aufruf
//! aus dem Log gerechnet.

use std::collections::BTreeSet;

use serde::Serialize;
use uuid::Uuid;

use crate::error::{conflict, invalid, Result};
use crate::service::{require, Review, MANAGE_ROLES, ROLES, WRITE_ROLES};
use crate::tr;
use crate::workflow::{GateCheck, StationChange, SubsetPlan};

/// Eine Station, wie der Assistent sie zeigt.
#[derive(Clone, Debug, Serialize)]
pub struct SetupStation {
    pub key: String,
    /// Name in der Sprache der Oberfläche.
    pub label: String,
    pub kind: String,
    pub description: String,
    /// Hat die Station schon Stufen, lässt sie sich nicht mehr weglassen.
    pub has_stages: bool,
    /// Die Station arbeitet mit Stichproben (Pilot); eine Teilmengen-Vorgabe greift dort nicht.
    pub sample: bool,
    pub gate: Vec<GateCheck>,
    pub allowed_checks: Vec<String>,
    pub subsets: Option<SubsetPlan>,
}

/// Ein Schritt des Assistenten mit seinem Stand.
#[derive(Clone, Debug, Serialize)]
pub struct SetupStep {
    pub key: String,
    pub done: bool,
    /// Ein optionaler Schritt hält den Start nicht auf.
    pub optional: bool,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct SetupView {
    /// Solange keine Stufe geöffnet ist, gilt das Review als in Einrichtung.
    pub editable: bool,
    pub template_name: String,
    pub version: i64,
    pub stations: Vec<SetupStation>,
    pub steps: Vec<SetupStep>,
}

impl Review {
    /// Stand der Einrichtung: was der Assistent zeigt und welcher Schritt noch offen ist.
    pub fn setup(&self) -> Result<SetupView> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &ROLES)?;
        let workflow = self.workflow()?;
        let stages = self.stage_states(&state)?;
        let used: BTreeSet<&str> = stages.iter().filter_map(|s| s.config.station.as_deref()).collect();
        let shown = workflow.template.localized();
        let stations: Vec<SetupStation> = workflow
            .template
            .stations
            .iter()
            .zip(&shown.stations)
            .map(|(logged, shown)| SetupStation {
                key: logged.key.clone(),
                label: shown.label.clone(),
                kind: logged.kind.clone(),
                description: shown.description.clone(),
                has_stages: used.contains(logged.key.as_str()),
                sample: logged.input.as_ref().is_some_and(|i| i.scope == "sample"),
                gate: logged.gate.clone(),
                allowed_checks: workflow.template.offered_checks(&logged.kind),
                subsets: logged.subsets.clone(),
            })
            .collect();

        let mut steps = Vec::new();
        let mut step = |key: &str, done: bool, optional: bool, detail: String| {
            steps.push(SetupStep { key: key.into(), done, optional, detail });
        };
        step("workflow", workflow.published(), false, tr!("{}, Version {}", shown.name, workflow.version));
        let own = workflow.template.stations.iter().filter(|s| s.rules.is_some()).count();
        step(
            "rules",
            true,
            false,
            match own {
                1 => tr!("1 Station mit eigenen Regeln"),
                n => tr!("{} Stationen mit eigenen Regeln", n),
            },
        );
        // Gebraucht werden so viele Personen mit Stimme, wie die strengste Station verlangt.
        let needed = workflow
            .template
            .stations
            .iter()
            .filter(|s| matches!(s.kind.as_str(), "screening" | "form"))
            .map(|s| workflow.template.rules_for(s).min_reviewers.value)
            .max()
            .unwrap_or(1)
            .max(1);
        let writers = state.members.values().filter(|m| WRITE_ROLES.contains(&m.role.as_str())).count() as i64;
        let team = match (writers, needed) {
            (1, 1) => tr!("1 Person mit Stimme"),
            (w, 1) => tr!("{} Personen mit Stimme", w),
            (1, n) => tr!("1 Person mit Stimme, mindestens {} nötig", n),
            (w, n) => tr!("{} Personen mit Stimme, mindestens {} nötig", w, n),
        };
        step("team", writers >= needed, false, team);
        step(
            "criteria",
            state.criteria.is_some(),
            false,
            match state.criteria_versions.keys().last() {
                Some(v) => tr!("Version {}", v),
                None => tr!("noch keine Kriterien"),
            },
        );
        let planned = workflow.template.stations.iter().filter(|s| s.subsets.is_some()).count();
        step(
            "subsets",
            true,
            true,
            match planned {
                1 => tr!("1 Station mit Vorgabe"),
                n => tr!("{} Stationen mit Vorgabe", n),
            },
        );
        // Literaturverwaltung und Ordner der Volltexte: lokal, jede Person für sich, deshalb freiwillig.
        let library = self.library()?;
        let zotero = self.fulltexts()?.zotero.is_some();
        let folder = self.fulltext_folder()?.is_some();
        let linked = match (&library, zotero) {
            (Some(link), _) => tr!("{} verknüpft", crate::library::label(&link.tool)),
            (None, true) => tr!("{} verknüpft", "Zotero"),
            (None, false) if folder => tr!("Ordner für Volltexte gewählt"),
            _ => tr!("noch nichts verknüpft"),
        };
        step("library", library.is_some() || zotero || folder, true, linked);
        let searches = self.searches()?.len();
        let records = self.active_records()?.len();
        let searched = match searches {
            1 => tr!("1 Suche"),
            n => tr!("{} Suchen", n),
        };
        let read = match records {
            1 => tr!("1 Eintrag"),
            n => tr!("{} Einträge", n),
        };
        step("search", searches > 0 && records > 0, false, format!("{searched}, {read}"));
        let purposes: BTreeSet<&str> = workflow
            .template
            .stations
            .iter()
            .filter(|s| s.kind == "form")
            .map(|s| s.form.as_deref().unwrap_or("charting"))
            .collect();
        let forms = self.forms()?.forms;
        let missing = purposes.iter().filter(|p| !forms.iter().any(|f| f.purpose == **p)).count();
        step(
            "forms",
            missing == 0,
            purposes.is_empty(),
            match (purposes.len(), missing) {
                (0, _) => tr!("keine Formular-Station"),
                (_, 0) if forms.len() == 1 => tr!("1 Formular"),
                (_, 0) => tr!("{} Formulare", forms.len()),
                (_, 1) => tr!("1 Formular fehlt"),
                (_, n) => tr!("{} Formulare fehlen", n),
            },
        );
        Ok(SetupView {
            editable: stages.is_empty(),
            template_name: shown.name.clone(),
            version: workflow.version,
            stations,
            steps,
        })
    }

    /// Passt den Ablauf an: Stationen weglassen, umbenennen und ihr Gate ändern. Ergibt eine neue
    /// Version der Vorlage; ihre Prüfung lehnt einen Ablauf ab, dessen Stationen nicht mehr
    /// zusammenpassen. Eine Station mit Stufen bleibt.
    pub fn adjust_stations(&self, changes: &[StationChange], change_note: &str) -> Result<i64> {
        require(&self.state()?, &self.me.actor_id, &MANAGE_ROLES)?;
        let view = self.setup()?;
        let workflow = self.workflow()?;
        let mut template = workflow.template.clone();
        for change in changes {
            let shown = view
                .stations
                .iter()
                .find(|s| s.key == change.key)
                .ok_or_else(|| invalid(tr!("Unbekannte Station „{}“.", change.key)))?;
            if !change.keep && shown.has_stages {
                return Err(conflict(tr!("Die Station „{}“ hat schon Stufen und bleibt im Ablauf.", shown.label)));
            }
            let label = change.label.trim();
            if label.is_empty() {
                return Err(invalid(tr!("Jede Station braucht einen Namen.")));
            }
            let station = template.stations.iter_mut().find(|s| s.key == change.key).expect("Station gefunden");
            // Der Name steht in der Oberfläche übersetzt; unverändert bleibt der aus dem Log.
            if label != shown.label {
                station.label = label.to_string();
            }
            station.gate = change.gate.clone();
        }
        let dropped: BTreeSet<&str> = changes.iter().filter(|c| !c.keep).map(|c| c.key.as_str()).collect();
        template.stations.retain(|s| !dropped.contains(s.key.as_str()));
        if template == workflow.template {
            return Err(invalid(tr!("Am Ablauf hat sich nichts geändert.")));
        }
        let value = serde_json::to_value(&template).map_err(|e| invalid(e.to_string()))?;
        self.publish_workflow(&value, change_note)
    }

    /// Legt die Teilmengen-Vorgabe einer Station fest oder nimmt sie zurück (`None`). Sie gilt für
    /// Runden, die danach öffnen.
    pub fn plan_subsets(&self, station: &str, plan: Option<&SubsetPlan>, change_note: &str) -> Result<i64> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        if let Some(plan) = plan {
            for actor in &plan.people {
                let role = state.members.get(actor).map(|m| m.role.as_str());
                if !role.is_some_and(|r| WRITE_ROLES.contains(&r)) {
                    return Err(invalid(tr!("Eine Teilmenge bekommt nur, wer im Review abstimmen darf.")));
                }
            }
        }
        let workflow = self.workflow()?;
        let mut template = workflow.template.clone();
        let target = template
            .stations
            .iter_mut()
            .find(|s| s.key == station)
            .ok_or_else(|| invalid(tr!("Unbekannte Station „{}“.", station)))?;
        let mut plan = plan.cloned();
        if let Some(p) = plan.as_mut() {
            let mut seen = BTreeSet::new();
            p.people.retain(|a| seen.insert(*a));
        }
        if target.subsets == plan {
            return Err(invalid(tr!("An der Vorgabe hat sich nichts geändert.")));
        }
        target.subsets = plan;
        let value = serde_json::to_value(&template).map_err(|e| invalid(e.to_string()))?;
        self.publish_workflow(&value, change_note)
    }

    /// Wendet die Vorgabe der Station auf eine eben geöffnete Stufe an. Stichproben werden nicht
    /// aufgeteilt, ebenso Stufen mit weniger Einträgen als Teilen; Personen ohne Stimme fallen heraus.
    pub(crate) fn apply_subset_plan(&self, stage_id: &Uuid, plan: &SubsetPlan) -> Result<()> {
        let stage = self.stage_state(stage_id)?;
        if stage.is_sample() || stage.config.n_records < plan.n {
            return Ok(());
        }
        self.define_subsets(stage_id, &plan.rule, plan.n, plan.seed)?;
        let state = self.state()?;
        let people: Vec<Uuid> = plan
            .people
            .iter()
            .filter(|a| state.members.get(*a).is_some_and(|m| WRITE_ROLES.contains(&m.role.as_str())))
            .copied()
            .collect();
        if !people.is_empty() {
            self.distribute_subsets(stage_id, &people)?;
        }
        Ok(())
    }
}
