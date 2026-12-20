use eframe::egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
use eframe::egui::*;
pub fn install(ctx: &Context) {
    motion_ui::style::install_fonts(ctx);
    let path = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_default())
        .join("Fonts/segmdl2.ttf");
    if let Ok(bytes) = std::fs::read(path) {
        ctx.add_font(FontInsert {
            name: "Motion symbols".into(),
            data: FontData::from_owned(bytes),
            families: vec![InsertFontFamily {
                family: FontFamily::Proportional,
                priority: FontPriority::Lowest,
            }],
        });
    }
}
pub fn feedback(ui: &Ui, res: &Response) -> f32 {
    let active = res.hovered() || res.is_pointer_button_down_on();
    ui.ctx()
        .animate_bool_with_time(res.id.with("hover"), active, ui.style().animation_time)
}
pub fn icon(
    ui: &mut Ui,
    code: u32,
    name: &str,
    size: f32,
    tint: Color32,
    selected: bool,
) -> Response {
    let (r, res) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hover = feedback(ui, &res);
    let p = ui.painter();
    let fg = ui.visuals().text_color();
    if selected || hover > 0. {
        p.rect_filled(
            r,
            9,
            if selected {
                tint.gamma_multiply(0.24)
            } else {
                fg.gamma_multiply(0.1 * hover)
            },
        );
    }
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        char::from_u32(code).unwrap(),
        FontId::proportional(15.),
        if selected {
            motion_ui::style::mix(tint, fg, 0.32)
        } else {
            fg.gamma_multiply(0.68 + hover * 0.32)
        },
    );
    res.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    res.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(name)
}
pub fn transport(ui: &mut Ui, kind: i8, playing: bool, accent: Color32) -> bool {
    let main = kind == 0;
    let name = match kind {
        -1 => "Previous",
        1 => "Next",
        _ if playing => "Pause",
        _ => "Play",
    };
    let (r, res) =
        ui.allocate_exact_size(Vec2::splat(if main { 42. } else { 36. }), Sense::click());
    let t = feedback(ui, &res);
    let p = ui.painter();
    let press = ui.ctx().animate_bool_with_time(
        res.id.with("press"),
        res.is_pointer_button_down_on(),
        ui.style().animation_time * 0.55,
    );
    let c = r.center() + vec2(0., press);
    let fg = ui.visuals().text_color();
    let ink = if main {
        if accent.r() as u32 * 3 + accent.g() as u32 * 6 + accent.b() as u32 > 1450 {
            Color32::BLACK
        } else {
            Color32::WHITE
        }
    } else {
        fg
    };
    p.circle_filled(
        c,
        r.width() / 2. - 1. + t - press * 2.,
        if main {
            motion_ui::style::mix(accent, Color32::WHITE, t * 0.18)
        } else {
            fg.gamma_multiply(0.06 + t * 0.09)
        },
    );
    if main && playing {
        for dx in [-4., 4.] {
            p.rect_filled(
                Rect::from_center_size(c + vec2(dx, 0.), vec2(4., 16.)),
                1,
                ink,
            );
        }
    } else {
        let dir = if kind < 0 { -1. } else { 1. };
        let x = if main { 1. } else { -2. };
        let pts = [(x - 6., -8.), (x + 7., 0.), (x - 6., 8.)].map(|(x, y)| c + vec2(x * dir, y));
        p.add(Shape::convex_polygon(pts.to_vec(), ink, Stroke::NONE));
        if !main {
            p.rect_filled(
                Rect::from_center_size(c + vec2(7. * dir, 0.), vec2(3., 16.)),
                1,
                ink,
            );
        }
    }
    res.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    res.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(name)
        .clicked()
}

pub fn center_title(p: &Painter, r: Rect, title: &str, size: f32, fg: Color32) -> Rect {
    let mut job = text::LayoutJob::simple_singleline(
        title.replace(['\r', '\n'], " "),
        motion_ui::style::semibold(size),
        fg,
    );
    job.wrap.max_width = r.width().max(1.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    let g = p.layout_job(job);
    let bounds = Rect::from_center_size(r.center(), g.size());
    p.with_clip_rect(r).galley(bounds.min, g, fg);
    bounds
}

#[test]
fn track_titles_stay_centered() {
    let ctx = Context::default();
    let _ = ctx.run_ui(RawInput::default(), |ui| {
        for width in [96., 164., 264.] {
            let r = Rect::from_center_size(pos2(240., 21.5), vec2(width, 43.));
            for title in [
                "Sun",
                "An unusually long track name with several collaborators and a remix credit",
            ] {
                let b = center_title(ui.painter(), r, title, 14., Color32::WHITE);
                assert!((b.center() - r.center()).length() < 0.01 && b.width() <= width + 1.);
            }
        }
    });
}
