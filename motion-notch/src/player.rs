use crate::audio::Soloist;
use crate::{
    audio::Audio,
    media::{format_time, Command, Media, NowPlaying},
};
use eframe::egui::*;
pub struct Player {
    pub media: Media,
    pub audio: Audio,
    pub track: Option<NowPlaying>,
    version: u64,
    levels: [f32; 5],
    last_sample: f64,
    art: Option<TextureHandle>,
    key: String,
    pub color: Option<Color32>,
    changed: f64,
}
fn dominant(pixels: &[Color32]) -> Option<Color32> {
    let mut bins = [[0u32; 4]; 64];
    for c in pixels.iter().step_by(5) {
        let [r, g, b, a] = c.to_array();
        if a < 128 || r.max(g).max(b) < 58 {
            continue;
        }
        let bin = &mut bins[((r >> 6) * 16 + (g >> 6) * 4 + (b >> 6)) as usize];
        bin[0] += 1;
        bin[1] += r as u32;
        bin[2] += g as u32;
        bin[3] += b as u32;
    }
    let [n, r, g, b] = *bins.iter().max_by_key(|v| v[0])?;
    if n == 0 {
        return None;
    }
    Some(Color32::from_rgb((r / n) as _, (g / n) as _, (b / n) as _))
}
impl Player {
    pub fn new(ctx: Context) -> Self {
        Self {
            media: Media::start(ctx.clone()),
            audio: Audio::start(ctx),
            track: None,
            version: u64::MAX,
            levels: [0.; 5],
            last_sample: -1.,
            art: None,
            key: String::new(),
            color: None,
            changed: 0.,
        }
    }
    pub fn update(&mut self, ctx: &Context) {
        let v = self.media.version();
        if v == self.version {
            return;
        }
        self.version = v;
        self.track = self.media.now();
        let key = self
            .track
            .as_ref()
            .map(|n| format!("{}{}", n.title, n.art_key))
            .unwrap_or_default();
        if key != self.key {
            self.changed = ctx.input(|i| i.time);
            self.key = key;
            self.media
                .rejected
                .store(false, std::sync::atomic::Ordering::Relaxed);
            self.color = None;
            self.art = self.track.as_ref().and_then(|n| n.art.as_ref()).map(|img| {
                self.color = dominant(&img.pixels);
                ctx.load_texture("album", (**img).clone(), TextureOptions::LINEAR)
            });
        }
    }
    pub fn input(&self, ctx: &Context, wheel: bool, middle: bool) {
        let (scroll, mid) = ctx.input(|i| {
            (
                i.raw
                    .events
                    .iter()
                    .map(|e| {
                        if let Event::MouseWheel { delta, .. } = e {
                            delta.y
                        } else {
                            0.
                        }
                    })
                    .sum::<f32>(),
                i.pointer.button_clicked(PointerButton::Middle),
            )
        });
        if middle && mid && self.track.as_ref().is_some_and(|n| n.toggle) {
            self.media.send(Command::PlayPause);
        }
        if wheel && scroll != 0. {
            self.audio.control(Soloist::Step(scroll.signum() * 0.02));
        }
    }
    pub fn mini(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        fg: Color32,
        accent: Color32,
        reduced: bool,
    ) -> bool {
        let Some(n) = &self.track else { return false };
        if r.height() < 20. {
            return false;
        }
        let time = ui.input(|i| i.time);
        let fade = if reduced {
            1.
        } else {
            ((time - self.changed) * 4.).clamp(0., 1.) as f32
        };
        if fade < 1. || n.playing && !reduced {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(33));
        }
        ui.multiply_opacity(fade);
        let p = ui.painter();
        let col = motion_ui::style::mix(accent, fg, 0.3);
        let side = r.height().min(32.) - 9.;
        let cover = Rect::from_center_size(
            r.left_center() + vec2(12. + side / 2., 0.),
            Vec2::splat(side),
        );
        if let Some(tex) = &self.art {
            p.add(Shape::image(
                tex.id(),
                cover,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            ));
        }
        let text = r.shrink2(vec2(39., 0.));
        crate::controls::center_title(p, text, &n.title, 13., fg);
        if n.playing && !reduced && time - self.last_sample >= 0.03 {
            self.last_sample = time;
            self.levels.rotate_left(1);
            self.levels[4] = self.audio.peak().sqrt();
        }
        for (i, level) in self.levels.iter().enumerate() {
            let h = if n.playing && !reduced {
                3. + 14. * level
            } else {
                4.
            };
            p.rect_filled(
                Rect::from_center_size(
                    r.right_center() + vec2(-32. + 4. * i as f32, 0.),
                    vec2(2.3, h),
                ),
                2,
                col,
            );
        }
        true
    }
    // Both media layouts share the same session and pointer behaviour.
    pub fn volume_slider(&self, ui: &mut Ui, tint: Color32, compact: bool) {
        let state = self.audio.soloist(ui.ctx());
        let (level, muted) = state.unwrap_or_default();
        let fg = ui.visuals().text_color();
        let label = if state.is_none() {
            "Soloist unavailable"
        } else if muted {
            "Unmute Soloist"
        } else {
            "Mute Soloist"
        };
        ui.add_enabled_ui(state.is_some(), |ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.add_sized(
                [34., 26.],
                Label::new(
                    RichText::new(if state.is_none() {
                        "—".to_owned()
                    } else {
                        format!("{:.0}%", level * 100.)
                    })
                    .font(motion_ui::style::regular(11.))
                    .color(fg.gamma_multiply(0.72)),
                ),
            );
            let width = if compact {
                86.
            } else {
                (ui.available_width() - 86.).clamp(64., 106.)
            };
            let (r, res) = ui.allocate_exact_size(vec2(width, 26.), Sense::click_and_drag());
            #[cfg(test)]
            if compact {
                ui.data_mut(|d| d.insert_temp(Id::unique("home-volume-rect"), r));
            }
            let bar = r.shrink2(vec2(5., 0.));
            let mut shown = level;
            if state.is_some()
                && (res.clicked()
                    || res.dragged()
                    || res.drag_stopped()
                    || res.is_pointer_button_down_on())
            {
                if let Some(pt) = res.interact_pointer_pos() {
                    shown = ((pt.x - bar.left()) / bar.width()).clamp(0., 1.);
                    if (shown - level).abs() > 0.001 || muted {
                        self.audio.control(Soloist::Set(shown));
                    }
                }
            }
            let hover = crate::controls::feedback(ui, &res);
            let rail = Rect::from_center_size(bar.center(), vec2(bar.width(), 4. + 2. * hover));
            let x = rail.left() + rail.width() * shown;
            let p = ui.painter();
            p.rect_filled(rail, 4, fg.gamma_multiply(0.2));
            p.rect_filled(
                Rect::from_min_max(rail.min, pos2(x, rail.bottom())),
                4,
                if muted { fg.gamma_multiply(0.35) } else { tint },
            );
            if state.is_some() {
                p.circle_filled(pos2(x, rail.center().y), 3.5 + 1.5 * hover, fg);
            }
            res.on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Soloist volume")
                .on_disabled_hover_text(label);
            if crate::controls::icon(
                ui,
                if muted || level == 0. { 0xe74f } else { 0xe767 },
                label,
                26.,
                tint,
                muted,
            )
            .clicked()
            {
                self.audio.control(Soloist::Mute(!muted));
            }
            if !compact {
                ui.label(
                    RichText::new("Soloist")
                        .size(12.)
                        .color(fg.gamma_multiply(0.68)),
                );
            }
        });
    }
    pub fn home_height(&self) -> f32 {
        if self.track.is_some() {
            162.
        } else {
            126.
        }
    }
    pub fn show(&self, ui: &mut Ui, accent: Color32) {
        self.render(ui, accent, false)
    }
    pub fn render(&self, ui: &mut Ui, accent: Color32, home: bool) {
        use crate::controls::{icon, transport};
        use motion_ui::style::{mix, regular, semibold};
        let fg = ui.visuals().text_color();
        let tint = mix(accent, fg, 0.24);
        let muted = fg.gamma_multiply(0.68);
        let now = ui.input(|i| i.time);
        if let Some(n) = &self.track {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = if home { 12. } else { 16. };
                if let Some(tex) = &self.art {
                    let duration = ui.style().animation_time * 1.6;
                    let t = if duration > 0. {
                        crate::motion::smooth((now - self.changed) as f32, 0., duration)
                    } else {
                        1.
                    };
                    if t < 1. {
                        ui.ctx().request_repaint();
                    }
                    let (cover, _) = ui.allocate_exact_size(
                        Vec2::splat(if home { 92. } else { 100. }),
                        Sense::hover(),
                    );
                    let frame = cover.shrink((1. - t) * 3.);
                    Image::new((tex.id(), frame.size()))
                        .corner_radius(14)
                        .tint(Color32::WHITE.gamma_multiply(0.45 + 0.55 * t))
                        .paint_at(ui, frame);
                    ui.painter().rect_stroke(
                        frame,
                        14,
                        Stroke::new(1., Color32::from_white_alpha(26)),
                        StrokeKind::Inside,
                    );
                }
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    if home {
                        ui.spacing_mut().item_spacing.y = 2.;
                    }
                    ui.add(
                        Label::new(RichText::new(&n.title).font(semibold(if home {
                            16.
                        } else {
                            20.
                        })))
                        .truncate(),
                    );
                    let sub = if home || n.album.is_empty() {
                        n.artist.clone()
                    } else {
                        format!("{}  ·  {}", n.artist, n.album)
                    };
                    ui.add(
                        Label::new(RichText::new(sub).font(regular(14.)).color(muted)).truncate(),
                    );
                    ui.add_space(4.);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = if home { 5. } else { 9. };
                        if let Some(b) = n.shuffle.filter(|_| !home) {
                            if icon(ui, 0xe8b1, "Shuffle", 28., tint, b).clicked() {
                                self.media.send(Command::Shuffle(!b));
                            }
                        }
                        if n.can_previous && transport(ui, -1, n.playing, accent) {
                            self.media.send(Command::Previous);
                        }
                        if n.toggle && transport(ui, 0, n.playing, accent) {
                            self.media.send(Command::PlayPause);
                        }
                        if n.can_next && transport(ui, 1, n.playing, accent) {
                            self.media.send(Command::Next);
                        }
                        if let Some(m) = n.repeat.filter(|_| !home) {
                            if icon(
                                ui,
                                if m == 1 { 0xe8ed } else { 0xe8ee },
                                "Repeat",
                                28.,
                                tint,
                                m != 0,
                            )
                            .clicked()
                            {
                                self.media.send(Command::Repeat((m + 1) % 3));
                            }
                        }
                    });
                });
            });
            if let Some((pos, total)) = n.position() {
                ui.add_space(4.);
                let id = ui.make_persistent_id(("seek", &n.app_id, &n.title, &n.artist));
                let mut pending = ui.data(|d| d.get_temp::<(f64, f64)>(id));
                let mut rejected = self
                    .media
                    .rejected
                    .load(std::sync::atomic::Ordering::Relaxed);
                if let Some((target, sent)) = pending {
                    let elapsed = (now - sent).max(0.);
                    let expected = if n.playing {
                        (target + elapsed).min(total)
                    } else {
                        target
                    };
                    if rejected || (expected - pos).abs() < 0.85 {
                        pending = None;
                    } else if elapsed > 3. {
                        pending = None;
                        rejected = true;
                        self.media
                            .rejected
                            .store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                }
                let seek = n.can_seek || n.app_name == "MotionMusic";
                let (r, res) = ui.allocate_exact_size(
                    vec2(ui.available_width(), 26.),
                    if seek {
                        Sense::click_and_drag()
                    } else {
                        Sense::hover()
                    },
                );
                let bar = Rect::from_center_size(r.center(), vec2((r.width() - 104.).max(10.), 5.));
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(Id::unique("seek-rect"), bar));
                let mut shown = pending.map_or(pos, |(target, sent)| {
                    if n.playing {
                        (target + (now - sent).max(0.)).min(total)
                    } else {
                        target
                    }
                });
                let down = res.is_pointer_button_down_on() || res.dragged();
                if seek && (down || res.drag_stopped() || res.clicked()) {
                    if let Some(x) = res
                        .interact_pointer_pos()
                        .or_else(|| ui.input(|i| i.pointer.latest_pos()))
                        .map(|pt| pt.x)
                    {
                        shown = seek_target(bar, x, total);
                        if res.clicked() || res.drag_stopped() {
                            self.media
                                .rejected
                                .store(false, std::sync::atomic::Ordering::Relaxed);
                            self.media.send(Command::Seek(shown));
                            pending = Some((shown, now));
                            rejected = false;
                        }
                    }
                }
                if let Some(v) = pending {
                    ui.data_mut(|d| d.insert_temp(id, v));
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(80));
                } else {
                    ui.data_mut(|d| d.remove::<(f64, f64)>(id));
                }
                let p = ui.painter();
                let x = bar.left() + bar.width() * (shown / total).clamp(0., 1.) as f32;
                p.rect_filled(bar, 3, fg.gamma_multiply(0.18));
                p.rect_filled(Rect::from_min_max(bar.min, pos2(x, bar.bottom())), 3, tint);
                if seek {
                    p.circle_filled(
                        pos2(x, bar.center().y),
                        3.5 + 2.5 * crate::controls::feedback(ui, &res),
                        fg,
                    );
                    res.on_hover_cursor(CursorIcon::PointingHand);
                } else {
                    res.on_hover_text("This player does not offer seeking.");
                }
                p.text(
                    r.left_center(),
                    Align2::LEFT_CENTER,
                    format_time(shown),
                    regular(12.),
                    if down { tint } else { muted },
                );
                p.text(
                    r.right_center(),
                    Align2::RIGHT_CENTER,
                    if rejected && home {
                        "Retry".to_string()
                    } else {
                        format!("-{}", format_time(total - shown))
                    },
                    regular(12.),
                    muted,
                );
                if rejected && !home {
                    ui.colored_label(muted, "Seek not confirmed by the player.");
                }
            }
        } else {
            if home {
                ui.add_space(3.);
            }
            ui.label(RichText::new("Nothing playing").font(semibold(18.)));
            ui.label(RichText::new("Start playback in a Windows media app.").color(muted));
        }
        if home {
            return;
        }
        ui.horizontal(|ui| {
            if let Some(n) = &self.track {
                if n.sources > 1 && icon(ui, 0xe8ab, "Switch player", 26., tint, false).clicked() {
                    self.media.send(Command::Source);
                }
                ui.add_sized(
                    [110., 24.],
                    Label::new(RichText::new(&n.app_name).font(semibold(12.)).color(tint))
                        .truncate(),
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 5.;
                if icon(ui, 0xe7f5, "Audio output", 26., tint, false).clicked() {
                    crate::native::sound();
                }
                self.volume_slider(ui, tint, false);
            });
        });
    }
}
#[test]
fn dominant_color() {
    assert_eq!(dominant(&[Color32::RED; 100]), Some(Color32::RED));
    assert_eq!(dominant(&[]), None);
}

fn seek_target(bar: Rect, x: f32, total: f64) -> f64 {
    ((x - bar.left()) / bar.width()).clamp(0., 1.) as f64 * total
}
#[test]
fn scrubbing() {
    let r = Rect::from_min_size(pos2(50., 0.), vec2(300., 5.));
    assert_eq!(seek_target(r, 200., 180.), 90.);
    assert_eq!(seek_target(r, 0., 180.), 0.);
    assert_eq!(seek_target(r, 600., 180.), 180.);
}

#[test]
fn drag_sends_one_position_on_release() {
    check_drag(false);
}
#[test]
fn narrow_clock_island_seek() {
    check_drag(true);
}
#[cfg(test)]
fn check_drag(home: bool) {
    use crate::media::Timeline;
    let ctx = Context::default();
    crate::controls::install(&ctx);
    let mut player = Player::new(ctx.clone());
    let (media, rx) = Media::recorder();
    player.media = media;
    player.track = Some(NowPlaying {
        title: "Test".into(),
        artist: String::new(),
        album: String::new(),
        app_id: "MotionMusic.exe".into(),
        app_name: "MotionMusic".into(),
        playing: false,
        toggle: true,
        shuffle: None,
        repeat: None,
        sources: 1,
        can_previous: true,
        can_next: true,
        can_seek: false,
        timeline: Some(Timeline {
            position: 0.,
            duration: 200.,
            at: 0.,
        }),
        art: None,
        art_key: String::new(),
    });
    if home {
        player.art = Some(ctx.load_texture(
            "cover",
            ColorImage::filled([16, 16], Color32::BLUE),
            TextureOptions::LINEAR,
        ));
    }
    if home {
        let c = crate::Config::default();
        let mut widgets = crate::widgets::Widgets::new(ctx.clone(), &c);
        let _ = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(416., 128.))),
                ..Default::default()
            },
            |ui| widgets.panel(ui, &c, &player, Color32::BLUE, &mut false, &mut true),
        );
        let vol = ctx
            .data(|d| d.get_temp::<Rect>(Id::unique("home-volume-rect")))
            .unwrap();
        let seek = ctx
            .data(|d| d.get_temp::<Rect>(Id::unique("seek-rect")))
            .unwrap();
        assert!(
            vol.left() > seek.right()
                && vol.right() <= 416.
                && vol.bottom() <= 128.
                && (seek.center().y - vol.center().y).abs() < 5.,
            "{vol:?} {seek:?}"
        );
    }
    let render = |events| {
        let _ = ctx.run_ui(
            RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    if home {
                        vec2(248., 128.)
                    } else {
                        vec2(476., 240.)
                    },
                )),
                ..Default::default()
            },
            |ui| {
                player.render(ui, Color32::BLUE, home);
                if home {
                    assert!(
                        ui.min_rect().width() <= 249. && ui.min_rect().height() <= 129.,
                        "overflow {:?}",
                        ui.min_rect()
                    );
                }
            },
        );
    };
    render(vec![]);
    let bar = ctx
        .data(|d| d.get_temp::<Rect>(Id::unique("seek-rect")))
        .unwrap();
    let from = bar.left_center();
    let to = bar.center();
    let press = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::default(),
    };
    let tap = bar.left_center() + vec2(bar.width() * 0.75, 0.);
    render(vec![
        Event::PointerMoved(tap),
        press(tap, true),
        press(tap, false),
    ]);
    assert!(matches!(rx.try_recv(),Ok(Command::Seek(t)) if (t-150.).abs()<0.1));
    assert!(rx.try_recv().is_err());
    render(vec![Event::PointerMoved(from), press(from, true)]);
    render(vec![Event::PointerMoved(to)]);
    assert!(rx.try_recv().is_err());
    render(vec![press(to, false)]);
    assert!(matches!(rx.try_recv(),Ok(Command::Seek(t)) if (t-100.).abs()<0.1));
    assert!(rx.try_recv().is_err());
}
