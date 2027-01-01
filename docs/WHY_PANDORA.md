# Why Pandora?

Pandora is an open-source coding agent runtime for work that needs an accountable execution boundary—not just a language model hooked up to a shell.

## The problem it solves

Many agent CLIs focus on the prompt loop and leave permissions, approvals, audit logs, and failure recovery to luck or to the surrounding shell. Pandora keeps those guarantees inside the runtime:

- **Parliament** evaluates policy and pauses for human approval when an action is risky or irreversible.
- **Shadow Council** selects approved Harnesses, Genes, and providers without being able to grant permissions.
- **Harnesses** organize domain workflows (`coding`, `research`, `security`, `debugging`, and more) without becoming an authority.
- **Genes** request bounded, typed work.
- **ReferenceMonitor** is the sole issuer of scoped, expiring, one-shot `EffectPermit` tokens.
- **EffectExecutor** performs only permitted effects inside confinement and records a cryptographic receipt.

```mermaid
flowchart LR
    TUI["Pandora TUI / CLI / Studio"] --> EC["ExecutionController"]
    EC --> LOOP["AgentLoop + Live Reliability Guards"]
    LOOP --> SC["Shadow Council<br/>(Selects Composition)"]
    SC --> PAR["Parliament<br/>(Policy & Approvals)"]
    PAR --> RM["ReferenceMonitor<br/>(One-Shot Permit)"]
    RM --> EX["EffectExecutor<br/>(Confined Sandbox)"]
    EX --> RCPT["Receipt, 5-Tier Memory & PANOPTIKON"]
```

Evaluation and self-improvement loops can propose or score changes, but they cannot mint permits, change policy roots, or activate themselves.

## What is shipped in `v4.4.5`

- **Interactive 4-View TUI & Pandora Studio:** Launch `pandora` for a local Ratatui terminal workbench (console, Kanban/Fleet, memory/VFS, governance/trust, and fuzzy palette `Ctrl+P`), or use Pandora Studio (`apps/pandora-desktop`) and 53 headless `--json` CLI commands.
- **Live Agent Loop Reliability Guards:** Built-in 120k input-token and 3-in-6 identical `(tool, args)` loop circuit breakers, sliding-window entropy resets, state-settling oscillation detection, retry history decontamination, and `EchoChamber` unfaithful-report checks that verify pass claims against actual tool output.
- **PANOPTIKON (31 Modules) & SANJAY (28 Modules):** Deterministic, zero-telemetry static/diff defense across 8 layers (`pandora panoptikon scan`) plus consolidated defensive orchestration and 45-language Babel intent normalization (`pandora sanjay`).
- **5-Tier Hierarchical Memory (`pandora://`):** SQLite WAL storage with integrity checks (`PRAGMA quick_check`), scoped `L0`–`L4` layers, `ContextVfs`, and signed `.capsule.json` exports.
- **Confined Execution & Supply-Chain Security:** OS process confinement (`pandora-sandbox`), fuel-metered WebAssembly Genes (`wasmi`), local governed MCP stdio, Argon2id + XChaCha20-Poly1305 `SecretVault`, and SHA-256 + Cosign verified releases.

Pandora treats tests, receipts, and verified builds—not model promises—as proof that work succeeded.

## Who it is for

Pandora is built for developers, security-minded engineers, and small teams who want a fast local coding agent where you can always inspect **what the agent chose**, **what it was allowed to touch**, and **what actually ran**.

## Further Reading

- [Quickstart Guide](QUICKSTART.md)
- [Architecture Guide](ARCHITECTURE.md)
- [PANOPTIKON Defense Suite](PANOPTIKON.md)
- [CLI Reference](CLI.md)
- [Release Policy](../RELEASES.md)
- [Changelog](../CHANGELOG.md)
- [Security Policy](../SECURITY.md)
