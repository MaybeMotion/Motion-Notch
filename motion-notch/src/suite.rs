//! Read only MotionHub's installed app manifest. Never execute a path outside its app directory.
use eframe::egui::*;
use std::{collections::BTreeMap, path::PathBuf, process::Command};
#[derive(serde::Deserialize)]
struct Record {
    dir: PathBuf,
    executable: String,
    version: String,
}
#[derive(serde::Deserialize)]
struct Installed {
    apps: BTreeMap<String, Record>,
}
#[derive(Default)]
pub struct Suite {
    items: Vec<(String, String, PathBuf)>,
    last: Option<f64>,
    error: String,
}
impl Suite {
    fn refresh(&mut self) -> Option<()> {
        self.items.clear();
        let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Motion");
        let state: Installed =
            serde_json::from_slice(&std::fs::read(root.join("Hub/installed.json")).ok()?).ok()?;
        for (id, rec) in state.apps {
            if !matches!(
                id.as_str(),
                "motion-launch"
                    | "motion-music"
                    | "motion-monitor"
                    | "motion-eq"
                    | "motion-habits"
                    | "motion-tool"
                    | "motion-play"
                    | "motion-bar"
                    | "motion-convert"
            ) {
                continue;
            }
            let Ok(base) = root.join("Apps").join(&id).canonicalize() else {
                continue;
            };
            let Ok(exe) = rec.dir.join(rec.executable).canonicalize() else {
                continue;
            };
            if exe.starts_with(&base)
                && exe
                    .extension()
                    .is_some_and(|v| v.eq_ignore_ascii_case("exe"))
                && exe.is_file()
            {
                self.items.push((id, rec.version, exe));
            }
        }
        Some(())
    }
    pub fn show(&mut self, ui: &mut Ui, player: &crate::player::Player) {
        let now = ui.input(|i| i.time);
        if self.last.is_none_or(|t| now - t > 5.) {
            self.refresh();
            self.last = Some(now);
        }
        ui.label("Installed by MotionHub");
        if self.items.is_empty() {
            ui.label("No supported apps found. MotionNotch works independently.");
        }
        for (id, version, path) in &self.items {
            ui.horizontal(|ui| {
                let name = match id.as_str() {
                    "motion-eq" => "MotionEQ",
                    "motion-launch" => "MotionLaunch",
                    "motion-monitor" => "MotionMonitor",
                    "motion-music" => "MotionMusic",
                    "motion-habits" => "MotionHabits",
                    "motion-play" => "MotionPlay",
                    "motion-tool" => "MotionTool",
                    "motion-bar" => "MotionBar",
                    _ => "MotionConvert",
                };
                if ui.button(name).clicked() {
                    if let Err(e) = Command::new(path)
                        .current_dir(path.parent().unwrap())
                        .spawn()
                    {
                        self.error = e.to_string();
                    }
                }
                ui.weak(version);
                if player.track.as_ref().is_some_and(|n| {
                    n.playing && crate::media::app_matches(&n.app_id, &path.to_string_lossy(), None)
                }) {
                    ui.label("Playing");
                }
            });
        }
        if !self.error.is_empty() {
            ui.label(&self.error);
        }
    }
}
#[test]
fn manifest() {
    let m: serde_json::Value = serde_json::from_str(include_str!("../../motion-app.json")).unwrap();
    assert_eq!(m["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(m["id"], env!("CARGO_PKG_NAME"));
    assert_eq!(m["executable"], "MotionNotch.exe");
}
