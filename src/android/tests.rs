use super::*;
use std::{fs, os::unix::fs::symlink};

#[test]
fn installed_launcher_can_use_a_different_namespace_but_not_another_package() {
    let id = "org.example.trails.demo";
    for class in ["org.example.trails.MainActivity", ".Main", ".Outer$Nested"] {
        let component = format!("{id}/{class}");
        let output = format!("priority=0 isDefault=false\n{component}\n");
        assert_eq!(launcher(&output, id).unwrap(), component);
    }
    for bad in [
        "No activity found",
        "org.example.trails/.Main",
        "org.example.trails.demo/.Bad';echo",
        "org.example.trails.demo/",
    ] {
        assert!(launcher(bad, id).is_err());
    }
}

#[test]
fn selection_excludes_physical_devices_offline_transports_and_injected_names() {
    let listing = "List of devices attached
        3D121942 device usb:1-2 transport_id:1
        emulator-5554 offline transport_id:2
        emulator-5556 unauthorized transport_id:3
        emulator-5558 device product:test model:tablet transport_id:4
        192.168.1.20:5555 device transport_id:5
        emulator-5560 device
        emulator-5561 device transport_id:6
        emulator-5562 device transport_id:2;echo
        emulator-5564 device transport_id:7";
    assert_eq!(
        online_emulators(listing),
        [("emulator-5558", "4"), ("emulator-5564", "7")]
    );
    for invalid in ["-wipe-data", "../../tmp", "device;ls", "@phone", "", ".."] {
        assert!(!valid_avd(invalid));
    }
    assert!(valid_avd("Pixel_8_API_36.1"));
    let p = Project::open(".").unwrap();
    let sdk = Sdk { root: p.0.clone() };
    let msg = sdk
        .install_and_launch(
            &p,
            Path::new("app"),
            "demoDebug",
            "org.example.demo",
            &Target {
                serial: "device".into(),
                transport: "1".into(),
            },
            &AtomicBool::new(false),
        )
        .unwrap_err();
    assert!(msg.to_string().contains("emulator"));
}

#[test]
fn matches_variant_and_id_rejects_paths_links_splits_and_ambiguity() {
    let dir = tempfile::tempdir().unwrap();
    let project = Project::open(dir.path()).unwrap();
    let base = dir.path().join("app/build/outputs/apk");
    let folder = base.join("demo/debug");
    fs::create_dir_all(&folder).unwrap();
    let metadata = folder.join("output-metadata.json");
    let write = |file: &str, kind: &str| {
        fs::write(
            &metadata,
            serde_json::json!({
                "variantName":"demoDebug",
                "applicationId":"org.example.demo",
                "elements":[{"type":kind,"outputFile":file,"filters":[]}]
            })
            .to_string(),
        )
        .unwrap();
    };
    let find = |variant, id| {
        apk::find(
            &project,
            Path::new("app/build/outputs/apk"),
            variant,
            id,
            &AtomicBool::new(false),
        )
    };
    let selected = || find("demoDebug", "org.example.demo");
    let file = folder.join("demo.apk");
    fs::write(&file, []).unwrap();
    write("demo.apk", "SINGLE");
    assert_eq!(selected().unwrap(), file.canonicalize().unwrap());
    assert!(find("fullDebug", "org.example.demo").is_err());
    assert!(find("demoDebug", "org.example.other").is_err());
    assert!(find("demoDebug", "org.example;id").is_err());
    fs::write(base.join("unrelated.apk"), []).unwrap();
    write("../../unrelated.apk", "SINGLE");
    assert!(selected().is_err());
    symlink(&file, folder.join("link.apk")).unwrap();
    write("link.apk", "SINGLE");
    assert!(selected().is_err());
    write("demo.apk", "ONE_OF_MANY");
    assert!(selected().is_err());
    write("demo.apk", "SINGLE");
    fs::copy(&metadata, base.join("output-metadata.json")).unwrap();
    fs::write(base.join("demo.apk"), []).unwrap();
    assert!(selected().is_err());
}

#[test]
fn sdk_commands_bound_output_deadlines_and_cancellation() {
    let flag = AtomicBool::new(false);
    let mut sleep = Command::new("/bin/sleep");
    sleep.arg("5");
    let timeout = capture(&mut sleep, &flag, 0).unwrap_err();
    assert_eq!(timeout.kind(), io::ErrorKind::TimedOut);
    let result = capture(Command::new("/usr/bin/yes").arg("row"), &flag, 5);
    assert!(result.unwrap_err().to_string().contains("limit"));
    let cancel = thread::scope(|s| {
        s.spawn(|| {
            thread::sleep(Duration::from_millis(50));
            flag.store(true, Ordering::Release);
        });
        capture(&mut sleep, &flag, 5)
    });
    assert_eq!(cancel.unwrap_err().kind(), io::ErrorKind::Interrupted);
    let p = Project::open(".").unwrap();
    let sdk = Sdk { root: p.0.clone() };
    assert_eq!(
        sdk.start("Phone", &flag).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
    assert_eq!(
        sdk.devices(&flag).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
}

#[test]
fn cloned_handle_keeps_owned_child_alive_and_stops_only_that_group() {
    let start = || {
        Command::new("/bin/sleep")
            .arg("10")
            .process_group(0)
            .spawn()
            .unwrap()
    };
    let mut other = start();
    let owned = Emulator {
        serial: "emulator-5554".to_owned(),
        avd: "Test".to_owned(),
        child: Arc::new(Mutex::new(start())),
        alive: Arc::new(AtomicBool::new(true)),
    };
    owned.watch().unwrap();
    let second = owned.clone();
    drop(owned);
    assert!(second.running());
    second.stop().unwrap();
    assert!(!second.running());
    second.stop().unwrap();
    assert!(other.try_wait().unwrap().is_none());
    other.kill().unwrap();
    other.wait().unwrap();
}
