use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc::Sender, Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::blocking::Client;
use serde::Deserialize;

const FAST_TOKEN_FALLBACK: &str = "YXNkZmFzZGxmbnNkYWZoYXNkZmhrYWxm";
const MEASURE_FOR: Duration = Duration::from_secs(7);
const PING_SAMPLES: usize = 20;
const PING_TIMEOUT: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy)]
struct PingStats {
    ping_ms: f64,
    jitter_ms: f64,
    loss_percent: f64,
}

#[derive(Clone, serde::Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeedProgress {
    pub id: String,
    pub phase: String,
    pub ping_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub loss_percent: Option<f64>,
    pub down_mbps: Option<f64>,
    pub up_mbps: Option<f64>,
    pub server: Option<String>,
    pub location: Option<String>,
    pub error: Option<String>,
}

impl SpeedProgress {
    pub fn idle() -> Self {
        Self {
            id: String::new(),
            phase: "idle".into(),
            ping_ms: None,
            jitter_ms: None,
            loss_percent: None,
            down_mbps: None,
            up_mbps: None,
            server: None,
            location: None,
            error: None,
        }
    }

    /// Fills what this update leaves out with what an earlier one said.
    pub fn keep(self, known: Self) -> Self {
        Self {
            ping_ms: self.ping_ms.or(known.ping_ms),
            jitter_ms: self.jitter_ms.or(known.jitter_ms),
            loss_percent: self.loss_percent.or(known.loss_percent),
            down_mbps: self.down_mbps.or(known.down_mbps),
            up_mbps: self.up_mbps.or(known.up_mbps),
            server: self.server.or(known.server),
            location: self.location.or(known.location),
            ..self
        }
    }
}

struct Live {
    bytes: AtomicU64,
    started: Instant,
    stop: AtomicBool,
    last_emit: Mutex<Instant>,
}

/// Counts bytes as they move and publishes the running speed, so the gauge follows the
/// transfer instead of jumping when a whole request finishes.
#[derive(Clone)]
struct Meter {
    live: std::sync::Arc<Live>,
    updates: Sender<SpeedProgress>,
    id: String,
    phase: String,
    quality: Option<PingStats>,
    other: Option<f64>,
}

impl Meter {
    fn add(&self, bytes: u64) {
        self.live.bytes.fetch_add(bytes, Ordering::Relaxed);
        let mut last = self.live.last_emit.lock().unwrap();
        if last.elapsed() < Duration::from_millis(180) {
            return;
        }
        *last = Instant::now();
        drop(last);
        let rate = mbps(self.live.bytes.load(Ordering::Relaxed), self.live.started);
        let (down, up) = if self.phase == "upload" {
            (self.other, Some(rate))
        } else {
            (Some(rate), None)
        };
        emit_phase(
            &self.updates,
            &self.id,
            &self.phase,
            self.quality,
            self.quality.map(|value| value.ping_ms),
            down,
            up,
        );
    }
}

/// Zero bytes, counted into the meter as the HTTP client pulls them.
struct UploadBody {
    left: u64,
    meter: Meter,
}

impl Read for UploadBody {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let count = (buf.len() as u64).min(self.left) as usize;
        buf[..count].fill(0);
        self.left -= count as u64;
        if count > 0 {
            self.meter.add(count as u64);
        }
        Ok(count)
    }
}

const UPLOAD_CHUNK: u64 = 1_500_000;

fn upload_body(meter: &Meter) -> reqwest::blocking::Body {
    reqwest::blocking::Body::sized(
        UploadBody {
            left: UPLOAD_CHUNK,
            meter: meter.clone(),
        },
        UPLOAD_CHUNK,
    )
}

fn client() -> Result<Client, String> {
    Client::builder()
        .user_agent("AstroDeck")
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| "Couldn't start the speed test".to_string())
}

fn ping_client() -> Result<Client, String> {
    Client::builder()
        .user_agent("AstroDeck")
        .connect_timeout(PING_TIMEOUT)
        .timeout(PING_TIMEOUT)
        .build()
        .map_err(|_| "Couldn't start the speed test".to_string())
}

fn emit(updates: &Sender<SpeedProgress>, progress: SpeedProgress) {
    let _ = updates.send(progress);
}

fn mbps(bytes: u64, started: Instant) -> f64 {
    let seconds = started.elapsed().as_secs_f64().max(0.05);
    (bytes as f64) * 8.0 / seconds / 1_000_000.0
}

fn median(mut samples: Vec<f64>) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    samples[samples.len() / 2]
}

fn cancelled(flag: &AtomicBool) -> bool {
    flag.load(Ordering::Relaxed)
}

pub fn run_speed_test(
    updates: Sender<SpeedProgress>,
    id: String,
    provider: String,
    flag: Arc<AtomicBool>,
) -> Result<(), String> {
    let result = match provider.as_str() {
        "cloudflare" => run_cloudflare(&updates, &id, &flag),
        "fast" => run_fast(&updates, &id, &flag),
        "bredbandskollen" => run_bredbandskollen(&updates, &id, &flag),
        _ => Err("Pick Cloudflare, Fast.com, or Bredbandskollen".to_string()),
    };
    if cancelled(&flag) {
        return Ok(());
    }
    if let Err(message) = &result {
        emit(
            &updates,
            SpeedProgress {
                id,
                phase: "error".to_string(),
                ping_ms: None,
                jitter_ms: None,
                loss_percent: None,
                down_mbps: None,
                up_mbps: None,
                server: None,
                location: None,
                error: Some(message.clone()),
            },
        );
    }
    result
}

fn run_cloudflare(
    updates: &Sender<SpeedProgress>,
    id: &str,
    flag: &AtomicBool,
) -> Result<(), String> {
    let http = client()?;
    let ping_http = ping_client()?;
    let base = "https://speed.cloudflare.com";
    emit_place(
        updates,
        id,
        "ping",
        None,
        None,
        None,
        None,
        "Cloudflare",
        "",
    );
    let quality = measure_ping(flag, || {
        ping_once(&ping_http, &format!("{base}/__down?bytes=0"))
    })?;
    if cancelled(flag) {
        return Ok(());
    }
    emit_phase(
        updates,
        id,
        "download",
        Some(quality),
        Some(quality.ping_ms),
        None,
        None,
    );
    let down = transfer(
        updates,
        id,
        flag,
        "download",
        Some(quality),
        None,
        3,
        |_, meter| {
            let response = http
                .get(format!(
                    "{base}/__down?bytes=25000000&nonce={}",
                    rand_token()
                ))
                .send()
                .map_err(|_| "Download test failed".to_string())?;
            read_body(response, meter.live.started + MEASURE_FOR, meter)
        },
    )?;
    if cancelled(flag) {
        return Ok(());
    }
    emit_phase(
        updates,
        id,
        "upload",
        Some(quality),
        Some(quality.ping_ms),
        Some(down),
        None,
    );
    let up = transfer(
        updates,
        id,
        flag,
        "upload",
        Some(quality),
        Some(down),
        2,
        |_, meter| {
            let response = http
                .post(format!("{base}/__up"))
                .body(upload_body(meter))
                .send()
                .map_err(|_| "Upload test failed".to_string())?;
            if !response.status().is_success() {
                return Err("Upload test failed".to_string());
            }
            Ok(())
        },
    )?;
    emit_phase(
        updates,
        id,
        "done",
        Some(quality),
        Some(quality.ping_ms),
        Some(down),
        Some(up),
    );
    Ok(())
}

fn run_fast(updates: &Sender<SpeedProgress>, id: &str, flag: &AtomicBool) -> Result<(), String> {
    let http = client()?;
    let ping_http = ping_client()?;
    emit_phase(updates, id, "ping", None, None, None, None);
    let target = fast_target(&http)?;
    emit_place(
        updates,
        id,
        "ping",
        None,
        None,
        None,
        None,
        &target.server,
        &target.location,
    );
    if !https_host(&target.url, ".nflxvideo.net") {
        return Err("Fast.com didn't respond".to_string());
    }
    let quality = measure_ping(flag, || ping_once(&ping_http, &with_range(&target.url, 0)?))?;
    if cancelled(flag) {
        return Ok(());
    }
    emit_phase(
        updates,
        id,
        "download",
        Some(quality),
        Some(quality.ping_ms),
        None,
        None,
    );
    let down = transfer(
        updates,
        id,
        flag,
        "download",
        Some(quality),
        None,
        3,
        |until, meter| {
            let response = http
                .get(with_range(&target.url, 25_000_000)?)
                .send()
                .map_err(|_| "Download test failed".to_string())?;
            read_body(response, until, meter)
        },
    )?;
    if cancelled(flag) {
        return Ok(());
    }
    emit_phase(
        updates,
        id,
        "upload",
        Some(quality),
        Some(quality.ping_ms),
        Some(down),
        None,
    );
    let up = transfer(
        updates,
        id,
        flag,
        "upload",
        Some(quality),
        Some(down),
        2,
        |_until, meter| {
            let response = http
                .post(with_range(&target.url, 0)?)
                .body(upload_body(meter))
                .send()
                .map_err(|_| "Upload test failed".to_string())?;
            if !response.status().is_success() {
                return Err("Upload test failed".to_string());
            }
            Ok(())
        },
    )?;
    emit_phase(
        updates,
        id,
        "done",
        Some(quality),
        Some(quality.ping_ms),
        Some(down),
        Some(up),
    );
    Ok(())
}

fn run_bredbandskollen(
    updates: &Sender<SpeedProgress>,
    id: &str,
    flag: &AtomicBool,
) -> Result<(), String> {
    let http = client()?;
    let ping_http = ping_client()?;
    emit_phase(updates, id, "ping", None, None, None, None);
    let settings: BbkServers = http
        .get("https://frontend.bredbandskollen.se/api/servers")
        .send()
        .and_then(|response| response.error_for_status())
        .and_then(|response| response.json())
        .map_err(|_| "Bredbandskollen didn't respond".to_string())?;
    let server = settings
        .servers
        .iter()
        .find(|server| {
            server.kind == "ipv4"
                && server.tlsport == 443
                && server.url.contains("anycast")
                && bbk_host(&server.url)
        })
        .or_else(|| {
            settings.servers.iter().find(|server| {
                server.kind == "ipv4" && server.tlsport == 443 && bbk_host(&server.url)
            })
        })
        .ok_or_else(|| "Bredbandskollen didn't respond".to_string())?;
    let host = server.url.clone();
    let name = server.name.clone();
    let ticket = bbk_ticket(&http, &host, &settings.hashkey)?;
    let (server_name, location) = bbk_place(&ticket, &name);
    emit_place(
        updates,
        id,
        "ping",
        None,
        None,
        None,
        None,
        &server_name,
        &location,
    );
    let quality = measure_ping(flag, || {
        let url = format!("https://{host}/pingpong/1?t={ticket}");
        ping_once(&ping_http, &url)
    })?;
    if cancelled(flag) {
        return Ok(());
    }
    emit_phase(
        updates,
        id,
        "download",
        Some(quality),
        Some(quality.ping_ms),
        None,
        None,
    );
    let down = transfer(
        updates,
        id,
        flag,
        "download",
        Some(quality),
        None,
        3,
        |until, meter| {
            let url = format!(
                "https://{host}/bigfile.bin?t={ticket}&len=8000000&id=1&b={}",
                rand_token()
            );
            let response = http
                .get(url)
                .send()
                .map_err(|_| "Download test failed".to_string())?;
            read_body(response, until, meter)
        },
    )?;
    if cancelled(flag) {
        return Ok(());
    }
    emit_phase(
        updates,
        id,
        "upload",
        Some(quality),
        Some(quality.ping_ms),
        Some(down),
        None,
    );
    let up = transfer(
        updates,
        id,
        flag,
        "upload",
        Some(quality),
        Some(down),
        2,
        |_until, meter| {
            let url = format!(
                "https://{host}/cgi/upload.cgi?t={ticket}&id=1&b={}",
                rand_token()
            );
            let response = http
                .post(url)
                .body(upload_body(meter))
                .send()
                .map_err(|_| "Upload test failed".to_string())?;
            if !response.status().is_success() {
                return Err("Upload test failed".to_string());
            }
            Ok(())
        },
    )?;
    emit_phase(
        updates,
        id,
        "done",
        Some(quality),
        Some(quality.ping_ms),
        Some(down),
        Some(up),
    );
    Ok(())
}

fn emit_phase(
    updates: &Sender<SpeedProgress>,
    id: &str,
    phase: &str,
    quality: Option<PingStats>,
    ping_ms: Option<f64>,
    down_mbps: Option<f64>,
    up_mbps: Option<f64>,
) {
    emit(
        updates,
        SpeedProgress {
            id: id.to_string(),
            phase: phase.to_string(),
            ping_ms,
            jitter_ms: quality.map(|value| value.jitter_ms),
            loss_percent: quality.map(|value| value.loss_percent),
            down_mbps,
            up_mbps,
            server: None,
            location: None,
            error: None,
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn emit_place(
    updates: &Sender<SpeedProgress>,
    id: &str,
    phase: &str,
    quality: Option<PingStats>,
    ping_ms: Option<f64>,
    down_mbps: Option<f64>,
    up_mbps: Option<f64>,
    server: &str,
    location: &str,
) {
    emit(
        updates,
        SpeedProgress {
            id: id.to_string(),
            phase: phase.to_string(),
            ping_ms,
            jitter_ms: quality.map(|value| value.jitter_ms),
            loss_percent: quality.map(|value| value.loss_percent),
            down_mbps,
            up_mbps,
            server: Some(server.to_string()).filter(|value| !value.is_empty()),
            location: Some(location.to_string()).filter(|value| !value.is_empty()),
            error: None,
        },
    );
}

fn measure_ping(
    flag: &AtomicBool,
    mut once: impl FnMut() -> Result<f64, String>,
) -> Result<PingStats, String> {
    let mut samples = Vec::new();
    let mut lost = 0usize;
    for _ in 0..PING_SAMPLES {
        if cancelled(flag) {
            return Ok(PingStats {
                ping_ms: 0.0,
                jitter_ms: 0.0,
                loss_percent: 0.0,
            });
        }
        match once() {
            Ok(sample) => samples.push(sample),
            Err(_) => lost += 1,
        }
    }
    if samples.is_empty() {
        return Err("Ping test failed".to_string());
    }
    Ok(PingStats {
        ping_ms: median(samples.clone()),
        jitter_ms: jitter(&samples),
        loss_percent: (lost as f64 / PING_SAMPLES as f64) * 100.0,
    })
}

fn jitter(samples: &[f64]) -> f64 {
    if samples.len() < 2 {
        return 0.0;
    }
    let mut total = 0.0;
    for index in 1..samples.len() {
        total += (samples[index] - samples[index - 1]).abs();
    }
    total / (samples.len() - 1) as f64
}

fn ping_once(http: &Client, url: &str) -> Result<f64, String> {
    let started = Instant::now();
    let response = http
        .get(url)
        .send()
        .map_err(|_| "Ping test failed".to_string())?;
    if !response.status().is_success() {
        return Err("Ping test failed".to_string());
    }
    let _ = response.bytes();
    Ok(started.elapsed().as_secs_f64() * 1000.0)
}

#[allow(clippy::too_many_arguments)]
fn transfer(
    updates: &Sender<SpeedProgress>,
    id: &str,
    flag: &AtomicBool,
    phase: &str,
    quality: Option<PingStats>,
    other: Option<f64>,
    workers: usize,
    transfer_once: impl Fn(Instant, &Meter) -> Result<(), String> + Sync,
) -> Result<f64, String> {
    let meter = Meter {
        live: std::sync::Arc::new(Live {
            bytes: AtomicU64::new(0),
            started: Instant::now(),
            stop: AtomicBool::new(false),
            last_emit: Mutex::new(Instant::now() - Duration::from_secs(1)),
        }),
        updates: updates.clone(),
        id: id.to_string(),
        phase: phase.to_string(),
        quality,
        other,
    };
    let live = &meter.live;
    let error = Mutex::new(None::<String>);
    let until = live.started + MEASURE_FOR;
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                if cancelled(flag) || live.stop.load(Ordering::Relaxed) || Instant::now() >= until {
                    return;
                }
                if let Err(message) = transfer_once(until, &meter) {
                    let mut slot = error.lock().unwrap();
                    if slot.is_none() {
                        *slot = Some(message);
                    }
                    drop(slot);
                    live.stop.store(true, Ordering::Relaxed);
                    return;
                }
            });
        }
    });
    if let Some(message) = error.lock().unwrap().clone() {
        if !cancelled(flag) {
            return Err(message);
        }
    }
    Ok(mbps(live.bytes.load(Ordering::Relaxed), live.started))
}

fn read_body(
    mut response: reqwest::blocking::Response,
    until: Instant,
    meter: &Meter,
) -> Result<(), String> {
    if !response.status().is_success() {
        return Err("Download test failed".to_string());
    }
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    if Instant::now() >= until {
        return Ok(());
    }
    loop {
        match response.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(read) => {
                total += read as u64;
                meter.add(read as u64);
                if Instant::now() >= until {
                    return Ok(());
                }
            }
            Err(_) => {
                if total > 0 {
                    return Ok(());
                }
                return Err("Download test failed".to_string());
            }
        }
    }
}

struct FastPick {
    url: String,
    server: String,
    location: String,
}

fn fast_target(http: &Client) -> Result<FastPick, String> {
    let token = fast_token(http);
    let url =
        format!("https://api.fast.com/netflix/speedtest/v2?https=true&token={token}&urlCount=1");
    let response: FastResponse = http
        .get(url)
        .send()
        .and_then(|response| response.error_for_status())
        .and_then(|response| response.json())
        .map_err(|_| "Fast.com didn't respond".to_string())?;
    let target = response
        .targets
        .into_iter()
        .next()
        .ok_or_else(|| "Fast.com didn't respond".to_string())?;
    let server = fast_server_name(&target.url);
    let location = match target.location {
        Some(place) => match (place.city, place.country) {
            (Some(city), Some(country)) if !city.is_empty() && !country.is_empty() => {
                format!("{city}, {country}")
            }
            (Some(city), _) if !city.is_empty() => city,
            _ => String::new(),
        },
        None => String::new(),
    };
    Ok(FastPick {
        url: target.url,
        server,
        location,
    })
}

fn fast_server_name(url: &str) -> String {
    let host = reqwest::Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(str::to_string))
        .unwrap_or_default();
    host.split('.')
        .next()
        .unwrap_or(&host)
        .split('-')
        .find(|part| {
            part.len() >= 5
                && part.chars().take(3).all(|ch| ch.is_ascii_alphabetic())
                && part.chars().skip(3).all(|ch| ch.is_ascii_digit())
        })
        .unwrap_or("Fast.com")
        .to_string()
}

fn bbk_place(ticket: &str, fallback_name: &str) -> (String, String) {
    let site: String = ticket
        .chars()
        .take_while(|ch| ch.is_ascii_alphabetic())
        .collect();
    let city = match site.as_str() {
        "sth" => "Stockholm",
        "gbg" => "Gothenburg",
        "mmo" => "Malmö",
        "osl" => "Oslo",
        "svl" => "Sundsvall",
        "ume" => "Umeå",
        "htz" => "Helsinki",
        _ => "",
    };
    let location = if city.is_empty() {
        fallback_name.to_string()
    } else {
        city.to_string()
    };
    (site, location)
}

fn fast_token(http: &Client) -> String {
    let page = http.get("https://fast.com/").send().ok();
    let Some(page) = page else {
        return FAST_TOKEN_FALLBACK.to_string();
    };
    let Ok(html) = page.text() else {
        return FAST_TOKEN_FALLBACK.to_string();
    };
    let Some(src) = html.split("src=\"").find_map(|part| {
        let candidate = part.split('"').next().unwrap_or("");
        candidate
            .starts_with("/app-")
            .then(|| candidate.to_string())
    }) else {
        return FAST_TOKEN_FALLBACK.to_string();
    };
    let script = http
        .get(format!("https://fast.com{src}"))
        .send()
        .and_then(|response| response.text())
        .unwrap_or_default();
    script
        .split("token:\"")
        .nth(1)
        .and_then(|part| part.split('"').next())
        .filter(|token| !token.is_empty())
        .unwrap_or(FAST_TOKEN_FALLBACK)
        .to_string()
}

fn with_range(url: &str, end: u64) -> Result<String, String> {
    let (path, query) = url.split_once('?').ok_or("Fast.com didn't respond")?;
    Ok(format!("{path}/range/0-{end}?{query}"))
}

fn https_host(url: &str, suffix: &str) -> bool {
    reqwest::Url::parse(url)
        .ok()
        .filter(|parsed| parsed.scheme() == "https")
        .and_then(|parsed| parsed.host_str().map(|host| host.ends_with(suffix)))
        .unwrap_or(false)
}

fn bbk_host(host: &str) -> bool {
    host.ends_with(".mserver.bredbandskollen.se")
        && host
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '.' || ch == '-')
}

fn bbk_ticket(http: &Client, host: &str, key: &str) -> Result<String, String> {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("key", key)
        .append_pair("host", "frontend.bredbandskollen.se")
        .finish();
    let response: BbkTicket = http
        .get(format!("https://{host}/ticket?{query}"))
        .send()
        .and_then(|response| response.error_for_status())
        .and_then(|response| response.json())
        .map_err(|_| "Bredbandskollen didn't respond".to_string())?;
    if response.ticket.is_empty() {
        return Err("Bredbandskollen didn't respond".to_string());
    }
    Ok(response.ticket)
}

fn rand_token() -> u64 {
    Instant::now().elapsed().as_nanos() as u64
}

#[derive(Deserialize)]
struct FastResponse {
    targets: Vec<FastTarget>,
}

#[derive(Deserialize)]
struct FastTarget {
    url: String,
    location: Option<FastLocation>,
}

#[derive(Deserialize)]
struct FastLocation {
    city: Option<String>,
    country: Option<String>,
}

#[derive(Deserialize)]
struct BbkServers {
    hashkey: String,
    servers: Vec<BbkServer>,
}

#[derive(Deserialize)]
struct BbkServer {
    url: String,
    name: String,
    #[serde(rename = "type")]
    kind: String,
    tlsport: u16,
}

#[derive(Deserialize)]
struct BbkTicket {
    ticket: String,
}
