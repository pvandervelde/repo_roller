//! Tests for multiple missing variables error reporting.

use crate::*;

#[test]
fn test_extract_variables_from_template() {
    let engine = HandlebarsTemplateEngine::new().expect("Failed to create engine");

    let template = r#"
# {{project_name}}

Created by {{author_name}} ({{author_email}})
License: {{license}}
Version: {{version}}
"#;

    let mut variables = engine.extract_variables(template);
    variables.sort();

    assert_eq!(
        variables,
        vec![
            "author_email",
            "author_name",
            "license",
            "project_name",
            "version"
        ]
    );
}

#[test]
fn test_extract_variables_ignores_helpers() {
    let engine = HandlebarsTemplateEngine::new().expect("Failed to create engine");

    let template = r#"
{{#if debug_mode}}
Debug is enabled
{{/if}}

{{#each items}}
- {{this}}
{{/each}}

Project: {{project_name}}
"#;

    let mut variables = engine.extract_variables(template);
    variables.sort();

    // The function correctly extracts debug_mode, items, and project_name
    // because they ARE variables used in the template
    // It should NOT capture "if", "each", or "this" as variables
    assert_eq!(variables, vec!["debug_mode", "items", "project_name"]);

    // Verify that Handlebars keywords are not in the list
    assert!(!variables.contains(&"if".to_string()));
    assert!(!variables.contains(&"each".to_string()));
    assert!(!variables.contains(&"this".to_string()));
}

#[test]
fn test_process_template_with_multiple_missing_variables() {
    let processor = TemplateProcessor::new().expect("Failed to create processor");

    // Template files with multiple variable references
    let files = vec![
        (
            "README.md".to_string(),
            b"# {{project_name}}\nBy {{author_name}}".to_vec(),
        ),
        (
            "Cargo.toml".to_string(),
            b"[package]\nname = \"{{project_name}}\"\nauthors = [\"{{author_name}} <{{author_email}}>\"]\nlicense = \"{{license}}\"".to_vec(),
        ),
        (
            "config.yml".to_string(),
            b"version: {{version}}\nenvironment: {{environment}}".to_vec(),
        ),
    ];

    // Only provide one variable
    let request = TemplateProcessingRequest {
        variables: {
            let mut vars = std::collections::HashMap::new();
            vars.insert("project_name".to_string(), "test".to_string());
            vars
        },
        built_in_variables: std::collections::HashMap::new(),
        variable_configs: std::collections::HashMap::new(),
        templating_config: None,
    };

    let result = processor.process_template(&files, &request, std::path::Path::new("./output"));

    assert!(result.is_err());

    match result.unwrap_err() {
        Error::MissingVariables { variables, message } => {
            // Should list ALL missing variables from ALL files
            assert!(variables.len() >= 5); // at least: author_name, author_email, license, version, environment
            assert!(message.contains("author_name"));
            assert!(message.contains("author_email"));
            assert!(message.contains("license"));
            assert!(message.contains("version"));
            assert!(message.contains("environment"));

            // Check that the error message is helpful
            assert!(message.contains("variable(s) that were not provided"));
        }
        other_error => panic!("Expected MissingVariables error, got: {:?}", other_error),
    }
}

#[test]
fn test_no_error_when_all_variables_provided() {
    let processor = TemplateProcessor::new().expect("Failed to create processor");

    let files = vec![(
        "README.md".to_string(),
        b"# {{project_name}}\nBy {{author_name}}".to_vec(),
    )];

    let request = TemplateProcessingRequest {
        variables: {
            let mut vars = std::collections::HashMap::new();
            vars.insert("project_name".to_string(), "test".to_string());
            vars.insert("author_name".to_string(), "Alice".to_string());
            vars
        },
        built_in_variables: std::collections::HashMap::new(),
        variable_configs: std::collections::HashMap::new(),
        templating_config: None,
    };

    let result = processor.process_template(&files, &request, std::path::Path::new("./output"));

    assert!(result.is_ok());
    let processed = result.unwrap();
    assert_eq!(processed.files.len(), 1);

    let content = String::from_utf8_lossy(&processed.files[0].1);
    assert_eq!(content, "# test\nBy Alice");
}

// ================================
// Pre-scan must agree with the renderer (#391)
// ================================

/// Asserts that the pre-scan reports exactly `expected`, and that the renderer
/// agrees: it renders `output` when exactly those variables are provided.
fn assert_scan_and_render(template: &str, expected: &[&str], output: &str) {
    let engine = HandlebarsTemplateEngine::new().expect("Failed to create engine");

    let mut variables = engine.extract_variables(template);
    variables.sort();
    assert_eq!(variables, expected, "pre-scan of {template:?}");

    let context: serde_json::Map<String, serde_json::Value> = expected
        .iter()
        .map(|name| (name.to_string(), name.to_uppercase().into()))
        .collect();
    let rendered = engine
        .render_template(template, &TemplateContext::new(context.into()))
        .expect("render failed");
    assert_eq!(rendered, output, "rendering of {template:?}");
}

#[test]
fn test_extract_variables_ignores_escaped_expression() {
    assert_scan_and_render(r"$\{{ github.ref }}", &[], "${{ github.ref }}");
}

#[test]
fn test_extract_variables_mixes_escaped_and_real_expressions() {
    assert_scan_and_render(
        r"\{{ one }} {{a}} \{{ two }} {{b}}",
        &["a", "b"],
        "{{ one }} A {{ two }} B",
    );
}

#[test]
fn test_extract_variables_ignores_escaped_multiline_and_triple_stash() {
    assert_scan_and_render(
        "\\{{ one\n }} \\{{{two}}} {{{a}}}",
        &["a"],
        "{{ one\n }} {{{two}}} A",
    );
}

#[test]
fn test_extract_variables_ignores_escaped_block_helper() {
    assert_scan_and_render(r"\{{#if flag}} {{a}}", &["a"], "{{#if flag}} A");
}

/// Handlebars 6.4: two backslashes yield one literal backslash and the
/// expression IS evaluated.
#[test]
fn test_extract_variables_reports_variable_after_double_backslash() {
    assert_scan_and_render(r"\\{{a}}", &["a"], r"\A");
}

#[test]
fn test_extract_variables_reports_variable_after_triple_backslash() {
    assert_scan_and_render(r"\\\{{a}}", &["a"], r"\\A");
}

/// An unterminated escape ends at the next `{{`, which is evaluated.
#[test]
fn test_extract_variables_reports_variable_after_unterminated_escape() {
    assert_scan_and_render(r"\{{ open {{a}}", &["a"], "{{ open A");
}

#[test]
fn test_extract_variables_ignores_raw_block() {
    assert_scan_and_render(
        "{{{{raw}}}}${{ github.ref }} {{ x }}{{{{/raw}}}}",
        &[],
        "${{ github.ref }} {{ x }}",
    );
}

#[test]
fn test_extract_variables_reports_variables_around_raw_block() {
    assert_scan_and_render(
        "{{a}} {{{{raw}}}}{{x}}{{{{/raw}}}} {{b}}",
        &["a", "b"],
        "A {{x}} B",
    );
}

#[test]
fn test_extract_variables_handles_multiple_raw_blocks() {
    assert_scan_and_render(
        "{{{{raw}}}}{{x}}{{{{/raw}}}} {{a}} {{{{raw}}}}{{y}}{{{{/raw}}}}",
        &["a"],
        "{{x}} A {{y}}",
    );
}

#[test]
fn test_extract_variables_handles_multiline_raw_block() {
    assert_scan_and_render(
        "{{{{raw}}}}\n{{x}}\n{{y}}\n{{{{/raw}}}}\n{{a}}",
        &["a"],
        "{{x}}\n{{y}}\nA",
    );
}

#[test]
fn test_extract_variables_handles_spaced_raw_delimiters() {
    assert_scan_and_render("{{{{ raw }}}}{{x}}{{{{ /raw }}}}", &[], "{{x}}");
}

#[test]
fn test_extract_variables_escaped_raw_opener_does_not_start_raw_block() {
    assert_scan_and_render(r"\{{{{raw}}}}{{a}}", &["a"], "{{{{raw}}}}A");
}

#[test]
fn test_extract_variables_raw_delimiters_in_comments_hide_nothing() {
    assert_scan_and_render(
        "{{!-- {{{{raw}}}} --}}{{a}}{{!-- {{{{/raw}}}} --}}",
        &["a"],
        "A",
    );
}

#[test]
fn test_extract_variables_returns_only_root_of_dotted_path() {
    let engine = HandlebarsTemplateEngine::new().expect("Failed to create engine");

    assert_eq!(engine.extract_variables("{{author.name}}"), vec!["author"]);
}
