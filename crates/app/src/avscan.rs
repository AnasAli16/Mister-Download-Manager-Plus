//! Scanning downloads for viruses with Microsoft Defender Antivirus (MDM Plus): Right-click →
//! Scan for viruses scans one by hand, and Options → Downloads → Virus checking settings →
//! "Scan each download for viruses when it finishes" scans every finished download (off at
//! first). Defender's own command line scanner (`MpCmdRun.exe -Scan -ScanType 3 -File`) does the
//! work, on a thread of its own, one download at a time; it looks into ZIP, RAR, 7z and the other
//! archives it knows, though not into one locked with a password. `-DisableRemediation` leaves
//! what it finds where it is, so the person decides: "Virus found" offers to delete the file
//! (from the disk and the list) or keep it.
//!
//! The row says "Checking..." while it is scanned, its log what Defender said. A clean file by
//! hand says so in a message box; by itself, only in its log. A scan that can't run (Defender
//! turned off because another antivirus is in charge, not on this computer, no answer) says why
//! in the log, by hand in a message box too, by itself once a run.
//!
//! An AI assistant (MCP's scan_for_viruses, the automation API's `"scan"` action) scans as by
//! hand but quietly: no message box for a clean file or a scan that couldn't run, only "Virus
//! found" for a threat; the list's `scan` tells the assistant how each went this run
//! ([`Scans::outcome`]).
//!
//! Windows only: Linux, macOS and Android have no Defender for MDM to ask (`unix.rs`).

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use crate::dialogs::{Outcome, window};
use crate::model::{Item, Status};
use crate::settings::Settings;
use crate::winui::{self, ButtonKind, LIGHT_BG, LIGHT_TEXT};

/// The longest a scan may take: a very large video on a slow disk; then it is ended.
const LIMIT: Duration = Duration::from_secs(30 * 60);

/// Defender's "hr" when Microsoft Defender Antivirus is turned off (another antivirus is in
/// charge, or a policy turned it off): `0x800106BA`.
const DEFENDER_OFF: &str = "0x800106ba";

/// A platform folder's name ("4.18.24090.11-0") as numbers, to find the newest.
// Windows looks for the newest Defender (`win32::defender_program`); the tests read it everywhere.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn version_key(name: &str) -> Vec<u64> {
    name.split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap_or(0))
        .collect()
}

/// What a scan found.
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Clean,
    /// Threats, by Defender's names ("Trojan:Win32/Wacatac.B!ml"); empty when it named none.
    Threats(Vec<String>),
    /// It couldn't scan: why, in the person's words.
    Failed(String),
}

/// Read what `MpCmdRun -Scan` said: its exit code (0 no threat, 2 threats) and its output
/// ("Threat : name" lines; "Failed with hr = 0x..." when it couldn't scan).
pub fn read_output(code: i32, out: &str) -> Verdict {
    let lower = out.to_ascii_lowercase();
    if let Some(at) = lower.find("hr = 0x") {
        let hr: String = lower[at + 5..]
            .chars()
            .take_while(|c| c.is_ascii_hexdigit() || *c == 'x')
            .collect();
        return Verdict::Failed(if hr == DEFENDER_OFF {
            crate::i18n::t(
                // i18n: why a download wasn't scanned for viruses: Microsoft Defender Antivirus (Windows' own antivirus, keep its name) is turned off, usually because another antivirus protects the computer
                "Microsoft Defender Antivirus is turned off (another antivirus may be protecting this computer)",
            )
            .to_owned()
        } else {
            crate::i18n::fmt(
                // i18n: why a download wasn't scanned for viruses: Microsoft Defender's scanner failed; {code} is its error code, like 0x80508023
                crate::i18n::t("Microsoft Defender couldn't scan it (error {code})"),
                &[("code", &hr)],
            )
        });
    }
    let threats: Vec<String> = out
        .lines()
        .filter_map(|l| {
            let (key, value) = l.split_once(':')?;
            (key.trim() == "Threat")
                .then(|| value.trim().to_owned())
                .filter(|v| !v.is_empty())
        })
        .collect();
    if code == 2 || !threats.is_empty() {
        return Verdict::Threats(threats);
    }
    if code == 0 {
        return Verdict::Clean;
    }
    Verdict::Failed(crate::i18n::fmt(
        crate::i18n::t("Microsoft Defender couldn't scan it (error {code})"),
        &[("code", &code.to_string())],
    ))
}

/// Scan `path` now (a thread other than the window's).
fn scan(path: &std::path::Path) -> Verdict {
    #[cfg(unix)]
    use crate::unix as sys;
    #[cfg(windows)]
    use crate::win32 as sys;
    let Some(program) = sys::defender_program() else {
        return Verdict::Failed(unavailable().to_owned());
    };
    if !path.exists() {
        return Verdict::Failed(
            // i18n: why a download wasn't scanned for viruses: its file was deleted or moved away
            crate::i18n::t("its file isn't there anymore").to_owned(),
        );
    }
    match sys::defender_scan(&program, path, LIMIT) {
        Some((code, out)) => {
            tracing::info!("virus scan: {}: exit {code}", path.display());
            read_output(code, &out)
        }
        // i18n: why a download wasn't scanned for viruses: Microsoft Defender's scanner didn't start or didn't finish in time
        None => Verdict::Failed(crate::i18n::t("Microsoft Defender didn't answer").to_owned()),
    }
}

/// Why nothing can be scanned here: no Microsoft Defender.
fn unavailable() -> &'static str {
    // i18n: why a download wasn't scanned for viruses: Microsoft Defender (Windows' own antivirus) isn't on this computer (always so on Linux and macOS)
    crate::i18n::t("Microsoft Defender isn't on this computer")
}

/// Whether Microsoft Defender's scanner may be here at all (Options greys the setting where it
/// can't).
pub const AVAILABLE: bool = cfg!(windows);

/// Whether `item` is a finished download whose file (or folder: a torrent's, a gallery's) can be
/// scanned.
pub fn scannable(item: &Item) -> bool {
    item.status == Status::Complete && item.remote.is_none() && !item.scanning
}

struct Job {
    id: u64,
    path: PathBuf,
    name: String,
    by: By,
}

/// Who asked for a scan.
#[derive(Clone, Copy, PartialEq, Eq)]
enum By {
    /// Options' "Scan each download for viruses when it finishes".
    Itself,
    /// Right-click → Scan for viruses: its outcome in a message box.
    Hand,
    /// An AI assistant or a program (the automation API): its outcome in the list's `scan`.
    Api,
}

#[derive(Default)]
pub struct Scans {
    queue: VecDeque<Job>,
    running: Option<(Job, Receiver<Verdict>)>,
    /// Threats found, waiting for their window (one at a time).
    threats: VecDeque<ThreatDialog>,
    /// "Virus found", open.
    pub found: Option<ThreatDialog>,
    /// A scan by hand that found nothing, or couldn't run: its outcome in a message box.
    pub told: Option<String>,
    /// An automatic scan couldn't run, and that was said once this run.
    said_failed: bool,
    /// Each download's last outcome this run, for the automation API's list (`scan`).
    outcomes: HashMap<u64, String>,
}

impl Scans {
    /// Download `id` just finished: scanned when Options says so.
    pub fn finished(&mut self, id: u64, items: &mut [Item], settings: &Settings) {
        if settings.scan_downloads && AVAILABLE {
            self.push(id, items, By::Itself);
        }
    }

    /// Right-click → Scan for viruses.
    pub fn by_hand(&mut self, id: u64, items: &mut [Item]) {
        self.push(id, items, By::Hand);
    }

    /// The automation API's `"scan"` (an AI assistant's scan_for_viruses): queued, or why not.
    pub fn by_api(&mut self, id: u64, items: &mut [Item]) -> Result<(), &'static str> {
        if !AVAILABLE {
            return Err("Microsoft Defender isn't on this computer");
        }
        let item = items
            .iter()
            .find(|i| i.id == id)
            .ok_or("no such download")?;
        if item.scanning {
            return Err("already being scanned");
        }
        if !scannable(item) {
            return Err("not a finished download on this computer");
        }
        self.push(id, items, By::Api);
        Ok(())
    }

    /// How download `id`'s last scan this run went, for the automation API's list: `scanning`,
    /// `clean`, `threats: …` or `not scanned: …`; None when it wasn't scanned this run.
    pub fn outcome(&self, item: &Item) -> Option<String> {
        if item.scanning {
            return Some("scanning".into());
        }
        self.outcomes.get(&item.id).cloned()
    }

    fn push(&mut self, id: u64, items: &mut [Item], by: By) {
        let Some(item) = items.iter_mut().find(|i| i.id == id) else {
            return;
        };
        if !scannable(item) {
            return;
        }
        item.scanning = true;
        self.queue.push_back(Job {
            id,
            path: item.dest.clone(),
            name: item.file_name.clone(),
            by,
        });
    }

    /// "Virus found" with a sample (EICAR's test file in an archive), for screenshots
    /// (`/show virus-found`): no download is deleted by it.
    pub fn sample(&mut self) {
        self.found = Some(ThreatDialog {
            id: u64::MAX,
            name: "setup.zip".into(),
            threats: "Virus:DOS/EICAR_Test_File".into(),
        });
    }

    /// Whether a scan is queued or running (the window keeps looking).
    pub fn busy(&self) -> bool {
        self.running.is_some() || !self.queue.is_empty()
    }

    /// Downloads deleted from the list: their scans are dropped (a running one ends unread).
    pub fn forget(&mut self, ids: &[u64]) {
        self.queue.retain(|j| !ids.contains(&j.id));
        self.threats.retain(|d| !ids.contains(&d.id));
        self.outcomes.retain(|id, _| !ids.contains(id));
        if self.found.as_ref().is_some_and(|d| ids.contains(&d.id)) {
            self.found = None;
        }
    }

    /// Start the next scan, read the one running; its outcome in its row's log, and in a
    /// window when it found something or was asked by hand.
    pub fn poll(&mut self, items: &mut [Item], ctx: &egui::Context) {
        if let Some((job, rx)) = &self.running {
            let verdict = match rx.try_recv() {
                Ok(v) => Some(v),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Verdict::Failed(
                    crate::i18n::t("Microsoft Defender didn't answer").to_owned(),
                )),
            };
            if let Some(verdict) = verdict {
                let (id, name, by) = (job.id, job.name.clone(), job.by);
                self.running = None;
                self.done(id, &name, by, verdict, items);
            }
        }
        if self.running.is_none()
            && let Some(job) = self.queue.pop_front()
        {
            let (tx, rx) = std::sync::mpsc::channel();
            let path = job.path.clone();
            let wake = ctx.clone();
            crate::launch::spawn("virus scan", move || {
                let _ = tx.send(scan(&path));
                wake.request_repaint();
            });
            self.running = Some((job, rx));
        }
        if self.found.is_none() {
            self.found = self.threats.pop_front();
        }
        if self.busy() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn done(&mut self, id: u64, name: &str, by: By, verdict: Verdict, items: &mut [Item]) {
        let item = items.iter_mut().find(|i| i.id == id);
        let Some(item) = item else { return };
        item.scanning = false;
        let by_hand = by == By::Hand;
        // For a program: its words in English, Defender's threat names as they are, why one
        // couldn't run in the interface's language.
        let outcome = match &verdict {
            Verdict::Clean => "clean".to_owned(),
            Verdict::Threats(names) if names.is_empty() => "threats: a threat".to_owned(),
            Verdict::Threats(names) => format!("threats: {}", names.join(", ")),
            Verdict::Failed(why) => format!("not scanned: {why}"),
        };
        self.outcomes.insert(id, outcome);
        match verdict {
            Verdict::Clean => {
                // i18n: in a download's log, and the message box of Right-click → Scan for viruses: Microsoft Defender (Windows' own antivirus) scanned the file and found nothing
                let text = crate::i18n::t("Microsoft Defender found no threats.");
                item.note(text);
                if by_hand {
                    self.told = Some(format!("{}\n\n{text}", crate::i18n::isolate(name)));
                }
            }
            Verdict::Threats(names) => {
                let names = threat_names(&names);
                item.note(crate::i18n::fmt(
                    // i18n: in a download's log: Microsoft Defender found a virus in the file; {threats} its names, like "Trojan:Win32/Wacatac.B!ml"
                    crate::i18n::t("Microsoft Defender found: {threats}"),
                    &[("threats", &names)],
                ));
                self.threats.push_back(ThreatDialog {
                    id,
                    name: name.to_owned(),
                    threats: names,
                });
            }
            Verdict::Failed(why) => {
                let text = crate::i18n::fmt(
                    // i18n: in a download's log, and the message box of Right-click → Scan for viruses: the file couldn't be scanned; {why} says why, like "Microsoft Defender isn't on this computer"
                    crate::i18n::t("Not scanned for viruses: {why}"),
                    &[("why", &why)],
                );
                item.note(text.clone());
                if by_hand || (by == By::Itself && !self.said_failed) {
                    self.said_failed |= by == By::Itself;
                    self.told = Some(format!("{}\n\n{text}", crate::i18n::isolate(name)));
                }
            }
        }
    }
}

/// The threats' names for the person: Defender's own, or "a threat" when it named none.
fn threat_names(names: &[String]) -> String {
    if names.is_empty() {
        // i18n: what Microsoft Defender found, when it gave no name for it
        crate::i18n::t("a threat").to_owned()
    } else {
        names.join(", ")
    }
}

/// "Virus found": Microsoft Defender found something in a download's file. Delete removes the
/// file from the disk and the download from the list; Keep leaves both.
pub struct ThreatDialog {
    pub id: u64,
    name: String,
    threats: String,
}

impl ThreatDialog {
    /// `Done(true)`: delete it; `Done(false)` or Closed: keep it.
    pub fn show(&mut self, ctx: &egui::Context) -> Outcome<bool> {
        window(
            ctx,
            "virus-found",
            // i18n: window title: Microsoft Defender found a virus in a downloaded file
            "Virus found",
            [420.0, 150.0],
            false,
            LIGHT_BG(),
            |ui, o| {
                let p = ui.painter().clone();
                let line = crate::i18n::fmt(
                    // i18n: in the "Virus found" window: {name} is the downloaded file's name, {threats} what Microsoft Defender found, like "Trojan:Win32/Wacatac.B!ml"
                    crate::i18n::t("Microsoft Defender found {threats} in {name}."),
                    &[
                        ("name", &crate::i18n::isolate(&self.name)),
                        ("threats", &crate::i18n::isolate(&self.threats)),
                    ],
                );
                winui::paragraph(
                    &p,
                    o.x + 11.0,
                    o.y + 21.0,
                    &line,
                    winui::ERROR(),
                    o.x + 409.0,
                    14.0,
                );
                winui::paragraph(
                    &p,
                    o.x + 11.0,
                    o.y + 70.0,
                    // i18n: in the "Virus found" window, under what was found; "Delete" and "Keep" are its buttons
                    crate::i18n::t(
                        "Delete removes the file from the disk and the download from the list. Keep leaves it as it is: don't open it unless you trust it.",
                    ),
                    LIGHT_TEXT(),
                    o.x + 409.0,
                    14.0,
                );
                let row = winui::buttons_light_right(
                    ui,
                    o,
                    409.0,
                    118.0,
                    &[
                        // i18n: button of the "Virus found" window: delete the infected file
                        (crate::i18n::mark("Delete"), ButtonKind::Default),
                        // i18n: button of the "Virus found" window: keep the file as it is
                        (crate::i18n::mark("Keep"), ButtonKind::Normal),
                    ],
                );
                if row[0].clicked() || winui::enter_pressed(ui) {
                    Outcome::Done(true)
                } else if row[1].clicked() || winui::escape_pressed(ui) {
                    Outcome::Done(false)
                } else {
                    Outcome::Open
                }
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clean_file_reads_clean() {
        let out =
            "Scan starting...\r\nScan finished.\r\nScanning C:\\d\\a.zip found no threats.\r\n";
        assert_eq!(read_output(0, out), Verdict::Clean);
    }

    #[test]
    fn threats_are_named() {
        let out = "Scan starting...\r\nScan finished.\r\nScanning C:\\d\\eicar.zip found 1 threats.\r\n\r\n\
<===========================LIST OF DETECTED THREATS==========================>\r\n\
----------------------------- Threat information ------------------------------\r\n\
Threat                  : Virus:DOS/EICAR_Test_File\r\n\
Resources               : 1 total\r\n\
    file                : C:\\d\\eicar.zip->eicar.com\r\n";
        assert_eq!(
            read_output(2, out),
            Verdict::Threats(vec!["Virus:DOS/EICAR_Test_File".into()])
        );
        // Exit code 2 without a name still is a threat.
        assert_eq!(read_output(2, "found 1 threats."), Verdict::Threats(vec![]));
    }

    #[test]
    fn a_failure_is_never_a_threat() {
        let off =
            "CmdTool: Failed with hr = 0x800106BA. Check C:\\x\\MpCmdRun.log for more information";
        let Verdict::Failed(why) = read_output(2, off) else {
            panic!("not a failure")
        };
        assert!(why.contains("turned off"), "{why}");
        let Verdict::Failed(why) = read_output(2, "CmdTool: Failed with hr = 0x80508023.") else {
            panic!("not a failure")
        };
        assert!(why.contains("0x80508023"), "{why}");
        assert!(matches!(read_output(5, ""), Verdict::Failed(_)));
    }

    #[test]
    fn the_newest_platform_folder_wins() {
        let mut v = [
            version_key("4.18.2207.7-0"),
            version_key("4.18.24090.11-0"),
            version_key("4.18.23110.3-0"),
        ];
        v.sort();
        assert_eq!(v[2], vec![4, 18, 24090, 11, 0]);
    }
}
