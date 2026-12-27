//! Step errors (JS throws `Error` with a German message; here a stable code plus message).

use knorke_types::{Diagnostic, DiagnosticCode};

/// Why a step was rejected. The model state is unchanged after an error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepError {
    /// Stable code, `knorke.touch.<area>.<what>`.
    pub code: &'static str,
    /// Human-readable detail.
    pub message: String,
}

impl StepError {
    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub(crate) fn invalid(key: &str) -> Self {
        Self::new(
            "knorke.touch.input.invalid_value",
            format!("invalid value: {key}"),
        )
    }

    pub(crate) fn unknown_key(key: &str) -> Self {
        Self::new(
            "knorke.touch.input.unknown_key",
            format!("unknown parameter: {key}"),
        )
    }

    /// As a Knorke diagnostic.
    pub fn to_diagnostic(&self) -> Diagnostic {
        let code = DiagnosticCode::parse(self.code)
            .unwrap_or(DiagnosticCode::new("knorke.touch.input.invalid_value"));
        Diagnostic::error(code, self.message.clone())
    }
}

impl core::fmt::Display for StepError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for StepError {}
