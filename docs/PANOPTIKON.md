# PANOPTIKON — 31-Module Local-First Defense & Quality Suite

PANOPTIKON is **AGENT-PANDORA**'s deterministic, pure-Rust (`#![forbid(unsafe_code)]`), zero-telemetry defense and code-quality engine.

## Architecture

- **Kernel (`PanoptikonKernel`)**: Evaluates 30 upstream modules across 7 functional layers, then feeds all blocking findings into **#31 MOLOCH** (Apex Crown) to gate irreversible actions.
- **Collector (`ArgosCollector`)**: Gathers staged/unstaged git diffs, `<base>...HEAD` ranges, Cargo reverse-dependencies, workspace version strings, `.pandora/tx/` state, `.panoptikonignore`, and persisted SQLite state.
- **Store (`PanoptikonStore`)**: Local SQLite WAL database at `.pandora/panoptikon.db` storing:
  - `hades_ledger`: SHA-256 hash-chained scan and gate receipts (`BEGIN IMMEDIATE` atomic writes)
  - `mnemosyne_pins`: SHA-256 fingerprints of pinned invariant files (`pin_file` / `verify_pins`)
  - `sisyphus_friction`: Recurring finding counters feeding `OUROBOROS LOOP` distilled lessons
  - `gorgon_metrics`: Historical `PANOPTES SCORE`, warning/block counts, and latency telemetry
  - `module_policies`: Per-workspace enable/disable overrides (`MOLOCH` #31 stays locked on)

## 8 Architectural Layers

1. **Verification & Calibration** (`#2 CASSANDRA INVERTED`, `#3 PANOPTES SCORE`, `#15 ANANKE BIND`)
2. **Truth & Spec Integrity** (`#1 ECHO CHAMBER`, `#5 MNEMOSYNE OVERRIDE`, `#17 ERIS SEEDER`, `#26 ORACLE INVERSION`)
3. **Drift & Loop Hygiene** (`#6 IRON MIRROR`, `#7 NARCISSUS TRAP`, `#10 SISYPHUS ENGINE`, `#22 ATLAS WEIGHT`, `#27 SCYLLA & CHARYBDIS`)
4. **Execution Guardrails** (`#4 SHEPHERD`, `#11 TYPHON NET`, `#14 CHARON BRIDGE`, `#24 CERBERUS GATE`)
5. **Secrets & Continuity** (`#8 LETHE PROTOCOL`, `#13 THANATOS ARCHIVE`, `#23 PROMETHEUS CHAIN`)
6. **Impact & Enforcement** (`#12 MEDEA CALCULUS`, `#25 HADES LEDGER`, `#30 LEVIATHAN PROTOCOL`)
7. **Edge, Taint & Resilience** (`#9 BASILISK WATCH`, `#16 SPHINX GATE`, `#18 NEMESIS TRACE`, `#19 PROTEUS MASK`, `#20 HYDRA CELL`, `#21 KRONOS KEEPER`, `#28 OUROBOROS LOOP`, `#29 GORGON ARRAY`)
8. **Apex Crown** (`#31 MOLOCH`)

## Suppression Rules (`.panoptikonignore`)

Supported lines:
- `code:<FINDING_CODE>` — suppress a non-critical finding code
- `path:<prefix>` — suppress non-critical findings under a path prefix
- `module:<slug-or-name>` — suppress non-critical findings from a module

`MOLOCH` (#31), all `FindingSeverity::Critical` findings, and hardcoded security-floor codes (`LETHE_SECRET_EXPOSURE`, `BASILISK_UNSAFE_BLOCK`, `BASILISK_DYNAMIC_EVAL`, `BASILISK_SQL_INTERPOLATION`, `HADES_*`, `MNEMOSYNE_*`) can never be suppressed.

## Studio & Flutter Companion Integration

- **Pandora Studio (`apps/pandora-desktop/`)**:
  - **Review Tab**: Live `PANOPTES` radial gauge, clickable 8-layer health matrix, and 1-click **Copy MD** / **SVG** export.
  - **Settings → Controls**: 31-module policy toggles, `HADES LEDGER` verification, `GORGON ARRAY` score trend sparkline, `MNEMOSYNE` Pin Manager, and `.panoptikonignore` editor.
  - **Tasks Tab**: `PatchTx` checkpoint timeline with unified diff viewer & rollback, plus Cross-Harness Handoff replay.
  - **UI Mode Toggle**: Switch between **Spatial 3D** and **Neutral Studio** (`Ctrl+Shift+U` or topbar button).
- **Flutter Companion (`apps/pandora_flutter/`)**:
  - Mirrors `/api/panoptikon/scan`, `/api/panoptikon/pins`, `/api/panoptikon/ledger`, and `/api/tx/inspect` via `CockpitHttpService`.
