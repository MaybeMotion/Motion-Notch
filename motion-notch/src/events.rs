use crate::{native, netstatus::NetStatus, player::Player, Config};
use eframe::egui::*;
use std::{sync::atomic::Ordering, time::Duration};
pub const NAMES: [&str; 11] = [
    "Volume",
    "Output",
    "Track",
    "Battery",
    "Brightness",
    "Device arrival",
    "Network",
    "Caps Lock",
    "Num Lock",
    "Timer",
    "Mic mute",
];
#[derive(Clone)]
struct Alert {
    kind: usize,
    text: String,
    bar: Option<f32>,
    until: f64,
}
#[derive(Default)]
struct Queue(Vec<Alert>);
impl Queue {
    fn push(&mut self, id: usize, text: String, bar: Option<f32>, now: f64, ttl: f64) {
        self.0.retain(|e| e.kind != id && e.until > now);
        self.0.push(Alert {
            kind: id,
            text,
            bar,
            until: now + ttl,
        });
        self.0
            .sort_by_key(|e| [5, 4, 1, 6, 3, 2, 2, 3, 3, 9, 5][e.kind]);
    }
}
pub struct Events {
    queue: Queue,
    net: NetStatus,
    previous: [String; 11],
    first: bool,
    progress: crate::motion::Spring,
}
impl Events {
    pub fn timer(&mut self, now: f64, c: &Config) {
        if c.alerts[9] {
            self.queue
                .push(9, "Timer complete".into(), None, now, c.duration.max(4.));
        }
    }
    pub fn new(ctx: Context) -> Self {
        Self {
            queue: Queue::default(),
            net: NetStatus::start(ctx),
            previous: Default::default(),
            first: true,
            progress: Default::default(),
        }
    }
    pub fn message(&self) -> Option<&str> {
        self.queue.0.last().map(|e| e.text.as_str())
    }
    pub fn visible(&self) -> bool {
        !self.queue.0.is_empty()
    }
    pub fn tick(&mut self, player: &Player, c: &Config, ctx: &Context, now: f64) {
        self.queue.0.retain(|e| e.until > now && c.alerts[e.kind]);
        let mut check = |i: usize, msg: String, bar: Option<f32>| {
            if self.previous[i] != msg {
                if c.alerts[i] && !self.first && !self.previous[i].is_empty() && !msg.is_empty() {
                    self.queue.push(i, msg.clone(), bar, now, c.duration);
                }
                self.previous[i] = msg;
            }
        };
        if let Some(muted) = player.audio.microphone() {
            check(
                10,
                if muted {
                    "Microphone muted".into()
                } else {
                    "Microphone on".into()
                },
                None,
            );
        }
        if let Some(v) = player.audio.volume() {
            check(
                0,
                if v.muted {
                    "Muted".into()
                } else {
                    format!("Volume   {:.0}%", v.level * 100.)
                },
                Some(if v.muted { 0. } else { v.level }),
            );
            check(1, v.device, None);
        }
        if let Some(n) = &player.track {
            check(2, n.title.clone(), None);
        }
        if let Some((pct, ac)) = native::battery() {
            check(
                3,
                format!(
                    "{}   {pct}%",
                    if ac {
                        "Plugged in"
                    } else if pct <= 15 {
                        "Low battery"
                    } else {
                        "Battery"
                    }
                ),
                Some(pct as f32 / 100.),
            );
        }
        let b = native::BRIGHT.load(Ordering::Relaxed);
        if b <= 100 {
            check(4, format!("Brightness   {b}%"), Some(b as f32 / 100.));
        }
        if let Some(net) = self.net.state() {
            check(6, net.describe(), None);
        }
        if c.alerts[7] || c.alerts[8] {
            for (i, on) in native::locks().iter().enumerate() {
                check(
                    7 + i,
                    format!("{}   {}", NAMES[7 + i], if *on { "On" } else { "Off" }),
                    None,
                );
            }
        }
        if native::DEVICE.swap(false, Ordering::Relaxed) && c.alerts[5] {
            self.queue
                .push(5, "Device connected".into(), None, now, c.duration);
        }
        self.first = false;
        if let Some(e) = self.queue.0.last() {
            ctx.request_repaint_after(Duration::from_secs_f64(e.until - now));
            if let Some(v) = e.bar {
                if self
                    .progress
                    .step(v, ctx.input(|i| i.stable_dt), 320., 30., c.reduced)
                {
                    ctx.request_repaint();
                }
            }
        }
    }
    pub fn draw(&self, ui: &Ui, r: Rect, fg: Color32, accent: Color32) -> bool {
        let Some(e) = self.queue.0.last() else {
            return false;
        };
        let p = ui.painter().with_clip_rect(r.shrink(6.));
        if e.kind == 2 {
            crate::controls::center_title(&p, r.shrink2(vec2(16., 0.)), &e.text, 14., fg);
            return true;
        }
        if e.bar.is_some() {
            let b = Rect::from_center_size(r.right_center() - vec2(72., 0.), vec2(102., 5.));
            p.rect_filled(b, 3, Color32::from_gray(60));
            p.rect_filled(
                Rect::from_min_size(b.min, vec2(b.width() * self.progress.x.clamp(0., 1.), 5.)),
                3,
                accent,
            );
        }
        p.text(
            r.left_center() + vec2(15., 0.),
            Align2::LEFT_CENTER,
            &e.text,
            FontId::proportional(14.),
            fg,
        );
        true
    }
}
#[test]
fn priorities() {
    let mut q = Queue::default();
    for id in [2, 0, 0, 9, 2] {
        q.push(id, String::new(), None, 0., 1.);
    }
    assert_eq!(q.0.len(), 3);
    assert_eq!(q.0.last().unwrap().kind, 9);
    q.push(1, String::new(), None, 2., 1.);
    assert_eq!(q.0.len(), 1);
}
