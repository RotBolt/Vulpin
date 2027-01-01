//! Build with scripts/workspace-bench.sh. No desktop dependencies or user files.
use std::{fs, hint::black_box, path::Path, time::Instant};
use vulpin::Project;

fn measure(label: &str, mut work: impl FnMut()) {
    work();
    let mut micros = Vec::with_capacity(31);
    for _ in 0..31 {
        let start = Instant::now();
        work();
        micros.push(start.elapsed().as_micros());
    }
    micros.sort_unstable();
    println!("{label}: median={} us p95={} us", micros[15], micros[29]);
}

fn main() -> std::io::Result<()> {
    let root = std::env::args_os().nth(1).expect("fixture directory");
    let project = Project::open(&root)?;
    let path = Path::new("Large.kt");
    let size = 8 * 1024 * 1024;
    let mut text = "// Kotlin text\n".repeat(size / 15);
    text.push_str(&" ".repeat(size - text.len()));
    fs::write(project.0.join(path), text)?;
    measure("8 MiB warm read", || {
        black_box(project.read(path).unwrap());
    });
    let mut file = project.read(path)?;
    measure("8 MiB save including snapshot copy and sync", || {
        let mut next = file.saved.clone();
        next.pop();
        next.push(if file.saved.ends_with(' ') { '\t' } else { ' ' });
        project.save(&mut file, next).unwrap();
    });
    assert_eq!(project.read(path)?.saved, file.saved);
    Ok(())
}
