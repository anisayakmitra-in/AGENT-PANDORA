# Project Overview — AGENT-PANDORA (`v4.4.5`)

AGENT-PANDORA is a local-first, governed AI coding agent runtime and workbench written in Rust. This document summarizes the active workspace layout, engineering invariants, and verification workflow for maintainers and contributors.

## Workspace Crates (8)

All crates except the OS-specific confinement shim in `pandora-sandbox` enforce `#![forbid(unsafe_code)]`.

| Crate | Purpose |
| :--- | :--- |
| `crates/pandora-types` | Shared domain types, capability identifiers, context provenance, distillation telemetry, and service RPC contracts |
| `crates/agent-net-core` | Encrypted mesh transport primitives and peer messaging contracts |
| `crates/pandora-runtime` | Core execution loop (`AgentLoop`), `ExecutionController`, `Parliament`, `ShadowCouncil`, `ReferenceMonitor`, `MemoryEngine`, `ContextVfs`, `HnswIndex`, `LatsEngine`, `FleetEngine`, `PatchTxEngine`, `CockpitWebServer`, `PANOPTIKON` (31 modules), `SANJAY` (7 consolidated engines / 28 modules), and `reliability_science` |
| `crates/pandora-harnesses` | Built-in domain harnesses (`coding`, `research`, `design`, `security`, `debugging`, `data`, `operations`), verification genes, and deterministic routing |
| `crates/pandora-provider` | Multi-provider LLM transport, protocol bridges, streaming delta translation, and token accounting |
| `crates/pandora-sandbox` | OS-level process confinement (Linux Landlock + seccomp, macOS Seatbelt, Windows Job Objects) |
| `crates/pandora-service` | Authenticated loopback HTTP/JSON-RPC daemon with Ed25519 device proofs and tenant isolation |
| `crates/pandora-cli` | The `pandora` binary: 4-view Ratatui TUI, `chat`, 53 structured CLI commands, and shell completions |

## Companion Apps & SDKs

- `apps/pandora-desktop`: Pandora Studio native desktop app (Tauri v2).
- `apps/pandora_flutter`: Flutter companion client mirroring Cockpit, PANOPTIKON, SANJAY, and `PatchTx` endpoints.
- `npm/pandora-cli`: TypeScript client (`PandoraClient`) and native binary launcher.
- `sdk/`: Starter templates for custom Domain Harnesses, Meta Harnesses, and WebAssembly Gene Packs.

## Engineering Invariants

1. **Single authority chain:** `ExecutionController -> ShadowCouncil -> Parliament -> ReferenceMonitor -> EffectExecutor -> Receipt`. Neither the model nor self-improvement loops can mint permits or alter policy roots.
2. **Fail-closed defaults:** Ambiguous routing, expired permits, invalid package signatures, or corrupt SQLite state fail closed.
3. **Memory safety:** `#![forbid(unsafe_code)]` across all core crates.
4. **Live reliability guards:** `AgentLoop` enforces per-episode input-token limits (120k), 3-in-6 identical `(tool, args)` loop circuit breakers, sliding-window entropy resets, state-settling detection, and `EchoChamber` unfaithful-report verification against real tool traces.
5. **Reproducible quality gates:** Every change must pass formatting, strict Clippy, unit/integration tests, and repository/documentation validation.

## Local Verification Commands

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --lib --tests
python3 scripts/validate_docs.py --root .
python3 scripts/validate_repo.py --root .
```

## Key References

- [README](README.md) — Quick start and feature overview
- [Architecture](docs/ARCHITECTURE.md) — Detailed runtime and authority-boundary design
- [PANOPTIKON](docs/PANOPTIKON.md) — 31-module defense and code-quality suite
- [CLI Commands Reference](docs/CLI_COMMANDS_REFERENCE.md) — CLI surface and automation contracts
- [Changelog](CHANGELOG.md) — Complete release history through `v4.4.5`
- [Contributing](CONTRIBUTING.md) — Contribution guidelines and review checklist
