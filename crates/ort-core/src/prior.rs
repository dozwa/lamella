//! KI-Vorwissen für die Relevanzsortierung (Verfahren `prior`), ohne HTTP. Eine KI bewertet jeden Eintrag
//! einer Screening-Stufe einmal gegen Review, Fragestellung, Kriterien und Begriffe auf einer Skala von 0
//! bis 19 (wie LGAR, Jaumann et al. 2025). Die Bewertungen sind ganze Zahlen und stehen im Log
//! (`AiPriorRecorded`, Hauptkette, nur die Leitung), damit jede Person mit denselben Werten sortiert und die
//! Sortierung sich nachrechnen lässt; eine KI liefert dieselbe Antwort nicht verlässlich zweimal.
//!
//! Eine Bewertung ist keine Stimme und kein Vorschlag: Sie ordnet nur die Liste, und das nur, bis es den
//! ersten Einschluss gibt; danach lernt die Sortierung wie `classic` aus den Entscheidungen (`ranking::PRIOR`). Wer sie sieht, sieht keine Entscheidung eines Menschen; sie ist deshalb nicht
//! verblindet. Der Prompt folgt der Sprache der Oberfläche und steht nicht im Log, nur seine Prüfsumme ohne
//! den Eintrag.

use regex::Regex;
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::ai::{record_block, render, Message, Request};
use crate::error::{conflict, invalid, Result};
use crate::event::sha256_hex;
use crate::service::{require, Review, MANAGE_ROLES};
use crate::tr;

/// Obere Grenze der Skala; 0 heißt „sicher nicht relevant“.
pub const SCALE: i64 = 19;
/// Wie viele Einträge die App in einem Aufruf bewerten lässt und dann im Log vermerkt.
pub const PORTION: usize = 10;
/// Meiste Bewertungen in einem Ereignis.
pub const MAX_SCORES: usize = 500;

/// Die Vorlage des Prompts. Fest, damit die Bewertungen einer Stufe zueinander passen.
pub fn template() -> String {
    [
        tr!("Du unterstützt das Screening für ein Review. Schätze ein, wie wahrscheinlich der folgende Eintrag nach den Kriterien relevant ist: Relevant ist er, wenn er alle Einschlusskriterien erfüllt und kein Ausschlusskriterium. Stütze dich nur auf die Angaben zum Eintrag."),
        format!("## {}\n{{{{review}}}}", tr!("Review")),
        format!("## {}\n{{{{questions}}}}", tr!("Fragestellung")),
        format!("## {}\n{{{{criteria}}}}", tr!("Kriterien")),
        format!("## {}\n{{{{glossary}}}}", tr!("Begriffe")),
        format!("## {}\n{{{{record}}}}", tr!("Eintrag")),
        format!("## {}\n{{{{format}}}}", tr!("Antwort")),
    ]
    .join("\n\n")
}

fn format_block() -> String {
    tr!("Antworte nur mit einer ganzen Zahl von 0 (sicher nicht relevant) bis {} (sicher relevant), ohne weiteren Text.", SCALE)
}

/// Liest die Bewertung: Nach einem Denkblock nennt die Antwort genau eine ganze Zahl, und die liegt auf der
/// Skala. Aus mehreren wird keine gewählt („von 0 bis 19: 17“ wäre sonst 0), und ein Minus macht keine 5 aus −5.
pub fn parse(text: &str) -> Option<i64> {
    let thinking = Regex::new(r"(?s)<think>.*?</think>").expect("fester Ausdruck");
    let text = thinking.replace_all(text, "");
    let number = Regex::new(r"\d+").expect("fester Ausdruck");
    let mut found = number.find_iter(&text);
    let (only, more) = (found.next()?, found.next());
    if more.is_some() || text[..only.start()].ends_with(['-', '−']) {
        return None;
    }
    let value: i64 = only.as_str().parse().ok()?;
    (0..=SCALE).contains(&value).then_some(value)
}

/// Die nächsten Einträge ohne Bewertung, je mit ihrer Anfrage.
#[derive(Clone, Debug)]
pub struct PriorJob {
    pub requests: Vec<(String, Request)>,
    /// Prüfsumme des Prompts ohne den Eintrag; gleich für alle Einträge der Stufe.
    pub prompt_sha256: String,
    pub missing: usize,
    pub total: usize,
}

impl Review {
    /// Die nächste Portion Einträge der Stufe, die noch keine Bewertung durch die KI haben (Leitung, nur
    /// solange KI-Funktionen erlaubt sind und die Stufe mit KI-Vorwissen sortiert). Schreibt nichts.
    /// `skip` sind Einträge, deren Antwort sich in dieser Sitzung nicht lesen ließ.
    pub fn prior_job(&self, stage_id: &Uuid, publication: bool, skip: &[String]) -> Result<PriorJob> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        if !state.ai_allowed() {
            return Err(conflict(tr!("Die Leitung hat KI-Funktionen für dieses Review ausgeschaltet.")));
        }
        let stage = self.stage_state(stage_id)?;
        if stage.closed {
            return Err(conflict(tr!("Die Stufe ist geschlossen.")));
        }
        if stage.ranking.last().is_none_or(|r| r.method != "prior") {
            return Err(invalid(tr!("In dieser Stufe sortiert die Liste nicht mit KI-Vorwissen.")));
        }
        let mut blocks = self.screening_blocks(&state, &stage)?;
        blocks.format = format_block();
        let template = template();
        let prompt_sha256 = sha256_hex(render(&template, &blocks).as_bytes());
        let ids = self.store.stage_keys(stage_id)?;
        let total = ids.len();
        let open: Vec<String> =
            ids.into_iter().map(|k| k.id.to_string()).filter(|id| !stage.prior.contains_key(id)).collect();
        let missing = open.len();
        let mut requests = Vec::new();
        for id in open.into_iter().filter(|id| !skip.contains(id)).take(PORTION) {
            let mut b = blocks.clone();
            b.record = record_block(&self.record_item(&id)?, publication);
            let content = render(&template, &b);
            let sha = sha256_hex(content.as_bytes());
            requests
                .push((id, Request { messages: vec![Message { role: "user".into(), content }], prompt_sha256: sha }));
        }
        Ok(PriorJob { requests, prompt_sha256, missing, total })
    }

    /// Vermerkt Bewertungen durch die KI im Log (Leitung); große Mengen in mehreren Ereignissen.
    pub fn record_prior(
        &self,
        stage_id: &Uuid,
        model: &str,
        prompt_sha256: &str,
        scores: &[(String, i64)],
    ) -> Result<()> {
        let state = self.state()?;
        require(&state, &self.me.actor_id, &MANAGE_ROLES)?;
        if !state.ai_allowed() {
            return Err(conflict(tr!("Die Leitung hat KI-Funktionen für dieses Review ausgeschaltet.")));
        }
        let assigned: std::collections::HashSet<String> =
            self.store.stage_keys(stage_id)?.into_iter().map(|k| k.id.to_string()).collect();
        if let Some((id, _)) = scores.iter().find(|(id, _)| !assigned.contains(id)) {
            return Err(invalid(tr!("Der Eintrag {} gehört nicht zu dieser Stufe.", id)));
        }
        for part in scores.chunks(MAX_SCORES) {
            let map: Map<String, Value> = part.iter().map(|(id, s)| (id.clone(), json!(s))).collect();
            self.append(
                "AiPriorRecorded",
                Some(*stage_id),
                json!({"model": model.trim(), "scale": SCALE, "prompt_sha256": prompt_sha256, "scores": map}),
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_number_on_the_scale() {
        assert_eq!(parse("17"), Some(17));
        assert_eq!(parse("<think>vielleicht 3</think>\n Bewertung: 12"), Some(12));
        assert_eq!(parse("20"), None);
        assert_eq!(parse("keine Ahnung"), None);
        assert_eq!(parse("**17**"), Some(17));
        assert_eq!(parse("Auf der Skala von 0 bis 19: 17"), None, "mehrere Zahlen: keine wird geraten");
        assert_eq!(parse("-5"), None);
        assert_eq!(parse("12.5"), None);
    }
}
