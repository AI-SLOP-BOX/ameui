use super::*;

pub(crate) fn android_mime_spec_for_filters(
    filters: &[FileDialogFilter],
) -> (&'static str, Vec<&'static str>) {
    let mut exact = Vec::new();
    for ext in filters.iter().flat_map(|f| f.extensions.iter()) {
        let ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
        let mime = match ext.as_str() {
            "" => continue,
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "bmp" => "image/bmp",
            "svg" => "image/svg+xml",
            "mp4" => "video/mp4",
            "mov" => "video/quicktime",
            "mkv" => "video/x-matroska",
            "webm" => "video/webm",
            "avi" => "video/x-msvideo",
            "mp3" => "audio/mpeg",
            "wav" => "audio/wav",
            "ogg" => "audio/ogg",
            "flac" => "audio/flac",
            "m4a" => "audio/mp4",
            "txt" | "rs" | "ame" => "text/plain",
            "md" => "text/markdown",
            "csv" => "text/csv",
            "json" => "application/json",
            "toml" => "application/toml",
            "yaml" | "yml" => "application/yaml",
            "pdf" => "application/pdf",
            _ => return ("*/*", Vec::new()),
        };
        if !exact.contains(&mime) {
            exact.push(mime);
        }
    }
    match exact.as_slice() {
        [] => ("*/*", Vec::new()),
        [single] => (*single, Vec::new()),
        _ => (android_mime_type_for_filters(filters), exact),
    }
}

/// Returns exact deduplicated MIME types for Android `EXTRA_MIME_TYPES`.
pub(crate) fn android_exact_mime_types_for_filters(
    filters: &[FileDialogFilter],
) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for ext in filters
        .iter()
        .flat_map(|f| f.extensions.iter())
        .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|e| !e.is_empty())
    {
        let mime = exact_mime_for_ext(&ext);
        if mime == "*/*" {
            return vec!["*/*"];
        }
        if !out.contains(&mime) {
            out.push(mime);
        }
    }
    if out.is_empty() { vec!["*/*"] } else { out }
}

fn exact_mime_for_ext(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "avi" => "video/x-msvideo",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        "m4a" => "audio/mp4",
        "csv" => "text/csv",
        "json" => "application/json",
        "pdf" => "application/pdf",
        "txt" | "md" | "toml" | "yaml" | "yml" | "rs" | "ame" => "text/plain",
        _ => "*/*",
    }
}

pub(crate) fn android_mime_type_for_filters(filters: &[FileDialogFilter]) -> &'static str {
    let exact = android_exact_mime_types_for_filters(filters);
    if exact.len() == 1 {
        return exact[0];
    }
    let mut exts = filters
        .iter()
        .flat_map(|f| f.extensions.iter())
        .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|e| !e.is_empty());
    let Some(first) = exts.next() else {
        return "*/*";
    };
    let first_cat = mime_category_for_ext(&first);
    for ext in exts {
        if mime_category_for_ext(&ext) != first_cat {
            return "*/*";
        }
    }
    first_cat
}

fn mime_category_for_ext(ext: &str) -> &'static str {
    match ext {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" => "image/*",
        "mp4" | "mov" | "mkv" | "webm" | "avi" => "video/*",
        "mp3" | "wav" | "ogg" | "flac" | "m4a" => "audio/*",
        "txt" | "md" | "csv" | "json" | "toml" | "yaml" | "yml" | "rs" | "ame" => "text/*",
        "pdf" => "application/pdf",
        _ => "*/*",
    }
}
