mod icons;
mod native;
mod paint;
mod scene;

use native::*;
use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, CString, c_char},
    io,
    path::PathBuf,
    ptr::null_mut,
    time::{Duration, Instant},
};
use xenia_editor::{Editor, Effect, Key, Mode, PanelFocus, Selection, SplitAxis, Vim};

const APP: &CStr = c"xenia-state";

#[derive(Clone, Copy)]
struct Hit {
    rect: Rect,
    action: HitAction,
}

#[derive(Clone, Copy)]
enum HitAction {
    Command(&'static str),
    Tab { pane: usize, index: usize },
    CloseTab { pane: usize, index: usize },
    Pin(usize),
    MoveTab { pane: usize, index: usize },
    New(usize),
    Tree(usize),
    TreeFolder(usize),
    TreeProject(usize),
    GitDiff(usize),
    GitStage(usize, bool),
    Extension(usize),
    Symbol { pane: usize, offset: usize },
    Problem(usize),
    Pane(usize),
    Prompt(usize),
    Row { pane: usize, line: usize },
    Resize(Resize),
    Terminal,
    Dismiss,
    Context(usize),
    SettingsCategory(Option<&'static str>),
    SettingReset(usize),
}

#[derive(Clone, Copy)]
enum Resize {
    Sidebar,
    Outline,
    Dock,
    Split,
}

#[derive(Clone, Copy)]
enum Drag {
    Text {
        pane: usize,
        line: usize,
        x: f32,
        rectangular: bool,
    },
    Tab {
        pane: usize,
        index: usize,
        x: f32,
        y: f32,
    },
    Resize {
        kind: Resize,
        x: f32,
        y: f32,
        value: f32,
    },
}

struct Context {
    x: f32,
    y: f32,
    items: Vec<(&'static str, HitAction)>,
    selected: usize,
}

struct CaretMotion {
    pane: usize,
    tab: u64,
    shown: (f32, f32),
    target: (f32, f32),
}

struct App {
    editor: Editor,
    widget: Ptr,
    main_loop: Ptr,
    im: Ptr,
    preedit: String,
    hits: Vec<Hit>,
    row_height: f32,
    cell_width: f32,
    display_top: [f32; 2],
    pointer_pane: usize,
    dragging: Option<Drag>,
    pointer: (f32, f32),
    editor_bounds: Rect,
    pane_bounds: [Rect; 2],
    code_bounds: [Rect; 2],
    tree_top: usize,
    outline_top: usize,
    wheel: (f64, f64),
    context: Option<Context>,
    textures: [(u64, Ptr); 2],
    animation: f32,
    caret_motion: Option<CaretMotion>,
    caret_drawn: bool,
    tick_id: Cell<u32>,
    sidebar_width: f32,
    time: i64,
    last_edit: Instant,
    cursor_visible: bool,
    measuring: Option<Measurement>,
}

pub struct MeasurementOptions {
    pub path: PathBuf,
    pub launch: Instant,
    pub keyboard: bool,
}

struct Measurement {
    keyboard: bool,
    path: PathBuf,
    launch: Instant,
    first_frame: Option<Duration>,
    first_document: Option<Duration>,
    frames: Vec<f64>,
    input: Vec<f64>,
    snapshots: Vec<f64>,
    pending: Option<Instant>,
    step: usize,
}

impl Measurement {
    fn feed(&mut self, editor: &mut Editor, first_frame: bool, frame_ms: f64) -> bool {
        if first_frame && self.first_frame.is_none() {
            self.first_frame = Some(self.launch.elapsed());
        }
        if first_frame
            && self.first_document.is_none()
            && !editor.busy()
            && editor.document().path().is_some()
        {
            self.first_document = Some(self.launch.elapsed());
        }
        if self.first_document.is_none() {
            return false;
        }
        if self.keyboard {
            self.frames.push(frame_ms);
            return false;
        }
        if self.step >= 124 {
            return false;
        }
        if self.step > 4 {
            self.frames.push(frame_ms);
        }
        self.step += 1;
        if self.step > 4 && self.step.is_multiple_of(3) {
            self.pending = Some(Instant::now());
            editor.text("a");
        } else if self.step > 5 && self.step % 3 == 1 {
            editor.command("undo");
        }
        editor.scroll(0, 1);
        true
    }

    fn report(&self) -> io::Result<()> {
        fn quantile(values: &[f64], percentile: f64) -> f64 {
            let mut values = values.to_vec();
            values.sort_by(f64::total_cmp);
            values
                .get(((values.len().saturating_sub(1)) as f64 * percentile).round() as usize)
                .copied()
                .unwrap_or_default()
        }
        let ram = std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|status| {
                status
                    .lines()
                    .find(|line| line.starts_with("VmRSS:"))
                    .and_then(|line| line.split_whitespace().nth(1)?.parse::<u64>().ok())
            })
            .unwrap_or(0);
        let first = self.first_frame.unwrap_or_default().as_secs_f64() * 1000.0;
        let open = self.first_document.unwrap_or_default().as_secs_f64() * 1000.0;
        let fps = if self.frames.is_empty() {
            0.0
        } else {
            1000.0 * self.frames.len() as f64 / self.frames.iter().sum::<f64>()
        };
        std::fs::write(
            &self.path,
            format!(
                "startup_to_first_snapshot_ms={first:.3}\nstartup_to_loaded_document_ms={open:.3}\nframe_clock_fps={fps:.3}\nframe_p95_ms={:.3}\nsnapshot_p95_ms={:.3}\ninput_to_snapshot_p50_ms={:.3}\ninput_to_snapshot_p95_ms={:.3}\ninput_samples={}\ninput_origin={}\nrss_kib={ram}\n",
                quantile(&self.frames, 0.95),
                quantile(&self.snapshots, 0.95),
                quantile(&self.input, 0.5),
                quantile(&self.input, 0.95),
                self.input.len(),
                if self.keyboard {
                    "gtk-keyboard"
                } else {
                    "synthetic-editor"
                },
            ),
        )
    }
}

impl Drop for App {
    fn drop(&mut self) {
        for (_, texture) in self.textures {
            if !texture.is_null() {
                unsafe {
                    g_object_unref(texture);
                }
            }
        }
    }
}

fn state(widget: Ptr) -> Option<&'static RefCell<App>> {
    unsafe { (g_object_get_data(widget, APP.as_ptr()) as *const RefCell<App>).as_ref() }
}

impl App {
    fn repaint(&self) {
        unsafe {
            if self.tick_id.get() == 0 {
                self.tick_id.set(gtk_widget_add_tick_callback(
                    self.widget,
                    tick,
                    null_mut(),
                    null_mut(),
                ));
            }
            gtk_widget_queue_draw(self.widget);
        }
    }

    fn input_activity(&mut self, began: Instant) {
        if let Some(measurement) = &mut self.measuring
            && measurement.keyboard
            && measurement.first_document.is_some()
        {
            measurement.pending.get_or_insert(began);
        }
        self.activity();
    }

    fn activity(&mut self) {
        self.last_edit = Instant::now();
        self.cursor_visible = true;
        self.repaint();
    }

    fn effect(&mut self, effect: Option<Effect>) {
        unsafe {
            match effect {
                Some(Effect::Quit) => g_main_loop_quit(self.main_loop),
                Some(Effect::Copy(text)) => {
                    let text = CString::new(text.replace('\0', "�")).unwrap();
                    gdk_clipboard_set_text(gtk_widget_get_clipboard(self.widget), text.as_ptr());
                }
                Some(Effect::Paste) => {
                    gdk_clipboard_read_text_async(
                        gtk_widget_get_clipboard(self.widget),
                        null_mut(),
                        clipboard,
                        g_object_ref(self.widget),
                    );
                }
                None => {}
            }
        }
    }

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .copied()
            .find(|h| h.rect.contains((x, y)))
    }

    fn command(&mut self, command: &str) {
        let effect = self.editor.command(command);
        self.effect(effect);
    }

    fn action(&mut self, action: HitAction) {
        match action {
            HitAction::Command(command) => self.command(command),
            HitAction::SettingsCategory(category) => self.editor.choose_settings_category(category),
            HitAction::SettingReset(index) => self.editor.reset_setting(index),
            HitAction::Tab { pane, index } => {
                self.editor.active = pane;
                self.editor.panel_focus = PanelFocus::Editor;
                self.editor.terminal_focus(false);
                self.editor.select_tab(index);
            }
            HitAction::CloseTab { pane, index } => {
                self.editor.active = pane;
                self.editor.close_at(index);
            }
            HitAction::Pin(index) => self.editor.pin_tab(index),
            HitAction::MoveTab { pane, index } => self.editor.move_tab(pane, index, 1 - pane),
            HitAction::New(pane) => {
                self.editor.active = pane;
                self.command("new");
            }
            HitAction::Tree(index) => self.editor.activate_tree(index),
            HitAction::TreeFolder(index) => self.editor.enter_tree_folder(index),
            HitAction::TreeProject(index) => self.editor.open_tree_project(index),
            HitAction::GitDiff(index) => {
                if let Some(item) = self.editor.git_changes().get(index) {
                    let staged = !matches!(item.status.as_bytes().first(), Some(b' ' | b'?'));
                    let action = if staged { "git-staged" } else { "git-diff" };
                    let command = format!("{action} {}", item.path);
                    self.command(&command);
                }
            }
            HitAction::GitStage(index, stage) => {
                if let Some(item) = self.editor.git_changes().get(index) {
                    let command = format!(
                        "{} {}",
                        if stage { "git-stage" } else { "git-unstage" },
                        item.path
                    );
                    self.command(&command);
                }
            }
            HitAction::Extension(index) => {
                if let Some((id, _)) = self.editor.extension_items().get(index) {
                    self.command(&format!("extension {id}"));
                }
            }
            HitAction::Symbol { pane, offset } => {
                self.editor.active = pane;
                self.editor.jump_to(offset);
            }
            HitAction::Problem(index) => self.editor.jump_to_problem(index),
            HitAction::Prompt(index) => {
                let effect = self.editor.choose_prompt_result(index);
                self.effect(effect);
            }
            HitAction::Terminal => {
                self.editor.panel_focus = PanelFocus::Dock;
                self.editor.terminal_focus(true);
            }
            HitAction::Dismiss => {
                if self.context.take().is_none() {
                    let (_, effect) = self.editor.key(Key::plain("escape"));
                    self.effect(effect);
                }
            }
            HitAction::Context(index) => {
                if let Some(menu) = self.context.take()
                    && let Some((_, action)) = menu.items.get(index)
                {
                    self.action(*action);
                }
            }
            HitAction::Pane(pane) | HitAction::Row { pane, .. } => {
                self.editor.active = pane;
                self.editor.panel_focus = PanelFocus::Editor;
                self.editor.terminal_focus(false);
            }
            HitAction::Resize(_) => {}
        }
    }

    fn point(&mut self, x: f32, y: f32, modifiers: u32) {
        self.pointer = (x, y);
        let Some(hit) = self.hit(x, y) else { return };
        match hit.action {
            HitAction::Tab { pane, index } => {
                self.action(hit.action);
                self.dragging = Some(Drag::Tab { pane, index, x, y });
            }
            HitAction::Row { pane, line } => {
                let offset = self.shaped_offset(pane, line, x, hit.rect);
                self.action(hit.action);
                let rectangular = modifiers & 9 == 9;
                self.editor.select_at(
                    pane,
                    offset,
                    modifiers & 1 != 0 && !rectangular,
                    modifiers & 8 != 0 && !rectangular,
                );
                self.dragging = Some(Drag::Text {
                    pane,
                    line,
                    x,
                    rectangular,
                });
            }
            HitAction::Resize(kind) => {
                let value = match kind {
                    Resize::Sidebar => self.sidebar_width,
                    Resize::Outline => f32::from(self.editor.layout.outline_width),
                    Resize::Dock => f32::from(self.editor.layout.dock_height.unwrap_or(202)),
                    Resize::Split => self.editor.layout.split_ratio,
                };
                self.dragging = Some(Drag::Resize { kind, x, y, value });
            }
            _ => self.action(hit.action),
        }
        self.activity();
    }

    fn open_context(&mut self, x: f32, y: f32) {
        if self.editor.prompt.is_some() {
            return;
        }
        if let Some(hit) = self.hit(x, y) {
            let items = match hit.action {
                HitAction::Tab { pane, index } | HitAction::CloseTab { pane, index } => {
                    let label = if self.editor.tabs[index].pinned {
                        "Unpin tab"
                    } else {
                        "Pin tab"
                    };
                    let mut items = vec![
                        (label, HitAction::Pin(index)),
                        ("Close tab", HitAction::CloseTab { pane, index }),
                    ];
                    if self.editor.views.len() > 1 {
                        items.push(("Move to other pane", HitAction::MoveTab { pane, index }));
                    }
                    items
                }
                HitAction::Tree(index)
                    if self
                        .editor
                        .tree_rows
                        .get(index)
                        .is_some_and(|row| row.folder) =>
                {
                    vec![
                        ("Browse folder", HitAction::TreeFolder(index)),
                        ("Open as project", HitAction::TreeProject(index)),
                        ("Expand / collapse", HitAction::Tree(index)),
                    ]
                }
                HitAction::GitDiff(index) | HitAction::GitStage(index, _) => {
                    vec![
                        ("View diff", HitAction::GitDiff(index)),
                        ("Stage file", HitAction::GitStage(index, true)),
                        ("Unstage file", HitAction::GitStage(index, false)),
                    ]
                }
                HitAction::Row { pane, .. } | HitAction::Pane(pane) => {
                    self.action(HitAction::Pane(pane));
                    vec![
                        ("Cut", HitAction::Command("cut")),
                        ("Copy", HitAction::Command("copy")),
                        ("Paste", HitAction::Command("paste")),
                        ("Select all", HitAction::Command("select-all")),
                        ("Go to definition", HitAction::Command("definition")),
                    ]
                }
                _ => return,
            };
            self.context = Some(Context {
                x,
                y,
                items,
                selected: 0,
            });
            self.activity();
        }
    }
}

unsafe extern "C" fn class_init(class: Ptr, _: Ptr) {
    unsafe {
        (*(class as *mut WidgetClass)).snapshot = Some(snapshot);
    }
}

unsafe extern "C" fn snapshot(widget: Ptr, snapshot: Ptr) {
    let Some(state) = state(widget) else { return };
    let Ok(mut app) = state.try_borrow_mut() else {
        return;
    };
    let start = Instant::now();
    if let Some(measurement) = &mut app.measuring {
        measurement
            .first_frame
            .get_or_insert_with(|| measurement.launch.elapsed());
        if let Some(input) = measurement.pending.take() {
            measurement
                .input
                .push(input.elapsed().as_secs_f64() * 1000.0);
        }
    }
    unsafe {
        app.draw(
            snapshot,
            gtk_widget_get_width(widget) as f32,
            gtk_widget_get_height(widget) as f32,
        );
    }
    if let Some(measurement) = &mut app.measuring {
        measurement
            .snapshots
            .push(start.elapsed().as_secs_f64() * 1000.0);
    }
}

unsafe extern "C" fn tick(widget: Ptr, clock: Ptr, _: Ptr) -> i32 {
    let Some(state) = state(widget) else { return 1 };
    let Ok(mut app) = state.try_borrow_mut() else {
        return 1;
    };
    let now = unsafe { gdk_frame_clock_get_frame_time(clock) };
    let elapsed = if app.time == 0 {
        0.0
    } else {
        (now - app.time).max(0) as f32 / 1000.0
    };
    app.time = now;
    let reduced = app.editor.config.appearance.reduced_motion;
    app.animation = if reduced {
        1.0
    } else {
        1.0 - (-elapsed.clamp(4.0, 20.0) / 54.0).exp()
    };
    let mut animating = false;
    let animation = app.animation;
    if let Some(caret) = &mut app.caret_motion {
        let dx = caret.target.0 - caret.shown.0;
        let dy = caret.target.1 - caret.shown.1;
        if dx.abs().max(dy.abs()) > 0.3 {
            caret.shown.0 += dx * animation;
            caret.shown.1 += dy * animation;
            animating = true;
        } else if caret.target != caret.shown {
            caret.shown = caret.target;
            animating = true;
        }
    }
    for i in 0..app.editor.views.len() {
        let target = app.editor.views[i].top as f32;
        let delta = target - app.display_top[i];
        if delta.abs() > 0.003 {
            app.display_top[i] += if delta.abs() > 30.0 {
                delta
            } else {
                delta * app.animation
            };
            animating = true;
        } else {
            app.display_top[i] = target;
        }
    }
    let panel_target = if app.editor.sidebar && !app.editor.focus {
        f32::from(
            app.editor
                .layout
                .side_width
                .unwrap_or(app.editor.config.sidebar_width),
        )
    } else {
        0.0
    };
    let panel_delta = panel_target - app.sidebar_width;
    if panel_delta.abs() > 0.25 {
        app.sidebar_width += panel_delta * app.animation;
        animating = true;
    } else {
        app.sidebar_width = panel_target;
    }
    if let Some(mut measure) = app.measuring.take() {
        let first = measure.first_frame.is_some();
        animating |= measure.feed(&mut app.editor, first, f64::from(elapsed));
        if measure.step >= 124
            || measure.input.len() >= 40
            || measure.launch.elapsed().as_secs() >= 30
        {
            if let Err(error) = measure.report() {
                eprintln!("xenia UI measurement: {error}");
            }
            unsafe {
                g_main_loop_quit(app.main_loop);
            }
        }
        app.measuring = Some(measure);
    }
    if animating || app.measuring.is_some() {
        app.repaint();
        1
    } else {
        app.tick_id.set(0);
        0
    }
}

unsafe extern "C" fn poll(widget: Ptr) -> i32 {
    let Some(state) = state(widget) else { return 1 };
    let Ok(mut app) = state.try_borrow_mut() else {
        return 1;
    };
    let visible = app.editor.config.appearance.reduced_motion
        || app.last_edit.elapsed().as_millis() % 1200 < 850;
    let previous = app.cursor_visible;
    app.cursor_visible = visible;
    if app.editor.update() || previous != visible {
        app.repaint();
    }
    if app.editor.should_quit() {
        unsafe {
            g_main_loop_quit(app.main_loop);
        }
    }
    1
}

unsafe extern "C" fn key_pressed(
    controller: Ptr,
    keyval: u32,
    code: u32,
    mods: u32,
    widget: Ptr,
) -> i32 {
    let began = Instant::now();
    let Some(state) = state(widget) else { return 0 };
    let Ok(mut app) = state.try_borrow_mut() else {
        return 0;
    };
    let ctrl = mods & ((1 << 2) | (1 << 28)) != 0;
    let event = unsafe { gtk_event_controller_get_current_event(controller) };
    let consumed = if event.is_null() {
        0
    } else {
        unsafe { gdk_key_event_get_consumed_modifiers(event) }
    };
    let alt = mods & !consumed & (1 << 3) != 0;
    let shift = mods & 1 != 0;
    let unicode =
        char::from_u32(unsafe { gdk_keyval_to_unicode(keyval) }).filter(|c| !c.is_control());
    let modal = matches!(app.editor.mode, Mode::Vim | Mode::Helix)
        && matches!(
            app.editor.vim,
            Vim::Normal | Vim::Visual | Vim::VisualLine | Vim::VisualBlock | Vim::OperatorPending
        )
        && app.editor.prompt.is_none()
        && !app.editor.terminal_focused();
    let mut name = key_name(keyval, unicode);
    if let Some(ch) = unicode.filter(|c| !c.is_ascii())
        && (ctrl || (modal && !app.editor.vim_literal_key()))
        && ch.is_alphabetic()
        && let Some(base) = physical_key(widget, code)
    {
        name = base;
    }
    if let Some(menu) = &mut app.context {
        let action = match name.as_str() {
            "up" => {
                menu.selected = menu.selected.saturating_sub(1);
                None
            }
            "down" => {
                menu.selected = (menu.selected + 1).min(menu.items.len().saturating_sub(1));
                None
            }
            "enter" => Some(HitAction::Context(menu.selected)),
            _ => Some(HitAction::Dismiss),
        };
        if let Some(action) = action {
            app.action(action);
        }
        app.activity();
        return 1;
    }
    if name == "escape" && !app.preedit.is_empty() {
        let im = app.im;
        app.preedit.clear();
        app.activity();
        drop(app);
        unsafe {
            gtk_im_context_reset(im);
        }
        return 1;
    }
    let has_prompt = app.editor.prompt.is_some();
    let (handled, effect) = app.editor.key(Key {
        name,
        ctrl,
        alt,
        shift,
    });
    if handled {
        if has_prompt && app.editor.prompt.is_none() {
            // Defer IM reset until GTK has finished dispatching this event.
            app.preedit.clear();
        }
        app.effect(effect);
        app.input_activity(began);
        return 1;
    }
    if !ctrl && !alt && !modal && !event.is_null() {
        let im = app.im;
        drop(app);
        if unsafe { gtk_im_context_filter_keypress(im, event) } != 0 {
            return 1;
        }
        let Ok(mut app) = state.try_borrow_mut() else {
            return 0;
        };
        if let Some(ch) = unicode {
            app.editor.text(ch.encode_utf8(&mut [0; 4]));
            app.input_activity(began);
            return 1;
        }
    }

    0
}

fn key_name(value: u32, unicode: Option<char>) -> String {
    unsafe {
        let value = gdk_keyval_name(value);
        let name = if value.is_null() {
            ""
        } else {
            CStr::from_ptr(value).to_str().unwrap_or("")
        };
        match name {
            "Return" | "KP_Enter" => "enter".into(),
            "BackSpace" => "backspace".into(),
            "ISO_Left_Tab" | "KP_Tab" => "tab".into(),
            "Page_Up" | "KP_Page_Up" => "page-up".into(),
            "Page_Down" | "KP_Page_Down" => "page-down".into(),
            "space" => "space".into(),
            _ => unicode.map_or_else(
                || name.trim_start_matches("KP_").to_ascii_lowercase(),
                |c| c.to_lowercase().collect(),
            ),
        }
    }
}

fn physical_key(widget: Ptr, code: u32) -> Option<String> {
    unsafe {
        let (mut keys, mut values, mut count) = (null_mut(), null_mut(), 0);
        if gdk_display_map_keycode(
            gtk_widget_get_display(widget),
            code,
            &mut keys,
            &mut values,
            &mut count,
        ) == 0
        {
            return None;
        }
        let found = (0..count.max(0) as usize).find_map(|i| {
            if (*keys.add(i)).level != 0 {
                return None;
            }
            char::from_u32(gdk_keyval_to_unicode(*values.add(i)))
                .filter(char::is_ascii_alphabetic)
                .map(|c| c.to_ascii_lowercase().to_string())
        });
        g_free(keys.cast());
        g_free(values.cast());
        found
    }
}

unsafe extern "C" fn commit(_: Ptr, text: *const c_char, widget: Ptr) {
    let began = Instant::now();
    if text.is_null() {
        return;
    }
    if let Some(state) = state(widget)
        && let Ok(mut app) = state.try_borrow_mut()
    {
        let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
        if matches!(app.editor.mode, Mode::Vim | Mode::Helix)
            && matches!(
                app.editor.vim,
                Vim::Normal
                    | Vim::Visual
                    | Vim::VisualLine
                    | Vim::VisualBlock
                    | Vim::OperatorPending
            )
            && app.editor.prompt.is_none()
            && !app.editor.terminal_focused()
            && text.chars().count() == 1
        {
            let ch = text.chars().next().unwrap();
            let (_, effect) = app.editor.key(Key {
                name: ch.to_lowercase().collect(),
                ctrl: false,
                alt: false,
                shift: ch.is_uppercase(),
            });
            app.effect(effect);
        } else {
            app.editor.text(&text);
        }
        app.preedit.clear();
        app.input_activity(began);
    }
}

unsafe extern "C" fn preedit(context: Ptr, widget: Ptr) {
    if let Some(state) = state(widget)
        && let Ok(mut app) = state.try_borrow_mut()
    {
        let mut text = null_mut();
        unsafe {
            gtk_im_context_get_preedit_string(context, &mut text, null_mut(), null_mut());
            if !text.is_null() {
                app.preedit = CStr::from_ptr(text).to_string_lossy().into_owned();
                g_free(text.cast());
            }
        }
        app.repaint();
    }
}

unsafe extern "C" fn clipboard(clipboard: Ptr, result: Ptr, widget: Ptr) {
    unsafe {
        let text = gdk_clipboard_read_text_finish(clipboard, result, null_mut());
        if !text.is_null() {
            if let Some(state) = state(widget)
                && let Ok(mut app) = state.try_borrow_mut()
            {
                app.editor.paste(&CStr::from_ptr(text).to_string_lossy());
                app.activity();
            }
            g_free(text.cast());
        }
        g_object_unref(widget);
    }
}

unsafe extern "C" fn click(gesture: Ptr, presses: i32, x: f64, y: f64, widget: Ptr) {
    unsafe {
        gtk_widget_grab_focus(widget);
    }
    if let Some(state) = state(widget)
        && let Ok(mut app) = state.try_borrow_mut()
    {
        if presses == 2
            && let Some(Hit {
                action: HitAction::Tree(index),
                ..
            }) = app.hit(x as f32, y as f32)
            && app
                .editor
                .tree_rows
                .get(index)
                .is_some_and(|row| row.folder)
        {
            app.editor.enter_tree_folder(index);
            app.activity();
            return;
        }
        app.point(x as f32, y as f32, unsafe {
            gtk_event_controller_get_current_event_state(gesture)
        });
    }
}
unsafe extern "C" fn release(_: Ptr, _: i32, x: f64, y: f64, widget: Ptr) {
    if let Some(state) = state(widget)
        && let Ok(mut app) = state.try_borrow_mut()
    {
        if let Some(Drag::Tab {
            pane,
            index,
            x: start_x,
            y: start_y,
        }) = app.dragging.take()
            && (x as f32 - start_x).abs() + (y as f32 - start_y).abs() > 14.
            && app.editor.views.len() == 2
            && app.pane_bounds[1 - pane].contains((x as f32, y as f32))
        {
            app.editor.move_tab(pane, index, 1 - pane);
        }
        app.repaint();
    }
}

unsafe extern "C" fn context_click(_: Ptr, _: i32, x: f64, y: f64, widget: Ptr) {
    if let Some(state) = state(widget)
        && let Ok(mut app) = state.try_borrow_mut()
    {
        app.open_context(x as f32, y as f32);
    }
}

unsafe extern "C" fn motion(_: Ptr, x: f64, y: f64, widget: Ptr) {
    if let Some(state) = state(widget)
        && let Ok(mut app) = state.try_borrow_mut()
    {
        let (x, y) = (x as f32, y as f32);
        let previous = app.hit(app.pointer.0, app.pointer.1).map(|hit| hit.rect);
        app.pointer = (x, y);
        if let Some(Drag::Resize {
            kind,
            x: old_x,
            y: old_y,
            value,
        }) = app.dragging
        {
            let sign = if app.editor.layout.side_right {
                -1.
            } else {
                1.
            };
            let delta = x - old_x;
            match kind {
                Resize::Sidebar => {
                    let width = (value + delta * sign).clamp(145., 600.);
                    app.editor.layout.side_width = Some(width as u16);
                    app.sidebar_width = width;
                }
                Resize::Outline => {
                    app.editor.layout.outline_width =
                        (value - delta * sign).clamp(145., 500.) as u16
                }
                Resize::Dock => {
                    app.editor.layout.dock_height =
                        Some((value + old_y - y).clamp(85., 800.) as u16)
                }
                Resize::Split => {
                    let change = match app.editor.layout.split {
                        SplitAxis::Vertical => delta / app.editor_bounds.w.max(1.),
                        SplitAxis::Horizontal => (y - old_y) / app.editor_bounds.h.max(1.),
                    };
                    app.editor.layout.split_ratio = (value + change).clamp(0.20, 0.80);
                }
            }
            app.editor.workspace_changed();
            app.repaint();
            return;
        }
        let hit = app.hit(x, y);
        if let Some(hit) = hit {
            if let HitAction::Row { pane, line } = hit.action {
                app.pointer_pane = pane;
                if let Some(Drag::Text {
                    pane: start_pane,
                    line: start_line,
                    x: start_x,
                    rectangular,
                }) = app.dragging
                    && pane == start_pane
                {
                    let offset = app.shaped_offset(pane, line, x, hit.rect);
                    if rectangular {
                        let lo = line.min(start_line);
                        let hi = line.max(start_line).min(lo.saturating_add(400));
                        let selections = (lo..=hi)
                            .map(|row| Selection {
                                anchor: app.shaped_offset(pane, row, start_x, hit.rect),
                                head: app.shaped_offset(pane, row, x, hit.rect),
                            })
                            .collect();
                        app.editor.document_mut().set_selections(selections);
                        app.editor.workspace_changed();
                    } else {
                        app.editor.select_at(pane, offset, true, false);
                    }
                    app.activity();
                }
            } else if let HitAction::Pane(pane) = hit.action {
                app.pointer_pane = pane;
            }
        }
        let resize_y = app.editor.layout.split == SplitAxis::Horizontal;
        let cursor = match hit.map(|h| h.action) {
            Some(HitAction::Resize(Resize::Dock)) => c"row-resize",
            Some(HitAction::Resize(Resize::Split)) if resize_y => c"row-resize",
            Some(HitAction::Resize(_)) => c"col-resize",
            Some(HitAction::Row { .. } | HitAction::Pane(_)) => c"text",
            Some(HitAction::Dismiss) | None => c"default",
            _ => c"pointer",
        };
        unsafe {
            gtk_widget_set_cursor_from_name(widget, cursor.as_ptr());
        }
        if previous != hit.map(|h| h.rect) {
            app.repaint();
        }
    }
}

unsafe extern "C" fn pointer_leave(_: Ptr, widget: Ptr) {
    if let Some(state) = state(widget)
        && let Ok(mut app) = state.try_borrow_mut()
    {
        app.pointer = (-1., -1.);
        app.repaint();
    }
}

unsafe extern "C" fn scroll(controller: Ptr, dx: f64, dy: f64, widget: Ptr) -> i32 {
    if let Some(state) = state(widget)
        && let Ok(mut app) = state.try_borrow_mut()
    {
        let unit = unsafe { gtk_event_controller_scroll_get_unit(controller) };
        let y_scale = if unit == 1 {
            1. / f64::from(app.row_height)
        } else {
            3.
        };
        let x_scale = if unit == 1 {
            1. / f64::from(app.cell_width)
        } else {
            4.
        };
        let mods = unsafe { gtk_event_controller_get_current_event_state(controller) };
        let (dx, dy) = if mods & 1 != 0 && dx == 0. {
            (dy, 0.)
        } else {
            (dx, dy)
        };
        app.wheel.0 += dx * x_scale;
        app.wheel.1 += dy * y_scale;
        let (horizontal, vertical) = (app.wheel.0.trunc() as isize, app.wheel.1.trunc() as isize);
        app.wheel.0 -= horizontal as f64;
        app.wheel.1 -= vertical as f64;
        let (x, y) = app.pointer;
        match app.hit(x, y).map(|h| h.action) {
            Some(HitAction::Terminal) => app.editor.terminal_scrollback(-vertical),
            Some(HitAction::Tree(_)) => app.tree_top = app.tree_top.saturating_add_signed(vertical),
            Some(HitAction::Symbol { .. })
                if x < app.editor_bounds.x || x > app.editor_bounds.right() =>
            {
                app.outline_top = app.outline_top.saturating_add_signed(vertical);
            }
            Some(HitAction::Row { .. } | HitAction::Pane(_)) => {
                let pane = app.pointer_pane.min(app.editor.views.len() - 1);
                if vertical != 0 {
                    app.editor.scroll(pane, vertical);
                }
                if horizontal != 0 {
                    let tab = app.editor.views[pane].tab;
                    let len = app.editor.tabs[tab].document.rope().len();
                    let view = &mut app.editor.views[pane];
                    view.left = view.left.saturating_add_signed(horizontal).min(len);
                }
            }
            _ => {}
        }
        app.repaint();
    }
    1
}

unsafe extern "C" fn focus_in(_: Ptr, widget: Ptr) {
    if let Some(state) = state(widget)
        && let Ok(app) = state.try_borrow()
    {
        let im = app.im;
        drop(app);
        unsafe {
            gtk_im_context_focus_in(im);
        }
    }
}

unsafe extern "C" fn focus_out(_: Ptr, widget: Ptr) {
    if let Some(state) = state(widget)
        && let Ok(mut app) = state.try_borrow_mut()
    {
        let im = app.im;
        app.preedit.clear();
        app.repaint();
        drop(app);
        unsafe {
            gtk_im_context_focus_out(im);
        }
    }
}

unsafe extern "C" fn drop_files(_: Ptr, value: Ptr, x: f64, y: f64, widget: Ptr) -> i32 {
    let Some(state) = state(widget) else { return 0 };
    let Ok(mut app) = state.try_borrow_mut() else {
        return 0;
    };
    if let Some(pane) = app
        .pane_bounds
        .iter()
        .take(app.editor.views.len())
        .position(|bounds| bounds.contains((x as f32, y as f32)))
    {
        app.editor.active = pane;
    }
    let mut opened = false;
    unsafe {
        let boxed = g_value_get_boxed(value);
        if boxed.is_null() {
            return 0;
        }
        let mut files = gdk_file_list_get_files(boxed);
        for _ in 0..128 {
            let Some(file) = files.as_ref() else {
                break;
            };
            let path = g_file_get_path(file.data);
            if !path.is_null() {
                let name = CStr::from_ptr(path);
                #[cfg(unix)]
                let filename = {
                    use std::os::unix::ffi::OsStrExt;
                    PathBuf::from(std::ffi::OsStr::from_bytes(name.to_bytes()))
                };
                #[cfg(not(unix))]
                let filename = PathBuf::from(name.to_string_lossy().as_ref());
                app.editor.open(filename);
                g_free(path.cast());
                opened = true;
            }
            files = file.next;
        }
    }
    app.repaint();
    i32::from(opened)
}

unsafe extern "C" fn close(_: Ptr, widget: Ptr) -> i32 {
    if let Some(state) = state(widget)
        && let Ok(app) = state.try_borrow()
    {
        unsafe {
            g_main_loop_quit(app.main_loop);
        }
    }
    1
}

macro_rules! signal {
    ($object:expr, $name:expr, $handler:ident, $data:expr) => {
        g_signal_connect_data(
            $object,
            $name.as_ptr(),
            std::mem::transmute::<*const (), Callback>($handler as *const ()),
            $data,
            null_mut(),
            0,
        )
    };
}

pub fn run(editor: Editor, measure: Option<MeasurementOptions>) -> io::Result<()> {
    unsafe {
        g_set_prgname(c"xenia".as_ptr());
        g_set_application_name(c"Xenia".as_ptr());
        if gtk_init_check() == 0 {
            return Err(io::Error::other("GTK could not connect to a display"));
        }
        let parent = gtk_widget_get_type();
        let mut query = std::mem::zeroed::<TypeQuery>();
        g_type_query(parent, &mut query);
        if query.class as usize != std::mem::size_of::<WidgetClass>() {
            return Err(io::Error::other("unsupported GTK widget ABI"));
        }
        let kind = g_type_register_static_simple(
            parent,
            c"XeniaCanvas".as_ptr(),
            query.class,
            class_init,
            query.instance,
            null_mut(),
            0,
        );
        let widget = g_object_new_with_properties(kind, 0, null_mut(), null_mut());
        let window = gtk_window_new();
        gtk_window_set_title(window, c"Xenia".as_ptr());
        gtk_window_set_default_size(window, 1260, 790);
        gtk_window_set_child(window, widget);
        gtk_widget_set_focusable(widget, 1);

        let main_loop = g_main_loop_new(null_mut(), 0);
        let im = gtk_im_multicontext_new();
        gtk_im_context_set_client_widget(im, widget);
        let measuring = measure.map(|options| Measurement {
            keyboard: options.keyboard,
            path: options.path,
            launch: options.launch,
            first_frame: None,
            first_document: None,
            frames: vec![],
            input: vec![],
            snapshots: vec![],
            pending: None,
            step: 0,
        });
        let app = Box::new(RefCell::new(App {
            sidebar_width: if editor.sidebar {
                f32::from(editor.config.sidebar_width)
            } else {
                0.0
            },
            editor,
            widget,
            main_loop,
            im,
            preedit: String::new(),
            hits: vec![],
            row_height: 24.0,
            cell_width: 9.0,
            display_top: [0.0; 2],
            pointer_pane: 0,
            dragging: None,
            pointer: (-1., -1.),
            editor_bounds: Rect::default(),
            pane_bounds: [Rect::default(); 2],
            code_bounds: [Rect::default(); 2],
            tree_top: 0,
            outline_top: 0,
            wheel: (0., 0.),
            context: None,
            textures: [(0, null_mut()); 2],
            animation: 0.0,
            caret_motion: None,
            caret_drawn: false,
            tick_id: Cell::new(0),
            time: 0,
            last_edit: Instant::now(),
            cursor_visible: true,
            measuring,
        }));
        g_object_set_data(
            widget,
            APP.as_ptr(),
            (&*app as *const RefCell<App>).cast_mut().cast(),
        );
        let keyboard = gtk_event_controller_key_new();
        signal!(keyboard, c"key-pressed", key_pressed, widget);
        signal!(im, c"commit", commit, widget);
        signal!(im, c"preedit-changed", preedit, widget);
        gtk_widget_add_controller(widget, keyboard);
        let focus = gtk_event_controller_focus_new();
        signal!(focus, c"enter", focus_in, widget);
        signal!(focus, c"leave", focus_out, widget);
        gtk_widget_add_controller(widget, focus);
        let target = gtk_drop_target_new(gdk_file_list_get_type(), 1);
        signal!(target, c"drop", drop_files, widget);
        gtk_widget_add_controller(widget, target);
        let controller = gtk_event_controller_scroll_new(3);
        signal!(controller, c"scroll", scroll, widget);
        gtk_widget_add_controller(widget, controller);
        let controller = gtk_event_controller_motion_new();
        signal!(controller, c"motion", motion, widget);
        signal!(controller, c"leave", pointer_leave, widget);
        gtk_widget_add_controller(widget, controller);
        let gesture = gtk_gesture_click_new();
        gtk_gesture_single_set_button(gesture, 1);
        signal!(gesture, c"pressed", click, widget);
        signal!(gesture, c"released", release, widget);
        gtk_widget_add_controller(widget, gesture);
        let context = gtk_gesture_click_new();
        gtk_gesture_single_set_button(context, 3);
        signal!(context, c"pressed", context_click, widget);
        gtk_widget_add_controller(widget, context);
        signal!(window, c"close-request", close, widget);
        let timeout = g_timeout_add(22, poll, widget);
        app.borrow().repaint();
        gtk_window_present(window);
        gtk_widget_grab_focus(widget);
        g_main_loop_run(main_loop);
        g_source_remove(timeout);
        let animation = app.borrow().tick_id.get();
        if animation != 0 {
            gtk_widget_remove_tick_callback(widget, animation);
        }
        g_object_set_data(widget, APP.as_ptr(), null_mut());
        gtk_im_context_reset(im);
        gtk_im_context_set_client_widget(im, null_mut());
        gtk_window_destroy(window);
        g_object_unref(im);
        g_main_loop_unref(main_loop);
        app.borrow_mut().editor.shutdown();
    }
    Ok(())
}
