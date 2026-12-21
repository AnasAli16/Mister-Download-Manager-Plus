# AI assistants (MCP)

[← Back to docs index](README.md)

MDM comes with an [MCP](https://modelcontextprotocol.io) server, `misterdownloadmanager-mcp`, so an AI assistant that supports MCP (Claude Desktop, Claude Code, Cursor, VS Code and others) can work with the downloads in your running MDM. You ask in your own words:

- "What is MDM downloading right now, and how long is left?"
- "Download https://example.com/big.iso to D:\ISOs tonight, don't start it yet."
- "Pause everything that's downloading."
- "Remove the finished downloads from the list but keep the files."
- "Download this YouTube video in 1080p", "Save only the sound of this TikTok as MP3."

The assistant starts the server itself; you only tell the assistant where it is, once. The server passes each request to the app through its [automation API](command-line.md#the-automation-api), on this computer only.

MDM doesn't need its window for any of it: it can stay hidden in the notification area (the system tray). When MDM isn't running, the server starts it there by itself, its window hidden, with its downloads, queues and Scheduler running; you see only its icon. To have the server never start MDM, give it `MDM_MCP_START=off` in the assistant's settings (in Claude Desktop's config, `"env": { "MDM_MCP_START": "off" }` beside `"command"`).

## What the assistant can do

| Tool | What it does |
|---|---|
| `list_downloads` | Lists your downloads, newest first: file, address, folder, status, size, how much is done, speed. It can list only one id, only one status (Queued, Downloading, Stopped, Complete, Error), only names and addresses that contain some text, or only one category or queue; reports available disk space too. |
| `add_download` | Adds an http, https, ftp or ftps address and starts it, or only queues it (into the main queue by default, or a designated queue). It can say which folder, file name and category to use, the checksum the finished file must have, in the same form as the command line's `--checksum` (hex MD5, SHA-1, SHA-256, SHA-512 or CRC32, optionally named, e.g. `sha256:…`), and a custom Referer, User-Agent, or Cookie header. A magnet link opens **Add torrent** in MDM, for you to choose the files. |
| `pause_downloads` | Pauses running downloads. |
| `resume_downloads` | Starts or resumes stopped, queued or failed downloads. |
| `look_up_video` | Looks a web page's video up (YouTube, Facebook, Instagram, TikTok, X and the other sites yt-dlp knows) and lists its qualities: height, frame rate, codec, size, sound only, and which one is the most compatible (H.264 with AAC in an MP4). |
| `download_video` | Downloads a page's video, or only its sound, as the browser's **Download video** button does, without opening a window: the best quality, the most compatible one, the sound (or MP3), the most pixels up to a height (`720`), or a choice from `look_up_video`. It goes to the Video folder (Music for sound only), and starts or waits in the queue as **Options → Downloads** says. A playlist or a channel is chosen from in MDM's window. Needs MDM with its window (shown or in the tray), not a [server](server.md) started `--headless`. |
| `download_videos` | Downloads several pages' videos (up to 50) at once, one quality for all: the pages are looked up side by side, as many at a time as **Options → Sites Logins → Videos looked up at once** says, and it says which were added and which weren't and why. |
| `remove_downloads` | Removes downloads from the list and keeps their files, or deletes the files too when asked. A running download must be paused first. |
| `start_queue` | Starts a download queue (the main queue by default, or by name). |
| `stop_queue` | Stops a download queue (the main queue by default, or by name). |
| `add_downloads` | Adds many addresses at once (a list you pasted), with one folder, category and queue for all, started or only queued; says which weren't added and why. |
| `scan_for_viruses` | Microsoft Defender (Windows) scans finished downloads and says what it found; `list_downloads` shows each download's scan too. When it finds a threat, MDM asks you in its **Virus found** window whether to delete the file. |
| `open_download` | Opens a finished file in its program, shows it in its folder, or puts the file on the clipboard. |
| `redownload_downloads` | Downloads files again from the start. |
| `clear_completed` | Takes every finished download off the list, keeping the files. |
| `get_settings` / `change_settings` | Read and change the Speed Limiter, the limit for all downloads, the number of connections, scanning each download for viruses, the **Download complete** window and starting with the computer; `get_settings` also says each category's folder. |
| `show_window` | Brings up one of MDM's windows for you: Options, the Scheduler, Batch download, the links on the clipboard, Add URL, the speed limits, the video helpers or Find. |

Other options stay yours to change in MDM's window. The assistant can't see your browser, or turn the automation API on by itself.

## Set it up

### 1. Turn on the automation API

Listing and acting on downloads needs MDM's automation API, which is off until you turn it on. With MDM running, run this once (it stays on):

```
misterdownloadmanager-cli api on
```

`misterdownloadmanager-cli api off` turns it off again. Without the API, the assistant can still add downloads and videos, the same as MDM's [command line](command-line.md#the-apps-command-line) and the browser's button.

### 2. Find the server

`misterdownloadmanager-mcp` is next to the app:

| You installed | The server |
|---|---|
| Windows, for you only (the installer's default) | `%LOCALAPPDATA%\Programs\Mister Download Manager\misterdownloadmanager-mcp.exe` |
| Windows, for everyone | `C:\Program Files\Mister Download Manager\misterdownloadmanager-mcp.exe` |
| Windows, a zip or [portable copy](portable.md) | `misterdownloadmanager-mcp.exe` in its folder |
| macOS | `/Applications/Mister Download Manager.app/Contents/MacOS/misterdownloadmanager-mcp` |
| Linux, the .deb or .rpm | `/usr/bin/misterdownloadmanager-mcp` |
| Linux, the .tar.gz | `misterdownloadmanager-mcp` in its folder (the AppImage doesn't expose it: use the .tar.gz) |

A portable copy's server finds the portable copy's MDM by itself, from its own folder.

### 3. Tell your assistant

**Claude, the easy way**: the plugin in [`claude-plugin/`](../claude-plugin/README.md) starts the server installed with MDM (in Claude Code, from the `PATH`, where the Windows setup puts it; no Node.js needed) and teaches Claude how to use MDM. In Claude Code: `/plugin marketplace add AnasAli16/Mister-Download-Manager-Plus`, then `/plugin install mister-download-manager@mister-download-manager-plus`; in Claude Desktop, double-click `mister-download-manager.mcpb`. Or add the server by hand:

**Claude Desktop**: **Settings → Developer → Edit Config** opens `claude_desktop_config.json`. Add the server, then restart Claude Desktop:

```json
{
  "mcpServers": {
    "misterdownloadmanager": {
      "command": "C:\\Users\\you\\AppData\\Local\\Programs\\Mister Download Manager\\misterdownloadmanager-mcp.exe"
    }
  }
}
```

**Claude Code**:

```
claude mcp add misterdownloadmanager -- "C:\Users\you\AppData\Local\Programs\Mister Download Manager\misterdownloadmanager-mcp.exe"
```

**Cursor**: the same `mcpServers` entry as Claude Desktop's, in `~/.cursor/mcp.json` (or add it in Cursor's MCP settings).

**VS Code**: in `.vscode/mcp.json`, or **MCP: Add Server** in the command palette:

```json
{
  "servers": {
    "misterdownloadmanager": {
      "type": "stdio",
      "command": "C:\\Users\\you\\AppData\\Local\\Programs\\Mister Download Manager\\misterdownloadmanager-mcp.exe"
    }
  }
}
```

Use the path from step 2 (in JSON, every `\` is written `\\`). Other assistants take the same thing: a command to start, no arguments.

## For AI tools that read the website

Separately from the server in the app, the website describes it for AI tools in an MCP server card, [/.well-known/mcp/server-card.json](https://misterdownloadmanager.com/.well-known/mcp/server-card.json), and has every page in Markdown (`/download.md` beside `/download.html`), so an assistant can read how to set MDM up: see [For AI tools and agents](https://misterdownloadmanager.com/agents.html). There is no MCP server on the website: the server always runs on your computer, next to the app.

## Privacy

MDM itself still sends nothing anywhere: the server talks only to the MDM on this computer, over the token-protected local channel. But what the assistant reads, it passes to its own AI service: when it lists your downloads, their file names, addresses and folders go to that service, under that service's privacy terms. Turn the automation API off, or remove the server from the assistant, when you don't want that.

## When it doesn't work

| The assistant says | What to do |
|---|---|
| Mister Download Manager isn't running, and it couldn't be started | The server starts the MDM installed beside it; check that `misterdownloadmanager` is in the same folder as `misterdownloadmanager-mcp`, and that `MDM_MCP_START` isn't `off`. Or start MDM yourself. |
| yt-dlp isn't installed | Open MDM once and click **Install yt-dlp** in **Helpers...** (the Download video window offers it too). |
| can't download that video without its window | MDM runs as a [server](server.md) (`--headless`), which downloads files, magnet links and torrents but not a page's video: use the desktop MDM for videos (it can stay in the notification area). |
| The automation API is off | Run `misterdownloadmanager-cli api on` with MDM running. |
| MDM didn't answer in time | A window in MDM may be waiting for you (a question, **Add torrent**); answer it and ask again. |
| MDM refused the request | MDM's channel file is from an earlier start; restart MDM. |
| The tools don't show up at all | Check the path in the assistant's settings, and restart the assistant. Started by hand, `misterdownloadmanager-mcp --help` says what it is. |
