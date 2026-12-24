use crate::Color;
use veyra_config::{Appearance, ThemeName};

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
        let mut theme = match appearance.theme {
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
        };
        if let Some(accent) = appearance
            .accent
            .strip_prefix('#')
            .filter(|value| value.len() == 6)
            .and_then(|value| u32::from_str_radix(value, 16).ok())
        {
            theme.accent = rgb(accent);
            theme.selection = mix(theme.background, theme.accent, 0.23);
        }
        theme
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
    pub fn terminal(
        self,
        fg: veyra_terminal::TerminalColor,
        bg: veyra_terminal::TerminalColor,
        inverse: bool,
    ) -> (Color, Color) {
        use veyra_terminal::TerminalColor::*;
        let value = |color, fallback| match color {
            Default => fallback,
            Rgb(r, g, b) => Color(r, g, b),
            Idx(i @ 0..=15) => [
                self.background,
                self.error,
                self.string,
                self.warning,
                rgb(0x91b2d8),
                self.ty,
                rgb(0x95c6c1),
                self.text,
                self.faint,
                self.error,
                self.accent,
                self.number,
                rgb(0xb1c8ec),
                self.keyword,
                rgb(0xb3e0d8),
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
