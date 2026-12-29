# Design Specification: PANOPTIKON Full Upgrade (31-Module Sovereign Defense & Quality Engine)

**Date:** 2026-12-29  
**Branch:** `feat/panoptikon-31-modules`  
**Target Codebase:** `AGENT-PANDORA` (`crates/pandora-runtime`, `crates/pandora-cli`, `apps/pandora-desktop`)

---

## 1. Intent & Why

AI coding agents fail in predictable, high-consequence ways that conventional linters miss:
- **Reward hacking:** deleting test assertions, adding `#[ignore]`, or swallowing `Result`s to claim "tests pass".
- **Summary omissions:** touching auth, CI workflows, or `Cargo.toml` while describing the change as "minor CSS cleanup".
- **Invariant erosion:** silently deleting `#![forbid(unsafe_code)]`, `SAFETY:` comments, or operator-pinned `AGENTS.md` / `MEMORY.md` rules.
- **Cross-session doom loops:** repeating identical build/lint failures across turns without distilling permanent fixes.
- **Untracked irreversible actions:** force-pushes, purges, or wide rewrites without verified checkpoints.

PANOPTIKON preserves all **31 canonical module names** plus the **Permanence Kernel** (`PanoptikonKernel`) and **ARGOS-PERPETUA** (`ArgosCollector`), inverting every concept into a **100% local-first, zero-telemetry, pure-Rust (`#![forbid(unsafe_code)]`)** defense and code-quality architecture that protects the developer and their codebase.

---

## 2. Goals, Non-Goals & Anti-Goals

### Goals
- Keep all 31 exact module names intact inside one cohesive submodule tree (`crates/pandora-runtime/src/panoptikon/`), avoiding flat-module sprawl in `pandora-runtime/src/lib.rs`.
- Back stateful modules (`HADES LEDGER`, `MNEMOSYNE OVERRIDE`, `SISYPHUS ENGINE`, `OUROBOROS LOOP`, `GORGON ARRAY`, per-module policy toggles) with a real **SQLite WAL store** (`.pandora/panoptikon.db`).
- Deepen static & workspace analysis in `ARGOS-PERPETUA` and core modules: staged + unstaged diffs, real workspace Cargo reverse-dependency graph (`MEDEA CALCULUS`), Shannon-entropy secret detection (`LETHE PROTOCOL`), multi-language reward-hacking checks (`PANOPTES SCORE`), repo version-drift detection (`KRONOS KEEPER`), and real `.pandora/tx/` orphan/checkpoint checks (`THANATOS ARCHIVE` / `LEVIATHAN PROTOCOL`).
- Expose 8 CLI subcommands (`list`, `scan`, `inspect`, `gate`, `pin`, `verify-pins`, `ledger`, `lessons`, `policy` — full JSON + human output + bash/zsh/fish/PowerShell completions).
- Wire `PanoptikonKernel` into `pandora-desktop` (`Cold Diff Review` task + loopback `GET /api/panoptikon/scan`) and surface a minimal, neutral **Review Integrity Strip** in Pandora Studio without introducing jargon or visual clutter.

### Non-Goals
- No cloud telemetry, remote reporting, or external SaaS dependencies.
- No LLM API calls required for deterministic baseline scans (must execute in milliseconds offline).
- No modification to `.pandora/tx/` schema or breaking changes to existing Tauri IPC commands.

### Anti-Goals
- No placeholder/stub modules returning unconditional `Pass` without real evaluation logic.
- No noisy false positives on clean diffs or legitimate test fixtures.
- No dystopian/jargon copy exposed in the default Pandora Studio UI (exact module names belong in Rust API, CLI `pandora panoptikon`, and expandable diagnostic details).

---

## 3. Approaches Considered

| Approach | Description | Trade-offs | Decision |
|---|---|---|---|
| **A. Stateless Diff Linter Only** | Keep all 31 modules purely stateless over `git diff` string matching. | Fast and simple, but `HADES LEDGER`, `MNEMOSYNE` pinning, `SISYPHUS` cross-session friction, and `OUROBOROS` rule distillation cannot persist across runs. | Rejected — leaves half the architecture shallow. |
| **B. Separate Workspace Crate (`crates/pandora-panoptikon`)** | Add a 9th crate to workspace `Cargo.toml`. | Clean isolation, but triggers workspace `Cargo.lock` churn and duplicates SQLite WAL helpers already in `pandora-runtime`. | Rejected — unnecessary workspace lock churn. |
| **C. Cohesive `pandora-runtime::panoptikon` + SQLite WAL Store + CLI + Desktop Integration** | Single `pub mod panoptikon;` tree in `pandora-runtime` with `store.rs` (SQLite WAL), upgraded `ArgosCollector` & 31 real modules, full CLI surface, and direct Desktop/Studio Review wiring. | Zero new external dependencies, reuses existing `rusqlite`/`sha2`/`serde`, keeps `lib.rs` clean (+1 line), persists tamper-evident audit chains & pins across sessions, and integrates directly into Pandora Studio Review. | **Selected** |

---

## 4. Detailed Component Architecture

### 4.1 Persistent SQLite WAL Store (`panoptikon/store.rs`)
Stored at `<workspace>/.pandora/panoptikon.db` (created lazily with `0o600` permissions on Unix and `configure_sqlite_wal`):
- `hades_ledger (seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT, ts INTEGER, prev_hash TEXT, payload TEXT, hash TEXT)` — append-only SHA-256 hash chain recording every scan and `MOLOCH` gate event, with `verify_chain()` tamper detection.
- `mnemosyne_pins (rel_path TEXT PRIMARY KEY, sha256 TEXT, pinned_at INTEGER)` — operator-pinned SHA-256 fingerprints for high-value invariant files (`AGENTS.md`, `MEMORY.md`, `.pandora/feature_map.json`, etc.).
- `sisyphus_friction (signature TEXT PRIMARY KEY, module_name TEXT, count INTEGER, last_seen INTEGER, sample_message TEXT)` — cross-session aggregator feeding `SISYPHUS ENGINE` and `OUROBOROS LOOP` lesson distillation.
- `gorgon_metrics (seq INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER, panoptes_score INTEGER, warnings INTEGER, blocks INTEGER, duration_ms INTEGER)` — historical integrity & latency trend tracking.
- `module_policies (module_slug TEXT PRIMARY KEY, enabled INTEGER NOT NULL)` — per-workspace operator enable/disable overrides (`MOLOCH` #31 cannot be disabled via policy).

### 4.2 Deepened Analysis Across All 31 Modules
- **ARGOS-PERPETUA (`ArgosCollector`):** Captures both unstaged + staged git diffs, workspace Cargo dependency graph, `.pandora/tx/` checkpoint state, root vs `scripts/` installer version strings, and loads `PanoptikonStore` pins/history/policies when `.pandora/panoptikon.db` exists.
- **`PANOPTES SCORE` (#3):** Multi-language test weakening detection (Rust `assert*`/`#[ignore]`/`#[allow(warnings)]`, JS/TS `expect`/`.skip`/`xit`, Dart `skip: true`, Python `@pytest.mark.skip`), swallowed critical `Result`s, and transparent penalty breakdown.
- **`LETHE PROTOCOL` (#8):** Known credential prefix detection + **Shannon entropy scanner** (`>= 4.3` bits/char on quoted assignments to `key`/`token`/`secret`/`password`/`auth` identifiers, ignoring hex digests and test placeholders).
- **`MNEMOSYNE OVERRIDE` (#5):** Diff-based `#![forbid(unsafe_code)]` / `SAFETY:` / docstring erosion checks **plus** live SHA-256 verification against all pinned files in `mnemosyne_pins`.
- **`MEDEA CALCULUS` (#12):** Dynamically parses `[dependencies]` across `crates/*/Cargo.toml` in `workspace_root` to compute exact transitive reverse-dependent crates and tailored `cargo test -p ...` commands.
- **`KRONOS KEEPER` (#21):** Detects stale reads **plus** workspace version drift across `Cargo.toml`, `install.sh`, `install.ps1`, `scripts/install.sh`, and `scripts/install.ps1`.
- **`ATLAS WEIGHT` (#22):** Tracks file growth, deferred-work comment spikes, and deep indentation nesting (`>= 24` leading spaces / 6+ levels).
- **`BASILISK WATCH` (#9):** Detects `unsafe`, JS `eval`/`Function`/`innerHTML`, raw `Command::new("sh")`, and `format!("SELECT ...` SQL interpolation.
- **`MOLOCH` (#31):** Un-disableable Apex Crown gate computing an 8-layer summary and enforcing upstream-block + operator-confirmation + checkpoint readiness checks.

### 4.3 CLI Surface (`pandora panoptikon`)
Subcommands: `list`, `scan`, `inspect`, `gate`, `pin`, `verify-pins`, `ledger`, `lessons`, `policy` (all supporting `--json` and wired into bash, zsh, fish, and PowerShell completions).

### 4.4 Pandora Desktop & Studio UI Integration
- `apps/pandora-desktop/src-tauri/src/lib.rs`:
  - Upgrade `"review"` (`Cold Diff Review`) task to run `ArgosCollector::collect(&root)` + `PanoptikonKernel::new().evaluate_all(&ctx)` and report live score + findings.
  - Add Tauri command `get_panoptikon_scan` + local loopback endpoint `GET /api/panoptikon/scan`.
- `apps/pandora-desktop/ui/`:
  - Render a compact, neutral **Integrity Bar** inside `#tab-review` showing score (`Integrity 1000/1000`), finding counts, and plain-English expandable findings (matching `#17171A` / `#1E1E21` / `1px solid #2A2A2E`).

---

## 5. Verification Strategy
1. `cargo fmt --all -- --check` + Desktop `cargo fmt -- --check`
2. `cargo clippy -p pandora-runtime -p pandora-cli --all-targets -- -D warnings` + Desktop `cargo clippy --all-targets -- -D warnings`
3. `cargo test -p pandora-runtime --lib panoptikon` (all 31 modules + SQLite store + entropy + Cargo reverse deps + version drift + pin tamper detection)
4. `cargo test -p pandora-cli --bin pandora -- panoptikon completions usage root_command every_documented`
5. `cargo test --manifest-path apps/pandora-desktop/src-tauri/Cargo.toml --lib`
6. `node --check apps/pandora-desktop/ui/app.js && node --check apps/pandora-desktop/ui/studio.js`
7. Live CLI end-to-end smoke test (`list`, `scan`, `pin`, `verify-pins`, `ledger --verify`, `lessons`, `gate`).
