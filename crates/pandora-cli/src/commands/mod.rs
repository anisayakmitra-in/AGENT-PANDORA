use crate::output::{CliError, CommandResult};
use pandora_runtime::config::{ConfigError, ConfigOverrides, RuntimeConfig};
use pandora_runtime::sessions::{SessionError, SessionStore};
use pandora_runtime::{
    LifecycleHooks, PopulationStrategy, PopulationStrategyError, StrategyProfile,
};
use pandora_types::{
    LineageLimits, MutationLimits, PopulationId, PopulationPolicy, PrincipalId, Session, SessionId,
    TenantId, Timestamp, Usage, WorkspaceId,
};
use serde_json::json;
use std::collections::BTreeMap;
use std::io::{self, IsTerminal};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) mod agent;
mod approval;
pub(crate) mod audit;
mod auth;
mod backup;
pub(crate) mod branch;
pub(crate) mod browser;
pub(crate) mod canary;
mod chat;
pub(crate) mod cockpit;
pub(crate) mod cockpit_tui;
pub(crate) mod code;
pub(crate) mod cognitive;
pub(crate) mod colab;
mod completions;
pub(crate) mod connector;
pub(crate) mod cron;
pub(crate) mod crypto;
pub(crate) mod curator;
pub(crate) mod curriculum;
pub(crate) mod decision;
mod doctor;
pub(crate) mod dot;
pub(crate) mod dsrs;
mod efficiency;
mod evaluation;
mod evolution;
mod feedback;
mod fleet;
pub(crate) mod gepa;
pub(crate) mod google;
pub(crate) mod governance;
mod graph;
mod handoff;
pub(crate) mod hardware;
mod harness;
mod icm;
pub(crate) mod importer;
mod job;
pub(crate) mod kanban;
pub(crate) mod lsp;
mod mcp;
mod memory;
mod migration;
pub(crate) mod models;
pub(crate) mod moira;
mod operations;
mod orchestration;
mod package;
pub(crate) mod panoptikon;
pub(crate) mod peer;
pub(crate) mod plugin;
pub(crate) mod policy;
pub(crate) mod pr;
pub(crate) mod privacy;
pub(crate) mod prompt;
mod provider;
pub(crate) mod prp;
pub(crate) mod reasoning;
mod registry;
pub(crate) mod release;
mod restore_journal;
mod rollout;
mod run;
mod runtime;
pub(crate) mod sandbox;
pub(crate) mod sanjay;
mod secret;
mod service;
mod session;
mod setup;
mod skill;
mod slash;
mod subagent;
pub(crate) mod subagent_run;
pub(crate) mod swarm;
mod tool;
mod tui;
pub(crate) mod tui_backdrop;
mod tx;
mod uninstall;
mod update;
pub(crate) mod welcome;
pub(crate) mod zk;

pub(crate) const LOCAL_PRINCIPAL: &str = "local-user";
pub(crate) const LOCAL_TENANT: &str = "local-tenant";
pub(crate) const LOCAL_WORKSPACE: &str = "local-workspace";

/// Every command name accepted by the top-level dispatch in [`execute`].
///
/// The usage text and the four completion scripts are both checked against this
/// list, so a dispatch arm that is not listed here fails the parity tests.
#[cfg(test)]
pub(crate) const ROOT_COMMANDS: &[&str] = &[
    "help",
    "setup",
    "backup",
    "service",
    "auth",
    "secret",
    "rollout",
    "run",
    "chat",
    "curriculum",
    "decision",
    "tui",
    "harness",
    "slash",
    "session",
    "job",
    "subagent",
    "skill",
    "package",
    "registry",
    "runtime",
    "memory",
    "approval",
    "provider",
    "mcp",
    "tool",
    "orchestration",
    "operations",
    "strategies",
    "evaluation",
    "evolution",
    "feedback",
    "efficiency",
    "fleet",
    "graph",
    "completions",
    "migrate",
    "update",
    "uninstall",
    "doctor",
    "policy",
    "google",
    "cron",
    "prompt",
    "dsrs",
    "gepa",
    "prp",
    "branch",
    "pr",
    "lsp",
    "release",
    "panoptikon",
    "sanjay",
];

/// [`ROOT_COMMANDS`] joined by single spaces, the way the POSIX, zsh, and fish
/// completion scripts spell their root command list.
#[cfg(test)]
pub(crate) fn root_command_words() -> String {
    ROOT_COMMANDS.join(" ")
}

/// [`ROOT_COMMANDS`] single-quoted and comma-separated, the way the PowerShell
/// completion script spells its root command list.
#[cfg(test)]
pub(crate) fn powershell_root_command_words() -> String {
    ROOT_COMMANDS
        .iter()
        .map(|command| format!("'{command}'"))
        .collect::<Vec<_>>()
        .join(",")
}

pub(crate) struct ParsedArgs {
    pub values: BTreeMap<String, String>,
    pub positionals: Vec<String>,
}

impl ParsedArgs {
    pub fn value(&self, name: &str) -> Option<&str> {
        self.values
            .get(name)
            .map(|val| val.split('\0').next().unwrap_or(val.as_str()))
    }

    pub fn values_for(&self, name: &str) -> Vec<&str> {
        self.values
            .get(name)
            .map(|val| val.split('\0').collect())
            .unwrap_or_default()
    }

    pub fn has_flag(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }
}

pub fn execute(raw_args: Vec<String>) -> Result<CommandResult, CliError> {
    let json_requested = raw_args.iter().any(|argument| argument == "--json");
    let args = raw_args
        .into_iter()
        .filter(|argument| argument != "--json")
        .collect::<Vec<_>>();
    if starts_interactive_tui(&args, json_requested, interactive_terminal()) {
        return open_interactive_default(&args);
    }
    let command = args
        .first()
        .ok_or_else(|| CliError::usage(usage()))?
        .as_str();
    if command.starts_with('/') {
        return slash::execute_direct(command, &args[1..]);
    }
    match command {
        "approval" => approval::execute(&args[1..]),
        "audit" => audit::execute(&args[1..]),
        "auth" => auth::execute(&args[1..]),
        "backup" => backup::execute(&args[1..]),
        "chat" if json_requested => Err(CliError::usage("chat does not support --json")),
        "chat" => chat::execute(&args[1..]),
        "cockpit" => cockpit::execute(&args[1..]),
        "completions" => completions::execute(&args[1..]),
        "handoff" => handoff::execute(&args[1..]),
        "harness" => harness::execute(&args[1..]),
        "icm" => icm::execute(&args[1..]),
        "tx" => tx::execute(&args[1..]),
        "job" => job::execute(&args[1..]),
        "migrate" => migration::execute(&args[1..]),
        "mcp" => mcp::execute(&args[1..]),
        "memory" => memory::execute(&args[1..]),
        "models" | "inspect" => models::execute(&args[1..]),
        "model" | "moira" => moira::execute(command, &args[1..]),
        "goal" => {
            let mut run_args = vec![
                "--agent".to_owned(),
                "--mode".to_owned(),
                "autonomous".to_owned(),
                "--goal".to_owned(),
            ];
            run_args.extend_from_slice(&args[1..]);
            run::execute(&run_args)
        }
        "package" => package::execute(&args[1..]),
        "panoptikon" => panoptikon::execute(&args[1..]),
        "sanjay" => sanjay::execute(&args[1..]),
        "setup" => setup::execute(&args[1..]),
        "run" => run::execute(&args[1..]),
        "service" => service::execute(&args[1..]),
        "secret" => secret::execute(&args[1..]),
        "session" => session::execute(&args[1..]),
        "slash" => slash::execute(&args[1..]),
        "skill" => skill::execute(&args[1..]),
        "subagent" => subagent::execute(&args[1..]),
        "provider" => provider::execute(&args[1..]),
        "registry" => registry::execute(&args[1..]),
        "runtime" => runtime::execute(&args[1..]),
        "strategies" => strategies(&args[1..]),
        "tool" => tool::execute(&args[1..]),
        "tui" if json_requested => Err(CliError::usage("tui does not support --json")),
        "tui" => tui::execute(&args[1..]),
        "uninstall" => uninstall::execute(&args[1..]),
        "update" => update::execute(&args[1..]),
        "orchestration" => orchestration::execute(&args[1..]),
        "operations" => operations::execute(&args[1..]),
        "doctor" => doctor::execute(&args[1..]),
        "evaluation" => evaluation::execute(&args[1..]),
        "evolution" => evolution::execute(&args[1..]),
        "feedback" => feedback::execute(&args[1..]),
        "rollout" => rollout::execute(&args[1..]),
        "efficiency" => efficiency::execute(&args[1..]),
        "fleet" => fleet::execute(&args[1..]),
        "graph" => graph::execute(&args[1..]),
        "map" => graph::map_command(&args[1..]),
        "decision" => decision::execute(&args[1..]),
        "curriculum" => curriculum::execute(&args[1..]),
        "curator" => curator::execute(&args[1..]),
        "hardware" => hardware::execute(&args[1..]),
        "kanban" => kanban::execute(&args[1..]),
        "peer" => peer::execute(&args[1..]),
        "connector" => connector::execute(&args[1..]),
        "dot" | "dots" => dot::execute(&args[1..]),
        "plugin" | "plugins" => plugin::execute(&args[1..]),
        "google" => google::execute(&args[1..]),
        "reasoning" => reasoning::execute(&args[1..]),
        "policy" => policy::execute(&args[1..]),
        "cron" => cron::execute(&args[1..]),
        "prompt" => prompt::execute(&args[1..]),
        "dsrs" => dsrs::execute(&args[1..]),
        "gepa" => gepa::execute(&args[1..]),
        "prp" => prp::execute(&args[1..]),
        "branch" => branch::execute(&args[1..]),
        "browser" => browser::execute(&args[1..]),
        "pr" => pr::execute(&args[1..]),
        "privacy" => privacy::execute(&args[1..]),
        "zk" => zk::execute(&args[1..]),
        "scheduler" | "work-stealing" => runtime::scheduler(&args[1..]),
        "lsp" => lsp::execute(&args[1..]),
        "release" => release::execute(&args[1..]),
        "swarm" => swarm::execute(&args[1..]),
        "canary" => canary::execute(&args[1..]),
        "colab" => colab::execute(&args[1..]),
        "code" => code::execute(&args[1..]),
        "cognitive" => cognitive::execute(&args[1..]),
        "governance" => governance::execute(&args[1..]),
        "crypto" => crypto::execute(&args[1..]),
        "sandbox" => sandbox::execute(&args[1..]),
        "agent" => agent::execute(&args[1..]),
        "--help" | "help" => {
            if args.len() != 1 {
                return Err(CliError::usage("help does not accept additional arguments"));
            }
            Ok(crate::output::success(
                "help",
                json!({"usage": usage()}),
                usage(),
            ))
        }
        unknown => Err(CliError::usage(format!(
            "unknown command '{unknown}'.\n\n{}",
            usage()
        ))),
    }
}

fn starts_interactive_tui(
    args: &[String],
    json_requested: bool,
    interactive_terminal: bool,
) -> bool {
    !json_requested
        && interactive_terminal
        && (args.is_empty()
            || args
                .first()
                .is_some_and(|first| first.starts_with("--") && first != "--help"))
}

fn interactive_terminal() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

fn open_interactive_default(args: &[String]) -> Result<CommandResult, CliError> {
    let config = RuntimeConfig::load(ConfigOverrides::default()).map_err(config_error)?;
    if needs_interactive_setup(config.config_path().is_file()) {
        setup::execute(&[])?;
    }
    tui::execute(args)
}

fn needs_interactive_setup(config_exists: bool) -> bool {
    !config_exists
}

pub(crate) fn parse_options(args: &[String], allowed: &[&str]) -> Result<ParsedArgs, CliError> {
    let mut values = BTreeMap::new();
    let mut positionals = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let argument = &args[index];
        if let Some(option) = argument.strip_prefix("--") {
            let (name, inline_value) = option
                .split_once('=')
                .map_or((option, None), |(name, value)| (name, Some(value)));
            if !allowed.contains(&name) {
                return Err(CliError::usage(format!("unknown option '--{name}'")));
            }
            let is_flag_arg = if name == "quant" {
                let has_next_val = args
                    .get(index + 1)
                    .is_some_and(|next| !next.starts_with('-') || next.parse::<f64>().is_ok());
                !has_next_val
            } else {
                is_flag(name)
            };
            if is_flag_arg && inline_value.is_none() {
                if values.insert(name.to_owned(), String::new()).is_some() {
                    return Err(CliError::usage(format!("option '--{name}' was repeated")));
                }
                index += 1;
                continue;
            }
            let value = if let Some(value) = inline_value {
                value.to_owned()
            } else {
                index += 1;
                args.get(index)
                    .filter(|value| !value.starts_with('-') || value.parse::<f64>().is_ok())
                    .cloned()
                    .ok_or_else(|| CliError::usage(format!("option '--{name}' needs a value")))?
            };
            if is_repeatable(name) {
                if let Some(existing) = values.get_mut(name) {
                    existing.push('\0');
                    existing.push_str(&value);
                } else {
                    values.insert(name.to_owned(), value);
                }
            } else if values.insert(name.to_owned(), value).is_some() {
                return Err(CliError::usage(format!("option '--{name}' was repeated")));
            }
        } else {
            positionals.push(argument.clone());
        }
        index += 1;
    }
    Ok(ParsedArgs {
        values,
        positionals,
    })
}

fn is_repeatable(name: &str) -> bool {
    matches!(name, "param" | "session-path")
}

fn is_flag(name: &str) -> bool {
    matches!(
        name,
        "agent"
            | "all"
            | "allow"
            | "approve"
            | "auto-promote"
            | "auto-merge"
            | "check"
            | "deny"
            | "dry-run"
            | "fail-on-failure"
            | "fail-on-non-passed"
            | "interactive"
            | "once"
            | "plan"
            | "reject"
            | "rollback"
            | "yes"
            | "retryable"
            | "value-stdin"
            | "watch"
            | "daemon"
            | "binary"
            | "unread"
            | "force"
            | "analyze"
            | "trusted-process"
            | "api-key-stdin"
            | "no-api-key"
            | "set-default"
            | "no-browser"
            | "print-auth-url"
            | "all-configured"
            | "global"
            | "validate"
            | "rebuild"
            | "reindex"
            | "no-cache"
            | "quantized"
            | "simulate"
            | "tropical"
            | "grammar"
            | "disaggregated"
            | "moe"
            | "quant"
            | "roofline"
            | "finops"
            | "auto-heal"
            | "pareto"
            | "hierarchical"
            | "require-signature"
            | "require-capsule"
            | "confirmed"
            | "checkpoint-ready"
            | "no-record"
            | "verify"
            | "fail-on-block"
            | "fail-on-warn"
            | "write"
    )
}

pub(crate) fn load_config(parsed: &ParsedArgs) -> Result<RuntimeConfig, CliError> {
    RuntimeConfig::load(overrides(parsed)).map_err(config_error)
}

pub(crate) fn load_config_storage(parsed: &ParsedArgs) -> Result<RuntimeConfig, CliError> {
    let mut overrides = ConfigOverrides::default();
    if let Some(path) = path_option(parsed, "config") {
        overrides = overrides.with_config_path(path);
    }
    if let Some(path) = path_option(parsed, "data-dir") {
        overrides = overrides.with_data_dir(path);
    }
    if let Some(path) = path_option(parsed, "workspace") {
        overrides = overrides.with_workspace_dir(path);
    }
    RuntimeConfig::load(overrides).map_err(config_error)
}

pub(crate) fn write_config(config: &RuntimeConfig) -> Result<(), CliError> {
    config.write().map_err(config_error)
}

pub(crate) fn require_config_file(config: &RuntimeConfig) -> Result<(), CliError> {
    if config.config_path().is_file() {
        Ok(())
    } else {
        Err(CliError::configuration(
            "Pandora is not configured; run 'pandora setup' first",
            json!({"config_path": config.config_path()}),
        ))
    }
}

pub(crate) fn create_session(
    store: &SessionStore,
    workspace: &WorkspaceId,
) -> Result<Session, CliError> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let session_id = SessionId::new(format!("session-{}-{}", std::process::id(), nonce))
        .map_err(|_| CliError::internal("could not allocate a session ID", json!({})))?;
    let session = Session::new(
        session_id,
        PrincipalId::new(LOCAL_PRINCIPAL).expect("built-in principal ID is valid"),
        TenantId::new(LOCAL_TENANT).expect("built-in tenant ID is valid"),
        workspace.clone(),
        timestamp(),
    );
    store.create(&session).map_err(session_error)?;
    Ok(session)
}

pub(crate) fn session_scope() -> (PrincipalId, TenantId, WorkspaceId) {
    (
        PrincipalId::new(LOCAL_PRINCIPAL).expect("built-in principal ID is valid"),
        TenantId::new(LOCAL_TENANT).expect("built-in tenant ID is valid"),
        WorkspaceId::new(LOCAL_WORKSPACE).expect("built-in workspace ID is valid"),
    )
}

pub(crate) fn session_store(config: &RuntimeConfig) -> Result<SessionStore, CliError> {
    SessionStore::open(config.data_dir().join("sessions.sqlite3")).map_err(session_error)
}

pub(crate) fn timestamp() -> Timestamp {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    Timestamp::from_unix_seconds(seconds)
}

pub(crate) fn path_option(parsed: &ParsedArgs, name: &str) -> Option<PathBuf> {
    parsed.value(name).map(PathBuf::from)
}

pub(crate) fn config_path(parsed: &ParsedArgs) -> PathBuf {
    parsed
        .value("config")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("PANDORA_CONFIG").map(PathBuf::from))
        .unwrap_or_else(pandora_runtime::config::default_config_path)
}

fn overrides(parsed: &ParsedArgs) -> ConfigOverrides {
    let mut overrides = ConfigOverrides::default();
    if let Some(path) = path_option(parsed, "config") {
        overrides = overrides.with_config_path(path);
    }
    if let Some(path) = path_option(parsed, "data-dir") {
        overrides = overrides.with_data_dir(path);
    }
    if let Some(path) = path_option(parsed, "workspace") {
        overrides = overrides.with_workspace_dir(path);
    }
    if let Some(provider) = parsed.value("provider") {
        overrides = overrides.with_provider_name(provider);
    }
    if let Some(url) = parsed.value("provider-url") {
        overrides = overrides.with_provider_url(url);
    }
    if let Some(model) = parsed.value("model") {
        overrides = overrides.with_provider_model(model);
    }
    if let Some(hooks) = path_option(parsed, "hooks") {
        overrides = overrides.with_hooks_file(hooks);
    }
    overrides
}

pub(crate) fn load_lifecycle_hooks(config: &RuntimeConfig) -> Result<LifecycleHooks, CliError> {
    let Some(hooks_path) = config.hooks_file() else {
        return Ok(LifecycleHooks::new());
    };
    LifecycleHooks::from_file(hooks_path).map_err(|err| {
        CliError::configuration(err.to_string(), json!({ "hooks_file": hooks_path }))
    })
}

fn config_error(error: ConfigError) -> CliError {
    CliError::configuration(error.to_string(), json!({}))
}

pub(crate) fn session_error(error: SessionError) -> CliError {
    let message = error.to_string();
    CliError::internal(message, json!({}))
}

fn usage() -> &'static str {
    r#"usage: pandora <help|setup|run|service|auth|secret|backup|chat|curriculum|decision|tui|harness|slash|session|job|subagent|skill|package|registry|runtime|memory|approval|provider|mcp|tool|orchestration|operations|strategies|evaluation|evolution|feedback|rollout|efficiency|fleet|graph|completions|migrate|update|uninstall|doctor|policy|google|cron|prompt|dsrs|gepa|prp|branch|pr|lsp|release|panoptikon|sanjay> [options]

commands:
  help (or --help)
  setup [--interactive] [--provider-url <url>] [--model <model>] [--api-key-env <name>]
  cron list | add <schedule> <command> [--name <name>] | remove <id|name> --yes | pause <id|name> | resume <id|name> | run <id|name> | run-due | inspect <id|name>
  prompt list | save <name> [--content <text>] [--kind persona|template] [--description <desc>] [--model <model>] [--mode <mode>] [--global] | inspect <name> | apply <name> [task] [--lang <lang>] [--param <k=v>] [--dry-run] | delete <name> [--global] [--yes]
  run [--provider <name>] [--session <id>] [--agent] [--max-turns <n>] [--max-tools <n>] [--harness <id>] [--harness-version <version>] [--gene <id>] [--plan] [--model <model>] [--task-class <name>] [--approval <id>] [--optimize <cost|latency|tokens|certainty>] [--strategy react|reflexion|lats] [--lats-rollouts <1-100>] [--lats-depth <1-16>] [--puct-c <float>] [--escalation-threshold <float>] [--hooks <path>] <task>
  service start [--port <port>] [--hooks <path>]
  auth enroll --principal <id> --tenant <id> --workspace-id <id> --role <viewer|operator|administrator> [--device-key-file <path>] [--token-file <path>] | list | revoke <identity-id> --yes
  secret set <ENV_NAME> --value-stdin | list | status <ENV_NAME> | remove <ENV_NAME> --yes
  backup create --output <path> [--passphrase-env <name>] | inspect --input <path> [--passphrase-env <name>] | restore --input <path> [--passphrase-env <name>] --yes | lifecycle preview --input <path> | record --input <path> --yes | list [--storage-provider <provider>] [--action <action>] [--limit <1-256>] | inspect --id <evidence-id> | recovery list | recovery inspect --transaction <id>
  chat [--provider <name>] [--session <id>] [--max-turns <n>] [--max-tools <n>]
  curriculum generate [--suite-id <id>] [--input <path>] [--out <path>] [--difficulty easy|medium|hard|all] [--min-margin <float>] [--limit <n>] | inspect --input <path> | list
  decision harvest [--min-margin <float>] [--export-golden <path>] [--limit <n>] | list
  policy hooks list | validate --file <path>
  tui [--provider <name>] [--session <id>] [--max-turns <n>] [--max-tools <n>] [--theme <auto|dark|light|mono>]
  harness list|inspect|run|tree|recursive|library [--harness-version <version>]
  slash list|resolve <command>
  session list|resume|inspect <id> | events <id> [--after-sequence <n>] [--limit <1-256>]
  job submit|work|list|inspect|cancel|mark-interrupted (work accepts --max-jobs <1-64>, bounded --watch --idle-timeout <1-3600>, or --daemon)
  subagent spawn --session <id> --execution <id> [--commit <sha>] [--provider <name>] [--harness <id> --harness-version <version>] [--max-turns <n>] [--max-tools <n>] [--max-tokens <n>] [--max-duration <seconds>] [--max-depth <n>] [--max-result-bytes <n>] <task>
  subagent list|inspect|cancel|mark-interrupted|cleanup <id> | work [--max-agents <1-8>]
  skill list|inspect|install|enable|disable|suspend|remove|restore <id-or-path>
  package scaffold domain-harness --output <new-directory> [--id <id>] [--version <semver>] [--publisher <name>] [--gene <id>@<semver>] [--route-hint <hint>] | scaffold meta-harness --output <new-directory> [--id <id>] [--version <semver>] [--publisher <name>] [--domains <id>@<semver>,...] [--max-handoffs <1-64>] | admit --manifest <path> --artifact <path> | admit-cached <id> <version> [--dry-run|--yes] | validate --manifest <path> --artifact <path> | sign --manifest <path> --artifact <path> --secret-name <vault-name> --output <path> [--yes] | keygen --publisher <name> --key-id <id> --secret-name <vault-name> | discover <id> [version] [--registry <url>|--registry-profile <name>] | download|install <id> [version] [--registry <url>|--registry-profile <name>] [--token-env <name>] | download-github|install-github --repository <url> --commit <sha> --manifest <repo-path> --artifact <repo-path> [--token-env <name>] | cache list|inspect|verify|events | list | inspect <id> <version> | enable|disable <id> <version> [--dry-run|--yes] | rollback <id> [--dry-run|--yes] | lock [--output <path>] | verify-lock [--lock <path>] | trust-root add|list|revoke | transparency list [--event-kind <kind>] [--outcome <allowed|denied>] [--limit <1-256>] | transparency inspect --sequence <id> | remove <id> <version> [--dry-run|--yes]
  registry list | set --name <name> --registry-url <url> [--token-env <name>] | use <name> | remove <name> --yes
  runtime engines list|inspect <id>
  memory recall --session <id> --provider <name> --tier <l1|l2|l3|l4> [--intent <repo|procedure|coding|user>] [--id <memory-id>] [--limit <1-256>] | audit --session <id> --provider <name> | forget --session <id> --provider <name> <memory-id> [--yes] | compact --session <id> --provider <name> --before <unix-seconds> [--yes] | promote --session <id> --provider <name> <memory-id> [--approval <id>] | synthesize --session <id> --provider <name> --id <memory-id> --summary <text> [--kind <kind>] [--classification <public|internal>] [--intent <repo|procedure|coding|user>] [--yes] | consolidate --source-session <id> --target-session <id> --provider <name> --source-id <memory-id> --target-id <memory-id> [--intent <repo|procedure|coding|user>] [--yes] | provenance --session <id> --provider <name> <memory-id> | schedule create|list|disable|claim|run|runs | sop list|inspect | archive list|inspect | capsule export|import | vfs ls|cat|search|index|stats|hnsw-build|hnsw-search
  tool list|inspect <id> [--catalog <builtin|active>]
  approval list|inspect|resolve
  provider list|set|use|test
  mcp list|inspect|set|add|add-http|login|logout|remove|catalog <server> --allow|call <server> <tool> --arguments-json <object> --idempotency-key <key> --allow
  orchestration roles|submit|claim|complete|list|inspect|cancel|mark-interrupted|reconcile-failed|resume
  operations telemetry|crashes
  strategies list | population list --state <path> | population inspect --state <path> --id <id>
  evaluation golden --input <path> [--fail-on-failure]
  evaluation suite register --id <id> --input <path> [--candidate <id>] | list | inspect --id <id> | run --id <id> [--harness <id>] [--fail-on-failure]
  evaluation regression propose --id <id> --input <path> --case <case-id> | generate --id <candidate-id> --input <path> --suite <suite-id> | list | inspect --id <id> | review --id <id> --decision <accept|reject>
  evaluation inspect --session <id> [--execution <id>]
  evaluation scorecard --session <id> [--fail-on-non-passed]
  evaluation schedule create --id <id> --name <name> --suite <id> [--proposal <proposal-id>] --interval-seconds <seconds> | list | disable --id <id> | claim --worker <id> [--limit <1-16>] | run --id <id> --worker <id> [--input <path>] [--harness <id>] [--fail-on-failure] | runs [--id <id>] [--limit <1-256>]
  evolution generate --session <id> [--provider <name>] [--model <id>] --kind prompt|skill|workflow|wasm_gene --target-id <id> --base <path> --output <path> | list [--limit <1-256>] | inspect --id <proposal-id> | submit --input <path> | evaluate --id <proposal-id> --input <path> [--fail-on-failure] | approve --input <path> | stage --id <proposal-id> | canary --input <path> | activate --id <proposal-id> | rollback --id <proposal-id> --reason <text>
  evolution rollout configure --input <path> | score --input <path> | approve --input <path> | promote|pause|resume|reject|retry|rollback --id <proposal-id> --transition-id <sha256:digest> --actor <principal-id> [--reason <text>]
  feedback coding --session <id> --execution <id> --request-digest <digest> --expected-output <text> --output <text> [--terminal-failure <text>] [--retryable]
  evolution inspect --id <proposal-id>
  rollout inspect --session <id> [--execution <id>]
  efficiency rank [--task-class <name>] [--objective <cost|latency|tokens|certainty>]
  fleet dashboard [--now <unix-seconds>] [--stale-after <1-86400>] | list|register|dispatch|lease|renew|release|expire|supervisor [list|start|drain|stop|recover|heartbeat|reconcile|reap|restart]|quarantine|revoke|kill
  graph code|knowledge|review|architecture --input <path> [--store <path>] [--tenant <id>] [--workspace <id>] | graph code|knowledge|review|architecture show --store <path> [--tenant <id>] [--workspace <id>] | graph code|knowledge|review|architecture remove --store <path> [--tenant <id>] [--workspace <id>] | graph map [validate|show] [--path <path>]
  completions <powershell|bash|zsh|fish>
  migrate config
  update [--release <tag> [--channel <stable|beta|release-candidate>] | --artifact <path> --sha256 <digest> | --rollback]
  uninstall [--dry-run|--yes]
  dsrs show|inspect <name>|cot <name>
  gepa frontier|optimize
  prp inspect [--id <id>] [--input <path>] | scaffold [--id <id>] [--title <title>] [--out <path>] | validate [--id <id>] [--input <path>] [--fail-gate <syntax|unit|integration|receipt>]
  branch list | create <task-id> [--base <commit>] | checkout <task-id> | cleanup [--task <task-id>] [--all] [--force]
  pr create [--task <task-id>] [--title <title>] [--body <body>] | status [--task <task-id>]
  lsp status|servers|definition|references|type-definition|diagnostics
  release manifests [--output <dir>] [--version <ver>]
  panoptikon list | scan [--workspace <path>] [--base <ref>] [--layer <name>] [--diff <path>] [--summary <text>] [--goal <text>] [--scope <prefixes>] [--profile <readonly|edit|verify|full>] [--format <text|json|sarif|markdown|svg>] [--output <path>] [--fail-on-block] [--fail-on-warn] [--no-record] | scorecard [--workspace <path>] [--base <ref>] [--layer <name>] | baseline [--workspace <path>] [--base <ref>] [--write] | inspect <module> | gate --action <name> [--confirmed] [--checkpoint-ready] | pin <path> | verify-pins | ledger [--limit <n>] [--verify] | lessons [--min-count <n>] | policy [--enable <mod>] [--disable <mod>] | install-hook [--force]
  sanjay list | cop | pafm | gate --action <name> [--tier <n>] [--confirmed] | babel [--list] <text> | reliability [--model <id>]
  google auth --client-id <id> [--listen] | exchange --session <id> --client-id <id> --code <code> | gmail list|read|send|reply|draft|archive | calendar list|create | drive search|create | docs read|append | sheets read|append | tasks list|create | contacts search | knowledge --query <text> | interact --prompt <text> | adk --url <url> --prompt <text> | live-setup | status | revoke | doctor | mcp-template
  doctor"#
}

fn strategies(args: &[String]) -> Result<CommandResult, CliError> {
    let subcommand = args
        .first()
        .ok_or_else(|| CliError::usage("strategies requires 'list'"))?;
    match subcommand.as_str() {
        "list" if args.len() == 1 => Ok(crate::output::success(
            "strategies list",
            json!({
                "default": "react",
                "available": [
                    {"id": "react", "profile": "production"},
                    {"id": "reflexion", "profile": "production"},
                    {"id": "lats", "profile": "research"},
                    {"id": "population", "profile": "research"}
                ]
            }),
            "react, reflexion, lats (research), population (research)",
        )),
        "population" => population_strategy(&args[1..]),
        _ => Err(CliError::usage(
            "strategies supports 'list' or 'population list|inspect'",
        )),
    }
}

fn population_strategy(args: &[String]) -> Result<CommandResult, CliError> {
    let subcommand = args
        .first()
        .ok_or_else(|| CliError::usage("strategies population requires 'list' or 'inspect'"))?;
    let parsed = parse_options(&args[1..], &["state", "id"])?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "strategies population does not accept positional arguments",
        ));
    }
    let state = parsed
        .value("state")
        .ok_or_else(|| CliError::usage("strategies population requires '--state <path>'"))?;
    let strategy = PopulationStrategy::open(
        state,
        StrategyProfile::Research,
        population_inspection_policy(),
    )
    .map_err(population_strategy_error)?;
    match subcommand.as_str() {
        "list" => {
            if parsed.value("id").is_some() {
                return Err(CliError::usage(
                    "strategies population list does not accept '--id'",
                ));
            }
            let populations = strategy
                .population_ids()
                .map_err(population_strategy_error)?;
            let count = populations.len();
            Ok(crate::output::success(
                "strategies population list",
                json!({"populations": populations, "count": count}),
                format!("Listed {count} research population(s)"),
            ))
        }
        "inspect" => {
            let id = parsed
                .value("id")
                .ok_or_else(|| {
                    CliError::usage("strategies population inspect requires '--id <id>'")
                })
                .and_then(|value| {
                    PopulationId::new(value.to_owned())
                        .map_err(|_| CliError::usage("population ID is invalid"))
                })?;
            let population = strategy
                .population(&id)
                .map_err(population_strategy_error)?;
            Ok(crate::output::success(
                "strategies population inspect",
                json!({
                    "population_id": population.scope().population_id(),
                    "tenant_id": population.scope().tenant_id(),
                    "workspace_id": population.scope().workspace_id(),
                    "session_id": population.scope().session_id(),
                    "generation": population.generation(),
                    "candidate_count": population.candidates().len(),
                    "research_only": true,
                }),
                format!("Inspected research population {}", id.as_str()),
            ))
        }
        _ => Err(CliError::usage(
            "strategies population supports only 'list' or 'inspect'",
        )),
    }
}

fn population_inspection_policy() -> PopulationPolicy {
    PopulationPolicy::new(
        256,
        16,
        256,
        256,
        MutationLimits::new(256, 4 * 1024 * 1024, 256).expect("fixed inspection policy is valid"),
        LineageLimits::new(64, 256, 4 * 1024 * 1024).expect("fixed inspection policy is valid"),
        100,
        1,
        Usage::new(u64::MAX, u32::MAX, u64::MAX, u64::MAX),
    )
    .expect("fixed inspection policy is valid")
}

fn population_strategy_error(error: PopulationStrategyError) -> CliError {
    CliError::execution(
        error.to_string(),
        json!({"reason": "population_state_unavailable"}),
    )
}

#[cfg(test)]
mod tests {
    use super::{ROOT_COMMANDS, execute, needs_interactive_setup, starts_interactive_tui, usage};

    /// Root commands whose bare invocation only reports a usage error, so the
    /// tests below can prove they are dispatched without touching disk, stdin,
    /// or a terminal. `chat`, `tui`, `run`, `setup`, `doctor`, `update`, and `help` are
    /// excluded because they render output, start a session or REPL, run a
    /// health probe, or execute self-update instead.
    const SUBCOMMAND_GATED: &[&str] = &[
        "approval",
        "auth",
        "backup",
        "branch",
        "completions",
        "cron",
        "efficiency",
        "evaluation",
        "evolution",
        "feedback",
        "fleet",
        "graph",
        "harness",
        "job",
        "mcp",
        "memory",
        "migrate",
        "orchestration",
        "package",
        "pr",
        "prompt",
        "provider",
        "registry",
        "release",
        "rollout",
        "service",
        "session",
        "skill",
        "slash",
        "strategies",
        "subagent",
        "tool",
        "uninstall",
    ];

    fn dispatch_error(command: &str) -> String {
        match execute(vec![command.to_owned()]) {
            Ok(_) => panic!("{command} should reject a bare invocation"),
            Err(error) => error.message,
        }
    }

    #[test]
    fn unknown_command_names_are_rejected() {
        let message = dispatch_error("definitely-not-a-pandora-command");

        assert!(
            message.starts_with("unknown command 'definitely-not-a-pandora-command'."),
            "unexpected message: {message}"
        );
        assert!(message.contains("usage: pandora"));
    }

    #[test]
    fn every_documented_root_command_is_dispatched() {
        for command in SUBCOMMAND_GATED {
            let message = dispatch_error(command);
            assert!(
                !message.starts_with("unknown command"),
                "{command} is documented but not dispatched: {message}"
            );
            assert!(
                message.contains(command),
                "{command} is dispatched but does not name itself: {message}"
            );
        }
    }

    #[test]
    fn every_documented_root_command_is_probeable() {
        // Guards the probe list above: each probed command must also be part of
        // the documented surface, so a rename cannot silently weaken the test.
        for command in SUBCOMMAND_GATED {
            assert!(
                ROOT_COMMANDS.contains(command),
                "{command} is probed but missing from ROOT_COMMANDS"
            );
        }
    }

    /// The command names in the `usage: pandora <...> [options]` synopsis line.
    fn usage_synopsis() -> Vec<&'static str> {
        let synopsis = usage()
            .lines()
            .next()
            .expect("usage should start with a synopsis");
        let listed = synopsis
            .split_once('<')
            .and_then(|(_, rest)| rest.split_once('>'))
            .map_or("", |(listed, _)| listed);
        listed.split('|').collect()
    }

    /// The `commands:` help entries, de-indented and stripped of their usage tail.
    fn usage_command_entries() -> Vec<&'static str> {
        usage()
            .lines()
            .filter_map(|line| line.strip_prefix("  "))
            .filter(|line| !line.starts_with(' ') && !line.is_empty())
            .map(|line| line.split([' ', '|']).next().unwrap_or(line))
            .collect()
    }

    #[test]
    fn usage_synopsis_matches_the_dispatch_table() {
        let mut synopsis = usage_synopsis();
        let mut dispatched = ROOT_COMMANDS.to_vec();

        synopsis.sort_unstable();
        dispatched.sort_unstable();
        assert_eq!(synopsis, dispatched);
    }

    #[test]
    fn usage_documents_every_root_command_on_its_own_line() {
        let entries = usage_command_entries();
        for command in ROOT_COMMANDS {
            assert!(
                entries.contains(command),
                "usage is missing a commands entry for '{command}'"
            );
        }
    }

    #[test]
    fn usage_documents_the_help_alias() {
        assert!(usage().contains("help (or --help)"));
    }

    #[test]
    fn usage_documents_regression_candidate_generation() {
        let usage = usage();

        assert!(
            usage.contains(
                "evaluation regression propose --id <id> --input <path> --case <case-id>"
            )
        );
        assert!(usage.contains("generate --id <candidate-id> --input <path> --suite <suite-id>"));
    }

    #[test]
    fn empty_argv_opens_tui_only_for_interactive_human_sessions() {
        assert!(starts_interactive_tui(&[], false, true));
        assert!(starts_interactive_tui(
            &["--theme".to_owned(), "dark".to_owned()],
            false,
            true
        ));
        assert!(!starts_interactive_tui(&["--help".to_owned()], false, true));
        assert!(!starts_interactive_tui(&[], true, true));
        assert!(!starts_interactive_tui(&[], false, false));
        assert!(!starts_interactive_tui(&["run".to_owned()], false, true));
    }

    #[test]
    fn missing_configuration_requires_onboarding_before_the_tui() {
        assert!(needs_interactive_setup(false));
        assert!(!needs_interactive_setup(true));
    }

    #[test]
    fn job_command_is_dispatched() {
        let error = match execute(vec!["job".to_owned()]) {
            Ok(_) => panic!("job without a subcommand should fail"),
            Err(error) => error,
        };

        assert_eq!(error.message, "job requires a subcommand");
    }

    #[test]
    fn help_lists_the_headless_job_surface() {
        let result = execute(vec!["help".to_owned()]).unwrap();
        let usage = result.data["usage"].as_str().unwrap();

        assert!(usage.contains("job submit|work|list|inspect|cancel|mark-interrupted"));
        assert!(usage.contains(
            "orchestration roles|submit|claim|complete|list|inspect|cancel|mark-interrupted|reconcile-failed|resume"
        ));
        assert!(usage.contains("work accepts --max-jobs <1-64>"));
        assert!(usage.contains("evaluation golden --input <path> [--fail-on-failure]"));
        assert!(
            usage.contains("evaluation suite register --id <id> --input <path> [--candidate <id>]")
        );
        assert!(usage.contains("evaluation regression propose --id <id>"));
        assert!(usage.contains("evaluation schedule create --id <id>"));
        assert!(usage.contains("[--proposal <proposal-id>]"));
        assert!(usage.contains("run --id <id> --worker <id> [--input <path>]"));
        assert!(usage.contains("runs [--id <id>] [--limit <1-256>]"));
        assert!(usage.contains("strategies list | population list --state <path>"));
        assert!(usage.contains("evaluation inspect --session <id> [--execution <id>]"));
        assert!(usage.contains("evolution generate --session <id>"));
        assert!(usage.contains("list [--limit <1-256>]"));
        assert!(usage.contains("evolution inspect --id <proposal-id>"));
        assert!(usage.contains("evolution rollout configure --input <path>"));
        assert!(usage.contains("promote|pause|resume|reject|retry|rollback"));
        assert!(usage.contains("graph code|knowledge|review|architecture --input <path>"));
    }
}
