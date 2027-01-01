# Pandora Quickstart Guide

Get up and running with **Pandora** in about two minutes.

---

## 1. Install Pandora

### Prebuilt Binary (Recommended)

**Linux / macOS / WSL:**
```sh
curl -fsSL https://raw.githubusercontent.com/anisayakmitra-in/AGENT-PANDORA/main/install.sh | sh
```

**Windows (PowerShell):**
```powershell
irm https://raw.githubusercontent.com/anisayakmitra-in/AGENT-PANDORA/main/install.ps1 | iex
```

Both installers verify SHA-256 checksums and Cosign release signatures automatically.

### Build from Source

Requires Rust `1.97.1`:
```sh
git clone https://github.com/anisayakmitra-in/AGENT-PANDORA.git
cd AGENT-PANDORA
cargo install --path crates/pandora-cli --locked
```

Verify the install:
```sh
pandora --version
# pandora 4.4.5
```

---

## 2. Configure a Model Provider

Run the interactive setup wizard:
```sh
pandora setup --interactive
```

Or pick a preset directly:
```sh
pandora setup --preset ollama      # Local models via Ollama (no API key required)
pandora setup --preset anthropic
pandora setup --preset openai
pandora setup --preset openrouter
pandora setup --preset deepseek
pandora setup --preset groq
```

Store API keys securely in your environment or in Pandora's encrypted local vault (never in plaintext `config.json`):
```sh
printf '%s' "$OPENAI_API_KEY" | pandora secret set OPENAI_API_KEY --value-stdin
```

Check that everything is healthy:
```sh
pandora doctor
```

---

## 3. Start an Interactive Session

Launch the 4-view terminal workbench:
```sh
pandora
```

Or start a simple line-oriented chat:
```sh
pandora chat
```

### Handy Shortcuts Inside the TUI
- `Ctrl+P` or `F1` — Open the fuzzy command palette.
- `Ctrl+M` or `/model` — Switch models or providers without restarting.
- `Tab` or `Alt+1..4` — Switch between Console, Kanban & Fleet, Memory & Graph, and Governance & Trust.
- `Ctrl+Y` / `Ctrl+N` — Approve or deny a pending action when Pandora asks for confirmation.
- `/status`, `/diff`, `/test`, `/lint` — Run quick governed workspace checks.
- `Ctrl+C` or `/exit` — Exit cleanly with your session saved in SQLite WAL.

---

## 4. Run a Headless Task

For scripts, CI, or one-off repo tasks:

```sh
pandora run --agent --max-turns 15 "Inspect src/lib.rs and add unit tests for error handling"
```

Pandora inspects the workspace, makes bounded edits, asks for approval before risky changes, and checks verification output before finishing.

You can also run Pandora's 31-module defense and quality scanner on your current git diff anytime:

```sh
pandora panoptikon scan --workspace .
```

---

## 5. Resume a Previous Session

Sessions are saved locally in SQLite with automatic history compaction for long conversations:

```sh
pandora session list
pandora session resume <session-id>
```

---

## Next Steps

- [CLI Usage Guide](CLI_USAGE.md)
- [Configuration Reference](CONFIGURATION.md)
- [PANOPTIKON Defense Suite](PANOPTIKON.md)
- [Tools & Toolsets](TOOLS.md)
- [MCP Integration](MCP_INTEGRATION.md)
- [Cron Scheduling](CRON_SCHEDULING.md)
- [Environment Variables](ENVIRONMENT_VARIABLES.md)
