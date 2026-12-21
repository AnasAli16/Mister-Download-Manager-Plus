"""Packs Mister Download Manager's Claude integration (claude-plugin/) into target/claude/:

- mister-download-manager.mcpb: the Claude Desktop extension (double-click to install);
- mister-download-manager-plugin.zip: the plugin folder, for Claude's plugin upload.

The plugin carries no program: its launcher (server/launch.js) starts the MCP server installed
with the app. Run: python tools/claude/pack.py
"""

import json
import pathlib
import zipfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
PLUGIN = ROOT / "claude-plugin"
OUT = ROOT / "target" / "claude"
ICON = PLUGIN / "assets" / "icon.png"


def version() -> str:
    for line in (ROOT / "Cargo.toml").read_text(encoding="utf-8").splitlines():
        if line.startswith("version ="):
            return line.split('"')[1]
    raise SystemExit("no version in Cargo.toml")


def write(z: zipfile.ZipFile, name: str, data: bytes) -> None:
    info = zipfile.ZipInfo(name, date_time=(2026, 1, 1, 0, 0, 0))
    info.compress_type = zipfile.ZIP_DEFLATED
    info.external_attr = 0o644 << 16
    z.writestr(info, data)


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    # The plugin's version follows the app's (without a pre-release tag: 0.6.0-pre.1 is 0.6.0).
    ver = version().split("-")[0]
    launcher = (PLUGIN / "server" / "launch.js").read_bytes()

    manifest = json.loads((PLUGIN / "mcpb" / "manifest.json").read_text(encoding="utf-8"))
    manifest["version"] = ver
    mcpb = OUT / "mister-download-manager.mcpb"
    with zipfile.ZipFile(mcpb, "w") as z:
        write(z, "manifest.json", (json.dumps(manifest, indent=2) + "\n").encode())
        write(z, "server/launch.js", launcher)
        write(z, "icon.png", ICON.read_bytes())

    plugin = OUT / "mister-download-manager-plugin.zip"
    with zipfile.ZipFile(plugin, "w") as z:
        for f in sorted(PLUGIN.rglob("*")):
            rel = f.relative_to(PLUGIN).as_posix()
            if f.is_dir() or rel.startswith("mcpb/"):
                continue
            data = f.read_bytes()
            if rel == ".claude-plugin/plugin.json":
                meta = json.loads(data)
                meta["version"] = ver
                data = (json.dumps(meta, indent=2) + "\n").encode()
            write(z, rel, data)
    print(f"{mcpb}\n{plugin}")


if __name__ == "__main__":
    main()
