use super::{Entry, EntrySource};
use std::{
    collections::HashSet,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

// A local snapshot keeps both members together across imports and restarts.
// This header belongs to the on-disk format of bundled and user-imported dictionaries.
pub(super) const MAGIC: &[u8] = b"FolioFerry SumatraDict v1\0";
pub(super) const LIMIT: usize = 96 * 1024 * 1024;

fn invalid() -> String {
    crate::tr_format!(
        "Sumatra 词典格式无效或文件不配对。",
        "Invalid or mismatched Sumatra dictionary files."
    )
}

pub(super) fn snapshot(source: &Path) -> Result<Vec<u8>, String> {
    let pairs: Vec<PathBuf> = if source.is_dir() {
        ["SumatraDict", "SumatraDictZh"]
            .iter()
            .map(|name| source.join(name))
            .filter(|base| {
                base.with_extension("idx").exists() || base.with_extension("dat").exists()
            })
            .collect()
    } else {
        if source
            .file_stem()
            .is_some_and(|s| s.eq_ignore_ascii_case("SumatraDictAudio"))
        {
            return Err(crate::tr_format!(
                "请选择文字词典的 .idx 或 .dat 文件。",
                "Choose a text dictionary .idx or .dat file."
            ));
        }
        vec![source.to_owned()]
    };
    if pairs.is_empty() {
        return Err(crate::tr_format!(
            "目录中未找到内置文字词典。",
            "No text dictionary was found in this folder."
        ));
    }
    let mut out = MAGIC.to_vec();
    let start = out.len();
    for base in pairs {
        for ext in ["idx", "dat"] {
            let path = base.with_extension(ext);
            let file = File::open(&path).map_err(|e| {
                crate::tr_format!(
                    "无法打开配对文件 {}：{e}",
                    "Could not open paired file {}: {e}",
                    path.display()
                )
            })?;
            let start = out.len();
            if start + 4 > LIMIT {
                return Err(crate::tr_format!(
                    "文字词库超过 96 MiB。",
                    "The text dictionaries exceed 96 MiB."
                ));
            }
            let room = LIMIT - (start + 4);
            out.extend_from_slice(&[0; 4]);
            let size = file
                .take(room as u64 + 1)
                .read_to_end(&mut out)
                .map_err(|e| e.to_string())?;
            if size > room || out.len() > LIMIT {
                return Err(crate::tr_format!(
                    "文字词库超过 96 MiB。",
                    "The text dictionaries exceed 96 MiB."
                ));
            }
            out[start..start + 4].copy_from_slice(&(size as u32).to_le_bytes());
        }
    }
    let _ = start;
    Ok(out)
}

fn member<'a>(bytes: &mut &'a [u8]) -> Option<&'a [u8]> {
    let len = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?) as usize;
    let (data, rest) = bytes[4..].split_at_checked(len)?;
    *bytes = rest;
    Some(data)
}

// The shipped snapshot stores all four original files verbatim. Reuse them
// to exercise the directory importer without requiring a second installation.
#[cfg(test)]
pub(super) fn unpack_test_pairs(bytes: &[u8], directory: &Path) {
    let mut remaining = bytes.strip_prefix(MAGIC).unwrap();
    for name in ["SumatraDict", "SumatraDictZh"] {
        for ext in ["idx", "dat"] {
            let path = directory.join(name).with_extension(ext);
            std::fs::write(path, member(&mut remaining).unwrap()).unwrap();
        }
    }
    assert!(remaining.is_empty());
}

fn read_record(
    record: &[u8],
    mut sense: impl FnMut(&str, &str, &str),
    mut example: impl FnMut(&str, &str),
) -> Option<(&str, &str)> {
    let mut lines = std::str::from_utf8(record).ok()?.lines();
    if lines.next()? != "SDICT1" {
        return None;
    }
    let headword = lines.next()?.trim();
    let phonetic = lines.next()?;
    let groups = lines.next()?.parse::<usize>().ok()?;
    let mut has_definition = false;
    for _ in 0..groups {
        let label = lines.next()?;
        let category = lines.next()?;
        let prefix = if label.is_empty() { category } else { label };
        let count = lines.next()?.parse::<usize>().ok()?;
        for _ in 0..count {
            let line = lines.next()?;
            let (original, translation) = line.split_once('\t').unwrap_or((line, ""));
            let (original, translation) = (original.trim(), translation.trim());
            if !original.is_empty() || !translation.is_empty() {
                sense(
                    if prefix == phonetic { "" } else { prefix },
                    original,
                    translation,
                );
                has_definition = true;
            }
        }
        let original = lines.next()?;
        let translation = lines.next()?;
        if !original.is_empty() || !translation.is_empty() {
            example(original, translation);
            has_definition = true;
        }
    }
    (has_definition && !headword.is_empty() && lines.all(|line| line.is_empty()))
        .then_some((headword, phonetic))
}

fn fast_headword(record: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(record).ok()?;
    let mut lines = text.lines();
    if lines.next()? != "SDICT1" {
        return None;
    }
    let headword = lines.next()?.trim();
    (!headword.is_empty()).then_some(headword)
}

fn unescape_definition(raw: &str) -> String {
    if !raw.contains('\\') {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn entry(record: &[u8], source: EntrySource) -> Option<Entry> {
    let mut senses = Vec::new();
    let mut examples = Vec::new();
    let (headword, phonetic) = read_record(
        record,
        |prefix, original, translation| {
            let gloss = match (original.is_empty(), translation.is_empty()) {
                (_, true) => original.to_owned(),
                (true, false) => translation.to_owned(),
                _ => format!("{translation} ({original})"),
            };
            senses.push(if prefix.is_empty() {
                gloss
            } else {
                format!("{prefix} {gloss}")
            });
        },
        |original, translation| {
            examples.push(format!("{original} {translation}").trim().to_owned())
        },
    )?;
    senses.extend(examples);
    Some(Entry {
        headword: headword.into(),
        phonetic: phonetic.into(),
        definition: unescape_definition(&senses.join("\n")),
        source,
    })
}

fn push_normalized_key(text: &str, out: &mut String) {
    let mut first = true;
    for token in text.split_whitespace() {
        if !first {
            out.push(' ');
        }
        first = false;
        for ch in token.chars() {
            if ch.is_ascii() {
                out.push(ch.to_ascii_lowercase());
            } else {
                for lc in ch.to_lowercase() {
                    out.push(lc);
                }
            }
        }
    }
}

pub(super) fn key(text: &str) -> String {
    let mut normalized = String::with_capacity(text.len());
    push_normalized_key(text, &mut normalized);
    normalized
}

#[derive(Clone, Copy)]
struct IndexEntry {
    key_start: u32,
    key_len: u32,
    data_start: u32,
    data_end: u32,
}

// Store UTF-8 data and normalized lookup keys in two contiguous buffers so loading
// avoids hundreds of thousands of per-entry heap allocations.
pub(crate) struct Index {
    data: Box<[u8]>,
    keys: Box<str>,
    entries: Box<[IndexEntry]>,
    source: EntrySource,
}

impl Index {
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    fn key_of(&self, entry: &IndexEntry) -> &str {
        let start = entry.key_start as usize;
        &self.keys[start..start + entry.key_len as usize]
    }

    pub(super) fn lookup(&self, key: &str) -> Option<Entry> {
        let i = self
            .entries
            .binary_search_by(|entry| self.key_of(entry).cmp(key))
            .ok()?;
        let entry_ref = self.entries[i];
        entry(
            &self.data[entry_ref.data_start as usize..entry_ref.data_end as usize],
            self.source,
        )
    }

    pub(super) fn parse(bytes: &[u8], source: EntrySource) -> Result<Self, String> {
        if bytes.len() > LIMIT {
            return Err(invalid());
        }
        let input = bytes.strip_prefix(MAGIC).ok_or_else(invalid)?;
        let mut data_len = 0usize;
        let mut scan = input;
        while !scan.is_empty() {
            let _index = member(&mut scan).ok_or_else(invalid)?;
            let member_data = member(&mut scan).ok_or_else(invalid)?;
            data_len = data_len
                .checked_add(member_data.len())
                .ok_or_else(invalid)?;
        }
        let mut data = Vec::with_capacity(data_len);
        let mut raw_keys = String::with_capacity(data_len / 4);
        struct RawEntry {
            key_start: u32,
            key_len: u32,
            data_start: u32,
            data_end: u32,
            is_headword: bool,
            order: u32,
        }
        let mut raw_entries = Vec::<RawEntry>::with_capacity(data_len / 64);
        let push_key = |k: &str,
                        range: (u32, u32),
                        is_headword: bool,
                        raw_keys: &mut String,
                        raw_entries: &mut Vec<RawEntry>|
         -> Result<(), String> {
            let key_start_usize = raw_keys.len();
            let key_start = u32::try_from(key_start_usize).map_err(|_| invalid())?;
            push_normalized_key(k, raw_keys);
            let key_len = u32::try_from(raw_keys.len() - key_start_usize).map_err(|_| invalid())?;
            let order = u32::try_from(raw_entries.len()).map_err(|_| invalid())?;
            raw_entries.push(RawEntry {
                key_start,
                key_len,
                data_start: range.0,
                data_end: range.1,
                is_headword,
                order,
            });
            Ok(())
        };
        let mut input = input;
        while !input.is_empty() {
            let index = std::str::from_utf8(member(&mut input).ok_or_else(invalid)?)
                .map_err(|_| invalid())?;
            let member_data = member(&mut input).ok_or_else(invalid)?;
            let mut lines = index.lines();
            if !matches!(
                lines.next(),
                Some("# SumatraDict idx v1" | "# SumatraDictZh idx v1")
            ) {
                return Err(invalid());
            }
            let mut seen = HashSet::new();
            for (line_no, line) in lines.enumerate() {
                let mut fields = line.split('\t');
                let alias = fields.next().unwrap_or("").trim();
                let offset = fields
                    .next()
                    .and_then(|s| s.parse::<usize>().ok())
                    .ok_or_else(invalid)?;
                let length = fields
                    .next()
                    .and_then(|s| s.parse::<usize>().ok())
                    .ok_or_else(invalid)?;
                let end = offset.checked_add(length).ok_or_else(invalid)?;
                let record = member_data.get(offset..end).ok_or_else(invalid)?;
                if alias.is_empty() {
                    return Err(invalid());
                }
                // LIMIT bounds every absolute offset to u32.
                let range = ((data.len() + offset) as u32, (data.len() + end) as u32);
                if seen.insert(range) {
                    let headword = if matches!(source, EntrySource::General) {
                        fast_headword(record).ok_or_else(invalid)?
                    } else {
                        read_record(record, |_, _, _| {}, |_, _| {})
                            .ok_or_else(|| {
                                crate::tr_format!(
                                    "索引第 {} 行的释义无效。",
                                    "Invalid definition at index line {}.",
                                    line_no + 2
                                )
                            })?
                            .0
                    };
                    push_key(headword, range, true, &mut raw_keys, &mut raw_entries)?;
                    if headword == alias {
                        continue;
                    }
                }
                push_key(alias, range, false, &mut raw_keys, &mut raw_entries)?;
            }
            if seen.is_empty() {
                return Err(invalid());
            }
            data.extend_from_slice(member_data);
        }
        if raw_entries.is_empty() {
            return Err(invalid());
        }
        let key_slice = |e: &RawEntry| {
            let start = e.key_start as usize;
            &raw_keys[start..start + e.key_len as usize]
        };
        raw_entries.sort_unstable_by(|a, b| {
            key_slice(a)
                .cmp(key_slice(b))
                .then_with(|| b.is_headword.cmp(&a.is_headword))
                .then_with(|| {
                    if a.is_headword {
                        b.order.cmp(&a.order)
                    } else {
                        a.order.cmp(&b.order)
                    }
                })
        });
        raw_entries.dedup_by(|later, kept| key_slice(kept) == key_slice(later));
        let mut keys = String::with_capacity(
            raw_entries
                .iter()
                .map(|e| e.key_len as usize)
                .sum::<usize>(),
        );
        let mut entries = Vec::with_capacity(raw_entries.len());
        for raw in raw_entries {
            let key_start = u32::try_from(keys.len()).map_err(|_| invalid())?;
            keys.push_str(key_slice(&raw));
            entries.push(IndexEntry {
                key_start,
                key_len: raw.key_len,
                data_start: raw.data_start,
                data_end: raw.data_end,
            });
        }
        Ok(Self {
            data: data.into_boxed_slice(),
            keys: keys.into_boxed_str(),
            entries: entries.into_boxed_slice(),
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_keys_prefer_last_headword_or_first_alias() {
        let rec_alias_only = "SDICT1\nrun\nrʌn\n1\nv.\nverb\n1\nmove\t跑1\n\n\n";
        let rec_head_first = "SDICT1\nshared\t\n\n1\nn.\nnoun\n1\nfirst\t首个\n\n\n"
            .replace("shared\t\n", "shared\n");
        let rec_head_second = "SDICT1\nshared\n\n1\nn.\nnoun\n1\nsecond\t后者\n\n\n";
        let rec_alias_two = "SDICT1\njog\n\n1\nv.\nverb\n1\ntrot\t慢跑\n\n\n";
        let mut dat = Vec::new();
        let mut idx = String::from("# SumatraDict idx v1\n");
        let mut append = |alias: &str, rec: &str| {
            let off = dat.len();
            dat.extend_from_slice(rec.as_bytes());
            idx.push_str(&format!("{alias}\t{off}\t{}\t0\t0\t\n", rec.len()));
        };
        append("samealias", rec_alias_only);
        append("samealias", rec_alias_two);
        append("shared", &rec_head_first);
        append("shared", rec_head_second);
        append("onlyalias", rec_alias_only);

        let mut blob = MAGIC.to_vec();
        for part in [idx.as_bytes(), dat.as_slice()] {
            blob.extend_from_slice(&(part.len() as u32).to_le_bytes());
            blob.extend_from_slice(part);
        }
        let parsed = Index::parse(&blob, EntrySource::General).unwrap();
        assert_eq!(parsed.len(), 5);
        assert!(
            parsed
                .lookup("samealias")
                .unwrap()
                .definition
                .contains("跑1")
        );
        assert!(parsed.lookup("shared").unwrap().definition.contains("后者"));
        assert!(
            parsed
                .lookup("onlyalias")
                .unwrap()
                .definition
                .contains("跑1")
        );
    }

    #[test]
    fn unescapes_backslash_before_n_in_single_pass_and_enforces_snapshot_limit() {
        assert_eq!(unescape_definition(r"a\\nb\nc"), "a\\nb\nc");
        assert_eq!(unescape_definition(r"plain"), "plain");

        let dir = tempfile::tempdir().unwrap();
        let big_idx = dir.path().join("SumatraDict.idx");
        let big_dat = dir.path().join("SumatraDict.dat");
        std::fs::write(&big_idx, vec![b'a'; LIMIT / 2]).unwrap();
        std::fs::write(&big_dat, vec![b'b'; LIMIT / 2 + 1024]).unwrap();
        assert!(snapshot(dir.path()).is_err());
    }
}
