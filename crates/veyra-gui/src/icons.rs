use crate::native::*;
use std::f64::consts::TAU;
use veyra_render::Color;

#[derive(Clone, Copy)]
pub enum Icon {
    Mark,
    Project,
    Folder,
    File,
    Find,
    Branch,
    Blocks,
    Assistant,
    Chevron,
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

pub fn draw(pen: Ptr, icon: Icon, Color(r, g, b): Color) {
    unsafe {
        cairo_set_source_rgb(
            pen,
            f64::from(r) / 255.0,
            f64::from(g) / 255.0,
            f64::from(b) / 255.0,
        );
        cairo_set_line_width(pen, 1.25);
        cairo_set_line_join(pen, 1);
        cairo_set_line_cap(pen, 1);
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
                line(&[(6.0, 3.5), (6.0, 13.5)]);
            }
            Icon::Folder => line(&[
                (1.7, 12.8),
                (1.7, 4.0),
                (6.3, 4.0),
                (8.0, 5.6),
                (14.3, 5.6),
                (14.3, 12.8),
                (1.7, 12.8),
            ]),
            Icon::File => {
                line(&[
                    (4.0, 2.4),
                    (9.5, 2.4),
                    (12.6, 5.4),
                    (12.6, 13.6),
                    (4.0, 13.6),
                    (4.0, 2.4),
                ]);
                line(&[(9.3, 2.8), (9.3, 5.8), (12.0, 5.8)]);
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
            }
            Icon::Assistant => {
                line(&[
                    (8., 1.7),
                    (9.8, 6.2),
                    (14.3, 8.),
                    (9.8, 9.8),
                    (8., 14.3),
                    (6.2, 9.8),
                    (1.7, 8.),
                    (6.2, 6.2),
                    (8., 1.7),
                ]);
            }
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
                line(&[(8., 3.), (8., 13.)]);
            }
            Icon::Dock => {
                rect(2., 3., 12., 10.);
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
