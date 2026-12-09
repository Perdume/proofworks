//! Chromium's CORS errors (`network::mojom::CorsError`) and the console
//! message Blink prints for each (`cors_error_string.cc`).

use alloc::format;
use alloc::string::String;

use crate::url::AddressSpace;

/// The CORS errors a `fetch()` can end in, named as in Chromium.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CorsError {
    // CORS check on the actual response (or on a redirect response).
    WildcardOriginNotAllowed,
    MissingAllowOriginHeader,
    MultipleAllowOriginValues,
    InvalidAllowOriginValue,
    AllowOriginMismatch,
    InvalidAllowCredentials,
    // The same checks on the preflight response.
    PreflightWildcardOriginNotAllowed,
    PreflightMissingAllowOriginHeader,
    PreflightMultipleAllowOriginValues,
    PreflightInvalidAllowOriginValue,
    PreflightAllowOriginMismatch,
    PreflightInvalidAllowCredentials,
    PreflightInvalidStatus,
    PreflightDisallowedRedirect,
    InvalidAllowMethodsPreflightResponse,
    InvalidAllowHeadersPreflightResponse,
    MethodDisallowedByPreflightResponse,
    HeaderDisallowedByPreflightResponse,
    RedirectContainsCredentials,
    // Local Network Access (Chrome's policy, not the Fetch standard).
    LocalNetworkAccessPermissionDenied,
    InsecureLocalNetwork,
}

/// Every error, in declaration order.
pub const ALL_ERRORS: [CorsError; 21] = {
    use CorsError::*;
    [
        WildcardOriginNotAllowed,
        MissingAllowOriginHeader,
        MultipleAllowOriginValues,
        InvalidAllowOriginValue,
        AllowOriginMismatch,
        InvalidAllowCredentials,
        PreflightWildcardOriginNotAllowed,
        PreflightMissingAllowOriginHeader,
        PreflightMultipleAllowOriginValues,
        PreflightInvalidAllowOriginValue,
        PreflightAllowOriginMismatch,
        PreflightInvalidAllowCredentials,
        PreflightInvalidStatus,
        PreflightDisallowedRedirect,
        InvalidAllowMethodsPreflightResponse,
        InvalidAllowHeadersPreflightResponse,
        MethodDisallowedByPreflightResponse,
        HeaderDisallowedByPreflightResponse,
        RedirectContainsCredentials,
        LocalNetworkAccessPermissionDenied,
        InsecureLocalNetwork,
    ]
};

impl CorsError {
    /// Chromium's name for the error (`network::mojom::CorsError::k<Name>`).
    pub fn name(self) -> &'static str {
        use CorsError::*;
        match self {
            WildcardOriginNotAllowed => "WildcardOriginNotAllowed",
            MissingAllowOriginHeader => "MissingAllowOriginHeader",
            MultipleAllowOriginValues => "MultipleAllowOriginValues",
            InvalidAllowOriginValue => "InvalidAllowOriginValue",
            AllowOriginMismatch => "AllowOriginMismatch",
            InvalidAllowCredentials => "InvalidAllowCredentials",
            PreflightWildcardOriginNotAllowed => "PreflightWildcardOriginNotAllowed",
            PreflightMissingAllowOriginHeader => "PreflightMissingAllowOriginHeader",
            PreflightMultipleAllowOriginValues => "PreflightMultipleAllowOriginValues",
            PreflightInvalidAllowOriginValue => "PreflightInvalidAllowOriginValue",
            PreflightAllowOriginMismatch => "PreflightAllowOriginMismatch",
            PreflightInvalidAllowCredentials => "PreflightInvalidAllowCredentials",
            PreflightInvalidStatus => "PreflightInvalidStatus",
            PreflightDisallowedRedirect => "PreflightDisallowedRedirect",
            InvalidAllowMethodsPreflightResponse => "InvalidAllowMethodsPreflightResponse",
            InvalidAllowHeadersPreflightResponse => "InvalidAllowHeadersPreflightResponse",
            MethodDisallowedByPreflightResponse => "MethodDisallowedByPreflightResponse",
            HeaderDisallowedByPreflightResponse => "HeaderDisallowedByPreflightResponse",
            RedirectContainsCredentials => "RedirectContainsCredentials",
            LocalNetworkAccessPermissionDenied => "LocalNetworkAccessPermissionDenied",
            InsecureLocalNetwork => "InsecureLocalNetwork",
        }
    }

    /// The error raised by the CORS check on the preflight response for the
    /// same problem on an actual response.
    pub fn preflight_variant(self) -> CorsError {
        use CorsError::*;
        match self {
            WildcardOriginNotAllowed => PreflightWildcardOriginNotAllowed,
            MissingAllowOriginHeader => PreflightMissingAllowOriginHeader,
            MultipleAllowOriginValues => PreflightMultipleAllowOriginValues,
            InvalidAllowOriginValue => PreflightInvalidAllowOriginValue,
            AllowOriginMismatch => PreflightAllowOriginMismatch,
            InvalidAllowCredentials => PreflightInvalidAllowCredentials,
            e => e,
        }
    }

    /// Chromium prefixes these with "Response to preflight request doesn't
    /// pass access control check: ".
    pub fn has_preflight_prefix(self) -> bool {
        use CorsError::*;
        matches!(
            self,
            PreflightWildcardOriginNotAllowed
                | PreflightMissingAllowOriginHeader
                | PreflightMultipleAllowOriginValues
                | PreflightInvalidAllowOriginValue
                | PreflightAllowOriginMismatch
                | PreflightInvalidAllowCredentials
                | PreflightInvalidStatus
                | PreflightDisallowedRedirect
        )
    }

    /// The part of the console message after "has been blocked by CORS
    /// policy: ", for a `fetch()`.
    pub fn reason(self, hint: &[u8], space: Option<AddressSpace>) -> String {
        use CorsError::*;
        const NO_CORS: &str = " Have the server send the header with a valid value.";
        let h = encode_hint(hint);
        let prefix = if self.has_preflight_prefix() { "Response to preflight request doesn't pass access control check: " } else { "" };
        let space = space.map_or("unknown", AddressSpace::name);
        let body = match self {
            WildcardOriginNotAllowed | PreflightWildcardOriginNotAllowed => String::from(
                "The value of the 'Access-Control-Allow-Origin' header in the response must not be the wildcard '*' when the request's credentials mode is 'include'.",
            ),
            MissingAllowOriginHeader | PreflightMissingAllowOriginHeader => {
                String::from("No 'Access-Control-Allow-Origin' header is present on the requested resource.")
            }
            MultipleAllowOriginValues | PreflightMultipleAllowOriginValues => {
                format!("The 'Access-Control-Allow-Origin' header contains multiple values '{h}', but only one is allowed.{NO_CORS}")
            }
            InvalidAllowOriginValue | PreflightInvalidAllowOriginValue => {
                format!("The 'Access-Control-Allow-Origin' header contains the invalid value '{h}'.{NO_CORS}")
            }
            AllowOriginMismatch | PreflightAllowOriginMismatch => {
                format!("The 'Access-Control-Allow-Origin' header has a value '{h}' that is not equal to the supplied origin.{NO_CORS}")
            }
            InvalidAllowCredentials | PreflightInvalidAllowCredentials => format!(
                "The value of the 'Access-Control-Allow-Credentials' header in the response is '{h}' which must be 'true' when the request's credentials mode is 'include'."
            ),
            PreflightInvalidStatus => String::from("It does not have HTTP ok status."),
            PreflightDisallowedRedirect => String::from("Redirect is not allowed for a preflight request."),
            InvalidAllowMethodsPreflightResponse => {
                String::from("Cannot parse Access-Control-Allow-Methods response header field in preflight response.")
            }
            InvalidAllowHeadersPreflightResponse => {
                String::from("Cannot parse Access-Control-Allow-Headers response header field in preflight response.")
            }
            MethodDisallowedByPreflightResponse => format!("Method {h} is not allowed by Access-Control-Allow-Methods in preflight response."),
            HeaderDisallowedByPreflightResponse => {
                format!("Request header field {h} is not allowed by Access-Control-Allow-Headers in preflight response.")
            }
            RedirectContainsCredentials => {
                format!("Redirect location '{h}' contains a username and password, which is disallowed for cross-origin requests.")
            }
            LocalNetworkAccessPermissionDenied => format!("Permission was denied for this request to access the `{space}` address space."),
            InsecureLocalNetwork => {
                format!("The request client is not a secure context and the resource is in more-private address space `{space}`.")
            }
        };
        format!("{prefix}{body}")
    }
}

/// Blink's `EncodeHint`: printable ASCII as is, anything else as `\uXXXX`.
pub fn encode_hint(hint: &[u8]) -> String {
    let mut s = String::new();
    for &c in hint {
        if (0x20..=0x7e).contains(&c) {
            s.push(c as char);
        } else {
            s.push_str(&format!("\\u{:04X}", c));
        }
    }
    s
}

/// The whole console message: `Access to fetch at '<url>' [(redirected from
/// '<first url>') ]from origin '<origin>' has been blocked by CORS policy: <reason>`.
pub fn console_message(reason: &str, initial_url: &str, last_url: &str, origin: &str) -> String {
    let redirected = if initial_url != last_url { format!("(redirected from '{initial_url}') ") } else { String::new() };
    format!("Access to fetch at '{last_url}' {redirected}from origin '{origin}' has been blocked by CORS policy: {reason}")
}
