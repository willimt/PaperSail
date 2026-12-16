use super::{PdfDocument, RasterRegion};
use crate::i18n::tr;

pub(crate) struct Snapshot {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) bgra: Vec<u8>,
}

pub(crate) fn snapshot_region(
    size: (f64, f64),
    [left, top, right, bottom]: [f32; 4],
    dpi: u16,
) -> Result<RasterRegion, String> {
    if dpi == 0
        || ![left, top, right, bottom]
            .iter()
            .all(|v| (0.0..=1.0).contains(v))
        || left >= right
        || top >= bottom
    {
        return Err(tr("页面渲染区域超出范围").into());
    }
    let pixels = |points: f64| (points * f64::from(dpi) / 72.).round().max(1.);
    let (w, h) = (pixels(size.0), pixels(size.1));
    let too_large = || tr("截图区域过大，请缩小选区或降低分辨率。").to_owned();
    if w > f64::from(i32::MAX) || h > f64::from(i32::MAX) {
        return Err(too_large());
    }
    let x = (f64::from(left) * w).floor() as u32;
    let y = (f64::from(top) * h).floor() as u32;
    let width = (f64::from(right) * w).ceil() as u32 - x;
    let height = (f64::from(bottom) * h).ceil() as u32 - y;
    if u64::from(width) * u64::from(height) > 16 * 1024 * 1024 {
        return Err(too_large());
    }
    Ok(RasterRegion {
        page_width: w as u32,
        page_height: h as u32,
        x,
        y,
        width,
        height,
    })
}

impl PdfDocument {
    pub(crate) fn snapshot(
        &self,
        edited: Option<&std::path::Path>,
        page: usize,
        bounds: [f32; 4],
        dpi: u16,
    ) -> Result<Snapshot, String> {
        if unsafe { (self.runtime.api.FPDF_GetDocPermissions)(self.handle.raw) } & 0x10 == 0 {
            return Err(tr("此 PDF 的权限限制了区域截图。").into());
        }
        let copy = edited
            .map(|path| {
                super::PdfEngine(self.runtime.clone())
                    .open(path, self.password.as_ref().and_then(|p| p.to_str().ok()))
            })
            .transpose()?;
        let doc = copy.as_ref().unwrap_or(self);
        let area = snapshot_region(doc.page_size(page)?, bounds, dpi)?;
        let bgra = doc.render_tile(page, area, false, false, &[])?;
        Ok(Snapshot {
            width: area.width,
            height: area.height,
            bgra,
        })
    }
}

#[cfg(test)]
pub(super) fn check_fixture(doc: &PdfDocument) {
    // Both pages have an offset CropBox, and the second is rotated 90 degrees.
    for page in 0..2 {
        for dpi in [150, 300] {
            let bounds = [0.125, 0.25, 0.875, 0.75];
            let area = snapshot_region(doc.page_size(page).unwrap(), bounds, dpi).unwrap();
            let cropped = doc.snapshot(None, page, bounds, dpi).unwrap();
            let expected_size = match (page, dpi) {
                (0, 150) => (313, 104),
                (0, 300) => (625, 209),
                (1, 150) => (156, 209),
                _ => (313, 417),
            };
            assert_eq!((cropped.width, cropped.height), expected_size);
            let full = doc
                .render_for_screen(page, (area.page_width, area.page_height), false, false, &[])
                .unwrap();
            let mut differing = 0;
            for (row, data) in cropped
                .bgra
                .chunks_exact(cropped.width as usize * 4)
                .enumerate()
            {
                let start = ((area.y as usize + row) * full.width as usize + area.x as usize) * 4;
                differing += data
                    .iter()
                    .zip(&full.bgra[start..])
                    .filter(|(a, b)| a.abs_diff(**b) > 3)
                    .count();
            }
            assert!(cropped.bgra.iter().any(|&b| b < 128));
            assert!(differing < cropped.bgra.len() / 1000);
        }
    }
    assert!(snapshot_region((60_000., 60_000.), [0., 0., 1., 1.], 300).is_err());
    assert!(snapshot_region((60_000., 60_000.), [0., 0., 0.01, 0.01], 300).is_ok());
    assert!(snapshot_region((300., 100.), [0.5, 0., f32::NAN, 1.], 150).is_err());
}
