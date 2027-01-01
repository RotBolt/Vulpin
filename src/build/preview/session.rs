use super::{read_png, *};
use crate::build::{CANCELLED, Output};
use serde::Deserialize;
use std::{
    io::Write,
    os::unix::{io::OwnedFd, net::UnixStream},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct PreviewSession {
    worker: Option<Worker>,
}

const CONFIG: &str = "vulpin-preview.json";
const LIMIT: usize = 256 * 1024;

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Config {
    source: PathBuf,
    bootstrap_inputs: Vec<PathBuf>,
}

struct Inputs {
    config: Config,
    source: String,
    bootstrap: Vec<String>,
}

impl Inputs {
    fn read(project: &Project) -> io::Result<Option<Self>> {
        let config = match project.read(Path::new(CONFIG)) {
            Ok(file) => serde_json::from_str::<Config>(&file.saved)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        if config.source.extension().is_none_or(|ext| ext != "kt")
            || config.bootstrap_inputs.len() > 32
        {
            return Err(err(
                "Expected one Kotlin preview source and at most 32 bootstrap inputs",
            ));
        }
        let source = project.read(&config.source)?.saved;
        let mut bytes = source.len();
        if bytes > LIMIT {
            return Err(err("Preview source exceeds 256 KiB"));
        }
        let mut bootstrap = Vec::new();
        for path in &config.bootstrap_inputs {
            let text = project.read(path)?.saved;
            bytes += text.len();
            if bytes > LIMIT {
                return Err(err("Preview inputs exceed 256 KiB"));
            }
            bootstrap.push(text);
        }
        Ok(Some(Self {
            config,
            source,
            bootstrap,
        }))
    }
}

impl PreviewSession {
    /// Render against saved sources. A project opts into a worker with a manifest
    /// and a Gradle task that writes a private Java argument file.
    pub fn render(
        &mut self,
        project: &Project,
        cancel: &AtomicBool,
        mut emit: impl FnMut(BuildEvent),
    ) -> io::Result<(BuildResult, Option<Vec<u8>>)> {
        if cancel.load(Ordering::Acquire) {
            return Ok((CANCELLED, None));
        }
        let Some(inputs) = Inputs::read(project)? else {
            self.worker = None;
            return project.render_compose_preview(cancel, emit);
        };
        if !self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.matches(project, &inputs))
        {
            self.worker = None;
            let dir = tempfile::Builder::new()
                .prefix("vulpin-preview-")
                .tempdir()?;
            let (task, property) =
                if project.declares_root_gradle_task("vulpinComposePreviewWorker") {
                    (":vulpinComposePreviewWorker", "-Dvulpin.preview.session=")
                } else {
                    (":strandComposePreviewWorker", "-Dstrand.preview.session=")
                };
            let mut param = OsString::from(property);
            param.push(dir.path());
            let bootstrap = project.run_gradle_args(&[&param, task.as_ref()], cancel, &mut emit)?;
            if !bootstrap.success || cancel.load(Ordering::Acquire) {
                return Ok((bootstrap, None));
            }
            self.worker = Some(Worker::start(dir, project, &inputs)?);
        }
        let result = self
            .worker
            .as_mut()
            .unwrap()
            .render(project, &inputs, cancel, emit);
        if result.is_err() || cancel.load(Ordering::Acquire) {
            self.worker = None;
        }
        if cancel.load(Ordering::Acquire) {
            return Ok((CANCELLED, None));
        }
        result
    }
}

struct Worker {
    dir: tempfile::TempDir,
    root: PathBuf,
    bootstrap: Vec<String>,
    source_path: PathBuf,
    child: Arc<Mutex<Child>>,
    input: ChildStdin,
    output: UnixStream,
    cached: Option<(String, Vec<u8>)>,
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

impl Worker {
    fn start(dir: tempfile::TempDir, project: &Project, inputs: &Inputs) -> io::Result<Self> {
        let root = dir.path().canonicalize()?;
        let java = root.join("worker.java");
        let args = root.join("worker.args");
        for (path, max) in [(&java, 4096), (&args, LIMIT as u64)] {
            if !path
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.len() <= max)
            {
                return Err(err("Preview bootstrap did not write a valid Java launcher"));
            }
        }
        let java = PathBuf::from(fs::read_to_string(java)?);
        if !java.is_absolute() || java.file_name().is_none_or(|n| n != "java") || !java.is_file() {
            return Err(err("Preview bootstrap must supply a JDK java path"));
        }
        fs::create_dir(root.join("source"))?;
        let (output, writer) = UnixStream::pair()?;
        output.set_nonblocking(true)?;
        let mut args_ref = OsString::from("@");
        args_ref.push(args);
        let mut child = Command::new(java)
            .arg(args_ref)
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(OwnedFd::from(writer.try_clone()?))
            .stderr(OwnedFd::from(writer))
            .spawn()?;
        let input = child.stdin.take().expect("piped preview stdin");
        let child = Arc::new(Mutex::new(child));
        let wait = child.clone();
        if let Err(error) = thread::Builder::new()
            .name("vulpin-preview-reaper".into())
            .spawn(move || {
                while matches!(wait.lock().map(|mut child| child.try_wait()), Ok(Ok(None))) {
                    thread::sleep(Duration::from_millis(250));
                }
            })
        {
            let mut child = child.lock().expect("new preview worker child");
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        Ok(Self {
            dir,
            root: project.0.clone(),
            source_path: inputs.config.source.clone(),
            bootstrap: inputs.bootstrap.clone(),
            child,
            input,
            output,
            cached: None,
            requests: 0,
            last: Instant::now(),
        })
    }

    fn matches(&self, project: &Project, inputs: &Inputs) -> bool {
        self.root == project.0
            && self.source_path == inputs.config.source
            && self.bootstrap == inputs.bootstrap
            && self.requests < 12
            && self.last.elapsed() < Duration::from_secs(40)
            && self
                .child
                .lock()
                .is_ok_and(|mut child| matches!(child.try_wait(), Ok(None)))
    }

    fn render(
        &mut self,
        project: &Project,
        inputs: &Inputs,
        cancel: &AtomicBool,
        mut emit: impl FnMut(BuildEvent),
    ) -> io::Result<(BuildResult, Option<Vec<u8>>)> {
        if let Some((text, png)) = &self.cached
            && *text == inputs.source
        {
            emit(BuildEvent::Line(
                "Reused frame for the same saved source".into(),
            ));
            return Ok((result(true), Some(png.clone())));
        }
        let name = self
            .source_path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.contains(['\r', '\n']))
            .ok_or_else(|| err("Expected a single-line preview file name"))?;
        let scratch = self.dir.path().canonicalize()?;
        let snapshot = scratch.join("source").join(name);
        let frame = scratch.join("frame.png");
        if frame.exists() {
            fs::remove_file(&frame)?;
        }
        fs::write(&snapshot, &inputs.source)?;
        writeln!(self.input, "{name}")?;
        let actual = project.0.join(&self.source_path);
        let success = self.read_response(cancel, |line| {
            let line = line.replace(
                snapshot.to_string_lossy().as_ref(),
                actual.to_string_lossy().as_ref(),
            );
            let mut output = Output::default();
            output.push(line.as_bytes(), project, &mut emit);
            output.flush(project, &mut emit);
        })?;
        self.requests += 1;
        self.last = Instant::now();
        if !success {
            return Ok((result(false), None));
        }
        // A new save may finish while the worker is compiling the previous snapshot.
        if project.read(&self.source_path)?.saved != inputs.source {
            return Err(err("Preview source changed during the render"));
        }
        let png = read_png(&frame)?;
        self.cached = Some((inputs.source.clone(), png.clone()));
        Ok((result(true), Some(png)))
    }

    fn read_response(
        &mut self,
        cancel: &AtomicBool,
        mut line: impl FnMut(&str),
    ) -> io::Result<bool> {
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut buf = [0u8; 8192];
        let mut pending = Vec::new();
        let mut total = 0;
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if Instant::now() > deadline {
                return Err(err("Compose worker timed out"));
            }
            match self.output.read(&mut buf) {
                Ok(0) => return Err(err("Compose worker exited before rendering")),
                Ok(n) => {
                    total += n;
                    if total > LIMIT {
                        return Err(err("Compose worker exceeded its output limit"));
                    }
                    for byte in &buf[..n] {
                        if *byte == b'\n' {
                            let text = String::from_utf8_lossy(&pending);
                            match text.trim_end() {
                                "VULPIN_PREVIEW_OK" | "STRAND_PREVIEW_OK" => return Ok(true),
                                "VULPIN_PREVIEW_FAILED" | "STRAND_PREVIEW_FAILED" => {
                                    return Ok(false);
                                }
                                other => line(other),
                            }
                            pending.clear();
                        } else {
                            pending.push(*byte);
                        }
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5))
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
}

fn result(success: bool) -> BuildResult {
    BuildResult {
        success,
        cancelled: false,
        code: Some(i32::from(!success)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_rejects_unsafe_inputs() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(CONFIG),
            br#"{"source":"../Escape.kt","bootstrapInputs":[]}"#,
        )
        .unwrap();
        let project = Project::open(dir.path()).unwrap();
        assert!(Inputs::read(&project).is_err());
    }

    #[test]
    fn worker_refreshes_edited_source_and_recovers_after_compile_failure() {
        let Some(root) = std::env::var_os("VULPIN_COMPOSE_TEST") else {
            return;
        };
        let project = Project::open(root).unwrap();
        let file = project
            .resolve(Path::new("src/main/kotlin/trails/TrailCard.kt"))
            .unwrap();
        let original = fs::read_to_string(&file).unwrap();
        let mut session = PreviewSession::default();
        let cancel = AtomicBool::new(false);
        let run = |session: &mut PreviewSession| session.render(&project, &cancel, |_| {});
        let trial = (|| -> io::Result<_> {
            let (_, first) = run(&mut session)?;
            let pid = session.worker.as_ref().unwrap().child.lock().unwrap().id();
            fs::write(&file, original.replace("Mirror Lake", "Cedar Falls"))?;
            let (_, edited) = run(&mut session)?;
            assert_ne!(first.as_ref().unwrap(), edited.as_ref().unwrap());
            let (_, cached) = run(&mut session)?;
            assert_eq!(cached, edited);
            fs::write(&file, original.replace("32.sp", "missingSize"))?;
            let (failure, no_frame) = run(&mut session)?;
            assert!(!failure.success && no_frame.is_none());
            fs::write(&file, &original)?;
            let (ok, restored) = run(&mut session)?;
            assert!(ok.success);
            assert_eq!(restored, first);
            assert_eq!(
                session.worker.as_ref().unwrap().child.lock().unwrap().id(),
                pid
            );
            Ok(())
        })();
        fs::write(file, original).unwrap();
        trial.unwrap();
    }
}
