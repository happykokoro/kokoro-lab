use serde::Deserialize;

use super::error::AppError;

/// Validated query params for list endpoints.
#[allow(dead_code)]
#[derive(Debug, Deserialize)]
pub(crate) struct ListQuery {
    pub limit: Option<usize>,
    pub offset: Option<usize>,
    pub status: Option<String>,
    pub action: Option<String>,
}

impl ListQuery {
    /// Validated limit with bounds. Default 50, max 500.
    pub(crate) fn validated_limit(&self) -> Result<usize, AppError> {
        match self.limit {
            Some(l) if l > 500 => Err(AppError::validation("limit must be <= 500")),
            Some(0) => Err(AppError::validation("limit must be > 0")),
            Some(l) => Ok(l),
            None => Ok(50),
        }
    }

    /// Validated offset. Default 0.
    pub(crate) fn validated_offset(&self) -> usize {
        self.offset.unwrap_or(0)
    }
}

/// Validate a factor name path parameter.
pub(crate) fn validate_factor_name(name: &str) -> Result<(), AppError> {
    if name.is_empty() {
        return Err(AppError::validation("factor name cannot be empty"));
    }
    if name.len() > 64 {
        return Err(AppError::validation("factor name too long (max 64 chars)"));
    }
    // Allow alphanumeric, hyphens, underscores
    if !name
        .chars()
        .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
    {
        return Err(AppError::validation(
            "factor name must contain only alphanumeric characters, hyphens, and underscores",
        ));
    }
    Ok(())
}

/// Validate a signal ID path parameter.
pub(crate) fn validate_signal_id(id: &str) -> Result<(), AppError> {
    if id.is_empty() {
        return Err(AppError::validation("signal ID cannot be empty"));
    }
    if id.len() > 128 {
        return Err(AppError::validation("signal ID too long (max 128 chars)"));
    }
    Ok(())
}

/// Validated query params for execution history.
#[derive(Debug, Deserialize)]
pub(crate) struct ExecutionHistoryQuery {
    pub limit: Option<usize>,
}

impl ExecutionHistoryQuery {
    pub(crate) fn validated_limit(&self) -> Result<usize, AppError> {
        match self.limit {
            Some(l) if l > 1000 => Err(AppError::validation("limit must be <= 1000")),
            Some(0) => Err(AppError::validation("limit must be > 0")),
            Some(l) => Ok(l),
            None => Ok(50),
        }
    }
}
