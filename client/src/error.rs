use actix_web::{HttpResponse, ResponseError};
use std::fmt;

#[derive(Debug)]
pub enum Error {
    Database(String),
    Ethereum(String),
    Zcash(String),
    SwapKit(String),
    NotFound(String),
    InvalidInput(String),
    Internal(String),
    Api(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Database(e) => write!(f, "Database error: {}", e),
            Error::Ethereum(e) => write!(f, "Ethereum error: {}", e),
            Error::Zcash(e) => write!(f, "Zcash error: {}", e),
            Error::SwapKit(e) => write!(f, "SwapKit error: {}", e),
            Error::NotFound(e) => write!(f, "Not found: {}", e),
            Error::InvalidInput(e) => write!(f, "Invalid input: {}", e),
            Error::Internal(e) => write!(f, "Internal error: {}", e),
            Error::Api(e) => write!(f, "API error: {}", e),
        }
    }
}

impl std::error::Error for Error {}

impl ResponseError for Error {
    fn error_response(&self) -> HttpResponse {
        let status = match self {
            Error::NotFound(_) => actix_web::http::StatusCode::NOT_FOUND,
            Error::InvalidInput(_) => actix_web::http::StatusCode::BAD_REQUEST,
            _ => actix_web::http::StatusCode::INTERNAL_SERVER_ERROR,
        };
        
        HttpResponse::build(status).json(serde_json::json!({
            "error": self.to_string()
        }))
    }
}

impl From<mongodb::error::Error> for Error {
    fn from(e: mongodb::error::Error) -> Self {
        Error::Database(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;