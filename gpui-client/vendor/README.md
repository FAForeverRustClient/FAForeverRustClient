# Vendored crates

## gpui-pre-windows 0.3.14

GPUI's Windows platform, from crates.io (Apache-2.0, `gpui-pre-windows/LICENSE-APACHE`), applied through `[patch.crates-io]` in `../Cargo.toml`.

It is vendored for two changes:

- An interface zoom on top of the display's scale factor, so Settings, Appearance, "Interface scale" zooms the native client the way the web view's zoom does the standard client. The client sets it in `../src/interface_scale.rs`.
- Frames on demand. Upstream, the vsync thread invalidates every window on every vsync, so an idle or minimized client still wakes 60 to 240 times a second. Here a window asks for frames through GPUI's frame waker, as the macOS platform does, and the vsync thread sleeps while no shown window wants one.

What differs from the published crate, each marked "FAForever native client" in the source:

- `src/interface_zoom.rs` (new): the zoom, `set_interface_zoom` and `apply_interface_zoom`.
- `src/frame_demand.rs` (new): whether a window wants frames, and the vsync thread's wait for one.
- `src/platform.rs`: the vsync thread invalidates only shown windows that want a frame (and every shown window once a second), and otherwise sleeps.
- `src/gpui_windows.rs`: the modules and the zoom's exports.
- `src/window.rs`: a new window's scale factor is multiplied by the zoom; the bounds the client saves stay in screen units. The window hands GPUI its frame waker and `schedule_frame`, and counts a draw as demand.
- `src/events.rs`: the same on a DPI change; the window's minimum size stays in screen units; `WM_GPUI_INTERFACE_ZOOM_CHANGED` applies a new zoom to an open window. Each frame that neither draws nor asks for another ends the window's demand; a touchpad gesture and its inertia keep it.
- `src/frame_demand.rs` and `src/events.rs` also measure the duration of frame callbacks that draw, for Settings > Diagnostics. The most recent 2048 draws retain the duration and a static screen key. Secondary windows are counted separately from the main tab.
- `src/direct_manipulation.rs`: whether a touchpad gesture or its inertia is running.
- `src/clipboard.rs`: one comment's em dash replaced with a colon, for the repository's text check.

To upgrade GPUI, vendor the new `gpui-pre-windows` release the same way, carry these changes over, and update the version in `../Cargo.toml`.
