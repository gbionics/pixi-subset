// Copyright (c) 2026 Generative Bionics S.R.L.
// SPDX-License-Identifier: BSD-3-Clause
//! Read-only lock traversal and prefix inventory using published Rattler APIs.
use crate::state::Selection;
use miette::{Context, IntoDiagnostic};
use rattler_conda_types::MatchSpec;
use rattler_lock::{LockFile, LockedPackage};
use std::{collections::BTreeMap, path::Path};

pub struct Graph {
    pub packages: BTreeMap<String, LockedPackage>,
    pub pypi_edges: BTreeMap<String, Selection>,
}
impl Graph {
    pub fn load(path: &Path, environment: &str, platform: &str) -> miette::Result<Self> {
        let lock = LockFile::from_path(path).into_diagnostic().wrap_err(
            "reading pixi.lock without modifying it; run `pixi lock` separately if needed",
        )?;
        let env = lock
            .environment(environment)
            .ok_or_else(|| miette::miette!("missing locked environment {environment}"))?;
        let platform = lock
            .platform(platform)
            .ok_or_else(|| miette::miette!("missing locked platform {platform}"))?;
        let packages = env.packages(platform).ok_or_else(|| {
            miette::miette!(
                "environment {environment} is not locked for {}",
                platform.name()
            )
        })?;
        let mut records = BTreeMap::new();
        for package in packages {
            if records
                .insert(package.name().to_string(), package.clone())
                .is_some()
            {
                miette::bail!(
                    "ambiguous Conda/PyPI name {} in locked environment {environment}",
                    package.name()
                );
            }
        }
        Ok(Self {
            packages: records,
            pypi_edges: BTreeMap::new(),
        })
    }
    pub fn dependencies(&self, name: &str) -> miette::Result<Selection> {
        match self.packages.get(name) {
            Some(LockedPackage::Conda(data)) => data
                .depends()
                .iter()
                .map(|spec| {
                    let parsed: MatchSpec = spec
                        .parse()
                        .into_diagnostic()
                        .wrap_err_with(|| format!("reading dependency {spec} of {name}"))?;
                    parsed
                        .name
                        .as_exact()
                        .map(|name| name.as_normalized().to_owned())
                        .ok_or_else(|| {
                            miette::miette!("dependency {spec} does not have an exact package name")
                        })
                })
                .filter_map(|result| match result {
                    Ok(name) if name.starts_with("__") => None,
                    other => Some(other),
                })
                .collect(),
            Some(LockedPackage::Pypi(_)) => {
                let mut dependencies = self.pypi_edges.get(name).cloned().ok_or_else(|| {
                    miette::miette!(
                        "native marker-aware tree export did not describe PyPI package {name}"
                    )
                })?;
                if !self.packages.contains_key("python") {
                    miette::bail!("PyPI package {name} has no locked Python interpreter to verify");
                }
                dependencies.insert("python".into());
                Ok(dependencies)
            }
            None => Err(miette::miette!(
                "package {name} is absent from this locked environment/platform"
            )),
        }
    }
    pub fn closure(
        &self,
        roots: &Selection,
        skip: &Selection,
        hard_skip: &Selection,
    ) -> miette::Result<Selection> {
        let mut pending: Vec<_> = roots.iter().cloned().collect();
        let mut seen = Selection::new();
        let mut result = Selection::new();
        while let Some(name) = pending.pop() {
            if !seen.insert(name.clone()) || hard_skip.contains(&name) {
                continue;
            }
            pending.extend(self.dependencies(&name)?);
            if !skip.contains(&name) {
                result.insert(name);
            }
        }
        Ok(result)
    }
    pub fn names(&self) -> Selection {
        self.packages.keys().cloned().collect()
    }
    pub fn is_pypi(&self, name: &str) -> bool {
        matches!(self.packages.get(name), Some(LockedPackage::Pypi(_)))
    }
}

/// Lock-side name of a package described by native list/tree JSON. Native Pixi
/// prints PyPI names as written (utils3d_moge); the lock normalizes them.
pub fn json_name(node: &serde_json::Value) -> Option<String> {
    let name = node["name"].as_str()?;
    Some(if node["kind"] == "pypi" {
        crate::normalize_python_name(name)
    } else {
        name.to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn native_pypi_names_are_normalized_like_the_lock() {
        let pypi = json!({"name": "Utils3d_MoGe", "kind": "pypi"});
        assert_eq!(json_name(&pypi).unwrap(), "utils3d-moge");
        // Conda names keep their underscores.
        let conda = json!({"name": "binutils_impl_linux-64", "kind": "conda"});
        assert_eq!(json_name(&conda).unwrap(), "binutils_impl_linux-64");
        assert!(json_name(&json!({})).is_none());
    }
}
