# tube

The original YouTube site in its own lean Windows app, with tabs and windows.

Every tab shows youtube.com as it is: start page, recommendations, comments, YouTube's own
player with its shortcuts and timeline preview, your account and Premium. tube adds what a
browser full of YouTube tabs lacks: tabs you are not looking at stop using CPU and most of
their memory as soon as their video is paused.

| Setup | RAM | CPU |
|---|---|---|
| Firefox, one YouTube tab | ~1.7 GB (+~340 MB per extra tab) | 27 % |
| tube, 5 tabs, a video playing | 1.7 GB | 21 % |
| tube, 5 tabs, start page shown, 4 video tabs suspended | 0.8 GB | 0.6 % |

(Measured on one machine with a 1080p video, whole process tree. Details in
[docs/notes.md](docs/notes.md).)

## Install

1. Download `tube.exe` from the [latest release](https://github.com/Bartis-Dev/tube/releases/latest).
2. Put it wherever you like (for example `%LOCALAPPDATA%\Programs\tube\`) and start it.
3. Optional: Settings (gear icon, right end of the tab bar) > Windows > **Show in Start menu**,
   so Windows search finds tube, and **Start with Windows**.

Requirements: Windows 10 or 11 (x64) with the Microsoft Edge WebView2 runtime, which ships with
Windows 11 and current Windows 10. One portable exe, no installer, no admin rights.

The exe is not code-signed, so Windows SmartScreen may warn on the first start
("More info" > "Run anyway").

Sign in on youtube.com inside tube once; the login is kept.

## Features

- **Tabs that sleep:** a hidden tab keeps running only while its video plays. Once it is paused
  or ends, the tab is suspended. Restored tabs and tabs opened in the background are loaded
  only when you first open them.
- **Windows like a browser:** drag a tab out of the bar to get its own window, drop it on
  another window's bar to move it there. The video keeps playing, no reload.
- **Session restore:** all windows, tabs and video positions come back on the next start.
- **Defaults for every video:** volume, preferred quality (falls back to the best available)
  and theater mode.
- **Recently closed windows**, reopen with Ctrl+Shift+T.
- **Single instance:** starting tube again opens a new window in the running one.
- Links to other sites open in your default browser.

## Shortcuts

| Action | How |
|---|---|
| New tab | `+` or Ctrl+T |
| Open the YouTube link from the clipboard | right click `+` |
| Open a video or channel in a background tab | middle click or Ctrl+click |
| Close tab | `x`, middle click on the tab, or Ctrl+W (the last tab closes the window) |
| Switch tabs | click, Ctrl+Tab / Ctrl+Shift+Tab, Ctrl+1..8, Ctrl+9 = last |
| Reorder tabs | drag a tab sideways |
| Move a tab into its own window | drag it down (or up) out of the tab bar |
| Move a tab into another window | drop it on that window's tab bar |
| Reopen a closed window | Ctrl+Shift+T, or Settings > Recently closed windows |
| Close all windows, reopen them on the next start | Settings > Close all, or the taskbar's "Close all windows" |
| Back / forward / reload | buttons, Alt+Left / Alt+Right, F5 |
| Everything in the player | YouTube's own (space, K, J, L, F, M, arrows, ...) |

## Your data

Everything stays on your machine, in `%LOCALAPPDATA%\tube`:

- `session.json`: windows, tabs, positions, recently closed windows
- `settings.json`: volume, quality, theater mode
- `webview\`: the browser profile with your YouTube login

tube sends nothing anywhere except to YouTube and Google, as any browser would. To remove tube,
switch off the two Windows entries in its settings, then delete the exe and that folder.

## Build

Needs Rust (stable, MSVC toolchain) and the Visual Studio Build Tools with the Windows SDK.

```
cargo test
cargo build --release
```

The exe lands in `target\release\tube.exe` (statically linked CRT, icon from `assets/tube.ico`).

`build.ps1` does the same with the SDK paths set by hand, for a machine where the Windows SDK is
installed but not registered (cargo then fails with `libucrt.lib` not found). Adjust the
versions in it to yours. Build from PowerShell or cmd, not Git Bash: Git Bash's own `link`
command shadows the MSVC linker.

For a test instance next to the real one: `TUBE_DATA=<folder>` uses another data folder (and
its own single-instance lock); `TUBE_LOG=1` writes page messages, including the applied quality
and volume, to `debug.log` there.

How it works and known limits: [docs/notes.md](docs/notes.md).

## License

[MIT](LICENSE). Free for any use, including commercial.

tube is an independent project, not affiliated with or endorsed by YouTube or Google.
"YouTube" is a trademark of Google LLC.
