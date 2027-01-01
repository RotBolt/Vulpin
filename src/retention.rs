//! Native workload for scripts/retention-bench.py. Compiled only on request.
//! Use the same asynchronous open, editor mount and guarded close as the UI.
use super::*;
use std::time::Duration;

pub(super) fn start(studio: &Studio, w: &Window, cx: &Context<Studio>) {
    let Some(root) = std::env::var_os("VULPIN_RETENTION_FIXTURE") else {
        return;
    };
    let root = PathBuf::from(root);
    if studio.project.0 != root || name(&studio.project.0) != "RetentionLab" {
        return;
    }
    let ax = std::env::var_os("VULPIN_RETENTION_AX").is_some();
    let sleep = |ms| Duration::from_millis(ms);
    cx.spawn_in(w, async move |me, cx| {
        eprintln!("retention: pid {}", std::process::id());
        let started = Instant::now();
        while ax
            && !me
                .update_in(cx, |_, w, _| w.is_a11y_active())
                .unwrap_or(false)
        {
            if started.elapsed().as_secs() > 180 {
                eprintln!("retention: error no AX client");
                return;
            }
            cx.background_executor().timer(sleep(250)).await;
        }
        let mut closed: Option<WeakEntity<EditorState>> = None;
        // Give the small editor two seconds after launch or AX activation.
        cx.background_executor().timer(sleep(2000)).await;
        for cycle in 0..=16 {
            // macOS can throttle a background window's frames indefinitely.
            // Exercise GPUI layout and the accessibility tree even then.
            if cx.update(|w, cx| w.draw(cx).clear(cx)).is_err() {
                return;
            }
            if closed.as_ref().is_some_and(|weak| weak.upgrade().is_some()) {
                eprintln!("retention: error editor still alive after close {cycle}");
                return;
            }
            let ready = me.update_in(cx, |s, w, _| {
                s.tabs.len() == 1
                    && s.tabs[0].buffer.path() == Path::new("Partition.kt")
                    && w.is_a11y_active() == ax
            });
            if !matches!(ready, Ok(true)) {
                eprintln!("retention: error unexpected AX or tab state");
                return;
            }
            eprintln!("retention: sample {cycle} {ax}");
            // Keep both tabs and focus unchanged until vmmap finishes.
            let wait = Instant::now();
            loop {
                let ack = root.with_file_name(format!("measured-{cycle}"));
                if cx
                    .background_executor()
                    .spawn(async move { ack.exists() })
                    .await
                {
                    break;
                }
                if wait.elapsed().as_secs() > 15 {
                    eprintln!("retention: error sampler timed out");
                    return;
                }
                cx.background_executor().timer(sleep(80)).await;
            }
            if cycle == 16 {
                break;
            }
            if me
                .update_in(cx, |s, w, cx| s.open("Large.kt".into(), w, cx))
                .is_err()
            {
                return;
            }
            cx.background_executor().timer(sleep(1200)).await;
            if cx.update(|w, cx| w.draw(cx).clear(cx)).is_err() {
                return;
            }
            let Ok(Some(weak)) = me.update_in(cx, |s, w, cx| {
                if s.tabs.len() != 2
                    || s.active != 1
                    || s.tabs[1].buffer.path() != Path::new("Large.kt")
                    || w.is_a11y_active() != ax
                {
                    return None;
                }
                let weak = s.tabs[1].state.downgrade();
                s.close(false, w, cx);
                Some(weak)
            }) else {
                eprintln!("retention: error large file did not open or AX changed");
                return;
            };
            closed = Some(weak);
            if cx.update(|w, cx| w.draw(cx).clear(cx)).is_err() {
                return;
            }
            cx.background_executor().timer(sleep(1000)).await;
        }
        let _ = me.update_in(cx, |s, w, cx| {
            if s.can_close(cx) {
                eprintln!("retention: done");
                w.remove_window();
            }
        });
    })
    .detach();
}
