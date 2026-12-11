// Copyright (c) 2026 Generative Bionics S.R.L.
// SPDX-License-Identifier: BSD-3-Clause

use miette::{Context, IntoDiagnostic};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::Path,
};

pub type Selection = BTreeSet<String>;

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Environment {
    /// Written as `subset-packages`; the earlier `packages` key is still read.
    #[serde(rename = "subset-packages", alias = "packages")]
    pub packages: Selection,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub version: u32,
    #[serde(default)]
    pub environments: BTreeMap<String, Environment>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            version: 1,
            environments: BTreeMap::new(),
        }
    }
}

impl State {
    pub fn load(path: &Path) -> miette::Result<Self> {
        let contents = match fs::read_to_string(path) {
            Ok(contents) => contents,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => {
                return Err(e)
                    .into_diagnostic()
                    .wrap_err_with(|| format!("reading {}", path.display()));
            }
        };
        let state: Self = toml::from_str(&contents)
            .into_diagnostic()
            .wrap_err_with(|| format!("parsing {}", path.display()))?;
        if state.version != 1 {
            miette::bail!(
                "unsupported subset state version {} in {}",
                state.version,
                path.display()
            );
        }
        Ok(state)
    }

    /// Read the workspace default subsets from `[tool.pixi-subset]` of the
    /// manifest (pixi.toml or pyproject.toml). The manifest is never written.
    pub fn defaults(manifest: &Path) -> miette::Result<Self> {
        #[derive(Deserialize)]
        struct Manifest {
            #[serde(default)]
            tool: Tool,
        }
        #[derive(Default, Deserialize)]
        struct Tool {
            #[serde(rename = "pixi-subset")]
            subset: Option<Defaults>,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Defaults {
            #[serde(default)]
            environments: BTreeMap<String, DefaultEnvironment>,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct DefaultEnvironment {
            #[serde(rename = "default-subset-packages")]
            packages: Selection,
        }
        let legacy = manifest.with_file_name("pixi-subset.toml");
        if legacy.exists() {
            miette::bail!(
                "{} is no longer read; move each [environments.<NAME>] packages list to [tool.pixi-subset.environments.<NAME>] default-subset-packages in {} and delete it",
                legacy.display(),
                manifest.display()
            );
        }
        let contents = fs::read_to_string(manifest)
            .into_diagnostic()
            .wrap_err_with(|| format!("reading {}", manifest.display()))?;
        let parsed: Manifest = toml::from_str(&contents)
            .into_diagnostic()
            .wrap_err_with(|| format!("parsing [tool.pixi-subset] in {}", manifest.display()))?;
        Ok(Self {
            version: 1,
            environments: parsed
                .tool
                .subset
                .map(|d| d.environments)
                .unwrap_or_default()
                .into_iter()
                .map(|(name, e)| {
                    (
                        name,
                        Environment {
                            packages: e.packages,
                        },
                    )
                })
                .collect(),
        })
    }

    #[cfg(test)]
    pub fn selection(&self, environment: &str, fallback: &Selection) -> Selection {
        self.environments
            .get(environment)
            .map(|e| e.packages.clone())
            .unwrap_or_else(|| fallback.clone())
    }

    /// Persist atomically, including on Windows; callers hold the workspace lock.
    pub fn save(&self, path: &Path) -> miette::Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(path.parent().expect("state has parent"))
            .into_diagnostic()?;
        file.write_all(toml::to_string_pretty(self).into_diagnostic()?.as_bytes())
            .into_diagnostic()?;
        file.as_file().sync_all().into_diagnostic()?;
        file.persist(path).into_diagnostic()?;
        Ok(())
    }
}

/// `available` is every package of the environment: declared dependencies and,
/// when a lock file exists, their locked transitive dependencies.
pub fn validate(selection: &Selection, available: &Selection) -> miette::Result<()> {
    let missing: Vec<_> = selection.difference(available).cloned().collect();
    if !missing.is_empty() {
        miette::bail!(
            "packages not part of this environment on this platform: {}. Use `exclude <PACKAGES>` or `reset` to repair a stale subset",
            missing.join(", ")
        );
    }
    Ok(())
}

/// The explicit packages of the subset of `environment`. A local override must
/// name available packages (checked by the caller with `validate`). The default
/// subset of the manifest is shared by every platform, so its names that are not
/// available here are skipped and returned for a warning.
pub fn resolve(
    state: &State,
    defaults: &State,
    environment: &str,
    declared: &Selection,
    available: &Selection,
) -> (Selection, Vec<String>) {
    if let Some(local) = state.environments.get(environment) {
        return (canonical(&local.packages, available), Vec::new());
    }
    let Some(default) = defaults.environments.get(environment) else {
        return (declared.clone(), Vec::new());
    };
    let (kept, skipped): (Selection, Selection) = canonical(&default.packages, available)
        .into_iter()
        .partition(|name| available.contains(name));
    (kept, skipped.into_iter().collect())
}

pub fn warn_skipped(skipped: &[String], environment: &str) {
    if !skipped.is_empty() {
        eprintln!(
            "pixi-subset: warning: skipping default subset packages that are not part of environment {environment} on this platform: {}",
            skipped.join(", ")
        );
    }
}

pub fn canonical(selection: &Selection, declared: &Selection) -> Selection {
    selection
        .iter()
        .map(|name| {
            if declared.contains(name) {
                return name.clone();
            }
            let lower = name.to_ascii_lowercase();
            if declared.contains(&lower) {
                return lower;
            }
            let python = crate::normalize_python_name(name);
            if declared.contains(&python) {
                python
            } else {
                name.clone()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn names(names: &[&str]) -> Selection {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn empty_override_is_distinct_from_reset_and_other_environments_survive() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("subset.toml");
        let mut state = State::default();
        state
            .environments
            .insert("dev".into(), Environment::default());
        state.environments.insert(
            "other".into(),
            Environment {
                packages: names(&["gui"]),
            },
        );
        state.save(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("subset-packages = [\"gui\"]"), "{text}");
        let legacy = dir.path().join("legacy.toml");
        fs::write(
            &legacy,
            "version = 1\n[environments.dev]\npackages = [\"gui\"]\n",
        )
        .unwrap();
        assert_eq!(
            State::load(&legacy)
                .unwrap()
                .selection("dev", &Selection::new()),
            names(&["gui"])
        );
        let mut loaded = State::load(&path).unwrap();
        assert!(loaded.selection("dev", &names(&["planner"])).is_empty());
        loaded.environments.remove("dev");
        assert_eq!(
            loaded.selection("dev", &names(&["planner"])),
            names(&["planner"])
        );
        assert_eq!(
            loaded.selection("other", &Selection::new()),
            names(&["gui"])
        );
    }

    #[test]
    fn invalid_state_is_never_silently_reset() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("subset.toml");
        for text in ["version = 2", "not toml", "version = 1\ntypo = true"] {
            fs::write(&path, text).unwrap();
            assert!(State::load(&path).is_err());
        }
    }
    #[test]
    fn defaults_come_from_the_manifest_tool_table() {
        let dir = tempfile::tempdir().unwrap();
        let manifest = dir.path().join("pixi.toml");
        fs::write(&manifest, "[workspace]\nname = \"demo\"\n").unwrap();
        assert!(State::defaults(&manifest).unwrap().environments.is_empty());
        fs::write(
            &manifest,
            "[workspace]\nname = \"demo\"\n[tool.other]\nx = 1\n[tool.pixi-subset.environments.dev]\ndefault-subset-packages = [\"planner\"]\n",
        )
        .unwrap();
        let defaults = State::defaults(&manifest).unwrap();
        assert_eq!(
            defaults.selection("dev", &Selection::new()),
            names(&["planner"])
        );
        assert_eq!(
            defaults.selection("default", &names(&["gui"])),
            names(&["gui"])
        );
        fs::write(&manifest, "[tool.pixi-subset]\ntypo = true\n").unwrap();
        assert!(State::defaults(&manifest).is_err());
        fs::write(
            &manifest,
            "[tool.pixi-subset.environments.dev]\npackages = []\n",
        )
        .unwrap();
        assert!(State::defaults(&manifest).is_err());
        fs::write(&manifest, "").unwrap();
        fs::write(dir.path().join("pixi-subset.toml"), "version = 1\n").unwrap();
        assert!(State::defaults(&manifest).is_err());
    }

    #[test]
    fn default_subset_skips_unavailable_names_but_local_subset_keeps_them() {
        let declared = names(&["planner", "gui"]);
        let available = names(&["planner", "gui", "math"]);
        let mut defaults = State::default();
        defaults.environments.insert(
            "dev".into(),
            Environment {
                packages: names(&["Math", "windows-only"]),
            },
        );
        let mut state = State::default();
        // No configuration at all: every declared package.
        assert_eq!(
            resolve(&state, &defaults, "other", &declared, &available),
            (declared.clone(), vec![])
        );
        // Default subset: transitive names are fine, unavailable ones are skipped.
        assert_eq!(
            resolve(&state, &defaults, "dev", &declared, &available),
            (names(&["math"]), vec!["windows-only".to_string()])
        );
        // Local subset: kept as is, so that validation reports stale names.
        state.environments.insert(
            "dev".into(),
            Environment {
                packages: names(&["math", "gone"]),
            },
        );
        let (local, skipped) = resolve(&state, &defaults, "dev", &declared, &available);
        assert_eq!(local, names(&["math", "gone"]));
        assert!(skipped.is_empty() && validate(&local, &available).is_err());
    }

    #[test]
    fn snapshot_does_not_follow_new_declarations_and_names_are_canonicalized() {
        let snapshot = names(&["planner"]);
        let mut state = State::default();
        state.environments.insert(
            "dev".into(),
            Environment {
                packages: snapshot.clone(),
            },
        );
        let expanded = names(&["planner", "gui"]);
        assert_eq!(state.selection("dev", &expanded), snapshot);
        assert_eq!(
            canonical(
                &names(&["Py_YAML", "PLANNER"]),
                &names(&["py-yaml", "planner"])
            ),
            names(&["py-yaml", "planner"])
        );
        assert!(validate(&names(&["deleted"]), &expanded).is_err());
    }
}
