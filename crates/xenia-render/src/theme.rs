use crate::Color;
use xenia_config::{Appearance, ThemeName, hex_color};

#[derive(Clone, Copy)]
pub struct Theme {
    pub background: Color,
    pub panel: Color,
    pub title: Color,
    pub raised: Color,
    pub hover: Color,
    pub border: Color,
    pub guide: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub accent: Color,
    pub selection: Color,
    pub line: Color,
    pub error: Color,
    pub warning: Color,
    pub string: Color,
    pub keyword: Color,
    pub number: Color,
    pub ty: Color,
}

impl Theme {
    pub fn new(appearance: &Appearance) -> Self {
        Self::with_preset(appearance, appearance.theme)
    }

    pub fn with_preset(appearance: &Appearance, preset: ThemeName) -> Self {
        let mut theme = match preset {
            ThemeName::Graphite => Self {
                background: rgb(0x1d1e1c),
                panel: rgb(0x222320),
                title: rgb(0x242522),
                raised: rgb(0x2d2e2a),
                hover: rgb(0x32342f),
                border: rgb(0x393b35),
                guide: rgb(0x34362f),
                text: rgb(0xe4e5dc),
                muted: rgb(0xa8aa9e),
                faint: rgb(0x818478),
                accent: rgb(0xb9cb94),
                selection: rgb(0x404a35),
                line: rgb(0x2a2d25),
                error: rgb(0xea9995),
                warning: rgb(0xe0bb7f),
                string: rgb(0xc5d5a5),
                keyword: rgb(0xdf9eaa),
                number: rgb(0xe4bb87),
                ty: rgb(0xbeb0db),
            },
            ThemeName::Slate => Self {
                background: rgb(0x1b2028),
                panel: rgb(0x222832),
                title: rgb(0x252c37),
                raised: rgb(0x2d3542),
                hover: rgb(0x354151),
                border: rgb(0x3a4655),
                guide: rgb(0x323c49),
                text: rgb(0xdfe7ef),
                muted: rgb(0xa4b0bf),
                faint: rgb(0x8491a2),
                accent: rgb(0x9fc3df),
                selection: rgb(0x344c62),
                line: rgb(0x252f3c),
                error: rgb(0xf19d9d),
                warning: rgb(0xe6bf80),
                string: rgb(0xb9d3ae),
                keyword: rgb(0xd6acde),
                number: rgb(0xe2bc96),
                ty: rgb(0xacc9e7),
            },
            ThemeName::MonokaiDimmed => Self {
                background: rgb(0x1e1e1e),
                panel: rgb(0x222222),
                title: rgb(0x272727),
                raised: rgb(0x303030),
                hover: rgb(0x383838),
                border: rgb(0x424242),
                guide: rgb(0x393939),
                text: rgb(0xc5c8c6),
                muted: rgb(0xa6a6a6),
                faint: rgb(0x858585),
                accent: rgb(0x9ca554),
                selection: rgb(0x45473b),
                line: rgb(0x303030),
                error: rgb(0xc7444a),
                warning: rgb(0xe4b765),
                string: rgb(0x9aa83a),
                keyword: rgb(0xce6700),
                number: rgb(0x9872a2),
                ty: rgb(0xc4b262),
            },
            ThemeName::Paper => Self {
                background: rgb(0xf4f3ee),
                panel: rgb(0xecebe4),
                title: rgb(0xe5e4dc),
                raised: rgb(0xe0ded4),
                hover: rgb(0xdedfd3),
                border: rgb(0xd1d2c8),
                guide: rgb(0xdadbd1),
                text: rgb(0x292c25),
                muted: rgb(0x565c50),
                faint: rgb(0x696e62),
                accent: rgb(0x46603c),
                selection: rgb(0xd6e1ca),
                line: rgb(0xe8ecdf),
                error: rgb(0x9f3d37),
                warning: rgb(0x825c23),
                string: rgb(0x486736),
                keyword: rgb(0x953c62),
                number: rgb(0x865025),
                ty: rgb(0x63508e),
            },
            ThemeName::Abyss => Palette {
                background: 0x121a27,
                panel: 0x171f30,
                text: 0xe0e9fa,
                accent: 0x7dbcf7,
                keyword: 0xb9a9f4,
                string: 0x9edcc0,
                number: 0xf1ba86,
                ty: 0x90d3ed,
                error: 0xff9ca4,
                warning: 0xf5cc81,
            }
            .theme(),
            ThemeName::Aurora => Palette {
                background: 0x15221e,
                panel: 0x1b2b25,
                text: 0xe1eee5,
                accent: 0x9cd8af,
                keyword: 0xcbb7ee,
                string: 0xc9dda6,
                number: 0xeac292,
                ty: 0x92d9d3,
                error: 0xffa4a3,
                warning: 0xeed080,
            }
            .theme(),
            ThemeName::Ember => Palette {
                background: 0x211c1a,
                panel: 0x2a2330,
                text: 0xf6e6db,
                accent: 0xecab83,
                keyword: 0xf2a6b0,
                string: 0xd4d8a2,
                number: 0xffc380,
                ty: 0xbfc4e8,
                error: 0xffa59b,
                warning: 0xffd385,
            }
            .theme(),
            ThemeName::Iris => Palette {
                background: 0x211b2b,
                panel: 0x2b2235,
                text: 0xf0e7f5,
                accent: 0xc9a8f5,
                keyword: 0xe1a7ce,
                string: 0xa9d9c7,
                number: 0xf5bb9b,
                ty: 0xaec6ee,
                error: 0xff9dad,
                warning: 0xf5ca8d,
            }
            .theme(),
            ThemeName::Frost => Palette {
                background: 0xf2f6fa,
                panel: 0xe7eef6,
                text: 0x20344b,
                accent: 0x2b5898,
                keyword: 0x684398,
                string: 0x23614e,
                number: 0x914921,
                ty: 0x275f86,
                error: 0xa93247,
                warning: 0x80521e,
            }
            .theme(),
            ThemeName::Sand => Palette {
                background: 0xf8f2e7,
                panel: 0xf1e8d7,
                text: 0x392d25,
                accent: 0x805235,
                keyword: 0x893e57,
                string: 0x495f30,
                number: 0x914b23,
                ty: 0x4c5087,
                error: 0xa52f39,
                warning: 0x86501c,
            }
            .theme(),
            ThemeName::Ink => Palette {
                background: 0x101010,
                panel: 0x191919,
                text: 0xffffff,
                accent: 0xf4e697,
                keyword: 0xe5b7ff,
                string: 0xc1f2b7,
                number: 0xffcb95,
                ty: 0xb3e5ff,
                error: 0xffa5aa,
                warning: 0xffde86,
            }
            .theme(),
            ThemeName::GruvboxDark => Palette {
                background: 0x282828,
                panel: 0x32302f,
                text: 0xebdbb2,
                accent: 0xfabd2f,
                keyword: 0xfb4934,
                string: 0xb8bb26,
                number: 0xd3869b,
                ty: 0x83a598,
                error: 0xfb4934,
                warning: 0xfabd2f,
            }
            .theme(),
            ThemeName::GruvboxLight => Palette {
                background: 0xfbf1c7,
                panel: 0xf2e5bc,
                text: 0x3c3836,
                accent: 0x8f3f00,
                keyword: 0x9d0006,
                string: 0x427b58,
                number: 0x8f3f71,
                ty: 0x076678,
                error: 0x9d0006,
                warning: 0x8f3f00,
            }
            .theme(),
            ThemeName::Nord => Palette {
                background: 0x2e3440,
                panel: 0x3b4252,
                text: 0xeceff4,
                accent: 0x88c0d0,
                keyword: 0x81a1c1,
                string: 0xa3be8c,
                number: 0xb48ead,
                ty: 0x8fbcbb,
                error: 0xe18a91,
                warning: 0xebcb8b,
            }
            .theme(),
            ThemeName::TokyoNight => Palette {
                background: 0x1a1b26,
                panel: 0x24283b,
                text: 0xc0caf5,
                accent: 0x7aa2f7,
                keyword: 0xbb9af7,
                string: 0x9ece6a,
                number: 0xff9e64,
                ty: 0x2ac3de,
                error: 0xf7768e,
                warning: 0xe0af68,
            }
            .theme(),
            ThemeName::CatppuccinMocha => Palette {
                background: 0x1e1e2e,
                panel: 0x181825,
                text: 0xcdd6f4,
                accent: 0x89b4fa,
                keyword: 0xcba6f7,
                string: 0xa6e3a1,
                number: 0xfab387,
                ty: 0x94e2d5,
                error: 0xf38ba8,
                warning: 0xf9e2af,
            }
            .theme(),
            ThemeName::RosePine => Palette {
                background: 0x191724,
                panel: 0x1f1d2e,
                text: 0xe0def4,
                accent: 0xebbcba,
                keyword: 0xc4a7e7,
                string: 0xf6c177,
                number: 0xebbcba,
                ty: 0x9ccfd8,
                error: 0xeb6f92,
                warning: 0xf6c177,
            }
            .theme(),
            ThemeName::SolarizedDark => Palette {
                background: 0x002b36,
                panel: 0x073642,
                text: 0xaabfc0,
                accent: 0x67c7c0,
                keyword: 0x76bded,
                string: 0x8ebcbc,
                number: 0xcf9eea,
                ty: 0xd7cc76,
                error: 0xf18b81,
                warning: 0xe6bf74,
            }
            .theme(),
            ThemeName::SolarizedLight => Palette {
                background: 0xfdf6e3,
                panel: 0xeee8d5,
                text: 0x42585f,
                accent: 0x146b68,
                keyword: 0x205f93,
                string: 0x156963,
                number: 0x754276,
                ty: 0x614e20,
                error: 0xa12928,
                warning: 0x875500,
            }
            .theme(),
        };
        let colors = &appearance.colors;
        if let Some(background) = hex_color(&colors.background).map(rgb) {
            theme.background = background;
        }
        if let Some(panel) = hex_color(&colors.panel).map(rgb) {
            theme.panel = panel;
            theme.raised = mix(panel, theme.text, 0.08);
            theme.hover = mix(panel, theme.text, 0.13);
        }
        if let Some(accent) = hex_color(&appearance.accent).map(rgb) {
            theme.accent = accent;
            theme.selection = mix(theme.background, accent, 0.23);
        }
        for (target, value) in [
            (&mut theme.title, &colors.title),
            (&mut theme.text, &colors.text),
            (&mut theme.muted, &colors.muted),
            (&mut theme.border, &colors.border),
            (&mut theme.selection, &colors.selection),
            (&mut theme.line, &colors.line),
            (&mut theme.keyword, &colors.keyword),
            (&mut theme.string, &colors.string),
            (&mut theme.number, &colors.number),
            (&mut theme.ty, &colors.ty),
            (&mut theme.error, &colors.error),
            (&mut theme.warning, &colors.warning),
        ] {
            if let Some(color) = hex_color(value) {
                *target = rgb(color);
            }
        }
        theme
    }
}

struct Palette {
    background: u32,
    panel: u32,
    text: u32,
    accent: u32,
    keyword: u32,
    string: u32,
    number: u32,
    ty: u32,
    error: u32,
    warning: u32,
}

impl Palette {
    fn theme(self) -> Theme {
        let background = rgb(self.background);
        let panel = rgb(self.panel);
        let text = rgb(self.text);
        let accent = rgb(self.accent);
        Theme {
            background,
            panel,
            text,
            accent,
            title: mix(panel, text, 0.035),
            raised: mix(panel, text, 0.072),
            hover: mix(panel, text, 0.115),
            border: mix(panel, text, 0.16),
            guide: mix(background, text, 0.18),
            muted: mix(background, text, 0.74),
            faint: mix(background, text, 0.58),
            selection: mix(background, accent, 0.25),
            line: mix(background, accent, 0.10),
            keyword: rgb(self.keyword),
            string: rgb(self.string),
            number: rgb(self.number),
            ty: rgb(self.ty),
            error: rgb(self.error),
            warning: rgb(self.warning),
        }
    }
}

const fn rgb(value: u32) -> Color {
    Color((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

fn mix(Color(r, g, b): Color, Color(ar, ag, ab): Color, t: f32) -> Color {
    let channel = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color(channel(r, ar), channel(g, ag), channel(b, ab))
}

impl Theme {
    pub fn setting_color(self, key: &str) -> Option<Color> {
        if key == "appearance.accent" {
            return Some(self.accent);
        }
        Some(match key.strip_prefix("appearance.colors.")? {
            "background" => self.background,
            "panel" => self.panel,
            "title" => self.title,
            "text" => self.text,
            "muted" => self.muted,
            "border" => self.border,
            "selection" => self.selection,
            "line" => self.line,
            "keyword" => self.keyword,
            "string" => self.string,
            "number" => self.number,
            "ty" => self.ty,
            "error" => self.error,
            "warning" => self.warning,
            _ => return None,
        })
    }

    pub fn terminal(
        self,
        fg: xenia_terminal::TerminalColor,
        bg: xenia_terminal::TerminalColor,
        inverse: bool,
    ) -> (Color, Color) {
        use xenia_terminal::TerminalColor::*;
        let value = |color, fallback| match color {
            Default => fallback,
            Rgb(r, g, b) => Color(r, g, b),
            Idx(i @ 0..=15) => [
                self.background,
                self.error,
                self.string,
                self.warning,
                self.ty,
                self.ty,
                mix(self.string, self.ty, 0.50),
                self.text,
                self.faint,
                self.error,
                self.accent,
                self.number,
                mix(self.ty, self.text, 0.23),
                self.keyword,
                mix(self.string, self.text, 0.23),
                self.text,
            ][usize::from(i)],
            Idx(i @ 16..=231) => {
                let x = i - 16;
                let step = |v| if v == 0 { 0 } else { 55 + v * 40 };
                Color(step(x / 36), step(x / 6 % 6), step(x % 6))
            }
            Idx(i) => {
                let l = 8 + (i - 232) * 10;
                Color(l, l, l)
            }
        };
        let (fg, bg) = (value(fg, self.text), value(bg, self.background));
        if inverse { (bg, fg) } else { (fg, bg) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_use_distinct_backgrounds_and_accept_overrides() {
        let mut appearance = Appearance::default();
        for (index, &preset) in ThemeName::ALL.iter().enumerate() {
            let theme = Theme::with_preset(&appearance, preset);
            assert!(ThemeName::ALL[..index].iter().all(|other| {
                Theme::with_preset(&appearance, *other).background != theme.background
            }));
        }
        appearance.theme = ThemeName::Frost;
        appearance.accent = "#6172A0".into();
        appearance.colors.selection = "#BBBBBB".into();
        appearance.colors.keyword = "#102030".into();
        let theme = Theme::new(&appearance);
        assert!(theme.accent == rgb(0x6172A0));
        assert!(theme.selection == rgb(0xBBBBBB));
        assert!(theme.keyword == rgb(0x102030));
        assert!(theme.setting_color("appearance.colors.keyword") == Some(theme.keyword));
    }
}
