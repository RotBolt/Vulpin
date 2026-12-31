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
            classpath: vec![],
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
