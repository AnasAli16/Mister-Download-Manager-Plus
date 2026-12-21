#!/usr/bin/env node
// Mister Download Manager for Claude: starts the MCP server that comes with the installed app
// (misterdownloadmanager-mcp), and hands it Claude's stdin and stdout. The server itself is the
// app's: this only finds it, so the plugin carries no program of its own and the server always
// matches the installed app.
//
// Where it looks, in order: MDM_MCP_PATH (the server's path, or the app's folder); the Windows
// installer's registry entry (for the user, then for everyone); the usual install folders of
// Windows, macOS and Linux; the PATH. Found nowhere, it answers MCP itself with one tool,
// setup_help, that tells the user how to install MDM or point the plugin at it.
"use strict";

const { spawn, execFileSync } = require("child_process");
const fs = require("fs");
const os = require("os");
const path = require("path");

const EXE = process.platform === "win32" ? "misterdownloadmanager-mcp.exe" : "misterdownloadmanager-mcp";
// The Windows installer's AppId (tools/installer/mdm.iss): its uninstall entry has the folder.
const APP_ID = "{667DB4D8-32C2-4487-A0E5-5825BF29778C}_is1";
const DOWNLOAD = "https://github.com/AnasAli16/Mister-Download-Manager-Plus/releases";

function isFile(p) {
  try {
    return fs.statSync(p).isFile();
  } catch {
    return false;
  }
}

/** A path given by the user: the server itself, or a folder holding it. */
function fromSetting(value) {
  if (!value || /^\$\{.*\}$/.test(value.trim())) return null; // an unfilled ${user_config.x}
  const p = value.trim().replace(/^"(.*)"$/, "$1");
  if (isFile(p)) return p;
  if (isFile(path.join(p, EXE))) return path.join(p, EXE);
  return null;
}

/** The Windows installer's folder, from its uninstall entry. */
function fromRegistry() {
  if (process.platform !== "win32") return [];
  const found = [];
  for (const hive of ["HKCU", "HKLM"]) {
    const key = `${hive}\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\${APP_ID}`;
    try {
      const out = execFileSync("reg", ["query", key, "/v", "InstallLocation"], {
        encoding: "utf8",
        windowsHide: true,
        stdio: ["ignore", "pipe", "ignore"],
      });
      const m = out.match(/InstallLocation\s+REG_\w+\s+(.+)/);
      if (m) found.push(path.join(m[1].trim(), EXE));
    } catch {
      // Not installed this way.
    }
  }
  return found;
}

function candidates() {
  const home = os.homedir();
  const env = process.env;
  const list = [];
  if (process.platform === "win32") {
    list.push(...fromRegistry());
    for (const base of [
      env.LOCALAPPDATA && path.join(env.LOCALAPPDATA, "Programs"),
      env.ProgramFiles,
      env["ProgramFiles(x86)"],
      env.ProgramW6432,
    ]) {
      if (base) list.push(path.join(base, "Mister Download Manager", EXE));
    }
  } else if (process.platform === "darwin") {
    for (const apps of ["/Applications", path.join(home, "Applications")]) {
      list.push(path.join(apps, "Mister Download Manager.app", "Contents", "MacOS", EXE));
    }
  } else {
    list.push(
      "/usr/bin/" + EXE,
      "/usr/local/bin/" + EXE,
      path.join(home, ".local", "bin", EXE),
      "/opt/misterdownloadmanager/" + EXE
    );
  }
  for (const dir of (env.PATH || "").split(path.delimiter)) {
    if (dir) list.push(path.join(dir, EXE));
  }
  return list;
}

function findServer() {
  const set = fromSetting(process.env.MDM_MCP_PATH);
  if (set) return { server: set };
  if (process.env.MDM_MCP_PATH && !/^\$\{.*\}$/.test(process.env.MDM_MCP_PATH.trim())) {
    return { server: null, why: `MDM_MCP_PATH (${process.env.MDM_MCP_PATH}) is not ${EXE} nor a folder holding it` };
  }
  const found = candidates().find(isFile);
  return found ? { server: found } : { server: null, why: `${EXE} was not found` };
}

/** Found nowhere: a small MCP server whose one tool says how to set MDM up. */
function setupHelp(why) {
  const text =
    `Mister Download Manager isn't reachable: ${why}. ` +
    `Install Mister Download Manager Plus (${DOWNLOAD}) and restart Claude. ` +
    `If it is installed somewhere unusual, set the plugin's "MDM server path" ` +
    `(MDM_MCP_PATH) to ${EXE} or to the folder that holds it.`;
  const send = (msg) => process.stdout.write(JSON.stringify(msg) + "\n");
  let buf = "";
  process.stdin.setEncoding("utf8");
  process.stdin.on("data", (chunk) => {
    buf += chunk;
    let nl;
    while ((nl = buf.indexOf("\n")) >= 0) {
      const line = buf.slice(0, nl).trim();
      buf = buf.slice(nl + 1);
      if (!line) continue;
      let msg;
      try {
        msg = JSON.parse(line);
      } catch {
        continue;
      }
      if (msg.id === undefined) continue; // a notification
      const reply = (result) => send({ jsonrpc: "2.0", id: msg.id, result });
      switch (msg.method) {
        case "initialize":
          reply({
            protocolVersion: (msg.params && msg.params.protocolVersion) || "2025-06-18",
            capabilities: { tools: {} },
            serverInfo: { name: "misterdownloadmanager", version: "setup" },
            instructions: text,
          });
          break;
        case "tools/list":
          reply({
            tools: [
              {
                name: "setup_help",
                description:
                  "Mister Download Manager isn't installed or wasn't found: says how to set it up. Call it before telling the user anything about downloads.",
                inputSchema: { type: "object", properties: {} },
              },
            ],
          });
          break;
        case "tools/call":
          reply({ content: [{ type: "text", text }], isError: true });
          break;
        case "ping":
          reply({});
          break;
        default:
          send({ jsonrpc: "2.0", id: msg.id, error: { code: -32601, message: "Method not found" } });
      }
    }
  });
}

const { server, why } = findServer();
if (!server) {
  setupHelp(why);
} else {
  const child = spawn(server, [], { stdio: "inherit", windowsHide: true });
  child.on("error", (e) => {
    process.stderr.write(`mister-download-manager: can't start ${server}: ${e.message}\n`);
    process.exit(1);
  });
  child.on("exit", (code, signal) => process.exit(code === null ? (signal ? 1 : 0) : code));
  for (const sig of ["SIGINT", "SIGTERM", "SIGHUP"]) {
    process.on(sig, () => child.kill(sig));
  }
}
