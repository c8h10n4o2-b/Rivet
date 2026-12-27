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
pub const GROUPS: [&[&str]; 4] = [OFFICE, VISUAL, TEXT, CODE];

pub fn heading(group: usize) -> i32 {
    117 + group as i32
}
pub fn item(group: usize, index: usize) -> i32 {
    300 + (group * 50 + index) as i32
}
