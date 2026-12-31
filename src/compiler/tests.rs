use super::*;

#[test]
fn remaps_compiler_positions_and_rejects_partial_results() {
    let file = Snapshot {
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
