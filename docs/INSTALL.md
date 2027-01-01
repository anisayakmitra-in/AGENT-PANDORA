# Install Pandora

This guide covers the published CLI installer and a CLI source build.
The current release line is a prerelease, so check the
[release page](https://github.com/anisayakmitra-in/AGENT-PANDORA/releases)
before installing an artifact.

## Published CLI binary

Use a tagged installer on a clean machine. The installer downloads the
platform binary and verifies it against the release checksum manifest.

Unix:

```sh
curl -fsSL https://raw.githubusercontent.com/anisayakmitra-in/AGENT-PANDORA/main/install.sh | sh
pandora --version
```
*(Also available at `.../main/scripts/install.sh`)*

Windows PowerShell:

```powershell
irm https://raw.githubusercontent.com/anisayakmitra-in/AGENT-PANDORA/main/install.ps1 | iex
& "$env:LOCALAPPDATA\Pandora\bin\pandora.exe" --version
```
*(Also available at `.../main/scripts/install.ps1`)*

Pin a published tag with `PANDORA_VERSION`, for example
`v4.4.5`. Do not use a tag until its release page contains the binary
for your platform and its checksum manifest.

## CLI source build

Install Rust `1.97.1`, a platform C toolchain (MSVC Build Tools on Windows or
the equivalent compiler used by your Rust target), clone the repository, and
run:

```sh
cargo build --release -p pandora-cli --locked
cargo run --release -p pandora-cli -- --version
```

To install the CLI from the checkout without npm:

```sh
cargo install --path crates/pandora-cli --locked
pandora --version
```

A source build is locally compiled code, not an OS-trust attestation. Gatekeeper,
SmartScreen, antivirus, and enterprise policy may still apply.

## First Interactive Run

Typing `pandora` in an interactive terminal auto-initializes your local workspace configuration and opens the 4-view **Pandora TUI** workbench immediately. You can configure a provider preset inside the TUI with `/setup <ollama|openrouter|deepseek|openai|anthropic|groq>` (or `Ctrl+P`), or via the CLI:

```text
pandora
pandora setup --preset ollama
pandora doctor --json
```

Provider endpoints and credential variable names may be stored; credential
values should remain in the encrypted local vault, environment, or an external
secret manager.

## npm and Bun

The repository contains a TypeScript launcher package that resolves a verified
native CLI binary. Use it only after the package has been published for the
tagged release. It does not replace the Rust runtime or create a second
permission boundary.

For a local Rust build, point the launcher at the binary explicitly instead of
using the release download matrix:

```sh
PANDORA_BIN="$PWD/target/release/pandora" pandora --json doctor
```

PowerShell:

```powershell
$env:PANDORA_BIN = "$PWD\target\release\pandora.exe"
pandora --json doctor
```

`PANDORA_BIN` is an explicit local trust choice. The launcher does not download,
checksum, or replace that binary; use the verified release path when the binary
is not locally built and trusted.

## Support status

The `4.4.5` installers support the native CLI and TUI on Windows, macOS, and
Linux (including Linux `arm64`/`aarch64`), verifying SHA-256 checksums and
Cosign release signatures by default. No package is
OS-signed on any channel; see
[platform support](PLATFORMS.md) for the integrity guarantees that replace
code signing and for the supported install channels.
