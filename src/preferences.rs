use super::*;
use serde::{Deserialize, Serialize};
use std::{cell::Cell, fs, io, io::Read};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Appearance {
    System,
    Light,
    #[default]
    Dark,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    appearance: Appearance,
}

#[derive(Default)]
struct Preferences {
    settings: Settings,
    status: String,
    saving: bool,
}
impl Global for Preferences {}

fn path() -> io::Result<PathBuf> {
    let env_path = |key| {
        std::env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let dir = env_path("VULPIN_CONFIG_DIR").or_else(|| {
        if cfg!(target_os = "macos") {
            env_path("HOME").map(|p| p.join("Library/Application Support/Vulpin"))
        } else {
            env_path("XDG_CONFIG_HOME")
                .or_else(|| env_path("HOME").map(|p| p.join(".config")))
                .or_else(|| env_path("APPDATA"))
                .map(|p| p.join("vulpin"))
        }
    });
    dir.map(|d| d.join("preferences.json"))
        .ok_or_else(|| io::Error::other("Preferences directory unavailable"))
}

fn load(path: &Path) -> io::Result<Settings> {
    let mut data = Vec::new();
    fs::File::open(path)?.take(16_385).read_to_end(&mut data)?;
    if data.len() > 16_384 {
        return Err(io::Error::other("Preferences exceed 16 KiB"));
    }
    serde_json::from_slice(&data).map_err(io::Error::other)
}

fn save(path: &Path, appearance: Appearance) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("Expected preferences directory"))?;
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut file, &Settings { appearance })?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(io::Error::other)?;
    Ok(())
}

pub(crate) fn init(cx: &mut App) {
    let mut preferences = Preferences::default();
    match path().and_then(|p| load(&p)) {
        Ok(settings) => preferences.settings = settings,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => preferences.status = format!("Could not read preferences · {e}"),
    }
    cx.set_global(preferences);
    apply(cx);
}

thread_local! {
    // Custom surfaces and GPUI components share one appearance on the UI thread.
    static LIGHT: Cell<bool> = const { Cell::new(false) };
}

fn apply(cx: &mut App) {
    let mode = match cx.default_global::<Preferences>().settings.appearance {
        Appearance::System => ThemeMode::from(cx.window_appearance()),
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark => ThemeMode::Dark,
    };
    LIGHT.set(!mode.is_dark());
    Theme::change(mode, None, cx);
}

pub(crate) fn system_changed(cx: &mut App) {
    if cx
        .try_global::<Preferences>()
        .is_some_and(|p| p.settings.appearance == Appearance::System)
    {
        apply(cx);
    }
}

pub(crate) fn ui_color(value: u32) -> Rgba {
    rgb(if LIGHT.get() {
        match value {
            BG => 0xf7f9fc,
            PANEL => 0xebeff5,
            EDGE => 0xc9d3e0,
            DIM => 0x48586e,
            INK => 0x1c293c,
            BLUE => 0x215a9e,
            0x324561 | 0x293c58 | 0x222e40 | 0x293245 => 0xd9e9fd,
            0x405576 | 0x313945 | 0xabc7ff => 0xc9ddf9,
            0x292d35 | 0x2d3038 | 0x202228 | 0x252f3b => 0xe8edf4,
            0x171a20 | 0x15171c => 0xf1f5fa,
            0x99e3b2 | 0x92d9a6 | 0x91d5ab | 0xb8f2cf => 0x1d643d,
            0x20382e | 0x20372e | 0x234a39 | 0x24503a => 0xdaf1e2,
            0xffb2a1 | 0xff9f95 | 0xf09a85 => 0x952d36,
            0x402a2d | 0x392629 => 0xfce3e5,
            0xecc585 | 0xffd08a => 0x875608,
            0x352f27 | 0x503831 => 0xfaead4,
            0x818b9e => 0x586b84,
            0xcaabff => 0x673ba1,
            0xc6dbff => 0x173e72,
            _ => value,
        }
    } else {
        value
    })
}

impl Studio {
    pub(crate) fn show_preferences(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let show = !self.show_preferences;
        self.select(self.active, w, cx);
        self.show_preferences = show;
        cx.notify();
    }

    fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        let preferences = cx.default_global::<Preferences>();
        if preferences.saving || preferences.settings.appearance == appearance {
            return;
        }
        preferences.saving = true;
        preferences.status = "Saving…".into();
        cx.refresh_windows();
        let task = cx
            .background_executor()
            .spawn(async move { path().and_then(|p| save(&p, appearance)) });
        cx.spawn(async move |_, cx| {
            let result = task.await;
            cx.update(|cx| {
                let preferences = cx.default_global::<Preferences>();
                preferences.saving = false;
                match result {
                    Ok(()) => {
                        preferences.settings.appearance = appearance;
                        preferences.status.clear();
                        apply(cx);
                    }
                    Err(e) => preferences.status = format!("Could not save preferences · {e}"),
                }
                cx.refresh_windows();
            });
        })
        .detach();
    }

    pub(crate) fn preferences_panel(&self, cx: &Context<Self>) -> Div {
        let current = cx.try_global::<Preferences>();
        let status = current.map(|p| p.status.clone()).unwrap_or_default();
        let appearance = current.map(|p| p.settings.appearance).unwrap_or_default();
        let mut row = div().flex().gap_2().items_center().child("Appearance");
        for (label, value) in [
            ("System", Appearance::System),
            ("Light", Appearance::Light),
            ("Dark", Appearance::Dark),
        ] {
            row = row.child(
                action(label)
                    .when(appearance == value, |d| {
                        d.bg(ui_color(0x324561)).text_color(ui_color(BLUE))
                    })
                    .on_click(cx.listener(move |s, _, _, cx| s.set_appearance(value, cx))),
            );
        }
        div()
            .bg(ui_color(PANEL))
            .border_b_1()
            .border_color(ui_color(EDGE))
            .p_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Preferences"))
                    .child(
                        action("Done")
                            .on_click(cx.listener(|s, _, w, cx| s.show_preferences(w, cx))),
                    ),
            )
            .child(row)
            .when(!status.is_empty(), |d| {
                d.child(div().text_color(ui_color(DIM)).child(status))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Appearance, fs, load, save};

    #[test]
    fn appearance_round_trip_and_invalid_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings/preferences.json");
        save(&file, Appearance::Light).unwrap();
        assert_eq!(load(&file).unwrap().appearance, Appearance::Light);
        save(&file, Appearance::System).unwrap();
        assert_eq!(load(&file).unwrap().appearance, Appearance::System);
        fs::write(&file, b"{").unwrap();
        assert!(load(&file).is_err());
    }
}
