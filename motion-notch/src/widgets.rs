use crate::{player::Player, shelf::Shelf, stats, Config};
use eframe::egui::*;
use std::time::Duration;
pub const NAMES: [&str; 10] = [
    "Media",
    "Shelf",
    "Time",
    "Notes",
    "System",
    "Audio",
    "Clipboard",
    "Calc",
    "Suite",
    "Calendar",
];
pub struct Widgets {
    suite: crate::suite::Suite,
    pub tools: bool,
    pub tab: usize,
    pub height: f32,
    pub shelf: Shelf,
    stats: stats::Stats,
    started: Option<f64>,
    elapsed: f64,
    deadline: Option<f64>,
    minutes: u32,
    clips: Vec<String>,
    notes: String,
    mixer: Vec<crate::audio::AppVolume>,
    x: f64,
    y: f64,
    op: usize,
    transition: f64,
    month: i32,
}
impl Widgets {
    pub fn new(ctx: Context, c: &Config) -> Self {
        Self {
            tools: false,
            tab: if c.clock_home && c.tabs.contains(&0) {
                0
            } else {
                c.tabs[0]
            },
            height: 235.,
            shelf: Shelf::load(c.persist),
            stats: stats::Stats::start(ctx, 1., true),
            started: None,
            elapsed: 0.,
            deadline: None,
            minutes: 5,
            suite: Default::default(),
            clips: vec![],
            notes: std::fs::read_to_string(crate::settings::dir().join("notes.txt"))
                .unwrap_or_default(),
            mixer: vec![],
            x: 0.,
            y: 0.,
            op: 0,
            transition: -1.,
            month: 0,
        }
    }
    pub fn tick(&mut self, ctx: &Context, c: &Config, now: f64) -> bool {
        if !c.clipboard {
            self.clips.clear()
        } else if crate::native::CLIP.swap(false, std::sync::atomic::Ordering::Relaxed) {
            if let Some(text) = crate::native::clipboard() {
                self.clips.retain(|x| x != &text);
                self.clips.insert(0, text);
                self.clips.truncate(20);
            }
        }
        if let Some(end) = self.deadline {
            if now >= end {
                self.deadline = None;
                return true;
            }
            ctx.request_repaint_after(Duration::from_secs_f64(end - now));
        }
        false
    }
    pub fn home(&self, c: &Config) -> bool {
        c.clock_home && !self.tools && self.tab == 0 && c.tabs.contains(&0)
    }
    fn dashboard(&mut self, ui: &mut Ui, c: &Config, player: &Player, accent: Color32) {
        use chrono::{Datelike, Local};
        use motion_ui::style::{regular, semibold};
        let now = Local::now();
        ui.ctx()
            .request_repaint_after(Duration::from_secs(60 - now.timestamp() as u64 % 60));
        let fg = ui.visuals().text_color();
        let rect = Rect::from_min_max(ui.cursor().min, ui.max_rect().max);
        let right = Rect::from_min_size(pos2(rect.right() - 154., rect.top()), vec2(154., 92.));
        let left = Rect::from_min_max(
            rect.min,
            pos2((right.left() - 14.).max(rect.left() + 1.), rect.bottom()),
        );
        let mut media = ui.new_child(
            UiBuilder::new()
                .max_rect(left)
                .layout(Layout::top_down(Align::Min)),
        );
        media.set_clip_rect(ui.clip_rect().intersect(left));
        player.render(&mut media, accent, true);
        let origin = if player.track.is_some() {
            right.left_top() + vec2(0., 100.)
        } else {
            left.left_top() + vec2(0., 62.)
        };
        let mut volume = ui.new_child(
            UiBuilder::new()
                .id_salt("home-volume")
                .max_rect(Rect::from_min_size(origin, vec2(154., 26.)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        player.volume_slider(&mut volume, motion_ui::style::mix(accent, fg, 0.24), true);
        let p = ui.painter().clone();
        let center = right.center_top();
        p.text(
            center + vec2(0., 15.),
            Align2::CENTER_CENTER,
            now.format("%H:%M"),
            semibold(25.),
            fg,
        );
        let mut nav = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(
            right.right_top() - vec2(28., 0.),
            Vec2::splat(28.),
        )));
        if crate::controls::icon(&mut nav, 0xe80a, "Widgets and settings", 28., accent, false)
            .clicked()
        {
            self.tools = true;
            self.transition = ui.input(|i| i.time);
            ui.ctx().request_repaint();
        }
        let days = Rect::from_min_max(right.min + vec2(0., 32.), right.max);
        if c.tabs.contains(&9)
            && ui
                .interact(days, ui.scope_id().with("week"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Calendar")
                .clicked()
        {
            self.tab = 9;
            self.transition = ui.input(|i| i.time);
            ui.ctx().request_repaint();
        }
        p.text(
            center + vec2(0., 42.),
            Align2::CENTER_CENTER,
            now.format("%B").to_string().to_uppercase(),
            semibold(10.),
            fg.gamma_multiply(0.76),
        );
        let today = now.date_naive();
        for i in 0..7 {
            let date =
                today + chrono::Duration::days(i - today.weekday().num_days_from_monday() as i64);
            let pos = center + vec2((i - 3) as f32 * 22., 80.);
            p.text(
                pos - vec2(0., 20.),
                Align2::CENTER_CENTER,
                ["M", "T", "W", "T", "F", "S", "S"][i as usize],
                regular(10.),
                fg.gamma_multiply(0.55),
            );
            if date == today {
                p.circle_filled(pos, 10., motion_ui::style::mix(accent, fg, 0.32));
            }
            p.text(
                pos,
                Align2::CENTER_CENTER,
                date.day(),
                semibold(11.),
                if date == today {
                    ui.visuals().extreme_bg_color
                } else {
                    fg
                },
            );
        }
    }
    pub fn panel(
        &mut self,
        ui: &mut Ui,
        c: &Config,
        player: &Player,
        accent: Color32,
        edit: &mut bool,
        open: &mut bool,
    ) {
        let now = ui.input(|i| i.time);
        if !c.tabs.contains(&self.tab) {
            self.tab = c.tabs[0];
        }

        let fade = if c.reduced {
            1.
        } else {
            motion_ui::anim::ease_out_cubic(
                ((now - self.transition) * 4.5 * f64::from(c.speed)).clamp(0., 1.) as f32,
            )
        };
        if fade < 1. {
            ui.ctx().request_repaint();
        }
        if self.home(c) {
            ui.multiply_opacity(fade);
            ui.add_space((1. - fade) * 7.);
            self.dashboard(ui, c, player, accent);
            return;
        }
        let symbols = [
            0xe8d6, 0xe8b7, 0xe916, 0xe70f, 0xe9d9, 0xe767, 0xe77f, 0xe8ef, 0xe80a, 0xe787,
        ];
        let width = ui.available_width();
        let top = ui.max_rect().top();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            let side = ((width - 100.) / c.tabs.len() as f32).clamp(26., 32.);
            for &id in &c.tabs {
                if crate::controls::icon(ui, symbols[id], NAMES[id], side, accent, self.tab == id)
                    .clicked()
                    && (self.tab != id || (id == 0 && self.tools))
                {
                    self.tools = false;
                    self.tab = id;
                    self.transition = now;
                    ui.ctx().request_repaint();
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if crate::controls::icon(ui, 0xe70e, "Collapse", 30., accent, false).clicked() {
                    *open = false;
                }
                if crate::controls::icon(ui, 0xe713, "Settings", 30., accent, false).clicked() {
                    *edit = true;
                    ui.ctx().request_repaint();
                }
            });
        });
        ui.add_space(10.);
        let header = ui.cursor().top() - top;
        let result = ScrollArea::vertical()
            .id_salt(self.tab)
            .min_scrolled_height(0.)
            .show(ui, |ui| {
                ui.multiply_opacity(fade);
                ui.add_space((1. - fade) * 8.);
                self.content(ui, c, player, now, accent);
            });
        if width >= c.wide - 45. {
            let h = (header + result.content_size.y + 34. - (1. - fade) * 8.)
                .ceil()
                .max(112.);
            if self.height != h {
                self.height = h;
                ui.ctx().request_repaint();
            }
        }
    }
    fn content(&mut self, ui: &mut Ui, c: &Config, player: &Player, now: f64, accent: Color32) {
        match self.tab {
            0 => player.show(ui, accent),
            1 => self.shelf.show(ui, c.persist),
            2 => self.time(ui, now),
            3 => {
                if ui
                    .add(
                        TextEdit::multiline(&mut self.notes)
                            .desired_width(f32::INFINITY)
                            .desired_rows(7)
                            .char_limit(32000)
                            .hint_text("Quick note / saved locally"),
                    )
                    .changed()
                {
                    let d = crate::settings::dir();
                    let _ = std::fs::create_dir_all(&d);
                    let _ = std::fs::write(d.join("notes.txt"), &self.notes);
                }
            }
            4 => {
                self.stats.set_interval(c.interval);
                self.stats
                    .keep_alive(stats::CPU | stats::RAM | stats::NET | stats::GPU);
                let s = self.stats.snapshot();
                if let Some(v) = s.cpu {
                    ui.label(format!("CPU   {v:.0}%"));
                    ui.add(ProgressBar::new(v / 100.));
                }
                if let Some(v) = s.ram_pct() {
                    ui.label(format!(
                        "Memory   {} / {}",
                        stats::format_gb(s.ram_used),
                        stats::format_gb(s.ram_total)
                    ));
                    ui.add(ProgressBar::new(v / 100.));
                } else {
                    ui.spinner();
                }
                if let Some(g) = s.gpu {
                    ui.label(format!("GPU   {:.0}%", g.util));
                    if let Some(temp) = g.temp {
                        ui.label(format!("{temp:.0} C"));
                    }
                    if let Some((used, total)) = g.vram {
                        ui.label(format!(
                            "VRAM   {} / {}",
                            stats::format_gb(used),
                            stats::format_gb(total)
                        ));
                    }
                }
                if let (Some(d), Some(u)) = (s.down, s.up) {
                    ui.label(format!(
                        "Download   {}     Upload   {}",
                        stats::format_rate(d),
                        stats::format_rate(u)
                    ));
                }
                if let Some((pct, ac)) = crate::native::battery() {
                    ui.label(format!(
                        "Battery   {pct}%   {}",
                        if ac { "Plugged in" } else { "On battery" }
                    ));
                }
            }
            5 => {
                ui.horizontal(|ui| {
                    if ui.button("Read app volumes").clicked() {
                        self.mixer = player.audio.apps().unwrap_or_default();
                    }
                    if ui.button("Windows sound settings").clicked() {
                        crate::native::sound();
                    }
                });
                for v in &mut self.mixer {
                    ui.horizontal(|ui| {
                        ui.label(if v.system {
                            "System".into()
                        } else {
                            crate::media::friendly_app_name(&v.exe)
                        });
                        if ui.checkbox(&mut v.muted, "Mute").changed() {
                            player.audio.mute_app(v.pid, v.muted);
                        }
                        if ui.add(Slider::new(&mut v.level, 0.0..=1.)).changed() {
                            player.audio.set_app(v.pid, v.level);
                        }
                    });
                }
            }
            6 => {
                if !c.clipboard {
                    ui.label("Clipboard history is off. Enable it in Settings to collect new text locally.");
                } else {
                    if ui.button("Clear history").clicked() {
                        self.clips.clear()
                    }
                    for text in &self.clips {
                        if ui.add(Button::new(text).truncate()).clicked() {
                            ui.ctx().copy_text(text.clone());
                        }
                    }
                }
            }
            7 => {
                ui.horizontal(|ui| {
                    ui.add(DragValue::new(&mut self.x));
                    for (i, k) in ["+", "-", "x", "/"].iter().enumerate() {
                        ui.selectable_value(&mut self.op, i, *k);
                    }
                    ui.add(DragValue::new(&mut self.y));
                });
                let z = match self.op {
                    0 => self.x + self.y,
                    1 => self.x - self.y,
                    2 => self.x * self.y,
                    _ => self.x / self.y,
                };
                ui.heading(if z.is_finite() {
                    z.to_string()
                } else {
                    "Undefined".into()
                });
            }
            8 => self.suite.show(ui, player),
            _ => calendar(ui, &mut self.month, accent),
        }
    }
    fn time(&mut self, ui: &mut Ui, now: f64) {
        ui.heading(
            chrono::Local::now()
                .format("%H:%M:%S    %a, %d %B")
                .to_string(),
        );
        ui.add_space(10.);
        ui.horizontal(|ui| {
            if let Some(end) = self.deadline {
                ui.strong(crate::media::format_time((end - now).ceil()));
                if ui.button("Cancel timer").clicked() {
                    self.deadline = None;
                }
            } else {
                ui.add(
                    DragValue::new(&mut self.minutes)
                        .range(1..=1440)
                        .suffix(" min"),
                );
                for (label, minutes) in [("Start", self.minutes), ("Focus 25", 25), ("Break 5", 5)]
                {
                    if ui.button(label).clicked() {
                        self.deadline = Some(now + minutes as f64 * 60.);
                    }
                }
            }
        });
        ui.horizontal(|ui| {
            let current = self.elapsed + self.started.map_or(0., |s| now - s);
            ui.label(format!(
                "Stopwatch   {}",
                crate::media::format_time(current)
            ));
            if ui
                .button(if self.started.is_some() {
                    "Pause"
                } else {
                    "Start"
                })
                .clicked()
            {
                if self.started.take().is_some() {
                    self.elapsed = current;
                } else {
                    self.started = Some(now);
                }
            }
            if ui.button("Reset").clicked() {
                self.started = None;
                self.elapsed = 0.;
            }
        });
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }
}

fn calendar(ui: &mut Ui, offset: &mut i32, accent: Color32) {
    use chrono::{Datelike, Months};
    let today = chrono::Local::now().date_naive();
    let base = today.with_day(1).unwrap();
    let first = if *offset >= 0 {
        base + Months::new(*offset as u32)
    } else {
        base - Months::new(offset.unsigned_abs())
    };
    ui.horizontal(|ui| {
        if ui.button("Prev").clicked() {
            *offset = (*offset - 1).max(-1200);
        }
        ui.strong(first.format("%B %Y").to_string());
        if ui.button("Next").clicked() {
            *offset = (*offset + 1).min(1200);
        }
        if ui.button("Today").clicked() {
            *offset = 0;
        }
    });
    Grid::new("month")
        .min_col_width(43.)
        .spacing(vec2(6., 3.))
        .show(ui, |ui| {
            for day in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] {
                ui.weak(day);
            }
            ui.end_row();
            let start = first.weekday().num_days_from_monday();
            for i in 0..42 {
                if let Some(date) = first.with_day((i + 1u32).saturating_sub(start)) {
                    if today == date {
                        ui.colored_label(accent, RichText::new(date.day().to_string()).strong());
                    } else {
                        ui.label(date.day().to_string());
                    }
                } else {
                    ui.label("");
                }
                if i % 7 == 6 {
                    ui.end_row();
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn widget_registry_survives_invalid_preferences() {
        let mut c = Config {
            tabs: vec![1, 1, 200, 9],
            ..Config::default()
        };
        c.normalise();
        assert_eq!(c.tabs, [1, 9]);
        c.tabs.clear();
        c.normalise();
        assert_eq!(c.tabs, [0]);
        assert!(!c.clipboard && !c.persist);
    }
    #[test]
    fn direct_navigation_and_content_height() {
        let ctx = Context::default();
        crate::controls::install(&ctx);
        let c = Config {
            clock_home: false,
            reduced: true,
            ..Default::default()
        };
        let player = Player::new(ctx.clone());
        let mut widgets = Widgets::new(ctx.clone(), &c);
        let mut draw = |events| {
            let _ = ctx.run_ui(
                RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(476., 246.))),
                    ..Default::default()
                },
                |ui| widgets.panel(ui, &c, &player, Color32::BLUE, &mut false, &mut true),
            );
            (widgets.tab, widgets.height)
        };
        let (tab, initial) = draw(vec![]);
        assert_eq!(tab, 0);
        assert!(initial < c.tall);
        let pos = pos2(331., 15.);
        let click = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        };
        draw(vec![Event::PointerMoved(pos), click(true)]);
        let (tab, after) = draw(vec![click(false)]);
        assert_eq!(tab, 9);
        assert!(after > initial);
    }
    #[test]
    fn first_open_includes_volume() {
        let ctx = Context::default();
        crate::controls::install(&ctx);
        let c = Config::default();
        let mut widgets = Widgets::new(ctx.clone(), &c);
        let player = Player::new(ctx.clone());
        let _ = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(416., 92.))),
                ..Default::default()
            },
            |ui| widgets.panel(ui, &c, &player, Color32::BLUE, &mut false, &mut true),
        );
        let rect = ctx
            .data(|d| d.get_temp::<Rect>(Id::unique("home-volume-rect")))
            .unwrap();
        assert!(
            rect.top() >= 60. && rect.bottom() <= 92. && rect.left() >= 0. && rect.right() < 248.,
            "{rect:?}"
        );
    }
    #[test]
    fn render_settings_and_widgets() {
        let ctx = Context::default();
        motion_ui::style::install_fonts(&ctx);
        let mut c = Config::default();
        let player = Player::new(ctx.clone());
        let mut widgets = Widgets::new(ctx.clone(), &c);
        let themes = motion_theme::builtin_themes();
        for tab in 0..=NAMES.len() {
            widgets.tab = tab;
            let width = if tab == NAMES.len() { 960. } else { 476. };
            let size = vec2(width, if tab == NAMES.len() { 720. } else { 246. });
            let out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ui| {
                    if tab == NAMES.len() {
                        c.editor(ui, &themes, 1, &mut String::new());
                    } else {
                        widgets.panel(ui, &c, &player, Color32::BLUE, &mut false, &mut true);
                    }
                    assert!(
                        ui.min_rect().width() <= width + 2.,
                        "tab {tab} overflow {:?}",
                        ui.min_rect()
                    );
                },
            );
            assert!(!out.shapes.is_empty());
        }
    }
}
