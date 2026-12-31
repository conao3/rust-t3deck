//! The settings file.

use crate::keys::{Keybindings, Os};
use crate::tree::{Folder, MAX_LEVELS, problem};
use async_graphql::{InputObject, SimpleObject};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;

/// The fewest levels: Root, and the folder that is selected there.
const MIN_LEVELS: u8 = 2;

/// Browsers keep the settings and the session of T3 Code per origin, so the port should not change.
pub const DEFAULT_PROXY_PORT: u16 = 4774;

#[derive(Debug, Clone, PartialEq, Eq, SimpleObject, InputObject, Serialize, Deserialize)]
#[graphql(input_name = "PreferencesInput")]
#[serde(rename_all = "kebab-case", default, deny_unknown_fields)]
pub struct Preferences {
    /// The number of columns, from 2 to 8. Folders below the last one stay stored
    pub levels: u8,
    pub show_settled: bool,
    /// Shrink the columns from level 3 up
    pub compact_rails: bool,
    /// Levels whose width is the opposite of what `compactRails` asks for
    pub toggled_levels: Vec<u8>,
    /// The first choice for the port of the deck and the embedded T3 Code, used from the next start
    pub proxy_port: u16,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            levels: MIN_LEVELS,
            show_settled: false,
            compact_rails: false,
            toggled_levels: Vec::new(),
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
    /// The folders in Root. Threads that are in no folder are in Root
    #[serde(default)]
    pub folders: Vec<Folder>,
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
            folders: Vec::new(),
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
        self.folders.iter_mut().for_each(Folder::normalize);
        if let Some(problem) = problem(&self.folders) {
            return Err(vec![problem]);
        }
        let levels = self.preferences.levels;
        if !(MIN_LEVELS..=MAX_LEVELS).contains(&levels) {
            return Err(vec![format!(
                "The sidebar has from {MIN_LEVELS} to {MAX_LEVELS} levels, not {levels}."
            )]);
        }
        self.keybindings = self.keybindings.validated(levels)?;
        let toggled = &mut self.preferences.toggled_levels;
        toggled.retain(|level| (1..=MAX_LEVELS).contains(level));
        toggled.sort_unstable();
        toggled.dedup();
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

    /// The keybindings of the levels that the sidebar has.
    pub fn active_keybindings(&self) -> Keybindings {
        self.keybindings.active(self.preferences.levels)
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
        let mut config = Config {
            folders: vec![Folder {
                id: "a".into(),
                title: "A".into(),
                threads: vec!["t".into()],
                folders: vec![Folder {
                    id: "b".into(),
                    title: "B".into(),
                    threads: vec!["u".into()],
                    folders: vec![],
                }],
            }],
            ..Config::default()
        };
        config.preferences.levels = 3;
        config.preferences.toggled_levels = vec![2];
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
        config.preferences.levels = 2;
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap().folders, config.folders);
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
        assert_eq!(config.preferences.levels, 2);
        assert!(config.folders.is_empty());
        assert_eq!(config.keybindings, default_keybindings());
        for text in [
            "",
            "version = 2",
            "version = 1\nunknown = 1",
            "version = 1\n[preferences]\nlevels = 1",
            "version = 1\n[preferences]\nlevels = 9",
            "version = 1\n[[folders]]\nid = \"a\"\ntitle = \"\"",
        ] {
            assert!(Config::parse(text).is_err(), "{text}");
        }
    }
}
