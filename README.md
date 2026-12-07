# keep

A quiet, private, self-hosted home for notes. keep is an open-source alternative to Google Keep: a full-stack Rust web app with a rich-text editor, note colors, labels, pinning, search, archive and trash. It is designed to feel like a small editorial notebook rather than a feed.

- **Rust + Topcoat** server-rendered pages, progressively enhanced with a small amount of JavaScript.
- **Tiptap** rich-text editing (headings, lists, quotes, code, links, images).
- **Postgres** for users, sessions, notes, labels and attachment metadata.
- **Email + password** auth with Argon2id, hashed single-use sessions and password reset.
- **Resend** for password-reset email, with a log-only development fallback.
- **Cloudflare R2** for media, with a local filesystem driver for a fully self-contained install.
- **Docker Compose** for the whole stack: app + Postgres + persistent media volume.
- **AGPL-3.0-or-later**.

## Quick start

```sh
cp .env.example .env
# edit .env: set POSTGRES_PASSWORD (and PUBLIC_BASE_URL if not localhost)
docker compose up -d --build
docker compose ps
```

Open <http://localhost:3000>, create an account, and write a note.

The app waits for Postgres, runs SQLx migrations on boot, and exposes a health check at `/healthz`. The container health check uses the same endpoint through the `prefill-keep --healthcheck` flag.

Stop everything with:

```sh
docker compose down
```

Data lives in the `keep-db` and `keep-media` named volumes. `docker compose down -v` also deletes that data.

## Configuration

Everything is configured with environment variables. Docker Compose reads `.env`; the app itself reads the process environment. Use a URL-safe `POSTGRES_PASSWORD` (letters, digits, `-`, `_`, `.`, `~`) because Compose inserts it into the connection string; otherwise set a pre-encoded `DATABASE_URL` for the app.

| Variable | Required | Purpose |
| --- | --- | --- |
| `DATABASE_URL` | yes | Postgres connection string. Compose builds it from the `POSTGRES_*` values. |
| `PUBLIC_BASE_URL` | no | Public origin used in reset links. Defaults to `http://localhost:3000`. HTTPS turns on secure `__Host-` cookies and HSTS. Set it to the host port if you change `APP_PORT`. |
| `HOST` / `PORT` | no | Bind address. Compose sets `0.0.0.0:3000`. |
| `MEDIA_DIR` | no | Local media directory when R2 is not configured. Defaults to `./data/media`. |
| `RESEND_API_KEY` | no | Enables real password-reset email through Resend. Without it, reset links are logged. |
| `MAIL_FROM` | with Resend | Verified sender, for example `keep <notes@example.com>`. |
| `MAIL_REPLY_TO` | no | Optional Reply-To address. |
| `R2_ACCOUNT_ID` | R2 | Cloudflare account id; used to derive the endpoint when `R2_ENDPOINT` is absent. |
| `R2_ENDPOINT` | R2 | S3-compatible endpoint, for example `https://<account>.r2.cloudflarestorage.com`. |
| `R2_BUCKET` | R2 | Bucket name. |
| `R2_ACCESS_KEY_ID` | R2 | R2 access key id. |
| `R2_SECRET_ACCESS_KEY` | R2 | R2 secret access key. |
| `RUST_LOG` | no | Tracing filter. |

If none of the `R2_*` variables is set, media is written under `MEDIA_DIR` and served only to the owning signed-in user. If any R2 value is set, the whole R2 set is required and the app refuses to start without it.

### Cloudflare R2

Create a bucket and an R2 API token with object read/write access, then set the five `R2_*` values. The app uses the S3-compatible API directly; no public bucket or custom domain is needed because files are proxied through authenticated `/media/:id` URLs.

### Resend

Create a Resend API key, verify the sending domain, and set `RESEND_API_KEY` and `MAIL_FROM`. Reset links are single-use, expire after 30 minutes, and are sent to the address on the account only. Without these variables the log driver prints the link, which is useful locally but not appropriate for production.

## Local development

Requirements: Rust 1.99+, Node 24+, a Postgres 16 database.

```sh
cp .env.example .env
# point DATABASE_URL at your local Postgres, for example:
# DATABASE_URL=postgres://keep:keep@127.0.0.1:5432/keep
cargo run
```

The app runs SQLx migrations on boot. Build the editor bundle once (or after changing `frontend/src/editor.js`):

```sh
cd frontend
npm ci
npm run build
cd ..
```

`cargo run` serves the app on `HOST`/`PORT` (default `127.0.0.1:3000`). Assets are read from `public/` at runtime, so run from the repository root.

### Checks

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
sh scripts/e2e.sh
```

The tests cover content sanitisation, password/email validation, label validation, token helpers and URL handling. `scripts/e2e.sh` builds the image and runs the whole stack in an isolated Compose project on port 3100 with its own volumes, then checks health, assets, sign-up, labels, notes, uploads, ownership, password reset and the container health check. It requires Docker Compose v2, curl and python3, and removes its containers and volumes when it exits.

## How it is put together

```
src/main.rs        environment, tracing, pool, migrations, media store, serve
src/web.rs         router, cookie/session layers, security headers, health, assets
src/auth.rs        sign up/in/out, Argon2id, sessions, reset tokens, Resend/log mail
src/notes.rs       note pages and mutations, search, pin, archive, trash
src/labels.rs      label pages and mutations
src/media.rs       local + R2 object storage drivers
src/media_api.rs   authenticated upload and media serving
src/ui.rs          server-rendered shell, sidebar, note cards, editor dialog
src/content.rs     Tiptap JSON validation and plain-text preview
migrations/        SQLx schema
frontend/src/      Tiptap editor source (bundled with esbuild)
public/            stylesheet, favicon, generated editor bundle
```

Sessions are opaque 256-bit tokens; only their SHA-256 hashes are stored in Postgres. Cookies are `HttpOnly`, `SameSite=Lax`, and `Secure`/`__Host-` prefixed on HTTPS. Password-reset tokens are hashed, single-use and expire. Every note, label and attachment read/write is scoped to the signed-in user. Uploads are limited to 8 MB, checked by magic bytes and MIME type, and images are served with `Content-Disposition: inline` plus `X-Content-Type-Options: nosniff`.

## Limits

keep is deliberately small: one private workspace per account, no sharing or real-time collaboration, no reminders, no mobile apps. Rich text is limited to the node types the sanitiser understands (paragraphs, headings, lists, quotes, code, links, images, horizontal rules). Search is a case-insensitive substring search over titles, text and previews.

## License

AGPL-3.0-or-later. See `LICENSE`.
