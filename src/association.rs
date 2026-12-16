use crate::i18n::tr;

pub(crate) fn settings_description() -> &'static str {
    if cfg!(target_os = "macos") {
        tr("在 Finder 中右键任意 PDF →「显示简介 → 打开方式」将 PaperSail 设为默认。")
    } else if cfg!(target_os = "linux") {
        tr("将 PaperSail 注册为当前用户的默认 PDF 阅读器（xdg-mime）。")
    } else {
        tr("在 Windows 的默认应用设置中选择打开 PDF 的程序。")
    }
}

pub(crate) fn register_and_open(cx: &mut gpui::App) -> Result<Option<&'static str>, String> {
    register()?;
    #[cfg(windows)]
    {
        cx.open_url("ms-settings:defaultapps?registeredAppUser=PaperSail");
        Ok(None)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        Ok(Some(tr(
            "已在应用清单中声明 PDF 关联，请在 Finder 中对任意 PDF 右键 →「显示简介 → 打开方式」选择 PaperSail 并点「全部更改」。",
        )))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = cx;
        Ok(Some(tr("已通过 xdg-mime 将 PaperSail 设为默认 PDF 应用。")))
    }
}

/// Register the launcher with the OS only when the user clicks Default Apps in settings.
#[cfg(windows)]
pub(crate) fn register() -> Result<(), String> {
    use windows::Win32::System::Registry::*;
    use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    use windows::core::{HSTRING, PCWSTR};

    fn set(key: &str, name: &str, data: &str) -> windows::core::Result<()> {
        let mut handle = HKEY::default();
        let bytes: Vec<u8> = data
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                &HSTRING::from(key),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut handle,
                None,
            )
            .ok()?;
            let result = RegSetValueExW(handle, &HSTRING::from(name), None, REG_SZ, Some(&bytes));
            let _ = RegCloseKey(handle);
            result.ok()
        }
    }

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or(tr("无法定位程序目录"))?;
    let root = crate::update::install_root(dir);
    let launcher = if root != dir {
        crate::update::launcher_at(root).ok_or(tr("无法定位程序目录"))?
    } else {
        exe
    };
    let icon = format!("\"{}\",0", launcher.display());
    let command = format!("\"{}\" \"%1\"", launcher.display());
    let caps = r"Software\PaperSail\Capabilities";
    for (key, name, value) in [
        (r"Software\Classes\PaperSail.PDF", "", tr("PDF 文档")),
        (
            r"Software\Classes\PaperSail.PDF\DefaultIcon",
            "",
            icon.as_str(),
        ),
        (
            r"Software\Classes\PaperSail.PDF\shell\open\command",
            "",
            command.as_str(),
        ),
        (caps, "ApplicationName", "PaperSail"),
        (caps, "ApplicationDescription", tr("PaperSail PDF 阅读器")),
        (caps, "ApplicationIcon", icon.as_str()),
        (
            r"Software\PaperSail\Capabilities\FileAssociations",
            ".pdf",
            "PaperSail.PDF",
        ),
        (r"Software\RegisteredApplications", "PaperSail", caps),
    ] {
        set(key, name, value).map_err(|e| e.to_string())?;
    }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}

#[cfg(target_os = "macos")]
pub(crate) fn register() -> Result<(), String> {
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn register() -> Result<(), String> {
    use std::{fs, path::PathBuf, process::Command};

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or(tr("无法定位程序目录"))?;
    let root = crate::update::install_root(dir);
    let launcher = if root != dir {
        crate::update::launcher_at(root).ok_or(tr("无法定位程序目录"))?
    } else {
        exe
    };
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|h| h.join(".local").join("share"))
        })
        .ok_or_else(|| tr("无法定位程序目录").to_owned())?;

    let apps_dir = data_home.join("applications");
    fs::create_dir_all(&apps_dir).map_err(|e| e.to_string())?;
    let desktop_path = apps_dir.join("papersail.desktop");
    let exec_escaped = launcher.display().to_string().replace('"', "\\\"");
    let icon_line = launcher
        .parent()
        .map(|d| d.join("PaperSail.png"))
        .filter(|p| p.is_file())
        .map(|p| format!("Icon={}\n", p.display()))
        .unwrap_or_else(|| "Icon=papersail\n".into());
    let desktop = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=PaperSail\n\
         Comment=PaperSail PDF Reader\n\
         Exec=\"{exec_escaped}\" %F\n\
         {icon_line}\
         Terminal=false\n\
         Categories=Office;Viewer;\n\
         MimeType=application/pdf;text/markdown;text/x-markdown;\n\
         StartupWMClass=PaperSail\n"
    );
    fs::write(&desktop_path, desktop).map_err(|e| e.to_string())?;
    let _ = Command::new("update-desktop-database")
        .arg(&apps_dir)
        .status();

    let status = Command::new("xdg-mime")
        .args(["default", "papersail.desktop", "application/pdf"])
        .status()
        .map_err(|e| crate::tr_format!("无法运行 xdg-mime：{e}", "Could not run xdg-mime: {e}"))?;
    if !status.success() {
        return Err(tr("xdg-mime 注册默认应用失败。").into());
    }
    Ok(())
}
