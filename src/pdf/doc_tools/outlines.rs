use super::*;
use crate::i18n::tr;
use crate::pdf::{
    links::{DestinationView, LinkTarget},
    outline::OutlineEntry,
};
use lopdf::{Dictionary, Document, Object, ObjectId, dictionary};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    io::Seek,
};

/// Index once so splitting a long manual does not walk its entire outline for every output.
pub(super) struct SourceOutline {
    entries: Vec<OutlineEntry>,
    parents: Vec<Option<usize>>,
    on_page: HashMap<usize, Vec<usize>>,
    web: Vec<usize>,
    page_count: usize,
}

impl SourceOutline {
    pub(super) fn read(doc: &PdfDocument) -> Self {
        let entries = doc.read_outline(None).entries;
        let mut parents = Vec::with_capacity(entries.len());
        let mut ancestors = Vec::new();
        let mut on_page = HashMap::<_, Vec<_>>::new();
        let mut web = Vec::new();
        for (index, entry) in entries.iter().enumerate() {
            ancestors.truncate(entry.depth);
            parents.push(ancestors.last().copied());
            ancestors.push(index);
            if let Some(target) = entry.target {
                on_page.entry(target.page).or_default().push(index);
            } else if entry.uri.is_some() {
                web.push(index);
            }
        }
        Self {
            entries,
            parents,
            on_page,
            web,
            page_count: doc.count,
        }
    }
}

struct Item {
    title: String,
    parent: usize,
    open: bool,
    target: Option<LinkTarget>,
    uri: Option<String>,
}

#[derive(Default)]
pub(super) struct OutputOutline(Vec<Item>);

impl OutputOutline {
    pub(super) fn append(
        &mut self,
        source: &SourceOutline,
        pages: impl IntoIterator<Item = usize>,
        offset: usize,
    ) {
        if source.entries.is_empty() {
            return;
        }
        let mut page_map = HashMap::new();
        let mut keep = BTreeSet::new();
        let mut retain_path = |index| {
            let mut ancestor = Some(index);
            while let Some(i) = ancestor {
                if !keep.insert(i) {
                    break;
                }
                ancestor = source.parents[i];
            }
        };
        let pages = pages.into_iter();
        let mut web_pages = (!source.web.is_empty()
            && pages.size_hint().1.is_none_or(|n| n >= source.page_count))
        .then(HashSet::new);
        for (to, from) in pages.enumerate() {
            if let Some(set) = &mut web_pages {
                set.insert(from);
            }
            let Some(indices) = source.on_page.get(&from) else {
                continue;
            };
            // Multiple copies of a page share the first occurrence's bookmark.
            let std::collections::hash_map::Entry::Vacant(slot) = page_map.entry(from) else {
                continue;
            };
            slot.insert(offset + to);
            for &index in indices {
                retain_path(index);
            }
        }
        if web_pages.is_some_and(|pages| pages.len() == source.page_count) {
            for &index in &source.web {
                retain_path(index);
            }
        }
        let mut item_ids = HashMap::new();
        for i in keep {
            let entry = &source.entries[i];
            let parent = source.parents[i].map_or(0, |p| item_ids[&p]);
            let target = entry.target.and_then(|mut t| {
                t.page = *page_map.get(&t.page)?;
                Some(t)
            });
            self.0.push(Item {
                parent,
                title: entry.title.clone(),
                open: entry.open,
                target,
                uri: entry.uri.clone(),
            });
            item_ids.insert(i, self.0.len());
        }
    }

    pub(super) fn save(&self, api: &Api, raw: Raw, file: &mut File) -> Result<(), String> {
        highlights::save_document(api, raw, file, false)?;
        if self.0.is_empty() {
            return Ok(());
        }
        // PDFium's page importer copies page objects, but its public API does not write the
        // catalog outline tree. Edit only the staged, newly generated, unencrypted PDF.
        let mut write = || -> Result<(), Box<dyn std::error::Error>> {
            file.rewind()?;
            let mut reader = std::io::BufReader::new(&*file);
            let mut doc = Document::load_from_with_options(&mut reader, Default::default())?;
            self.attach(&mut doc)?;
            file.rewind()?;
            file.set_len(0)?;
            let mut writer = std::io::BufWriter::new(&mut *file);
            doc.save_to(&mut writer)?;
            std::io::Write::flush(&mut writer)?;
            Ok(())
        };
        write().map_err(|e| {
            crate::tr_format!(
                "无法写入导出文档的目录：{e}",
                "Could not write the document outline: {e}"
            )
        })
    }

    fn attach(&self, doc: &mut Document) -> lopdf::Result<()> {
        let pages: Vec<_> = doc.page_iter().collect();
        let ids: Vec<_> = (0..=self.0.len()).map(|_| doc.new_object_id()).collect();
        let mut nodes = vec![Dictionary::new(); ids.len()];
        nodes[0].set("Type", "Outlines");
        let mut last = vec![None::<usize>; ids.len()];
        let mut visible = vec![0i64; ids.len()];
        for (item, i) in self.0.iter().zip(1..) {
            let parent = item.parent;
            nodes[i].set("Title", lopdf::text_string(&item.title));
            nodes[i].set("Parent", ids[parent]);
            if let Some(target) = item.target {
                let page_id = pages
                    .get(target.page)
                    .ok_or_else(|| lopdf::Error::InvalidOutline(tr("目标页码超出范围").into()))?;
                nodes[i].set("Dest", destination(*page_id, target));
            } else if let Some(uri) = &item.uri {
                nodes[i].set(
                    "A",
                    dictionary! { "S" => "URI", "URI" => Object::string_literal(uri.as_bytes()) },
                );
            }
            if let Some(previous) = last[parent].replace(i) {
                nodes[i].set("Prev", ids[previous]);
                nodes[previous].set("Next", ids[i]);
            } else {
                nodes[parent].set("First", ids[i]);
            }
            nodes[parent].set("Last", ids[i]);
        }
        for i in (1..ids.len()).rev() {
            let item = &self.0[i - 1];
            let children = visible[i];
            if children > 0 {
                nodes[i].set("Count", if item.open { children } else { -children });
            }
            visible[item.parent] += 1 + if item.open { children } else { 0 };
        }
        nodes[0].set("Count", visible[0]);
        doc.catalog_mut()?.set("Outlines", ids[0]);
        for (id, node) in ids.into_iter().zip(nodes) {
            doc.objects.insert(id, Object::Dictionary(node));
        }
        Ok(())
    }
}

fn destination(page: ObjectId, target: LinkTarget) -> Object {
    let (x, y) = match target.view {
        DestinationView::Point { x, y } => (x, y),
        _ => (None, None),
    };
    let num = |v: Option<f32>| v.map_or(Object::Null, Object::Real);
    let mode = match target.mode {
        1 => "XYZ",
        3 => "FitH",
        4 => "FitV",
        5 if matches!(target.view, DestinationView::Rectangle(_)) => "FitR",
        6 => "FitB",
        7 => "FitBH",
        8 => "FitBV",
        _ => "Fit",
    };
    let mut dest = vec![
        Object::Reference(page),
        Object::Name(mode.as_bytes().to_vec()),
    ];
    match mode {
        "XYZ" => dest.extend([num(x), num(y), num(target.zoom)]),
        "FitH" | "FitBH" => dest.push(num(y)),
        "FitV" | "FitBV" => dest.push(num(x)),
        "FitR" => {
            if let DestinationView::Rectangle(rect) = target.view {
                dest.extend(rect.map(Object::Real));
            }
        }
        _ => (),
    }
    Object::Array(dest)
}

#[cfg(test)]
pub(super) fn check_reordered_outline(doc: &PdfDocument) {
    let entries = doc.read_outline(None).entries;
    let titles_and_pages: Vec<_> = entries
        .iter()
        .map(|e| (e.title.as_str(), e.depth, e.target.map(|t| t.page)))
        .collect();
    assert_eq!(
        titles_and_pages,
        [
            ("目录", 0, Some(1)),
            ("Sediment", 1, Some(0)),
            ("Basin", 1, Some(0)),
            ("External reference", 0, None),
            ("目录", 0, Some(3)),
            ("Sediment", 1, Some(4)),
            ("Basin", 1, Some(4)),
            ("External reference", 0, None),
        ]
    );
    assert_eq!(entries[3].uri.as_deref(), Some("https://example.org/"));
    for (node, x, y) in [(1, 80., 90.), (2, 130., 50.), (5, 80., 90.), (6, 130., 50.)] {
        let t = entries[node].target.unwrap();
        assert_eq!(t.mode, 1);
        assert!(
            matches!(t.view, DestinationView::Point { x: Some(a), y: Some(b) } if (a,b) == (x,y))
        );
    }
}

#[cfg(test)]
pub(super) fn check_extracted_outline(doc: &PdfDocument) {
    let entries = doc.outline().entries;
    assert_eq!(entries.len(), 3);
    assert!(entries[0].target.is_none()); // Retain the parent heading of two surviving destinations.
    assert_eq!(entries[0].title, "目录");
    for node in &entries[1..] {
        assert_eq!(node.depth, 1);
        assert_eq!(node.target.unwrap().page, 0);
    }
}
