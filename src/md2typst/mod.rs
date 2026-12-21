mod assets;
pub mod frontmatter;
pub mod http;
pub mod mermaid;
pub mod parser;
pub mod pipeline;
pub mod remote_images;
pub mod templates;
pub mod typst;

pub use frontmatter::PageMargin;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MermaidThemeId {
    #[default]
    FormalBlue,
    ModernIndigo,
    ClaudeWarm,
    CleanSlate,
    InkVermilion,
    ResearchBurgundy,
    FieldMoss,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TemplateLabels {
    pub toc: String,
    pub note: String,
    pub tip: String,
    pub important: String,
    pub warning: String,
    pub caution: String,
    pub author: String,
    pub date: String,
    pub version: String,
    pub organization: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TemplateDefaults {
    pub show_cover: bool,
    pub show_toc: bool,
    pub toc_depth: u8,
    pub shift_headings: bool,
    pub chapter_break: bool,
    pub print_friendly: bool,
    pub paper: String,
    pub margin: Option<PageMargin>,
    pub review_nav_to_quote: bool,
    pub mermaid_theme: MermaidThemeId,
}

impl Default for TemplateDefaults {
    fn default() -> Self {
        Self {
            show_cover: true,
            show_toc: true,
            toc_depth: 2,
            shift_headings: true,
            chapter_break: false,
            print_friendly: false,
            paper: String::new(),
            margin: None,
            review_nav_to_quote: false,
            mermaid_theme: MermaidThemeId::FormalBlue,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateConfig {
    pub id: String,
    pub base_template: String,
    pub name: String,
    pub name_en: String,
    pub description: String,
    pub description_en: String,
    pub version: String,
    pub author: String,
    pub tags: Vec<String>,
    pub tags_en: Vec<String>,
    pub builtin: bool,
    pub entry: String,
    pub dir_path: Option<std::path::PathBuf>,
    pub has_placeholders: bool,
    pub defaults: TemplateDefaults,
    pub labels: TemplateLabels,
    pub labels_en: TemplateLabels,
}

impl TemplateConfig {
    pub fn display_name(&self) -> &str {
        self.display_name_for(crate::i18n::language().is_english())
    }

    pub fn display_name_for(&self, english: bool) -> &str {
        if english && !self.name_en.is_empty() {
            &self.name_en
        } else {
            &self.name
        }
    }

    pub fn display_description(&self) -> &str {
        self.display_description_for(crate::i18n::language().is_english())
    }

    pub fn display_description_for(&self, english: bool) -> &str {
        if english && !self.description_en.is_empty() {
            &self.description_en
        } else {
            &self.description
        }
    }

    pub fn display_tags(&self) -> &[String] {
        self.display_tags_for(crate::i18n::language().is_english())
    }

    pub fn display_tags_for(&self, english: bool) -> &[String] {
        if english && !self.tags_en.is_empty() {
            &self.tags_en
        } else {
            &self.tags
        }
    }

    pub fn display_author(&self) -> &str {
        self.display_author_for(crate::i18n::language().is_english())
    }

    pub fn display_author_for(&self, english: bool) -> &str {
        if english {
            match self.author.as_str() {
                "自定义" => "Custom",
                "用户导入" => "Imported",
                _ => &self.author,
            }
        } else {
            &self.author
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PdfLayout {
    pub number_figures: Option<bool>,
    pub duplex: bool,
    pub spacious: bool,
    pub header: String,
    pub page_numbers: Option<bool>,
    pub document_id: String,
    pub revisions: Vec<[String; 4]>,
    pub wrap_code: Option<bool>,
    pub code_language: Option<bool>,
    pub line_numbers: bool,
    pub monochrome: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentMetadata {
    pub title: String,
    pub subtitle: String,
    pub author: String,
    pub date: String,
    pub version: String,
    pub organization: String,
    pub status: String,
    pub show_cover: bool,
    pub show_toc: bool,
    pub toc_depth: u8,
    pub shift_headings: bool,
    pub lang: String,
    pub paper: String,
    pub margin: Option<PageMargin>,
    pub chapter_break: Option<bool>,
    pub print_friendly: Option<bool>,
    pub title_mode: String,
    pub compact: Option<bool>,
    pub layout: PdfLayout,
}

impl Default for DocumentMetadata {
    fn default() -> Self {
        Self {
            title: String::new(),
            subtitle: String::new(),
            author: String::new(),
            date: format_today_cn(),
            version: String::new(),
            organization: String::new(),
            status: String::new(),
            show_cover: true,
            show_toc: true,
            toc_depth: 2,
            shift_headings: true,
            lang: String::new(),
            paper: String::new(),
            margin: None,
            chapter_break: None,
            print_friendly: None,
            title_mode: String::new(),
            compact: None,
            layout: PdfLayout::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileInspection {
    pub file_path: std::path::PathBuf,
    pub file_name: String,
    pub metadata: DocumentMetadata,
    pub layout_overrides: LayoutOverrides,
    pub mermaid_count: usize,
    pub image_count: usize,
    pub word_count: usize,
}

/// Values explicitly set in frontmatter or edited in the queue take
/// precedence over the defaults of a newly selected template.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LayoutOverrides {
    pub show_cover: bool,
    pub show_toc: bool,
    pub toc_depth: bool,
    pub shift_headings: bool,
}

impl LayoutOverrides {
    pub const ALL: Self = Self {
        show_cover: true,
        show_toc: true,
        toc_depth: true,
        shift_headings: true,
    };

    pub fn apply_defaults(self, meta: &mut DocumentMetadata, defaults: &TemplateDefaults) {
        if !self.show_cover {
            meta.show_cover = defaults.show_cover;
        }
        if !self.show_toc {
            meta.show_toc = defaults.show_toc;
        }
        if !self.toc_depth {
            meta.toc_depth = defaults.toc_depth.clamp(1, 4);
        }
        if !self.shift_headings {
            meta.shift_headings = defaults.shift_headings;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Error,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticItem {
    pub severity: DiagnosticSeverity,
    pub message: String,
    pub file: Option<String>,
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub hint: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageKind {
    Inspect,
    Markdown,
    Mermaid,
    Template,
    Typst,
    Done,
    Cancelled,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventLevel {
    Info,
    Warn,
    Error,
    Success,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StageEvent {
    pub file_path: std::path::PathBuf,
    pub stage: StageKind,
    pub message: String,
    pub level: EventLevel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypstSource {
    Configured,
    PortableTools,
    DataTools,
    Path,
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypstStatus {
    pub available: bool,
    pub path: String,
    pub version: String,
    pub source: TypstSource,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversionOptions {
    pub template_id: String,
    pub metadata: DocumentMetadata,
    pub output_mode: crate::preferences::MarkdownOutputMode,
    pub custom_output_dir: String,
    pub keep_typst: bool,
    pub mermaid_scale: u8,
    pub typst_path: String,
    pub browser_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConversionOutcome {
    Done,
    Failed(String),
    Cancelled,
}

#[derive(Clone, Debug)]
pub struct ConversionResult {
    pub outcome: ConversionOutcome,
    pub typ_path: Option<std::path::PathBuf>,
    pub pdf_path: Option<std::path::PathBuf>,
    pub assets_dir: Option<std::path::PathBuf>,
    pub diagnostics: Vec<DiagnosticItem>,
}

pub fn is_markdown_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
}

/// Unlike open-document identity, output reservations include paths that may not
/// exist yet. Treat case variants conservatively on default macOS volumes too.
pub(crate) fn same_output_path(a: &Path, b: &Path) -> bool {
    crate::session::same_path(a, b)
        || (cfg!(target_os = "macos")
            && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase())
}

pub fn format_today_cn() -> String {
    #[cfg(windows)]
    {
        #[repr(C)]
        #[derive(Default)]
        struct SystemTime {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetLocalTime(system_time: *mut SystemTime);
        }
        let mut st = SystemTime::default();
        unsafe { GetLocalTime(&mut st) };
        if st.year > 0 {
            return format!("{} 年 {} 月 {} 日", st.year, st.month, st.day);
        }
    }
    #[cfg(unix)]
    {
        let mut now: libc::time_t = 0;
        unsafe { libc::time(&mut now) };
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        let ptr = unsafe { libc::localtime_r(&now, &mut tm) };
        if !ptr.is_null() {
            return format!(
                "{} 年 {} 月 {} 日",
                tm.tm_year + 1900,
                tm.tm_mon + 1,
                tm.tm_mday
            );
        }
    }
    "2026 年 1 月 1 日".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_markdown_extensions_case_insensitively() {
        assert!(is_markdown_path(Path::new("spec.md")));
        assert!(is_markdown_path(Path::new("README.MD")));
        assert!(is_markdown_path(Path::new("notes.Markdown")));
        assert!(!is_markdown_path(Path::new("doc.pdf")));
        assert!(!is_markdown_path(Path::new("doc.typ")));
    }

    #[test]
    fn formats_local_chinese_date() {
        let today = format_today_cn();
        assert!(today.contains('年') && today.contains('月') && today.contains('日'));
    }
}
