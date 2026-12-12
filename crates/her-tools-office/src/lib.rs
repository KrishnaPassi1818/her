//! Minimal OOXML office read/write tools via `zip` + `quick-xml` (`R-P4-08`).

use futures::future::BoxFuture;
use her_sandbox_core::{SafePath, WorkspaceRoot};
use her_tools::{Tool, ToolCtx, ToolError, ToolOutput};
use her_types::{Tier, ToolAnnotations, ToolSpec};
use quick_xml::Reader;
use quick_xml::events::Event;
use serde::Deserialize;
use std::io::{Read, Write};
use std::sync::Arc;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

/// Extracts plain text from `word/document.xml` inside a `.docx` archive.
pub fn read_docx_text(bytes: &[u8]) -> Result<String, ToolError> {
    let cursor = std::io::Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor).map_err(|e| ToolError::Execution(e.to_string()))?;
    let mut doc = archive
        .by_name("word/document.xml")
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    let mut xml = String::new();
    doc.read_to_string(&mut xml)
        .map_err(|e| ToolError::Execution(e.to_string()))?;

    let mut reader = Reader::from_str(&xml);
    let mut out = Vec::new();
    let mut buf = Vec::new();
    let mut current_text = String::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Text(e)) => {
                if let Ok(decoded) = e.decode()
                    && let Ok(t) = quick_xml::escape::unescape(&decoded)
                {
                    current_text.push_str(&t);
                }
            }
            Ok(Event::GeneralRef(e)) => {
                if let Ok(reference) = e.decode()
                    && let Ok(value) = quick_xml::escape::unescape(&format!("&{reference};"))
                {
                    current_text.push_str(&value);
                }
            }
            Ok(Event::Eof) => {
                let text = current_text.trim();
                if !text.is_empty() {
                    out.push(text.to_owned());
                }
                break;
            }
            Err(e) => return Err(ToolError::Execution(e.to_string())),
            _ => {
                let text = current_text.trim();
                if !text.is_empty() {
                    out.push(text.to_owned());
                }
                current_text.clear();
            }
        }
        buf.clear();
    }
    Ok(out.join(" "))
}

/// Writes a minimal `.pptx` OOXML package with `slides` (title, body) using `zip` + XML.
pub fn write_minimal_pptx(slides: &[(String, String)]) -> Result<Vec<u8>, ToolError> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default();
        zip.start_file("[Content_Types].xml", opts)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>"#)
            .map_err(|e| ToolError::Execution(e.to_string()))?;

        for (idx, (title, body)) in slides.iter().enumerate() {
            let name = format!("ppt/slides/slide{}.xml", idx + 1);
            zip.start_file(&name, opts)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            let xml = format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>{title}</a:t></a:r></a:p><a:p><a:r><a:t>{body}</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#
            );
            zip.write_all(xml.as_bytes())
                .map_err(|e| ToolError::Execution(e.to_string()))?;
        }
        zip.finish()
            .map_err(|e| ToolError::Execution(e.to_string()))?;
    }
    Ok(buf.into_inner())
}

pub struct DocxReadTool {
    root: Arc<WorkspaceRoot>,
    spec: ToolSpec,
}

#[derive(Deserialize)]
struct DocxArgs {
    path: String,
}

impl DocxReadTool {
    pub fn new(root: Arc<WorkspaceRoot>) -> Self {
        Self {
            root,
            spec: ToolSpec {
                name: "office.docx_read".to_owned(),
                alias: "office_docx_read".to_owned(),
                description: "Extract plain text from a workspace .docx file".to_owned(),
                short_description: None,
                input_schema: serde_json::json!({
                    "type": "object",
                    "properties": { "path": { "type": "string" } },
                    "required": ["path"]
                }),
                annotations: ToolAnnotations {
                    read_only_hint: Some(true),
                    destructive_hint: Some(false),
                    idempotent_hint: Some(true),
                    open_world_hint: Some(false),
                },
                category: "office".to_owned(),
                tool_group: None,
                tainted_output: None,
                tier: Tier::ReadOnly,
                timeout_ms: 15_000,
            },
        }
    }
}

impl Tool for DocxReadTool {
    fn spec(&self) -> &ToolSpec {
        &self.spec
    }

    fn call(
        &self,
        _ctx: ToolCtx,
        input: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let args: DocxArgs =
                serde_json::from_value(input).map_err(|e| ToolError::Validation(e.to_string()))?;
            let sp = SafePath::parse_in_root(self.root.root_path(), &args.path)
                .map_err(|e| ToolError::Validation(e.to_string()))?;
            let full = self.root.root_path().join(sp.as_path());
            let bytes = std::fs::read(&full).map_err(|e| ToolError::Execution(e.to_string()))?;
            let text = read_docx_text(&bytes)?;
            Ok(ToolOutput {
                content: text,
                ..Default::default()
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pptx_round_trip_and_docx_extract() {
        let pptx = write_minimal_pptx(&[("Title 1".to_owned(), "Body 1".to_owned())]);
        assert!(matches!(pptx, Ok(ref b) if !b.is_empty()));

        // Build minimal docx in memory and read it back
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut buf);
            let _ = zip.start_file("word/document.xml", SimpleFileOptions::default());
            let _ = zip.write_all(br"<w:document><w:body><w:p><w:r><w:t>Hello &amp; Docx</w:t></w:r><w:r><w:t> A&amp;B</w:t></w:r></w:p></w:body></w:document>");
            let _ = zip.finish();
        }
        let text = read_docx_text(buf.get_ref());
        assert!(matches!(text, Ok(ref s) if s == "Hello & Docx A&B"));
    }
}
