use crate::i18n::tr;
pub(crate) mod edits;
use super::*;
#[derive(Clone, Debug)]
pub(super) struct Field {
    pub name: String,
    pub kind: i32,
    pub value: String,
    pub choices: Vec<String>,
    pub selected_choice: Option<usize>,
    pub readonly: bool,
}

// Older drafts stored the option's label as a plain string.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(untagged)]
pub(crate) enum FieldValue {
    Text(String),
    Choice { index: usize, label: String },
}

impl From<String> for FieldValue {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<&str> for FieldValue {
    fn from(text: &str) -> Self {
        Self::Text(text.into())
    }
}

impl FieldValue {
    pub(crate) fn text(&self) -> &str {
        match self {
            Self::Text(value) => value,
            Self::Choice { label, .. } => label,
        }
    }

    fn choice_index(&self, field: &Field) -> Option<usize> {
        match self {
            Self::Choice { index, label } => field
                .choices
                .get(*index)
                .filter(|s| *s == label)
                .map(|_| *index),
            Self::Text(label) => {
                let mut matches = field
                    .choices
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| *s == label);
                let (index, _) = matches.next()?;
                matches.next().is_none().then_some(index)
            }
        }
    }
}
/// Stable FPDF_FORMFILLINFO v1 through m_pJsPlatform, followed by client state.
/// Slots are function or data pointers on Windows x64. JavaScript is disabled.
#[repr(C)]
pub(in crate::pdf) struct FormInfo {
    version: i32,
    slots: [usize; 16],
    page: Raw,
    index: i32,
}
unsafe extern "C" fn get_page(info: *const FormInfo, _doc: Raw, id: i32) -> Raw {
    let info = unsafe { &*info };
    if id == info.index {
        info.page
    } else {
        ptr::null_mut()
    }
}
unsafe extern "C" fn current(info: *const FormInfo, _doc: Raw) -> Raw {
    unsafe { (*info).page }
}
struct FormPage<'a> {
    api: &'a Api,
    raw: Raw,
    page: Raw,
    callbacks: *mut FormInfo,
}
pub(in crate::pdf) struct FormEnv {
    raw: Raw,
    exit: unsafe extern "system" fn(Raw),
    callbacks: Box<std::cell::UnsafeCell<FormInfo>>,
}
impl Drop for FormEnv {
    fn drop(&mut self) {
        unsafe {
            (self.exit)(self.raw);
        }
    }
}
impl Drop for FormPage<'_> {
    fn drop(&mut self) {
        unsafe {
            (self.api.FORM_OnBeforeClosePage)(self.page, self.raw);
            let info = &mut *self.callbacks;
            info.page = ptr::null_mut();
            info.index = -1;
        }
    }
}
impl<'a> FormPage<'a> {
    fn open(doc: &'a PdfDocument, page: Raw, index: i32) -> Option<Self> {
        let api = &doc.runtime.api;
        let mut slot = doc.form_env.borrow_mut();
        if slot.is_none() {
            let mut info = Box::new(std::cell::UnsafeCell::new(FormInfo {
                version: 1,
                slots: [0; 16],
                page,
                index,
            }));
            info.get_mut().slots[8] = get_page as *const () as usize;
            info.get_mut().slots[9] = current as *const () as usize;
            let raw = unsafe { (api.FPDFDOC_InitFormFillEnvironment)(doc.handle.raw, info.get()) };
            if raw.is_null() {
                return None;
            }
            *slot = Some(FormEnv {
                raw,
                exit: api.FPDFDOC_ExitFormFillEnvironment,
                callbacks: info,
            });
        }
        let env = slot.as_ref().unwrap();
        unsafe {
            let info = &mut *env.callbacks.get();
            info.page = page;
            info.index = index;
            (api.FORM_OnAfterLoadPage)(page, env.raw);
        }
        Some(Self {
            api,
            raw: env.raw,
            page,
            callbacks: env.callbacks.get(),
        })
    }
}
pub(in crate::pdf) fn draw(
    doc: &PdfDocument,
    page: Raw,
    index: usize,
    bmp: Raw,
    area: RasterRegion,
    flags: i32,
) {
    let api = &doc.runtime.api;
    if !matches!(unsafe { (api.FPDF_GetFormType)(doc.handle.raw) }, 1 | 3) {
        return;
    }
    let Some(env) = FormPage::open(doc, page, index as i32) else {
        return;
    };
    unsafe {
        (api.FPDF_FFLDraw)(
            env.raw,
            bmp,
            page,
            -(area.x as i32),
            -(area.y as i32),
            area.page_width as i32,
            area.page_height as i32,
            0,
            flags,
        );
    }
}
fn read_string(f: impl Fn(*mut u16, u32) -> u32) -> String {
    let bytes = f(ptr::null_mut(), 0);
    if !(2..=2 * 1024 * 1024).contains(&bytes) || !bytes.is_multiple_of(2) {
        return String::new();
    }
    let mut buf = vec![0u16; (bytes / 2) as usize];
    if f(buf.as_mut_ptr(), bytes) != bytes {
        return String::new();
    }
    if buf.last() == Some(&0) {
        buf.pop();
    }
    String::from_utf16_lossy(&buf)
}
fn is_field_readonly(kind: i32, flags: i32) -> bool {
    // Bit 1 is ReadOnly for all fields. Bit 14 is Password on text fields (kind 6),
    // and bit 22 is MultiSelect on choice fields (kinds 4/5) but DoNotSpellCheck on text fields.
    flags & 1 != 0
        || (kind == 6 && flags & (1 << 13) != 0)
        || (matches!(kind, 4 | 5) && flags & (1 << 21) != 0)
}

fn get_field(env: &FormPage<'_>, ann: Raw) -> Option<Field> {
    let api = env.api;
    let kind = unsafe { (api.FPDFAnnot_GetFormFieldType)(env.raw, ann) };
    if !(2..=6).contains(&kind) {
        return None;
    }
    let flags = unsafe { (api.FPDFAnnot_GetFormFieldFlags)(env.raw, ann) };
    let name = read_string(|p, n| unsafe { (api.FPDFAnnot_GetFormFieldName)(env.raw, ann, p, n) });
    let readonly = is_field_readonly(kind, flags);
    let choices: Vec<String> = if matches!(kind, 4 | 5) {
        (0..unsafe { (api.FPDFAnnot_GetOptionCount)(env.raw, ann) }.clamp(0, 8192))
            .map(|i| {
                read_string(|p, n| unsafe { (api.FPDFAnnot_GetOptionLabel)(env.raw, ann, i, p, n) })
            })
            .collect()
    } else {
        vec![]
    };
    let selected_choice = (0..choices.len())
        .find(|&i| unsafe { (api.FPDFAnnot_IsOptionSelected)(env.raw, ann, i as i32) != 0 });
    let value = match kind {
        2 | 3 => {
            if unsafe { (api.FPDFAnnot_IsChecked)(env.raw, ann) } != 0 {
                "✓".into()
            } else {
                "".into()
            }
        }
        _ if kind == 6 && flags & (1 << 13) != 0 => "••••".into(),
        _ => read_string(|p, n| unsafe { (api.FPDFAnnot_GetFormFieldValue)(env.raw, ann, p, n) }),
    };
    Some(Field {
        name,
        kind,
        value,
        choices,
        selected_choice,
        readonly,
    })
}
#[cfg(test)]
pub(super) fn fields(doc: &PdfDocument, index: usize) -> Result<Vec<(i32, Field)>, String> {
    let pg = doc.page(index)?;
    let api = &doc.runtime.api;
    if !matches!(unsafe { (api.FPDF_GetFormType)(doc.handle.raw) }, 1 | 3) {
        return Ok(vec![]);
    }
    let env = FormPage::open(doc, pg.raw, index as i32).ok_or(tr("表单不可用"))?;
    let mut fields = Vec::new();
    for i in 0..unsafe { (api.FPDFPage_GetAnnotCount)(pg.raw) } {
        let raw = unsafe { (api.FPDFPage_GetAnnot)(pg.raw, i) };
        if raw.is_null() {
            continue;
        }
        let a = OwnedHandle {
            raw,
            close: api.FPDFPage_CloseAnnot,
        };
        if unsafe { (api.FPDFAnnot_GetSubtype)(a.raw) } == 20
            && let Some(f) = get_field(&env, a.raw)
        {
            fields.push((i, f));
        }
    }
    Ok(fields)
}
pub(super) fn fill(
    doc: &PdfDocument,
    index: usize,
    updates: &[(i32, FieldValue)],
) -> Result<(), String> {
    let pg = doc.page(index)?;
    let api = &doc.runtime.api;
    let env = FormPage::open(doc, pg.raw, index as i32).ok_or(tr("表单不可用"))?;
    for (i, value) in updates {
        let raw = unsafe { (api.FPDFPage_GetAnnot)(pg.raw, *i) };
        if raw.is_null() {
            return Err(tr("表单字段不存在").into());
        }
        let a = OwnedHandle {
            raw,
            close: api.FPDFPage_CloseAnnot,
        };
        let f = get_field(&env, a.raw)
            .filter(|f| !f.readonly)
            .ok_or(tr("表单字段只读或类型不支持"))?;
        let text = value.text();
        let choice = if matches!(f.kind, 4 | 5) {
            Some(value.choice_index(&f).ok_or_else(|| {
                crate::tr_format!(
                    "请重新选择字段 {} 的选项",
                    "Select an option again for field {}",
                    f.name
                )
            })?)
        } else {
            None
        };
        if text.encode_utf16().count() > 65535 || text.contains('\0') {
            return Err(tr("字段值无效或过长").into());
        }
        if choice.is_some() && choice == f.selected_choice
            || choice.is_none() && (f.value == text || (f.kind == 3 && text.is_empty()))
        {
            continue;
        }
        unsafe {
            if (api.FORM_SetFocusedAnnot)(env.raw, a.raw) == 0 {
                return Err(crate::tr_format!(
                    "无法激活字段 {}",
                    "Could not activate field {}",
                    f.name
                ));
            }
            match f.kind {
                2 | 3 => {
                    if (api.FORM_OnChar)(env.raw, pg.raw, 32, 0) == 0 {
                        return Err(tr("无法设置选项").into());
                    }
                }
                4 | 5 if let Some(choice) = choice => {
                    if (api.FORM_SetIndexSelected)(env.raw, pg.raw, choice as i32, 1) == 0 {
                        return Err(tr("无法设置表单选项").into());
                    }
                }
                6 => {
                    (api.FORM_SelectAllText)(env.raw, pg.raw);
                    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
                    (api.FORM_ReplaceSelection)(env.raw, pg.raw, wide.as_ptr());
                }
                _ => return Err(tr("请选择列表中的选项").into()),
            }
            (api.FORM_ForceToKillFocus)(env.raw);
        }
        let after = get_field(&env, a.raw).ok_or(tr("无法读取更新后的字段"))?;
        if choice.is_some() && after.selected_choice != choice
            || matches!(f.kind, 2 | 3 | 6)
                && after.value.replace("\r\n", "\n").replace('\r', "\n")
                    != text.replace("\r\n", "\n").replace('\r', "\n")
        {
            return Err(crate::tr_format!(
                "字段 {} 未接受新值",
                "Field {} did not accept the new value",
                f.name
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn check_duplicate_choice_labels(engine: &PdfEngine) {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("duplicate.pdf");
    let output = dir.path().join("filled.pdf");
    std::fs::write(&source, include_bytes!("../fixtures/duplicate-choice.pdf")).unwrap();
    let doc = engine.open(&source, None).unwrap();
    let original = fields(&doc, 0).unwrap();
    assert_eq!(original.len(), 2);
    let mut draft = Vec::new();
    for (index, field) in &original {
        assert_eq!(field.choices, ["Other", "Other"]);
        assert_eq!(field.selected_choice, Some(0));
        assert_eq!(field.value, "A");
        assert_eq!(FieldValue::from("Other").choice_index(field), None);
        draft.push(serde_json::json!({
            "key": { "Name": field.name }, "page": 0, "index": index,
            "value": { "index": 1, "label": "Other" }, "option": ""
        }));
    }
    let restored =
        edits::FormEdits::restore(1, Vec::new(), serde_json::from_value(draft.into()).unwrap());
    doc.run_document_tool(
        Some(&source),
        Job::Fill {
            updates: restored.updates(),
            output: OutputTarget::capture(&output).unwrap(),
        },
        std::iter::once(&doc),
        || false,
    )
    .unwrap();
    let filled = engine.open(&output, None).unwrap();
    for (_, field) in fields(&filled, 0).unwrap() {
        assert_eq!(field.selected_choice, Some(1), "{}", field.name);
        assert_eq!(field.value, "B", "{}", field.name);
    }
}

#[cfg(test)]
mod tests {
    use super::is_field_readonly;

    #[test]
    fn text_do_not_spellcheck_is_editable_while_choice_multiselect_is_readonly() {
        assert!(!is_field_readonly(6, 1 << 21));
        assert!(is_field_readonly(6, 1));
        assert!(is_field_readonly(6, 1 << 13));
        assert!(is_field_readonly(4, 1 << 21));
        assert!(is_field_readonly(5, 1 << 21));
        assert!(!is_field_readonly(4, 1 << 13));
    }
}
