use serde::{Deserialize, Serialize};

macro_rules! presets {
    ($( $(#[$meta:meta])* $name:ident => ($key:literal, $label:literal)),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
        pub enum ThemeName {
            $( $(#[$meta])* #[serde(rename = $key)] $name, )+
        }

        impl ThemeName {
            pub const ALL: &[Self] = &[$(Self::$name),+];
            pub const KEYS: &[&str] = &[$($key),+];

            pub fn key(self) -> &'static str {
                match self { $(Self::$name => $key),+ }
            }

            pub fn label(self) -> &'static str {
                match self { $(Self::$name => $label),+ }
            }

            pub fn from_key(key: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|theme| theme.key() == key)
            }
        }
    };
}

presets! {
    #[default]
    Graphite => ("graphite", "Graphite"),
    Slate => ("slate", "Slate"),
    MonokaiDimmed => ("monokaidimmed", "Monokai Dimmed"),
    Paper => ("paper", "Paper"),
    // Additional palettes.
    Abyss => ("abyss", "Abyss"),
    Aurora => ("aurora", "Aurora"),
    Ember => ("ember", "Ember"),
    Iris => ("iris", "Iris"),
    Frost => ("frost", "Frost"),
    Sand => ("sand", "Sand"),
    Ink => ("ink", "Ink"),
    GruvboxDark => ("gruvbox-dark", "Gruvbox Dark"),
    GruvboxLight => ("gruvbox-light", "Gruvbox Light"),
    Nord => ("nord", "Nord"),
    TokyoNight => ("tokyo-night", "Tokyo Night"),
    CatppuccinMocha => ("catppuccin-mocha", "Catppuccin Mocha"),
    RosePine => ("rose-pine", "Rosé Pine"),
    SolarizedDark => ("solarized-dark", "Solarized Dark"),
    SolarizedLight => ("solarized-light", "Solarized Light"),
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum IconStyle {
    #[default]
    Outline,
    Bold,
    Solid,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FileIcons {
    #[default]
    Plain,
    Symbols,
    Colored,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    Compact,
    #[default]
    Standard,
    Roomy,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LineNumbers {
    #[default]
    Absolute,
    Relative,
    Hidden,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct ColorOverrides {
    pub background: String,
    pub panel: String,
    pub title: String,
    pub text: String,
    pub muted: String,
    pub border: String,
    pub selection: String,
    pub line: String,
    pub keyword: String,
    pub string: String,
    pub number: String,
    pub ty: String,
    pub error: String,
    pub warning: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    pub theme: ThemeName,
    pub accent: String,
    pub colors: ColorOverrides,
    pub icons: IconStyle,
    pub file_icons: FileIcons,
    pub density: Density,
    pub line_numbers: LineNumbers,
    pub line_padding: u16,
    pub highlight_line: bool,
    pub interface_font: String,
    pub editor_font: String,
    pub interface_size: u16,
    pub ligatures: bool,
    pub smooth_caret: bool,
    pub reduced_motion: bool,
}

impl Appearance {
    pub fn preview_color(&mut self, key: &str, value: &str) {
        let color = match key {
            "appearance.accent" => &mut self.accent,
            "appearance.colors.background" => &mut self.colors.background,
            "appearance.colors.panel" => &mut self.colors.panel,
            "appearance.colors.title" => &mut self.colors.title,
            "appearance.colors.text" => &mut self.colors.text,
            "appearance.colors.muted" => &mut self.colors.muted,
            "appearance.colors.border" => &mut self.colors.border,
            "appearance.colors.selection" => &mut self.colors.selection,
            "appearance.colors.line" => &mut self.colors.line,
            "appearance.colors.keyword" => &mut self.colors.keyword,
            "appearance.colors.string" => &mut self.colors.string,
            "appearance.colors.number" => &mut self.colors.number,
            "appearance.colors.ty" => &mut self.colors.ty,
            "appearance.colors.error" => &mut self.colors.error,
            "appearance.colors.warning" => &mut self.colors.warning,
            _ => return,
        };
        *color = value.into();
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: ThemeName::default(),
            accent: String::new(),
            colors: ColorOverrides::default(),
            icons: IconStyle::default(),
            file_icons: FileIcons::default(),
            density: Density::default(),
            line_numbers: LineNumbers::default(),
            line_padding: 4,
            highlight_line: true,
            interface_font: "system-ui".into(),
            editor_font: "JetBrains Mono, Fira Code, Monospace".into(),
            interface_size: 13,
            ligatures: true,
            smooth_caret: false,
            reduced_motion: false,
        }
    }
}

pub fn hex_color(text: &str) -> Option<u32> {
    let digits = text.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}
