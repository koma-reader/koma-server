const MIME_TYPES: &[(&str, &str)] = &[
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("png", "image/png"),
    ("webp", "image/webp"),
    ("gif", "image/gif"),
    ("avif", "image/avif"),
    ("jxl", "image/jxl"),
    ("bmp", "image/x-ms-bmp"),
    ("tiff", "image/tiff"),
    ("svg", "image/svg+xml"),
    ("zip", "application/zip"),
    ("cur", "image/ico"),
    ("psd", "image/x-photoshop"),
    ("ico", "image/x-icon"),
    ("tif", "image/tiff"),
    ("jpe", "image/jpeg"),
    ("heif", "image/heif"),
    ("ppm", "image/x-portable-pixmap"),
    ("xbm", "image/x-xbitmap"),
    ("svgz", "image/svg+xml"),
    ("wbmp", "image/vnd.wap.wbmp"),
    ("dng", "image/x-adobe-dng"),
    ("cr2", "image/x-canon-cr2"),
    ("nef", "image/x-nikon-nef"),
    ("arw", "image/x-sony-arw"),
    ("raf", "image/x-fuji-raf"),
    ("ras", "image/x-cmu-raster"),
    ("pcx", "image/pcx"),
    ("djvu", "image/vnd.djvu"),
    ("jng", "image/x-jng"),
    ("pgm", "image/x-portable-graymap"),
    ("pbm", "image/x-portable-bitmap"),
    ("pnm", "image/x-portable-anymap"),
    ("xpm", "image/x-xpixmap"),
    ("xwd", "image/x-xwindowdump"),
    ("cdr", "image/x-coreldraw"),
    ("rgb", "image/x-rgb"),
    ("pat", "image/x-coreldrawpattern"),
    ("cpt", "image/x-corelphotopaint"),
    ("srw", "image/x-samsung-srw"),
    ("orf", "image/x-olympus-orf"),
    ("rw2", "image/x-panasonic-rw2"),
    ("pef", "image/x-pentax-pef"),
    ("nrw", "image/x-nikon-nrw"),
    ("art", "image/x-jg"),
    ("ief", "image/ief"),
    ("epub", "application/epub+zip"),
    ("pdf", "application/pdf"),
    ("mp4", "video/mp4"),
    ("txt", "text/plain"),
];

#[must_use]
pub fn mime_from_extension(extension: &str) -> Option<&'static str> {
    let lower = extension.to_lowercase();
    MIME_TYPES
        .iter()
        .find(|(known, _)| *known == lower)
        .map(|(_, mime)| *mime)
}

#[must_use]
pub fn mime_or_image_fallback(extension: &str) -> String {
    mime_from_extension(extension).map_or_else(|| format!("image/{extension}"), str::to_string)
}
