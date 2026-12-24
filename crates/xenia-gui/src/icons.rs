use crate::native::*;
use std::f64::consts::TAU;
use xenia_editor::{FileIcons, IconStyle};
use xenia_render::Color;
use xenia_render::{FileKind, Theme};

#[derive(Clone, Copy)]
pub enum Icon {
    Mark,
    Project,
    Folder,
    File,
    CodeFile,
    TextFile,
    ConfigFile,
    ImageFile,
    Find,
    Branch,
    Blocks,
    Chevron,
    Left,
    Right,
    Up,
    Down,
    Plus,
    Close,
    Pin,
    Split,
    Dock,
    Outline,
    Terminal,
    Warning,
    Type,
    Function,
    Import,
    Gear,
}

pub fn file_icon(kind: FileKind, style: FileIcons, theme: Theme, fallback: Color) -> (Icon, Color) {
    if style == FileIcons::Plain {
        return (Icon::File, fallback);
    }
    let icon = match kind {
        FileKind::Code => Icon::CodeFile,
        FileKind::Text => Icon::TextFile,
        FileKind::Config => Icon::ConfigFile,
        FileKind::Image => Icon::ImageFile,
        FileKind::Other => Icon::File,
    };
    (icon, theme.file_color(kind, style, fallback))
}

pub fn draw(pen: Ptr, icon: Icon, Color(r, g, b): Color, style: IconStyle) {
    unsafe {
        let (r, g, b) = (
            f64::from(r) / 255.0,
            f64::from(g) / 255.0,
            f64::from(b) / 255.0,
        );
        cairo_set_source_rgb(pen, r, g, b);
        cairo_set_line_width(
            pen,
            match style {
                IconStyle::Outline => 1.25,
                IconStyle::Bold => 2.0,
                IconStyle::Solid => 1.55,
            },
        );
        cairo_set_line_join(pen, 1);
        cairo_set_line_cap(pen, 1);
        let fill = || {
            if style == IconStyle::Solid {
                cairo_set_source_rgba(pen, r, g, b, 0.34);
                cairo_fill_preserve(pen);
                cairo_set_source_rgb(pen, r, g, b);
            }
        };
        let line = |points: &[(f64, f64)]| {
            let ((x, y), rest) = points.split_first().unwrap();
            cairo_move_to(pen, *x, *y);
            for (x, y) in rest {
                cairo_line_to(pen, *x, *y);
            }
        };
        let rect = |x, y, w, h| cairo_rectangle(pen, x, y, w, h);
        let circle = |x, y, radius| {
            cairo_new_sub_path(pen);
            cairo_arc(pen, x, y, radius, 0.0, TAU);
        };
        match icon {
            Icon::Mark => {
                line(&[(2.0, 3.5), (7.5, 6.0), (7.5, 13.0), (2.0, 9.0), (2.0, 3.5)]);
                line(&[
                    (14.0, 3.5),
                    (10.4, 5.2),
                    (10.4, 11.0),
                    (14.0, 8.3),
                    (14.0, 3.5),
                ]);
            }
            Icon::Project => {
                rect(2.6, 3.5, 10.8, 10.0);
                fill();
                line(&[(6.0, 3.5), (6.0, 13.5)]);
            }
            Icon::Folder => {
                line(&[
                    (1.7, 12.8),
                    (1.7, 4.0),
                    (6.3, 4.0),
                    (8.0, 5.6),
                    (14.3, 5.6),
                    (14.3, 12.8),
                    (1.7, 12.8),
                ]);
                fill();
            }
            Icon::File | Icon::CodeFile | Icon::TextFile | Icon::ConfigFile | Icon::ImageFile => {
                line(&[
                    (3.2, 2.),
                    (9.5, 2.),
                    (12.8, 5.4),
                    (12.8, 14.),
                    (3.2, 14.),
                    (3.2, 2.),
                ]);
                fill();
                line(&[(9.3, 2.8), (9.3, 5.8), (12.0, 5.8)]);
                match icon {
                    Icon::CodeFile => {
                        line(&[(6.6, 7.7), (4.8, 9.5), (6.6, 11.3)]);
                        line(&[(9.3, 7.7), (11.1, 9.5), (9.3, 11.3)]);
                    }
                    Icon::TextFile => {
                        line(&[(5.3, 8.6), (10.7, 8.6)]);
                        line(&[(5.3, 11.), (9.2, 11.)]);
                    }
                    Icon::ConfigFile => {
                        line(&[(5.2, 8.2), (10.8, 8.2)]);
                        line(&[(5.2, 11.), (10.8, 11.)]);
                        line(&[(6.6, 7.2), (6.6, 9.2)]);
                        line(&[(9.3, 10.), (9.3, 12.)]);
                    }
                    Icon::ImageFile => line(&[
                        (5.3, 11.7),
                        (7.2, 8.3),
                        (9.0, 10.4),
                        (10.2, 9.0),
                        (11.3, 11.7),
                    ]),
                    _ => {}
                }
            }
            Icon::Find => {
                circle(6.7, 6.6, 4.1);
                line(&[(9.7, 9.6), (13.7, 13.4)]);
            }
            Icon::Branch => {
                circle(4.0, 3.5, 1.6);
                circle(4.0, 12.7, 1.6);
                circle(12.0, 4.5, 1.6);
                line(&[(4.0, 5.1), (4.0, 11.1)]);
                line(&[(12.0, 6.1), (11.4, 8.5), (9.0, 9.4), (4.2, 9.4)]);
            }
            Icon::Blocks => {
                for x in [2.4, 9.3] {
                    for y in [2.4, 9.3] {
                        rect(x, y, 4.2, 4.2);
                    }
                }
                fill();
            }
            Icon::Left | Icon::Right | Icon::Up => match icon {
                Icon::Left => {
                    line(&[(11., 4.), (6., 8.), (11., 12.)]);
                    line(&[(6., 8.), (14., 8.)]);
                }
                Icon::Right => {
                    line(&[(6., 4.), (11., 8.), (6., 12.)]);
                    line(&[(3., 8.), (11., 8.)]);
                }
                _ => {
                    line(&[(4., 7.), (8., 3.), (12., 7.)]);
                    line(&[(8., 3.), (8., 13.)]);
                }
            },
            Icon::Chevron => line(&[(6., 4.5), (9.5, 8.), (6., 11.5)]),
            Icon::Down => line(&[(4.5, 6.), (8., 9.5), (11.5, 6.)]),
            Icon::Plus => {
                line(&[(3.5, 8.), (12.5, 8.)]);
                line(&[(8., 3.5), (8., 12.5)]);
            }
            Icon::Close => {
                line(&[(4.5, 4.5), (11.5, 11.5)]);
                line(&[(11.5, 4.5), (4.5, 11.5)]);
            }
            Icon::Pin => {
                line(&[
                    (6., 2.5),
                    (10., 2.5),
                    (10.5, 7.),
                    (12., 9.),
                    (4., 9.),
                    (5.5, 7.),
                    (6., 2.5),
                ]);
                line(&[(8., 9.), (8., 13.5)]);
            }
            Icon::Split => {
                rect(2., 3., 12., 10.);
                fill();
                line(&[(8., 3.), (8., 13.)]);
            }
            Icon::Dock => {
                rect(2., 3., 12., 10.);
                fill();
                line(&[(2., 9.), (14., 9.)]);
            }
            Icon::Outline => {
                for y in [4.5, 8., 11.5] {
                    line(&[(5.5, y), (13.5, y)]);
                    circle(2.7, y, 0.35);
                }
            }
            Icon::Terminal => {
                rect(1.7, 3.0, 12.6, 10.0);
                fill();
                line(&[(4.5, 6.0), (6.6, 8.0), (4.5, 10.0)]);
                line(&[(8.4, 10.), (11.3, 10.)]);
            }
            Icon::Warning => {
                line(&[(8., 2.3), (14.3, 13.), (1.7, 13.), (8., 2.3)]);
                line(&[(8., 6.0), (8., 9.)]);
                circle(8., 11., 0.3);
            }
            Icon::Type => {
                line(&[
                    (8., 2.),
                    (13.4, 5.),
                    (13.4, 11.),
                    (8., 14.),
                    (2.6, 11.),
                    (2.6, 5.),
                    (8., 2.),
                ]);
                line(&[(2.6, 5.), (8., 8.), (13.4, 5.)]);
                line(&[(8., 8.), (8., 14.)]);
            }
            Icon::Function => {
                line(&[
                    (11.5, 3.),
                    (9.0, 3.0),
                    (7.7, 4.5),
                    (6.3, 11.6),
                    (5.0, 13.),
                    (3.4, 13.),
                ]);
                line(&[(5.6, 7.3), (10.0, 7.3)]);
            }
            Icon::Import => {
                line(&[(3.5, 9.7), (3.5, 13.), (12.5, 13.), (12.5, 9.7)]);
                line(&[(8., 2.7), (8., 10.)]);
                line(&[(5.3, 7.4), (8., 10.), (10.7, 7.4)]);
            }
            Icon::Gear => {
                circle(8., 8., 2.2);
                circle(8., 8., 5.);
                for (x, y, a, b) in [
                    (8., 1., 8., 3.),
                    (8., 13., 8., 15.),
                    (1., 8., 3., 8.),
                    (13., 8., 15., 8.),
                ] {
                    line(&[(x, y), (a, b)]);
                }
            }
        }
        cairo_stroke(pen);
    }
}
