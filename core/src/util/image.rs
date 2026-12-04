#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageType {
    Avif,
    Gif,
    Heif,
    Jpeg,
    Jxl,
    Png,
    Webp,
}

impl ImageType {
    #[must_use]
    pub fn mime(self) -> &'static str {
        match self {
            Self::Avif => "image/avif",
            Self::Gif => "image/gif",
            Self::Heif => "image/heif",
            Self::Jpeg => "image/jpeg",
            Self::Jxl => "image/jxl",
            Self::Png => "image/png",
            Self::Webp => "image/webp",
        }
    }

    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Avif => "avif",
            Self::Gif => "gif",
            Self::Heif => "heif",
            Self::Jpeg => "jpg",
            Self::Jxl => "jxl",
            Self::Png => "png",
            Self::Webp => "webp",
        }
    }
}

#[must_use]
pub fn find_image_type(bytes: &[u8]) -> Option<ImageType> {
    if bytes.is_empty() {
        return None;
    }
    let mut head = [0u8; 12];
    let length = bytes.len().min(head.len());
    head[..length].copy_from_slice(&bytes[..length]);
    if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(ImageType::Jpeg);
    }
    if head.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        return Some(ImageType::Png);
    }
    if head.starts_with(b"GIF8") {
        return Some(ImageType::Gif);
    }
    if head.starts_with(b"RIFF") {
        return Some(ImageType::Webp);
    }
    let brand = &head[4..12];
    if brand == b"ftypavif" || brand == b"ftypavis" {
        return Some(ImageType::Avif);
    }
    if brand == b"ftypheic"
        || brand == b"ftypmif1"
        || brand == b"ftypmsf1"
        || brand == b"ftypheis"
        || brand == b"ftyphevc"
    {
        return Some(ImageType::Heif);
    }
    if head.starts_with(&[0xFF, 0x0A]) {
        return Some(ImageType::Jxl);
    }
    if head
        == [
            0x00, 0x00, 0x00, 0x0C, 0x4A, 0x58, 0x4C, 0x20, 0x0D, 0x0A, 0x87, 0x0A,
        ]
    {
        return Some(ImageType::Jxl);
    }
    None
}

fn is_image_extension(extension: &str) -> bool {
    matches!(
        extension,
        "gif"
            | "jpeg"
            | "jpg"
            | "jpe"
            | "jfif"
            | "png"
            | "bmp"
            | "svg"
            | "tif"
            | "tiff"
            | "xbm"
            | "xpm"
            | "webp"
    )
}

#[must_use]
pub fn is_image(name: &str, bytes: Option<&[u8]>) -> bool {
    let named_image = name
        .rsplit_once('.')
        .is_some_and(|(_, extension)| is_image_extension(&extension.to_ascii_lowercase()));
    if named_image {
        return true;
    }
    bytes.and_then(find_image_type).is_some()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::{ImageType, find_image_type, is_image};

    const MAGICS: &[(&[u8], Option<ImageType>)] = &[
        (
            &[0xFF, 0xD8, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            Some(ImageType::Jpeg),
        ),
        (
            &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A],
            Some(ImageType::Png),
        ),
        (b"GIF89a", Some(ImageType::Gif)),
        (b"RIFFxxxxWEBP", Some(ImageType::Webp)),
        (
            &[0, 0, 0, 24, 102, 116, 121, 112, 97, 118, 105, 102],
            Some(ImageType::Avif),
        ),
        (
            &[0, 0, 0, 24, 102, 116, 121, 112, 97, 118, 105, 115],
            Some(ImageType::Avif),
        ),
        (&[0, 0, 0, 24, 102, 116, 121, 112, 105, 115, 111, 109], None),
        (
            &[0, 0, 0, 24, 102, 116, 121, 112, 104, 101, 105, 99],
            Some(ImageType::Heif),
        ),
        (
            &[0, 0, 0, 24, 102, 116, 121, 112, 109, 105, 102, 49],
            Some(ImageType::Heif),
        ),
        (
            &[0, 0, 0, 24, 102, 116, 121, 112, 109, 115, 102, 49],
            Some(ImageType::Heif),
        ),
        (
            &[0, 0, 0, 24, 102, 116, 121, 112, 104, 101, 105, 115],
            Some(ImageType::Heif),
        ),
        (
            &[0, 0, 0, 24, 102, 116, 121, 112, 104, 101, 118, 99],
            Some(ImageType::Heif),
        ),
        (&[0xFF, 0x0A], Some(ImageType::Jxl)),
        (
            &[0, 0, 0, 12, 74, 88, 76, 32, 13, 10, 0x87, 10],
            Some(ImageType::Jxl),
        ),
        (&[0xFF, 0xD8, 0xFF], Some(ImageType::Jpeg)),
        (&[0xFF, 0xD8], None),
        (&[], None),
        (&[0xFF], None),
        (
            &[0, 0, 0, 24, 102, 116, 121, 112, 97, 118, 105, 102, 1],
            Some(ImageType::Avif),
        ),
        (&[0, 0, 0, 24, 102, 116, 121, 112, 97, 118, 105, 101], None),
        (&[0, 0, 0, 24, 102, 116, 121, 112], None),
    ];

    #[test]
    fn detects_magic_bytes_like_original() {
        for &(bytes, expected) in MAGICS {
            assert_eq!(find_image_type(bytes), expected, "{bytes:?}");
        }
    }

    #[test]
    fn detects_original_test_resources() {
        let resources =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../server/src/test/resources");
        let cases = [
            ("dice.jxl", ImageType::Jxl),
            ("fox.profile0.8bpc.yuv420.avif", ImageType::Avif),
            ("sample1.heif", ImageType::Heif),
        ];
        for (file, expected) in cases {
            let bytes = fs::read(resources.join(file)).expect("test resource");
            assert_eq!(find_image_type(&bytes), Some(expected), "{file}");
        }
    }

    #[test]
    fn maps_mime_and_extension() {
        let cases = [
            (ImageType::Avif, "image/avif", "avif"),
            (ImageType::Gif, "image/gif", "gif"),
            (ImageType::Heif, "image/heif", "heif"),
            (ImageType::Jpeg, "image/jpeg", "jpg"),
            (ImageType::Jxl, "image/jxl", "jxl"),
            (ImageType::Png, "image/png", "png"),
            (ImageType::Webp, "image/webp", "webp"),
        ];
        for (kind, mime, extension) in cases {
            assert_eq!(kind.mime(), mime);
            assert_eq!(kind.extension(), extension);
        }
    }

    #[test]
    fn detects_images_by_name_or_bytes_like_original() {
        for name in [
            "x.png",
            "x.PNG",
            "x.jpeg",
            "x.jpg",
            "x.jpe",
            "x.gif",
            "x.webp",
            "x.bmp",
            "x.svg",
            "x.tiff",
            "x.tif",
            "x.xbm",
            "x.xpm",
            "x.jfif",
            "x.JPG",
            "dir/x.png",
            "x.PnG",
        ] {
            assert!(is_image(name, None), "{name}");
        }
        for name in [
            "x.avif",
            "x.heif",
            "x.jxl",
            "x.txt",
            "001",
            "x.png?x=1",
            "x.tar.gz",
            "x",
        ] {
            assert!(!is_image(name, None), "{name}");
        }
        let avis = [0, 0, 0, 24, 102, 116, 121, 112, 97, 118, 105, 115];
        assert!(is_image("001", Some(&avis)));
        assert!(is_image("x.avif", Some(&avis)));
        assert!(!is_image("x.txt", None));
        assert!(!is_image("001", None));
    }
}
