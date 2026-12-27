use super::{ParsedArgs, parse_options, slash};
use crate::output::{CliError, CommandResult, success};
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use crossterm::execute;
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use pandora_runtime::lsp_engine::LspEngine;
use pandora_runtime::{
    AgentCheckpoint, AgentCheckpointKind, AgentControlStop, AgentRunControl, AsciiGridRenderer,
    ForceDirectedLayout, Point2D, ViewportCamera,
};
use pandora_types::{LspDiagnostic, LspDiagnosticSeverity};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Position, Rect};
use ratatui::style::{Color as TuiColor, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Borders, Clear, Gauge, List, ListItem, Paragraph, Scrollbar,
    ScrollbarOrientation, ScrollbarState, Sparkline, Tabs,
};
use ratatui::{Frame, Terminal};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::cmp::min;
use std::collections::VecDeque;
use std::io::{self, IsTerminal, Stdout};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

const MAX_DISPLAY_CHARS: usize = 64 * 1024;
const MAX_TUI_MESSAGES: usize = 512;
const MAX_TUI_HISTORY: usize = 100;
const MAX_SPARKLINE_POINTS: usize = 32;
const POLL_INTERVAL: Duration = Duration::from_millis(250);
const WIDE_LAYOUT_MIN_WIDTH: u16 = 88;
const WIDE_LAYOUT_MIN_HEIGHT: u16 = 16;

type TuiTerminal = Terminal<CrosstermBackend<Stdout>>;

pub fn execute(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "provider",
            "session",
            "model",
            "max-turns",
            "max-tools",
            "theme",
            "mode",
            "permission",
            "tool-profile",
            "tools",
        ],
    )?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage("tui does not accept a positional task"));
    }
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(CliError::configuration(
            "tui requires an interactive terminal",
            json!({}),
        ));
    }

    let theme = TuiTheme::parse(parsed.value("theme"))?;
    let mut terminal = TerminalSession::enter()?;
    let mut app = App::new(parsed, theme);
    let result = app.run(&mut terminal.terminal);
    terminal.restore();
    result?;

    Ok(success(
        "tui",
        json!({
            "session_id": app.session_id,
            "status": "closed",
            "turns": app.turns,
        }),
        format!("TUI closed after {} turn(s)", app.turns),
    ))
}

struct TerminalSession {
    terminal: TuiTerminal,
    active: bool,
}

impl TerminalSession {
    fn enter() -> Result<Self, CliError> {
        terminal::enable_raw_mode().map_err(terminal_error)?;
        let mut stdout = io::stdout();
        if let Err(error) = execute!(stdout, EnterAlternateScreen, EnableMouseCapture) {
            let _ = terminal::disable_raw_mode();
            return Err(terminal_error(error));
        }
        let terminal = match Terminal::new(CrosstermBackend::new(stdout)) {
            Ok(terminal) => terminal,
            Err(error) => {
                let _ = terminal::disable_raw_mode();
                let _ = execute!(io::stdout(), LeaveAlternateScreen, DisableMouseCapture);
                return Err(terminal_error(error));
            }
        };
        Ok(Self {
            terminal,
            active: true,
        })
    }

    fn restore(&mut self) {
        if !self.active {
            return;
        }
        let _ = self.terminal.show_cursor();
        let _ = execute!(
            self.terminal.backend_mut(),
            LeaveAlternateScreen,
            DisableMouseCapture
        );
        let _ = terminal::disable_raw_mode();
        self.active = false;
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        self.restore();
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TuiTab {
    Console,
    Kanban,
    Memory,
    Governance,
}

impl TuiTab {
    const ALL: [Self; 4] = [Self::Console, Self::Kanban, Self::Memory, Self::Governance];

    fn index(self) -> usize {
        match self {
            Self::Console => 0,
            Self::Kanban => 1,
            Self::Memory => 2,
            Self::Governance => 3,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Console => "console",
            Self::Kanban => "kanban",
            Self::Memory => "memory",
            Self::Governance => "governance",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Console => " 1:Console ",
            Self::Kanban => " 2:Kanban & Fleet ",
            Self::Memory => " 3:Memory & Graph ",
            Self::Governance => " 4:Governance & Trust ",
        }
    }

    fn next(self) -> Self {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }

    fn previous(self) -> Self {
        Self::ALL[(self.index() + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "1" | "console" | "chat" | "agent" => Some(Self::Console),
            "2" | "kanban" | "fleet" | "board" => Some(Self::Kanban),
            "3" | "memory" | "graph" | "context" => Some(Self::Memory),
            "4" | "governance" | "trust" | "packages" => Some(Self::Governance),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct TuiSkillItem {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    description: &'static str,
    enabled: bool,
}

fn default_skills() -> Vec<TuiSkillItem> {
    vec![
        TuiSkillItem {
            id: "coding",
            name: "Coding Domain Harness",
            category: "Domain Harness",
            description: "Autonomous code editing, patching, refactoring, and AST validation",
            enabled: true,
        },
        TuiSkillItem {
            id: "security",
            name: "Security Domain Harness",
            category: "Domain Harness",
            description: "Daedalus security auditor, CVE vulnerability analysis, secret scanner",
            enabled: true,
        },
        TuiSkillItem {
            id: "research",
            name: "Research Domain Harness",
            category: "Domain Harness",
            description: "Semantic codebase search, symbol navigation, documentation synthesis",
            enabled: true,
        },
        TuiSkillItem {
            id: "operations",
            name: "Operations Domain Harness",
            category: "Domain Harness",
            description: "Governed git lifecycle, environment verification, container checks",
            enabled: true,
        },
        TuiSkillItem {
            id: "data",
            name: "Data Domain Harness",
            category: "Domain Harness",
            description: "Data pipeline transformation, schema mapping, and lakehouse checks",
            enabled: false,
        },
        TuiSkillItem {
            id: "architecture",
            name: "Architecture Domain Harness",
            category: "Domain Harness",
            description: "System design, component boundary analysis, and dependency DAGs",
            enabled: false,
        },
        TuiSkillItem {
            id: "patch",
            name: "Patch Gene",
            category: "Core Gene",
            description: "Atomic syntax-validated file mutations with instant rollback",
            enabled: true,
        },
        TuiSkillItem {
            id: "test",
            name: "Test Gene",
            category: "Core Gene",
            description: "Governed test execution with failure isolation and output capture",
            enabled: true,
        },
        TuiSkillItem {
            id: "read",
            name: "Read Gene",
            category: "Core Gene",
            description: "Bounded safe file and symbol reader with path validation",
            enabled: true,
        },
        TuiSkillItem {
            id: "search",
            name: "Search Gene",
            category: "Core Gene",
            description: "High-speed ripgrep/ast-grep codebase search and regex matching",
            enabled: true,
        },
        TuiSkillItem {
            id: "diff",
            name: "Diff Gene",
            category: "Core Gene",
            description: "Semantic unified diff generator with syntax highlighting",
            enabled: true,
        },
        TuiSkillItem {
            id: "status",
            name: "Status Gene",
            category: "Core Gene",
            description: "Zero-token governed workspace health and git status inspection",
            enabled: true,
        },
        TuiSkillItem {
            id: "format",
            name: "Format Gene",
            category: "Core Gene",
            description: "Code style auto-formatter adhering to project configurations",
            enabled: true,
        },
        TuiSkillItem {
            id: "lint",
            name: "Lint Gene",
            category: "Core Gene",
            description: "Static AST linter and compiler diagnostic verifier",
            enabled: true,
        },
        TuiSkillItem {
            id: "audit",
            name: "Daedalus Auditor",
            category: "Workflow Gene",
            description: "Static security, credential leak prevention, and privilege monitor",
            enabled: true,
        },
        TuiSkillItem {
            id: "argus",
            name: "Argus Reviewer",
            category: "Workflow Gene",
            description: "Adversarial code reviewer, fuzz check verifier, and proof checker",
            enabled: false,
        },
        TuiSkillItem {
            id: "debt",
            name: "Ariadne Debt",
            category: "Workflow Gene",
            description: "Technical debt tracker and architectural complexity evaluator",
            enabled: false,
        },
        TuiSkillItem {
            id: "measure",
            name: "Hephaestus Measure",
            category: "Workflow Gene",
            description: "Performance benchmarking, latency profiling, and memory tracking",
            enabled: false,
        },
        TuiSkillItem {
            id: "guide",
            name: "Athena Guide",
            category: "Workflow Gene",
            description: "Architectural constraint validator and design decision guide",
            enabled: true,
        },
    ]
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
struct KeyProviderPreset {
    name: &'static str,
    label: &'static str,
    env_var: &'static str,
    help: &'static str,
}

const KEY_PROVIDER_PRESETS: &[KeyProviderPreset] = &[
    KeyProviderPreset {
        name: "anthropic",
        label: "Anthropic Claude (3.7 / 3.5)",
        env_var: "ANTHROPIC_API_KEY",
        help: "Starts with sk-ant-... from console.anthropic.com",
    },
    KeyProviderPreset {
        name: "openai",
        label: "OpenAI Direct (GPT-4o / o-series)",
        env_var: "OPENAI_API_KEY",
        help: "Starts with sk-proj-... from platform.openai.com",
    },
    KeyProviderPreset {
        name: "gemini",
        label: "Google Gemini (2.0 / 1.5 Pro)",
        env_var: "GEMINI_API_KEY",
        help: "From aistudio.google.com or Vertex AI",
    },
    KeyProviderPreset {
        name: "groq",
        label: "Groq Fast (Llama 3.3 70B)",
        env_var: "GROQ_API_KEY",
        help: "Starts with gsk_... from console.groq.com",
    },
    KeyProviderPreset {
        name: "deepseek",
        label: "DeepSeek (V3 / R1 Reasoner)",
        env_var: "DEEPSEEK_API_KEY",
        help: "Starts with sk-... from platform.deepseek.com",
    },
    KeyProviderPreset {
        name: "openrouter",
        label: "OpenRouter (Multi-Model Gateway)",
        env_var: "OPENROUTER_API_KEY",
        help: "Starts with sk-or-... from openrouter.ai/keys",
    },
    KeyProviderPreset {
        name: "mistral",
        label: "Mistral AI (Codestral / Large)",
        env_var: "MISTRAL_API_KEY",
        help: "From console.mistral.ai",
    },
    KeyProviderPreset {
        name: "ollama",
        label: "Ollama Local (Offline / No Key)",
        env_var: "OLLAMA_API_KEY",
        help: "Local daemon at http://localhost:11434 (use 'local' or leave blank)",
    },
    KeyProviderPreset {
        name: "copilot",
        label: "GitHub Copilot Subscription",
        env_var: "COPILOT_OAUTH_TOKEN",
        help: "Extracted GitHub Copilot subscription token",
    },
];

#[derive(Clone, Debug, Eq, PartialEq)]
struct PaletteEntry {
    command: &'static str,
    category: &'static str,
    description: &'static str,
    immediate: bool,
}

const PALETTE_ENTRIES: &[PaletteEntry] = &[
    PaletteEntry {
        command: "/goal",
        category: "Agent",
        description: "Execute long-horizon autonomous task with self-healing verification gates (/goal <task>)",
        immediate: false,
    },
    PaletteEntry {
        command: "/branch",
        category: "Worktree",
        description: "Manage isolated git worktree branches (list, create, checkout, cleanup)",
        immediate: true,
    },
    PaletteEntry {
        command: "/pr",
        category: "Worktree",
        description: "Pull request lifecycle for isolated worktrees (create, status)",
        immediate: false,
    },
    PaletteEntry {
        command: "/help",
        category: "Core",
        description: "Show all TUI commands and workflow shortcuts",
        immediate: true,
    },
    PaletteEntry {
        command: "/model",
        category: "Model",
        description: "Open interactive Pandora model & provider selector modal (Ctrl+M)",
        immediate: true,
    },
    PaletteEntry {
        command: "/keys",
        category: "Setup",
        description: "Open interactive Provider Key Vault modal to configure BYOK API keys (F3 / Ctrl+K)",
        immediate: true,
    },
    PaletteEntry {
        command: "/key",
        category: "Setup",
        description: "Configure provider API key in local .env (masked input modal)",
        immediate: true,
    },
    PaletteEntry {
        command: "/config",
        category: "Setup",
        description: "Inspect or update active runtime configuration (/config set model.default <m>)",
        immediate: true,
    },
    PaletteEntry {
        command: "/provider",
        category: "Setup",
        description: "List or add custom OpenAI/Anthropic provider profiles (/provider add <name> <url> [model])",
        immediate: true,
    },
    PaletteEntry {
        command: "/login",
        category: "Setup",
        description: "Authenticate via OAuth 2.0 PKCE or local endpoint (/login <claude|openai|copilot|openrouter|nous|ollama>)",
        immediate: true,
    },
    PaletteEntry {
        command: "/account",
        category: "Setup",
        description: "List or switch multi-account OAuth & API credentials (/account <label>)",
        immediate: true,
    },
    PaletteEntry {
        command: "/backdrop",
        category: "View",
        description: "Cycle or set TrueColor terminal mural backdrop (subtle, vivid, off) [Alt+B]",
        immediate: true,
    },
    PaletteEntry {
        command: "/tools",
        category: "Harness",
        description: "Inspect active Domain Harnesses, Coding Genes, Workflow Genes, and Skills",
        immediate: true,
    },
    PaletteEntry {
        command: "/harness",
        category: "Harness",
        description: "Inspect 8-component Harness² tree, recursive engine, and improvement library",
        immediate: true,
    },
    PaletteEntry {
        command: "/dsrs",
        category: "Reasoning",
        description: "Inspect Declarative Structured Reasoning (DSRs) signatures and Chain-of-Thought",
        immediate: true,
    },
    PaletteEntry {
        command: "/gepa",
        category: "Evolution",
        description: "Inspect Genetic-Pareto (GEPA) multi-objective frontier and reflective optimization",
        immediate: true,
    },
    PaletteEntry {
        command: "/ladder",
        category: "Evolution",
        description: "Inspect 6-Level Optimization Ladder (L0->L5) & Triad Failure Safeguards",
        immediate: true,
    },
    PaletteEntry {
        command: "/genome",
        category: "Evolution",
        description: "Inspect Darwin whole-agent genome (prompt + tools + model + params)",
        immediate: true,
    },
    PaletteEntry {
        command: "/routing-card",
        category: "Evolution",
        description: "Display empirical Task-Domain Routing Card mapped to Pareto champions",
        immediate: true,
    },
    PaletteEntry {
        command: "/lineage",
        category: "Evolution",
        description: "Inspect Darwinian mutation lineage DAG & HTML visualizer export",
        immediate: true,
    },
    PaletteEntry {
        command: "/depth",
        category: "Evolution",
        description: "Inspect Meta^n recursive emergent depth stack & Omega fixed-point",
        immediate: true,
    },
    PaletteEntry {
        command: "/prp",
        category: "Engineering",
        description: "Inspect Product Requirement Prompt & 4-level progressive validation gates",
        immediate: true,
    },
    PaletteEntry {
        command: "/effort",
        category: "Model",
        description: "Show or change reasoning effort level (low, medium, high, max) [Alt+Left/Right]",
        immediate: true,
    },
    PaletteEntry {
        command: "/resume",
        category: "Session",
        description: "Open interactive session picker or resume a session ID (Alt+R)",
        immediate: true,
    },
    PaletteEntry {
        command: "/fork",
        category: "Session",
        description: "Fork the active session into a fresh session branch",
        immediate: true,
    },
    PaletteEntry {
        command: "/rewind",
        category: "Session",
        description: "Rewind the transcript by one turn",
        immediate: true,
    },
    PaletteEntry {
        command: "/compact",
        category: "Session",
        description: "Compact older transcript turns into a concise handoff summary",
        immediate: true,
    },
    PaletteEntry {
        command: "/update",
        category: "System",
        description: "Check for updates or upgrade Pandora to the latest release (/update [ver|check|rollback])",
        immediate: true,
    },
    PaletteEntry {
        command: "/uninstall",
        category: "System",
        description: "Uninstall Pandora configuration and data (/uninstall --yes)",
        immediate: true,
    },
    PaletteEntry {
        command: "/todos",
        category: "Kanban",
        description: "Toggle inline session Todo & Kanban card (Alt+X)",
        immediate: true,
    },
    PaletteEntry {
        command: "/usage",
        category: "Telemetry",
        description: "Show provider token usage, cost, turn latency, and cache state",
        immediate: true,
    },
    PaletteEntry {
        command: "/info",
        category: "Telemetry",
        description: "Toggle detailed runtime & session info card (Alt+I)",
        immediate: true,
    },
    PaletteEntry {
        command: "/hotkeys",
        category: "Core",
        description: "List all keyboard shortcuts and ergonomic bindings (/keys)",
        immediate: true,
    },
    PaletteEntry {
        command: "/skills",
        category: "Harness",
        description: "Open interactive Skills & Domain Harnesses Hub modal (F4 / Ctrl+S)",
        immediate: true,
    },
    PaletteEntry {
        command: "/diagnostics",
        category: "Code",
        description: "Open real-time LSP compiler diagnostics modal (/lsp)",
        immediate: true,
    },
    PaletteEntry {
        command: "/hill-climb",
        category: "Harness",
        description: "Score a goal's hill-climbability (0..100) for continuous verifiable iteration",
        immediate: true,
    },
    PaletteEntry {
        command: "/confidence",
        category: "Harness",
        description: "Inspect stepped confidence gate & spike-check verification status",
        immediate: true,
    },
    PaletteEntry {
        command: "/autopoke",
        category: "Harness",
        description: "Inspect unfinished Todo continuation gate and retry budget (max 3 attempts)",
        immediate: true,
    },
    PaletteEntry {
        command: "/selfdev",
        category: "Harness",
        description: "Show governed Pandora Self-Development & atomic reload workflow",
        immediate: true,
    },
    PaletteEntry {
        command: "/stash",
        category: "Core",
        description: "Park or restore current composer prompt draft (Ctrl+S)",
        immediate: true,
    },
    PaletteEntry {
        command: "/focus",
        category: "View",
        description: "Toggle distraction-free Focus Mode",
        immediate: true,
    },
    PaletteEntry {
        command: "/dock",
        category: "View",
        description: "Toggle bottom Live Work Dock for active jobs & fleet subagents (Ctrl+T)",
        immediate: true,
    },
    PaletteEntry {
        command: "/setup",
        category: "Setup",
        description: "Show available model provider presets (ollama, openrouter, nous, deepseek, openai, anthropic, groq)",
        immediate: true,
    },
    PaletteEntry {
        command: "/setup ollama",
        category: "Setup",
        description: "Configure local Ollama provider preset (http://localhost:11434/v1)",
        immediate: true,
    },
    PaletteEntry {
        command: "/setup openrouter",
        category: "Setup",
        description: "Configure OpenRouter gateway provider preset",
        immediate: true,
    },
    PaletteEntry {
        command: "/setup nous",
        category: "Setup",
        description: "Configure Nous Portal / Inference API preset (Hermes-3-Llama-3.1-70B)",
        immediate: true,
    },
    PaletteEntry {
        command: "/setup anthropic",
        category: "Setup",
        description: "Configure Anthropic Claude provider preset",
        immediate: true,
    },
    PaletteEntry {
        command: "/setup openai",
        category: "Setup",
        description: "Configure OpenAI Direct provider preset",
        immediate: true,
    },
    PaletteEntry {
        command: "/setup deepseek",
        category: "Setup",
        description: "Configure DeepSeek API provider preset",
        immediate: true,
    },
    PaletteEntry {
        command: "/setup groq",
        category: "Setup",
        description: "Configure Groq Fast Inference LPU preset",
        immediate: true,
    },
    PaletteEntry {
        command: "/fleet-health",
        category: "Fleet",
        description: "Inspect local privacy-safe fleet & budget operations snapshot",
        immediate: true,
    },
    PaletteEntry {
        command: "/kanban",
        category: "Kanban",
        description: "Load and display local Kanban board tasks by status column",
        immediate: true,
    },
    PaletteEntry {
        command: "/packages",
        category: "Packages",
        description: "List locally admitted package identities and states",
        immediate: true,
    },
    PaletteEntry {
        command: "/distribution",
        category: "Packages",
        description: "List verified downloads and their trust/admission state",
        immediate: true,
    },
    PaletteEntry {
        command: "/approve",
        category: "Governance",
        description: "Approve and resume the currently pending governed task",
        immediate: true,
    },
    PaletteEntry {
        command: "/deny",
        category: "Governance",
        description: "Deny and abort the currently pending governed task",
        immediate: true,
    },
    PaletteEntry {
        command: "/status",
        category: "Coding Gene",
        description: "Run core Coding Gene: workspace git status inspection",
        immediate: true,
    },
    PaletteEntry {
        command: "/diff",
        category: "Coding Gene",
        description: "Run core Coding Gene: inspect current workspace git diff",
        immediate: true,
    },
    PaletteEntry {
        command: "/test",
        category: "Coding Gene",
        description: "Run core Coding Gene: execute workspace test verification",
        immediate: true,
    },
    PaletteEntry {
        command: "/lint",
        category: "Coding Gene",
        description: "Run core Coding Gene: run static linter analysis",
        immediate: true,
    },
    PaletteEntry {
        command: "/build",
        category: "Coding Gene",
        description: "Run core Coding Gene: run workspace build check",
        immediate: true,
    },
    PaletteEntry {
        command: "/audit",
        category: "Workflow Gene",
        description: "Run Daedalus workspace architecture & inventory audit",
        immediate: true,
    },
    PaletteEntry {
        command: "/debt",
        category: "Workflow Gene",
        description: "Run Ariadne technical debt marker inspection",
        immediate: true,
    },
    PaletteEntry {
        command: "/measure",
        category: "Workflow Gene",
        description: "Run Hephaestus verification measurement workflow",
        immediate: true,
    },
    PaletteEntry {
        command: "/guide",
        category: "Workflow Gene",
        description: "Run Athena architectural guidance workflow",
        immediate: true,
    },
    PaletteEntry {
        command: "/coding",
        category: "Harness",
        description: "Inspect the Coding Domain Harness capabilities",
        immediate: true,
    },
    PaletteEntry {
        command: "/tab console",
        category: "View",
        description: "Switch workspace view to Tab 1: Agent Console",
        immediate: true,
    },
    PaletteEntry {
        command: "/tab kanban",
        category: "View",
        description: "Switch workspace view to Tab 2: Kanban & Fleet",
        immediate: true,
    },
    PaletteEntry {
        command: "/tab memory",
        category: "View",
        description: "Switch workspace view to Tab 3: Memory & Graph",
        immediate: true,
    },
    PaletteEntry {
        command: "/tab governance",
        category: "View",
        description: "Switch workspace view to Tab 4: Governance & Trust",
        immediate: true,
    },
    PaletteEntry {
        command: "/sidebar",
        category: "View",
        description: "Toggle the right-hand Telemetry & Inspector sidebar",
        immediate: true,
    },
    PaletteEntry {
        command: "/theme auto",
        category: "Theme",
        description: "Switch presentation palette to Auto (Cyan/Green)",
        immediate: true,
    },
    PaletteEntry {
        command: "/theme dark",
        category: "Theme",
        description: "Switch presentation palette to High-Contrast Dark",
        immediate: true,
    },
    PaletteEntry {
        command: "/theme light",
        category: "Theme",
        description: "Switch presentation palette to Daylight Blue/Green",
        immediate: true,
    },
    PaletteEntry {
        command: "/theme mono",
        category: "Theme",
        description: "Switch presentation palette to Monochrome terminal style",
        immediate: true,
    },
    PaletteEntry {
        command: "/rollout ",
        category: "Evolution",
        description: "Inspect staged rollout budgets, scorecards, and approvals by ID",
        immediate: false,
    },
    PaletteEntry {
        command: "/memory-retention",
        category: "Memory",
        description: "Show the scoped revoked-record compaction workflow",
        immediate: true,
    },
    PaletteEntry {
        command: "/memory-transfer",
        category: "Memory",
        description: "Show the cross-project memory consolidation policy",
        immediate: true,
    },
    PaletteEntry {
        command: "/storage-lifecycle",
        category: "Governance",
        description: "Show provider storage lifecycle evidence commands",
        immediate: true,
    },
    PaletteEntry {
        command: "/trust-transparency",
        category: "Governance",
        description: "Show chained trust-root and package admission transparency commands",
        immediate: true,
    },
    PaletteEntry {
        command: "/mode autonomous",
        category: "Governance",
        description: "Switch to Autonomous execution mode (zero prompt barriers)",
        immediate: true,
    },
    PaletteEntry {
        command: "/mode supervised",
        category: "Governance",
        description: "Switch to Supervised execution mode (requires approval on mutating operations)",
        immediate: true,
    },
    PaletteEntry {
        command: "/mode read-only",
        category: "Governance",
        description: "Switch to Read-Only mode (strictly read operations only)",
        immediate: true,
    },
    PaletteEntry {
        command: "/preset",
        category: "Prompt",
        description: "List available reusable prompt presets and roles",
        immediate: true,
    },
    PaletteEntry {
        command: "/domain-starter",
        category: "SDK",
        description: "Show the safe Domain Harness scaffold workflow",
        immediate: true,
    },
    PaletteEntry {
        command: "/meta-starter",
        category: "SDK",
        description: "Show the safe Meta Harness scaffold workflow",
        immediate: true,
    },
    PaletteEntry {
        command: "/gene-pack",
        category: "SDK",
        description: "Show the declarative Gene pack evaluation workflow",
        immediate: true,
    },
    PaletteEntry {
        command: "/canary-loop",
        category: "Evolution",
        description: "Show the governed scheduled-canary evaluation workflow",
        immediate: true,
    },
    PaletteEntry {
        command: "/session",
        category: "Core",
        description: "Display the active governed session ID",
        immediate: true,
    },
    PaletteEntry {
        command: "/activity",
        category: "Core",
        description: "Display the typed public TUI activity state",
        immediate: true,
    },
    PaletteEntry {
        command: "/clear",
        category: "Core",
        description: "Clear the console transcript buffer",
        immediate: true,
    },
    PaletteEntry {
        command: "/exit",
        category: "Core",
        description: "Close the Pandora TUI session",
        immediate: true,
    },
];

#[derive(Clone, Debug, Default)]
struct KanbanSnapshot {
    board_id: String,
    todo: Vec<String>,
    in_progress: Vec<String>,
    blocked: Vec<String>,
    done: Vec<String>,
}

#[derive(Clone, Debug, Default)]
struct FleetSnapshot {
    status: String,
    ready_nodes: u64,
    running_supervisors: u64,
    stale_supervisors: u64,
    jobs_queued: u64,
    jobs_running: u64,
    orchestrations_queued: u64,
    orchestrations_running: u64,
    active_leases: u64,
    run_count: u64,
    tokens_consumed: u64,
    tokens_ceiling: u64,
    cost_display: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReasoningEffort {
    Low,
    Medium,
    High,
    Max,
}

impl ReasoningEffort {
    const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Max];

    fn name(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Max => "max",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Low => Self::Medium,
            Self::Medium => Self::High,
            Self::High => Self::Max,
            Self::Max => Self::Low,
        }
    }

    fn previous(self) -> Self {
        match self {
            Self::Low => Self::Max,
            Self::Medium => Self::Low,
            Self::High => Self::Medium,
            Self::Max => Self::High,
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "low" | "minimal" | "fast" => Some(Self::Low),
            "medium" | "med" | "default" | "balanced" => Some(Self::Medium),
            "high" | "deep" => Some(Self::High),
            "max" | "xhigh" | "ultra" => Some(Self::Max),
            _ => None,
        }
    }
}

/// Snapshot of active compiler and linter diagnostics.
#[derive(Clone, Debug, Default)]
pub struct LspDiagnosticsSnapshot {
    pub total_errors: usize,
    pub total_warnings: usize,
    pub total_infos: usize,
    pub items: Vec<LspDiagnostic>,
    pub last_updated_ms: u128,
}

type CachedWorkspaceEntries = (Instant, Vec<(String, bool)>);

struct App {
    args: ParsedArgs,
    input: Vec<char>,
    cursor: usize,
    history: Vec<String>,
    history_index: Option<usize>,
    draft_stash: Vec<String>,
    autocomplete_index: usize,
    messages: Vec<String>,
    session_id: Option<String>,
    pending: Option<PendingTask>,
    turns: u32,
    last_turn_ms: Option<u128>,
    effort: ReasoningEffort,
    centered_layout: bool,
    scroll_bookmark: Option<usize>,
    todo_card_open: bool,
    info_card_open: bool,
    backdrop_mode: super::tui_backdrop::BackdropMode,
    theme: TuiTheme,
    activity: TuiActivity,
    active_tab: TuiTab,
    sidebar_visible: bool,
    welcome_card: bool,
    focus_mode: bool,
    work_dock_open: bool,
    scroll_offset: usize,
    palette_open: bool,
    palette_query: Vec<char>,
    palette_index: usize,
    model_picker_open: bool,
    model_picker_query: Vec<char>,
    model_picker_index: usize,
    key_modal_open: bool,
    key_modal_env: String,
    key_modal_input: Vec<char>,
    key_modal_provider_index: usize,
    skills_modal_open: bool,
    skills_modal_query: Vec<char>,
    skills_modal_index: usize,
    diagnostics_modal_open: bool,
    diagnostics_modal_index: usize,
    diagnostics_snapshot: Arc<Mutex<LspDiagnosticsSnapshot>>,
    diagnostics_watcher_shutdown: Arc<AtomicBool>,
    active_skills: Vec<TuiSkillItem>,
    active_provider_label: String,
    active_model_label: String,
    active_base_url: String,
    active_api_key_env: String,
    credential_ready: bool,
    git_branch: String,
    sparkline_history: Vec<u64>,
    kanban_snapshot: KanbanSnapshot,
    fleet_snapshot: FleetSnapshot,
    packages_cache: Vec<String>,
    distribution_cache: Vec<String>,
    governance_mode: pandora_types::GovernanceMode,
    mode_explicit: bool,
    active_persona: Option<String>,
    discovered_models: Vec<super::models::DiscoveredModel>,
    steer_modal_open: bool,
    steer_inflight: Option<SteerInflightState>,
    steer_guidance_input: Vec<char>,
    steer_guidance_active: bool,
    steer_pending_guidance: Vec<String>,
    steer_skipped_steps: Vec<String>,
    steer_timeline: Vec<String>,
    steer_status_message: Option<String>,
    steer_selected_action: usize,
    steer_control: Arc<SteerableRunControl>,
    last_area: Cell<Rect>,
    cached_cwd: PathBuf,
    cached_workspace_root: RefCell<Option<PathBuf>>,
    cached_workspace_entries: RefCell<Option<CachedWorkspaceEntries>>,
}

const MAX_STEER_TIMELINE: usize = 256;

fn push_timeline_entry(timeline: &mut VecDeque<String>, entry: String) {
    if timeline.len() >= MAX_STEER_TIMELINE {
        timeline.pop_front();
    }
    timeline.push_back(entry);
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SteerInflightState {
    pub turn: u32,
    pub max_turns: u32,
    pub tool_calls: u32,
    pub active_tool: Option<String>,
    pub tool_args: Option<String>,
    pub checkpoint_kind: AgentCheckpointKind,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub elapsed_ms: u128,
    pub timeline: Vec<String>,
}

#[allow(dead_code)]
#[derive(Debug)]
pub struct SteerableRunControl {
    pub paused: AtomicBool,
    pub cancelled: AtomicBool,
    pub skip_requested: AtomicBool,
    pub turn: AtomicU32,
    pub tool_calls: AtomicU32,
    pub input_tokens: AtomicU64,
    pub output_tokens: AtomicU64,
    pub active_tool: Arc<Mutex<Option<String>>>,
    pub active_tool_args: Arc<Mutex<Option<String>>>,
    pub guidance_queue: Arc<Mutex<Vec<String>>>,
    pub skipped_steps: Arc<Mutex<Vec<String>>>,
    pub timeline: Arc<Mutex<VecDeque<String>>>,
}

impl Default for SteerableRunControl {
    fn default() -> Self {
        Self {
            paused: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            skip_requested: AtomicBool::new(false),
            turn: AtomicU32::new(0),
            tool_calls: AtomicU32::new(0),
            input_tokens: AtomicU64::new(0),
            output_tokens: AtomicU64::new(0),
            active_tool: Arc::new(Mutex::new(None)),
            active_tool_args: Arc::new(Mutex::new(None)),
            guidance_queue: Arc::new(Mutex::new(Vec::new())),
            skipped_steps: Arc::new(Mutex::new(Vec::new())),
            timeline: Arc::new(Mutex::new(VecDeque::new())),
        }
    }
}

#[allow(dead_code)]
impl SteerableRunControl {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pause(&self) {
        self.paused.store(true, Ordering::SeqCst);
    }

    pub fn resume(&self) {
        self.paused.store(false, Ordering::SeqCst);
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.paused.store(true, Ordering::SeqCst);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn set_active_tool(&self, name: &str, args: Option<&str>) {
        if let Ok(mut tool) = self.active_tool.lock() {
            *tool = Some(name.to_owned());
        }
        if let Ok(mut tool_args) = self.active_tool_args.lock() {
            *tool_args = args.map(|a| a.to_owned());
        }
    }

    pub fn clear_active_tool(&self) {
        if let Ok(mut tool) = self.active_tool.lock() {
            *tool = None;
        }
        if let Ok(mut tool_args) = self.active_tool_args.lock() {
            *tool_args = None;
        }
    }

    pub fn inject_guidance(&self, guidance: &str) -> Result<String, &'static str> {
        let trimmed = guidance.trim();
        if trimmed.is_empty() {
            return Err("guidance instruction cannot be empty");
        }
        let prompt = format!("[OPERATOR GUIDANCE]: {trimmed}");
        if let Ok(mut q) = self.guidance_queue.lock() {
            q.push(prompt.clone());
        }
        if let Ok(mut tl) = self.timeline.lock() {
            push_timeline_entry(&mut tl, format!("Operator guidance injected: {trimmed}"));
        }
        Ok(prompt)
    }

    pub fn skip_step(&self) -> Result<serde_json::Value, &'static str> {
        let tool_name = {
            let guard = self.active_tool.lock().map_err(|_| "lock poisoned")?;
            guard
                .clone()
                .ok_or("no active in-flight tool call to skip")?
        };
        self.skip_requested.store(true, Ordering::SeqCst);
        self.clear_active_tool();
        if let Ok(mut steps) = self.skipped_steps.lock() {
            steps.push(tool_name.clone());
        }
        if let Ok(mut tl) = self.timeline.lock() {
            push_timeline_entry(&mut tl, format!("Skipped tool step '{tool_name}'"));
        }
        self.tool_calls.fetch_add(1, Ordering::SeqCst);
        Ok(json!({
            "tool_call_id": "call_steer_skipped",
            "status": "skipped",
            "output": "tool execution bypassed by operator steering request",
        }))
    }

    pub fn inflight_state(&self) -> SteerInflightState {
        let active_tool = self.active_tool.lock().ok().and_then(|g| g.clone());
        let tool_args = self.active_tool_args.lock().ok().and_then(|g| g.clone());
        let timeline = self
            .timeline
            .lock()
            .ok()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default();
        SteerInflightState {
            turn: self.turn.load(Ordering::SeqCst),
            max_turns: 50,
            tool_calls: self.tool_calls.load(Ordering::SeqCst),
            active_tool,
            tool_args,
            checkpoint_kind: AgentCheckpointKind::BeforeTurn,
            input_tokens: self.input_tokens.load(Ordering::SeqCst),
            output_tokens: self.output_tokens.load(Ordering::SeqCst),
            elapsed_ms: 0,
            timeline,
        }
    }
}

impl AgentRunControl for SteerableRunControl {
    fn checkpoint(&self, checkpoint: AgentCheckpoint<'_>) -> Result<(), AgentControlStop> {
        self.turn.store(checkpoint.turns(), Ordering::SeqCst);
        self.tool_calls
            .store(checkpoint.tool_calls(), Ordering::SeqCst);
        self.input_tokens
            .store(checkpoint.usage().prompt_tokens() as u64, Ordering::SeqCst);
        self.output_tokens.store(
            checkpoint.usage().completion_tokens() as u64,
            Ordering::SeqCst,
        );

        if let Ok(mut tl) = self.timeline.lock() {
            let desc = match checkpoint.kind() {
                AgentCheckpointKind::BeforeTurn => {
                    format!("Turn {}: Starting turn evaluation", checkpoint.turns())
                }
                AgentCheckpointKind::BeforeProvider => {
                    format!("Turn {}: Preparing model request", checkpoint.turns())
                }
                AgentCheckpointKind::AfterProvider => {
                    format!("Turn {}: Received model response", checkpoint.turns())
                }
                AgentCheckpointKind::BeforeEffectAuthorization => {
                    format!(
                        "Turn {}: Authorizing tool effect #{}",
                        checkpoint.turns(),
                        checkpoint.tool_calls()
                    )
                }
                AgentCheckpointKind::AfterEffect => {
                    format!(
                        "Turn {}: Tool effect #{} executed",
                        checkpoint.turns(),
                        checkpoint.tool_calls()
                    )
                }
            };
            push_timeline_entry(&mut tl, desc);
        }

        // Cooperative crossterm check when running in interactive terminal
        if !self.paused.load(Ordering::SeqCst)
            && !self.cancelled.load(Ordering::SeqCst)
            && crossterm::terminal::is_raw_mode_enabled().unwrap_or(false)
            && let Ok(true) = crossterm::event::poll(Duration::from_millis(0))
            && let Ok(Event::Key(key)) = crossterm::event::read()
            && (key.code == KeyCode::Esc
                || (key.modifiers.contains(KeyModifiers::CONTROL)
                    && key.code == KeyCode::Char('k')))
        {
            self.paused.store(true, Ordering::SeqCst);
        }

        if self.cancelled.load(Ordering::SeqCst) {
            return Err(AgentControlStop::Cancelled);
        }

        if self.paused.load(Ordering::SeqCst) && self.cancelled.load(Ordering::SeqCst) {
            return Err(AgentControlStop::Cancelled);
        }

        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TuiModelEntry {
    pub provider: String,
    pub model: String,
    pub description: String,
    pub is_preinstalled: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ComposerMode {
    Chat,
    SlashCommand,
    DirectGene,
}

impl ComposerMode {
    fn from_input(input: &[char]) -> Self {
        let mut iter = input.iter().copied().skip_while(|ch| ch.is_whitespace());
        match iter.next() {
            Some('/') => Self::SlashCommand,
            Some('!') => Self::DirectGene,
            _ => Self::Chat,
        }
    }

    fn badge(self) -> &'static str {
        match self {
            Self::Chat => " [Chat · / commands · ! direct gene · @ file] ",
            Self::SlashCommand => " [Slash Command Mode · ↑/↓ select · Tab complete · Enter run] ",
            Self::DirectGene => " [! Direct Gene Mode · zero-token governed local execution] ",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TuiActivity {
    Idle,
    Working,
    Waiting,
    Paused,
    Success,
    Failure,
}

impl TuiActivity {
    fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::Waiting => "waiting",
            Self::Paused => "paused",
            Self::Success => "success",
            Self::Failure => "failure",
        }
    }

    fn badge_label(self) -> &'static str {
        match self {
            Self::Idle => "● IDLE",
            Self::Working => "◉ WORKING",
            Self::Waiting => "⚠ WAITING APPROVAL",
            Self::Paused => "⏸ PAUSED (ESC / CTRL+K)",
            Self::Success => "✔ SUCCESS",
            Self::Failure => "✖ FAILURE",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TuiTheme {
    Auto,
    Dark,
    Light,
    Mono,
}

impl TuiTheme {
    fn parse(value: Option<&str>) -> Result<Self, CliError> {
        match value.unwrap_or("auto") {
            "auto" => Ok(Self::Auto),
            "dark" => Ok(Self::Dark),
            "light" => Ok(Self::Light),
            "mono" => Ok(Self::Mono),
            value => Err(CliError::usage(format!(
                "invalid tui theme '{value}'; expected auto, dark, light, or mono"
            ))),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Dark => "dark",
            Self::Light => "light",
            Self::Mono => "mono",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Auto => Self::Dark,
            Self::Dark => Self::Light,
            Self::Light => Self::Mono,
            Self::Mono => Self::Auto,
        }
    }

    fn title(self) -> Style {
        let style = match self {
            // 75% Purple brand hierarchy for primary typography and titles
            Self::Auto | Self::Dark => Style::default().fg(TuiColor::Rgb(168, 85, 247)),
            Self::Light => Style::default().fg(TuiColor::Rgb(124, 58, 237)),
            Self::Mono => Style::default(),
        };
        style.add_modifier(Modifier::BOLD)
    }

    fn muted(self) -> Style {
        match self {
            Self::Auto | Self::Dark => Style::default().fg(TuiColor::Rgb(148, 163, 184)),
            Self::Light => Style::default().fg(TuiColor::Rgb(100, 116, 139)),
            Self::Mono => Style::default().add_modifier(Modifier::DIM),
        }
    }

    fn prompt(self) -> Style {
        match self {
            Self::Auto | Self::Dark => Style::default().fg(TuiColor::Rgb(52, 211, 153)),
            Self::Light => Style::default().fg(TuiColor::Rgb(16, 185, 129)),
            Self::Mono => Style::default().add_modifier(Modifier::BOLD),
        }
    }

    fn accent(self) -> Style {
        match self {
            // 16% Pink / Rose accent for focal selections and active badges
            Self::Auto | Self::Dark => Style::default()
                .fg(TuiColor::Rgb(244, 63, 94))
                .add_modifier(Modifier::BOLD),
            Self::Light => Style::default()
                .fg(TuiColor::Rgb(225, 29, 72))
                .add_modifier(Modifier::BOLD),
            Self::Mono => Style::default().add_modifier(Modifier::UNDERLINED | Modifier::BOLD),
        }
    }

    fn border(self) -> Style {
        match self {
            // 75% Purple brand frame: deep violet borders for clean professional structure
            Self::Auto | Self::Dark => Style::default().fg(TuiColor::Rgb(124, 58, 237)),
            Self::Light => Style::default().fg(TuiColor::Rgb(147, 51, 234)),
            Self::Mono => Style::default(),
        }
    }

    fn warning(self) -> Style {
        match self {
            // 9% Gold accent for warnings, model tags, and security key alerts
            Self::Auto | Self::Dark => Style::default()
                .fg(TuiColor::Rgb(245, 158, 11))
                .add_modifier(Modifier::BOLD),
            Self::Light => Style::default()
                .fg(TuiColor::Rgb(217, 119, 6))
                .add_modifier(Modifier::BOLD),
            Self::Mono => Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD),
        }
    }

    fn error(self) -> Style {
        match self {
            Self::Auto | Self::Light => Style::default()
                .fg(TuiColor::Red)
                .add_modifier(Modifier::BOLD),
            Self::Dark => Style::default()
                .fg(TuiColor::LightRed)
                .add_modifier(Modifier::BOLD),
            Self::Mono => Style::default().add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
        }
    }

    fn activity_style(self, activity: TuiActivity) -> Style {
        match activity {
            TuiActivity::Idle => self.muted(),
            TuiActivity::Working => self.title(),
            TuiActivity::Waiting => self.warning(),
            TuiActivity::Paused => self.warning(),
            TuiActivity::Success => self.prompt(),
            TuiActivity::Failure => self.error(),
        }
    }
}

struct PendingTask {
    invocation: PendingInvocation,
    approval_id: String,
}

enum PendingInvocation {
    Agent(String),
    Slash(String),
}

impl PendingInvocation {
    fn summary(&self) -> &str {
        match self {
            Self::Agent(task) | Self::Slash(task) => task.as_str(),
        }
    }
}

impl App {
    fn new(args: ParsedArgs, theme: TuiTheme) -> Self {
        let mode_explicit = args.value("mode").is_some() || args.value("permission").is_some();
        let governance_mode = args
            .value("mode")
            .or_else(|| args.value("permission"))
            .and_then(pandora_types::GovernanceMode::parse)
            .unwrap_or(pandora_types::GovernanceMode::Supervised);
        let cached_cwd = args
            .value("workspace")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        let mut app = Self {
            session_id: args.value("session").map(str::to_owned),
            args,
            input: Vec::new(),
            cursor: 0,
            history: Vec::new(),
            history_index: None,
            draft_stash: Vec::new(),
            autocomplete_index: 0,
            messages: vec![
                "Enter a task to begin, or type /help for commands. Ctrl-C quits.".to_owned(),
            ],
            turns: 0,
            last_turn_ms: None,
            effort: ReasoningEffort::Medium,
            centered_layout: false,
            scroll_bookmark: None,
            todo_card_open: false,
            info_card_open: false,
            backdrop_mode: super::tui_backdrop::BackdropMode::Subtle,
            pending: None,
            theme,
            activity: TuiActivity::Idle,
            active_tab: TuiTab::Console,
            sidebar_visible: false,
            welcome_card: true,
            focus_mode: false,
            work_dock_open: false,
            scroll_offset: 0,
            palette_open: false,
            palette_query: Vec::new(),
            palette_index: 0,
            model_picker_open: false,
            model_picker_query: Vec::new(),
            model_picker_index: 0,
            key_modal_open: false,
            key_modal_env: "OPENROUTER_API_KEY".to_owned(),
            key_modal_input: Vec::new(),
            key_modal_provider_index: 0,
            skills_modal_open: false,
            skills_modal_query: Vec::new(),
            skills_modal_index: 0,
            diagnostics_modal_open: false,
            diagnostics_modal_index: 0,
            diagnostics_snapshot: Arc::new(Mutex::new(LspDiagnosticsSnapshot::default())),
            diagnostics_watcher_shutdown: Arc::new(AtomicBool::new(false)),
            active_skills: default_skills(),
            active_provider_label: "unconfigured".to_owned(),
            active_model_label: "unconfigured".to_owned(),
            active_base_url: "none".to_owned(),
            active_api_key_env: "OPENROUTER_API_KEY".to_owned(),
            credential_ready: false,
            git_branch: "main".to_owned(),
            sparkline_history: vec![1, 2, 1, 3, 2, 4, 2, 1],
            kanban_snapshot: KanbanSnapshot {
                board_id: "default".to_owned(),
                todo: Vec::new(),
                in_progress: Vec::new(),
                blocked: Vec::new(),
                done: Vec::new(),
            },
            fleet_snapshot: FleetSnapshot {
                status: "idle".to_owned(),
                ready_nodes: 0,
                running_supervisors: 0,
                stale_supervisors: 0,
                jobs_queued: 0,
                jobs_running: 0,
                orchestrations_queued: 0,
                orchestrations_running: 0,
                active_leases: 0,
                run_count: 0,
                tokens_consumed: 0,
                tokens_ceiling: 0,
                cost_display: "0".to_owned(),
            },
            packages_cache: Vec::new(),
            distribution_cache: Vec::new(),
            governance_mode,
            mode_explicit,
            active_persona: None,
            discovered_models: Vec::new(),
            steer_modal_open: false,
            steer_inflight: None,
            steer_guidance_input: Vec::new(),
            steer_guidance_active: false,
            steer_pending_guidance: Vec::new(),
            steer_skipped_steps: Vec::new(),
            steer_timeline: Vec::new(),
            steer_status_message: None,
            steer_selected_action: 0,
            steer_control: Arc::new(SteerableRunControl::new()),
            last_area: Cell::new(Rect::default()),
            cached_cwd,
            cached_workspace_root: RefCell::new(None),
            cached_workspace_entries: RefCell::new(None),
        };

        // Spawn background LSP diagnostics watcher thread with 300ms debounce
        {
            let snapshot_clone = Arc::clone(&app.diagnostics_snapshot);
            let shutdown_clone = Arc::clone(&app.diagnostics_watcher_shutdown);
            let workspace_root = app.cached_cwd.clone();

            let _ = std::thread::Builder::new()
                .name("pandora-lsp-watcher".to_string())
                .spawn(move || {
                    let engine = LspEngine::new(&workspace_root);
                    while !shutdown_clone.load(Ordering::Relaxed) {
                        for _ in 0..6 {
                            if shutdown_clone.load(Ordering::Relaxed) {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        if shutdown_clone.load(Ordering::Relaxed) {
                            break;
                        }
                        if let Ok(res) = engine.diagnostics(None, None, None) {
                            let mut errors = 0;
                            let mut warnings = 0;
                            let mut infos = 0;
                            for d in &res.diagnostics {
                                match d.severity {
                                    LspDiagnosticSeverity::Error => errors += 1,
                                    LspDiagnosticSeverity::Warning => warnings += 1,
                                    _ => infos += 1,
                                }
                            }
                            if let Ok(mut snap) = snapshot_clone.lock() {
                                let changed = snap.total_errors != errors
                                    || snap.total_warnings != warnings
                                    || snap.total_infos != infos
                                    || snap.items != res.diagnostics;
                                if changed {
                                    let now_ms = std::time::SystemTime::now()
                                        .duration_since(std::time::UNIX_EPOCH)
                                        .map(|d| d.as_millis())
                                        .unwrap_or(0);
                                    snap.total_errors = errors;
                                    snap.total_warnings = warnings;
                                    snap.total_infos = infos;
                                    snap.items = res.diagnostics;
                                    snap.last_updated_ms = now_ms;
                                }
                            }
                        }
                    }
                    engine.shutdown_all();
                });
        }

        app.refresh_provider_telemetry();
        app
    }

    fn shutdown(&mut self) {
        self.diagnostics_watcher_shutdown
            .store(true, Ordering::Relaxed);
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl App {
    fn refresh_provider_telemetry(&mut self) {
        if let Ok(config) = super::load_config(&self.args) {
            let base_url = config.provider_url().unwrap_or("none").to_owned();
            let preset_label = super::setup::PRESETS
                .iter()
                .find(|p| p.base_url.eq_ignore_ascii_case(&base_url))
                .map(|p| p.name);
            let active_profile_name = config
                .active_provider()
                .filter(|name| *name != pandora_runtime::config::DEFAULT_PROVIDER_NAME);
            let provider_name = self
                .args
                .value("provider")
                .or(active_profile_name)
                .or(preset_label)
                .or_else(|| config.active_provider())
                .unwrap_or("unconfigured")
                .to_owned();
            let model_name = self
                .args
                .value("model")
                .or_else(|| config.provider_model())
                .unwrap_or("unconfigured")
                .to_owned();
            let api_key_env = config
                .provider_api_key_env()
                .unwrap_or("OPENROUTER_API_KEY")
                .to_owned();
            let ready = if base_url == "none" {
                false
            } else {
                super::provider::provider_credential_available(&config, &api_key_env)
                    .unwrap_or(false)
            };
            self.active_provider_label = provider_name;
            self.active_model_label = model_name;
            self.active_base_url = base_url;
            self.active_api_key_env = api_key_env;
            self.credential_ready = ready;
            self.git_branch = detect_git_branch(config.workspace_dir());
            let _ = super::tui_backdrop::ensure_backdrop_asset(config.data_dir());
        }
    }

    fn toggle_stash(&mut self) {
        let current = self.input.iter().collect::<String>();
        if !current.trim().is_empty() {
            self.draft_stash.push(current);
            self.input.clear();
            self.cursor = 0;
            self.autocomplete_index = 0;
            self.push_message(format!(
                "stash> parked draft #{} (press Ctrl+S on empty prompt or /stash to restore)",
                self.draft_stash.len()
            ));
        } else if let Some(restored) = self.draft_stash.pop() {
            self.input = restored.chars().collect();
            self.cursor = self.input.len();
            self.autocomplete_index = 0;
            self.push_message(format!(
                "stash> restored draft ({} remaining in stash)",
                self.draft_stash.len()
            ));
        } else {
            self.push_message("stash> no parked drafts (type a prompt and press Ctrl+S to stash)");
        }
    }

    fn cycle_model(&mut self, forward: bool) {
        let catalog = super::setup::MODEL_CATALOG;
        if catalog.is_empty() {
            return;
        }
        let current_idx = catalog
            .iter()
            .position(|entry| {
                entry
                    .provider
                    .eq_ignore_ascii_case(&self.active_provider_label)
                    && entry.model.eq_ignore_ascii_case(&self.active_model_label)
            })
            .unwrap_or(0);
        let next_idx = if forward {
            (current_idx + 1) % catalog.len()
        } else {
            (current_idx + catalog.len() - 1) % catalog.len()
        };
        let target = &catalog[next_idx];
        let spec = format!("{}:{}", target.provider, target.model);
        self.switch_model(&spec);
    }

    fn toggle_scroll_bookmark(&mut self) {
        if let Some(saved) = self.scroll_bookmark.take() {
            let current = self.scroll_offset;
            self.scroll_offset = saved;
            self.push_message(format!(
                "bookmark> jumped to scroll offset +{saved} (was +{current})"
            ));
        } else {
            self.scroll_bookmark = Some(self.scroll_offset);
            self.push_message(format!(
                "bookmark> saved scroll bookmark at +{} (press Ctrl+G again to jump back)",
                self.scroll_offset
            ));
        }
    }

    fn run(&mut self, terminal: &mut TuiTerminal) -> Result<(), CliError> {
        let mut dirty = true;
        let mut last_diag = (0usize, 0usize, 0usize, 0u128);
        loop {
            let current_diag = self
                .diagnostics_snapshot
                .lock()
                .map(|s| {
                    (
                        s.total_errors,
                        s.total_warnings,
                        s.total_infos,
                        s.last_updated_ms,
                    )
                })
                .unwrap_or(last_diag);
            if current_diag != last_diag {
                last_diag = current_diag;
                dirty = true;
            }
            if dirty {
                terminal
                    .draw(|frame| self.render(frame))
                    .map_err(terminal_error)?;
                dirty = false;
            }
            if !event::poll(POLL_INTERVAL).map_err(terminal_error)? {
                continue;
            }
            let event = event::read().map_err(terminal_error)?;
            match event {
                Event::Key(key) => {
                    dirty = true;
                    if self.handle_key(key) {
                        break;
                    }
                }
                Event::Mouse(mouse) => {
                    dirty = true;
                    self.handle_mouse(mouse);
                }
                Event::Resize(_, _) => {
                    dirty = true;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn handle_mouse(&mut self, mouse: MouseEvent) {
        match mouse.kind {
            MouseEventKind::ScrollUp => {
                if self.diagnostics_modal_open {
                    self.diagnostics_modal_index = self.diagnostics_modal_index.saturating_sub(1);
                } else if self.palette_open {
                    self.palette_index = self.palette_index.saturating_sub(1);
                } else if self.model_picker_open {
                    self.model_picker_index = self.model_picker_index.saturating_sub(1);
                } else {
                    self.scroll_offset = self.scroll_offset.saturating_add(3);
                }
            }
            MouseEventKind::ScrollDown => {
                if self.diagnostics_modal_open {
                    let len = self
                        .diagnostics_snapshot
                        .lock()
                        .map(|s| s.items.len())
                        .unwrap_or(0);
                    if len > 0 {
                        self.diagnostics_modal_index =
                            min(self.diagnostics_modal_index.saturating_add(1), len - 1);
                    }
                } else if self.palette_open {
                    let len = self.filtered_palette_entries().len();
                    if len > 0 {
                        self.palette_index = min(self.palette_index.saturating_add(1), len - 1);
                    }
                } else if self.model_picker_open {
                    let len = self.filtered_model_catalog().len();
                    if len > 0 {
                        self.model_picker_index =
                            min(self.model_picker_index.saturating_add(1), len - 1);
                    }
                } else {
                    self.scroll_offset = self.scroll_offset.saturating_sub(3);
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                self.handle_mouse_click(mouse.column, mouse.row, MouseButton::Left);
            }
            MouseEventKind::Down(MouseButton::Right) => {
                self.handle_mouse_click(mouse.column, mouse.row, MouseButton::Right);
            }
            MouseEventKind::Down(MouseButton::Middle) => {
                self.handle_mouse_click(mouse.column, mouse.row, MouseButton::Middle);
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                self.handle_mouse_drag(mouse.column, mouse.row);
            }
            _ => {}
        }
    }

    fn handle_mouse_click(&mut self, col: u16, row: u16, button: MouseButton) {
        let area = self.last_area.get();
        if area.width == 0 || area.height == 0 {
            return;
        }

        if self.diagnostics_modal_open {
            let modal_area = centered_rect(80, 75, area);
            if button == MouseButton::Right
                || col < modal_area.x
                || col >= modal_area.x + modal_area.width
                || row < modal_area.y
                || row >= modal_area.y + modal_area.height
            {
                self.diagnostics_modal_open = false;
                return;
            }
            return;
        }

        if self.steer_modal_open {
            let modal_area = centered_rect(80, 75, area);
            if button == MouseButton::Right
                || col < modal_area.x
                || col >= modal_area.x + modal_area.width
                || row < modal_area.y
                || row >= modal_area.y + modal_area.height
            {
                self.resume_execution();
                return;
            }
            let inner_y = modal_area.y + 1;
            let action_y = inner_y + 5;
            if row >= action_y && row < action_y + 3 {
                let rel_x = col.saturating_sub(modal_area.x + 2);
                if rel_x < 22 {
                    self.resume_execution();
                } else if rel_x < 46 {
                    self.start_guidance_input();
                } else if rel_x < 64 {
                    let _ = self.skip_current_step();
                } else {
                    let _ = self.rollback_and_abort();
                }
                return;
            }
            let guidance_y = inner_y + 8;
            if row >= guidance_y && row < guidance_y + 3 {
                self.start_guidance_input();
                return;
            }
            return;
        }

        if self.palette_open {
            let modal_area = centered_rect(72, 65, area);
            if button == MouseButton::Right
                || col < modal_area.x
                || col >= modal_area.x + modal_area.width
                || row < modal_area.y
                || row >= modal_area.y + modal_area.height
            {
                self.palette_open = false;
                return;
            }
            let inner_y = modal_area.y + 1;
            let list_y = inner_y + 2;
            if row >= list_y {
                let offset = (row - list_y) as usize;
                let max_items = usize::from(modal_area.height.saturating_sub(4).max(1));
                let start = self
                    .palette_index
                    .saturating_sub(max_items.saturating_sub(1));
                let clicked = start + offset;
                let entries = self.filtered_palette_entries();
                if clicked < entries.len() {
                    let cmd = entries[clicked].command.to_owned();
                    self.palette_open = false;
                    self.input = cmd.chars().collect();
                    self.submit();
                }
            }
            return;
        }

        if self.model_picker_open {
            let modal_area = centered_rect(80, 72, area);
            if button == MouseButton::Right
                || col < modal_area.x
                || col >= modal_area.x + modal_area.width
                || row < modal_area.y
                || row >= modal_area.y + modal_area.height
            {
                self.model_picker_open = false;
                return;
            }
            let inner_y = modal_area.y + 1;
            let list_y = inner_y + 3;
            if row >= list_y {
                let offset = (row - list_y) as usize;
                let max_items = usize::from(modal_area.height.saturating_sub(5).max(1));
                let start = self
                    .model_picker_index
                    .saturating_sub(max_items.saturating_sub(1));
                let clicked = start + offset;
                let entries = self.filtered_model_catalog();
                if clicked < entries.len() {
                    let selected = &entries[clicked];
                    let spec = format!("{}:{}", selected.provider, selected.model);
                    self.model_picker_open = false;
                    self.switch_model(&spec);
                }
            }
            return;
        }

        if self.key_modal_open {
            let modal_area = centered_rect(70, 30, area);
            if button == MouseButton::Right
                || col < modal_area.x
                || col >= modal_area.x + modal_area.width
                || row < modal_area.y
                || row >= modal_area.y + modal_area.height
            {
                self.key_modal_open = false;
                self.key_modal_input.clear();
            }
            return;
        }

        let wide_mode =
            area.width >= WIDE_LAYOUT_MIN_WIDTH && area.height >= WIDE_LAYOUT_MIN_HEIGHT;
        let sections = if wide_mode {
            Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Min(8),
                    Constraint::Length(1),
                    Constraint::Length(3),
                ])
                .split(area)
        } else {
            Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(2),
                    Constraint::Min(3),
                    Constraint::Length(1),
                    Constraint::Length(3),
                ])
                .split(area)
        };

        if button == MouseButton::Middle {
            self.toggle_scroll_bookmark();
            return;
        }

        if button == MouseButton::Right && row < sections[3].y {
            self.open_palette();
            return;
        }

        // Top bar
        if row < sections[0].y + sections[0].height {
            if wide_mode {
                let top_inner_y = sections[0].y;
                if row == top_inner_y {
                    if col < 18 {
                        self.welcome_card = !self.welcome_card;
                    } else if col >= sections[0].width.saturating_sub(25) {
                        self.open_model_picker();
                    }
                } else if row == top_inner_y + 1 {
                    if col < 16 {
                        self.active_tab = TuiTab::Console;
                    } else if col < 39 {
                        self.active_tab = TuiTab::Kanban;
                        self.refresh_kanban_silent();
                        self.refresh_fleet_silent();
                    } else if col < 62 {
                        self.active_tab = TuiTab::Memory;
                    } else {
                        self.active_tab = TuiTab::Governance;
                    }
                }
            } else if col >= sections[0].width.saturating_sub(20) {
                self.open_model_picker();
            } else {
                self.open_palette();
            }
            return;
        }

        // Status bar
        if row >= sections[2].y && row < sections[2].y + sections[2].height {
            if button == MouseButton::Right {
                if self.pending.is_some() {
                    self.resolve_pending(false);
                } else {
                    self.open_model_picker();
                }
            } else if self.pending.is_some() {
                self.resolve_pending(true);
            } else if self.scroll_offset > 0 {
                self.scroll_offset = 0;
            } else if !self.draft_stash.is_empty() {
                self.toggle_stash();
            } else {
                self.open_palette();
            }
            return;
        }

        // Input box
        if row >= sections[3].y {
            if button == MouseButton::Right {
                if !self.input.is_empty() {
                    self.input.clear();
                    self.cursor = 0;
                } else if !self.draft_stash.is_empty() {
                    self.toggle_stash();
                }
                return;
            }
            let available = usize::from(sections[3].width).saturating_sub(2).max(1);
            let start = self.cursor.saturating_sub(available);
            let click_col = usize::from(col.saturating_sub(sections[3].x.saturating_add(2)));
            self.cursor = min(self.input.len(), start + click_col);
            return;
        }

        // Workspace / transcript (sections[1])
        if row >= sections[1].y && row < sections[1].y + sections[1].height {
            if col >= sections[1].x + sections[1].width.saturating_sub(2) {
                let mid = sections[1].y + sections[1].height / 2;
                if row < mid {
                    self.scroll_offset = self.scroll_offset.saturating_add(5);
                } else {
                    self.scroll_offset = self.scroll_offset.saturating_sub(5);
                }
                return;
            }

            if self.welcome_card && self.active_tab == TuiTab::Console {
                let rel_y = row.saturating_sub(sections[1].y);
                if rel_y == 3 {
                    self.open_model_picker();
                    return;
                }
                if rel_y == 7 {
                    let rel_x = col.saturating_sub(sections[1].x);
                    if (14..21).contains(&rel_x) {
                        self.input = "/help".chars().collect();
                        self.submit();
                    } else if (21..30).contains(&rel_x) {
                        self.open_model_picker();
                    } else if (30..39).contains(&rel_x) {
                        self.input = "/tools".chars().collect();
                        self.submit();
                    } else if (39..50).contains(&rel_x) {
                        self.input = "/update".chars().collect();
                        self.submit();
                    }
                }
            }
        }
    }

    fn handle_mouse_drag(&mut self, col: u16, row: u16) {
        let area = self.last_area.get();
        if area.width == 0 || area.height == 0 {
            return;
        }
        let sections = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),
                Constraint::Min(8),
                Constraint::Length(1),
                Constraint::Length(3),
            ])
            .split(area);

        if row >= sections[3].y {
            let available = usize::from(sections[3].width).saturating_sub(2).max(1);
            let start = self.cursor.saturating_sub(available);
            let click_col = usize::from(col.saturating_sub(sections[3].x.saturating_add(2)));
            self.cursor = min(self.input.len(), start + click_col);
        } else if col >= area.width.saturating_sub(2)
            && row >= sections[1].y
            && row < sections[1].y + sections[1].height
        {
            let mid = sections[1].y + sections[1].height / 2;
            if row < mid {
                self.scroll_offset = self.scroll_offset.saturating_add(1);
            } else {
                self.scroll_offset = self.scroll_offset.saturating_sub(1);
            }
        }
    }

    fn handle_key(&mut self, key: KeyEvent) -> bool {
        if key.kind != KeyEventKind::Press {
            return false;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && (key.code == KeyCode::Char('c')
                || (key.code == KeyCode::Char('d') && self.input.is_empty())
                || key.code == KeyCode::Char('q'))
        {
            return true;
        }

        if self.steer_modal_open {
            return self.handle_steer_modal_key(key);
        }
        if self.palette_open {
            return self.handle_palette_key(key);
        }
        if self.model_picker_open {
            return self.handle_model_picker_key(key);
        }
        if self.key_modal_open {
            return self.handle_key_modal_key(key);
        }
        if self.skills_modal_open {
            return self.handle_skills_modal_key(key);
        }
        if self.diagnostics_modal_open {
            return self.handle_diagnostics_modal_key(key);
        }

        if self.activity == TuiActivity::Working
            && (key.code == KeyCode::Esc
                || (key.modifiers.contains(KeyModifiers::CONTROL)
                    && key.code == KeyCode::Char('k')))
        {
            self.pause_execution();
            return false;
        }

        if self.activity == TuiActivity::Paused
            && (key.code == KeyCode::Esc
                || (key.modifiers.contains(KeyModifiers::CONTROL)
                    && key.code == KeyCode::Char('k')))
        {
            self.open_steer_modal();
            return false;
        }

        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('p') | KeyCode::Char('r') => {
                    self.open_palette();
                    return false;
                }
                KeyCode::Char('m') | KeyCode::Char('o') => {
                    self.open_model_picker();
                    return false;
                }
                KeyCode::Char('k') if self.input.is_empty() => {
                    self.open_key_modal(None);
                    return false;
                }
                KeyCode::Char('s') => {
                    if !self.input.is_empty() || !self.draft_stash.is_empty() {
                        self.toggle_stash();
                    } else {
                        self.open_skills_modal();
                    }
                    return false;
                }
                KeyCode::Char('g') => {
                    self.toggle_scroll_bookmark();
                    return false;
                }
                KeyCode::Char('f') => {
                    self.focus_mode = !self.focus_mode;
                    return false;
                }
                KeyCode::Tab => {
                    let forward = !key.modifiers.contains(KeyModifiers::SHIFT);
                    self.cycle_model(forward);
                    return false;
                }
                KeyCode::BackTab => {
                    self.cycle_model(false);
                    return false;
                }
                KeyCode::Char('t') => {
                    self.work_dock_open = !self.work_dock_open;
                    if self.work_dock_open {
                        self.refresh_kanban_silent();
                        self.refresh_fleet_silent();
                    }
                    return false;
                }
                KeyCode::Char('b') => {
                    self.sidebar_visible = !self.sidebar_visible;
                    return false;
                }
                KeyCode::Char('y') => {
                    self.resolve_pending(true);
                    return false;
                }
                KeyCode::Char('n') => {
                    self.resolve_pending(false);
                    return false;
                }
                KeyCode::Char('l') => {
                    self.messages.clear();
                    self.scroll_offset = 0;
                    return false;
                }
                KeyCode::Char('a') => {
                    self.cursor = 0;
                    return false;
                }
                KeyCode::Char('e') => {
                    self.cursor = self.input.len();
                    return false;
                }
                KeyCode::Char('u') => {
                    if self.cursor > 0 {
                        self.input.drain(..self.cursor);
                        self.cursor = 0;
                    }
                    return false;
                }
                KeyCode::Char('k') => {
                    if self.cursor < self.input.len() {
                        self.input.truncate(self.cursor);
                    }
                    return false;
                }
                KeyCode::Char('w') => {
                    self.delete_previous_word();
                    return false;
                }
                KeyCode::Char('h') => {
                    if self.cursor > 0 {
                        self.cursor -= 1;
                        self.input.remove(self.cursor);
                        self.autocomplete_index = 0;
                    }
                    return false;
                }
                KeyCode::Char('d') => {
                    if self.cursor < self.input.len() {
                        self.input.remove(self.cursor);
                        self.autocomplete_index = 0;
                    }
                    return false;
                }
                KeyCode::Char('j') => {
                    return self.submit();
                }
                KeyCode::Left => {
                    self.word_backward();
                    return false;
                }
                KeyCode::Right => {
                    self.word_forward();
                    return false;
                }
                KeyCode::Home => {
                    self.scroll_offset = usize::MAX / 2;
                    return false;
                }
                KeyCode::End => {
                    self.scroll_offset = 0;
                    return false;
                }
                KeyCode::Up => {
                    self.scroll_offset = self.scroll_offset.saturating_add(1);
                    return false;
                }
                KeyCode::Down => {
                    self.scroll_offset = self.scroll_offset.saturating_sub(1);
                    return false;
                }
                _ => {}
            }
        }

        if key.modifiers.contains(KeyModifiers::SHIFT) {
            match key.code {
                KeyCode::Up => {
                    self.scroll_offset = self.scroll_offset.saturating_add(2);
                    return false;
                }
                KeyCode::Down => {
                    self.scroll_offset = self.scroll_offset.saturating_sub(2);
                    return false;
                }
                KeyCode::PageUp => {
                    self.scroll_offset = self.scroll_offset.saturating_add(8);
                    return false;
                }
                KeyCode::PageDown => {
                    self.scroll_offset = self.scroll_offset.saturating_sub(8);
                    return false;
                }
                KeyCode::Home => {
                    self.scroll_offset = usize::MAX / 2;
                    return false;
                }
                KeyCode::End => {
                    self.scroll_offset = 0;
                    return false;
                }
                _ => {}
            }
        }

        if key.modifiers.contains(KeyModifiers::ALT) {
            match key.code {
                KeyCode::Char('1') => {
                    self.active_tab = TuiTab::Console;
                    return false;
                }
                KeyCode::Char('2') => {
                    self.active_tab = TuiTab::Kanban;
                    self.refresh_kanban_silent();
                    self.refresh_fleet_silent();
                    return false;
                }
                KeyCode::Char('3') => {
                    self.active_tab = TuiTab::Memory;
                    return false;
                }
                KeyCode::Char('4') => {
                    self.active_tab = TuiTab::Governance;
                    return false;
                }
                KeyCode::Char('k') => {
                    self.open_key_modal(None);
                    return false;
                }
                KeyCode::Char('s') => {
                    self.open_skills_modal();
                    return false;
                }
                KeyCode::Char('f') => {
                    self.word_forward();
                    return false;
                }
                KeyCode::Char('d') => {
                    if !self.input.is_empty() {
                        self.delete_next_word();
                    } else {
                        self.scroll_offset = self.scroll_offset.saturating_sub(8);
                    }
                    return false;
                }
                KeyCode::Backspace => {
                    self.delete_previous_word();
                    return false;
                }
                KeyCode::Right => {
                    self.effort = self.effort.next();
                    self.push_message(format!(
                        "effort> {} (Alt+Left/Right or /effort <low|medium|high|max>)",
                        self.effort.name()
                    ));
                    return false;
                }
                KeyCode::Left => {
                    self.effort = self.effort.previous();
                    self.push_message(format!(
                        "effort> {} (Alt+Left/Right or /effort <low|medium|high|max>)",
                        self.effort.name()
                    ));
                    return false;
                }
                KeyCode::Char('m') => {
                    self.sidebar_visible = !self.sidebar_visible;
                    return false;
                }
                KeyCode::Char('c') => {
                    self.centered_layout = !self.centered_layout;
                    self.push_message(format!("layout> centered = {}", self.centered_layout));
                    return false;
                }
                KeyCode::Char('u') => {
                    self.scroll_offset = self.scroll_offset.saturating_add(8);
                    return false;
                }
                KeyCode::Char('h') => {
                    self.active_tab = self.active_tab.previous();
                    if self.active_tab == TuiTab::Kanban {
                        self.refresh_kanban_silent();
                        self.refresh_fleet_silent();
                    }
                    return false;
                }
                KeyCode::Char('l') => {
                    self.active_tab = self.active_tab.next();
                    if self.active_tab == TuiTab::Kanban {
                        self.refresh_kanban_silent();
                        self.refresh_fleet_silent();
                    }
                    return false;
                }
                KeyCode::Char('x') => {
                    self.todo_card_open = !self.todo_card_open;
                    if self.todo_card_open {
                        self.refresh_kanban_silent();
                    }
                    return false;
                }
                KeyCode::Char('i') => {
                    self.info_card_open = !self.info_card_open;
                    if self.info_card_open {
                        self.refresh_fleet_silent();
                    }
                    return false;
                }
                KeyCode::Char('b') => {
                    self.backdrop_mode = self.backdrop_mode.next();
                    self.push_message(format!(
                        "backdrop> {} (use Alt+B or /backdrop <subtle|vivid|off>)",
                        self.backdrop_mode.name()
                    ));
                    return false;
                }
                KeyCode::Home => {
                    self.scroll_offset = usize::MAX / 2;
                    return false;
                }
                KeyCode::End => {
                    self.scroll_offset = 0;
                    return false;
                }
                _ => {}
            }
        }

        match key.code {
            KeyCode::Esc => {
                if !self.input.is_empty() {
                    self.input.clear();
                    self.cursor = 0;
                }
                false
            }
            KeyCode::F(1) => {
                self.open_palette();
                false
            }
            KeyCode::F(2) => {
                self.open_model_picker();
                false
            }
            KeyCode::F(3) => {
                self.theme = self.theme.next();
                self.push_message(format!("theme> {}", self.theme.name()));
                false
            }
            KeyCode::F(4) => {
                self.sidebar_visible = !self.sidebar_visible;
                false
            }
            KeyCode::F(5) => {
                self.refresh_provider_telemetry();
                self.refresh_kanban_silent();
                self.refresh_fleet_silent();
                self.scroll_offset = 0;
                false
            }
            KeyCode::F(6) => {
                self.effort = self.effort.next();
                let effort_desc = match self.effort {
                    ReasoningEffort::Low => "System 1 Reflex (Direct / Fast)",
                    ReasoningEffort::Medium => "Balanced Reasoning",
                    ReasoningEffort::High => "Deep Reasoning (CoT)",
                    ReasoningEffort::Max => "System 2 LATS MCTS (Tree Search)",
                };
                self.push_message(format!("effort> {} — {}", self.effort.name(), effort_desc));
                false
            }
            KeyCode::F(7) => {
                self.centered_layout = !self.centered_layout;
                self.push_message(format!("layout> centered = {}", self.centered_layout));
                false
            }
            KeyCode::F(8) => {
                self.work_dock_open = !self.work_dock_open;
                if self.work_dock_open {
                    self.refresh_kanban_silent();
                    self.refresh_fleet_silent();
                }
                false
            }
            KeyCode::F(9) => {
                self.todo_card_open = !self.todo_card_open;
                if self.todo_card_open {
                    self.refresh_kanban_silent();
                }
                false
            }
            KeyCode::F(10) => {
                self.info_card_open = !self.info_card_open;
                if self.info_card_open {
                    self.refresh_fleet_silent();
                }
                false
            }
            KeyCode::F(11) => {
                self.focus_mode = !self.focus_mode;
                false
            }
            KeyCode::F(12) => {
                self.backdrop_mode = self.backdrop_mode.next();
                self.push_message(format!("backdrop> {}", self.backdrop_mode.name()));
                false
            }
            KeyCode::Tab => {
                if !self.input.is_empty() && self.apply_autocomplete() {
                    return false;
                }
                self.active_tab = self.active_tab.next();
                if self.active_tab == TuiTab::Kanban {
                    self.refresh_kanban_silent();
                    self.refresh_fleet_silent();
                }
                false
            }
            KeyCode::BackTab => {
                self.active_tab = self.active_tab.previous();
                if self.active_tab == TuiTab::Kanban {
                    self.refresh_kanban_silent();
                    self.refresh_fleet_silent();
                }
                false
            }
            KeyCode::PageUp => {
                self.scroll_offset = self.scroll_offset.saturating_add(8);
                false
            }
            KeyCode::PageDown => {
                self.scroll_offset = self.scroll_offset.saturating_sub(8);
                false
            }
            KeyCode::Enter => self.submit(),
            KeyCode::Backspace => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    self.input.remove(self.cursor);
                    self.autocomplete_index = 0;
                }
                false
            }
            KeyCode::Delete => {
                if self.cursor < self.input.len() {
                    self.input.remove(self.cursor);
                    self.autocomplete_index = 0;
                }
                false
            }
            KeyCode::Left => {
                self.cursor = self.cursor.saturating_sub(1);
                false
            }
            KeyCode::Right => {
                self.cursor = min(self.cursor.saturating_add(1), self.input.len());
                false
            }
            KeyCode::Home => {
                self.cursor = 0;
                false
            }
            KeyCode::End => {
                self.cursor = self.input.len();
                false
            }
            KeyCode::Up => {
                let suggestions = self.active_autocomplete_suggestions();
                if !suggestions.is_empty() {
                    self.autocomplete_index = self.autocomplete_index.saturating_sub(1);
                } else {
                    self.previous_history();
                }
                false
            }
            KeyCode::Down => {
                let suggestions = self.active_autocomplete_suggestions();
                if !suggestions.is_empty() {
                    self.autocomplete_index = min(
                        self.autocomplete_index.saturating_add(1),
                        suggestions.len() - 1,
                    );
                } else {
                    self.next_history();
                }
                false
            }
            KeyCode::Char(character)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.input.insert(self.cursor, character);
                self.cursor += 1;
                self.autocomplete_index = 0;
                false
            }
            _ => false,
        }
    }

    fn open_palette(&mut self) {
        self.palette_open = true;
        self.model_picker_open = false;
        self.key_modal_open = false;
        self.palette_query.clear();
        self.palette_index = 0;
    }

    fn refresh_discovered_models(&mut self) {
        if let Ok(config) = super::load_config(&self.args) {
            let workspace = config.workspace_dir();
            self.discovered_models = super::models::inspect_all_models(workspace);
        }
    }

    fn open_model_picker(&mut self) {
        self.refresh_provider_telemetry();
        self.refresh_discovered_models();
        self.model_picker_open = true;
        self.palette_open = false;
        self.key_modal_open = false;
        self.model_picker_query.clear();
        self.model_picker_index = 0;
    }

    fn open_key_modal(&mut self, env_override: Option<&str>) {
        self.refresh_provider_telemetry();
        self.key_modal_open = true;
        self.palette_open = false;
        self.model_picker_open = false;
        self.skills_modal_open = false;
        if let Some(target) = env_override.filter(|val| !val.trim().is_empty()) {
            if let Some(pos) = KEY_PROVIDER_PRESETS
                .iter()
                .position(|p| p.env_var == target)
            {
                self.key_modal_provider_index = pos;
            }
            self.key_modal_env = target.trim().to_owned();
        } else {
            if let Some(pos) = KEY_PROVIDER_PRESETS
                .iter()
                .position(|p| p.env_var == self.active_api_key_env)
            {
                self.key_modal_provider_index = pos;
            }
            if let Some(preset) = KEY_PROVIDER_PRESETS.get(self.key_modal_provider_index) {
                self.key_modal_env = preset.env_var.to_owned();
            } else {
                self.key_modal_env = self.active_api_key_env.clone();
            }
        }
        self.key_modal_input.clear();
    }

    fn open_skills_modal(&mut self) {
        self.skills_modal_open = true;
        self.palette_open = false;
        self.model_picker_open = false;
        self.key_modal_open = false;
        self.skills_modal_query.clear();
        self.skills_modal_index = 0;
    }

    fn filtered_skills(&self) -> Vec<(usize, &TuiSkillItem)> {
        let query = self
            .skills_modal_query
            .iter()
            .collect::<String>()
            .trim()
            .to_ascii_lowercase();
        self.active_skills
            .iter()
            .enumerate()
            .filter(|(_, skill)| {
                if query.is_empty() {
                    true
                } else {
                    skill.name.to_ascii_lowercase().contains(&query)
                        || skill.category.to_ascii_lowercase().contains(&query)
                        || skill.description.to_ascii_lowercase().contains(&query)
                        || skill.id.to_ascii_lowercase().contains(&query)
                }
            })
            .collect()
    }

    fn handle_skills_modal_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Esc | KeyCode::F(4) => {
                self.skills_modal_open = false;
                false
            }
            KeyCode::Char('s') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.skills_modal_open = false;
                false
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.skills_modal_query.clear();
                self.skills_modal_index = 0;
                false
            }
            KeyCode::Up | KeyCode::BackTab => {
                self.skills_modal_index = self.skills_modal_index.saturating_sub(1);
                false
            }
            KeyCode::Down | KeyCode::Tab => {
                let len = self.filtered_skills().len();
                if len > 0 {
                    self.skills_modal_index =
                        min(self.skills_modal_index.saturating_add(1), len - 1);
                }
                false
            }
            KeyCode::Char(' ') => {
                let target_idx = self
                    .filtered_skills()
                    .get(self.skills_modal_index)
                    .map(|&(idx, _)| idx);
                if let Some(item) = target_idx.and_then(|idx| self.active_skills.get_mut(idx)) {
                    item.enabled = !item.enabled;
                }
                false
            }
            KeyCode::Enter => {
                self.skills_modal_open = false;
                let active_domains = self
                    .active_skills
                    .iter()
                    .filter(|s| s.enabled && s.category == "Domain Harness")
                    .count();
                let active_genes = self
                    .active_skills
                    .iter()
                    .filter(|s| {
                        s.enabled && (s.category == "Core Gene" || s.category == "Workflow Gene")
                    })
                    .count();
                self.push_message(format!(
                    "skills> updated active skills: {active_domains} domain harnesses, {active_genes} genes active"
                ));
                false
            }
            KeyCode::Backspace => {
                self.skills_modal_query.pop();
                self.skills_modal_index = 0;
                false
            }
            KeyCode::Char(ch)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.skills_modal_query.push(ch);
                self.skills_modal_index = 0;
                false
            }
            _ => false,
        }
    }

    fn open_diagnostics_modal(&mut self) {
        self.diagnostics_modal_open = true;
        self.diagnostics_modal_index = 0;
        self.palette_open = false;
        self.model_picker_open = false;
        self.key_modal_open = false;
        self.skills_modal_open = false;
        self.steer_modal_open = false;
    }

    fn handle_diagnostics_modal_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                self.diagnostics_modal_open = false;
                false
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.diagnostics_modal_index = self.diagnostics_modal_index.saturating_sub(1);
                false
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let count = self
                    .diagnostics_snapshot
                    .lock()
                    .map(|s| s.items.len())
                    .unwrap_or(0);
                if count > 0 {
                    self.diagnostics_modal_index = min(self.diagnostics_modal_index + 1, count - 1);
                }
                false
            }
            KeyCode::Enter => {
                self.diagnostics_modal_open = false;
                false
            }
            _ => false,
        }
    }

    fn filtered_model_catalog(&self) -> Vec<TuiModelEntry> {
        let query = self
            .model_picker_query
            .iter()
            .collect::<String>()
            .trim()
            .to_ascii_lowercase();

        let mut entries = Vec::new();

        // 1. Pre-installed models discovered in local engines and workspace
        for m in &self.discovered_models {
            let provider = if m.source.starts_with("ollama") {
                "ollama".to_owned()
            } else if m.source.starts_with("lmstudio") {
                "lmstudio".to_owned()
            } else {
                "workspace".to_owned()
            };
            let desc = format!(
                "{} ({}, {})",
                m.details.as_deref().unwrap_or(&m.location),
                m.format,
                m.size_human
            );
            entries.push(TuiModelEntry {
                provider,
                model: m.name.clone(),
                description: desc,
                is_preinstalled: true,
            });
        }

        // 2. Curated model catalog entries
        for cat in super::setup::MODEL_CATALOG {
            if !entries
                .iter()
                .any(|e| e.provider == cat.provider && e.model == cat.model)
            {
                entries.push(TuiModelEntry {
                    provider: cat.provider.to_owned(),
                    model: cat.model.to_owned(),
                    description: cat.description.to_owned(),
                    is_preinstalled: false,
                });
            }
        }

        if query.is_empty() {
            return entries;
        }

        entries
            .into_iter()
            .filter(|entry| {
                let prov = entry.provider.to_ascii_lowercase();
                let model = entry.model.to_ascii_lowercase();
                let desc = entry.description.to_ascii_lowercase();
                let spec = format!("{prov}:{model}");
                spec.contains(&query)
                    || model.contains(&query)
                    || prov.contains(&query)
                    || desc.contains(&query)
                    || fuzzy_subsequence(&query, &spec)
            })
            .collect()
    }

    fn handle_model_picker_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Esc | KeyCode::F(2) => {
                self.model_picker_open = false;
                false
            }
            KeyCode::Char('m') | KeyCode::Char('o')
                if key.modifiers.contains(KeyModifiers::CONTROL) =>
            {
                self.model_picker_open = false;
                false
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.model_picker_query.clear();
                self.model_picker_index = 0;
                false
            }
            KeyCode::Up | KeyCode::BackTab => {
                self.model_picker_index = self.model_picker_index.saturating_sub(1);
                false
            }
            KeyCode::Char('p') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.model_picker_index = self.model_picker_index.saturating_sub(1);
                false
            }
            KeyCode::Down | KeyCode::Tab => {
                let len = self.filtered_model_catalog().len();
                if len > 0 {
                    self.model_picker_index =
                        min(self.model_picker_index.saturating_add(1), len - 1);
                }
                false
            }
            KeyCode::Char('n') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                let len = self.filtered_model_catalog().len();
                if len > 0 {
                    self.model_picker_index =
                        min(self.model_picker_index.saturating_add(1), len - 1);
                }
                false
            }
            KeyCode::PageUp => {
                self.model_picker_index = self.model_picker_index.saturating_sub(5);
                false
            }
            KeyCode::PageDown => {
                let len = self.filtered_model_catalog().len();
                if len > 0 {
                    self.model_picker_index =
                        min(self.model_picker_index.saturating_add(5), len - 1);
                }
                false
            }
            KeyCode::Home => {
                self.model_picker_index = 0;
                false
            }
            KeyCode::End => {
                let len = self.filtered_model_catalog().len();
                if len > 0 {
                    self.model_picker_index = len - 1;
                }
                false
            }
            KeyCode::Char('a') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.model_picker_index = 0;
                false
            }
            KeyCode::Char('e') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                let len = self.filtered_model_catalog().len();
                if len > 0 {
                    self.model_picker_index = len - 1;
                }
                false
            }
            KeyCode::Backspace => {
                self.model_picker_query.pop();
                self.model_picker_index = 0;
                false
            }
            KeyCode::Enter => {
                let entries = self.filtered_model_catalog();
                if let Some(selected) = entries.get(self.model_picker_index) {
                    let spec = format!("{}:{}", selected.provider, selected.model);
                    self.model_picker_open = false;
                    self.switch_model(&spec);
                } else {
                    let custom = self
                        .model_picker_query
                        .iter()
                        .collect::<String>()
                        .trim()
                        .to_owned();
                    self.model_picker_open = false;
                    if !custom.is_empty() {
                        self.switch_model(&custom);
                    }
                }
                false
            }
            KeyCode::Char(ch)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.model_picker_query.push(ch);
                self.model_picker_index = 0;
                false
            }
            _ => false,
        }
    }

    fn handle_key_modal_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Esc | KeyCode::F(3) => {
                self.key_modal_open = false;
                self.key_modal_input.clear();
                false
            }
            KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.key_modal_open = false;
                self.key_modal_input.clear();
                false
            }
            KeyCode::Tab | KeyCode::Down => {
                self.key_modal_provider_index =
                    (self.key_modal_provider_index + 1) % KEY_PROVIDER_PRESETS.len();
                self.key_modal_env = KEY_PROVIDER_PRESETS[self.key_modal_provider_index]
                    .env_var
                    .to_owned();
                self.key_modal_input.clear();
                false
            }
            KeyCode::BackTab | KeyCode::Up => {
                self.key_modal_provider_index =
                    (self.key_modal_provider_index + KEY_PROVIDER_PRESETS.len() - 1)
                        % KEY_PROVIDER_PRESETS.len();
                self.key_modal_env = KEY_PROVIDER_PRESETS[self.key_modal_provider_index]
                    .env_var
                    .to_owned();
                self.key_modal_input.clear();
                false
            }
            KeyCode::Backspace => {
                self.key_modal_input.pop();
                false
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.key_modal_input.clear();
                false
            }
            KeyCode::Enter => {
                let env_name = self.key_modal_env.clone();
                let secret = self
                    .key_modal_input
                    .iter()
                    .collect::<String>()
                    .trim()
                    .to_owned();
                self.key_modal_open = false;
                self.key_modal_input.clear();
                if secret.is_empty() {
                    self.push_message("key> cancelled (empty key input)");
                } else {
                    self.save_api_key(&env_name, &secret);
                }
                false
            }
            KeyCode::Char(ch)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.key_modal_input.push(ch);
                false
            }
            _ => false,
        }
    }

    fn handle_steer_modal_key(&mut self, key: KeyEvent) -> bool {
        if self.steer_guidance_active {
            match key.code {
                KeyCode::Esc => {
                    self.steer_guidance_active = false;
                    self.steer_guidance_input.clear();
                    false
                }
                KeyCode::Enter => {
                    let _ = self.submit_guidance();
                    false
                }
                KeyCode::Backspace => {
                    self.steer_guidance_input.pop();
                    false
                }
                KeyCode::Char(ch)
                    if !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    self.steer_guidance_input.push(ch);
                    false
                }
                _ => false,
            }
        } else {
            match key.code {
                KeyCode::Esc | KeyCode::Char('r') | KeyCode::Char('R') => {
                    self.resume_execution();
                    false
                }
                KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.resume_execution();
                    false
                }
                KeyCode::Char('g') | KeyCode::Char('G') => {
                    self.start_guidance_input();
                    false
                }
                KeyCode::Char('s') | KeyCode::Char('S') => {
                    let _ = self.skip_current_step();
                    false
                }
                KeyCode::Char('b') | KeyCode::Char('B') => {
                    let _ = self.rollback_and_abort();
                    false
                }
                KeyCode::Tab | KeyCode::Right | KeyCode::Down => {
                    self.steer_selected_action = (self.steer_selected_action + 1) % 4;
                    false
                }
                KeyCode::BackTab | KeyCode::Left | KeyCode::Up => {
                    self.steer_selected_action = (self.steer_selected_action + 3) % 4;
                    false
                }
                KeyCode::Enter => {
                    match self.steer_selected_action {
                        0 => self.resume_execution(),
                        1 => self.start_guidance_input(),
                        2 => {
                            let _ = self.skip_current_step();
                        }
                        3 => {
                            let _ = self.rollback_and_abort();
                        }
                        _ => {}
                    }
                    false
                }
                _ => false,
            }
        }
    }

    pub fn pause_execution(&mut self) {
        self.steer_control.pause();
        self.activity = TuiActivity::Paused;
        self.steer_modal_open = true;
        let mut inflight = self.steer_control.inflight_state();
        if inflight.turn == 0 {
            inflight.turn = self.turns;
        }
        if inflight.elapsed_ms == 0 {
            inflight.elapsed_ms = self.last_turn_ms.unwrap_or(0);
        }
        self.steer_inflight = Some(inflight);
        self.steer_timeline.push(format!(
            "Turn {}: Execution paused by operator (Esc/Ctrl+K)",
            self.turns
        ));
        self.push_message("steer> execution paused at checkpoint (Esc / Ctrl+K)");
    }

    pub fn resume_execution(&mut self) {
        self.steer_control.resume();
        self.steer_modal_open = false;
        self.steer_guidance_active = false;
        if !self.steer_pending_guidance.is_empty() {
            self.activity = TuiActivity::Working;
            self.push_message(format!(
                "steer> resumed execution with {} operator guidance instruction(s) queued",
                self.steer_pending_guidance.len()
            ));
        } else {
            self.activity = TuiActivity::Working;
            self.push_message("steer> resumed execution");
        }
    }

    pub fn open_steer_modal(&mut self) {
        self.activity = TuiActivity::Paused;
        self.steer_modal_open = true;
        if self.steer_inflight.is_none() {
            let mut state = self.steer_control.inflight_state();
            state.turn = self.turns;
            state.elapsed_ms = self.last_turn_ms.unwrap_or(0);
            self.steer_inflight = Some(state);
        }
    }

    pub fn start_guidance_input(&mut self) {
        self.steer_guidance_active = true;
        self.steer_guidance_input.clear();
        self.steer_status_message = None;
    }

    pub fn submit_guidance(&mut self) -> Result<String, &'static str> {
        let text = self.steer_guidance_input.iter().collect::<String>();
        let trimmed = text.trim();
        if trimmed.is_empty() {
            self.steer_status_message = Some("guidance instruction cannot be empty".to_owned());
            return Err("guidance instruction cannot be empty");
        }
        let payload = self.steer_control.inject_guidance(trimmed)?;
        self.steer_pending_guidance.push(payload);
        self.push_message(format!("steer> injected guidance: {trimmed}"));
        self.steer_timeline.push(format!(
            "Turn {}: Guidance injected: {}",
            self.turns, trimmed
        ));
        self.steer_guidance_input.clear();
        self.steer_guidance_active = false;
        self.steer_status_message = Some(format!("Guidance injected: {trimmed}"));
        Ok(trimmed.to_string())
    }

    #[allow(dead_code)]
    pub fn inject_guidance(&mut self, text: &str) -> Result<String, &'static str> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err("guidance instruction cannot be empty");
        }
        let payload = self.steer_control.inject_guidance(trimmed)?;
        self.steer_pending_guidance.push(payload);
        self.push_message(format!("steer> injected guidance: {trimmed}"));
        self.steer_timeline.push(format!(
            "Turn {}: Guidance injected: {}",
            self.turns, trimmed
        ));
        Ok(trimmed.to_string())
    }

    pub fn skip_current_step(&mut self) -> Result<serde_json::Value, &'static str> {
        let tool_name = if let Some(ref inflight) = self.steer_inflight {
            inflight.active_tool.clone()
        } else {
            self.steer_control
                .active_tool
                .lock()
                .ok()
                .and_then(|g| g.clone())
        };

        let Some(tool_name) = tool_name else {
            self.steer_status_message = Some("no active in-flight tool call to skip".to_owned());
            self.push_message("steer> no active in-flight tool call to skip");
            return Err("no active in-flight tool call to skip");
        };

        let synthetic_result = json!({
            "tool_call_id": "call_steer_skipped",
            "status": "skipped",
            "output": "tool execution bypassed by operator steering request",
        });

        self.steer_skipped_steps.push(tool_name.clone());
        if let Ok(mut steps) = self.steer_control.skipped_steps.lock() {
            steps.push(tool_name.clone());
        }
        self.steer_control.clear_active_tool();
        if let Some(ref mut inflight) = self.steer_inflight {
            inflight.active_tool = None;
            inflight.tool_args = None;
            inflight.tool_calls = inflight.tool_calls.saturating_add(1);
        }
        self.turns = self.turns.saturating_add(1);
        self.push_message(format!("steer> skipped tool step: {tool_name}"));
        self.steer_timeline.push(format!(
            "Turn {}: Skipped tool step '{}'",
            self.turns, tool_name
        ));
        self.steer_status_message = Some(format!("Skipped step: {tool_name}"));
        Ok(synthetic_result)
    }

    pub fn rollback_and_abort(&mut self) -> Result<(), CliError> {
        self.steer_control.cancel();
        let workspace_path = self.cached_cwd.clone();

        let is_git = workspace_path.join(".git").exists()
            || std::process::Command::new("git")
                .args(["rev-parse", "--is-inside-work-tree"])
                .current_dir(&workspace_path)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);

        if is_git && self.args.value("workspace").is_some() {
            let _ = std::process::Command::new("git")
                .args(["checkout", "--", "."])
                .current_dir(&workspace_path)
                .output();
        }

        self.steer_modal_open = false;
        self.steer_guidance_active = false;
        self.activity = TuiActivity::Idle;
        let session = self.session_id.as_deref().unwrap_or("none");
        self.push_message(format!(
            "steer> execution cleanly aborted and rolled back by operator; transcript preserved (session: {session})"
        ));
        self.steer_timeline
            .push("Operator cleanly aborted execution with rollback".to_owned());
        self.steer_status_message = Some("Aborted with clean rollback".to_owned());
        Ok(())
    }

    #[allow(dead_code)]
    pub fn set_active_tool_step(&mut self, name: &str, args: Option<&str>) {
        self.steer_control.set_active_tool(name, args);
        if let Some(ref mut inflight) = self.steer_inflight {
            inflight.active_tool = Some(name.to_owned());
            inflight.tool_args = args.map(|a| a.to_owned());
        } else {
            let mut state = self.steer_control.inflight_state();
            state.active_tool = Some(name.to_owned());
            state.tool_args = args.map(|a| a.to_owned());
            self.steer_inflight = Some(state);
        }
    }

    #[allow(dead_code)]
    pub fn has_pending_guidance(&self, needle: &str) -> bool {
        self.steer_pending_guidance
            .iter()
            .any(|g| g.contains(needle))
    }

    #[allow(dead_code)]
    pub fn skipped_steps_count(&self) -> usize {
        self.steer_skipped_steps.len()
    }

    fn active_autocomplete_suggestions(&self) -> Vec<(String, String)> {
        if self.input.is_empty()
            || self.palette_open
            || self.model_picker_open
            || self.key_modal_open
            || self.skills_modal_open
            || self.diagnostics_modal_open
            || self.steer_modal_open
        {
            return Vec::new();
        }
        let before_cursor = self.input[..min(self.cursor, self.input.len())]
            .iter()
            .collect::<String>();
        if (before_cursor.starts_with('/') || before_cursor.starts_with('!'))
            && !before_cursor.contains(char::is_whitespace)
        {
            let is_bang = before_cursor.starts_with('!');
            let query_slash = if is_bang {
                format!(
                    "/{}",
                    before_cursor.trim_start_matches('!').to_ascii_lowercase()
                )
            } else {
                before_cursor.to_ascii_lowercase()
            };
            let mut results = Vec::new();
            for entry in PALETTE_ENTRIES {
                if is_bang && !entry.category.contains("Gene") {
                    continue;
                }
                let cmd_token = entry
                    .command
                    .split_whitespace()
                    .next()
                    .unwrap_or(entry.command);
                if cmd_token.to_ascii_lowercase().starts_with(&query_slash) {
                    let display_token = if is_bang {
                        format!("!{}", cmd_token.trim_start_matches('/'))
                    } else {
                        cmd_token.to_owned()
                    };
                    if !results.iter().any(|(c, _)| c == &display_token) {
                        results.push((display_token, entry.description.to_owned()));
                    }
                }
            }
            if results.len() == 1 && results[0].0 == before_cursor {
                return Vec::new();
            }
            return results;
        }

        // Check for `@` file context autocomplete on the token immediately preceding cursor
        let token_start = before_cursor
            .rfind(char::is_whitespace)
            .map_or(0, |idx| idx + 1);
        let current_token = &before_cursor[token_start..];
        if let Some(file_prefix) = current_token.strip_prefix('@') {
            let prefix_lower = file_prefix.to_ascii_lowercase();
            let workspace_root = {
                let mut cached_root = self.cached_workspace_root.borrow_mut();
                cached_root
                    .get_or_insert_with(|| {
                        super::load_config(&self.args)
                            .map(|cfg| cfg.workspace_dir().to_path_buf())
                            .unwrap_or_else(|_| self.cached_cwd.clone())
                    })
                    .clone()
            };
            let mut cached_entries = self.cached_workspace_entries.borrow_mut();
            let needs_refresh = cached_entries
                .as_ref()
                .is_none_or(|(ts, _)| ts.elapsed() >= Duration::from_secs(2));
            if needs_refresh {
                let mut entries = Vec::new();
                if let Ok(read_dir) = std::fs::read_dir(&workspace_root) {
                    for entry in read_dir.flatten().take(64) {
                        let name = entry.file_name().to_string_lossy().into_owned();
                        if name.starts_with('.') {
                            continue;
                        }
                        let is_dir = entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
                        let display_name = if is_dir { format!("{name}/") } else { name };
                        entries.push((display_name, is_dir));
                    }
                }
                *cached_entries = Some((Instant::now(), entries));
            }
            let mut matches = Vec::new();
            if let Some((_, entries)) = cached_entries.as_ref() {
                for (display_name, is_dir) in entries {
                    if display_name.to_ascii_lowercase().starts_with(&prefix_lower) {
                        let kind_desc = if *is_dir {
                            "workspace directory"
                        } else {
                            "workspace file"
                        };
                        matches.push((format!("@{display_name}"), kind_desc.to_owned()));
                        if matches.len() >= 6 {
                            break;
                        }
                    }
                }
            }
            return matches;
        }
        Vec::new()
    }

    fn apply_autocomplete(&mut self) -> bool {
        let suggestions = self.active_autocomplete_suggestions();
        let selected_idx = min(self.autocomplete_index, suggestions.len().saturating_sub(1));
        let Some((completion, _)) = suggestions.get(selected_idx) else {
            return false;
        };
        let before_cursor = self.input[..min(self.cursor, self.input.len())]
            .iter()
            .collect::<String>();
        let after_cursor = self.input[min(self.cursor, self.input.len())..]
            .iter()
            .collect::<String>();
        let token_start = before_cursor
            .rfind(char::is_whitespace)
            .map_or(0, |idx| idx + 1);
        let prefix = &before_cursor[..token_start];
        let suffix_space = if after_cursor.starts_with(' ') || completion.ends_with('/') {
            ""
        } else {
            " "
        };
        let updated_before = format!("{prefix}{completion}{suffix_space}");
        let full = format!("{updated_before}{after_cursor}");
        self.cursor = updated_before.chars().count();
        self.input = full.chars().collect();
        self.autocomplete_index = 0;
        true
    }

    fn filtered_palette_entries(&self) -> Vec<&'static PaletteEntry> {
        let query = self
            .palette_query
            .iter()
            .collect::<String>()
            .trim()
            .to_ascii_lowercase();
        if query.is_empty() {
            return PALETTE_ENTRIES.iter().collect();
        }
        PALETTE_ENTRIES
            .iter()
            .filter(|entry| {
                let cmd = entry.command.to_ascii_lowercase();
                let desc = entry.description.to_ascii_lowercase();
                let cat = entry.category.to_ascii_lowercase();
                cmd.contains(&query)
                    || desc.contains(&query)
                    || cat.contains(&query)
                    || fuzzy_subsequence(&query, &cmd)
            })
            .collect()
    }

    fn handle_palette_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Esc | KeyCode::F(1) => {
                self.palette_open = false;
                false
            }
            KeyCode::Char('p') | KeyCode::Char('r')
                if key.modifiers.contains(KeyModifiers::CONTROL) =>
            {
                self.palette_open = false;
                false
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.palette_query.clear();
                self.palette_index = 0;
                false
            }
            KeyCode::Up | KeyCode::BackTab => {
                self.palette_index = self.palette_index.saturating_sub(1);
                false
            }
            KeyCode::Char('p') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.palette_index = self.palette_index.saturating_sub(1);
                false
            }
            KeyCode::Down | KeyCode::Tab => {
                let len = self.filtered_palette_entries().len();
                if len > 0 {
                    self.palette_index = min(self.palette_index.saturating_add(1), len - 1);
                }
                false
            }
            KeyCode::Char('n') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                let len = self.filtered_palette_entries().len();
                if len > 0 {
                    self.palette_index = min(self.palette_index.saturating_add(1), len - 1);
                }
                false
            }
            KeyCode::PageUp => {
                self.palette_index = self.palette_index.saturating_sub(5);
                false
            }
            KeyCode::PageDown => {
                let len = self.filtered_palette_entries().len();
                if len > 0 {
                    self.palette_index = min(self.palette_index.saturating_add(5), len - 1);
                }
                false
            }
            KeyCode::Home => {
                self.palette_index = 0;
                false
            }
            KeyCode::End => {
                let len = self.filtered_palette_entries().len();
                if len > 0 {
                    self.palette_index = len - 1;
                }
                false
            }
            KeyCode::Char('a') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.palette_index = 0;
                false
            }
            KeyCode::Char('e') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                let len = self.filtered_palette_entries().len();
                if len > 0 {
                    self.palette_index = len - 1;
                }
                false
            }
            KeyCode::Backspace => {
                self.palette_query.pop();
                self.palette_index = 0;
                false
            }
            KeyCode::Enter => {
                let entries = self.filtered_palette_entries();
                if let Some(selected) = entries.get(self.palette_index).copied() {
                    self.palette_open = false;
                    self.input = selected.command.chars().collect();
                    self.cursor = self.input.len();
                    if selected.immediate {
                        return self.submit();
                    }
                } else {
                    self.palette_open = false;
                }
                false
            }
            KeyCode::Char(ch)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.palette_query.push(ch);
                self.palette_index = 0;
                false
            }
            _ => false,
        }
    }

    fn delete_previous_word(&mut self) {
        while self.cursor > 0 && self.input[self.cursor - 1].is_whitespace() {
            self.cursor -= 1;
            self.input.remove(self.cursor);
        }
        while self.cursor > 0 && !self.input[self.cursor - 1].is_whitespace() {
            self.cursor -= 1;
            self.input.remove(self.cursor);
        }
        self.autocomplete_index = 0;
    }

    fn delete_next_word(&mut self) {
        while self.cursor < self.input.len() && self.input[self.cursor].is_whitespace() {
            self.input.remove(self.cursor);
        }
        while self.cursor < self.input.len() && !self.input[self.cursor].is_whitespace() {
            self.input.remove(self.cursor);
        }
        self.autocomplete_index = 0;
    }

    fn word_forward(&mut self) {
        let len = self.input.len();
        while self.cursor < len && self.input[self.cursor].is_whitespace() {
            self.cursor += 1;
        }
        while self.cursor < len && !self.input[self.cursor].is_whitespace() {
            self.cursor += 1;
        }
    }

    fn word_backward(&mut self) {
        while self.cursor > 0 && self.input[self.cursor - 1].is_whitespace() {
            self.cursor -= 1;
        }
        while self.cursor > 0 && !self.input[self.cursor - 1].is_whitespace() {
            self.cursor -= 1;
        }
    }

    fn record_sparkline(&mut self, weight: u64) {
        self.sparkline_history.push(weight.max(1));
        if self.sparkline_history.len() > MAX_SPARKLINE_POINTS {
            let excess = self.sparkline_history.len() - MAX_SPARKLINE_POINTS;
            self.sparkline_history.drain(..excess);
        }
    }

    fn submit(&mut self) -> bool {
        let line = self.input.iter().collect::<String>();
        self.input.clear();
        self.cursor = 0;
        self.history_index = None;
        self.autocomplete_index = 0;
        self.scroll_offset = 0;
        self.model_picker_open = false;
        self.palette_open = false;
        self.key_modal_open = false;
        self.skills_modal_open = false;
        self.steer_modal_open = false;
        let task = line.trim().to_owned();
        if task.is_empty() {
            return false;
        }
        match task.as_str() {
            "/steer" | "/pause" => {
                self.pause_execution();
            }
            "/unpause" => {
                self.resume_execution();
            }
            "/exit" | "/quit" => {
                self.push_message("Closing...");
                return true;
            }
            "/" | "/commands" | "/help" | "/?" => {
                for message in [
                    "/help       show TUI commands",
                    "/goal       execute long-horizon autonomous task with self-healing verification gates (/goal <objective>)",
                    "/branch     list, create, checkout, or cleanup isolated worktrees (/branch list | create <task-id>)",
                    "/pr         create or inspect PR branch and verification gate receipts (/pr create | status)",
                    "/model      open Pandora model & provider picker modal (Ctrl-M) or /model <provider:model>",
                    "/effort     show or change reasoning effort (low, medium, high, max) [Alt+Left/Right]",
                    "/key        open masked API key setup modal or /key [<ENV_VAR>] <api-key> (saved to .env)",
                    "/config     inspect or update active configuration (/config set model.default <model>)",
                    "/provider   list or add custom provider profiles (/provider add <name> <url> [model] [--no-api-key])",
                    "/login      OAuth 2.0 PKCE & local login flows (/login <provider> | /login callback <url-or-code>)",
                    "/account    list or switch saved OAuth / API accounts (/account [<provider>] <account>)",
                    "/backdrop   cycle or set terminal mural backdrop (subtle, vivid, off) [Alt+B]",
                    "/setup      list or configure model provider presets (/setup <preset>)",
                    "/tools      inspect active Domain Harnesses, Coding Genes, and Workflow Genes",
                    "/skills     inspect loaded procedural skills and Domain Harnesses",
                    "/diagnostics open real-time LSP compiler diagnostics watcher modal (/lsp)",
                    "/hill-climb score a goal (0..100) on quantifiability & verification (/hill-climb <goal>)",
                    "/confidence inspect stepped confidence gate & spike-check verification status",
                    "/autopoke   inspect unfinished Todo continuation gate & retry budget",
                    "/selfdev    show governed Pandora self-development & atomic reload workflow",
                    "/resume     inspect or resume a session (/resume <session-id>)",
                    "/fork       fork the active session into a fresh session branch",
                    "/rewind     rewind the transcript by one turn",
                    "/compact    compact older transcript turns into a concise handoff summary",
                    "/todos      toggle inline session Todo & Kanban card (Alt+X)",
                    "/usage      show provider token usage, cost, turn latency, and cache state",
                    "/info       toggle detailed runtime & session info card (Alt+I)",
                    "/hotkeys    list all keyboard shortcuts and ergonomic bindings (/keys)",
                    "/stash      park or restore current composer prompt draft (Ctrl-S)",
                    "/focus      toggle distraction-free Focus Mode",
                    "/dock       toggle bottom Live Work Dock for active jobs & fleet subagents (Ctrl-T)",
                    "/session    show the active session ID",
                    "/clear      clear the transcript",
                    "/theme      show or select auto, dark, light, or mono",
                    "/activity   show the typed public TUI activity state",
                    "/tab        switch workspace view (console, kanban, memory, governance)",
                    "/sidebar    toggle the telemetry & context sidebar",
                    "/palette    open the interactive fuzzy command palette (Ctrl-P / F1)",
                    "/kanban     inspect local Kanban board tasks across status columns",
                    "/packages   list locally admitted package identities",
                    "/distribution list verified downloads and their trust/admission state",
                    "/domain-starter show the safe Domain Harness scaffold workflow",
                    "/meta-starter show the safe Meta Harness scaffold workflow",
                    "/gene-pack  show the declarative Gene pack evaluation workflow",
                    "/canary-loop show the governed scheduled-canary workflow",
                    "/rollout ID inspect staged rollout budgets, scorecards, approvals, and evidence",
                    "/memory-retention show the scoped revoked-record compaction workflow",
                    "/memory-transfer show the cross-project consolidation policy",
                    "/storage-lifecycle show provider lifecycle evidence commands",
                    "/trust-transparency show trust and admission evidence commands",
                    "/fleet-health show the local privacy-safe operations snapshot",
                    "/approve    approve and resume the pending task",
                    "/deny       deny the pending task",
                    "/harness    inspect 8-component Harness² tree and recursive engine",
                    "/dsrs       inspect Declarative Structured Reasoning signatures and CoT",
                    "/gepa       inspect Genetic-Pareto multi-objective frontier and optimization",
                    "/coding     inspect the Coding Domain Harness",
                    "/read, /search, /patch, /verify, /test, /format, /lint, /build, /status, /diff, /log, /refs, /review run core Coding Genes",
                    "/audit, /argus-review, /debt, /measure, /guide run workflow Genes",
                    "!<gene>     direct local Gene shortcut (e.g. !status, !diff, !test, !audit)",
                    "/exit       close the TUI",
                ] {
                    self.push_message(message);
                }
            }
            "/effort" => {
                let levels = ReasoningEffort::ALL
                    .iter()
                    .map(|lvl| {
                        if *lvl == self.effort {
                            format!("[*{}*]", lvl.name())
                        } else {
                            lvl.name().to_owned()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" · ");
                self.push_message(format!(
                    "effort> {} ({levels}) — use /effort <low|medium|high|max> or Alt+Left/Right",
                    self.effort.name()
                ));
            }
            value if value.starts_with("/effort ") => {
                let target = value.trim_start_matches("/effort ").trim();
                match ReasoningEffort::parse(target) {
                    Some(effort) => {
                        self.effort = effort;
                        self.push_message(format!(
                            "effort> switched reasoning effort to '{}'",
                            effort.name()
                        ));
                    }
                    None => {
                        self.push_message("usage> /effort <low|medium|high|max>");
                    }
                }
            }
            "/resume" => {
                let active = self.session_id.as_deref().unwrap_or("none");
                self.push_message(format!(
                    "session> active: {active} · use /resume <session-id> to attach or /fork to branch"
                ));
            }
            value if value.starts_with("/resume ") => {
                let target = value.trim_start_matches("/resume ").trim();
                if target.is_empty() || target.chars().any(char::is_whitespace) {
                    self.push_message("usage> /resume <session-id>");
                } else {
                    self.session_id = Some(target.to_owned());
                    self.push_message(format!("session> resumed session '{target}'"));
                }
            }
            "/fork" => {
                let base = self.session_id.as_deref().unwrap_or("session");
                let forked = format!("{base}-fork-{}", self.turns.saturating_add(1));
                self.session_id = Some(forked.clone());
                self.push_message(format!(
                    "session> forked active context into new session branch '{forked}'"
                ));
            }
            "/rewind" => {
                if let Some(pos) = self.messages.iter().rposition(|m| m.starts_with("you> ")) {
                    let removed = self.messages.len() - pos;
                    self.messages.truncate(pos);
                    self.turns = self.turns.saturating_sub(1);
                    self.push_message(format!(
                        "session> rewound last turn ({removed} transcript item(s) removed)"
                    ));
                } else {
                    self.push_message("session> nothing to rewind");
                }
            }
            "/compact" => {
                let count = self.messages.len();
                if count <= 6 {
                    self.push_message(format!(
                        "session> transcript is already compact ({count} messages)"
                    ));
                } else {
                    let tail = self.messages.split_off(count.saturating_sub(4));
                    let compacted_count = count - tail.len();
                    self.messages = vec![
                        "Pandora TUI".to_owned(),
                        format!(
                            "session> compacted {compacted_count} earlier messages into session summary (turns: {}, model: {}:{})",
                            self.turns, self.active_provider_label, self.active_model_label
                        ),
                    ];
                    self.messages.extend(tail);
                    self.scroll_offset = 0;
                }
            }
            "/todos" | "/todo" => {
                self.todo_card_open = !self.todo_card_open;
                self.refresh_kanban_silent();
                let total = self.kanban_snapshot.todo.len()
                    + self.kanban_snapshot.in_progress.len()
                    + self.kanban_snapshot.blocked.len()
                    + self.kanban_snapshot.done.len();
                self.push_message(format!(
                    "todos> card {} · {} item(s) on board '{}' ({} in_progress, {} todo, {} blocked, {} done) [Alt+X]",
                    if self.todo_card_open {
                        "pinned"
                    } else {
                        "hidden"
                    },
                    total,
                    self.kanban_snapshot.board_id,
                    self.kanban_snapshot.in_progress.len(),
                    self.kanban_snapshot.todo.len(),
                    self.kanban_snapshot.blocked.len(),
                    self.kanban_snapshot.done.len()
                ));
            }
            "/usage" => {
                self.refresh_fleet_silent();
                let run_count = self.fleet_snapshot.run_count;
                let tokens_consumed = self.fleet_snapshot.tokens_consumed;
                let tokens_ceiling = self.fleet_snapshot.tokens_ceiling;
                let cost_display = self.fleet_snapshot.cost_display.clone();
                let cache_state = if self.turns > 0 && self.session_id.is_some() {
                    "warm"
                } else {
                    "cold"
                };
                let latency = self
                    .last_turn_ms
                    .map_or_else(|| "n/a".to_owned(), |ms| format!("{ms}ms"));
                self.push_message(format!(
                    "usage> model {}:{} (effort: {}) · session turns: {} · last turn: {latency} · prompt cache: {cache_state}",
                    self.active_provider_label,
                    self.active_model_label,
                    self.effort.name(),
                    self.turns
                ));
                self.push_message(format!(
                    "usage> governed runs: {run_count} · tokens: {tokens_consumed} consumed / {tokens_ceiling} ceiling · actual cost: {cost_display} micros",
                ));
            }
            "/info" => {
                self.info_card_open = !self.info_card_open;
                self.refresh_provider_telemetry();
                self.refresh_fleet_silent();
                self.push_message(format!(
                    "info> session: {} · branch: {} · provider: {}:{} · effort: {} · card: {} [Alt+I]",
                    self.session_id.as_deref().unwrap_or("not started"),
                    self.git_branch,
                    self.active_provider_label,
                    self.active_model_label,
                    self.effort.name(),
                    if self.info_card_open {
                        "visible"
                    } else {
                        "hidden"
                    }
                ));
            }
            "/hotkeys" => {
                for line in [
                    "hotkeys> Navigation & Views:",
                    "  Tab / Shift+Tab / Alt+H,L  Cycle workspace views (Console, Kanban, Memory, Governance)",
                    "  Alt+1..4                   Jump directly to workspace view 1..4",
                    "  F1 / Ctrl+P                Open interactive Command Palette",
                    "  F2 / Ctrl+M                Open interactive Model & Provider Selector",
                    "  F3 / Ctrl+K                Open interactive Provider Key Vault (BYOK Keys)",
                    "  F4 / Ctrl+S                Open interactive Skills & Domain Harnesses Hub",
                    "  F5                         Cycle Reasoning Effort (System 1 Reflex / System 2 LATS)",
                    "  F6                         Cycle UI Theme (auto -> dark -> light -> mono)",
                    "  F7 / Alt+M / Ctrl+B        Toggle Runtime Telemetry sidebar",
                    "  F8 / Ctrl+T / /dock        Toggle Pandora Live Work Dock",
                    "  Alt+C                      Toggle centered layout mode",
                    "  Alt+X / /todos             Toggle pinned Todo & Kanban card",
                    "  Alt+I / /info              Toggle pinned Session & Usage Info card",
                    "  Ctrl+F                     Toggle Focus mode (minimal distraction)",
                    "  Alt+B                      Cycle Backdrop shader (subtle -> vivid -> off)",
                    "hotkeys> Mouse & Touch Navigation:",
                    "  Click Top Tabs             Switch to Console, Kanban, Memory, or Governance",
                    "  Click Model Badge          Open interactive Model & Provider Selector",
                    "  Click Logo Title           Toggle welcome guide card",
                    "  Click Input / Drag Cursor  Position prompt composer cursor directly",
                    "  Right-Click Input          Clear input or restore stashed prompt draft",
                    "  Click Modal Items          Select and activate command or model directly",
                    "  Click Outside / Right-Clk  Dismiss active modal popup",
                    "  Click Scrollbar (Right)    Fast page scroll up or down",
                    "  Middle-Click Transcript    Save or jump to transcript scroll bookmark",
                    "hotkeys> Model, Effort & Prompt Composer:",
                    "  Ctrl+M / Ctrl+O / F2       Open interactive Model & Provider Selector",
                    "  Ctrl+Tab / Ctrl+Shift+Tab  Cycle next / previous model in catalog",
                    "  Alt+Right / Alt+Left / F6  Cycle reasoning effort (low..max)",
                    "  Ctrl+Left / Ctrl+Right     Jump cursor backward / forward one word",
                    "  Alt+F / Alt+B              Word forward / backward (readline style)",
                    "  Alt+D / Alt+Backspace      Delete next word / previous word",
                    "  Ctrl+A / Home, Ctrl+E/End  Jump to start / end of input line",
                    "  Ctrl+U / Ctrl+K / Ctrl+W   Delete to start / delete to end / delete word",
                    "  Ctrl+P / Ctrl+R / F1       Open fuzzy Command Palette",
                    "  Ctrl+S / /stash            Park or restore current composer prompt draft",
                    "  / · ! · @ + Up/Down + Tab  Navigate & complete slash commands, !genes, or @files",
                    "hotkeys> Transcript & Governance:",
                    "  PageUp/PageDown · Alt+U/D  Scroll transcript by page",
                    "  Ctrl+Home / Shift+Home     Jump directly to the very top of transcript",
                    "  Ctrl+End / Shift+End       Jump directly to the very bottom (follow live)",
                    "  Ctrl+Up / Ctrl+Down        Scroll transcript line by line",
                    "  Ctrl+G                     Save or jump to transcript scroll bookmark",
                    "  Ctrl+Y / Ctrl+N            Approve (/approve) or Deny (/deny) pending task",
                ] {
                    self.push_message(line);
                }
            }
            "/skills" | "/skills list" => {
                self.open_skills_modal();
            }
            "/skills summary" | "/tools summary" => {
                self.show_tools_summary();
            }
            "/diagnostics" | "/lsp" | "/diagnostics list" => {
                self.open_diagnostics_modal();
            }
            "/hill-climb" | "/goal-score" => {
                self.evaluate_hill_climb("");
            }
            value if value.starts_with("/hill-climb ") || value.starts_with("/goal-score ") => {
                let goal = value
                    .trim_start_matches("/hill-climb ")
                    .trim_start_matches("/goal-score ")
                    .trim();
                self.evaluate_hill_climb(goal);
            }
            "/confidence" => {
                self.refresh_kanban_silent();
                let done_count = self.kanban_snapshot.done.len();
                let in_progress_count = self.kanban_snapshot.in_progress.len();
                let todo_count = self.kanban_snapshot.todo.len();
                self.push_message(format!(
                    "confidence> Stepped Confidence & Spike Check Gate: active ({done_count} done [100/100], {in_progress_count} in_progress [55→85/100], {todo_count} todo [35/100])"
                ));
                self.push_message(
                    "confidence> Policy: confidence is recorded at assignment (0..100) and completion (0..100); jumps >35 pts without intermediate verification (!test / !verify) trigger a Spike Check.",
                );
            }
            "/autopoke" => {
                self.refresh_kanban_silent();
                let unfinished =
                    self.kanban_snapshot.in_progress.len() + self.kanban_snapshot.todo.len();
                let blocked = self.kanban_snapshot.blocked.len();
                self.push_message(format!(
                    "autopoke> Unfinished Todo Continuation Gate: {unfinished} open item(s), {blocked} blocked · retry cap: 3 attempts for unchanged todo lists"
                ));
                self.push_message(
                    "autopoke> Policy: when a turn stops with incomplete todos, Pandora nudges continuation with an explicit unfinished-items summary and halts after 3 unchanged retries.",
                );
            }
            "/update" => {
                self.push_message(format!(
                    "update> Pandora v{} · checking for updates...",
                    env!("CARGO_PKG_VERSION")
                ));
                match super::update::execute(&["--check".to_owned()]) {
                    Ok(res) => {
                        self.push_message(format!("update> {}", res.human));
                    }
                    Err(err) => {
                        self.push_message(format!("update> Error: {}", err.message));
                    }
                }
            }
            value if value.starts_with("/update ") => {
                let target = value.trim_start_matches("/update ").trim();
                let args = if target == "rollback" {
                    vec!["--rollback".to_owned()]
                } else if target == "--check" || target == "check" {
                    vec!["--check".to_owned()]
                } else {
                    vec!["--release".to_owned(), target.to_owned()]
                };
                match super::update::execute(&args) {
                    Ok(res) => {
                        self.push_message(format!("update> {}", res.human));
                    }
                    Err(err) => {
                        self.push_message(format!("update> Error: {}", err.message));
                    }
                }
            }
            "/uninstall" => {
                self.push_message(
                    "uninstall> Warning: This will remove Pandora configuration and data. Workspace files are preserved.",
                );
                self.push_message(
                    "uninstall> To confirm uninstallation from TUI, type: /uninstall --yes",
                );
            }
            value if value.starts_with("/uninstall ") => {
                let target = value.trim_start_matches("/uninstall ").trim();
                if target == "--yes" || target == "confirm" || target == "-y" {
                    match super::uninstall::execute(&["--yes".to_owned()]) {
                        Ok(res) => {
                            self.push_message(format!("uninstall> {}", res.human));
                            self.push_message("uninstall> Exiting Pandora workbench.");
                            return true;
                        }
                        Err(err) => {
                            self.push_message(format!("uninstall> Error: {}", err.message));
                        }
                    }
                } else {
                    self.push_message(format!(
                        "uninstall> Unknown option '{target}'. Type /uninstall --yes to confirm.",
                    ));
                }
            }
            "/selfdev" => {
                self.push_message(
                    "selfdev> Pandora Governed Self-Development Workflow (RSI + Atomic Reload):",
                );
                self.push_message(
                    "  1. Inspect & scope: !status · !diff · /hill-climb <objective>",
                );
                self.push_message(
                    "  2. Verify changes:  !test · !lint · !build (or /canary-loop for evolutionary proposals)",
                );
                self.push_message(
                    "  3. Atomic reload:   cargo build --release -p pandora-cli --locked && replace installed binary while preserving session (/resume)",
                );
            }
            "/goal" => {
                self.push_message("goal> Long-Horizon Autonomous Task Execution:");
                self.push_message("  Usage: /goal <objective or complex task>");
                self.push_message(
                    "  Engages autonomous governance mode with Max reasoning effort,",
                );
                self.push_message(
                    "  multi-phase verification gates (Syntax -> Unit -> Integration -> Receipt),",
                );
                self.push_message(
                    "  and iterative self-healing until the objective is fully verified.",
                );
            }
            value if value.starts_with("/goal ") => {
                let objective = value.trim_start_matches("/goal ").trim();
                if objective.is_empty() {
                    self.push_message("usage> /goal <objective>");
                } else {
                    self.governance_mode = pandora_types::GovernanceMode::Autonomous;
                    self.mode_explicit = true;
                    self.effort = ReasoningEffort::Max;
                    self.push_message(format!(
                        "goal> Long-horizon autonomous execution engaged for objective: \"{objective}\""
                    ));
                    self.push_message(
                        "goal> Governance: Autonomous · Reasoning Effort: Max · Verification Gates: Active"
                    );
                    let wrapped = format!(
                        "[LONG-HORIZON AUTONOMOUS GOAL]\n\
                         Objective: {objective}\n\n\
                         Autonomous Execution Directives:\n\
                         1. Self-Directed Planning: Formulate and track milestone checklist before mutating files.\n\
                         2. Progressive Verification Gates: Syntax/Compile -> Unit/Isolated Tests -> Integration -> Receipt Check.\n\
                         3. Self-Healing: Inspect errors, diagnose root cause, patch, and re-verify without stopping prematurely.\n\
                         4. Complete Resolution: Do not conclude until all verification gates pass and the goal is thoroughly verified."
                    );
                    self.run_task(wrapped);
                }
            }
            "/branch" => {
                self.handle_branch_command("list");
            }
            value if value.starts_with("/branch ") => {
                let rest = value.trim_start_matches("/branch ").trim();
                self.handle_branch_command(rest);
            }
            "/pr" => {
                self.push_message("pr> Isolated Worktree Pull Request Lifecycle:");
                self.push_message("  Usage: /pr <create|status> [options]");
                self.push_message("  Examples:");
                self.push_message("    /pr create --base main --title \"Autonomous Goal PR\"");
                self.push_message("    /pr status");
            }
            value if value.starts_with("/pr ") => {
                let rest = value.trim_start_matches("/pr ").trim();
                self.handle_pr_command(rest);
            }
            "/model" | "/models" => {
                self.open_model_picker();
            }
            value if value.starts_with("/model ") => {
                let spec = value.trim_start_matches("/model ").trim();
                self.switch_model(spec);
            }
            "/mode" | "/permission" => {
                self.push_message(format!(
                    "mode> Current governance mode: {} (options: autonomous, supervised, read-only)",
                    self.governance_mode.as_str()
                ));
            }
            value if value.starts_with("/mode ") || value.starts_with("/permission ") => {
                let target = value
                    .trim_start_matches("/permission ")
                    .trim_start_matches("/mode ")
                    .trim();
                match pandora_types::GovernanceMode::parse(target) {
                    Some(mode) => {
                        self.governance_mode = mode;
                        self.mode_explicit = true;
                        self.push_message(format!(
                            "mode> Switched governance mode to '{}' (takes effect on subsequent turns)",
                            mode.as_str()
                        ));
                    }
                    None => {
                        self.push_message("usage> /mode <autonomous|supervised|read-only>");
                    }
                }
            }
            "/preset" | "/presets" => {
                self.handle_preset_list();
            }
            value if value.starts_with("/preset ") || value.starts_with("/presets ") => {
                let rest = value
                    .trim_start_matches("/presets ")
                    .trim_start_matches("/preset ")
                    .trim();
                let parts: Vec<&str> = rest.split_whitespace().collect();
                if parts.is_empty() || parts[0] == "list" {
                    self.handle_preset_list();
                } else if parts[0] == "save" {
                    let save_rest = rest.trim_start_matches("save").trim();
                    self.handle_preset_save(save_rest);
                } else if parts[0] == "apply" || parts[0] == "use" {
                    let apply_rest = rest.trim_start_matches(parts[0]).trim();
                    self.handle_preset_apply(apply_rest);
                } else {
                    self.handle_preset_apply(rest);
                }
            }
            "/key" | "/keys" => {
                self.open_key_modal(None);
            }
            value if value.starts_with("/key ") => {
                let rest = value.trim_start_matches("/key ").trim();
                self.run_key_command(rest);
            }
            "/config" => {
                self.show_or_update_config("");
            }
            value if value.starts_with("/config ") => {
                let rest = value.trim_start_matches("/config ").trim();
                self.show_or_update_config(rest);
            }
            "/provider" | "/providers" => {
                self.handle_provider_command("");
            }
            value if value.starts_with("/provider ") || value.starts_with("/providers ") => {
                let rest = value
                    .trim_start_matches("/providers ")
                    .trim_start_matches("/provider ")
                    .trim();
                self.handle_provider_command(rest);
            }
            "/login" | "/oauth" => {
                self.handle_login_command("");
            }
            value if value.starts_with("/login ") || value.starts_with("/oauth ") => {
                let rest = value
                    .trim_start_matches("/login ")
                    .trim_start_matches("/oauth ")
                    .trim();
                self.handle_login_command(rest);
            }
            "/account" | "/accounts" => {
                self.handle_account_command("");
            }
            value if value.starts_with("/account ") || value.starts_with("/accounts ") => {
                let rest = value
                    .trim_start_matches("/accounts ")
                    .trim_start_matches("/account ")
                    .trim();
                self.handle_account_command(rest);
            }
            "/backdrop" => {
                self.backdrop_mode = self.backdrop_mode.next();
                self.push_message(format!(
                    "backdrop> switched terminal mural backdrop to '{}' (options: subtle, vivid, off) [Alt+B]",
                    self.backdrop_mode.name()
                ));
            }
            value if value.starts_with("/backdrop ") => {
                let target = value.trim_start_matches("/backdrop ").trim();
                match super::tui_backdrop::BackdropMode::parse(target) {
                    Some(mode) => {
                        self.backdrop_mode = mode;
                        self.push_message(format!(
                            "backdrop> set terminal mural backdrop to '{}'",
                            mode.name()
                        ));
                    }
                    None => {
                        self.push_message("usage> /backdrop <subtle|vivid|off>");
                    }
                }
            }
            "/tools" => {
                self.open_skills_modal();
            }
            "/stash" => {
                self.toggle_stash();
            }
            "/focus" => {
                self.focus_mode = !self.focus_mode;
                self.sidebar_visible = !self.focus_mode;
                self.push_message(format!(
                    "focus> {} (distraction-free mode)",
                    if self.focus_mode {
                        "enabled"
                    } else {
                        "disabled"
                    }
                ));
            }
            "/dock" => {
                self.work_dock_open = !self.work_dock_open;
                if self.work_dock_open {
                    self.refresh_kanban_silent();
                    self.refresh_fleet_silent();
                }
                self.push_message(format!(
                    "dock> {}",
                    if self.work_dock_open {
                        "visible"
                    } else {
                        "hidden"
                    }
                ));
            }
            "/session" => {
                self.push_message(match self.session_id.as_deref() {
                    Some(session_id) => format!("session: {session_id}"),
                    None => "session: not started".to_owned(),
                });
            }
            "/new" | "/reset" | "/session new" => {
                self.session_id = None;
                self.pending = None;
                self.turns = 0;
                self.messages.clear();
                self.welcome_card = true;
                self.scroll_offset = 0;
                self.push_message(
                    "session> Started new clean session. Ready for tasks.".to_owned(),
                );
            }
            "/clear" => {
                self.messages.clear();
                self.welcome_card = false;
                self.scroll_offset = 0;
            }
            "/theme" => {
                self.push_message(format!("theme> {}", self.theme.name()));
            }
            "/activity" => {
                self.push_message(format!(
                    "activity> {} (typed public state only)",
                    self.activity.name()
                ));
            }
            "/tab" => {
                self.push_message(format!("tab> {}", self.active_tab.name()));
            }
            value if value.starts_with("/tab ") => {
                let target = value.trim_start_matches("/tab ").trim();
                match TuiTab::parse(target) {
                    Some(tab) => {
                        self.active_tab = tab;
                        if tab == TuiTab::Kanban {
                            self.refresh_kanban_silent();
                            self.refresh_fleet_silent();
                        }
                        self.push_message(format!("tab> {} (view switched)", tab.name()));
                    }
                    None => {
                        self.push_message("usage> /tab <console|kanban|memory|governance>");
                    }
                }
            }
            "/sidebar" => {
                self.sidebar_visible = !self.sidebar_visible;
                self.push_message(format!(
                    "sidebar> {}",
                    if self.sidebar_visible {
                        "visible"
                    } else {
                        "hidden"
                    }
                ));
            }
            "/palette" => {
                self.open_palette();
            }
            "/setup" => {
                self.push_message(
                    "setup> Available provider presets (run /setup <preset> or /model):",
                );
                for preset in super::setup::PRESETS {
                    self.push_message(format!(
                        "  /setup {:<11} - {} [model: {}, env: {}]",
                        preset.name, preset.label, preset.default_model, preset.api_key_env
                    ));
                }
            }
            value if value.starts_with("/setup ") => {
                let target = value.trim_start_matches("/setup ").trim();
                self.run_setup_preset(target);
            }
            "/kanban" => self.show_kanban(),
            "/harness" => self.show_harness_summary(),
            value if value.starts_with("/harness ") => self.show_harness_summary(),
            "/dsrs" => self.show_dsrs_summary(),
            value if value.starts_with("/dsrs ") => self.show_dsrs_summary(),
            "/gepa" => self.show_gepa_summary(),
            value if value.starts_with("/gepa ") => self.show_gepa_summary(),
            "/ladder" => self.show_ladder_summary(),
            value if value.starts_with("/ladder ") => self.show_ladder_summary(),
            "/genome" => self.show_genome_summary(),
            value if value.starts_with("/genome ") => self.show_genome_summary(),
            "/routing-card" => self.show_routing_card_summary(),
            value if value.starts_with("/routing-card ") => self.show_routing_card_summary(),
            "/lineage" => self.show_lineage_summary(),
            value if value.starts_with("/lineage ") => self.show_lineage_summary(),
            "/depth" => self.show_depth_summary(),
            value if value.starts_with("/depth ") => self.show_depth_summary(),
            "/prp" => self.show_prp_summary(),
            value if value.starts_with("/prp ") => self.show_prp_summary(),
            "/packages" => self.show_packages(),
            "/distribution" => self.show_distribution(),
            "/domain-starter" => {
                self.push_message(
                    "starter> pandora package scaffold domain-harness --output <new-directory>",
                );
                self.push_message(
                    "starter> generation is local-only; validate and dry-run enable before --yes",
                );
            }
            "/meta-starter" => {
                self.push_message(
                    "starter> pandora package scaffold meta-harness --output <new-directory>",
                );
                self.push_message(
                    "starter> composition-only; exact Domains must be enabled before --yes",
                );
            }
            "/gene-pack" => {
                self.push_message(
                    "gene-pack> validate and admit sdk/gene-pack examples; every Gene starts disabled",
                );
                self.push_message(
                    "gene-pack> declared effects still require Parliament, approval, and a one-shot permit",
                );
            }
            "/canary-loop" => {
                self.push_message(
                    "canary> register a reviewed suite, stage the approved proposal, then create an evaluation schedule with --proposal",
                );
                self.push_message(
                    "canary> the one-shot run records report evidence and stops before explicit evolution activate",
                );
            }
            "/rollout" => {
                self.push_message("usage> /rollout <proposal-id>");
            }
            value if value.starts_with("/rollout ") => {
                self.show_evolution_rollout(value.trim_start_matches("/rollout ").trim())
            }
            "/memory-retention" => {
                self.push_message(
                    "memory> preview scoped revoked records with memory compact --before <unix-seconds>",
                );
                self.push_message(
                    "memory> --yes removes only logical records; tombstones and audit remain, and database pages, WAL files, backups, and snapshots need separate lifecycle controls",
                );
            }
            "/memory-transfer" => {
                self.push_message(
                    "memory> cross-project consolidate requires exact source/target workspace IDs, the same tenant/provider, and --conflict reject|keep-target",
                );
                self.push_message(
                    "memory> dry-run first; --yes copies only non-sensitive L1, never overwrites, and never reuses tombstoned IDs",
                );
            }
            "/storage-lifecycle" => {
                self.push_message(
                    "storage> validate with backup lifecycle preview --input <manifest>; record digest-bound operator evidence only with record --input <manifest> --yes",
                );
                self.push_message(
                    "storage> provider actions happen outside the runtime; list and inspect are append-only evidence views, not secure-erasure guarantees",
                );
            }
            "/trust-transparency" => {
                self.push_message(
                    "trust> package transparency list shows chained trust-root changes and package admission allow/deny decisions; filter by --event-kind or --outcome",
                );
                self.push_message(
                    "trust> package transparency inspect --sequence <id> verifies one append-only event; evidence is read-only and grants no runtime authority",
                );
            }
            "/fleet-health" => self.show_fleet_health(),
            value if value.starts_with("/theme ") => {
                match TuiTheme::parse(Some(value.trim_start_matches("/theme ").trim())) {
                    Ok(theme) => {
                        self.theme = theme;
                        self.push_message(format!("theme> {} (presentation only)", theme.name()));
                    }
                    Err(error) => {
                        self.push_message(format!("usage> {}", error.message));
                    }
                }
            }
            "/approve" => self.resolve_pending(true),
            "/deny" => self.resolve_pending(false),
            value if value.starts_with("/approve ") || value.starts_with("/deny ") => {
                self.push_message("usage> /approve and /deny do not accept arguments");
            }
            value
                if self.pending.is_some()
                    && matches!(
                        value.trim().to_ascii_lowercase().as_str(),
                        "y" | "yes" | "approve" | "allow"
                    ) =>
            {
                self.resolve_pending(true);
            }
            value
                if self.pending.is_some()
                    && matches!(
                        value.trim().to_ascii_lowercase().as_str(),
                        "n" | "no" | "deny" | "reject"
                    ) =>
            {
                self.resolve_pending(false);
            }
            value if value.starts_with('/') => self.run_slash(value.to_owned(), None),
            value if value.starts_with('!') => {
                let gene = value.trim_start_matches('!').trim();
                if gene.is_empty() {
                    self.push_message(
                        "usage> !<gene> (e.g. !status, !diff, !test, !lint, !build, !audit, !debt)",
                    );
                } else {
                    self.run_slash(format!("/{gene}"), None);
                }
            }
            _ => self.run_task(task),
        }
        if !line.trim().is_empty()
            && !matches!(
                line.trim(),
                "/exit"
                    | "/quit"
                    | "/help"
                    | "/session"
                    | "/clear"
                    | "/approve"
                    | "/deny"
                    | "/palette"
                    | "/model"
                    | "/models"
                    | "/mode"
                    | "/permission"
                    | "/preset"
                    | "/presets"
                    | "/key"
                    | "/keys"
                    | "/skills"
                    | "/diagnostics"
                    | "/lsp"
                    | "/stash"
                    | "/update"
                    | "/uninstall"
            )
            && !line.trim().starts_with("/approve ")
            && !line.trim().starts_with("/deny ")
            && !line.trim().starts_with("/key ")
            && self.history.last().map(String::as_str) != Some(line.trim())
        {
            self.remember_history(line.trim());
        }
        false
    }

    fn evaluate_hill_climb(&mut self, goal: &str) {
        let trimmed = goal.trim();
        if trimmed.is_empty() {
            self.push_message(
                "hill-climb> Hill-Climbable Goal Gate (threshold: 90/100 — quantifiable, iterable, deterministic verification):",
            );
            self.push_message(
                "  Usage: /hill-climb <task or objective> — scores 0..100 and reframes vague goals into measurable targets with a tight verification loop.",
            );
            return;
        }
        let lower = trimmed.to_ascii_lowercase();
        let has_metric = [
            "ms",
            "ns",
            "%",
            "mb",
            "kb",
            "gb",
            "fps",
            "tps",
            " throughput",
            "latency",
            "score",
            "benchmark",
            "zero",
            "0 ",
            "100%",
            "pass",
            "coverage",
        ]
        .iter()
        .any(|kw| lower.contains(kw))
            || trimmed.chars().any(|c| c.is_ascii_digit());
        let has_verifier = [
            "test", "bench", "cargo", "pytest", "verify", "lint", "clippy", "measure", "assert",
            "validate",
        ]
        .iter()
        .any(|kw| lower.contains(kw));
        let has_target = trimmed.split_whitespace().count() >= 5;

        let mut score: u32 = 45;
        if has_metric {
            score += 25;
        }
        if has_verifier {
            score += 20;
        }
        if has_target {
            score += 5;
        }
        score = score.min(98);

        if score >= 90 {
            self.push_message(format!(
                "hill-climb> score {score}/100 (PASS >= 90) · quantifiable metric + verification loop detected for: \"{trimmed}\""
            ));
            self.push_message(
                "hill-climb> Loop ready: baseline measurement -> hypothesis -> patch -> !test / !measure -> keep if improved.",
            );
        } else {
            self.push_message(format!(
                "hill-climb> score {score}/100 (BELOW 90 threshold) · goal needs sharper metric or deterministic verifier: \"{trimmed}\""
            ));
            self.push_message(format!(
                "hill-climb> Reframed target (95/100): \"{trimmed} — verified by deterministic test/benchmark with 0 regressions via !test and measurable delta\""
            ));
        }
    }

    fn handle_provider_command(&mut self, rest: &str) {
        let trimmed = rest.trim();
        let mut config = match super::load_config(&self.args) {
            Ok(cfg) => cfg,
            Err(error) => {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("error> {}", error.message));
                return;
            }
        };

        if trimmed.is_empty() || trimmed == "list" {
            let names = config.provider_names();
            self.push_message(format!(
                "provider> {} configured profile(s) (active: {}):",
                names.len(),
                config.active_provider().unwrap_or("none")
            ));
            for name in &names {
                if let Some(p) = config.provider_profile(name) {
                    let marker = if config.active_provider() == Some(name.as_str()) {
                        "*"
                    } else {
                        " "
                    };
                    self.push_message(format!(
                        "  [{marker}] {:<16} · {} · model: {} · key_env: {} ({})",
                        p.name(),
                        p.base_url(),
                        p.model(),
                        p.api_key_env(),
                        p.protocol()
                    ));
                }
            }
            self.push_message(
                "provider> Custom endpoint: /provider add <name> <base-url> [model] [api_key_env|--no-api-key]",
            );
            self.push_message(
                "provider> Switch/Remove:   /provider use <name> · /provider remove <name>",
            );
            return;
        }

        if let Some(sub) = trimmed.strip_prefix("add ") {
            let parts = sub.split_whitespace().collect::<Vec<_>>();
            if parts.len() < 2 {
                self.push_message(
                    "usage> /provider add <name> <base-url> [model] [api_key_env|--no-api-key|--anthropic]",
                );
                return;
            }
            let name = parts[0];
            let base_url = parts[1];
            let mut model = "default";
            let mut no_api_key = false;
            let mut explicit_env: Option<&str> = None;
            let mut protocol = pandora_provider::ProviderProtocol::OpenAiCompatible;
            for token in &parts[2..] {
                if *token == "--no-api-key" {
                    no_api_key = true;
                } else if *token == "--anthropic" || *token == "anthropic_messages" {
                    protocol = pandora_provider::ProviderProtocol::AnthropicMessages;
                } else if *token == "openai_compatible" {
                    protocol = pandora_provider::ProviderProtocol::OpenAiCompatible;
                } else if model == "default" {
                    model = token;
                } else if explicit_env.is_none() {
                    explicit_env = Some(token);
                }
            }
            let default_env = format!(
                "{}_API_KEY",
                name.chars()
                    .map(|c| if c.is_ascii_alphanumeric() {
                        c.to_ascii_uppercase()
                    } else {
                        '_'
                    })
                    .collect::<String>()
            );
            let api_key_env = if no_api_key {
                super::setup::LOCAL_NO_API_KEY_ENV
            } else {
                explicit_env.unwrap_or(&default_env)
            };

            match pandora_runtime::config::ProviderProfile::new_with_protocol(
                name,
                protocol,
                base_url,
                model,
                api_key_env,
            ) {
                Ok(profile) => {
                    config.set_provider_profile(profile);
                    let _ = config.set_active_provider(name);
                    if let Err(error) = super::write_config(&config) {
                        self.activity = TuiActivity::Failure;
                        self.push_message(format!("error> {}", error.message));
                        return;
                    }
                    self.args.values.remove("provider");
                    self.args.values.remove("model");
                    self.refresh_provider_telemetry();
                    self.activity = TuiActivity::Success;
                    self.push_message(format!(
                        "provider> added & activated custom provider '{name}' ({base_url} · model: {model} · env: {api_key_env})"
                    ));
                }
                Err(error) => {
                    self.activity = TuiActivity::Failure;
                    self.push_message(format!("error> {error}"));
                }
            }
            return;
        }

        if let Some(target) = trimmed.strip_prefix("use ") {
            let name = target.trim();
            if let Err(error) = config.set_active_provider(name) {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("error> {error}"));
                return;
            }
            if let Err(error) = super::write_config(&config) {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("error> {}", error.message));
                return;
            }
            self.args.values.remove("provider");
            self.args.values.remove("model");
            self.refresh_provider_telemetry();
            self.activity = TuiActivity::Success;
            self.push_message(format!(
                "provider> active provider switched to '{name}' ({}:{})",
                self.active_provider_label, self.active_model_label
            ));
            return;
        }

        if let Some(target) = trimmed
            .strip_prefix("remove ")
            .or_else(|| trimmed.strip_prefix("rm "))
        {
            let name = target.trim();
            if !config.quarantine_provider_profile(name) {
                self.push_message(format!("error> provider '{name}' is not configured"));
                return;
            }
            let _ = super::write_config(&config);
            self.refresh_provider_telemetry();
            self.push_message(format!("provider> removed provider profile '{name}'"));
            return;
        }

        self.push_message(
            "usage> /provider [list | add <name> <base-url> [model] [--no-api-key] | use <name> | remove <name>]",
        );
    }

    fn handle_login_command(&mut self, rest: &str) {
        let trimmed = rest.trim();
        let mut config = match super::load_config(&self.args) {
            Ok(cfg) => cfg,
            Err(error) => {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("error> {}", error.message));
                return;
            }
        };

        if trimmed.is_empty() || trimmed == "list" {
            self.push_message(
                "oauth> Built-in OAuth 2.0 PKCE & Local Login Flows (run /login <provider>):",
            );
            for spec in super::setup::OAUTH_PROVIDERS {
                self.push_message(format!("  /login {:<12} - {}", spec.name, spec.label));
            }
            self.push_message(
                "oauth> Complete callback: /login callback <redirect-url-or-code> [--account <label>]",
            );
            return;
        }

        if let Some(cb_rest) = trimmed.strip_prefix("callback ") {
            let parts = cb_rest.split_whitespace().collect::<Vec<_>>();
            if parts.is_empty() {
                self.push_message("usage> /login callback <redirect-url-or-code> [account-label]");
                return;
            }
            let callback_or_code = parts[0];
            let account_opt = parts.get(1).copied();
            match super::setup::complete_oauth_login(
                &mut config,
                None,
                account_opt,
                callback_or_code,
            ) {
                Ok(entry) => {
                    self.args.values.remove("provider");
                    self.args.values.remove("model");
                    self.refresh_provider_telemetry();
                    self.activity = TuiActivity::Success;
                    self.push_message(format!(
                        "oauth> authenticated '{}' (account '{}', env '{}': {})",
                        entry.provider, entry.account, entry.api_key_env, entry.masked_preview
                    ));
                }
                Err(error) => {
                    self.activity = TuiActivity::Failure;
                    self.push_message(format!("error> {}", error.message));
                }
            }
            return;
        }

        let parts = trimmed.split_whitespace().collect::<Vec<_>>();
        let provider_name = parts[0].trim_start_matches("--provider=");
        let mut account_label: Option<&str> = None;
        let mut idx = 1;
        while idx < parts.len() {
            if parts[idx] == "--account" && idx + 1 < parts.len() {
                account_label = Some(parts[idx + 1]);
                idx += 2;
            } else if !parts[idx].starts_with("--") && account_label.is_none() {
                account_label = Some(parts[idx]);
                idx += 1;
            } else {
                idx += 1;
            }
        }

        match super::setup::start_oauth_login(&mut config, provider_name, account_label) {
            Ok(flow) => {
                self.args.values.remove("provider");
                self.args.values.remove("model");
                self.refresh_provider_telemetry();
                self.activity = TuiActivity::Success;
                if flow.state == "local-ready" {
                    self.push_message(format!(
                        "oauth> local provider '{}' ready at {} (account '{}', no API key required)",
                        flow.provider, flow.auth_url, flow.account
                    ));
                } else {
                    self.push_message(format!(
                        "oauth> PKCE S256 flow started for '{}' (account '{}', state '{}'):",
                        flow.provider, flow.account, flow.state
                    ));
                    self.push_message(format!("  Authorize URL: {}", flow.auth_url));
                    self.push_message(
                        "  Finish login:  /login callback <redirect-url-or-auth-code>",
                    );
                }
            }
            Err(error) => {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("error> {}", error.message));
            }
        }
    }

    fn handle_account_command(&mut self, rest: &str) {
        let trimmed = rest.trim();
        let mut config = match super::load_config(&self.args) {
            Ok(cfg) => cfg,
            Err(error) => {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("error> {}", error.message));
                return;
            }
        };

        if trimmed.is_empty() || trimmed == "list" {
            let accounts = super::setup::load_oauth_accounts(&config);
            if accounts.is_empty() {
                self.push_message(
                    "account> no saved accounts yet — run /login <provider> or /key to add credentials",
                );
            } else {
                self.push_message(format!(
                    "account> {} saved provider account(s) (switch via /account [<provider>] <account>):",
                    accounts.len()
                ));
                for acc in &accounts {
                    let marker = if acc.active { "*" } else { " " };
                    self.push_message(format!(
                        "  [{marker}] {:<12} · account: {:<12} · kind: {:<7} · {}: {}",
                        acc.provider,
                        acc.account,
                        acc.auth_kind,
                        acc.api_key_env,
                        acc.masked_preview
                    ));
                }
            }
            return;
        }

        let cleaned = trimmed.strip_prefix("use ").unwrap_or(trimmed).trim();
        let parts = cleaned.split_whitespace().collect::<Vec<_>>();
        let (provider_filter, account_name) = if parts.len() >= 2 {
            (Some(parts[0]), parts[1])
        } else {
            (None, parts[0])
        };
        match super::setup::switch_oauth_account(&mut config, provider_filter, account_name) {
            Ok(chosen) => {
                self.args.values.remove("provider");
                self.args.values.remove("model");
                self.refresh_provider_telemetry();
                self.activity = TuiActivity::Success;
                self.push_message(format!(
                    "account> switched active '{}' account to '{}' ({}: {})",
                    chosen.provider, chosen.account, chosen.api_key_env, chosen.masked_preview
                ));
            }
            Err(error) => {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("error> {}", error.message));
            }
        }
    }

    fn switch_model(&mut self, spec: &str) {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            self.open_model_picker();
            return;
        }
        if trimmed == "list" {
            self.push_message(
                "model> Curated Pandora Model Catalog (use /model <provider:model> or Ctrl+M):",
            );
            for entry in super::setup::MODEL_CATALOG {
                self.push_message(format!(
                    "  {:<10}:{:<36} - {}",
                    entry.provider, entry.model, entry.description
                ));
            }
            return;
        }
        let mut config = match super::load_config(&self.args) {
            Ok(cfg) => cfg,
            Err(error) => {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("error> {}", error.message));
                return;
            }
        };
        match super::setup::apply_model_selection(&mut config, trimmed) {
            Ok((provider_label, model_name, api_key_env, protocol)) => {
                if let Err(error) = super::write_config(&config) {
                    self.activity = TuiActivity::Failure;
                    self.push_message(format!("error> {}", error.message));
                    return;
                }
                self.args.values.remove("model");
                self.args.values.remove("provider");
                self.refresh_provider_telemetry();
                self.activity = TuiActivity::Success;
                let key_status = if self.credential_ready {
                    format!("✓ credential '{api_key_env}' ready")
                } else {
                    format!("⚠ needs '{api_key_env}' — run /key to configure")
                };
                self.push_message(format!(
                    "model> switched to {provider_label}:{model_name} (protocol: {protocol}) · {key_status}"
                ));
                self.record_sparkline(2);
            }
            Err(error) => {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("error> {}", error.message));
            }
        }
    }

    fn handle_preset_list(&mut self) {
        let Ok(config) = super::load_config(&self.args) else {
            self.push_message("preset> could not load workspace configuration");
            return;
        };
        let user_config_dir = config
            .config_path()
            .parent()
            .unwrap_or_else(|| Path::new("."));
        let engine = pandora_runtime::PromptEngine::open(config.workspace_dir(), user_config_dir);
        match engine.list() {
            Ok(presets) => {
                self.push_message(format!("presets available ({}):", presets.len()));
                for (p, tier) in presets {
                    let desc = p
                        .description
                        .as_deref()
                        .unwrap_or_else(|| &p.content[..p.content.len().min(40)]);
                    self.push_message(format!(
                        "  • {} [{}, {}]: {}",
                        p.name,
                        p.kind.as_str(),
                        tier.as_str(),
                        desc
                    ));
                }
                self.push_message("Use '/preset <name> [task]' to apply or '/preset save <name> <content...>' to save.");
            }
            Err(err) => {
                self.push_message(format!("preset> error listing presets: {err}"));
            }
        }
    }

    fn handle_preset_save(&mut self, rest: &str) {
        let (name, content) = match rest.split_once(char::is_whitespace) {
            Some((n, c)) => (n.trim(), c.trim()),
            None => {
                self.push_message("usage: /preset save <name> <content...>");
                return;
            }
        };
        if name.is_empty() || content.is_empty() {
            self.push_message("usage: /preset save <name> <content...>");
            return;
        }
        let Ok(config) = super::load_config(&self.args) else {
            self.push_message("preset> could not load workspace configuration");
            return;
        };
        let user_config_dir = config
            .config_path()
            .parent()
            .unwrap_or_else(|| Path::new("."));
        let engine = pandora_runtime::PromptEngine::open(config.workspace_dir(), user_config_dir);
        let preset = pandora_runtime::PromptPreset {
            name: name.to_owned(),
            description: None,
            kind: pandora_runtime::PresetKind::Template,
            content: content.to_owned(),
            parameters: pandora_runtime::PromptEngine::extract_parameters(content),
            model: None,
            mode: None,
            created_at: 0,
            updated_at: 0,
        };
        match engine.save(preset, true) {
            Ok(path) => {
                self.push_message(format!(
                    "preset> saved '{}' to workspace ({})",
                    name,
                    path.display()
                ));
            }
            Err(err) => {
                self.push_message(format!("preset> error saving preset: {err}"));
            }
        }
    }

    fn handle_preset_apply(&mut self, rest: &str) {
        let (name, task_arg) = match rest.split_once(char::is_whitespace) {
            Some((n, t)) => (n.trim(), t.trim()),
            None => (rest.trim(), ""),
        };
        let Ok(config) = super::load_config(&self.args) else {
            self.push_message("preset> could not load workspace configuration");
            return;
        };
        let user_config_dir = config
            .config_path()
            .parent()
            .unwrap_or_else(|| Path::new("."));
        let engine = pandora_runtime::PromptEngine::open(config.workspace_dir(), user_config_dir);
        match engine.get(name) {
            Ok((preset, _tier)) => {
                if preset.kind == pandora_runtime::PresetKind::Persona {
                    self.active_persona = Some(preset.name.clone());
                    if let Some(ref m) = preset.mode
                        && let Some(gov) = pandora_types::GovernanceMode::parse(m)
                    {
                        self.governance_mode = gov;
                        self.mode_explicit = true;
                    }
                    if let Some(ref mdl) = preset.model {
                        self.switch_model(mdl);
                    }
                    self.push_message(format!(
                        "preset> active persona set to '{}' (guidance active across turns)",
                        preset.name
                    ));
                } else {
                    let mut params = std::collections::BTreeMap::new();
                    params.insert(
                        "workspace".to_owned(),
                        config.workspace_dir().display().to_string(),
                    );
                    params.insert(
                        "lang".to_owned(),
                        pandora_runtime::PromptEngine::detect_workspace_lang(
                            config.workspace_dir(),
                        ),
                    );

                    let mut final_task_words = Vec::new();
                    let words: Vec<&str> = task_arg.split_whitespace().collect();
                    let mut i = 0;
                    while i < words.len() {
                        let word = words[i];
                        if let Some((k, v)) = word.split_once('=') {
                            if !k.is_empty() && !v.is_empty() {
                                params.insert(k.trim().to_owned(), v.trim().to_owned());
                                i += 1;
                                continue;
                            }
                        } else if let Some(key) = word.strip_prefix("--")
                            && i + 1 < words.len()
                        {
                            i += 1;
                            params.insert(key.trim().to_owned(), words[i].trim().to_owned());
                            i += 1;
                            continue;
                        }
                        final_task_words.push(word);
                        i += 1;
                    }

                    if !params.contains_key("target")
                        && (preset.parameters.iter().any(|p| p == "target")
                            || preset.content.contains("{{target}}"))
                    {
                        if final_task_words.len() >= 2
                            && (final_task_words[0].contains('/')
                                || final_task_words[0].contains('\\')
                                || final_task_words[0].contains('.')
                                || config.workspace_dir().join(final_task_words[0]).exists())
                        {
                            params
                                .insert("target".to_owned(), final_task_words.remove(0).to_owned());
                        } else {
                            let ws_name = config
                                .workspace_dir()
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("workspace");
                            params.insert("target".to_owned(), ws_name.to_owned());
                        }
                    }

                    let clean_task = if final_task_words.is_empty() {
                        if task_arg.is_empty() {
                            "inspect and improve implementation".to_owned()
                        } else {
                            task_arg.to_owned()
                        }
                    } else {
                        final_task_words.join(" ")
                    };
                    params.insert("task".to_owned(), clean_task);

                    match pandora_runtime::PromptEngine::interpolate(&preset.content, &params) {
                        Ok(interpolated) => {
                            self.push_message(format!(
                                "preset> applied '{}': {}",
                                preset.name, interpolated
                            ));
                            self.run_task(interpolated);
                        }
                        Err(err) => {
                            self.push_message(format!("preset> interpolation error: {err}"));
                        }
                    }
                }
            }
            Err(err) => {
                self.push_message(format!("preset> error: {err}"));
            }
        }
    }

    fn run_key_command(&mut self, rest: &str) {
        let tokens = rest.split_whitespace().collect::<Vec<_>>();
        if tokens.is_empty() {
            self.open_key_modal(None);
            return;
        }
        if tokens.len() == 1 {
            // Check if token is an ENV_VAR name without a secret value -> open modal for that ENV_VAR
            let candidate = tokens[0];
            if candidate.ends_with("_KEY") || candidate.ends_with("_TOKEN") {
                self.open_key_modal(Some(candidate));
                return;
            }
            let env_name = self.active_api_key_env.clone();
            self.save_api_key(&env_name, candidate);
        } else {
            let env_name = tokens[0];
            let secret = tokens[1..].join(" ");
            self.save_api_key(env_name, &secret);
        }
    }

    fn get_provider_key_status(&self, env_var: &str) -> (bool, String) {
        if let Ok(val) = std::env::var(env_var) {
            let clean = val.trim();
            if !clean.is_empty() {
                let tail: String = clean
                    .chars()
                    .rev()
                    .take(4)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                let head: String = clean.chars().take(4).collect();
                return (true, format!("{head}••••{tail}"));
            }
        }
        if let Ok(config) = super::load_config(&self.args) {
            let dotenv = super::setup::dotenv_path(&config);
            if let Ok(content) = std::fs::read_to_string(&dotenv) {
                for line in content.lines() {
                    let trimmed = line.trim();
                    if let Some(val) = trimmed
                        .strip_prefix(env_var)
                        .and_then(|rest| rest.trim_start().strip_prefix('='))
                    {
                        let clean = val.trim().trim_matches('"').trim_matches('\'');
                        if !clean.is_empty() {
                            let tail: String = clean
                                .chars()
                                .rev()
                                .take(4)
                                .collect::<Vec<_>>()
                                .into_iter()
                                .rev()
                                .collect();
                            let head: String = clean.chars().take(4).collect();
                            return (true, format!("{head}••••{tail}"));
                        }
                    }
                }
            }
        }
        (false, "NOT CONFIGURED".to_owned())
    }

    fn save_api_key(&mut self, env_name: &str, secret: &str) {
        let config = match super::load_config(&self.args) {
            Ok(cfg) => cfg,
            Err(error) => {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("error> {}", error.message));
                return;
            }
        };
        match super::setup::write_dotenv_var(&config, env_name, secret) {
            Ok(path) => {
                self.refresh_provider_telemetry();
                self.activity = TuiActivity::Success;
                let tail: String = secret
                    .chars()
                    .rev()
                    .take(4)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                let masked = format!("••••{tail}");
                self.push_message(format!(
                    "key> saved '{env_name}' ({masked}) to {}",
                    path.display()
                ));
                self.record_sparkline(2);

                let matched_provider = KEY_PROVIDER_PRESETS
                    .iter()
                    .find(|p| p.env_var.eq_ignore_ascii_case(env_name))
                    .map(|p| p.name)
                    .or_else(|| {
                        super::setup::PRESETS
                            .iter()
                            .find(|p| p.api_key_env.eq_ignore_ascii_case(env_name))
                            .map(|p| p.name)
                    });

                if let Some(prov) = matched_provider {
                    self.active_provider_label = prov.to_owned();
                    self.open_model_picker();
                    self.model_picker_query = format!("{prov}:").chars().collect();
                    self.push_message(format!(
                        "model> Key saved for '{prov}'! Please choose your model card from the picker below (use ↑/↓ and Enter):"
                    ));
                } else {
                    self.open_model_picker();
                    self.push_message(
                        "model> Key saved! Please select your model card from the picker below (use ↑/↓ and Enter):"
                    );
                }
            }
            Err(error) => {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("error> {}", error.message));
            }
        }
    }

    fn show_or_update_config(&mut self, rest: &str) {
        let tokens = rest.split_whitespace().collect::<Vec<_>>();
        if tokens.is_empty() || tokens[0].eq_ignore_ascii_case("show") {
            self.refresh_provider_telemetry();
            if let Ok(config) = super::load_config(&self.args) {
                let dotenv = super::setup::dotenv_path(&config);
                self.push_message(format!(
                    "config> file: {} · dotenv: {}",
                    config.config_path().display(),
                    dotenv.display()
                ));
                self.push_message(format!(
                    "config> model.provider: {} · model.default: {} · base_url: {}",
                    self.active_provider_label, self.active_model_label, self.active_base_url
                ));
                self.push_message(format!(
                    "config> api_key_env: {} ({}) · theme: {} · focus: {}",
                    self.active_api_key_env,
                    if self.credential_ready {
                        "ready"
                    } else {
                        "missing"
                    },
                    self.theme.name(),
                    self.focus_mode
                ));
                self.push_message(
                    "config> Tip: use '/config set model.provider <preset>' or '/config set model.default <provider:model>'",
                );
            }
            return;
        }
        if tokens[0].eq_ignore_ascii_case("set") {
            if tokens.len() < 3 {
                self.push_message(
                    "usage> /config set <model.provider|model.default|theme|focus|dock> <value>",
                );
                return;
            }
            let key = tokens[1].to_ascii_lowercase();
            let value = tokens[2..].join(" ");
            match key.as_str() {
                "model.provider" | "provider" => {
                    self.run_setup_preset(&value);
                }
                "model.default" | "model" => {
                    self.switch_model(&value);
                }
                "theme" => match TuiTheme::parse(Some(value.trim())) {
                    Ok(theme) => {
                        self.theme = theme;
                        self.push_message(format!("config> theme = {}", theme.name()));
                    }
                    Err(error) => {
                        self.push_message(format!("error> {}", error.message));
                    }
                },
                "focus" => {
                    self.focus_mode = matches!(
                        value.trim().to_ascii_lowercase().as_str(),
                        "true" | "1" | "on" | "yes"
                    );
                    self.sidebar_visible = !self.focus_mode;
                    self.push_message(format!("config> focus = {}", self.focus_mode));
                }
                "dock" => {
                    self.work_dock_open = matches!(
                        value.trim().to_ascii_lowercase().as_str(),
                        "true" | "1" | "on" | "yes"
                    );
                    self.push_message(format!("config> dock = {}", self.work_dock_open));
                }
                _ => {
                    self.push_message(
                        "usage> /config set <model.provider|model.default|theme|focus|dock> <value>",
                    );
                }
            }
            return;
        }
        self.push_message("usage> /config [show | set <key> <value>]");
    }

    fn show_tools_summary(&mut self) {
        self.push_message(
            "tools> Active Domain Harnesses: Coding, Research, Operations, Security, Data",
        );
        self.push_message(
            "tools> Core Coding Genes (13): /read /search /patch /verify /test /format /lint /build /status /diff /log /refs /review",
        );
        self.push_message(
            "tools> Workflow Genes (5): /audit (Daedalus) · /argus-review (Argus) · /debt (Ariadne) · /measure (Hephaestus) · /guide (Athena)",
        );
        self.push_message(
            "tools> Governance: Reference Monitor + Parliament + One-Shot Capability Permits",
        );
    }

    fn show_harness_summary(&mut self) {
        self.push_message(
            "harness> Harness² 8-Component Tree: c1:Prompt, c2:Guardrails, c3:Memory, c4:Skills, c5:Tools, c6:Scripts, c7:Subagents, c8:Plugins",
        );
        self.push_message(
            "harness> Engine: Propose-Probe-Compose (Parallel K-budget & Sequential recursive synthesis)",
        );
        self.push_message(
            "harness> CLI: 'pandora harness tree show|diff', 'pandora harness recursive run', 'pandora harness library list|inspect'",
        );
    }

    fn show_dsrs_summary(&mut self) {
        self.push_message(
            "dsrs> Declarative Structured Reasoning: Rust-native DSPy paradigm (Signatures, Predictors, CoT)",
        );
        self.push_message(
            "dsrs> Builtins: CodeReviewer, ReActModule, SqlSynthesizer | Automatic Chain-of-Thought prepending",
        );
        self.push_message(
            "dsrs> CLI: 'pandora dsrs show', 'pandora dsrs inspect <name>', 'pandora dsrs cot <name>'",
        );
    }

    fn show_gepa_summary(&mut self) {
        self.push_message(
            "gepa> Genetic-Pareto (GEPA) Optimizer: Reflective prompt & program evolution with Pareto frontier",
        );
        self.push_message(
            "gepa> Multi-Objective: 3 orthogonal axes (Pass Rate maximize, Token Cost minimize, Step Latency minimize)",
        );
        self.push_message("gepa> CLI: 'pandora gepa frontier', 'pandora gepa optimize'");
    }

    fn show_ladder_summary(&mut self) {
        self.push_message(
            "ladder> Optimization Ladder: L0 (Prompt) -> L1 (Memory) -> L2 (Workflow Graph) -> L3 (Harness Code) -> L4 (Meta-Optimizer) -> L5 (Harness+Weights)",
        );
        self.push_message(
            "ladder> Triad Failure Safeguards: Reward Hacking, Capability Collapse, Harness Drift",
        );
        self.push_message(
            "ladder> Darwin Safety Spine: Sandboxed modification, Immutable grader, Monotonic rollback, Compute capped",
        );
        self.push_message("ladder> CLI: 'pandora evolution ladder'");
    }

    fn show_genome_summary(&mut self) {
        self.push_message(
            "genome> Darwin Whole-Agent Genome: [System Prompt + Tool Bindings + Foundation Model + Hyperparameters]",
        );
        self.push_message(
            "genome> Natural selection over entire agents with Daytona sandbox isolation and monotonic rollback",
        );
        self.push_message("genome> CLI: 'pandora evolution genome [--step]'");
    }

    fn show_routing_card_summary(&mut self) {
        self.push_message(
            "routing> Darwin Task-Domain Routing Card: Empirically evolved Domain -> Pareto Champion mappings",
        );
        self.push_message(
            "routing> Multi-domain coverage (coding, reasoning, synthesis, data_analysis) with sample confidence",
        );
        self.push_message("routing> CLI: 'pandora evolution routing-card [--domains <list>]'");
    }

    fn show_lineage_summary(&mut self) {
        self.push_message(
            "lineage> Darwinian Mutation Lineage DAG: Organism candidates, parent edges, score deltas, and failure remediations",
        );
        self.push_message(
            "lineage> Interactive Visualizer: Standalone dependency-free HTML/SVG export",
        );
        self.push_message("lineage> CLI: 'pandora evolution lineage [--export-html <path>]'");
    }

    fn show_depth_summary(&mut self) {
        self.push_message(
            "depth> Meta^n Emergent Depth: Constructive N-th order meta-layer stacking from lower layer execution traces",
        );
        self.push_message(
            "depth> Fixed-Point Termination (Omega): Detects convergence attractor when M(P*) = P*",
        );
        self.push_message("depth> CLI: 'pandora evolution depth'");
    }

    fn show_prp_summary(&mut self) {
        self.push_message(
            "prp> Product Requirement Prompts (PRP): 4-level hierarchy (Phase > Milestone > Task > Subtask)",
        );
        self.push_message(
            "prp> 4-Level Validation Gates: Level 1 (Syntax) -> Level 2 (Unit) -> Level 3 (Integration) -> Level 4 (Receipt Check)",
        );
        self.push_message(
            "prp> CLI: 'pandora prp inspect', 'pandora prp scaffold', 'pandora prp validate'",
        );
    }

    fn run_setup_preset(&mut self, target: &str) {
        let mut args = Vec::new();
        for option in ["config", "data-dir", "workspace"] {
            if let Some(value) = self.args.value(option) {
                args.push(format!("--{option}"));
                args.push(value.to_owned());
            }
        }
        let tokens = target.split_whitespace().collect::<Vec<_>>();
        if tokens.is_empty() {
            self.push_message(
                "usage> /setup <ollama|openrouter|nous|deepseek|openai|anthropic|groq> [--model <id>]",
            );
            return;
        }
        if !tokens[0].starts_with("--") {
            args.push("--preset".to_owned());
            args.push(tokens[0].to_owned());
            for token in &tokens[1..] {
                args.push((*token).to_owned());
            }
        } else {
            for token in &tokens {
                args.push((*token).to_owned());
            }
        }
        match super::setup::execute(&args) {
            Ok(result) => {
                self.args.values.remove("model");
                self.args.values.remove("provider");
                self.refresh_provider_telemetry();
                self.activity = TuiActivity::Success;
                for line in result.human.lines() {
                    self.push_message(format!("setup> {}", line.trim()));
                }
            }
            Err(error) => {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("error> {}", error.message));
            }
        }
    }

    fn handle_branch_command(&mut self, rest: &str) {
        let mut tokens = match super::slash::split_interactive_line(rest) {
            Ok(tokens) => tokens,
            Err(err) => {
                self.push_message(format!("error> {}", err.message));
                return;
            }
        };
        if tokens.is_empty() {
            tokens.push("list".to_owned());
        }
        for option in ["config", "data-dir", "workspace"] {
            if let Some(value) = self.args.value(option)
                && !tokens.iter().any(|t| t == &format!("--{option}"))
            {
                tokens.push(format!("--{option}"));
                tokens.push(value.to_owned());
            }
        }
        match super::branch::execute(&tokens) {
            Ok(result) => {
                self.activity = TuiActivity::Success;
                for line in result.human.lines() {
                    self.push_message(format!("branch> {line}"));
                }
                self.record_sparkline(3);
            }
            Err(error) => {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("error> {}", clean_text(&error.message)));
            }
        }
    }

    fn handle_pr_command(&mut self, rest: &str) {
        let mut tokens = match super::slash::split_interactive_line(rest) {
            Ok(tokens) => tokens,
            Err(err) => {
                self.push_message(format!("error> {}", err.message));
                return;
            }
        };
        if tokens.is_empty() {
            self.push_message("pr> Isolated Worktree Pull Request Lifecycle:");
            self.push_message("  Usage: /pr <create|status> [options]");
            self.push_message("  Examples:");
            self.push_message("    /pr create --base main --title \"Autonomous Goal PR\"");
            self.push_message("    /pr status");
            return;
        }
        for option in ["config", "data-dir", "workspace"] {
            if let Some(value) = self.args.value(option)
                && !tokens.iter().any(|t| t == &format!("--{option}"))
            {
                tokens.push(format!("--{option}"));
                tokens.push(value.to_owned());
            }
        }
        match super::pr::execute(&tokens) {
            Ok(result) => {
                self.activity = TuiActivity::Success;
                for line in result.human.lines() {
                    self.push_message(format!("pr> {line}"));
                }
                self.record_sparkline(3);
            }
            Err(error) => {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("error> {}", clean_text(&error.message)));
            }
        }
    }

    fn show_kanban(&mut self) {
        self.activity = TuiActivity::Working;
        let mut args = vec!["board".to_owned()];
        for option in ["config", "data-dir", "workspace"] {
            if let Some(value) = self.args.value(option) {
                args.push(format!("--{option}"));
                args.push(value.to_owned());
            }
        }
        match super::kanban::execute(&args) {
            Ok(result) => {
                self.activity = TuiActivity::Success;
                self.apply_kanban_data(&result.data);
                let total = self.kanban_snapshot.todo.len()
                    + self.kanban_snapshot.in_progress.len()
                    + self.kanban_snapshot.blocked.len()
                    + self.kanban_snapshot.done.len();
                self.push_message(format!(
                    "kanban> board '{}' · {} task(s) (todo: {}, in_progress: {}, blocked: {}, done: {})",
                    self.kanban_snapshot.board_id,
                    total,
                    self.kanban_snapshot.todo.len(),
                    self.kanban_snapshot.in_progress.len(),
                    self.kanban_snapshot.blocked.len(),
                    self.kanban_snapshot.done.len(),
                ));
                self.record_sparkline(3);
            }
            Err(error) => {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("error> {}", clean_text(&error.message)));
            }
        }
    }

    fn refresh_kanban_silent(&mut self) {
        let mut args = vec!["board".to_owned()];
        for option in ["config", "data-dir", "workspace"] {
            if let Some(value) = self.args.value(option) {
                args.push(format!("--{option}"));
                args.push(value.to_owned());
            }
        }
        if let Ok(result) = super::kanban::execute(&args) {
            self.apply_kanban_data(&result.data);
        }
    }

    fn apply_kanban_data(&mut self, data: &Value) {
        let board_id = data
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("default")
            .to_owned();
        let mut todo = Vec::new();
        let mut in_progress = Vec::new();
        let mut blocked = Vec::new();
        let mut done = Vec::new();

        if let Some(tasks) = data.get("tasks").and_then(Value::as_array) {
            for task in tasks.iter().take(64) {
                let id = task.get("id").and_then(Value::as_str).unwrap_or("task");
                let title = task
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("untitled");
                let priority = task.get("priority").and_then(Value::as_u64).unwrap_or(3);
                let status = task
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("todo")
                    .to_ascii_lowercase();
                let worker = task
                    .get("assigned_worker")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let label = if worker.is_empty() {
                    format!("[P{priority}] {id}: {title}")
                } else {
                    format!("[P{priority}] {id}: {title} (@{worker})")
                };
                match status.as_str() {
                    "in_progress" | "inprogress" | "running" => in_progress.push(label),
                    "blocked" | "review" | "failed" => blocked.push(label),
                    "done" | "completed" => done.push(label),
                    _ => todo.push(label),
                }
            }
        }

        self.kanban_snapshot = KanbanSnapshot {
            board_id,
            todo,
            in_progress,
            blocked,
            done,
        };
    }

    fn show_packages(&mut self) {
        self.activity = TuiActivity::Working;
        let mut args = vec!["list".to_owned()];
        for option in ["config", "data-dir", "workspace"] {
            if let Some(value) = self.args.value(option) {
                args.push(format!("--{option}"));
                args.push(value.to_owned());
            }
        }
        match super::package::execute(&args) {
            Ok(result) => {
                self.activity = TuiActivity::Success;
                let packages = result
                    .data
                    .get("packages")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                self.packages_cache.clear();
                if packages.is_empty() {
                    self.push_message("packages> none admitted locally");
                    return;
                }
                let total = packages.len();
                for package in packages.iter().take(50) {
                    let id = package
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown");
                    let version = package
                        .get("version")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown");
                    let kind = package
                        .get("kind")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown");
                    let state = package
                        .get("activation")
                        .and_then(|activation| activation.get("state"))
                        .and_then(Value::as_str)
                        .unwrap_or("disabled");
                    let formatted =
                        format!("package> {id}@{version} · {kind} · {state} · authority none");
                    self.packages_cache
                        .push(format!("{id}@{version} ({kind}) [{state}]"));
                    self.push_message(formatted);
                }
                if total > 50 {
                    self.push_message(format!(
                        "packages> showing 50 of {total}; use the JSON CLI for the full list"
                    ));
                }
            }
            Err(error) => {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("error> {}", clean_text(&error.message)));
            }
        }
    }

    fn show_distribution(&mut self) {
        self.activity = TuiActivity::Working;
        let mut args = vec!["cache".to_owned(), "list".to_owned()];
        for option in ["config", "data-dir", "workspace"] {
            if let Some(value) = self.args.value(option) {
                args.push(format!("--{option}"));
                args.push(value.to_owned());
            }
        }
        match super::package::execute(&args) {
            Ok(result) => {
                self.activity = TuiActivity::Success;
                let packages = result
                    .data
                    .get("packages")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                self.distribution_cache.clear();
                if packages.is_empty() {
                    self.push_message("distribution> no verified downloads cached");
                    return;
                }
                let total = packages.len();
                for package in packages.iter().take(50) {
                    let id = package
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown");
                    let version = package
                        .get("version")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown");
                    let kind = package
                        .get("kind")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown");
                    let state = package
                        .get("state")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown");
                    let verification = package
                        .get("trust")
                        .and_then(|trust| trust.get("verification"))
                        .and_then(Value::as_str)
                        .unwrap_or("failed_closed");
                    let publisher = package
                        .get("publisher")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown");
                    let key_id = package
                        .get("publisher_key_id")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown");
                    let digest = package
                        .get("artifact_digest")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown");
                    self.distribution_cache.push(format!(
                        "{id}@{version} · {verification} · {publisher}/{key_id}"
                    ));
                    self.push_message(format!(
                        "distribution> {id}@{version} · {kind} · {state} · {verification} · publisher {publisher}/{key_id} · {digest} · authority none"
                    ));
                }
                if total > 50 {
                    self.push_message(format!(
                        "distribution> showing 50 of {total}; use package cache list --json for the full evidence"
                    ));
                }
                self.push_message(
                    "distribution> admission, enablement, and effect authority always require separate commands",
                );
            }
            Err(error) => {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("error> {}", clean_text(&error.message)));
            }
        }
    }

    fn show_evolution_rollout(&mut self, proposal_id: &str) {
        if proposal_id.is_empty() || proposal_id.chars().any(char::is_whitespace) {
            self.push_message("usage> /rollout <proposal-id>");
            return;
        }
        self.activity = TuiActivity::Working;
        let mut args = vec![
            "inspect".to_owned(),
            "--id".to_owned(),
            proposal_id.to_owned(),
        ];
        for option in ["config", "data-dir"] {
            if let Some(value) = self.args.value(option) {
                args.push(format!("--{option}"));
                args.push(value.to_owned());
            }
        }
        match super::evolution::execute(&args) {
            Ok(result) => {
                self.activity = TuiActivity::Success;
                let Some(rollout) = result.data.get("rollout").filter(|value| !value.is_null())
                else {
                    self.push_message(format!(
                        "rollout> {proposal_id}: not configured; legacy canary gate remains"
                    ));
                    return;
                };
                let stage = rollout
                    .get("current_stage")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                let status = rollout
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                let channel = rollout
                    .pointer("/binding/channel")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                let transitions = rollout
                    .get("transitions")
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
                let scorecards = rollout
                    .get("scorecards")
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
                self.push_message(format!(
                    "rollout> {proposal_id}: {channel} · {stage} · {status} · {scorecards} scorecard(s) · {transitions} evidence event(s)"
                ));
                if let Some(limits) =
                    rollout
                        .get("limits")
                        .and_then(Value::as_array)
                        .and_then(|limits| {
                            limits.iter().find(|limits| {
                                limits.get("stage").and_then(Value::as_str) == Some(stage)
                            })
                        })
                {
                    self.push_message(format!(
                        "rollout> limits: cost≤{}μ duration≤{}s failures≤{} quality≥{} p95≤{}ms stability≥{}",
                        limits.get("max_cost_micros").and_then(Value::as_u64).unwrap_or(0),
                        limits.get("max_duration_seconds").and_then(Value::as_u64).unwrap_or(0),
                        limits.get("max_failure_count").and_then(Value::as_u64).unwrap_or(0),
                        limits.get("min_quality_score").and_then(Value::as_u64).unwrap_or(0),
                        limits.get("max_p95_latency_millis").and_then(Value::as_u64).unwrap_or(0),
                        limits.get("min_stability_score").and_then(Value::as_u64).unwrap_or(0),
                    ));
                }
                let approval = rollout
                    .get("pending_approval")
                    .filter(|value| !value.is_null())
                    .and_then(|approval| approval.get("approver"))
                    .and_then(Value::as_str)
                    .unwrap_or("none");
                self.push_message(format!("rollout> pending human approval: {approval}"));
            }
            Err(error) => {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("rollout> {}", error.message));
            }
        }
    }

    fn show_fleet_health(&mut self) {
        self.activity = TuiActivity::Working;
        let mut args = vec!["dashboard".to_owned()];
        for option in ["config", "data-dir"] {
            if let Some(value) = self.args.value(option) {
                args.push(format!("--{option}"));
                args.push(value.to_owned());
            }
        }
        match super::fleet::execute(&args) {
            Ok(result) => {
                self.activity = TuiActivity::Success;
                self.apply_fleet_data(&result.data);
                let health = &result.data["health"];
                let jobs = &result.data["queue"]["jobs"];
                let orchestrations = &result.data["queue"]["orchestrations"];
                let leases = &result.data["fleet"]["leases"];
                let budgets = &result.data["aggregate_budgets"];
                let ceiling = &budgets["ceiling"];
                let reserved = &budgets["reserved"];
                let consumed = &budgets["consumed"];
                let remaining = &budgets["remaining"];
                self.push_message(format!(
                    "fleet> {} · {} ready nodes · {} running supervisors · {} stale supervisors",
                    health["status"].as_str().unwrap_or("unknown"),
                    health["ready_nodes"].as_u64().unwrap_or_default(),
                    health["running_supervisors"].as_u64().unwrap_or_default(),
                    health["stale_supervisors"].as_u64().unwrap_or_default(),
                ));
                self.push_message(format!(
                    "queue> jobs {} queued / {} running · orchestrations {} queued / {} running · {} active leases",
                    jobs["queued"].as_u64().unwrap_or_default(),
                    jobs["running"].as_u64().unwrap_or_default(),
                    orchestrations["queued"].as_u64().unwrap_or_default(),
                    orchestrations["running"].as_u64().unwrap_or_default(),
                    leases["by_state"]["active"].as_u64().unwrap_or_default(),
                ));
                let cost = consumed["cost_micros"]
                    .as_u64()
                    .map_or_else(|| "unknown".to_owned(), |value| value.to_string());
                self.push_message(format!(
                    "budget> {} governed run(s) · tokens {} consumed / {} reserved / {} remaining / {} ceiling · tools {} / {} / {} / {} · actual cost {cost} micros ({} unknown receipt(s)); prompts, outputs, credentials, and hidden reasoning are excluded",
                    budgets["run_count"].as_u64().unwrap_or_default(),
                    consumed["tokens"].as_u64().unwrap_or_default(),
                    reserved["tokens"].as_u64().unwrap_or_default(),
                    remaining["tokens"].as_u64().unwrap_or_default(),
                    ceiling["tokens"].as_u64().unwrap_or_default(),
                    consumed["tools"].as_u64().unwrap_or_default(),
                    reserved["tools"].as_u64().unwrap_or_default(),
                    remaining["tools"].as_u64().unwrap_or_default(),
                    ceiling["tools"].as_u64().unwrap_or_default(),
                    consumed["unknown_cost_receipts"].as_u64().unwrap_or_default(),
                ));
                self.record_sparkline(4);
            }
            Err(error) => {
                self.activity = TuiActivity::Failure;
                self.push_message(format!("error> {}", clean_text(&error.message)));
            }
        }
    }

    fn refresh_fleet_silent(&mut self) {
        let mut args = vec!["dashboard".to_owned()];
        for option in ["config", "data-dir"] {
            if let Some(value) = self.args.value(option) {
                args.push(format!("--{option}"));
                args.push(value.to_owned());
            }
        }
        if let Ok(result) = super::fleet::execute(&args) {
            self.apply_fleet_data(&result.data);
        }
    }

    fn apply_fleet_data(&mut self, data: &Value) {
        let health = &data["health"];
        let jobs = &data["queue"]["jobs"];
        let orchestrations = &data["queue"]["orchestrations"];
        let leases = &data["fleet"]["leases"];
        let budgets = &data["aggregate_budgets"];
        let ceiling = &budgets["ceiling"];
        let consumed = &budgets["consumed"];
        let cost_display = consumed["cost_micros"]
            .as_u64()
            .map_or_else(|| "unknown".to_owned(), |value| value.to_string());

        self.fleet_snapshot = FleetSnapshot {
            status: health["status"].as_str().unwrap_or("idle").to_owned(),
            ready_nodes: health["ready_nodes"].as_u64().unwrap_or_default(),
            running_supervisors: health["running_supervisors"].as_u64().unwrap_or_default(),
            stale_supervisors: health["stale_supervisors"].as_u64().unwrap_or_default(),
            jobs_queued: jobs["queued"].as_u64().unwrap_or_default(),
            jobs_running: jobs["running"].as_u64().unwrap_or_default(),
            orchestrations_queued: orchestrations["queued"].as_u64().unwrap_or_default(),
            orchestrations_running: orchestrations["running"].as_u64().unwrap_or_default(),
            active_leases: leases["by_state"]["active"].as_u64().unwrap_or_default(),
            run_count: budgets["run_count"].as_u64().unwrap_or_default(),
            tokens_consumed: consumed["tokens"].as_u64().unwrap_or_default(),
            tokens_ceiling: ceiling["tokens"].as_u64().unwrap_or_default(),
            cost_display,
        };
    }

    fn run_task(&mut self, task: String) {
        self.run_task_with_approval(task, None);
    }

    fn run_task_with_approval(&mut self, task: String, approval_id: Option<&str>) {
        if approval_id.is_none()
            && let Some(pending) = self.pending.take()
        {
            let _ = super::approval::execute(&self.approval_args(&pending.approval_id, false));
            self.push_message(format!(
                "approval> pending approval {} discarded (superseded by new instruction)",
                pending.approval_id
            ));
        }
        self.push_message(format!("you> {task}"));
        let message_index = self.push_message("pandora> working...");
        self.activity = TuiActivity::Working;
        let started = std::time::Instant::now();
        let effective_task = if let Some(ref persona) = self.active_persona {
            format!("[Role / Persona: {persona}]\n{task}")
        } else {
            task.clone()
        };
        let effective_task = if !self.steer_pending_guidance.is_empty() {
            let mut guidance_block = String::new();
            for g in self.steer_pending_guidance.drain(..) {
                guidance_block.push_str(&format!("{g}\n"));
            }
            format!("{guidance_block}\n{effective_task}")
        } else {
            effective_task
        };
        let args = self.run_args(&effective_task, approval_id);
        let control_ref = Arc::clone(&self.steer_control);
        match super::run::execute_with_control(&args, Some(control_ref.as_ref())) {
            Ok(result) => {
                self.last_turn_ms = Some(started.elapsed().as_millis());
                self.activity = TuiActivity::Success;
                update_session(&mut self.session_id, result.data.get("session_id"));
                let output = result
                    .data
                    .get("output")
                    .and_then(Value::as_str)
                    .unwrap_or(&result.human);
                self.messages[message_index] = format!("pandora> {}", clean_text(output));
                let weight = (output.len() as u64 / 64).clamp(2, 12);
                self.record_sparkline(weight);
            }
            Err(error) => {
                self.last_turn_ms = Some(started.elapsed().as_millis());
                if error.code == "agent_controlled_stop" {
                    self.activity = TuiActivity::Idle;
                    update_session(&mut self.session_id, error.details.get("session_id"));
                    self.messages[message_index] =
                        format!("pandora> task stopped: {}", clean_text(&error.message));
                    self.push_message(format!(
                        "steer> execution cleanly stopped; transcript preserved (session: {})",
                        self.session_id.as_deref().unwrap_or("none")
                    ));
                } else {
                    self.activity = TuiActivity::Failure;
                    update_session(&mut self.session_id, error.details.get("session_id"));
                    self.messages[message_index] = format!("error> {}", clean_text(&error.message));
                    if let Some(approval_id) =
                        error.details.get("approval_id").and_then(Value::as_str)
                    {
                        self.activity = TuiActivity::Waiting;
                        self.messages[message_index]
                            .push_str(&format!(" (approval: {approval_id})"));
                        self.pending = Some(PendingTask {
                            invocation: PendingInvocation::Agent(task),
                            approval_id: approval_id.to_owned(),
                        });
                        self.push_message("approval> Action required: Type /approve (or press Ctrl+Y / type 'y') to allow, or /deny (Ctrl+N / 'n') to reject");
                    } else if error.message.contains("has a pending approval")
                        || error.message.contains("already resolved or consumed")
                    {
                        self.push_message("hint> Type /new to start a fresh clean session");
                    }
                }
                self.record_sparkline(5);
            }
        }
        self.turns = self.turns.saturating_add(1);
    }

    fn run_slash(&mut self, line: String, approval_id: Option<&str>) {
        if approval_id.is_none()
            && let Some(pending) = self.pending.take()
        {
            let _ = super::approval::execute(&self.approval_args(&pending.approval_id, false));
            self.push_message(format!(
                "approval> pending approval {} discarded (superseded by new instruction)",
                pending.approval_id
            ));
        }
        self.push_message(format!("you> {line}"));
        let message_index = self.push_message("pandora> working...");
        self.activity = TuiActivity::Working;
        let started = std::time::Instant::now();
        let mode = if self.mode_explicit {
            Some(self.governance_mode.as_str())
        } else {
            self.args
                .value("mode")
                .or_else(|| self.args.value("permission"))
        };
        let provider = if self.active_provider_label != "unconfigured"
            && !self.active_provider_label.is_empty()
        {
            Some(self.active_provider_label.as_str())
        } else {
            None
        };
        let model = if self.active_model_label != "default"
            && self.active_model_label != "unconfigured"
            && !self.active_model_label.is_empty()
        {
            Some(self.active_model_label.as_str())
        } else {
            None
        };
        match slash::execute_interactive(
            &line,
            &self.args,
            self.session_id.as_deref(),
            approval_id,
            mode,
            provider,
            model,
        ) {
            Ok(result) => {
                self.last_turn_ms = Some(started.elapsed().as_millis());
                self.activity = TuiActivity::Success;
                update_session(&mut self.session_id, result.data.get("session_id"));
                let output = result
                    .data
                    .get("output")
                    .and_then(Value::as_str)
                    .unwrap_or(&result.human);
                self.messages[message_index] = format!("pandora> {}", clean_text(output));
                let weight = (output.len() as u64 / 64).clamp(2, 10);
                self.record_sparkline(weight);
            }
            Err(error) => {
                self.last_turn_ms = Some(started.elapsed().as_millis());
                self.activity = TuiActivity::Failure;
                update_session(&mut self.session_id, error.details.get("session_id"));
                self.messages[message_index] = format!("error> {}", clean_text(&error.message));
                if let Some(approval_id) = error.details.get("approval_id").and_then(Value::as_str)
                {
                    self.activity = TuiActivity::Waiting;
                    self.messages[message_index].push_str(&format!(" (approval: {approval_id})"));
                    self.pending = Some(PendingTask {
                        invocation: PendingInvocation::Slash(line),
                        approval_id: approval_id.to_owned(),
                    });
                }
                self.record_sparkline(4);
            }
        }
        self.turns = self.turns.saturating_add(1);
    }

    fn resolve_pending(&mut self, allow: bool) {
        let Some(pending) = self.pending.take() else {
            self.push_message("approval> no pending approval");
            return;
        };
        let PendingTask {
            invocation,
            approval_id,
        } = pending;
        let approval_args = self.approval_args(&approval_id, allow);
        match super::approval::execute(&approval_args) {
            Ok(result) => {
                self.push_message(format!("approval> {}", result.human));
                if allow {
                    match invocation {
                        PendingInvocation::Agent(task) => {
                            self.run_task_with_approval(task, Some(&approval_id));
                        }
                        PendingInvocation::Slash(line) => {
                            self.run_slash(line, Some(&approval_id));
                        }
                    }
                } else {
                    self.activity = TuiActivity::Failure;
                }
            }
            Err(error) => {
                self.activity = TuiActivity::Waiting;
                self.push_message(format!("error> {}", error.message));
                self.pending = Some(PendingTask {
                    invocation,
                    approval_id,
                });
            }
        }
    }

    fn push_message(&mut self, message: impl Into<String>) -> usize {
        self.messages.push(clean_text(&message.into()));
        let excess = self.messages.len().saturating_sub(MAX_TUI_MESSAGES);
        if excess > 0 {
            self.messages.drain(..excess);
        }
        self.messages.len().saturating_sub(1)
    }

    fn remember_history(&mut self, line: &str) {
        if self.history.len() >= MAX_TUI_HISTORY {
            self.history.remove(0);
        }
        self.history.push(line.to_owned());
    }

    fn approval_args(&self, approval_id: &str, allow: bool) -> Vec<String> {
        let mut args = vec![
            "resolve".to_owned(),
            approval_id.to_owned(),
            if allow {
                "--allow".to_owned()
            } else {
                "--deny".to_owned()
            },
        ];
        for name in ["config", "data-dir", "workspace"] {
            if let Some(value) = self.args.value(name) {
                args.push(format!("--{name}"));
                args.push(value.to_owned());
            }
        }
        args
    }

    fn run_args(&self, task: &str, approval_id: Option<&str>) -> Vec<String> {
        let mut args = vec!["--agent".to_owned()];
        if self.args.has_flag("trusted-process") {
            args.push("--trusted-process".to_owned());
        }
        for name in [
            "config",
            "data-dir",
            "workspace",
            "provider",
            "model",
            "max-turns",
            "max-tools",
            "tool-profile",
            "tools",
        ] {
            if let Some(value) = self.args.value(name) {
                args.push(format!("--{name}"));
                args.push(value.to_owned());
            }
        }
        if let Some(session_id) = self.session_id.as_deref() {
            args.push("--session".to_owned());
            args.push(session_id.to_owned());
        }
        if let Some(approval_id) = approval_id {
            args.push("--approval".to_owned());
            args.push(approval_id.to_owned());
        }
        if self.mode_explicit {
            args.push("--mode".to_owned());
            args.push(self.governance_mode.as_str().to_owned());
        }
        args.push(task.to_owned());
        args
    }

    fn previous_history(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let index = self
            .history_index
            .map_or(self.history.len() - 1, |index| index.saturating_sub(1));
        self.history_index = Some(index);
        self.input = self.history[index].chars().collect();
        self.cursor = self.input.len();
    }

    fn next_history(&mut self) {
        let Some(index) = self.history_index else {
            return;
        };
        if index + 1 >= self.history.len() {
            self.history_index = None;
            self.input.clear();
            self.cursor = 0;
            return;
        }
        let next = index + 1;
        self.history_index = Some(next);
        self.input = self.history[next].chars().collect();
        self.cursor = self.input.len();
    }

    fn render(&self, frame: &mut Frame) {
        let area = frame.area();
        self.last_area.set(area);
        let wide_mode =
            area.width >= WIDE_LAYOUT_MIN_WIDTH && area.height >= WIDE_LAYOUT_MIN_HEIGHT;

        if !wide_mode {
            self.render_compact(frame, area);
            if self.steer_modal_open {
                self.render_steer_modal(frame, area);
            } else if self.palette_open {
                self.render_palette_modal(frame, area);
            } else if self.model_picker_open {
                self.render_model_picker_modal(frame, area);
            } else if self.key_modal_open {
                self.render_key_modal(frame, area);
            } else if self.diagnostics_modal_open {
                self.render_diagnostics_modal(frame, area);
            }
            if self.theme != TuiTheme::Mono {
                super::tui_backdrop::apply_backdrop(
                    frame.buffer_mut(),
                    area,
                    self.backdrop_mode,
                    self.theme == TuiTheme::Light,
                );
            }
            return;
        }

        let sections = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),
                Constraint::Min(8),
                Constraint::Length(1),
                Constraint::Length(3),
            ])
            .split(area);

        self.render_top_bar(frame, sections[0]);

        match self.active_tab {
            TuiTab::Console => self.render_console_workspace(frame, sections[1]),
            TuiTab::Kanban => self.render_kanban_workspace(frame, sections[1]),
            TuiTab::Memory => self.render_memory_workspace(frame, sections[1]),
            TuiTab::Governance => self.render_governance_workspace(frame, sections[1]),
        }

        self.render_status_bar(frame, sections[2]);
        self.render_input_box(frame, sections[3]);
        self.render_autocomplete_popup(frame, sections[1], sections[3]);

        if self.steer_modal_open {
            self.render_steer_modal(frame, area);
        } else if self.palette_open {
            self.render_palette_modal(frame, area);
        } else if self.model_picker_open {
            self.render_model_picker_modal(frame, area);
        } else if self.key_modal_open {
            self.render_key_modal(frame, area);
        } else if self.skills_modal_open {
            self.render_skills_modal(frame, area);
        } else if self.diagnostics_modal_open {
            self.render_diagnostics_modal(frame, area);
        }

        if self.theme != TuiTheme::Mono {
            super::tui_backdrop::apply_backdrop(
                frame.buffer_mut(),
                area,
                self.backdrop_mode,
                self.theme == TuiTheme::Light,
            );
        }
    }

    fn render_compact(&self, frame: &mut Frame, area: Rect) {
        self.last_area.set(area);
        let sections = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(2),
                Constraint::Min(3),
                Constraint::Length(1),
                Constraint::Length(3),
            ])
            .split(area);

        let header = Paragraph::new(vec![
            Line::from(Span::styled("PANDORA TUI", self.theme.title())),
            Line::from(Span::styled(
                "Governed execution · Ctrl-C/Esc exits · /help for commands",
                self.theme.muted(),
            )),
        ]);
        frame.render_widget(header, sections[0]);

        self.render_transcript_pane(frame, sections[1]);
        self.render_status_bar(frame, sections[2]);
        self.render_input_box(frame, sections[3]);
    }

    fn render_top_bar(&self, frame: &mut Frame, area: Rect) {
        let block = Block::default()
            .borders(Borders::BOTTOM)
            .border_style(self.theme.border());
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(1), Constraint::Length(1)])
            .split(inner);

        let version = format!(" v{}", env!("CARGO_PKG_VERSION"));
        let model = format!(
            "{}:{} ",
            self.active_provider_label, self.active_model_label
        );
        let mut brand_spans = vec![
            Span::styled(" ◆ ", self.theme.accent()),
            Span::styled(
                "PANDORA TUI // SUNLESS",
                self.theme.title().add_modifier(Modifier::BOLD),
            ),
            Span::styled(version, self.theme.muted()),
        ];
        if rows[0].width >= 88 {
            brand_spans.push(Span::styled(
                "  [F1 Help] [F2 Model] [/keys] [/skills] [F6 S1/S2]",
                self.theme.muted(),
            ));
        }
        let total_chars: usize = brand_spans
            .iter()
            .map(|s| s.content.chars().count())
            .sum::<usize>()
            + model.chars().count();
        let gap = usize::from(rows[0].width)
            .saturating_sub(total_chars)
            .max(1);
        brand_spans.push(Span::raw(" ".repeat(gap)));
        brand_spans.push(Span::styled(model, self.theme.warning()));
        frame.render_widget(Paragraph::new(Line::from(brand_spans)), rows[0]);

        let tab_row_split = if rows[1].width >= 130 {
            Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Min(80), Constraint::Length(48)])
                .split(rows[1])
        } else if rows[1].width >= 80 {
            Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Min(80), Constraint::Length(30)])
                .split(rows[1])
        } else {
            Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(100), Constraint::Length(0)])
                .split(rows[1])
        };

        let tab_titles = TuiTab::ALL
            .iter()
            .map(|tab| Line::from(tab.title()))
            .collect::<Vec<_>>();
        let tabs = Tabs::new(tab_titles)
            .select(self.active_tab.index())
            .style(self.theme.muted())
            .highlight_style(self.theme.title().add_modifier(Modifier::UNDERLINED))
            .divider("·")
            .padding("  ", "  ");
        frame.render_widget(tabs, tab_row_split[0]);

        if tab_row_split[1].width >= 20 {
            let active_skills_count = self.active_skills.iter().filter(|s| s.enabled).count();
            let cred_badge = if self.credential_ready {
                Span::styled(" [🔑 Ready] ", self.theme.prompt())
            } else {
                Span::styled(" [⚠️ Keys Missing] ", self.theme.warning())
            };
            let skills_badge = Span::styled(
                format!("⚡ {} Skills Active ", active_skills_count),
                self.theme.accent(),
            );
            let diag_badge = {
                let snap = self
                    .diagnostics_snapshot
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                if snap.total_errors > 0 {
                    Span::styled(
                        format!("[🔴 {} Err] ", snap.total_errors),
                        self.theme.error(),
                    )
                } else if snap.total_warnings > 0 {
                    Span::styled(
                        format!("[⚠️ {} Warn] ", snap.total_warnings),
                        self.theme.warning(),
                    )
                } else {
                    Span::styled("[✓ Clean] ", self.theme.prompt())
                }
            };
            let badges_line = if tab_row_split[1].width >= 40 {
                Line::from(vec![cred_badge, skills_badge, diag_badge])
            } else {
                Line::from(vec![cred_badge, diag_badge])
            };
            frame.render_widget(
                Paragraph::new(badges_line).alignment(ratatui::layout::Alignment::Right),
                tab_row_split[1],
            );
        }
    }

    fn render_console_workspace(&self, frame: &mut Frame, area: Rect) {
        let workspace_area = if self.centered_layout && area.width >= 100 {
            let pad = (area.width.saturating_sub(96)) / 2;
            Rect::new(
                area.x.saturating_add(pad),
                area.y,
                area.width.saturating_sub(pad.saturating_mul(2)),
                area.height,
            )
        } else {
            area
        };

        let main_area = if self.work_dock_open && workspace_area.height >= 12 {
            let split = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(6), Constraint::Length(5)])
                .split(workspace_area);
            self.render_work_dock(frame, split[1]);
            split[0]
        } else {
            workspace_area
        };

        let transcript_and_cards = |this: &Self, f: &mut Frame, target: Rect| {
            let show_cards = (this.todo_card_open || this.info_card_open) && target.height >= 10;
            if show_cards {
                let split = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([Constraint::Length(4), Constraint::Min(5)])
                    .split(target);
                this.render_pinned_cards(f, split[0]);
                this.render_transcript_pane(f, split[1]);
            } else {
                this.render_transcript_pane(f, target);
            }
        };

        if !self.sidebar_visible {
            transcript_and_cards(self, frame, main_area);
            return;
        }
        let panes = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(68), Constraint::Percentage(32)])
            .split(main_area);

        transcript_and_cards(self, frame, panes[0]);
        self.render_telemetry_sidebar(frame, panes[1]);
    }

    fn render_pinned_cards(&self, frame: &mut Frame, area: Rect) {
        let f = &self.fleet_snapshot;
        let lane_dots: String = self
            .kanban_snapshot
            .in_progress
            .iter()
            .map(|_| "◉")
            .chain(self.kanban_snapshot.todo.iter().map(|_| "○"))
            .chain(self.kanban_snapshot.blocked.iter().map(|_| "⚠"))
            .chain(self.kanban_snapshot.done.iter().map(|_| "✔"))
            .take(16)
            .collect::<Vec<_>>()
            .join(" ");
        let dots_display = if lane_dots.is_empty() {
            "none".to_owned()
        } else {
            lane_dots
        };
        let cache_state = if self.turns > 0 && self.session_id.is_some() {
            "warm"
        } else {
            "cold"
        };
        let lines = vec![
            Line::from(vec![
                Span::styled(" ◆ Todo Lanes: ", self.theme.title()),
                Span::raw(format!(
                    "{dots_display} · board '{}' ({} active, {} todo, {} blocked, {} done)",
                    self.kanban_snapshot.board_id,
                    self.kanban_snapshot.in_progress.len(),
                    self.kanban_snapshot.todo.len(),
                    self.kanban_snapshot.blocked.len(),
                    self.kanban_snapshot.done.len()
                )),
            ]),
            Line::from(vec![
                Span::styled(" ◆ Session & Usage: ", self.theme.prompt()),
                Span::raw(format!(
                    "{}:{} (effort: {}) · branch: {} · cache: {cache_state} · tokens: {}/{} · cost: {}μ",
                    self.active_provider_label,
                    self.active_model_label,
                    self.effort.name(),
                    self.git_branch,
                    f.tokens_consumed,
                    f.tokens_ceiling,
                    f.cost_display
                )),
            ]),
        ];
        let card = Paragraph::new(lines).block(
            Block::default()
                .title(" Pinned Session Cards (Alt+X Todos · Alt+I Info) ")
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(self.theme.accent()),
        );
        frame.render_widget(card, area);
    }

    fn render_work_dock(&self, frame: &mut Frame, area: Rect) {
        let f = &self.fleet_snapshot;
        let cred_badge = if self.credential_ready {
            "✓ key ready"
        } else {
            "⚠ key missing (/key)"
        };
        let cache_state = if self.turns > 0 && self.session_id.is_some() {
            "cache: warm"
        } else {
            "cache: cold"
        };
        let dock_lines = vec![
            Line::from(vec![
                Span::styled(" ◆ Model & Key:  ", self.theme.title()),
                Span::raw(format!(
                    "{}:{} ({}) · {} · {} · branch {}",
                    self.active_provider_label,
                    self.active_model_label,
                    self.active_api_key_env,
                    cred_badge,
                    cache_state,
                    self.git_branch
                )),
            ]),
            Line::from(vec![
                Span::styled(" ◆ Fleet & Jobs: ", self.theme.prompt()),
                Span::raw(format!(
                    "status {} · jobs {} running / {} queued · orchestrations {} running · {} supervisors",
                    f.status,
                    f.jobs_running,
                    f.jobs_queued,
                    f.orchestrations_running,
                    f.running_supervisors
                )),
            ]),
            Line::from(vec![
                Span::styled(" ◆ Active Board: ", self.theme.accent()),
                Span::raw(format!(
                    "'{}' — {} in_progress · {} todo · {} blocked · {} done",
                    self.kanban_snapshot.board_id,
                    self.kanban_snapshot.in_progress.len(),
                    self.kanban_snapshot.todo.len(),
                    self.kanban_snapshot.blocked.len(),
                    self.kanban_snapshot.done.len()
                )),
            ]),
        ];
        let dock = Paragraph::new(dock_lines).block(
            Block::default()
                .title(" Pandora Live Work Dock (Ctrl+T or /dock to toggle) ")
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(self.theme.border()),
        );
        frame.render_widget(dock, area);
    }

    fn welcome_lines(&self, width: usize) -> Vec<Line<'static>> {
        let rule = "─".repeat(width.saturating_sub(2).min(72));
        let label = |name: &str| Span::styled(format!("  {name:<10}"), self.theme.muted());
        let workspace = std::env::current_dir()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|_| ".".to_owned());
        let session = self
            .session_id
            .clone()
            .unwrap_or_else(|| "not started".to_owned());
        vec![
            Line::from(vec![
                Span::styled("  ◆ ", self.theme.accent()),
                Span::styled("PANDORA", self.theme.title()),
                Span::styled(
                    format!("  v{}", env!("CARGO_PKG_VERSION")),
                    self.theme.muted(),
                ),
                Span::styled("  governed agent console", self.theme.muted()),
            ]),
            Line::from(Span::styled(format!("  {rule}"), self.theme.border())),
            Line::from(vec![
                label("model"),
                Span::styled(
                    format!("{}:{}", self.active_provider_label, self.active_model_label),
                    self.theme.warning(),
                ),
            ]),
            Line::from(vec![
                label("workspace"),
                Span::raw(truncate(&workspace, width.saturating_sub(14))),
            ]),
            Line::from(vec![
                label("mode"),
                Span::raw(format!(
                    "{} · effort {}",
                    self.governance_mode.as_str(),
                    self.effort.name()
                )),
            ]),
            Line::from(vec![label("session"), Span::raw(session)]),
            Line::from(""),
            Line::from(vec![
                label("shortcuts"),
                Span::styled("[F1 Palette]", self.theme.accent()),
                Span::raw("  "),
                Span::styled("[F2 Model]", self.theme.accent()),
                Span::raw("  "),
                Span::styled("[F3 Keys Vault]", self.theme.accent()),
                Span::raw("  "),
                Span::styled("[F4 Skills Hub]", self.theme.accent()),
                Span::raw("  "),
                Span::styled("[F5 Reflex/LATS]", self.theme.accent()),
            ]),
            Line::from(vec![
                label("commands"),
                Span::styled("/help", self.theme.accent()),
                Span::raw("  "),
                Span::styled("/model", self.theme.accent()),
                Span::raw("  "),
                Span::styled("/keys", self.theme.accent()),
                Span::raw("  "),
                Span::styled("/skills", self.theme.accent()),
                Span::raw("  "),
                Span::styled("/update", self.theme.accent()),
            ]),
            Line::from(vec![
                label("controls"),
                Span::styled(
                    "F1-F5 app actions · Alt+1-4 switch views · Ctrl+Y/N approve/deny · Full mouse support",
                    self.theme.muted(),
                ),
            ]),
            Line::from(""),
        ]
    }

    fn render_transcript_pane(&self, frame: &mut Frame, area: Rect) {
        let inner = Rect::new(
            area.x.saturating_add(1),
            area.y,
            area.width.saturating_sub(2),
            area.height,
        );
        let inner_width = usize::from(inner.width);
        let mut wrapped = Vec::new();
        for message in &self.messages {
            wrap_message(message, inner_width, &mut wrapped);
        }
        let mut lines: Vec<Line<'static>> = Vec::new();
        if self.welcome_card && area.height >= 14 && area.width >= 50 {
            lines.extend(self.welcome_lines(inner_width));
        }
        lines.extend(
            wrapped
                .iter()
                .map(|line| style_transcript_line(line, inner_width, self.theme)),
        );
        let body_height = usize::from(inner.height);
        let max_scroll = lines.len().saturating_sub(body_height);
        let effective_scroll = min(self.scroll_offset, max_scroll);
        let first = max_scroll.saturating_sub(effective_scroll);

        let visible_lines = lines
            .iter()
            .skip(first)
            .take(body_height)
            .cloned()
            .collect::<Vec<_>>();
        frame.render_widget(Paragraph::new(visible_lines), inner);

        if lines.len() > body_height {
            let mut scrollbar_state = ScrollbarState::new(lines.len()).position(first);
            let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None)
                .track_symbol(None)
                .thumb_symbol("┃")
                .style(self.theme.border());
            frame.render_stateful_widget(scrollbar, area, &mut scrollbar_state);
        }
    }

    fn render_telemetry_sidebar(&self, frame: &mut Frame, area: Rect) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),
                Constraint::Length(3),
                Constraint::Min(8),
            ])
            .split(area);

        let sparkline = Sparkline::default()
            .block(
                Block::default()
                    .title(" Activity Cadence ")
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(self.theme.border()),
            )
            .data(&self.sparkline_history)
            .style(self.theme.prompt());
        frame.render_widget(sparkline, chunks[0]);

        let max_turns = self
            .args
            .value("max-turns")
            .and_then(|val| val.parse::<u32>().ok())
            .unwrap_or(32)
            .max(1);
        let ratio_pct = min(100, ((self.turns.saturating_mul(100)) / max_turns) as u16);
        let gauge = Gauge::default()
            .block(
                Block::default()
                    .title(" Turn Budget ")
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(self.theme.border()),
            )
            .gauge_style(self.theme.title())
            .percent(ratio_pct)
            .label(format!(
                "{} / {} turns ({ratio_pct}%)",
                self.turns, max_turns
            ));
        frame.render_widget(gauge, chunks[1]);

        let session = self.session_id.as_deref().unwrap_or("not started");
        let provider = &self.active_provider_label;
        let model = &self.active_model_label;
        let key_badge = if self.credential_ready {
            format!("✓ {}", self.active_api_key_env)
        } else {
            format!("⚠ {} (/key)", self.active_api_key_env)
        };
        let key_style = if self.credential_ready {
            self.theme.prompt()
        } else {
            self.theme.warning()
        };
        let cache_label = if self.turns > 0 && self.session_id.is_some() {
            "warm"
        } else {
            "cold"
        };
        let latency_label = match self.last_turn_ms {
            Some(ms) => format!("{ms}ms · cache: {cache_label}"),
            None => format!("n/a · cache: {cache_label}"),
        };
        let mut inspector_lines = vec![
            Line::from(vec![
                Span::styled(" Status:   ", self.theme.muted()),
                Span::styled(
                    self.activity.badge_label(),
                    self.theme.activity_style(self.activity),
                ),
            ]),
            Line::from(vec![
                Span::styled(" Session:  ", self.theme.muted()),
                Span::raw(truncate(
                    &format!("{session} ({})", self.git_branch),
                    usize::from(chunks[2].width.saturating_sub(13)),
                )),
            ]),
            Line::from(vec![
                Span::styled(" Provider: ", self.theme.muted()),
                Span::styled(
                    truncate(
                        &format!("{provider} (effort: {})", self.effort.name()),
                        usize::from(chunks[2].width.saturating_sub(13)),
                    ),
                    self.theme.title(),
                ),
            ]),
            Line::from(vec![
                Span::styled(" Model:    ", self.theme.muted()),
                Span::raw(truncate(
                    model,
                    usize::from(chunks[2].width.saturating_sub(13)),
                )),
            ]),
            Line::from(vec![
                Span::styled(" API Key:  ", self.theme.muted()),
                Span::styled(
                    truncate(&key_badge, usize::from(chunks[2].width.saturating_sub(13))),
                    key_style,
                ),
            ]),
            Line::from(vec![
                Span::styled(" Latency:  ", self.theme.muted()),
                Span::raw(truncate(
                    &latency_label,
                    usize::from(chunks[2].width.saturating_sub(13)),
                )),
            ]),
        ];

        if let Some(pending) = &self.pending {
            inspector_lines.push(Line::from(""));
            inspector_lines.push(Line::from(Span::styled(
                " ⚠ PENDING APPROVAL ",
                self.theme.warning(),
            )));
            inspector_lines.push(Line::from(Span::styled(
                format!(" ID: {}", pending.approval_id),
                self.theme.warning(),
            )));
            inspector_lines.push(Line::from(Span::styled(
                format!(" Task: {}", pending.invocation.summary()),
                self.theme.muted(),
            )));
            inspector_lines.push(Line::from(Span::styled(
                " [Ctrl+Y] Approve · [Ctrl+N] Deny",
                self.theme.prompt(),
            )));
        } else {
            if chunks[2].height >= 16 {
                inspector_lines.push(Line::from(""));
            }
            inspector_lines.push(Line::from(Span::styled(
                " Quick Shortcuts:",
                self.theme.title(),
            )));
            inspector_lines.push(Line::from(Span::styled(
                " • Ctrl+M /model  Model Picker",
                self.theme.muted(),
            )));
            inspector_lines.push(Line::from(Span::styled(
                " • /key · /config API Key & Setup",
                self.theme.muted(),
            )));
            inspector_lines.push(Line::from(Span::styled(
                " • Ctrl+P / F1    Command Palette",
                self.theme.muted(),
            )));
            inspector_lines.push(Line::from(Span::styled(
                " • Ctrl+T /dock   Live Work Dock",
                self.theme.muted(),
            )));
            inspector_lines.push(Line::from(Span::styled(
                " • Ctrl+S /stash  Prompt Stash",
                self.theme.muted(),
            )));
            inspector_lines.push(Line::from(Span::styled(
                " • / · ! · @ +Tab Autocomplete",
                self.theme.muted(),
            )));
        }

        let inspector = Paragraph::new(inspector_lines).block(
            Block::default()
                .title(" Runtime Telemetry ")
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(self.theme.border()),
        );
        frame.render_widget(inspector, chunks[2]);
    }

    fn render_kanban_workspace(&self, frame: &mut Frame, area: Rect) {
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(68), Constraint::Percentage(32)])
            .split(area);

        let columns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(25),
                Constraint::Percentage(25),
                Constraint::Percentage(25),
                Constraint::Percentage(25),
            ])
            .split(rows[0]);

        let board_cols = [
            (
                " TODO / BACKLOG ",
                &self.kanban_snapshot.todo,
                self.theme.muted(),
            ),
            (
                " IN PROGRESS ",
                &self.kanban_snapshot.in_progress,
                self.theme.title(),
            ),
            (
                " BLOCKED / REVIEW ",
                &self.kanban_snapshot.blocked,
                self.theme.warning(),
            ),
            (
                " COMPLETED ",
                &self.kanban_snapshot.done,
                self.theme.prompt(),
            ),
        ];

        for (idx, (title, items, style)) in board_cols.iter().enumerate() {
            let list_items = if items.is_empty() {
                vec![ListItem::new(" (empty) ").style(self.theme.muted())]
            } else {
                items
                    .iter()
                    .map(|item| {
                        ListItem::new(truncate(
                            item,
                            usize::from(columns[idx].width.saturating_sub(3)),
                        ))
                        .style(*style)
                    })
                    .collect::<Vec<_>>()
            };
            let list = List::new(list_items).block(
                Block::default()
                    .title(format!("{title}({}) ", items.len()))
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(self.theme.border()),
            );
            frame.render_widget(list, columns[idx]);
        }

        let f = &self.fleet_snapshot;
        let fleet_lines = vec![
            Line::from(vec![
                Span::styled(" Fleet Status: ", self.theme.title()),
                Span::raw(format!(
                    "{} · {} ready nodes · {} running supervisors · {} stale supervisors",
                    f.status, f.ready_nodes, f.running_supervisors, f.stale_supervisors
                )),
            ]),
            Line::from(vec![
                Span::styled(" Queue Depth:  ", self.theme.title()),
                Span::raw(format!(
                    "jobs {} queued / {} running · orchestrations {} queued / {} running · {} active leases",
                    f.jobs_queued,
                    f.jobs_running,
                    f.orchestrations_queued,
                    f.orchestrations_running,
                    f.active_leases
                )),
            ]),
            Line::from(vec![
                Span::styled(" Budgets:      ", self.theme.title()),
                Span::raw(format!(
                    "{} governed run(s) · tokens {} / {} ceiling · actual cost {} micros",
                    f.run_count, f.tokens_consumed, f.tokens_ceiling, f.cost_display
                )),
            ]),
            Line::from(Span::styled(
                " Tip: Run /kanban or /fleet-health in the prompt to refresh live store snapshots.",
                self.theme.muted(),
            )),
        ];
        let fleet_panel = Paragraph::new(fleet_lines).block(
            Block::default()
                .title(format!(
                    " Fleet Operations & Kanban Board '{}' ",
                    self.kanban_snapshot.board_id
                ))
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(self.theme.border()),
        );
        frame.render_widget(fleet_panel, rows[1]);
    }

    fn render_memory_workspace(&self, frame: &mut Frame, area: Rect) {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
            .split(area);

        let tiers = vec![
            Line::from(Span::styled(
                " ◆ L0 Working Buffer (Ephemeral Turn Window)",
                self.theme.title(),
            )),
            Line::from(Span::styled(
                "   Active prompt assembly, bounded token budget & zero-copy cache hit validation.",
                self.theme.muted(),
            )),
            Line::from(""),
            Line::from(Span::styled(
                " ◆ L1 Session Scratchpad (Scoped Session Store)",
                self.theme.prompt(),
            )),
            Line::from(Span::styled(
                "   SQLite WAL-backed session journal; eligible for non-sensitive cross-project transfer.",
                self.theme.muted(),
            )),
            Line::from(""),
            Line::from(Span::styled(
                " ◆ L2 Episodic Memory (Temporal Trajectory Log)",
                self.theme.accent(),
            )),
            Line::from(Span::styled(
                "   Append-only execution receipts, reflexion episodes, and tool evidence digests.",
                self.theme.muted(),
            )),
            Line::from(""),
            Line::from(Span::styled(
                " ◆ L3 Semantic Memory (Consolidated Knowledge Graph)",
                self.theme.title(),
            )),
            Line::from(Span::styled(
                "   Distilled workspace invariants, architectural relations, and feature map nodes.",
                self.theme.muted(),
            )),
            Line::from(""),
            Line::from(Span::styled(
                " ◆ L4 Procedural Memory (Verified SOP DAGs & Skills)",
                self.theme.prompt(),
            )),
            Line::from(Span::styled(
                "   Executable workflow genes, Voyager curriculum skills, and governed playbooks.",
                self.theme.muted(),
            )),
        ];

        let left_panel = Paragraph::new(tiers).block(
            Block::default()
                .title(" 5-Tier Layered Memory Architecture ")
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(self.theme.border()),
        );
        frame.render_widget(left_panel, cols[0]);

        let w = cols[1].width.saturating_sub(4).max(12) as usize;
        let h = cols[1].height.saturating_sub(4).max(6) as usize;
        let mut layout = ForceDirectedLayout::new(w as f64, h as f64);
        layout.add_node("L0", "L0:Buf", (w as f64) * 0.2, (h as f64) * 0.2);
        layout.add_node("L1", "L1:Sess", (w as f64) * 0.5, (h as f64) * 0.2);
        layout.add_node("L2", "L2:Epis", (w as f64) * 0.8, (h as f64) * 0.3);
        layout.add_node("L3", "L3:Sem", (w as f64) * 0.3, (h as f64) * 0.7);
        layout.add_node("L4", "L4:Proc", (w as f64) * 0.7, (h as f64) * 0.8);
        layout.add_edge("L0", "L1");
        layout.add_edge("L1", "L2");
        layout.add_edge("L2", "L3");
        layout.add_edge("L3", "L4");
        layout.add_edge("L1", "L3");

        let iters = layout.simulate_until_equilibrium(40, 0.05);

        let mut camera = ViewportCamera::new();
        camera.focus_on(Point2D::new((w as f64) / 2.0, (h as f64) / 2.0));
        let rendered_lines = AsciiGridRenderer::render(&layout, &camera, w, h);

        let mut right_lines = vec![
            Line::from(Span::styled(
                " Live Memory Graph Topology (Lyapunov Equilibrium)",
                self.theme.title(),
            )),
            Line::from(Span::styled(
                format!(
                    " Nodes: {} | Edges: {} | Iters: {} | Potential E: {:.2}",
                    layout.nodes.len(),
                    layout.edges.len(),
                    iters,
                    layout.potential_energy()
                ),
                self.theme.muted(),
            )),
            Line::from(""),
        ];
        for line in rendered_lines {
            right_lines.push(Line::from(Span::styled(line, self.theme.accent())));
        }

        let right_panel = Paragraph::new(right_lines).block(
            Block::default()
                .title(" Knowledge Graph & Topology ")
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(self.theme.border()),
        );
        frame.render_widget(right_panel, cols[1]);
    }

    fn render_governance_workspace(&self, frame: &mut Frame, area: Rect) {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(area);

        let mut gov_lines = vec![
            Line::from(Span::styled(
                " Tripartite Constitutional Governance",
                self.theme.title(),
            )),
            Line::from(Span::styled(
                format!(" • Governance Mode: {}", self.governance_mode.as_str()),
                self.theme.prompt(),
            )),
            Line::from(Span::styled(
                match self.governance_mode {
                    pandora_types::GovernanceMode::Autonomous => {
                        "   [Autonomous: 0 human approval barriers, direct tool execution]"
                    }
                    pandora_types::GovernanceMode::Supervised => {
                        "   [Supervised: write/execute/connect require human approval]"
                    }
                    pandora_types::GovernanceMode::ReadOnly => {
                        "   [Read-Only: mutating tools denied, inspection only]"
                    }
                },
                self.theme.warning(),
            )),
            Line::from(Span::styled(
                " • Legislature: Declarative policy rules & capability bounds",
                self.theme.muted(),
            )),
            Line::from(Span::styled(
                " • Executive:   Sandboxed runtime controller & one-shot permits",
                self.theme.muted(),
            )),
            Line::from(Span::styled(
                " • Judiciary:   Shadow Council & Reference Monitor audit trail",
                self.theme.muted(),
            )),
            Line::from(""),
            Line::from(Span::styled(
                " Admitted Local Packages (/packages):",
                self.theme.prompt(),
            )),
        ];

        if self.packages_cache.is_empty() {
            gov_lines.push(Line::from(Span::styled(
                "   (none loaded — run /packages to query store)",
                self.theme.muted(),
            )));
        } else {
            for pkg in self.packages_cache.iter().take(6) {
                gov_lines.push(Line::from(format!("   • {pkg}")));
            }
        }

        let left_panel = Paragraph::new(gov_lines).block(
            Block::default()
                .title(" Constitutional Governance & Packages ")
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(self.theme.border()),
        );
        frame.render_widget(left_panel, cols[0]);

        let mut trust_lines = vec![Line::from(Span::styled(
            " Verified Distribution Cache (/distribution):",
            self.theme.title(),
        ))];
        if self.distribution_cache.is_empty() {
            trust_lines.push(Line::from(Span::styled(
                "   (no cached downloads loaded — run /distribution)",
                self.theme.muted(),
            )));
        } else {
            for item in self.distribution_cache.iter().take(6) {
                trust_lines.push(Line::from(format!("   • {item}")));
            }
        }
        trust_lines.push(Line::from(""));
        trust_lines.push(Line::from(Span::styled(
            " Human-in-the-Loop Approval Gate:",
            self.theme.warning(),
        )));
        if let Some(pending) = &self.pending {
            trust_lines.push(Line::from(Span::styled(
                format!("   Pending Approval ID: {}", pending.approval_id),
                self.theme.warning(),
            )));
            trust_lines.push(Line::from(Span::styled(
                format!("   Invocation: {}", pending.invocation.summary()),
                self.theme.muted(),
            )));
            trust_lines.push(Line::from(Span::styled(
                "   Press Ctrl+Y (/approve) or Ctrl+N (/deny)",
                self.theme.prompt(),
            )));
        } else {
            trust_lines.push(Line::from(Span::styled(
                "   No pending approval requests.",
                self.theme.muted(),
            )));
        }

        trust_lines.push(Line::from(""));
        trust_lines.push(Line::from(Span::styled(
            " Always-On Dots, Vertical Plugins & Gecko Tor:",
            self.theme.title(),
        )));
        let (dots, packs) = super::load_config_storage(&self.args)
            .ok()
            .map(|cfg| {
                let data_dir = cfg.data_dir();
                let dots = pandora_runtime::dots::DotManager::from_data_dir(data_dir)
                    .list_dots()
                    .unwrap_or_default();
                let packs =
                    pandora_runtime::vertical_plugins::VerticalPluginRegistry::from_data_dir(
                        data_dir,
                    )
                    .list_packs()
                    .unwrap_or_default();
                (dots, packs)
            })
            .unwrap_or_default();
        let enabled_packs = packs.iter().filter(|p| p.enabled).count();
        let verified_packs = packs.iter().filter(|p| p.verify_signature()).count();
        let takeover_dots = dots.iter().filter(|d| d.pending_takeover.is_some()).count();
        let gecko_status = if pandora_runtime::gecko_browser::detect_gecko_binary().is_some() {
            "READY"
        } else {
            "SOCKS5 :9050"
        };
        trust_lines.push(Line::from(Span::styled(
            format!(
                "   • Dots: {} ({} takeover)  |  Packs: {}/{} on ({} signed)  |  Gecko: {}",
                dots.len(),
                takeover_dots,
                enabled_packs,
                packs.len(),
                verified_packs,
                gecko_status
            ),
            self.theme.prompt(),
        )));
        for dot in dots.iter().take(4) {
            let takeover_tag = if dot.pending_takeover.is_some() {
                " [TAKEOVER]"
            } else {
                ""
            };
            trust_lines.push(Line::from(Span::styled(
                format!(
                    "   • {} [{}]{} ({} steps) — {}",
                    dot.name,
                    dot.state.as_str(),
                    takeover_tag,
                    dot.flight_log.len(),
                    dot.goal
                ),
                self.theme.muted(),
            )));
        }
        trust_lines.push(Line::from(Span::styled(
            "   ▸ pandora dot spawn|pause|resume|verify · plugin enable · browser check-url",
            self.theme.muted(),
        )));

        let right_panel = Paragraph::new(trust_lines).block(
            Block::default()
                .title(" Supply-Chain Trust & Approvals ")
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(self.theme.border()),
        );
        frame.render_widget(right_panel, cols[1]);
    }

    fn render_status_bar(&self, frame: &mut Frame, area: Rect) {
        let focus_tag = if self.focus_mode { " · ◉ FOCUS" } else { "" };
        let stash_tag = if self.draft_stash.is_empty() {
            String::new()
        } else {
            format!(" · {} stashed", self.draft_stash.len())
        };
        let scroll_tag = if self.scroll_offset > 0 {
            format!(" · ↑ scrolled +{} (PageDown to follow)", self.scroll_offset)
        } else {
            String::new()
        };
        let approval_tag = if self.pending.is_some() {
            " · APPROVAL PENDING (Ctrl+Y / /approve)"
        } else {
            ""
        };
        let lsp_tag = {
            let snap = self
                .diagnostics_snapshot
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if snap.total_errors > 0 {
                format!(" · 🔴 LSP: {} err", snap.total_errors)
            } else if snap.total_warnings > 0 {
                format!(" · ⚠️ LSP: {} warn", snap.total_warnings)
            } else {
                " · ✓ LSP: clean".to_string()
            }
        };
        let hint = if area.width >= WIDE_LAYOUT_MIN_WIDTH {
            "Ctrl+P palette · Ctrl+M model · /help "
        } else {
            ""
        };
        let width = usize::from(area.width);
        let body = truncate(
            &format!(
                "{} · {}:{} · {} · turns {}{lsp_tag}{focus_tag}{stash_tag}{scroll_tag}{approval_tag}",
                self.activity.name(),
                self.active_provider_label,
                self.active_model_label,
                self.governance_mode.as_str(),
                self.turns,
            ),
            width.saturating_sub(hint.chars().count() + 3),
        );
        let gap = width
            .saturating_sub(body.chars().count() + 3 + hint.chars().count())
            .max(1);
        let body_style = if self.pending.is_some() {
            self.theme.warning()
        } else {
            self.theme.muted()
        };
        let line = Line::from(vec![
            Span::raw(" "),
            Span::styled("●", self.theme.activity_style(self.activity)),
            Span::styled(format!(" {body}"), body_style),
            Span::raw(" ".repeat(gap)),
            Span::styled(hint, self.theme.muted()),
        ]);
        frame.render_widget(Paragraph::new(line), area);
    }

    fn render_input_box(&self, frame: &mut Frame, area: Rect) {
        let mode = ComposerMode::from_input(&self.input);
        let (prompt_glyph, prompt_style) = match mode {
            ComposerMode::Chat => ("> ", self.theme.prompt()),
            ComposerMode::SlashCommand => ("/ ", self.theme.accent()),
            ComposerMode::DirectGene => ("! ", self.theme.warning()),
        };
        let (input, cursor) = visible_input(&self.input, self.cursor, usize::from(area.width));
        let input_line = Line::from(vec![
            Span::styled(prompt_glyph, prompt_style),
            Span::raw(input),
        ]);
        let mut block = Block::default()
            .borders(Borders::TOP)
            .border_style(self.theme.border());
        if self.pending.is_some() {
            block = block.title(Span::styled(
                " [⚠️ PENDING APPROVAL: /approve (Ctrl+Y) to allow · /deny (Ctrl+N) to reject] ",
                self.theme.warning(),
            ));
        } else if area.width >= WIDE_LAYOUT_MIN_WIDTH {
            block = block.title(Span::styled(mode.badge(), self.theme.muted()));
        }
        frame.render_widget(Paragraph::new(input_line).block(block), area);
        if !self.palette_open && !self.model_picker_open && !self.key_modal_open {
            frame.set_cursor_position(Position::new(
                area.x.saturating_add(cursor),
                area.y.saturating_add(1),
            ));
        }
    }

    fn render_autocomplete_popup(&self, frame: &mut Frame, workspace_area: Rect, input_area: Rect) {
        let suggestions = self.active_autocomplete_suggestions();
        if suggestions.is_empty() || workspace_area.height < 5 || input_area.width < 24 {
            return;
        }
        let total = suggestions.len();
        let max_visible = usize::from(workspace_area.height.saturating_sub(4)).clamp(3, 10);
        let visible_count = min(max_visible, total);
        let selected_idx = min(self.autocomplete_index, total.saturating_sub(1));

        let window_start = if selected_idx < visible_count {
            0
        } else {
            selected_idx.saturating_add(1).saturating_sub(visible_count)
        };
        let window_end = min(window_start + visible_count, total);

        let popup_height = (visible_count as u16).saturating_add(2);
        let popup_width = input_area.width.clamp(36, 84);
        let popup_y = input_area.y.saturating_sub(popup_height.saturating_add(1));
        let popup_area = Rect::new(input_area.x, popup_y, popup_width, popup_height);
        frame.render_widget(Clear, popup_area);

        let items = suggestions[window_start..window_end]
            .iter()
            .enumerate()
            .map(|(local_idx, (token, desc))| {
                let actual_idx = window_start + local_idx;
                let selected = actual_idx == selected_idx;
                let prefix = if selected { " ▸ " } else { "   " };
                let text = format!("{prefix}{:<22} {}", token, desc);
                let style = if selected {
                    self.theme.title()
                } else {
                    self.theme.muted()
                };
                ListItem::new(truncate(&text, usize::from(popup_width.saturating_sub(2))))
                    .style(style)
            })
            .collect::<Vec<_>>();

        let title = if total > visible_count {
            format!(
                " Commands ({}/{} · ↑/↓ navigate · Tab complete) ",
                selected_idx + 1,
                total
            )
        } else {
            format!(" Commands ({total} · ↑/↓ navigate · Tab complete) ")
        };
        let block = Block::default()
            .title(title)
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(self.theme.accent());
        frame.render_widget(List::new(items).block(block), popup_area);
    }

    fn render_model_picker_modal(&self, frame: &mut Frame, area: Rect) {
        let modal_area = centered_rect(80, 72, area);
        frame.render_widget(Clear, modal_area);

        let outer = Block::default()
            .title(
                " ◆ Pandora Model & Provider Selector (Type to filter or provider:model · Enter to select · Esc to close) ",
            )
            .borders(Borders::ALL)
            .border_type(BorderType::Double)
            .border_style(self.theme.accent());
        let inner = outer.inner(modal_area);
        frame.render_widget(outer, modal_area);

        if inner.height < 4 || inner.width < 12 {
            return;
        }

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Length(2),
                Constraint::Min(1),
            ])
            .split(inner);

        let key_status = if self.credential_ready {
            format!("✓ {} ready", self.active_api_key_env)
        } else {
            format!("⚠ {} missing (run /key)", self.active_api_key_env)
        };
        let active_banner = Line::from(vec![
            Span::styled(" Active: ", self.theme.muted()),
            Span::styled(
                format!("{}:{}", self.active_provider_label, self.active_model_label),
                self.theme.title(),
            ),
            Span::styled(format!(" · {key_status}"), self.theme.prompt()),
        ]);
        frame.render_widget(Paragraph::new(active_banner), chunks[0]);

        let query_str = self.model_picker_query.iter().collect::<String>();
        let search_line = Line::from(vec![
            Span::styled(" Filter / Custom (provider:model): ", self.theme.title()),
            Span::raw(&query_str),
        ]);
        frame.render_widget(
            Paragraph::new(search_line).block(Block::default().borders(Borders::BOTTOM)),
            chunks[1],
        );

        let config_opt = super::load_config(&self.args).ok();
        let entries = self.filtered_model_catalog();
        if entries.is_empty() {
            let custom_msg =
                format!(" ▸ Press Enter to configure custom model spec: '{query_str}'");
            frame.render_widget(
                Paragraph::new(truncate(&custom_msg, usize::from(chunks[2].width)))
                    .style(self.theme.title()),
                chunks[2],
            );
            return;
        }

        let max_items = usize::from(chunks[2].height.max(1));
        let start = self
            .model_picker_index
            .saturating_sub(max_items.saturating_sub(1));
        let items = entries
            .iter()
            .enumerate()
            .skip(start)
            .take(max_items)
            .map(|(idx, entry)| {
                let selected = idx == self.model_picker_index;
                let prefix = if selected { " ▸ " } else { "   " };
                let badge = if entry.is_preinstalled {
                    "[✓ PRE-INSTALLED]".to_owned()
                } else if entry.provider == "ollama" {
                    "[✓ LOCAL]".to_owned()
                } else if let Some(preset) = super::setup::find_preset(&entry.provider) {
                    let has_key = config_opt
                        .as_ref()
                        .and_then(|cfg| {
                            super::provider::provider_credential_available(cfg, preset.api_key_env)
                                .ok()
                        })
                        .unwrap_or(false);
                    if has_key {
                        "[✓ KEY READY]".to_owned()
                    } else {
                        format!("[needs {}]", preset.api_key_env)
                    }
                } else {
                    String::new()
                };
                let spec = format!("{}:{}", entry.provider, entry.model);
                let line_text = format!("{prefix}{:<44} {:<24} {}", spec, badge, entry.description);
                let style = if selected {
                    self.theme.title()
                } else {
                    Style::default()
                };
                ListItem::new(truncate(&line_text, usize::from(chunks[2].width))).style(style)
            })
            .collect::<Vec<_>>();

        frame.render_widget(List::new(items), chunks[2]);
    }

    fn render_steer_modal(&self, frame: &mut Frame, area: Rect) {
        let modal_area = centered_rect(80, 75, area);
        frame.render_widget(Clear, modal_area);

        let outer = Block::default()
            .title(" ⏸ Pandora Execution Steer Modal — Autonomous Tool Checkpoint (Esc/Ctrl+K) ")
            .borders(Borders::ALL)
            .border_type(BorderType::Double)
            .border_style(self.theme.warning());
        let inner = outer.inner(modal_area);
        frame.render_widget(outer, modal_area);

        if inner.height < 6 || inner.width < 20 {
            return;
        }

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(5),
                Constraint::Length(3),
                Constraint::Length(3),
                Constraint::Min(4),
                Constraint::Length(1),
            ])
            .split(inner);

        let inflight = self.steer_inflight.as_ref();
        let turn = inflight.map(|s| s.turn).unwrap_or(self.turns);
        let max_turns = inflight.map(|s| s.max_turns).unwrap_or(50);
        let tool_calls = inflight.map(|s| s.tool_calls).unwrap_or(0);
        let in_tok = inflight.map(|s| s.input_tokens).unwrap_or(0);
        let out_tok = inflight.map(|s| s.output_tokens).unwrap_or(0);
        let elapsed = inflight
            .map(|s| s.elapsed_ms)
            .unwrap_or_else(|| self.last_turn_ms.unwrap_or(0));
        let active_tool = inflight
            .and_then(|s| s.active_tool.as_deref())
            .unwrap_or("none (evaluating turn context)");
        let tool_args = inflight
            .and_then(|s| s.tool_args.as_deref())
            .unwrap_or("{}");

        let p1 = Paragraph::new(vec![
            Line::from(vec![
                Span::styled(" ● Checkpoint: ", self.theme.muted()),
                Span::styled(
                    "BeforeEffectAuthorization",
                    self.theme.title().add_modifier(Modifier::BOLD),
                ),
                Span::raw("   "),
                Span::styled("Turn: ", self.theme.muted()),
                Span::styled(format!("{turn}/{max_turns}"), self.theme.prompt()),
                Span::raw("   "),
                Span::styled("Tool Calls: ", self.theme.muted()),
                Span::styled(format!("{tool_calls}"), self.theme.prompt()),
            ]),
            Line::from(vec![
                Span::styled(" ⚙ In-Flight Tool: ", self.theme.muted()),
                Span::styled(
                    active_tool,
                    self.theme.accent().add_modifier(Modifier::BOLD),
                ),
                Span::raw(" "),
                Span::styled(format!("({tool_args})"), self.theme.muted()),
            ]),
            Line::from(vec![
                Span::styled(" ⏱ Telemetry: ", self.theme.muted()),
                Span::styled(
                    format!("{in_tok} in / {out_tok} out tokens"),
                    self.theme.prompt(),
                ),
                Span::raw(" · "),
                Span::styled(format!("{elapsed}ms elapsed"), self.theme.muted()),
            ]),
        ])
        .block(
            Block::default()
                .borders(Borders::BOTTOM)
                .title(" In-Flight Progress Inspection "),
        );
        frame.render_widget(p1, chunks[0]);

        let actions = [
            ("[R] Resume Execution", 0),
            ("[G] Inject Guidance", 1),
            ("[S] Skip Step", 2),
            ("[B] Clean Rollback", 3),
        ];
        let action_spans = actions
            .iter()
            .map(|(label, idx)| {
                let is_sel = *idx == self.steer_selected_action;
                let style = if is_sel {
                    self.theme
                        .accent()
                        .add_modifier(Modifier::BOLD | Modifier::REVERSED)
                } else {
                    self.theme.title()
                };
                Span::styled(format!(" {label} "), style)
            })
            .collect::<Vec<_>>();
        let mut action_line_spans = Vec::new();
        for (i, span) in action_spans.into_iter().enumerate() {
            if i > 0 {
                action_line_spans.push(Span::raw("   "));
            }
            action_line_spans.push(span);
        }
        let p2 = Paragraph::new(Line::from(action_line_spans)).block(
            Block::default()
                .borders(Borders::BOTTOM)
                .title(" Steering Controls (Tab / Arrows to select, Enter to invoke) "),
        );
        frame.render_widget(p2, chunks[1]);

        let guidance_style = if self.steer_guidance_active {
            self.theme.accent()
        } else {
            self.theme.muted()
        };
        let input_text = if self.steer_guidance_active {
            let s: String = self.steer_guidance_input.iter().collect();
            format!("▶ {s}█")
        } else if let Some(last) = self.steer_pending_guidance.last() {
            format!("Pending: {last}")
        } else {
            "Press [G] to activate guidance input prompt...".to_owned()
        };
        let p3 = Paragraph::new(Line::from(vec![
            Span::styled(" Guidance: ", self.theme.title()),
            Span::styled(input_text, guidance_style),
        ]))
        .block(
            Block::default()
                .borders(Borders::BOTTOM)
                .title(" Corrective Guidance Injection "),
        );
        frame.render_widget(p3, chunks[2]);

        let timeline_items = if self.steer_timeline.is_empty() {
            vec![ListItem::new("• (No timeline events recorded yet)")]
        } else {
            self.steer_timeline
                .iter()
                .rev()
                .take(chunks[3].height as usize)
                .map(|t| ListItem::new(format!("• {t}")))
                .collect::<Vec<_>>()
        };
        let p4 = List::new(timeline_items).block(
            Block::default()
                .borders(Borders::BOTTOM)
                .title(" Checkpoint & Steering Timeline "),
        );
        frame.render_widget(p4, chunks[3]);

        let status = self
            .steer_status_message
            .as_deref()
            .unwrap_or("Ready · Press [Esc] or [R] to resume execution cleanly");
        let p5 = Paragraph::new(Span::styled(
            format!(" Status: {status}"),
            self.theme.prompt(),
        ));
        frame.render_widget(p5, chunks[4]);
    }

    fn render_key_modal(&self, frame: &mut Frame, area: Rect) {
        let modal_area = centered_rect(76, 72, area);
        frame.render_widget(Clear, modal_area);

        let outer = Block::default()
            .title(" ◆ Pandora Provider Key Vault (BYOK Multi-Provider Secret Store) ")
            .borders(Borders::ALL)
            .border_type(BorderType::Double)
            .border_style(self.theme.accent());
        let inner = outer.inner(modal_area);
        frame.render_widget(outer, modal_area);

        if inner.height < 6 || inner.width < 20 {
            return;
        }

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(KEY_PROVIDER_PRESETS.len().min(8) as u16 + 2),
                Constraint::Min(6),
                Constraint::Length(1),
            ])
            .split(inner);

        // Section 1: Provider selection list
        let provider_items = KEY_PROVIDER_PRESETS
            .iter()
            .enumerate()
            .map(|(idx, preset)| {
                let selected = idx == self.key_modal_provider_index;
                let prefix = if selected { " ▸ " } else { "   " };
                let (is_set, masked) = self.get_provider_key_status(preset.env_var);
                let badge = if is_set {
                    Span::styled(format!("[✓ {masked}]"), self.theme.prompt())
                } else {
                    Span::styled("[✗ NOT SET]", self.theme.muted())
                };
                let name_style = if selected {
                    self.theme.title().add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                };
                let line = Line::from(vec![
                    Span::styled(
                        prefix,
                        if selected {
                            self.theme.accent()
                        } else {
                            self.theme.muted()
                        },
                    ),
                    Span::styled(format!("{:<28}", preset.label), name_style),
                    Span::raw(" "),
                    Span::styled(format!("{:<22}", preset.env_var), self.theme.muted()),
                    Span::raw(" "),
                    badge,
                ]);
                ListItem::new(line)
            })
            .collect::<Vec<_>>();

        let provider_block = Block::default()
            .title(" Select Provider (Tab / ↑↓ to switch) ")
            .borders(Borders::BOTTOM)
            .border_style(self.theme.border());
        frame.render_widget(List::new(provider_items).block(provider_block), chunks[0]);

        // Section 2: Input box and preset info
        let current_preset = &KEY_PROVIDER_PRESETS[self.key_modal_provider_index];
        let dotenv_display = super::load_config(&self.args)
            .map(|cfg| super::setup::dotenv_path(&cfg).display().to_string())
            .unwrap_or_else(|_| ".env".to_owned());
        let masked_input: String = std::iter::repeat_n('•', self.key_modal_input.len()).collect();
        let (current_is_set, current_masked) = self.get_provider_key_status(current_preset.env_var);

        let input_lines = vec![
            Line::from(vec![
                Span::styled(" Active Target: ", self.theme.muted()),
                Span::styled(
                    current_preset.label,
                    self.theme.title().add_modifier(Modifier::BOLD),
                ),
                Span::styled(" · Target Env: ", self.theme.muted()),
                Span::styled(current_preset.env_var, self.theme.prompt()),
                Span::styled(" · Status: ", self.theme.muted()),
                if current_is_set {
                    Span::styled(
                        format!("Configured ({current_masked})"),
                        self.theme.prompt(),
                    )
                } else {
                    Span::styled("Missing / Unset", self.theme.warning())
                },
            ]),
            Line::from(vec![
                Span::styled(" Guidance:      ", self.theme.muted()),
                Span::styled(current_preset.help, self.theme.muted()),
            ]),
            Line::from(vec![
                Span::styled(" Secret Path:   ", self.theme.muted()),
                Span::raw(truncate(
                    &dotenv_display,
                    usize::from(chunks[1].width.saturating_sub(18)),
                )),
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled(
                    " API Key Secret: ",
                    self.theme.title().add_modifier(Modifier::BOLD),
                ),
                if self.key_modal_input.is_empty() {
                    Span::styled("<type or paste new secret here>", self.theme.muted())
                } else {
                    Span::styled(
                        format!(
                            "{masked_input} ({} chars entered)",
                            self.key_modal_input.len()
                        ),
                        self.theme.prompt(),
                    )
                },
            ]),
        ];
        frame.render_widget(Paragraph::new(input_lines), chunks[1]);

        // Section 3: Shortcuts footer
        let footer = Line::from(Span::styled(
            " Tab/↑↓ Select Provider · Type Key · Enter Save to .env · Ctrl+U Clear · Esc Close",
            self.theme.muted(),
        ));
        frame.render_widget(Paragraph::new(footer), chunks[2]);
    }

    fn render_skills_modal(&self, frame: &mut Frame, area: Rect) {
        let modal_area = centered_rect(80, 75, area);
        frame.render_widget(Clear, modal_area);

        let outer = Block::default()
            .title(" ◆ Pandora Skills & Domain Harnesses Hub (Space to toggle · Enter to save · Esc to close) ")
            .borders(Borders::ALL)
            .border_type(BorderType::Double)
            .border_style(self.theme.accent());
        let inner = outer.inner(modal_area);
        frame.render_widget(outer, modal_area);

        if inner.height < 6 || inner.width < 20 {
            return;
        }

        let main_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(2),
                Constraint::Min(6),
                Constraint::Length(1),
            ])
            .split(inner);

        // Section 1: Search bar
        let query_str = self.skills_modal_query.iter().collect::<String>();
        let search_line = Line::from(vec![
            Span::styled(" Filter: ", self.theme.title()),
            Span::raw(&query_str),
            if query_str.is_empty() {
                Span::styled(
                    " (type to search skills, domains, or genes)",
                    self.theme.muted(),
                )
            } else {
                Span::raw("")
            },
        ]);
        frame.render_widget(
            Paragraph::new(search_line).block(Block::default().borders(Borders::BOTTOM)),
            main_chunks[0],
        );

        // Section 2: Split columns - Left: List, Right: Details
        let body_cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(58), Constraint::Percentage(42)])
            .split(main_chunks[1]);

        let filtered = self.filtered_skills();
        let max_items = usize::from(body_cols[0].height.max(1));
        let start = self
            .skills_modal_index
            .saturating_sub(max_items.saturating_sub(1));

        let items = filtered
            .iter()
            .enumerate()
            .skip(start)
            .take(max_items)
            .map(|(list_idx, &(_orig_idx, skill))| {
                let selected = list_idx == self.skills_modal_index;
                let check = if skill.enabled { "[✓]" } else { "[ ]" };
                let check_style = if skill.enabled {
                    self.theme.prompt()
                } else {
                    self.theme.muted()
                };
                let prefix = if selected { "▸ " } else { "  " };
                let style = if selected {
                    self.theme.title().add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                };
                let spans = vec![
                    Span::styled(
                        prefix,
                        if selected {
                            self.theme.accent()
                        } else {
                            self.theme.muted()
                        },
                    ),
                    Span::styled(format!("{check} "), check_style),
                    Span::styled(format!("{:<24}", truncate(skill.name, 24)), style),
                    Span::styled(format!(" [{}]", skill.category), self.theme.muted()),
                ];
                ListItem::new(Line::from(spans))
            })
            .collect::<Vec<_>>();

        frame.render_widget(
            List::new(items).block(
                Block::default()
                    .borders(Borders::RIGHT)
                    .border_style(self.theme.border()),
            ),
            body_cols[0],
        );

        // Right details pane
        if let Some(&(_orig_idx, selected_skill)) = filtered.get(self.skills_modal_index) {
            let details_lines = vec![
                Line::from(vec![
                    Span::styled(" Name:        ", self.theme.muted()),
                    Span::styled(
                        selected_skill.name,
                        self.theme.title().add_modifier(Modifier::BOLD),
                    ),
                ]),
                Line::from(vec![
                    Span::styled(" Category:    ", self.theme.muted()),
                    Span::styled(selected_skill.category, self.theme.accent()),
                ]),
                Line::from(vec![
                    Span::styled(" Skill ID:    ", self.theme.muted()),
                    Span::styled(selected_skill.id, self.theme.prompt()),
                ]),
                Line::from(vec![
                    Span::styled(" Status:      ", self.theme.muted()),
                    if selected_skill.enabled {
                        Span::styled(
                            "ACTIVE (ENABLED) [✓]",
                            self.theme.prompt().add_modifier(Modifier::BOLD),
                        )
                    } else {
                        Span::styled("INACTIVE (DISABLED) [ ]", self.theme.muted())
                    },
                ]),
                Line::from(""),
                Line::from(vec![Span::styled(" Description: ", self.theme.muted())]),
                Line::from(Span::raw(selected_skill.description)),
                Line::from(""),
                Line::from(vec![
                    Span::styled(" Policy:      ", self.theme.muted()),
                    Span::styled(
                        "ReferenceMonitor + Parliament Governed",
                        self.theme.warning(),
                    ),
                ]),
            ];
            frame.render_widget(Paragraph::new(details_lines), body_cols[1]);
        }

        // Section 3: Footer
        let footer = Line::from(Span::styled(
            " ↑↓ Navigate · Space Toggle Active · Type to Filter · Enter Apply & Save · Esc Close",
            self.theme.muted(),
        ));
        frame.render_widget(Paragraph::new(footer), main_chunks[2]);
    }

    fn render_diagnostics_modal(&self, frame: &mut Frame, area: Rect) {
        let modal_area = centered_rect(80, 75, area);
        frame.render_widget(Clear, modal_area);

        let outer = Block::default()
            .title(" 🔍 Real-Time LSP Diagnostics Watcher (/diagnostics) ")
            .borders(Borders::ALL)
            .border_type(BorderType::Double)
            .border_style(self.theme.accent());
        let inner = outer.inner(modal_area);
        frame.render_widget(outer, modal_area);

        if inner.height < 6 || inner.width < 20 {
            return;
        }

        let main_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(2),
                Constraint::Min(4),
                Constraint::Length(1),
            ])
            .split(inner);

        let (total_err, total_warn, total_info, diags) = {
            let snap = self
                .diagnostics_snapshot
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            (
                snap.total_errors,
                snap.total_warnings,
                snap.total_infos,
                snap.items.clone(),
            )
        };

        // Header summary
        let summary_spans = vec![
            Span::styled(" Status: ", self.theme.title()),
            if total_err > 0 {
                Span::styled(format!("🔴 {total_err} Error(s)   "), self.theme.error())
            } else {
                Span::styled("✓ 0 Errors   ", self.theme.prompt())
            },
            if total_warn > 0 {
                Span::styled(
                    format!("⚠️ {total_warn} Warning(s)   "),
                    self.theme.warning(),
                )
            } else {
                Span::styled("✓ 0 Warnings   ", self.theme.prompt())
            },
            Span::styled(
                format!("ℹ️ {total_info} Info/Hint(s)   "),
                self.theme.muted(),
            ),
            Span::styled(
                "· Background Poller: 300ms debounce daemon",
                self.theme.muted(),
            ),
        ];
        frame.render_widget(
            Paragraph::new(Line::from(summary_spans))
                .block(Block::default().borders(Borders::BOTTOM)),
            main_chunks[0],
        );

        // Diagnostics list
        if diags.is_empty() {
            let clean_msg = vec![
                Line::from(""),
                Line::from(Span::styled(
                    "  ✓ Workspace compiler diagnostics are completely clean.",
                    self.theme.prompt(),
                )),
                Line::from(Span::styled(
                    "    No syntax, type, or lint errors reported by active language servers.",
                    self.theme.muted(),
                )),
            ];
            frame.render_widget(Paragraph::new(clean_msg), main_chunks[1]);
        } else {
            let items: Vec<ListItem> = diags
                .iter()
                .enumerate()
                .map(|(idx, diag)| {
                    let is_selected = idx == self.diagnostics_modal_index;
                    let (severity_icon, severity_style) = match diag.severity {
                        LspDiagnosticSeverity::Error => ("🔴 ERR", self.theme.error()),
                        LspDiagnosticSeverity::Warning => ("⚠️ WARN", self.theme.warning()),
                        LspDiagnosticSeverity::Information => ("ℹ️ INFO", self.theme.prompt()),
                        LspDiagnosticSeverity::Hint => ("💡 HINT", self.theme.muted()),
                    };
                    let location = if let Some(rel) = &diag.relative_path {
                        format!(
                            "{}:{}:{}",
                            rel,
                            diag.range.start.line + 1,
                            diag.range.start.character + 1
                        )
                    } else {
                        format!(
                            "line {}:{}",
                            diag.range.start.line + 1,
                            diag.range.start.character + 1
                        )
                    };
                    let source_tag = diag.source.as_deref().unwrap_or("lsp");
                    let prefix = if is_selected { " ▶ " } else { "   " };
                    let line = Line::from(vec![
                        Span::styled(prefix, self.theme.accent()),
                        Span::styled(format!("[{severity_icon}] "), severity_style),
                        Span::styled(format!("[{location}] "), self.theme.muted()),
                        Span::styled(
                            &diag.message,
                            if is_selected {
                                self.theme.title()
                            } else {
                                Style::default()
                            },
                        ),
                        Span::styled(format!(" ({source_tag})"), self.theme.muted()),
                    ]);
                    let mut item = ListItem::new(line);
                    if is_selected {
                        item =
                            item.style(Style::default().bg(ratatui::style::Color::Rgb(30, 27, 46)));
                    }
                    item
                })
                .collect();
            frame.render_widget(List::new(items), main_chunks[1]);
        }

        // Footer
        let footer_spans = vec![
            Span::styled(" [↑/k / ↓/j] Navigate   ", self.theme.muted()),
            Span::styled(" [Esc/q] Close   ", self.theme.muted()),
            Span::styled(" [Enter] Dismiss modal", self.theme.muted()),
        ];
        frame.render_widget(Paragraph::new(Line::from(footer_spans)), main_chunks[2]);
    }

    fn render_palette_modal(&self, frame: &mut Frame, area: Rect) {
        let modal_area = centered_rect(72, 65, area);
        frame.render_widget(Clear, modal_area);

        let outer = Block::default()
            .title(" ◆ Command Palette (Type to filter · Enter to run · Esc to close) ")
            .borders(Borders::ALL)
            .border_type(BorderType::Double)
            .border_style(self.theme.accent());
        let inner = outer.inner(modal_area);
        frame.render_widget(outer, modal_area);

        if inner.height < 3 || inner.width < 10 {
            return;
        }

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(2), Constraint::Min(1)])
            .split(inner);

        let query_str = self.palette_query.iter().collect::<String>();
        let search_line = Line::from(vec![
            Span::styled(" Search: ", self.theme.title()),
            Span::raw(&query_str),
        ]);
        frame.render_widget(
            Paragraph::new(search_line).block(Block::default().borders(Borders::BOTTOM)),
            chunks[0],
        );

        let entries = self.filtered_palette_entries();
        let max_items = usize::from(chunks[1].height.max(1));
        let start = self
            .palette_index
            .saturating_sub(max_items.saturating_sub(1));
        let items = entries
            .iter()
            .enumerate()
            .skip(start)
            .take(max_items)
            .map(|(idx, entry)| {
                let selected = idx == self.palette_index;
                let prefix = if selected { " ▸ " } else { "   " };
                let line_text = format!(
                    "{prefix}{:<20} [{}] {}",
                    entry.command, entry.category, entry.description
                );
                let style = if selected {
                    self.theme.title()
                } else {
                    Style::default()
                };
                ListItem::new(truncate(&line_text, usize::from(chunks[1].width))).style(style)
            })
            .collect::<Vec<_>>();

        frame.render_widget(List::new(items), chunks[1]);
    }
}

fn style_transcript_line(line: &str, width: usize, theme: TuiTheme) -> Line<'static> {
    let text = truncate(line, width);
    if let Some(rest) = text.strip_prefix("you> ") {
        Line::from(vec![
            Span::styled("👤 YOU ▸ ", theme.prompt().add_modifier(Modifier::BOLD)),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("pandora> ") {
        Line::from(vec![
            Span::styled("🤖 PANDORA ▸ ", theme.title().add_modifier(Modifier::BOLD)),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("skills> ") {
        Line::from(vec![
            Span::styled("⚡ SKILLS ▸ ", theme.accent().add_modifier(Modifier::BOLD)),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("tools> ") {
        Line::from(vec![
            Span::styled("🛠️ TOOLS ▸ ", theme.accent().add_modifier(Modifier::BOLD)),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("key> ") {
        Line::from(vec![
            Span::styled("🔑 VAULT ▸ ", theme.prompt().add_modifier(Modifier::BOLD)),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("approval> ") {
        Line::from(vec![
            Span::styled(
                "🛡️ PARLIAMENT ▸ ",
                theme.warning().add_modifier(Modifier::BOLD),
            ),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("error> ") {
        Line::from(vec![
            Span::styled("❌ ERROR ▸ ", theme.error().add_modifier(Modifier::BOLD)),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("model> ") {
        Line::from(vec![
            Span::styled("🧠 MODEL ▸ ", theme.prompt().add_modifier(Modifier::BOLD)),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("config> ") {
        Line::from(vec![
            Span::styled("config> ", theme.title()),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("setup> ") {
        Line::from(vec![
            Span::styled("setup> ", theme.prompt()),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("stash> ") {
        Line::from(vec![
            Span::styled("stash> ", theme.accent()),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("focus> ") {
        Line::from(vec![
            Span::styled("focus> ", theme.title()),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("dock> ") {
        Line::from(vec![
            Span::styled("dock> ", theme.title()),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("effort> ") {
        Line::from(vec![
            Span::styled(
                "⚡ REASONING ▸ ",
                theme.accent().add_modifier(Modifier::BOLD),
            ),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("session> ") {
        Line::from(vec![
            Span::styled("session> ", theme.prompt()),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("todos> ") {
        Line::from(vec![
            Span::styled("todos> ", theme.title()),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("usage> ") {
        Line::from(vec![
            Span::styled("usage> ", theme.prompt()),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("info> ") {
        Line::from(vec![
            Span::styled("info> ", theme.title()),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("hotkeys> ") {
        Line::from(vec![
            Span::styled("hotkeys> ", theme.accent()),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("bookmark> ") {
        Line::from(vec![
            Span::styled("bookmark> ", theme.prompt()),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("hill-climb> ") {
        Line::from(vec![
            Span::styled("hill-climb> ", theme.prompt()),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("confidence> ") {
        Line::from(vec![
            Span::styled("confidence> ", theme.title()),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("autopoke> ") {
        Line::from(vec![
            Span::styled("autopoke> ", theme.accent()),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("selfdev> ") {
        Line::from(vec![
            Span::styled("selfdev> ", theme.title()),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("provider> ") {
        Line::from(vec![
            Span::styled("provider> ", theme.prompt()),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("oauth> ") {
        Line::from(vec![
            Span::styled("oauth> ", theme.title()),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("account> ") {
        Line::from(vec![
            Span::styled("account> ", theme.accent()),
            Span::raw(rest.to_owned()),
        ])
    } else if let Some(rest) = text.strip_prefix("backdrop> ") {
        Line::from(vec![
            Span::styled("backdrop> ", theme.title()),
            Span::raw(rest.to_owned()),
        ])
    } else if text.starts_with('+') && !text.starts_with("+++") {
        Line::from(Span::styled(text, theme.prompt()))
    } else if text.starts_with('-') && !text.starts_with("---") {
        Line::from(Span::styled(text, theme.error()))
    } else if text.starts_with("@@") {
        Line::from(Span::styled(text, theme.title()))
    } else {
        Line::from(text)
    }
}

fn detect_git_branch(workspace_dir: &std::path::Path) -> String {
    let mut current = Some(workspace_dir);
    while let Some(dir) = current {
        let head_path = dir.join(".git").join("HEAD");
        if let Ok(content) = std::fs::read_to_string(&head_path) {
            let trimmed = content.trim();
            if let Some(branch) = trimmed.strip_prefix("ref: refs/heads/") {
                return branch.trim().to_owned();
            }
            if trimmed.len() >= 7 {
                return trimmed[..7].to_owned();
            }
        }
        current = dir.parent();
    }
    "main".to_owned()
}

fn fuzzy_subsequence(needle: &str, haystack: &str) -> bool {
    let mut hay_chars = haystack.chars();
    for n in needle.chars() {
        if !hay_chars.any(|h| h == n) {
            return false;
        }
    }
    true
}

fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vertical[1])[1]
}

fn update_session(session_id: &mut Option<String>, value: Option<&Value>) {
    if let Some(value) = value.and_then(Value::as_str) {
        *session_id = Some(value.to_owned());
    }
}

fn visible_input(input: &[char], cursor: usize, width: usize) -> (String, u16) {
    let available = width.saturating_sub(2).max(1);
    let start = cursor.saturating_sub(available);
    let end = min(input.len(), start + available);
    let visible = input[start..end].iter().collect::<String>();
    let cursor = min(2 + cursor.saturating_sub(start), width.saturating_sub(1));
    (visible, cursor as u16)
}

fn wrap_message(message: &str, width: usize, output: &mut Vec<String>) {
    let width = width.max(1);
    let mut line = String::new();
    for character in clean_text(message).chars() {
        if character == '\n' || line.chars().count() >= width {
            output.push(line);
            line = String::new();
            if character == '\n' {
                continue;
            }
        }
        line.push(character);
    }
    if !line.is_empty() || output.is_empty() {
        output.push(line);
    }
}

fn truncate(value: &str, width: usize) -> String {
    value.chars().take(width).collect()
}

fn clean_text(value: &str) -> String {
    value
        .chars()
        .filter(|character| *character == '\n' || *character == '\t' || !character.is_control())
        .take(MAX_DISPLAY_CHARS)
        .collect()
}

fn terminal_error(error: impl std::fmt::Display) -> CliError {
    CliError::internal(format!("terminal error: {error}"), json!({}))
}

#[cfg(test)]
mod tests {
    use super::{
        AgentCheckpoint, AgentCheckpointKind, AgentControlStop, AgentRunControl, App,
        MAX_TUI_HISTORY, MAX_TUI_MESSAGES, Ordering, SteerableRunControl, TuiActivity, TuiTab,
        TuiTheme, visible_input, wrap_message,
    };
    use crate::commands::ParsedArgs;
    use crossterm::event::{
        KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };
    use ratatui::{Terminal, backend::TestBackend};
    use std::collections::BTreeMap;

    fn app() -> App {
        App::new(
            ParsedArgs {
                values: BTreeMap::new(),
                positionals: Vec::new(),
            },
            TuiTheme::Auto,
        )
    }

    #[test]
    fn visible_input_keeps_cursor_inside_the_window() {
        let input = "abcdefgh".chars().collect::<Vec<_>>();
        let (visible, cursor) = visible_input(&input, 8, 6);
        assert_eq!(visible, "efgh");
        assert_eq!(cursor, 5);
    }

    #[test]
    fn wrapped_messages_preserve_newlines() {
        let mut lines = Vec::new();
        wrap_message("one\ntwo", 20, &mut lines);
        assert_eq!(lines, ["one", "two"]);
    }

    #[test]
    fn help_lists_approval_commands() {
        let mut app = app();
        app.input = "/help".chars().collect();
        app.submit();
        assert!(
            app.messages
                .iter()
                .any(|message| message == "/approve    approve and resume the pending task")
        );
        assert!(
            app.messages
                .iter()
                .any(|message| message == "/deny       deny the pending task")
        );
    }

    #[test]
    fn help_lists_every_coding_workflow_alias() {
        let mut app = app();
        app.input = "/help".chars().collect();
        app.submit();
        assert!(app.messages.iter().any(|message| {
            message == "/audit, /argus-review, /debt, /measure, /guide run workflow Genes"
        }));
    }

    #[test]
    fn help_exposes_package_and_domain_starter_discovery() {
        let mut app = app();
        app.input = "/help".chars().collect();
        app.submit();

        assert!(
            app.messages
                .iter()
                .any(|message| message == "/packages   list locally admitted package identities")
        );
        assert!(app.messages.iter().any(|message| {
            message == "/distribution list verified downloads and their trust/admission state"
        }));
        assert!(app.messages.iter().any(|message| {
            message == "/domain-starter show the safe Domain Harness scaffold workflow"
        }));
        assert!(app.messages.iter().any(|message| {
            message == "/meta-starter show the safe Meta Harness scaffold workflow"
        }));
        assert!(app.messages.iter().any(|message| {
            message == "/gene-pack  show the declarative Gene pack evaluation workflow"
        }));
        assert!(app.messages.iter().any(|message| {
            message == "/canary-loop show the governed scheduled-canary workflow"
        }));
        assert!(app.messages.iter().any(|message| {
            message
                == "/rollout ID inspect staged rollout budgets, scorecards, approvals, and evidence"
        }));
        assert!(app.messages.iter().any(|message| {
            message == "/memory-retention show the scoped revoked-record compaction workflow"
        }));
        assert!(app.messages.iter().any(|message| {
            message == "/memory-transfer show the cross-project consolidation policy"
        }));
        assert!(app.messages.iter().any(|message| {
            message == "/storage-lifecycle show provider lifecycle evidence commands"
        }));
        assert!(app.messages.iter().any(|message| {
            message == "/trust-transparency show trust and admission evidence commands"
        }));
        assert!(app.messages.iter().any(|message| {
            message == "/fleet-health show the local privacy-safe operations snapshot"
        }));
    }

    #[test]
    fn distribution_command_exposes_the_inert_verified_cache() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("test clock must follow the Unix epoch")
            .as_nanos();
        let data_dir = std::env::temp_dir().join(format!(
            "pandora-tui-distribution-{}-{nonce}",
            std::process::id()
        ));
        let mut values = BTreeMap::new();
        values.insert(
            "data-dir".to_owned(),
            data_dir.to_string_lossy().into_owned(),
        );
        let mut app = App::new(
            ParsedArgs {
                values,
                positionals: Vec::new(),
            },
            TuiTheme::Auto,
        );
        app.input = "/distribution".chars().collect();
        app.submit();

        assert!(
            app.messages
                .iter()
                .any(|message| message == "distribution> no verified downloads cached")
        );
        assert_eq!(app.activity, TuiActivity::Success);
        let _ = std::fs::remove_dir_all(data_dir);
    }

    #[test]
    fn rollout_command_requires_an_exact_proposal_id() {
        let mut app = app();
        app.input = "/rollout".chars().collect();
        app.submit();

        assert!(
            app.messages
                .iter()
                .any(|message| message == "usage> /rollout <proposal-id>")
        );
        assert_eq!(app.activity, TuiActivity::Idle);
    }

    #[test]
    fn domain_starter_command_is_guidance_only() {
        let mut app = app();
        app.input = "/domain-starter".chars().collect();
        app.submit();

        assert!(app.messages.iter().any(|message| {
            message == "starter> pandora package scaffold domain-harness --output <new-directory>"
        }));
        assert_eq!(app.activity, TuiActivity::Idle);
        assert_eq!(app.run_args("inspect", None), ["--agent", "inspect"]);
    }

    #[test]
    fn meta_starter_command_is_guidance_only() {
        let mut app = app();
        app.input = "/meta-starter".chars().collect();
        app.submit();

        assert!(app.messages.iter().any(|message| {
            message == "starter> pandora package scaffold meta-harness --output <new-directory>"
        }));
        assert!(app.messages.iter().any(|message| {
            message == "starter> composition-only; exact Domains must be enabled before --yes"
        }));
        assert_eq!(app.activity, TuiActivity::Idle);
        assert_eq!(app.run_args("inspect", None), ["--agent", "inspect"]);
    }

    #[test]
    fn harness_command_shows_summary() {
        let mut app = app();
        app.input = "/harness".chars().collect();
        app.submit();

        assert!(
            app.messages
                .iter()
                .any(|message| { message.contains("Harness² 8-Component Tree") })
        );
        assert!(
            app.messages
                .iter()
                .any(|message| { message.contains("Propose-Probe-Compose") })
        );
        assert_eq!(app.activity, TuiActivity::Idle);
    }

    #[test]
    fn dsrs_command_shows_summary() {
        let mut app = app();
        app.input = "/dsrs".chars().collect();
        app.submit();

        assert!(
            app.messages
                .iter()
                .any(|message| { message.contains("Declarative Structured Reasoning") })
        );
        assert_eq!(app.activity, TuiActivity::Idle);
    }

    #[test]
    fn gepa_command_shows_summary() {
        let mut app = app();
        app.input = "/gepa".chars().collect();
        app.submit();

        assert!(
            app.messages
                .iter()
                .any(|message| { message.contains("Genetic-Pareto (GEPA) Optimizer") })
        );
        assert_eq!(app.activity, TuiActivity::Idle);
    }

    #[test]
    fn gene_pack_command_is_guidance_only() {
        let mut app = app();
        app.input = "/gene-pack".chars().collect();
        app.submit();

        assert!(app.messages.iter().any(|message| {
            message
                == "gene-pack> validate and admit sdk/gene-pack examples; every Gene starts disabled"
        }));
        assert!(app.messages.iter().any(|message| {
            message
                == "gene-pack> declared effects still require Parliament, approval, and a one-shot permit"
        }));
        assert_eq!(app.activity, TuiActivity::Idle);
    }

    #[test]
    fn canary_loop_command_is_guidance_only() {
        let mut app = app();
        app.input = "/canary-loop".chars().collect();
        app.submit();

        assert!(app.messages.iter().any(|message| {
            message
                == "canary> register a reviewed suite, stage the approved proposal, then create an evaluation schedule with --proposal"
        }));
        assert!(app.messages.iter().any(|message| {
            message
                == "canary> the one-shot run records report evidence and stops before explicit evolution activate"
        }));
        assert_eq!(app.activity, TuiActivity::Idle);
    }

    #[test]
    fn memory_retention_command_is_guidance_only() {
        let mut app = app();
        app.input = "/memory-retention".chars().collect();
        app.submit();

        assert!(app.messages.iter().any(|message| {
            message
                == "memory> preview scoped revoked records with memory compact --before <unix-seconds>"
        }));
        assert!(app.messages.iter().any(|message| {
            message.contains("tombstones and audit remain")
                && message.contains("backups, and snapshots")
        }));
        assert_eq!(app.activity, TuiActivity::Idle);
    }

    #[test]
    fn memory_transfer_command_is_guidance_only() {
        let mut app = app();
        app.input = "/memory-transfer".chars().collect();
        app.submit();

        assert!(app.messages.iter().any(|message| {
            message.contains("exact source/target workspace IDs")
                && message.contains("--conflict reject|keep-target")
        }));
        assert!(app.messages.iter().any(|message| {
            message.contains("never overwrites") && message.contains("tombstoned IDs")
        }));
        assert_eq!(app.activity, TuiActivity::Idle);
    }

    #[test]
    fn storage_lifecycle_command_is_guidance_only() {
        let mut app = app();
        app.input = "/storage-lifecycle".chars().collect();
        app.submit();

        assert!(app.messages.iter().any(|message| {
            message.contains("backup lifecycle preview")
                && message.contains("record --input <manifest> --yes")
        }));
        assert!(app.messages.iter().any(|message| {
            message.contains("outside the runtime")
                && message.contains("not secure-erasure guarantees")
        }));
        assert_eq!(app.activity, TuiActivity::Idle);
    }

    #[test]
    fn trust_transparency_command_is_guidance_only() {
        let mut app = app();
        app.input = "/trust-transparency".chars().collect();
        app.submit();

        assert!(app.messages.iter().any(|message| {
            message.contains("package transparency list")
                && message.contains("admission allow/deny decisions")
        }));
        assert!(app.messages.iter().any(|message| {
            message.contains("transparency inspect --sequence <id>")
                && message.contains("grants no runtime authority")
        }));
        assert_eq!(app.activity, TuiActivity::Idle);
    }

    #[test]
    fn fleet_health_command_renders_only_the_bounded_operations_summary() {
        let data_dir =
            std::env::temp_dir().join(format!("pandora-tui-fleet-health-{}", std::process::id()));
        let mut values = BTreeMap::new();
        values.insert(
            "data-dir".to_owned(),
            data_dir.to_string_lossy().into_owned(),
        );
        let mut app = App::new(
            ParsedArgs {
                values,
                positionals: Vec::new(),
            },
            TuiTheme::Auto,
        );
        app.input = "/fleet-health".chars().collect();
        app.submit();

        assert!(
            app.messages
                .iter()
                .any(|message| message.starts_with("fleet> idle"))
        );
        assert!(app.messages.iter().any(|message| {
            message.contains("0 governed run(s)")
                && message.contains("actual cost 0 micros")
                && message
                    .contains("prompts, outputs, credentials, and hidden reasoning are excluded")
        }));
        assert_eq!(app.activity, TuiActivity::Success);
        let _ = std::fs::remove_dir_all(data_dir);
    }

    #[test]
    fn theme_command_changes_presentation_without_runtime_arguments() {
        let mut app = app();
        app.input = "/theme mono".chars().collect();
        app.submit();

        assert_eq!(app.theme, TuiTheme::Mono);
        assert_eq!(
            app.messages.last().map(String::as_str),
            Some("theme> mono (presentation only)")
        );
        assert_eq!(app.run_args("inspect", None), ["--agent", "inspect"]);
    }

    #[test]
    fn invalid_theme_fails_closed_to_the_current_palette() {
        let mut app = app();
        app.input = "/theme executable".chars().collect();
        app.submit();

        assert_eq!(app.theme, TuiTheme::Auto);
        assert!(
            app.messages
                .last()
                .is_some_and(|message| message.contains("expected auto, dark, light, or mono"))
        );
    }

    #[test]
    fn activity_command_exposes_only_the_typed_public_state() {
        let mut app = app();
        app.activity = TuiActivity::Waiting;
        app.input = "/activity".chars().collect();
        app.submit();

        assert_eq!(
            app.messages.last().map(String::as_str),
            Some("activity> waiting (typed public state only)")
        );
        assert_eq!(app.run_args("inspect", None), ["--agent", "inspect"]);
    }

    #[test]
    fn tui_mode_hotswap_updates_governance_mode_and_run_args() {
        let mut app = app();
        app.input = "/mode read-only".chars().collect();
        app.submit();

        assert_eq!(app.governance_mode, pandora_types::GovernanceMode::ReadOnly);
        assert!(app.mode_explicit);
        assert_eq!(
            app.run_args("inspect", None),
            ["--agent", "--mode", "read-only", "inspect"]
        );
    }

    #[test]
    fn approval_commands_report_when_no_task_is_pending() {
        let mut app = app();
        app.input = "/approve".chars().collect();
        app.submit();
        assert_eq!(
            app.messages.last().map(String::as_str),
            Some("approval> no pending approval")
        );
    }

    #[test]
    fn approval_id_is_forwarded_when_resuming_a_task() {
        let app = app();
        assert_eq!(
            app.run_args("patch:README.md:updated", Some("approval-1")),
            [
                "--agent",
                "--approval",
                "approval-1",
                "patch:README.md:updated"
            ]
        );
    }

    #[test]
    fn transcript_keeps_only_the_newest_bounded_messages() {
        let mut app = app();
        for index in 0..(MAX_TUI_MESSAGES + 2) {
            app.push_message(format!("message-{index}"));
        }

        assert_eq!(app.messages.len(), MAX_TUI_MESSAGES);
        assert_eq!(app.messages.first().map(String::as_str), Some("message-2"));
        assert_eq!(app.messages.last().map(String::as_str), Some("message-513"));
    }

    #[test]
    fn history_keeps_only_the_newest_bounded_tasks() {
        let mut app = app();
        for index in 0..(MAX_TUI_HISTORY + 2) {
            app.remember_history(&format!("task-{index}"));
        }

        assert_eq!(app.history.len(), MAX_TUI_HISTORY);
        assert_eq!(app.history.first().map(String::as_str), Some("task-2"));
        assert_eq!(app.history.last().map(String::as_str), Some("task-101"));
    }

    #[test]
    fn ratatui_renderer_draws_the_initial_screen() {
        let backend = TestBackend::new(60, 12);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        let app = app();

        terminal
            .draw(|frame| app.render(frame))
            .expect("render initial TUI");

        let rendered = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("PANDORA TUI"));
        assert!(rendered.contains("Enter a task"));
    }

    #[test]
    fn wide_dashboard_renders_tabs_and_telemetry_sidebar() {
        let backend = TestBackend::new(120, 30);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        let mut app = app();
        app.active_tab = TuiTab::Console;
        app.sidebar_visible = true;

        terminal
            .draw(|frame| app.render(frame))
            .expect("render wide TUI");

        let rendered = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("PANDORA TUI"));
        assert!(rendered.contains(env!("CARGO_PKG_VERSION")));
        assert!(rendered.contains("1:Console"));
        assert!(rendered.contains("2:Kanban & Fleet"));
        assert!(rendered.contains("3:Memory & Graph"));
        assert!(rendered.contains("4:Governance & Trust"));
        assert!(rendered.contains("Activity Cadence"));
        assert!(rendered.contains("Turn Budget"));
        assert!(rendered.contains("Runtime Telemetry"));
    }

    #[test]
    fn tab_switching_renders_kanban_memory_and_governance_views() {
        let backend = TestBackend::new(120, 30);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        let mut app = app();

        app.input = "/tab kanban".chars().collect();
        app.submit();
        assert_eq!(app.active_tab, TuiTab::Kanban);
        terminal.draw(|frame| app.render(frame)).unwrap();
        let kanban_view = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(kanban_view.contains("IN PROGRESS"));
        assert!(kanban_view.contains("Fleet Operations"));

        app.input = "/tab memory".chars().collect();
        app.submit();
        assert_eq!(app.active_tab, TuiTab::Memory);
        terminal.draw(|frame| app.render(frame)).unwrap();
        let memory_view = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(memory_view.contains("5-Tier Layered Memory Architecture"));
        assert!(memory_view.contains("L0 Working Buffer"));

        app.input = "/tab governance".chars().collect();
        app.submit();
        assert_eq!(app.active_tab, TuiTab::Governance);
        terminal.draw(|frame| app.render(frame)).unwrap();
        let gov_view = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(gov_view.contains("Tripartite Constitutional Governance"));
        assert!(gov_view.contains("Supply-Chain Trust & Approvals"));
    }

    #[test]
    fn command_palette_filters_and_executes_selected_command() {
        let backend = TestBackend::new(120, 30);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        let mut app = app();

        // Open palette with Ctrl+P
        app.handle_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL));
        assert!(app.palette_open);

        // Type "mono" to filter to "/theme mono"
        for ch in "mono".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        let filtered = app.filtered_palette_entries();
        assert!(!filtered.is_empty());
        assert_eq!(filtered[0].command, "/theme mono");

        // Render modal overlay
        terminal.draw(|frame| app.render(frame)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("Command Palette"));

        // Press Enter to execute "/theme mono"
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!app.palette_open);
        assert_eq!(app.theme, TuiTheme::Mono);
    }

    #[test]
    fn readline_shortcuts_manipulate_input_buffer() {
        let mut app = app();
        app.input = "hello world".chars().collect();
        app.cursor = app.input.len();

        // Ctrl+W deletes "world"
        app.handle_key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
        assert_eq!(app.input.iter().collect::<String>(), "hello ");

        // Ctrl+A moves cursor to 0
        app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
        assert_eq!(app.cursor, 0);

        // Ctrl+K truncates from cursor
        app.handle_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert!(app.input.is_empty());
    }

    #[test]
    fn key_release_events_are_ignored_to_prevent_double_input() {
        let mut app = app();
        app.handle_key(KeyEvent::new_with_kind(
            KeyCode::Char('/'),
            KeyModifiers::NONE,
            super::KeyEventKind::Press,
        ));
        app.handle_key(KeyEvent::new_with_kind(
            KeyCode::Char('/'),
            KeyModifiers::NONE,
            super::KeyEventKind::Release,
        ));
        assert_eq!(app.input.iter().collect::<String>(), "/");
    }

    #[test]
    fn model_picker_and_dotenv_key_workflow() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("test clock must follow the Unix epoch")
            .as_nanos();
        let temp_dir = std::env::temp_dir().join(format!(
            "pandora-tui-model-picker-{}-{nonce}",
            std::process::id()
        ));
        let config_path = temp_dir.join("config.json");
        let data_dir = temp_dir.join("data");
        let workspace_dir = temp_dir.join("workspace");
        let mut values = BTreeMap::new();
        values.insert(
            "config".to_owned(),
            config_path.to_string_lossy().into_owned(),
        );
        values.insert(
            "data-dir".to_owned(),
            data_dir.to_string_lossy().into_owned(),
        );
        values.insert(
            "workspace".to_owned(),
            workspace_dir.to_string_lossy().into_owned(),
        );
        let mut app = App::new(
            ParsedArgs {
                values,
                positionals: Vec::new(),
            },
            TuiTheme::Auto,
        );

        // Open Pandora Model Picker with Ctrl+M
        app.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::CONTROL));
        assert!(app.model_picker_open);

        // Filter to "nous:Hermes-3-Llama-3.1-70B"
        for ch in "nous:Hermes-3-Llama-3.1-70B".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!app.model_picker_open);
        assert_eq!(app.active_provider_label, "nous");
        assert_eq!(app.active_model_label, "Hermes-3-Llama-3.1-70B");
        assert_eq!(app.active_api_key_env, "NOUS_API_KEY");

        // Save API key via /key command into .env and verify it is ready & redacted from history
        app.input = "/key sk-nous-test-secret-9876".chars().collect();
        app.submit();
        assert!(app.credential_ready);
        assert!(
            app.messages
                .iter()
                .any(|m| m.contains("key> saved 'NOUS_API_KEY' (••••9876)"))
        );
        assert!(
            !app.history
                .iter()
                .any(|h| h.contains("sk-nous-test-secret"))
        );

        // Verify /config set model.default switches to ollama local model
        app.input = "/config set model.default ollama:qwen2.5-coder:32b"
            .chars()
            .collect();
        app.submit();
        assert_eq!(app.active_provider_label, "ollama");
        assert_eq!(app.active_model_label, "qwen2.5-coder:32b");
        assert!(app.credential_ready);

        // Verify slash command autocomplete via Tab
        app.input = "/foc".chars().collect();
        app.cursor = app.input.len();
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.input.iter().collect::<String>(), "/focus ");

        let _ = std::fs::remove_dir_all(temp_dir);
    }

    #[test]
    fn test_goal_command_engages_autonomous_mode_and_max_effort() {
        let mut app = app();
        app.governance_mode = pandora_types::GovernanceMode::Supervised;
        app.effort = super::ReasoningEffort::Low;

        // 1. Bare /goal shows usage
        app.input = "/goal".chars().collect();
        app.submit();
        assert!(
            app.messages
                .iter()
                .any(|m| m.contains("Long-Horizon Autonomous Task Execution"))
        );

        // 2. /goal with objective elevates governance mode and effort
        app.input = "/goal Implement verified caching layer".chars().collect();
        app.submit();
        assert_eq!(
            app.governance_mode,
            pandora_types::GovernanceMode::Autonomous
        );
        assert_eq!(app.effort, super::ReasoningEffort::Max);
        assert!(
            app.messages
                .iter()
                .any(|m| m.contains("Long-horizon autonomous execution engaged"))
        );
    }

    #[test]
    fn test_branch_and_pr_slash_commands() {
        let mut app = app();

        // 1. /pr bare shows usage/examples
        app.input = "/pr".chars().collect();
        app.submit();
        assert!(
            app.messages
                .iter()
                .any(|m| m.contains("Isolated Worktree Pull Request Lifecycle"))
        );

        // 2. /branch bare executes list
        app.input = "/branch".chars().collect();
        app.submit();
        assert!(
            app.messages
                .iter()
                .any(|m| m.contains("branch>") || m.contains("error>"))
        );
    }

    #[test]
    fn tui_branding_uses_pandora_and_supports_stash_and_autocomplete_navigation() {
        let backend = TestBackend::new(120, 30);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        let mut app = app();

        app.input = "/help".chars().collect();
        app.submit();
        for msg in &app.messages {
            assert!(
                !msg.contains("Hermes"),
                "unexpected external branding in help message: {msg}"
            );
        }

        app.work_dock_open = true;
        app.sidebar_visible = true;
        terminal.draw(|frame| app.render(frame)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("Quick Shortcuts:"));
        assert!(rendered.contains("Pandora Live Work Dock"));
        assert!(!rendered.contains("Hermes"));

        // Prompt stash round-trip via Ctrl+S
        app.input = "investigate memory consolidation".chars().collect();
        app.cursor = app.input.len();
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
        assert!(app.input.is_empty());
        assert_eq!(app.draft_stash.len(), 1);

        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
        assert_eq!(
            app.input.iter().collect::<String>(),
            "investigate memory consolidation"
        );
        assert!(app.draft_stash.is_empty());

        // Arrow-key navigation inside floating autocomplete popover + Tab completion
        app.input = "/m".chars().collect();
        app.cursor = app.input.len();
        let suggestions = app.active_autocomplete_suggestions();
        assert!(suggestions.len() >= 2);
        let second_cmd = suggestions[1].0.clone();
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.autocomplete_index, 1);
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(
            app.input.iter().collect::<String>(),
            format!("{second_cmd} ")
        );

        // Direct Gene mode (`!`) detection and autocomplete
        app.input = "!st".chars().collect();
        app.cursor = app.input.len();
        assert_eq!(
            super::ComposerMode::from_input(&app.input),
            super::ComposerMode::DirectGene
        );
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.input.iter().collect::<String>(), "!status ");

        // Reasoning effort cycling (Alt+Right / /effort)
        assert_eq!(app.effort, super::ReasoningEffort::Medium);
        app.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::ALT));
        assert_eq!(app.effort, super::ReasoningEffort::High);
        app.input = "/effort max".chars().collect();
        app.submit();
        assert_eq!(app.effort, super::ReasoningEffort::Max);

        // Session fork, rewind, and pinned todo/info cards (Alt+X / Alt+I)
        app.input = "/fork".chars().collect();
        app.submit();
        assert!(app.session_id.as_deref().unwrap_or("").contains("fork"));

        app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::ALT));
        assert!(app.todo_card_open);
        terminal.draw(|frame| app.render(frame)).unwrap();
        let card_rendered = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(card_rendered.contains("Pinned Session Cards"));

        // Hill-climb goal evaluation, confidence gate, autopoke, and selfdev commands
        app.input = "/hill-climb optimize parser latency below 5ms with cargo test"
            .chars()
            .collect();
        app.submit();
        assert!(
            app.messages
                .iter()
                .any(|m| m.contains("hill-climb> score 95/100 (PASS >= 90)"))
        );

        app.input = "/confidence".chars().collect();
        app.submit();
        assert!(
            app.messages
                .iter()
                .any(|m| m.contains("Stepped Confidence & Spike Check Gate"))
        );

        app.input = "/autopoke".chars().collect();
        app.submit();
        assert!(
            app.messages
                .iter()
                .any(|m| m.contains("Unfinished Todo Continuation Gate"))
        );

        app.input = "/selfdev".chars().collect();
        app.submit();
        assert!(
            app.messages
                .iter()
                .any(|m| m.contains("Pandora Governed Self-Development Workflow"))
        );

        // Backdrop mode cycling via Alt+B and /backdrop
        assert_eq!(
            app.backdrop_mode,
            super::super::tui_backdrop::BackdropMode::Subtle
        );
        app.handle_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::ALT));
        assert_eq!(
            app.backdrop_mode,
            super::super::tui_backdrop::BackdropMode::Vivid
        );
        app.input = "/backdrop off".chars().collect();
        app.submit();
        assert_eq!(
            app.backdrop_mode,
            super::super::tui_backdrop::BackdropMode::Off
        );
    }

    #[test]
    fn custom_provider_and_oauth_pkce_multi_account_workflow() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("test clock must follow the Unix epoch")
            .as_nanos();
        let temp_dir = std::env::temp_dir().join(format!(
            "pandora-tui-oauth-custom-{}-{nonce}",
            std::process::id()
        ));
        let config_path = temp_dir.join("config.json");
        let data_dir = temp_dir.join("data");
        let workspace_dir = temp_dir.join("workspace");
        let mut values = BTreeMap::new();
        values.insert(
            "config".to_owned(),
            config_path.to_string_lossy().into_owned(),
        );
        values.insert(
            "data-dir".to_owned(),
            data_dir.to_string_lossy().into_owned(),
        );
        values.insert(
            "workspace".to_owned(),
            workspace_dir.to_string_lossy().into_owned(),
        );
        let mut app = App::new(
            ParsedArgs {
                values,
                positionals: Vec::new(),
            },
            TuiTheme::Auto,
        );

        // 1. Add a custom OpenAI-compatible provider with --no-api-key
        app.input =
            "/provider add my-local-api http://localhost:8080/v1 custom-coder-7b --no-api-key"
                .chars()
                .collect();
        app.submit();
        assert_eq!(app.active_provider_label, "my-local-api");
        assert_eq!(app.active_model_label, "custom-coder-7b");
        assert!(app.credential_ready);

        // 2. Start OAuth PKCE S256 login flow for Claude (account 'work')
        app.input = "/login claude --account work".chars().collect();
        app.submit();
        assert!(
            app.messages
                .iter()
                .any(|m| m.contains("oauth> PKCE S256 flow started for 'claude' (account 'work'"))
        );

        // Read state from pending OAuth file to verify CSRF state validation on callback
        let pending_raw =
            std::fs::read_to_string(data_dir.join("oauth_pending.json")).expect("pending oauth");
        let pending_json: serde_json::Value =
            serde_json::from_str(&pending_raw).expect("valid json");
        let state = pending_json["state"].as_str().expect("state string");

        // 3. Complete OAuth callback
        app.input = format!(
            "/login callback http://127.0.0.1:1455/auth/callback?code=authcode9988&state={state}"
        )
        .chars()
        .collect();
        app.submit();
        assert_eq!(app.active_provider_label, "anthropic");
        assert!(app.credential_ready);
        assert!(
            app.messages
                .iter()
                .any(|m| m.contains("oauth> authenticated 'claude' (account 'work'"))
        );

        // 4. Add second account ('personal') and switch between accounts via /account
        app.input = "/login claude --account personal".chars().collect();
        app.submit();
        app.input = "/login callback sk-ant-personal-5544".chars().collect();
        app.submit();
        assert!(
            app.messages
                .iter()
                .any(|m| m.contains("account 'personal'"))
        );

        app.input = "/account claude work".chars().collect();
        app.submit();
        assert!(
            app.messages
                .iter()
                .any(|m| m.contains("account> switched active 'claude' account to 'work'"))
        );

        let _ = std::fs::remove_dir_all(temp_dir);
    }

    #[test]
    fn test_mouse_navigation_tabs_modals_input_and_scrollbar() {
        let mut app = app();
        let backend = ratatui::backend::TestBackend::new(120, 40);
        let mut terminal = Terminal::new(backend).expect("terminal created");
        terminal.draw(|f| app.render(f)).expect("draw frame");

        // 1. Tab clicks
        assert_eq!(app.active_tab, TuiTab::Console);
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 25,
            row: 1,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(app.active_tab, TuiTab::Kanban);

        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 45,
            row: 1,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(app.active_tab, TuiTab::Memory);

        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 70,
            row: 1,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(app.active_tab, TuiTab::Governance);

        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 5,
            row: 1,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(app.active_tab, TuiTab::Console);

        // 2. Brand click toggles welcome card
        assert!(app.welcome_card);
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 5,
            row: 0,
            modifiers: KeyModifiers::NONE,
        });
        assert!(!app.welcome_card);
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 5,
            row: 0,
            modifiers: KeyModifiers::NONE,
        });
        assert!(app.welcome_card);

        // 3. Model badge click opens model picker
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 110,
            row: 0,
            modifiers: KeyModifiers::NONE,
        });
        assert!(app.model_picker_open);

        // Click outside closes model picker
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 2,
            row: 2,
            modifiers: KeyModifiers::NONE,
        });
        assert!(!app.model_picker_open);

        // 4. Command palette clicks
        app.open_palette();
        assert!(app.palette_open);
        // Click outside closes palette
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 2,
            row: 2,
            modifiers: KeyModifiers::NONE,
        });
        assert!(!app.palette_open);

        // 5. Input box click & cursor positioning
        app.input = "navigate seamlessly".chars().collect();
        app.cursor = 0;
        // Input box is at row 38 in a 40-row terminal (sections[3] starts at 37)
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 11, // prompt is 2 chars + 1 border = 3
            row: 38,
            modifiers: KeyModifiers::NONE,
        });
        assert!(app.cursor > 0);

        // Right click clears input
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: 11,
            row: 38,
            modifiers: KeyModifiers::NONE,
        });
        assert!(app.input.is_empty());

        // 6. Scrollbar clicks on column 119
        assert_eq!(app.scroll_offset, 0);
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 119,
            row: 10, // top half -> scroll up
            modifiers: KeyModifiers::NONE,
        });
        assert!(app.scroll_offset > 0);

        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 119,
            row: 30, // bottom half -> scroll down
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(app.scroll_offset, 0);

        // 7. Middle click bookmarks
        assert!(app.scroll_bookmark.is_none());
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Middle),
            column: 20,
            row: 20,
            modifiers: KeyModifiers::NONE,
        });
        assert!(app.scroll_bookmark.is_some());
    }

    #[test]
    fn test_extreme_keyboard_navigation_and_shortcuts() {
        let mut app = app();

        // 1. Function Keys
        // F1: Palette
        assert!(!app.palette_open);
        app.handle_key(KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE));
        assert!(app.palette_open);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!app.palette_open);

        // F2: Model Picker
        assert!(!app.model_picker_open);
        app.handle_key(KeyEvent::new(KeyCode::F(2), KeyModifiers::NONE));
        assert!(app.model_picker_open);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!app.model_picker_open);

        // F3: Theme cycle
        let orig_theme = app.theme;
        app.handle_key(KeyEvent::new(KeyCode::F(3), KeyModifiers::NONE));
        assert_ne!(app.theme, orig_theme);

        // F4: Sidebar toggle
        let orig_sidebar = app.sidebar_visible;
        app.handle_key(KeyEvent::new(KeyCode::F(4), KeyModifiers::NONE));
        assert_ne!(app.sidebar_visible, orig_sidebar);

        // F6: Effort cycle
        let orig_effort = app.effort;
        app.handle_key(KeyEvent::new(KeyCode::F(6), KeyModifiers::NONE));
        assert_ne!(app.effort, orig_effort);

        // F7: Center layout
        let orig_center = app.centered_layout;
        app.handle_key(KeyEvent::new(KeyCode::F(7), KeyModifiers::NONE));
        assert_ne!(app.centered_layout, orig_center);

        // F8: Work dock
        assert!(!app.work_dock_open);
        app.handle_key(KeyEvent::new(KeyCode::F(8), KeyModifiers::NONE));
        assert!(app.work_dock_open);

        // F9: Todo card
        assert!(!app.todo_card_open);
        app.handle_key(KeyEvent::new(KeyCode::F(9), KeyModifiers::NONE));
        assert!(app.todo_card_open);

        // F10: Info card
        assert!(!app.info_card_open);
        app.handle_key(KeyEvent::new(KeyCode::F(10), KeyModifiers::NONE));
        assert!(app.info_card_open);

        // F11: Focus mode
        assert!(!app.focus_mode);
        app.handle_key(KeyEvent::new(KeyCode::F(11), KeyModifiers::NONE));
        assert!(app.focus_mode);

        // F12: Backdrop cycle
        let orig_backdrop = app.backdrop_mode;
        app.handle_key(KeyEvent::new(KeyCode::F(12), KeyModifiers::NONE));
        assert_ne!(app.backdrop_mode, orig_backdrop);

        // 2. Readline and word movements
        app.input = "alpha beta gamma".chars().collect();
        app.cursor = 0;

        // Word forward via Ctrl+Right
        app.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::CONTROL));
        assert_eq!(app.cursor, 5); // after "alpha"

        // Word forward via Alt+F
        app.handle_key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::ALT));
        assert_eq!(app.cursor, 10); // after "beta"

        // Word backward via Ctrl+Left
        app.handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL));
        assert_eq!(app.cursor, 6); // at "beta"

        // Word backward via Ctrl+Left again
        app.handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL));
        assert_eq!(app.cursor, 0); // at "alpha"

        // Jump to end of line via Ctrl+E
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::CONTROL));
        assert_eq!(app.cursor, 16);

        // Jump to start of line via Ctrl+A
        app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
        assert_eq!(app.cursor, 0);

        // Delete word forward via Alt+D
        app.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::ALT));
        assert_eq!(app.input.iter().collect::<String>(), " beta gamma");

        // Jump to end and delete word backward via Alt+Backspace
        app.cursor = app.input.len();
        app.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::ALT));
        assert_eq!(app.input.iter().collect::<String>(), " beta ");

        // 3. Transcript jumps
        assert_eq!(app.scroll_offset, 0);
        app.handle_key(KeyEvent::new(KeyCode::Home, KeyModifiers::CONTROL));
        assert!(app.scroll_offset > 0);
        app.handle_key(KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL));
        assert_eq!(app.scroll_offset, 0);

        // 4. Modal fast navigation
        app.open_palette();
        assert_eq!(app.palette_index, 0);
        app.handle_key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE));
        assert_eq!(app.palette_index, 5);
        app.handle_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE));
        assert!(app.palette_index > 5);
        app.handle_key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE));
        assert_eq!(app.palette_index, 0);
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.palette_index, 1);
        app.handle_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::NONE));
        assert_eq!(app.palette_index, 0);
    }

    #[test]
    fn test_tui_steer_pause_on_esc_and_ctrl_k() {
        let mut app = app();

        // 1. Esc during Working pauses execution and opens steer modal
        app.activity = TuiActivity::Working;
        assert!(!app.steer_modal_open);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.steer_modal_open);
        assert_eq!(app.activity, TuiActivity::Paused);
        assert!(app.steer_control.is_paused());
        assert!(
            app.messages
                .iter()
                .any(|m| m.contains("execution paused at checkpoint"))
        );

        // 2. Esc while in steer modal resumes execution
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!app.steer_modal_open);
        assert_eq!(app.activity, TuiActivity::Working);
        assert!(!app.steer_control.is_paused());
        assert!(app.messages.iter().any(|m| m.contains("resumed execution")));

        // 3. Ctrl+K during Working pauses execution
        app.activity = TuiActivity::Working;
        app.handle_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert!(app.steer_modal_open);
        assert_eq!(app.activity, TuiActivity::Paused);
        assert!(app.steer_control.is_paused());

        // 4. 'r' key resumes execution
        app.handle_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE));
        assert!(!app.steer_modal_open);
        assert_eq!(app.activity, TuiActivity::Working);
        assert!(!app.steer_control.is_paused());
    }

    #[test]
    fn test_tui_steer_guidance_injection_workflow() {
        let mut app = app();
        app.activity = TuiActivity::Working;
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.steer_modal_open);

        // Press 'g' to activate guidance input
        assert!(!app.steer_guidance_active);
        app.handle_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE));
        assert!(app.steer_guidance_active);

        // Submit empty guidance -> error
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.steer_guidance_active);
        assert_eq!(
            app.steer_status_message.as_deref(),
            Some("guidance instruction cannot be empty")
        );

        // Type guidance text
        for ch in "Stop editing parser.rs; fix the error in lexer.rs instead".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        assert_eq!(
            app.steer_guidance_input.iter().collect::<String>(),
            "Stop editing parser.rs; fix the error in lexer.rs instead"
        );

        // Submit guidance
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!app.steer_guidance_active);
        assert!(app.has_pending_guidance("lexer.rs"));
        assert!(
            app.messages
                .iter()
                .any(|m| m.contains("injected guidance") && m.contains("lexer.rs"))
        );

        // Direct programmatic guidance injection
        let res = app.inject_guidance("Ensure tests pass before committing");
        assert!(res.is_ok());
        assert!(app.has_pending_guidance("Ensure tests pass"));

        // Whitespace-only guidance rejected
        assert!(app.inject_guidance("   \t\n  ").is_err());
    }

    #[test]
    fn test_tui_steer_step_skip_advances_counter() {
        let mut app = app();
        app.activity = TuiActivity::Working;
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.steer_modal_open);

        // Skipping when no active tool -> clean rejection
        let no_tool_res = app.skip_current_step();
        assert!(no_tool_res.is_err());
        assert_eq!(
            no_tool_res.unwrap_err(),
            "no active in-flight tool call to skip"
        );

        // Set active tool step
        app.set_active_tool_step("workspace.patch", Some("{\"path\": \"src/parser.rs\"}"));
        assert_eq!(app.skipped_steps_count(), 0);

        // Press 's' to skip step
        let orig_turns = app.turns;
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE));
        assert_eq!(app.skipped_steps_count(), 1);
        assert_eq!(app.turns, orig_turns + 1);
        assert!(
            app.messages
                .iter()
                .any(|m| m.contains("skipped tool step: workspace.patch"))
        );

        // Synthetic result structure verification
        app.set_active_tool_step("workspace.replace", None);
        let skip_val = app.skip_current_step().expect("should skip active tool");
        assert_eq!(skip_val["status"], "skipped");
        assert!(skip_val["output"].as_str().unwrap().contains("bypassed"));
    }

    #[test]
    fn test_tui_steer_clean_rollback_restores_terminal() {
        let mut app = app();
        app.activity = TuiActivity::Working;
        app.session_id = Some("test-session-rollback-123".to_owned());
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.steer_modal_open);

        // Press 'b' to clean rollback and abort
        app.handle_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE));
        assert!(!app.steer_modal_open);
        assert_eq!(app.activity, TuiActivity::Idle);
        assert!(app.steer_control.is_cancelled());
        assert!(
            app.messages
                .iter()
                .any(|m| m.contains("execution cleanly aborted and rolled back")
                    && m.contains("test-session-rollback-123"))
        );
    }

    #[test]
    fn test_tui_steer_modal_keyboard_navigation_and_actions() {
        let mut app = app();
        app.open_steer_modal();
        assert!(app.steer_modal_open);
        assert_eq!(app.steer_selected_action, 0);

        // Tab cycles action forward: 0 -> 1 -> 2 -> 3 -> 0
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.steer_selected_action, 1);
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.steer_selected_action, 2);
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.steer_selected_action, 3);
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.steer_selected_action, 0);

        // BackTab cycles backward: 0 -> 3 -> 2 -> 1 -> 0
        app.handle_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::NONE));
        assert_eq!(app.steer_selected_action, 3);
        app.handle_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::NONE));
        assert_eq!(app.steer_selected_action, 2);

        // Enter on action 0 (Resume)
        app.steer_selected_action = 0;
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!app.steer_modal_open);
    }

    #[test]
    fn test_tui_steerable_run_control_checkpoint_lifecycle() {
        let control = SteerableRunControl::new();
        let usage = pandora_provider::TokenUsage::new(150, 60);

        // Normal checkpoint allows execution
        let cp_turn = AgentCheckpoint::new(AgentCheckpointKind::BeforeTurn, 1, 0, &usage);
        assert!(control.checkpoint(cp_turn).is_ok());
        assert_eq!(control.turn.load(Ordering::SeqCst), 1);
        assert_eq!(control.input_tokens.load(Ordering::SeqCst), 150);
        assert_eq!(control.output_tokens.load(Ordering::SeqCst), 60);

        // Pause control
        control.pause();
        assert!(control.is_paused());

        // BeforeEffectAuthorization checkpoint records timeline
        let cp_effect =
            AgentCheckpoint::new(AgentCheckpointKind::BeforeEffectAuthorization, 2, 1, &usage);
        assert!(control.checkpoint(cp_effect).is_ok());
        let inflight = control.inflight_state();
        assert_eq!(inflight.turn, 2);
        assert_eq!(inflight.tool_calls, 1);
        assert!(!inflight.timeline.is_empty());

        // Guidance injection on control
        let guidance = control
            .inject_guidance("Focus on fixing the type error")
            .unwrap();
        assert!(guidance.contains("OPERATOR GUIDANCE"));

        // Step skipping on control
        control.set_active_tool("workspace.patch", Some("file.rs"));
        let skip_res = control.skip_step().unwrap();
        assert_eq!(skip_res["status"], "skipped");

        // Cancel control
        control.cancel();
        assert!(control.is_cancelled());
        assert_eq!(
            control.checkpoint(cp_effect),
            Err(AgentControlStop::Cancelled)
        );

        // Rapid repeated calls consistently return Cancelled
        for _ in 0..10 {
            assert_eq!(
                control.checkpoint(cp_effect),
                Err(AgentControlStop::Cancelled)
            );
        }
    }

    #[test]
    fn test_tui_steer_slash_commands_pause_and_unpause() {
        let mut app = app();

        // /pause command pauses execution
        app.input = "/pause".chars().collect();
        app.submit();
        assert!(app.steer_modal_open);
        assert_eq!(app.activity, TuiActivity::Paused);

        // /unpause command resumes execution
        app.input = "/unpause".chars().collect();
        app.submit();
        assert!(!app.steer_modal_open);

        // /steer command opens steer modal
        app.input = "/steer".chars().collect();
        app.submit();
        assert!(app.steer_modal_open);
        assert_eq!(app.activity, TuiActivity::Paused);
    }

    #[test]
    fn test_tui_lsp_diagnostics_watcher_modal_and_shortcuts() {
        let mut app = app();

        // Initially diagnostics modal is closed
        assert!(!app.diagnostics_modal_open);

        // /diagnostics command opens modal
        app.input = "/diagnostics".chars().collect();
        app.submit();
        assert!(app.diagnostics_modal_open);

        // Esc closes modal
        let handled = app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!handled);
        assert!(!app.diagnostics_modal_open);

        // /lsp shortcut opens modal
        app.input = "/lsp".chars().collect();
        app.submit();
        assert!(app.diagnostics_modal_open);

        // 'q' closes modal
        let handled = app.handle_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE));
        assert!(!handled);
        assert!(!app.diagnostics_modal_open);

        // Populate mock diagnostics in snapshot
        {
            let mut snap = app.diagnostics_snapshot.lock().unwrap();
            snap.total_errors = 1;
            snap.total_warnings = 2;
            snap.items.push(pandora_types::LspDiagnostic::new(
                "file:///test.rs",
                pandora_types::LspRange::default(),
                pandora_types::LspDiagnosticSeverity::Error,
                "syntax error: unexpected token",
            ));
            snap.items.push(pandora_types::LspDiagnostic::new(
                "file:///test.rs",
                pandora_types::LspRange::default(),
                pandora_types::LspDiagnosticSeverity::Warning,
                "unused variable",
            ));
        }

        // Open modal and navigate items
        app.open_diagnostics_modal();
        assert!(app.diagnostics_modal_open);
        assert_eq!(app.diagnostics_modal_index, 0);

        // 'j' moves down
        app.handle_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE));
        assert_eq!(app.diagnostics_modal_index, 1);

        // 'k' moves up
        app.handle_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE));
        assert_eq!(app.diagnostics_modal_index, 0);

        // Enter dismisses modal
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!app.diagnostics_modal_open);
    }
}
