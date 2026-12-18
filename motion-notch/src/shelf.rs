use eframe::egui::*;
use std::path::{Path, PathBuf};
use windows::{
    core::HSTRING,
    Win32::{
        System::{Com::IDataObject, Ole::DROPEFFECT_COPY},
        UI::Shell::*,
    },
};
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Shelf {
    #[serde(skip)]
    previews: Option<crate::thumbnails::Thumbnails>,
    paths: Vec<PathBuf>,
    pins: Vec<PathBuf>,
    #[serde(skip)]
    selected: Vec<PathBuf>,
    #[serde(skip)]
    pub hovering: bool,
    #[serde(skip)]
    error: String,
}
fn open(p: &Path) {
    unsafe {
        ShellExecuteW(
            None,
            windows::core::w!("open"),
            &HSTRING::from(p.as_os_str()),
            None,
            None,
            windows::Win32::UI::WindowsAndMessaging::SW_SHOW,
        );
    }
}
fn drag(paths: &[PathBuf]) {
    unsafe {
        let ids: Vec<_> = paths
            .iter()
            .map(|p| ILCreateFromPathW(&HSTRING::from(p.as_os_str())) as *const Common::ITEMIDLIST)
            .filter(|p| !p.is_null())
            .collect();
        if !ids.is_empty() {
            if let Ok(obj) = SHCreateShellItemArrayFromIDLists(&ids)
                .and_then(|items| items.BindToHandler::<_, IDataObject>(None, &BHID_DataObject))
            {
                let _ = SHDoDragDrop(None, &obj, None, DROPEFFECT_COPY);
            }
        }
        for id in ids {
            ILFree(Some(id));
        }
    }
}
impl Shelf {
    pub fn load(persist: bool) -> Self {
        let mut s: Self = std::fs::read_to_string(crate::settings::dir().join("shelf.toml"))
            .ok()
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default();
        if !persist {
            s.paths = s.pins.clone();
        }
        s
    }
    pub fn save(&mut self, persist: bool) {
        let d = crate::settings::dir();
        let snapshot = Self {
            paths: if persist {
                self.paths.clone()
            } else {
                self.pins.clone()
            },
            pins: self.pins.clone(),
            ..Default::default()
        };
        if std::fs::create_dir_all(&d).is_err()
            || toml::to_string(&snapshot)
                .ok()
                .and_then(|s| std::fs::write(d.join("shelf.toml"), s).ok())
                .is_none()
        {
            self.error = "Could not save shelf".into();
        }
    }
    fn add(&mut self, p: PathBuf) {
        if !self.paths.contains(&p) && self.paths.len() < 100 {
            self.paths.push(p);
        }
    }
    pub fn receive(&mut self, ctx: &Context, persist: bool) -> bool {
        let (hover, files) =
            ctx.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.clone()));
        self.hovering = hover;
        let added = !files.is_empty();
        for p in files.into_iter().map(|f| f.path().to_path_buf()) {
            self.add(p);
        }
        if added {
            self.save(persist);
        }
        hover || added
    }
    fn clear(&mut self) {
        self.paths.retain(|p| self.pins.contains(p));
        self.selected.clear();
    }
    pub fn show(&mut self, ui: &mut Ui, persist: bool) {
        let mut dirty = false;
        ui.horizontal(|ui| {
            ui.strong(format!("{} / 100", self.paths.len()));
            if ui.button("Clear unpinned").clicked() {
                self.clear();
                dirty = true;
            }
            ui.label("Ctrl-click to select · drag to copy");
        });
        if self.hovering || self.paths.is_empty() {
            ui.add_space(24.);
            ui.vertical_centered(|ui| {
                ui.heading("Drop files or folders here");
                ui.label("The shelf keeps references only.");
            });
            return;
        }
        let previews = self
            .previews
            .get_or_insert_with(|| crate::thumbnails::Thumbnails::new(ui.ctx().clone()));
        previews.update(ui.ctx(), &self.paths);
        let mut remove = None;
        for p in &self.paths {
            ui.horizontal(|ui| {
                let pin = self.pins.contains(p);
                if ui.small_button(if pin { "Unpin" } else { "Pin" }).clicked() {
                    if pin {
                        self.pins.retain(|x| x != p)
                    } else {
                        self.pins.push(p.clone())
                    }
                    dirty = true;
                }
                previews.show(ui, p);
                let label = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy();
                let response = ui
                    .add_sized(
                        [ui.available_width() - 167., 24.],
                        Button::new(label.as_ref())
                            .truncate()
                            .selected(self.selected.contains(p))
                            .sense(Sense::click_and_drag()),
                    )
                    .on_hover_text(p.display().to_string());
                if response.clicked() {
                    let ctrl = ui.input(|i| i.modifiers.ctrl);
                    if !ctrl {
                        self.selected.clear()
                    }
                    if self.selected.contains(p) {
                        self.selected.retain(|x| x != p)
                    } else {
                        self.selected.push(p.clone())
                    }
                }
                if response.drag_started() {
                    if !self.selected.contains(p) {
                        self.selected = vec![p.clone()];
                    }
                    drag(&self.selected);
                }
                if ui.small_button("Open").clicked() {
                    open(p);
                }
                if ui.small_button("Folder").clicked() {
                    if let Some(parent) = p.parent() {
                        open(parent)
                    }
                }
                if ui.small_button("Path").clicked() {
                    ui.ctx().copy_text(p.to_string_lossy().into_owned());
                }
                if ui
                    .small_button("×")
                    .on_hover_text("Remove reference")
                    .clicked()
                {
                    remove = Some(p.clone());
                }
            });
        }
        if let Some(p) = remove {
            for v in [&mut self.selected, &mut self.paths, &mut self.pins] {
                v.retain(|x| x != &p)
            }
            dirty = true;
        }
        if dirty {
            self.save(persist);
        }
        if !self.error.is_empty() {
            ui.label(&self.error);
        }
    }
}
#[test]
fn clear_preserves_source() {
    let mut shelf = Shelf::default();
    let file = std::env::current_exe().unwrap();
    shelf.add(file.clone());
    shelf.add(file.clone());
    assert_eq!(shelf.paths.len(), 1);
    shelf.clear();
    assert!(shelf.paths.is_empty() && file.exists());
}
