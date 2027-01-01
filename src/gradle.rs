//! Read-only Gradle hints. Never evaluate build logic during discovery.
//! Call on a worker thread. Only a Gradle invocation can confirm the model.
use crate::{Project, err};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

const MODULES: usize = 256;
const SCRIPT_BYTES: u64 = 256 * 1024;
const TOTAL_BYTES: u64 = 4 * 1024 * 1024;
const ITEMS: usize = 128;

#[derive(Clone, Debug)]
pub struct GradleProject {
    pub name: String,
    pub settings: Option<PathBuf>,
    /// Regular gradlew file inside the project. Execution must recheck it.
    pub wrapper: bool,
    pub modules: Vec<GradleModule>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct GradleModule {
    /// Gradle path, including the leading colon. Root comes first.
    pub path: String,
    pub dir: PathBuf,
    pub build_file: Option<PathBuf>,
    pub targets: Vec<String>,
    pub source_sets: Vec<String>,
    pub variants: Vec<String>,
    /// Suggested task selectors, scoped to this module except at the root.
    pub tasks: Vec<String>,
}

impl Project {
    #[cfg(all(unix, feature = "desktop"))]
    pub(crate) fn declares_root_gradle_task(&self, name: &str) -> bool {
        let Ok(Some(script)) = self.script(Path::new(""), "build") else {
            return false;
        };
        if !self
            .resolve(&script)
            .and_then(|path| path.metadata())
            .is_ok_and(|meta| meta.len() <= SCRIPT_BYTES)
        {
            return false;
        }
        let Ok(file) = self.read(&script) else {
            return false;
        };
        let mut root = GradleModule {
            path: ":".into(),
            ..Default::default()
        };
        root.suggest(&tokens(&file.saved));
        root.tasks.iter().any(|task| task == name)
    }

    pub fn discover_gradle(&self) -> io::Result<Option<GradleProject>> {
        let root = Path::new("");
        let settings = self.script(root, "settings")?;
        let build = self.script(root, "build")?;
        if settings.is_none() && build.is_none() {
            return Ok(None);
        }
        let mut model = GradleProject {
            name: self
                .0
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into(),
            settings: settings.clone(),
            wrapper: self
                .resolve(Path::new("gradlew"))
                .is_ok_and(|p| p.is_file()),
            modules: Vec::new(),
            warnings: Vec::new(),
        };
        let mut remaining = TOTAL_BYTES;
        let mut paths = BTreeMap::new();
        if let Some(file) = settings
            && let Some(text) = model.read_script(self, &file, &mut remaining)
        {
            paths = model.settings_paths(&tokens(&text));
        }
        model.add_module(self, ":".into(), root.into(), build, &mut remaining);
        for (path, dir) in paths {
            let Some(dir) = dir else {
                model.warn(format!("Unsupported directory mapping for {path}"));
                continue;
            };
            if !self.resolve(&dir).is_ok_and(|d| d.is_dir()) {
                model.warn(format!("Missing or unsafe directory for {path}"));
                continue;
            }
            match self.script(&dir, "build") {
                Ok(file) => model.add_module(self, path, dir, file, &mut remaining),
                Err(e) => model.warn(format!("Skipped {path} ({e})")),
            }
        }
        Ok(Some(model))
    }

    fn script(&self, dir: &Path, stem: &str) -> io::Result<Option<PathBuf>> {
        for suffix in ["gradle", "gradle.kts"] {
            let path = dir.join(format!("{stem}.{suffix}"));
            match self.resolve(&path) {
                Ok(file) if file.is_file() => return Ok(Some(path)),
                Ok(_) => return Err(err("Expected a regular Gradle script")),
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }
}

impl GradleProject {
    fn warn(&mut self, message: String) {
        if self.warnings.len() < 16 && !self.warnings.contains(&message) {
            self.warnings.push(message);
        }
    }

    fn read_script(
        &mut self,
        project: &Project,
        path: &Path,
        remaining: &mut u64,
    ) -> Option<String> {
        let read = || -> io::Result<_> {
            let size = project.resolve(path)?.metadata()?.len();
            if size > SCRIPT_BYTES || size > *remaining {
                return Err(err("discovery size limit"));
            }
            project.read(path)
        };
        match read() {
            Ok(file) => {
                *remaining = remaining.saturating_sub(file.saved.len() as u64);
                Some(file.saved)
            }
            Err(error) => {
                self.warn(format!("Skipped {} ({error})", path.display()));
                None
            }
        }
    }

    fn add_module(
        &mut self,
        project: &Project,
        path: String,
        dir: PathBuf,
        build_file: Option<PathBuf>,
        remaining: &mut u64,
    ) {
        let mut module = GradleModule {
            path,
            dir,
            build_file,
            ..Default::default()
        };
        if let Ok(src) = project.resolve(&module.dir.join("src"))
            && let Ok(entries) = fs::read_dir(src)
        {
            for entry in entries.take(ITEMS + 1).flatten() {
                if entry.file_type().is_ok_and(|kind| kind.is_dir())
                    && let Ok(name) = entry.file_name().into_string()
                    && valid_name(&name)
                {
                    module.source_sets.push(name);
                }
            }
            module.source_sets.sort();
        }
        let text = module
            .build_file
            .as_deref()
            .and_then(|file| self.read_script(project, file, remaining))
            .unwrap_or_default();
        module.suggest(&tokens(&text));
        self.modules.push(module);
    }

    fn settings_paths(&mut self, tokens: &[Token<'_>]) -> BTreeMap<String, Option<PathBuf>> {
        let mut paths = BTreeMap::new();
        let mut mapped = BTreeMap::new();
        for i in 0..tokens.len() {
            match &tokens[i..] {
                [Id("rootProject"), P('.'), Id("name"), P('='), Lit(name), ..]
                    if valid_name(name) =>
                {
                    self.name = (*name).into();
                }
                [Id("include"), rest @ ..] => {
                    let mut args = rest.strip_prefix(&[P('(')]).unwrap_or(rest);
                    loop {
                        if let [Lit(name), tail @ ..] = args
                            && let Some(path) = gradle_path(name)
                        {
                            if paths.len() == MODULES {
                                self.warn("Module discovery limit reached".into());
                                break;
                            }
                            paths.insert(
                                path,
                                Some(name.trim_start_matches(':').split(':').collect()),
                            );
                            let Some(next) = tail.strip_prefix(&[P(',')]) else {
                                break;
                            };
                            if next.starts_with(&[P(')')]) {
                                break;
                            }
                            args = next;
                        } else {
                            self.warn("Skipped dynamic or unsupported include".into());
                            break;
                        }
                    }
                }
                [
                    Id("project"),
                    P('('),
                    Lit(name),
                    P(')'),
                    P('.'),
                    Id("projectDir"),
                    P('='),
                    rhs @ ..,
                ] if let Some(path) = gradle_path(name)
                    && mapped.len() < MODULES =>
                {
                    let rhs = rhs.strip_prefix(&[Id("new")]).unwrap_or(rhs);
                    let dir = match rhs {
                        [Id("file"), P('('), Lit(dir), P(')'), ..]
                        | [
                            Id("File"),
                            P('('),
                            Id("rootDir" | "settingsDir"),
                            P(','),
                            Lit(dir),
                            P(')'),
                            ..,
                        ] if !dir.is_empty() && dir.len() <= 512 => Some(PathBuf::from(dir)),
                        _ => None,
                    };
                    mapped.insert(path, dir);
                }
                [Id("includeBuild" | "includeFlat"), ..] => {
                    self.warn("Nested or external builds skipped".into())
                }
                _ => {}
            }
        }
        for (path, dir) in &mut paths {
            if let Some(mapping) = mapped.remove(path) {
                *dir = mapping;
            }
        }
        paths
    }
}

fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 120
        && !matches!(s, "." | "..")
        && s.chars().all(|c| c.is_alphanumeric() || "._-".contains(c))
}

fn gradle_path(s: &str) -> Option<String> {
    let name = s.strip_prefix(':').unwrap_or(s);
    (name.len() <= 256 && name.split(':').all(valid_name)).then(|| format!(":{name}"))
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum Token<'a> {
    Id(&'a str),
    Lit(&'a str),
    P(char),
    Dynamic,
}
use Token::*;

// Keep literals separate from code so comments and task descriptions cannot
// masquerade as includes. Skip interpolated strings instead of evaluating them.
fn tokens(mut text: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    while let Some(c) = text.chars().next() {
        if text.starts_with("//") {
            text = text.split_once('\n').map_or("", |(_, rest)| rest);
        } else if text.starts_with("/*") {
            let mut depth = 1;
            text = &text[2..];
            while !text.is_empty() && depth > 0 {
                if let Some(tail) = text.strip_prefix("/*") {
                    depth += 1;
                    text = tail;
                } else if let Some(tail) = text.strip_prefix("*/") {
                    depth -= 1;
                    text = tail;
                } else {
                    text = &text[text.chars().next().unwrap().len_utf8()..];
                }
            }
        } else if matches!(c, '"' | '\'') {
            let width = if text.starts_with("\"\"\"") || text.starts_with("'''") {
                3
            } else {
                1
            };
            let (quote, body) = text.split_at(width);
            text = body;
            let mut token = Dynamic;
            while !text.is_empty() {
                if let Some(rest) = text.strip_prefix(quote) {
                    let value = &body[..body.len() - text.len()];
                    if !value.contains(['$', '\\', '\n']) {
                        token = Lit(value);
                    }
                    text = rest;
                    break;
                }
                if width == 1 && text.starts_with('\\') {
                    text = &text[1..];
                }
                text = &text[text.chars().next().map_or(0, char::len_utf8)..];
            }
            tokens.push(token);
        } else if c.is_alphanumeric() || c == '_' {
            let end = text
                .find(|ch: char| !ch.is_alphanumeric() && ch != '_')
                .unwrap_or(text.len());
            tokens.push(Id(&text[..end]));
            text = &text[end..];
        } else {
            if !c.is_whitespace() {
                tokens.push(P(c))
            }
            text = &text[c.len_utf8()..];
        }
    }
    tokens
}

impl GradleModule {
    fn suggest(&mut self, tokens: &[Token<'_>]) {
        let mut targets = BTreeSet::new();
        let mut tasks = BTreeSet::new();
        let mut types = BTreeSet::new();
        let mut flavors = BTreeSet::new();
        let mut sources = BTreeSet::new();
        let mut scopes = vec![];
        let mut kmp = false;
        let mut kmp_android = false;
        for i in 0..tokens.len() {
            let current = &tokens[i..];
            let name = match current {
                [
                    Id(name),
                    P('.'),
                    Id("dependencies" | "kotlin" | "resources"),
                    ..,
                ] if scopes.last() == Some(&"sourceSets") => Some(*name),
                [Id(_), P('{'), ..] if i > 0 && tokens[i - 1] == P('.') => None,
                [Id(name), P('{'), ..]
                | [Id("val"), Id(name), Id("by"), ..]
                | [
                    Id("create" | "register" | "named" | "getByName" | "maybeCreate"),
                    P('('),
                    Lit(name),
                    ..,
                ] => Some(*name),
                _ => None,
            };
            if let Some(name) = name.filter(|s| valid_name(s)) {
                match scopes.last() {
                    Some(&"buildTypes") if types.len() < ITEMS => {
                        types.insert(name);
                    }
                    Some(&"productFlavors") if flavors.len() < ITEMS => {
                        flavors.insert(name);
                    }
                    Some(&"sourceSets") if sources.len() < ITEMS => {
                        sources.insert(name);
                    }
                    _ => {}
                }
            }
            match current {
                [P('{'), ..] => scopes.push(match i.checked_sub(1).map(|n| tokens[n]) {
                    Some(Id(name)) => name,
                    _ => "",
                }),
                [P('}'), ..] => {
                    scopes.pop();
                }
                [Id("android" | "androidLibrary"), P('{'), ..] => {
                    targets.insert("android");
                }
                [Id("id" | "kotlin"), tail @ ..] => {
                    let tail = tail.strip_prefix(&[P('(')]).unwrap_or(tail);
                    if let [Lit(plugin), rest @ ..] = tail {
                        let rest = rest.strip_prefix(&[P(')')]).unwrap_or(rest);
                        if rest.starts_with(&[Id("apply"), Id("false")]) {
                            continue;
                        }
                        match *plugin {
                            "org.jetbrains.kotlin.multiplatform" | "multiplatform" => kmp = true,
                            "org.jetbrains.kotlin.jvm" | "kotlin" | "jvm" => {
                                targets.insert("jvm");
                            }
                            "android" | "org.jetbrains.kotlin.android" => {
                                targets.insert("android");
                            }
                            "com.android.kotlin.multiplatform.library" => {
                                kmp_android = true;
                                targets.insert("android");
                            }
                            x if x.starts_with("com.android.") => {
                                targets.insert("android");
                            }
                            _ => {}
                        }
                    }
                }
                [Id("androidTarget" | "android"), P('('), ..] => {
                    targets.insert("android");
                }
                [
                    Id(
                        target @ ("jvm" | "ios" | "iosArm64" | "iosX64" | "iosSimulatorArm64"
                        | "macosArm64" | "macosX64" | "linuxX64" | "linuxArm64"
                        | "mingwX64" | "js" | "wasmJs" | "wasmWasi"),
                    ),
                    P('(' | '{'),
                    ..,
                ] => {
                    targets.insert(*target);
                }
                [Id("tasks"), P('.'), Id("register" | "create"), args @ ..] => {
                    let args = match args {
                        [P('<'), Id(_), P('>'), rest @ ..] => rest,
                        _ => args,
                    };
                    if let [P('('), Lit(task), ..] = args
                        && valid_name(task)
                        && tasks.len() < ITEMS
                    {
                        tasks.insert(*task);
                    }
                }
                [Id("task"), Id(task), ..] | [Id("task"), P('('), Lit(task), ..]
                    if valid_name(task) && tasks.len() < ITEMS =>
                {
                    tasks.insert(*task);
                }
                _ => {}
            }
        }
        self.source_sets
            .extend(sources.into_iter().map(String::from));
        self.source_sets.sort();
        self.source_sets.dedup();
        self.targets
            .extend(targets.iter().copied().map(String::from));
        let mut suggestions = vec!["build", "test", "check", "tasks"];
        if kmp_android {
            suggestions.push("compileAndroidMain");
        } else if targets.contains("android") {
            types.extend(["debug", "release"]);
            for kind in types {
                if flavors.is_empty() {
                    self.variants.push(kind.into());
                } else {
                    for flavor in flavors.iter().take(ITEMS - self.variants.len()) {
                        self.variants.push(format!("{flavor}{}", title(kind)));
                    }
                }
            }
            suggestions.push("assemble");
        }
        if kmp || self.source_sets.iter().any(|s| s == "commonMain") {
            suggestions.push("allTests");
            if targets.contains("jvm") {
                suggestions.push("compileKotlinJvm");
                suggestions.push("jvmTest");
            }
        }
        let prefix = if self.path == ":" {
            String::new()
        } else {
            format!("{}:", self.path)
        };
        for name in suggestions {
            tasks.remove(name);
            self.tasks.push(format!("{prefix}{name}"));
        }
        for variant in &self.variants {
            let name = format!("assemble{}", title(variant));
            tasks.remove(name.as_str());
            self.tasks.push(format!("{prefix}{name}"));
        }
        self.tasks
            .extend(tasks.into_iter().map(|task| format!("{prefix}{task}")));
    }
}

fn title(name: &str) -> String {
    let mut chars = name.chars();
    format!("{}{}", chars.next().unwrap().to_uppercase(), chars.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn fixture(check: impl FnOnce(&Project)) {
        let dir = std::env::temp_dir().join(format!(
            "vulpin-gradle-{}-{}",
            std::process::id(),
            crate::TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        check(&Project::open(&dir).unwrap());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn kotlin_dsl_nested_and_remapped_modules() {
        fixture(|p| {
            fs::write(
                p.0.join("settings.gradle.kts"),
                r#"
                rootProject.name = "Sample"
                /* include(":comment") /* nested */ */
                println("include(\":string\")")
                include(
                    ":app", // include(":no")
                    "lib:shared",
                )
                project(":lib:shared").projectDir = file("features/core")
            "#,
            )
            .unwrap();
            fs::write(
                p.0.join("build.gradle.kts"),
                r#"plugins { id("com.android.application") apply false }"#,
            )
            .unwrap();
            fs::write(p.0.join("gradlew"), "touch ran").unwrap();
            fs::create_dir_all(p.0.join("app/src/main")).unwrap();
            fs::write(p.0.join("app/build.gradle.kts"), r#"
                plugins { id("com.android.application") }
                android {
                    buildTypes { getByName("release") { isMinifyEnabled = true }; create("staging") }
                    productFlavors { create("demo"); create("full") }
                }
                tasks.register<Exec>("lintSample") {}
            "#).unwrap();
            fs::create_dir_all(p.0.join("features/core/src/commonMain")).unwrap();
            fs::write(
                p.0.join("features/core/build.gradle.kts"),
                r#"
                plugins { kotlin("multiplatform") }
                kotlin {
                    jvm()
                    iosArm64()
                    iosSimulatorArm64()
                    sourceSets { val commonMain by getting; commonTest.dependencies { implementation(kotlin("test")) } }
                }
            "#,
            )
            .unwrap();
            let model = p.discover_gradle().unwrap().unwrap();
            assert!(model.wrapper && !p.0.join("ran").exists());
            assert_eq!(model.name, "Sample");
            assert!(model.warnings.is_empty(), "{:?}", model.warnings);
            assert_eq!(model.modules.len(), 3);
            assert!(model.modules[0].targets.is_empty());
            let app = &model.modules[1];
            assert_eq!(app.targets, ["android"]);
            assert_eq!(app.source_sets, ["main"]);
            assert_eq!(app.variants.len(), 6);
            assert!(app.tasks.contains(&":app:assembleDemoDebug".into()));
            assert!(app.tasks.contains(&":app:lintSample".into()));
            let shared = &model.modules[2];
            assert_eq!(shared.path, ":lib:shared");
            assert_eq!(shared.dir, Path::new("features/core"));
            assert_eq!(shared.targets, ["iosArm64", "iosSimulatorArm64", "jvm"]);
            assert_eq!(shared.source_sets, ["commonMain", "commonTest"]);
            assert!(shared.tasks.contains(&":lib:shared:jvmTest".into()));
        });
    }

    #[test]
    fn android_kmp_hint_does_not_invent_build_types() {
        fixture(|p| {
            fs::write(
                p.0.join("build.gradle.kts"),
                r#"plugins {
                    kotlin("multiplatform")
                    id("com.android.kotlin.multiplatform.library")
                }
                kotlin { jvm(); android { compileSdk = 36 } }
                "#,
            )
            .unwrap();
            let model = p.discover_gradle().unwrap().unwrap();
            let root = &model.modules[0];
            assert_eq!(root.targets, ["android", "jvm"]);
            assert!(root.variants.is_empty());
            assert!(root.tasks.iter().any(|task| task == "compileAndroidMain"));
            assert!(!root.tasks.iter().any(|task| task == "assembleDebug"));
        });
    }

    #[test]
    fn groovy_and_root_only() {
        fixture(|p| {
            assert!(p.discover_gradle().unwrap().is_none());
            fs::write(
                p.0.join("build.gradle"),
                "task hello {}\ntasks.register('slow') {}",
            )
            .unwrap();
            let model = p.discover_gradle().unwrap().unwrap();
            assert!(model.settings.is_none() && !model.wrapper);
            assert_eq!(
                model.modules[0].tasks,
                ["build", "test", "check", "tasks", "hello", "slow"]
            );
            fs::write(
                p.0.join("settings.gradle"),
                r#"
                include ':api', 'lib:store'
                project(':api').projectDir = new File(settingsDir, 'backend')
            "#,
            )
            .unwrap();
            fs::create_dir(p.0.join("backend")).unwrap();
            fs::create_dir_all(p.0.join("lib/store")).unwrap();
            fs::write(
                p.0.join("backend/build.gradle"),
                "plugins { id 'org.jetbrains.kotlin.jvm' }",
            )
            .unwrap();
            let model = p.discover_gradle().unwrap().unwrap();
            assert_eq!(model.modules[1].targets, ["jvm"]);
            assert_eq!(model.modules[2].dir, Path::new("lib/store"));
        });
    }

    #[test]
    fn dynamic_and_escaping_modules_are_skipped() {
        fixture(|p| {
            fs::write(
                p.0.join("settings.gradle.kts"),
                r#"
                include(":link", ":outside", ":dynamic")
                project(":outside").projectDir = file("../")
                project(":dynamic").projectDir = file(directory)
                include(":invalid/$path")
                includeBuild("other")
            "#,
            )
            .unwrap();
            fs::create_dir(p.0.join("dynamic")).unwrap();
            #[cfg(unix)]
            std::os::unix::fs::symlink(&p.0, p.0.join("link")).unwrap();
            let model = p.discover_gradle().unwrap().unwrap();
            assert_eq!(model.modules.len(), 1);
            assert_eq!(model.warnings.len(), 5);
        });
    }

    #[test]
    fn oversized_scripts_and_many_includes_are_bounded() {
        fixture(|p| {
            let settings: String = (0..500)
                .map(|i| format!("include(':missing{i}')\n"))
                .collect();
            fs::write(p.0.join("settings.gradle"), settings).unwrap();
            fs::write(
                p.0.join("build.gradle"),
                "a".repeat(SCRIPT_BYTES as usize + 1),
            )
            .unwrap();
            let model = p.discover_gradle().unwrap().unwrap();
            assert_eq!(model.warnings.len(), 16);
            assert!(
                model
                    .warnings
                    .iter()
                    .any(|w| w.contains("Module discovery limit"))
            );
            assert!(model.warnings.iter().any(|w| w.contains("size limit")));
        });
    }
}
