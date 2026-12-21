//! misterdownloadmanager-mcp: Mister Download Manager's MCP server. An AI assistant starts it and
//! speaks MCP with it on stdin and stdout; it hands what the assistant asks to the running app
//! (docs/ai-assistants.md).

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use rmcp::ServiceExt;

/// How long an app this server started gets to open its channel (a first start, a slow disk or
/// an antivirus scan can take a while), as the browser's host gives it.
const START_WAIT: Duration = Duration::from_secs(20);

/// One start at a time, for calls an assistant makes at once.
static STARTING: Mutex<()> = Mutex::new(());

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Started by hand in a terminal: say what it is instead of waiting silently.
    if let Some(arg) = std::env::args().nth(1) {
        match arg.as_str() {
            "--version" | "-V" => {
                println!("misterdownloadmanager-mcp {}", env!("CARGO_PKG_VERSION"))
            }
            _ => println!(
                "misterdownloadmanager-mcp: Mister Download Manager's MCP server, for AI \
                 assistants. The assistant starts it (no arguments) and talks to it on stdin and \
                 stdout. Setup: \
                 https://misterdownloadmanager.com/help/ai-assistants.html"
            ),
        }
        return Ok(());
    }
    let server = mdm_mcp::Server::new(std::sync::Arc::new(|cmd: &mdm_ipc::Command| {
        mdm_mcp::ask_or_start(
            cmd,
            &mdm_ipc::request_checked,
            &start_app,
            START_WAIT,
            Duration::from_millis(200),
        )
    }));
    server
        .serve(rmcp::transport::stdio())
        .await?
        .waiting()
        .await?;
    Ok(())
}

/// The app beside this program, started in the background: in the notification area (system
/// tray), its window hidden, downloads and queues running (`mdm_ipc::start_hidden`). Not with
/// `MDM_MCP_START=off` in the assistant's settings for this server.
fn start_app() -> Result<Option<std::process::Child>, String> {
    if std::env::var("MDM_MCP_START").is_ok_and(|v| v.eq_ignore_ascii_case("off")) {
        return Err("starting it is turned off (MDM_MCP_START=off)".into());
    }
    // A second start meanwhile is harmless (it hands over to the first and quits), but needless.
    let _one = STARTING.lock().unwrap_or_else(|e| e.into_inner());
    let app = app_program().ok_or("the app's program isn't next to misterdownloadmanager-mcp")?;
    mdm_ipc::start_hidden(&app)
        .map(Some)
        .map_err(|e| format!("can't start {} ({e})", app.display()))
}

/// The app's program in this server's folder (the installer's or a zip's, a tarball's, /usr/bin,
/// a Mac app's Contents/MacOS); started through a link, in the folder it points into.
fn app_program() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let name = format!("misterdownloadmanager{}", std::env::consts::EXE_SUFFIX);
    [Some(exe.clone()), std::fs::canonicalize(&exe).ok()]
        .into_iter()
        .flatten()
        .map(|e| e.with_file_name(&name))
        .find(|p| p.is_file())
}
