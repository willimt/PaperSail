use super::{Api, GetProcAddress, Module, OwnedHandle, RasterRegion, Raw};
use std::cell::RefCell;
use std::ffi::c_int;

fn has_visible_annotations(api: &Api, page: Raw) -> bool {
    let count = unsafe { (api.FPDFPage_GetAnnotCount)(page) };
    for i in 0..count {
        let raw = unsafe { (api.FPDFPage_GetAnnot)(page, i) };
        if raw.is_null() {
            continue;
        }
        let annot = OwnedHandle {
            raw,
            close: api.FPDFPage_CloseAnnot,
        };
        // FPDF_ANNOT_LINK = 2; link hotspots do not paint pixels behind text.
        if unsafe { (api.FPDFAnnot_GetSubtype)(annot.raw) } != 2 {
            return true;
        }
    }
    false
}

// These inspection and activation APIs are optional for user-supplied PDFium DLLs.
pub(super) struct TextApi {
    is_active: unsafe extern "system" fn(Raw, *mut c_int) -> c_int,
    set_active: unsafe extern "system" fn(Raw, c_int) -> c_int,
    render_mode: unsafe extern "system" fn(Raw) -> c_int,
    transparent: unsafe extern "system" fn(Raw) -> c_int,
    fill: unsafe extern "system" fn(Raw, *mut u32, *mut u32, *mut u32, *mut u32) -> c_int,
    bounds: Option<unsafe extern "system" fn(Raw, *mut f32, *mut f32, *mut f32, *mut f32) -> c_int>,
    backdrop: RefCell<Vec<u8>>,
}

impl TextApi {
    pub(super) fn load(module: &Module) -> Option<Self> {
        macro_rules! bind {
            ($name:literal, $fn_ty:ty) => {{
                let address = unsafe { GetProcAddress(module.0.as_ptr(), $name.as_ptr()) };
                if address.is_null() {
                    return None;
                }
                unsafe { std::mem::transmute::<Raw, $fn_ty>(address) }
            }};
        }
        let bounds = unsafe {
            let address = GetProcAddress(module.0.as_ptr(), c"FPDFPageObj_GetBounds".as_ptr());
            (!address.is_null()).then(|| {
                std::mem::transmute::<
                    Raw,
                    unsafe extern "system" fn(Raw, *mut f32, *mut f32, *mut f32, *mut f32) -> c_int,
                >(address)
            })
        };
        Some(Self {
            is_active: bind!(
                c"FPDFPageObj_GetIsActive",
                unsafe extern "system" fn(Raw, *mut c_int) -> c_int
            ),
            set_active: bind!(
                c"FPDFPageObj_SetIsActive",
                unsafe extern "system" fn(Raw, c_int) -> c_int
            ),
            render_mode: bind!(
                c"FPDFTextObj_GetTextRenderMode",
                unsafe extern "system" fn(Raw) -> c_int
            ),
            transparent: bind!(
                c"FPDFPageObj_HasTransparency",
                unsafe extern "system" fn(Raw) -> c_int
            ),
            fill: bind!(
                c"FPDFPageObj_GetFillColor",
                unsafe extern "system" fn(Raw, *mut u32, *mut u32, *mut u32, *mut u32) -> c_int
            ),
            bounds,
            backdrop: RefCell::new(Vec::new()),
        })
    }

    pub(super) fn clear_backdrop(&self) {
        let mut backdrop = self.backdrop.borrow_mut();
        *backdrop = Vec::new();
    }

    pub(super) fn enhance(
        &self,
        api: &Api,
        page: Raw,
        area: RasterRegion,
        pixels: &mut [u8],
        draw: impl FnOnce(Raw, RasterRegion),
    ) {
        // Bound extra memory per worker. A normal page at 200% display DPI fits
        // comfortably, and zoomed-in views already use 1024px tiles.
        if pixels.len() > 64 * 1024 * 1024 {
            return;
        }
        let mut text = Candidates::default();
        if !text.collect(self, api, page, 0) || text.objects.is_empty() {
            return;
        }
        // Removing every page object leaves the original opaque white bitmap untouched.
        // Form XObjects also count as visited, so nested or mixed content keeps the backdrop pass.
        if text.objects.len() == text.visited && !has_visible_annotations(api, page) {
            strengthen_white(pixels, text.lightest_ink);
            return;
        }
        let Some((sub_x, sub_y, sub_region)) = self.backdrop_region(api, page, area, &text) else {
            return;
        };
        let sub_bytes = sub_region.width as usize * sub_region.height as usize * 4;
        let mut backdrop = self.backdrop.borrow_mut();
        backdrop.clear();
        let extra = sub_bytes.saturating_sub(backdrop.capacity());
        if extra > 0 && backdrop.try_reserve_exact(extra).is_err() {
            return;
        }
        backdrop.resize(sub_bytes, 255u8);
        let bitmap = unsafe {
            (api.FPDFBitmap_CreateEx)(
                sub_region.width as i32,
                sub_region.height as i32,
                4,
                backdrop.as_mut_ptr().cast(),
                (sub_region.width * 4) as i32,
            )
        };
        if bitmap.is_null() {
            return;
        }
        let bitmap = OwnedHandle {
            raw: bitmap,
            close: api.FPDFBitmap_Destroy,
        };
        // Both passes use the same page, transforms, order and clip. Comparing
        // with the actual backdrop isolates visible ink even under other objects.
        let mut hidden = HiddenText {
            api: self,
            objects: text.objects,
            count: 0,
        };
        for &object in &hidden.objects {
            if unsafe { (self.set_active)(object, 0) } == 0 {
                return;
            }
            hidden.count += 1;
        }
        draw(bitmap.raw, sub_region);
        drop(hidden);
        drop(bitmap);
        if sub_x == 0
            && sub_y == 0
            && sub_region.width == area.width
            && sub_region.height == area.height
        {
            strengthen_coverage(pixels, &backdrop, text.lightest_ink);
        } else {
            strengthen_coverage_region(
                pixels,
                area.width,
                &backdrop,
                [sub_x, sub_y, sub_region.width, sub_region.height],
                text.lightest_ink,
            );
        }
        if backdrop.capacity() > 4 * 1024 * 1024 {
            backdrop.clear();
            backdrop.shrink_to(4 * 1024 * 1024);
        }
    }

    fn backdrop_region(
        &self,
        api: &Api,
        page: Raw,
        area: RasterRegion,
        text: &Candidates,
    ) -> Option<(u32, u32, RasterRegion)> {
        let Some(get_bounds) = (!text.has_forms).then_some(self.bounds).flatten() else {
            return Some((0, 0, area));
        };
        let mut left = f32::INFINITY;
        let mut bottom = f32::INFINITY;
        let mut right = f32::NEG_INFINITY;
        let mut top = f32::NEG_INFINITY;
        for &object in &text.objects {
            let (mut l, mut b, mut r, mut t) = (0f32, 0f32, 0f32, 0f32);
            if unsafe { get_bounds(object, &mut l, &mut b, &mut r, &mut t) } == 0
                || ![l, b, r, t].iter().all(|v| v.is_finite())
            {
                return Some((0, 0, area));
            }
            left = left.min(l);
            bottom = bottom.min(b);
            right = right.max(r);
            top = top.max(t);
        }
        if left > right || bottom > top {
            return None;
        }
        let project = |px: f32, py: f32| -> Option<(i32, i32)> {
            let (mut dx, mut dy) = (0, 0);
            let ok = unsafe {
                (api.FPDF_PageToDevice)(
                    page,
                    -(area.x as i32),
                    -(area.y as i32),
                    area.page_width as i32,
                    area.page_height as i32,
                    0,
                    f64::from(px),
                    f64::from(py),
                    &mut dx,
                    &mut dy,
                )
            };
            (ok != 0).then_some((dx, dy))
        };
        let (dx0, dy0) = project(left, bottom)?;
        let (dx1, dy1) = project(right, top)?;
        let x0 = dx0.min(dx1).saturating_sub(3).clamp(0, area.width as i32) as u32;
        let y0 = dy0.min(dy1).saturating_sub(3).clamp(0, area.height as i32) as u32;
        let x1 = dx0.max(dx1).saturating_add(4).clamp(0, area.width as i32) as u32;
        let y1 = dy0.max(dy1).saturating_add(4).clamp(0, area.height as i32) as u32;
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        Some((
            x0,
            y0,
            RasterRegion {
                page_width: area.page_width,
                page_height: area.page_height,
                x: area.x + x0,
                y: area.y + y0,
                width: x1 - x0,
                height: y1 - y0,
            },
        ))
    }
}

#[derive(Default)]
struct Candidates {
    objects: Vec<Raw>,
    visited: usize,
    lightest_ink: u8,
    has_forms: bool,
}

impl Candidates {
    fn collect(&mut self, text: &TextApi, api: &Api, parent: Raw, depth: usize) -> bool {
        let (count, get) = if depth == 0 {
            (api.FPDFPage_CountObjects, api.FPDFPage_GetObject)
        } else {
            (api.FPDFFormObj_CountObjects, api.FPDFFormObj_GetObject)
        };
        let count = unsafe { count(parent) };
        if depth > 8 || count < 0 || count as usize > 4096 - self.visited {
            return false;
        }
        self.visited += count as usize;
        for index in 0..count {
            let object = unsafe { get(parent, index) };
            if object.is_null() {
                continue;
            }
            let kind = unsafe { (api.FPDFPageObj_GetType)(object) };
            if kind != 1 && kind != 5 {
                continue;
            } // text or Form XObject
            let mut active = 0;
            if unsafe { (text.is_active)(object, &mut active) } == 0
                || active == 0
                || unsafe { (text.transparent)(object) } != 0
            {
                continue;
            }
            if kind == 5 {
                self.has_forms = true;
                if !self.collect(text, api, object, depth + 1) {
                    return false;
                }
                continue;
            }
            // Fill only. Preserve invisible OCR, stroked text, and text that
            // participates in the clipping path for later painting.
            if unsafe { (text.render_mode)(object) } != 0 {
                continue;
            }
            let (mut r, mut g, mut b, mut a) = (0, 0, 0, 0);
            if unsafe { (text.fill)(object, &mut r, &mut g, &mut b, &mut a) } != 0
                && r == g
                && g == b
                && r <= 64
                && a == 255
            {
                self.objects.push(object);
                self.lightest_ink = self.lightest_ink.max(r as u8);
            }
        }
        true
    }
}

struct HiddenText<'a> {
    api: &'a TextApi,
    objects: Vec<Raw>,
    count: usize,
}

impl Drop for HiddenText<'_> {
    fn drop(&mut self) {
        for &object in self.objects[..self.count].iter().rev() {
            unsafe {
                (self.api.set_active)(object, 1);
            }
        }
    }
}

fn strengthen_white(pixels: &mut [u8], ink_floor: u8) {
    for p in pixels.as_chunks_mut::<4>().0 {
        let shade = p[0];
        if shade < 255 && shade > ink_floor && p[1] == shade && p[2] == shade && p[3] == 255 {
            p[..3].fill(strengthened_shade(shade, 255, ink_floor));
        }
    }
}

fn strengthened_shade(shade: u8, backdrop: u8, ink_floor: u8) -> u8 {
    // Fixed endpoints preserve the authored ink and the backdrop without adding halos.
    let coverage = u32::from(backdrop - shade);
    let room = u32::from(shade - ink_floor);
    shade - ((3 * coverage * room + 637) / 1275) as u8
}

fn strengthen_coverage(pixels: &mut [u8], backdrop: &[u8], ink_floor: u8) {
    for (p, b) in pixels
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(backdrop.as_chunks::<4>().0.iter())
    {
        if p == b
            || p[3] != 255
            || b[3] != 255
            || p[0] != p[1]
            || p[1] != p[2]
            || b[0] != b[1]
            || b[1] != b[2]
            || b[0] <= p[0]
            || p[0] <= ink_floor
        {
            continue;
        }
        let shade = strengthened_shade(p[0], b[0], ink_floor);
        p[..3].fill(shade);
    }
}

fn strengthen_coverage_region(
    pixels: &mut [u8],
    stride_px: u32,
    backdrop: &[u8],
    [x0, y0, width, height]: [u32; 4],
    ink_floor: u8,
) {
    let row_bytes = width as usize * 4;
    let stride_bytes = stride_px as usize * 4;
    let x_bytes = x0 as usize * 4;
    for row in 0..height as usize {
        let p_start = (y0 as usize + row) * stride_bytes + x_bytes;
        let b_start = row * row_bytes;
        strengthen_coverage(
            &mut pixels[p_start..p_start + row_bytes],
            &backdrop[b_start..b_start + row_bytes],
            ink_floor,
        );
    }
}

#[cfg(test)]
pub(super) fn check_rendering(engine: &super::PdfEngine, doc: &super::PdfDocument) {
    tests::check_backdrop_passes(engine, doc);
    let source = std::fs::read(&doc.path).unwrap();
    for (page, size) in [(0, (439, 220)), (1, (220, 439))] {
        let native = doc.render_for_screen(page, size, false, &[]).unwrap();
        let enhanced = doc.render_for_screen(page, size, true, &[]).unwrap();
        assert!(
            native
                .bgra
                .iter()
                .zip(&enhanced.bgra)
                .filter(|(a, b)| a != b)
                .count()
                > 60
        );
        let restored = doc.render_for_screen(page, size, false, &[]).unwrap();
        assert_eq!(native.bgra, restored.bgra);
        let region = RasterRegion {
            page_width: size.0,
            page_height: size.1,
            x: 41,
            y: 71,
            width: 130,
            height: 99,
        };
        let tile = doc.render_tile(page, region, true, &[]).unwrap();
        let mut different = 0;
        for (row, line) in tile.chunks_exact(region.width as usize * 4).enumerate() {
            let start = ((region.y as usize + row) * size.0 as usize + region.x as usize) * 4;
            different += line
                .iter()
                .zip(&enhanced.bgra[start..])
                .filter(|(a, b)| a.abs_diff(**b) > 3)
                .count();
        }
        assert!(different < tile.len() / 1000);
    }
    assert_eq!(source, std::fs::read(&doc.path).unwrap());
}

#[cfg(test)]
mod tests {
    use super::strengthen_coverage;

    pub(super) fn check_backdrop_passes(
        engine: &crate::pdf::PdfEngine,
        source: &crate::pdf::PdfDocument,
    ) {
        use lopdf::dictionary;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("text-backdrop.pdf");
        // The existing fixture has black text and visible annotations. Change one
        // property at a time while keeping the page size and its original fonts.
        for (name, keep_annotations, link_only, extra, needs_backdrop) in [
            ("pure text", false, false, "", false),
            ("link only", true, true, "", false),
            ("annotated", true, false, "", true),
            (
                "colored text",
                false,
                false,
                "q 1 0 0 rg BT /F1 12 Tf 40 50 Td (red) Tj ET Q",
                true,
            ),
            (
                "transparent text",
                false,
                false,
                "q /Faded gs BT /F1 12 Tf 40 50 Td (gray) Tj ET Q",
                true,
            ),
            ("graphic", false, false, "q 0.8 g 20 40 100 35 re f Q", true),
            ("nested form", false, false, "q /Shape Do Q", true),
        ] {
            let mut copy = lopdf::Document::load(&source.path).unwrap();
            let first = copy.get_pages()[&1];
            let page = copy.get_object_mut(first).unwrap().as_dict_mut().unwrap();
            if !keep_annotations {
                page.remove(b"Annots");
            } else if link_only {
                // Keep only the Link annotation (object 13) so visible annotations are absent.
                page.set("Annots", vec![lopdf::Object::Reference((13, 0))]);
            }
            let resources = page.get_mut(b"Resources").unwrap().as_dict_mut().unwrap();
            resources.set(
                "ExtGState",
                dictionary! { "Faded" => dictionary! { "ca" => 0.5f32 } },
            );
            // Object 23 is the fixture's colored Form XObject.
            resources.set(
                "XObject",
                dictionary! { "Shape" => lopdf::Object::Reference((23, 0)) },
            );
            if !extra.is_empty() {
                copy.add_page_contents(first, extra.as_bytes().to_vec())
                    .unwrap();
            }
            copy.save(&path).unwrap();
            let doc = engine.open(&path, None).unwrap();
            let page = doc.page(0).unwrap();
            let api = &doc.runtime.api;
            let text = doc.runtime.screen_text.as_ref().unwrap();
            let mut draws = 0;
            let mut pixels = [130, 130, 130, 255];
            text.enhance(
                api,
                page.raw,
                super::RasterRegion {
                    page_width: 1,
                    page_height: 1,
                    x: 0,
                    y: 0,
                    width: 1,
                    height: 1,
                },
                &mut pixels,
                |_, _| draws += 1,
            );
            assert_eq!(draws, usize::from(needs_backdrop), "{name}");
            assert!(
                pixels[0] < 130,
                "eligible text should still be enhanced on {name}"
            );
        }
    }

    #[test]
    fn white_paper_matches_the_rendered_backdrop_for_all_ink_levels() {
        let original: Vec<u8> = (0..=255u8)
            .flat_map(|v| [[v, v, v, 255], [v, v, v, 180], [v, v, v ^ 1, 255]])
            .flatten()
            .collect();
        let white = vec![255; original.len()];
        for ink_floor in 0..=64 {
            let mut expected = original.clone();
            let mut actual = original.clone();
            strengthen_coverage(&mut expected, &white, ink_floor);
            super::strengthen_white(&mut actual, ink_floor);
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn strengthens_only_dark_neutral_ink_edges_and_keeps_the_authored_tones() {
        for (pixel, background, expected) in [
            ([120, 120, 120, 255], [255; 4], [92, 92, 92, 255]),
            ([255; 4], [255; 4], [255; 4]),
            ([32, 32, 32, 255], [255; 4], [32, 32, 32, 255]),
            ([200, 200, 200, 255], [0, 0, 0, 255], [200, 200, 200, 255]),
            ([82, 92, 102, 255], [255; 4], [82, 92, 102, 255]),
            (
                [118, 118, 118, 255],
                [175, 195, 215, 255],
                [118, 118, 118, 255],
            ),
            (
                [121, 121, 121, 255],
                [121, 121, 121, 255],
                [121, 121, 121, 255],
            ),
        ] {
            let mut result = pixel;
            strengthen_coverage(&mut result, &background, 32);
            assert_eq!(result, expected);
        }
    }
}
