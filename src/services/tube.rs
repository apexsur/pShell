// SPDX-License-Identifier: AGPL-3.0-or-later
//! Videos from YouTube, through an Invidious or Piped server that the person chooses: no account
//! and no key. `curl` fetches, so the shell needs no web library of its own.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::{Command, Output, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

/// One video found.
#[derive(Clone, Debug, PartialEq)]
pub struct Video {
    pub id: String,
    pub title: String,
    pub author: String,
    pub seconds: u64,
    /// A small picture of it, 320 by 180.
    pub thumb: String,
}

/// One video, as its page shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub title: String,
    pub author: String,
    pub description: String,
    pub views: u64,
    pub seconds: u64,
    /// Picture and sound together, for a video player.
    pub video: Option<String>,
    /// The sound alone, AAC.
    pub audio: Option<String>,
}

pub const DIRECT: &str = "direct";

static SERVER: Mutex<String> = Mutex::new(String::new());

/// The servers to ask, as Settings has them: see [`servers`].
pub fn set_server(s: &str) {
    if let Ok(mut v) = SERVER.lock() {
        *v = servers(s).join(" ");
    }
}
/// The addresses in what somebody typed, with spaces, commas or lines between them.
pub fn servers(typed: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for s in typed.split(|c: char| c.is_whitespace() || c == ',') {
        let s = s.trim_end_matches('/');
        if !s.is_empty() && !out.iter().any(|o| o == s) {
            out.push(s.into());
        }
    }
    out
}
/// How a page names them.
pub fn named(typed: &str) -> String {
    let all = servers(typed);
    let first = all.first().map_or("", String::as_str);
    let first = first
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    match all.len() {
        0 | 1 => format!("Server: {first}"),
        n => format!("Servers: {first} and {} more", n - 1),
    }
}

/// Asks one server after another until one answers, first the one that did so last. What the last of them
/// says is told only when none did.
fn any<T>(typed: &str, ask: impl Fn(&str) -> Result<T, String>) -> Result<T, String> {
    static GOOD: Mutex<String> = Mutex::new(String::new());
    let mut all = servers(typed);
    let good = GOOD.lock().map(|g| g.clone()).unwrap_or_default();
    all.sort_by_key(|s| *s != good);
    let mut said = String::from("Choose an Invidious or Piped server first.");
    let many = all.len() > 1;
    for s in all {
        match ask(&s) {
            Ok(v) => {
                if let Ok(mut g) = GOOD.lock() {
                    *g = s;
                }
                return Ok(v);
            }
            Err(e) => said = e,
        }
    }
    Err(if many {
        format!("None of the servers answered. The last one said: {said}")
    } else {
        said
    })
}
fn server() -> Result<String, String> {
    let s = SERVER.lock().map(|s| s.clone()).unwrap_or_default();
    let web = |s: &String| s.starts_with("https://") || s.starts_with("http://");
    let all = servers(&s);
    if s == DIRECT || !all.is_empty() && all.iter().all(web) {
        Ok(s)
    } else {
        Err("Choose an Invidious or Piped server first.".into())
    }
}

pub fn get(url: &str) -> Result<Value, String> {
    let o = Command::new("curl")
        .args([
            "-sSL",
            "--max-time",
            "12",
            "--connect-timeout",
            "5",
            "--write-out",
            "\n%{http_code}",
            "--proto",
            "=http,https",
            "--proto-redir",
            "=http,https",
            "-H",
            "Accept: application/json",
            url,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| "curl is needed to reach the server.".to_string())?;
    if !o.status.success() {
        let reason = match o.status.code() {
            Some(6) => "The server name could not be resolved.",
            Some(28) => "The server timed out.",
            _ => "The server could not be reached.",
        };
        return Err(reason.into());
    }
    response(&o.stdout)
}

fn response(output: &[u8]) -> Result<Value, String> {
    let offset = output
        .iter()
        .rposition(|b| *b == b'\n')
        .ok_or_else(|| "The server did not provide an HTTP status.".to_string())?;
    let (body, status) = (&output[..offset], &output[offset + 1..]);
    let code = std::str::from_utf8(status)
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| "The server returned an invalid HTTP status.".to_string())?;
    if !(200..300).contains(&code) {
        return Err(format!("The server returned HTTP {code}."));
    }
    let value: Value = serde_json::from_slice(body)
        .map_err(|_| "The server returned a page instead of API data.".to_string())?;
    if let Some(error) = value["error"]
        .as_str()
        .or_else(|| value["message"].as_str())
    {
        return Err(refused(error));
    }
    Ok(value)
}

/// For a web address: letters and digits as they are, the rest as %XX.
pub fn escape(q: &str) -> String {
    q.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn search(q: &str) -> Result<Vec<Video>, String> {
    search_at(&server()?, q)
}

pub fn search_at(s: &str, q: &str) -> Result<Vec<Video>, String> {
    if s == DIRECT {
        let value = yt_dlp(&format!("ytsearch20:{}", q.trim()), true, false)?;
        return Ok(direct_list(&value));
    }
    any(s, |s| search_one(s, q))
}
fn search_one(s: &str, q: &str) -> Result<Vec<Video>, String> {
    let q = escape(q.trim());
    let invidious = get(&format!("{s}/api/v1/search?q={q}&type=video"));
    if let Ok(v) = &invidious
        && v.is_array()
    {
        return Ok(invidious_list(v, s));
    }
    let piped = get(&format!("{s}/search?q={q}&filter=videos"));
    if let Ok(v) = &piped
        && v["items"].is_array()
    {
        return Ok(piped_list(v));
    }
    Err(provider_errors(invidious, piped))
}

fn provider_errors(invidious: Result<Value, String>, piped: Result<Value, String>) -> String {
    let reason = |result: Result<Value, String>| {
        result
            .err()
            .unwrap_or_else(|| "Unexpected API data.".into())
    };
    format!("Invidious: {} Piped: {}", reason(invidious), reason(piped))
}

/// Where the sound of a video can be downloaded: AAC in MP4, which the player decodes.
pub fn audio(id: &str) -> Result<String, String> {
    // A song of the queue: a search meanwhile doesn't stop the music.
    details(&server()?, id, true)?
        .audio
        .ok_or_else(|| "This video has no sound that can be played here.".into())
}

/// A video's page: what it is, and where its picture and sound are.
pub fn details_at(s: &str, id: &str) -> Result<Details, String> {
    details(s, id, false)
}
fn details(s: &str, id: &str, patient: bool) -> Result<Details, String> {
    if s == DIRECT {
        let url = youtube_url(id).ok_or("Invalid YouTube video ID.")?;
        let value = yt_dlp(&url, false, patient)?;
        return Ok(direct_details(&value));
    }
    any(s, |s| details_one(s, id))
}
fn details_one(s: &str, id: &str) -> Result<Details, String> {
    let invidious = get(&format!("{s}/api/v1/videos/{}?local=true", escape(id)));
    let v = match invidious {
        Ok(v) if v["adaptiveFormats"].is_array() => v,
        other => match get(&format!("{s}/streams/{}", escape(id))) {
            Ok(v) if v["videoStreams"].is_array() || v["audioStreams"].is_array() => v,
            piped => return Err(provider_errors(other, piped)),
        },
    };
    Ok(if v["adaptiveFormats"].is_array() {
        Details {
            title: v["title"].as_str().unwrap_or("").into(),
            author: v["author"].as_str().unwrap_or("").into(),
            description: v["description"].as_str().unwrap_or("").trim().into(),
            views: v["viewCount"].as_u64().unwrap_or(0),
            seconds: v["lengthSeconds"].as_u64().unwrap_or(0),
            video: invidious_video(&v, s),
            audio: invidious_audio(&v, s),
        }
    } else {
        Details {
            title: v["title"].as_str().unwrap_or("").into(),
            author: v["uploader"].as_str().unwrap_or("").into(),
            description: plain(v["description"].as_str().unwrap_or("")),
            views: v["views"].as_i64().unwrap_or(0).max(0) as u64,
            seconds: v["duration"].as_i64().unwrap_or(0).max(0) as u64,
            video: piped_video(&v),
            audio: piped_audio(&v),
        }
    })
}

/// Only canonical video IDs are turned into direct YouTube URLs.
pub fn youtube_url(id: &str) -> Option<String> {
    (id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
    .then(|| format!("https://www.youtube.com/watch?v={id}"))
}

/// yt-dlp takes a while to start on a slow phone, but this is too long everywhere.
const LONGEST: Duration = Duration::from_secs(90);

/// Runs yt-dlp, one at a time: each takes much memory, and several at once can bring a small phone down.
/// Who asks next ends the one before, whose answer nobody waits for any more. The `patient` wait for their
/// turn instead, and are left to finish.
fn alone(mut cmd: Command, patient: bool, longest: Duration) -> Result<Output, String> {
    static TURN: Mutex<()> = Mutex::new(());
    static NEWEST: AtomicU64 = AtomicU64::new(0);
    let mine = (!patient).then(|| NEWEST.fetch_add(1, Ordering::SeqCst) + 1);
    let old = || mine.is_some_and(|m| m != NEWEST.load(Ordering::SeqCst));
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    if old() {
        return Err(LATER.into());
    }
    let mut c = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // It may start programs too, and they end with it.
        .process_group(0)
        .spawn()
        .map_err(|_| "Install yt-dlp to use Direct YouTube.".to_string())?;
    fn all(from: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut b = vec![];
            if let Some(f) = from {
                let _ = f.take(32 << 20).read_to_end(&mut b);
            }
            b
        })
    }
    let (out, err) = (all(c.stdout.take()), all(c.stderr.take()));
    let start = Instant::now();
    let ended = loop {
        match c.try_wait() {
            Ok(Some(s)) => break Ok(s),
            Ok(None) if old() => break Err(LATER.to_string()),
            Ok(None) if start.elapsed() > longest => {
                break Err("YouTube took too long to answer.".to_string());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => break Err(e.to_string()),
        }
    };
    if ended.is_err() {
        // SAFETY: the group is its own, and it wasn't waited for yet, so the number is still its.
        unsafe { libc::kill(-(c.id() as i32), libc::SIGKILL) };
        let _ = c.wait();
    }
    let (stdout, stderr) = (
        out.join().unwrap_or_default(),
        err.join().unwrap_or_default(),
    );
    Ok(Output {
        status: ended?,
        stdout,
        stderr,
    })
}
const LATER: &str = "Something else was asked for meanwhile.";

fn yt_dlp(input: &str, search: bool, patient: bool) -> Result<Value, String> {
    let mut cmd = Command::new("yt-dlp");
    cmd.args([
        "--ignore-config",
        "--socket-timeout",
        "8",
        "--retries",
        "0",
        "--extractor-retries",
        "0",
        "--skip-download",
        "--dump-single-json",
    ]);
    cmd.arg(if search {
        "--flat-playlist"
    } else {
        "--no-playlist"
    });
    cmd.args(["--", input]);
    let result = alone(cmd, patient, LONGEST)?;
    if !result.status.success() {
        let err = String::from_utf8_lossy(&result.stderr);
        if err.contains("Sign in") {
            return Err(
                "YouTube requires sign-in for this request. Open it in your browser.".into(),
            );
        }
        return Err("yt-dlp could not reach YouTube or read this video. Check the connection and yt-dlp version.".into());
    }
    serde_json::from_slice(&result.stdout)
        .map_err(|_| "yt-dlp did not return valid video data.".into())
}

fn direct_list(value: &Value) -> Vec<Video> {
    value["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let id = entry["id"].as_str()?;
            youtube_url(id)?;
            Some(Video {
                id: id.into(),
                title: entry["title"].as_str()?.into(),
                author: entry["channel"]
                    .as_str()
                    .or_else(|| entry["uploader"].as_str())
                    .unwrap_or("")
                    .into(),
                seconds: entry["duration"].as_f64().unwrap_or(0.0) as u64,
                thumb: entry["thumbnails"]
                    .as_array()
                    .and_then(|v| v.last())
                    .and_then(|v| v["url"].as_str())
                    .unwrap_or("")
                    .into(),
            })
        })
        .collect()
}

fn direct_details(value: &Value) -> Details {
    let formats = value["formats"].as_array().into_iter().flatten();
    let choose = |picture: bool| {
        formats.clone().rev().find_map(|format| {
            let has_picture = format["vcodec"].as_str().is_some_and(|s| s != "none");
            let has_sound = format["acodec"].as_str().is_some_and(|s| s != "none");
            let url = format["url"].as_str()?;
            (has_sound
                && has_picture == picture
                && (!picture || format["height"].as_u64().is_some_and(|h| h <= 720))
                && matches!(format["protocol"].as_str(), Some("https" | "http"))
                && (url.starts_with("https://") || url.starts_with("http://")))
            .then(|| url.to_owned())
        })
    };
    let text = |key: &str| value[key].as_str().unwrap_or("").to_owned();
    Details {
        title: text("title"),
        author: text("uploader"),
        description: text("description"),
        views: value["view_count"].as_u64().unwrap_or(0),
        seconds: value["duration"].as_f64().unwrap_or(0.0) as u64,
        video: choose(true),
        audio: choose(false),
    }
}

/// A web address the server gave, which may be on the server itself.
fn whole(url: &str, server: &str) -> String {
    if url.starts_with('/') {
        format!("{server}{url}")
    } else {
        url.into()
    }
}

/// The number in "720p", to find the sharpest.
fn lines(q: &str) -> u64 {
    q.chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap_or(0)
}

/// Picture and sound in one MP4: what any video player plays.
fn invidious_video(v: &Value, server: &str) -> Option<String> {
    let best = v["formatStreams"].as_array()?.iter().max_by_key(|f| {
        lines(
            f["qualityLabel"]
                .as_str()
                .or(f["resolution"].as_str())
                .unwrap_or(""),
        )
    })?;
    Some(whole(best["url"].as_str()?, server))
}

fn piped_video(v: &Value) -> Option<String> {
    v["videoStreams"]
        .as_array()?
        .iter()
        .filter(|f| f["videoOnly"] == false)
        .max_by_key(|f| lines(f["quality"].as_str().unwrap_or("")))?["url"]
        .as_str()
        .map(String::from)
}

/// Piped's description is a web page's text: its lines, without the tags.
fn plain(html: &str) -> String {
    let html = html.replace("<br>", "\n").replace("<br/>", "\n");
    let mut out = String::new();
    let mut tag = false;
    for c in html.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .trim()
        .into()
}

/// What a server's refusal means for the person: YouTube often turns servers away for a while.
fn refused(e: &str) -> String {
    let e = e.to_lowercase();
    if e.contains("bot") || e.contains("sign in") || e.contains("login") {
        "YouTube turned this server away for now. Another server may work.".into()
    } else if e.contains("unavailable") || e.contains("private") {
        "This video isn't available.".into()
    } else {
        "The server couldn't get this video.".into()
    }
}

fn invidious_list(v: &Value, server: &str) -> Vec<Video> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter(|x| x["type"].as_str().unwrap_or("video") == "video")
        .filter_map(|x| {
            Some(Video {
                id: x["videoId"].as_str()?.into(),
                title: x["title"].as_str()?.into(),
                author: x["author"].as_str().unwrap_or("").into(),
                seconds: x["lengthSeconds"].as_u64().unwrap_or(0),
                thumb: x["videoThumbnails"]
                    .as_array()
                    .and_then(|l| l.iter().find(|t| t["quality"] == "medium"))
                    .and_then(|t| t["url"].as_str())
                    .map(|u| whole(u, server))
                    .unwrap_or_default(),
            })
        })
        .collect()
}

fn piped_list(v: &Value) -> Vec<Video> {
    v["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| {
            let id = x["url"].as_str()?.split("v=").nth(1)?.to_string();
            Some(Video {
                id,
                title: x["title"].as_str()?.into(),
                author: x["uploaderName"].as_str().unwrap_or("").into(),
                seconds: x["duration"].as_i64().unwrap_or(0).max(0) as u64,
                thumb: x["thumbnail"].as_str().unwrap_or("").into(),
            })
        })
        .collect()
}

/// The best AAC sound. With `local=true` the server passes it on itself, so its address may start
/// with "/".
fn invidious_audio(v: &Value, server: &str) -> Option<String> {
    let best = v["adaptiveFormats"]
        .as_array()?
        .iter()
        .filter(|f| {
            f["type"]
                .as_str()
                .is_some_and(|t| t.starts_with("audio/mp4"))
        })
        .max_by_key(|f| {
            f["bitrate"]
                .as_u64()
                .or_else(|| f["bitrate"].as_str().and_then(|b| b.parse().ok()))
                .unwrap_or(0)
        })?;
    let url = best["url"].as_str()?;
    Some(if url.starts_with('/') {
        format!("{server}{url}")
    } else {
        url.into()
    })
}

fn piped_audio(v: &Value) -> Option<String> {
    v["audioStreams"]
        .as_array()?
        .iter()
        .filter(|f| {
            f["mimeType"]
                .as_str()
                .is_some_and(|t| t.starts_with("audio/mp4"))
        })
        .max_by_key(|f| f["bitrate"].as_u64().unwrap_or(0))?["url"]
        .as_str()
        .map(String::from)
}

/// "3:07", or "1:02:03".
pub fn length(s: u64) -> String {
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn http_errors_keep_the_status() {
        assert_eq!(
            response(b"<html>Forbidden</html>\n403").unwrap_err(),
            "The server returned HTTP 403."
        );
        assert!(response(b"<html>Challenge</html>\n200").is_err());
        assert_eq!(
            response(b"{\"items\":[]}\n200").unwrap(),
            json!({"items":[]})
        );
    }

    #[test]
    fn direct_search_and_stream_selection() {
        let results = direct_list(&json!({"entries":[
            {"id":"aqz-KE-bpKQ", "title":"Big Buck Bunny", "channel":"Blender","duration":633.1},
            {"id":"../../local", "title":"Bad ID"}
        ]}));
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].seconds, 633);
        assert_eq!(
            youtube_url(&results[0].id).unwrap(),
            "https://www.youtube.com/watch?v=aqz-KE-bpKQ"
        );
        let details = direct_details(&json!({"formats":[
            {"url":"https://test/muxed","protocol":"https","height":360,"vcodec":"avc1","acodec":"aac"},
            {"url":"https://test/audio","protocol":"https","vcodec":"none","acodec":"aac"},
            {"url":"https://test/video-only","protocol":"https","height":720,"vcodec":"avc1","acodec":"none"},
            {"url":"https://test/hls","protocol":"m3u8","height":720,"vcodec":"avc1","acodec":"aac"}
        ]}));
        assert_eq!(details.video.as_deref(), Some("https://test/muxed"));
        assert_eq!(details.audio.as_deref(), Some("https://test/audio"));
    }

    #[test]
    fn invidious_and_piped_answers() {
        let i = json!([
            {"type": "video", "videoId": "abc", "title": "A song", "author": "Band", "lengthSeconds": 187},
            {"type": "channel", "author": "Band"}
        ]);
        let l = invidious_list(&i, "https://inv.example");
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].id.as_str(), l[0].seconds), ("abc", 187));
        let p = json!({"items": [{"url": "/watch?v=xyz", "title": "B", "uploaderName": "C", "duration": 61}]});
        assert_eq!(piped_list(&p)[0].id, "xyz");
        let v = json!({"adaptiveFormats": [
            {"type": "audio/webm; codecs=\"opus\"", "bitrate": "160000", "url": "/opus"},
            {"type": "audio/mp4; codecs=\"mp4a.40.2\"", "bitrate": "128000", "url": "/latest_version?id=abc&itag=140"},
            {"type": "audio/mp4; codecs=\"mp4a.40.5\"", "bitrate": "48000", "url": "/low"}
        ]});
        assert_eq!(
            invidious_audio(&v, "https://inv.example").as_deref(),
            Some("https://inv.example/latest_version?id=abc&itag=140")
        );
        let p = json!({"audioStreams": [{"mimeType": "audio/mp4", "bitrate": 130000, "url": "https://x/a"}]});
        assert_eq!(piped_audio(&p).as_deref(), Some("https://x/a"));
        assert_eq!(escape("a b&c"), "a%20b%26c");
        let v = json!({"adaptiveFormats": [], "title": "T", "formatStreams": [
            {"qualityLabel": "360p", "url": "/low"}, {"qualityLabel": "720p", "url": "/high"}]});
        assert_eq!(
            invidious_video(&v, "https://i").as_deref(),
            Some("https://i/high")
        );
        let p = json!({"videoStreams": [
            {"videoOnly": true, "quality": "1080p", "url": "a"}, {"videoOnly": false, "quality": "360p", "url": "b"}]});
        assert_eq!(piped_video(&p).as_deref(), Some("b"));
        assert_eq!(
            plain("One &amp; two<br>three <a href=\"x\">link</a>"),
            "One & two\nthree link"
        );
        assert!(
            refused("SignInConfirmNotBotException: Sign in to confirm").contains("Another server")
        );
        assert_eq!(
            (length(187), length(3723)),
            ("3:07".into(), "1:02:03".into())
        );
        assert_eq!(
            servers(" https://a.example/, https://b.example\nhttps://a.example "),
            ["https://a.example", "https://b.example"]
        );
        assert_eq!(
            named("https://a.example https://b.example"),
            "Servers: a.example and 1 more"
        );
        // The next one is asked when one fails, and from then on it is the first.
        let asked = Mutex::new(vec![]);
        let ask = |s: &str| {
            asked.lock().unwrap().push(s.to_owned());
            if s == "https://up.example" {
                Ok(1)
            } else {
                Err("HTTP 502".to_owned())
            }
        };
        let both = "https://down.example https://up.example";
        assert_eq!((any(both, ask), any(both, ask)), (Ok(1), Ok(1)));
        assert_eq!(
            *asked.lock().unwrap(),
            [
                "https://down.example",
                "https://up.example",
                "https://up.example"
            ]
        );
        assert!(any("https://down.example", ask).unwrap_err() == "HTTP 502");
        set_server("https://a.example, nonsense");
        assert!(server().is_err());
        set_server("ftp://nope");
        assert!(search("x").is_err());
    }
}

#[cfg(test)]
#[test]
fn one_yt_dlp_at_a_time() {
    let sh = |t: &str| {
        let mut c = Command::new("sh");
        c.args(["-c", t]);
        c
    };
    let long = Duration::from_secs(20);
    let start = Instant::now();
    let first = std::thread::spawn(move || alone(sh("sleep 15 & sleep 15"), false, long));
    std::thread::sleep(Duration::from_millis(400));
    let o = alone(sh("echo two"), false, long).unwrap();
    assert_eq!(o.stdout, b"two\n");
    assert_eq!(first.join().unwrap().unwrap_err(), LATER);
    // One that waits for its turn is left to finish.
    let song = std::thread::spawn(move || alone(sh("sleep 1; echo song"), true, long));
    std::thread::sleep(Duration::from_millis(400));
    assert!(alone(sh("true"), false, long).unwrap().status.success());
    assert_eq!(song.join().unwrap().unwrap().stdout, b"song\n");
    let e = alone(sh("sleep 15"), false, Duration::from_millis(100)).unwrap_err();
    assert!(e.contains("too long"));
    assert!(
        start.elapsed() < Duration::from_secs(12),
        "nothing was waited for"
    );
}
