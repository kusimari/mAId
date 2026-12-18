//! The on-demand tools: each calls the entry point the CLI calls, for the
//! session a call names, else the one the server was told of. A resumed or
//! continued Claude Code session starts its servers under an id of its own,
//! so the reflect skill names the session it reflects on. The reflect skill drives reflection
//! through these, so a shell's permission rules on commands never stand
//! between the person and their batch.

use super::Server;
use infusion::call::{Call, Close, Where};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock};
use rmcp::{tool, tool_router, ErrorData};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, JsonSchema)]
pub struct Turn {
    /// What the turn is about.
    prompt: String,
    /// The folder, absolute, under this server's own; its own when left out.
    cwd: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct Rest {
    /// The session's id; this server's when left out.
    session: Option<String>,
    /// `close` when the person closes the session, `reflect` when they ask mid-way.
    reason: String,
}

#[derive(Deserialize, JsonSchema)]
pub struct Session {
    /// A waiting session's id; this session's when left out.
    session: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct Findings {
    /// A waiting session's id; this session's when left out.
    session: Option<String>,
    /// The reflector's findings, exactly as it answered.
    findings: Vec<Value>,
    /// Where the person corrected the agent, as the reflector answered.
    #[serde(default)]
    corrections: Vec<Value>,
}

#[derive(Deserialize, JsonSchema)]
pub struct Decision {
    /// A waiting session's id; this session's when left out.
    session: Option<String>,
    /// `"ok"`, `"none"`, `"skip"`, or per item: `{"1": "yes", "2": "no", "3": {"persona": "work"}}`.
    decide: Option<Value>,
    /// Saves to delete, by their numbers in the batch.
    remove: Option<Vec<usize>>,
    /// `"all"` waiting sessions, or a list of their ids, left out unreflected.
    dismiss: Option<Value>,
}

/// Only the keys the person gave, so adaptation reads the answer they meant.
fn decision(decide: Option<Value>, remove: Option<Vec<usize>>, dismiss: Option<Value>) -> Value {
    let keys = [("decide", decide), ("remove", remove.map(|r| json!(r))), ("dismiss", dismiss)];
    Value::Object(keys.into_iter().filter_map(|(k, v)| Some((k.to_string(), v?))).collect())
}

fn text(t: String) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(t)])
}

impl Server {
    /// A call for `session`, or this server's own, carrying `input`.
    fn for_session(&self, session: Option<String>, input: Value) -> Call {
        let call = self.call();
        Call { session: session.or(call.session.clone()), input, ..call }
    }

    pub fn tools() -> ToolRouter<Server> {
        Server::tool_router()
    }
}

#[tool_router]
impl Server {
    /// What a turn needs: the acting persona and the work's record, the first rules of the
    /// bring-ins that fit a prompt in a folder, and the memories that bear on it.
    #[tool]
    async fn expression(
        &self,
        Parameters(t): Parameters<Turn>,
    ) -> Result<CallToolResult, ErrorData> {
        let cwd = self.folder(t.cwd.as_deref());
        let out = self.run(infusion::expression, Some(t.prompt), cwd)?;
        Ok(text(if out.is_empty() { "Nothing fits this turn.".into() } else { out }))
    }

    /// Mark this session for sleep, so it waits to be reflected on.
    #[tool]
    async fn sleep(&self, Parameters(r): Parameters<Rest>) -> Result<CallToolResult, ErrorData> {
        let at = Where { cwd: self.session.cwd.clone(), ..Where::default() };
        let call = Call {
            close: Some(Close::Named(r.reason)),
            at,
            ..self.for_session(r.session, Value::Null)
        };
        self.answer(infusion::sleep, &call).map(text)
    }

    /// The sessions marked for sleep and waiting to be reflected on.
    #[tool]
    async fn waiting(&self) -> Result<CallToolResult, ErrorData> {
        self.answer(infusion::experience, &Call { session: None, ..self.call() }).map(text)
    }

    /// The reflector's brief for a session: hand it whole to the reflector agent.
    #[tool]
    async fn adaptation_brief(
        &self,
        Parameters(s): Parameters<Session>,
    ) -> Result<CallToolResult, ErrorData> {
        self.answer(infusion::adaptation, &self.for_session(s.session, Value::Null)).map(text)
    }

    /// The reflector's answer, checked by the guards: the decision batch to show the person.
    #[tool]
    async fn adaptation_findings(
        &self,
        Parameters(f): Parameters<Findings>,
    ) -> Result<CallToolResult, ErrorData> {
        let input = json!({ "findings": f.findings, "corrections": f.corrections });
        self.answer(infusion::adaptation, &self.for_session(f.session, input)).map(text)
    }

    /// The person's own answer to the batch, applied: decisions, removals, or a dismissal.
    #[tool]
    async fn adaptation_decide(
        &self,
        Parameters(d): Parameters<Decision>,
    ) -> Result<CallToolResult, ErrorData> {
        let input = decision(d.decide, d.remove, d.dismiss);
        self.answer(infusion::adaptation, &self.for_session(d.session, input)).map(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_is_listed_with_its_description_and_schema() {
        let tools = Server::tools().list_all();
        let mut names: Vec<&str> = tools.iter().map(|t| t.name.as_ref()).collect();
        names.sort();
        assert_eq!(
            names,
            [
                "adaptation_brief",
                "adaptation_decide",
                "adaptation_findings",
                "expression",
                "sleep",
                "waiting"
            ]
        );
        assert!(tools.iter().all(|t| t.description.as_deref().is_some_and(|d| !d.is_empty())));
        let findings = tools.iter().find(|t| t.name == "adaptation_findings").unwrap();
        assert_eq!(findings.input_schema["required"], json!(["findings"]));
    }

    #[test]
    fn a_decision_carries_only_what_the_person_gave() {
        assert_eq!(
            decision(Some(json!("ok")), Some(vec![2]), None),
            json!({"decide": "ok", "remove": [2]})
        );
        assert_eq!(decision(None, None, Some(json!("all"))), json!({"dismiss": "all"}));
        assert_eq!(decision(None, None, None), json!({}));
    }
}
