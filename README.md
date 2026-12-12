# Mamuk

Gmail, Google Calendar, Google Tasks, Google Keep and Gemini in one lightweight Windows 11 desktop app. It is written in Rust with [Tauri 2](https://v2.tauri.app) on the system WebView2 runtime.

- **Home**: Calendar on top and Tasks below, with a draggable splitter between them
- **Mail**: Gmail
- **Keep**: Google Keep notes
- **Gemini**: Google's AI assistant, signed in with the same account

Windows integration:

- Mamuk can be the default app for `mailto:` and `webcal:` links and for `.ics` files.
- Gmail and Calendar alerts appear as Windows notifications.
- The taskbar button shows an unread badge and has a jump list.
- Mamuk can run in the tray and start with Windows.
- A global shortcut (default **Alt+Shift+M**, changeable in Settings) brings Mamuk forward from any app and hides it again.
- The window uses the Mica backdrop.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the design, the performance choices and the known limits.

## Install

Download the latest `Mamuk_x.y.z_x64-setup.exe` (per-user, no admin rights) or `.msi` from [Releases](https://github.com/rustamgk/mamuk/releases). After the first start:

1. Sign in to Google once. All the apps share the session.
2. To get notifications, turn on *Desktop notifications* in Gmail settings and in Calendar settings.
3. To open email links in Mamuk, go to **Settings** (bottom of the sidebar), choose **Set as default…**, and pick Mamuk for `MAILTO`, `WEBCAL` and `.ics`.

## Develop

On Windows, you need:

- [Rust](https://rustup.rs) with the MSVC toolchain
- Visual Studio Build Tools with the "Desktop development with C++" workload
- Node.js 20 or later

The WebView2 runtime is already part of Windows 11.

```powershell
npm install
npm run dev        # run with hot reload of the shell UI
npm run build      # installers in target\release\bundle\{nsis,msi}
cargo test --workspace
```

The layout:

```text
core/                  platform-independent logic, unit-tested anywhere (links, args, .ics, layout, badge)
src-tauri/src/         the app: window and webviews, commands, tray, Windows integration
src-tauri/inject/      script injected into the Google pages (notifications, unread count, shortcuts)
src-tauri/capabilities what each webview may call
ui/                    the local shell page (sidebar, splitter, settings)
```

On Linux or WSL you can run `cargo test -p mamuk-core`. A cross-platform `cargo check --target x86_64-pc-windows-msvc` also works if an `llvm-rc` is on `PATH`.

## CI/CD

- **Feature branches and pull requests** run `.github/workflows/ci.yml`:
  - on Linux: formatting, core tests and a JavaScript syntax check
  - on Windows: clippy with warnings treated as errors, all tests and a debug build
- **`main`** runs `.github/workflows/release.yml`. It runs the same CI, builds the NSIS and MSI installers, uploads them as a workflow artifact, and publishes a GitHub release `v<major>.<minor>.<run number>` marked as latest. To change the major or minor version, edit `version` in the root `Cargo.toml`.

## Disclaimer

Mamuk is not affiliated with Google. Gmail, Google Calendar, Google Tasks, Google Keep and Gemini are trademarks of Google LLC. Mamuk displays Google's own web apps and does not access your data through any other channel.
