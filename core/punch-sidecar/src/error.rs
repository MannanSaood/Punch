use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiError {
    InvalidSessionName(String),
    DuplicateSession(String),
    SessionNotFound(String),
    InvalidTransition { from: String, to: String },
    InvalidRequest(String),
    OperationConflict(String),
    ConsentNotPending(String),
    CoreOperation(String),
    NotImplemented(String),
    RouteNotFound,
    ShuttingDown,
    PayloadTooLarge,
    ResourceLimit,
    ForbiddenOrigin,
    Unauthorized,
}

#[derive(Debug, Serialize)]
struct ErrorResponse {
    error: ErrorBody,
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    code: &'static str,
    message: String,
}

impl ApiError {
    pub fn status(&self) -> StatusCode {
        match self {
            Self::InvalidSessionName(_) | Self::InvalidRequest(_) => StatusCode::BAD_REQUEST,
            Self::InvalidTransition { .. } => StatusCode::CONFLICT,
            Self::DuplicateSession(_) => StatusCode::CONFLICT,
            Self::OperationConflict(_) => StatusCode::CONFLICT,
            Self::SessionNotFound(_) => StatusCode::NOT_FOUND,
            Self::ConsentNotPending(_) => StatusCode::CONFLICT,
            Self::CoreOperation(_) => StatusCode::INTERNAL_SERVER_ERROR,
            Self::NotImplemented(_) => StatusCode::NOT_IMPLEMENTED,
            Self::RouteNotFound => StatusCode::NOT_FOUND,
            Self::ShuttingDown => StatusCode::SERVICE_UNAVAILABLE,
            Self::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::ResourceLimit => StatusCode::TOO_MANY_REQUESTS,
            Self::ForbiddenOrigin => StatusCode::FORBIDDEN,
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidSessionName(_) => "invalid_session_name",
            Self::DuplicateSession(_) => "duplicate_session",
            Self::SessionNotFound(_) => "session_not_found",
            Self::InvalidTransition { .. } => "invalid_state_transition",
            Self::InvalidRequest(_) => "invalid_request",
            Self::OperationConflict(_) => "operation_conflict",
            Self::ConsentNotPending(_) => "consent_not_pending",
            Self::CoreOperation(_) => "core_operation_failed",
            Self::NotImplemented(_) => "not_implemented",
            Self::RouteNotFound => "route_not_found",
            Self::ShuttingDown => "shutting_down",
            Self::PayloadTooLarge => "payload_too_large",
            Self::ResourceLimit => "resource_limit",
            Self::ForbiddenOrigin => "forbidden_origin",
            Self::Unauthorized => "unauthorized",
        }
    }

    fn message(&self) -> String {
        match self {
            Self::InvalidSessionName(name) => format!(
                "invalid session name {name:?}; use 1-64 ASCII letters, digits, '.', '_' or '-', beginning and ending with a letter or digit"
            ),
            Self::DuplicateSession(name) => format!("session {name:?} already exists"),
            Self::SessionNotFound(name) => format!("session {name:?} was not found"),
            Self::InvalidTransition { from, to } => {
                format!("cannot transition a session from {from} to {to}")
            }
            Self::InvalidRequest(message)
            | Self::OperationConflict(message)
            | Self::ConsentNotPending(message)
            | Self::CoreOperation(message)
            | Self::NotImplemented(message) => message.clone(),
            Self::RouteNotFound => "the requested route does not exist".to_string(),
            Self::ShuttingDown => "the sidecar is shutting down".to_string(),
            Self::PayloadTooLarge => "request body exceeds the 65536 byte limit".to_string(),
            Self::ResourceLimit => "the sidecar has reached its active session limit".to_string(),
            Self::ForbiddenOrigin => "browser origin is not allowed".to_string(),
            Self::Unauthorized => "a valid sidecar bearer token is required".to_string(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status();
        let body = ErrorResponse {
            error: ErrorBody {
                code: self.code(),
                message: self.message(),
            },
        };
        (status, Json(body)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_map_to_stable_statuses_and_public_codes() {
        let cases = [
            (
                ApiError::InvalidRequest("bad".into()),
                StatusCode::BAD_REQUEST,
                "invalid_request",
            ),
            (
                ApiError::DuplicateSession("name".into()),
                StatusCode::CONFLICT,
                "duplicate_session",
            ),
            (
                ApiError::SessionNotFound("name".into()),
                StatusCode::NOT_FOUND,
                "session_not_found",
            ),
            (
                ApiError::PayloadTooLarge,
                StatusCode::PAYLOAD_TOO_LARGE,
                "payload_too_large",
            ),
            (
                ApiError::ResourceLimit,
                StatusCode::TOO_MANY_REQUESTS,
                "resource_limit",
            ),
            (
                ApiError::ForbiddenOrigin,
                StatusCode::FORBIDDEN,
                "forbidden_origin",
            ),
            (
                ApiError::Unauthorized,
                StatusCode::UNAUTHORIZED,
                "unauthorized",
            ),
        ];
        for (error, status, code) in cases {
            assert_eq!(error.status(), status);
            assert_eq!(error.code(), code);
        }
    }
}
