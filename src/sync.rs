//! Explicit sync evaluates trusted Gradle logic and resolves one compile classpath.
//! Keep file discovery separate so opening a project cannot trigger a build.
use crate::{
    Project,
    build::BuildEvent,
    err,
    gradle::{GradleModule, GradleProject},
};
use serde::Deserialize;
use std::{
    collections::HashSet,
    ffi::OsString,
    fs,
    io::{self, Read},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Debug)]
pub struct SyncModel {
    pub project: GradleProject,
    pub variants: Vec<Variant>,
    /// Only the active entry includes resolved dependencies. To switch, pass
    /// the chosen task selector back into sync_gradle.
    pub active: Option<usize>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Variant {
    pub module: String,
    pub name: String,
    /// Fully qualified task selector, unique even across modules.
    pub task: String,
    pub application_id: Option<String>,
    /// AGP's output directory, relative to the workspace.
    pub apk_dir: Option<PathBuf>,
    /// Existing project-relative source directories.
    pub roots: Vec<PathBuf>,
    /// Kotlin roots from source sets shared with other targets.
    pub common_roots: Vec<PathBuf>,
    /// Absolute paths to SDK and dependency files.
    pub classpath: Vec<PathBuf>,
    /// Effective Kotlin JVM bytecode target, when exported by the compilation.
    pub jvm_target: Option<String>,
}

impl Variant {
    pub fn kotlin_scope(&self) -> crate::compiler::Scope {
        crate::compiler::Scope {
            roots: self.roots.clone(),
            common_roots: Some(self.common_roots.clone()),
            classpath: self.classpath.clone(),
            jvm_target: self.jvm_target.clone(),
        }
    }
}

#[derive(Deserialize)]
struct Report {
    name: String,
    modules: Vec<Module>,
    variants: Vec<Variant>,
    selected: Option<String>,
    warnings: Vec<String>,
}

#[derive(Deserialize)]
struct Module {
    path: String,
    dir: PathBuf,
    build_file: Option<PathBuf>,
    source_sets: Vec<String>,
    targets: Vec<String>,
    tasks: Vec<String>,
}

impl Project {
    /// Blocking. Non-zero exit, cancellation, malformed output and stale
    /// selections never produce a partial model.
    pub fn sync_gradle(
        &self,
        selected: Option<&str>,
        cancel: &AtomicBool,
        emit: impl FnMut(BuildEvent),
    ) -> io::Result<SyncModel> {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let scratch = tempfile::Builder::new().prefix("vulpin-sync-").tempdir()?;
        let script = scratch.path().join("model.gradle");
        fs::write(&script, include_str!("sync/model.gradle"))?;
        let mut output = OsString::from("-Dvulpin.sync.dir=");
        output.push(scratch.path());
        let selection = format!("-Dvulpin.sync.task={}", selected.unwrap_or_default());
        let result = self.run_gradle_args(
            &[
                "--no-configuration-cache".as_ref(),
                "--no-configure-on-demand".as_ref(),
                "--no-parallel".as_ref(),
                "--init-script".as_ref(),
                script.as_os_str(),
                &output,
                selection.as_ref(),
                ":vulpinToolingModel".as_ref(),
            ],
            cancel,
            emit,
        )?;
        if result.cancelled || cancel.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if !result.success {
            return Err(err("Gradle sync failed. See Build output."));
        }
        let report = scratch.path().join("model.json");
        if !report.symlink_metadata()?.is_file() {
            return Err(err("Expected a regular Gradle model file"));
        }
        let mut bytes = vec![];
        fs::File::open(report)?
            .take(crate::MAX + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > crate::MAX {
            return Err(err("Gradle model exceeds 8 MiB"));
        }
        let data: Report = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
        data.import(self, selected)
    }
}

// Some output directories do not exist on the first sync. Check every
// existing ancestor and reject parent segments even after the first gap.
fn relative(project: &Project, absolute: &Path) -> Option<PathBuf> {
    let path = absolute.strip_prefix(&project.0).ok()?;
    if !path.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    match project.resolve(path) {
        Ok(_) => Some(path.to_owned()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Some(path.to_owned()),
        Err(_) => None,
    }
}

impl Report {
    fn import(self, root: &Project, requested: Option<&str>) -> io::Result<SyncModel> {
        if self.modules.is_empty() || self.modules.len() > 256 || self.variants.len() > 512 {
            return Err(err("Invalid Gradle model size"));
        }
        if requested.is_some() && requested != self.selected.as_deref() {
            return Err(err("Selected Gradle variant changed. Sync again."));
        }
        let settings = ["settings.gradle", "settings.gradle.kts"]
            .into_iter()
            .map(PathBuf::from)
            .find(|path| root.resolve(path).is_ok_and(|p| p.is_file()));
        let mut model = GradleProject {
            name: self.name,
            settings,
            wrapper: root
                .resolve(Path::new("gradlew"))
                .is_ok_and(|p| p.is_file()),
            modules: vec![],
            warnings: self.warnings,
        };
        let mut variants = vec![];
        let mut seen = HashSet::new();
        for m in self.modules {
            let Some(dir) = relative(root, &m.dir) else {
                model
                    .warnings
                    .push(format!("Skipped external module {}", m.path));
                continue;
            };
            if !seen.insert(m.path.clone()) || m.tasks.len() > 512 + 7 || m.source_sets.len() > 128
            {
                return Err(err("Invalid Gradle module"));
            }
            model.modules.push(GradleModule {
                path: m.path,
                dir,
                build_file: m.build_file.and_then(|p| relative(root, &p)),
                tasks: m.tasks,
                targets: m.targets,
                variants: vec![],
                source_sets: m.source_sets,
            });
        }
        if !model
            .modules
            .iter()
            .any(|m| m.path == ":" && m.dir == Path::new(""))
        {
            return Err(err("Gradle root does not match this project"));
        }
        seen.clear();
        for mut row in self.variants {
            let Some(module) = model.modules.iter_mut().find(|m| m.path == row.module) else {
                continue;
            };
            if !module.tasks.contains(&row.task)
                || !seen.insert(row.task.clone())
                || row.roots.len() > 512
                || row.common_roots.len() > 512
                || row.classpath.len() > 2112
            {
                return Err(err("Invalid Gradle variant"));
            }
            row.apk_dir = row
                .apk_dir
                .and_then(|p| relative(root, &p))
                .filter(|p| p != Path::new(""));
            let count = row.roots.len();
            row.roots = row
                .roots
                .into_iter()
                .filter_map(|p| relative(root, &p))
                .filter(|p| !p.as_os_str().is_empty() && root.0.join(p).is_dir())
                .collect();
            if row.roots.len() != count {
                model.warnings.push(format!(
                    "Skipped unsafe or missing source directories for {}",
                    row.task
                ));
            }
            row.common_roots = row
                .common_roots
                .into_iter()
                .filter_map(|p| relative(root, &p))
                .filter(|p| row.roots.contains(p))
                .collect();
            row.classpath
                .retain(|p| p.is_absolute() && (p.is_file() || p.is_dir()));
            module.variants.push(row.name.clone());
            variants.push(row);
        }
        let active = self
            .selected
            .map(|key| {
                variants
                    .iter()
                    .position(|v| v.task == key)
                    .ok_or_else(|| err("Selected Gradle variant is unavailable"))
            })
            .transpose()?;
        if active.is_none() && !variants.is_empty() {
            return Err(err("Gradle did not select a variant"));
        }
        Ok(SyncModel {
            project: model,
            variants,
            active,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_mismatched_selection_paths_and_cancelled_sync() {
        let temp = tempfile::tempdir().unwrap();
        let p = Project::open(temp.path()).unwrap();
        assert!(relative(&p, &p.0.join("../out")).is_none());
        assert!(relative(&p, &p.0.join("new/../out")).is_none());
        std::os::unix::fs::symlink("/tmp", p.0.join("link")).unwrap();
        assert!(relative(&p, &p.0.join("link/file")).is_none());
        let report = Report {
            name: "test".into(),
            modules: vec![Module {
                path: ":".into(),
                dir: p.0.clone(),
                build_file: None,
                source_sets: vec![],
                targets: vec![],
                tasks: vec![],
            }],
            variants: vec![],
            selected: None,
            warnings: vec![],
        };
        assert!(report.import(&p, Some(":app:assembleMissing")).is_err());
        assert_eq!(
            p.sync_gradle(None, &AtomicBool::new(true), |_| {})
                .unwrap_err()
                .kind(),
            io::ErrorKind::Interrupted
        );
    }

    #[test]
    fn compose_preview_navigation() {
        // Opt in with a disposable copy of examples/compose-preview.
        let Some(root) = std::env::var_os("VULPIN_COMPOSE_NAV_TEST") else {
            return;
        };
        let project = Project::open(root).unwrap();
        let cancel = AtomicBool::new(false);
        let path = Path::new("src/main/kotlin/trails/TrailCard.kt");
        let source = project.read(path).unwrap().saved;
        let factory = source.find("fun previewContent").unwrap();
        let call = factory + source[factory..].find("TrailCard()").unwrap();
        let model = project
            .sync_gradle(None, &cancel, |event| eprintln!("{event:?}"))
            .unwrap();
        let variant = &model.variants[model.active.unwrap()];
        assert_eq!(variant.jvm_target.as_deref(), Some("17"));
        let mut session = crate::compiler::Session::default();
        let scope = variant.kotlin_scope();
        for (offset, expected_type) in [
            (factory + 6, "previewContent: () -> Unit"),
            (call + 2, "Unit"),
        ] {
            let analysis = session
                .inspect::<String>(&project, path, offset, &[], &scope, &cancel)
                .unwrap();
            eprintln!("{analysis:?}");
            assert!(
                analysis
                    .inferred
                    .unwrap_or_default()
                    .contains(expected_type)
            );
            assert!(
                !analysis
                    .diagnostics
                    .iter()
                    .any(|d| d.severity == crate::build::Severity::Error)
            );
            if offset > call {
                let definition = analysis.definition.unwrap();
                assert_eq!(definition.path, path);
                assert_eq!(
                    definition.range.start,
                    source.find("fun TrailCard").unwrap() + 4
                );
            }
        }
    }

    #[test]
    fn android_flavors_and_compiler_scope() {
        // Opt in with a disposable copy of examples/trails. Sync executes its build logic.
        let Some(root) = std::env::var_os("VULPIN_TRAILS_TEST") else {
            return;
        };
        let p = Project::open(root).unwrap();
        let cancel = AtomicBool::new(false);
        for (name, flavor, inactive) in
            [("demoDebug", "demo", "full"), ("fullDebug", "full", "demo")]
        {
            let task = format!(":app:assemble{}{}", name[..1].to_uppercase(), &name[1..]);
            let model = p
                .sync_gradle(Some(&task), &cancel, |e| eprintln!("{e:?}"))
                .unwrap();
            let active = &model.variants[model.active.unwrap()];
            eprintln!("{active:?}");
            assert_eq!(active.name, name);
            assert_eq!(
                active.application_id.as_deref(),
                Some(format!("org.example.trails.{flavor}").as_str())
            );
            assert!(
                active
                    .roots
                    .iter()
                    .any(|r| r.starts_with(format!("app/src/{flavor}")))
            );
            assert!(
                !active
                    .roots
                    .iter()
                    .any(|r| r.starts_with(format!("app/src/{inactive}")))
            );
            assert!(
                active
                    .roots
                    .iter()
                    .any(|r| r.starts_with("shared/src/commonMain"))
            );
            assert!(
                active
                    .common_roots
                    .iter()
                    .any(|p| p == Path::new("shared/src/contracts"))
            );
            assert!(
                active
                    .roots
                    .iter()
                    .any(|p| p.starts_with("shared/src/androidMain"))
            );
            assert!(
                !active
                    .roots
                    .iter()
                    .any(|p| p.starts_with("shared/src/jvmMain"))
            );
            assert!(
                model
                    .variants
                    .iter()
                    .any(|v| v.task == ":shared:compileAndroidMain")
            );
            assert!(active.classpath.iter().any(|p| p.ends_with("android.jar")));
            let path = Path::new("app/src/main/kotlin/org/example/trails/MainActivity.kt");
            let source = p.read(path).unwrap().saved;
            let offset = source.find("trailLabel(trail)").unwrap() + 4;
            let scope = active.kotlin_scope();
            let res = p
                .analyze_kotlin::<String>(path, offset, &[], &scope, &cancel)
                .unwrap();
            eprintln!("{res:?}");
            assert!(res.inferred.unwrap().contains("String"));
            assert!(
                res.definition
                    .unwrap()
                    .path
                    .starts_with("shared/src/commonMain")
            );
            assert!(
                !res.diagnostics
                    .iter()
                    .any(|d| d.severity == crate::build::Severity::Error)
            );

            let platform_offset = source.find("line(platformLabel()").unwrap() + 8;
            let platform = p
                .analyze_kotlin::<String>(path, platform_offset, &[], &scope, &cancel)
                .unwrap();
            eprintln!("Android call: {platform:?}");
            assert_eq!(platform.inferred.as_deref(), Some("platformLabel: String"));
            assert!(
                platform
                    .definition
                    .unwrap()
                    .path
                    .starts_with("shared/src/androidMain")
            );
        }
        let android = p
            .sync_gradle(Some(":shared:compileAndroidMain"), &cancel, |_| {})
            .unwrap();
        let library = &android.variants[android.active.unwrap()];
        assert_eq!(library.application_id, None);
        assert!(library.classpath.iter().any(|p| p.ends_with("android.jar")));
        assert!(library.roots.iter().all(|p| p.starts_with("shared/src")));
        let model = p
            .sync_gradle(Some(":shared:compileKotlinJvm"), &cancel, |_| {})
            .unwrap();
        let jvm = &model.variants[model.active.unwrap()];
        assert!(!jvm.classpath.iter().any(|p| p.ends_with("android.jar")));
        assert!(
            !jvm.roots
                .iter()
                .any(|p| p.starts_with("shared/src/androidMain"))
        );
        assert!(
            jvm.common_roots
                .iter()
                .any(|p| p == Path::new("shared/src/contracts"))
        );
        let path = Path::new("shared/src/jvmMain/kotlin/trails/Main.kt");
        let source = p.read(path).unwrap().saved;
        let analysis = p
            .analyze_kotlin::<String>(
                path,
                source.find("platformLabel").unwrap() + 2,
                &[],
                &jvm.kotlin_scope(),
                &cancel,
            )
            .unwrap();
        eprintln!("JVM call: {analysis:?}");
        assert_eq!(analysis.inferred.as_deref(), Some("platformLabel: String"));
        assert!(
            analysis
                .definition
                .unwrap()
                .path
                .starts_with("shared/src/jvmMain")
        );
        assert!(analysis.diagnostics.is_empty());
    }
}
