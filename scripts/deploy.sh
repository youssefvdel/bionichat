#!/usr/bin/env bash
# Replace the running hub on the PC without cutting off a chat that is using it.
#
#   scripts/deploy.sh            build, wait for the hub to go quiet, swap
#   scripts/deploy.sh --check    pull and build, then print what it would do
#   scripts/deploy.sh --now      skip the quiet wait (say why in a handoff note)
#
# What it refuses to do:
#   * deploy a dirty tree, or a tree that is not the one pushed to origin;
#   * swap while the activity log is younger than IDLE_SECONDS (default 45) —
#     a kill mid-call is a cut-off, and the tunnel URL never changes, so
#     waiting costs nothing;
#   * start a build it cannot verify: the exe's `--version` must match the
#     workspace version before the old process is touched.
#
# The tunnel hostname is stored per machine, so it survives the swap. The chat
# reconnects to the same URL; only an in-flight call is lost, which the quiet
# wait is there to avoid.
set -euo pipefail

HOST="${BIONICHAT_HOST:-youssef-pc}"
DIR='C:\Users\Administrator\Projects\Bionichat'
BASE="${BIONICHAT_URL:-https://lzite2fohvo7.opentunnel.xyz}"
IDLE_SECONDS="${IDLE_SECONDS:-45}"
RC_DIR='C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64'

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
version=$(awk '/^\[workspace.package\]/{f=1;next} /^\[/{f=0} f && /^version = /{gsub(/[" ]/,"",$0); sub(/^version=/,""); print; exit}' "$ROOT/Cargo.toml")

say() { printf 'deploy: %s\n' "$*"; }
die() { printf 'deploy: %s\n' "$*" >&2; exit 1; }

check_only=false
quiet_wait=true
for arg in "$@"; do
    case "$arg" in
        --check) check_only=true ;;
        --now) quiet_wait=false ;;
        *) die "unknown argument $arg" ;;
    esac
done

[[ -n "$version" ]] || die "no version in [workspace.package]"

# The PC builds what GitHub has, not what this working tree has.
[[ -z "$(git -C "$ROOT" status --porcelain --untracked-files=no)" ]] || die "tracked files are dirty; commit or stash first (untracked artifacts are ignored)"
git -C "$ROOT" push origin main
say "pushed $version"

ssh -o BatchMode=yes "$HOST" "cmd /c \"cd /d $DIR && git fetch origin main && git reset --hard origin/main\"" \
    | grep -v '^\*\*' | tail -1

say "building $version on $HOST"
if ! ssh -o BatchMode=yes "$HOST" "cmd /c \"cd /d $DIR && set PATH=$RC_DIR;%PATH% && cargo build --release -p bionichat\"" > /tmp/bionichat-deploy-build.log 2>&1; then
    tail -5 /tmp/bionichat-deploy-build.log >&2
    die "build failed; nothing was stopped"
fi

built=$(ssh -o BatchMode=yes "$HOST" "cmd /c \"$DIR\\target\\release\\bionichat.exe --version\"" | tr -d '\r')
[[ "$built" == "bionichat $version" ]] || die "built exe says '$built', expected 'bionichat $version'; nothing was stopped"
say "built $built"

if $quiet_wait; then
    say "waiting for ${IDLE_SECONDS}s of quiet"
    # .NET ticks (100 ns since 0001-01-01): no timezone parsing, no `date -d`
    # of a Windows timestamp. The Unix epoch is 62,135,596,800 s after 0001.
    log="C:\\Users\\Administrator\\AppData\\Local\\bionichat\\activity.jsonl"
    deadline=$(( $(date +%s) + 900 ))
    misses=0
    while :; do
        ticks=$(ssh -o BatchMode=yes "$HOST" "powershell -NoProfile -Command \"(Get-Item '$log').LastWriteTimeUtc.Ticks\"" 2>/dev/null | tr -dc '0-9' | tail -c 19)
        if [[ -n "$ticks" ]]; then
            misses=0
            now=$(( $(date +%s) * 10000000 + 621355968000000000 ))
            age=$(( (now - ticks) / 10000000 ))
            if (( age >= IDLE_SECONDS )); then
                say "quiet for ${age}s"
                break
            fi
        else
            misses=$((misses + 1))
            (( misses < 3 )) || die "cannot read the activity log's age on $HOST"
        fi
        (( $(date +%s) < deadline )) || die "no quiet window in 15 minutes; pass --now if the user agreed"
        sleep 5
    done
fi

if $check_only; then
    say "--check: $version is built and the hub would be swapped now"
    exit 0
fi

say "stopping the old hub at $(date +%H:%M:%S)"
ssh -o BatchMode=yes "$HOST" 'cmd /c taskkill /F /IM bionichat.exe' >/dev/null 2>&1 || true
ssh -o BatchMode=yes "$HOST" 'cmd /c schtasks /Run /TN BionichatTest' | grep -v '^\*\*'

for _ in $(seq 1 40); do
    code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 "$BASE/healthz" || true)
    if [[ "$code" == "200" ]]; then
        say "up again at $(date +%H:%M:%S): health 200"
        exit 0
    fi
    sleep 3
done

die "the hub did not answer /healthz within two minutes; check tunnel.log"
