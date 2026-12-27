use crate::{ConsumedPermit, receipt_id::allocate_effect_receipt_id};
use pandora_types::{
    Capability, EffectOutcome, EffectReceipt, EffectTarget, Operation, ResourceScope, Timestamp,
};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_DIRECTORY_ENTRIES: usize = 2_048;
const MAX_SEARCH_ENTRIES: usize = 10_000;
pub const MAX_WORKSPACE_PATH_BYTES: usize = 4_096;
static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FilesystemError {
    InvalidWorkspace,
    EmptyPath,
    InvalidPath,
    PathLimitExceeded,
    AbsolutePath,
    ParentTraversal,
    PathOutsideWorkspace,
    SymlinkNotAllowed,
    NotDirectory,
    NotFile,
    PermissionDenied,
    ReadLimitExceeded,
    TooManyEntries,
    TargetExists,
    Io { operation: &'static str },
}

impl FilesystemError {
    fn code(&self) -> &'static str {
        match self {
            Self::InvalidWorkspace => "invalid_workspace",
            Self::EmptyPath => "empty_path",
            Self::InvalidPath => "invalid_path",
            Self::PathLimitExceeded => "path_limit_exceeded",
            Self::AbsolutePath => "absolute_path",
            Self::ParentTraversal => "parent_traversal",
            Self::PathOutsideWorkspace => "path_outside_workspace",
            Self::SymlinkNotAllowed => "symlink_not_allowed",
            Self::NotDirectory => "not_directory",
            Self::NotFile => "not_file",
            Self::PermissionDenied => "permission_denied",
            Self::ReadLimitExceeded => "read_limit_exceeded",
            Self::TooManyEntries => "too_many_entries",
            Self::TargetExists => "target_exists",
            Self::Io { .. } => "filesystem_io",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkspaceRoot {
    canonical: PathBuf,
}

impl WorkspaceRoot {
    pub fn new(path: impl AsRef<Path>) -> Result<Self, FilesystemError> {
        let path = path.as_ref();
        let metadata = fs::symlink_metadata(path).map_err(|_| FilesystemError::InvalidWorkspace)?;
        if metadata.file_type().is_symlink() {
            return Err(FilesystemError::SymlinkNotAllowed);
        }
        let canonical = fs::canonicalize(path).map_err(|_| FilesystemError::InvalidWorkspace)?;
        if !canonical.is_dir() {
            return Err(FilesystemError::InvalidWorkspace);
        }
        Ok(Self { canonical })
    }

    pub fn root(&self) -> &Path {
        &self.canonical
    }

    pub fn path(&self, value: &str) -> Result<WorkspacePath, FilesystemError> {
        let relative = validate_workspace_relative_path(value)?;

        let absolute = self.canonical.join(&relative);
        validate_components(&self.canonical, &relative)?;
        ensure_contained(&self.canonical, &absolute)?;
        Ok(WorkspacePath {
            root: self.canonical.clone(),
            relative,
            source: value.to_owned(),
            absolute,
        })
    }
}

/// Validates an untrusted workspace-relative path without touching the filesystem.
pub fn validate_workspace_relative_path(value: &str) -> Result<PathBuf, FilesystemError> {
    if value.trim().is_empty() {
        return Err(FilesystemError::EmptyPath);
    }
    if value.len() > MAX_WORKSPACE_PATH_BYTES {
        return Err(FilesystemError::PathLimitExceeded);
    }
    if value.chars().any(char::is_control) {
        return Err(FilesystemError::InvalidPath);
    }

    let bytes = value.as_bytes();
    let has_drive_prefix = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let has_unc_prefix = value.starts_with("\\\\") || value.starts_with("//");
    let relative = Path::new(value);
    if has_drive_prefix
        || has_unc_prefix
        || relative.is_absolute()
        || relative
            .components()
            .any(|component| matches!(component, Component::Prefix(_) | Component::RootDir))
    {
        return Err(FilesystemError::AbsolutePath);
    }
    if value.split(['/', '\\']).any(|component| component == "..")
        || relative
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(FilesystemError::ParentTraversal);
    }
    Ok(relative.to_path_buf())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkspacePath {
    root: PathBuf,
    relative: PathBuf,
    source: String,
    absolute: PathBuf,
}

impl WorkspacePath {
    pub fn relative(&self) -> &Path {
        &self.relative
    }

    pub fn absolute(&self) -> &Path {
        &self.absolute
    }
}

pub struct FilesystemExecutor {
    workspace: Option<WorkspaceRoot>,
}

pub struct FilesystemResult<T> {
    result: Result<T, FilesystemError>,
    receipt: EffectReceipt,
}

impl<T> FilesystemResult<T> {
    pub fn result(&self) -> Result<&T, &FilesystemError> {
        self.result.as_ref()
    }

    pub fn into_result(self) -> Result<T, FilesystemError> {
        self.result
    }

    pub fn receipt(&self) -> &EffectReceipt {
        &self.receipt
    }
}

impl FilesystemExecutor {
    pub const fn new() -> Self {
        Self { workspace: None }
    }

    pub fn for_workspace(workspace: WorkspaceRoot) -> Self {
        Self {
            workspace: Some(workspace),
        }
    }

    pub fn read(
        &self,
        permit: &ConsumedPermit,
        target: &WorkspacePath,
        now: Timestamp,
    ) -> FilesystemResult<Vec<u8>> {
        self.execute(
            permit,
            target,
            Capability::FilesystemRead,
            Operation::Read,
            now,
            || {
                let metadata = checked_metadata(target, "read metadata")?;
                if !metadata.is_file() {
                    return Err(FilesystemError::NotFile);
                }
                let mut file = File::open(target.absolute()).map_err(|_| FilesystemError::Io {
                    operation: "open file",
                })?;
                pandora_sandbox::verify_file_handle_in_root(&file, target.root.as_path())
                    .map_err(|_| FilesystemError::PathOutsideWorkspace)?;
                let post_open_meta = file.metadata().map_err(|_| FilesystemError::Io {
                    operation: "read metadata",
                })?;
                if !post_open_meta.is_file() {
                    return Err(FilesystemError::NotFile);
                }
                read_bounded(&mut file)
            },
        )
    }

    pub fn list(
        &self,
        permit: &ConsumedPermit,
        target: &WorkspacePath,
        now: Timestamp,
    ) -> FilesystemResult<Vec<String>> {
        self.execute(
            permit,
            target,
            Capability::FilesystemRead,
            Operation::Read,
            now,
            || {
                let metadata = checked_metadata(target, "list metadata")?;
                if !metadata.is_dir() {
                    return Err(FilesystemError::NotDirectory);
                }
                let mut entries = Vec::new();
                for entry in fs::read_dir(target.absolute()).map_err(|_| FilesystemError::Io {
                    operation: "read directory",
                })? {
                    if entries.len() == MAX_DIRECTORY_ENTRIES {
                        return Err(FilesystemError::TooManyEntries);
                    }
                    let entry = entry.map_err(|_| FilesystemError::Io {
                        operation: "read directory entry",
                    })?;
                    if entry
                        .file_type()
                        .map_err(|_| FilesystemError::Io {
                            operation: "read directory entry type",
                        })?
                        .is_symlink()
                    {
                        return Err(FilesystemError::SymlinkNotAllowed);
                    }
                    entries.push(entry.file_name().to_string_lossy().into_owned());
                }
                entries.sort();
                Ok(entries)
            },
        )
    }

    pub fn search(
        &self,
        permit: &ConsumedPermit,
        target: &WorkspacePath,
        query: &str,
        now: Timestamp,
    ) -> FilesystemResult<Vec<String>> {
        let result = if !self.matches_workspace(target) {
            Err(FilesystemError::PermissionDenied)
        } else if request_matches_search(permit, query) {
            (|| {
                if query.is_empty() {
                    return Err(FilesystemError::EmptyPath);
                }
                let metadata = checked_metadata(target, "search metadata")?;
                if !metadata.is_dir() {
                    return Err(FilesystemError::NotDirectory);
                }
                let mut pending = vec![target.absolute().to_path_buf()];
                let mut matches = Vec::new();
                let mut visited = 0;
                while let Some(directory) = pending.pop() {
                    for entry in fs::read_dir(&directory).map_err(|_| FilesystemError::Io {
                        operation: "search directory",
                    })? {
                        visited += 1;
                        if visited > MAX_SEARCH_ENTRIES {
                            return Err(FilesystemError::TooManyEntries);
                        }
                        let entry = entry.map_err(|_| FilesystemError::Io {
                            operation: "search entry",
                        })?;
                        let file_type = entry.file_type().map_err(|_| FilesystemError::Io {
                            operation: "search entry type",
                        })?;
                        if file_type.is_symlink() {
                            return Err(FilesystemError::SymlinkNotAllowed);
                        }
                        if file_type.is_dir() {
                            pandora_sandbox::verify_directory_in_root(
                                &entry.path(),
                                target.root.as_path(),
                            )
                            .map_err(|_| FilesystemError::PathOutsideWorkspace)?;
                            pending.push(entry.path());
                            continue;
                        }

                        if !file_type.is_file() {
                            continue;
                        }
                        let mut file =
                            File::open(entry.path()).map_err(|_| FilesystemError::Io {
                                operation: "search file",
                            })?;
                        pandora_sandbox::verify_file_handle_in_root(&file, target.root.as_path())
                            .map_err(|_| FilesystemError::PathOutsideWorkspace)?;
                        let contents = read_bounded(&mut file)?;

                        if String::from_utf8_lossy(&contents).contains(query) {
                            let entry_path = entry.path();
                            let relative = entry_path
                                .strip_prefix(target.root.as_path())
                                .map_err(|_| FilesystemError::PathOutsideWorkspace)?;
                            matches.push(relative.to_string_lossy().replace('\\', "/"));
                        }
                    }
                }
                matches.sort();
                Ok(matches)
            })()
        } else {
            Err(FilesystemError::PermissionDenied)
        };
        let outcome = match &result {
            Ok(_) => EffectOutcome::Succeeded,
            Err(error) => EffectOutcome::Failed {
                code: error.code().to_owned(),
            },
        };
        FilesystemResult {
            result,
            receipt: receipt_for(permit, now, outcome),
        }
    }

    pub fn inventory(
        &self,
        permit: &ConsumedPermit,
        target: &WorkspacePath,
        now: Timestamp,
    ) -> FilesystemResult<Vec<String>> {
        self.execute(
            permit,
            target,
            Capability::FilesystemRead,
            Operation::Read,
            now,
            || {
                let mut files = collect_workspace_files(target)?
                    .into_iter()
                    .map(|(_, relative)| relative)
                    .collect::<Vec<_>>();
                files.sort();
                Ok(files)
            },
        )
    }

    pub fn write_patch(
        &self,
        permit: &ConsumedPermit,
        target: &WorkspacePath,
        content: &[u8],
        now: Timestamp,
    ) -> FilesystemResult<()> {
        self.execute(
            permit,
            target,
            Capability::FilesystemWrite,
            Operation::Write,
            now,
            || {
                if content.len() as u64 > MAX_FILE_BYTES {
                    return Err(FilesystemError::ReadLimitExceeded);
                }
                if !permit.request().payload_digest_matches(content) {
                    return Err(FilesystemError::PermissionDenied);
                }
                if let Ok(metadata) = fs::symlink_metadata(target.absolute()) {
                    if metadata.file_type().is_symlink() {
                        return Err(FilesystemError::SymlinkNotAllowed);
                    }
                    if !metadata.is_file() {
                        return Err(FilesystemError::NotFile);
                    }
                }
                let parent = target
                    .absolute()
                    .parent()
                    .ok_or(FilesystemError::PathOutsideWorkspace)?;
                pandora_sandbox::verify_directory_in_root(parent, target.root.as_path())
                    .map_err(|_| FilesystemError::PathOutsideWorkspace)?;

                let temp = parent.join(format!(
                    ".pandora-write-{}",
                    NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed)
                ));
                let mut file = OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .read(true)
                    .open(&temp)
                    .map_err(|_| FilesystemError::Io {
                        operation: "create temporary file",
                    })?;
                if pandora_sandbox::verify_file_handle_in_root(&file, target.root.as_path())
                    .is_err()
                {
                    drop(file);
                    let _ = fs::remove_file(&temp);
                    return Err(FilesystemError::PathOutsideWorkspace);
                }
                let write_result = file
                    .write_all(content)
                    .and_then(|_| file.sync_all())
                    .map_err(|_| FilesystemError::Io {
                        operation: "write temporary file",
                    });
                drop(file);
                if write_result.is_err() {
                    let _ = fs::remove_file(&temp);
                    return write_result;
                }

                if let Ok(dest_meta) = fs::symlink_metadata(target.absolute())
                    && dest_meta.file_type().is_symlink()
                {
                    let _ = fs::remove_file(&temp);
                    return Err(FilesystemError::SymlinkNotAllowed);
                }

                fs::rename(&temp, target.absolute()).map_err(|_| {
                    let _ = fs::remove_file(&temp);
                    if target.absolute().exists() {
                        FilesystemError::TargetExists
                    } else {
                        FilesystemError::Io {
                            operation: "commit temporary file",
                        }
                    }
                })?;
                let committed = File::open(target.absolute()).map_err(|_| FilesystemError::Io {
                    operation: "open committed file",
                })?;
                pandora_sandbox::verify_file_handle_in_root(&committed, target.root.as_path())
                    .map_err(|_| FilesystemError::PathOutsideWorkspace)?;
                Ok(())
            },
        )
    }

    /// Like [Self::write_patch], but also persists a rollbackable
    /// .pandora/tx/ checkpoint receipt via [crate::patch_tx::PatchTxEngine]
    /// when the write succeeds and both pre-image and post-image are UTF-8.
    pub fn write_patch_checkpointed(
        &self,
        permit: &ConsumedPermit,
        target: &WorkspacePath,
        content: &[u8],
        description: &str,
        now: Timestamp,
    ) -> (
        FilesystemResult<()>,
        Option<crate::patch_tx::PatchTxReceipt>,
    ) {
        let pre_image = fs::read_to_string(target.absolute()).ok();
        let res = self.write_patch(permit, target, content, now);
        if res.result.is_ok()
            && let Ok(rel) = target.absolute().strip_prefix(target.root.as_path())
            && let Ok(post_text) = std::str::from_utf8(content)
        {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            let receipt = crate::patch_tx::PatchTxEngine::new(target.root.as_path())
                .record_single_file_edit(
                    "agent",
                    description.to_string(),
                    &rel_str,
                    pre_image,
                    post_text,
                )
                .ok();
            return (res, receipt);
        }
        (res, None)
    }

    fn execute<T, F>(
        &self,
        permit: &ConsumedPermit,
        target: &WorkspacePath,
        capability: Capability,
        operation: Operation,
        now: Timestamp,
        action: F,
    ) -> FilesystemResult<T>
    where
        F: FnOnce() -> Result<T, FilesystemError>,
    {
        let result = if !self.matches_workspace(target) {
            Err(FilesystemError::PermissionDenied)
        } else if request_matches(permit, target, capability, operation) {
            action()
        } else {
            Err(FilesystemError::PermissionDenied)
        };
        let outcome = match &result {
            Ok(_) => EffectOutcome::Succeeded,
            Err(error) => EffectOutcome::Failed {
                code: error.code().to_owned(),
            },
        };
        FilesystemResult {
            result,
            receipt: receipt_for(permit, now, outcome),
        }
    }

    fn matches_workspace(&self, target: &WorkspacePath) -> bool {
        self.workspace
            .as_ref()
            .is_some_and(|workspace| workspace.root() == target.root.as_path())
    }
}

impl Default for FilesystemExecutor {
    fn default() -> Self {
        Self::new()
    }
}

fn request_matches(
    permit: &ConsumedPermit,
    target: &WorkspacePath,
    capability: Capability,
    operation: Operation,
) -> bool {
    let request = permit.request();
    request.capability() == capability
        && request.operation() == operation
        && matches!(
            request.resource_scope(),
            ResourceScope::Workspace { .. } | ResourceScope::Path { .. }
        )
        && matches!(request.target(), EffectTarget::Path { path } if path == &target.source)
}

fn request_matches_search(permit: &ConsumedPermit, query: &str) -> bool {
    let request = permit.request();
    request.capability() == Capability::FilesystemRead
        && request.operation() == Operation::Read
        && matches!(
            request.resource_scope(),
            ResourceScope::Workspace { .. } | ResourceScope::Path { .. }
        )
        && matches!(request.target(), EffectTarget::Path { path } if path == query)
}

fn receipt_for(permit: &ConsumedPermit, now: Timestamp, outcome: EffectOutcome) -> EffectReceipt {
    let receipt_id = allocate_effect_receipt_id("filesystem");
    EffectReceipt::new(
        receipt_id,
        permit.permit().permit_id().clone(),
        permit.permit().request_digest().clone(),
        now,
        outcome,
    )
}

fn checked_metadata(
    target: &WorkspacePath,
    operation: &'static str,
) -> Result<fs::Metadata, FilesystemError> {
    let metadata =
        fs::symlink_metadata(target.absolute()).map_err(|_| FilesystemError::Io { operation })?;
    if metadata.file_type().is_symlink() {
        return Err(FilesystemError::SymlinkNotAllowed);
    }
    Ok(metadata)
}

fn collect_workspace_files(
    target: &WorkspacePath,
) -> Result<Vec<(PathBuf, String)>, FilesystemError> {
    let metadata = checked_metadata(target, "inventory metadata")?;
    if !metadata.is_dir() {
        return Err(FilesystemError::NotDirectory);
    }
    let mut pending = vec![target.absolute().to_path_buf()];
    let mut files = Vec::new();
    let mut visited = 0;
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).map_err(|_| FilesystemError::Io {
            operation: "inventory directory",
        })? {
            visited += 1;
            if visited > MAX_SEARCH_ENTRIES {
                return Err(FilesystemError::TooManyEntries);
            }
            let entry = entry.map_err(|_| FilesystemError::Io {
                operation: "inventory entry",
            })?;
            let file_type = entry.file_type().map_err(|_| FilesystemError::Io {
                operation: "inventory entry type",
            })?;
            if file_type.is_symlink() {
                return Err(FilesystemError::SymlinkNotAllowed);
            }
            if file_type.is_dir() {
                pandora_sandbox::verify_directory_in_root(&entry.path(), target.root.as_path())
                    .map_err(|_| FilesystemError::PathOutsideWorkspace)?;
                pending.push(entry.path());
                continue;
            }

            if !file_type.is_file() {
                continue;
            }
            let absolute = entry.path();
            let relative = absolute
                .strip_prefix(target.root.as_path())
                .map_err(|_| FilesystemError::PathOutsideWorkspace)?
                .to_string_lossy()
                .replace('\\', "/");
            files.push((absolute, relative));
        }
    }
    Ok(files)
}

fn read_bounded(reader: &mut impl Read) -> Result<Vec<u8>, FilesystemError> {
    let mut contents = Vec::new();
    reader
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut contents)
        .map_err(|_| FilesystemError::Io {
            operation: "read file",
        })?;
    if contents.len() as u64 > MAX_FILE_BYTES {
        return Err(FilesystemError::ReadLimitExceeded);
    }
    Ok(contents)
}

fn validate_components(root: &Path, relative: &Path) -> Result<(), FilesystemError> {
    let components: Vec<_> = relative.components().collect();
    let mut current = root.to_path_buf();
    for (index, component) in components.iter().enumerate() {
        let Component::Normal(name) = component else {
            continue;
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(FilesystemError::SymlinkNotAllowed);
                }
                if index + 1 < components.len() && !metadata.is_dir() {
                    return Err(FilesystemError::PathOutsideWorkspace);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if index + 1 < components.len() {
                    return Err(FilesystemError::PathOutsideWorkspace);
                }
            }
            Err(_) => {
                return Err(FilesystemError::Io {
                    operation: "inspect path",
                });
            }
        }
    }
    Ok(())
}

fn ensure_contained(root: &Path, candidate: &Path) -> Result<(), FilesystemError> {
    let check = if candidate.exists() {
        fs::canonicalize(candidate).map_err(|_| FilesystemError::PathOutsideWorkspace)
    } else {
        candidate
            .parent()
            .ok_or(FilesystemError::PathOutsideWorkspace)
            .and_then(|parent| {
                fs::canonicalize(parent).map_err(|_| FilesystemError::PathOutsideWorkspace)
            })
    }?;
    if check.starts_with(root) {
        Ok(())
    } else {
        Err(FilesystemError::PathOutsideWorkspace)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Parliament, ReferenceMonitor};
    use pandora_types::{
        EffectTarget, ExecutionId, GeneId, OperationRequest, PolicyContext, PrincipalId, SessionId,
    };

    #[test]
    fn reads_inside_workspace_and_returns_receipt() {
        let fixture = Fixture::new();
        let target = fixture.root.path("README.md").unwrap();
        let request = fixture.request(Capability::FilesystemRead, Operation::Read, "README.md");
        let permit = fixture.permit(request);

        let response = fixture.executor.read(&permit, &target, fixture.now());

        assert_eq!(response.result().unwrap().as_slice(), b"fixture\n");
        assert!(matches!(
            response.receipt().outcome(),
            EffectOutcome::Succeeded
        ));
    }

    #[test]
    fn rejects_the_same_relative_path_from_another_workspace() {
        let fixture = Fixture::new();
        let other_workspace = fixture.temp.path().join("other-workspace");
        fs::create_dir(&other_workspace).unwrap();
        fs::write(other_workspace.join("README.md"), b"other\n").unwrap();
        let other_root = WorkspaceRoot::new(&other_workspace).unwrap();
        let target = other_root.path("README.md").unwrap();
        let request = fixture.request(Capability::FilesystemRead, Operation::Read, "README.md");
        let permit = fixture.permit(request);

        let response = fixture.executor.read(&permit, &target, fixture.now());

        assert_eq!(
            response.result().unwrap_err(),
            &FilesystemError::PermissionDenied
        );
    }

    #[test]
    fn unbound_executor_fails_closed() {
        let fixture = Fixture::new();
        let target = fixture.root.path("README.md").unwrap();
        let request = fixture.request(Capability::FilesystemRead, Operation::Read, "README.md");
        let permit = fixture.permit(request);

        let response = FilesystemExecutor::new().read(&permit, &target, fixture.now());

        assert_eq!(
            response.result().unwrap_err(),
            &FilesystemError::PermissionDenied
        );
    }

    #[test]
    fn search_returns_matching_relative_paths() {
        let fixture = Fixture::new();
        fs::create_dir(fixture.root.root().join("src")).unwrap();
        fs::write(fixture.root.root().join("src/lib.rs"), b"needle\n").unwrap();
        let target = fixture.root.path(".").unwrap();
        let request = fixture.request(Capability::FilesystemRead, Operation::Read, "needle");
        let permit = fixture.permit(request);

        let response = fixture
            .executor
            .search(&permit, &target, "needle", fixture.now());

        assert_eq!(response.result().unwrap(), &vec!["src/lib.rs".to_owned()]);
    }

    #[test]
    fn rejects_parent_escape() {
        let fixture = Fixture::new();

        assert_eq!(
            fixture.root.path("../outside.txt"),
            Err(FilesystemError::ParentTraversal)
        );
    }

    #[test]
    fn rejects_absolute_path() {
        let fixture = Fixture::new();
        let absolute = fixture.root.root().join("outside.txt");

        assert_eq!(
            fixture.root.path(absolute.to_string_lossy().as_ref()),
            Err(FilesystemError::AbsolutePath)
        );
    }

    #[test]
    fn lexical_path_validation_is_cross_platform_and_bounded() {
        assert_eq!(
            validate_workspace_relative_path("..\\outside.txt"),
            Err(FilesystemError::ParentTraversal)
        );
        assert_eq!(
            validate_workspace_relative_path("C:\\outside.txt"),
            Err(FilesystemError::AbsolutePath)
        );
        assert_eq!(
            validate_workspace_relative_path("\\\\server\\share"),
            Err(FilesystemError::AbsolutePath)
        );
        assert_eq!(
            validate_workspace_relative_path("bad\npath"),
            Err(FilesystemError::InvalidPath)
        );
        assert_eq!(
            validate_workspace_relative_path(&"a".repeat(MAX_WORKSPACE_PATH_BYTES + 1)),
            Err(FilesystemError::PathLimitExceeded)
        );
        assert_eq!(
            validate_workspace_relative_path("src/lib.rs").unwrap(),
            PathBuf::from("src/lib.rs")
        );
    }

    #[test]
    fn rejects_symlink_to_outside() {
        let fixture = Fixture::new();
        let outside = fixture.temp.path().join("outside.txt");
        fs::write(&outside, b"outside").unwrap();
        let link = fixture.root.root().join("outside-link");
        if create_file_symlink(&outside, &link).is_err() {
            return;
        }

        assert_eq!(
            fixture.root.path("outside-link"),
            Err(FilesystemError::SymlinkNotAllowed)
        );
    }

    #[test]
    fn write_requires_a_write_permit() {
        let fixture = Fixture::new();
        let target = fixture.root.path("README.md").unwrap();
        let request = fixture.request(Capability::FilesystemRead, Operation::Read, "README.md");
        let permit = fixture.permit(request);

        let response = fixture
            .executor
            .write_patch(&permit, &target, b"changed\n", fixture.now());

        assert_eq!(
            response.result().unwrap_err(),
            &FilesystemError::PermissionDenied
        );
        assert!(matches!(
            response.receipt().outcome(),
            EffectOutcome::Failed { .. }
        ));
    }

    #[test]
    fn read_hardened_against_symlink_substitution() {
        let fixture = Fixture::new();
        let outside = fixture.temp.path().join("secret.txt");
        fs::write(&outside, b"secret-data\n").unwrap();
        let inside_file = fixture.root.root().join("file.txt");
        fs::write(&inside_file, b"initial\n").unwrap();
        let target = fixture.root.path("file.txt").unwrap();

        let request = fixture.request(Capability::FilesystemRead, Operation::Read, "file.txt");
        let permit = fixture.permit(request);

        let _ = fs::remove_file(&inside_file);
        if create_file_symlink(&outside, &inside_file).is_ok() {
            let res = fixture.executor.read(&permit, &target, fixture.now());
            assert!(
                res.result().is_err(),
                "read must fail closed when file was replaced with symlink to outside"
            );
        }
    }

    #[test]
    fn write_patch_rejects_symlink_destination() {
        let fixture = Fixture::new();
        let outside = fixture.temp.path().join("outside_target.txt");
        fs::write(&outside, b"before\n").unwrap();
        let link_target = fixture.root.root().join("link_target.txt");
        if create_file_symlink(&outside, &link_target).is_ok() {
            let payload = b"malicious write\n";
            let request = fixture
                .request(
                    Capability::FilesystemWrite,
                    Operation::Write,
                    "link_target.txt",
                )
                .with_payload_digest(payload)
                .unwrap();
            let permit = fixture.permit(request);
            let target = WorkspacePath {
                root: fixture.root.root().to_path_buf(),
                relative: PathBuf::from("link_target.txt"),
                source: "link_target.txt".to_owned(),
                absolute: link_target.clone(),
            };
            let res = fixture
                .executor
                .write_patch(&permit, &target, payload, fixture.now());
            assert!(
                res.result().is_err(),
                "write_patch must reject writing to a symlink destination"
            );
            assert_eq!(fs::read(&outside).unwrap(), b"before\n");
        }
    }

    #[test]
    fn search_rejects_symlink_traversal() {
        let fixture = Fixture::new();
        let outside_dir = fixture.temp.path().join("outside_dir");
        fs::create_dir(&outside_dir).unwrap();
        fs::write(
            outside_dir.join("leaked.txt"),
            b"sensitive query_target content",
        )
        .unwrap();

        let link_dir = fixture.root.root().join("symlinked_dir");
        #[cfg(windows)]
        let link_res = std::os::windows::fs::symlink_dir(&outside_dir, &link_dir);
        #[cfg(unix)]
        let link_res = std::os::unix::fs::symlink(&outside_dir, &link_dir);
        #[cfg(not(any(windows, unix)))]
        let link_res = Err(std::io::Error::other("unsupported"));

        if link_res.is_ok() {
            let target = fixture.root.path(".").unwrap();
            let request =
                fixture.request(Capability::FilesystemRead, Operation::Read, "query_target");
            let permit = fixture.permit(request);

            let res = fixture
                .executor
                .search(&permit, &target, "query_target", fixture.now());
            assert!(
                res.result().is_err(),
                "search must reject traversing through symlinks"
            );
        }
    }

    struct Fixture {
        temp: TempDir,
        root: WorkspaceRoot,
        executor: FilesystemExecutor,
    }

    impl Fixture {
        fn new() -> Self {
            let temp = TempDir::new();
            let workspace = temp.path().join("workspace");
            fs::create_dir(&workspace).unwrap();
            fs::write(workspace.join("README.md"), b"fixture\n").unwrap();
            let root = WorkspaceRoot::new(&workspace).unwrap();
            Self {
                temp,
                executor: FilesystemExecutor::for_workspace(root.clone()),
                root,
            }
        }

        fn now(&self) -> Timestamp {
            Timestamp::from_unix_seconds(10)
        }

        fn request(
            &self,
            capability: Capability,
            operation: Operation,
            path: &str,
        ) -> OperationRequest {
            OperationRequest::new(
                ExecutionId::new("execution-1").unwrap(),
                SessionId::new("session-1").unwrap(),
                PrincipalId::new("principal-1").unwrap(),
                crate::test_support::execution_profile("filesystem"),
                GeneId::new("filesystem").unwrap(),
                None,
                capability,
                operation,
                EffectTarget::path(path),
                ResourceScope::workspace("workspace-1"),
            )
            .unwrap()
        }

        fn permit(&self, request: OperationRequest) -> ConsumedPermit {
            let context = PolicyContext::new(1, [request.capability()], []);
            let monitor = ReferenceMonitor::new_with_policy(context.clone(), 60);
            let decision = Parliament::new(1).decide(&request, &context);
            let permit = monitor
                .authorize(request.clone(), decision, self.now())
                .unwrap();
            monitor
                .store()
                .consume(permit, &request, self.now())
                .unwrap()
        }
    }

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            let path = crate::test_support::new_temp_dir("pandora-filesystem-test").unwrap();
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[cfg(unix)]
    fn create_file_symlink(source: &Path, destination: &Path) -> std::io::Result<()> {
        std::os::unix::fs::symlink(source, destination)
    }

    #[cfg(windows)]
    fn create_file_symlink(source: &Path, destination: &Path) -> std::io::Result<()> {
        std::os::windows::fs::symlink_file(source, destination)
    }

    #[cfg(not(any(unix, windows)))]
    fn create_file_symlink(_source: &Path, _destination: &Path) -> std::io::Result<()> {
        Err(std::io::Error::other("symlink test unsupported"))
    }
}
