use crate::i18n::tr;
use crate::pdf::highlights::Highlight;
use crate::pdf::links::{LinkLocation, LinkTarget};
use crate::pdf::notes::{Note, NoteTextEdit};
use crate::pdf::selection::{SelectionQuery, TextSelection};
use crate::pdf::{
    OutputTarget, PageMatches, PdfDocument, PdfEngine, RenderedPage, SearchOptions,
    outline::Outline,
};
use futures_channel::oneshot::{self, Receiver, Sender};
use std::{
    cell::Cell,
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, Weak},
    thread,
};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Zoom {
    Percent(u16),
    FitWidth { previous_percent: u16 },
}

impl Zoom {
    pub const MIN_PERCENT: u16 = 25;
    pub const MAX_PERCENT: u16 = 400;

    pub fn is_fit_width(self) -> bool {
        matches!(self, Self::FitWidth { .. })
    }

    pub fn manual_percent(self) -> u16 {
        match self {
            Self::Percent(percent) => percent,
            Self::FitWidth { previous_percent } => previous_percent,
        }
    }

    pub fn toggle_fit_width(self) -> Self {
        match self {
            Self::Percent(percent) => Self::FitWidth {
                previous_percent: percent,
            },
            Self::FitWidth { previous_percent } => Self::Percent(previous_percent),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Viewport {
    pub zoom: Zoom,
    pub available_width: f32,
    pub scale: f32,
}

impl Viewport {
    const FULL_PAGE_EDGE: u32 = 4096;
    // A page also needs a GPU texture and may need a second text-enhancement
    // bitmap. Switch to native-resolution tiles before those copies grow large.
    const FULL_PAGE_PIXELS: u64 = 4 * 1024 * 1024;

    fn use_tiles(width: u32, height: u32) -> bool {
        width.max(height) > Self::FULL_PAGE_EDGE
            || u64::from(width) * u64::from(height) > Self::FULL_PAGE_PIXELS
    }

    pub fn device_size(self, size: (f64, f64)) -> (u32, u32) {
        let (w, h) = self.display_size(size);
        let pixels = |v: f32| (v * self.scale).round().max(1.) as u32;
        (pixels(w), pixels(h))
    }
    pub fn needs_tiles(self, size: (f64, f64)) -> bool {
        let (w, h) = self.device_size(size);
        Self::use_tiles(w, h)
    }
    pub fn raster_size(self, size: (f64, f64)) -> (u32, u32) {
        let (width, height) = self.device_size(size);
        let longest = width.max(height);
        if !Self::use_tiles(width, height) {
            return (width, height);
        }
        // Tiles supply native detail. Bound the overview on its long edge even
        // when a narrow page's short edge would round to a single pixel.
        let overview = |edge| {
            (f64::from(edge) * 1536. / f64::from(longest))
                .round()
                .max(1.) as u32
        };
        (overview(width), overview(height))
    }

    pub fn display_size(self, (width, height): (f64, f64)) -> (f32, f32) {
        let display_width = match self.zoom {
            Zoom::FitWidth { .. } => f64::from(self.available_width),
            Zoom::Percent(percent) => width * (96.0 / 72.0) * f64::from(percent) / 100.0,
        };
        let scale = (display_width / width).min(65_536.0 / width.max(height));
        (
            (width * scale).max(1.0) as f32,
            (height * scale).max(1.0) as f32,
        )
    }

    pub fn percent(self, size: (f64, f64)) -> u16 {
        let (width, _) = self.display_size(size);
        (f64::from(width) / (size.0 * 96.0 / 72.0) * 100.0).round() as u16
    }
}

pub struct Page {
    pub bitmap: RenderedPage,
    pub enhanced_text: bool,
    pub lcd_text: bool,
}

pub struct OpenedDocument {
    pub draft_key: Option<String>,
    pub properties: crate::pdf::properties::Properties,
    pub sizes: Vec<(f64, f64)>,
    pub measured: std::ops::Range<usize>,
    pub can_annotate: bool,
}

type Documents = HashMap<u64, (u64, PdfDocument)>;
type Reply<T> = Sender<Result<T, String>>;
type PageSizeResults = Vec<Option<(f64, f64)>>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LabelMatch {
    Exact(usize),
    Folded(usize),
}

fn match_page_label(
    wanted: &str,
    pages: impl Iterator<Item = (usize, String)>,
) -> Option<LabelMatch> {
    let mut fallback = None;
    for (page, label) in pages {
        let label = label.trim();
        if label == wanted {
            return Some(LabelMatch::Exact(page));
        }
        if fallback.is_none() && label.eq_ignore_ascii_case(wanted) {
            fallback = Some(LabelMatch::Folded(page));
        }
    }
    fallback
}

#[derive(Default)]
pub struct MarkupBatch {
    pub highlights: Vec<Highlight>,
    pub notes: Vec<Note>,
    pub edits: Vec<NoteTextEdit>,
    pub graphics: Vec<crate::pdf::graphics::Graphic>,
    pub mark_edits: Vec<crate::pdf::highlights::MarkEdit>,
}

enum RenderTarget {
    Reader {
        enhance_text: bool,
        lcd_text: bool,
        hidden: Vec<usize>,
        prefetch: bool,
    },
    Thumbnail,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Priority {
    High,
    Normal,
    Low,
}

struct QueueState<T> {
    high: VecDeque<T>,
    normal: VecDeque<T>,
    low: VecDeque<T>,
    senders: usize,
}

struct PriorityQueue;

impl PriorityQueue {
    fn channel<T>() -> (PrioritySender<T>, PriorityReceiver<T>) {
        let inner = Arc::new((
            Mutex::new(QueueState {
                high: VecDeque::new(),
                normal: VecDeque::new(),
                low: VecDeque::new(),
                senders: 1,
            }),
            Condvar::new(),
        ));
        (
            PrioritySender {
                inner: inner.clone(),
            },
            PriorityReceiver { inner },
        )
    }
}

struct PrioritySender<T> {
    inner: Arc<(Mutex<QueueState<T>>, Condvar)>,
}

impl<T> Clone for PrioritySender<T> {
    fn clone(&self) -> Self {
        self.inner.0.lock().unwrap().senders += 1;
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T> Drop for PrioritySender<T> {
    fn drop(&mut self) {
        let mut guard = self.inner.0.lock().unwrap();
        guard.senders -= 1;
        if guard.senders == 0 {
            self.inner.1.notify_all();
        }
    }
}

impl<T> PrioritySender<T> {
    fn send(&self, priority: Priority, item: T) {
        let mut guard = self.inner.0.lock().unwrap();
        match priority {
            Priority::High => guard.high.push_back(item),
            Priority::Normal => guard.normal.push_back(item),
            Priority::Low => guard.low.push_back(item),
        }
        self.inner.1.notify_one();
    }
}

struct PriorityReceiver<T> {
    inner: Arc<(Mutex<QueueState<T>>, Condvar)>,
}

impl<T> Iterator for PriorityReceiver<T> {
    type Item = T;

    fn next(&mut self) -> Option<Self::Item> {
        let mut guard = self.inner.0.lock().unwrap();
        loop {
            if let Some(item) = guard
                .high
                .pop_front()
                .or_else(|| guard.normal.pop_front())
                .or_else(|| guard.low.pop_front())
            {
                return Some(item);
            }
            if guard.senders == 0 {
                return None;
            }
            guard = self.inner.1.wait(guard).unwrap();
        }
    }
}

enum Command {
    CommitOriginal(
        u64,
        u64,
        tempfile::TempDir,
        Reply<(Option<String>, crate::pdf::properties::Properties)>,
    ),
    AnnotationListing(u64, usize, Reply<Vec<crate::pdf::graphics::Listing>>),
    DocumentTool(
        u64,
        Option<PathBuf>,
        crate::pdf::doc_tools::Job,
        Reply<String>,
    ),
    Open(
        u64,
        PathBuf,
        Option<String>,
        usize,
        Weak<()>,
        Reply<OpenedDocument>,
    ),
    Render(u64, usize, Viewport, RenderTarget, Reply<Page>),
    Measure(u64, std::ops::Range<usize>, bool, Reply<PageSizeResults>),
    FindPageLabel(
        u64,
        std::ops::Range<usize>,
        Arc<str>,
        Reply<Option<LabelMatch>>,
    ),
    RenderTile(
        u64,
        usize,
        crate::pdf::RasterRegion,
        bool,
        bool,
        Vec<usize>,
        Reply<Vec<u8>>,
    ),
    #[cfg(windows)]
    RenderPrintPage(
        u64,
        Option<PathBuf>,
        usize,
        bool,
        std::sync::mpsc::SyncSender<
            Result<crate::pdf::doc_tools::print::RenderedPrintPage, String>,
        >,
    ),
    #[cfg(windows)]
    EndPrint(std::sync::mpsc::SyncSender<()>),
    SelectText(u64, SelectionQuery, Reply<TextSelection>),
    Snapshot(
        u64,
        Option<PathBuf>,
        usize,
        [f32; 4],
        u16,
        Reply<crate::pdf::snapshot::Snapshot>,
    ),
    ExportAnnotations(u64, OutputTarget, Box<MarkupBatch>, Reply<()>),
    SearchPage(u64, usize, String, SearchOptions, usize, Reply<PageMatches>),
    SearchBatch(
        u64,
        usize,
        usize,
        String,
        SearchOptions,
        usize,
        Reply<crate::pdf::SearchBatch>,
    ),
    Outline(u64, Reply<Outline>),
    ResolveLink(u64, LinkTarget, Reply<LinkLocation>),
    ResolveChapters(u64, Vec<LinkTarget>, Reply<Vec<LinkLocation>>),
    Close,
}

impl Command {
    fn priority(&self) -> Priority {
        match self {
            Self::Open(..)
            | Self::CommitOriginal(..)
            | Self::SelectText(..)
            | Self::ResolveLink(..)
            | Self::Close => Priority::High,
            Self::Render(
                _,
                _,
                _,
                RenderTarget::Reader {
                    prefetch: false, ..
                },
                _,
            )
            | Self::RenderTile(..) => Priority::High,
            Self::Render(_, _, _, RenderTarget::Reader { prefetch: true, .. }, _)
            | Self::Render(_, _, _, RenderTarget::Thumbnail, _)
            | Self::SearchPage(..)
            | Self::SearchBatch(..)
            | Self::Measure(_, _, false, _) => Priority::Low,
            Self::FindPageLabel(..)
            | Self::Outline(..)
            | Self::ResolveChapters(..)
            | Self::AnnotationListing(..)
            | Self::Snapshot(..)
            | Self::ExportAnnotations(..)
            | Self::DocumentTool(..)
            | Self::Measure(_, _, true, _) => Priority::Normal,
            #[cfg(windows)]
            Self::RenderPrintPage(..) | Self::EndPrint(..) => Priority::Normal,
        }
    }
}

pub struct PdfService {
    tx: PrioritySender<(u64, Command)>,
    next_tab: Cell<u64>,
}

impl PdfService {
    pub fn start() -> Self {
        let (tx, rx) = PriorityQueue::channel();
        thread::spawn(move || {
            let mut engine = None;
            let mut documents = Documents::new();
            #[cfg(windows)]
            let mut print_snapshot: Option<(u64, u64, PathBuf, PdfDocument)> = None;
            for (tab, command) in rx {
                let current = |id| {
                    documents
                        .get(&tab)
                        .filter(|(active, _)| *active == id)
                        .map(|(_, doc)| doc)
                        .ok_or_else(|| tr("文档已切换").to_owned())
                };
                match command {
                    Command::CommitOriginal(id, new_id, dir, reply) if !reply.is_canceled() => {
                        let staged = dir.path().join("new.pdf");
                        let result = current(id).and_then(|doc| {
                            doc.replace_original(&staged, documents.values().map(|(_, d)| d))
                        });
                        match result {
                            Ok(doc) => {
                                #[cfg(windows)]
                                if print_snapshot
                                    .as_ref()
                                    .is_some_and(|(t, _, _, _)| *t == tab)
                                {
                                    print_snapshot = None;
                                }
                                let details = (doc.draft_key(), doc.properties());
                                documents.insert(tab, (new_id, doc));
                                let _ = reply.send(Ok(details));
                            }
                            Err(e) => {
                                if dir.path().join("previous.pdf").is_file() {
                                    let _ = dir.keep();
                                }
                                let _ = reply.send(Err(e));
                            }
                        }
                    }
                    Command::AnnotationListing(id, page, reply) if !reply.is_canceled() => {
                        let _ =
                            reply.send(current(id).and_then(|doc| doc.annotation_listing(page)));
                    }
                    Command::DocumentTool(id, snapshot, job, reply) if !reply.is_canceled() => {
                        let result = current(id).and_then(|doc| {
                            doc.run_document_tool(
                                snapshot.as_deref(),
                                job,
                                documents.values().map(|(_, d)| d),
                                || reply.is_canceled(),
                            )
                        });
                        let _ = reply.send(result);
                    }
                    Command::Open(id, path, password, preferred_page, owner, reply)
                        if !reply.is_canceled() && owner.strong_count() != 0 =>
                    {
                        let result = (|| {
                            if engine.is_none() {
                                engine = Some(PdfEngine::load()?);
                            }
                            let new_doc =
                                engine.as_ref().unwrap().open(&path, password.as_deref())?;
                            let first = new_doc.page_size(0)?;
                            let mut sizes = Vec::new();
                            sizes
                                .try_reserve_exact(new_doc.page_count())
                                .map_err(|_| tr("内存不足，无法载入页面尺寸"))?;
                            let count = new_doc.page_count();
                            sizes.resize(count, first);
                            let anchor = preferred_page.min(count - 1);
                            let measured = anchor.saturating_sub(2)..(anchor + 3).min(count);
                            for index in measured.clone().filter(|i| *i != 0) {
                                sizes[index] = new_doc.page_size(index).unwrap_or(first);
                            }
                            Ok((new_doc, sizes, measured))
                        })();
                        match result {
                            Ok((new_doc, sizes, measured)) => {
                                let opened = OpenedDocument {
                                    draft_key: new_doc.draft_key(),
                                    properties: new_doc.properties(),
                                    sizes,
                                    measured,
                                    can_annotate: new_doc.can_annotate(),
                                };
                                if reply.send(Ok(opened)).is_ok() {
                                    #[cfg(windows)]
                                    if print_snapshot
                                        .as_ref()
                                        .is_some_and(|(t, _, _, _)| *t == tab)
                                    {
                                        print_snapshot = None;
                                    }
                                    documents.insert(tab, (id, new_doc));
                                }
                            }
                            Err(error) => {
                                let _ = reply.send(Err(error));
                            }
                        }
                    }
                    Command::FindPageLabel(id, range, wanted, reply) if !reply.is_canceled() => {
                        let result = current(id).map(|doc| {
                            let count = doc.page_count();
                            let pages = range
                                .take_while(|i| *i < count && !reply.is_canceled())
                                .map(|i| (i, doc.page_label(i)));
                            match_page_label(&wanted, pages)
                        });
                        let _ = reply.send(result);
                    }
                    Command::Measure(id, range, _, reply) if !reply.is_canceled() => {
                        let sizes = current(id).map(|doc| {
                            range
                                .take_while(|_| !reply.is_canceled())
                                .map(|i| doc.page_size(i).ok())
                                .collect()
                        });
                        let _ = reply.send(sizes);
                    }
                    Command::Render(id, index, viewport, target, reply) if !reply.is_canceled() => {
                        let _ = reply
                            .send(current(id).and_then(|doc| render(doc, index, viewport, target)));
                    }
                    Command::RenderTile(
                        id,
                        index,
                        region,
                        enhance_text,
                        lcd_text,
                        hidden,
                        reply,
                    ) if !reply.is_canceled() => {
                        let _ = reply.send(current(id).and_then(|doc| {
                            doc.render_tile(index, region, enhance_text, lcd_text, &hidden)
                        }));
                    }
                    #[cfg(windows)]
                    Command::RenderPrintPage(id, snapshot, page, annotations, reply) => {
                        let result = current(id).and_then(|doc| {
                            if let Some(path) = snapshot {
                                let valid = print_snapshot.as_ref().is_some_and(|(t, d, p, _)| {
                                    *t == tab && *d == id && *p == path
                                });
                                if !valid {
                                    let opened = PdfEngine::load_or_reuse(
                                        &mut engine,
                                        &path,
                                        doc.password_str(),
                                    )?;
                                    print_snapshot = Some((tab, id, path, opened));
                                }
                                let cached_doc = &print_snapshot.as_ref().unwrap().3;
                                crate::pdf::doc_tools::print::render_print_page(
                                    cached_doc,
                                    page,
                                    annotations,
                                )
                            } else {
                                crate::pdf::doc_tools::print::render_print_page(
                                    doc,
                                    page,
                                    annotations,
                                )
                            }
                        });
                        let _ = reply.send(result);
                    }
                    #[cfg(windows)]
                    Command::EndPrint(done) => {
                        if print_snapshot
                            .as_ref()
                            .is_some_and(|(t, _, _, _)| *t == tab)
                        {
                            print_snapshot = None;
                        }
                        let _ = done.send(());
                    }
                    Command::SelectText(id, query, reply) if !reply.is_canceled() => {
                        let result = current(id)
                            .and_then(|doc| doc.select_text(query, || reply.is_canceled()));
                        let _ = reply.send(result);
                    }
                    Command::Snapshot(id, edited, page, bounds, dpi, reply)
                        if !reply.is_canceled() =>
                    {
                        let _ = reply
                            .send(current(id).and_then(|doc| {
                                doc.snapshot(edited.as_deref(), page, bounds, dpi)
                            }));
                    }
                    Command::SearchPage(id, page, query, options, limit, reply)
                        if !reply.is_canceled() =>
                    {
                        let result = current(id).and_then(|doc| {
                            doc.search_page(page, &query, options, limit, || reply.is_canceled())
                        });
                        let _ = reply.send(result);
                    }
                    Command::SearchBatch(id, start, max_pages, query, options, limit, reply)
                        if !reply.is_canceled() =>
                    {
                        let result = current(id).and_then(|doc| {
                            doc.search_batch(start, max_pages, &query, options, limit, || {
                                reply.is_canceled()
                            })
                        });
                        let _ = reply.send(result);
                    }
                    Command::ExportAnnotations(id, output, batch, reply)
                        if !reply.is_canceled() =>
                    {
                        let result = current(id).and_then(|doc| {
                            doc.export_markup_to(
                                output,
                                crate::pdf::highlights::MarkupSlice {
                                    highlights: &batch.highlights,
                                    notes: &batch.notes,
                                    edits: &batch.edits,
                                    graphics: &batch.graphics,
                                    mark_edits: &batch.mark_edits,
                                },
                                documents.values().map(|(_, d)| d),
                                || reply.is_canceled(),
                            )
                        });
                        let _ = reply.send(result);
                    }
                    Command::Outline(id, reply) if !reply.is_canceled() => {
                        let _ = reply.send(current(id).map(PdfDocument::outline));
                    }
                    Command::ResolveLink(id, target, reply) if !reply.is_canceled() => {
                        let _ = reply.send(current(id).and_then(|doc| doc.resolve_link(target)));
                    }
                    Command::ResolveChapters(id, targets, reply) if !reply.is_canceled() => {
                        let result = current(id).and_then(|doc| doc.resolve_chapters(&targets));
                        let _ = reply.send(result);
                    }
                    Command::Close => {
                        #[cfg(windows)]
                        if print_snapshot
                            .as_ref()
                            .is_some_and(|(t, _, _, _)| *t == tab)
                        {
                            print_snapshot = None;
                        }
                        documents.remove(&tab);
                        if documents.is_empty()
                            && let Some(e) = &engine
                        {
                            e.clear_backdrop();
                        }
                    }
                    _ => {}
                }
            }
        });
        Self {
            tx,
            next_tab: Cell::new(0),
        }
    }

    pub fn new_tab(&self) -> PdfWorker {
        let tab = self.next_tab.get();
        self.next_tab.set(tab + 1);
        PdfWorker {
            tab,
            tx: self.tx.clone(),
            owner: Arc::new(()),
        }
    }
}

/// A single tab's channel to the PDFium thread. Dropping it also releases its mapped PDF.
pub struct PdfWorker {
    tab: u64,
    tx: PrioritySender<(u64, Command)>,
    owner: Arc<()>,
}

impl Drop for PdfWorker {
    fn drop(&mut self) {
        self.tx.send(Priority::High, (self.tab, Command::Close));
    }
}

impl PdfWorker {
    pub fn commit_original(
        &self,
        id: u64,
        new_id: u64,
        dir: tempfile::TempDir,
    ) -> Receiver<Result<(Option<String>, crate::pdf::properties::Properties), String>> {
        self.request(|reply| Command::CommitOriginal(id, new_id, dir, reply))
    }
    pub fn annotation_listing(
        &self,
        id: u64,
        page: usize,
    ) -> Receiver<Result<Vec<crate::pdf::graphics::Listing>, String>> {
        self.request(|r| Command::AnnotationListing(id, page, r))
    }
    pub fn document_tool(
        &self,
        id: u64,
        snapshot: Option<PathBuf>,
        job: crate::pdf::doc_tools::Job,
    ) -> Receiver<Result<String, String>> {
        self.request(move |reply| Command::DocumentTool(id, snapshot, job, reply))
    }
    fn request<T>(&self, make: impl FnOnce(Reply<T>) -> Command) -> Receiver<Result<T, String>> {
        let (tx, rx) = oneshot::channel();
        let command = make(tx);
        let priority = command.priority();
        self.tx.send(priority, (self.tab, command));
        rx
    }

    #[cfg(test)]
    pub fn open(&self, id: u64, path: PathBuf) -> Receiver<Result<OpenedDocument, String>> {
        self.open_with_password(id, path, None, 0)
    }

    pub fn open_with_password(
        &self,
        id: u64,
        path: PathBuf,
        password: Option<String>,
        preferred_page: usize,
    ) -> Receiver<Result<OpenedDocument, String>> {
        self.request(|reply| {
            Command::Open(
                id,
                path,
                password,
                preferred_page,
                Arc::downgrade(&self.owner),
                reply,
            )
        })
    }

    pub(crate) fn find_page_label(
        &self,
        id: u64,
        range: std::ops::Range<usize>,
        wanted: Arc<str>,
    ) -> Receiver<Result<Option<LabelMatch>, String>> {
        self.request(|reply| Command::FindPageLabel(id, range, wanted, reply))
    }

    pub fn measure(
        &self,
        id: u64,
        range: std::ops::Range<usize>,
        urgent: bool,
    ) -> Receiver<Result<PageSizeResults, String>> {
        self.request(|reply| Command::Measure(id, range, urgent, reply))
    }

    #[cfg(windows)]
    pub fn print_handle(&self) -> PrintSender {
        PrintSender {
            tab: self.tab,
            tx: self.tx.clone(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &self,
        id: u64,
        index: usize,
        view: Viewport,
        enhance_text: bool,
        lcd_text: bool,
        hidden: Vec<usize>,
        prefetch: bool,
    ) -> Receiver<Result<Page, String>> {
        self.request(|reply| {
            Command::Render(
                id,
                index,
                view,
                RenderTarget::Reader {
                    enhance_text,
                    lcd_text,
                    hidden,
                    prefetch,
                },
                reply,
            )
        })
    }

    pub fn render_thumbnail(
        &self,
        id: u64,
        index: usize,
        view: Viewport,
    ) -> Receiver<Result<Page, String>> {
        self.request(|reply| Command::Render(id, index, view, RenderTarget::Thumbnail, reply))
    }

    pub fn render_tile(
        &self,
        id: u64,
        index: usize,
        region: crate::pdf::RasterRegion,
        enhance_text: bool,
        lcd_text: bool,
        hidden: Vec<usize>,
    ) -> Receiver<Result<Vec<u8>, String>> {
        self.request(|reply| {
            Command::RenderTile(id, index, region, enhance_text, lcd_text, hidden, reply)
        })
    }

    pub fn snapshot(
        &self,
        id: u64,
        edited: Option<PathBuf>,
        page: usize,
        bounds: [f32; 4],
        dpi: u16,
    ) -> Receiver<Result<crate::pdf::snapshot::Snapshot, String>> {
        self.request(|reply| Command::Snapshot(id, edited, page, bounds, dpi, reply))
    }

    // A single page per request lets display and word lookup work arrive between search pages.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn search_page(
        &self,
        id: u64,
        page: usize,
        query: String,
        options: SearchOptions,
        limit: usize,
    ) -> Receiver<Result<PageMatches, String>> {
        self.request(|reply| Command::SearchPage(id, page, query, options, limit, reply))
    }

    pub fn search_batch(
        &self,
        id: u64,
        start_page: usize,
        max_pages: usize,
        query: String,
        options: SearchOptions,
        limit: usize,
    ) -> Receiver<Result<crate::pdf::SearchBatch, String>> {
        self.request(|reply| {
            Command::SearchBatch(id, start_page, max_pages, query, options, limit, reply)
        })
    }

    pub fn outline(&self, id: u64) -> Receiver<Result<Outline, String>> {
        self.request(|reply| Command::Outline(id, reply))
    }

    #[cfg(test)]
    pub fn export_annotations(
        &self,
        id: u64,
        path: PathBuf,
        highlights: Vec<Highlight>,
        notes: Vec<Note>,
        edits: Vec<NoteTextEdit>,
    ) -> Receiver<Result<(), String>> {
        self.export_markup(
            id,
            path,
            MarkupBatch {
                highlights,
                notes,
                edits,
                ..Default::default()
            },
        )
    }
    pub fn export_markup(
        &self,
        id: u64,
        path: PathBuf,
        batch: MarkupBatch,
    ) -> Receiver<Result<(), String>> {
        match OutputTarget::capture(&path) {
            Ok(output) => {
                self.request(|reply| Command::ExportAnnotations(id, output, Box::new(batch), reply))
            }
            Err(error) => {
                let (tx, rx) = oneshot::channel();
                let _ = tx.send(Err(error));
                rx
            }
        }
    }

    pub fn resolve_link(
        &self,
        id: u64,
        target: LinkTarget,
    ) -> Receiver<Result<LinkLocation, String>> {
        self.request(|reply| Command::ResolveLink(id, target, reply))
    }

    pub fn resolve_chapters(
        &self,
        id: u64,
        targets: Vec<LinkTarget>,
    ) -> Receiver<Result<Vec<LinkLocation>, String>> {
        self.request(|reply| Command::ResolveChapters(id, targets, reply))
    }

    pub fn select_text(
        &self,
        id: u64,
        query: SelectionQuery,
    ) -> Receiver<Result<TextSelection, String>> {
        self.request(|reply| Command::SelectText(id, query, reply))
    }
}

#[cfg(windows)]
#[derive(Clone)]
pub struct PrintSender {
    tab: u64,
    tx: PrioritySender<(u64, Command)>,
}

#[cfg(windows)]
impl PrintSender {
    pub fn render_page_blocking(
        &self,
        id: u64,
        snapshot: Option<PathBuf>,
        page: usize,
        annotations: bool,
    ) -> Result<crate::pdf::doc_tools::print::RenderedPrintPage, String> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.tx.send(
            Priority::Normal,
            (
                self.tab,
                Command::RenderPrintPage(id, snapshot, page, annotations, tx),
            ),
        );
        rx.recv().map_err(|_| tr("PDF 工作线程已停止").to_owned())?
    }

    pub fn end_print_blocking(&self) {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.tx
            .send(Priority::Normal, (self.tab, Command::EndPrint(tx)));
        let _ = rx.recv();
    }
}

fn render(
    doc: &PdfDocument,
    index: usize,
    viewport: Viewport,
    target: RenderTarget,
) -> Result<Page, String> {
    let size = viewport.raster_size(doc.page_size(index)?);
    let (bitmap, enhanced_text, lcd_text) = match target {
        RenderTarget::Reader {
            enhance_text,
            lcd_text,
            hidden,
            ..
        } => (
            doc.render_for_screen(index, size, enhance_text, lcd_text, &hidden)?,
            enhance_text,
            lcd_text,
        ),
        RenderTarget::Thumbnail => (doc.render_thumbnail(index, size)?, false, false),
    };
    Ok(Page {
        bitmap,
        enhanced_text,
        lcd_text,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn printed_labels_prefer_exact_case_and_use_the_first_mapped_page() {
        let pages = ["iv", "IV", "IV", "A-12", "附录一", " 11 "];
        let find = |query| match_page_label(query, pages.iter().map(|p| p.to_string()).enumerate());
        assert_eq!(find("IV"), Some(LabelMatch::Exact(1)));
        assert_eq!(find("iV"), Some(LabelMatch::Folded(0)));
        assert_eq!(find("a-12"), Some(LabelMatch::Folded(3)));
        assert_eq!(find("附录一"), Some(LabelMatch::Exact(4)));
        assert_eq!(find("11"), Some(LabelMatch::Exact(5)));
        assert_eq!(find("A-1"), None);
    }

    pub(super) fn receive<T>(mut rx: Receiver<Result<T, String>>) -> Result<T, String> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            if let Some(response) = rx.try_recv().expect("PDF worker stopped") {
                return response;
            }
            assert!(std::time::Instant::now() < deadline, "PDF worker timed out");
            thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// The backend PDFium integration test calls this after releasing its sole engine.
    pub(crate) fn check_document_tabs(first_path: &std::path::Path) {
        let second_path = first_path.with_extension("second.pdf");
        // Equal-length replacement keeps the fixture's cross-reference offsets intact.
        let pdf = std::fs::read_to_string(first_path).unwrap();
        std::fs::write(
            &second_path,
            pdf.replace("(River sediment)", "(River currents)"),
        )
        .unwrap();
        let service = PdfService::start();
        let first = service.new_tab();
        let second = service.new_tab();
        let a = first.open(1, first_path.to_owned());
        let b = second.open(1, second_path.clone());
        let first_doc = receive(a).unwrap();
        assert!(first_doc.can_annotate);
        assert_eq!(first_doc.sizes.len(), 2);
        assert_eq!(receive(b).unwrap().sizes.len(), 2);
        assert_eq!(
            receive(first.find_page_label(1, 0..2, "iv".into())).unwrap(),
            Some(LabelMatch::Exact(0))
        );
        assert_eq!(
            receive(first.find_page_label(1, 0..2, "A-12".into())).unwrap(),
            Some(LabelMatch::Exact(1))
        );
        assert_eq!(
            receive(first.find_page_label(1, 0..1, "A-12".into())).unwrap(),
            None
        );
        assert!(receive(first.find_page_label(2, 0..2, "iv".into())).is_err());
        let view = Viewport {
            zoom: Zoom::FitWidth {
                previous_percent: 100,
            },
            available_width: 400.,
            scale: 1.,
        };
        let source = receive(first.render(1, 0, view, false, false, vec![], false))
            .unwrap()
            .bitmap;
        assert_eq!(source.label, "iv");
        let destination = source
            .links
            .iter()
            .filter_map(|link| match link.target {
                crate::pdf::links::LinkAction::Internal(target) => {
                    Some(receive(first.resolve_link(1, target)).unwrap())
                }
                _ => None,
            })
            .find(|l| l.page == 1 && l.y.is_some())
            .unwrap();
        let preview = receive(first.render_thumbnail(1, destination.page, view))
            .unwrap()
            .bitmap;
        assert_eq!((preview.width, preview.height), (400, 800));
        assert_eq!(preview.bgra.len(), 400 * 800 * 4);
        let marks = vec![Highlight {
            style: Default::default(),
            pages: vec![(
                0,
                receive(first.search_page(1, 0, "sediment".into(), Default::default(), 4))
                    .unwrap()
                    .hits
                    .remove(0)
                    .rects,
            )],
            color: [255, 195, 70],
        }];
        let alias = second_path.with_extension("alias.pdf");
        std::fs::hard_link(&second_path, &alias).unwrap();
        for target in [&second_path, &alias] {
            let error = receive(first.export_annotations(
                1,
                target.to_owned(),
                marks.clone(),
                vec![],
                vec![],
            ))
            .unwrap_err();
            assert!(error.contains("打开"));
        }
        std::fs::remove_file(alias).unwrap();

        // Generations are local to each tab. A failed open preserves that tab's current PDF.
        assert!(receive(first.open(2, first_path.with_extension("missing"))).is_err());
        assert!(receive(first.outline(2)).is_err());
        assert_eq!(
            receive(first.search_page(1, 0, "sediment".into(), Default::default(), 4))
                .unwrap()
                .hits
                .len(),
            1
        );
        assert!(
            receive(second.search_page(1, 0, "sediment".into(), Default::default(), 4))
                .unwrap()
                .hits
                .is_empty()
        );

        drop(first);
        assert_eq!(
            receive(second.search_page(1, 0, "currents".into(), Default::default(), 4))
                .unwrap()
                .hits
                .len(),
            1
        );
        let writable =
            |path: &std::path::Path| std::fs::File::options().write(true).open(path).is_ok();
        assert!(writable(first_path));
        #[cfg(windows)]
        assert!(!writable(&second_path));
        drop(second);
        // A reply on the same thread ensures it has processed both close requests.
        assert!(receive(service.new_tab().outline(1)).is_err());
        assert!(writable(&second_path));
        std::fs::remove_file(second_path).unwrap();
    }

    #[test]
    fn screen_raster_uses_both_device_dimensions_at_fractional_dpi() {
        let view = Viewport {
            zoom: Zoom::Percent(100),
            available_width: 900.,
            scale: 1.25,
        };
        // Re-deriving height from the rounded width of 992 px would give 1404.
        assert_eq!(view.raster_size((595., 842.)), (992, 1403));
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            let view = Viewport { scale, ..view };
            for size in [(595.28, 841.89), (841.89, 595.28)] {
                assert_eq!(view.raster_size(size), view.device_size(size));
            }
        }
        assert_eq!(view.raster_size((1., 40_000.)), (1, 1536));
        assert_eq!(view.raster_size((40_000., 1.)), (1536, 1));
        assert!(!Viewport::use_tiles(2048, 2048));
        assert!(Viewport::use_tiles(2049, 2048));
        assert!(Viewport::use_tiles(4097, 1));
    }

    #[test]
    fn portrait_and_landscape_share_fit_width_but_keep_their_heights() {
        let view = Viewport {
            zoom: Zoom::FitWidth {
                previous_percent: 100,
            },
            available_width: 600.0,
            scale: 2.0,
        };
        let portrait = (300.0, 600.0);
        let landscape = (600.0, 300.0);
        assert_eq!(view.display_size(portrait), (600.0, 1200.0));
        assert_eq!(view.percent(portrait), 150);
        assert_eq!(view.display_size(landscape), (600.0, 300.0));
        assert_eq!(view.percent(landscape), 75);
        let view = Viewport {
            zoom: Zoom::Percent(100),
            ..view
        };
        assert_eq!(view.display_size(portrait), (400.0, 800.0));
        assert_eq!(view.display_size(landscape), (800.0, 400.0));
    }

    #[test]
    fn priority_queue_drains_high_normal_then_low_and_closes_on_sender_drop() {
        let (tx, mut rx) = PriorityQueue::channel();
        let tx2 = tx.clone();
        tx.send(Priority::Low, "low-1");
        tx.send(Priority::Normal, "normal-1");
        tx2.send(Priority::Low, "low-2");
        tx.send(Priority::High, "high-1");
        tx2.send(Priority::Normal, "normal-2");
        tx2.send(Priority::High, "high-2");
        drop(tx);
        drop(tx2);
        let order: Vec<_> = rx.by_ref().collect();
        assert_eq!(
            order,
            vec!["high-1", "high-2", "normal-1", "normal-2", "low-1", "low-2"]
        );
        assert_eq!(rx.next(), None);
    }
}
