#![windows_subsystem = "windows"]
mod audio;
mod controls;
mod events;
mod media;
mod motion;
mod native;
mod netstatus;
mod player;
mod settings;
mod shelf;
mod startup;
mod stats;
mod suite;
mod thumbnails;
mod widgets;
use eframe::egui::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use settings::Config;
use std::{
    sync::{atomic::Ordering, mpsc, Arc},
    time::Duration,
};
use tray_icon::{
    menu::{ContextMenu, Menu, MenuEvent, MenuItem},
    TrayIconBuilder,
};
const ICON: &[u8] = include_bytes!("../../motion-notch.png");
fn main() -> eframe::Result {
    if std::env::args().any(|x| x == "--restart") {
        std::thread::sleep(Duration::from_millis(850));
    }
    if !native::unique() {
        return Ok(());
    }
    let viewport = ViewportBuilder::default()
        .with_position([-32000., -32000.])
        .with_inner_size([600., 340.])
        .with_decorations(false)
        .with_transparent(true)
        .with_active(false)
        .with_drag_and_drop(true)
        .with_taskbar(false)
        .with_resizable(false)
        .with_always_on_top();
    eframe::run_native(
        "MotionNotch",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(Notch::new(cc)))),
    )
}
struct Notch {
    widgets: widgets::Widgets,
    events: events::Events,
    burst: motion::Spring,
    player: player::Player,
    id: isize,
    c: Config,
    themes: Vec<motion_theme::Theme>,
    screens: Vec<native::Screen>,
    menu: Menu,
    tray: Option<tray_icon::TrayIcon>,
    rx: mpsc::Receiver<String>,
    open: bool,
    hidden: bool,
    editing: bool,
    status: String,
    spring: motion::Spring,
    panel_height: motion::Spring,
    hover: motion::Spring,
    enter: Option<f64>,
    leave: Option<f64>,
    bounds: Option<([i32; 4], bool)>,
    region: Vec<[i32; 2]>,
    last: f64,
    blocked: bool,
    active: isize,
}
impl Notch {
    fn new(cc: &eframe::CreationContext) -> Self {
        let RawWindowHandle::Win32(h) = cc.window_handle().unwrap().as_raw() else {
            unreachable!()
        };
        let id = h.hwnd.get();
        let ctx = cc.egui_ctx.clone();
        // egui enables a one-pixel non-client area for its borderless shadow.
        // As in MotionBar, disable it before applying our native frame styles.
        if let Some(window) = cc.winit_window() {
            use winit::platform::windows::WindowExtWindows;
            window.set_undecorated_shadow(false);
        }
        native::init(id, ctx.clone());
        controls::install(&ctx);
        let mut c = Config::load("settings.toml").unwrap_or_default();
        c.normalise();
        let mut status = String::new();
        if c.clipboard {
            native::monitor_clipboard(id, true);
        }
        native::watch(id, false, c.alerts[7] || c.alerts[8], c.edge);
        if !native::shortcut(id, c.key) {
            status = "Shortcut unavailable. Choose another key.".into();
        }
        let themes = motion_theme::load_themes().0;
        motion_ui::style::Palette::from_theme(motion_theme::find(&themes, &c.theme)).apply_to(&ctx);
        let screens = native::screens();
        let menu = Menu::new();
        for (key, name) in [
            ("hide", "Show / hide notch"),
            ("expand", "Expand"),
            ("settings", "Settings..."),
            ("game", "Toggle gaming mode"),
            ("monitor", "Next display"),
            ("theme", "Next theme"),
            ("restart", "Restart"),
            ("about", "About MotionNotch"),
            ("quit", "Exit"),
        ] {
            menu.append(&MenuItem::with_id(key, name, true, None))
                .unwrap();
        }
        let (tx, rx) = mpsc::channel();
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
            let _ = tx.send(e.id.0);
            ctx.request_repaint();
        })));
        let img = image::load_from_memory(ICON).unwrap().into_rgba8();
        let tray = TrayIconBuilder::new()
            .with_tooltip("MotionNotch")
            .with_icon(tray_icon::Icon::from_rgba(img.into_raw(), 256, 256).unwrap())
            .with_menu(Box::new(menu.clone()))
            .with_menu_on_left_click(true)
            .build()
            .unwrap();
        Self {
            id,
            widgets: widgets::Widgets::new(cc.egui_ctx.clone(), &c),
            hidden: c.hidden,
            c,
            themes,
            screens,
            menu,
            tray: Some(tray),
            rx,
            open: false,
            editing: std::env::args().any(|x| x == "--settings" || x == "--page"),
            status,
            spring: Default::default(),
            panel_height: Default::default(),
            hover: Default::default(),
            enter: None,
            leave: None,
            bounds: None,
            region: vec![[0, 0]],
            last: -2.,
            blocked: false,
            active: 0,
            events: events::Events::new(cc.egui_ctx.clone()),
            burst: Default::default(),
            player: player::Player::new(cc.egui_ctx.clone()),
        }
    }
    fn compact(&mut self, ui: &mut Ui, r: Rect, fg: Color32, accent: Color32) {
        if self.c.clock_home {
            ui.ctx().request_repaint_after(Duration::from_secs(
                60 - chrono::Local::now().timestamp() as u64 % 60,
            ));
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                chrono::Local::now().format("%H:%M"),
                motion_ui::style::semibold(15.),
                fg,
            );
            return;
        }
        if self.player.mini(ui, r, fg, accent, self.c.reduced) {
            return;
        }
        let p = ui.painter();
        if r.height() < 20. {
            p.line_segment(
                [r.center() - vec2(19., 0.), r.center() + vec2(19., 0.)],
                Stroke::new(2., accent),
            );
            return;
        }
        let now = chrono::Local::now();
        p.text(
            r.left_center() + vec2(15., 0.),
            Align2::LEFT_CENTER,
            now.format("%H:%M"),
            FontId::proportional(14.),
            fg,
        );
        for (i, h) in [4., 10., 15., 8., 5.].iter().enumerate() {
            p.rect_filled(
                Rect::from_center_size(
                    r.right_center() + vec2(-36. + i as f32 * 5., 0.),
                    vec2(2.6, *h),
                ),
                2,
                accent,
            );
        }
        ui.ctx()
            .request_repaint_after(Duration::from_secs(60 - now.timestamp() as u64 % 60));
    }
    fn panel(&mut self, ui: &mut Ui, accent: Color32) {
        self.widgets.panel(
            ui,
            &self.c,
            &self.player,
            accent,
            &mut self.editing,
            &mut self.open,
        );
    }
}
impl eframe::App for Notch {
    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        [0.; 4]
    }
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let (now, dt, pointer, click, right) = ctx.input(|i| {
            (
                i.time,
                i.stable_dt,
                i.pointer.hover_pos(),
                i.pointer.primary_clicked(),
                i.pointer.secondary_clicked(),
            )
        });
        if ctx.input(|i| i.viewport().close_requested()) {
            self.tray.take();
        }
        let old = self.c.clone();
        if native::DISPLAY.swap(false, Ordering::Relaxed) {
            self.screens = native::screens();
            self.last = -2.;
            self.bounds = None;
        }
        while let Ok(cmd) = self.rx.try_recv() {
            match cmd.as_str() {
                "hide" => {
                    self.hidden = !self.hidden;
                    self.open = false;
                }
                "expand" => {
                    self.hidden = false;
                    self.open = true;
                }
                "game" => self.c.gaming = !self.c.gaming,
                "monitor" => {
                    self.c.follow = false;
                    self.c.monitor = (self.c.monitor.saturating_add(1)) % self.screens.len().max(1);
                }
                "theme" => {
                    self.c.theme = self
                        .themes
                        .iter()
                        .position(|t| t.id == self.c.theme)
                        .map_or_else(|| self.themes.first(), |i| self.themes.get(i + 1))
                        .map_or("oled".into(), |t| t.id.clone());
                }
                "settings" => self.editing = true,
                "about" => {
                    self.editing = true;
                    self.status =
                        format!("MotionNotch {} / MaybeMotion", env!("CARGO_PKG_VERSION"));
                }
                "restart" => {
                    let _ = std::process::Command::new(std::env::current_exe().unwrap())
                        .arg("--restart")
                        .spawn();
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                "quit" => {
                    self.tray.take();
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                _ => {}
            }
        }
        if native::HOT.swap(false, Ordering::Relaxed) {
            self.hidden = false;
            self.open = !self.open;
        }
        if self.editing {
            ctx.show_viewport_immediate(
                ViewportId::from_hash_of("settings"),
                ViewportBuilder::default()
                    .with_title("MotionNotch Settings")
                    .with_inner_size([960., 720.])
                    .with_min_inner_size([780., 520.]),
                |child, _| {
                    if child.input(|i| i.viewport().close_requested()) {
                        settings::forget_navigation(child);
                        self.editing = false;
                    }
                    self.c
                        .editor(child, &self.themes, self.screens.len(), &mut self.status);
                },
            );
        }
        if self.c.persist != old.persist {
            self.widgets.shelf.save(self.c.persist);
        }
        if self.c.clipboard != old.clipboard {
            native::monitor_clipboard(self.id, self.c.clipboard);
            native::CLIP.store(false, Ordering::Relaxed);
        }
        if self.c != old {
            self.c.normalise();
            if self.c.theme != old.theme {
                motion_ui::style::Palette::from_theme(motion_theme::find(
                    &self.themes,
                    &self.c.theme,
                ))
                .apply_to(&ctx);
            }
            if old.key != self.c.key {
                self.status = if native::shortcut(self.id, self.c.key) {
                    String::new()
                } else {
                    "Shortcut unavailable".into()
                };
            }
            if let Err(e) = self.c.save("settings.toml") {
                self.status = e;
            }
            self.last = -2.;
            ctx.request_repaint();
        }
        if self.last < 0. || native::CHANGED.swap(false, Ordering::Relaxed) {
            let (id, full, max) = native::foreground();
            self.active = id;
            self.blocked = (full && self.c.gaming) || (max && self.c.maximised);
            self.last = now;
        }

        let Some(&s) = self
            .screens
            .iter()
            .find(|s| self.c.follow && s.id == self.active)
            .or_else(|| self.screens.get(self.c.monitor))
            .or(self.screens.first())
        else {
            return;
        };
        let scale = s.scale;
        let w = (((self.c.wide * 1.17 + 44.) * scale) as i32).min(s.width);
        let h = (((self.c.tall * 1.17 + 32.) * scale) as i32).min(s.height);
        let b = [
            s.x + ((s.width - w) / 2 + (self.c.offset as f32 * scale) as i32).clamp(0, s.width - w),
            s.y + (self.c.y as f32 * scale) as i32,
            w,
            h,
        ];
        if self.bounds != Some((b, self.c.top)) {
            native::place(self.id, b, self.c.top);
            self.bounds = Some((b, self.c.top));
            ctx.request_repaint();
        }
        native::watch(
            self.id,
            self.open,
            self.c.alerts[7] || self.c.alerts[8],
            self.c.edge,
        );
        if native::LOCKED.load(Ordering::Relaxed)
            || self.hidden
            || (self.blocked && s.id == self.active)
        {
            if !self.region.is_empty() {
                native::clip(self.id, &[]);
                self.region.clear();
            }
            self.enter = None;
            return;
        }
        self.player.update(&ctx);
        if self.widgets.tick(&ctx, &self.c, now) {
            self.events.timer(now, &self.c);
        }
        self.events.tick(&self.player, &self.c, &ctx, now);
        if self.c.tabs.contains(&1) && self.widgets.shelf.receive(&ctx, self.c.persist) {
            self.open = true;
            self.widgets.tab = 1;
        }

        let over = pointer.is_some();
        if over && (!self.open || self.widgets.tab == 0) {
            self.player.input(&ctx, self.c.scroll, self.c.middle);
        }
        if over {
            self.leave = None;
            let entered = *self.enter.get_or_insert(now);
            if self.c.auto && now - entered >= self.c.delay && entered.is_finite() {
                self.enter = Some(f64::INFINITY);
                self.open = true;
            } else if self.c.auto && entered.is_finite() {
                ctx.request_repaint_after(Duration::from_millis(30));
            }
            if right {
                unsafe {
                    self.menu.show_context_menu_for_hwnd(self.id, None);
                }
            }
            if click && self.c.click && !self.open {
                self.enter = Some(f64::INFINITY);
                self.open = true;
            }
        } else {
            self.enter = None;
            let since = *self.leave.get_or_insert(now);
            if self.c.close > 0. && now - since > self.c.close {
                self.open = false;
            }
        }
        if self.open {
            if self.c.close > 0. && !over {
                ctx.request_repaint_after(Duration::from_millis(150));
            }
            if self.player.track.as_ref().is_some_and(|n| n.playing) && self.widgets.tab == 0 {
                ctx.request_repaint_after(Duration::from_millis(750));
            }
            if ((native::outside(self.id) || native::DISMISS.swap(false, Ordering::Relaxed))
                && !self.widgets.shelf.hovering
                && ctx.dragged_id().is_none())
                || native::escape()
            {
                self.open = false;
            }
        }

        if self.c.edge
            && !over
            && !self.open
            && !self.editing
            && !native::EDGE.load(Ordering::Relaxed)
            && !self.events.visible()
            && self.spring.x <= 0.001
        {
            if !self.region.is_empty() {
                native::clip(self.id, &[]);
                self.region.clear();
            }
            return;
        }
        let c = &self.c;
        let step = |a: &mut motion::Spring, on: bool| {
            if a.step(
                if on { 1. } else { 0. },
                dt * c.speed,
                c.stiffness,
                c.damping,
                c.reduced,
            ) {
                ctx.request_repaint();
            }
        };
        step(&mut self.spring, self.open);
        step(&mut self.hover, over);
        let t = self.spring.x.clamp(0., 1.12);
        step(&mut self.burst, self.events.visible() && !self.open);
        let small = c.size() + (vec2(296., 43.) - c.size()) * self.burst.x.clamp(0., 1.1);
        let small = small * (1. + (c.hover - 1.) * self.hover.x);
        if !self.open && t < 0.01 {
            self.widgets.tools = false;
            if c.clock_home && c.tabs.contains(&0) {
                self.widgets.tab = 0;
            }
        }
        let target = if self.widgets.home(c) {
            self.player.home_height()
        } else {
            self.widgets.height.min(c.tall)
        };
        // Keep momentum when a second widget is selected mid-resize.
        if self.panel_height.step(
            target,
            dt * c.speed,
            520.,
            44.,
            c.reduced || t < 0.02 || self.panel_height.x == 0.,
        ) {
            ctx.request_repaint();
        }
        let height = self.panel_height.x;
        let reveal = motion::smooth(t, 0.35, 0.98);
        let width_t = t + 0.28 * t * (1. - t);
        let size = vec2(
            small.x + (c.wide - small.x) * width_t,
            small.y + (height - small.y) * t,
        );
        let ppp = ctx.pixels_per_point();
        let center = w as f32 / ppp / 2.;
        let r = Rect::from_min_size(
            pos2(center - size.x / 2., if c.attached() { 0. } else { 9. }),
            size,
        );
        let radius = if !c.clock_home && matches!(c.style, 1 | 3 | 4) {
            size.y.min(64.) / 2.
        } else {
            c.radius + 10. * t
        };
        let path = motion::contour(r, radius, c.attached());
        let region: Vec<_> = path
            .iter()
            .map(|p| [(p.x * ppp).round() as i32, (p.y * ppp).round() as i32])
            .collect();
        if self.region != region {
            native::clip(self.id, &region);
            self.region = region;
        }
        let [bg, fg, accent] = c.colors(&self.themes);
        ui.painter().rect_filled(r.expand(16.), 0, bg);
        if c.artwork && (!c.clock_home || t > 0.32) {
            if let Some(color) = self.player.color {
                let mut mesh = Mesh::default();
                let rect = r.expand(16.);
                for (i, v) in [
                    rect.left_top(),
                    rect.right_top(),
                    rect.right_bottom(),
                    rect.left_bottom(),
                ]
                .iter()
                .enumerate()
                {
                    mesh.colored_vertex(
                        *v,
                        color.gamma_multiply(
                            [0.38, 0.06, 0., 0.14][i]
                                * c.tint
                                * if c.clock_home { reveal } else { 1. },
                        ),
                    );
                }
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(0, 2, 3);
                ui.painter().add(mesh);
            }
        }
        if c.border > 0. {
            ui.painter().add(if c.attached() {
                Shape::line(path, Stroke::new(c.border * 2., accent))
            } else {
                Shape::closed_line(path, Stroke::new(c.border * 2., accent))
            });
        }
        if t < 0.32 {
            let mut child = ui.new_child(UiBuilder::new().max_rect(r));
            child.set_opacity(1. - motion::smooth(t, 0., 0.32));
            if !self.events.draw(&child, r, fg, accent) {
                self.compact(&mut child, r, fg, accent);
            }
        } else {
            let mut child = ui.new_child(
                UiBuilder::new()
                    .max_rect(Rect::from_min_size(
                        pos2(
                            center - c.wide * 0.5 + 22.,
                            r.top() + 17. - (1. - reveal) * 8.,
                        ),
                        vec2(c.wide - 44., height - 34.),
                    ))
                    .layout(Layout::top_down(Align::Min)),
            );
            child.set_clip_rect(r.shrink(8.));
            child.set_opacity(reveal);
            child.style_mut().animation_time = if c.reduced { 0. } else { 0.14 / c.speed };
            if fg.r() < 125 {
                *child.visuals_mut() = Visuals::light();
            }
            child.visuals_mut().override_text_color = Some(fg);
            if let Some(msg) = self
                .events
                .message()
                .filter(|_| !self.widgets.home(&self.c))
            {
                let (line, _) =
                    child.allocate_exact_size(vec2(child.available_width(), 20.), Sense::hover());
                controls::center_title(child.painter(), line, msg, 13., accent);
            }
            self.panel(&mut child, accent);
            if !self.open {
                ctx.request_repaint();
            }
        }
    }
}
