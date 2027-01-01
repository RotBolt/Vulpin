//! One bounded JVM per active project session. Refresh only changed snapshots.
use super::*;
use std::{
    process::ChildStdin,
    sync::{Arc, Mutex},
};

pub(super) struct Worker {
    dir: tempfile::TempDir,
    project: PathBuf,
    classpath: Vec<PathBuf>,
    jvm_target: Option<String>,
    signature: Vec<Option<(u64, std::time::SystemTime)>>,
    child: Arc<Mutex<Child>>,
    stdin: ChildStdin,
    output: UnixStream,
    snapshots: Vec<Snapshot>,
    requests: usize,
    last: Instant,
}

impl Drop for Worker {
    fn drop(&mut self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
        }
    }
}

fn signature(classpath: &[PathBuf]) -> Vec<Option<(u64, std::time::SystemTime)>> {
    classpath
        .iter()
        .map(|p| {
            let m = p.metadata().ok()?;
            m.is_file().then_some((m.len(), m.modified().ok()?))
        })
        .collect()
}

impl Worker {
    pub(super) fn start(project: &Project, scope: &Scope) -> io::Result<Self> {
        let classpath = &scope.classpath;
        if classpath.iter().any(|p| !p.is_absolute()) {
            return Err(err("Use absolute Kotlin classpath entries"));
        }
        let (java, home) = toolchain()?;
        let dir = tempfile::Builder::new().prefix("vulpin-k2-").tempdir()?;
        let root = dir.path();
        let cp =
            env::join_paths(classpath.iter().filter(|p| p.exists())).map_err(io::Error::other)?;
        fs::write(
            root.join("classpath"),
            cp.to_str()
                .ok_or_else(|| err("Expected a UTF-8 Kotlin classpath"))?,
        )?;
        fs::write(root.join("VulpinK2.java"), include_str!("VulpinK2.java"))?;
        let (output, writer) = UnixStream::pair()?;
        output.set_nonblocking(true)?;
        let mut child = Command::new(java)
            .current_dir(root)
            .args([
                "-Xmx512m",
                "-XX:TieredStopAtLevel=1",
                "-Dfile.encoding=UTF-8",
            ])
            .arg(format!("-Dkotlin.home={}", home.display()))
            .arg(format!(
                "-Dvulpin.jvm.target={}",
                scope.jvm_target.as_deref().unwrap_or("1.8")
            ))
            .arg("-cp")
            .arg(home.join("lib/kotlin-compiler.jar"))
            .arg("VulpinK2.java")
            .stdin(Stdio::piped())
            .stdout(OwnedFd::from(writer.try_clone()?))
            .stderr(OwnedFd::from(writer))
            .spawn()?;
        let stdin = child.stdin.take().expect("piped Kotlin worker stdin");
        let child = Arc::new(Mutex::new(child));
        let wait = child.clone();
        if let Err(error) = thread::Builder::new()
            .name("vulpin-k2-reaper".into())
            .spawn(move || {
                loop {
                    match wait.lock().map(|mut child| child.try_wait()) {
                        Ok(Ok(None)) => {}
                        _ => break,
                    }
                    thread::sleep(Duration::from_millis(250));
                }
            })
        {
            let mut child = child.lock().expect("new Kotlin worker child");
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        Ok(Self {
            dir,
            classpath: classpath.to_vec(),
            jvm_target: scope.jvm_target.clone(),
            signature: signature(classpath),
            project: project.0.clone(),
            child,
            stdin,
            output,
            snapshots: vec![],
            requests: 0,
            last: Instant::now(),
        })
    }

    pub(super) fn matches(&self, project: &Project, scope: &Scope) -> bool {
        self.project == project.0
            && self.classpath == scope.classpath
            && self.jvm_target == scope.jvm_target
            && self.requests < 24
            && self.last.elapsed() < Duration::from_secs(45)
            && self.signature.iter().all(Option::is_some)
            && self.signature == signature(&scope.classpath)
            && self
                .child
                .lock()
                .is_ok_and(|mut child| matches!(child.try_wait(), Ok(None)))
    }

    pub(super) fn query(
        &mut self,
        snapshots: Vec<Snapshot>,
        active: usize,
        caret: usize,
        request: Request<'_>,
        cancel: &AtomicBool,
    ) -> io::Result<Analysis> {
        let root = self.dir.path().canonicalize()?;
        let mut changed = 0;
        let mut files = String::new();
        let mut common = String::new();
        for (i, snapshot) in snapshots.iter().enumerate() {
            check(cancel)?;
            let old = self.snapshots.get(i);
            let folder = root.join(i.to_string());
            if old.is_some_and(|old| old.path != snapshot.path) {
                fs::remove_dir_all(&folder)?;
            }
            let file = folder.join(
                snapshot
                    .path
                    .file_name()
                    .ok_or_else(|| err("Expected a file"))?,
            );
            if old.is_none_or(|old| old.path != snapshot.path || old.text != snapshot.text) {
                fs::create_dir_all(&folder)?;
                fs::write(&file, snapshot.text.replace("\r\n", "\n"))?;
                changed += 1;
            } else if old.is_some_and(|old| old.common != snapshot.common) {
                changed += 1;
            }
            let name = file
                .to_str()
                .filter(|s| !s.contains(['\r', '\n']))
                .ok_or_else(|| err("Compiler input needs a single-line UTF-8 file name"))?;
            files.push_str(name);
            files.push('\n');
            if snapshot.common {
                common.push_str(name);
                common.push('\n');
            }
        }
        for i in snapshots.len()..self.snapshots.len() {
            fs::remove_dir_all(root.join(i.to_string()))?;
            changed += 1;
        }
        if changed > 0 {
            fs::write(root.join("sources"), files)?;
            fs::write(root.join("common"), common)?;
        }
        check(cancel)?;
        let (mode, prefix) = match request {
            Request::Inspect => ("inspect", ""),
            Request::Complete(prefix) => ("complete", prefix),
            Request::References => ("references", ""),
        };
        writeln!(self.stdin, "{changed}\t{active}\t{caret}\t{mode}\t{prefix}")?;
        let output = self.response(cancel)?;
        let mut result = parse(&output, &snapshots)?;
        self.snapshots = snapshots;
        self.requests += 1;
        self.last = Instant::now();
        result.reused_model = changed == 0;
        result.changed_sources = changed;
        Ok(result)
    }

    fn response(&mut self, cancel: &AtomicBool) -> io::Result<String> {
        let start = Instant::now();
        let mut bytes = Vec::new();
        let mut block = [0; 8192];
        loop {
            check(cancel)?;
            if start.elapsed() > Duration::from_secs(45) {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Kotlin compiler timed out",
                ));
            }
            match self.output.read(&mut block) {
                Ok(0) => {
                    let error = String::from_utf8_lossy(&bytes);
                    let reason = error
                        .lines()
                        .find(|line| line.contains("Exception") || line.contains("error:"))
                        .unwrap_or("Compiler frontend unavailable");
                    return Err(err(&format!(
                        "Check Kotlin 2.3.20 and JDK 17+ · {}",
                        reason.chars().take(180).collect::<String>()
                    )));
                }
                Ok(n) => {
                    if bytes.len() + n > OUTPUT_BYTES {
                        return Err(err("Kotlin compiler output limit exceeded"));
                    }
                    bytes.extend_from_slice(&block[..n]);
                    if bytes.ends_with(b"\ndone\n") || bytes == b"done\n" {
                        return Ok(String::from_utf8_lossy(&bytes).into_owned());
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10))
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
}
