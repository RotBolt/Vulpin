use super::{
    Sdk, executable,
    process::{capture, check_cancel},
};
use crate::{Project, err};
use serde::Deserialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    application_id: String,
    variant_name: String,
    elements: Vec<Output>,
}

#[derive(Deserialize)]
struct Output {
    #[serde(rename = "type")]
    kind: String,
    #[serde(rename = "outputFile")]
    file: String,
    filters: Vec<serde_json::Value>,
}

fn valid_id(id: &str) -> bool {
    id.contains('.')
        && id.len() <= 255
        && id.split('.').all(|part| {
            part.starts_with(|c: char| c.is_ascii_alphabetic())
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}

/// Traverse only AGP's selected variant output directory.
/// Match variant and application ID rather than taking the newest APK.
pub(super) fn find(
    project: &Project,
    root: &Path,
    variant: &str,
    id: &str,
    cancel: &AtomicBool,
) -> io::Result<PathBuf> {
    if !valid_id(id) || variant.is_empty() {
        return Err(err("Select an Android application variant"));
    }
    if root.as_os_str().is_empty() {
        return Err(err("Missing APK output folder"));
    }
    let mut dirs = vec![(root.to_owned(), 0)];
    let mut remaining = 2048;
    let mut candidate = None;
    while let Some((dir, depth)) = dirs.pop() {
        check_cancel(cancel)?;
        let base = project.resolve(&dir).map_err(|_| {
            err("Missing or unsafe APK output directory. Assemble the selected variant first.")
        })?;
        for entry in fs::read_dir(base)? {
            if remaining == 0 {
                return Err(err("Too many APK outputs to identify the selected variant"));
            }
            remaining -= 1;
            let entry = entry?;
            let sub = dir.join(entry.file_name());
            let kind = entry.file_type()?;
            if kind.is_dir() && depth < 6 {
                dirs.push((sub, depth + 1));
            } else if kind.is_file() && entry.file_name() == "output-metadata.json" {
                if entry.metadata()?.len() > 256 * 1024 {
                    return Err(err("APK metadata exceeds 256 KiB"));
                }
                let value = project.read(&sub)?;
                let Ok(m) = serde_json::from_str::<Metadata>(&value.saved) else {
                    continue;
                };
                if m.application_id != id || m.variant_name != variant {
                    continue;
                }
                let [output] = m.elements.as_slice() else {
                    return Err(err("Split APK sets are unsupported"));
                };
                let name = Path::new(&output.file);
                if output.kind != "SINGLE"
                    || !output.filters.is_empty()
                    || name.file_name() != Some(name.as_os_str())
                    || name.extension().is_none_or(|e| e != "apk")
                {
                    return Err(err("Expected a single local APK file"));
                }
                let path = project.resolve(&dir.join(name))?;
                if !path.is_file() || candidate.replace(path).is_some() {
                    return Err(err("Ambiguous APK output. Clean the module and rebuild."));
                }
            }
        }
    }
    candidate.ok_or_else(|| err("No matching APK metadata. Assemble the selected variant first."))
}

impl Sdk {
    // An edited metadata file must not silently install an unrelated package.
    pub(super) fn verify_package(
        &self,
        path: &Path,
        id: &str,
        cancel: &AtomicBool,
    ) -> io::Result<()> {
        let aapt = fs::read_dir(self.root.join("build-tools"))?
            .take(128)
            .flatten()
            .filter_map(|entry| {
                let version = entry.file_name().into_string().ok()?;
                let major = version.split('.').next()?.parse::<u32>().ok()?;
                let aapt = entry.path().join("aapt");
                executable(&aapt).then_some((major, version, aapt))
            })
            .max()
            .ok_or_else(|| err("Install Android SDK Build-Tools to inspect APK packages"))?
            .2;
        let output = capture(
            std::process::Command::new(aapt)
                .args(["dump", "badging"])
                .arg(path),
            cancel,
            15,
        )?;
        let expected = format!("package: name='{id}'");
        if !output.lines().any(|line| line.starts_with(&expected)) {
            return Err(err("The APK package differs from the selected application"));
        }
        Ok(())
    }
}
