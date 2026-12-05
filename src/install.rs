// Copyright (c) 2026 Generative Bionics S.R.L.
// SPDX-License-Identifier: BSD-3-Clause

//! Narrow only the in-memory environment references. Keep the full package pool,
//! including source build/host records, so Pixi can build selected source packages.
use crate::state::Selection;
use miette::{Context, IntoDiagnostic};
use pixi_core::{
    UpdateLockFileOptions, Workspace,
    environment::{InstallFilter, LockFileUsage},
    lock_file::{InstallSubset, ReinstallPackages, UpdateMode, resolve_lock_platform_for},
};
use rattler_conda_types::PrefixRecord;
use rattler_lock::{CondaPackageData, LockFile, LockedPackage, SourceIdentifier};
use std::{collections::BTreeSet, path::Path};

fn selector(package: &LockedPackage) -> (String, String) {
    match package {
        LockedPackage::Conda(CondaPackageData::Binary(data)) => {
            ("conda".into(), data.location.as_str().into())
        }
        LockedPackage::Conda(CondaPackageData::Source(data)) => (
            "conda_source".into(),
            SourceIdentifier::from_source_data(data).to_string(),
        ),
        LockedPackage::Pypi(data) => (
            "pypi".into(),
            data.location()
                .given()
                .unwrap_or_else(|| data.location().inner().as_str())
                .into(),
        ),
    }
}

/// Packages installed outside the current lock are also protected by default.
/// Add inventory-only records to the in-memory view, then explicitly skip them
/// so Pixi never tries to download or update these records.
fn protect_inventory(
    lock: &LockFile,
    name: &str,
    platform_name: &str,
    prefix: &Path,
    base: &Path,
) -> miette::Result<(LockFile, Vec<String>)> {
    let environment = lock
        .environment(name)
        .ok_or_else(|| miette::miette!("missing locked environment {name}"))?;
    let platform = lock
        .platform(platform_name)
        .ok_or_else(|| miette::miette!("missing locked platform {platform_name}"))?;
    let known: Selection = environment
        .packages(platform)
        .into_iter()
        .flatten()
        .map(|p| p.name().to_string())
        .collect();
    let mut protected = Vec::new();
    let mut builder = LockFile::builder()
        .with_platforms(vec![rattler_lock::PlatformData {
            name: platform.name().clone(),
            subdir: platform.subdir(),
            virtual_packages: platform.virtual_packages().to_vec(),
        }])
        .into_diagnostic()?;
    for path in crate::entries(&prefix.join("conda-meta"))? {
        if !path.extension().is_some_and(|ext| ext == "json") {
            continue;
        }
        let record: PrefixRecord =
            serde_json::from_reader(std::fs::File::open(&path).into_diagnostic()?)
                .into_diagnostic()?;
        let package_name = record
            .repodata_record
            .package_record
            .name
            .as_normalized()
            .to_string();
        if !known.contains(&package_name) {
            protected.push(package_name);
            builder
                .add_conda_package(name, platform_name, record.repodata_record.into())
                .into_diagnostic()?;
        }
    }
    let inventory = builder.finish();
    let mut document: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(&lock.render_to_string().into_diagnostic()?).into_diagnostic()?;
    let extra: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(&inventory.render_to_string().into_diagnostic()?)
            .into_diagnostic()?;
    let mut additions = extra["packages"].as_sequence().cloned().unwrap_or_default();
    for mut package in crate::installed(prefix)? {
        package.name = crate::normalize_python_name(&package.name);
        if package.kind != "pypi" || known.contains(&package.name) {
            continue;
        }
        protected.push(package.name.clone());
        // Inventory entries are always explicitly skipped. The local path is
        // descriptive only and is never built, downloaded or installed.
        additions.push(
            serde_yaml_ng::to_value(serde_json::json!({
                "pypi": prefix.join(".subset-protected").join(&package.name).to_string_lossy(),
                "name": package.name, "version": package.version,
            }))
            .into_diagnostic()?,
        );
    }
    if protected.is_empty() {
        return Ok((lock.clone(), protected));
    }
    for record in additions {
        let key = ["conda", "pypi"]
            .into_iter()
            .find(|key| record[*key].as_str().is_some())
            .ok_or_else(|| miette::miette!("unsupported inventory record"))?;
        let reference = serde_yaml_ng::to_value(std::collections::BTreeMap::from([(
            key,
            record[key].as_str().unwrap(),
        )]))
        .into_diagnostic()?;
        let references = document["environments"][name]["packages"][platform_name]
            .as_sequence_mut()
            .ok_or_else(|| miette::miette!("missing locked inventory row"))?;
        references.push(reference);
        let pool = document["packages"]
            .as_sequence_mut()
            .ok_or_else(|| miette::miette!("missing locked package pool"))?;
        if !pool.iter().any(|existing| existing[key] == record[key]) {
            pool.push(record);
        }
    }
    let rendered = serde_yaml_ng::to_string(&document).into_diagnostic()?;
    Ok((
        LockFile::from_str_with_base_directory(&rendered, Some(base)).into_diagnostic()?,
        protected,
    ))
}

pub fn narrow(
    lock: &LockFile,
    name: &str,
    platform_name: &str,
    roots: &Selection,
    base: &Path,
) -> miette::Result<LockFile> {
    let filter = InstallFilter::new().target_packages(roots.iter().cloned().collect::<Vec<_>>());
    narrow_filtered(lock, name, platform_name, &filter, base)
}

fn narrow_filtered(
    lock: &LockFile,
    name: &str,
    platform_name: &str,
    filter: &InstallFilter,
    base: &Path,
) -> miette::Result<LockFile> {
    let environment = lock.environment(name).ok_or_else(|| {
        miette::miette!("environment {name} missing from lock file; run `pixi lock`")
    })?;
    let platform = lock
        .platform(platform_name)
        .ok_or_else(|| miette::miette!("platform {platform_name} missing from lock file"))?;
    let packages: Vec<_> = environment
        .packages(platform)
        .ok_or_else(|| {
            miette::miette!("environment {name} has no locked {platform_name} platform")
        })?
        .collect();
    // Upstream treats empty --only as full installation, so handle it explicitly.
    let retained: BTreeSet<_> = if filter.target_packages.is_empty() {
        BTreeSet::new()
    } else {
        InstallSubset::new(
            &filter.skip_with_deps,
            &filter.skip_direct,
            &filter.target_packages,
        )
        .filter(Some(packages.iter().copied()))
        .into_diagnostic()?
        .install
        .into_iter()
        .map(selector)
        .collect()
    };
    let mut document: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(&lock.render_to_string().into_diagnostic()?).into_diagnostic()?;
    let references = document["environments"][name]["packages"][platform_name]
        .as_sequence_mut()
        .ok_or_else(|| miette::miette!("unsupported lock serialization"))?;
    references.retain(|reference| {
        retained
            .iter()
            .any(|(kind, id)| reference[kind.as_str()].as_str() == Some(id.as_str()))
    });
    let rendered = serde_yaml_ng::to_string(&document).into_diagnostic()?;
    LockFile::from_str_with_base_directory(&rendered, Some(base)).into_diagnostic()
}

#[derive(Debug, Clone)]
pub struct Options {
    pub prune: bool,
    pub platform: Option<pixi_manifest::PixiPlatformName>,
    pub lock_usage: LockFileUsage,
    pub only: Vec<String>,
    pub skip: Vec<String>,
    pub skip_with_deps: Vec<String>,
}

pub async fn install(
    workspace: &Workspace,
    environment_name: &str,
    roots: &Selection,
    options: &Options,
) -> miette::Result<()> {
    let prune = options.prune;
    tracing::debug!(environment_name, ?roots, prune, "materializing subset");
    let environment =
        workspace.environment_from_name_or_env_var(Some(environment_name.to_string()))?;
    if !workspace.lock_file_path().is_file() {
        miette::bail!(
            "no pixi.lock; run `pixi lock` first. Subset operations never write the workspace lock file"
        );
    }
    // Frozen loads the full resolution and initializes Pixi's installer without
    // invoking the solver or writing/upgrading the workspace lock file.
    let (mut data, _) = workspace
        .update_lock_file(
            None,
            UpdateLockFileOptions {
                lock_file_usage: options.lock_usage,
                no_install: true,
                ..Default::default()
            },
        )
        .await?;
    data.set_explicit_target_platform(options.platform.clone());
    let selection = data
        .resolve_platform(
            &environment,
            pixi_core::workspace::platform_selection::PrefixPolicy::Replace,
            UpdateMode::Revalidate,
        )
        .await?;
    let platform = selection.platform();
    let locked_platform = resolve_lock_platform_for(&data.lock_file, platform)
        .ok_or_else(|| miette::miette!("no locked platform matches {}", platform.name()))?;
    let platform_name = locked_platform.name().to_string();
    // Upstream's PyPI filter inserts the Python interpreter implicitly, but
    // does not traverse its conda dependencies unless Python is also a root.
    let mut targets = roots.clone();
    if !roots.is_empty() {
        let roots: Vec<_> = roots.iter().cloned().collect();
        let closure = InstallSubset::new(&[], &[], &roots)
            .filter(
                data.lock_file
                    .environment(environment_name)
                    .and_then(|e| e.packages(locked_platform).map(Vec::from_iter)),
            )
            .into_diagnostic()?;
        if closure.install.iter().any(|p| p.as_pypi().is_some()) {
            targets.insert("python".into());
        }
    }
    if roots.is_empty() && !prune && environment.dir().join("conda-meta").is_dir() {
        // An empty additive installation preserves the existing prefix.
        return Ok(());
    }
    // Always narrow runtime references before creating the prefix. Pixi's
    // installer fingerprint covers the unfiltered conda records, so --only
    // against a full view can incorrectly reuse a previous partial install.
    let subset = narrow(
        &data.lock_file,
        environment_name,
        &platform_name,
        &targets,
        workspace.root(),
    )?;
    let allowed: Selection = subset
        .environment(environment_name)
        .unwrap()
        .packages(subset.platform(&platform_name).unwrap())
        .into_iter()
        .flatten()
        .map(|p| p.name().to_string())
        .collect();
    let only: Selection = options.only.iter().cloned().collect();
    if !only.is_subset(&allowed) {
        miette::bail!("--only must stay within the selected subset and its dependencies");
    }
    if !only.is_empty() {
        targets = only;
        let roots: Vec<_> = targets.iter().cloned().collect();
        let e = data.lock_file.environment(environment_name).unwrap();
        let closure = InstallSubset::new(&[], &[], &roots)
            .filter(e.packages(data.lock_file.platform(&platform_name).unwrap()))
            .into_diagnostic()?;
        if closure.install.iter().any(|p| p.as_pypi().is_some()) {
            targets.insert("python".into());
        }
    }
    let requested = InstallFilter::new()
        .target_packages(targets.into_iter().collect::<Vec<_>>())
        .skip_direct(options.skip.clone())
        .skip_with_deps(options.skip_with_deps.clone());
    data.lock_file = narrow_filtered(
        &data.lock_file,
        environment_name,
        &platform_name,
        &requested,
        workspace.root(),
    )?;
    let filter = if prune {
        InstallFilter::default()
    } else {
        // Union the selected locked closure with actual installed inventory.
        // Inventory records are ignored for updates/removal, and ensure the
        // prefix fingerprint changes when the selected closure expands.
        let (protected_lock, protected_names) = protect_inventory(
            &data.lock_file,
            environment_name,
            &platform_name,
            &environment.dir(),
            workspace.root(),
        )?;
        data.lock_file = protected_lock;
        InstallFilter::new().skip_direct(protected_names)
    };
    data.prefix(
        &environment,
        &selection,
        UpdateMode::Revalidate,
        &ReinstallPackages::default(),
        &filter,
    )
    .await
    .wrap_err("installing subset")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn names(lock: &LockFile, env: &str, platform: &str) -> Selection {
        lock.environment(env)
            .unwrap()
            .packages(lock.platform(platform).unwrap())
            .unwrap()
            .map(|p| p.name().to_string())
            .collect()
    }
    fn graph() -> LockFile {
        LockFile::from_str_with_base_directory(include_str!("../tests/fixtures/graph.lock"), None)
            .unwrap()
    }
    #[test]
    fn shared_dependencies_survive_exclusion_of_an_explicit_root() {
        let original = graph();
        let roots = ["planner".into(), "perception".into()].into();
        let subset = narrow(&original, "default", "linux-64", &roots, Path::new("/")).unwrap();
        assert_eq!(
            names(&subset, "default", "linux-64"),
            ["planner".into(), "perception".into(), "math".into()].into()
        );
        let roots = ["planner".into()].into();
        let subset = narrow(&original, "default", "linux-64", &roots, Path::new("/")).unwrap();
        assert_eq!(
            names(&subset, "default", "linux-64"),
            ["planner".into(), "math".into()].into()
        );
        assert_eq!(
            names(&subset, "other", "linux-64"),
            names(&original, "other", "linux-64")
        );
    }
    #[test]
    fn empty_selection_is_really_empty_and_unknown_roots_fail() {
        let original = graph();
        let subset = narrow(
            &original,
            "default",
            "linux-64",
            &Selection::new(),
            Path::new("/"),
        )
        .unwrap();
        assert!(names(&subset, "default", "linux-64").is_empty());
        assert!(
            narrow(
                &original,
                "default",
                "linux-64",
                &["typo".into()].into(),
                Path::new("/")
            )
            .is_err()
        );
    }
    #[test]
    fn source_build_records_and_other_platforms_are_preserved() {
        let original = LockFile::from_str_with_base_directory(
            include_str!("../tests/fixtures/source.lock"),
            None,
        )
        .unwrap();
        let subset = narrow(
            &original,
            "default",
            "linux-64",
            &["root".into()].into(),
            Path::new("/"),
        )
        .unwrap();
        assert!(names(&subset, "default", "linux-64").contains("root"));
        assert!(names(&subset, "default", "linux-64").contains("depend"));
        assert_eq!(
            names(&subset, "default", "osx-arm64"),
            names(&original, "default", "osx-arm64")
        );
        // Build and host handles must remain resolvable, including packages
        // which are not selected in the run environment.
        assert_eq!(subset.packages().len(), original.packages().len());
        assert_eq!(subset.packages(), original.packages());
    }

    #[test]
    fn python_distributions_outside_the_lock_are_protected_without_becoming_roots() {
        let prefix = tempfile::tempdir().unwrap();
        let dist = prefix
            .path()
            .join("lib/python3.14/site-packages/extra_pkg-1.0.dist-info");
        std::fs::create_dir_all(&dist).unwrap();
        std::fs::write(dist.join("METADATA"), "Name: Extra_Pkg\nVersion: 1.0\n").unwrap();
        let (lock, protected) = protect_inventory(
            &graph(),
            "default",
            "linux-64",
            prefix.path(),
            prefix.path(),
        )
        .unwrap();
        assert_eq!(protected, ["extra-pkg"]);
        assert!(names(&lock, "default", "linux-64").contains("extra-pkg"));
        let environment = lock.environment("default").unwrap();
        let filtered = InstallSubset::new(&[], &protected, &[])
            .filter(environment.packages(lock.platform("linux-64").unwrap()))
            .unwrap();
        assert!(!filtered.install.iter().any(|p| p.name() == "extra-pkg"));
        assert!(filtered.ignore.iter().any(|p| p.name() == "extra-pkg"));
    }
}
