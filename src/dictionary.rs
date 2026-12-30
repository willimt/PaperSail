use crate::i18n::tr;
use crate::preferences::{data_dir, write_atomic};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufReader, Read},
    path::{Path, PathBuf},
};

mod sumatra;
const MAX_PACK_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntrySource {
    Custom,
    General,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub headword: String,
    pub definition: String,
    pub phonetic: String,
    pub source: EntrySource,
}

#[derive(Default)]
pub struct Dictionary {
    pub(crate) bundled: Entries,
    custom: Entries,
}
pub(crate) enum Entries {
    Tsv(HashMap<String, Entry>),
    Sumatra(sumatra::Index),
}

impl Default for Entries {
    fn default() -> Self {
        Self::Tsv(HashMap::new())
    }
}

impl Entries {
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Tsv(entries) => entries.len(),
            Self::Sumatra(index) => index.len(),
        }
    }

    fn lookup(&self, key: &str) -> Option<Entry> {
        match self {
            Self::Tsv(entries) => entries.get(key).cloned(),
            Self::Sumatra(index) => index.lookup(key),
        }
    }
}

fn read_pack(file: File) -> Result<String, String> {
    let mut bytes = Vec::new();
    file.take(MAX_PACK_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_PACK_BYTES {
        return Err(tr("词表超过 32 MiB。").into());
    }
    String::from_utf8(bytes).map_err(|_| tr("词表必须采用 UTF-8 编码。").into())
}

/// Turn a PDF text selection into a single dictionary headword or phrase.
pub(crate) fn lookup_term(text: &str) -> Option<String> {
    normalize_term(text, 128)
}

fn trim_term(text: &str) -> &str {
    const SURROUNDING: &str = "()[]{}\"'“”‘’.,;:!?-‐‑。，；：！？（）【】「」《》";
    text.trim_matches(|c: char| c.is_whitespace() || SURROUNDING.contains(c))
}

fn normalize_term(text: &str, max_len: usize) -> Option<String> {
    let text = trim_term(text);
    let mut term = String::new();
    for token in text.split_whitespace() {
        if !term.is_empty() {
            term.push(' ');
        }
        for c in token.chars() {
            term.push(match c {
                '’' => '\'',
                '‑' | '‐' => '-',
                c if c.is_ascii_alphabetic() || matches!(c, '-' | '\'') => c,
                _ => return None,
            });
            if term.len() > max_len {
                return None;
            }
        }
    }
    term.bytes()
        .any(|c| c.is_ascii_alphabetic())
        .then_some(term)
}

fn parse_pack(input: &str) -> Result<Entries, String> {
    let mut entries = HashMap::new();
    for (n, line) in input.trim_start_matches('\u{feff}').lines().enumerate() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let mut fields = line.split('\t').map(str::trim);
        let headword = fields.next().unwrap_or("");
        let definition = fields.next().unwrap_or("");
        let phonetic = fields.next().unwrap_or("");
        // Single-word TSV imports historically stripped non-letters at both ends.
        let spelling = if headword.contains(char::is_whitespace) {
            headword
        } else {
            headword.trim_matches(|c: char| !c.is_ascii_alphabetic())
        };
        let Some(key) = normalize_term(spelling, usize::MAX)
            .filter(|_| !definition.is_empty() && fields.next().is_none())
        else {
            return Err(crate::tr_format!(
                "第 {} 行格式错误。每行应为英文单词或短语、中文释义及可选音标，列间用 Tab 分隔。",
                "Invalid entry on line {}. Separate the English word or phrase, Chinese definition, and optional pronunciation with tabs.",
                n + 1
            ));
        };
        entries.insert(
            key.to_ascii_lowercase(),
            Entry {
                headword: headword.to_owned(),
                definition: definition.to_owned(),
                phonetic: phonetic.to_owned(),
                source: EntrySource::Custom,
            },
        );
    }
    if entries.is_empty() {
        return Err(tr("词表中没有可用条目。").into());
    }
    Ok(Entries::Tsv(entries))
}

impl Dictionary {
    pub fn load() -> Result<Self, String> {
        Self::load_at(&data_dir()?)
    }

    fn load_at(dir: &Path) -> Result<Self, String> {
        let mut dictionary = Self::default();
        match File::open(dir.join("dictionary.local")) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(sumatra::LIMIT as u64 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|e| e.to_string())?;
                if bytes.len() > sumatra::LIMIT {
                    return Err(crate::tr_format!(
                        "文字词库超过 96 MiB。",
                        "The text dictionaries exceed 96 MiB."
                    ));
                }
                dictionary.custom = Self::parse_local(&bytes)?;
                return Ok(dictionary);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.to_string()),
        }
        match File::open(dir.join("dictionary.tsv")) {
            Ok(file) => dictionary.custom = parse_pack(&read_pack(file)?)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(crate::tr_format!(
                    "无法读取自定义词表：{error}",
                    "Could not read the custom word list: {error}"
                ));
            }
        }
        Ok(dictionary)
    }

    fn bundled_pack_path() -> Result<PathBuf, String> {
        if let Some(value) = std::env::var_os("PAPERSAIL_DICTIONARY_PACK") {
            let path = PathBuf::from(value);
            if !path.is_absolute() {
                return Err(tr("PAPERSAIL_DICTIONARY_PACK 必须是词典文件的绝对路径").into());
            }
            return Ok(path);
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            let local = dir.join("dictionaries/sumatra-text-v1.pack.gz");
            if local.is_file() {
                return Ok(local);
            }
            #[cfg(target_os = "macos")]
            {
                let resources = dir.join("../Resources/dictionaries/sumatra-text-v1.pack.gz");
                if resources.is_file() {
                    return Ok(resources);
                }
            }
            let root =
                crate::update::install_root(dir).join("dictionaries/sumatra-text-v1.pack.gz");
            if root.is_file() {
                return Ok(root);
            }
        }
        if cfg!(any(debug_assertions, test))
            && let Some(root) = option_env!("CARGO_MANIFEST_DIR")
        {
            let bundled = Path::new(root).join("assets/dictionary/sumatra-text-v1.pack.gz");
            if bundled.is_file() {
                return Ok(bundled);
            }
        }
        Err(
            tr("找不到内置词典文件，请确认 dictionaries/sumatra-text-v1.pack.gz 位于程序目录中。")
                .into(),
        )
    }

    fn read_bundled_pack() -> Result<Vec<u8>, String> {
        let path = Self::bundled_pack_path()?;
        let file = File::open(&path).map_err(|e| {
            crate::tr_format!(
                "无法读取内置词典 {}：{e}",
                "Could not read the built-in dictionary {}: {e}",
                path.display()
            )
        })?;
        let cap = file.metadata().ok().map_or(0, |m| {
            (m.len() as usize).saturating_mul(3).min(sumatra::LIMIT)
        });
        let mut bytes = Vec::with_capacity(cap);
        flate2::read::GzDecoder::new(BufReader::new(file))
            .take(sumatra::LIMIT as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > sumatra::LIMIT {
            return Err(crate::tr_format!(
                "文字词库超过 96 MiB。",
                "The text dictionaries exceed 96 MiB."
            ));
        }
        Ok(bytes)
    }

    pub(crate) fn load_bundled() -> Result<Entries, String> {
        let bytes = Self::read_bundled_pack()?;
        sumatra::Index::parse(&bytes, EntrySource::General).map(Entries::Sumatra)
    }

    pub fn replace_custom(&mut self, other: Dictionary) {
        self.custom = other.custom;
    }
    pub fn custom_len(&self) -> usize {
        self.custom.len()
    }
    pub fn remove_custom_files() -> Result<(), String> {
        let dir = data_dir()?;
        for name in ["dictionary.tsv", "dictionary.local"] {
            if let Err(error) = std::fs::remove_file(dir.join(name))
                && error.kind() != io::ErrorKind::NotFound
            {
                return Err(error.to_string());
            }
        }
        Ok(())
    }

    pub fn clear_custom(&mut self) {
        self.custom = Entries::default();
    }

    fn parse_local(bytes: &[u8]) -> Result<Entries, String> {
        if bytes.starts_with(sumatra::MAGIC) {
            return sumatra::Index::parse(bytes, EntrySource::Custom).map(Entries::Sumatra);
        }
        parse_pack(std::str::from_utf8(bytes).map_err(|_| tr("词表必须采用 UTF-8 编码。"))?)
    }

    pub fn import_custom(&mut self, source: &Path) -> Result<usize, String> {
        self.import_at(source, &data_dir()?)
    }

    fn import_at(&mut self, source: &Path, dir: &Path) -> Result<usize, String> {
        let bytes = if source.is_dir()
            || source
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("idx") || s.eq_ignore_ascii_case("dat"))
        {
            sumatra::snapshot(source)?
        } else {
            read_pack(File::open(source).map_err(|e| {
                crate::tr_format!("无法打开词表：{e}", "Could not open the word list: {e}")
            })?)?
            .into_bytes()
        };
        let parsed = Self::parse_local(&bytes)?;
        write_atomic(&dir.join("dictionary.local"), &bytes).map_err(|e| {
            crate::tr_format!(
                "保存自定义词表失败：{e}",
                "Could not save the custom word list: {e}"
            )
        })?;
        self.custom = parsed;
        Ok(self.custom.len())
    }

    pub fn lookup(&self, word: &str, match_lemma: bool) -> Option<Entry> {
        let exact = sumatra::key(word);
        let get = |candidate: &str| {
            self.custom
                .lookup(candidate)
                .or_else(|| self.bundled.lookup(candidate))
        };
        if let Some(entry) = get(&exact).or_else(|| get(trim_term(&exact))) {
            return Some(entry);
        }
        let key = lookup_term(word)?.to_ascii_lowercase();
        if let Some(entry) = get(&key) {
            return Some(entry);
        }
        if !match_lemma {
            return None;
        }
        let irregular = match key.as_str() {
            "was" | "were" | "are" | "is" | "been" => "be",
            "had" | "has" => "have",
            "did" | "done" => "do",
            "went" | "gone" => "go",
            "found" => "find",
            "made" => "make",
            "shown" => "show",
            "written" | "wrote" => "write",
            "ran" => "run",
            _ => "",
        };
        if let Some(entry) = get(irregular) {
            return Some(entry);
        }
        if let Some(stem) = key.strip_suffix("ies").or_else(|| key.strip_suffix("ied"))
            && let Some(entry) = get(&format!("{stem}y"))
        {
            return Some(entry);
        }
        if let Some(stem) = key.strip_suffix("ing").or_else(|| key.strip_suffix("ed")) {
            if let Some(entry) = get(stem).or_else(|| get(&format!("{stem}e"))) {
                return Some(entry);
            }
            if let Some(last) = stem.as_bytes().last().filter(|b| b.is_ascii_alphabetic())
                && let Some(shorter) = stem.strip_suffix(*last as char)
                && shorter.ends_with(*last as char)
                && let Some(entry) = get(shorter)
            {
                return Some(entry);
            }
        }
        for suffix in ["'s", "es", "s"] {
            if let Some(entry) = key.strip_suffix(suffix).and_then(get) {
                return Some(entry);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sumatra_pair_import_is_atomic_and_survives_removal_of_source() {
        let source = tempfile::tempdir().unwrap();
        let profile = tempfile::tempdir().unwrap();
        let idx = source.path().join("SumatraDict.idx");
        let dat = source.path().join("SumatraDict.dat");
        let record = "SDICT1\nrun\nrʌn\n1\nv.\nverb\n1\nmove quickly\t奔跑\nI run.\n我跑步。\n";
        std::fs::write(&dat, record).unwrap();
        std::fs::write(
            &idx,
            format!(
                "# SumatraDict idx v1\r\nrunning\t0\t{}\t0\t0\t\r\n",
                record.len()
            ),
        )
        .unwrap();
        let mut d = Dictionary::default();
        for path in [idx.as_path(), dat.as_path(), source.path()] {
            assert_eq!(d.import_at(path, profile.path()).unwrap(), 2);
        }
        std::fs::write(&idx, "# SumatraDict idx v1\nbad\t1000\t42\t0\t0\t\n").unwrap();
        assert!(d.import_at(&idx, profile.path()).is_err());
        drop(source);
        let restored = Dictionary::load_at(profile.path()).unwrap();
        let entry = restored.lookup("running", false).unwrap();
        assert_eq!(entry.headword, "run");
        assert_eq!(entry.phonetic, "rʌn");
        assert!(entry.definition.contains("奔跑") && entry.definition.contains("我跑步"));
    }

    #[test]
    #[ignore = "imports and reloads the full English and Chinese dictionaries"]
    fn real_sumatra_english_and_chinese_dictionaries() {
        let source = tempfile::tempdir().unwrap();
        let path = std::env::var_os("PAPERSAIL_TEST_SUMATRA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                let bytes = Dictionary::read_bundled_pack().unwrap();
                sumatra::unpack_test_pairs(&bytes, source.path());
                source.path().to_path_buf()
            });
        let profile = tempfile::tempdir().unwrap();
        let count = Dictionary::default()
            .import_at(&path, profile.path())
            .unwrap();
        drop(source);
        let d = Dictionary::load_at(profile.path()).unwrap();
        assert_eq!(d.custom_len(), count);
        for (word, meaning) in [
            ("running", "跑"),
            ("ice cream", "冰"),
            ("苹果", "果"),
            ("AA制", "聚餐"),
        ] {
            assert!(
                d.lookup(word, false).unwrap().definition.contains(meaning),
                "{word}"
            );
        }
        println!("Verified {count} imported lookup keys");
    }

    #[test]
    fn offline_phrases_match_full_selections_and_prefer_custom_entries() {
        let mut dictionary = Dictionary {
            bundled: Dictionary::load_bundled().unwrap(),
            ..Default::default()
        };
        let general = dictionary.lookup("“Ice\r\ncream”", false).unwrap();
        assert!(general.definition.contains("冰"));
        assert_eq!(general.source, EntrySource::General);
        let chinese = dictionary.lookup("苹果", false).unwrap();
        assert_eq!(chinese.source, EntrySource::General);
        assert!(chinese.definition.contains("果"));
        assert!(
            dictionary
                .lookup("the attention mechanism", false)
                .is_none()
        );

        dictionary.custom =
            parse_pack("Ice Cream\t项目用语\nMulti‑head attention\t多头注意力\n").unwrap();
        let custom = dictionary.lookup("ice\u{a0}  cream", true).unwrap();
        assert_eq!(custom.headword, "Ice Cream");
        assert_eq!(custom.definition, "项目用语");
        assert_eq!(custom.source, EntrySource::Custom);
        assert_eq!(
            dictionary
                .lookup("multi-head attention", false)
                .unwrap()
                .definition,
            "多头注意力"
        );
    }

    #[test]
    fn selection_terms_preserve_case_and_reject_invalid_selections() {
        assert_eq!(
            lookup_term("（Finite\r\nElement  Method）。").as_deref(),
            Some("Finite Element Method")
        );
        assert!(lookup_term("网络").is_none());
        assert!(lookup_term("F1").is_none());
        assert!(lookup_term("case, study").is_none());
        assert!(lookup_term(&"x".repeat(129)).is_none());
    }

    #[test]
    fn custom_apostrophes_and_legacy_single_word_spellings_remain_searchable() {
        let dictionary = Dictionary {
            custom: parse_pack("rock 'n' roll\t摇滚\n(a--b)\t双连字符\n").unwrap(),
            ..Default::default()
        };
        assert_eq!(
            dictionary
                .lookup("Rock ’n’ roll", false)
                .unwrap()
                .definition,
            "摇滚"
        );
        assert_eq!(
            dictionary.lookup("a--b", false).unwrap().definition,
            "双连字符"
        );
    }

    #[test]
    fn lookup_prioritizes_exact_custom_words_and_handles_inflection() {
        let mut dict = Dictionary {
            bundled: parse_pack(
                "carry\t携带\ngiraffe\t长颈鹿\nrunning\t奔跑的\nsediment\t沉积物\nstop\t停止\n",
            )
            .unwrap(),
            ..Default::default()
        };
        dict.custom = parse_pack("\u{feff}sediment\t自定义释义\r\n").unwrap();
        assert_eq!(
            dict.lookup("Sediment.", false).unwrap().definition,
            "自定义释义"
        );
        assert!(dict.lookup("sediments", false).is_none());
        assert_eq!(dict.lookup("sediments", true).unwrap().headword, "sediment");
        assert_eq!(dict.lookup("carried", true).unwrap().headword, "carry");
        assert_eq!(dict.lookup("running", true).unwrap().headword, "running");
        assert_eq!(dict.lookup("stopped", true).unwrap().headword, "stop");
        assert!(
            dict.lookup("giraffe", false)
                .unwrap()
                .definition
                .contains("頸")
                || dict
                    .lookup("giraffe", false)
                    .unwrap()
                    .definition
                    .contains("颈")
        );
        assert!(parse_pack("river\t河流\nmalformed").is_err());
    }
}
