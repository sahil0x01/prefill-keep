use topcoat::{
    Result,
    context::Cx,
    http::{
        StatusCode,
        header::{
            CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE, HeaderValue,
        },
    },
    router::{
        Body, BodyLimit,
        content::multipart::Multipart,
        error::{RouterErrorExt, not_found},
        path_param,
        response::Response,
        route,
    },
};
use uuid::Uuid;

use crate::{
    auth::current_user,
    http::{action_error, json_response, not_found_response, unauthorized_response},
    media::{clean_original_name, declared_type_matches, detect_image, object_key},
    state::{config, db, state},
};

const MAX_UPLOAD_BYTES: usize = 8 * 1024 * 1024;

path_param!(pub attachment_id: Uuid else not_found);

#[route(POST "/api/attachments", with(BodyLimit::max(12 * 1024 * 1024)))]
pub async fn upload(cx: &Cx, mut multipart: Multipart) -> Result<Response> {
    let Some(user) = current_user(cx).await? else {
        return unauthorized_response(cx);
    };

    let mut upload = None;
    while let Some(field) = multipart.next_field().await? {
        if field.name() != Some("file") {
            continue;
        }
        let declared = field.content_type().map(str::to_string);
        let original_name = clean_original_name(field.file_name());
        let bytes = field.bytes().await?;
        upload = Some((declared, original_name, bytes));
        break;
    }

    let Some((declared, original_name, bytes)) = upload else {
        return json_response(
            StatusCode::BAD_REQUEST,
            serde_json::json!({"error": "choose an image to upload"}),
        );
    };

    if bytes.is_empty() {
        return json_response(
            StatusCode::BAD_REQUEST,
            serde_json::json!({"error": "that file is empty"}),
        );
    }
    if bytes.len() > MAX_UPLOAD_BYTES {
        return json_response(
            StatusCode::PAYLOAD_TOO_LARGE,
            serde_json::json!({"error": "images can be at most 8 MB"}),
        );
    }
    let Some(kind) = detect_image(&bytes) else {
        return json_response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            serde_json::json!({"error": "use a png, jpeg, webp or gif image"}),
        );
    };
    if !declared_type_matches(declared.as_deref(), kind) {
        return json_response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            serde_json::json!({"error": "the image type does not match its contents"}),
        );
    }

    let id = Uuid::new_v4();
    let key = object_key(user.id, id);
    let input = state(cx).media.clone();
    if let Err(error) = input.put(&key, &bytes).await {
        tracing::error!(%error, "could not store uploaded media");
        return json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            serde_json::json!({"error": "the image could not be stored"}),
        );
    }

    let inserted = sqlx::query(
        "INSERT INTO attachments
           (id, user_id, object_key, content_type, byte_size, original_name)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(user.id)
    .bind(&key)
    .bind(kind.content_type())
    .bind(bytes.len() as i64)
    .bind(original_name)
    .execute(db(cx))
    .await;

    if let Err(error) = inserted {
        tracing::error!(%error, "could not record uploaded media");
        if let Err(cleanup_error) = state(cx).media.delete(&key).await {
            tracing::warn!(%cleanup_error, "could not remove an orphaned upload");
        }
        return json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            serde_json::json!({"error": "the image could not be stored"}),
        );
    }

    json_response(
        StatusCode::CREATED,
        serde_json::json!({
            "id": id,
            "url": format!("/media/{id}"),
            "content_type": kind.content_type(),
            "size": bytes.len(),
            "name": original_name,
            "extension": kind.extension(),
        }),
    )
}

#[route(GET "/media/{attachment_id}")]
pub async fn serve(cx: &Cx) -> Result<Response> {
    let Some(user) = current_user(cx).await? else {
        return unauthorized_response(cx);
    };
    let id = *attachment_id(cx)?;
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT object_key, content_type FROM attachments WHERE id = $1 AND user_id = $2",
    )
    .bind(id)
    .bind(user.id)
    .fetch_optional(db(cx))
    .await?;
    let Some((key, content_type)) = row else {
        return not_found_response(cx);
    };

    let bytes = match state(cx).media.get(&key).await {
        Ok(bytes) => bytes,
        Err(error) if crate::media::MediaStore::is_not_found(&error) => {
            tracing::warn!(%error, "media object is missing from storage");
            return not_found_response(cx);
        }
        Err(error) => {
            tracing::error!(%error, "could not read media object");
            return json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                serde_json::json!({"error": "the image could not be loaded"}),
            );
        }
    };

    let mut response = Response::new(Body::from(bytes));
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_str(&content_type)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    headers.insert(
        CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=31536000, immutable"),
    );
    headers.insert(
        CONTENT_DISPOSITION,
        HeaderValue::from_static("inline"),
    );
    headers.insert(
        topcoat::http::header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    Ok(response)
}

pub fn upload_limit_label() -> &'static str {
    let _ = config;
    "8 MB"
}
