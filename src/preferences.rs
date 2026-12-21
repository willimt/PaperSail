use crate::i18n::tr;
use serde::{Deserialize, Serialize};
use std::{
    env, fs, io,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

mod theme;
pub(crate) use theme::CustomTheme;
#[cfg(test)]
pub(crate) use theme::has_text_contrast;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Palette {
    #[default]
    Zed,
    Fresh,
    Ink,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HighlightColor {
    #[default]
    Yellow,
    Green,
    Pink,
}

impl HighlightColor {
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::Yellow => [255, 213, 74],
            Self::Green => [114, 211, 154],
            Self::Pink => [247, 151, 176],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewMode {
    #[default]
    Continuous,
    Single,
    Facing,
    Cover,
}

impl ViewMode {
    pub(crate) const ALL: [Self; 4] = [Self::Continuous, Self::Single, Self::Facing, Self::Cover];

    pub(crate) fn label(self) -> &'static str {
        tr(self.source_label())
    }

    pub(crate) const fn source_label(self) -> &'static str {
        match self {
            Self::Continuous => "连续滚动",
            Self::Single => "单页浏览",
            Self::Facing => "双页并排",
            Self::Cover => "双页并排 · 单独显示封面",
        }
    }

    pub(crate) const fn shortcut_action(self) -> crate::shortcuts::ShortcutAction {
        match self {
            Self::Continuous => crate::shortcuts::ShortcutAction::ViewContinuous,
            Self::Single => crate::shortcuts::ShortcutAction::ViewSingle,
            Self::Facing => crate::shortcuts::ShortcutAction::ViewFacing,
            Self::Cover => crate::shortcuts::ShortcutAction::ViewCover,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkdownOutputMode {
    #[default]
    SameDir,
    CustomDir,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MarkdownPreferences {
    pub typst_path: String,
    pub browser_path: String,
    pub default_template_id: String,
    pub output_mode: MarkdownOutputMode,
    pub custom_output_dir: String,
    pub keep_typst: bool,
    pub open_after_convert: bool,
    pub mermaid_scale: u8,
}

impl Default for MarkdownPreferences {
    fn default() -> Self {
        Self {
            typst_path: String::new(),
            browser_path: String::new(),
            default_template_id: "formal-spec".into(),
            output_mode: MarkdownOutputMode::SameDir,
            custom_output_dir: String::new(),
            keep_typst: true,
            open_after_convert: true,
            mermaid_scale: 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiTargetLanguage {
    #[default]
    Auto,
    ZhCn,
    En,
}

impl AiTargetLanguage {
    pub(crate) const ALL: [Self; 3] = [Self::Auto, Self::ZhCn, Self::En];

    pub(crate) const fn source_label(self) -> &'static str {
        match self {
            Self::Auto => "自动互译",
            Self::ZhCn => "简体中文",
            Self::En => "English",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiOcrEngine {
    #[default]
    WindowsLocal,
    AiVision,
}

impl AiOcrEngine {
    pub(crate) const ALL: [Self; 2] = [Self::WindowsLocal, Self::AiVision];

    pub(crate) const fn source_label(self) -> &'static str {
        match self {
            Self::WindowsLocal => {
                if cfg!(target_os = "macos") {
                    "Apple Vision 本地 OCR"
                } else if cfg!(target_os = "linux") {
                    "Tesseract 本地 OCR"
                } else {
                    "Windows 本地 OCR"
                }
            }
            Self::AiVision => "AI 视觉模型",
        }
    }
}

pub(crate) fn default_ui_font() -> &'static str {
    if cfg!(target_os = "macos") {
        ".SystemUIFont"
    } else if cfg!(target_os = "linux") {
        "Sans"
    } else {
        "Segoe UI"
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiPreferences {
    pub base_url: String,
    pub model: String,
    pub target_language: AiTargetLanguage,
    pub system_prompt: String,
    pub selection_toolbar: bool,
    pub open_in_sidebar: bool,
    pub ocr_engine: AiOcrEngine,
    pub ocr_language: String,
    pub vision_model: String,
    pub sidebar_width: Option<u16>,
    pub timeout_secs: u16,
}

impl Default for AiPreferences {
    fn default() -> Self {
        Self {
            base_url: String::new(),
            model: String::new(),
            target_language: AiTargetLanguage::Auto,
            system_prompt: String::new(),
            selection_toolbar: true,
            open_in_sidebar: false,
            ocr_engine: AiOcrEngine::WindowsLocal,
            ocr_language: String::new(),
            vision_model: String::new(),
            sidebar_width: None,
            timeout_secs: 60,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub ui_font: String,
    pub ui_font_size: f32,
    pub language: crate::i18n::Language,
    pub update_feed: String,
    pub auto_check_updates: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped_update_version: Option<String>,
    pub palette: Palette,
    pub custom_theme: CustomTheme,
    pub appearance: Appearance,
    pub default_zoom: u16,
    pub default_view: ViewMode,
    pub enhance_text: bool,
    pub lcd_text: bool,
    pub sidebar_width: Option<u16>,
    pub highlight_color: HighlightColor,
    pub pen_color: usize,
    pub thick_pen: bool,
    pub signature_slot: usize,
    pub remember_position: bool,
    pub restore_on_startup: bool,
    pub lookup_enabled: bool,
    pub show_phonetic: bool,
    pub match_lemma: bool,
    pub markdown: MarkdownPreferences,
    pub ai: AiPreferences,
    #[serde(
        default,
        skip_serializing_if = "crate::shortcuts::ShortcutOverrides::is_empty"
    )]
    pub shortcuts: crate::shortcuts::ShortcutOverrides,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            ui_font: default_ui_font().into(),
            ui_font_size: 10.,
            language: crate::i18n::Language::default(),
            update_feed: crate::update::default_feed().into(),
            auto_check_updates: true,
            skipped_update_version: None,
            palette: Palette::Zed,
            custom_theme: CustomTheme::default(),
            appearance: Appearance::System,
            default_zoom: 100,
            default_view: ViewMode::Continuous,
            enhance_text: true,
            lcd_text: false,
            sidebar_width: None,
            highlight_color: HighlightColor::Yellow,
            pen_color: 0,
            thick_pen: false,
            signature_slot: 0,
            remember_position: true,
            restore_on_startup: true,
            lookup_enabled: false,
            show_phonetic: true,
            match_lemma: true,
            markdown: MarkdownPreferences::default(),
            ai: AiPreferences::default(),
            shortcuts: Default::default(),
        }
    }
}

pub fn data_dir() -> Result<PathBuf, String> {
    static DIRECTORY: OnceLock<PathBuf> = OnceLock::new();
    if let Some(dir) = DIRECTORY.get() {
        return Ok(dir.clone());
    }
    let dir = resolve_data_dir()?;
    Ok(DIRECTORY.get_or_init(|| dir).clone())
}

const USER_FILES: &[&str] = &[
    "session.json",
    "preferences.json",
    "window-state.json",
    "bookmarks.json",
];
const AUXILIARY_FILES: &[&str] = &[
    "last-update-check",
    "ecdict-en-zh-v1.tsv",
    "session.invalid.json",
    "ai-secret.bin",
];
const CUSTOM_DICTIONARIES: [&str; 2] = ["dictionary.local", "dictionary.tsv"];
pub(crate) const SIGNATURE_FILES: [&str; 3] = [
    "handwritten-signature.json",
    "handwritten-signature-2.json",
    "handwritten-signature-3.json",
];
// These migration markers are persisted across releases and are shared with older clients.
const FALLBACK_MARKER: &str = ".paperripple-fallback";
const PROFILE_VERSION: &[u8] = b"2";
const FALLBACK_PENDING: &str = ".paperripple-migration-pending";
const BRAND_MARKER: &str = ".papersail-profile-migration";
const FOLIO_MARKER: &str = ".folioferry-profile-migration";
const BRAND_COMPLETE: &[u8] = b"1";

#[cfg(windows)]
fn shell_folder(
    id: &windows::core::GUID,
    flags: windows::Win32::UI::Shell::KNOWN_FOLDER_FLAG,
) -> Option<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::SHGetKnownFolderPath};
    // The shell allocates a NUL-terminated path for this process's user token.
    unsafe {
        let path = SHGetKnownFolderPath(id, flags, None).ok()?;
        let result = OsString::from_wide(path.as_wide());
        CoTaskMemFree(Some(path.as_ptr().cast()));
        Some(PathBuf::from(result))
    }
}

#[cfg(windows)]
fn portable_directory(exe_dir: &Path) -> Option<ProfileDirectory> {
    crate::update::launcher_at(exe_dir)?;
    let sid = current_user_sid()?;
    Some(ProfileDirectory {
        current: exe_dir.join("PaperSailData").join(&sid),
        previous: exe_dir.join("FolioFerryData").join(&sid),
        original: exe_dir.join("PaperRippleData").join(&sid),
    })
}

#[derive(PartialEq, Eq)]
struct ProfileDirectory {
    current: PathBuf,
    previous: PathBuf,
    original: PathBuf,
}

impl ProfileDirectory {
    fn stored(&self) -> &Path {
        if self.current.is_dir()
            && (has_data(&self.current) || self.migration_complete().unwrap_or(false))
        {
            return &self.current;
        }
        let Ok(sources) = self.predecessors() else {
            // Keep a partially migrated profile visible so the selected location can report the error.
            return if has_profile(&self.previous) {
                &self.previous
            } else {
                &self.current
            };
        };
        Self::active_predecessor(&sources).unwrap_or(&self.current)
    }

    fn active_predecessor<'a>(sources: &[&'a Path]) -> Option<&'a Path> {
        sources
            .iter()
            .copied()
            .find(|path| has_data(path))
            .or_else(|| sources.first().copied())
    }

    fn predecessors(&self) -> io::Result<Vec<&Path>> {
        let mut sources = Vec::new();
        if has_profile(&self.previous) {
            sources.push(self.previous.as_path());
        }
        // Once FolioFerry imported PaperRipple, files deleted there must stay deleted.
        match fs::read(self.previous.join(FOLIO_MARKER)) {
            Ok(state) if state == BRAND_COMPLETE => return Ok(sources),
            Ok(_) if !self.original.try_exists()? => {
                return Err(io::Error::other(tr("数据迁移尚未完成，源目录暂时不可用。")));
            }
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => (),
        }
        if has_profile(&self.original) {
            sources.push(self.original.as_path());
        }
        Ok(sources)
    }

    fn migration_complete(&self) -> io::Result<bool> {
        match fs::read(self.current.join(BRAND_MARKER)) {
            Ok(state) => Ok(state == BRAND_COMPLETE),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    fn migrate_name(&self) -> io::Result<()> {
        let marker = self.current.join(BRAND_MARKER);
        if self.migration_complete()? {
            return Ok(());
        }
        let sources = self.predecessors()?;
        if !marker.is_file() && sources.is_empty() {
            return Ok(());
        }
        let _guard = lock_data_file(&self.current.join("migration.lock"))?;
        if self.migration_complete()? {
            return Ok(());
        }
        if sources.is_empty() {
            return Err(io::Error::other(tr("数据迁移尚未完成，源目录暂时不可用。")));
        }
        // Fallback state belongs to the active profile. Other predecessors may
        // contribute missing user files, but not their unfinished migrations.
        if !has_data(&self.current)
            && let Some(source) = Self::active_predecessor(&sources)
        {
            for name in [FALLBACK_MARKER, FALLBACK_PENDING] {
                copy_if_absent(&source.join(name), &self.current.join(name))?;
            }
        }
        write_atomic(&marker, b"pending")?;
        for source in sources {
            migrate_user_data(source, &self.current, false)?;
        }
        write_atomic(&marker, BRAND_COMPLETE)
    }

    fn copy_to_fallback(&self, target: &Path, backfill: bool) -> io::Result<()> {
        migrate_user_data(&self.current, target, backfill)?;
        if !self.migration_complete()? {
            for source in self.predecessors()? {
                migrate_user_data(source, target, backfill)?;
            }
        }
        Ok(())
    }
}

fn profile_directory(root: PathBuf) -> ProfileDirectory {
    ProfileDirectory {
        current: root.join("PaperSail"),
        previous: root.join("FolioFerry"),
        original: root.join("PaperRipple"),
    }
}

pub(crate) fn data_dir_override() -> Option<std::ffi::OsString> {
    env::var_os("PAPERSAIL_DATA_DIR")
        .or_else(|| env::var_os("FOLIOFERRY_DATA_DIR"))
        .or_else(|| env::var_os("PAPERRIPPLE_DATA_DIR"))
}

#[cfg(windows)]
pub(crate) fn current_user_sid() -> Option<String> {
    use windows::Win32::{
        Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree},
        Security::{
            Authorization::ConvertSidToStringSidW, GetTokenInformation, SECURITY_MAX_SID_SIZE,
            TOKEN_QUERY, TOKEN_USER, TokenUser,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    use windows::core::PWSTR;

    // The token's user SID is variable-length and is returned inside this same aligned buffer.
    #[repr(C)]
    struct UserInfo {
        user: TOKEN_USER,
        sid_bytes: [u8; SECURITY_MAX_SID_SIZE as usize],
    }
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let mut info = std::mem::MaybeUninit::<UserInfo>::uninit();
        let mut length = 0;
        let read = GetTokenInformation(
            token,
            TokenUser,
            Some(info.as_mut_ptr().cast()),
            std::mem::size_of::<UserInfo>() as u32,
            &mut length,
        );
        let _ = CloseHandle(token);
        read.ok()?;
        let sid = (*info.as_ptr()).user.User.Sid;
        let mut ptr = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut ptr).ok()?;
        let id = ptr.to_string();
        let _ = LocalFree(Some(HLOCAL(ptr.as_ptr().cast())));
        id.ok()
    }
}

#[cfg(windows)]
fn same_profile(actual: Option<&Path>, inherited: Option<&Path>) -> bool {
    actual
        .zip(inherited)
        .is_some_and(|(a, b)| a == b || a.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
}

#[cfg(windows)]
fn starts_with_profile_case_insensitive(path: &Path, prefix: &Path) -> bool {
    let mut path_comps = path.components();
    for p_comp in prefix.components() {
        let Some(c_comp) = path_comps.next() else {
            return false;
        };
        if !c_comp.as_os_str().eq_ignore_ascii_case(p_comp.as_os_str()) {
            return false;
        }
    }
    true
}

fn default_user_data_base() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        env::var_os("LOCALAPPDATA").map(PathBuf::from)
    }
    #[cfg(target_os = "macos")]
    {
        env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .map(|h| h.join("Library").join("Application Support"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                env::var_os("HOME")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .map(|h| h.join(".local").join("share"))
            })
    }
}

fn resolve_data_dir() -> Result<PathBuf, String> {
    if let Some(path) = data_dir_override() {
        let path = PathBuf::from(path);
        return path
            .is_absolute()
            .then_some(path)
            .ok_or_else(|| tr("PAPERSAIL_DATA_DIR 必须为绝对路径。").to_string());
    }
    let mut directories = Vec::new();
    #[cfg(windows)]
    {
        use windows::Win32::UI::Shell::{
            FOLDERID_LocalAppData, FOLDERID_LocalAppDataLow, FOLDERID_Profile,
            KF_FLAG_DEFAULT_PATH, KF_FLAG_DONT_VERIFY,
        };
        let profile = shell_folder(
            &FOLDERID_Profile,
            KF_FLAG_DONT_VERIFY | KF_FLAG_DEFAULT_PATH,
        );
        let inherited_profile = env::var_os("USERPROFILE").map(PathBuf::from);
        // Shell redirections can expand %USERPROFILE% from a different account's environment.
        if same_profile(profile.as_deref(), inherited_profile.as_deref()) {
            let known = shell_folder(&FOLDERID_LocalAppData, KF_FLAG_DONT_VERIFY);
            if let Some(legacy) = env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .filter(|path| {
                    profile
                        .as_ref()
                        .is_some_and(|p| starts_with_profile_case_insensitive(path, p))
                })
                .map(profile_directory)
                .filter(|dir| has_profile(dir.stored()))
            {
                directories.push(legacy);
            }
            directories.extend(known.map(profile_directory));
        }
        directories.extend(
            shell_folder(
                &FOLDERID_LocalAppData,
                KF_FLAG_DONT_VERIFY | KF_FLAG_DEFAULT_PATH,
            )
            .or_else(|| profile.as_ref().map(|p| p.join("AppData").join("Local")))
            .map(profile_directory),
        );
        // Windows labels LocalLow for programs launched at low integrity. Use the
        // token's default path here to avoid expanding a different user's environment.
        directories.extend(
            shell_folder(
                &FOLDERID_LocalAppDataLow,
                KF_FLAG_DONT_VERIFY | KF_FLAG_DEFAULT_PATH,
            )
            .map(profile_directory),
        );
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        directories.push(profile_directory(
            home.join("Library").join("Application Support"),
        ));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
        {
            directories.push(profile_directory(xdg));
        } else if let Some(home) = env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
        {
            directories.push(profile_directory(home.join(".local").join("share")));
        }
    }
    directories.dedup();
    #[cfg(windows)]
    let portable = env::current_exe()
        .ok()
        .and_then(|exe| portable_directory(crate::update::install_root(exe.parent()?)));
    #[cfg(not(windows))]
    let portable: Option<ProfileDirectory> = None;
    directories.extend(portable);
    select_data_dir(&directories, can_write)
        .map_err(|e| {
            crate::tr_format!(
                "无法迁移阅读器数据：{e}",
                "Could not migrate reader data: {e}"
            )
        })?
        .ok_or_else(|| tr("找不到当前用户的应用数据目录。").to_string())
}

fn has_data(dir: &Path) -> bool {
    USER_FILES
        .iter()
        .chain(&CUSTOM_DICTIONARIES)
        .chain(&SIGNATURE_FILES)
        .any(|name| dir.join(name).is_file())
        || dir.join("drafts").is_dir()
}

fn has_profile(dir: &Path) -> bool {
    // Most candidate locations never existed. A directory probe avoids a
    // separate filesystem lookup for every possible data file at each one.
    dir.is_dir()
        && (has_data(dir)
            || dir.join(BRAND_MARKER).is_file()
            || dir.join(FOLIO_MARKER).is_file()
            || AUXILIARY_FILES.iter().any(|file| dir.join(file).is_file()))
}

fn migrate_user_data(source: &Path, target: &Path, backfill: bool) -> io::Result<()> {
    if !backfill {
        for name in USER_FILES.iter().chain(AUXILIARY_FILES) {
            copy_if_absent(&source.join(name), &target.join(name))?;
        }
        // The reader prefers dictionary.local over dictionary.tsv. A dictionary
        // already in the destination must win regardless of its storage format.
        if !target.join("dictionary.local").try_exists()?
            && !target.join("dictionary.tsv").try_exists()?
        {
            for name in CUSTOM_DICTIONARIES {
                if source.join(name).try_exists()? {
                    copy_if_absent(&source.join(name), &target.join(name))?;
                    break;
                }
            }
        }
    }
    for name in SIGNATURE_FILES {
        copy_if_absent(&source.join(name), &target.join(name))?;
    }
    let drafts = match fs::read_dir(source.join("drafts")) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for entry in drafts {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            copy_if_absent(
                &entry.path(),
                &target.join("drafts").join(entry.file_name()),
            )?;
        }
    }
    Ok(())
}

fn select_data_dir(
    candidates: &[ProfileDirectory],
    writable: impl Fn(&Path) -> bool,
) -> io::Result<Option<PathBuf>> {
    // Once a fallback has actual records, keep it even if an older copy becomes writable again.
    // Keep readable state available when every candidate is read-only.
    let mut with_data: Vec<_> = candidates
        .iter()
        .filter(|dir| has_profile(dir.stored()))
        .collect();
    with_data.sort_by_cached_key(|p| {
        let source = p.stored();
        std::cmp::Reverse((
            has_data(source),
            fs::metadata(source.join(FALLBACK_MARKER))
                .and_then(|m| m.modified())
                .ok(),
        ))
    });
    let chosen = with_data
        .iter()
        .copied()
        .find(|p| writable(&p.current))
        .or_else(|| {
            candidates
                .iter()
                .find(|p| !with_data.contains(p) && writable(&p.current))
        });
    let Some(target) = chosen else {
        return Ok(with_data
            .first()
            .copied()
            .or(candidates.first())
            .map(|p| p.stored().to_path_buf()));
    };
    target.migrate_name()?;
    let donor = with_data.iter().copied().find(|p| *p != target);
    let primary = candidates.first() == Some(target);
    let target = target.current.as_path();
    let selected = Some(target.to_owned());
    let marker = target.join(FALLBACK_MARKER);
    let pending = target.join(FALLBACK_PENDING);
    let legacy = marker.is_file() && fs::read(&marker)? != PROFILE_VERSION;
    if has_data(target) && !legacy && !pending.is_file() {
        return Ok(selected);
    }
    if donor.is_none() && !pending.is_file() && (legacy || primary) {
        // An older fallback can still be used while the original profile is unavailable.
        return Ok(selected);
    }
    let _guard = lock_data_file(&target.join("migration.lock"))?;
    if !marker.is_file() || fs::read(&marker)? != PROFILE_VERSION {
        if let Some(source) = donor {
            fs::File::create(&pending)?;
            source.copy_to_fallback(target, legacy)?;
        } else if pending.is_file() {
            return Err(io::Error::other(tr("数据迁移尚未完成，源目录暂时不可用。")));
        }
        write_atomic(&marker, PROFILE_VERSION)?;
    }
    if pending.try_exists()? {
        fs::remove_file(pending)?;
    }
    Ok(selected)
}

fn can_write(dir: &Path) -> bool {
    new_temp(dir)
        .and_then(|(file, path)| {
            drop(file);
            fs::remove_file(path)
        })
        .is_ok()
}

fn new_temp(parent: &Path) -> io::Result<(fs::File, PathBuf)> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    fs::create_dir_all(parent)?;
    loop {
        let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temp = parent.join(format!(".write-{}-{sequence}.tmp", std::process::id()));
        match fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)
        {
            Ok(file) => return Ok((file, temp)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
}

fn copy_if_absent(source: &Path, dest: &Path) -> io::Result<()> {
    if dest.try_exists()? {
        return if dest.is_file() {
            Ok(())
        } else {
            Err(io::Error::other(crate::tr_format!(
                "{} 不是文件",
                "{} is not a file",
                dest.display()
            )))
        };
    }
    let mut source = match fs::File::open(source) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        result => result?,
    };
    let (mut out, temp) = new_temp(dest.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let copy = io::copy(&mut source, &mut out).and_then(|_| out.sync_all());
    drop(out);
    // Publish a complete copy only when the destination still does not exist.
    let result = copy.and_then(|_| {
        #[cfg(windows)]
        {
            use windows::{Win32::Storage::FileSystem::MoveFileW, core::HSTRING};
            unsafe { MoveFileW(&HSTRING::from(temp.as_path()), &HSTRING::from(dest)) }.or_else(
                |error| {
                    let win32 = error.code().0 & 0xffff;
                    if (win32 == 183 || win32 == 80) && dest.is_file() {
                        Ok(())
                    } else {
                        Err(io::Error::other(error))
                    }
                },
            )
        }
        #[cfg(not(windows))]
        {
            match fs::hard_link(&temp, dest) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && dest.is_file() => {
                    Ok(())
                }
                other => other,
            }
        }
    });
    let _ = fs::remove_file(temp);
    result
}

/// Same-directory temporary files keep each replacement on one filesystem.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_atomic_checked(path, bytes, || Ok(()))
}

pub(crate) fn write_atomic_checked(
    path: &Path,
    bytes: &[u8],
    before_replace: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let (mut file, temp) = new_temp(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let write_result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    let result = write_result
        .and_then(|_| before_replace())
        .and_then(|_| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Lock a stable sidecar while the data file itself is atomically replaced.
pub(crate) fn lock_data_file(path: &Path) -> io::Result<fs::File> {
    fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    // Windows can lock an existing read-only sidecar with a read handle.
    let file = match fs::File::open(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path),
        result => result,
    }?;
    file.lock()?;
    Ok(file)
}

impl Preferences {
    pub(crate) fn peek_language() -> crate::i18n::Language {
        if let Some(override_dir) = data_dir_override() {
            let p = PathBuf::from(override_dir).join("preferences.json");
            if let Ok(bytes) = fs::read(&p)
                && let Ok(prefs) = serde_json::from_slice::<Self>(&bytes)
            {
                return prefs.language;
            }
        } else if let Some(local) = default_user_data_base() {
            for folder in ["PaperSail", "FolioFerry", "PaperRipple"] {
                let p = local.join(folder).join("preferences.json");
                if let Ok(bytes) = fs::read(&p)
                    && let Ok(prefs) = serde_json::from_slice::<Self>(&bytes)
                {
                    return prefs.language;
                }
            }
        }
        env::current_exe()
            .ok()
            .map(|exe| crate::i18n::Language::installation_default(&exe))
            .unwrap_or_default()
    }

    pub fn load() -> Result<Self, String> {
        Self::load_at(&data_dir()?.join("preferences.json"), false)
    }

    fn load_at(path: &Path, recover_invalid: bool) -> Result<Self, String> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let language = env::current_exe()
                    .ok()
                    .map(|exe| crate::i18n::Language::installation_default(&exe))
                    .unwrap_or_default();
                return Ok(Self {
                    language,
                    ..Self::default()
                });
            }
            Err(error) => {
                return Err(crate::tr_format!(
                    "读取设置失败：{error}",
                    "Could not read settings: {error}"
                ));
            }
        };
        let mut prefs: Self = match serde_json::from_slice(&bytes) {
            Ok(value) => value,
            Err(_) if recover_invalid => Self::default(),
            Err(error) => {
                return Err(crate::tr_format!(
                    "设置文件格式错误：{error}",
                    "Invalid settings file: {error}"
                ));
            }
        };
        if crate::update::is_official_feed(&prefs.update_feed) {
            prefs.update_feed = crate::update::default_feed().into();
        }
        prefs.skipped_update_version = prefs
            .skipped_update_version
            .as_deref()
            .and_then(normalize_skipped_version);
        if prefs.ui_font.trim().is_empty()
            || prefs.ui_font.len() > 256
            || prefs.ui_font.chars().any(char::is_control)
        {
            prefs.ui_font = default_ui_font().into();
        }
        prefs.ui_font_size = prefs.ui_font_size.clamp(
            crate::typography::UI_MIN as f32,
            crate::typography::UI_MAX as f32,
        );
        prefs.default_zoom = prefs.default_zoom.clamp(50, 200);
        prefs.pen_color = prefs.pen_color.min(3);
        prefs.signature_slot = prefs.signature_slot.min(2);
        Ok(prefs)
    }

    pub fn update(change: impl FnOnce(&mut Self)) -> Result<Self, String> {
        Self::update_at(&data_dir()?, change)
    }

    fn update_at(directory: &Path, change: impl FnOnce(&mut Self)) -> Result<Self, String> {
        let _lock = lock_data_file(&directory.join("preferences.lock")).map_err(|error| {
            crate::tr_format!("无法锁定设置：{error}", "Could not lock settings: {error}")
        })?;
        let path = directory.join("preferences.json");
        let mut latest = Self::load_at(&path, true)?;
        change(&mut latest);
        let bytes = serde_json::to_vec_pretty(&latest).map_err(|e| e.to_string())?;
        write_atomic(&path, &bytes).map_err(|error| {
            crate::tr_format!("保存设置失败：{error}", "Could not save settings: {error}")
        })?;
        Ok(latest)
    }

    pub fn uses_dark(&self, system_dark: bool) -> bool {
        match self.appearance {
            Appearance::System => system_dark,
            Appearance::Dark => true,
            Appearance::Light => false,
        }
    }
}

pub(crate) fn normalize_skipped_version(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let without_v = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let parsed = semver::Version::parse(without_v).ok()?;
    let current = semver::Version::parse(env!("CARGO_PKG_VERSION")).ok()?;
    (parsed > current).then(|| parsed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_repository_feeds_follow_the_installed_edition_and_custom_feeds_stay_selected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        let default_feed = crate::update::default_feed();
        let custom_feed = "https://example.org/updates/manifest.json";
        for (configured, expected) in [
            (
                "https://raw.githubusercontent.com/willimt/PaperRipple/updates/manifest.json",
                default_feed,
            ),
            (
                "https://raw.githubusercontent.com/willimt/PaperRipple/updates/folioferry.json",
                default_feed,
            ),
            (
                "https://raw.githubusercontent.com/willimt/FolioFerry/updates/folioferry.json",
                default_feed,
            ),
            (
                "https://raw.githubusercontent.com/willimt/FolioFerry/updates/manifest.json",
                default_feed,
            ),
            (custom_feed, custom_feed),
        ] {
            let prefs = serde_json::json!({ "update_feed": configured });
            fs::write(&path, serde_json::to_vec(&prefs).unwrap()).unwrap();
            assert_eq!(
                Preferences::load_at(&path, false).unwrap().update_feed,
                expected
            );
        }
    }

    #[test]
    fn skipped_update_version_normalizes_and_clears_when_current_or_older() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        for (raw, expected) in [
            ("v99.0.0", Some("99.0.0".to_owned())),
            (" 99.1.2 ", Some("99.1.2".to_owned())),
            (env!("CARGO_PKG_VERSION"), None),
            ("0.1.0", None),
            ("not-a-version", None),
        ] {
            let prefs = serde_json::json!({ "skipped_update_version": raw });
            fs::write(&path, serde_json::to_vec(&prefs).unwrap()).unwrap();
            assert_eq!(
                Preferences::load_at(&path, false)
                    .unwrap()
                    .skipped_update_version,
                expected,
                "raw={raw}"
            );
        }
    }

    #[test]
    fn windows_editing_different_preferences_keep_both_changes() {
        let directory = env::temp_dir().join(format!("papersail-settings-{}", std::process::id()));
        Preferences::update_at(&directory, |p| *p = Preferences::default()).unwrap();
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|threads| {
            threads.spawn(|| {
                start.wait();
                Preferences::update_at(&directory, |p| p.palette = Palette::Ink).unwrap();
            });
            threads.spawn(|| {
                start.wait();
                Preferences::update_at(&directory, |p| p.default_zoom = 150).unwrap();
            });
        });
        let saved = Preferences::load_at(&directory.join("preferences.json"), false).unwrap();
        assert_eq!(saved.palette, Palette::Ink);
        assert_eq!(saved.default_zoom, 150);
        fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn inherited_profile_must_match_the_process_user() {
        let account = Path::new(r"C:\Users\Reader");
        assert!(same_profile(
            Some(account),
            Some(Path::new(r"C:\Users\reader"))
        ));
        assert!(!same_profile(
            Some(account),
            Some(Path::new(r"C:\Users\Administrator"))
        ));
        assert!(!same_profile(Some(account), None));
    }

    #[test]
    fn read_only_records_follow_the_writable_fallback_without_overwriting_new_progress() {
        let root = env::temp_dir().join(format!("papersail-location-{}", std::process::id()));
        let profiles = [
            profile_directory(root.join("profile")),
            profile_directory(root.join("portable")),
        ];
        let profile = profiles[0].current.clone();
        let portable = profiles[1].current.clone();
        fs::create_dir_all(&profile).unwrap();
        fs::create_dir_all(&portable).unwrap();
        fs::write(profile.join("session.json"), b"original").unwrap();
        fs::write(profile.join("dictionary.tsv"), b"private word").unwrap();
        assert_eq!(
            select_data_dir(&profiles, |_| false).unwrap(),
            Some(profile.clone())
        );
        let picked = select_data_dir(&profiles, |p| p == portable).unwrap();
        assert_eq!(picked.as_deref(), Some(portable.as_path()));
        assert_eq!(
            fs::read(portable.join("session.json")).unwrap(),
            b"original"
        );
        assert_eq!(
            fs::read(portable.join("dictionary.tsv")).unwrap(),
            b"private word"
        );
        fs::write(portable.join("session.json"), b"new progress").unwrap();
        assert_eq!(
            select_data_dir(&profiles, |_| true).unwrap(),
            Some(portable.clone())
        );
        copy_if_absent(
            &profile.join("session.json"),
            &portable.join("session.json"),
        )
        .unwrap();
        assert_eq!(
            fs::read(portable.join("session.json")).unwrap(),
            b"new progress"
        );
        assert_eq!(fs::read(profile.join("session.json")).unwrap(), b"original");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn low_integrity_uses_the_accounts_low_folder_before_the_portable_drive() {
        let root = env::temp_dir().join(format!("papersail-locallow-{}", std::process::id()));
        let profiles =
            ["Local", "LocalLow", "Portable"].map(|base| profile_directory(root.join(base)));
        let profile = profiles[0].current.clone();
        let low = profiles[1].current.clone();
        let portable = profiles[2].current.clone();
        fs::create_dir_all(&profile).unwrap();
        fs::write(profile.join("session.json"), b"saved position").unwrap();
        assert_eq!(
            select_data_dir(&profiles, |_| true).unwrap(),
            Some(profile.clone())
        );
        assert_eq!(
            select_data_dir(&profiles, |p| p != profile && can_write(p)).unwrap(),
            Some(low.clone())
        );
        assert_eq!(
            fs::read(low.join("session.json")).unwrap(),
            b"saved position"
        );
        assert!(!portable.exists());
        assert_eq!(select_data_dir(&profiles, |_| true).unwrap(), Some(low));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn fallback_copies_drafts_and_signatures_once_and_retries_incomplete_migrations() {
        for legacy in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let profiles = ["old", "new"].map(|base| profile_directory(root.path().join(base)));
            let old = profiles[0].current.clone();
            let new = profiles[1].current.clone();
            fs::create_dir_all(old.join("drafts")).unwrap();
            fs::write(old.join("drafts/notes"), b"draft").unwrap();
            fs::write(old.join(SIGNATURE_FILES[2]), b"signature").unwrap();
            fs::write(old.join("session.json"), b"old").unwrap();
            fs::create_dir_all(&new).unwrap();
            if legacy {
                fs::write(new.join(FALLBACK_MARKER), b"").unwrap();
                fs::write(new.join("session.json"), b"edited").unwrap();
            }
            let choose = || select_data_dir(&profiles, |p| p == new);
            fs::write(new.join("drafts"), b"conflicting file").unwrap();
            assert!(choose().is_err());
            assert_ne!(
                fs::read(new.join(FALLBACK_MARKER)).unwrap_or_default(),
                PROFILE_VERSION
            );
            fs::remove_file(new.join("drafts")).unwrap();
            assert_eq!(choose().unwrap(), Some(new.clone()));
            assert_eq!(fs::read(new.join("drafts/notes")).unwrap(), b"draft");
            assert_eq!(
                fs::read(new.join(SIGNATURE_FILES[2])).unwrap(),
                b"signature"
            );
            assert_eq!(
                fs::read(new.join("session.json")).unwrap(),
                if legacy { &b"edited"[..] } else { &b"old"[..] }
            );
            // A discarded draft must not reappear on the next launch.
            fs::remove_file(new.join("drafts/notes")).unwrap();
            assert_eq!(choose().unwrap(), Some(new.clone()));
            assert!(!new.join("drafts/notes").exists());
        }
    }

    #[test]
    fn lookup_is_opt_in_for_new_and_existing_profiles() {
        assert!(!Preferences::default().lookup_enabled);
        let missing: Preferences = serde_json::from_str(r#"{"default_zoom":125}"#).unwrap();
        assert!(!missing.lookup_enabled);
        let opted_in: Preferences = serde_json::from_str(r#"{"lookup_enabled":true}"#).unwrap();
        assert!(opted_in.lookup_enabled);
    }

    #[test]
    fn text_contrast_defaults_on_and_preserves_an_explicit_opt_out() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("preferences.json");
        fs::write(&file, r#"{"default_zoom":125}"#).unwrap();
        let initial = Preferences::load_at(&file, false).unwrap();
        assert!(initial.enhance_text);
        assert!(!initial.lcd_text);
        Preferences::update_at(directory.path(), |p| {
            p.enhance_text = false;
            p.lcd_text = true;
        })
        .unwrap();
        let saved = Preferences::load_at(&file, false).unwrap();
        assert!(!saved.enhance_text);
        assert!(saved.lcd_text);
        assert_eq!(saved.default_zoom, 125);
    }

    #[test]
    fn existing_preferences_enable_reading_history_by_default() {
        let old: Preferences =
            serde_json::from_str(r#"{"default_zoom":125,"lookup_enabled":true}"#).unwrap();
        assert!(old.remember_position && old.restore_on_startup);
        assert_eq!(old.default_zoom, 125);
        assert_eq!(old.ui_font, default_ui_font());
        assert_eq!(old.ui_font_size, 10.);
        assert!(old.lookup_enabled);
        assert_eq!(old.highlight_color, HighlightColor::Yellow);
    }

    #[test]
    fn imports_both_previous_profiles_and_respects_the_folioferry_migration_marker() {
        for folio_complete in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let profile = profile_directory(dir.path().to_owned());
            fs::create_dir_all(&profile.previous).unwrap();
            fs::create_dir_all(&profile.original).unwrap();
            fs::write(profile.previous.join("session.json"), b"current tabs").unwrap();
            fs::write(profile.original.join("session.json"), b"older tabs").unwrap();
            fs::write(profile.original.join("dictionary.tsv"), b"old dictionary").unwrap();
            if folio_complete {
                fs::write(profile.previous.join(FOLIO_MARKER), BRAND_COMPLETE).unwrap();
            }
            profile.migrate_name().unwrap();
            assert_eq!(
                fs::read(profile.current.join("session.json")).unwrap(),
                b"current tabs"
            );
            assert_eq!(
                profile.current.join("dictionary.tsv").is_file(),
                !folio_complete
            );
            assert!(profile.original.join("dictionary.tsv").is_file());
        }
    }

    #[test]
    fn stale_original_fallback_state_does_not_block_the_active_folio_profile() {
        let root = tempfile::tempdir().unwrap();
        let location = profile_directory(root.path().to_owned());
        fs::create_dir_all(&location.original).unwrap();
        fs::create_dir_all(&location.previous).unwrap();
        fs::write(location.original.join("bookmarks.json"), b"bookmark").unwrap();
        fs::write(location.original.join(FALLBACK_PENDING), []).unwrap();
        fs::write(location.previous.join("session.json"), b"newer progress").unwrap();

        let chosen = select_data_dir(std::slice::from_ref(&location), can_write).unwrap();
        assert_eq!(chosen.as_ref(), Some(&location.current));
        assert_eq!(
            fs::read(location.current.join("session.json")).unwrap(),
            b"newer progress"
        );
        assert_eq!(
            fs::read(location.current.join("bookmarks.json")).unwrap(),
            b"bookmark"
        );
        assert!(!location.current.join(FALLBACK_PENDING).exists());
    }

    #[test]
    fn branded_profile_inherits_missing_files_once_and_keeps_the_active_location() {
        let dir = tempfile::tempdir().unwrap();
        let locations = ["Local", "LocalLow"].map(|base| profile_directory(dir.path().join(base)));
        let choose = || select_data_dir(&locations, can_write);
        assert_eq!(choose().unwrap().as_ref(), Some(&locations[0].current));
        fs::write(locations[0].current.join("last-update-check"), b"123").unwrap();
        let ProfileDirectory {
            current, previous, ..
        } = &locations[1];
        fs::create_dir_all(previous.join("drafts")).unwrap();
        for name in [
            "session.json",
            "drafts/note",
            SIGNATURE_FILES[2],
            "bookmarks.json",
            "dictionary.local",
            "ecdict-en-zh-v1.tsv",
            "last-update-check",
            "session.invalid.json",
        ] {
            fs::write(previous.join(name), b"old").unwrap();
        }
        fs::create_dir_all(current).unwrap();
        fs::write(current.join("session.json"), b"new tabs").unwrap();
        fs::write(current.join("dictionary.tsv"), b"new dictionary").unwrap();
        assert_eq!(choose().unwrap().as_ref(), Some(current));
        assert_eq!(fs::read(current.join("session.json")).unwrap(), b"new tabs");
        assert!(!current.join("dictionary.local").exists());
        assert_eq!(
            fs::read(current.join("dictionary.tsv")).unwrap(),
            b"new dictionary"
        );
        for name in [
            "bookmarks.json",
            "drafts/note",
            SIGNATURE_FILES[2],
            "ecdict-en-zh-v1.tsv",
            "last-update-check",
            "session.invalid.json",
        ] {
            assert_eq!(fs::read(current.join(name)).unwrap(), b"old", "{name}");
        }
        fs::remove_file(current.join("drafts/note")).unwrap();
        fs::remove_file(current.join("dictionary.tsv")).unwrap();
        assert_eq!(choose().unwrap().as_ref(), Some(current));
        assert!(!current.join("drafts/note").exists());
        assert!(!current.join("dictionary.local").exists());
        assert_eq!(fs::read(previous.join("drafts/note")).unwrap(), b"old");
    }

    #[test]
    fn a_read_only_renamed_profile_supplies_both_directories_to_a_writable_fallback() {
        let root = tempfile::tempdir().unwrap();
        let locations = ["Local", "LocalLow"].map(|base| profile_directory(root.path().join(base)));
        let ProfileDirectory {
            current, previous, ..
        } = &locations[0];
        fs::create_dir_all(current).unwrap();
        fs::write(current.join("session.json"), b"current").unwrap();
        fs::create_dir_all(previous).unwrap();
        fs::write(previous.join("session.json"), b"legacy").unwrap();
        fs::write(previous.join("bookmarks.json"), b"bookmark").unwrap();
        let fallback = &locations[1].current;
        let choose = || select_data_dir(&locations, |dir| dir == fallback && can_write(dir));
        assert_eq!(choose().unwrap().as_ref(), Some(fallback));
        assert_eq!(fs::read(fallback.join("session.json")).unwrap(), b"current");
        assert_eq!(
            fs::read(fallback.join("bookmarks.json")).unwrap(),
            b"bookmark"
        );
        assert!(!current.join(BRAND_MARKER).exists());
    }

    #[test]
    fn brand_migration_keeps_fallback_precedence_and_retries_interrupted_copy() {
        let root = tempfile::tempdir().unwrap();
        let locations = ["Local", "LocalLow"].map(|base| profile_directory(root.path().join(base)));
        let ProfileDirectory {
            current, previous, ..
        } = &locations[1];
        fs::create_dir_all(&locations[0].current).unwrap();
        fs::write(locations[0].current.join("session.json"), b"stale").unwrap();
        fs::create_dir_all(previous.join("drafts")).unwrap();
        fs::write(previous.join("session.json"), b"latest").unwrap();
        fs::write(previous.join(FALLBACK_MARKER), PROFILE_VERSION).unwrap();
        fs::write(previous.join("drafts/notes"), b"draft").unwrap();
        fs::write(previous.join("dictionary.tsv"), b"obsolete dictionary").unwrap();
        fs::write(previous.join("dictionary.local"), b"active dictionary").unwrap();
        fs::create_dir_all(current).unwrap();
        fs::write(current.join("drafts"), b"conflict").unwrap();
        // A process can exit just after starting the copy, before even the first
        // record is published. The LocalLow donor must still outrank stale Local.
        fs::write(current.join(BRAND_MARKER), b"pending").unwrap();
        let choose = || select_data_dir(&locations, can_write);
        assert!(choose().is_err());
        assert_ne!(
            fs::read(current.join(BRAND_MARKER)).unwrap(),
            BRAND_COMPLETE
        );
        fs::remove_file(current.join("drafts")).unwrap();
        assert_eq!(choose().unwrap().as_ref(), Some(current));
        assert_eq!(fs::read(current.join("session.json")).unwrap(), b"latest");
        assert_eq!(fs::read(current.join("drafts/notes")).unwrap(), b"draft");
        assert_eq!(
            fs::read(current.join("dictionary.local")).unwrap(),
            b"active dictionary"
        );
        assert_eq!(choose().unwrap().as_ref(), Some(current));
    }

    #[test]
    fn preferences_without_ai_field_deserialize_defaults_and_omit_api_key() {
        let legacy: Preferences = serde_json::from_str(r#"{"default_zoom":125}"#).unwrap();
        assert_eq!(legacy.ai, AiPreferences::default());
        assert!(legacy.ai.selection_toolbar);
        assert_eq!(legacy.ai.target_language, AiTargetLanguage::Auto);
        assert_eq!(legacy.ai.ocr_engine, AiOcrEngine::WindowsLocal);
        assert!(legacy.ai.ocr_language.is_empty());
        assert!(legacy.ai.vision_model.is_empty());
        let json = serde_json::to_value(&legacy).unwrap();
        let ai = json["ai"].as_object().unwrap();
        assert!(!ai.contains_key("api_key"));
    }

    #[test]
    fn ai_ocr_preferences_preserve_legacy_json_and_round_trip() {
        let partial: Preferences = serde_json::from_str(
            r#"{"ai":{"base_url":"https://api.openai.com/v1","model":"gpt-4o-mini"}}"#,
        )
        .unwrap();
        assert_eq!(partial.ai.ocr_engine, AiOcrEngine::WindowsLocal);
        assert_eq!(partial.ai.ocr_language, "");
        assert_eq!(partial.ai.vision_model, "");

        assert!(!partial.ai.open_in_sidebar);

        let custom: Preferences = serde_json::from_str(
            r#"{"ai":{"open_in_sidebar":true,"ocr_engine":"ai_vision","ocr_language":"zh-Hans-CN","vision_model":"qwen2.5vl"}}"#,
        )
        .unwrap();
        assert!(custom.ai.open_in_sidebar);
        assert_eq!(custom.ai.ocr_engine, AiOcrEngine::AiVision);
        assert_eq!(custom.ai.ocr_language, "zh-Hans-CN");
        assert_eq!(custom.ai.vision_model, "qwen2.5vl");
    }
}
