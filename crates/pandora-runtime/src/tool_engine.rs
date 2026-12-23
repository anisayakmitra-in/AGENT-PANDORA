use pandora_types::{
    ArtifactId, Capability, EffectTarget, ExecutionId, ExecutionProfile, GeneId, GeneManifest,
    HarnessId, Operation, OperationRequest, PrincipalId, RequestError, ResourceScope, SessionId,
    TaskIntent, ToolSearchResult, hash_artifact,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolProfile {
    #[default]
    Full,
    Coding,
    Minimal,
    None,
}

impl ToolProfile {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Coding => "coding",
            Self::Minimal => "minimal",
            Self::None => "none",
        }
    }
}

impl std::str::FromStr for ToolProfile {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "full" => Ok(Self::Full),
            "coding" => Ok(Self::Coding),
            "minimal" => Ok(Self::Minimal),
            "none" => Ok(Self::None),
            other => Err(format!(
                "unknown tool profile '{other}'; expected full, coding, minimal, or none"
            )),
        }
    }
}

impl std::fmt::Display for ToolProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ToolError {
    UnknownTool(String),
    UnsupportedTool(String),
    DuplicateTool,
    InvalidSchema(String),
    InvalidArguments(String),
    IdempotencyConflict,
    InvalidIdempotencyKey,
    Request(RequestError),
}

impl ToolError {
    pub(crate) fn agent_message(&self) -> String {
        match self {
            Self::UnknownTool(tool_id) => {
                format!("tool error: unknown tool '{}'", bounded_text(tool_id, 128))
            }
            Self::UnsupportedTool(tool_id) => {
                format!(
                    "tool error: unsupported tool '{}'",
                    bounded_text(tool_id, 128)
                )
            }
            Self::InvalidArguments(reason) => format!(
                "tool error: invalid arguments: {}",
                bounded_text(reason, 256)
            ),
            Self::InvalidSchema(_) => "tool error: tool schema is invalid".to_owned(),
            Self::DuplicateTool => "tool error: tool registration conflict".to_owned(),
            Self::IdempotencyConflict => "tool error: idempotency conflict".to_owned(),
            Self::InvalidIdempotencyKey => "tool error: invalid idempotency key".to_owned(),
            Self::Request(_) => "tool error: tool request was rejected".to_owned(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ToolDefinition {
    id: GeneId,
    execution_gene_id: Option<GeneId>,
    version: String,
    name: String,
    input_schema: Value,
    capability: Capability,
    operation: Operation,
}

impl ToolDefinition {
    pub fn new(
        id: impl Into<String>,
        version: impl Into<String>,
        name: impl Into<String>,
        input_schema: Value,
        capability: Capability,
        operation: Operation,
    ) -> Result<Self, ToolError> {
        let id =
            GeneId::new(id.into()).map_err(|error| ToolError::InvalidSchema(error.to_string()))?;
        let version = validate_text("tool version", version.into())?;
        let name = validate_text("tool name", name.into())?;
        validate_schema(&input_schema)?;
        Ok(Self {
            id,
            execution_gene_id: None,
            version,
            name,
            input_schema,
            capability,
            operation,
        })
    }

    pub fn id(&self) -> &GeneId {
        &self.id
    }

    pub(crate) fn execution_gene_id(&self) -> Option<&GeneId> {
        self.execution_gene_id.as_ref()
    }

    fn with_execution_gene(mut self, gene_id: GeneId) -> Self {
        self.execution_gene_id = Some(gene_id);
        self
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn input_schema(&self) -> &Value {
        &self.input_schema
    }

    pub const fn capability(&self) -> Capability {
        self.capability
    }

    pub const fn operation(&self) -> Operation {
        self.operation
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ToolContext {
    execution_id: ExecutionId,
    session_id: SessionId,
    principal_id: PrincipalId,
    execution_profile: ExecutionProfile,
    artifact_id: Option<ArtifactId>,
}

impl ToolContext {
    pub fn new(
        execution_id: ExecutionId,
        session_id: SessionId,
        principal_id: PrincipalId,
        execution_profile: ExecutionProfile,
        artifact_id: Option<ArtifactId>,
    ) -> Self {
        Self {
            execution_id,
            session_id,
            principal_id,
            execution_profile,
            artifact_id,
        }
    }

    pub fn execution_id(&self) -> &ExecutionId {
        &self.execution_id
    }

    pub fn session_id(&self) -> &SessionId {
        &self.session_id
    }

    pub fn principal_id(&self) -> &PrincipalId {
        &self.principal_id
    }

    pub fn execution_profile(&self) -> &ExecutionProfile {
        &self.execution_profile
    }

    pub fn artifact_id(&self) -> Option<&ArtifactId> {
        self.artifact_id.as_ref()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ToolPlan {
    tool_id: GeneId,
    idempotency_key: String,
    arguments: Value,
    request: OperationRequest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ToolInvocation {
    tool_id: GeneId,
    task: TaskIntent,
}

impl ToolInvocation {
    pub fn tool_id(&self) -> &GeneId {
        &self.tool_id
    }

    pub fn task(&self) -> &TaskIntent {
        &self.task
    }
}

impl ToolPlan {
    pub fn tool_id(&self) -> &GeneId {
        &self.tool_id
    }

    pub fn idempotency_key(&self) -> &str {
        &self.idempotency_key
    }

    pub fn arguments(&self) -> &Value {
        &self.arguments
    }

    pub fn request(&self) -> &OperationRequest {
        &self.request
    }
}

const MAX_IDEMPOTENT_PLANS: usize = 4_096;

#[derive(Default)]
struct IdempotentPlanCache {
    map: HashMap<String, ToolPlan>,
    order: std::collections::VecDeque<String>,
}

#[derive(Clone)]
pub struct ToolEngine {
    definitions: Arc<Mutex<HashMap<GeneId, ToolDefinition>>>,
    idempotent_plans: Arc<Mutex<IdempotentPlanCache>>,
}

impl ToolEngine {
    pub fn new() -> Self {
        Self {
            definitions: Arc::new(Mutex::new(HashMap::new())),
            idempotent_plans: Arc::new(Mutex::new(IdempotentPlanCache::default())),
        }
    }

    pub fn with_builtins() -> Self {
        let engine = Self::new();
        engine
            .register(
                ToolDefinition::new(
                    "workspace.read",
                    "1.0.0",
                    "Read a workspace file",
                    json!({
                        "type": "object",
                        "required": ["path"],
                        "properties": {"path": {"type": "string"}},
                        "additionalProperties": false
                    }),
                    Capability::FilesystemRead,
                    Operation::Read,
                )
                .expect("built-in read tool schema is valid"),
            )
            .expect("built-in read tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "workspace.search",
                    "1.0.0",
                    "Search workspace files",
                    json!({
                        "type": "object",
                        "required": ["query"],
                        "properties": {"query": {"type": "string"}},
                        "additionalProperties": false
                    }),
                    Capability::FilesystemRead,
                    Operation::Read,
                )
                .expect("built-in search tool schema is valid"),
            )
            .expect("built-in search tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "workspace.patch",
                    "1.0.0",
                    "Propose a workspace patch or replace targeted block",
                    json!({
                        "type": "object",
                        "required": ["path"],
                        "properties": {
                            "path": {"type": "string"},
                            "content": {"type": "string"},
                            "target": {"type": "string"},
                            "replacement": {"type": "string"}
                        },
                        "additionalProperties": false
                    }),
                    Capability::FilesystemWrite,
                    Operation::Write,
                )
                .expect("built-in patch tool schema is valid"),
            )
            .expect("built-in patch tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "workspace.replace",
                    "1.0.0",
                    "Replace an exact target text block in a workspace file with replacement content",
                    json!({
                        "type": "object",
                        "required": ["path", "target", "replacement"],
                        "properties": {
                            "path": {"type": "string", "description": "Relative path to the file"},
                            "target": {"type": "string", "description": "The exact existing text block to be replaced"},
                            "replacement": {"type": "string", "description": "The new replacement text"}
                        },
                        "additionalProperties": false
                    }),
                    Capability::FilesystemWrite,
                    Operation::Write,
                )
                .expect("built-in replace tool schema is valid"),
            )
            .expect("built-in replace tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "workspace.verify",
                    "1.0.0",
                    "Run the fixed workspace verification command",
                    json!({
                        "type": "object",
                        "properties": {
                            "compiler": { "type": "string" },
                            "incremental": { "type": "boolean" }
                        },
                        "additionalProperties": false
                    }),
                    Capability::ProcessExecute,
                    Operation::Execute,
                )
                .expect("built-in verification tool schema is valid"),
            )
            .expect("built-in verification tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "workspace.test",
                    "1.0.0",
                    "Run the fixed workspace test command",
                    json!({
                        "type": "object",
                        "properties": {},
                        "additionalProperties": false
                    }),
                    Capability::ProcessExecute,
                    Operation::Execute,
                )
                .expect("built-in test tool schema is valid"),
            )
            .expect("built-in test tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "workspace.format",
                    "1.0.0",
                    "Check workspace formatting with the fixed formatter command",
                    json!({
                        "type": "object",
                        "properties": {},
                        "additionalProperties": false
                    }),
                    Capability::ProcessExecute,
                    Operation::Execute,
                )
                .expect("built-in format tool schema is valid"),
            )
            .expect("built-in format tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "workspace.lint",
                    "1.0.0",
                    "Run the fixed workspace lint command",
                    json!({
                        "type": "object",
                        "properties": {},
                        "additionalProperties": false
                    }),
                    Capability::ProcessExecute,
                    Operation::Execute,
                )
                .expect("built-in lint tool schema is valid"),
            )
            .expect("built-in lint tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "workspace.build",
                    "1.0.0",
                    "Build the workspace with the locked dependency graph",
                    json!({
                        "type": "object",
                        "properties": {
                            "compiler": { "type": "string" },
                            "incremental": { "type": "boolean" }
                        },
                        "additionalProperties": false
                    }),
                    Capability::ProcessExecute,
                    Operation::Execute,
                )
                .expect("built-in build tool schema is valid"),
            )
            .expect("built-in build tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "workspace.status",
                    "1.0.0",
                    "Show the workspace Git status",
                    json!({
                        "type": "object",
                        "properties": {},
                        "additionalProperties": false
                    }),
                    Capability::ProcessExecute,
                    Operation::Execute,
                )
                .expect("built-in status tool schema is valid"),
            )
            .expect("built-in status tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "workspace.diff",
                    "1.0.0",
                    "Show the bounded workspace Git diff",
                    json!({
                        "type": "object",
                        "properties": {},
                        "additionalProperties": false
                    }),
                    Capability::ProcessExecute,
                    Operation::Execute,
                )
                .expect("built-in diff tool schema is valid"),
            )
            .expect("built-in diff tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "workspace.log",
                    "1.0.0",
                    "Show recent workspace Git history",
                    json!({
                        "type": "object",
                        "properties": {},
                        "additionalProperties": false
                    }),
                    Capability::ProcessExecute,
                    Operation::Execute,
                )
                .expect("built-in log tool schema is valid"),
            )
            .expect("built-in log tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "workspace.refs",
                    "1.0.0",
                    "Show recent workspace Git branches, remotes, and tags",
                    json!({
                        "type": "object",
                        "properties": {},
                        "additionalProperties": false
                    }),
                    Capability::ProcessExecute,
                    Operation::Execute,
                )
                .expect("built-in refs tool schema is valid"),
            )
            .expect("built-in refs tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "lsp.goto_definition",
                    "1.0.0",
                    "Query symbol definition in workspace using Language Server Protocol",
                    json!({
                        "type": "object",
                        "required": ["file", "line", "col"],
                        "properties": {
                            "file": {"type": "string", "description": "Relative workspace file path"},
                            "line": {"type": "integer", "description": "1-indexed line number"},
                            "col": {"type": "integer", "description": "1-indexed column number"},
                            "server": {"type": "string", "description": "Optional server kind (rust-analyzer, tsserver, pyright, gopls)"}
                        },
                        "additionalProperties": false
                    }),
                    Capability::FilesystemRead,
                    Operation::Read,
                )
                .expect("built-in lsp.goto_definition tool schema is valid"),
            )
            .expect("built-in lsp.goto_definition tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "lsp.find_references",
                    "1.0.0",
                    "Find all references to a symbol in workspace using Language Server Protocol",
                    json!({
                        "type": "object",
                        "required": ["file", "line", "col"],
                        "properties": {
                            "file": {"type": "string", "description": "Relative workspace file path"},
                            "line": {"type": "integer", "description": "1-indexed line number"},
                            "col": {"type": "integer", "description": "1-indexed column number"},
                            "include_declaration": {"type": "boolean", "description": "Whether to include definition"},
                            "server": {"type": "string", "description": "Optional server kind"}
                        },
                        "additionalProperties": false
                    }),
                    Capability::FilesystemRead,
                    Operation::Read,
                )
                .expect("built-in lsp.find_references tool schema is valid"),
            )
            .expect("built-in lsp.find_references tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "lsp.type_definition",
                    "1.0.0",
                    "Query symbol type definition in workspace using Language Server Protocol",
                    json!({
                        "type": "object",
                        "required": ["file", "line", "col"],
                        "properties": {
                            "file": {"type": "string", "description": "Relative workspace file path"},
                            "line": {"type": "integer", "description": "1-indexed line number"},
                            "col": {"type": "integer", "description": "1-indexed column number"},
                            "server": {"type": "string", "description": "Optional server kind"}
                        },
                        "additionalProperties": false
                    }),
                    Capability::FilesystemRead,
                    Operation::Read,
                )
                .expect("built-in lsp.type_definition tool schema is valid"),
            )
            .expect("built-in lsp.type_definition tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "lsp.diagnostics",
                    "1.0.0",
                    "Extract real-time compiler diagnostics before running tests",
                    json!({
                        "type": "object",
                        "properties": {
                            "file": {"type": "string", "description": "Optional relative workspace file path"},
                            "severity": {"type": "string", "enum": ["error", "warning", "info", "hint", "all"], "description": "Severity filter"},
                            "server": {"type": "string", "description": "Optional server kind"}
                        },
                        "additionalProperties": false
                    }),
                    Capability::FilesystemRead,
                    Operation::Read,
                )
                .expect("built-in lsp.diagnostics tool schema is valid"),
            )
            .expect("built-in lsp.diagnostics tool ID is unique");
        for definition in [
            ToolDefinition::new(
                "daedalus.audit",
                "0.1.0",
                "Inventory the workspace for an evidence-led audit",
                json!({"type": "object", "properties": {}, "additionalProperties": false}),
                Capability::FilesystemRead,
                Operation::Read,
            ),
            ToolDefinition::new(
                "argus.review",
                "0.1.0",
                "Review one workspace file",
                json!({
                    "type": "object",
                    "required": ["path"],
                    "properties": {"path": {"type": "string"}},
                    "additionalProperties": false
                }),
                Capability::FilesystemRead,
                Operation::Read,
            ),
            ToolDefinition::new(
                "ariadne.debt",
                "0.1.0",
                "Find explicit technical-debt markers",
                json!({"type": "object", "properties": {}, "additionalProperties": false}),
                Capability::FilesystemRead,
                Operation::Read,
            ),
            ToolDefinition::new(
                "hephaestus.measure",
                "0.1.0",
                "Run the fixed repository verifier",
                json!({"type": "object", "properties": {}, "additionalProperties": false}),
                Capability::ProcessExecute,
                Operation::Execute,
            ),
        ] {
            engine
                .register(definition.expect("built-in workflow tool schema is valid"))
                .expect("built-in workflow tool ID is unique");
        }
        for definition in [
            ToolDefinition::new(
                "evidence.inventory",
                "0.1.0",
                "Inventory files available in the bounded workspace",
                json!({"type": "object", "properties": {}, "additionalProperties": false}),
                Capability::FilesystemRead,
                Operation::Read,
            ),
            ToolDefinition::new(
                "evidence.search",
                "0.1.0",
                "Search bounded workspace evidence",
                json!({
                    "type": "object",
                    "required": ["query"],
                    "properties": {"query": {"type": "string"}},
                    "additionalProperties": false
                }),
                Capability::FilesystemRead,
                Operation::Read,
            ),
            ToolDefinition::new(
                "source.read",
                "0.1.0",
                "Read one bounded workspace source",
                json!({
                    "type": "object",
                    "required": ["path"],
                    "properties": {"path": {"type": "string"}},
                    "additionalProperties": false
                }),
                Capability::FilesystemRead,
                Operation::Read,
            ),
            ToolDefinition::new(
                "source.compare",
                "0.1.0",
                "Read two bounded workspace sources for comparison",
                json!({
                    "type": "object",
                    "required": ["left", "right"],
                    "properties": {
                        "left": {"type": "string"},
                        "right": {"type": "string"}
                    },
                    "additionalProperties": false
                }),
                Capability::FilesystemRead,
                Operation::Read,
            ),
            ToolDefinition::new(
                "browser.fetch",
                "0.1.0",
                "Fetch one exact approval-bound text URL without following redirects",
                json!({
                    "type": "object",
                    "required": ["url"],
                    "properties": {"url": {"type": "string"}},
                    "additionalProperties": false
                }),
                Capability::NetworkConnect,
                Operation::Connect,
            ),
            ToolDefinition::new(
                "citation.inventory",
                "0.1.0",
                "Find explicit URL and DOI markers in workspace sources",
                json!({"type": "object", "properties": {}, "additionalProperties": false}),
                Capability::FilesystemRead,
                Operation::Read,
            ),
        ] {
            engine
                .register(definition.expect("built-in research tool schema is valid"))
                .expect("built-in research tool ID is unique");
        }
        for definition in [
            ToolDefinition::new(
                "design.inventory",
                "0.1.0",
                "Inventory files available for bounded design analysis",
                json!({"type": "object", "properties": {}, "additionalProperties": false}),
                Capability::FilesystemRead,
                Operation::Read,
            ),
            ToolDefinition::new(
                "design.tokens",
                "0.1.0",
                "Find explicit design-token markers in workspace sources",
                json!({"type": "object", "properties": {}, "additionalProperties": false}),
                Capability::FilesystemRead,
                Operation::Read,
            ),
            ToolDefinition::new(
                "design.inspect",
                "0.1.0",
                "Read one bounded design source",
                json!({
                    "type": "object",
                    "required": ["path"],
                    "properties": {"path": {"type": "string"}},
                    "additionalProperties": false
                }),
                Capability::FilesystemRead,
                Operation::Read,
            ),
            ToolDefinition::new(
                "design.compare",
                "0.1.0",
                "Read two bounded design sources for comparison",
                json!({
                    "type": "object",
                    "required": ["left", "right"],
                    "properties": {
                        "left": {"type": "string"},
                        "right": {"type": "string"}
                    },
                    "additionalProperties": false
                }),
                Capability::FilesystemRead,
                Operation::Read,
            ),
            ToolDefinition::new(
                "accessibility.evidence",
                "0.1.0",
                "Inventory common accessibility markers without claiming conformance",
                json!({"type": "object", "properties": {}, "additionalProperties": false}),
                Capability::FilesystemRead,
                Operation::Read,
            ),
        ] {
            engine
                .register(definition.expect("built-in design tool schema is valid"))
                .expect("built-in design tool ID is unique");
        }
        engine
            .register(
                ToolDefinition::new(
                    "tool.search",
                    "1.0.0",
                    "Search available tools by natural language query or capability",
                    json!({
                        "type": "object",
                        "required": ["query"],
                        "properties": {
                            "query": {"type": "string"},
                            "limit": {"type": "integer"}
                        },
                        "additionalProperties": false
                    }),
                    Capability::FilesystemRead,
                    Operation::Read,
                )
                .expect("built-in tool.search schema is valid"),
            )
            .expect("built-in tool.search ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "cronjob_manage",
                    "1.0.0",
                    "Manage scheduled cron jobs and reminders (actions: create, list, update, pause, resume, run, remove)",
                    json!({
                        "type": "object",
                        "required": ["action"],
                        "properties": {
                            "action": {
                                "type": "string",
                                "enum": ["create", "list", "update", "pause", "resume", "run", "remove", "update_scratchpad"]
                            },
                            "job_id": {"type": "string"},
                            "name": {"type": "string"},
                            "schedule": {"type": "string"},
                            "command": {"type": "string"},
                            "workdir": {"type": "string"},
                            "deliver": {"type": "string"},
                            "monitor_mode": {"type": "boolean"},
                            "scratchpad": {"type": "string"}
                        },
                        "additionalProperties": false
                    }),
                    Capability::ProcessExecute,
                    Operation::Execute,
                )
                .expect("built-in cronjob_manage tool schema is valid"),
            )
            .expect("built-in cronjob_manage tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "session.search",
                    "1.0.0",
                    "Full-text search across past session transcripts in the current workspace",
                    json!({
                        "type": "object",
                        "required": ["query"],
                        "properties": {
                            "query": {"type": "string"},
                            "limit": {"type": "integer", "minimum": 1, "maximum": 20}
                        },
                        "additionalProperties": false
                    }),
                    Capability::FilesystemRead,
                    Operation::Read,
                )
                .expect("built-in session.search tool schema is valid"),
            )
            .expect("built-in session.search tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "skill.author",
                    "1.0.0",
                    "Author or update a workspace-local Markdown skill under .agents/skills/<id>/SKILL.md (requires approval; created disabled)",
                    json!({
                        "type": "object",
                        "required": ["id", "name", "description", "body"],
                        "properties": {
                            "id": {"type": "string"},
                            "name": {"type": "string"},
                            "description": {"type": "string"},
                            "body": {"type": "string"}
                        },
                        "additionalProperties": false
                    }),
                    Capability::FilesystemWrite,
                    Operation::Write,
                )
                .expect("built-in skill.author tool schema is valid"),
            )
            .expect("built-in skill.author tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "memory.read",
                    "1.0.0",
                    "Read bounded workspace persistent notes from .pandora/MEMORY.md and/or .pandora/USER.md",
                    json!({
                        "type": "object",
                        "properties": {
                            "target": {"type": "string", "enum": ["memory", "user", "both"]}
                        },
                        "additionalProperties": false
                    }),
                    Capability::FilesystemRead,
                    Operation::Read,
                )
                .expect("built-in memory.read tool schema is valid"),
            )
            .expect("built-in memory.read tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "memory.write",
                    "1.0.0",
                    "Update bounded workspace persistent notes in .pandora/MEMORY.md or .pandora/USER.md (requires approval)",
                    json!({
                        "type": "object",
                        "required": ["target", "content"],
                        "properties": {
                            "target": {"type": "string", "enum": ["memory", "user"]},
                            "content": {"type": "string"},
                            "mode": {"type": "string", "enum": ["replace", "append"]}
                        },
                        "additionalProperties": false
                    }),
                    Capability::FilesystemWrite,
                    Operation::Write,
                )
                .expect("built-in memory.write tool schema is valid"),
            )
            .expect("built-in memory.write tool ID is unique");
        engine
            .register(
                ToolDefinition::new(
                    "verification.visual",
                    "1.0.0",
                    "Execute visual verification script with synthetic CDP and headless browser canvas",
                    json!({
                        "type": "object",
                        "properties": {
                            "action": {
                                "type": "string",
                                "enum": ["visual_verify", "screenshot", "navigate", "eval"]
                            },
                            "url": {"type": "string"},
                            "html": {"type": "string"},
                            "viewport": {
                                "type": "object",
                                "properties": {
                                    "width": {"type": "integer"},
                                    "height": {"type": "integer"}
                                }
                            },
                            "steps": {
                                "type": "array",
                                "items": {
                                    "type": "object",
                                    "required": ["type"],
                                    "properties": {
                                        "type": {"type": "string"},
                                        "selector": {"type": "string"},
                                        "text": {"type": "string"},
                                        "name": {"type": "string"},
                                        "url": {"type": "string"},
                                        "expression": {"type": "string"},
                                        "expected_hash": {"type": "string"},
                                        "expected_text": {"type": "string"}
                                    }
                                }
                            }
                        },
                        "additionalProperties": true
                    }),
                    Capability::FilesystemRead,
                    Operation::Read,
                )
                .expect("built-in verification.visual tool schema is valid"),
            )
            .expect("built-in verification.visual tool ID is unique");
        for google_tool in crate::google_workspace::google_workspace_tool_definitions() {
            engine
                .register(google_tool)
                .expect("built-in Google Workspace tool ID is unique");
        }
        engine
    }

    pub fn register(&self, definition: ToolDefinition) -> Result<(), ToolError> {
        let mut definitions = self
            .definitions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if definitions.contains_key(definition.id()) {
            return Err(ToolError::DuplicateTool);
        }
        definitions.insert(definition.id().clone(), definition);
        Ok(())
    }

    pub fn register_batch(&self, definitions: Vec<ToolDefinition>) -> Result<(), ToolError> {
        let mut registered = self
            .definitions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut batch_ids = HashSet::with_capacity(definitions.len());
        if definitions.iter().any(|definition| {
            registered.contains_key(definition.id()) || !batch_ids.insert(definition.id().clone())
        }) {
            return Err(ToolError::DuplicateTool);
        }
        for definition in definitions {
            registered.insert(definition.id().clone(), definition);
        }
        Ok(())
    }

    /// Register the executable tool surface of a set of Gene manifests.
    ///
    /// Public because the service `runtime.tools` read model and the CLI
    /// `tool list --catalog active` read must resolve to the same set. Keeping
    /// one implementation is the point: a second, CLI-local copy of the alias
    /// and version rules would drift from the set the runtime actually calls.
    pub fn register_wasm_genes(
        &self,
        manifests: impl IntoIterator<Item = GeneManifest>,
    ) -> Result<(), ToolError> {
        let mut versions = HashMap::<GeneId, String>::new();
        let mut definitions = Vec::new();
        for manifest in manifests {
            if !manifest.capabilities().contains(&Capability::WasmExecute) {
                continue;
            }
            if let Some(version) = versions.get(manifest.id()) {
                if version == manifest.version() {
                    continue;
                }
                return Err(ToolError::DuplicateTool);
            }
            versions.insert(manifest.id().clone(), manifest.version().to_owned());
            definitions.push(
                ToolDefinition::new(
                    wasm_tool_alias(&manifest),
                    manifest.version(),
                    format!(
                        "Execute packaged WebAssembly Gene {}@{}",
                        manifest.id(),
                        manifest.version()
                    ),
                    json!({"type": "object", "additionalProperties": true}),
                    Capability::WasmExecute,
                    Operation::Execute,
                )?
                .with_execution_gene(manifest.id().clone()),
            );
        }
        self.register_batch(definitions)
    }

    pub(crate) fn unregister_batch(&self, tool_ids: &[GeneId]) {
        let tool_ids = tool_ids.iter().collect::<HashSet<_>>();
        let mut definitions = self
            .definitions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        definitions.retain(|tool_id, _| !tool_ids.contains(tool_id));
        drop(definitions);
        let mut plans = self
            .idempotent_plans
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let cache = &mut *plans;
        cache
            .map
            .retain(|_, plan| !tool_ids.contains(plan.tool_id()));
        cache.order.retain(|key| cache.map.contains_key(key));
    }

    pub fn list(&self) -> Vec<ToolDefinition> {
        let definitions = self
            .definitions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut values = definitions.values().cloned().collect::<Vec<_>>();
        values.sort_by(|left, right| left.id().cmp(right.id()));
        values
    }

    pub fn list_filtered(
        &self,
        profile: ToolProfile,
        explicit_tools: Option<&[String]>,
    ) -> Vec<ToolDefinition> {
        if matches!(profile, ToolProfile::None) {
            return Vec::new();
        }
        let explicit_set: Option<HashSet<String>> = explicit_tools.and_then(|explicit| {
            let set: HashSet<String> = explicit
                .iter()
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty())
                .collect();
            (!set.is_empty()).then_some(set)
        });
        let definitions = self
            .definitions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut values: Vec<ToolDefinition> = definitions
            .values()
            .filter(|tool| {
                let id = tool.id().as_str();
                let in_profile = match profile {
                    ToolProfile::Full => true,
                    ToolProfile::Coding => {
                        id.starts_with("workspace.")
                            || id.starts_with("daedalus.")
                            || id.starts_with("argus.")
                            || id.starts_with("ariadne.")
                            || id.starts_with("hephaestus.")
                            || id.starts_with("lsp.")
                            || id == "tool.search"
                            || id == "cronjob_manage"
                            || id == "verification.visual"
                            || id == "session.search"
                            || id == "skill.author"
                            || id == "memory.read"
                            || id == "memory.write"
                            || id.starts_with("google.")
                    }
                    ToolProfile::Minimal => {
                        id == "workspace.read"
                            || id == "workspace.search"
                            || id == "workspace.status"
                            || id == "tool.search"
                    }
                    ToolProfile::None => false,
                };
                if !in_profile {
                    return false;
                }
                if let Some(ref set) = explicit_set {
                    let id_lower = id.to_lowercase();
                    let name_lower = tool.name().to_lowercase();
                    set.contains(&id_lower) || set.contains(&name_lower)
                } else {
                    true
                }
            })
            .cloned()
            .collect();
        values.sort_by(|left, right| left.id().cmp(right.id()));
        values
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<ToolSearchResult> {
        let trimmed = query.trim().to_lowercase();
        let query_tokens: Vec<&str> = trimmed
            .split(|c: char| !c.is_alphanumeric() && c != '.' && c != '_')
            .filter(|s| !s.is_empty())
            .collect();

        let definitions = self
            .definitions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let mut results: Vec<ToolSearchResult> = definitions
            .values()
            .filter_map(|def| {
                let id_str = def.id().as_str().to_lowercase();
                let name_str = def.name().to_lowercase();
                let cap_str = def.capability().as_str().to_lowercase();
                let op_str = def.operation().as_str().to_lowercase();

                let mut score = 0.0;

                if id_str == trimmed {
                    score += 10.0;
                } else if id_str.contains(&trimmed) {
                    score += 5.0;
                }

                if name_str.contains(&trimmed) {
                    score += 3.0;
                }

                if cap_str.contains(&trimmed) || op_str.contains(&trimmed) {
                    score += 2.0;
                }

                for token in &query_tokens {
                    if id_str.contains(token) {
                        score += 2.0;
                    }
                    if name_str.contains(token) {
                        score += 1.5;
                    }
                    if cap_str.contains(token) || op_str.contains(token) {
                        score += 1.0;
                    }
                }

                if score > 0.0 || query_tokens.is_empty() {
                    Some(ToolSearchResult {
                        tool_id: def.id().as_str().to_string(),
                        name: def.name().to_string(),
                        version: def.version().to_string(),
                        capability: def.capability().as_str().to_string(),
                        operation: def.operation().as_str().to_string(),
                        score,
                    })
                } else {
                    None
                }
            })
            .collect();

        results.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.tool_id.cmp(&b.tool_id))
        });
        if limit > 0 {
            results.truncate(limit);
        }
        results
    }

    pub(crate) fn list_for_genes(&self, gene_ids: &[GeneId]) -> Vec<ToolDefinition> {
        let gene_ids = gene_ids.iter().cloned().collect::<HashSet<_>>();
        self.list()
            .into_iter()
            .filter(|definition| {
                execution_gene_id(definition).is_ok_and(|gene_id| gene_ids.contains(&gene_id))
            })
            .collect()
    }

    pub fn validate_call(&self, tool_id: &str, arguments: &Value) -> Result<(), ToolError> {
        let definition = self.definition(tool_id)?;
        validate_arguments(definition.input_schema(), arguments)
    }

    pub fn prepare_invocation(
        &self,
        tool_id: &str,
        arguments: &Value,
    ) -> Result<ToolInvocation, ToolError> {
        let harness_id = if is_research_tool(tool_id) {
            pandora_harnesses::RESEARCH_HARNESS_ID
        } else if is_design_tool(tool_id) {
            pandora_harnesses::DESIGN_HARNESS_ID
        } else {
            pandora_harnesses::CODING_HARNESS_ID
        };
        let harness = HarnessId::new(harness_id).expect("built-in Harness ID is valid");
        self.prepare_invocation_for_harness(tool_id, arguments, &harness)
    }

    pub fn prepare_invocation_for_harness(
        &self,
        tool_id: &str,
        arguments: &Value,
        harness: &HarnessId,
    ) -> Result<ToolInvocation, ToolError> {
        let definition = self.definition(tool_id)?;
        validate_arguments(definition.input_schema(), arguments)?;
        if let Some(gene_id) = definition.execution_gene_id().cloned() {
            let task = TaskIntent::new(
                serde_json::to_string(arguments)
                    .map_err(|error| ToolError::InvalidArguments(error.to_string()))?,
            )
            .map_err(|error| ToolError::InvalidArguments(error.to_string()))?
            .with_harness(harness.clone())
            .with_gene(gene_id);
            return Ok(ToolInvocation {
                tool_id: definition.id().clone(),
                task,
            });
        }
        let task = match definition.id().as_str() {
            "workspace.read" => task_from_argument(arguments, "read", "path")?,
            "workspace.search" => task_from_argument(arguments, "search", "query")?,
            "tool.search" => task_from_argument(arguments, "tool-search", "query")?,
            "workspace.patch" => {
                let path = required_text_argument(arguments, "path")?;
                let content = arguments
                    .get("content")
                    .or_else(|| arguments.get("replacement"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                TaskIntent::new(format!("patch:{path}:{content}"))
                    .map_err(|error| ToolError::InvalidArguments(error.to_string()))?
            }
            "workspace.replace" => {
                let path = required_text_argument(arguments, "path")?;
                let replacement = arguments
                    .get("replacement")
                    .or_else(|| arguments.get("content"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                TaskIntent::new(format!("patch:{path}:{replacement}"))
                    .map_err(|error| ToolError::InvalidArguments(error.to_string()))?
            }
            "workspace.verify" => {
                let summary = if arguments.get("compiler").and_then(|v| v.as_str()) == Some("blaze")
                {
                    "verify:blaze"
                } else {
                    "verify"
                };
                TaskIntent::new(summary)
                    .map_err(|error| ToolError::InvalidArguments(error.to_string()))?
            }
            "workspace.test" => TaskIntent::new("test")
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?,
            "workspace.format" => TaskIntent::new("format")
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?,
            "workspace.lint" => TaskIntent::new("lint")
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?,
            "workspace.build" => {
                let summary = if arguments.get("compiler").and_then(|v| v.as_str()) == Some("blaze")
                {
                    "build:blaze"
                } else {
                    "build"
                };
                TaskIntent::new(summary)
                    .map_err(|error| ToolError::InvalidArguments(error.to_string()))?
            }
            "workspace.status" => TaskIntent::new("status")
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?,
            "workspace.diff" => TaskIntent::new("diff")
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?,
            "workspace.log" => TaskIntent::new("log")
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?,
            "workspace.refs" => TaskIntent::new("refs")
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?,
            "daedalus.audit" => TaskIntent::new("audit")
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?,
            "argus.review" => task_from_argument(arguments, "deep-review", "path")?,
            "ariadne.debt" => TaskIntent::new("debt")
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?,
            "hephaestus.measure" => TaskIntent::new("measure")
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?,
            "evidence.inventory" => TaskIntent::new("evidence-inventory")
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?,
            "evidence.search" => task_from_argument(arguments, "evidence-search", "query")?,
            "source.read" => task_from_argument(arguments, "source-read", "path")?,
            "browser.fetch" => task_from_argument(arguments, "fetch", "url")?,
            "source.compare" => {
                let left = required_text_argument(arguments, "left")?;
                let right = required_text_argument(arguments, "right")?;
                TaskIntent::new(format!("source-compare:{left}|{right}"))
                    .map_err(|error| ToolError::InvalidArguments(error.to_string()))?
            }
            "citation.inventory" => TaskIntent::new("citation-inventory")
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?,
            "design.inventory" => TaskIntent::new("design-inventory")
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?,
            "design.tokens" => TaskIntent::new("design-tokens")
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?,
            "design.inspect" => task_from_argument(arguments, "design-inspect", "path")?,
            "design.compare" => {
                let left = required_text_argument(arguments, "left")?;
                let right = required_text_argument(arguments, "right")?;
                TaskIntent::new(format!("design-compare:{left}|{right}"))
                    .map_err(|error| ToolError::InvalidArguments(error.to_string()))?
            }
            "accessibility.evidence" => TaskIntent::new("accessibility-evidence")
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?,
            "cronjob_manage" => {
                let action = required_text_argument(arguments, "action")?;
                TaskIntent::new(format!("cronjob_manage:{action}"))
                    .map_err(|error| ToolError::InvalidArguments(error.to_string()))?
            }
            "verification.visual" => {
                let action = arguments
                    .get("action")
                    .and_then(|v| v.as_str())
                    .unwrap_or("visual_verify");
                TaskIntent::new(format!("verification.visual:{action}"))
                    .map_err(|error| ToolError::InvalidArguments(error.to_string()))?
            }
            "session.search" | "skill.author" | "memory.read" | "memory.write" => {
                TaskIntent::new(tool_id)
                    .map_err(|error| ToolError::InvalidArguments(error.to_string()))?
            }
            id if id.starts_with("google.") => TaskIntent::new(id)
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?,
            "lsp.goto_definition" => {
                let file = required_text_argument(arguments, "file")?;
                let line = arguments.get("line").and_then(|v| v.as_u64()).unwrap_or(1);
                let col = arguments.get("col").and_then(|v| v.as_u64()).unwrap_or(1);
                let server = arguments
                    .get("server")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                TaskIntent::new(format!("lsp:definition:{file}:{line}:{col}:{server}"))
                    .map_err(|error| ToolError::InvalidArguments(error.to_string()))?
            }
            "lsp.find_references" => {
                let file = required_text_argument(arguments, "file")?;
                let line = arguments.get("line").and_then(|v| v.as_u64()).unwrap_or(1);
                let col = arguments.get("col").and_then(|v| v.as_u64()).unwrap_or(1);
                let inc = arguments
                    .get("include_declaration")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                let server = arguments
                    .get("server")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                TaskIntent::new(format!("lsp:references:{file}:{line}:{col}:{inc}:{server}"))
                    .map_err(|error| ToolError::InvalidArguments(error.to_string()))?
            }
            "lsp.type_definition" => {
                let file = required_text_argument(arguments, "file")?;
                let line = arguments.get("line").and_then(|v| v.as_u64()).unwrap_or(1);
                let col = arguments.get("col").and_then(|v| v.as_u64()).unwrap_or(1);
                let server = arguments
                    .get("server")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                TaskIntent::new(format!("lsp:type-definition:{file}:{line}:{col}:{server}"))
                    .map_err(|error| ToolError::InvalidArguments(error.to_string()))?
            }
            "lsp.diagnostics" => {
                let file = arguments.get("file").and_then(|v| v.as_str()).unwrap_or("");
                let severity = arguments
                    .get("severity")
                    .and_then(|v| v.as_str())
                    .unwrap_or("all");
                let server = arguments
                    .get("server")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                TaskIntent::new(format!("lsp:diagnostics:{file}:{severity}:{server}"))
                    .map_err(|error| ToolError::InvalidArguments(error.to_string()))?
            }
            _ => {
                return Err(ToolError::UnsupportedTool(
                    definition.id().as_str().to_owned(),
                ));
            }
        };
        let gene_id = gene_id_for_tool(definition.id().as_str())?;
        let task = task.with_harness(harness.clone()).with_gene(gene_id);
        Ok(ToolInvocation {
            tool_id: definition.id().clone(),
            task,
        })
    }

    pub fn plan(
        &self,
        tool_id: &str,
        context: &ToolContext,
        arguments: Value,
        idempotency_key: &str,
        target: EffectTarget,
        resource_scope: ResourceScope,
    ) -> Result<ToolPlan, ToolError> {
        let payload = serde_json::to_vec(&arguments)
            .map_err(|error| ToolError::InvalidArguments(error.to_string()))?;
        self.plan_with_payload(
            tool_id,
            context,
            arguments,
            idempotency_key,
            target,
            resource_scope,
            &payload,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn plan_with_payload(
        &self,
        tool_id: &str,
        context: &ToolContext,
        arguments: Value,
        idempotency_key: &str,
        target: EffectTarget,
        resource_scope: ResourceScope,
        authorization_payload: &[u8],
    ) -> Result<ToolPlan, ToolError> {
        let definition = {
            let definitions = self
                .definitions
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let id = GeneId::new(tool_id.to_owned())
                .map_err(|_| ToolError::UnknownTool(tool_id.to_owned()))?;
            definitions
                .get(&id)
                .cloned()
                .ok_or_else(|| ToolError::UnknownTool(tool_id.to_owned()))?
        };
        validate_idempotency_key(idempotency_key)?;
        validate_arguments(definition.input_schema(), &arguments)?;
        let request = OperationRequest::new(
            context.execution_id().clone(),
            context.session_id().clone(),
            context.principal_id().clone(),
            context.execution_profile().clone(),
            definition.id().clone(),
            context.artifact_id().cloned(),
            definition.capability(),
            definition.operation(),
            target,
            resource_scope,
        )
        .map_err(ToolError::Request)?
        .with_payload_digest(authorization_payload)
        .map_err(ToolError::Request)?;
        let plan = ToolPlan {
            tool_id: definition.id().clone(),
            idempotency_key: idempotency_key.to_owned(),
            arguments,
            request,
        };
        let mut plans = self
            .idempotent_plans
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(existing) = plans.map.get(idempotency_key) {
            if existing == &plan {
                return Ok(existing.clone());
            }
            return Err(ToolError::IdempotencyConflict);
        }
        while plans.map.len() >= MAX_IDEMPOTENT_PLANS {
            if let Some(evicted) = plans.order.pop_front() {
                plans.map.remove(&evicted);
            } else {
                break;
            }
        }
        plans.order.push_back(idempotency_key.to_owned());
        plans.map.insert(idempotency_key.to_owned(), plan.clone());
        Ok(plan)
    }

    fn definition(&self, tool_id: &str) -> Result<ToolDefinition, ToolError> {
        let id = GeneId::new(tool_id.to_owned())
            .map_err(|_| ToolError::UnknownTool(tool_id.to_owned()))?;
        let definitions = self
            .definitions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        definitions
            .get(&id)
            .cloned()
            .ok_or_else(|| ToolError::UnknownTool(tool_id.to_owned()))
    }
}

fn execution_gene_id(definition: &ToolDefinition) -> Result<GeneId, ToolError> {
    definition
        .execution_gene_id()
        .cloned()
        .map(Ok)
        .unwrap_or_else(|| gene_id_for_tool(definition.id().as_str()))
}

fn wasm_tool_alias(manifest: &GeneManifest) -> String {
    let label = manifest
        .id()
        .as_str()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
                character
            } else {
                '_'
            }
        })
        .take(80)
        .collect::<String>();
    let identity = format!("{}@{}", manifest.id(), manifest.version());
    let digest = hash_artifact(identity.as_bytes());
    format!("package.{label}.{}", &digest["sha256:".len()..][..16])
}

fn gene_id_for_tool(tool_id: &str) -> Result<GeneId, ToolError> {
    let gene_id = match tool_id {
        "workspace.read" => "workspace.read",
        "workspace.search" => "workspace.search",
        "workspace.patch" => "patch.apply",
        "workspace.replace" => "patch.apply",
        "workspace.verify" => "verification.run",
        "workspace.test" => "tests.run",
        "workspace.format" => "format.check",
        "workspace.lint" => "lint.check",
        "workspace.build" => "build.check",
        "workspace.status" => "workspace.status",
        "workspace.diff" => "workspace.diff",
        "workspace.log" => "workspace.log",
        "workspace.refs" => "workspace.refs",
        "daedalus.audit" => "daedalus.audit",
        "argus.review" => "argus.review",
        "ariadne.debt" => "ariadne.debt",
        "hephaestus.measure" => "hephaestus.measure",
        "evidence.inventory" => "evidence.inventory",
        "evidence.search" => "evidence.search",
        "source.read" => "source.read",
        "browser.fetch" => "browser.fetch",
        "source.compare" => "source.compare",
        "citation.inventory" => "citation.inventory",
        "design.inventory" => "design.inventory",
        "design.tokens" => "design.tokens",
        "design.inspect" => "design.inspect",
        "design.compare" => "design.compare",
        "accessibility.evidence" => "accessibility.evidence",
        "cronjob_manage" => "cronjob.manage",
        "verification.visual" => "verification.visual",
        "lsp.goto_definition" => "lsp.goto_definition",
        "lsp.find_references" => "lsp.find_references",
        "lsp.type_definition" => "lsp.type_definition",
        "lsp.diagnostics" => "lsp.diagnostics",
        "session.search" => "session.search",
        "skill.author" => "skill.author",
        "memory.read" => "memory.read",
        "memory.write" => "memory.write",
        id if id.starts_with("google.") => id,
        unknown => return Err(ToolError::UnsupportedTool(unknown.to_owned())),
    };
    Ok(GeneId::new(gene_id).expect("built-in Gene ID is valid"))
}

fn is_research_tool(tool_id: &str) -> bool {
    matches!(
        tool_id,
        "evidence.inventory"
            | "evidence.search"
            | "source.read"
            | "browser.fetch"
            | "source.compare"
            | "citation.inventory"
    )
}

fn is_design_tool(tool_id: &str) -> bool {
    matches!(
        tool_id,
        "design.inventory"
            | "design.tokens"
            | "design.inspect"
            | "design.compare"
            | "accessibility.evidence"
    )
}

impl Default for ToolEngine {
    fn default() -> Self {
        Self::new()
    }
}

fn validate_schema(schema: &Value) -> Result<(), ToolError> {
    let Some(object) = schema.as_object() else {
        return Err(ToolError::InvalidSchema(
            "schema must be an object".to_owned(),
        ));
    };
    if object.get("type").and_then(Value::as_str) != Some("object") {
        return Err(ToolError::InvalidSchema(
            "schema type must be object".to_owned(),
        ));
    }
    if let Some(properties) = object.get("properties")
        && !properties.is_object()
    {
        return Err(ToolError::InvalidSchema(
            "schema properties must be an object".to_owned(),
        ));
    }
    if let Some(required) = object.get("required") {
        let Some(required) = required.as_array() else {
            return Err(ToolError::InvalidSchema(
                "schema required must be an array".to_owned(),
            ));
        };
        if required.iter().any(|value| value.as_str().is_none()) {
            return Err(ToolError::InvalidSchema(
                "schema required entries must be strings".to_owned(),
            ));
        }
    }
    Ok(())
}

fn validate_arguments(schema: &Value, arguments: &Value) -> Result<(), ToolError> {
    let Some(arguments) = arguments.as_object() else {
        return Err(ToolError::InvalidArguments(
            "tool arguments must be an object".to_owned(),
        ));
    };
    let schema = schema
        .as_object()
        .expect("validated tool schema is an object");
    if let Some(required) = schema.get("required").and_then(Value::as_array) {
        for name in required.iter().filter_map(Value::as_str) {
            if !arguments.contains_key(name) {
                return Err(ToolError::InvalidArguments(format!(
                    "missing required argument '{name}'"
                )));
            }
        }
    }
    let properties = schema.get("properties").and_then(Value::as_object);
    let additional_properties = schema
        .get("additionalProperties")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    for (name, value) in arguments {
        let Some(property) = properties.and_then(|props| props.get(name)) else {
            if !additional_properties {
                return Err(ToolError::InvalidArguments(format!(
                    "unknown argument '{name}'"
                )));
            }
            continue;
        };
        if let Some(expected) = property.get("type").and_then(Value::as_str)
            && !matches_type(value, expected)
        {
            return Err(ToolError::InvalidArguments(format!(
                "argument '{name}' must be {expected}"
            )));
        }
    }
    Ok(())
}

fn task_from_argument(
    arguments: &Value,
    action: &str,
    name: &str,
) -> Result<TaskIntent, ToolError> {
    let value = required_text_argument(arguments, name)?;
    TaskIntent::new(format!("{action}:{value}"))
        .map_err(|error| ToolError::InvalidArguments(error.to_string()))
}

fn required_text_argument<'a>(arguments: &'a Value, name: &str) -> Result<&'a str, ToolError> {
    let value = arguments.get(name).and_then(Value::as_str).ok_or_else(|| {
        ToolError::InvalidArguments(format!("argument '{name}' must be a string"))
    })?;
    if value.trim().is_empty() || value.chars().any(char::is_control) {
        return Err(ToolError::InvalidArguments(format!(
            "argument '{name}' is invalid"
        )));
    }
    Ok(value)
}

fn matches_type(value: &Value, expected: &str) -> bool {
    match expected {
        "array" => value.is_array(),
        "boolean" => value.is_boolean(),
        "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
        "null" => value.is_null(),
        "number" => value.is_number(),
        "object" => value.is_object(),
        "string" => value.is_string(),
        _ => false,
    }
}

fn validate_idempotency_key(value: &str) -> Result<(), ToolError> {
    if value.trim().is_empty() || value.chars().any(char::is_control) {
        return Err(ToolError::InvalidIdempotencyKey);
    }
    Ok(())
}

fn validate_text(field: &'static str, value: String) -> Result<String, ToolError> {
    let value = value.trim().to_owned();
    if value.is_empty() {
        return Err(ToolError::InvalidSchema(format!("{field} cannot be empty")));
    }
    if value.len() > 4096 || value.chars().any(char::is_control) {
        return Err(ToolError::InvalidSchema(format!("{field} is invalid")));
    }
    Ok(value)
}

fn bounded_text(value: &str, max_chars: usize) -> String {
    let mut result = value.chars().take(max_chars + 1).collect::<String>();
    if result.chars().count() > max_chars {
        result.pop();
        result.push('…');
    }
    result
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pandora_types::{
        ExecutionProfileBinding, ExecutionProfileBindingKind, GeneKind, hash_artifact,
    };
    use serde_json::json;

    fn definition() -> ToolDefinition {
        ToolDefinition::new(
            "workspace.read",
            "1.0.0",
            "Read workspace file",
            json!({
                "type": "object",
                "required": ["path"],
                "properties": {"path": {"type": "string"}},
                "additionalProperties": false
            }),
            Capability::FilesystemRead,
            Operation::Read,
        )
        .unwrap()
    }

    fn mcp_definition(id: &str) -> ToolDefinition {
        ToolDefinition::new(
            id,
            "2026-07-28",
            id,
            json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            Capability::McpInvoke,
            Operation::Invoke,
        )
        .unwrap()
    }

    fn context() -> ToolContext {
        ToolContext::new(
            ExecutionId::new("execution-1").unwrap(),
            SessionId::new("session-1").unwrap(),
            PrincipalId::new("principal-1").unwrap(),
            ExecutionProfile::new(
                "2.0.0-alpha.6",
                "windows",
                "x86_64",
                1,
                "workspace-1",
                hash_artifact(b"containment"),
                vec![
                    ExecutionProfileBinding::new(
                        ExecutionProfileBindingKind::Executor,
                        "filesystem",
                        Some("2.0.0-alpha.6"),
                        hash_artifact(b"filesystem"),
                    )
                    .unwrap(),
                ],
            )
            .unwrap(),
            Some(ArtifactId::new("artifact-1").unwrap()),
        )
    }

    fn plan(engine: &ToolEngine, key: &str, arguments: Value) -> Result<ToolPlan, ToolError> {
        engine.plan(
            "workspace.read",
            &context(),
            arguments,
            key,
            EffectTarget::path("README.md"),
            ResourceScope::workspace("workspace-1"),
        )
    }

    #[test]
    fn schema_rejects_missing_and_unknown_arguments() {
        let engine = ToolEngine::new();
        engine.register(definition()).unwrap();

        assert!(matches!(
            plan(&engine, "key-1", json!({})),
            Err(ToolError::InvalidArguments(_))
        ));
        assert!(matches!(
            plan(
                &engine,
                "key-2",
                json!({"path": "README.md", "extra": true})
            ),
            Err(ToolError::InvalidArguments(_))
        ));
    }

    #[test]
    fn unknown_tools_fail_closed() {
        let engine = ToolEngine::new();

        assert_eq!(
            plan(&engine, "key-1", json!({"path": "README.md"})),
            Err(ToolError::UnknownTool("workspace.read".to_owned()))
        );
    }

    #[test]
    fn batch_registration_is_atomic_on_collision() {
        let engine = ToolEngine::new();
        engine
            .register(mcp_definition("mcp.local.existing"))
            .unwrap();

        assert_eq!(
            engine.register_batch(vec![
                mcp_definition("mcp.local.fresh"),
                mcp_definition("mcp.local.existing"),
            ]),
            Err(ToolError::DuplicateTool)
        );
        assert_eq!(
            engine
                .list()
                .into_iter()
                .map(|tool| tool.id().as_str().to_owned())
                .collect::<Vec<_>>(),
            vec!["mcp.local.existing"]
        );
    }

    #[test]
    fn batch_registration_is_shared_and_removal_is_scoped() {
        let engine = ToolEngine::new();
        engine.register(definition()).unwrap();
        let shared = engine.clone();
        let imported = vec![
            mcp_definition("mcp.local.first"),
            mcp_definition("mcp.local.second"),
        ];
        let imported_ids = imported
            .iter()
            .map(|tool| tool.id().clone())
            .collect::<Vec<_>>();

        shared.register_batch(imported).unwrap();
        assert!(
            engine
                .list()
                .iter()
                .any(|tool| tool.id().as_str() == "mcp.local.first")
        );

        shared.unregister_batch(&imported_ids);
        assert_eq!(
            engine
                .list()
                .into_iter()
                .map(|tool| tool.id().as_str().to_owned())
                .collect::<Vec<_>>(),
            vec!["workspace.read"]
        );
    }

    #[test]
    fn packaged_wasm_genes_use_safe_aliases_and_exact_execution_bindings() {
        let manifest = GeneManifest::new(
            "example/echo",
            "1.0.0",
            GeneKind::Tool,
            vec![Capability::WasmExecute],
        )
        .unwrap();
        let engine = ToolEngine::new();
        engine
            .register_wasm_genes(vec![manifest.clone(), manifest.clone()])
            .unwrap();

        let tools = engine.list_for_genes(&[manifest.id().clone()]);
        assert_eq!(tools.len(), 1);
        let tool = &tools[0];
        assert!(tool.id().as_str().starts_with("package.example_echo."));
        assert!(
            tool.id()
                .as_str()
                .bytes()
                .all(|byte| { byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.') })
        );
        assert_eq!(tool.execution_gene_id(), Some(manifest.id()));

        let invocation = engine
            .prepare_invocation_for_harness(
                tool.id().as_str(),
                &json!({"value": 42}),
                &HarnessId::new("example/wasm-domain").unwrap(),
            )
            .unwrap();
        assert_eq!(invocation.task().summary(), r#"{"value":42}"#);
        assert_eq!(invocation.task().requested_gene(), Some(manifest.id()));
    }

    #[test]
    fn packaged_wasm_gene_version_conflicts_fail_atomically() {
        let engine = ToolEngine::new();
        let manifests = ["1.0.0", "2.0.0"].map(|version| {
            GeneManifest::new(
                "example/echo",
                version,
                GeneKind::Tool,
                vec![Capability::WasmExecute],
            )
            .unwrap()
        });

        assert_eq!(
            engine.register_wasm_genes(manifests),
            Err(ToolError::DuplicateTool)
        );
        assert!(engine.list().is_empty());
    }

    #[test]
    fn idempotency_makes_exact_retries_safe() {
        let engine = ToolEngine::new();
        engine.register(definition()).unwrap();
        let first = plan(&engine, "key-1", json!({"path": "README.md"})).unwrap();

        assert_eq!(
            plan(&engine, "key-1", json!({"path": "README.md"})),
            Ok(first.clone())
        );
        assert_eq!(
            plan(&engine, "key-1", json!({"path": "src/lib.rs"})),
            Err(ToolError::IdempotencyConflict)
        );
        assert_eq!(first.request().capability(), Capability::FilesystemRead);
    }

    #[test]
    fn plans_carry_scope_and_never_execute_scripts() {
        let engine = ToolEngine::with_builtins();
        let result = engine
            .plan(
                "workspace.read",
                &context(),
                json!({"path": "README.md"}),
                "key-1",
                EffectTarget::path("README.md"),
                ResourceScope::workspace("workspace-1"),
            )
            .unwrap();

        assert_eq!(
            result.request().resource_scope(),
            &ResourceScope::workspace("workspace-1")
        );
        assert!(
            engine
                .list()
                .iter()
                .any(|tool| tool.id().as_str() == "workspace.read")
        );
    }

    #[test]
    fn prepares_each_builtin_as_a_canonical_task() {
        let engine = ToolEngine::with_builtins();

        assert_eq!(
            engine
                .prepare_invocation("workspace.read", &json!({"path": "README.md"}))
                .unwrap()
                .task()
                .summary(),
            "read:README.md"
        );
        assert_eq!(
            engine
                .prepare_invocation("workspace.search", &json!({"query": "needle"}))
                .unwrap()
                .task()
                .summary(),
            "search:needle"
        );
        assert_eq!(
            engine
                .prepare_invocation(
                    "workspace.patch",
                    &json!({"path": "README.md", "content": "updated"})
                )
                .unwrap()
                .task()
                .summary(),
            "patch:README.md:updated"
        );
        assert_eq!(
            engine
                .prepare_invocation("workspace.verify", &json!({}))
                .unwrap()
                .task()
                .summary(),
            "verify"
        );
        assert_eq!(
            engine
                .prepare_invocation("workspace.test", &json!({}))
                .unwrap()
                .task()
                .summary(),
            "test"
        );
        assert_eq!(
            engine
                .prepare_invocation("workspace.format", &json!({}))
                .unwrap()
                .task()
                .summary(),
            "format"
        );
        assert_eq!(
            engine
                .prepare_invocation("workspace.lint", &json!({}))
                .unwrap()
                .task()
                .summary(),
            "lint"
        );
        assert_eq!(
            engine
                .prepare_invocation("workspace.build", &json!({}))
                .unwrap()
                .task()
                .summary(),
            "build"
        );
        assert_eq!(
            engine
                .prepare_invocation("workspace.status", &json!({}))
                .unwrap()
                .task()
                .summary(),
            "status"
        );
        assert_eq!(
            engine
                .prepare_invocation("workspace.diff", &json!({}))
                .unwrap()
                .task()
                .summary(),
            "diff"
        );
        assert_eq!(
            engine
                .prepare_invocation("workspace.log", &json!({}))
                .unwrap()
                .task()
                .summary(),
            "log"
        );
        for (tool, arguments, expected) in [
            ("daedalus.audit", json!({}), "audit"),
            (
                "argus.review",
                json!({"path": "src/lib.rs"}),
                "deep-review:src/lib.rs",
            ),
            ("ariadne.debt", json!({}), "debt"),
            ("hephaestus.measure", json!({}), "measure"),
            ("evidence.inventory", json!({}), "evidence-inventory"),
            (
                "evidence.search",
                json!({"query": "governance"}),
                "evidence-search:governance",
            ),
            (
                "source.read",
                json!({"path": "docs/source.md"}),
                "source-read:docs/source.md",
            ),
            (
                "browser.fetch",
                json!({"url": "https://example.test/docs"}),
                "fetch:https://example.test/docs",
            ),
            (
                "source.compare",
                json!({"left": "first.md", "right": "second.md"}),
                "source-compare:first.md|second.md",
            ),
            ("citation.inventory", json!({}), "citation-inventory"),
            ("design.inventory", json!({}), "design-inventory"),
            ("design.tokens", json!({}), "design-tokens"),
            (
                "design.inspect",
                json!({"path": "ui/theme.css"}),
                "design-inspect:ui/theme.css",
            ),
            (
                "design.compare",
                json!({"left": "first.css", "right": "second.css"}),
                "design-compare:first.css|second.css",
            ),
            (
                "accessibility.evidence",
                json!({}),
                "accessibility-evidence",
            ),
        ] {
            assert_eq!(
                engine
                    .prepare_invocation(tool, &arguments)
                    .unwrap()
                    .task()
                    .summary(),
                expected
            );
        }
        assert_eq!(
            engine
                .prepare_invocation("design.inventory", &json!({}))
                .unwrap()
                .task()
                .requested_harness()
                .unwrap()
                .as_str(),
            "design-domain"
        );
        for (tool, arguments, expected_gene) in [
            (
                "workspace.read",
                json!({"path": "README.md"}),
                "workspace.read",
            ),
            (
                "workspace.search",
                json!({"query": "needle"}),
                "workspace.search",
            ),
            (
                "workspace.patch",
                json!({"path": "README.md", "content": "updated"}),
                "patch.apply",
            ),
            ("workspace.verify", json!({}), "verification.run"),
            ("workspace.test", json!({}), "tests.run"),
            ("workspace.format", json!({}), "format.check"),
            ("workspace.status", json!({}), "workspace.status"),
            ("workspace.diff", json!({}), "workspace.diff"),
            ("workspace.log", json!({}), "workspace.log"),
            ("workspace.refs", json!({}), "workspace.refs"),
            ("daedalus.audit", json!({}), "daedalus.audit"),
            (
                "argus.review",
                json!({"path": "src/lib.rs"}),
                "argus.review",
            ),
            ("ariadne.debt", json!({}), "ariadne.debt"),
            ("hephaestus.measure", json!({}), "hephaestus.measure"),
        ] {
            assert_eq!(
                engine
                    .prepare_invocation(tool, &arguments)
                    .unwrap()
                    .task()
                    .requested_gene()
                    .unwrap()
                    .as_str(),
                expected_gene
            );
        }
    }

    #[test]
    fn preparation_rejects_a_registered_tool_without_an_executor_mapping() {
        let engine = ToolEngine::new();
        engine
            .register(
                ToolDefinition::new(
                    "custom.tool",
                    "1.0.0",
                    "Custom tool",
                    json!({"type": "object", "additionalProperties": false}),
                    Capability::FilesystemRead,
                    Operation::Read,
                )
                .unwrap(),
            )
            .unwrap();

        assert_eq!(
            engine.prepare_invocation("custom.tool", &json!({})),
            Err(ToolError::UnsupportedTool("custom.tool".to_owned()))
        );
    }

    #[test]
    fn test_tool_search_discovery() {
        let engine = ToolEngine::with_builtins();

        // 1. Search for workspace files
        let results = engine.search("read workspace", 5);
        assert!(!results.is_empty());
        assert_eq!(results[0].tool_id, "workspace.read");
        assert!(results[0].score > 5.0);

        // 2. Search for git diff
        let results = engine.search("git diff", 5);
        assert!(!results.is_empty());
        assert!(results.iter().any(|r| r.tool_id == "workspace.diff"));

        // 3. Search for search tool
        let results = engine.search("tool search", 5);
        assert!(!results.is_empty());
        assert_eq!(results[0].tool_id, "tool.search");

        // 4. Bounded limit truncation
        let results = engine.search("workspace", 2);
        assert_eq!(results.len(), 2);
    }

    #[test]
    fn test_blaze_acceleration_tool_intent() {
        let engine = ToolEngine::with_builtins();

        // 1. Standard verify invocation
        let plan_std = engine
            .prepare_invocation("workspace.verify", &json!({}))
            .unwrap();
        assert_eq!(plan_std.task().summary(), "verify");

        // 2. Blaze verify invocation
        let plan_blaze = engine
            .prepare_invocation(
                "workspace.verify",
                &json!({"compiler": "blaze", "incremental": true}),
            )
            .unwrap();
        assert_eq!(plan_blaze.task().summary(), "verify:blaze");

        // 3. Blaze build invocation
        let plan_build = engine
            .prepare_invocation("workspace.build", &json!({"compiler": "blaze"}))
            .unwrap();
        assert_eq!(plan_build.task().summary(), "build:blaze");
    }

    #[test]
    fn tool_engine_with_builtins_registers_google_workspace_tools() {
        let engine = ToolEngine::with_builtins();
        let tools = engine.list_filtered(ToolProfile::Full, None);
        for id in [
            "google.gmail.list",
            "google.gmail.read",
            "google.gmail.send",
            "google.gmail.reply",
            "google.gmail.draft",
            "google.gmail.modify_labels",
            "google.calendar.list",
            "google.calendar.create",
            "google.drive.search",
            "google.drive.create",
            "google.docs.read",
            "google.docs.append",
            "google.sheets.read",
            "google.sheets.append",
            "google.tasks.list",
            "google.tasks.create",
            "google.contacts.search",
            "google.knowledge.search",
        ] {
            assert!(tools.iter().any(|t| t.id().as_str() == id), "missing {id}");
        }
        assert!(
            engine
                .prepare_invocation("google.gmail.list", &json!({"query": "is:unread"}))
                .is_ok()
        );
        assert!(
            engine
                .prepare_invocation("google.gmail.read", &json!({}))
                .is_err()
        );
    }
}
