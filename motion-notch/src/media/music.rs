use super::{unix_now, Timeline};
use fastframe_dirs::{App, Portable};
use fastframe_instance::Slot;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

// Use the same per-user channel and portable-folder identity as MotionMusic.
pub fn connect(title: &str) -> Option<Slot> {
    let base = App::new("spotifast", "me", "paolino", "spotifast")
        .installed()?
        .state
        .join("instance");
    let installed = Slot::at(&base, "spotifast");
    if snapshot(&installed, title).is_some() {
        return Some(installed);
    }
    let mut system = System::new().ok()?;
    let _ = system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    for process in system.processes().values() {
        let Some(exe) = process.exe() else { continue };
        if super::friendly_app_name(&process.name().to_string_lossy()) != "MotionMusic" {
            continue;
        }
        let Some(dir) = exe.parent() else { continue };
        let Some(scope) = Portable::Folder(dir.join("spotifast-data")).instance_scope() else {
            continue;
        };
        let slot = Slot::at(&base, "spotifast").scoped(&scope);
        if snapshot(&slot, title).is_some() {
            return Some(slot);
        }
    }
    None
}

pub fn snapshot(slot: &Slot, title: &str) -> Option<Timeline> {
    let reply = slot.send("nowplaying").ok()?;
    let mut fields = reply.strip_prefix("now ")?.split('\t');
    if !matches!(fields.next()?, "playing" | "paused") || fields.next()? != title {
        return None;
    }
    let position = fields.nth(2)?.parse::<u32>().ok()?;
    let duration = fields.next()?.parse::<u32>().ok()?;
    if duration == 0 {
        return None;
    }
    Some(Timeline {
        position: position.min(duration) as f64 / 1000.,
        duration: duration as f64 / 1000.,
        at: unix_now(),
    })
}

pub fn seek(slot: &Slot, title: &str, secs: f64) -> Option<bool> {
    let track = snapshot(slot, title)?;
    let ms = (secs.clamp(0., track.duration) * 1000.).round() as u32;
    Some(slot.send(&format!("seek-to {ms}")).is_ok_and(|s| s == "ok"))
}

#[test]
fn direct_seek_round_trip() {
    use fastframe_instance::Claim;
    let path =
        std::env::temp_dir().join(format!("notch-seek-{}-{}", std::process::id(), unix_now()));
    let slot = Slot::at(&path, "spotifast").scoped("test");
    let mut pos = 1000;
    let Claim::First(guard) = slot.claim("nowplaying", move |request| {
        if request == "nowplaying" {
            return Some(format!("now playing\tSong\tArtist\tAlbum\t{pos}\t180000"));
        }
        pos = request.strip_prefix("seek-to ")?.parse::<u32>().ok()?;
        Some("ok".into())
    }) else {
        panic!("test channel unavailable")
    };
    assert_eq!(seek(&slot, "Other", 10.), None);
    assert_eq!(snapshot(&slot, "Song").unwrap().position, 1.);
    for target in [123.456, 12.75, 0.] {
        assert_eq!(seek(&slot, "Song", target), Some(true));
        assert_eq!(snapshot(&slot, "Song").unwrap().position, target);
    }
    drop(guard);
    let _ = std::fs::remove_dir_all(path);
}
