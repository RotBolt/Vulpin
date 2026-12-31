//! Window-owned emulator handles survive Gradle syncs and branch changes.
use super::*;
use strand::android::{self, Emulator, Sdk, Target};

#[derive(Default)]
pub(crate) struct Devices {
    pub(super) status: String,
    sdk: Option<Sdk>,
    listing: android::Devices,
    owned: Option<Emulator>,
    cancel: Option<Arc<AtomicBool>>,
}

impl Drop for Devices {
    fn drop(&mut self) {
        if let Some(flag) = &self.cancel {
            flag.store(true, Ordering::Release);
        }
    }
}

pub(super) struct Launch {
    pub(super) task: String,
    sdk: Sdk,
    target: Target,
    apk_dir: PathBuf,
    variant: String,
    id: String,
}

impl Launch {
    pub(super) fn execute(
        self,
        p: &Project,
        cancel: &AtomicBool,
        mut emit: impl FnMut(BuildEvent),
    ) -> io::Result<BuildResult> {
        let result = p.run_gradle(&self.task, cancel, &mut emit)?;
        if result.success && !cancel.load(Ordering::Acquire) {
            emit(BuildEvent::Line(format!(
                "Installing {} on {}…",
                self.id, self.target.serial
            )));
            let message = self.sdk.install_and_launch(
                p,
                &self.apk_dir,
                &self.variant,
                &self.id,
                &self.target,
                cancel,
            )?;
            emit(BuildEvent::Line(message));
        }
        Ok(result)
    }
    pub(super) fn serial(&self) -> &str {
        &self.target.serial
    }
}

enum DeviceJob {
    Refresh,
    Start(String),
    Stop(Emulator),
}

impl Studio {
    pub(crate) fn show_devices(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.open_page(Page::Devices, w, cx);
    }
    pub(super) fn refresh_devices(&mut self, cx: &mut Context<Self>) {
        self.device_job(DeviceJob::Refresh, cx)
    }
    fn device_job(&mut self, job: DeviceJob, cx: &mut Context<Self>) {
        if self.devices.cancel.is_some() {
            return;
        }
        let flag = Arc::new(AtomicBool::new(false));
        self.devices.cancel = Some(flag.clone());
        self.devices.status = match &job {
            DeviceJob::Start(avd) => format!("Starting {avd} · waiting for Android to boot…"),
            DeviceJob::Stop(handle) => format!("Stopping {}…", handle.avd),
            DeviceJob::Refresh => "Looking for the Android SDK and virtual devices…".into(),
        };
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let sdk = Sdk::discover()?;
            let mut started = None;
            match job {
                DeviceJob::Start(avd) => started = Some(sdk.start(&avd, &flag)?),
                DeviceJob::Stop(handle) => handle.stop()?,
                DeviceJob::Refresh => {}
            }
            let listing = sdk.devices(&flag);
            Ok::<_, io::Error>((sdk, started, listing))
        });
        cx.spawn(async move |me, cx| {
            let result = task.await;
            let _ = me.update(cx, |s, cx| {
                let d = &mut s.devices;
                d.cancel = None;
                d.owned = d.owned.take().filter(Emulator::running);
                match result {
                    Err(e) => d.status = e.to_string(),
                    Ok((sdk, started, listing)) => {
                        d.sdk = Some(sdk);
                        if let Some(handle) = started {
                            d.owned = Some(handle);
                        }
                        match listing {
                            Err(e) => {
                                d.listing = android::Devices::default();
                                d.status = e.to_string();
                            }
                            Ok(list) => {
                                d.status = format!(
                                    "Android Emulator   ·   {} online   ·   {} virtual device{}",
                                    list.online.len(),
                                    list.avds.len(),
                                    if list.avds.len() == 1 { "" } else { "s" }
                                );
                                d.listing = list;
                            }
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn launch_android(&mut self, target: Target, w: &mut Window, cx: &mut Context<Self>) {
        let Some(variant) = self.builds.active_variant() else {
            return;
        };
        let (Some(id), Some(dir), Some(sdk)) =
            (&variant.application_id, &variant.apk_dir, &self.devices.sdk)
        else {
            return;
        };
        if !self.devices.listing.online.contains(&target) || self.devices.cancel.is_some() {
            return;
        }
        let run = Launch {
            task: variant.task.clone(),
            sdk: sdk.clone(),
            target,
            apk_dir: dir.clone(),
            variant: variant.name.clone(),
            id: id.clone(),
        };
        self.run_job(Job::Launch(run), w, cx);
    }
}

impl Devices {
    pub(crate) fn busy(&self) -> bool {
        self.cancel.is_some()
    }
    pub(super) fn render(&self, b: &Builds, cx: &Context<Studio>) -> impl IntoElement + use<> {
        let mut panel = div()
            .id("device-list")
            .size_full()
            .overflow_y_scroll()
            .px_3();
        let row = || {
            div()
                .flex()
                .gap_3()
                .items_center()
                .min_h(px(36.))
                .border_b_1()
                .border_color(ui_color(EDGE))
        };
        let owned = self.owned.as_ref().filter(|e| e.running());
        let app = b
            .active_variant()
            .filter(|v| v.application_id.is_some() && v.apk_dir.is_some());
        let mut head = row().child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Deploy target"),
        );
        if let Some(v) = app {
            head = head
                .child(div().child(format!("{}  /  {}", v.module, v.name)))
                .child(
                    div()
                        .text_color(ui_color(DIM))
                        .truncate()
                        .child(v.application_id.clone().unwrap()),
                );
        } else {
            head = head.child(
                div()
                    .text_color(ui_color(DIM))
                    .child("Sync an Android application variant before deployment."),
            );
        }
        head = head.child(div().flex_1());
        if let Some(flag) = &self.cancel {
            let flag = flag.clone();
            head = head.child(action("Cancel operation").on_click(cx.listener(
                move |s, _, _, cx| {
                    flag.store(true, Ordering::Release);
                    s.devices.status = "Cancelling…".into();
                    cx.notify();
                },
            )));
        } else {
            head = head.child(
                action("Variants →")
                    .on_click(cx.listener(|s, _, w, cx| s.open_page(Page::Variants, w, cx))),
            );
        }
        panel = panel.child(head);
        let section = |heading| {
            div()
                .py_1()
                .mt_1()
                .font_weight(FontWeight::SEMIBOLD)
                .child(heading)
        };
        panel = panel.child(section("Online devices"));
        if self.listing.online.is_empty() {
            panel = panel.child(
                div()
                    .py_1()
                    .text_color(ui_color(DIM))
                    .child("No device is online."),
            );
        }
        for (i, target) in self.listing.online.iter().enumerate() {
            let launch = target.clone();
            let mut item = row()
                .child(div().text_color(ui_color(SUCCESS)).child("●  Online"))
                .child(target.serial.clone())
                .child(div().flex_1());
            if app.is_some() && !b.busy() && !self.busy() {
                item = item.child(
                    div()
                        .id(("deploy", i))
                        .test_support()
                        .cursor_pointer()
                        .px_3()
                        .py_1()
                        .rounded_sm()
                        .bg(ui_color(0x324561))
                        .hover(|d| d.bg(ui_color(0x405576)))
                        .child("Build & run")
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.launch_android(launch.clone(), w, cx)),
                        ),
                );
            }
            panel = panel.child(item);
        }
        if let Some(emu) = owned {
            panel = panel.child(section("Emulator started by Vulpin"));
            let handle = emu.clone();
            let mut item = row()
                .child(format!("{}    ·    {}", emu.avd, emu.serial))
                .child(div().flex_1())
                .child(div().text_color(ui_color(DIM)).child("Read-only session"));
            if !self.busy() && !b.busy() {
                item = item.child(
                    action("Stop emulator")
                        .text_color(ui_color(FAILURE))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.device_job(DeviceJob::Stop(handle.clone()), cx)
                        })),
                );
            }
            panel = panel.child(item);
        } else if !self.busy() && !self.listing.avds.is_empty() {
            panel = panel.child(section("Configured virtual devices"));
            for (i, avd) in self.listing.avds.iter().enumerate() {
                let name = avd.clone();
                panel = panel.child(
                    row()
                        .child(avd.clone())
                        .child(div().flex_1())
                        .child(
                            div()
                                .text_color(ui_color(DIM))
                                .child("Read-only · detached window"),
                        )
                        .child(
                            div()
                                .id(("start-avd", i))
                                .test_support()
                                .px_3()
                                .py_1()
                                .rounded_sm()
                                .bg(ui_color(0x324561))
                                .cursor_pointer()
                                .hover(|d| d.bg(ui_color(0x405576)))
                                .child("Start emulator")
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.device_job(DeviceJob::Start(name.clone()), cx)
                                })),
                        ),
                );
            }
        }
        if self.listing.avds.is_empty() && self.listing.online.is_empty() && !self.busy() {
            panel = panel.child(
                div()
                    .py_2()
                    .child("Create an Android virtual device in the SDK, then refresh devices."),
            );
        }
        panel
    }
}
