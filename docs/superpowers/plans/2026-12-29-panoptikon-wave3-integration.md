# PANOPTIKON Wave 3 Integration Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver Wave 3 of PANOPTIKON across AGENT-PANDORA: fail-safe `.panoptikonignore` suppression rules, `--base <ref>` PR diff-range scanning, `pandora doctor` integrity diagnostics, `KRONOS KEEPER` installer version alignment (`install.sh` / `install.ps1`), interactive Pandora Studio Settings > Controls 31-module policy & `HADES LEDGER` UI, and a SHA-pinned GitHub Actions SARIF CI workflow.

**Architecture:** All suppression parsing and git range collection live cleanly inside `crates/pandora-runtime/src/panoptikon/` with zero new crates and `#![forbid(unsafe_code)]`. CLI (`pandora panoptikon` and `pandora doctor`), Desktop Tauri/loopback HTTP bridge, Studio UI, and GitHub Actions consume those exact runtime primitives without duplicating policy or ledger logic.

**Tech Stack:** Rust (`pandora-runtime`, `pandora-cli`, `pandora-desktop`), SQLite WAL (`.pandora/panoptikon.db`), vanilla JS/HTML/CSS (`apps/pandora-desktop/ui/`), GitHub Actions (SHA-pinned SARIF upload).

**Spec:** [2026-12-29-panoptikon-full-upgrade-design.md](file:///home/antigravity/anisayakmitra-in/AGENT-PANDORA/docs/superpowers/specs/2026-12-29-panoptikon-full-upgrade-design.md)

## Global Constraints

- `#![forbid(unsafe_code)]` MUST remain active across `pandora-runtime`, `pandora-cli`, and `pandora-desktop`.
- Zero new external Cargo dependencies.
- All 31 canonical PANOPTIKON module names remain intact in Rust API and CLI; `MOLOCH` (#31) can NEVER be disabled or suppressed.
- Studio UI stays strictly neutral (`#17171A` canvas, `#1E1E21` surface, `#2A2A2E` 1px borders, no purple/gold wash, no emojis).
- Every `.github/workflows/*.yml` action reference MUST pin a full 40-char commit SHA (`scripts/validate_repo.py`).
- All markdown docs MUST pass `python3 scripts/validate_docs.py` (no unfinished doc markers, no broken relative links).
- Never commit untracked `apps/pandora-desktop/src-tauri/gen/schemas/linux-schema.json`.
- Never accept a task without `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` passing.

## Review Focus

1. **Git option injection via `--base`:** Passing `--base --exec=...` or `--base -u` must be rejected/ignored before invoking `git diff`; pinned by `panoptikon::tests::wave3_ignore_rules_and_base_ref_validation_are_fail_safe`.
2. **Safety-floor bypass via `.panoptikonignore`:** Writing `code:LETHE_SECRET_LITERAL`, `code:BASILISK_UNSAFE_BLOCK`, `code:HADES_LEDGER_TAMPERED`, `code:MNEMOSYNE_PINNED_FILE_TAMPERED`, or `module:moloch` into `.panoptikonignore` must NEVER suppress those critical security locks; pinned by `panoptikon::tests::wave3_ignore_rules_and_base_ref_validation_are_fail_safe`.
3. **`MOLOCH` disable attempt over Desktop loopback HTTP:** `POST /api/panoptikon/policy` with `{"module":"moloch","enabled":false}` must return HTTP 400 and leave `MOLOCH` enabled; pinned by `tests::panoptikon_policy_and_ledger_loopback_routes_enforce_moloch_lock`.
4. **Suppression transparency:** Suppressed non-critical findings must increment `PanoptikonReport.suppressed_count` and never silently vanish without an audit count; pinned by `panoptikon::tests::wave3_ignore_rules_and_base_ref_validation_are_fail_safe`.
5. **Doctor command backward compatibility:** Adding the `panoptikon` check to `pandora doctor` must NOT mark an otherwise healthy workspace unhealthy when only warnings exist, while accurately reporting the score and counts; pinned by `commands::doctor::tests::doctor_includes_panoptikon_integrity_check`.

---

### Task 1: Runtime `.panoptikonignore` Suppression Engine & `ArgosCollector::collect_since`

**Files:**
- Create: `crates/pandora-runtime/src/panoptikon/ignore.rs`
- Modify: `crates/pandora-runtime/src/panoptikon/mod.rs`
- Modify: `crates/pandora-runtime/src/panoptikon/report.rs`
- Test: `crates/pandora-runtime/src/panoptikon/tests.rs`

**Interfaces:**
- Consumes: `ModuleId`, `Finding`, `ModuleVerdict`, `VerdictStatus`, `InspectionContext`, `PanoptikonReport`, `run_git_readonly` in `crates/pandora-runtime/src/panoptikon/mod.rs`.
- Produces:
  - `pub struct PanoptikonIgnore` in `crates/pandora-runtime/src/panoptikon/ignore.rs` with:
    - `pub fn parse(raw: &str) -> Self`
    - `pub fn load_from_workspace(workspace_root: &Path) -> Self`
    - `pub fn is_suppressed(&self, module: ModuleId, finding: &Finding) -> bool`
    - `pub fn is_empty(&self) -> bool`
  - `pub fn is_safe_git_ref(raw: &str) -> bool` in `crates/pandora-runtime/src/panoptikon/mod.rs`
  - `ArgosCollector::collect_since(workspace_root: &Path, base_ref: Option<&str>) -> InspectionContext`
  - `InspectionContext.ignore_rules: PanoptikonIgnore`
  - `PanoptikonReport.suppressed_count: usize`

- [ ] **Step 1: Write the failing runtime test**

Add `wave3_ignore_rules_and_base_ref_validation_are_fail_safe` in `crates/pandora-runtime/src/panoptikon/tests.rs` asserting:
- `PanoptikonIgnore::parse("code:KRONOS_VERSION_DRIFT\npath:scratch/\ncode:LETHE_SECRET_LITERAL\ncode:BASILISK_UNSAFE_BLOCK\nmodule:moloch\n")` suppresses `KRONOS_VERSION_DRIFT` and findings located in `scratch/temp.bak`.
- `PanoptikonKernel::evaluate_all` with those rules drops `KRONOS_VERSION_DRIFT`, increments `report.suppressed_count >= 1`, and STILL blocks `LETHE_SECRET_LITERAL` (`ghp_1234567890`) and `BASILISK_UNSAFE_BLOCK` (`unsafe { ... }`).
- `is_safe_git_ref("origin/main") == true`, `is_safe_git_ref("HEAD~3") == true`, `is_safe_git_ref("--exec=evil") == false`, `is_safe_git_ref("-u") == false`, `is_safe_git_ref("main;rm -rf /") == false`.
- `report.to_markdown()` includes `Suppressed:` when `report.suppressed_count > 0`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p pandora-runtime --lib -- wave3_ignore_rules_and_base_ref_validation_are_fail_safe`
Expected: FAIL (compile error: `PanoptikonIgnore`, `is_safe_git_ref`, `suppressed_count` not defined).

- [ ] **Step 3: Implement `ignore.rs` and wire into `mod.rs` & `report.rs`**

- Create `crates/pandora-runtime/src/panoptikon/ignore.rs` implementing `PanoptikonIgnore` with `codes: BTreeSet<String>`, `path_prefixes: Vec<String>`, `modules: BTreeSet<ModuleId>`.
- Enforce hardcoded non-suppressible safety floor: `ModuleId::Moloch` and finding codes `LETHE_SECRET_LITERAL`, `BASILISK_UNSAFE_BLOCK`, `HADES_LEDGER_TAMPERED`, `MNEMOSYNE_PINNED_FILE_TAMPERED`, `MOLOCH_IRREVERSIBLE_UNCONFIRMED`.
- In `mod.rs`: export `pub mod ignore; pub use ignore::PanoptikonIgnore;`, add `pub ignore_rules: PanoptikonIgnore` to `InspectionContext`, add `pub suppressed_count: usize` to `PanoptikonReport`, filter non-floor findings in `PanoptikonKernel::evaluate_all` while recomputing verdict status/score via `ModuleVerdict::from_findings` when findings are suppressed, add `is_safe_git_ref`, and implement `ArgosCollector::collect_since(workspace_root, base_ref)` (`collect()` delegates to `collect_since(workspace_root, None)`).
- In `report.rs`: include `suppressed_count` in `to_markdown()` (when `> 0`) and in `to_sarif_json()` `runs[0].properties.suppressedCount`.

- [ ] **Step 4: Run tests and clippy to verify pass**

Run: `cargo clippy -p pandora-runtime --all-targets -- -D warnings && cargo test -p pandora-runtime --lib -- panoptikon`
Expected: PASS (0 warnings, all panoptikon runtime tests pass).

- [ ] **Step 5: Commit Task 1**

```bash
git add crates/pandora-runtime/src/panoptikon/ignore.rs crates/pandora-runtime/src/panoptikon/mod.rs crates/pandora-runtime/src/panoptikon/report.rs crates/pandora-runtime/src/panoptikon/tests.rs
git commit -m "feat(panoptikon): add fail-safe .panoptikonignore rules and --base git range scanning"
```

---

### Task 2: CLI `--base <ref>`, `pandora doctor` PANOPTIKON Check, and Installer Version Sync

**Files:**
- Modify: `install.sh` (line 9: `v4.2.9` -> `v4.4.3`)
- Modify: `install.ps1` (line 7: `v4.2.9` -> `v4.4.3`)
- Modify: `crates/pandora-cli/src/commands/panoptikon.rs`
- Modify: `crates/pandora-cli/src/commands/doctor.rs`
- Modify: `crates/pandora-cli/src/commands/mod.rs`

**Interfaces:**
- Consumes: `ArgosCollector::collect_since`, `is_safe_git_ref`, `PanoptikonReport.suppressed_count` from Task 1.
- Produces:
  - `pandora panoptikon scan --base <ref>` CLI flag (rejects unsafe git ref with `CliError::usage`).
  - `pandora doctor` `checks[]` object `{ "check": "panoptikon", "status": "ok"|"warn"|"block", "panoptes_score": u16, "modules": 31, "passed": usize, "warned": usize, "blocked": usize, "moloch_locked": true, ... }`.

- [ ] **Step 1: Write the failing CLI tests**

- In `crates/pandora-cli/src/commands/panoptikon.rs`, add test `scan_rejects_unsafe_base_ref_and_respects_panoptikonignore` asserting:
  - `execute(&["scan", "--base", "--exec=bad", "--no-record"])` returns `Err`.
  - Workspace containing `.panoptikonignore` with `code:THANATOS_ARTIFACT_CLUTTER` suppresses `scratch/temp.bak` and reports `suppressed_count >= 1`.
- In `crates/pandora-cli/src/commands/doctor.rs`, add unit test `doctor_includes_panoptikon_integrity_check` asserting the `panoptikon_health_check(&tmp)` helper returns JSON with `"check": "panoptikon"`, `"modules": 31`, `"moloch_locked": true`, and `"panoptes_score": 1000`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p pandora-cli --bin pandora -- scan_rejects_unsafe_base_ref_and_respects_panoptikonignore doctor_includes_panoptikon_integrity_check`
Expected: FAIL (missing `--base` handling and `panoptikon_health_check`).

- [ ] **Step 3: Implement CLI `--base`, `doctor` check, and align `install.sh` / `install.ps1`**

- Update `install.sh` (`version="${PANDORA_VERSION:-v4.4.3}"`) and `install.ps1` (`$defaultVersion = "v4.4.3"`).
- In `crates/pandora-cli/src/commands/panoptikon.rs`: allow `"base"` option in `parse_options`, validate via `is_safe_git_ref`, pass to `ArgosCollector::collect_since(&workspace, base_ref)`, and show `suppressed` count in human summary when `> 0`.
- In `crates/pandora-cli/src/commands/mod.rs`: add `[--base <ref>]` to `panoptikon` usage line.
- In `crates/pandora-cli/src/commands/doctor.rs`: add `fn panoptikon_health_check(workspace: &Path) -> Value` and push into `checks` in `execute()`.

- [ ] **Step 4: Run CLI tests and clippy**

Run: `cargo clippy -p pandora-cli --all-targets -- -D warnings && cargo test -p pandora-cli --bin pandora -- panoptikon doctor completions usage root_command every_documented slash`
Expected: PASS (0 warnings, all targeted CLI tests pass).

- [ ] **Step 5: Commit Task 2**

```bash
git add install.sh install.ps1 crates/pandora-cli/src/commands/panoptikon.rs crates/pandora-cli/src/commands/doctor.rs crates/pandora-cli/src/commands/mod.rs
git commit -m "feat(cli): add panoptikon --base scanning, doctor integrity check, and sync installer versions"
```

---

### Task 3: Desktop Policy & Ledger IPC/HTTP API + Studio Settings > Controls Governance UI

**Files:**
- Modify: `apps/pandora-desktop/src-tauri/src/lib.rs`
- Modify: `apps/pandora-desktop/ui/index.html`
- Modify: `apps/pandora-desktop/ui/studio.js`
- Modify: `apps/pandora-desktop/ui/pandora-studio.css`

**Interfaces:**
- Consumes: `PanoptikonStore`, `ModuleId::ALL`, `ReceiptRecord`, `DistilledLesson` from `pandora_runtime::panoptikon`.
- Produces:
  - Tauri IPC commands & loopback HTTP routes:
    - `get_panoptikon_policy` / `GET /api/panoptikon/policy` -> `{ modules: [{ number, id, name, layer, summary, enabled, locked }], moloch_locked: true }`
    - `set_panoptikon_policy` / `POST /api/panoptikon/policy` (body `{"module": string, "enabled": bool}`) -> updated policy payload (HTTP 400 when attempting to disable `MOLOCH` or unknown module)
    - `get_panoptikon_ledger` / `GET /api/panoptikon/ledger` -> `{ chain_intact, checked, errors, entries, lessons }`
  - Studio Settings > Controls UI: `#panoptikon-modules-list` (31-module toggle list with `MOLOCH` locked badge) and `#panoptikon-ledger-card` (chain status + recent audit receipts + lessons).

- [ ] **Step 1: Write the failing desktop Rust test**

Add `panoptikon_policy_and_ledger_loopback_routes_enforce_moloch_lock` in `apps/pandora-desktop/src-tauri/src/lib.rs` asserting:
- `GET /api/panoptikon/policy` returns HTTP 200 with 31 modules and `moloch_locked == true`.
- `POST /api/panoptikon/policy` with `{"module":"moloch","enabled":false}` returns HTTP 400.
- `POST /api/panoptikon/policy` with `{"module":"atlas-weight","enabled":false}` returns HTTP 200 and subsequent `GET /api/panoptikon/policy` shows `atlas-weight` `enabled == false`.
- `GET /api/panoptikon/ledger` returns HTTP 200 with `chain_intact == true`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --manifest-path apps/pandora-desktop/src-tauri/Cargo.toml --lib -- panoptikon_policy_and_ledger_loopback_routes_enforce_moloch_lock`
Expected: FAIL (routes return 404 or types not defined).

- [ ] **Step 3: Implement Desktop backend routes/IPC and Studio Settings > Controls UI**

- Add structs `PanoptikonModulePolicyItem`, `PanoptikonPolicyResponse`, `PanoptikonSetPolicyRequest`, `PanoptikonLedgerResponse` and helpers `panoptikon_policy_in`, `panoptikon_set_policy_in`, `panoptikon_ledger_in` in `apps/pandora-desktop/src-tauri/src/lib.rs`.
- Register `get_panoptikon_policy`, `set_panoptikon_policy`, `get_panoptikon_ledger` in `tauri::generate_handler![]` and add the 3 routes in `handle_loopback_http`.
- Update `apps/pandora-desktop/ui/index.html` inside `data-panel="controls"` to add two clean neutral cards: Integrity Modules (31) (`#panoptikon-modules-list`, `#panoptikon-module-filter`) and Audit Ledger (`#panoptikon-ledger-status`, `#panoptikon-ledger-list`, `#btn-refresh-ledger`).
- Update `apps/pandora-desktop/ui/studio.js` with `loadPanoptikonControls()`, `togglePanoptikonModule()`, and `loadPanoptikonLedger()`, invoked when Settings > Controls opens and supporting both Tauri IPC and HTTP loopback fallback.
- Update `apps/pandora-desktop/ui/pandora-studio.css` with compact neutral styles (`#1E1E21`, `1px solid #2A2A2E`, no glows, no purple/gold wash).

- [ ] **Step 4: Run desktop clippy, tests, and JS syntax check**

Run: `node --check apps/pandora-desktop/ui/app.js && node --check apps/pandora-desktop/ui/studio.js && cargo clippy --manifest-path apps/pandora-desktop/src-tauri/Cargo.toml --all-targets -- -D warnings && cargo test --manifest-path apps/pandora-desktop/src-tauri/Cargo.toml --lib`
Expected: PASS (0 warnings, 11/11 desktop tests pass, JS syntax clean). Remove untracked `apps/pandora-desktop/src-tauri/gen/schemas/linux-schema.json`.

- [ ] **Step 5: Commit Task 3**

```bash
rm -f apps/pandora-desktop/src-tauri/gen/schemas/linux-schema.json
git add apps/pandora-desktop/src-tauri/src/lib.rs apps/pandora-desktop/ui/index.html apps/pandora-desktop/ui/studio.js apps/pandora-desktop/ui/pandora-studio.css
git commit -m "feat(desktop): add PANOPTIKON policy/ledger API and Studio Settings > Controls UI"
```

---

### Task 4: SHA-Pinned GitHub Actions SARIF CI Workflow & End-to-End Verification

**Files:**
- Create: `.github/workflows/panoptikon.yml`

**Interfaces:**
- Consumes: `pandora panoptikon scan --base origin/main --format sarif --output panoptikon.sarif --no-record` from Task 2.
- Produces: Automated GitHub Actions workflow uploading PANOPTIKON SARIF 2.1.0 results on pull requests and pushes to `main`.

- [ ] **Step 1: Verify workflow validation baseline**

Run: `python3 scripts/validate_repo.py && python3 scripts/validate_docs.py`
Expected: PASS before adding workflow.

- [ ] **Step 2: Create `.github/workflows/panoptikon.yml`**

Pin exact 40-char commit SHAs already approved in `.github/workflows/security.yml` and `.github/workflows/codeql.yml`:
- `actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1` (`fetch-depth: 0`)
- `dtolnay/rust-toolchain@6c977a6ca4077a0ceb28ffbe03f59d46e9ac8772` (`toolchain: 1.97.1`)
- `Swatinem/rust-cache@6323deb102c322ba6fcbdcafc7e3dddab59af2b6`
- `github/codeql-action/upload-sarif@4c0873ef8656cb3c50b3f42fb63bc1ade0cfa827` (with `if: always()` and `sarif_file: panoptikon.sarif`, `category: panoptikon-31-modules`)

- [ ] **Step 3: Validate repo, docs, full workspace checks, and live CLI smoke tests**

Run:
- `python3 scripts/validate_repo.py && python3 scripts/validate_docs.py`
- `cargo fmt --all -- --check && cargo fmt --manifest-path apps/pandora-desktop/src-tauri/Cargo.toml -- --check`
- `cargo clippy -p pandora-runtime -p pandora-cli --all-targets -- -D warnings && cargo clippy --manifest-path apps/pandora-desktop/src-tauri/Cargo.toml --all-targets -- -D warnings`
- `cargo run -q -p pandora-cli -- panoptikon scan --base main --format sarif --no-record | jq '{version, rules: (.runs[0].tool.driver.rules | length), results: (.runs[0].results | length)}'`
- `cargo run -q -p pandora-cli -- panoptikon scan --no-record` (verify `KRONOS KEEPER` reports ZERO version drift now!)
Expected: All pass with exit code 0, `KRONOS_VERSION_DRIFT` gone.

- [ ] **Step 4: Commit Task 4**

```bash
git add .github/workflows/panoptikon.yml
git commit -m "ci(panoptikon): add SHA-pinned GitHub Actions SARIF scan workflow"
```
