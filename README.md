# tube

The original YouTube site in a lean desktop window with tabs. Every tab is a WebView2 (the
engine behind Edge) showing youtube.com as it is: start page, suggestions, comments, YouTube's
own player with its shortcuts and timeline preview, your login and Premium.

What makes it lighter than a browser full of YouTube tabs: a tab you are not looking at keeps
running only while its video plays; once the video is paused (or ends) the tab is suspended.
Tabs restored from the last session or opened with a middle click are only loaded when you
first open them.

## Use

Run `target\release\tube.exe` (single 1.2 MB exe, needs the WebView2 runtime that ships with
Windows 11). Sign in on youtube.com inside tube once; the login is kept.

| Action | How |
|---|---|
| New YouTube tab | click `+` (right of the last tab) or Ctrl+T |
| Open the YouTube link from the clipboard | right click `+` |
| Open a video or channel in a background tab | middle click or Ctrl+click |
| Close tab | `x`, middle click on the tab, or Ctrl+W (last tab closes the window) |
| Switch tabs | click, Ctrl+Tab / Ctrl+Shift+Tab, Ctrl+1..8, Ctrl+9 = last |
| Reorder tabs | drag a tab sideways |
| Move a tab into its own window | drag it down (or up) out of the tab bar |
| Move a tab into another window | drop it on that window's tab bar |
| Reopen a closed window | Ctrl+Shift+T, or Settings (gear) > Recently closed windows |
| Close all windows, reopen them on the next start | Settings > Close all, or the taskbar's "Close all windows" |
| Default volume, quality, theater mode | Settings (gear, right end of the tab bar) |
| Find tube in Windows search, start it at sign-in | Settings > Windows > Show in Start menu / Start with Windows |
| Back / forward / reload | buttons, Alt+Left / Alt+Right, F5 |

Starting tube.exe while it runs opens a new window in the running tube.
| Everything in the player | YouTube's own (space, K, J, L, F, M, arrows, hover preview, ...) |

Links to other sites open in the default browser.

## Build

```
powershell -File build.ps1
```

`build.ps1` runs the tests and the release build with the SDK paths set by hand (the Windows SDK
on this machine is not registered, so plain `cargo build` fails with `link.exe`/`libucrt.lib`
errors). Run it from PowerShell, not Git Bash: Git Bash's own `link` shadows the MSVC linker.
The app icon is `assets/tube.ico`, embedded by `build.rs`.

The Start menu and autostart switches write `tube.lnk` into the user's Start menu folder
(`Programs` and `Programs\Startup`), pointing at the tube.exe that is running.

Data lives in `%LOCALAPPDATA%\tube`: `session.json` (windows, tabs, positions, closed
windows), `settings.json` and `webview\` (the WebView2 profile with the YouTube login).

For a test instance next to the real one: `TUBE_DATA=<folder>` uses another data folder (and
its own single-instance lock); `TUBE_LOG=1` writes page messages, including the applied
quality and volume, to `debug.log` there.

More in [docs/notes.md](docs/notes.md).
