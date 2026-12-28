//! Built-in themes, plus any `*.toml` file in the user's themes folder.

use gpui::{App, Hsla, Rgba, rgb};
use gpui_component::ThemeMode;
use serde::Deserialize;
use std::{fs, path::Path};

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub name: String,
    pub dark: bool,
    pub background: Hsla,
    pub surface: Hsla,
    pub raised: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub dim: Hsla,
    pub accent: Hsla,
    pub danger: Hsla,
    pub warning: Hsla,
    pub success: Hsla,
}

/// A theme file. Colors that are left out come from the Dark or Light theme.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct File {
    light: bool,
    background: Option<String>,
    surface: Option<String>,
    raised: Option<String>,
    border: Option<String>,
    text: Option<String>,
    dim: Option<String>,
    accent: Option<String>,
    danger: Option<String>,
    warning: Option<String>,
    success: Option<String>,
}

fn palette(name: &str, dark: bool, colors: [u32; 10]) -> Palette {
    let [background, surface, raised, border, text, dim, accent, danger, warning, success] =
        colors.map(|c| rgb(c).into());
    let name = name.into();
    Palette {
        name,
        dark,
        background,
        surface,
        raised,
        border,
        text,
        dim,
        accent,
        danger,
        warning,
        success,
    }
}

pub fn built_in() -> Vec<Palette> {
    vec![
        palette(
            "Dark",
            true,
            [
                0x14161a, 0x1a1d22, 0x242932, 0x2b3038, 0xe4e7ec, 0x8b93a1, 0x5ed1b2, 0xf06a6a,
                0xe8b24c, 0x62c98a,
            ],
        ),
        palette(
            "Midnight",
            true,
            [
                0x000000, 0x0a0b0d, 0x17191e, 0x20232a, 0xdfe3ea, 0x7e8694, 0x6fb1ff, 0xf06a6a,
                0xe8b24c, 0x62c98a,
            ],
        ),
        palette(
            "Dusk",
            true,
            [
                0x1d1a21, 0x25212b, 0x332d3c, 0x3b3545, 0xece6ee, 0x9c92a6, 0xf0a35e, 0xf27474,
                0xe6c15c, 0x7fc98f,
            ],
        ),
        palette(
            "Light",
            false,
            [
                0xfbfbfc, 0xf1f2f4, 0xe3e6ea, 0xd7dae0, 0x1c1f24, 0x646b78, 0x0c8468, 0xc93535,
                0x9a6500, 0x1c8047,
            ],
        ),
    ]
}

/// Built-in themes first, then the user's. Broken files are reported, not fatal.
pub fn all(folder: &Path) -> (Vec<Palette>, Vec<String>) {
    let (mut themes, mut problems) = (built_in(), Vec::new());
    let mut files: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .collect();
    files.sort();
    for path in files {
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let text = fs::read_to_string(&path).unwrap_or_default();
        match read(&name, &text) {
            Ok(theme) => themes.push(theme),
            Err(error) => problems.push(format!("Theme {name}: {error}")),
        }
    }
    (themes, problems)
}

fn read(name: &str, text: &str) -> Result<Palette, String> {
    let file: File = toml::from_str(text).map_err(|e| e.message().to_owned())?;
    let mut theme = built_in().swap_remove(if file.light { 3 } else { 0 });
    theme.name = name.into();
    for (value, slot) in [
        (file.background, &mut theme.background),
        (file.surface, &mut theme.surface),
        (file.raised, &mut theme.raised),
        (file.border, &mut theme.border),
        (file.text, &mut theme.text),
        (file.dim, &mut theme.dim),
        (file.accent, &mut theme.accent),
        (file.danger, &mut theme.danger),
        (file.warning, &mut theme.warning),
        (file.success, &mut theme.success),
    ] {
        if let Some(value) = value {
            let color = Rgba::try_from(value.as_str())
                .map_err(|_| format!("\"{value}\" is not a color like #1a2b3c"))?;
            *slot = color.into();
        }
    }
    Ok(theme)
}

/// Makes the ready-made controls (inputs, switches) match.
pub fn apply(p: &Palette, cx: &mut App) {
    let mode = if p.dark { ThemeMode::Dark } else { ThemeMode::Light };
    gpui_component::Theme::change(mode, None, cx);
    let p = p.clone();
    gpui_component::Theme::update(cx, move |theme| {
        let c = &mut theme.colors;
        c.background = p.background;
        c.foreground = p.text;
        c.border = p.border;
        c.input = p.border;
        c.muted = p.raised;
        c.muted_foreground = p.dim;
        c.caret = p.accent;
        c.ring = p.accent;
        c.primary = p.accent;
        c.primary_foreground = p.background;
        c.link = p.accent;
        c.link_hover = p.accent;
        c.link_active = p.accent;
        c.selection = p.accent.opacity(0.3);
        c.title_bar = p.surface;
        c.title_bar_border = p.border;
        c.popover = p.surface;
        c.popover_foreground = p.text;
        c.drag_border = p.accent;
        c.switch = p.border;
        c.scrollbar_thumb = p.dim.opacity(0.4);
        c.scrollbar_thumb_hover = p.dim.opacity(0.7);
    });
}

/// Moves a chosen name color just far enough to be readable on the background.
pub fn readable(color: u32, p: &Palette) -> Hsla {
    let mut color: Hsla = rgb(color).into();
    if p.dark {
        // Blues look darker than their lightness says.
        let blue = (0.55..0.8).contains(&color.h);
        color.l = color.l.max(if blue { 0.7 } else { 0.58 });
    } else {
        color.l = color.l.min(0.38);
    }
    color
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_files_fill_in_what_is_missing() {
        let theme = read("mine", "light = true\naccent = \"#ff0000\"").unwrap();
        assert!(!theme.dark);
        assert_eq!(theme.accent, rgb(0xff0000).into());
        assert_eq!(theme.text, built_in()[3].text);
        assert!(read("bad", "accent = \"reddish\"").unwrap_err().contains("reddish"));
        assert!(read("typo", "acent = \"#fff\"").is_err());
    }

    #[test]
    fn dark_names_are_lifted_on_dark_backgrounds() {
        let themes = built_in();
        assert!(readable(0x0000ff, &themes[0]).l >= 0.7);
        assert!(readable(0xffffff, &themes[3]).l <= 0.38);
    }
}
