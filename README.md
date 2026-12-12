# Mamuk

Gmail, Google Calendar, Google Tasks, Google Keep, Gemini and Google Drive in one lightweight Windows 11 desktop app. It is written in Rust with [Tauri 2](https://v2.tauri.app) on the system WebView2 runtime.

- **Home**: Calendar and Tasks, stacked or side by side (button in the sidebar), with a draggable splitter between them; or Calendar alone (Settings → Show Tasks with Calendar)
- **Mail**: Gmail
- **Keep**: Google Keep notes
- **Gemini**: Google's AI assistant, signed in with the same account
- **Drive**: Google Drive, with Docs, Sheets and Slides opening in the same tab

Windows integration:

- Mamuk can be the default app for `mailto:` and `webcal:` links and for `.ics` files.
- Gmail and Calendar alerts appear as Windows notifications.
- The taskbar button shows an unread badge, has a jump list, and has Compose, New event and Gemini buttons under its thumbnail.
- Downloads end with a toast that opens the file or its folder.
- A crashed or hung page reloads by itself.
- Mamuk updates itself from GitHub releases after asking.
- Mamuk can start with Windows, minimised on the taskbar or hidden in the tray, and keep running in the tray when closed.
- Clicking a notification opens the message or event in the Mamuk window, not in a separate one.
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
core/                  platform-independent logic, unit-tested anywhere (links, args, .ics, layout, icons, dedupe)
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
- **Code signing** (removes "Unknown publisher") goes through SignPath Foundation; see the code signing policy below. The release signs `mamuk.exe` before packing it, then the installers, when the repository variables `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG` and `SIGNPATH_SIGNING_POLICY_SLUG` and the secret `SIGNPATH_API_TOKEN` are set. Without them, releases are built unsigned. The artifact configurations SignPath uses are in [.signpath/](.signpath).
- **Updates** need the repository secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, the key pair whose public half is in `src-tauri/tauri.conf.json`. With them, the release also carries the installer's `.sig` and a `latest.json`, which installed copies read. Without them, releases still build but cannot update installed copies. Keep a backup of the private key: if it is lost, installed copies can only be updated by installing by hand.

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

Windows release binaries (`mamuk.exe`, the setup `.exe` and the `.msi`) are built by GitHub Actions on GitHub-hosted runners from this repository's `main` branch, and every signing request is approved by hand.

Team roles:

- Committers and reviewers: [Rustam Galimyanov](https://github.com/rustamgk)
- Approvers: [Rustam Galimyanov](https://github.com/rustamgk)

Changes proposed by anyone else are reviewed by a team member before they are merged.

## Privacy

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

Mamuk shows the Google web apps you choose to sign in to; what you do there is between you and Google, under Google's privacy policy. The only other connection Mamuk makes is to check GitHub for a newer release, which you can turn off in **Settings → Updates**. Mamuk has no telemetry and no servers of its own.

## Disclaimer

Mamuk is not affiliated with Google. Gmail, Google Calendar, Google Tasks, Google Keep, Google Drive and Gemini are trademarks of Google LLC. Mamuk displays Google's own web apps and does not access your data through any other channel.
