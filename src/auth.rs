use std::{sync::OnceLock, time::Duration};

use argon2::{
    Argon2, PasswordHash, PasswordHasher, PasswordVerifier,
    password_hash::{SaltString, rand_core::OsRng},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use rand::RngCore;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::{FromRow, PgPool};
use topcoat::{
    Result,
    context::{Cx, memoize, try_context},
    cookie::{Cookie, Cookies, SameSite, cookies, time::Duration as CookieDuration},
    router::{
        Body, Method,
        content::Form,
        error::{RouterErrorExt, rewrite, see_other},
        page, parse_query_params,
        request::uri,
        response::Response,
        route,
    },
    session::{self, SessionTokenStore, Token, TokenStore, TokenStoreFuture},
    view::{View, view},
};
use uuid::Uuid;

use crate::state::{config, db, state};

const LOGIN_WINDOW_SECONDS: i64 = 15 * 60;
const LOGIN_MAX_ATTEMPTS: i64 = 10;
const RESET_WINDOW_SECONDS: i64 = 60 * 60;
const RESET_MAX_ATTEMPTS: i64 = 3;

#[derive(Debug, Clone, FromRow)]
pub struct User {
    pub id: Uuid,
    pub email: String,
    pub password_hash: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
struct SessionUser {
    id: Uuid,
    email: String,
    password_hash: String,
    created_at: DateTime<Utc>,
}

impl From<SessionUser> for User {
    fn from(value: SessionUser) -> Self {
        Self {
            id: value.id,
            email: value.email,
            password_hash: value.password_hash,
            created_at: value.created_at,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("enter a valid email address")]
    InvalidEmail,
    #[error("your password must be at least 10 characters")]
    PasswordTooShort,
    #[error("your password must be 128 characters or fewer")]
    PasswordTooLong,
    #[error("those passwords do not match")]
    PasswordMismatch,
    #[error("the email or password is not correct")]
    InvalidCredentials,
    #[error("too many attempts. try again in a little while")]
    RateLimited,
    #[error("an account with that email already exists")]
    EmailTaken,
    #[error("authentication is temporarily unavailable")]
    Internal,
}

#[derive(Clone)]
pub struct AppTokenStore {
    secure: bool,
}

impl AppTokenStore {
    pub fn new(secure: bool) -> Self {
        Self { secure }
    }

    fn cookie_name(&self) -> &'static str {
        if self.secure {
            "__Host-prefill_keep_session"
        } else {
            "prefill_keep_session"
        }
    }
}

impl TokenStore for AppTokenStore {
    fn read<'a>(&'a self, cx: &'a Cx) -> TokenStoreFuture<'a, Option<Token>> {
        Box::pin(async move {
            let Some(cookie) = cookies(cx).get(self.cookie_name()) else {
                return Ok(None);
            };
            Ok(Token::decode(cookie.value_trimmed()).ok())
        })
    }

    fn write<'a>(
        &'a self,
        cx: &'a Cx,
        token: Token,
        max_age: Duration,
    ) -> TokenStoreFuture<'a, ()> {
        Box::pin(async move {
            let max_age = CookieDuration::try_from(max_age)?;
            cookies(cx)
                .override_same_site(SameSite::Lax)
                .override_http_only(true)
                .override_secure(self.secure)
                .override_path("/")
                .override_max_age(max_age)
                .add(Cookie::new(self.cookie_name(), token.encode()));
            Ok(())
        })
    }

    fn delete<'a>(&'a self, cx: &'a Cx) -> TokenStoreFuture<'a, ()> {
        Box::pin(async move {
            cookies(cx)
                .override_same_site(SameSite::Lax)
                .override_http_only(true)
                .override_secure(self.secure)
                .override_path("/")
                .remove(Cookie::new(self.cookie_name(), ""));
            Ok(())
        })
    }
}

pub fn session_token_store(secure: bool) -> SessionTokenStore {
    SessionTokenStore::new(AppTokenStore::new(secure))
}

#[memoize(as_ref)]
pub async fn current_user(cx: &Cx) -> Result<Option<User>> {
    let Some(token_hash) = session::token_hash(cx).await? else {
        return Ok(None);
    };
    let user = sqlx::query_as::<_, SessionUser>(
        "SELECT u.id, u.email, u.password_hash, u.created_at
         FROM sessions s
         JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = $1 AND s.expires_at > now()",
    )
    .bind(token_hash.to_vec())
    .fetch_optional(db(cx))
    .await?;
    Ok(user.map(Into::into))
}

pub async fn require_user(cx: &Cx) -> Result<User> {
    let user = current_user(cx).await?.clone().ok_or_redirect("/login")?;
    Ok(user)
}

pub async fn sign_in(cx: &Cx, user_id: Uuid) -> Result<()> {
    sqlx::query("DELETE FROM sessions WHERE expires_at <= now()")
        .execute(db(cx))
        .await?;
    let session = session::start(cx).await?;
    let expires_at = DateTime::<Utc>::from(session.expires_at);
    let result = sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, expires_at) VALUES ($1, $2, $3)",
    )
    .bind(session.token_hash.to_vec())
    .bind(user_id)
    .bind(expires_at)
    .execute(db(cx))
    .await;
    if result.is_err() {
        let _ = session::stop(cx).await;
    }
    result?;
    Ok(())
}

pub async fn sign_out(cx: &Cx) -> Result<()> {
    if let Some(token_hash) = session::stop(cx).await? {
        sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
            .bind(token_hash.to_vec())
            .execute(db(cx))
            .await?;
    }
    Ok(())
}

pub fn normalize_email(raw: &str) -> Result<String, AuthError> {
    let email = raw.trim().to_ascii_lowercase();
    if email.len() < 3 || email.len() > 254 || email.matches('@').count() != 1 {
        return Err(AuthError::InvalidEmail);
    }
    let (local, domain) = email.split_once('@').ok_or(AuthError::InvalidEmail)?;
    if local.is_empty()
        || local.len() > 64
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || !local.chars().all(|character| {
            character.is_ascii_alphanumeric()
                || matches!(character, '.' | '_' | '%' | '+' | '-')
        })
    {
        return Err(AuthError::InvalidEmail);
    }
    if domain.len() < 3
        || domain.len() > 253
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
        || domain.contains("..")
    {
        return Err(AuthError::InvalidEmail);
    }
    for label in domain.split('.') {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '-')
        {
            return Err(AuthError::InvalidEmail);
        }
    }
    Ok(email)
}

pub fn validate_password(password: &str) -> Result<(), AuthError> {
    if password.chars().count() < 10 {
        return Err(AuthError::PasswordTooShort);
    }
    if password.len() > 128 {
        return Err(AuthError::PasswordTooLong);
    }
    Ok(())
}

pub async fn hash_password(password: &str) -> Result<String, AuthError> {
    let password = password.to_string();
    tokio::task::spawn_blocking(move || hash_password_sync(&password))
        .await
        .map_err(|error| {
            tracing::error!(%error, "password hashing task failed");
            AuthError::Internal
        })?
}

fn hash_password_sync(password: &str) -> Result<String, AuthError> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|error| {
            tracing::error!(%error, "password hashing failed");
            AuthError::Internal
        })
}

async fn verify_password(password: &str, hash: &str) -> Result<bool, AuthError> {
    let password = password.to_string();
    let hash = hash.to_string();
    tokio::task::spawn_blocking(move || {
        let Ok(parsed) = PasswordHash::new(&hash) else {
            return false;
        };
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
    })
    .await
    .map_err(|error| {
        tracing::error!(%error, "password verification task failed");
        AuthError::Internal
    })
}

fn dummy_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| {
        hash_password_sync("this-password-is-not-used-for-any-account")
            .expect("the static dummy password hash must be hashable")
    })
}

fn token_key(scope: &str, email: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(email.as_bytes());
    let digest = hasher.finalize();
    format!("{scope}:{}", hex(&digest))
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

async fn is_rate_limited(cx: &Cx, key: &str, window_seconds: i64, max: i64) -> Result<bool> {
    let row: Option<(i32, DateTime<Utc>)> = sqlx::query_as(
        "SELECT attempts, window_started_at FROM auth_attempts WHERE key = $1",
    )
    .bind(key)
    .fetch_optional(db(cx))
    .await?;
    let Some((attempts, started)) = row else {
        return Ok(false);
    };
    if Utc::now() - started > chrono::Duration::seconds(window_seconds) {
        return Ok(false);
    }
    Ok(i64::from(attempts) >= max)
}

async fn record_attempt(cx: &Cx, key: &str, window_seconds: i64) -> Result<()> {
    sqlx::query(
        "INSERT INTO auth_attempts (key, attempts, window_started_at)
         VALUES ($1, 1, now())
         ON CONFLICT (key) DO UPDATE SET
           attempts = CASE
             WHEN auth_attempts.window_started_at < now() - ($2 * interval '1 second') THEN 1
             ELSE auth_attempts.attempts + 1
           END,
           window_started_at = CASE
             WHEN auth_attempts.window_started_at < now() - ($2 * interval '1 second') THEN now()
             ELSE auth_attempts.window_started_at
           END",
    )
    .bind(key)
    .bind(window_seconds)
    .execute(db(cx))
    .await?;
    Ok(())
}

async fn clear_attempts(cx: &Cx, key: &str) -> Result<()> {
    sqlx::query("DELETE FROM auth_attempts WHERE key = $1")
        .bind(key)
        .execute(db(cx))
        .await?;
    Ok(())
}

pub async fn purge_auth_records(db: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM auth_attempts WHERE window_started_at < now() - interval '7 days'")
        .execute(db)
        .await?;
    sqlx::query(
        "DELETE FROM password_reset_tokens
         WHERE expires_at < now() - interval '7 days' OR used_at < now() - interval '7 days'",
    )
    .execute(db)
    .await?;
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct SignInForm {
    email: String,
    password: String,
}

#[derive(Debug, Deserialize)]
pub struct SignUpForm {
    email: String,
    password: String,
    confirm_password: String,
}

#[derive(Debug, Deserialize)]
pub struct ForgotForm {
    email: String,
}

#[derive(Debug, Deserialize)]
pub struct ResetForm {
    token: String,
    password: String,
    confirm_password: String,
}

#[derive(Debug, Clone)]
pub struct SignInPageError {
    pub message: String,
    pub email: String,
}

#[derive(Debug, Clone)]
pub struct SignUpPageError {
    pub message: String,
    pub email: String,
}

#[derive(Debug, Clone)]
pub struct ResetPageError {
    pub message: String,
}

#[derive(Debug, Default, Deserialize)]
struct LoginQuery {
    reset: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct ForgotQuery {
    sent: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct ResetQuery {
    token: Option<String>,
}

async fn login_user(cx: &Cx, email: &str, password: &str) -> Result<User, AuthError> {
    let email = normalize_email(email).map_err(|_| AuthError::InvalidCredentials)?;
    let key = token_key("login", &email);
    if is_rate_limited(cx, &key, LOGIN_WINDOW_SECONDS, LOGIN_MAX_ATTEMPTS)
        .await
        .map_err(|error| {
            tracing::error!(%error, "could not check the sign-in rate limit");
            AuthError::Internal
        })?
    {
        return Err(AuthError::RateLimited);
    }

    let user = sqlx::query_as::<_, User>(
        "SELECT id, email, password_hash, created_at FROM users WHERE email = $1",
    )
    .bind(&email)
    .fetch_optional(db(cx))
    .await
    .map_err(|error| {
        tracing::error!(%error, "could not load the user for sign-in");
        AuthError::Internal
    })?;

    let Some(user) = user else {
        let _ = verify_password(password, dummy_hash()).await;
        record_attempt(cx, &key, LOGIN_WINDOW_SECONDS)
            .await
            .map_err(|error| {
                tracing::error!(%error, "could not record a sign-in attempt");
                AuthError::Internal
            })?;
        return Err(AuthError::InvalidCredentials);
    };

    let valid = verify_password(password, &user.password_hash)
        .await
        .map_err(|error| {
            tracing::error!(%error, "could not verify the sign-in password");
            error
        })?;
    if !valid {
        record_attempt(cx, &key, LOGIN_WINDOW_SECONDS)
            .await
            .map_err(|error| {
                tracing::error!(%error, "could not record a sign-in attempt");
                AuthError::Internal
            })?;
        return Err(AuthError::InvalidCredentials);
    }

    clear_attempts(cx, &key)
        .await
        .map_err(|error| {
            tracing::error!(%error, "could not clear sign-in attempts");
            AuthError::Internal
        })?;
    Ok(user)
}

async fn create_user(cx: &Cx, email: &str, password: &str) -> Result<User, AuthError> {
    let email = normalize_email(email)?;
    validate_password(password)?;

    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE email = $1)")
        .bind(&email)
        .fetch_one(db(cx))
        .await
        .map_err(|_| AuthError::Internal)?;
    if exists {
        return Err(AuthError::EmailTaken);
    }

    let password_hash = hash_password(password).await?;
    let user = sqlx::query_as::<_, User>(
        "INSERT INTO users (email, password_hash)
         VALUES ($1, $2)
         RETURNING id, email, password_hash, created_at",
    )
    .bind(&email)
    .bind(password_hash)
    .fetch_one(db(cx))
    .await
    .map_err(|error| {
        if error
            .as_database_error()
            .is_some_and(|error| error.code().as_deref() == Some("23505"))
        {
            AuthError::EmailTaken
        } else {
            tracing::error!(%error, "could not create user");
            AuthError::Internal
        }
    })?;
    Ok(user)
}

#[page("/login")]
pub async fn login_page(cx: &Cx) -> Result<impl View> {
    if current_user(cx).await?.is_some() {
        return Err(see_other("/").into());
    }
    let error = try_context::<SignInPageError>(cx);
    let query = parse_query_params::<LoginQuery>(cx).unwrap_or_default();
    let reset_done = query.reset.as_deref() == Some("1");
    Ok(view! {
        <section class="auth-card" aria-labelledby="auth-title">
            <p class="eyebrow">"welcome back"</p>
            <h1 id="auth-title">"sign in."</h1>
            <p class="auth-lede">"your notes are waiting in your private workspace."</p>
            if reset_done {
                <p class="notice" role="status">"password updated. sign in with your new password."</p>
            }
            if let Some(error) = error {
                <div class="form-error" role="alert">(error.message.as_str())</div>
            }
            <form class="auth-form" method="post" action="/login">
                <div class="field">
                    <label for="email">"email"</label>
                    <input
                        id="email"
                        name="email"
                        type="email"
                        autocomplete="email"
                        spellcheck="false"
                        required=""
                        maxlength="254"
                        value=(error.map(|error| error.email.as_str()).unwrap_or(""))
                        autofocus=""
                    >
                </div>
                <div class="field">
                    <div class="field-label-row">
                        <label for="password">"password"</label>
                        <a class="text-link small" href="/forgot-password">"forgot?"</a>
                    </div>
                    <input
                        id="password"
                        name="password"
                        type="password"
                        autocomplete="current-password"
                        required=""
                        maxlength="128"
                    >
                </div>
                <button class="button button-primary button-wide" type="submit">"sign in"</button>
            </form>
            <p class="auth-switch">"no account? " <a class="text-link" href="/signup">"create one."</a></p>
        </section>
    })
}

#[route(POST "/login")]
pub async fn login(cx: &Cx, Form(form): Form<SignInForm>) -> Result<Response> {
    match login_user(cx, &form.email, &form.password).await {
        Ok(user) => {
            sign_in(cx, user.id).await?;
            Err(see_other("/").into())
        }
        Err(error) => {
            let message = match error {
                AuthError::Internal => {
                    tracing::error!("sign in failed because of an internal error");
                    "something went wrong. try again."
                }
                other => other_message(&other),
            };
            Err(rewrite("/login", Body::empty())
                .method(Method::GET)
                .with(SignInPageError {
                    message: message.to_string(),
                    email: form.email,
                })
                .into())
        }
    }
}

#[page("/signup")]
pub async fn signup_page(cx: &Cx) -> Result<impl View> {
    if current_user(cx).await?.is_some() {
        return Err(see_other("/").into());
    }
    let error = try_context::<SignUpPageError>(cx);
    Ok(view! {
        <section class="auth-card" aria-labelledby="auth-title">
            <p class="eyebrow">"a quiet place for your notes"</p>
            <h1 id="auth-title">"create your space."</h1>
            <p class="auth-lede">"one private workspace. no feed, no tracking, no noise."</p>
            if let Some(error) = error {
                <div class="form-error" role="alert">(error.message.as_str())</div>
            }
            <form class="auth-form" method="post" action="/signup">
                <div class="field">
                    <label for="email">"email"</label>
                    <input
                        id="email"
                        name="email"
                        type="email"
                        autocomplete="email"
                        spellcheck="false"
                        required=""
                        maxlength="254"
                        value=(error.map(|error| error.email.as_str()).unwrap_or(""))
                        autofocus=""
                    >
                </div>
                <div class="field">
                    <label for="password">"password"</label>
                    <input
                        id="password"
                        name="password"
                        type="password"
                        autocomplete="new-password"
                        required=""
                        minlength="10"
                        maxlength="128"
                        aria-describedby="password-help"
                    >
                    <p class="field-help" id="password-help">"at least 10 characters."</p>
                </div>
                <div class="field">
                    <label for="confirm_password">"confirm password"</label>
                    <input
                        id="confirm_password"
                        name="confirm_password"
                        type="password"
                        autocomplete="new-password"
                        required=""
                        minlength="10"
                        maxlength="128"
                    >
                </div>
                <button class="button button-primary button-wide" type="submit">"create account"</button>
            </form>
            <p class="auth-switch">"already have one? " <a class="text-link" href="/login">"sign in."</a></p>
        </section>
    })
}

#[route(POST "/signup")]
pub async fn signup(cx: &Cx, Form(form): Form<SignUpForm>) -> Result<Response> {
    if form.password != form.confirm_password {
        return Err(signup_error(&form.email, AuthError::PasswordMismatch).into());
    }
    match create_user(cx, &form.email, &form.password).await {
        Ok(user) => {
            sign_in(cx, user.id).await?;
            Err(see_other("/").into())
        }
        Err(error) => {
            let message = match error {
                AuthError::Internal => {
                    tracing::error!("sign up failed because of an internal error");
                    "something went wrong. try again."
                }
                other => other_message(&other),
            };
            Err(rewrite("/signup", Body::empty())
                .method(Method::GET)
                .with(SignUpPageError {
                    message: message.to_string(),
                    email: form.email,
                })
                .into())
        }
    }
}

fn signup_error(email: &str, error: AuthError) -> topcoat::Error {
    rewrite("/signup", Body::empty())
        .method(Method::GET)
        .with(SignUpPageError {
            message: other_message(&error).to_string(),
            email: email.to_string(),
        })
        .into()
}

#[page("/forgot-password")]
pub async fn forgot_page(cx: &Cx) -> Result<impl View> {
    let query = parse_query_params::<ForgotQuery>(cx).unwrap_or_default();
    let sent = query.sent.as_deref() == Some("1");
    Ok(view! {
        <section class="auth-card" aria-labelledby="auth-title">
            <p class="eyebrow">"account recovery"</p>
            <h1 id="auth-title">"forgot your password?"</h1>
            <p class="auth-lede">"enter your email and we'll send a single-use link to choose a new one."</p>
            if sent {
                <p class="notice" role="status">"if an account exists for that address, a reset link is on its way. it expires in 30 minutes."</p>
            } else {
                <form class="auth-form" method="post" action="/forgot-password">
                    <div class="field">
                        <label for="email">"email"</label>
                        <input id="email" name="email" type="email" autocomplete="email" spellcheck="false" required="" maxlength="254" autofocus="">
                    </div>
                    <button class="button button-primary button-wide" type="submit">"send reset link"</button>
                </form>
            }
            <p class="auth-switch"><a class="text-link" href="/login">"back to sign in."</a></p>
        </section>
    })
}

#[route(POST "/forgot-password")]
pub async fn forgot(cx: &Cx, Form(form): Form<ForgotForm>) -> Result<Response> {
    if let Ok(email) = normalize_email(&form.email) {
        let key = token_key("forgot", &email);
        let limited = is_rate_limited(cx, &key, RESET_WINDOW_SECONDS, RESET_MAX_ATTEMPTS)
            .await
            .unwrap_or(true);
        if !limited {
            let _ = record_attempt(cx, &key, RESET_WINDOW_SECONDS).await;
            let user: Option<(Uuid, String)> =
                sqlx::query_as("SELECT id, email FROM users WHERE email = $1")
                    .bind(&email)
                    .fetch_optional(db(cx))
                    .await
                    .unwrap_or(None);
            if let Some((user_id, email)) = user {
                if let Err(error) = send_reset_email(cx, user_id, &email).await {
                    tracing::error!(%error, "could not send password reset email");
                }
            }
        }
    }
    Err(see_other("/forgot-password?sent=1").into())
}

async fn send_reset_email(cx: &Cx, user_id: Uuid, email: &str) -> Result<(), AuthError> {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    let token = URL_SAFE_NO_PAD.encode(bytes);
    let token_hash = sha256(token.as_bytes());
    let expires_at = Utc::now() + chrono::Duration::minutes(30);

    sqlx::query(
        "UPDATE password_reset_tokens SET used_at = now()
         WHERE user_id = $1 AND used_at IS NULL",
    )
    .bind(user_id)
    .execute(db(cx))
    .await
    .map_err(|_| AuthError::Internal)?;

    sqlx::query(
        "INSERT INTO password_reset_tokens (user_id, token_hash, expires_at)
         VALUES ($1, $2, $3)",
    )
    .bind(user_id)
    .bind(token_hash.to_vec())
    .bind(expires_at)
    .execute(db(cx))
    .await
    .map_err(|_| AuthError::Internal)?;

    let link = config(cx).public_url(&format!("/reset-password?token={token}"));
    state(cx)
        .mail
        .send_password_reset(email, &link)
        .await
        .map_err(|error| {
            tracing::error!(%error, "password reset mail failed");
            AuthError::Internal
        })
}

#[page("/reset-password")]
pub async fn reset_page(cx: &Cx) -> Result<impl View> {
    let query = parse_query_params::<ResetQuery>(cx).unwrap_or_default();
    let error = try_context::<ResetPageError>(cx);
    let token = query.token.unwrap_or_default();
    let valid = valid_reset_token(cx, &token).await.unwrap_or(false);
    Ok(view! {
        <section class="auth-card" aria-labelledby="auth-title">
            <p class="eyebrow">"account recovery"</p>
            <h1 id="auth-title">"choose a new password."</h1>
            if valid {
                <p class="auth-lede">"this link works once. after you save, every signed-in device is signed out."</p>
                if let Some(error) = error {
                    <div class="form-error" role="alert">(error.message.as_str())</div>
                }
                <form class="auth-form" method="post" action="/reset-password">
                    <input type="hidden" name="token" value=(token)>
                    <div class="field">
                        <label for="password">"new password"</label>
                        <input id="password" name="password" type="password" autocomplete="new-password" required="" minlength="10" maxlength="128" aria-describedby="password-help" autofocus="">
                        <p class="field-help" id="password-help">"at least 10 characters."</p>
                    </div>
                    <div class="field">
                        <label for="confirm_password">"confirm new password"</label>
                        <input id="confirm_password" name="confirm_password" type="password" autocomplete="new-password" required="" minlength="10" maxlength="128">
                    </div>
                    <button class="button button-primary button-wide" type="submit">"save new password"</button>
                </form>
            } else {
                <p class="auth-lede">"this reset link is invalid, already used, or has expired."</p>
                <a class="button button-primary button-wide" href="/forgot-password">"request another link"</a>
            }
            <p class="auth-switch"><a class="text-link" href="/login">"back to sign in."</a></p>
        </section>
    })
}

async fn valid_reset_token(cx: &Cx, token: &str) -> Result<bool> {
    if !valid_token_format(token) {
        return Ok(false);
    }
    let hash = sha256(token.as_bytes());
    let found: Option<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM password_reset_tokens
         WHERE token_hash = $1 AND used_at IS NULL AND expires_at > now()",
    )
    .bind(hash.to_vec())
    .fetch_optional(db(cx))
    .await?;
    Ok(found.is_some())
}

#[route(POST "/reset-password")]
pub async fn reset_password(cx: &Cx, Form(form): Form<ResetForm>) -> Result<Response> {
    if !valid_token_format(&form.token) {
        return Err(reset_error(&form.token, "this reset link is invalid or has expired").into());
    }
    if form.password != form.confirm_password {
        return Err(reset_error(&form.token, "those passwords do not match").into());
    }
    if let Err(error) = validate_password(&form.password) {
        return Err(reset_error(&form.token, other_message(&error)).into());
    }

    let hash = sha256(form.token.as_bytes());
    let row: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT id, user_id FROM password_reset_tokens
         WHERE token_hash = $1 AND used_at IS NULL AND expires_at > now()",
    )
    .bind(hash.to_vec())
    .fetch_optional(db(cx))
    .await?;
    let Some((token_id, user_id)) = row else {
        return Err(reset_error(&form.token, "this reset link is invalid or has expired").into());
    };

    let password_hash = match hash_password(&form.password).await {
        Ok(hash) => hash,
        Err(_) => {
            tracing::error!("password reset failed while hashing the new password");
            return Err(reset_error(&form.token, "something went wrong. try again.").into());
        }
    };

    let mut transaction = db(cx).begin().await?;
    let consumed: Option<Uuid> = sqlx::query_scalar(
        "UPDATE password_reset_tokens SET used_at = now()
         WHERE id = $1 AND used_at IS NULL AND expires_at > now()
         RETURNING user_id",
    )
    .bind(token_id)
    .fetch_optional(&mut *transaction)
    .await?;
    if consumed.is_none() {
        transaction.rollback().await?;
        return Err(reset_error(&form.token, "this reset link is invalid or has expired").into());
    }
    sqlx::query("UPDATE users SET password_hash = $1, updated_at = now() WHERE id = $2")
        .bind(password_hash)
        .bind(user_id)
        .execute(&mut *transaction)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    let _ = session::stop(cx).await;
    Err(see_other("/login?reset=1").into())
}

fn reset_error(token: &str, message: &str) -> topcoat::Error {
    let path = if valid_token_format(token) {
        format!("/reset-password?token={token}")
    } else {
        "/reset-password".to_string()
    };
    rewrite(path, Body::empty())
        .method(Method::GET)
        .with(ResetPageError {
            message: message.to_string(),
        })
        .into()
}

#[route(POST "/logout")]
pub async fn logout(cx: &Cx) -> Result<Response> {
    sign_out(cx).await?;
    Err(see_other("/login").into())
}

fn valid_token_format(token: &str) -> bool {
    token.len() == 43
        && token
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_' || character == '-')
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finalize().into()
}

fn other_message(error: &AuthError) -> &'static str {
    match error {
        AuthError::InvalidEmail => "enter a valid email address",
        AuthError::PasswordTooShort => "your password must be at least 10 characters",
        AuthError::PasswordTooLong => "your password must be 128 characters or fewer",
        AuthError::PasswordMismatch => "those passwords do not match",
        AuthError::InvalidCredentials => "the email or password is not correct",
        AuthError::RateLimited => "too many attempts. try again in a little while",
        AuthError::EmailTaken => "an account with that email already exists",
        AuthError::Internal => "something went wrong. try again",
    }
}

pub fn current_path(cx: &Cx) -> String {
    uri(cx)
        .path_and_query()
        .map(|value| value.as_str().to_string())
        .unwrap_or_else(|| "/".to_string())
}

pub fn safe_next(next: Option<&str>, fallback: &str) -> String {
    let Some(next) = next else {
        return fallback.to_string();
    };
    if next.len() > 2048
        || !next.starts_with('/')
        || next.starts_with("//")
        || next.contains('\\')
        || next.chars().any(char::is_control)
    {
        fallback.to_string()
    } else {
        next.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_validates_emails() {
        assert_eq!(normalize_email("  Ada@Example.COM ").unwrap(), "ada@example.com");
        assert!(normalize_email("not-an-email").is_err());
        assert!(normalize_email("@example.com").is_err());
        assert!(normalize_email("a@localhost").is_err());
        assert!(normalize_email("a b@example.com").is_err());
    }

    #[test]
    fn enforces_password_rules() {
        assert!(validate_password("short").is_err());
        assert!(validate_password("long enough").is_ok());
        assert!(validate_password(&"x".repeat(129)).is_err());
    }

    #[test]
    fn password_hashes_verify_and_are_salted() {
        let first = hash_password_sync("correct horse battery staple").unwrap();
        let second = hash_password_sync("correct horse battery staple").unwrap();
        assert_ne!(first, second);
        let parsed = PasswordHash::new(&first).unwrap();
        assert!(
            Argon2::default()
                .verify_password(b"correct horse battery staple", &parsed)
                .is_ok()
        );
        assert!(
            Argon2::default()
                .verify_password(b"wrong password", &parsed)
                .is_err()
        );
    }

    #[test]
    fn rate_limit_keys_do_not_expose_email() {
        let key = token_key("login", "ada@example.com");
        assert!(key.starts_with("login:"));
        assert!(!key.contains("ada"));
        assert_eq!(key.len(), "login:".len() + 64);
    }

    #[test]
    fn safe_next_rejects_external_urls() {
        assert_eq!(safe_next(Some("/archive?q=x"), "/"), "/archive?q=x");
        assert_eq!(safe_next(Some("https://evil.test"), "/"), "/");
        assert_eq!(safe_next(Some("//evil.test"), "/"), "/");
        assert_eq!(safe_next(None, "/"), "/");
    }

    #[test]
    fn reset_token_format_is_strict() {
        assert!(valid_token_format(&"a".repeat(43)));
        assert!(!valid_token_format(&"a".repeat(42)));
        assert!(!valid_token_format("../../etc/passwd"));
    }
}
