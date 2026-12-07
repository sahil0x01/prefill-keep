#!/bin/sh
# End-to-end check against an isolated Docker Compose project.
# Uses its own project name, port and named volumes, so it never touches a
# running keep stack or its data. Requires Docker Compose v2 and curl.
set -eu

PROJECT=prefill-keep-e2e
PORT="${E2E_PORT:-3100}"
BASE="http://127.0.0.1:${PORT}"
DB_PASSWORD="${E2E_POSTGRES_PASSWORD:-e2e-keep-pass-42}"
EMAIL="e2e-$(date +%s)-$$@example.com"
EMAIL_B="e2e-b-$(date +%s)-$$@example.com"
USER_PASSWORD="correct horse battery staple"
NEW_PASSWORD="a different horse battery staple"

cd "$(dirname "$0")/.."
TMP="$(mktemp -d)"
BODY="$TMP/body"
HEADERS="$TMP/headers"
JAR="$TMP/cookies"
JAR2="$TMP/cookies2"
JAR_B="$TMP/cookies-b"

cleanup() {
    rc=$?
    trap - EXIT INT TERM
    docker compose -p "$PROJECT" down -v --remove-orphans >/dev/null 2>&1 || true
    rm -rf "$TMP"
    exit "$rc"
}
trap cleanup EXIT INT TERM

fail() {
    echo "e2e: $*" >&2
    if [ -s "$BODY" ]; then
        echo "--- last response body ---" >&2
        head -c 2000 "$BODY" >&2 || true
        echo >&2
    fi
    docker compose -p "$PROJECT" logs --no-color --tail=80 app >&2 || true
    exit 1
}

expect_status() {
    expected="$1"
    shift
    code=$(curl -sS -D "$HEADERS" -o "$BODY" -w '%{http_code}' "$@") || fail "curl failed for $*"
    [ "$code" = "$expected" ] || fail "expected HTTP $expected from $*, got $code"
}

expect_body() {
    grep -q -- "$1" "$BODY" || fail "response did not contain: $1"
}

psql_db() {
    docker compose -p "$PROJECT" exec -T db \
        psql -U "${POSTGRES_USER:-keep}" -d "${POSTGRES_DB:-keep}" -Atc "$1"
}

echo "== starting $PROJECT on port $PORT"
# Never let a developer's .env point the disposable stack at another database
# or at real mail/media providers.
export POSTGRES_USER=keep POSTGRES_DB=keep
export POSTGRES_PASSWORD="$DB_PASSWORD"
export APP_PORT="$PORT"
export PUBLIC_BASE_URL="$BASE"
export DATABASE_URL=
export RESEND_API_KEY= MAIL_FROM= MAIL_REPLY_TO=
export R2_ACCOUNT_ID= R2_ENDPOINT= R2_BUCKET= R2_ACCESS_KEY_ID= R2_SECRET_ACCESS_KEY=

docker compose -p "$PROJECT" down -v --remove-orphans >/dev/null 2>&1 || true
if ! docker compose -p "$PROJECT" up -d --build --wait > "$TMP/compose-up.log" 2>&1; then
    cat "$TMP/compose-up.log" >&2
    fail "stack did not become ready"
fi

echo "== health and static assets"
expect_status 200 "$BASE/healthz"
expect_body '"status":"ok"'
echo "   health: $(cat "$BODY")"
curl -sS -D "$HEADERS" -o "$BODY" "$BASE/" || fail "could not load the sign-in page"
grep -qi '^content-security-policy: .*script-src '\''self'\''' "$HEADERS" || fail "missing CSP"
grep -qi '^x-frame-options: DENY' "$HEADERS" || fail "missing frame protection"
expect_status 200 "$BASE/app.css"
expect_status 200 "$BASE/favicon.svg"
expect_status 200 "$BASE/editor.js"
[ "$(wc -c < "$BODY")" -gt 100000 ] || fail "editor bundle looks empty"
echo "   editor bundle: $(wc -c < "$BODY") bytes"

echo "== sign up"
expect_status 303 -c "$JAR" -X POST "$BASE/signup" \
    --data-urlencode "email=$EMAIL" \
    --data-urlencode "password=$USER_PASSWORD" \
    --data-urlencode "confirm_password=$USER_PASSWORD"
grep -qi '^location: /' "$HEADERS" || fail "sign up did not redirect home"
expect_status 200 -b "$JAR" "$BASE/"
expect_body "new note"
expect_body "$EMAIL"

echo "== labels and notes"
expect_status 200 -b "$JAR" -H 'Accept: application/json' -X POST "$BASE/labels" \
    --data-urlencode "name=e2e label" \
    --data-urlencode "next=/"
expect_body '"ok":true'
LABEL_ID=$(psql_db "SELECT id FROM labels WHERE name = 'e2e label'")
[ -n "$LABEL_ID" ] || fail "label was not stored"

CONTENT='{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"hello from the e2e run"}]}]}'
expect_status 200 -b "$JAR" -H 'Accept: application/json' -X POST "$BASE/notes" \
    --data-urlencode "title=e2e note" \
    --data-urlencode "content_json=$CONTENT" \
    --data-urlencode "color=sand" \
    --data-urlencode "labels=$LABEL_ID" \
    --data-urlencode "next=/"
expect_body '"ok":true'
NOTE_ID=$(psql_db "SELECT id FROM notes WHERE title = 'e2e note'")
[ -n "$NOTE_ID" ] || fail "note was not stored"
echo "   note: $NOTE_ID (label $LABEL_ID)"

expect_status 200 -b "$JAR" -H 'Accept: application/json' "$BASE/api/notes/$NOTE_ID"
expect_body '"title":"e2e note"'
expect_body 'hello from the e2e run'
expect_body "\"id\":\"$LABEL_ID\""
expect_status 307 "$BASE/api/notes/$NOTE_ID"

expect_status 200 -b "$JAR" -H 'Accept: application/json' -X POST "$BASE/notes/$NOTE_ID/pin" \
    --data-urlencode "next=/"
expect_status 200 -b "$JAR" -H 'Accept: application/json' "$BASE/api/notes/$NOTE_ID"
expect_body '"pinned":true'

echo "== search, labels and note lifecycle"
expect_status 200 -b "$JAR" "$BASE/labels/$LABEL_ID"
expect_body "e2e note"
expect_status 200 -b "$JAR" "$BASE/?q=hello"
expect_body "e2e note"

expect_status 200 -b "$JAR" -H 'Accept: application/json' -X POST "$BASE/notes/$NOTE_ID/archive" \
    --data-urlencode "next=/"
expect_status 200 -b "$JAR" "$BASE/archive"
expect_body "e2e note"
expect_status 200 -b "$JAR" "$BASE/"
if grep -q 'e2e note' "$BODY"; then fail "archived note is still on the home page"; fi
expect_status 200 -b "$JAR" -H 'Accept: application/json' -X POST "$BASE/notes/$NOTE_ID/archive" \
    --data-urlencode "next=/"
expect_status 200 -b "$JAR" "$BASE/"
expect_body "e2e note"

expect_status 200 -b "$JAR" -H 'Accept: application/json' -X POST "$BASE/notes/$NOTE_ID/trash" \
    --data-urlencode "next=/"
expect_status 200 -b "$JAR" "$BASE/trash"
expect_body "e2e note"
expect_status 200 -b "$JAR" "$BASE/"
if grep -q 'e2e note' "$BODY"; then fail "trashed note is still on the home page"; fi
expect_status 200 -b "$JAR" -H 'Accept: application/json' -X POST "$BASE/notes/$NOTE_ID/restore" \
    --data-urlencode "next=/trash"
expect_status 200 -b "$JAR" "$BASE/"
expect_body "e2e note"

expect_status 200 -b "$JAR" -H 'Accept: application/json' -X POST "$BASE/notes" \
    --data-urlencode "title=disposable note" \
    --data-urlencode "content_json=$CONTENT" \
    --data-urlencode "next=/"
DISPOSABLE_ID=$(psql_db "SELECT id FROM notes WHERE title = 'disposable note'")
[ -n "$DISPOSABLE_ID" ] || fail "disposable note was not stored"
expect_status 200 -b "$JAR" -H 'Accept: application/json' -X POST "$BASE/notes/$DISPOSABLE_ID/trash" \
    --data-urlencode "next=/"
expect_status 200 -b "$JAR" -H 'Accept: application/json' -X POST "$BASE/notes/$DISPOSABLE_ID/delete" \
    --data-urlencode "next=/trash"
expect_status 404 -b "$JAR" -H 'Accept: application/json' "$BASE/api/notes/$DISPOSABLE_ID"

echo "== media upload and access control"
printf '%s' 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==' \
    | base64 -d > "$TMP/pixel.png"
expect_status 201 -b "$JAR" -H 'Accept: application/json' \
    -F "file=@$TMP/pixel.png;type=image/png" "$BASE/api/attachments"
expect_body '"content_type":"image/png"'
ATTACHMENT_ID=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["id"])' "$BODY") \
    || fail "could not parse the upload response"
expect_status 200 -b "$JAR" "$BASE/media/$ATTACHMENT_ID"
grep -qi '^content-type: image/png' "$HEADERS" || fail "media has the wrong content type"
echo "   attachment: $ATTACHMENT_ID (image/png, owner only)"
expect_status 401 "$BASE/media/$ATTACHMENT_ID"

echo "== another account cannot see the first account's data"
expect_status 303 -c "$JAR_B" -X POST "$BASE/signup" \
    --data-urlencode "email=$EMAIL_B" \
    --data-urlencode "password=$USER_PASSWORD" \
    --data-urlencode "confirm_password=$USER_PASSWORD"
expect_status 404 -b "$JAR_B" -H 'Accept: application/json' "$BASE/api/notes/$NOTE_ID"
expect_status 404 -b "$JAR_B" -H 'Accept: application/json' "$BASE/media/$ATTACHMENT_ID"
expect_status 200 -b "$JAR_B" "$BASE/"
if grep -q 'e2e note' "$BODY"; then fail "another account can see the note"; fi

echo "== password reset"
expect_status 303 -X POST "$BASE/forgot-password" --data-urlencode "email=$EMAIL"
grep -qi '^location: /forgot-password?sent=1' "$HEADERS" || fail "forgot password did not redirect"

TOKEN=
i=0
while [ "$i" -lt 20 ]; do
    TOKEN=$(docker compose -p "$PROJECT" logs --no-color app 2>&1 \
        | grep -o "reset-password?token=[A-Za-z0-9_-]*" \
        | tail -n 1 | cut -d= -f2) || true
    [ -n "$TOKEN" ] && break
    i=$((i + 1))
    sleep 0.5
done
[ -n "$TOKEN" ] || fail "reset link did not appear in the mail log"

expect_status 303 -X POST "$BASE/reset-password" \
    --data-urlencode "token=$TOKEN" \
    --data-urlencode "password=$NEW_PASSWORD" \
    --data-urlencode "confirm_password=$NEW_PASSWORD"
grep -qi '^location: /login?reset=1' "$HEADERS" || fail "reset did not redirect to sign in"

expect_status 307 -b "$JAR" "$BASE/"
grep -qi '^location: /login' "$HEADERS" || fail "old session survived the password reset"
# A wrong password must not 500 on the rate-limit path.
expect_status 200 -X POST "$BASE/login" \
    --data-urlencode "email=$EMAIL" \
    --data-urlencode "password=definitely the wrong password"
expect_body "the email or password is not correct"
# The reset token is single-use.
expect_status 200 -X POST "$BASE/reset-password" \
    --data-urlencode "token=$TOKEN" \
    --data-urlencode "password=$NEW_PASSWORD" \
    --data-urlencode "confirm_password=$NEW_PASSWORD"
expect_body "this reset link is invalid"
expect_status 303 -c "$JAR2" -X POST "$BASE/login" \
    --data-urlencode "email=$EMAIL" \
    --data-urlencode "password=$NEW_PASSWORD"
grep -qi '^location: /' "$HEADERS" || fail "login with the new password failed"
expect_status 200 -b "$JAR2" "$BASE/"
expect_body "e2e note"

echo "== container health"
APP_ID=$(docker compose -p "$PROJECT" ps -q app)
HEALTH=$(docker inspect --format '{{.State.Health.Status}}' "$APP_ID")
[ "$HEALTH" = "healthy" ] || fail "app container is $HEALTH, not healthy"
echo "   app container: $HEALTH"

echo "e2e: all checks passed"
