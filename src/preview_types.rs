// SPDX-License-Identifier: MPL-2.0
//! Shared by the resource compiler and runtime. Keep names in the same
//! uppercase form as Row::kind. Settings store extensions, never control IDs.
pub const OFFICE: &[&str] = &["DOCX", "DOC", "XLSX", "XLS", "PPTX", "PPT"];
pub const VISUAL: &[&str] = &[
    "JPG", "JPEG", "JFIF", "PNG", "GIF", "BMP", "TIF", "TIFF", "PDF",
];
pub const TEXT: &[&str] = &[
    "TXT", "LOG", "MD", "CSV", "TSV", "JSON", "XML", "HTML", "HTM", "SRT", "INI", "CFG", "YAML",
    "YML", "TOML",
];
pub const CODE: &[&str] = &[
    "C", "CPP", "H", "CS", "JAVA", "JS", "TS", "CSS", "SVG", "SQL", "PY", "RS", "PS1", "BAT", "SH",
];
pub const VIDEO: &[&str] = &[
    "MP4", "M4V", "MOV", "MKV", "AVI", "WMV", "WEBM", "MPG", "MPEG", "M2TS",
];
pub const AUDIO: &[&str] = &[
    "MP3", "WAV", "M4A", "AAC", "FLAC", "WMA", "OGG", "OPUS", "AIFF", "AIF",
];
pub const GROUPS: [&[&str]; 6] = [OFFICE, VISUAL, TEXT, CODE, VIDEO, AUDIO];

pub fn heading(group: usize) -> i32 {
    if group < 4 {
        117 + group as i32
    } else {
        121 + group as i32
    }
}
pub fn item(group: usize, index: usize) -> i32 {
    300 + (group * 50 + index) as i32
}
