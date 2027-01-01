use super::*;
use std::{fs, os::unix::fs::symlink};

fn fixture(script: &str) -> (tempfile::TempDir, Project) {
    let d = tempfile::tempdir().unwrap();
    let p = Project::open(d.path()).unwrap();
    fs::write(p.0.join("settings.gradle.kts"), "").unwrap();
    fs::write(p.0.join("Hello World.kt"), "λ\n🚲x\n").unwrap();
    let wrapper = p.0.join("gradlew");
    fs::write(&wrapper, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    (d, p)
}

#[test]
fn merged_streams_exit_code_and_utf16_locations() {
    let (_dir, p) = fixture(
        r#"
echo "$5"
echo "e: file://$PWD/Hello%20World.kt:2:3 Mismatch" >&2
exit 7"#,
    );
    let mut events = vec![];
    let r = p
        .run_gradle(":lib:build", &AtomicBool::new(false), |e| events.push(e))
        .unwrap();
    assert_eq!(r.code, Some(7));
    assert!(!r.success && !r.cancelled);
    assert!(matches!(&events[0], BuildEvent::Line(t) if t==":lib:build"));
    let BuildEvent::Diagnostic(d) = &events[1] else {
        panic!("{events:?}")
    };
    assert_eq!(d.severity, Severity::Error);
    assert_eq!(d.path, Path::new("Hello World.kt"));
    assert_eq!(d.offset("λ\n🚲x\n"), Some(7));
    assert_eq!(d.offset("λ\n🚲"), Some(7));
    assert_eq!(d.offset("λ\n"), None);
    assert_eq!(d.offset("λ\n中🚲"), None);
}

#[test]
fn parses_legacy_warnings_and_rejects_external_locations() {
    let (_dir, p) = fixture("exit 1");
    let warning = diagnostic::parse(&p, "w: Hello World.kt: (2, 1): Old API").unwrap();
    assert_eq!(warning.severity, Severity::Warning);
    assert_eq!(warning.message, "Old API");
    assert_eq!(
        diagnostic::parse(&p, "Build file 'settings.gradle.kts' line: 3")
            .unwrap()
            .line,
        3
    );
    symlink("Hello World.kt", p.0.join("link.kt")).unwrap();
    for line in [
        "e: ../Main.kt:1:1 Bad",
        "e: link.kt:2:3 Bad",
        "e: file://host/a.kt:2:3 Error",
        "e: /etc/hosts:1:1 hi",
    ] {
        assert!(diagnostic::parse(&p, line).is_none());
    }
}

#[test]
fn refuses_flags_symlinks_and_missing_root() {
    let (_dir, p) = fixture("touch started");
    let run = |task| p.run_gradle(task, &AtomicBool::new(false), |_| {});
    for task in [
        "--version",
        ":app:-I",
        "build test",
        "a;ls",
        "../run",
        "a::b",
    ] {
        assert!(run(task).is_err());
    }
    fs::rename(p.0.join("gradlew"), p.0.join("other")).unwrap();
    symlink("other", p.0.join("gradlew")).unwrap();
    assert!(run("test").is_err());
    fs::remove_file(p.0.join("settings.gradle.kts")).unwrap();
    assert!(run("build").is_err());
    assert!(!p.0.join("started").exists());
}

#[test]
fn preview_uses_vulpin_tasks_and_preserves_older_projects() {
    let (_dir, p) = fixture("printf '%s\\n' \"$5\" \"$6\"; exit 1");
    for (registration, brand) in [
        (
            "tasks.register<JavaExec>(\"vulpinComposePreview\") {}",
            "vulpin",
        ),
        ("tasks.register('strandComposePreview') {}", "strand"),
    ] {
        fs::write(p.0.join("build.gradle.kts"), registration).unwrap();
        let mut lines = Vec::new();
        p.render_compose_preview(&AtomicBool::new(false), |event| {
            if let BuildEvent::Line(line) = event {
                lines.push(line);
            }
        })
        .unwrap();
        assert!(lines[0].starts_with(&format!("-D{brand}.preview.output=")));
        assert_eq!(lines[1], format!(":{brand}ComposePreview"));
    }
}

#[test]
fn cancels_after_first_line_then_restarts() {
    let (_dir, p) = fixture("echo started; if [ \"$5\" = long ]; then sleep 5; fi");
    let stop = AtomicBool::new(false);
    let r = p
        .run_gradle("long", &stop, |_| stop.store(true, Ordering::Relaxed))
        .unwrap();
    assert!(r.cancelled && !r.success);
    stop.store(false, Ordering::Relaxed);
    assert!(p.run_gradle("short", &stop, |_| {}).unwrap().success);
}

#[test]
fn bounds_partial_lines_and_normalizes_carriage_returns() {
    let (_dir, p) = fixture("");
    let mut out = Output::default();
    let mut lines = vec![];
    let mut record = |e| {
        if let BuildEvent::Line(line) = e {
            lines.push(line)
        }
    };
    out.push(&vec![b'a'; LINE_LIMIT * 3], &p, &mut record);
    out.push(b"\r\nlast", &p, &mut record);
    out.flush(&p, &mut record);
    assert_eq!(lines.len(), 2);
    assert!(lines[0].ends_with('…'));
    assert_eq!(lines[1], "last");
}
