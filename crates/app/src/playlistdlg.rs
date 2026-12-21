//! A playlist's or a channel's videos in Download video from a page (#69): listed as they come
//! (mdm_tools::playlist, streamed and bounded), shown as a checklist, one quality for all, added
//! as one download each, in a folder named after the list.
//!
//! Built for lists of six and of six thousand alike: the entries arrive in the background and
//! are taken a frame at a time; only the rows in view are drawn (winui::row_list); a list whose
//! size isn't known (a channel) is listed a page at a time, with Load more; adding thousands is
//! asked first; and the app adds them in batches (App::add_playlist).

use std::path::{Path, PathBuf};

use egui::{Pos2, Ui, pos2};
use mdm_tools::playlist::{Entry, Listing, PAGE};
use mdm_tools::resolve::ListPage;

use crate::dialogs::{Confirm, Outcome};
use crate::winui::{self, ButtonKind, r};

/// Adding more than this many downloads at once is asked first.
pub const CONFIRM_ABOVE: usize = 500;

/// What Download adds: one video download per chosen entry, all alike.
pub struct PlaylistAdd {
    /// Each video's page and the name it is saved under (its file name template filled, #2653;
    /// not yet cleaned), in the list's order.
    pub entries: Vec<(url::Url, String)>,
    /// yt-dlp's `-f` for every one of them.
    pub selector: String,
    /// The file type the name is made with (yt-dlp may save another).
    pub ext: &'static str,
    /// Where they go: Save to, then a folder named after the list.
    pub folder: PathBuf,
    /// The category each is listed under: Music for a sound-only quality (#611), else Video.
    pub category: crate::model::Category,
    pub start_now: bool,
    /// What the browser's request for the page carried, for each look-up.
    pub context: mdm_ipc::Command,
    /// The subtitles saved with every video (#2670; none for the sound alone): a video without
    /// the language is saved without them.
    pub subs: mdm_tools::video::Subs,
    /// The Subtitles choice to remember for the next video or list (settings.video_subs).
    pub remember: Option<mdm_tools::video::Subs>,
    /// The file each video is saved in (#2667): MKV only for a video quality with ffmpeg.
    pub container: mdm_tools::video::Container,
}

/// One of the qualities offered for a whole list (its videos aren't looked up one by one).
struct Pick {
    label: String,
    selector: String,
    ext: &'static str,
}

impl Pick {
    fn sound_only(&self) -> bool {
        mdm_tools::resolve::sound_only(&self.selector, self.ext)
    }
}

/// The heights offered, as "Up to …p": each video at that height, or the best below it.
const HEIGHTS: [u32; 6] = [2160, 1440, 1080, 720, 480, 360];
/// The one chosen at first: Up to 1080p.
const DEFAULT_PICK: usize = 4;

fn picks(merge: bool) -> Vec<Pick> {
    let mut out = vec![Pick {
        // i18n: a quality in Download video for a whole playlist: each video's best
        label: crate::i18n::t("Best quality").to_owned(),
        selector: if merge { "bv*+ba/b" } else { "b" }.into(),
        ext: "mp4",
    }];
    // #1439: each video's best H.264 picture with AAC sound, picked as they are (never
    // converted), as a single video's Most compatible line.
    out.push(Pick {
        // i18n: a quality in Download video for a whole playlist: each video's best H.264 video with AAC sound, an MP4 that every video editor, TV and phone plays; keep "(H.264 + AAC)" as it is
        label: crate::i18n::t("Most compatible (H.264 + AAC)").to_owned(),
        selector: mdm_tools::resolve::compatible_selector(merge, None),
        ext: "mp4",
    });
    for h in HEIGHTS {
        out.push(Pick {
            label: crate::i18n::fmt(
                // i18n: a quality in Download video for a whole playlist: each video at this height or the nearest below; {height} is a number (1080)
                crate::i18n::t("Up to {height}p"),
                &[("height", &h.to_string())],
            ),
            selector: if merge {
                format!("bv*[height<={h}]+ba/b[height<={h}]")
            } else {
                format!("b[height<={h}]")
            },
            ext: "mp4",
        });
    }
    out.push(Pick {
        // i18n: a quality in Download video for a whole playlist: only the sound, as the site has it (not converted)
        label: crate::i18n::t("Audio only, original").to_owned(),
        selector: "ba".into(),
        ext: "m4a",
    });
    // MP3 (ffmpeg converts it), as a single video offers it: VBR, then each bitrate.
    if merge {
        use mdm_tools::resolve::{AUDIO_ONLY, MP3, MP3_RATES};
        let vbr = std::iter::once((format!("{AUDIO_ONLY} MP3 VBR"), 0));
        let rates = MP3_RATES
            .into_iter()
            .map(|k| (format!("{AUDIO_ONLY} MP3 {k} kbps"), k));
        for (label, kbps) in vbr.chain(rates) {
            out.push(Pick {
                label: crate::videodlg::choice_label(&label),
                selector: format!("{MP3}{kbps}"),
                ext: "mp3",
            });
        }
        // Opus (YouTube's own moved into an .opus file) and FLAC, as a single video offers
        // them (#70).
        use mdm_tools::resolve::{FLAC, OPUS};
        for (label, selector, ext) in [
            (format!("{AUDIO_ONLY} OPUS"), OPUS, "opus"),
            (format!("{AUDIO_ONLY} FLAC"), FLAC, "flac"),
        ] {
            out.push(Pick {
                label: crate::videodlg::choice_label(&label),
                selector: selector.into(),
                ext,
            });
        }
    }
    out
}

pub struct PlaylistView {
    exe: PathBuf,
    page: String,
    browser: mdm_tools::proc::FromBrowser,
    title: String,
    /// The list's size, when the site says.
    total: Option<u64>,
    /// Its size wasn't known when it was looked up (a channel): listed a page at a time.
    paged: bool,
    listing: Option<Listing>,
    /// How many entries the running listing has handed over so far.
    taken: usize,
    /// The last page came full: there may be more (Load more).
    more: bool,
    capped: bool,
    entries: Vec<Entry>,
    checked: Vec<bool>,
    chosen: usize,
    rows: winui::RowList,
    pick: usize,
    /// The file type the chosen quality gives (each row shows its icon).
    ext: &'static str,
    /// The chosen quality saves only the sound (#611: Save to is then the Music category's).
    sound: bool,
    error: Option<String>,
    confirm: Option<(Confirm, bool)>,
    /// MDM Plus: links pasted together (Ctrl+V, Add batch download from clipboard): the pages
    /// still to list ([`Self::pages`]); empty for a playlist's own.
    pending: std::collections::VecDeque<String>,
    /// The pages being listed beside `listing` (or listed already), in the order pasted: each
    /// is shown in its turn. As many run at once as Options says (`settings::video_lookups`).
    ahead: std::collections::VecDeque<Listing>,
    /// Links pasted together: how many of them couldn't be listed, and the last one's why.
    failed: Option<(usize, String)>,
    /// Added into a folder named after the list (a playlist's); pasted links go in Save to.
    own_folder: bool,
    /// The file name template each video is named with (#2653): `{title}` at first.
    template: String,
    /// The videos go into MKVs (#2667): the window's file type, for a video quality with
    /// ffmpeg ([`Self::set_container`]); the preview and the rows' icons say `.mkv` then.
    mkv: bool,
}

// The phone's rows for a playlist (Download video's page, videophone.rs).
#[path = "playlistphone.rs"]
mod phone;

impl PlaylistView {
    pub fn start(
        exe: &Path,
        page: &str,
        browser: mdm_tools::proc::FromBrowser,
        list: ListPage,
    ) -> Self {
        let mut v = PlaylistView {
            exe: exe.to_owned(),
            page: page.to_owned(),
            browser,
            title: list.title,
            paged: list.total.is_none(),
            total: list.total,
            listing: None,
            taken: 0,
            more: false,
            capped: false,
            entries: Vec::new(),
            checked: Vec::new(),
            chosen: 0,
            rows: Default::default(),
            pick: DEFAULT_PICK,
            ext: "mp4",
            sound: false,
            error: None,
            confirm: None,
            pending: Default::default(),
            ahead: Default::default(),
            failed: None,
            own_folder: true,
            template: mdm_tools::playlist::TEMPLATE.into(),
            mkv: false,
        };
        v.list_from(1);
        v
    }

    /// MDM Plus: video pages pasted together (two or more YouTube links, say), listed as one
    /// list: several pages looked up at once (a playlist's page brings its videos) and shown in
    /// the order pasted, one quality for all, each video its own download in Save to. Before, they went to Link grabber, whose
    /// look-up found web pages and hid them ("Hide web pages"): the links showed, then vanished.
    pub fn pages(exe: &Path, browser: mdm_tools::proc::FromBrowser, pages: Vec<String>) -> Self {
        let first = pages.first().cloned().unwrap_or_default();
        let pending: std::collections::VecDeque<String> = pages.into();
        let mut v = PlaylistView {
            exe: exe.to_owned(),
            page: first,
            browser,
            // i18n: in Download video: the title of the list made of the video links pasted together (Ctrl+V)
            title: crate::i18n::t("Pasted links").to_owned(),
            total: None,
            paged: false,
            listing: None,
            taken: 0,
            more: false,
            capped: false,
            entries: Vec::new(),
            checked: Vec::new(),
            chosen: 0,
            rows: Default::default(),
            pick: DEFAULT_PICK,
            ext: "mp4",
            sound: false,
            error: None,
            confirm: None,
            pending,
            ahead: Default::default(),
            failed: None,
            own_folder: false,
            template: mdm_tools::playlist::TEMPLATE.into(),
            mkv: false,
        };
        v.start_pages();
        v.listing = v.ahead.pop_front();
        if v.listing.is_none() && v.pending.is_empty() {
            v.pages_done();
        }
        v
    }

    /// Links pasted together: start listing the next pages while fewer than Options' number run
    /// ([`to_start`]); a few a frame, so the window never waits on many programs starting.
    fn start_pages(&mut self) {
        let running = self
            .listing
            .iter()
            .chain(&self.ahead)
            .filter(|l| !l.progress().done)
            .count();
        for _ in 0..to_start(
            running,
            crate::settings::video_lookups(),
            self.pending.len(),
        ) {
            let Some(page) = self.pending.pop_front() else {
                break;
            };
            match Listing::start_page(&self.exe, &page, &self.browser) {
                Ok(l) => self.ahead.push_back(l),
                Err(e) => self.page_failed(e.to_string()),
            }
        }
    }

    /// Links pasted together: one couldn't be listed; the others still are.
    fn page_failed(&mut self, why: String) {
        tracing::info!("pasted video links: one could not be listed: {why}");
        let n = self.failed.as_ref().map_or(0, |(n, _)| *n);
        self.failed = Some((n + 1, why));
    }

    /// Links pasted together, all listed: what didn't come, said (never silently).
    fn pages_done(&mut self) {
        let n = self.entries.len();
        self.error = match self.failed.take() {
            Some((1, why)) if n == 0 => Some(why),
            Some((1, why)) => Some(crate::i18n::fmt(
                // i18n: in Download video, one of the video links pasted together couldn't be looked up; {error} = why
                crate::i18n::t("One link could not be looked up: {error}"),
                &[("error", &why)],
            )),
            Some((k, why)) => Some(crate::i18n::fmt(
                // i18n: in Download video, some of the video links pasted together couldn't be looked up; {n} = how many, {error} = the last one's why
                crate::i18n::t("{n} links could not be looked up: {error}"),
                &[("n", &crate::i18n::integer(k as u64)), ("error", &why)],
            )),
            // i18n: in Download video, a playlist or channel that lists no video
            None if n == 0 => Some(crate::i18n::t("This list has no videos").into()),
            None => None,
        };
    }

    /// A listed playlist without yt-dlp or the network (`/show video-playlist`: the window's
    /// check in every language, its screenshots), its quality the one at position `pick` in the
    /// list (the same in every language; not a number: the default). Without ffmpeg the list
    /// ends at "Audio only, original" (8).
    pub fn sample(pick: &str) -> Self {
        let titles = [
            ("Segmented downloads, explained", Some(754.0), false),
            ("Resuming a broken download", Some(512.0), false),
            ("Torrents and magnet links", Some(1103.0), false),
            ("A private video", None, true),
            ("Queues and the scheduler", Some(689.0), false),
            ("Video pages and subtitles", Some(1460.0), false),
        ];
        let entries: Vec<Entry> = titles
            .iter()
            .enumerate()
            .map(|(i, (title, duration, unavailable))| Entry {
                index: i as u64 + 1,
                url: format!("https://video.example/watch/{}", i + 1),
                title: (*title).into(),
                duration: *duration,
                unavailable: *unavailable,
                id: Some(format!("v{}", 1001 + i)),
                channel: Some("Video Lab".into()),
                date: Some(format!("2026-11-{:02}", 2 + 5 * i)),
            })
            .collect();
        let checked: Vec<bool> = entries.iter().map(|e| !e.unavailable).collect();
        let picks = picks(true);
        let pick = pick
            .parse::<usize>()
            .ok()
            .filter(|i| *i < picks.len())
            .unwrap_or(DEFAULT_PICK);
        PlaylistView {
            exe: PathBuf::new(),
            page: "https://video.example/playlist".into(),
            browser: Default::default(),
            title: "Download managers, a course".into(),
            total: Some(entries.len() as u64),
            paged: false,
            listing: None,
            taken: entries.len(),
            more: false,
            capped: false,
            chosen: checked.iter().filter(|c| **c).count(),
            entries,
            checked,
            rows: Default::default(),
            pick,
            ext: picks[pick].ext,
            sound: picks[pick].sound_only(),
            error: None,
            confirm: None,
            pending: Default::default(),
            ahead: Default::default(),
            failed: None,
            own_folder: true,
            template: mdm_tools::playlist::TEMPLATE.into(),
            mkv: false,
        }
    }

    /// Name the videos with `template` (the last one used, settings.playlist_name_template;
    /// empty: the title alone).
    pub fn with_template(mut self, template: &str) -> Self {
        if !template.trim().is_empty() {
            self.template = template.to_owned();
        }
        self
    }

    /// The sample with these videos listed instead, all ticked, the list's size unsaid (tests).
    #[cfg(test)]
    pub(crate) fn with_entries(mut self, entries: Vec<Entry>) -> Self {
        self.checked = vec![true; entries.len()];
        self.chosen = entries.len();
        self.total = None;
        self.entries = entries;
        self
    }

    /// The file name template as it is now, for the settings.
    pub fn template(&self) -> &str {
        &self.template
    }

    /// How many digits the videos' numbers get: as many as the list's size has (or its last
    /// number listed, when the site doesn't say its size), at least two.
    fn number_width(&self) -> usize {
        let last = self.entries.iter().map(|e| e.index).max().unwrap_or(0);
        mdm_tools::playlist::number_width(self.total.unwrap_or(0).max(last))
    }

    /// The name `e` is saved under, before it is cleaned (the template filled).
    fn name_of(&self, e: &Entry, width: usize) -> String {
        mdm_tools::playlist::fill(&self.template, e, width)
    }

    /// The first chosen video's file name as it will be saved (cleaned, with its type; numbered
    /// on only if the name is taken when it starts): the preview under the template.
    pub fn preview(&self) -> Option<String> {
        let e = self
            .entries
            .iter()
            .zip(&self.checked)
            .find(|(_, on)| **on)
            .map(|(e, _)| e)
            .or(self.entries.first())?;
        let stem = mdm_engine::naming::sanitize(&self.name_of(e, self.number_width()));
        Some(format!("{stem}.{}", self.saved_ext()))
    }

    /// The window's file type (#2667), `chosen` with ffmpeg there (`merge`) or not: set each
    /// frame once the quality is (a sound alone keeps its own file).
    pub fn set_container(&mut self, chosen: mdm_tools::video::Container, merge: bool) {
        self.mkv = self.container_for(merge, chosen) == mdm_tools::video::Container::Mkv;
    }

    /// The type the chosen videos are saved as: `mkv` in an MKV, else the quality's own.
    fn saved_ext(&self) -> &'static str {
        if self.mkv { "mkv" } else { self.ext }
    }

    /// The file name template's box, and a menu that adds a field to it, on a row from `at` to
    /// `right`; the first file's name under it, on the line at `preview_y` (#2653). In the
    /// window's own coordinates, mirrored in a right-to-left language as `winui::r` is.
    pub fn names_row(&mut self, ui: &mut Ui, at: Pos2, right: f32, preview_y: f32) {
        let p = ui.painter().clone();
        // i18n: a menu button beside the file name template of a playlist's videos: it adds a field (the number, the title...) to the template
        let add_label = crate::i18n::mark("Add a field");
        let menu_w = winui::menu_button_width(&p, add_label, 90.0, 160.0);
        let edit_rc = winui::rect(egui::Rect::from_min_max(
            at,
            pos2(right - menu_w - 8.0, at.y + 21.0),
        ));
        winui::edit(ui, edit_rc, &mut self.template, true, false)
            // i18n: hover text over the file name template of a playlist's videos; keep the fields in braces as they are
            .on_hover_text(crate::i18n::t(
                "Fields: {number} {title} {channel} {date} {id}, with any text between them",
            ));
        let items = [
            // i18n: a field of a playlist's file name template: the video's number in the list (01, 02...)
            crate::i18n::t("Number in the list"),
            // i18n: a field of a playlist's file name template: the video's title
            crate::i18n::t("Title"),
            // i18n: a field of a playlist's file name template: the video's channel or uploader
            crate::i18n::t("Channel"),
            // i18n: a field of a playlist's file name template: the day the video was uploaded
            crate::i18n::t("Upload date"),
            // i18n: a field of a playlist's file name template: the video's id on its site
            crate::i18n::t("Video id"),
        ];
        let menu_rc = winui::rect(egui::Rect::from_min_size(
            pos2(right - menu_w, at.y),
            egui::vec2(menu_w, 21.0),
        ));
        if let Some(i) = winui::menu_button(ui, menu_rc, add_label, &items, "playlist-field")
            && let Some(field) = mdm_tools::playlist::FIELDS.get(i)
        {
            self.template = with_field(&self.template, field);
        }
        let Some(name) = self.preview() else { return };
        let text = crate::i18n::fmt(
            // i18n: under a playlist's file name template: the name the first video will be saved under; {name} is a file name
            crate::i18n::t("First file: {name}"),
            // Its extension after it, as the window reads (#2685).
            &[("name", &crate::i18n::file_name(&name))],
        );
        let rc = winui::fit(
            ui,
            &p,
            at.x,
            preview_y,
            &text,
            winui::MUTED(),
            right,
            "playlist-preview",
        );
        winui::readable(ui, rc, "playlist-preview", &text);
    }

    /// List from entry `from`: to the end when the size is known, else a page.
    fn list_from(&mut self, from: u64) {
        let to = self.paged.then(|| from + PAGE - 1);
        match Listing::start(&self.exe, &self.page, &self.browser, from, to) {
            Ok(l) => {
                self.listing = Some(l);
                self.taken = 0;
                self.more = false;
                self.error = None;
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub fn listing(&self) -> bool {
        self.listing.is_some() || !self.pending.is_empty()
    }

    /// What the running listing has brought since the last look at it, and how it goes.
    fn take_new(&mut self) -> Option<mdm_tools::playlist::Progress> {
        let l = self.listing.as_ref()?;
        // Asked first: whatever it had when it was done is in the entries read after.
        let p = l.progress();
        let new = l.entries_from(self.taken);
        self.taken += new.len();
        for mut e in new {
            if !self.own_folder {
                // Pasted links: numbered across them all, each page's own listing from 1.
                e.index = self.entries.len() as u64 + 1;
            }
            self.checked.push(!e.unavailable);
            self.chosen += usize::from(!e.unavailable);
            self.entries.push(e);
        }
        Some(p)
    }

    /// Links pasted together: every page that ended is shown, in the order pasted, and others
    /// started in the places left; once none is left, what didn't come is said.
    fn take_pages(&mut self, ctx: &egui::Context) {
        if self.listing.is_none() && self.ahead.is_empty() && self.pending.is_empty() {
            return;
        }
        loop {
            if self.listing.is_none() {
                self.listing = self.ahead.pop_front();
                self.taken = 0;
            }
            let Some(p) = self.take_new() else { break };
            if !p.done {
                break;
            }
            self.listing = None;
            if let Some(e) = p.error {
                self.page_failed(e);
            }
        }
        self.start_pages();
        if self.listing.is_none() {
            self.listing = self.ahead.pop_front();
            self.taken = 0;
        }
        if self.listing.is_some() || !self.pending.is_empty() {
            // Sooner while places are left to fill.
            let ms = if self.pending.is_empty() { 250 } else { 50 };
            ctx.request_repaint_after(std::time::Duration::from_millis(ms));
        } else {
            self.pages_done();
        }
    }

    /// Links pasted together, stopped: what the pages listed beside the shown one had already
    /// brought stays too; the others aren't listed.
    fn stop_pages(&mut self) {
        self.pending.clear();
        for l in std::mem::take(&mut self.ahead) {
            self.listing = Some(l);
            self.taken = 0;
            self.take_new();
        }
        self.listing = None;
    }

    /// Take what the listing has brought since the last frame.
    fn take(&mut self, ctx: &egui::Context) {
        if !self.own_folder {
            return self.take_pages(ctx);
        }
        let Some(p) = self.take_new() else { return };
        if self.total.is_none() {
            self.total = p.total;
        }
        if self.title.trim().is_empty()
            && let Some(t) = p.title
        {
            self.title = t;
        }
        if p.done {
            let n = self.entries.len();
            self.capped |= p.capped;
            // More to list: a channel's page that came full (or broke off), a list short of the
            // size the site says (yt-dlp failed part-way). Never past MDM's most.
            let page_full = self.taken as u64 >= PAGE && self.total.is_none_or(|t| (n as u64) < t);
            self.more = n < mdm_tools::playlist::MAX_ENTRIES
                && if self.paged {
                    page_full || p.error.is_some()
                } else {
                    self.short()
                };
            self.error = match p.error {
                // What was listed stays; where it stopped and why is said, never silently.
                Some(e) if n > 0 => Some(crate::i18n::fmt(
                    // i18n: in Download video, yt-dlp stopped part-way through a playlist; {n} = how many were listed, {error} = why
                    crate::i18n::t("Listing stopped after {n} videos: {error}"),
                    &[("n", &crate::i18n::integer(n as u64)), ("error", &e)],
                )),
                Some(e) => Some(e),
                // i18n: in Download video, a playlist or channel that lists no video
                None if n == 0 => Some(crate::i18n::t("This list has no videos").into()),
                None => None,
            };
            self.listing = None;
        } else {
            // Entries keep coming: draw again soon, not on the next mouse move.
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    pub fn chosen(&self) -> usize {
        self.chosen
    }

    /// The quality chosen saves only the sound.
    pub fn sound_only(&self) -> bool {
        self.sound
    }

    /// The file type the quality chosen is named with (`m4a`, `mp3`; yt-dlp may save another).
    pub fn sound_ext(&self) -> &'static str {
        self.ext
    }

    /// The quality chosen converts the sound (MP3, Opus, FLAC), which keeps no chapters (#827).
    pub fn converts(&self) -> bool {
        let picks = picks(true);
        picks
            .get(self.pick.min(picks.len().saturating_sub(1)))
            .is_some_and(|p| mdm_tools::resolve::audio_conversion(&p.selector).is_some())
    }

    /// Fewer listed than the site says the list has.
    fn short(&self) -> bool {
        self.total.is_some_and(|t| (self.entries.len() as u64) < t)
    }

    /// The question before adding many is open.
    pub fn asking(&self) -> bool {
        self.confirm.is_some()
    }

    /// The status line, up to English x `status` (none: a helper's install has the line), then
    /// the checklist and its buttons, between the address and Save to, in a window `width` wide
    /// that the user made `grown` taller than its least (#2848): the checklist takes it.
    pub fn middle(&mut self, ui: &mut Ui, o: Pos2, status: Option<f32>, width: f32, grown: f32) {
        self.take(ui.ctx());
        if let Some(right) = status {
            self.status_line(ui, o, right);
        }
        self.notes(ui, o, width);
        self.checklist(ui, o, width, grown);
        self.buttons(ui, pos2(o.x, o.y + grown), width, self.entries.len());
    }

    /// Listing (a spinner, how far) or listed (the title, how many).
    fn status_line(&self, ui: &mut Ui, o: Pos2, right: f32) {
        let p = ui.painter().clone();
        let line_y = o.y + 70.0;
        if self.listing.is_some() {
            crate::torrentdlg::spinner(ui, pos2(o.x + 18.0, line_y - 4.0), 6.0);
        }
        let status = self.status_text();
        let x = if self.listing.is_some() { 31.0 } else { 11.0 };
        let rc = winui::fit(
            ui,
            &p,
            o.x + x,
            line_y,
            &status,
            winui::TEXT(),
            o.x + right,
            "playlist-status",
        );
        // How far the listing is, or where it stopped, is read out too.
        winui::readable(ui, rc, "playlist-status", &status);
    }

    /// The status line's words: listing (how far) or listed (the title, how many).
    fn status_text(&self) -> String {
        let n = self.entries.len();
        if self.listing.is_some() {
            match self.total {
                Some(t) => crate::i18n::fmt(
                    // i18n: in Download video, while a playlist is listed: {n} videos listed so far, {total} in all
                    crate::i18n::t("Listing the videos: {n} of {total}"),
                    &[
                        ("n", &crate::i18n::integer(n as u64)),
                        ("total", &crate::i18n::integer(t)),
                    ],
                ),
                None => crate::i18n::fmt(
                    // i18n: in Download video, while a channel is listed: {n} videos listed so far
                    crate::i18n::t("Listing the videos: {n}"),
                    &[("n", &crate::i18n::integer(n as u64))],
                ),
            }
        } else if let Some(t) = self.total.filter(|_| self.short()) {
            // Stopped short (Stop listing, a failure, a channel's pages): never shown as whole.
            // The form follows {total}; the numbers are written as the interface writes them.
            // i18n: in Download video: a playlist title, then how many of its videos are listed so far ({listed}) of how many ({total})
            let count = crate::i18n::tn(
                t,
                "{title}: {listed} of {total} video listed",
                "{title}: {listed} of {total} videos listed",
            );
            crate::i18n::fmt(
                &count,
                &[
                    ("title", &crate::i18n::isolate(&self.title)),
                    ("listed", &crate::i18n::integer(n as u64)),
                    ("total", &crate::i18n::integer(t)),
                ],
            )
        } else {
            // i18n: in Download video: a playlist title then how many videos it has ({count})
            let count = crate::i18n::tn(
                n as u64,
                "{title}: {count} video",
                "{title}: {count} videos",
            );
            crate::i18n::fmt(
                &count,
                &[
                    ("title", &crate::i18n::isolate(&self.title)),
                    ("count", &crate::i18n::integer(n as u64)),
                ],
            )
        }
    }

    /// Why nothing is listed, or that the list was cut at the most MDM lists.
    fn notes(&self, ui: &mut Ui, o: Pos2, width: f32) {
        let p = ui.painter().clone();
        let (text, color) = if let Some(e) = &self.error {
            (e.clone(), winui::ERROR())
        } else if self.capped {
            let text = crate::i18n::fmt(
                // i18n: in Download video, a list longer than MDM lists: only its first {n} videos are shown
                crate::i18n::t("Only the first {n} videos are listed."),
                &[(
                    "n",
                    &crate::i18n::integer(mdm_tools::playlist::MAX_ENTRIES as u64),
                )],
            );
            (text, winui::MUTED())
        } else {
            return;
        };
        let rc = winui::fit(
            ui,
            &p,
            o.x + 11.0,
            o.y + 86.0,
            &text,
            color,
            o.x + width - 11.0,
            "playlist-note",
        );
        winui::readable(ui, rc, "playlist-note", &text);
    }

    /// The checklist: only the rows in view are drawn, whatever the list's length.
    fn checklist(&mut self, ui: &mut Ui, o: Pos2, width: f32, grown: f32) {
        let n = self.entries.len();
        // i18n: what a screen reader calls the list of a playlist's videos
        self.rows.name = crate::i18n::t("Videos");
        let (entries, checked) = (&self.entries, &self.checked);
        // Each video after the icon of the file it will give (the quality chosen's type).
        let file = format!("video.{}", self.saved_ext());
        let mut toggle = None;
        let ev = winui::row_list(
            ui,
            "playlist-rows",
            r(o, 11.0, 94.0, width - 22.0, 120.0 + grown),
            n,
            17.0,
            &mut self.rows,
            |ui, clip, i, row, look| {
                let e = &entries[i];
                let glyph = pos2(row.left() + 5.0, row.top() + 2.0);
                let mut on = checked[i];
                let len = e
                    .duration
                    .map(mdm_tools::playlist::clock)
                    .unwrap_or_default();
                look.name = if len.is_empty() {
                    e.title.clone()
                } else {
                    format!("{}, {len}", e.title)
                };
                if !e.unavailable
                    && winui::row_check(ui, clip, glyph, &mut on, &e.title, ("playlist-row", i))
                {
                    toggle = Some(i);
                }
                let ink = if e.unavailable {
                    winui::TEXT_DISABLED()
                } else {
                    look.ink
                };
                let len_w = winui::text_width(clip, &len);
                let name = crate::i18n::isolate(&e.title);
                let kind = crate::fileicons::Kind::File(&file);
                crate::fileicons::paint_at(ui, clip, kind, pos2(glyph.x + 18.0, row.top()), 16.0);
                winui::fit(
                    ui,
                    clip,
                    glyph.x + 18.0 + crate::fileicons::INDENT,
                    row.top() + 12.0,
                    &name,
                    ink,
                    row.right() - 10.0 - len_w - 10.0,
                    ("playlist-title", i),
                );
                winui::text_right(clip, row.right() - 6.0, row.top() + 12.0, &len, ink);
            },
        );
        if let Some(i) = ev.space.or(ev.double_clicked) {
            toggle = Some(i);
        }
        if let Some(i) = toggle
            && !self.entries[i].unavailable
        {
            self.checked[i] = !self.checked[i];
            if self.checked[i] {
                self.chosen += 1;
            } else {
                self.chosen -= 1;
            }
        }
    }

    /// Select all, Select none; Stop listing or Load more; how many are chosen.
    fn buttons(&mut self, ui: &mut Ui, o: Pos2, width: f32, n: usize) {
        let p = ui.painter().clone();
        // i18n: button in Download video for a channel: list its next videos
        let load_more = crate::i18n::mark("Load more");
        // i18n: button in Download video: go on listing a playlist from where it stopped
        let list_rest = crate::i18n::mark("List the rest");
        // i18n: button in Download video: stop listing a playlist's videos (those listed stay)
        let stop = crate::i18n::mark("Stop listing");
        let third = if self.listing.is_some() {
            stop
        } else if self.paged {
            load_more
        } else {
            list_rest
        };
        // Each as wide as its label in this language (#172), side by side from the left.
        let [all_at, none_at, third_at] = winui::buttons_from_left(
            &p,
            11.0,
            8.0,
            &[("Select all", 90.0), ("Select none", 90.0), (third, 100.0)],
            150.0,
        )[..] else {
            unreachable!("three buttons")
        };
        let all = winui::button(
            ui,
            r(o, all_at.0, 222.0, all_at.1, 21.0),
            // i18n: button in Download video for a playlist: tick every video
            "Select all",
            ButtonKind::Normal,
            false,
            None,
        )
        .clicked();
        let none = winui::button(
            ui,
            r(o, none_at.0, 222.0, none_at.1, 21.0),
            // i18n: button in Download video for a playlist: untick every video
            "Select none",
            ButtonKind::Normal,
            false,
            None,
        )
        .clicked();
        if all || none {
            self.chosen = 0;
            for (c, e) in self.checked.iter_mut().zip(&self.entries) {
                *c = all && !e.unavailable;
                self.chosen += usize::from(*c);
            }
        }
        if self.listing.is_some() {
            if winui::button(
                ui,
                r(o, third_at.0, 222.0, third_at.1, 21.0),
                stop,
                ButtonKind::Normal,
                false,
                None,
            )
            .clicked()
                && let Some(l) = self.listing.take()
            {
                l.cancel();
                self.stop_pages();
                // Those listed stay, and the listing can go on from there.
                self.more = self.entries.len() < mdm_tools::playlist::MAX_ENTRIES
                    && (self.paged || self.short());
            }
        } else if self.more
            && winui::button(
                ui,
                r(o, third_at.0, 222.0, third_at.1, 21.0),
                third,
                ButtonKind::Normal,
                false,
                None,
            )
            .clicked()
        {
            // On from the last one listed (a page stopped part-way goes on from there).
            let next = self.entries.last().map_or(1, |e| e.index + 1);
            self.list_from(next);
        }
        let chosen = crate::i18n::fmt(
            // i18n: in Download video for a playlist: how many videos are ticked, of how many
            crate::i18n::t("{n} of {total} chosen"),
            &[
                ("n", &crate::i18n::integer(self.chosen as u64)),
                ("total", &crate::i18n::integer(n as u64)),
            ],
        );
        winui::text_right(&p, o.x + width - 11.0, o.y + 235.0, &chosen, winui::MUTED());
    }

    /// The Quality drop-down (where a single video has its File name).
    pub fn quality_row(&mut self, ui: &mut Ui, rc: egui::Rect, merge: bool) {
        let picks = picks(merge);
        let labels: Vec<&str> = picks.iter().map(|p| p.label.as_str()).collect();
        let pick = self.pick.min(labels.len().saturating_sub(1));
        if let Some(i) = winui::combo_light(ui, rc, &labels, pick, true, "playlist-quality") {
            self.pick = i;
        }
        if let Some(p) = picks.get(self.pick.min(picks.len().saturating_sub(1))) {
            self.ext = p.ext;
            self.sound = p.sound_only();
        }
    }

    /// Download Now (`start_now`) or Later was clicked: true when that many are asked about
    /// first ([`Self::answer`] then says when it's Yes).
    pub fn ask(&mut self, start_now: bool) -> bool {
        if self.chosen <= CONFIRM_ABOVE {
            return false;
        }
        let text = crate::i18n::fmt(
            // i18n: asked before a playlist adds many downloads at once; {n} is how many
            crate::i18n::t("Add {n} downloads to the list? Each video gets its own row."),
            &[("n", &crate::i18n::integer(self.chosen as u64))],
        );
        let title = crate::i18n::mark(
            // i18n: title of the question asked before a playlist adds many downloads
            "Add many downloads",
        );
        self.confirm = Some((Confirm::new(title, text), start_now));
        true
    }

    /// The question, while it's asked: `Some(start_now)` once it's answered Yes (the video
    /// window then closes as Download does: by its own Done, so it opens afresh next time).
    pub fn answer(&mut self, ctx: &egui::Context) -> Option<bool> {
        let (c, start_now) = self.confirm.as_mut()?;
        let start_now = *start_now;
        match c.show(ctx) {
            Outcome::Open => None,
            Outcome::Closed => {
                self.confirm = None;
                None
            }
            Outcome::Done(()) => {
                self.confirm = None;
                Some(start_now)
            }
        }
    }

    /// What Download adds: the ticked videos, the quality chosen, into Save to/<list title>,
    /// listed under `category`.
    pub fn add(
        &self,
        folder: &Path,
        merge: bool,
        start_now: bool,
        context: &mdm_ipc::Command,
        category: crate::model::Category,
        container: mdm_tools::video::Container,
    ) -> PlaylistAdd {
        let picks = picks(merge);
        let pick = &picks[self.pick.min(picks.len() - 1)];
        let container = self.container_for(merge, container);
        let width = self.number_width();
        let entries = self
            .entries
            .iter()
            .zip(&self.checked)
            .filter(|(_, on)| **on)
            .filter_map(|(e, _)| Some((url::Url::parse(&e.url).ok()?, self.name_of(e, width))))
            .collect();
        // Every video's sound in Options' language when it has it, else its original (#1961).
        let selector = crate::settings::sound_language()
            .and_then(|l| mdm_tools::resolve::language_filter(&l, true))
            .map_or_else(
                || pick.selector.clone(),
                |f| mdm_tools::resolve::with_language(&pick.selector, &f),
            );
        PlaylistAdd {
            entries,
            selector,
            ext: match container {
                mdm_tools::video::Container::Mkv => "mkv",
                mdm_tools::video::Container::Mp4 => pick.ext,
            },
            folder: if self.own_folder {
                folder.join(mdm_engine::naming::sanitize(&self.title))
            } else {
                folder.to_owned()
            },
            category,
            start_now,
            context: context.clone(),
            subs: Default::default(),
            remember: None,
            container,
        }
    }

    /// The file the chosen quality's videos go into when `chosen` is asked for (#2667): an MKV
    /// for a video quality with ffmpeg (`merge`), else as before.
    pub fn container_for(
        &self,
        merge: bool,
        chosen: mdm_tools::video::Container,
    ) -> mdm_tools::video::Container {
        if merge && !self.sound {
            chosen
        } else {
            mdm_tools::video::Container::Mp4
        }
    }
}

/// `template` with `field` added at its end, after ` - ` when it ends in a word or a field.
fn with_field(template: &str, field: &str) -> String {
    let t = template.trim_end();
    if t.ends_with(|c: char| c.is_alphanumeric() || c == '}') {
        format!("{t} - {field}")
    } else {
        format!("{template}{field}")
    }
}

/// MDM Plus: how many of the `waiting` pasted pages to start now, with `running` already and at
/// most `most` at once: at most four a frame.
fn to_start(running: usize, most: usize, waiting: usize) -> usize {
    most.max(1).saturating_sub(running).min(waiting).min(4)
}

impl Drop for PlaylistView {
    fn drop(&mut self) {
        if let Some(l) = self.listing.take() {
            l.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line of yt-dlp's for the video `n`.
    fn line(n: &str) -> String {
        format!(r#"{{"url": "https://videos.test/{n}", "title": "{n}"}}"#)
    }

    fn until(v: &mut PlaylistView, ok: impl Fn(&PlaylistView) -> bool) {
        let ctx = egui::Context::default();
        let started = std::time::Instant::now();
        while !ok(v) {
            assert!(started.elapsed().as_secs() < 10, "{:?}", titles(v));
            v.take(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn titles(v: &PlaylistView) -> Vec<&str> {
        v.entries.iter().map(|e| e.title.as_str()).collect()
    }

    /// A pasted list whose pages are fed by hand.
    fn pasted(n: usize) -> (PlaylistView, Vec<std::sync::mpsc::Sender<String>>) {
        let mut v = PlaylistView::sample("").with_entries(Vec::new());
        v.own_folder = false;
        let mut feeds = Vec::new();
        for _ in 0..n {
            let (tx, rx) = std::sync::mpsc::channel();
            v.ahead.push_back(Listing::fed(rx));
            feeds.push(tx);
        }
        (v, feeds)
    }

    /// MDM Plus: pasted links are listed side by side, and shown in the order pasted whichever
    /// ends first.
    #[test]
    fn pasted_links_keep_their_order() {
        let (mut v, mut feeds) = pasted(3);
        // The last and the second end first.
        feeds[2].send(line("c")).unwrap();
        feeds[1].send(line("b")).unwrap();
        feeds.truncate(1);
        until(&mut v, |v| v.ahead.iter().all(|l| l.progress().done));
        assert!(titles(&v).is_empty() && v.listing());
        feeds[0].send(line("a")).unwrap();
        feeds.clear();
        until(&mut v, |v| !v.listing());
        assert_eq!(titles(&v), ["a", "b", "c"]);
        let numbers: Vec<u64> = v.entries.iter().map(|e| e.index).collect();
        assert_eq!((numbers, v.chosen), (vec![1, 2, 3], 3));
        assert_eq!(v.error, None);
    }

    /// Stop listing keeps what the pages beside the shown one had brought.
    #[test]
    fn stopping_pasted_links_keeps_what_came() {
        let (mut v, feeds) = pasted(3);
        feeds[0].send(line("a")).unwrap();
        feeds[2].send(line("c")).unwrap();
        until(&mut v, |v| {
            v.entries.len() == 1 && v.ahead[1].entries_from(0).len() == 1
        });
        v.pending.push_back("https://videos.test/d".into());
        v.stop_pages();
        assert_eq!(titles(&v), ["a", "c"]);
        assert!(!v.listing() && v.ahead.is_empty());
    }

    #[test]
    fn pasted_links_start_up_to_the_number_chosen() {
        assert_eq!(to_start(0, 4, 7), 4);
        assert_eq!(to_start(3, 4, 7), 1);
        assert_eq!(to_start(4, 4, 7), 0);
        assert_eq!(to_start(5, 4, 7), 0, "the number was lowered");
        assert_eq!(to_start(0, 50, 60), 4, "a few a frame");
        assert_eq!(to_start(46, 50, 2), 2);
        assert_eq!(to_start(0, 0, 1), 1, "never none");
    }

    /// #2653: the template names the ticked videos, numbered to the list's size, and the
    /// preview shows the first ticked one's file as it will be saved; the default is the title.
    #[test]
    fn a_template_names_the_videos_and_shows_the_first() {
        let plain = PlaylistView::sample("");
        assert_eq!(
            plain.preview().as_deref(),
            Some("Segmented downloads, explained.mp4"),
            "as before templates"
        );
        let mut v = PlaylistView::sample("").with_template("{number} - {title} ({date})");
        v.checked[0] = false;
        assert_eq!(
            v.preview().as_deref(),
            Some("02 - Resuming a broken download (2026-11-07).mp4"),
            "the first ticked video"
        );
        let add = v.add(
            Path::new("Saved"),
            true,
            false,
            &Default::default(),
            crate::model::Category::Video,
            Default::default(),
        );
        let names: Vec<&str> = add.entries.iter().map(|(_, n)| n.as_str()).collect();
        assert_eq!(
            names,
            [
                "02 - Resuming a broken download (2026-11-07)",
                "03 - Torrents and magnet links (2026-11-12)",
                "05 - Queues and the scheduler (2026-11-22)",
                "06 - Video pages and subtitles (2026-11-27)",
            ]
        );
        assert_eq!(
            PlaylistView::sample("").with_template(" ").template(),
            "{title}",
            "an empty template saved: the title"
        );
    }

    /// Add a field: after ` - ` when the template ends in a word or a field.
    #[test]
    fn a_field_is_added_at_the_end() {
        assert_eq!(with_field("{number}", "{title}"), "{number} - {title}");
        assert_eq!(with_field("{number}. ", "{title}"), "{number}. {title}");
        assert_eq!(with_field("", "{title}"), "{title}");
    }

    /// The qualities for a whole list: with ffmpeg the merged ones and MP3, without it only
    /// single files; heights as "at most".
    #[test]
    fn qualities_for_a_list() {
        let m = picks(true);
        assert_eq!(m[0].selector, "bv*+ba/b");
        // #1439: the most compatible, right after the best.
        assert_eq!(
            m[1].selector,
            "bv[vcodec^=avc]+ba[acodec^=mp4a]/b[vcodec^=avc][acodec^=mp4a]"
        );
        assert_eq!(picks(false)[1].selector, "b[vcodec^=avc][acodec^=mp4a]");
        assert_eq!(
            m[DEFAULT_PICK].selector,
            "bv*[height<=1080]+ba/b[height<=1080]"
        );
        assert!(m.iter().any(|p| p.selector == "mp3:320" && p.ext == "mp3"));
        assert!(m.iter().any(|p| p.selector == "ba"));
        assert!(m.iter().any(|p| p.selector == "opus:" && p.ext == "opus"));
        assert!(m.iter().any(|p| p.selector == "flac:" && p.ext == "flac"));
        let plain = picks(false);
        assert_eq!(plain[DEFAULT_PICK].selector, "b[height<=1080]");
        assert!(!plain.iter().any(|p| p.selector.starts_with("mp3:")));
        assert!(!plain.iter().any(|p| p.ext == "opus" || p.ext == "flac"));
        // #611: the "Audio only" ones save only the sound, the heights don't.
        for p in m.iter().chain(&plain) {
            let audio = p.selector == "ba" || p.ext != "mp4";
            assert_eq!(p.sound_only(), audio, "{}", p.selector);
        }
    }
}
