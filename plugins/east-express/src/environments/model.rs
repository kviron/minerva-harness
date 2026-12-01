use openidea_plugin::Error;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Registry {
    pub environments: Vec<Environment>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Environment {
    pub id: String,
    pub name: String,
    pub workspace_path: PathBuf,
    pub release: Option<Release>,
    pub client_launcher: Option<PathBuf>,
    #[serde(default)]
    pub contours: Vec<Contour>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Release {
    pub version: Option<String>,
    pub binary_version: Option<String>,
    pub binary_source_path: Option<PathBuf>,
    pub svn: Option<SvnSource>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SvnSource {
    pub repository_url: String,
    pub branch_path: String,
    /// Path relative to the SVN repository root.
    pub packages_repository_path: String,
    /// None means use the latest revision.
    pub pinned_revision: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Contour {
    pub id: String,
    pub name: String,
    pub role: ContourRole,
    pub database: Option<Database>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContourRole {
    Main,
    Test,
    Custom,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Database {
    pub id: String,
    pub host: String,
    pub port: u16,
    pub name: String,
}

impl Registry {
    pub(super) fn validate(&self) -> Result<(), Error> {
        fn check<'a>(value: &'a str, seen: &mut HashSet<&'a str>, kind: &str) -> Result<(), Error> {
            if value.trim().is_empty() || !seen.insert(value) {
                return Err(Error::Invalid(format!("Пустой или повторяющийся идентификатор: {kind}")));
            }
            Ok(())
        }

        let mut environments = HashSet::new();
        for environment in &self.environments {
            check(&environment.id, &mut environments, "окружение")?;
            let mut contours = HashSet::new();
            for contour in &environment.contours {
                check(&contour.id, &mut contours, "контур")?;
            }
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
pub struct Process {
    pub name: String,
    pub pid: u32,
    pub session: u32,
    pub window: Option<bool>,
}

/// Validated stop target: only these canonical names may enter a PowerShell command.
pub(super) struct ProcessTarget {
    pid: std::num::NonZeroU32,
    executable: &'static str,
}
impl ProcessTarget {
    pub(super) fn pid(&self) -> u32 {
        self.pid.get()
    }
    pub(super) fn executable(&self) -> &'static str {
        self.executable
    }
    pub fn new(pid: u32, executable: &str) -> Result<Self, Error> {
        let pid =
            std::num::NonZeroU32::new(pid).ok_or_else(|| Error::Invalid("PID должен быть положительным.".into()))?;
        let executable = ["FME", "OEService", "OEExecTask"]
            .into_iter()
            .find(|name| {
                executable.eq_ignore_ascii_case(name) || executable.eq_ignore_ascii_case(&format!("{name}.exe"))
            })
            .ok_or_else(|| Error::Invalid("Можно завершать только процессы Восточного экспресса.".into()))?;
        Ok(Self { pid, executable })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stop_target_rejects_zero_pid_and_command_text() {
        assert!(ProcessTarget::new(0, "FME").is_err());
        assert!(ProcessTarget::new(42, "FME'; Stop-Process").is_err());
        assert_eq!(ProcessTarget::new(42, "fMe.exe").unwrap().executable, "FME");
    }
    #[test]
    fn registry_rejects_duplicate_environment_ids() {
        let registry = Registry {
            environments: vec![
                Environment {
                    id: "same".into(),
                    name: "A".into(),
                    workspace_path: "C:/OE".into(),
                    release: None,
                    client_launcher: None,
                    contours: vec![],
                },
                Environment {
                    id: "same".into(),
                    name: "B".into(),
                    workspace_path: "C:/OE2".into(),
                    release: None,
                    client_launcher: None,
                    contours: vec![],
                },
            ],
        };
        assert!(registry.validate().is_err());
    }
}
