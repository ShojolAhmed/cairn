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
pub async fn prepare(files: Vec<Attachment>) -> AppResult<Vec<Attachment>> {
    if files.len() > 4 || files.iter().map(|f| f.data.len()).sum::<usize>() > 16_000_000 {
        return Err(AppError::Validation(
            "Attach up to four files totaling 12 MB.".into(),
        ));
    }
    tokio::task::spawn_blocking(move || {
        for file in &files {
            let bytes = STANDARD.decode(&file.data).map_err(|_| invalid())?;
            if file.name.len() > 512 || bytes.len() > 10_000_000 {
                return Err(invalid());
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
        name: "fake.png".into(),
        mime: "image/png".into(),
        data: STANDARD.encode("bad"),
    };
    assert!(prepare(vec![file]).await.is_err());
}
