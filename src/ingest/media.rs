use std::path::Path;

use super::Extractor;
use id3::TagLike;

/// Extractor for media files (images and audio).
/// Extracts EXIF metadata from images and ID3 tags from audio files.
pub struct MediaExtractor;

impl MediaExtractor {
    pub fn new() -> Self {
        Self
    }
}

impl Default for MediaExtractor {
    fn default() -> Self {
        Self::new()
    }
}

impl Extractor for MediaExtractor {
    fn supports(&self, mime: &str, extension: &str) -> bool {
        // Image files with EXIF support
        if mime.starts_with("image/") || extension == "jpg" || extension == "jpeg" {
            return true;
        }

        // Audio files with ID3 support
        if mime.starts_with("audio/") || matches!(extension, "mp3" | "flac" | "wav" | "m4a" | "aac") {
            return true;
        }

        false
    }

    fn extract(&self, path: &Path) -> anyhow::Result<String> {
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        // Try image extraction first
        if extension == "jpg" || extension == "jpeg" || extension == "png" || extension == "webp" {
            if let Ok(exif_data) = extract_exif(path) {
                if !exif_data.is_empty() {
                    return Ok(exif_data);
                }
            }
        }

        // Try audio extraction
        if extension == "mp3" {
            if let Ok(id3_data) = extract_id3(path) {
                if !id3_data.is_empty() {
                    return Ok(id3_data);
                }
            }
        }

        Ok(String::new())
    }
}

/// Extract EXIF metadata from an image file.
fn extract_exif(path: &Path) -> anyhow::Result<String> {
    let file = fs_err::File::open(path)?;
    let mut bufreader = std::io::BufReader::new(&file);

    let exif_reader = exif::Reader::new();
    let exif = exif_reader.read_from_container(&mut bufreader)?;

    let mut fields = Vec::new();

    // Collect interesting EXIF fields
    let interesting_tags = [
        exif::Tag::Make,
        exif::Tag::Model,
        exif::Tag::DateTimeOriginal,
        exif::Tag::Software,
        exif::Tag::ImageDescription,
        exif::Tag::Artist,
        exif::Tag::Copyright,
        exif::Tag::ExposureTime,
        exif::Tag::FNumber,
        exif::Tag::ISOSpeed,
        exif::Tag::FocalLength,
        exif::Tag::GPSLatitude,
        exif::Tag::GPSLongitude,
        exif::Tag::ImageWidth,
        exif::Tag::ImageLength,
    ];

    for tag in interesting_tags.iter() {
        if let Some(field) = exif.get_field(*tag, exif::In::PRIMARY) {
            fields.push(format!("{}: {}", field.tag.to_string(), field.display_value()));
        }
    }

    Ok(fields.join("\n"))
}

/// Extract ID3 tags from an MP3 file.
fn extract_id3(path: &Path) -> anyhow::Result<String> {
    let tag = id3::Tag::read_from_path(path)?;

    let mut fields = Vec::new();

    if let Some(title) = tag.title() {
        fields.push(format!("Title: {}", title));
    }
    if let Some(artist) = tag.artist() {
        fields.push(format!("Artist: {}", artist));
    }
    if let Some(album) = tag.album() {
        fields.push(format!("Album: {}", album));
    }
    if let Some(year) = tag.year() {
        fields.push(format!("Year: {}", year));
    }
    if let Some(genre) = tag.genre() {
        fields.push(format!("Genre: {}", genre));
    }
    if let Some(track) = tag.track() {
        fields.push(format!("Track: {}", track));
    }
    if let Some(disc) = tag.disc() {
        fields.push(format!("Disc: {}", disc));
    }

    // Add comments
    for comment in tag.comments() {
        if !comment.text.is_empty() {
            fields.push(format!("Comment: {}", comment.text));
        }
    }

    Ok(fields.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_supports() {
        let extractor = MediaExtractor::new();

        // Images
        assert!(extractor.supports("image/jpeg", "jpg"));
        assert!(extractor.supports("image/jpeg", "jpeg"));
        assert!(extractor.supports("image/png", "png"));
        assert!(extractor.supports("image/webp", "webp"));

        // Audio
        assert!(extractor.supports("audio/mpeg", "mp3"));
        assert!(extractor.supports("audio/flac", "flac"));
        assert!(extractor.supports("audio/wav", "wav"));

        // Unsupported
        assert!(!extractor.supports("application/pdf", "pdf"));
        assert!(!extractor.supports("text/plain", "txt"));
    }
}