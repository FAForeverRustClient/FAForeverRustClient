# Vendored crates

## gpui-pre-windows 0.3.14

GPUI's Windows platform, from crates.io (Apache-2.0, `gpui-pre-windows/LICENSE-APACHE`), applied through `[patch.crates-io]` in `../Cargo.toml`.

It is vendored for one change: an interface zoom on top of the display's scale factor, so Settings, Appearance, "Interface scale" zooms the native client the way the web view's zoom does the standard client. The client sets it in `../src/interface_scale.rs`.

What differs from the published crate, each marked "FAForever native client" in the source:

- `src/interface_zoom.rs` (new): the zoom, `set_interface_zoom` and `apply_interface_zoom`.
- `src/gpui_windows.rs`: the module and its exports.
- `src/window.rs`: a new window's scale factor is multiplied by the zoom; the bounds the client saves stay in screen units.
- `src/events.rs`: the same on a DPI change; the window's minimum size stays in screen units; `WM_GPUI_INTERFACE_ZOOM_CHANGED` applies a new zoom to an open window.
- `src/clipboard.rs`: one comment's em dash replaced with a colon, for the repository's text check.

To upgrade GPUI, vendor the new `gpui-pre-windows` release the same way, carry these changes over, and update the version in `../Cargo.toml`.
