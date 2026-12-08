use super::*;

#[test]
fn test_byte_offset_to_position_start() {
    let text = "hello\nworld";
    let pos = byte_offset_to_position(text, 0);
    assert_eq!(pos.line, 0);
    assert_eq!(pos.character, 0);
}

#[test]
fn test_byte_offset_to_position_same_line() {
    let text = "hello\nworld";
    let pos = byte_offset_to_position(text, 3);
    assert_eq!(pos.line, 0);
    assert_eq!(pos.character, 3);
}

#[test]
fn test_byte_offset_to_position_second_line() {
    let text = "hello\nworld";
    let pos = byte_offset_to_position(text, 6);
    assert_eq!(pos.line, 1);
    assert_eq!(pos.character, 0);
}

#[test]
fn test_byte_offset_to_position_second_line_offset() {
    let text = "hello\nworld";
    let pos = byte_offset_to_position(text, 9);
    assert_eq!(pos.line, 1);
    assert_eq!(pos.character, 3);
}

#[test]
fn test_byte_offset_to_position_end_of_text() {
    let text = "hello\nworld";
    let pos = byte_offset_to_position(text, 11);
    assert_eq!(pos.line, 1);
    assert_eq!(pos.character, 5);
}

#[test]
fn test_byte_offset_to_position_beyond_text() {
    let text = "hello";
    let pos = byte_offset_to_position(text, 100);
    assert_eq!(pos.line, 0);
    assert_eq!(pos.character, 5);
}

#[test]
fn test_byte_offset_to_position_empty_text() {
    let text = "";
    let pos = byte_offset_to_position(text, 0);
    assert_eq!(pos.line, 0);
    assert_eq!(pos.character, 0);
}

#[test]
fn test_byte_offset_to_position_multiple_lines() {
    let text = "line1\nline2\nline3";
    let pos = byte_offset_to_position(text, 12);
    assert_eq!(pos.line, 2);
    assert_eq!(pos.character, 0);
}

#[test]
fn test_byte_offset_to_position_utf16_bmp() {
    // e-acute (U+00E9) is 2 bytes in UTF-8, 1 code unit in UTF-16
    let text = "caf\u{00E9}";
    let pos = byte_offset_to_position(text, 5); // after the e-acute
    assert_eq!(pos.line, 0);
    assert_eq!(pos.character, 4);
}

#[test]
fn test_byte_offset_to_position_utf16_supplementary() {
    // U+1F600 (grinning face) is 4 bytes in UTF-8, 2 code units in UTF-16
    let text = "a\u{1F600}b";
    let pos = byte_offset_to_position(text, 5); // byte offset of 'b'
    assert_eq!(pos.line, 0);
    assert_eq!(pos.character, 3); // 'a'=1 + emoji=2
}

#[test]
fn test_validate_mjml_valid_document() {
    let text = "<mjml><mj-head /><mj-body /></mjml>";
    let diagnostics = validate_mjml(text, None);
    assert!(diagnostics.is_empty(), "valid MJML should produce no diagnostics");
}

#[test]
fn test_validate_mjml_empty_string() {
    let text = "";
    let diagnostics = validate_mjml(text, None);
    assert!(!diagnostics.is_empty(), "empty input should produce a diagnostic");
    assert_eq!(diagnostics[0].severity, Some(DiagnosticSeverity::ERROR));
    assert_eq!(diagnostics[0].message, "Missing `<mjml>` root element");
}

#[test]
fn test_validate_mjml_unknown_element_is_accepted() {
    // Non-mj-* tags are treated as valid HTML content by the scanner.
    let text = "<mjml><mj-body><mj-section><mj-column><invalid-tag /></mj-column></mj-section></mj-body></mjml>";
    let diagnostics = validate_mjml(text, None);
    let unknown: Vec<_> = diagnostics.iter().filter(|d| d.message.contains("Unknown")).collect();
    assert!(unknown.is_empty(), "non-mj-* tags should not trigger unknown tag warning");
}

#[test]
fn test_validate_mjml_unclosed_tag() {
    // Unclosed tags produce a parse error.
    let text = "<mjml><mj-body><mj-section>";
    let diagnostics = validate_mjml(text, None);
    assert!(!diagnostics.is_empty(), "unclosed tag should produce a diagnostic");
    let errors: Vec<_> = diagnostics.iter().filter(|d| d.severity == Some(DiagnosticSeverity::ERROR)).collect();
    assert!(!errors.is_empty());
    assert_eq!(diagnostics.last().unwrap().source, Some("mjml".to_string()));
}

#[test]
fn test_validate_mjml_malformed_xml() {
    let text = "<mjml><mj-body>";
    let diagnostics = validate_mjml(text, None);
    assert!(!diagnostics.is_empty(), "malformed XML should produce a diagnostic");
}

#[test]
fn test_validate_mjml_not_mjml() {
    let text = "<html><body>Hello</body></html>";
    let diagnostics = validate_mjml(text, None);
    assert!(!diagnostics.is_empty(), "non-MJML HTML should produce a diagnostic");
    assert!(
        diagnostics.iter().any(|d| d.message.contains("html")),
        "message should show the unexpected element, got: {:?}",
        diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

#[test]
fn test_validate_mjml_parser_error_has_position() {
    // Invalid XML on the second line triggers a ParserError with position info.
    let text = "<mjml>\n<<<";
    let diagnostics = validate_mjml(text, None);
    assert!(!diagnostics.is_empty(), "invalid XML should produce a diagnostic");
    let parser_diags: Vec<_> = diagnostics.iter().filter(|d| d.message.starts_with("Syntax error:")).collect();
    assert!(!parser_diags.is_empty(), "should have a syntax error diagnostic");
    assert_eq!(
        parser_diags[0].range.start.line, 1,
        "error should be on the second line, got {:?}",
        parser_diags[0].range
    );
}

#[test]
fn test_span_to_range() {
    let text = "hello\nworld\nfoo";
    let range = span_to_range(text, 6, 11);
    assert_eq!(range.start.line, 1);
    assert_eq!(range.start.character, 0);
    assert_eq!(range.end.line, 1);
    assert_eq!(range.end.character, 5);
}

#[test]
fn test_snippet_at_normal() {
    let text = "hello world";
    assert_eq!(snippet_at(text, 0, 5), "hello");
}

#[test]
fn test_snippet_at_trims_whitespace() {
    let text = "  hello  ";
    assert_eq!(snippet_at(text, 0, 9), "hello");
}

#[test]
fn test_snippet_at_truncates_long_text() {
    let text = "a".repeat(100);
    let result = snippet_at(&text, 0, 100);
    assert!(result.len() <= 63); // 57 chars + "..."
    assert!(result.ends_with("..."));
}

#[test]
fn test_snippet_at_out_of_bounds() {
    let text = "short";
    assert_eq!(snippet_at(text, 0, 100), "short");
}

#[test]
fn test_snippet_at_empty_span() {
    let text = "hello";
    assert_eq!(snippet_at(text, 3, 3), "");
}

#[test]
fn test_snippet_at_multibyte_boundary() {
    // `«` is two bytes, so byte 57 is always mid-character (#17).
    let text = "«".repeat(40);
    let result = snippet_at(&text, 0, text.len());
    assert_eq!(result, format!("{}...", "«".repeat(28)));
}

#[test]
fn test_snippet_at_multibyte_under_limit() {
    let text = "é".repeat(20);
    assert_eq!(snippet_at(&text, 0, text.len()), text);
}

#[test]
fn test_guard_panic_returns_fallback() {
    let value = guard_panic("test", || 7, || -> i32 { panic!("boom") });
    assert_eq!(value, 7);
}

#[test]
fn test_guard_panic_passes_value_through() {
    let value = guard_panic("test", || 0, || 42);
    assert_eq!(value, 42);
}

#[test]
fn test_validate_mjml_multibyte_error_snippet() {
    let text = format!(
        "<mjml><mj-body><mj-section><mj-column><mj-social>Hi {}</mj-social></mj-column></mj-section></mj-body></mjml>",
        "“quoted” ".repeat(10)
    );
    let diagnostics = validate_mjml(&text, None);
    assert!(
        diagnostics.iter().any(|d| d.message.contains("Unexpected content")),
        "expected an mrml diagnostic, got: {:?}",
        diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

#[test]
fn test_error_message_unexpected_element_shows_tag() {
    // <html> is not a valid MJML root element, mrml reports UnexpectedElement
    let text = "<html><body>Hello</body></html>";
    let diagnostics = validate_mjml(text, None);
    assert!(!diagnostics.is_empty());
    // The message should contain the offending text, not just byte offsets
    assert!(
        diagnostics.iter().any(|d| !d.message.contains("at position")),
        "message should not contain raw byte offsets"
    );
}

#[test]
fn test_error_message_no_root_node() {
    let text = "";
    let diagnostics = validate_mjml(text, None);
    assert!(!diagnostics.is_empty());
    assert_eq!(diagnostics[0].message, "Missing `<mjml>` root element");
}

#[test]
fn test_error_message_end_of_stream() {
    let text = "<mjml><mj-body>";
    let diagnostics = validate_mjml(text, None);
    assert!(!diagnostics.is_empty());
    assert!(
        diagnostics.iter().any(|d|
            d.message.contains("unclosed tags") || d.message.contains("Unexpected")
        ),
        "should mention unclosed tags, got: {:?}",
        diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

#[test]
fn test_find_parent_tag_simple() {
    let text = "<mj-image src=\"x\">some text";
    assert_eq!(find_parent_tag(text, 18), Some("mj-image".to_string()));
}

#[test]
fn test_find_parent_tag_skips_closing_tag() {
    let text = "<mj-section></mj-section><mj-image>text";
    assert_eq!(find_parent_tag(text, 34), Some("mj-image".to_string()));
}

#[test]
fn test_find_parent_tag_skips_comment() {
    let text = "<mj-column><!-- comment --><mj-image>text";
    assert_eq!(find_parent_tag(text, 36), Some("mj-image".to_string()));
}

#[test]
fn test_find_parent_tag_none_when_no_tag() {
    let text = "just plain text";
    assert_eq!(find_parent_tag(text, 5), None);
}

#[test]
fn test_error_message_unexpected_token_shows_parent() {
    // mj-image should not contain text children — mrml reports UnexpectedToken
    let text = "<mjml><mj-body><mj-section><mj-column><mj-image src=\"x\">bad text</mj-image></mj-column></mj-section></mj-body></mjml>";
    let diagnostics = validate_mjml(text, None);
    assert!(!diagnostics.is_empty());
    assert!(
        diagnostics.iter().any(|d| d.message.contains("mj-image")),
        "message should mention the parent element, got: {:?}",
        diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

// --- Integration tests for scanner-based validation ---

#[test]
fn test_validate_mjml_nesting_error() {
    let text = "<mjml><mj-body><mj-section><mj-text>Bad</mj-text></mj-section></mj-body></mjml>";
    let diagnostics = validate_mjml(text, None);
    let nesting: Vec<_> = diagnostics.iter().filter(|d| d.message.contains("must be inside")).collect();
    assert!(!nesting.is_empty(), "should catch nesting violation, got: {:?}", diagnostics);
    assert_eq!(nesting[0].severity, Some(DiagnosticSeverity::ERROR));
}

#[test]
fn test_validate_mjml_missing_required_attr() {
    let text = "<mjml><mj-body><mj-section><mj-column><mj-image alt=\"x\" /></mj-column></mj-section></mj-body></mjml>";
    let diagnostics = validate_mjml(text, None);
    let missing: Vec<_> = diagnostics.iter().filter(|d| d.message.contains("src")).collect();
    assert!(!missing.is_empty(), "should warn about missing src");
    assert_eq!(missing[0].severity, Some(DiagnosticSeverity::WARNING));
}

#[test]
fn test_validate_mjml_unknown_tag_warning() {
    let text = "<mjml><mj-body><mj-section><mj-column><mj-seciton /></mj-column></mj-section></mj-body></mjml>";
    let diagnostics = validate_mjml(text, None);
    let unknown: Vec<_> = diagnostics.iter().filter(|d| d.message.contains("Unknown")).collect();
    assert!(!unknown.is_empty(), "should warn about unknown mj-* tag");
    assert!(unknown[0].message.contains("mj-section"), "should suggest correction");
}

#[test]
fn test_validate_mjml_duplicate_body() {
    let text = "<mjml><mj-body></mj-body><mj-body></mj-body></mjml>";
    let diagnostics = validate_mjml(text, None);
    let dups: Vec<_> = diagnostics.iter().filter(|d| d.message.contains("Duplicate")).collect();
    assert!(!dups.is_empty(), "should catch duplicate mj-body");
}

#[test]
fn test_validate_mjml_multiple_errors_reported() {
    // Two nesting violations — both should be reported
    let text = "<mjml><mj-body><mj-section><mj-text>A</mj-text><mj-image src=\"x\" /></mj-section></mj-body></mjml>";
    let diagnostics = validate_mjml(text, None);
    let nesting: Vec<_> = diagnostics.iter().filter(|d| d.message.contains("must be inside")).collect();
    assert!(nesting.len() >= 2, "should report all nesting errors, got {}", nesting.len());
}

#[test]
fn test_validate_mjml_partial_is_clean() {
    // An mj-include partial has no <mjml> root; neither the nesting rule nor mrml
    // should complain about it (#19).
    let text = "<mj-section><mj-column><mj-text>x</mj-text></mj-column></mj-section>";
    let diagnostics = validate_mjml(text, None);
    assert!(
        diagnostics.is_empty(),
        "partial should have no diagnostics, got: {:?}",
        diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

#[test]
fn test_validate_mjml_rootless_body_still_reports_missing_root() {
    let text = "<mj-body><mj-section></mj-section></mj-body>";
    let diagnostics = validate_mjml(text, None);
    assert!(
        diagnostics.iter().any(|d| d.message.contains("root")),
        "a forgotten <mjml> wrapper is still an error, got: {:?}",
        diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// Creates a unique scratch directory for an include test and returns its path.
fn include_test_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("mjml-lsp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("partials")).expect("create test dir");
    dir
}

#[test]
fn test_include_resolves_relative_to_document() {
    let dir = include_test_dir("include-ok");
    std::fs::write(
        dir.join("partials/body.mjml"),
        "<mj-section><mj-column><mj-text>hi</mj-text></mj-column></mj-section>",
    )
    .expect("write partial");
    let text = "<mjml><mj-body><mj-include path=\"./partials/body.mjml\" /></mj-body></mjml>";
    let diagnostics = validate_mjml(text, Some(&dir));
    assert!(
        diagnostics.is_empty(),
        "include next to the document should resolve, got: {:?}",
        diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_include_missing_file_still_errors() {
    let dir = include_test_dir("include-missing");
    let text = "<mjml><mj-body><mj-include path=\"./partials/nope.mjml\" /></mj-body></mjml>";
    let diagnostics = validate_mjml(text, Some(&dir));
    assert!(
        diagnostics.iter().any(|d| d.message.contains("Failed to load include")),
        "a missing partial is still reported, got: {:?}",
        diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_include_without_base_dir_reports_unresolved() {
    // No document location (non-file URI): includes cannot be resolved, as before.
    let text = "<mjml><mj-body><mj-include path=\"./partials/body.mjml\" /></mj-body></mjml>";
    let diagnostics = validate_mjml(text, None);
    assert!(diagnostics.iter().any(|d| d.message.contains("Failed to load include")));
}

#[test]
fn test_document_dir_from_file_uri() {
    let uri: Uri = "file:///Users/me/My%20Emails/newsletter.mjml".parse().unwrap();
    assert_eq!(
        document_dir(&uri),
        Some(std::path::PathBuf::from("/Users/me/My Emails"))
    );
}

#[test]
fn test_document_dir_from_untitled_uri_is_none() {
    let uri: Uri = "untitled:Untitled-1".parse().unwrap();
    assert_eq!(document_dir(&uri), None);
}

#[test]
fn test_validate_mjml_inline_style_not_reported() {
    // `inline="inline"` is valid MJML; the LSP never renders, so mrml's
    // "inlining not supported in this build" warning is noise here.
    let text = "<mjml><mj-head><mj-style inline=\"inline\">.a { color: red; }</mj-style></mj-head><mj-body></mj-body></mjml>";
    let diagnostics = validate_mjml(text, None);
    assert!(
        diagnostics.is_empty(),
        "inline styles should not produce a diagnostic, got: {:?}",
        diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

#[test]
fn test_validate_mjml_valid_document_still_clean() {
    let text = "<mjml><mj-head><mj-title>Hi</mj-title></mj-head><mj-body><mj-section><mj-column><mj-text>Hello</mj-text></mj-column></mj-section></mj-body></mjml>";
    let diagnostics = validate_mjml(text, None);
    assert!(diagnostics.is_empty(), "valid document should have no diagnostics, got: {:?}", diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>());
}

// --- mrml 7 pass: readable warnings, quick fixes, include anchoring ---

const BODY_OPEN: &str = "<mjml><mj-body><mj-section><mj-column>";
const BODY_CLOSE: &str = "</mj-column></mj-section></mj-body></mjml>";

fn messages(diagnostics: &[Diagnostic]) -> Vec<&str> {
    diagnostics.iter().map(|d| d.message.as_str()).collect()
}

fn code_of(diagnostic: &Diagnostic) -> Option<&str> {
    match diagnostic.code.as_ref()? {
        lsp_types::NumberOrString::String(code) => Some(code),
        lsp_types::NumberOrString::Number(_) => None,
    }
}

/// The range of the `nth` (0-based) occurrence of `needle` in `text`.
fn range_of(text: &str, needle: &str, nth: usize) -> Range {
    let (start, _) = text.match_indices(needle).nth(nth).expect("needle is in text");
    span_to_range(text, start, start + needle.len())
}

/// Applies the quick fix carried by `diagnostic` to `text`.
fn apply_fix(text: &str, diagnostic: &Diagnostic) -> String {
    let fix: code_action::DiagnosticFix =
        serde_json::from_value(diagnostic.data.clone().expect("diagnostic carries a fix"))
            .expect("fix payload");
    assert_eq!(fix.title, "Remove duplicate attribute");
    assert_eq!(fix.edits.len(), 1);
    let edit = &fix.edits[0];
    let start = position_to_offset(text, edit.range.start);
    let end = position_to_offset(text, edit.range.end);
    format!("{}{}{}", &text[..start], edit.new_text, &text[end..])
}

fn write_partial(dir: &std::path::Path, name: &str, content: &str) {
    std::fs::write(dir.join("partials").join(name), content).expect("write partial");
}

const DUP_PARTIAL: &str =
    "<mj-section><mj-column><mj-text align=\"left\" align=\"right\">hi</mj-text></mj-column></mj-section>";

#[test]
fn test_duplicate_attribute_is_readable_warning() {
    let text = format!(
        "{BODY_OPEN}<mj-text font-size=\"12px\" font-size=\"20px\">hi</mj-text>{BODY_CLOSE}"
    );
    let diagnostics = validate_mjml(&text, None);
    assert_eq!(diagnostics.len(), 1, "got: {:?}", messages(&diagnostics));
    let d = &diagnostics[0];
    assert_eq!(d.severity, Some(DiagnosticSeverity::WARNING));
    assert_eq!(code_of(d), Some("duplicate-attribute"));
    assert_eq!(
        d.message,
        "Duplicate attribute `font-size` on `<mj-text>` — the first value is used and this one is ignored"
    );
    assert_eq!(d.range, range_of(&text, "font-size=\"20px\"", 0));
    assert_eq!(d.tags, Some(vec![lsp_types::DiagnosticTag::UNNECESSARY]));
}

#[test]
fn test_duplicate_attribute_fix_removes_second_occurrence() {
    let text = format!(
        "{BODY_OPEN}<mj-text font-size=\"12px\" font-size=\"20px\">hi</mj-text>{BODY_CLOSE}"
    );
    let diagnostics = validate_mjml(&text, None);
    assert_eq!(
        apply_fix(&text, &diagnostics[0]),
        format!("{BODY_OPEN}<mj-text font-size=\"12px\">hi</mj-text>{BODY_CLOSE}")
    );
}

#[test]
fn test_duplicate_attribute_fix_after_multibyte_text() {
    let text = format!(
        "{BODY_OPEN}<mj-text>«é😀»</mj-text><mj-text css-class=\"é\" align=\"left\" align=\"right\">hi</mj-text>{BODY_CLOSE}"
    );
    let diagnostics = validate_mjml(&text, None);
    assert_eq!(diagnostics.len(), 1, "got: {:?}", messages(&diagnostics));
    let before = &text[..text.find("align=\"right\"").unwrap()];
    let utf16_units = before.encode_utf16().count();
    assert_eq!(diagnostics[0].range.start.character as usize, utf16_units);
    assert_eq!(
        apply_fix(&text, &diagnostics[0]),
        format!(
            "{BODY_OPEN}<mj-text>«é😀»</mj-text><mj-text css-class=\"é\" align=\"left\">hi</mj-text>{BODY_CLOSE}"
        )
    );
}

#[test]
fn test_duplicate_attribute_fix_removes_own_line() {
    let text = format!(
        "{BODY_OPEN}<mj-text\r\n    align=\"left\"\r\n    align=\"right\"\r\n>hi</mj-text>{BODY_CLOSE}"
    );
    let diagnostics = validate_mjml(&text, None);
    assert_eq!(diagnostics.len(), 1, "got: {:?}", messages(&diagnostics));
    assert_eq!(
        apply_fix(&text, &diagnostics[0]),
        format!("{BODY_OPEN}<mj-text\r\n    align=\"left\"\r\n>hi</mj-text>{BODY_CLOSE}")
    );
}

#[test]
fn test_duplicate_attribute_reported_for_each_extra_occurrence() {
    let text = format!("{BODY_OPEN}<mj-text a=\"1\" a=\"2\" a=\"3\">hi</mj-text>{BODY_CLOSE}");
    let diagnostics = validate_mjml(&text, None);
    assert_eq!(diagnostics.len(), 2, "got: {:?}", messages(&diagnostics));
    assert_eq!(diagnostics[0].range, range_of(&text, "a=\"2\"", 0));
    assert_eq!(diagnostics[1].range, range_of(&text, "a=\"3\"", 0));
    assert_eq!(
        apply_fix(&text, &diagnostics[1]),
        format!("{BODY_OPEN}<mj-text a=\"1\" a=\"2\">hi</mj-text>{BODY_CLOSE}")
    );
}

#[test]
fn test_unexpected_attribute_is_readable() {
    let text = "<mjml foo=\"bar\"><mj-body></mj-body></mjml>";
    let diagnostics = validate_mjml(text, None);
    assert_eq!(diagnostics.len(), 1, "got: {:?}", messages(&diagnostics));
    assert_eq!(diagnostics[0].message, "Unexpected attribute `foo` on `<mjml>`");
    assert_eq!(code_of(&diagnostics[0]), Some("unexpected-attribute"));
    assert_eq!(diagnostics[0].range, range_of(text, "foo=\"bar\"", 0));
    assert_eq!(diagnostics[0].data, None);
}

#[test]
fn test_non_mj_element_under_mjml_warns() {
    let text = "<mjml><div>hi</div><mj-body></mj-body></mjml>";
    let diagnostics = validate_mjml(text, None);
    assert_eq!(diagnostics.len(), 1, "got: {:?}", messages(&diagnostics));
    let d = &diagnostics[0];
    assert_eq!(d.severity, Some(DiagnosticSeverity::WARNING));
    assert_eq!(code_of(d), Some("unexpected-element"));
    assert_eq!(
        d.message,
        "Unexpected element `<div>` inside `<mjml>` — only `<mj-head>`, `<mj-body>` and `<mj-include>` are allowed here, so it is ignored"
    );
    assert_eq!(d.range, range_of(text, "<div>", 0));
}

#[test]
fn test_misplaced_mj_element_under_mjml_reported_once() {
    let text = "<mjml><mj-style>.a{}</mj-style><mj-body></mj-body></mjml>";
    let diagnostics = validate_mjml(text, None);
    assert_eq!(
        messages(&diagnostics),
        vec!["<mj-style> must be inside <mj-head>, but found inside <mjml>"]
    );
}

#[test]
fn test_unknown_mj_element_under_mjml_reported_once() {
    let text = "<mjml><mj-foo /><mj-body /></mjml>";
    let diagnostics = validate_mjml(text, None);
    assert_eq!(diagnostics.len(), 1, "got: {:?}", messages(&diagnostics));
    assert!(diagnostics[0].message.starts_with("Unknown MJML element <mj-foo>"));
}

#[test]
fn test_html_attributes_not_reported() {
    // Official MJML that mrml has no element for (it fails with UnexpectedElement).
    let text = "<mjml><mj-head><mj-html-attributes><mj-selector path=\".x\"><mj-html-attribute name=\"data-id\">42</mj-html-attribute></mj-selector></mj-html-attributes></mj-head><mj-body></mj-body></mjml>";
    let diagnostics = validate_mjml(text, None);
    assert!(diagnostics.is_empty(), "got: {:?}", messages(&diagnostics));
}

#[test]
fn test_html_attributes_in_included_head_not_reported() {
    let dir = include_test_dir("include-html-attributes");
    write_partial(
        &dir,
        "attrs.mjml",
        "<mj-html-attributes><mj-selector path=\".x\"><mj-html-attribute name=\"a\">1</mj-html-attribute></mj-selector></mj-html-attributes>",
    );
    let text = "<mjml><mj-head><mj-include path=\"./partials/attrs.mjml\" /></mj-head><mj-body></mj-body></mjml>";
    let diagnostics = validate_mjml(text, Some(&dir));
    assert!(diagnostics.is_empty(), "got: {:?}", messages(&diagnostics));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_other_unexpected_head_element_still_errors() {
    let text = "<mjml><mj-head><mj-text>x</mj-text></mj-head><mj-body></mj-body></mjml>";
    let diagnostics = validate_mjml(text, None);
    assert!(
        diagnostics
            .iter()
            .any(|d| d.message.starts_with("Unexpected element `mj-text` inside `<mj-head>`")),
        "got: {:?}",
        messages(&diagnostics)
    );
}

#[test]
fn test_include_warning_anchored_on_include_tag() {
    let dir = include_test_dir("include-warning");
    write_partial(&dir, "dup.mjml", DUP_PARTIAL);
    let text = "<mjml>\n<mj-body>\n<mj-include path=\"./partials/dup.mjml\" />\n</mj-body></mjml>";
    let diagnostics = validate_mjml(text, Some(&dir));
    assert_eq!(diagnostics.len(), 1, "got: {:?}", messages(&diagnostics));
    let d = &diagnostics[0];
    assert_eq!(d.range, range_of(text, "<mj-include path=\"./partials/dup.mjml\" />", 0));
    assert_eq!(
        d.message,
        "In included file `./partials/dup.mjml`: duplicate attribute `align` — the first value is used"
    );
    assert_eq!(d.severity, Some(DiagnosticSeverity::WARNING));
    assert_eq!(code_of(d), Some("duplicate-attribute"));
    assert_eq!(d.data, None, "a fix cannot edit another file");
    assert_eq!(d.tags, None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_include_error_anchored_on_include_tag() {
    let dir = include_test_dir("include-error");
    write_partial(
        &dir,
        "bad.mjml",
        "<mj-section><mj-column><mj-image src=\"x\">bad</mj-image></mj-column></mj-section>",
    );
    let text = "<mjml>\n<mj-body>\n<mj-include path=\"./partials/bad.mjml\" />\n</mj-body></mjml>";
    let diagnostics = validate_mjml(text, Some(&dir));
    assert_eq!(diagnostics.len(), 1, "got: {:?}", messages(&diagnostics));
    let d = &diagnostics[0];
    assert_eq!(d.severity, Some(DiagnosticSeverity::ERROR));
    assert_eq!(d.range, range_of(text, "<mj-include path=\"./partials/bad.mjml\" />", 0));
    assert_eq!(d.message, "In included file `./partials/bad.mjml`: unexpected content");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_include_same_path_twice_reports_on_each_tag() {
    let dir = include_test_dir("include-twice");
    write_partial(&dir, "dup.mjml", DUP_PARTIAL);
    let include = "<mj-include path=\"./partials/dup.mjml\" />";
    let text = format!("<mjml><mj-body>{include}\n{include}</mj-body></mjml>");
    let diagnostics = validate_mjml(&text, Some(&dir));
    assert_eq!(diagnostics.len(), 2, "got: {:?}", messages(&diagnostics));
    assert_eq!(diagnostics[0].range, range_of(&text, include, 0));
    assert_eq!(diagnostics[1].range, range_of(&text, include, 1));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_include_error_lands_on_the_failing_include() {
    // The same partial is fine in the body but its second inclusion never happens
    // because a different one fails first: the error names the failing file.
    let dir = include_test_dir("include-second-fails");
    write_partial(&dir, "ok.mjml", "<mj-section><mj-column></mj-column></mj-section>");
    write_partial(
        &dir,
        "bad.mjml",
        "<mj-section><mj-column><mj-image src=\"x\">bad</mj-image></mj-column></mj-section>",
    );
    let ok = "<mj-include path=\"./partials/ok.mjml\" />";
    let bad = "<mj-include path=\"./partials/bad.mjml\" />";
    let text = format!("<mjml><mj-body>{ok}{bad}{ok}{bad}</mj-body></mjml>");
    let diagnostics = validate_mjml(&text, Some(&dir));
    assert_eq!(diagnostics.len(), 1, "got: {:?}", messages(&diagnostics));
    assert_eq!(diagnostics[0].range, range_of(&text, bad, 0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_nested_include_anchors_on_sole_root_include() {
    let dir = include_test_dir("include-nested");
    write_partial(&dir, "dup.mjml", DUP_PARTIAL);
    write_partial(
        &dir,
        "outer.mjml",
        "<mj-wrapper><mj-include path=\"./partials/dup.mjml\" /></mj-wrapper>",
    );
    let include = "<mj-include path=\"./partials/outer.mjml\" />";
    let text = format!("<mjml><mj-body>{include}</mj-body></mjml>");
    let diagnostics = validate_mjml(&text, Some(&dir));
    assert_eq!(diagnostics.len(), 1, "got: {:?}", messages(&diagnostics));
    assert_eq!(diagnostics[0].range, range_of(&text, include, 0));
    assert!(
        diagnostics[0].message.starts_with("In included file `./partials/dup.mjml`: duplicate attribute"),
        "got: {}",
        diagnostics[0].message
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_nested_include_with_several_root_includes_falls_back_to_start() {
    let dir = include_test_dir("include-nested-many");
    write_partial(&dir, "dup.mjml", DUP_PARTIAL);
    write_partial(&dir, "ok.mjml", "<mj-section><mj-column></mj-column></mj-section>");
    write_partial(
        &dir,
        "outer.mjml",
        "<mj-wrapper><mj-include path=\"./partials/dup.mjml\" /></mj-wrapper>",
    );
    let text = "<mjml><mj-body><mj-include path=\"./partials/ok.mjml\" /><mj-include path=\"./partials/outer.mjml\" /></mj-body></mjml>";
    let diagnostics = validate_mjml(text, Some(&dir));
    assert_eq!(diagnostics.len(), 1, "got: {:?}", messages(&diagnostics));
    assert_eq!(diagnostics[0].range, Range::new(Position::new(0, 0), Position::new(0, 0)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_missing_include_inside_partial() {
    let dir = include_test_dir("include-nested-missing");
    write_partial(
        &dir,
        "outer.mjml",
        "<mj-wrapper><mj-include path=\"./partials/nope.mjml\" /></mj-wrapper>",
    );
    let include = "<mj-include path=\"./partials/outer.mjml\" />";
    let text = format!("<mjml><mj-body>{include}</mj-body></mjml>");
    let diagnostics = validate_mjml(&text, Some(&dir));
    assert_eq!(diagnostics.len(), 1, "got: {:?}", messages(&diagnostics));
    assert_eq!(diagnostics[0].range, range_of(&text, include, 0));
    assert!(
        diagnostics[0].message.starts_with(
            "In included file `./partials/outer.mjml`: failed to load include `./partials/nope.mjml`: "
        ),
        "got: {}",
        diagnostics[0].message
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_missing_include_covers_whole_tag_and_names_path_once() {
    let dir = include_test_dir("include-missing-range");
    let include = "<mj-include path=\"./partials/nope.mjml\" />";
    let text = format!("<mjml><mj-body>{include}</mj-body></mjml>");
    let diagnostics = validate_mjml(&text, Some(&dir));
    assert_eq!(diagnostics.len(), 1, "got: {:?}", messages(&diagnostics));
    assert_eq!(diagnostics[0].range, range_of(&text, include, 0));
    assert_eq!(diagnostics[0].message.matches("nope.mjml").count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_include_inside_mj_attributes() {
    let dir = include_test_dir("include-in-attributes");
    write_partial(&dir, "all.mjml", "<mj-all color=\"red\" color=\"blue\" />");
    let include = "<mj-include path=\"./partials/all.mjml\" />";
    let text = format!(
        "<mjml><mj-head><mj-attributes>{include}</mj-attributes></mj-head><mj-body></mj-body></mjml>"
    );
    let diagnostics = validate_mjml(&text, Some(&dir));
    assert_eq!(
        messages(&diagnostics),
        vec!["In included file `./partials/all.mjml`: duplicate attribute `color` — the first value is used"]
    );
    assert_eq!(diagnostics[0].range, range_of(&text, include, 0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_include_origin_warning_not_deduplicated_against_root_lint() {
    // The misplaced <mj-style> lint starts at byte 6 of the root document. The
    // partial's warning span is relative to the partial and must not be compared.
    let dir = include_test_dir("include-offset-collision");
    write_partial(&dir, "child.mjml", "<mj-raw></mj-raw><div>stray</div>");
    let text = "<mjml><mj-style>.a{}</mj-style><mj-include path=\"./partials/child.mjml\" /><mj-body></mj-body></mjml>";
    let diagnostics = validate_mjml(text, Some(&dir));
    assert!(
        diagnostics
            .iter()
            .any(|d| d.message.starts_with("In included file `./partials/child.mjml`: unexpected element")),
        "got: {:?}",
        messages(&diagnostics)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_css_inline_include_is_clean() {
    let dir = include_test_dir("include-css-inline");
    write_partial(&dir, "head.css", ".a { color: red; }");
    let text = "<mjml><mj-head><mj-include path=\"./partials/head.css\" type=\"css\" css-inline=\"inline\" /></mj-head><mj-body></mj-body></mjml>";
    let diagnostics = validate_mjml(text, Some(&dir));
    assert!(diagnostics.is_empty(), "got: {:?}", messages(&diagnostics));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_unsupported_include_kind_is_warning() {
    let dir = include_test_dir("include-html-head");
    write_partial(&dir, "head.html", "<style>.a{}</style>");
    let include = "<mj-include path=\"./partials/head.html\" type=\"html\" />";
    let text = format!("<mjml><mj-head>{include}</mj-head><mj-body></mj-body></mjml>");
    let diagnostics = validate_mjml(&text, Some(&dir));
    assert_eq!(diagnostics.len(), 1, "got: {:?}", messages(&diagnostics));
    let d = &diagnostics[0];
    assert_eq!(d.severity, Some(DiagnosticSeverity::WARNING));
    assert_eq!(code_of(d), Some("unsupported-include-kind"));
    assert_eq!(d.range, range_of(&text, include, 0));
    assert_eq!(
        d.message,
        "mrml cannot validate `<mj-include type=\"html\">` here — structural checks stop at this include"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_include_cycle_reports_depth_limit() {
    let dir = include_test_dir("include-cycle");
    write_partial(
        &dir,
        "loop.mjml",
        "<mj-wrapper><mj-include path=\"./partials/loop.mjml\" /></mj-wrapper>",
    );
    let include = "<mj-include path=\"./partials/loop.mjml\" />";
    let text = format!("<mjml><mj-body>{include}</mj-body></mjml>");
    let diagnostics = validate_mjml(&text, Some(&dir));
    assert_eq!(diagnostics.len(), 1, "got: {:?}", messages(&diagnostics));
    let d = &diagnostics[0];
    assert_eq!(d.severity, Some(DiagnosticSeverity::ERROR));
    assert_eq!(d.range, range_of(&text, include, 0));
    assert_eq!(
        d.message,
        "Includes or elements are nested too deeply while loading `./partials/loop.mjml` — check for an `mj-include` cycle (limits: 8 chained includes, 64 nested elements)"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_element_depth_limit_reported() {
    let text = format!(
        "{BODY_OPEN}<mj-text>{}x{}</mj-text>{BODY_CLOSE}",
        "<div>".repeat(70),
        "</div>".repeat(70)
    );
    let diagnostics = validate_mjml(&text, None);
    assert_eq!(
        messages(&diagnostics),
        vec!["Elements are nested too deeply — structural validation stops at 64 nested elements"]
    );
    assert_eq!(diagnostics[0].range, Range::new(Position::new(0, 0), Position::new(0, 0)));
}

#[test]
fn test_mrml_missing_attribute_not_reported_twice() {
    let text = "<mjml><mj-head><mj-attributes><mj-class color=\"red\" /></mj-attributes></mj-head><mj-body></mj-body></mjml>";
    let diagnostics = validate_mjml(text, None);
    assert_eq!(
        messages(&diagnostics),
        vec!["<mj-class> is missing required attribute \"name\""]
    );
}

#[test]
fn test_mrml_missing_include_path_not_reported_twice() {
    let text = "<mjml><mj-body><mj-include /></mj-body></mjml>";
    let diagnostics = validate_mjml(text, None);
    assert_eq!(
        messages(&diagnostics),
        vec!["<mj-include> is missing required attribute \"path\""]
    );
}

#[test]
fn test_root_level_include_is_clean() {
    let dir = include_test_dir("include-root-level");
    write_partial(&dir, "head.mjml", "<mj-head><mj-title>Hi</mj-title></mj-head>");
    let text = "<mjml><mj-include path=\"./partials/head.mjml\" /><mj-body></mj-body></mjml>";
    let diagnostics = validate_mjml(text, Some(&dir));
    assert!(diagnostics.is_empty(), "got: {:?}", messages(&diagnostics));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_rules_attributes_are_known_to_mrml() {
    // For the tags whose attributes mrml checks strictly, every attribute the
    // completion table offers must be accepted by mrml without a warning.
    let cases = [
        ("mjml", "<mjml @ATTRS@><mj-body></mj-body></mjml>"),
        ("mj-font", "<mjml><mj-head><mj-font @ATTRS@ /></mj-head><mj-body></mj-body></mjml>"),
        ("mj-breakpoint", "<mjml><mj-head><mj-breakpoint @ATTRS@ /></mj-head><mj-body></mj-body></mjml>"),
        ("mj-style", "<mjml><mj-head><mj-style @ATTRS@>.a{}</mj-style></mj-head><mj-body></mj-body></mjml>"),
    ];
    for (tag, template) in cases {
        let attrs: Vec<String> = rules::component(tag)
            .expect("known tag")
            .attributes
            .iter()
            .map(|attr| {
                let value = match attr.ty {
                    rules::AttrType::Enum(values) => values[0],
                    rules::AttrType::Measure => "480px",
                    _ => "x",
                };
                format!("{}=\"{value}\"", attr.name)
            })
            .collect();
        let text = template.replace("@ATTRS@", &attrs.join(" "));
        let diagnostics = validate_mjml(&text, None);
        assert!(
            !diagnostics.iter().any(|d| d.message.starts_with("Unexpected attribute")),
            "{tag}: {:?}",
            messages(&diagnostics)
        );
    }
}
