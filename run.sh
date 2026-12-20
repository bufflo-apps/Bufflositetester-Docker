#!/bin/sh
# BuffloSiteTester Docker 실행: 내 uid/gid를 compose에 넘겨서
# ./data(이력/예약 SQLite) 쓰기 권한을 맞춘다.
set -e
cd "$(dirname "$0")"
if [ "$(id -u)" = "0" ]; then
  echo "sudo/root로는 실행하지 마세요. 평소 계정으로 ./run.sh 를 실행하세요." >&2
  exit 1
fi
if [ ! -f .env ]; then
  cp .env.example .env
  echo "[bufflositetester] .env를 만들었어요. BUFFLO_TOKEN을 설정하는 것을 권장합니다."
fi
mkdir -p data
# .env에서 포트/토큰 읽기 (안내 문구용)
BUFFLO_PORT=$(sed -n 's/^BUFFLO_PORT=//p' .env | tail -n 1 | tr -d ' \r')
[ -n "$BUFFLO_PORT" ] || BUFFLO_PORT=18098
BUFFLO_TOKEN=$(sed -n 's/^BUFFLO_TOKEN=//p' .env | tail -n 1 | tr -d ' \r')
if [ -z "$BUFFLO_TOKEN" ]; then
  echo "⚠️ BUFFLO_TOKEN이 비어 있어요. 집 안 네트워크 누구나 부하 테스트를 실행할 수 있습니다." >&2
  echo "   .env에 BUFFLO_TOKEN=<긴 임의 값> 을 설정하세요. 예: openssl rand -hex 16" >&2
fi
export BUFFLO_PORT
UID="$(id -u)"; GID="$(id -g)"; export UID GID
echo "[bufflositetester] uid=$UID gid=$GID 로 빌드·실행합니다 (첫 빌드는 oha 소스까지 컴파일해 오래 걸립니다)"
docker compose up -d --build
echo "[bufflositetester] 접속: http://127.0.0.1:$BUFFLO_PORT  (집 안 다른 기기: http://192.168.x.x:$BUFFLO_PORT)"
echo "[bufflositetester] 이 PC 사이트 테스트는 http://host.docker.internal:포트 로 넣으세요 (127.0.0.1은 컨테이너 자신)"
echo "[bufflositetester] 로그: docker compose logs -f"
