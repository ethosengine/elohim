//! Authentication and authorization for Doorway
//!
//! Provides:
//! - JWT token generation and validation
//! - API key authentication (for backward compatibility)
//! - Permission levels for operation authorization
//! - Password hashing with Argon2

pub mod api_key;
pub mod http_permission;
pub mod jwt;
pub mod operator;
pub mod password;
pub mod permissions;
pub mod portal_host;
pub(crate) mod release_rows;

pub use api_key::ApiKeyValidator;
pub(crate) use http_permission::{
    at_or_under, extract_http_permission, is_canonical_head_write, is_operator_actuator,
    is_steward_signing_write, path_is_ambiguous, proven_caller, require_admin_permission,
};
pub use jwt::{
    extract_token_from_header, Claims, JwtValidator, OperatorSnapshot, TokenInput,
    TokenValidationResult,
};
pub use operator::{
    capability_satisfies, resolve_operator_capability, CapabilityError, CapabilityResult,
    WILDCARD_CAPABILITY,
};
pub use password::{hash_password, verify_password};
pub use permissions::{get_required_permission, is_operation_allowed, PermissionLevel};
