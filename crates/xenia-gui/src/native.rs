use std::ffi::{c_char, c_void};
pub type Ptr = *mut c_void;
pub type Callback = unsafe extern "C" fn();

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
#[repr(C)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}
#[repr(C)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}
#[repr(C)]
pub struct ImRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
#[repr(C)]
pub struct TypeQuery {
    pub kind: usize,
    pub name: *const c_char,
    pub class: u32,
    pub instance: u32,
}
#[repr(C)]
pub struct KeymapKey {
    pub keycode: u32,
    pub group: i32,
    pub level: i32,
}

// The public C layout from gobject.h and gtkwidget.h, including reserved slots.
#[repr(C)]
pub struct WidgetClass {
    pub object_class: [usize; 17],
    pub before_snapshot: [usize; 23],
    pub snapshot: Option<unsafe extern "C" fn(Ptr, Ptr)>,
    pub after_snapshot: [usize; 10],
}

#[repr(C)]
pub struct Attribute {
    pub class: Ptr,
    pub start: u32,
    pub end: u32,
}

#[repr(C)]
pub struct List {
    pub data: Ptr,
    pub next: *mut List,
}

unsafe extern "C" {
    pub fn gtk_init_check() -> i32;
    pub fn gtk_window_new() -> Ptr;
    pub fn gtk_window_set_title(window: Ptr, title: *const c_char);
    pub fn gtk_window_set_default_size(window: Ptr, width: i32, height: i32);
    pub fn gtk_window_set_child(window: Ptr, child: Ptr);
    pub fn gtk_window_present(window: Ptr);
    pub fn gtk_window_destroy(window: Ptr);
    pub fn gtk_widget_get_type() -> usize;
    pub fn gtk_widget_set_focusable(widget: Ptr, focus: i32);
    pub fn gtk_widget_grab_focus(widget: Ptr) -> i32;
    pub fn gtk_widget_queue_draw(widget: Ptr);
    pub fn gtk_widget_get_width(widget: Ptr) -> i32;
    pub fn gtk_widget_get_height(widget: Ptr) -> i32;
    pub fn gtk_widget_get_display(widget: Ptr) -> Ptr;
    pub fn gtk_widget_get_clipboard(widget: Ptr) -> Ptr;
    pub fn gtk_widget_create_pango_layout(widget: Ptr, value: *const c_char) -> Ptr;
    pub fn gtk_widget_add_controller(widget: Ptr, controller: Ptr);
    pub fn gtk_widget_add_tick_callback(
        widget: Ptr,
        callback: unsafe extern "C" fn(Ptr, Ptr, Ptr) -> i32,
        data: Ptr,
        done: Ptr,
    ) -> u32;
    pub fn gtk_widget_remove_tick_callback(widget: Ptr, id: u32);
    pub fn gtk_widget_set_cursor_from_name(widget: Ptr, name: *const c_char);
    pub fn gtk_event_controller_key_new() -> Ptr;
    pub fn gtk_event_controller_focus_new() -> Ptr;
    pub fn gtk_event_controller_get_current_event(controller: Ptr) -> Ptr;
    pub fn gdk_key_event_get_consumed_modifiers(event: Ptr) -> u32;
    pub fn gtk_event_controller_scroll_get_unit(controller: Ptr) -> u32;
    pub fn gtk_im_context_filter_keypress(context: Ptr, event: Ptr) -> i32;
    pub fn gtk_im_context_focus_in(context: Ptr);
    pub fn gtk_im_context_focus_out(context: Ptr);
    pub fn gtk_drop_target_new(value: usize, action: u32) -> Ptr;
    pub fn gdk_file_list_get_type() -> usize;
    pub fn gdk_file_list_get_files(files: Ptr) -> *mut List;
    pub fn g_value_get_boxed(value: Ptr) -> Ptr;
    pub fn g_file_get_path(file: Ptr) -> *mut c_char;
    pub fn gtk_event_controller_get_current_event_state(controller: Ptr) -> u32;
    pub fn gtk_event_controller_scroll_new(flags: u32) -> Ptr;
    pub fn gtk_event_controller_motion_new() -> Ptr;
    pub fn gtk_gesture_click_new() -> Ptr;
    pub fn gtk_gesture_single_set_button(gesture: Ptr, button: u32);
    pub fn gtk_im_multicontext_new() -> Ptr;
    pub fn gtk_im_context_set_client_widget(context: Ptr, widget: Ptr);
    pub fn gtk_im_context_set_cursor_location(context: Ptr, rect: *const ImRect);
    pub fn gtk_im_context_get_preedit_string(
        context: Ptr,
        text: *mut *mut c_char,
        attrs: Ptr,
        cursor: Ptr,
    );
    pub fn gtk_im_context_reset(context: Ptr);
    pub fn gtk_snapshot_save(snapshot: Ptr);
    pub fn gtk_snapshot_restore(snapshot: Ptr);
    pub fn gtk_snapshot_translate(snapshot: Ptr, point: *const Point);
    pub fn gtk_snapshot_push_clip(snapshot: Ptr, bounds: *const Rect);
    pub fn gtk_snapshot_pop(snapshot: Ptr);
    pub fn gtk_snapshot_append_color(snapshot: Ptr, color: *const Rgba, rect: *const Rect);
    pub fn g_bytes_new_with_free_func(
        bytes: *const u8,
        size: usize,
        destroy: unsafe extern "C" fn(Ptr),
        data: Ptr,
    ) -> Ptr;
    pub fn g_bytes_unref(bytes: Ptr);
    pub fn gdk_memory_texture_new(
        width: i32,
        height: i32,
        format: i32,
        bytes: Ptr,
        stride: usize,
    ) -> Ptr;
    pub fn gtk_snapshot_append_texture(snapshot: Ptr, texture: Ptr, bounds: *const Rect);
    pub fn gtk_snapshot_append_cairo(snapshot: Ptr, rect: *const Rect) -> Ptr;
    pub fn cairo_set_source_rgb(context: Ptr, r: f64, g: f64, b: f64);
    pub fn cairo_set_line_width(context: Ptr, width: f64);
    pub fn cairo_set_line_join(context: Ptr, join: i32);
    pub fn cairo_set_line_cap(context: Ptr, cap: i32);
    pub fn cairo_move_to(context: Ptr, x: f64, y: f64);
    pub fn cairo_line_to(context: Ptr, x: f64, y: f64);
    pub fn cairo_arc(context: Ptr, x: f64, y: f64, radius: f64, start: f64, end: f64);
    pub fn cairo_rectangle(context: Ptr, x: f64, y: f64, width: f64, height: f64);
    pub fn cairo_new_sub_path(context: Ptr);
    pub fn cairo_stroke(context: Ptr);
    pub fn cairo_fill_preserve(context: Ptr);
    pub fn cairo_set_source_rgba(context: Ptr, r: f64, g: f64, b: f64, a: f64);
    pub fn cairo_destroy(context: Ptr);
    pub fn pango_font_description_set_weight(description: Ptr, weight: i32);
    pub fn pango_layout_set_width(layout: Ptr, width: i32);
    pub fn pango_layout_set_ellipsize(layout: Ptr, value: i32);
    pub fn pango_layout_set_single_paragraph_mode(layout: Ptr, enabled: i32);
    pub fn pango_layout_set_auto_dir(layout: Ptr, enabled: i32);
    pub fn pango_layout_index_to_pos(layout: Ptr, index: i32, pos: *mut ImRect);
    pub fn pango_layout_xy_to_index(
        layout: Ptr,
        x: i32,
        y: i32,
        index: *mut i32,
        trailing: *mut i32,
    ) -> i32;
    pub fn pango_layout_set_attributes(layout: Ptr, attributes: Ptr);
    pub fn pango_attr_list_new() -> Ptr;
    pub fn pango_attr_list_insert(list: Ptr, attr: *mut Attribute);
    pub fn pango_attr_list_unref(list: Ptr);
    pub fn pango_attr_font_features_new(features: *const c_char) -> *mut Attribute;
    pub fn pango_attr_foreground_new(r: u16, g: u16, b: u16) -> *mut Attribute;
    pub fn gtk_snapshot_append_layout(snapshot: Ptr, layout: Ptr, color: *const Rgba);
    pub fn pango_layout_set_text(layout: Ptr, text: *const c_char, length: i32);
    pub fn pango_layout_set_font_description(layout: Ptr, description: Ptr);
    pub fn pango_layout_get_pixel_size(layout: Ptr, width: *mut i32, height: *mut i32);
    pub fn pango_font_description_new() -> Ptr;
    pub fn pango_font_description_free(description: Ptr);
    pub fn pango_font_description_set_family(description: Ptr, family: *const c_char);
    pub fn pango_font_description_set_absolute_size(description: Ptr, size: f64);
    pub fn gdk_keyval_name(keyval: u32) -> *const c_char;
    pub fn gdk_keyval_to_unicode(keyval: u32) -> u32;
    pub fn gdk_display_map_keycode(
        display: Ptr,
        keycode: u32,
        keys: *mut *mut KeymapKey,
        values: *mut *mut u32,
        count: *mut i32,
    ) -> i32;
    pub fn gdk_clipboard_set_text(clipboard: Ptr, text: *const c_char);
    pub fn gdk_clipboard_read_text_async(
        clipboard: Ptr,
        cancellable: Ptr,
        callback: unsafe extern "C" fn(Ptr, Ptr, Ptr),
        data: Ptr,
    );
    pub fn gdk_clipboard_read_text_finish(clipboard: Ptr, result: Ptr, error: Ptr) -> *mut c_char;
    pub fn gdk_frame_clock_get_frame_time(clock: Ptr) -> i64;
    pub fn g_object_ref(object: Ptr) -> Ptr;
    pub fn g_object_unref(object: Ptr);
    pub fn g_object_set_data(object: Ptr, key: *const c_char, data: Ptr);
    pub fn g_object_get_data(object: Ptr, key: *const c_char) -> Ptr;
    pub fn g_object_new_with_properties(kind: usize, count: u32, names: Ptr, values: Ptr) -> Ptr;
    pub fn g_type_query(kind: usize, query: *mut TypeQuery);
    pub fn g_type_register_static_simple(
        parent: usize,
        name: *const c_char,
        class_size: u32,
        init: unsafe extern "C" fn(Ptr, Ptr),
        instance_size: u32,
        instance_init: Ptr,
        flags: u32,
    ) -> usize;
    pub fn g_signal_connect_data(
        object: Ptr,
        signal: *const c_char,
        callback: Callback,
        data: Ptr,
        destroy: Ptr,
        flags: u32,
    ) -> usize;
    pub fn g_set_prgname(name: *const std::ffi::c_char);
    pub fn g_set_application_name(name: *const std::ffi::c_char);
    pub fn g_main_loop_new(context: Ptr, running: i32) -> Ptr;
    pub fn g_main_loop_run(main_loop: Ptr);
    pub fn g_main_loop_quit(main_loop: Ptr);
    pub fn g_main_loop_unref(main_loop: Ptr);
    pub fn g_timeout_add(ms: u32, callback: unsafe extern "C" fn(Ptr) -> i32, data: Ptr) -> u32;
    pub fn g_source_remove(id: u32) -> i32;
    pub fn g_free(pointer: Ptr);
}
