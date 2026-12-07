use topcoat::{
    Result,
    context::Cx,
    http::{
        StatusCode,
        header::{ACCEPT, CACHE_CONTROL, CONTENT_TYPE, HeaderValue},
    },
    router::{
        error::see_other,
        request::headers,
        response::{IntoResponse, Json, Response},
    },
};

pub fn accepts_json(cx: &Cx) -> bool {
    headers(cx)
        .get(ACCEPT)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("application/json"))
}

pub fn json_response(status: StatusCode, body: serde_json::Value) -> Result<Response> {
    let mut response = (status, Json(body)).into_response()?;
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

pub fn action_success(cx: &Cx, redirect: &str) -> Result<Response> {
    if accepts_json(cx) {
        json_response(
            StatusCode::OK,
            serde_json::json!({ "ok": true, "redirect": redirect }),
        )
    } else {
        Ok(see_other(redirect).into_response()?)
    }
}

pub fn action_error(cx: &Cx, message: &str) -> Result<Response> {
    if accepts_json(cx) {
        json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            serde_json::json!({ "error": message }),
        )
    } else {
        let mut response =
            (StatusCode::UNPROCESSABLE_ENTITY, message.to_string()).into_response()?;
        response.headers_mut().insert(
            CONTENT_TYPE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
        );
        response
            .headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        Ok(response)
    }
}

pub fn not_found_response(cx: &Cx) -> Result<Response> {
    if accepts_json(cx) {
        json_response(
            StatusCode::NOT_FOUND,
            serde_json::json!({ "error": "not found" }),
        )
    } else {
        Ok((
            StatusCode::NOT_FOUND,
            "not found",
        )
            .into_response()?)
    }
}
