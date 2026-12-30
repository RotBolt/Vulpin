//! Window-scoped v1 workspace transport. One request per local connection.
//! The owning window decides which live data to expose and reviews all edits.
use crate::{Project, git};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs::Permissions,
    io::{self, BufRead, BufReader, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Component, PathBuf},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub type Reply = io::Result<Value>;
/// Serialization and workspace searches run on the connection thread.
pub type Response = Box<dyn FnOnce() -> Reply + Send>;
pub struct Call {
    pub request: Request,
    reply: mpsc::SyncSender<Response>,
}
impl Call {
    pub fn handle(self, f: impl FnOnce(Request) -> io::Result<Response>) {
        let response = f(self.request).unwrap_or_else(|e| Box::new(move || Err(e)));
        let _ = self.reply.send(response);
    }
}
pub enum Event {
    Listening(PathBuf),
    Failed(String),
    Request(Call),
}
#[derive(Deserialize, Debug)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Workspace,
    Tree {
        #[serde(default)]
        path: PathBuf,
    },
    GitStatus,
    Diff {
        path: PathBuf,
        staged: Option<bool>,
    },
    Worktrees,
    Snapshot {
        path: Option<PathBuf>,
    },
    Search {
        query: String,
    },
    Propose {
        revision: String,
        start: usize,
        end: usize,
        text: String,
    },
    Result {
        id: String,
    },
    Cancel {
        id: String,
    },
    Scan {
        query: String,
    },
}

fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg)
}
fn decode(line: &[u8]) -> io::Result<Request> {
    let mut data: Value =
        serde_json::from_slice(line).map_err(|_| invalid("Expected a JSON request"))?;
    if data.as_object_mut().and_then(|o| o.remove("v")) != Some(json!(1)) {
        return Err(invalid("Expected protocol version 1"));
    }
    serde_json::from_value(data).map_err(|_| invalid("Unknown operation or invalid arguments"))
}
fn handle(root: &Project, request: Request, events: &async_channel::Sender<Event>) -> Reply {
    match request {
        Request::Tree { path } => {
            if !path
                .components()
                .all(|c| matches!(c,Component::Normal(v) if !v.eq_ignore_ascii_case(".git")))
            {
                return Err(invalid("Expected project directory"));
            }
            let entries = root.children(&path)?;
            let rows = entries
                .iter()
                .take(500)
                .map(|e| json!({"path":e.path.to_str(),"folder":e.folder}))
                .collect::<Vec<_>>();
            Ok(json!({"entries":rows,"truncated":entries.len()>500}))
        }
        Request::GitStatus => {
            let state = git::status(&root.0)?.ok_or_else(|| invalid("No Git checkout"))?;
            let rows = state
                .changes
                .iter()
                .take(200)
                .map(|c| {
                    json!({
                        "path": c.path.to_str(), "xy": String::from_utf8_lossy(&c.xy),
                        "previous": c.original_path.as_ref().and_then(|p|p.to_str())
                    })
                })
                .collect::<Vec<_>>();
            Ok(json!({"branch":state.branch,"changes":rows,"truncated":state.changes.len()>200}))
        }
        Request::Diff { path, staged } => {
            let (staged, patch) = git::comparison::saved(&root.0, &path, staged)?;
            Ok(json!({"staged":staged,"patch":patch}))
        }
        Request::Worktrees => {
            let trees = git::trees::list(&root.0)?;
            let rows = trees
                .iter()
                .take(200)
                .map(|t| {
                    json!({
                        "branch": t.branch, "path": t.path.to_str(),
                        "managed": t.managed, "current": t.path==root.0
                    })
                })
                .collect::<Vec<_>>();
            Ok(json!({"worktrees":rows, "truncated":trees.len()>200}))
        }
        other => {
            if let Request::Scan { .. } = &other
                && !git::trees::list(&root.0)?
                    .iter()
                    .any(|t| t.managed && t.path == root.0)
            {
                return Err(invalid("Start scan in a Strand-managed worktree window"));
            }
            let (reply, rx) = mpsc::sync_channel(1);
            events
                .send_blocking(Event::Request(Call {
                    request: other,
                    reply,
                }))
                .map_err(|_| invalid("Window closed"))?;
            let response = rx
                .recv_timeout(Duration::from_secs(5))
                .map_err(|_| invalid("Window unavailable"))?;
            response()
        }
    }
}

fn read_request(stream: &UnixStream) -> io::Result<Request> {
    const LIMIT: usize = 64 * 1024;
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut input = BufReader::new(stream);
    let mut bytes = Vec::new();
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(invalid("Request timed out"));
        }
        stream.set_read_timeout(Some(remaining))?;
        let buf = input.fill_buf()?;
        if buf.is_empty() {
            return Err(invalid("Expected a newline"));
        }
        let end = buf.iter().position(|b| *b == b'\n');
        let n = end.unwrap_or(buf.len());
        if bytes.len() + n > LIMIT {
            return Err(invalid("Request exceeds 64 KiB"));
        }
        bytes.extend_from_slice(&buf[..n]);
        if end.is_some() {
            return decode(&bytes);
        }
        input.consume(n);
    }
}
fn serve(project: Project, events: &async_channel::Sender<Event>) -> io::Result<()> {
    // Short local paths also fit Darwin's sockaddr_un. No project-controlled
    // socket location, TCP listener or persistent discovery file.
    let dir = tempfile::Builder::new()
        .prefix("strand-")
        .permissions(Permissions::from_mode(0o700))
        .tempdir_in("/tmp")?;
    let path = dir.path().join("workspace.sock");
    let listener = UnixListener::bind(&path)?;
    listener.set_nonblocking(true)?;
    if events.send_blocking(Event::Listening(path)).is_err() {
        return Ok(());
    }
    while !events.is_closed() {
        let mut stream = match listener.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(50));
                continue;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if stream.set_nonblocking(false).is_err()
            || stream
                .set_write_timeout(Some(Duration::from_secs(3)))
                .is_err()
        {
            continue;
        }
        let result = read_request(&stream).and_then(|request| {
            if events.is_closed() {
                return Err(invalid("Sharing stopped"));
            }
            handle(&project, request, events)
        });
        if events.is_closed() {
            break;
        }
        let mut bytes = match result {
            Ok(value) => serde_json::to_vec(&json!({"v":1,"ok":true,"result":value}))?,
            Err(e) => serde_json::to_vec(&json!({"v":1,"ok":false,"error":e.to_string()}))?,
        };
        if bytes.len() > 4 * 1024 * 1024 {
            bytes = br#"{"v":1,"ok":false,"error":"Response exceeds 4 MiB"}"#.to_vec();
        }
        bytes.push(b'\n');
        let _ = stream.write_all(&bytes);
    }
    Ok(())
}

/// Drop or close the receiver to retire the session and remove the socket.
pub fn start(project: Project) -> io::Result<async_channel::Receiver<Event>> {
    let (tx, rx) = async_channel::bounded(1);
    thread::Builder::new()
        .name("strand-workspace".into())
        .spawn(move || {
            if let Err(e) = serve(project, &tx) {
                let _ = tx.send_blocking(Event::Failed(e.to_string()));
            }
        })?;
    Ok(rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn private_socket_validates_requests_and_retires() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("Demo.kt"), "fun demo() {}").unwrap();
        symlink(dir.path(), dir.path().join("linked")).unwrap();
        let events = start(Project::open(dir.path()).unwrap()).unwrap();
        let Event::Listening(endpoint) = events.recv_blocking().unwrap() else {
            panic!("bind failed")
        };
        assert_eq!(
            fs::metadata(endpoint.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o077,
            0
        );
        let send = |body: &str| {
            let mut conn = UnixStream::connect(&endpoint).unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
            writeln!(conn, "{body}").unwrap();
            let mut line = String::new();
            BufReader::new(conn).read_line(&mut line).unwrap();
            serde_json::from_str::<Value>(&line).unwrap()
        };
        for bad in [
            r#"{"v":2,"op":"tree"}"#,
            r#"{"v":1,"op":"tree","path":".."}"#,
            r#"{"v":1,"op":"tree","path":"linked"}"#,
            r#"{"v":1,"op":"tree","path":"/"}"#,
            r#"{"v":1,"op":"accept"}"#,
            r#"{"v":1,"op":"tree","unknown":1}"#,
        ] {
            assert_eq!(send(bad)["ok"], false);
        }
        let valid = send(r#"{"v":1,"op":"tree"}"#);
        assert_eq!(valid["result"]["entries"][0]["path"], "Demo.kt");
        thread::scope(|scope| {
            let client = scope.spawn(|| send(r#"{"v":1,"op":"workspace"}"#));
            let Event::Request(call) = events.recv_blocking().unwrap() else {
                panic!("no request")
            };
            call.handle(|req| {
                assert!(matches!(req, Request::Workspace));
                Ok(Box::new(|| Ok(json!({"name":"Demo"}))))
            });
            assert_eq!(client.join().unwrap()["result"]["name"], "Demo");
        });
        drop(events);
        for _ in 0..100 {
            if !endpoint.exists() {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("socket still exists");
    }
}
