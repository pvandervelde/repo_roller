use super::*;
use std::collections::HashMap;
use std::path::Path;

#[test]
fn test_built_in_variables_generation() {
    let processor = TemplateProcessor::new().expect("Failed to create processor");

    let params = BuiltInVariablesParams {
        repo_name: "test-repo",
        org_name: "test-org",
        template_name: "rust-library",
        template_repo: "templates/rust-library",
        user_login: "testuser",
        user_name: "Test User",
        default_branch: "main",
    };

    let variables = processor.generate_built_in_variables(&params);

    assert_eq!(variables.get("repo_name"), Some(&"test-repo".to_string()));
    assert_eq!(variables.get("org_name"), Some(&"test-org".to_string()));
    assert_eq!(
        variables.get("template_name"),
        Some(&"rust-library".to_string())
    );
    assert_eq!(
        variables.get("template_repo"),
        Some(&"templates/rust-library".to_string())
    );
    assert_eq!(variables.get("user_login"), Some(&"testuser".to_string()));
    assert_eq!(variables.get("user_name"), Some(&"Test User".to_string()));
    assert_eq!(variables.get("default_branch"), Some(&"main".to_string()));

    // Check that timestamp variables are present
    assert!(variables.contains_key("timestamp"));
    assert!(variables.contains_key("timestamp_unix"));
}

#[test]
fn test_is_text_file() {
    let processor = TemplateProcessor::new().expect("Failed to create processor");

    // Text content
    assert!(processor.is_text_file(b"Hello, world!"));
    assert!(processor.is_text_file(b"# README\n\nThis is a test."));
    assert!(processor.is_text_file(b"fn main() { println!(\"Hello\"); }"));

    // Binary content (contains null bytes)
    assert!(!processor.is_text_file(b"Hello\0world"));
    assert!(!processor.is_text_file(b"\x89PNG\r\n\x1a\n")); // PNG header

    // Invalid UTF-8
    assert!(!processor.is_text_file(&[0xFF, 0xFE, 0xFD]));
}

#[test]
fn test_process_template_basic() {
    let processor = TemplateProcessor::new().expect("Failed to create processor");

    let files = vec![
        (
            "README.md".to_string(),
            b"# {{project_name}}\n\nBy {{author}}".to_vec(),
        ),
        (
            "src/main.rs".to_string(),
            b"// {{project_name}} by {{author}}\nfn main() {}".to_vec(),
        ),
    ];

    let mut variables = HashMap::new();
    variables.insert("project_name".to_string(), "Test Project".to_string());
    variables.insert("author".to_string(), "John Doe".to_string());

    let request = TemplateProcessingRequest {
        variables,
        built_in_variables: HashMap::new(),
        variable_configs: HashMap::new(),
        templating_config: None,
    };

    let result = processor
        .process_template(&files, &request, Path::new("."))
        .unwrap();

    assert_eq!(result.files.len(), 2);

    let readme_content = String::from_utf8(result.files[0].1.clone()).unwrap();
    assert_eq!(readme_content, "# Test Project\n\nBy John Doe");

    let main_content = String::from_utf8(result.files[1].1.clone()).unwrap();
    assert_eq!(main_content, "// Test Project by John Doe\nfn main() {}");
}

#[test]
fn test_process_template_with_filtering() {
    let processor = TemplateProcessor::new().expect("Failed to create processor");

    let files = vec![
        ("README.md".to_string(), b"# {{project_name}}".to_vec()),
        ("src/main.rs".to_string(), b"fn main() {}".to_vec()),
        ("target/debug/app".to_string(), b"binary content".to_vec()),
        (
            "tests/test.rs".to_string(),
            b"#[test] fn test() {}".to_vec(),
        ),
    ];

    let mut variables = HashMap::new();
    variables.insert("project_name".to_string(), "Test Project".to_string());

    let templating_config = TemplatingConfig {
        include_patterns: vec!["**/*.md".to_string(), "**/*.rs".to_string()],
        exclude_patterns: vec!["target/**".to_string()],
    };

    let request = TemplateProcessingRequest {
        variables,
        built_in_variables: HashMap::new(),
        variable_configs: HashMap::new(),
        templating_config: Some(templating_config),
    };

    let result = processor
        .process_template(&files, &request, Path::new("."))
        .unwrap();

    // Should include README.md, src/main.rs, tests/test.rs but exclude target/debug/app
    assert_eq!(result.files.len(), 3);

    let file_paths: Vec<&String> = result.files.iter().map(|(path, _)| path).collect();
    assert!(file_paths.contains(&&"README.md".to_string()));
    assert!(file_paths.contains(&&"src/main.rs".to_string()));
    assert!(file_paths.contains(&&"tests/test.rs".to_string()));
    assert!(!file_paths.contains(&&"target/debug/app".to_string()));
}

#[test]
fn test_process_template_removes_template_suffix() {
    let processor = TemplateProcessor::new().expect("Failed to create processor");

    let files = vec![
        (
            "README.md.template".to_string(),
            b"# {{project_name}}".to_vec(),
        ),
        (
            "Cargo.toml.template".to_string(),
            b"[package]\nname = \"{{project_name}}\"".to_vec(),
        ),
        ("src/main.rs".to_string(), b"fn main() {}".to_vec()),
    ];

    let mut variables = HashMap::new();
    variables.insert("project_name".to_string(), "test-app".to_string());

    let request = TemplateProcessingRequest {
        variables,
        built_in_variables: HashMap::new(),
        variable_configs: HashMap::new(),
        templating_config: None,
    };

    let result = processor
        .process_template(&files, &request, Path::new("."))
        .unwrap();

    assert_eq!(result.files.len(), 3);

    let file_paths: Vec<&String> = result.files.iter().map(|(path, _)| path).collect();
    assert!(file_paths.contains(&&"README.md".to_string()));
    assert!(file_paths.contains(&&"Cargo.toml".to_string()));
    assert!(file_paths.contains(&&"src/main.rs".to_string()));
}

#[test]
fn test_simple_glob_match() {
    let processor = TemplateProcessor::new().expect("Failed to create processor");

    // Test exact matches
    assert!(processor.simple_glob_match("README.md", "README.md"));
    assert!(!processor.simple_glob_match("README.md", "readme.md"));

    // Test ** patterns
    assert!(processor.simple_glob_match("**", "any/path/file.txt"));
    assert!(processor.simple_glob_match("**/*", "any/path/file.txt"));

    // Test recursive patterns
    assert!(processor.simple_glob_match("src/**", "src/main.rs"));
    assert!(processor.simple_glob_match("src/**", "src/lib/mod.rs"));
    assert!(processor.simple_glob_match("**/*.rs", "src/main.rs"));
    assert!(processor.simple_glob_match("**/*.rs", "tests/integration.rs"));
    assert!(processor.simple_glob_match("**/*.rs", "main.rs"));

    // Test single wildcard
    assert!(processor.simple_glob_match("*.rs", "main.rs"));
    assert!(processor.simple_glob_match("test_*", "test_example"));
    assert!(!processor.simple_glob_match("*.rs", "src/main.rs"));
}

#[test]
fn test_validate_variables_required() {
    let processor = TemplateProcessor::new().expect("Failed to create processor");

    let mut variable_configs = HashMap::new();
    variable_configs.insert(
        "required_var".to_string(),
        VariableConfig {
            description: "A required variable".to_string(),
            example: None,
            required: Some(true),
            pattern: None,
            min_length: None,
            max_length: None,
            options: None,
            default: None,
        },
    );

    // Test missing required variable
    let request = TemplateProcessingRequest {
        variables: HashMap::new(),
        built_in_variables: HashMap::new(),
        variable_configs,
        templating_config: None,
    };

    let result = processor.validate_variables(&request);
    assert!(result.is_err());
    assert!(matches!(
        result.unwrap_err(),
        Error::RequiredVariableMissing(_)
    ));
}

#[test]
fn test_validate_variables_pattern() {
    let processor = TemplateProcessor::new().expect("Failed to create processor");

    let mut variable_configs = HashMap::new();
    variable_configs.insert(
        "email".to_string(),
        VariableConfig {
            description: "Email address".to_string(),
            example: None,
            required: Some(true),
            pattern: Some(r"^[^@]+@[^@]+\.[^@]+$".to_string()),
            min_length: None,
            max_length: None,
            options: None,
            default: None,
        },
    );

    let mut variables = HashMap::new();
    variables.insert("email".to_string(), "invalid-email".to_string());

    let request = TemplateProcessingRequest {
        variables,
        built_in_variables: HashMap::new(),
        variable_configs,
        templating_config: None,
    };

    let result = processor.validate_variables(&request);
    assert!(result.is_err());
    assert!(matches!(
        result.unwrap_err(),
        Error::PatternValidationFailed { .. }
    ));
}

#[test]
fn test_validate_variables_default_value_validated_against_pattern() {
    // Default values must satisfy the same pattern constraints as supplied values.
    // A config author error (bad default) should surface as a validation failure
    // rather than silently producing incorrect output.
    let processor = TemplateProcessor::new().expect("Failed to create processor");

    let mut variable_configs = HashMap::new();
    variable_configs.insert(
        "tag".to_string(),
        VariableConfig {
            description: "Lowercase tag".to_string(),
            example: Some("mytag".to_string()),
            required: Some(false),
            pattern: Some(r"^[a-z]+$".to_string()),
            min_length: None,
            max_length: None,
            options: None,
            // Default value deliberately violates the pattern
            default: Some("Invalid123".to_string()),
        },
    );

    // No user-supplied value — fall through to the default
    let request = TemplateProcessingRequest {
        variables: HashMap::new(),
        built_in_variables: HashMap::new(),
        variable_configs,
        templating_config: None,
    };

    let result = processor.validate_variables(&request);
    assert!(
        result.is_err(),
        "expected validation failure when default value violates pattern"
    );
    assert!(
        matches!(result.unwrap_err(), Error::PatternValidationFailed { .. }),
        "expected PatternValidationFailed error"
    );
}

#[test]
fn test_validate_variables_length() {
    let processor = TemplateProcessor::new().expect("Failed to create processor");

    let mut variable_configs = HashMap::new();
    variable_configs.insert(
        "name".to_string(),
        VariableConfig {
            description: "Project name".to_string(),
            example: None,
            required: Some(true),
            pattern: None,
            min_length: Some(3),
            max_length: Some(10),
            options: None,
            default: None,
        },
    );

    // Test too short
    let mut variables = HashMap::new();
    variables.insert("name".to_string(), "ab".to_string());

    let request = TemplateProcessingRequest {
        variables: variables.clone(),
        built_in_variables: HashMap::new(),
        variable_configs: variable_configs.clone(),
        templating_config: None,
    };

    let result = processor.validate_variables(&request);
    assert!(result.is_err());
    assert!(matches!(
        result.unwrap_err(),
        Error::VariableValidation { .. }
    ));

    // Test too long
    variables.insert("name".to_string(), "this-is-too-long".to_string());
    let request = TemplateProcessingRequest {
        variables,
        built_in_variables: HashMap::new(),
        variable_configs,
        templating_config: None,
    };

    let result = processor.validate_variables(&request);
    assert!(result.is_err());
    assert!(matches!(
        result.unwrap_err(),
        Error::VariableValidation { .. }
    ));
}

#[test]
fn test_validate_variables_options() {
    let processor = TemplateProcessor::new().expect("Failed to create processor");

    let mut variable_configs = HashMap::new();
    variable_configs.insert(
        "license".to_string(),
        VariableConfig {
            description: "License type".to_string(),
            example: None,
            required: Some(true),
            pattern: None,
            min_length: None,
            max_length: None,
            options: Some(vec![
                "MIT".to_string(),
                "Apache-2.0".to_string(),
                "GPL-3.0".to_string(),
            ]),
            default: None,
        },
    );

    let mut variables = HashMap::new();
    variables.insert("license".to_string(), "BSD".to_string()); // Not in allowed options

    let request = TemplateProcessingRequest {
        variables,
        built_in_variables: HashMap::new(),
        variable_configs,
        templating_config: None,
    };

    let result = processor.validate_variables(&request);
    assert!(result.is_err());
    assert!(matches!(
        result.unwrap_err(),
        Error::VariableValidation { .. }
    ));
}

#[test]
fn test_process_template_with_default_values() {
    let processor = TemplateProcessor::new().expect("Failed to create processor");

    let files = vec![
        (
            "README.md".to_string(),
            b"# {{project_name}}\n\nBy {{author}}".to_vec(),
        ),
        (
            "config.yml".to_string(),
            b"version: {{version}}\nenvironment: {{env}}".to_vec(),
        ),
    ];

    // Don't provide any user variables - should use defaults
    let user_variables = HashMap::new();

    // Configure variables with default values
    let mut variable_configs = HashMap::new();
    variable_configs.insert(
        "project_name".to_string(),
        VariableConfig {
            description: "Project name".to_string(),
            example: None,
            required: Some(false),
            pattern: None,
            min_length: None,
            max_length: None,
            options: None,
            default: Some("Default Project".to_string()),
        },
    );
    variable_configs.insert(
        "author".to_string(),
        VariableConfig {
            description: "Author name".to_string(),
            example: None,
            required: Some(false),
            pattern: None,
            min_length: None,
            max_length: None,
            options: None,
            default: Some("Default Author".to_string()),
        },
    );
    variable_configs.insert(
        "version".to_string(),
        VariableConfig {
            description: "Version number".to_string(),
            example: None,
            required: Some(false),
            pattern: None,
            min_length: None,
            max_length: None,
            options: None,
            default: Some("1.0.0".to_string()),
        },
    );
    variable_configs.insert(
        "env".to_string(),
        VariableConfig {
            description: "Environment".to_string(),
            example: None,
            required: Some(false),
            pattern: None,
            min_length: None,
            max_length: None,
            options: None,
            default: Some("development".to_string()),
        },
    );

    let request = TemplateProcessingRequest {
        variables: user_variables,
        built_in_variables: HashMap::new(),
        variable_configs,
        templating_config: None,
    };

    let result = processor
        .process_template(&files, &request, Path::new("."))
        .unwrap();

    assert_eq!(result.files.len(), 2);

    let readme_content = String::from_utf8(result.files[0].1.clone()).unwrap();
    assert_eq!(readme_content, "# Default Project\n\nBy Default Author");

    let config_content = String::from_utf8(result.files[1].1.clone()).unwrap();
    assert_eq!(config_content, "version: 1.0.0\nenvironment: development");
}

#[test]
fn test_integration_test_variable_substitution_scenario() {
    // This test simulates the exact integration test scenario that was failing
    let processor = TemplateProcessor::new().expect("Failed to create processor");

    // Files from test-variables template (as documented in specs)
    let files = vec![
        (
            "README.md".to_string(),
            b"# {{project_name}}\n\n{{project_description}}".to_vec(),
        ),
        (
            "src/main.rs".to_string(),
            b"fn main() {\n    println!(\"Hello from {{project_name}}!\");\n}".to_vec(),
        ),
        (
            "Cargo.toml".to_string(),
            b"[package]\nname = \"{{project_name}}\"\nversion = \"{{version}}\"".to_vec(),
        ),
    ];

    // Empty user variables (as was happening in integration test)
    let user_variables = HashMap::new();

    // Built-in variables (as provided by repo_roller_core)
    let mut built_in_variables = HashMap::new();
    built_in_variables.insert("repo_name".to_string(), "test-repo-name".to_string());
    built_in_variables.insert("org_name".to_string(), "test-org".to_string());

    // Variable configs with defaults (our fix to integration test)
    let mut variable_configs = HashMap::new();
    variable_configs.insert(
        "project_name".to_string(),
        VariableConfig {
            description: "Name of the project".to_string(),
            example: Some("my-awesome-project".to_string()),
            required: Some(false),
            pattern: None,
            min_length: None,
            max_length: None,
            options: None,
            default: Some("test-project".to_string()),
        },
    );
    variable_configs.insert(
        "project_description".to_string(),
        VariableConfig {
            description: "Description of the project".to_string(),
            example: Some("A simple test project".to_string()),
            required: Some(false),
            pattern: None,
            min_length: None,
            max_length: None,
            options: None,
            default: Some("Integration test project for RepoRoller".to_string()),
        },
    );
    variable_configs.insert(
        "version".to_string(),
        VariableConfig {
            description: "Project version".to_string(),
            example: Some("1.0.0".to_string()),
            required: Some(false),
            pattern: None,
            min_length: None,
            max_length: None,
            options: None,
            default: Some("0.1.0".to_string()),
        },
    );

    let request = TemplateProcessingRequest {
        variables: user_variables,
        built_in_variables,
        variable_configs,
        templating_config: None,
    };

    // This was failing before our fix, should now succeed
    let result = processor
        .process_template(&files, &request, Path::new("."))
        .expect("Template processing should succeed with default values");

    assert_eq!(result.files.len(), 3);

    // Verify defaults were applied and built-ins were preserved
    let readme_content = String::from_utf8(result.files[0].1.clone()).unwrap();
    assert!(readme_content.contains("# test-project"));
    assert!(readme_content.contains("Integration test project for RepoRoller"));

    let src_content = String::from_utf8(result.files[1].1.clone()).unwrap();
    assert!(src_content.contains("Hello from test-project!"));

    let cargo_content = String::from_utf8(result.files[2].1.clone()).unwrap();
    assert!(cargo_content.contains("name = \"test-project\""));
    assert!(cargo_content.contains("version = \"0.1.0\""));
}

// ================================
// Verbatim copy of files outside include_patterns (#391)
// ================================

fn filtered_request(
    variables: &[(&str, &str)],
    include: &[&str],
    exclude: &[&str],
) -> TemplateProcessingRequest {
    TemplateProcessingRequest {
        variables: variables
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        built_in_variables: HashMap::new(),
        variable_configs: HashMap::new(),
        templating_config: Some(TemplatingConfig {
            include_patterns: include.iter().map(|s| s.to_string()).collect(),
            exclude_patterns: exclude.iter().map(|s| s.to_string()).collect(),
        }),
    }
}

fn run(
    files: &[(&str, &[u8])],
    request: &TemplateProcessingRequest,
) -> Result<HashMap<String, Vec<u8>>, Error> {
    let processor = TemplateProcessor::new().expect("Failed to create processor");
    let files: Vec<(String, Vec<u8>)> = files
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_vec()))
        .collect();
    let result = processor.process_template(&files, request, Path::new("."))?;
    let count = result.files.len();
    let by_path: HashMap<String, Vec<u8>> = result.files.into_iter().collect();
    assert_eq!(by_path.len(), count, "duplicate output paths");
    Ok(by_path)
}

fn missing(result: Result<HashMap<String, Vec<u8>>, Error>) -> Vec<String> {
    match result {
        Err(Error::MissingVariables { variables, .. }) => variables,
        other => panic!("Expected MissingVariables, got: {other:?}"),
    }
}

#[test]
fn test_non_included_workflow_is_copied_verbatim_with_suffix_stripped() {
    let workflow: &[u8] = b"runs-on: ${{ matrix.os }}\n";
    let out = run(
        &[(".github/workflows/ci.yml.template", workflow)],
        &filtered_request(&[], &["Cargo.toml"], &[]),
    )
    .expect("non-included files must not cause errors");

    assert_eq!(
        out,
        HashMap::from([(".github/workflows/ci.yml".to_string(), workflow.to_vec())])
    );
}

#[test]
fn test_non_included_variable_is_left_unrendered_and_not_required() {
    let out = run(
        &[("README.md", b"# {{ crate_name }}")],
        &filtered_request(&[], &["Cargo.toml"], &[]),
    )
    .expect("variables in non-included files must not be required");

    assert_eq!(out["README.md"], b"# {{ crate_name }}");
}

#[test]
fn test_non_included_file_is_unrendered_even_when_variable_is_provided() {
    let out = run(
        &[
            ("Cargo.toml", b"name = \"{{ crate_name }}\""),
            ("README.md", b"# {{ crate_name }}"),
        ],
        &filtered_request(&[("crate_name", "demo")], &["Cargo.toml"], &[]),
    )
    .unwrap();

    assert_eq!(
        out,
        HashMap::from([
            ("Cargo.toml".to_string(), b"name = \"demo\"".to_vec()),
            ("README.md".to_string(), b"# {{ crate_name }}".to_vec()),
        ])
    );
}

#[test]
fn test_non_included_invalid_handlebars_does_not_fail_processing() {
    let content: &[u8] = b"{{#if}} {{ unclosed\r\n{{{{raw}}}}";
    let out = run(
        &[("docs/broken.txt", content)],
        &filtered_request(&[], &["Cargo.toml"], &[]),
    )
    .expect("non-included files must never be parsed");

    assert_eq!(out["docs/broken.txt"], content);
}

#[test]
fn test_non_included_file_above_render_size_limit_is_copied() {
    let content = vec![b'a'; 1_048_577];
    let out = run(
        &[("big.txt", &content)],
        &filtered_request(&[], &["Cargo.toml"], &[]),
    )
    .expect("render limits must not apply to verbatim files");

    assert_eq!(out["big.txt"], content);
}

#[test]
fn test_non_included_binary_file_is_copied_byte_for_byte() {
    let binary: &[u8] = &[0x89, b'P', 0x00, 0xFF, 0xFE, b'{', b'{', b'x', b'}', b'}'];
    let out = run(
        &[("assets/logo.png", binary)],
        &filtered_request(&[], &["Cargo.toml"], &[]),
    )
    .unwrap();

    assert_eq!(out["assets/logo.png"], binary);
}

#[test]
fn test_excluded_file_matching_include_is_absent() {
    let out = run(
        &[("secret.toml", b"a"), ("Cargo.toml", b"b")],
        &filtered_request(&[], &["*.toml"], &["secret.toml"]),
    )
    .unwrap();

    assert_eq!(out.keys().collect::<Vec<_>>(), vec!["Cargo.toml"]);
}

#[test]
fn test_excluded_file_not_matching_include_is_absent_and_not_scanned() {
    let out = run(
        &[
            ("target/{{ nope }}.txt", b"{{ also_nope }}"),
            ("notes.txt", b"n"),
        ],
        &filtered_request(&[], &["Cargo.toml"], &["target/**"]),
    )
    .unwrap();

    assert_eq!(out.keys().collect::<Vec<_>>(), vec!["notes.txt"]);
}

#[test]
fn test_empty_include_patterns_processes_every_non_excluded_file() {
    let out = run(
        &[
            ("a.txt", b"{{ v }}"),
            (".github/workflows/ci.yml.template", b"name: {{ v }}"),
            ("skip.txt", b"{{ v }}"),
        ],
        &filtered_request(&[("v", "ok")], &[], &["skip.txt"]),
    )
    .unwrap();

    assert_eq!(
        out,
        HashMap::from([
            ("a.txt".to_string(), b"ok".to_vec()),
            (".github/workflows/ci.yml".to_string(), b"name: ok".to_vec()),
        ])
    );
}

#[test]
fn test_non_included_file_path_is_templated_and_suffix_stripped() {
    let out = run(
        &[("{{ project }}/ci.yml.template", b"{{ matrix }}")],
        &filtered_request(&[("project", "demo")], &["Cargo.toml"], &[]),
    )
    .unwrap();

    assert_eq!(
        out,
        HashMap::from([("demo/ci.yml".to_string(), b"{{ matrix }}".to_vec())])
    );
}

#[test]
fn test_non_included_path_variables_are_prescanned_but_content_is_not() {
    let result = run(
        &[
            ("{{ dir_one }}/x.txt", b"{{ content_var }}"),
            ("{{ dir_two }}/y.txt", b"y"),
        ],
        &filtered_request(&[], &["Cargo.toml"], &[]),
    );

    assert_eq!(missing(result), vec!["dir_one", "dir_two"]);
}

#[test]
fn test_missing_variables_only_come_from_included_content() {
    let result = run(
        &[
            ("Cargo.toml", b"{{ wanted }}"),
            ("other.txt", b"{{ unwanted }}"),
        ],
        &filtered_request(&[], &["Cargo.toml"], &[]),
    );

    assert_eq!(missing(result), vec!["wanted"]);
}

#[test]
fn test_escaped_expression_renders_literally_without_missing_variable() {
    let out = run(
        &[("ci.yml", br"ref: $\{{ github.ref }}")],
        &filtered_request(&[], &[], &[]),
    )
    .expect("escaped expressions need no variables");

    assert_eq!(out["ci.yml"], b"ref: ${{ github.ref }}");
}

#[test]
fn test_raw_block_renders_literally_without_missing_variable() {
    let out = run(
        &[(
            "ci.yml",
            b"{{{{raw}}}}${{ github.ref }} {{ x }}{{{{/raw}}}}",
        )],
        &filtered_request(&[], &[], &[]),
    )
    .expect("raw blocks need no variables");

    assert_eq!(out["ci.yml"], b"${{ github.ref }} {{ x }}");
}

#[test]
fn test_all_real_missing_variables_reported_alongside_escapes_and_raw() {
    let result = run(
        &[(
            "ci.yml",
            br"$\{{ github.ref }} {{a}} {{{{raw}}}}{{ hidden }}{{{{/raw}}}} {{b}}",
        )],
        &filtered_request(&[], &[], &[]),
    );

    assert_eq!(missing(result), vec!["a", "b"]);
}

proptest::proptest! {
    /// Any bytes outside include_patterns survive processing unchanged.
    #[test]
    fn prop_non_included_content_is_never_modified(
        content in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..256),
        prefix in r"(\{\{ ?[a-z]{0,5} ?\}\}|\\\{\{|\{\{\{\{raw\}\}\}\}){0,3}",
    ) {
        for bytes in [content.clone(), [prefix.as_bytes(), b" text"].concat()] {
            let out = run(
                &[("data.bin", &bytes)],
                &filtered_request(&[], &["Cargo.toml"], &[]),
            );
            proptest::prop_assert!(out.is_ok(), "failed: {:?}", out);
            let out = out.unwrap();
            proptest::prop_assert_eq!(out.get("data.bin"), Some(&bytes));
        }
    }
}

#[test]
fn test_deeply_nested_subexpressions_return_error_instead_of_aborting() {
    // Regression guard: ~400 nested subexpressions used to overflow the
    // upstream Handlebars parser's stack and abort the whole process.
    for depth in [400usize, 5000] {
        let nested = format!("{{{{x {}y{}}}}}", "(f ".repeat(depth), ")".repeat(depth));
        let result = run(
            &[("deep.txt", nested.as_bytes())],
            &filtered_request(&[("y", "1")], &[], &[]),
        );
        assert!(
            result.is_err(),
            "depth {depth} must be rejected with an error, got {result:?}"
        );
    }
}
