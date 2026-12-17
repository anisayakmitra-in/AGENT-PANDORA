$ErrorActionPreference = "Stop"

function Fail([string]$Message) {
    throw "pandora installer: $Message"
}

$defaultVersion = "v4.3.11"
$version = if ([string]::IsNullOrWhiteSpace($env:PANDORA_VERSION)) {
    $defaultVersion
} else {
    $env:PANDORA_VERSION
}
if ($version -notmatch '^v[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?$') {
    Fail "PANDORA_VERSION must be a SemVer tag such as v3.0.10"
}

$base = $env:PANDORA_RELEASE_BASE_URL
if ([string]::IsNullOrWhiteSpace($base)) {
    $base = "https://github.com/anisayakmitra-in/AGENT-PANDORA/releases/download"
}
$baseUri = [Uri]$base
if ($baseUri.Scheme -ne "https" -or $baseUri.UserInfo -or $baseUri.Query -or $baseUri.Fragment) {
    Fail "PANDORA_RELEASE_BASE_URL must use HTTPS without credentials or query parameters"
}

$architecture = if ([System.Environment]::Is64BitOperatingSystem) {
    if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64" -or $env:PROCESSOR_ARCHITEW6432 -eq "ARM64") {
        "Arm64"
    } else {
        "X64"
    }
} else {
    "X86"
}
switch ($architecture) {
    "X64" { $artifact = "pandora-x86_64-pc-windows-msvc.exe" }
    default { Fail "unsupported Windows architecture: $architecture" }
}

$installDir = $env:PANDORA_INSTALL_DIR
if ([string]::IsNullOrWhiteSpace($installDir)) {
    $installDir = Join-Path $env:LOCALAPPDATA "Pandora\bin"
}
$temporary = Join-Path ([IO.Path]::GetTempPath()) ("pandora-install-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $temporary | Out-Null

try {
    $base = $base.TrimEnd('/')
    $checksumsPath = Join-Path $temporary "checksums.txt"
    $artifactPath = Join-Path $temporary $artifact
    Invoke-WebRequest -Uri "$base/$version/checksums.txt" -OutFile $checksumsPath
    Invoke-WebRequest -Uri "$base/$version/$artifact" -OutFile $artifactPath

    $checksumLine = Get-Content -LiteralPath $checksumsPath | Where-Object {
        $parts = $_ -split '\s+', 2
        $parts.Count -eq 2 -and (
            $parts[1].TrimStart('*') -eq $artifact -or
            $parts[1].TrimStart('*') -eq "dist/$artifact"
        )
    } | Select-Object -First 1
    if ($null -eq $checksumLine) { Fail "release checksum is missing" }
    $expected = ($checksumLine -split '\s+')[0]
    if ($expected -notmatch '^[0-9A-Fa-f]{64}$') { Fail "release checksum is malformed" }
    $actual = (Get-FileHash -LiteralPath $artifactPath -Algorithm SHA256).Hash
    if ($actual.ToLowerInvariant() -ne $expected.ToLowerInvariant()) {
        Fail "release checksum verification failed"
    }

    # Release integrity is verified by default. The checksum manifest is signed with
    # a keyless Cosign signature at publication, so an install that skips this step
    # only proves the artifact matches a manifest it never authenticated. Skipping
    # requires an explicit PANDORA_REQUIRE_SIGNATURE=0, which is a deliberate
    # acceptance of that risk rather than the default state.
    if ($env:PANDORA_REQUIRE_SIGNATURE -ne "0") {
        $cosignCmd = "cosign"
        if (-not (Get-Command cosign -ErrorAction SilentlyContinue)) {
            $cosignPath = Join-Path $temporary "cosign.exe"
            try {
                Write-Output "Fetching cosign to verify release signature..."
                Invoke-WebRequest -Uri "https://github.com/sigstore/cosign/releases/download/v2.4.1/cosign-windows-amd64.exe" -OutFile $cosignPath
                $cosignCmd = $cosignPath
            } catch {
                Fail "cosign is required to verify this release; install it from https://github.com/sigstore/cosign/releases, or set PANDORA_REQUIRE_SIGNATURE=0 to accept an unverified manifest"
            }
        }
        $identity = if ([string]::IsNullOrWhiteSpace($env:PANDORA_COSIGN_IDENTITY)) {
            "https://github.com/anisayakmitra-in/AGENT-PANDORA/.github/workflows/release.yml@refs/tags/$version"
        } else {
            $env:PANDORA_COSIGN_IDENTITY
        }
        if ([string]::IsNullOrWhiteSpace($identity)) {
            Fail "PANDORA_COSIGN_IDENTITY is required for signature verification"
        }
        $signaturePath = Join-Path $temporary "checksums.txt.sig"
        $certificatePath = Join-Path $temporary "checksums.txt.pem"
        Invoke-WebRequest -Uri "$base/$version/checksums.txt.sig" -OutFile $signaturePath
        Invoke-WebRequest -Uri "$base/$version/checksums.txt.pem" -OutFile $certificatePath
        if ($cosignCmd -eq "cosign") {
            cosign verify-blob $checksumsPath `
                --certificate $certificatePath `
                --signature $signaturePath `
                --certificate-identity $identity `
                --certificate-oidc-issuer $(if ($env:PANDORA_COSIGN_OIDC_ISSUER) { $env:PANDORA_COSIGN_OIDC_ISSUER } else { "https://token.actions.githubusercontent.com" }) | Out-Null
        } else {
            & $cosignCmd verify-blob $checksumsPath `
                --certificate $certificatePath `
                --signature $signaturePath `
                --certificate-identity $identity `
                --certificate-oidc-issuer $(if ($env:PANDORA_COSIGN_OIDC_ISSUER) { $env:PANDORA_COSIGN_OIDC_ISSUER } else { "https://token.actions.githubusercontent.com" }) | Out-Null
        }
        if ($LASTEXITCODE -ne 0) { Fail "release signature verification failed" }
    }

    New-Item -ItemType Directory -Force -Path $installDir | Out-Null
    $target = Join-Path $installDir "pandora.exe"
    if (Test-Path -LiteralPath $target) {
        $item = Get-Item -Force -LiteralPath $target
        if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
            Fail "refusing to replace reparse point: $target"
        }
    }
    $staged = Join-Path $installDir (".pandora." + [Guid]::NewGuid().ToString("N") + ".new")
    Copy-Item -LiteralPath $artifactPath -Destination $staged
    Move-Item -LiteralPath $staged -Destination $target -Force
    Write-Output "Pandora installed at $target"
}
finally {
    Remove-Item -LiteralPath $temporary -Recurse -Force -ErrorAction SilentlyContinue
}
