### Changed

- MDM Plus: the Claude Code plugin no longer needs Node.js: it starts `misterdownloadmanager-mcp` by name. The Windows setup now puts MDM's folder on the `PATH` (yours, or everyone's for an all-users install; taken off when uninstalled), so Claude Code and a terminal find `misterdownloadmanager-mcp` and `misterdownloadmanager-cli` by name. A portable copy, an MDM installed by an older setup, the AppImage, the tar.gz or macOS: add its folder to the `PATH` ([claude-plugin/README.md](claude-plugin/README.md)). The Claude Desktop extension is unchanged.
