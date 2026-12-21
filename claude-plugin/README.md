# Mister Download Manager for Claude

This plugin lets Claude use Mister Download Manager (MDM) on your computer. Ask in your own words,
in any language:

- "Download this file to D:\ISOs", "Download these 30 links" (paste them)
- "Download this YouTube video in 1080p", "Save only the sound of this TikTok as MP3"
- "What's downloading, and how long is left?", "Pause everything", "Resume what failed"
- "Scan what I downloaded today for viruses"
- "Open the file I just downloaded", "Show it in its folder"
- "Limit the speed to 500 KB/s while I'm in a meeting", "Turn the limit off"
- "Start the night queue", "Clear the finished downloads from the list"

It works in **Claude Code** (as a plugin: the tools plus a skill that teaches Claude how to use
them) and in **Claude Desktop** (as an extension, `.mcpb`). Either way, the work is done by the
MDM installed on your computer, by the MCP server that comes with it
([AI assistants](../docs/ai-assistants.md)); the plugin carries no program of its own.

## Before you start

1. **Install Mister Download Manager Plus** (Windows; Linux and macOS work too).
2. **Turn on its automation API, once.** With MDM running, open a terminal and run:

   ```
   misterdownloadmanager-cli api on
   ```

   On Windows the program is in `%LOCALAPPDATA%\Programs\Mister Download Manager\` (installed
   for you) or `C:\Program Files\Mister Download Manager\` (for everyone). It stays on. Without
   it, Claude can still add files and videos, but can't list, control, scan or change settings.

MDM doesn't need to be open: when it isn't running, Claude starts it hidden in the notification
area (system tray).

## Claude Code

Nothing else to install: Claude Code starts `misterdownloadmanager-mcp` by name, from the `PATH`.
The Windows installer puts MDM's folder on the `PATH`, and the Linux packages install it in
`/usr/bin`. Otherwise, see [A portable copy, or an unusual folder](#a-portable-copy-or-an-unusual-folder).
In Claude Code:

```
/plugin marketplace add AnasAli16/Mister-Download-Manager-Plus
/plugin install mister-download-manager@mister-download-manager-plus
```

Then restart Claude Code (or run `/reload-plugins`). `/mcp` shows `misterdownloadmanager` with
its tools. From a copy of this repository on disk, `/plugin marketplace add <its folder>` works
the same way.

## Claude Desktop

1. Get `mister-download-manager.mcpb` (from the release, or make it: `python tools/claude/pack.py`
   writes it to `target/claude/`).
2. Double-click it, or drag it into **Claude Desktop → Settings → Extensions**, and click
   **Install**.
3. Leave **MDM server path** empty unless MDM is a portable copy or in an unusual folder.

Claude Desktop runs the extension with its own Node.js: nothing else to install.

## A portable copy, or an unusual folder

**Claude Code** needs `misterdownloadmanager-mcp` on the `PATH`. A portable copy, an older MDM
installed before its installer did this, the Linux AppImage or tar.gz, or macOS: add MDM's folder
to the `PATH` and restart Claude. On Windows, for an install in the usual folder:

```powershell
$dir = "$env:LOCALAPPDATA\Programs\Mister Download Manager"
$path = [Environment]::GetEnvironmentVariable("Path", "User")
if (($path -split ";") -notcontains $dir) { [Environment]::SetEnvironmentVariable("Path", "$path;$dir", "User") }
```

On macOS: `ln -s "/Applications/Mister Download Manager.app/Contents/MacOS/misterdownloadmanager-mcp" /usr/local/bin/`.
When the server isn't found, `/mcp` shows `misterdownloadmanager` as failed.

**Claude Desktop** finds MDM by itself: the Windows installer's entry, the usual install folders
(`%LOCALAPPDATA%\Programs`, `Program Files`, `/Applications`, `/usr/bin`, `~/.local/bin`), then
the `PATH`; or the path given in the extension's settings (**MDM server path**). When it finds
nothing, Claude says how to install MDM instead of failing.

## What Claude can do

| Tool | What it does |
|---|---|
| `list_downloads` | The downloads: status, size, progress, speed, time left, errors, virus scan |
| `add_download` / `add_downloads` | One address, or many at once (http, https, ftp, ftps, magnet), started or only queued, to a folder, category or queue |
| `download_videos` | Several pages' videos at once, one quality for all |
| `look_up_video` / `download_video` | A page's video or its sound (YouTube, TikTok, Instagram, Facebook, X, Vimeo and every site yt-dlp knows), in a chosen quality |
| `pause_downloads` / `resume_downloads` | Pause, start or resume |
| `remove_downloads` | Off the list, keeping or deleting the files |
| `redownload_downloads` | Download files again from the start |
| `clear_completed` | Finished downloads off the list (files kept) |
| `start_queue` / `stop_queue` | Run or stop a queue |
| `scan_for_viruses` | Microsoft Defender scans finished downloads (Windows) |
| `open_download` | Open a finished file, show it in its folder, or copy it to the clipboard |
| `get_settings` / `change_settings` | Speed Limiter, a limit for all downloads, connections, scanning each download, the Download complete window, starting with the computer; the save folders |
| `show_window` | Bring up Options, the Scheduler, Batch download, the links on the clipboard, Add URL, the speed limits, the video helpers or Find |

Claude asks you before deleting files. When Defender finds a threat, MDM asks you in its own
window whether to delete the file.

## Privacy

MDM sends nothing anywhere. But what Claude reads (file names, addresses, folders of your
downloads) goes to Claude, under Anthropic's terms. Turn the automation API off
(`misterdownloadmanager-cli api off`) or disable the plugin when you don't want that.

## For developers

- `.claude-plugin/plugin.json`, `.mcp.json`, `skills/` — the Claude Code plugin; the repository's
  `.claude-plugin/marketplace.json` lists it. `.mcp.json` starts `misterdownloadmanager-mcp` by
  name, so Claude Code needs no Node.js.
- `server/launch.js` — the Claude Desktop extension's launcher (Desktop brings its own Node.js):
  finds and starts the installed `misterdownloadmanager-mcp`, or answers with a `setup_help` tool
  when there is none.
- `mcpb/manifest.json` — the Claude Desktop extension's manifest.
- `python tools/claude/pack.py` — builds `target/claude/mister-download-manager.mcpb` and
  `mister-download-manager-plugin.zip`.
- Check: `claude plugin validate claude-plugin`, `npx @anthropic-ai/mcpb validate
  claude-plugin/mcpb/manifest.json`, `cargo test -p mdm-mcp`.
