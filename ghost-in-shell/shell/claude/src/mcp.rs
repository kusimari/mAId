//! The on-demand carrier as an MCP server on stdio: the genome as a resource and
//! a prompt, expression as a tool.

use infusion::call::{Call, Carrier, Infusion, Item, Slice, Where};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, GetPromptRequestParams,
    GetPromptResponse, GetPromptResult, Implementation, ListPromptsResult, ListResourcesResult,
    ListToolsResult, PaginatedRequestParams, Prompt, PromptMessage, ReadResourceRequestParams,
    ReadResourceResponse, ReadResourceResult, Resource, ResourceContents, Role, ServerCapabilities,
    ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde_json::json;
use std::path::PathBuf;

pub const GENOME_URI: &str = "ghost-in-shell://genome";

#[derive(Debug, Clone, Default)]
pub struct Session {
    pub id: Option<String>,
    pub cwd: Option<PathBuf>,
}

pub struct Server {
    pub ctx: Infusion,
    pub session: Session,
}

/// One request at a time, on one thread: the entry points are blocking
/// and a carrier's session asks one thing at a time.
pub fn serve(server: Server) -> anyhow::Result<()> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            server
                .serve(rmcp::transport::stdio())
                .await?
                .waiting()
                .await?;
            Ok(())
        })
}

impl Server {
    fn genome(&self) -> Result<String, ErrorData> {
        self.run(infusion::genome, None, self.session.cwd.clone())
    }

    fn run(
        &self,
        f: fn(&Infusion, &Call) -> anyhow::Result<Vec<Item>>,
        prompt: Option<String>,
        cwd: Option<PathBuf>,
    ) -> Result<String, ErrorData> {
        let call = Call {
            session: self.session.id.clone(),
            carrier: Carrier::OnDemand,
            slice: Slice::Whole,
            at: Where {
                cwd,
                ..Where::default()
            },
            prompt,
            ..Call::default()
        };
        f(&self.ctx, &call)
            .map(|items| items.into_iter().map(|i| i.text).collect())
            .map_err(|e| ErrorData::internal_error(format!("{e:#}"), None))
    }

    /// A folder under the server's own, links and `..` resolved, never one
    /// elsewhere a prompt might name; the server's own otherwise.
    fn folder(&self, asked: Option<&str>) -> Option<PathBuf> {
        let own = self
            .session
            .cwd
            .as_ref()
            .and_then(|o| o.canonicalize().ok());
        asked
            .and_then(|c| PathBuf::from(c).canonicalize().ok())
            .filter(|c| own.as_ref().is_some_and(|o| c.starts_with(o)))
            .or_else(|| self.session.cwd.clone())
    }
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_resources()
                .enable_prompts()
                .enable_tools()
                .build(),
        )
        .with_server_info(Implementation::new(ghost::NAME, env!("CARGO_PKG_VERSION")))
    }

    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        Ok(ListResourcesResult::with_all_items(vec![Resource::new(
            GENOME_URI, "genome",
        )
        .with_mime_type("text/plain")
        .with_description(
            "Who this session works for and what it carries: personas, bring-ins, environment, pending.",
        )]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        if request.uri != GENOME_URI {
            let why = format!("no resource {:?}", request.uri);
            return Err(ErrorData::invalid_params(why, None));
        }
        let text = self.genome()?;
        Ok(ReadResourceResult::new(vec![ResourceContents::text(text, GENOME_URI)]).into())
    }

    async fn list_prompts(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, ErrorData> {
        Ok(ListPromptsResult::with_all_items(vec![Prompt::new(
            "genome",
            Some("The genome of this session, as it starts."),
            None,
        )]))
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, ErrorData> {
        if request.name != "genome" {
            let why = format!("no prompt {:?}", request.name);
            return Err(ErrorData::invalid_params(why, None));
        }
        let text = self.genome()?;
        Ok(
            GetPromptResult::new(vec![PromptMessage::new_text(Role::User, text)])
                .with_description("The genome of this session.")
                .into(),
        )
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let schema = json!({"type": "object", "properties": {
            "prompt": {"type": "string", "description": "what the turn is about"},
            "cwd": {"type": "string", "description": "the folder, absolute, under this server's own; its own when left out"},
        }, "required": ["prompt"]});
        let serde_json::Value::Object(schema) = schema else {
            unreachable!("a JSON object")
        };
        Ok(ListToolsResult::with_all_items(vec![Tool::new(
            "expression",
            "What a turn needs: the acting persona and the work's record, the first rules of the bring-ins that fit a prompt in a folder, and the memories that bear on it.",
            schema,
        )]))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if request.name != "expression" {
            let why = format!("no tool {:?}", request.name);
            return Err(ErrorData::invalid_params(why, None));
        }
        let args = request.arguments.unwrap_or_default();
        let text_of = |k: &str| args.get(k).and_then(|v| v.as_str());
        let cwd = self.folder(text_of("cwd"));
        let prompt = text_of("prompt").unwrap_or_default().to_string();
        let text = self.run(infusion::expression, Some(prompt), cwd)?;
        let text = match text.is_empty() {
            true => "Nothing fits this turn.".to_string(),
            false => text,
        };
        Ok(CallToolResult::success(vec![ContentBlock::text(text)]).into())
    }
}
