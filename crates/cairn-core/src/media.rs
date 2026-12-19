use crate::{
    error::{AppError, AppResult},
    models::Attachment,
};
use base64::{engine::general_purpose::STANDARD, Engine};
fn invalid() -> AppError {
    AppError::Validation(
        "Use a valid PNG, JPEG or WebP up to 10 MB and 4096 pixels per side.".into(),
    )
}
pub async fn prepare(mut files: Vec<Attachment>) -> AppResult<Vec<Attachment>> {
    if files.len() > 4 || files.iter().map(|f| f.data.len()).sum::<usize>() > 16_000_000 {
        return Err(AppError::Validation(
            "Attach up to four files totaling 12 MB.".into(),
        ));
    }
    tokio::task::spawn_blocking(move || {
        for file in &mut files {
            file.text = None;
            let bytes = STANDARD.decode(&file.data).map_err(|_| invalid())?;
            if file.name.len() > 512 || bytes.len() > 10_000_000 {
                return Err(invalid());
            }
            if !file.mime.starts_with("image/") {
                file.text = Some(extract(&file.name, &bytes)?);
                file.mime = "application/document".into();
                continue;
            }
            let format = image::guess_format(&bytes).map_err(|_| invalid())?;
            if !matches!(
                format,
                image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP
            ) || file.mime != format.to_mime_type()
            {
                return Err(invalid());
            }
            let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(4096);
            limits.max_image_height = Some(4096);
            limits.max_alloc = Some(100_000_000);
            reader.limits(limits);
            reader.decode().map_err(|_| invalid())?;
        }
        Ok(files)
    })
    .await
    .map_err(|_| invalid())?
}
#[tokio::test]
async fn rejects_forged_images() {
    let file = Attachment {
        text: None,
        name: "fake.png".into(),
        mime: "image/png".into(),
        data: STANDARD.encode("bad"),
    };
    assert!(prepare(vec![file]).await.is_err());
}

fn extract(name: &str, bytes: &[u8]) -> AppResult<String> {
    use std::io::Read;
    let bad = || {
        AppError::Validation(
            "Cannot read this document. Check for damage or password protection.".into(),
        )
    };
    let large = || {
        AppError::Validation(
            "Choose a smaller document (up to 100 pages and 120 KB of text).".into(),
        )
    };
    let text = match name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "md" | "markdown" | "txt" => std::str::from_utf8(bytes)
            .map_err(|_| AppError::Validation("Save this document as UTF-8 text.".into()))?
            .to_owned(),
        "pdf" => {
            let pdf = lopdf::Document::load_mem(bytes).map_err(|_| bad())?;
            if pdf.is_encrypted() {
                return Err(AppError::Validation(
                    "Unlock this encrypted PDF before attaching it.".into(),
                ));
            }
            let pages = pdf.get_pages();
            if pages.len() > 100 {
                return Err(large());
            }
            let mut out = String::new();
            for page in pages.keys() {
                out.push_str(&pdf.extract_text(&[*page]).map_err(|_| bad())?);
                if out.len() > 120000 {
                    return Err(large());
                }
            }
            out
        }
        "docx" => {
            let mut archive =
                zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| bad())?;
            let mut xml = String::new();
            archive
                .by_name("word/document.xml")
                .map_err(|_| bad())?
                .take(4000001)
                .read_to_string(&mut xml)
                .map_err(|_| bad())?;
            if xml.len() > 4000000 {
                return Err(large());
            }
            use quick_xml::events::Event;
            let mut reader = quick_xml::Reader::from_str(&xml);
            let mut out = String::new();
            let mut inside = false;
            loop {
                match reader.read_event().map_err(|_| bad())? {
                    Event::Start(e) => inside = e.local_name().as_ref() == b"t",
                    Event::Text(t) if inside => out.push_str(&t.decode().map_err(|_| bad())?),
                    Event::GeneralRef(t) if inside => out.push_str(
                        &quick_xml::escape::unescape(&format!(
                            "&{};",
                            t.decode().map_err(|_| bad())?
                        ))
                        .map_err(|_| bad())?,
                    ),
                    Event::End(e) => {
                        inside = false;
                        if e.local_name().as_ref() == b"p" {
                            out.push('\n')
                        }
                    }
                    Event::Eof => break,
                    _ => {}
                }
            }
            out
        }
        _ => {
            return Err(AppError::Validation(
                "Use PDF, DOCX, Markdown or plain text.".into(),
            ))
        }
    };
    if text.len() > 120000 {
        return Err(large());
    }
    if text.trim().is_empty() || text.contains('\0') {
        return Err(AppError::Validation(
            "No readable text found. Scanned files require OCR first.".into(),
        ));
    }
    Ok(text)
}
#[test]
fn document_limits() {
    assert_eq!(extract("test.md", b"# Hello").unwrap(), "# Hello");
    assert!(extract("test.pdf", b"invalid").is_err());
    assert!(extract("test.doc", b"unsupported").is_err());
    assert!(extract("test.txt", &vec![65; 120001]).is_err());
}
