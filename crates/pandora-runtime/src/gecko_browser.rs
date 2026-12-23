//! Security-hardened Gecko browser profile manager & Tor SOCKS5 inert retrieval client.
//!
//! Designed for retrieving information safely from both clearnet and `.onion` v3 sites without
//! exposing local IP/DNS or executing untrusted JavaScript, WebRTC, plugins, or HTML payloads:
//!
//! - **Fail-Closed Tor SOCKS5 Client (RFC 1928)**: connects strictly to a loopback Tor proxy
//!   (`127.0.0.1:9050` / `9150` by default) and always uses remote hostname resolution
//!   (`ATYP = 0x03`). If Tor is unavailable, it returns [`GeckoBrowserError::TorUnavailable`]
//!   and never falls back to a direct clearnet socket.
//! - **Strict URL & `.onion` v3 Guard**: permits only `http://` and `https://`, rejects private
//!   or loopback IP targets, credentials-in-URL, CRLF injection, deprecated 16-char `.onion` v2
//!   hosts, and strips tracking query parameters (`utm_*`, `fbclid`, `gclid`).
//! - **Inert HTML Sanitizer**: drops `<script>`, `<style>`, `<iframe>`, `<object>`, `<embed>`,
//!   `<svg>`, and `<noscript>` blocks completely, strips remaining markup, decodes basic HTML
//!   entities, caps output bytes, and returns safe validated links only.
//! - **Hardened Gecko Profile Generator**: builds an ephemeral `user.js` for system Gecko
//!   engines (`librewolf`, `tor-browser`, `firefox`, `firefox-esr`) enforcing Tor SOCKS5,
//!   `socks_remote_dns = true`, WebRTC off, telemetry/DoH off, `resistFingerprinting = true`,
//!   and JavaScript disabled by default.
//! - **Ed25519 Signed Fetch Receipts**: produces SHA-256 content receipts optionally signed
//!   with RFC 8032 Ed25519 (`ed25519_dalek`).
//!
//! # Safety Invariant
//! Strictly `#![forbid(unsafe_code)]`.

#![forbid(unsafe_code)]

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use pandora_types::hash_artifact;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Default Tor daemon SOCKS5 loopback port.
pub const DEFAULT_TOR_SOCKS_PORT: u16 = 9050;
/// Default Tor Browser Bundle SOCKS5 loopback port.
pub const DEFAULT_TOR_BROWSER_SOCKS_PORT: u16 = 9150;
/// Maximum response bytes accepted before truncation/rejection.
pub const MAX_GECKO_RESPONSE_BYTES: usize = 512 * 1024;
/// Maximum sanitized plain-text bytes emitted.
pub const MAX_SANITIZED_TEXT_BYTES: usize = 256 * 1024;
/// Maximum links extracted per fetched page.
pub const MAX_EXTRACTED_LINKS: usize = 64;
/// Default socket connect/read/write timeout.
pub const DEFAULT_TIMEOUT_SECS: u64 = 15;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GeckoBrowserError {
    InvalidUrl(String),
    BlockedScheme(String),
    BlockedPrivateTarget(String),
    InvalidOnionAddress(String),
    NonLoopbackProxy(String),
    TorUnavailable(String),
    ProxyRejected(u8),
    IoError(String),
    InvalidHttpResponse(String),
    ResponseTooLarge(usize),
    HttpsRequiresTlsEngine,
    GeckoBinaryNotFound,
    HumanPermissionRequired(String),
    PermissionMismatch(String),
    PermissionExpired(u64),
    InvalidHumanSignature,
}

impl fmt::Display for GeckoBrowserError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUrl(msg) => write!(f, "invalid url: {msg}"),
            Self::BlockedScheme(s) => write!(f, "blocked scheme '{s}'; only http/https allowed"),
            Self::BlockedPrivateTarget(h) => write!(f, "blocked private/local target '{h}'"),
            Self::InvalidOnionAddress(h) => write!(f, "invalid .onion v3 address '{h}'"),
            Self::NonLoopbackProxy(p) => write!(f, "proxy '{p}' must be loopback (127.0.0.1/::1)"),
            Self::TorUnavailable(msg) => write!(f, "tor socks5 proxy unavailable: {msg}"),
            Self::ProxyRejected(code) => write!(f, "socks5 proxy rejected connect (code {code})"),
            Self::IoError(msg) => write!(f, "io error: {msg}"),
            Self::InvalidHttpResponse(msg) => write!(f, "invalid http response: {msg}"),
            Self::ResponseTooLarge(n) => write!(f, "response exceeded max size ({n} bytes)"),
            Self::HttpsRequiresTlsEngine => {
                write!(
                    f,
                    "https over raw socks5 requires a TLS-capable Gecko engine"
                )
            }
            Self::GeckoBinaryNotFound => write!(f, "no Gecko browser binary found on PATH"),
            Self::HumanPermissionRequired(url) => {
                write!(
                    f,
                    "explicit human permission required for dark-web fetch: {url}"
                )
            }
            Self::PermissionMismatch(url) => {
                write!(f, "human permit does not authorize target url: {url}")
            }
            Self::PermissionExpired(exp) => {
                write!(f, "human dark-web permit expired at epoch {exp}")
            }
            Self::InvalidHumanSignature => {
                write!(
                    f,
                    "human dark-web permit Ed25519 signature verification failed"
                )
            }
        }
    }
}

impl std::error::Error for GeckoBrowserError {}

/// Validated, sanitized HTTP(S) target URL for Gecko / Tor retrieval.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ValidatedTargetUrl {
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub path_and_query: String,
    pub is_onion_v3: bool,
    pub canonical_url: String,
}

/// Validates a target URL against scheme, SSRF, CRLF, credential, and `.onion` v3 rules,
/// stripping fragments and common tracking query parameters.
pub fn validate_target_url(raw: &str) -> Result<ValidatedTargetUrl, GeckoBrowserError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Err(GeckoBrowserError::InvalidUrl(
            "url must be 1..=2048 chars".to_string(),
        ));
    }
    if trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(GeckoBrowserError::InvalidUrl(
            "control characters rejected".to_string(),
        ));
    }
    let Some((scheme_raw, rest)) = trimmed.split_once("://") else {
        return Err(GeckoBrowserError::InvalidUrl("missing scheme".to_string()));
    };
    let scheme = scheme_raw.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(GeckoBrowserError::BlockedScheme(scheme));
    }
    let default_port = if scheme == "https" { 443 } else { 80 };

    // Drop fragment (#...)
    let no_frag = rest.split('#').next().unwrap_or(rest);
    let (authority, path_raw) = match no_frag.find('/') {
        Some(idx) => (&no_frag[..idx], &no_frag[idx..]),
        None => (no_frag, "/"),
    };
    if authority.is_empty() || authority.contains('@') {
        return Err(GeckoBrowserError::InvalidUrl(
            "empty authority or embedded credentials rejected".to_string(),
        ));
    }

    let (host_raw, port) = if authority.starts_with('[') {
        let Some(end) = authority.find(']') else {
            return Err(GeckoBrowserError::InvalidUrl("unclosed IPv6".to_string()));
        };
        let host = &authority[1..end];
        let port = if authority.len() > end + 1 {
            let p_str = authority[end + 1..]
                .strip_prefix(':')
                .ok_or_else(|| GeckoBrowserError::InvalidUrl("bad IPv6 port".to_string()))?;
            p_str
                .parse::<u16>()
                .map_err(|_| GeckoBrowserError::InvalidUrl("invalid port".to_string()))?
        } else {
            default_port
        };
        (host, port)
    } else if let Some((h, p_str)) = authority.rsplit_once(':') {
        let port = p_str
            .parse::<u16>()
            .map_err(|_| GeckoBrowserError::InvalidUrl("invalid port".to_string()))?;
        (h, port)
    } else {
        (authority, default_port)
    };

    let host = host_raw.to_ascii_lowercase();
    if host.is_empty() || host.len() > 253 {
        return Err(GeckoBrowserError::InvalidUrl("invalid host".to_string()));
    }
    if host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") {
        return Err(GeckoBrowserError::BlockedPrivateTarget(host));
    }
    if let Ok(ip) = host.parse::<IpAddr>()
        && is_private_or_special_ip(ip)
    {
        return Err(GeckoBrowserError::BlockedPrivateTarget(host));
    }

    let is_onion_v3 = if host.ends_with(".onion") {
        if !is_valid_onion_v3_host(&host) {
            return Err(GeckoBrowserError::InvalidOnionAddress(host));
        }
        true
    } else {
        false
    };

    let path_and_query = strip_tracking_params(path_raw);
    let canonical_url = if port == default_port {
        format!("{scheme}://{host}{path_and_query}")
    } else {
        format!("{scheme}://{host}:{port}{path_and_query}")
    };

    Ok(ValidatedTargetUrl {
        scheme,
        host,
        port,
        path_and_query,
        is_onion_v3,
        canonical_url,
    })
}

fn is_valid_onion_v3_host(host: &str) -> bool {
    let Some(stem) = host.strip_suffix(".onion") else {
        return false;
    };
    let label = stem.rsplit('.').next().unwrap_or(stem);
    label.len() == 56
        && label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
}

fn is_private_or_special_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_unspecified()
                || v4.is_multicast()
                || (v4.octets()[0] == 100 && (64..=127).contains(&v4.octets()[1]))
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

fn strip_tracking_params(path_and_query: &str) -> String {
    let Some((path, query)) = path_and_query.split_once('?') else {
        return path_and_query.to_string();
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or("").to_ascii_lowercase();
            !key.is_empty()
                && !key.starts_with("utm_")
                && key != "fbclid"
                && key != "gclid"
                && key != "mc_cid"
                && key != "mc_eid"
        })
        .collect();
    if kept.is_empty() {
        path.to_string()
    } else {
        format!("{path}?{}", kept.join("&"))
    }
}

/// Hardened profile configuration for system Gecko engines (`librewolf`, `tor-browser`, `firefox`).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct GeckoHardenedProfile {
    pub socks_proxy_host: String,
    pub socks_proxy_port: u16,
    pub javascript_enabled: bool,
    pub resist_fingerprinting: bool,
    pub https_only: bool,
    pub remote_dns: bool,
}

impl Default for GeckoHardenedProfile {
    fn default() -> Self {
        Self {
            socks_proxy_host: "127.0.0.1".to_string(),
            socks_proxy_port: DEFAULT_TOR_SOCKS_PORT,
            javascript_enabled: false,
            resist_fingerprinting: true,
            https_only: true,
            remote_dns: true,
        }
    }
}

impl GeckoHardenedProfile {
    /// Generates a strict Firefox/LibreWolf/Gecko `user.js` preventing DNS/WebRTC leaks,
    /// telemetry, fingerprinting, third-party tracking, and optionally disabling JavaScript.
    pub fn render_user_js(&self) -> String {
        format!(
            "// Generated by Pandora hardened Gecko profile manager\n\
             user_pref(\"network.proxy.type\", 1);\n\
             user_pref(\"network.proxy.socks\", \"{}\");\n\
             user_pref(\"network.proxy.socks_port\", {});\n\
             user_pref(\"network.proxy.socks_version\", 5);\n\
             user_pref(\"network.proxy.socks_remote_dns\", {});\n\
             user_pref(\"network.dns.disablePrefetch\", true);\n\
             user_pref(\"network.prefetch-next\", false);\n\
             user_pref(\"network.trr.mode\", 5);\n\
             user_pref(\"media.peerconnection.enabled\", false);\n\
             user_pref(\"javascript.enabled\", {});\n\
             user_pref(\"privacy.resistFingerprinting\", {});\n\
             user_pref(\"privacy.resistFingerprinting.letterboxing\", true);\n\
             user_pref(\"dom.security.https_only_mode\", {});\n\
             user_pref(\"privacy.firstparty.isolate\", true);\n\
             user_pref(\"network.cookie.cookieBehavior\", 1);\n\
             user_pref(\"network.http.referer.XOriginPolicy\", 2);\n\
             user_pref(\"toolkit.telemetry.enabled\", false);\n\
             user_pref(\"datareporting.healthreport.uploadEnabled\", false);\n\
             user_pref(\"browser.safebrowsing.enabled\", false);\n\
             user_pref(\"extensions.pocket.enabled\", false);\n",
            self.socks_proxy_host,
            self.socks_proxy_port,
            self.remote_dns,
            self.javascript_enabled,
            self.resist_fingerprinting,
            self.https_only,
        )
    }

    /// Writes `user.js` into an ephemeral profile directory (creating it if needed).
    pub fn write_to_dir(&self, dir: &Path) -> Result<PathBuf, GeckoBrowserError> {
        std::fs::create_dir_all(dir).map_err(|e| GeckoBrowserError::IoError(e.to_string()))?;
        let user_js = dir.join("user.js");
        std::fs::write(&user_js, self.render_user_js())
            .map_err(|e| GeckoBrowserError::IoError(e.to_string()))?;
        Ok(user_js)
    }
}

/// Detects an installed Gecko-based browser binary on `PATH`.
pub fn detect_gecko_binary() -> Option<PathBuf> {
    let candidates = ["librewolf", "tor-browser", "firefox", "firefox-esr"];
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in candidates {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Sanitized, inert retrieval output from a Tor-routed fetch.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SanitizedPage {
    pub title: Option<String>,
    pub text: String,
    pub safe_links: Vec<String>,
}

/// Cryptographic receipt binding a fetched page to its Tor route and content digest.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct GeckoFetchReceipt {
    pub canonical_url: String,
    pub route: String,
    pub is_onion_v3: bool,
    pub status_code: u16,
    pub raw_bytes: usize,
    pub content_sha256: String,
    pub sanitized_text: String,
    pub safe_links: Vec<String>,
    pub ed25519_public_key_hex: Option<String>,
    pub ed25519_signature_hex: Option<String>,
}

impl GeckoFetchReceipt {
    fn canonical_signing_message(&self) -> String {
        format!(
            "pandora-gecko-fetch-v1\0{}\0{}\0{}\0{}\0{}\0{}",
            self.canonical_url,
            self.route,
            self.is_onion_v3,
            self.status_code,
            self.raw_bytes,
            self.content_sha256
        )
    }

    pub fn sign_ed25519(&mut self, signing_key: &SigningKey) {
        let sig = signing_key.sign(self.canonical_signing_message().as_bytes());
        self.ed25519_public_key_hex = Some(hex_encode(&signing_key.verifying_key().to_bytes()));
        self.ed25519_signature_hex = Some(hex_encode(&sig.to_bytes()));
    }

    pub fn verify_ed25519(&self, verifying_key: &VerifyingKey) -> bool {
        let (Some(pk_hex), Some(sig_hex)) = (
            self.ed25519_public_key_hex.as_deref(),
            self.ed25519_signature_hex.as_deref(),
        ) else {
            return false;
        };
        let (Ok(pk_bytes), Ok(sig_bytes)) = (
            hex_decode_exact::<32>(pk_hex),
            hex_decode_exact::<64>(sig_hex),
        ) else {
            return false;
        };
        if pk_bytes != verifying_key.to_bytes() {
            return false;
        }
        verifying_key
            .verify(
                self.canonical_signing_message().as_bytes(),
                &Signature::from_bytes(&sig_bytes),
            )
            .is_ok()
    }
}

/// Fail-closed pure-Rust RFC 1928 Tor SOCKS5 retrieval client (`ATYP = 0x03` remote DNS).
#[derive(Clone, Debug)]
pub struct TorSocks5Client {
    proxy_addr: SocketAddr,
    timeout: Duration,
}

impl TorSocks5Client {
    pub fn new(proxy_addr: SocketAddr, timeout: Duration) -> Result<Self, GeckoBrowserError> {
        if !proxy_addr.ip().is_loopback() {
            return Err(GeckoBrowserError::NonLoopbackProxy(proxy_addr.to_string()));
        }
        Ok(Self {
            proxy_addr,
            timeout,
        })
    }

    pub fn default_tor() -> Self {
        Self {
            proxy_addr: SocketAddr::from(([127, 0, 0, 1], DEFAULT_TOR_SOCKS_PORT)),
            timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECS),
        }
    }

    pub fn proxy_addr(&self) -> SocketAddr {
        self.proxy_addr
    }

    /// Probes whether the local Tor SOCKS5 daemon is accepting TCP connections.
    pub fn is_tor_reachable(&self) -> bool {
        TcpStream::connect_timeout(&self.proxy_addr, Duration::from_millis(250)).is_ok()
    }
}

/// Explicit human-in-the-loop permission token authorizing ONE dark-web (`.onion` v3) fetch.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HumanDarkWebPermit {
    pub canonical_url: String,
    pub approver_id: String,
    pub reason: String,
    pub issued_at_epoch: u64,
    pub expires_at_epoch: u64,
    pub ed25519_public_key_hex: Option<String>,
    pub ed25519_signature_hex: Option<String>,
}

impl HumanDarkWebPermit {
    pub fn new(
        raw_url: &str,
        approver_id: impl Into<String>,
        reason: impl Into<String>,
        issued_at_epoch: u64,
        expires_at_epoch: u64,
    ) -> Result<Self, GeckoBrowserError> {
        let target = validate_target_url(raw_url)?;
        let approver_id = approver_id.into();
        let reason = reason.into();
        if approver_id.trim().is_empty() || reason.trim().is_empty() {
            return Err(GeckoBrowserError::InvalidUrl(
                "approver_id and reason must be non-empty".to_string(),
            ));
        }
        if expires_at_epoch <= issued_at_epoch {
            return Err(GeckoBrowserError::PermissionExpired(expires_at_epoch));
        }
        Ok(Self {
            canonical_url: target.canonical_url,
            approver_id,
            reason,
            issued_at_epoch,
            expires_at_epoch,
            ed25519_public_key_hex: None,
            ed25519_signature_hex: None,
        })
    }

    fn canonical_signing_message(&self) -> String {
        format!(
            "pandora-human-darkweb-permit-v1\0{}\0{}\0{}\0{}\0{}",
            self.canonical_url,
            self.approver_id,
            self.reason,
            self.issued_at_epoch,
            self.expires_at_epoch
        )
    }

    pub fn sign_ed25519(&mut self, signing_key: &SigningKey) {
        let sig = signing_key.sign(self.canonical_signing_message().as_bytes());
        self.ed25519_public_key_hex = Some(hex_encode(&signing_key.verifying_key().to_bytes()));
        self.ed25519_signature_hex = Some(hex_encode(&sig.to_bytes()));
    }

    pub fn verify_ed25519(&self, verifying_key: &VerifyingKey) -> bool {
        let (Some(pk_hex), Some(sig_hex)) = (
            self.ed25519_public_key_hex.as_deref(),
            self.ed25519_signature_hex.as_deref(),
        ) else {
            return false;
        };
        let (Ok(pk_bytes), Ok(sig_bytes)) = (
            hex_decode_exact::<32>(pk_hex),
            hex_decode_exact::<64>(sig_hex),
        ) else {
            return false;
        };
        if pk_bytes != verifying_key.to_bytes() {
            return false;
        }
        verifying_key
            .verify(
                self.canonical_signing_message().as_bytes(),
                &Signature::from_bytes(&sig_bytes),
            )
            .is_ok()
    }

    pub fn validate_for(
        &self,
        target: &ValidatedTargetUrl,
        now_epoch: u64,
        required_approver_pk: Option<&VerifyingKey>,
    ) -> Result<(), GeckoBrowserError> {
        if self.approver_id.trim().is_empty() || self.reason.trim().is_empty() {
            return Err(GeckoBrowserError::HumanPermissionRequired(
                target.canonical_url.clone(),
            ));
        }
        if self.canonical_url != target.canonical_url {
            return Err(GeckoBrowserError::PermissionMismatch(
                target.canonical_url.clone(),
            ));
        }
        if now_epoch >= self.expires_at_epoch {
            return Err(GeckoBrowserError::PermissionExpired(self.expires_at_epoch));
        }
        if let Some(pk) = required_approver_pk
            && !self.verify_ed25519(pk)
        {
            return Err(GeckoBrowserError::InvalidHumanSignature);
        }
        Ok(())
    }
}

/// Fail-closed pure-Rust RFC 1928 Tor SOCKS5 retrieval client (`ATYP = 0x03` remote DNS).
impl TorSocks5Client {
    pub fn fetch_sanitized_http(
        &self,
        raw_url: &str,
    ) -> Result<GeckoFetchReceipt, GeckoBrowserError> {
        self.fetch_sanitized_http_with_permit(raw_url, None, 0, None)
    }

    /// Fetches an HTTP URL strictly through the loopback Tor SOCKS5 proxy using remote DNS
    /// (`ATYP = 0x03`), returning sanitized inert text and a SHA-256 receipt.
    ///
    /// **Human-in-the-loop invariant:** `.onion` v3 (dark-web) targets fail closed with
    /// [`GeckoBrowserError::HumanPermissionRequired`] unless a valid, non-expired
    /// [`HumanDarkWebPermit`] authorizing the exact canonical URL is provided.
    ///
    /// Never falls back to a direct clearnet connection if Tor is unreachable.
    pub fn fetch_sanitized_http_with_permit(
        &self,
        raw_url: &str,
        permit: Option<&HumanDarkWebPermit>,
        now_epoch: u64,
        required_approver_pk: Option<&VerifyingKey>,
    ) -> Result<GeckoFetchReceipt, GeckoBrowserError> {
        let target = validate_target_url(raw_url)?;
        if target.is_onion_v3 {
            let human_permit = permit.ok_or_else(|| {
                GeckoBrowserError::HumanPermissionRequired(target.canonical_url.clone())
            })?;
            human_permit.validate_for(&target, now_epoch, required_approver_pk)?;
        }
        if target.scheme == "https" {
            return Err(GeckoBrowserError::HttpsRequiresTlsEngine);
        }
        if target.host.len() > 255 {
            return Err(GeckoBrowserError::InvalidUrl(
                "hostname exceeds SOCKS5 domain length limit".to_string(),
            ));
        }

        let mut stream = TcpStream::connect_timeout(&self.proxy_addr, self.timeout)
            .map_err(|e| GeckoBrowserError::TorUnavailable(e.to_string()))?;
        let _ = stream.set_read_timeout(Some(self.timeout));
        let _ = stream.set_write_timeout(Some(self.timeout));

        // RFC 1928 greeting: VER=5, NMETHODS=1, METHOD=0x00 (no auth)
        stream
            .write_all(&[0x05, 0x01, 0x00])
            .map_err(|e| GeckoBrowserError::IoError(e.to_string()))?;
        let mut greeting_reply = [0u8; 2];
        stream
            .read_exact(&mut greeting_reply)
            .map_err(|e| GeckoBrowserError::IoError(e.to_string()))?;
        if greeting_reply != [0x05, 0x00] {
            return Err(GeckoBrowserError::ProxyRejected(greeting_reply[1]));
        }

        // RFC 1928 CONNECT with ATYP=0x03 (remote DNS resolution through Tor)
        let host_bytes = target.host.as_bytes();
        let mut req = Vec::with_capacity(7 + host_bytes.len());
        req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, host_bytes.len() as u8]);
        req.extend_from_slice(host_bytes);
        req.extend_from_slice(&target.port.to_be_bytes());
        stream
            .write_all(&req)
            .map_err(|e| GeckoBrowserError::IoError(e.to_string()))?;

        let mut reply_hdr = [0u8; 4];
        stream
            .read_exact(&mut reply_hdr)
            .map_err(|e| GeckoBrowserError::IoError(e.to_string()))?;
        if reply_hdr[0] != 0x05 || reply_hdr[1] != 0x00 {
            return Err(GeckoBrowserError::ProxyRejected(reply_hdr[1]));
        }
        // Drain bound address + port
        match reply_hdr[3] {
            0x01 => {
                let mut skip = [0u8; 6];
                stream
                    .read_exact(&mut skip)
                    .map_err(|e| GeckoBrowserError::IoError(e.to_string()))?;
            }
            0x04 => {
                let mut skip = [0u8; 18];
                stream
                    .read_exact(&mut skip)
                    .map_err(|e| GeckoBrowserError::IoError(e.to_string()))?;
            }
            0x03 => {
                let mut len_buf = [0u8; 1];
                stream
                    .read_exact(&mut len_buf)
                    .map_err(|e| GeckoBrowserError::IoError(e.to_string()))?;
                let mut skip = vec![0u8; len_buf[0] as usize + 2];
                stream
                    .read_exact(&mut skip)
                    .map_err(|e| GeckoBrowserError::IoError(e.to_string()))?;
            }
            other => return Err(GeckoBrowserError::ProxyRejected(other)),
        }

        // Send minimal privacy-hardened HTTP/1.1 GET (no Referer, no Cookies, no User-Agent leak)
        let http_req = format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nAccept: text/html,text/plain;q=0.9\r\nDNT: 1\r\n\r\n",
            target.path_and_query, target.host
        );
        stream
            .write_all(http_req.as_bytes())
            .map_err(|e| GeckoBrowserError::IoError(e.to_string()))?;

        let mut raw = Vec::new();
        stream
            .take((MAX_GECKO_RESPONSE_BYTES + 1) as u64)
            .read_to_end(&mut raw)
            .map_err(|e| GeckoBrowserError::IoError(e.to_string()))?;
        if raw.len() > MAX_GECKO_RESPONSE_BYTES {
            return Err(GeckoBrowserError::ResponseTooLarge(raw.len()));
        }

        let (status_code, body) = split_http_response(&raw)?;
        let content_sha256 = format!("sha256:{}", hash_artifact(body.as_bytes()));
        let sanitized = sanitize_html_to_text(&body);

        Ok(GeckoFetchReceipt {
            canonical_url: target.canonical_url,
            route: format!("tor_socks5://{}", self.proxy_addr),
            is_onion_v3: target.is_onion_v3,
            status_code,
            raw_bytes: body.len(),
            content_sha256,
            sanitized_text: sanitized.text,
            safe_links: sanitized.safe_links,
            ed25519_public_key_hex: None,
            ed25519_signature_hex: None,
        })
    }
}

fn split_http_response(raw: &[u8]) -> Result<(u16, String), GeckoBrowserError> {
    let text = String::from_utf8_lossy(raw);
    let Some((headers, body)) = text.split_once("\r\n\r\n") else {
        return Err(GeckoBrowserError::InvalidHttpResponse(
            "missing header terminator".to_string(),
        ));
    };
    let status_line = headers.lines().next().unwrap_or("");
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| GeckoBrowserError::InvalidHttpResponse(status_line.to_string()))?;
    Ok((status_code, body.to_string()))
}

/// Strips dangerous/active HTML blocks and tags, returning inert plain text and validated links.
pub fn sanitize_html_to_text(html: &str) -> SanitizedPage {
    let safe_links = extract_safe_links(html);
    let title = extract_title(html);

    let mut stripped = html.to_string();
    for tag in [
        "script", "style", "iframe", "object", "embed", "svg", "noscript",
    ] {
        stripped = remove_tag_blocks(&stripped, tag);
    }

    let mut out = String::with_capacity(stripped.len().min(MAX_SANITIZED_TEXT_BYTES));
    let mut in_tag = false;
    for ch in stripped.chars() {
        match ch {
            '<' => {
                in_tag = true;
                if !out.ends_with(' ') && !out.is_empty() {
                    out.push(' ');
                }
            }
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
        if out.len() >= MAX_SANITIZED_TEXT_BYTES {
            break;
        }
    }

    let decoded = out
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ");
    let collapsed = decoded.split_whitespace().collect::<Vec<_>>().join(" ");

    SanitizedPage {
        title,
        text: collapsed,
        safe_links,
    }
}

fn remove_tag_blocks(input: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let lower = input.to_ascii_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;

    while let Some(rel_start) = lower[cursor..].find(&open) {
        let start = cursor + rel_start;
        out.push_str(&input[cursor..start]);
        let after_open = start + open.len();
        if let Some(rel_end) = lower[after_open..].find(&close) {
            cursor = after_open + rel_end + close.len();
        } else {
            cursor = input.len();
            break;
        }
    }
    out.push_str(&input[cursor..]);
    out
}

fn extract_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title>")? + 7;
    let end = lower[start..].find("</title>")? + start;
    let raw = html[start..end].trim();
    if raw.is_empty() {
        None
    } else {
        Some(raw.to_string())
    }
}

fn extract_safe_links(html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let mut links = Vec::new();
    let mut cursor = 0;
    while let Some(rel) = lower[cursor..].find("href=\"") {
        let start = cursor + rel + 6;
        let Some(end_rel) = html[start..].find('"') else {
            break;
        };
        let end = start + end_rel;
        let candidate = &html[start..end];
        if let Ok(validated) = validate_target_url(candidate)
            && !links.contains(&validated.canonical_url)
        {
            links.push(validated.canonical_url);
            if links.len() >= MAX_EXTRACTED_LINKS {
                break;
            }
        }
        cursor = end + 1;
    }
    links
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn hex_decode_exact<const N: usize>(s: &str) -> Result<[u8; N], ()> {
    if s.len() != N * 2 {
        return Err(());
    }
    let mut out = [0u8; N];
    let bytes = s.as_bytes();
    for i in 0..N {
        let hi = (bytes[i * 2] as char).to_digit(16).ok_or(())? as u8;
        let lo = (bytes[i * 2 + 1] as char).to_digit(16).ok_or(())? as u8;
        out[i] = (hi << 4) | lo;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    const SAMPLE_ONION_V3: &str = "duckduckgogg42xjoc72x3sjasowoarfbgcmvfimaftt6twagswzczad.onion";

    #[test]
    fn validates_onion_v3_and_blocks_unsafe_targets() {
        let ok = validate_target_url(&format!(
            "http://{SAMPLE_ONION_V3}/?q=rust&utm_source=x#top"
        ))
        .expect("valid onion v3");
        assert!(ok.is_onion_v3);
        assert_eq!(ok.path_and_query, "/?q=rust");

        assert!(matches!(
            validate_target_url("file:///etc/passwd"),
            Err(GeckoBrowserError::BlockedScheme(_))
        ));
        assert!(matches!(
            validate_target_url("javascript:alert(1)"),
            Err(GeckoBrowserError::InvalidUrl(_))
        ));
        assert!(matches!(
            validate_target_url("http://127.0.0.1:8080/secret"),
            Err(GeckoBrowserError::BlockedPrivateTarget(_))
        ));
        assert!(matches!(
            validate_target_url("http://192.168.1.1/admin"),
            Err(GeckoBrowserError::BlockedPrivateTarget(_))
        ));
        assert!(matches!(
            validate_target_url("http://facebookcorewwwi.onion/"),
            Err(GeckoBrowserError::InvalidOnionAddress(_))
        ));
    }

    #[test]
    fn hardened_gecko_profile_disables_leaks_and_javascript() {
        let profile = GeckoHardenedProfile::default();
        let js = profile.render_user_js();
        assert!(js.contains("network.proxy.socks_remote_dns\", true"));
        assert!(js.contains("media.peerconnection.enabled\", false"));
        assert!(js.contains("javascript.enabled\", false"));
        assert!(js.contains("privacy.resistFingerprinting\", true"));
        assert!(js.contains("dom.security.https_only_mode\", true"));
    }

    #[test]
    fn sanitizer_strips_scripts_iframes_and_unsafe_links() {
        let html = format!(
            "<html><head><title>Safe Page</title><script>evil()</script><style>body{{}}</style></head>\
             <body><h1>Hello</h1><iframe src=\"http://evil.example\"></iframe>\
             <a href=\"javascript:alert(1)\">bad</a>\
             <a href=\"http://{SAMPLE_ONION_V3}/search?utm_medium=ad&q=test\">good</a>\
             <p>World &amp; Pandora</p></body></html>"
        );
        let page = sanitize_html_to_text(&html);
        assert_eq!(page.title.as_deref(), Some("Safe Page"));
        assert!(!page.text.contains("evil()"));
        assert!(page.text.contains("Hello"));
        assert!(page.text.contains("World & Pandora"));
        assert_eq!(page.safe_links.len(), 1);
        assert_eq!(
            page.safe_links[0],
            format!("http://{SAMPLE_ONION_V3}/search?q=test")
        );
    }

    #[test]
    fn socks5_client_rejects_non_loopback_proxy_and_fails_closed_when_offline() {
        let remote: SocketAddr = "8.8.8.8:9050".parse().unwrap();
        assert!(matches!(
            TorSocks5Client::new(remote, Duration::from_secs(1)),
            Err(GeckoBrowserError::NonLoopbackProxy(_))
        ));

        // Bind & immediately drop to get an unused loopback port
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);

        let client = TorSocks5Client::new(addr, Duration::from_millis(250)).unwrap();
        assert!(matches!(
            client.fetch_sanitized_http("http://example.com/"),
            Err(GeckoBrowserError::TorUnavailable(_))
        ));
        assert!(matches!(
            client.fetch_sanitized_http(&format!("http://{SAMPLE_ONION_V3}/")),
            Err(GeckoBrowserError::HumanPermissionRequired(_))
        ));
    }

    #[test]
    fn socks5_client_enforces_human_permit_and_performs_remote_dns_onion_fetch() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let target_url = format!("http://{SAMPLE_ONION_V3}/");
        let client = TorSocks5Client::new(addr, Duration::from_secs(2)).unwrap();
        let approver_sk = SigningKey::from_bytes(&[19u8; 32]);
        let approver_pk = approver_sk.verifying_key();
        let wrong_pk = SigningKey::from_bytes(&[29u8; 32]).verifying_key();

        // 1. Missing human permit must fail closed before connecting
        assert!(matches!(
            client.fetch_sanitized_http_with_permit(&target_url, None, 100, Some(&approver_pk)),
            Err(GeckoBrowserError::HumanPermissionRequired(_))
        ));

        // 2. Expired human permit must fail closed
        let mut permit =
            HumanDarkWebPermit::new(&target_url, "human-operator", "research", 100, 200).unwrap();
        permit.sign_ed25519(&approver_sk);
        assert!(matches!(
            client.fetch_sanitized_http_with_permit(
                &target_url,
                Some(&permit),
                200,
                Some(&approver_pk)
            ),
            Err(GeckoBrowserError::PermissionExpired(200))
        ));

        // 3. Mismatched URL permit must fail closed
        assert!(matches!(
            client.fetch_sanitized_http_with_permit(
                &format!("http://{SAMPLE_ONION_V3}/other"),
                Some(&permit),
                150,
                Some(&approver_pk)
            ),
            Err(GeckoBrowserError::PermissionMismatch(_))
        ));

        // 4. Wrong approver key must fail closed
        assert!(matches!(
            client.fetch_sanitized_http_with_permit(
                &target_url,
                Some(&permit),
                150,
                Some(&wrong_pk)
            ),
            Err(GeckoBrowserError::InvalidHumanSignature)
        ));

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut greeting = [0u8; 3];
            stream.read_exact(&mut greeting).unwrap();
            assert_eq!(greeting, [0x05, 0x01, 0x00]);
            stream.write_all(&[0x05, 0x00]).unwrap();

            let mut hdr = [0u8; 5];
            stream.read_exact(&mut hdr).unwrap();
            assert_eq!(hdr[0], 0x05);
            assert_eq!(hdr[1], 0x01);
            assert_eq!(hdr[3], 0x03); // MUST use remote DNS ATYP=0x03
            let host_len = hdr[4] as usize;
            let mut host_and_port = vec![0u8; host_len + 2];
            stream.read_exact(&mut host_and_port).unwrap();
            let host = std::str::from_utf8(&host_and_port[..host_len]).unwrap();
            assert_eq!(host, SAMPLE_ONION_V3);

            stream
                .write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0])
                .unwrap();

            let mut http_req = [0u8; 512];
            let _ = stream.read(&mut http_req).unwrap();
            let body =
                "<html><title>Onion</title><script>pwn()</script><body>Verified Data</body></html>";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).unwrap();
        });

        let mut receipt = client
            .fetch_sanitized_http_with_permit(&target_url, Some(&permit), 150, Some(&approver_pk))
            .expect("authorized mock socks5 fetch ok");
        server.join().unwrap();

        assert!(receipt.is_onion_v3);
        assert_eq!(receipt.status_code, 200);
        assert!(receipt.sanitized_text.contains("Verified Data"));
        assert!(!receipt.sanitized_text.contains("pwn()"));
        assert!(receipt.content_sha256.starts_with("sha256:"));

        let sk = SigningKey::from_bytes(&[7u8; 32]);
        let pk = sk.verifying_key();
        let wrong_receipt_pk = SigningKey::from_bytes(&[8u8; 32]).verifying_key();
        receipt.sign_ed25519(&sk);
        assert!(receipt.verify_ed25519(&pk));
        assert!(!receipt.verify_ed25519(&wrong_receipt_pk));
    }
}
