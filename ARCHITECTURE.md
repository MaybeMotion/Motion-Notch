# Architecture and release notes

## Design

The workspace follows MotionBar's split between a root Cargo workspace and a binary crate. The runtime uses egui 0.37 with eframe Glow for native Rust rendering and motion-theme for MotionShared palette discovery. A fixed transparent tool window avoids resizing the graphics surface every frame. Slint, iced, WebView and a bespoke renderer would entail replacing the suite's existing egui display and event integration. The current graphics stack has a significant memory cost.

- main.rs owns the application state, tray commands, settings viewport and rendering. native.rs wraps window placement, display enumeration, visibility hooks, session locks, keyboard shortcut and Windows notifications. One named session mutex prevents duplicate instances.
- motion.rs integrates damped springs in short time steps. The current contour becomes a Win32 polygon region, so unpainted margins are outside the window for hit testing. The attached contour has concave upper shoulders. Windows regions have integer-pixel edges. All configured dimensions use logical units before DPI scaling.
- The audio, media, netstatus, stats, startup and thumbnail implementations adapt code from the sibling MotionBar project. Media and audio use dedicated COM workers. SMTC prioritises playing MotionMusic sessions on automatic selection. Player artwork is decoded in the background and one current texture is retained. Colour extraction bins samples into 64 RGB buckets.
- events.rs groups changes by kind, coalesces repeats and presents the highest priority unexpired notification. A timer can interrupt a volume change. Expiry is wall time, so stale notices do not replay. Windows keeps its native overlays. Brightness depends on power broadcasts. Generic device arrival is not a Bluetooth or USB classifier.
- Rendering is on demand. Foreground and window geometry hooks drive fullscreen checks. Native timers check lock keys, optional edge reveal and outside clicks when needed. The meter samples only during visible playback. Hardware sampling parks when unused. System status and SMTC have slow fallback refreshes.
- Widgets use persistent numeric IDs. Append new names and dispatch cases in widgets.rs and update the preferences bounds in settings.rs. Shelf persistence contains paths only. Winit accepts shell drops. Outgoing Shell data objects request copy only. Thumbnail jobs and results are bounded. File names and contents never go to an app service.
- suite.rs reads MotionHub's installed.json and validates recognised executable paths under the canonical app directory. MotionEQ's live block is owned by its settings writer and audio engine. MotionHabits owns its database. This app does not write to either or introduce a network listener. A macOS port still needs native adapters, platform-specific dependencies and window handling.

## Local distribution

The manifest and packaging script use MotionBar's schema and ZIP layout. MotionPublisher in this checkout targets MotionMusic specifically. Use the local package script for MotionNotch. It builds in target/package, emits an unsigned portable ZIP, standalone files, notices, checksums and a candidate catalogue entry under dist. The GitHub project name MaybeMotion/Motion-Notch and release URL are proposals only. The local MotionHub schema parser accepted the generated entry in a schema 1 catalogue. This does not test download, installation or signature verification. Publication requires an approved repository, reviewed notices, release assets, signed ZIP and signed catalogue update. None of those remote actions were performed.

## Settings and window frame in 0.1.1

The editor uses MotionShared fonts, palettes, switches, cards and rows. Navigation and sliders follow MotionBar, and the theme previews adapt MotionHub cards to the notch. The editor is a separate native viewport in the same process. Settings are applied live. The root window disables the winit undecorated shadow, filters frame styles and uses no compositor border. Attached outlines skip the upper edge. The smoke test compares the client and window origins in each state.

## Verification of 0.1.0 on 18 December 2026

- Formatting and strict release Clippy passed. Seventeen release tests passed, including default-width layout checks for all ten widgets and settings. The separate read-only Core Audio test also passed.
- All five extracted files matched their source hashes. The ZIP length and SHA-256 matched the candidate entry. A second instance exited successfully while the first remained running.
- The extracted build at 96 DPI had a 32 px high Windows region, expanded to 280 px after a posted hotkey message and returned to 32 px. Widths including the curved shoulders measured 200 and 540 px. Two early development runs began during expansion and failed the initial-state assumption. The final extracted run passed. Posting a message does not establish global shortcut availability.
- One five-second idle sample measured 125.89 MiB working set, 114.53 MiB private memory and 0.078125 CPU seconds, about 1.56% of one logical core. This exceeds the 50 MB goal. No GPU, frame pacing, prolonged idle, leak or cold-start benchmarks were established. Tests at multiple simulated refresh intervals validate the spring maths only.
- The test environment exposed no explorer.exe process and tray-icon reported an error removing its icon at shutdown. Verify the system tray on a normal Explorer desktop. Real cross-application drag and drop, hardware events, mixed-DPI hot plugging, assistive technology, fullscreen games, virtual desktops and media source compatibility still require interactive testing.

## Scope still open

Only one notch is shown, pinned to a display or following the active display. Simultaneous displays, per-screen profiles and explicit virtual desktop handling are outstanding. Glass Island uses translucency without compositor blur. Mesh gradients, ambient shadows, detailed animation controls, translation, theme file exchange from the UI, configurable frame cap, hardware backend selection and further accessibility polish remain open.

Other outstanding areas include weather, synced lyrics, scrolling titles, in-panel audio endpoint switching, file transfer progress, classified device alerts, an OS notification feed and advanced widget layouts. Suite support currently covers shared themes, Windows media control and installed app launching. Direct track actions, EQ preset writes, MotionMonitor data exchange, MotionLaunch search and MotionHabits progress or edits are not implemented.

