use std::{sync::Arc, time::Duration};

use reqwest::Client;
use sqlx::PgPool;

use crate::{
    config::{Config, MailConfig},
    media::MediaStore,
};

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub config: Arc<Config>,
    pub media: MediaStore,
    pub mail: Arc<Mailer>,
}

impl AppState {
    pub fn new(db: PgPool, config: Config, media: MediaStore) -> Self {
        let mail = Arc::new(Mailer {
            config: config.mail.clone(),
            client: Client::builder()
                .timeout(Duration::from_secs(15))
                .user_agent(concat!("prefill-keep/", env!("CARGO_PKG_VERSION")))
                .build()
                .expect("failed to build the HTTP client"),
        });
        Self {
            db,
            config: Arc::new(config),
            media,
            mail,
        }
    }
}

pub fn state(cx: &topcoat::context::Cx) -> &AppState {
    topcoat::context::context(cx)
}

pub fn db(cx: &topcoat::context::Cx) -> &PgPool {
    &state(cx).db
}

pub fn config(cx: &topcoat::context::Cx) -> &Config {
    &state(cx).config
}

pub struct Mailer {
    config: MailConfig,
    client: Client,
}

#[derive(Debug, thiserror::Error)]
pub enum MailError {
    #[error("the email provider rejected the message with status {0}")]
    Provider(reqwest::StatusCode),
    #[error("could not reach the email provider: {0}")]
    Transport(#[from] reqwest::Error),
    #[error("the sender address is invalid")]
    InvalidSender,
    #[error("the email could not be encoded")]
    Encoding,
}

impl Mailer {
    pub fn is_log_driver(&self) -> bool {
        matches!(self.config, MailConfig::Log)
    }

    pub async fn send_password_reset(&self, to: &str, link: &str) -> Result<(), MailError> {
        let subject = "reset your keep password";
        let text = format!(
            "someone asked to reset the password for your keep account.\n\n\
             open this link within 30 minutes to choose a new password:\n{link}\n\n\
             if this wasn't you, you can ignore this message. your password will not change."
        );
        let html = format!(
            "<!doctype html><html><body style=\"margin:0;background:#f4f1e9;color:#181712;font-family:ui-sans-serif,system-ui,sans-serif\">\
             <div style=\"max-width:520px;margin:0 auto;padding:40px 24px\">\
             <p style=\"font-family:ui-monospace,monospace;font-size:12px;letter-spacing:.12em;text-transform:uppercase;color:#777268\">p_ keep</p>\
             <h1 style=\"font-size:28px;line-height:1.15;margin:24px 0 12px\">reset your password.</h1>\
             <p style=\"font-size:15px;line-height:1.6;color:#4d483f\">someone asked to reset the password for your keep account. this link works once and expires in 30 minutes.</p>\
             <p style=\"margin:28px 0\"><a href=\"{link}\" style=\"display:inline-block;background:#181712;color:#f4f1e9;padding:12px 18px;border-radius:6px;text-decoration:none;font-size:14px\">choose a new password</a></p>\
             <p style=\"font-size:13px;line-height:1.6;color:#777268\">if this wasn't you, ignore this message. your password will not change.</p>\
             <p style=\"font-size:12px;line-height:1.6;color:#777268;word-break:break-all\">{link}</p>\
             </div></body></html>",
            link = escape_html(link)
        );

        match &self.config {
            MailConfig::Log => {
                tracing::info!(to = %to, link = %link, "password reset email (log driver)");
                Ok(())
            }
            MailConfig::Resend {
                api_key,
                from,
                reply_to,
            } => {
                if from.trim().is_empty() {
                    return Err(MailError::InvalidSender);
                }
                let mut payload = serde_json::json!({
                    "from": from,
                    "to": [to],
                    "subject": subject,
                    "text": text,
                    "html": html,
                });
                if let Some(reply_to) = reply_to {
                    payload["reply_to"] = serde_json::Value::String(reply_to.clone());
                }

                let response = self
                    .client
                    .post("https://api.resend.com/emails")
                    .bearer_auth(api_key)
                    .json(&payload)
                    .send()
                    .await?;
                if !response.status().is_success() {
                    return Err(MailError::Provider(response.status()));
                }
                Ok(())
            }
        }
    }
}

pub fn escape_html(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::escape_html;

    #[test]
    fn escapes_all_html_metacharacters() {
        assert_eq!(
            escape_html(r#"<a href="x">'&'</a>"#),
            "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;"
        );
    }
}
