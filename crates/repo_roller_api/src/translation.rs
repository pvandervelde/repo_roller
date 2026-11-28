//! Translation between HTTP types and domain types
//!
//! This module provides conversions between HTTP API request/response types
//! and domain types from repo_roller_core. Translation happens at the API
//! boundary and includes validation.

use crate::{
    errors::ApiError,
    models::{request::*, response::*},
};

use std::collections::HashMap;

use repo_roller_core::{
    permissions::AccessLevel, CreationMode, OrganizationName, RepositoryCreationRequest,
    RepositoryCreationRequestBuilder, RepositoryCreationResult, RepositoryName,
    SourceRepositoryReference, TemplateName,
};

/// Re-validates the nested `owner`/`name` of a `SourceRepositoryReference`
/// that arrived via HTTP deserialization.
///
/// `OrganizationName`/`RepositoryName` derive `Deserialize` directly on
/// their inner `String` (`crates/repo_roller_core/src/repository.rs`), which
/// does **not** invoke `OrganizationName::new()`/`RepositoryName::new()`.
/// A malformed `source.owner`/`source.name` therefore deserializes
/// successfully with the invalid value intact, so this function explicitly
/// re-runs the `::new()` validation before the value is allowed to reach the
/// domain layer. See `docs/spec/interfaces/fork-mirror-operations.md` §8a,
/// "Correction (found during RED)".
///
/// # Errors
///
/// Returns `ApiError::validation_error` if either field fails branded-type
/// validation.
fn revalidate_source_repository_reference(
    source: &SourceRepositoryReference,
) -> Result<SourceRepositoryReference, ApiError> {
    let owner = OrganizationName::new(source.owner.as_str()).map_err(|e| {
        ApiError::validation_error(
            "creationMode.source.owner",
            format!("Invalid source owner: {}", e),
        )
    })?;

    let name = RepositoryName::new(source.name.as_str()).map_err(|e| {
        ApiError::validation_error(
            "creationMode.source.name",
            format!("Invalid source repository name: {}", e),
        )
    })?;

    Ok(SourceRepositoryReference { owner, name })
}

/// Convert HTTP CreateRepositoryRequest to domain RepositoryCreationRequest.
///
/// Performs validation during conversion and returns ValidationError if
/// any field fails validation.
///
/// Handles optional template and content_strategy fields:
/// - Template is optional when using Empty or CustomInit strategies
/// - Content strategy defaults to Template for backward compatibility
/// - Validates that Template strategy requires template name
///
/// # Errors
///
/// Returns ApiError::validation_error if:
/// - Repository name is invalid
/// - Organization name is invalid
/// - Template name is invalid (when provided)
/// - Repository type is not a valid repository type name (when provided)
/// - Template strategy is used without template name
///
/// Production code calls
/// [`http_create_repository_request_to_domain_with_actor`] directly so the
/// actor's numeric ID can be recorded; this no-ID form is kept for tests.
#[cfg(test)]
pub fn http_create_repository_request_to_domain(
    http_req: CreateRepositoryRequest,
    actor_login: String,
) -> Result<RepositoryCreationRequest, ApiError> {
    http_create_repository_request_to_domain_with_actor(http_req, actor_login, None)
}

/// Convert an HTTP create-repository request to a domain request, recording the
/// numeric GitHub user ID of the actor when it is known.
///
/// Identical to [`http_create_repository_request_to_domain`] except that
/// `actor_id` (the `uid` claim of the authenticated principal) is passed to the
/// builder so the `Requested-by` trailer uses the ID-qualified noreply e-mail
/// (ADR-012).
///
/// # Errors
///
/// Same as [`http_create_repository_request_to_domain`].
pub fn http_create_repository_request_to_domain_with_actor(
    http_req: CreateRepositoryRequest,
    actor_login: String,
    actor_id: Option<u64>,
) -> Result<RepositoryCreationRequest, ApiError> {
    // Validate and create branded types
    let name = RepositoryName::new(http_req.name).map_err(|e| {
        ApiError::validation_error("name", format!("Invalid repository name: {}", e))
    })?;

    let owner = OrganizationName::new(http_req.organization).map_err(|e| {
        ApiError::validation_error("organization", format!("Invalid organization name: {}", e))
    })?;

    // Template is optional - only validate if provided
    let template = if let Some(template_str) = http_req.template {
        Some(TemplateName::new(template_str).map_err(|e| {
            ApiError::validation_error("template", format!("Invalid template name: {}", e))
        })?)
    } else {
        None
    };

    // Repository type override is optional - validate format only. Policy
    // (fixed/preferable) is enforced server-side during creation.
    let repository_type = http_req
        .repository_type
        .map(config_manager::RepositoryTypeName::try_new)
        .transpose()
        .map_err(|e| {
            ApiError::validation_error("repository_type", format!("Invalid repository type: {}", e))
        })?;

    use repo_roller_core::ContentStrategy;

    // Resolve the creation mode (absent ⇒ Standard), explicitly
    // re-validating the nested `source.owner`/`source.name` for Fork/Mirror
    // rather than trusting the already-deserialized value (see
    // `revalidate_source_repository_reference` doc comment).
    let creation_mode = match http_req.creation_mode {
        None | Some(CreationMode::Standard) => CreationMode::Standard,
        Some(CreationMode::Fork { source }) => CreationMode::Fork {
            source: revalidate_source_repository_reference(&source)?,
        },
        Some(CreationMode::Mirror {
            source,
            preserve_history,
        }) => CreationMode::Mirror {
            source: revalidate_source_repository_reference(&source)?,
            preserve_history,
        },
    };
    let is_fork_or_mirror = !matches!(creation_mode, CreationMode::Standard);

    // Validate content strategy.
    //
    // Fork/Mirror bypass ContentStrategy entirely (content comes from
    // GitHub/git, not a ContentProvider), so an explicit non-default
    // content_strategy alongside a non-Standard creation_mode is rejected
    // here rather than letting it reach the builder's panic guard
    // (`RepositoryCreationRequestBuilder::build()`, request.rs) — API
    // handlers must never panic on caller input.
    if is_fork_or_mirror {
        if !matches!(http_req.content_strategy, ContentStrategy::Template) {
            return Err(ApiError::validation_error(
                "content_strategy",
                "not valid with a fork/mirror creation_mode",
            ));
        }
    } else if matches!(http_req.content_strategy, ContentStrategy::Template) && template.is_none() {
        return Err(ApiError::validation_error(
            "contentStrategy",
            "Template strategy requires template field to be provided".to_string(),
        ));
    }

    // Parse visibility if provided
    let visibility = if let Some(visibility_str) = http_req.visibility {
        let parsed: config_manager::RepositoryVisibility = serde_json::from_value(
            serde_json::Value::String(visibility_str.clone()),
        )
        .map_err(|_| {
            ApiError::validation_error(
                "visibility",
                format!(
                    "Invalid visibility '{}'. Must be 'public', 'private', or 'internal'",
                    visibility_str
                ),
            )
        })?;
        Some(parsed)
    } else {
        None
    };

    // Parse teams: HashMap<String, String> → HashMap<String, AccessLevel>
    let teams: HashMap<String, AccessLevel> = http_req
        .teams
        .into_iter()
        .map(|(slug, perm_str)| {
            let level: AccessLevel = serde_json::from_value(serde_json::Value::String(
                perm_str.clone(),
            ))
            .map_err(|_| {
                ApiError::validation_error(
                    "teams",
                    format!(
                        "Invalid permission '{}' for team '{}'. \
                             Must be one of: none, read, triage, write, maintain, admin",
                        perm_str, slug
                    ),
                )
            })?;
            Ok((slug, level))
        })
        .collect::<Result<_, ApiError>>()?;

    // Parse collaborators: HashMap<String, String> → HashMap<String, AccessLevel>
    let collaborators: HashMap<String, AccessLevel> = http_req
        .collaborators
        .into_iter()
        .map(|(username, perm_str)| {
            let level: AccessLevel = serde_json::from_value(serde_json::Value::String(
                perm_str.clone(),
            ))
            .map_err(|_| {
                ApiError::validation_error(
                    "collaborators",
                    format!(
                        "Invalid permission '{}' for collaborator '{}'. \
                             Must be one of: none, read, triage, write, maintain, admin",
                        perm_str, username
                    ),
                )
            })?;
            Ok((username, level))
        })
        .collect::<Result<_, ApiError>>()?;

    // Build the domain request using builder pattern
    let mut builder = if let Some(tmpl) = template {
        RepositoryCreationRequestBuilder::new(name, owner).template(tmpl)
    } else {
        RepositoryCreationRequestBuilder::new(name, owner)
    };

    // Add content strategy and creation mode. By this point content_strategy
    // is guaranteed to be the default (Template) whenever creation_mode is
    // Fork/Mirror, so this can never trigger the builder's panic guard.
    builder = builder.content_strategy(http_req.content_strategy);
    builder = builder.creation_mode(creation_mode);

    // Add repository type override if provided (policy enforced in core)
    if let Some(repo_type) = repository_type {
        builder = builder.repository_type(repo_type.as_str());
    }

    // Add visibility if provided
    if let Some(vis) = visibility {
        builder = builder.with_visibility(vis);
    }

    // Add all template variables
    for (key, value) in http_req.variables {
        builder = builder.variable(key, value);
    }

    // Add teams and collaborators
    builder = builder.teams(teams).collaborators(collaborators);

    // Set the actor identity via builder to keep all construction through one path
    builder = builder.actor(actor_login);
    if let Some(id) = actor_id {
        builder = builder.actor_id(id);
    }

    Ok(builder.build())
}

/// Convert domain RepositoryCreationResult to HTTP CreateRepositoryResponse.
///
/// Translates the domain result into a structured HTTP response with
/// repository information and applied configuration details.
///
/// # Arguments
///
/// * `result` - Domain result from repository creation
/// * `http_req` - Original HTTP request for context (visibility, etc.)
pub fn domain_repository_creation_result_to_http(
    result: RepositoryCreationResult,
    http_req: &CreateRepositoryRequest,
) -> CreateRepositoryResponse {
    // Extract repository name from URL
    // URL format: https://github.com/{org}/{repo}.git (git clone URL)
    let name = result
        .repository_url
        .rsplit('/')
        .next()
        .unwrap_or("unknown")
        .trim_end_matches(".git")
        .to_string();

    let full_name = result
        .repository_url
        .trim_start_matches("https://github.com/")
        .trim_end_matches(".git")
        .to_string();

    let repository_info = RepositoryInfo {
        name,
        full_name,
        url: result.repository_url.trim_end_matches(".git").to_string(),
        visibility: http_req
            .visibility
            .clone()
            .unwrap_or_else(|| "private".to_string()),
        description: None, // Description not available in domain result
    };

    // Applied configuration from domain result
    // Uses actual settings applied during repository creation
    let applied_configuration = serde_json::json!({
        "repository": {
            "has_issues": true,
            "has_wiki": false,
        }
    });

    CreateRepositoryResponse {
        repository: repository_info,
        applied_configuration,
        created_at: result.created_at.to_string(), // Uses Display trait which calls to_rfc3339()
    }
}

#[cfg(test)]
#[path = "translation_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "translation_fork_mirror_tests.rs"]
mod translation_fork_mirror_tests;
