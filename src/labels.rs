use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use topcoat::{
    Result,
    context::Cx,
    router::{
        content::Form,
        error::{RouterErrorExt, not_found},
        path_param,
        response::Response,
        route,
    },
};
use uuid::Uuid;

use crate::{
    auth::{require_user, safe_next},
    forms,
    http::{action_error, action_success},
    state::db,
};

path_param!(pub label_id: Uuid else not_found);

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct LabelChip {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, FromRow)]
pub struct NavLabel {
    pub id: Uuid,
    pub name: String,
    pub note_count: i64,
}

pub async fn sidebar_labels(cx: &Cx, user_id: Uuid) -> Result<Vec<NavLabel>, sqlx::Error> {
    sqlx::query_as::<_, NavLabel>(
        "SELECT l.id, l.name,
                COUNT(n.id) FILTER (
                    WHERE n.trashed_at IS NULL AND n.archived_at IS NULL
                ) AS note_count
         FROM labels l
         LEFT JOIN note_labels nl ON nl.label_id = l.id
         LEFT JOIN notes n ON n.id = nl.note_id AND n.user_id = l.user_id
         WHERE l.user_id = $1
         GROUP BY l.id, l.name
         ORDER BY lower(l.name), l.name",
    )
    .bind(user_id)
    .fetch_all(db(cx))
    .await
}

pub async fn find_label(cx: &Cx, user_id: Uuid, id: Uuid) -> Result<Option<NavLabel>, sqlx::Error> {
    sqlx::query_as::<_, NavLabel>(
        "SELECT l.id, l.name,
                COUNT(n.id) FILTER (
                    WHERE n.trashed_at IS NULL AND n.archived_at IS NULL
                ) AS note_count
         FROM labels l
         LEFT JOIN note_labels nl ON nl.label_id = l.id
         LEFT JOIN notes n ON n.id = nl.note_id AND n.user_id = l.user_id
         WHERE l.user_id = $1 AND l.id = $2
         GROUP BY l.id, l.name",
    )
    .bind(user_id)
    .bind(id)
    .fetch_optional(db(cx))
    .await
}

pub fn normalize_label_name(raw: &str) -> Result<String, &'static str> {
    let raw = raw.trim().trim_start_matches('#').trim();
    let mut name = String::new();
    let mut previous_space = false;
    for character in raw.chars() {
        if character.is_control() {
            continue;
        }
        if character.is_whitespace() {
            if !previous_space && !name.is_empty() {
                name.push(' ');
                previous_space = true;
            }
        } else {
            name.push(character);
            previous_space = false;
        }
    }
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("give the label a name");
    }
    if name.chars().count() > 40 {
        return Err("labels can be at most 40 characters");
    }
    Ok(name)
}

#[route(POST "/labels")]
pub async fn create_label(cx: &Cx, Form(pairs): Form<Vec<(String, String)>>) -> Result<Response> {
    let user = require_user(cx).await?;
    let next = safe_next(forms::first(&pairs, "next"), "/");
    let name = match normalize_label_name(forms::first(&pairs, "name").unwrap_or("")) {
        Ok(name) => name,
        Err(message) => return action_error(cx, message),
    };

    let result = sqlx::query_as::<_, (Uuid, String)>(
        "INSERT INTO labels (user_id, name) VALUES ($1, $2)
         RETURNING id, name",
    )
    .bind(user.id)
    .bind(&name)
    .fetch_one(db(cx))
    .await;

    match result {
        Ok(_) => action_success(cx, &next),
        Err(error)
            if error
                .as_database_error()
                .is_some_and(|error| error.code().as_deref() == Some("23505")) =>
        {
            action_error(cx, &format!("you already have a label called {name}"))
        }
        Err(error) => {
            tracing::error!(%error, "could not create label");
            action_error(cx, "that label could not be created")
        }
    }
}

#[route(POST "/labels/{label_id}/delete")]
pub async fn delete_label(cx: &Cx, Form(pairs): Form<Vec<(String, String)>>) -> Result<Response> {
    let user = require_user(cx).await?;
    let id = *label_id(cx)?;
    let mut next = safe_next(forms::first(&pairs, "next"), "/");
    if next == format!("/labels/{id}") {
        next = "/".to_string();
    }
    let deleted: Option<Uuid> =
        sqlx::query_scalar("DELETE FROM labels WHERE id = $1 AND user_id = $2 RETURNING id")
            .bind(id)
            .bind(user.id)
            .fetch_optional(db(cx))
            .await?;
    if deleted.is_none() {
        return action_error(cx, "that label no longer exists");
    }
    action_success(cx, &next)
}

#[cfg(test)]
mod tests {
    use super::normalize_label_name;

    #[test]
    fn normalizes_label_names() {
        assert_eq!(normalize_label_name("  #Work   today ").unwrap(), "Work today");
        assert_eq!(normalize_label_name("#  ").unwrap_err(), "give the label a name");
        assert!(normalize_label_name(&"x".repeat(41)).is_err());
    }
}
