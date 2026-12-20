// 하위 페이지 크롤러 (Desktop v6 -> Docker v1에서 보강)
// v6까지는 어떤 사이트는 되고 어떤 사이트는 안 됐습니다. 원인과 수정:
//  - 봇 차단: User-Agent가 프로그램 이름뿐이라 403을 주는 사이트가 많았음
//    -> 브라우저와 같은 UA/Accept 헤더, 쿠키 유지, 리다이렉트 직접 따라가며
//       쿠키 수집, 429/503/연결오류 1회 재시도
//  - 자체서명 인증서 사이트: 테스트의 '인증서 허용'이 크롤에 안 넘어갔음
//    -> insecure 옵션을 크롤에도 전달
//  - JS 번들이 CDN(다른 호스트)에 있으면 통째로 건너뛰었음 -> 다른 호스트
//    JS도 읽고(중복 제거, 최대 40개) 경로는 원래 사이트 기준으로 해석
//  - <base href>, iframe/frame src, meta refresh를 안 봤음 -> 전부 봄
//  - Next.js 등에서 경로가 \/news 처럼 이스케이프돼 있으면 못 찾았음
//    -> 이스케이프 해제 후 추출, 인라인 스크립트 블록만 따로 추출
//  - location.href='news.html' 같은 상대 이동, 한글/@/괄호 경로를 버렸음
//    -> 상대 이동 패턴과 경로 문자 범위 확대
//  - sitemap이 크면 최대 페이지 수를 sitemap이 다 먹어 메뉴 페이지를 못 봄
//    -> 시작 페이지 링크를 먼저 큐에 넣고 sitemap은 그 뒤에 합침
//  - www/포트/추적 파라미터만 다른 같은 페이지를 따로 셈 -> 방문 키 정규화
//  - 시작 주소가 하위 도메인으로 리다이렉트되면 링크를 전부 버렸음
//    -> 같은 도메인 계열이면 최종 주소를 사이트 기준으로 채택
//  - 403/404 페이지 안 링크를 안 봤음, 본문 상한이 작아 잘렸음 -> 봄/확대
// 시작 URL에서 같은 호스트의 링크(<a href>)를 BFS로 따라가고,
// sitemap.xml / robots.txt의 Sitemap 항목도 합쳐서 사이트의 하위 페이지를
// 전부 찾습니다. 이미지·CSS·JS 같은 자산 파일과 외부 호스트, mailto: 등은
// 제외합니다. 찾은 페이지 목록을 그대로 부하 테스트 대상으로 씁니다.
//
// Tauri에 의존하지 않는 모듈이라 하네스로 따로 컴파일해 검증할 수 있습니다.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct CrawlOpts {
    pub max_pages: usize,
    pub max_depth: usize,
    pub include_sitemap: bool,
    pub headers: Vec<(String, String)>,
    pub timeout_sec: f64,
    pub insecure: bool, // 자체서명 인증서 허용 (테스트 설정과 동일하게)
}

impl Default for CrawlOpts {
    fn default() -> Self {
        Self {
            max_pages: 100,
            max_depth: 5,
            include_sitemap: true,
            headers: Vec::new(),
            timeout_sec: 10.0,
            insecure: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CrawledPage {
    pub url: String,
    pub depth: usize,
    pub status: u16, // 0 = 요청 자체가 실패
    pub content_type: String,
    pub title: String,
    pub error: String,
}

#[derive(Clone, Debug, Default)]
pub struct CrawlResult {
    pub pages: Vec<CrawledPage>,
    pub truncated: bool, // max_pages에 걸려 더 있는데 못 본 경우
    pub cancelled: bool,
    pub sitemap_urls: usize, // sitemap에서 얻은 URL 수
    pub links_found: usize,  // HTML 링크에서 찾은 같은 사이트 페이지 수
    pub script_files: usize, // 경로를 찾으려고 읽은 JS 파일 수
    pub script_routes: usize, // JS/인라인 스크립트 문자열에서 찾은 경로 수
    pub start_status: u16,   // 시작 페이지 상태 코드 (0 = 연결 실패)
    pub start_error: String, // 시작 페이지 연결 오류
    pub blocked_pages: usize, // 401/403/429로 막힌 페이지 수 (봇 차단/인증 진단)
    pub start_final_url: String, // 리다이렉트 후 시작 페이지 최종 주소
}

// ---------- 최소 URL 파싱/해석 (새 의존성 없이) ----------

#[derive(Clone, Debug, PartialEq, Eq)]
struct Parts {
    scheme: String,    // http | https (소문자)
    authority: String, // host[:port] (소문자, 기본 포트 제거)
    path: String,      // 항상 / 로 시작
    query: Option<String>,
}

impl Parts {
    fn origin(&self) -> String {
        format!("{}://{}", self.scheme, self.authority)
    }
    fn to_url(&self) -> String {
        match &self.query {
            Some(q) if !q.is_empty() => format!("{}{}?{}", self.origin(), self.path, q),
            _ => format!("{}{}", self.origin(), self.path),
        }
    }
}

/// 같은 사이트인지: http->https 이동과 www 유무는 같은 사이트로 봅니다.
/// (v4는 origin이 글자까지 같아야 해서, http로 넣으면 https로 넘어간 뒤
/// 링크를 전부 버려 하위 페이지를 하나도 못 찾았습니다.)
fn host_only(authority: &str) -> &str {
    let h = authority.strip_prefix("www.").unwrap_or(authority);
    if let Some(end) = h.find(']') {
        return &h[..=end]; // IPv6 [::1]:9000 -> [::1]
    }
    match h.rfind(':') {
        Some(i) => &h[..i],
        None => h,
    }
}

fn same_site(a: &Parts, b: &Parts) -> bool {
    // www 유무와 포트 차이는 같은 사이트로 봅니다 (집 안 서비스 링크가
    // 포트를 빼고 적힌 경우가 많습니다).
    host_only(&a.authority) == host_only(&b.authority)
}

/// 시작 주소가 같은 도메인 계열 하위 도메인으로 넘어갔는지
/// (example.com -> m.example.com / ko.example.com 등).
fn same_domain_family(a: &Parts, b: &Parts) -> bool {
    let (ha, hb) = (host_only(&a.authority), host_only(&b.authority));
    ha == hb || ha.ends_with(&format!(".{hb}")) || hb.ends_with(&format!(".{ha}"))
}

/// 방문 중복 판정 키: 스킴과 www 차이는 같은 페이지로 봅니다.
fn visit_key(p: &Parts) -> String {
    let host = host_only(&p.authority);
    let path = if p.path.len() > 1 {
        p.path.trim_end_matches('/')
    } else {
        &p.path
    };
    // 추적 파라미터와 순서만 다른 같은 페이지는 한 번만 봅니다.
    let mut params: Vec<&str> = p
        .query
        .as_deref()
        .unwrap_or("")
        .split('&')
        .filter(|kv| {
            let k = kv.split('=').next().unwrap_or("").to_ascii_lowercase();
            !k.is_empty()
                && !k.starts_with("utm_")
                && !matches!(k.as_str(), "fbclid" | "gclid" | "dclid" | "msclkid" | "_ga" | "mc_cid" | "mc_eid")
        })
        .collect();
    params.sort();
    if params.is_empty() {
        format!("{host}{path}")
    } else {
        format!("{host}{path}?{}", params.join("&"))
    }
}

/// 공백/한글 등이 든 경로를 요청 가능한 형태로 인코딩합니다 (%XX는 유지).
fn encode_url_part(s: &str) -> String {
    let mut out = String::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'%' && i + 2 < bytes.len()
            && (bytes[i + 1] as char).is_ascii_hexdigit()
            && (bytes[i + 2] as char).is_ascii_hexdigit()
        {
            out.push_str(&s[i..i + 3]);
            i += 3;
        } else if b.is_ascii_graphic() && b != b'"' && b != b'<' && b != b'>' {
            out.push(b as char);
            i += 1;
        } else {
            out.push_str(&format!("%{b:02X}"));
            i += 1;
        }
    }
    out
}

fn parse_absolute(url: &str) -> Option<Parts> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let rest = rest.split('#').next().unwrap_or("");
    let (authority, tail) = match rest.find(|c| c == '/' || c == '?') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    if authority.is_empty() {
        return None;
    }
    // userinfo는 버립니다 (자격증명을 URL에 남기지 않음)
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let mut authority = authority.to_ascii_lowercase();
    if (scheme == "http" && authority.ends_with(":80"))
        || (scheme == "https" && authority.ends_with(":443"))
    {
        if let Some(i) = authority.rfind(':') {
            authority.truncate(i);
        }
    }
    let (path, query) = if let Some(q) = tail.strip_prefix('?') {
        ("/".to_string(), Some(q.to_string()))
    } else if let Some((p, q)) = tail.split_once('?') {
        (p.to_string(), Some(q.to_string()))
    } else if tail.is_empty() {
        ("/".to_string(), None)
    } else {
        (tail.to_string(), None)
    };
    Some(Parts {
        scheme,
        authority,
        path: encode_url_part(&normalize_path(&path)),
        query: query
            .map(|q| {
                q.split('&')
                    .filter(|kv| {
                        let k = kv.split('=').next().unwrap_or("").to_ascii_lowercase();
                        !k.is_empty()
                            && !k.starts_with("utm_")
                            && !matches!(k.as_str(), "fbclid" | "gclid" | "dclid" | "msclkid" | "_ga" | "mc_cid" | "mc_eid")
                    })
                    .collect::<Vec<_>>()
                    .join("&")
            })
            .filter(|q| !q.is_empty())
            .map(|q| encode_url_part(&q)),
    })
}

/// `.` / `..` 구간을 정리합니다. 중복 슬래시는 하나로 줄입니다.
fn normalize_path(path: &str) -> String {
    let trailing_slash = path.ends_with('/') || path.ends_with("/.") || path.ends_with("/..");
    let mut segs: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                segs.pop();
            }
            s => segs.push(s),
        }
    }
    let mut out = String::from("/");
    out.push_str(&segs.join("/"));
    if trailing_slash && !out.ends_with('/') {
        out.push('/');
    }
    out
}

fn has_scheme(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() => {}
        _ => return false,
    }
    for c in chars {
        if c == ':' {
            return true;
        }
        if !(c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
            return false;
        }
    }
    false
}

/// href를 base 기준으로 절대 URL로 해석합니다. 페이지가 아닌 링크는 None.
fn resolve(base: &Parts, href_raw: &str) -> Option<Parts> {
    let href = href_raw
        .trim()
        .replace("&amp;", "&")
        .replace("&#38;", "&")
        .replace("&#x26;", "&")
        .replace("&#X26;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace('\\', "/");
    if href.is_empty() {
        return None;
    }
    // SPA 해시 라우트 (#/news) 는 실제 경로 /news 로 봅니다.
    if let Some(route) = href.strip_prefix("#/") {
        return parse_absolute(&format!("{}/{}", base.origin(), route));
    }
    if href.starts_with('#') {
        return None;
    }
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("mailto:")
        || lower.starts_with("tel:")
        || lower.starts_with("javascript:")
        || lower.starts_with("data:")
        || lower.starts_with("blob:")
        || lower.starts_with("sms:")
    {
        return None;
    }
    if let Some(rest) = href.strip_prefix("//") {
        return parse_absolute(&format!("{}://{}", base.scheme, rest));
    }
    if has_scheme(&href) {
        return parse_absolute(&href);
    }
    if href.starts_with('/') {
        return parse_absolute(&format!("{}{}", base.origin(), href));
    }
    if href.starts_with('?') {
        let mut p = base.clone();
        p.query = Some(href[1..].split('#').next().unwrap_or("").to_string());
        p.query = p.query.filter(|q| !q.is_empty());
        return Some(p);
    }
    // 상대 경로: base의 디렉터리 기준
    let dir = match base.path.rfind('/') {
        Some(i) => &base.path[..=i],
        None => "/",
    };
    parse_absolute(&format!("{}{}{}", base.origin(), dir, href))
}

const ASSET_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "svg", "webp", "ico", "bmp", "avif", "css", "js", "mjs", "map",
    "json", "xml", "txt", "pdf", "zip", "gz", "tar", "rar", "7z", "mp3", "mp4", "wav", "ogg",
    "webm", "mov", "avi", "woff", "woff2", "ttf", "otf", "eot", "doc", "docx", "xls", "xlsx",
    "ppt", "pptx", "csv", "rss", "atom", "wasm", "bin", "exe", "dmg", "apk", "deb", "rpm",
];

fn is_asset(parts: &Parts) -> bool {
    let last = parts.path.rsplit('/').next().unwrap_or("");
    match last.rsplit_once('.') {
        Some((_, ext)) => ASSET_EXTS.contains(&ext.to_ascii_lowercase().as_str()),
        None => false,
    }
}

/// 로그아웃/삭제 같은 동작 링크는 크롤로 밟지 않습니다.
fn is_dangerous(parts: &Parts) -> bool {
    let p = parts.path.to_ascii_lowercase();
    ["/logout", "/signout", "/sign-out", "/delete", "/remove"]
        .iter()
        .any(|k| p.contains(k))
}

// ---------- HTML에서 링크/제목 뽑기 ----------

/// 속성값들을 뽑습니다. attr 이름 뒤 = 값 형태만 봅니다.
fn extract_attr_values(html: &str, attrs: &[&str]) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let bytes = html.as_bytes();
    let mut out = Vec::new();
    for attr in attrs {
        let mut i = 0usize;
        while let Some(pos) = lower[i..].find(attr) {
            let start = i + pos + attr.len();
            // data-href 안의 href 처럼 앞 글자가 이름의 일부면 건너뜁니다.
            let before_ok = i + pos == 0
                || !(bytes[i + pos - 1] as char).is_ascii_alphanumeric()
                    && bytes[i + pos - 1] != b'-'
                    && bytes[i + pos - 1] != b'_';
            let mut j = start;
            while j < bytes.len() && (bytes[j] as char).is_whitespace() {
                j += 1;
            }
            if !before_ok || j >= bytes.len() || bytes[j] != b'=' {
                i = start;
                continue;
            }
            j += 1;
            while j < bytes.len() && (bytes[j] as char).is_whitespace() {
                j += 1;
            }
            if j >= bytes.len() {
                break;
            }
            let (val, next) = if bytes[j] == b'"' || bytes[j] == b'\'' {
                let quote = bytes[j];
                let vstart = j + 1;
                let mut k = vstart;
                while k < bytes.len() && bytes[k] != quote {
                    k += 1;
                }
                (&html[vstart..k.min(html.len())], (k + 1).min(html.len()))
            } else {
                let vstart = j;
                let mut k = vstart;
                while k < bytes.len() && !(bytes[k] as char).is_whitespace() && bytes[k] != b'>' {
                    k += 1;
                }
                (&html[vstart..k], k)
            };
            if !val.trim().is_empty() {
                out.push(val.trim().to_string());
            }
            i = next.max(start);
            if i >= html.len() {
                break;
            }
        }
    }
    out
}

fn extract_links(html: &str) -> Vec<String> {
    // <a href>만이 아니라 폼/프레임/버튼이 가리키는 페이지도 봅니다.
    // JS로 화면을 만드는 사이트는 링크가 href가 아닌 곳에 있는 경우가 많습니다.
    // <base href>는 페이지가 아니라 해석 기준이라 빼고 봅니다.
    let cleaned;
    let html = {
        let lower = html.to_ascii_lowercase();
        if let Some(pos) = lower.find("<base") {
            let end = lower[pos..].find('>').map(|e| pos + e + 1).unwrap_or(html.len());
            cleaned = format!("{}{}", &html[..pos], &html[end..]);
            &cleaned
        } else {
            html
        }
    };
    let mut out = extract_attr_values(
        html,
        &[
            "href",
            "action",
            "formaction",
            "data-href",
            "data-url",
            "data-link",
            "data-route",
            "data-path",
            // iframe/frame/embed의 src는 페이지인 경우가 많습니다.
            // img/script src는 자산 확장자 필터에서 걸러집니다.
            "src",
        ],
    );
    out.extend(extract_meta_refresh(html));
    out
}

/// <meta http-equiv="refresh" content="0; url=/next"> 대상
fn extract_meta_refresh(html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(pos) = lower[i..].find("refresh") {
        let at = i + pos;
        let window_end = (at + 300).min(html.len());
        let window = &html[at..window_end];
        let wlower = window.to_ascii_lowercase();
        if let Some(upos) = wlower.find("url=") {
            let rest = window[upos + 4..].trim_start();
            let rest = rest.trim_start_matches(['"', '\'']);
            let end = rest
                .find(['"', '\'', '>', ' ', ';'])
                .unwrap_or(rest.len());
            let v = rest[..end].trim();
            if !v.is_empty() {
                out.push(v.to_string());
            }
        }
        i = at + 7;
        if i >= html.len() {
            break;
        }
    }
    out
}

/// <base href="..."> — 상대 링크 해석 기준이 바뀝니다.
fn extract_base_href(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let pos = lower.find("<base")?;
    let end = lower[pos..].find('>').map(|e| pos + e).unwrap_or(html.len());
    extract_attr_values(&html[pos..end], &["href"]).into_iter().next()
}

/// 인라인 <script>...</script> 내용만 뽑습니다 (본문 전체를 JS 문자열로
/// 스캔하면 따옴표가 어긋나 경로를 놓칩니다). __NEXT_DATA__ 같은
/// JSON 스크립트도 포함됩니다.
fn extract_inline_scripts(html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(pos) = lower[i..].find("<script") {
        let tag_start = i + pos;
        let Some(gt) = lower[tag_start..].find('>') else { break };
        let body_start = tag_start + gt + 1;
        let Some(end) = lower[body_start..].find("</script") else { break };
        let body = &html[body_start..body_start + end];
        if !body.trim().is_empty() {
            out.push(body.to_string());
        }
        i = body_start + end + 9;
        if i >= html.len() {
            break;
        }
    }
    out
}

fn extract_script_srcs(html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(pos) = lower[i..].find("<script") {
        let tag_start = i + pos;
        let tag_end = lower[tag_start..]
            .find('>')
            .map(|e| tag_start + e)
            .unwrap_or(html.len());
        for v in extract_attr_values(&html[tag_start..tag_end], &["src"]) {
            out.push(v);
        }
        i = tag_end + 1;
        if i >= html.len() {
            break;
        }
    }
    out
}

/// JS/인라인 스크립트 안의 문자열에서 페이지 경로를 뽑습니다.
/// SPA는 메뉴 링크가 HTML에 없고 JS 번들 안 "/news" 같은 문자열로만
/// 있어서, v4는 시작 페이지만 찾고 하위 페이지를 못 찾았습니다.
fn extract_script_routes(text: &str) -> Vec<String> {
    // Next.js/JSON 임베드처럼 \/news, \u002fnews 로 이스케이프된 경로를 풉니다.
    let text = text
        .replace("\\/", "/")
        .replace("\\u002f", "/")
        .replace("\\u002F", "/")
        .replace("\\u003a", ":")
        .replace("\\u003A", ":");
    let text = text.as_str();
    let mut out: Vec<String> = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'"' || c == b'\'' || c == b'`' {
            let quote = c;
            let start = i + 1;
            let mut k = start;
            while k < bytes.len() && bytes[k] != quote {
                if bytes[k] == b'\\' {
                    k += 1;
                }
                k += 1;
            }
            if k > start && k - start <= 200 {
                if let Ok(v) = std::str::from_utf8(&bytes[start..k]) {
                    if let Some(route) = route_candidate(v) {
                        out.push(route);
                    }
                }
            }
            i = k + 1;
        } else {
            i += 1;
        }
    }
    // path: "news" / to: "news" 처럼 슬래시 없는 라우트 정의와
    // location.href='news.html', router.push('about') 같은 상대 이동도 봅니다.
    let lower = text.to_ascii_lowercase();
    for (key, root_relative) in [
        ("path:", true), ("to:", true), ("href:", true), ("url:", true),
        ("route:", true), ("link:", true),
        ("location.href", false), ("location.assign", false),
        ("location.replace", false), ("window.open", false),
        ("router.push", false), ("router.replace", false),
        ("navigate(", false), ("history.pushstate", false),
        ("history.replacestate", false),
    ] {
        let mut i = 0usize;
        while let Some(pos) = lower[i..].find(key) {
            let rest = &text[i + pos + key.len()..];
            // 키와 값 사이의 = ( ) , 공백 등을 건너뛰고 첫 따옴표를 찾습니다.
            let rest_trim = rest.trim_start_matches(|c: char| {
                c.is_whitespace() || matches!(c, '=' | '(' | ',' | ':')
            });
            if let Some(q) = rest_trim.chars().next() {
                if q == '"' || q == '\'' || q == '`' {
                    if let Some(end) = rest_trim[1..].find(q) {
                        let v = &rest_trim[1..1 + end];
                        if let Some(route) = relative_route_candidate(v, root_relative) {
                            out.push(route);
                        }
                    }
                }
            }
            i += pos + key.len();
        }
    }
    out.sort();
    out.dedup();
    out
}

/// 상대 경로 후보 (news, news.html, ./about, sub/page). 절대 경로는
/// route_candidate가 이미 잡으므로 여기서는 상대만 정규화합니다.
fn relative_route_candidate(v: &str, root_relative: bool) -> Option<String> {
    let v = v.trim();
    if v.is_empty() || v.len() > 160 || v.starts_with('/') || v.starts_with('#') {
        return route_candidate(v);
    }
    if v.contains("://") || v.contains(|c| matches!(c, '$' | '{' | '}' | '*' | ' ' | '<' | '>' | '\\')) {
        return None;
    }
    let clean = v.strip_prefix("./").unwrap_or(v);
    if !clean.chars().any(|c| c.is_alphabetic()) {
        return None;
    }
    // 확장자 없는 한 단어(예: "GET", "application/json"의 조각)는
    // 라우트 키 뒤에서만 오므로 페이지 이름으로 봅니다. 단, 흔한
    // 비페이지 값은 뺍니다.
    let lower = clean.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "get" | "post" | "put" | "delete" | "patch" | "head" | "json" | "html"
            | "true" | "false" | "null" | "undefined"
    ) {
        return None;
    }
    if !clean.chars().all(|c| {
        c.is_alphanumeric() || matches!(c, '-' | '_' | '/' | '.' | '~' | '%' | '?' | '=' | '&' | '+' | '@' | '(' | ')' | ',')
    }) {
        return None;
    }
    if root_relative {
        // 라우트 정의(path:"ranking")는 사이트 루트 기준입니다.
        return route_candidate(&format!("/{clean}"));
    }
    // 상대 이동(location.href='news.html')은 그대로 돌려줘서 resolve()가
    // 현재 페이지 폴더 기준으로 해석하게 합니다.
    route_candidate(&format!("/{clean}"))?;
    Some(clean.to_string())
}

/// 문자열이 페이지 경로로 볼 만한지 검사합니다.
fn route_candidate(v: &str) -> Option<String> {
    let v = v.trim();
    let path = if let Some(r) = v.strip_prefix("#/") {
        format!("/{}", r)
    } else if v.starts_with('/') && !v.starts_with("//") {
        v.to_string()
    } else {
        return None;
    };
    if path.len() < 2 || path.len() > 200 {
        return None;
    }
    // 템플릿/파라미터/와일드카드 경로는 실제 주소가 아니라서 뺍니다.
    // (:id 처럼 구간이 콜론으로 시작하는 경우만 파라미터로 봅니다.
    //  /time/12:30 같은 실제 경로는 살립니다.)
    if path.contains(|c| matches!(c, '$' | '{' | '}' | '*' | ' ' | '<' | '>' | '\\' | '[' | ']')) {
        return None;
    }
    if path.split('/').any(|seg| seg.starts_with(':')) {
        return None;
    }
    if !path.chars().all(|c| {
        c.is_alphanumeric()
            || matches!(c, '-' | '_' | '/' | '.' | '~' | '%' | '?' | '=' | '&' | '+' | '@' | '(' | ')' | ',' | ';' | ':' | '!')
    }) {
        return None;
    }
    let lower = path.to_ascii_lowercase();
    // API/정적 자산 경로는 페이지가 아닙니다.
    for prefix in [
        "/api/", "/static/", "/assets/", "/_next/", "/wp-json/", "/wp-admin/", "/favicon",
        "/robots.txt", "/sitemap",
    ] {
        if lower.starts_with(prefix) {
            return None;
        }
    }
    if !path.chars().any(|c| c.is_alphabetic()) {
        return None;
    }
    Some(path)
}

fn extract_title(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    if let Some(s) = lower.find("<title") {
        if let Some(gt) = lower[s..].find('>') {
            let start = s + gt + 1;
            if let Some(end) = lower[start..].find("</title>") {
                let raw = &html[start..start + end];
                let text = raw
                    .replace("&amp;", "&")
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&quot;", "\"")
                    .replace("&#39;", "'");
                return text.split_whitespace().collect::<Vec<_>>().join(" ");
            }
        }
    }
    String::new()
}

fn extract_locs(xml: &str) -> Vec<String> {
    let lower = xml.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(pos) = lower[i..].find("<loc>") {
        let start = i + pos + 5;
        if let Some(end) = lower[start..].find("</loc>") {
            let v = xml[start..start + end]
                .trim()
                .trim_start_matches("<![CDATA[")
                .trim_end_matches("]]>")
                .trim()
                .replace("&amp;", "&")
                .to_string();
            if !v.is_empty() {
                out.push(v);
            }
            i = start + end + 6;
        } else {
            break;
        }
    }
    out
}

// ---------- 가져오기 ----------

// 자체서명 인증서 허용용 검증기 (insecure 옵션을 켰을 때만 사용)
#[derive(Debug)]
struct InsecureVerifier(std::sync::Arc<rustls::crypto::CryptoProvider>);
impl rustls::client::danger::ServerCertVerifier for InsecureVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message, cert, dss, &self.0.signature_verification_algorithms)
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message, cert, dss, &self.0.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

fn insecure_tls_config() -> std::sync::Arc<rustls::ClientConfig> {
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS12, &rustls::version::TLS13])
        .expect("tls versions")
        .dangerous()
        .with_custom_certificate_verifier(std::sync::Arc::new(InsecureVerifier(provider)))
        .with_no_client_auth();
    std::sync::Arc::new(config)
}

fn agent(opts: &CrawlOpts) -> ureq::Agent {
    let timeout = if opts.timeout_sec > 0.0 {
        opts.timeout_sec.min(30.0)
    } else {
        10.0
    };
    // 프로그램 이름만 있는 UA는 봇 차단(403)에 걸리는 사이트가 많아서
    // 브라우저와 같은 모양으로 보냅니다. 리다이렉트는 쿠키를 모으려고
    // 직접 따라갑니다 (redirects(0)).
    let mut builder = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(Duration::from_secs_f64(timeout))
        .user_agent(
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) \
             Chrome/131.0.0.0 Safari/537.36 BuffloSiteTester/1.0",
        );
    if opts.insecure {
        builder = builder.tls_config(insecure_tls_config());
    }
    builder.build()
}

// 사이트가 심은 쿠키를 호스트별로 유지합니다 (동의/세션 쿠키가 있어야
// 페이지가 열리는 사이트 대응). 사용자 헤더에 Cookie가 있으면 그쪽 우선.
static COOKIES: Mutex<Option<HashMap<String, Vec<(String, String)>>>> = Mutex::new(None);

fn cookie_header_for(url: &str) -> Option<String> {
    let parts = parse_absolute(url)?;
    let host = host_only(&parts.authority).to_string();
    let guard = COOKIES.lock().ok()?;
    let jar = guard.as_ref()?.get(&host)?;
    if jar.is_empty() {
        return None;
    }
    Some(jar.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; "))
}

fn store_cookies(url: &str, set_cookies: &[String]) {
    if set_cookies.is_empty() {
        return;
    }
    let Some(parts) = parse_absolute(url) else { return };
    let host = host_only(&parts.authority).to_string();
    if let Ok(mut guard) = COOKIES.lock() {
        let jar = guard.get_or_insert_with(HashMap::new).entry(host).or_default();
        for sc in set_cookies {
            let first = sc.split(';').next().unwrap_or("").trim();
            if let Some((k, v)) = first.split_once('=') {
                let (k, v) = (k.trim().to_string(), v.trim().to_string());
                jar.retain(|(ek, _)| ek != &k);
                if !v.is_empty() {
                    jar.push((k, v));
                }
            }
        }
    }
}

struct Fetched {
    status: u16,
    content_type: String,
    final_url: String,
    body: String,
    error: String,
}

fn fetch_once(agent: &ureq::Agent, opts: &CrawlOpts, url: &str, cap: usize) -> Fetched {
    let user_has = |name: &str| {
        opts.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name))
    };
    let mut current = url.to_string();
    for _hop in 0..6 {
        let mut req = agent.get(&current);
        if !user_has("accept") {
            req = req.set(
                "Accept",
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            );
        }
        if !user_has("accept-language") {
            req = req.set("Accept-Language", "ko-KR,ko;q=0.9,en;q=0.8");
        }
        if !user_has("accept-encoding") {
            req = req.set("Accept-Encoding", "gzip");
        }
        if !user_has("cookie") {
            if let Some(c) = cookie_header_for(&current) {
                req = req.set("Cookie", &c);
            }
        }
        for (k, v) in &opts.headers {
            req = req.set(k, v);
        }
        let resp = match req.call() {
            Ok(r) => r,
            Err(ureq::Error::Status(_, r)) => r,
            Err(ureq::Error::Transport(e)) => {
                return Fetched {
                    status: 0,
                    content_type: String::new(),
                    final_url: current,
                    body: String::new(),
                    error: e.to_string().chars().take(160).collect(),
                };
            }
        };
        let status = resp.status();
        let set_cookies: Vec<String> =
            resp.all("set-cookie").iter().map(|s| s.to_string()).collect();
        store_cookies(&current, &set_cookies);
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if let Some(loc) = resp.header("location") {
                let base = parse_absolute(&current);
                let next = base
                    .as_ref()
                    .and_then(|b| resolve(b, loc))
                    .map(|p| p.to_url());
                if let Some(next) = next {
                    if next != current {
                        current = next;
                        continue;
                    }
                }
            }
        }
        let ct = resp
            .header("content-type")
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let mut buf = Vec::new();
        let _ = resp.into_reader().take(cap as u64).read_to_end(&mut buf);
        // sitemap.xml.gz처럼 파일 자체가 gzip인 경우 (Content-Encoding이
        // 없어 ureq가 풀어주지 않음) 직접 풉니다.
        if buf.starts_with(&[0x1f, 0x8b]) {
            let mut decoded = Vec::new();
            if flate2::read::GzDecoder::new(&buf[..])
                .take(cap as u64)
                .read_to_end(&mut decoded)
                .is_ok()
                && !decoded.is_empty()
            {
                buf = decoded;
            }
        }
        return Fetched {
            status,
            content_type: ct,
            final_url: current,
            body: String::from_utf8_lossy(&buf).into_owned(),
            error: String::new(),
        };
    }
    Fetched {
        status: 0,
        content_type: String::new(),
        final_url: current,
        body: String::new(),
        error: "리다이렉트가 너무 많아요".to_string(),
    }
}

fn fetch(agent: &ureq::Agent, opts: &CrawlOpts, url: &str, cap: usize) -> Fetched {
    let f = fetch_once(agent, opts, url, cap);
    // 일시적인 연결 오류/과부하 응답은 한 번만 다시 시도합니다.
    if f.status == 0 || matches!(f.status, 429 | 503) {
        std::thread::sleep(Duration::from_millis(500));
        let retry = fetch_once(agent, opts, url, cap);
        if retry.status != 0 {
            return retry;
        }
        return f;
    }
    f
}

/// sitemap.xml (+ robots.txt의 Sitemap:)에서 페이지 URL을 모읍니다.
fn sitemap_urls(
    agent: &ureq::Agent,
    opts: &CrawlOpts,
    start: &Parts,
    cancel: &AtomicBool,
) -> Vec<String> {
    let mut sitemaps: Vec<String> = [
        "/sitemap.xml",
        "/sitemap_index.xml",
        "/sitemap-index.xml",
        "/wp-sitemap.xml",
    ]
    .iter()
    .map(|p| format!("{}{}", start.origin(), p))
    .collect();
    // robots.txt에 적힌 Sitemap: 주소도 봅니다.
    let robots = fetch(
        agent,
        opts,
        &format!("{}/robots.txt", start.origin()),
        256 * 1024,
    );
    if robots.status == 200 {
        for line in robots.body.lines() {
            let line = line.trim();
            if line.to_ascii_lowercase().starts_with("sitemap:") {
                if let Some(u) = line.split_once(':').map(|(_, v)| v.trim()) {
                    // "https://..." 의 첫 콜론 뒤가 아니라 전체 URL이 필요하므로 다시 자릅니다.
                    let full = line[8..].trim();
                    let _ = u;
                    if !full.is_empty() && !sitemaps.iter().any(|s| s == full) {
                        sitemaps.push(full.to_string());
                    }
                }
            }
        }
    }
    let mut pages: Vec<String> = Vec::new();
    let mut seen_sitemaps: HashSet<String> = HashSet::new();
    let mut idx = 0;
    while idx < sitemaps.len() && idx < 12 {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let sm = sitemaps[idx].clone();
        idx += 1;
        if !seen_sitemaps.insert(sm.clone()) {
            continue;
        }
        let f = fetch(agent, opts, &sm, 5 * 1024 * 1024);
        if f.status != 200 || f.body.is_empty() {
            continue;
        }
        let is_index = f.body.to_ascii_lowercase().contains("<sitemapindex");
        for loc in extract_locs(&f.body) {
            let loc_lower = loc.to_ascii_lowercase();
            if is_index || loc_lower.ends_with(".xml") || loc_lower.ends_with(".xml.gz") {
                if sitemaps.len() < 12 && !sitemaps.contains(&loc) {
                    sitemaps.push(loc);
                }
            } else {
                pages.push(loc);
            }
        }
    }
    pages
}

/// 시작 URL부터 같은 호스트 하위 페이지를 전부 찾습니다 (BFS).
pub fn crawl(
    start_url: &str,
    opts: &CrawlOpts,
    cancel: &AtomicBool,
) -> Result<CrawlResult, String> {
    // 스킴 없이 treemap.mooo.com 처럼 넣어도 https:// 를 붙여서 봅니다.
    let raw = start_url.trim();
    let with_scheme;
    let raw = if raw.contains("://") {
        raw
    } else {
        with_scheme = format!("https://{}", raw);
        &with_scheme
    };
    let start = parse_absolute(raw)
        .ok_or_else(|| "사이트 주소를 확인하세요. 예: https://treemap.mooo.com".to_string())?;
    let max_pages = opts.max_pages.clamp(1, 2000);
    let max_depth = opts.max_depth.min(20);
    let agent = agent(opts);
    let mut result = CrawlResult::default();
    // 사이트 기준 주소: 시작 주소가 같은 도메인 계열로 리다이렉트되면
    // (example.com -> m.example.com) 최종 주소로 바꿉니다.
    let mut site = start.clone();
    let mut seen_scripts: HashSet<String> = HashSet::new();
    let mut sitemap_done = false;

    let mut visited: HashSet<String> = HashSet::new();
    let mut frontier: Vec<(Parts, usize)> = Vec::new();
    visited.insert(visit_key(&start));
    frontier.push((start.clone(), 0));

    while !frontier.is_empty() {
        if cancel.load(Ordering::SeqCst) {
            result.cancelled = true;
            break;
        }
        if result.pages.len() >= max_pages {
            result.truncated = true;
            break;
        }
        let level = std::mem::take(&mut frontier);
        let first_level = level.iter().any(|(_, d)| *d == 0);
        // 같은 깊이는 최대 8개씩 동시에 가져옵니다.
        let mut fetched: Vec<(Parts, usize, Fetched)> = Vec::new();
        for chunk in level.chunks(8) {
            if cancel.load(Ordering::SeqCst) {
                result.cancelled = true;
                break;
            }
            let mut handles = Vec::new();
            for (parts, depth) in chunk {
                let agent = agent.clone();
                let opts = opts.clone();
                let parts = parts.clone();
                let depth = *depth;
                handles.push(std::thread::spawn(move || {
                    let f = fetch(&agent, &opts, &parts.to_url(), 4 * 1024 * 1024);
                    (parts, depth, f)
                }));
            }
            for h in handles {
                if let Ok(v) = h.join() {
                    fetched.push(v);
                }
            }
        }

        for (parts, depth, f) in fetched {
            if result.pages.len() >= max_pages {
                result.truncated = true;
                break;
            }
            if depth == 0 && result.start_status == 0 {
                result.start_status = f.status;
                result.start_error = f.error.clone();
                result.start_final_url = f.final_url.clone();
                if let Some(final_parts) = parse_absolute(&f.final_url) {
                    if same_domain_family(&final_parts, &start) {
                        site = final_parts;
                    }
                }
            }
            if matches!(f.status, 401 | 403 | 429) {
                result.blocked_pages += 1;
            }
            let body_lower = f.body.to_ascii_lowercase();
            let is_html = f.content_type.contains("html")
                || f.content_type.contains("xhtml")
                || (!f.content_type.contains("json")
                    && !f.content_type.contains("xml")
                    && !f.content_type.starts_with("image/")
                    && (body_lower.contains("<html")
                        || body_lower.contains("<!doctype")
                        || body_lower.contains("href")
                        || body_lower.contains("<script")));
            result.pages.push(CrawledPage {
                url: parts.to_url(),
                depth,
                status: f.status,
                content_type: f.content_type.clone(),
                title: if is_html {
                    extract_title(&f.body)
                } else {
                    String::new()
                },
                error: f.error.clone(),
            });
            // 403/404 페이지에도 메뉴 링크가 있는 경우가 많아서, 본문이
            // HTML이면 상태와 상관없이 링크를 봅니다.
            if depth >= max_depth || f.body.is_empty() {
                continue;
            }
            // 리다이렉트 최종 주소 기준으로 상대 링크를 해석하되,
            // 다른 사이트로 넘어간 경우 그쪽 링크는 따라가지 않습니다.
            let page_base = parse_absolute(&f.final_url).unwrap_or_else(|| parts.clone());
            if !same_site(&page_base, &site) && !same_domain_family(&page_base, &site) {
                continue;
            }
            // <base href>가 있으면 상대 링크 기준이 그쪽입니다.
            let base = if is_html {
                extract_base_href(&f.body)
                    .and_then(|b| resolve(&page_base, &b))
                    .unwrap_or_else(|| page_base.clone())
            } else {
                page_base.clone()
            };
            // (후보, HTML 링크에서 왔는지)
            let mut candidates: Vec<(String, bool)> = Vec::new();
            if is_html {
                for link in extract_links(&f.body) {
                    candidates.push((link, true));
                }
                // onclick="location.href='/news'" 같은 이동도 봅니다.
                for oc in extract_attr_values(&f.body, &["onclick"]) {
                    for route in extract_script_routes(&oc) {
                        candidates.push((route, true));
                    }
                }
                // 인라인 스크립트 블록 안 경로 (SPA 라우트, __NEXT_DATA__)
                let mut routes: Vec<String> = Vec::new();
                for script in extract_inline_scripts(&f.body) {
                    routes.extend(extract_script_routes(&script));
                }
                routes.sort();
                routes.dedup();
                result.script_routes += routes.len();
                for route in routes {
                    candidates.push((route, false));
                }
            } else if f.content_type.contains("json") {
                let routes = extract_script_routes(&f.body);
                result.script_routes += routes.len();
                for route in routes {
                    candidates.push((route, false));
                }
            }
            // 연결된 JS 파일 안 경로 (메뉴가 JS로 만들어지는 사이트).
            // 번들이 CDN(다른 호스트)에 있어도 읽고, 경로는 원래 사이트
            // 기준으로 해석합니다. 같은 파일은 한 번만 읽습니다.
            if is_html && depth <= 2 && result.script_files < 40 {
                for src in extract_script_srcs(&f.body) {
                    if result.script_files >= 40 || cancel.load(Ordering::SeqCst) {
                        break;
                    }
                    if let Some(sp) = resolve(&base, &src) {
                        if !seen_scripts.insert(sp.to_url()) {
                            continue;
                        }
                        result.script_files += 1;
                        let sf = fetch(&agent, opts, &sp.to_url(), 6 * 1024 * 1024);
                        if sf.status == 200 && !sf.body.is_empty() {
                            let routes = extract_script_routes(&sf.body);
                            result.script_routes += routes.len();
                            for route in routes {
                                candidates.push((route, false));
                            }
                        }
                    }
                }
            }
            let mut seen_here: HashSet<String> = HashSet::new();
            for (href, is_link) in candidates {
                if let Some(p) = resolve(&base, &href) {
                    if !same_site(&p, &site) || is_asset(&p) || is_dangerous(&p) {
                        continue;
                    }
                    if is_link {
                        result.links_found += 1;
                    }
                    if !seen_here.insert(visit_key(&p)) {
                        continue;
                    }
                    if visited.insert(visit_key(&p)) {
                        if visited.len() <= max_pages {
                            frontier.push((p, depth + 1));
                        } else {
                            result.truncated = true;
                        }
                    }
                }
            }
        }

        // sitemap은 시작 페이지 링크를 먼저 큐에 넣은 뒤에 합칩니다.
        // (sitemap이 크면 최대 페이지 수를 다 먹어 메뉴 페이지를 못 봤습니다)
        if first_level && !sitemap_done {
            sitemap_done = true;
            if opts.include_sitemap && max_depth >= 1 && !cancel.load(Ordering::SeqCst) {
                for u in sitemap_urls(&agent, opts, &site, cancel) {
                    if let Some(p) = parse_absolute(&u) {
                        if same_site(&p, &site) && !is_asset(&p) && !is_dangerous(&p) {
                            result.sitemap_urls += 1;
                            if visited.insert(visit_key(&p)) {
                                if visited.len() <= max_pages {
                                    frontier.push((p, 1));
                                } else {
                                    result.truncated = true;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    result
        .pages
        .sort_by(|a, b| a.depth.cmp(&b.depth).then_with(|| a.url.cmp(&b.url)));
    // 시작 페이지는 항상 맨 앞
    if let Some(pos) = result.pages.iter().position(|p| p.url == start.to_url()) {
        let first = result.pages.remove(pos);
        result.pages.insert(0, first);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_relative_and_dots() {
        let base = parse_absolute("https://example.com/a/b/page.html?x=1").unwrap();
        assert_eq!(
            resolve(&base, "../c").unwrap().to_url(),
            "https://example.com/a/c"
        );
        assert_eq!(
            resolve(&base, "/d/e#frag").unwrap().to_url(),
            "https://example.com/d/e"
        );
        assert_eq!(
            resolve(&base, "?y=2").unwrap().to_url(),
            "https://example.com/a/b/page.html?y=2"
        );
        assert!(resolve(&base, "mailto:a@b.c").is_none());
        assert!(resolve(&base, "#top").is_none());
    }

    #[test]
    fn spa_routes_and_hash() {
        let js = r##"const menu=[{path:"/news",label:"뉴스"},{to:"ranking"}];
            fetch("/api/news"); location.href="#/focus"; const x="/assets/app.js";
            const t=`/news/${id}`; const y="/about-us";"##;
        let routes = extract_script_routes(js);
        assert!(routes.contains(&"/news".to_string()), "{routes:?}");
        assert!(routes.contains(&"/ranking".to_string()), "{routes:?}");
        assert!(routes.contains(&"/focus".to_string()), "{routes:?}");
        assert!(routes.contains(&"/about-us".to_string()), "{routes:?}");
        assert!(!routes.iter().any(|r| r.starts_with("/api/")), "{routes:?}");
        assert!(!routes.iter().any(|r| r.contains('$')), "{routes:?}");
        let base = parse_absolute("http://example.com/").unwrap();
        assert_eq!(
            resolve(&base, "#/news").unwrap().to_url(),
            "http://example.com/news"
        );
        // http -> https, www 유무는 같은 사이트
        assert!(same_site(
            &parse_absolute("http://example.com/").unwrap(),
            &parse_absolute("https://www.example.com/news").unwrap()
        ));
    }

    #[test]
    fn escaped_relative_and_unicode_routes() {
        // Next.js 임베드 JSON의 이스케이프된 경로
        let js = r#"{"href":"\/news","as":"\/ranking","x":"/focus"}"#;
        let routes = extract_script_routes(js);
        assert!(routes.contains(&"/news".to_string()), "{routes:?}");
        assert!(routes.contains(&"/ranking".to_string()), "{routes:?}");
        // 상대 이동
        let js2 = "location.href='news.html'; router.push('about'); window.open('/@bufflo')";
        let routes2 = extract_script_routes(js2);
        assert!(routes2.contains(&"news.html".to_string()), "{routes2:?}");
        assert!(routes2.contains(&"about".to_string()), "{routes2:?}");
        assert!(routes2.contains(&"/@bufflo".to_string()), "{routes2:?}");
        // 한글 경로와 시각 콜론 경로는 살리고, :id 파라미터는 뺍니다
        assert!(route_candidate("/뉴스").is_some());
        assert!(route_candidate("/time/12:30").is_some());
        assert!(route_candidate("/user/:id").is_none());
    }

    #[test]
    fn base_iframe_meta_and_visit_key() {
        let html = r#"<base href="/app/"><iframe src="frame.html"></iframe>
            <meta http-equiv="refresh" content="0; url=/next">"#;
        assert_eq!(extract_base_href(html).as_deref(), Some("/app/"));
        let links = extract_links(html);
        assert!(links.iter().any(|l| l == "frame.html"), "{links:?}");
        assert!(links.iter().any(|l| l == "/next"), "{links:?}");
        // 포트/www/추적 파라미터/끝 슬래시 차이는 같은 페이지
        let a = parse_absolute("http://192.168.0.84:9000/about/?utm_source=x&b=1").unwrap();
        let b = parse_absolute("http://192.168.0.84/about?b=1").unwrap();
        assert!(same_site(&a, &b));
        assert_eq!(visit_key(&a), visit_key(&b));
        assert!(same_domain_family(
            &parse_absolute("https://example.com/").unwrap(),
            &parse_absolute("https://m.example.com/").unwrap()
        ));
    }

    #[test]
    fn links_and_assets() {
        let html = r#"<a href="/a">a</a><a href='b.html'>b</a><a href=/c>c</a>
                      <link href="/style.css"><a href="https://other.com/x">x</a>"#;
        assert_eq!(extract_links(html).len(), 5);
        assert!(is_asset(
            &parse_absolute("https://e.com/style.css").unwrap()
        ));
        assert!(!is_asset(&parse_absolute("https://e.com/about").unwrap()));
    }
}
