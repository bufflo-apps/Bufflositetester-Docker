# BuffloSiteTester Docker v1 — 외부 부하 테스트 프로그램 이미지를 가져오지 않는다.
# 이 폴더의 Rust 소스(server/)와 포함된 oha 1.16.0 소스(vendor/oha-1.16.0, MIT)를
# 여기서 직접 컴파일해 이미지를 만든다. 화면은 Desktop BuffloSiteTester v0.6.0
# 파일 그대로(server/static)이고, 엔진·크롤·이력/예약 코드도 Desktop v6 이식이다.
FROM rust:1-bookworm AS build
# oha 네이티브 의존성(jemalloc 등) 빌드에 cmake + C 컴파일러가 필요하다.
RUN apt-get update \
 && apt-get install -y --no-install-recommends cmake build-essential pkg-config \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /build
COPY vendor ./vendor
COPY server/Cargo.toml server/Cargo.lock ./server/
COPY server/src ./server/src
COPY server/static ./server/static
WORKDIR /build/server
RUN cargo build --release && cp target/release/bufflositetester-docker /bufflositetester

FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl tzdata \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --home /nonexistent --shell /usr/sbin/nologin bufflo \
 && mkdir -p /data && chown bufflo:bufflo /data
COPY --from=build --chmod=755 /bufflositetester /usr/local/bin/bufflositetester
COPY licenses/oha-MIT.txt /usr/share/doc/bufflositetester/oha-MIT.txt
RUN chmod 755 /usr/local/bin/bufflositetester
ENV PORT=18098 BUFFLO_DATA_DIR=/data TZ=Asia/Seoul
VOLUME ["/data"]
EXPOSE 18098
HEALTHCHECK --interval=30s --timeout=3s --retries=3 \
  CMD curl -fsS http://127.0.0.1:${PORT:-18098}/health || exit 1
USER bufflo
CMD ["/usr/local/bin/bufflositetester"]
