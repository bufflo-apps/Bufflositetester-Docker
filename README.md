# BuffloSiteTester Docker v9 (9.0.0)

## v9: Desktop v15 screen — top empty space shows test running / finished (do not run v8 or older)

Bufflo: while a test runs, show "테스트 실행중" in the empty space at
the top, and when it ends show "종료".

Desktop v15 screen copied verbatim (only footer
`bufflositetester-docker-v9 · v9.0.0 (Desktop v0.15.0)`, favicon, and
the fetch `invoke` shim differ): the empty space in the top menu bar
shows **● 테스트 실행중 · Ns** (pulsing) while a test runs, then
**■ 테스트 종료 · HH:MM:SS**; failures/stops read 종료 (실패)/(중단),
and Stop shows 중단 중 until it actually stops. The server tracks the
run state (`test_status`, polled every second), so scheduled runs and
runs started from another browser show too, and reloading after a run
still shows the last 종료. Port stays **18098**; keep `./data` and
`.env` when updating (copy them over, then `./run.sh`). Also fixed
stale version strings in the server (`VERSION` 6.0.0 → 9.0.0,
desktop 0.8.0/0.12.0 → 0.15.0). No other feature changes.

# BuffloSiteTester Docker v8 (8.0.0)

## v8: Desktop v14 screen — history tab split, sticky top icon buttons (do not run v7 or older)

Desktop v14 screen copied verbatim (only footer
`bufflositetester-docker-v8 · v8.0.0 (Desktop v0.14.0)`, favicon, and
the fetch `invoke` shim differ): right side is five tabs —
⚙ Settings / 📊 Result / 🕘 History / 📈 Statistics / ⏰ Schedule —
and the top menu + icon toolbar + search row stay fixed while
scrolling (tab bar sticks under them). Keep `./data` and `.env`.

## v7: Desktop v13 screen — saved-site cards, four tabs, history by domain (do not run v6 or older)

Desktop v13 screen files copied verbatim (only footer
`bufflositetester-docker-v7 · v7.0.0 (Desktop v0.13.0)`, favicon, and
the fetch `invoke` shim differ): saved sites are fixed cards (icon,
name, domain, one-line URL, chips, full-width Load), the right side is
four tabs — ⚙ Settings / 📊 Result / 📈 Statistics / ⏰ Schedule —
history is grouped by domain with domain filter chips, and the engine
vendor text is hidden from the screen (engine choice reads
"Fast (default)" / "Built-in"; stored values unchanged). Finishing a
run switches to the Result tab. Port stays **18098**; keep `./data`
and `.env` when updating (copy them over, then `./run.sh`). No feature
changes from v6 (crawl, saved sites/pages, export, schedules,
statistics, DB unchanged).

# BuffloSiteTester Docker v6 (6.0.0)

## v6: Desktop v12 screen — menu bar, search below, two columns (do not run v5 or older)

Desktop v12 screen files copied verbatim (only footer
`bufflositetester-docker-v6 · v6.0.0 (Desktop v0.12.0)`, favicon, and
the fetch `invoke` shim differ): File/Edit/Tools/Help menu bar on top,
search input in a full-width row below the toolbar, two columns —
saved sites on the left (320px), ⚙ Settings / 📊 Result tabs on the
right (settings + schedules / result charts + history + statistics).
Finishing a run switches to the Result tab. Port stays **18098**;
keep `./data` and `.env` when updating (copy them over, then
`./run.sh`). No feature changes from v5 (oha 1.16.0 source build,
crawl, saved sites/pages, export, schedules, statistics, DB unchanged).

# BuffloSiteTester Docker v5 (5.0.0)

## v5: Desktop v11 screen, common spec v2 (do not run v4 or older)

Desktop v11 screen files copied verbatim (only footer
`bufflositetester-docker-v5 · v5.0.0 (Desktop v0.11.0)`, favicon, and
the fetch `invoke` shim differ): icon/font sizes back to BuffloZip v25
(body 13px, toolbar icons 20px with 13px labels, no 64×58px buttons),
hover tooltips kept, and no program name before the toolbar — the top
bar is search + oha info + language + theme. Port stays **18098**;
keep `./data` and `.env` when updating (copy them over, then
`./run.sh`). No feature changes from v4 (oha 1.16.0 source build,
crawl, saved sites/pages, export, schedules, statistics, DB unchanged).

# BuffloSiteTester Docker v4 (4.0.0)

## v4: unified screen, same as Desktop v10 (do not run v3 or older)

Desktop v10 screen files copied verbatim (only footer
`bufflositetester-docker-v4 · v4.0.0 (Desktop v0.10.0)`, favicon, and the
fetch `invoke` shim differ): top bar with center search, big-icon toolbar
(Run highlighted, Stop / Find pages / Save site / Save pages / Schedule /
JSON / CSV / Selected / Refresh), left saved-sites sidebar, center
subpage/history/schedule lists, right result + statistics panel, bottom
status bar. Port stays **18098**; keep `./data` and `.env` when updating.
No feature changes from v3 (oha 1.16.0 source build, crawl, saved
sites/pages, export, schedules, statistics, DB unchanged).

# BuffloSiteTester Docker v3 (3.0.0)

## v2: saved sites/subpages, result export, schedules, statistics — same as Desktop v8 (do not run v1)

Same features as Desktop v8, stored in `./data/tests.db` (keep `./data`
and `.env` when updating; new tables are added automatically):

- Saved site URLs + settings (auto-saved on crawl/run/schedule; cookie/auth
  headers are never saved), load to refill the form.
- Saved subpage lists + checked state per site, restored on load.
- Results in history plus JSON/CSV export (download + `./data/exports/`).
- Schedules with pause/resume, run-now, and last-run display.
- History statistics: totals, estimated requests, avg/best req/s, by-URL,
  by-day, and recent-response charts.

```bash
unzip bufflositetester-docker-261220-v2.zip
cd bufflositetester-docker
cp .env.example .env   # set BUFFLO_TOKEN; keep existing .env/data on update
./run.sh               # http://127.0.0.1:18098
```

# BuffloSiteTester Docker v1 (1.0.0)

## v1: Desktop v6 as a Docker web app + subpage crawl fixes

BuffloSiteTester Docker is the Desktop BuffloSiteTester **v6 (0.6.0)** as a
web app in Docker. The screen files (`server/static/`) are the Desktop v6
files (only the footer version, favicon, and the Tauri `invoke` connection
changed to `fetch`), and the engines are the same: the complete **oha
1.16.0 source** (MIT, `vendor/oha-1.16.0/`, see `licenses/oha-MIT.txt`) is
vendored and compiled together as a library, plus the built-in engine.
Crawl-all-subpages, presets, history/schedules in SQLite, 8 themes (cafe
caramel default), English/한국어, and the bottom-corner version
(`bufflositetester-docker-v1 · v1.0.0 (Desktop v0.6.0)`) all work the same.

It does **not** rename a third-party image: the `Dockerfile` compiles the
Rust source in this folder (`server/` + vendored oha) directly.

### Subpage crawl: why some sites worked and some did not (fixed)

- **Bot blocking**: the crawler's User-Agent was just the program name, so
  many sites returned 403. It now sends browser-like UA/Accept headers,
  keeps cookies (including cookies set during redirects, which it follows
  itself), and retries once on connection errors / 429 / 503. The result
  diagnostics now also show how many pages were blocked/auth (401/403/429).
- **Self-signed certificates**: the test's "allow invalid cert" option was
  not passed to the crawl, so crawl failed on those sites. Now it is.
- **JS bundle on a CDN**: script files on another host were skipped
  entirely, so SPA menus were missed. Cross-host JS is now read (deduped,
  max 40 files) and its routes are resolved against the original site.
- **`<base href>`, iframe/frame `src`, meta refresh, `onclick` navigation**
  were not followed. Now they are.
- **Escaped routes** (`\/news`, `\u002fnews` in Next.js/embedded JSON) were
  missed. They are unescaped before extraction, and inline script blocks
  are scanned separately instead of the whole HTML body.
- **Relative navigation** (`location.href='news.html'`, `router.push('about')`)
  and paths with Korean/`@`/parentheses were dropped. Now kept
  (`:id` template segments are still excluded).
- **Big sitemap ate the page budget**: sitemap URLs filled `max pages`
  before menu links were queued. Start-page links are queued first now.
- **Same page counted many times** (www/port/tracking parameters/trailing
  slash) and **subdomain redirects** (`example.com` -> `m.example.com`)
  dropping every link: both normalized/adopted now.
- Links on 403/404 pages are read too, and body caps were raised
  (HTML 4 MB, JS 6 MB). Sitemap index entries ending in `.xml.gz` and
  CDATA `<loc>` values are handled.

Still not findable: pages that only exist after login (pass a Cookie header
in Headers if you have one), and routes built only by executing JS with no
string trace. In that case send the diagnostics line under the result
(start status, HTML links, JS files/routes, blocked count).

## Run

```bash
unzip bufflositetester-docker-261220-v1.zip
cd bufflositetester-docker
cp .env.example .env   # set BUFFLO_TOKEN (recommended, see below)
./run.sh
# this computer: http://127.0.0.1:18098
# phone / other PC: http://192.168.x.x:18098 (your PC's IP)
```

Port **18098** by default (`BUFFLO_PORT` in `.env`), separate from
BuffloMusic Docker (18087) and BuffloSonic Docker (18086). The first build
compiles the vendored oha source too, so it takes longer; later builds
reuse the Docker layer cache.

History and schedules live in `./data/tests.db` (same `test_runs` /
`test_schedules` tables as Desktop). Do not delete `./data` or `.env` when
updating.

## ⚠️ Set BUFFLO_TOKEN

Load testing is powerful. If `BUFFLO_TOKEN` in `.env` is empty, anyone on
your home network can open the page and run tests. Set a long random value
(e.g. `openssl rand -hex 16`); the web page asks for it once and stores it
in the browser.

## Testing sites on this PC / home network

Inside the container, `127.0.0.1` is the container itself. To test a site
running on the host PC, use `http://host.docker.internal:<port>/...`.
Home-network addresses (`http://192.168.x.x:...`) and public sites work
as-is. Only test sites you own or have permission to test.

---

# BuffloSiteTester Docker v3 (3.0.0) (한국어)

## v2: 사이트·하위 페이지 저장, 결과 내보내기, 예약, 기록 통계 — Desktop v8과 동일 (v1은 실행하지 마세요)

Desktop v8과 같은 기능이 `./data/tests.db`에 저장됩니다(업데이트 때
`./data`와 `.env`를 지우지 마세요. 새 테이블은 자동 추가됩니다).

- 사이트 URL·설정 저장(크롤/실행/예약 때 자동, 쿠키·인증 헤더는 저장 안 함),
  불러오면 입력칸 복원.
- 사이트별 하위 페이지 목록·체크 상태 저장과 복원.
- 결과 이력 + JSON/CSV 내보내기(다운로드 + `./data/exports/` 파일).
- 예약 일시정지·다시 켜기·지금 실행·마지막 실행 표시.
- 기록 통계: 전체, 추정 총 요청, 평균/최고 req/s, 사이트별·날짜별·최근 추이.

# BuffloSiteTester Docker v1 (1.0.0) (한국어)

## v1: Desktop v6를 Docker 웹앱으로 + 하위 페이지 크롤 수정

BuffloSiteTester Docker는 Desktop BuffloSiteTester **v6 (0.6.0)**를 Docker
웹앱으로 만든 것입니다. 화면 파일(`server/static/`)은 Desktop v6 그대로이고
(하단 버전, favicon, Tauri `invoke` 연결을 `fetch`로 바꾼 것만 다릅니다),
엔진도 같습니다. **oha 1.16.0 소스 전체**(MIT, `vendor/oha-1.16.0/`,
`licenses/oha-MIT.txt` 참고)를 포함해 같이 컴파일하고, 내장 엔진도
있습니다. 하위 페이지 전부 검색해서 테스트, 프리셋, 이력/예약 SQLite,
테마 8종(카페 카라멜 기본), 영어/한국어, 하단 버전
(`bufflositetester-docker-v1 · v1.0.0 (Desktop v0.6.0)`)이 똑같이 됩니다.

남의 이미지를 이름만 바꾼 것이 아닙니다. `Dockerfile`이 이 폴더의 Rust
소스(`server/` + 포함된 oha)를 직접 컴파일합니다.

### 하위 페이지: 어떤 건 되고 어떤 건 안 되던 이유 (수정)

- **봇 차단**: 크롤러 User-Agent가 프로그램 이름뿐이라 403을 주는 사이트가
  많았습니다. 브라우저와 같은 UA/Accept 헤더를 보내고, 쿠키를 유지하며
  (리다이렉트 중 심어지는 쿠키까지 직접 따라가며 수집), 연결 오류/429/503은
  한 번 재시도합니다. 진단에 차단/인증(401/403/429) 페이지 수도 나옵니다.
- **자체서명 인증서**: 테스트의 "인증서 허용"이 크롤에 안 넘어가서 그런
  사이트는 크롤이 실패했습니다. 이제 넘어갑니다.
- **JS 번들이 CDN에 있는 경우**: 다른 호스트 JS 파일을 통째로 건너뛰어 SPA
  메뉴를 놓쳤습니다. 이제 다른 호스트 JS도 읽고(중복 제거, 최대 40개)
  경로는 원래 사이트 기준으로 해석합니다.
- **`<base href>`, iframe/frame `src`, meta refresh, `onclick` 이동**을
  안 봤습니다. 이제 봅니다.
- **이스케이프된 경로**(`\/news`, `\u002fnews`, Next.js/임베드 JSON)를
  놓쳤습니다. 풀어서 추출하고, 인라인 스크립트 블록만 따로 스캔합니다.
- **상대 이동**(`location.href='news.html'`, `router.push('about')`)과
  한글/`@`/괄호 경로를 버렸습니다. 이제 살립니다(`:id` 템플릿은 제외).
- **큰 sitemap이 페이지 수를 다 먹던 문제**: 메뉴 링크보다 sitemap이 먼저
  큐를 채웠습니다. 시작 페이지 링크를 먼저 넣습니다.
- **같은 페이지 중복 계산**(www/포트/추적 파라미터/끝 슬래시)과
  **하위 도메인 리다이렉트**(`example.com` -> `m.example.com`)에서 링크를
  전부 버리던 문제도 고쳤습니다.
- 403/404 페이지 안 링크도 보고, 본문 상한을 키웠습니다(HTML 4MB, JS
  6MB). `.xml.gz` sitemap과 CDATA `<loc>`도 처리합니다.

여전히 못 찾는 경우: 로그인해야 보이는 페이지(헤더에 Cookie를 넣으면
됩니다), JS를 실행해야만 생기고 문자열 흔적이 없는 경로입니다. 그때는
결과 아래 진단 문구(시작 상태·HTML 링크 수·JS 파일/경로 수·차단 수)를
보내 주세요.

## 실행

```bash
unzip bufflositetester-docker-261220-v1.zip
cd bufflositetester-docker
cp .env.example .env   # BUFFLO_TOKEN 설정 권장 (아래 참고)
./run.sh
# 이 컴퓨터: http://127.0.0.1:18098
# 폰·다른 PC: http://192.168.x.x:18098 (자기 PC IP로 바꾸세요)
```

기본 포트는 **18098**(`.env`의 `BUFFLO_PORT`)로 BuffloMusic Docker
(18087), BuffloSonic Docker(18086)와 겹치지 않습니다. 첫 빌드는 포함된
oha 소스까지 컴파일해서 오래 걸리고, 다음부터는 캐시를 씁니다.

이력과 예약은 `./data/tests.db`에 저장됩니다(Desktop과 같은
`test_runs` / `test_schedules` 테이블). 업데이트할 때 `./data`와 `.env`는
지우지 마세요.

## ⚠️ BUFFLO_TOKEN을 설정하세요

부하 테스트는 강력한 기능입니다. `.env`의 `BUFFLO_TOKEN`이 비어 있으면
집 안 네트워크 누구나 접속해 테스트를 실행할 수 있습니다. 긴 임의 값을
설정하세요(예: `openssl rand -hex 16`). 웹 화면에서 한 번 입력하면
브라우저에 저장됩니다.

## 이 PC·집 안 사이트 테스트

컨테이너 안에서 `127.0.0.1`은 컨테이너 자신입니다. 이 PC에서 도는
사이트는 `http://host.docker.internal:<포트>/...`로 넣으세요. 집 안 주소
(`http://192.168.x.x:...`)와 공개 사이트는 그대로 됩니다. 내 사이트이거나
허락받은 사이트만 테스트하세요.
