//! Pass 2 of validation: run the document through mrml and turn its warnings
//! and errors into LSP diagnostics.
//!
//! mrml reports byte spans. Spans from the open document are mapped onto its
//! text. Spans from an `mj-include`d file point into that file, so those
//! findings are anchored on the `<mj-include>` tag that pulled the file in.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use lsp_types::{Diagnostic, DiagnosticSeverity, DiagnosticTag, NumberOrString, Position, Range};
use mrml::prelude::parser::loader::{IncludeLoader, IncludeLoaderError};
use mrml::prelude::parser::{Error, Origin, ParserOptions, Span, Warning, WarningKind};

use crate::code_action::{DiagnosticFix, FixEdit};
use crate::scanner::TagInfo;
use crate::validate::{LintDiagnostic, Rule};
use crate::{find_parent_tag, snippet_at, span_to_range};

/// Official MJML that mrml has no element for; its "unexpected element" error
/// on this tag is a limitation of mrml, not a problem in the document.
const HTML_ATTRIBUTES: &str = "mj-html-attributes";

/// Everything the mrml pass needs to know about the open document.
pub struct PassInput<'a> {
    pub text: &'a str,
    /// Opening tags found by the scanner, used to name and widen mrml's spans.
    pub tags: &'a [TagInfo],
    /// The document's directory, used to resolve `mj-include` paths.
    pub base_dir: Option<&'a Path>,
    /// Pass-1 lints, so the same problem is not reported twice.
    pub lints: &'a [LintDiagnostic],
}

/// One file handed to mrml by the include loader.
#[derive(Debug)]
struct Load {
    path: String,
    content: String,
}

type LoadLog = Rc<RefCell<Vec<Load>>>;

/// Resolves `mj-include` paths relative to the including document's directory,
/// mirroring how the MJML CLI resolves them, and records what it loaded so
/// spans that point into an included file can be read back.
#[derive(Debug)]
struct DocumentIncludeLoader {
    base_dir: PathBuf,
    log: LoadLog,
}

impl IncludeLoader for DocumentIncludeLoader {
    fn resolve(&self, path: &str) -> Result<String, IncludeLoaderError> {
        let content = std::fs::read_to_string(self.base_dir.join(path))
            .map_err(|err| IncludeLoaderError::new(path, err.kind()))?;
        self.log.borrow_mut().push(Load {
            path: path.to_string(),
            content: content.clone(),
        });
        Ok(content)
    }
}

/// A diagnostic in the making.
struct Finding {
    range: Range,
    message: String,
    severity: DiagnosticSeverity,
    code: Option<&'static str>,
    fix: Option<DiagnosticFix>,
    unnecessary: bool,
}

impl Finding {
    const fn new(range: Range, message: String, severity: DiagnosticSeverity) -> Self {
        Self {
            range,
            message,
            severity,
            code: None,
            fix: None,
            unnecessary: false,
        }
    }

    const fn error(range: Range, message: String) -> Self {
        Self::new(range, message, DiagnosticSeverity::ERROR)
    }

    const fn warning(range: Range, message: String, code: &'static str) -> Self {
        let mut finding = Self::new(range, message, DiagnosticSeverity::WARNING);
        finding.code = Some(code);
        finding
    }

    fn into_diagnostic(self) -> Diagnostic {
        Diagnostic {
            range: self.range,
            severity: Some(self.severity),
            code: self
                .code
                .map(|code| NumberOrString::String(code.to_string())),
            code_description: None,
            source: Some("mjml".to_string()),
            message: self.message,
            related_information: None,
            tags: self.unnecessary.then(|| vec![DiagnosticTag::UNNECESSARY]),
            data: self.fix.and_then(|fix| serde_json::to_value(fix).ok()),
        }
    }
}

/// Parses the document with mrml and returns its warnings, or its first error,
/// as diagnostics.
pub fn run(input: &PassInput<'_>) -> Vec<Diagnostic> {
    let log = LoadLog::default();
    let parsed = input.base_dir.map_or_else(
        || mrml::parse(input.text),
        |dir| {
            let options = ParserOptions {
                include_loader: Box::new(DocumentIncludeLoader {
                    base_dir: dir.to_path_buf(),
                    log: Rc::clone(&log),
                }),
            };
            mrml::parse_with_options(input.text, &options)
        },
    );
    let loads = log.borrow();

    let mut findings: Vec<Finding> = Vec::new();
    match parsed {
        Ok(output) => {
            for warning in &output.warnings {
                findings.extend(warning_findings(input, &loads, warning));
            }
        }
        Err(err) => findings.extend(error_finding(input, &loads, &err)),
    }

    // A partial included twice reports each of its problems twice.
    let mut unique: Vec<Finding> = Vec::new();
    for finding in findings {
        if !unique
            .iter()
            .any(|seen| seen.range == finding.range && seen.message == finding.message)
        {
            unique.push(finding);
        }
    }
    unique.into_iter().map(Finding::into_diagnostic).collect()
}

// ---------------------------------------------------------------------------
// Warnings
// ---------------------------------------------------------------------------

fn warning_findings(input: &PassInput<'_>, loads: &[Load], warning: &Warning) -> Vec<Finding> {
    match &warning.origin {
        Origin::Root => root_warning_finding(input, warning).into_iter().collect(),
        Origin::Include { path } => include_warning_findings(input, loads, path, warning),
    }
}

fn root_warning_finding(input: &PassInput<'_>, warning: &Warning) -> Option<Finding> {
    let text = input.text;
    let span = warning.span;
    let code = warning.kind.as_str();
    match warning.kind {
        // `inline="inline"` is valid MJML; whether this build can inline CSS
        // only matters when rendering, which the LSP never does.
        WarningKind::InlineStyleUnsupported => None,
        WarningKind::UnexpectedAttribute => {
            let (name, tag) = attribute_names(input, span);
            // Official MJML that mrml does not know about.
            if name == "css-inline" && tag.as_deref() == Some("mj-include") {
                return None;
            }
            let message = format!("Unexpected attribute `{name}`{}", on_tag(tag.as_deref()));
            Some(Finding::warning(
                span_to_range(text, span.start, span.end),
                message,
                code,
            ))
        }
        WarningKind::DuplicateAttribute => {
            let (name, tag) = attribute_names(input, span);
            let message = format!(
                "Duplicate attribute `{name}`{} — the first value is used and this one is ignored",
                on_tag(tag.as_deref())
            );
            let mut finding =
                Finding::warning(span_to_range(text, span.start, span.end), message, code);
            finding.fix = duplicate_attribute_fix(text, span.start, span.end);
            finding.unnecessary = true;
            Some(finding)
        }
        WarningKind::UnexpectedElement => {
            // The scanner's nesting and unknown-tag rules already cover mj-* tags.
            if input.lints.iter().any(|lint| lint.span.0 == span.start) {
                return None;
            }
            let tag = input.tags.iter().find(|tag| tag.tag_span.0 == span.start);
            let (range, name) = tag.map_or_else(
                || {
                    let snippet = snippet_at(text, span.start, span.end);
                    (
                        span_to_range(text, span.start, span.end),
                        snippet.trim_start_matches('<').to_string(),
                    )
                },
                |tag| {
                    (
                        span_to_range(text, tag.tag_span.0, tag.tag_span.1),
                        tag.name.clone(),
                    )
                },
            );
            let message = format!(
                "Unexpected element `<{name}>` inside `<mjml>` — only `<mj-head>`, `<mj-body>` and `<mj-include>` are allowed here, so it is ignored"
            );
            Some(Finding::warning(range, message, code))
        }
    }
}

fn include_warning_findings(
    input: &PassInput<'_>,
    loads: &[Load],
    path: &str,
    warning: &Warning,
) -> Vec<Finding> {
    let attribute = || {
        included_attribute_name(loads, path, warning.span)
            .map_or_else(String::new, |name| format!(" `{name}`"))
    };
    let description = match warning.kind {
        WarningKind::InlineStyleUnsupported => return Vec::new(),
        WarningKind::UnexpectedAttribute => {
            let attribute = attribute();
            if attribute == " `css-inline`" {
                return Vec::new();
            }
            format!("unexpected attribute{attribute}")
        }
        WarningKind::DuplicateAttribute => {
            format!(
                "duplicate attribute{} — the first value is used",
                attribute()
            )
        }
        WarningKind::UnexpectedElement => {
            "unexpected element directly under `<mjml>`, so it is ignored".to_string()
        }
    };
    let message = format!("In included file `{path}`: {description}");
    include_anchors(input, path)
        .into_iter()
        .map(|range| Finding::warning(range, message.clone(), warning.kind.as_str()))
        .collect()
}

/// Returns the attribute name and owning tag name for an attribute span in the
/// open document.
fn attribute_names(input: &PassInput<'_>, span: Span) -> (String, Option<String>) {
    let tag = tag_containing(input.tags, span.start);
    let name = tag
        .and_then(|tag| {
            tag.attributes
                .iter()
                .find(|attr| attr.name_span.0 == span.start)
        })
        .map_or_else(
            // Not a tag the scanner saw (e.g. inside a conditional comment).
            || {
                let snippet = snippet_at(input.text, span.start, span.end);
                snippet.split('=').next().unwrap_or("").trim().to_string()
            },
            |attr| attr.name.clone(),
        );
    let tag_name = tag
        .map(|tag| tag.name.clone())
        .or_else(|| find_parent_tag(input.text, span.start));
    (name, tag_name)
}

fn on_tag(tag: Option<&str>) -> String {
    tag.map_or_else(String::new, |tag| format!(" on `<{tag}>`"))
}

/// Reads an attribute name out of an included file. Spans from a file included
/// by another included file are unreliable, so the text must look exactly like
/// an attribute (`name` or `name="value"`) to be trusted.
fn included_attribute_name(loads: &[Load], path: &str, span: Span) -> Option<String> {
    loads
        .iter()
        .filter(|load| load.path == path)
        .find_map(|load| {
            let attr = load.content.get(span.start..span.end)?;
            let before = load.content.get(..span.start)?;
            if !before.ends_with(char::is_whitespace) {
                return None;
            }
            let (name, value) = attr.split_once('=').unwrap_or((attr, ""));
            let name_ok = !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ':');
            let value_ok = value.is_empty()
                || (value.len() >= 2
                    && (value.starts_with('"') && value.ends_with('"')
                        || value.starts_with('\'') && value.ends_with('\'')));
            (name_ok && value_ok).then(|| name.to_string())
        })
}

/// Builds the "Remove duplicate attribute" fix: delete the attribute and the
/// whitespace in front of it.
fn duplicate_attribute_fix(text: &str, start: usize, end: usize) -> Option<DiagnosticFix> {
    let before = text.get(..start)?;
    text.get(start..end).filter(|attr| !attr.is_empty())?;
    let whitespace_start = before.trim_end().len();
    Some(DiagnosticFix {
        title: "Remove duplicate attribute".to_string(),
        edits: vec![FixEdit {
            range: span_to_range(text, whitespace_start, end),
            new_text: String::new(),
        }],
    })
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

fn error_finding(input: &PassInput<'_>, loads: &[Load], err: &Error) -> Option<Finding> {
    match error_origin(err) {
        Some(Origin::Include { path }) => include_error_finding(input, loads, path, err),
        _ => root_error_finding(input, err),
    }
}

const fn error_origin(err: &Error) -> Option<&Origin> {
    match err {
        Error::UnexpectedElement { origin, .. }
        | Error::UnexpectedToken { origin, .. }
        | Error::MissingAttribute { origin, .. }
        | Error::InvalidAttribute { origin, .. }
        | Error::InvalidFormat { origin, .. }
        | Error::EndOfStream { origin }
        | Error::SizeLimit { origin }
        | Error::ParserError { origin, .. }
        | Error::IncludeLoaderError { origin, .. }
        | Error::UnsupportedIncludeKind { origin, .. }
        | Error::DepthLimitExceeded { origin } => Some(origin),
        _ => None,
    }
}

/// The start of the document, for errors mrml reports without a position.
const START: Range = Range {
    start: Position {
        line: 0,
        character: 0,
    },
    end: Position {
        line: 0,
        character: 0,
    },
};

fn root_error_finding(input: &PassInput<'_>, err: &Error) -> Option<Finding> {
    let text = input.text;
    let range_of = |position: &Span| span_to_range(text, position.start, position.end);
    let finding = match err {
        Error::UnexpectedElement { position, .. } => {
            if text.get(position.start..position.end) == Some(HTML_ATTRIBUTES) {
                return None;
            }
            Finding::error(range_of(position), unexpected_element_message(text, position))
        }
        Error::UnexpectedToken { position, .. } => {
            Finding::error(range_of(position), unexpected_token_message(text, position))
        }
        Error::InvalidAttribute { position, .. } => Finding::error(
            range_of(position),
            with_snippet(text, position, "Invalid attribute", " in "),
        ),
        Error::InvalidFormat { position, .. } => Finding::error(
            range_of(position),
            with_snippet(text, position, "Invalid format", " in "),
        ),
        Error::MissingAttribute { name, position, .. } => {
            if already_linted_missing(input, position.start, name) {
                return None;
            }
            Finding::error(
                range_of(position),
                with_snippet(
                    text,
                    position,
                    &format!("Missing required attribute `{name}`"),
                    " on ",
                ),
            )
        }
        Error::IncludeLoaderError {
            position, source, ..
        } => Finding::error(
            tag_range(input, position),
            capitalise(&load_failure(source)),
        ),
        Error::UnsupportedIncludeKind { kind, position, .. } => Finding::warning(
            tag_range(input, position),
            format!(
                "mrml cannot validate `<mj-include type=\"{kind}\">` here — structural checks stop at this include"
            ),
            UNSUPPORTED_INCLUDE_KIND,
        ),
        // htmlparser errors carry a TextPos with 1-based row/col; LSP is 0-based.
        Error::ParserError { source, .. } => {
            let pos = source.pos();
            let lsp_pos = Position::new(pos.row.saturating_sub(1), pos.col.saturating_sub(1));
            Finding::error(
                Range::new(lsp_pos, lsp_pos),
                format!("Syntax error: {source}"),
            )
        }
        Error::EndOfStream { .. } => Finding::error(
            START,
            "Unexpected end of file — check for unclosed tags".to_string(),
        ),
        Error::SizeLimit { .. } => Finding::error(
            START,
            "Document exceeds the maximum size limit".to_string(),
        ),
        Error::NoRootNode => Finding::error(START, "Missing `<mjml>` root element".to_string()),
        Error::DepthLimitExceeded { .. } => Finding::error(
            START,
            "Elements are nested too deeply — structural validation stops at 64 nested elements"
                .to_string(),
        ),
        other => Finding::error(START, other.to_string()),
    };
    Some(finding)
}

const UNSUPPORTED_INCLUDE_KIND: &str = "unsupported-include-kind";

fn include_error_finding(
    input: &PassInput<'_>,
    loads: &[Load],
    path: &str,
    err: &Error,
) -> Option<Finding> {
    let range = include_error_anchor(input, loads, path);
    let prefixed = |description: &str| format!("In included file `{path}`: {description}");
    let finding = match err {
        Error::UnexpectedElement { position, .. } => {
            let is_html_attributes = loads.iter().any(|load| {
                load.path == path
                    && load.content.get(position.start..position.end) == Some(HTML_ATTRIBUTES)
            });
            if is_html_attributes {
                return None;
            }
            Finding::error(range, prefixed("unexpected element"))
        }
        Error::UnexpectedToken { .. } => Finding::error(range, prefixed("unexpected content")),
        Error::MissingAttribute { name, .. } => {
            Finding::error(range, prefixed(&format!("missing required attribute `{name}`")))
        }
        Error::InvalidAttribute { .. } => Finding::error(range, prefixed("invalid attribute")),
        Error::InvalidFormat { .. } => Finding::error(range, prefixed("invalid format")),
        Error::EndOfStream { .. } => Finding::error(
            range,
            prefixed("unexpected end of file — check for unclosed tags"),
        ),
        Error::SizeLimit { .. } => {
            Finding::error(range, prefixed("file exceeds the maximum size limit"))
        }
        Error::ParserError { source, .. } => {
            Finding::error(range, prefixed(&format!("syntax error: {source}")))
        }
        Error::IncludeLoaderError { source, .. } => {
            Finding::error(range, prefixed(&load_failure(source)))
        }
        Error::UnsupportedIncludeKind { kind, .. } => Finding::warning(
            range,
            prefixed(&format!(
                "mrml cannot validate an `mj-include` of type `{kind}` — structural checks stop there"
            )),
            UNSUPPORTED_INCLUDE_KIND,
        ),
        Error::DepthLimitExceeded { .. } => Finding::error(
            range,
            format!(
                "Includes or elements are nested too deeply while loading `{path}` — check for an `mj-include` cycle (limits: 8 chained includes, 64 nested elements)"
            ),
        ),
        other => Finding::error(range, prefixed(&other.to_string())),
    };
    Some(finding)
}

fn unexpected_element_message(text: &str, position: &Span) -> String {
    let snippet = snippet_at(text, position.start, position.end);
    match (snippet.is_empty(), find_parent_tag(text, position.start)) {
        (true, _) => "Unexpected element".to_string(),
        (false, Some(tag)) => format!(
            "Unexpected element `{snippet}` inside `<{tag}>` — `<{tag}>` cannot contain this element"
        ),
        (false, None) => format!("Unexpected element: `{snippet}` is not valid here"),
    }
}

fn unexpected_token_message(text: &str, position: &Span) -> String {
    let snippet = snippet_at(text, position.start, position.end);
    match (snippet.is_empty(), find_parent_tag(text, position.start)) {
        (true, _) => "Unexpected token".to_string(),
        (false, Some(tag)) => {
            format!("Unexpected content inside `<{tag}>` — `<{tag}>` cannot contain `{snippet}`")
        }
        (false, None) => format!("Unexpected token: `{snippet}` is not valid here"),
    }
}

/// Appends the source snippet at `position` to `message`, if there is one.
fn with_snippet(text: &str, position: &Span, message: &str, joiner: &str) -> String {
    let snippet = snippet_at(text, position.start, position.end);
    if snippet.is_empty() {
        message.to_string()
    } else {
        format!("{message}{joiner}`{snippet}`")
    }
}

/// Describes a failed include load, e.g. "failed to load include `a.mjml`: entity not found".
fn load_failure(source: &IncludeLoaderError) -> String {
    let detail = source
        .message
        .map_or_else(String::new, |message| format!(" ({message})"));
    format!(
        "failed to load include `{}`: {}{detail}",
        source.path, source.reason
    )
}

fn capitalise(message: &str) -> String {
    let mut chars = message.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Returns true when pass 1 already reported `name` as missing on the tag at `offset`.
fn already_linted_missing(input: &PassInput<'_>, offset: usize, name: &str) -> bool {
    tag_containing(input.tags, offset).is_some_and(|tag| {
        input.lints.iter().any(|lint| {
            lint.span == tag.tag_span
                && matches!(lint.rule, Rule::MissingAttribute(missing) if missing == name)
        })
    })
}

// ---------------------------------------------------------------------------
// Locating things in the open document
// ---------------------------------------------------------------------------

/// The opening tag whose `<…>` span contains `offset`.
fn tag_containing(tags: &[TagInfo], offset: usize) -> Option<&TagInfo> {
    tags.iter()
        .find(|tag| tag.tag_span.0 <= offset && offset < tag.tag_span.1)
}

/// The range of the whole opening tag around `position`, or of `position`
/// itself when the scanner saw no tag there.
fn tag_range(input: &PassInput<'_>, position: &Span) -> Range {
    let (start, end) = tag_containing(input.tags, position.start)
        .map_or((position.start, position.end), |tag| tag.tag_span);
    span_to_range(input.text, start, end)
}

/// The `<mj-include>` tags in the open document that load `path`.
fn include_tags<'a>(input: &PassInput<'a>, path: &str) -> Vec<&'a TagInfo> {
    input
        .tags
        .iter()
        .filter(|tag| {
            tag.name == "mj-include"
                && tag
                    .attributes
                    .iter()
                    .any(|attr| attr.name == "path" && attr.value.as_deref() == Some(path))
        })
        .collect()
}

/// Where to report a problem found in the included file `path` when no tag in
/// the open document loads it directly: the include is nested in another
/// partial, so point at the only include it can have come through, if any.
fn indirect_include_anchor(input: &PassInput<'_>) -> Range {
    let mut includes = input.tags.iter().filter(|tag| tag.name == "mj-include");
    match (includes.next(), includes.next()) {
        (Some(only), None) => span_to_range(input.text, only.tag_span.0, only.tag_span.1),
        _ => START,
    }
}

/// Ranges to report a warning from the included file `path` on: every tag
/// that includes it.
fn include_anchors(input: &PassInput<'_>, path: &str) -> Vec<Range> {
    let tags = include_tags(input, path);
    if tags.is_empty() {
        return vec![indirect_include_anchor(input)];
    }
    tags.into_iter()
        .map(|tag| span_to_range(input.text, tag.tag_span.0, tag.tag_span.1))
        .collect()
}

/// Range to report an error from the included file `path` on. mrml stops at
/// the first error, so the n-th load of `path` belongs to the n-th tag that
/// includes it.
fn include_error_anchor(input: &PassInput<'_>, loads: &[Load], path: &str) -> Range {
    let tags = include_tags(input, path);
    let load_count = loads.iter().filter(|load| load.path == path).count();
    let index = load_count.clamp(1, tags.len().max(1)) - 1;
    tags.get(index).map_or_else(
        || indirect_include_anchor(input),
        |tag| span_to_range(input.text, tag.tag_span.0, tag.tag_span.1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::scan_tags;

    #[test]
    fn duplicate_fix_eats_preceding_whitespace() {
        let text = "<mj-text a=\"1\"\n\t a=\"2\">";
        let start = text.rfind("a=").unwrap();
        let fix = duplicate_attribute_fix(text, start, start + 5).unwrap();
        assert_eq!(fix.title, "Remove duplicate attribute");
        assert_eq!(fix.edits.len(), 1);
        assert_eq!(fix.edits[0].new_text, "");
        assert_eq!(fix.edits[0].range, span_to_range(text, 14, start + 5));
    }

    #[test]
    fn duplicate_fix_rejects_bad_spans() {
        assert!(duplicate_attribute_fix("é a=\"1\"", 1, 3).is_none());
        assert!(duplicate_attribute_fix("abc", 2, 2).is_none());
        assert!(duplicate_attribute_fix("abc", 10, 12).is_none());
    }

    #[test]
    fn tag_containing_finds_the_enclosing_tag() {
        let text = "<mjml><mj-body width=\"1\"></mj-body></mjml>";
        let tags = scan_tags(text);
        assert_eq!(
            tag_containing(&tags, 15).map(|t| t.name.as_str()),
            Some("mj-body")
        );
        assert_eq!(
            tag_containing(&tags, 6).map(|t| t.name.as_str()),
            Some("mj-body")
        );
        assert_eq!(
            tag_containing(&tags, 5).map(|t| t.name.as_str()),
            Some("mjml")
        );
        assert!(tag_containing(&tags, 26).is_none());
    }

    #[test]
    fn included_attribute_name_requires_an_exact_attribute() {
        let loads = [Load {
            path: "p".to_string(),
            content: "<mj-text align=\"left\" align=\"right\">".to_string(),
        }];
        let span = |start, end| Span { start, end };
        assert_eq!(
            included_attribute_name(&loads, "p", span(22, 35)).as_deref(),
            Some("align")
        );
        // Shifted span (as mrml reports for nested includes): not trusted.
        assert_eq!(included_attribute_name(&loads, "p", span(20, 33)), None);
        assert_eq!(included_attribute_name(&loads, "other", span(22, 35)), None);
    }

    #[test]
    fn load_failure_names_the_path_once() {
        let err = IncludeLoaderError::not_found("a.mjml");
        let message = load_failure(&err);
        assert_eq!(message.matches("a.mjml").count(), 1);
        assert!(capitalise(&message).starts_with("Failed to load include `a.mjml`: "));
    }
}
