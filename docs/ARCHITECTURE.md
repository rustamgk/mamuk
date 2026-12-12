# Architecture and performance choices

Mamuk puts Gmail, Google Calendar, Google Tasks, Google Keep and Gemini in one Windows 11 window, with four tabs:

| Tab | Content |
| --- | --- |
| Home (Ctrl+1) | Calendar on top, Tasks below, with a draggable splitter between them |
| Mail (Ctrl+2) | Gmail |
| Keep (Ctrl+3) | Google Keep |
| Gemini (Ctrl+4) | Gemini |

## Options considered

| Option | Install size | Memory beyond the pages | Windows integration | Verdict |
| --- | --- | --- | --- | --- |
| **Tauri 2 on WebView2** (chosen) | about 3–5 MB installer | small: the Rust process plus one shared WebView2 browser process | tray, toasts, jump list and registry through Rust and the `windows` crate | best size and memory for a wrapper, with a maintained installer, single-instance, autostart and window-state plugins |
| wry + tao directly (no Tauri) | slightly smaller | same as Tauri | same, but tray, single instance, installer and updater all written by hand | not worth the work for a few hundred KB |
| Electron | 90–120 MB installer | a full private Chromium per app, usually 150–300 MB more | very good, built in | too heavy for what is a set of web pages |
| Native WinUI 3 with Google APIs | small | lowest | best | not feasible: there is no Keep API for personal accounts (it is Workspace-only, with domain-wide delegation), and Gmail's restricted scopes need a yearly Google security assessment before public distribution. It would also mean rebuilding Gmail's interface |
| Edge "Install as app" (PWA) | none | shared with Edge | `mailto:` through Gmail's protocol handler, notifications | no combined Calendar and Tasks tab and no single window with tabs. Still a useful baseline to compare against |

WebView2 ships with Windows 11 and Windows Update keeps it current (the "Evergreen" runtime), so the app does not bundle a browser and gets Chromium security fixes without a new release.

## How the window is built

```text
main window (Mica backdrop)
├── shell       local page: sidebar, splitter, settings      ui/
├── gmail       https://mail.google.com                     created at start
├── calendar    https://calendar.google.com                 created at start
├── tasks       https://tasks.google.com/tasks/             created when Home is first shown
├── keep        https://keep.google.com                     created when Keep is first shown
└── gemini      https://gemini.google.com/app               created when Gemini is first shown
```

- All webviews share one WebView2 environment and profile (`%LOCALAPPDATA%\io.github.rustamgk.mamuk\EBWebView`). That means one browser process, one GPU process and one network process, and one Google sign-in shared by all the apps.
- The positions come from `mamuk_core::layout::compute`, a pure function that is unit-tested. Rust applies them when the window is resized, so no JavaScript round-trip is involved.
- Switching tabs shows and hides webviews; nothing reloads. A hidden webview is set to `IsVisible = false`, so Chromium throttles its rendering and timers, and to `MemoryUsageTargetLevel = Low`, so WebView2 trims its memory. Its scripts keep running, so Gmail still raises notifications.
- Tasks, Keep and Gemini are created only when first opened. Gmail and Calendar start immediately because their notifications should work from the first minute.
- The shell page has no framework: about 10 KB of HTML, CSS and JavaScript.
- Release builds use LTO, `opt-level = "s"`, `panic = "abort"` and stripped symbols.
- The code that can be tested without Windows is in `core/`: link routing, command-line parsing, `.ics` reading, layout and badge drawing. It is tested on Linux in CI, which runs in seconds.

## Links

`mamuk_core::nav` decides where every link goes:

- A link to the same app stays in its webview.
- A link to one of the other three apps, for example "Open in Gmail" from Calendar, moves to that app's tab.
- Any other site opens in the default browser, including Google Docs, Drive and Meet. Gmail's `google.com/url?q=` redirect wrappers are unwrapped first.
- While a sign-in is in progress, every page is allowed, so Workspace SSO through Okta or Entra ID works. The policy returns to normal once the app's own host loads again.
- Popups from the same app open as WebView2 popup windows, for example print previews, pop-out compose and OAuth.

## Windows 11 integration

| Feature | How |
| --- | --- |
| Default email app (`mailto:`) | Mamuk registers ProgIDs and `Capabilities` under HKCU and appears in **Settings > Apps > Default apps**. Windows does not let apps set themselves as the default (since Windows 8), so *Settings > Default apps > Set as default…* opens that page at Mamuk's entry. A `mailto:` link opens Gmail's compose form. |
| Calendar links (`webcal:`, `webcals:`) | Opens Google Calendar's "add calendar from URL". |
| `.ics` files | One event opens a pre-filled "new event" form. A file with several events opens Calendar's import page. |
| Notifications | An injected script replaces the page's `Notification` API, and Gmail and Calendar alerts become Windows toasts. Clicking a toast opens Mamuk on that message or event by calling the page's own click handler. |
| Unread count | A red badge on the taskbar button (overlay icon), the count in the window title and the tray tooltip, and a badge on the Mail tab. |
| Jump list | Right-click the taskbar button for *Compose email*, *New calendar event*, *Mail*, *Calendar and Tasks*, *Keep notes* and *Gemini*. |
| Global shortcut | Default Alt+Shift+M, set in Settings or turned off. It shows Mamuk from any app, or hides it when it is already in front. `mamuk_core::hotkey` checks the combination: it needs Ctrl, Alt or Win, so it never blocks plain typing. The default avoids Ctrl+Alt, which is AltGr on many layouts. If another app already holds the combination, Windows refuses it and Settings says so. |
| Drag and drop | Tauri's file-drop handler is turned off for the Google webviews, so files dragged onto Gmail compose or Keep reach the page as in a browser. |
| Tray | Closing the window keeps Mamuk running in the notification area. The tray menu has Compose, New event and Quit. |
| Start with Windows | Optional. Starts minimised to the tray. |
| Single instance | A second launch, such as a `mailto:` link, a jump list entry or a double-clicked `.ics` file, hands its arguments to the running window. |
| Look | Mica backdrop, light and dark mode follow Windows, native title bar with Snap Layouts, and the window position is remembered. |
| Toast identity | The AppUserModelID is registered under HKCU, so toasts also work for a portable exe without a Start menu shortcut. |

## Security

- The Google pages (including Gemini) can call exactly three app commands: `web_notification`, `unread_changed` and `switch_tab`. These are listed in `src-tauri/capabilities/google.json`. Tauri refuses every other command from those origins.
- The local shell page has its own capability with the settings commands.
- All registry writes are per-user (HKCU) and need no administrator rights. The NSIS uninstaller removes them.

## Known limits

- **Google sign-in in an embedded browser.** WebView2 identifies itself as Microsoft Edge, and Google normally allows sign-in there. If Google ever refuses with "This browser or app may not be secure", the fallback is to sign in through the system browser with OAuth and hand the session over. This is not built.
- **Notifications** have to be enabled inside the apps too: Gmail settings, *Desktop notifications*, and Calendar settings, *Notifications*.
- **One Google account per app.** Google's account switcher works inside each app; separate side-by-side profiles would need one WebView2 environment per account.
- **Installers are unsigned** until a code-signing certificate is added in the release workflow, so SmartScreen warns on first run.
- **Possible next steps:** Tauri's updater plugin for in-app updates; a second global hotkey for Compose; Windows Search or Widgets integration; and "Do not disturb" handling, which Windows Focus already does for toasts.
