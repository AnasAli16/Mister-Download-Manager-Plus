<p align="center">
  <img src="docs/images/logo.png" alt="MDM Plus logo" width="120">
</p>

<h1 align="center">MDM Plus</h1>

<p align="center">
  A free download manager for Windows: files, videos, picture galleries and torrents in one place.<br>
  Based on <a href="https://github.com/anefzaoui/misterdownloadmanager">Mister Download Manager</a>, with extra features.
</p>

<p align="center">
  <a href="https://github.com/AnasAli16/Mister-Download-Manager-Plus/releases/latest"><b>Download for Windows</b></a>
  · <a href="#browser-extension">Browser extension</a>
  · <a href="docs/README.md">Help pages</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/main-dark.webp">
    <img src="docs/images/main-light.webp" alt="The main window: categories on the left, the download list on the right" width="860">
  </picture>
</p>

## What MDM Plus adds

- **Paste to download.** Press Ctrl+V in the main window to download every link on the clipboard.
- **Several videos at once.** Paste a list of video links and MDM Plus looks them up side by side.
- **Pictures from a link.** Paste a gallery or a post from Imgur, Flickr, Pinterest, Reddit, X and other sites to save its pictures.
- **Virus scans.** Check finished downloads with Microsoft Defender, by hand or automatically.
- **Control from Claude.** Ask Claude to download files and videos, manage the list or change settings.

It also has everything in Mister Download Manager 0.6.0:

- Faster downloads over several connections, with pause and resume
- Videos and audio from YouTube, TikTok, Instagram, Facebook, X and many other sites
- Torrents and magnet links
- Queues, a scheduler and speed limits
- Light and dark themes, in 87 languages

## Install

You need 64-bit Windows 10 or 11.

1. Download **`MisterDownloadManager-0.6.0-setup.exe`** from the [latest release](https://github.com/AnasAli16/Mister-Download-Manager-Plus/releases/latest).
2. Run it and follow the steps. Keep **Set up browser integration** ticked.
3. If Windows says *"Windows protected your PC"*, click **More info**, then **Run anyway**. The warning appears because the program isn't code-signed.

To use it without installing, download the `portable.zip`, unzip it and run `misterdownloadmanager.exe`. The portable version can't connect to your browser.

The app is still named Mister Download Manager in its windows and in the Start menu.

## Browser extension

The extension sends your browser's downloads to MDM Plus. Install the app first, then add the extension:

| Browser | Where to get it |
| --- | --- |
| Chrome, Edge, Brave, Opera, Vivaldi | [Chrome Web Store](https://chromewebstore.google.com/detail/mister-download-manager/ejoleppdfgjdndddcjoehopknmlglojp) |
| Firefox | [Firefox Add-ons](https://addons.mozilla.org/firefox/addon/mister-download-manager/) |

These are the original project's extensions, and they work with MDM Plus.

To add it to Chrome, Edge or Brave without the store:

1. Download `MisterDownloadManager-0.6.0-extension-chromium.zip` from the [latest release](https://github.com/AnasAli16/Mister-Download-Manager-Plus/releases/latest) and unzip it.
2. Open `chrome://extensions` (or `edge://extensions`, `brave://extensions`) and turn on **Developer mode**.
3. Click **Load unpacked** and choose the unzipped folder.

If the browser and the app don't connect, see [Browser help](docs/browser-help.md).

## How to use it

| To download | Do this |
| --- | --- |
| A file | Click its link in the browser, or click **Add URL** in MDM Plus |
| Many links | Copy them, then press **Ctrl+V** in the main window |
| A video | Paste the page's link, then pick the quality |
| Pictures | Paste the gallery's or post's link |
| A torrent | Click **Add Torrent**, or open a magnet link |

- **Scan a file:** right-click a finished download and choose **Scan for viruses**.
- **Scan everything:** go to **Options → Downloads → Virus checking settings → Edit...** and turn on scanning for each finished download.
- **Private videos and pictures:** choose the browser you're signed in with in **Options → Sites Logins → Cookies for video sites**. Firefox is the most reliable choice.

The first video or gallery may ask to install a helper program (yt-dlp or gallery-dl). Accept it to continue.

## Use it with Claude

1. With MDM Plus running, open a terminal and run this once:

   ```
   misterdownloadmanager-cli api on
   ```

2. In Claude Code, add the plugin:

   ```
   /plugin marketplace add AnasAli16/Mister-Download-Manager-Plus
   /plugin install mister-download-manager@mister-download-manager-plus
   ```

3. Restart Claude Code, then ask for what you need, such as "Download this video in 1080p".

The [plugin guide](claude-plugin/README.md) covers Claude Desktop and portable copies.

## Updates

MDM Plus can check for new versions, but version 0.6.0 isn't signed for automatic updates. For now, get new versions from the [releases page](https://github.com/AnasAli16/Mister-Download-Manager-Plus/releases).

## Build from source

You need Rust, Visual Studio Build Tools (C++), CMake, NASM, LLVM, Python 3.10 or later and Inno Setup 6. In PowerShell:

```powershell
./tools/installer/build.ps1
```

The installer and the zip files are written to `target/dist`. To run the tests, use `cargo test`.

## Help

- [Getting started](docs/getting-started.md)
- [Troubleshooting](docs/troubleshooting.md)

## License and credits

MDM Plus is a fork of [Mister Download Manager](https://github.com/anefzaoui/misterdownloadmanager), Copyright (c) 2026 Ahmed Nefzaoui. It is a separate version, not the official one.

It is free software under the [GNU General Public License, version 3](LICENSE) or any later version. Other components and artwork are listed in [ATTRIBUTION.md](ATTRIBUTION.md).
