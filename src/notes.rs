use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{FromRow, types::Json as SqlJson};
use topcoat::{
    Result,
    context::{Cx, memoize},
    router::{
        StatusCode,
        content::Form,
        error::{RouterErrorExt, not_found},
        page, parse_query_params, path_param,
        request::uri,
        response::Response,
        route,
    },
    view::{View, view},
};
use uuid::Uuid;

use crate::{
    auth::{current_path, require_user, safe_next},
    content::{self, ContentError},
    forms,
    http::{action_error, action_success, json_response, not_found_response},
    labels::{self, LabelChip, NavLabel},
    state::{db, state},
    ui::{notes_grid, page_header},
};

path_param!(pub note_id: Uuid else not_found);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteColor {
    Paper,
    Sand,
    Sage,
    Blush,
    Sky,
    Lilac,
}

impl NoteColor {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "paper" => Some(Self::Paper),
            "sand" => Some(Self::Sand),
            "sage" => Some(Self::Sage),
            "blush" => Some(Self::Blush),
            "sky" => Some(Self::Sky),
            "lilac" => Some(Self::Lilac),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Paper => "paper",
            Self::Sand => "sand",
            Self::Sage => "sage",
            Self::Blush => "blush",
            Self::Sky => "sky",
            Self::Lilac => "lilac",
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct NoteCard {
    pub id: Uuid,
    pub title: String,
    pub content_text: String,
    pub cover_image_url: Option<String>,
    pub color: String,
    pub pinned: bool,
    pub updated_at: DateTime<Utc>,
    pub labels: SqlJson<Vec<LabelChip>>,
}

#[derive(Debug, Clone, FromRow)]
struct NoteDetailRow {
    id: Uuid,
    title: String,
    content_json: SqlJson<Value>,
    color: String,
    pinned: bool,
    updated_at: DateTime<Utc>,
    labels: SqlJson<Vec<LabelChip>>,
}

#[derive(Debug, Clone, Default, FromRow)]
pub struct NoteCounts {
    pub active: i64,
    pub archived: i64,
    pub trashed: i64,
}

#[derive(Debug, Clone)]
pub struct SidebarData {
    pub labels: Vec<NavLabel>,
    pub counts: NoteCounts,
}

#[memoize(as_ref)]
pub async fn sidebar_data(cx: &Cx) -> Result<SidebarData> {
    let user = require_user(cx).await?;
    let labels = labels::sidebar_labels(cx, user.id).await?;
    let counts = sqlx::query_as::<_, NoteCounts>(
        "SELECT
           COUNT(*) FILTER (WHERE archived_at IS NULL AND trashed_at IS NULL) AS active,
           COUNT(*) FILTER (WHERE archived_at IS NOT NULL AND trashed_at IS NULL) AS archived,
           COUNT(*) FILTER (WHERE trashed_at IS NOT NULL) AS trashed
         FROM notes WHERE user_id = $1",
    )
    .bind(user.id)
    .fetch_one(db(cx))
    .await?;
    Ok(SidebarData { labels, counts })
}

#[derive(Debug, Default, Deserialize)]
pub struct SearchQuery {
    q: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageKind {
    Notes,
    Archive,
    Trash,
    Label,
}

fn search_term(cx: &Cx) -> String {
    let query = parse_query_params::<SearchQuery>(cx).unwrap_or_default();
    query
        .q
        .unwrap_or_default()
        .trim()
        .chars()
        .take(200)
        .collect()
}

fn search_pattern(term: &str) -> Option<String> {
    if term.is_empty() {
        return None;
    }
    let escaped = term
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    Some(format!("%{escaped}%"))
}

const NOTE_COLUMNS: &str = r#"
    n.id,
    n.title,
    n.content_text,
    n.cover_image_url,
    n.color,
    n.pinned,
    n.updated_at,
    COALESCE(
      jsonb_agg(
        jsonb_build_object('id', l.id, 'name', l.name)
        ORDER BY lower(l.name), l.name
      ) FILTER (WHERE l.id IS NOT NULL),
      '[]'::jsonb
    ) AS labels
"#;

pub async fn list_active_notes(
    cx: &Cx,
    user_id: Uuid,
    term: &str,
    label_id: Option<Uuid>,
) -> Result<Vec<NoteCard>, sqlx::Error> {
    let pattern = search_pattern(term);
    let sql = format!(
        "SELECT {NOTE_COLUMNS}
         FROM notes n
         LEFT JOIN note_labels nl ON nl.note_id = n.id
         LEFT JOIN labels l ON l.id = nl.label_id
         WHERE n.user_id = $1
           AND n.archived_at IS NULL
           AND n.trashed_at IS NULL
           AND ($2::text IS NULL OR n.title ILIKE $2 ESCAPE '\\' OR n.content_text ILIKE $2 ESCAPE '\\')
           AND ($3::uuid IS NULL OR EXISTS (
             SELECT 1 FROM note_labels filter_nl
             WHERE filter_nl.note_id = n.id AND filter_nl.label_id = $3
           ))
         GROUP BY n.id
         ORDER BY n.pinned DESC, n.updated_at DESC
         LIMIT 300"
    );
    sqlx::query_as::<_, NoteCard>(&sql)
        .bind(user_id)
        .bind(pattern)
        .bind(label_id)
        .fetch_all(db(cx))
        .await
}

pub async fn list_archived_notes(
    cx: &Cx,
    user_id: Uuid,
    term: &str,
) -> Result<Vec<NoteCard>, sqlx::Error> {
    let pattern = search_pattern(term);
    let sql = format!(
        "SELECT {NOTE_COLUMNS}
         FROM notes n
         LEFT JOIN note_labels nl ON nl.note_id = n.id
         LEFT JOIN labels l ON l.id = nl.label_id
         WHERE n.user_id = $1
           AND n.archived_at IS NOT NULL
           AND n.trashed_at IS NULL
           AND ($2::text IS NULL OR n.title ILIKE $2 ESCAPE '\\' OR n.content_text ILIKE $2 ESCAPE '\\')
         GROUP BY n.id
         ORDER BY n.updated_at DESC
         LIMIT 300"
    );
    sqlx::query_as::<_, NoteCard>(&sql)
        .bind(user_id)
        .bind(pattern)
        .fetch_all(db(cx))
        .await
}

pub async fn list_trashed_notes(
    cx: &Cx,
    user_id: Uuid,
    term: &str,
) -> Result<Vec<NoteCard>, sqlx::Error> {
    let pattern = search_pattern(term);
    let sql = format!(
        "SELECT {NOTE_COLUMNS}
         FROM notes n
         LEFT JOIN note_labels nl ON nl.note_id = n.id
         LEFT JOIN labels l ON l.id = nl.label_id
         WHERE n.user_id = $1
           AND n.trashed_at IS NOT NULL
           AND ($2::text IS NULL OR n.title ILIKE $2 ESCAPE '\\' OR n.content_text ILIKE $2 ESCAPE '\\')
         GROUP BY n.id
         ORDER BY n.updated_at DESC
         LIMIT 300"
    );
    sqlx::query_as::<_, NoteCard>(&sql)
        .bind(user_id)
        .bind(pattern)
        .fetch_all(db(cx))
        .await
}

async fn load_note_detail(
    cx: &Cx,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<NoteDetailRow>, sqlx::Error> {
    let sql = r#"
        SELECT
          n.id, n.title, n.content_json, n.color, n.pinned, n.updated_at,
          COALESCE(
            jsonb_agg(
              jsonb_build_object('id', l.id, 'name', l.name)
              ORDER BY lower(l.name), l.name
            ) FILTER (WHERE l.id IS NOT NULL),
            '[]'::jsonb
          ) AS labels
        FROM notes n
        LEFT JOIN note_labels nl ON nl.note_id = n.id
        LEFT JOIN labels l ON l.id = nl.label_id
        WHERE n.id = $1 AND n.user_id = $2 AND n.trashed_at IS NULL
        GROUP BY n.id
    "#;
    sqlx::query_as::<_, NoteDetailRow>(sql)
        .bind(id)
        .bind(user_id)
        .fetch_optional(db(cx))
        .await
}

#[page("/")]
pub async fn home(cx: &Cx) -> Result<impl View> {
    let user = require_user(cx).await?;
    let term = search_term(cx);
    let notes = list_active_notes(cx, user.id, &term, None).await?;
    let next = current_path(cx);
    Ok(view! {
        <div class="page">
            page_header(
                eyebrow: "private workspace",
                heading: "notes",
                count: notes.len(),
                search_action: "/",
                q: &term,
                show_capture: true,
            )
            notes_grid(notes: &notes, kind: PageKind::Notes, next: &next, q: &term)
        </div>
    })
}

#[page("/archive")]
pub async fn archive(cx: &Cx) -> Result<impl View> {
    let user = require_user(cx).await?;
    let term = search_term(cx);
    let notes = list_archived_notes(cx, user.id, &term).await?;
    let next = current_path(cx);
    Ok(view! {
        <div class="page">
            page_header(
                eyebrow: "out of the way",
                heading: "archive",
                count: notes.len(),
                search_action: "/archive",
                q: &term,
                show_capture: false,
            )
            notes_grid(notes: &notes, kind: PageKind::Archive, next: &next, q: &term)
        </div>
    })
}

#[page("/trash")]
pub async fn trash(cx: &Cx) -> Result<impl View> {
    let user = require_user(cx).await?;
    let term = search_term(cx);
    let notes = list_trashed_notes(cx, user.id, &term).await?;
    let next = current_path(cx);
    Ok(view! {
        <div class="page">
            page_header(
                eyebrow: "you can still change your mind",
                heading: "trash",
                count: notes.len(),
                search_action: "/trash",
                q: &term,
                show_capture: false,
            )
            notes_grid(notes: &notes, kind: PageKind::Trash, next: &next, q: &term)
        </div>
    })
}

#[page("/labels/{label_id}")]
pub async fn label_page(cx: &Cx) -> Result<impl View> {
    let user = require_user(cx).await?;
    let id = *labels::label_id(cx)?;
    let label = labels::find_label(cx, user.id, id)
        .await?
        .ok_or_not_found()?;
    let term = search_term(cx);
    let notes = list_active_notes(cx, user.id, &term, Some(id)).await?;
    let next = current_path(cx);
    let search_action = format!("/labels/{id}");
    let heading = format!("#{}", label.name);
    Ok(view! {
        <div class="page">
            page_header(
                eyebrow: "label",
                heading: &heading,
                count: notes.len(),
                search_action: &search_action,
                q: &term,
                show_capture: true,
            )
            notes_grid(notes: &notes, kind: PageKind::Label, next: &next, q: &term)
        </div>
    })
}

#[route(GET "/api/notes/{note_id}")]
pub async fn note_api(cx: &Cx) -> Result<Response> {
    let user = require_user(cx).await?;
    let id = *note_id(cx)?;
    let Some(note) = load_note_detail(cx, user.id, id).await? else {
        return not_found_response(cx);
    };
    let label_ids: Vec<Uuid> = note.labels.0.iter().map(|label| label.id).collect();
    json_response(
        StatusCode::OK,
        json!({
            "id": note.id,
            "title": note.title,
            "content": note.content_json.0,
            "color": note.color,
            "pinned": note.pinned,
            "updated_at": note.updated_at,
            "labels": note.labels.0,
            "label_ids": label_ids,
        }),
    )
}

struct SubmittedNote {
    title: String,
    content: content::ValidatedContent,
    color: NoteColor,
    label_ids: Vec<Uuid>,
    next: String,
}

fn parse_submitted_note(cx: &Cx, pairs: &[(String, String)]) -> Result<SubmittedNote, String> {
    let title = content::clean_title(forms::first(pairs, "title").unwrap_or(""))
        .map_err(|error| error.to_string())?;
    let content = content::parse_and_validate(forms::first(pairs, "content_json").unwrap_or(""))
        .map_err(|error| match error {
            ContentError::TooLarge => "this note is too large".to_string(),
            other => other.to_string(),
        })?;
    if title.is_empty() && content.text.is_empty() && content.cover_image_url.is_none() {
        return Err("write something first".to_string());
    }
    let color = NoteColor::parse(forms::first(pairs, "color").unwrap_or("paper"))
        .ok_or_else(|| "choose a valid note color".to_string())?;

    let mut label_ids = Vec::new();
    let mut seen = HashSet::new();
    for raw in forms::all(pairs, "labels") {
        let id = Uuid::parse_str(raw).map_err(|_| "one of those labels is not valid".to_string())?;
        if seen.insert(id) {
            label_ids.push(id);
        }
    }
    if label_ids.len() > 100 {
        return Err("a note can have at most 100 labels".to_string());
    }
    let next = safe_next(forms::first(pairs, "next"), "/");
    Ok(SubmittedNote {
        title,
        content,
        color,
        label_ids,
        next,
    })
}

async fn validate_note_references(cx: &Cx, user_id: Uuid, note: &SubmittedNote) -> Result<(), String> {
    if !note.label_ids.is_empty() {
        let owned: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM labels WHERE user_id = $1 AND id = ANY($2)")
                .bind(user_id)
                .bind(&note.label_ids)
                .fetch_all(db(cx))
                .await
                .map_err(|error| {
                    tracing::error!(%error, "could not validate note labels");
                    "that note could not be saved".to_string()
                })?;
        if owned.len() != note.label_ids.len() {
            return Err("one of those labels no longer exists".to_string());
        }
    }

    if !note.content.attachment_ids.is_empty() {
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM attachments WHERE user_id = $1 AND id = ANY($2)")
                .bind(user_id)
                .bind(&note.content.attachment_ids)
                .fetch_one(db(cx))
                .await
                .map_err(|error| {
                    tracing::error!(%error, "could not validate note attachments");
                    "that note could not be saved".to_string()
                })?;
        if count != note.content.attachment_ids.len() as i64 {
            return Err("one of those images is no longer available".to_string());
        }
    }
    Ok(())
}

async fn insert_labels(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    note_id: Uuid,
    user_id: Uuid,
    label_ids: &[Uuid],
) -> Result<(), sqlx::Error> {
    for label_id in label_ids {
        sqlx::query(
            "INSERT INTO note_labels (note_id, label_id)
             SELECT $1, id FROM labels WHERE id = $2 AND user_id = $3
             ON CONFLICT DO NOTHING",
        )
        .bind(note_id)
        .bind(label_id)
        .bind(user_id)
        .execute(&mut **transaction)
        .await?;
    }
    Ok(())
}

#[route(POST "/notes")]
pub async fn create_note(cx: &Cx, Form(pairs): Form<Vec<(String, String)>>) -> Result<Response> {
    let user = require_user(cx).await?;
    let note = match parse_submitted_note(cx, &pairs) {
        Ok(note) => note,
        Err(message) => return action_error(cx, &message),
    };
    if let Err(message) = validate_note_references(cx, user.id, &note).await {
        return action_error(cx, &message);
    }

    let mut transaction = db(cx).begin().await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO notes (
           user_id, title, content_json, content_text, cover_image_url, color
         ) VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id",
    )
    .bind(user.id)
    .bind(&note.title)
    .bind(SqlJson(note.content.json.clone()))
    .bind(&note.content.text)
    .bind(&note.content.cover_image_url)
    .bind(note.color.as_str())
    .fetch_one(&mut *transaction)
    .await?;
    insert_labels(&mut transaction, id, user.id, &note.label_ids).await?;
    transaction.commit().await?;

    action_success(cx, &note.next)
}

#[route(POST "/notes/{note_id}")]
pub async fn update_note(cx: &Cx, Form(pairs): Form<Vec<(String, String)>>) -> Result<Response> {
    let user = require_user(cx).await?;
    let id = *note_id(cx)?;
    let note = match parse_submitted_note(cx, &pairs) {
        Ok(note) => note,
        Err(message) => return action_error(cx, &message),
    };
    if let Err(message) = validate_note_references(cx, user.id, &note).await {
        return action_error(cx, &message);
    }

    let mut transaction = db(cx).begin().await?;
    let updated: Option<Uuid> = sqlx::query_scalar(
        "UPDATE notes SET
           title = $1, content_json = $2, content_text = $3,
           cover_image_url = $4, color = $5, updated_at = now()
         WHERE id = $6 AND user_id = $7 AND trashed_at IS NULL
         RETURNING id",
    )
    .bind(&note.title)
    .bind(SqlJson(note.content.json.clone()))
    .bind(&note.content.text)
    .bind(&note.content.cover_image_url)
    .bind(note.color.as_str())
    .bind(id)
    .bind(user.id)
    .fetch_optional(&mut *transaction)
    .await?;
    if updated.is_none() {
        transaction.rollback().await?;
        return action_error(cx, "that note is no longer here");
    }
    sqlx::query("DELETE FROM note_labels WHERE note_id = $1")
        .bind(id)
        .execute(&mut *transaction)
        .await?;
    insert_labels(&mut transaction, id, user.id, &note.label_ids).await?;
    transaction.commit().await?;

    action_success(cx, &note.next)
}

async fn common_action_redirect(cx: &Cx, pairs: &[(String, String)]) -> Result<Response> {
    let next = safe_next(forms::first(pairs, "next"), "/");
    action_success(cx, &next)
}

#[route(POST "/notes/{note_id}/pin")]
pub async fn pin_note(cx: &Cx, Form(pairs): Form<Vec<(String, String)>>) -> Result<Response> {
    let user = require_user(cx).await?;
    let id = *note_id(cx)?;
    let changed: Option<Uuid> = sqlx::query_scalar(
        "UPDATE notes SET pinned = NOT pinned, updated_at = now()
         WHERE id = $1 AND user_id = $2 AND trashed_at IS NULL RETURNING id",
    )
    .bind(id)
    .bind(user.id)
    .fetch_optional(db(cx))
    .await?;
    if changed.is_none() {
        return action_error(cx, "that note is no longer here");
    }
    common_action_redirect(cx, &pairs).await
}

#[route(POST "/notes/{note_id}/archive")]
pub async fn archive_note(cx: &Cx, Form(pairs): Form<Vec<(String, String)>>) -> Result<Response> {
    let user = require_user(cx).await?;
    let id = *note_id(cx)?;
    let changed: Option<Uuid> = sqlx::query_scalar(
        "UPDATE notes SET
           archived_at = CASE WHEN archived_at IS NULL THEN now() ELSE NULL END,
           updated_at = now()
         WHERE id = $1 AND user_id = $2 AND trashed_at IS NULL RETURNING id",
    )
    .bind(id)
    .bind(user.id)
    .fetch_optional(db(cx))
    .await?;
    if changed.is_none() {
        return action_error(cx, "that note is no longer here");
    }
    common_action_redirect(cx, &pairs).await
}

#[route(POST "/notes/{note_id}/trash")]
pub async fn trash_note(cx: &Cx, Form(pairs): Form<Vec<(String, String)>>) -> Result<Response> {
    let user = require_user(cx).await?;
    let id = *note_id(cx)?;
    let changed: Option<Uuid> = sqlx::query_scalar(
        "UPDATE notes SET trashed_at = now(), pinned = false, updated_at = now()
         WHERE id = $1 AND user_id = $2 AND trashed_at IS NULL RETURNING id",
    )
    .bind(id)
    .bind(user.id)
    .fetch_optional(db(cx))
    .await?;
    if changed.is_none() {
        return action_error(cx, "that note is no longer here");
    }
    common_action_redirect(cx, &pairs).await
}

#[route(POST "/notes/{note_id}/restore")]
pub async fn restore_note(cx: &Cx, Form(pairs): Form<Vec<(String, String)>>) -> Result<Response> {
    let user = require_user(cx).await?;
    let id = *note_id(cx)?;
    let changed: Option<Uuid> = sqlx::query_scalar(
        "UPDATE notes SET trashed_at = NULL, updated_at = now()
         WHERE id = $1 AND user_id = $2 AND trashed_at IS NOT NULL RETURNING id",
    )
    .bind(id)
    .bind(user.id)
    .fetch_optional(db(cx))
    .await?;
    if changed.is_none() {
        return action_error(cx, "that note is no longer in the trash");
    }
    common_action_redirect(cx, &pairs).await
}

#[route(POST "/notes/{note_id}/delete")]
pub async fn delete_note(cx: &Cx, Form(pairs): Form<Vec<(String, String)>>) -> Result<Response> {
    let user = require_user(cx).await?;
    let id = *note_id(cx)?;
    let deleted: Option<SqlJson<Value>> = sqlx::query_scalar(
        "DELETE FROM notes
         WHERE id = $1 AND user_id = $2 AND trashed_at IS NOT NULL
         RETURNING content_json",
    )
    .bind(id)
    .bind(user.id)
    .fetch_optional(db(cx))
    .await?;
    let Some(content) = deleted else {
        return action_error(cx, "that note is no longer in the trash");
    };

    let attachment_ids = collect_attachment_ids(&content.0);
    if !attachment_ids.is_empty() {
        let orphaned: Vec<(Uuid, String)> = sqlx::query_as(
            "DELETE FROM attachments a
             WHERE a.user_id = $1 AND a.id = ANY($2)
               AND NOT EXISTS (
                 SELECT 1 FROM notes n
                 WHERE n.user_id = $1
                   AND n.content_json::text LIKE '%' || a.id::text || '%'
               )
             RETURNING a.id, a.object_key",
        )
        .bind(user.id)
        .bind(&attachment_ids)
        .fetch_all(db(cx))
        .await?;
        for (_id, key) in orphaned {
            if let Err(error) = state(cx).media.delete(&key).await {
                tracing::warn!(%error, "could not remove an orphaned media object");
            }
        }
    }

    let next = safe_next(forms::first(&pairs, "next"), "/trash");
    action_success(cx, &next)
}

fn collect_attachment_ids(value: &Value) -> Vec<Uuid> {
    fn walk(value: &Value, ids: &mut Vec<Uuid>) {
        match value {
            Value::Object(map) => {
                if let Some(src) = map.get("src").and_then(Value::as_str) {
                    if let Some(id) = content::attachment_id_from_url(src) {
                        if !ids.contains(&id) {
                            ids.push(id);
                        }
                    }
                }
                for child in map.values() {
                    walk(child, ids);
                }
            }
            Value::Array(values) => {
                for child in values {
                    walk(child, ids);
                }
            }
            _ => {}
        }
    }
    let mut ids = Vec::new();
    walk(value, &mut ids);
    ids
}

pub fn relative_time(when: DateTime<Utc>) -> String {
    let seconds = (Utc::now() - when).num_seconds().max(0);
    if seconds < 60 {
        "just now".to_string()
    } else if seconds < 3600 {
        format!("{}m ago", seconds / 60)
    } else if seconds < 86_400 {
        format!("{}h ago", seconds / 3600)
    } else if seconds < 172_800 {
        "yesterday".to_string()
    } else if seconds < 604_800 {
        format!("{}d ago", seconds / 86_400)
    } else {
        when.format("%-d %b %Y").to_string()
    }
}

pub fn current_label_from_path(cx: &Cx, sidebar: &SidebarData) -> Option<Uuid> {
    let segments: Vec<&str> = uri(cx).path().trim_matches('/').split('/').collect();
    if segments.len() != 2 || segments[0] != "labels" {
        return None;
    }
    let id = Uuid::parse_str(segments[1]).ok()?;
    sidebar.labels.iter().any(|label| label.id == id).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_colors_are_allowlisted() {
        assert_eq!(NoteColor::parse("sage"), Some(NoteColor::Sage));
        assert_eq!(NoteColor::parse("url(javascript:)"), None);
        assert_eq!(NoteColor::parse("sage").unwrap().as_str(), "sage");
    }

    #[test]
    fn search_patterns_escape_wildcards() {
        assert_eq!(search_pattern("50%_off\\"), Some("%50\\%\\_off\\\\%".into()));
        assert_eq!(search_pattern(""), None);
    }

    #[test]
    fn finds_media_ids_nested_in_content() {
        let id = Uuid::new_v4();
        let content = json!({"type":"doc","content":[
            {"type":"image","attrs":{"src":format!("/media/{id}")}},
            {"type":"paragraph","content":[{"type":"text","text":"hello"}]}
        ]});
        assert_eq!(collect_attachment_ids(&content), vec![id]);
    }

    #[test]
    fn humanizes_dates() {
        assert_eq!(relative_time(Utc::now()), "just now");
    }
}
