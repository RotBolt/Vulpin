use super::*;

#[test]
fn remaps_compiler_positions_and_rejects_partial_results() {
    let file = Snapshot {
        common: false,
        path: "T.kt".into(),
        text: "// 🌊\r\nfun test()".into(),
    };
    let files = [file];
    let result = parse(
        "def\t0\t10\t14\ntype\ttest: Int\nwarning\t0\t2\t1\tCheck\ndone\n",
        &files,
    )
    .unwrap();
    let hit = result.definition.unwrap();
    assert_eq!(hit.text, "test");
    assert_eq!(hit.line, 2);
    assert_eq!(result.inferred.as_deref(), Some("test: Int"));
    assert_eq!(result.diagnostics[0].severity, Severity::Warning);
    assert!(parse("error\t1\t1\t1\tBad\ndone", &files).is_err());
    assert!(parse("type\tString\n", &files).is_err());
    let result = parse(
        "symbol\ttest\nuse\t0\t10\t14\nuse\t0\t10\t14\ndone\n",
        &files,
    )
    .unwrap();
    assert_eq!(result.references.hits.len(), 1);
    assert_eq!(result.references.hits[0].text, "test");
    assert_eq!(result.references.hits[0].line, 2);
}

#[test]
fn rejects_invalid_scopes_and_obsolete_work() {
    let p = Project::open(".").unwrap();
    let active = Path::new("Main.kt");
    let cancel = AtomicBool::new(false);
    for dir in ["../outside", "/tmp", "other"] {
        let scope = Scope {
            roots: vec![dir.into()],
            common_roots: None,
            ..Scope::default()
        };
        assert!(
            p.analyze_kotlin::<String>(active, 0, &[], &scope, &cancel)
                .is_err()
        );
    }
    cancel.store(true, Ordering::Release);
    assert_eq!(
        p.analyze_kotlin::<String>(active, 0, &[], &Scope::default(), &cancel)
            .unwrap_err()
            .kind(),
        io::ErrorKind::Interrupted
    );
}

#[test]
fn resolves_overloads_and_live_type_errors_when_k2_installed() {
    if toolchain().is_err() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let p = Project::open(root.path()).unwrap();
    fs::write(
        root.path().join("Fns.kt"),
        "fun label(x: String) = 1\nfun label(x: Int) = \"ok\"\n",
    )
    .unwrap();
    fs::write(root.path().join("Entry.kt"), "val answer = label(\"abc\")").unwrap();
    let live = [("Entry.kt".into(), "val answer: Int = label(42)\n")];
    let result = p
        .analyze_kotlin(
            Path::new("Entry.kt"),
            20,
            &live,
            &Scope::default(),
            &AtomicBool::new(false),
        )
        .unwrap();
    eprintln!("{result:?}");
    assert_eq!(result.sources, 2);
    assert_eq!(result.definition.unwrap().line, 2);
    assert!(result.inferred.unwrap().contains("String"));
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error && d.path == Path::new("Entry.kt"))
    );
    assert_eq!(
        p.read(Path::new("Entry.kt")).unwrap().saved,
        "val answer = label(\"abc\")"
    );
}

#[test]
fn session_updates_only_changed_sources_and_completes_inferred_receiver() {
    if toolchain().is_err() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let project = Project::open(root.path()).unwrap();
    let source = "fun names() = listOf(\"Ridge\")\nval count = names().si\n";
    fs::write(root.path().join("Main.kt"), source).unwrap();
    fs::write(root.path().join("Other.kt"), "val other = 1\n").unwrap();
    let path = Path::new("Main.kt");
    let offset = source.find(".si").unwrap() + 3;
    let mut session = Session::default();
    let cancel = AtomicBool::new(false);
    let scope = Scope::default();
    let first = session
        .inspect::<String>(&project, path, offset, &[], &scope, &cancel)
        .unwrap();
    assert_eq!(first.changed_sources, 2);
    let completion = session
        .complete::<String>(&project, path, offset, &[], &scope, &cancel)
        .unwrap()
        .unwrap();
    assert_eq!(
        completion
            .hits
            .iter()
            .map(|h| h.text.as_str())
            .collect::<Vec<_>>(),
        ["size"]
    );
    assert_eq!(&source[completion.replace], "si");
    let caret = session
        .inspect::<String>(&project, path, 6, &[], &scope, &cancel)
        .unwrap();
    assert!(caret.reused_model);
    assert_eq!(caret.changed_sources, 0);
    let changed = source.replace(".si", ".size");
    let live = [(path.into(), changed.as_str())];
    let refreshed = session
        .inspect(&project, path, offset, &live, &scope, &cancel)
        .unwrap();
    assert_eq!(refreshed.changed_sources, 1);
    assert!(!refreshed.reused_model);
    assert!(refreshed.diagnostics.is_empty(), "{refreshed:?}");
    assert_eq!(project.read(path).unwrap().saved, source);
}

#[test]
fn changing_source_set_roles_invalidates_the_warm_model() {
    if toolchain().is_err() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let project = Project::open(root.path()).unwrap();
    fs::create_dir(root.path().join("contracts")).unwrap();
    fs::write(
        root.path().join("contracts/Platform.kt"),
        "expect fun platform(): String",
    )
    .unwrap();
    let path = Path::new("Main.kt");
    fs::write(
        root.path().join(path),
        "actual fun platform(): String = \"Android\"\nval value = platform()",
    )
    .unwrap();
    let mut scope = Scope::default();
    let mut session = Session::default();
    let cancel = AtomicBool::new(false);
    let initial = session
        .inspect::<String>(&project, path, 60, &[], &scope, &cancel)
        .unwrap();
    assert!(
        initial
            .diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
    );
    scope.common_roots = Some(vec!["contracts".into()]);
    let synced = session
        .inspect::<String>(&project, path, 60, &[], &scope, &cancel)
        .unwrap();
    assert!(!synced.reused_model);
    assert_eq!(synced.changed_sources, 1);
    assert!(synced.diagnostics.is_empty(), "{synced:?}");
    assert_eq!(synced.inferred.as_deref(), Some("platform: String"));
}

#[test]
fn references_and_rename_follow_k2_symbol_identity() {
    if env::var_os("STRAND_K2_TEST").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = Path::new("Main.kt");
    let source = r#"package trails
private fun label(n: Int) = n.toString()
private fun label(n: String) = n
fun show() {
    fun line(s: String) = println(s)
    line(label(3))
    line(label("ridge"))
    val callback: (String) -> Unit = ::line
    callback("line")
}
fun distance() = 3
fun showDistance() = distance()
"#;
    fs::write(dir.path().join(path), source).unwrap();
    fs::write(
        dir.path().join("Other.kt"),
        "package other\nimport trails.distance as trailDistance\nfun label(n: Int) = n\nfun call() = label(trailDistance())\n",
    )
    .unwrap();
    let project = Project::open(dir.path()).unwrap();
    let mut session = Session::default();
    let cancel = AtomicBool::new(false);
    let scope = Scope::default();
    let report = session
        .references::<String>(
            &project,
            path,
            source.find("label(3)").unwrap() + 2,
            &[],
            &scope,
            &cancel,
        )
        .unwrap();
    assert_eq!(report.hits.len(), 1, "{report:?}");
    assert_eq!(report.definition.as_ref().unwrap().line, 2);
    let exported = session
        .references::<String>(
            &project,
            path,
            source.find("fun distance").unwrap() + 6,
            &[],
            &scope,
            &cancel,
        )
        .unwrap();
    assert_eq!(exported.hits.len(), 2, "{exported:?}");
    assert!(
        exported
            .hits
            .iter()
            .any(|hit| hit.path == Path::new("Other.kt") && hit.text == "trailDistance")
    );
    assert!(!exported.can_rename(path));
    let report = session
        .references::<String>(
            &project,
            path,
            source.find("line(s:").unwrap() + 2,
            &[],
            &scope,
            &cancel,
        )
        .unwrap();
    assert_eq!(report.hits.len(), 3, "{report:?}");
    assert!(report.can_rename(path));
    assert!(
        report
            .rename(path, &format!("{source}// return@line"), "showLine")
            .is_err()
    );
    assert!(report.rename(path, source, "callback").is_err());
    let plan = report.rename(path, source, "showLine").unwrap();
    let (range, replacement) = plan.edit();
    let mut changed = source.to_owned();
    changed.replace_range(range, replacement);
    assert!(changed.contains("::showLine"));
    assert!(changed.contains("callback(\"line\")"));
    session
        .verify_rename::<String>(&project, &plan, &[], &scope, &cancel)
        .unwrap();

    let plan = report.rename(path, source, "when").unwrap();
    assert!(
        session
            .verify_rename::<String>(&project, &plan, &[], &scope, &cancel)
            .is_err()
    );
    assert_eq!(fs::read_to_string(dir.path().join(path)).unwrap(), source);
}
