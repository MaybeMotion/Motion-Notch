# MotionNotch 0.1.6

Windows x64 preview for Motion Suite. The native Rust app uses the Windows shell and media APIs. It works without any other Motion app installed.

## Install and use

Extract the ZIP to a permanent writable folder and run MotionNotch.exe. No administrator rights are needed. The package is unsigned. Windows 10 build 19041 and later is the proposed baseline. Only the current Windows test session has been exercised.

- Click the top centre to expand. Press Escape or click outside to close. Ctrl+Alt+N toggles the panel. Change the letter in Settings if it conflicts.
- Right-click the notch or the tray icon for the menu. Run MotionNotch.exe --settings when starting a fresh instance to open preferences directly. Use --page Layout, --page Modules, --page Appearance or --page General to open a specific page.
- Scroll over the collapsed notch or Media to change Soloist volume on the default output. Middle-click toggles compatible sessions. The five bars show recent peak levels on the whole default output, including audio from other apps. Play, skip, seek, shuffle and repeat depend on reported capabilities.
- Use the icon strip to switch panels directly. Drag the timeline and release to seek. Expanded height follows the content up to the maximum in Layout. Reorder and enable panels in Settings. Clock island opens Media when enabled. Click the grid beside the time for other widgets and full playback controls. Click the week for Calendar. Disable Clock island in Layout to restore the previous shape and first enabled panel.
- Drop files and folders onto the notch. Ctrl-click selects several entries. Drag from a name to copy to a compatible destination. Open uses the normal Windows file association. Only open files you trust. Pin to keep a reference. Clearing the shelf keeps pins and never removes originals. Limit 100 paths.
- Time includes a stopwatch, countdown, 25-minute focus and 5-minute break presets. Calendar shows a month at a time. Notes save locally. The audio mixer reads a snapshot on request. Windows Sound Settings handles device selection.
- System shows available counters on demand. Suite launches recognised MotionHub installations. Pinned executables and folders on the shelf also work as favourites.

## Storage and privacy

Settings, backup, notes and saved paths are unencrypted under %APPDATA%\Motion\MotionNotch. Backup and restore apply to preferences. Startup uses the current user's Run key. Shared theme TOML files load from %APPDATA%\Motion\themes at startup. No account, telemetry or server. Network status uses the Windows routing table, WLAN and connectivity information. Windows Shell can access a file when producing a preview.

Clipboard history is disabled by default. When enabled it keeps up to 20 text entries in process memory, at most 8 KiB of UTF-16 per entry. It conservatively skips recognised exclusion formats. Unmarked secrets can still appear. Disabling history or exiting clears the list. Microphone events use the endpoint mute flag only. Audio metering reads peak levels and does not capture samples.

Disable launch at sign-in before moving or uninstalling. Exit from the tray or context menu and remove the extracted folder. Keep a copy of notes.txt before deleting any local profile data.

## Build and verify

Use current stable x64 MSVC Rust, Visual Studio C++ build tools, Windows SDK and the sibling MotionShared checkout. Cargo.lock is checked into the project files. Run from the workspace root of MotionNotch.

    cargo fmt --check
    cargo clippy --locked --release --all-targets -- -D warnings
    cargo test --locked --release
    cargo test --locked --release -- --ignored
    cargo run --locked --release
    .\tools\package.ps1

The separate ignored test enumerates live audio sessions. The optional nvml feature enables NVIDIA driver statistics. Packaging uses default features. Exit any running copy before the desktop test. Use default settings, leave the pointer away from the top centre and avoid fullscreen playback.

    .\tools\smoke.ps1 -Exe "$PWD\dist\MotionNotch.exe"

See ARCHITECTURE.md for implementation details, verification and remaining work.


