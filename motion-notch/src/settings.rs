use eframe::egui::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
pub const STYLES: [&str; 6] = [
    "MacBook Notch",
    "Dynamic Island",
    "Minimal Bar",
    "Compact Pill",
    "Glass Island",
    "Custom",
];
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Config {
    pub clock_home: bool,
    pub width: f32,
    pub height: f32,
    pub wide: f32,
    pub tall: f32,
    pub radius: f32,
    pub style: usize,
    pub offset: i32,
    pub y: i32,
    pub theme: String,
    pub opacity: u8,
    pub border: f32,
    pub speed: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub reduced: bool,
    pub hover: f32,
    pub delay: f64,
    pub auto: bool,
    pub close: f64,
    pub monitor: usize,
    pub follow: bool,
    pub top: bool,
    pub gaming: bool,
    pub maximised: bool,
    pub hidden: bool,
    pub key: u8,
    pub alerts: [bool; 11],
    pub duration: f64,
    pub artwork: bool,
    pub custom_bg: [u8; 3],
    pub custom_accent: [u8; 3],
    pub tint: f32,
    pub edge: bool,
    pub scroll: bool,
    pub middle: bool,
    pub tabs: Vec<usize>,
    pub persist: bool,
    pub clipboard: bool,
    pub interval: f32,
    pub click: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            clock_home: true,
            width: 180.,
            height: 32.,
            wide: 520.,
            tall: 280.,
            radius: 16.,
            style: 0,
            offset: 0,
            y: 0,
            theme: "oled".into(),
            opacity: 255,
            border: 0.,
            speed: 1.,
            stiffness: 370.,
            damping: 30.,
            reduced: false,
            hover: 1.07,
            delay: 0.45,
            auto: false,
            close: 0.,
            monitor: 0,
            follow: false,
            top: true,
            gaming: true,
            maximised: false,
            hidden: false,
            key: b'N',
            alerts: [true; 11],
            duration: 2.,
            artwork: true,
            custom_bg: [10, 12, 20],
            custom_accent: [125, 140, 255],
            tint: 1.,
            edge: false,
            scroll: true,
            middle: true,
            tabs: (0..10).collect(),
            persist: false,
            clipboard: false,
            interval: 1.,
            click: true,
        }
    }
}
pub fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Motion/MotionNotch")
}
impl Config {
    pub fn load(name: &str) -> Option<Self> {
        toml::from_str(&std::fs::read_to_string(dir().join(name)).ok()?).ok()
    }
    pub fn save(&self, name: &str) -> Result<(), String> {
        std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
        let bytes = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = dir().join("settings.tmp");
        std::fs::write(&tmp, bytes)
            .and_then(|_| std::fs::rename(tmp, dir().join(name)))
            .map_err(|e| e.to_string())
    }
    pub fn normalise(&mut self) {
        self.style = self.style.min(5);
        self.offset = self.offset.clamp(-4000, 4000);
        self.y = self.y.clamp(0, 300);
        macro_rules! bound{($($f:ident:$min:expr,$max:expr);*)=>{$(self.$f=if self.$f.is_finite(){self.$f.clamp($min,$max)}else{Self::default().$f};)*}}
        let mut seen = std::collections::HashSet::new();
        self.tabs.retain(|i| *i < 10 && seen.insert(*i));
        if self.tabs.is_empty() {
            self.tabs.push(0);
        }
        bound!(tint:0.,1.;interval:0.5,5.;duration:0.5,6.;width:128.,360.;height:24.,70.;wide:460.,900.;tall:260.,600.;radius:0.,48.;speed:0.4,2.;stiffness:120.,700.;damping:18.,55.;hover:1.,1.2;delay:0.,2.;close:0.,30.;border:0.,3.);
    }
    pub fn size(&self) -> Vec2 {
        if self.clock_home {
            return vec2(128., 32.);
        }
        match self.style {
            2 => vec2(self.width, 8.),
            3 => vec2(120., 26.),
            _ => vec2(self.width, self.height),
        }
    }
    pub fn attached(&self) -> bool {
        self.clock_home || matches!(self.style, 0 | 2 | 5)
    }
    pub fn colors(&self, themes: &[motion_theme::Theme]) -> [Color32; 3] {
        if self.style == 5 {
            let [r, g, b] = self.custom_bg;
            let [x, y, z] = self.custom_accent;
            return [
                Color32::from_rgba_unmultiplied(r, g, b, self.opacity.max(80)),
                if r as u32 * 3 + g as u32 * 6 + b as u32 > 1450 {
                    Color32::BLACK
                } else {
                    Color32::WHITE
                },
                Color32::from_rgb(x, y, z),
            ];
        }
        let c = &motion_theme::find(themes, &self.theme).colors;
        let rgb = |x: motion_theme::Rgba| Color32::from_rgb(x.r, x.g, x.b);
        let mut bg = if self.theme == "oled" {
            Color32::BLACK
        } else {
            rgb(c.background)
        };
        if self.style == 4 {
            bg = Color32::from_rgb(32, 38, 56);
        }
        [
            Color32::from_rgba_unmultiplied(
                bg.r(),
                bg.g(),
                bg.b(),
                if self.style == 4 {
                    195
                } else {
                    self.opacity.max(80)
                },
            ),
            if self.theme == "oled" || self.style == 4 {
                Color32::WHITE
            } else {
                rgb(c.text)
            },
            rgb(c.accent),
        ]
    }
}
mod editor;
pub use editor::forget_navigation;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_roundtrip() {
        let mut c: Config = toml::from_str("width = nan\nstyle = 500").unwrap();
        c.normalise();
        assert_eq!(c.width, 180.);
        assert!(toml::from_str::<Config>(&toml::to_string(&c).unwrap()).unwrap() == c);
    }
}
