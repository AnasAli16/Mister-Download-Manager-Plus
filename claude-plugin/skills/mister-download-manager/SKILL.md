---
name: mister-download-manager
description: Download files, many links at once, or videos and their sound (YouTube, TikTok, Instagram, Facebook, X) with Mister Download Manager on this computer; check, pause, resume, remove or re-download downloads, run queues, scan downloads for viruses, open finished files, change speed limits. Use for تحميل / نزّل / حمّل ملف أو فيديو, and whenever the user mentions MDM or their downloads.
---

# Mister Download Manager (MDM)

MDM is the download manager on the user's computer. Its tools (server `misterdownloadmanager`)
reach the running app; when it isn't running they start it hidden in the notification area
(tray). Downloads happen in MDM, on the user's computer, into MDM's folders.

## Which tool

| The user wants | Tool |
|---|---|
| One file from a link | `add_download` (`later: true` only queues it) |
| Many links (a pasted list, every file of a page) | `add_downloads` with all of them in one call |
| A video or its sound from a page | `download_video` with `quality`: `best`, `compatible` (H.264/AAC MP4 that every editor and phone plays), `audio`, `mp3`, or a height like `1080` |
| Several videos (two links or more) | `download_videos` with all of them in one call and one `quality`: looked up side by side, much faster than one by one |
| To choose a video's quality first | `look_up_video`, show the choices, then `download_video` with its `token` and `choice` |
| What is downloading, how far, what failed | `list_downloads` (filter by `status`, `search`, `category`, `queue`, `id`) |
| Pause / resume / remove | `pause_downloads`, `resume_downloads`, `remove_downloads` (`delete_files: true` deletes the files too) |
| Download a damaged or deleted file again | `redownload_downloads` |
| Tidy the list | `clear_completed` (files kept) |
| Run or stop a queue | `start_queue`, `stop_queue` (main queue by default) |
| Check files for viruses | `scan_for_viruses` (Microsoft Defender, Windows) |
| Open a finished file, its folder, or copy it | `open_download` with `what`: `file`, `folder`, `copy` |
| Speed limits, connections, scanning each download, startup | `get_settings`, then `change_settings` |
| Something only the app's window does | `show_window` (`options`, `scheduler`, `batch`, `batch_from_clipboard`, `video_helpers`, ...) |

## How to work

- Ids come from `list_downloads`; never guess one. Look the download up by `search` first.
- A pending video look-up answers `{"state": "pending", "token"}`: call `download_video` again
  with that token, don't start over.
- After adding, say what was added and where it goes; check progress with `list_downloads` only
  when the user asks or is waiting for it. Sizes are bytes, speeds bytes per second: say them in
  MB, GB and MB/s. Speed limits in settings are KB per second.
- Ask before anything that loses data: `remove_downloads` with `delete_files`,
  `redownload_downloads` (replaces the file), `clear_completed`. Pausing, resuming, scanning and
  reading are fine without asking.
- When `scan_for_viruses` reports threats, MDM shows the user a "Virus found" window offering to
  delete the file. Tell the user what Defender found; delete only if they ask.
- A playlist or channel page can't be downloaded from here: give one video's address, or
  `show_window` `main` so the user picks videos in MDM.
- Reply in the user's language (Arabic when they write Arabic).

## When something fails

- **"automation API is off"**: listing and acting on downloads, scanning and settings need MDM's
  automation API, on once and for good. In Claude Code, offer to run it for the user
  (`misterdownloadmanager-cli api on`; on Windows the program is in
  `%LOCALAPPDATA%\Programs\Mister Download Manager\` for a per-user install, or
  `C:\Program Files\Mister Download Manager\`). Elsewhere, ask the user to run it in a terminal.
  Adding files and videos works without it.
- **yt-dlp isn't installed**: `show_window` `video_helpers` and ask the user to click Install.
- **didn't answer in time**: a window in MDM is waiting for the user (a question, Add torrent);
  ask them to answer it, then try again.
- **only the tool `setup_help`**: MDM isn't installed or wasn't found; call it and pass on what
  it says.
- **no MDM tools at all in Claude Code** (`misterdownloadmanager` failed in `/mcp`): the plugin
  starts `misterdownloadmanager-mcp` from the `PATH`. If MDM is installed, its folder isn't on the
  `PATH` (a portable copy, or a setup older than this): offer to add it (the plugin's README has
  the command), then the user restarts Claude.
