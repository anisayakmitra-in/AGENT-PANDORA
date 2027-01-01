# AGENT-PANDORA Roadmap

This roadmap tracks what is shipped in `v4.4.5` and where Pandora is heading next. We keep shipped behavior clearly separated from planned work: nothing counts as shipped until it is in `main`, passes CI (`cargo fmt`, `cargo clippy -D warnings`, `cargo test`), and has reproducible verification.

---

## Shipped Milestones

| Release | Focus | Highlights |
| :--- | :--- | :--- |
| **v1.x** | Governed Core | `ExecutionController -> Parliament -> ReferenceMonitor -> EffectExecutor` pipeline, one-shot `EffectPermit` tokens, OS process confinement (`pandora-sandbox`), Cosign-verified releases. |
| **v2.x** | Memory & Evaluation | 5-tier SQLite WAL memory (`L0`–`L4`), `pandora://` `ContextVfs`, signed `.capsule.json` export, GEPA multi-objective evaluation, and canary gating. |
| **v3.x** | Reasoning, TUI & Fleet | 4-view Ratatui TUI workbench, System 1 `DecisionEngine` + System 2 `LatsEngine` (MCTS), `FleetEngine` worker leases, DPO distillation, and tropical HNSW indexing. |
| **v4.0–v4.3** | Multi-Surface & Mesh | `pandora-service` authenticated loopback RPC, grammar-constrained synthesis (`GrammarMaskEngine`), PBFT/CRDT swarm primitives, post-quantum hybrid signing (`pq_attestation`), and Pandora Studio desktop workbench (`apps/pandora-desktop`). |
| **v4.4.0–v4.4.4** | PANOPTIKON & Studio Parity | 31-module **PANOPTIKON** defense & quality suite (`pandora panoptikon`), `PatchTx` atomic rollback & cross-harness handoffs, Flutter companion parity (`apps/pandora_flutter`), and Neutral/Spatial Studio UI modes. |
| **v4.4.5** | Reliability Science, SANJAY & Cleanup | Live `AgentLoop` reliability guards (120k token & 3-in-6 loop circuit breakers, MOP context resets, `SettlingDetector`, `EchoChamber` unfaithful-report guard), 28-module defensive **SANJAY** layer with 45-language Babel (`pandora sanjay`), removal of 71 unused theoretical prototype modules (-27.5k lines), hardened `cosign` SHA-256 verification in installers, and SQLite `PRAGMA quick_check` / WAL checkpoint helpers. |

---

## Active & Upcoming Priorities

### 1. Live Reliability & Recovery Polish
- Surface live circuit-breaker, settling-detector, and `EchoChamber` findings directly in the TUI console and Pandora Studio Activity feed.
- Add automated backup verification drills (`pandora backup create` + `restore --dry-run` + `verify_integrity`) to CI.

### 2. First-Run Onboarding & Everyday Ergonomics
- Streamline first-run `pandora setup` with guided local-model detection (Ollama/LM Studio) and a single-command demo workflow.
- Continue simplifying Studio UI copy and workflows so everyday coding tasks (chat, diff review, undo, scheduled tasks) require zero internal jargon.

### 3. Supply-Chain & Sandbox Hardening
- Expand native sandbox integration tests across Linux (Landlock + seccomp), macOS (Seatbelt), and Windows (Job Objects).
- Enforce SBOM + signature checks across admitted Wasm Gene packages and distribution caches.

### 4. Performance & Maintainability
- Keep `pandora-runtime` lean, fast to compile, and benchmarked with reproducible pure-`std` throughput benchmarks (`cargo bench -p pandora-runtime --locked`).
- Maintain strict `#![forbid(unsafe_code)]`, zero clippy warnings, and honest documentation that stays in sync with the codebase.

---

## How Proposals Work

If you want to propose a new milestone or claim an area above, open an issue describing the user-visible problem, the authority boundary it touches, and how we can test both the happy path and the failure path. See [CONTRIBUTING.md](../CONTRIBUTING.md) for details.
