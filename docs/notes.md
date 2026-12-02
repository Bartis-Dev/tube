# tube notes

## Why this design (2026-11-27)

Goal: keep many YouTube videos open in tabs, with login, Premium and watch history, using far
less RAM than Firefox.

Measured on the same 1080p video (whole process tree, working set):

| Variant | RAM | CPU (one core) | History | Premium |
|---|---|---|---|---|
| mpv + yt-dlp (first tube, discarded) | 350 MB | 8.5 % | only via a Firefox detour | n/a |
| WebView2, `youtube.com/embed` only | 683 MB | 26.6 % | **no** | yes |
| WebView2, watch page with sidebar etc. hidden | 881 MB | 14.7 % | yes | yes |
| WebView2, full watch page | 943 MB | 17.2 % | yes | yes |
| Firefox, full page, first tab | 1683 MB (+~340 MB per extra tab) | 27 % | yes | yes |

Hiding the page around the player saves only ~60 MB, so tube shows the full original site.
The savings come from tab handling:

| tube, 5 tabs | RAM | CPU |
|---|---|---|
| a video playing | 1710 MB | 20.9 % |
| start page active, 4 video tabs suspended, 30 s later | 809 MB | 0.6 % |

- The mpv/yt-dlp version was dropped: no login, history only through a Firefox addon, and a
  cat-and-mouse game with YouTube's stream protection.
- Google sign-in works inside WebView2 (tested 2026-11-26), even though Google blocks many
  embedded browsers.
- Embedded players (`/embed/`) do not land in the watch history, the normal watch page does.

## How it works

- One or more tao windows. Top of each: the tab bar, a small local HTML page (`src/bar.html`)
  in its own WebView. Below: one WebView per open tab (`build_as_child`), all sharing one
  WebView2 profile in `%LOCALAPPDATA%\tube\webview`. Tab ids are global, so a tab dragged out
  of the bar moves to a new window with `reparent` and keeps playing, no reload.
- `src/page.js` is injected into every YouTube page: it forwards Ctrl+T/W/Tab/1-9 to the app
  and reports SPA navigations (YouTube changes URLs without page loads).
- Leaving a tab only hides it. While any `<video>` in it plays, it stays awake (polled every
  5 s); once nothing plays it is suspended with `ICoreWebView2_3::TrySuspend`. Showing it
  again resumes it.
- Restored and middle-clicked tabs are not created until first activated (0 MB until then);
  they load at the saved position (`&t=Ns`).
- Every 5 s the shown and awake tabs report URL and position, and `session.json` (all windows)
  is written.
- Right click on `+` reads the clipboard in Rust (Win32), so the bar page needs no clipboard
  permission.
- Dropping a tab on another window's bar: the app finds the window under the drop point and
  asks that bar's page for the insert index (`insertIndex(x)`), then reparents the WebView.
- Single instance (`src/instance.rs`): a named mutex marks the running tube; a second start
  sets a named event and exits, the running one opens a new window.
- Closing windows: each closed window goes to the "recently closed" list (max 10). When the
  last window closes, windows closed less than 2 s apart before it count as the taskbar's
  "Close all windows" and are reopened together on the next start (`model::burst_len`).
- Settings (`settings.json`): volume, quality and theater mode reach the pages as
  `window.__tube`. `page.js` sets YouTube's `wide` cookie (theater) at page start and, for each
  new video id, calls `movie_player.setPlaybackQualityRange` with the best available quality
  up to the setting, and `setVolume`. The settings page is a tab with the pseudo URL
  `tube:settings` rendered from `src/settings.html`.
- The window title is always "tube", not the active tab.
- Fullscreen: WebView2's `ContainsFullScreenElementChanged` switches the window to borderless
  fullscreen and hides the tab bar.
- Only youtube.com, youtu.be and Google sign-in hosts stay inside tube
  (`model::allowed`); everything else goes to the default browser.

## Gotchas

- Suspended tabs free their RAM only after some seconds: Windows trims the renderer's working
  set with a delay. Committed (private) memory stays reserved, so with very many tabs the page
  file grows. If that becomes a problem: fully unload the least recently used tabs.
- All YouTube tabs share a few renderer processes, so per-process numbers mislead; measure
  the whole tree (`tube.exe` plus its `msedgewebview2.exe` children).
- `PrintWindow` with flag 2 (`PW_RENDERFULLCONTENT`) captures WebView2 content; without it the
  capture is black.
- YouTube pages contain several `<video>` elements (hover preview). `querySelector('video')`
  can hit a paused preview: the first build suspended tabs whose main video was still playing.
- Task Manager shows tube.exe at a few MB: the pages run in `msedgewebview2.exe` children.
- Git Bash heredocs swallow backslashes: write files containing `\` with an editor or the
  Write tool.

## Open

- Session restore keeps the YouTube miniplayer state from the last run (YouTube's own
  behaviour, not tube's).
- `setPlaybackQualityRange` is an undocumented player method; if YouTube removes it, the
  quality setting silently stops working (check with `TUBE_LOG=1`).
- PowerShell 5.1 `Set-Content -Encoding utf8` writes a BOM; serde_json rejects it, and tube then
  treats the session as broken (it keeps a `.broken.json` copy).
