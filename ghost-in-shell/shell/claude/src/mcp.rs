//! The on-demand carrier as an MCP server on stdio: the genome as a resource and
//! a prompt; expression, sleep and adaptation as tools (`mcp/tools.rs`), so the
//! reflect skill runs no shell command.

mod tools;

use infusion::call::{Call, Carrier, Infusion, Item, Slice, Where};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::model::{
    GetPromptRequestParams, GetPromptResponse, GetPromptResult, Implementation, ListPromptsResult,
    ListResourcesResult, PaginatedRequestParams, Prompt, PromptMessage, ReadResourceRequestParams,
    ReadResourceResponse, ReadResourceResult, Resource, ResourceContents, Role, ServerCapabilities,
    ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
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
    router: ToolRouter<Server>,
}

impl Server {
    pub fn new(ctx: Infusion, session: Session) -> Server {
        Server { ctx, session, router: Server::tools() }
    }
}

/// One request at a time, on one thread: the entry points are blocking
/// and a carrier's session asks one thing at a time.
pub fn serve(server: Server) -> anyhow::Result<()> {
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
        server.serve(rmcp::transport::stdio()).await?.waiting().await?;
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
        let call = Call { prompt, at: Where { cwd, ..Where::default() }, ..self.call() };
        self.answer(f, &call)
    }

    /// An on-demand call for this server's session.
    pub(crate) fn call(&self) -> Call {
        Call {
            session: self.session.id.clone(),
            carrier: Carrier::OnDemand,
            slice: Slice::Whole,
            ..Call::default()
        }
    }

    pub(crate) fn answer(
        &self,
        f: fn(&Infusion, &Call) -> anyhow::Result<Vec<Item>>,
        call: &Call,
    ) -> Result<String, ErrorData> {
        // On a thread of its own, off the server's runtime: an entry point
        // that writes through a memory's server runs a runtime of its own,
        // which tokio refuses inside another.
        let run = || std::thread::scope(|t| t.spawn(|| f(&self.ctx, call)).join());
        let answered =
            run().map_err(|_| ErrorData::internal_error("the entry point panicked", None))?;
        answered
            .map(|items| items.into_iter().map(|i| i.text).collect())
            .map_err(|e| ErrorData::internal_error(format!("{e:#}"), None))
    }

    /// A folder under the server's own, links and `..` resolved, never one
    /// elsewhere a prompt might name; the server's own otherwise.
    pub(crate) fn folder(&self, asked: Option<&str>) -> Option<PathBuf> {
        let own = self.session.cwd.as_ref().and_then(|o| o.canonicalize().ok());
        asked
            .and_then(|c| PathBuf::from(c).canonicalize().ok())
            .filter(|c| own.as_ref().is_some_and(|o| c.starts_with(o)))
            .or_else(|| self.session.cwd.clone())
    }
}

#[rmcp::tool_handler(router = self.router)]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        let capabilities = ServerCapabilities::builder()
            .enable_resources()
            .enable_prompts()
            .enable_tools()
            .build();
        ServerConfig::new(capabilities)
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
        Ok(GetPromptResult::new(vec![PromptMessage::new_text(Role::User, text)])
            .with_description("The genome of this session.")
            .into())
    }
}
