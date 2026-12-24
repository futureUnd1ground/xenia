use crate::native::*;
use std::{ffi::CStr, ops::Range, ptr::null_mut};
use xenia_editor::IconStyle;
use xenia_render::Color;

pub struct Paint {
    snapshot: Ptr,
    layout: Ptr,
    font: Ptr,
    icons: IconStyle,
}

impl Paint {
    pub fn new(snapshot: Ptr, widget: Ptr, icons: IconStyle) -> Self {
        unsafe {
            let layout = gtk_widget_create_pango_layout(widget, std::ptr::null());
            pango_layout_set_single_paragraph_mode(layout, 1);
            Self {
                snapshot,
                layout,
                font: pango_font_description_new(),
                icons,
            }
        }
    }

    pub fn font(&self, family: &CStr, size: f32, weight: i32) {
        unsafe {
            pango_font_description_set_family(self.font, family.as_ptr());
            pango_font_description_set_absolute_size(self.font, f64::from(size) * 1024.0);
            pango_font_description_set_weight(self.font, weight);
            pango_layout_set_font_description(self.layout, self.font);
        }
    }

    fn set_text(&self, text: &str, width: f32) {
        unsafe {
            pango_layout_set_width(
                self.layout,
                if width < 0.0 {
                    -1
                } else {
                    (width * 1024.0) as i32
                },
            );
            pango_layout_set_ellipsize(self.layout, if width < 0.0 { 0 } else { 3 });
            pango_layout_set_attributes(self.layout, null_mut());
            pango_layout_set_auto_dir(self.layout, 1);
            pango_layout_set_text(self.layout, text.as_ptr().cast(), text.len() as i32);
        }
    }

    pub fn measure(&self, text: &str) -> (f32, f32) {
        self.set_text(text, -1.0);
        let (mut width, mut height) = (0, 0);
        unsafe {
            pango_layout_get_pixel_size(self.layout, &mut width, &mut height);
        }
        (width as f32, height as f32)
    }

    pub fn text(&self, x: f32, y: f32, text: &str, color: Color) {
        self.bounded(x, y, -1.0, text, color);
    }

    pub fn bounded(&self, x: f32, y: f32, width: f32, text: &str, color: Color) {
        if width == 0.0 || text.is_empty() || self.snapshot.is_null() {
            return;
        }
        self.set_text(text, width);
        self.draw_layout(x, y, color);
    }

    pub fn code(&self, text: &str, runs: &[(Range<usize>, Color)], ligatures: bool) {
        self.set_text(text, -1.0);
        unsafe {
            pango_layout_set_auto_dir(self.layout, 0);
            let attributes = pango_attr_list_new();
            let features = if ligatures {
                c"kern=1,liga=1,calt=1"
            } else {
                c"kern=1,liga=0,calt=0"
            };
            pango_attr_list_insert(attributes, pango_attr_font_features_new(features.as_ptr()));
            for (range, Color(r, g, b)) in runs {
                let attr = pango_attr_foreground_new(
                    u16::from(*r) * 257,
                    u16::from(*g) * 257,
                    u16::from(*b) * 257,
                );
                (*attr).start = range.start as u32;
                (*attr).end = range.end as u32;
                pango_attr_list_insert(attributes, attr);
            }
            pango_layout_set_attributes(self.layout, attributes);
            pango_attr_list_unref(attributes);
        }
    }

    pub fn x(&self, index: usize) -> f32 {
        let mut pos = ImRect {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        };
        unsafe {
            pango_layout_index_to_pos(self.layout, index as i32, &mut pos);
        }
        pos.x as f32 / 1024.0
    }

    pub fn index_at(&self, x: f32) -> (usize, bool) {
        let (mut index, mut trailing) = (0, 0);
        unsafe {
            pango_layout_xy_to_index(
                self.layout,
                (x * 1024.0) as i32,
                0,
                &mut index,
                &mut trailing,
            );
        }
        (index as usize, trailing != 0)
    }

    pub fn draw_layout(&self, x: f32, y: f32, color: Color) {
        unsafe {
            gtk_snapshot_save(self.snapshot);
            gtk_snapshot_translate(self.snapshot, &Point { x, y });
            gtk_snapshot_append_layout(self.snapshot, self.layout, &rgba(color, 1.0));
            gtk_snapshot_restore(self.snapshot);
        }
    }

    pub fn texture(&self, texture: Ptr, rect: Rect) {
        unsafe {
            gtk_snapshot_append_texture(self.snapshot, texture, &rect);
        }
    }

    pub fn surface(&self, rect: Rect, color: Color) {
        self.alpha_rect(rect, color, 1.0);
    }

    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        self.surface(Rect { x, y, w, h }, color);
    }

    pub fn alpha_rect(&self, bounds: Rect, color: Color, alpha: f32) {
        if bounds.w > 0.0 && bounds.h > 0.0 {
            unsafe {
                gtk_snapshot_append_color(self.snapshot, &rgba(color, alpha), &bounds);
            }
        }
    }

    pub fn clip(&self, rect: Rect) {
        unsafe {
            gtk_snapshot_push_clip(
                self.snapshot,
                &Rect {
                    w: rect.w.max(0.0),
                    h: rect.h.max(0.0),
                    ..rect
                },
            );
        }
    }

    pub fn pop(&self) {
        unsafe {
            gtk_snapshot_pop(self.snapshot);
        }
    }

    pub fn icon(&self, icon: crate::icons::Icon, x: f32, y: f32, color: Color) {
        let bounds = Rect {
            x: x.floor(),
            y: y.floor(),
            w: 16.0,
            h: 16.0,
        };
        unsafe {
            gtk_snapshot_save(self.snapshot);
            gtk_snapshot_translate(
                self.snapshot,
                &Point {
                    x: bounds.x,
                    y: bounds.y,
                },
            );
            let pen = gtk_snapshot_append_cairo(
                self.snapshot,
                &Rect {
                    x: 0.0,
                    y: 0.0,
                    ..bounds
                },
            );
            crate::icons::draw(pen, icon, color, self.icons);
            cairo_destroy(pen);
            gtk_snapshot_restore(self.snapshot);
        }
    }
}

impl Drop for Paint {
    fn drop(&mut self) {
        unsafe {
            pango_font_description_free(self.font);
            g_object_unref(self.layout);
        }
    }
}

fn rgba(Color(r, g, b): Color, a: f32) -> Rgba {
    Rgba {
        r: f32::from(r) / 255.0,
        g: f32::from(g) / 255.0,
        b: f32::from(b) / 255.0,
        a,
    }
}
