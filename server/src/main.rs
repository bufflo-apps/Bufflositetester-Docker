// BuffloSiteTester Docker v6 (6.0.0) — Desktop BuffloSiteTester v12 (0.12.0) 메뉴·검색 아래·2단 설정/결과 탭, 기능은 v5 그대로
// 화면(server/static)과 엔진(oha 1.16.0 소스 포함 + 내장), 하위 페이지
// 크롤(crawl.rs), 이력/예약 SQLite는 Desktop v6과 같습니다. Tauri 명령
// (invoke)을 같은 이름의 HTTP API(POST /api/invoke)로 바꿔 브라우저에서
// 씁니다. 크롤러는 v6에서 '어떤 사이트는 되고 어떤 사이트는 안 되던'
// 원인을 고쳤습니다 (crawl.rs 머리말 참고).
// v4: 하위 페이지 전부 검색해서 테스트 — 시작 URL에서 같은 호스트 링크와
// sitemap.xml을 따라가 하위 페이지를 전부 찾고(crawl.rs), 페이지마다
// 같은 설정으로 부하 테스트해 이력에 페이지별로 저장합니다.
// 원래 따로 있던 site-tester(웹서버 + 외부 oha 호출)를 데스크톱 앱으로 되살리고
// oha 1.16.0 소스를 vendor/oha-1.16.0 에 포함해 같이 빌드합니다.
//  - 엔진 1: oha 1.16.0 (권장) — oha 소스(https://docs.rs/crate/oha/1.16.0/source/src/)를
//    path 의존성으로 넣어 앱과 함께 컴파일하고, 라이브러리(oha::Opts / oha::run)로
//    앱 안에서 직접 실행합니다. 따로 oha를 설치할 필요가 없습니다.
//    결과는 --output-format json 과 같은 JSON을 임시 파일로 받아 그대로 씁니다.
//  - 엔진 2: 내장 — 같은 모양의 결과를 만드는 스레드 기반 부하 엔진입니다.
//    (HTTP/2·자체서명 인증서는 oha 엔진에서만 됩니다)
// 이력/예약은 원래 site-tester와 같은 SQLite 테이블(test_runs/test_schedules)에 저장합니다.

use chrono::Local;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod crawl;

pub const OHA_VERSION: &str = "1.16.0";

static CANCEL: AtomicBool = AtomicBool::new(false);
static OHA_RUNNING: AtomicBool = AtomicBool::new(false);
// 상단 빈공간 실행 상태 표시용: 지금 테스트가 도는지, 언제 시작/종료했는지,
// 마지막 결과가 완료/실패/중단 중 무엇인지. 화면이 test_status로 읽어갑니다.
static TEST_RUNNING_COUNT: AtomicI64 = AtomicI64::new(0);
static TEST_STARTED_AT: AtomicI64 = AtomicI64::new(0);
static TEST_FINISHED_AT: AtomicI64 = AtomicI64::new(0);
static TEST_LAST_RESULT: AtomicI64 = AtomicI64::new(0); // 0 없음, 1 완료, 2 실패, 3 중단

fn data_dir() -> PathBuf {
    if let Ok(x) = std::env::var("BUFFLO_DATA_DIR") {
        if !x.is_empty() {
            return PathBuf::from(x);
        }
    }
    if let Ok(x) = std::env::var("XDG_DATA_HOME") {
        if !x.is_empty() {
            return PathBuf::from(x).join("bufflositetester");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".local/share/bufflositetester")
}

fn db_path() -> PathBuf {
    data_dir().join("tests.db")
}

fn open_db() -> rusqlite::Result<Connection> {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let conn = Connection::open(db_path())?;
    conn.busy_timeout(Duration::from_secs(5))?;
    Ok(conn)
}

fn init_db() {
    if let Ok(conn) = open_db() {
        let _ = conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS test_runs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL DEFAULT '', url TEXT NOT NULL,
                method TEXT NOT NULL DEFAULT 'GET', mode TEXT NOT NULL DEFAULT 'count',
                count_or_sec INTEGER NOT NULL DEFAULT 100, concurrency INTEGER NOT NULL DEFAULT 10,
                repeat_idx INTEGER NOT NULL DEFAULT 1, requests_per_sec REAL NOT NULL DEFAULT 0,
                total_sec REAL NOT NULL DEFAULT 0, fastest_ms REAL NOT NULL DEFAULT 0,
                slowest_ms REAL NOT NULL DEFAULT 0, average_ms REAL NOT NULL DEFAULT 0,
                success_rate REAL NOT NULL DEFAULT 0, raw_json TEXT NOT NULL,
                created_at TEXT NOT NULL, engine TEXT NOT NULL DEFAULT 'oha');
             CREATE TABLE IF NOT EXISTS test_schedules (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL DEFAULT '', url TEXT NOT NULL,
                method TEXT NOT NULL DEFAULT 'GET', mode TEXT NOT NULL DEFAULT 'count',
                count_or_sec INTEGER NOT NULL DEFAULT 100, concurrency INTEGER NOT NULL DEFAULT 10,
                repeat_count INTEGER NOT NULL DEFAULT 1, run_at TEXT NOT NULL DEFAULT '',
                interval_sec INTEGER NOT NULL DEFAULT 0, enabled INTEGER NOT NULL DEFAULT 1,
                last_run_at TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL,
                req_json TEXT NOT NULL DEFAULT '{}');
             CREATE TABLE IF NOT EXISTS saved_sites (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL DEFAULT '', url TEXT NOT NULL UNIQUE,
                req_json TEXT NOT NULL DEFAULT '{}',
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
                last_used_at TEXT NOT NULL DEFAULT '');
             CREATE TABLE IF NOT EXISTS saved_pages (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                site_id INTEGER NOT NULL, url TEXT NOT NULL,
                title TEXT NOT NULL DEFAULT '', status INTEGER NOT NULL DEFAULT 0,
                depth INTEGER NOT NULL DEFAULT 0, selected INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
                UNIQUE(site_id,url));
             CREATE INDEX IF NOT EXISTS idx_saved_pages_site ON saved_pages(site_id);",
        );
        // 옛 site-tester DB를 그대로 가져온 경우 없는 열만 보탭니다.
        for (table, col, ddl) in [
            (
                "test_runs",
                "engine",
                "ALTER TABLE test_runs ADD COLUMN engine TEXT NOT NULL DEFAULT 'oha'",
            ),
            (
                "test_schedules",
                "req_json",
                "ALTER TABLE test_schedules ADD COLUMN req_json TEXT NOT NULL DEFAULT '{}'",
            ),
        ] {
            let has: bool = conn
                .prepare(&format!("PRAGMA table_info({table})"))
                .and_then(|mut st| {
                    let names = st.query_map([], |r| r.get::<_, String>(1))?;
                    Ok(names.flatten().any(|n| n == col))
                })
                .unwrap_or(false);
            if !has {
                let _ = conn.execute(ddl, []);
            }
        }
    }
}

#[derive(Deserialize, Serialize, Clone, Default)]
pub struct RunReq {
    pub name: Option<String>,
    pub url: String,
    pub method: Option<String>,
    pub mode: Option<String>, // count | duration
    pub count_or_sec: Option<i64>,
    pub concurrency: Option<i64>,
    pub repeat_count: Option<i64>,
    pub engine: Option<String>, // oha | builtin
    pub qps: Option<f64>,
    pub headers: Option<String>, // 한 줄에 "이름: 값"
    pub body: Option<String>,
    pub content_type: Option<String>,
    pub timeout_sec: Option<f64>,
    pub redirect: Option<i64>,
    pub insecure: Option<bool>,
    pub http2: Option<bool>,
    pub disable_keepalive: Option<bool>,
    // v4: 하위 페이지 전부 테스트
    pub crawl: Option<bool>,
    pub crawl_max_pages: Option<i64>,
    pub crawl_max_depth: Option<i64>,
    pub crawl_sitemap: Option<bool>,
    /// 검색 결과에서 고른 페이지들. 비어 있지 않으면 이 페이지들만 테스트합니다.
    pub urls: Option<Vec<String>>,
}

impl RunReq {
    fn method(&self) -> String {
        let m = self
            .method
            .clone()
            .unwrap_or_else(|| "GET".into())
            .to_uppercase();
        if matches!(
            m.as_str(),
            "GET" | "POST" | "PUT" | "DELETE" | "HEAD" | "PATCH"
        ) {
            m
        } else {
            "GET".into()
        }
    }
    fn mode(&self) -> String {
        if self.mode.as_deref() == Some("duration") {
            "duration".into()
        } else {
            "count".into()
        }
    }
    fn conc(&self) -> i64 {
        self.concurrency.unwrap_or(10).clamp(1, 500)
    }
    fn count_or_sec(&self) -> i64 {
        if self.mode() == "duration" {
            self.count_or_sec.unwrap_or(10).clamp(1, 300)
        } else {
            self.count_or_sec.unwrap_or(100).clamp(1, 100_000)
        }
    }
    fn header_pairs(&self) -> Vec<(String, String)> {
        self.headers
            .clone()
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .filter(|(k, _)| !k.is_empty())
            .collect()
    }
}

// ---------- oha 1.16.0 (소스 포함, 같이 빌드) ----------
//
// oha 소스는 vendor/oha-1.16.0 에 들어 있고 src-tauri/Cargo.toml 의
// path 의존성으로 앱과 함께 컴파일됩니다. 실행 파일이나 설치 버튼이
// 따로 필요 없습니다. 화면 맨 위에는 그 사실을 그대로 표시합니다.

fn oha_status() -> Value {
    json!({"found": true, "bundled": true,
           "path": "vendor/oha-1.16.0 (소스 포함, 같이 빌드)",
           "version": format!("oha {OHA_VERSION}"), "pinned": OHA_VERSION})
}

// ---------- 실행 ----------

fn save_run(
    req: &RunReq,
    engine: &str,
    repeat_idx: i64,
    parsed: &Value,
    raw: &str,
) -> Result<Value, String> {
    let sum = &parsed["summary"];
    let rps = sum["requestsPerSec"].as_f64().unwrap_or(0.0);
    let total_sec = sum["total"].as_f64().unwrap_or(0.0);
    let fastest_ms = sum["fastest"].as_f64().unwrap_or(0.0) * 1000.0;
    let slowest_ms = sum["slowest"].as_f64().unwrap_or(0.0) * 1000.0;
    let average_ms = sum["average"].as_f64().unwrap_or(0.0) * 1000.0;
    let success_rate = sum["successRate"].as_f64().unwrap_or(0.0) * 100.0;
    let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let name = req
        .name
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| req.url.clone());
    let conn = open_db().map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO test_runs (name,url,method,mode,count_or_sec,concurrency,repeat_idx,requests_per_sec,total_sec,fastest_ms,slowest_ms,average_ms,success_rate,raw_json,created_at,engine)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
        params![name, req.url, req.method(), req.mode(), req.count_or_sec(), req.conc(), repeat_idx,
                rps, total_sec, fastest_ms, slowest_ms, average_ms, success_rate, raw, now, engine],
    ).map_err(|e| e.to_string())?;
    Ok(json!({"id": conn.last_insert_rowid(), "engine": engine,
              "requests_per_sec": rps, "total_sec": total_sec, "fastest_ms": fastest_ms,
              "slowest_ms": slowest_ms, "average_ms": average_ms, "success_rate": success_rate,
              "data": parsed}))
}

fn run_oha_once(req: &RunReq, repeat_idx: i64) -> Result<Value, String> {
    use clap::Parser;

    // oha CLI와 같은 인자를 만들어 라이브러리 Opts로 파싱합니다.
    // 결과 JSON은 --output 임시 파일로 받아 읽습니다 (stdout을 가로채지 않음).
    let out_path = std::env::temp_dir().join(format!(
        "bufflositetester-oha-{}-{}.json",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let mut args: Vec<String> = vec![
        "oha".into(),
        "--no-tui".into(),
        "--output-format".into(),
        "json".into(),
        "--output".into(),
        out_path.to_string_lossy().into_owned(),
        "-m".into(),
        req.method(),
        "-c".into(),
        req.conc().to_string(),
    ];
    if req.mode() == "duration" {
        args.push("-z".into());
        args.push(format!("{}s", req.count_or_sec()));
    } else {
        args.push("-n".into());
        args.push(req.count_or_sec().to_string());
    }
    if let Some(q) = req.qps.filter(|q| *q > 0.0) {
        args.push("-q".into());
        args.push(q.to_string());
        args.push("--latency-correction".into());
    }
    for (k, v) in req.header_pairs() {
        args.push("-H".into());
        args.push(format!("{k}: {v}"));
    }
    if let Some(b) = req.body.clone().filter(|b| !b.is_empty()) {
        args.push("-d".into());
        args.push(b);
    }
    if let Some(t) = req.content_type.clone().filter(|t| !t.trim().is_empty()) {
        args.push("-T".into());
        args.push(t);
    }
    if let Some(t) = req.timeout_sec.filter(|t| *t > 0.0) {
        args.push("-t".into());
        args.push(format!("{t}s"));
    }
    args.push("-r".into());
    args.push(req.redirect.unwrap_or(0).clamp(0, 20).to_string());
    if req.insecure.unwrap_or(false) {
        args.push("--insecure".into());
    }
    if req.http2.unwrap_or(false) {
        args.push("--http2".into());
    }
    if req.disable_keepalive.unwrap_or(false) {
        args.push("--disable-keepalive".into());
    }
    args.push(req.url.clone());

    let opts = oha::Opts::try_parse_from(&args).map_err(|e| format!("oha 옵션 오류: {e}"))?;

    // oha main.rs와 같은 방식으로 tokio 런타임을 만들어 앱 안에서 직접 실행합니다.
    // oha::run future는 Send가 아니고 내부에서 block_in_place를 쓰므로
    // spawn/spawn_local로 감싸면 안 됩니다. 중단 버튼은 oha가 이미 갖고 있는
    // Ctrl-C 취소 경로를 씁니다: stop_test가 자기 프로세스에 SIGINT를 보내면
    // oha의 ctrl_c 핸들러가 토큰을 취소해 실행이 정리되고, 아래에서
    // CANCEL을 보고 중단으로 처리합니다. 핸들러가 등록되기 전에 SIGINT가
    // 와서 앱이 죽지 않게, 실행 동안은 SIGINT 기본 동작을 무시로 바꿔둡니다.
    if OHA_RUNNING.swap(true, Ordering::SeqCst) {
        return Err("oha 테스트가 이미 실행 중이에요.".into());
    }
    // v2 빌드 오류 수정: rt를 쓰기만 하고 만드는 줄이 빠져 있었습니다.
    // oha main.rs와 똑같이 multi-thread 런타임을 여기서 만듭니다.
    // (이 함수는 std 스레드에서 호출되므로 새 런타임을 만들어도 됩니다)
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(opts.worker_threads.get())
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            OHA_RUNNING.store(false, Ordering::SeqCst);
            return Err(format!("oha 런타임을 만들지 못했어요: {e}"));
        }
    };
    unsafe {
        libc::signal(libc::SIGINT, libc::SIG_IGN);
    }
    let result = rt
        .block_on(oha::run(opts))
        .map_err(|e| format!("oha 오류: {e:#}"));
    // 중단 시 내부 태스크가 남아 런타임 종료가 오래 걸리지 않게 제한합니다.
    rt.shutdown_timeout(Duration::from_secs(2));
    unsafe {
        libc::signal(libc::SIGINT, libc::SIG_DFL);
    }
    OHA_RUNNING.store(false, Ordering::SeqCst);
    if let Err(e) = result {
        let _ = std::fs::remove_file(&out_path);
        return Err(e);
    }
    if CANCEL.load(Ordering::SeqCst) {
        let _ = std::fs::remove_file(&out_path);
        return Err("사용자가 중단했어요.".into());
    }
    let raw = std::fs::read_to_string(&out_path)
        .map_err(|e| format!("oha 결과 파일을 읽지 못했어요: {e}"))?;
    let _ = std::fs::remove_file(&out_path);
    let parsed: Value =
        serde_json::from_str(&raw).map_err(|e| format!("oha JSON 파싱 실패: {e}"))?;
    save_run(req, "oha", repeat_idx, &parsed, &raw)
}

// 내장 엔진: oha JSON과 같은 모양으로 결과를 만듭니다.
fn run_builtin_once(req: &RunReq, repeat_idx: i64) -> Result<Value, String> {
    let conc = req.conc() as usize;
    let duration_mode = req.mode() == "duration";
    let total_target = if duration_mode {
        i64::MAX
    } else {
        req.count_or_sec()
    };
    let deadline = Instant::now()
        + Duration::from_secs(if duration_mode {
            req.count_or_sec() as u64
        } else {
            3600
        });
    let counter = Arc::new(AtomicI64::new(0));
    let lat = Arc::new(Mutex::new(Vec::<f64>::new()));
    let codes = Arc::new(Mutex::new(BTreeMap::<String, i64>::new()));
    let errs = Arc::new(Mutex::new(BTreeMap::<String, i64>::new()));
    let bytes = Arc::new(AtomicI64::new(0));
    let qps_next = Arc::new(Mutex::new(Instant::now()));
    let qps = req.qps.filter(|q| *q > 0.0);
    let headers = req.header_pairs();
    let started = Instant::now();

    let mut handles = Vec::new();
    for _ in 0..conc {
        let (counter, lat, codes, errs, bytes, qps_next) = (
            counter.clone(),
            lat.clone(),
            codes.clone(),
            errs.clone(),
            bytes.clone(),
            qps_next.clone(),
        );
        let req = req.clone();
        let headers = headers.clone();
        handles.push(std::thread::spawn(move || {
            let mut builder =
                ureq::AgentBuilder::new().redirects(req.redirect.unwrap_or(0).clamp(0, 20) as u32);
            if let Some(t) = req.timeout_sec.filter(|t| *t > 0.0) {
                builder = builder.timeout(Duration::from_secs_f64(t));
            }
            let agent = builder.build();
            loop {
                if CANCEL.load(Ordering::SeqCst) || Instant::now() >= deadline {
                    break;
                }
                let n = counter.fetch_add(1, Ordering::SeqCst) + 1;
                if n > total_target {
                    break;
                }
                if let Some(q) = qps {
                    let wait = {
                        let mut next = qps_next.lock().unwrap();
                        let now = Instant::now();
                        let slot = if *next > now { *next } else { now };
                        *next = slot + Duration::from_secs_f64(1.0 / q);
                        slot.duration_since(now)
                    };
                    if !wait.is_zero() {
                        std::thread::sleep(wait);
                    }
                }
                let mut r = agent.request(&req.method(), &req.url);
                for (k, v) in &headers {
                    r = r.set(k, v);
                }
                if req.disable_keepalive.unwrap_or(false) {
                    r = r.set("Connection", "close");
                }
                if let Some(t) = req.content_type.clone().filter(|t| !t.trim().is_empty()) {
                    r = r.set("Content-Type", &t);
                }
                let t0 = Instant::now();
                let body = req.body.clone().unwrap_or_default();
                let result = if body.is_empty()
                    && matches!(req.method().as_str(), "GET" | "HEAD" | "DELETE")
                {
                    r.call()
                } else {
                    r.send_string(&body)
                };
                let elapsed = t0.elapsed().as_secs_f64();
                match result {
                    Ok(resp) => {
                        let code = resp.status().to_string();
                        let mut buf = Vec::new();
                        let _ = resp
                            .into_reader()
                            .take(10 * 1024 * 1024)
                            .read_to_end(&mut buf);
                        bytes.fetch_add(buf.len() as i64, Ordering::SeqCst);
                        *codes.lock().unwrap().entry(code).or_insert(0) += 1;
                        lat.lock().unwrap().push(elapsed);
                    }
                    Err(ureq::Error::Status(code, resp)) => {
                        let mut buf = Vec::new();
                        let _ = resp
                            .into_reader()
                            .take(10 * 1024 * 1024)
                            .read_to_end(&mut buf);
                        bytes.fetch_add(buf.len() as i64, Ordering::SeqCst);
                        *codes.lock().unwrap().entry(code.to_string()).or_insert(0) += 1;
                        lat.lock().unwrap().push(elapsed);
                    }
                    Err(ureq::Error::Transport(e)) => {
                        let key = e.to_string().chars().take(80).collect::<String>();
                        *errs.lock().unwrap().entry(key).or_insert(0) += 1;
                    }
                }
            }
        }));
    }
    for h in handles {
        let _ = h.join();
    }
    if CANCEL.load(Ordering::SeqCst) {
        return Err("사용자가 중단했어요.".into());
    }
    let total_sec = started.elapsed().as_secs_f64();
    let mut lats = lat.lock().unwrap().clone();
    lats.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let done = lats.len() as f64;
    let err_count: i64 = errs.lock().unwrap().values().sum();
    let pct = |p: f64| -> f64 {
        if lats.is_empty() {
            0.0
        } else {
            let idx = ((p / 100.0) * (lats.len() as f64 - 1.0)).round() as usize;
            lats[idx.min(lats.len() - 1)]
        }
    };
    // 히스토그램 20칸 (키는 초 단위 구간 시작, oha 형식과 동일)
    let mut hist = BTreeMap::<String, i64>::new();
    if !lats.is_empty() {
        let (min, max) = (lats[0], lats[lats.len() - 1]);
        let width = if max > min { (max - min) / 20.0 } else { 0.001 };
        for v in &lats {
            let bucket = min + ((v - min) / width).floor().min(19.0) * width;
            *hist.entry(format!("{bucket:.6}")).or_insert(0) += 1;
        }
    }
    let total_bytes = bytes.load(Ordering::SeqCst) as f64;
    let parsed = json!({
        "summary": {
            "successRate": if done + err_count as f64 > 0.0 { done / (done + err_count as f64) } else { 0.0 },
            "total": total_sec,
            "slowest": lats.last().copied().unwrap_or(0.0),
            "fastest": lats.first().copied().unwrap_or(0.0),
            "average": if done > 0.0 { lats.iter().sum::<f64>() / done } else { 0.0 },
            "requestsPerSec": if total_sec > 0.0 { done / total_sec } else { 0.0 },
            "totalData": total_bytes,
            "sizePerRequest": if done > 0.0 { total_bytes / done } else { 0.0 },
            "sizePerSec": if total_sec > 0.0 { total_bytes / total_sec } else { 0.0 }
        },
        "latencyPercentiles": {"p10": pct(10.0), "p25": pct(25.0), "p50": pct(50.0),
                               "p75": pct(75.0), "p90": pct(90.0), "p95": pct(95.0), "p99": pct(99.0)},
        "statusCodeDistribution": codes.lock().unwrap().clone(),
        "errorDistribution": errs.lock().unwrap().clone(),
        "responseTimeHistogram": hist
    });
    let raw = parsed.to_string();
    save_run(req, "builtin", repeat_idx, &parsed, &raw)
}

fn execute(req: &RunReq, repeat_idx: i64) -> Result<Value, String> {
    let url = req.url.trim();
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("http:// 또는 https:// 로 시작하는 URL을 입력하세요.".into());
    }
    if req.engine.as_deref() == Some("builtin") {
        run_builtin_once(req, repeat_idx)
    } else {
        run_oha_once(req, repeat_idx)
    }
}

fn crawl_opts(req: &RunReq) -> crawl::CrawlOpts {
    crawl::CrawlOpts {
        max_pages: req.crawl_max_pages.unwrap_or(100).clamp(1, 2000) as usize,
        max_depth: req.crawl_max_depth.unwrap_or(5).clamp(0, 20) as usize,
        include_sitemap: req.crawl_sitemap.unwrap_or(true),
        headers: req.header_pairs(),
        timeout_sec: req.timeout_sec.filter(|t| *t > 0.0).unwrap_or(10.0),
        insecure: req.insecure.unwrap_or(false),
    }
}

fn crawl_json(r: &crawl::CrawlResult) -> Value {
    json!({
        "pages": r.pages.iter().map(|p| json!({
            "url": p.url, "depth": p.depth, "status": p.status,
            "content_type": p.content_type, "title": p.title, "error": p.error,
        })).collect::<Vec<_>>(),
        "total": r.pages.len(),
        "truncated": r.truncated,
        "cancelled": r.cancelled,
        "sitemap_urls": r.sitemap_urls,
        "links_found": r.links_found,
        "script_files": r.script_files,
        "script_routes": r.script_routes,
        "start_status": r.start_status,
        "start_error": r.start_error,
        "blocked": r.blocked_pages,
        "start_final_url": r.start_final_url,
    })
}

/// 하위 페이지만 먼저 검색해서 목록을 보여줍니다 (테스트는 안 함).
fn crawl_pages(req: RunReq) -> Result<Value, String> {
    CANCEL.store(false, Ordering::SeqCst);
    let r = crawl::crawl(req.url.trim(), &crawl_opts(&req), &CANCEL)?;
    let info = crawl_json(&r); auto_save_crawl(&req, &info);
    Ok(json!({"ok": true, "crawl": info}))
}

/// 테스트할 페이지들을 정합니다.
/// - urls가 있으면 그 페이지들만
/// - crawl이면 하위 페이지를 전부 찾아서 상태 400 미만 페이지만
/// - 아니면 시작 URL 하나만
fn target_urls(req: &RunReq) -> Result<(Vec<String>, Option<Value>), String> {
    if let Some(urls) = &req.urls {
        let mut seen = std::collections::HashSet::new();
        let list: Vec<String> = urls
            .iter()
            .map(|u| u.trim().to_string())
            .filter(|u| {
                (u.starts_with("http://") || u.starts_with("https://")) && seen.insert(u.clone())
            })
            .collect();
        if !list.is_empty() {
            return Ok((list, None));
        }
    }
    if req.crawl.unwrap_or(false) {
        let r = crawl::crawl(req.url.trim(), &crawl_opts(req), &CANCEL)?;
        if r.cancelled {
            return Err("사용자가 중단했어요.".into());
        }
        let list: Vec<String> = r
            .pages
            .iter()
            .filter(|p| p.status > 0 && p.status < 400)
            .map(|p| p.url.clone())
            .collect();
        let info = crawl_json(&r);
        if list.is_empty() {
            return Err(format!(
                "하위 페이지를 찾았지만 테스트할 페이지가 없어요 (찾은 페이지 {}개, 전부 오류/4xx).",
                r.pages.len()
            ));
        }
        return Ok((list, Some(info)));
    }
    Ok((vec![req.url.trim().to_string()], None))
}

fn page_label(url: &str) -> String {
    // 이름 뒤에 붙일 경로 부분 (예: /about, /a/b?x=1)
    let after = url.splitn(2, "://").nth(1).unwrap_or(url);
    match after.find('/') {
        Some(i) => after[i..].to_string(),
        None => "/".to_string(),
    }
}

/// 한 번의 실행: (필요하면 크롤) 페이지마다 반복 횟수만큼 테스트합니다.
fn execute_all(req: &RunReq) -> Result<Value, String> {
    let _ = save_site_inner(req); // 사이트 URL·설정 자동 저장
    let (targets, crawl_info) = target_urls(req)?;
    if let Some(info) = &crawl_info { auto_save_crawl(req, info); } // 하위 페이지 자동 저장
    // urls로 부분 실행해도 저장된 전체 하위 페이지 목록은 줄이지 않습니다.
    let repeat = req.repeat_count.unwrap_or(1).clamp(1, 20);
    let base_name = req
        .name
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| req.url.trim().to_string());
    let mut runs = Vec::new();
    for url in &targets {
        for i in 1..=repeat {
            if CANCEL.load(Ordering::SeqCst) {
                return Err("사용자가 중단했어요.".into());
            }
            let mut one = req.clone();
            one.url = url.clone();
            one.urls = None;
            one.crawl = Some(false);
            if targets.len() > 1 {
                one.name = Some(format!("{base_name} {}", page_label(url)));
            }
            runs.push(execute(&one, i)?);
        }
    }
    Ok(json!({"ok": true, "runs": runs, "pages_tested": targets.len(), "crawl": crawl_info}))
}

/// execute_all을 실행 상태 기록으로 감쌉니다. 직접 실행·예약 지금 실행·
/// 예약 자동 실행이 전부 이걸 거쳐서, 화면 상단에 실행중/종료가 보입니다.
fn execute_tracked(req: &RunReq) -> Result<Value, String> {
    if TEST_RUNNING_COUNT.fetch_add(1, Ordering::SeqCst) == 0 {
        TEST_STARTED_AT.store(Local::now().timestamp(), Ordering::SeqCst);
    }
    let result = execute_all(req);
    TEST_FINISHED_AT.store(Local::now().timestamp(), Ordering::SeqCst);
    TEST_LAST_RESULT.store(
        if result.is_ok() {
            1
        } else if CANCEL.load(Ordering::SeqCst) {
            3
        } else {
            2
        },
        Ordering::SeqCst,
    );
    TEST_RUNNING_COUNT.fetch_sub(1, Ordering::SeqCst);
    result
}

fn test_status_inner() -> Value {
    let last = match TEST_LAST_RESULT.load(Ordering::SeqCst) {
        1 => "done",
        2 => "failed",
        3 => "stopped",
        _ => "",
    };
    json!({
        "ok": true,
        "running": TEST_RUNNING_COUNT.load(Ordering::SeqCst) > 0,
        "started_at": TEST_STARTED_AT.load(Ordering::SeqCst),
        "finished_at": TEST_FINISHED_AT.load(Ordering::SeqCst),
        "last_result": last,
    })
}

fn run_test(req: RunReq) -> Result<Value, String> {
    CANCEL.store(false, Ordering::SeqCst);
    execute_tracked(&req)
}

fn stop_test() -> Value {
    CANCEL.store(true, Ordering::SeqCst);
    if OHA_RUNNING.load(Ordering::SeqCst) {
        // oha는 앱 안에서 라이브러리로 실행됩니다. oha의 Ctrl-C 취소
        // 경로를 타도록 자기 프로세스에 SIGINT를 보냅니다.
        // (실행 중에는 SIGINT 기본 동작이 무시로 바뀌어 있어 앱이 죽지 않습니다)
        unsafe {
            libc::kill(libc::getpid(), libc::SIGINT);
        }
    }
    json!({"ok": true})
}

// ---------- 이력 / 예약 ----------

fn run_row(r: &rusqlite::Row) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "url": r.get::<_, String>(2)?,
        "method": r.get::<_, String>(3)?, "mode": r.get::<_, String>(4)?,
        "count_or_sec": r.get::<_, i64>(5)?, "concurrency": r.get::<_, i64>(6)?,
        "repeat_idx": r.get::<_, i64>(7)?, "requests_per_sec": r.get::<_, f64>(8)?,
        "total_sec": r.get::<_, f64>(9)?, "fastest_ms": r.get::<_, f64>(10)?,
        "slowest_ms": r.get::<_, f64>(11)?, "average_ms": r.get::<_, f64>(12)?,
        "success_rate": r.get::<_, f64>(13)?, "created_at": r.get::<_, String>(14)?,
        "engine": r.get::<_, String>(15).unwrap_or_else(|_| "oha".into()),
    }))
}

const RUN_COLS: &str = "id,name,url,method,mode,count_or_sec,concurrency,repeat_idx,requests_per_sec,total_sec,fastest_ms,slowest_ms,average_ms,success_rate,created_at,engine";

fn list_runs() -> Value {
    let Ok(conn) = open_db() else {
        return json!({"runs": []});
    };
    let Ok(mut st) = conn.prepare(&format!(
        "SELECT {RUN_COLS} FROM test_runs ORDER BY id DESC LIMIT 100"
    )) else {
        return json!({"runs": []});
    };
    let runs: Vec<Value> = st
        .query_map([], run_row)
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default();
    json!({"runs": runs})
}

fn get_run(id: i64) -> Result<Value, String> {
    let conn = open_db().map_err(|e| e.to_string())?;
    let mut st = conn
        .prepare(&format!(
            "SELECT {RUN_COLS},raw_json FROM test_runs WHERE id=?1"
        ))
        .map_err(|e| e.to_string())?;
    let mut rows = st
        .query_map([id], |r| {
            let mut v = run_row(r)?;
            let raw: String = r.get(16)?;
            v["data"] = serde_json::from_str(&raw).unwrap_or(json!({}));
            Ok(v)
        })
        .map_err(|e| e.to_string())?;
    rows.next()
        .transpose()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "결과를 찾을 수 없습니다.".to_string())
}

fn delete_run(id: i64) -> Value {
    if let Ok(conn) = open_db() {
        let _ = conn.execute("DELETE FROM test_runs WHERE id=?1", [id]);
    }
    json!({"ok": true})
}


// ---------- v8/v2: 저장한 사이트·하위 페이지·결과 내보내기·통계 ----------
// saved_sites: 사이트 URL + 테스트 설정(민감 헤더 제외)
// saved_pages: 사이트별 하위 페이지 목록 + 선택 상태
// 테스트 결과는 기존 test_runs에 저장되고, JSON/CSV 파일로도 내보낼 수 있습니다.

fn now_str() -> String { Local::now().format("%Y-%m-%d %H:%M:%S").to_string() }

fn sanitized_req(req: &RunReq) -> RunReq {
    let mut r = req.clone();
    // 쿠키·인증 같은 민감 헤더는 저장하지 않습니다 (예약/저장 사이트 공통).
    if let Some(h) = &r.headers {
        let kept: Vec<&str> = h.lines().filter(|l| {
            let k = l.split(':').next().unwrap_or("").trim().to_ascii_lowercase();
            !matches!(k.as_str(), "authorization"|"cookie"|"x-api-key"|"api-key"|"x-auth-token"|"proxy-authorization")
        }).collect();
        r.headers = Some(kept.join("\n"));
    }
    r
}

fn save_site_inner(req: &RunReq) -> Result<i64, String> {
    init_db();
    let url = req.url.trim().to_string();
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("http:// 또는 https:// 로 시작하는 URL을 입력하세요.".into());
    }
    let name = req.name.clone().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| url.clone());
    let clean = sanitized_req(req);
    let req_json = serde_json::to_string(&clean).unwrap_or_else(|_| "{}".into());
    let now = now_str();
    let conn = open_db().map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO saved_sites (name,url,req_json,created_at,updated_at,last_used_at) VALUES (?1,?2,?3,?4,?4,?4)
         ON CONFLICT(url) DO UPDATE SET name=?1, req_json=?3, updated_at=?4, last_used_at=?4",
        params![name, url, req_json, now]).map_err(|e| e.to_string())?;
    let id: i64 = conn.query_row("SELECT id FROM saved_sites WHERE url=?1", [&url], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    Ok(id)
}

#[derive(Deserialize, Clone)]
struct PageIn {
    url: String,
    title: Option<String>,
    status: Option<i64>,
    depth: Option<i64>,
    selected: Option<bool>,
}

fn save_pages_inner(req: &RunReq, pages: &[PageIn]) -> Result<Value, String> {
    let site_id = save_site_inner(req)?;
    let conn = open_db().map_err(|e| e.to_string())?;
    let now = now_str();
    // 저장 버튼/자동 저장 시점의 목록과 선택 상태를 그대로 보관합니다(교체).
    conn.execute("DELETE FROM saved_pages WHERE site_id=?1", [site_id]).map_err(|e| e.to_string())?;
    let mut seen = std::collections::HashSet::new();
    let mut saved = 0i64; let mut selected = 0i64;
    for p in pages {
        let u = p.url.trim().to_string();
        if !(u.starts_with("http://") || u.starts_with("https://")) || !seen.insert(u.clone()) { continue; }
        let sel = if p.selected.unwrap_or(true) {1} else {0};
        conn.execute(
            "INSERT INTO saved_pages (site_id,url,title,status,depth,selected,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?7)",
            params![site_id, u, p.title.clone().unwrap_or_default(), p.status.unwrap_or(0), p.depth.unwrap_or(0), sel, now])
            .map_err(|e| e.to_string())?;
        saved += 1; selected += sel;
    }
    Ok(json!({"ok": true, "site_id": site_id, "saved_pages": saved, "selected_pages": selected}))
}

fn auto_save_crawl(req: &RunReq, crawl_info: &Value) {
    if let Some(pages) = crawl_info.get("pages").and_then(|v| v.as_array()) {
        let list: Vec<PageIn> = pages.iter().filter_map(|p| Some(PageIn{
            url: p.get("url")?.as_str()?.to_string(),
            title: p.get("title").and_then(|v| v.as_str()).map(|s| s.to_string()),
            status: p.get("status").and_then(|v| v.as_i64()),
            depth: p.get("depth").and_then(|v| v.as_i64()),
            selected: Some(p.get("status").and_then(|v| v.as_i64()).map(|s| s>0 && s<400).unwrap_or(false)),
        })).collect();
        let _ = save_pages_inner(req, &list);
    }
}


fn list_sites() -> Value {
    init_db();
    let Ok(conn) = open_db() else { return json!({"sites": []}); };
    let Ok(mut st) = conn.prepare(
        "SELECT s.id,s.name,s.url,s.req_json,s.created_at,s.updated_at,s.last_used_at,
                (SELECT COUNT(*) FROM saved_pages p WHERE p.site_id=s.id),
                (SELECT COUNT(*) FROM saved_pages p WHERE p.site_id=s.id AND p.selected=1)
         FROM saved_sites s ORDER BY s.last_used_at DESC, s.id DESC LIMIT 200") else {
        return json!({"sites": []});
    };
    let rows: Vec<Value> = st.query_map([], |r| Ok(json!({
        "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "url": r.get::<_, String>(2)?,
        "req": serde_json::from_str::<Value>(&r.get::<_, String>(3)?).unwrap_or(json!({})),
        "created_at": r.get::<_, String>(4)?, "updated_at": r.get::<_, String>(5)?,
        "last_used_at": r.get::<_, String>(6)?, "page_count": r.get::<_, i64>(7)?,
        "selected_count": r.get::<_, i64>(8)?,
    }))).map(|rows| rows.flatten().collect()).unwrap_or_default();
    json!({"sites": rows})
}


fn save_site(req: RunReq) -> Result<Value, String> {
    let id = save_site_inner(&req)?;
    // 하위 페이지는 save_pages로 전체 목록·선택을 저장합니다.
    Ok(json!({"ok": true, "site_id": id}))
}


fn delete_site(id: i64) -> Value {
    init_db();
    if let Ok(conn) = open_db() {
        let _ = conn.execute("DELETE FROM saved_pages WHERE site_id=?1", [id]);
        let _ = conn.execute("DELETE FROM saved_sites WHERE id=?1", [id]);
    }
    json!({"ok": true})
}

#[derive(Deserialize)]
struct SavePagesReq { req: RunReq, pages: Vec<PageIn> }


fn save_pages(s: SavePagesReq) -> Result<Value, String> { save_pages_inner(&s.req, &s.pages) }


fn list_pages(site_id: i64) -> Value {
    init_db();
    let Ok(conn) = open_db() else { return json!({"pages": []}); };
    let Ok(mut st) = conn.prepare(
        "SELECT url,title,status,depth,selected,updated_at FROM saved_pages WHERE site_id=?1 ORDER BY depth,url LIMIT 2000") else {
        return json!({"pages": []});
    };
    let rows: Vec<Value> = st.query_map([site_id], |r| Ok(json!({
        "url": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?,
        "status": r.get::<_, i64>(2)?, "depth": r.get::<_, i64>(3)?,
        "selected": r.get::<_, i64>(4)? != 0, "updated_at": r.get::<_, String>(5)?,
    }))).map(|rows| rows.flatten().collect()).unwrap_or_default();
    json!({"pages": rows, "total": rows.len()})
}


fn delete_pages(site_id: i64) -> Value {
    init_db();
    if let Ok(conn) = open_db() {
        let _ = conn.execute("DELETE FROM saved_pages WHERE site_id=?1", [site_id]);
    }
    json!({"ok": true})
}

fn csv_cell(v: &str) -> String { format!("\"{}\"", v.replace('"', "\"\"")) }


fn export_runs(format: Option<String>, id: Option<i64>) -> Result<Value, String> {
    init_db();
    let fmt = if format.as_deref() == Some("csv") { "csv" } else { "json" };
    let conn = open_db().map_err(|e| e.to_string())?;
    let sql = if id.is_some() {
        format!("SELECT {RUN_COLS},raw_json FROM test_runs WHERE id=?1 ORDER BY id DESC")
    } else {
        format!("SELECT {RUN_COLS},raw_json FROM test_runs ORDER BY id DESC LIMIT 10000")
    };
    let mut st = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows: Vec<Value>;
    if let Some(one) = id {
        let mapped = st.query_map([one], |r| { let mut v = run_row(r)?; let raw: String = r.get(16)?; v["data"] = serde_json::from_str(&raw).unwrap_or(json!({})); Ok(v) })
            .map_err(|e| e.to_string())?;
        rows = mapped.flatten().collect();
    } else {
        let mapped = st.query_map([], |r| { let mut v = run_row(r)?; let raw: String = r.get(16)?; v["data"] = serde_json::from_str(&raw).unwrap_or(json!({})); Ok(v) })
            .map_err(|e| e.to_string())?;
        rows = mapped.flatten().collect();
    }
    if rows.is_empty() { return Err("내보낼 테스트 결과가 없어요.".into()); }
    let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
    let filename = match id { Some(one) => format!("bufflositetester-run-{one}-{stamp}.{fmt}"),
                              None => format!("bufflositetester-results-{stamp}.{fmt}") };
    let content = if fmt == "csv" {
        let mut out = String::from("id,name,url,method,mode,count_or_sec,concurrency,repeat_idx,requests_per_sec,total_sec,fastest_ms,slowest_ms,average_ms,success_rate,created_at,engine\n");
        for r in &rows {
            let cells = ["id","name","url","method","mode","count_or_sec","concurrency","repeat_idx","requests_per_sec","total_sec","fastest_ms","slowest_ms","average_ms","success_rate","created_at","engine"]
                .iter().map(|k| csv_cell(&match &r[*k] { Value::String(s) => s.clone(), v => v.to_string() })).collect::<Vec<_>>();
            out.push_str(&cells.join(",")); out.push('\n');
        }
        out
    } else {
        serde_json::to_string_pretty(&json!({"exported_at": now_str(), "count": rows.len(), "runs": rows}))
            .map_err(|e| e.to_string())?
    };
    // 파일로도 저장합니다: Desktop은 데이터 폴더/exports, Docker는 ./data/exports
    let dir = data_dir().join("exports");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(&filename);
    let saved_path = match std::fs::write(&path, &content) {
        Ok(()) => path.to_string_lossy().into_owned(),
        Err(_) => String::new(),
    };
    Ok(json!({"ok": true, "filename": filename, "format": fmt, "count": rows.len(),
              "content": content, "saved_path": saved_path,
              "mime": if fmt=="csv" {"text/csv"} else {"application/json"}}))
}


fn get_stats() -> Value {
    init_db();
    let Ok(conn) = open_db() else { return json!({}); };
    let one = |sql: &str| -> Value {
        conn.query_row(sql, [], |r| Ok(json!({
            "runs": r.get::<_, i64>(0)?, "urls": r.get::<_, i64>(1)?,
            "avg_rps": r.get::<_, f64>(2)?, "avg_ms": r.get::<_, f64>(3)?,
            "avg_success": r.get::<_, f64>(4)?, "best_rps": r.get::<_, f64>(5)?,
            "est_requests": r.get::<_, f64>(6)?, "total_sec": r.get::<_, f64>(7)?,
            "last_at": r.get::<_, String>(8)?,
        }))).unwrap_or(json!({"runs":0,"urls":0,"avg_rps":0,"avg_ms":0,"avg_success":0,"best_rps":0,"est_requests":0,"total_sec":0,"last_at":""}))
    };
    let summary = one("SELECT COUNT(*),COUNT(DISTINCT url),COALESCE(AVG(requests_per_sec),0),COALESCE(AVG(average_ms),0),
        COALESCE(AVG(success_rate),0),COALESCE(MAX(requests_per_sec),0),
        COALESCE(SUM(requests_per_sec*total_sec),0),COALESCE(SUM(total_sec),0),COALESCE(MAX(created_at),'') FROM test_runs");
    let by_url: Vec<Value> = conn.prepare(
        "SELECT url,COUNT(*),AVG(requests_per_sec),AVG(average_ms),AVG(success_rate),MAX(requests_per_sec),MAX(created_at)
         FROM test_runs GROUP BY url ORDER BY COUNT(*) DESC, MAX(created_at) DESC LIMIT 20")
        .and_then(|mut st| Ok(st.query_map([], |r| Ok(json!({
            "url": r.get::<_, String>(0)?, "runs": r.get::<_, i64>(1)?,
            "avg_rps": r.get::<_, f64>(2)?, "avg_ms": r.get::<_, f64>(3)?,
            "avg_success": r.get::<_, f64>(4)?, "best_rps": r.get::<_, f64>(5)?,
            "last_at": r.get::<_, String>(6)?,
        })))?.flatten().collect())).unwrap_or_default();
    let by_day: Vec<Value> = conn.prepare(
        "SELECT substr(created_at,1,10),COUNT(*),AVG(requests_per_sec),AVG(average_ms),AVG(success_rate)
         FROM test_runs GROUP BY substr(created_at,1,10) ORDER BY 1 DESC LIMIT 30")
        .and_then(|mut st| Ok(st.query_map([], |r| Ok(json!({
            "day": r.get::<_, String>(0)?, "runs": r.get::<_, i64>(1)?,
            "avg_rps": r.get::<_, f64>(2)?, "avg_ms": r.get::<_, f64>(3)?,
            "avg_success": r.get::<_, f64>(4)?,
        })))?.flatten().collect())).unwrap_or_default();
    let by_engine: Vec<Value> = conn.prepare(
        "SELECT engine,COUNT(*),AVG(requests_per_sec),AVG(average_ms),AVG(success_rate)
         FROM test_runs GROUP BY engine ORDER BY COUNT(*) DESC")
        .and_then(|mut st| Ok(st.query_map([], |r| Ok(json!({
            "engine": r.get::<_, String>(0)?, "runs": r.get::<_, i64>(1)?,
            "avg_rps": r.get::<_, f64>(2)?, "avg_ms": r.get::<_, f64>(3)?,
            "avg_success": r.get::<_, f64>(4)?,
        })))?.flatten().collect())).unwrap_or_default();
    let mut trend: Vec<Value> = conn.prepare(
        "SELECT id,created_at,requests_per_sec,average_ms,success_rate,url FROM test_runs ORDER BY id DESC LIMIT 30")
        .and_then(|mut st| Ok(st.query_map([], |r| Ok(json!({
            "id": r.get::<_, i64>(0)?, "created_at": r.get::<_, String>(1)?,
            "requests_per_sec": r.get::<_, f64>(2)?, "average_ms": r.get::<_, f64>(3)?,
            "success_rate": r.get::<_, f64>(4)?, "url": r.get::<_, String>(5)?,
        })))?.flatten().collect())).unwrap_or_default();
    trend.reverse();
    let counts = conn.query_row(
        "SELECT (SELECT COUNT(*) FROM saved_sites),(SELECT COUNT(*) FROM saved_pages),
                (SELECT COUNT(*) FROM test_schedules),(SELECT COUNT(*) FROM test_schedules WHERE enabled=1)",
        [], |r| Ok(json!({"saved_sites": r.get::<_, i64>(0)?, "saved_pages": r.get::<_, i64>(1)?,
                          "schedules": r.get::<_, i64>(2)?, "schedules_enabled": r.get::<_, i64>(3)?})))
        .unwrap_or(json!({}));
    json!({"summary": summary, "by_url": by_url, "by_day": by_day,
           "by_engine": by_engine, "trend": trend, "counts": counts})
}


fn toggle_schedule(id: i64, enabled: bool) -> Value {
    init_db();
    if let Ok(conn) = open_db() {
        let _ = conn.execute("UPDATE test_schedules SET enabled=?1 WHERE id=?2",
                             params![if enabled {1} else {0}, id]);
    }
    json!({"ok": true, "id": id, "enabled": enabled})
}

fn run_schedule_now_inner(id: i64) -> Result<Value, String> {
    init_db();
    let conn = open_db().map_err(|e| e.to_string())?;
    let req_json: String = conn.query_row(
        "SELECT req_json FROM test_schedules WHERE id=?1", [id], |r| r.get(0))
        .map_err(|_| "예약을 찾을 수 없어요.".to_string())?;
    let req: RunReq = serde_json::from_str(&req_json).map_err(|e| format!("예약 설정 오류: {e}"))?;
    let _ = conn.execute("UPDATE test_schedules SET last_run_at=?1 WHERE id=?2", params![now_str(), id]);
    drop(conn);
    CANCEL.store(false, Ordering::SeqCst);
    execute_tracked(&req)
}

#[cfg(test)]
mod storage_tests {
    use super::*;
    #[test]
    fn sanitized_removes_sensitive_headers() {
        let mut r = RunReq::default();
        r.url = "https://example.com/".into();
        r.headers = Some("Cookie: secret\nX-Test: 1\nAuthorization: Bearer x".into());
        let c = sanitized_req(&r);
        assert_eq!(c.headers.as_deref(), Some("X-Test: 1"));
    }
    #[test]
    fn csv_escapes_quotes() { assert_eq!(csv_cell("a\"b"), "\"a\"\"b\""); }
}


fn run_schedule_now(id: i64) -> Result<Value, String> { run_schedule_now_inner(id) }

#[derive(Deserialize)]
struct ScheduleReq {
    req: RunReq,
    run_at: Option<String>,
    interval_sec: Option<i64>,
}

fn list_schedules() -> Value {
    let Ok(conn) = open_db() else {
        return json!({"schedules": []});
    };
    let Ok(mut st) = conn.prepare(
        "SELECT id,name,url,method,mode,count_or_sec,concurrency,repeat_count,run_at,interval_sec,enabled,last_run_at,created_at FROM test_schedules ORDER BY id DESC LIMIT 100") else {
        return json!({"schedules": []});
    };
    let rows: Vec<Value> = st.query_map([], |r| Ok(json!({
        "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "url": r.get::<_, String>(2)?,
        "method": r.get::<_, String>(3)?, "mode": r.get::<_, String>(4)?,
        "count_or_sec": r.get::<_, i64>(5)?, "concurrency": r.get::<_, i64>(6)?,
        "repeat_count": r.get::<_, i64>(7)?, "run_at": r.get::<_, String>(8)?,
        "interval_sec": r.get::<_, i64>(9)?, "enabled": r.get::<_, i64>(10)?,
        "last_run_at": r.get::<_, String>(11)?, "created_at": r.get::<_, String>(12)?,
    }))).map(|rows| rows.flatten().collect()).unwrap_or_default();
    json!({"schedules": rows})
}

fn create_schedule(s: ScheduleReq) -> Result<Value, String> {
    let url = s.req.url.trim().to_string();
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("올바른 URL을 입력하세요.".into());
    }
    let name = s
        .req
        .name
        .clone()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| url.clone());
    let run_at = s.run_at.unwrap_or_default().replace('T', " ");
    let run_at = if run_at.len() == 16 {
        format!("{run_at}:00")
    } else {
        run_at
    };
    let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let _ = save_site_inner(&s.req);
    let req_json = serde_json::to_string(&sanitized_req(&s.req)).unwrap_or_else(|_| "{}".into());
    let conn = open_db().map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO test_schedules (name,url,method,mode,count_or_sec,concurrency,repeat_count,run_at,interval_sec,enabled,created_at,req_json)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,1,?10,?11)",
        params![name, url, s.req.method(), s.req.mode(), s.req.count_or_sec(), s.req.conc(),
                s.req.repeat_count.unwrap_or(1).clamp(1, 20), run_at,
                s.interval_sec.unwrap_or(0).max(0), now, req_json],
    ).map_err(|e| e.to_string())?;
    Ok(json!({"ok": true, "id": conn.last_insert_rowid()}))
}

fn delete_schedule(id: i64) -> Value {
    if let Ok(conn) = open_db() {
        let _ = conn.execute("DELETE FROM test_schedules WHERE id=?1", [id]);
    }
    json!({"ok": true})
}

fn spawn_scheduler() {
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(5));
        let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let now_ts = Local::now().timestamp();
        let due: Vec<(i64, String, i64)> = (|| {
            let conn = open_db().ok()?;
            let mut st = conn.prepare(
                "SELECT id,run_at,interval_sec,last_run_at,req_json FROM test_schedules WHERE enabled=1").ok()?;
            let rows = st.query_map([], |r| Ok((
                r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?, r.get::<_, String>(4)?,
            ))).ok()?;
            let mut out = Vec::new();
            for row in rows.flatten() {
                let (id, run_at, interval, last_run, req_json) = row;
                let is_due = if interval > 0 {
                    if last_run.is_empty() {
                        run_at.is_empty() || run_at <= now
                    } else if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(&last_run, "%Y-%m-%d %H:%M:%S") {
                        let last_ts = dt.and_local_timezone(Local).single().map(|x| x.timestamp()).unwrap_or(0);
                        now_ts - last_ts >= interval
                    } else { false }
                } else {
                    !run_at.is_empty() && run_at <= now && last_run.is_empty()
                };
                if is_due { out.push((id, req_json, interval)); }
            }
            Some(out)
        })().unwrap_or_default();

        for (id, req_json, interval) in due {
            if let Ok(conn) = open_db() {
                if interval == 0 {
                    let _ = conn.execute(
                        "UPDATE test_schedules SET last_run_at=?1, enabled=0 WHERE id=?2",
                        params![now, id],
                    );
                } else {
                    let _ = conn.execute(
                        "UPDATE test_schedules SET last_run_at=?1 WHERE id=?2",
                        params![now, id],
                    );
                }
            }
            if let Ok(req) = serde_json::from_str::<RunReq>(&req_json) {
                CANCEL.store(false, Ordering::SeqCst);
                let _ = execute_tracked(&req);
            }
        }
    });
}

// ---------- Docker 웹서버 ----------
// Desktop의 Tauri invoke와 같은 명령 이름/인자 모양을 POST /api/invoke로
// 받습니다. 화면 파일은 Desktop v6 그대로이고 invoke 연결부만 fetch로
// 바꿨습니다. 부하 테스트는 강력한 기능이라 BUFFLO_TOKEN을 설정하면
// 토큰 없이는 API를 쓸 수 없습니다 (화면 자체는 열리고 토큰을 물어봅니다).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};

pub const VERSION: &str = "9.0.0";
const INDEX_HTML: &str = include_str!("../static/index.html");
const THEMES_CSS: &str = include_str!("../static/themes.css");
const FAVICON_PNG: &[u8] = include_bytes!("../static/favicon.png");

fn send(stream: &mut TcpStream, status: u16, ctype: &str, body: &[u8]) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn send_json(stream: &mut TcpStream, status: u16, v: &Value) {
    send(stream, status, "application/json; charset=utf-8", v.to_string().as_bytes());
}

fn authorized(headers: &HashMap<String, String>, query: &str) -> bool {
    let token = std::env::var("BUFFLO_TOKEN").unwrap_or_default();
    let token = token.trim();
    if token.is_empty() {
        return true;
    }
    if headers.get("x-bufflo-token").map(|v| v.trim() == token).unwrap_or(false) {
        return true;
    }
    query.split('&').any(|pair| {
        pair.split_once('=')
            .map(|(k, v)| k == "token" && v == token)
            .unwrap_or(false)
    })
}

fn dispatch(cmd: &str, args: &Value) -> Result<Value, String> {
    let req = |args: &Value| -> Result<RunReq, String> {
        serde_json::from_value(args.get("req").cloned().unwrap_or(json!({})))
            .map_err(|e| format!("요청 형식 오류: {e}"))
    };
    match cmd {
        "oha_status" => Ok(oha_status()),
        "crawl_pages" => crawl_pages(req(args)?),
        "run_test" => run_test(req(args)?),
        "test_status" => Ok(test_status_inner()),
        "stop_test" => Ok(stop_test()),
        "list_runs" => Ok(list_runs()),
        "get_run" => get_run(args.get("id").and_then(|v| v.as_i64()).unwrap_or(0)),
        "delete_run" => Ok(delete_run(args.get("id").and_then(|v| v.as_i64()).unwrap_or(0))),
        "list_schedules" => Ok(list_schedules()),
        "create_schedule" => {
            let s: ScheduleReq = serde_json::from_value(
                args.get("s").cloned().unwrap_or(json!({})),
            )
            .map_err(|e| format!("예약 형식 오류: {e}"))?;
            create_schedule(s)
        }
        "delete_schedule" => Ok(delete_schedule(
            args.get("id").and_then(|v| v.as_i64()).unwrap_or(0),
        )),
        "list_sites" => Ok(list_sites()),
        "save_site" => save_site(req(args)?),
        "delete_site" => Ok(delete_site(args.get("id").and_then(|v| v.as_i64()).unwrap_or(0))),
        "save_pages" => {
            // 화면은 {req, pages}를 평평하게 보냅니다. {s:{req,pages}}로 감싼 형태도 받아줍니다.
            let inner = args.get("s").cloned().unwrap_or_else(|| args.clone());
            let s: SavePagesReq = serde_json::from_value(inner)
                .map_err(|e| format!("하위 페이지 형식 오류: {e}"))?;
            save_pages(s)
        }
        "list_pages" => Ok(list_pages(args.get("site_id").or_else(|| args.get("siteId")).and_then(|v| v.as_i64()).unwrap_or(0))),
        "delete_pages" => Ok(delete_pages(args.get("site_id").or_else(|| args.get("siteId")).and_then(|v| v.as_i64()).unwrap_or(0))),
        "export_runs" => export_runs(
            args.get("format").and_then(|v| v.as_str()).map(|s| s.to_string()),
            args.get("id").and_then(|v| v.as_i64())),
        "get_stats" => Ok(get_stats()),
        "toggle_schedule" => Ok(toggle_schedule(
            args.get("id").and_then(|v| v.as_i64()).unwrap_or(0),
            args.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true))),
        "run_schedule_now" => run_schedule_now(args.get("id").and_then(|v| v.as_i64()).unwrap_or(0)),
        other => Err(format!("알 수 없는 명령: {other}")),
    }
}

fn handle(mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.clone(), String::new()),
    };
    let mut headers: HashMap<String, String> = HashMap::new();
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" || h == "\n" {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
        if headers.len() > 100 {
            break;
        }
    }
    let len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
        .min(2 * 1024 * 1024);
    let mut body = vec![0u8; len];
    if len > 0 {
        let _ = reader.read_exact(&mut body);
    }
    // 요청을 다 읽었으니 응답 대기(run_test 등)에는 읽기 제한을 풀어둡니다.
    let _ = stream.set_read_timeout(None);

    match (method.as_str(), path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => {
            send(&mut stream, 200, "text/html; charset=utf-8", INDEX_HTML.as_bytes())
        }
        ("GET", "/themes.css") => {
            send(&mut stream, 200, "text/css; charset=utf-8", THEMES_CSS.as_bytes())
        }
        ("GET", "/favicon.png") | ("GET", "/favicon.ico") | ("GET", "/icon.png") => {
            send(&mut stream, 200, "image/png", FAVICON_PNG)
        }
        ("GET", "/health") => send_json(
            &mut stream,
            200,
            &json!({"ok": true, "name": "bufflositetester-docker", "version": VERSION,
                    "desktop": "0.15.0", "oha": OHA_VERSION}),
        ),
        ("POST", "/api/invoke") => {
            if !authorized(&headers, &query) {
                send_json(&mut stream, 401, &json!({"error": "접속 토큰이 필요해요 (.env의 BUFFLO_TOKEN)."}));
                return;
            }
            let parsed: Value = serde_json::from_slice(&body).unwrap_or(json!({}));
            let cmd = parsed.get("cmd").and_then(|v| v.as_str()).unwrap_or("");
            let args = parsed.get("args").cloned().unwrap_or(json!({}));
            match dispatch(cmd, &args) {
                Ok(v) => send_json(&mut stream, 200, &v),
                Err(e) => send_json(&mut stream, 400, &json!({"error": e})),
            }
        }
        _ => send_json(&mut stream, 404, &json!({"error": "not found"})),
    }
}

fn main() {
    init_db();
    spawn_scheduler();
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(18098);
    let listener = TcpListener::bind(("0.0.0.0", port)).expect("bind failed");
    println!(
        "BuffloSiteTester Docker v{VERSION} (Desktop v0.15.0, oha {OHA_VERSION}) listening on 0.0.0.0:{port}, data={}",
        data_dir().display()
    );
    let host_port = std::env::var("BUFFLO_HOST_PORT").unwrap_or_else(|_| port.to_string());
    println!(
        "[bufflositetester] 접속: 이 컴퓨터 http://127.0.0.1:{host_port} / 집 안 다른 기기 http://192.168.x.x:{host_port} (x.x는 이 PC의 IP)"
    );
    if std::env::var("BUFFLO_TOKEN").unwrap_or_default().trim().is_empty() {
        println!("[bufflositetester] 경고: BUFFLO_TOKEN이 비어 있어 집 안 네트워크 누구나 부하 테스트를 실행할 수 있습니다. .env에 BUFFLO_TOKEN을 설정하세요.");
    } else {
        println!("[bufflositetester] BUFFLO_TOKEN 설정됨 — 웹 화면에서 토큰을 한 번 입력하세요.");
    }
    for stream in listener.incoming() {
        if let Ok(s) = stream {
            std::thread::spawn(move || handle(s));
        }
    }
}
