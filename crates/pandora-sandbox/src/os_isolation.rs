//! Wave 4 (`v4.3.4`): Monotonic Landlock/Seccomp policy, Windows JobObject wrapper,
//! Dirichlet boundary confinement score, parent fail-closed gate, and ephemeral egress gate.

#![forbid(unsafe_code)]

use crate::handle::{verify_directory_in_root, verify_file_handle_in_root};
use crate::job_object::{DEFAULT_ACTIVE_PROCESS_LIMIT, DEFAULT_JOB_MEMORY_LIMIT_BYTES, JobObject};
use crate::outcome::ConfinementOutcome;
use crate::profile::SandboxProfile;
use crate::report::gate;
use std::collections::BTreeSet;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// Feature 31: Linux Landlock + Seccomp-BPF monotonic privilege-drop specification.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LandlockSeccompPolicy {
    pub no_new_privs: bool,
    pub syscall_allowlist_frozen: bool,
    pub readonly_roots: Vec<PathBuf>,
    pub readwrite_roots: Vec<PathBuf>,
}

impl LandlockSeccompPolicy {
    pub fn verify_monotonic_drop(&self) -> Result<(), &'static str> {
        if !self.no_new_privs {
            return Err("PR_SET_NO_NEW_PRIVS must be enabled");
        }
        if !self.syscall_allowlist_frozen {
            return Err("seccomp-bpf allowlist must be frozen");
        }
        if self.readonly_roots.is_empty() && self.readwrite_roots.is_empty() {
            return Err("at least one confined root must be declared");
        }
        Ok(())
    }
}

/// Feature 32: Windows JobObject + Restricted Token confinement policy.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsJobConfinementPolicy {
    pub active_process_limit: u32,
    pub memory_limit_bytes: usize,
    pub restricted_token: bool,
}

impl Default for WindowsJobConfinementPolicy {
    fn default() -> Self {
        Self {
            active_process_limit: DEFAULT_ACTIVE_PROCESS_LIMIT,
            memory_limit_bytes: DEFAULT_JOB_MEMORY_LIMIT_BYTES,
            restricted_token: false,
        }
    }
}

impl WindowsJobConfinementPolicy {
    pub fn instantiate_job(&self) -> io::Result<JobObject> {
        if !self.restricted_token {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "restricted token required for Windows job confinement",
            ));
        }
        JobObject::create_with_limits(self.active_process_limit, self.memory_limit_bytes)
    }
}

/// Feature 33: Open-handle & directory root containment verifier.
pub fn verify_root_containment(
    file: Option<&File>,
    dir: &Path,
    root: &Path,
) -> io::Result<PathBuf> {
    if let Some(f) = file {
        verify_file_handle_in_root(f, root)
    } else {
        verify_directory_in_root(dir, root)
    }
}

/// Feature 35: Dirichlet boundary confinement score (`1.0 - escaped_flux / total_flux`).
/// Zero-flux boundary isolation equals `1.0`.
pub fn dirichlet_confinement_score(boundary_probes: usize, escaped_probes: usize) -> f64 {
    if boundary_probes == 0 {
        return 0.0;
    }
    let escaped = escaped_probes.min(boundary_probes) as f64;
    let total = boundary_probes as f64;
    (1.0 - (escaped / total)).clamp(0.0, 1.0)
}

/// Feature 36: Fail-closed parent gate helper delegating to `report::gate`.
pub fn parent_fail_closed_gate(
    derived: ConfinementOutcome,
    profile: &SandboxProfile,
) -> ConfinementOutcome {
    gate(derived, profile)
}

/// Feature 38: Default-deny ephemeral network egress gate.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EphemeralEgressGate {
    allowed_endpoints: BTreeSet<(String, u16)>,
}

impl EphemeralEgressGate {
    pub fn deny_all() -> Self {
        Self::default()
    }

    pub fn allow(&mut self, host: impl Into<String>, port: u16) {
        self.allowed_endpoints
            .insert((host.into().to_ascii_lowercase(), port));
    }

    pub fn permits(&self, host: &str, port: u16) -> bool {
        self.allowed_endpoints
            .contains(&(host.to_ascii_lowercase(), port))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landlock_dirichlet_and_egress_gate_enforce_fail_closed_bounds() {
        let policy = LandlockSeccompPolicy {
            no_new_privs: true,
            syscall_allowlist_frozen: true,
            readonly_roots: vec![PathBuf::from("/usr")],
            readwrite_roots: vec![],
        };
        assert!(policy.verify_monotonic_drop().is_ok());
        assert_eq!(dirichlet_confinement_score(100, 0), 1.0);
        assert_eq!(dirichlet_confinement_score(100, 25), 0.75);

        let mut gate_net = EphemeralEgressGate::deny_all();
        assert!(!gate_net.permits("example.com", 443));
        gate_net.allow("api.openai.com", 443);
        assert!(gate_net.permits("api.openai.com", 443));
    }

    #[test]
    fn windows_job_policy_requires_restricted_token() {
        let unverified = WindowsJobConfinementPolicy::default();
        assert!(unverified.instantiate_job().is_err());

        let verified = WindowsJobConfinementPolicy {
            restricted_token: true,
            ..WindowsJobConfinementPolicy::default()
        };
        if cfg!(windows) {
            assert!(verified.instantiate_job().is_ok());
        } else {
            assert!(verified.instantiate_job().is_err());
        }
    }
}
