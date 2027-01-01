<p align="center">
  <img src="docs/assets/logo.png" alt="Pandora Logo" width="240" />
</p>

# AGENT-PANDORA (`pandora`)

**Pandora** is a local-first, governed AI coding agent runtime and terminal workbench written in Rust. All core runtime, CLI, provider, harness, and service crates enforce `#![forbid(unsafe_code)]`.

Most coding agents let a language model call tools and shell commands directly and hope the prompt keeps it safe. Pandora separates **planning**, **policy**, **authorization**, and **execution** in code:

```text
User / TUI / CLI  ──►  ExecutionController  ──►  Shadow Council  ──►  Parliament  ──►  ReferenceMonitor  ──►  EffectExecutor  ──►  Receipt
```

Nothing mutates a file, runs a command, or invokes a tool without a scoped, expiring, one-shot `EffectPermit` issued by `ReferenceMonitor`, and every action leaves an auditable receipt.

> **Current release:** `v4.4.5` · **License:** GPL-3.0-or-later · **Docs:** [Quickstart](docs/QUICKSTART.md) · [Architecture](docs/ARCHITECTURE.md) · [PANOPTIKON](docs/PANOPTIKON.md) · [CLI Reference](docs/CLI_COMMANDS_REFERENCE.md)

---

## Why Use Pandora?

- **One non-bypassable safety boundary:** The model proposes actions; `Parliament` applies policy and asks for your approval on risky operations; `ReferenceMonitor` issues one-shot permits; `EffectExecutor` runs inside OS confinement (`pandora-sandbox`) or fuel-metered WebAssembly (`wasmi`).
- **Built-in runtime reliability guards:** Every live agent loop runs with an input-token circuit breaker (120k tokens), a 3-in-6 identical `(tool, args)` loop breaker, sliding-window entropy reset detection, a state-settling oscillation detector, and an unfaithful-report guard (`EchoChamber`) that cross-checks claims like *"all tests pass"* against the real tool trace.
- **PANOPTIKON (31-module defense & quality suite):** Deterministic, zero-telemetry static and diff checks across 8 layers—secret leaks, scope drift, unverified pass claims, unsafe blocks, destructive SQL/shell commands, and hash-chained audit logs (`pandora panoptikon scan`).
- **SANJAY (28 defensive modules & 45-language Babel):** Consolidated defensive orchestration, escalation gating, and multilingual intent normalization across 45 Indic, global Unicode, and Romanized languages (`pandora sanjay`).
- **Local-first by default:** SQLite WAL storage with integrity checks (`PRAGMA quick_check`), encrypted local `SecretVault` (Argon2id + XChaCha20-Poly1305), zero telemetry, and first-class support for local models (Ollama) alongside OpenRouter, Anthropic, OpenAI, DeepSeek, and Groq.

---

## Quick Start

### 1. Install

**Linux / macOS / WSL:**
```sh
curl -fsSL https://raw.githubusercontent.com/anisayakmitra-in/AGENT-PANDORA/main/install.sh | sh
"$HOME/.local/bin/pandora"
```

**Windows (PowerShell):**
```powershell
irm https://raw.githubusercontent.com/anisayakmitra-in/AGENT-PANDORA/main/install.ps1 | iex
& "$env:LOCALAPPDATA\Pandora\bin\pandora.exe"
```

*(Both installers verify SHA-256 checksums and Cosign release signatures by default, including SHA-256 verification of any downloaded `cosign` binary.)*

**Build from source (requires Rust `1.97.1`):**
```sh
cargo install --path crates/pandora-cli --locked
pandora
```

### 2. Configure a Model Provider

Run the interactive setup wizard, or pick a preset directly:

```sh
pandora setup --preset ollama      # Local models (no API key needed)
pandora setup --preset anthropic
pandora setup --preset openai
pandora setup --preset openrouter
pandora setup --preset deepseek
pandora setup --preset groq
```

API keys are never written to `config.json` in plaintext. Store them in environment variables or in the local encrypted vault with `pandora secret set <ENV_NAME> --value-stdin`.

### 3. Start Working

Typing `pandora` in an interactive terminal opens the **4-view Ratatui TUI workbench**:

- **`1: Console`** — Live agent transcript, colored diffs, turn-budget gauge, and collapsible telemetry sidebar (`Ctrl+B`).
- **`2: Kanban & Fleet`** — Task board (`BACKLOG / IN PROGRESS / BLOCKED / DONE`), worker leases, and token/cost accounting.
- **`3: Memory & Graph`** — 5-tier memory (`L0`–`L4`) and `pandora://` virtual context inspector.
- **`4: Governance & Trust`** — Policy approvals (`Ctrl+Y` to approve, `Ctrl+N` to deny), admitted packages, and verified cache.

Press `Ctrl+P` or `F1` anytime for the fuzzy command palette.

---

## Architecture Overview

```mermaid
flowchart TB
    subgraph Surface["User & Automation Surfaces"]
        TUI["Pandora TUI (4 Views)"]
        STUDIO["Pandora Studio (Desktop App)"]
        CLI["Headless CLI (53 Commands · --json)"]
        SVC["Loopback RPC (pandora-service)"]
    end

    subgraph Runtime["Reasoning & Reliability (pandora-runtime)"]
        LOOP["AgentLoop + Live Reliability Guards<br/>120k Token & Loop Breakers · Settling Detector"]
        S1["System 1 DecisionEngine + System 2 LATS MCTS"]
        SC["Shadow Council & Domain Harnesses"]
        PAN["PANOPTIKON (31 Guards) & SANJAY (28 Modules)"]
    end

    subgraph Authority["Policy & Authorization Boundary"]
        EC["ExecutionController (Digest-Locked Profile)"]
        PLM["Parliament & HumanReviewEngine"]
        RM["ReferenceMonitor (One-Shot Permits)"]
    end

    subgraph Execution["Confined Executors & State"]
        EX["Filesystem · Process Sandbox · Wasm Genes · MCP"]
        MEM["5-Tier Memory (L0–L4) · ContextVfs · SQLite WAL"]
        RCPT["SHA-256 Receipts · PatchTx Rollback · Session Journal"]
    end

    TUI --> EC
    STUDIO --> SVC
    CLI --> EC
    SVC --> EC
    EC --> LOOP
    LOOP --> S1
    S1 --> SC
    SC --> PLM
    LOOP --> PAN
    PLM --> RM
    RM --> EX
    EX --> MEM
    EX --> RCPT
```

### 5-Tier Hierarchical Memory (`pandora://`)

Instead of stuffing raw logs into every prompt, Pandora organizes state across five scoped layers backed by SQLite WAL:

| Tier | URI Scheme | Purpose |
| :--- | :--- | :--- |
| **L0** | `pandora://meta/rules` | Working buffer and active constitutional rules |
| **L1** | `pandora://index/{intent}/{id}` | Scoped insights, failure traces, and benchmarks |
| **L2** | `pandora://facts/{topic}/{id}` | Approval-promoted repository facts |
| **L3** | `pandora://sops/{sop_id}` | Reusable multi-step workflow SOPs (promoted via canary gating) |
| **L4** | `pandora://archives/{archive_id}` | Immutable session archives, diff stats, and receipt digests |

---

## Common CLI Workflows

All **53 root commands** support headless execution and structured `--json` output for scripts and CI.

```sh
# Run an agent task with explicit turn limits
pandora run --agent "Inspect workspace architecture and run tests"

# Run the 31-module PANOPTIKON defense & quality scan
pandora panoptikon scan --workspace .
pandora panoptikon scorecard

# Use SANJAY governance & 45-language Babel normalization
pandora sanjay list
pandora sanjay babel --list

# Manage providers, OAuth login, and encrypted secrets
pandora provider list
pandora provider login --provider claude --no-browser
printf '%s' "$MY_API_KEY" | pandora provider add my-api --base-url https://llm.example.com/v1 --model my-model --api-key-stdin --set-default

# Inspect memory, virtual context, and session history
pandora memory vfs ls pandora://
pandora session list
pandora session rewind <session-id> --step 0 --yes

# Check environment health and database integrity
pandora doctor
```

### Useful TUI Shortcuts

| Shortcut / Command | Action |
| :--- | :--- |
| `Ctrl+P` / `F1` | Open the fuzzy command palette |
| `Ctrl+M` / `/model` | Switch model or provider |
| `Tab` / `Alt+1..4` | Switch between the 4 TUI views |
| `Ctrl+B` | Toggle the telemetry sidebar |
| `Ctrl+Y` / `Ctrl+N` | Approve or deny a pending governed action |
| `/status`, `/diff`, `/test`, `/lint` | Run governed coding checks from the prompt |

---

## Workspace Layout

Pandora is organized into **8 Rust workspace crates**, a desktop workbench, and client SDKs:

| Path | Responsibility |
| :--- | :--- |
| [`crates/pandora-types`](crates/pandora-types) | Core domain types, capability IDs, context provenance, and RPC contracts |
| [`crates/agent-net-core`](crates/agent-net-core) | Encrypted mesh transport primitives and peer messaging types |
| [`crates/pandora-runtime`](crates/pandora-runtime) | Core execution loop, `Parliament`, `ShadowCouncil`, `ReferenceMonitor`, `MemoryEngine`, `ContextVfs`, `LatsEngine`, `FleetEngine`, `PatchTxEngine`, `PANOPTIKON` (31 modules), `SANJAY` (7 engines / 28 modules), and `reliability_science` |
| [`crates/pandora-harnesses`](crates/pandora-harnesses) | Built-in domain harnesses (`coding`, `research`, `design`, `security`, `debugging`, `data`, `operations`) and deterministic routing |
| [`crates/pandora-provider`](crates/pandora-provider) | Multi-provider LLM transport, protocol bridges, token accounting, and prompt caching |
| [`crates/pandora-sandbox`](crates/pandora-sandbox) | OS process confinement (Linux Landlock + seccomp, macOS Seatbelt, Windows Job Objects) |
| [`crates/pandora-service`](crates/pandora-service) | Authenticated loopback JSON-RPC daemon with Ed25519 device proofs and tenant isolation |
| [`crates/pandora-cli`](crates/pandora-cli) | The `pandora` binary: Ratatui TUI, interactive `chat`, and 53 CLI commands |
| [`apps/pandora-desktop`](apps/pandora-desktop) | Pandora Studio desktop workbench (Tauri v2) |
| [`apps/pandora_flutter`](apps/pandora_flutter) | Flutter companion client for mobile/desktop monitoring |
| [`npm/pandora-cli`](npm/pandora-cli) | Typed TypeScript client (`PandoraClient`) and native binary launcher |
| [`sdk/`](sdk) | Starter templates for custom [Domain Harnesses](sdk/domain-harness-starter/README.md), [Meta Harnesses](sdk/meta-harness-starter/README.md), and [Wasm Gene Packs](sdk/gene-pack/README.md) |

---

## Documentation

- **Getting Started:** [Quickstart Guide](docs/QUICKSTART.md) · [Installation](docs/INSTALL.md) · [Configuration](docs/CONFIGURATION.md) · [Why Pandora?](docs/WHY_PANDORA.md)
- **Architecture & Internals:** [Architecture Guide](docs/ARCHITECTURE.md) · [Runtime Inventory](docs/INVENTORY.md) · [PANOPTIKON Defense Suite](docs/PANOPTIKON.md) · [5-Tier Memory](docs/MEMORY.md) · [Prompt Caching](docs/PROMPT_CACHING.md)
- **CLI & SDKs:** [CLI Reference](docs/CLI.md) · [CLI Commands Summary](docs/CLI_COMMANDS_REFERENCE.md) · [JSON Contract](docs/CLI_JSON.md) · [TypeScript SDK](docs/TYPESCRIPT.md)
- **Extensibility:** [Harnesses](docs/HARNESSES.md) · [Custom Harnesses & Genes](docs/CUSTOM_HARNESSES_AND_GENES.md) · [WebAssembly Genes](docs/WASM.md) · [Skills](docs/SKILLS.md) · [MCP Integration](docs/MCP.md)
- **Operations & Governance:** [Production Guide](docs/PRODUCTION.md) · [Fleet & Orchestration](docs/FLEET.md) · [Evaluation](docs/EVALUATION.md) · [Security Policy](SECURITY.md) · [Contributing](CONTRIBUTING.md) · [Roadmap](docs/ROADMAP.md) · [Releases](RELEASES.md)

---

## Contributing & License

Contributions are welcome—especially bug reports with minimal reproductions, tests, documentation improvements, and custom harnesses. See [CONTRIBUTING.md](CONTRIBUTING.md) to get started and [SECURITY.md](SECURITY.md) for private vulnerability reporting.

Pandora is licensed under the [GNU General Public License v3.0 (GPL-3.0-or-later)](LICENSE).
