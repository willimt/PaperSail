use super::*;
use std::cell::RefCell;

// Keep the last selected font mapped to its collection index. Switching boxes
// must not accumulate large CJK font files for the lifetime of the reader.
type FaceData = (Vec<u8>, u32);
thread_local! {
    static LAST_FACE: RefCell<Option<(String, Rc<FaceData>)>> = const { RefCell::new(None) };
}

pub(super) fn face_data(family: &str) -> Result<Rc<FaceData>, String> {
    LAST_FACE.with_borrow_mut(|cache| {
        if let Some((name, face)) = cache
            && name == family
        {
            return Ok(face.clone());
        }
        let face = Rc::new(load_face(family).map_err(|e| {
            crate::tr_format!(
                "无法读取字体“{family}”，请选择其他字体。{e}",
                "Could not read font “{family}”. Choose another font. {e}"
            )
        })?);
        *cache = Some((family.to_owned(), face.clone()));
        Ok(face)
    })
}

#[cfg(windows)]
fn load_face(family: &str) -> gpui::Result<FaceData> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use windows::{
        Win32::Graphics::DirectWrite::*,
        core::{HSTRING, Interface},
    };
    // Resolve the regular face through Windows so user-installed fonts and
    // localized family names use the same file and TTC index as the editor.
    unsafe {
        let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let mut collection = None;
        factory.GetSystemFontCollection(&mut collection, true)?;
        let collection = collection.ok_or_else(|| std::io::Error::other("No font collection"))?;
        let (mut index, mut found) = (0, Default::default());
        collection.FindFamilyName(&HSTRING::from(family), &mut index, &mut found)?;
        if !found.as_bool() {
            return Err(std::io::Error::other(family.to_owned()).into());
        }
        let face = collection
            .GetFontFamily(index)?
            .GetFirstMatchingFont(
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
            )?
            .CreateFontFace()?;
        let mut count = 0;
        face.GetFiles(&mut count, None)?;
        if count != 1 {
            return Err(std::io::Error::other("Unsupported font format").into());
        }
        let mut file = None;
        face.GetFiles(&mut count, Some(&mut file))?;
        let file = file.ok_or_else(|| std::io::Error::other("Missing font file"))?;
        let loader: IDWriteLocalFontFileLoader = file.GetLoader()?.cast()?;
        let (mut key, mut length) = (std::ptr::null_mut(), 0);
        file.GetReferenceKey(&mut key, &mut length)?;
        let path_len = loader.GetFilePathLengthFromKey(key, length)? as usize;
        let mut path = vec![0; path_len + 1];
        loader.GetFilePathFromKey(key, length, &mut path)?;
        let bytes = std::fs::read(OsString::from_wide(&path[..path_len]))?;
        let index = face.GetIndex();
        ttf_parser::Face::parse(&bytes, index)
            .map_err(|_| std::io::Error::other("Unsupported font format"))?;
        Ok((bytes, index))
    }
}

#[cfg(not(windows))]
fn load_face(family: &str) -> gpui::Result<FaceData> {
    use std::sync::OnceLock;
    static DB: OnceLock<fontdb::Database> = OnceLock::new();
    let db = DB.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        db
    });
    let query = fontdb::Query {
        families: &[fontdb::Family::Name(family)],
        weight: fontdb::Weight::NORMAL,
        stretch: fontdb::Stretch::Normal,
        style: fontdb::Style::Normal,
    };
    let id = db
        .query(&query)
        .ok_or_else(|| std::io::Error::other(family.to_owned()))?;
    let loaded = db
        .with_face_data(id, |bytes, index| {
            ttf_parser::Face::parse(bytes, index)
                .map_err(|_| std::io::Error::other("Unsupported font format"))?;
            Ok::<FaceData, std::io::Error>((bytes.to_vec(), index))
        })
        .ok_or_else(|| std::io::Error::other("Missing font file"))??;
    Ok(loaded)
}
