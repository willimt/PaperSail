use super::{Api, OwnedHandle, PdfDocument, Raw};
use crate::i18n::tr;
use std::ptr;

/// Coordinates used for hit testing are fractions of the rendered page, from its top left.
#[derive(Clone, Debug)]
pub(crate) struct LinkRegion {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    corners: [[f32; 2]; 4],
}

impl LinkRegion {
    fn from_points(mut corners: [[f32; 2]; 4]) -> Option<Self> {
        let mut left = 1_f32;
        let mut top = 1_f32;
        let mut right = 0_f32;
        let mut bottom = 0_f32;
        for [x, y] in corners {
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
        }
        left = left.max(0.);
        top = top.max(0.);
        right = right.min(1.);
        bottom = bottom.min(1.);
        if left >= right || top >= bottom {
            return None;
        }
        // Both perimeter order and two pairs of text-edge endpoints occur in PDFs.
        let center_x = corners.iter().map(|p| p[0]).sum::<f32>() / 4.;
        let center_y = corners.iter().map(|p| p[1]).sum::<f32>() / 4.;
        let angle = |p: &[f32; 2]| (p[1] - center_y).atan2(p[0] - center_x);
        corners.sort_by(|a, b| angle(a).total_cmp(&angle(b)));
        Some(Self {
            left,
            top,
            right,
            bottom,
            corners,
        })
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        if !(self.left..=self.right).contains(&x) || !(self.top..=self.bottom).contains(&y) {
            return false;
        }
        (0..4).all(|i| {
            let [x0, y0] = self.corners[i];
            let [x1, y1] = self.corners[(i + 1) % 4];
            (x1 - x0) * (y - y0) - (y1 - y0) * (x - x0) >= -1.0e-9
        })
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PageLink {
    pub regions: Vec<LinkRegion>,
    pub target: LinkAction,
}

#[derive(Clone, Debug)]
pub(crate) enum LinkAction {
    Internal(LinkTarget),
    Web(String),
}

fn web_url(bytes: &[u8]) -> Option<String> {
    let raw = std::str::from_utf8(bytes.strip_suffix(&[0]).unwrap_or(bytes)).ok()?;
    if raw.chars().any(char::is_control) {
        return None;
    }
    let url = url::Url::parse(raw).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.into())
}

impl PageLink {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.regions.iter().any(|region| region.contains(x, y))
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct LinkTarget {
    pub page: usize,
    pub(super) view: DestinationView,
    pub(super) mode: u32,
    pub(super) zoom: Option<f32>,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum DestinationView {
    Page,
    Point { x: Option<f32>, y: Option<f32> },
    Rectangle([f32; 4]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LinkLocation {
    pub page: usize,
    pub x: Option<f32>,
    pub y: Option<f32>,
}

pub(super) fn project(api: &Api, page: Raw, x: f32, y: f32) -> Option<[f32; 2]> {
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    const GRID: i32 = 1 << 16;
    let (mut dx, mut dy) = (0, 0);
    let ok = unsafe {
        (api.FPDF_PageToDevice)(
            page,
            0,
            0,
            GRID,
            GRID,
            0,
            x.into(),
            y.into(),
            &mut dx,
            &mut dy,
        )
    };
    (ok != 0).then_some([dx as f32 / GRID as f32, dy as f32 / GRID as f32])
}

impl PdfDocument {
    // Reuse the source page opened for rendering. No borrowed PDFium handles leave the worker.
    pub(super) fn page_links(&self, page: Raw) -> Vec<PageLink> {
        let api = &self.runtime.api;
        let mut links = Vec::new();
        let mut pos = 0;
        let mut link = ptr::null_mut();
        while unsafe { (api.FPDFLink_Enumerate)(page, &mut pos, &mut link) } != 0 {
            if link.is_null() {
                continue;
            }
            let raw = unsafe { (api.FPDFLink_GetAnnot)(page, link) };
            if !raw.is_null() {
                let annotation = OwnedHandle {
                    raw,
                    close: api.FPDFPage_CloseAnnot,
                };
                let flags = unsafe { (api.FPDFAnnot_GetFlags)(annotation.raw) };
                if flags & (2 | 32) != 0 {
                    continue;
                } // Hidden or NoView.
            }
            if let Some(target) = self.link_target(link) {
                let regions = link_regions(api, page, link);
                if !regions.is_empty() {
                    links.push(PageLink { target, regions });
                }
            }
        }
        links
    }

    fn link_target(&self, link: Raw) -> Option<LinkAction> {
        let api = &self.runtime.api;
        let doc = self.handle.raw;
        unsafe {
            // PDFium resolves named destinations against this document's name tree.
            let mut dest = (api.FPDFLink_GetDest)(doc, link);
            if dest.is_null() {
                let action = (api.FPDFLink_GetAction)(link);
                if action.is_null() {
                    return None;
                }
                match (api.FPDFAction_GetType)(action) {
                    1 => dest = (api.FPDFAction_GetDest)(doc, action),
                    3 => return self.web_action(action).map(LinkAction::Web),
                    _ => return None,
                }
            }
            self.destination_target(dest).map(LinkAction::Internal)
        }
    }

    pub(super) fn web_action(&self, action: Raw) -> Option<String> {
        let get = self.runtime.api.FPDFAction_GetURIPath;
        unsafe {
            let len = get(self.handle.raw, action, ptr::null_mut(), 0);
            if !(2..=32768).contains(&len) {
                return None;
            }
            let mut bytes = vec![0u8; len as usize];
            if get(self.handle.raw, action, bytes.as_mut_ptr().cast(), len) != len {
                return None;
            }
            web_url(&bytes)
        }
    }

    /// Copy a local PDF destination while its owning document is open. Page-space
    /// coordinates are projected only when the reader follows the destination.
    pub(super) fn destination_target(&self, dest: Raw) -> Option<LinkTarget> {
        let api = &self.runtime.api;
        let doc = self.handle.raw;
        unsafe {
            if dest.is_null() {
                return None;
            }
            let page = usize::try_from((api.FPDFDest_GetDestPageIndex)(doc, dest)).ok()?;
            if page >= self.count {
                return None;
            }
            let mut count = 0;
            let mut p = [0_f32; 4];
            let mode = (api.FPDFDest_GetView)(dest, &mut count, p.as_mut_ptr());
            let finite = |v: f32| v.is_finite().then_some(v);
            let mut target_zoom = None;
            let view = match mode {
                1 => {
                    let (mut has_x, mut has_y, mut has_zoom) = (0, 0, 0);
                    let (mut x, mut y, mut zoom) = (0., 0., 0.);
                    (api.FPDFDest_GetLocationInPage)(
                        dest,
                        &mut has_x,
                        &mut has_y,
                        &mut has_zoom,
                        &mut x,
                        &mut y,
                        &mut zoom,
                    );
                    target_zoom = finite(zoom).filter(|_| has_zoom != 0);
                    DestinationView::Point {
                        x: finite(x).filter(|_| has_x != 0),
                        y: finite(y).filter(|_| has_y != 0),
                    }
                }
                3 | 7 if count >= 1 => DestinationView::Point {
                    x: None,
                    y: finite(p[0]),
                }, // FitH / FitBH
                4 | 8 if count >= 1 => DestinationView::Point {
                    x: finite(p[0]),
                    y: None,
                }, // FitV / FitBV
                5 if count == 4 && p.iter().all(|v| v.is_finite()) => DestinationView::Rectangle(p),
                _ => DestinationView::Page,
            };
            Some(LinkTarget {
                page,
                view,
                mode,
                zoom: target_zoom,
            })
        }
    }

    pub(crate) fn resolve_link(&self, target: LinkTarget) -> Result<LinkLocation, String> {
        if target.page >= self.count {
            return Err(tr("链接目标页超出文档范围").into());
        }
        if matches!(
            target.view,
            DestinationView::Page | DestinationView::Point { x: None, y: None }
        ) {
            return Ok(LinkLocation {
                page: target.page,
                x: None,
                y: None,
            });
        }
        // Open the target only for navigation or a settled hover, never for an entire link list.
        let page = self.page(target.page)?;
        Ok(self.project_target(target, page.raw))
    }

    /// Resolve all outline entries for the current page with a single PDFium page load.
    pub(crate) fn resolve_chapters(
        &self,
        targets: &[LinkTarget],
    ) -> Result<Vec<LinkLocation>, String> {
        let Some(first) = targets.first() else {
            return Ok(Vec::new());
        };
        if targets.iter().any(|target| target.page != first.page) {
            return Err(tr("目录条目指向了不同的页面").into());
        }
        let page = self.page(first.page)?;
        Ok(targets
            .iter()
            .map(|target| self.project_target(*target, page.raw))
            .collect())
    }

    fn project_target(&self, target: LinkTarget, page: Raw) -> LinkLocation {
        let mut location = LinkLocation {
            page: target.page,
            x: None,
            y: None,
        };
        let api = &self.runtime.api;
        let fraction = |x, y| project(api, page, x, y).map(|p| p.map(|v| v.clamp(0., 1.)));
        match target.view {
            DestinationView::Point { x, y } => {
                if let Some([dx, dy]) = fraction(x.unwrap_or(0.), y.unwrap_or(0.)) {
                    let swap = matches!(unsafe { (api.FPDFPage_GetRotation)(page) }, 1 | 3);
                    location.x = (if swap { y } else { x }).map(|_| dx);
                    location.y = (if swap { x } else { y }).map(|_| dy);
                }
            }
            DestinationView::Rectangle([left, bottom, right, top]) => {
                if let (Some(a), Some(b)) = (fraction(left, bottom), fraction(right, top)) {
                    location.x = Some(a[0].min(b[0]));
                    location.y = Some(a[1].min(b[1]));
                }
            }
            DestinationView::Page => {}
        }
        location
    }
}

fn link_regions(api: &Api, page: Raw, link: Raw) -> Vec<LinkRegion> {
    let mut regions = Vec::new();
    let count = unsafe { (api.FPDFLink_CountQuadPoints)(link) };
    if count > 0 {
        for i in 0..count {
            let mut q = [0_f32; 8];
            if unsafe { (api.FPDFLink_GetQuadPoints)(link, i, &mut q) } == 0 {
                continue;
            }
            let mut corners = [[0.; 2]; 4];
            let valid = q
                .as_chunks::<2>()
                .0
                .iter()
                .zip(&mut corners)
                .all(|(xy, out)| {
                    if let Some(p) = project(api, page, xy[0], xy[1]) {
                        *out = p;
                        true
                    } else {
                        false
                    }
                });
            if let Some(region) = valid.then(|| LinkRegion::from_points(corners)).flatten() {
                regions.push(region);
            }
        }
        return regions;
    }
    let mut rect = [0_f32; 4];
    if unsafe { (api.FPDFLink_GetAnnotRect)(link, &mut rect) } != 0 {
        let [left, top, right, bottom] = rect;
        if let (Some([x0, y0]), Some([x1, y1])) = (
            project(api, page, left, top),
            project(api, page, right, bottom),
        ) && let Some(region) = LinkRegion::from_points([[x0, y0], [x0, y1], [x1, y0], [x1, y1]])
        {
            regions.push(region);
        }
    }
    regions
}

#[cfg(test)]
pub(super) fn check_fixture_links(doc: &PdfDocument) {
    let internal = |link: &PageLink| match link.target {
        LinkAction::Internal(t) => t,
        _ => panic!("expected local destination"),
    };
    let plain = doc.render(0, 200).unwrap().links;
    assert_eq!(plain.len(), 3, "two local destinations and one web link");
    let direct = plain.iter().find(|link| link.contains(0.16, 0.3)).unwrap();
    assert_eq!(
        doc.resolve_link(internal(direct)).unwrap(),
        LinkLocation {
            page: 1,
            x: None,
            y: None
        }
    );

    let named = plain.iter().find(|link| link.contains(0.55, 0.35)).unwrap();
    assert!(named.contains(0.82, 0.7));
    assert!(
        !named.contains(0.7, 0.5),
        "the gap between the link quads is plain text"
    );
    assert!(
        plain
            .iter()
            .any(|link| matches!(&link.target,LinkAction::Web(url) if url=="https://example.org/"))
    );
    for uri in [
        b"file:///C:/test".as_slice(),
        b"javascript:alert(0)",
        b"https://auth@host/",
    ] {
        assert!(web_url(uri).is_none());
    }
    let rotated_target = doc.resolve_link(internal(named)).unwrap();
    assert_eq!(rotated_target.page, 1);
    assert!((rotated_target.x.unwrap() - 0.7).abs() < 0.001);
    assert!((rotated_target.y.unwrap() - 0.35).abs() < 0.001);

    let rotated = doc.render(1, 100).unwrap().links;
    let back = rotated.iter().find(|link| link.contains(0.2, 0.3)).unwrap();
    let section = doc.resolve_link(internal(back)).unwrap();
    assert_eq!(section.page, 0);
    assert!(section.x.is_none());
    assert!((section.y.unwrap() - 0.53).abs() < 0.001);
}
