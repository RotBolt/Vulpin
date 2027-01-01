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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Scheme {
    #[default]
    Graphite,
    Blueprint,
    Iris,
}

impl Scheme {
    // Workspace, panel, border, muted text, text, accent, selection, editor.
    fn colors(self, light: bool) -> Option<[u32; 8]> {
        match (self, light) {
            (Self::Graphite, _) => None,
            (Self::Blueprint, false) => Some([
                0x111923, 0x1b2836, 0x3a516a, 0xaecee6, 0xe9f4fe, 0x9dd6ff, 0x2b4963, 0x111c28,
            ]),
            (Self::Blueprint, true) => Some([
                0xeaf1f8, 0xe0ecf7, 0xb8cada, 0x405b75, 0x182e42, 0x205d89, 0xcde3f5, 0xf5faff,
            ]),
            (Self::Iris, false) => Some([
                0x1b1728, 0x262038, 0x504467, 0xc9bddc, 0xf1eafa, 0xd4b9ff, 0x433461, 0x21182f,
            ]),
            (Self::Iris, true) => Some([
                0xf0ebf7, 0xece2f6, 0xcabbdc, 0x615174, 0x302140, 0x644187, 0xe3d4f3, 0xfcf7ff,
            ]),
        }
    }
}

#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
struct Settings {
    appearance: Appearance,
    scheme: Scheme,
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

fn save(path: &Path, settings: Settings) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("Expected preferences directory"))?;
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut file, &settings)?;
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
    static COLORS: Cell<Option<[u32; 8]>> = const { Cell::new(None) };
}

fn apply(cx: &mut App) {
    let settings = cx.default_global::<Preferences>().settings;
    let mode = match settings.appearance {
        Appearance::System => ThemeMode::from(cx.window_appearance()),
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark => ThemeMode::Dark,
    };
    LIGHT.set(!mode.is_dark());
    let colors = settings.scheme.colors(!mode.is_dark());
    COLORS.set(colors);
    Theme::change(mode, None, cx);
    if let Some([bg, panel, border, muted, ink, accent, selection, editor]) = colors {
        Theme::update(cx, |theme| {
            theme.colors.background = rgb(bg).into();
            theme.colors.foreground = rgb(ink).into();
            theme.colors.muted_foreground = rgb(muted).into();
            theme.colors.border = rgb(border).into();
            theme.colors.input = rgb(border).into();
            theme.colors.secondary = rgb(panel).into();
            theme.colors.accent = rgb(selection).into();
            theme.colors.accent_foreground = rgb(ink).into();
            theme.colors.ring = rgb(accent).into();
            let highlight = std::sync::Arc::make_mut(&mut theme.highlight_theme);
            highlight.style.editor_background = Some(rgb(editor).into());
            highlight.style.editor_gutter_background = Some(rgb(editor).into());
            highlight.style.editor_foreground = Some(rgb(ink).into());
        });
    }
}

pub(crate) fn system_changed(cx: &mut App) {
    if cx
        .try_global::<Preferences>()
        .is_some_and(|p| p.settings.appearance == Appearance::System)
    {
        apply(cx);
    }
}

pub(crate) fn is_light() -> bool {
    LIGHT.get()
}

pub(crate) fn ui_color(value: u32) -> Rgba {
    let slot = match value {
        BG => Some(0),
        PANEL => Some(1),
        EDGE => Some(2),
        DIM => Some(3),
        INK => Some(4),
        BLUE => Some(5),
        0x324561 | 0x293c58 | 0x222e40 | 0x293245 => Some(6),
        0x15171c | 0x171a20 => Some(7),
        _ => None,
    };
    if let (Some(colors), Some(slot)) = (COLORS.get(), slot) {
        return rgb(colors[slot]);
    }
    rgb(if LIGHT.get() {
        match value {
            BG => 0xfafbf8,
            PANEL => 0xf0f1eb,
            EDGE => 0xd5d8ce,
            DIM => 0x50594f,
            INK => 0x232a24,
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

    fn set_preferences(&mut self, settings: Settings, cx: &mut Context<Self>) {
        let preferences = cx.default_global::<Preferences>();
        if preferences.saving || preferences.settings == settings {
            return;
        }
        preferences.saving = true;
        preferences.status = "Saving…".into();
        cx.refresh_windows();
        let task = cx
            .background_executor()
            .spawn(async move { path().and_then(|p| save(&p, settings)) });
        cx.spawn(async move |_, cx| {
            let result = task.await;
            cx.update(|cx| {
                let preferences = cx.default_global::<Preferences>();
                preferences.saving = false;
                match result {
                    Ok(()) => {
                        preferences.settings = settings;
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
        let settings = current.map(|p| p.settings).unwrap_or_default();
        let mut row = div().flex().gap_2().items_center().child("Appearance");
        for (label, value) in [
            ("System", Appearance::System),
            ("Light", Appearance::Light),
            ("Dark", Appearance::Dark),
        ] {
            row = row.child(
                workbench::choice(label, label, settings.appearance == value).on_click(
                    cx.listener(move |s, _, _, cx| {
                        s.set_preferences(
                            Settings {
                                appearance: value,
                                ..settings
                            },
                            cx,
                        )
                    }),
                ),
            );
        }
        let mut colors = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .items_center()
            .child("Color scheme");
        for (label, value) in [
            ("Graphite", Scheme::Graphite),
            ("Blueprint", Scheme::Blueprint),
            ("Iris", Scheme::Iris),
        ] {
            colors = colors.child(
                workbench::choice(label, label, settings.scheme == value).on_click(cx.listener(
                    move |s, _, _, cx| {
                        s.set_preferences(
                            Settings {
                                scheme: value,
                                ..settings
                            },
                            cx,
                        )
                    },
                )),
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
                        workbench::control("preferences-done", "Done")
                            .on_click(cx.listener(|s, _, w, cx| s.show_preferences(w, cx))),
                    ),
            )
            .child(row)
            .child(colors)
            .when(!status.is_empty(), |d| {
                d.child(div().text_color(ui_color(DIM)).child(status))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Appearance, Scheme, Settings, fs, load, save};

    #[test]
    fn appearance_round_trip_and_invalid_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings/preferences.json");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, br#"{"appearance":"system"}"#).unwrap();
        assert_eq!(load(&file).unwrap().scheme, Scheme::Graphite);
        save(
            &file,
            Settings {
                appearance: Appearance::Light,
                scheme: Scheme::Blueprint,
            },
        )
        .unwrap();
        assert_eq!(load(&file).unwrap().scheme, Scheme::Blueprint);
        assert_eq!(load(&file).unwrap().appearance, Appearance::Light);
        save(
            &file,
            Settings {
                appearance: Appearance::System,
                scheme: Scheme::Iris,
            },
        )
        .unwrap();
        assert_eq!(load(&file).unwrap().appearance, Appearance::System);
        fs::write(&file, b"{").unwrap();
        assert!(load(&file).is_err());
    }
}
