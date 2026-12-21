//! Mister Download Manager's MCP server (Model Context Protocol). An AI assistant (Claude, Cursor,
//! VS Code, …) starts it and, through it, lists the running app's downloads, adds new ones and
//! pauses, resumes or removes them. A thin bridge to the app's automation API
//! (docs/command-line.md): nothing here downloads by itself. Guide: docs/ai-assistants.md.

use std::sync::Arc;
use std::time::{Duration, Instant};

use mdm_ipc::api::{API_OFF as API_OFF_CODE, ErrorAnswer, ListAnswer, VideoChoice};
use mdm_ipc::api::{RecentActAnswer, SettingsChange};
use mdm_ipc::api::{VideoLookupAnswer, lookup};
use mdm_ipc::{Command, RecentAct, SendError, VideoLookup, VideoPick};
use rmcp::handler::server::{router::tool::ToolRouter, wrapper::Parameters};
use rmcp::{ServerHandler, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;

/// How a tool reaches the app: [`mdm_ipc::request`] in the program, a stand-in in tests.
pub type Ask = Arc<dyn Fn(&Command) -> Result<String, String> + Send + Sync>;

/// Downloads listed when the assistant doesn't say how many.
const DEFAULT_LIMIT: usize = 100;

const NOT_RUNNING: &str = "Mister Download Manager isn't running, and it couldn't be started in \
                           the background. Ask the user to start it, then try again.";
const API_OFF: &str = "Mister Download Manager's automation API is off. Ask the user to turn it \
                       on once with `misterdownloadmanager-cli api on` (it stays on), then try \
                       again.";

const INSTRUCTIONS: &str = "Controls Mister Download Manager, the download manager on this \
    computer. It works while the app's window is hidden in the notification area (system \
    tray); when the app isn't running, this server starts it there, its window hidden. \
    list_downloads shows its downloads with their ids (and optional id, status, category, \
    queue, or search filtering); pause_downloads, resume_downloads and remove_downloads act on \
    those ids; add_download adds a file's address (http, https, ftp, ftps or a magnet link); \
    download_video downloads a video or its sound from a web page (YouTube, Facebook, \
    Instagram, TikTok, X and the other sites yt-dlp knows), and look_up_video lists that page's \
    qualities first; download_videos downloads several videos at once (use it, not \
    download_video for each, when there are more than one); add_downloads adds many addresses at once (a list pasted by the user); \
    start_queue and stop_queue start and stop a download queue (the main queue by default, or \
    by name); scan_for_viruses has Microsoft Defender scan finished downloads (Windows); \
    open_download opens a finished file or shows it in its folder; redownload_downloads \
    downloads files again from the start; clear_completed takes finished downloads off the list \
    (files kept); get_settings and change_settings read and change the speed limits, \
    connections, virus scanning and a few other options; show_window brings up one of the \
    app's windows for the user. Listing and acting on downloads, stopping a queue, starting a \
    named queue, scanning and the settings need the app's automation API, which the user turns \
    on with `misterdownloadmanager-cli api on`. Sizes, free space and speeds are in bytes and \
    bytes per second; speed limits in KB per second.";

/// How long scan_for_viruses waits for Microsoft Defender before answering with how far it got.
const SCAN_WAIT: Duration = Duration::from_secs(50);

/// The windows show_window may open, by the name the app's `/show` takes.
const WINDOWS: [(&str, &str); 9] = [
    ("main", "main"),
    ("options", "options"),
    ("scheduler", "scheduler"),
    ("batch", "batch"),
    ("batch_from_clipboard", "batch-clipboard"),
    ("add_url", "addurl"),
    ("speed_limit", "speedlimit"),
    ("video_helpers", "video-helpers"),
    ("find", "find"),
];

const NOTHING_FOUND: &str = "Mister Download Manager found nothing to download on that page.";

/// How long a tool waits for a video's look-up before handing back its token to wait on (an
/// assistant gives a tool about a minute).
const LOOKUP_WAIT: Duration = Duration::from_secs(45);
/// How often a look-up is asked about meanwhile.
const LOOKUP_POLL: Duration = Duration::from_millis(300);
/// What a look-up answers while the app has no place for another.
const LOOKUPS_BUSY: &str = "Mister Download Manager is looking up other videos already; try \
                            again in a moment.";
/// How often a look-up asks for a place while the app has none.
const PLACE_POLL: Duration = Duration::from_secs(1);
/// MDM Plus: the most pages one download_videos takes. All are asked for at once; the app looks
/// up as many together as its options say, and the rest wait for a place.
const VIDEOS_MAX: usize = 50;

#[derive(Deserialize, JsonSchema, Default)]
pub struct ListArgs {
    /// Only the download with this id.
    pub id: Option<u64>,
    /// Only downloads with this status: Queued, Downloading, Stopped, Complete or Error.
    pub status: Option<String>,
    /// Only downloads whose file name or address contains this text (any case).
    pub search: Option<String>,
    /// Only downloads in this category (key in the app's categories: "General", "Compressed",
    /// "Documents", "Music", "Programs", "Video", or a custom category).
    pub category: Option<String>,
    /// Only downloads in this queue (the main queue by default, or by name).
    pub queue: Option<String>,
    /// At most this many, newest first (default 100).
    pub limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
pub struct AddArgs {
    /// The address: http, https, ftp or ftps, or a magnet link (the app then asks the user
    /// which of the torrent's files to take).
    pub url: String,
    /// The folder to save it in (default: the app's folder for that kind of file).
    pub folder: Option<String>,
    /// The file name to save it as (default: from the address or the server).
    pub file_name: Option<String>,
    /// A category for the download (key in the app's categories: "General", "Compressed",
    /// "Documents", "Music", "Programs", "Video", or a custom category; default: by file type).
    pub category: Option<String>,
    /// A queue by name: where the download waits (with `later`; default: main queue).
    pub queue: Option<String>,
    /// The checksum the finished file must have, as the command line's `--checksum` takes it
    /// (`sha256:…`, a bare hex value, …); the app refuses one it can't read.
    pub checksum: Option<String>,
    /// The page's address (Referer header), for links that need one or an expired link's renewal.
    pub referer: Option<String>,
    /// The User-Agent header to send with download requests.
    pub user_agent: Option<String>,
    /// A Cookie header to send with download requests (e.g. `session=xyz; uid=123`), for links
    /// that require authentication.
    #[serde(default, alias = "cookies")]
    pub cookie: Option<String>,
    /// true: do not save the download to the app's history or saved list.
    #[serde(default)]
    pub private: bool,
    /// true: only add it to the download queue, without starting it now.
    #[serde(default)]
    pub later: bool,
}

#[derive(Deserialize, JsonSchema, Default)]
pub struct LookUpArgs {
    /// The video's page (YouTube, Facebook, Instagram, TikTok, X, Vimeo, …).
    pub url: String,
}

#[derive(Deserialize, JsonSchema, Default)]
pub struct VideoArgs {
    /// The video's page (YouTube, Facebook, Instagram, TikTok, X, Vimeo, …). Not needed with
    /// `token`.
    pub url: Option<String>,
    /// Which quality: "best" (the default: the most pixels), "compatible" (the most pixels in
    /// an H.264/AAC MP4 that every editor, TV and phone plays), "audio" (the best sound only),
    /// "mp3" (the sound as MP3), or the most pixels high it may be ("1080", "720p").
    pub quality: Option<String>,
    /// A token from look_up_video (or from an earlier download_video still looking): goes on
    /// with that look-up instead of starting another.
    pub token: Option<String>,
    /// With `token`: the place in look_up_video's `choices` to download, instead of `quality`.
    pub choice: Option<usize>,
}

#[derive(Deserialize, JsonSchema, Default)]
pub struct VideosArgs {
    /// The videos' pages (YouTube, Facebook, Instagram, TikTok, X, Vimeo, …), up to 50.
    pub urls: Vec<String>,
    /// Which quality for all of them: "best" (the default), "compatible" (H.264/AAC MP4),
    /// "audio", "mp3", or the most pixels high they may be ("1080", "720p").
    pub quality: Option<String>,
}

#[derive(Deserialize, JsonSchema, Default)]
pub struct QueueArgs {
    /// The name of the download queue to start or stop (default: main queue).
    pub queue: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct IdsArgs {
    /// Download ids, from list_downloads.
    pub ids: Vec<u64>,
}

#[derive(Deserialize, JsonSchema)]
pub struct RemoveArgs {
    /// Download ids, from list_downloads. A running download must be paused first.
    pub ids: Vec<u64>,
    /// true: delete the downloaded files from the disk too; false (the default): keep them.
    #[serde(default)]
    pub delete_files: bool,
}

#[derive(Deserialize, JsonSchema)]
pub struct BatchArgs {
    /// The addresses: http, https, ftp, ftps or magnet links (up to 500).
    pub urls: Vec<String>,
    /// The folder to save them in (default: the app's folder for each kind of file).
    pub folder: Option<String>,
    /// A category for all of them (default: by each file's type).
    pub category: Option<String>,
    /// A queue by name: where they wait (with `later`; default: main queue).
    pub queue: Option<String>,
    /// The page's address (Referer header) to send with each.
    pub referer: Option<String>,
    /// true: only add them to the queue, without starting them now.
    #[serde(default)]
    pub later: bool,
}

#[derive(Deserialize, JsonSchema)]
pub struct ScanArgs {
    /// Download ids, from list_downloads: finished downloads.
    pub ids: Vec<u64>,
    /// false: answer at once, without waiting for Microsoft Defender (list_downloads' `scan`
    /// shows each outcome later); true (the default): wait for the outcome, up to about 50
    /// seconds.
    pub wait: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
pub struct OpenArgs {
    /// The download's id, from list_downloads: a finished one.
    pub id: u64,
    /// "file" (the default): open the file in its program; "folder": show it selected in its
    /// folder; "copy": put the file itself on the clipboard, to paste in a folder or a chat.
    pub what: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
pub struct WindowArgs {
    /// Which window: "main", "options", "scheduler", "batch" (Batch download),
    /// "batch_from_clipboard" (the links on the clipboard), "add_url", "speed_limit",
    /// "video_helpers" (yt-dlp, ffmpeg, gallery-dl) or "find".
    pub window: String,
}

#[derive(Deserialize, JsonSchema, Default)]
pub struct SettingsArgs {
    /// Turn the Speed Limiter on or off (every download at most speed_limit_kb).
    pub speed_limit_on: Option<bool>,
    /// The Speed Limiter's top speed for one download, KB per second (1 or more).
    pub speed_limit_kb: Option<u64>,
    /// Turn on or off one limit for all downloads together.
    pub global_limit_on: Option<bool>,
    /// That limit, KB per second (1 or more).
    pub global_limit_kb: Option<u64>,
    /// Connections a new download opens at most (1 to get_settings' max_connections_limit).
    pub max_connections: Option<u32>,
    /// Scan each download with Microsoft Defender when it finishes (Windows).
    pub scan_downloads: Option<bool>,
    /// Show the "Download complete" window when a download finishes.
    pub show_complete: Option<bool>,
    /// Start MDM when the user signs in to the computer.
    pub launch_on_startup: Option<bool>,
}

#[derive(Clone)]
pub struct Server {
    ask: Ask,
    tool_router: ToolRouter<Self>,
}

impl Server {
    pub fn new(ask: Ask) -> Self {
        Self {
            ask,
            tool_router: Self::tool_router(),
        }
    }

    /// The app's answer, or what went wrong in words the assistant can pass on. The channel
    /// blocks (up to a few seconds), so it runs off the async threads.
    async fn call(&self, mut cmd: Command) -> Result<String, String> {
        // MDM Plus: every download the assistant adds, starts or downloads again opens no
        // window of its own (no progress window, no Download complete: `Command::agent`).
        cmd.agent = true;
        let ask = self.ask.clone();
        let answer = tokio::task::spawn_blocking(move || ask(&cmd))
            .await
            .map_err(|e| e.to_string())?;
        explain(answer)
    }

    /// A video's look-up, started (`url`) or gone on with (`token`), waited on for up to
    /// [`LOOKUP_WAIT`]: ready, or why not in words the assistant can pass on.
    async fn look_up(
        &self,
        url: Option<&str>,
        token: Option<&str>,
    ) -> Result<VideoLookupAnswer, String> {
        self.look_up_until(url, token, Instant::now() + LOOKUP_WAIT)
            .await
    }

    /// [`Self::look_up`], waited on until `until`: for a place too, while the app looks up as
    /// many as it does at once.
    async fn look_up_until(
        &self,
        url: Option<&str>,
        token: Option<&str>,
        until: Instant,
    ) -> Result<VideoLookupAnswer, String> {
        let mut answer = match token {
            Some(token) => self.poll(token).await?,
            None => {
                let url = url.map(str::trim).unwrap_or_default();
                if !video_page(url) {
                    return Err(format!(
                        "{url:?} isn't a web page's address (http or https)."
                    ));
                }
                loop {
                    let answer = self
                        .call(Command {
                            video_lookup: Some(VideoLookup {
                                address: url.to_owned(),
                                ..Default::default()
                            }),
                            ..Default::default()
                        })
                        .await?;
                    let answer = read_lookup(&answer)?;
                    if answer.state != lookup::BUSY || Instant::now() >= until {
                        break answer;
                    }
                    tokio::time::sleep(PLACE_POLL).await;
                }
            }
        };
        while answer.state == lookup::PENDING && Instant::now() < until {
            tokio::time::sleep(LOOKUP_POLL).await;
            let Some(token) = answer.token.clone() else {
                break;
            };
            answer = self.poll(&token).await?;
        }
        lookup_outcome(answer)
    }

    async fn poll(&self, token: &str) -> Result<VideoLookupAnswer, String> {
        let answer = self
            .call(Command {
                video_poll: Some(token.to_owned()),
                ..Default::default()
            })
            .await?;
        read_lookup(&answer)
    }

    /// One of the browser popup's buttons on a download (`recent_act`): done, or why not in
    /// words. The outer error: the app didn't take it (not running, no answer); the inner one:
    /// it refused for this download.
    async fn recent(&self, act: &str, id: u64) -> Result<Result<(), String>, String> {
        let answer = self
            .call(Command {
                recent_act: Some(RecentAct {
                    act: act.into(),
                    id,
                }),
                ..Default::default()
            })
            .await?;
        let answer: RecentActAnswer =
            serde_json::from_str(&answer).map_err(|e| format!("unreadable answer: {e}"))?;
        if answer.done {
            return Ok(Ok(()));
        }
        Ok(Err(match answer.why.as_deref() {
            Some("gone") => format!("There is no download {id} (list_downloads shows them)."),
            Some("missing") => format!("Download {id}'s file isn't where it was saved any more."),
            Some("running") => format!("Download {id} is running: pause it first."),
            Some("cant") => format!("That can't be done with download {id} now."),
            Some("unsupported") => "This computer's system can't do that.".into(),
            _ => "The system refused it; try again.".into(),
        }))
    }

    async fn list(&self) -> Result<ListAnswer, String> {
        let answer = self
            .call(Command {
                query: Some("list".into()),
                ..Default::default()
            })
            .await?;
        serde_json::from_str(&answer).map_err(|e| format!("unreadable answer: {e}"))
    }

    async fn act(&self, action: &str, ids: Vec<u64>) -> Result<String, String> {
        if ids.is_empty() {
            return Err("No download ids given (list_downloads shows them).".into());
        }
        self.call(Command {
            action: Some(action.into()),
            ids,
            ..Default::default()
        })
        .await
    }
}

#[tool_router]
impl Server {
    #[tool(
        description = "Lists Mister Download Manager's downloads, newest first: id, file, url, \
                       path, status (Queued, Downloading, Stopped, Complete or Error), category, \
                       size and downloaded (bytes; size null while unknown), speed (bytes per \
                       second), when it was added and, for a failed one, why (error); with the \
                       total speed, free disk space (bytes, null when unknown), available \
                       queues and categories, and how many match.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_downloads(
        &self,
        Parameters(args): Parameters<ListArgs>,
    ) -> Result<String, String> {
        let answer = self
            .call(Command {
                query: Some("list".into()),
                ..Default::default()
            })
            .await?;
        filter_list(&answer, &args)
    }

    #[tool(
        description = "Adds a download to Mister Download Manager and starts it (or only queues \
                       it, with later). If the list already has the address, the app asks the \
                       user what to do.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = true
        )
    )]
    async fn add_download(&self, Parameters(args): Parameters<AddArgs>) -> Result<String, String> {
        let url = args.url.trim().to_owned();
        if !addable(&url) {
            return Err(format!(
                "{url:?} isn't an address Mister Download Manager downloads: it takes http, \
                 https, ftp and ftps addresses and magnet links."
            ));
        }
        let queue = args.queue.filter(|q| !q.trim().is_empty());
        let category = args.category.filter(|c| !c.trim().is_empty());
        self.call(Command {
            url: Some(url.clone()),
            dir: args.folder.filter(|d| !d.trim().is_empty()),
            name: args.file_name.filter(|n| !n.trim().is_empty()),
            category: category.clone(),
            queue: queue.clone(),
            checksum: args.checksum.filter(|c| !c.trim().is_empty()),
            referer: args.referer.filter(|r| !r.trim().is_empty()),
            user_agent: args.user_agent.filter(|u| !u.trim().is_empty()),
            cookies: args.cookie.filter(|c| !c.trim().is_empty()),
            later: args.later,
            private: args.private,
            silent: true,
            ..Default::default()
        })
        .await?;
        Ok(if args.later {
            match queue {
                Some(q) => {
                    format!("Added {url} to queue \"{q}\" (not started). list_downloads shows it.")
                }
                None => {
                    format!("Added {url} to the main queue (not started). list_downloads shows it.")
                }
            }
        } else {
            format!("Added {url} and started it. list_downloads shows its progress.")
        })
    }

    #[tool(
        description = "Looks a web page's video up (YouTube, Facebook, Instagram, TikTok, X and \
                       the other sites yt-dlp knows) and lists what can be downloaded from it: \
                       its title, a token, and its choices (label, ext, size in bytes, height, \
                       fps, codec, audio for sound only, compatible for an H.264/AAC MP4). \
                       download_video takes the token and a choice's place in the list. A \
                       look-up can take a while: if it isn't done in time, the answer is \
                       {\"state\": \"pending\", \"token\"}; call download_video or this again \
                       with that token.",
        annotations(read_only_hint = true, open_world_hint = true)
    )]
    async fn look_up_video(
        &self,
        Parameters(args): Parameters<LookUpArgs>,
    ) -> Result<String, String> {
        let answer = self.look_up(Some(&args.url), None).await?;
        Ok(lookup_summary(&answer))
    }

    #[tool(
        description = "Downloads a video, or only its sound, from a web page (YouTube, Facebook, \
                       Instagram, TikTok, X and the other sites yt-dlp knows) into Mister \
                       Download Manager's Video folder (Music for sound only), with no window \
                       shown: give the page's url and a quality (best, compatible, audio, mp3, \
                       or a height such as 720), or a token and choice from look_up_video. If \
                       the look-up isn't done in time, the answer is {\"state\": \"pending\", \
                       \"token\"}: call again with that token. A playlist or channel page has \
                       to be chosen from in the app's window.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = true
        )
    )]
    async fn download_video(
        &self,
        Parameters(args): Parameters<VideoArgs>,
    ) -> Result<String, String> {
        let token = args
            .token
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty());
        if token.is_none() && args.url.as_deref().is_none_or(|u| u.trim().is_empty()) {
            return Err("Give the video page's url (or a token from look_up_video).".into());
        }
        let answer = self.look_up(args.url.as_deref(), token).await?;
        if answer.state == lookup::PENDING {
            return Ok(lookup_summary(&answer));
        }
        self.pick(&answer, args.choice, args.quality.as_deref())
            .await
    }

    #[tool(
        description = "Downloads several videos, or only their sound, from their web pages at \
                       once (YouTube, Facebook, Instagram, TikTok, X and the other sites yt-dlp \
                       knows), one quality for all, with no window shown. Much faster than \
                       download_video for each: the pages are looked up side by side. Answers \
                       {\"added\": [{\"url\", \"what\"}], \"failed\": [{\"url\", \"why\"}], \
                       \"pending\": [{\"url\", \"token\"}], \"not_started\": [urls]}: call \
                       download_video with each pending token, and this again with the \
                       not_started ones.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = true
        )
    )]
    async fn download_videos(
        &self,
        Parameters(args): Parameters<VideosArgs>,
    ) -> Result<String, String> {
        let mut urls: Vec<String> = Vec::new();
        for u in args.urls.iter().map(|u| u.trim()) {
            if !u.is_empty() && !urls.iter().any(|x| x == u) {
                urls.push(u.to_owned());
            }
        }
        if urls.is_empty() {
            return Err("No video pages given.".into());
        }
        if urls.len() > VIDEOS_MAX {
            return Err(format!(
                "{} videos are too many at once: give {VIDEOS_MAX} or fewer.",
                urls.len()
            ));
        }
        let until = Instant::now() + LOOKUP_WAIT;
        let mut jobs = Vec::new();
        for url in urls {
            let (server, page, quality) = (self.clone(), url.clone(), args.quality.clone());
            let job = tokio::spawn(async move {
                match server.look_up_until(Some(&page), None, until).await {
                    Ok(a) if a.state == lookup::PENDING => {
                        One::Pending(a.token.unwrap_or_default())
                    }
                    Ok(a) => match server.pick(&a, None, quality.as_deref()).await {
                        Ok(what) => One::Added(what),
                        Err(why) => One::Failed(why),
                    },
                    Err(why) if why == LOOKUPS_BUSY => One::NotStarted,
                    Err(why) => One::Failed(why),
                }
            });
            jobs.push((url, job));
        }
        let (mut added, mut failed) = (Vec::new(), Vec::new());
        let (mut pending, mut not_started) = (Vec::new(), Vec::new());
        for (url, job) in jobs {
            match job.await.unwrap_or_else(|e| One::Failed(e.to_string())) {
                One::Added(what) => added.push(serde_json::json!({ "url": url, "what": what })),
                One::Failed(why) => failed.push(serde_json::json!({ "url": url, "why": why })),
                One::Pending(token) => {
                    pending.push(serde_json::json!({ "url": url, "token": token }));
                }
                One::NotStarted => not_started.push(url),
            }
        }
        Ok(serde_json::json!({
            "added": added,
            "failed": failed,
            "pending": pending,
            "not_started": not_started,
        })
        .to_string())
    }

    /// Downloads the video looked up (`answer`, ready): its `choice`, or the one that fits
    /// `quality`. What became of it, in words the assistant can pass on.
    async fn pick(
        &self,
        answer: &VideoLookupAnswer,
        choice: Option<usize>,
        quality: Option<&str>,
    ) -> Result<String, String> {
        let choice = match choice {
            Some(i) if i < answer.choices.len() => i,
            Some(i) => {
                return Err(format!(
                    "There is no choice {i}: the page has {} (0 to {}).",
                    answer.choices.len(),
                    answer.choices.len().saturating_sub(1)
                ));
            }
            None => pick_choice(&answer.choices, quality)?,
        };
        let token = answer.token.clone().unwrap_or_default();
        let picked = self
            .call(Command {
                video_pick: Some(VideoPick {
                    token,
                    choice,
                    ..Default::default()
                }),
                // No Download video window: added as Options say (started, or queued).
                silent: true,
                ..Default::default()
            })
            .await?;
        let picked = read_lookup(&picked)?;
        let what = format!(
            "{} ({})",
            answer.title.as_deref().unwrap_or("the video"),
            answer.choices[choice].label
        );
        match picked.state.as_str() {
            lookup::STARTED => Ok(format!(
                "Downloading {what}. list_downloads shows its progress."
            )),
            lookup::QUEUED => Ok(format!(
                "Added {what} to the main queue (the app's options say to only queue \
                 downloads). start_queue starts it."
            )),
            lookup::SENT => Ok(format!(
                "Mister Download Manager took {what}; it is in the list already in that \
                 quality, so the app did as its options say for a duplicate (it may be asking \
                 the user in its window)."
            )),
            lookup::BUSY => Err(
                "Mister Download Manager's Download video window is open: ask the user to \
                 close it, then try again."
                    .into(),
            ),
            _ => Err(use_window(answer)),
        }
    }

    #[tool(
        description = "Pauses running downloads by id. Answers {\"done\": [ids], \"skipped\": \
                       [{\"id\", \"why\"}]}.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn pause_downloads(
        &self,
        Parameters(args): Parameters<IdsArgs>,
    ) -> Result<String, String> {
        self.act("pause", args.ids).await
    }

    #[tool(
        description = "Starts or resumes stopped, queued or failed downloads by id. Answers \
                       {\"done\": [ids], \"skipped\": [{\"id\", \"why\"}]}.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn resume_downloads(
        &self,
        Parameters(args): Parameters<IdsArgs>,
    ) -> Result<String, String> {
        self.act("start", args.ids).await
    }

    #[tool(
        description = "Removes downloads from Mister Download Manager's list by id, keeping \
                       their files, or deleting them from the disk too with delete_files. A \
                       running download must be paused first. Answers {\"done\": [ids], \
                       \"skipped\": [{\"id\", \"why\"}]}.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    async fn remove_downloads(
        &self,
        Parameters(args): Parameters<RemoveArgs>,
    ) -> Result<String, String> {
        let action = if args.delete_files {
            "delete"
        } else {
            "remove"
        };
        self.act(action, args.ids).await
    }

    #[tool(
        description = "Starts Mister Download Manager's download queue (starts the main queue \
                       if omitted, or a queue by name).",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn start_queue(&self, Parameters(args): Parameters<QueueArgs>) -> Result<String, String> {
        let queue = args.queue.filter(|q| !q.trim().is_empty());
        match queue {
            Some(ref q) => {
                self.call(Command {
                    action: Some("start_queue".into()),
                    queue: Some(q.clone()),
                    ..Default::default()
                })
                .await?;
                Ok(format!("Started download queue \"{q}\"."))
            }
            None => {
                self.call(Command {
                    start_queue: true,
                    ..Default::default()
                })
                .await?;
                Ok("Started the main download queue.".into())
            }
        }
    }

    #[tool(
        description = "Stops Mister Download Manager's download queue (stops the main queue \
                       if omitted, or a queue by name).",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn stop_queue(&self, Parameters(args): Parameters<QueueArgs>) -> Result<String, String> {
        let queue = args.queue.filter(|q| !q.trim().is_empty());
        self.call(Command {
            action: Some("stop_queue".into()),
            queue: queue.clone(),
            ..Default::default()
        })
        .await?;
        Ok(match queue {
            Some(q) => format!("Stopped download queue \"{q}\"."),
            None => "Stopped the main download queue.".into(),
        })
    }

    #[tool(
        description = "Adds many addresses to Mister Download Manager at once (a list of \
                       links the user pasted, every file of a page), each started or, with \
                       later, only queued; with one folder, category and queue for all. \
                       Answers which were added and which weren't and why.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = true
        )
    )]
    async fn add_downloads(
        &self,
        Parameters(args): Parameters<BatchArgs>,
    ) -> Result<String, String> {
        let mut urls: Vec<String> = Vec::new();
        for u in &args.urls {
            let u = u.trim();
            if !u.is_empty() && !urls.iter().any(|x| x == u) {
                urls.push(u.to_owned());
            }
        }
        if urls.is_empty() {
            return Err("No addresses given.".into());
        }
        if urls.len() > 500 {
            return Err(format!(
                "{} addresses are too many at once: give 500 or fewer.",
                urls.len()
            ));
        }
        let some = |v: &Option<String>| v.clone().filter(|x| !x.trim().is_empty());
        let mut added = Vec::new();
        let mut refused = Vec::new();
        for url in urls {
            if !addable(&url) {
                refused.push(
                    serde_json::json!({ "url": url, "why": "not http, https, ftp, \
                    ftps or a magnet link" }),
                );
                continue;
            }
            let sent = self
                .call(Command {
                    url: Some(url.clone()),
                    dir: some(&args.folder),
                    category: some(&args.category),
                    queue: some(&args.queue),
                    referer: some(&args.referer),
                    later: args.later,
                    silent: true,
                    ..Default::default()
                })
                .await;
            match sent {
                Ok(_) => added.push(url),
                // The app gone: the rest would fail the same way.
                Err(why) if added.is_empty() && refused.is_empty() => return Err(why),
                Err(why) => refused.push(serde_json::json!({ "url": url, "why": why })),
            }
        }
        Ok(serde_json::json!({
            "added": added,
            "not_added": refused,
            "started": !args.later,
        })
        .to_string())
    }

    #[tool(
        description = "Has Microsoft Defender (Windows' antivirus) scan finished downloads by \
                       id. Answers each one's outcome: clean, threats: <names>, not scanned: \
                       <why>, or scanning when it took longer than the wait (list_downloads' \
                       scan shows it later). When Defender finds a threat, MDM asks the user in \
                       its window whether to delete the file; never delete it yourself unless \
                       the user asks.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn scan_for_viruses(
        &self,
        Parameters(args): Parameters<ScanArgs>,
    ) -> Result<String, String> {
        let answer = self.act("scan", args.ids.clone()).await?;
        let act: mdm_ipc::api::ActAnswer =
            serde_json::from_str(&answer).map_err(|e| format!("unreadable answer: {e}"))?;
        if !args.wait.unwrap_or(true) || act.done.is_empty() {
            return Ok(answer);
        }
        let started = Instant::now();
        let outcomes = loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let list = self.list().await?;
            let outcomes: Vec<(u64, String)> = act
                .done
                .iter()
                .map(|id| {
                    let scan = list
                        .downloads
                        .iter()
                        .find(|d| d.id == *id)
                        .and_then(|d| d.scan.clone())
                        .unwrap_or_else(|| "scanning".into());
                    (*id, scan)
                })
                .collect();
            if outcomes.iter().all(|(_, s)| s != "scanning") || started.elapsed() >= SCAN_WAIT {
                break outcomes;
            }
        };
        let scanned: Vec<serde_json::Value> = outcomes
            .into_iter()
            .map(|(id, scan)| serde_json::json!({ "id": id, "scan": scan }))
            .collect();
        Ok(serde_json::json!({ "scanned": scanned, "skipped": act.skipped }).to_string())
    }

    #[tool(
        description = "Opens a finished download's file in its program, shows it selected in \
                       its folder (what: folder), or puts the file on the clipboard (what: \
                       copy), on the user's screen.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            open_world_hint = false
        )
    )]
    async fn open_download(
        &self,
        Parameters(args): Parameters<OpenArgs>,
    ) -> Result<String, String> {
        let (act, done) = match args.what.as_deref().map(str::trim).unwrap_or("file") {
            "" | "file" | "open" => ("open", "Opened"),
            "folder" => ("folder", "Showed in its folder"),
            "copy" | "copy-file" => ("copy-file", "Copied to the clipboard"),
            other => {
                return Err(format!(
                    "what is \"file\", \"folder\" or \"copy\", not {other:?}."
                ));
            }
        };
        self.recent(act, args.id).await??;
        Ok(format!("{done}: download {}.", args.id))
    }

    #[tool(
        description = "Downloads files again from the start, by id (a damaged or deleted \
                       file). Not for a running download, nor a video (add_download or \
                       download_video it again).",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            open_world_hint = true
        )
    )]
    async fn redownload_downloads(
        &self,
        Parameters(args): Parameters<IdsArgs>,
    ) -> Result<String, String> {
        if args.ids.is_empty() {
            return Err("No download ids given (list_downloads shows them).".into());
        }
        let mut done = Vec::new();
        let mut skipped = Vec::new();
        for id in args.ids {
            match self.recent("redownload", id).await? {
                Ok(()) => done.push(id),
                Err(why) => skipped.push(serde_json::json!({ "id": id, "why": why })),
            }
        }
        Ok(serde_json::json!({ "done": done, "skipped": skipped }).to_string())
    }

    #[tool(
        description = "Takes every finished download off Mister Download Manager's list, \
                       keeping their files.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn clear_completed(&self) -> Result<String, String> {
        self.recent("clear-done", 0).await??;
        Ok("Took the finished downloads off the list; their files are kept.".into())
    }

    #[tool(
        description = "Reads Mister Download Manager's settings that change_settings changes \
                       (Speed Limiter, the limit for all downloads, connections, virus scanning, \
                       Download complete window, starting with the computer) and the folder \
                       each category's downloads are saved to.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_settings(&self) -> Result<String, String> {
        self.call(Command {
            query: Some("settings".into()),
            ..Default::default()
        })
        .await
    }

    #[tool(
        description = "Changes some of Mister Download Manager's settings; those left out stay \
                       as they are. Speeds are in KB per second. Answers the settings as they \
                       are then. Other options are changed by the user in the app (show_window \
                       options).",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn change_settings(
        &self,
        Parameters(a): Parameters<SettingsArgs>,
    ) -> Result<String, String> {
        let change = SettingsChange {
            speed_limit_on: a.speed_limit_on,
            speed_limit_kb: a.speed_limit_kb,
            global_limit_on: a.global_limit_on,
            global_limit_kb: a.global_limit_kb,
            max_connections: a.max_connections,
            scan_downloads: a.scan_downloads,
            show_complete: a.show_complete,
            launch_on_startup: a.launch_on_startup,
        };
        if change == SettingsChange::default() {
            return Err("No setting given to change (get_settings shows them).".into());
        }
        self.call(Command {
            settings: Some(change),
            ..Default::default()
        })
        .await
    }

    #[tool(
        description = "Brings up one of Mister Download Manager's windows on the user's \
                       screen, for something the user does there: main, options, scheduler, \
                       batch, batch_from_clipboard, add_url, speed_limit, video_helpers or \
                       find.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn show_window(
        &self,
        Parameters(args): Parameters<WindowArgs>,
    ) -> Result<String, String> {
        let asked = args
            .window
            .trim()
            .to_ascii_lowercase()
            .replace([' ', '-'], "_");
        let Some((name, show)) = WINDOWS.iter().find(|(n, _)| *n == asked) else {
            let names: Vec<&str> = WINDOWS.iter().map(|(n, _)| *n).collect();
            return Err(format!("window is one of {}.", names.join(", ")));
        };
        self.call(Command {
            show: Some((*show).into()),
            ..Default::default()
        })
        .await?;
        Ok(format!(
            "Brought up Mister Download Manager's {name} window."
        ))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Server {
    fn get_info(&self) -> rmcp::model::ServerConfig {
        rmcp::model::ServerConfig::new(
            rmcp::model::ServerCapabilities::builder()
                .enable_tools()
                .build(),
        )
        .with_server_info(rmcp::model::Implementation::new(
            "misterdownloadmanager",
            env!("CARGO_PKG_VERSION"),
        ))
        .with_instructions(INSTRUCTIONS)
    }
}

/// The app's answer read: a channel failure, a timeout, a refusal or an `{"error"}` become the
/// tool's error.
fn explain(answer: Result<String, String>) -> Result<String, String> {
    let answer = answer.map_err(|e| format!("{NOT_RUNNING} ({e})"))?;
    match answer.as_str() {
        "timeout" => {
            return Err(
                "Mister Download Manager didn't answer in time (a dialog may be open \
                        in it); try again."
                    .into(),
            );
        }
        "denied" => {
            return Err(
                "Mister Download Manager refused the request: its channel file \
                        (ipc.json) is from another start. Ask the user to restart the app."
                    .into(),
            );
        }
        "gone" => {
            return Err(
                "Mister Download Manager is closing; try again once it has started.".into(),
            );
        }
        // The channel itself, not an answer: more connections than it takes at once, or a
        // request over its line limit. Neither is a success.
        "busy" => {
            return Err("Mister Download Manager is busy with other requests; try again.".into());
        }
        "too-large" => {
            return Err("Mister Download Manager didn't take the request: it is too large.".into());
        }
        _ => {}
    }
    if let Ok(e) = serde_json::from_str::<ErrorAnswer>(&answer) {
        return Err(if e.code.as_deref() == Some(API_OFF_CODE) {
            API_OFF.into()
        } else {
            format!("Mister Download Manager: {}", e.error)
        });
    }
    Ok(answer)
}

/// The program's way to the app: `ask` the running app; when none runs, `start` one (in the
/// background, its window hidden), wait until it answers a question (an app still starting can
/// take a connection before it answers on it), for up to `wait` or until the app started quits
/// (a second copy hands over and quits too, so not at once), then ask it. A request that reached
/// no app was never taken; the request itself is sent to an app that answers, once.
pub fn ask_or_start(
    cmd: &Command,
    ask: &dyn Fn(&Command) -> Result<String, SendError>,
    start: &dyn Fn() -> Result<Option<std::process::Child>, String>,
    wait: Duration,
    pause: Duration,
) -> Result<String, String> {
    let mut child = match ask(cmd) {
        Ok(answer) => return Ok(answer),
        Err(SendError::Refused(e)) => return Err(e),
        Err(SendError::NotRunning(e)) => start().map_err(|why| format!("{e}; {why}"))?,
    };
    // A question any app answers, with the automation API on or off (an error then).
    let probe = Command {
        query: Some("ready".into()),
        ..Default::default()
    };
    let started = Instant::now();
    loop {
        std::thread::sleep(pause);
        let why = match ask(&probe) {
            Ok(answer) if !matches!(answer.as_str(), "timeout" | "gone" | "busy") => {
                return ask(cmd).map_err(|e| e.to_string());
            }
            Ok(answer) => answer,
            Err(e) => e.to_string(),
        };
        if started.elapsed() >= wait {
            return Err(format!(
                "started it, but it didn't answer within {} s ({why})",
                wait.as_secs()
            ));
        }
        if started.elapsed() > wait / 4
            && let Some(c) = child.as_mut()
            && let Ok(Some(status)) = c.try_wait()
        {
            return Err(format!(
                "started it, but it quit ({status}); its log (logs/mdm.log in its data folder) \
                 says why"
            ));
        }
    }
}

/// An address yt-dlp can look a video up at.
fn video_page(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
}

/// What became of one of download_videos' pages.
enum One {
    Added(String),
    Failed(String),
    /// Still looked up when the time was over: its token.
    Pending(String),
    /// Its turn didn't come in time.
    NotStarted,
}

/// The quality menu's answer read, its labels without the marks that keep them apart in a
/// right-to-left menu (U+2066 to U+2069), which an assistant would only repeat.
fn read_lookup(answer: &str) -> Result<VideoLookupAnswer, String> {
    let mut answer: VideoLookupAnswer =
        serde_json::from_str(answer).map_err(|e| format!("unreadable answer: {e}"))?;
    for c in &mut answer.choices {
        c.label
            .retain(|ch| !('\u{2066}'..='\u{2069}').contains(&ch));
    }
    Ok(answer)
}

/// A look-up that is ready (or still pending, to wait on with its token), or what became of it.
fn lookup_outcome(answer: VideoLookupAnswer) -> Result<VideoLookupAnswer, String> {
    match answer.state.as_str() {
        lookup::READY if !answer.choices.is_empty() => Ok(answer),
        lookup::PENDING => Ok(answer),
        lookup::READY => Err(NOTHING_FOUND.into()),
        lookup::FAILED => Err(match answer.reason.as_deref() {
            Some(lookup::NO_YTDLP) => "Mister Download Manager's video helper (yt-dlp) isn't \
                installed: ask the user to install it in the app (Options → Video, or the \
                Download video window offers it)."
                .into(),
            Some(lookup::NO_CHOICES) => {
                let mut s = String::from(NOTHING_FOUND);
                if let Some(n) = &answer.notice {
                    s.push_str(&format!(" {}", n.text));
                }
                s
            }
            _ => format!(
                "Mister Download Manager couldn't look the video up: {}",
                answer.message.as_deref().unwrap_or("yt-dlp failed")
            ),
        }),
        lookup::LIST => Err(
            "That page is a playlist or a channel: its videos are chosen in \
            Mister Download Manager's window (ask the user), or give the address of one video."
                .into(),
        ),
        lookup::BUSY => Err(LOOKUPS_BUSY.into()),
        lookup::OFF => Err(
            "Mister Download Manager's video downloads are turned off for \
            that site (Options → Video's site rules)."
                .into(),
        ),
        lookup::GONE => Err(
            "That look-up is no longer there (a token lasts 10 minutes): look \
            the video up again."
                .into(),
        ),
        _ => Err(use_window(&answer)),
    }
}

/// Why the app sent the video to its window: run without one, or an address only the window
/// takes.
fn use_window(_answer: &VideoLookupAnswer) -> String {
    "Mister Download Manager can't download that video without its window: it runs without \
     one (--headless), or the address needs the Download video window (a Google Drive file). \
     Use the app as installed on the desktop (it may stay in the notification area), or ask \
     the user to download it there."
        .into()
}

/// What the assistant is told of a look-up: its state, token, title, notice and choices, each
/// with its place in the list.
fn lookup_summary(answer: &VideoLookupAnswer) -> String {
    let choices: Vec<serde_json::Value> = answer
        .choices
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let mut v = serde_json::to_value(c).unwrap_or_default();
            v["choice"] = i.into();
            v
        })
        .collect();
    let mut obj = serde_json::json!({ "state": answer.state, "token": answer.token });
    if let Some(title) = &answer.title {
        obj["title"] = title.clone().into();
    }
    if let Some(n) = &answer.notice {
        obj["notice"] = n.text.clone().into();
    }
    if !choices.is_empty() {
        obj["choices"] = choices.into();
    }
    obj.to_string()
}

/// The place in `choices` that fits `quality` ([`VideoArgs::quality`]).
fn pick_choice(choices: &[VideoChoice], quality: Option<&str>) -> Result<usize, String> {
    let q = quality
        .map(|q| q.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let indexed = || choices.iter().enumerate();
    let videos = || indexed().filter(|(_, c)| !c.audio);
    let sounds = || indexed().filter(|(_, c)| c.audio);
    // The most pixels; on a tie the compatible one, then the first listed (the app's order).
    let tallest = |it: &mut dyn Iterator<Item = (usize, &VideoChoice)>| {
        it.fold(None::<(usize, &VideoChoice)>, |best, (i, c)| match best {
            Some((_, b)) if (b.height, b.compatible) >= (c.height, c.compatible) => best,
            _ => Some((i, c)),
        })
        .map(|(i, _)| i)
    };
    // The best sound: as the site sends it first, then the most kbit/s.
    let loudest = |it: &mut dyn Iterator<Item = (usize, &VideoChoice)>| {
        it.fold(None::<(usize, &VideoChoice)>, |best, (i, c)| match best {
            Some((_, b)) if (b.original, b.kbps) >= (c.original, c.kbps) => best,
            _ => Some((i, c)),
        })
        .map(|(i, _)| i)
    };
    let found = match q.as_str() {
        "" | "best" | "video" => tallest(&mut videos()),
        "compatible" | "mp4" => {
            tallest(&mut videos().filter(|(_, c)| c.compatible)).or(tallest(&mut videos()))
        }
        "audio" | "sound" => loudest(&mut sounds()),
        "mp3" | "m4a" | "opus" | "flac" => loudest(&mut sounds().filter(|(_, c)| c.ext == q)),
        _ => {
            let Some(max) = q.trim_end_matches('p').parse::<u32>().ok() else {
                return Err(format!(
                    "Unknown quality {q:?}: use best, compatible, audio, mp3, or a height such \
                     as 720."
                ));
            };
            tallest(&mut videos().filter(|(_, c)| c.height.is_some_and(|h| h <= max))).or_else(
                // None that low: the lowest there is.
                || {
                    videos()
                        .min_by_key(|(_, c)| c.height.unwrap_or(u32::MAX))
                        .map(|(i, _)| i)
                },
            )
        }
    };
    // A page with only sound, or only a file of no known height: what there is.
    found
        .or_else(|| {
            (q.is_empty() || q == "best")
                .then(|| tallest(&mut indexed()))
                .flatten()
        })
        .ok_or_else(|| format!("The page has no choice for {q:?}; look_up_video lists them."))
}

/// What the app adds (`mdm_engine::supported`, and magnet links for Add torrent).
fn addable(url: &str) -> bool {
    if url
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("magnet:"))
    {
        return true;
    }
    url::Url::parse(url)
        .is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "ftp" | "ftps") && u.has_host())
}

/// The list answer cut to what was asked for, newest (highest id) first, with how many match.
fn filter_list(answer: &str, args: &ListArgs) -> Result<String, String> {
    let list: ListAnswer =
        serde_json::from_str(answer).map_err(|e| format!("unreadable answer: {e}"))?;
    let filter = mdm_ipc::api::ListFilter {
        id: args.id,
        status: args.status.as_deref(),
        search: args.search.as_deref(),
        category: args.category.as_deref(),
        queue: args.queue.as_deref(),
        limit: None,
    };
    let filtered = list.filtered(&filter).map_err(|e| e.to_string())?;
    let matching = filtered.downloads.len();
    let mut downloads = filtered.downloads;
    downloads.truncate(args.limit.unwrap_or(DEFAULT_LIMIT));
    let mut obj = serde_json::json!({
        "downloads": downloads,
        "matching": matching,
        "speed": filtered.speed,
        "free": filtered.free,
    });
    if !filtered.queues.is_empty() {
        obj["queues"] = serde_json::to_value(&filtered.queues).unwrap_or_default();
    }
    if !filtered.categories.is_empty() {
        obj["categories"] = serde_json::to_value(&filtered.categories).unwrap_or_default();
    }
    Ok(obj.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// MDM Plus: download_videos looks its pages up side by side, waits for a place while the
    /// app is busy, and answers for each page: added, or why not.
    #[test]
    fn several_videos_are_looked_up_side_by_side() {
        use std::collections::HashMap;
        use std::sync::Mutex;
        // An app with two places; each look-up takes 600 ms.
        // Each look-up's start, the most at once, and how often it was busy.
        type Seen = (HashMap<String, Instant>, usize, usize);
        let state: Arc<Mutex<Seen>> = Arc::default();
        let app = state.clone();
        let ask: Ask = Arc::new(move |cmd: &Command| {
            assert!(cmd.agent);
            let mut s = app.lock().unwrap();
            let took = Duration::from_millis(600);
            if let Some(l) = &cmd.video_lookup {
                let running = s.0.values().filter(|t| t.elapsed() < took).count();
                if running >= 2 {
                    s.2 += 1;
                    return Ok(r#"{"state":"busy"}"#.into());
                }
                s.0.insert(l.address.clone(), Instant::now());
                s.1 = s.1.max(running + 1);
                return Ok(serde_json::json!({"state":"pending","token":l.address}).to_string());
            }
            if let Some(token) = &cmd.video_poll {
                if s.0[token].elapsed() < took {
                    return Ok(serde_json::json!({"state":"pending","token":token}).to_string());
                }
                if token.ends_with("bad") {
                    return Ok(r#"{"state":"failed","message":"private video"}"#.into());
                }
                return Ok(
                    serde_json::json!({"state":"ready","token":token,"title":token,
                    "choices":[{"label":"1080p","ext":"mp4","height":1080,"audio":false}]})
                    .to_string(),
                );
            }
            assert!(cmd.video_pick.is_some() && cmd.silent);
            Ok(r#"{"state":"started"}"#.into())
        });
        let rt = tokio::runtime::Runtime::new().unwrap();
        let page = |n: &str| format!("https://videos.test/{n}");
        let urls = vec![page("1"), page("2"), page("bad"), page("3"), page("1")];
        let answer = rt
            .block_on(Server::new(ask).download_videos(Parameters(VideosArgs {
                urls,
                quality: None,
            })))
            .unwrap();
        let v: Value = serde_json::from_str(&answer).unwrap();
        let added: Vec<&str> = v["added"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["url"].as_str().unwrap())
            .collect();
        assert_eq!(added, [page("1"), page("2"), page("3")], "{answer}");
        assert_eq!(v["failed"][0]["url"], page("bad").as_str());
        assert!(v["failed"][0]["why"].as_str().unwrap().contains("private"));
        assert!(v["pending"].as_array().unwrap().is_empty());
        assert!(v["not_started"].as_array().unwrap().is_empty());
        let s = state.lock().unwrap();
        assert_eq!(s.1, 2, "side by side");
        assert!(s.2 > 0, "waited for a place");
        assert_eq!(s.0.len(), 4, "a page given twice is looked up once");
    }

    const LIST: &str = r#"{"downloads":[
        {"id":1,"file":"ubuntu.iso","url":"https://releases.ubuntu.com/ubuntu.iso","status":"Complete","path":"/downloads/f","size":100,"downloaded":50,"speed":0,"added":null,"category":"Programs"},
        {"id":2,"file":"7z.exe","url":"https://www.7-zip.org/a/7z.exe","status":"Downloading","path":"/downloads/f","size":100,"downloaded":50,"speed":0,"added":null,"category":"Compressed"},
        {"id":3,"file":"report.pdf","url":"https://example.com/report.pdf","status":"Stopped","path":"/downloads/f","size":100,"downloaded":50,"speed":0,"added":null,"category":"Documents"}
    ],"speed":1234,"free":50000000000,"queues":[{"name":"Main","running":true,"ids":[1,2]},{"name":"Night","running":false,"ids":[3]}],"categories":[{"key":"Programs","name":"Programs"},{"key":"Compressed","name":"Compressed"},{"key":"Documents","name":"Documents"}]}"#;

    fn ids(answer: &str) -> Vec<u64> {
        let v: Value = serde_json::from_str(answer).unwrap();
        v["downloads"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["id"].as_u64().unwrap())
            .collect()
    }

    #[test]
    fn lists_newest_first_filtered_and_cut() {
        let all = filter_list(LIST, &ListArgs::default()).unwrap();
        assert_eq!(ids(&all), [3, 2, 1]);
        assert!(
            all.contains(r#""matching":3"#)
                && all.contains(r#""speed":1234"#)
                && all.contains(r#""free":50000000000"#)
        );
        let args = ListArgs {
            id: Some(2),
            ..Default::default()
        };
        assert_eq!(ids(&filter_list(LIST, &args).unwrap()), [2]);
        let args = ListArgs {
            status: Some("downloading".into()),
            ..Default::default()
        };
        assert_eq!(ids(&filter_list(LIST, &args).unwrap()), [2]);
        let args = ListArgs {
            search: Some("UBUNTU".into()),
            ..Default::default()
        };
        assert_eq!(ids(&filter_list(LIST, &args).unwrap()), [1]);
        let args = ListArgs {
            category: Some("compressed".into()),
            ..Default::default()
        };
        assert_eq!(ids(&filter_list(LIST, &args).unwrap()), [2]);
        let args = ListArgs {
            queue: Some("night".into()),
            ..Default::default()
        };
        assert_eq!(ids(&filter_list(LIST, &args).unwrap()), [3]);
        let args = ListArgs {
            queue: Some("missing".into()),
            ..Default::default()
        };
        assert!(
            filter_list(LIST, &args)
                .unwrap_err()
                .contains("Unknown queue")
        );
        let args = ListArgs {
            limit: Some(1),
            ..Default::default()
        };
        let one = filter_list(LIST, &args).unwrap();
        assert_eq!(ids(&one), [3]);
        assert!(one.contains(r#""matching":3"#));
        let args = ListArgs {
            status: Some("paused".into()),
            ..Default::default()
        };
        assert!(
            filter_list(LIST, &args)
                .unwrap_err()
                .contains("Unknown status")
        );
    }

    #[test]
    fn explains_what_went_wrong() {
        assert!(
            explain(Err("refused".into()))
                .unwrap_err()
                .starts_with(NOT_RUNNING)
        );
        assert!(
            explain(Ok("timeout".into()))
                .unwrap_err()
                .contains("in time")
        );
        assert!(
            explain(Ok("denied".into()))
                .unwrap_err()
                .contains("restart")
        );
        assert!(explain(Ok("gone".into())).unwrap_err().contains("closing"));
        let off = r#"{"error":"the automation API is off","code":"api-off"}"#;
        assert_eq!(explain(Ok(off.into())).unwrap_err(), API_OFF);
        let other = r#"{"error":"unknown action \"x\""}"#;
        assert!(
            explain(Ok(other.into()))
                .unwrap_err()
                .contains("unknown action")
        );
        assert_eq!(explain(Ok("ok".into())).unwrap(), "ok");
    }

    #[test]
    fn adds_only_what_the_app_downloads() {
        assert!(addable("https://example.com/a.zip"));
        assert!(addable("ftp://example.com/a.zip"));
        assert!(addable("MAGNET:?xt=urn:btih:abc"));
        assert!(!addable("file:///etc/passwd"));
        assert!(!addable("javascript:alert(1)"));
        assert!(!addable("example.com/a.zip"));
    }

    fn choice(height: Option<u32>, audio: bool, compatible: bool, ext: &str) -> VideoChoice {
        VideoChoice {
            label: format!("{height:?} {ext}"),
            ext: ext.into(),
            height,
            audio,
            compatible,
            ..Default::default()
        }
    }

    #[test]
    fn picks_the_quality_asked_for() {
        let choices = [
            choice(Some(2160), false, false, "webm"),
            choice(Some(1080), false, true, "mp4"),
            choice(Some(1080), false, false, "webm"),
            choice(Some(720), false, true, "mp4"),
            choice(Some(360), false, true, "mp4"),
            VideoChoice {
                kbps: Some(128),
                ..choice(None, true, false, "mp3")
            },
            VideoChoice {
                kbps: Some(160),
                original: true,
                ..choice(None, true, false, "opus")
            },
        ];
        let pick = |q: Option<&str>| pick_choice(&choices, q);
        assert_eq!(pick(None), Ok(0));
        assert_eq!(pick(Some("Best")), Ok(0));
        assert_eq!(pick(Some("compatible")), Ok(1));
        assert_eq!(
            pick(Some("1080p")),
            Ok(1),
            "the compatible one of two 1080p"
        );
        assert_eq!(pick(Some("1000")), Ok(3));
        assert_eq!(pick(Some("144")), Ok(4), "none that low: the lowest");
        assert_eq!(pick(Some("audio")), Ok(6), "the site's own sound");
        assert_eq!(pick(Some("mp3")), Ok(5));
        assert!(pick(Some("flac")).unwrap_err().contains("no choice"));
        assert!(pick(Some("huge")).unwrap_err().contains("Unknown quality"));
        // Only sound on the page: best is what there is.
        assert_eq!(pick_choice(&choices[5..], None), Ok(0));
    }

    #[test]
    fn starts_the_app_once_when_none_runs() {
        use std::cell::Cell;
        let cmd = Command::default();
        let asked = Cell::new(0);
        let started = Cell::new(0);
        let asked = &asked;
        let up_after = |n: u32| {
            move |_: &Command| {
                asked.set(asked.get() + 1);
                if asked.get() > n {
                    Ok("ok".to_owned())
                } else {
                    Err(SendError::NotRunning("no channel".into()))
                }
            }
        };
        let start = || {
            started.set(started.get() + 1);
            Ok(None)
        };
        let wait = Duration::from_secs(5);
        let pause = Duration::from_millis(1);
        // Running: asked once, nothing started.
        assert_eq!(
            ask_or_start(&cmd, &up_after(0), &start, wait, pause),
            Ok("ok".into())
        );
        assert_eq!((asked.get(), started.get()), (1, 0));
        // Not running: started once, asked until it answers (the first ask, two questions
        // unanswered, the third answered), then the request once.
        asked.set(0);
        assert_eq!(
            ask_or_start(&cmd, &up_after(3), &start, wait, pause),
            Ok("ok".into())
        );
        assert_eq!((asked.get(), started.get()), (5, 1));
        // It never comes up.
        let never = |_: &Command| Err(SendError::NotRunning("no channel".into()));
        let e = ask_or_start(&cmd, &never, &start, Duration::ZERO, pause).unwrap_err();
        assert!(e.contains("didn't answer"), "{e}");
        // Starting it is off, or it can't be: said, nothing waited for.
        let off = || Err("starting it is turned off".to_owned());
        // It quits at once: not waited for the whole time.
        #[cfg(unix)]
        {
            let quits = || {
                std::process::Command::new("true")
                    .spawn()
                    .map(Some)
                    .map_err(|e| e.to_string())
            };
            let at = Instant::now();
            let e = ask_or_start(&cmd, &never, &quits, Duration::from_secs(4), pause).unwrap_err();
            assert!(e.contains("quit"), "{e}");
            assert!(at.elapsed() < Duration::from_secs(3));
        }
        let e = ask_or_start(&cmd, &never, &off, wait, pause).unwrap_err();
        assert!(e.contains("turned off"), "{e}");
        // A running app that refused: not started again.
        started.set(0);
        let refused = |_: &Command| Err(SendError::Refused("too-large".into()));
        assert!(ask_or_start(&cmd, &refused, &start, wait, pause).is_err());
        assert_eq!(started.get(), 0);
    }

    #[test]
    fn says_what_became_of_a_look_up() {
        let failed = |reason: &str| VideoLookupAnswer::failed(reason, Some("HTTP 403".into()));
        assert!(
            lookup_outcome(failed(lookup::NO_YTDLP))
                .unwrap_err()
                .contains("yt-dlp")
        );
        assert!(
            lookup_outcome(failed(lookup::ERROR))
                .unwrap_err()
                .contains("HTTP 403")
        );
        let of = |s: &str| lookup_outcome(VideoLookupAnswer::of(s)).unwrap_err();
        assert!(of(lookup::LIST).contains("playlist"));
        assert!(of(lookup::USE_WINDOW).contains("--headless"));
        assert!(of(lookup::GONE).contains("again"));
        // Ready without choices is nothing to download.
        assert_eq!(of(lookup::READY), NOTHING_FOUND);
        let read = read_lookup(r#"{"state":"ready","choices":[{"label":"\u2066MP4\u2069 720p"}]}"#);
        assert_eq!(read.unwrap().choices[0].label, "MP4 720p");
        let pending = VideoLookupAnswer::pending("t1");
        assert_eq!(lookup_outcome(pending.clone()), Ok(pending.clone()));
        let summary: Value = serde_json::from_str(&lookup_summary(&pending)).unwrap();
        assert_eq!(
            (summary["state"].as_str(), summary["token"].as_str()),
            (Some("pending"), Some("t1"))
        );
    }
}
