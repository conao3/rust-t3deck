//! The settings file.

use crate::keys::{Keybindings, Os, TIERS};
use crate::tree::{Dimension, Group, GroupKind, Rule, RuleKind, assign, problem};
use async_graphql::{InputObject, SimpleObject};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;

/// Browsers keep the settings and the session of T3 Code per origin, so the port should not change.
pub const DEFAULT_PROXY_PORT: u16 = 4774;

#[derive(Debug, Clone, PartialEq, Eq, SimpleObject, InputObject, Serialize, Deserialize)]
#[graphql(input_name = "PreferencesInput")]
#[serde(rename_all = "kebab-case", default, deny_unknown_fields)]
pub struct Preferences {
    pub show_settled: bool,
    /// Shrink every group column except the last one
    pub compact_rails: bool,
    /// Tiers whose width is the opposite of what `compactRails` asks for
    pub toggled_tiers: Vec<u32>,
    /// The first choice for the port of the deck and the embedded T3 Code, used from the next start
    pub proxy_port: u16,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            show_settled: false,
            compact_rails: false,
            toggled_tiers: Vec::new(),
            proxy_port: DEFAULT_PROXY_PORT,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, SimpleObject, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Config {
    #[graphql(skip)]
    version: u32,
    #[serde(default)]
    pub preferences: Preferences,
    #[serde(default = "default_keybindings")]
    pub keybindings: Keybindings,
    #[serde(default)]
    pub groups: Vec<Group>,
}

fn default_keybindings() -> Keybindings {
    Keybindings::preset(Os::current())
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: VERSION,
            preferences: Preferences::default(),
            keybindings: default_keybindings(),
            groups: Template::Default.groups(),
        }
    }
}

/// `$XDG_CONFIG_HOME/t3deck/config.toml`, or the same below `~/.config`.
pub fn default_path() -> Result<PathBuf, String> {
    let given = |name| {
        let path = std::env::var_os(name).map(PathBuf::from);
        path.filter(|path| path.is_absolute())
    };
    given("XDG_CONFIG_HOME")
        .or_else(|| given("HOME").map(|home| home.join(".config")))
        .map(|base| base.join("t3deck/config.toml"))
        .ok_or_else(|| "HOME is not set; give the settings file with --config".to_string())
}

impl Config {
    /// Without a file, the defaults apply and nothing is written.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
        };
        Self::parse(&text).map_err(|error| format!("{}: {error}", path.display()))
    }

    fn parse(text: &str) -> Result<Self, String> {
        let config: Self = toml::from_str(text).map_err(|error| error.to_string())?;
        if config.version != VERSION {
            return Err(format!(
                "version {} is not supported; this t3deck reads version {VERSION}",
                config.version
            ));
        }
        config.validated().map_err(|problems| problems.join(" "))
    }

    /// The same settings in canonical form, or why they cannot be used.
    pub fn validated(mut self) -> Result<Self, Vec<String>> {
        for group in &mut self.groups {
            group.normalize();
        }
        if let Some(problem) = problem(&self.groups) {
            return Err(vec![problem]);
        }
        self.keybindings = self.keybindings.validated()?;
        let tiers = &mut self.preferences.toggled_tiers;
        tiers.retain(|tier| (1..=TIERS as u32).contains(tier));
        tiers.sort_unstable();
        tiers.dedup();
        Ok(self)
    }

    /// Replaces the file in one step, so that a crash leaves either the old or the new settings.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        // A linked file keeps its link.
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let directory = path.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(directory)?;
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        file.write_all(text.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(&path)?;
        Ok(())
    }

    pub fn move_thread(&mut self, thread: &str, target: Option<String>) {
        self.groups = assign(&self.groups, thread, target);
    }
}

/// A tree to start from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, async_graphql::Enum)]
pub enum Template {
    /// Two tiers: everything, projects, routines and threads by hand
    Default,
    /// Three tiers: work areas, projects and status
    Workspace,
    /// Four tiers: areas, hosts, projects and status
    Deep,
}

impl Template {
    pub const ALL: [Template; 3] = [Template::Default, Template::Workspace, Template::Deep];

    pub fn title(self) -> &'static str {
        match self {
            Template::Default => "2-Tier Default",
            Template::Workspace => "3-Tier Workspace",
            Template::Deep => "4-Tier Deep Deck",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Template::Default => {
                "Everything, one group per project, #routine and a group filled by hand"
            }
            Template::Workspace => "What runs now, projects by status and tagged areas",
            Template::Deep => "Hosts, their projects and the status of each project",
        }
    }

    pub fn groups(self) -> Vec<Group> {
        use Dimension::{Host, Project, Status};
        let all = || Group::auto("all", "All", RuleKind::All, "");
        let focus = || Group::manual("focus", "Focus");
        let unassigned = || Group::auto("unassigned", "Unassigned", RuleKind::Unassigned, "");
        let routine = || Group::auto("routine", "#routine", RuleKind::Tag, "routine");
        let status =
            |id: &str, title: &str, value: &str| Group::auto(id, title, RuleKind::Status, value);
        match self {
            Template::Default => vec![
                all(),
                Group::auto("projects", "Projects", RuleKind::All, "").split(&[Project]),
                routine(),
                focus(),
                unassigned(),
            ],
            Template::Workspace => vec![
                Group::manual("now", "Now").with(vec![
                    status("now-input", "Needs input", "input").split(&[Project]),
                    status("now-working", "Working", "working").split(&[Project]),
                    Group::auto("now-pinned", "Pinned", RuleKind::Pinned, "").split(&[Project]),
                ]),
                Group::auto("projects", "Projects", RuleKind::All, "").split(&[Project, Status]),
                Group::manual("areas", "Areas").with(vec![
                    Group::auto("job", "#job", RuleKind::Tag, "job").split(&[Status]),
                    routine().split(&[Status]),
                ]),
                focus(),
                unassigned(),
            ],
            Template::Deep => vec![
                Group::auto("hosts", "Hosts", RuleKind::All, "").split(&[Host, Project, Status]),
                Group::manual("areas", "Areas").with(vec![
                    Group::auto("job", "#job", RuleKind::Tag, "job").split(&[Project, Status]),
                    routine().split(&[Project, Status]),
                ]),
                all(),
                focus(),
                unassigned(),
            ],
        }
    }
}

impl Group {
    fn auto(id: &str, title: &str, kind: RuleKind, value: &str) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            kind: GroupKind::Auto,
            rule: Some(Rule {
                kind,
                value: value.into(),
            }),
            threads: Vec::new(),
            splits: Vec::new(),
            groups: Vec::new(),
        }
    }

    fn manual(id: &str, title: &str) -> Self {
        Self {
            kind: GroupKind::Manual,
            rule: None,
            ..Self::auto(id, title, RuleKind::All, "")
        }
    }

    fn with(self, groups: Vec<Group>) -> Self {
        Self { groups, ..self }
    }

    fn split(self, splits: &[Dimension]) -> Self {
        Self {
            splits: splits.to_vec(),
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_save() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("new/config.toml");
        assert_eq!(Config::load(&path).unwrap(), Config::default());
        assert!(!path.exists());
        for template in Template::ALL {
            let mut config = Config {
                groups: template.groups(),
                ..Config::default()
            };
            config.preferences.toggled_tiers = vec![2];
            config.move_thread("t", Some("focus".into()));
            config.save(&path).unwrap();
            assert_eq!(Config::load(&path).unwrap(), config);
        }
        let names = std::fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(names, 1, "no temporary file is left");
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_file_stays_a_link() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("real.toml");
        let link = directory.path().join("config.toml");
        Config::default().save(&target).unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let mut config = Config::default();
        config.preferences.compact_rails = true;
        config.save(&link).unwrap();
        assert!(link.is_symlink());
        assert_eq!(Config::load(&target).unwrap(), config);
    }

    #[test]
    fn a_file_can_be_partial_but_not_wrong() {
        let config = Config::parse("version = 1\n[preferences]\nshow-settled = true\n").unwrap();
        assert!(config.preferences.show_settled);
        assert_eq!(config.preferences.proxy_port, DEFAULT_PROXY_PORT);
        assert_eq!(config.keybindings, default_keybindings());
        for text in [
            "",
            "version = 2",
            "version = 1\nunknown = 1",
            "version = 1\n[[groups]]\nid = \"a\"\ntitle = \"\"\nkind = \"manual\"",
        ] {
            assert!(Config::parse(text).is_err(), "{text}");
        }
    }
}
