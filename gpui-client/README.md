# Native GPUI frontend

A second, native frontend for the FAForever Rust Client, built with [GPUI](https://gpui.rs) on the shared `faf-app` core. It covers every tab of the current client and runs against the live FAF services. On Windows it is the client the installer carries; on Linux it is a separate download.

This folder is a Cargo workspace of its own, with its own `Cargo.lock` and `target/`. It is not part of the root workspace. CI builds and tests it on Windows and Linux in its own job (`gpui` in `.github/workflows/ci.yml`).

## Running it

```powershell
cd gpui-client
$env:FAF_FAKE_AUTH = "1"; cargo run -j 1
```

With `FAF_FAKE_AUTH=1` it runs offline with a local test account. Without it, it signs in for real and connects to the live FAF services. `FAF_LANG=de` (or any other catalogue language) starts it in that language.

Checks, as for the rest of the repository: `cargo fmt --all -- --check`, `cargo clippy --all-targets -j 1 -- -D warnings` and `cargo test -j 1`.

## Custom colors

Select **FAF Dark** in **Settings > Appearance**, then choose **Import CSS** and open [slate.css](examples/slate.css). Switch to another theme to see its original colors. **Reset colors** removes the saved palette and leaves your source file alone.

Use one `:root` block with six-digit hex values for existing `--color-*` names from [tokens.css](../ui/src/design-system/tokens.css). Each name may appear once. Keep the UTF-8 file under 32 KiB. Only colors are supported. JavaFX stylesheets, layout rules, fonts and remote resources are unsupported.

Import saves one palette for the selected base theme. The client stores only the validated colors and base theme in `custom-theme.json` beside `settings.json`. To apply edits, import the file again. If a replacement fails validation, the previous palette stays active.

## Development tools

Debug builds only (`src/dev/`); a release build contains none of it.

- F9 opens the inspector over the client: the last 500 commands and events with their JSON, what each event changed, and the current state by slice.
- "Record" keeps a session from there on: the state, then every command and update. Names, ids, messages and addresses are replaced before it can be saved, but read the file through before sharing it.
- "Open recording" plays one back at up to 1000 times the speed or step by step. What you click meanwhile is listed, not carried out. The format is the web client's, so a recording made in either plays in both.
- `.env.local` in the repository's root sets variables such as `FAF_FAKE_AUTH=1` for every start; one already set in the terminal wins. Git ignores the file.
- A debug build runs beside an installed client instead of handing over to it.

## Releases

- Windows: the regular installer (`-setup.exe` and `.msi`) carries this client alone. `publish-windows` in `.github/workflows/release.yml` builds it with `scripts/bundle-native-client.mjs`, which has Tauri's bundler pack this executable instead of the classic client's. It is installed as `faforever-rust-client.exe`, the classic client's name, so an update from 1.2.1 or older replaces that client in place and keeps shortcuts, taskbar pins, `faf://` links and replay associations. The second executable of 1.2.0 and 1.2.1 is removed (`src-tauri/windows/native-installer.nsh`). The installer script is Tauri's with two changes (`src-tauri/windows/native-installer-template.nsi`): after an upgrade of `@tauri-apps/cli`, renew it as its first lines say.
- Linux: `FAForever.Client.Beta_<version>_amd64-native.tar.gz`, built by `publish-native`, an archive to unpack anywhere. It announces a newer release with a link to its page.

The installer CI job upgrades a disposable Windows runner from the published 1.2.1, uninstalls and installs afresh, and checks the executable, bundled helpers, launch registrations and shortcuts. Publishing waits for the Linux native archive and the Android package to finish, but either may fail independently of the desktop installers.

The helpers (`natives/`) sit beside the executable either way, and settings are shared with the web client.

To build the installer on Windows, from the repository's root:

```powershell
cargo build --release --locked --manifest-path gpui-client/Cargo.toml
pnpm run prepare:native
node scripts/bundle-native-client.mjs --bundles nsis
```

## Structure

- `src/core.rs` starts `faf-app` the way `src-tauri/src/startup.rs` does and turns its events into `StateChanged` notifications that name the changed slices (`Slice` has one variant per `AppEvent` variant).
- `src/theme.rs` reads the design tokens from `ui/src/design-system/tokens.css`: typed fields for the core palette (`tokens.bg`, `tokens.text`), `tokens.color("faction-uef")` for any other `--color-*`, and `tokens.space(2)` and `tokens.radius("md")` for lengths.
- `src/i18n.rs` reads the strings from `ui/src/i18n/catalog/*.ts`. Views call `t("key")` and `t_args("key", &[("name", value)])` in the current language.
- `src/shell.rs` draws the navigation rail and the workspace from `AppState::nav`, and the sign-in view when signed out. `src/status_bar.rs` is the bottom row with background activities and the connection menus.
- `src/views/<tab>.rs` holds one view per tab, mirroring `ui/src/features/<tab>/`, with its parts in `src/views/<tab>/`. `src/views/mod.rs` builds each tab's view.
- Desktop integration lives next to them: tray, window state, single instance, updates, notifications, the log file and the panic hook.

The 3D map view (`src/map3d/`, its dialog in `src/views/map_3d.rs`) draws with OpenGL on a thread of its own and hands GPUI finished pictures. Its shaders are the web client's: `build/shaders.rs` takes them from `ui/src/shared/map3d/shaders/`, so a change there reaches both. The passes are ported by hand from the TypeScript beside them.

The Units tab is a native version of the community unit database (FAForever/etfreeman-db) instead of an embedded page: a WebView2 added about 260 MiB of memory while shown. `faf_app::infra::unit_database` reads the units from the installed game, `faf_domain::protocol::unit_database` holds the calculations, and `src/views/units/` draws them.

## Rules

1. **The core does not change for the frontend.** Views read state with `core.read(cx).read(|state| ...)` and change it only with `core.read(cx).dispatch(command)`, as the web view does through IPC. Anything the core lacks goes to `faf-app` or `faf-domain` as its own pull request.
2. **Port behaviour, not markup.** The web feature and its tests describe the behaviour to keep; its CSS describes the sizes and spacing to match.
3. **Domain rules stay in Rust.** Call the originals in `faf-domain` rather than porting the TypeScript copies in `ui/src/shared/rules/` and `ui/src/store/reducers/`.
4. **Tokens only.** Colours and lengths come from `theme::tokens(cx)`, never literals, and no text is smaller than 11 px.
5. **Strings come from the catalogues.** Use the web client's keys; a string it does not have gets a new key in all six catalogue files.
6. **Subscribe narrowly.** A view refreshes only when `event.touches(Slice::X)` for the slices it shows.
7. **Long lists are virtual,** with `list` or `uniform_list`, and changed rows are spliced rather than reset.

`gpui-kit` is pinned (`=0.11.0`): it bundles a snapshot of Zed's GPUI with its platform backends, GPUI Base and GPUI Component. Upgrade it on purpose, in a commit of its own.
