// lsp-types' Uri has interior mutability (Cell) but is safe to use as a HashMap key
// since its Hash/Eq implementation is based on the string value only.
#![allow(clippy::mutable_key_type)]

mod code_action;
mod completion;
mod hover;
mod mrml_pass;
mod rules;
mod scanner;
mod validate;

use std::collections::HashMap;
use std::error::Error;
use std::path::{Path, PathBuf};

use lsp_server::{Connection, Message, Notification, Response};
use lsp_types::notification::Notification as _;
use lsp_types::request::{CodeActionRequest, Completion, HoverRequest, Request as _};
use lsp_types::{
    notification::{
        DidChangeTextDocument, DidCloseTextDocument, DidOpenTextDocument, PublishDiagnostics,
    },
    CodeActionProviderCapability, CompletionOptions, Diagnostic, DiagnosticSeverity,
    DidChangeTextDocumentParams, DidCloseTextDocumentParams, DidOpenTextDocumentParams,
    HoverProviderCapability, InitializeParams, Position, PublishDiagnosticsParams, Range,
    ServerCapabilities, TextDocumentSyncCapability, TextDocumentSyncKind, Uri,
};

fn main() -> Result<(), Box<dyn Error + Sync + Send>> {
    eprintln!("mjml-lsp: starting");

    let (connection, io_threads) = Connection::stdio();

    let capabilities = ServerCapabilities {
        text_document_sync: Some(TextDocumentSyncCapability::Kind(TextDocumentSyncKind::FULL)),
        completion_provider: Some(CompletionOptions {
            trigger_characters: Some(vec![
                "<".to_string(),
                " ".to_string(),
                "\"".to_string(),
                "'".to_string(),
                "=".to_string(),
            ]),
            ..Default::default()
        }),
        hover_provider: Some(HoverProviderCapability::Simple(true)),
        code_action_provider: Some(CodeActionProviderCapability::Simple(true)),
        ..Default::default()
    };

    let server_capabilities = serde_json::to_value(capabilities)?;
    let init_params = connection.initialize(server_capabilities)?;

    main_loop(&connection, init_params)?;
    io_threads.join()?;

    eprintln!("mjml-lsp: shutdown complete");
    Ok(())
}

fn main_loop(
    connection: &Connection,
    params: serde_json::Value,
) -> Result<(), Box<dyn Error + Sync + Send>> {
    let _init_params: InitializeParams = serde_json::from_value(params)?;
    let mut documents: HashMap<Uri, String> = HashMap::new();

    for msg in &connection.receiver {
        match msg {
            Message::Request(req) => {
                if connection.handle_shutdown(&req)? {
                    break;
                }
                let resp = guard_panic(
                    "request handler",
                    || {
                        Response::new_err(
                            req.id.clone(),
                            lsp_server::ErrorCode::InternalError as i32,
                            "internal error, see the mjml-lsp log".to_string(),
                        )
                    },
                    || match req.method.as_str() {
                        Completion::METHOD => completion::handle(&req, &documents),
                        HoverRequest::METHOD => hover::handle(&req, &documents),
                        CodeActionRequest::METHOD => code_action::handle(&req),
                        _ => Response::new_err(
                            req.id.clone(),
                            lsp_server::ErrorCode::MethodNotFound as i32,
                            "method not supported".to_string(),
                        ),
                    },
                );
                connection.sender.send(Message::Response(resp))?;
            }
            Message::Notification(notification) => {
                handle_notification(connection, &notification, &mut documents)?;
            }
            Message::Response(_) => {
                // We don't send requests, so we don't expect responses.
            }
        }
    }

    Ok(())
}

/// Dispatches incoming notifications to the appropriate handler.
fn handle_notification(
    connection: &Connection,
    notification: &Notification,
    documents: &mut HashMap<Uri, String>,
) -> Result<(), Box<dyn Error + Sync + Send>> {
    match notification.method.as_str() {
        DidOpenTextDocument::METHOD => {
            let params: DidOpenTextDocumentParams =
                serde_json::from_value(notification.params.clone())?;
            let uri = params.text_document.uri;
            let text = params.text_document.text;
            documents.insert(uri.clone(), text.clone());
            validate_and_publish(connection, &uri, &text)?;
        }
        DidChangeTextDocument::METHOD => {
            let params: DidChangeTextDocumentParams =
                serde_json::from_value(notification.params.clone())?;
            // With TextDocumentSyncKind::FULL, the first content change contains
            // the entire new document text.
            if let Some(change) = params.content_changes.into_iter().next() {
                let uri = params.text_document.uri;
                documents.insert(uri.clone(), change.text.clone());
                validate_and_publish(connection, &uri, &change.text)?;
            }
        }
        DidCloseTextDocument::METHOD => {
            let params: DidCloseTextDocumentParams =
                serde_json::from_value(notification.params.clone())?;
            let uri = params.text_document.uri;
            documents.remove(&uri);
            // Clear diagnostics for the closed document.
            publish_diagnostics(connection, &uri, vec![])?;
        }
        _ => {
            // Ignore unknown notifications (per LSP spec).
        }
    }

    Ok(())
}

/// Validates the MJML document and publishes diagnostics to the client.
fn validate_and_publish(
    connection: &Connection,
    uri: &Uri,
    text: &str,
) -> Result<(), Box<dyn Error + Sync + Send>> {
    let base_dir = document_dir(uri);
    let diagnostics = guard_panic(
        "validation",
        || vec![internal_error_diagnostic()],
        || validate_mjml(text, base_dir.as_deref()),
    );
    publish_diagnostics(connection, uri, diagnostics)?;
    Ok(())
}

/// Runs `f`, turning a panic into `fallback()` so one bad input cannot take the
/// server down. Relies on the default `panic = "unwind"` profile.
fn guard_panic<T>(what: &str, fallback: impl FnOnce() -> T, f: impl FnOnce() -> T) -> T {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(value) => value,
        Err(payload) => {
            eprintln!("mjml-lsp: {what} panicked: {}", panic_message(&*payload));
            fallback()
        }
    }
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload.downcast_ref::<&str>().map_or_else(
        || {
            payload
                .downcast_ref::<String>()
                .cloned()
                .unwrap_or_else(|| "unknown panic".to_owned())
        },
        |s| (*s).to_owned(),
    )
}

/// The single diagnostic published when validation itself fails.
fn internal_error_diagnostic() -> Diagnostic {
    Diagnostic {
        range: Range::new(Position::new(0, 0), Position::new(0, 0)),
        severity: Some(DiagnosticSeverity::ERROR),
        code: None,
        code_description: None,
        source: Some("mjml".to_string()),
        message: "mjml-lsp: internal error while validating this file. Please report it at https://github.com/pataruco/zed-mjml/issues".to_string(),
        related_information: None,
        tags: None,
        data: None,
    }
}

/// Returns the directory containing the document for a `file:` URI, or `None`
/// for documents without a location on disk (e.g. untitled buffers).
fn document_dir(uri: &Uri) -> Option<PathBuf> {
    if uri.scheme()?.as_str() != "file" {
        return None;
    }
    let path = uri.path().as_estr().decode().into_string_lossy();
    Path::new(path.as_ref()).parent().map(Path::to_path_buf)
}

/// Validates the MJML document using both the tag scanner (semantic rules)
/// and mrml parser (structural rules). Returns all diagnostics.
///
/// `base_dir` is the document's directory, used to resolve `mj-include` paths.
/// Without it, includes cannot be loaded and are reported as such.
fn validate_mjml(text: &str, base_dir: Option<&Path>) -> Vec<Diagnostic> {
    // Pass 1: Tag scanner + MJML semantic validation
    let tags = scanner::scan_tags(text);
    let lints = validate::validate_tags(text, &tags);

    // Pass 2: mrml structural validation (skipped for partials, which have no root to parse)
    let mrml_diagnostics = if validate::is_partial(&tags) {
        Vec::new()
    } else {
        mrml_pass::run(&mrml_pass::PassInput {
            text,
            tags: &tags,
            base_dir,
            lints: &lints,
        })
    };

    let mut diagnostics = Vec::new();
    for lint in lints {
        let range = span_to_range(text, lint.span.0, lint.span.1);
        let severity = match lint.severity {
            validate::Severity::Error => DiagnosticSeverity::ERROR,
            validate::Severity::Warning => DiagnosticSeverity::WARNING,
        };
        let data = lint.fix.and_then(|fix| {
            let edits = fix
                .edits
                .into_iter()
                .map(|(byte_span, new_text)| code_action::FixEdit {
                    range: span_to_range(text, byte_span.0, byte_span.1),
                    new_text,
                })
                .collect();
            serde_json::to_value(code_action::DiagnosticFix {
                title: fix.title,
                edits,
            })
            .ok()
        });
        diagnostics.push(Diagnostic {
            range,
            severity: Some(severity),
            code: None,
            code_description: None,
            source: Some("mjml".to_string()),
            message: lint.message,
            related_information: None,
            tags: None,
            data,
        });
    }
    diagnostics.extend(mrml_diagnostics);
    diagnostics
}

/// Extracts the source text at a byte span, trimmed and truncated for display.
fn snippet_at(text: &str, start: usize, end: usize) -> String {
    let s = text.get(start..end.min(text.len())).unwrap_or("").trim();
    if s.len() > 60 {
        format!("{}...", &s[..s.floor_char_boundary(57)])
    } else {
        s.to_string()
    }
}

/// Scans backwards from `byte_offset` in `text` to find the nearest opening tag name.
/// Returns the tag name (e.g. "mj-image") or None if not found.
fn find_parent_tag(text: &str, byte_offset: usize) -> Option<String> {
    let before = text.get(..byte_offset.min(text.len()))?;
    // Find the last '<' that starts an opening tag (not '</' or '<!--')
    let mut search_from = before.len();
    loop {
        let idx = before[..search_from].rfind('<')?;
        let after_bracket = &before[idx + 1..];
        // Skip closing tags and comments
        if after_bracket.starts_with('/') || after_bracket.starts_with('!') {
            if idx == 0 {
                return None;
            }
            search_from = idx;
            continue;
        }
        // Extract the tag name (sequence of alphanumeric + hyphen chars)
        let tag_name: String = after_bracket
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '-')
            .collect();
        if tag_name.is_empty() {
            if idx == 0 {
                return None;
            }
            search_from = idx;
            continue;
        }
        return Some(tag_name);
    }
}

/// Converts a byte-offset span (start..end) in the source text into an LSP Range
/// with 0-based line and character (UTF-16 code unit offset).
fn span_to_range(text: &str, start: usize, end: usize) -> Range {
    let start_pos = byte_offset_to_position(text, start);
    let end_pos = byte_offset_to_position(text, end);
    Range::new(start_pos, end_pos)
}

/// Converts a byte offset in the source text to an LSP Position (0-based line
/// and character). The character offset counts UTF-16 code units, matching
/// the LSP specification's default position encoding.
fn byte_offset_to_position(text: &str, byte_offset: usize) -> Position {
    let mut line = 0u32;
    let mut character = 0u32;

    for (i, ch) in text.char_indices() {
        if i >= byte_offset {
            break;
        }
        if ch == '\n' {
            line += 1;
            character = 0;
        } else {
            // Count UTF-16 code units: characters in the Basic Multilingual Plane
            // take 1 code unit, supplementary characters take 2 (surrogate pair).
            #[expect(clippy::cast_possible_truncation)]
            {
                character += ch.len_utf16() as u32;
            }
        }
    }

    Position::new(line, character)
}

/// Converts an LSP Position (0-based line and UTF-16 character offset) into a
/// byte offset in the source text. Clamps to line and document bounds.
fn position_to_offset(text: &str, pos: Position) -> usize {
    let mut line = 0u32;
    let mut character = 0u32;

    for (i, ch) in text.char_indices() {
        if line == pos.line && character >= pos.character {
            return i;
        }
        if ch == '\n' {
            if line == pos.line {
                // Target character is past the end of this line; clamp to the newline.
                return i;
            }
            line += 1;
            character = 0;
        } else {
            #[expect(clippy::cast_possible_truncation)]
            {
                character += ch.len_utf16() as u32;
            }
        }
    }

    text.len()
}

/// Sends a publishDiagnostics notification to the client.
fn publish_diagnostics(
    connection: &Connection,
    uri: &Uri,
    diagnostics: Vec<Diagnostic>,
) -> Result<(), Box<dyn Error + Sync + Send>> {
    let params = PublishDiagnosticsParams {
        uri: uri.clone(),
        diagnostics,
        version: None,
    };
    let notification = Notification::new(PublishDiagnostics::METHOD.to_string(), params);
    connection
        .sender
        .send(Message::Notification(notification))?;
    Ok(())
}

#[cfg(test)]
mod tests;
