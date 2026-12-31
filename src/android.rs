//! Blocking Android SDK operations for explicit user actions. A project
//! cannot select an executable through its Gradle scripts or local.properties.
mod apk;
mod process;

use crate::{Project, err};
use process::{capture, check_cancel, terminate};
use std::{
    env, io,
    net::TcpListener,
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub struct Sdk {
    pub root: PathBuf,
}

#[derive(Clone, Debug, Default)]
pub struct Devices {
    pub avds: Vec<String>,
    pub online: Vec<Target>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub serial: String,
    transport: String,
}

#[derive(Clone, Debug)]
pub struct Emulator {
    pub serial: String,
    pub avd: String,
    child: Arc<Mutex<Child>>,
    alive: Arc<AtomicBool>,
}

impl Emulator {
    /// Safe to call from render. The waiter observes external exits.
    pub fn running(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    /// Only the process group created by this handle is eligible. Avoid
    /// addressing a new emulator which happened to reuse an old serial.
    pub fn stop(&self) -> io::Result<()> {
        let mut child = self
            .child
            .lock()
            .map_err(|_| err("Emulator handle unavailable"))?;
        terminate(&mut child, Duration::from_secs(3))?;
        self.alive.store(false, Ordering::Release);
        Ok(())
    }

    fn watch(&self) -> io::Result<()> {
        let child = self.child.clone();
        let alive = self.alive.clone();
        thread::Builder::new()
            .name("strand-emulator".into())
            .spawn(move || {
                while alive.load(Ordering::Acquire) {
                    let Ok(mut lock) = child.lock() else { break };
                    if Arc::strong_count(&child) == 1 {
                        // The last UI handle was released. Leave the detached
                        // emulator open until the user closes its native window.
                        let _ = lock.wait();
                        break;
                    }
                    if matches!(lock.try_wait(), Ok(Some(_))) {
                        break;
                    }
                    drop(lock);
                    thread::sleep(Duration::from_millis(500));
                }
                alive.store(false, Ordering::Release);
            })?;
        Ok(())
    }
}

fn executable(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn valid_avd(avd: &str) -> bool {
    !avd.is_empty()
        && avd.len() <= 128
        && !avd.starts_with(['-', '.'])
        && avd
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn valid_serial(serial: &str) -> bool {
    serial.strip_prefix("emulator-").is_some_and(|port| {
        port.len() == 4
            && port
                .parse::<u16>()
                .is_ok_and(|n| (5554..=5682).contains(&n) && n % 2 == 0)
    })
}

fn online_emulators(output: &str) -> Vec<(&str, &str)> {
    output
        .lines()
        .filter_map(|line| {
            let mut tokens = line.split_whitespace();
            let serial = tokens.next()?;
            if !valid_serial(serial) || tokens.next()? != "device" {
                return None;
            }
            let transport = tokens.find_map(|v| v.strip_prefix("transport_id:"))?;
            if transport.parse::<u64>().ok()? == 0 {
                return None;
            }
            Some((serial, transport))
        })
        .take(64)
        .collect()
}

// Package-only MAIN intents can fail Android's default-category filtering.
// Resolve the installed launcher, including aliases and flavor ID suffixes.
fn launcher<'a>(output: &'a str, id: &str) -> io::Result<&'a str> {
    output
        .lines()
        .last()
        .map(str::trim)
        .filter(|component| {
            component
                .split_once('/')
                .is_some_and(|(package, activity)| {
                    package == id
                        && activity.trim_start_matches('.').split('.').all(|name| {
                            !name.is_empty()
                                && name
                                    .bytes()
                                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$'))
                        })
                })
        })
        .ok_or_else(|| err("Installed APK, but Android found no launcher for this package"))
}

fn available_port() -> io::Result<u16> {
    (5554..=5682)
        .step_by(2)
        .find(|&port| {
            let probe = |port| TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port));
            probe(port).is_ok() && probe(port + 1).is_ok()
        })
        .ok_or_else(|| err("No Android emulator console port is available"))
}

impl Sdk {
    pub fn discover() -> io::Result<Self> {
        let home = env::var_os("HOME").map(PathBuf::from);
        let roots = [
            env::var_os("ANDROID_HOME").map(PathBuf::from),
            env::var_os("ANDROID_SDK_ROOT").map(PathBuf::from),
            home.as_ref().map(|h| h.join("Library/Android/sdk")),
            home.as_ref().map(|h| h.join("Android/Sdk")),
        ];
        roots
            .into_iter()
            .flatten()
            .find(|root| {
                root.is_absolute()
                    && executable(&root.join("platform-tools/adb"))
                    && executable(&root.join("emulator/emulator"))
            })
            .map(|root| Self { root })
            .ok_or_else(|| {
                err("Set ANDROID_HOME to an SDK with Android Emulator and Platform-Tools")
            })
    }

    fn emulator(&self) -> Command {
        let mut cmd = Command::new(self.root.join("emulator/emulator"));
        cmd.env("ANDROID_HOME", &self.root)
            .env("ANDROID_SDK_ROOT", &self.root);
        cmd
    }

    fn adb(&self) -> Command {
        let mut cmd = Command::new(self.root.join("platform-tools/adb"));
        cmd.env_remove("ANDROID_SERIAL");
        cmd
    }

    fn transports(&self, cancel: &AtomicBool) -> io::Result<String> {
        capture(self.adb().args(["devices", "-l"]), cancel, 10)
    }

    fn avds(&self, cancel: &AtomicBool) -> io::Result<Vec<String>> {
        let names = capture(self.emulator().arg("-list-avds"), cancel, 10)?;
        let mut avds: Vec<_> = names
            .lines()
            .filter(|name| valid_avd(name))
            .take(128)
            .map(String::from)
            .collect();
        avds.sort();
        avds.dedup();
        Ok(avds)
    }

    pub fn devices(&self, cancel: &AtomicBool) -> io::Result<Devices> {
        let avds = self.avds(cancel)?;
        let output = self.transports(cancel)?;
        let online = online_emulators(&output)
            .into_iter()
            .map(|(serial, transport)| Target {
                serial: serial.to_owned(),
                transport: transport.to_owned(),
            })
            .collect();
        Ok(Devices { avds, online })
    }

    /// A cold, read-only launch in a separate native window. Verify Android
    /// has booted on the chosen port before exposing a stop handle.
    pub fn start(&self, avd: &str, cancel: &AtomicBool) -> io::Result<Emulator> {
        if !valid_avd(avd) || !self.avds(cancel)?.iter().any(|name| name == avd) {
            return Err(err("Select an installed virtual device and refresh"));
        }
        // Start adb before launching QEMU so it observes this new transport.
        self.transports(cancel)?;
        let port = available_port()?;
        let serial = format!("emulator-{port}");
        check_cancel(cancel)?;
        let child = self
            .emulator()
            .args([
                "-avd",
                avd,
                "-read-only",
                "-no-snapshot",
                "-no-audio",
                "-no-boot-anim",
                "-port",
                &port.to_string(),
            ])
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let handle = Emulator {
            serial,
            avd: avd.to_owned(),
            child: Arc::new(Mutex::new(child)),
            alive: Arc::new(AtomicBool::new(true)),
        };
        let boot = || {
            let until = Instant::now() + Duration::from_secs(180);
            loop {
                check_cancel(cancel)?;
                if let Some(status) = handle
                    .child
                    .lock()
                    .map_err(|_| err("Emulator handle unavailable"))?
                    .try_wait()?
                {
                    return Err(err(&format!(
                        "Emulator quit during startup ({status}). Check the AVD and system image"
                    )));
                }
                if Instant::now() >= until {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "Android did not boot in 180 seconds",
                    ));
                }
                if capture(
                    self.adb().args([
                        "-s",
                        &handle.serial,
                        "shell",
                        "getprop",
                        "sys.boot_completed",
                    ]),
                    cancel,
                    5,
                )
                .is_ok_and(|v| v.trim() == "1")
                {
                    check_cancel(cancel)?;
                    return handle.watch();
                }
                for _ in 0..10 {
                    check_cancel(cancel)?;
                    thread::sleep(Duration::from_millis(100));
                }
            }
        };
        if let Err(e) = boot() {
            handle.stop()?;
            return Err(e);
        }
        Ok(handle)
    }

    /// Install exactly one locally built, unsplit APK. Never fall back to
    /// adb's default device if the selected transport disappears.
    pub fn install_and_launch(
        &self,
        project: &Project,
        apk_dir: &Path,
        variant: &str,
        application_id: &str,
        device: &Target,
        cancel: &AtomicBool,
    ) -> io::Result<String> {
        check_cancel(cancel)?;
        let serial = &device.serial;
        if !valid_serial(serial) {
            return Err(err("Choose an online Android emulator"));
        }
        let apk = apk::find(project, apk_dir, variant, application_id, cancel)?;
        self.verify_package(&apk, application_id, cancel)?;
        let output = self.transports(cancel)?;
        let transport = online_emulators(&output)
            .into_iter()
            .find(|(name, transport)| *name == serial && *transport == device.transport)
            .ok_or_else(|| err("Selected emulator is offline. Refresh devices."))?
            .1;
        let target = || {
            let mut command = self.adb();
            command.args(["-t", transport]);
            command
        };
        let property = |key| capture(target().args(["shell", "getprop", key]), cancel, 5);
        if property("ro.kernel.qemu")?.trim() != "1" && property("ro.boot.qemu")?.trim() != "1" {
            return Err(err("Install requires an Android emulator"));
        }
        if property("sys.boot_completed")?.trim() != "1" {
            return Err(err("Wait for the emulator to finish booting"));
        }
        let install = capture(target().args(["install", "-r"]).arg(apk), cancel, 120)?;
        if !install.lines().any(|s| s.trim() == "Success") {
            return Err(err("ADB did not confirm installation"));
        }
        let resolved = capture(
            target().args([
                "shell",
                "cmd",
                "package",
                "resolve-activity",
                "--brief",
                "-a",
                "android.intent.action.MAIN",
                "-c",
                "android.intent.category.LAUNCHER",
                "-p",
                application_id,
            ]),
            cancel,
            10,
        )?;
        // adb shell joins arguments. Preserve '$' in nested class names.
        let component = format!("'{}'", launcher(&resolved, application_id)?);
        let launch = capture(
            target().args([
                "shell",
                "am",
                "start",
                "-W",
                "-a",
                "android.intent.action.MAIN",
                "-c",
                "android.intent.category.LAUNCHER",
                "-n",
                &component,
            ]),
            cancel,
            30,
        )?;
        if !launch.lines().any(|s| s.trim() == "Status: ok") || launch.contains("Error:") {
            return Err(err(
                "Installed APK, but Android did not confirm a launcher activity",
            ));
        }
        Ok(format!("Launched {application_id} on {serial}"))
    }
}

#[cfg(test)]
mod tests;
