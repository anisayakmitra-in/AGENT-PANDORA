use crate::capability::Capability;
use crate::harness::{HarnessKind, HarnessManifest, MetaComposition};
use crate::ids::{IdError, PackageId};
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;

const MAX_PACKAGE_TEXT_BYTES: usize = 4096;
pub const MAX_DOMAIN_ROUTE_HINTS: usize = 32;
pub const MAX_DOMAIN_ROUTE_HINT_BYTES: usize = 64;
pub const MAX_GENE_CAPABILITIES: usize = 8;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageKind {
    Gene,
    DomainHarness,
    MetaHarness,
    SourceHarness,
    Package,
    Provider,
    Skill,
}

impl PackageKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Gene => "gene",
            Self::DomainHarness => "domain_harness",
            Self::MetaHarness => "meta_harness",
            Self::SourceHarness => "source_harness",
            Self::Package => "package",
            Self::Provider => "provider",
            Self::Skill => "skill",
        }
    }

    pub fn parse(value: &str) -> Result<Self, PackageManifestError> {
        match value {
            "gene" => Ok(Self::Gene),
            "domain_harness" => Ok(Self::DomainHarness),
            "meta_harness" => Ok(Self::MetaHarness),
            "source_harness" => Ok(Self::SourceHarness),
            "package" => Ok(Self::Package),
            "provider" => Ok(Self::Provider),
            "skill" => Ok(Self::Skill),
            _ => Err(PackageManifestError::InvalidKind),
        }
    }
}

impl From<HarnessKind> for PackageKind {
    fn from(kind: HarnessKind) -> Self {
        match kind {
            HarnessKind::Source => Self::SourceHarness,
            HarnessKind::Meta => Self::MetaHarness,
            HarnessKind::Domain => Self::DomainHarness,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PackageManifestError {
    InvalidId(IdError),
    EmptyField(&'static str),
    FieldTooLong(&'static str),
    InvalidVersion,
    InvalidRuntimeCompatibility,
    InvalidPackageId,
    InvalidHash,
    InvalidKind,
    ControlCharacter(&'static str),
    MissingMetaComposition,
    UnexpectedMetaComposition,
    InvalidMetaComposition,
    InvalidDomainRouting,
    UnexpectedDomainRouting,
    InvalidGeneContract,
    UnexpectedGeneContract,
    DuplicateDependency(String),
}

impl fmt::Display for PackageManifestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidId(error) => error.fmt(formatter),
            Self::EmptyField(field) => write!(formatter, "{field} cannot be empty"),
            Self::FieldTooLong(field) => write!(formatter, "{field} is too long"),
            Self::InvalidVersion => formatter.write_str("version must be valid SemVer"),
            Self::InvalidRuntimeCompatibility => formatter.write_str(
                "runtime compatibility must be a non-wildcard Pandora SemVer requirement",
            ),
            Self::InvalidPackageId => {
                formatter.write_str("package id contains an invalid path component")
            }
            Self::InvalidHash => formatter.write_str("package content hash is not a sha256 digest"),
            Self::InvalidKind => formatter.write_str("package kind is not recognized"),
            Self::ControlCharacter(field) => {
                write!(formatter, "{field} contains a control character")
            }
            Self::MissingMetaComposition => {
                formatter.write_str("Meta Harness packages require a composition")
            }
            Self::UnexpectedMetaComposition => {
                formatter.write_str("only Meta Harness packages may declare a composition")
            }
            Self::InvalidMetaComposition => {
                formatter.write_str("Meta Harness composition is invalid")
            }
            Self::InvalidDomainRouting => formatter.write_str(
                "Domain Harness routing must contain 1-32 unique canonical hints of 3-64 bytes",
            ),
            Self::UnexpectedDomainRouting => {
                formatter.write_str("only Domain Harness packages may declare routing hints")
            }
            Self::InvalidGeneContract => formatter.write_str(
                "Gene contract execution, capabilities, and approval requirement are inconsistent",
            ),
            Self::UnexpectedGeneContract => {
                formatter.write_str("only Gene packages may declare a Gene contract")
            }
            Self::DuplicateDependency(id) => {
                write!(
                    formatter,
                    "package dependency '{id}' is declared more than once"
                )
            }
        }
    }
}

impl std::error::Error for PackageManifestError {}

impl From<IdError> for PackageManifestError {
    fn from(error: IdError) -> Self {
        Self::InvalidId(error)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PackageDependency {
    id: PackageId,
    version: String,
    optional: bool,
}

impl PackageDependency {
    pub fn new(
        id: impl Into<String>,
        version: impl Into<String>,
        optional: bool,
    ) -> Result<Self, PackageManifestError> {
        Ok(Self {
            id: package_id(id)?,
            version: validate_version(version.into())?,
            optional,
        })
    }

    pub fn id(&self) -> &PackageId {
        &self.id
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn optional(&self) -> bool {
        self.optional
    }

    fn validate(&self) -> Result<(), PackageManifestError> {
        package_id(self.id.as_str())?;
        if validate_version(self.version.clone())? != self.version {
            return Err(PackageManifestError::InvalidVersion);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PackageCompatibility {
    runtime: String,
}

impl PackageCompatibility {
    pub fn new(runtime: impl Into<String>) -> Result<Self, PackageManifestError> {
        let runtime = validate_text("runtime compatibility", runtime.into())?;
        runtime_requirement(&runtime)?;
        Ok(Self { runtime })
    }

    pub fn runtime(&self) -> &str {
        &self.runtime
    }

    pub fn matches_runtime(&self, runtime_version: &str) -> Result<bool, PackageManifestError> {
        let version =
            Version::parse(runtime_version).map_err(|_| PackageManifestError::InvalidVersion)?;
        Ok(runtime_requirement(&self.runtime)?.matches(&version))
    }

    fn validate(&self) -> Result<(), PackageManifestError> {
        let runtime = validate_text("runtime compatibility", self.runtime.clone())?;
        if runtime != self.runtime {
            return Err(PackageManifestError::InvalidRuntimeCompatibility);
        }
        runtime_requirement(&runtime)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TrustLevel {
    Unverified,
    Verified,
    Official,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TrustEvidence {
    level: TrustLevel,
    signature: Option<String>,
    public_key: Option<String>,
}

impl TrustEvidence {
    pub fn new(
        level: TrustLevel,
        signature: Option<String>,
        public_key: Option<String>,
    ) -> Result<Self, PackageManifestError> {
        let evidence = Self {
            level,
            signature,
            public_key,
        };
        evidence.validate()?;
        Ok(evidence)
    }

    fn validate(&self) -> Result<(), PackageManifestError> {
        for (field, value) in [
            ("signature", self.signature.as_deref()),
            ("public_key", self.public_key.as_deref()),
        ] {
            if value.is_some_and(|value| value.chars().any(char::is_control)) {
                return Err(PackageManifestError::ControlCharacter(field));
            }
        }
        Ok(())
    }

    pub fn unsigned() -> Self {
        Self {
            level: TrustLevel::Unverified,
            signature: None,
            public_key: None,
        }
    }

    pub fn level(&self) -> TrustLevel {
        self.level
    }

    pub fn signature(&self) -> Option<&str> {
        self.signature.as_deref()
    }

    pub fn public_key(&self) -> Option<&str> {
        self.public_key.as_deref()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DomainRoutingProfile {
    hints: Vec<String>,
}

impl DomainRoutingProfile {
    pub fn new(hints: Vec<String>) -> Result<Self, PackageManifestError> {
        let mut canonical = hints
            .into_iter()
            .map(|hint| hint.trim().to_ascii_lowercase())
            .collect::<Vec<_>>();
        canonical.sort();
        canonical.dedup();
        let profile = Self { hints: canonical };
        profile.validate()?;
        Ok(profile)
    }

    pub fn hints(&self) -> &[String] {
        &self.hints
    }

    fn validate(&self) -> Result<(), PackageManifestError> {
        if self.hints.is_empty() || self.hints.len() > MAX_DOMAIN_ROUTE_HINTS {
            return Err(PackageManifestError::InvalidDomainRouting);
        }
        let mut previous: Option<&str> = None;
        for hint in &self.hints {
            let valid_length = (3..=MAX_DOMAIN_ROUTE_HINT_BYTES).contains(&hint.len());
            let valid_characters = hint.bytes().all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b' ' | b'-' | b'_' | b'.' | b'+' | b'/' | b':')
            });
            let canonical_spacing = hint.trim() == hint
                && !hint.contains("  ")
                && !hint.starts_with(['-', '_', '.', '+', '/'])
                && !hint.ends_with(['-', '_', '.', '+', '/']);
            if !valid_length || !valid_characters || !canonical_spacing {
                return Err(PackageManifestError::InvalidDomainRouting);
            }
            if previous.is_some_and(|previous| previous >= hint.as_str()) {
                return Err(PackageManifestError::InvalidDomainRouting);
            }
            previous = Some(hint);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GeneExecutionMode {
    StaticGuidance,
    BoundedRead,
    EffectRequest,
}

impl GeneExecutionMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StaticGuidance => "static_guidance",
            Self::BoundedRead => "bounded_read",
            Self::EffectRequest => "effect_request",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GenePackageContract {
    execution: GeneExecutionMode,
    capabilities: Vec<Capability>,
    approval_required: bool,
}

impl GenePackageContract {
    pub fn new(
        execution: GeneExecutionMode,
        mut capabilities: Vec<Capability>,
        approval_required: bool,
    ) -> Result<Self, PackageManifestError> {
        capabilities.sort();
        capabilities.dedup();
        let contract = Self {
            execution,
            capabilities,
            approval_required,
        };
        contract.validate()?;
        Ok(contract)
    }

    pub const fn execution(&self) -> GeneExecutionMode {
        self.execution
    }

    pub fn capabilities(&self) -> &[Capability] {
        &self.capabilities
    }

    pub const fn approval_required(&self) -> bool {
        self.approval_required
    }

    pub fn declares(&self, capability: Capability) -> bool {
        self.capabilities.binary_search(&capability).is_ok()
    }

    fn validate(&self) -> Result<(), PackageManifestError> {
        if self.capabilities.len() > MAX_GENE_CAPABILITIES
            || self.capabilities.windows(2).any(|pair| pair[0] >= pair[1])
            || self.capabilities.iter().any(|capability| {
                matches!(
                    capability,
                    Capability::WasmExecute | Capability::PackageInstall
                )
            })
        {
            return Err(PackageManifestError::InvalidGeneContract);
        }
        let valid = match self.execution {
            GeneExecutionMode::StaticGuidance => {
                self.capabilities.is_empty() && !self.approval_required
            }
            GeneExecutionMode::BoundedRead => {
                self.capabilities == [Capability::FilesystemRead] && !self.approval_required
            }
            GeneExecutionMode::EffectRequest => {
                !self.capabilities.is_empty() && self.approval_required
            }
        };
        if valid {
            Ok(())
        } else {
            Err(PackageManifestError::InvalidGeneContract)
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageManifest {
    id: PackageId,
    version: String,
    kind: PackageKind,
    publisher: String,
    content_hash: String,
    dependencies: Vec<PackageDependency>,
    compatibility: PackageCompatibility,
    license: String,
    trust: TrustEvidence,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    meta_composition: Option<MetaComposition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    domain_routing: Option<DomainRoutingProfile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gene_contract: Option<GenePackageContract>,
}

impl PackageManifest {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: impl Into<String>,
        version: impl Into<String>,
        kind: PackageKind,
        publisher: impl Into<String>,
        content_hash: impl Into<String>,
        dependencies: Vec<PackageDependency>,
        compatibility: PackageCompatibility,
        license: impl Into<String>,
        trust: TrustEvidence,
    ) -> Result<Self, PackageManifestError> {
        Self::build(
            package_id(id)?,
            validate_version(version.into())?,
            kind,
            validate_text("publisher", publisher.into())?,
            validate_hash(content_hash.into())?,
            dependencies,
            compatibility,
            validate_text("license", license.into())?,
            trust,
            None,
            None,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_meta(
        id: impl Into<String>,
        version: impl Into<String>,
        publisher: impl Into<String>,
        content_hash: impl Into<String>,
        dependencies: Vec<PackageDependency>,
        compatibility: PackageCompatibility,
        license: impl Into<String>,
        trust: TrustEvidence,
        composition: MetaComposition,
    ) -> Result<Self, PackageManifestError> {
        Self::build(
            package_id(id)?,
            validate_version(version.into())?,
            PackageKind::MetaHarness,
            validate_text("publisher", publisher.into())?,
            validate_hash(content_hash.into())?,
            dependencies,
            compatibility,
            validate_text("license", license.into())?,
            trust,
            Some(composition),
            None,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        id: PackageId,
        version: String,
        kind: PackageKind,
        publisher: String,
        content_hash: String,
        dependencies: Vec<PackageDependency>,
        compatibility: PackageCompatibility,
        license: String,
        trust: TrustEvidence,
        meta_composition: Option<MetaComposition>,
        domain_routing: Option<DomainRoutingProfile>,
        gene_contract: Option<GenePackageContract>,
    ) -> Result<Self, PackageManifestError> {
        let package = Self {
            id,
            version,
            kind,
            publisher,
            content_hash,
            dependencies,
            compatibility,
            license,
            trust,
            meta_composition,
            domain_routing,
            gene_contract,
        };
        package.validate()?;
        Ok(package)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn from_harness(
        manifest: &HarnessManifest,
        publisher: impl Into<String>,
        content_hash: impl Into<String>,
        dependencies: Vec<PackageDependency>,
        compatibility: PackageCompatibility,
        license: impl Into<String>,
        trust: TrustEvidence,
    ) -> Result<Self, PackageManifestError> {
        if let Some(composition) = manifest.meta_composition().cloned() {
            return Self::new_meta(
                manifest.id().as_str(),
                manifest.version(),
                publisher,
                content_hash,
                dependencies,
                compatibility,
                license,
                trust,
                composition,
            );
        }
        Self::new(
            manifest.id().as_str(),
            manifest.version(),
            manifest.kind().into(),
            publisher,
            content_hash,
            dependencies,
            compatibility,
            license,
            trust,
        )
    }

    pub fn id(&self) -> &PackageId {
        &self.id
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn kind(&self) -> PackageKind {
        self.kind
    }

    pub fn publisher(&self) -> &str {
        &self.publisher
    }

    pub fn content_hash(&self) -> &str {
        &self.content_hash
    }

    pub fn dependencies(&self) -> &[PackageDependency] {
        &self.dependencies
    }

    pub fn compatibility(&self) -> &PackageCompatibility {
        &self.compatibility
    }

    pub fn license(&self) -> &str {
        &self.license
    }

    pub fn trust(&self) -> &TrustEvidence {
        &self.trust
    }

    pub fn meta_composition(&self) -> Option<&MetaComposition> {
        self.meta_composition.as_ref()
    }

    pub fn domain_routing(&self) -> Option<&DomainRoutingProfile> {
        self.domain_routing.as_ref()
    }

    pub fn gene_contract(&self) -> Option<&GenePackageContract> {
        self.gene_contract.as_ref()
    }

    pub fn with_domain_routing(
        mut self,
        routing: DomainRoutingProfile,
    ) -> Result<Self, PackageManifestError> {
        self.domain_routing = Some(routing);
        self.validate()?;
        Ok(self)
    }

    pub fn with_gene_contract(
        mut self,
        contract: GenePackageContract,
    ) -> Result<Self, PackageManifestError> {
        self.gene_contract = Some(contract);
        self.validate()?;
        Ok(self)
    }

    pub fn signing_message(&self) -> String {
        let mut message = String::from("pandora-package-signature-v2");
        push_signing_field(&mut message, "id", self.id.as_str());
        push_signing_field(&mut message, "version", &self.version);
        push_signing_field(&mut message, "kind", self.kind.as_str());
        push_signing_field(&mut message, "publisher", &self.publisher);
        push_signing_field(&mut message, "content_hash", &self.content_hash);
        push_signing_field(
            &mut message,
            "runtime_compatibility",
            self.compatibility.runtime(),
        );
        push_signing_field(&mut message, "license", &self.license);

        let mut dependencies = self.dependencies.iter().collect::<Vec<_>>();
        dependencies.sort_by(|left, right| {
            left.id()
                .as_str()
                .cmp(right.id().as_str())
                .then_with(|| left.version().cmp(right.version()))
                .then_with(|| left.optional().cmp(&right.optional()))
        });
        for dependency in dependencies {
            push_signing_field(&mut message, "dependency_id", dependency.id().as_str());
            push_signing_field(&mut message, "dependency_version", dependency.version());
            push_signing_field(
                &mut message,
                "dependency_optional",
                if dependency.optional() {
                    "true"
                } else {
                    "false"
                },
            );
        }
        if let Some(composition) = &self.meta_composition {
            push_signing_field(
                &mut message,
                "meta_max_handoffs",
                &composition.max_handoffs().to_string(),
            );
            for domain in composition.allowed_domains() {
                push_signing_field(&mut message, "meta_domain", domain.as_str());
            }
        }
        if let Some(routing) = &self.domain_routing {
            for hint in routing.hints() {
                push_signing_field(&mut message, "route_hint", hint);
            }
        }
        if let Some(contract) = &self.gene_contract {
            push_signing_field(
                &mut message,
                "gene_execution",
                contract.execution().as_str(),
            );
            push_signing_field(
                &mut message,
                "gene_approval_required",
                if contract.approval_required() {
                    "true"
                } else {
                    "false"
                },
            );
            for capability in contract.capabilities() {
                push_signing_field(&mut message, "gene_capability", capability.as_str());
            }
        }
        message
    }

    pub fn validate(&self) -> Result<(), PackageManifestError> {
        package_id(self.id.as_str())?;
        if validate_version(self.version.clone())? != self.version {
            return Err(PackageManifestError::InvalidVersion);
        }
        validate_text("publisher", self.publisher.clone())?;
        validate_hash(self.content_hash.clone())?;
        let mut dependency_ids = std::collections::BTreeSet::new();
        for dependency in &self.dependencies {
            dependency.validate()?;
            if !dependency_ids.insert(dependency.id().as_str()) {
                return Err(PackageManifestError::DuplicateDependency(
                    dependency.id().as_str().to_owned(),
                ));
            }
        }
        self.compatibility.validate()?;
        validate_text("license", self.license.clone())?;
        self.trust.validate()?;
        match (self.kind, self.meta_composition.as_ref()) {
            (PackageKind::MetaHarness, None) => Err(PackageManifestError::MissingMetaComposition),
            (PackageKind::MetaHarness, Some(composition)) => composition
                .validate()
                .map_err(|_| PackageManifestError::InvalidMetaComposition),
            (_, Some(_)) => Err(PackageManifestError::UnexpectedMetaComposition),
            _ => Ok(()),
        }?;
        match (self.kind, self.domain_routing.as_ref()) {
            (PackageKind::DomainHarness, Some(routing)) => routing.validate(),
            (PackageKind::DomainHarness, None) => Ok(()),
            (_, Some(_)) => Err(PackageManifestError::UnexpectedDomainRouting),
            (_, None) => Ok(()),
        }?;
        match (self.kind, self.gene_contract.as_ref()) {
            (PackageKind::Gene, Some(contract)) => contract.validate(),
            (PackageKind::Gene, None) => Ok(()),
            (_, Some(_)) => Err(PackageManifestError::UnexpectedGeneContract),
            (_, None) => Ok(()),
        }
    }

    pub fn identity_matches(&self, other: &Self) -> bool {
        self.id == other.id && self.version == other.version && self.kind == other.kind
    }
}

fn push_signing_field(message: &mut String, label: &str, value: &str) {
    use std::fmt::Write as _;

    write!(message, "\n{}:{label}:{value}", value.len()).expect("writing to a String cannot fail");
}

pub const PACKAGE_LOCK_FORMAT_VERSION: u32 = 1;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PackageLockError {
    InvalidFormat,
    InvalidManifest,
    DuplicateIdentity,
    NonCanonicalOrder,
}

impl fmt::Display for PackageLockError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFormat => formatter.write_str("package lock format is not supported"),
            Self::InvalidManifest => {
                formatter.write_str("package lock contains an invalid manifest")
            }
            Self::DuplicateIdentity => {
                formatter.write_str("package lock contains a duplicate identity")
            }
            Self::NonCanonicalOrder => {
                formatter.write_str("package lock is not canonically ordered")
            }
        }
    }
}

impl std::error::Error for PackageLockError {}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PackageLock {
    format_version: u32,
    packages: Vec<PackageManifest>,
}

impl PackageLock {
    pub fn new(mut packages: Vec<PackageManifest>) -> Result<Self, PackageLockError> {
        for manifest in &packages {
            manifest
                .validate()
                .map_err(|_| PackageLockError::InvalidManifest)?;
        }
        packages.sort_by(compare_package_identity);
        let lock = Self {
            format_version: PACKAGE_LOCK_FORMAT_VERSION,
            packages,
        };
        lock.validate()?;
        Ok(lock)
    }

    pub const fn format_version(&self) -> u32 {
        self.format_version
    }

    pub fn packages(&self) -> &[PackageManifest] {
        &self.packages
    }

    pub fn validate(&self) -> Result<(), PackageLockError> {
        if self.format_version != PACKAGE_LOCK_FORMAT_VERSION {
            return Err(PackageLockError::InvalidFormat);
        }
        for manifest in &self.packages {
            manifest
                .validate()
                .map_err(|_| PackageLockError::InvalidManifest)?;
        }
        for pair in self.packages.windows(2) {
            match compare_package_identity(&pair[0], &pair[1]) {
                std::cmp::Ordering::Less => {}
                std::cmp::Ordering::Equal => return Err(PackageLockError::DuplicateIdentity),
                std::cmp::Ordering::Greater => return Err(PackageLockError::NonCanonicalOrder),
            }
        }
        Ok(())
    }
}

fn compare_package_identity(left: &PackageManifest, right: &PackageManifest) -> std::cmp::Ordering {
    left.id()
        .as_str()
        .cmp(right.id().as_str())
        .then_with(|| left.version().cmp(right.version()))
}

pub fn hash_artifact(artifact: &[u8]) -> String {
    let digest = Sha256::digest(artifact);
    crate::encode_prefixed_hex_lower("sha256:", &digest)
}

fn package_id(value: impl Into<String>) -> Result<PackageId, PackageManifestError> {
    let id = PackageId::new(value)?;
    if id.as_str().split('/').any(|part| {
        part.is_empty()
            || part == "."
            || part == ".."
            || part.contains('\\')
            || part.chars().any(char::is_control)
    }) {
        return Err(PackageManifestError::InvalidPackageId);
    }
    Ok(id)
}

fn validate_text(field: &'static str, value: String) -> Result<String, PackageManifestError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(PackageManifestError::EmptyField(field));
    }
    if value.len() > MAX_PACKAGE_TEXT_BYTES {
        return Err(PackageManifestError::FieldTooLong(field));
    }
    if value.chars().any(char::is_control) {
        return Err(PackageManifestError::ControlCharacter(field));
    }
    Ok(trimmed.to_owned())
}

fn validate_version(value: String) -> Result<String, PackageManifestError> {
    let value = validate_text("version", value)?;
    Version::parse(&value)
        .map(|_| value)
        .map_err(|_| PackageManifestError::InvalidVersion)
}

fn validate_hash(value: String) -> Result<String, PackageManifestError> {
    let Some(hex) = value.strip_prefix("sha256:") else {
        return Err(PackageManifestError::InvalidHash);
    };
    if hex.len() != 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(PackageManifestError::InvalidHash);
    }
    Ok(value)
}

fn runtime_requirement(value: &str) -> Result<VersionReq, PackageManifestError> {
    let Some(requirement) = value.strip_prefix("pandora") else {
        return Err(PackageManifestError::InvalidRuntimeCompatibility);
    };
    let requirement = requirement.trim();
    if requirement.is_empty() || requirement == "*" {
        return Err(PackageManifestError::InvalidRuntimeCompatibility);
    }
    VersionReq::parse(requirement).map_err(|_| PackageManifestError::InvalidRuntimeCompatibility)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HarnessId;
    use crate::harness::{HarnessKind, HarnessManifest, MetaComposition};

    #[test]
    fn package_kinds_use_the_closed_external_vocabulary() {
        assert_eq!(
            PackageKind::parse("domain_harness").unwrap(),
            PackageKind::DomainHarness
        );
        assert_eq!(PackageKind::DomainHarness.as_str(), "domain_harness");
        assert_eq!(
            PackageKind::parse("domain-harness"),
            Err(PackageManifestError::InvalidKind)
        );
    }

    #[test]
    fn harness_adapter_preserves_canonical_identity_and_kind() {
        let harness = HarnessManifest::new(
            "coding-domain",
            "0.1.0",
            "Coding Domain",
            HarnessKind::Domain,
            None,
            Vec::new(),
        )
        .unwrap();
        let package = PackageManifest::from_harness(
            &harness,
            "pandora",
            hash_artifact(b"coding"),
            Vec::new(),
            PackageCompatibility::new("pandora>=2.0.0").unwrap(),
            "MIT",
            TrustEvidence::unsigned(),
        )
        .unwrap();

        assert_eq!(package.id().as_str(), "coding-domain");
        assert_eq!(package.version(), "0.1.0");
        assert_eq!(package.kind(), PackageKind::DomainHarness);
    }

    #[test]
    fn meta_package_requires_and_round_trips_composition() {
        let composition =
            MetaComposition::new(vec![HarnessId::new("coding-domain").unwrap()], 8).unwrap();
        let package = PackageManifest::new_meta(
            "publisher/coordination",
            "1.0.0",
            "publisher",
            hash_artifact(b"meta profile"),
            Vec::new(),
            PackageCompatibility::new("pandora>=2.0.0").unwrap(),
            "MIT",
            TrustEvidence::unsigned(),
            composition.clone(),
        )
        .unwrap();

        let encoded = serde_json::to_vec(&package).unwrap();
        let decoded: PackageManifest = serde_json::from_slice(&encoded).unwrap();

        assert_eq!(decoded.kind(), PackageKind::MetaHarness);
        assert_eq!(decoded.meta_composition(), Some(&composition));
    }

    #[test]
    fn domain_routing_is_bounded_canonical_and_round_trips() {
        let routing = DomainRoutingProfile::new(vec![
            " VLSI Design ".to_owned(),
            "verilog".to_owned(),
            "image generation".to_owned(),
        ])
        .unwrap();
        let package = PackageManifest::new(
            "publisher/specialist",
            "1.0.0",
            PackageKind::DomainHarness,
            "publisher",
            hash_artifact(b"specialist"),
            vec![PackageDependency::new("workspace.read", "0.1.0", false).unwrap()],
            PackageCompatibility::new("pandora>=2.0.0").unwrap(),
            "MIT",
            TrustEvidence::unsigned(),
        )
        .unwrap()
        .with_domain_routing(routing)
        .unwrap();

        let encoded = serde_json::to_vec(&package).unwrap();
        let decoded: PackageManifest = serde_json::from_slice(&encoded).unwrap();

        assert_eq!(
            decoded.domain_routing().unwrap().hints(),
            &["image generation", "verilog", "vlsi design"]
        );
        assert!(decoded.validate().is_ok());
    }

    #[test]
    fn deserialized_domain_routing_cannot_bypass_canonical_validation() {
        let package = PackageManifest::new(
            "publisher/specialist",
            "1.0.0",
            PackageKind::DomainHarness,
            "publisher",
            hash_artifact(b"specialist"),
            vec![PackageDependency::new("workspace.read", "0.1.0", false).unwrap()],
            PackageCompatibility::new("pandora>=2.0.0").unwrap(),
            "MIT",
            TrustEvidence::unsigned(),
        )
        .unwrap()
        .with_domain_routing(
            DomainRoutingProfile::new(vec!["image generation".to_owned()]).unwrap(),
        )
        .unwrap();
        let mut encoded = serde_json::to_value(package).unwrap();
        encoded["domain_routing"]["hints"] = serde_json::json!(["Image Generation"]);
        let decoded: PackageManifest = serde_json::from_value(encoded).unwrap();

        assert_eq!(
            decoded.validate(),
            Err(PackageManifestError::InvalidDomainRouting)
        );
    }

    #[test]
    fn only_domain_packages_can_declare_routing() {
        let package = PackageManifest::new(
            "publisher/gene",
            "1.0.0",
            PackageKind::Gene,
            "publisher",
            hash_artifact(b"gene"),
            Vec::new(),
            PackageCompatibility::new("pandora>=2.0.0").unwrap(),
            "MIT",
            TrustEvidence::unsigned(),
        )
        .unwrap();

        assert_eq!(
            package.with_domain_routing(
                DomainRoutingProfile::new(vec!["image generation".to_owned()]).unwrap()
            ),
            Err(PackageManifestError::UnexpectedDomainRouting)
        );
    }

    #[test]
    fn gene_contracts_are_typed_canonical_and_signature_bound() {
        let plain = PackageManifest::new(
            "example/patch-proposal",
            "1.0.0",
            PackageKind::Gene,
            "example",
            hash_artifact(b"gene"),
            Vec::new(),
            PackageCompatibility::new("pandora>=2.0.0").unwrap(),
            "MIT",
            TrustEvidence::unsigned(),
        )
        .unwrap();
        let contract = GenePackageContract::new(
            GeneExecutionMode::EffectRequest,
            vec![Capability::FilesystemWrite],
            true,
        )
        .unwrap();
        let declared = plain.clone().with_gene_contract(contract.clone()).unwrap();
        let encoded = serde_json::to_value(&declared).unwrap();

        assert_eq!(encoded["gene_contract"]["execution"], "effect_request");
        assert_eq!(
            encoded["gene_contract"]["capabilities"],
            serde_json::json!(["filesystem.write"])
        );
        assert_eq!(
            serde_json::from_value::<PackageManifest>(encoded)
                .unwrap()
                .gene_contract(),
            Some(&contract)
        );
        assert_ne!(plain.signing_message(), declared.signing_message());
    }

    #[test]
    fn gene_contracts_reject_undeclared_and_authority_changing_profiles() {
        assert_eq!(
            GenePackageContract::new(GeneExecutionMode::BoundedRead, Vec::new(), false),
            Err(PackageManifestError::InvalidGeneContract)
        );
        assert_eq!(
            GenePackageContract::new(
                GeneExecutionMode::EffectRequest,
                vec![Capability::PackageInstall],
                true,
            ),
            Err(PackageManifestError::InvalidGeneContract)
        );
        assert_eq!(
            GenePackageContract::new(
                GeneExecutionMode::EffectRequest,
                vec![Capability::FilesystemWrite],
                false,
            ),
            Err(PackageManifestError::InvalidGeneContract)
        );
    }

    #[test]
    fn only_gene_packages_can_declare_gene_contracts() {
        let package = PackageManifest::new(
            "example/domain",
            "1.0.0",
            PackageKind::DomainHarness,
            "example",
            hash_artifact(b"domain"),
            vec![PackageDependency::new("workspace.read", "0.1.0", false).unwrap()],
            PackageCompatibility::new("pandora>=2.0.0").unwrap(),
            "MIT",
            TrustEvidence::unsigned(),
        )
        .unwrap();
        let contract =
            GenePackageContract::new(GeneExecutionMode::StaticGuidance, Vec::new(), false).unwrap();

        assert_eq!(
            package.with_gene_contract(contract),
            Err(PackageManifestError::UnexpectedGeneContract)
        );
    }

    #[test]
    fn signature_payload_binds_routing_dependencies_and_kind() {
        let plain = PackageManifest::new(
            "publisher/specialist",
            "1.0.0",
            PackageKind::DomainHarness,
            "publisher",
            hash_artifact(b"specialist"),
            vec![PackageDependency::new("workspace.read", "0.1.0", false).unwrap()],
            PackageCompatibility::new("pandora>=2.0.0").unwrap(),
            "MIT",
            TrustEvidence::unsigned(),
        )
        .unwrap();
        let routed = plain
            .clone()
            .with_domain_routing(
                DomainRoutingProfile::new(vec!["image generation".to_owned()]).unwrap(),
            )
            .unwrap();
        let different_dependency = PackageManifest::new(
            "publisher/specialist",
            "1.0.0",
            PackageKind::DomainHarness,
            "publisher",
            hash_artifact(b"specialist"),
            vec![PackageDependency::new("workspace.search", "0.1.0", false).unwrap()],
            PackageCompatibility::new("pandora>=2.0.0").unwrap(),
            "MIT",
            TrustEvidence::unsigned(),
        )
        .unwrap();

        assert_ne!(plain.signing_message(), routed.signing_message());
        assert_ne!(
            plain.signing_message(),
            different_dependency.signing_message()
        );
        assert!(
            plain
                .signing_message()
                .starts_with("pandora-package-signature-v2")
        );
    }

    #[test]
    fn ordinary_constructor_rejects_meta_without_composition() {
        assert_eq!(
            PackageManifest::new(
                "publisher/coordination",
                "1.0.0",
                PackageKind::MetaHarness,
                "publisher",
                hash_artifact(b"meta profile"),
                Vec::new(),
                PackageCompatibility::new("pandora>=2.0.0").unwrap(),
                "MIT",
                TrustEvidence::unsigned(),
            ),
            Err(PackageManifestError::MissingMetaComposition)
        );
    }

    #[test]
    fn package_and_dependency_versions_require_semver() {
        assert_eq!(
            PackageDependency::new("publisher/gene", "1.0", false),
            Err(PackageManifestError::InvalidVersion)
        );

        let artifact = b"domain";
        assert_eq!(
            PackageManifest::new(
                "publisher/domain",
                "release-1",
                PackageKind::DomainHarness,
                "publisher",
                hash_artifact(artifact),
                vec![],
                PackageCompatibility::new("pandora>=2.0.0").unwrap(),
                "MIT",
                TrustEvidence::unsigned(),
            ),
            Err(PackageManifestError::InvalidVersion)
        );
    }

    #[test]
    fn package_manifest_rejects_duplicate_owned_gene_ids() {
        let artifact = b"domain";
        assert_eq!(
            PackageManifest::new(
                "publisher/domain",
                "1.0.0",
                PackageKind::DomainHarness,
                "publisher",
                hash_artifact(artifact),
                vec![
                    PackageDependency::new("workspace.read", "0.1.0", false).unwrap(),
                    PackageDependency::new("workspace.read", "0.2.0", false).unwrap(),
                ],
                PackageCompatibility::new("pandora>=2.0.0").unwrap(),
                "MIT",
                TrustEvidence::unsigned(),
            ),
            Err(PackageManifestError::DuplicateDependency(
                "workspace.read".to_owned()
            ))
        );
    }

    #[test]
    fn package_manifest_rejects_undeclared_capability_fields() {
        let manifest = PackageManifest::new(
            "publisher/domain",
            "1.0.0",
            PackageKind::DomainHarness,
            "publisher",
            hash_artifact(b"domain"),
            vec![PackageDependency::new("workspace.read", "0.1.0", false).unwrap()],
            PackageCompatibility::new("pandora>=2.0.0").unwrap(),
            "MIT",
            TrustEvidence::unsigned(),
        )
        .unwrap();
        let mut encoded = serde_json::to_value(manifest).unwrap();
        encoded["capabilities"] = serde_json::json!(["workspace.write"]);

        assert!(serde_json::from_value::<PackageManifest>(encoded).is_err());
    }

    #[test]
    fn runtime_compatibility_requires_a_pandora_semver_requirement() {
        assert_eq!(
            PackageCompatibility::new("other>=2.0.0"),
            Err(PackageManifestError::InvalidRuntimeCompatibility)
        );
        assert_eq!(
            PackageCompatibility::new("pandora*"),
            Err(PackageManifestError::InvalidRuntimeCompatibility)
        );

        let compatibility = PackageCompatibility::new("pandora>=2.0.0-alpha.0, <3.0.0").unwrap();
        assert!(compatibility.matches_runtime("2.0.0-alpha.6").unwrap());
        assert!(!compatibility.matches_runtime("3.0.0").unwrap());
        assert!(
            !PackageCompatibility::new("pandora>=2.0.0")
                .unwrap()
                .matches_runtime("2.0.0-alpha.6")
                .unwrap()
        );
    }

    #[test]
    fn package_versions_preserve_prerelease_and_build_metadata() {
        let artifact = b"gene";
        let manifest = PackageManifest::new(
            "publisher/gene",
            "1.0.0-beta.1+build.5",
            PackageKind::Gene,
            "publisher",
            hash_artifact(artifact),
            vec![PackageDependency::new("publisher/base", "2.0.0-rc.2+build.9", false).unwrap()],
            PackageCompatibility::new("pandora>=2.0.0").unwrap(),
            "MIT",
            TrustEvidence::unsigned(),
        )
        .unwrap();

        assert_eq!(manifest.version(), "1.0.0-beta.1+build.5");
        assert_eq!(manifest.dependencies()[0].version(), "2.0.0-rc.2+build.9");
    }

    #[test]
    fn deserialized_manifest_cannot_bypass_constructor_validation() {
        let artifact = b"gene";
        let manifest = PackageManifest::new(
            "publisher/gene",
            "1.0.0",
            PackageKind::Gene,
            "publisher",
            hash_artifact(artifact),
            Vec::new(),
            PackageCompatibility::new("pandora>=2.0.0").unwrap(),
            "MIT",
            TrustEvidence::unsigned(),
        )
        .unwrap();

        let mut invalid_version = serde_json::to_value(&manifest).unwrap();
        invalid_version["version"] = serde_json::Value::String("release-1".to_owned());
        let invalid_version: PackageManifest = serde_json::from_value(invalid_version).unwrap();
        assert_eq!(
            invalid_version.validate(),
            Err(PackageManifestError::InvalidVersion)
        );

        let mut invalid_dependency = serde_json::to_value(&manifest).unwrap();
        invalid_dependency["dependencies"] = serde_json::json!([{
            "id": "publisher/dependency",
            "version": "1.0",
            "optional": false,
        }]);
        let invalid_dependency: PackageManifest =
            serde_json::from_value(invalid_dependency).unwrap();
        assert_eq!(
            invalid_dependency.validate(),
            Err(PackageManifestError::InvalidVersion)
        );

        let mut invalid_compatibility = serde_json::to_value(&manifest).unwrap();
        invalid_compatibility["compatibility"]["runtime"] =
            serde_json::Value::String("\u{0000}".to_owned());
        let invalid_compatibility: PackageManifest =
            serde_json::from_value(invalid_compatibility).unwrap();
        assert_eq!(
            invalid_compatibility.validate(),
            Err(PackageManifestError::ControlCharacter(
                "runtime compatibility"
            ))
        );
    }

    #[test]
    fn package_lock_orders_exact_manifests_and_preserves_evidence() {
        let alpha_artifact = b"alpha";
        let alpha = PackageManifest::new(
            "publisher/alpha",
            "1.0.0-beta.1+build.5",
            PackageKind::Gene,
            "publisher",
            hash_artifact(alpha_artifact),
            Vec::new(),
            PackageCompatibility::new("pandora>=2.0.0").unwrap(),
            "MIT",
            TrustEvidence::unsigned(),
        )
        .unwrap();
        let zeta_artifact = b"zeta";
        let zeta = PackageManifest::new(
            "publisher/zeta",
            "2.0.0",
            PackageKind::Gene,
            "publisher",
            hash_artifact(zeta_artifact),
            vec![PackageDependency::new("publisher/alpha", "1.0.0-beta.1+build.5", false).unwrap()],
            PackageCompatibility::new("pandora>=2.0.0").unwrap(),
            "MIT",
            TrustEvidence::unsigned(),
        )
        .unwrap();

        let lock = PackageLock::new(vec![zeta, alpha.clone()]).unwrap();

        assert_eq!(lock.format_version(), PACKAGE_LOCK_FORMAT_VERSION);
        assert_eq!(lock.packages().len(), 2);
        assert_eq!(lock.packages()[0], alpha);
        assert_eq!(lock.packages()[1].id().as_str(), "publisher/zeta");
        assert_eq!(
            lock.packages()[1].dependencies()[0].version(),
            "1.0.0-beta.1+build.5"
        );
        assert!(lock.validate().is_ok());
    }

    #[test]
    fn deserialized_package_lock_rejects_noncanonical_and_duplicate_records() {
        let artifact = b"gene";
        let manifest = PackageManifest::new(
            "publisher/gene",
            "1.0.0",
            PackageKind::Gene,
            "publisher",
            hash_artifact(artifact),
            Vec::new(),
            PackageCompatibility::new("pandora>=2.0.0").unwrap(),
            "MIT",
            TrustEvidence::unsigned(),
        )
        .unwrap();
        let lock = PackageLock::new(vec![manifest]).unwrap();
        let mut encoded = serde_json::to_value(&lock).unwrap();
        encoded["packages"] = serde_json::json!([
            encoded["packages"][0].clone(),
            encoded["packages"][0].clone()
        ]);
        let duplicate: PackageLock = serde_json::from_value(encoded).unwrap();

        assert_eq!(
            duplicate.validate(),
            Err(PackageLockError::DuplicateIdentity)
        );
    }
}
