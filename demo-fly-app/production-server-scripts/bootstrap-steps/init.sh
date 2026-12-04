#!/bin/sh

SERVICES_PATH=/run/app-services
mkdir -p "$SERVICES_PATH"
trap 'sv -w 30 force-stop "$SERVICES_PATH"/* || true; sv exit "$SERVICES_PATH"/* || true' EXIT
trap 'exit 0' INT TERM

start_service() {
  mkdir -p "$SERVICES_PATH/$1"
  printf '#!/bin/sh\nset -eu\ncd /usr/app\nexec %s\n' "$2" > "$SERVICES_PATH/$1/run"
  chmod +x "$SERVICES_PATH/$1/run"

  runsv "$SERVICES_PATH/$1" 2>&1 | sed -u "s/^/[$1] /" &
  until [ -p "$SERVICES_PATH/$1/supervise/ok" ]; do sleep 0.01; done
}
