use eframe::egui::*;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc,
};
use windows::{
    core::{HSTRING, PCWSTR},
    Win32::{Foundation::SIZE, Graphics::Gdi::*, System::Com::*, UI::Shell::*},
};
type Item = (PathBuf, Option<ColorImage>);
pub struct Thumbnails {
    jobs: mpsc::SyncSender<PathBuf>,
    results: mpsc::Receiver<Item>,
    entries: HashMap<PathBuf, Option<TextureHandle>>,
}
impl Thumbnails {
    pub fn new(ctx: Context) -> Self {
        let (jobs, work) = mpsc::sync_channel::<PathBuf>(100);
        let (send, results) = mpsc::sync_channel(100);
        std::thread::spawn(move || unsafe {
            if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                return;
            }
            for p in work {
                let image = load_icon(&p.to_string_lossy(), 48);
                if send.send((p, image)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
            CoUninitialize();
        });
        Self {
            jobs,
            results,
            entries: HashMap::new(),
        }
    }
    pub fn update(&mut self, ctx: &Context, paths: &[PathBuf]) {
        self.entries.retain(|p, _| paths.contains(p));
        while let Ok((p, img)) = self.results.try_recv() {
            if let Some(slot) = self.entries.get_mut(&p) {
                *slot = img.map(|im| ctx.load_texture("File preview", im, TextureOptions::LINEAR));
            }
        }
    }
    pub fn show(&mut self, ui: &mut Ui, p: &Path) {
        if let Some(Some(tex)) = self.entries.get(p) {
            ui.add(Image::new((tex.id(), Vec2::splat(20.))).corner_radius(4));
        } else if !self.entries.contains_key(p) && self.jobs.try_send(p.to_owned()).is_ok() {
            self.entries.insert(p.to_owned(), None);
        }
    }
}
unsafe fn load_icon(parsing: &str, px: u32) -> Option<ColorImage> {
    let factory: IShellItemImageFactory =
        SHCreateItemFromParsingName(PCWSTR(HSTRING::from(parsing).as_ptr()), None).ok()?;
    let size = SIZE {
        cx: px as i32,
        cy: px as i32,
    };
    let hbm = factory.GetImage(size, SIIGBF_RESIZETOFIT).ok()?;

    let mut bm = BITMAP::default();
    GetObjectW(
        HGDIOBJ(hbm.0),
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bm as *mut _ as *mut _),
    );
    let (w, h) = (
        bm.bmWidth.max(0) as usize,
        bm.bmHeight.unsigned_abs() as usize,
    );
    if w == 0 || h == 0 || w > 256 || h > 256 {
        let _ = DeleteObject(HGDIOBJ(hbm.0));
        return None;
    }
    let mut pixels = vec![0u8; w * h * 4];
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // top-down rows
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let dc = GetDC(None);
    let rows = GetDIBits(
        dc,
        hbm,
        0,
        h as u32,
        Some(pixels.as_mut_ptr() as *mut _),
        &mut info,
        DIB_RGB_COLORS,
    );
    ReleaseDC(None, dc);
    let _ = DeleteObject(HGDIOBJ(hbm.0));
    if rows == 0 || w == 0 {
        return None;
    }
    // BGRA → RGBA. The Shell hands back straight (not premultiplied) alpha: read as
    // premultiplied, every soft edge came out too bright, a pale fringe round the
    // icon. Old icons with no alpha at all come back fully transparent, so those
    // are made opaque.
    let has_alpha = pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        if !has_alpha {
            p[3] = 255;
        }
    }
    Some(ColorImage::from_rgba_unmultiplied([w, h], &pixels))
}
