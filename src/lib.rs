//! Workspace primitives shared by Vulpin clients. Paths are relative to a canonical project root.
#[cfg(all(unix, feature = "desktop"))]
pub mod adapter;
#[cfg(all(unix, feature = "desktop"))]
pub mod android;
pub mod buffer;
#[cfg(all(unix, feature = "desktop"))]
pub mod build;
#[cfg(all(unix, feature = "desktop"))]
pub mod compiler;
pub mod git;
pub mod gradle;
#[cfg(feature = "desktop")]
pub mod kotlin;
pub mod navigation;
#[cfg(all(unix, feature = "desktop"))]
pub mod sync;
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
pub type Result<T> = io::Result<T>;
const MAX: u64 = 8 * 1024 * 1024;
static TEMP: AtomicU64 = AtomicU64::new(0);
#[derive(Clone, Debug)]
pub struct Project(pub PathBuf);
#[derive(Debug, Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub folder: bool,
}
#[derive(Debug)]
pub struct File {
    pub path: PathBuf,
    pub saved: String,
}
fn err(msg: &str) -> io::Error {
    io::Error::other(msg)
}
impl Project {
    pub fn open(p: impl AsRef<Path>) -> Result<Self> {
        let p = p.as_ref().canonicalize()?;
        if !p.is_dir() {
            return Err(err("Select a project folder"));
        }
        Ok(Self(p))
    }
    fn resolve(&self, p: &Path) -> Result<PathBuf> {
        let mut out = self.0.clone();
        for c in p.components() {
            let Component::Normal(v) = c else {
                return Err(err("Use a project-relative path"));
            };
            out.push(v);
            if out.symlink_metadata()?.is_symlink() {
                return Err(err("Symbolic link skipped"));
            }
        }
        Ok(out)
    }
    pub fn children(&self, p: &Path) -> Result<Vec<Entry>> {
        let mut rows = Vec::new();
        for item in fs::read_dir(self.resolve(p)?)? {
            let item = item?;
            let kind = item.file_type()?;
            if !kind.is_dir() && !kind.is_file() {
                continue;
            }
            if kind.is_dir()
                && matches!(
                    item.file_name().to_str(),
                    Some(
                        ".git"
                            | ".gradle"
                            | ".kotlin"
                            | ".idea"
                            | "build"
                            | "target"
                            | "node_modules"
                    )
                )
            {
                continue;
            }
            rows.push(Entry {
                path: p.join(item.file_name()),
                folder: kind.is_dir(),
            })
        }
        rows.sort_by(|a, b| b.folder.cmp(&a.folder).then(a.path.cmp(&b.path)));
        Ok(rows)
    }
    pub fn read(&self, p: &Path) -> Result<File> {
        let full = self.resolve(p)?;
        if !full.is_file() {
            return Err(err("Expected a regular file"));
        }
        let reader = fs::File::open(full)?;
        let size = reader.metadata()?.len();
        if size > MAX {
            return Err(err("Open a UTF-8 text file up to 8 MiB"));
        }
        // Leave room for the EOF probe and still bound reads if the file grows.
        let mut text = String::with_capacity(size as usize + 1);
        reader.take(MAX + 1).read_to_string(&mut text)?;
        if text.len() as u64 > MAX || text.contains('\0') {
            return Err(err("Open a UTF-8 text file up to 8 MiB"));
        }
        Ok(File {
            path: p.to_owned(),
            saved: text,
        })
    }
    pub fn create(&self, p: &Path, folder: bool) -> Result<()> {
        let name = p.file_name().ok_or_else(|| err("Missing file name"))?;
        let target = self
            .resolve(p.parent().unwrap_or(Path::new("")))?
            .join(name);
        if folder {
            fs::create_dir(target)
        } else {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(target)
                .map(drop)
        }
    }
    fn matches_snapshot(&self, file: &File) -> Result<bool> {
        let full = self.resolve(&file.path)?;
        if !full.is_file() {
            return Err(err("Expected a regular file"));
        }
        let mut disk = fs::File::open(full)?;
        let mut remaining = file.saved.as_bytes();
        // Compare bytes directly. Even an invalid UTF-8 replacement is a conflict.
        let mut chunk = [0; 64 * 1024];
        loop {
            match disk.read(&mut chunk) {
                Ok(0) => return Ok(remaining.is_empty()),
                Ok(n) => match remaining.strip_prefix(&chunk[..n]) {
                    Some(rest) => remaining = rest,
                    None => return Ok(false),
                },
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
    }
    pub fn save(&self, file: &mut File, new: String) -> Result<()> {
        if new.len() as u64 > MAX || new.contains('\0') {
            return Err(err("Cannot save binary or oversized content"));
        }
        let dest = self.resolve(&file.path)?;
        let permissions = dest.metadata()?.permissions();
        if permissions.readonly() {
            return Err(err("File is read-only"));
        }
        let tmp = dest.with_file_name(format!(
            ".vulpin-{}-{}.tmp",
            std::process::id(),
            TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        let mut opt = OpenOptions::new();
        opt.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opt.mode(0o600);
        }
        let mut writer = opt.open(&tmp)?;
        let result = (|| {
            writer.write_all(new.as_bytes())?;
            writer.set_permissions(permissions)?;
            writer.sync_all()?;
            if !self.matches_snapshot(file)? {
                return Err(err(
                    "File changed on disk. Buffer retained. Review external edits before saving.",
                ));
            }
            fs::rename(&tmp, dest)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result?;
        file.saved = new;
        Ok(())
    }
}
pub fn language(p: &Path) -> &'static str {
    match p.extension().and_then(|s| s.to_str()) {
        Some("kt" | "kts") => "kotlin",
        _ => "text",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(f: impl FnOnce(&Project)) {
        let path = std::env::temp_dir().join(format!(
            "vulpin-{}-{}",
            std::process::id(),
            TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        f(&Project::open(&path).unwrap());
        fs::remove_dir_all(path).unwrap()
    }
    #[test]
    fn external_conflict() {
        fixture(|p| {
            let name = Path::new("Notes.kt");
            p.create(name, false).unwrap();
            let mut file = p.read(name).unwrap();
            p.save(&mut file, "हैलो 👋\n".into()).unwrap();
            assert_eq!(p.read(name).unwrap().saved, file.saved);
            fs::write(p.0.join(name), "external").unwrap();
            assert!(p.save(&mut file, "mine".into()).is_err());
            assert_eq!(p.read(name).unwrap().saved, "external");
            assert_eq!(p.children(Path::new("")).unwrap().len(), 1)
        })
    }
    #[test]
    fn changed_bytes_retain_snapshot_and_external_file() {
        fixture(|p| {
            let path = Path::new("Large.kt");
            let original = "a".repeat(128 * 1024 + 3);
            fs::write(p.0.join(path), &original).unwrap();
            let mut file = p.read(path).unwrap();
            for offset in [0, 65535, 65536, original.len() - 1] {
                let mut external = original.as_bytes().to_vec();
                external[offset] = 0xff;
                fs::write(p.0.join(path), &external).unwrap();
                let err = p.save(&mut file, "mine".into()).unwrap_err();
                assert!(err.to_string().contains("File changed on disk"));
                assert_eq!(file.saved, original);
                assert_eq!(fs::read(p.0.join(path)).unwrap(), external);
                assert_eq!(p.children(Path::new("")).unwrap().len(), 1);
            }
            fs::write(p.0.join(path), &original).unwrap();
            p.save(&mut file, String::new()).unwrap();
            fs::write(p.0.join(path), "appended").unwrap();
            assert!(p.save(&mut file, "mine".into()).is_err());
            assert_eq!(p.read(path).unwrap().saved, "appended");
        })
    }
    #[test]
    fn text_size_limit_includes_exact_boundary() {
        fixture(|p| {
            let path = Path::new("Limit.kt");
            let text = "a".repeat(MAX as usize);
            fs::write(p.0.join(path), &text).unwrap();
            let mut file = p.read(path).unwrap();
            assert_eq!(file.saved, text);
            assert!(p.save(&mut file, format!("{text}!")).is_err());
            p.save(&mut file, "short".into()).unwrap();
            fs::write(p.0.join(path), format!("{text}!")).unwrap();
            assert!(p.read(path).is_err());
        })
    }
    #[test]
    fn bounds() {
        fixture(|p| {
            for s in ["/tmp/x", "../file", ""] {
                assert!(p.create(Path::new(s), false).is_err())
            }
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(&p.0, p.0.join("link")).unwrap();
                assert!(p.create(Path::new("link/bad"), false).is_err())
            }
        })
    }
    #[test]
    fn tree() {
        fixture(|p| {
            for (n, d) in [
                ("src", true),
                ("build", true),
                ("z.kt", false),
                ("src/main.kt", false),
            ] {
                p.create(Path::new(n), d).unwrap()
            }
            assert!(p.create(Path::new("z.kt"), false).is_err());
            let entries = p.children(Path::new("")).unwrap();
            assert_eq!(entries.len(), 2);
            assert!(entries[0].folder);
            assert_eq!(language(Path::new("build.gradle.kts")), "kotlin");
            fs::write(p.0.join("z.kt"), b"a\0").unwrap();
            assert!(p.read(Path::new("z.kt")).is_err())
        })
    }
}
