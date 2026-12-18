//! MotionBar settings shell and slider, with MotionShared controls and MotionHub theme tiles.
use super::*;
use eframe::egui;
use motion_theme::Theme;
use motion_ui::{
    anim,
    style::{mix, regular, semibold, Palette},
    widgets::{self, ButtonKind},
};
macro_rules! adjust {
    ($ui:expr,$p:expr,$c:ident,$field:ident,$title:literal,$range:expr,$step:expr,$fmt:literal) => {
        widgets::row($ui, $p, $title, "", |ui| {
            let mut value = $c.$field as f32;
            if slider(ui, $p, stringify!($field), &mut value, $range, $step, |v| {
                format!($fmt, v)
            })
            .changed()
            {
                $c.$field = value as _;
            }
        })
    };
}
const SIDEBAR_W: f32 = 212.;
const PAGE_SECS: f64 = 0.22;
#[derive(Clone, Copy, PartialEq, Default)]
enum Page {
    #[default]
    Layout,
    Modules,
    Appearance,
    General,
}
const PAGES: [(Page, &str, &str); 4] = [
    (Page::Layout, "Layout", "Shape, position and size"),
    (Page::Modules, "Modules", "Widgets and system events"),
    (Page::Appearance, "Appearance", "Themes, colour and motion"),
    (Page::General, "General", "Start-up and behaviour"),
];
#[derive(Default, Clone)]
struct Navigation {
    page: Page,
    page_since: f64,
    title: Option<[Color32; 2]>,
}
struct Editor<'a> {
    cfg: &'a mut Config,
    pal: Palette,
    themes: &'a [Theme],
    screens: usize,
    status: &'a mut String,
    nav: Navigation,
}
impl Config {
    pub fn editor(&mut self, ui: &mut Ui, themes: &[Theme], screens: usize, status: &mut String) {
        let id = Id::unique("notch-settings-navigation");
        let nav = ui
            .data(|d| d.get_temp::<Navigation>(id))
            .unwrap_or_else(|| Navigation {
                page_since: -1.,
                page: std::env::args()
                    .skip_while(|s| s != "--page")
                    .nth(1)
                    .and_then(|page| {
                        PAGES
                            .iter()
                            .find(|e| e.1.eq_ignore_ascii_case(&page))
                            .map(|e| e.0)
                    })
                    .unwrap_or_default(),
                ..Default::default()
            });
        let pal = Palette::from_theme(motion_theme::find(themes, &self.theme));
        let mut view = Editor {
            cfg: self,
            pal,
            themes,
            screens,
            status,
            nav,
        };
        view.show(ui);
        ui.data_mut(|d| d.insert_temp(id, view.nav));
    }
}
fn sidebar_fill(pal: &Palette) -> Color32 {
    mix(
        pal.background,
        pal.surface,
        if pal.dark { 0.35 } else { 0.6 },
    )
}
fn brand_mark(p: &Painter, c: Pos2, accent: Color32) {
    let r = Rect::from_center_size(c, vec2(28., 20.));
    p.rect_filled(
        r,
        CornerRadius {
            nw: 2,
            ne: 2,
            sw: 9,
            se: 9,
        },
        accent,
    );
    for (i, h) in [5., 10., 14., 9., 4.].iter().enumerate() {
        p.rect_filled(
            Rect::from_center_size(c + vec2(-8. + i as f32 * 4., -1.), vec2(2., *h)),
            1,
            Color32::WHITE,
        );
    }
}
fn open_path(path: &std::path::Path) {
    let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
}
fn slider(
    ui: &mut Ui,
    pal: &Palette,
    id: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    fmt: impl Fn(f32) -> String,
) -> egui::Response {
    let (lo, hi) = (*range.start(), *range.end());
    let w = 200.0;
    let (rect, mut resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click_and_drag());
    let resp_id = egui::Id::unique(("slider", id));
    let track = rect.shrink2(vec2(10.0, 0.0));
    if let Some(p) = resp.interact_pointer_pos() {
        if resp.dragged() || resp.clicked() || resp.drag_started() {
            let t = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
            let mut v = lo + t * (hi - lo);
            if step > 0.0 {
                v = (v / step).round() * step;
            }
            v = v.clamp(lo, hi);
            if (v - *value).abs() > f32::EPSILON {
                *value = v;
                resp.mark_changed();
            }
        }
    }
    let shown = value.clamp(lo, hi);
    let t = if hi > lo {
        (shown - lo) / (hi - lo)
    } else {
        0.0
    };
    let t = ui
        .ctx()
        .animate_value_with_time(resp_id, t, if resp.dragged() { 0.0 } else { 0.12 });
    let hover =
        ui.ctx()
            .animate_bool_with_time(resp_id.with("h"), resp.hovered() || resp.dragged(), 0.12);
    let p = ui.painter();
    let y = rect.center().y;
    let bar = Rect::from_min_max(pos2(track.left(), y - 2.5), pos2(track.right(), y + 2.5));
    p.rect_filled(bar, CornerRadius::same(3), mix(pal.surface, pal.text, 0.14));
    let x = track.left() + track.width() * t;
    p.rect_filled(
        Rect::from_min_max(bar.min, pos2(x, bar.bottom())),
        CornerRadius::same(3),
        pal.accent,
    );
    let r = 8.0 + 1.5 * hover;
    p.circle_filled(pos2(x, y + 1.0), r, Color32::from_black_alpha(45));
    p.circle_filled(pos2(x, y), r, Color32::WHITE);
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    // The value, to the left (rows lay controls out right to left).
    let label = fmt(*value);
    ui.add_sized(
        vec2(64.0, 28.0),
        egui::Label::new(
            egui::RichText::new(label)
                .font(semibold(13.0))
                .color(pal.muted),
        )
        .selectable(false),
    );
    resp
}
fn page_title(ui: &mut Ui, pal: &Palette, title: &str, sub: &str) {
    ui.label(
        egui::RichText::new(title)
            .font(semibold(26.0))
            .color(pal.text),
    );
    ui.add_space(2.0);
    ui.label(
        egui::RichText::new(sub)
            .font(regular(13.0))
            .color(pal.muted),
    );
    ui.add_space(4.0);
}
fn theme_card(
    ui: &mut Ui,
    theme: &Theme,
    active: bool,
    pal: &Palette,
    reduced: bool,
) -> egui::Response {
    let size = vec2(184.0, 146.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hover =
        ui.ctx()
            .animate_bool_with_time(resp.id, resp.hovered(), if reduced { 0.0 } else { 0.14 });
    let chosen = ui.ctx().animate_bool_with_time(
        resp.id.with("active"),
        active,
        if reduced { 0.0 } else { 0.2 },
    );
    let p = ui.painter();
    let mut t = Palette::from_theme(theme);
    if theme.id == "oled" {
        t.background = Color32::BLACK;
    }

    let card = rect.translate(vec2(0.0, -2.0 * hover));
    p.rect_filled(card, CornerRadius::same(12), widgets::card_fill(pal));
    let outline = mix(mix(pal.border, pal.muted, hover * 0.6), pal.accent, chosen);
    p.rect_stroke(
        card,
        CornerRadius::same(12),
        Stroke::new(1.0 + chosen, outline),
        StrokeKind::Inside,
    );

    let preview = Rect::from_min_size(card.min + vec2(10., 10.), vec2(card.width() - 20., 92.));
    p.rect_filled(preview, 8, mix(t.background, t.accent, 0.36));
    let island = Rect::from_center_size(preview.center_top() + vec2(0., 29.), vec2(120., 58.));
    p.rect_filled(
        island,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: 13,
            se: 13,
        },
        t.background,
    );
    p.rect_filled(
        Rect::from_min_size(island.min + vec2(10., 10.), Vec2::splat(25.)),
        5,
        t.accent,
    );
    for (y, w, col) in [(12., 61., t.text), (23., 39., t.muted)] {
        p.rect_filled(
            Rect::from_min_size(island.min + vec2(44., y), vec2(w, 5.)),
            3,
            col,
        );
    }
    for (w, col) in [(98., t.surface), (62., t.accent)] {
        p.rect_filled(
            Rect::from_min_size(island.min + vec2(11., 43.), vec2(w, 4.)),
            2,
            col,
        );
    }
    let name_y = card.bottom() - 22.0;
    p.text(
        pos2(card.left() + 14.0, name_y),
        egui::Align2::LEFT_CENTER,
        &theme.name,
        semibold(13.5),
        pal.text,
    );
    if chosen > 0.01 {
        let c = pos2(card.right() - 22.0, name_y);
        p.circle_filled(c, 8.0 * chosen, pal.accent);
        let s = Stroke::new(1.8, pal.on_accent.gamma_multiply(chosen));
        p.line_segment([c + vec2(-3.5, 0.0), c + vec2(-1.0, 2.5)], s);
        p.line_segment([c + vec2(-1.0, 2.5), c + vec2(3.5, -2.5)], s);
    }
    resp
}
impl Editor<'_> {
    fn sidebar(&mut self, ui: &mut Ui, rect: Rect, now: f64) {
        let pal = self.pal.clone();
        let reduced = self.cfg.reduced;
        let painter = ui.painter().clone();
        painter.rect_filled(rect, CornerRadius::ZERO, sidebar_fill(&pal));
        painter.vline(rect.right(), rect.y_range(), Stroke::new(1.0, pal.border));

        // The brand mark and name.
        let top = rect.top() + 26.0;
        brand_mark(&painter, pos2(rect.left() + 34.0, top + 14.0), pal.accent);
        painter.text(
            pos2(rect.left() + 56.0, top + 3.0),
            Align2::LEFT_TOP,
            "MotionNotch",
            semibold(17.0),
            pal.text,
        );
        painter.text(
            pos2(rect.left() + 56.0, top + 24.0),
            Align2::LEFT_TOP,
            format!("Settings · {}", env!("CARGO_PKG_VERSION")),
            regular(11.5),
            pal.faint,
        );

        // Page links, with a highlight that glides to the chosen one.
        let item_h = 52.0;
        let first = top + 70.0;
        let index = PAGES
            .iter()
            .position(|(p, _, _)| *p == self.nav.page)
            .unwrap_or(0) as f32;
        let y = ui.ctx().animate_value_with_time(
            egui::Id::unique("settings-nav"),
            first + index * (item_h + 4.0),
            if reduced { 0.0 } else { 0.22 },
        );
        let hl = Rect::from_min_size(
            pos2(rect.left() + 12.0, y),
            vec2(rect.width() - 24.0, item_h),
        );
        painter.rect_filled(
            hl,
            CornerRadius::same(10),
            mix(sidebar_fill(&pal), pal.text, 0.07),
        );
        painter.rect_filled(
            Rect::from_min_size(pos2(hl.left(), hl.top() + 14.0), vec2(3.0, item_h - 28.0)),
            CornerRadius::same(2),
            pal.accent,
        );

        for (i, (page, name, desc)) in PAGES.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(rect.left() + 12.0, first + i as f32 * (item_h + 4.0)),
                vec2(rect.width() - 24.0, item_h),
            );
            let resp = ui
                .interact(r, egui::Id::unique(("settings-page", i)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let hover = ui.ctx().animate_bool_with_time(
                resp.id,
                resp.hovered() && self.nav.page != *page,
                0.14,
            );
            if hover > 0.0 {
                painter.rect_filled(
                    r,
                    CornerRadius::same(10),
                    pal.text.gamma_multiply(0.04 * hover),
                );
            }
            let on = self.nav.page == *page;
            painter.text(
                pos2(r.left() + 16.0, r.top() + 10.0),
                Align2::LEFT_TOP,
                *name,
                semibold(14.0),
                if on {
                    pal.text
                } else {
                    mix(pal.muted, pal.text, hover)
                },
            );
            painter.text(
                pos2(r.left() + 16.0, r.top() + 29.0),
                Align2::LEFT_TOP,
                *desc,
                regular(11.5),
                pal.faint,
            );
            if resp.clicked() && !on {
                self.nav.page = *page;
                self.nav.page_since = now;
                ui.ctx().request_repaint();
            }
        }

        // Files, at the bottom.
        let b = rect.bottom() - 18.0;
        for (i, (label, path)) in [
            ("Open settings folder", dir()),
            ("Open themes folder", motion_theme::themes_dir()),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Rect::from_min_size(
                pos2(rect.left() + 12.0, b - (2 - i) as f32 * 34.0),
                vec2(rect.width() - 24.0, 30.0),
            );
            let resp = ui
                .interact(r, egui::Id::unique(("settings-file", i)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let hover = ui
                .ctx()
                .animate_bool_with_time(resp.id, resp.hovered(), 0.14);
            painter.rect_filled(
                r,
                CornerRadius::same(8),
                pal.text.gamma_multiply(0.05 * hover),
            );
            painter.text(
                pos2(r.left() + 16.0, r.center().y),
                Align2::LEFT_CENTER,
                label,
                regular(12.5),
                mix(pal.muted, pal.text, hover),
            );
            if resp.clicked() && std::fs::create_dir_all(&path).is_ok() {
                open_path(&path);
            }
        }
    }
    fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let pal = self.pal.clone();
        let colors = [sidebar_fill(&pal), pal.text];
        if self.nav.title != Some(colors) {
            crate::native::settings_title(&pal, colors[0]);
            self.nav.title = Some(colors);
        }
        let full = ui.max_rect();
        ui.painter()
            .rect_filled(full, CornerRadius::ZERO, pal.background);

        let side = Rect::from_min_size(full.min, vec2(SIDEBAR_W, full.height()));
        self.sidebar(ui, side, now);

        // The page: fades and rises in a little when you switch.
        let t = anim::ease_out_cubic(anim::progress(
            now,
            self.nav.page_since,
            PAGE_SECS,
            self.cfg.reduced,
        ));
        if t < 1.0 {
            ctx.request_repaint();
        }
        let content = Rect::from_min_max(pos2(side.right(), full.top()), full.max);
        let mut cui =
            ui.new_child(UiBuilder::new().max_rect(content.translate(vec2(0.0, (1.0 - t) * 10.0))));
        cui.multiply_opacity(t);
        egui::ScrollArea::vertical()
            .id_salt(("settings-scroll", self.nav.page as u8))
            .auto_shrink([false, false])
            .show(&mut cui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin {
                        left: 36,
                        right: 36,
                        top: 28,
                        bottom: 40,
                    })
                    .show(ui, |ui| {
                        // Never wider than the window (set_max_width alone can widen it).
                        ui.set_max_width(ui.available_width().min(760.0));
                        if !self.status.is_empty() {
                            ui.colored_label(pal.accent, self.status.as_str());
                            ui.add_space(8.);
                        }
                        match self.nav.page {
                            Page::Layout => self.layout(ui),
                            Page::Modules => self.modules(ui),
                            Page::Appearance => self.appearance(ui),
                            Page::General => self.general(ui),
                        }
                    });
            });
    }
    fn layout(&mut self, ui: &mut Ui) {
        let p = &self.pal;
        let c = &mut *self.cfg;
        page_title(
            ui,
            p,
            "Layout",
            "Choose the shape, size and position of your notch.",
        );
        ui.add_space(16.);
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 112.), Sense::hover());
        let paint = ui.painter();
        paint.rect_filled(area, 12, mix(p.surface, p.accent, 0.27));
        let [bg, fg, accent] = c.colors(self.themes);
        let size = c.size();
        let center = area.center_top() + vec2(0., size.y / 2. + if c.attached() { 0. } else { 9. });
        let r = Rect::from_center_size(center, size);
        let path = crate::motion::contour(
            r,
            if !c.clock_home && matches!(c.style, 1 | 3 | 4) {
                size.y / 2.
            } else {
                c.radius
            },
            c.attached(),
        );
        let mut mesh = Mesh::default();
        for i in 0..34 {
            mesh.colored_vertex(path[i], bg);
            mesh.colored_vertex(path[67 - i], bg);
            let j = (i * 2) as u32;
            if j > 0 {
                mesh.add_triangle(j - 2, j - 1, j);
                mesh.add_triangle(j - 1, j + 1, j);
            }
        }
        paint.add(mesh);
        if c.border > 0. {
            paint.add(if c.attached() {
                Shape::line(path, Stroke::new(c.border, accent))
            } else {
                Shape::closed_line(path, Stroke::new(c.border, accent))
            });
        }
        if c.clock_home {
            paint.text(
                r.center(),
                Align2::CENTER_CENTER,
                chrono::Local::now().format("%H:%M"),
                semibold(15.),
                fg,
            );
        } else if size.y > 18. {
            paint.text(
                r.left_center() + vec2(14., 0.),
                Align2::LEFT_CENTER,
                chrono::Local::now().format("%H:%M"),
                regular(14.),
                fg,
            );
            for (i, h) in [4., 10., 15., 8., 5.].iter().enumerate() {
                paint.rect_filled(
                    Rect::from_center_size(
                        r.right_center() + vec2(-36. + i as f32 * 5., 0.),
                        vec2(2.6, *h),
                    ),
                    2,
                    accent,
                );
            }
        }
        paint.text(
            area.center_bottom() - vec2(0., 16.),
            Align2::CENTER_CENTER,
            format!("{}    /    {:.0} × {:.0}", STYLES[c.style], size.x, size.y),
            regular(12.),
            p.text,
        );
        widgets::group_label(ui, p, "Placement");
        widgets::card(ui, p, |ui| {
            toggle(
                ui,
                p,
                "Clock island",
                "Centred clock with a media and week view.",
                &mut c.clock_home,
                c.reduced,
            );
            widgets::divider(ui, p);
            if !c.clock_home {
                widgets::row(ui, p, "Shape", "", |ui| {
                    ComboBox::from_id_salt("shape")
                        .width(184.)
                        .selected_text(STYLES[c.style])
                        .show_ui(ui, |ui| {
                            for (idx, name) in STYLES.iter().enumerate() {
                                ui.selectable_value(&mut c.style, idx, *name);
                            }
                        });
                });
                widgets::divider(ui, p);
            }
            widgets::row(
                ui,
                p,
                "Display",
                "Display 1 is your primary screen.",
                |ui| {
                    let chosen = if c.follow {
                        "Follow active display".into()
                    } else {
                        format!(
                            "Display {}",
                            if c.monitor < self.screens {
                                c.monitor + 1
                            } else {
                                1
                            }
                        )
                    };
                    ComboBox::from_id_salt("screen")
                        .width(184.)
                        .selected_text(chosen)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(c.follow, "Follow active display")
                                .clicked()
                            {
                                c.follow = true;
                            }
                            for i in 0..self.screens {
                                if ui
                                    .selectable_label(
                                        !c.follow && c.monitor == i,
                                        format!("Display {}", i + 1),
                                    )
                                    .clicked()
                                {
                                    c.follow = false;
                                    c.monitor = i;
                                }
                            }
                        });
                },
            );
            widgets::divider(ui, p);
            adjust!(
                ui,
                p,
                c,
                offset,
                "Horizontal offset",
                -1600.0..=1600.,
                1.,
                "{:.0} px"
            );
            widgets::divider(ui, p);
            adjust!(ui, p, c, y, "Top inset", 0.0..=300., 1., "{:.0} px");
        });
        widgets::group_label(ui, p, "Dimensions");
        widgets::card(ui, p, |ui| {
            if !c.clock_home && c.style != 3 {
                adjust!(ui, p, c, width, "Width", 128.0..=360., 1., "{:.0} px");
                widgets::divider(ui, p);
            }
            if !c.clock_home && !matches!(c.style, 2 | 3) {
                adjust!(ui, p, c, height, "Height", 24.0..=70., 1., "{:.0} px");
                widgets::divider(ui, p);
            }
            adjust!(
                ui,
                p,
                c,
                wide,
                "Expanded width",
                460.0..=900.,
                1.,
                "{:.0} px"
            );
            widgets::divider(ui, p);
            adjust!(
                ui,
                p,
                c,
                tall,
                "Maximum height",
                260.0..=600.,
                1.,
                "{:.0} px"
            );
            if c.attached() {
                widgets::divider(ui, p);
                adjust!(ui, p, c, radius, "Corner radius", 0.0..=48., 1., "{:.0} px");
            }
        });
    }
    fn modules(&mut self, ui: &mut Ui) {
        let p = &self.pal;
        let c = &mut *self.cfg;
        page_title(
            ui,
            p,
            "Modules",
            "The first enabled widget opens at launch. Use the arrows to change the order.",
        );
        widgets::group_label(ui, p, "Widgets");
        let names = crate::widgets::NAMES;
        let mut order = c.tabs.clone();
        order.extend((0..names.len()).filter(|id| !c.tabs.contains(id)));
        widgets::card(ui, p, |ui| {
            for (idx, id) in order.into_iter().enumerate() {
                if idx > 0 {
                    widgets::divider(ui, p);
                }
                let slot = c.tabs.iter().position(|x| *x == id);
                let mut enabled = slot.is_some();
                widgets::row(
                    ui,
                    p,
                    names[id],
                    if slot == Some(0) {
                        "Opens at launch"
                    } else {
                        ""
                    },
                    |ui| {
                        ui.add_enabled_ui(!enabled || c.tabs.len() > 1, |ui| {
                            if widgets::toggle(ui, p, &mut enabled, c.reduced).changed() {
                                if enabled {
                                    c.tabs.push(id)
                                } else {
                                    c.tabs.retain(|n| *n != id)
                                }
                            }
                        });
                        if let Some(i) = slot.filter(|_| enabled) {
                            if i + 1 < c.tabs.len()
                                && widgets::button(ui, p, "Down", ButtonKind::Secondary).clicked()
                            {
                                c.tabs.swap(i, i + 1);
                            }
                            if i > 0
                                && widgets::button(ui, p, "Up", ButtonKind::Secondary).clicked()
                            {
                                c.tabs.swap(i - 1, i);
                            }
                        }
                    },
                );
            }
        });
        widgets::group_label(ui, p, "Storage and updates");
        widgets::card(ui, p, |ui| {
            toggle(
                ui,
                p,
                "Keep shelf between sessions",
                "Pinned items are always saved.",
                &mut c.persist,
                c.reduced,
            );
            widgets::divider(ui, p);
            toggle(
                ui,
                p,
                "Clipboard history",
                "Keep 20 text clips in memory. Unmarked passwords may be included.",
                &mut c.clipboard,
                c.reduced,
            );
            widgets::divider(ui, p);
            adjust!(
                ui,
                p,
                c,
                interval,
                "System refresh",
                0.5..=5.,
                0.1,
                "{:.1} s"
            );
        });
        widgets::group_label(ui, p, "System events");
        widgets::card(ui, p, |ui| {
            adjust!(
                ui,
                p,
                c,
                duration,
                "Show each event for",
                0.5..=6.,
                0.1,
                "{:.1} s"
            );
            for (flag, name) in c.alerts.iter_mut().zip(crate::events::NAMES) {
                widgets::divider(ui, p);
                toggle(ui, p, name, "", flag, c.reduced);
            }
        });
    }
    fn appearance(&mut self, ui: &mut Ui) {
        let p = &self.pal;
        let c = &mut *self.cfg;
        page_title(ui, p, "Appearance", "Changes apply straight away.");
        widgets::group_label(ui, p, "Theme");
        let mut oled = motion_theme::find(self.themes, "midnight").clone();
        oled.id = "oled".into();
        oled.name = "OLED Black".into();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(14., 14.);
            for theme in std::iter::once(&oled).chain(self.themes) {
                if theme_card(ui, theme, theme.id == c.theme, p, c.reduced).clicked() {
                    c.theme = theme.id.clone();
                }
            }
        });
        widgets::group_label(ui, p, "Surface");
        widgets::card(ui, p, |ui| {
            if c.style == 5 {
                widgets::row(ui, p, "Custom background", "", |ui| {
                    ui.color_edit_button_srgb(&mut c.custom_bg);
                });
                widgets::divider(ui, p);
                widgets::row(ui, p, "Custom accent", "", |ui| {
                    ui.color_edit_button_srgb(&mut c.custom_accent);
                });
                widgets::divider(ui, p);
            }
            if c.style != 4 {
                adjust!(ui, p, c, opacity, "Opacity", 80.0..=255., 1., "{:.0}");
                widgets::divider(ui, p);
            }
            adjust!(ui, p, c, border, "Outline", 0.0..=3., 0.1, "{:.1} px");
            widgets::divider(ui, p);
            toggle(
                ui,
                p,
                "Album colours",
                "Tint the notch with the current artwork.",
                &mut c.artwork,
                c.reduced,
            );
            if c.artwork {
                widgets::divider(ui, p);
                adjust!(ui, p, c, tint, "Colour intensity", 0.0..=1., 0.01, "{:.2}");
            }
        });
        widgets::group_label(ui, p, "Motion");
        widgets::card(ui, p, |ui| {
            let reduced = c.reduced;
            toggle(
                ui,
                p,
                "Reduce motion",
                "Skip spring and page transitions.",
                &mut c.reduced,
                reduced,
            );
            if !c.reduced {
                widgets::divider(ui, p);
                adjust!(ui, p, c, speed, "Animation speed", 0.4..=2., 0.05, "{:.2}×");
                widgets::divider(ui, p);
                adjust!(
                    ui,
                    p,
                    c,
                    stiffness,
                    "Spring stiffness",
                    120.0..=700.,
                    1.,
                    "{:.0}"
                );
                widgets::divider(ui, p);
                adjust!(ui, p, c, damping, "Damping", 18.0..=55., 1., "{:.0}");
            }
            widgets::divider(ui, p);
            adjust!(ui, p, c, hover, "Hover scale", 1.0..=1.2, 0.01, "{:.2}×");
        });
    }

    fn general(&mut self, ui: &mut Ui) {
        let p = &self.pal;
        let c = &mut *self.cfg;
        page_title(
            ui,
            p,
            "General",
            "Choose how MotionNotch starts and responds to you.",
        );
        widgets::group_label(ui, p, "Start-up");
        widgets::card(ui, p, |ui| {
            let mut startup = crate::startup::is_enabled();
            let before = startup;
            toggle(
                ui,
                p,
                "Start with Windows",
                if crate::startup::points_elsewhere() {
                    "A different copy is registered at sign-in."
                } else {
                    "Launch MotionNotch when you sign in."
                },
                &mut startup,
                c.reduced,
            );
            if before != startup {
                if let Err(e) = crate::startup::set_enabled(startup) {
                    *self.status = e;
                }
            }
            widgets::divider(ui, p);
            toggle(
                ui,
                p,
                "Start hidden",
                "Show the notch from the tray or with your shortcut.",
                &mut c.hidden,
                c.reduced,
            );
            widgets::divider(ui, p);
            widgets::row(
                ui,
                p,
                "Toggle shortcut",
                "Expand or collapse from any app.",
                |ui| {
                    ComboBox::from_id_salt("shortcut")
                        .width(146.)
                        .selected_text(if c.key == 0 {
                            "Off".into()
                        } else {
                            format!("Ctrl + Alt + {}", c.key as char)
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut c.key, 0, "Off");
                            for k in b'A'..=b'Z' {
                                ui.selectable_value(
                                    &mut c.key,
                                    k,
                                    format!("Ctrl + Alt + {}", k as char),
                                );
                            }
                        });
                },
            );
        });
        widgets::group_label(ui, p, "Interaction");
        widgets::card(ui, p, |ui| {
            toggle(ui, p, "Click to expand", "", &mut c.click, c.reduced);
            widgets::divider(ui, p);
            toggle(ui, p, "Expand on hover", "", &mut c.auto, c.reduced);
            if c.auto {
                widgets::divider(ui, p);
                adjust!(ui, p, c, delay, "Hover delay", 0.0..=2., 0.05, "{:.2} s");
            }
            widgets::divider(ui, p);
            adjust!(
                ui,
                p,
                c,
                close,
                "Collapse delay (0 disables)",
                0.0..=30.,
                0.1,
                "{:.1} s"
            );
            widgets::divider(ui, p);
            toggle(
                ui,
                p,
                "Scroll to change Soloist volume",
                "",
                &mut c.scroll,
                c.reduced,
            );
            widgets::divider(ui, p);
            toggle(
                ui,
                p,
                "Middle-click to play or pause",
                "",
                &mut c.middle,
                c.reduced,
            );
        });
        widgets::group_label(ui, p, "Visibility");
        widgets::card(ui, p, |ui| {
            toggle(ui, p, "Always on top", "", &mut c.top, c.reduced);
            widgets::divider(ui, p);
            toggle(
                ui,
                p,
                "Auto-hide",
                "Move the pointer to the top edge to reveal the notch.",
                &mut c.edge,
                c.reduced,
            );
            widgets::divider(ui, p);
            toggle(
                ui,
                p,
                "Gaming mode",
                "Hide over full-screen games and video.",
                &mut c.gaming,
                c.reduced,
            );
            widgets::divider(ui, p);
            toggle(
                ui,
                p,
                "Hide over maximised windows",
                "",
                &mut c.maximised,
                c.reduced,
            );
        });
        widgets::group_label(ui, p, "Preferences");
        widgets::card(ui, p, |ui| {
            widgets::row(
                ui,
                p,
                "Local backup",
                "Stored as backup.toml in your settings folder.",
                |ui| {
                    if widgets::button(ui, p, "Save backup", ButtonKind::Primary).clicked() {
                        *self.status = c
                            .save("backup.toml")
                            .err()
                            .unwrap_or_else(|| "Saved backup.toml".into());
                    }
                    if widgets::button(ui, p, "Restore", ButtonKind::Secondary).clicked() {
                        if let Some(mut v) = Config::load("backup.toml") {
                            v.normalise();
                            *c = v;
                            *self.status = "Settings restored".into();
                        } else {
                            *self.status = "No valid backup found".into();
                        }
                    }
                },
            );
            widgets::divider(ui, p);
            widgets::row(
                ui,
                p,
                "Reset preferences",
                "Your notes and pinned files will be kept.",
                |ui| {
                    if widgets::button(ui, p, "Reset", ButtonKind::Danger).clicked() {
                        *c = Config::default();
                        *self.status = "Defaults restored".into();
                    }
                },
            );
        });
    }
}
fn toggle(ui: &mut Ui, p: &Palette, name: &str, desc: &str, value: &mut bool, reduced: bool) {
    widgets::row(ui, p, name, desc, |ui| {
        widgets::toggle(ui, p, value, reduced);
    });
}
pub fn forget_navigation(ui: &Ui) {
    ui.data_mut(|d| d.remove::<Navigation>(Id::unique("notch-settings-navigation")));
}

#[test]
fn sidebar_clicks_switch_pages_at_minimum_width() {
    let ctx = Context::default();
    motion_ui::style::install_fonts(&ctx);
    let themes = motion_theme::builtin_themes();
    let mut cfg = Config {
        reduced: true,
        ..Default::default()
    };
    let nav_id = Id::unique("notch-settings-navigation");
    for idx in [0, 1, 2, 3, 0] {
        let pos = pos2(76., 120. + idx as f32 * 56.);
        for press in [None, Some(true), Some(false), None] {
            let mut events = vec![Event::PointerMoved(pos)];
            if let Some(pressed) = press {
                events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::default(),
                });
            }
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(780., 520.))),
                events,
                ..Default::default()
            };
            let output = ctx.run_ui(input, |ui| cfg.editor(ui, &themes, 2, &mut String::new()));
            assert!(!output.shapes.is_empty());
        }
        let nav = ctx.data(|d| d.get_temp::<Navigation>(nav_id)).unwrap();
        assert_eq!(nav.page as usize, idx);
    }
}
